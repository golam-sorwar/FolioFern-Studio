//! Certificate signatures: added as an incremental update so earlier signatures stay intact,
//! and checked without contacting anyone. Trust is only stated for certificates the person chose to trust.
use crate::{
    changes,
    doc::{err, name, read_text, rect, text, Doc},
    draw::Canvas,
    font::{Fonts, Style},
    geom::Matrix,
    trust,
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
use ff_core::{Area, FfError, Integrity, Result, SignatureInfo, TimeStamp};
use lopdf::{Dictionary, Object, ObjectId, StringFormat, Writer};
use p12_keystore::{KeyStore, KeyStoreEntry, Pkcs12ImportPolicy};
use p256::ecdsa::signature::hazmat::{PrehashSigner, PrehashVerifier};
use rsa::pkcs8::{DecodePrivateKey, DecodePublicKey};
use sha2::{Digest, Sha256, Sha384, Sha512};
use std::{
    io::Write,
    time::{Duration, SystemTime, UNIX_EPOCH},
};
use x509_cert::{
    attr::Attribute,
    crl::CertificateList,
    spki::{AlgorithmIdentifierOwned, SubjectPublicKeyInfoOwned},
    Certificate,
};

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
const TIME_TOKEN: ObjectIdentifier = oid("1.2.840.113549.1.9.16.2.14");
const TIME_INFO: ObjectIdentifier = oid("1.2.840.113549.1.9.16.1.4");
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

/// Less common wishes for a signature.
#[derive(Default)]
pub struct Extra<'a> {
    /// An empty signature field to use, which also gives the place.
    pub field: Option<&'a str>,
    /// Certifies the document: 1 allows no change, 2 filling in and signing, 3 comments too.
    pub certify: Option<u8>,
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
pub(crate) fn person(n: &x509_cert::name::Name) -> String {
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
    sign_with(source, who, note, &Extra::default())
}
pub fn sign_with(source: &[u8], who: &Identity, note: &Note, extra: &Extra) -> Result<Vec<u8>> {
    let view = Doc::open(source, None)?;
    if let Some(p) = extra.certify {
        if !(1..=3).contains(&p) {
            return Err(FfError::invalid("choose which later changes are allowed"));
        }
        if crate::inspect::is_signed(&view) {
            return Err(FfError::invalid("only the first signature can certify a document"));
        }
    }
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
    let own = match extra.field.map(str::trim).filter(|f| !f.is_empty()) {
        None => None,
        Some(n) => {
            let f = crate::forms::load(&doc)
                .into_iter()
                .find(|f| f.name == n && f.ty == b"Sig")
                .ok_or_else(|| FfError::invalid(format!("there is no signature field named “{n}”")))?;
            if doc.dict(f.id)?.has(b"V") {
                return Err(FfError::invalid(format!("“{n}” is signed already")));
            }
            // The usual form, where the field and its place are one object.
            if f.widgets != [f.id] {
                return Err(FfError::invalid(format!(
                    "“{n}” has several places; sign without a field"
                )));
            }
            Some(f.id)
        }
    };
    let mut place = note.place;
    if let Some(id) = own {
        let is_mine = |p: &ObjectId| {
            doc.dict(*p)
                .ok()
                .and_then(|p| doc.key(p, "Annots"))
                .and_then(|a| a.as_array().ok())
                .is_some_and(|a| a.iter().any(|o| o.as_reference().is_ok_and(|r| r == id)))
        };
        let at = pages.iter().position(is_mine).unwrap_or(0);
        place = doc
            .rect_of(doc.dict(id)?, "Rect")
            .filter(|r| r[2] - r[0] > 1.0 && r[3] - r[1] > 1.0)
            .and_then(|r| Some((at, view.geo(view.page(at).ok()?).ok()?.user_to_area(r))));
    }
    let at = place.map_or(0, |p| p.0);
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
    if let Some(id) = own {
        let old = doc.dict(id)?.clone();
        for (k, v) in old.iter().filter(|(k, _)| *k != b"AP" && *k != b"P") {
            widget.set(k.clone(), v.clone());
        }
    }
    if let Some((i, a)) = place {
        if a.w < 40.0 || a.h < 16.0 {
            return Err(FfError::invalid("draw a larger area for the signature"));
        }
        let g = view.geo(view.page(i)?)?;
        if own.is_none() {
            widget.set("Rect", rect(g.area_to_user(&a)));
        }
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
    let widget = match own {
        Some(id) => {
            doc.d.objects.insert(id, Object::Dictionary(widget));
            id
        }
        None => {
            let id = doc.d.add_object(widget);
            fields.push(id.into());
            id
        }
    };
    let mut form = form;
    form.set("Fields", Object::Array(fields));
    form.set("SigFlags", 3);
    let root = doc.root_id()?;
    let mut cat = doc.catalog()?.clone();
    cat.set("AcroForm", form);
    if extra.certify.is_some() {
        cat.set("Perms", Dictionary::from_iter([("DocMDP", value.into())]));
    }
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
    match own {
        Some(id) => put(&mut out, &mut at, id, &doc.d.objects[&id])?,
        None => put(&mut out, &mut at, page, &Object::Dictionary(p))?,
    }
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
    if let Some(p) = extra.certify {
        let rules = Dictionary::from_iter([
            ("Type", name("TransformParams")),
            ("P", (p as i64).into()),
            ("V", name("1.2")),
        ]);
        v.set(
            "Reference",
            Object::Array(vec![Object::Dictionary(Dictionary::from_iter([
                ("Type", name("SigRef")),
                ("TransformMethod", name("DocMDP")),
                ("TransformParams", Object::Dictionary(rules)),
            ]))]),
        );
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

/// Checks every signature in a document, without anyone to trust.
pub fn verify(source: &[u8]) -> Vec<SignatureInfo> {
    verify_with(source, &[])
}
/// What a document brings along for checking its signatures.
struct Evidence<'a> {
    certs: Vec<Certificate>,
    lists: Vec<CertificateList>,
    trusted: &'a [Certificate],
}
fn evidence<'a>(d: &lopdf::Document, trusted: &'a [Certificate]) -> Evidence<'a> {
    let dss = || {
        d.dereference(d.catalog().ok()?.get(b"DSS").ok()?)
            .ok()?
            .1
            .as_dict()
            .ok()
    };
    let streams = |k: &[u8]| -> Vec<Vec<u8>> {
        dss()
            .and_then(|s| d.dereference(s.get(k).ok()?).ok()?.1.as_array().ok())
            .into_iter()
            .flatten()
            .take(1000)
            .filter_map(|o| {
                let s = d.dereference(o).ok()?.1.as_stream().ok()?;
                s.get_plain_content_with_limit(16 << 20).ok()
            })
            .collect()
    };
    Evidence {
        certs: streams(b"Certs")
            .iter()
            .filter_map(|b| Certificate::from_der(b).ok())
            .collect(),
        lists: streams(b"CRLs")
            .iter()
            .filter_map(|b| CertificateList::from_der(b).ok())
            .collect(),
        trusted,
    }
}
/// Checks every signature, following certificates to those in `trusted`.
pub fn verify_with(source: &[u8], trusted: &[Certificate]) -> Vec<SignatureInfo> {
    let Ok(d) = lopdf::Document::load_mem(source) else {
        return vec![];
    };
    let e = evidence(&d, trusted);
    let mut found: Vec<(usize, SignatureInfo)> = d
        .objects
        .values()
        .filter_map(|o| o.as_dict().ok())
        .filter(|v| v.has(b"ByteRange") && v.has(b"Contents"))
        .map(|v| one(source, &d, v, &e))
        .collect();
    found.sort_by_key(|f| f.0);
    found.into_iter().map(|f| f.1).collect()
}

fn one(source: &[u8], d: &lopdf::Document, v: &Dictionary, e: &Evidence) -> (usize, SignatureInfo) {
    let get = |k: &[u8]| v.get(k).ok().map(|o| d.dereference(o).map_or(o, |x| x.1));
    let string = |k: &[u8]| get(k).and_then(read_text).unwrap_or_default();
    let when = from_pdf_date(&string(b"M"));
    let kind = v.get(b"SubFilter").and_then(Object::as_name).unwrap_or(b"");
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
        version: 0,
        versions: crate::clean::earlier(source) + 1,
        covered: 0,
        additions: None,
        certified: None,
        allowed: None,
        trust: Default::default(),
        chain: vec![],
        revoked: Default::default(),
        stamp: None,
        is_stamp: kind == b"ETSI.RFC3161",
    };
    s.certified = get(b"Reference").and_then(|a| {
        a.as_array().ok()?.iter().find_map(|r| {
            let r = d.dereference(r).ok()?.1.as_dict().ok()?;
            let named = r.get(b"TransformMethod").ok()?.as_name().ok()? == b"DocMDP";
            let p = d
                .dereference(r.get(b"TransformParams").ok()?)
                .ok()?
                .1
                .as_dict()
                .ok()
                .and_then(|p| p.get(b"P").ok()?.as_i64().ok())
                .unwrap_or(2);
            named.then_some(p.clamp(1, 3) as u8)
        })
    });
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
    s.covered = (a + c) as u64;
    s.version = crate::clean::earlier(&source[..end]) + 1;
    s.later_changes = source[end..].iter().any(|x| !x.is_ascii_whitespace());
    s.additions = if s.later_changes {
        changes::since(source, end, d)
    } else {
        Some(vec![])
    };
    s.allowed = s
        .certified
        .zip(s.additions.as_deref())
        .map(|(p, a)| changes::within(p, a));
    let parts = [&source[..a], &source[b..end]];
    let now = when.unwrap_or_else(SystemTime::now);
    if s.is_stamp {
        match token(contents, &parts, e) {
            Some(t) => {
                s.signer = t.authority.clone();
                s.signed_at = Some(t.time.clone());
                s.integrity = t.integrity;
                s.trust = t.trust;
                s.stamp = Some(t);
            }
            None => s.integrity = Integrity::Unsupported,
        }
        return (end, s);
    }
    if !matches!(kind, b"adbe.pkcs7.detached" | b"ETSI.CAdES.detached") {
        s.integrity = Integrity::Unsupported;
        return (end, s);
    }
    s.integrity = message(contents, &parts, &mut s, now, e).unwrap_or(Integrity::Unsupported);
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

/// The hash that a certificate's own signature is made over.
pub(crate) fn hash_of(alg: &AlgorithmIdentifierOwned, data: &[u8]) -> Option<Vec<u8>> {
    let id = match alg.oid.to_string().as_str() {
        "1.2.840.113549.1.1.5" | "1.2.840.10045.4.1" => SHA1,
        "1.2.840.113549.1.1.11" | "1.2.840.10045.4.3.2" => SHA256,
        "1.2.840.113549.1.1.12" | "1.2.840.10045.4.3.3" => SHA384,
        "1.2.840.113549.1.1.13" | "1.2.840.10045.4.3.4" => SHA512,
        // The parameters name the hash; its length tells which one the key check needs.
        "1.2.840.113549.1.1.10" => {
            let p = alg.parameters.as_ref()?.to_der().ok()?;
            [SHA256, SHA384, SHA512].into_iter().find(|o| {
                let o = o.to_der().unwrap_or_default();
                p.windows(o.len()).any(|w| w == o)
            })?
        }
        _ => return None,
    };
    hash(&id, &[data])
}
/// Whether a signature over a hash was made with a key. `None` for methods this code does not know.
pub(crate) fn checks(
    key: &SubjectPublicKeyInfoOwned,
    alg: &AlgorithmIdentifierOwned,
    signed: &[u8],
    sig: &[u8],
) -> Option<bool> {
    let spki = key.to_der().ok()?;
    Some(match key.algorithm.oid {
        RSA | RSA_PSS => {
            let k = rsa::PublicKey::from_public_key_der(&spki).ok()?;
            match (signed.len(), alg.oid == RSA_PSS) {
                (20, false) => k.verify(rsa::Pkcs1v15Sign::new::<sha1::Sha1>(), signed, sig),
                (32, false) => k.verify(rsa::Pkcs1v15Sign::new::<Sha256>(), signed, sig),
                (48, false) => k.verify(rsa::Pkcs1v15Sign::new::<Sha384>(), signed, sig),
                (64, false) => k.verify(rsa::Pkcs1v15Sign::new::<Sha512>(), signed, sig),
                (32, true) => k.verify(rsa::Pss::<Sha256>::new(), signed, sig),
                (48, true) => k.verify(rsa::Pss::<Sha384>::new(), signed, sig),
                (64, true) => k.verify(rsa::Pss::<Sha512>::new(), signed, sig),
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
                .verify_prehash(signed, &p256::ecdsa::Signature::from_der(sig).ok()?)
                .is_ok(),
            P384 => p384::ecdsa::VerifyingKey::from_public_key_der(&spki)
                .ok()?
                .verify_prehash(signed, &p384::ecdsa::Signature::from_der(sig).ok()?)
                .is_ok(),
            _ => return None,
        },
        _ => return None,
    })
}

/// A signed message taken apart, with the certificate that made it.
struct Opened {
    data: SignedData,
    who: SignerInfo,
    cert: Certificate,
    certs: Vec<Certificate>,
    lists: Vec<CertificateList>,
}
/// `None` when the message uses something this code does not understand.
fn open(contents: &[u8]) -> Option<std::result::Result<Opened, Integrity>> {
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
        return Some(Err(Integrity::Broken));
    }
    let info = ContentInfo::from_der(contents.get(..len)?).ok()?;
    if info.content_type != SIGNED {
        return None;
    }
    let data: SignedData = info.content.decode_as().ok()?;
    let who = data.signer_infos.0.iter().next()?.clone();
    let certs: Vec<Certificate> = data
        .certificates
        .iter()
        .flat_map(|c| c.0.iter())
        .filter_map(|c| match c {
            CertificateChoices::Certificate(c) => Some(c.clone()),
            _ => None,
        })
        .collect();
    let lists = data
        .crls
        .iter()
        .flat_map(|c| c.0.iter())
        .filter_map(|c| CertificateList::from_der(&c.to_der().ok()?).ok())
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
        .clone();
    Some(Ok(Opened {
        data,
        who,
        cert,
        certs,
        lists,
    }))
}
impl Opened {
    fn integrity(&self, parts: &[&[u8]]) -> Option<Integrity> {
        let who = &self.who;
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
        let ok = checks(
            self.cert.tbs_certificate().subject_public_key_info(),
            &who.signature_algorithm,
            &signed,
            who.signature.as_bytes(),
        )?;
        Some(if ok { Integrity::Intact } else { Integrity::Broken })
    }
}

fn message(
    contents: &[u8],
    parts: &[&[u8]],
    s: &mut SignatureInfo,
    when: SystemTime,
    e: &Evidence,
) -> Option<Integrity> {
    let m = match open(contents)? {
        Ok(m) => m,
        Err(i) => return Some(i),
    };
    let cert = m.cert.tbs_certificate();
    s.signer = person(cert.subject());
    s.issuer = person(cert.issuer());
    s.self_signed = cert.subject() == cert.issuer();
    let (from, to) = (
        cert.validity().not_before.to_system_time(),
        cert.validity().not_after.to_system_time(),
    );
    s.valid_until = Some(readable(to));
    s.in_date = from <= when && when <= to;
    s.stamp = m
        .who
        .unsigned_attrs
        .iter()
        .flat_map(|a| a.iter())
        .find(|a| a.oid == TIME_TOKEN)
        .and_then(|a| {
            token(
                &a.values.iter().next()?.to_der().ok()?,
                &[m.who.signature.as_bytes()],
                e,
            )
        });
    let pool: Vec<Certificate> = m.certs.iter().chain(&e.certs).cloned().collect();
    let v = trust::follow(&m.cert, &pool, e.trusted, when, false);
    s.trust = v.trust;
    s.chain = v.path.iter().map(|c| person(c.tbs_certificate().subject())).collect();
    let lists: Vec<CertificateList> = m.lists.iter().chain(&e.lists).cloned().collect();
    s.revoked = trust::revoked(&v.path, &lists, when);
    m.integrity(parts)
}

/// One element of DER data: its tag, its content and what follows.
fn element(b: &[u8]) -> Option<(u8, &[u8], &[u8])> {
    let (tag, head) = (*b.first()?, *b.get(1)? as usize);
    let (n, at) = if head < 0x80 {
        (head, 2)
    } else {
        let k = head & 0x7F;
        if !(1..=4).contains(&k) {
            return None;
        }
        (b.get(2..2 + k)?.iter().fold(0usize, |a, b| a << 8 | *b as usize), 2 + k)
    };
    let end = at.checked_add(n)?;
    Some((tag, b.get(at..end)?, b.get(end..)?))
}
/// Checks a time stamp that is stored in the document. The time is the authority's, never this computer's.
fn token(contents: &[u8], over: &[&[u8]], e: &Evidence) -> Option<TimeStamp> {
    let m = open(contents)?.ok()?;
    if m.data.encap_content_info.econtent_type != TIME_INFO {
        return None;
    }
    let inner: OctetString = m.data.encap_content_info.econtent.as_ref()?.decode_as().ok()?;
    let info = inner.as_bytes();
    let (_, body, _) = element(info)?;
    let (_, _, rest) = element(body)?; // version
    let (_, _, rest) = element(rest)?; // policy
    let (_, imprint, rest) = element(rest)?;
    let (_, _, rest) = element(rest)?; // serial number
    let (tag, time, _) = element(rest)?;
    let (_, alg, value) = element(imprint)?;
    let (tag2, value, _) = element(value)?;
    if tag != 0x18 || tag2 != 4 {
        return None;
    }
    let (_, oid_body, _) = element(alg)?;
    let digest = [SHA1, SHA256, SHA384, SHA512]
        .into_iter()
        .find(|o| o.as_bytes() == oid_body)
        .and_then(|o| hash(&o, over))?;
    let when = from_pdf_date(std::str::from_utf8(time).ok()?)?;
    let mut integrity = m.integrity(&[info]).unwrap_or(Integrity::Unsupported);
    if integrity == Integrity::Intact && digest != value {
        integrity = Integrity::Broken;
    }
    let pool: Vec<Certificate> = m.certs.iter().chain(&e.certs).cloned().collect();
    Some(TimeStamp {
        time: readable(when),
        authority: person(m.cert.tbs_certificate().subject()),
        integrity,
        trust: trust::follow(&m.cert, &pool, e.trusted, when, true).trust,
    })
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
