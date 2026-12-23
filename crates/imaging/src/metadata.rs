//! Reading, filtering and writing of embedded metadata.
use crate::Picture;
use exif::{In, Reader, Tag, Value};
use ff_core::{FfError, ImageFormat, MetadataPolicy, Result};
use image::DynamicImage;
use img_parts::{Bytes, ImageEXIF, ImageICC};
use std::io::Cursor;

/// TIFF-structured EXIF block, without the `Exif\0\0` prefix.
pub fn raw_exif(b: &[u8]) -> Option<Vec<u8>> {
    if b.starts_with(b"II*\0") || b.starts_with(b"MM\0*") {
        return None;
    }
    let v = img_parts::DynImage::from_bytes(Bytes::copy_from_slice(b))
        .ok()??
        .exif()?;
    Some(v.strip_prefix(b"Exif\0\0").unwrap_or(&v).to_vec())
}
fn parse(raw: &[u8]) -> Option<exif::Exif> {
    Reader::new().read_raw(raw.to_vec()).ok()
}

pub fn orientation(raw: &[u8]) -> Option<u8> {
    let v = parse(raw)?
        .get_field(Tag::Orientation, In::PRIMARY)?
        .value
        .get_uint(0)?;
    (1..=8).contains(&v).then_some(v as u8)
}
/// When the photo was taken, as `2024-05-31T18:04:59`. The time zone is left out, as cameras often do.
pub fn taken(raw: &[u8]) -> Option<String> {
    let e = parse(raw)?;
    [Tag::DateTimeOriginal, Tag::DateTimeDigitized, Tag::DateTime]
        .into_iter()
        .find_map(|t| {
            let Value::Ascii(v) = &e.get_field(t, In::PRIMARY)?.value else {
                return None;
            };
            let d = exif::DateTime::from_ascii(v.first()?).ok()?;
            let real = d.year > 1800 && (1..=12).contains(&d.month) && (1..=31).contains(&d.day);
            (real && d.hour < 24 && d.minute < 60 && d.second < 61).then(|| {
                format!(
                    "{:04}-{:02}-{:02}T{:02}:{:02}:{:02}",
                    d.year, d.month, d.day, d.hour, d.minute, d.second
                )
            })
        })
}
/// The same for a whole file, without decoding its pixels.
pub fn taken_from(b: &[u8]) -> Option<String> {
    use crate::decode::{sniff, Source};
    let raw = match sniff(b)? {
        Source::Heif | Source::Avif => crate::bmff::Container::read(b).ok()?.exif(),
        Source::Raster(image::ImageFormat::Tiff) => Some(b.to_vec()),
        _ => raw_exif(b),
    };
    taken(&raw?)
}
pub fn has_gps(raw: &[u8]) -> bool {
    parse(raw).is_some_and(|e| e.fields().any(|f| f.tag.context() == exif::Context::Gps))
}
pub fn exif_ppi(raw: &[u8]) -> Option<f32> {
    let e = parse(raw)?;
    let Value::Rational(r) = &e.get_field(Tag::XResolution, In::PRIMARY)?.value else {
        return None;
    };
    let v = r.first()?.to_f32();
    let cm = e
        .get_field(Tag::ResolutionUnit, In::PRIMARY)
        .and_then(|f| f.value.get_uint(0))
        == Some(3);
    (v.is_finite() && v > 0.0).then_some(if cm { v * 2.54 } else { v })
}
pub fn ppi(b: &[u8], exif: Option<&[u8]>) -> Option<f32> {
    if b.len() > 18 && b.starts_with(&[0xFF, 0xD8, 0xFF, 0xE0]) && &b[6..10] == b"JFIF" {
        let x = u16::from_be_bytes([b[14], b[15]]) as f32;
        match b[13] {
            1 if x > 1.0 => return Some(x),
            2 if x > 0.0 => return Some(x * 2.54),
            _ => {}
        }
    }
    if let Some(c) = png_chunk(b, b"pHYs").filter(|c| c.len() == 9 && c[8] == 1) {
        return Some((u32::from_be_bytes([c[0], c[1], c[2], c[3]]) as f32 * 0.0254 * 100.0).round() / 100.0);
    }
    if b.starts_with(b"II*\0") || b.starts_with(b"MM\0*") {
        return exif_ppi(b);
    }
    exif.and_then(exif_ppi)
}

