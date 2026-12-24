//! Image XObjects: embedding, decoding and extraction.
use crate::doc::{name, num, Doc};
use ff_core::{FfError, Result};
use ff_imaging::decode;
use image::{DynamicImage, GrayImage, RgbImage};
use lopdf::{Dictionary, Object, ObjectId, Stream};

fn base(w: u32, h: u32, space: &str) -> Dictionary {
    Dictionary::from_iter([
        ("Type", name("XObject")),
        ("Subtype", name("Image")),
        ("Width", (w as i64).into()),
        ("Height", (h as i64).into()),
        ("BitsPerComponent", 8.into()),
        ("ColorSpace", name(space)),
    ])
}

/// Adds a picture; upright RGB or grey JPEG data is stored untouched. Returns id and pixel size.
pub fn embed(doc: &mut Doc, bytes: &[u8]) -> Result<(ObjectId, u32, u32)> {
    let i = decode::inspect(bytes, "")?;
    if i.format == "jpeg"
        && i.orientation == 1
        && i.profile.as_deref() != Some("CMYK")
        && i.metadata.is_empty()
        && i.profile.as_deref().is_none_or(|p| p.to_lowercase().contains("srgb"))
    {
        let mut d = base(
            i.width,
            i.height,
            if i.channels == 1 { "DeviceGray" } else { "DeviceRGB" },
        );
        d.set("Filter", name("DCTDecode"));
        return Ok((
            doc.d.add_object(Stream::new(d, bytes.to_vec()).with_compression(false)),
            i.width,
            i.height,
        ));
    }
    let mut p = decode::decode(bytes, Some(1600))?;
    ff_imaging::geometry::orient(&mut p)?;
    ff_imaging::metadata::to_srgb(&mut p)?;
    for w in p.warnings.clone() {
        doc.warn(&w.code, w.detail);
    }
    if p.frames.len() > 1 {
        doc.warn(
            "first-frame-only",
            "a PDF can’t play animation, so only the first frame was placed",
        );
    }
    let (w, h) = p.size();
    let photo = matches!(p.source_format.as_str(), "jpeg" | "heic" | "avif") && !p.has_alpha();
    let id = add_pixels(doc, p.image(), photo.then_some(90))?;
    Ok((id, w, h))
}

/// Stores pixels as JPEG at the given quality, or losslessly.
pub fn add_pixels(doc: &mut Doc, img: &DynamicImage, jpeg: Option<u8>) -> Result<ObjectId> {
    let (w, h) = (img.width(), img.height());
    if let Some(q) = jpeg {
        let mut d = base(w, h, "DeviceRGB");
        d.set("Filter", name("DCTDecode"));
        return Ok(doc
            .d
            .add_object(Stream::new(d, jpeg_bytes(img, q)?).with_compression(false)));
    }
    let rgba = img.to_rgba8();
    let gray = rgba.pixels().all(|p| p[0] == p[1] && p[1] == p[2]);
    let data: Vec<u8> = if gray {
        rgba.pixels().map(|p| p[0]).collect()
    } else {
        rgba.pixels().flat_map(|p| [p[0], p[1], p[2]]).collect()
    };
    let mut d = base(w, h, if gray { "DeviceGray" } else { "DeviceRGB" });
    if rgba.pixels().any(|p| p[3] != 255) {
        let m = doc.add_stream(base(w, h, "DeviceGray"), rgba.pixels().map(|p| p[3]).collect());
        d.set("SMask", m);
    }
    Ok(doc.add_stream(d, data))
}
pub fn jpeg_bytes(img: &DynamicImage, q: u8) -> Result<Vec<u8>> {
    use ff_imaging::{codec, Frame, Picture};
    let p = Picture {
        frames: vec![Frame {
            image: DynamicImage::ImageRgba8(img.to_rgba8()),
            delay_ms: 0,
        }],
        hdr: None,
        icc: None,
        exif: None,
        ppi: None,
        source_format: String::new(),
        orientation: 1,
        plays: 0,
        touched: true,
        policy: Default::default(),
        warnings: vec![],
    };
    codec::encode(
        &p,
        ff_core::ImageFormat::Jpeg,
        &codec::Settings {
            quality: q,
            lossless: false,
            progressive: false,
            full_chroma: false,
            background: [255; 4],
        },
    )
}

