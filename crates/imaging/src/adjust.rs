use crate::{geometry, Picture};
use ff_core::{Adjust, Area, FfError, ObscureMode, Point, Result};
use image::{DynamicImage, GenericImage, GenericImageView, Rgba};

/// A smooth line through the points that never overshoots them. Points must run from dark to light.
fn curve(points: &[Point]) -> Result<impl Fn(f32) -> f32> {
    let p: Vec<(f32, f32)> = points.iter().map(|p| (p.x, p.y)).collect();
    let inside = |v: f32| (0.0..=1.0).contains(&v);
    if p.len() > 32 || p.iter().any(|p| !inside(p.0) || !inside(p.1)) || p.windows(2).any(|w| w[1].0 - w[0].0 < 1e-4) {
        return Err(FfError::invalid("the points of a curve must run from dark to light"));
    }
    let rise: Vec<f32> = p.windows(2).map(|w| (w[1].1 - w[0].1) / (w[1].0 - w[0].0)).collect();
    // Slopes after Fritsch and Carlson: flat where the direction turns, and never steeper than three times a side.
    let slope: Vec<f32> = (0..p.len())
        .map(|i| match (i.checked_sub(1).and_then(|i| rise.get(i)), rise.get(i)) {
            (Some(a), Some(b)) if a * b <= 0.0 => 0.0,
            (Some(a), Some(b)) => 2.0 * a * b / (a + b),
            (Some(a), None) | (None, Some(a)) => *a,
            _ => 0.0,
        })
        .collect();
    Ok(move |v: f32| {
        let Some(last) = p.last() else { return v };
        if v <= p[0].0 {
            return p[0].1;
        }
        if v >= last.0 {
            return last.1;
        }
        let i = p.partition_point(|q| q.0 <= v) - 1;
        let (a, b) = (p[i], p[i + 1]);
        let w = b.0 - a.0;
        let t = (v - a.0) / w;
        let (t2, t3) = (t * t, t * t * t);
        ((2.0 * t3 - 3.0 * t2 + 1.0) * a.1
            + (t3 - 2.0 * t2 + t) * w * slope[i]
            + (3.0 * t2 - 2.0 * t3) * b.1
            + (t3 - t2) * w * slope[i + 1])
            .clamp(0.0, 1.0)
    })
}

fn channel(a: &Adjust, c: usize) -> Result<impl Fn(f32) -> f32> {
    let whole = curve(&a.curve)?;
    let own = curve([&a.curve_red, &a.curve_green, &a.curve_blue][c])?;
    let gain = 2f32.powf(a.exposure);
    let warm = match c {
        0 => 1.0 + a.temperature / 400.0,
        2 => 1.0 - a.temperature / 400.0,
        _ => 1.0 - a.tint / 400.0,
    };
    let (lo, hi) = (a.black / 255.0, a.white.unwrap_or(255.0) / 255.0);
    let (bright, contrast, gamma) = (a.brightness / 200.0, a.contrast, a.gamma.unwrap_or(1.0));
    let k = if contrast >= 0.0 {
        1.0 + contrast / 50.0
    } else {
        1.0 + contrast / 100.0
    };
    Ok(move |v: f32| {
        let v = ((v - lo) / (hi - lo).max(1e-3)).clamp(0.0, 1.0).powf(1.0 / gamma);
        own(whole(((v * gain * warm + bright - 0.5) * k + 0.5).clamp(0.0, 1.0)))
    })
}

pub fn adjust(pic: &mut Picture, a: &Adjust) -> Result<()> {
    let ranges = [
        (a.exposure, 3.0),
        (a.brightness, 100.0),
        (a.contrast, 100.0),
        (a.saturation, 100.0),
        (a.vibrance, 100.0),
        (a.temperature, 100.0),
        (a.tint, 100.0),
        (a.black, 255.0),
        (a.blur, 100.0),
        (a.sharpen, 100.0),
        (a.denoise, 100.0),
    ];
    if ranges.iter().any(|(v, m)| !v.is_finite() || v.abs() > *m)
        || !(0.1..=10.0).contains(&a.gamma.unwrap_or(1.0))
        || a.white.unwrap_or(255.0) <= a.black
        || a.black < 0.0
        || a.blur < 0.0
        || a.sharpen < 0.0
        || a.denoise < 0.0
    {
        return Err(FfError::invalid("an adjustment is outside its range"));
    }
    if *a == Adjust::default() {
        return Ok(());
    }
    let f = [channel(a, 0)?, channel(a, 1)?, channel(a, 2)?];
    let (sat, vib) = (1.0 + a.saturation / 100.0, a.vibrance / 100.0);
    let mix = |p: [f32; 3]| {
        let l = 0.2126 * p[0] + 0.7152 * p[1] + 0.0722 * p[2];
        if a.grayscale {
            return [l; 3];
        }
        let spread = p[0].max(p[1]).max(p[2]) - p[0].min(p[1]).min(p[2]);
        let s = sat * (1.0 + vib * (1.0 - spread));
        p.map(|v| (l + (v - l) * s).clamp(0.0, 1.0))
    };
    pic.map(|img| {
        let mut img = img.clone();
        if a.denoise > 0.0 {
            img = denoise(&img, a.denoise / 100.0);
        }
        macro_rules! run {
            ($i:expr, $t:ty, $max:expr) => {{
                let lut: Vec<Vec<f32>> = f
                    .iter()
                    .map(|f| (0..=$max as u32).map(|v| f(v as f32 / $max as f32)).collect())
                    .collect();
                for p in $i.pixels_mut() {
                    let o = mix([
                        lut[0][p[0] as usize],
                        lut[1][p[1] as usize],
                        lut[2][p[2] as usize],
                    ]);
                    for c in 0..3 {
                        p[c] = (o[c] * $max as f32).round() as $t;
                    }
                }
            }};
        }
        match &mut img {
            DynamicImage::ImageRgba8(i) => run!(i, u8, 255),
            DynamicImage::ImageRgba16(i) => run!(i, u16, 65535),
            _ => {}
        }
        let unit = img.width().max(img.height()) as f32 / 1000.0;
        if a.blur > 0.0 {
            img = img.fast_blur((a.blur / 10.0 * unit).max(0.3));
        }
        if a.sharpen > 0.0 {
            img = unsharp(&img, (0.8 * unit).clamp(0.6, 3.0), a.sharpen / 50.0);
        }
        Ok(img)
    })
}