fn png_chunks(b: &[u8]) -> impl Iterator<Item = (&[u8], &[u8])> {
    let mut i = if b.starts_with(b"\x89PNG\r\n\x1a\n") {
        8
    } else {
        b.len()
    };
    std::iter::from_fn(move || {
        let n = u32::from_be_bytes(b.get(i..i + 4)?.try_into().ok()?) as usize;
        let r = (b.get(i + 4..i + 8)?, b.get(i + 8..i.checked_add(8)?.checked_add(n)?)?);
        i += n + 12;
        Some(r)
    })
}
pub(crate) fn png_chunk<'a>(b: &'a [u8], kind: &[u8; 4]) -> Option<&'a [u8]> {
    png_chunks(b).find(|c| c.0 == kind).map(|c| c.1)
}

pub(crate) fn riff_chunks(b: &[u8]) -> impl Iterator<Item = (&[u8], &[u8])> {
    let mut i = if b.len() > 12 && &b[8..12] == b"WEBP" {
        12
    } else {
        b.len()
    };
    std::iter::from_fn(move || {
        let n = u32::from_le_bytes(b.get(i + 4..i + 8)?.try_into().ok()?) as usize;
        let r = (b.get(i..i + 4)?, b.get(i + 8..i.checked_add(8)?.checked_add(n)?)?);
        i += 8 + n + (n & 1);
        Some(r)
    })
}

pub fn frame_count(b: &[u8], f: image::ImageFormat) -> u32 {
    match f {
        image::ImageFormat::Png => png_chunk(b, b"acTL")
            .and_then(|c| c.get(..4)?.try_into().ok())
            .map_or(1, u32::from_be_bytes),
        image::ImageFormat::WebP => (riff_chunks(b).filter(|c| c.0 == b"ANMF").count() as u32).max(1),
        image::ImageFormat::Gif => gif_frames(b).unwrap_or(1),
        _ => 1,
    }
}

/// How often an animation plays, 0 meaning without end.
pub fn plays(b: &[u8], f: image::ImageFormat) -> u32 {
    match f {
        image::ImageFormat::Png => png_chunk(b, b"acTL")
            .and_then(|c| c.get(4..8)?.try_into().ok())
            .map_or(0, u32::from_be_bytes),
        image::ImageFormat::WebP => riff_chunks(b)
            .find(|c| c.0 == b"ANIM")
            .and_then(|c| c.1.get(4..6)?.try_into().ok())
            .map_or(0, |v| u16::from_le_bytes(v) as u32),
        image::ImageFormat::Gif => {
            // The number says how often to start again; without it the pictures are shown once.
            let at = b
                .windows(13)
                .position(|w| &w[..11] == b"NETSCAPE2.0" && w[11..] == [3, 1]);
            match at.and_then(|i| b.get(i + 13..i + 15)) {
                Some(n) => match u16::from_le_bytes([n[0], n[1]]) as u32 {
                    0 => 0,
                    n => n + 1,
                },
                None => 1,
            }
        }
        _ => 0,
    }
}

/// One entry of the directory a page starts with.
pub fn tiff_entry(b: &[u8], directory: u32, tag: u16) -> Option<u32> {
    let le = b.starts_with(b"II");
    let num = |i: usize, n: usize| -> Option<u32> {
        let v = b.get(i..i.checked_add(n)?)?.iter().map(|v| *v as u32);
        Some(if le {
            v.rev().fold(0, |a, b| a << 8 | b)
        } else {
            v.fold(0, |a, b| a << 8 | b)
        })
    };
    let at = directory as usize;
    (0..num(at, 2)? as usize)
        .map(|i| at + 2 + i * 12)
        .find(|e| num(*e, 2) == Some(tag as u32))
        .and_then(|e| match num(e + 2, 2)? {
            1 => num(e + 8, 1),
            3 => num(e + 8, 2),
            _ => num(e + 8, 4),
        })
}