pub fn filter(doc: &Doc, s: &Stream) -> String {
    match doc.key(&s.dict, "Filter") {
        Some(Object::Name(n)) => String::from_utf8_lossy(n).into_owned(),
        Some(Object::Array(a)) => a
            .iter()
            .filter_map(|o| doc.get(o).as_name().ok())
            .map(|n| String::from_utf8_lossy(n).into_owned())
            .collect::<Vec<_>>()
            .join("+"),
        _ => String::new(),
    }
}

/// Whether every step only packs bytes, without knowing about pictures.
pub fn plain_packing(filter: &str) -> bool {
    filter.is_empty()
        || filter.split('+').all(|name| {
            matches!(
                name,
                "FlateDecode"
                    | "Fl"
                    | "LZWDecode"
                    | "LZW"
                    | "ASCIIHexDecode"
                    | "AHx"
                    | "ASCII85Decode"
                    | "A85"
                    | "RunLengthDecode"
                    | "RL"
            )
        })
}

/// A JPEG that was also written out as letters, or packed once more, as it was before that. The picture is the
/// same byte for byte, and only in this form can it be worked on.
pub(crate) fn unwrapped_jpeg(doc: &Doc, s: &Stream) -> Option<Stream> {
    let names = filter(doc, s);
    let (outer, last) = names.rsplit_once('+')?;
    let settings = doc.key(&s.dict, "DecodeParms").is_some_and(|p| {
        !p.as_array()
            .is_ok_and(|a| a.iter().all(|o| matches!(doc.get(o), Object::Null)))
    });
    if !matches!(last, "DCTDecode" | "DCT") || !plain_packing(outer) || settings {
        return None;
    }
    let mut packed = s.clone();
    packed.dict = Dictionary::new();
    packed
        .dict
        .set("Filter", Object::Array(outer.split('+').map(name).collect()));
    let jpeg = packed.get_plain_content_with_limit(crate::doc::STREAM_LIMIT).ok()?;
    if !jpeg.starts_with(&[0xFF, 0xD8]) {
        return None;
    }
    let mut d = s.dict.clone();
    d.remove(b"DecodeParms");
    d.set("Filter", name("DCTDecode"));
    Some(Stream::new(d, jpeg).with_compression(false))
}

/// A component's decoded range is applied before encoding. Skip unsupported mappings
/// rather than silently dropping the range or applying it twice on the next open.
fn ranges(doc: &Doc, s: &Stream, n: usize, indexed: bool, depth: u32) -> Option<[[f64; 2]; 3]> {
    let mut result = [[0., 1.]; 3];
    if !s.dict.has(b"Decode") {
        return Some(result);
    }
    let a = doc.key(&s.dict, "Decode")?.as_array().ok()?;
    if a.len() != n * 2 {
        return None;
    }
    for (r, pair) in result.iter_mut().zip(a.as_chunks::<2>().0.iter()) {
        *r = [num(doc.get(&pair[0]))?, num(doc.get(&pair[1]))?];
        if indexed {
            if *r != [0., ((1u16 << depth) - 1) as f64] {
                return None;
            }
        } else if !r.iter().all(|v| (0.0..=1.0).contains(v)) {
            return None;
        }
    }
    Some(result)
}

