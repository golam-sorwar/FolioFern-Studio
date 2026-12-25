//! Reading order, paragraphs, headings, lists and tables from positioned text.
use crate::{
    scene::{centre, inside, shared, Book, Look, Placed, Scene, Seg, Want},
    tables::{self, Grid},
};
use ff_core::{Area, OcrPage, Result};
use ff_pdf::{bidi, render::union};
use std::{collections::HashSet, rc::Rc};

#[derive(Debug, Clone, PartialEq, Default)]
pub struct Span {
    pub text: String,
    pub bold: bool,
    pub italic: bool,
    pub size: f32,
    pub font: String,
    /// `#rrggbb`, empty when unknown.
    pub colour: String,
    pub link: Option<String>,
    /// 1 for raised and -1 for lowered characters.
    pub shift: i8,
}
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Align {
    #[default]
    Left,
    Centre,
    Right,
    Both,
}
/// How a paragraph stands in its column.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Form {
    pub align: Align,
    /// Distance from the left edge of the column, and how much further the first line starts.
    pub indent: f32,
    pub first: f32,
    /// Places of the pieces after a tab, from the left edge of the page.
    pub tabs: Vec<f32>,
    /// Distance between baselines; 0 for a single line.
    pub pitch: f32,
    /// Clockwise degrees.
    pub turn: i32,
    /// Colour behind the text.
    pub fill: Option<String>,
}
#[derive(Debug, Clone)]
pub enum Block {
    Heading {
        level: u8,
        text: String,
        area: Area,
        size: f32,
        spans: Vec<Span>,
        form: Form,
    },
    Paragraph {
        spans: Vec<Span>,
        area: Area,
        size: f32,
        form: Form,
    },
    Item {
        ordered: bool,
        text: String,
        area: Area,
        size: f32,
        spans: Vec<Span>,
        /// As printed, for example `3.` or `b)`.
        marker: String,
        level: u8,
    },
    Table {
        rows: Vec<Vec<String>>,
        area: Area,
        size: f32,
        grid: Grid,
    },
    Picture {
        picture: Placed,
        /// A drawing that was turned into a picture.
        figure: bool,
    },
}
impl Block {
    pub fn area(&self) -> Area {
        match self {
            Self::Heading { area, .. }
            | Self::Paragraph { area, .. }
            | Self::Item { area, .. }
            | Self::Table { area, .. } => *area,
            Self::Picture { picture, .. } => picture.area,
        }
    }
    pub fn text(&self) -> String {
        match self {
            Self::Heading { text, .. } | Self::Item { text, .. } => text.clone(),
            Self::Paragraph { spans, .. } => spans.iter().map(|s| s.text.as_str()).collect(),
            Self::Table { rows, .. } => rows.iter().map(|r| r.join("\t")).collect::<Vec<_>>().join("\n"),
            Self::Picture { .. } => String::new(),
        }
    }
    pub fn spans(&self) -> &[Span] {
        match self {
            Self::Heading { spans, .. } | Self::Item { spans, .. } | Self::Paragraph { spans, .. } => spans,
            _ => &[],
        }
    }
}
/// Blocks that follow each other in the same columns.
#[derive(Debug, Clone, Default)]
pub struct Zone {
    /// Left and right edge of each column.
    pub columns: Vec<(f32, f32)>,
    /// Number of blocks in each column.
    pub counts: Vec<usize>,
}
#[derive(Debug, Clone, Default)]
pub struct PageLayout {
    pub width: f32,
    pub height: f32,
    pub blocks: Vec<Block>,
    pub zones: Vec<Zone>,
    /// Text exists only as a hidden recognition layer or not at all.
    pub scanned: bool,
    /// Text as it was painted, and the lines between it, for tables marked by hand.
    pub segs: Vec<Seg>,
    pub level: Vec<[f32; 3]>,
    pub upright: Vec<[f32; 3]>,
    /// Rectangles and lines, and areas that are only decoration.
    pub shapes: Vec<crate::scene::Drawn>,
    pub skipped: usize,
}

#[derive(Clone)]
struct Row {
    segs: Vec<Seg>,
    area: Area,
}

/// The text of every page, without its pictures.
pub fn pages(bytes: &[u8]) -> Result<Vec<PageLayout>> {
    let mut b = Book::open(bytes)?;
    let mut p = (0..b.len())
        .map(|i| Ok(arrange(b.scene(i, Want::TEXT)?)))
        .collect::<Result<Vec<_>>>()?;
    rank(&mut p);
    Ok(p)
}
/// Sizes of headings are compared over the whole document: the largest is the first level.
pub fn rank(p: &mut [PageLayout]) {
    let mut sizes: Vec<f32> = vec![];
    for b in p.iter().flat_map(|p| &p.blocks) {
        if let Block::Heading { size, .. } = b {
            sizes.push(*size);
        }
    }
    sizes.sort_by(|a, b| b.total_cmp(a));
    sizes.dedup_by(|a, b| (*a - *b).abs() < 0.6);
    for b in p.iter_mut().flat_map(|p| &mut p.blocks) {
        if let Block::Heading { size, level, .. } = b {
            let n = sizes.iter().filter(|s| **s > *size + 0.6).count();
            *level = n.min(2) as u8 + 1;
        }
    }
}

