//! Charts, drawn from the numbers that are stored with them. Nothing is worked out that the file does not hold.
use super::{
    drawing::{ellipse, Frame, Paint, Pen, Shape, EMU},
    flow::{Block, Press},
    ink::{oblong, Fill, Op, Seg, Stroke},
    lines::{Align, Para, Piece},
    numbers,
    pack::{on, tree, El, Pack, Step},
    shapes::{Body, Letters, Scene},
};
use ff_core::Result;
use ff_pdf::geom::Matrix;
use std::{
    collections::{BTreeMap, HashMap},
    f64::consts::{PI, TAU},
    rc::Rc,
};
/// The number, the words and the format of a cell.
type Cell = (Option<f64>, String, usize);

const MOST_SERIES: usize = 255;
const MOST_POINTS: usize = 32_000;
/// Points of a whole chart, and words written beside them.
const MOST_IN_ALL: usize = 200_000;
const MOST_LABELS: usize = 2_000;

type Point = (f64, f64);
/// Left, top, right, bottom.
type Rect = [f64; 4];

#[derive(Debug, Clone, Copy, PartialEq)]
enum Kind {
    Bar,
    Line,
    Area,
    Pie,
    Scatter,
    Bubble,
    Radar,
}
#[derive(Debug, Clone, Copy, PartialEq)]
enum Stack {
    No,
    Sum,
    Share,
}
/// Names or numbers of a series.
#[derive(Debug, Clone, Default)]
struct Data {
    nums: Vec<Option<f64>>,
    text: Vec<String>,
    /// Outer levels of names: where each begins, and its name.
    outer: Vec<Vec<(usize, String)>>,
    code: String,
    numeric: bool,
}
impl Data {
    /// What is written for one place.
    fn name(&self, i: usize, code: Option<&str>) -> String {
        if self.numeric {
            let code = code.unwrap_or(&self.code);
            self.nums
                .get(i)
                .copied()
                .flatten()
                .map_or(String::new(), |v| shown(v, code))
        } else {
            self.text.get(i).cloned().unwrap_or_default()
        }
    }
    fn len(&self) -> usize {
        self.nums.len().max(self.text.len())
    }
}
fn shown(v: f64, code: &str) -> String {
    let s = numbers::show(v, if code.is_empty() { "General" } else { code }, false);
    s.text.trim().to_owned()
}

struct Series<'a, 'i> {
    index: usize,
    name: String,
    cats: Data,
    vals: Data,
    sizes: Data,
    look: Shape,
    el: El<'a, 'i>,
    /// Points that look different.
    points: HashMap<usize, Shape>,
}
struct Group<'a, 'i> {
    kind: Kind,
    stack: Stack,
    level: bool,
    el: El<'a, 'i>,
    axes: Vec<String>,
    series: Vec<Series<'a, 'i>>,
    varied: bool,
}
struct Axis<'a, 'i> {
    el: El<'a, 'i>,
    id: String,
    letters: Letters,
    shown: bool,
    /// Its numbers or names run from left to right.
    level: bool,
    scale: Scale,
    ticks: Vec<(f64, String)>,
    title: Option<Words>,
    /// Room its words take beside the line.
    room: f64,
    turned: bool,
}
#[derive(Debug, Clone, Default)]
struct Scale {
    min: f64,
    max: f64,
    log: Option<f64>,
    back: bool,
    /// Number of names; zero for a scale of numbers.
    slots: usize,
    /// Names stand in the middle of their slot.
    middle: bool,
    /// Ends that nobody set. They move out to the next mark.
    free: [Option<f64>; 2],
    /// Days, months or years, with their first one.
    dates: Option<(char, i64)>,
}
impl Scale {
    /// Share of the way along the axis.
    fn at(&self, v: f64) -> f64 {
        let f = |v: f64| self.log.map_or(v, |b| v.max(f64::MIN_POSITIVE).ln() / b.ln());
        let (a, b) = (f(self.min), f(self.max));
        let k = if b > a { (f(v) - a) / (b - a) } else { 0.5 };
        let k = if k.is_finite() { k.clamp(-100.0, 100.0) } else { 0.0 };
        if self.back {
            1.0 - k
        } else {
            k
        }
    }
    fn slot(&self, i: f64) -> f64 {
        let n = self.slots.max(1) as f64;
        let k = if self.middle {
            (i + 0.5) / n
        } else if self.slots > 1 {
            i / (n - 1.0)
        } else {
            0.5
        };
        if self.back {
            1.0 - k
        } else {
            k
        }
    }
    /// Place of the point with a number, which may be a day.
    fn place(&self, i: usize, cats: &Data) -> f64 {
        match self.dates {
            Some((unit, first)) => {
                let d = cats.nums.get(i).copied().flatten();
                self.slot(d.map_or(i as i64, |d| count(d, unit) - first) as f64)
            }
            None => self.slot(i as f64),
        }
    }
    /// Where the other axis crosses this one.
    fn crossing(&self, other: El) -> f64 {
        let edge = |end: bool| if end != self.back { 1.0 } else { 0.0 };
        let at = other.kid("crossesAt").and_then(|c| c.number("val"));
        if self.slots > 0 {
            return match (at, other.kid("crosses").and_then(|c| c.at("val"))) {
                (Some(n), _) if n > 1.0 && self.dates.is_none() => self.slot(n - if self.middle { 1.5 } else { 1.0 }),
                (_, Some("max")) => edge(true),
                _ => edge(false),
            };
        }
        match (at, other.kid("crosses").and_then(|c| c.at("val"))) {
            (Some(v), _) => self.at(v.clamp(self.min, self.max)),
            (_, Some("max")) => edge(true),
            (_, Some("min")) => edge(false),
            _ => self.at(0f64.clamp(self.min, self.max)),
        }
    }
}
struct Words {
    ops: Vec<Op>,
    w: f64,
    h: f64,
}
impl Words {
    fn at(self, x: f64, y: f64) -> Op {
        Op::moved(x, y, self.ops)
    }
    /// Turned to read upwards, with its box starting at a place.
    fn upwards(self, x: f64, y: f64) -> Op {
        Op::Group {
            m: Matrix([0.0, -1.0, 1.0, 0.0, x, y + self.w]),
            clip: None,
            ops: self.ops,
        }
    }
}

fn val<'a, 'i: 'a>(e: El<'a, 'i>, name: &str) -> Option<&'a str> {
    e.kid(name)?.at("val")
}
fn num(e: El, name: &str) -> Option<f64> {
    let v = e.kid(name)?.at("val")?.trim().parse::<f64>().ok()?;
    Some(v).filter(|v| v.is_finite() && v.abs() < 1e300)
}
fn yes(e: El, name: &str) -> bool {
    e.kid(name).is_some_and(|k| k.at("val").is_none_or(on))
}

/// Draws a chart into a box that starts at zero. Nothing when it can't be read.
pub fn draw(scene: &mut Scene, part: &str, w: f64, h: f64) -> Result<Option<Vec<Op>>> {
    let Some(text) = scene.pack.text(part) else {
        return Ok(None);
    };
    let Ok(d) = tree(&text) else { return Ok(None) };
    let root = d.root_element();
    if !root.is("chartSpace") || w < 8.0 || h < 8.0 {
        return Ok(None);
    }
    let Some(chart) = root.kid("chart") else {
        return Ok(None);
    };
    let own = Rc::new(scene.pack.rels(part));
    let outer = std::mem::replace(&mut scene.rels, own.clone());
    let book = if part.starts_with("xl/") {
        looked_up(scene.pack, chart)
    } else {
        HashMap::new()
    };
    let r = Plot { scene, book, labels: 0 }.chart(root, chart, w, h, part.starts_with("xl/"));
    let r = r.and_then(|r| {
        let Some(mut ops) = r else { return Ok(None) };
        if let Some(p) = root
            .kid("userShapes")
            .and_then(|u| u.rel("id"))
            .and_then(|i| own.get(i))
        {
            ops.extend(over(scene, &p.target, w, h)?);
        }
        Ok(Some(ops))
    });
    scene.rels = outer;
    r
}
/// Shapes that were drawn on top of a chart. They are placed by shares of its size.
fn over(scene: &mut Scene, part: &str, w: f64, h: f64) -> Result<Vec<Op>> {
    let mut out = vec![];
    let Some(t) = scene.pack.text(part) else { return Ok(out) };
    let Ok(d) = tree(&t) else { return Ok(out) };
    scene.rels = Rc::new(scene.pack.rels(part));
    for a in d.root_element().children().filter(|a| a.is_element()).take(1000) {
        let spot = |k: &str| {
            let p = a.kid(k)?;
            let n = |k: &str| p.kid(k)?.words().trim().parse::<f64>().ok().filter(|v| v.abs() < 10.0);
            Some((n("x")? * w, n("y")? * h))
        };
        let Some((x, y)) = spot("from") else { continue };
        let size = spot("to").map(|t| (t.0 - x, t.1 - y)).or_else(|| {
            let e = a.kid("ext")?;
            Some((e.number("cx")? / EMU, e.number("cy")? / EMU))
        });
        let Some((w, h)) = size.filter(|s| s.0 >= 0.0 && s.1 >= 0.0) else {
            continue;
        };
        scene.placed = Some(Frame {
            w,
            h,
            ..Default::default()
        });
        let ops = scene.tree(a, &|_| None, 1)?;
        scene.placed = None;
        out.push(Op::moved(x, y, ops));
    }
    Ok(out)
}

// ---- the numbers ----

/// Cells of a workbook by the formula that asks for them.
type Book = HashMap<String, Data>;

