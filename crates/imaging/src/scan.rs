//! Photographs of paper: finding the sheet, straightening it and evening out the light.
use crate::{decode::check_budget, Picture};
use ff_core::{FfError, Point, Result, ScanLook};
use image::{imageops, DynamicImage, GrayImage, ImageBuffer, Luma, Rgba};
use rayon::prelude::*;

/// Sheet corners as fractions of the picture: top left, top right, bottom right, bottom left.
pub type Corners = [Point; 4];

fn area(q: &Corners) -> f32 {
    (0..4)
        .map(|i| {
            let (a, b) = (q[i], q[(i + 1) % 4]);
            a.x * b.y - b.x * a.y
        })
        .sum::<f32>()
        / 2.0
}
fn convex(q: &Corners) -> bool {
    (0..4).all(|i| {
        let (a, b, c) = (q[i], q[(i + 1) % 4], q[(i + 2) % 4]);
        (b.x - a.x) * (c.y - b.y) - (b.y - a.y) * (c.x - b.x) > 1e-5
    })
}

/// Looks for one bright sheet on a darker surface. Returns nothing when unsure, so a picture is never distorted by a guess.
pub fn find(img: &DynamicImage) -> Option<Corners> {
    let k = (480.0 / img.width().max(img.height()) as f32).min(1.0);
    let small = imageops::blur(
        &img.thumbnail(
            (img.width() as f32 * k).max(1.0) as u32,
            (img.height() as f32 * k).max(1.0) as u32,
        )
        .to_luma8(),
        1.2,
    );
    let (w, h) = small.dimensions();
    if w < 40 || h < 40 {
        return None;
    }
    let cut = two_groups(&small);
    let px = small.as_raw();
    // The largest connected bright region.
    let mut seen = vec![false; px.len()];
    let mut best: Vec<usize> = vec![];
    for start in 0..px.len() {
        if seen[start] || px[start] <= cut {
            continue;
        }
        let (mut todo, mut region) = (vec![start], vec![]);
        seen[start] = true;
        while let Some(i) = todo.pop() {
            region.push(i);
            let (x, y) = (i as u32 % w, i as u32 / w);
            for (ok, j) in [
                (x > 0, i.wrapping_sub(1)),
                (x + 1 < w, i + 1),
                (y > 0, i.wrapping_sub(w as usize)),
                (y + 1 < h, i + w as usize),
            ] {
                if ok && !seen[j] && px[j] > cut {
                    seen[j] = true;
                    todo.push(j);
                }
            }
        }
        if region.len() > best.len() {
            best = region;
        }
    }
    let at = |i: usize| ((i as u32 % w) as f32 + 0.5, (i as u32 / w) as f32 + 0.5);
    let extreme = |f: fn((f32, f32)) -> f32| {
        best.iter()
            .map(|&i| at(i))
            .max_by(|a, b| f(*a).total_cmp(&f(*b)))
            .map(|(x, y)| Point {
                x: x / w as f32,
                y: y / h as f32,
            })
    };
    let q: Corners = [
        extreme(|p| -p.0 - p.1)?,
        extreme(|p| p.0 - p.1)?,
        extreme(|p| p.0 + p.1)?,
        extreme(|p| p.1 - p.0)?,
    ];
    let a = area(&q);
    let filled = best.len() as f32 / (w * h) as f32 / a.max(1e-6);
    // Text and pictures leave holes in the bright region; a scene that is merely light fills its outline badly.
    if !convex(&q) || !(0.18..0.97).contains(&a) || !(0.72..1.12).contains(&filled) {
        return None;
    }
    let c = q.iter().fold((0.0, 0.0), |s, p| (s.0 + p.x / 4.0, s.1 + p.y / 4.0));
    // Paper ends abruptly. A gradual change of light, such as a sky, has no such edge.
    let level = |x: f32, y: f32| {
        ((0.0..1.0).contains(&x) && (0.0..1.0).contains(&y))
            .then(|| small.get_pixel((x * w as f32) as u32, (y * h as f32) as u32)[0] as i32)
    };
    let (mut looked, mut sharp) = (0, 0);
    for i in 0..4 {
        let (a, b) = (q[i], q[(i + 1) % 4]);
        for t in 1..20 {
            let t = t as f32 / 20.0;
            let (x, y) = (a.x + (b.x - a.x) * t, a.y + (b.y - a.y) * t);
            let at = |k: f32| level(c.0 + (x - c.0) * k, c.1 + (y - c.1) * k);
            if let (Some(inside), Some(outside)) = (at(0.95), at(1.05)) {
                looked += 1;
                sharp += (inside - outside > 28) as i32;
            }
        }
    }
    if looked < 38 || sharp * 4 < looked * 3 {
        return None;
    }
    // Step slightly inwards so no edge of the table remains.
    Some(q.map(|p| Point {
        x: p.x + (c.0 - p.x) * 0.008,
        y: p.y + (c.1 - p.y) * 0.008,
    }))
}

