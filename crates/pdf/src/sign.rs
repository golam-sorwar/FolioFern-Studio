//! Certificate signatures: added as an incremental update so earlier signatures stay intact,
//! and checked without contacting anyone. Trust in a signer's identity is never claimed.
use crate::{
    doc::{err, name, read_text, rect, text, Doc},
    draw::Canvas,
    font::{Fonts, Style},
    geom::Matrix,
};
use cms::{
    cert::{CertificateChoices, IssuerAndSerialNumber},
    content_info::{CmsVersion, ContentInfo},
    signed_data::{CertificateSet, EncapsulatedContentInfo, SignedData, SignerIdentifier, SignerInfo, SignerInfos},
};
use der::{
    asn1::{ObjectIdentifier, OctetString, SetOfVec},
    Any, Decode, Encode,
};
use ff_core::{Area, FfError, Integrity, Result, SignatureInfo};
use lopdf::{Dictionary, Object, ObjectId, StringFormat, Writer};
use p12_keystore::{KeyStore, KeyStoreEntry, Pkcs12ImportPolicy};
use p256::ecdsa::signature::hazmat::{PrehashSigner, PrehashVerifier};
use rsa::pkcs8::{DecodePrivateKey, DecodePublicKey};
use sha2::{Digest, Sha256, Sha384, Sha512};
use std::{
    io::Write,
    time::{Duration, SystemTime, UNIX_EPOCH},
};
use x509_cert::{attr::Attribute, spki::AlgorithmIdentifierOwned, Certificate};

const fn oid(s: &str) -> ObjectIdentifier {
    ObjectIdentifier::new_unwrap(s)
}
const DATA: ObjectIdentifier = oid("1.2.840.113549.1.7.1");
const SIGNED: ObjectIdentifier = oid("1.2.840.113549.1.7.2");
const CONTENT_TYPE: ObjectIdentifier = oid("1.2.840.113549.1.9.3");
const MESSAGE_DIGEST: ObjectIdentifier = oid("1.2.840.113549.1.9.4");
const SIGNING_CERTIFICATE: ObjectIdentifier = oid("1.2.840.113549.1.9.16.2.47");
const SHA1: ObjectIdentifier = oid("1.3.14.3.2.26");
const SHA256: ObjectIdentifier = oid("2.16.840.1.101.3.4.2.1");
const SHA384: ObjectIdentifier = oid("2.16.840.1.101.3.4.2.2");
const SHA512: ObjectIdentifier = oid("2.16.840.1.101.3.4.2.3");
const RSA: ObjectIdentifier = oid("1.2.840.113549.1.1.1");
const RSA_PSS: ObjectIdentifier = oid("1.2.840.113549.1.1.10");
const EC: ObjectIdentifier = oid("1.2.840.10045.2.1");
const ECDSA_SHA256: ObjectIdentifier = oid("1.2.840.10045.4.3.2");
const P256: ObjectIdentifier = oid("1.2.840.10045.3.1.7");
const P384: ObjectIdentifier = oid("1.3.132.0.34");
/// Digits reserved for each number of the byte range.
const DIGITS: usize = 10;

pub struct Note<'a> {
    pub reason: &'a str,
    pub location: &'a str,
    pub place: Option<(usize, Area)>,
    pub when: SystemTime,
}

enum Key {
    Rsa(Box<rsa::PrivateKey>),
    P256(p256::ecdsa::SigningKey),
    P384(p384::ecdsa::SigningKey),
}
/// A private key and its certificates, held only while signing.
pub struct Identity {
    key: Key,
    chain: Vec<Certificate>,
}

