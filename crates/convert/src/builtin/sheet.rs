//! Tables of a workbook on paper: which cells go on which page, and how each one looks.
use super::{
    flow::{side, Block, Press},
    ink::{oblong, Fill, Ink, Look, Op, Page, Rule, Target},
    lines::{Align, Edge, Para, Piece},
    numbers,
};
use ff_core::{FfError, Result};
use ff_pdf::geom::Matrix;
use std::{collections::BTreeMap, rc::Rc};

const MOST_PAGES: usize = 20_000;
const PAD: f64 = 2.0;
/// First row, first column, last row, last column.
pub type Area = [usize; 4];

#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub enum Side {
    /// Numbers to the right, text to the left.
    #[default]
    Kind,
    Is(Align),
    /// In the middle of this cell and the empty ones behind it.
    Across,
    /// Repeated until the cell is full.
    Repeat,
}
#[derive(Debug, Clone, PartialEq)]
pub struct Format {
    pub look: Rc<Look>,
    pub side: Side,
    /// 0 at the top, 1 at the bottom.
    pub valign: f64,
    pub wrap: bool,
    pub shrink: bool,
    pub indent: f64,
    /// Degrees against the clock; 255 for letters below each other.
    pub turn: i32,
    pub fill: Option<Fill>,
    /// Top, right, bottom, left.
    pub edges: [Option<Edge>; 4],
    /// Falling and rising line across the cell.
    pub cross: [Option<Edge>; 2],
}
impl Default for Format {
    fn default() -> Self {
        Self {
            look: Rc::new(Look::default()),
            side: Side::Kind,
            valign: 1.0,
            wrap: false,
            shrink: false,
            indent: 0.0,
            turn: 0,
            fill: None,
            edges: [None; 4],
            cross: [None; 2],
        }
    }
}
#[derive(Debug, Clone, Default)]
pub enum Value {
    #[default]
    None,
    Text,
    /// A number; those without a format of their own may be shortened.
    Number(f64, bool),
    /// Yes or no, or an error.
    Other,
}
/// The name of a cell, such as B7, from its row and column counted from zero.
pub fn cell_name(row: usize, col: usize) -> String {
    let (mut letters, mut n) = (vec![], col + 1);
    while n > 0 {
        letters.push(b'A' + ((n - 1) % 26) as u8);
        n = (n - 1) / 26;
    }
    letters.reverse();
    format!("{}{}", String::from_utf8_lossy(&letters), row + 1)
}
#[derive(Debug, Clone, Default)]
pub struct Cell {
    pub format: Rc<Format>,
    pub text: Vec<(String, Rc<Look>)>,
    pub value: Value,
    /// A letter that fills the room, and the place it stands at.
    pub fill: Option<(usize, char)>,
    /// Share of the cell that a bar behind the number covers.
    pub bar: Option<(f64, Fill)>,
    pub link: Option<Rc<Target>>,
}
#[derive(Debug, Clone)]
pub struct Sheet {
    pub cells: BTreeMap<(usize, usize), Cell>,
    /// Widths and heights that differ from the usual; zero for hidden ones.
    pub cols: BTreeMap<usize, f64>,
    pub rows: BTreeMap<usize, f64>,
    pub width: f64,
    pub height: f64,
    pub merged: Vec<Area>,
    /// Cells to print. Empty for all.
    pub areas: Vec<Area>,
    pub title_rows: Option<(usize, usize)>,
    pub title_cols: Option<(usize, usize)>,
    pub paper: (f64, f64),
    pub margin: [f64; 4],
    pub header: f64,
    pub footer: f64,
    pub scale: f64,
    /// Most pages across and down; zero for any number.
    pub fit: Option<(usize, usize)>,
    /// Rows and columns that start a page.
    pub row_breaks: Vec<usize>,
    pub col_breaks: Vec<usize>,
    pub grid: bool,
    pub centre: [bool; 2],
    pub across_first: bool,
    pub rtl: bool,
    /// Headers and footers with their codes, for ordinary, first and even pages.
    pub heads: [[Option<String>; 2]; 3],
    pub first_number: Option<i64>,
    pub name: String,
    pub look: Rc<Look>,
    /// Pictures and shapes: left, top, right, bottom.
    pub drawings: Vec<([f64; 4], Vec<Op>)>,
    pub lefts: Vec<f64>,
    pub tops: Vec<f64>,
}
impl Default for Sheet {
    fn default() -> Self {
        Self {
            cells: BTreeMap::new(),
            cols: BTreeMap::new(),
            rows: BTreeMap::new(),
            width: 48.0,
            height: 15.0,
            merged: vec![],
            areas: vec![],
            title_rows: None,
            title_cols: None,
            paper: (595.28, 841.89),
            margin: [54.0, 50.4, 54.0, 50.4],
            header: 21.6,
            footer: 21.6,
            scale: 1.0,
            fit: None,
            row_breaks: vec![],
            col_breaks: vec![],
            grid: false,
            centre: [false; 2],
            across_first: false,
            rtl: false,
            heads: Default::default(),
            first_number: None,
            name: String::new(),
            look: Rc::new(Look::default()),
            drawings: vec![],
            lefts: vec![],
            tops: vec![],
        }
    }
}