/// Puts what stands on a page into reading order.
pub fn arrange(mut s: Scene) -> PageLayout {
    // Colour behind the whole page says nothing about a single paragraph.
    s.fills.retain(|f| f.0.w * f.0.h < s.width * s.height * 0.7);
    let (mut turned, mut flat): (Vec<Seg>, Vec<Seg>) = s.segs.iter().cloned().partition(|x| x.turn != 0);
    let mut things: Vec<Block> = vec![];
    let ruled = tables::ruled(&s.level, &s.upright, &flat);
    let grids = tables::headed(ruled, &s.fills, &flat);
    if !grids.is_empty() {
        // Keep only words outside every table. A word inside was placed in a cell by `fill`;
        // a longer piece that crosses an edge keeps its remaining words as running text.
        let held = |a: &Area| {
            let (x, y) = centre(a);
            grids.iter().any(|g| inside(&g.area, x, y))
        };
        let mut left = vec![];
        for t in flat.drain(..) {
            if t.words.is_empty() {
                if !held(&t.area) {
                    left.push(t);
                }
                continue;
            }
            let words: Vec<(String, Area)> = t.words.iter().filter(|w| !held(&w.1)).cloned().collect();
            if words.len() == t.words.len() {
                left.push(t);
            } else if !words.is_empty() {
                let area = words.iter().skip(1).fold(words[0].1, |a, w| union(&a, &w.1));
                let text = words.iter().map(|w| w.0.as_str()).collect::<Vec<_>>().join(" ");
                left.push(Seg { area, text, words, ..t });
            }
        }
        flat = left;
    }
    for g in grids {
        things.push(table_block(g, &s.fills));
    }
    // A picture inside a table cell would need a place of its own there; it follows the table instead.
    for (list, figure) in [(s.pictures, false), (s.figures, true)] {
        things.extend(list.into_iter().map(|picture| Block::Picture { picture, figure }));
    }
    for (i, b) in things.iter().enumerate() {
        flat.push(Seg {
            text: "\u{FFFC}".into(),
            area: b.area(),
            size: 0.0,
            look: Rc::new(Look::default()),
            words: vec![],
            turn: 0,
            shift: 0,
            thing: Some(i),
            hidden: false,
        });
    }
    let mut out = PageLayout {
        width: s.width,
        height: s.height,
        scanned: s.scanned,
        segs: s.segs,
        level: s.level,
        upright: s.upright,
        shapes: s.shapes,
        skipped: s.skipped,
        ..Default::default()
    };
    let mut c = Composer {
        things: things.into_iter().map(Some).collect(),
        fills: &s.fills,
        out: &mut out,
    };
    if !flat.is_empty() {
        let whole = bounds(&flat);
        c.blocks(flat, (whole.x, whole.right()));
    }
    turned.sort_by(|a, b| a.area.y.total_cmp(&b.area.y));
    let extra: Vec<Block> = turned
        .into_iter()
        .map(|t| Block::Paragraph {
            area: t.area,
            size: t.size,
            form: Form {
                turn: t.turn,
                ..Default::default()
            },
            spans: vec![Span {
                text: t.text.trim().to_owned(),
                ..span(&t)
            }],
        })
        .collect();
    if !extra.is_empty() {
        c.zone(vec![(0.0, s.width)], vec![extra]);
    }
    out
}

/// Paragraphs, lists and tables of a recognised page.
pub fn recognised(p: &OcrPage) -> PageLayout {
    let mut segs: Vec<Seg> = vec![];
    let mut last = None;
    for w in &p.words {
        let a = w.area;
        // Lines that run from right to left stay whole, because pieces are put in order from the left.
        let whole = w.text.chars().any(|c| matches!(c, '\u{590}'..='\u{8FF}'));
        match segs.last_mut() {
            Some(s)
                if last.is_some_and(|(line, space, rtl): (u32, bool, bool)| {
                    let gap = a.x - s.area.right();
                    line == w.line && (rtl || whole || !space || gap > -a.h && gap < a.h * 1.4)
                }) =>
            {
                if last.is_some_and(|l| l.1) {
                    s.text.push(' ');
                    s.words.push((w.text.clone(), a));
                } else if let Some(l) = s.words.last_mut() {
                    l.0 += &w.text;
                    l.1 = union(&l.1, &a);
                }
                s.text += &w.text;
                s.area = union(&s.area, &a);
            }
            _ => segs.push(Seg {
                text: w.text.clone(),
                area: a,
                size: (a.h * 0.72).round().max(4.0),
                look: Rc::new(Look::default()),
                words: vec![(w.text.clone(), a)],
                turn: 0,
                shift: 0,
                thing: None,
                hidden: false,
            }),
        }
        last = Some((w.line, w.space, whole));
    }
    arrange(Scene {
        width: p.width,
        height: p.height,
        segs,
        scanned: true,
        ..Default::default()
    })
}

