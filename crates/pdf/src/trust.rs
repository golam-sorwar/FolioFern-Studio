//! Who stands behind a certificate, judged only from the document and from certificates the person chose to trust.
//! Nothing is ever fetched, so missing evidence is reported as unknown.
use crate::sign::{checks, hash_of, person};
use der::{
    asn1::{GeneralizedTime, ObjectIdentifier},
    Decode, Encode,
};
use ff_core::{ChainTrust, FfError, Result, Revocation};
use sha2::{Digest, Sha256, Sha384, Sha512};
use std::{path::Path, time::SystemTime};
use x509_cert::{
    crl::CertificateList,
    ext::pkix::{BasicConstraints, ExtendedKeyUsage, KeyUsage},
    Certificate,
};

const TIME_STAMPING: ObjectIdentifier = ObjectIdentifier::new_unwrap("1.3.6.1.5.5.7.3.8");
const OCSP_BASIC: ObjectIdentifier = ObjectIdentifier::new_unwrap("1.3.6.1.5.5.7.48.1.1");
const OCSP_SIGNING: ObjectIdentifier = ObjectIdentifier::new_unwrap("1.3.6.1.5.5.7.3.9");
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
    aggregate(path, |cert, issuer| list_status(cert, issuer, lists, when))
}
fn list_status(c: &Certificate, issuer: &Certificate, lists: &[CertificateList], when: SystemTime) -> Revocation {
    let mut good = false;
    let mut old = false;
    for l in lists {
        let t = &l.tbs_cert_list;
        let fits = t.issuer == *c.tbs_certificate().issuer()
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
        let hit = t.revoked_certificates.iter().flatten().any(|r| {
            r.serial_number == *c.tbs_certificate().serial_number() && r.revocation_date.to_system_time() <= when
        });
        if hit {
            return Revocation::Revoked;
        }
        // A list made before the signature says nothing about the time in between.
        let ok = t.this_update.to_system_time() >= when || t.next_update.is_some_and(|n| n.to_system_time() >= when);
        good |= ok;
        old |= !ok;
    }
    if good {
        Revocation::NotListed
    } else if old {
        Revocation::Outdated
    } else {
        Revocation::Unknown
    }
}
fn aggregate(path: &[Certificate], mut at: impl FnMut(&Certificate, &Certificate) -> Revocation) -> Revocation {
    let below: Vec<_> = path.windows(2).collect();
    if below.is_empty() {
        return Revocation::Unknown;
    }
    let (mut all_good, mut old, mut revoked) = (true, false, false);
    for w in &below {
        match at(&w[0], &w[1]) {
            Revocation::Revoked => revoked = true,
            Revocation::NotListed => {}
            Revocation::Outdated => {
                all_good = false;
                old = true;
            }
            Revocation::Unknown => all_good = false,
        }
    }
    if revoked {
        Revocation::Revoked
    } else if all_good {
        Revocation::NotListed
    } else if old {
        Revocation::Outdated
    } else {
        Revocation::Unknown
    }
}

/// One DER element: its tag, content and complete bytes.
struct Part<'a> {
    tag: u8,
    content: &'a [u8],
    full: &'a [u8],
}
fn part(b: &[u8]) -> Option<(Part<'_>, &[u8])> {
    let tag = *b.first()?;
    if tag & 0x1f == 0x1f {
        return None;
    }
    let head = *b.get(1)? as usize;
    let (len, at) = if head < 0x80 {
        (head, 2)
    } else {
        let k = head & 0x7f;
        if !(1..=4).contains(&k) {
            return None;
        }
        let bytes = b.get(2..2 + k)?;
        let mut n = 0usize;
        for &x in bytes {
            n = n.checked_mul(256)?.checked_add(x as usize)?;
        }
        (n, 2 + k)
    };
    let end = at.checked_add(len)?;
    let content = b.get(at..end)?;
    let full = b.get(..end)?;
    Some((Part { tag, content, full }, b.get(end..)?))
}
fn tagged<'a>(b: &'a [u8], tag: u8) -> Option<(Part<'a>, &'a [u8])> {
    let (p, rest) = part(b)?;
    (p.tag == tag).then_some((p, rest))
}
fn oid(p: &Part<'_>) -> Option<ObjectIdentifier> {
    if p.tag != 0x06 {
        return None;
    }
    ObjectIdentifier::from_der(p.full).ok()
}
fn time(p: &Part<'_>) -> Option<SystemTime> {
    if p.tag != 0x18 {
        return None;
    }
    Some(GeneralizedTime::from_der(p.full).ok()?.to_system_time())
}
fn digest_with(oid: &ObjectIdentifier, data: &[u8]) -> Option<Vec<u8>> {
    fn one<D: Digest>(data: &[u8]) -> Vec<u8> {
        D::digest(data).to_vec()
    }
    Some(match oid.to_string().as_str() {
        "1.3.14.3.2.26" => one::<sha1::Sha1>(data),
        "2.16.840.1.101.3.4.2.1" => one::<Sha256>(data),
        "2.16.840.1.101.3.4.2.2" => one::<Sha384>(data),
        "2.16.840.1.101.3.4.2.3" => one::<Sha512>(data),
        _ => return None,
    })
}