/// Decodes only colour spaces and filters whose interpretation we can preserve.
pub fn pixels(doc: &Doc, s: &Stream) -> Result<Option<DynamicImage>> {
    let g = |k: &str| {
        doc.key(&s.dict, k)
            .and_then(|v| v.as_i64().ok())
            .and_then(|v| u32::try_from(v).ok())
            .unwrap_or_default()
    };
    let (w, h, mut bpc) = (g("Width"), g("Height"), g("BitsPerComponent"));
    let f = filter(doc, s);
    let fax = crate::bitonal::is_fax(&f);
    if fax && bpc == 0 {
        bpc = 1;
    }
    if w == 0
        || h == 0
        || !matches!(bpc, 1 | 2 | 4 | 8)
        || matches!(doc.key(&s.dict, "ImageMask"), Some(Object::Boolean(true)))
        || doc.key(&s.dict, "Mask").is_some_and(|m| m.as_array().is_ok())
    {
        return Ok(None);
    }
    let Some((n, palette)) = doc.key(&s.dict, "ColorSpace").and_then(|c| space(doc, c)) else {
        return Ok(None);
    };
    let Some(ranges) = ranges(doc, s, n, palette.is_some(), bpc) else {
        return Ok(None);
    };
    let map = |i: usize, value: u8| {
        let [lo, hi] = ranges[i];
        (lo * 255. + (hi - lo) * value as f64).round() as u8
    };
    decode::check_budget(w, h, 4, 2)?;
    if matches!(f.as_str(), "DCTDecode" | "DCT") {
        if palette.is_some() || bpc != 8 || s.dict.has(b"DecodeParms") {
            return Ok(None);
        }
        let Ok(i) = decode::inspect(&s.content, "") else {
            return Ok(None);
        };
        if i.format != "jpeg"
            || (i.width, i.height) != (w, h)
            || i.profile.as_deref() == Some("CMYK")
            || i.channels as usize != n
        {
            return Ok(None);
        }
        let Ok(p) = decode::decode(&s.content, None) else {
            return Ok(None);
        };
        let mut img = if n == 1 {
            DynamicImage::ImageLuma8(p.image().to_luma8())
        } else {
            DynamicImage::ImageRgb8(p.image().to_rgb8())
        };
        if s.dict.has(b"Decode") {
            match &mut img {
                DynamicImage::ImageLuma8(g) => g.iter_mut().for_each(|v| *v = map(0, *v)),
                DynamicImage::ImageRgb8(rgb) => rgb.iter_mut().enumerate().for_each(|(i, v)| *v = map(i % 3, *v)),
                _ => unreachable!(),
            }
        }
        return Ok(Some(img));
    }
    if bpc != 8 && n != 1
        || s.dict.has(b"Filter") && s.filters().is_err()
        || !fax && (matches!(s.dict.get(b"DecodeParms"), Ok(Object::Reference(_))) || !plain_packing(&f))
        || fax && bpc != 1
    {
        return Ok(None);
    }
    let row = (w as usize * n * bpc as usize).div_ceil(8);
    let len = row * h as usize;
    // PNG row predictors insert one byte per row before Flate.
    // Outer ASCII filters can also decode to an intermediate larger than the pixels.
    let bound = if f.contains('+') {
        crate::doc::STREAM_LIMIT
    } else {
        len.saturating_add(h as usize).min(crate::doc::STREAM_LIMIT)
    };
    let data = if fax {
        crate::bitonal::decode_fax(doc, s, w, h)
    } else {
        s.get_plain_content_with_limit(bound).ok()
    };
    let Some(data) = data else {
        return Ok(None);
    };
    if data.len() != len {
        return Ok(None);
    }
    let max = ((1u16 << bpc) - 1) as u8;
    let at = |x: u32, y: u32| -> u8 {
        let bit = x as usize * bpc as usize;
        data[y as usize * row + bit / 8] >> (8 - bpc as usize - bit % 8) & max
    };
    Ok(Some(match (&palette, n) {
        (Some(p), _) => {
            if p.len() < 3 {
                return Ok(None);
            }
            DynamicImage::ImageRgb8(RgbImage::from_fn(w, h, |x, y| {
                let i = (at(x, y) as usize).min(p.len() / 3 - 1) * 3;
                image::Rgb([p[i], p[i + 1], p[i + 2]])
            }))
        }
        (_, 1) => DynamicImage::ImageLuma8(GrayImage::from_fn(w, h, |x, y| {
            image::Luma([map(0, (at(x, y) as u16 * 255 / max as u16) as u8)])
        })),
        (_, 3) => DynamicImage::ImageRgb8(RgbImage::from_fn(w, h, |x, y| {
            let i = y as usize * row + x as usize * 3;
            image::Rgb([map(0, data[i]), map(1, data[i + 1]), map(2, data[i + 2])])
        })),
        _ => return Ok(None),
    }))
}
/// Copies a value and what it refers to into another document, up to a readable depth.
fn carry(doc: &Doc, o: &Object, into: &mut Doc, depth: usize) -> Option<Object> {
    if depth == 0 {
        return None;
    }
    Some(match doc.get(o) {
        Object::Array(a) if a.len() <= 4096 => Object::Array(
            a.iter()
                .map(|o| carry(doc, o, into, depth - 1))
                .collect::<Option<Vec<_>>>()?,
        ),
        Object::Array(_) | Object::Reference(_) => return None,
        Object::Dictionary(d) => {
            let mut new = Dictionary::new();
            for (k, v) in d.iter() {
                new.set(k.clone(), carry(doc, v, into, depth - 1)?);
            }
            Object::Dictionary(new)
        }
        Object::Stream(s) => {
            let mut new = Dictionary::new();
            for (k, v) in s.dict.iter().filter(|e| e.0 != b"Length") {
                new.set(k.clone(), carry(doc, v, into, depth - 1)?);
            }
            into.d
                .add_object(Stream::new(new, s.content.clone()).with_compression(false))
                .into()
        }
        o => o.clone(),
    })
}
/// Numbers for each point in colour spaces that describe colours, not single inks with a name.
fn process_space(doc: &Doc, o: &Object) -> Option<usize> {
    match o {
        Object::Name(n) => match n.as_slice() {
            b"DeviceCMYK" | b"CMYK" => Some(4),
            _ => space(doc, o).map(|s| s.0),
        },
        Object::Array(a) => match doc.get(a.first()?).as_name().ok()? {
            b"ICCBased" => {
                let n = num(doc.key(&doc.get(a.get(1)?).as_stream().ok()?.dict, "N")?)?;
                [1.0, 3.0, 4.0].contains(&n).then_some(n as usize)
            }
            b"Lab" => Some(3),
            b"CalRGB" => Some(3),
            b"CalGray" => Some(1),
            b"Indexed" | b"I" => process_space(doc, doc.get(a.get(1)?)).map(|_| 1),
            _ => None,
        },
        _ => None,
    }
}
/// Whether a picture holds amounts of the four printing inks, or may hold them.
pub fn is_print_colour(doc: &Doc, s: &Stream) -> bool {
    let Some(o) = doc.key(&s.dict, "ColorSpace") else {
        return filter(doc, s) == "JPXDecode";
    };
    let base = match o {
        Object::Array(a) if matches!(a.first().map(|n| doc.get(n)), Some(Object::Name(n)) if n == b"Indexed") => {
            a.get(1).map_or(o, |b| doc.get(b))
        }
        o => o,
    };
    process_space(doc, base) == Some(4)
}
/// Whether a picture is made of inks with a name, such as a spot colour.
pub fn is_named_ink(doc: &Doc, s: &Stream) -> bool {
    let Some(Object::Array(a)) = doc.key(&s.dict, "ColorSpace") else {
        return false;
    };
    let named = |o: Option<&Object>| matches!(o.map(|o| doc.get(o)), Some(Object::Name(n)) if matches!(n.as_slice(), b"Separation" | b"DeviceN"));
    named(a.first())
        || a.get(1)
            .and_then(|b| doc.get(b).as_array().ok())
            .is_some_and(|b| named(b.first()))
}

