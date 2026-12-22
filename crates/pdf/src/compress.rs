//! Size reduction: structure first, then pictures at their real placed resolution.
use crate::{
    doc::{name, num, Doc},
    images, walk, Pdfium,
};
use ff_core::{FfError, Filter, Preset, Result};
use lopdf::{content::Operation, Dictionary, Object, ObjectId, Stream};
use std::collections::HashMap;

/// Merges byte-identical streams and compresses anything stored plainly.
fn compact(doc: &mut Doc) {
    use std::hash::{Hash, Hasher};
    let mut seen: HashMap<u64, ObjectId> = HashMap::new();
    let mut swap: HashMap<ObjectId, ObjectId> = HashMap::new();
    let ids: Vec<ObjectId> = doc
        .d
        .objects
        .iter()
        .filter(|(_, o)| matches!(o, Object::Stream(_)))
        .map(|(i, _)| *i)
        .collect();
    for id in ids {
        if let Ok(Object::Stream(s)) = doc.d.get_object_mut(id) {
            if !s.dict.has(b"Filter") && s.content.len() > 64 && !s.dict.has_type(b"Metadata") {
                s.allows_compression = true;
                let _ = s.compress();
            }
        }
        let Ok(Object::Stream(s)) = doc.d.get_object(id) else {
            continue;
        };
        let mut h = std::collections::hash_map::DefaultHasher::new();
        s.content.hash(&mut h);
        format!("{:?}", s.dict).hash(&mut h);
        match seen.get(&h.finish()) {
            Some(first) if matches!(doc.d.get_object(*first), Ok(Object::Stream(o)) if o.content == s.content && o.dict == s.dict) =>
            {
                swap.insert(id, *first);
            }
            _ => {
                seen.insert(h.finish(), id);
            }
        }
    }
    if swap.is_empty() {
        return;
    }
    fn fix(o: &mut Object, m: &HashMap<ObjectId, ObjectId>) {
        match o {
            Object::Reference(r) => {
                if let Some(n) = m.get(r) {
                    *r = *n;
                }
            }
            Object::Array(a) => a.iter_mut().for_each(|o| fix(o, m)),
            Object::Dictionary(d) => d.iter_mut().for_each(|(_, o)| fix(o, m)),
            Object::Stream(s) => s.dict.iter_mut().for_each(|(_, o)| fix(o, m)),
            _ => {}
        }
    }
    doc.d.objects.values_mut().for_each(|o| fix(o, &swap));
}

/// Largest placed size of every picture, in points.
fn placements(doc: &Doc) -> Result<HashMap<ObjectId, (f64, f64)>> {
    let mut m: HashMap<ObjectId, (f64, f64)> = HashMap::new();
    for p in doc.page_ids() {
        for i in walk::walk(doc, p)?.pictures {
            let (Some(id), a) = (i.id, i.matrix.0) else { continue };
            let (w, h) = (a[0].hypot(a[1]), a[2].hypot(a[3]));
            let e = m.entry(id).or_insert((0.0, 0.0));
            *e = (e.0.max(w), e.1.max(h));
        }
    }
    Ok(m)
}

fn shrink(doc: &mut Doc, sizes: &HashMap<ObjectId, (f64, f64)>, dpi: f64, q: u8) -> Result<bool> {
    let mut scans = false;
    for (id, (pw, ph)) in sizes {
        let Ok(Object::Stream(s)) = doc.d.get_object(*id) else {
            continue;
        };
        let s = s.clone();
        let bits = doc.key(&s.dict, "BitsPerComponent").and_then(num).unwrap_or(8.0);
        // Bitonal scans and masks keep their exact shapes.
        if bits < 8.0 || s.content.len() < 4096 {
            continue;
        }
        let Some(img) = images::pixels(doc, &s)? else { continue };
        let (w, h) = (img.width(), img.height());
        let have = (w as f64 / pw.max(1.0)).min(h as f64 / ph.max(1.0)) * 72.0;
        let k = if have > dpi * 1.15 { dpi / have } else { 1.0 };
        if dpi < 150.0 && k < 1.0 && *pw > 300.0 {
            scans = true;
        }
        let img = image::DynamicImage::ImageRgba8(img.to_rgba8());
        let (nw, nh) = (
            ((w as f64 * k).round() as u32).max(1),
            ((h as f64 * k).round() as u32).max(1),
        );
        let small = ff_imaging::geometry::scale(&img, (0, 0, w, h), nw, nh, Filter::Lanczos)?;
        let data = images::jpeg_bytes(&small, q)?;
        if data.len() as f64 > s.content.len() as f64 * 0.95 {
            continue;
        }
        let mut d = s.dict.clone();
        for x in ["Filter", "DecodeParms", "Length"] {
            d.remove(x.as_bytes());
        }
        d.set("Width", nw as i64);
        d.set("Height", nh as i64);
        d.set("BitsPerComponent", 8);
        if !images::is_rgb(doc, &s) {
            d.set("ColorSpace", name("DeviceRGB"));
        }
        d.set("Filter", name("DCTDecode"));
        doc.d
            .objects
            .insert(*id, Object::Stream(Stream::new(d, data).with_compression(false)));
    }
    Ok(scans)
}

