//! Word documents.
use super::{
    drawing::{ellipse, Frame, Paint, Palette, Shape, Theme, Tint, EMU},
    flow::{At, Block, Cell, Float, From, Press, Row, Section, Start, Story, Table, Wrap},
    ink::{dark, hex, Caps, Fill, Ink, Look, Op, Rgb, Rule, Stroke, Target},
    lines::{Align, Edge, Inline, Number, Para, Piece, Spacing, Stop, Tab},
    pack::{on, tree, El, Pack, Rels, Step},
    shapes::Scene,
    symbols,
};
use ff_core::{FfError, Result};
use ff_pdf::geom::Matrix;
use std::{collections::HashMap, rc::Rc};

/// A length in twentieths of a point, or with its unit in the strict form of the format.
fn length(v: &str) -> Option<f64> {
    let v = v.trim();
    let n = v.find(|c: char| c.is_ascii_alphabetic() || c == '%').unwrap_or(v.len());
    let k = match &v[n..] {
        "" => 0.05,
        "pt" => 1.0,
        "in" => 72.0,
        "cm" => 72.0 / 2.54,
        "mm" => 7.2 / 2.54,
        "pc" | "pi" => 12.0,
        _ => return None,
    };
    v[..n].parse::<f64>().ok().filter(|v| v.abs() < 1e7).map(|v| v * k)
}
fn size(e: El, name: &str) -> Option<f64> {
    length(e.at(name)?)
}

#[derive(Debug, Clone, Default)]
struct Letters {
    /// Fonts for Latin, other European, East Asian and right-to-left letters.
    fonts: [Option<String>; 4],
    size: Option<f64>,
    size_cs: Option<f64>,
    bold: Option<bool>,
    italic: Option<bool>,
    bold_cs: Option<bool>,
    italic_cs: Option<bool>,
    caps: Option<bool>,
    small: Option<bool>,
    strike: Option<bool>,
    double: Option<bool>,
    hidden: Option<bool>,
    under: Option<Rule>,
    under_colour: Option<Rgb>,
    /// None inside means the colour follows the background.
    colour: Option<Option<Rgb>>,
    highlight: Option<Option<Rgb>>,
    shade: Option<Option<Rgb>>,
    vertical: Option<i32>,
    rise: Option<f64>,
    spacing: Option<f64>,
    stretch: Option<f64>,
    kern: Option<f64>,
    rtl: Option<bool>,
}
macro_rules! over {
    ($a:ident, $b:ident, $($f:ident),*) => { $(if $b.$f.is_some() { $a.$f = $b.$f.clone(); })* };
}
impl Letters {
    fn over(&mut self, o: &Letters) {
        for (a, b) in self.fonts.iter_mut().zip(&o.fonts) {
            if b.is_some() {
                a.clone_from(b);
            }
        }
        over!(
            self,
            o,
            size,
            size_cs,
            bold,
            italic,
            bold_cs,
            italic_cs,
            caps,
            small,
            strike,
            double,
            hidden,
            under,
            under_colour,
            colour,
            highlight,
            shade,
            vertical,
            rise,
            spacing,
            stretch,
            kern,
            rtl
        );
    }
    /// A character style on top of a paragraph style: what both turn on is off.
    fn toggled(&mut self, o: &Letters) {
        let before = [self.bold, self.italic, self.caps, self.small, self.strike];
        self.over(o);
        let now = [
            &mut self.bold,
            &mut self.italic,
            &mut self.caps,
            &mut self.small,
            &mut self.strike,
        ];
        let set = [o.bold, o.italic, o.caps, o.small, o.strike];
        for ((n, b), s) in now.into_iter().zip(before).zip(set) {
            if b == Some(true) && s == Some(true) {
                *n = Some(false);
            }
        }
    }
}
#[derive(Debug, Clone, Default)]
struct Form {
    style: Option<String>,
    align: Option<String>,
    start: Option<f64>,
    end: Option<f64>,
    first: Option<f64>,
    before: Option<f64>,
    after: Option<f64>,
    auto_before: Option<bool>,
    auto_after: Option<bool>,
    line: Option<Spacing>,
    contextual: Option<bool>,
    keep_next: Option<bool>,
    keep_lines: Option<bool>,
    new_page: Option<bool>,
    widow: Option<bool>,
    tabs: Vec<(Tab, bool)>,
    shade: Option<Option<Rgb>>,
    edges: [Option<Option<Edge>>; 5],
    list: Option<i64>,
    list_level: Option<usize>,
    level: Option<usize>,
    rtl: Option<bool>,
}
impl Form {
    fn over(&mut self, o: &Form) {
        over!(
            self,
            o,
            style,
            align,
            start,
            end,
            first,
            before,
            after,
            auto_before,
            auto_after,
            line,
            contextual,
            keep_next,
            keep_lines,
            new_page,
            widow,
            shade,
            list,
            list_level,
            level,
            rtl
        );
        self.tabs.extend(o.tabs.iter().cloned());
        for (a, b) in self.edges.iter_mut().zip(&o.edges) {
            if b.is_some() {
                *a = *b;
            }
        }
    }
}
#[derive(Debug, Clone, Default)]
struct Box4 {
    /// Top, right, bottom, left, inside across, inside down. None inside means no line.
    edges: [Option<Option<Edge>>; 6],
}
impl Box4 {
    fn over(&mut self, o: &Box4) {
        for (a, b) in self.edges.iter_mut().zip(&o.edges) {
            if b.is_some() {
                *a = *b;
            }
        }
    }
}
#[derive(Debug, Clone, Default)]
struct Cells {
    edges: Box4,
    shade: Option<Option<Rgb>>,
    pad: [Option<f64>; 4],
    valign: Option<f64>,
}
impl Cells {
    fn over(&mut self, o: &Cells) {
        self.edges.over(&o.edges);
        over!(self, o, shade, valign);
        for (a, b) in self.pad.iter_mut().zip(&o.pad) {
            if b.is_some() {
                *a = *b;
            }
        }
    }
}
#[derive(Debug, Clone, Default)]
struct Style {
    base: Option<String>,
    form: Form,
    letters: Letters,
    /// For tables: lines, colours and margins of all cells, and of special ones by name.
    table: Box4,
    cells: Cells,
    parts: Vec<(String, Form, Letters, Cells)>,
    bands: [Option<usize>; 2],
    align: Option<Align>,
    indent: Option<f64>,
}
#[derive(Debug, Clone, Default)]
struct Level {
    start: i64,
    format: String,
    text: String,
    align: Align,
    follow: String,
    form: Form,
    letters: Letters,
    decimal: bool,
    restart: Option<i64>,
}
#[derive(Debug, Clone, Default)]
struct List {
    base: i64,
    levels: HashMap<usize, Level>,
    starts: HashMap<usize, i64>,
}

#[derive(Debug, Clone, Default)]
struct Field {
    code: String,
    result: bool,
    /// Its result is worked out here, so the stored one is not shown.
    own: bool,
    link: Option<Rc<Target>>,
    page_of: Option<(String, String, Option<Rc<Look>>)>,
}
/// Where text stands, for what it inherits.
#[derive(Clone, Default)]
struct Place {
    form: Form,
    letters: Letters,
    ground: Option<Rgb>,
    width: f64,
    depth: usize,
    in_note: Option<Rc<str>>,
}

struct Reader<'a, 'b> {
    pack: &'a mut Pack<'b>,
    ink: &'a mut Ink,
    rels: Rc<Rels>,
    palette: Palette,
    styles: HashMap<String, Style>,
    /// Styles used where none is named: paragraphs, tables.
    usual: [Option<String>; 2],
    form: Form,
    letters: Letters,
    bases: HashMap<i64, HashMap<usize, Level>>,
    lists: HashMap<i64, List>,
    counts: HashMap<i64, [Option<i64>; 9]>,
    begun: Vec<i64>,
    tab: f64,
    compat: i64,
    mirrored: bool,
    /// Only the larger of two spaces between paragraphs counts.
    larger: bool,
    ground: bool,
    fields: Vec<Field>,
    look: Option<Rc<Look>>,
    notes: Vec<Vec<Block>>,
    ends: Vec<Vec<Block>>,
    foot: HashMap<String, usize>,
    /// Source of each note by its number, and what notes refer to.
    stored: [Rc<HashMap<String, String>>; 2],
    beside: [Rc<Rels>; 2],
    formats: [String; 2],
    places: usize,
}

pub fn read(b: &[u8], ink: &mut Ink) -> Result<Story> {
    let mut pack = Pack::open(b)?;
    let main = pack
        .rels("")
        .into_values()
        .find(|r| r.kind == "officeDocument" && !r.outside)
        .map_or("word/document.xml".to_owned(), |r| r.target);
    let text = pack
        .text(&main)
        .ok_or_else(|| FfError::damaged("the document has no text part"))?;
    let doc = tree(&text)?;
    let rels = pack.rels(&main);
    let part = |k: &str| {
        rels.values()
            .find(|r| r.kind == k && !r.outside)
            .map(|r| r.target.clone())
    };
    let mut texts = HashMap::new();
    for k in ["styles", "numbering", "settings", "theme", "footnotes", "endnotes"] {
        if let Some(t) = part(k).and_then(|p| pack.text(&p)) {
            texts.insert(k, t);
        }
    }
    let mut r = Reader {
        pack: &mut pack,
        ink,
        rels: Rc::new(rels.clone()),
        palette: Palette::default(),
        styles: HashMap::new(),
        usual: [None, None],
        form: Form::default(),
        letters: Letters::default(),
        bases: HashMap::new(),
        lists: HashMap::new(),
        counts: HashMap::new(),
        begun: vec![],
        tab: 36.0,
        compat: 12,
        mirrored: false,
        larger: true,
        ground: false,
        fields: vec![],
        look: None,
        notes: vec![],
        ends: vec![],
        foot: HashMap::new(),
        stored: Default::default(),
        beside: Default::default(),
        formats: ["decimal".into(), "lowerRoman".into()],
        places: 0,
    };
    // A supporting part that is damaged costs its formatting, not the text.
    if let Some(t) = texts.get("theme").and_then(|t| tree(t).ok()) {
        r.palette.theme = Rc::new(Theme::read(t.root_element()));
    }
    if let Some(t) = texts.get("settings").and_then(|t| tree(t).ok()) {
        r.settings(t.root_element());
    }
    if let Some(t) = texts.get("styles").and_then(|t| tree(t).ok()) {
        r.read_styles(t.root_element());
    }
    if let Some(t) = texts.get("numbering").and_then(|t| tree(t).ok()) {
        r.numbering(t.root_element());
    }
    for (i, k) in ["footnotes", "endnotes"].into_iter().enumerate() {
        if let Some(t) = texts.get(k) {
            // Notes are read when the text refers to them.
            let d = tree(t)?;
            let root = d.root_element();
            let m = root.children().filter(|n| n.is_element()).filter_map(|n| {
                let range = n.range();
                Some((n.at("id")?.to_owned(), t[range].to_owned()))
            });
            let mut m: HashMap<String, String> = m.collect();
            if let (Some(a), Some(z)) = (root.first_child(), root.last_child()) {
                m.insert("<".into(), t[root.range().start..a.range().start].to_owned());
                m.insert(">".into(), t[z.range().end..root.range().end].to_owned());
            }
            r.stored[i] = Rc::new(m);
            r.beside[i] = Rc::new(part(k).map(|p| r.pack.rels(&p)).unwrap_or_default());
        }
    }
    let root = doc.root_element();
    let body = root
        .kid("body")
        .ok_or_else(|| FfError::damaged("the document has no text"))?;
    let back = root
        .kid("background")
        .and_then(|b| b.at("color"))
        .and_then(hex)
        .filter(|_| r.ground);
    // Sections are described at their end.
    let mut ends: Vec<El> = body
        .descendants()
        .filter(|n| n.is("sectPr") && n.parent().is_some_and(|p| p.is("pPr") || p == body))
        .collect();
    ends.retain(|n| !n.ancestors().any(|a| a.is("txbxContent") || a.is("sectPrChange")));
    let mut sections: Vec<Section> = vec![];
    for e in &ends {
        let s = r.section(*e, sections.last())?;
        sections.push(s);
    }
    if sections.is_empty() || !ends.last().is_some_and(|e| e.parent() == Some(body)) {
        sections.push(Section {
            start: Start::Page,
            ..Default::default()
        });
    }
    sections.truncate(5000);
    let mut at = 0;
    let mut blocks: Vec<Block> = vec![];
    let mut place = Place {
        width: text_width(&sections[0]),
        ..Default::default()
    };
    let mut items = vec![];
    contents(body, &mut items, 0);
    let mut i = 0;
    while i < items.len() {
        let n = r.item(&items, i, &place, &mut blocks)?;
        let broke = items[i..i + n].iter().any(|p| p.path("pPr/sectPr").is_some());
        i += n;
        if broke && at + 1 < sections.len() {
            sections[at].blocks = std::mem::take(&mut blocks);
            at += 1;
            place.width = text_width(&sections[at]);
        }
    }
    if !r.ends.is_empty() {
        r.end_notes(&mut blocks);
    }
    sections[at].blocks = blocks;
    sections.truncate(at + 1);
    for s in &mut sections {
        s.back = back;
    }
    Ok(Story {
        notes: std::mem::take(&mut r.notes),
        mirrored: r.mirrored,
        sections,
        collapse: r.larger,
    })
}
fn text_width(s: &Section) -> f64 {
    let all = s.w - s.margin[1] - s.margin[3];
    s.columns
        .first()
        .filter(|_| s.columns.len() > 1)
        .map_or(all, |c| c.0)
        .max(20.0)
}
/// Paragraphs and tables, also those inside controls and accepted changes.
fn contents<'a, 'i>(e: El<'a, 'i>, out: &mut Vec<El<'a, 'i>>, depth: usize) {
    for c in e.children().filter(|c| c.is_element()) {
        match c.tag_name().name() {
            "p" | "tbl" | "oMathPara" | "bookmarkStart" => out.push(c),
            "sdt" | "sdtContent" | "customXml" | "ins" | "moveTo" | "AlternateContent" if depth < 60 => {
                contents(if c.is("AlternateContent") { choice(c) } else { c }, out, depth + 1)
            }
            _ => {}
        }
    }
}
/// The variant of an element this reader understands.
fn choice<'a, 'i>(e: El<'a, 'i>) -> El<'a, 'i> {
    let known = |c: &El| {
        let need = c.at("Requires").unwrap_or("");
        need.split_whitespace().all(|n| {
            matches!(
                n,
                "wps" | "wpg" | "wpc" | "a14" | "w14" | "w15" | "wp14" | "p14" | "am3d" | "x14"
            )
        }) && !c.descendants().any(|d| d.is("model3d"))
    };
    let c = e.children().filter(|c| c.is("Choice")).find(known);
    c.or_else(|| e.kid("Fallback")).unwrap_or(e)
}

