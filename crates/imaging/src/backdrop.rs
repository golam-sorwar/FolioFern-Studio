//! What lies behind a subject: finding an evenly lit wall by its colour, taking the old background out of soft
//! edges, and drawing something new there.
use crate::{decode::check_budget, geometry, mask::blur};
use ff_core::{Backdrop, FfError, Result, Screen};
use image::{DynamicImage, GrayImage, RgbaImage};

/// Colours of the surroundings change slowly, so they are worked out on a picture of this size.
const SMALL: u32 = 512;

type Three = [f32; 3];
const fn dot(a: [f32; 2], b: [f32; 2]) -> f32 {
    a[0] * b[0] + a[1] * b[1]
}
/// The colour of a pixel without its brightness.
fn hue([r, g, b]: Three) -> [f32; 2] {
    [-0.1687 * r - 0.3313 * g + 0.5 * b, 0.5 * r - 0.4187 * g - 0.0813 * b]
}
fn rgb(p: &image::Rgba<u8>) -> Three {
    [p[0], p[1], p[2]].map(|v| v as f32)
}

/// The colour of the wall, from the rim of the picture where hardly ever a subject is.
pub fn wall(img: &DynamicImage) -> Result<[u8; 3]> {
    let k = (SMALL as f32 / img.width().max(img.height()) as f32).min(1.0);
    let side = |v: u32| ((v as f32 * k) as u32).max(1);
    let i = geometry::scale(
        img,
        (0, 0, img.width(), img.height()),
        side(img.width()),
        side(img.height()),
        ff_core::Filter::Bicubic,
    )?
    .to_rgba8();
    let (w, h) = i.dimensions();
    let m = (w.min(h) / 25).max(1);
    let rim: Vec<Three> = i
        .enumerate_pixels()
        .filter(|(x, y, p)| (*x < m || *y < m || *x + m >= w || *y + m >= h) && p[3] > 200)
        .map(|(_, _, p)| rgb(p))
        .collect();
    // Eighteen directions of colour. A wall fills one, or lies between two.
    let of = |c: Three| {
        let v = hue(c);
        (dot(v, v) > 30.0 * 30.0).then(|| ((v[0].atan2(v[1]).to_degrees() + 360.0) / 20.0) as usize % 18)
    };
    let mut count = [0usize; 18];
    rim.iter().filter_map(|c| of(*c)).for_each(|n| count[n] += 1);
    let with = |n: usize| count[n] + count[(n + 1) % 18];
    let best = (0..18).max_by_key(|n| with(*n)).unwrap_or(0);
    if rim.is_empty() || with(best) * 5 < rim.len() * 2 {
        return Err(FfError::invalid(
            "no wall of one strong colour was found around the subject; pick its colour",
        ));
    }
    let mut own: Vec<Three> = rim
        .into_iter()
        .filter(|c| of(*c).is_some_and(|n| n == best || n == (best + 1) % 18))
        .collect();
    // The middle value of each channel, so shadows and folds don't count.
    let mid = own.len() / 2;
    Ok([0, 1, 2].map(|c| {
        own.select_nth_unstable_by(mid, |a, b| a[c].total_cmp(&b[c]));
        own[mid][c] as u8
    }))
}

/// What is not wall, from 0 to 255 for every pixel, by how much of the colour of the wall it holds.
pub fn key(img: &DynamicImage, wall: [u8; 3], s: &Screen) -> Result<GrayImage> {
    if !(0.0..=100.0).contains(&s.reach) || !(0.0..=100.0).contains(&s.spill) {
        return Err(FfError::invalid("the settings of the wall are outside their range"));
    }
    let u = hue(wall.map(f32::from));
    let n = dot(u, u);
    if n < 20.0 * 20.0 {
        return Err(FfError::invalid(
            "choose a wall of a strong colour, such as green or blue",
        ));
    }
    // Where a pixel counts as nothing but wall. Uneven light needs more room.
    let (solid, gone) = (0.08, 0.98 - s.reach / 100.0 * 0.7);
    let px = img.to_rgba8();
    let mut m = GrayImage::from_fn(px.width(), px.height(), |x, y| {
        let share = held(hue(rgb(px.get_pixel(x, y))), u, n);
        let out = ((share - solid) / (gone - solid)).clamp(0.0, 1.0);
        image::Luma([((1.0 - out) * 255.0).round() as u8])
    });
    // Between the two, the colours nearby of the subject and of the wall tell how much there is of each.
    let (front, back) = around(img, &m)?;
    for (x, y, k) in m.enumerate_pixels_mut() {
        if matches!(k[0], 0 | 255) {
            continue;
        }
        let (c, f, b) = (rgb(px.get_pixel(x, y)), front.at(x, y), back.at(x, y));
        let (line, here) = ([0, 1, 2].map(|n| f[n] - b[n]), [0, 1, 2].map(|n| c[n] - b[n]));
        let long: f32 = line.iter().map(|v| v * v).sum();
        if long < 48.0 * 48.0 {
            continue;
        }
        let a = (line.iter().zip(&here).map(|(l, h)| l * h).sum::<f32>() / long).clamp(0.0, 1.0);
        let off: f32 = line.iter().zip(&here).map(|(l, h)| (h - l * a).powi(2)).sum();
        // A colour that is no mixture of the two belongs to something else.
        let trust = (1.0 - off / (40.0 * 40.0)).max(0.0);
        k[0] = (k[0] as f32 * (1.0 - trust) + 255.0 * a * trust).round() as u8;
    }
    Ok(m)
}
/// Colours of the subject and of what is behind it, carried on into the edge between them.
fn around(img: &DynamicImage, mask: &GrayImage) -> Result<(Smooth, Smooth)> {
    let whole = mask.dimensions();
    let (small, m) = reduced(img, mask, SMALL)?;
    let near = (SMALL / 100) as usize;
    let sure = |f: &dyn Fn(f32) -> bool| {
        let share: Vec<f32> = m
            .iter()
            .zip(small.pixels())
            .map(|(m, p)| if f(*m) { p[3] as f32 / 255.0 } else { 0.0 })
            .collect();
        Smooth::new(spread(&small, &share, near), small.dimensions(), whole)
    };
    Ok((sure(&|m| m > 0.98), sure(&|m| m < 0.02)))
}
/// How much of the wall is in a colour: 1 is the wall itself. A colour that leans to the side is one of its own.
fn held(v: [f32; 2], u: [f32; 2], n: f32) -> f32 {
    let along = dot(v, u) / n;
    let aside = (v[0] * u[1] - v[1] * u[0]).abs() / n;
    along - aside * 0.8
}