struct CertId {
    hash: ObjectIdentifier,
    issuer_name: Vec<u8>,
    issuer_key: Vec<u8>,
    serial: Vec<u8>,
}
enum Status {
    Good,
    Revoked(SystemTime),
    Unknown,
}
struct Single {
    id: CertId,
    status: Status,
    this_update: SystemTime,
    next_update: Option<SystemTime>,
}
struct Answer {
    tbs: Vec<u8>,
    algorithm: x509_cert::spki::AlgorithmIdentifierOwned,
    signature: Vec<u8>,
    certs: Vec<Certificate>,
    produced: SystemTime,
    singles: Vec<Single>,
}
fn parse_cert_id(p: &Part<'_>) -> Option<CertId> {
    if p.tag != 0x30 {
        return None;
    }
    let (alg, rest) = part(p.content)?;
    if alg.tag != 0x30 {
        return None;
    }
    let (alg_oid, _) = part(alg.content)?;
    let hash = oid(&alg_oid)?;
    let (issuer_name, rest) = tagged(rest, 0x04)?;
    let (issuer_key, rest) = tagged(rest, 0x04)?;
    let (serial, _) = tagged(rest, 0x02)?;
    Some(CertId {
        hash,
        issuer_name: issuer_name.content.to_vec(),
        issuer_key: issuer_key.content.to_vec(),
        serial: serial.content.to_vec(),
    })
}
fn parse_single(p: &Part<'_>) -> Option<Single> {
    if p.tag != 0x30 {
        return None;
    }
    let (id, rest) = part(p.content)?;
    let id = parse_cert_id(&id)?;
    let (status, rest) = part(rest)?;
    let status = match status.tag {
        0x80 => Status::Good,
        0xA1 => {
            let (when, _) = tagged(status.content, 0x18)?;
            Status::Revoked(time(&when)?)
        }
        0x82 => Status::Unknown,
        _ => return None,
    };
    let (this, rest) = tagged(rest, 0x18)?;
    let this_update = time(&this)?;
    let mut next_update = None;
    if let Some((n, _)) = part(rest) {
        if n.tag == 0xA0 {
            let (t, _) = tagged(n.content, 0x18)?;
            next_update = Some(time(&t)?);
        }
    }
    Some(Single {
        id,
        status,
        this_update,
        next_update,
    })
}
fn parse_basic(input: &[u8]) -> Option<Answer> {
    let (resp, _) = tagged(input, 0x30)?;
    if resp.full.len() > 4 << 20 {
        return None;
    }
    let (tbs, rest) = tagged(resp.content, 0x30)?;
    let (alg, rest) = tagged(rest, 0x30)?;
    let algorithm = x509_cert::spki::AlgorithmIdentifierOwned::from_der(alg.full).ok()?;
    let (sig, rest) = tagged(rest, 0x03)?;
    if sig.content.first() != Some(&0) {
        return None;
    }
    let signature = sig.content.get(1..)?.to_vec();
    let mut certs = vec![];
    if let Some((list, _)) = part(rest) {
        if list.tag == 0xA0 {
            let (seq, _) = tagged(list.content, 0x30)?;
            let mut cur = seq.content;
            let mut n = 0;
            while let Some((one, more)) = part(cur) {
                cur = more;
                n += 1;
                if n > 64 {
                    return None;
                }
                if let Ok(c) = Certificate::from_der(one.full) {
                    certs.push(c);
                }
            }
        }
    }
    let mut cur = tbs.content;
    if let Some((v, rest)) = part(cur) {
        if v.tag == 0xA0 {
            cur = rest;
        }
    }
    let (responder, rest) = part(cur)?;
    if !matches!(responder.tag, 0xA1 | 0xA2) {
        return None;
    }
    let (produced, rest) = part(rest)?;
    let produced = time(&produced)?;
    let (responses, _) = tagged(rest, 0x30)?;
    let mut singles = vec![];
    let mut cur = responses.content;
    let mut n = 0;
    while let Some((one, more)) = part(cur) {
        cur = more;
        n += 1;
        if n > 500 {
            return None;
        }
        if let Some(s) = parse_single(&one) {
            singles.push(s);
        }
    }
    Some(Answer {
        tbs: tbs.full.to_vec(),
        algorithm,
        signature,
        certs,
        produced,
        singles,
    })
}
fn parse_ocsp(input: &[u8]) -> Option<Answer> {
    if input.len() > 16 << 20 {
        return None;
    }
    let (outer, _) = tagged(input, 0x30)?;
    let (first, after) = part(outer.content)?;
    if first.tag == 0x0A {
        if first.content != [0] {
            return None;
        }
        let (bytes, _) = tagged(after, 0xA0)?;
        let (seq, _) = tagged(bytes.content, 0x30)?;
        let (kind, rest) = tagged(seq.content, 0x06)?;
        if oid(&kind)? != OCSP_BASIC {
            return None;
        }
        let (data, _) = tagged(rest, 0x04)?;
        return parse_basic(data.content);
    }
    if first.tag == 0x30 {
        return parse_basic(input);
    }
    None
}
fn trim_serial(x: &[u8]) -> &[u8] {
    let at = x.iter().position(|v| *v != 0).unwrap_or(x.len());
    &x[at..]
}
fn same_serial(a: &[u8], b: &[u8]) -> bool {
    trim_serial(a) == trim_serial(b)
}
fn id_matches(id: &CertId, cert: &Certificate, issuer: &Certificate) -> bool {
    if !same_serial(&id.serial, cert.tbs_certificate().serial_number().as_bytes()) {
        return false;
    }
    let Ok(issuer_name) = issuer.tbs_certificate().subject().to_der() else {
        return false;
    };
    let key = issuer
        .tbs_certificate()
        .subject_public_key_info()
        .subject_public_key
        .raw_bytes();
    let (Some(name), Some(key)) = (digest_with(&id.hash, &issuer_name), digest_with(&id.hash, key)) else {
        return false;
    };
    name == id.issuer_name && key == id.issuer_key
}
fn answer_signed(a: &Answer, issuer: &Certificate, pool: &[Certificate]) -> bool {
    let Some(hash) = hash_of(&a.algorithm, &a.tbs) else {
        return false;
    };
    let allowed = |r: &Certificate| {
        if !in_date(r, a.produced) {
            return false;
        }
        if same(r, issuer) {
            return true;
        }
        signed_by(r, issuer) == Some(true)
            && r.tbs_certificate()
                .get_extension::<ExtendedKeyUsage>()
                .ok()
                .flatten()
                .is_some_and(|e| e.1 .0.contains(&OCSP_SIGNING))
    };
    a.certs
        .iter()
        .chain(pool)
        .chain(std::iter::once(issuer))
        .take(128)
        .any(|r| {
            allowed(r)
                && checks(
                    r.tbs_certificate().subject_public_key_info(),
                    &a.algorithm,
                    &hash,
                    &a.signature,
                ) == Some(true)
        })
}

