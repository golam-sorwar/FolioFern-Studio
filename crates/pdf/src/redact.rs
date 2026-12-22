//! Permanent redaction by reconstruction, and removal of hidden or active content.
use crate::{
    doc::{name, Doc},
    images, Pdfium,
};
use ff_core::{FfError, RedactMark, Result};
use image::DynamicImage;
use lopdf::{Dictionary, Object};

/// Padding in points around each mark, covering antialiased edges.
const PAD: f32 = 1.0;

/// Builds a new document purely from cleaned pixels, then proves the marked areas are gone.
pub fn redact(
    source: &[u8],
    marks: &[RedactMark],
    dpi: f32,
    colour: &str,
    forbidden: &[String],
) -> Result<(Vec<u8>, usize)> {
    if marks.is_empty() {
        return Err(FfError::invalid("mark at least one area"));
    }
    if !(72.0..=600.0).contains(&dpi) {
        return Err(FfError::invalid("choose a resolution from 72 to 600 DPI"));
    }
    let c = ff_imaging::geometry::colour(colour)?;
    let lib = Pdfium::get()?;
    let view = lib.open(source.to_vec(), None)?;
    if marks.iter().any(|m| m.page >= view.pages) {
        return Err(FfError::invalid("a mark lies on a missing page"));
    }
    let mut out = Doc::blank();
    let mut ids = vec![];
    let k = dpi / 72.0;
    let mut boxes: Vec<Vec<[u32; 4]>> = vec![vec![]; view.pages];
    for (p, hidden) in boxes.iter_mut().enumerate() {
        let (w, h) = view.size(p)?;
        let mut img = view.render(p, dpi)?;
        for m in marks.iter().filter(|m| m.page == p) {
            let f = |v: f32, max: u32| (v * k).clamp(0.0, max as f32);
            let b = [
                f(m.area.x - PAD, img.width()).floor() as u32,
                f(m.area.y - PAD, img.height()).floor() as u32,
                f(m.area.right() + PAD, img.width()).ceil() as u32,
                f(m.area.bottom() + PAD, img.height()).ceil() as u32,
            ];
            if b[2] <= b[0] || b[3] <= b[1] {
                return Err(FfError::invalid("a mark lies outside its page"));
            }
            for y in b[1]..b[3] {
                for x in b[0]..b[2] {
                    img.put_pixel(x, y, image::Rgba([c[0], c[1], c[2], 255]));
                }
            }
            hidden.push(b);
        }
        // Flat pages stay sharp without loss; photographic ones would become too large.
        let flat = distinct(&img) < 4096;
        let x = images::add_pixels(&mut out, &DynamicImage::ImageRgba8(img), (!flat).then_some(90))?;
        let s = out.add_stream(
            Dictionary::new(),
            format!("q {w:.3} 0 0 {h:.3} 0 0 cm /Im0 Do Q").into_bytes(),
        );
        ids.push(out.d.add_object(Dictionary::from_iter([
            ("Type", name("Page")),
            ("MediaBox", crate::doc::rect([0.0, 0.0, w as f64, h as f64])),
            ("Contents", s.into()),
            (
                "Resources",
                Object::Dictionary(Dictionary::from_iter([(
                    "XObject",
                    Object::Dictionary(Dictionary::from_iter([("Im0", x.into())])),
                )])),
            ),
        ])));
    }
    out.set_pages(&ids)?;
    let bytes = out.save()?;
    verify(&bytes, view.pages, dpi, c, &boxes, forbidden)?;
    Ok((bytes, view.pages))
}
fn distinct(img: &image::RgbaImage) -> usize {
    let mut s = std::collections::HashSet::new();
    for p in img.pixels().step_by(7) {
        s.insert(p.0);
        if s.len() > 5000 {
            break;
        }
    }
    s.len()
}

