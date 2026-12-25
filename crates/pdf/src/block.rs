//! Finds paragraphs: which painted fragments form a row, and which rows belong together.
use crate::{
    font::family,
    geom::{Matrix, PageGeo},
    walk::{Contents, Shape, Show},
};
use ff_core::{FfError, FontUse, Result, Script, ShapeObject, TextAlign, TextBlock, TextSpan};
use std::rc::Rc;

/// One glyph, or a gap that reads as a space.
#[derive(Clone)]
pub struct Item {
    pub text: String,
    /// The operator that painted it, as an index into [`Contents::shows`].
    pub show: usize,
    /// None for a gap.
    pub code: Option<u32>,
    pub x: f64,
    /// Left edge on the page, which differs from `x` only in straightened rows.
    pub real: f64,
    pub advance: f64,
    pub under: Option<Rule>,
    pub strike: Option<Rule>,
    /// The words come from a tag that says what this glyph stands for, rather than from its own code.
    pub said: bool,
}
impl Item {
    pub fn space(&self) -> bool {
        !self.text.is_empty() && self.text.chars().all(char::is_whitespace)
    }
}
/// A line drawn under or through text, relative to the baseline.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Rule {
    pub y: f64,
    pub thick: f64,
    pub shape: usize,
}
/// Text on one baseline. Positions are in user space turned so that the baseline is horizontal.
#[derive(Clone)]
pub struct Row {
    pub items: Vec<Item>,
    pub y: f64,
    pub size: f64,
    pub shows: Vec<usize>,
    twin: bool,
}
impl Row {
    pub fn left(&self) -> f64 {
        self.items.first().map_or(0.0, |i| i.x)
    }
    pub fn right(&self) -> f64 {
        self.items.last().map_or(0.0, |i| i.x + i.advance)
    }
    fn wide_gap(&self) -> bool {
        let wide = |i: &Item| i.code.is_none() && i.advance > 1.6 * self.size;
        self.items.iter().any(wide) && !self.stretched()
    }
    /// Words set apart by exactly the same distance, as in a narrow justified line. Columns never are.
    fn stretched(&self) -> bool {
        even_gaps(&self.items, self.size).is_some_and(|g| g.1 > 1) && !digits(&self.items)
    }
    pub fn first_word(&self) -> f64 {
        let end = self.items.iter().find(|i| i.space()).map_or(self.right(), |i| i.x);
        end - self.left()
    }
    fn text(&self) -> String {
        self.items.iter().map(|i| i.text.as_str()).collect()
    }
    /// Starts with a symbol or number that marks a list entry.
    fn listed(&self) -> bool {
        let t = self.text();
        let mut w = t.split_whitespace();
        let (Some(a), Some(_)) = (w.next(), w.next()) else {
            return false;
        };
        matches!(
            a,
            "•" | "◦" | "▪" | "‣" | "●" | "○" | "■" | "–" | "—" | "-" | "*" | "\u{F0B7}"
        ) || a.len() <= 5
            && a.ends_with(['.', ')'])
            && a.trim_end_matches(['.', ')']).trim_start_matches('(').len() <= 3
            && (a.trim_end_matches(['.', ')']).chars().all(|c| c.is_ascii_digit())
                || a.chars().filter(|c| c.is_alphabetic()).count() == 1)
    }
}
pub struct Block {
    pub rows: Vec<Row>,
    /// The rows in reading order with distances in that order, for text that is not simply read from the left.
    flow: Option<Vec<Row>>,
    /// The paragraph starts at the right.
    pub rtl: bool,
    /// Direction of the baseline in user space, in radians.
    pub angle: f64,
    /// Operators from the page stream down to the stream that holds the text.
    pub home: Vec<usize>,
    pub align: TextAlign,
    pub left: f64,
    pub first: f64,
    pub right: f64,
    pub leading: f64,
    pub blocked: String,
    /// Where each box of a linked text begins, as row numbers; nothing for a plain paragraph.
    pub boxes: Vec<usize>,
    /// Rows that begin a paragraph of their own inside a linked text.
    breaks: Vec<usize>,
}

pub fn turn(angle: f64) -> Matrix {
    let (s, c) = angle.sin_cos();
    Matrix([c, s, -s, c, 0.0, 0.0])
}
pub fn em(s: &Show) -> f64 {
    s.size * s.matrix.0[2].hypot(s.matrix.0[3])
}