/// Finds separate things on a plain background, such as photos or cards on the glass. Each is a tilted rectangle,
/// in reading order. Things that fade into the background are left for the person to mark.
pub fn things(img: &DynamicImage) -> Vec<Corners> {
    let k = (700.0 / img.width().max(img.height()) as f32).min(1.0);
    let small = img
        .thumbnail(
            (img.width() as f32 * k).max(1.0) as u32,
            (img.height() as f32 * k).max(1.0) as u32,
        )
        .to_rgb8();
    let (w, h) = (small.width() as usize, small.height() as usize);
    if w < 40 || h < 40 {
        return vec![];
    }
    // The background is what surrounds everything.
    let rim = (w.min(h) / 50).max(2);
    let edge: Vec<[u8; 3]> = (0..w * h)
        .filter(|i| {
            let (x, y) = (i % w, i / w);
            x < rim || y < rim || x + rim >= w || y + rim >= h
        })
        .map(|i| small.get_pixel((i % w) as u32, (i / w) as u32).0)
        .collect();
    let back: [u8; 3] = std::array::from_fn(|c| {
        let mut v: Vec<u8> = edge.iter().map(|p| p[c]).collect();
        *v.select_nth_unstable(edge.len() / 2).1
    });
    let far = |p: &[u8; 3]| (0..3).map(|c| p[c].abs_diff(back[c])).max().unwrap_or(0);
    if edge.iter().filter(|p| far(p) <= 24).count() * 10 < edge.len() * 7 {
        return vec![];
    }
    let hit: Vec<bool> = small.pixels().map(|p| far(&p.0) > 22).collect();
    // Small gaps are closed, so that one photo is not taken for two.
    let near = |i: usize| {
        let (x, y) = (i % w, i / w);
        (y.saturating_sub(1)..=(y + 1).min(h - 1))
            .any(|v| (x.saturating_sub(1)..=(x + 1).min(w - 1)).any(|u| hit[v * w + u]))
    };
    let on: Vec<bool> = (0..w * h).map(near).collect();
    let mut seen = vec![false; w * h];
    let mut found: Vec<(f32, Corners)> = vec![];
    for start in 0..w * h {
        if seen[start] || !on[start] {
            continue;
        }
        let (mut todo, mut part) = (vec![start], vec![]);
        seen[start] = true;
        while let Some(i) = todo.pop() {
            part.push(i);
            let (x, y) = (i % w, i / w);
            for (ok, j) in [
                (x > 0, i.wrapping_sub(1)),
                (x + 1 < w, i + 1),
                (y > 0, i.wrapping_sub(w)),
                (y + 1 < h, i + w),
            ] {
                if ok && !seen[j] && on[j] {
                    seen[j] = true;
                    todo.push(j);
                }
            }
        }
        if part.len() * 90 < w * h {
            continue;
        }
        let outer = hull(
            part.iter()
                .map(|i| ((i % w) as f32 + 0.5, (i / w) as f32 + 0.5))
                .collect(),
        );
        let Some((q, covered)) = tightest(&outer) else { continue };
        let size = |a: (f32, f32), b: (f32, f32)| (a.0 - b.0).hypot(a.1 - b.1);
        let (a, b) = (size(q[0], q[1]), size(q[1], q[2]));
        // Loose lines of text and round or ragged shapes are no photo or card.
        if a.min(b) < 12.0 || covered < 0.8 || (part.len() as f32) < a * b * 0.35 || a * b > (w * h) as f32 * 0.96 {
            continue;
        }
        let c = q.iter().fold((0.0, 0.0), |s, p| (s.0 + p.0 / 4.0, s.1 + p.1 / 4.0));
        // Back over the closed gap and the soft edge.
        let (ka, kb) = (1.0 - 3.0 / a, 1.0 - 3.0 / b);
        let (ux, uy) = ((q[1].0 - q[0].0) / a, (q[1].1 - q[0].1) / a);
        let q = q.map(|p| {
            let (dx, dy) = (p.0 - c.0, p.1 - c.1);
            let (along, across) = ((dx * ux + dy * uy) * ka, (dy * ux - dx * uy) * kb);
            Point {
                x: ((c.0 + along * ux - across * uy) / w as f32).clamp(0.0, 1.0),
                y: ((c.1 + along * uy + across * ux) / h as f32).clamp(0.0, 1.0),
            }
        });
        found.push((a * b, q));
    }
    found.sort_by(|a, b| b.0.total_cmp(&a.0));
    let middle = |q: &Corners| Point {
        x: q.iter().map(|p| p.x).sum::<f32>() / 4.0,
        y: q.iter().map(|p| p.y).sum::<f32>() / 4.0,
    };
    let mut out: Vec<Corners> = vec![];
    for (_, q) in found {
        // A detail inside a photo belongs to it.
        let m = middle(&q);
        let inside = |o: &Corners| {
            (0..4).all(|i| {
                let (a, b) = (o[i], o[(i + 1) % 4]);
                (b.x - a.x) * (m.y - a.y) - (b.y - a.y) * (m.x - a.x) >= 0.0
            })
        };
        if !out.iter().any(inside) {
            out.push(q);
        }
    }
    // Rows from the top, each from the left.
    out.sort_by(|a, b| middle(a).y.total_cmp(&middle(b).y));
    let mut rows: Vec<Vec<Corners>> = vec![];
    for q in out {
        let tall = q[3].y.max(q[2].y) - q[0].y.min(q[1].y);
        match rows.last_mut().filter(|r| middle(&q).y - middle(&r[0]).y < tall / 2.0) {
            Some(r) => r.push(q),
            None => rows.push(vec![q]),
        }
    }
    for r in &mut rows {
        r.sort_by(|a, b| middle(a).x.total_cmp(&middle(b).x));
    }
    rows.concat()
}

