//! Turns a rough guess of the subject into a clean cut: detail from the picture, a settled edge, and brush strokes.
use crate::{decode::check_budget, geometry, overlay, Picture};
use ff_core::{FfError, MaskEdge, MaskStroke, Result};
use image::{imageops::FilterType, DynamicImage, GrayImage};

/// Longest side at which the edge is matched with the picture; finer structure comes from the picture itself.
const GUIDE: u32 = 1024;

/// Average over a square window, by running sums.
fn blur(v: &[f32], w: usize, h: usize, r: usize) -> Vec<f32> {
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
    if pic.size() != mask.dimensions() {
        return Err(FfError::invalid("the mask belongs to another picture"));
    }
    pic.map(|i| {
        let mut img = i.to_rgba8();
        for (px, k) in img.pixels_mut().zip(mask.pixels()) {
            let a = px[3] as f32 * k[0] as f32 / 255.0;
            match fill {
                None => px[3] = a.round() as u8,
                Some(c) => {
                    let a = a / 255.0;
                    for i in 0..3 {
                        px[i] = (px[i] as f32 * a + c[i] as f32 * (1.0 - a)).round() as u8;
                    }
                    px[3] = 255;
                }
            }
        }
        Ok(DynamicImage::ImageRgba8(img))
    })
}
