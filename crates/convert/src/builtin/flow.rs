//! Running text on pages: paragraphs, tables, floating objects, footnotes, columns and sections.
use super::{
    ink::{oblong, Fill, Ink, Op, Page, Rgb, Rule, Seg, Stroke},
    lines::{Align, Edge, End, Env, Line, Number, Para, Piece},
};
use ff_core::{FfError, Result};
use ff_pdf::geom::Matrix;
use std::{
    collections::{HashMap, HashSet},
    rc::Rc,
};

/// Tables in tables in tables; real documents stay below six.
const NESTED: usize = 12;
const PAGES: usize = 20_000;
/// How often pages are made again until their numbers are right.
const SETTLE: usize = 5;

#[derive(Debug, Clone)]
pub enum Block {
    Para(Rc<Para>),
    Table(Rc<Table>),
}
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum From {
    Page,
    Margin,
    Column,
    Para,
    /// The strips beside, above and below the text.
    Before,
    After,
}
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum At {
    Offset(f64),
    Start,
    Centre,
    End,
}
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Wrap {
    /// Text runs across it.
    None,
    /// Text stays this far away: left, top, right, bottom.
    Around([f64; 4]),
    Below([f64; 4]),
}
/// An object that text may flow around.
#[derive(Debug, Clone)]
pub struct Float {
    pub w: f64,
    pub h: f64,
    pub ops: Vec<Op>,
    pub x: (From, At),
    pub y: (From, At),
    pub wrap: Wrap,
    pub behind: bool,
}
#[derive(Debug, Clone, Default)]
pub struct Table {
    /// Widths of the columns. Zero means as wide as the contents need.
    pub grid: Vec<f64>,
    pub rows: Vec<Row>,
    pub indent: f64,
    pub align: Align,
    pub fixed: bool,
    pub width: Option<f64>,
    /// Width as a share of the room, for a table without one in points.
    pub share: Option<f64>,
    pub rtl: bool,
    /// Distance between cells that have borders of their own.
    pub spacing: f64,
    pub frame: [Option<Edge>; 4],
    pub before: f64,
    pub after: f64,
    /// Text that goes on over pages: no line stands alone at a break, and the break is marked.
    pub flows: Option<Rgb>,
}
#[derive(Debug, Clone, Default)]
pub struct Row {
    pub cells: Vec<Cell>,
    pub height: f64,
    pub exact: bool,
    pub header: bool,
    /// Never divided between pages.
    pub whole: bool,
}
#[derive(Debug, Clone)]
pub struct Cell {
    pub col: usize,
    pub span: usize,
    pub rows: usize,
    pub blocks: Vec<Block>,
    /// Top, right, bottom, left.
    pub pad: [f64; 4],
    pub edges: [Option<Edge>; 4],
    pub back: Option<Fill>,
    /// 0 at the top, 0.5 in the middle, 1 at the bottom.
    pub valign: f64,
    /// Text turned to the right (90) or to the left (270).
    pub turn: i32,
}
impl Default for Cell {
    fn default() -> Self {
        Self {
            col: 0,
            span: 1,
            rows: 1,
            blocks: vec![],
            pad: [0.0, 5.4, 0.0, 5.4],
            edges: [None; 4],
            back: None,
            valign: 0.0,
            turn: 0,
        }
    }
}
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub enum Start {
    #[default]
    Page,
    Same,
    Even,
    Odd,
    Column,
}
#[derive(Debug, Clone)]
pub struct Section {
    pub start: Start,
    pub w: f64,
    pub h: f64,
    /// Top, right, bottom, left. A top or bottom below zero is not moved by the header or footer.
    pub margin: [f64; 4],
    pub header: f64,
    pub footer: f64,
    /// For ordinary, first and even pages.
    pub headers: [Option<Rc<Vec<Block>>>; 3],
    pub footers: [Option<Rc<Vec<Block>>>; 3],
    pub first: bool,
    /// Widths of columns and the room after each.
    pub columns: Vec<(f64, f64)>,
    pub divided: bool,
    pub number: Option<i64>,
    pub format: String,
    pub valign: f64,
    pub edges: [Option<Edge>; 4],
    /// Page borders are measured from the text instead of the paper.
    pub edges_from_text: bool,
    pub rtl: bool,
    pub back: Option<Rgb>,
    pub blocks: Vec<Block>,
}
impl Default for Section {
    fn default() -> Self {
        Self {
            start: Start::Page,
            w: 612.0,
            h: 792.0,
            margin: [72.0; 4],
            header: 36.0,
            footer: 36.0,
            headers: [None, None, None],
            footers: [None, None, None],
            first: false,
            columns: vec![],
            divided: false,
            number: None,
            format: String::new(),
            valign: 0.0,
            edges: [None; 4],
            edges_from_text: false,
            rtl: false,
            back: None,
            blocks: vec![],
        }
    }
}
#[derive(Debug, Clone, Default)]
pub struct Story {
    pub sections: Vec<Section>,
    pub notes: Vec<Vec<Block>>,
    /// Even pages have headers of their own.
    pub mirrored: bool,
    /// Of two distances between paragraphs only the larger counts.
    pub collapse: bool,
}

#[derive(Debug, Clone)]
struct Chunk {
    y: f64,
    h: f64,
    ops: Vec<Op>,
    /// No page ends below it, because it belongs to what follows.
    tied: bool,
    /// Footnotes that are mentioned in it and have no place yet.
    notes: Vec<usize>,
}
impl Chunk {
    /// The same once more, for the eye alone.
    fn repeated(&self) -> Self {
        let ops = self.ops.clone();
        Self {
            ops: vec![Op::Tag { tag: 0, ops }],
            notes: vec![],
            ..*self
        }
    }
    fn lifted(self, by: f64) -> Self {
        Self {
            y: self.y + by,
            ops: vec![Op::moved(0.0, by, self.ops)],
            ..self
        }
    }
}
#[derive(Debug, Clone, Copy)]
struct Zone {
    /// Left, top, right, bottom.
    r: [f64; 4],
    full: bool,
}
/// A place that is filled from top to bottom.
#[derive(Debug, Clone)]
struct Area {
    x: f64,
    w: f64,
    y: f64,
    bottom: f64,
    chunks: Vec<Chunk>,
    zones: Vec<Zone>,
    behind: Vec<Op>,
    front: Vec<Op>,
    fresh: bool,
    /// It began because the one before it was full.
    soft: bool,
    /// Room the paragraph before wants below it, its style, and whether it waives that room.
    after: f64,
    style: Option<(Rc<str>, bool)>,
}
impl Area {
    fn new(x: f64, y: f64, w: f64, bottom: f64) -> Self {
        Self {
            x,
            w,
            y,
            bottom,
            chunks: vec![],
            zones: vec![],
            behind: vec![],
            front: vec![],
            fresh: true,
            soft: false,
            after: 0.0,
            style: None,
        }
    }
    /// The widest free stretch at a height, moved down until there is one.
    fn room(&self, mut y: f64, h: f64, a: f64, b: f64) -> (f64, f64, f64) {
        for _ in 0..self.zones.len() + 1 {
            let mut taken: Vec<[f64; 2]> = vec![];
            let mut under = f64::MAX;
            for z in self.zones.iter().filter(|z| z.r[1] < y + h - 0.01 && z.r[3] > y + 0.01) {
                let r = if z.full {
                    [a, b]
                } else {
                    [z.r[0] - self.x, z.r[2] - self.x]
                };
                if r[0] < b && r[1] > a {
                    taken.push(r);
                    under = under.min(z.r[3]);
                }
            }
            if taken.is_empty() {
                return (y, a, b);
            }
            taken.sort_by(|p, q| p[0].total_cmp(&q[0]));
            let (mut best, mut from) = ((a, a), a);
            for t in taken.iter().chain([&[b, b]]) {
                if t[0] - from > best.1 - best.0 {
                    best = (from, t[0]);
                }
                from = from.max(t[1]);
            }
            if best.1 - best.0 >= (b - a).min(50.0) {
                return (y, best.0, best.1);
            }
            y = under;
        }
        (y, a, b)
    }
    fn height(&self) -> f64 {
        let low = self.zones.iter().map(|z| z.r[3]).fold(0.0, f64::max);
        (self.y + self.after).max(low)
    }
    fn ops(self) -> Vec<Op> {
        let mut v = self.behind;
        v.extend(self.chunks.into_iter().flat_map(|c| c.ops));
        v.extend(self.front);
        v
    }
}

#[derive(Debug, Clone, Default)]
struct Draft {
    w: f64,
    h: f64,
    behind: Vec<Op>,
    ops: Vec<Op>,
    front: Vec<Op>,
    /// Where its text ends.
    low: f64,
    section: usize,
    number: i64,
    first: bool,
}
/// The running text of a document while its pages are made.
#[derive(Debug, Clone)]
struct Body {
    pages: Vec<Draft>,
    section: usize,
    column: usize,
    /// Left edge and width of each column.
    columns: Vec<(f64, f64)>,
    top: f64,
    floor: f64,
    /// Lowest point reached by a column of this part of the page.
    low: f64,
    notes: Vec<Chunk>,
    noted: f64,
    waiting: Vec<Chunk>,
    /// Footnotes that have their place.
    placed: HashSet<usize>,
    /// A page whose columns end higher, and where.
    cap: Option<(usize, f64)>,
    divided: bool,
}

impl Body {
    /// Height of more footnotes, with the line above them when they are the first ones.
    fn ruled(&self, notes: f64) -> f64 {
        notes
            + if self.notes.is_empty() && notes > 0.0 {
                RULE
            } else {
                0.0
            }
    }
    /// Where the columns of the current page end.
    fn end(&self) -> f64 {
        self.cap.filter(|c| c.0 == self.pages.len()).map_or(self.floor, |c| c.1)
    }
}
struct Laid {
    chunks: Vec<Chunk>,
    front: Vec<Op>,
    h: f64,
}
/// Part of a cell on the current page.
struct Open {
    row: usize,
    cell: usize,
    top: f64,
    /// How much of it, measured in the cell, is on the pages before.
    past: f64,
    chunks: Vec<Chunk>,
    front: Vec<Op>,
    h: f64,
    whole: bool,
    /// Part of it is on the page before.
    cut: bool,
}