/// Fails closed: any doubt withholds the file.
fn verify(
    bytes: &[u8],
    pages: usize,
    dpi: f32,
    c: [u8; 4],
    boxes: &[Vec<[u32; 4]>],
    forbidden: &[String],
) -> Result<()> {
    let v = Pdfium::get()?.open(bytes.to_vec(), None)?;
    if v.pages != pages {
        return Err(FfError::verify("pages are missing from the redacted copy"));
    }
    for (p, bs) in boxes.iter().enumerate() {
        if !v.text(p)?.plain().trim().is_empty() {
            return Err(FfError::verify("text survived in the redacted copy"));
        }
        if bs.is_empty() {
            continue;
        }
        let img = v.render(p, dpi)?;
        for b in bs {
            // Interior pixels must be the fill; the outermost ring may blend with neighbours.
            for y in b[1] + 2..b[3].saturating_sub(2).min(img.height()) {
                for x in b[0] + 2..b[2].saturating_sub(2).min(img.width()) {
                    let q = img.get_pixel(x, y);
                    if (0..3).any(|i| q[i].abs_diff(c[i]) > 24) {
                        return Err(FfError::verify(format!(
                            "a marked area on page {} is still visible",
                            p + 1
                        )));
                    }
                }
            }
        }
    }
    let d = Doc::open(bytes, None)?;
    if contains(&d, bytes, forbidden) {
        return Err(FfError::verify("a redacted term was found in the saved file"));
    }
    if d.info().is_some()
        || d.catalog()?
            .iter()
            .any(|(k, _)| !matches!(k.as_slice(), b"Type" | b"Pages"))
    {
        return Err(FfError::verify("unexpected document data survived"));
    }
    Ok(())
}

/// Searches raw bytes, every decoded stream and every string, in common encodings.
pub fn contains(d: &Doc, raw: &[u8], terms: &[String]) -> bool {
    let needles: Vec<Vec<u8>> = terms
        .iter()
        .filter(|t| t.trim().len() > 1)
        .flat_map(|t| {
            [
                t.as_bytes().to_vec(),
                t.encode_utf16().flat_map(u16::to_be_bytes).collect(),
                t.encode_utf16().flat_map(u16::to_le_bytes).collect(),
                t.bytes().map(|b| format!("{b:02X}")).collect::<String>().into_bytes(),
            ]
        })
        .collect();
    if needles.is_empty() {
        return false;
    }
    let hit = |b: &[u8]| needles.iter().any(|n| b.windows(n.len()).any(|w| w == n.as_slice()));
    fn strings(o: &Object, hit: &dyn Fn(&[u8]) -> bool) -> bool {
        match o {
            Object::String(b, _) | Object::Name(b) => hit(b),
            Object::Array(a) => a.iter().any(|o| strings(o, hit)),
            Object::Dictionary(d) => d.iter().any(|(_, o)| strings(o, hit)),
            Object::Stream(s) => s.dict.iter().any(|(_, o)| strings(o, hit)),
            _ => false,
        }
    }
    hit(raw)
        || d.d
            .objects
            .values()
            .any(|o| strings(o, &hit) || matches!(o, Object::Stream(s) if d.stream_data(s).is_ok_and(|b| hit(&b))))
}

