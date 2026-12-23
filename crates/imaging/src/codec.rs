//! Encoders. Every function returns complete file bytes without metadata.
use crate::{geometry::colour, metadata, Frame, Picture};
use ff_core::{FfError, ImageFormat, Result};
use image::{DynamicImage, ExtendedColorType, ImageEncoder, RgbImage};
use std::{borrow::Cow, io::Cursor};

fn rgba8(img: &DynamicImage) -> Cow<'_, image::RgbaImage> {
    img.as_rgba8().map_or_else(|| Cow::Owned(img.to_rgba8()), Cow::Borrowed)
}

/// From this quality on, a JPG keeps the colour of every pixel.
pub const FULL_CHROMA: u8 = 95;

pub struct Settings {
    pub quality: u8,
    pub lossless: bool,
    pub progressive: bool,
    pub full_chroma: bool,
    pub background: [u8; 4],
}

fn fail(e: impl std::fmt::Display) -> FfError {
    FfError::damaged(format!("encoder: {e}"))
}

pub fn background(s: Option<&str>) -> Result<[u8; 4]> {
    s.map_or(Ok([255; 4]), colour)
}

/// Composites over an opaque colour for formats without transparency.
pub fn flatten(img: &DynamicImage, bg: [u8; 4]) -> RgbImage {
    let rgba = rgba8(img);
    RgbImage::from_fn(rgba.width(), rgba.height(), |x, y| {
        let p = rgba.get_pixel(x, y).0;
        let a = p[3] as u32;
        let f = |c: usize| ((p[c] as u32 * a + bg[c] as u32 * (255 - a) + 127) / 255) as u8;
        image::Rgb([f(0), f(1), f(2)])
    })
}

pub fn encode(pic: &Picture, f: ImageFormat, s: &Settings) -> Result<Vec<u8>> {
    let img = pic.image();
    let (w, h) = pic.size();
    let animated = pic.frames.len() > 1;
    match f {
        ImageFormat::Jpeg => jpeg(&flatten(img, s.background), s),
        ImageFormat::Png if animated => apng(&pic.frames, pic.plays),
        ImageFormat::Png => png(img),
        ImageFormat::Webp if animated => webp_animation(&pic.frames, pic.plays, s),
        ImageFormat::Webp => {
            if w > 16383 || h > 16383 {
                return Err(FfError::invalid("WebP images can be at most 16383 pixels on each side"));
            }
            webp(img, s)
        }
        ImageFormat::Avif => {
            let colour = match pic.hdr {
                Some(h) => Some((h.primaries, h.transfer)),
                None => pic.icc.as_deref().and_then(metadata::numbered),
            };
            crate::avif::encode(img, s.quality, colour, metadata::plan(pic).exif)
        }
        ImageFormat::Gif => {
            let mut out = Vec::new();
            {
                let mut e = image::codecs::gif::GifEncoder::new_with_speed(&mut out, 5);
                use image::codecs::gif::Repeat;
                match pic.plays {
                    _ if !animated => {}
                    0 => e.set_repeat(Repeat::Infinite).map_err(fail)?,
                    1 => {}
                    // The file holds how often to start again.
                    n => e.set_repeat(Repeat::Finite((n - 1).min(65_535) as u16)).map_err(fail)?,
                }
                let (mut shown, mut written) = (0, 0);
                for fr in &pic.frames {
                    // Time is stored in hundredths; carrying the remainder keeps the length of the whole.
                    shown += fr.delay_ms;
                    let hundredths = (shown + 5) / 10 - written;
                    written += hundredths;
                    let d = image::Delay::from_numer_denom_ms(hundredths * 10, 1);
                    e.encode_frame(image::Frame::from_parts(all_or_nothing(&fr.image), 0, 0, d))
                        .map_err(fail)?;
                }
            }
            Ok(out)
        }
        ImageFormat::Ico => {
            let mut sizes: Vec<u32> = [16, 32, 48, 64, 128, 256]
                .into_iter()
                .filter(|s| *s <= w.max(h).max(16))
                .collect();
            sizes.dedup();
            let frames = sizes
                .iter()
                .map(|&n| {
                    let k = n as f64 / w.max(h) as f64;
                    let side = |v: u32| ((v as f64 * k).round() as u32).clamp(1, n);
                    let (sw, sh) = (side(w), side(h));
                    let i = crate::geometry::scale(img, (0, 0, w, h), sw, sh, ff_core::Filter::Lanczos)?.to_rgba8();
                    let mut c = image::RgbaImage::new(n, n);
                    image::imageops::replace(&mut c, &i, ((n - sw) / 2) as i64, ((n - sh) / 2) as i64);
                    image::codecs::ico::IcoFrame::as_png(&c, n, n, ExtendedColorType::Rgba8).map_err(fail)
                })
                .collect::<Result<Vec<_>>>()?;
            let mut out = Vec::new();
            image::codecs::ico::IcoEncoder::new(&mut out)
                .encode_images(&frames)
                .map_err(fail)?;
            Ok(out)
        }
        ImageFormat::Tiff => {
            let mut out = Cursor::new(Vec::new());
            let c = compact(img);
            let mut e = image::codecs::tiff::TiffEncoder::new(&mut out);
            if let Some(icc) = &pic.icc {
                e.set_icc_profile(icc.clone()).map_err(fail)?;
            }
            e.write_image(c.as_bytes(), w, h, c.color().into()).map_err(fail)?;
            Ok(out.into_inner())
        }
        ImageFormat::Bmp => {
            let mut out = Cursor::new(Vec::new());
            DynamicImage::ImageRgb8(flatten(img, s.background))
                .write_to(&mut out, image::ImageFormat::Bmp)
                .map_err(fail)?;
            Ok(out.into_inner())
        }
    }
}

