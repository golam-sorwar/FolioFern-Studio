//! Puts scanned pages in order: dark edges, punch holes and lines that run slightly uphill. Each step looks for clear
//! signs of its own fault and changes nothing without them.
use crate::{geometry, Picture};
use ff_core::Result;
use image::{DynamicImage, GrayImage, Rgba, RgbaImage};

/// Width of a page when the file doesn't say how large it is, in millimetres.
const WIDTH: f32 = 210.0;

/// A small grey copy, large enough to see marks of a millimetre.
struct Small {
    g: GrayImage,
    /// Small pixels for each pixel of the picture, and for each millimetre.
    k: f32,
    mm: f32,
    /// Brightness of the paper.
    paper: i32,
}
impl Small {
    /// Nothing when the picture is not mostly paper, such as a photograph.
    fn of(pic: &Picture) -> Option<Self> {
        let (w, h) = pic.size();
        if w.min(h) < 100 {
            return None;
        }
        let mm = match pic.ppi {
            Some(p) if p >= 40.0 => p / 25.4,
            _ => w.min(h) as f32 / WIDTH,
        };
        let k = (1200.0 / w.max(h) as f32).min(1.0);
        let small = |v: u32| ((v as f32 * k).round() as u32).max(1);
        let g = pic.image().thumbnail_exact(small(w), small(h)).to_luma8();
        let mut n = [0usize; 256];
        g.as_raw().iter().for_each(|v| n[*v as usize] += 1);
        // The commonest brightness, taken over a few neighbours.
        let around = |v: usize| n[v.saturating_sub(4)..(v + 5).min(256)].iter().sum::<usize>();
        let paper = (0..256).max_by_key(|v| around(*v))?;
        let light: usize = n[paper.saturating_sub(40)..].iter().sum();
        (paper >= 140 && light * 2 > g.as_raw().len()).then_some(Self {
            g,
            k,
            mm: mm * k,
            paper: paper as i32,
        })
    }
    fn size(&self) -> (usize, usize) {
        (self.g.width() as usize, self.g.height() as usize)
    }
    /// How much darker than the paper a place is.
    fn ink(&self, i: usize) -> i32 {
        self.paper - self.g.as_raw()[i] as i32
    }
    /// Connected areas that are darker than the paper by more than `cut`.
    fn dark(&self, cut: i32) -> Vec<Vec<usize>> {
        let (w, h) = self.size();
        let mut seen = vec![false; w * h];
        let mut out = vec![];
        for start in 0..w * h {
            if seen[start] || self.ink(start) <= cut {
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
                    if ok && !seen[j] && self.ink(j) > cut {
                        seen[j] = true;
                        todo.push(j);
                    }
                }
            }
            out.push(part);
        }
        out
    }
}

pub fn tidy(pic: &mut Picture, level: bool, edges: bool, holes: bool) -> Result<()> {
    if edges {
        clear_edges(pic)?;
    }
    if holes {
        fill_holes(pic)?;
    }
    if level {
        level_lines(pic)?;
    }
    Ok(())
}

/// The usual colour of the places that `wanted` picks out.
fn usual(i: &RgbaImage, at: impl Iterator<Item = (u32, u32)>, wanted: impl Fn(&Rgba<u8>) -> bool) -> Option<Rgba<u8>> {
    let p: Vec<Rgba<u8>> = at.map(|(x, y)| *i.get_pixel(x, y)).filter(|p| wanted(p)).collect();
    if p.is_empty() {
        return None;
    }
    let middle = |c: usize| {
        let mut v: Vec<u8> = p.iter().map(|p| p[c]).collect();
        *v.select_nth_unstable(p.len() / 2).1
    };
    Some(Rgba([middle(0), middle(1), middle(2), 255]))
}
fn grey(p: &Rgba<u8>) -> i32 {
    (p[0] as i32 * 299 + p[1] as i32 * 587 + p[2] as i32 * 114) / 1000
}
/// The colour of the paper of the whole page.
fn paper_colour(i: &RgbaImage, paper: i32) -> Option<Rgba<u8>> {
    let (w, h) = i.dimensions();
    let step = (w.max(h) / 300).max(1);
    let all = (0..h)
        .step_by(step as usize)
        .flat_map(|y| (0..w).step_by(step as usize).map(move |x| (x, y)));
    usual(i, all, |p| (grey(p) - paper).abs() <= 12)
}