/// Cells of one page, with repeated rows and columns in front.
struct Slice {
    rows: (usize, usize),
    cols: (usize, usize),
    scale: f64,
    titles: [Option<(usize, usize)>; 2],
}

impl Cell {
    fn words(&self) -> bool {
        self.text.iter().any(|t| !t.0.is_empty())
    }
}
impl Sheet {
    pub fn col(&self, c: usize) -> f64 {
        self.cols.get(&c).copied().unwrap_or(self.width)
    }
    fn row(&self, r: usize) -> f64 {
        self.rows.get(&r).copied().unwrap_or(self.height)
    }
    pub fn left(&self, c: usize) -> f64 {
        let n = self.lefts.len();
        self.lefts.get(c).copied().unwrap_or_else(|| {
            self.lefts.last().copied().unwrap_or(0.0) + (n.max(1) - 1..c).map(|c| self.col(c)).sum::<f64>()
        })
    }
    pub fn top(&self, r: usize) -> f64 {
        let n = self.tops.len();
        self.tops.get(r).copied().unwrap_or_else(|| {
            self.tops.last().copied().unwrap_or(0.0) + (n.max(1) - 1..r).map(|r| self.row(r)).sum::<f64>()
        })
    }
    fn end(&self) -> (usize, usize) {
        let mut e = (0, 0);
        for (at, c) in &self.cells {
            let f = &c.format;
            if c.words() || f.fill.is_some() || f.edges.iter().chain(&f.cross).any(Option::is_some) {
                e = (e.0.max(at.0 + 1), e.1.max(at.1 + 1));
            }
        }
        for m in &self.merged {
            if self.cells.get(&(m[0], m[1])).is_some_and(Cell::words) {
                e = (e.0.max(m[2] + 1), e.1.max(m[3] + 1));
            }
        }
        e
    }
    /// Works out the height of rows that have none, and where everything starts.
    pub fn measure(&mut self, ink: &mut Ink) -> Result<()> {
        let (rows, cols) = self.end();
        self.lefts = vec![0.0];
        for c in 0..cols {
            self.lefts.push(self.lefts[c] + self.col(c));
        }
        let mut high: BTreeMap<usize, f64> = BTreeMap::new();
        let joined: std::collections::HashMap<(usize, usize), Area> =
            self.merged.iter().rev().map(|m| ((m[0], m[1]), *m)).collect();
        for (at, c) in &self.cells {
            if self.rows.contains_key(&at.0) || !c.words() || joined.get(at).is_some_and(|m| m[2] != m[0]) {
                continue;
            }
            let span = joined.get(at).map_or(at.1, |m| m[3]);
            let w = (self.left(span + 1) - self.left(at.1) - 2.0 * PAD - c.format.indent).max(4.0);
            let block = [Block::Para(Rc::new(c.para(Align::Start, !c.format.wrap)))];
            let mut press = Press::new(ink);
            let h = match c.format.turn {
                0 => press.boxed(&block, w)?.1,
                255 => c.text.iter().map(|t| t.0.chars().count() as f64 * t.1.size * 1.2).sum(),
                a => {
                    let (s, k) = (a as f64).to_radians().sin_cos();
                    let wide = press.extent(&block)?.1;
                    wide * s.abs() + press.boxed(&block, wide + 1.0)?.1 * k.abs()
                }
            };
            let e = high.entry(at.0).or_insert(self.height);
            *e = e.max((h + 0.8).min(409.0));
        }
        self.rows.extend(high);
        self.tops = Vec::with_capacity(rows + 1);
        self.tops.push(0.0);
        for r in 0..rows {
            self.tops.push(self.tops[r] + self.row(r));
        }
        Ok(())
    }