impl Identity {
    pub fn open(p12: &[u8], password: &str) -> Result<Self> {
        let store = KeyStore::from_pkcs12(p12, password, Pkcs12ImportPolicy::Relaxed).map_err(|_| {
            // The container is a DER sequence; anything else is simply the wrong kind of file.
            if p12.first() == Some(&0x30) {
                FfError::WrongPassword
            } else {
                FfError::unsupported("a certificate file ends in .p12 or .pfx")
            }
        })?;
        let chain = store
            .entries()
            .find_map(|(_, e)| match e {
                KeyStoreEntry::PrivateKeyChain(c) => Some(c.clone()),
                _ => None,
            })
            .ok_or_else(|| FfError::invalid("this certificate file has no private key"))?;
        let k = chain.key().as_der();
        let unusable = || FfError::invalid("this kind of key isn't supported; use RSA, P-256 or P-384");
        let key = if let Ok(k) = rsa::PrivateKey::from_pkcs8_der(k) {
            Key::Rsa(Box::new(k))
        } else if let Ok(k) = p256::SecretKey::from_pkcs8_der(k) {
            Key::P256(k.into())
        } else if let Ok(k) = p384::SecretKey::from_pkcs8_der(k) {
            Key::P384(k.into())
        } else {
            return Err(unusable());
        };
        let chain = chain
            .certs()
            .iter()
            .map(|c| Certificate::from_der(c.as_der()))
            .collect::<der::Result<Vec<_>>>()
            .map_err(|_| FfError::damaged("certificate"))?;
        if chain.is_empty() {
            return Err(FfError::invalid("this certificate file has no certificate"));
        }
        Ok(Self { key, chain })
    }
    fn sign(&self, hash: &[u8]) -> Result<(AlgorithmIdentifierOwned, Vec<u8>)> {
        let failed = |_| FfError::invalid("the key could not sign");
        let ec = AlgorithmIdentifierOwned {
            oid: ECDSA_SHA256,
            parameters: None,
        };
        Ok(match &self.key {
            Key::Rsa(k) => (
                AlgorithmIdentifierOwned {
                    oid: RSA,
                    parameters: Some(Any::null()),
                },
                k.sign(rsa::Pkcs1v15Sign::new::<Sha256>(), hash)
                    .map_err(|_| FfError::invalid("the key could not sign"))?,
            ),
            Key::P256(k) => {
                let s: p256::ecdsa::Signature = k.sign_prehash(hash).map_err(failed)?;
                (ec, s.to_der().as_bytes().to_vec())
            }
            Key::P384(k) => {
                let s: p384::ecdsa::Signature = k.sign_prehash(hash).map_err(failed)?;
                (ec, s.to_der().as_bytes().to_vec())
            }
        })
    }
    /// A detached CMS message over a SHA-256 digest, following the PAdES baseline profile.
    fn message(&self, digest: &[u8]) -> Result<Vec<u8>> {
        let bad = |_: der::Error| FfError::damaged("certificate");
        let cert = &self.chain[0];
        let sha = AlgorithmIdentifierOwned {
            oid: SHA256,
            parameters: None,
        };
        let attribute = |oid, value: Any| -> der::Result<Attribute> {
            Ok(Attribute {
                oid,
                values: SetOfVec::try_from(vec![value])?,
            })
        };
        // SigningCertificateV2 with a single SHA-256 certificate hash.
        let mut v2 = vec![0x30, 0x26, 0x30, 0x24, 0x30, 0x22, 0x04, 0x20];
        v2.extend(Sha256::digest(cert.to_der().map_err(bad)?));
        let attributes = SetOfVec::try_from(vec![
            attribute(CONTENT_TYPE, Any::encode_from(&DATA).map_err(bad)?).map_err(bad)?,
            attribute(
                MESSAGE_DIGEST,
                Any::encode_from(&OctetString::new(digest).map_err(bad)?).map_err(bad)?,
            )
            .map_err(bad)?,
            attribute(SIGNING_CERTIFICATE, Any::from_der(&v2).map_err(bad)?).map_err(bad)?,
        ])
        .map_err(bad)?;
        let (signature_algorithm, signature) = self.sign(&Sha256::digest(attributes.to_der().map_err(bad)?))?;
        let tbs = cert.tbs_certificate();
        let info = SignerInfo {
            version: CmsVersion::V1,
            sid: SignerIdentifier::IssuerAndSerialNumber(IssuerAndSerialNumber {
                issuer: tbs.issuer().clone(),
                serial_number: tbs.serial_number().clone(),
            }),
            digest_alg: sha.clone(),
            signed_attrs: Some(attributes),
            signature_algorithm,
            signature: OctetString::new(signature).map_err(bad)?,
            unsigned_attrs: None,
        };
        let data = SignedData {
            version: CmsVersion::V1,
            digest_algorithms: SetOfVec::try_from(vec![sha]).map_err(bad)?,
            encap_content_info: EncapsulatedContentInfo {
                econtent_type: DATA,
                econtent: None,
            },
            certificates: Some(
                CertificateSet::try_from(
                    self.chain
                        .iter()
                        .cloned()
                        .map(CertificateChoices::Certificate)
                        .collect::<Vec<_>>(),
                )
                .map_err(bad)?,
            ),
            crls: None,
            signer_infos: SignerInfos::try_from(vec![info]).map_err(bad)?,
        };
        ContentInfo {
            content_type: SIGNED,
            content: Any::encode_from(&data).map_err(bad)?,
        }
        .to_der()
        .map_err(bad)
    }
}

