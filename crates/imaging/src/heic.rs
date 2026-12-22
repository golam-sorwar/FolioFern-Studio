//! HEIC pictures, read by whatever this computer has for them: libheif on Linux, ImageIO on macOS and the
//! Windows Imaging Component. No decoder is included, and nobody is sent to buy one.
#[cfg(any(feature = "heif", target_os = "macos", windows))]
use crate::metadata;
use crate::Picture;
#[cfg(feature = "heif")]
use crate::{decode::check_budget, Frame};
use ff_core::{FfError, Result};
#[cfg(feature = "heif")]
use image::DynamicImage;
use std::sync::OnceLock;

/// A made-up picture of 64 × 64 pixels, to find out whether this computer can really decode one.
const PROBE: &[u8] = include_bytes!("../tests/made/probe.heic");

/// Whether HEIC pictures can be opened here. A system can have the container without the codec, so this decodes one.
pub fn ready() -> bool {
    static READY: OnceLock<bool> = OnceLock::new();
    *READY.get_or_init(|| {
        let mut p = crate::empty("heic");
        read(PROBE, &mut p).is_ok_and(|_| p.size() == (64, 64))
    })
}

pub fn decode(bytes: &[u8], pic: &mut Picture) -> Result<()> {
    read(bytes, pic).map_err(|e| match e {
        FfError::MemoryBudget { .. } => e,
        // The file is only to blame when a known good one can be read.
        _ if !ready() => FfError::PackMissing { pack: "heif".into() },
        e => e,
    })
}

#[cfg(feature = "heif")]
fn read(bytes: &[u8], pic: &mut Picture) -> Result<()> {
    use libheif_rs::{ColorSpace, HeifContext, LibHeif, RgbChroma};
    let bad = |e: libheif_rs::HeifError| FfError::damaged(e.to_string());
    let ctx = HeifContext::read_from_bytes(bytes).map_err(bad)?;
    let h = ctx.primary_image_handle().map_err(bad)?;
    let (w, hh) = (h.width(), h.height());
    let deep = h.luma_bits_per_pixel() > 8;
    let each = if deep { 8 } else { 4 };
    check_budget(w, hh, each, 3)?;
    let chroma = if deep { RgbChroma::HdrRgbaLe } else { RgbChroma::Rgba };
    let img = LibHeif::new().decode(&h, ColorSpace::Rgb(chroma), None).map_err(bad)?;
    let planes = img.planes();
    let p = planes.interleaved.ok_or_else(|| FfError::damaged("no colour plane"))?;
    let (w, hh) = (p.width, p.height);
    check_budget(w, hh, each, 3)?;
    let row = w as usize * each as usize;
    if row == 0 || p.stride < row || p.data.len() / p.stride < hh as usize {
        return Err(FfError::damaged("incomplete HEIF pixel plane"));
    }
    let mut out = Vec::with_capacity(row * hh as usize);
    for y in 0..hh as usize {
        out.extend_from_slice(&p.data[y * p.stride..y * p.stride + row]);
    }
    let image = if deep {
        let bits = p.bits_per_pixel.clamp(9, 16) as u32;
        let max = (1u32 << bits) - 1;
        let v = out
            .as_chunks::<2>()
            .0
            .iter()
            .map(|c| (u16::from_le_bytes([c[0], c[1]]) as u32 * 65535 / max).min(65535) as u16)
            .collect();
        DynamicImage::ImageRgba16(image::ImageBuffer::from_raw(w, hh, v).ok_or_else(|| FfError::damaged("short data"))?)
    } else {
        DynamicImage::ImageRgba8(image::RgbaImage::from_raw(w, hh, out).ok_or_else(|| FfError::damaged("short data"))?)
    };
    pic.icc = h.color_profile_raw().map(|p| p.data);
    if let Some(n) = h.color_profile_nclx() {
        use libheif_rs::TransferCharacteristics as T;
        if matches!(
            n.transfer_characteristics(),
            T::ITU_R_BT_2100_0_PQ | T::ITU_R_BT_2100_0_HLG
        ) {
            pic.warn("hdr-not-tone-mapped", "HDR brightness is not tone mapped");
        }
    }
    if pic.icc.is_none() {
        use crate::bmff::{Container, Property};
        pic.icc = Container::read(bytes).ok().and_then(|c| {
            c.properties(c.primary).find_map(|p| match p {
                Property::Colour {
                    primaries, transfer, ..
                } => metadata::named_profile(*primaries, *transfer),
                _ => None,
            })
        });
    }
    // The container's rotation is already applied by the decoder.
    pic.exif = h
        .all_metadata()
        .into_iter()
        .find(|m| &m.item_type.to_string() == "Exif")
        .and_then(|m| {
            // Starts with the distance to the TIFF header.
            let skip = u32::from_be_bytes(m.raw_data.get(..4)?.try_into().ok()?) as usize;
            let d = m.raw_data.get(4..)?.get(skip..)?;
            Some(d.strip_prefix(b"Exif\0\0").unwrap_or(d).to_vec())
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

/// Facts the system decoders don't hand over in a usable form come from the container itself.
#[cfg(all(not(feature = "heif"), any(target_os = "macos", windows)))]
fn describe(c: &crate::bmff::Container, pic: &mut Picture) {
    use crate::bmff::Property;
    pic.exif = c.exif();
    pic.ppi = pic.exif.as_deref().and_then(metadata::exif_ppi);
    for p in c.properties(c.primary) {
        match p {
            Property::Profile(p) if pic.icc.is_none() => pic.icc = Some(p.clone()),
            Property::Colour { transfer: 16 | 18, .. } => {
                pic.warn("hdr-not-tone-mapped", "HDR brightness is not tone mapped");
            }
            Property::Colour {
                primaries, transfer, ..
            } if pic.icc.is_none() => pic.icc = metadata::named_profile(*primaries, *transfer),
            _ => {}
        }
    }
    if c.pictures() > 1 {
        pic.warn("primary-image-only", format!("{} pictures in the file", c.pictures()));
    }
}

#[cfg(all(not(feature = "heif"), any(target_os = "macos", windows)))]
fn read(bytes: &[u8], pic: &mut Picture) -> Result<()> {
    let c = crate::bmff::Container::read(bytes)?;
    let (w, h) = c
        .size(c.primary)
        .ok_or_else(|| FfError::damaged("the picture has no size"))?;
    crate::decode::check_budget(w, h, 8, 3)?;
    let deep = c.depth(c.primary) > 8;
    let s = crate::system::read(bytes, deep)?;
    pic.icc = s.icc;
    describe(&c, pic);
    let mut image = s.image;
    if s.turn != 1 {
        image = crate::geometry::upright(&image, s.turn);
    } else if (image.width(), image.height()) == (w, h) && c.shown(c.primary) != Some((w, h)) {
        // A decoder that hands over the picture as stored leaves the turning to us.
        image = c.arrange(c.primary, image);
    }
    pic.frames.push(crate::Frame { image, delay_ms: 0 });
    Ok(())
}

#[cfg(all(not(feature = "heif"), not(any(target_os = "macos", windows))))]
fn read(_: &[u8], _: &mut Picture) -> Result<()> {
    Err(FfError::PackMissing { pack: "heif".into() })
}