    fn slices(&self) -> Result<Vec<Slice>> {
        let mut areas = self.areas.clone();
        if areas.is_empty() {
            let (mut r, mut c) = self.end();
            let right = self.drawings.iter().map(|d| d.0[2]).fold(0.0, f64::max);
            let low = self.drawings.iter().map(|d| d.0[3]).fold(0.0, f64::max);
            while self.left(c) < right && c < 16_384 {
                c += 1;
            }
            while self.top(r) < low && r < 1_048_576 {
                r += 1;
            }
            if r == 0 || c == 0 {
                return Ok(vec![]);
            }
            areas.push([0, 0, r - 1, c - 1]);
        }
        let mut out = vec![];
        for a in areas {
            let room = (
                (self.paper.0 - self.margin[1] - self.margin[3]).max(36.0),
                (self.paper.1 - self.margin[0] - self.margin[2]).max(36.0),
            );
            // Rows and columns at the front of the area are not repeated on its first page.
            let title = |t: Option<(usize, usize)>, size: &dyn Fn(usize) -> f64| {
                t.map(|t| (t, (t.0..=t.1).take(5000).map(size).sum::<f64>()))
            };
            let tr = title(self.title_rows, &|r| self.row(r));
            let tc = title(self.title_cols, &|c| self.col(c));
            let wide = self.left(a[3] + 1) - self.left(a[1]) + tc.filter(|t| t.0 .0 < a[1]).map_or(0.0, |t| t.1);
            let high = self.top(a[2] + 1) - self.top(a[0]) + tr.filter(|t| t.0 .0 < a[0]).map_or(0.0, |t| t.1);
            let split = |s: f64| {
                let c = self.divide((a[1], a[3]), room.0 / s, &self.col_breaks, tc, &|c| self.col(c));
                let r = self.divide((a[0], a[2]), room.1 / s, &self.row_breaks, tr, &|r| self.row(r));
                (c, r)
            };
            let mut s = self.scale;
            if let Some((x, y)) = self.fit {
                s = 1.0;
                if x == 1 && wide > 0.0 {
                    s = f64::min(s, room.0 / wide);
                }
                if y == 1 && high > 0.0 {
                    s = f64::min(s, room.1 / high);
                }
                // Rows and columns stay whole, so a little less may be needed.
                while s > 0.1 && (x > 0 && split(s).0.len() > x || y > 0 && split(s).1.len() > y) {
                    s *= 0.98;
                }
            }
            let s = s.clamp(0.1, 4.0);
            let (cols, rows) = split(s);
            if cols.len() * rows.len() + out.len() > MOST_PAGES {
                return Err(FfError::invalid(
                    "the sheets would fill more than 20,000 pages; choose the cells to print",
                ));
            }
            let mut one = |rows: (usize, usize), cols: (usize, usize)| {
                out.push(Slice {
                    rows,
                    cols,
                    scale: s,
                    titles: [
                        self.title_rows
                            .filter(|t| t.0 < rows.0)
                            .map(|t| (t.0, t.1.min(rows.0 - 1))),
                        self.title_cols
                            .filter(|t| t.0 < cols.0)
                            .map(|t| (t.0, t.1.min(cols.0 - 1))),
                    ],
                });
            };
            if self.across_first {
                rows.iter().for_each(|r| cols.iter().for_each(|c| one(*r, *c)));
            } else {
                cols.iter().for_each(|c| rows.iter().for_each(|r| one(*r, *c)));
            }
        }
        let some = |s: &Slice| {
            let area = [
                self.left(s.cols.0),
                self.top(s.rows.0),
                self.left(s.cols.1 + 1),
                self.top(s.rows.1 + 1),
            ];
            self.drawings
                .iter()
                .any(|d| d.0[0] < area[2] && d.0[2] > area[0] && d.0[1] < area[3] && d.0[3] > area[1])
                || (s.rows.0..=s.rows.1).any(|r| {
                    let from = self.cells.range((r, 0)..(r, s.cols.0)).next_back();
                    let over = from.is_some_and(|(at, c)| {
                        c.words()
                            && matches!(c.value, Value::Text)
                            && !c.format.wrap
                            && self.reach(at.0, at.1, c) > area[0]
                    });
                    over || self.cells.range((r, s.cols.0)..=(r, s.cols.1)).any(|(_, c)| {
                        c.words() || c.format.fill.is_some() || c.format.edges.iter().any(Option::is_some)
                    })
                })
        };
        out.retain(some);
        Ok(out)
    }
    /// A rough right end of text that runs over empty cells.
    fn reach(&self, _r: usize, c: usize, cell: &Cell) -> f64 {
        let w: f64 = cell
            .text
            .iter()
            .map(|t| t.0.chars().count() as f64 * t.1.size * 0.5)
            .sum();
        self.left(c) + w
    }
    /// Groups of rows or columns that fit on a page.
    fn divide(
        &self,
        (from, to): (usize, usize),
        room: f64,
        breaks: &[usize],
        title: Option<((usize, usize), f64)>,
        size: &dyn Fn(usize) -> f64,
    ) -> Vec<(usize, usize)> {
        let (mut out, mut start, mut used) = (vec![], from, 0.0);
        let front = |start: usize| {
            title
                .filter(|t| t.0 .0 < start && t.1 < room * 0.75)
                .map_or(0.0, |t| t.1)
        };
        used += front(from);
        for i in from..=to {
            let s = size(i);
            let asked = i > start && breaks.binary_search(&i).is_ok();
            if i > start && s > 0.0 && (used + s > room + 0.01 || asked) || asked {
                out.push((start, i - 1));
                start = i;
                used = front(i);
            }
            used += s;
        }
        out.push((start, to));
        out
    }