fn span(s: &Seg) -> Span {
    Span {
        text: s.text.clone(),
        bold: s.look.bold,
        italic: s.look.italic,
        size: s.size,
        font: s.look.font.clone(),
        colour: s.look.colour.clone(),
        link: s.look.link.clone(),
        shift: s.shift,
    }
}
/// A whole line in one look.
pub fn line_span(s: &Seg) -> Span {
    Span {
        text: s.text.trim().to_owned(),
        ..span(s)
    }
}
fn table_block(mut g: Grid, fills: &[(Area, String)]) -> Block {
    for c in &mut g.cells {
        let a = Area {
            x: g.xs[c.col],
            y: g.ys[c.row],
            w: g.xs[c.col + c.across] - g.xs[c.col],
            h: g.ys[c.row + c.down] - g.ys[c.row],
        };
        c.fill = cell_fill(&a, c.area.as_ref(), fills);
        readable(&mut c.spans, &c.fill);
    }
    let size = g.cells.iter().find_map(|c| c.spans.first()).map_or(11.0, |s| s.size);
    Block::Table {
        rows: g.table(),
        area: g.area,
        size,
        grid: g,
    }
}
/// The colour behind the text of a cell. A heading band may stand apart from the rows, so the
/// text's own place counts as well as the whole cell.
fn cell_fill(a: &Area, text: Option<&Area>, fills: &[(Area, String)]) -> Option<String> {
    let all = (a.w * a.h).max(0.1);
    let f = fills.iter().rev().find(|f| {
        shared(&f.0, a) > all * 0.7
            || text.is_some_and(|t| {
                let own = (t.w * t.h).max(0.1);
                shared(&f.0, t) > own * 0.5
            })
    })?;
    (!f.1.eq_ignore_ascii_case("#ffffff")).then(|| f.1.clone())
}
/// The colour painted behind most of an area. White paper does not count.
fn behind(a: &Area, fills: &[(Area, String)]) -> Option<String> {
    let all = (a.w * a.h).max(0.1);
    let f = fills.iter().rev().find(|f| shared(&f.0, a) > all * 0.7)?;
    (!f.1.eq_ignore_ascii_case("#ffffff")).then(|| f.1.clone())
}
/// Rows of a painted heading band put back at the top of the table under them.
fn prepend_rows(g: &mut Grid, rows: &[Row], fills: &[(Area, String)]) {
    let count = rows.len();
    if count == 0 || g.cols() == 0 {
        return;
    }
    let band_top = |r: &Row| {
        let all = (r.area.w * r.area.h).max(0.1);
        fills
            .iter()
            .rev()
            .filter(|f| !f.1.eq_ignore_ascii_case("#ffffff") && shared(&f.0, &r.area) > all * 0.5)
            .map(|f| f.0.y.min(r.area.y))
            .fold(r.area.y - 2.0, f32::min)
    };
    let mut ys = vec![band_top(&rows[0])];
    for w in rows.windows(2) {
        ys.push((w[0].area.bottom() + w[1].area.y) / 2.0);
    }
    for c in &mut g.cells {
        c.row += count;
    }
    let cols = g.cols();
    for row in 0..count {
        for col in 0..cols {
            g.cells.push(crate::tables::GridCell {
                row,
                col,
                down: 1,
                across: 1,
                ..Default::default()
            });
        }
    }
    g.ys.splice(0..0, ys);
    let words: Vec<Seg> = rows.iter().flat_map(|r| r.segs.clone()).collect();
    if let (Some(first_x), Some(last_x)) = (g.xs.first().copied(), g.xs.last().copied()) {
        let min_x = words.iter().map(|s| s.area.x).fold(first_x, f32::min);
        let max_x = words.iter().map(|s| s.area.right()).fold(last_x, f32::max);
        if min_x < first_x {
            g.xs[0] = min_x;
        }
        if max_x > last_x {
            let last = g.xs.len() - 1;
            g.xs[last] = max_x;
        }
    }
    g.area = Area {
        x: g.xs[0],
        y: g.ys[0],
        w: g.xs[g.xs.len() - 1] - g.xs[0],
        h: g.ys[g.ys.len() - 1] - g.ys[0],
    };
    g.fill(&words);
    g.wrap();
}
/// Light text that loses its dark background would vanish on white paper.
fn readable(spans: &mut [Span], fill: &Option<String>) {
    let bright = |c: &str| {
        let v = |i: usize| {
            c.get(i..i + 2)
                .and_then(|h| u32::from_str_radix(h, 16).ok())
                .unwrap_or(0)
        };
        v(1) * 3 + v(3) * 6 + v(5) > 2100
    };
    if fill.is_none() {
        spans
            .iter_mut()
            .filter(|s| bright(&s.colour))
            .for_each(|s| s.colour.clear());
    }
}

fn bounds(s: &[Seg]) -> Area {
    s.iter().skip(1).fold(s[0].area, |a, b| union(&a, &b.area))
}

