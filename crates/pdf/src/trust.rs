//! Who stands behind a certificate, judged only from the document and from certificates the person chose to trust.
//! Nothing is ever fetched, so missing evidence is reported as unknown.
use crate::sign::{checks, hash_of, person};
use der::{asn1::ObjectIdentifier, Decode, Encode};
use ff_core::{ChainTrust, FfError, Result, Revocation};
use std::{path::Path, time::SystemTime};
use x509_cert::{
    crl::CertificateList,
    ext::pkix::{BasicConstraints, ExtendedKeyUsage, KeyUsage},
    Certificate,
};

const TIME_STAMPING: ObjectIdentifier = ObjectIdentifier::new_unwrap("1.3.6.1.5.5.7.3.8");
const LONGEST: usize = 10;

/// Certificates in a file, in text (PEM) or binary form.
pub fn read(b: &[u8]) -> Result<Vec<Certificate>> {
    let bad = |_| FfError::unsupported("this certificate file; choose a .cer, .crt, .der or .pem file");
    let v = if b.windows(11).take(1 << 16).any(|w| w == b"-----BEGIN ") {
        Certificate::load_pem_chain(b).map_err(bad)?
    } else {
        vec![Certificate::from_der(b).map_err(bad)?]
    };
    if v.is_empty() {
        return Err(FfError::invalid("this file holds no certificate"));
    }
    Ok(v)
}
/// Who the certificates in a file belong to.
pub fn names(b: &[u8]) -> Result<Vec<String>> {
    Ok(read(b)?.iter().map(|c| person(c.tbs_certificate().subject())).collect())
}
/// Every certificate in a folder. Files that can't be read are passed over.
pub fn folder(dir: &Path) -> Vec<Certificate> {
    std::fs::read_dir(dir)
        .into_iter()
        .flatten()
        .flatten()
        .filter(|e| e.metadata().is_ok_and(|m| m.is_file() && m.len() < 8 << 20))
        .filter_map(|e| read(&std::fs::read(e.path()).ok()?).ok())
        .flatten()
        .collect()
}

pub struct Verdict {
    pub trust: ChainTrust,
    pub path: Vec<Certificate>,
}
fn same(a: &Certificate, b: &Certificate) -> bool {
    a.tbs_certificate() == b.tbs_certificate() && a.signature() == b.signature()
}
fn signed_by(c: &Certificate, issuer: &Certificate) -> Option<bool> {
    let tbs = c.tbs_certificate().to_der().ok()?;
    checks(
        issuer.tbs_certificate().subject_public_key_info(),
        c.signature_algorithm(),
        &hash_of(c.signature_algorithm(), &tbs)?,
        c.signature().as_bytes()?,
    )
}
fn in_date(c: &Certificate, when: SystemTime) -> bool {
    let v = c.tbs_certificate().validity();
    v.not_before.to_system_time() <= when && when <= v.not_after.to_system_time()
}
fn may_issue(c: &Certificate) -> bool {
    let t = c.tbs_certificate();
    let ca = t
        .get_extension::<BasicConstraints>()
        .ok()
        .flatten()
        .is_some_and(|b| b.1.ca);
    ca && t
        .get_extension::<KeyUsage>()
        .ok()
        .flatten()
        .is_none_or(|k| k.1.key_cert_sign())
}

/// Follows a certificate up to one that is trusted. `pool` holds what came with the document.
pub fn follow(
    c: &Certificate,
    pool: &[Certificate],
    trusted: &[Certificate],
    when: SystemTime,
    stamp: bool,
) -> Verdict {
    let mut v = Verdict {
        trust: ChainTrust::Unknown,
        path: vec![c.clone()],
    };
    if stamp
        && !c
            .tbs_certificate()
            .get_extension::<ExtendedKeyUsage>()
            .ok()
            .flatten()
            .is_some_and(|e| e.1 .0.contains(&TIME_STAMPING))
    {
        v.trust = ChainTrust::Invalid;
        return v;
    }
    loop {
        let now = v.path[v.path.len() - 1].clone();
        if !in_date(&now, when) {
            v.trust = ChainTrust::Invalid;
            return v;
        }
        if trusted.iter().any(|t| same(t, &now)) {
            v.trust = ChainTrust::Trusted;
            return v;
        }
        let t = now.tbs_certificate();
        if t.issuer() == t.subject() {
            v.trust = match signed_by(&now, &now) {
                Some(true) => ChainTrust::NotTrusted,
                Some(false) => ChainTrust::Invalid,
                None => ChainTrust::Unknown,
            };
            return v;
        }
        if v.path.len() >= LONGEST {
            return v;
        }
        // Several certificates may carry the issuer's name; the one whose key fits counts.
        let named = || {
            trusted
                .iter()
                .chain(pool)
                .filter(|i| i.tbs_certificate().subject() == t.issuer())
        };
        let Some(up) = named().find(|i| signed_by(&now, i) == Some(true)) else {
            if named().any(|i| signed_by(&now, i) == Some(false)) {
                v.trust = ChainTrust::Invalid;
            }
            return v;
        };
        let up = up.clone();
        let fit = may_issue(&up);
        v.path.push(up);
        if !fit {
            v.trust = ChainTrust::Invalid;
            return v;
        }
    }
}

/// What revocation lists from the document say about a chain at a moment.
pub fn revoked(path: &[Certificate], lists: &[CertificateList], when: SystemTime) -> Revocation {
    let (mut listed, mut old) = (0, false);
    // The last certificate is trusted by choice, or nothing above it is known.
    let below: Vec<_> = path.windows(2).collect();
    for w in &below {
        let (c, issuer) = (w[0].tbs_certificate(), &w[1]);
        let mut good = false;
        for l in lists {
            let t = &l.tbs_cert_list;
            let fits = t.issuer == *c.issuer()
                && t.to_der()
                    .ok()
                    .and_then(|b| {
                        checks(
                            issuer.tbs_certificate().subject_public_key_info(),
                            &l.signature_algorithm,
                            &hash_of(&l.signature_algorithm, &b)?,
                            l.signature.as_bytes()?,
                        )
                    })
                    .unwrap_or(false);
            if !fits {
                continue;
            }
            let hit = t
                .revoked_certificates
                .iter()
                .flatten()
                .any(|r| r.serial_number == *c.serial_number() && r.revocation_date.to_system_time() <= when);
            if hit {
                return Revocation::Revoked;
            }
            // A list made before the signature says nothing about the time in between.
            good |= t.this_update.to_system_time() >= when || t.next_update.is_some_and(|n| n.to_system_time() >= when);
            old |= !good;
        }
        listed += usize::from(good);
    }
    if !below.is_empty() && listed == below.len() {
        Revocation::NotListed
    } else if old {
        Revocation::Outdated
    } else {
        Revocation::Unknown
    }
}