/// Draws one picture with the same offline renderer as the preview, for print colours, profiles, JPEG 2000 and
/// 16-bit samples. The isolated page gets copies, because references into the original file would point elsewhere.
pub(crate) fn rendered_pixels(doc: &Doc, s: &Stream) -> Result<Option<DynamicImage>> {
    let f = filter(doc, s);
    let jpx = f == "JPXDecode";
    let n = doc.key(&s.dict, "ColorSpace").and_then(|c| process_space(doc, c));
    let packed = matches!(
        f.as_str(),
        "" | "DCTDecode" | "DCT" | "FlateDecode" | "Fl" | "LZWDecode" | "RunLengthDecode"
    );
    let known = if jpx {
        n.is_some() || !s.dict.has(b"ColorSpace")
    } else {
        packed && n.is_some()
    };
    let cut_out = doc.key(&s.dict, "Mask").is_some_and(|m| m.as_array().is_ok());
    if !known
        || cut_out
        || ["ImageMask", "SMaskInData", "F"]
            .iter()
            .any(|k| s.dict.has(k.as_bytes()))
    {
        return Ok(None);
    }
    let dimension = |k| {
        doc.key(&s.dict, k)
            .and_then(|v| v.as_i64().ok())
            .and_then(|v| u32::try_from(v).ok())
            .unwrap_or_default()
    };
    let (w, h, bits) = (dimension("Width"), dimension("Height"), dimension("BitsPerComponent"));
    if w == 0 || h == 0 || (!jpx && !matches!(bits, 8 | 16)) {
        return Ok(None);
    }
    decode::check_budget(w, h, 4, 3)?;
    let mut picture = Doc::blank();
    let mut d = base(w, h, "DeviceRGB");
    d.remove(b"ColorSpace");
    d.remove(b"BitsPerComponent");
    if !jpx {
        d.set("BitsPerComponent", bits as i64);
    }
    for k in ["ColorSpace", "DecodeParms"] {
        if let Some(o) = doc.key(&s.dict, k) {
            let Some(o) = carry(doc, o, &mut picture, 8) else {
                return Ok(None);
            };
            d.set(k, o);
        }
    }
    if !f.is_empty() {
        d.set("Filter", name(&f));
    }
    if s.dict.has(b"Decode") {
        let Some(a) = doc.key(&s.dict, "Decode").and_then(|a| a.as_array().ok()) else {
            return Ok(None);
        };
        if jpx || Some(a.len()) != n.map(|n| n * 2) || !a.iter().all(|v| matches!(num(doc.get(v)), Some(0. | 1.))) {
            return Ok(None);
        }
        d.set("Decode", Object::Array(a.iter().map(|v| doc.get(v).clone()).collect()));
    }
    let page = crate::pages::blank_page(&mut picture, 72., 72., None)?;
    let id = picture
        .d
        .add_object(Stream::new(d, s.content.clone()).with_compression(false));
    let key = picture.add_resource(page, "XObject", "Im", id.into())?;
    picture.set_page_content(page, format!("q 72 0 0 72 0 0 cm /{key} Do Q").into_bytes())?;
    picture.set_pages(&[page])?;
    crate::Pdfium::get()?.open(picture.save()?, None)?.opaque_image(w, h)
}

