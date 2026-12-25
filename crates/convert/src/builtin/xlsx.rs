//! Excel workbooks.
use super::{
    drawing::{lighter, Frame, Palette, Theme, EMU},
    ink::{hex, Caps, Fill, Ink, Look, Rgb, Rule, Target},
    lines::{Align, Edge},
    numbers::{self, INDEXED},
    pack::{on, tree, El, Pack, Step},
    shapes::Scene,
    sheet::{cell_name, Area, Cell, Format, Sheet, Side, Value},
};
use ff_core::{FfError, Result};
use std::{
    collections::{BTreeMap, HashMap, HashSet},
    rc::Rc,
};

const MOST_CELLS: usize = 3_000_000;

#[derive(Debug, Clone, Default)]
struct Font {
    look: Look,
    set: [bool; 5],
}
/// Lines around a cell and across it.
type Lines = ([Option<Edge>; 4], [Option<Edge>; 2]);
/// What a conditional rule changes.
#[derive(Debug, Clone, Default)]
struct Change {
    font: Option<Font>,
    fill: Option<Fill>,
    edges: [Option<Edge>; 4],
}
#[derive(Default)]
struct Styles {
    fonts: Vec<Font>,
    fills: Vec<Option<Fill>>,
    edges: Vec<Lines>,
    codes: HashMap<i64, String>,
    /// Finished formats with the code of their numbers.
    formats: Vec<(Rc<Format>, Rc<str>)>,
    changes: Vec<Change>,
    own: Vec<Rgb>,
    palette: Palette,
}
/// Letters and number of a cell such as B7, counted from zero as row and column.
pub fn cell_at(s: &str) -> Option<(usize, usize)> {
    let s = s.trim();
    let mut col = 0usize;
    let mut row = 0usize;
    for b in s.bytes().filter(|b| *b != b'$') {
        match b {
            b'A'..=b'Z' | b'a'..=b'z' if row == 0 => col = col * 26 + (b.to_ascii_uppercase() - b'A') as usize + 1,
            b'0'..=b'9' => row = row.checked_mul(10)? + (b - b'0') as usize,
            _ => return None,
        }
        if col > 16_384 || row > 1_048_576 {
            return None;
        }
    }
    Some((row.checked_sub(1)?, col.checked_sub(1)?))
}
/// Whether a cell holds a formula without its result. An empty result is one only for words.
fn unworked(c: El) -> bool {
    let words = matches!(c.at("t"), Some("str" | "s" | "inlineStr"));
    c.kid("f").is_some() && c.kid("is").is_none() && c.kid("v").is_none_or(|v| !words && v.words().trim().is_empty())
}
/// Only plain local references are evaluated. Never run workbook code, follow external links,
/// or count an unresolved formula as zero. Bound repeated scans across the whole worksheet.
fn uncached_total(formula: &str, sheet: &Sheet, budget: &mut usize) -> Option<f64> {
    let reference = |s: &str| {
        let s = s.trim().strip_prefix('$').unwrap_or(s.trim());
        let letters = s.bytes().take_while(u8::is_ascii_alphabetic).count();
        let row = s[letters..].strip_prefix('$').unwrap_or(&s[letters..]);
        if !(1..=3).contains(&letters) || row.starts_with('0') || !row.bytes().all(|c| c.is_ascii_digit()) {
            return None;
        }
        cell_at(s)
    };
    let formula = formula.trim();
    if let Some((a, b)) = formula.split_once('*') {
        let number = |s: &str| match sheet.cells.get(&reference(s)?)?.value {
            Value::Number(v, _) => Some(v),
            _ => None,
        };
        let product = number(a)? * number(b)?;
        return product.is_finite().then_some(product);
    }
    let (name, args) = formula.strip_suffix(')')?.split_once('(')?;
    if !name.eq_ignore_ascii_case("SUM") {
        return None;
    }
    let (a, b) = args.split_once(':')?;
    let ((r, c), (end, last)) = (reference(a)?, reference(b)?);
    let mut total = 0.0;
    for (&(_, col), cell) in sheet.cells.range((r.min(end), c.min(last))..=(r.max(end), c.max(last))) {
        *budget = budget.checked_sub(1)?;
        if (c.min(last)..=c.max(last)).contains(&col) {
            match cell.value {
                Value::Number(v, _) => total += v,
                Value::Other => return None,
                Value::Text | Value::None => {}
            }
        }
    }
    total.is_finite().then_some(total)
}
/// A range such as A1:C9, or a single cell.
pub fn area(s: &str) -> Option<Area> {
    let (a, b) = s.split_once(':').unwrap_or((s, s));
    let (a, b) = (cell_at(a)?, cell_at(b)?);
    Some([a.0.min(b.0), a.1.min(b.1), a.0.max(b.0), a.1.max(b.1)])
}
/// Splits references at commas outside quotes, and drops the sheet's name.
fn references(s: &str) -> Vec<String> {
    let (mut out, mut quoted) = (vec![String::new()], false);
    for c in s.chars() {
        match c {
            '\'' => quoted = !quoted,
            ',' if !quoted => out.push(String::new()),
            '!' if !quoted => {
                if let Some(l) = out.last_mut() {
                    l.clear();
                }
            }
            c => {
                if let Some(l) = out.last_mut() {
                    l.push(c);
                }
            }
        }
    }
    out
}
/// Width and height of a paper by its number, in points.
fn paper(n: i64) -> (f64, f64) {
    let mm = |w: f64, h: f64| (w * 72.0 / 25.4, h * 72.0 / 25.4);
    match n {
        3 => (792.0, 1224.0),
        4 => (1224.0, 792.0),
        5 | 14 => (612.0, if n == 5 { 1008.0 } else { 936.0 }),
        6 => (396.0, 612.0),
        7 => (522.0, 756.0),
        8 => mm(297.0, 420.0),
        9 | 10 => mm(210.0, 297.0),
        11 => mm(148.0, 210.0),
        12 => mm(250.0, 354.0),
        13 => mm(182.0, 257.0),
        66 => mm(420.0, 594.0),
        70 => mm(105.0, 148.0),
        _ => (612.0, 792.0),
    }
}

