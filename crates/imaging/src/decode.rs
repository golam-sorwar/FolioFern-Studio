use crate::{metadata, Frame, Picture, DEFAULT_BUDGET_MIB};
use ff_core::{FfError, ImageInfo, MetadataPolicy, Result, Warning};
use image::{AnimationDecoder, DynamicImage, ImageDecoder, ImageFormat as F, ImageReader};
use std::io::Cursor;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Source {
    Raster(F),
    Heif,
    Avif,
    Svg,
}

impl Source {
    pub fn label(self) -> &'static str {
        match self {
            Self::Heif => "heic",
            Self::Avif => "avif",
            Self::Svg => "svg",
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
        let brands: Vec<&[u8]> = b[8..end].chunks_exact(4).collect();
        if brands.iter().any(|x| *x == b"avif" || *x == b"avis") {
            return Some(Source::Avif);
        }
        return brands
            .iter()
            .any(|x| {
                [b"heic", b"heix", b"hevc", b"mif1", b"heim", b"msf1"]
                    .iter()
                    .any(|k| *x == *k)
            })
            .then_some(Source::Heif);
    }
    if let Ok(f) = image::guess_format(b) {
        return matches!(f, F::Jpeg | F::Png | F::WebP | F::Tiff | F::Bmp | F::Gif | F::Ico)
            .then_some(Source::Raster(f));
    }
    let head = String::from_utf8_lossy(&b[..b.len().min(1024)]);
    let t = head.trim_start_matches('\u{feff}').trim_start();
    (t.starts_with("<svg") || (t.starts_with("<?xml") || t.starts_with("<!--")) && head.contains("<svg"))
        .then_some(Source::Svg)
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

/// Decodes everything. `at_least` renders vector sources so the shorter edge reaches that many pixels.
pub fn decode(bytes: &[u8], at_least: Option<u32>) -> Result<Picture> {
    let src = sniff(bytes).ok_or_else(|| FfError::unsupported("unrecognised image data"))?;
    let mut pic = Picture {
        frames: vec![],
        icc: None,
        exif: None,
        ppi: None,
        source_format: src.label().into(),
        orientation: 1,
        touched: false,
        policy: MetadataPolicy::Preserve,
        warnings: vec![],
    };
    match src {
        Source::Svg => {
            pic.frames.push(Frame {
                image: crate::overlay::render_svg(bytes, at_least, &mut pic.warnings)?,
                delay_ms: 0,
            });
            pic.touched = true;
        }
        Source::Heif | Source::Avif => heif(bytes, &mut pic)?,
        Source::Raster(f) => raster(bytes, f, &mut pic)?,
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

fn raster(bytes: &[u8], f: F, pic: &mut Picture) -> Result<()> {
    if f == F::Jpeg {
        complete_jpeg(bytes)?;
    }
    let (w, h) = ImageReader::with_format(Cursor::new(bytes), f)
        .into_dimensions()
        .map_err(bad)?;
    check_budget(w, h, 4, 3)?;
    pic.exif = metadata::raw_exif(bytes);
    pic.orientation = pic.exif.as_deref().and_then(metadata::orientation).unwrap_or(1);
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
        return Ok(());
    }
    let mut d = ImageReader::with_format(Cursor::new(bytes), f)
        .into_decoder()
        .map_err(bad)?;
    pic.icc = d.icc_profile().ok().flatten();
    let img = DynamicImage::from_decoder(d).map_err(bad)?;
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

#[cfg(feature = "heif")]
fn heif(bytes: &[u8], pic: &mut Picture) -> Result<()> {
    use libheif_rs::{ColorSpace, HeifContext, LibHeif, RgbChroma};
    let ctx = HeifContext::read_from_bytes(bytes).map_err(bad)?;
    let h = ctx.primary_image_handle().map_err(bad)?;
    let (w, hh) = (h.width(), h.height());
    let deep = h.luma_bits_per_pixel() > 8;
    check_budget(w, hh, if deep { 8 } else { 4 }, 3)?;
    let chroma = if deep { RgbChroma::HdrRgbaLe } else { RgbChroma::Rgba };
    let img = LibHeif::new().decode(&h, ColorSpace::Rgb(chroma), None).map_err(bad)?;
    let planes = img.planes();
    let p = planes.interleaved.ok_or_else(|| FfError::damaged("no colour plane"))?;
    let (w, hh) = (p.width, p.height);
    let bytes_per_pixel = if deep { 8 } else { 4 };
    check_budget(w, hh, bytes_per_pixel, 3)?;
    let row = w as usize * bytes_per_pixel as usize;
    if p.stride < row || p.stride == 0 || p.data.len() / p.stride < hh as usize {
        return Err(FfError::damaged("incomplete HEIF pixel plane"));
    }
    let rows = p.data.chunks_exact(p.stride).take(hh as usize).map(|r| &r[..row]);
    let image = if deep {
        let bits = p.bits_per_pixel.clamp(9, 16) as u32;
        let max = (1u32 << bits) - 1;
        let mut v = Vec::with_capacity(row / 2 * hh as usize);
        for pixels in rows {
            v.extend(
                pixels
                    .chunks_exact(2)
                    .map(|c| (u16::from_le_bytes([c[0], c[1]]) as u32 * 65535 / max).min(65535) as u16),
            );
        }
        DynamicImage::ImageRgba16(image::ImageBuffer::from_raw(w, hh, v).ok_or_else(|| FfError::damaged("short data"))?)
    } else {
        let mut out = Vec::with_capacity(row * hh as usize);
        for pixels in rows {
            out.extend_from_slice(pixels);
        }
        DynamicImage::ImageRgba8(image::RgbaImage::from_raw(w, hh, out).ok_or_else(|| FfError::damaged("short data"))?)
    };
    pic.icc = h.color_profile_raw().map(|p| p.data);
    if let Some(n) = h.color_profile_nclx() {
        use libheif_rs::{ColorPrimaries, TransferCharacteristics as T};
        // Display P3 photographs often specify their gamut only through NCLX.
        // RGB conversion in libheif removes YUV encoding, not the wide gamut.
        if pic.icc.is_none()
            && n.color_primaries() == ColorPrimaries::SMPTE_EG_432_1
            && n.transfer_characteristics() == T::IEC_61966_2_1
        {
            pic.icc = Some(moxcms::ColorProfile::new_display_p3().encode().map_err(bad)?);
        }
        if matches!(
            n.transfer_characteristics(),
            T::ITU_R_BT_2100_0_PQ | T::ITU_R_BT_2100_0_HLG
        ) {
            pic.warn("hdr-not-tone-mapped", "HDR brightness is not tone mapped");
        }
    }
    // The container's rotation is already applied by the decoder.
    pic.exif = h
        .all_metadata()
        .into_iter()
        .find(|m| &m.item_type.to_string() == "Exif")
        .and_then(|m| {
            let offset = u32::from_be_bytes(m.raw_data.get(..4)?.try_into().ok()?) as usize;
            let data = m.raw_data.get(4..)?.get(offset..)?;
            Some(data.strip_prefix(b"Exif\0\0").unwrap_or(data).to_vec())
        });
    pic.ppi = pic.exif.as_deref().and_then(metadata::exif_ppi);
    if ctx.image_ids().len() > 1 {
        pic.warn(
            "primary-image-only",
            format!("{} images in the file", ctx.image_ids().len()),
        );
    }
    pic.frames.push(Frame { image, delay_ms: 0 });
    Ok(())
}
#[cfg(not(feature = "heif"))]
fn heif(_: &[u8], _: &mut Picture) -> Result<()> {
    Err(FfError::PackMissing { pack: "heif".into() })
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
            F::Tiff => metadata::tiff_pages(bytes),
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
        icc = p.icc;
    }
    if i.orientation >= 5 {
        std::mem::swap(&mut i.width, &mut i.height);
    }
    if let Some(icc) = icc {
        i.profile = Some(metadata::profile_name(&icc));
    }
    Ok(i)
}