/// Reads the cells a chart points at. Some programs store only the address, not the numbers.
fn looked_up(pack: &mut Pack, chart: El) -> Book {
    let mut wanted: BTreeMap<String, Vec<(String, [usize; 4])>> = BTreeMap::new();
    for r in chart.descendants().filter(|d| d.is("numRef") || d.is("strRef")) {
        if r.kid("numCache").is_some() || r.kid("strCache").is_some() {
            continue;
        }
        let Some(f) = r.kid("f").map(|f| f.words()) else {
            continue;
        };
        let Some((sheet, cells)) = f.trim().rsplit_once('!') else {
            continue;
        };
        let name = match sheet.strip_prefix('\'').and_then(|s| s.strip_suffix('\'')) {
            Some(s) => s.replace("''", "'"),
            None => sheet.to_owned(),
        };
        let Some(a) = super::xlsx::area(&cells.replace('$', "")) else {
            continue;
        };
        let one_line = a[0] == a[2] || a[1] == a[3];
        if one_line && a[2] - a[0] < MOST_POINTS && a[3] - a[1] < MOST_POINTS {
            let v = wanted.entry(name.to_lowercase()).or_default();
            if v.len() < 2 * MOST_SERIES && !v.iter().any(|x| x.0 == f) {
                v.push((f, a));
            }
        }
    }
    let mut out = Book::new();
    if wanted.is_empty() {
        return out;
    }
    let _ = fill(pack, &wanted, &mut out);
    out
}
fn fill(pack: &mut Pack, wanted: &BTreeMap<String, Vec<(String, [usize; 4])>>, out: &mut Book) -> Option<()> {
    let main = pack.rels("").into_values().find(|r| r.kind == "officeDocument")?.target;
    let rels = pack.rels(&main);
    let part = |k: &str| {
        rels.values()
            .find(|r| r.kind == k && !r.outside)
            .map(|r| r.target.clone())
    };
    let text = pack.text(&main)?;
    let d = tree(&text).ok()?;
    let mut sheets: HashMap<String, String> = HashMap::new();
    for s in d.root_element().kid("sheets")?.kids("sheet") {
        if let Some(r) = s.rel("id").and_then(|i| rels.get(i)) {
            sheets.insert(s.at("name").unwrap_or("").to_lowercase(), r.target.clone());
        }
    }
    // Only the formats, so that days are not shown as numbers.
    let mut codes: Vec<String> = vec![];
    if let Some(t) = part("styles").and_then(|p| pack.text(&p)) {
        let d = tree(&t).ok()?;
        let e = d.root_element();
        let own: HashMap<i64, String> = e
            .kid("numFmts")
            .into_iter()
            .flat_map(|n| n.kids("numFmt"))
            .filter_map(|n| Some((n.whole("numFmtId")?, n.at("formatCode")?.to_owned())))
            .collect();
        codes = e
            .kid("cellXfs")
            .into_iter()
            .flat_map(|x| x.kids("xf"))
            .map(|x| {
                let id = x.whole("numFmtId").unwrap_or(0);
                own.get(&id)
                    .cloned()
                    .unwrap_or_else(|| numbers::built_in(id).to_owned())
            })
            .collect();
    }
    let mut strings: Option<Vec<String>> = None;
    for (name, list) in wanted {
        let Some(t) = sheets.get(name).filter(|_| pack.roomy()).and_then(|p| pack.text(p)) else {
            continue;
        };
        let d = tree(&t).ok()?;
        let mut found: Vec<BTreeMap<usize, Cell>> = vec![BTreeMap::new(); list.len()];
        let mut hidden = vec![];
        let mut row = 0;
        for r in d
            .root_element()
            .kid("sheetData")
            .into_iter()
            .flat_map(|d| d.kids("row"))
        {
            row = r.whole("r").map_or(row + 1, |v| v.max(1) as usize);
            let y = row - 1;
            let here: Vec<usize> = (0..list.len())
                .filter(|i| list[*i].1[0] <= y && y <= list[*i].1[2])
                .collect();
            if here.is_empty() {
                continue;
            }
            if r.at("hidden").is_some_and(on) {
                hidden.push(y);
            }
            let mut col = 0;
            for c in r.kids("c") {
                let x = c.at("r").and_then(super::xlsx::cell_at).map_or(col, |a| a.1);
                col = x + 1;
                for i in &here {
                    let a = list[*i].1;
                    if x < a[1] || x > a[3] {
                        continue;
                    }
                    let v = c.kid("v").map(|v| v.words()).unwrap_or_default();
                    let text = match c.at("t") {
                        Some("s") => {
                            if strings.is_none() {
                                let t = part("sharedStrings").and_then(|p| pack.text(&p)).unwrap_or_default();
                                strings = Some(tree(&t).map_or(vec![], |d| {
                                    let e = d.root_element();
                                    e.kids("si").map(|s| s.words()).collect()
                                }));
                            }
                            let i = v.trim().parse::<usize>().ok();
                            i.and_then(|i| strings.as_ref()?.get(i).cloned()).unwrap_or_default()
                        }
                        Some("inlineStr") => c.kid("is").map(|t| t.words()).unwrap_or_default(),
                        _ => v.clone(),
                    };
                    let n = match c.at("t") {
                        None | Some("n") => v.trim().parse::<f64>().ok().filter(|v| v.is_finite()),
                        _ => None,
                    };
                    let s = c.whole("s").unwrap_or(0).max(0) as usize;
                    found[*i].insert((y - a[0]).max(x - a[1]), (n, text, s));
                }
            }
        }
        for ((f, a), cells) in list.iter().zip(found) {
            let down = a[2] > a[0];
            let mut d = Data::default();
            for k in 0..=(a[2] - a[0]).max(a[3] - a[1]) {
                if down && hidden.contains(&(a[0] + k)) {
                    continue;
                }
                let c = cells.get(&k);
                d.nums.push(c.and_then(|c| c.0));
                d.text.push(c.map(|c| c.1.clone()).unwrap_or_default());
                if let Some(c) = c.filter(|c| c.0.is_some() && d.code.is_empty()) {
                    d.code = codes.get(c.2).cloned().unwrap_or_default();
                }
            }
            d.numeric = d.nums.iter().any(Option::is_some)
                && d.nums.iter().zip(&d.text).all(|(n, t)| n.is_some() || t.is_empty());
            out.insert(f.clone(), d);
        }
    }
    Some(())
}
fn data(e: Option<El>, book: &Book) -> Data {
    let Some(e) = e else { return Data::default() };
    let Some(r) = e.children().find(|c| c.is_element()) else {
        return Data::default();
    };
    let kind = r.tag_name().name();
    if kind == "v" {
        return Data {
            text: vec![r.words()],
            ..Default::default()
        };
    }
    let numeric = matches!(kind, "numRef" | "numLit");
    let cache = match kind {
        "strLit" | "numLit" => Some(r),
        _ => ["numCache", "strCache", "multiLvlStrCache"]
            .iter()
            .find_map(|k| r.kid(k)),
    };
    let Some(cache) = cache else {
        let mut d = r
            .kid("f")
            .and_then(|f| book.get(&f.words()))
            .cloned()
            .unwrap_or_default();
        if !numeric {
            d.numeric = false;
        }
        return d;
    };
    let points = |e: El| -> Vec<(usize, String)> {
        e.kids("pt")
            .take(MOST_POINTS)
            .filter_map(|p| {
                let i = p.whole("idx").filter(|i| (0..MOST_POINTS as i64).contains(i))? as usize;
                Some((i, p.kid("v").map(|v| v.words()).unwrap_or_default()))
            })
            .collect()
    };
    let n = num(cache, "ptCount").unwrap_or(0.0).clamp(0.0, MOST_POINTS as f64) as usize;
    let mut levels = cache.kids("lvl").take(4);
    let first = levels.next().unwrap_or(cache);
    let own = points(first);
    let n = own.iter().map(|p| p.0 + 1).max().unwrap_or(0).max(n);
    let mut d = Data {
        text: vec![String::new(); n],
        nums: vec![None; n],
        outer: levels
            .map(|l| {
                let mut v = points(l);
                v.sort_by_key(|p| p.0);
                v
            })
            .collect(),
        code: cache.kid("formatCode").map(|c| c.words()).unwrap_or_default(),
        numeric,
    };
    for (i, t) in own {
        d.nums[i] = t
            .trim()
            .parse::<f64>()
            .ok()
            .filter(|v| v.is_finite() && v.abs() < 1e300);
        d.text[i] = t;
    }
    d
}
/// Number of a day, month or year that a day falls in.
pub(crate) fn count(day: f64, unit: char) -> i64 {
    let day = day.clamp(-1e6, 1e7).floor() as i64;
    match unit {
        'm' | 'y' => {
            let (y, m) = month(day);
            if unit == 'y' {
                y
            } else {
                y * 12 + m - 1
            }
        }
        _ => day,
    }
}
/// Year and month of a day of a spreadsheet.
pub(crate) fn month(day: i64) -> (i64, i64) {
    let z = day - 25_569 + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    (yoe + era * 400 + i64::from(m <= 2), m)
}
/// The first day of a counted day, month or year.
pub(crate) fn first_day(n: i64, unit: char) -> f64 {
    let (y, m) = match unit {
        'm' => (n.div_euclid(12), n.rem_euclid(12) + 1),
        'y' => (n, 1),
        _ => return n as f64,
    };
    let y = if m <= 2 { y - 1 } else { y };
    let era = y.div_euclid(400);
    let yoe = y.rem_euclid(400);
    let doy = (153 * ((m + 9) % 12) + 2) / 5;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    (era * 146_097 + doe - 719_468 + 25_569) as f64
}

/// The next larger one of 1, 2 and 5 times a power of ten.
pub(crate) fn round_step(v: f64) -> f64 {
    let p = 10f64.powf(v.max(1e-300).log10().floor());
    let k = v / p;
    let k = if k <= 1.0 + 1e-9 {
        1.0
    } else if k <= 2.0 + 1e-9 {
        2.0
    } else if k <= 5.0 + 1e-9 {
        5.0
    } else {
        10.0
    };
    k * p
}

// ---- the picture ----