fn edge(e: El) -> Option<Edge> {
    let v = e.at("val").unwrap_or("none");
    if matches!(v, "nil" | "none") {
        return None;
    }
    let width = (e.number("sz").unwrap_or(4.0) / 8.0).clamp(0.25, 12.0);
    let rule = match v {
        "double" | "triple" | "thinThickSmallGap" | "thickThinSmallGap" | "thinThickMediumGap"
        | "thickThinMediumGap" => Rule::Double,
        "dotted" => Rule::Dotted,
        "dashed" | "dashSmallGap" | "dotDash" | "dotDotDash" => Rule::Dashed,
        _ => Rule::Single,
    };
    Some(Edge {
        width: if rule == Rule::Double { width * 3.0 } else { width },
        colour: e.at("color").and_then(hex).unwrap_or([0; 3]),
        rule,
        gap: e.number("space").unwrap_or(0.0).clamp(0.0, 31.0),
    })
}
fn highlight(n: &str) -> Option<Rgb> {
    Some(match n {
        "yellow" => [255, 255, 0],
        "green" => [0, 255, 0],
        "cyan" => [0, 255, 255],
        "magenta" => [255, 0, 255],
        "blue" => [0, 0, 255],
        "red" => [255, 0, 0],
        "darkBlue" => [0, 0, 128],
        "darkCyan" => [0, 128, 128],
        "darkGreen" => [0, 128, 0],
        "darkMagenta" => [128, 0, 128],
        "darkRed" => [128, 0, 0],
        "darkYellow" => [128, 128, 0],
        "darkGray" => [128, 128, 128],
        "lightGray" => [192, 192, 192],
        "black" => [0, 0, 0],
        "white" => [255, 255, 255],
        _ => return None,
    })
}

