use crate::{metadata, Frame, Picture, DEFAULT_BUDGET_MIB};
use ff_core::{FfError, ImageInfo, Result, Warning};
use image::{AnimationDecoder, DynamicImage, ImageDecoder, ImageFormat as F, ImageReader};
use std::io::Cursor;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Source {
    Raster(F),
    Heif,
    Avif,
    Svg,
    Psd,
}

impl Source {
    pub fn label(self) -> &'static str {
        match self {
            Self::Heif => "heic",
            Self::Avif => "avif",
            Self::Svg => "svg",
            Self::Psd => "psd",
            Self::Raster(F::Jpeg) => "jpeg",
            Self::Raster(F::Png) => "png",
            Self::Raster(F::WebP) => "webp",
            Self::Raster(F::Tiff) => "tiff",
            Self::Raster(F::Bmp) => "bmp",
            Self::Raster(F::Gif) => "gif",
            Self::Raster(F::Ico) => "ico",
            Self::Raster(_) => "image",
        }
    }
    fn extensions(self) -> &'static [&'static str] {
        match self.label() {
            "jpeg" => &["jpg", "jpeg", "jpe", "jfif"],
            "heic" => &["heic", "heif", "hif"],
            "avif" => &["avif"],
            "svg" => &["svg"],
            "psd" => &["psd", "psb"],
            "png" => &["png", "apng"],
            "webp" => &["webp"],
            "tiff" => &["tif", "tiff"],
            "bmp" => &["bmp", "dib"],
            "gif" => &["gif"],
            "ico" => &["ico"],
            _ => &[],
        }
    }
}

/// Identifies by content, never by extension.
pub fn sniff(b: &[u8]) -> Option<Source> {
    if b.len() > 12 && &b[4..8] == b"ftyp" {
        let end = (u32::from_be_bytes([b[0], b[1], b[2], b[3]]) as usize).clamp(12, b.len().min(256));
        let brands = b[8..end].as_chunks::<4>().0;
        if brands.iter().any(|x| x == b"avif" || x == b"avis") {
            return Some(Source::Avif);
        }
        return brands
            .iter()
            .any(|x| [b"heic", b"heix", b"hevc", b"mif1", b"heim", b"msf1"].contains(&x))
            .then_some(Source::Heif);
    }
    if crate::psd::is(b) {
        return Some(Source::Psd);
    }
    if let Ok(f) = image::guess_format(b) {
        return matches!(f, F::Jpeg | F::Png | F::WebP | F::Tiff | F::Bmp | F::Gif | F::Ico)
            .then_some(Source::Raster(f));
    }
    let head = String::from_utf8_lossy(&b[..b.len().min(1024)]);
    let mut t = head.trim_start_matches('\u{feff}').trim_start();
    // A text may begin with a comment too, and speak of drawings further on.
    while let Some(rest) = t.strip_prefix("<!--") {
        t = rest.split_once("-->")?.1.trim_start();
    }
    let xml = t.starts_with("<?xml") || t.starts_with("<!DOCTYPE svg");
    (t.starts_with("<svg") || xml && t.contains("<svg")).then_some(Source::Svg)
}

pub fn check_budget(w: u32, h: u32, bytes_per_px: u64, copies: u64) -> Result<()> {
    let need = (w as u64)
        .checked_mul(h as u64)
        .and_then(|n| n.checked_mul(bytes_per_px))
        .and_then(|n| n.checked_mul(copies))
        .ok_or(FfError::MemoryBudget {
            needed_mib: u64::MAX,
            budget_mib: DEFAULT_BUDGET_MIB,
        })?
        >> 20;
    if need > DEFAULT_BUDGET_MIB {
        return Err(FfError::MemoryBudget {
            needed_mib: need,
            budget_mib: DEFAULT_BUDGET_MIB,
        });
    }
    Ok(())
}

fn bad(e: impl std::fmt::Display) -> FfError {
    FfError::damaged(e.to_string())
}

fn unify(img: DynamicImage) -> DynamicImage {
    use DynamicImage::*;
    match img {
        ImageRgba8(_) | ImageRgba16(_) => img,
        ImageLuma16(_) | ImageLumaA16(_) | ImageRgb16(_) | ImageRgb32F(_) | ImageRgba32F(_) => {
            ImageRgba16(img.into_rgba16())
        }
        _ => ImageRgba8(img.into_rgba8()),
    }
}

