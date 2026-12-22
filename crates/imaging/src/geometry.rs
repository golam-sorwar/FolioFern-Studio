use crate::{decode::check_budget, Picture};
use fast_image_resize as fir;
use ff_core::{Anchor, FfError, Filter, Operation, ResizeMode, Result};
use image::{DynamicImage, GenericImage, ImageBuffer, Rgba, RgbaImage};

/// `#rgb`, `#rrggbb` or `#rrggbbaa`.
pub fn colour(s: &str) -> Result<[u8; 4]> {
    let h = s.strip_prefix('#').filter(|h| h.bytes().all(|b| b.is_ascii_hexdigit()));
    let e = || FfError::invalid(format!("“{s}” is not a colour"));
    let h = h.ok_or_else(e)?;
    let v = |i: usize| u8::from_str_radix(&h[i..i + 2], 16).unwrap_or(0);
    Ok(match h.len() {
        3 => {
            let d = |i: usize| u8::from_str_radix(&h[i..=i], 16).unwrap_or(0) * 17;
            [d(0), d(1), d(2), 255]
        }
        6 => [v(0), v(2), v(4), 255],
        8 => [v(0), v(2), v(4), v(6)],
        _ => return Err(e()),
    })
}

pub fn orient(pic: &mut Picture) -> Result<()> {
    let o = std::mem::replace(&mut pic.orientation, 1);
    if o == 1 {
        return Ok(());
    }
    pic.map(|i| Ok(upright(i, o)))
}
/// Undoes a camera orientation from 1 to 8.
pub fn upright(i: &DynamicImage, orientation: u8) -> DynamicImage {
    match orientation {
        2 => i.fliph(),
        3 => i.rotate180(),
        4 => i.flipv(),
        5 => i.rotate90().fliph(),
        6 => i.rotate90(),
        7 => i.rotate270().fliph(),
        8 => i.rotate270(),
        _ => i.clone(),
    }
}

pub fn crop(pic: &mut Picture, x: u32, y: u32, w: u32, h: u32) -> Result<()> {
    let (iw, ih) = pic.size();
    if w == 0 || h == 0 || x.checked_add(w).is_none_or(|r| r > iw) || y.checked_add(h).is_none_or(|b| b > ih) {
        return Err(FfError::invalid(format!("the crop must stay inside {iw} × {ih}")));
    }
    if (x, y, w, h) == (0, 0, iw, ih) {
        return Ok(());
    }
    pic.map(|i| Ok(i.crop_imm(x, y, w, h)))
}

/// Exact geometry for a resize: source region, scaled size, and final canvas.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Plan {
    pub src: (u32, u32, u32, u32),
    pub scaled: (u32, u32),
    pub canvas: (u32, u32),
    pub offset: (u32, u32),
}

fn anchor(a: Anchor) -> (f64, f64) {
    use Anchor::*;
    match a {
        TopLeft => (0.0, 0.0),
        Top => (0.5, 0.0),
        TopRight => (1.0, 0.0),
        Left => (0.0, 0.5),
        Centre => (0.5, 0.5),
        Right => (1.0, 0.5),
        BottomLeft => (0.0, 1.0),
        Bottom => (0.5, 1.0),
        BottomRight => (1.0, 1.0),
    }
}