/// Shadows of the lid and of a sheet that lies askew: dark strips that touch an edge and stay close to it. A dark area
/// that reaches further in is part of the page.
fn clear_edges(pic: &mut Picture) -> Result<()> {
    let Some(s) = Small::of(pic) else { return Ok(()) };
    let (w, h) = s.size();
    let deep = (9.0 * s.mm).max(3.0) as usize;
    let mut mask = vec![false; w * h];
    let mut any = false;
    for part in s.dark(45) {
        let from_edge = |i: &usize| {
            let (x, y) = (i % w, i / w);
            x.min(w - 1 - x).min(y).min(h - 1 - y)
        };
        let touching = part.iter().filter(|i| from_edge(i) == 0).count();
        // Letters that were cut off touch the edge too, but only for a short way.
        if touching * 8 < w.min(h) || part.iter().any(|i| from_edge(i) > deep) {
            continue;
        }
        any = true;
        for i in part {
            // The soft rim of a shadow goes as well.
            let (x, y) = (i % w, i / w);
            for v in y.saturating_sub(2)..=(y + 2).min(h - 1) {
                for u in x.saturating_sub(2)..=(x + 2).min(w - 1) {
                    mask[v * w + u] = true;
                }
            }
        }
    }
    if !any {
        return Ok(());
    }
    pic.map(|i| {
        let mut i = i.to_rgba8();
        let Some(colour) = paper_colour(&i, s.paper) else {
            return Ok(DynamicImage::ImageRgba8(i));
        };
        let (fw, fh) = i.dimensions();
        for (x, y, p) in i.enumerate_pixels_mut() {
            let (u, v) = (x as usize * w / fw as usize, y as usize * h / fh as usize);
            if mask[v * w + u] {
                *p = colour;
            }
        }
        Ok(DynamicImage::ImageRgba8(i))
    })
}

/// A round dark spot, in millimetres from the top left.
#[derive(Clone, Copy, Debug)]
struct Hole {
    x: f32,
    y: f32,
    across: f32,
}

/// Punch holes come at least in pairs, equally large and equally far from one edge, with clean paper around them. A
/// single round spot is left alone, because it may be a mark somebody made.
fn find_holes(s: &Small) -> Vec<Hole> {
    let (w, h) = s.size();
    let (wide, tall) = (w as f32 / s.mm, h as f32 / s.mm);
    let spots: Vec<Hole> = s
        .dark(40)
        .into_iter()
        .filter_map(|part| {
            let (mut x0, mut y0, mut x1, mut y1) = (w, h, 0, 0);
            for i in &part {
                let (x, y) = (i % w, i / w);
                (x0, y0, x1, y1) = (x0.min(x), y0.min(y), x1.max(x), y1.max(y));
            }
            let (a, b) = ((x1 - x0 + 1) as f32, (y1 - y0 + 1) as f32);
            let across = (a + b) / 2.0;
            let round = part.len() as f32 / (std::f32::consts::FRAC_PI_4 * a * b);
            let fits = (3.5..9.5).contains(&(across / s.mm)) && (a - b).abs() <= across * 0.2 + 1.0;
            if !fits || !(0.88..1.14).contains(&round) {
                return None;
            }
            let (cx, cy) = ((x0 + x1 + 1) as f32 / 2.0, (y0 + y1 + 1) as f32 / 2.0);
            let around = (0..48).filter_map(|n| {
                let (sn, cs) = (n as f32 / 48.0 * std::f32::consts::TAU).sin_cos();
                let (x, y) = (cx + cs * across * 0.85, cy + sn * across * 0.85);
                (x >= 0.0 && y >= 0.0 && x < w as f32 && y < h as f32).then(|| s.ink(y as usize * w + x as usize))
            });
            (around.filter(|i| *i < 30).count() >= 42).then_some(Hole {
                x: cx / s.mm,
                y: cy / s.mm,
                across: across / s.mm,
            })
        })
        .collect();
    let mut out: Vec<Hole> = vec![];
    // Distance from an edge, and place along it.
    let sides = [
        |p: &Hole, _: f32, _: f32| (p.x, p.y),
        |p: &Hole, wide: f32, _: f32| (wide - p.x, p.y),
        |p: &Hole, _: f32, _: f32| (p.y, p.x),
        |p: &Hole, _: f32, tall: f32| (tall - p.y, p.x),
    ];
    for side in sides {
        for a in &spots {
            let (from, along) = side(a, wide, tall);
            let partner = spots.iter().any(|b| {
                let (f, l) = side(b, wide, tall);
                (l - along).abs() > 15.0 && (f - from).abs() < 2.0 && (a.across - b.across).abs() < 1.2
            });
            if (3.0..22.0).contains(&from) && partner && !out.iter().any(|o| (o.x, o.y) == (a.x, a.y)) {
                out.push(*a);
            }
        }
    }
    out
}