fn rows(mut segs: Vec<Seg>) -> Vec<Row> {
    segs.sort_by(|a, b| a.area.y.total_cmp(&b.area.y));
    let mut out: Vec<Row> = vec![];
    for s in segs {
        let mid = s.area.y + s.area.h / 2.0;
        let same = |r: &Row| {
            let small = s.area.h < r.area.h * 0.8;
            let near = (s.area.y - r.area.y).abs() < r.area.h * if small { 0.8 } else { 0.5 };
            s.thing.is_none() && r.segs[0].thing.is_none() && mid > r.area.y && mid < r.area.bottom() && near
        };
        match out.iter_mut().rev().take(4).find(|r| same(r)) {
            Some(r) => {
                r.area = union(&r.area, &s.area);
                r.segs.push(s);
            }
            None => out.push(Row {
                area: s.area,
                segs: vec![s],
            }),
        }
    }
    for r in &mut out {
        r.segs.sort_by(|a, b| a.area.x.total_cmp(&b.area.x));
        in_reading_order(&mut r.segs);
        // Notes and exponents are smaller than the line and stand off its baseline.
        let main = r.segs.iter().map(|s| s.size).fold(0.0, f32::max);
        // The box of a letter reaches this far below its baseline. Recognised words have no baseline.
        let foot = |s: &Seg| s.area.bottom() - 0.22 * s.size;
        let base = r
            .segs
            .iter()
            .filter(|s| s.size > main * 0.9)
            .map(foot)
            .fold(0.0, f32::max);
        let known = |s: &Seg| s.thing.is_none() && !s.words.is_empty() && !s.look.font.is_empty();
        let only = r.segs.len() == 1;
        for s in r.segs.iter_mut().filter(|s| !only && s.size < main * 0.8 && known(s)) {
            let off = base - foot(s);
            s.shift = if off > main * 0.12 {
                1
            } else if off < -main * 0.05 {
                -1
            } else {
                0
            };
        }
        // Style changes inside a sentence arrive as separate pieces; join those set close together.
        let mut j: Vec<Seg> = vec![];
        for s in r.segs.drain(..) {
            match j.last_mut() {
                Some(l) if between(&l.area, &s.area) < s.size.max(l.size) * 0.45 && alike(l, &s) => {
                    if between(&l.area, &s.area) > s.size * 0.12 && !l.text.ends_with(' ') && !s.text.starts_with(' ') {
                        l.text.push(' ');
                    }
                    l.text += &s.text;
                    l.area = union(&l.area, &s.area);
                    l.words.extend(s.words);
                }
                _ => j.push(s),
            }
        }
        r.segs = j;
    }
    out
}
/// Room between two pieces of one line, whichever of them is read first.
fn between(a: &Area, b: &Area) -> f32 {
    (b.x - a.right()).max(a.x - b.right())
}
/// Pieces given from the left, in the order they are read.
fn in_reading_order(segs: &mut Vec<Seg>) {
    let texts: Vec<&str> = segs.iter().map(|s| s.text.trim()).collect();
    if !texts.iter().any(|t| t.chars().any(bidi::is_rtl)) {
        return;
    }
    let order = bidi::reading(&texts, bidi::reads_from_right(texts.iter().copied())).0;
    *segs = order.into_iter().map(|i| segs[i].clone()).collect();
}
fn alike(a: &Seg, b: &Seg) -> bool {
    a.look == b.look && a.shift == b.shift && a.thing.is_none() && b.thing.is_none()
}
/// Lines of text from the top, each with its pieces from the left. Pieces that touch are one, whatever their look.
pub fn lines(segs: Vec<Seg>) -> Vec<tables::Line> {
    rows(segs).into_iter().map(|r| cells(&r)).collect()
}
/// Pieces of a line that have a clear gap between them.
fn cells(r: &Row) -> Vec<Seg> {
    let mut j: Vec<Seg> = vec![];
    for s in &r.segs {
        match j.last_mut() {
            Some(l) if between(&l.area, &s.area) < s.size.max(l.size) * 0.45 => {
                l.text.push(' ');
                l.text += &s.text;
                l.area = union(&l.area, &s.area);
                l.words.extend(s.words.iter().cloned());
            }
            _ => j.push(s.clone()),
        }
    }
    // The pieces of a line are handed on from the left.
    j.sort_by(|a, b| a.area.x.total_cmp(&b.area.x));
    j
}
/// The text of a table cell, line by line.
pub fn cell_text(segs: Vec<Seg>) -> Vec<Span> {
    let mut spans = vec![];
    for r in rows(segs) {
        append(&mut spans, &r, &mut vec![]);
    }
    trim(&mut spans);
    spans
}
fn trim(v: &mut [Span]) {
    if let Some(f) = v.first_mut() {
        f.text = f.text.trim_start().to_owned();
    }
    if let Some(l) = v.last_mut() {
        l.text = l.text.trim_end().to_owned();
    }
}
/// Adds a line to a paragraph. A word divided at the end of a line becomes whole again.
fn append(spans: &mut Vec<Span>, r: &Row, tabs: &mut Vec<f32>) {
    let mut last: Option<&Seg> = None;
    for s in &r.segs {
        let mut t = s.text.clone();
        let lead = match (spans.last_mut(), last) {
            (Some(l), None) => {
                let divided = l.text.ends_with('-')
                    && l.text.chars().rev().nth(1).is_some_and(char::is_lowercase)
                    && t.trim_start().starts_with(char::is_lowercase);
                if divided {
                    l.text.pop();
                    t = t.trim_start().to_owned();
                }
                !divided && !l.text.ends_with(' ') && !t.starts_with(' ')
            }
            (Some(l), Some(p)) => {
                let gap = between(&p.area, &s.area);
                if gap > s.size.max(p.size) * 2.0 {
                    l.text = l.text.trim_end().to_owned() + "\t";
                    t = t.trim_start().to_owned();
                    tabs.push(if (r.area.right() - s.area.right()).abs() < 1.0 {
                        -s.area.right()
                    } else {
                        s.area.x
                    });
                }
                gap > s.size * 0.12 && !l.text.ends_with([' ', '\t']) && !t.starts_with(' ')
            }
            _ => false,
        };
        let one = span(s);
        match spans.last_mut() {
            Some(l) => {
                if lead {
                    l.text.push(' ');
                }
                let same = Span {
                    text: String::new(),
                    ..l.clone()
                } == Span {
                    text: String::new(),
                    ..one.clone()
                };
                if same {
                    l.text += &t;
                } else {
                    spans.push(Span { text: t, ..one });
                }
            }
            None => spans.push(Span { text: t, ..one }),
        }
        last = Some(s);
    }
}

/// Finds a vertical gutter separating columns of running text.
fn gutter(segs: &[Seg]) -> Option<f32> {
    let picture = segs.iter().any(|s| s.thing.is_some());
    if segs.len() < if picture { 4 } else { 8 } {
        return None;
    }
    let b = bounds(segs);
    let mut x = b.x + b.w * 0.2;
    while x < b.x + b.w * 0.8 {
        let (mut l, mut r, mut cross) = (vec![], vec![], false);
        for s in segs {
            if s.area.right() <= x - 3.0 {
                l.push(s)
            } else if s.area.x >= x + 3.0 {
                r.push(s)
            } else {
                cross = true;
                break;
            }
        }
        // A large picture or table fills its column as well as text does.
        let large = |v: &[&Seg]| v.iter().any(|s| s.thing.is_some() && s.area.h > b.h * 0.4);
        if !cross && (l.len() >= 4 || large(&l)) && (r.len() >= 4 || large(&r)) && !(large(&l) && large(&r)) {
            // Prose fills its column; table cells are short.
            let fill = |v: &[&Seg]| {
                let (a, z) = v
                    .iter()
                    .fold((f32::MAX, 0.0f32), |t, s| (t.0.min(s.area.x), t.1.max(s.area.right())));
                let mut full: Vec<(f32, f32)> = vec![];
                let letters: usize = v.iter().map(|s| s.text.chars().count()).sum();
                // Pieces of one line count together.
                let mut v = v.to_vec();
                v.sort_by(|a, b| a.area.y.total_cmp(&b.area.y));
                for s in v {
                    match full.last_mut().filter(|f| (f.0 - s.area.y).abs() < s.area.h * 0.5) {
                        Some(f) => f.1 += s.area.w,
                        None => full.push((s.area.y, s.area.w)),
                    }
                }
                full.len() >= 3
                    && letters >= full.len() * 18
                    && full.iter().filter(|f| f.1 > (z - a) * 0.6).count() * 2 >= full.len()
            };
            if (large(&l) || fill(&l)) && (large(&r) || fill(&r)) {
                return Some(x);
            }
        }
        x += 4.0;
    }
    None
}
fn columns(segs: Vec<Seg>, out: &mut Vec<Vec<Seg>>) {
    match gutter(&segs) {
        Some(x) => {
            let (l, r): (Vec<_>, Vec<_>) = segs.into_iter().partition(|s| s.area.x < x);
            columns(l, out);
            columns(r, out);
        }
        None => out.push(segs),
    }
}