/// `YYYY-MM-DD HH:MM:SS` parts in UTC.
fn civil(t: SystemTime) -> [i64; 6] {
    let s = t.duration_since(UNIX_EPOCH).unwrap_or_default().as_secs() as i64;
    let z = s / 86400 + 719_468;
    let (era, doe) = (z / 146_097, z % 146_097);
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    [
        yoe + era * 400 + i64::from(m <= 2),
        m,
        doy - (153 * mp + 2) / 5 + 1,
        s / 3600 % 24,
        s / 60 % 60,
        s % 60,
    ]
}
fn readable(t: SystemTime) -> String {
    let [y, m, d, h, n, _] = civil(t);
    format!("{y:04}-{m:02}-{d:02} {h:02}:{n:02} UTC")
}
/// The present moment in the form documents use.
pub(crate) fn now() -> String {
    let [y, m, d, h, n, s] = civil(SystemTime::now());
    format!("D:{y:04}{m:02}{d:02}{h:02}{n:02}{s:02}Z")
}
/// A document date in plain digits, in UTC.
pub(crate) fn tidy_date(s: &str) -> Option<String> {
    from_pdf_date(s).map(readable)
}
/// A document date such as `D:20260131093000+01'00'`, in UTC.
fn from_pdf_date(s: &str) -> Option<SystemTime> {
    let b = s.trim_start_matches("D:").as_bytes();
    let n = |i: usize, l: usize, or: i64| {
        b.get(i..i + l)
            .map_or(Some(or), |x| std::str::from_utf8(x).ok()?.parse::<i64>().ok())
    };
    let (y, m, d) = (n(0, 4, -1)?, n(4, 2, 1)?, n(6, 2, 1)?);
    if !(1970..=9999).contains(&y) || !(1..=12).contains(&m) || !(1..=31).contains(&d) {
        return None;
    }
    let (yy, mm) = if m <= 2 { (y - 1, m + 9) } else { (y, m - 3) };
    let days = yy / 400 * 146_097 + (yy % 400) * 365 + (yy % 400) / 4 - (yy % 400) / 100 + (153 * mm + 2) / 5 + d
        - 1
        - 719_468;
    let zone = match b.get(14) {
        Some(c @ (b'+' | b'-')) => (n(15, 2, 0)? * 60 + n(18, 2, 0)?) * if *c == b'+' { 60 } else { -60 },
        _ => 0,
    };
    UNIX_EPOCH.checked_add(Duration::from_secs(
        u64::try_from(days * 86400 + n(8, 2, 0)? * 3600 + n(10, 2, 0)? * 60 + n(12, 2, 0)? - zone).ok()?,
    ))
}

/// The most readable name in a certificate subject.
fn person(n: &x509_cert::name::Name) -> String {
    let s = n.to_string();
    let part = |k: &str| {
        s.split(',')
            .rev()
            .find_map(|p| p.trim().strip_prefix(k).map(str::to_owned))
    };
    part("CN=").or_else(|| part("O=")).unwrap_or(s).replace('\\', "")
}

fn put(out: &mut Vec<u8>, at: &mut Vec<(ObjectId, usize)>, id: ObjectId, body: &Object) -> Result<()> {
    at.push((id, out.len()));
    let _ = writeln!(out, "{} {} obj", id.0, id.1);
    Writer::write_object(out, body).map_err(|_| FfError::damaged("the signature could not be written"))?;
    out.extend(b"\nendobj\n");
    Ok(())
}
fn last_xref(b: &[u8]) -> Option<usize> {
    let i = b.windows(9).rposition(|w| w == b"startxref")? + 9;
    std::str::from_utf8(&b[i..b.len().min(i + 30)])
        .ok()?
        .split_whitespace()
        .next()?
        .parse()
        .ok()
        .filter(|p| *p < b.len())
}