/// Swaps left and right for paragraphs that start at the right.
pub fn seen(a: TextAlign, rtl: bool) -> TextAlign {
    match a {
        TextAlign::Left if rtl => TextAlign::Right,
        TextAlign::Right if rtl => TextAlign::Left,
        a => a,
    }
}
/// A row in reading order, as if every character followed the one before it.
fn straighten(r: &Row, rtl: bool) -> Row {
    let texts: Vec<&str> = r.items.iter().map(|i| i.text.as_str()).collect();
    let (order, against) = crate::bidi::reading(&texts, rtl);
    let mut items: Vec<Item> = order.iter().map(|k| r.items[*k].clone()).collect();
    let mut boxes: Vec<[f64; 2]> = items.iter().map(|i| [i.x, i.x + i.advance]).collect();
    crate::bidi::mirror(&mut boxes, &against, rtl, false);
    for (i, b) in items.iter_mut().zip(boxes) {
        i.x = b[0];
        i.text = crate::bidi::plain(&i.text);
    }
    let back = |k: usize| against[k] != rtl;
    let inner = items
        .iter()
        .enumerate()
        .filter(|(k, _)| back(*k))
        .map(|(_, i)| i.text.as_str());
    if crate::bidi::brackets_by_look(inner) {
        for (_, i) in items.iter_mut().enumerate().filter(|(k, _)| back(*k)) {
            i.text = i.text.chars().map(|c| crate::bidi::mirrored(c).unwrap_or(c)).collect();
        }
    }
    Row { items, ..r.clone() }
}
/// Left edge, start of the first row and right edge.
fn edges(rows: &[Row], aligned: TextAlign) -> (f64, f64, f64) {
    let first = rows[0].left();
    let left = if rows.len() > 1 {
        rows[1..].iter().map(Row::left).fold(f64::MAX, f64::min)
    } else {
        first
    };
    let right = rows.iter().map(Row::right).fold(f64::MIN, f64::max);
    // Only text that reads from the start of the line has an indent.
    if matches!(aligned, TextAlign::Left | TextAlign::Justify) {
        (left, first, right)
    } else {
        (left.min(first), left.min(first), right)
    }
}

impl Block {
    /// The paragraph with straightened rows, if that makes a difference.
    pub fn straight(&self) -> Option<Block> {
        let rows = self.flow.clone()?;
        let align = seen(self.align, self.rtl);
        let (left, first, right) = edges(&rows, align);
        Some(Block {
            rows,
            flow: None,
            align,
            left,
            first,
            right,
            home: self.home.clone(),
            blocked: self.blocked.clone(),
            boxes: self.boxes.clone(),
            breaks: self.breaks.clone(),
            ..*self
        })
    }
    /// What stands between a row and the one before it when the text is read.
    pub fn joint(&self, rows: &[Row], k: usize) -> &'static str {
        if k == 0 {
            ""
        } else if self.breaks.contains(&k) {
            "\n"
        } else if joins_without_space(&rows[k - 1]) {
            ""
        } else {
            " "
        }
    }
    /// Where a part of the text stands, one box for each line, in user space. Offsets count UTF-16 units.
    pub fn areas(&self, from: usize, to: usize) -> Vec<[f64; 4]> {
        let rows = self.flow.as_ref().unwrap_or(&self.rows);
        let back = turn(self.angle);
        let (mut at, mut out) = (0, vec![]);
        for (k, r) in rows.iter().enumerate() {
            at += self.joint(rows, k).len();
            let mut b = [f64::MAX, r.y - 0.2 * r.size, f64::MIN, r.y + 0.8 * r.size];
            for i in &r.items {
                let n = i.text.encode_utf16().count();
                if at < to && at + n > from {
                    b[0] = b[0].min(i.real);
                    b[2] = b[2].max(i.real + i.advance);
                }
                at += n;
            }
            if b[0] < b[2] {
                out.push(back.bounds(b));
            }
        }
        out
    }
    pub fn size(&self) -> f64 {
        self.rows.iter().map(|r| r.size).fold(0.0, f64::max)
    }
    /// Text of each row joined the way it reads.
    pub fn text(&self) -> String {
        let mut t = String::new();
        let rows = self.flow.as_ref().unwrap_or(&self.rows);
        for (i, r) in rows.iter().enumerate() {
            t += self.joint(rows, i);
            t += &r.text();
        }
        t
    }
    /// Box in the turned frame: left, bottom, right, top.
    pub fn bounds(&self) -> [f64; 4] {
        let f = |g: fn(f64, f64) -> f64, s, v: fn(&Row) -> f64| self.rows.iter().map(v).fold(s, g);
        [
            f(f64::min, f64::MAX, Row::left),
            f(f64::min, f64::MAX, |r| r.y - 0.22 * r.size),
            f(f64::max, f64::MIN, Row::right),
            f(f64::max, f64::MIN, |r| r.y + 0.93 * r.size),
        ]
    }
    pub fn user_bounds(&self) -> [f64; 4] {
        turn(self.angle).bounds(self.bounds())
    }
}
fn digits(items: &[Item]) -> bool {
    items.iter().any(|i| i.text.chars().any(|c| c.is_ascii_digit()))
}
/// The distance between words and how many there are, when all are the same.
fn even_gaps(items: &[Item], size: f64) -> Option<(f64, usize)> {
    let (mut low, mut high, mut n) = (f64::MAX, 0.0f64, 0);
    let mut end = items.first()?.x;
    for i in items.iter().filter(|i| !i.space()) {
        let gap = i.x - end;
        if gap > 0.15 * size {
            (low, high, n) = (low.min(gap), high.max(gap), n + 1);
        }
        end = i.x + i.advance;
    }
    (n > 0 && high - low < 0.02 * size).then_some((high, n))
}
/// A word split over two rows keeps its hyphen and gains no space.
pub fn joins_without_space(r: &Row) -> bool {
    let n = r.items.len();
    n > 1 && r.items[n - 1].text == "-" && r.items[n - 2].text.chars().all(char::is_alphabetic)
        || r.items.last().is_some_and(|i| i.text == "\u{AD}")
}

