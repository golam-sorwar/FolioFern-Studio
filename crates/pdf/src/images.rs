//! Image XObjects: embedding, decoding and extraction.
use crate::doc::{err, name, num, Doc};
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

/// Decodes the colour spaces and filters that can be re-encoded safely; others return `None`.
pub fn pixels(doc: &Doc, s: &Stream) -> Result<Option<DynamicImage>> {
    let g = |k: &str| doc.key(&s.dict, k).and_then(num).unwrap_or(0.0) as u32;
    let (w, h, bpc) = (g("Width"), g("Height"), g("BitsPerComponent"));
    if w == 0 || h == 0 {
        return Ok(None);
    }
    decode::check_budget(w, h, 4, 2)?;
    if s.dict.has(b"Decode") || matches!(s.dict.get(b"ImageMask"), Ok(Object::Boolean(true))) {
        return Ok(None);
    }
    // Colour keys name exact sample values, which re-encoding would change.
    if doc.key(&s.dict, "Mask").is_some_and(|m| m.as_array().is_ok()) {
        return Ok(None);
    }
    let Some((n, palette)) = doc.key(&s.dict, "ColorSpace").and_then(|c| space(doc, c)) else {
        return Ok(None);
    };
    let f = filter(doc, s);
    if f == "DCTDecode" {
        if ff_imaging::decode::inspect(&s.content, "")
            .map(|i| i.profile.as_deref() == Some("CMYK") || i.channels as usize != n)
            .unwrap_or(true)
            || palette.is_some()
        {
            return Ok(None);
        }
        return Ok(decode::decode(&s.content, None).ok().map(|p| p.image().clone()));
    }
    if !(f.is_empty() || f == "FlateDecode" || f == "LZWDecode") {
        return Ok(None);
    }
    let data = s.get_plain_content_with_limit(crate::doc::STREAM_LIMIT).map_err(err)?;
    let row = (w as usize * n * bpc as usize).div_ceil(8);
    if data.len() < row * h as usize || !(bpc == 8 || bpc < 8 && n == 1 && bpc > 0) {
        return Ok(None);
    }
    let at = |x: usize, y: usize| -> u8 {
        if bpc == 8 {
            return data[y * row + x * n];
        }
        let bit = x * bpc as usize;
        data[y * row + bit / 8] >> (8 - bpc as usize - bit % 8) & ((1u16 << bpc) - 1) as u8
    };
    Ok(Some(match (&palette, n) {
        (Some(p), _) => DynamicImage::ImageRgb8(RgbImage::from_fn(w, h, |x, y| {
            let i = at(x as usize, y as usize) as usize * 3;
            image::Rgb(p.get(i..i + 3).map_or([0; 3], |c| [c[0], c[1], c[2]]))
        })),
        (_, 1) => {
            let max = ((1u16 << bpc) - 1) as u32;
            DynamicImage::ImageLuma8(GrayImage::from_fn(w, h, |x, y| {
                image::Luma([(at(x as usize, y as usize) as u32 * 255 / max) as u8])
            }))
        }
        (_, 3) => DynamicImage::ImageRgb8(RgbImage::from_fn(w, h, |x, y| {
            let i = y as usize * row + x as usize * 3;
            image::Rgb([data[i], data[i + 1], data[i + 2]])
        })),
        _ => return Ok(None),
    }))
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
                let (n, _) = space(doc, doc.get(a.get(1)?))?;
                let table = match doc.get(a.get(3)?) {
                    Object::String(b, _) => b.clone(),
                    Object::Stream(s) => doc.stream_data(s).ok()?,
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
                "DCTDecode" if mask.is_none() => {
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