impl<'b> Reader<'_, 'b> {
    fn settings(&mut self, e: El) {
        if let Some(t) = e.kid("defaultTabStop").and_then(|t| size(t, "val")) {
            self.tab = t.max(1.0);
        }
        self.mirrored = e.flag("evenAndOddHeaders").unwrap_or(false);
        self.ground = e.flag("displayBackgroundShape").unwrap_or(false);
        if let Some(c) = e.kid("compat") {
            let m = c
                .kids("compatSetting")
                .find(|s| s.at("name") == Some("compatibilityMode"));
            self.larger = !c.flag("doNotUseHTMLParagraphAutoSpacing").unwrap_or(false);
            self.compat = m.and_then(|m| m.whole("val")).unwrap_or(12);
        }
        for (i, k) in ["footnotePr", "endnotePr"].into_iter().enumerate() {
            if let Some(f) = e.kid(k).and_then(|p| p.kid("numFmt")).and_then(|f| f.at("val")) {
                self.formats[i] = f.to_owned();
            }
        }
        if let Some(m) = e.kid("clrSchemeMapping") {
            for a in m.attributes() {
                self.palette.map.insert(a.name().to_owned(), a.value().to_owned());
            }
        }
    }
    fn tint(&self, e: El, name: &str, theme: &str) -> Option<Rgb> {
        let t = e.at(theme).and_then(|n| self.palette.named(n));
        // The plain value next to it already has the changes to the theme colour applied.
        e.at(name).and_then(hex).or(t)
    }
    fn shade(&self, e: El) -> Option<Rgb> {
        let fill = self.tint(e, "fill", "themeFill");
        let share = match e.at("val").unwrap_or("clear") {
            "solid" => 1.0,
            v => v
                .strip_prefix("pct")
                .and_then(|p| p.parse::<f64>().ok())
                .map_or(0.0, |p| p / 100.0),
        };
        if share <= 0.0 {
            return fill;
        }
        let (a, b) = (
            self.tint(e, "color", "themeColor").unwrap_or([0; 3]),
            fill.unwrap_or([255; 3]),
        );
        Some([0, 1, 2].map(|i| (a[i] as f64 * share + b[i] as f64 * (1.0 - share)).round() as u8))
    }
    fn letters(&self, e: Option<El>) -> Letters {
        let mut l = Letters::default();
        let Some(e) = e else { return l };
        for c in e.children().filter(|c| c.is_element()) {
            let val = c.at("val");
            let yes = Some(val.is_none_or(on));
            let half = || c.number("val").map(|v| v / 2.0).filter(|v| (0.5..=1638.0).contains(v));
            match c.tag_name().name() {
                "rFonts" => {
                    let theme = |k: &str| {
                        let n = c.at(k)?;
                        let set = if n.starts_with("major") {
                            &self.palette.theme.major
                        } else {
                            &self.palette.theme.minor
                        };
                        let script = if n.ends_with("EastAsia") {
                            "ea"
                        } else if n.ends_with("Bidi") {
                            "cs"
                        } else {
                            "latin"
                        };
                        set.get(script).cloned()
                    };
                    for (i, (k, t)) in [
                        ("ascii", "asciiTheme"),
                        ("hAnsi", "hAnsiTheme"),
                        ("eastAsia", "eastAsiaTheme"),
                        ("cs", "cstheme"),
                    ]
                    .into_iter()
                    .enumerate()
                    {
                        l.fonts[i] = theme(t).or_else(|| c.at(k).map(str::to_owned));
                    }
                }
                "sz" => l.size = half(),
                "szCs" => l.size_cs = half(),
                "b" => l.bold = yes,
                "i" => l.italic = yes,
                "bCs" => l.bold_cs = yes,
                "iCs" => l.italic_cs = yes,
                "caps" => l.caps = yes,
                "smallCaps" => l.small = yes,
                "strike" => l.strike = yes,
                "dstrike" => l.double = yes,
                "vanish" => l.hidden = yes,
                "rtl" => l.rtl = yes,
                "u" => {
                    l.under = Some(match val.unwrap_or("single") {
                        "none" => Rule::None,
                        "double" | "wavyDouble" => Rule::Double,
                        "thick" => Rule::Thick,
                        "dotted" | "dottedHeavy" => Rule::Dotted,
                        "dash" | "dashedHeavy" | "dashLong" | "dotDash" | "dotDotDash" => Rule::Dashed,
                        "wave" | "wavyHeavy" => Rule::Wavy,
                        _ => Rule::Single,
                    });
                    l.under_colour = self.tint(c, "color", "themeColor");
                }
                "color" => l.colour = Some(self.tint(c, "val", "themeColor")),
                "highlight" => l.highlight = Some(val.and_then(highlight)),
                "shd" => l.shade = Some(self.shade(c)),
                "vertAlign" => {
                    l.vertical = Some(match val {
                        Some("superscript") => 1,
                        Some("subscript") => -1,
                        _ => 0,
                    })
                }
                "position" => l.rise = c.number("val").map(|v| (v / 2.0).clamp(-500.0, 500.0)),
                "spacing" => l.spacing = size(c, "val").map(|v| v.clamp(-50.0, 200.0)),
                "w" => l.stretch = c.number("val").map(|v| (v / 100.0).clamp(0.01, 6.0)),
                "kern" => l.kern = half().or(Some(0.0)),
                _ => {}
            }
        }
        l
    }
    fn form(&self, e: Option<El>) -> Form {
        let mut f = Form::default();
        let Some(e) = e else { return f };
        for c in e.children().filter(|c| c.is_element()) {
            let val = c.at("val");
            let yes = Some(val.is_none_or(on));
            match c.tag_name().name() {
                "pStyle" => f.style = val.map(str::to_owned),
                "jc" => f.align = val.map(str::to_owned),
                "ind" => {
                    f.start = size(c, "start").or(size(c, "left"));
                    f.end = size(c, "end").or(size(c, "right"));
                    f.first = size(c, "hanging").map(|v| -v).or(size(c, "firstLine"));
                }
                "spacing" => {
                    let lines = |k: &str| c.number(k).filter(|v| *v > 0.0).map(|v| v * 0.12);
                    f.before = lines("beforeLines").or(size(c, "before"));
                    f.after = lines("afterLines").or(size(c, "after"));
                    f.auto_before = c.at("beforeAutospacing").map(on);
                    f.auto_after = c.at("afterAutospacing").map(on);
                    f.line = size(c, "line").filter(|v| *v > 0.0).map(|v| match c.at("lineRule") {
                        Some("exact") => Spacing::Exactly(v),
                        Some("atLeast") => Spacing::AtLeast(v),
                        _ => Spacing::Times((v / 12.0).clamp(0.05, 50.0)),
                    });
                }
                "contextualSpacing" => f.contextual = yes,
                "keepNext" => f.keep_next = yes,
                "keepLines" => f.keep_lines = yes,
                "pageBreakBefore" => f.new_page = yes,
                "widowControl" => f.widow = yes,
                "bidi" => f.rtl = yes,
                "outlineLvl" => f.level = c.whole("val").map(|v| v.clamp(0, 9) as usize),
                "tabs" => {
                    f.tabs = c
                        .kids("tab")
                        .take(100)
                        .filter_map(|t| {
                            let stop = match t.at("val")? {
                                "right" | "end" => Stop::Right,
                                "center" => Stop::Centre,
                                "decimal" => Stop::Decimal,
                                _ => Stop::Left,
                            };
                            let leader = match t.at("leader") {
                                Some("dot" | "middleDot") => Some('.'),
                                Some("hyphen") => Some('-'),
                                Some("underscore" | "heavy") => Some('_'),
                                _ => None,
                            };
                            let at = size(t, "pos")?;
                            (t.at("val") != Some("bar"))
                                .then_some((Tab { at, stop, leader }, t.at("val") == Some("clear")))
                        })
                        .collect();
                }
                "shd" => f.shade = Some(self.shade(c)),
                "pBdr" => {
                    for (i, k) in ["top", "right", "bottom", "left", "between"].into_iter().enumerate() {
                        f.edges[i] = c.kid(k).map(edge);
                    }
                }
                "numPr" => {
                    f.list = c.kid("numId").and_then(|n| n.whole("val"));
                    f.list_level = c
                        .kid("ilvl")
                        .and_then(|n| n.whole("val"))
                        .map(|v| v.clamp(0, 8) as usize);
                }
                _ => {}
            }
        }
        f
    }
    fn box4(&self, e: Option<El>) -> Box4 {
        let mut b = Box4::default();
        let Some(e) = e else { return b };
        for (i, k) in [
            ["top", "top"],
            ["right", "end"],
            ["bottom", "bottom"],
            ["left", "start"],
            ["insideH", "insideH"],
            ["insideV", "insideV"],
        ]
        .into_iter()
        .enumerate()
        {
            b.edges[i] = k.into_iter().find_map(|k| e.kid(k)).map(edge);
        }
        b
    }
    fn margins(&self, e: Option<El>) -> [Option<f64>; 4] {
        let Some(e) = e else { return [None; 4] };
        [
            ["top", "top"],
            ["right", "end"],
            ["bottom", "bottom"],
            ["left", "start"],
        ]
        .map(|k| {
            let m = k.into_iter().find_map(|k| e.kid(k))?;
            size(m, "w")
                .filter(|_| m.at("type") != Some("pct"))
                .map(|v| v.clamp(0.0, 500.0))
        })
    }
    fn cell_form(&self, e: Option<El>) -> Cells {
        let Some(e) = e else { return Cells::default() };
        Cells {
            edges: self.box4(e.kid("tcBorders")),
            shade: e.kid("shd").map(|s| self.shade(s)),
            pad: self.margins(e.kid("tcMar")),
            valign: e.kid("vAlign").and_then(|v| v.at("val")).map(|v| match v {
                "center" => 0.5,
                "bottom" => 1.0,
                _ => 0.0,
            }),
        }
    }
    fn read_styles(&mut self, e: El) {
        if let Some(d) = e.kid("docDefaults") {
            self.letters = self.letters(d.path("rPrDefault/rPr"));
            self.form = self.form(d.path("pPrDefault/pPr"));
        }
        for s in e.kids("style").take(20_000) {
            let Some(id) = s.at("styleId") else { continue };
            let t = s.kid("tblPr");
            let mut cells = self.cell_form(s.kid("tcPr"));
            for (a, b) in cells
                .pad
                .iter_mut()
                .zip(self.margins(t.and_then(|t| t.kid("tblCellMar"))))
            {
                *a = a.or(b);
            }
            let style = Style {
                base: s.kid("basedOn").and_then(|b| b.at("val")).map(str::to_owned),
                form: self.form(s.kid("pPr")),
                letters: self.letters(s.kid("rPr")),
                table: self.box4(t.and_then(|t| t.kid("tblBorders"))),
                cells,
                parts: s
                    .kids("tblStylePr")
                    .take(20)
                    .filter_map(|p| {
                        Some((
                            p.at("type")?.to_owned(),
                            self.form(p.kid("pPr")),
                            self.letters(p.kid("rPr")),
                            self.cell_form(p.kid("tcPr")),
                        ))
                    })
                    .collect(),
                bands: ["tblStyleRowBandSize", "tblStyleColBandSize"].map(|k| {
                    let b = t.and_then(|t| t.kid(k))?.whole("val")?;
                    Some(b.clamp(1, 1000) as usize)
                }),
                align: t.and_then(|t| t.kid("jc")).and_then(|j| j.at("val")).map(table_align),
                indent: t.and_then(|t| t.kid("tblInd")).and_then(|i| size(i, "w")),
            };
            if s.at("default").is_some_and(on) {
                match s.at("type") {
                    Some("paragraph") => self.usual[0] = Some(id.to_owned()),
                    Some("table") => self.usual[1] = Some(id.to_owned()),
                    _ => {}
                }
            }
            self.styles.insert(id.to_owned(), style);
        }
    }
    /// A style after those it is based on, the most general first.
    fn chain(&self, id: Option<&str>) -> Vec<&Style> {
        let mut v = vec![];
        let mut at = id;
        while let Some(s) = at.and_then(|i| self.styles.get(i)) {
            v.push(s);
            if v.len() > 30 {
                break;
            }
            at = s.base.as_deref();
        }
        v.reverse();
        v
    }
    fn level(&self, l: El) -> Level {
        let val = |k: &str| l.kid(k).and_then(|n| n.at("val"));
        Level {
            start: l.kid("start").and_then(|n| n.whole("val")).unwrap_or(0),
            format: val("numFmt").unwrap_or("decimal").to_owned(),
            text: if l.kid("lvlPicBulletId").is_some() {
                "•".into()
            } else {
                val("lvlText").unwrap_or("").to_owned()
            },
            align: match val("lvlJc") {
                Some("right" | "end") => Align::End,
                Some("center") => Align::Centre,
                _ => Align::Start,
            },
            follow: val("suff").unwrap_or("tab").to_owned(),
            form: self.form(l.kid("pPr")),
            letters: self.letters(l.kid("rPr")),
            decimal: l.flag("isLgl").unwrap_or(false),
            restart: l.kid("lvlRestart").and_then(|n| n.whole("val")),
        }
    }
    fn numbering(&mut self, e: El) {
        let index = |l: El| l.whole("ilvl").filter(|i| (0..9).contains(i)).map(|i| i as usize);
        let mut links: HashMap<String, i64> = HashMap::new();
        let mut follow = vec![];
        for a in e.kids("abstractNum").take(20_000) {
            let Some(id) = a.whole("abstractNumId") else { continue };
            if let Some(s) = a.kid("styleLink").and_then(|s| s.at("val")) {
                links.insert(s.to_owned(), id);
            }
            if let Some(s) = a.kid("numStyleLink").and_then(|s| s.at("val")) {
                follow.push((id, s.to_owned()));
            }
            let levels = a.kids("lvl").filter_map(|l| Some((index(l)?, self.level(l)))).collect();
            self.bases.insert(id, levels);
        }
        for (id, s) in follow {
            if let Some(l) = links.get(&s).and_then(|b| self.bases.get(b)).cloned() {
                self.bases.insert(id, l);
            }
        }
        for n in e.kids("num").take(50_000) {
            let (Some(id), Some(base)) = (n.whole("numId"), n.kid("abstractNumId").and_then(|a| a.whole("val"))) else {
                continue;
            };
            let mut list = List {
                base,
                ..Default::default()
            };
            for o in n.kids("lvlOverride") {
                let Some(i) = index(o) else { continue };
                if let Some(l) = o.kid("lvl") {
                    list.levels.insert(i, self.level(l));
                }
                if let Some(s) = o.kid("startOverride").and_then(|s| s.whole("val")) {
                    list.starts.insert(i, s);
                }
            }
            self.lists.insert(id, list);
        }
    }
    fn list_level(&self, list: i64, i: usize) -> Option<&Level> {
        let l = self.lists.get(&list)?;
        l.levels.get(&i).or_else(|| self.bases.get(&l.base)?.get(&i))
    }
    /// Counts one more item and gives its label.
    fn label(&mut self, list: i64, i: usize) -> Option<String> {
        let level = self.list_level(list, i)?.clone();
        let l = self.lists.get(&list)?.clone();
        let mut c = self.counts.get(&l.base).copied().unwrap_or_default();
        if !self.begun.contains(&list) {
            self.begun.push(list);
            for (k, s) in &l.starts {
                c[*k] = Some(s - 1);
            }
        }
        c[i] = Some(c[i].map_or(level.start, |n| n.saturating_add(1)));
        for (k, lower) in c.iter_mut().enumerate().skip(i + 1) {
            // A level starts again after a higher one, unless it says otherwise.
            let again = self.list_level(list, k).and_then(|l| l.restart);
            if again.is_none_or(|r| r > 0 && (i as i64) < r) {
                *lower = l.starts.get(&k).map(|s| s - 1);
            }
        }
        self.counts.insert(l.base, c);
        if level.format == "bullet" {
            return Some(level.text);
        }
        let mut out = String::new();
        let mut t = level.text.chars().peekable();
        while let Some(ch) = t.next() {
            let n = (ch == '%').then(|| t.peek().and_then(|d| d.to_digit(10))).flatten();
            match n.filter(|n| (1..=9).contains(n)) {
                Some(n) => {
                    t.next();
                    let k = n as usize - 1;
                    let other = self.list_level(list, k);
                    let v = c[k].unwrap_or_else(|| other.map_or(1, |o| o.start));
                    let f = other.map_or("decimal", |o| o.format.as_str());
                    let f = if level.decimal && f != "decimalZero" {
                        "decimal"
                    } else {
                        f
                    };
                    out += &super::flow::numbered(v, f);
                }
                None => out.push(ch),
            }
        }
        Some(out)
    }

    // Sections.

    fn section(&mut self, e: El, old: Option<&Section>) -> Result<Section> {
        let mut s = Section {
            columns: vec![],
            ..Default::default()
        };
        if let Some(p) = e.kid("pgSz") {
            s.w = size(p, "w").unwrap_or(612.0).clamp(36.0, 14_400.0);
            s.h = size(p, "h").unwrap_or(792.0).clamp(36.0, 14_400.0);
        }
        if let Some(m) = e.kid("pgMar") {
            let g = |k: &str, d: f64| size(m, k).unwrap_or(d);
            let gutter = g("gutter", 0.0).max(0.0);
            s.margin = [
                g("top", 72.0),
                g("right", 72.0).max(0.0),
                g("bottom", 72.0),
                g("left", 72.0).max(0.0) + gutter,
            ];
            if s.margin[1] + s.margin[3] > s.w - 20.0 {
                (s.margin[1], s.margin[3]) = (s.w * 0.1, s.w * 0.1);
            }
            s.header = g("header", 36.0).clamp(0.0, s.h);
            s.footer = g("footer", 36.0).clamp(0.0, s.h);
        }
        s.start = match e.kid("type").and_then(|t| t.at("val")) {
            Some("continuous") => Start::Same,
            Some("evenPage") => Start::Even,
            Some("oddPage") => Start::Odd,
            Some("nextColumn") => Start::Column,
            _ => Start::Page,
        };
        if let Some(c) = e.kid("cols") {
            let n = c.whole("num").unwrap_or(1).clamp(1, 45) as usize;
            let gap = size(c, "space").unwrap_or(36.0).max(0.0);
            s.divided = c.at("sep").is_some_and(on);
            let own: Vec<(f64, f64)> = c
                .kids("col")
                .take(45)
                .map(|c| (size(c, "w").unwrap_or(72.0), size(c, "space").unwrap_or(0.0)))
                .collect();
            let equal = c.at("equalWidth").is_none_or(on);
            if !equal && own.len() > 1 {
                s.columns = own;
            } else if n > 1 {
                let w = (s.w - s.margin[1] - s.margin[3] - gap * (n - 1) as f64) / n as f64;
                s.columns = vec![(w.max(4.0), gap); n];
            }
        }
        s.first = e.flag("titlePg").unwrap_or(false);
        s.rtl = e.flag("bidi").unwrap_or(false);
        if let Some(n) = e.kid("pgNumType") {
            s.number = n.whole("start");
            s.format = n.at("fmt").unwrap_or("").to_owned();
        }
        s.valign = match e.kid("vAlign").and_then(|v| v.at("val")) {
            Some("center") => 0.5,
            Some("bottom") => 1.0,
            _ => 0.0,
        };
        if let Some(b) = e.kid("pgBorders") {
            for (i, k) in ["top", "right", "bottom", "left"].into_iter().enumerate() {
                s.edges[i] = b.kid(k).and_then(edge);
            }
            s.edges_from_text = b.at("offsetFrom") != Some("page");
        }
        for (k, set) in [("headerReference", 0), ("footerReference", 1)] {
            let mut v = old.map_or([None, None, None], |o| {
                if set == 0 {
                    o.headers.clone()
                } else {
                    o.footers.clone()
                }
            });
            for r in e.kids(k) {
                let which = match r.at("type") {
                    Some("first") => 1,
                    Some("even") => 2,
                    _ => 0,
                };
                let part = r.rel("id").and_then(|id| self.rels.get(id)).filter(|r| !r.outside);
                let Some(part) = part.map(|r| r.target.clone()) else {
                    continue;
                };
                let width = s.w - s.margin[1] - s.margin[3];
                v[which] = Some(Rc::new(self.aside(&part, width)?));
            }
            if set == 0 {
                s.headers = v;
            } else {
                s.footers = v;
            }
        }
        Ok(s)
    }
    /// The blocks of a header or footer, which has relationships of its own.
    fn aside(&mut self, part: &str, width: f64) -> Result<Vec<Block>> {
        let Some(t) = self.pack.text(part) else {
            return Ok(vec![]);
        };
        let d = tree(&t)?;
        let own = Rc::new(self.pack.rels(part));
        let outer = std::mem::replace(&mut self.rels, own);
        let place = Place {
            width,
            ..Default::default()
        };
        let r = self.all(d.root_element(), &place);
        self.rels = outer;
        self.fields.clear();
        r
    }
    fn all(&mut self, e: El, place: &Place) -> Result<Vec<Block>> {
        let (mut items, mut out) = (vec![], vec![]);
        contents(e, &mut items, 0);
        let mut i = 0;
        while i < items.len() {
            i += self.item(&items, i, place, &mut out)?;
        }
        Ok(out)
    }
    /// Reads a block, or several that belong together. Gives how many were used.
    fn item(&mut self, items: &[El], i: usize, place: &Place, out: &mut Vec<Block>) -> Result<usize> {
        let e = items[i];
        if e.is("tbl") {
            if place.depth > 12 {
                self.ink.miss("tables inside too many other tables");
                return Ok(1);
            }
            let (t, spot) = self.table(e, place)?;
            if let Some((x, y, wrap)) = spot {
                let w: f64 = t.grid.iter().sum();
                let block = [Block::Table(Rc::new(Table {
                    indent: 0.0,
                    align: Align::Start,
                    ..t.clone()
                }))];
                let (ops, h) = Press::new(self.ink).boxed(&block, w.max(10.0))?;
                // A long table can only be divided between pages in the running text.
                if h < 350.0 {
                    out.push(floating(Float {
                        w,
                        h,
                        ops,
                        x,
                        y,
                        wrap: Wrap::Around(wrap),
                        behind: false,
                    }));
                    return Ok(1);
                }
            }
            out.push(Block::Table(Rc::new(t)));
            return Ok(1);
        }
        if e.is("bookmarkStart") {
            return Ok(1);
        }
        let frame = |e: El| {
            let f = e.path("pPr/framePr")?;
            Some(
                f.attributes()
                    .map(|a| (a.name().to_owned(), a.value().to_owned()))
                    .collect::<Vec<_>>(),
            )
        };
        let own = frame(e);
        if let Some(f) = own.as_ref().and(e.path("pPr/framePr")) {
            let n = items[i..]
                .iter()
                .take_while(|p| p.is("p") && frame(**p) == own)
                .count()
                .max(1);
            self.frame(f, &items[i..i + n], place, out)?;
            return Ok(n);
        }
        // A block a floating object waits for takes it along.
        let mut held = vec![];
        while let Some(Block::Para(p)) = out.last() {
            if &*p.style != FLOATING {
                break;
            }
            held.splice(0..0, p.pieces.clone());
            out.pop();
        }
        let mut p = self.para(e, place)?;
        held.append(&mut p.pieces);
        p.pieces = held;
        out.push(Block::Para(Rc::new(p)));
        Ok(1)
    }
    fn frame(&mut self, f: El, paras: &[El], place: &Place, out: &mut Vec<Block>) -> Result<()> {
        let mut blocks = vec![];
        let set = size(f, "w").filter(|w| *w > 1.0);
        let inner = Place {
            width: set.unwrap_or(place.width),
            ..place.clone()
        };
        for p in paras {
            let mut q = self.para(*p, &inner)?;
            if f.at("dropCap").is_some() {
                (q.before, q.after) = (0.0, 0.0);
            }
            blocks.push(Block::Para(Rc::new(q)));
        }
        let mut press = Press::new(self.ink);
        let natural = press.extent(&blocks)?.1;
        let w = set.unwrap_or((natural + 0.5).min(place.width));
        let (ops, h) = press.boxed(&blocks, w)?;
        let h = h.max(size(f, "h").unwrap_or(0.0));
        let from = |k: &str, d: From| match f.at(k) {
            Some("page") => From::Page,
            Some("margin") => From::Margin,
            Some("text") => d,
            _ => d,
        };
        let at = |k: &str, a: &str| match f.at(a) {
            Some("center") => At::Centre,
            Some("right" | "outside" | "bottom") => At::End,
            Some("left" | "inside" | "top") => At::Start,
            _ => At::Offset(size(f, k).unwrap_or(0.0)),
        };
        let (hs, vs) = (size(f, "hSpace").unwrap_or(0.0), size(f, "vSpace").unwrap_or(0.0));
        let drop = f.at("dropCap") == Some("drop");
        out.push(floating(Float {
            w,
            h,
            ops,
            x: (from("hAnchor", From::Column), at("x", "xAlign")),
            y: (from("vAnchor", From::Para), at("y", "yAlign")),
            wrap: match f.at("wrap") {
                Some("none") if !drop => Wrap::None,
                Some("notBeside") => Wrap::Below([hs, vs, hs, vs]),
                _ => Wrap::Around([
                    hs,
                    vs,
                    hs.max(if drop { 3.0 } else { 0.0 }),
                    if drop { -3.0 } else { vs },
                ]),
            },
            behind: false,
        }));
        Ok(())
    }

    // Paragraphs.

    fn para(&mut self, e: El, place: &Place) -> Result<Para> {
        let pr = e.kid("pPr");
        let direct = self.form(pr);
        let id = direct.style.clone().or_else(|| self.usual[0].clone());
        let mut form = self.form.clone();
        let mut letters = self.letters.clone();
        form.over(&place.form);
        letters.over(&place.letters);
        let mut own = Form::default();
        let mut own_letters = Letters::default();
        for s in self.chain(id.as_deref()) {
            own.over(&s.form);
            own_letters.over(&s.letters);
        }
        let usual = id == self.usual[0];
        // What a table style sets wins over the document's usual paragraph style, which only repeats defaults.
        if usual && place.depth > 0 {
            let mut f = own.clone();
            f.over(&place.form);
            form.over(&f);
            let mut l = own_letters.clone();
            l.over(&place.letters);
            letters.over(&l);
        } else {
            form.over(&own);
            letters.over(&own_letters);
        }
        let list = direct.list.or(own.list).filter(|n| *n > 0);
        let depth = direct.list_level.or(own.list_level).unwrap_or(0);
        let mut label = None;
        if let Some(n) = list {
            if let Some(l) = self.list_level(n, depth).cloned() {
                let mut f = l.form.clone();
                if direct.list.is_none() {
                    // The style that brings the list may place it differently.
                    f.over(&own);
                }
                form.over(&f);
                label = self.label(n, depth).map(|t| (t, l));
            }
        }
        form.over(&direct);
        let mark = self.letters(pr.and_then(|p| p.kid("rPr")));
        let ground = form.shade.flatten().or(place.ground);
        let rtl = form.rtl.unwrap_or(false);
        let mut p = Para {
            align: match form.align.as_deref() {
                Some("center") => Align::Centre,
                Some("right" | "end") if !rtl || form.align.as_deref() == Some("end") => Align::End,
                Some("left") if rtl => Align::End,
                Some("both" | "lowKashida" | "mediumKashida" | "highKashida") => Align::Justify,
                Some("distribute" | "thaiDistribute") => Align::Spread,
                _ => Align::Start,
            },
            left: form.start.unwrap_or(0.0).clamp(-1000.0, 5000.0),
            right: form.end.unwrap_or(0.0).clamp(-1000.0, 5000.0),
            first: form.first.unwrap_or(0.0).clamp(-3000.0, 3000.0),
            before: form.before.unwrap_or(0.0).clamp(0.0, 2000.0),
            after: form.after.unwrap_or(0.0).clamp(0.0, 2000.0),
            line: form.line.unwrap_or(Spacing::Times(1.0)),
            tab: self.tab,
            rtl,
            keep_next: form.keep_next.unwrap_or(false),
            keep_lines: form.keep_lines.unwrap_or(false),
            new_page: form.new_page.unwrap_or(false),
            widow: form.widow.unwrap_or(true),
            back: form.shade.flatten(),
            edges: form.edges.map(Option::flatten),
            contextual: form.contextual.unwrap_or(false),
            style: id.unwrap_or_default().into(),
            level: form.level.filter(|l| *l < 9).map(|l| l + 1),
            ..Default::default()
        };
        if form.auto_before == Some(true) {
            p.before = if list.is_some() { 0.0 } else { 14.0 };
        }
        if form.auto_after == Some(true) {
            p.after = if list.is_some() { 0.0 } else { 14.0 };
        }
        for (t, clear) in form.tabs {
            p.tabs.retain(|o: &Tab| (o.at - t.at).abs() > 0.5);
            if !clear {
                p.tabs.push(t);
            }
        }
        let mut end = letters.clone();
        end.over(&mark);
        p.end = Rc::new(self.dress(&end, ground, None, 'a'));
        if let Some((t, l)) = label {
            let mut look = end;
            // Lines and shifts of the text do not reach the label.
            (look.under, look.vertical, look.highlight) = (None, None, None);
            look.over(&l.letters);
            let font = look.fonts[0].clone().unwrap_or_default();
            let t = if symbols::is_symbolic(&font) {
                look.fonts = [0; 4].map(|_| Some("Arial".into()));
                symbols::plain(&font, &t)
            } else {
                t
            };
            let look = self.share(self.dress(&look, ground, None, 'a'));
            if !t.is_empty() {
                let w = self.ink.width(&t, &look)?;
                match l.align {
                    // The label ends at, or stands around, the place where it would start.
                    Align::End => p.first -= w,
                    Align::Centre => p.first -= w / 2.0,
                    _ => {}
                }
                p.pieces.push(Piece::Text(t, look.clone()));
                match l.follow.as_str() {
                    "tab" => p.pieces.push(Piece::Tab(look)),
                    "space" => p.pieces.push(Piece::Text(" ".into(), look)),
                    _ => {}
                }
            }
        }
        self.runs(e, &letters, ground, place, &mut p, None, 0)?;
        Ok(p)
    }
    fn share(&mut self, l: Look) -> Rc<Look> {
        if let Some(o) = self.look.as_ref().filter(|o| ***o == l) {
            return o.clone();
        }
        let l = Rc::new(l);
        self.look = Some(l.clone());
        l
    }
    /// The look of letters like the given one.
    fn dress(&self, l: &Letters, ground: Option<Rgb>, link: Option<Rc<Target>>, like: char) -> Look {
        let rtl = ff_pdf::bidi::is_rtl(like) || l.rtl == Some(true);
        let east = matches!(like as u32, 0x2E80..=0x9FFF | 0xAC00..=0xD7AF | 0xF900..=0xFAFF | 0xFF00..=0xFFEF | 0x20000..=0x3FFFF);
        let slot = if rtl {
            3
        } else if east {
            2
        } else if like.is_ascii() {
            0
        } else {
            1
        };
        let named = |i: usize| l.fonts[i].as_deref().filter(|f| !f.is_empty());
        let family = named(slot).or(named(0)).or(named(1)).unwrap_or("Times New Roman");
        let size = if rtl { l.size_cs.or(l.size) } else { l.size }.unwrap_or(10.0);
        let back = l.highlight.flatten().or(l.shade.flatten());
        let vertical = l.vertical.unwrap_or(0);
        Look {
            family: family.into(),
            size: if vertical != 0 { size * 0.62 } else { size },
            bold: if rtl { l.bold_cs.or(l.bold) } else { l.bold }.unwrap_or(false),
            italic: if rtl { l.italic_cs.or(l.italic) } else { l.italic }.unwrap_or(false),
            under: l.under.unwrap_or_default(),
            under_colour: l.under_colour,
            strike: if l.double == Some(true) {
                Rule::Double
            } else if l.strike == Some(true) {
                Rule::Single
            } else {
                Rule::None
            },
            colour: l.colour.flatten().unwrap_or(if back.or(ground).is_some_and(dark) {
                [255; 3]
            } else {
                [0; 3]
            }),
            back,
            rise: l.rise.unwrap_or(0.0)
                + match vertical {
                    1 => size * 0.34,
                    -1 => -size * 0.12,
                    _ => 0.0,
                },
            caps: if l.caps == Some(true) {
                Caps::All
            } else if l.small == Some(true) {
                Caps::Small
            } else {
                Caps::None
            },
            spacing: l.spacing.unwrap_or(0.0),
            stretch: l.stretch.unwrap_or(1.0),
            kern: l.kern.is_some_and(|k| k > 0.0 && size >= k),
            rtl: l.rtl == Some(true),
            link,
            ..Default::default()
        }
    }
    /// Adds text, divided where its script needs another font.
    fn say(&mut self, t: &str, l: &Letters, ground: Option<Rgb>, link: Option<Rc<Target>>, out: &mut Vec<Piece>) {
        let kind = |c: char| -> Option<u8> {
            if ff_pdf::bidi::is_rtl(c) {
                Some(1)
            } else if matches!(c as u32, 0x2E80..=0x9FFF | 0xAC00..=0xD7AF | 0xF900..=0xFAFF | 0xFF00..=0xFFEF | 0x20000..=0x3FFFF)
            {
                Some(2)
            } else if c.is_alphanumeric() {
                Some(0)
            } else {
                None
            }
        };
        let mut parts: Vec<(Option<u8>, String)> = vec![];
        for c in t.chars() {
            let k = kind(c);
            match parts.last_mut() {
                Some(p) if k.is_none() || p.0 == k || p.0.is_none() => {
                    p.0 = p.0.or(k);
                    p.1.push(c);
                }
                _ => parts.push((k, c.to_string())),
            }
        }
        for (k, t) in parts {
            let like = t.chars().find(|c| kind(*c) == k && k.is_some()).unwrap_or('a');
            // Latin letters beyond ASCII share the font of the others unless it names another one.
            let like = if k == Some(0) || k.is_none() { 'a' } else { like };
            let look = self.share(self.dress(l, ground, link.clone(), like));
            out.push(Piece::Text(t, look));
        }
    }
    #[allow(clippy::too_many_arguments)]
    fn runs(
        &mut self,
        e: El,
        base: &Letters,
        ground: Option<Rgb>,
        place: &Place,
        p: &mut Para,
        link: Option<Rc<Target>>,
        depth: usize,
    ) -> Result<()> {
        if depth > 60 {
            return Ok(());
        }
        for c in e.children().filter(|c| c.is_element()) {
            match c.tag_name().name() {
                "r" => self.run(c, base, ground, place, p, &link)?,
                "hyperlink" => {
                    let to = match (c.rel("id").and_then(|i| self.rels.get(i)), c.at("anchor")) {
                        (Some(r), a) if r.outside => {
                            let a = a.map(|a| format!("#{a}")).unwrap_or_default();
                            Some(Target::Web(format!("{}{a}", r.target)))
                        }
                        (_, Some(a)) => Some(Target::Place(a.to_owned())),
                        _ => None,
                    };
                    self.runs(c, base, ground, place, p, to.map(Rc::new).or(link.clone()), depth + 1)?;
                }
                "bookmarkStart" => {
                    if let Some(n) = c.at("name").filter(|_| self.places < 100_000) {
                        self.places += 1;
                        p.pieces.push(Piece::Place(n.to_owned()));
                    }
                }
                "ins" | "moveTo" => {
                    self.ink.miss("tracked changes, shown as accepted");
                    self.runs(c, base, ground, place, p, link.clone(), depth + 1)?;
                }
                "del" | "moveFrom" => self.ink.miss("tracked changes, shown as accepted"),
                "sdt" | "sdtContent" | "smartTag" | "customXml" | "dir" | "bdo" => {
                    self.runs(c, base, ground, place, p, link.clone(), depth + 1)?
                }
                "fldSimple" => {
                    let code = c.at("instr").unwrap_or("").to_owned();
                    self.fields.push(Field {
                        code,
                        ..Default::default()
                    });
                    let look = self.share(self.dress(base, ground, None, 'a'));
                    self.result(p, &look);
                    self.runs(c, base, ground, place, p, link.clone(), depth + 1)?;
                    self.finish(p, &look);
                }
                "AlternateContent" => {
                    if super::shapes::newer(c) {
                        self.ink.miss("charts of the newest kinds, such as waterfalls");
                    }
                    self.runs(choice(c), base, ground, place, p, link.clone(), depth + 1)?
                }
                "oMath" | "oMathPara" => {
                    self.ink.miss("equations, shown as plain text");
                    let mut l = base.clone();
                    l.fonts = [0; 4].map(|_| Some("Cambria Math".to_owned()));
                    let t = math(c, 0);
                    self.say(&t, &l, ground, link.clone(), &mut p.pieces);
                    if c.is("oMathPara") {
                        p.align = Align::Centre;
                    }
                }
                "commentRangeStart" => self.ink.miss("comments"),
                _ => {}
            }
        }
        Ok(())
    }
    /// The code of a field is complete: decides what stands for its result.
    fn result(&mut self, p: &mut Para, look: &Rc<Look>) {
        let Some(f) = self.fields.last_mut() else { return };
        f.result = true;
        let words = split(&f.code);
        let word = |i: usize| words.get(i).map(String::as_str);
        let switch = |k: &str| {
            words
                .iter()
                .position(|w| w == k)
                .and_then(|i| words.get(i + 1))
                .cloned()
        };
        match word(0).unwrap_or("").to_ascii_uppercase().as_str() {
            "PAGE" => {
                f.own = true;
                p.pieces.push(Piece::Number(Number::Page, look.clone()));
            }
            "NUMPAGES" | "SECTIONPAGES" => {
                f.own = true;
                p.pieces.push(Piece::Number(Number::Pages, look.clone()));
            }
            "PAGEREF" => {
                if let Some(n) = word(1) {
                    f.own = true;
                    f.page_of = Some((n.to_owned(), String::new(), None));
                }
            }
            "HYPERLINK" => {
                let to = word(1).filter(|w| !w.starts_with('\\')).map(str::to_owned);
                let inside = switch("\\l");
                f.link = match (to, inside) {
                    (Some(u), Some(a)) => Some(Target::Web(format!("{u}#{a}"))),
                    (Some(u), None) => Some(Target::Web(u)),
                    (None, Some(a)) => Some(Target::Place(a)),
                    _ => None,
                }
                .map(Rc::new);
            }
            _ => {}
        }
    }
    fn finish(&mut self, p: &mut Para, look: &Rc<Look>) {
        if self.fields.last().is_some_and(|f| !f.result) {
            // A field that was never worked out by the program that wrote it.
            self.result(p, look);
        }
        if let Some((n, t, l)) = self.fields.pop().and_then(|f| f.page_of) {
            p.pieces
                .push(Piece::Number(Number::PageOf(n, t), l.unwrap_or(look.clone())));
        }
    }
    fn run(
        &mut self,
        e: El,
        base: &Letters,
        ground: Option<Rgb>,
        place: &Place,
        p: &mut Para,
        link: &Option<Rc<Target>>,
    ) -> Result<()> {
        let pr = e.kid("rPr");
        let mut l = base.clone();
        if let Some(id) = pr.and_then(|p| p.kid("rStyle")).and_then(|s| s.at("val")) {
            let mut own = Letters::default();
            for s in self.chain(Some(id)) {
                own.over(&s.letters);
            }
            l.toggled(&own);
        }
        l.over(&self.letters(pr));
        let hidden = l.hidden == Some(true);
        let look = self.share(self.dress(&l, ground, link.clone(), 'a'));
        for c in e.children().filter(|c| c.is_element()) {
            let kind = c.tag_name().name();
            match kind {
                "fldChar" => {
                    match c.at("fldCharType") {
                        Some("begin") if self.fields.len() < 50 => self.fields.push(Field::default()),
                        Some("separate") => self.result(p, &look),
                        Some("end") => self.finish(p, &look),
                        _ => {}
                    }
                    continue;
                }
                "instrText" => {
                    if let Some(f) = self.fields.last_mut().filter(|f| !f.result && f.code.len() < 10_000) {
                        f.code += &c.words();
                    }
                    continue;
                }
                _ => {}
            }
            // Text inside a field's code, or in place of a result worked out here, isn't shown.
            if let Some(f) = self.fields.iter_mut().find(|f| !f.result || f.own) {
                if let (Some(q), "t") = (&mut f.page_of, kind) {
                    q.1 += &c.words();
                    q.2 = Some(look.clone());
                }
                continue;
            }
            if hidden {
                continue;
            }
            let link = self.fields.iter().rev().find_map(|f| f.link.clone()).or(link.clone());
            match kind {
                "t" => {
                    let t = c.words();
                    let font = l.fonts[0].clone().unwrap_or_default();
                    if symbols::is_symbolic(&font) && t.chars().any(|c| ('\u{F000}'..='\u{F0FF}').contains(&c)) {
                        let mut m = l.clone();
                        m.fonts = [0; 4].map(|_| Some("Arial".to_owned()));
                        self.say(&symbols::plain(&font, &t), &m, ground, link, &mut p.pieces);
                    } else {
                        self.say(&t, &l, ground, link, &mut p.pieces);
                    }
                }
                "sym" => {
                    let font = c.at("font").unwrap_or("Symbol");
                    let code = c
                        .at("char")
                        .and_then(|h| u32::from_str_radix(h, 16).ok())
                        .and_then(char::from_u32);
                    if let Some(ch) = code {
                        let mut m = l.clone();
                        let (f, t) = if symbols::is_symbolic(font) {
                            ("Arial", symbols::plain(font, &ch.to_string()))
                        } else {
                            (font, ch.to_string())
                        };
                        m.fonts = [0; 4].map(|_| Some(f.to_owned()));
                        self.say(&t, &m, ground, link, &mut p.pieces);
                    }
                }
                "tab" => p.pieces.push(Piece::Tab(look.clone())),
                "ptab" => {
                    let (at, stop) = match c.at("alignment") {
                        Some("center") => (place.width / 2.0, Stop::Centre),
                        Some("right") => (place.width, Stop::Right),
                        _ => (0.0, Stop::Left),
                    };
                    if stop != Stop::Left {
                        p.tabs.push(Tab { at, stop, leader: None });
                    }
                    p.pieces.push(Piece::Tab(look.clone()));
                }
                "br" => p.pieces.push(match c.at("type") {
                    Some("page") => Piece::Page,
                    Some("column") => Piece::Column,
                    _ => Piece::Break(look.clone()),
                }),
                "cr" => p.pieces.push(Piece::Break(look.clone())),
                "noBreakHyphen" => p.pieces.push(Piece::Text("\u{2011}".into(), look.clone())),
                "softHyphen" => p.pieces.push(Piece::Text("\u{AD}".into(), look.clone())),
                "pgNum" => p.pieces.push(Piece::Number(Number::Page, look.clone())),
                "footnoteReference" | "endnoteReference" => self.note(c, &l, ground, place, p)?,
                "footnoteRef" | "endnoteRef" => {
                    if let Some(t) = &place.in_note {
                        p.pieces.push(Piece::Text(t.to_string(), look.clone()));
                    }
                }
                "commentReference" => self.ink.miss("comments"),
                "ruby" => {
                    self.ink.miss("small reading aids above letters");
                    if let Some(b) = c.kid("rubyBase") {
                        self.runs(b, base, ground, place, p, link, 1)?;
                    }
                }
                "AlternateContent" => {
                    for d in choice(c).children().filter(|c| c.is_element()) {
                        self.object(d, place, p)?;
                    }
                }
                "drawing" | "pict" | "object" => self.object(c, place, p)?,
                _ => {}
            }
        }
        Ok(())
    }
    fn note(&mut self, c: El, l: &Letters, ground: Option<Rgb>, place: &Place, p: &mut Para) -> Result<()> {
        let end = c.is("endnoteReference") as usize;
        let Some(id) = c.at("id") else { return Ok(()) };
        let key = format!("{end}:{id}");
        if place.in_note.is_some() || self.foot.contains_key(&key) {
            return Ok(());
        }
        let count = if end == 1 { self.ends.len() } else { self.notes.len() };
        if count > 100_000 {
            return Ok(());
        }
        let label: Rc<str> = super::flow::numbered(count as i64 + 1, &self.formats[end]).into();
        let own = c.at("customMarkFollows").is_some_and(on);
        self.foot.insert(key, count);
        let stored = self.stored[end].clone();
        let mut blocks = vec![];
        if let Some(x) = stored.get(id) {
            // The note was cut out of its part, so it goes back between the same outer tags.
            let whole = format!(
                "{}{x}{}",
                stored.get("<").map_or("", String::as_str),
                stored.get(">").map_or("", String::as_str)
            );
            if let Ok(d) = tree(&whole) {
                let inner = Place {
                    in_note: Some(label.clone()),
                    width: place.width,
                    ..Default::default()
                };
                let fields = std::mem::take(&mut self.fields);
                let rels = std::mem::replace(&mut self.rels, self.beside[end].clone());
                let read = self.all(
                    d.root_element().first_element_child().unwrap_or(d.root_element()),
                    &inner,
                );
                self.rels = rels;
                self.fields = fields;
                blocks = read?;
            } else {
                self.ink.miss("footnotes that could not be read");
            }
        }
        let look = self.share(self.dress(l, ground, None, 'a'));
        let label = if own { String::new() } else { label.to_string() };
        if end == 1 {
            self.ends.push(blocks);
            p.pieces.push(Piece::Text(label, look));
        } else {
            self.notes.push(blocks);
            // A mark of the author's own follows as text; the note is tied to a place without width.
            let label = if label.is_empty() { "\u{200D}".into() } else { label };
            p.pieces.push(Piece::Note(count, label, look));
        }
        Ok(())
    }
    fn end_notes(&mut self, out: &mut Vec<Block>) {
        let line = Edge {
            width: 0.5,
            colour: [0; 3],
            rule: Rule::Single,
            gap: 0.0,
        };
        out.push(Block::Para(Rc::new(Para {
            edges: [None, None, Some(line), None, None],
            right: 324.0,
            after: 4.0,
            keep_next: true,
            ..Default::default()
        })));
        out.extend(std::mem::take(&mut self.ends).into_iter().flatten());
    }

    // Pictures and shapes.

    fn object(&mut self, e: El, place: &Place, p: &mut Para) -> Result<()> {
        if place.depth > 12 {
            return Ok(());
        }
        if !e.is("drawing") {
            return self.old_object(e, place, p);
        }
        for a in e.children().filter(|a| a.is("inline") || a.is("anchor")) {
            if a.kid("docPr").and_then(|d| d.at("hidden")).is_some_and(on) {
                continue;
            }
            let ext = a.kid("extent");
            let side = |k: &str| ext.and_then(|e| e.number(k)).unwrap_or(0.0).clamp(0.0, 1e8) / EMU;
            let (w, h) = (side("cx"), side("cy"));
            let Some(data) = a.path("graphic/graphicData") else {
                continue;
            };
            let mut ops = vec![];
            for g in data.children().filter(|c| c.is_element()) {
                ops.extend(self.graphic(g, w, h, place, true, 0)?);
            }
            let to = a
                .path("docPr/hlinkClick")
                .and_then(|l| l.rel("id"))
                .and_then(|i| self.rels.get(i));
            if let Some(r) = to.filter(|r| r.outside) {
                ops.push(Op::Link {
                    area: [0.0, 0.0, w, h],
                    to: Target::Web(r.target.clone()),
                    tag: 0,
                });
            }
            if a.is("inline") {
                p.pieces.push(Piece::Object(Rc::new(Inline { w, h, drop: 0.0, ops })));
                continue;
            }
            let d = ["distL", "distT", "distR", "distB"].map(|k| a.number(k).unwrap_or(0.0).clamp(0.0, 1e7) / EMU);
            let spot = |k: &str| {
                let q = a.kid(k);
                let from = match q.and_then(|q| q.at("relativeFrom")) {
                    Some("page") => From::Page,
                    Some("margin") => From::Margin,
                    Some("leftMargin" | "insideMargin" | "topMargin") => From::Before,
                    Some("rightMargin" | "outsideMargin" | "bottomMargin") => From::After,
                    Some("paragraph" | "line") => From::Para,
                    _ => From::Column,
                };
                let at = q.and_then(|q| q.kid("align")).map(|a| a.words());
                let at = match at.as_deref().map(str::trim) {
                    Some("center") => At::Centre,
                    Some("right" | "bottom" | "outside") => At::End,
                    Some(_) => At::Start,
                    None => {
                        let o = q
                            .and_then(|q| q.kid("posOffset"))
                            .and_then(|o| o.words().trim().parse::<f64>().ok());
                        At::Offset(o.filter(|o| o.abs() < 1e9).unwrap_or(0.0) / EMU)
                    }
                };
                (from, at)
            };
            let wrap = if a.kid("wrapTopAndBottom").is_some() {
                Wrap::Below(d)
            } else if ["wrapSquare", "wrapTight", "wrapThrough"]
                .iter()
                .any(|k| a.kid(k).is_some())
            {
                Wrap::Around(d)
            } else {
                Wrap::None
            };
            let f = Float {
                w,
                h,
                ops,
                x: spot("positionH"),
                y: spot("positionV"),
                wrap,
                behind: a.at("behindDoc").is_some_and(on),
            };
            p.pieces.push(Piece::Float(Rc::new(f)));
        }
        Ok(())
    }
    /// One element of a drawing, drawn in a box that starts at zero, or at its own place inside a group.
    fn graphic(&mut self, g: El, w: f64, h: f64, place: &Place, alone: bool, depth: usize) -> Result<Vec<Op>> {
        if depth > 20 {
            return Ok(vec![]);
        }
        let frame = |pr: Option<El>| {
            let own = pr.and_then(|p| p.kid("xfrm")).and_then(Frame::read).unwrap_or(Frame {
                w,
                h,
                ..Default::default()
            });
            if alone {
                // The place on the page is given by the anchor. A turned object keeps its middle.
                Frame {
                    x: (w - own.w) / 2.0,
                    y: (h - own.h) / 2.0,
                    ..own
                }
            } else {
                own
            }
        };
        let theme = self.palette.theme.clone();
        Ok(match g.tag_name().name() {
            "pic" => {
                let pr = g.kid("spPr");
                let mut s = Shape::read(pr, None, &theme, None);
                if let Some(b) = g.kid("blipFill") {
                    let q = b.kid("blip").and_then(|b| b.rel("embed"));
                    if q.is_none() {
                        self.ink.miss("pictures stored outside the file");
                    }
                    s.paint = q.map(|q| Paint::Picture(q.to_owned(), super::drawing::crop(b), false, 1.0));
                }
                let f = frame(pr);
                let ops = s.draw(self.ink, self.pack, &self.rels.clone(), &self.palette, f.w, f.h);
                vec![Op::Group {
                    m: f.matrix(true),
                    clip: None,
                    ops,
                }]
            }
            "wsp" => {
                let pr = g.kid("spPr");
                let s = Shape::read(pr, g.kid("style"), &theme, None);
                let f = frame(pr);
                let mut ops = vec![Op::Group {
                    m: f.matrix(true),
                    clip: None,
                    ops: s.draw(self.ink, self.pack, &self.rels.clone(), &self.palette, f.w, f.h),
                }];
                if let Some(t) = g.path("txbx/txbxContent") {
                    let b = g.kid("bodyPr");
                    let inset = |k: &str, d: f64| b.and_then(|b| b.number(k)).map_or(d, |v| v / EMU);
                    let pad = [
                        inset("tIns", 3.6),
                        inset("rIns", 7.2),
                        inset("bIns", 3.6),
                        inset("lIns", 7.2),
                    ];
                    let valign = match b.and_then(|b| b.at("anchor")) {
                        Some("ctr") => 0.5,
                        Some("b") => 1.0,
                        _ => 0.0,
                    };
                    let colour = g
                        .path("style/fontRef")
                        .and_then(Tint::read)
                        .map(|t| self.palette.colour(&t).0);
                    let ground = match s.paint.as_ref().and_then(|p| p.ink(&self.palette, [0.0; 4])) {
                        Some(Fill::Flat(c, a)) if a > 0.5 => Some(c),
                        _ => None,
                    };
                    let words = self.words_in(t, s.inside(f.w, f.h), pad, valign, colour, ground, place)?;
                    ops.push(Op::Group {
                        m: f.matrix(false),
                        clip: None,
                        ops: words,
                    });
                } else if g.kid("linkedTxbx").is_some() {
                    self.ink.miss("text that continues in another box");
                }
                ops
            }
            "wgp" | "grpSp" => {
                let f = frame(g.kid("grpSpPr"));
                let mut ops = vec![];
                for c in g.children().filter(|c| c.is_element()) {
                    ops.extend(self.graphic(c, w, h, place, false, depth + 1)?);
                }
                vec![Op::Group {
                    m: f.group(),
                    clip: None,
                    ops,
                }]
            }
            "wpc" => {
                let mut ops = vec![];
                for c in g.children().filter(|c| c.is_element()) {
                    ops.extend(self.graphic(c, w, h, place, false, depth + 1)?);
                }
                ops
            }
            "AlternateContent" => {
                let mut ops = vec![];
                for c in choice(g).children().filter(|c| c.is_element()) {
                    ops.extend(self.graphic(c, w, h, place, alone, depth + 1)?);
                }
                ops
            }
            "chart" => {
                let part = g.rel("id").and_then(|i| self.rels.get(i)).filter(|r| !r.outside);
                let part = part.filter(|r| r.kind == "chart").map(|r| r.target.clone());
                let drawn = match part {
                    Some(p) => super::chart::draw(&mut self.scene(), &p, w, h)?,
                    None => None,
                };
                drawn.unwrap_or_else(|| {
                    self.ink.miss("charts");
                    vec![outline(w, h)]
                })
            }
            "relIds" => self.scene().diagram(g)?.unwrap_or_else(|| {
                self.ink.miss("SmartArt drawings");
                vec![outline(w, h)]
            }),
            "model3d" => {
                self.ink.miss("3D models");
                vec![outline(w, h)]
            }
            _ => vec![],
        })
    }
    /// Reads charts and drawings the way slides do.
    fn scene(&mut self) -> Scene<'_, 'b> {
        let mut other: super::shapes::Levels = Default::default();
        for l in &mut other {
            l.letters.size = Some(18.0);
        }
        Scene {
            pack: self.pack,
            ink: self.ink,
            rels: self.rels.clone(),
            palette: self.palette.clone(),
            other,
            number: String::new(),
            tables: Default::default(),
            placed: None,
        }
    }
    /// Text inside a shape: its box, and the margins top, right, bottom, left.
    #[allow(clippy::too_many_arguments)]
    fn words_in(
        &mut self,
        t: El,
        [l, top, r, b]: [f64; 4],
        pad: [f64; 4],
        valign: f64,
        colour: Option<Rgb>,
        ground: Option<Rgb>,
        place: &Place,
    ) -> Result<Vec<Op>> {
        let width = (r - l - pad[1] - pad[3]).max(5.0);
        let mut inner = Place {
            width,
            depth: place.depth + 1,
            ground,
            ..Default::default()
        };
        if colour != Some([0; 3]) {
            inner.letters.colour = colour.map(Some);
        }
        let fields = std::mem::take(&mut self.fields);
        let blocks = self.all(t, &inner);
        self.fields = fields;
        let (ops, h) = Press::new(self.ink).boxed(&blocks?, width)?;
        let down = ((b - top - pad[0] - pad[2] - h) * valign).max(0.0);
        Ok(vec![Op::moved(l + pad[3], top + pad[0] + down, ops)])
    }
    /// Drawings in the form older programs wrote.
    fn old_object(&mut self, e: El, place: &Place, p: &mut Para) -> Result<()> {
        for s in e.children().filter(|c| c.is_element()) {
            let kind = s.tag_name().name();
            if matches!(kind, "shapetype" | "OLEObject" | "control") {
                if kind == "control" {
                    self.ink.miss("form controls");
                }
                continue;
            }
            let style: HashMap<&str, &str> = s
                .at("style")
                .unwrap_or("")
                .split(';')
                .filter_map(|p| p.split_once(':'))
                .map(|(k, v)| (k.trim(), v.trim()))
                .collect();
            let dim = |k: &str| -> Option<f64> {
                let v = style.get(k)?;
                let n = v.find(|c: char| c.is_ascii_alphabetic() || c == '%').unwrap_or(v.len());
                let f = match &v[n..] {
                    "" | "px" => 0.75,
                    "in" => 72.0,
                    "cm" => 28.346,
                    "mm" => 2.8346,
                    "pt" => 1.0,
                    _ => return None,
                };
                v[..n].parse::<f64>().ok().filter(|v| v.abs() < 20_000.0).map(|v| v * f)
            };
            let (w, h) = (
                dim("width").unwrap_or(0.0).max(0.0),
                dim("height").unwrap_or(0.0).max(0.0),
            );
            let colour = |k: &str| {
                let v = s.at(k)?.split_whitespace().next()?;
                let v = v.trim_start_matches('#');
                let long: String = if v.len() == 3 {
                    v.chars().flat_map(|c| [c, c]).collect()
                } else {
                    v.into()
                };
                hex(&long).or(match v {
                    "white" => Some([255; 3]),
                    "silver" => Some([192; 3]),
                    "gray" => Some([128; 3]),
                    "red" => Some([255, 0, 0]),
                    "blue" => Some([0, 0, 255]),
                    "yellow" => Some([255, 255, 0]),
                    "black" => Some([0; 3]),
                    _ => None,
                })
            };
            let mut ops = vec![];
            let picture = s.kid("imagedata").and_then(|i| i.rel("id"));
            if let Some(id) = picture {
                let part = self.rels.get(id).filter(|r| !r.outside).map(|r| r.target.clone());
                let pack = &mut *self.pack;
                if let Some(shot) = part.and_then(|t| self.ink.picture(&t, || pack.bytes(&t))) {
                    ops.push(Op::Picture {
                        shot,
                        area: [0.0, 0.0, w, h],
                        crop: [0.0; 4],
                        alpha: 1.0,
                    });
                }
            } else if let Some(t) = s.kid("textpath").and_then(|t| t.at("string")) {
                // Large letters behind the text, such as DRAFT.
                let look = Look {
                    family: "Calibri".into(),
                    size: 100.0,
                    colour: colour("fillcolor").unwrap_or([192; 3]),
                    alpha: 0.5,
                    ..Default::default()
                };
                let wide = self.ink.width(t, &look)?;
                if wide > 0.0 && w > 0.0 {
                    let mut text = vec![];
                    self.ink.put(t, &look, 0.0, 75.0, &mut text)?;
                    let turn = style.get("rotation").and_then(|r| r.parse::<f64>().ok()).unwrap_or(0.0);
                    ops.push(Op::Group {
                        m: Matrix::scale(w / wide, h / 75.0)
                            .then(Matrix::translate(-w / 2.0, -h / 2.0))
                            .then(Matrix::rotate(turn))
                            .then(Matrix::translate(w / 2.0, h / 2.0)),
                        clip: None,
                        ops: text,
                    });
                }
            } else if kind == "group" {
                self.ink.miss("drawings in an old format");
            } else {
                let off = |k: &str| matches!(s.at(k), Some("f" | "false"));
                let path = if kind == "oval" {
                    ellipse(0.0, 0.0, w, h)
                } else {
                    super::ink::oblong(0.0, 0.0, w, h)
                };
                let line = kind == "line" || s.at("hr").is_some();
                let fill = (!off("filled") && !line).then(|| colour("fillcolor")).flatten();
                let fill = if line { Some([160; 3]) } else { fill };
                let known = matches!(kind, "rect" | "roundrect" | "oval" | "line") || s.kid("textbox").is_some();
                if known {
                    ops.push(Op::Path {
                        path,
                        fill: fill.map(|c| Fill::Flat(c, 1.0)),
                        stroke: (!off("stroked") && !line).then(|| Stroke {
                            colour: colour("strokecolor").unwrap_or([0; 3]),
                            alpha: 1.0,
                            width: 0.75,
                            ..Default::default()
                        }),
                    });
                }
                if let Some(t) = s.path("textbox/txbxContent") {
                    let pad = [3.6, 7.2, 3.6, 7.2];
                    ops.extend(self.words_in(t, [0.0, 0.0, w, h], pad, 0.0, None, fill, place)?);
                } else if !known {
                    self.ink.miss("drawings in an old format");
                    continue;
                }
            }
            if ops.is_empty() {
                continue;
            }
            if style.get("position") != Some(&"absolute") {
                let w = if s.at("hr").is_some() && w == 0.0 {
                    place.width
                } else {
                    w
                };
                p.pieces.push(Piece::Object(Rc::new(Inline { w, h, drop: 0.0, ops })));
                continue;
            }
            let spot = |side: &str, k: &str, rel: &str, own: From| {
                let from = match style.get(rel) {
                    Some(&"page") => From::Page,
                    Some(&"margin") => From::Margin,
                    _ => own,
                };
                let at = match style.get(k) {
                    Some(&"center") => At::Centre,
                    Some(&("right" | "bottom")) => At::End,
                    Some(&("left" | "top")) => At::Start,
                    _ => At::Offset(dim(side).unwrap_or(0.0)),
                };
                (from, at)
            };
            let z = style.get("z-index").and_then(|z| z.parse::<f64>().ok()).unwrap_or(0.0);
            let wrap = s.kid("wrap").and_then(|w| w.at("type"));
            p.pieces.push(Piece::Float(Rc::new(Float {
                w,
                h,
                ops,
                x: spot(
                    "margin-left",
                    "mso-position-horizontal",
                    "mso-position-horizontal-relative",
                    From::Column,
                ),
                y: spot(
                    "margin-top",
                    "mso-position-vertical",
                    "mso-position-vertical-relative",
                    From::Para,
                ),
                wrap: match wrap {
                    Some("square" | "tight" | "through") => Wrap::Around([9.0, 0.0, 9.0, 0.0]),
                    Some("topAndBottom") => Wrap::Below([0.0; 4]),
                    _ => Wrap::None,
                },
                behind: z < 0.0,
            })));
        }
        Ok(())
    }

    // Tables.

    #[allow(clippy::type_complexity)]
    fn table(&mut self, e: El, place: &Place) -> Result<(Table, Option<((From, At), (From, At), [f64; 4])>)> {
        let pr = e.kid("tblPr");
        let id = pr
            .and_then(|p| p.kid("tblStyle"))
            .and_then(|s| s.at("val"))
            .map(str::to_owned)
            .or_else(|| self.usual[1].clone());
        let mut style = Style::default();
        for s in self.chain(id.as_deref()) {
            style.form.over(&s.form);
            style.letters.over(&s.letters);
            style.table.over(&s.table);
            style.cells.over(&s.cells);
            style.parts.extend(s.parts.iter().cloned());
            style.align = s.align.or(style.align);
            style.indent = s.indent.or(style.indent);
            for (a, b) in style.bands.iter_mut().zip(s.bands) {
                *a = b.or(*a);
            }
        }
        style.table.over(&self.box4(pr.and_then(|p| p.kid("tblBorders"))));
        if let Some(s) = pr.and_then(|p| p.kid("shd")) {
            style.cells.shade = Some(self.shade(s));
        }
        for (a, b) in style
            .cells
            .pad
            .iter_mut()
            .zip(self.margins(pr.and_then(|p| p.kid("tblCellMar"))))
        {
            *a = b.or(*a);
        }
        let look = pr.and_then(|p| p.kid("tblLook"));
        let bits = look
            .and_then(|l| l.at("val"))
            .and_then(|v| i64::from_str_radix(v, 16).ok())
            .unwrap_or(0x04A0);
        let set = |k: &str, bit: i64| look.and_then(|l| l.at(k)).map_or(bits & bit != 0, on);
        let (first_row, last_row) = (set("firstRow", 0x20), set("lastRow", 0x40));
        let (first_col, last_col) = (set("firstColumn", 0x80), set("lastColumn", 0x100));
        let (hband, vband) = (!set("noHBand", 0x200), !set("noVBand", 0x400));

        let mut rows: Vec<El> = vec![];
        lines_of(e, &mut rows, 0);
        rows.retain(|r| {
            let gone = r.path("trPr/del").is_some();
            if gone {
                self.ink.miss("tracked changes, shown as accepted");
            }
            !gone && r.path("trPr/hidden").is_none()
        });
        if rows.len() > 200_000 {
            return Err(FfError::invalid("a table in the document is too large"));
        }
        let mut grid: Vec<f64> = e
            .kid("tblGrid")
            .into_iter()
            .flat_map(|g| g.kids("gridCol"))
            .take(1000)
            .map(|c| size(c, "w").unwrap_or(0.0).clamp(0.0, 10_000.0))
            .collect();
        struct Read<'a, 'i> {
            e: El<'a, 'i>,
            col: usize,
            span: usize,
            merge: Option<bool>,
            width: Option<f64>,
        }
        let percent = |w: El| match w.at("type") {
            Some("pct") => {
                let v = w.at("w")?;
                let n = v.trim_end_matches('%').parse::<f64>().ok()?;
                Some(if v.ends_with('%') { n / 100.0 } else { n / 5000.0 } * place.width)
            }
            Some("auto" | "nil") => None,
            _ => size(w, "w").filter(|w| *w > 0.0),
        };
        let mut read: Vec<Vec<Read>> = vec![];
        let mut n = grid.len();
        for r in &rows {
            let mut cells = vec![];
            cells_of(*r, &mut cells, 0);
            let mut col = r
                .path("trPr/gridBefore")
                .and_then(|g| g.whole("val"))
                .unwrap_or(0)
                .clamp(0, 100) as usize;
            let mut v = vec![];
            for c in cells.into_iter().take(1000) {
                let pr = c.kid("tcPr");
                let span = pr
                    .and_then(|p| p.kid("gridSpan"))
                    .and_then(|g| g.whole("val"))
                    .unwrap_or(1)
                    .clamp(1, 1000);
                let merge = pr.and_then(|p| p.kid("vMerge")).map(|m| m.at("val") == Some("restart"));
                v.push(Read {
                    e: c,
                    col,
                    span: span as usize,
                    merge,
                    width: pr.and_then(|p| p.kid("tcW")).and_then(percent),
                });
                col += span as usize;
            }
            n = n.max(col.min(1000));
            read.push(v);
        }
        grid.resize(n, 0.0);
        // Missing widths come from the cells.
        for c in read.iter().flatten().filter(|c| c.span == 1 && c.col < n) {
            if grid[c.col] <= 0.0 {
                grid[c.col] = c.width.unwrap_or(0.0);
            }
        }
        let fixed = pr.and_then(|p| p.kid("tblLayout")).and_then(|l| l.at("type")) == Some("fixed");
        let width = pr.and_then(|p| p.kid("tblW"));
        let wide = width.and_then(percent);
        let sum: f64 = grid.iter().sum();
        if width.and_then(|w| w.at("type")) == Some("pct") && sum > 0.0 {
            if let Some(w) = wide {
                grid.iter_mut().for_each(|g| *g *= w / sum);
            }
        }
        let (nr, nc) = (read.len(), n);
        let pad = |own: &[Option<f64>; 4]| {
            let d = [0.0, 5.4, 0.0, 5.4];
            [0, 1, 2, 3].map(|i| own[i].or(style.cells.pad[i]).unwrap_or(d[i]))
        };
        let mut t = Table {
            fixed,
            width: wide,
            rtl: pr.and_then(|p| p.flag("bidiVisual")).unwrap_or(false),
            align: pr
                .and_then(|p| p.kid("jc"))
                .and_then(|j| j.at("val"))
                .map(table_align)
                .or(style.align)
                .unwrap_or_default(),
            indent: pr
                .and_then(|p| p.kid("tblInd"))
                .and_then(|i| size(i, "w"))
                .or(style.indent)
                .unwrap_or(0.0)
                - if self.compat < 15 { pad(&[None; 4])[3] } else { 0.0 },
            spacing: pr
                .and_then(|p| p.kid("tblCellSpacing"))
                .and_then(|s| size(s, "w"))
                .unwrap_or(0.0)
                .clamp(0.0, 100.0)
                * 2.0,
            ..Default::default()
        };
        if place.depth > 0 {
            t.indent = t.indent.max(0.0);
        }
        if t.spacing > 0.0 {
            t.frame = [0, 1, 2, 3].map(|i| style.table.edges[i].flatten());
        }
        for (i, cells) in read.iter().enumerate() {
            let tr = rows[i].kid("trPr");
            let height = tr.and_then(|t| t.kid("trHeight"));
            let mut row = Row {
                height: height.and_then(|h| size(h, "val")).unwrap_or(0.0).clamp(0.0, 14_000.0),
                exact: height.and_then(|h| h.at("hRule")) == Some("exact"),
                header: tr.and_then(|t| t.flag("tblHeader")).unwrap_or(false),
                whole: tr.and_then(|t| t.flag("cantSplit")).unwrap_or(false),
                cells: vec![],
            };
            for c in cells {
                if c.merge == Some(false) && i > 0 {
                    // Part of the cell above.
                    let above = read[i - 1].iter().any(|a| a.col == c.col && a.merge.is_some());
                    if above {
                        continue;
                    }
                }
                let mut down = 1;
                if c.merge.is_some() {
                    while i + down < nr && read[i + down].iter().any(|b| b.col == c.col && b.merge == Some(false)) {
                        down += 1;
                    }
                }
                // What the style says for this place in the table.
                let last = c.col + c.span >= nc;
                let row_from = i - (first_row && i > 0) as usize;
                let col_from = c.col - (first_col && c.col > 0) as usize;
                let (rb, cb) = (style.bands[0].unwrap_or(1), style.bands[1].unwrap_or(1));
                let mut form = style.form.clone();
                let mut letters = style.letters.clone();
                let mut own = Cells {
                    shade: style.cells.shade,
                    valign: style.cells.valign,
                    ..Default::default()
                };
                let all = [i == 0, last, i + down >= nr, c.col == 0];
                own.edges = region(&style.table, all);
                let head = first_row && i == 0;
                let foot = last_row && i + 1 == nr && !head;
                for (name, applies, at) in [
                    ("wholeTable", true, all),
                    (
                        "band1Vert",
                        vband && (col_from / cb).is_multiple_of(2),
                        [all[0], true, all[2], true],
                    ),
                    (
                        "band2Vert",
                        vband && !(col_from / cb).is_multiple_of(2),
                        [all[0], true, all[2], true],
                    ),
                    (
                        "band1Horz",
                        hband && !head && !foot && (row_from / rb).is_multiple_of(2),
                        [true, all[1], true, all[3]],
                    ),
                    (
                        "band2Horz",
                        hband && !head && !foot && !(row_from / rb).is_multiple_of(2),
                        [true, all[1], true, all[3]],
                    ),
                    ("firstCol", first_col && c.col == 0, [all[0], true, all[2], true]),
                    ("lastCol", last_col && last, [all[0], true, all[2], true]),
                    ("firstRow", head, [true, all[1], true, all[3]]),
                    ("lastRow", foot, [true, all[1], true, all[3]]),
                    ("neCell", head && last_col && last, [true; 4]),
                    ("nwCell", head && first_col && c.col == 0, [true; 4]),
                    ("seCell", foot && last_col && last, [true; 4]),
                    ("swCell", foot && first_col && c.col == 0, [true; 4]),
                ] {
                    if !applies {
                        continue;
                    }
                    for (_, f, l, x) in style.parts.iter().filter(|p| p.0 == name) {
                        form.over(f);
                        letters.over(l);
                        let mut x = x.clone();
                        x.edges = region(&x.edges, at);
                        own.over(&x);
                    }
                }
                let direct = self.cell_form(c.e.kid("tcPr"));
                own.over(&direct);
                let pad = pad(&own.pad);
                let shade = own.shade.flatten();
                let inner: f64 = grid[c.col.min(nc)..(c.col + c.span).min(nc)].iter().sum();
                let within = Place {
                    form,
                    letters,
                    ground: shade.or(place.ground),
                    width: if inner > 0.0 {
                        (inner - pad[1] - pad[3]).max(5.0)
                    } else {
                        place.width
                    },
                    depth: place.depth + 1,
                    in_note: place.in_note.clone(),
                };
                let turn = match c.e.path("tcPr/textDirection").and_then(|d| d.at("val")) {
                    Some("btLr" | "tbRlV") => 270,
                    Some("tbRl" | "tbLrV") => 90,
                    _ => 0,
                };
                let blocks = self.all(c.e, &within)?;
                row.cells.push(Cell {
                    col: c.col,
                    span: c.span,
                    rows: down,
                    blocks,
                    pad,
                    edges: [0, 1, 2, 3].map(|i| own.edges.edges[i].flatten()),
                    back: shade.map(|c| Fill::Flat(c, 1.0)),
                    valign: own.valign.unwrap_or(0.0),
                    turn,
                });
            }
            t.rows.push(row);
        }
        t.grid = grid;
        let spot = pr.and_then(|p| p.kid("tblpPr")).map(|f| {
            let from = |k: &str, d: From| match f.at(k) {
                Some("page") => From::Page,
                Some("margin") => From::Margin,
                _ => d,
            };
            let at = |k: &str, a: &str| match f.at(a) {
                Some("center") => At::Centre,
                Some("right" | "outside" | "bottom") => At::End,
                Some("left" | "inside" | "top") => At::Start,
                _ => At::Offset(size(f, k).unwrap_or(0.0)),
            };
            let d = |k: &str| size(f, k).unwrap_or(0.0).clamp(0.0, 200.0);
            (
                (from("horzAnchor", From::Column), at("tblpX", "tblpXSpec")),
                (from("vertAnchor", From::Para), at("tblpY", "tblpYSpec")),
                [
                    d("leftFromText"),
                    d("topFromText"),
                    d("rightFromText"),
                    d("bottomFromText"),
                ],
            )
        });
        Ok((t, spot))
    }
}
/// Style of the paragraph that carries a floating object to the next one.
const FLOATING: &str = "\u{1}floating";
/// A floating object in a paragraph without text.
fn floating(f: Float) -> Block {
    let nothing = Look {
        size: 0.01,
        ..Default::default()
    };
    Block::Para(Rc::new(Para {
        pieces: vec![Piece::Float(Rc::new(f))],
        style: FLOATING.into(),
        end: Rc::new(nothing),
        line: Spacing::Exactly(0.01),
        ..Default::default()
    }))
}
/// Empty room between paragraphs.
pub fn gap(h: f64) -> Block {
    Block::Para(Rc::new(Para {
        line: Spacing::Exactly(h),
        ..Default::default()
    }))
}
/// A quiet frame where something could not be drawn.
pub fn outline(w: f64, h: f64) -> Op {
    outline_at(0.0, 0.0, w, h)
}
pub fn outline_at(x: f64, y: f64, w: f64, h: f64) -> Op {
    Op::Path {
        path: super::ink::oblong(x, y, w, h),
        fill: None,
        stroke: Some(Stroke {
            colour: [190; 3],
            alpha: 1.0,
            width: 0.5,
            ..Default::default()
        }),
    }
}
fn table_align(v: &str) -> Align {
    match v {
        "center" => Align::Centre,
        "right" | "end" => Align::End,
        _ => Align::Start,
    }
}
/// Lines of one cell in a region: outer ones where it touches the edge, inner ones elsewhere.
fn region(b: &Box4, [top, right, bottom, left]: [bool; 4]) -> Box4 {
    let pick = |outer: bool, i: usize, inner: usize| b.edges[if outer { i } else { inner }];
    Box4 {
        edges: [
            pick(top, 0, 4),
            pick(right, 1, 5),
            pick(bottom, 2, 4),
            pick(left, 3, 5),
            None,
            None,
        ],
    }
}
fn lines_of<'a, 'i>(e: El<'a, 'i>, out: &mut Vec<El<'a, 'i>>, depth: usize) {
    for c in e.children().filter(|c| c.is_element()) {
        match c.tag_name().name() {
            "tr" => out.push(c),
            "sdt" | "sdtContent" | "customXml" | "ins" if depth < 20 => lines_of(c, out, depth + 1),
            _ => {}
        }
    }
}
fn cells_of<'a, 'i>(e: El<'a, 'i>, out: &mut Vec<El<'a, 'i>>, depth: usize) {
    for c in e.children().filter(|c| c.is_element()) {
        match c.tag_name().name() {
            "tc" => out.push(c),
            "sdt" | "sdtContent" | "customXml" if depth < 20 => cells_of(c, out, depth + 1),
            _ => {}
        }
    }
}
/// The words of a field code; quoted ones may hold spaces.
fn split(code: &str) -> Vec<String> {
    let mut out: Vec<String> = vec![];
    let (mut quoted, mut open) = (false, false);
    for c in code.chars() {
        match c {
            '"' | '“' | '”' => {
                quoted = !quoted;
                if quoted {
                    out.push(String::new());
                }
                open = quoted;
            }
            c if c.is_whitespace() && !quoted => open = false,
            c => {
                if !open {
                    out.push(String::new());
                    open = true;
                }
                if let Some(l) = out.last_mut() {
                    l.push(c);
                }
            }
        }
    }
    out
}
/// An equation as one line of text.
pub fn math(e: El, depth: usize) -> String {
    if depth > 60 {
        return String::new();
    }
    let all = |e: El| -> String {
        e.children()
            .filter(|c| c.is_element())
            .map(|c| math(c, depth + 1))
            .collect()
    };
    let part = |n: &str| e.kid(n).map(all).unwrap_or_default();
    let tight = |s: String| if s.chars().count() > 1 { format!("({s})") } else { s };
    match e.tag_name().name() {
        "t" => e.words(),
        "f" => format!("{}/{}", tight(part("num")), tight(part("den"))),
        "sSup" => format!("{}^{}", part("e"), tight(part("sup"))),
        "sSub" => format!("{}_{}", part("e"), tight(part("sub"))),
        "sSubSup" => format!("{}_{}^{}", part("e"), tight(part("sub")), tight(part("sup"))),
        "rad" => format!("{}√{}", part("deg"), tight(part("e"))),
        "d" => format!("({})", e.kids("e").map(all).collect::<Vec<_>>().join(", ")),
        "nary" => {
            let sign = e.path("naryPr/chr").and_then(|c| c.at("val")).unwrap_or("∫");
            let (a, b) = (part("sub"), part("sup"));
            let a = if a.is_empty() { a } else { format!("_{}", tight(a)) };
            let b = if b.is_empty() { b } else { format!("^{}", tight(b)) };
            format!("{sign}{a}{b} {}", part("e"))
        }
        "rPr" | "ctrlPr" | "fPr" | "naryPr" | "dPr" | "radPr" | "sSupPr" | "sSubPr" => String::new(),
        _ => all(e),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn field_codes_are_split_like_a_command() {
        assert_eq!(split(" HYPERLINK \"a b\" \\l \"c\" "), ["HYPERLINK", "a b", "\\l", "c"]);
        assert_eq!(split("PAGE"), ["PAGE"]);
    }
    #[test]
    fn lengths_have_units_in_the_strict_form() {
        assert_eq!(length("720"), Some(36.0));
        assert_eq!(length("1in"), Some(72.0));
        assert!(length("wide").is_none() && length("").is_none());
    }
}