// Walk the GIF block lengths without expanding pixel data. Palette entries
// and extension payloads can contain image separator bytes themselves.
fn gif_frames(bytes: &[u8]) -> Option<u32> {
    let palette = |packed: u8| if packed & 128 == 0 { 0 } else { 6usize << (packed & 7) };
    let mut rest = bytes.get(13 + palette(*bytes.get(10)?)..)?;
    let mut count = 0u32;
    loop {
        match *rest.first()? {
            0x3b => return Some(count.max(1)),
            0x21 => rest = rest.get(2..)?,
            0x2c => {
                // Descriptor, optional local palette and LZW minimum code size.
                rest = rest.get(11 + palette(*rest.get(9)?)..)?;
                count = count.checked_add(1)?;
            }
            _ => return None,
        }
        loop {
            let (&n, data) = rest.split_first()?;
            rest = data.get(n as usize..)?;
            if n == 0 {
                break;
            }
        }
    }
}

/// Follows the directory chain; stops at cycles.
pub fn tiff_pages(b: &[u8]) -> u32 {
    tiff_offsets(b).len().max(1) as u32
}
/// Where each page's directory starts.
pub fn tiff_offsets(b: &[u8]) -> Vec<u32> {
    let le = b.starts_with(b"II");
    let u16_ = |i: usize| {
        b.get(i..i + 2).map(|c| {
            if le {
                u16::from_le_bytes([c[0], c[1]])
            } else {
                u16::from_be_bytes([c[0], c[1]])
            }
        })
    };
    let u32_ = |i: usize| {
        b.get(i..i + 4).map(|c| {
            let a = [c[0], c[1], c[2], c[3]];
            if le {
                u32::from_le_bytes(a)
            } else {
                u32::from_be_bytes(a)
            }
        })
    };
    let (mut at, mut seen) = (u32_(4).unwrap_or(0), vec![]);
    let mut met = std::collections::HashSet::new();
    while at != 0 && met.insert(at) {
        seen.push(at);
        let Some(c) = u16_(at as usize) else { break };
        at = u32_(at as usize + 2 + c as usize * 12).unwrap_or(0);
    }
    seen
}

/// Names of the metadata blocks present, for the inspector and verification.
pub fn list(b: &[u8], exif: Option<&[u8]>) -> Vec<String> {
    let mut v = Vec::new();
    let mut add = |c: bool, n: &str| {
        if c && !v.iter().any(|x: &String| x == n) {
            v.push(n.to_owned())
        }
    };
    if let Some(e) = exif {
        add(true, "EXIF");
        add(has_gps(e), "GPS position");
    }
    let has = |n: &[u8]| b.windows(n.len()).any(|w| w == n);
    if b.starts_with(&[0xFF, 0xD8]) {
        if let Ok(j) = img_parts::jpeg::Jpeg::from_bytes(Bytes::copy_from_slice(b)) {
            for s in j.segments() {
                let c = s.contents();
                add(s.marker() == 0xE1 && c.starts_with(b"http://ns.adobe.com/x"), "XMP");
                add(s.marker() == 0xED, "IPTC");
                add(s.marker() == 0xFE, "Comment");
            }
        }
    } else if b.starts_with(b"\x89PNG") {
        for (k, d) in png_chunks(b) {
            let xmp = d.starts_with(b"XML:com.adobe.xmp");
            add(xmp, "XMP");
            add(!xmp && [b"tEXt", b"iTXt", b"zTXt"].iter().any(|t| k == *t), "Text");
            add(k == b"tIME", "Timestamp");
        }
    } else if riff_chunks(b).any(|c| c.0 == b"XMP ") {
        add(true, "XMP");
    } else if b.starts_with(b"II*\0") || b.starts_with(b"MM\0*") {
        if let Some(e) = parse(b) {
            let any = |t: &[Tag]| t.iter().any(|t| e.get_field(*t, In::PRIMARY).is_some());
            add(
                any(&[
                    Tag::Artist,
                    Tag::Software,
                    Tag::Copyright,
                    Tag::DateTime,
                    Tag::ImageDescription,
                    Tag::Make,
                    Tag::Model,
                ]),
                "TIFF tags",
            );
        }
        add(has(b"<x:xmpmeta"), "XMP");
    }
    v
}