/// What one signed OCSP response, supplied or stored in the document, says about a certificate.
/// The response has to be signed by the issuer or a responder it allowed, and it has to cover the moment.
pub fn ocsp(
    cert: &Certificate,
    issuer: &Certificate,
    pool: &[Certificate],
    responses: &[Vec<u8>],
    when: SystemTime,
) -> Revocation {
    let (mut good, mut old) = (false, false);
    for raw in responses.iter().take(500) {
        let Some(a) = parse_ocsp(raw) else {
            continue;
        };
        if !answer_signed(&a, issuer, pool) {
            continue;
        }
        for s in &a.singles {
            if !id_matches(&s.id, cert, issuer) {
                continue;
            }
            match s.status {
                Status::Revoked(t) if t <= when => return Revocation::Revoked,
                Status::Revoked(_) | Status::Good => {
                    let covered = s.this_update <= when && s.next_update.is_some_and(|n| when <= n);
                    if covered {
                        good = true;
                    } else {
                        old = true;
                    }
                }
                Status::Unknown => {}
            }
        }
    }
    if good {
        Revocation::NotListed
    } else if old {
        Revocation::Outdated
    } else {
        Revocation::Unknown
    }
}

/// Revocation from lists and OCSP responses together. A response that cannot be checked is passed over.
pub fn revoked_with_ocsp(
    path: &[Certificate],
    lists: &[CertificateList],
    responses: &[Vec<u8>],
    pool: &[Certificate],
    when: SystemTime,
) -> Revocation {
    aggregate(path, |cert, issuer| {
        let from_lists = list_status(cert, issuer, lists, when);
        let from_responses = ocsp(cert, issuer, pool, responses, when);
        match (from_lists, from_responses) {
            (Revocation::Revoked, _) | (_, Revocation::Revoked) => Revocation::Revoked,
            (Revocation::NotListed, _) | (_, Revocation::NotListed) => Revocation::NotListed,
            (Revocation::Outdated, _) | (_, Revocation::Outdated) => Revocation::Outdated,
            _ => Revocation::Unknown,
        }
    })
}