/// Average colour of nearby pixels that count, weighed by `share`; wider around where none is near.
fn spread(i: &RgbaImage, share: &[f32], first: usize) -> Vec<Three> {
    let (w, h) = (i.width() as usize, i.height() as usize);
    let plane = |c: usize| i.pixels().zip(share).map(|(p, s)| p[c] as f32 * s).collect::<Vec<_>>();
    let mut v = [plane(0), plane(1), plane(2)];
    let mut weight = share.to_vec();
    let mut out: Vec<Option<Three>> = vec![None; w * h];
    let mut r = first.max(1);
    let mut wanted = 0.05;
    while r < 2 * w.max(h) {
        for _ in 0..3 {
            v = v.map(|v| blur(&v, w, h, r));
            weight = blur(&weight, w, h, r);
        }
        for (n, o) in out.iter_mut().enumerate() {
            if o.is_none() && weight[n] > wanted {
                *o = Some([0, 1, 2].map(|c| (v[c][n] / weight[n]).clamp(0.0, 255.0)));
            }
        }
        if out.iter().all(Option::is_some) {
            break;
        }
        (r, wanted) = (r * 2, wanted * 0.5);
    }
    out.into_iter().map(|o| o.unwrap_or([128.0; 3])).collect()
}

/// A small copy with the mask at the same size.
fn reduced(img: &DynamicImage, mask: &GrayImage, side: u32) -> Result<(RgbaImage, Vec<f32>)> {
    let (w, h) = mask.dimensions();
    let k = (side as f32 / w.max(h) as f32).min(1.0);
    let (sw, sh) = (((w as f32 * k) as u32).max(1), ((h as f32 * k) as u32).max(1));
    let i = geometry::scale(img, (0, 0, w, h), sw, sh, ff_core::Filter::Bicubic)?.to_rgba8();
    let m = image::imageops::resize(mask, sw, sh, image::imageops::FilterType::Triangle);
    let m = m.pixels().map(|v| v[0] as f32 / 255.0).collect();
    Ok((i, m))
}

/// Colours worked out on a small copy, read at the places of the whole picture.
struct Smooth {
    v: Vec<Three>,
    w: usize,
    h: usize,
    /// Small pixels for each one of the whole.
    k: (f32, f32),
}
impl Smooth {
    fn new(v: Vec<Three>, (w, h): (u32, u32), whole: (u32, u32)) -> Self {
        let k = (w as f32 / whole.0 as f32, h as f32 / whole.1 as f32);
        Self {
            v,
            w: w as usize,
            h: h as usize,
            k,
        }
    }
    fn at(&self, x: u32, y: u32) -> Three {
        let place = |v: u32, k: f32, n: usize| {
            let p = ((v as f32 + 0.5) * k - 0.5).clamp(0.0, (n - 1) as f32);
            (p as usize, (p as usize + 1).min(n - 1), p.fract())
        };
        let ((x0, x1, fx), (y0, y1, fy)) = (place(x, self.k.0, self.w), place(y, self.k.1, self.h));
        let mix = |a: f32, b: f32, t: f32| a + (b - a) * t;
        let of = |x: usize, y: usize, c: usize| self.v[y * self.w + x][c];
        [0, 1, 2].map(|c| {
            mix(
                mix(of(x0, y0, c), of(x1, y0, c), fx),
                mix(of(x0, y1, c), of(x1, y1, c), fx),
                fy,
            )
        })
    }
}

