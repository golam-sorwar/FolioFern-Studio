//! PDF/A-2b: everything needed to show the pages travels inside the file.
//!
//! The rewrite removes or completes what the standard rules out and refuses what it cannot fix
//! honestly. The finished copy is looked at again before it is given out, and an independent validator
//! has the final word where one is installed.
use crate::{
    doc::{name, num, read_text, text, Doc},
    font, forms, inspect, walk,
};
use ff_core::{FfError, Result};
use lopdf::{Dictionary, Object, ObjectId};

fn is(d: &Dictionary, k: &[u8], v: &[u8]) -> bool {
    d.get(k).and_then(Object::as_name).is_ok_and(|n| n == v)
}
fn sub_name<'a>(doc: &'a Doc, d: &'a Dictionary, k: &str) -> &'a [u8] {
    doc.key(d, k).and_then(|n| n.as_name().ok()).unwrap_or(b"")
}

/// Gives fonts written directly inside a resource list their own object, so every check sees them.
fn separate_fonts(doc: &mut Doc) {
    fn lift(o: &mut Object, new: &mut Vec<Dictionary>, next: u32) {
        let d = match o {
            Object::Array(a) => return a.iter_mut().for_each(|o| lift(o, new, next)),
            Object::Dictionary(d) => d,
            Object::Stream(s) => &mut s.dict,
            _ => return,
        };
        for (k, v) in d.iter_mut() {
            if let (b"Font", Object::Dictionary(list)) = (k.as_slice(), &mut *v) {
                for (_, f) in list.iter_mut() {
                    if let Object::Dictionary(font) = f {
                        new.push(std::mem::take(font));
                        *f = Object::Reference((next + new.len() as u32, 0));
                    }
                }
            }
            lift(v, new, next);
        }
    }
    let (mut new, next) = (vec![], doc.d.max_id);
    doc.d.objects.values_mut().for_each(|o| lift(o, &mut new, next));
    for mut f in new {
        f.set("Type", name("Font"));
        doc.d.add_object(f);
    }
}

/// Fonts whose glyphs are not in the file, as (object, name).
pub fn missing_fonts(doc: &Doc) -> Vec<(ObjectId, String)> {
    let mut v: Vec<_> = doc
        .d
        .objects
        .iter()
        .filter_map(|(id, o)| {
            let d = o.as_dict().ok().filter(|d| d.has_type(b"Font"))?;
            let kind = sub_name(doc, d, "Subtype");
            if matches!(kind, b"Type0" | b"Type3" | b"") {
                return None;
            }
            let held = doc
                .sub(d, "FontDescriptor")
                .is_some_and(|f| [&b"FontFile"[..], b"FontFile2", b"FontFile3"].iter().any(|k| f.has(k)));
            (!held).then(|| (*id, String::from_utf8_lossy(sub_name(doc, d, "BaseFont")).into_owned()))
        })
        .collect();
    v.sort();
    v
}

/// Whether a colour space, however nested, needs CMYK inks.
fn inks(doc: &Doc, o: &Object, depth: u8) -> bool {
    match doc.get(o) {
        Object::Name(n) => n == b"DeviceCMYK" || n == b"CMYK",
        // A profile makes CMYK device independent.
        Object::Array(a) => {
            depth < 6
                && !a.first().is_some_and(|f| f.as_name().is_ok_and(|n| n == b"ICCBased"))
                && a.iter().skip(1).take(3).any(|x| {
                    !matches!(doc.get(x), Object::Dictionary(_) | Object::Stream(_)) && inks(doc, x, depth + 1)
                })
        }
        _ => false,
    }
}
/// Pages and shared drawings painted with uncalibrated CMYK.
pub fn uses_cmyk(doc: &Doc) -> bool {
    let painted = |b: &[u8]| {
        walk::decode(b).is_ok_and(|ops| {
            ops.iter().any(|o| {
                matches!(o.operator.as_str(), "k" | "K")
                    || matches!(o.operator.as_str(), "cs" | "CS")
                        && o.operands
                            .first()
                            .is_some_and(|n| n.as_name().is_ok_and(|n| n == b"DeviceCMYK"))
            })
        })
    };
    if doc
        .page_ids()
        .iter()
        .any(|p| doc.page_content(*p).is_ok_and(|b| painted(&b)))
    {
        return true;
    }
    doc.d.objects.values().any(|o| {
        let d = match o {
            Object::Dictionary(d) => d,
            Object::Stream(s) => {
                if is(&s.dict, b"Subtype", b"Form") && doc.stream_data(s).is_ok_and(|b| painted(&b)) {
                    return true;
                }
                &s.dict
            }
            _ => return false,
        };
        if d.get(b"ColorSpace").is_ok_and(|c| match doc.get(c) {
            Object::Dictionary(spaces) => spaces.iter().any(|(_, v)| inks(doc, v, 0)),
            _ => inks(doc, c, 0),
        }) {
            return true;
        }
        d.get(b"CS").is_ok_and(|c| inks(doc, c, 0))
    })
}