pub fn compress(
    source: &[u8],
    preset: Preset,
    max: Option<u64>,
    dpi: Option<f32>,
    quality: Option<u8>,
    cancelled: &dyn Fn() -> bool,
) -> Result<(Vec<u8>, Vec<ff_core::Warning>)> {
    let attempt = |img: Option<(f64, u8)>| -> Result<(Vec<u8>, Vec<ff_core::Warning>)> {
        if cancelled() {
            return Err(FfError::Cancelled);
        }
        let mut d = Doc::open(source, None)?;
        crate::inspect::strip_signatures(&mut d)?;
        if let Some((dpi, q)) = img {
            let s = placements(&d)?;
            if shrink(&mut d, &s, dpi, q)? {
                d.warn("small-print", "check that small text in pictures is still readable");
            }
        }
        compact(&mut d);
        let b = d.save()?;
        Ok((b, d.warnings))
    };
    let (base_dpi, base_q) = match preset {
        Preset::Lossless => (0.0, 0),
        Preset::Print => (300.0, 85),
        Preset::Screen => (150.0, 75),
        Preset::Smallest => (96.0, 55),
    };
    let base = (
        dpi.map_or(base_dpi, |d| d.clamp(36.0, 1200.0) as f64),
        quality.unwrap_or(base_q).clamp(1, 100),
    );
    let mut best = match max {
        None => attempt((preset != Preset::Lossless).then_some(base))?,
        Some(max) => {
            // Gentlest first; the first measured file under the limit wins. A given resolution or quality is a floor.
            let (floor, least_q) = (dpi.unwrap_or(0.0) as f64, quality.unwrap_or(0));
            let mut ladder: Vec<Option<(f64, u8)>> = vec![None];
            if preset != Preset::Lossless {
                let mut steps: Vec<(f64, u8)> = [
                    (300.0, 85),
                    (220.0, 80),
                    (150.0, 75),
                    (150.0, 60),
                    (120.0, 55),
                    (96.0, 50),
                    (72.0, 45),
                    (72.0, 30),
                ]
                .map(|(d, q): (f64, u8)| (d.max(floor), q.max(least_q)))
                .to_vec();
                steps.dedup();
                ladder.extend(steps.into_iter().map(Some));
            }
            let (mut found, mut least) = (None, u64::MAX);
            for step in ladder {
                let r = attempt(step)?;
                least = least.min(r.0.len() as u64);
                if r.0.len() as u64 <= max {
                    found = Some(r);
                    break;
                }
            }
            found.ok_or(FfError::SizeUnreachable {
                max_bytes: max,
                smallest_bytes: least,
                width: 0,
                height: 0,
            })?
        }
    };
    let grew = best.0.len() >= source.len();
    if grew && !best.1.iter().any(|w| w.code == "signature-removed") {
        best = (
            source.to_vec(),
            vec![ff_core::Warning::new("already-small", "no smaller version was found")],
        );
    }
    verify_same(source, &best.0)?;
    Ok(best)
}

/// Page count and extractable text must match the source.
pub fn verify_same(a: &[u8], b: &[u8]) -> Result<()> {
    let lib = Pdfium::get()?;
    let (a, b) = (lib.open(a.to_vec(), None)?, lib.open(b.to_vec(), None)?);
    if a.pages != b.pages {
        return Err(FfError::verify("the page count changed"));
    }
    let step = (a.pages / 50).max(1);
    for p in (0..a.pages).step_by(step) {
        if a.text(p)?.plain() != b.text(p)?.plain() {
            return Err(FfError::verify(format!("the text of page {} changed", p + 1)));
        }
    }
    Ok(())
}