/// Clears actions and private data wherever they are nested in one object.
fn scrub(o: &mut Object, note: &mut dyn FnMut(bool, &'static str)) {
    let d = match o {
        Object::Array(a) => return a.iter_mut().for_each(|o| scrub(o, note)),
        Object::Dictionary(d) => d,
        Object::Stream(s) => &mut s.dict,
        _ => return,
    };
    // Structure elements also use S; only names of actions count here.
    let element = d.has_type(b"StructElem") || d.has(b"K") || d.has(b"P");
    let kind = d
        .get(b"S")
        .and_then(Object::as_name)
        .ok()
        .filter(|_| !element)
        .unwrap_or(b"")
        .to_vec();
    match kind.as_slice() {
        b"JavaScript" | b"Launch" | b"SubmitForm" | b"ImportData" | b"ResetForm" | b"Hide" | b"SetOCGState"
        | b"Rendition" | b"Trans" | b"GoTo3DView" | b"RichMediaExecute" | b"GoToE" | b"GoToR" | b"Sound" | b"Movie"
        | b"Named" => {
            *d = Dictionary::new();
            return note(true, "scripts and launch actions");
        }
        // A link may start a chain of further actions.
        b"URI" | b"GoTo" => note(d.remove(b"Next").is_some(), "scripts and launch actions"),
        _ => {}
    }
    for k in ["AA", "JS", "JavaScript", "PieceInfo", "LastModified"] {
        note(d.remove(k.as_bytes()).is_some(), "scripts and application data");
    }
    if !d.has_type(b"Metadata") {
        note(d.remove(b"Metadata").is_some(), "embedded metadata");
    }
    d.iter_mut().for_each(|(_, o)| scrub(o, note));
    if d.get(b"A").and_then(Object::as_dict).is_ok_and(Dictionary::is_empty) {
        d.remove(b"A");
    }
}

/// Removes active actions, attachments, hidden data and identifying metadata, keeping the visible pages.
pub fn sanitise(doc: &mut Doc) -> Result<()> {
    let mut removed: Vec<&str> = vec![];
    let mut note = |c: bool, w: &'static str| {
        if c && !removed.contains(&w) {
            removed.push(w)
        }
    };
    let root = doc.root_id()?;
    let xfa = doc.sub(doc.catalog()?, "AcroForm").is_some_and(|f| f.has(b"XFA"));
    let c = doc.dict_mut(root)?;
    for (k, w) in [
        ("OpenAction", "open actions"),
        ("AA", "automatic actions"),
        ("Metadata", "XMP metadata"),
        ("PieceInfo", "application data"),
        ("AF", "attachments"),
        ("Collection", "attachments"),
        ("SpiderInfo", "web capture data"),
        ("Perms", "usage rights"),
        ("DSS", "signature data"),
    ] {
        note(c.remove(k.as_bytes()).is_some(), w);
    }
    if doc.d.trailer.remove(b"Info").is_some() {
        note(true, "document information");
    }
    crate::outline::inline_destinations(doc)?;
    if doc.dict_mut(root)?.remove(b"Names").is_some() {
        note(true, "scripts and attachments");
    }
    if xfa {
        note(true, "dynamic form data");
        let mut f = doc.sub(doc.catalog()?, "AcroForm").cloned().unwrap_or_default();
        f.remove(b"XFA");
        doc.dict_mut(root)?.set("AcroForm", f);
    }
    for p in doc.page_ids() {
        let a: Vec<Object> = doc
            .dict(p)?
            .get(b"Annots")
            .ok()
            .and_then(|a| doc.get(a).as_array().ok())
            .cloned()
            .unwrap_or_default();
        let n = a.len();
        let kept: Vec<Object> = a
            .into_iter()
            .filter(|o| {
                doc.get(o).as_dict().is_ok_and(|d| {
                    let k = d.get(b"Subtype").and_then(Object::as_name).unwrap_or(b"");
                    let f = doc.key(d, "F").and_then(crate::doc::num).unwrap_or(0.0) as i64;
                    matches!(k, b"Link" | b"Widget") && f & 2 == 0
                })
            })
            .collect();
        note(kept.len() != n, "comments and hidden annotations");
        let d = doc.dict_mut(p)?;
        if n > 0 {
            d.set("Annots", Object::Array(kept));
        }
        for (k, w) in [
            ("Metadata", "page metadata"),
            ("PieceInfo", "application data"),
            ("Thumb", "thumbnails"),
            ("AA", "automatic actions"),
            ("LastModified", "timestamps"),
        ] {
            note(d.remove(k.as_bytes()).is_some(), w);
        }
    }
    // Fields whose widgets were just removed would keep their hidden values.
    let before = crate::forms::fields(doc).len();
    crate::forms::drop_orphans(doc)?;
    note(crate::forms::fields(doc).len() != before, "hidden form fields");
    for o in doc.d.objects.values_mut() {
        scrub(o, &mut note);
    }
    let cat = doc.catalog()?;
    let (layers, crop) = (
        cat.has(b"OCProperties"),
        doc.page_ids()
            .iter()
            .any(|p| doc.dict(*p).is_ok_and(|d| d.has(b"CropBox"))),
    );
    doc.warn(
        "sanitised",
        if removed.is_empty() {
            "nothing hidden was found".into()
        } else {
            removed.join(", ")
        },
    );
    if layers {
        doc.warn(
            "layers-remain",
            "optional layers, including hidden ones, are still in the file",
        );
    }
    if crop {
        doc.warn(
            "cropped-content-remains",
            "content outside the page crop is still in the file",
        );
    }
    Ok(())
}