struct Piece {
    items: Vec<Item>,
    y: f64,
    size: f64,
    angle: f64,
}
fn piece(k: usize, s: &Show) -> Option<Piece> {
    let m = s.matrix.0;
    let ux = m[0].hypot(m[1]);
    if s.glyphs.is_empty() || ux < 1e-9 || s.size.abs() < 1e-9 {
        return None;
    }
    let angle = m[1].atan2(m[0]);
    let (x0, y) = turn(-angle).apply(m[4], m[5]);
    let (size, up) = (em(s).abs(), if m[0] * m[3] - m[1] * m[2] < 0.0 { -1.0 } else { 1.0 });
    let mut items: Vec<Item> = vec![];
    // Text that reads from the right may have been painted in that order.
    let mut glyphs: Vec<&crate::walk::Glyph> = s.glyphs.iter().collect();
    let said = s.said.as_ref().map(|(_, t)| t.as_ref()).filter(|t| {
        // A lone bracket named the other way round is handled by reading direction.
        let one = s.glyphs.len() == 1
            && t.chars().count() == 1
            && t.chars().all(|c| crate::bidi::mirrored(c).is_some())
            && s.glyphs[0].text.chars().count() == 1
            && s.glyphs[0].text.chars().all(|c| crate::bidi::mirrored(c).is_some());
        !one
    });
    let tagged = said.is_some_and(|t| t.chars().any(crate::bidi::is_rtl));
    if tagged || s.glyphs.iter().any(|g| g.text.chars().any(crate::bidi::is_rtl)) {
        glyphs.sort_by(|a, b| a.x.total_cmp(&b.x));
    }
    // A tag describes the whole run. Put its words where reading begins, so straightening keeps them there.
    let holder = said.map(|t| {
        if crate::bidi::reads_from_right([t].into_iter()) {
            glyphs.len().saturating_sub(1)
        } else {
            0
        }
    });
    for (n, g) in glyphs.into_iter().enumerate() {
        let (text, exact) = match said {
            Some(t) if holder == Some(n) => (t.to_owned(), true),
            Some(_) => (String::new(), false),
            None if s.font.silent(g.code) => (String::new(), false),
            None => (g.text.clone(), false),
        };
        let i = Item {
            text,
            show: k,
            code: Some(g.code),
            x: x0 + g.x * ux,
            real: x0 + g.x * ux,
            advance: g.advance * ux,
            under: None,
            strike: None,
            said: exact,
        };
        fill_gap(&mut items, &i, size * s.stretch.abs());
        items.push(i);
    }
    Some(Piece {
        items,
        y: y + s.rise * up * m[2].hypot(m[3]),
        size,
        angle,
    })
}
fn fill_gap(items: &mut Vec<Item>, next: &Item, em: f64) {
    let Some(l) = items.last() else { return };
    let (x, gap) = (l.x + l.advance, next.x - l.x - l.advance);
    if gap > 0.18 * em && !l.space() && !next.space() {
        items.push(Item {
            text: " ".into(),
            show: l.show,
            code: None,
            x,
            real: x,
            advance: gap,
            under: None,
            strike: None,
            said: false,
        });
    }
}
fn same_angle(a: f64, b: f64) -> bool {
    let d = (a - b).rem_euclid(std::f64::consts::TAU);
    !(0.002..=std::f64::consts::TAU - 0.002).contains(&d)
}

/// Whether a drawn line separates two neighbouring boxes: upright between words, or level between rows.
fn walled(c: &Contents, gap: [f64; 4], angle: f64, upright: bool) -> bool {
    let t = turn(-angle);
    c.edges.iter().any(|e| {
        let q = t.bounds(*e);
        let (w, h) = (q[2] - q[0], q[3] - q[1]);
        if upright {
            h > w && q[0] > gap[0] - 0.5 && q[0] < gap[2] + 0.5 && q[1] < gap[1] + 1.0 && q[3] > gap[3] - 1.0
        } else {
            w > h && q[1] > gap[1] && q[1] < gap[3] && q[0] < gap[0] + 1.0 && q[2] > gap[2] - 1.0
        }
    })
}