/// Whether the samples are plain RGB, so a re-encoded picture can keep its own colour space.
pub fn is_rgb(doc: &Doc, s: &Stream) -> bool {
    matches!(
        doc.key(&s.dict, "ColorSpace").and_then(|c| space(doc, c)),
        Some((3, None))
    )
}
/// Numbers stored for each pixel: 1 for grey or a palette, 3 for RGB.
pub fn components(doc: &Doc, s: &Stream) -> Option<usize> {
    space(doc, doc.key(&s.dict, "ColorSpace")?).map(|x| x.0)
}
pub fn has_palette(doc: &Doc, s: &Stream) -> bool {
    matches!(
        doc.key(&s.dict, "ColorSpace").and_then(|c| space(doc, c)),
        Some((_, Some(_)))
    )
}
/// Grey or RGB numbers, whatever profile describes them.
pub fn plain_space(doc: &Doc, o: &Object) -> bool {
    matches!(space(doc, o), Some((_, None)))
}
/// Component count and optional RGB palette.
fn space(doc: &Doc, o: &Object) -> Option<(usize, Option<Vec<u8>>)> {
    match o {
        Object::Name(n) => match n.as_slice() {
            b"DeviceRGB" | b"CalRGB" | b"RGB" => Some((3, None)),
            b"DeviceGray" | b"CalGray" | b"G" => Some((1, None)),
            _ => None,
        },
        Object::Array(a) => match doc.get(a.first()?).as_name().ok()? {
            b"ICCBased" => match num(doc.key(&doc.get(a.get(1)?).as_stream().ok()?.dict, "N")?)? as i64 {
                1 => Some((1, None)),
                3 => Some((3, None)),
                _ => None,
            },
            b"CalRGB" => Some((3, None)),
            b"CalGray" => Some((1, None)),
            b"Indexed" => {
                // Only device palettes can safely be expanded into DeviceRGB.
                let n = match doc.get(a.get(1)?).as_name().ok()? {
                    b"DeviceRGB" | b"RGB" => 3,
                    b"DeviceGray" | b"G" => 1,
                    _ => return None,
                };
                let last = doc.get(a.get(2)?).as_i64().ok()?;
                if !(0..=255).contains(&last) {
                    return None;
                }
                let len = n * (last as usize + 1);
                let table = match doc.get(a.get(3)?) {
                    Object::String(b, _) => b.get(..len)?.to_vec(),
                    Object::Stream(s) => s.get_plain_content_with_limit(len).ok()?.get(..len)?.to_vec(),
                    _ => return None,
                };
                Some((
                    1,
                    Some(if n == 3 {
                        table
                    } else {
                        table.iter().flat_map(|v| [*v; 3]).collect()
                    }),
                ))
            }
            _ => None,
        },
        _ => None,
    }
}

