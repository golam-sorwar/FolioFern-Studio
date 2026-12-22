//! Subject separation with a small local network (U²-Net, portable variant).
use ff_core::{FfError, Result};
use ff_imaging::Picture;
use image::{imageops::FilterType, DynamicImage, GrayImage, RgbaImage};
use tract_onnx::prelude::*;

pub const MODEL: &str = "u2netp.onnx";
const SIDE: usize = 320;

/// How strongly each pixel belongs to the main subject.
fn mask(img: &DynamicImage) -> Result<GrayImage> {
    let file = ff_convert::engines::model(MODEL).ok_or(FfError::PackMissing {
        pack: "background".into(),
    })?;
    let failed = |_: TractError| FfError::damaged("the background model could not run");
    let net = tract_onnx::onnx()
        .model_for_path(file)
        .and_then(|m| m.with_input_fact(0, f32::fact([1, 3, SIDE, SIDE]).into()))
        .and_then(|m| m.into_optimized())
        .and_then(|m| m.into_runnable())
        .map_err(failed)?;
    let small = img
        .resize_exact(SIDE as u32, SIDE as u32, FilterType::Lanczos3)
        .to_rgb8();
    let top = small.iter().copied().max().unwrap_or(255).max(1) as f32;
    let (mean, spread) = ([0.485, 0.456, 0.406], [0.229, 0.224, 0.225]);
    let input = tract_ndarray::Array4::from_shape_fn((1, 3, SIDE, SIDE), |(_, c, y, x)| {
        (small.get_pixel(x as u32, y as u32)[c] as f32 / top - mean[c]) / spread[c]
    });
    let out = net.run(tvec!(Tensor::from(input).into())).map_err(failed)?;
    let v = out[0].to_plain_array_view::<f32>().map_err(failed)?;
    let (lo, hi) = v.iter().fold((f32::MAX, f32::MIN), |a, x| (a.0.min(*x), a.1.max(*x)));
    if !hi.is_finite() || hi - lo <= 0.2 {
        return Err(FfError::invalid("no clear subject was found in this picture"));
    }
    let m = GrayImage::from_raw(
        SIDE as u32,
        SIDE as u32,
        v.iter().map(|x| ((x - lo) / (hi - lo) * 255.0) as u8).collect(),
    )
    .ok_or_else(|| FfError::damaged("mask"))?;
    Ok(image::imageops::resize(
        &m,
        img.width(),
        img.height(),
        FilterType::CatmullRom,
    ))
}

pub fn remove(p: &mut Picture, background: Option<&str>) -> Result<()> {
    if p.frames.len() != 1 {
        return Err(FfError::invalid("choose a picture without animation"));
    }
    ff_imaging::apply(
        p,
        &ff_core::Operation::Orient {
            mode: ff_core::OrientMode::Auto,
        },
    )?;
    let fill = background.map(ff_imaging::geometry::colour).transpose()?;
    let f = &mut p.frames[0];
    let mut m = mask(&f.image)?;
    let mut img = f.image.to_rgba8();
    composite(&mut img, &mut m, fill);
    f.image = DynamicImage::ImageRgba8(img);
    p.touched = true;
    p.warnings.push(ff_core::Warning::new(
        "check-edges",
        "look closely at hair, glass and fine edges",
    ));
    Ok(())
}

/// Refine the uncertain band of the upscaled mask against full-resolution colours.
/// Delay writes by one radius so every sample comes from the original mask.
fn refine(img: &RgbaImage, mask: &mut GrayImage) {
    let (w, h) = img.dimensions();
    let r = (w.min(h) / SIDE as u32).clamp(3, 16);
    let stride = w as usize;
    let mut rows = vec![0u8; stride * (r + 1) as usize];
    let row = |y: u32| (y % (r + 1)) as usize * stride;
    for y in 0..h {
        for x in 0..w {
            let k = mask[(x, y)][0];
            rows[row(y) + x as usize] = if (16..=239).contains(&k) && img[(x, y)][3] != 0 {
                guided_alpha(img, mask, x, y, r, k)
            } else {
                k
            };
        }
        if y >= r {
            let start = (y - r) as usize * stride;
            let source = row(y - r);
            mask.as_mut()[start..start + stride].copy_from_slice(&rows[source..source + stride]);
        }
    }
    for y in h.saturating_sub(r)..h {
        let start = y as usize * stride;
        let source = row(y);
        mask.as_mut()[start..start + stride].copy_from_slice(&rows[source..source + stride]);
    }
}