fn fill_holes(pic: &mut Picture) -> Result<()> {
    let Some(s) = Small::of(pic) else { return Ok(()) };
    let holes = find_holes(&s);
    if holes.is_empty() {
        return Ok(());
    }
    let mm = s.mm / s.k;
    pic.map(|i| {
        let mut i = i.to_rgba8();
        let (w, h) = i.dimensions();
        for o in &holes {
            let (cx, cy, r) = (o.x * mm, o.y * mm, o.across * mm / 2.0);
            let square = |r: f32| {
                let span =
                    |c: f32, most: u32| (c - r).floor().max(0.0) as u32..((c + r).ceil().max(0.0) as u32).min(most);
                let xs = span(cx, w);
                span(cy, h).flat_map(move |y| xs.clone().map(move |x| (x, y)))
            };
            let far = |x: u32, y: u32| (x as f32 + 0.5 - cx).hypot(y as f32 + 0.5 - cy);
            // The paper beside the hole, because no page is evenly white.
            let ring = square(r * 1.8).filter(|(x, y)| (r * 1.4..r * 1.8).contains(&far(*x, *y)));
            let Some(colour) = usual(&i, ring, |p| s.paper - grey(p) < 40) else {
                continue;
            };
            for (x, y) in square(r * 1.25) {
                if far(x, y) <= r * 1.22 {
                    i.put_pixel(x, y, colour);
                }
            }
        }
        Ok(DynamicImage::ImageRgba8(i))
    })?;
    pic.warn("holes-filled", holes.len().to_string());
    Ok(())
}

/// Places of ink, seen from the middle of the page. The outermost part may hold shadows.
fn letters(s: &Small) -> Vec<(f32, f32)> {
    let (w, h) = s.size();
    let (ex, ey) = (w / 50, h / 50);
    (0..w * h)
        .filter(|i| {
            let (x, y) = (i % w, i / w);
            x >= ex && x < w - ex && y >= ey && y < h - ey && s.ink(*i) > 60
        })
        .map(|i| {
            (
                (i % w) as f32 + 0.5 - w as f32 / 2.0,
                (i / w) as f32 + 0.5 - h as f32 / 2.0,
            )
        })
        .collect()
}

/// How far lines of text run downhill, in degrees. Seen from the right angle, lines and the gaps between them stand
/// out most; a picture has no such angle.
fn slope(s: &Small, ink: &[(f32, f32)]) -> Option<f32> {
    let (w, h) = s.size();
    if ink.len() < 400 || ink.len() * 3 > w * h {
        return None;
    }
    let every = (ink.len() / 60_000).max(1);
    let rows = (w + h) as f32 / 2.0;
    let contrast = |deg: f32| -> f64 {
        let (sn, cs) = deg.to_radians().sin_cos();
        let mut n = vec![0f64; (w + h) + 2];
        for (x, y) in ink.iter().step_by(every) {
            n[(y * cs - x * sn + rows) as usize] += 1.0;
        }
        n.windows(2).map(|p| (p[0] - p[1]).powi(2)).sum()
    };
    let coarse: Vec<(f32, f64)> = (-32..=32).map(|a| a as f32 * 0.25).map(|a| (a, contrast(a))).collect();
    let best = coarse.iter().max_by(|a, b| a.1.total_cmp(&b.1))?.0;
    let mut all: Vec<f64> = coarse.iter().map(|c| c.1).collect();
    all.sort_by(f64::total_cmp);
    let (angle, clear) = (-6..=6)
        .map(|a| best + a as f32 * 0.04)
        .map(|a| (a, contrast(a)))
        .max_by(|a, b| a.1.total_cmp(&b.1))?;
    // At the end of the range the real angle may lie beyond it.
    (clear > all[all.len() / 2] * 1.6 && best.abs() < 7.9).then_some(angle)
}