struct Open {
    row: Row,
    angle: f64,
    home: Vec<usize>,
}
fn rows(c: &Contents) -> Vec<Open> {
    let mut out: Vec<Open> = vec![];
    for (k, s) in c.shows.iter().enumerate() {
        // Hidden recognition text belongs to the picture above it.
        if s.mode == 3 {
            continue;
        }
        let Some(p) = piece(k, s) else { continue };
        let home = &s.path[..s.path.len() - 1];
        let (x0, x1) = (p.items[0].x, p.items.last().map_or(0.0, |i| i.x + i.advance));
        let blank = p.items.iter().all(Item::space);
        let mut found = None;
        for (i, o) in out.iter().enumerate().rev().take(600) {
            let r = &o.row;
            let (big, small) = (r.size.max(p.size), r.size.min(p.size));
            let dy = p.y - r.y;
            if o.home != home || !same_angle(o.angle, p.angle) || dy.abs() > 0.7 * big {
                continue;
            }
            let level = dy.abs() < 0.04 * big && small > 0.45 * big;
            let raised = p.size < 0.85 * r.size && dy > -0.35 * r.size && dy < 0.65 * r.size;
            if !level && !raised {
                continue;
            }
            // The same words painted again for a shadow or false bold.
            if !blank && dy.abs() < 0.2 * big && x0 < r.right() - 0.1 * big {
                let at = r.items.iter().position(|i| (i.x - x0).abs() < 0.2 * big);
                if at.is_some_and(|a| r.items[a].text == p.items[0].text && !r.items[a].space()) {
                    found = Some((i, 2));
                    break;
                }
            }
            let near = if raised { 0.35 * r.size } else { 0.9 * big };
            let clip = c.shows[r.shows[0]].at.clip;
            let near = if clip != s.at.clip { near.min(0.6 * big) } else { near };
            // A justified line has the same wide space everywhere, also where its font changes.
            let end = r
                .items
                .iter()
                .rev()
                .find(|i| !i.space())
                .map_or(r.right(), |i| i.x + i.advance);
            let same = |g: Option<(f64, usize)>| g.is_some_and(|g| (g.0 - (x0 - end)).abs() < 0.02 * big);
            let even = level
                && x0 - end < 4.0 * big
                && (same(even_gaps(&p.items, big)) || same(even_gaps(&r.items, big)))
                && !digits(&p.items)
                && !digits(&r.items);
            let near = if even { 4.0 * big } else { near };
            let after = (-0.35 * small..near).contains(&(x0 - r.right()));
            let before = level && (-0.1 * small..near).contains(&(r.left() - x1));
            if !after && !before {
                continue;
            }
            let gap = [r.right().min(x1), r.y, x0.max(r.left()), r.y + 0.5 * big];
            if !walled(c, gap, o.angle, true) {
                found = Some((i, if after { 0 } else { 1 }));
                break;
            }
        }
        match found {
            Some((i, 0)) => {
                let r = &mut out[i].row;
                let mut it = p.items.into_iter();
                if let Some(first) = it.next() {
                    fill_gap(&mut r.items, &first, r.size);
                    r.items.push(first);
                }
                r.items.extend(it);
                r.shows.push(k);
            }
            Some((i, 1)) => {
                let r = &mut out[i].row;
                let mut items = p.items;
                fill_gap(&mut items, &r.items[0], r.size);
                items.append(&mut r.items);
                r.items = items;
                r.shows.push(k);
            }
            Some((i, _)) => {
                out[i].row.twin = true;
                out[i].row.shows.push(k);
            }
            None => out.push(Open {
                row: Row {
                    items: p.items,
                    y: p.y,
                    size: p.size,
                    shows: vec![k],
                    twin: false,
                },
                angle: p.angle,
                home: home.to_vec(),
            }),
        }
    }
    gather(c, &mut out);
    for o in &mut out {
        let r = &mut o.row;
        while r.items.last().is_some_and(Item::space) {
            r.items.pop();
        }
        let lead = r.items.iter().take_while(|i| i.space()).count();
        r.items.drain(..lead);
        r.shows.retain(|k| r.twin || r.items.iter().any(|i| i.show == *k));
        // The size most characters have.
        let mut n: Vec<(f64, usize)> = vec![];
        for i in &r.items {
            let e = em(&c.shows[i.show]).abs();
            match n.iter_mut().find(|x| (x.0 - e).abs() < 0.01 * e) {
                Some(x) => x.1 += 1,
                None => n.push((e, 1)),
            }
        }
        if let Some(b) = n.iter().max_by_key(|x| x.1) {
            r.size = b.0;
        }
    }
    out.retain(|o| !o.row.items.is_empty());
    out
}

/// Attaches thin drawn lines to the words they decorate.
fn decorate(c: &Contents, out: &mut [Open]) {
    // Most shapes are not thin lines at any angle the text has, so they are ruled out before looking at rows.
    let mut angles: Vec<f64> = out.iter().map(|o| o.angle).collect();
    angles.sort_by(f64::total_cmp);
    angles.dedup();
    let turns: Vec<Matrix> = angles.iter().map(|a| turn(-a)).collect();
    let thickest = 0.15 * out.iter().map(|o| o.row.size).fold(0.0, f64::max);
    for (k, s) in c.shapes.iter().enumerate() {
        if !s.simple || s.clips || s.lead == 0 || s.filled == s.stroked {
            continue;
        }
        let thin = |t: &Matrix| {
            let q = t.bounds(s.bounds);
            q[3] - q[1] < thickest
        };
        if !turns.iter().any(thin) {
            continue;
        }
        for o in out.iter_mut() {
            if s.path[..s.path.len() - 1] != o.home[..] {
                continue;
            }
            let b = turn(-o.angle).bounds(s.bounds);
            let r = &mut o.row;
            let thick = if s.stroked { s.width } else { b[3] - b[1] };
            let y = (b[1] + b[3]) / 2.0 - r.y;
            let flat = b[3] - b[1] < 0.15 * r.size && thick < 0.15 * r.size;
            let slack = 0.4 * r.size;
            if !flat || b[0] < r.left() - slack || b[2] > r.right() + slack || b[2] - b[0] < 0.2 * r.size {
                continue;
            }
            let under = (-0.32 * r.size..-0.01 * r.size).contains(&y);
            if !under && !(0.15 * r.size..0.45 * r.size).contains(&y) {
                continue;
            }
            let rule = Some(Rule { y, thick, shape: k });
            for i in r.items.iter_mut() {
                let mid = i.x + i.advance / 2.0;
                if mid > b[0] && mid < b[2] {
                    if under {
                        i.under = rule;
                    } else {
                        i.strike = rule;
                    }
                }
            }
            break;
        }
    }
}