/// The points that a tight string around all of them would touch, clockwise on a picture.
fn hull(mut p: Vec<(f32, f32)>) -> Vec<(f32, f32)> {
    p.sort_by(|a, b| a.0.total_cmp(&b.0).then(a.1.total_cmp(&b.1)));
    p.dedup();
    let side = |points: &mut dyn Iterator<Item = (f32, f32)>| {
        let mut v: Vec<(f32, f32)> = vec![];
        for c in points {
            while let [.., a, b] = v[..] {
                if (b.0 - a.0) * (c.1 - a.1) - (b.1 - a.1) * (c.0 - a.0) > 0.0 {
                    break;
                }
                v.pop();
            }
            v.push(c);
        }
        v.pop();
        v
    };
    let mut v = side(&mut p.iter().copied());
    v.extend(side(&mut p.iter().rev().copied()));
    v
}

/// The smallest rectangle around a hull, from its top left corner, and the share of it that the hull fills.
fn tightest(p: &[(f32, f32)]) -> Option<([(f32, f32); 4], f32)> {
    if p.len() < 3 {
        return None;
    }
    let mut best: Option<(f32, [(f32, f32); 4])> = None;
    for i in 0..p.len() {
        let (a, b) = (p[i], p[(i + 1) % p.len()]);
        let l = (b.0 - a.0).hypot(b.1 - a.1);
        if l < 1e-3 {
            continue;
        }
        let (ux, uy) = ((b.0 - a.0) / l, (b.1 - a.1) / l);
        let (mut lo, mut hi) = ((f32::MAX, f32::MAX), (f32::MIN, f32::MIN));
        for q in p {
            let (s, t) = (q.0 * ux + q.1 * uy, q.1 * ux - q.0 * uy);
            lo = (lo.0.min(s), lo.1.min(t));
            hi = (hi.0.max(s), hi.1.max(t));
        }
        let size = (hi.0 - lo.0) * (hi.1 - lo.1);
        if best.is_none_or(|b| size < b.0 * 0.999) {
            let at = |s: f32, t: f32| (s * ux - t * uy, s * uy + t * ux);
            best = Some((size, [at(lo.0, lo.1), at(hi.0, lo.1), at(hi.0, hi.1), at(lo.0, hi.1)]));
        }
    }
    let (size, mut q) = best?;
    let first = (0..4).min_by(|a, b| (q[*a].0 + q[*a].1).total_cmp(&(q[*b].0 + q[*b].1)))?;
    q.rotate_left(first);
    let own = (0..p.len())
        .map(|i| {
            let (a, b) = (p[i], p[(i + 1) % p.len()]);
            a.0 * b.1 - b.0 * a.1
        })
        .sum::<f32>()
        .abs()
        / 2.0;
    (size > 0.0).then_some((q, own / size))
}