pub fn plan(iw: u32, ih: u32, op: &Operation) -> Result<Plan> {
    let Operation::Resize {
        width,
        height,
        percent,
        longest,
        shortest,
        mode,
        anchor: a,
        focus,
        never_upscale,
        auto_swap,
        ..
    } = op
    else {
        return Err(FfError::invalid("not a resize"));
    };
    let (fw, fh) = (iw as f64, ih as f64);
    let whole = |s: f64| ((fw * s).round().max(1.0) as u32, (fh * s).round().max(1.0) as u32);
    let simple = |s: f64| {
        let d = whole(s);
        Plan {
            src: (0, 0, iw, ih),
            scaled: d,
            canvas: d,
            offset: (0, 0),
        }
    };
    let cap = |s: f64| if *never_upscale { s.min(1.0) } else { s };
    let positive = |v: u32| {
        if v == 0 || v > 65_500 {
            Err(FfError::invalid("sizes must be 1 to 65500 pixels"))
        } else {
            Ok(v)
        }
    };
    if let Some(p) = percent {
        if !(p.is_finite() && *p > 0.0 && *p <= 2000.0) {
            return Err(FfError::invalid("percentage must be above 0 and at most 2000"));
        }
        return Ok(simple(cap(*p as f64 / 100.0)));
    }
    if let Some(l) = longest {
        return Ok(simple(cap(positive(*l)? as f64 / fw.max(fh))));
    }
    if let Some(s) = shortest {
        return Ok(simple(cap(positive(*s)? as f64 / fw.min(fh))));
    }
    let (mut w, mut h) = (width.map(positive).transpose()?, height.map(positive).transpose()?);
    if let (true, Some(a), Some(b)) = (*auto_swap, w, h) {
        if (a > b) != (iw > ih) && a != b && iw != ih {
            (w, h) = (Some(b), Some(a));
        }
    }
    let (w, h) = match (w, h) {
        (Some(w), Some(h)) => (w, h),
        (Some(w), None) => return Ok(simple(cap(w as f64 / fw))),
        (None, Some(h)) => return Ok(simple(cap(h as f64 / fh))),
        _ => return Err(FfError::invalid("enter a width, a height or a percentage")),
    };
    let (sx, sy) = (w as f64 / fw, h as f64 / fh);
    let (ax, ay) = anchor(*a);
    let inside = |s: f64| {
        let d = whole(s);
        (d.0.min(w), d.1.min(h))
    };
    Ok(match mode {
        ResizeMode::Fit => {
            let s = cap(sx.min(sy));
            let d = if s >= 1.0 && *never_upscale {
                (iw, ih)
            } else {
                inside(s)
            };
            Plan {
                src: (0, 0, iw, ih),
                scaled: d,
                canvas: d,
                offset: (0, 0),
            }
        }
        ResizeMode::Pad => {
            let d = inside(cap(sx.min(sy)));
            Plan {
                src: (0, 0, iw, ih),
                scaled: d,
                canvas: (w, h),
                offset: (
                    ((w - d.0) as f64 * ax).round() as u32,
                    ((h - d.1) as f64 * ay).round() as u32,
                ),
            }
        }
        ResizeMode::Stretch => {
            let d = if *never_upscale { (w.min(iw), h.min(ih)) } else { (w, h) };
            Plan {
                src: (0, 0, iw, ih),
                scaled: d,
                canvas: d,
                offset: (0, 0),
            }
        }
        ResizeMode::Cover => {
            let s = sx.max(sy);
            let (cw, ch) = (
                ((w as f64 / s).round() as u32).clamp(1, iw),
                ((h as f64 / s).round() as u32).clamp(1, ih),
            );
            let place = |total: u32, part: u32, a: f64, f: Option<f32>| {
                let free = (total - part) as f64;
                match f {
                    Some(f) => (f as f64 * total as f64 - part as f64 / 2.0).clamp(0.0, free),
                    None => free * a,
                }
                .round() as u32
            };
            let x = place(iw, cw, ax, focus.map(|f| f.x));
            let y = place(ih, ch, ay, focus.map(|f| f.y));
            let d = if *never_upscale && s > 1.0 { (cw, ch) } else { (w, h) };
            Plan {
                src: (x, y, cw, ch),
                scaled: d,
                canvas: d,
                offset: (0, 0),
            }
        }
    })
}