pub fn profile_name(icc: &[u8]) -> String {
    let p = moxcms::ColorProfile::new_from_slice(icc).ok();
    p.and_then(|p| match p.description? {
        moxcms::ProfileText::PlainString(s) => Some(s),
        moxcms::ProfileText::Localizable(l) => l.first().map(|x| x.value.clone()),
        moxcms::ProfileText::Description(d) => Some(d.ascii_string),
    })
    .map(|s| s.trim_matches(char::from(0)).to_owned())
    .filter(|s| !s.is_empty())
    .unwrap_or_else(|| "Embedded profile".into())
}

/// A profile for wide colour that a file only names by number. None for ordinary screen colour.
pub fn named_profile(primaries: u16, transfer: u16) -> Option<Vec<u8>> {
    use moxcms::ColorProfile;
    let p = match (primaries, transfer) {
        (12, 2 | 13) => ColorProfile::new_display_p3(),
        (9, 1 | 6 | 14 | 15) => ColorProfile::new_bt2020(),
        _ => return None,
    };
    p.encode().ok()
}

/// HDR colours that a profile names by number.
pub fn hdr_of(icc: &[u8]) -> Option<crate::hdr::Hdr> {
    let p = moxcms::ColorProfile::new_from_slice(icc).ok()?.cicp?;
    crate::hdr::of(p.color_primaries as u16, p.transfer_characteristics as u16)
}
/// Whether a profile only says what is assumed without one.
pub fn is_srgb(icc: &[u8]) -> bool {
    profile_name(icc).to_ascii_lowercase().contains("srgb")
}

/// The code points of a profile that describes one of the two wide colour spaces with a number of their own.
pub fn numbered(icc: &[u8]) -> Option<(u16, u16)> {
    use moxcms::{ColorProfile, DataColorSpace, Layout, TransformOptions};
    let own = ColorProfile::new_from_slice(icc)
        .ok()
        .filter(|p| p.color_space == DataColorSpace::Rgb)?;
    let steps = [0u8, 64, 128, 192, 255];
    let grid: Vec<u8> = (0..125)
        .flat_map(|n| [steps[n / 25], steps[n / 5 % 5], steps[n % 5]])
        .collect();
    [
        (ColorProfile::new_display_p3(), (12, 13)),
        (ColorProfile::new_bt2020(), (9, 14)),
    ]
    .into_iter()
    .find_map(|(p, code)| {
        // The same colours in, the same numbers out: then both say the same.
        let t = own
            .create_transform_8bit(Layout::Rgb, &p, Layout::Rgb, TransformOptions::default())
            .ok()?;
        let mut out = vec![0; grid.len()];
        t.transform(&grid, &mut out).ok()?;
        grid.iter().zip(&out).all(|(a, b)| a.abs_diff(*b) <= 2).then_some(code)
    })
}

/// Colour-manages to sRGB and drops the profile.
pub fn to_srgb(pic: &mut Picture) -> Result<()> {
    use moxcms::{ColorProfile, Layout, TransformOptions};
    crate::hdr::to_screen(pic)?;
    let Some(icc) = pic.icc.take() else { return Ok(()) };
    let src = match ColorProfile::new_from_slice(&icc) {
        Ok(p) if p.color_space == moxcms::DataColorSpace::Rgb => p,
        Ok(_) => {
            pic.warn("profile-ignored", "the embedded profile does not describe RGB data");
            return Ok(());
        }
        Err(_) => {
            pic.warn("profile-ignored", "the embedded colour profile is damaged");
            return Ok(());
        }
    };
    if is_srgb(&icc) {
        return Ok(());
    }
    let dst = ColorProfile::new_srgb();
    let o = TransformOptions::default();
    let fail = |_| FfError::damaged("colour profile");
    for f in &mut pic.frames {
        let w = f.image.width() as usize;
        match &mut f.image {
            DynamicImage::ImageRgba8(i) => {
                let t = src
                    .create_transform_8bit(Layout::Rgba, &dst, Layout::Rgba, o)
                    .map_err(fail)?;
                let mut row = vec![0; w * 4];
                for r in i.chunks_exact_mut(w * 4) {
                    t.transform(r, &mut row).map_err(fail)?;
                    r.copy_from_slice(&row);
                }
            }
            DynamicImage::ImageRgba16(i) => {
                let t = src
                    .create_transform_16bit(Layout::Rgba, &dst, Layout::Rgba, o)
                    .map_err(fail)?;
                let mut row = vec![0; w * 4];
                for r in i.chunks_exact_mut(w * 4) {
                    t.transform(r, &mut row).map_err(fail)?;
                    r.copy_from_slice(&row);
                }
            }
            _ => {}
        }
    }
    pic.touched = true;
    Ok(())
}