/// The brightness that best separates two groups.
fn two_groups(i: &GrayImage) -> u8 {
    let mut n = [0f64; 256];
    i.as_raw().iter().for_each(|&v| n[v as usize] += 1.0);
    let total = i.as_raw().len() as f64;
    let sum: f64 = n.iter().enumerate().map(|(v, c)| v as f64 * c).sum();
    let (mut below, mut low, mut best, mut cut) = (0.0, 0.0, 0.0, 127);
    for (v, c) in n.iter().enumerate() {
        below += c;
        low += v as f64 * c;
        if below == 0.0 || below == total {
            continue;
        }
        let gap = low / below - (sum - low) / (total - below);
        let score = below * (total - below) * gap * gap;
        if score > best {
            (best, cut) = (score, v as u8);
        }
    }
    cut
}

/// Size of the straightened sheet: the longer of each pair of opposite edges.
pub fn size(w: u32, h: u32, q: &Corners) -> (u32, u32) {
    let d = |a: Point, b: Point| ((a.x - b.x) * w as f32).hypot((a.y - b.y) * h as f32);
    let r = |v: f32| v.round().max(1.0) as u32;
    (r(d(q[0], q[1]).max(d(q[3], q[2]))), r(d(q[0], q[3]).max(d(q[1], q[2]))))
}

pub fn check(c: &[Point]) -> Result<Corners> {
    let q: Corners = c.try_into().map_err(|_| FfError::invalid("a sheet has four corners"))?;
    if q.iter()
        .any(|p| !(0.0..=1.0).contains(&p.x) || !(0.0..=1.0).contains(&p.y))
    {
        return Err(FfError::invalid("a corner lies outside the picture"));
    }
    if !convex(&q) || area(&q) < 0.001 {
        return Err(FfError::invalid("the corners must form a simple four-sided shape"));
    }
    Ok(q)
}