/// Converts painted colours and pictures to grey while keeping text and vectors.
pub fn grayscale(doc: &mut Doc) -> Result<()> {
    let luma = |r: f64, g: f64, b: f64| Object::Real((0.2126 * r + 0.7152 * g + 0.0722 * b).clamp(0.0, 1.0));
    let left = std::cell::Cell::new(false);
    let convert = |doc: &Doc, data: &[u8], res: &Dictionary| -> Result<Vec<u8>> {
        let mut ops = walk::decode(data)?;
        // Named spaces such as inks or Lab hold numbers that aren't red, green and blue.
        let known = |n: &[u8]| {
            matches!(n, b"DeviceRGB" | b"DeviceGray" | b"DeviceCMYK" | b"Pattern")
                || doc
                    .sub(res, "ColorSpace")
                    .and_then(|c| c.get(n).ok())
                    .is_some_and(|c| images::plain_space(doc, doc.get(c)))
        };
        let mut odd = [false; 2];
        for o in &mut ops {
            let v: Vec<f64> = o.operands.iter().filter_map(num).collect();
            let fill = o.operator.chars().next().is_some_and(char::is_lowercase);
            match o.operator.as_str() {
                "cs" | "CS" => {
                    let n = o.operands.first().and_then(|n| n.as_name().ok()).unwrap_or(b"");
                    odd[fill as usize] = !known(n);
                }
                "rg" | "RG" | "g" | "G" | "k" | "K" => odd[fill as usize] = false,
                "BI" => left.set(true),
                _ => {}
            }
            if odd[fill as usize] && matches!(o.operator.as_str(), "sc" | "SC" | "scn" | "SCN") {
                left.set(true);
                continue;
            }
            let new = match (o.operator.as_str(), v.len()) {
                ("rg" | "RG", 3) | ("sc" | "SC" | "scn" | "SCN", 3) => Some(luma(v[0], v[1], v[2])),
                ("k" | "K", 4) | ("sc" | "SC" | "scn" | "SCN", 4) => {
                    let f = |c: f64| (1.0 - c) * (1.0 - v[3]);
                    Some(luma(f(v[0]), f(v[1]), f(v[2])))
                }
                ("sh", _) | ("scn" | "SCN", 0) => {
                    left.set(true);
                    None
                }
                _ => None,
            };
            if let Some(g) = new {
                *o = Operation::new(if fill { "g" } else { "G" }, vec![g]);
            }
        }
        walk::encode(ops)
    };
    let pages = doc.page_ids();
    let mut forms = std::collections::HashSet::new();
    for p in pages {
        let c = convert(doc, &doc.page_content(p)?, &doc.resources(p))?;
        doc.set_page_content(p, c)?;
        forms.extend(walk::page_xobjects(doc, p));
        for a in doc
            .dict(p)?
            .get(b"Annots")
            .ok()
            .and_then(|a| doc.get(a).as_array().ok())
            .cloned()
            .unwrap_or_default()
        {
            if let Some(n) = doc
                .get(&a)
                .as_dict()
                .ok()
                .and_then(|d| doc.sub(d, "AP"))
                .and_then(|a| a.get(b"N").ok())
                .and_then(|n| n.as_reference().ok())
            {
                forms.insert(n);
            }
        }
    }
    for id in forms {
        let Ok(Object::Stream(s)) = doc.d.get_object(id) else {
            continue;
        };
        let s = s.clone();
        if doc.key(&s.dict, "Subtype").and_then(|n| n.as_name().ok()) == Some(b"Image") {
            let Some(img) = images::pixels(doc, &s)? else {
                if !matches!(s.dict.get(b"ImageMask"), Ok(Object::Boolean(true))) {
                    left.set(true);
                }
                continue;
            };
            let mut d: Dictionary = s.dict.clone();
            for k in ["Filter", "DecodeParms", "Length"] {
                d.remove(k.as_bytes());
            }
            d.set("ColorSpace", name("DeviceGray"));
            d.set("BitsPerComponent", 8);
            let g = img.to_luma8();
            let jpeg = images::filter(doc, &s) == "DCTDecode";
            let st = if jpeg {
                d.set("ColorSpace", name("DeviceRGB"));
                d.set("Filter", name("DCTDecode"));
                Stream::new(d, images::jpeg_bytes(&image::DynamicImage::ImageLuma8(g), 90)?).with_compression(false)
            } else {
                let mut x = Stream::new(d, g.into_raw());
                let _ = x.compress();
                x
            };
            doc.d.objects.insert(id, Object::Stream(st));
        } else {
            let res = doc.sub(&s.dict, "Resources").cloned().unwrap_or_default();
            let c = convert(doc, &doc.stream_data(&s)?, &res)?;
            if let Ok(Object::Stream(x)) = doc.d.get_object_mut(id) {
                x.set_plain_content(c);
                let _ = x.compress();
            }
        }
    }
    if left.get() {
        doc.warn(
            "some-colour-remains",
            "gradients, patterns or special pictures were left in colour",
        );
    }
    Ok(())
}