pub fn convert(doc: &mut Doc, substitute: bool) -> Result<()> {
    if uses_cmyk(doc) {
        return Err(FfError::invalid(
            "this document uses print (CMYK) colour without a profile, so its archive colours would be a guess",
        ));
    }
    if doc.sub(doc.catalog()?, "AcroForm").is_some_and(|f| f.has(b"XFA")) {
        return Err(FfError::invalid(
            "dynamic forms cannot be archived; flatten the form first",
        ));
    }
    forms::refresh(doc)?;
    separate_fonts(doc);
    let missing = missing_fonts(doc);
    if let (Some((_, f)), false) = (missing.first(), substitute) {
        return Err(FfError::UnsupportedFont {
            font: f.clone(),
            detail: "it is not included in the file".into(),
        });
    }
    for (id, _) in missing {
        font::embed_standard(doc, id)?;
    }

    let mut removed: Vec<&str> = vec![];
    catalogue(doc, &mut removed)?;
    annotations(doc, &mut removed)?;
    let ids: Vec<ObjectId> = doc.d.objects.keys().copied().collect();
    for id in ids {
        object(doc, id, &mut removed)?;
    }
    description(doc)?;

    let profile = doc.add_stream(
        Dictionary::from_iter([("N", 3.into())]),
        ff_imaging::metadata::srgb_profile()?,
    );
    let intent = Dictionary::from_iter([
        ("Type", name("OutputIntent")),
        ("S", name("GTS_PDFA1")),
        ("OutputConditionIdentifier", Object::string_literal("sRGB IEC61966-2.1")),
        ("Info", Object::string_literal("sRGB IEC61966-2.1")),
        ("DestOutputProfile", profile.into()),
    ]);
    let root = doc.root_id()?;
    doc.dict_mut(root)?
        .set("OutputIntents", Object::Array(vec![intent.into()]));
    if !doc.d.trailer.has(b"ID") {
        let id = Object::String(rand::random::<[u8; 16]>().to_vec(), lopdf::StringFormat::Hexadecimal);
        doc.d.trailer.set("ID", Object::Array(vec![id.clone(), id]));
    }
    doc.d.version = "1.7".into();
    if !removed.is_empty() {
        doc.warn("archive-removed", removed.join(", "));
    }
    Ok(())
}