struct Composer<'a> {
    things: Vec<Option<Block>>,
    fills: &'a [(Area, String)],
    out: &'a mut PageLayout,
}
impl Composer<'_> {
    fn zone(&mut self, columns: Vec<(f32, f32)>, blocks: Vec<Vec<Block>>) {
        if blocks.iter().all(Vec::is_empty) {
            return;
        }
        let counts: Vec<usize> = blocks.iter().map(Vec::len).collect();
        self.out.blocks.extend(blocks.into_iter().flatten());
        match self.out.zones.last_mut() {
            Some(z) if z.counts.len() == 1 && counts.len() == 1 => {
                z.counts[0] += counts[0];
                z.columns[0] = (z.columns[0].0.min(columns[0].0), z.columns[0].1.max(columns[0].1));
            }
            _ => self.out.zones.push(Zone { columns, counts }),
        }
    }
    /// Headings above and lines below columns run across them, so the longest stretch of lines that
    /// leaves a gutter free is taken out first, and the lines around it are looked at on their own.
    fn blocks(&mut self, segs: Vec<Seg>, edge: (f32, f32)) {
        if segs.is_empty() {
            return;
        }
        let all = rows(segs);
        let part = |a: usize, b: usize| -> Vec<Seg> { all[a..b].iter().flat_map(|r| r.segs.clone()).collect() };
        let wide = edge.1 - edge.0;
        let mut runs: Vec<(usize, usize)> = vec![];
        for k in 0..=60 {
            let x = edge.0 + wide * (0.2 + 0.01 * k as f32);
            let mut from = 0;
            for i in 0..=all.len() {
                let free = all
                    .get(i)
                    .is_some_and(|r| r.segs.iter().all(|s| s.area.right() <= x - 3.0 || s.area.x >= x + 3.0));
                if free {
                    continue;
                }
                // Lines above the second column belong to the text before the columns.
                let right = all[from..i].iter().flat_map(|r| &r.segs).filter(|s| s.area.x > x);
                let top = right.map(|s| s.area.y).fold(f32::MAX, f32::min);
                let lead = all[from..i].iter().take_while(|r| r.area.bottom() < top).count();
                let run = (from + lead, i);
                if run.1 - run.0 >= 4 && !runs.contains(&run) {
                    runs.push(run);
                }
                from = i + 1;
            }
        }
        runs.sort_by_key(|r| (std::cmp::Reverse(r.1 - r.0), r.0));
        for (a, b) in runs.into_iter().take(12) {
            let rest = part(a, b);
            if gutter(&rest).is_none() {
                continue;
            }
            self.blocks(part(0, a), edge);
            let mut cols = vec![];
            columns(rest, &mut cols);
            let edges: Vec<(f32, f32)> = cols
                .iter()
                .map(|c| {
                    let b = bounds(c);
                    (b.x, b.right())
                })
                .collect();
            let made = cols
                .into_iter()
                .zip(&edges)
                .map(|(c, e)| self.compose(rows(c), *e))
                .collect();
            self.zone(edges, made);
            self.blocks(part(b, all.len()), edge);
            return;
        }
        let v = self.compose(all, edge);
        self.zone(vec![edge], vec![v]);
    }

    fn compose(&mut self, rows: Vec<Row>, edge: (f32, f32)) -> Vec<Block> {
        let body = body_size(&rows);
        let right = edge.1;
        let (mut out, mut i): (Vec<Block>, usize) = (vec![], 0);
        while i < rows.len() {
            if let Some(t) = rows[i].segs[0].thing {
                out.extend(self.things[t].take());
                i += 1;
                continue;
            }
            if let Some((n, g, aside)) = table(&rows[i..]) {
                out.push(table_block(g, self.fills));
                if !aside.is_empty() {
                    out.extend(self.compose(aside, edge));
                }
                i += n;
                continue;
            }
            // A dark heading band above an unlined table can stand far enough off to be read
            // as a heading. Its words still belong to the table under it.
            let mut j = i;
            if let Some(fill) = behind(&rows[i].area, self.fills) {
                while j < rows.len() && j - i < 4 && behind(&rows[j].area, self.fills).as_deref() == Some(fill.as_str())
                {
                    j += 1;
                }
            }
            if j > i && j < rows.len() {
                if let Some((n, mut g, aside)) = table(&rows[j..]) {
                    prepend_rows(&mut g, &rows[i..j], self.fills);
                    i += j - i + n;
                    out.push(table_block(g, self.fills));
                    if !aside.is_empty() {
                        out.extend(self.compose(aside, edge));
                    }
                    continue;
                }
            }
            let r = &rows[i];
            let size = r.segs.iter().map(|s| s.size).fold(0.0, f32::max);
            let (mut spans, mut tabs) = (vec![], vec![]);
            append(&mut spans, r, &mut tabs);
            trim(&mut spans);
            let line: String = spans.iter().map(|s| s.text.as_str()).collect();
            let heading = line.len() < 160
                && line.chars().any(char::is_alphabetic)
                && (size > body * 1.15
                    || r.segs.iter().all(|s| s.look.bold) && line.len() < 80 && !line.ends_with(['.', ',', ';']))
                && bullet(&line, &r.segs[0]).is_none_or(|b| b.0 && size > body * 1.15);
            if heading {
                let level = if size > body * 1.7 {
                    1
                } else if size > body * 1.3 {
                    2
                } else {
                    3
                };
                let (mut area, first) = (r.area, i);
                i += 1;
                // A long heading runs over several lines set the same way.
                while let Some(n) = rows.get(i) {
                    let same = n.segs[0].thing.is_none()
                        && (n.segs[0].size - r.segs[0].size).abs() < 0.3
                        && n.segs.iter().all(|s| s.look == r.segs[0].look)
                        && size > body * 1.15
                        && n.area.y - area.bottom() < size * 0.35
                        && area.w > (right - edge.0) * 0.6;
                    if !same || i - first > 4 {
                        break;
                    }
                    append(&mut spans, n, &mut tabs);
                    area = union(&area, &n.area);
                    i += 1;
                }
                trim(&mut spans);
                let form = self.form(&rows[first..i], edge, tabs, area, &mut spans);
                out.push(Block::Heading {
                    level,
                    text: spans
                        .iter()
                        .map(|s| s.text.as_str())
                        .collect::<String>()
                        .replace('\t', " "),
                    area,
                    size,
                    spans,
                    form,
                });
                continue;
            }
            let b = if r.segs.len() == 1
                || r.segs[0].text.trim().chars().count() < 5
                || bullet(&line, &r.segs[0]).is_some_and(|b| !b.0)
            {
                bullet(&line, &r.segs[0])
            } else {
                None
            };
            let (mut area, mut last, first) = (r.area, r, i);
            i += 1;
            while let Some(n) = rows.get(i) {
                let gap = n.area.y - last.area.bottom();
                let text = n.segs[0].text.trim();
                let ended = last.area.right() < right - (right - area.x) * 0.25;
                let main = n.segs.iter().map(|s| s.size).fold(0.0, f32::max);
                let line = n.segs.iter().map(|s| s.text.as_str()).collect::<Vec<_>>().join(" ");
                if gap > size * 0.75
                    || n.segs[0].thing.is_some()
                    || (main - size).abs() > 0.6
                    || bullet(line.trim(), &n.segs[0]).is_some()
                    || table(&rows[i..]).is_some()
                    || ended && text.starts_with(|c: char| c.is_uppercase() || c.is_ascii_digit())
                    || !tabs.is_empty()
                    || b.is_none() && (n.area.x - area.x).abs() > size * 2.5 && !centred(&rows[first..=i])
                {
                    break;
                }
                append(&mut spans, n, &mut tabs);
                area = union(&area, &n.area);
                last = n;
                i += 1;
            }
            trim(&mut spans);
            out.push(match b {
                Some((ordered, marker)) => {
                    cut_front(&mut spans, marker.len());
                    readable(&mut spans, &None);
                    Block::Item {
                        ordered,
                        text: spans
                            .iter()
                            .map(|s| s.text.as_str())
                            .collect::<String>()
                            .replace('\t', " "),
                        area,
                        size,
                        spans,
                        marker,
                        level: 0,
                    }
                }
                None => {
                    let form = self.form(&rows[first..i], edge, tabs, area, &mut spans);
                    Block::Paragraph {
                        spans,
                        area,
                        size,
                        form,
                    }
                }
            });
        }
        levels(&mut out);
        out
    }

    fn form(&self, r: &[Row], edge: (f32, f32), tabs: Vec<f32>, area: Area, spans: &mut [Span]) -> Form {
        let wide = edge.1 - edge.0;
        let (l, t) = (area.x - edge.0, edge.1 - area.right());
        let flush = |f: fn(&Area) -> f32| {
            let v: Vec<f32> = r.iter().map(|r| f(&r.area)).collect();
            v.iter().fold(0.0f32, |m, x| m.max((x - v[0]).abs())) < 1.5
        };
        let align = if !tabs.is_empty() {
            Align::Left
        } else if centred(r) && r.len() > 1 && !flush(|a| a.x) || r.len() == 1 && (l - t).abs() < 3.0 && l > wide * 0.06
        {
            Align::Centre
        } else if t < 1.5 && l > wide * 0.35 && (r.len() == 1 || flush(|a| a.right())) {
            Align::Right
        } else if r.len() > 2 && {
            let ends = r[..r.len() - 1].iter().map(|r| r.area.right());
            ends.clone().fold(0.0, f32::max) - ends.fold(f32::MAX, f32::min) < 1.0
        } {
            Align::Both
        } else {
            Align::Left
        };
        let fill = behind(&area, self.fills);
        readable(spans, &fill);
        let rest = r[1..].iter().map(|r| r.area.x).fold(f32::MAX, f32::min);
        let quiet = matches!(align, Align::Centre | Align::Right);
        Form {
            align,
            indent: if quiet {
                0.0
            } else if r.len() > 1 {
                (rest - edge.0).max(0.0)
            } else {
                l.max(0.0)
            },
            first: if r.len() > 1 && !quiet { r[0].area.x - rest } else { 0.0 },
            tabs,
            pitch: if r.len() > 1 {
                (r[r.len() - 1].area.y - r[0].area.y) / (r.len() - 1) as f32
            } else {
                0.0
            },
            turn: 0,
            fill,
        }
    }
}
fn centred(r: &[Row]) -> bool {
    let mid = |r: &Row| r.area.x + r.area.w / 2.0;
    r.iter().all(|x| (mid(x) - mid(&r[0])).abs() < 2.0)
}
/// Removes a list marker from the front.
fn cut_front(spans: &mut Vec<Span>, mut n: usize) {
    while let Some(f) = spans.first_mut() {
        if f.text.len() > n {
            f.text = f.text.get(n..).unwrap_or("").trim_start().to_owned();
            if !f.text.is_empty() {
                return;
            }
            n = 0;
        } else {
            n -= f.text.len();
        }
        spans.remove(0);
    }
}
/// Items further to the right belong to the item above them.
fn levels(out: &mut [Block]) {
    let mut open: Vec<f32> = vec![];
    for b in out {
        match b {
            Block::Item { area, level, .. } => {
                while open.last().is_some_and(|x| area.x < x - 4.0) {
                    open.pop();
                }
                if open.last().is_none_or(|x| area.x > x + 4.0) {
                    open.push(area.x);
                }
                *level = (open.len() - 1).min(4) as u8;
            }
            Block::Paragraph { .. } if !open.is_empty() => {}
            _ => open.clear(),
        }
    }
}