/// Signs a document without altering any existing byte of it.
pub fn sign(source: &[u8], who: &Identity, note: &Note) -> Result<Vec<u8>> {
    let view = Doc::open(source, None)?;
    if view.was_encrypted {
        return Err(FfError::invalid("remove the password before signing"));
    }
    if view.catalog()?.has(b"Perms")
        && verify(source).iter().any(|s| s.integrity != Integrity::Broken)
        && certified(&view)
    {
        return Err(FfError::invalid(
            "the author certified this document against further changes",
        ));
    }
    // A damaged or offset cross-reference cannot be extended, so such files are rewritten first.
    let clean = source.starts_with(b"%PDF-") && !view.recovered && last_xref(source).is_some();
    if !clean && !verify(source).is_empty() {
        return Err(FfError::damaged("the document's index"));
    }
    let base: std::borrow::Cow<[u8]> = if clean {
        source.into()
    } else {
        Doc::open(source, None)?.save()?.into()
    };
    let raw = lopdf::Document::load_mem(&base).map_err(err)?;
    let known = raw.max_id;
    let mut doc = Doc {
        d: raw,
        warnings: vec![],
        may_edit: true,
        was_encrypted: false,
        recovered: false,
        repacked: false,
    };
    let pages: Vec<ObjectId> = doc.d.get_pages().into_values().collect();
    let at = note.place.map_or(0, |p| p.0);
    let page = *pages
        .get(at)
        .ok_or_else(|| FfError::invalid(format!("page {} does not exist", at + 1)))?;
    let signer = person(who.chain[0].tbs_certificate().subject());

    // Fields and names
    let form = doc.sub(doc.catalog()?, "AcroForm").cloned().unwrap_or_default();
    let mut fields = doc
        .key(&form, "Fields")
        .and_then(|a| a.as_array().ok())
        .cloned()
        .unwrap_or_default();
    let taken: Vec<String> = doc
        .d
        .objects
        .values()
        .filter_map(|o| doc.key(o.as_dict().ok()?, "T").and_then(read_text))
        .collect();
    let field = (1..)
        .map(|n| format!("Signature{n}"))
        .find(|n| !taken.contains(n))
        .unwrap_or_default();
    let mut widget = Dictionary::from_iter([
        ("Type", name("Annot")),
        ("Subtype", name("Widget")),
        ("FT", name("Sig")),
        ("T", text(&field)),
        ("F", 132.into()),
        ("P", page.into()),
        ("Rect", rect([0.0; 4])),
    ]);
    if let Some((i, a)) = note.place {
        if a.w < 40.0 || a.h < 16.0 {
            return Err(FfError::invalid("draw a larger area for the signature"));
        }
        let g = view.geo(view.page(i)?)?;
        widget.set("Rect", rect(g.area_to_user(&a)));
        let (w, h) = (a.w as f64, a.h as f64);
        let mut lines = vec![signer.clone(), readable(note.when)];
        lines.extend(
            [note.reason, note.location]
                .into_iter()
                .filter(|s| !s.trim().is_empty())
                .map(str::to_owned),
        );
        let (mut fonts, mut cv) = (
            Fonts::default(),
            Canvas {
                ops: format!("0.6 G 0.75 w 0.4 0.4 {:.2} {:.2} re S\n", w - 0.8, h - 0.8),
                ..Default::default()
            },
        );
        let step = (h - 6.0) / (lines.len() as f64 + 0.35);
        let mut y = h - 3.0;
        for (n, l) in lines.iter().enumerate() {
            let (style, k) = (Style::bold(n == 0), if n == 0 { 1.35 } else { 1.0 });
            let size = (step * k * 0.8)
                .min((w - 10.0) / fonts.width(l, style)?.max(0.1))
                .min(if n == 0 { 16.0 } else { 11.0 });
            y -= step * k;
            cv.line(
                &mut doc,
                &mut fonts,
                l,
                style,
                size,
                "0.1 0.1 0.1",
                Matrix::translate(5.0, y + step * 0.25),
            )?;
        }
        fonts.finish(&mut doc)?;
        let look = cv.form(&mut doc, [0.0, 0.0, w, h]);
        // Page rotation turns the note too; its own matrix turns it back.
        if g.rotation != 0 {
            if let Ok(Object::Stream(s)) = doc.d.get_object_mut(look) {
                s.dict.set(
                    "Matrix",
                    Object::Array(
                        Matrix::rotate(g.rotation as f64)
                            .0
                            .iter()
                            .map(|v| Object::Real(*v))
                            .collect(),
                    ),
                );
            }
        }
        widget.set("AP", Dictionary::from_iter([("N", look.into())]));
    }
    let value = doc.d.new_object_id();
    widget.set("V", value);
    let widget = doc.d.add_object(widget);
    fields.push(widget.into());
    let mut form = form;
    form.set("Fields", Object::Array(fields));
    form.set("SigFlags", 3);
    let root = doc.root_id()?;
    let mut cat = doc.catalog()?.clone();
    cat.set("AcroForm", form);
    let mut p = doc.dict(page)?.clone();
    let mut annots = doc
        .key(&p, "Annots")
        .and_then(|a| a.as_array().ok())
        .cloned()
        .unwrap_or_default();
    annots.push(widget.into());
    p.set("Annots", Object::Array(annots));

    // The update: new objects, the two changed ones, then the signature with room left for its value.
    let (mut out, mut at) = (base.to_vec(), vec![]);
    if out.last() != Some(&b'\n') {
        out.push(b'\n');
    }
    let fresh: Vec<ObjectId> = doc.d.objects.keys().filter(|i| i.0 > known).copied().collect();
    for id in fresh {
        put(&mut out, &mut at, id, &doc.d.objects[&id])?;
    }
    put(&mut out, &mut at, root, &Object::Dictionary(cat))?;
    put(&mut out, &mut at, page, &Object::Dictionary(p))?;
    let room = 2
        * (who
            .chain
            .iter()
            .filter_map(|c| c.to_der().ok())
            .map(|c| c.len())
            .sum::<usize>()
            + 4096);
    let [y, m, d, h, n, s] = civil(note.when);
    let mut v = Dictionary::from_iter([
        ("Type", name("Sig")),
        ("Filter", name("Adobe.PPKLite")),
        ("SubFilter", name("ETSI.CAdES.detached")),
        (
            "M",
            Object::string_literal(format!("D:{y:04}{m:02}{d:02}{h:02}{n:02}{s:02}Z")),
        ),
    ]);
    if !note.reason.trim().is_empty() {
        v.set("Reason", text(note.reason.trim()));
    }
    if !note.location.trim().is_empty() {
        v.set("Location", text(note.location.trim()));
    }
    at.push((value, out.len()));
    let _ = writeln!(out, "{} {} obj", value.0, value.1);
    let start = out.len();
    Writer::write_object(&mut out, &Object::Dictionary(v))
        .map_err(|_| FfError::damaged("the signature could not be written"))?;
    let end = out
        .windows(2)
        .rposition(|w| w == b">>")
        .filter(|e| *e > start)
        .ok_or_else(|| FfError::damaged("the signature could not be written"))?;
    out.truncate(end);
    out.extend(b"/ByteRange [0 ");
    let range = out.len();
    out.extend(vec![b' '; 3 * DIGITS + 2]);
    out.extend(b"]/Contents ");
    let hole = out.len();
    out.push(b'<');
    out.extend(vec![b'0'; room]);
    out.extend(b">>>\nendobj\n");
    let after = hole + room + 2;
    index(&mut out, &mut at, &base, &doc, root)?;
    let numbers = format!("{hole} {after} {}", out.len() - after);
    out[range..range + numbers.len()].copy_from_slice(numbers.as_bytes());
    let mut sha = Sha256::new();
    sha.update(&out[..hole]);
    sha.update(&out[after..]);
    let message = who.message(&sha.finalize())?;
    let hex: String = message.iter().map(|b| format!("{b:02x}")).collect();
    if hex.len() > room {
        return Err(FfError::invalid("this certificate chain is too large"));
    }
    out[hole + 1..hole + 1 + hex.len()].copy_from_slice(hex.as_bytes());

    let made = verify(&out);
    if !made
        .iter()
        .any(|s| s.integrity == Integrity::Intact && !s.later_changes)
    {
        return Err(FfError::verify("the new signature did not pass its own check"));
    }
    Ok(out)
}

