//! Document facts and descriptive metadata.
use crate::{
    doc::{name, read_text, text, Doc},
    forms, outline, walk,
};
use ff_core::{FfError, PageContent, PageInfo, PageKind, PdfInfo, Result};
use lopdf::{Dictionary, Object};
use std::collections::BTreeSet;

pub fn info(doc: &Doc) -> Result<PdfInfo> {
    let ids = doc.page_ids();
    let labels = outline::labels(doc, ids.len());
    let cat = doc.catalog()?;
    let meta = |k: &str| {
        doc.info()
            .and_then(|i| doc.key(i, k))
            .and_then(read_text)
            .filter(|s| !s.is_empty())
    };
    let mut fonts = BTreeSet::new();
    let mut scripts = 0;
    let mut attachments = vec![];
    for o in doc.d.objects.values() {
        let d = match o {
            Object::Dictionary(d) => d,
            Object::Stream(s) => &s.dict,
            _ => continue,
        };
        if d.has_type(b"Font") {
            if let Some(n) = doc.key(d, "BaseFont").and_then(|n| n.as_name().ok()) {
                let n = String::from_utf8_lossy(n).into_owned();
                fonts.insert(n.split_once('+').map_or(n.clone(), |p| p.1.to_owned()));
            }
        }
        if d.has(b"JS") || d.has(b"JavaScript") {
            scripts += 1;
        }
        if d.has_type(b"Filespec") && d.has(b"EF") {
            attachments.push(
                doc.key(d, "UF")
                    .or_else(|| doc.key(d, "F"))
                    .and_then(read_text)
                    .unwrap_or_else(|| "attachment".into()),
            );
        }
    }
    let layers = doc
        .sub(cat, "OCProperties")
        .and_then(|o| doc.key(o, "OCGs"))
        .and_then(|a| a.as_array().ok())
        .map(|a| {
            a.iter()
                .filter_map(|g| doc.key(doc.get(g).as_dict().ok()?, "Name").and_then(read_text))
                .collect()
        })
        .unwrap_or_default();
    let fields = forms::fields(doc);
    Ok(PdfInfo {
        pages: ids
            .iter()
            .zip(labels)
            .map(|(id, label)| {
                doc.geo(*id).map(|g| {
                    let (w, h) = g.size();
                    PageInfo {
                        width: w as f32,
                        height: h as f32,
                        rotation: g.rotation,
                        label,
                    }
                })
            })
            .collect::<Result<_>>()?,
        version: doc.d.version.clone(),
        title: meta("Title"),
        author: meta("Author"),
        subject: meta("Subject"),
        keywords: meta("Keywords"),
        language: doc.key(cat, "Lang").and_then(read_text),
        encrypted: doc.was_encrypted,
        may_edit: doc.may_edit,
        signed: is_signed(doc),
        tagged: cat.has(b"StructTreeRoot"),
        form_fields: fields.len(),
        xfa: doc.sub(cat, "AcroForm").is_some_and(|f| f.has(b"XFA")),
        scripts,
        attachments,
        layers,
        fonts: fonts.into_iter().collect(),
        outline: outline::read(doc),
    })
}

pub fn is_signed(doc: &Doc) -> bool {
    doc.d
        .objects
        .values()
        .any(|o| o.as_dict().is_ok_and(|d| d.has(b"ByteRange") && d.has(b"Contents")))
}
/// Removes signature values from a derivative, since any change invalidates them.
pub fn strip_signatures(doc: &mut Doc) -> Result<()> {
    if !is_signed(doc) {
        return Ok(());
    }
    let sigs: Vec<_> = doc
        .d
        .objects
        .iter()
        .filter(|(_, o)| o.as_dict().is_ok_and(|d| d.has(b"ByteRange") && d.has(b"Contents")))
        .map(|(i, _)| *i)
        .collect();
    for o in doc.d.objects.values_mut() {
        if let Object::Dictionary(d) = o {
            if d.get(b"V")
                .and_then(Object::as_reference)
                .is_ok_and(|r| sigs.contains(&r))
            {
                d.remove(b"V");
                d.remove(b"AP");
            }
            d.remove(b"SigFlags");
        }
    }
    let root = doc.root_id()?;
    doc.dict_mut(root)?.remove(b"Perms");
    doc.warn("signature-removed", "this copy is no longer signed");
    Ok(())
}