struct Plot<'s, 'a, 'b> {
    scene: &'s mut Scene<'a, 'b>,
    book: Book,
    /// Words written beside points so far.
    labels: usize,
}
impl Plot<'_, '_, '_> {
    fn letters(&self, e: Option<El>, base: &Letters) -> Letters {
        let mut l = base.clone();
        if let Some(d) = e.and_then(|e| e.path("txPr/p/pPr/defRPr")) {
            l.over(&Letters::read(d));
        }
        l
    }
    fn words(&mut self, text: &str, l: &Letters, width: Option<f64>, align: Align) -> Result<Words> {
        let text: String = text.chars().take(500).collect();
        let look = Rc::new(self.scene.look(l, 1.0, None, text.chars().next().unwrap_or('a'), None));
        let mut pieces = vec![];
        for (i, t) in text.lines().enumerate() {
            if i > 0 {
                pieces.push(Piece::Break(look.clone()));
            }
            pieces.push(Piece::Text(t.to_owned(), look.clone()));
        }
        let para = Para {
            pieces,
            align,
            end: look,
            single: width.is_none(),
            ..Default::default()
        };
        self.set(&[Block::Para(Rc::new(para))], width)
    }
    fn set(&mut self, blocks: &[Block], width: Option<f64>) -> Result<Words> {
        let mut press = Press::new(self.scene.ink);
        let own = press.extent(blocks)?.1 + 0.1;
        let w = width.map_or(own, |w| w.min(own)).max(1.0);
        let (ops, h) = press.boxed(blocks, w)?;
        Ok(Words { ops, w, h })
    }
    /// A title with its own words, or those it takes from a cell.
    fn title(&mut self, e: El, base: &Letters, spare: Option<&str>, width: f64) -> Result<Option<Words>> {
        let l = self.letters(Some(e), base);
        if let Some(r) = e.path("tx/rich") {
            let mut levels: super::shapes::Levels = Default::default();
            levels.iter_mut().for_each(|v| v.letters = l.clone());
            let mut blocks = self.scene.text(r, &levels, &Body::default(), None)?;
            for b in &mut blocks {
                if let Block::Para(p) = b {
                    if p.align == Align::Start {
                        Rc::make_mut(p).align = Align::Centre;
                    }
                }
            }
            let some = blocks
                .iter()
                .any(|b| matches!(b, Block::Para(p) if !p.pieces.is_empty()));
            return if some {
                self.set(&blocks, Some(width)).map(Some)
            } else {
                Ok(None)
            };
        }
        let own = data(e.kid("tx"), &self.book).text.concat();
        let text = if own.trim().is_empty() {
            spare.unwrap_or("")
        } else {
            &own
        };
        if text.trim().is_empty() {
            return Ok(None);
        }
        self.words(text, &l, Some(width), Align::Centre).map(Some)
    }
    /// The colour of a series or slice that names none.
    fn usual(&self, i: usize) -> Paint {
        let change = match i / 6 % 4 {
            0 => "",
            1 => "<lumMod val=\"60000\"/>",
            2 => "<lumMod val=\"80000\"/><lumOff val=\"20000\"/>",
            _ => "<lumMod val=\"40000\"/><lumOff val=\"60000\"/>",
        };
        paint(&format!("<schemeClr val=\"accent{}\">{change}</schemeClr>", i % 6 + 1))
    }
    fn fill(&mut self, s: &Shape, usual: &Paint, area: Rect) -> Option<Fill> {
        let area = [area[0], area[1], area[2] - area[0], area[3] - area[1]];
        match s.paint.as_ref() {
            Some(Paint::None) => None,
            Some(p) if !matches!(p, Paint::Picture(..) | Paint::Group) => p.ink(&self.scene.palette, area),
            p => {
                if p.is_some() {
                    self.scene.ink.miss("picture fills of charts");
                }
                usual.ink(&self.scene.palette, area)
            }
        }
    }
    fn stroke(&self, pen: &Pen, usual: Option<(&Paint, f64)>) -> Option<Stroke> {
        let mut p = pen.clone();
        if p.paint.is_none() {
            p.paint = Some(usual?.0.clone());
        }
        if p.width.is_none() {
            p.width = Some(usual.map_or(0.75, |u| u.1));
        }
        p.stroke(&self.scene.palette)
    }
    fn shape(&self, e: Option<El>) -> Shape {
        Shape::read(e.and_then(|e| e.kid("spPr")), None, &self.scene.palette.theme, None)
    }

    fn chart(&mut self, root: El, chart: El, w: f64, h: f64, sheet: bool) -> Result<Option<Vec<Op>>> {
        let Some(area) = chart.kid("plotArea") else {
            return Ok(None);
        };
        let mut groups = vec![];
        let mut total = 0;
        for g in area.children().filter(|c| c.is_element()).take(100) {
            let name = g.tag_name().name();
            let kind = match name {
                "barChart" | "bar3DChart" => Kind::Bar,
                "lineChart" | "line3DChart" | "stockChart" => Kind::Line,
                "areaChart" | "area3DChart" => Kind::Area,
                "pieChart" | "pie3DChart" | "doughnutChart" | "ofPieChart" => Kind::Pie,
                "scatterChart" => Kind::Scatter,
                "bubbleChart" => Kind::Bubble,
                "radarChart" => Kind::Radar,
                "surfaceChart" | "surface3DChart" => return Ok(None),
                _ => continue,
            };
            if name.contains("3D") {
                self.scene.ink.miss("the depth of 3D charts, which are drawn flat");
            }
            if name == "ofPieChart" {
                self.scene.ink.miss("second pies of a chart, drawn as one");
            }
            let mut series = vec![];
            for (n, s) in g.kids("ser").take(MOST_SERIES).enumerate() {
                let (x, y) = if matches!(kind, Kind::Scatter | Kind::Bubble) {
                    ("xVal", "yVal")
                } else {
                    ("cat", "val")
                };
                let vals = data(s.kid(y), &self.book);
                total += vals.len();
                let points = s
                    .kids("dPt")
                    .take(MOST_POINTS)
                    .filter_map(|p| Some((num(p, "idx")? as usize, self.shape(Some(p)))))
                    .collect();
                if s.kid("trendline").is_some() || s.kid("errBars").is_some() {
                    self.scene.ink.miss("trend lines and error bars of charts");
                }
                series.push((
                    num(s, "order").unwrap_or(n as f64),
                    Series {
                        index: num(s, "idx").unwrap_or(n as f64).clamp(0.0, 10_000.0) as usize,
                        name: data(s.kid("tx"), &self.book).text.concat(),
                        cats: data(s.kid(x), &self.book),
                        vals,
                        sizes: data(s.kid("bubbleSize"), &self.book),
                        look: self.shape(Some(s)),
                        el: s,
                        points,
                    },
                ));
            }
            series.sort_by(|a, b| a.0.total_cmp(&b.0));
            let series: Vec<Series> = series.into_iter().map(|s| s.1).collect();
            if series.is_empty() {
                continue;
            }
            groups.push(Group {
                kind,
                stack: match val(g, "grouping") {
                    Some("stacked") => Stack::Sum,
                    Some("percentStacked") => Stack::Share,
                    _ => Stack::No,
                },
                level: kind == Kind::Bar && val(g, "barDir") == Some("bar"),
                axes: g.kids("axId").filter_map(|a| Some(a.at("val")?.to_owned())).collect(),
                varied: yes(g, "varyColors") && (kind == Kind::Pie || series.len() == 1 && kind == Kind::Bar),
                el: g,
                series,
            });
        }
        // A chart without a single number would be an empty frame that looks finished.
        let some = groups
            .iter()
            .flat_map(|g| &g.series)
            .any(|s| s.vals.nums.iter().any(Option::is_some));
        if !some || total > MOST_IN_ALL {
            return Ok(None);
        }
        if area.kid("dTable").is_some() {
            self.scene.ink.miss("tables of numbers below charts");
        }

        let base = self.letters(Some(root), &Letters::sized(10.0));
        let mut ops = vec![];
        let ground = self.shape(Some(root));
        let paper = if sheet { flat("bg1") } else { Paint::None };
        let edge = paint("<schemeClr val=\"tx1\"><lumMod val=\"15000\"/><lumOff val=\"85000\"/></schemeClr>");
        ops.push(Op::Path {
            path: oblong(0.0, 0.0, w, h),
            fill: self.fill(&ground, &paper, [0.0, 0.0, w, h]),
            stroke: self.stroke(&ground.pen, sheet.then_some((&edge, 0.75))),
        });
        const M: f64 = 6.0;
        let mut room = [M, M, w - M, h - M];
        if let Some(t) = chart
            .kid("title")
            .filter(|_| !yes(chart, "autoTitleDeleted") || chart.path("title/tx").is_some())
        {
            let mut l = base.clone();
            l.size = Some(l.size.unwrap_or(10.0) * if root.kid("txPr").is_some() { 1.2 } else { 1.8 });
            l.bold = Some(l.bold.unwrap_or(true));
            let all: Vec<&Series> = groups.iter().flat_map(|g| &g.series).collect();
            let spare = (all.len() == 1).then(|| all[0].name.clone());
            if let Some(t2) = self.title(t, &l, spare.as_deref(), w * 0.8)? {
                let at = manual(t, w, h);
                let (x, y) = at.map_or(((w - t2.w) / 2.0, M), |a| (a[0], a[1]));
                if !yes(t, "overlay") {
                    room[1] = room[1].max((y + t2.h + M).min(h * 0.6));
                }
                ops.push(t2.at(x, y));
            }
        }
        if let Some(l) = chart.kid("legend") {
            self.legend(l, &groups, &base, [w, h], &mut room, &mut ops)?;
        }
        let plot = area
            .path("layout/manualLayout")
            .and_then(|_| manual(area, w, h))
            .filter(|p| p[2] > 0.02 * w && p[3] > 0.02 * h)
            .map(|p| [p[0], p[1], (p[0] + p[2]).min(w), (p[1] + p[3]).min(h)]);
        let inner = area.path("layout/manualLayout").and_then(|l| val(l, "layoutTarget")) == Some("inner");
        if let Some(p) = plot {
            room = p;
        }
        if room[2] - room[0] < 10.0 || room[3] - room[1] < 10.0 {
            // Nothing sensible fits, and a chart without its picture must not pass for one.
            return Ok(None);
        }
        let look = self.shape(Some(area));
        if groups.iter().all(|g| g.kind == Kind::Pie) {
            for g in &groups {
                self.pie(g, room, &base, &mut ops)?;
            }
        } else if groups[0].kind == Kind::Radar {
            self.radar(&groups, area, room, &base, &mut ops)?;
        } else if !self.crossed(&groups, area, &look, room, plot.is_some() && inner, &base, &mut ops)? {
            return Ok(None);
        }
        Ok(Some(ops))
    }

    /// A legend, and the room it takes from the chart.
    fn legend(
        &mut self,
        e: El,
        groups: &[Group],
        base: &Letters,
        [w, h]: [f64; 2],
        room: &mut Rect,
        ops: &mut Vec<Op>,
    ) -> Result<()> {
        let l = self.letters(Some(e), base);
        let size = l.size.unwrap_or(10.0);
        let gone: Vec<usize> = e
            .kids("legendEntry")
            .filter(|l| yes(*l, "delete"))
            .filter_map(|l| Some(num(l, "idx")? as usize))
            .collect();
        let key = size * 0.7;
        let mut items: Vec<(Vec<Op>, f64, String)> = vec![];
        let mut n = 0;
        for g in groups {
            for (si, s) in g.series.iter().enumerate() {
                let several = g.varied && (g.kind != Kind::Pie || si == 0);
                if g.kind == Kind::Pie && si > 0 && g.varied {
                    break;
                }
                let count = if several { s.vals.len().min(200) } else { 1 };
                for i in 0..count {
                    let here = n;
                    n += 1;
                    if gone.contains(&here) {
                        continue;
                    }
                    let name = if several {
                        let t = s.cats.name(i, None);
                        if t.is_empty() {
                            (i + 1).to_string()
                        } else {
                            t
                        }
                    } else if s.name.is_empty() {
                        format!("Series{}", s.index + 1)
                    } else {
                        s.name.clone()
                    };
                    let usual = self.usual(if several { i } else { s.index });
                    let look = if several {
                        s.points.get(&i).unwrap_or(&s.look)
                    } else {
                        &s.look
                    }
                    .clone();
                    let mut k = vec![];
                    let line = matches!(g.kind, Kind::Line | Kind::Scatter)
                        || g.kind == Kind::Radar && val(g.el, "radarStyle") != Some("filled");
                    let wide = if line { size * 2.4 } else { key };
                    if line {
                        if let Some(st) = self.stroke(&look.pen, Some((&usual, 2.25))) {
                            k.push(Op::Path {
                                path: vec![Seg::M(0.0, 0.0), Seg::L(wide, 0.0)],
                                fill: None,
                                stroke: Some(st),
                            });
                        }
                        k.extend(self.marker(g, s, &usual, (wide / 2.0, 0.0)));
                    } else {
                        k.push(Op::Path {
                            path: oblong(0.0, -key / 2.0, key, key),
                            fill: self.fill(&look, &usual, [0.0, -key / 2.0, key, key / 2.0]),
                            stroke: self.stroke(&look.pen, None),
                        });
                    }
                    items.push((k, wide, name));
                }
            }
        }
        if items.is_empty() {
            return Ok(());
        }
        let pos = val(e, "legendPos").unwrap_or("r");
        let across = matches!(pos, "t" | "b");
        let own = e.path("layout/manualLayout").and_then(|_| manual(e, w, h));
        let most = if across {
            (room[2] - room[0]) * 0.95
        } else {
            (room[2] - room[0]) * 0.4
        };
        let most = own.filter(|o| o[2] > 4.0).map_or(most, |o| o[2]);
        let mut made = vec![];
        for (k, wide, name) in items {
            let t = self.words(&name, &l, Some((most - wide - 4.0).max(size * 2.0)), Align::Start)?;
            made.push((k, wide, t));
        }
        // Rows of entries, each as high as its highest name.
        let gap = size * 1.1;
        let mut rows: Vec<Vec<(Vec<Op>, f64, Words)>> = vec![];
        let mut x = f64::MAX;
        for m in made {
            let wide = m.1 + 4.0 + m.2.w;
            if !across || x + gap + wide > most {
                rows.push(vec![]);
                x = -gap;
            }
            x += gap + wide;
            if let Some(r) = rows.last_mut() {
                r.push(m);
            }
        }
        let width = |r: &[(Vec<Op>, f64, Words)]| r.iter().map(|m| m.1 + 4.0 + m.2.w + gap).sum::<f64>() - gap;
        let wide = rows.iter().map(|r| width(r)).fold(0.0, f64::max);
        let highs: Vec<f64> = rows
            .iter()
            .map(|r| r.iter().map(|m| m.2.h).fold(0.0, f64::max) + 2.0)
            .collect();
        let high: f64 = highs.iter().sum();
        let (left, top) = match (own, pos) {
            (Some(o), _) => (o[0], o[1] + ((o[3] - high) / 2.0).max(0.0)),
            (_, "t") => ((w - wide) / 2.0, room[1]),
            (_, "b") => ((w - wide) / 2.0, room[3] - high),
            (_, "l") => (room[0], (room[1] + room[3] - high) / 2.0),
            (_, "tr") => (room[2] - wide, room[1]),
            _ => (room[2] - wide, (room[1] + room[3] - high) / 2.0),
        };
        if !yes(e, "overlay") {
            match pos {
                "t" => room[1] = room[1].max((top + high + 6.0).min(h * 0.8)),
                "b" => room[3] = room[3].min((top - 6.0).max(h * 0.2)),
                "l" => room[0] = room[0].max((left + wide + 8.0).min(w * 0.7)),
                _ => room[2] = room[2].min((left - 8.0).max(w * 0.3)),
            }
        }
        let look = self.shape(Some(e));
        ops.push(Op::Path {
            path: oblong(left - 3.0, top - 2.0, wide + 6.0, high + 4.0),
            fill: self.fill(&look, &Paint::None, [left, top, left + wide, top + high]),
            stroke: self.stroke(&look.pen, None),
        });
        let mut y = top;
        for (r, high) in rows.into_iter().zip(highs) {
            let mut x = if across { left + (wide - width(&r)) / 2.0 } else { left };
            for (k, kw, t) in r {
                ops.push(Op::moved(x, y + high / 2.0, k));
                let (tw, th) = (t.w, t.h);
                ops.push(t.at(x + kw + 4.0, y + (high - th) / 2.0));
                x += kw + 4.0 + tw + gap;
            }
            y += high;
        }
        Ok(())
    }

    /// Charts with two axes. False when their axes are missing.
    #[allow(clippy::too_many_arguments)]
    fn crossed(
        &mut self,
        groups: &[Group],
        area: El,
        look: &Shape,
        room: Rect,
        inner: bool,
        base: &Letters,
        ops: &mut Vec<Op>,
    ) -> Result<bool> {
        let flat = groups.iter().any(|g| g.level);
        let mut axes: Vec<Axis> = vec![];
        for a in area.children().filter(|c| c.is_element()).take(100) {
            if !matches!(a.tag_name().name(), "catAx" | "valAx" | "dateAx") {
                continue;
            }
            let id = val(a, "axId").unwrap_or("").to_owned();
            let first = groups.iter().any(|g| g.axes.first() == Some(&id));
            if !first && !groups.iter().any(|g| g.axes.get(1) == Some(&id)) {
                continue;
            }
            axes.push(Axis {
                el: a,
                id,
                letters: self.letters(Some(a), base),
                shown: !yes(a, "delete"),
                level: first != flat,
                scale: Scale::default(),
                ticks: vec![],
                title: None,
                room: 0.0,
                turned: false,
            });
        }
        let find = |axes: &[Axis], id: Option<&String>| id.and_then(|i| axes.iter().position(|a| a.id == *i));
        // Every group needs its pair.
        let pairs: Vec<(usize, usize)> = groups
            .iter()
            .filter_map(|g| Some((find(&axes, g.axes.first())?, find(&axes, g.axes.get(1))?)))
            .collect();
        if pairs.len() != groups.len() || groups.iter().any(|g| matches!(g.kind, Kind::Pie | Kind::Radar)) {
            return Ok(false);
        }
        for (k, a) in axes.iter_mut().enumerate() {
            a.scale = self.scale(a.el, k, groups, &pairs);
            if let Some(t) = a.el.kid("title").filter(|_| a.shown) {
                let mut l = base.clone();
                l.bold = Some(l.bold.unwrap_or(true));
                let long = if a.level { room[2] - room[0] } else { room[3] - room[1] };
                a.title = self.title(t, &l, None, long)?;
            }
        }
        // How long the axes are depends on the words beside them, and the other way round.
        let mut plot = room;
        for _ in 0..if inner { 1 } else { 3 } {
            for (k, a) in axes.iter_mut().enumerate() {
                self.ticks(a, k, groups, &pairs, plot)?;
            }
            if inner {
                break;
            }
            let mut take = [0.0f64; 4];
            for k in 0..axes.len() {
                let (side, out) = side(&axes, k, &pairs);
                let a = &axes[k];
                if a.shown {
                    take[side] =
                        take[side].max(if out { a.room } else { 0.0 } + a.title.as_ref().map_or(0.0, |t| t.h + 4.0));
                    // The first and last numbers reach over the end of the axis.
                    let over = a.letters.size.unwrap_or(10.0) * 0.6;
                    let ends = if a.level { [0, 2] } else { [1, 3] };
                    for e in ends {
                        take[e] = take[e].max(over);
                    }
                }
            }
            plot = [
                room[0] + take[0].min((room[2] - room[0]) * 0.45),
                room[1] + take[1].min((room[3] - room[1]) * 0.45),
                room[2] - take[2].min((room[2] - room[0]) * 0.45),
                room[3] - take[3].min((room[3] - room[1]) * 0.45),
            ];
        }
        let [l, t, r, b] = plot;
        let (pw, ph) = (r - l, b - t);
        ops.push(Op::Path {
            path: oblong(l, t, pw, ph),
            fill: self.fill(look, &Paint::None, plot),
            stroke: self.stroke(&look.pen, None),
        });
        let grey = paint("<schemeClr val=\"tx1\"><lumMod val=\"50000\"/><lumOff val=\"50000\"/></schemeClr>");
        for a in &axes {
            for (n, k) in ["minorGridlines", "majorGridlines"].into_iter().enumerate() {
                let Some(g) = a.el.kid(k) else { continue };
                let pen = self.shape(Some(g)).pen;
                let Some(st) = self.stroke(&pen, Some((&grey, 0.5))) else {
                    continue;
                };
                let at: Vec<f64> = if n == 1 {
                    self.marks(a)
                } else {
                    // Four parts between two lines, unless the file says otherwise.
                    let v = self.marks(a);
                    let parts = match (num(a.el, "minorUnit"), num(a.el, "majorUnit")) {
                        (Some(m), Some(n)) if m > 0.0 => (n / m).round().clamp(1.0, 20.0),
                        _ => 5.0,
                    };
                    v.windows(2)
                        .flat_map(|w| (1..parts as usize).map(move |i| w[0] + (w[1] - w[0]) * i as f64 / parts))
                        .collect()
                };
                let mut path = vec![];
                for p in at.into_iter().filter(|p| (-1e-6..=1.0 + 1e-6).contains(p)) {
                    if a.level {
                        path.extend([Seg::M(l + p * pw, t), Seg::L(l + p * pw, b)]);
                    } else {
                        path.extend([Seg::M(l, b - p * ph), Seg::L(r, b - p * ph)]);
                    }
                }
                if !path.is_empty() {
                    ops.push(Op::Path {
                        path,
                        fill: None,
                        stroke: Some(st),
                    });
                }
            }
        }
        // Areas lie behind bars, and bars behind lines, whatever their order in the file.
        let mut order: Vec<usize> = (0..groups.len()).collect();
        order.sort_by_key(|i| match groups[*i].kind {
            Kind::Area => 0,
            Kind::Bar => 1,
            _ => 2,
        });
        let (mut inside, mut front) = (vec![], vec![]);
        for i in order {
            let (x, y) = pairs[i];
            self.group(&groups[i], &axes[x], &axes[y], plot, base, &mut inside, &mut front)?;
        }
        ops.push(Op::Group {
            m: Matrix::translate(0.0, 0.0),
            clip: Some(oblong(l - 0.5, t - 0.5, pw + 1.0, ph + 1.0)),
            ops: inside,
        });
        for k in 0..axes.len() {
            self.axis(&mut axes, k, &pairs, plot, &grey, ops)?;
        }
        ops.extend(front);
        Ok(true)
    }

    /// The numbers or names an axis runs over.
    fn scale(&self, e: El, k: usize, groups: &[Group], pairs: &[(usize, usize)]) -> Scale {
        let s = e.kid("scaling");
        let back = s.and_then(|s| val(s, "orientation")) == Some("maxMin");
        let as_names = pairs
            .iter()
            .zip(groups)
            .any(|(p, g)| p.0 == k && !matches!(g.kind, Kind::Scatter | Kind::Bubble));
        if as_names {
            let own = || {
                groups
                    .iter()
                    .zip(pairs)
                    .filter(|(_, p)| p.0 == k)
                    .flat_map(|(g, _)| &g.series)
            };
            let mut slots = own().map(|s| s.vals.len().max(s.cats.len())).max().unwrap_or(1).max(1);
            // The axis of the values says whether names stand between the marks or on them.
            let middle = pairs.iter().zip(groups).filter(|(p, _)| p.0 == k).any(|(_, g)| {
                let id = g.axes.get(1);
                let v = e.parent().into_iter().flat_map(|p| p.kids("valAx"));
                let v = v.filter(|a| val(*a, "axId") == id.map(String::as_str)).last();
                g.kind == Kind::Bar || v.and_then(|v| val(v, "crossBetween")) != Some("midCat")
            });
            let days: Vec<f64> = own().flat_map(|s| s.cats.nums.iter().copied().flatten()).collect();
            let dates = (e.is("dateAx") && !days.is_empty() && own().all(|s| s.cats.numeric || s.cats.len() == 0))
                .then(|| {
                    let unit = match val(e, "baseTimeUnit") {
                        Some("days") => 'd',
                        Some("months") => 'm',
                        Some("years") => 'y',
                        _ => {
                            let mut v = days.clone();
                            v.sort_by(f64::total_cmp);
                            v.dedup();
                            let least = v.windows(2).map(|w| w[1] - w[0]).fold(f64::MAX, f64::min);
                            match least {
                                v if v < 28.0 => 'd',
                                v if v < 365.0 => 'm',
                                f64::MAX => 'd',
                                _ => 'y',
                            }
                        }
                    };
                    let n: Vec<i64> = days.iter().map(|d| count(*d, unit)).collect();
                    let (a, b) = (
                        n.iter().min().copied().unwrap_or(0),
                        n.iter().max().copied().unwrap_or(0),
                    );
                    slots = (b - a + 1).max(1) as usize;
                    (unit, a)
                });
            return Scale {
                back,
                slots,
                middle,
                dates,
                ..Default::default()
            };
        }
        let (mut lo, mut hi, mut from_zero, mut share) = (f64::MAX, f64::MIN, false, false);
        for (g, p) in groups.iter().zip(pairs) {
            if p.0 == k {
                for v in g.series.iter().flat_map(|s| across(s).into_iter().flatten()) {
                    (lo, hi) = (lo.min(v), hi.max(v));
                }
            }
            if p.1 == k {
                from_zero |= matches!(g.kind, Kind::Bar | Kind::Area);
                share |= g.stack == Stack::Share;
                for v in heights(g).into_iter().flatten().flatten() {
                    (lo, hi) = (lo.min(v.0).min(v.1), hi.max(v.0).max(v.1));
                }
            }
        }
        if lo > hi {
            (lo, hi) = (0.0, 1.0);
        }
        let log = s.and_then(|s| num(s, "logBase")).filter(|b| (2.0..=1000.0).contains(b));
        let own = |k: &str| s.and_then(|s| num(s, k));
        let (min, max);
        let mut free = [None; 2];
        if let Some(b) = log {
            let p = |v: f64, up: bool| {
                let e = v.max(1e-300).ln() / b.ln();
                b.powf(if up { (e - 1e-9).ceil() } else { (e + 1e-9).floor() })
            };
            min = own("min")
                .filter(|v| *v > 0.0)
                .unwrap_or(p(if lo > 0.0 { lo } else { 1.0 }, false).min(1.0));
            max = own("max").unwrap_or(p(hi, true)).max(min * b);
        } else {
            if from_zero || lo >= 0.0 && hi - lo > hi / 6.0 {
                lo = lo.min(0.0);
            }
            if from_zero || hi <= 0.0 && hi - lo > -lo / 6.0 {
                hi = hi.max(0.0);
            }
            if hi == lo {
                (lo, hi) = if lo == 0.0 {
                    (0.0, 1.0)
                } else {
                    (lo.min(0.0), hi.max(0.0))
                };
            }
            let pad = (hi - lo) * 0.05;
            let up = if hi == 0.0 || share { hi } else { hi + pad };
            let down = if lo == 0.0 || share { lo } else { lo - pad };
            let (a, b) = (own("min").unwrap_or(down), own("max").unwrap_or(up));
            free = [own("min").is_none().then_some(down), own("max").is_none().then_some(up)];
            (min, max) = if b > a { (a, b) } else { (a, a + 1.0) };
        }
        Scale {
            min,
            max,
            log,
            back,
            free,
            ..Default::default()
        }
    }
    /// The words beside an axis, and the room they need.
    fn ticks(&mut self, a: &mut Axis, k: usize, groups: &[Group], pairs: &[(usize, usize)], plot: Rect) -> Result<()> {
        a.ticks.clear();
        (a.room, a.turned) = (3.0, false);
        let size = a.letters.size.unwrap_or(10.0);
        let long = if a.level { plot[2] - plot[0] } else { plot[3] - plot[1] };
        let hidden = val(a.el, "tickLblPos") == Some("none") || !a.shown;
        let format = a.el.kid("numFmt");
        let linked = format.and_then(|f| f.at("sourceLinked")).is_some_and(on);
        let own = format.and_then(|f| f.at("formatCode")).unwrap_or("").to_owned();
        if a.scale.slots > 0 {
            let near = groups
                .iter()
                .zip(pairs)
                .filter(|(_, p)| p.0 == k)
                .flat_map(|(g, _)| &g.series);
            let Some(cats) = near.clone().map(|s| &s.cats).find(|c| c.len() > 0) else {
                let n = a.scale.slots;
                let step = ((n as f64 * size * 2.0 / long).ceil() as usize).max(1);
                a.ticks = (0..n)
                    .step_by(step)
                    .map(|i| (a.scale.slot(i as f64), (i + 1).to_string()))
                    .collect();
                if !hidden {
                    a.room = if a.level {
                        size * 1.4 + 4.0
                    } else {
                        size * 0.6 * n.to_string().len() as f64 + 7.0
                    };
                }
                return Ok(());
            };
            let n = a.scale.slots;
            let room = long / n as f64;
            let most = (long / (size * 1.15)).max(1.0);
            let mut step = (n as f64 / most).ceil().max(1.0) as usize;
            if let Some(s) = num(a.el, "tickLblSkip").filter(|s| *s >= 1.0) {
                step = step.max(s as usize);
            }
            let code = (!linked && !own.is_empty()).then_some(own.as_str());
            let name = |i: usize| match a.scale.dates {
                Some((unit, first)) => {
                    let code = code.unwrap_or(&cats.code);
                    shown(
                        first_day(first + i as i64, unit),
                        if code.is_empty() { "yyyy-mm-dd" } else { code },
                    )
                }
                None => cats.name(i, code),
            };
            let mut list: Vec<(usize, String)> = (0..n).step_by(step).map(|i| (i, name(i))).collect();
            if !hidden {
                let mut wide = 0.0f64;
                let mut word = 0.0f64;
                for (_, t) in &list {
                    let look = self
                        .scene
                        .look(&a.letters, 1.0, None, t.chars().next().unwrap_or('a'), None);
                    let t: String = t.chars().take(200).collect();
                    wide = wide.max(self.scene.ink.width(&t, &look)?);
                    for w in t.split_whitespace() {
                        word = word.max(self.scene.ink.width(w, &look)?);
                    }
                }
                if !a.level {
                    let most = (plot[2] - plot[0]) * 0.35;
                    a.room = wide.min(most.max(word)) + 7.0;
                } else {
                    let asked =
                        a.el.path("txPr/bodyPr")
                            .and_then(|b| b.number("rot"))
                            .filter(|r| r.abs() < 5_400_001.0);
                    let asked = asked.map(|r| r / 60_000.0);
                    if asked.is_some_and(|r| r.abs() > 10.0) || word > room * step as f64 - 2.0 && asked != Some(0.0) {
                        // Days stay readable when every second or third is written; names are all wanted.
                        if a.scale.dates.is_some() && asked.is_none_or(|r| r.abs() <= 10.0) {
                            let by = ((wide + 6.0) / room).ceil().max(1.0) as usize;
                            list = (0..n).step_by(by).map(|i| (i, name(i))).collect();
                            a.room = size * 1.3 + 4.0;
                        } else {
                            a.turned = true;
                            a.room = wide.min((plot[3] - plot[1]) * 0.4) + 6.0;
                        }
                    } else {
                        let mut high = size * 1.2;
                        for (_, t) in &list {
                            let w = self.words(t, &a.letters.clone(), Some(room * step as f64), Align::Centre)?;
                            high = high.max(w.h);
                        }
                        a.room = high + 4.0;
                    }
                }
                a.room += cats.outer.len() as f64 * (size * 1.3);
            }
            a.ticks = list.into_iter().map(|(i, t)| (a.scale.slot(i as f64), t)).collect();
            return Ok(());
        }
        let (unit, _) = units(a.el);
        let mut s = a.scale.clone();
        let mut at: Vec<f64> = vec![];
        if let Some(b) = s.log {
            let mut v = s.min;
            while v <= s.max * 1.000001 && at.len() < 400 {
                at.push(v);
                v *= b;
            }
        } else {
            let room = if a.level { size * 4.0 } else { size * 1.8 };
            let most = (long / room).clamp(1.0, 12.0);
            let least = round_step((s.max - s.min) / most);
            let step = match num(a.el, "majorUnit").filter(|u| *u > 0.0) {
                Some(u) if (s.max - s.min) / u < 500.0 => u,
                _ => least,
            };
            // Ends that nobody set stand on a mark.
            if let Some(v) = s.free[0] {
                s.min = (v / step + 1e-9).floor() * step;
            }
            if let Some(v) = s.free[1] {
                s.max = (v / step - 1e-9).ceil() * step;
            }
            a.scale = s.clone();
            // Marks start at the end that was set by hand, otherwise at round numbers.
            let set = a.el.kid("scaling").is_some_and(|s| s.kid("min").is_some());
            let from = if set {
                s.min
            } else {
                (s.min / step - 1e-9).ceil() * step
            };
            let mut i = 0;
            while from + i as f64 * step <= s.max + step * 1e-6 && i < 600 {
                let v = from + i as f64 * step;
                at.push(if v.abs() < step * 1e-9 { 0.0 } else { v });
                i += 1;
            }
        }
        let mut code = own.clone();
        if linked || own.is_empty() {
            let mine = groups.iter().zip(pairs).filter(|(_, p)| p.0 == k || p.1 == k);
            let source = mine
                .flat_map(|(g, p)| {
                    g.series
                        .iter()
                        .map(move |s| if p.1 == k { &s.vals.code } else { &s.cats.code })
                })
                .find(|c| !c.is_empty() && *c != "General");
            if let Some(c) = source {
                code.clone_from(c);
            }
            if groups
                .iter()
                .zip(pairs)
                .any(|(g, p)| p.1 == k && g.stack == Stack::Share)
            {
                code = "0%".into();
            }
        }
        let mut wide = 0.0f64;
        for v in at {
            let t = shown(tidy(v / unit), &code);
            if !hidden {
                let look = self.scene.look(&a.letters, 1.0, None, '0', None);
                wide = wide.max(self.scene.ink.width(&t, &look)?);
            }
            a.ticks.push((s.at(v), t));
        }
        if !hidden {
            a.room = if a.level { size * 1.3 + 4.0 } else { wide + 7.0 };
        }
        Ok(())
    }
    /// Places of the marks and grid lines of an axis.
    fn marks(&self, a: &Axis) -> Vec<f64> {
        let n = a.scale.slots;
        if n == 0 {
            return a.ticks.iter().map(|t| t.0).collect();
        }
        let ends = if a.scale.middle { n + 1 } else { n };
        let by = num(a.el, "tickMarkSkip")
            .unwrap_or(1.0)
            .max((ends as f64 / 400.0).ceil()) as usize;
        (0..ends)
            .step_by(by.max(1))
            .map(|i| a.scale.slot(i as f64 - if a.scale.middle { 0.5 } else { 0.0 }))
            .collect()
    }
    /// The line of an axis with its marks, words and title.
    fn axis(
        &mut self,
        axes: &mut [Axis],
        k: usize,
        pairs: &[(usize, usize)],
        [l, t, r, b]: Rect,
        grey: &Paint,
        ops: &mut Vec<Op>,
    ) -> Result<()> {
        let (side, _) = side(axes, k, pairs);
        let cross = crossing(axes, k, pairs);
        let title = axes[k].title.take();
        let a = &axes[k];
        if !a.shown {
            return Ok(());
        }
        let (pw, ph) = (r - l, b - t);
        // The line stands where the axes cross; the words may stand at the edge.
        let line = if a.level { b - cross * ph } else { l + cross * pw };
        let edge = match val(a.el, "tickLblPos") {
            Some("low" | "high") => [l, t, r, b][side],
            _ => line,
        };
        let away = if side < 2 { -1.0 } else { 1.0 };
        let point = |p: f64, off: f64| {
            if a.level {
                (l + p * pw, line + off)
            } else {
                (line + off, b - p * ph)
            }
        };
        let pen = self.shape(Some(a.el)).pen;
        if let Some(st) = self.stroke(&pen, Some((grey, 0.75))) {
            let ((x0, y0), (x1, y1)) = (point(0.0, 0.0), point(1.0, 0.0));
            let mut path = vec![Seg::M(x0, y0), Seg::L(x1, y1)];
            let (from, to) = match val(a.el, "majorTickMark").unwrap_or("cross") {
                "out" => (0.0, 3.5 * away),
                "in" => (0.0, -3.5 * away),
                "cross" => (-3.5, 3.5),
                _ => (0.0, 0.0),
            };
            if from != to {
                for p in self.marks(a).into_iter().filter(|p| (-1e-6..=1.0 + 1e-6).contains(p)) {
                    let ((x0, y0), (x1, y1)) = (point(p, from), point(p, to));
                    path.extend([Seg::M(x0, y0), Seg::L(x1, y1)]);
                }
            }
            ops.push(Op::Path {
                path,
                fill: None,
                stroke: Some(st),
            });
        }
        let (letters, level, turned, long) = (a.letters.clone(), a.level, a.turned, a.ticks.clone());
        let (room, size) = (a.room, letters.size.unwrap_or(10.0));
        let slot = if a.scale.slots > 0 && long.len() > 1 {
            (long[1].0 - long[0].0).abs() * pw
        } else {
            pw
        };
        if val(a.el, "tickLblPos") != Some("none") {
            for (p, text) in long
                .into_iter()
                .filter(|t| (-1e-6..=1.0 + 1e-6).contains(&t.0) && !t.1.is_empty())
            {
                if level {
                    let x = l + p * pw;
                    if turned {
                        let w = self.words(&text, &letters, None, Align::Start)?;
                        let y = if side < 2 { edge - 4.0 - w.w } else { edge + 4.0 };
                        ops.push(if side < 2 {
                            w.upwards(x - size * 0.6, y)
                        } else {
                            let half = w.h / 2.0;
                            w.upwards(x - half, y)
                        });
                    } else {
                        let w = self.words(&text, &letters, (slot < pw).then_some(slot), Align::Centre)?;
                        let y = if side < 2 { edge - 4.0 - w.h } else { edge + 4.0 };
                        let half = w.w / 2.0;
                        ops.push(w.at(x - half, y));
                    }
                } else {
                    let names = axes[k].scale.slots > 0;
                    let align = if side < 2 { Align::End } else { Align::Start };
                    let w = self.words(&text, &letters, names.then_some(room - 6.0), align)?;
                    let (x, y) = (
                        if side < 2 { edge - 5.0 - w.w } else { edge + 5.0 },
                        b - p * ph - w.h / 2.0,
                    );
                    ops.push(w.at(x, y));
                }
            }
            self.outer(&axes[k], [l, t, r, b], side, edge, ops)?;
        }
        if let Some(w) = title {
            let near = [l, t, r, b][side];
            let far = if val(axes[k].el, "tickLblPos") == Some("none") || (near - edge).abs() > 1.0 {
                2.0
            } else {
                room
            };
            let (w0, h0) = (w.w, w.h);
            ops.push(if level {
                let y = if side < 2 {
                    near - far - h0 - 2.0
                } else {
                    near + far + 2.0
                };
                w.at((l + r - w0) / 2.0, y)
            } else {
                let x = if side < 2 {
                    near - far - h0 - 2.0
                } else {
                    near + far + 2.0
                };
                w.upwards(x, (t + b - w0) / 2.0)
            });
        }
        if let (_, Some(name)) = units(axes[k].el) {
            if axes[k].el.path("dispUnits/dispUnitsLbl").is_some() {
                let w = self.words(name, &letters, None, Align::Start)?;
                let (x, y) = if level {
                    (r - w.w, b + room + 2.0)
                } else {
                    (l, t - w.h - 1.0)
                };
                ops.push(w.at(x, y));
            }
        }
        Ok(())
    }
    /// Names over groups of names, such as years below their months.
    fn outer(&mut self, a: &Axis, [l, t, r, b]: Rect, side: usize, edge: f64, ops: &mut Vec<Op>) -> Result<()> {
        let Some(series) =
            a.el.parent()
                .and_then(|p| p.descendants().find(|d| d.is("multiLvlStrRef")))
        else {
            return Ok(());
        };
        if a.scale.slots == 0 {
            return Ok(());
        }
        let d = data(series.parent(), &self.book);
        let size = a.letters.size.unwrap_or(10.0) * 1.3;
        let n = d.outer.len();
        for (k, level) in d.outer.iter().enumerate() {
            for (i, (from, name)) in level.iter().enumerate().take(500) {
                let to = level.get(i + 1).map_or(a.scale.slots, |n| n.0);
                let half = if a.scale.middle { 0.5 } else { 0.0 };
                let mid = (a.scale.slot(*from as f64 - half) + a.scale.slot(to as f64 - half)) / 2.0;
                let far = a.room - (n - k) as f64 * size;
                let w = self.words(name, &a.letters.clone(), None, Align::Start)?;
                let (w0, h0) = (w.w, w.h);
                ops.push(if a.level {
                    let y = if side < 2 { edge - far - h0 } else { edge + far };
                    w.at(l + mid * (r - l) - w0 / 2.0, y)
                } else {
                    let x = if side < 2 { edge - far - h0 } else { edge + far };
                    w.upwards(x, b - mid * (b - t) - w0 / 2.0)
                });
            }
        }
        Ok(())
    }

    /// Bars, lines, areas and points of one kind. Words and marks go in front of everything.
    #[allow(clippy::too_many_arguments)]
    fn group(
        &mut self,
        g: &Group,
        x: &Axis,
        y: &Axis,
        plot: Rect,
        base: &Letters,
        out: &mut Vec<Op>,
        front: &mut Vec<Op>,
    ) -> Result<()> {
        let [l, t, r, b] = plot;
        let (pw, ph) = (r - l, b - t);
        let to = |i: f64, v: f64| -> Point {
            if x.level {
                (l + i * pw, b - v * ph)
            } else {
                (l + v * pw, b - i * ph)
            }
        };
        let all = heights(g);
        let zero = y.scale.at(0f64.clamp(y.scale.min, y.scale.max));
        let rows = |s: usize, i: usize| all.get(s).and_then(|h| h.get(i).copied().flatten());
        if g.kind == Kind::Line {
            self.between(
                g,
                &rows,
                &|i, v| to(x.scale.place(i, &g.series[0].cats), y.scale.at(v)),
                out,
            );
        }
        let fallback = match g
            .el
            .parent()
            .and_then(|p| p.parent())
            .and_then(|c| val(c, "dispBlanksAs"))
        {
            Some("zero") => 'z',
            Some("span") => 's',
            _ => 'g',
        };
        let m = if g.stack == Stack::No { g.series.len() } else { 1 } as f64;
        let gap = num(g.el, "gapWidth").unwrap_or(150.0).clamp(0.0, 500.0) / 100.0;
        let lap = num(g.el, "overlap").unwrap_or(0.0).clamp(-100.0, 100.0) / 100.0;
        let slot = 1.0 / x.scale.slots.max(1) as f64;
        let wide = slot / (m - (m - 1.0) * lap + gap);
        for (n, s) in g.series.iter().enumerate() {
            let usual = self.usual(s.index);
            let len = s.vals.len();
            let mut marks: Vec<(usize, Point, f64)> = vec![];
            match g.kind {
                Kind::Bar => {
                    let first = -(slot - gap * wide) / 2.0
                        + if g.stack == Stack::No { n as f64 } else { 0.0 } * wide * (1.0 - lap);
                    let mut plain = vec![];
                    for i in 0..len {
                        let Some((from, till)) = rows(n, i) else { continue };
                        let (from, till) = (if from == 0.0 { zero } else { y.scale.at(from) }, y.scale.at(till));
                        let mid = x.scale.place(i, &s.cats);
                        let (a, z) = if x.scale.back {
                            (-first - wide, -first)
                        } else {
                            (first, first + wide)
                        };
                        let (p, q) = (to(mid + a, from), to(mid + z, till));
                        let area = [p.0.min(q.0), p.1.min(q.1), p.0.max(q.0), p.1.max(q.1)];
                        let path = oblong(area[0], area[1], area[2] - area[0], area[3] - area[1]);
                        marks.push((i, to(mid + (a + z) / 2.0, till), from));
                        let own = s.points.get(&i);
                        if own.is_none()
                            && !g.varied
                            && !matches!(s.look.paint, Some(Paint::Shade(..) | Paint::Picture(..)))
                        {
                            plain.extend(path);
                            continue;
                        }
                        let look = own.unwrap_or(&s.look).clone();
                        let usual = if g.varied { self.usual(i) } else { usual.clone() };
                        let look = if own.is_some_and(|o| o.paint.is_none()) {
                            Shape {
                                paint: s.look.paint.clone(),
                                ..look
                            }
                        } else {
                            look
                        };
                        out.push(Op::Path {
                            path,
                            fill: self.fill(&look, &usual, area),
                            stroke: self.stroke(&look.pen, None),
                        });
                    }
                    if !plain.is_empty() {
                        out.push(Op::Path {
                            path: plain,
                            fill: self.fill(&s.look, &usual, plot),
                            stroke: self.stroke(&s.look.pen, None),
                        });
                    }
                }
                Kind::Area => {
                    let (mut top, mut low): (Vec<Point>, Vec<Point>) = (vec![], vec![]);
                    for i in 0..len {
                        let (from, till) = rows(n, i).unwrap_or((0.0, 0.0));
                        let p = x.scale.place(i, &s.cats);
                        top.push(to(p, y.scale.at(till)));
                        low.push(to(p, if from == 0.0 { zero } else { y.scale.at(from) }));
                        marks.push((i, *top.last().unwrap_or(&(0.0, 0.0)), from));
                    }
                    low.reverse();
                    let mut path = line(&top);
                    path.extend(low.iter().map(|p| Seg::L(p.0, p.1)));
                    path.push(Seg::Z);
                    out.push(Op::Path {
                        path,
                        fill: self.fill(&s.look, &usual, plot),
                        stroke: self.stroke(&s.look.pen, None),
                    });
                }
                Kind::Line => {
                    let mut parts: Vec<Vec<Point>> = vec![vec![]];
                    for i in 0..len {
                        let v = match rows(n, i) {
                            Some(v) => v.1,
                            None if fallback == 'z' => 0.0,
                            None => {
                                if fallback == 'g' {
                                    parts.push(vec![]);
                                }
                                continue;
                            }
                        };
                        let p = to(x.scale.place(i, &s.cats), y.scale.at(v));
                        if rows(n, i).is_some() {
                            marks.push((i, p, 0.0));
                        }
                        if let Some(l) = parts.last_mut() {
                            l.push(p);
                        }
                    }
                    self.lines(s, &parts, &usual, true, out);
                }
                Kind::Scatter | Kind::Bubble => {
                    let xs = across(s);
                    let points: Vec<(usize, Point)> = (0..len)
                        .filter_map(|i| {
                            let (a, v) = (xs.get(i).copied().flatten()?, s.vals.nums[i]?);
                            Some((i, to(x.scale.at(a), y.scale.at(v))))
                        })
                        .collect();
                    if g.kind == Kind::Scatter {
                        let on = val(g.el, "scatterStyle").is_none_or(|s| s != "marker" && s != "none");
                        self.lines(s, &[points.iter().map(|p| p.1).collect()], &usual, on, out);
                        marks = points.into_iter().map(|p| (p.0, p.1, 0.0)).collect();
                    } else {
                        let sizes = g.series.iter().flat_map(|s| s.sizes.nums.iter().flatten());
                        let most = sizes.fold(0.0f64, |m, v| m.max(v.abs()));
                        let scale = num(g.el, "bubbleScale").unwrap_or(100.0).clamp(0.0, 300.0) / 100.0;
                        let wide = val(g.el, "sizeRepresents") == Some("w");
                        for (i, p) in points {
                            let v = s.sizes.nums.get(i).copied().flatten().unwrap_or(1.0);
                            if v <= 0.0 && !yes(g.el, "showNegBubbles") {
                                continue;
                            }
                            let k = if most > 0.0 { v.abs() / most } else { 1.0 };
                            let d = pw.min(ph) * 0.25 * scale * if wide { k } else { k.sqrt() };
                            let area = [p.0 - d / 2.0, p.1 - d / 2.0, p.0 + d / 2.0, p.1 + d / 2.0];
                            let look = s.points.get(&i).unwrap_or(&s.look).clone();
                            out.push(Op::Path {
                                path: ellipse(area[0], area[1], d, d),
                                fill: self.fill(&look, &usual, area),
                                stroke: self.stroke(&look.pen, None),
                            });
                            marks.push((i, p, 0.0));
                        }
                    }
                }
                _ => {}
            }
            let seen = |p: &Point| p.0 > l - 1.0 && p.0 < r + 1.0 && p.1 > t - 1.0 && p.1 < b + 1.0;
            marks.retain(|m| seen(&m.1));
            if matches!(g.kind, Kind::Line | Kind::Scatter) {
                for m in &marks {
                    front.extend(self.marker(g, s, &usual, m.1));
                }
            }
            for (i, p, from) in marks {
                let whole: f64 = g
                    .series
                    .iter()
                    .filter_map(|s| s.vals.nums.get(i).copied().flatten())
                    .map(f64::abs)
                    .sum();
                let Some((w, place)) = self.label(g, s, i, whole, base)? else {
                    continue;
                };
                let v = s.vals.nums.get(i).copied().flatten().unwrap_or(0.0);
                let less = (v < 0.0) != y.scale.back;
                let at = if g.kind == Kind::Bar {
                    let inside = matches!(place.as_str(), "ctr" | "inEnd" | "inBase")
                        || place.is_empty() && g.stack != Stack::No;
                    let start = if from == 0.0 { zero } else { from };
                    let base = to(x.scale.place(i, &s.cats), start);
                    let (sign, half) = (
                        if less { -1.0 } else { 1.0 },
                        if x.level { w.h } else { w.w } / 2.0 + 2.0,
                    );
                    let (end, start) = if x.level { (p.1, base.1) } else { (p.0, base.0) };
                    // Upwards on the page is a smaller number.
                    let up = if x.level { -sign } else { sign };
                    let c = match place.as_str() {
                        "inEnd" => end - up * half,
                        "inBase" => start + up * half,
                        _ if inside => (end + start) / 2.0,
                        _ => end + up * half,
                    };
                    if x.level {
                        (p.0 - w.w / 2.0, c - w.h / 2.0)
                    } else {
                        (c - w.w / 2.0, p.1 - w.h / 2.0)
                    }
                } else {
                    match place.as_str() {
                        "ctr" => (p.0 - w.w / 2.0, p.1 - w.h / 2.0),
                        "t" => (p.0 - w.w / 2.0, p.1 - w.h - 4.0),
                        "b" => (p.0 - w.w / 2.0, p.1 + 4.0),
                        "l" => (p.0 - w.w - 5.0, p.1 - w.h / 2.0),
                        _ if g.kind == Kind::Area => (p.0 - w.w / 2.0, p.1 + 2.0),
                        _ => (p.0 + 5.0, p.1 - w.h / 2.0),
                    }
                };
                front.push(w.at(at.0, at.1));
            }
        }
        Ok(())
    }
    /// Lines from the highest to the lowest number, and boxes from the first to the last, as for prices.
    fn between(
        &mut self,
        g: &Group,
        rows: &dyn Fn(usize, usize) -> Option<(f64, f64)>,
        to: &dyn Fn(usize, f64) -> Point,
        out: &mut Vec<Op>,
    ) {
        let n = g.series.iter().map(|s| s.vals.len()).max().unwrap_or(0);
        let own = |i: usize| {
            (0..g.series.len())
                .filter_map(|s| rows(s, i))
                .map(|v| v.1)
                .collect::<Vec<_>>()
        };
        if let Some(e) = g.el.kid("hiLowLines") {
            let pen = self.shape(Some(e)).pen;
            let mut path = vec![];
            for i in 0..n {
                let v = own(i);
                if v.len() > 1 {
                    let (a, b) = v.iter().fold((f64::MAX, f64::MIN), |m, v| (m.0.min(*v), m.1.max(*v)));
                    let (p, q) = (to(i, a), to(i, b));
                    path.extend([Seg::M(p.0, p.1), Seg::L(q.0, q.1)]);
                }
            }
            out.push(Op::Path {
                path,
                fill: None,
                stroke: self.stroke(&pen, Some((&flat("tx1"), 0.75))),
            });
        }
        let Some(e) = g.el.kid("upDownBars") else { return };
        if n < 1 {
            return;
        }
        let gap = 1.0 + num(e, "gapWidth").unwrap_or(150.0).clamp(0.0, 500.0) / 100.0;
        let step = if n > 1 {
            (to(1, 0.0).0 - to(0, 0.0).0).abs()
        } else {
            40.0
        };
        let half = step / gap / 2.0;
        for i in 0..n {
            let (Some(a), Some(b)) = (rows(0, i), rows(g.series.len() - 1, i)) else {
                continue;
            };
            let up = b.1 >= a.1;
            let look = self.shape(e.kid(if up { "upBars" } else { "downBars" }));
            let (p, q) = (to(i, a.1), to(i, b.1));
            let area = [p.0 - half, p.1.min(q.1), p.0 + half, p.1.max(q.1)];
            out.push(Op::Path {
                path: oblong(area[0], area[1], 2.0 * half, area[3] - area[1]),
                fill: self.fill(&look, &flat(if up { "bg1" } else { "tx1" }), area),
                stroke: self.stroke(&look.pen, Some((&flat("tx1"), 0.75))),
            });
        }
    }
    fn lines(&mut self, s: &Series, parts: &[Vec<Point>], usual: &Paint, drawn: bool, out: &mut Vec<Op>) {
        let usual = drawn.then_some((usual, 2.25));
        let Some(mut st) = self.stroke(&s.look.pen, usual) else {
            return;
        };
        st.round = true;
        let path: Vec<Seg> = parts
            .iter()
            .filter(|p| p.len() > 1)
            .flat_map(|p| if yes(s.el, "smooth") { curve(p) } else { line(p) })
            .collect();
        if !path.is_empty() {
            out.push(Op::Path {
                path,
                fill: None,
                stroke: Some(st),
            });
        }
    }
    /// The sign at a point of a line.
    fn marker(&mut self, g: &Group, s: &Series, usual: &Paint, (x, y): Point) -> Option<Op> {
        let e = s.el.kid("marker");
        let named = e.and_then(|e| val(e, "symbol")).unwrap_or("auto");
        let wanted = match g.kind {
            Kind::Line => yes(g.el, "marker"),
            Kind::Scatter => val(g.el, "scatterStyle") != Some("none"),
            _ => val(g.el, "radarStyle") == Some("marker"),
        };
        if named == "none" || named == "auto" && (!wanted || g.el.is("stockChart")) {
            return None;
        }
        let kind = match named {
            "auto" | "picture" => ["diamond", "square", "triangle", "x", "star", "circle", "plus"][s.index % 7],
            k => k,
        };
        let d = e.and_then(|e| num(e, "size")).unwrap_or(5.0).clamp(2.0, 72.0);
        let (a, h) = (d / 2.0, d);
        let look = self.shape(e);
        let shape = |v: &[Point]| {
            let v: Vec<Point> = v.iter().map(|p| (x + p.0 * a, y + p.1 * a)).collect();
            let mut p = line(&v);
            p.push(Seg::Z);
            p
        };
        let strokes = |v: &[[f64; 4]]| {
            v.iter()
                .flat_map(|q| [Seg::M(x + q[0] * a, y + q[1] * a), Seg::L(x + q[2] * a, y + q[3] * a)])
                .collect::<Vec<_>>()
        };
        let (path, open) = match kind {
            "square" => (oblong(x - a, y - a, h, h), false),
            "diamond" => (shape(&[(0.0, -1.0), (1.0, 0.0), (0.0, 1.0), (-1.0, 0.0)]), false),
            "triangle" => (shape(&[(0.0, -1.0), (1.0, 1.0), (-1.0, 1.0)]), false),
            "x" => (strokes(&[[-1.0, -1.0, 1.0, 1.0], [-1.0, 1.0, 1.0, -1.0]]), true),
            "plus" => (strokes(&[[-1.0, 0.0, 1.0, 0.0], [0.0, -1.0, 0.0, 1.0]]), true),
            "star" => (
                strokes(&[[-1.0, -1.0, 1.0, 1.0], [-1.0, 1.0, 1.0, -1.0], [0.0, -1.0, 0.0, 1.0]]),
                true,
            ),
            "dash" => (oblong(x - a, y - a / 4.0, h, h / 4.0), false),
            "dot" => (oblong(x, y - a / 4.0, a, h / 4.0), false),
            _ => (ellipse(x - a, y - a, h, h), false),
        };
        // Without colours of its own a sign takes that of its line.
        let same = match &s.look.pen.paint {
            Some(p @ (Paint::Flat(_) | Paint::Shade(..))) => p.clone(),
            _ => usual.clone(),
        };
        Some(Op::Path {
            path,
            fill: if open {
                None
            } else {
                self.fill(&look, &same, [x - a, y - a, x + a, y + a])
            },
            stroke: self.stroke(&look.pen, Some((&same, 0.75))),
        })
    }
    /// The words beside one point, and where the file wants them.
    fn label(
        &mut self,
        g: &Group,
        s: &Series,
        i: usize,
        whole: f64,
        base: &Letters,
    ) -> Result<Option<(Words, String)>> {
        let list = s.el.kid("dLbls");
        let one = list.and_then(|d| d.kids("dLbl").find(|d| num(*d, "idx") == Some(i as f64)));
        let levels: Vec<El> = [one, list, g.el.kid("dLbls")].into_iter().flatten().collect();
        let Some(first) = levels.first() else { return Ok(None) };
        if yes(*first, "delete") {
            return Ok(None);
        }
        let l = self.letters(one, &self.letters(list, &self.letters(g.el.kid("dLbls"), base)));
        let find = |k: &str| levels.iter().find_map(|e| e.kid(k));
        // The nearest level that says what to show decides alone.
        let says = levels
            .iter()
            .find(|e| e.kid("showVal").is_some() || e.kid("showPercent").is_some());
        let show = |k: &str| says.is_some_and(|e| yes(*e, k));
        let place = find("dLblPos").and_then(|p| p.at("val")).unwrap_or("").to_owned();
        let mut text = String::new();
        if let Some(r) = one.and_then(|o| o.path("tx/rich")) {
            let lines: Vec<String> = r
                .kids("p")
                .map(|p| p.descendants().filter(|d| d.is("t")).map(|t| t.words()).collect())
                .collect();
            text = lines.join("\n");
        }
        if text.trim().is_empty() {
            let v = s.vals.nums.get(i).copied().flatten();
            let mut parts = vec![];
            if show("showSerName") {
                parts.push(s.name.clone());
            }
            if show("showCatName") {
                parts.push(s.cats.name(i, None));
            }
            let format = find("numFmt");
            let own = format
                .filter(|f| !f.at("sourceLinked").is_some_and(on))
                .and_then(|f| f.at("formatCode"));
            if let Some(v) = v.filter(|_| show("showVal")) {
                parts.push(shown(v, own.unwrap_or(&s.vals.code)));
            }
            if let Some(v) = v.filter(|_| show("showPercent") && whole > 0.0) {
                let own = own.filter(|c| c.contains('%')).unwrap_or("0%");
                parts.push(shown(v.abs() / whole, own));
            }
            if let Some(v) = s
                .sizes
                .nums
                .get(i)
                .copied()
                .flatten()
                .filter(|_| show("showBubbleSize"))
            {
                parts.push(shown(v, &s.sizes.code));
            }
            let by = find("separator").map(|e| e.words());
            let usual = if g.kind == Kind::Pie { "\n" } else { ", " };
            parts.retain(|p| !p.is_empty());
            text = parts.join(by.as_deref().unwrap_or(usual));
        }
        if text.trim().is_empty() {
            return Ok(None);
        }
        self.labels += 1;
        if self.labels > MOST_LABELS {
            self.scene.ink.miss("labels of very full charts");
            return Ok(None);
        }
        Ok(Some((self.words(&text, &l, None, Align::Centre)?, place)))
    }

    fn pie(&mut self, g: &Group, [l, t, r, b]: Rect, base: &Letters, ops: &mut Vec<Op>) -> Result<()> {
        let ring = g.el.is("doughnutChart");
        let count = if ring { g.series.len() } else { 1 };
        if !ring && g.series.len() > 1 {
            self.scene
                .ink
                .miss("further series of a pie, which shows only the first");
        }
        let (cx, cy) = ((l + r) / 2.0, (t + b) / 2.0);
        let mut full = (r - l).min(b - t) / 2.0;
        let labelled = g.el.descendants().any(|d| {
            d.is("dLbls")
                && ["showVal", "showPercent", "showCatName", "showSerName"]
                    .iter()
                    .any(|k| yes(d, k))
        });
        let inner = |p: &str| matches!(p, "ctr" | "inEnd");
        if labelled
            && !ring
            && !g
                .el
                .descendants()
                .any(|d| d.is("dLblPos") && d.at("val").is_some_and(inner))
        {
            full *= 0.8;
        }
        let burst = |s: &Series, i: usize| {
            let own = s.el.kids("dPt").find(|p| num(*p, "idx") == Some(i as f64));
            let v = own.and_then(|p| num(p, "explosion")).or_else(|| num(s.el, "explosion"));
            v.unwrap_or(0.0).clamp(0.0, 400.0) / 100.0
        };
        let first = &g.series[0];
        let far = (0..first.vals.len().min(500))
            .map(|i| burst(first, i))
            .fold(0.0, f64::max);
        full /= 1.0 + far;
        let hole = if ring {
            num(g.el, "holeSize").unwrap_or(50.0).clamp(1.0, 90.0) / 100.0
        } else {
            0.0
        };
        let wide = full * (1.0 - hole) / count as f64;
        for (n, s) in g.series.iter().enumerate().take(count) {
            let whole: f64 = s.vals.nums.iter().flatten().map(|v| v.abs()).sum();
            if whole <= 0.0 {
                continue;
            }
            let near = full * hole + wide * n as f64;
            let out = near + wide;
            let mut from = num(g.el, "firstSliceAng").unwrap_or(0.0).rem_euclid(360.0).to_radians() - PI / 2.0;
            for (i, v) in s.vals.nums.iter().enumerate() {
                let Some(v) = v.filter(|v| *v != 0.0) else { continue };
                let sweep = v.abs() / whole * TAU;
                let mid = from + sweep / 2.0;
                let off = burst(s, i) * full;
                let (x, y) = (cx + mid.cos() * off, cy + mid.sin() * off);
                let mut path = vec![];
                round(&mut path, (x, y), out, from, sweep);
                if near > 0.0 {
                    let mut back = vec![];
                    round(&mut back, (x, y), near, from + sweep, -sweep);
                    if let Some(Seg::M(a, b)) = back.first().copied() {
                        back[0] = Seg::L(a, b);
                    }
                    path.extend(back);
                } else if sweep < TAU - 1e-6 {
                    path.push(Seg::L(x, y));
                }
                path.push(Seg::Z);
                let usual = self.usual(if g.varied { i } else { s.index });
                let own = s.points.get(&i);
                let look = own.unwrap_or(&s.look).clone();
                ops.push(Op::Path {
                    path,
                    fill: self.fill(&look, &usual, [x - out, y - out, x + out, y + out]),
                    stroke: self.stroke(&look.pen, None),
                });
                if let Some((w, place)) = self.label(g, s, i, whole, base)? {
                    let half = (w.w * w.w + w.h * w.h).sqrt() / 2.0;
                    // Inside when the slice is wide enough for the words, unless the file says where.
                    let fits = sweep.min(PI) / 2.0 * out * 0.65 > w.w.max(w.h) / 2.0 + 1.0;
                    let d = match place.as_str() {
                        _ if ring => (near + out) / 2.0,
                        "ctr" => out / 2.0,
                        "inEnd" => out - half - 2.0,
                        "outEnd" => out + 3.0,
                        _ if fits => out * 0.65,
                        _ => out + 3.0,
                    };
                    let (px, py) = (x + mid.cos() * d, y + mid.sin() * d);
                    // Beside the edge the box touches it with its nearest side.
                    let (ox, oy) = if d > out {
                        ((mid.cos() - 1.0) / 2.0 * w.w, (mid.sin() - 1.0) / 2.0 * w.h)
                    } else {
                        (-w.w / 2.0, -w.h / 2.0)
                    };
                    ops.push(w.at(px + ox, py + oy));
                }
                from += sweep;
            }
        }
        Ok(())
    }
    fn radar(
        &mut self,
        groups: &[Group],
        area: El,
        [l, t, r, b]: Rect,
        base: &Letters,
        ops: &mut Vec<Op>,
    ) -> Result<()> {
        let g = &groups[0];
        let n = g.series.iter().map(|s| s.vals.len()).max().unwrap_or(0).min(500);
        let Some(e) = area.kid("valAx").filter(|_| n > 0) else {
            return Ok(());
        };
        let mut scale = self.scale(e, 1, groups, &vec![(0, 1); groups.len()]);
        scale.back = false;
        let mut axis = Axis {
            el: e,
            id: String::new(),
            letters: self.letters(Some(e), base),
            shown: !yes(e, "delete"),
            level: false,
            scale,
            ticks: vec![],
            title: None,
            room: 0.0,
            turned: false,
        };
        let (cx, cy) = ((l + r) / 2.0, (t + b) / 2.0);
        let size = base.size.unwrap_or(10.0);
        let far = ((r - l).min(b - t) / 2.0 - size * 1.8).max(5.0);
        self.ticks(&mut axis, 1, groups, &vec![(0, 1); groups.len()], [l, t, r, t + far])?;
        let at = |i: usize, k: f64| {
            let a = i as f64 / n as f64 * TAU - PI / 2.0;
            (cx + a.cos() * far * k, cy + a.sin() * far * k)
        };
        let ring = |k: f64| {
            let mut p = line(&(0..n).map(|i| at(i, k)).collect::<Vec<_>>());
            p.push(Seg::Z);
            p
        };
        let grey = paint("<schemeClr val=\"tx1\"><lumMod val=\"50000\"/><lumOff val=\"50000\"/></schemeClr>");
        if let Some(m) = e.kid("majorGridlines") {
            let pen = self.shape(Some(m)).pen;
            let path: Vec<Seg> = axis.ticks.iter().flat_map(|t| ring(t.0)).collect();
            ops.push(Op::Path {
                path,
                fill: None,
                stroke: self.stroke(&pen, Some((&grey, 0.5))),
            });
        }
        let spokes = (0..n)
            .flat_map(|i| [Seg::M(cx, cy), Seg::L(at(i, 1.0).0, at(i, 1.0).1)])
            .collect();
        let pen = self.shape(Some(e)).pen;
        ops.push(Op::Path {
            path: spokes,
            fill: None,
            stroke: self.stroke(&pen, Some((&grey, 0.5))),
        });
        let names = self.letters(area.kid("catAx"), base);
        for i in 0..n {
            let text = g.series[0].cats.name(i, None);
            if text.is_empty() {
                continue;
            }
            let w = self.words(&text, &names, None, Align::Start)?;
            let a = i as f64 / n as f64 * TAU - PI / 2.0;
            let (x, y) = (cx + a.cos() * (far + 4.0), cy + a.sin() * (far + 4.0));
            let (ox, oy) = ((a.cos() - 1.0) / 2.0 * w.w, (a.sin() - 1.0) / 2.0 * w.h);
            ops.push(w.at(x + ox, y + oy));
        }
        for g in groups {
            let all = heights(g);
            for (k, s) in g.series.iter().enumerate() {
                let usual = self.usual(s.index);
                let points: Vec<(usize, Point)> = (0..n)
                    .filter_map(|i| {
                        let v = all[k].get(i).copied().flatten()?;
                        Some((i, at(i, axis.scale.at(v.1).clamp(0.0, 1.0))))
                    })
                    .collect();
                let mut path = line(&points.iter().map(|p| p.1).collect::<Vec<_>>());
                if path.is_empty() {
                    continue;
                }
                path.push(Seg::Z);
                let filled = val(g.el, "radarStyle") == Some("filled");
                ops.push(Op::Path {
                    path,
                    fill: if filled {
                        self.fill(&s.look, &usual, [l, t, r, b])
                    } else {
                        None
                    },
                    stroke: self.stroke(&s.look.pen, (!filled).then_some((&usual, 2.25))),
                });
                for (i, p) in points {
                    ops.extend(self.marker(g, s, &usual, p));
                    if let Some((w, _)) = self.label(g, s, i, 0.0, base)? {
                        ops.push(w.at(p.0 + 4.0, p.1 - 6.0));
                    }
                }
            }
        }
        if axis.shown && val(e, "tickLblPos") != Some("none") {
            let l = axis.letters.clone();
            for (k, text) in std::mem::take(&mut axis.ticks) {
                let w = self.words(&text, &l, None, Align::Start)?;
                let (x, y) = (cx - 4.0 - w.w, cy - far * k - w.h / 2.0);
                ops.push(w.at(x, y));
            }
        }
        Ok(())
    }
}