/// Writes the update's cross-reference in the same style as the one it extends.
fn index(out: &mut Vec<u8>, at: &mut Vec<(ObjectId, usize)>, base: &[u8], doc: &Doc, root: ObjectId) -> Result<()> {
    let prev = last_xref(base).ok_or_else(|| FfError::damaged("the document's index"))?;
    let table = base[prev..].trim_ascii_start().starts_with(b"xref");
    let start = out.len();
    let next = doc.d.max_id + 1;
    let mut t = Dictionary::from_iter([("Root", Object::Reference(root)), ("Prev", (prev as i64).into())]);
    for k in ["Info", "ID"] {
        if let Ok(v) = doc.d.trailer.get(k.as_bytes()) {
            t.set(k, v.clone());
        }
    }
    if !table {
        at.push(((next, 0), start));
    }
    at.sort_unstable();
    let mut groups: Vec<Vec<(ObjectId, usize)>> = vec![];
    for x in at.iter() {
        match groups.last_mut() {
            Some(g) if g[g.len() - 1].0 .0 + 1 == x.0 .0 => g.push(*x),
            _ => groups.push(vec![*x]),
        }
    }
    if table {
        out.extend(b"xref\n");
        for g in &groups {
            let _ = writeln!(out, "{} {}", g[0].0 .0, g.len());
            for ((_, generation), offset) in g {
                let _ = write!(out, "{offset:010} {generation:05} n\r\n");
            }
        }
        t.set("Size", next as i64);
        out.extend(b"trailer\n");
        Writer::write_object(out, &Object::Dictionary(t))
            .map_err(|_| FfError::damaged("the signature could not be written"))?;
    } else {
        let mut rows = vec![];
        for ((_, generation), offset) in at.iter() {
            rows.push(1);
            rows.extend((*offset as u64).to_be_bytes());
            rows.extend(generation.to_be_bytes());
        }
        t.set("Type", name("XRef"));
        t.set("Size", (next + 1) as i64);
        t.set("W", Object::Array(vec![1.into(), 8.into(), 2.into()]));
        t.set(
            "Index",
            Object::Array(
                groups
                    .iter()
                    .flat_map(|g| [Object::Integer(g[0].0 .0 as i64), Object::Integer(g.len() as i64)])
                    .collect(),
            ),
        );
        let _ = writeln!(out, "{next} 0 obj");
        Writer::write_object(out, &Object::Stream(lopdf::Stream::new(t, rows)))
            .map_err(|_| FfError::damaged("the signature could not be written"))?;
        out.extend(b"\nendobj");
    }
    let _ = write!(out, "\nstartxref\n{start}\n%%EOF\n");
    Ok(())
}