impl Styles {
    fn colour(&self, e: El) -> Option<Rgb> {
        let c = if let Some(v) = e.at("rgb") {
            hex(v)?
        } else if let Some(i) = e.whole("theme") {
            let n = [
                "lt1", "dk1", "lt2", "dk2", "accent1", "accent2", "accent3", "accent4", "accent5", "accent6", "hlink",
                "folHlink",
            ];
            self.palette.named(n.get(i as usize)?)?
        } else {
            match e.whole("indexed")? {
                64 => [0; 3],
                65 => [255; 3],
                i => {
                    let i = usize::try_from(i).ok()?;
                    match self.own.get(i) {
                        Some(c) => *c,
                        None => *INDEXED.get(if i < 8 { i } else { i - 8 })?,
                    }
                }
            }
        };
        let by = e.number("tint").unwrap_or(0.0);
        Some(if by == 0.0 { c } else { lighter(c, by.clamp(-1.0, 1.0)) })
    }
    fn font(&self, e: El, base: &Look) -> Font {
        let mut f = Font {
            look: base.clone(),
            ..Default::default()
        };
        let l = &mut f.look;
        for c in e.children().filter(|c| c.is_element()) {
            let yes = c.at("val").is_none_or(on);
            match c.tag_name().name() {
                "name" | "rFont" => {
                    if let Some(n) = c.at("val") {
                        l.family = n.into();
                    }
                }
                "sz" => l.size = c.number("val").unwrap_or(11.0).clamp(1.0, 409.0),
                "b" => (l.bold, f.set[0]) = (yes, true),
                "i" => (l.italic, f.set[1]) = (yes, true),
                "u" => {
                    f.set[2] = true;
                    l.under = match c.at("val") {
                        Some("none") => Rule::None,
                        Some("double" | "doubleAccounting") => Rule::Double,
                        _ => Rule::Single,
                    }
                }
                "strike" => (l.strike, f.set[3]) = (if yes { Rule::Single } else { Rule::None }, true),
                "color" => {
                    if let Some(v) = self.colour(c) {
                        (l.colour, f.set[4]) = (v, true);
                    }
                }
                "vertAlign" => match c.at("val") {
                    Some("superscript") => (l.rise, l.size) = (l.size * 0.34, l.size * 0.62),
                    Some("subscript") => (l.rise, l.size) = (l.size * -0.12, l.size * 0.62),
                    _ => {}
                },
                "smallCaps" if yes => l.caps = Caps::Small,
                _ => {}
            }
        }
        f
    }
    fn fill(&self, e: El, change: bool) -> Option<Fill> {
        if let Some(g) = e.kid("gradientFill") {
            let stops: Vec<_> = g
                .kids("stop")
                .take(20)
                .filter_map(|s| Some((s.number("position")?.clamp(0.0, 1.0), self.colour(s.kid("color")?)?)))
                .collect();
            return (!stops.is_empty()).then(|| Fill::Shade {
                stops,
                angle: (g.at("type") != Some("path")).then(|| g.number("degree").unwrap_or(0.0)),
                area: [0.0; 4],
                alpha: 1.0,
            });
        }
        let p = e.kid("patternFill")?;
        let c = |k: &str| p.kid(k).and_then(|c| self.colour(c));
        let share = match p.at("patternType") {
            Some("none") => return None,
            None if !change => return None,
            Some("solid") | None => {
                // Conditional rules name the colour as the one behind.
                let c = if change {
                    c("bgColor").or(c("fgColor"))
                } else {
                    c("fgColor")
                };
                return Some(Fill::Flat(c.unwrap_or([0; 3]), 1.0));
            }
            Some("darkGray") => 0.75,
            Some("mediumGray" | "darkGrid" | "darkTrellis") => 0.5,
            Some("lightGray" | "lightGrid" | "lightTrellis") => 0.25,
            Some("gray125") => 0.125,
            Some("gray0625") => 0.0625,
            Some(p) if p.starts_with("dark") => 0.5,
            Some(_) => 0.25,
        };
        // A pattern becomes the colour it has from far away.
        let (a, b) = (c("fgColor").unwrap_or([0; 3]), c("bgColor").unwrap_or([255; 3]));
        Some(Fill::Flat(mix(b, a, share), 1.0))
    }
    fn edge(&self, e: El) -> Option<Edge> {
        let (width, rule) = match e.at("style")? {
            "none" => return None,
            "hair" => (0.25, Rule::Dotted),
            "dotted" => (0.75, Rule::Dotted),
            "dashed" | "dashDot" | "dashDotDot" => (0.75, Rule::Dashed),
            "mediumDashed" | "mediumDashDot" | "mediumDashDotDot" | "slantDashDot" => (1.5, Rule::Dashed),
            "medium" => (1.5, Rule::Single),
            "thick" => (2.25, Rule::Single),
            "double" => (2.25, Rule::Double),
            _ => (0.75, Rule::Single),
        };
        Some(Edge {
            width,
            colour: e.kid("color").and_then(|c| self.colour(c)).unwrap_or([0; 3]),
            rule,
            gap: 0.0,
        })
    }
    fn edges(&self, e: El) -> [Option<Edge>; 4] {
        [
            ["top", "top"],
            ["right", "end"],
            ["bottom", "bottom"],
            ["left", "start"],
        ]
        .map(|k| k.into_iter().find_map(|k| e.kid(k)).and_then(|b| self.edge(b)))
    }
    fn read(&mut self, e: El) {
        if let Some(i) = e.path("colors/indexedColors") {
            self.own = i
                .kids("rgbColor")
                .take(64)
                .map(|c| c.at("rgb").and_then(hex).unwrap_or([0; 3]))
                .collect();
        }
        let list = |k: &str| {
            e.kid(k)
                .into_iter()
                .flat_map(|l| l.children())
                .filter(|c| c.is_element())
                .take(70_000)
        };
        let plain = Look {
            family: "Calibri".into(),
            size: 11.0,
            ..Default::default()
        };
        self.fonts = list("fonts").map(|f| self.font(f, &plain)).collect();
        if self.fonts.is_empty() {
            self.fonts.push(Font {
                look: plain.clone(),
                ..Default::default()
            });
        }
        self.fills = list("fills").map(|f| self.fill(f, false)).collect();
        self.edges = list("borders")
            .map(|b| {
                let cross = b.kid("diagonal").and_then(|d| self.edge(d));
                let yes = |k: &str| b.at(k).is_some_and(on);
                (
                    self.edges(b),
                    [
                        cross.filter(|_| yes("diagonalDown")),
                        cross.filter(|_| yes("diagonalUp")),
                    ],
                )
            })
            .collect();
        for n in list("numFmts") {
            if let (Some(i), Some(c)) = (n.whole("numFmtId"), n.at("formatCode")) {
                self.codes.insert(i, c.to_owned());
            }
        }
        let looks: Vec<Rc<Look>> = self.fonts.iter().map(|f| Rc::new(f.look.clone())).collect();
        self.formats = list("cellXfs")
            .map(|x| {
                let n = |k: &str| x.whole(k).unwrap_or(0).max(0) as usize;
                let a = x.kid("alignment");
                let at = |k: &str| a.and_then(|a| a.at(k));
                let (edges, cross) = self.edges.get(n("borderId")).copied().unwrap_or_default();
                let look = looks.get(n("fontId")).or(looks.first()).cloned().unwrap_or_default();
                let turn = a.and_then(|a| a.whole("textRotation")).unwrap_or(0);
                let f = Format {
                    side: match at("horizontal") {
                        Some("left") => Side::Is(Align::Start),
                        Some("center") => Side::Is(Align::Centre),
                        Some("right") => Side::Is(Align::End),
                        Some("justify") => Side::Is(Align::Justify),
                        Some("distributed") => Side::Is(Align::Spread),
                        Some("centerContinuous") => Side::Across,
                        Some("fill") => Side::Repeat,
                        _ => Side::Kind,
                    },
                    valign: match at("vertical") {
                        Some("top" | "justify") => 0.0,
                        Some("center" | "distributed") => 0.5,
                        _ => 1.0,
                    },
                    wrap: at("wrapText").is_some_and(on),
                    shrink: at("shrinkToFit").is_some_and(on),
                    indent: a.and_then(|a| a.number("indent")).unwrap_or(0.0).clamp(0.0, 250.0) * look.size * 0.8,
                    turn: match turn {
                        255 => 255,
                        91..=180 => 90 - turn as i32,
                        t => t.clamp(0, 90) as i32,
                    },
                    fill: self.fills.get(n("fillId")).cloned().flatten(),
                    edges,
                    cross,
                    look,
                };
                let id = x.whole("numFmtId").unwrap_or(0);
                let code = self.codes.get(&id).map_or(numbers::built_in(id), String::as_str);
                (Rc::new(f), Rc::from(code))
            })
            .collect();
        if self.formats.is_empty() {
            let f = Format {
                look: looks.first().cloned().unwrap_or_default(),
                ..Default::default()
            };
            self.formats.push((Rc::new(f), "General".into()));
        }
        self.changes = list("dxfs")
            .map(|d| Change {
                font: d.kid("font").map(|f| self.font(f, &plain)),
                fill: d.kid("fill").and_then(|f| self.fill(f, true)),
                edges: d.kid("border").map(|b| self.edges(b)).unwrap_or_default(),
            })
            .collect();
    }
}
pub fn mix(a: Rgb, b: Rgb, share: f64) -> Rgb {
    [0, 1, 2].map(|i| (a[i] as f64 * (1.0 - share) + b[i] as f64 * share).round() as u8)
}
/// Codes such as `_x000D_` that stand for letters XML can't hold.
fn unescaped(t: String) -> String {
    if !t.contains("_x") {
        return t;
    }
    let mut out = String::with_capacity(t.len());
    let mut rest = t.as_str();
    while let Some(i) = rest.find("_x") {
        out += &rest[..i];
        let code = rest
            .get(i + 2..i + 6)
            .filter(|_| rest.as_bytes().get(i + 6) == Some(&b'_'));
        match code
            .and_then(|c| u32::from_str_radix(c, 16).ok())
            .and_then(char::from_u32)
        {
            Some(c) => {
                out.extend((c != '\r').then_some(c));
                rest = &rest[i + 7..];
            }
            None => {
                out += "_x";
                rest = &rest[i + 2..];
            }
        }
    }
    out + rest
}

