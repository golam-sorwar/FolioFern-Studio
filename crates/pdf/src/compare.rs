//! Page alignment, text and visual differences.
use crate::{
    annot,
    doc::Doc,
    draw::{self, Canvas},
    font::{Fonts, Style},
    geom::Matrix,
    impose,
    render::{union, PageText, View},
    Pdfium,
};
use ff_core::{Area, ChangeKind, CompareOptions, PageDifference, Result, TextChange, Word};
use std::{collections::HashSet, fmt::Write};

/// Longest common subsequence as matched index pairs.
fn lcs(n: usize, m: usize, eq: impl Fn(usize, usize) -> bool) -> Vec<(usize, usize)> {
    let mut t = vec![0u32; (n + 1) * (m + 1)];
    let at = |i: usize, j: usize| i * (m + 1) + j;
    for i in (0..n).rev() {
        for j in (0..m).rev() {
            t[at(i, j)] = if eq(i, j) {
                t[at(i + 1, j + 1)] + 1
            } else {
                t[at(i + 1, j)].max(t[at(i, j + 1)])
            };
        }
    }
    let (mut i, mut j, mut out) = (0, 0, vec![]);
    while i < n && j < m {
        if eq(i, j) {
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

/// What a page is recognised by: its words, or its look when it has none.
struct Face {
    words: HashSet<String>,
    look: Vec<u8>,
}
const LOOK: u32 = 24;
impl Face {
    fn of(v: &View, page: usize, text: &PageText) -> Result<Self> {
        let words: HashSet<String> = text.words().into_iter().map(|w| w.text).collect();
        let mut look = vec![];
        if words.len() < 4 {
            let (w, h) = v.size(page)?;
            let small = v.render(page, (72.0 * 200.0 / w.max(h).max(1.0)).clamp(4.0, 72.0))?;
            look = image::imageops::resize(
                &image::DynamicImage::ImageRgba8(small).to_luma8(),
                LOOK,
                LOOK,
                image::imageops::FilterType::Triangle,
            )
            .into_raw();
        }
        Ok(Self { words, look })
    }
    /// Pages count as the same when more than half of their distinct words agree, or when they look alike.
    fn like(&self, o: &Self) -> bool {
        match (self.look.is_empty(), o.look.is_empty()) {
            (true, true) => {
                self.words.intersection(&o.words).count() as f64 / self.words.union(&o.words).count() as f64 > 0.5
            }
            (false, false) => {
                let far = self
                    .look
                    .iter()
                    .zip(&o.look)
                    .filter(|(a, b)| a.abs_diff(**b) > 40)
                    .count();
                self.words == o.words && far * 20 < self.look.len()
                    || far * 100 < self.look.len() && self.words.len().abs_diff(o.words.len()) < 4
            }
            _ => false,
        }
    }
}

/// Words count as the same whatever kind of quote or dash was typed.
fn same(a: &str, b: &str) -> bool {
    let plain = |c: char| match c {
        '‘' | '’' | '‚' => '\'',
        '“' | '”' | '„' => '"',
        '‐' | '‑' => '-',
        c => c,
    };
    a == b || a.chars().map(plain).eq(b.chars().map(plain))
}

fn date(words: &[&str]) -> bool {
    const MONTHS: [&str; 12] = [
        "jan", "feb", "mar", "apr", "may", "jun", "jul", "aug", "sep", "oct", "nov", "dec",
    ];
    let clean = |w: &str| w.trim_matches(|c: char| !c.is_alphanumeric()).to_lowercase();
    let digits = |w: &str| (1..=4).contains(&w.len()) && w.bytes().all(|b| b.is_ascii_digit());
    let one = |w: &str| {
        ['/', '.', '-']
            .iter()
            .any(|s| w.split(*s).count() == 3 && w.split(*s).all(digits))
    };
    let all: Vec<String> = words.iter().map(|w| clean(w)).collect();
    all.iter().any(|w| one(w)) && all.iter().all(|w| one(w))
        || !all.is_empty()
            && all
                .iter()
                .any(|w| w.len() >= 3 && MONTHS.iter().any(|m| w.starts_with(m)))
            && all.iter().all(|w| {
                digits(w)
                    || w.trim_end_matches(|c: char| c.is_ascii_alphabetic())
                        .bytes()
                        .all(|b| b.is_ascii_digit())
                    || MONTHS.iter().any(|m| w.starts_with(m))
            })
}
fn number(w: &str) -> bool {
    w.bytes().any(|b| b.is_ascii_digit()) && w.chars().all(|c| c.is_ascii_digit() || !c.is_alphanumeric())
}
fn kind(before: &[&str], after: &[&str], near: &[&str]) -> ChangeKind {
    let all: Vec<&str> = before.iter().chain(after).copied().collect();
    let side = |w: &[&str]| w.is_empty() || date(w);
    if side(before) && side(after) {
        return ChangeKind::Date;
    }
    if all.iter().all(|w| number(w)) {
        // A day or year next to the name of a month.
        let short = all
            .iter()
            .all(|w| w.chars().filter(|c| c.is_ascii_digit()).count() <= 4);
        if short && near.iter().any(|w| w.chars().any(char::is_alphabetic) && date(&[w])) {
            return ChangeKind::Date;
        }
        return ChangeKind::Number;
    }
    ChangeKind::Text
}

fn out_of_play(a: &Area, size: (f32, f32), o: &CompareOptions) -> bool {
    let (x, y) = (a.x + a.w / 2.0, a.y + a.h / 2.0);
    let m = o.margin.max(0.0);
    x < m
        || y < m
        || x > size.0 - m
        || y > size.1 - m
        || o.ignore
            .iter()
            .any(|z| x >= z.x && x <= z.right() && y >= z.y && y <= z.bottom())
}

/// Words that differ, joined where they stand next to each other.
fn changes(l: &[Word], r: &[Word]) -> Vec<TextChange> {
    // What agrees at both ends needs no search.
    let head = l.iter().zip(r).take_while(|(a, b)| same(&a.text, &b.text)).count();
    let tail = l[head..]
        .iter()
        .rev()
        .zip(r[head..].iter().rev())
        .take_while(|(a, b)| same(&a.text, &b.text))
        .count();
    let (a, b) = (&l[head..l.len() - tail], &r[head..r.len() - tail]);
    let pairs = if a.len().saturating_mul(b.len()) < 40_000_000 {
        lcs(a.len(), b.len(), |i, j| same(&a[i].text, &b[j].text))
    } else {
        vec![]
    };
    let (mut i, mut j, mut out) = (0, 0, vec![]);
    for (x, y) in pairs.into_iter().chain([(a.len(), b.len())]) {
        if i < x || j < y {
            let t = |w: &[Word]| w.iter().map(|w| w.text.as_str()).collect::<Vec<_>>().join(" ");
            let list = |w: &[Word]| -> Vec<Area> {
                let mut lines: Vec<(u32, Area)> = vec![];
                for w in w {
                    match lines.last_mut() {
                        Some((n, a)) if *n == w.line => *a = union(a, &w.area),
                        _ => lines.push((w.line, w.area)),
                    }
                }
                lines.into_iter().map(|l| l.1).collect()
            };
            let texts = |w: &[Word]| -> Vec<String> { w.iter().map(|w| w.text.clone()).collect() };
            let (wa, wb) = (texts(&a[i..x]), texts(&b[j..y]));
            let near: Vec<&str> = [(head + j).checked_sub(1), Some(head + y)]
                .into_iter()
                .flatten()
                .filter_map(|k| r.get(k))
                .map(|w| w.text.as_str())
                .collect();
            out.push(TextChange {
                kind: kind(
                    &wa.iter().map(String::as_str).collect::<Vec<_>>(),
                    &wb.iter().map(String::as_str).collect::<Vec<_>>(),
                    &near,
                ),
                before: t(&a[i..x]),
                after: t(&b[j..y]),
                left: list(&a[i..x]),
                right: list(&b[j..y]),
            });
        }
        i = x + 1;
        j = y + 1;
    }
    out
}

pub fn compare(left: Vec<u8>, right: Vec<u8>, o: &CompareOptions) -> Result<Vec<PageDifference>> {
    let lib = Pdfium::get()?;
    let (l, r) = (lib.open(left, None)?, lib.open(right, None)?);
    let texts = |v: &View| -> Result<Vec<PageText>> { (0..v.pages).map(|p| v.text(p)).collect() };
    let (lt, rt) = (texts(&l)?, texts(&r)?);
    let faces = |v: &View, t: &[PageText]| -> Result<Vec<Face>> {
        t.iter().enumerate().map(|(i, t)| Face::of(v, i, t)).collect()
    };
    let (lf, rf) = (faces(&l, &lt)?, faces(&r, &rt)?);
    let pairs = lcs(l.pages, r.pages, |i, j| lf[i].like(&rf[j]));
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
                changes: vec![],
                graphics: vec![],
            };
            let (Some(a), Some(b)) = (a, b) else { return Ok(d) };
            let words = |t: &PageText, s: (f32, f32)| -> Vec<Word> {
                t.words().into_iter().filter(|w| !out_of_play(&w.area, s, o)).collect()
            };
            let (ls, rs) = (l.size(a)?, r.size(b)?);
            d.changes = changes(&words(&lt[a], ls), &words(&rt[b], rs));
            let split = |f: fn(&TextChange) -> &str, all: &[TextChange]| -> Vec<String> {
                all.iter()
                    .flat_map(|c| f(c).split(' ').map(str::to_owned).collect::<Vec<_>>())
                    .filter(|w| !w.is_empty())
                    .collect()
            };
            d.removed = split(|c| &c.before, &d.changes);
            d.added = split(|c| &c.after, &d.changes);
            // Fine enough to see one digit change on a scan, within reason for very large sheets.
            let most = ls.0.max(ls.1).max(rs.0).max(rs.1).max(1.0);
            let k = (2400.0 / most).min(2.0);
            d.regions = regions(&l.render(a, 72.0 * k)?, &r.render(b, 72.0 * k)?, k, o);
            d.graphics = d
                .regions
                .iter()
                .filter(|g| {
                    !d.changes
                        .iter()
                        .flat_map(|c| c.left.iter().chain(&c.right))
                        .any(|w| w.intersects(g))
                })
                .copied()
                .collect();
            Ok(d)
        })
        .collect()
}