/// Whether a certifying signature forbids every change.
fn certified(doc: &Doc) -> bool {
    let get = || {
        let sig = doc.sub(doc.sub(doc.catalog().ok()?, "Perms")?, "DocMDP")?;
        let refs = doc.key(sig, "Reference")?.as_array().ok()?;
        refs.iter().find_map(|r| {
            doc.key(doc.sub(doc.get(r).as_dict().ok()?, "TransformParams")?, "P")
                .and_then(crate::doc::num)
        })
    };
    get() == Some(1.0)
}

/// Checks every signature in a document.
pub fn verify(source: &[u8]) -> Vec<SignatureInfo> {
    let Ok(d) = lopdf::Document::load_mem(source) else {
        return vec![];
    };
    let mut found: Vec<(usize, SignatureInfo)> = d
        .objects
        .values()
        .filter_map(|o| o.as_dict().ok())
        .filter(|v| v.has(b"ByteRange") && v.has(b"Contents"))
        .map(|v| one(source, &d, v))
        .collect();
    found.sort_by_key(|f| f.0);
    found.into_iter().map(|f| f.1).collect()
}

fn one(source: &[u8], d: &lopdf::Document, v: &Dictionary) -> (usize, SignatureInfo) {
    let string = |k: &[u8]| {
        v.get(k)
            .ok()
            .map(|o| d.dereference(o).map_or(o, |x| x.1))
            .and_then(read_text)
            .unwrap_or_default()
    };
    let when = from_pdf_date(&string(b"M"));
    let mut s = SignatureInfo {
        signer: String::new(),
        issuer: String::new(),
        self_signed: false,
        signed_at: when.map(readable),
        valid_until: None,
        in_date: false,
        reason: string(b"Reason"),
        integrity: Integrity::Broken,
        later_changes: false,
    };
    let range: Vec<usize> = v
        .get(b"ByteRange")
        .and_then(Object::as_array)
        .map(|a| a.iter().filter_map(|n| n.as_i64().ok()?.try_into().ok()).collect())
        .unwrap_or_default();
    let Ok(Object::String(contents, StringFormat::Hexadecimal)) = v.get(b"Contents") else {
        return (0, s);
    };
    let [zero, a, b, c] = range[..] else { return (0, s) };
    let end = b.saturating_add(c);
    // The gap must be exactly this signature's own value; otherwise unsigned content could hide in it.
    let whole = zero == 0 && a < b && end <= source.len() && source[a] == b'<' && source[b - 1] == b'>' && {
        let hex: Vec<u8> = source[a + 1..b - 1]
            .iter()
            .copied()
            .filter(|x| !x.is_ascii_whitespace())
            .collect();
        hex.len().div_ceil(2) == contents.len()
            && hex.chunks(2).zip(contents).all(|(h, v)| {
                std::str::from_utf8(h)
                    .ok()
                    .and_then(|h| u8::from_str_radix(h, 16).ok())
                    .is_some_and(|x| (if h.len() == 1 { x << 4 } else { x }) == *v)
            })
    };
    if !whole {
        return (end, s);
    }
    s.later_changes = source[end..].iter().any(|x| !x.is_ascii_whitespace());
    let kind = v.get(b"SubFilter").and_then(Object::as_name).unwrap_or(b"");
    if !matches!(kind, b"adbe.pkcs7.detached" | b"ETSI.CAdES.detached") {
        s.integrity = Integrity::Unsupported;
        return (end, s);
    }
    s.integrity = message(
        contents,
        &[&source[..a], &source[b..end]],
        &mut s,
        when.unwrap_or_else(SystemTime::now),
    )
    .unwrap_or(Integrity::Unsupported);
    (end, s)
}