/// Another page of a file with several. The directory of that page becomes the first one.
pub fn decode_page(bytes: &[u8], page: u32) -> Result<Picture> {
    let all = match sniff(bytes) {
        Some(Source::Raster(F::Tiff)) => metadata::tiff_offsets(bytes),
        _ => vec![],
    };
    if page == 0 && all.len() < 2 {
        return decode(bytes, None);
    }
    let at = *all
        .get(page as usize)
        .ok_or_else(|| FfError::invalid(format!("this file has {} pages", all.len().max(1))))?;
    let mut b = bytes.to_vec();
    b[4..8].copy_from_slice(&if bytes.starts_with(b"II") {
        at.to_le_bytes()
    } else {
        at.to_be_bytes()
    });
    let mut p = decode(&b, None)?;
    p.warnings.retain(|w| w.code != "first-page-only");
    p.touched = true;
    Ok(p)
}

/// Files straight from a camera sensor look like TIFF, but the first picture inside is only a small preview.
fn camera_raw(b: &[u8]) -> bool {
    let first = metadata::tiff_offsets(b).first().copied().unwrap_or(0);
    let entry = |t| metadata::tiff_entry(b, first, t);
    // A DNG version, the mark of Canon, or a preview followed by the sensor data in a directory below it.
    entry(50706).is_some() || b.get(8..10) == Some(b"CR") || entry(254) == Some(1) && entry(330).is_some()
}

/// Decodes everything. `at_least` renders vector sources so the shorter edge reaches that many pixels.
pub fn decode(bytes: &[u8], at_least: Option<u32>) -> Result<Picture> {
    let src = sniff(bytes).ok_or_else(|| FfError::unsupported("unrecognised image data"))?;
    let mut pic = crate::empty(src.label());
    match src {
        Source::Svg => {
            pic.frames.push(Frame {
                image: crate::overlay::render_svg(bytes, at_least, &mut pic.warnings)?,
                delay_ms: 0,
            });
            pic.touched = true;
        }
        Source::Heif => crate::heic::decode(bytes, &mut pic)?,
        Source::Avif => crate::avif::decode(bytes, &mut pic)?,
        Source::Psd => crate::psd::decode(bytes, &mut pic)?,
        Source::Raster(f) => raster(bytes, f, &mut pic)?,
    }
    // Some profiles only carry the numbers that stand for HDR.
    if let Some(h) = pic.icc.as_deref().and_then(metadata::hdr_of) {
        (pic.hdr, pic.icc) = (Some(h), None);
    }
    Ok(pic)
}

/// Decoders fill the missing part of a cut-off JPEG with grey. The end marker tells a whole file from a partial one;
/// it is searched after the first scan so an embedded thumbnail does not count.
fn complete_jpeg(b: &[u8]) -> Result<()> {
    let mut i = 2;
    while i + 4 <= b.len() {
        if b[i] != 0xFF {
            i += 1;
            continue;
        }
        match b[i + 1] {
            0xDA if b[i..].windows(2).any(|w| w == [0xFF, 0xD9]) => return Ok(()),
            0xDA => break,
            0xFF => i += 1,
            0x01 | 0xD0..=0xD9 => i += 2,
            _ => i += 2 + u16::from_be_bytes([b[i + 2], b[i + 3]]) as usize,
        }
    }
    Err(FfError::damaged("part of the picture is missing"))
}

fn tiff_orientation(b: &[u8]) -> u8 {
    let first = metadata::tiff_offsets(b).first().copied().unwrap_or(0);
    metadata::tiff_entry(b, first, 274)
        .filter(|o| (1..=8).contains(o))
        .map_or(1, |o| o as u8)
}

