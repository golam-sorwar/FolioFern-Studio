//! Encoders. Every function returns complete file bytes without metadata.
use crate::{geometry::colour, Frame, Picture};
use ff_core::{FfError, ImageFormat, Result};
use image::{DynamicImage, ExtendedColorType, ImageEncoder, RgbImage};
use std::io::Cursor;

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
    let rgba = img.to_rgba8();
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
            let px = img.to_rgba8();
            let buf: Vec<rgb::RGBA8> = px.pixels().map(|p| rgb::RGBA8::new(p[0], p[1], p[2], p[3])).collect();
            let e = ravif::Encoder::new()
                .with_quality(s.quality as f32)
                .with_alpha_quality(s.quality as f32)
                .with_speed(6);
            Ok(e.encode_rgba(ravif::Img::new(&buf, w as usize, h as usize))
                .map_err(fail)?
                .avif_file)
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
                    e.encode_frame(image::Frame::from_parts(fr.image.to_rgba8(), 0, 0, d))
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
            compact(img)
                .write_to(&mut out, image::ImageFormat::Tiff)
                .map_err(fail)?;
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

/// Drops an unused alpha channel.
fn compact(img: &DynamicImage) -> DynamicImage {
    match img {
        DynamicImage::ImageRgba8(i) if i.pixels().all(|p| p[3] == 255) => DynamicImage::ImageRgb8(img.to_rgb8()),
        DynamicImage::ImageRgba16(i) if i.pixels().all(|p| p[3] == u16::MAX) => {
            DynamicImage::ImageRgb16(img.to_rgb16())
        }
        _ => img.clone(),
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
        }
        if s.full_chroma || s.quality >= 95 {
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
        w.set_frame_delay(f.delay_ms.min(65535) as u16, 1000).map_err(fail)?;
        w.write_image_data(&f.image.to_rgba8()).map_err(fail)?;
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
    let r = match &DynamicImage::ImageRgba8(img.to_rgba8()) {
        i if i.to_rgba8().pixels().all(|p| p[3] == 255) => {
            let b = i.to_rgb8();
            webp::Encoder::from_rgb(&b, b.width(), b.height()).encode_advanced(&c)
        }
        i => {
            let b = i.to_rgba8();
            webp::Encoder::from_rgba(&b, b.width(), b.height()).encode_advanced(&c)
        }
    };
    Ok(r.map_err(|e| fail(format!("{e:?}")))?.to_vec())
}
/// The library guesses how long the final frame stays from the gap before it. The file is corrected so that the
/// whole animation lasts `end` milliseconds.
fn last_frame_until(b: &mut [u8], end: u32) {
    let (mut at, mut before, mut last) = (12, 0u32, None);
    while let Some(h) = b.get(at..at + 8) {
        let n = u32::from_le_bytes([h[4], h[5], h[6], h[7]]) as usize;
        if &h[..4] == b"ANMF" {
            let d = at + 8 + 12;
            let Some(v) = b.get(d..d + 3) else { return };
            let v = u32::from_le_bytes([v[0], v[1], v[2], 0]);
            if let Some((_, w)) = last.replace((d, v)) {
                before += w;
            }
        }
        at = at.saturating_add(8 + n + n % 2);
    }
    if let Some((d, _)) = last {
        let v = end.saturating_sub(before).min(0xFF_FFFF).to_le_bytes();
        b[d..d + 3].copy_from_slice(&v[..3]);
    }
}
fn webp_animation(frames: &[Frame], plays: u32, s: &Settings) -> Result<Vec<u8>> {
    let c = webp_config(s)?;
    let bufs: Vec<_> = frames.iter().map(|f| f.image.to_rgba8()).collect();
    let mut e = webp::AnimEncoder::new(bufs[0].width(), bufs[0].height(), &c);
    e.set_loop_count(plays.min(65_535) as i32);
    let mut t = 0;
    for (b, f) in bufs.iter().zip(frames) {
        e.add_frame(webp::AnimFrame::from_rgba(b, b.width(), b.height(), t));
        t += f.delay_ms.max(10) as i32;
    }
    let mut b = e.try_encode().map_err(|e| fail(format!("{e:?}")))?.to_vec();
    last_frame_until(&mut b, t as u32);
    Ok(b)
}