/// Side an axis has its words on, and whether they stand outside the plot.
fn side(axes: &[Axis], k: usize, pairs: &[(usize, usize)]) -> (usize, bool) {
    let c = crossing(axes, k, pairs);
    let a = &axes[k];
    let (low, high) = if a.level { (3, 1) } else { (0, 2) };
    match val(a.el, "tickLblPos") {
        Some("low") => (low, true),
        Some("high") => (high, true),
        _ if c > 1.0 - 1e-6 => (high, true),
        _ => (low, c < 1e-6),
    }
}
/// Share of the crossed axis at which an axis stands.
fn crossing(axes: &[Axis], k: usize, pairs: &[(usize, usize)]) -> f64 {
    let own = val(axes[k].el, "crossAx").and_then(|id| axes.iter().position(|a| a.id == id));
    let other = own.or_else(|| {
        let p = pairs.iter().find(|p| p.0 == k || p.1 == k)?;
        Some(if p.0 == k { p.1 } else { p.0 })
    });
    other.map_or(0.0, |o| axes[o].scale.crossing(axes[k].el).clamp(0.0, 1.0))
}
/// What the numbers beside an axis are divided by.
fn units(e: El) -> (f64, Option<&'static str>) {
    let Some(d) = e.kid("dispUnits") else {
        return (1.0, None);
    };
    if let Some(v) = num(d, "custUnit").filter(|v| *v > 0.0) {
        return (v, None);
    }
    match val(d, "builtInUnit") {
        Some("hundreds") => (1e2, Some("Hundreds")),
        Some("thousands") => (1e3, Some("Thousands")),
        Some("tenThousands") => (1e4, Some("x 10000")),
        Some("hundredThousands") => (1e5, Some("x 100000")),
        Some("millions") => (1e6, Some("Millions")),
        Some("tenMillions") => (1e7, Some("x 10000000")),
        Some("hundredMillions") => (1e8, Some("x 100000000")),
        Some("billions") => (1e9, Some("Billions")),
        Some("trillions") => (1e12, Some("Trillions")),
        _ => (1.0, None),
    }
}
/// Without the last digits that adding steps leaves behind.
pub(crate) fn tidy(v: f64) -> f64 {
    format!("{v:.12e}").parse().unwrap_or(v)
}
fn paint(colour: &str) -> Paint {
    let x = format!("<a><solidFill>{colour}</solidFill></a>");
    let p = tree(&x).ok().and_then(|d| Paint::read(d.root_element()));
    p.unwrap_or(Paint::None)
}
fn flat(name: &str) -> Paint {
    paint(&format!("<schemeClr val=\"{name}\"/>"))
}
/// A box that was placed by hand: left, top, width and height.
fn manual(e: El, w: f64, h: f64) -> Option<Rect> {
    let m = e.path("layout/manualLayout")?;
    // Places relative to where the box would stand by itself are not followed.
    if val(m, "xMode") != Some("edge") || val(m, "yMode") != Some("edge") {
        return None;
    }
    let share = |k: &str| num(m, k).filter(|v| (-1.0..=1.0).contains(v));
    let (x, y) = (share("x")?.max(0.0), share("y")?.max(0.0));
    let size = |k: &str, mode: &str, at: f64| {
        let v = share(k).unwrap_or(0.0);
        if val(m, mode) == Some("edge") {
            (v - at).max(0.0)
        } else {
            v.max(0.0)
        }
    };
    Some([x * w, y * h, size("w", "wMode", x) * w, size("h", "hMode", y) * h])
}
/// Places across for a cloud of points. Without numbers they are counted.
fn across(s: &Series) -> Vec<Option<f64>> {
    if s.cats.numeric || s.cats.nums.iter().any(Option::is_some) {
        s.cats.nums.clone()
    } else {
        (0..s.vals.len()).map(|i| Some(i as f64 + 1.0)).collect()
    }
}
/// Where each bar or line starts and ends, by series and place.
fn heights(g: &Group) -> Vec<Vec<Option<(f64, f64)>>> {
    if g.stack == Stack::No {
        let one = |s: &Series| s.vals.nums.iter().map(|v| v.map(|v| (0.0, v))).collect();
        return g.series.iter().map(one).collect();
    }
    let n = g.series.iter().map(|s| s.vals.len()).max().unwrap_or(0);
    let mut whole = vec![0.0f64; n];
    for s in &g.series {
        for (w, v) in whole.iter_mut().zip(&s.vals.nums) {
            *w += v.unwrap_or(0.0).abs();
        }
    }
    // Bars below zero pile up on their own side; lines simply add up.
    let mut sums = vec![[0.0f64; 2]; n];
    g.series
        .iter()
        .map(|s| {
            s.vals
                .nums
                .iter()
                .enumerate()
                .map(|(i, v)| {
                    let v = (*v)?;
                    let v = match g.stack {
                        Stack::Share if whole[i] > 0.0 => v / whole[i],
                        _ => v,
                    };
                    let k = usize::from(g.kind == Kind::Bar && v < 0.0);
                    let from = sums[i][k];
                    sums[i][k] += v;
                    Some((from, from + v))
                })
                .collect()
        })
        .collect()
}
pub(crate) fn line(p: &[Point]) -> Vec<Seg> {
    let first = p.first().map(|p| Seg::M(p.0, p.1));
    first
        .into_iter()
        .chain(p.iter().skip(1).map(|p| Seg::L(p.0, p.1)))
        .collect()
}
/// A smooth line through all points.
pub(crate) fn curve(p: &[Point]) -> Vec<Seg> {
    let mut out: Vec<Seg> = line(&p[..p.len().min(1)]);
    for i in 1..p.len() {
        let at = |k: isize| p[(i as isize + k).clamp(0, p.len() as isize - 1) as usize];
        let (a, b, c, d) = (at(-2), at(-1), at(0), at(1));
        out.push(Seg::C(
            b.0 + (c.0 - a.0) / 6.0,
            b.1 + (c.1 - a.1) / 6.0,
            c.0 - (d.0 - b.0) / 6.0,
            c.1 - (d.1 - b.1) / 6.0,
            c.0,
            c.1,
        ));
    }
    out
}
/// Part of a circle, in pieces of at most a quarter.
fn round(out: &mut Vec<Seg>, (x, y): Point, r: f64, from: f64, sweep: f64) {
    let n = (sweep.abs() / (PI / 2.0)).ceil().max(1.0);
    let step = sweep / n;
    let k = 4.0 / 3.0 * (step / 4.0).tan() * r;
    out.push(Seg::M(x + from.cos() * r, y + from.sin() * r));
    for i in 0..n as usize {
        let (a, b) = (from + step * i as f64, from + step * (i + 1) as f64);
        out.push(Seg::C(
            x + a.cos() * r - a.sin() * k,
            y + a.sin() * r + a.cos() * k,
            x + b.cos() * r + b.sin() * k,
            y + b.sin() * r - b.cos() * k,
            x + b.cos() * r,
            y + b.sin() * r,
        ));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn days_fall_into_their_month_and_year() {
        // 31 December 2025 and 1 January 2026.
        assert_eq!((month(46_022), month(46_023)), ((2025, 12), (2026, 1)));
        for d in [1000, 36_526, 46_022, 46_023, 46_081, 46_082] {
            let first = first_day(count(d as f64, 'm'), 'm');
            assert!(first <= d as f64 && d as f64 - first < 31.0, "{d}: {first}");
            assert_eq!(count(first, 'm'), count(d as f64, 'm'));
        }
        assert_eq!(first_day(2026, 'y'), 46_023.0);
    }
    #[test]
    fn steps_are_round_numbers() {
        assert_eq!([0.13, 7.0, 21.0, 1.0].map(round_step), [0.2, 10.0, 50.0, 1.0]);
    }
}