/// Some icon writers omit the alpha channel on opaque PNGs. Only use the selected
/// size if it identifies one entry, and keep the PNG reader inside that entry.
fn opaque_icon(bytes: &[u8], size: (u32, u32)) -> Result<DynamicImage> {
    let invalid = || FfError::damaged("invalid icon entry");
    let header = bytes.get(..6).ok_or_else(invalid)?;
    let count = u16::from_le_bytes([header[4], header[5]]) as usize;
    let end = 6 + 16 * count;
    let directory = bytes.get(6..end).ok_or_else(invalid)?;
    let pixels = |n: u8| if n == 0 { 256 } else { u32::from(n) };
    let dimensions = |e: &[u8]| (pixels(e[0]), pixels(e[1]));
    let rank = |e: &[u8]| {
        let (w, h) = dimensions(e);
        (u16::from_le_bytes([e[6], e[7]]), w * h)
    };
    // Match the ICO decoder's choice, including ties. A bad size in the selected
    // entry must not redirect us to another picture with the PNG's dimensions.
    let entries = directory.as_chunks::<16>().0;
    let (mut entry, rest) = entries.split_last().ok_or_else(invalid)?;
    for candidate in rest {
        if rank(candidate) > rank(entry) {
            entry = candidate;
        }
    }
    let mut matching = entries.iter().filter(|e| dimensions(*e) == size);
    if dimensions(entry) != size || matching.nth(1).is_some() {
        return Err(invalid());
    }
    let length = u32::from_le_bytes([entry[8], entry[9], entry[10], entry[11]]) as usize;
    let offset = u32::from_le_bytes([entry[12], entry[13], entry[14], entry[15]]) as usize;
    if offset < end {
        return Err(invalid());
    }
    let png = bytes.get(offset..).and_then(|b| b.get(..length)).ok_or_else(invalid)?;
    let decoder = image::codecs::png::PngDecoder::new(Cursor::new(png)).map_err(bad)?;
    if decoder.dimensions() != size
        || decoder.color_type() != image::ColorType::Rgb8
        || decoder.is_apng().map_err(bad)?
    {
        return Err(invalid());
    }
    DynamicImage::from_decoder(decoder).map_err(bad)
}

fn raster(bytes: &[u8], f: F, pic: &mut Picture) -> Result<()> {
    if f == F::Jpeg {
        complete_jpeg(bytes)?;
        let head = &bytes[..bytes.len().min(256 << 10)];
        if [&b"hdrgm:Version"[..], b"HDRGainMap"]
            .iter()
            .any(|n| head.windows(n.len()).any(|w| w == *n))
        {
            pic.warn("gain-map-dropped", "");
        }
    }
    if f == F::Tiff && camera_raw(bytes) {
        return Err(FfError::unsupported("camera raw"));
    }
    let (w, h) = ImageReader::with_format(Cursor::new(bytes), f)
        .into_dimensions()
        .map_err(bad)?;
    check_budget(w, h, 4, 3)?;
    pic.exif = metadata::raw_exif(bytes);
    pic.orientation = pic.exif.as_deref().and_then(metadata::orientation).unwrap_or(1);
    if f == F::Tiff {
        pic.orientation = tiff_orientation(bytes);
    }
    pic.ppi = metadata::ppi(bytes, pic.exif.as_deref());
    if f == F::Jpeg && crate::jpeg::components(bytes) == Some(4) {
        let (img, icc) = crate::jpeg::decode_cmyk(bytes)?;
        pic.warnings.push(Warning::new(
            "cmyk-converted",
            if icc {
                "converted using the embedded profile"
            } else {
                "no profile found; colours are approximate"
            },
        ));
        pic.frames.push(Frame {
            image: img,
            delay_ms: 0,
        });
        pic.touched = true;
        return Ok(());
    }
    let frames = match f {
        F::Gif => Some(
            image::codecs::gif::GifDecoder::new(Cursor::new(bytes))
                .map_err(bad)?
                .into_frames(),
        ),
        F::WebP => {
            let mut d = image::codecs::webp::WebPDecoder::new(Cursor::new(bytes)).map_err(bad)?;
            if d.has_animation() {
                pic.icc = d.icc_profile().ok().flatten();
                Some(d.into_frames())
            } else {
                None
            }
        }
        F::Png => {
            let mut d = image::codecs::png::PngDecoder::new(Cursor::new(bytes)).map_err(bad)?;
            if d.is_apng().map_err(bad)? {
                pic.icc = d.icc_profile().ok().flatten();
                Some(d.apng().map_err(bad)?.into_frames())
            } else {
                None
            }
        }
        _ => None,
    };
    if let Some(frames) = frames {
        for (i, fr) in frames.enumerate() {
            check_budget(w, h, 4, i as u64 + 2)?;
            let fr = fr.map_err(bad)?;
            let (n, d) = fr.delay().numer_denom_ms();
            pic.frames.push(Frame {
                image: DynamicImage::ImageRgba8(fr.into_buffer()),
                delay_ms: n / d.max(1),
            });
        }
        if pic.frames.is_empty() {
            return Err(FfError::damaged("no frames"));
        }
        pic.plays = metadata::plays(bytes, f);
        return Ok(());
    }
    let mut d = ImageReader::with_format(Cursor::new(bytes), f)
        .into_decoder()
        .map_err(bad)?;
    pic.icc = d.icc_profile().ok().flatten();
    if let Some(&[primaries, transfer, 0, _]) = metadata::png_chunk(bytes, b"cICP") {
        // This chunk comes before a profile in the same file.
        let (p, t) = (primaries as u16, transfer as u16);
        pic.hdr = crate::hdr::of(p, t);
        if pic.hdr.is_some() {
            pic.icc = None;
        } else {
            pic.icc = metadata::named_profile(p, t).or(pic.icc.take());
        }
    }
    let img = if f == F::Ico && d.color_type() == image::ColorType::Rgb8 {
        opaque_icon(bytes, (w, h))?
    } else {
        DynamicImage::from_decoder(d).map_err(bad)?
    };
    pic.frames.push(Frame {
        image: unify(img),
        delay_ms: 0,
    });
    if f == F::Tiff && metadata::tiff_pages(bytes) > 1 {
        pic.warnings.push(Warning::new(
            "first-page-only",
            format!("{} pages in the file", metadata::tiff_pages(bytes)),
        ));
    }
    Ok(())
}