/// Copies the camera fields of a source, without preview images, vendor blobs or stale geometry.
fn clean_exif(raw: &[u8], orientation: u8) -> Option<Vec<u8>> {
    let e = parse(raw)?;
    let skip = [
        Tag::Orientation,
        Tag::MakerNote,
        Tag::PixelXDimension,
        Tag::PixelYDimension,
        Tag::ImageWidth,
        Tag::ImageLength,
        Tag::XResolution,
        Tag::YResolution,
        Tag::ResolutionUnit,
    ];
    let fields: Vec<_> = e
        .fields()
        .filter(|f| f.ifd_num == In::PRIMARY && !skip.contains(&f.tag))
        .collect();
    let o = exif::Field {
        tag: Tag::Orientation,
        ifd_num: In::PRIMARY,
        value: Value::Short(vec![orientation as u16]),
    };
    let mut w = exif::experimental::Writer::new();
    fields.iter().for_each(|f| w.push_field(f));
    if orientation != 1 {
        w.push_field(&o);
    } else if fields.is_empty() {
        return None;
    }
    let mut out = Cursor::new(Vec::new());
    w.write(&mut out, false).ok()?;
    Some(out.into_inner())
}

/// What will be embedded, given the policy.
pub struct Embed {
    pub icc: Option<Vec<u8>>,
    pub exif: Option<Vec<u8>>,
    pub ppi: Option<f32>,
    pub hdr: Option<crate::hdr::Hdr>,
}
pub fn plan(pic: &Picture) -> Embed {
    let exif = match pic.policy {
        MetadataPolicy::Preserve => pic.exif.as_deref().and_then(|e| clean_exif(e, pic.orientation)),
        // Orientation is display information rather than personal data.
        _ if pic.orientation != 1 => clean_exif(EMPTY_TIFF, pic.orientation),
        _ => None,
    };
    Embed {
        icc: pic.icc.clone(),
        exif,
        ppi: pic.ppi,
        hdr: pic.hdr,
    }
}
const EMPTY_TIFF: &[u8] = b"MM\0*\0\0\0\x08\0\x01\x01\x12\0\x03\0\0\0\x01\0\x01\0\0\0\0\0\0";

/// Writes the planned metadata into finished JPEG, PNG or WebP bytes, replacing whatever was there.
pub fn embed(bytes: Vec<u8>, f: ImageFormat, m: &Embed, keep_text: bool) -> Result<Vec<u8>> {
    let bad = |_| FfError::verify("the encoded file could not be reopened");
    match f {
        ImageFormat::Jpeg => {
            let mut j = img_parts::jpeg::Jpeg::from_bytes(bytes.into()).map_err(bad)?;
            // APP0 (JFIF) and APP14 (colour transform) are structural.
            j.segments_mut().retain(|s| {
                let app = (0xE1..=0xEF).contains(&s.marker()) && s.marker() != 0xEE || s.marker() == 0xFE;
                let thumb = s.marker() == 0xE0 && !s.contents().starts_with(b"JFIF\0");
                let text =
                    s.marker() == 0xED || s.marker() == 0xFE || s.contents().starts_with(b"http://ns.adobe.com/x");
                !(thumb || app && !(keep_text && text))
            });
            j.set_exif(m.exif.clone().map(Bytes::from));
            j.set_icc_profile(m.icc.clone().map(Bytes::from));
            let mut out = j.encoder().bytes().to_vec();
            if let Some(p) = m.ppi.filter(|_| out.len() > 18 && &out[6..10] == b"JFIF") {
                let d = (p.round() as u16).to_be_bytes();
                out[13] = 1;
                out[14..18].copy_from_slice(&[d[0], d[1], d[0], d[1]]);
            }
            Ok(out)
        }
        ImageFormat::Png => {
            let mut p = img_parts::png::Png::from_bytes(bytes.into()).map_err(bad)?;
            p.chunks_mut().retain(|c| {
                let k = c.kind();
                let text = [*b"tEXt", *b"iTXt", *b"zTXt"].contains(&k);
                ![*b"eXIf", *b"tIME", *b"iCCP", *b"pHYs", *b"cICP"].contains(&k) && (keep_text || !text)
            });
            if let Some(ppi) = m.ppi {
                let d = ((ppi / 0.0254).round() as u32).to_be_bytes();
                let body = [&d[..], &d[..], &[1]].concat();
                p.chunks_mut()
                    .insert(1, img_parts::png::PngChunk::new(*b"pHYs", body.into()));
            }
            p.set_icc_profile(m.icc.clone().map(Bytes::from));
            p.set_exif(m.exif.clone().map(Bytes::from));
            if let Some(h) = m.hdr {
                let body = vec![h.primaries as u8, h.transfer as u8, 0, 1];
                p.chunks_mut()
                    .insert(1, img_parts::png::PngChunk::new(*b"cICP", body.into()));
            }
            Ok(p.encoder().bytes().to_vec())
        }
        ImageFormat::Webp => {
            let mut w = img_parts::webp::WebP::from_bytes(bytes.into()).map_err(bad)?;
            if !keep_text {
                w.remove_chunks_by_id(*b"XMP ");
            }
            w.set_icc_profile(m.icc.clone().map(Bytes::from));
            w.set_exif(m.exif.clone().map(Bytes::from));
            Ok(w.encoder().bytes().to_vec())
        }
        _ => Ok(bytes),
    }
}