fn catalogue(doc: &mut Doc, removed: &mut Vec<&str>) -> Result<()> {
    let root = doc.root_id()?;
    let names = doc.sub(doc.catalog()?, "Names").cloned();
    let harmless = doc
        .sub(doc.catalog()?, "OpenAction")
        .is_none_or(|a| matches!(sub_name(doc, a, "S"), b"GoTo"));
    let layers = doc.sub(doc.catalog()?, "OCProperties").cloned();
    let form = doc.sub(doc.catalog()?, "AcroForm").cloned();
    if let Some(mut n) = names {
        if n.remove(b"JavaScript").is_some() {
            removed.push("scripts");
        }
        if n.remove(b"EmbeddedFiles").is_some() {
            removed.push("attachments");
        }
        n.remove(b"AlternatePresentations");
        doc.dict_mut(root)?.set("Names", n);
    }
    let layers = layers.map(|mut l| {
        let tidy = |doc: &Doc, o: &Object, n: usize| {
            let mut c = doc.get(o).as_dict().cloned().unwrap_or_default();
            c.remove(b"AS");
            if !c.has(b"Name") {
                c.set("Name", text(&format!("View {n}")));
            }
            Object::Dictionary(c)
        };
        if let Ok(d) = l.get(b"D") {
            let d = tidy(doc, d, 1);
            l.set("D", d);
        }
        if let Some(c) = doc.key(&l, "Configs").and_then(|c| c.as_array().ok()) {
            let c = c.iter().enumerate().map(|(i, o)| tidy(doc, o, i + 2)).collect();
            l.set("Configs", Object::Array(c));
        }
        l
    });
    let c = doc.dict_mut(root)?;
    if !harmless {
        c.remove(b"OpenAction");
        removed.push("opening actions");
    }
    if c.remove(b"AA").is_some() {
        removed.push("automatic actions");
    }
    if c.remove(b"AF").is_some() && !removed.contains(&"attachments") {
        removed.push("attachments");
    }
    for k in ["Perms", "Requirements", "Version", "NeedsRendering"] {
        c.remove(k.as_bytes());
    }
    if let Some(l) = layers {
        c.set("OCProperties", l);
    }
    if let Some(mut f) = form {
        f.remove(b"NeedAppearances");
        c.set("AcroForm", f);
    }
    Ok(())
}

fn annotations(doc: &mut Doc, removed: &mut Vec<&str>) -> Result<()> {
    let mut hidden = false;
    for p in doc.page_ids() {
        let Some(list) = doc.key(doc.dict(p)?, "Annots").and_then(|a| a.as_array().ok()).cloned() else {
            continue;
        };
        let mut kept = vec![];
        for o in list {
            let Ok(d) = doc.get(&o).as_dict().cloned() else {
                continue;
            };
            let kind = sub_name(doc, &d, "Subtype").to_vec();
            if matches!(
                kind.as_slice(),
                b"Movie" | b"Sound" | b"Screen" | b"3D" | b"RichMedia" | b"FileAttachment"
            ) {
                removed.push("media and attachments");
                continue;
            }
            // Every remaining annotation must be shown, so concealed ones can't stay.
            let flags = doc.key(&d, "F").and_then(num).unwrap_or(0.0) as i64;
            if kind != b"Popup" && flags & (2 | 32) != 0 {
                removed.push("hidden comments and fields");
                hidden = true;
                continue;
            }
            let flat = doc
                .rect_of(&d, "Rect")
                .is_none_or(|r| r[2] - r[0] < 0.01 || r[3] - r[1] < 0.01);
            let mut d = d;
            if !matches!(kind.as_slice(), b"Popup" | b"Link") && !flat {
                // Only the normal look is allowed, and there must be one.
                match doc.sub(&d, "AP").and_then(|a| a.get(b"N").ok()).cloned() {
                    Some(n) => d.set("AP", Dictionary::from_iter([("N", n)])),
                    None => {
                        removed.push("comments without a visible form");
                        continue;
                    }
                }
            }
            if kind != b"Popup" {
                d.set("F", (flags | 4) & !(1 | 2 | 32 | 256));
            }
            if kind == b"Widget" {
                d.remove(b"A");
                d.remove(b"AA");
            }
            match o {
                Object::Reference(id) => {
                    doc.d.objects.insert(id, Object::Dictionary(d));
                    kept.push(o);
                }
                _ => kept.push(Object::Dictionary(d)),
            }
        }
        doc.dict_mut(p)?.set("Annots", Object::Array(kept));
    }
    if hidden {
        forms::drop_orphans(doc)?;
    }
    removed.sort_unstable();
    removed.dedup();
    Ok(())
}