/// Areas that look different. `k` is the number of pixels in a point.
fn regions(a: &image::RgbaImage, b: &image::RgbaImage, k: f32, o: &CompareOptions) -> Vec<Area> {
    let (w, h) = (a.width().max(b.width()), a.height().max(b.height()));
    let cell = ((12.0 * k).round() as u32).max(1);
    let reach = ((o.shift.clamp(0.0, 12.0) * k).round() as i64).min(24);
    let tol = o.tolerance;
    let get = |i: &image::RgbaImage, x: u32, y: u32| i.get_pixel_checked(x, y).map_or([255; 4], |p| p.0);
    // A pixel agrees when something as light and something as dark lies within reach on the other page.
    // Edges that moved by a fraction of a point, or were smoothed differently, pass this test.
    let agrees = |p: [u8; 4], i: &image::RgbaImage, x: u32, y: u32| {
        let q = get(i, x, y);
        if (0..3).all(|c| p[c].abs_diff(q[c]) <= tol) {
            return true;
        }
        let (mut lo, mut hi) = ([255u8; 3], [0u8; 3]);
        for dy in -reach..=reach {
            for dx in -reach..=reach {
                let (x, y) = (x as i64 + dx, y as i64 + dy);
                if x < 0 || y < 0 {
                    continue;
                }
                let q = get(i, x as u32, y as u32);
                for c in 0..3 {
                    lo[c] = lo[c].min(q[c]);
                    hi[c] = hi[c].max(q[c]);
                }
            }
        }
        (0..3).all(|c| p[c] >= lo[c].saturating_sub(tol) && p[c] <= hi[c].saturating_add(tol))
    };
    let size = (w as f32 / k, h as f32 / k);
    let mut out: Vec<Area> = vec![];
    for cy in 0..h.div_ceil(cell) {
        for cx in 0..w.div_ceil(cell) {
            let changed = (cy * cell..((cy + 1) * cell).min(h)).any(|y| {
                (cx * cell..((cx + 1) * cell).min(w)).any(|x| {
                    let (p, q) = (get(a, x, y), get(b, x, y));
                    if p == q {
                        return false;
                    }
                    let here = Area {
                        x: x as f32 / k,
                        y: y as f32 / k,
                        w: 0.0,
                        h: 0.0,
                    };
                    !out_of_play(&here, size, o) && !(agrees(p, b, x, y) && agrees(q, a, x, y))
                })
            });
            if changed {
                out.push(Area {
                    x: (cx * cell) as f32 / k,
                    y: (cy * cell) as f32 / k,
                    w: cell as f32 / k,
                    h: cell as f32 / k,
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

pub fn differs(d: &PageDifference) -> bool {
    d.left.is_none() || d.right.is_none() || !d.regions.is_empty() || !d.changes.is_empty()
}
fn kind_name(k: ChangeKind) -> &'static str {
    match k {
        ChangeKind::Text => "Text",
        ChangeKind::Number => "Number",
        ChangeKind::Date => "Date",
    }
}
/// One line for each difference: page before, page after, kind, before, after.
pub fn rows(all: &[PageDifference]) -> Vec<[String; 5]> {
    let page = |p: Option<usize>| p.map(|p| (p + 1).to_string()).unwrap_or_default();
    let mut out = vec![];
    for d in all {
        let line = |k: &str, a: &str, b: &str| [page(d.left), page(d.right), k.into(), a.into(), b.into()];
        match (d.left, d.right) {
            (None, _) => out.push(line("Page added", "", "")),
            (_, None) => out.push(line("Page removed", "", "")),
            _ => {
                out.extend(d.changes.iter().map(|c| line(kind_name(c.kind), &c.before, &c.after)));
                out.extend(d.graphics.iter().map(|g| {
                    let at = format!(
                        "{:.0} mm from the left, {:.0} mm from the top",
                        g.x * 25.4 / 72.0,
                        g.y * 25.4 / 72.0
                    );
                    line("Appearance", &at, "")
                }));
            }
        }
    }
    out
}

/// A list of the differences, followed by the changed pages side by side with the changes outlined.
pub fn report(left: Doc, right: Doc, all: &[PageDifference]) -> Result<Doc> {
    const W: f64 = 841.89;
    const H: f64 = 595.28;
    const EDGE: f64 = 36.0;
    let mut doc = Doc::blank();
    let mut out = vec![];
    let mut fonts = Fonts::default();
    let ink = "0.12 0.12 0.12";
    // The list.
    let columns = [
        (EDGE, 50.0),
        (EDGE + 50.0, 50.0),
        (EDGE + 100.0, 80.0),
        (EDGE + 190.0, 280.0),
        (EDGE + 485.0, 280.0),
    ];
    let list = rows(all);
    let changed = all.iter().filter(|d| differs(d)).count();
    let mut lines: Vec<([String; 5], bool)> =
        vec![(["Before", "After", "Change", "Was", "Is now"].map(String::from), true)];
    lines.extend(list.into_iter().map(|r| (r, false)));
    let mut c = Canvas::default();
    let mut y = H - EDGE - 18.0;
    let head = if changed == 0 {
        "No differences found".to_owned()
    } else {
        format!("{changed} of {} pages differ", all.len())
    };
    c.line(
        &mut doc,
        &mut fonts,
        &head,
        Style::bold(true),
        18.0,
        ink,
        Matrix::translate(EDGE, y),
    )?;
    y -= 26.0;
    for (r, bold) in &lines {
        if changed == 0 {
            break;
        }
        let mut cells = vec![];
        for (t, (x, w)) in r.iter().zip(columns) {
            let mut wrapped = draw::wrap(&mut fonts, t, Style::bold(*bold), 9.0, w)?;
            // A whole page of new text would fill the list.
            if wrapped.len() > 12 {
                wrapped.truncate(12);
                wrapped.push("…".into());
            }
            cells.push((x, wrapped));
        }
        let tall = cells.iter().map(|c| c.1.len()).max().unwrap_or(1).max(1) as f64 * 11.5 + 5.0;
        if y - tall < EDGE {
            let p = crate::pages::blank_page(&mut doc, W, H, None)?;
            std::mem::take(&mut c).place(&mut doc, p, false)?;
            out.push(p);
            y = H - EDGE - 10.0;
        }
        for (x, w) in cells {
            for (n, t) in w.iter().enumerate() {
                if !t.trim().is_empty() {
                    let at = Matrix::translate(x, y - n as f64 * 11.5);
                    c.line(&mut doc, &mut fonts, t, Style::bold(*bold), 9.0, ink, at)?;
                }
            }
        }
        y -= tall;
        let _ = writeln!(
            c.ops,
            "0.85 G 0.5 w {EDGE} {:.2} m {:.2} {:.2} l S",
            y + 8.0,
            W - EDGE,
            y + 8.0
        );
    }
    let p = crate::pages::blank_page(&mut doc, W, H, None)?;
    c.place(&mut doc, p, false)?;
    out.push(p);
    // The pages.
    let mut sides = vec![];
    for mut d in [left, right] {
        annot::flatten(&mut d, true, true)?;
        sides.push(doc.absorb(d)?);
    }
    let mut made: Vec<Vec<Option<(lopdf::ObjectId, f64, f64)>>> = sides.iter().map(|s| vec![None; s.len()]).collect();
    for d in all.iter().filter(|d| differs(d)) {
        let mut items = vec![];
        let mut c = Canvas::default();
        for (side, (page, title)) in [(d.left, "Before"), (d.right, "After")].into_iter().enumerate() {
            let x = EDGE + side as f64 * (W / 2.0 - EDGE / 2.0);
            let (rw, rh) = (W / 2.0 - EDGE * 1.5, H - EDGE * 2.0 - 16.0);
            let label = page.map_or(format!("{title}: not in this version"), |p| {
                format!("{title}: page {}", p + 1)
            });
            c.line(
                &mut doc,
                &mut fonts,
                &label,
                Style::bold(true),
                10.0,
                ink,
                Matrix::translate(x, H - EDGE - 6.0),
            )?;
            let Some(p) = page.filter(|p| *p < sides[side].len()) else {
                continue;
            };
            let f = match made[side][p] {
                Some(f) => f,
                None => *made[side][p].insert(impose::as_form(&mut doc, sides[side][p])?),
            };
            let k = (rw / f.1).min(rh / f.2);
            let (px, py) = (x, EDGE + rh - f.2 * k);
            items.push(impose::Placed {
                form: f.0,
                m: Matrix::scale(k, k).then(Matrix::translate(px, py)),
                clip: None,
            });
            let _ = writeln!(c.ops, "0.7 G 0.4 w {px:.2} {py:.2} {:.2} {:.2} re S", f.1 * k, f.2 * k);
            let marks: Vec<Area> = d
                .changes
                .iter()
                .flat_map(|c| if side == 0 { &c.left } else { &c.right })
                .chain(&d.graphics)
                .copied()
                .collect();
            for a in marks {
                let _ = writeln!(
                    c.ops,
                    "0.85 0.35 0 RG 1 w {:.2} {:.2} {:.2} {:.2} re S",
                    px + (a.x as f64 - 1.5) * k,
                    py + (f.2 - a.bottom() as f64 - 1.5) * k,
                    (a.w as f64 + 3.0) * k,
                    (a.h as f64 + 3.0) * k
                );
            }
        }
        let s = impose::sheet(&mut doc, W, H, &items, "")?;
        c.place(&mut doc, s, false)?;
        out.push(s);
    }
    fonts.finish(&mut doc)?;
    doc.set_pages(&out)?;
    // Only the pages are shown: nothing that belongs to the compared files themselves travels along.
    let root = doc.root_id()?;
    let c = doc.dict_mut(root)?;
    for k in ["AcroForm", "Names", "Outlines", "Dests", "PageLabels"] {
        c.remove(k.as_bytes());
    }
    doc.warnings.clear();
    Ok(doc)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn changes_are_sorted_into_dates_numbers_and_words() {
        let k = |a: &str, b: &str, near: &[&str]| {
            kind(
                &a.split_whitespace().collect::<Vec<_>>(),
                &b.split_whitespace().collect::<Vec<_>>(),
                near,
            )
        };
        assert_eq!(k("12/03/2025", "13/03/2025", &[]), ChangeKind::Date);
        assert_eq!(k("3 March 2025", "4 April 2025", &[]), ChangeKind::Date);
        assert_eq!(k("12", "13", &["on", "March"]), ChangeKind::Date);
        assert_eq!(k("€1,200.50", "€1,300.50", &["Total"]), ChangeKind::Number);
        assert_eq!(k("12", "", &["Room"]), ChangeKind::Number);
        assert_eq!(k("red", "blue", &[]), ChangeKind::Text);
        assert_eq!(k("Room 12", "Hall 12", &[]), ChangeKind::Text);
    }
}