fn body_size(rows: &[Row]) -> f32 {
    let mut m: Vec<(f32, usize)> = vec![];
    for s in rows.iter().flat_map(|r| &r.segs).filter(|s| s.thing.is_none()) {
        let k = (s.size * 2.0).round() / 2.0;
        match m.iter_mut().find(|x| x.0 == k) {
            Some(x) => x.1 += s.text.len(),
            None => m.push((k, s.text.len())),
        }
    }
    m.into_iter().max_by_key(|x| x.1).map_or(11.0, |x| x.0)
}
/// Whether a line starts a list item, and its marker as printed.
fn bullet(t: &str, first: &Seg) -> Option<(bool, String)> {
    let c = t.chars().next()?;
    let rest = &t[c.len_utf8()..];
    let spaced = rest.starts_with([' ', '\t']);
    if matches!(
        c,
        '•' | '◦' | '▪' | '●' | '○' | '■' | '‣' | '⁃' | '\u{F0B7}' | '\u{F0A7}' | '\u{F0D8}' | '\u{F0FC}'
    ) || matches!(c, '–' | '-' | '*') && spaced
        || c == 'o' && spaced && first.look.font.to_ascii_lowercase().contains("courier")
    {
        return Some((false, c.to_string()));
    }
    let inner = t.strip_prefix('(').unwrap_or(t);
    let end = inner.find(['.', ')'])?;
    let (n, after) = (&inner[..end], &inner[end + 1..]);
    let number = (1..=3).contains(&n.len()) && n.bytes().all(|b| b.is_ascii_digit());
    let letter = n.len() == 1 && n.as_bytes()[0].is_ascii_lowercase() && inner.as_bytes()[end] == b')';
    ((number || letter) && after.starts_with([' ', '\t'])).then(|| (true, t[..t.len() - after.len()].to_owned()))
}

