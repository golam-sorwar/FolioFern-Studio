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

#[derive(Default)]
struct Placement {
    width: f64,
    height: f64,
    scan: bool,
}

/// Protect the largest use of shared images, accounting for page UserUnit.
/// Text and vector overlays are never part of the image budget.
fn placements(doc: &Doc, cancelled: &dyn Fn() -> bool) -> Result<HashMap<ObjectId, Placement>> {
    let mut m: HashMap<ObjectId, Placement> = HashMap::new();
    for p in doc.page_ids() {
        check(cancelled)?;
        let geo = doc.geo(p)?;
        let (width, height) = geo.size();
        let content = walk::walk(doc, p)?;
        let mostly_image = content.shapes.is_empty() || content.shows.is_empty();
        for i in content.pictures {
            let (Some(id), a) = (i.id, i.matrix.0) else { continue };
            let (w, h) = (a[0].hypot(a[1]) * geo.unit, a[2].hypot(a[3]) * geo.unit);
            let e = m.entry(id).or_default();
            e.width = e.width.max(w);
            e.height = e.height.max(h);
            e.scan |= mostly_image && w * h >= width * height * 0.65;
        }
    }
    Ok(m)
}

fn check(cancelled: &dyn Fn() -> bool) -> Result<()> {
    if cancelled() {
        Err(FfError::Cancelled)
    } else {
        Ok(())
    }
}

fn encoded_image(s: &Stream, w: u32, h: u32) -> Dictionary {
    let mut d = s.dict.clone();
    for x in ["Filter", "DecodeParms", "Decode", "Length", "DL"] {
        d.remove(x.as_bytes());
    }
    d.set("Width", i64::from(w));
    d.set("Height", i64::from(h));
    d.set("BitsPerComponent", 8);
    d
}

/// Pack true black/white scanner output without thresholding any antialiasing.
/// Partial rows must end on a byte boundary.
fn bitonal(doc: &Doc, s: &Stream) -> Option<Stream> {
    if doc.key(&s.dict, "ColorSpace")?.as_name().ok()? != b"DeviceGray"
        || doc.key(&s.dict, "BitsPerComponent")?.as_i64().ok()? != 8
        || !matches!(
            images::filter(doc, s).as_str(),
            "" | "FlateDecode" | "LZWDecode" | "RunLengthDecode"
        )
        || ["Mask", "ImageMask", "SMask", "Decode"]
            .iter()
            .any(|k| s.dict.has(k.as_bytes()))
    {
        return None;
    }
    let gray = images::pixels(doc, s).ok()??.into_luma8();
    if gray.iter().any(|&v| v != 0 && v != 255) {
        return None;
    }
    let (w, h) = gray.dimensions();
    let stride = (w as usize).div_ceil(8);
    let mut packed = vec![0; stride * h as usize];
    for (row, data) in gray.as_raw().chunks_exact(w as usize).enumerate() {
        for (x, v) in data.iter().enumerate() {
            packed[row * stride + x / 8] |= (v & 1) << (7 - x % 8);
        }
    }
    let mut d = encoded_image(s, w, h);
    d.set("BitsPerComponent", 1);
    let mut result = Stream::new(d, packed);
    result.compress().ok()?;
    (result.content.len() < s.content.len()).then_some(result)
}

/// Recompress the exact bytes of Flate font programs. Subsetting a font
/// referenced by an editable form could remove glyphs needed on later input.
fn lossless(doc: &mut Doc, cancelled: &dyn Fn() -> bool) -> Result<()> {
    for id in doc.d.objects.keys().copied().collect::<Vec<_>>() {
        check(cancelled)?;
        let Some(Object::Stream(s)) = doc.d.objects.get(&id) else {
            continue;
        };
        if s.content.len() < 128 {
            continue;
        }
        let replacement = if s.dict.has(b"Length1")
            && !s.dict.has(b"DecodeParms")
            && matches!(s.dict.get(b"Filter"), Ok(Object::Name(n)) if n == b"FlateDecode")
        {
            doc.stream_data(s).ok().and_then(|bytes| {
                let expected = doc.key(&s.dict, "Length1")?.as_i64().ok()?;
                if bytes.len() as i64 != expected {
                    return None;
                }
                let mut d = s.dict.clone();
                d.remove(b"Filter");
                let mut st = Stream::new(d, bytes);
                st.compress().ok()?;
                (st.content.len() < s.content.len()).then_some(st)
            })
        } else if doc.key(&s.dict, "Subtype").and_then(|v| v.as_name().ok()) == Some(b"Image") {
            bitonal(doc, s)
        } else {
            None
        };
        if let Some(new) = replacement {
            doc.d.objects.insert(id, Object::Stream(new));
        }
    }
    compact(doc);
    Ok(())
}