fn level_lines(pic: &mut Picture) -> Result<()> {
    let Some(s) = Small::of(pic) else { return Ok(()) };
    let ink = letters(&s);
    let Some(deg) = slope(&s, &ink).filter(|d| d.abs() >= 0.12) else {
        return Ok(());
    };
    let paper = paper_colour(&pic.image().to_rgba8(), s.paper).unwrap_or(Rgba([255; 4]));
    let (w, h) = pic.size();
    geometry::rotate(
        pic,
        -deg,
        Some(&format!("#{:02x}{:02x}{:02x}", paper[0], paper[1], paper[2])),
    )?;
    // The page keeps its size, unless that would cut off something written near the edge.
    let (sn, cs) = (-deg).to_radians().sin_cos();
    let (hw, hh) = (s.g.width() as f32 / 2.0, s.g.height() as f32 / 2.0);
    let cut = ink
        .iter()
        .any(|(x, y)| (x * cs - y * sn).abs() > hw || (x * sn + y * cs).abs() > hh);
    let (nw, nh) = pic.size();
    if !cut && nw >= w && nh >= h {
        geometry::crop(pic, (nw - w) / 2, (nh - h) / 2, w, h)?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use image::ImageFormat;

    /// A4 at 100 dots per inch with lines of made-up words, on cream paper.
    fn page() -> RgbaImage {
        RgbaImage::from_fn(827, 1169, |x, y| {
            let word = (x * 7 + (y / 26) * 13) % 61 < 49 && x % 8 < 5;
            let ink = (130..700).contains(&x) && (120..1040).contains(&y) && y % 26 < 9 && word;
            Rgba(if ink { [30, 30, 40, 255] } else { [247, 244, 232, 255] })
        })
    }
    fn pic(i: &RgbaImage) -> Picture {
        let mut c = std::io::Cursor::new(vec![]);
        i.write_to(&mut c, ImageFormat::Png).unwrap();
        let mut p = crate::decode::decode(c.get_ref(), None).unwrap();
        p.ppi = Some(100.0);
        p
    }
    fn disc(i: &mut RgbaImage, cx: f32, cy: f32, r: f32, c: Rgba<u8>) {
        for (x, y, p) in i.enumerate_pixels_mut() {
            if (x as f32 - cx).hypot(y as f32 - cy) <= r {
                *p = c;
            }
        }
    }
    const DARK: Rgba<u8> = Rgba([25, 25, 25, 255]);

    #[test]
    fn a_page_scanned_askew_becomes_level() {
        for deg in [-4.3f32, -0.9, 2.0, 6.5] {
            let mut p = pic(&page());
            geometry::rotate(&mut p, deg, Some("#f7f4e8")).unwrap();
            let before = p.size();
            tidy(&mut p, true, false, false).unwrap();
            let s = Small::of(&p).unwrap();
            let left = slope(&s, &letters(&s)).unwrap();
            assert!(left.abs() < 0.12, "{deg}° became {left}°");
            assert_eq!(p.size(), before, "nothing was near the edge");
            assert!(p.image().to_rgba8().pixels().all(|p| p[3] == 255));
        }
    }
    #[test]
    fn a_level_page_and_a_picture_keep_every_pixel() {
        let whole = page();
        let mut p = pic(&whole);
        tidy(&mut p, true, true, true).unwrap();
        assert!(!p.touched && p.warnings.is_empty());
        assert_eq!(p.image().to_rgba8(), whole);
        // Clouds of no direction, half light and half dark.
        let photo = RgbaImage::from_fn(800, 600, |x, y| {
            let v = ((x as f32 / 37.0).sin() * (y as f32 / 29.0).cos() * 90.0 + 130.0) as u8;
            Rgba([v, v, v / 2, 255])
        });
        let mut p = pic(&photo);
        tidy(&mut p, true, true, true).unwrap();
        assert_eq!(p.image().to_rgba8(), photo);
    }
    #[test]
    fn writing_near_the_edge_is_never_cut_off() {
        let mut p = pic(&page());
        geometry::rotate(&mut p, 3.0, Some("#f7f4e8")).unwrap();
        // The scanner's own window, which is as large as the page, with something in each of its corners.
        let (w, h) = p.size();
        geometry::crop(&mut p, (w - 827) / 2, (h - 1169) / 2, 827, 1169).unwrap();
        p.map(|i| {
            let mut i = i.to_rgba8();
            for (x, y) in [(18, 26), (787, 26), (18, 1121), (787, 1121)] {
                for (dx, dy) in (0..20).flat_map(|a| (0..20).map(move |b| (a, b))) {
                    i.put_pixel(x + dx, y + dy, Rgba([150, 10, 10, 255]));
                }
            }
            Ok(DynamicImage::ImageRgba8(i))
        })
        .unwrap();
        tidy(&mut p, true, false, false).unwrap();
        assert!(p.size().0 > 827 && p.size().1 > 1169, "{:?}", p.size());
        let red = |c: &Rgba<u8>| c[0] as i32 - c[1] as i32 > 70;
        let kept = p.image().to_rgba8().pixels().filter(|c| red(c)).count();
        assert!((1500..1700).contains(&kept), "{kept} of 1600 are left");
    }
    #[test]
    fn a_row_of_punch_holes_disappears() {
        let clean = page();
        let mut i = clean.clone();
        // 6 mm across and 12 mm from the left edge, 80 mm apart.
        for y in [427.0, 742.0] {
            disc(&mut i, 47.0, y, 11.8, DARK);
        }
        let mut p = pic(&i);
        tidy(&mut p, false, false, true).unwrap();
        assert_eq!(p.warnings[0].detail, "2");
        assert_eq!(p.image().to_rgba8(), clean);
    }
    #[test]
    fn round_marks_that_are_no_punch_holes_stay() {
        let mut i = page();
        // One spot at the edge, two in the middle, two rings, and two of unlike size.
        disc(&mut i, 47.0, 300.0, 11.8, DARK);
        for y in [500.0, 800.0] {
            disc(&mut i, 760.0, y, 11.8, DARK);
            disc(&mut i, 760.0, y, 8.0, Rgba([247, 244, 232, 255]));
        }
        disc(&mut i, 300.0, 60.0, 8.0, DARK);
        disc(&mut i, 600.0, 60.0, 17.0, DARK);
        let mut p = pic(&i);
        tidy(&mut p, false, false, true).unwrap();
        assert_eq!(p.image().to_rgba8(), i);
        assert!(!p.touched);
    }
    #[test]
    fn dark_edges_turn_to_paper_and_dark_content_stays() {
        let clean = page();
        let mut i = clean.clone();
        for (x, y, p) in i.enumerate_pixels_mut() {
            // A lid shadow that grows wider downwards, and a strip along the top.
            if x < 6 + y / 60 || y < 8 {
                *p = Rgba([40, 38, 36, 255]);
            }
        }
        let mut p = pic(&i);
        tidy(&mut p, false, true, false).unwrap();
        assert_eq!(p.image().to_rgba8(), clean);
        // A dark band across the head of the page reaches further in.
        let mut i = clean;
        for (_, y, p) in i.enumerate_pixels_mut() {
            if y < 90 {
                *p = Rgba([20, 60, 110, 255]);
            }
        }
        let mut p = pic(&i);
        tidy(&mut p, false, true, false).unwrap();
        assert_eq!(p.image().to_rgba8(), i);
    }
}