/// Text with the look of each part; None for the look of the cell.
type Rich = Vec<(String, Option<Rc<Look>>)>;
fn rich(e: El, s: &Styles) -> Rich {
    let base = s.fonts.first().map(|f| f.look.clone()).unwrap_or_default();
    let mut v = vec![];
    for c in e.children().filter(|c| c.is_element()) {
        match c.tag_name().name() {
            "t" => v.push((unescaped(c.words()), None)),
            "r" => {
                let t = c.kid("t").map(|t| unescaped(t.words())).unwrap_or_default();
                v.push((t, c.kid("rPr").map(|p| Rc::new(s.font(p, &base).look))));
            }
            _ => {}
        }
    }
    v
}
/// Days since the start of the calendar for a date such as 2024-03-15T10:30:00.
fn iso(t: &str, late: bool) -> Option<f64> {
    let (d, h) = t.trim().trim_end_matches('Z').split_once('T').unwrap_or((t.trim(), ""));
    let mut p = d.split('-').map(|p| p.parse::<i64>().ok());
    let (y, m, d) = (p.next()??, p.next()??, p.next()??);
    if !(1900..=9999).contains(&y) || !(1..=12).contains(&m) || !(1..=31).contains(&d) {
        return None;
    }
    let (y2, m2) = if m > 2 { (y, m - 3) } else { (y - 1, m + 9) };
    let civil = 365 * y2 + y2 / 4 - y2 / 100 + y2 / 400 + (153 * m2 + 2) / 5 + d - 1 - 719_468;
    // Excel's 1900 calendar erroneously counts 29 February 1900; 1904 starts on 1904-01-01.
    let days = if late {
        civil + 24_107
    } else if civil < -25_508 {
        civil + 25_568
    } else {
        civil + 25_569
    };
    let mut secs = 0.0;
    for (p, k) in h.split(':').zip([3600.0, 60.0, 1.0]) {
        secs += p.parse::<f64>().unwrap_or(0.0) * k;
    }
    Some(days as f64 + secs / 86_400.0)
}

pub fn read(b: &[u8], ink: &mut Ink) -> Result<Vec<Sheet>> {
    let mut pack = Pack::open(b)?;
    let main = pack
        .rels("")
        .into_values()
        .find(|r| r.kind == "officeDocument" && !r.outside)
        .map_or("xl/workbook.xml".to_owned(), |r| r.target);
    let text = pack
        .text(&main)
        .ok_or_else(|| FfError::damaged("the workbook has no list of sheets"))?;
    let doc = tree(&text)?;
    let book = doc.root_element();
    if !book.is("workbook") {
        return Err(FfError::damaged("the workbook has no list of sheets"));
    }
    let rels = pack.rels(&main);
    let part = |k: &str| {
        rels.values()
            .find(|r| r.kind == k && !r.outside)
            .map(|r| r.target.clone())
    };
    let mut styles = Styles::default();
    if let Some(t) = part("theme").and_then(|p| pack.text(&p)) {
        if let Ok(d) = tree(&t) {
            styles.palette.theme = Rc::new(Theme::read(d.root_element()));
        }
    }
    let t = part("styles")
        .and_then(|p| pack.text(&p))
        .unwrap_or_else(|| "<a/>".into());
    match tree(&t) {
        Ok(d) => styles.read(d.root_element()),
        Err(_) => {
            ink.miss("cell formats that could not be read");
            styles.read(tree("<a/>")?.root_element());
        }
    }
    let mut strings: Vec<Rich> = vec![];
    if let Some(t) = part("sharedStrings").and_then(|p| pack.text(&p)) {
        strings = tree(&t)?.root_element().kids("si").map(|s| rich(s, &styles)).collect();
    }
    let late = book.kid("workbookPr").and_then(|p| p.at("date1904")).is_some_and(on);
    let mut names: HashMap<(usize, String), String> = HashMap::new();
    for n in book
        .kid("definedNames")
        .into_iter()
        .flat_map(|d| d.kids("definedName"))
        .take(100_000)
    {
        if let (Some(s), Some(k)) = (n.whole("localSheetId"), n.at("name")) {
            names.insert((s.max(0) as usize, k.to_owned()), n.words());
        }
    }
    let mut out = vec![];
    let mut total = 0;
    for (i, s) in book.kid("sheets").into_iter().flat_map(|s| s.kids("sheet")).enumerate() {
        if matches!(s.at("state"), Some("hidden" | "veryHidden")) {
            continue;
        }
        let Some(r) = s.rel("id").and_then(|i| rels.get(i)).filter(|r| !r.outside) else {
            continue;
        };
        if !matches!(r.kind.as_str(), "worksheet" | "chartsheet") {
            ink.miss("sheets with macros or dialogs");
            continue;
        }
        ink.place = format!("“{}”", s.at("name").unwrap_or(""));
        let Some(t) = pack.text(&r.target) else {
            return Err(FfError::damaged("a sheet of the workbook is missing"));
        };
        let d = tree(&t)?;
        let mut sheet = Reader {
            styles: &styles,
            strings: &strings,
            late,
            pack: &mut pack,
            ink,
        }
        .sheet(d.root_element(), s.at("name").unwrap_or(""), &r.target)?;
        total += sheet.cells.len();
        if total > MOST_CELLS {
            return Err(FfError::invalid("the workbook has more than three million cells"));
        }
        if let Some(a) = names.get(&(i, "_xlnm.Print_Area".to_owned())) {
            // The first cell of a formula is not its result. Names of sheets in quotes may hold anything.
            let formula = a.split('\'').step_by(2).any(|p| p.contains('('));
            if !formula {
                sheet.areas = references(a).iter().filter_map(|a| area(a)).take(1000).collect();
            }
            if sheet.areas.is_empty() && !a.trim().is_empty() {
                ink.miss("print areas that a formula works out, so the whole sheet is printed");
            }
        }
        if let Some(t) = names.get(&(i, "_xlnm.Print_Titles".to_owned())) {
            for t in references(t) {
                let t = t.replace('$', "");
                let Some((a, b)) = t.split_once(':') else { continue };
                if let (Ok(a), Ok(b)) = (a.parse::<usize>(), b.parse::<usize>()) {
                    sheet.title_rows = (a >= 1 && a <= b && b <= 1_048_576).then(|| (a - 1, b - 1));
                } else if let (Some(a), Some(b)) = (cell_at(&format!("{a}1")), cell_at(&format!("{b}1"))) {
                    sheet.title_cols = (a.1 <= b.1).then_some((a.1, b.1));
                }
            }
        }
        out.push(sheet);
    }
    ink.place.clear();
    Ok(out)
}