#[derive(Clone, Copy, PartialEq)]
struct Settings {
    dpi: f64,
    quality: u8,
}

fn shrink(
    doc: &mut Doc,
    sizes: &HashMap<ObjectId, Placement>,
    settings: Settings,
    allow_rgb: bool,
    cancelled: &dyn Fn() -> bool,
) -> Result<()> {
    for (id, place) in sizes {
        check(cancelled)?;
        let Ok(Object::Stream(s)) = doc.d.get_object(*id) else {
            continue;
        };
        let bits = doc.key(&s.dict, "BitsPerComponent").and_then(num).unwrap_or(8.);
        // Resampling independently from a mask can change the edge and matte.
        if bits < 8.
            || s.content.len() < 512
            || ["Mask", "SMask", "SMaskInData", "F"]
                .iter()
                .any(|k| s.dict.has(k.as_bytes()))
        {
            continue;
        }
        let (img, converted) = match images::pixels(doc, s) {
            Ok(Some(img)) => (img, false),
            Ok(None) if allow_rgb => {
                let Ok(Some(img)) = images::rendered_pixels(doc, s) else {
                    continue;
                };
                (img, true)
            }
            _ => continue,
        };
        let (w, h) = (img.width(), img.height());
        let gray = img.as_luma8().is_some();
        let have = (w as f64 / place.width.max(1.)).min(h as f64 / place.height.max(1.)) * 72.;
        let k = (settings.dpi / have).min(1.);
        let (nw, nh) = (
            ((w as f64 * k).round() as u32).max(1),
            ((h as f64 * k).round() as u32).max(1),
        );
        if nw > 65500 || nh > 65500 {
            continue;
        }
        let small = if (nw, nh) == (w, h) {
            img
        } else {
            ff_imaging::geometry::scale(
                &image::DynamicImage::ImageRgba8(img.into_rgba8()),
                (0, 0, w, h),
                nw,
                nh,
                Filter::Lanczos,
            )?
        };
        check(cancelled)?;
        let mut d = encoded_image(s, nw, nh);
        if !gray && (converted || !images::is_rgb(doc, s)) {
            d.set("ColorSpace", name("DeviceRGB"));
        }
        let mut data = Vec::new();
        if gray {
            image::codecs::jpeg::JpegEncoder::new_with_quality(&mut data, settings.quality)
                .encode_image(&small.to_luma8())
                .map_err(|_| FfError::damaged("JPEG encoding failed"))?;
        } else {
            data = images::jpeg_bytes(&small, settings.quality)?;
        }
        let mut jpeg = d.clone();
        jpeg.set("Filter", name("DCTDecode"));
        let mut replacement = Stream::new(jpeg, data).with_compression(false);
        // Graphics and near-flat scans often compress better without JPEG ringing.
        if images::filter(doc, s) != "DCTDecode" || gray {
            let raw = if gray {
                small.into_luma8().into_raw()
            } else {
                small.into_rgb8().into_raw()
            };
            let mut flat = Stream::new(d, raw);
            if flat.compress().is_ok() && flat.content.len() <= replacement.content.len() {
                replacement = flat;
            }
        }
        if replacement.content.len() + 32 >= s.content.len() {
            continue;
        }
        doc.d.objects.insert(*id, Object::Stream(replacement));
        if converted {
            doc.warn("converted-rgb", "some CMYK or JPEG 2000 pictures were rendered in RGB");
        }
        if place.scan && settings.dpi < 150. && k < 1. {
            doc.warn(
                "small-print",
                "check that small text in scanned pages is still readable",
            );
        }
    }
    Ok(())
}