/// Rules that apply to a single object wherever it is used.
fn object(doc: &mut Doc, id: ObjectId, removed: &mut Vec<&str>) -> Result<()> {
    let mut o = doc.d.objects[&id].clone();
    let lzw = matches!(&o, Object::Stream(s) if s.filters().is_ok_and(|f| f.contains(&&b"LZWDecode"[..])));
    let stream = matches!(o, Object::Stream(_));
    if lzw {
        let Object::Stream(s) = &o else { return Ok(()) };
        let mut n = lopdf::Stream::new(s.dict.clone(), doc.stream_data(s)?);
        for k in ["Filter", "DecodeParms"] {
            n.dict.remove(k.as_bytes());
        }
        let _ = n.compress();
        o = Object::Stream(n);
    }
    let d = match &mut o {
        Object::Dictionary(d) => d,
        Object::Stream(s) => &mut s.dict,
        _ => return Ok(()),
    };
    let active = |doc: &Doc, a: &Object| {
        doc.get(a).as_dict().is_ok_and(|a| {
            a.has(b"S")
                && !matches!(
                    sub_name(doc, a, "S"),
                    b"GoTo" | b"GoToR" | b"URI" | b"Named" | b"Thread"
                )
        })
    };
    if d.has(b"AA") {
        d.remove(b"AA");
        removed.push("automatic actions");
    }
    if d.get(b"A").is_ok_and(|a| active(doc, a)) {
        d.remove(b"A");
        removed.push("scripts and launch actions");
    }
    if d.has_type(b"Page") {
        d.remove(b"PresSteps");
    }
    if d.has_type(b"ExtGState") || d.has(b"HTP") || d.has(b"TR") {
        for k in ["TR", "TR2", "HTP", "HT"] {
            d.remove(k.as_bytes());
        }
    }
    if d.has_type(b"FontDescriptor") {
        for k in ["CIDSet", "CharSet"] {
            d.remove(k.as_bytes());
        }
    }
    if is(d, b"Subtype", b"CIDFontType2") && !d.has(b"CIDToGIDMap") {
        d.set("CIDToGIDMap", name("Identity"));
    }
    if stream {
        if d.has(b"F") && !d.has_type(b"EmbeddedFile") {
            return Err(FfError::invalid("part of this document is stored in another file"));
        }
        if is(d, b"Subtype", b"PS") {
            return Err(FfError::invalid(
                "this document contains PostScript, which cannot be archived",
            ));
        }
        for k in ["Interpolate", "Alternates", "OPI", "Subtype2", "PS", "Ref"] {
            d.remove(k.as_bytes());
        }
    }
    let main = doc.catalog()?.get(b"Metadata").and_then(Object::as_reference).ok();
    if !d.has_type(b"Metadata") && Some(id) != main && !d.has_type(b"Catalog") {
        d.remove(b"Metadata");
    }
    doc.d.objects.insert(id, o);
    removed.dedup();
    Ok(())
}

/// Descriptive fields appear twice in an archive file and must agree.
fn description(doc: &mut Doc) -> Result<()> {
    let keep: Vec<(&str, String)> = ["Title", "Author", "Subject", "Keywords", "Creator", "Producer"]
        .into_iter()
        .filter_map(|k| {
            Some((
                k,
                doc.info()
                    .and_then(|i| doc.key(i, k))
                    .and_then(read_text)
                    .filter(|s| !s.trim().is_empty())?,
            ))
        })
        .collect();
    if doc.info().is_some() {
        *doc.info_mut()? = Dictionary::from_iter(keep.iter().map(|(k, v)| (*k, text(v))));
    }
    inspect::write_xmp_with(doc, true)
}