    fn draw(&self, ink: &mut Ink, s: &Slice) -> Result<Vec<Op>> {
        let bands = |title: Option<(usize, usize)>, own: (usize, usize), at: &dyn Fn(usize) -> f64| {
            // Each band: its first and last, and how far it is moved on the page.
            let mut v = vec![];
            let mut x = 0.0;
            for b in title.into_iter().chain([own]) {
                v.push((b, x - at(b.0)));
                x += at(b.1 + 1) - at(b.0);
            }
            (v, x)
        };
        let (down, high) = bands(s.titles[0], s.rows, &|r| self.top(r));
        let (across, wide) = bands(s.titles[1], s.cols, &|c| self.left(c));
        let mut out = vec![];
        for (rows, dy) in &down {
            for (cols, dx) in &across {
                let area = [
                    self.left(cols.0),
                    self.top(rows.0),
                    self.left(cols.1 + 1),
                    self.top(rows.1 + 1),
                ];
                let ops = self.region(ink, *rows, *cols, area)?;
                let clip = oblong(
                    area[0] - 1.0,
                    area[1] - 1.0,
                    area[2] - area[0] + 2.0,
                    area[3] - area[1] + 2.0,
                );
                let m = if self.rtl {
                    // Columns run from the right; each part was already drawn mirrored.
                    Matrix::translate(wide - (area[2] + dx) - area[0], *dy)
                } else {
                    Matrix::translate(*dx, *dy)
                };
                out.push(Op::Group {
                    m,
                    clip: Some(clip),
                    ops,
                });
            }
        }
        let room = (
            self.paper.0 - self.margin[1] - self.margin[3],
            self.paper.1 - self.margin[0] - self.margin[2],
        );
        let k = s.scale;
        let x = if self.centre[0] {
            ((room.0 - wide * k) / 2.0).max(0.0)
        } else if self.rtl {
            (room.0 - wide * k).max(0.0)
        } else {
            0.0
        };
        let y = if self.centre[1] {
            ((room.1 - high * k) / 2.0).max(0.0)
        } else {
            0.0
        };
        Ok(vec![Op::Group {
            m: Matrix::scale(k, k).then(Matrix::translate(self.margin[3] + x, self.margin[0] + y)),
            clip: None,
            ops: out,
        }])
    }
    fn region(&self, ink: &mut Ink, rows: (usize, usize), cols: (usize, usize), area: [f64; 4]) -> Result<Vec<Op>> {
        // In a sheet read from the right, a box is mirrored inside the area.
        let flip = |b: [f64; 4]| {
            if self.rtl {
                [area[0] + area[2] - b[2], b[1], area[0] + area[2] - b[0], b[3]]
            } else {
                b
            }
        };
        let place = |a: Area| flip([self.left(a[1]), self.top(a[0]), self.left(a[3] + 1), self.top(a[2] + 1)]);
        let (mut backs, mut texts, mut edges, mut links) = (vec![], vec![], vec![], vec![]);
        if self.grid {
            let e = Edge {
                width: 0.25,
                colour: [190; 3],
                rule: Rule::Single,
                gap: 0.0,
            };
            for r in rows.0..=rows.1 + 1 {
                side(&mut backs, &e, area[0], self.top(r), area[2], self.top(r));
            }
            for c in cols.0..=cols.1 + 1 {
                let b = flip([self.left(c), 0.0, self.left(c), 0.0]);
                side(&mut backs, &e, b[0], area[1], b[0], area[3]);
            }
        }
        let near: Vec<&Area> = self
            .merged
            .iter()
            .filter(|m| m[0] <= rows.1 && m[2] >= rows.0 && m[1] <= cols.1 && m[3] >= cols.0)
            .collect();
        for r in rows.0..=rows.1 {
            if self.row(r) <= 0.0 {
                continue;
            }
            let before = self.cells.range((r, 0)..(r, cols.0)).next_back();
            let before = before.filter(|(_, c)| matches!(c.value, Value::Text) && !c.format.wrap);
            for (&(r, c), cell) in before.into_iter().chain(self.cells.range((r, cols.0)..=(r, cols.1))) {
                let joined = near
                    .iter()
                    .find(|m| (m[0]..=m[2]).contains(&r) && (m[1]..=m[3]).contains(&c));
                let own = place([r, c, r, c]);
                if own[2] - own[0] > 0.0 && c >= cols.0 {
                    let f = &cell.format;
                    let inside = |i: usize| match joined {
                        Some(m) => [r > m[0], c < m[3], r < m[2], c > m[1]][i],
                        None => false,
                    };
                    let [l, t, rt, b] = own;
                    let left = [l, t, l, b];
                    let right = [rt, t, rt, b];
                    let (first, last) = if self.rtl { (right, left) } else { (left, right) };
                    for (i, p) in [[l, t, rt, t], last, [l, b, rt, b], first].into_iter().enumerate() {
                        if let Some(e) = f.edges[i].filter(|_| !inside(i)) {
                            side(&mut edges, &e, p[0], p[1], p[2], p[3]);
                        }
                    }
                }
                if let Some(m) = joined {
                    if (m[0], m[1]) != (r, c) {
                        continue;
                    }
                }
                let b = joined.map_or(own, |m| place(**m));
                self.cell(
                    ink,
                    r,
                    c,
                    cell,
                    b,
                    joined.is_some(),
                    [&mut backs, &mut texts, &mut edges, &mut links],
                )?;
            }
        }
        // A joined cell that began on an earlier page goes on here.
        for m in near.iter().filter(|m| m[0] < rows.0 || m[1] < cols.0) {
            if let Some(cell) = self.cells.get(&(m[0], m[1])) {
                self.cell(
                    ink,
                    m[0],
                    m[1],
                    cell,
                    place(**m),
                    true,
                    [&mut backs, &mut texts, &mut edges, &mut links],
                )?;
            }
        }
        for (b, ops) in &self.drawings {
            if b[0] < area[2] && b[2] > area[0] && b[1] < area[3] && b[3] > area[1] {
                let to = flip(*b);
                edges.push(Op::moved(to[0], to[1], ops.clone()));
            }
        }
        backs.append(&mut texts);
        backs.append(&mut edges);
        backs.append(&mut links);
        Ok(backs)
    }
    #[allow(clippy::too_many_arguments)]
    fn cell(
        &self,
        ink: &mut Ink,
        r: usize,
        c: usize,
        cell: &Cell,
        [l, t, right, b]: [f64; 4],
        joined: bool,
        [backs, texts, edges, links]: [&mut Vec<Op>; 4],
    ) -> Result<()> {
        let (w, h) = (right - l, b - t);
        if w <= 0.0 || h <= 0.0 {
            return Ok(());
        }
        let f = &cell.format;
        let mut paint = |x: f64, w: f64, fill: &Fill| {
            let fill = match fill {
                Fill::Shade {
                    stops, angle, alpha, ..
                } => Fill::Shade {
                    stops: stops.clone(),
                    angle: *angle,
                    area: [x, t, w, h],
                    alpha: *alpha,
                },
                f => f.clone(),
            };
            backs.push(Op::Path {
                path: oblong(x, t, w, h),
                fill: Some(fill),
                stroke: None,
            });
        };
        if let Some(x) = &f.fill {
            paint(l, w, x);
        }
        if let Some((share, x)) = &cell.bar {
            paint(l + 1.0, (w - 2.0).max(0.0) * share.clamp(0.0, 1.0), x);
        }
        for (i, (y0, y1)) in [(t, b), (b, t)].into_iter().enumerate() {
            if let Some(e) = &f.cross[i] {
                side(edges, e, l, y0, right, y1);
            }
        }
        if let Some(to) = &cell.link {
            links.push(Op::Link {
                area: [l, t, w, h],
                to: (**to).clone(),
                tag: 0,
            });
        }
        if !cell.words() {
            return Ok(());
        }
        let number = matches!(cell.value, Value::Number(..));
        let align = match f.side {
            Side::Is(a) => a,
            Side::Across => Align::Centre,
            Side::Repeat => Align::Start,
            Side::Kind => match cell.value {
                Value::Number(..) => Align::End,
                Value::Other => Align::Centre,
                _ if self.rtl => Align::End,
                _ => Align::Start,
            },
        };
        let room = (w - 2.0 * PAD - f.indent).max(1.0);
        let pad = if align == Align::End { PAD } else { PAD + f.indent };
        let wrap = f.wrap || matches!(f.side, Side::Is(Align::Justify | Align::Spread));
        if f.turn != 0 {
            texts.push(self.turned(ink, cell, [l, t, right, b], align)?);
            return Ok(());
        }
        let para = cell.para(align, !wrap);
        let mut block = [Block::Para(Rc::new(para))];
        let mut press = Press::new(ink);
        let (mut x, mut width, mut squeeze) = (l + pad, room, 1.0);
        let mut clip = [l, right];
        let own = press.extent(&block)?.1;
        if f.shrink && !wrap && own > room {
            squeeze = room / own;
        } else if number && own > w - 1.0 && !wrap {
            // Half a number would mislead, so it is shortened or replaced by marks.
            let look = cell.text[0].1.clone();
            let text = match cell.value {
                Value::Number(v, true) => {
                    let mut shorter = None;
                    for n in (1..11).rev() {
                        let s = numbers::general(v, n);
                        if press.ink.width(&s, &look)? <= room {
                            shorter = Some(s);
                            break;
                        }
                    }
                    shorter
                }
                _ => None,
            };
            let text = match text {
                Some(t) => t,
                None => {
                    let one = press.ink.width("#", &look)?.max(0.5);
                    "#".repeat(((room / one) as usize).clamp(1, 300))
                }
            };
            block = [Block::Para(Rc::new(Para {
                pieces: vec![Piece::Text(text, look)],
                align,
                single: true,
                ..Default::default()
            }))];
        } else if let Some((at, ch)) = cell.fill.filter(|_| !wrap && own < room) {
            let look = cell.text[0].1.clone();
            let one = press.ink.width(&ch.to_string(), &look)?.max(0.5);
            let n = (((room - own) / one) as usize).min(500);
            let mut t: Vec<char> = cell.text.iter().flat_map(|t| t.0.chars()).collect();
            let at = at.min(t.len());
            t.splice(at..at, std::iter::repeat_n(ch, n));
            block = [Block::Para(Rc::new(Para {
                pieces: vec![Piece::Text(t.into_iter().collect(), look)],
                align,
                single: true,
                ..Default::default()
            }))];
        } else if f.side == Side::Repeat && own > 0.0 && own < room {
            let n = ((room / own) as usize).min(500);
            let p = cell.para(align, true);
            let pieces = std::iter::repeat_n(p.pieces.clone(), n).flatten().collect();
            block = [Block::Para(Rc::new(Para { pieces, ..p }))];
        } else if !wrap && !joined && matches!(cell.value, Value::Text) && (own > room || f.side == Side::Across) {
            // Text runs over the empty cells beside it.
            let empty = |k: usize| {
                !self.cells.get(&(r, k)).is_some_and(Cell::words)
                    && !self
                        .merged
                        .iter()
                        .any(|m| (m[0]..=m[2]).contains(&r) && (m[1]..=m[3]).contains(&k))
            };
            let across = |k: usize| self.cells.get(&(r, k)).is_some_and(|x| x.format.side == Side::Across);
            let (mut a, mut z) = (c, c);
            let need = own + 2.0 * PAD;
            if f.side == Side::Across {
                while z + 1 < 16_384 && across(z + 1) && empty(z + 1) {
                    z += 1;
                }
                width = self.left(z + 1) - self.left(c) - 2.0 * PAD;
                x = if self.rtl { right - width - PAD } else { l + PAD };
            }
            let visual_end = (align == Align::End) != self.rtl;
            let both = align == Align::Centre;
            let have = |a: usize, z: usize| self.left(z + 1) - self.left(a);
            if both || !visual_end {
                let need = if both { need / 2.0 + w / 2.0 } else { need };
                while have(c, z) < need && z - c < 300 && empty(z + 1) {
                    z += 1;
                }
            }
            if both || visual_end {
                let need = if both { need / 2.0 + w / 2.0 } else { need };
                while a > 0 && have(a, c) < need && empty(a - 1) {
                    a -= 1;
                }
            }
            let (before, after) = (self.left(c) - self.left(a), self.left(z + 1) - self.left(c + 1));
            clip = if self.rtl {
                [l - after, right + before]
            } else {
                [l - before, right + after]
            };
        }
        let (ops, tall) = press.boxed(&block, width / squeeze)?;
        let tall = tall * squeeze;
        // Text higher than its cell shows its beginning.
        let y = t + ((h - tall) * f.valign).max(if wrap { 0.0 } else { -tall });
        let m = Matrix::scale(squeeze, squeeze).then(Matrix::translate(x, y));
        // Letters may touch the edge a little; only longer text is cut.
        let tight = own > room || tall > h + 1.0;
        texts.push(Op::Group {
            m: Matrix::translate(0.0, 0.0),
            clip: tight.then(|| oblong(clip[0], t, clip[1] - clip[0], h)),
            ops: vec![Op::Group { m, clip: None, ops }],
        });
        Ok(())
    }
    fn turned(&self, ink: &mut Ink, cell: &Cell, [l, t, r, b]: [f64; 4], align: Align) -> Result<Op> {
        let f = &cell.format;
        let (w, h) = (r - l, b - t);
        let along = |a: Align, room: f64| match a {
            Align::Centre => room / 2.0,
            Align::End => room,
            _ => 0.0,
        };
        let mut press = Press::new(ink);
        let clip = Some(oblong(l, t, w, h));
        if f.turn == 255 {
            // Letters stand below each other.
            let mut p = cell.para(Align::Centre, true);
            p.pieces = p
                .pieces
                .iter()
                .flat_map(|x| match x {
                    Piece::Text(t, look) => t
                        .chars()
                        .flat_map(|c| [Piece::Text(c.to_string(), look.clone()), Piece::Break(look.clone())])
                        .collect(),
                    x => vec![x.clone()],
                })
                .collect();
            p.pieces.pop();
            let (ops, tall) = press.boxed(&[Block::Para(Rc::new(p))], w)?;
            return Ok(Op::Group {
                m: Matrix::translate(0.0, 0.0),
                clip,
                ops: vec![Op::moved(l, t + ((h - tall) * f.valign).max(0.0), ops)],
            });
        }
        let (s, k) = (f.turn as f64).to_radians().sin_cos();
        let upright = f.turn.abs() == 90;
        let block = [Block::Para(Rc::new(cell.para(Align::Start, !(f.wrap && upright))))];
        let own = press.extent(&block)?.1 + 0.1;
        let width = if f.wrap && upright {
            own.min((h - 2.0 * PAD).max(5.0))
        } else {
            own
        };
        let (ops, tall) = press.boxed(&block, width)?;
        // The box the turned text needs, and where it stands in the cell.
        let (bw, bh) = (width * k.abs() + tall * s.abs(), width * s.abs() + tall * k.abs());
        let align = if f.side == Side::Kind && matches!(cell.value, Value::Text) && upright {
            Align::Start
        } else {
            align
        };
        let x = l + PAD + along(align, w - 2.0 * PAD - bw);
        let y = t + PAD * 0.5 + (h - PAD - bh) * f.valign;
        let m = Matrix::translate(-width / 2.0, -tall / 2.0)
            .then(Matrix([k, -s, s, k, 0.0, 0.0]))
            .then(Matrix::translate(x + bw / 2.0, y + bh / 2.0));
        Ok(Op::Group {
            m: Matrix::translate(0.0, 0.0),
            clip: upright.then_some(clip).flatten(),
            ops: vec![Op::Group { m, clip: None, ops }],
        })
    }
    /// Header or footer of one page.
    fn head(&self, ink: &mut Ink, low: bool, number: i64, count: usize, first: bool) -> Result<Vec<Op>> {
        let own = |i: usize| self.heads[i][low as usize].as_deref();
        let code = if first && self.heads[1].iter().any(Option::is_some) {
            own(1)
        } else if number % 2 == 0 && self.heads[2].iter().any(Option::is_some) {
            own(2)
        } else {
            own(0)
        };
        let Some(code) = code else { return Ok(vec![]) };
        let mut out = vec![];
        let width = (self.paper.0 - self.margin[1] - self.margin[3]).max(20.0);
        for (i, pieces) in head(code, &self.look, number, count, &self.name, ink)
            .into_iter()
            .enumerate()
        {
            if pieces.is_empty() {
                continue;
            }
            let p = Para {
                pieces,
                align: [Align::Start, Align::Centre, Align::End][i],
                ..Default::default()
            };
            let (ops, h) = Press::new(ink).boxed(&[Block::Para(Rc::new(p))], width)?;
            let y = if low {
                self.paper.1 - self.footer - h
            } else {
                self.header
            };
            out.push(Op::moved(self.margin[3], y, ops));
        }
        Ok(out)
    }
}
impl Cell {
    fn para(&self, align: Align, single: bool) -> Para {
        let mut pieces = vec![];
        for (t, look) in &self.text {
            for (i, line) in t.split('\n').enumerate() {
                if i > 0 {
                    // On a single line a break shows as nothing.
                    pieces.push(if single {
                        Piece::Text(" ".into(), look.clone())
                    } else {
                        Piece::Break(look.clone())
                    });
                }
                if !line.is_empty() {
                    let line: String = line
                        .chars()
                        .filter(|c| *c != '\r')
                        .map(|c| if c == '\t' { ' ' } else { c })
                        .collect();
                    pieces.push(Piece::Text(line, look.clone()));
                }
            }
        }
        Para {
            pieces,
            align,
            single,
            end: self.text.last().map_or(self.format.look.clone(), |t| t.1.clone()),
            rtl: false,
            ..Default::default()
        }
    }
}
/// The three parts of a header, with its codes worked out.
fn head(code: &str, usual: &Rc<Look>, number: i64, count: usize, name: &str, ink: &mut Ink) -> [Vec<Piece>; 3] {
    let mut out: [Vec<Piece>; 3] = Default::default();
    let (mut at, mut look) = (
        1,
        Look {
            size: 10.0,
            ..(**usual).clone()
        },
    );
    let fresh = look.clone();
    let c: Vec<char> = code.chars().take(5000).collect();
    let mut text = String::new();
    let mut i = 0;
    let days = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0.0, |d| d.as_secs_f64() / 86_400.0 + 25_569.0);
    while i <= c.len() {
        let ch = c.get(i).copied();
        i += 1;
        if ch.is_some_and(|c| c != '&' && c != '\n') {
            text.extend(ch.filter(|c| *c != '\r'));
            continue;
        }
        let code = if ch == Some('&') { c.get(i).copied() } else { None };
        match code {
            Some('&') => text.push('&'),
            Some('P') => text += &number.to_string(),
            Some('N') => text += &count.to_string(),
            Some('A') => text += name,
            Some('D') => text += &numbers::show(days, "yyyy-mm-dd", false).text,
            Some('T') => text += &numbers::show(days, "h:mm", false).text,
            Some('F' | 'Z') => ink.miss("file names in headers and footers"),
            Some('G') => ink.miss("pictures in headers and footers"),
            _ => {
                if !text.is_empty() {
                    out[at].push(Piece::Text(std::mem::take(&mut text), Rc::new(look.clone())));
                }
                if ch == Some('\n') {
                    out[at].push(Piece::Break(Rc::new(look.clone())));
                }
            }
        }
        if ch != Some('&') {
            continue;
        }
        i += 1;
        let flip = |r: Rule, to: Rule| if r == Rule::None { to } else { Rule::None };
        match code {
            Some('L' | 'C' | 'R') => {
                at = match code {
                    Some('L') => 0,
                    Some('C') => 1,
                    _ => 2,
                };
                look = fresh.clone();
            }
            Some('B') => look.bold = !look.bold,
            Some('I') => look.italic = !look.italic,
            Some('U') => look.under = flip(look.under, Rule::Single),
            Some('E') => look.under = flip(look.under, Rule::Double),
            Some('S') => look.strike = flip(look.strike, Rule::Single),
            Some('X') => look.rise = if look.rise > 0.0 { 0.0 } else { look.size * 0.33 },
            Some('Y') => look.rise = if look.rise < 0.0 { 0.0 } else { look.size * -0.14 },
            Some('K') => {
                let v: String = c.iter().skip(i).take(6).collect();
                if let Some(v) = super::ink::hex(&v) {
                    look.colour = v;
                }
                i += v.chars().count();
            }
            Some('"') => {
                let v: String = c.iter().skip(i).take_while(|c| **c != '"').collect();
                i += v.chars().count() + 1;
                let (family, style) = v.split_once(',').unwrap_or((&v, ""));
                if family != "-" && !family.is_empty() {
                    look.family = family.into();
                }
                let style = style.to_lowercase();
                look.bold = style.contains("bold");
                look.italic = style.contains("italic") || style.contains("oblique");
            }
            Some(d) if d.is_ascii_digit() => {
                let v: String = c.iter().skip(i - 1).take_while(|c| c.is_ascii_digit()).collect();
                i += v.len() - 1;
                look.size = v.parse::<f64>().unwrap_or(10.0).clamp(1.0, 409.0);
            }
            _ => {}
        }
    }
    out
}