struct Reader<'a, 'b> {
    styles: &'a Styles,
    strings: &'a [Rich],
    late: bool,
    pack: &'a mut Pack<'b>,
    ink: &'a mut Ink,
}
impl Reader<'_, '_> {
    fn sheet(&mut self, e: El, name: &str, part: &str) -> Result<Sheet> {
        let mut s = Sheet {
            name: name.to_owned(),
            paper: (612.0, 792.0),
            ..Default::default()
        };
        let usual = Rc::new(self.styles.fonts.first().map(|f| f.look.clone()).unwrap_or_default());
        s.look = usual.clone();
        // Widths count digits of the usual font, in whole pixels.
        let digit = (self.ink.width("0", &usual)? * 96.0 / 72.0).round().max(1.0);
        let width = |chars: f64| {
            let c = chars.clamp(0.0, 255.0);
            ((256.0 * c + (128.0 / digit).trunc()) / 256.0 * digit).trunc() * 0.75
        };
        let f = e.kid("sheetFormatPr");
        let base = f
            .and_then(|f| f.number("baseColWidth"))
            .unwrap_or(8.0)
            .clamp(0.0, 255.0);
        s.width = match f.and_then(|f| f.number("defaultColWidth")) {
            Some(w) => width(w),
            None => ((base * digit + 5.0) / 8.0).ceil() * 8.0 * 0.75,
        };
        s.height = f
            .and_then(|f| f.number("defaultRowHeight"))
            .unwrap_or(usual.size * 1.36)
            .clamp(0.0, 409.5);
        let empty_hidden = f.and_then(|f| f.at("zeroHeight")).is_some_and(on);
        for c in e.kid("cols").into_iter().flat_map(|c| c.kids("col")).take(20_000) {
            let (Some(a), Some(b)) = (c.whole("min"), c.whole("max")) else {
                continue;
            };
            let w = if c.at("hidden").is_some_and(on) {
                0.0
            } else {
                c.number("width").map_or(s.width, width)
            };
            for i in a.clamp(1, 16_384)..=b.clamp(1, 16_384) {
                s.cols.insert(i as usize - 1, w);
            }
        }
        let v = e.kid("sheetViews").and_then(|v| v.kid("sheetView"));
        s.rtl = v.and_then(|v| v.at("rightToLeft")).is_some_and(on);
        let zeros = v.and_then(|v| v.at("showZeros")).is_none_or(on);
        self.cells(e, &mut s, zeros)?;
        if empty_hidden {
            s.height = 0.0;
        }
        for m in e
            .kid("mergeCells")
            .into_iter()
            .flat_map(|m| m.kids("mergeCell"))
            .take(200_000)
        {
            if let Some(a) = m.at("ref").and_then(area) {
                s.merged.push(a);
            }
        }
        let own = self.pack.rels(part);
        for h in e
            .kid("hyperlinks")
            .into_iter()
            .flat_map(|h| h.kids("hyperlink"))
            .take(100_000)
        {
            let to = h.rel("id").and_then(|i| own.get(i)).filter(|r| r.outside);
            if let (Some(r), Some(a)) = (to, h.at("ref").and_then(area)) {
                if let Some(c) = s.cells.get_mut(&(a[0], a[1])) {
                    let there = h.at("location").map(|l| format!("#{l}")).unwrap_or_default();
                    c.link = Some(Rc::new(Target::Web(format!("{}{there}", r.target))));
                }
            }
        }
        for r in own.values().filter(|r| r.kind == "table" && !r.outside) {
            if let Some(t) = self.pack.text(&r.target) {
                if let Ok(d) = tree(&t) {
                    self.table(d.root_element(), &mut s);
                }
            }
        }
        self.rules(e, &mut s);
        self.settings(e, &mut s);
        s.measure(self.ink)?;
        if own
            .values()
            .any(|r| r.kind == "comments" || r.kind == "threadedComment")
        {
            self.ink.miss("comments on cells");
        }
        if e.descendants().any(|d| d.is("sparklineGroup")) {
            self.ink.miss("small charts inside cells");
        }
        if e.kid("oleObjects").is_some() {
            self.ink.miss("embedded objects");
        }
        if e.kid("controls").is_some() {
            self.ink.miss("form controls");
        }
        if let Some(r) = e
            .kid("drawing")
            .and_then(|d| d.rel("id"))
            .and_then(|i| own.get(i))
            .filter(|r| !r.outside)
        {
            self.drawings(&r.target, &mut s)?;
        }
        Ok(s)
    }
    fn cells(&mut self, e: El, s: &mut Sheet, zeros: bool) -> Result<()> {
        let (mut row, mut n) = (0usize, 0);
        let mut pending = Vec::new();
        for r in e.kid("sheetData").into_iter().flat_map(|d| d.kids("row")) {
            row = r.whole("r").map_or(row + 1, |v| v.clamp(1, 1_048_576) as usize);
            let at = row - 1;
            let own = r.number("ht").map(|h| h.clamp(0.0, 409.5));
            if r.at("hidden").is_some_and(on) {
                s.rows.insert(at, 0.0);
            } else if let Some(h) = own {
                s.rows.insert(at, h);
            }
            let mut col = 0;
            for c in r.kids("c") {
                if let Some(p) = c.at("r").and_then(cell_at) {
                    col = p.1;
                }
                let i = c.whole("s").unwrap_or(0).max(0) as usize;
                let (format, code) = self.styles.formats.get(i).unwrap_or(&self.styles.formats[0]);
                let mut cell = Cell {
                    format: format.clone(),
                    ..Default::default()
                };
                let missing = unworked(c);
                if missing {
                    cell.value = Value::Other;
                    pending.push(((at, col), c, code));
                } else {
                    self.value(c, code, zeros, &mut cell, None);
                }
                if missing || !cell.text.is_empty() || i > 0 {
                    s.cells.insert((at, col), cell);
                    n += 1;
                    if n > MOST_CELLS {
                        return Err(FfError::invalid("the workbook has more than three million cells"));
                    }
                }
                col = (col + 1).min(16_383);
            }
        }
        let mut budget = MOST_CELLS;
        for (pos, c, code) in pending {
            let result = c
                .kid("f")
                .filter(|_| c.at("t").unwrap_or("n") == "n")
                .and_then(|f| uncached_total(&f.words(), s, &mut budget));
            if let (Some(value), Some(cell)) = (result, s.cells.get_mut(&pos)) {
                self.value(c, code, zeros, cell, Some(value));
            } else {
                self.ink.unworked(&s.name, cell_name(pos.0, pos.1));
            }
        }
        Ok(())
    }
    fn value(&mut self, c: El, code: &str, zeros: bool, cell: &mut Cell, computed: Option<f64>) {
        let look = cell.format.look.clone();
        let v = computed
            .map(|v| v.to_string())
            .or_else(|| c.kid("v").map(|v| v.words()));
        let text = |t: String, code: &str| if code == "General" { t } else { numbers::text(&t, code) };
        match c.at("t").unwrap_or("n") {
            "s" | "inlineStr" => {
                let own;
                let r = if let Some(i) = c.kid("is") {
                    own = rich(i, self.styles);
                    &own
                } else {
                    let i = v.and_then(|v| v.trim().parse::<usize>().ok());
                    match i.and_then(|i| self.strings.get(i)) {
                        Some(r) => r,
                        None => return,
                    }
                };
                cell.value = Value::Text;
                cell.text = r
                    .iter()
                    .map(|(t, l)| {
                        let t = if r.len() == 1 { text(t.clone(), code) } else { t.clone() };
                        (t, l.clone().unwrap_or_else(|| look.clone()))
                    })
                    .collect();
            }
            "str" => {
                cell.value = Value::Text;
                cell.text = v.map(|v| (text(unescaped(v), code), look)).into_iter().collect();
            }
            "b" => {
                cell.value = Value::Other;
                let t = if v.as_deref().is_some_and(|v| on(v.trim())) {
                    "TRUE"
                } else {
                    "FALSE"
                };
                cell.text = vec![(t.into(), look)];
            }
            "e" => {
                cell.value = Value::Other;
                cell.text = v.map(|v| (v, look)).into_iter().collect();
            }
            kind => {
                let Some(v) = v else { return };
                let v = if kind == "d" {
                    iso(&v, self.late)
                } else {
                    v.trim().parse::<f64>().ok()
                };
                let Some(v) = v.filter(|v| v.is_finite()) else { return };
                if v == 0.0 && !zeros {
                    return;
                }
                let shown = numbers::show(v, code, self.late);
                cell.value = Value::Number(v, shown.general);
                cell.fill = shown.fill;
                let look = match shown.colour {
                    Some(c) => Rc::new(Look {
                        colour: c,
                        ..(*look).clone()
                    }),
                    None => look,
                };
                cell.text = vec![(shown.text, look)];
            }
        }
    }
    fn settings(&mut self, e: El, s: &mut Sheet) {
        let p = e.kid("pageSetup");
        s.paper = paper(p.and_then(|p| p.whole("paperSize")).unwrap_or(1));
        if p.and_then(|p| p.at("orientation")) == Some("landscape") {
            s.paper = (s.paper.1, s.paper.0);
        }
        // A sheet that is nothing but a chart fills one page, lying down unless it says otherwise.
        let chart = e.is("chartsheet");
        if chart && p.and_then(|p| p.at("orientation")).is_none_or(|o| o == "default") {
            s.paper = (s.paper.0.max(s.paper.1), s.paper.0.min(s.paper.1));
        }
        s.scale = p.and_then(|p| p.number("scale")).unwrap_or(100.0).clamp(10.0, 400.0) / 100.0;
        let fit = e
            .path("sheetPr/pageSetUpPr")
            .and_then(|p| p.at("fitToPage"))
            .is_some_and(on);
        if fit {
            let n = |k: &str| p.and_then(|p| p.whole(k)).unwrap_or(1).clamp(0, 32_767) as usize;
            s.fit = Some((n("fitToWidth"), n("fitToHeight")));
        }
        if chart {
            s.fit = Some((1, 1));
        }
        s.across_first = p.and_then(|p| p.at("pageOrder")) == Some("overThenDown");
        if p.and_then(|p| p.at("useFirstPageNumber")).is_some_and(on) {
            s.first_number = p.and_then(|p| p.whole("firstPageNumber"));
        }
        if let Some(m) = e.kid("pageMargins") {
            let g = |k: &str, d: f64| m.number(k).map_or(d, |v| (v * 72.0).clamp(0.0, 1000.0));
            s.margin = [g("top", 54.0), g("right", 50.4), g("bottom", 54.0), g("left", 50.4)];
            s.header = g("header", 21.6);
            s.footer = g("footer", 21.6);
        }
        if let Some(o) = e.kid("printOptions") {
            let yes = |k: &str| o.at(k).is_some_and(on);
            s.grid = yes("gridLines");
            s.centre = [yes("horizontalCentered"), yes("verticalCentered")];
            if yes("headings") {
                self.ink.miss("row and column headings");
            }
        }
        let breaks = |k: &str| {
            let b = e.kid(k).into_iter().flat_map(|b| b.kids("brk")).take(20_000);
            let mut v: Vec<usize> = b.filter_map(|b| b.whole("id")).map(|i| i.max(0) as usize).collect();
            v.sort_unstable();
            v
        };
        (s.row_breaks, s.col_breaks) = (breaks("rowBreaks"), breaks("colBreaks"));
        if let Some(h) = e.kid("headerFooter") {
            let t = |k: &str| h.kid(k).map(|t| t.words()).filter(|t| !t.is_empty());
            let yes = |k: &str| h.at(k).is_some_and(on);
            s.heads[0] = [t("oddHeader"), t("oddFooter")];
            // An empty first page is asked for as well as one with its own text.
            let some = |v: [Option<String>; 2]| v.map(|v| Some(v.unwrap_or_default()));
            if yes("differentFirst") {
                s.heads[1] = some([t("firstHeader"), t("firstFooter")]);
            }
            if yes("differentOddEven") {
                s.heads[2] = some([t("evenHeader"), t("evenFooter")]);
            }
        }
    }
    /// Ready-made colours of a table.
    fn table(&mut self, e: El, s: &mut Sheet) {
        let Some(a) = e.at("ref").and_then(area) else { return };
        let Some(i) = e.kid("tableStyleInfo") else { return };
        let Some(name) = i.at("name").and_then(|n| n.strip_prefix("TableStyle")) else {
            if i.at("name").is_some() {
                self.ink.miss("ready-made colours of a table");
            }
            return;
        };
        let at = name.find(|c: char| c.is_ascii_digit()).unwrap_or(name.len());
        let (kind, n) = (&name[..at], name[at..].parse::<usize>().unwrap_or(1).max(1));
        let accent = match (n - 1) % 7 {
            0 => self.styles.palette.named("dk1"),
            k => self.styles.palette.named(&format!("accent{k}")),
        }
        .unwrap_or([79, 129, 189]);
        let set = (n - 1) / 7;
        let line = |c: Rgb, w: f64| Edge {
            width: w,
            colour: c,
            rule: Rule::Single,
            gap: 0.0,
        };
        let light = |by: f64| {
            if accent == [0; 3] {
                lighter(accent, by * 0.85 + 0.12)
            } else {
                lighter(accent, by)
            }
        };
        // Head fill and letters, bands, body, and lines around and between.
        let (head, letters, bands, body, outer, inner) = match (kind, set) {
            ("Light", 0) => (None, [0; 3], [Some(light(0.8)), None], None, None, None),
            ("Light", 1) => (
                Some(accent),
                [255; 3],
                [None, None],
                None,
                Some(line(accent, 0.75)),
                Some(line(accent, 0.75)),
            ),
            ("Light", _) => (
                None,
                [0; 3],
                [Some(light(0.8)), None],
                None,
                Some(line(accent, 0.75)),
                Some(line(accent, 0.75)),
            ),
            ("Medium", 0) => (
                Some(accent),
                [255; 3],
                [Some(light(0.8)), None],
                None,
                Some(line(light(0.4), 0.75)),
                Some(line(light(0.4), 0.75)),
            ),
            ("Medium", 1) => (
                Some(accent),
                [255; 3],
                [Some(light(0.6)), Some(light(0.8))],
                None,
                None,
                Some(line([255; 3], 0.75)),
            ),
            ("Medium", 2) => (
                Some(accent),
                [255; 3],
                [Some([217; 3]), None],
                None,
                Some(line([0; 3], 1.5)),
                None,
            ),
            ("Medium", _) => (
                Some(light(0.8)),
                [0; 3],
                [Some(light(0.6)), Some(light(0.8))],
                None,
                Some(line(light(0.4), 0.75)),
                Some(line(light(0.4), 0.75)),
            ),
            _ => (
                Some([0; 3]),
                [255; 3],
                [Some(lighter(accent, -0.25)), Some(accent)],
                Some([255; 3]),
                None,
                None,
            ),
        };
        let heads = e.whole("headerRowCount").unwrap_or(1).clamp(0, 1) as usize;
        let totals = e.whole("totalsRowCount").unwrap_or(0).clamp(0, 1) as usize;
        let yes = |k: &str| i.at(k).is_some_and(on);
        let (stripes, first, last) = (yes("showRowStripes"), yes("showFirstColumn"), yes("showLastColumn"));
        if (a[2] - a[0] + 1).saturating_mul(a[3] - a[1] + 1) > 500_000 {
            self.ink.miss("ready-made colours of a table");
            return;
        }
        for r in a[0]..=a[2] {
            let top = r < a[0] + heads;
            let low = totals > 0 && r == a[2];
            for c in a[1]..=a[3] {
                let usual = self.styles.formats[0].0.clone();
                let cell = s.cells.entry((r, c)).or_insert_with(|| Cell {
                    format: usual,
                    ..Default::default()
                });
                let mut f = (*cell.format).clone();
                let band = (r - a[0]).saturating_sub(heads) % 2;
                let fill = match (top, low) {
                    (true, _) => head,
                    (_, true) => None,
                    _ if stripes => bands[band],
                    _ => bands[1].filter(|_| kind != "Light"),
                };
                if f.fill.is_none() {
                    f.fill = fill.map(|c| Fill::Flat(c, 1.0));
                }
                let edge = |out: bool, across: bool| match (out, across) {
                    (true, _) => outer.or(inner),
                    (_, true) => inner,
                    _ => inner.filter(|_| kind == "Medium" && set != 0 || kind == "Light" && set == 2),
                };
                for (k, e) in [
                    edge(r == a[0], true),
                    edge(c == a[3], false),
                    edge(r == a[2], true),
                    edge(c == a[1], false),
                ]
                .into_iter()
                .enumerate()
                {
                    f.edges[k] = f.edges[k].or(e);
                }
                if kind == "Light" && set == 0 {
                    let l = Some(line(accent, 0.75));
                    if top || r == a[0] {
                        f.edges[0] = f.edges[0].or(l);
                    }
                    if top || r == a[2] {
                        f.edges[2] = f.edges[2].or(l);
                    }
                }
                if low && f.edges[0].is_none() {
                    f.edges[0] = Some(Edge {
                        rule: Rule::Double,
                        ..line(accent, 2.25)
                    });
                }
                let strong = top || low || first && c == a[1] || last && c == a[3];
                let dress = |l: &Rc<Look>| {
                    let mut l = (**l).clone();
                    l.bold |= strong;
                    let own = l.colour != [0; 3];
                    if !own && top {
                        l.colour = letters;
                    } else if let (false, Some(b)) = (own || low, body) {
                        l.colour = b;
                    }
                    Rc::new(l)
                };
                f.look = dress(&f.look);
                for t in &mut cell.text {
                    t.1 = dress(&t.1);
                }
                cell.format = Rc::new(f);
            }
        }
    }
    /// Conditional formats whose conditions can be judged from the stored values.
    fn rules(&mut self, e: El, s: &mut Sheet) {
        let mut all: Vec<(i64, Vec<Area>, El)> = vec![];
        for c in e.kids("conditionalFormatting").take(20_000) {
            let areas: Vec<Area> = c
                .at("sqref")
                .unwrap_or("")
                .split_whitespace()
                .take(5000)
                .filter_map(area)
                .collect();
            for r in c.kids("cfRule").take(1000) {
                all.push((r.whole("priority").unwrap_or(0), areas.clone(), r));
            }
        }
        all.sort_by_key(|r| r.0);
        let mut done: HashMap<(usize, usize), ([bool; 3], bool)> = HashMap::new();
        let mut budget = 20_000_000usize;
        for (_, areas, r) in all {
            let mut at: Vec<(usize, usize)> = vec![];
            for a in &areas {
                for row in a[0]..=a[2].min(a[0] + 1_048_575) {
                    if s.cells.range((row, 0)..).next().is_none() {
                        break;
                    }
                    at.extend(s.cells.range((row, a[1])..=(row, a[3])).map(|c| *c.0));
                    budget = budget.saturating_sub(1);
                }
            }
            budget = budget.saturating_sub(at.len());
            if budget == 0 {
                self.ink.miss("conditional colours");
                return;
            }
            let number = |p: &(usize, usize)| match s.cells.get(p).map(|c| &c.value) {
                Some(Value::Number(v, _)) => Some(*v),
                _ => None,
            };
            let words = |p: &(usize, usize)| -> String {
                s.cells
                    .get(p)
                    .map(|c| c.text.iter().map(|t| t.0.as_str()).collect())
                    .unwrap_or_default()
            };
            let mut values: Vec<f64> = at.iter().filter_map(number).collect();
            values.sort_by(f64::total_cmp);
            let kind = r.at("type").unwrap_or("");
            let formulas: Vec<String> = r.kids("formula").map(|f| f.words()).collect();
            // Only plain values; anything else would have to be calculated.
            let plain: Vec<Option<(Option<f64>, String)>> = formulas
                .iter()
                .map(|f| {
                    let f = f.trim();
                    if let Ok(v) = f.parse::<f64>() {
                        return Some((Some(v), String::new()));
                    }
                    if let Some(p) = cell_at(f).filter(|_| f.matches('$').count() == 2) {
                        return Some((number(&p), words(&p)));
                    }
                    let q = f.strip_prefix('"')?.strip_suffix('"')?;
                    Some((None, q.replace("\"\"", "\"")))
                })
                .collect();
            let limit = |c: El| -> Option<f64> {
                let (lo, hi) = (*values.first()?, *values.last()?);
                let v = c.number("val");
                Some(match c.at("type") {
                    Some("min" | "autoMin") => lo,
                    Some("max" | "autoMax") => hi,
                    Some("percent") => lo + (hi - lo) * v? / 100.0,
                    Some("percentile") => {
                        let i = v?.clamp(0.0, 100.0) / 100.0 * (values.len() - 1) as f64;
                        let k = i.floor() as usize;
                        let next = values[(k + 1).min(values.len() - 1)];
                        values[k] + (next - values[k]) * i.fract()
                    }
                    _ => v?,
                })
            };
            match kind {
                "colorScale" => {
                    let Some(c) = r.kid("colorScale") else { continue };
                    let limits: Vec<f64> = c.kids("cfvo").filter_map(limit).collect();
                    let colours: Vec<Rgb> = c.kids("color").filter_map(|c| self.styles.colour(c)).collect();
                    if limits.len() < 2 || limits.len() != colours.len() {
                        continue;
                    }
                    let shades: Vec<_> = at
                        .iter()
                        .filter_map(|p| {
                            let v = number(p)?;
                            let k = limits.iter().rposition(|l| v >= *l).unwrap_or(0).min(limits.len() - 2);
                            let d = limits[k + 1] - limits[k];
                            let share = if d > 0.0 {
                                ((v - limits[k]) / d).clamp(0.0, 1.0)
                            } else {
                                0.0
                            };
                            Some((*p, mix(colours[k], colours[k + 1], share)))
                        })
                        .collect();
                    for (p, c) in shades {
                        let d = done.entry(p).or_default();
                        if d.1 || d.0[1] {
                            continue;
                        }
                        d.0[1] = true;
                        if let Some(x) = s.cells.get_mut(&p) {
                            Rc::make_mut(&mut x.format).fill = Some(Fill::Flat(c, 1.0));
                        }
                    }
                    continue;
                }
                "dataBar" => {
                    let Some(b) = r.kid("dataBar") else { continue };
                    let limits: Vec<f64> = b.kids("cfvo").filter_map(limit).collect();
                    let c = b
                        .kid("color")
                        .and_then(|c| self.styles.colour(c))
                        .unwrap_or([99, 142, 198]);
                    let [lo, hi] = limits[..] else { continue };
                    let lo = if lo > 0.0 { 0.0 } else { lo };
                    let bars: Vec<_> = at.iter().filter_map(|p| Some((*p, number(p)?))).collect();
                    let fill = Fill::Shade {
                        stops: vec![(0.0, c), (1.0, mix(c, [255; 3], 0.6))],
                        angle: Some(0.0),
                        area: [0.0; 4],
                        alpha: 1.0,
                    };
                    for (p, v) in bars {
                        if let Some(x) = s.cells.get_mut(&p) {
                            let share = if hi > lo { (v - lo) / (hi - lo) } else { 0.0 };
                            x.bar = Some((share, fill.clone()));
                            if b.at("showValue").is_some_and(|v| !on(v)) {
                                x.text.clear();
                            }
                        }
                    }
                    continue;
                }
                "iconSet" => {
                    self.ink.miss("icons in cells");
                    continue;
                }
                _ => {}
            }
            let rank = r.whole("rank").unwrap_or(10).max(0) as usize;
            let bottom = r.at("bottom").is_some_and(on);
            let n = if r.at("percent").is_some_and(on) {
                values.len() * rank / 100
            } else {
                rank
            }
            .max(1);
            let edge = if bottom {
                values.get(n - 1).or(values.last())
            } else {
                values.get(values.len().saturating_sub(n))
            };
            let edge = edge.copied();
            let mean = values.iter().sum::<f64>() / values.len().max(1) as f64;
            let above = r.at("aboveAverage").is_none_or(on);
            let same = r.at("equalAverage").is_some_and(on);
            let mut seen: HashMap<String, usize> = HashMap::new();
            if matches!(kind, "duplicateValues" | "uniqueValues") {
                for p in &at {
                    let w = words(p).to_lowercase();
                    if !w.is_empty() {
                        *seen.entry(w).or_default() += 1;
                    }
                }
            }
            let find = r.at("text").unwrap_or("").to_lowercase();
            let judged = match kind {
                "cellIs" => !plain.is_empty() && plain.iter().all(Option::is_some),
                "containsText" | "notContainsText" | "beginsWith" | "endsWith" | "containsBlanks"
                | "notContainsBlanks" | "containsErrors" | "notContainsErrors" | "duplicateValues" | "uniqueValues"
                | "top10" | "aboveAverage" => true,
                _ => false,
            };
            if !judged {
                self.ink.miss("conditional colours that depend on a formula");
                continue;
            }
            let compare = |p: &(usize, usize), i: usize| -> Option<std::cmp::Ordering> {
                let (n, t) = plain.get(i)?.as_ref()?;
                match (number(p), n) {
                    (Some(a), Some(b)) => a.partial_cmp(b),
                    // Text counts as larger than any number.
                    (None, Some(_)) => (!words(p).is_empty()).then_some(std::cmp::Ordering::Greater),
                    (Some(_), None) => Some(std::cmp::Ordering::Less),
                    _ => Some(words(p).to_lowercase().cmp(&t.to_lowercase())),
                }
            };
            let holds = |p: &(usize, usize)| -> bool {
                let w = || words(p).to_lowercase();
                match kind {
                    "cellIs" => {
                        let (a, b) = (compare(p, 0), compare(p, 1));
                        let between = || a.is_some_and(|a| a.is_ge()) && b.is_some_and(|b| b.is_le());
                        match r.at("operator").unwrap_or("equal") {
                            "lessThan" => a.is_some_and(|a| a.is_lt()),
                            "lessThanOrEqual" => a.is_some_and(|a| a.is_le()),
                            "greaterThan" => a.is_some_and(|a| a.is_gt()),
                            "greaterThanOrEqual" => a.is_some_and(|a| a.is_ge()),
                            "notEqual" => a.is_some_and(|a| a.is_ne()),
                            "between" => between(),
                            "notBetween" => a.is_some() && !between(),
                            _ => a.is_some_and(|a| a.is_eq()),
                        }
                    }
                    "containsText" => w().contains(&find),
                    "notContainsText" => !w().contains(&find),
                    "beginsWith" => w().starts_with(&find),
                    "endsWith" => w().ends_with(&find),
                    "containsBlanks" => w().trim().is_empty(),
                    "notContainsBlanks" => !w().trim().is_empty(),
                    "containsErrors" => w().starts_with('#'),
                    "notContainsErrors" => !w().starts_with('#'),
                    "duplicateValues" => seen.get(&w()).is_some_and(|n| *n > 1),
                    "uniqueValues" => seen.get(&w()) == Some(&1),
                    "top10" => number(p)
                        .zip(edge)
                        .is_some_and(|(v, e)| if bottom { v <= e } else { v >= e }),
                    _ => number(p).is_some_and(|v| same && v == mean || if above { v > mean } else { v < mean }),
                }
            };
            let hits: HashSet<(usize, usize)> = at.iter().filter(|p| holds(p)).copied().collect();
            let change = r
                .whole("dxfId")
                .and_then(|i| self.styles.changes.get(usize::try_from(i).ok()?))
                .cloned();
            let change = change.unwrap_or_default();
            let stop = r.at("stopIfTrue").is_some_and(on);
            for p in hits {
                let d = done.entry(p).or_default();
                if d.1 {
                    continue;
                }
                d.1 = stop;
                let Some(x) = s.cells.get_mut(&p) else { continue };
                let f = Rc::make_mut(&mut x.format);
                if let Some(c) = change.fill.as_ref().filter(|_| !d.0[1]) {
                    f.fill = Some(c.clone());
                    d.0[1] = true;
                }
                if let Some(n) = change.font.as_ref().filter(|_| !d.0[0]) {
                    d.0[0] = true;
                    let dress = |l: &Rc<Look>| {
                        let mut l = (**l).clone();
                        let o = &n.look;
                        if n.set[0] {
                            l.bold = o.bold;
                        }
                        if n.set[1] {
                            l.italic = o.italic;
                        }
                        if n.set[2] {
                            l.under = o.under;
                        }
                        if n.set[3] {
                            l.strike = o.strike;
                        }
                        if n.set[4] {
                            l.colour = o.colour;
                        }
                        Rc::new(l)
                    };
                    for t in &mut x.text {
                        t.1 = dress(&t.1);
                    }
                }
                if !d.0[2] && change.edges.iter().any(Option::is_some) {
                    d.0[2] = true;
                    for (a, b) in f.edges.iter_mut().zip(change.edges) {
                        *a = b.or(*a);
                    }
                }
            }
        }
    }
    fn drawings(&mut self, part: &str, s: &mut Sheet) -> Result<()> {
        let Some(t) = self.pack.text(part) else { return Ok(()) };
        let d = tree(&t)?;
        let rels = Rc::new(self.pack.rels(part));
        let far = |v: Option<f64>| v.unwrap_or(0.0).clamp(-1e9, 1e9) / EMU;
        for a in d.root_element().children().filter(|a| a.is_element()).take(20_000) {
            let spot = |k: &str| {
                let p = a.kid(k)?;
                let n = |k: &str| p.kid(k).and_then(|n| n.words().trim().parse::<f64>().ok());
                let (c, r) = (
                    n("col")?.clamp(0.0, 16_383.0) as usize,
                    n("row")?.clamp(0.0, 1_048_575.0) as usize,
                );
                let (w, h) = (s.left(c + 1) - s.left(c), s.top(r + 1) - s.top(r));
                Some((
                    s.left(c) + far(n("colOff")).clamp(0.0, w),
                    s.top(r) + far(n("rowOff")).clamp(0.0, h),
                ))
            };
            let ext = a.kid("ext").map(|e| (far(e.number("cx")), far(e.number("cy"))));
            let (x, y, w, h) = match (a.tag_name().name(), spot("from"), spot("to"), ext) {
                (_, Some(f), Some(t), _) => (f.0, f.1, t.0 - f.0, t.1 - f.1),
                (_, Some(f), None, Some(e)) => (f.0, f.1, e.0, e.1),
                ("absoluteAnchor", _, _, Some(e)) => {
                    let p = a.kid("pos");
                    (
                        far(p.and_then(|p| p.number("x"))),
                        far(p.and_then(|p| p.number("y"))),
                        e.0,
                        e.1,
                    )
                }
                _ => continue,
            };
            // On a sheet of its own a chart is as large as the page.
            let whole = s.cells.is_empty() && a.is("absoluteAnchor") && w == 0.0 && h == 0.0;
            let (w, h) = if whole {
                let m = s.margin;
                ((s.paper.0 - m[1] - m[3]).max(1.0), (s.paper.1 - m[0] - m[2]).max(1.0))
            } else {
                (w, h)
            };
            if w < 0.0 || h < 0.0 || w == 0.0 && h == 0.0 {
                continue;
            }
            let mut scene = Scene {
                pack: self.pack,
                ink: self.ink,
                rels: rels.clone(),
                palette: self.styles.palette.clone(),
                other: Default::default(),
                number: String::new(),
                tables: Default::default(),
                placed: Some(Frame {
                    w,
                    h,
                    ..Default::default()
                }),
            };
            for l in &mut scene.other {
                l.letters.size = Some(11.0);
            }
            let ops = scene.tree(a, &|_| None, 0)?;
            if !ops.is_empty() {
                s.drawings.push(([x, y, x + w, y + h], ops));
            }
        }
        Ok(())
    }
}