pub struct Press<'a> {
    pub ink: &'a mut Ink,
    notes: &'a [Vec<Block>],
    sections: &'a [Section],
    mirrored: bool,
    collapse: bool,
    env: Env,
    depth: usize,
    /// Footnotes that were laid out, by number and width.
    laid: HashMap<(usize, i64), (Vec<Chunk>, f64)>,
    /// The page a header or footer is on.
    paper: Option<Paper>,
    /// Rows of inner tables taller than this are made of pieces, between which a page can end.
    tall: f64,
}

/// Sizes of a page a floating object may be measured from.
#[derive(Clone, Copy)]
struct Paper {
    w: f64,
    h: f64,
    margin: [f64; 4],
}
impl Paper {
    fn of(s: &Section) -> Self {
        Self {
            w: s.w,
            h: s.h,
            margin: s.margin.map(f64::abs),
        }
    }
}

impl<'a> Press<'a> {
    pub fn new(ink: &'a mut Ink) -> Self {
        Self {
            ink,
            notes: &[],
            sections: &[],
            mirrored: false,
            collapse: false,
            env: Env::default(),
            depth: 0,
            laid: HashMap::new(),
            paper: None,
            tall: 150.0,
        }
    }
    /// Of two distances between paragraphs only the larger counts.
    pub fn collapsing(mut self) -> Self {
        self.collapse = true;
        self
    }
    /// Lays blocks into a box without an end. Gives what is drawn and the height.
    pub fn boxed(&mut self, blocks: &[Block], width: f64) -> Result<(Vec<Op>, f64)> {
        let mut a = Area::new(0.0, 0.0, width.max(1.0), f64::INFINITY);
        self.blocks(blocks, &mut a, None)?;
        let h = a.height();
        Ok((a.ops(), h))
    }
    /// Fills several columns of one height next to each other.
    pub fn columns_in(
        &mut self,
        blocks: &[Block],
        width: f64,
        height: f64,
        count: usize,
        gap: f64,
    ) -> Result<(Vec<Op>, f64)> {
        let mut a = Area::new(0.0, 0.0, width, f64::INFINITY);
        self.blocks(blocks, &mut a, None)?;
        let (mut out, mut column, mut top) = (vec![], 0, 0.0);
        for c in a.chunks {
            if c.y + c.h - top > height && c.y > top && column + 1 < count {
                column += 1;
                top = c.y;
            }
            out.push(Op::moved(column as f64 * (width + gap), -top, c.ops));
        }
        Ok((out, height))
    }
    /// The narrowest and the natural width of blocks.
    pub fn extent(&mut self, blocks: &[Block]) -> Result<(f64, f64)> {
        let (mut least, mut most) = (0.0f64, 0.0f64);
        for b in blocks {
            let (a, z) = match b {
                Block::Para(p) => {
                    let env = std::mem::take(&mut self.env);
                    let r = self.ink.extent(p, &env);
                    self.env = env;
                    let mut r = r?;
                    for x in &p.pieces {
                        if let Piece::Float(f) = x {
                            if matches!(f.wrap, Wrap::Around(_)) {
                                r = (r.0.max(f.w), r.1 + f.w);
                            }
                        }
                    }
                    r
                }
                Block::Table(t) => {
                    let (a, z) = self.spans(t)?;
                    let own: f64 = t.grid.iter().sum();
                    let fixed = t.width.unwrap_or(0.0).max(if t.fixed { own } else { 0.0 });
                    (
                        a.iter().sum::<f64>().max(fixed),
                        z.iter().sum::<f64>().max(own).max(fixed),
                    )
                }
            };
            least = least.max(a);
            most = most.max(z);
        }
        Ok((least, most))
    }