fn zip(img: &DynamicImage, other: &DynamicImage, f: impl Fn(f32, f32) -> f32) -> DynamicImage {
    let mut out = img.clone();
    macro_rules! go {
        ($o:expr, $b:expr, $t:ty, $m:expr) => {
            for (p, q) in $o.pixels_mut().zip($b.pixels()) {
                for c in 0..3 {
                    p[c] = f(p[c] as f32 / $m, q[c] as f32 / $m)
                        .clamp(0.0, 1.0)
                        .mul_add($m, 0.5) as $t;
                }
            }
        };
    }
    match (&mut out, other) {
        (DynamicImage::ImageRgba8(o), DynamicImage::ImageRgba8(b)) => go!(o, b, u8, 255.0),
        (DynamicImage::ImageRgba16(o), DynamicImage::ImageRgba16(b)) => go!(o, b, u16, 65535.0),
        _ => {}
    }
    out
}
fn unsharp(img: &DynamicImage, sigma: f32, amount: f32) -> DynamicImage {
    zip(img, &img.fast_blur(sigma), |v, b| v + (v - b) * amount)
}
/// Edge-aware smoothing: small deviations from the local mean are treated as noise, larger ones kept.
fn denoise(img: &DynamicImage, amount: f32) -> DynamicImage {
    let t = 0.02 + 0.10 * amount;
    zip(img, &img.fast_blur(1.2 + amount), |v, b| {
        let d = v - b;
        let k = (-(d * d) / (t * t)).exp();
        v - d * k * amount.max(0.3)
    })
}

pub fn obscure(pic: &mut Picture, areas: &[Area], mode: ObscureMode, colour: Option<&str>) -> Result<()> {
    let c = colour.map(geometry::colour).transpose()?.unwrap_or([0, 0, 0, 255]);
    if areas.is_empty() {
        return Err(FfError::invalid("mark at least one area"));
    }
    if mode != ObscureMode::Opaque {
        pic.warn(
            "cosmetic-only",
            "blurred or pixelated content can sometimes be recovered",
        );
    }
    let (w, h) = pic.size();
    let mut boxes = Vec::new();
    for a in areas {
        let (x0, y0) = (
            a.x.floor().clamp(0.0, w as f32) as u32,
            a.y.floor().clamp(0.0, h as f32) as u32,
        );
        let (x1, y1) = (
            a.right().ceil().clamp(0.0, w as f32) as u32,
            a.bottom().ceil().clamp(0.0, h as f32) as u32,
        );
        if x1 <= x0 || y1 <= y0 {
            return Err(FfError::invalid("an area lies outside the image"));
        }
        boxes.push((x0, y0, x1 - x0, y1 - y0));
    }
    pic.map(|img| {
        let mut out = img.clone();
        for &(x, y, bw, bh) in &boxes {
            let part = out.crop_imm(x, y, bw, bh);
            let new = match mode {
                ObscureMode::Opaque => {
                    DynamicImage::ImageRgba8(image::RgbaImage::from_pixel(bw, bh, Rgba([c[0], c[1], c[2], 255])))
                }
                ObscureMode::Blur => part.fast_blur((bw.min(bh) as f32 / 6.0).max(4.0)),
                ObscureMode::Pixelate => {
                    let n = (bw.max(bh) / 8).max(6);
                    part.resize_exact(bw.div_ceil(n), bh.div_ceil(n), image::imageops::Triangle)
                        .resize_exact(bw, bh, image::imageops::Nearest)
                }
            };
            match &mut out {
                DynamicImage::ImageRgba8(o) => o.copy_from(&new.to_rgba8(), x, y),
                DynamicImage::ImageRgba16(o) => o.copy_from(&new.to_rgba16(), x, y),
                _ => Ok(()),
            }
            .map_err(|_| FfError::invalid("an area lies outside the image"))?;
            debug_assert_eq!(out.dimensions(), (w, h));
        }
        Ok(out)
    })
}