/// Lays out text separated by commas, semicolons or tabs.
pub fn csv(b: &[u8], ink: &mut Ink) -> Result<Vec<Sheet>> {
    let t = super::pack::decoded(b);
    let rows = fields(&t);
    let look = Rc::new(Look {
        family: "Arial".into(),
        size: 10.0,
        ..Default::default()
    });
    let mut s = Sheet {
        look: look.clone(),
        height: 13.0,
        ..Default::default()
    };
    let mut widths: BTreeMap<usize, f64> = BTreeMap::new();
    let format = |wrap| {
        Rc::new(Format {
            look: look.clone(),
            wrap,
            valign: 0.0,
            ..Default::default()
        })
    };
    let (flat, wrapped) = (format(false), format(true));
    let mut n = 0;
    for (r, row) in rows.into_iter().enumerate() {
        for (c, t) in row.into_iter().enumerate().take(16_384) {
            if t.trim().is_empty() {
                continue;
            }
            n += 1;
            if n > MOST_CELLS || r >= 1_048_576 {
                return Err(FfError::invalid("the table has more cells than fit in one document"));
            }
            let mut wide = 0.0f64;
            for l in t.lines().take(50) {
                let l: String = l.chars().take(200).collect();
                wide = wide.max(ink.width(&l, &look)? + 8.0);
            }
            let w = widths.entry(c).or_insert(24.0);
            *w = w.max(wide.min(260.0));
            let wrap = wide > 260.0 || t.contains('\n');
            let number = figure(&t);
            s.cells.insert(
                (r, c),
                Cell {
                    format: if wrap { wrapped.clone() } else { flat.clone() },
                    value: number.map_or(Value::Text, |v| Value::Number(v, false)),
                    text: vec![(t, look.clone())],
                    ..Default::default()
                },
            );
        }
    }
    let wide: f64 = widths.values().sum();
    s.cols = widths;
    let room = |s: &Sheet| s.paper.0 - s.margin[1] - s.margin[3];
    if wide > room(&s) {
        s.paper = (s.paper.1, s.paper.0);
        // Small letters are still easier to read than a row on two pages.
        if wide * 0.6 <= room(&s) {
            s.fit = Some((1, 0));
        }
    }
    s.measure(ink)?;
    Ok(vec![s])
}
/// The value of text that is a number, whatever marks its thousands and decimals.
fn figure(t: &str) -> Option<f64> {
    let t = t
        .trim()
        .trim_end_matches('%')
        .trim_start_matches(['$', '€', '£', '¥', '₹'])
        .trim();
    let ok = t.bytes().any(|b| b.is_ascii_digit())
        && t.chars()
            .enumerate()
            .all(|(i, c)| c.is_ascii_digit() || matches!(c, '.' | ',') || i == 0 && matches!(c, '-' | '+' | '−'));
    // A long run of digits or a leading zero is a name for something, not an amount.
    ok.then(|| {
        t.replace([',', '.'], "")
            .trim_start_matches(['+', '−'])
            .parse()
            .unwrap_or(0.0)
    })
}
pub(crate) fn fields(t: &str) -> Vec<Vec<String>> {
    let t = t.trim_start_matches('\u{FEFF}');
    let (mut sep, mut t) = (None, t);
    if let Some(r) = t.strip_prefix("sep=") {
        sep = r.chars().next();
        t = r.split_once('\n').map_or("", |r| r.1);
    }
    let sep = sep.unwrap_or_else(|| {
        // The mark that stands equally often in the first lines.
        let count = |s: char| {
            let mut quoted = false;
            let mut v = vec![0usize];
            for c in t.chars().take(20_000) {
                match c {
                    '"' => quoted = !quoted,
                    '\n' if !quoted => v.push(0),
                    c if c == s && !quoted => *v.last_mut().unwrap_or(&mut 0) += 1,
                    _ => {}
                }
            }
            v.truncate(20);
            let some = v.iter().filter(|n| **n > 0).count();
            let same = v.iter().filter(|n| **n == v[0] && v[0] > 0).count();
            (same, some, v[0])
        };
        // On a tie the first one wins.
        [',', ';', '\t', '|']
            .into_iter()
            .rev()
            .max_by_key(|s| count(*s))
            .unwrap_or(',')
    });
    let (mut out, mut row, mut field) = (vec![], vec![], String::new());
    let mut quoted = false;
    let mut c = t.chars().peekable();
    while let Some(ch) = c.next() {
        match ch {
            '"' if quoted && c.peek() == Some(&'"') => {
                field.push('"');
                c.next();
            }
            '"' if quoted || field.is_empty() => quoted = !quoted,
            c if c == sep && !quoted => row.push(std::mem::take(&mut field)),
            '\r' => {}
            '\n' if !quoted => {
                row.push(std::mem::take(&mut field));
                out.push(std::mem::take(&mut row));
            }
            c => field.push(c),
        }
    }
    if !field.is_empty() || !row.is_empty() {
        row.push(field);
        out.push(row);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn places_in_a_sheet_are_read() {
        assert_eq!(cell_at("$B$7"), Some((6, 1)));
        assert_eq!(cell_at("XFD1048576"), Some((1_048_575, 16_383)));
        assert!(cell_at("XFE1").is_none() && cell_at("7B").is_none() && cell_at("").is_none());
        assert_eq!(area("C3:A1"), Some([0, 0, 2, 2]));
        assert_eq!(references("'a,b'!$A$1:$B$2,Two!$C$3"), ["$A$1:$B$2", "$C$3"]);
    }
    #[test]
    fn separated_text_is_divided_whatever_its_mark() {
        assert_eq!(
            fields("a;b,c\n1;\"2;\n\"\"3\"\n"),
            [vec!["a", "b,c"], vec!["1", "2;\n\"3"]]
        );
        assert_eq!(fields("a\tb\nc\td"), [["a", "b"], ["c", "d"]]);
        assert_eq!(fields("sep=|\na|b"), [["a", "b"]]);
        assert!(
            figure("1.234,50").is_some()
                && figure("-3").is_some()
                && figure("12-3").is_none()
                && figure("abc").is_none()
        );
    }
    #[test]
    fn dates_in_words_become_days() {
        assert_eq!(iso("2024-03-15T12:00:00", false), Some(45366.5));
        assert_eq!(iso("2024-03-15T12:00:00", true), Some(43904.5));
        assert_eq!(iso("1900-01-01", false), Some(1.0));
        assert_eq!(iso("1900-02-28", false), Some(59.0));
        assert_eq!(iso("1900-03-01", false), Some(61.0));
        assert_eq!(iso("1904-01-01", true), Some(0.0));
        assert_eq!(iso("1904-01-02", true), Some(1.0));
        assert_eq!(iso("nonsense", false), None);

        for (date, late) in [
            ("1900-01-01", false),
            ("1900-02-28", false),
            ("1900-03-01", false),
            ("2024-03-15", false),
            ("1904-01-01", true),
            ("1904-01-02", true),
            ("2024-03-15", true),
        ] {
            let serial = iso(date, late).unwrap();
            assert_eq!(numbers::show(serial, "yyyy-mm-dd", late).text, date);
        }
    }
}