    fn blocks(&mut self, blocks: &[Block], area: &mut Area, mut body: Option<&mut Body>) -> Result<()> {
        if self.depth > NESTED {
            self.ink.miss("tables inside too many other tables");
            return Ok(());
        }
        self.depth += 1;
        let r = (0..blocks.len()).try_for_each(|i| self.block(blocks, i, area, body.as_deref_mut()));
        self.depth -= 1;
        r
    }
    fn block(&mut self, blocks: &[Block], i: usize, area: &mut Area, mut body: Option<&mut Body>) -> Result<()> {
        match &blocks[i] {
            Block::Para(p) => {
                let near = |k: Option<usize>| match k.and_then(|k| blocks.get(k)) {
                    Some(Block::Para(q)) => {
                        q.edges.iter().any(Option::is_some)
                            && q.edges == p.edges
                            && q.left == p.left
                            && q.right == p.right
                    }
                    _ => false,
                };
                let joined = [near(i.checked_sub(1)), near(Some(i + 1))];
                if let Some(b) = body.as_deref_mut() {
                    let led = matches!(i.checked_sub(1).map(|k| &blocks[k]), Some(Block::Para(q)) if q.keep_next);
                    if p.keep_next && !p.new_page && !led && !area.fresh {
                        let (need, notes) = self.together(&blocks[i..], area.w)?;
                        let full = b.floor - b.top;
                        if area.y + area.after + p.before + need + b.ruled(notes) > area.bottom + 0.1 && need < full {
                            self.next(area, b, true)?;
                        }
                    }
                }
                self.para(p, joined, area, body)
            }
            Block::Table(t) => self.table(t, area, body),
        }
    }
    /// Height of paragraphs that stay with the next one, with the beginning of what follows, and of the notes
    /// these mention.
    fn together(&mut self, blocks: &[Block], width: f64) -> Result<(f64, f64)> {
        let (mut need, mut notes) = (0.0, 0.0);
        for (k, b) in blocks.iter().take(40).enumerate() {
            match b {
                Block::Para(p) => {
                    let (all, two, noted) = self.measure(p, width)?;
                    notes += noted;
                    if k > 0 {
                        need += p.before;
                    }
                    if !p.keep_next {
                        return Ok((need + if p.keep_lines { all } else { two }, notes));
                    }
                    need += all + p.after;
                }
                Block::Table(t) => {
                    let w = self.columns(t, width)?;
                    let laid = self.cells(&t.rows[..t.rows.len().min(2)], t, &w)?;
                    let h = laid.iter().map(|r| r.1).next().unwrap_or(0.0);
                    if t.flows.is_none() {
                        return Ok((need + h, notes));
                    }
                    let (h, noted) = self.beginning(t, &laid, width)?;
                    return Ok((need + h + t.before, notes + noted));
                }
            }
        }
        Ok((need, notes))
    }
    /// The headings of a table with its first row, or as much of that as may stand alone, and the notes of it.
    fn beginning(&mut self, t: &Table, laid: &[(Vec<Laid>, f64)], width: f64) -> Result<(f64, f64)> {
        let (mut h, mut noted) = (0.0, 0.0);
        for (r, (cells, all)) in t.rows.iter().zip(laid) {
            let few = 2 + 100_000 * (r.header || r.whole) as usize;
            let notes: Vec<usize> = cells
                .iter()
                .flat_map(|l| l.chunks.iter().take(few))
                .flat_map(|c| c.notes.iter().copied())
                .collect();
            noted += self.tall_notes(&notes, width)?;
            if r.header {
                h += all;
                continue;
            }
            let edge = |c: &Cell| c.edges[0].map_or(0.0, |e| e.width) + t.spacing;
            let start = |(c, l): (&Cell, &Laid)| lines(&l.chunks, 2) + c.pad[0] + c.pad[2] + edge(c);
            let few = r.cells.iter().zip(cells).map(start).fold(0.0, f64::max);
            h += if r.whole { *all } else { few.min(*all) };
            break;
        }
        Ok((h, noted))
    }
    /// Height of a paragraph, of its first two lines, and of the notes these mention.
    fn measure(&mut self, p: &Para, width: f64) -> Result<(f64, f64, f64)> {
        let env = std::mem::take(&mut self.env);
        let atoms = self.ink.atoms(p, &env);
        self.env = env;
        let mut atoms = atoms?;
        let (mut at, mut h, mut two, mut n, mut noted) = (0, 0.0, 0.0, 0, 0.0);
        loop {
            let from = p.left + if at == 0 { p.first } else { 0.0 };
            let l = self
                .ink
                .line(p, &mut atoms, at, [from, (width - p.right).max(from + 1.0)], width)?;
            h += l.h;
            if n < 2 {
                noted += self.tall_notes(&l.notes, width)?;
            }
            n += 1;
            if n <= 2 {
                two = h;
            }
            at = l.next;
            if l.end == End::Para || at >= atoms.len() || h > 3000.0 {
                // A last line never stands alone.
                return Ok((h, if n == 3 && p.widow { h } else { two }, noted));
            }
        }
    }
    /// Height of these footnotes together.
    fn tall_notes(&mut self, notes: &[usize], width: f64) -> Result<f64> {
        let mut h = 0.0;
        for n in notes {
            let key = self.note(*n, width)?;
            h += self.laid[&key].1;
        }
        Ok(h)
    }
    /// The room these footnotes need at the foot of this page. None when others are waiting for the next one.
    fn held<'n>(&mut self, notes: impl Iterator<Item = &'n usize>, width: f64, b: &Body) -> Result<f64> {
        if !b.waiting.is_empty() {
            return Ok(0.0);
        }
        let mut new: Vec<usize> = vec![];
        for n in notes {
            if !b.placed.contains(n) && !new.contains(n) {
                new.push(*n);
            }
        }
        let h = self.tall_notes(&new, width)?;
        Ok(b.ruled(h))
    }
    /// Lays out a footnote once for each width, and says where it is kept.
    fn note(&mut self, i: usize, width: f64) -> Result<(usize, i64)> {
        let key = (i, (width * 10.0) as i64);
        if self.laid.contains_key(&key) {
            return Ok(key);
        }
        let mut a = Area::new(0.0, 0.0, width, f64::INFINITY);
        let notes = self.notes;
        if let Some(n) = notes.get(i) {
            self.blocks(n, &mut a, None)?;
        }
        self.laid.insert(key, (a.chunks, a.y));
        Ok(key)
    }

    fn para(&mut self, p: &Para, joined: [bool; 2], area: &mut Area, mut body: Option<&mut Body>) -> Result<()> {
        if p.new_page && !area.fresh {
            if let Some(b) = body.as_deref_mut() {
                self.next_page(area, b)?;
            }
        }
        let same = matches!(&area.style, Some((s, _)) if *s == p.style);
        let waived = matches!(&area.style, Some((_, true))) && same;
        let after = if waived { 0.0 } else { area.after };
        let before = if p.contextual && same || area.fresh && area.soft {
            0.0
        } else {
            p.before
        };
        let gap = if self.collapse {
            after.max(before)
        } else {
            after + before
        };
        let edge = |e: Option<Edge>| e.map_or(0.0, |e| e.width + e.gap);
        let top = if joined[0] { p.edges[4] } else { p.edges[0] };
        let bottom = if joined[1] { None } else { p.edges[2] };
        let env = std::mem::take(&mut self.env);
        let atoms = self.ink.atoms(p, &env);
        self.env = env;
        let mut atoms = atoms?;
        let mut from = 0;
        let mut y = area.y + gap + edge(top);
        let floats: Vec<&Rc<Float>> = p
            .pieces
            .iter()
            .filter_map(|x| match x {
                Piece::Float(f) => Some(f),
                _ => None,
            })
            .collect();
        loop {
            let undo = (area.zones.len(), area.behind.len(), area.front.len());
            if from == 0 && !floats.is_empty() {
                let paper = body
                    .as_deref()
                    .map(|b| Paper::of(&self.sections[b.section]))
                    .or(self.paper);
                for f in &floats {
                    self.hang(f, area, y, paper);
                }
            }
            // Lines until the area is full.
            let mut lines: Vec<(f64, Line)> = vec![];
            let mut fit = 0;
            let mut held = 0.0;
            let mut notes: Vec<usize> = vec![];
            let (mut at, mut yy) = (from, y);
            let ended = loop {
                let left = p.left + if at == 0 { p.first } else { 0.0 };
                let (a, z) = (left, (area.w - p.right).max(left + 1.0));
                let guess = lines.last().map_or(p.end.size, |l| l.1.h);
                let (ly, mut la, mut lz) = area.room(yy, guess, a, z);
                if p.rtl {
                    // Distances of a line that reads from the right start there.
                    (la, lz) = (a + (z - lz), z - (la - a));
                }
                let mut l = self.ink.line(p, &mut atoms, at, [la, lz], area.w)?;
                let mut ly = ly;
                if l.h > guess + 0.1 && !area.zones.is_empty() {
                    let (y2, mut a2, mut z2) = area.room(yy, l.h, a, z);
                    if p.rtl {
                        (a2, z2) = (a + (z - z2), z - (a2 - a));
                    }
                    if (y2, a2, z2) != (ly, la, lz) {
                        l = self.ink.line(p, &mut atoms, at, [a2, z2], area.w)?;
                        ly = y2;
                    }
                }
                if let Some(b) = body.as_deref().filter(|_| !l.notes.is_empty()) {
                    notes.extend(&l.notes);
                    held = self.held(notes.iter(), area.w, b)?;
                }
                let low = if atoms.len() == l.next { edge(bottom) } else { 0.0 };
                let fits = ly + l.h + low + held <= area.bottom + 0.05;
                yy = ly + l.h;
                at = l.next;
                let end = l.end;
                let stop = matches!(end, End::Page | End::Column)
                    || end == End::Para
                    || at >= atoms.len() && end != End::Break;
                lines.push((ly, l));
                if fits {
                    fit = lines.len();
                }
                if !fits || lines.len() > 100_000 {
                    break stop;
                }
                if stop {
                    break true;
                }
            };
            let whole = ended && fit == lines.len();
            let mut take = lines.len();
            if !whole {
                take = fit;
                let first = from == 0;
                let last = lines.len() == fit + 1 && atoms.len() == lines[fit].1.next;
                if p.widow && last && take > 1 {
                    take -= 1;
                }
                if p.widow && first && take == 1 && !area.fresh || p.keep_lines && first && !area.fresh {
                    take = 0;
                }
                if take == 0 && area.fresh {
                    take = 1;
                }
            }
            // The last line may be there although it is taller than the page.
            let whole = whole || ended && take == lines.len();
            if take == 0 {
                area.zones.truncate(undo.0);
                area.behind.truncate(undo.1);
                area.front.truncate(undo.2);
                if let Some(b) = body.as_deref_mut() {
                    self.next(area, b, true)?;
                }
                y = area.y + edge(top);
                continue;
            }
            let start = lines[0].0;
            let finish = lines[take - 1].0 + lines[take - 1].1.h;
            let done = whole && atoms.len() == lines[take - 1].1.next;
            // Background and borders stand behind the text.
            let mut deco = vec![];
            let side = |i: usize| p.edges[i].map_or(0.0, |e| e.gap);
            let (l, r) = (p.left.min(p.left + p.first) - side(3), area.w - p.right + side(1));
            let (t, b) = (
                start - if from == 0 { side(0) } else { 0.0 },
                finish + if done { side(2) } else { 0.0 },
            );
            if let Some(c) = p.back {
                deco.push(Op::fill(area.x + l, t, r - l, b - t, c));
            }
            let mut edges = [
                (from == 0).then_some(top).flatten(),
                p.edges[1],
                done.then_some(bottom).flatten(),
                p.edges[3],
            ];
            if joined[0] && p.edges[4].is_none() {
                edges[0] = None;
            }
            // Side borders of joined paragraphs run through the room between them.
            let t = if joined[0] && from == 0 && !area.fresh {
                area.y
            } else {
                t
            };
            boxed(&mut deco, [area.x + l, t, area.x + r, b], &edges);
            let mut turned = false;
            for (k, (ly, line)) in lines.into_iter().take(take).enumerate() {
                let mut line = line;
                let mut ops = if k == 0 { std::mem::take(&mut deco) } else { vec![] };
                if k == 0 && from == 0 {
                    if let Some(level) = p.level.filter(|_| self.depth <= 1) {
                        let title = title(p);
                        if !title.is_empty() {
                            ops.push(Op::Heading { level, title, y: ly });
                        }
                    }
                }
                if let Some(c) = p.hook.filter(|_| k > 0 || from > 0) {
                    let size = p.end.size;
                    let (x, y) = (area.x + p.left - size * 0.95, ly + line.base - size * 0.2);
                    ops.push(hook(x, y, size * 0.55, c));
                }
                if let Some(b) = body.as_deref_mut() {
                    let notes = std::mem::take(&mut line.notes);
                    self.footnotes(notes, finish, area, b)?;
                }
                ops.push(Op::moved(area.x, ly, line.ops));
                area.chunks.push(Chunk {
                    y: ly,
                    h: line.h,
                    ops,
                    tied: p.keep_next && self.collapse,
                    notes: line.notes,
                });
                from = line.next;
                y = ly + line.h;
                match line.end {
                    End::Page | End::Column if body.is_some() => {
                        area.y = y;
                        area.fresh = false;
                        if let Some(b) = body.as_deref_mut() {
                            if line.end == End::Page {
                                self.next_page(area, b)?;
                            } else {
                                self.next(area, b, false)?;
                            }
                        }
                        y = area.y;
                        turned = true;
                    }
                    _ => {}
                }
            }
            if !turned {
                area.fresh = false;
                area.y = y;
            }
            if done {
                if !turned {
                    area.y += edge(bottom);
                }
                break;
            }
            if whole {
                // More follows after a page break inside the paragraph.
                continue;
            }
            if let Some(b) = body.as_deref_mut() {
                self.next(area, b, true)?;
            }
            y = area.y;
        }
        area.after = if area.fresh { 0.0 } else { p.after };
        area.style = Some((p.style.clone(), p.contextual));
        Ok(())
    }
    /// Places a floating object and keeps text away from it.
    fn hang(&mut self, f: &Float, area: &mut Area, y: f64, paper: Option<Paper>) {
        let p = paper.unwrap_or(Paper {
            w: area.w,
            h: 0.0,
            margin: [0.0; 4],
        });
        let [mt, mr, mb, ml] = p.margin;
        let spot = |at: At, a: f64, b: f64, size: f64| match at {
            At::Offset(o) => a + o,
            At::Start => a,
            At::Centre => (a + b - size) / 2.0,
            At::End => b - size,
        };
        let (a, b) = match f.x.0 {
            From::Page => (0.0, p.w),
            From::Margin => (ml, p.w - mr),
            From::Before => (0.0, ml),
            From::After => (p.w - mr, p.w),
            _ => (area.x, area.x + area.w),
        };
        let (a, b) = if paper.is_none() {
            (area.x, area.x + area.w)
        } else {
            (a, b)
        };
        let x = spot(f.x.1, a, b, f.w);
        let (a, b) = match f.y.0 {
            From::Page if paper.is_some() => (0.0, p.h),
            From::Margin if paper.is_some() => (mt, p.h - mb),
            From::Before if paper.is_some() => (0.0, mt),
            From::After if paper.is_some() => (p.h - mb, p.h),
            _ => (y, y),
        };
        let mut top = spot(f.y.1, a, b, f.h);
        if matches!(f.y.0, From::Para | From::Column) {
            top = top.max(y.min(top));
            // Objects beside a paragraph stay on the page.
            if paper.is_some() && f.h < area.bottom && top + f.h > p.h {
                top = p.h - f.h;
            }
        }
        let zone = match f.wrap {
            Wrap::None => None,
            Wrap::Around(d) => Some((d, false)),
            Wrap::Below(d) => Some((d, true)),
        };
        if let Some(([l, t, r, b], full)) = zone {
            // Two objects at one place stand beside or below each other.
            if !full {
                for _ in 0..20 {
                    let hit = area.zones.iter().find(|z| {
                        x < z.r[2] - 0.5 && x + f.w > z.r[0] + 0.5 && top < z.r[3] - 0.5 && top + f.h > z.r[1] + 0.5
                    });
                    match hit {
                        Some(z) if matches!(f.y.0, From::Para | From::Column) => top = z.r[3] + t,
                        _ => break,
                    }
                }
            }
            area.zones.push(Zone {
                r: [x - l, top - t, x + f.w + r, top + f.h + b],
                full,
            });
        }
        let o = Op::moved(x, top, f.ops.clone());
        if f.behind {
            area.behind.push(o);
        } else {
            area.front.push(o);
        }
    }
    /// Puts footnotes at the foot of the page, below text that reaches down to `low`.
    fn footnotes(&mut self, notes: Vec<usize>, low: f64, area: &mut Area, b: &mut Body) -> Result<()> {
        if notes.is_empty() {
            return Ok(());
        }
        for i in notes {
            if !b.placed.insert(i) {
                continue;
            }
            let key = self.note(i, area.w)?;
            let (chunks, h) = self.laid[&key].clone();
            if chunks.is_empty() {
                continue;
            }
            if let Some(last) = b.waiting.last() {
                let from = last.y + last.h;
                b.waiting.extend(chunks.into_iter().map(|c| c.lifted(from)));
                continue;
            }
            let from = b.noted.max(RULE);
            b.notes.extend(chunks.into_iter().map(|c| c.lifted(from)));
            b.noted = from + h;
            // What does not fit continues on the next page.
            let most = b.floor - low + 0.05;
            if b.noted > most {
                let keep = b.notes.iter().take_while(|c| c.y + c.h <= most).count();
                b.waiting = b.notes.split_off(keep);
                b.noted = b.notes.last().map_or(0.0, |c| c.y + c.h);
            }
        }
        area.bottom = b.end().min(b.floor - b.noted);
        Ok(())
    }

    /// Ends a column: what is in it goes onto the page.
    fn close(&mut self, area: &mut Area, b: &mut Body) {
        let done = std::mem::replace(area, Area::new(area.x, area.y, area.w, area.bottom));
        b.low = b.low.max(done.y);
        let x = done.x;
        let page = b.pages.last_mut();
        let Some(page) = page else { return };
        page.behind.extend(done.behind);
        page.ops.extend(done.chunks.into_iter().flat_map(|c| c.ops));
        page.front.extend(done.front);
        page.low = page.low.max(done.y);
        if b.divided && b.column > 0 && done.y > b.top {
            let (l, w) = b.columns[b.column - 1];
            let mid = (l + w + x) / 2.0;
            page.ops.push(Op::Path {
                path: vec![Seg::M(mid, b.top), Seg::L(mid, b.low.min(b.floor))],
                fill: None,
                stroke: Some(Stroke {
                    alpha: 1.0,
                    width: 0.5,
                    ..Default::default()
                }),
            });
        }
        if !b.notes.is_empty() {
            let y = b.floor - b.noted;
            page.ops.push(Op::Path {
                path: vec![Seg::M(x, y + RULE / 2.0), Seg::L(x + done.w.min(144.0), y + RULE / 2.0)],
                fill: None,
                stroke: Some(Stroke {
                    alpha: 1.0,
                    width: 0.5,
                    ..Default::default()
                }),
            });
            for c in b.notes.drain(..) {
                page.ops.push(Op::moved(x, y, c.ops));
            }
            b.noted = 0.0;
        }
    }
    /// Goes to the next column or page. `soft` when the text only ran out of room.
    fn next(&mut self, area: &mut Area, b: &mut Body, soft: bool) -> Result<()> {
        if b.column + 1 < b.columns.len() {
            self.close(area, b);
            b.column += 1;
            let (x, w) = b.columns[b.column];
            *area = Area::new(x, b.top, w, b.end());
            area.soft = soft;
            self.carry(area, b);
            if b.noted > 0.0 && area.bottom - area.y <= LEAST {
                return self.next(area, b, soft);
            }
            return Ok(());
        }
        self.next_page(area, b)?;
        area.soft = soft;
        Ok(())
    }
    /// Notes that did not fit before come first.
    fn carry(&mut self, area: &mut Area, b: &mut Body) {
        if b.waiting.is_empty() {
            return;
        }
        let most = (b.floor - b.top) * 0.6;
        let first = b.waiting[0].y;
        let keep = b
            .waiting
            .iter()
            .take_while(|c| RULE + c.y + c.h - first <= most)
            .count()
            .max(1);
        let rest = b.waiting.split_off(keep);
        for c in std::mem::replace(&mut b.waiting, rest) {
            b.notes.push(c.lifted(RULE - first));
        }
        b.noted = b.notes.last().map_or(0.0, |c| c.y + c.h);
        area.bottom = b.end().min(b.floor - b.noted);
    }
    fn next_page(&mut self, area: &mut Area, b: &mut Body) -> Result<()> {
        loop {
            self.turn(area, b)?;
            // Text starts where the notes of the pages before leave room for it.
            if b.noted == 0.0 || area.bottom - area.y > LEAST {
                return Ok(());
            }
        }
    }
    fn turn(&mut self, area: &mut Area, b: &mut Body) -> Result<()> {
        self.close(area, b);
        if b.pages.len() >= PAGES {
            return Err(FfError::invalid("the document has more than 20,000 pages"));
        }
        let last = b.pages.last();
        let number = last.map_or(1, |p| p.number + 1);
        b.pages.push(Draft {
            section: b.section,
            number,
            first: false,
            ..Default::default()
        });
        self.begin(area, b)
    }
    /// Sets up the first column of the last page for the current section.
    fn begin(&mut self, area: &mut Area, b: &mut Body) -> Result<()> {
        let sections = self.sections;
        let s = &sections[b.section];
        let Some(page) = b.pages.last_mut() else { return Ok(()) };
        (page.w, page.h) = (s.w, s.h);
        let (n, first) = (page.number, page.first);
        self.env.page = numbered(n, &s.format);
        let (top, floor) = self.edges(s, n, first)?;
        b.top = top;
        b.floor = floor;
        b.low = top;
        b.column = 0;
        b.columns = columns(s);
        let (x, w) = b.columns[0];
        b.divided = s.divided;
        *area = Area::new(x, top, w, b.end());
        self.carry(area, b);
        Ok(())
    }
    /// Where the text of a page starts and ends, given its header and footer.
    fn edges(&mut self, s: &Section, number: i64, first: bool) -> Result<(f64, f64)> {
        let which = variant(s, first, number, self.mirrored);
        let w = s.w - s.margin[1] - s.margin[3];
        let mut size = |b: &Option<Rc<Vec<Block>>>| -> Result<f64> {
            match b {
                Some(b) => {
                    let depth = std::mem::take(&mut self.depth);
                    let r = self.boxed(b, w);
                    self.depth = depth;
                    Ok(r?.1)
                }
                None => Ok(0.0),
            }
        };
        let (h, f) = (size(&s.headers[which])?, size(&s.footers[which])?);
        let top = if s.margin[0] < 0.0 || h == 0.0 {
            s.margin[0].abs()
        } else {
            s.margin[0].max(s.header + h)
        };
        let low = if s.margin[2] < 0.0 || f == 0.0 {
            s.margin[2].abs()
        } else {
            s.margin[2].max(s.footer + f)
        };
        // A header larger than the page still leaves room for some text.
        let top = top.min(s.h * 0.75);
        Ok((top, (s.h - low).max(top + (s.h * 0.1).min(72.0))))
    }

    // Tables.

    /// Narrowest and natural width of each column.
    fn spans(&mut self, t: &Table) -> Result<(Vec<f64>, Vec<f64>)> {
        let n = t.grid.len();
        let (mut least, mut most) = (vec![0.0f64; n], vec![0.0f64; n]);
        if self.depth > NESTED {
            return Ok((least, most));
        }
        self.depth += 1;
        for pass in [1, 2] {
            for c in t.rows.iter().flat_map(|r| &r.cells) {
                let span = c.span.min(n.saturating_sub(c.col));
                if span == 0 || (span == 1) != (pass == 1) {
                    continue;
                }
                let side = c.pad[1] + c.pad[3] + t.spacing;
                let (a, z) = if c.turn == 0 {
                    self.extent(&c.blocks)?
                } else {
                    (10.0, 14.0)
                };
                let r = c.col..c.col + span;
                for (v, want) in [(&mut least, a + side), (&mut most, z + side)] {
                    let have: f64 = v[r.clone()].iter().sum();
                    if want > have {
                        let each = (want - have) / span as f64;
                        v[r.clone()].iter_mut().for_each(|w| *w += each);
                    }
                }
            }
        }
        self.depth -= 1;
        for (a, z) in least.iter().zip(&mut most) {
            *z = z.max(*a);
        }
        Ok((least, most))
    }
    /// What each column of a table needs for its longest word, and for its text on one line.
    pub fn needs(&mut self, t: &Table) -> Result<(Vec<f64>, Vec<f64>)> {
        self.spans(t)
    }
    fn columns(&mut self, t: &Table, room: f64) -> Result<Vec<f64>> {
        let known: f64 = t.grid.iter().sum();
        let open = t.grid.iter().any(|w| *w <= 0.0);
        if t.fixed && !open || t.grid.is_empty() {
            return Ok(t.grid.clone());
        }
        let cells: usize = t.rows.iter().map(|r| r.cells.len()).sum();
        if !open && cells > 20_000 {
            return Ok(t.grid.clone());
        }
        let (least, most) = self.spans(t)?;
        if !open {
            // Columns grow where a word would not fit, and the others give way.
            let mut w = t.grid.clone();
            if let (Some(s), None) = (t.share, t.width) {
                let k = s * room / known.max(0.01);
                w.iter_mut().for_each(|w| *w *= k);
            }
            let lack: f64 = w.iter().zip(&least).map(|(w, l)| (l - w).max(0.0)).sum();
            if lack < 0.01 {
                return Ok(w);
            }
            let spare: f64 = w.iter().zip(&least).map(|(w, l)| (w - l).max(0.0)).sum();
            let k = (lack / spare.max(0.01)).min(1.0);
            for (w, l) in w.iter_mut().zip(&least) {
                *w = if *w < *l { *l } else { *w - (*w - *l) * k };
            }
            let all: f64 = w.iter().sum();
            if all > known.max(room) {
                let k = known.max(room) / all;
                w.iter_mut().for_each(|w| *w *= k);
            }
            return Ok(w);
        }
        // Widths somebody asked for are kept as long as the words fit.
        let set: Vec<(f64, f64)> = (0..t.grid.len())
            .map(|i| {
                if t.grid[i] > 0.0 {
                    let w = t.grid[i].max(least[i]);
                    (w, w)
                } else {
                    (least[i], most[i])
                }
            })
            .collect();
        let (a, z): (f64, f64) = set.iter().fold((0.0, 0.0), |s, w| (s.0 + w.0, s.1 + w.1));
        let want = t
            .width
            .or(t.share.map(|s| s * room))
            .unwrap_or(z.min(room))
            .max(a.min(room));
        Ok(if want <= a {
            set.iter().map(|w| w.0 * want / a.max(0.01)).collect()
        } else if want <= z {
            let k = (want - a) / (z - a).max(0.01);
            set.iter().map(|w| w.0 + (w.1 - w.0) * k).collect()
        } else {
            let k = want / z.max(0.01);
            set.iter().map(|w| w.1 * k).collect()
        })
    }
    /// Contents and height of each row.
    fn cells(&mut self, rows: &[Row], t: &Table, widths: &[f64]) -> Result<Vec<(Vec<Laid>, f64)>> {
        let mut out: Vec<(Vec<Laid>, f64)> = vec![];
        for r in rows {
            let mut laid = vec![];
            let mut h = r.height;
            for c in &r.cells {
                let end = (c.col + c.span).min(widths.len());
                let w: f64 = widths[c.col.min(end)..end].iter().sum::<f64>() - t.spacing;
                let line = |i: usize| c.edges[i].map_or(0.0, |e| e.width);
                let tall = c.pad[0] + c.pad[2] + t.spacing + line(0).max(line(2));
                let cell = if c.turn == 0 {
                    let mut a = Area::new(0.0, 0.0, (w - c.pad[1] - c.pad[3]).max(1.0), f64::INFINITY);
                    self.blocks(&c.blocks, &mut a, None)?;
                    let h = a.height();
                    let mut chunks = a.chunks;
                    if !a.behind.is_empty() {
                        let ops = std::mem::take(&mut a.behind);
                        chunks.insert(
                            0,
                            Chunk {
                                y: 0.0,
                                h: 0.0,
                                ops,
                                tied: false,
                                notes: vec![],
                            },
                        );
                    }
                    Laid {
                        chunks,
                        front: a.front,
                        h,
                    }
                } else {
                    let long = self.extent(&c.blocks)?.1.min(r.height.max(200.0)).max(10.0);
                    let long = if r.height > 0.0 {
                        long.max(r.height - tall)
                    } else {
                        long
                    };
                    let (ops, deep) = self.boxed(&c.blocks, long + 0.1)?;
                    let inner = w - c.pad[1] - c.pad[3];
                    let across = ((inner - deep) * c.valign).max(0.0);
                    let m = if c.turn == 90 {
                        Matrix([0.0, 1.0, -1.0, 0.0, inner - across, 0.0])
                    } else {
                        Matrix([0.0, -1.0, 1.0, 0.0, across, long])
                    };
                    Laid {
                        chunks: vec![Chunk {
                            y: 0.0,
                            h: long,
                            ops: vec![Op::Group { m, clip: None, ops }],
                            tied: false,
                            notes: vec![],
                        }],
                        front: vec![],
                        h: long,
                    }
                };
                if c.rows == 1 && !r.exact {
                    h = h.max(cell.h + tall);
                }
                laid.push(cell);
            }
            out.push((laid, h));
        }
        // Cells over several rows make the last of them taller.
        for (i, r) in rows.iter().enumerate() {
            for (k, c) in r.cells.iter().enumerate().filter(|(_, c)| c.rows > 1) {
                let end = (i + c.rows).min(rows.len());
                let have: f64 = out[i..end].iter().map(|r| r.1).sum();
                let want = out[i].0[k].h + c.pad[0] + c.pad[2] + t.spacing;
                let last = (i..end).rev().find(|j| !rows[*j].exact);
                if let Some(j) = last.filter(|_| want > have) {
                    out[j].1 += want - have;
                }
            }
        }
        Ok(out)
    }
    fn table(&mut self, t: &Table, area: &mut Area, mut body: Option<&mut Body>) -> Result<()> {
        if t.rows.is_empty() || t.grid.is_empty() {
            return Ok(());
        }
        if t.rows.len().saturating_mul(t.grid.len()) > 4_000_000 {
            return Err(FfError::invalid("a table in the document is too large"));
        }
        let widths = self.columns(t, area.w)?;
        let total: f64 = widths.iter().sum();
        // Its left edge, which depends on the column it is in.
        let place = |a: &Area| {
            a.x + match t.align {
                Align::Centre => (a.w - total) / 2.0,
                Align::End => a.w - total,
                _ if t.rtl => a.w - total - t.indent,
                _ => t.indent,
            }
        };
        let mut edge = vec![0.0];
        widths.iter().for_each(|w| edge.push(edge[edge.len() - 1] + w));
        let laid = self.cells(&t.rows, t, &widths)?;
        let grid = Grid::new(t);
        area.y += if self.collapse {
            area.after.max(t.before)
        } else {
            area.after + t.before
        };
        area.after = 0.0;
        area.style = None;
        // Tables start below objects that need the whole width.
        area.y = area.room(area.y, 10.0, 0.0, area.w.min(total)).0;
        let heads = t.rows.iter().take_while(|r| r.header).count();
        let heads = if heads == t.rows.len() { 0 } else { heads };
        let tall: f64 = laid[..heads].iter().map(|r| r.1).sum();
        if let Some(b) = body
            .as_deref_mut()
            .filter(|_| heads > 0 && t.flows.is_some() && !area.fresh)
        {
            // Headings never stand alone at the foot of a page.
            let (need, notes) = self.beginning(t, &laid, area.w)?;
            if area.y + need + b.ruled(notes) > area.bottom + 0.1 && need < b.floor - b.top {
                self.next(area, b, true)?;
            }
        }
        let mut sheet = Sheet {
            t,
            edge: &edge,
            grid: &grid,
            x: place(area),
            total,
        };
        let mut open: Vec<Open> = vec![];
        let mut one_page = true;
        for (i, row) in t.rows.iter().enumerate() {
            let mut h = laid[i].1;
            let fresh: Vec<Open> = laid[i]
                .0
                .iter()
                .enumerate()
                .map(|(k, l)| Open {
                    row: i,
                    cell: k,
                    top: 0.0,
                    past: 0.0,
                    chunks: l.chunks.clone(),
                    front: l.front.clone(),
                    h: l.h,
                    whole: true,
                    cut: false,
                })
                .collect();
            // Its cells wait here until a place for the row is found.
            let mut fresh = Some(fresh);
            loop {
                let room = area.bottom - area.y;
                let mut held = 0.0;
                if let Some(b) = body.as_deref() {
                    let list = fresh.as_ref().unwrap_or(&open).iter().chain(&open);
                    let ends = |o: &&Open| o.row + t.rows[o.row].cells[o.cell].rows <= i + 1 || i + 1 == t.rows.len();
                    let notes = list.filter(ends).flat_map(|o| &o.chunks).flat_map(|c| &c.notes);
                    held = self.held(notes, area.w, b)?;
                }
                // At the top of a page nothing is gained by waiting: long notes go on over the next pages.
                let top = body
                    .as_deref()
                    .is_some_and(|b| area.fresh || area.y <= b.top + tall + 1.0);
                let fits = h + held <= room + 0.05 || top && h <= room + 0.05 || body.is_none();
                if !fits {
                    let b = match body.as_deref_mut() {
                        Some(b) => b,
                        None => break,
                    };
                    let full = b.floor - b.top - if i >= heads { tall } else { 0.0 };
                    let list = fresh.as_ref().unwrap_or(&open);
                    // Every cell shows at least one line on this page, or the row moves as a whole.
                    // On a new page there is nothing to gain by waiting.
                    let waits = t.flows.is_some() && area.y > b.top + tall + 1.0;
                    let least = 1 + waits as usize;
                    let full_room = room;
                    let room = self.clear(&sheet, list, [area.y, room], area.w, b)?;
                    let room = if top && room < 12.0 { full_room } else { room };
                    let splits = list.iter().all(|o| {
                        let c = &t.rows[o.row].cells[o.cell];
                        lines(&o.chunks, least) - o.past + c.pad[0] + c.pad[2] <= room
                    }) && list.iter().any(|o| !o.chunks.is_empty());
                    let may = !row.whole && !row.exact && i >= heads && splits;
                    if (may && room > 12.0 && (h > full || room > 24.0)) || h > full && top && splits {
                        start(&mut fresh, &mut open, area.y);
                        let mut rest = 0.0f64;
                        for o in &mut open {
                            let kept = sheet.segment(o, area, area.y + room, false);
                            let c = &t.rows[o.row].cells[o.cell];
                            if o.row + c.rows == i + 1 {
                                rest = rest.max(kept + c.pad[0] + c.pad[2] + t.spacing);
                            }
                        }
                        let min = if row.height > 0.0 { row.height - room } else { 0.0 };
                        h = rest.max(min).max(1.0);
                        let low = area.y + room;
                        self.mentioned(low, area, b)?;
                        area.y = area.bottom.min(low);
                        area.fresh = false;
                        self.next(area, b, true)?;
                        one_page &= i == 0 && fresh.is_some();
                    } else if area.fresh || h > full && top {
                        // Taller than any page and not divisible: it is cut by the page.
                        if h > full && !row.exact {
                            self.ink.miss("table rows taller than a page");
                        }
                        start(&mut fresh, &mut open, area.y);
                        area.y += h;
                        area.fresh = false;
                        break;
                    } else {
                        for o in &mut open {
                            sheet.segment(o, area, area.y, false);
                        }
                        self.mentioned(area.y, area, b)?;
                        self.next(area, b, true)?;
                        one_page &= i == 0 && fresh.is_some();
                    }
                    sheet.x = place(area);
                    if i >= heads && heads > 0 && tall < (b.floor - b.top) * 0.5 {
                        let mut again: Vec<Open> = vec![];
                        for (j, r) in laid[..heads].iter().enumerate() {
                            again.extend(r.0.iter().enumerate().map(|(k, l)| Open {
                                row: j,
                                cell: k,
                                top: area.y,
                                past: 0.0,
                                chunks: l.chunks.iter().map(Chunk::repeated).collect(),
                                front: vec![Op::Tag {
                                    tag: 0,
                                    ops: l.front.clone(),
                                }],
                                h: l.h,
                                whole: true,
                                cut: false,
                            }));
                            area.y += r.1;
                            for o in &mut again {
                                if o.row + t.rows[o.row].cells[o.cell].rows == j + 1 {
                                    sheet.segment(o, area, area.y, true);
                                }
                            }
                        }
                    }
                    for o in &mut open {
                        o.top = area.y;
                    }
                    continue;
                }
                let alone = open.is_empty() && row.cells.iter().all(|c| c.rows == 1);
                start(&mut fresh, &mut open, area.y);
                if body.is_none() && alone && h > self.tall && !row.exact {
                    self.sliced(&sheet, &mut open, area, h);
                }
                area.y += h;
                area.fresh = false;
                break;
            }
            let (ended, stay): (Vec<Open>, Vec<Open>) = open
                .into_iter()
                .partition(|o| o.row + t.rows[o.row].cells[o.cell].rows <= i + 1 || i + 1 == t.rows.len());
            for mut o in ended {
                sheet.segment(&mut o, area, area.y, true);
            }
            if let Some(b) = body.as_deref_mut() {
                self.mentioned(area.y, area, b)?;
            }
            open = stay;
        }
        if one_page && t.frame.iter().any(Option::is_some) && t.spacing > 0.0 {
            // Only a table on one page has a frame of its own that is complete.
            let h: f64 = laid.iter().map(|r| r.1).sum();
            let mut ops = vec![];
            boxed(&mut ops, [sheet.x, area.y - h, sheet.x + total, area.y], &t.frame);
            if h <= area.y {
                area.chunks.push(Chunk {
                    y: area.y,
                    h: 0.0,
                    ops,
                    tied: false,
                    notes: vec![],
                });
            }
        }
        area.after = t.after;
        Ok(())
    }
    /// Places the notes of what was put on the page last.
    fn mentioned(&mut self, low: f64, area: &mut Area, b: &mut Body) -> Result<()> {
        let mut notes = vec![];
        for c in &mut area.chunks {
            notes.append(&mut c.notes);
        }
        self.footnotes(notes, low, area, b)
    }
    /// How much of the room below `top` a row can take, so that the notes of what is in it stand below it.
    fn clear(&mut self, s: &Sheet, list: &[Open], [top, room]: [f64; 2], width: f64, b: &Body) -> Result<f64> {
        if list.iter().flat_map(|o| &o.chunks).all(|c| c.notes.is_empty()) {
            return Ok(room);
        }
        // Where contents could end, from the top down. Each cell began at its own height.
        let mut ends = vec![room];
        let inner = |o: &Open| {
            let c = &s.t.rows[o.row].cells[o.cell];
            let from = if o.top > 0.0 { o.top - top } else { 0.0 };
            from + s.t.spacing + c.pad[0] + c.pad[2] + c.edges[0].map_or(0.0, |e| e.width)
        };
        for o in list {
            let from = inner(o);
            ends.extend(o.chunks.iter().map(|c| from + c.y - o.past + c.h).filter(|e| *e < room));
        }
        ends.sort_by(f64::total_cmp);
        let (mut lo, mut hi) = (0, ends.len());
        while lo < hi {
            let mid = (lo + hi) / 2;
            let kept = list.iter().flat_map(|o| &o.chunks[..s.keep(o, ends[mid] - inner(o))]);
            let held = self.held(kept.flat_map(|c| &c.notes), width, b)?;
            if ends[mid] + held <= room + 0.05 {
                lo = mid + 1;
            } else {
                hi = mid;
            }
        }
        Ok(lo.checked_sub(1).map_or(0.0, |k| ends[k]))
    }
    /// Writes a tall row of a table inside another in several pieces, so that a page can end between them.
    fn sliced(&self, sheet: &Sheet, open: &mut Vec<Open>, area: &mut Area, h: f64) {
        let (t, from) = (sheet.t, area.y);
        if open.iter().any(|o| !o.front.is_empty()) {
            // What floats is measured from the top of the whole cell.
            return;
        }
        let mut taken: Vec<(f64, f64, bool)> = vec![];
        let mut tops = vec![];
        for o in open.iter_mut() {
            let c = &t.rows[o.row].cells[o.cell];
            let above = t.spacing / 2.0 + c.pad[0] + c.edges[0].map_or(0.0, |e| e.width);
            // Its place in the row is that of the whole cell.
            let down = ((h - above - t.spacing / 2.0 - c.pad[2] - o.h) * c.valign).max(0.0);
            tops.push(from + above + down);
            taken.extend(o.chunks.iter().map(|k| {
                let y = from + above + down + k.y;
                (y, y + k.h, k.tied)
            }));
        }
        taken.sort_by(|a, b| a.0.total_cmp(&b.0));
        let (mut last, mut low, mut tied) = (from, f64::MIN, false);
        for (top, end, with) in taken {
            // Nothing stands across this height.
            if low <= top + 0.01 && !tied && low > last + self.tall / 4.0 {
                for (o, top) in open.iter_mut().zip(&tops) {
                    sheet.piece(o, area, [last, low], [last == from, false], *top);
                }
                last = low;
            }
            if end > low {
                (low, tied) = (end, with);
            }
        }
        if last > from {
            for (o, top) in open.iter_mut().zip(&tops) {
                sheet.piece(o, area, [last, from + h], [false, true], *top);
            }
            open.clear();
        }
    }
    /// Fills the pages of a whole document.
    pub fn story(ink: &'a mut Ink, story: &'a Story) -> Result<Vec<Page>> {
        let numbers = |b: &Block| uses_numbers(b, 0);
        let again =
            story.sections.iter().flat_map(|s| &s.blocks).any(numbers) || story.notes.iter().flatten().any(numbers);
        let mut me = Self::new(ink);
        me.notes = &story.notes;
        me.sections = &story.sections;
        me.mirrored = story.mirrored;
        me.collapse = story.collapse;
        me.env.pages = "1".into();
        let least = |t: f64, s: &Section| t.min((s.h - s.margin[0].abs() - s.margin[2].abs()) / 4.0);
        me.tall = story.sections.iter().fold(me.tall, least).max(10.0);
        let mut drafts = me.run(story)?;
        // Numbers of pages can move lines, which can move pages. It settles after a round or two.
        for _ in 0..if again { SETTLE } else { 0 } {
            let count = drafts.len().to_string();
            let mut places = HashMap::new();
            for d in &drafts {
                let format = story.sections.get(d.section).map_or("", |s| s.format.as_str());
                let label = numbered(d.number, format);
                named(&d.ops, &mut |n| {
                    places.entry(n.to_owned()).or_insert_with(|| label.clone());
                });
            }
            if me.env.pages == count && me.env.places == places {
                break;
            }
            me.env.pages = count;
            me.env.places = places;
            me.laid.clear();
            drafts = me.run(story)?;
        }
        me.dress(story, drafts)
    }
    fn run(&mut self, story: &Story) -> Result<Vec<Draft>> {
        let mut b = Body {
            pages: vec![],
            section: 0,
            column: 0,
            columns: vec![],
            top: 0.0,
            floor: 0.0,
            low: 0.0,
            notes: vec![],
            noted: 0.0,
            waiting: vec![],
            placed: HashSet::new(),
            cap: None,
            divided: false,
        };
        let mut area = Area::new(0.0, 0.0, 1.0, 1.0);
        for (i, s) in story.sections.iter().enumerate() {
            let old = i.checked_sub(1).map(|i| &story.sections[i]);
            let same = matches!(s.start, Start::Same | Start::Column)
                && old.is_some_and(|o| (o.w - s.w).abs() < 1.0 && (o.h - s.h).abs() < 1.0);
            b.section = i;
            if same {
                let next = columns(s);
                let kept = (b.columns == next && next.len() == 1).then(|| (std::mem::take(&mut b.notes), b.noted));
                let taken = b.noted;
                let after = area.after;
                self.close(&mut area, &mut b);
                match kept {
                    Some((n, h)) => (b.notes, b.noted) = (n, h),
                    // Notes of the part above stay at the foot of the page.
                    None => b.floor -= taken,
                }
                // Several columns all start below the distance the text above asked for.
                let several = next.len() > 1;
                let low = b.low + if several { after } else { 0.0 };
                b.columns = next;
                b.divided = s.divided;
                b.column = 0;
                b.top = low;
                if low > b.floor - 12.0 {
                    self.next_page(&mut area, &mut b)?;
                } else {
                    let (x, w) = b.columns[0];
                    area = Area::new(x, low, w, b.floor - b.noted);
                    area.after = if several { 0.0 } else { after };
                    // The paragraph before the break already asked for its distance.
                    area.fresh = low <= b.top && b.pages.last().is_some_and(|p| p.ops.is_empty());
                }
                if let (Some(n), Some(p)) = (s.number, b.pages.last_mut()) {
                    if p.ops.is_empty() {
                        p.number = n;
                    }
                }
            } else {
                if !b.pages.is_empty() {
                    self.close(&mut area, &mut b);
                }
                let mut n = s.number.unwrap_or_else(|| b.pages.last().map_or(1, |p| p.number + 1));
                let odd = n % 2 != 0;
                if s.start == Start::Even && odd || s.start == Start::Odd && !odd {
                    if s.number.is_none() {
                        n += 1;
                    }
                    if let Some(o) = old {
                        b.pages.push(Draft {
                            w: o.w,
                            h: o.h,
                            section: usize::MAX,
                            number: n - 1,
                            ..Default::default()
                        });
                    }
                }
                b.pages.push(Draft {
                    section: i,
                    number: n,
                    first: true,
                    ..Default::default()
                });
                b.cap = None;
                self.begin(&mut area, &mut b)?;
            }
            let next = story.sections.get(i + 1);
            let balance = b.columns.len() > 1 && next.is_some_and(|n| n.start == Start::Same);
            if !balance {
                self.blocks(&s.blocks, &mut area, Some(&mut b))?;
                self.close_low(&area, &mut b);
                continue;
            }
            // Columns before a break on the same page end at about the same height.
            let before = (area.clone(), b.clone());
            self.blocks(&s.blocks, &mut area, Some(&mut b))?;
            // Only the last page of a section that is not too long is worth the work.
            let page = b.pages.len();
            if page - before.1.pages.len() < 40 {
                let (mut lo, mut hi) = (b.top, b.floor);
                for _ in 0..9 {
                    let mid = (lo + hi) / 2.0;
                    let (mut a, mut c) = before.clone();
                    c.cap = Some((page, mid));
                    if page == before.1.pages.len() {
                        a.bottom = mid.min(a.bottom);
                    }
                    self.blocks(&s.blocks, &mut a, Some(&mut c))?;
                    if c.pages.len() == page && a.y <= mid + 0.1 {
                        hi = mid;
                        (area, b) = (a, c);
                    } else {
                        lo = mid;
                    }
                }
                b.cap = None;
            }
            self.close_low(&area, &mut b);
        }
        if !b.pages.is_empty() {
            self.close(&mut area, &mut b);
        }
        while !b.waiting.is_empty() && b.pages.len() < PAGES {
            self.turn(&mut area, &mut b)?;
            self.close(&mut area, &mut b);
        }
        Ok(b.pages)
    }
    fn close_low(&mut self, area: &Area, b: &mut Body) {
        b.low = b.low.max(area.y + area.after);
    }
    /// Adds headers, footers and page decoration once the number of pages is known.
    fn dress(&mut self, story: &Story, drafts: Vec<Draft>) -> Result<Vec<Page>> {
        let mut out = vec![];
        self.env.pages = drafts.len().to_string();
        self.depth = 0;
        let mut under = String::new();
        for d in drafts {
            let mut ops = vec![];
            // The first heading of a page names it. Without one the page goes on under the last heading.
            let mut own = vec![];
            headings(&d.ops, &mut own);
            self.env.section = own.first().unwrap_or(&under).clone();
            if let Some(l) = own.pop() {
                under = l;
            }
            let Some(s) = story.sections.get(d.section) else {
                out.push(Page { w: d.w, h: d.h, ops });
                continue;
            };
            if let Some(c) = s.back {
                ops.push(Op::fill(0.0, 0.0, d.w, d.h, c));
            }
            self.env.page = numbered(d.number, &s.format);
            let which = variant(s, d.first, d.number, story.mirrored);
            let (x, w) = (s.margin[3], s.w - s.margin[1] - s.margin[3]);
            let paper = Paper::of(s);
            for (b, top) in [(&s.headers[which], true), (&s.footers[which], false)] {
                let Some(b) = b else { continue };
                let h = if top { 0.0 } else { self.boxed(b, w)?.1 };
                let y = if top { s.header } else { s.h - s.footer - h };
                let mut a = Area::new(x, y, w.max(1.0), f64::INFINITY);
                self.paper = Some(paper);
                let r = self.blocks(b, &mut a, None);
                self.paper = None;
                r?;
                ops.extend(a.ops());
            }
            ops.extend(d.behind);
            if s.edges.iter().any(Option::is_some) {
                let gap = |i: usize| s.edges[i].map_or(0.0, |e| e.gap);
                let r = if s.edges_from_text {
                    let m = paper.margin;
                    [m[3] - gap(3), m[0] - gap(0), s.w - m[1] + gap(1), s.h - m[2] + gap(2)]
                } else {
                    [gap(3), gap(0), s.w - gap(1), s.h - gap(2)]
                };
                boxed(&mut ops, r, &s.edges);
            }
            if s.valign > 0.0 {
                let (top, floor) = self.edges(s, d.number, d.first)?;
                let down = ((floor - d.low.max(top)) * s.valign).max(0.0);
                ops.push(Op::moved(0.0, down, d.ops));
            } else {
                ops.extend(d.ops);
            }
            ops.extend(d.front);
            out.push(Page { w: d.w, h: d.h, ops });
        }
        Ok(out)
    }
}
/// Where the first lines with something on them end, with all that has to stay with them.
fn lines(chunks: &[Chunk], count: usize) -> f64 {
    let mut left = count;
    let mut low = 0.0;
    for k in chunks.iter().filter(|k| k.h > 0.0) {
        low = k.y + k.h;
        left = left.saturating_sub(1);
        if left == 0 && !k.tied {
            break;
        }
    }
    low
}
/// An arrow around the corner before a line that belongs to the one above.
fn hook(x: f64, y: f64, size: f64, colour: Rgb) -> Op {
    let (r, a) = (x + size, size * 0.3);
    Op::Path {
        path: vec![
            Seg::M(x, y - size * 0.8),
            Seg::L(x, y),
            Seg::L(r, y),
            Seg::M(r - a, y - a),
            Seg::L(r, y),
            Seg::L(r - a, y + a),
        ],
        fill: None,
        stroke: Some(Stroke {
            colour,
            alpha: 1.0,
            width: (size * 0.12).max(0.4),
            ..Default::default()
        }),
    }
}
fn triangle(x: f64, y: f64, tall: f64, colour: Rgb) -> Op {
    Op::Path {
        path: vec![
            Seg::M(x - 3.0, y + tall),
            Seg::L(x + 3.0, y + tall),
            Seg::L(x, y),
            Seg::Z,
        ],
        fill: Some(Fill::Flat(colour, 1.0)),
        stroke: None,
    }
}
/// Room for the line above footnotes.
const RULE: f64 = 10.0;
/// Text goes to the next page when notes leave less room than this.
const LEAST: f64 = 24.0;