/// Whether two rows could follow each other in one paragraph, by place, size and look.
/// Joins what stands on one baseline of writing that runs from the right. Some programs paint the spaces and marks
/// of a whole line apart from its words, so a part can stand in the gaps of another, or reach it only once the
/// parts between have been painted. Writing from the left is left alone: a later addition may sit in a gap there
/// on purpose.
fn gather(c: &Contents, out: &mut Vec<Open>) {
    const MOST: usize = 4096;
    let right = |r: &Row| r.items.iter().any(|i| i.text.chars().any(crate::bidi::is_rtl));
    if !out.iter().any(|o| right(&o.row)) {
        return;
    }
    let mut at: Vec<usize> = (0..out.len()).collect();
    at.sort_by(|a, b| {
        let (a, b) = (&out[*a], &out[*b]);
        a.home
            .cmp(&b.home)
            .then(a.angle.total_cmp(&b.angle))
            .then(a.row.y.total_cmp(&b.row.y))
    });
    let mut gone = vec![false; out.len()];
    let mut from = 0;
    while from < at.len() {
        let first = &out[at[from]];
        let mut to = from + 1;
        while to < at.len() {
            let o = &out[at[to]];
            if o.home != first.home
                || !same_angle(o.angle, first.angle)
                || o.row.y - first.row.y > 0.04 * first.row.size
            {
                break;
            }
            to += 1;
        }
        let line = &mut at[from..to];
        from = to;
        if line.len() < 2 || !line.iter().any(|i| right(&out[*i].row)) {
            continue;
        }
        line.sort_by(|a, b| out[*a].row.left().total_cmp(&out[*b].row.left()));
        let mut into = line[0];
        for &next in line.iter().skip(1) {
            let (a, b) = (&out[into].row, &out[next].row);
            let (big, small) = (a.size.max(b.size), a.size.min(b.size));
            let gap = b.left() - a.right();
            let inked = |r: &Row| {
                let v = r.items.iter().filter(|i| !i.space());
                v.map(|i| (i.x, i.x + i.advance)).collect()
            };
            let joins = !a.twin
                && !b.twin
                && a.items.len() + b.items.len() <= MOST
                && small > 0.45 * big
                && gap < 0.9 * big
                && (gap > -0.35 * small || crate::walk::fit_between(inked(a), inked(b)))
                && !walled(
                    c,
                    [a.right().min(b.right()), a.y, b.left(), a.y + 0.5 * big],
                    out[into].angle,
                    true,
                );
            if !joins {
                into = next;
                continue;
            }
            // The row keeps the place of whichever part was painted first.
            let (keep, take) = (into.min(next), into.max(next));
            let mut all = std::mem::take(&mut out[keep].row.items);
            all.append(&mut out[take].row.items);
            all.retain(|i| i.code.is_some());
            all.sort_by(|a, b| a.x.total_cmp(&b.x));
            let size = out[keep].row.size.max(out[take].row.size);
            for i in all {
                fill_gap(&mut out[keep].row.items, &i, size);
                out[keep].row.items.push(i);
            }
            let shows = std::mem::take(&mut out[take].row.shows);
            out[keep].row.shows.extend(shows);
            out[keep].row.size = size;
            gone[take] = true;
            into = keep;
        }
    }
    let mut gone = gone.into_iter();
    out.retain(|_| !gone.next().unwrap_or(false));
}

fn follows(c: &Contents, chain: &[Row], r: &Row, angle: f64) -> bool {
    let Some(l) = chain.last() else { return false };
    let (big, lead) = (l.size.max(r.size), l.y - r.y);
    if (l.size - r.size).abs() > 0.12 * big || !(0.8 * big..2.05 * big).contains(&lead) {
        return false;
    }
    if l.wide_gap() || r.wide_gap() || l.right() < r.left() || r.right() < l.left() {
        return false;
    }
    // A single enlarged word widens the distance around its own line only.
    let tall = |q: &Row| q.items.iter().any(|i| em(&c.shows[i.show]) > 1.1 * q.size);
    let uneven = tall(l) || tall(r) || chain.len() > 1 && tall(&chain[chain.len() - 2]);
    if chain.len() > 1 && !uneven && (chain[chain.len() - 2].y - l.y - lead).abs() > 0.1 * big {
        return false;
    }
    // A table line between the rows, not an underline: it runs past both ends of the text.
    let (l0, r0) = (l.left().min(r.left()), l.right().max(r.right()));
    if walled(c, [l0, r.y + 0.6 * big, r0, l.y - 0.02 * big], angle, false) {
        return false;
    }
    let near = |a: f64, b: f64| (a - b).abs() < 0.35 * big;
    let left = if chain.len() > 1 { chain[1].left() } else { l.left() };
    let level = if chain.len() == 1 {
        r.left() < l.left() + 0.35 * big && r.left() > l.left() - 4.5 * big
            || l.listed() && r.left() > l.left() && r.left() < l.left() + 4.0 * big
    } else {
        near(r.left(), left)
    };
    let mid = near((r.left() + r.right()) / 2.0, (l.left() + l.right()) / 2.0);
    if !(level || mid || near(r.right(), l.right())) {
        return false;
    }
    if r.listed() && (r.left() < left - 0.3 * big || near(r.left(), l.left()) && (l.listed() || chain[0].listed())) {
        return false;
    }
    // A change of font exactly at the break usually separates a heading from its text.
    let look = |i: &Item| {
        let s = &c.shows[i.show];
        (family(&s.font.name), s.font.style.bold, s.at.fill.clone())
    };
    let (end, start) = (l.items.last().map(look), r.items.first().map(look));
    end == start || r.items.iter().any(|i| Some(look(i)) == end) || l.items.iter().any(|i| Some(look(i)) == start)
}