/// Original embedded pictures, combined with their transparency masks where present.
/// The second value counts pictures in encodings that can't be written as a common file.
#[allow(clippy::type_complexity)]
pub fn extract(doc: &Doc) -> Result<(Vec<(String, &'static str, Vec<u8>)>, usize)> {
    let mut out = vec![];
    let mut skipped = 0;
    let mut seen = std::collections::HashSet::new();
    for (pi, page) in doc.page_ids().into_iter().enumerate() {
        for id in crate::walk::page_xobjects(doc, page) {
            let Ok(Object::Stream(s)) = doc.d.get_object(id) else {
                continue;
            };
            if doc.key(&s.dict, "Subtype").and_then(|n| n.as_name().ok()) != Some(b"Image") || !seen.insert(id) {
                continue;
            }
            let label = format!("page-{:03}-image-{:02}", pi + 1, out.len() + 1);
            let mask = doc.key(&s.dict, "SMask").and_then(|m| m.as_stream().ok());
            match filter(doc, s).as_str() {
                "DCTDecode" if mask.is_none() && !s.dict.has(b"Decode") => {
                    out.push((label, "jpg", s.content.clone()));
                    continue;
                }
                "JPXDecode" => {
                    out.push((label, "jp2", s.content.clone()));
                    continue;
                }
                _ => {}
            }
            let Some(img) = pixels(doc, s)? else {
                skipped += 1;
                continue;
            };
            let mut rgba = img.to_rgba8();
            if let Some(m) = mask.map(|m| pixels(doc, m)).transpose()?.flatten() {
                let m = m
                    .resize_exact(rgba.width(), rgba.height(), image::imageops::Triangle)
                    .to_luma8();
                rgba.pixels_mut().zip(m.pixels()).for_each(|(p, m)| p[3] = m[0]);
            }
            let mut c = std::io::Cursor::new(vec![]);
            rgba.write_to(&mut c, image::ImageFormat::Png)
                .map_err(|_| FfError::damaged("picture"))?;
            out.push((label, "png", c.into_inner()));
        }
    }
    Ok((out, skipped))
}

/// One page per image. `page` is a size in points; none uses the image's own print size.
pub fn image_page(doc: &mut Doc, bytes: &[u8], page: Option<[f32; 2]>, margin: f32) -> Result<ObjectId> {
    let ppi = decode::inspect(bytes, "")?
        .ppi
        .filter(|p| (30.0..=2400.0).contains(p))
        .unwrap_or(96.0) as f64;
    let (id, w, h) = embed(doc, bytes)?;
    let (iw, ih) = (w as f64 * 72.0 / ppi, h as f64 * 72.0 / ppi);
    let m = margin.max(0.0) as f64;
    let (pw, ph) = match page {
        // Turn the paper to match the picture.
        Some([a, b]) => {
            let (a, b) = (a as f64, b as f64);
            if (a > b) != (w > h) && w != h {
                (b, a)
            } else {
                (a, b)
            }
        }
        None => {
            let k = (14_000.0 / iw.max(ih)).min(1.0);
            (iw * k + 2.0 * m, ih * k + 2.0 * m)
        }
    };
    let k = ((pw - 2.0 * m) / w as f64).min((ph - 2.0 * m) / h as f64);
    if !(k > 0.0 && k.is_finite()) {
        return Err(FfError::invalid("the margins leave no room for the picture"));
    }
    let (dw, dh) = (w as f64 * k, h as f64 * k);
    let content = format!(
        "q {dw:.3} 0 0 {dh:.3} {:.3} {:.3} cm /Im0 Do Q",
        (pw - dw) / 2.0,
        (ph - dh) / 2.0
    );
    let c = doc.add_stream(Dictionary::new(), content.into_bytes());
    let res = Dictionary::from_iter([(
        "XObject",
        Object::Dictionary(Dictionary::from_iter([("Im0", id.into())])),
    )]);
    Ok(doc.d.add_object(Dictionary::from_iter([
        ("Type", name("Page")),
        ("MediaBox", crate::doc::rect([0.0, 0.0, pw, ph])),
        ("Resources", Object::Dictionary(res)),
        ("Contents", c.into()),
    ])))
}