/// Antialiased, premultiplied-alpha scaling of a region.
pub fn scale(img: &DynamicImage, src: (u32, u32, u32, u32), w: u32, h: u32, f: Filter) -> Result<DynamicImage> {
    if src == (0, 0, w, h) && (img.width(), img.height()) == (w, h) {
        return Ok(img.clone());
    }
    let deep = matches!(img, DynamicImage::ImageRgba16(_));
    check_budget(w, h, if deep { 8 } else { 4 }, 3)?;
    let alg = match f {
        Filter::Lanczos => fir::ResizeAlg::Convolution(fir::FilterType::Lanczos3),
        Filter::Bicubic => fir::ResizeAlg::Convolution(fir::FilterType::CatmullRom),
        Filter::Nearest => fir::ResizeAlg::Nearest,
    };
    let opts = fir::ResizeOptions::new().resize_alg(alg).use_alpha(true).crop(
        src.0 as f64,
        src.1 as f64,
        src.2 as f64,
        src.3 as f64,
    );
    let mut out = if deep {
        DynamicImage::ImageRgba16(ImageBuffer::new(w, h))
    } else {
        DynamicImage::ImageRgba8(RgbaImage::new(w, h))
    };
    fir::Resizer::new()
        .resize(img, &mut out, &opts)
        .map_err(|e| FfError::invalid(e.to_string()))?;
    Ok(out)
}

fn fill(w: u32, h: u32, c: [u8; 4], deep: bool) -> DynamicImage {
    if deep {
        DynamicImage::ImageRgba16(ImageBuffer::from_pixel(w, h, Rgba(c.map(|v| v as u16 * 257))))
    } else {
        DynamicImage::ImageRgba8(RgbaImage::from_pixel(w, h, Rgba(c)))
    }
}

/// Source-over blend for matching depths.
pub fn over(base: &mut DynamicImage, top: &DynamicImage, x: i64, y: i64) {
    image::imageops::overlay(base, top, x, y);
}

fn place(img: &DynamicImage, w: u32, h: u32, x: u32, y: u32, bg: [u8; 4]) -> Result<DynamicImage> {
    check_budget(w, h, 8, 2)?;
    let mut out = fill(w, h, bg, matches!(img, DynamicImage::ImageRgba16(_)));
    if bg[3] == 0 {
        match (&mut out, img) {
            (DynamicImage::ImageRgba8(o), DynamicImage::ImageRgba8(i)) => o.copy_from(i, x, y),
            (DynamicImage::ImageRgba16(o), DynamicImage::ImageRgba16(i)) => o.copy_from(i, x, y),
            _ => Ok(()),
        }
        .map_err(|_| FfError::invalid("canvas is smaller than the image"))?;
    } else {
        over(&mut out, img, x as i64, y as i64);
    }
    Ok(out)
}

pub fn resize(pic: &mut Picture, op: &Operation) -> Result<()> {
    let (iw, ih) = pic.size();
    let p = plan(iw, ih, op)?;
    let Operation::Resize {
        background,
        filter,
        mode,
        ..
    } = op
    else {
        unreachable!()
    };
    if p.src == (0, 0, iw, ih) && p.canvas == (iw, ih) && p.scaled == (iw, ih) {
        pic.warn("already-that-size", format!("{iw} × {ih}"));
        return Ok(());
    }
    if p.scaled.0 > p.src.2 || p.scaled.1 > p.src.3 {
        pic.warn(
            "upscaled",
            format!("{:.0}%", p.scaled.0 as f64 / p.src.2 as f64 * 100.0),
        );
    }
    if *mode == ResizeMode::Stretch {
        let k = (p.scaled.0 as f64 / iw as f64) / (p.scaled.1 as f64 / ih as f64);
        if (k - 1.0).abs() > 0.01 {
            pic.warn("distorted", "the proportions changed");
        }
    }
    let bg = background.as_deref().map(colour).transpose()?.unwrap_or([0; 4]);
    pic.map(|i| {
        let s = scale(i, p.src, p.scaled.0, p.scaled.1, *filter)?;
        if p.canvas == p.scaled {
            Ok(s)
        } else {
            place(&s, p.canvas.0, p.canvas.1, p.offset.0, p.offset.1, bg)
        }
    })
}

/// Enlarges or trims the canvas without scaling.
pub fn canvas(pic: &mut Picture, w: u32, h: u32, a: Anchor, bg: Option<&str>) -> Result<()> {
    if w == 0 || h == 0 {
        return Err(FfError::invalid("the canvas must be at least 1 pixel"));
    }
    let (iw, ih) = pic.size();
    let (ax, ay) = anchor(a);
    let bg = bg.map(colour).transpose()?.unwrap_or([0; 4]);
    let (cw, ch) = (iw.min(w), ih.min(h));
    let sx = ((iw - cw) as f64 * ax).round() as u32;
    let sy = ((ih - ch) as f64 * ay).round() as u32;
    let (ox, oy) = (
        ((w - cw) as f64 * ax).round() as u32,
        ((h - ch) as f64 * ay).round() as u32,
    );
    pic.map(|i| place(&i.crop_imm(sx, sy, cw, ch), w, h, ox, oy, bg))
}