fn start(fresh: &mut Option<Vec<Open>>, open: &mut Vec<Open>, y: f64) {
    for mut o in fresh.take().into_iter().flatten() {
        o.top = y;
        open.push(o);
    }
}
fn columns(s: &Section) -> Vec<(f64, f64)> {
    let (x, w) = (s.margin[3], (s.w - s.margin[1] - s.margin[3]).max(12.0));
    if s.columns.len() < 2 {
        return vec![(x, w)];
    }
    let mut at = x;
    let mut v: Vec<(f64, f64)> = s
        .columns
        .iter()
        .take(45)
        .map(|c| {
            let own = (at, c.0.max(4.0));
            at += c.0 + c.1;
            own
        })
        .collect();
    if s.rtl {
        for c in &mut v {
            c.0 = x + w - (c.0 - x) - c.1;
        }
    }
    v
}
/// Which header a page has: the ordinary one, that of first pages or that of even pages.
fn variant(s: &Section, first: bool, number: i64, mirrored: bool) -> usize {
    if first && s.first {
        1
    } else if mirrored && number % 2 == 0 {
        2
    } else {
        0
    }
}
/// A number in the style of a page number or a list.
pub fn numbered(n: i64, format: &str) -> String {
    let letters = |a: u8| {
        let k = (n - 1).max(0);
        ((a + (k % 26) as u8) as char)
            .to_string()
            .repeat((k / 26 + 1).min(20) as usize)
    };
    let small = u32::try_from(n).ok().filter(|n| (1..5000).contains(n));
    match format {
        "upperRoman" | "lowerRoman" => {
            small.map_or(n.to_string(), |n| ff_core::pages::roman(n, format == "upperRoman"))
        }
        "upperLetter" if n > 0 => letters(b'A'),
        "lowerLetter" if n > 0 => letters(b'a'),
        "decimalZero" => format!("{n:02}"),
        "numberInDash" => format!("- {n} -"),
        "ordinal" => {
            let end = match (n % 10, n % 100) {
                (_, 11..=13) => "th",
                (1, _) => "st",
                (2, _) => "nd",
                (3, _) => "rd",
                _ => "th",
            };
            format!("{n}{end}")
        }
        "none" => String::new(),
        _ => n.to_string(),
    }
}
fn title(p: &Para) -> String {
    let mut s = String::new();
    for x in &p.pieces {
        match x {
            Piece::Text(t, _) => s += t,
            Piece::Tab(_) | Piece::Break(_) => s.push(' '),
            _ => {}
        }
    }
    s.split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .chars()
        .take(300)
        .collect()
}
/// Whether a text depends on numbers of pages that come later.
fn uses_numbers(b: &Block, depth: usize) -> bool {
    match b {
        Block::Para(p) => p
            .pieces
            .iter()
            .any(|x| matches!(x, Piece::Number(Number::Pages | Number::PageOf(..), _))),
        Block::Table(t) if depth < NESTED => {
            let mut cells = t.rows.iter().flat_map(|r| &r.cells);
            cells.any(|c| c.blocks.iter().any(|b| uses_numbers(b, depth + 1)))
        }
        _ => false,
    }
}
/// Words of the main headings, in reading order.
fn headings(ops: &[Op], out: &mut Vec<String>) {
    for o in ops {
        match o {
            Op::Heading {
                level: 1 | 2, title, ..
            } => out.push(short(title)),
            Op::Group { ops, .. } | Op::Tag { ops, .. } => headings(ops, out),
            _ => {}
        }
    }
}
fn short(t: &str) -> String {
    let mut s: String = t.chars().take(60).collect();
    if s.len() < t.len() {
        s.push('…');
    }
    s
}
fn named(ops: &[Op], f: &mut dyn FnMut(&str)) {
    for o in ops {
        match o {
            Op::Place { name, .. } => f(name),
            Op::Group { ops, .. } | Op::Tag { ops, .. } => named(ops, f),
            _ => {}
        }
    }
}
/// Draws the sides of a box: top, right, bottom, left.
pub fn boxed(out: &mut Vec<Op>, [l, t, r, b]: [f64; 4], edges: &[Option<Edge>; 4]) {
    let sides = [(l, t, r, t), (r, t, r, b), (l, b, r, b), (l, t, l, b)];
    for (e, (x0, y0, x1, y1)) in edges.iter().zip(sides) {
        if let Some(e) = e {
            side(out, e, x0, y0, x1, y1);
        }
    }
}
/// One straight line, across or down.
pub fn side(out: &mut Vec<Op>, e: &Edge, x0: f64, y0: f64, x1: f64, y1: f64) {
    if e.width <= 0.0 || e.rule == Rule::None {
        return;
    }
    let w = e.width;
    let mut line = |d: f64, width: f64, dash: Vec<f64>| {
        let across = (y1 - y0).abs() < (x1 - x0).abs();
        // Ends reach over the corner, so that boxes are closed.
        let (h, (dx, dy)) = (w / 2.0, if across { (0.0, d) } else { (d, 0.0) });
        let (ex, ey) = if across { (h, 0.0) } else { (0.0, h) };
        out.push(Op::Path {
            path: vec![Seg::M(x0 + dx - ex, y0 + dy - ey), Seg::L(x1 + dx + ex, y1 + dy + ey)],
            fill: None,
            stroke: Some(Stroke {
                colour: e.colour,
                alpha: 1.0,
                width,
                dash,
                round: false,
            }),
        });
    };
    match e.rule {
        Rule::Double => {
            line(-w / 3.0, w / 3.0, vec![]);
            line(w / 3.0, w / 3.0, vec![]);
        }
        Rule::Dotted => line(0.0, w, vec![w, w]),
        Rule::Dashed => line(0.0, w, vec![w * 4.0, w * 2.0]),
        _ => line(0.0, w, vec![]),
    }
}