/// Soft edges show some of what was behind them. This works out the colour of the subject alone, so that hair
/// brings no bright rim along. `known` is the colour of an even wall; `spill` takes its light off the subject.
pub fn purify(img: &DynamicImage, mask: &GrayImage, known: Option<([u8; 3], f32)>) -> Result<DynamicImage> {
    let (w, h) = mask.dimensions();
    check_budget(w, h, 16, 1)?;
    let (front, back) = around(img, mask)?;
    let wall = known.map(|(c, spill)| {
        let u = hue(c.map(f32::from));
        (u, dot(u, u), spill / 100.0)
    });
    macro_rules! go {
        ($i:expr, $t:ty, $kind:path) => {{
            let one = <$t>::MAX as f32 / 255.0;
            let mut i = $i.clone();
            for (x, y, p) in i.enumerate_pixels_mut() {
                let a = mask.get_pixel(x, y)[0] as f32 / 255.0;
                if a == 0.0 || (a == 1.0 && wall.is_none()) {
                    continue;
                }
                let mut c = [p[0], p[1], p[2]].map(|v| v as f32 / one);
                if a < 1.0 {
                    let (f, b) = (front.at(x, y), back.at(x, y));
                    // The thinner the subject here, the less its own colour can be told from the noise.
                    c = [0, 1, 2].map(|n| {
                        let own = ((c[n] - (1.0 - a) * b[n]) / a).clamp(0.0, 255.0);
                        own * a + f[n] * (1.0 - a)
                    });
                }
                if let Some((u, n, spill)) = &wall {
                    let v = hue(c);
                    let much = held(v, *u, *n).max(0.0) * spill;
                    // Less of the colour of the wall at the same brightness.
                    let (cb, cr) = (u[0] * much, u[1] * much);
                    c[0] -= 1.402 * cr;
                    c[1] += 0.344_14 * cb + 0.714_14 * cr;
                    c[2] -= 1.772 * cb;
                }
                for n in 0..3 {
                    p[n] = (c[n].clamp(0.0, 255.0) * one).round() as $t;
                }
            }
            $kind(i)
        }};
    }
    Ok(match img {
        DynamicImage::ImageRgba16(i) => go!(i, u16, DynamicImage::ImageRgba16),
        i => go!(i.to_rgba8(), u8, DynamicImage::ImageRgba8),
    })
}

/// Draws what goes behind the subject, as large as the picture. `img` still has its old background.
pub fn draw(img: &DynamicImage, mask: &GrayImage, b: &Backdrop) -> Result<DynamicImage> {
    let (w, h) = mask.dimensions();
    check_budget(w, h, 16, 2)?;
    match b {
        Backdrop::Gradient { from, to, angle } => {
            if !angle.is_finite() {
                return Err(FfError::invalid("the direction of the colours must be a number"));
            }
            let (from, to) = (geometry::colour(from)?, geometry::colour(to)?);
            let (sn, cs) = angle.to_radians().sin_cos();
            let (fw, fh) = (w as f32, h as f32);
            // From the first corner the direction meets to the last one.
            let reach = (fw * cs.abs() + fh * sn.abs()).max(1.0);
            Ok(DynamicImage::ImageRgba16(image::ImageBuffer::from_fn(w, h, |x, y| {
                let (dx, dy) = (x as f32 + 0.5 - fw / 2.0, y as f32 + 0.5 - fh / 2.0);
                let t = ((dx * cs + dy * sn) / reach + 0.5).clamp(0.0, 1.0);
                image::Rgba(
                    [0, 1, 2, 3].map(|c| ((from[c] as f32 * (1.0 - t) + to[c] as f32 * t) * 257.0).round() as u16),
                )
            })))
        }
        Backdrop::Blur { amount } => {
            if !(1.0..=100.0).contains(amount) {
                return Err(FfError::invalid("the blur must be 1 to 100"));
            }
            let r = amount / 100.0 * 0.06 * w.min(h) as f32;
            // A wide blur has no detail, so a smaller copy gives the same result sooner.
            let long = w.max(h) as f32;
            let side = (long * (4.0 / r).min(1.0)).clamp(SMALL as f32, 2048.0);
            let (small, m) = reduced(img, mask, side as u32)?;
            let (sw, sh) = small.dimensions();
            // The subject itself doesn't count, or it would glow around its edge.
            let share: Vec<f32> = m
                .iter()
                .zip(small.pixels())
                .map(|(m, p)| ((1.0 - m) * p[3] as f32 / 255.0).powi(2) + 1e-6)
                .collect();
            // Three averages in a row spread about as far as one and a half.
            let near = (r * side.min(long) / long / 1.5).round() as usize;
            let v = Smooth::new(spread(&small, &share, near), (sw, sh), (w, h));
            Ok(DynamicImage::ImageRgba16(image::ImageBuffer::from_fn(w, h, |x, y| {
                let [r, g, b] = v.at(x, y).map(|v| (v * 257.0).round() as u16);
                image::Rgba([r, g, b, u16::MAX])
            })))
        }
    }
}
