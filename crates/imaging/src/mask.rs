//! Turns a rough guess of the subject into a clean cut: detail from the picture, a settled edge, and brush strokes.
use crate::{decode::check_budget, geometry, overlay, Picture};
use ff_core::{FfError, MaskEdge, MaskStroke, Result};
use image::{imageops::FilterType, DynamicImage, GrayImage, RgbaImage};

/// Longest side at which the edge is matched with the picture; finer structure comes from the picture itself.
const GUIDE: u32 = 1024;
/// The guess comes from a picture of this size, so its edge is off by a part of one of its pixels.
const SIDE: u32 = 320;

/// Average over a square window, by running sums.
pub(crate) fn blur(v: &[f32], w: usize, h: usize, r: usize) -> Vec<f32> {
    let pass = |v: &[f32], w: usize, h: usize| {
        // Rows are averaged and written as columns, so two passes cover both directions.
        let mut out = vec![0.0; v.len()];
        for y in 0..h {
            let row = &v[y * w..(y + 1) * w];
            let mut sum: f64 = row[..r.min(w)].iter().map(|v| *v as f64).sum();
            for x in 0..w {
                if x + r < w {
                    sum += row[x + r] as f64;
                }
                if x > r {
                    sum -= row[x - r - 1] as f64;
                }
                let n = (x + r).min(w - 1) - x.saturating_sub(r) + 1;
                out[x * h + y] = (sum / n as f64) as f32;
            }
        }
        out
    };
    pass(&pass(v, w, h), h, w)
}

fn plane(v: Vec<f32>, w: u32, h: u32) -> Result<image::ImageBuffer<image::Luma<f32>, Vec<f32>>> {
    image::ImageBuffer::from_raw(w, h, v).ok_or_else(|| FfError::damaged("mask"))
}

/// Lets the mask follow the brightness of the picture where both change together.
fn follow(img: &DynamicImage, mask: &GrayImage) -> Result<GrayImage> {
    let (w, h) = (img.width(), img.height());
    let k = (GUIDE as f32 / w.max(h) as f32).min(1.0);
    let (sw, sh) = (((w as f32 * k) as u32).max(1), ((h as f32 * k) as u32).max(1));
    let small = geometry::scale(img, (0, 0, w, h), sw, sh, ff_core::Filter::Bicubic)?.to_luma8();
    let rough = image::imageops::resize(mask, sw, sh, FilterType::CatmullRom);
    let unit = |i: &GrayImage| i.iter().map(|v| *v as f32 / 255.0).collect::<Vec<_>>();
    let (i, mut p) = (unit(&small), unit(&rough));
    let (nw, nh) = (sw as usize, sh as usize);
    // As wide as the guess may be off, which comes from a picture of some hundred pixels.
    let r = (sw.max(sh) as usize / 32).max(2);
    let mean = |v: &[f32]| blur(v, nw, nh, r);
    let times = |a: &[f32], b: &[f32]| a.iter().zip(b).map(|(a, b)| a * b).collect::<Vec<_>>();
    let (mi, mii) = (mean(&i), mean(&times(&i, &i)));
    let (mut a, mut b) = (vec![], vec![]);
    // Each round starts from a better guess, so the edge moves onto the one in the picture.
    for _ in 0..3 {
        let (mp, mip) = (mean(&p), mean(&times(&i, &p)));
        a = (0..i.len())
            .map(|n| (mip[n] - mi[n] * mp[n]) / (mii[n] - mi[n] * mi[n] + 1e-4))
            .collect();
        b = (0..i.len()).map(|n| mp[n] - a[n] * mi[n]).collect();
        (a, b) = (mean(&a), mean(&b));
        p = (0..i.len()).map(|n| (a[n] * i[n] + b[n]).clamp(0.0, 1.0)).collect();
    }
    let grow = |v: Vec<f32>| -> Result<_> {
        Ok(image::imageops::resize(
            &plane(mean(&v), sw, sh)?,
            w,
            h,
            FilterType::Triangle,
        ))
    };
    let (a, b) = (grow(a)?, grow(b)?);
    let full = img.to_luma8();
    Ok(GrayImage::from_fn(w, h, |x, y| {
        let v = a.get_pixel(x, y)[0] * full.get_pixel(x, y)[0] as f32 / 255.0 + b.get_pixel(x, y)[0];
        image::Luma([(v.clamp(0.0, 1.0) * 255.0).round() as u8])
    }))
}