/// Cuts a run of rows where a row ended early although the next word would have fitted.
fn split(chain: Vec<Row>) -> Vec<Vec<Row>> {
    let (mut left, mut right) = (f64::MAX, f64::MIN);
    for r in &chain {
        left = left.min(r.left());
        right = right.max(r.right());
    }
    let mut out: Vec<Vec<Row>> = vec![];
    for r in chain {
        let fits = out.last().and_then(|p| p.last()).is_some_and(|l| {
            let word = r.first_word() + 0.25 * r.size;
            let centred = ((l.left() + l.right()) - (left + right)).abs() < 0.7 * r.size && l.left() > left + r.size;
            if centred {
                l.right() - l.left() + word < right - left - 0.3 * r.size
            } else {
                word < right - l.right() - 0.3 * r.size
            }
        });
        match out.last_mut() {
            Some(p) if !fits => p.push(r),
            _ => out.push(vec![r]),
        }
    }
    out
}

fn align(rows: &[Row], page: [f64; 2]) -> TextAlign {
    let n = rows.len();
    let e = rows[0].size;
    let spread = |v: Vec<f64>| {
        v.iter().copied().fold(f64::MIN, f64::max) - v.iter().copied().fold(f64::MAX, f64::min) < 0.12 * e
    };
    if n == 1 {
        let (l, r) = (rows[0].left(), rows[0].right());
        let centred = (l + r - page[0] - page[1]).abs() < 0.3 * e && l - page[0] > 0.2 * (page[1] - page[0]);
        return if centred { TextAlign::Centre } else { TextAlign::Left };
    }
    let lefts = spread(rows[1..].iter().map(Row::left).collect());
    let left = lefts
        && (n > 2 || (rows[0].left() - rows[1].left()).abs() < 0.12 * e || {
            // Two rows with an indented start still read from the left.
            (rows[0].left() + rows[0].right() - rows[1].left() - rows[1].right()).abs() > 0.3 * e
        });
    let right = spread(rows[..n - 1].iter().map(Row::right).collect());
    if left {
        let spaces = |r: &Row| {
            let v: Vec<f64> = r
                .items
                .iter()
                .enumerate()
                .filter(|(k, i)| i.space() && *k > 0)
                .map(|(k, i)| r.items.get(k + 1).map_or(i.advance, |b| b.x - i.x))
                .collect();
            (!v.is_empty()).then(|| v.iter().sum::<f64>() / v.len() as f64)
        };
        let w: Vec<f64> = rows.iter().filter_map(spaces).collect();
        let uneven = w.iter().any(|a| (a - w[0]).abs() > 0.02 * e);
        return if right && uneven {
            TextAlign::Justify
        } else {
            TextAlign::Left
        };
    }
    if spread(rows.iter().map(Row::right).collect()) {
        return TextAlign::Right;
    }
    if spread(rows.iter().map(|r| (r.left() + r.right()) / 2.0).collect()) {
        return TextAlign::Centre;
    }
    TextAlign::Left
}