/// A finished JPEG, PNG or GIF without anything about its maker, place, time or camera. Pixels, colours and the way
/// it is held stay as they are.
pub fn bare(b: &[u8]) -> Result<Vec<u8>> {
    if b.starts_with(b"GIF8") {
        return Ok(bare_gif(b).unwrap_or_else(|| b.to_vec()));
    }
    let png = b.starts_with(&[0x89]);
    let img = img_parts::DynImage::from_bytes(Bytes::copy_from_slice(b))
        .ok()
        .flatten()
        .ok_or_else(|| FfError::damaged("picture"))?;
    let raw = raw_exif(b);
    let turn = raw.as_deref().and_then(orientation).unwrap_or(1);
    let m = Embed {
        icc: img.icc_profile().map(|p| p.to_vec()),
        exif: (turn != 1).then(|| clean_exif(EMPTY_TIFF, turn)).flatten(),
        ppi: ppi(b, raw.as_deref()),
        hdr: png_chunk(b, b"cICP")
            .filter(|c| c.len() == 4 && c[2] == 0)
            .and_then(|c| crate::hdr::of(c[0] as u16, c[1] as u16)),
    };
    embed(
        b.to_vec(),
        if png { ImageFormat::Png } else { ImageFormat::Jpeg },
        &m,
        false,
    )
}
/// Leaves out comments, words and notes of programs. Only what repeats the pictures and describes colours stays.
fn bare_gif(b: &[u8]) -> Option<Vec<u8>> {
    let table = |f: u8| if f & 0x80 != 0 { 3 << ((f & 7) + 1) } else { 0 };
    let blocks = |mut i: usize| -> Option<usize> {
        while *b.get(i)? != 0 {
            i += 1 + b[i] as usize;
        }
        Some(i + 1)
    };
    let mut i = 13 + table(*b.get(10)?);
    let mut out = b.get(..i)?.to_vec();
    loop {
        let end = match *b.get(i)? {
            0x2C => blocks(i + 11 + table(*b.get(i + 9)?))?,
            0x21 => blocks(i + 2)?,
            _ => break,
        };
        let own = b.get(i..end)?;
        let kept = match own {
            [0x21, 0xF9, ..] | [0x2C, ..] => true,
            [0x21, 0xFF, 11, name @ ..] => [&b"NETSCAPE2.0"[..], b"ANIMEXTS1.0", b"ICCRGBG1012"]
                .iter()
                .any(|n| name.starts_with(n)),
            _ => false,
        };
        if kept {
            out.extend(own);
        }
        i = end;
    }
    out.push(0x3B);
    Some(out)
}

/// The standard sRGB profile, for files that must name their colour space.
pub fn srgb_profile() -> Result<Vec<u8>> {
    moxcms::ColorProfile::new_srgb()
        .encode()
        .map_err(|_| FfError::damaged("colour profile"))
}