pub fn straighten(pic: &mut Picture, corners: Option<&[Point]>) -> Result<()> {
    let q = match corners {
        Some(c) => check(c)?,
        None => match find(pic.image()) {
            Some(q) => q,
            None => {
                pic.warn(
                    "page-not-found",
                    "no sheet of paper was recognised, so the picture was not straightened",
                );
                return Ok(());
            }
        },
    };
    let (w, h) = pic.size();
    let (tw, th) = size(w, h, &q);
    check_budget(tw, th, 8, 2)?;
    // Projective map from the unit square to the corners.
    let [a, b, c, d] = q.map(|p| ((p.x * w as f32) as f64, (p.y * h as f32) as f64));
    let (sx, sy) = (a.0 - b.0 + c.0 - d.0, a.1 - b.1 + c.1 - d.1);
    let (dx1, dy1, dx2, dy2) = (b.0 - c.0, b.1 - c.1, d.0 - c.0, d.1 - c.1);
    let det = dx1 * dy2 - dx2 * dy1;
    if det.abs() < 1e-9 {
        return Err(FfError::invalid("the corners must form a simple four-sided shape"));
    }
    let g = (sx * dy2 - dx2 * sy) / det;
    let k = (dx1 * sy - sx * dy1) / det;
    let m = [
        b.0 - a.0 + g * b.0,
        d.0 - a.0 + k * d.0,
        a.0,
        b.1 - a.1 + g * b.1,
        d.1 - a.1 + k * d.1,
        a.1,
    ];
    let from = move |x: u32, y: u32| {
        let (u, v) = ((x as f64 + 0.5) / tw as f64, (y as f64 + 0.5) / th as f64);
        let z = g * u + k * v + 1.0;
        (
            ((m[0] * u + m[1] * v + m[2]) / z - 0.5) as f32,
            ((m[3] * u + m[4] * v + m[5]) / z - 0.5) as f32,
        )
    };
    macro_rules! warp {
        ($i:expr, $t:ty) => {{
            let (src, max) = ($i, <$t>::MAX as f32);
            let mut out = vec![0 as $t; (tw * th * 4) as usize];
            out.par_chunks_mut(tw as usize * 4).enumerate().for_each(|(y, row)| {
                for x in 0..tw {
                    let (sx, sy) = from(x, y as u32);
                    let (x0, y0) = (sx.floor(), sy.floor());
                    // Weighted by opacity, so transparent pixels lend no colour.
                    let mut sum = [0f32; 4];
                    for (ix, iy) in [(0, 0), (1, 0), (0, 1), (1, 1)] {
                        let (fx, fy) = (sx - x0, sy - y0);
                        let part = (if ix == 1 { fx } else { 1.0 - fx }) * (if iy == 1 { fy } else { 1.0 - fy });
                        let p = src
                            .get_pixel(
                                (x0 as i64 + ix).clamp(0, w as i64 - 1) as u32,
                                (y0 as i64 + iy).clamp(0, h as i64 - 1) as u32,
                            )
                            .0;
                        let alpha = p[3] as f32 / max * part;
                        (0..3).for_each(|c| sum[c] += p[c] as f32 * alpha);
                        sum[3] += alpha;
                    }
                    let o = &mut row[x as usize * 4..][..4];
                    if sum[3] > 0.0 {
                        (0..3).for_each(|c| o[c] = (sum[c] / sum[3]).round().min(max) as $t);
                    }
                    o[3] = (sum[3] * max).round().min(max) as $t;
                }
            });
            ImageBuffer::<Rgba<$t>, _>::from_raw(tw, th, out).ok_or_else(|| FfError::damaged("picture"))
        }};
    }
    pic.map(|i| {
        Ok(match i {
            DynamicImage::ImageRgba16(i) => DynamicImage::ImageRgba16(warp!(i, u16)?),
            other => DynamicImage::ImageRgba8(warp!(&other.to_rgba8(), u8)?),
        })
    })
}

/// Largest value within `r` of every position, one direction at a time.
fn widen(i: &GrayImage, r: i64) -> GrayImage {
    let (w, h) = i.dimensions();
    let pass = |i: &GrayImage, dx: i64, dy: i64| {
        GrayImage::from_fn(w, h, |x, y| {
            Luma([(-r..=r)
                .map(|k| {
                    i.get_pixel(
                        (x as i64 + k * dx).clamp(0, w as i64 - 1) as u32,
                        (y as i64 + k * dy).clamp(0, h as i64 - 1) as u32,
                    )[0]
                })
                .max()
                .unwrap_or(255)])
        })
    };
    pass(&pass(i, 1, 0), 0, 1)
}