/// GIF knows no half transparent pixels. Each goes to the nearer side instead of all becoming solid.
fn all_or_nothing(img: &DynamicImage) -> image::RgbaImage {
    let mut i = img.to_rgba8();
    i.pixels_mut().for_each(|p| p[3] = if p[3] < 128 { 0 } else { 255 });
    i
}

/// Says what a format can't hold, so that it is known before the file is saved.
pub fn limits(pic: &mut Picture, f: ImageFormat) {
    let deep = matches!(pic.image(), DynamicImage::ImageRgba16(_));
    let animated = pic.frames.len() > 1;
    match f {
        ImageFormat::Tiff => {}
        ImageFormat::Png if !animated => {}
        ImageFormat::Avif if deep && !ten_is_enough(pic.image()) => {
            pic.warn("depth-ten", "16-bit colour was reduced to 10-bit");
        }
        ImageFormat::Avif => {}
        _ if deep => pic.warn("depth-reduced", "16-bit colour was reduced to 8-bit"),
        _ => {}
    }
    if f == ImageFormat::Gif {
        let mut colours = std::collections::HashSet::new();
        let (mut many, mut soft) = (false, false);
        for i in pic.frames.iter().map(|f| rgba8(&f.image)) {
            colours.clear();
            for p in i.pixels() {
                soft |= !matches!(p[3], 0 | 255);
                if p[3] >= 128 && !many {
                    colours.insert([p[0], p[1], p[2]]);
                    many = colours.len() > 255;
                }
            }
        }
        if many {
            pic.warn("palette-reduced", "GIF holds 256 colours in a picture");
        }
        if soft {
            pic.warn("edges-hardened", "GIF knows no half transparent pixels");
        }
        if animated && pic.frames.iter().any(|f| f.delay_ms % 10 != 0) {
            pic.warn("timing-rounded", "GIF counts time in hundredths of a second");
        }
    }
    if f == ImageFormat::Ico && pic.size().0.max(pic.size().1) > 256 {
        pic.warn("icon-size", "an icon holds at most 256 pixels on a side");
    }
}

/// Whether 16 bits only carry the steps of a picture with 10.
fn ten_is_enough(img: &DynamicImage) -> bool {
    let DynamicImage::ImageRgba16(i) = img else { return true };
    i.as_raw().iter().all(|v| {
        let ten = (*v as u32 * 1023 + 32_767) / 65_535;
        (ten * 65_535 / 1023).abs_diff(*v as u32) <= 1
    })
}

/// Drops an unused alpha channel.
fn compact(img: &DynamicImage) -> Cow<'_, DynamicImage> {
    match img {
        DynamicImage::ImageRgba8(i) if i.pixels().all(|p| p[3] == 255) => {
            Cow::Owned(DynamicImage::ImageRgb8(img.to_rgb8()))
        }
        DynamicImage::ImageRgba16(i) if i.pixels().all(|p| p[3] == u16::MAX) => {
            Cow::Owned(DynamicImage::ImageRgb16(img.to_rgb16()))
        }
        _ => Cow::Borrowed(img),
    }
}