/// Looks at a finished archive copy the way a reader gets it and names every rule of PDF/A-2b that it finds
/// broken. It covers what can be told from the structure of the file; it is not a certificate.
pub fn faults(bytes: &[u8]) -> Result<Vec<String>> {
    let doc = Doc::open(bytes, None)?;
    let mut out: Vec<String> = vec![];
    let mut must = |good: bool, what: &str| {
        if !good && !out.iter().any(|o| o == what) {
            out.push(what.into());
        }
    };
    let mark = bytes
        .split(|b| matches!(b, b'\n' | b'\r'))
        .filter(|l| !l.is_empty())
        .nth(1);
    must(bytes.starts_with(b"%PDF-1."), "version");
    must(
        mark.is_some_and(|l| l[0] == b'%' && l.len() > 4 && l[1..5].iter().all(|b| *b > 127)),
        "binary mark after the first line",
    );
    must(doc.d.trailer.has(b"ID"), "identifier");
    must(!doc.d.trailer.has(b"Encrypt"), "encryption");
    let c = doc.catalog()?;
    let intent = doc
        .key(c, "OutputIntents")
        .and_then(|o| o.as_array().ok())
        .is_some_and(|l| {
            l.iter().any(|o| {
                let Ok(d) = doc.get(o).as_dict() else { return false };
                let profile = doc.key(d, "DestOutputProfile").and_then(|p| p.as_stream().ok());
                let icc = profile.and_then(|s| doc.stream_data(s).ok());
                is(d, b"S", b"GTS_PDFA1") && icc.is_some_and(|b| b.get(36..40) == Some(b"acsp"))
            })
        });
    must(intent, "colour profile");
    let xmp = doc.key(c, "Metadata").and_then(|m| m.as_stream().ok());
    let says = xmp.filter(|s| !s.dict.has(b"Filter")).is_some_and(|s| {
        let t = String::from_utf8_lossy(&s.content);
        let has =
            |k: &str, v: &str| t.contains(&format!("pdfaid:{k}>{v}<")) || t.contains(&format!("pdfaid:{k}=\"{v}\""));
        has("part", "2") && has("conformance", "B")
    });
    must(says, "description of the format");
    must(!uses_cmyk(&doc), "print colour without a profile");
    must(missing_fonts(&doc).is_empty(), "fonts");
    must(!c.has(b"AA"), "actions");
    if let Some(n) = doc.sub(c, "Names") {
        must(!n.has(b"JavaScript"), "scripts");
        must(!n.has(b"EmbeddedFiles"), "attachments");
    }
    if let Some(f) = doc.sub(c, "AcroForm") {
        let own = doc.key(f, "NeedAppearances").and_then(|v| v.as_bool().ok());
        must(!f.has(b"XFA") && own != Some(true), "form");
    }
    for o in doc.d.objects.values() {
        let (d, stream) = match o {
            Object::Dictionary(d) => (d, false),
            Object::Stream(s) => {
                let bad = s
                    .filters()
                    .is_ok_and(|f| f.contains(&&b"LZWDecode"[..]) || f.contains(&&b"Crypt"[..]));
                must(!bad, "compression");
                (&s.dict, true)
            }
            _ => continue,
        };
        must(!d.has(b"AA"), "actions");
        for a in ["A", "OpenAction"]
            .iter()
            .filter_map(|k| doc.sub(d, k))
            .filter(|a| a.has(b"S"))
        {
            let kind = sub_name(&doc, a, "S");
            must(
                matches!(kind, b"GoTo" | b"GoToR" | b"URI" | b"Named" | b"Thread" | b"SubmitForm"),
                "actions",
            );
        }
        if stream {
            must(!d.has(b"F") || d.has_type(b"EmbeddedFile"), "content in another file");
            must(!is(d, b"Subtype", b"PS"), "PostScript");
            if is(d, b"Subtype", b"Image") || is(d, b"Subtype", b"Form") {
                let smooth = doc.key(d, "Interpolate").and_then(|v| v.as_bool().ok());
                must(smooth != Some(true), "smoothed pictures");
                must(
                    !["Alternates", "OPI", "Ref", "PS"].iter().any(|k| d.has(k.as_bytes())),
                    "replaced content",
                );
            }
        }
        if d.has_type(b"ExtGState") {
            must(!d.has(b"TR") && !d.has(b"HTP"), "transfer curves");
        }
    }
    for p in doc.page_ids() {
        let list = doc.key(doc.dict(p)?, "Annots").and_then(|a| a.as_array().ok());
        for d in list.into_iter().flatten().filter_map(|o| doc.get(o).as_dict().ok()) {
            let kind = sub_name(&doc, d, "Subtype");
            let media: &[&[u8]] = &[b"Movie", b"Sound", b"Screen", b"3D", b"RichMedia", b"FileAttachment"];
            must(!media.contains(&kind), "media");
            if kind != b"Popup" {
                let f = doc.key(d, "F").and_then(num).unwrap_or(0.0) as i64;
                must(f & 4 != 0 && f & (1 | 2 | 32 | 256) == 0, "hidden comments");
            }
        }
    }
    Ok(out)
}