type Candidate = (Vec<u8>, Vec<ff_core::Warning>);

/// Search a quality frontier per document. The first measurement predicts
/// the next scale from the available image budget. Retain the best fit even
/// when encoder rounding makes byte size non-monotone.
fn search(
    base: Settings,
    max: Option<u64>,
    fixed: u64,
    mut least: u64,
    scan: bool,
    mut attempt: impl FnMut(Settings) -> Result<Candidate>,
) -> Result<Candidate> {
    let first = attempt(base)?;
    let Some(limit) = max else { return Ok(first) };
    let bytes = first.0.len() as u64;
    if bytes <= limit {
        return Ok(first);
    }
    least = least.min(bytes);
    drop(first);
    let fraction = limit.saturating_sub(fixed) as f64 / bytes.saturating_sub(fixed).max(1) as f64;
    let mut level = fraction.sqrt().clamp(0.1, 0.9);
    let (mut low, mut high) = (0., 1.);
    let mut best = None;
    let mut previous = base;
    for _ in 0..8 {
        // Preserve more spatial detail on page scans. For photos protect
        // tonal quality and allow a steeper resolution reduction.
        let dpi = base.dpi.min(36.) + (base.dpi - 36.).max(0.) * level.powf(if scan { 0.72 } else { 1.15 });
        let q = base.quality.min(12) as f64
            + base.quality.saturating_sub(12) as f64 * level.powf(if scan { 1.3 } else { 0.8 });
        let settings = Settings {
            dpi: dpi.round().min(base.dpi),
            quality: q.round() as u8,
        };
        if previous == settings && (level == 0. || best.is_some()) {
            break;
        }
        previous = settings;
        let result = attempt(settings)?;
        let size = result.0.len() as u64;
        least = least.min(size);
        if size <= limit {
            best = Some(result);
            low = level;
        } else {
            high = level;
            if level == 0. {
                break;
            }
        }
        level = if best.is_none() { 0. } else { (low + high) * 0.5 };
    }
    best.ok_or(FfError::SizeUnreachable {
        max_bytes: limit,
        smallest_bytes: least,
        width: 0,
        height: 0,
    })
}

pub fn compress(
    source: &[u8],
    preset: Preset,
    max: Option<u64>,
    dpi: Option<f32>,
    quality: Option<u8>,
    cancelled: &dyn Fn() -> bool,
) -> Result<Candidate> {
    check(cancelled)?;
    if dpi.is_some_and(|d| !d.is_finite()) {
        return Err(FfError::invalid("choose a finite DPI"));
    }
    let (base_dpi, base_q) = match preset {
        Preset::Lossless => (0., 0),
        Preset::Print => (300., 85),
        Preset::Screen => (150., 75),
        Preset::Smallest => (96., 55),
        Preset::Reconstruct => (150., 75),
    };
    let target = max.is_some() && preset != Preset::Reconstruct;
    let base = Settings {
        dpi: dpi.map_or(if target { 300. } else { base_dpi }, |d| d.clamp(36., 1200.) as f64),
        quality: quality.unwrap_or(if target { 90 } else { base_q }).clamp(1, 100),
    };
    if preset == Preset::Reconstruct {
        return reconstruct(source, max, base, cancelled);
    }
    let mut doc = Doc::open(source, None)?;
    crate::inspect::strip_signatures(&mut doc)?;
    lossless(&mut doc, cancelled)?;
    let mut clean = (doc.save()?, doc.warnings);
    drop(doc.d);
    if clean.0.len() >= source.len() && !clean.1.iter().any(|w| w.code == "signature-removed") {
        clean = (
            source.to_vec(),
            vec![ff_core::Warning::new("already-small", "no smaller version was found")],
        );
    }
    let least = clean.0.len() as u64;
    let best = if preset == Preset::Lossless || max.is_some_and(|limit| least <= limit) {
        clean
    } else {
        let template = Doc::open(&clean.0, None)?;
        let sizes = placements(&template, cancelled)?;
        let images: u64 = sizes
            .keys()
            .filter_map(|id| template.d.get_object(*id).ok()?.as_stream().ok())
            .map(|s| s.content.len() as u64)
            .sum();
        drop(template);
        if images == 0 {
            clean
        } else {
            let fixed = least.saturating_sub(images);
            let scan = sizes.values().any(|p| p.scan);
            let result = search(base, max, fixed, least, scan, |settings| {
                check(cancelled)?;
                let mut doc = Doc::open(&clean.0, None)?;
                shrink(&mut doc, &sizes, settings, preset != Preset::Print, cancelled)?;
                compact(&mut doc);
                let bytes = doc.save()?;
                Ok((bytes, doc.warnings))
            })?;
            if result.0.len() < clean.0.len() {
                let mut candidate = result;
                candidate
                    .1
                    .extend(clean.1.into_iter().filter(|w| w.code != "already-small"));
                candidate
            } else {
                clean
            }
        }
    };
    if let Some(limit) = max.filter(|&limit| best.0.len() as u64 > limit) {
        return Err(FfError::SizeUnreachable {
            max_bytes: limit,
            smallest_bytes: least,
            width: 0,
            height: 0,
        });
    }
    check(cancelled)?;
    verify_pages(source, &best.0, true, cancelled)?;
    Ok(best)
}