/// The lines between cells. Where two cells disagree the heavier line is drawn.
struct Grid {
    across: HashMap<(usize, usize), Edge>,
    down: HashMap<(usize, usize), Edge>,
}
fn heavier(m: &mut HashMap<(usize, usize), Edge>, at: (usize, usize), e: Option<Edge>) {
    let Some(e) = e.filter(|e| e.width > 0.0 && e.rule != Rule::None) else {
        return;
    };
    let dark = |c: [u8; 3]| c.iter().map(|v| *v as u32).sum::<u32>();
    match m.get(&at) {
        Some(o) if o.width > e.width || o.width == e.width && dark(o.colour) <= dark(e.colour) => {}
        _ => {
            m.insert(at, e);
        }
    }
}
impl Grid {
    fn new(t: &Table) -> Self {
        let mut g = Self {
            across: HashMap::new(),
            down: HashMap::new(),
        };
        if t.spacing > 0.0 {
            return g;
        }
        let n = t.grid.len();
        for (i, r) in t.rows.iter().enumerate() {
            for c in &r.cells {
                let end = (c.col + c.span).min(n);
                let low = (i + c.rows).min(t.rows.len());
                for k in c.col..end {
                    heavier(&mut g.across, (i, k), c.edges[0]);
                    heavier(&mut g.across, (low, k), c.edges[2]);
                }
                for k in i..low {
                    let (l, r) = if t.rtl {
                        (c.edges[1], c.edges[3])
                    } else {
                        (c.edges[3], c.edges[1])
                    };
                    heavier(&mut g.down, (k, c.col), l);
                    heavier(&mut g.down, (k, end), r);
                }
            }
        }
        g
    }
}
struct Sheet<'t> {
    t: &'t Table,
    edge: &'t [f64],
    grid: &'t Grid,
    x: f64,
    total: f64,
}
impl Sheet<'_> {
    /// Left and right side of a cell.
    fn sides(&self, c: &Cell) -> [f64; 2] {
        let gap = self.t.spacing / 2.0;
        let end = (c.col + c.span).min(self.edge.len() - 1);
        let (a, b) = (self.at(c.col.min(end)), self.at(end));
        [a.min(b) + gap, a.max(b) - gap]
    }
    fn at(&self, k: usize) -> f64 {
        let e = self.edge[k];
        self.x + if self.t.rtl { self.total - e } else { e }
    }
    /// The background of a cell between two heights.
    fn ground(&self, c: &Cell, [top, low]: [f64; 2]) -> Option<Op> {
        let [l, r] = self.sides(c);
        let area = [l, top, r - l, low - top];
        let fill = match c.back.clone().filter(|_| low > top)? {
            Fill::Shade {
                stops, angle, alpha, ..
            } => Fill::Shade {
                stops,
                angle,
                alpha,
                area,
            },
            f => f,
        };
        Some(Op::Path {
            path: oblong(l, top, r - l, low - top),
            fill: Some(fill),
            stroke: None,
        })
    }
    /// The lines around a cell between two heights: at its sides, and above and below where they are wanted.
    fn lines(&self, o: &Open, [top, low]: [f64; 2], [above, below]: [bool; 2], last: bool) -> Vec<Op> {
        let t = self.t;
        let c = &t.rows[o.row].cells[o.cell];
        let mut ops = vec![];
        if t.spacing > 0.0 {
            let [l, r] = self.sides(c);
            let [a, b, d, e] = c.edges;
            let edges = [a.filter(|_| above), b, d.filter(|_| below), e];
            boxed(&mut ops, [l, top, r, low], &edges);
            return ops;
        }
        let end = (c.col + c.span).min(self.edge.len() - 1);
        let col = c.col.min(end);
        // A cell that is cut by the page is closed there.
        let (up, down) = (o.row, (o.row + c.rows).min(t.rows.len()));
        let across = &self.grid.across;
        for k in col..end {
            let (a, b) = (self.at(k).min(self.at(k + 1)), self.at(k).max(self.at(k + 1)));
            if let Some(e) = across.get(&(up, k)).filter(|_| above) {
                side(&mut ops, e, a, top, b, top);
            }
            let e = across
                .get(&(down, k))
                .or_else(|| across.get(&(up, k)).filter(|_| !last));
            if let Some(e) = e.filter(|_| below) {
                side(&mut ops, e, a, low, b, low);
            }
        }
        for k in [col, end] {
            if let Some(e) = self.grid.down.get(&(o.row, k)) {
                side(&mut ops, e, self.at(k), top, self.at(k), low);
            }
        }
        ops
    }
    /// Draws a cell between two heights inside of it. Its contents began at `start` and stay where they are.
    fn piece(&self, o: &mut Open, area: &mut Area, [from, until]: [f64; 2], ends: [bool; 2], start: f64) {
        let c = &self.t.rows[o.row].cells[o.cell];
        let gap = |end: bool| if end { self.t.spacing / 2.0 } else { 0.0 };
        let (top, low) = (from + gap(ends[0]), until - gap(ends[1]));
        let above = |k: &&Chunk| ends[1] || start + k.y < until - 0.005;
        let keep = o.chunks.iter().take_while(above).count();
        // Two pieces of one colour overlap a little, or a thin line would shine through.
        let solid = matches!(c.back, Some(Fill::Flat(_, a)) if a >= 0.995);
        let over = if solid && !ends[1] { 0.4 } else { 0.0 };
        let mut ops: Vec<Op> = self.ground(c, [top, low + over]).into_iter().collect();
        let (mut words, mut notes) = (vec![], vec![]);
        for k in o.chunks.drain(..keep) {
            words.extend(k.ops);
            notes.extend(k.notes);
        }
        ops.push(Op::moved(self.sides(c)[0] + c.pad[3], start, words));
        ops.extend(self.lines(o, [top, low], ends, ends[1]));
        area.chunks.push(Chunk {
            y: from,
            h: until - from,
            ops,
            tied: false,
            notes,
        });
    }
    /// How many pieces of a cell stand on this page when its contents have this height.
    fn keep(&self, o: &Open, inner: f64) -> usize {
        let fits = |k: &&Chunk| k.y - o.past + k.h <= inner + 0.05;
        let mut keep = o.chunks.iter().take_while(fits).count();
        // The last line goes with the one before it, and a title with its text.
        if self.t.flows.is_some() && keep > 2 && keep + 1 == o.chunks.len() {
            keep -= 1;
        }
        while keep > 1 && keep < o.chunks.len() && o.chunks[keep - 1].tied {
            keep -= 1;
        }
        keep
    }
    /// Draws a cell down to a height. What does not fit stays for the next page, and its height is returned.
    fn segment(&self, o: &mut Open, area: &mut Area, until: f64, last: bool) -> f64 {
        let (t, row) = (self.t, &self.t.rows[o.row]);
        let c = &row.cells[o.cell];
        let gap = t.spacing / 2.0;
        let [l, r] = self.sides(c);
        let (top, low) = (o.top + gap, until - gap);
        let mut ops: Vec<Op> = self.ground(c, [top, low]).into_iter().collect();
        let line = c.edges[0].map_or(0.0, |e| e.width);
        let inner = low - top - c.pad[0] - c.pad[2] - line;
        let (mut words, mut notes) = (vec![], vec![]);
        let mut rest = 0.0;
        let past = o.past;
        if last {
            for c in std::mem::take(&mut o.chunks) {
                words.extend(c.ops);
                notes.extend(c.notes);
            }
            words.append(&mut o.front);
        } else {
            let more = o.chunks.split_off(self.keep(o, inner));
            for c in std::mem::replace(&mut o.chunks, more) {
                words.extend(c.ops);
                notes.extend(c.notes);
            }
            if let Some(first) = o.chunks.first().map(|c| c.y) {
                rest = (o.h + past - first).max(0.0);
                o.past = first;
            }
        }
        let down = if last && o.whole {
            ((inner - o.h) * c.valign).max(0.0)
        } else {
            0.0
        };
        if !words.is_empty() {
            let text = Op::moved(l + c.pad[3], top + c.pad[0] + line + down - past, words);
            ops.push(if row.exact && o.h > inner + 1.0 {
                Op::Group {
                    m: Matrix::ID,
                    clip: Some(oblong(l, top, r - l, low - top)),
                    ops: vec![text],
                }
            } else {
                text
            });
        }
        ops.extend(self.lines(o, [top, low], [true; 2], last));
        if let Some(colour) = t.flows {
            // Small triangles say that the text goes on, or began before.
            let mid = (l + r) / 2.0;
            if !last && rest > 0.0 {
                ops.push(triangle(mid, low - 1.2, -3.0, colour));
            }
            if o.cut {
                ops.push(triangle(mid, top + 1.2, 3.0, colour));
            }
        }
        o.cut = !last && rest > 0.0;
        o.whole = false;
        o.h = rest;
        area.chunks.push(Chunk {
            y: o.top,
            h: until - o.top,
            ops,
            tied: false,
            notes,
        });
        rest
    }
}