fn jpeg(img: &RgbImage, s: &Settings) -> Result<Vec<u8>> {
    if img.width() > 65_500 || img.height() > 65_500 {
        return Err(FfError::invalid("JPEG images can be at most 65500 pixels on each side"));
    }
    std::panic::catch_unwind(|| -> std::io::Result<Vec<u8>> {
        let mut c = mozjpeg::Compress::new(mozjpeg::ColorSpace::JCS_RGB);
        c.set_size(img.width() as usize, img.height() as usize);
        c.set_quality(s.quality as f32);
        if s.progressive {
            c.set_progressive_mode();
        } else {
            // MozJPEG defaults to progressive even when no mode was set.
            c.set_optimize_scans(false);
        }
        if s.full_chroma || s.quality >= FULL_CHROMA {
            c.set_chroma_sampling_pixel_sizes((1, 1), (1, 1));
        } else {
            c.set_chroma_sampling_pixel_sizes((2, 2), (2, 2));
        }
        let mut c = c.start_compress(Vec::new())?;
        c.write_scanlines(img)?;
        c.finish()
    })
    .map_err(|_| fail("JPEG"))?
    .map_err(fail)
}

/// One value per pixel, for pictures that were stored that way.
pub fn jpeg_grey(img: &image::GrayImage, quality: u8) -> Result<Vec<u8>> {
    std::panic::catch_unwind(|| -> std::io::Result<Vec<u8>> {
        let mut c = mozjpeg::Compress::new(mozjpeg::ColorSpace::JCS_GRAYSCALE);
        c.set_size(img.width() as usize, img.height() as usize);
        c.set_quality(quality as f32);
        let mut c = c.start_compress(Vec::new())?;
        c.write_scanlines(img)?;
        c.finish()
    })
    .map_err(|_| fail("JPEG"))?
    .map_err(fail)
}

fn oxi(level: u8) -> oxipng::Options {
    let mut o = oxipng::Options::from_preset(level);
    o.strip = oxipng::StripChunks::None;
    // Hidden colour under full transparency belongs to the user.
    o.optimize_alpha = false;
    o
}
fn png(img: &DynamicImage) -> Result<Vec<u8>> {
    let c = compact(img);
    let mut raw = Vec::new();
    image::codecs::png::PngEncoder::new_with_quality(
        &mut raw,
        image::codecs::png::CompressionType::Fast,
        image::codecs::png::FilterType::Adaptive,
    )
    .write_image(c.as_bytes(), c.width(), c.height(), c.color().into())
    .map_err(fail)?;
    let level = if c.width() as u64 * c.height() as u64 > 4_000_000 {
        1
    } else {
        3
    };
    oxipng::optimize_from_memory(&raw, &oxi(level)).map_err(fail)
}
pub fn png_optimise(bytes: &[u8]) -> Result<Vec<u8>> {
    oxipng::optimize_from_memory(bytes, &oxi(4)).map_err(fail)
}

fn apng(frames: &[Frame], plays: u32) -> Result<Vec<u8>> {
    let mut out = Vec::new();
    let i0 = &frames[0].image;
    let mut e = png::Encoder::new(&mut out, i0.width(), i0.height());
    e.set_color(png::ColorType::Rgba);
    e.set_depth(png::BitDepth::Eight);
    e.set_animated(frames.len() as u32, plays).map_err(fail)?;
    let mut w = e.write_header().map_err(fail)?;
    for f in frames {
        // APNG uses a pair of 16-bit integers. Reduce the fraction before
        // encoding so long frame holds (e.g. 71 seconds) are not clipped.
        let (mut n, mut d) = (f.delay_ms, 1000);
        while d != 0 {
            (n, d) = (d, n % d);
        }
        let ticks = u16::try_from(f.delay_ms / n)
            .map_err(|_| FfError::invalid("this frame delay cannot be represented exactly in APNG"))?;
        w.set_frame_delay(ticks, (1000 / n) as u16).map_err(fail)?;
        w.write_image_data(&rgba8(&f.image)).map_err(fail)?;
    }
    w.finish().map_err(fail)?;
    Ok(out)
}