/// Divides out uneven light, so paper turns white and shadows disappear.
pub fn clean(pic: &mut Picture, look: ScanLook) -> Result<()> {
    if look == ScanLook::Keep {
        return Ok(());
    }
    pic.map(|i| {
        let src = i.to_rgba8();
        let (w, h) = src.dimensions();
        let k = (320.0 / w.max(h) as f32).min(1.0);
        let (sw, sh) = ((w as f32 * k).max(1.0) as u32, (h as f32 * k).max(1.0) as u32);
        let small = imageops::thumbnail(&src, sw, sh);
        // The paper's own brightness, one channel at a time so a colour cast goes as well.
        let paper: Vec<GrayImage> = (0..3)
            .map(|c| {
                let g = GrayImage::from_fn(sw, sh, |x, y| Luma([small.get_pixel(x, y)[c]]));
                let r = (sw.max(sh) / 28).max(2);
                imageops::resize(
                    &imageops::blur(&widen(&g, r as i64), r as f32),
                    w,
                    h,
                    imageops::Triangle,
                )
            })
            .collect();
        let mut out = src;
        out.par_chunks_mut(w as usize * 4).enumerate().for_each(|(y, row)| {
            for x in 0..w as usize {
                let p = &mut row[x * 4..][..4];
                let mut v = [0f32; 3];
                for c in 0..3 {
                    // Very dark surroundings are content, not shadow, so the gain stays limited.
                    let light = (paper[c].as_raw()[y * w as usize + x] as f32).max(64.0);
                    v[c] = ((p[c] as f32 / light - 0.08) / 0.84).clamp(0.0, 1.0);
                }
                if look != ScanLook::Colour {
                    let g = 0.299 * v[0] + 0.587 * v[1] + 0.114 * v[2];
                    v = [if look == ScanLook::BlackWhite {
                        f32::from(g > 0.6)
                    } else {
                        g
                    }; 3];
                }
                (0..3).for_each(|c| p[c] = (v[c] * 255.0).round() as u8);
            }
        });
        Ok(DynamicImage::ImageRgba8(out))
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use image::RgbaImage;

    /// A lit sheet with text lines on a dark table, seen at an angle, with a shadow to one side.
    pub fn photo(q: &Corners, w: u32, h: u32) -> RgbaImage {
        let edge = |a: Point, b: Point, x: f32, y: f32| (b.x - a.x) * (y - a.y) - (b.y - a.y) * (x - a.x) > 0.0;
        RgbaImage::from_fn(w, h, |x, y| {
            let (u, v) = (x as f32 / w as f32, y as f32 / h as f32);
            let inside = (0..4).all(|i| edge(q[i], q[(i + 1) % 4], u, v));
            let light = 1.0 - 0.4 * u;
            let n = if !inside {
                50.0
            } else if (y / 12) % 3 == 0 && (0.4..0.6).contains(&u) {
                40.0 * light
            } else {
                235.0 * light
            };
            Rgba([n as u8, n as u8, (n * 0.92) as u8, 255])
        })
    }
    fn pic(i: RgbaImage) -> Picture {
        let mut c = std::io::Cursor::new(vec![]);
        i.write_to(&mut c, image::ImageFormat::Png).unwrap();
        crate::decode::decode(c.get_ref(), None).unwrap()
    }
    const SHEET: Corners = [
        Point { x: 0.18, y: 0.10 },
        Point { x: 0.84, y: 0.16 },
        Point { x: 0.92, y: 0.90 },
        Point { x: 0.08, y: 0.86 },
    ];

    #[test]
    fn finds_and_straightens_a_sheet() {
        let mut p = pic(photo(&SHEET, 900, 1200));
        let q = find(p.image()).unwrap();
        for (a, b) in q.iter().zip(SHEET) {
            assert!((a.x - b.x).abs() < 0.015 && (a.y - b.y).abs() < 0.015, "{a:?} {b:?}");
        }
        straighten(&mut p, None).unwrap();
        assert_eq!(p.size(), size(900, 1200, &q));
        let i = p.image().to_rgba8();
        let (w, h) = i.dimensions();
        for (x, y) in [(2, 2), (w - 3, 2), (w - 3, h - 3), (2, h - 3)] {
            assert!(
                i.get_pixel(x, y)[0] > 110,
                "no table at {x},{y}: {:?}",
                i.get_pixel(x, y)
            );
        }
    }
    #[test]
    fn cleaning_whitens_paper_and_keeps_text() {
        for look in [ScanLook::Colour, ScanLook::Grey, ScanLook::BlackWhite] {
            let mut p = pic(photo(&SHEET, 900, 1200));
            straighten(&mut p, Some(&SHEET)).unwrap();
            clean(&mut p, look).unwrap();
            let i = p.image().to_rgba8();
            let (w, h) = i.dimensions();
            let share = |x0: u32, x1: u32, f: fn(&Rgba<u8>) -> bool| {
                let v: Vec<_> = (x0..x1).flat_map(|x| (h / 5..h * 4 / 5).map(move |y| (x, y))).collect();
                v.iter().filter(|(x, y)| f(i.get_pixel(*x, *y))).count() as f32 / v.len() as f32
            };
            // Both the bright and the shaded side become white, and lines stay dark.
            assert!(share(w / 10, w / 4, |p| p[0] > 235 && p[2] > 235) > 0.97, "{look:?}");
            assert!(share(w * 3 / 4, w * 9 / 10, |p| p[0] > 235) > 0.97, "{look:?}");
            assert!(
                (0.2..0.45).contains(&share(w * 9 / 20, w * 11 / 20, |p| p[0] < 60)),
                "{look:?}"
            );
        }
    }
    #[test]
    fn separate_photos_are_found_where_they_lie() {
        // Two photos side by side, one of them tilted, and a small one below. A line of text is no photo.
        let tilt = 6f32.to_radians();
        let i = RgbaImage::from_fn(850, 1100, |x, y| {
            let (fx, fy) = (x as f32, y as f32);
            let (dx, dy) = (fx - 600.0, fy - 300.0);
            let (u, v) = (dx * tilt.cos() + dy * tilt.sin(), dy * tilt.cos() - dx * tilt.sin());
            let shade = ((x / 7 + y / 5) % 90) as u8;
            if (80..330).contains(&x) && (120..480).contains(&y) {
                Rgba([60 + shade, 90, 140, 255])
            } else if u.abs() < 150.0 && v.abs() < 100.0 {
                Rgba([150, 40 + shade, 60, 255])
            } else if (100..260).contains(&x) && (700..820).contains(&y) {
                Rgba([30, 110, 50 + shade, 255])
            } else if (400..700).contains(&x) && (900..906).contains(&y) && x % 11 < 7 {
                Rgba([20, 20, 20, 255])
            } else {
                Rgba([246, 246, 243, 255])
            }
        });
        let found = things(&DynamicImage::ImageRgba8(i));
        assert_eq!(found.len(), 3, "{found:?}");
        let near = |q: &Corners, want: [(f32, f32); 4]| {
            for (p, w) in q.iter().zip(want) {
                let (x, y) = (p.x * 850.0, p.y * 1100.0);
                assert!((x - w.0).abs() < 7.0 && (y - w.1).abs() < 7.0, "{x},{y} is not {w:?}");
            }
        };
        near(
            &found[0],
            [(80.0, 120.0), (330.0, 120.0), (330.0, 480.0), (80.0, 480.0)],
        );
        let at = |u: f32, v: f32| {
            (
                600.0 + u * tilt.cos() - v * tilt.sin(),
                300.0 + v * tilt.cos() + u * tilt.sin(),
            )
        };
        near(
            &found[1],
            [
                at(-150.0, -100.0),
                at(150.0, -100.0),
                at(150.0, 100.0),
                at(-150.0, 100.0),
            ],
        );
        near(
            &found[2],
            [(100.0, 700.0), (260.0, 700.0), (260.0, 820.0), (100.0, 820.0)],
        );
        assert!(found.iter().all(|q| check(q).is_ok()));
    }
    #[test]
    fn a_page_of_text_and_a_busy_picture_hold_no_photos() {
        let text = RgbaImage::from_fn(600, 800, |x, y| {
            let ink = (60..540).contains(&x) && (60..740).contains(&y) && y % 24 < 9 && x % 9 < 5;
            Rgba(if ink { [20, 20, 20, 255] } else { [250, 250, 250, 255] })
        });
        assert!(things(&DynamicImage::ImageRgba8(text)).is_empty());
        let busy = RgbaImage::from_fn(600, 400, |x, y| Rgba([(x % 256) as u8, (y % 256) as u8, 90, 255]));
        assert!(things(&DynamicImage::ImageRgba8(busy)).is_empty());
        assert!(things(&DynamicImage::ImageRgba8(RgbaImage::from_pixel(
            500,
            500,
            Rgba([255; 4])
        )))
        .is_empty());
    }
    #[test]
    fn never_guesses() {
        let plain = RgbaImage::from_fn(400, 300, |x, y| Rgba([(x / 2) as u8, (y / 2) as u8, 90, 255]));
        let mut p = pic(plain);
        assert!(find(p.image()).is_none());
        straighten(&mut p, None).unwrap();
        assert_eq!((p.size(), p.warnings[0].code.as_str()), ((400, 300), "page-not-found"));
        assert!(!p.touched);
        let crossed = [SHEET[0], SHEET[2], SHEET[1], SHEET[3]];
        assert!(straighten(&mut p, Some(&crossed)).is_err());
        assert!(straighten(&mut p, Some(&SHEET[..3])).is_err());
    }
    #[test]
    fn a_full_frame_is_unchanged() {
        let i = photo(&SHEET, 64, 48);
        let mut p = pic(i.clone());
        let whole = [(0.0, 0.0), (1.0, 0.0), (1.0, 1.0), (0.0, 1.0)].map(|(x, y)| Point { x, y });
        straighten(&mut p, Some(&whole)).unwrap();
        assert_eq!(p.image().to_rgba8(), i);
    }
}