/// Draws every page of the sheets.
pub fn print(ink: &mut Ink, sheets: &[Sheet]) -> Result<Vec<Page>> {
    let mut plan = vec![];
    for s in sheets {
        plan.push(s.slices()?);
        if plan.iter().map(Vec::len).sum::<usize>() > MOST_PAGES {
            return Err(FfError::invalid(
                "the sheets would fill more than 20,000 pages; choose the cells to print",
            ));
        }
    }
    let count = plan.iter().map(Vec::len).sum();
    let mut out: Vec<Page> = Vec::with_capacity(count);
    let mut number = 0;
    for (s, slices) in sheets.iter().zip(&plan) {
        for (i, slice) in slices.iter().enumerate() {
            number = match s.first_number.filter(|_| i == 0) {
                Some(n) => n,
                None => number + 1,
            };
            let mut ops = vec![];
            if i == 0 && sheets.len() > 1 {
                ops.push(Op::Heading {
                    level: 1,
                    title: s.name.clone(),
                    y: 0.0,
                });
            }
            ops.extend(s.head(ink, false, number, count, i == 0)?);
            ops.extend(s.head(ink, true, number, count, i == 0)?);
            ops.extend(s.draw(ink, slice)?);
            out.push(Page {
                w: s.paper.0,
                h: s.paper.1,
                ops,
            });
        }
    }
    if out.is_empty() {
        let (w, h) = sheets.first().map_or((595.28, 841.89), |s| s.paper);
        out.push(Page { w, h, ops: vec![] });
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    fn sheet(rows: usize, cols: usize) -> Sheet {
        let mut s = Sheet::default();
        for r in 0..rows {
            for c in 0..cols {
                s.cells.insert(
                    (r, c),
                    Cell {
                        text: vec![("x".into(), Rc::new(Look::default()))],
                        value: Value::Text,
                        ..Default::default()
                    },
                );
            }
        }
        s
    }
    fn count(s: &mut Sheet) -> usize {
        s.measure(&mut Ink::new()).unwrap();
        s.slices().unwrap().len()
    }
    #[test]
    fn a_sheet_is_divided_down_and_across_and_fits_when_asked() {
        let mut s = sheet(100, 15);
        assert_eq!(count(&mut s), 6);
        s.fit = Some((1, 0));
        assert_eq!(count(&mut s), 2);
        s.fit = Some((1, 1));
        assert_eq!(count(&mut s), 1);
        s.fit = None;
        s.row_breaks = vec![10];
        s.areas = vec![[0, 0, 19, 3]];
        assert_eq!(count(&mut s), 2);
    }
    #[test]
    fn header_codes_give_three_parts() {
        let look = Rc::new(Look::default());
        let h = head(
            "&LA && B&CPage &P of &N&R&\"Arial,Bold\"&14&A",
            &look,
            2,
            9,
            "Data",
            &mut Ink::new(),
        );
        let words = |p: &[Piece]| match &p[0] {
            Piece::Text(t, l) => (t.clone(), l.size, l.bold),
            _ => panic!("no text"),
        };
        assert_eq!(words(&h[0]).0, "A & B");
        assert_eq!(words(&h[1]).0, "Page 2 of 9");
        assert_eq!(words(&h[2]), ("Data".into(), 14.0, true));
    }
}