/// What a page is made of. Words and pictures that cannot be seen do not count as text.
pub(crate) fn kind(c: &walk::Contents, g: &crate::geom::PageGeo) -> PageKind {
    let text = |hidden: bool| -> usize {
        c.shows
            .iter()
            .filter(|s| (s.mode == 3) == hidden)
            .flat_map(|s| &s.glyphs)
            .filter(|g| !g.text.trim().is_empty())
            .count()
    };
    let size = |r: [f64; 4]| (r[2] - r[0]).max(0.0) * (r[3] - r[1]).max(0.0);
    // Scans are often stored in strips.
    let covered: f64 = c.pictures.iter().map(|p| size(p.bounds())).sum::<f64>() / size(g.crop).max(1.0);
    let (seen, hidden) = (text(false), text(true));
    let small = |s: &&walk::Shape| s.filled && !s.simple && size(s.bounds) < 0.002 * size(g.crop);
    if covered > 0.7 && seen < 20 {
        return if hidden > 0 {
            PageKind::ScanWithWords
        } else {
            PageKind::Scan
        };
    }
    if seen + hidden > 0 {
        PageKind::Text
    } else if c.shapes.iter().filter(small).count() > 40 {
        PageKind::Outlines
    } else if c.shapes.is_empty() && c.pictures.is_empty() {
        PageKind::Empty
    } else {
        PageKind::Graphics
    }
}
/// Several paragraphs of a page described as one text.
pub fn linked(doc: &Doc, i: usize, which: &[usize]) -> Result<ff_core::TextBlock> {
    let id = doc.page(i)?;
    crate::block::describe_linked(&walk::walk(doc, id)?, &doc.geo(id)?, which)
}
pub fn page_content(doc: &Doc, i: usize) -> Result<PageContent> {
    let id = doc.page(i)?;
    let (g, c) = (doc.geo(id)?, walk::walk(doc, id)?);
    Ok(PageContent {
        kind: kind(&c, &g),
        runs: walk::runs(&c, &g),
        blocks: crate::block::describe(&c, &g),
        shapes: crate::block::shapes(&c, &g),
        words: vec![],
        images: walk::pictures(doc, &c, &g),
        annotations: crate::annot::list(doc, i)?,
        fields: forms::fields(doc).into_iter().filter(|f| f.page == Some(i)).collect(),
    })
}

/// Sets descriptive fields; an empty string clears one.
pub fn set_info(doc: &mut Doc, items: [(&str, Option<&str>); 4], language: Option<&str>) -> Result<()> {
    let d = doc.info_mut()?;
    for (k, v) in items {
        match v {
            Some("") => {
                d.remove(k.as_bytes());
            }
            Some(v) => d.set(k, text(v)),
            None => {}
        }
    }
    let root = doc.root_id()?;
    if let Some(l) = language {
        if !l.is_empty()
            && !l
                .split('-')
                .all(|p| (1..=8).contains(&p.len()) && p.bytes().all(|b| b.is_ascii_alphanumeric()))
        {
            return Err(FfError::invalid("use a language tag such as en-IE"));
        }
        let c = doc.dict_mut(root)?;
        if l.is_empty() {
            c.remove(b"Lang");
        } else {
            c.set("Lang", Object::string_literal(l));
        }
    }
    if doc.catalog()?.has(b"Metadata") {
        write_xmp(doc)?;
    }
    Ok(())
}

/// Replaces an outdated XMP packet with one matching the document information.
pub fn write_xmp(doc: &mut Doc) -> Result<()> {
    write_xmp_with(doc, false)
}
/// `archive` also declares PDF/A-2b, which only `archive::convert` may do.
pub fn write_xmp_with(doc: &mut Doc, archive: bool) -> Result<()> {
    let esc = |s: String| s.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;");
    let get = |k: &str| {
        doc.info()
            .and_then(|i| doc.key(i, k))
            .and_then(read_text)
            .filter(|s| !s.is_empty())
            .map(esc)
    };
    let mut b = String::new();
    if let Some(t) = get("Title") {
        b += &format!("<dc:title><rdf:Alt><rdf:li xml:lang=\"x-default\">{t}</rdf:li></rdf:Alt></dc:title>");
    }
    if let Some(t) = get("Author") {
        b += &format!("<dc:creator><rdf:Seq><rdf:li>{t}</rdf:li></rdf:Seq></dc:creator>");
    }
    if let Some(t) = get("Subject") {
        b +=
            &format!("<dc:description><rdf:Alt><rdf:li xml:lang=\"x-default\">{t}</rdf:li></rdf:Alt></dc:description>");
    }
    if let Some(t) = get("Keywords") {
        b += &format!("<pdf:Keywords>{t}</pdf:Keywords>");
    }
    if let Some(t) = get("Producer") {
        b += &format!("<pdf:Producer>{t}</pdf:Producer>");
    }
    if let Some(t) = get("Creator") {
        b += &format!("<xmp:CreatorTool>{t}</xmp:CreatorTool>");
    }
    if archive {
        b += "<pdfaid:part>2</pdfaid:part><pdfaid:conformance>B</pdfaid:conformance>";
    }
    let x = format!("<?xpacket begin=\"\u{FEFF}\" id=\"W5M0MpCehiHzreSzNTczkc9d\"?><x:xmpmeta xmlns:x=\"adobe:ns:meta/\"><rdf:RDF xmlns:rdf=\"http://www.w3.org/1999/02/22-rdf-syntax-ns#\"><rdf:Description rdf:about=\"\" xmlns:dc=\"http://purl.org/dc/elements/1.1/\" xmlns:pdf=\"http://ns.adobe.com/pdf/1.3/\" xmlns:xmp=\"http://ns.adobe.com/xap/1.0/\" xmlns:pdfaid=\"http://www.aiim.org/pdfa/ns/id/\">{b}</rdf:Description></rdf:RDF></x:xmpmeta><?xpacket end=\"w\"?>");
    let id = doc.d.add_object(
        lopdf::Stream::new(
            Dictionary::from_iter([("Type", name("Metadata")), ("Subtype", name("XML"))]),
            x.into_bytes(),
        )
        .with_compression(false),
    );
    let root = doc.root_id()?;
    doc.dict_mut(root)?.set("Metadata", id);
    Ok(())
}
