//! Page alignment, text and visual differences.
use crate::{
    render::{union, PageText},
    Pdfium,
};
use ff_core::{Area, PageDifference, Result};
use std::collections::HashSet;

/// Longest common subsequence as matched index pairs.
fn lcs<T>(a: &[T], b: &[T], eq: impl Fn(&T, &T) -> bool) -> Vec<(usize, usize)> {
    let (n, m) = (a.len(), b.len());
    let mut t = vec![0u32; (n + 1) * (m + 1)];
    let at = |i: usize, j: usize| i * (m + 1) + j;
    for i in (0..n).rev() {
        for j in (0..m).rev() {
            t[at(i, j)] = if eq(&a[i], &b[j]) {
                t[at(i + 1, j + 1)] + 1
            } else {
                t[at(i + 1, j)].max(t[at(i, j + 1)])
            };
        }
    }
    let (mut i, mut j, mut out) = (0, 0, vec![]);
    while i < n && j < m {
        if eq(&a[i], &b[j]) {
            out.push((i, j));
            i += 1;
            j += 1;
        } else if t[at(i + 1, j)] >= t[at(i, j + 1)] {
            i += 1;
        } else {
            j += 1;
        }
    }
    out
}
/// Pages count as the same when more than half of their distinct words agree.
fn similar(x: &HashSet<&str>, y: &HashSet<&str>) -> bool {
    if x.is_empty() || y.is_empty() {
        return x.is_empty() && y.is_empty();
    }
    x.intersection(y).count() as f64 / x.union(y).count() as f64 > 0.5
}

/// `margin` in points is ignored on every edge; `tolerance` is 0..255 per channel.
pub fn compare(left: Vec<u8>, right: Vec<u8>, margin: f32, tolerance: u8) -> Result<Vec<PageDifference>> {
    let lib = Pdfium::get()?;
    let (l, r) = (lib.open(left, None)?, lib.open(right, None)?);
    let lt: Vec<PageText> = (0..l.pages).map(|p| l.text(p)).collect::<Result<_>>()?;
    let rt: Vec<PageText> = (0..r.pages).map(|p| r.text(p)).collect::<Result<_>>()?;
    let (la, ra): (Vec<String>, Vec<String>) = (
        lt.iter().map(PageText::plain).collect(),
        rt.iter().map(PageText::plain).collect(),
    );
    let (lw, rw): (Vec<HashSet<&str>>, Vec<HashSet<&str>>) = (
        la.iter().map(|s| s.split_whitespace().collect()).collect(),
        ra.iter().map(|s| s.split_whitespace().collect()).collect(),
    );
    let pairs = lcs(&lw, &rw, similar);
    let mut order: Vec<(Option<usize>, Option<usize>)> = vec![];
    let (mut i, mut j) = (0, 0);
    for (a, b) in pairs.into_iter().chain([(l.pages, r.pages)]) {
        // Unmatched pages between anchors pair up in order; the surplus was added or removed.
        while i < a || j < b {
            order.push(((i < a).then_some(i), (j < b).then_some(j)));
            i = (i + 1).min(a);
            j = (j + 1).min(b);
            if i >= a && j >= b {
                break;
            }
        }
        if a < l.pages && b < r.pages {
            order.push((Some(a), Some(b)));
        }
        i = a + 1;
        j = b + 1;
    }
    order
        .into_iter()
        .map(|(a, b)| {
            let mut d = PageDifference {
                left: a,
                right: b,
                regions: vec![],
                added: vec![],
                removed: vec![],
            };
            let (Some(a), Some(b)) = (a, b) else { return Ok(d) };
            let (w1, w2) = (lt[a].words(), rt[b].words());
            if w1.len() * w2.len() < 40_000_000 {
                let m = lcs(&w1, &w2, |x, y| x.text == y.text);
                d.removed = w1
                    .iter()
                    .enumerate()
                    .filter(|(i, _)| m.binary_search_by_key(i, |p| p.0).is_err())
                    .map(|(_, w)| w.text.clone())
                    .collect();
                let hit: std::collections::HashSet<usize> = m.iter().map(|p| p.1).collect();
                d.added = w2
                    .iter()
                    .enumerate()
                    .filter(|(i, _)| !hit.contains(i))
                    .map(|(_, w)| w.text.clone())
                    .collect();
            }
            d.regions = regions(&l.render(a, 72.0)?, &r.render(b, 72.0)?, margin, tolerance);
            Ok(d)
        })
        .collect()
}

fn regions(a: &image::RgbaImage, b: &image::RgbaImage, margin: f32, tol: u8) -> Vec<Area> {
    const C: u32 = 12;
    let (w, h) = (a.width().max(b.width()), a.height().max(b.height()));
    let get = |i: &image::RgbaImage, x: u32, y: u32| i.get_pixel_checked(x, y).map_or([255; 4], |p| p.0);
    let m = margin.max(0.0) as u32;
    let mut out: Vec<Area> = vec![];
    for cy in 0..h.div_ceil(C) {
        for cx in 0..w.div_ceil(C) {
            let changed = (cy * C..((cy + 1) * C).min(h)).any(|y| {
                (cx * C..((cx + 1) * C).min(w)).any(|x| {
                    if x < m || y < m || x + m >= w || y + m >= h {
                        return false;
                    }
                    let (p, q) = (get(a, x, y), get(b, x, y));
                    (0..3).any(|i| p[i].abs_diff(q[i]) > tol)
                })
            });
            if changed {
                out.push(Area {
                    x: (cx * C) as f32,
                    y: (cy * C) as f32,
                    w: C as f32,
                    h: C as f32,
                });
            }
        }
    }
    // Join touching cells into readable regions.
    let mut merged = true;
    while merged && out.len() > 1 {
        merged = false;
        let mut next: Vec<Area> = vec![];
        for r in out.drain(..) {
            let grow = Area {
                x: r.x - 2.0,
                y: r.y - 2.0,
                w: r.w + 4.0,
                h: r.h + 4.0,
            };
            match next.iter_mut().find(|n| n.intersects(&grow)) {
                Some(n) => {
                    *n = union(n, &r);
                    merged = true;
                }
                None => next.push(r),
            }
        }
        out = next;
    }
    out
}