/// Refine the uncertain band of the upscaled mask against full-resolution colours.
/// Delay writes by one radius so every sample comes from the original mask.
fn refine(img: &RgbaImage, mask: &mut GrayImage) {
    let (w, h) = img.dimensions();
    let r = (w.min(h) / SIDE).clamp(3, 16);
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

/// What belongs to the subject, from 0 to 255 for every pixel of `img`. `guess` may have any size.
pub fn settle(img: &DynamicImage, guess: &GrayImage, edge: &MaskEdge, strokes: &[MaskStroke]) -> Result<GrayImage> {
    if !(0.0..=100.0).contains(&edge.soft) || !(-100.0..=100.0).contains(&edge.grow) {
        return Err(FfError::invalid("the edge settings are outside their range"));
    }
    let (w, h) = (img.width(), img.height());
    check_budget(w, h, 16, 1)?;
    let mut m = if edge.fine {
        follow(img, guess)?
    } else {
        image::imageops::resize(guess, w, h, FilterType::CatmullRom)
    };
    match img {
        DynamicImage::ImageRgba8(i) => refine(i, &mut m),
        i => refine(&i.to_rgba8(), &mut m),
    }
    // A gentle curve settles nearly solid and nearly empty areas without hardening the edge.
    let (centre, half) = (
        0.5 - edge.grow / 100.0 * 0.42,
        (edge.soft / 50.0 * 0.42).clamp(0.02, 0.84),
    );
    let settled: Vec<u8> = (0..=255u32)
        .map(|v| {
            let t = ((v as f32 / 255.0 - centre + half) / (2.0 * half)).clamp(0.0, 1.0);
            (255.0 * t * t * (3.0 - 2.0 * t)).round() as u8
        })
        .collect();
    m.iter_mut().for_each(|v| *v = settled[*v as usize]);
    paint(&mut m, strokes)?;
    Ok(m)
}

/// The same for a mask that was measured at every pixel. In the middle, the settings leave it as it is.
pub fn adjust(m: &mut GrayImage, edge: &MaskEdge, strokes: &[MaskStroke]) -> Result<()> {
    if !(0.0..=100.0).contains(&edge.soft) || !(-100.0..=100.0).contains(&edge.grow) {
        return Err(FfError::invalid("the edge settings are outside their range"));
    }
    let (centre, half) = (0.5 - edge.grow / 100.0 * 0.42, (edge.soft / 100.0).max(0.02));
    m.iter_mut().for_each(|v| {
        let t = ((*v as f32 / 255.0 - centre + half) / (2.0 * half)).clamp(0.0, 1.0);
        // Nothing stays nothing and all stays all, whatever the edge does.
        if !matches!(*v, 0 | 255) {
            *v = (255.0 * t).round() as u8;
        }
    });
    paint(m, strokes)
}

/// Brush strokes have the last word, in the order they were made.
fn paint(m: &mut GrayImage, strokes: &[MaskStroke]) -> Result<()> {
    let (w, h) = m.dimensions();
    let points: usize = strokes.iter().map(|s| s.points.len()).sum();
    if points > 200_000 {
        return Err(FfError::invalid("too many brush strokes"));
    }
    // Neighbouring strokes of one kind are drawn together.
    for run in strokes.chunk_by(|a, b| a.keep == b.keep) {
        let mut body = String::new();
        for s in run {
            let fine = |v: f32| v.is_finite() && v.abs() < 10.0;
            if s.points.is_empty()
                || !(0.0..=1.0).contains(&s.width)
                || s.points.iter().any(|p| !fine(p.x) || !fine(p.y))
            {
                return Err(FfError::invalid("a brush stroke is outside the picture"));
            }
            let line = (s.width * w.min(h) as f32).max(1.0);
            let at = |p: &ff_core::Point| format!("{} {}", p.x * w as f32, p.y * h as f32);
            let mut d = format!("M{}", at(&s.points[0]));
            // A tap is a dot, which needs a line of no length.
            for p in s
                .points
                .iter()
                .skip(1)
                .chain((s.points.len() == 1).then_some(&s.points[0]))
            {
                d += &format!("L{}", at(p));
            }
            body += &format!(
                r##"<path d="{d}" fill="none" stroke="#fff" stroke-width="{line}" stroke-linecap="round" stroke-linejoin="round"/>"##
            );
        }
        let layer = overlay::drawn(&body, w, h)?;
        for (v, p) in m.iter_mut().zip(layer.pixels()) {
            let a = p[3] as u32;
            *v = ((*v as u32 * (255 - a) + if run[0].keep { 255 * a } else { 0 } + 127) / 255) as u8;
        }
    }
    Ok(())
}

/// Removes what the mask leaves out, or replaces it with a colour.
pub fn cut(pic: &mut Picture, mask: &GrayImage, fill: Option<[u8; 4]>) -> Result<()> {
    pic.map(|i| lay(i, mask, fill, None))
}

/// One frame over nothing, a colour, or a picture of the same size. The depth of the frame is kept.
pub fn lay(
    img: &DynamicImage,
    mask: &GrayImage,
    fill: Option<[u8; 4]>,
    behind: Option<&DynamicImage>,
) -> Result<DynamicImage> {
    let size = (img.width(), img.height());
    if size != mask.dimensions() || behind.is_some_and(|b| (b.width(), b.height()) != size) {
        return Err(FfError::invalid("the mask belongs to another picture"));
    }
    let behind = behind.map(DynamicImage::to_rgba16);
    let under = |x, y| match &behind {
        Some(b) => Some(b.get_pixel(x, y).0.map(|v| v as f32 / 257.0)),
        None => fill.map(|c| c.map(f32::from)),
    };
    macro_rules! go {
        ($i:expr, $t:ty, $kind:path) => {{
            let one = <$t>::MAX as f32 / 255.0;
            let mut img = $i;
            for (x, y, px) in img.enumerate_pixels_mut() {
                let a = px[3] as f32 / one * mask.get_pixel(x, y)[0] as f32 / 255.0;
                let Some(c) = under(x, y) else {
                    px[3] = (a * one).round() as $t;
                    continue;
                };
                // The picture lies over a background that may itself let something through.
                let b = c[3] * (1.0 - a / 255.0);
                if a + b > 0.0 {
                    for i in 0..3 {
                        px[i] = ((px[i] as f32 * a + c[i] * one * b) / (a + b)).round() as $t;
                    }
                }
                px[3] = ((a + b) * one).round() as $t;
            }
            $kind(img)
        }};
    }
    Ok(match img {
        DynamicImage::ImageRgba16(i) => go!(i.clone(), u16, DynamicImage::ImageRgba16),
        i => go!(i.to_rgba8(), u8, DynamicImage::ImageRgba8),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use image::{Luma, Rgba};

    fn composite(img: &mut RgbaImage, mask: &mut GrayImage, fill: Option<[u8; 4]>) {
        refine(img, mask);
        let mut p = crate::empty("png");
        p.frames.push(crate::Frame {
            image: DynamicImage::ImageRgba8(img.clone()),
            delay_ms: 0,
        });
        cut(&mut p, mask, fill).unwrap();
        *img = p.image().to_rgba8();
    }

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