/// Consecutive rows whose cells line up in at least two columns.
fn table(rows: &[Row]) -> Option<(usize, Grid, Vec<Row>)> {
    let starts = |s: &[Seg]| {
        s.len() >= 2
            && s[0].thing.is_none()
            && bullet(s[0].text.trim(), &s[0]).is_none()
            && !(s[0].text.trim().chars().count() < 2 && s.len() == 2)
            && !(s.len() == 2 && bullet(&format!("{} x", s[0].text.trim()), &s[0]).is_some())
    };
    let lead = cells(rows.first()?);
    // A page can begin with the last wrapped line of a row from the page before. It belongs to
    // the table under it when it sits under one of its columns.
    let mut prefix = false;
    if lead.len() < 2 {
        let next = rows.get(1).map(cells)?;
        let gap = rows[1].area.y - rows[0].area.bottom();
        let align = next
            .iter()
            .any(|s| lead[0].area.x < s.area.right() && lead[0].area.right() > s.area.x);
        if lead.len() != 1
            || lead[0].thing.is_some()
            || bullet(lead[0].text.trim(), &lead[0]).is_some()
            || !starts(&next)
            || gap > rows[1].area.h.max(rows[0].area.h) * 2.0
            || !align
        {
            return None;
        }
        prefix = true;
    }
    let base = if prefix { cells(rows.get(1)?) } else { lead.clone() };
    if !starts(&base) {
        return None;
    }
    let mut cols: Vec<(f32, f32)> = base.iter().map(|s| (s.area.x, s.area.right())).collect();
    let mut found = vec![lead];
    let mut accepted = vec![0];
    let skip = if prefix {
        found.push(base);
        accepted.push(1);
        2
    } else {
        1
    };
    let mut last_area = rows.get(skip - 1)?.area;
    let mut aside: Vec<(usize, Row)> = vec![];
    let outside = |segs: &[Seg], cols: &[(f32, f32)]| {
        let (l, r) = cols
            .iter()
            .fold((f32::MAX, f32::MIN), |(l, r), c| (l.min(c.0), r.max(c.1)));
        !segs.is_empty()
            && segs.iter().all(|s| s.thing.is_none())
            && (segs.iter().all(|s| s.area.right() < l - 2.0) || segs.iter().all(|s| s.area.x > r + 2.0))
    };
    let mut wide = 0;
    let mut tiered = false;
    for (i, r) in rows.iter().enumerate().skip(skip) {
        let gap = r.area.y - last_area.bottom();
        if gap > r.area.h * 2.2 || r.segs[0].thing.is_some() {
            break;
        }
        let segs = cells(r);
        // Words in the margin beside the table do not end it.
        if outside(&segs, &cols) {
            aside.push((i, r.clone()));
            continue;
        }
        // Every cell must fall under one known column, or open a new one in a clear gap. A cell may lie
        // across several columns when others in its row do not.
        let (mut hits, mut over) = (0, 0);
        let mut next = cols.clone();
        for s in &segs {
            let hit: Vec<usize> = (0..next.len())
                .filter(|i| s.area.x < next[*i].1 && s.area.right() > next[*i].0)
                .collect();
            match hit.as_slice() {
                [k] => {
                    hits += 1;
                    next[*k] = (next[*k].0.min(s.area.x), next[*k].1.max(s.area.right()));
                }
                [] => next.push((s.area.x, s.area.right())),
                _ => over += 1,
            }
        }
        let mut ahead = i + 1;
        while rows.get(ahead).is_some_and(|x| outside(&cells(x), &cols)) {
            ahead += 1;
        }
        let after = rows.get(ahead).is_some_and(|x| cells(x).len() > 1);
        // A heading over a group of columns: the columns below it become the real ones.
        let split = i <= 2 && segs.len() > found.iter().map(Vec::len).max().unwrap_or(0) && {
            let under = |c: &(f32, f32)| {
                segs.iter()
                    .filter(|s| s.area.x < c.1 + 1.0 && s.area.right() > c.0 - 1.0)
                    .count()
            };
            cols.iter().any(|c| under(c) > 1)
        };
        if split {
            cols = segs.iter().map(|s| (s.area.x, s.area.right())).collect();
            found.push(segs);
            accepted.push(i);
            last_area = r.area;
            wide += 1;
            continue;
        }
        // A heading in two tiers may have nothing of its second under anything of its first, as when one names
        // a group of columns and stands between them. The row after then lines up with both.
        let under = |row: &[Seg], of: &[Seg]| {
            row.iter()
                .filter(|s| {
                    of.iter()
                        .any(|o| s.area.x < o.area.right() && s.area.right() > o.area.x)
                })
                .count()
        };
        tiered |= i == 1
            && hits == 0
            && segs.len() > found[0].len()
            && rows.get(2).is_some_and(|x| {
                let next = cells(x);
                under(&next, &found[0]) > 0 && under(&next, &segs) > 1
            });
        let single = segs.len() < 2;
        let height = r.area.h.max(6.0);
        let later_column = single
            && segs.first().is_some_and(|s| {
                let (x, _) = centre(&s.area);
                cols.iter()
                    .position(|(l, r)| x >= *l - 1.0 && x <= *r + 1.0)
                    .is_some_and(|c| c > 0)
            });
        let span_row = over > 0 && segs.len() <= cols.len() && gap < height * 1.8;
        let one_line = single && gap < height * 2.0 && (hits > 0 || over > 0) && (after || later_column);
        if (over > 0 && !span_row) || (hits == 0 && over == 0 && !(tiered && i == 1)) || (single && !one_line) {
            break;
        }
        cols = next;
        found.push(segs);
        accepted.push(i);
        last_area = r.area;
    }
    while found.len() > 1 && found.last().is_some_and(|l| l.len() < 2) {
        let keep = found.last().is_some_and(|last| {
            let prev = &found[found.len() - 2];
            let (la, pa) = (bounds(last), bounds(prev));
            la.y - pa.bottom() < la.h.max(pa.h) * 2.0
                && last.first().is_some_and(|s| {
                    let (x, _) = centre(&s.area);
                    cols.iter()
                        .position(|(l, r)| x >= *l - 1.0 && x <= *r + 1.0)
                        .is_some_and(|c| c > 0)
                })
        });
        if keep {
            break;
        }
        found.pop();
        accepted.pop();
    }
    if found.len() < 2 + wide.min(1) {
        return None;
    }
    // The name over a group says nothing about where the columns are.
    let edges = tiered
        .then(|| tables::aligned(&found[1..], None, None))
        .flatten()
        .map(|g| g.xs[1..g.xs.len() - 1].to_vec());
    let g = tables::aligned(&found, edges.as_deref(), None).filter(|g| g.cols() > 1)?;
    let last = *accepted.last()?;
    let aside = aside.into_iter().filter(|(i, _)| *i < last).map(|(_, r)| r).collect();
    Some((last + 1, g, aside))
}
/// Lines printed on every page above or below the text.
#[derive(Default)]
pub struct Running {
    pub header: Vec<Block>,
    pub footer: Vec<Block>,
    /// Which blocks they are, as page and block number.
    pub skip: HashSet<(usize, usize)>,
    /// The first page has none.
    pub title: bool,
    /// Place of the page number in the text of each block, and how much it differs from the page count.
    pub numbers: Vec<Option<(usize, usize, i64)>>,
}
pub fn running(p: &[PageLayout]) -> Running {
    let mut out = Running::default();
    if p.len() < 2 {
        return out;
    }
    for top in [true, false] {
        // Text with its numbers taken out, and its place.
        type Spot = (String, i32);
        let mut seen: std::collections::BTreeMap<Spot, Vec<(usize, usize)>> = Default::default();
        for (n, l) in p.iter().enumerate() {
            let zone = l.height * 0.13;
            for (k, b) in l.blocks.iter().enumerate() {
                let a = b.area();
                let near = if top { a.bottom() < zone } else { a.y > l.height - zone };
                if !near || matches!(b, Block::Table { .. } | Block::Picture { .. }) {
                    continue;
                }
                let t: String = b
                    .text()
                    .chars()
                    .map(|c| if c.is_ascii_digit() { '#' } else { c })
                    .collect();
                let t = t.replace("##", "#").replace("##", "#");
                let y = if top { a.y } else { l.height - a.bottom() };
                seen.entry((t, (y / 6.0).round() as i32)).or_default().push((n, k));
            }
        }
        for at in seen.into_values() {
            let first = at[0].0;
            let all = first <= 1 && at.len() + first == p.len() && at.windows(2).all(|w| w[1].0 == w[0].0 + 1);
            if !all || at.len() < 2 {
                continue;
            }
            let one = &p[at[0].0].blocks[at[0].1];
            // Digits that count up with the pages.
            let texts: Vec<Vec<(usize, usize, i64)>> =
                at.iter().map(|(n, k)| counts(&p[*n].blocks[*k].text())).collect();
            let off = |k: usize| texts[0][k].2 - at[0].0 as i64;
            let same = |k: usize, f: &dyn Fn(i64, usize) -> bool| {
                texts
                    .iter()
                    .zip(&at)
                    .all(|(t, a)| t.get(k).is_some_and(|t| f(t.2, a.0)))
            };
            let page = (0..texts[0].len()).find(|k| same(*k, &|v, n| v - n as i64 == off(*k)));
            // Other digits must be the same everywhere, or the lines are not the same.
            if !(0..texts[0].len()).all(|k| Some(k) == page || same(k, &|v, _| v == texts[0][k].2)) {
                continue;
            }
            let number = page.map(|k| (texts[0][k].0, texts[0][k].1, off(k)));
            out.title |= first == 1;
            out.skip.extend(at.iter().copied());
            if top {
                out.header.push(one.clone());
                let n = out.header.len() - 1;
                out.numbers.insert(n, number);
            } else {
                out.footer.push(one.clone());
                out.numbers.push(number);
            }
        }
    }
    out
}
/// Whole numbers in a text with their places.
fn counts(t: &str) -> Vec<(usize, usize, i64)> {
    let (b, mut out, mut i) = (t.as_bytes(), vec![], 0);
    while i < b.len() {
        let from = i;
        while i < b.len() && b[i].is_ascii_digit() {
            i += 1;
        }
        if i > from {
            if let Ok(v) = t[from..i].parse() {
                out.push((from, i, v));
            }
        }
        i += 1;
    }
    out
}