/// Estimate alpha by projecting onto a local background-to-foreground colour line.
/// Ignore edges without confident samples on both sides, low contrast and colours
/// outside the line (e.g. a patterned shirt) rather than inventing detail.
fn guided_alpha(img: &RgbaImage, mask: &GrayImage, x: u32, y: u32, r: u32, k: u8) -> u8 {
    let rgb = |x, y| {
        let [a, b, c, _] = img[(x, y)].0;
        [a as f32, b as f32, c as f32]
    };
    let mut fg = None;
    let mut bg = None;
    for yy in [y.saturating_sub(r), y, (y + r).min(img.height() - 1)] {
        for xx in [x.saturating_sub(r), x, (x + r).min(img.width() - 1)] {
            if img[(xx, yy)][3] < 224 {
                continue;
            }
            let confidence = mask[(xx, yy)][0];
            if confidence >= 240 {
                fg = Some(rgb(xx, yy));
            }
            if confidence <= 15 {
                bg = Some(rgb(xx, yy));
            }
        }
    }
    let (Some(fg), Some(bg)) = (fg, bg) else { return k };
    let diff = |a: [f32; 3], b: [f32; 3]| [a[0] - b[0], a[1] - b[1], a[2] - b[2]];
    let dot = |a: [f32; 3], b: [f32; 3]| a[0] * b[0] + a[1] * b[1] + a[2] * b[2];
    let line = diff(fg, bg);
    let delta = diff(rgb(x, y), bg);
    let contrast = dot(line, line);
    if contrast < 48. * 48. {
        return k;
    }
    let alpha = (dot(delta, line) / contrast).clamp(0., 1.);
    let residual = diff(delta, line.map(|v| v * alpha));
    let trust = 0.72 * (1. - dot(residual, residual) / (40. * 40.)).max(0.);
    (k as f32 * (1. - trust) + 255. * alpha * trust).round() as u8
}

fn composite(img: &mut RgbaImage, mask: &mut GrayImage, fill: Option<[u8; 4]>) {
    refine(img, mask);
    for (px, k) in img.pixels_mut().zip(mask.pixels()) {
        let t = ((k[0] as f32 / 255. - 0.08) / 0.84).clamp(0., 1.);
        let a = px[3] as f32 * t * t * (3. - 2. * t);
        if let Some(c) = fill {
            // Straight-alpha source over background, including #RRGGBBAA fills.
            let b = c[3] as f32 * (1. - a / 255.);
            if a + b > 0. {
                for i in 0..3 {
                    px[i] = ((px[i] as f32 * a + c[i] as f32 * b) / (a + b)).round() as u8;
                }
            }
            px[3] = (a + b).round() as u8;
        } else {
            px[3] = a.round() as u8;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use image::{Luma, Rgba};

    #[test]
    fn resolves_a_one_pixel_strand_without_erasing_soft_edges() {
        let mut img = RgbaImage::from_fn(11, 5, |x, _| {
            let v = match x {
                0..=3 | 6 => 220,
                4 => 120,
                _ => 20,
            };
            Rgba([v, v, v, 255])
        });
        let mut mask = GrayImage::from_fn(11, 5, |x, _| {
            Luma([match x {
                0..=3 => 255,
                4..=6 => 128,
                _ => 0,
            }])
        });
        composite(&mut img, &mut mask, None);
        for y in 0..5 {
            assert!(img[(6, y)][3] > 210);
            assert!(img[(5, y)][3] < 45);
            assert!(img[(4, y)][3].abs_diff(128) <= 2);
        }
    }

    #[test]
    fn translucent_fill_and_existing_alpha_are_respected() {
        let mut img = RgbaImage::from_pixel(1, 1, Rgba([255, 0, 0, 128]));
        let mut mask = GrayImage::from_pixel(1, 1, Luma([255]));
        composite(&mut img, &mut mask, Some([0, 0, 255, 128]));
        assert_eq!(img[(0, 0)], Rgba([170, 0, 85, 192]));
        let mut transparent = RgbaImage::from_pixel(1, 1, Rgba([255, 0, 0, 0]));
        composite(&mut transparent, &mut mask, None);
        assert_eq!(transparent[(0, 0)][3], 0);
    }

    #[test]
    fn flat_colour_and_unrelated_texture_leave_the_mask_unchanged() {
        for colour in [[180, 0, 0, 255], [0, 0, 0, 255]] {
            let mut img = RgbaImage::from_pixel(9, 1, Rgba([0, 0, 0, 255]));
            img[(4, 0)] = Rgba([0, 255, 0, 255]);
            img[(6, 0)] = Rgba(colour);
            let mut mask = GrayImage::from_fn(9, 1, |x, _| {
                Luma([if x == 4 {
                    128
                } else if x < 4 {
                    0
                } else {
                    255
                }])
            });
            let old = mask.clone();
            refine(&img, &mut mask);
            assert_eq!(mask, old);
        }
    }
}