pub fn rotate(pic: &mut Picture, deg: f32, bg: Option<&str>) -> Result<()> {
    if !deg.is_finite() {
        return Err(FfError::invalid("rotation must be a number"));
    }
    let d = deg.rem_euclid(360.0);
    let bg = bg.map(colour).transpose()?.unwrap_or([0; 4]);
    if d == 0.0 {
        return Ok(());
    }
    if d == 90.0 {
        return pic.map(|i| Ok(i.rotate90()));
    }
    if d == 180.0 {
        return pic.map(|i| Ok(i.rotate180()));
    }
    if d == 270.0 {
        return pic.map(|i| Ok(i.rotate270()));
    }
    pic.map(|i| free_rotate(i, d as f64, bg))
}

fn free_rotate(img: &DynamicImage, deg: f64, bg: [u8; 4]) -> Result<DynamicImage> {
    let (sn, cs) = deg.to_radians().sin_cos();
    let (w, h) = (img.width() as f64, img.height() as f64);
    let ow = (w * cs.abs() + h * sn.abs() - 1e-6).ceil() as u32;
    let oh = (w * sn.abs() + h * cs.abs() - 1e-6).ceil() as u32;
    check_budget(ow, oh, 8, 2)?;
    macro_rules! go {
        ($i:expr, $t:ty, $max:expr, $wrap:path) => {{
            let bgv = bg.map(|v| v as f64 / 255.0);
            let get = |x: i64, y: i64| -> [f64; 4] {
                if x < 0 || y < 0 || x >= $i.width() as i64 || y >= $i.height() as i64 {
                    return [0.0; 4];
                }
                let p = $i.get_pixel(x as u32, y as u32).0;
                let a = p[3] as f64 / $max;
                [
                    p[0] as f64 / $max * a,
                    p[1] as f64 / $max * a,
                    p[2] as f64 / $max * a,
                    a,
                ]
            };
            $wrap(ImageBuffer::from_fn(ow, oh, |ox, oy| {
                let (dx, dy) = (ox as f64 + 0.5 - ow as f64 / 2.0, oy as f64 + 0.5 - oh as f64 / 2.0);
                let (sx, sy) = (dx * cs + dy * sn + w / 2.0 - 0.5, -dx * sn + dy * cs + h / 2.0 - 0.5);
                let (x0, y0) = (sx.floor(), sy.floor());
                let (fx, fy) = (sx - x0, sy - y0);
                let mut c = [0.0f64; 4];
                for (px, py, k) in [
                    (0, 0, (1.0 - fx) * (1.0 - fy)),
                    (1, 0, fx * (1.0 - fy)),
                    (0, 1, (1.0 - fx) * fy),
                    (1, 1, fx * fy),
                ] {
                    let p = get(x0 as i64 + px, y0 as i64 + py);
                    for n in 0..4 {
                        c[n] += p[n] * k;
                    }
                }
                let inv = (1.0 - c[3]) * bgv[3];
                for n in 0..3 {
                    c[n] += bgv[n] * inv;
                }
                c[3] += inv;
                let d = if c[3] > 0.0 { c[3] } else { 1.0 };
                Rgba([
                    (c[0] / d * $max).round() as $t,
                    (c[1] / d * $max).round() as $t,
                    (c[2] / d * $max).round() as $t,
                    (c[3] * $max).round() as $t,
                ])
            }))
        }};
    }
    Ok(match img {
        DynamicImage::ImageRgba16(i) => go!(i, u16, 65535.0, DynamicImage::ImageRgba16),
        DynamicImage::ImageRgba8(i) => go!(i, u8, 255.0, DynamicImage::ImageRgba8),
        _ => return Err(FfError::invalid("unexpected pixel layout")),
    })
}