/// Every paragraph on a page, in painting order.
pub fn blocks(c: &Contents, geo: &PageGeo) -> Vec<Block> {
    let mut open = rows(c);
    decorate(c, &mut open);
    struct Chain {
        rows: Vec<Row>,
        angle: f64,
        home: Vec<usize>,
    }
    let mut chains: Vec<Chain> = vec![];
    for o in open {
        let at = chains
            .iter()
            .enumerate()
            .rev()
            .take(400)
            .filter(|(_, h)| h.home == o.home && same_angle(h.angle, o.angle) && follows(c, &h.rows, &o.row, h.angle))
            .min_by(|a, b| {
                let d = |h: &Chain| h.rows.last().map_or(f64::MAX, |l| l.y - o.row.y);
                d(a.1).total_cmp(&d(b.1))
            })
            .map(|x| x.0);
        // A line set further from the one above than from this one starts the paragraph instead of ending one.
        let start = at.is_none().then(|| {
            chains.iter().rposition(|h| {
                let n = h.rows.len();
                n > 1
                    && h.home == o.home
                    && same_angle(h.angle, o.angle)
                    && h.rows[n - 2].y - h.rows[n - 1].y > h.rows[n - 1].y - o.row.y
                    && follows(c, &h.rows[n - 1..], &o.row, h.angle)
            })
        });
        if let Some(l) = start.flatten().and_then(|i| chains[i].rows.pop()) {
            chains.push(Chain {
                rows: vec![l, o.row],
                angle: o.angle,
                home: o.home,
            });
            continue;
        }
        match at {
            Some(i) => chains[i].rows.push(o.row),
            None => chains.push(Chain {
                rows: vec![o.row],
                angle: o.angle,
                home: o.home,
            }),
        }
    }
    let mut out = vec![];
    for h in chains {
        let page = turn(-h.angle).bounds(geo.crop);
        let texts = || h.rows.iter().flat_map(|r| r.items.iter().map(|i| i.text.as_str()));
        let mixed = texts().flat_map(str::chars).any(crate::bidi::is_rtl);
        let rtl = mixed && crate::bidi::reads_from_right(texts());
        let parts: Vec<(Vec<Row>, Option<Vec<Row>>)> = if mixed {
            let mut real = h.rows.iter();
            split(h.rows.iter().map(|r| straighten(r, rtl)).collect())
                .into_iter()
                .map(|flow| (real.by_ref().take(flow.len()).cloned().collect(), Some(flow)))
                .collect()
        } else {
            split(h.rows).into_iter().map(|r| (r, None)).collect()
        };
        for (rows, flow) in parts {
            let n = rows.len();
            let sides = if rtl { [-page[2], -page[0]] } else { [page[0], page[2]] };
            let aligned = seen(align(flow.as_ref().unwrap_or(&rows), sides), rtl);
            let (left, first, right) = edges(&rows, aligned);
            let mut blocked = String::new();
            for r in &rows {
                if r.twin {
                    blocked = "the text is drawn several times for effect".into();
                }
                for i in &r.items {
                    let s = &c.shows[i.show];
                    if !s.font.blocked.is_empty() {
                        blocked = s.font.blocked.clone();
                    } else if s.mode >= 4 {
                        blocked = "the text is used as a clipping shape".into();
                    } else if s.size < 0.0 || s.stretch <= 0.0 {
                        blocked = "the text is mirrored".into();
                    }
                }
            }
            out.push(Block {
                angle: h.angle,
                home: h.home.clone(),
                align: aligned,
                left,
                first,
                right,
                rtl,
                flow,
                leading: if n > 1 {
                    (rows[0].y - rows[n - 1].y) / (n - 1) as f64
                } else {
                    1.2 * rows[0].size
                },
                rows,
                blocked,
                boxes: vec![],
                breaks: vec![],
            });
        }
    }
    out
}

/// Direction of a paragraph in degrees, clockwise as displayed.
pub fn angle(b: &Block, geo: &PageGeo) -> f32 {
    let down = geo.to_display().0;
    let (x, y) = (b.angle.cos(), b.angle.sin());
    let a = (down[1] * x + down[3] * y)
        .atan2(down[0] * x + down[2] * y)
        .to_degrees();
    if a.abs() < 0.05 {
        0.0
    } else {
        a as f32
    }
}
/// A distance in text space as points along the line.
fn across(s: &Show, v: f64, geo: &PageGeo) -> f32 {
    let m = s.matrix.0;
    ((v * s.stretch * m[0].hypot(m[1]) * geo.unit * 100.0).round() / 100.0) as f32
}
/// Whether text stands above or below the baseline of its row.
pub fn script(r: &Row, s: &Show, angle: f64) -> Script {
    let m = s.matrix.0;
    let y = turn(-angle).apply(m[4], m[5]).1 + s.rise * m[2].hypot(m[3]) - r.y;
    if em(s).abs() > 0.88 * r.size || y.abs() < 0.04 * r.size {
        Script::Normal
    } else if y > 0.0 {
        Script::Raised
    } else {
        Script::Lowered
    }
}