fn webp_config(s: &Settings) -> Result<webp::WebPConfig> {
    let mut c = webp::WebPConfig::new().map_err(|_| fail("WebP"))?;
    c.quality = if s.lossless { 80.0 } else { s.quality as f32 };
    c.lossless = s.lossless as i32;
    c.exact = s.lossless as i32;
    c.method = 4;
    c.thread_level = 1;
    Ok(c)
}
fn webp(img: &DynamicImage, s: &Settings) -> Result<Vec<u8>> {
    let c = webp_config(s)?;
    let pixels = rgba8(img);
    let r = webp::Encoder::from_rgba(&pixels, pixels.width(), pixels.height()).encode_advanced(&c);
    Ok(r.map_err(|e| fail(format!("{e:?}")))?.to_vec())
}

// Keep explicit frame durations, including still holds and the final frame.
// The libwebp animation wrapper infers the final delay and coalesces identical
// frames. Mux individual compressed rectangles instead, one frame in memory.
fn webp_animation(frames: &[Frame], plays: u32, s: &Settings) -> Result<Vec<u8>> {
    use img_parts::riff::{RiffChunk, RiffContent};
    let (w, h) = (frames[0].image.width(), frames[0].image.height());
    let mut header = vec![2, 0, 0, 0]; // animation
    header.extend_from_slice(&(w - 1).to_le_bytes()[..3]);
    header.extend_from_slice(&(h - 1).to_le_bytes()[..3]);
    let chunk = |id, data: Vec<u8>| RiffChunk::new(id, RiffContent::Data(data.into()));
    let mut whole = vec![0; 4]; // background colour, then how often it plays
    whole.extend_from_slice(&(plays.min(65_535) as u16).to_le_bytes());
    let mut chunks = vec![chunk(*b"VP8X", header), chunk(*b"ANIM", whole)];
    let mut alpha = false;
    for (i, frame) in frames.iter().enumerate() {
        if frame.delay_ms > 0x00ff_ffff {
            return Err(FfError::invalid(
                "the frame duration exceeds WebP's 24-bit millisecond range",
            ));
        }
        let image = &frame.image;
        let (x, y, width, height) = if i == 0 {
            (0, 0, w, h)
        } else {
            changes(&frames[i - 1].image, image)
        };
        if width > 16383 || height > 16383 {
            return Err(FfError::invalid("WebP frames can be at most 16383 pixels on each side"));
        }
        let crop;
        let rect = if (width, height) == (w, h) {
            image
        } else {
            crop = image.crop_imm(x, y, width, height);
            &crop
        };
        alpha |= rgba8(rect).pixels().any(|p| p[3] != 255);
        let still = img_parts::webp::WebP::from_bytes(webp(rect, s)?.into()).map_err(fail)?;
        let mut data = Vec::new();
        for n in [x / 2, y / 2, width - 1, height - 1, frame.delay_ms] {
            data.extend_from_slice(&n.to_le_bytes()[..3]);
        }
        data.push(2); // Replace this rectangle, even where it is transparent.
        for part in still.chunks() {
            if matches!(&part.id(), b"ALPH" | b"VP8 " | b"VP8L") {
                data.extend_from_slice(&part.clone().encoder().bytes());
            }
        }
        chunks.push(chunk(*b"ANMF", data));
    }
    let file = RiffChunk::new(
        *b"RIFF",
        RiffContent::List {
            kind: Some(*b"WEBP"),
            subchunks: chunks,
        },
    );
    let mut out = file.encoder().bytes().to_vec();
    if alpha {
        out[20] |= 0x10;
    }
    Ok(out)
}

// WebP frame origins are specified in units of two pixels.
fn changes(prev: &DynamicImage, next: &DynamicImage) -> (u32, u32, u32, u32) {
    let (w, h) = (next.width(), next.height());
    let (Some(a), Some(b)) = (prev.as_rgba8(), next.as_rgba8()) else {
        return (0, 0, w, h);
    };
    let (mut x0, mut y0, mut x1, mut y1) = (w, h, 0, 0);
    for ((x, y, p), q) in a.enumerate_pixels().zip(b.pixels()) {
        if p != q {
            x0 = x0.min(x & !1);
            y0 = y0.min(y & !1);
            x1 = x1.max(x + 1);
            y1 = y1.max(y + 1);
        }
    }
    if x1 == 0 {
        (0, 0, 1, 1)
    } else {
        (x0, y0, x1 - x0, y1 - y0)
    }
}