/// Rasterisation is an explicit operation. It is never invoked by a missed size target.
fn reconstruct(source: &[u8], max: Option<u64>, base: Settings, cancelled: &dyn Fn() -> bool) -> Result<Candidate> {
    let view = Pdfium::get()?.open(source.to_vec(), None)?;
    let result = search(base, max, 0, u64::MAX, true, |settings| {
        let mut out = Doc::blank();
        let mut pages = Vec::with_capacity(view.pages);
        for p in 0..view.pages {
            check(cancelled)?;
            let (w, h) = view.size(p)?;
            let img = image::DynamicImage::ImageRgba8(view.render(p, settings.dpi as f32)?);
            let id = images::add_pixels(&mut out, &img, Some(settings.quality))?;
            let page = crate::pages::blank_page(&mut out, w as f64, h as f64, None)?;
            let key = out.add_resource(page, "XObject", "Im", id.into())?;
            out.set_page_content(page, format!("q {w:.3} 0 0 {h:.3} 0 0 cm /{key} Do Q").into_bytes())?;
            pages.push(page);
        }
        out.set_pages(&pages)?;
        out.warn(
            "reconstructed",
            "pages are now pictures. Searchable text, links, forms and bookmarks were removed.",
        );
        Ok((out.save()?, out.warnings))
    })?;
    drop(view);
    verify_pages(source, &result.0, false, cancelled)?;
    Ok(result)
}

/// Page count and extractable text must match the source.
pub fn verify_same(a: &[u8], b: &[u8]) -> Result<()> {
    verify_pages(a, b, true, &|| false)
}

fn verify_pages(a: &[u8], b: &[u8], text: bool, cancelled: &dyn Fn() -> bool) -> Result<()> {
    let lib = Pdfium::get()?;
    let (a, b) = (lib.open(a.to_vec(), None)?, lib.open(b.to_vec(), None)?);
    if a.pages != b.pages {
        return Err(FfError::verify("the page count changed"));
    }
    for p in 0..a.pages {
        check(cancelled)?;
        if text && a.text(p)?.plain() != b.text(p)?.plain() {
            return Err(FfError::verify(format!("the text of page {} changed", p + 1)));
        }
        if !text {
            let (w, h) = a.size(p)?;
            let dpi = 72. * (256. / w.max(h)).min(1.);
            let (left, right) = (a.render(p, dpi)?, b.render(p, dpi)?);
            let diff: u64 = left.iter().zip(right.iter()).map(|(a, b)| a.abs_diff(*b) as u64).sum();
            if left.dimensions() != right.dimensions() || diff > left.len() as u64 * 24 {
                return Err(FfError::verify(format!(
                    "page {} changed substantially during reconstruction",
                    p + 1
                )));
            }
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
            for k in ["Filter", "DecodeParms", "Decode", "Length"] {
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