pub fn describe(c: &Contents, geo: &PageGeo) -> Vec<TextBlock> {
    blocks(c, geo)
        .iter()
        .enumerate()
        .map(|(index, b)| describe_one(c, geo, index, b))
        .collect()
}
/// Paragraphs that are read as one text, in the order given.
pub fn describe_linked(c: &Contents, geo: &PageGeo, which: &[usize]) -> Result<TextBlock> {
    let b = link(&blocks(c, geo), which)?;
    Ok(TextBlock {
        linked: which[1..].to_vec(),
        ..describe_one(c, geo, which[0], &b)
    })
}
/// Several paragraphs as one, whose text flows from each box to the next.
pub fn link(all: &[Block], which: &[usize]) -> Result<Block> {
    let gone = || FfError::invalid("the text has changed; choose it again");
    let parts: Vec<&Block> = which
        .iter()
        .map(|k| all.get(*k).ok_or_else(gone))
        .collect::<Result<_>>()?;
    let first = *parts.first().ok_or_else(gone)?;
    if let Some(b) = parts.iter().find(|b| !b.blocked.is_empty()) {
        return Err(FfError::edit(b.blocked.clone()));
    }
    if which.iter().enumerate().any(|(i, k)| which[..i].contains(k)) {
        return Err(gone());
    }
    let same = |b: &&Block| same_angle(b.angle, first.angle) && b.home == first.home && b.rtl == first.rtl;
    if !parts.iter().all(same) {
        return Err(FfError::edit(
            "these texts have different directions or belong to different groups",
        ));
    }
    let (mut rows, mut flow, mut boxes, mut breaks) = (vec![], vec![], vec![], vec![]);
    for (n, b) in parts.iter().enumerate() {
        if n > 0 {
            // Text that stopped early ended a paragraph there.
            let (p, last) = (parts[n - 1], &parts[n - 1].rows[parts[n - 1].rows.len() - 1]);
            let room = p.bounds()[2] - p.bounds()[0] - (last.right() - last.left());
            if p.rows.len() > 1 && b.rows[0].first_word() + 0.6 * last.size < room {
                breaks.push(rows.len());
            }
        }
        boxes.push(rows.len());
        rows.extend(b.rows.iter().cloned());
        flow.extend(b.flow.as_ref().unwrap_or(&b.rows).iter().cloned());
    }
    Ok(Block {
        flow: parts.iter().any(|b| b.flow.is_some()).then_some(flow),
        rows,
        boxes,
        breaks,
        home: first.home.clone(),
        blocked: String::new(),
        ..*first
    })
}
fn describe_one(c: &Contents, geo: &PageGeo, index: usize, b: &Block) -> TextBlock {
    let mut spans: Vec<TextSpan> = vec![];
    let mut at = 0;
    let rows = b.flow.as_ref().unwrap_or(&b.rows);
    for (k, r) in rows.iter().enumerate() {
        if !b.joint(rows, k).is_empty() {
            at += 1;
            if let Some(l) = spans.last_mut() {
                l.to = at;
            }
        }
        for i in &r.items {
            let s = &c.shows[i.show];
            let n = i.text.encode_utf16().count();
            let t = TextSpan {
                from: at,
                to: at + n,
                font: s.font.name.clone(),
                size: ((em(s).abs() * geo.unit * 100.0).round() / 100.0) as f32,
                colour: s.at.fill.to_string(),
                bold: s.font.style.bold,
                italic: s.font.style.italic,
                underline: i.under.is_some(),
                strike: i.strike.is_some(),
                spacing: across(s, s.char_space, geo),
                words: if s.font.is_wide() {
                    0.0
                } else {
                    across(s, s.word_space, geo)
                },
                stretch: (s.stretch * 1000.0).round() as f32 / 10.0,
                script: script(r, s, b.angle),
            };
            at += n;
            match spans.last_mut() {
                Some(l)
                    if (TextSpan {
                        from: t.from,
                        to: t.to,
                        ..l.clone()
                    }) == t =>
                {
                    l.to = t.to
                }
                _ => spans.push(t),
            }
        }
    }
    TextBlock {
        index,
        text: b.text(),
        area: geo.user_to_area(b.user_bounds()),
        lines: b.rows.len(),
        align: b.align,
        leading: (b.leading * geo.unit) as f32,
        indent: (b.straight().map_or(b.first - b.left, |s| s.first - s.left) * geo.unit) as f32,
        angle: angle(b, geo),
        fonts: {
            let mut v: Vec<FontUse> = vec![];
            for i in b.rows.iter().flat_map(|r| &r.items) {
                let f = &c.shows[i.show].font;
                if !v.iter().any(|u| u.name == f.name && u.embedded == f.embedded) {
                    v.push(FontUse {
                        name: f.name.clone(),
                        embedded: f.embedded,
                        subset: f.subset,
                    });
                }
            }
            v
        },
        spans,
        blocked: b.blocked.clone(),
        linked: vec![],
    }
}

/// Pages with more drawn parts than this are illustrations; their parts are not offered one by one.
const MOST_SHAPES: usize = 1500;
pub fn shapes(c: &Contents, geo: &PageGeo) -> Vec<ShapeObject> {
    let visible = |s: &Shape| {
        let b = s.at.clip.map_or(s.bounds, |k| {
            [
                s.bounds[0].max(k[0]),
                s.bounds[1].max(k[1]),
                s.bounds[2].min(k[2]),
                s.bounds[3].min(k[3]),
            ]
        });
        b[2] >= b[0]
            && b[3] >= b[1]
            && b[2] > geo.crop[0]
            && b[0] < geo.crop[2]
            && b[3] > geo.crop[1]
            && b[1] < geo.crop[3]
    };
    if c.shapes.len() > MOST_SHAPES {
        return vec![];
    }
    let shown = |on: bool, h: &Rc<str>| on.then(|| h.to_string());
    c.shapes
        .iter()
        .enumerate()
        .filter(|(_, s)| s.lead > 0 && !s.clips && visible(s))
        .map(|(index, s)| {
            let p = if s.stroked { s.width / 2.0 } else { 0.0 };
            let b = s.bounds;
            ShapeObject {
                index,
                area: geo.user_to_area([b[0] - p, b[1] - p, b[2] + p, b[3] + p]),
                fill: shown(s.filled, &s.at.fill),
                stroke: shown(s.stroked, &s.at.stroke),
                width: (s.width * geo.unit) as f32,
            }
        })
        .collect()
}