/// Header and metadata facts. Pixels are only decoded when a format offers no cheaper way.
pub fn inspect(bytes: &[u8], name: &str) -> Result<ImageInfo> {
    let src = sniff(bytes).ok_or_else(|| FfError::unsupported("unrecognised image data"))?;
    let ext = name.rsplit('.').next().unwrap_or("").to_ascii_lowercase();
    let exif = metadata::raw_exif(bytes);
    let mut i = ImageInfo {
        format: src.label().into(),
        width: 0,
        height: 0,
        orientation: exif.as_deref().and_then(metadata::orientation).unwrap_or(1),
        ppi: metadata::ppi(bytes, exif.as_deref()),
        channels: 4,
        bit_depth: 8,
        alpha: true,
        frames: 1,
        profile: None,
        metadata: metadata::list(bytes, exif.as_deref()),
        has_gps: exif.as_deref().is_some_and(metadata::has_gps),
        page_sizes: vec![],
        taken: None,
        extension_mismatch: name.contains('.') && !src.extensions().contains(&ext.as_str()),
    };
    let icc;
    if let Source::Raster(f) = src {
        if f == F::Jpeg {
            complete_jpeg(bytes)?;
        }
        let mut d = ImageReader::with_format(Cursor::new(bytes), f)
            .into_decoder()
            .map_err(bad)?;
        (i.width, i.height) = d.dimensions();
        let c = d.color_type();
        i.channels = c.channel_count();
        i.bit_depth = (c.bits_per_pixel() / c.channel_count() as u16) as u8;
        i.alpha = c.has_alpha();
        icc = d.icc_profile().ok().flatten();
        drop(d);
        if crate::jpeg::components(bytes) == Some(4) {
            i.channels = 4;
            i.alpha = false;
            i.profile = Some("CMYK".into());
        }
        i.frames = match f {
            F::Tiff => {
                if camera_raw(bytes) {
                    return Err(FfError::unsupported("camera raw"));
                }
                let pages = metadata::tiff_offsets(bytes);
                if pages.len() > 1 {
                    let side = |d, t| metadata::tiff_entry(bytes, d, t).unwrap_or(0);
                    i.page_sizes = pages
                        .iter()
                        .take(10_000)
                        .map(|d| [side(*d, 256), side(*d, 257)])
                        .collect();
                }
                i.orientation = tiff_orientation(bytes);
                pages.len().max(1) as u32
            }
            F::Gif | F::Png | F::WebP => metadata::frame_count(bytes, f),
            _ => 1,
        };
    } else {
        let p = decode(bytes, None)?;
        (i.width, i.height) = p.size();
        i.alpha = p.has_alpha();
        i.bit_depth = if matches!(p.image(), DynamicImage::ImageRgba16(_)) {
            16
        } else {
            8
        };
        i.has_gps = p.exif.as_deref().is_some_and(metadata::has_gps);
        if p.exif.is_some() {
            i.metadata.push("EXIF".into());
        }
        i.ppi = p.ppi;
        i.frames = p.frames.len() as u32;
        icc = p.icc;
    }
    i.taken = metadata::taken_from(bytes);
    if i.orientation >= 5 {
        std::mem::swap(&mut i.width, &mut i.height);
    }
    if let Some(icc) = icc {
        i.profile = Some(metadata::profile_name(&icc));
    }
    Ok(i)
}