fn hash(alg: &ObjectIdentifier, parts: &[&[u8]]) -> Option<Vec<u8>> {
    fn go<D: Digest>(parts: &[&[u8]]) -> Vec<u8> {
        let mut h = D::new();
        parts.iter().for_each(|p| h.update(p));
        h.finalize().to_vec()
    }
    Some(match *alg {
        SHA1 => go::<sha1::Sha1>(parts),
        SHA256 => go::<Sha256>(parts),
        SHA384 => go::<Sha384>(parts),
        SHA512 => go::<Sha512>(parts),
        _ => return None,
    })
}

/// `None` when the message uses something this code does not understand.
fn message(contents: &[u8], parts: &[&[u8]], s: &mut SignatureInfo, when: SystemTime) -> Option<Integrity> {
    // Contents are padded with zeros after the message.
    let head = contents.get(1).copied()?;
    let len = if head < 0x80 {
        2 + head as usize
    } else {
        let n = (head & 0x7F) as usize;
        if !(1..=4).contains(&n) {
            return None;
        }
        2 + n + contents.get(2..2 + n)?.iter().fold(0usize, |a, b| a << 8 | *b as usize)
    };
    if contents.get(len..)?.iter().any(|b| *b != 0) {
        return Some(Integrity::Broken);
    }
    let info = ContentInfo::from_der(contents.get(..len)?).ok()?;
    if info.content_type != SIGNED {
        return None;
    }
    let data: SignedData = info.content.decode_as().ok()?;
    let who = data.signer_infos.0.iter().next()?;
    let certs: Vec<&Certificate> = data
        .certificates
        .iter()
        .flat_map(|c| c.0.iter())
        .filter_map(|c| match c {
            CertificateChoices::Certificate(c) => Some(c),
            _ => None,
        })
        .collect();
    let cert = certs
        .iter()
        .find(|c| match &who.sid {
            SignerIdentifier::IssuerAndSerialNumber(i) => {
                c.tbs_certificate().issuer() == &i.issuer && c.tbs_certificate().serial_number() == &i.serial_number
            }
            SignerIdentifier::SubjectKeyIdentifier(k) => c
                .tbs_certificate()
                .get_extension::<x509_cert::ext::pkix::SubjectKeyIdentifier>()
                .ok()
                .flatten()
                .is_some_and(|x| x.1 == *k),
        })?
        .tbs_certificate();
    s.signer = person(cert.subject());
    s.issuer = person(cert.issuer());
    s.self_signed = cert.subject() == cert.issuer();
    let (from, to) = (
        cert.validity().not_before.to_system_time(),
        cert.validity().not_after.to_system_time(),
    );
    s.valid_until = Some(readable(to));
    s.in_date = from <= when && when <= to;

    let digest = hash(&who.digest_alg.oid, parts)?;
    let signed = match &who.signed_attrs {
        None => digest,
        Some(attrs) => {
            let value = |o| attrs.iter().find(|a| a.oid == o).and_then(|a| a.values.iter().next());
            let claimed: OctetString = value(MESSAGE_DIGEST)?.decode_as().ok()?;
            if claimed.as_bytes() != digest {
                return Some(Integrity::Broken);
            }
            hash(&who.digest_alg.oid, &[&attrs.to_der().ok()?])?
        }
    };
    let key = cert.subject_public_key_info();
    let spki = key.to_der().ok()?;
    let sig = who.signature.as_bytes();
    let ok = match key.algorithm.oid {
        RSA | RSA_PSS => {
            let k = rsa::PublicKey::from_public_key_der(&spki).ok()?;
            let pss = who.signature_algorithm.oid == RSA_PSS;
            match (who.digest_alg.oid, pss) {
                (SHA1, false) => k.verify(rsa::Pkcs1v15Sign::new::<sha1::Sha1>(), &signed, sig),
                (SHA256, false) => k.verify(rsa::Pkcs1v15Sign::new::<Sha256>(), &signed, sig),
                (SHA384, false) => k.verify(rsa::Pkcs1v15Sign::new::<Sha384>(), &signed, sig),
                (SHA512, false) => k.verify(rsa::Pkcs1v15Sign::new::<Sha512>(), &signed, sig),
                (SHA256, true) => k.verify(rsa::Pss::<Sha256>::new(), &signed, sig),
                (SHA384, true) => k.verify(rsa::Pss::<Sha384>::new(), &signed, sig),
                (SHA512, true) => k.verify(rsa::Pss::<Sha512>::new(), &signed, sig),
                _ => return None,
            }
            .is_ok()
        }
        EC => match key
            .algorithm
            .parameters
            .as_ref()?
            .decode_as::<ObjectIdentifier>()
            .ok()?
        {
            P256 => p256::ecdsa::VerifyingKey::from_public_key_der(&spki)
                .ok()?
                .verify_prehash(&signed, &p256::ecdsa::Signature::from_der(sig).ok()?)
                .is_ok(),
            P384 => p384::ecdsa::VerifyingKey::from_public_key_der(&spki)
                .ok()?
                .verify_prehash(&signed, &p384::ecdsa::Signature::from_der(sig).ok()?)
                .is_ok(),
            _ => return None,
        },
        _ => return None,
    };
    Some(if ok { Integrity::Intact } else { Integrity::Broken })
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn dates_survive_a_round_trip() {
        for s in [0u64, 951_782_400, 1_709_164_800, 1_767_225_599, 4_102_444_800] {
            let t = UNIX_EPOCH + Duration::from_secs(s);
            let [y, m, d, h, n, x] = civil(t);
            assert_eq!(
                from_pdf_date(&format!("D:{y:04}{m:02}{d:02}{h:02}{n:02}{x:02}Z")),
                Some(t)
            );
        }
        assert_eq!(
            from_pdf_date("D:20260131093000+01'00'").map(readable).as_deref(),
            Some("2026-01-31 08:30 UTC")
        );
        assert_eq!(from_pdf_date("yesterday"), None);
    }
}
