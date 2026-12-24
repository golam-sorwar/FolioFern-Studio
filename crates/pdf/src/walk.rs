//! Interprets page content into located text and images, tied to the operators that painted them.
use crate::{
    doc::{num, Doc},
    geom::{Matrix, PageGeo},
};
use ff_core::{FfError, ImageObject, Result, TextRun};
use lopdf::{
    content::{Content, Operation},
    Dictionary, Object, ObjectId,
};
use std::{collections::HashMap, rc::Rc};

/// Decoded view of one font resource.
pub struct Font {
    pub name: String,
    wide: bool,
    widths: HashMap<u32, f64>,
    default_width: f64,
    to_unicode: HashMap<u32, String>,
    from_unicode: HashMap<char, u32>,
    /// Why text in this font cannot be rewritten; empty when it can.
    pub blocked: String,
    pub embedded: bool,
    /// Only some of its characters came with the document.
    pub subset: bool,
    pub style: crate::font::Style,
    /// Indirect font object, so other text can use the same font.
    pub id: Option<ObjectId>,
}

#[derive(Clone, Debug)]
pub struct Glyph {
    pub code: u32,
    pub text: String,
    pub x: f64,
    pub advance: f64,
}

/// The text painted by one operator.
#[derive(Clone)]
pub struct Show {
    /// Operator indexes from the page stream down through nested forms.
    pub path: Vec<usize>,
    pub glyphs: Vec<Glyph>,
    pub font: Rc<Font>,
    pub font_key: Vec<u8>,
    pub size: f64,
    pub char_space: f64,
    pub word_space: f64,
    pub stretch: f64,
    pub rise: f64,
    pub mode: i64,
    pub advance: f64,
    /// Text space at the start of the operator, to user space.
    pub matrix: Matrix,
    pub at: Place,
    /// Text and line matrices when the operator starts painting.
    pub tm: Matrix,
    pub tlm: Matrix,
    /// What the file says these letters stand for, with a number for the stretch of the page that says it.
    /// Letters put in another order for drawing, as in Indic scripts, are only read right with this.
    pub said: Option<(usize, Rc<str>)>,
    /// The tags that say so, outermost first.
    pub tags: Vec<Rc<Tag>>,
}
/// The opening of a marked stretch that stands for other words than it shows.
pub struct Tag {
    /// Like [`Show::path`].
    pub path: Vec<usize>,
    /// Its properties without those words.
    pub rest: Dictionary,
}
/// Words a tag stands for, with their number, and the tag.
type Said = (Option<(usize, Rc<str>)>, Rc<Tag>);

/// Deeply nested spans repeated over many objects must fit the page budget.
fn tags(marked: &[Option<Said>], budget: &mut usize) -> Result<Vec<Rc<Tag>>> {
    *budget = budget
        .checked_sub(marked.len())
        .ok_or_else(|| FfError::damaged("the page is too complex"))?;
    Ok(marked.iter().flatten().map(|s| s.1.clone()).collect())
}
/// Where an operator sits: enough to repeat it elsewhere in the same stream.
#[derive(Clone)]
pub struct Place {
    pub ctm: Matrix,
    /// Coordinates in force at the start of the stream that holds the operator.
    pub base: Matrix,
    /// Visible limits, in user space.
    pub clip: Option<[f64; 4]>,
    /// The limit is not a plain rectangle, so its box alone does not describe it.
    pub odd_clip: bool,
    pub look: Rc<Look>,
    pub fill: Rc<str>,
    pub stroke: Rc<str>,
}
/// Graphics state set inside a stream, as the operators that set it.
#[derive(Clone, Default, Debug)]
pub struct Look {
    pub lines: Vec<Operation>,
    pub states: Vec<Operation>,
    pub fill: Vec<Operation>,
    pub stroke: Vec<Operation>,
}
impl Look {
    pub fn ops(&self) -> Vec<Operation> {
        [&self.states, &self.lines, &self.stroke, &self.fill]
            .into_iter()
            .flatten()
            .cloned()
            .collect()
    }
}
/// A painted path.
#[derive(Clone)]
pub struct Shape {
    pub tags: Vec<Rc<Tag>>,
    pub path: Vec<usize>,
    /// Operators before the painting one that belong to the path.
    pub lead: usize,
    pub bounds: [f64; 4],
    pub filled: bool,
    pub stroked: bool,
    pub width: f64,
    /// The path also limits what is painted after it.
    pub clips: bool,
    /// Only straight, axis-parallel edges with a single outline.
    pub simple: bool,
    /// A colour gradient that fills whatever limits it.
    pub shade: bool,
    pub cut: Option<Cut>,
    pub at: Place,
}
/// The surroundings that only one painted thing has, such as a limit that crops it. They go wherever it goes.
#[derive(Clone)]
pub struct Cut {
    /// Operators before the painting one, starting with the first `q`.
    pub lead: usize,
    /// How many `q` those contain, each closed right after the thing.
    pub depth: usize,
    pub ctm: Matrix,
    pub clip: Option<[f64; 4]>,
    pub odd_clip: bool,
    /// The same operators without the limits.
    pub open: Vec<Operation>,
}
/// Looks for `q … paint Q` with nothing else painted in between.
fn cut(ops: &[Operation], i: usize, stack: &[(usize, State)], at: &Place) -> Option<Cut> {
    let mut depth = 0;
    let mut low = i;
    for (k, (q, _)) in stack.iter().rev().enumerate() {
        let quiet = ops[q + 1..low].iter().all(|o| {
            !matches!(
                o.operator.as_str(),
                "Q" | "BT"
                    | "ET"
                    | "Tj"
                    | "TJ"
                    | "'"
                    | "\""
                    | "Do"
                    | "sh"
                    | "BI"
                    | "EI"
                    | "f"
                    | "F"
                    | "f*"
                    | "B"
                    | "B*"
                    | "b"
                    | "b*"
                    | "S"
                    | "s"
                    | "BMC"
                    | "BDC"
                    | "EMC"
                    | "MP"
                    | "DP"
                    | "d0"
                    | "d1"
                    | "BX"
                    | "EX"
            )
        });
        if !quiet || ops.get(i + 1 + k).is_none_or(|o| o.operator != "Q") {
            break;
        }
        depth = k + 1;
        low = *q;
    }
    let (_, s) = stack.len().checked_sub(depth).and_then(|k| stack.get(k))?;
    if depth == 0 || s.at.clip == at.clip && s.at.odd_clip == at.odd_clip {
        return None;
    }
    let path = ["m", "l", "c", "v", "y", "re", "h", "W", "W*", "n"];
    Some(Cut {
        lead: i - low,
        depth,
        ctm: s.ctm,
        clip: s.at.clip,
        odd_clip: s.at.odd_clip,
        open: ops[low..=i]
            .iter()
            .filter(|o| !path.contains(&o.operator.as_str()))
            .cloned()
            .collect(),
    })
}
pub struct Picture {
    pub tags: Vec<Rc<Tag>>,
    pub at: Place,
    pub path: Vec<usize>,
    pub id: Option<ObjectId>,
    pub matrix: Matrix,
    pub width: u32,
    pub height: u32,
    pub cut: Option<Cut>,
}

#[derive(Default)]
pub struct Contents {
    pub shows: Vec<Show>,
    pub pictures: Vec<Picture>,
    pub shapes: Vec<Shape>,
    /// Straight upright or level edges of painted paths, in user space.
    pub edges: Vec<[f64; 4]>,
}

impl Picture {
    /// The part that can be seen, in user space.
    pub fn bounds(&self) -> [f64; 4] {
        let b = self.matrix.bounds([0.0, 0.0, 1.0, 1.0]);
        let v = overlap(self.at.clip, b);
        if v[2] > v[0] && v[3] > v[1] {
            v
        } else {
            b
        }
    }
}

impl Font {
    pub fn load(doc: &Doc, d: &Dictionary) -> Self {
        let base = doc
            .key(d, "BaseFont")
            .and_then(|n| n.as_name().ok())
            .map(|n| String::from_utf8_lossy(n).into_owned())
            .unwrap_or_default();
        let wide = doc.key(d, "Subtype").and_then(|s| s.as_name().ok()) == Some(b"Type0");
        let mut f = Self {
            name: base
                .split_once('+')
                .filter(|p| p.0.len() == 6)
                .map_or(base.clone(), |p| p.1.to_owned()),
            wide,
            widths: HashMap::new(),
            default_width: 0.0,
            to_unicode: HashMap::new(),
            from_unicode: HashMap::new(),
            blocked: String::new(),
            embedded: {
                let inner = doc
                    .key(d, "DescendantFonts")
                    .and_then(|a| a.as_array().ok())
                    .and_then(|a| doc.get(a.first()?).as_dict().ok())
                    .unwrap_or(d);
                doc.sub(inner, "FontDescriptor").is_some_and(|f| {
                    ["FontFile", "FontFile2", "FontFile3"]
                        .iter()
                        .any(|k| f.has(k.as_bytes()))
                }) || d.has(b"CharProcs")
            },
            subset: base.split_once('+').is_some_and(|p| p.0.len() == 6),
            style: Default::default(),
            id: None,
        };
        f.style = style_of(doc, d, &f.name);
        let cmap = doc
            .key(d, "ToUnicode")
            .and_then(|o| o.as_stream().ok())
            .and_then(|s| doc.stream_data(s).ok())
            .map(|b| parse_cmap(&b));
        if wide {
            let desc = doc
                .key(d, "DescendantFonts")
                .and_then(|a| a.as_array().ok())
                .and_then(|a| a.first())
                .map(|o| doc.get(o))
                .and_then(|o| o.as_dict().ok());
            f.default_width = desc.and_then(|d| doc.key(d, "DW")).and_then(num).unwrap_or(1000.0);
            if let Some(w) = desc.and_then(|d| doc.key(d, "W")).and_then(|w| w.as_array().ok()) {
                let mut i = 0;
                while i + 1 < w.len() {
                    let c = num(doc.get(&w[i])).unwrap_or(0.0) as u32;
                    if let Ok(list) = doc.get(&w[i + 1]).as_array() {
                        for (k, v) in list.iter().enumerate() {
                            f.widths.insert(c + k as u32, num(doc.get(v)).unwrap_or(0.0));
                        }
                        i += 2;
                    } else if i + 2 < w.len() {
                        let (e, v) = (
                            num(doc.get(&w[i + 1])).unwrap_or(0.0) as u32,
                            num(doc.get(&w[i + 2])).unwrap_or(0.0),
                        );
                        for k in c..=e.min(c.saturating_add(65535)) {
                            f.widths.insert(k, v);
                        }
                        i += 3;
                    } else {
                        break;
                    }
                }
            }
            let enc = doc.key(d, "Encoding").and_then(|e| e.as_name().ok()).unwrap_or(b"");
            if enc != b"Identity-H" {
                f.blocked = "the font uses an unsupported encoding or vertical writing".into();
            } else if let Some(m) = &cmap {
                f.to_unicode = m.clone();
            }
            if f.blocked.is_empty() && f.to_unicode.is_empty() {
                f.to_unicode = crate::program::letters(doc, d, true)
                    .into_iter()
                    .map(|(c, ch)| (c, ch.to_string()))
                    .collect();
                if f.to_unicode.is_empty() {
                    f.blocked = "the font has no character map".into();
                }
            }
        } else {
            let first = doc.key(d, "FirstChar").and_then(num).unwrap_or(0.0) as u32;
            let widths = doc.key(d, "Widths").map(|w| doc.numbers(w)).unwrap_or_default();
            let std14 = widths.is_empty();
            let type3 = doc.key(d, "Subtype").and_then(|s| s.as_name().ok()) == Some(b"Type3");
            let unit = if type3 { drawn_unit(doc, d) } else { 1.0 };
            for (i, w) in widths.iter().enumerate() {
                f.widths.insert(first + i as u32, *w * unit);
            }
            let enc = d.get_font_encoding(&doc.d).ok();
            // Without an encoding of its own, the font program decides what a code means.
            let own = if type3 || cmap.is_some() || (d.has(b"Encoding") && !d.has(b"FontDescriptor")) {
                HashMap::new()
            } else {
                crate::program::letters(doc, d, false)
            };
            let said = d.has(b"Encoding");
            for c in 0..=255u32 {
                let t = cmap.as_ref().and_then(|m| m.get(&c).cloned()).or_else(|| {
                    let own = own.get(&c).map(|c| c.to_string());
                    if own.is_some() && !said {
                        return own;
                    }
                    enc.as_ref()
                        .and_then(|e| e.bytes_to_string(&[c as u8]).ok())
                        .filter(|t| !t.is_empty() && *t != "\u{FFFD}")
                        .or(own)
                });
                if let Some(t) = t {
                    f.to_unicode.insert(c, t);
                }
            }
            if std14 {
                // Base-14 fonts may omit widths; the bundled faces share the same metrics.
                let mut fonts = crate::font::Fonts::default();
                let st = crate::font::Style::like(&f.name);
                for (c, t) in &f.to_unicode {
                    if let Ok(w) = fonts.width(t, st) {
                        f.widths.insert(*c, w * 1000.0);
                    }
                }
            }
            // A subset holds only the characters the document used.
            let subset = base.as_bytes().get(6) == Some(&b'+');
            if !std14 {
                let w = &f.widths;
                f.to_unicode.retain(|c, _| w.get(c).is_some_and(|w| *w > 0.0));
            }
            if let (true, Some(m)) = (subset, &cmap) {
                f.to_unicode.retain(|c, _| m.contains_key(c));
            }
            if type3 {
                let real = crate::program::drawings(doc, d).unwrap_or_default();
                f.to_unicode.retain(|c, _| real.contains(c));
                // Lines and gaps are judged by the text size, so it has to mean something.
                let tall = doc.key(d, "FontBBox").map(|b| doc.numbers(b)).filter(|b| b.len() == 4);
                let tall = tall.map_or(0.0, |b| (b[3] - b[1]).abs() * unit / 1000.0);
                let broad = f.widths.values().fold(0.0f64, |a, w| a.max(*w)) / 1000.0;
                if !(0.4..=2.5).contains(&if tall > 0.0 { tall } else { broad }) {
                    f.blocked = "the characters are drawings".into();
                }
            }
        }
        let mut codes: Vec<_> = f.to_unicode.iter().collect();
        codes.sort_by_key(|c| c.0);
        for (c, t) in codes {
            let mut it = t.chars();
            if let (Some(ch), None) = (it.next(), it.next()) {
                if !ch.is_control() && ch != '\u{FFFD}' {
                    f.from_unicode.entry(ch).or_insert(*c);
                }
            }
        }
        if f.blocked.is_empty() && f.from_unicode.is_empty() {
            f.blocked = "the font's characters cannot be identified".into();
        }
        f
    }
    /// What a code stands for. A mark takes the place of what nobody knows, so that it stays part of the text.
    fn text(&self, code: u32) -> String {
        self.to_unicode
            .get(&code)
            .filter(|t| t.chars().any(|c| !c.is_control()) || t.contains('\t'))
            .cloned()
            .unwrap_or_else(|| "\u{FFFD}".into())
    }
    /// Whether the document says that a code has no text of its own, as the later shapes of one letter do not.
    pub fn silent(&self, code: u32) -> bool {
        self.to_unicode.get(&code).is_some_and(|t| t == "\0")
    }
    /// What a code stands for, when the document says so.
    pub(crate) fn meaning(&self, code: u32) -> Option<&str> {
        self.to_unicode.get(&code).map(String::as_str)
    }
    pub fn width(&self, code: u32) -> f64 {
        self.widths.get(&code).copied().unwrap_or(self.default_width)
    }
    pub fn encode(&self, c: char) -> Option<u32> {
        self.from_unicode
            .get(&c)
            .or_else(|| match c {
                '\u{A0}' => self.from_unicode.get(&' '),
                '-' => self.from_unicode.get(&'\u{AD}'),
                _ => None,
            })
            .copied()
    }
    pub fn is_wide(&self) -> bool {
        self.wide
    }
}

/// Thousandths of the text size for one unit of a font made of drawings.
fn drawn_unit(doc: &Doc, d: &Dictionary) -> f64 {
    let m = doc.key(d, "FontMatrix").map(|m| doc.numbers(m)).unwrap_or_default();
    m.first().map_or(1.0, |a| a.abs() * 1000.0)
}

/// Weight, slant and class from the font's own description, then from its name.
fn style_of(doc: &Doc, d: &Dictionary, name: &str) -> crate::font::Style {
    let mut st = crate::font::Style::like(name);
    let desc = doc.sub(d, "FontDescriptor").or_else(|| {
        let a = doc.key(d, "DescendantFonts")?.as_array().ok()?;
        doc.sub(doc.get(a.first()?).as_dict().ok()?, "FontDescriptor")
    });
    if let Some(k) = desc {
        let flags = doc.key(k, "Flags").and_then(num).unwrap_or(0.0) as i64;
        st.mono |= flags & 1 != 0;
        st.serif |= flags & 2 != 0 && !name.to_ascii_lowercase().contains("sans");
        st.italic |= flags & 64 != 0 || doc.key(k, "ItalicAngle").and_then(num).is_some_and(|a| a < -3.0);
        st.bold |= flags & (1 << 18) != 0 || doc.key(k, "FontWeight").and_then(num).is_some_and(|w| w >= 600.0);
    }
    st
}

/// `#rrggbb` for the colours that can be shown faithfully; empty for the rest.
fn hex(doc: &Doc, res: &Dictionary, set: &[Operation]) -> String {
    let Some(last) = set.last() else {
        return "#000000".into();
    };
    let v: Vec<f64> = last.operands.iter().filter_map(num).collect();
    let n = match last.operator.as_str() {
        "g" | "G" => 1,
        "rg" | "RG" => 3,
        "k" | "K" => 4,
        "cs" | "CS" => return "#000000".into(),
        _ => {
            let space = set[0].operands.first().and_then(|o| o.as_name().ok()).unwrap_or(b"");
            match space {
                b"DeviceGray" | b"CalGray" => 1,
                b"DeviceRGB" => 3,
                b"DeviceCMYK" => 4,
                k => {
                    let a = doc
                        .sub(res, "ColorSpace")
                        .and_then(|c| c.get(k).ok())
                        .and_then(|o| doc.get(o).as_array().ok());
                    match a.and_then(|a| Some((a.first()?.as_name().ok()?, a))) {
                        Some((b"ICCBased", a)) => a
                            .get(1)
                            .and_then(|o| doc.get(o).as_stream().ok())
                            .and_then(|s| doc.key(&s.dict, "N"))
                            .and_then(num)
                            .unwrap_or(0.0) as usize,
                        Some((b"CalRGB", _)) => 3,
                        Some((b"CalGray", _)) => 1,
                        _ => 0,
                    }
                }
            }
        }
    };
    if v.len() != n {
        return String::new();
    }
    let c = match n {
        1 => [v[0]; 3],
        3 => [v[0], v[1], v[2]],
        4 => [0, 1, 2].map(|i| (1.0 - v[i]) * (1.0 - v[3])),
        _ => return String::new(),
    };
    let b = c.map(|x| (x.clamp(0.0, 1.0) * 255.0).round() as u8);
    format!("#{:02x}{:02x}{:02x}", b[0], b[1], b[2])
}

fn parse_cmap(b: &[u8]) -> HashMap<u32, String> {
    #[derive(PartialEq)]
    enum T {
        Hex(Vec<u8>),
        Open,
        Close,
        Word(String),
    }
    let (mut toks, mut i) = (vec![], 0);
    while i < b.len() {
        match b[i] {
            b'<' if b.get(i + 1) != Some(&b'<') => {
                let mut h = vec![];
                i += 1;
                while i < b.len() && b[i] != b'>' {
                    if let Some(d) = (b[i] as char).to_digit(16) {
                        h.push(d as u8);
                    }
                    i += 1;
                }
                if h.len() % 2 == 1 {
                    h.push(0);
                }
                toks.push(T::Hex(h.chunks(2).map(|c| c[0] << 4 | c[1]).collect()));
                i += 1;
            }
            b'[' => {
                toks.push(T::Open);
                i += 1;
            }
            b']' => {
                toks.push(T::Close);
                i += 1;
            }
            b'%' => {
                while i < b.len() && b[i] != b'\n' && b[i] != b'\r' {
                    i += 1;
                }
            }
            c if c.is_ascii_alphanumeric() => {
                let s = i;
                while i < b.len() && b[i].is_ascii_alphanumeric() {
                    i += 1;
                }
                toks.push(T::Word(String::from_utf8_lossy(&b[s..i]).into_owned()));
            }
            _ => i += 1,
        }
    }
    let code = |h: &[u8]| h.iter().take(4).fold(0u32, |a, b| a << 8 | *b as u32);
    let uni = |h: &[u8]| {
        char::decode_utf16(h.as_chunks::<2>().0.iter().map(|c| u16::from_be_bytes([c[0], c[1]])))
            .filter_map(|r| r.ok())
            .collect::<String>()
    };
    let mut m = HashMap::new();
    let mut i = 0;
    let mut mode = 0;
    while i < toks.len() {
        match &toks[i] {
            T::Word(w) => {
                mode = match w.as_str() {
                    "beginbfchar" => 1,
                    "beginbfrange" => 2,
                    "endbfchar" | "endbfrange" => 0,
                    _ => mode,
                };
                i += 1;
            }
            T::Hex(a) if mode == 1 => {
                if let Some(T::Hex(t)) = toks.get(i + 1) {
                    m.insert(code(a), uni(t));
                }
                i += 2;
            }
            T::Hex(a) if mode == 2 => {
                let Some(T::Hex(e)) = toks.get(i + 1) else {
                    i += 1;
                    continue;
                };
                let (lo, hi) = (code(a), code(e).min(code(a).saturating_add(65535)));
                match toks.get(i + 2) {
                    Some(T::Hex(t)) => {
                        let mut u: Vec<u16> = t
                            .as_chunks::<2>()
                            .0
                            .iter()
                            .map(|c| u16::from_be_bytes([c[0], c[1]]))
                            .collect();
                        for c in lo..=hi {
                            m.insert(
                                c,
                                char::decode_utf16(u.iter().copied()).filter_map(|r| r.ok()).collect(),
                            );
                            if let Some(l) = u.last_mut() {
                                *l = l.wrapping_add(1);
                            }
                        }
                        i += 3;
                    }
                    Some(T::Open) => {
                        i += 3;
                        let mut c = lo;
                        while let Some(T::Hex(t)) = toks.get(i) {
                            m.insert(c, uni(t));
                            c += 1;
                            i += 1;
                        }
                        i += 1;
                    }
                    _ => i += 3,
                }
            }
            _ => i += 1,
        }
    }
    m
}

#[derive(Clone)]
struct State {
    ctm: Matrix,
    font: Option<(Rc<Font>, Vec<u8>)>,
    size: f64,
    tc: f64,
    tw: f64,
    th: f64,
    tl: f64,
    rise: f64,
    mode: i64,
    at: Place,
    pen: f64,
}

pub fn decode(data: &[u8]) -> Result<Vec<Operation>> {
    Content::decode(data)
        .map(|c| c.operations)
        .map_err(|_| FfError::damaged("page content"))
}
pub fn encode(ops: Vec<Operation>) -> Result<Vec<u8>> {
    Content { operations: ops }
        .encode()
        .map_err(|_| FfError::damaged("page content"))
}

pub fn walk(doc: &Doc, page: ObjectId) -> Result<Contents> {
    let mut w = Walker {
        doc,
        fonts: HashMap::new(),
        out: Contents::default(),
        budget: 5_000_000,
        marked: vec![],
        spans: 0,
    };
    let st = State {
        ctm: Matrix::ID,
        font: None,
        size: 0.0,
        tc: 0.0,
        tw: 0.0,
        th: 1.0,
        tl: 0.0,
        rise: 0.0,
        mode: 0,
        pen: 1.0,
        at: Place {
            ctm: Matrix::ID,
            base: Matrix::ID,
            clip: None,
            odd_clip: false,
            look: Rc::default(),
            fill: "#000000".into(),
            stroke: "#000000".into(),
        },
    };
    w.run(&doc.page_content(page)?, &doc.resources(page), st, &mut vec![])?;
    Ok(w.out)
}

struct Walker<'a> {
    doc: &'a Doc,
    fonts: HashMap<(Option<ObjectId>, Vec<u8>), Rc<Font>>,
    out: Contents,
    budget: usize,
    /// The marked stretches that are open, with the words each stands for.
    marked: Vec<Option<Said>>,
    spans: usize,
}
impl Walker<'_> {
    fn run(&mut self, data: &[u8], res: &Dictionary, mut s: State, path: &mut Vec<usize>) -> Result<()> {
        let ops = decode(data)?;
        self.budget = self
            .budget
            .checked_sub(ops.len())
            .ok_or_else(|| FfError::damaged("the page is too complex"))?;
        let mut stack: Vec<(usize, State)> = vec![];
        let (mut tm, mut tlm) = (Matrix::ID, Matrix::ID);
        let mut trace = Trace::default();
        let open = self.marked.len();
        for (i, op) in ops.iter().enumerate() {
            let n = |k: usize| op.operands.get(k).and_then(num).unwrap_or(0.0);
            let mut next_line = |x: f64, y: f64, tm: &mut Matrix| {
                tlm = Matrix::translate(x, y).then(tlm);
                *tm = tlm;
            };
            match op.operator.as_str() {
                "BMC" => self.marked.push(None),
                "BDC" => {
                    let tag = op.operands.get(1).and_then(|o| {
                        let listed = o.as_name().ok().and_then(|k| {
                            let k = std::str::from_utf8(k).ok()?;
                            self.doc.sub(self.doc.sub(res, "Properties")?, k)
                        });
                        let d = listed.or_else(|| o.as_dict().ok())?;
                        Some((crate::doc::read_text(self.doc.key(d, "ActualText")?)?, d))
                    });
                    let said = tag.map(|(text, d)| {
                        self.spans += 1;
                        let mut rest = d.clone();
                        rest.remove(b"ActualText");
                        let tag = Tag {
                            path: path.iter().copied().chain([i]).collect(),
                            rest,
                        };
                        // Even a tag too long to use for reading becomes stale after an edit.
                        let words = (text.len() <= 4096).then(|| (self.spans, Rc::from(text)));
                        (words, Rc::new(tag))
                    });
                    self.marked.push(said);
                }
                "EMC" => {
                    if self.marked.len() > open {
                        self.marked.pop();
                    }
                }
                "q" => {
                    if stack.len() < 4096 {
                        stack.push((i, s.clone()));
                    }
                }
                "Q" => {
                    if let Some((_, p)) = stack.pop() {
                        s = p;
                    }
                }
                "cm" => {
                    s.ctm = Matrix([n(0), n(1), n(2), n(3), n(4), n(5)]).then(s.ctm);
                    s.at.ctm = s.ctm;
                }
                "w" | "J" | "j" | "M" | "d" | "ri" | "i" => {
                    if op.operator == "w" {
                        s.pen = n(0);
                    }
                    let l = &mut Rc::make_mut(&mut s.at.look).lines;
                    l.retain(|o| o.operator != op.operator);
                    l.push(op.clone());
                    // A font chosen this way has no name that new text could use.
                    let font = op
                        .operands
                        .first()
                        .and_then(|n| n.as_name().ok())
                        .and_then(|n| {
                            self.doc
                                .sub(self.doc.sub(res, "ExtGState")?, std::str::from_utf8(n).ok()?)
                        })
                        .and_then(|g| self.doc.key(g, "Font")?.as_array().ok());
                    if let Some(a) = font {
                        if let (Some(Ok(d)), Some(z)) =
                            (a.first().map(|o| self.doc.get(o).as_dict()), a.get(1).and_then(num))
                        {
                            let mut f = Font::load(self.doc, d);
                            f.blocked = "its font is set in an unusual way".into();
                            (s.font, s.size) = (Some((Rc::new(f), vec![])), z);
                        }
                    }
                }
                "gs" => {
                    let l = &mut Rc::make_mut(&mut s.at.look).states;
                    l.retain(|o| o.operands != op.operands);
                    l.push(op.clone());
                }
                "g" | "rg" | "k" | "cs" | "sc" | "scn" | "G" | "RG" | "K" | "CS" | "SC" | "SCN" => {
                    let low = op.operator.as_bytes()[0].is_ascii_lowercase();
                    let l = Rc::make_mut(&mut s.at.look);
                    let set = if low { &mut l.fill } else { &mut l.stroke };
                    if op.operator.to_ascii_lowercase().starts_with("sc") {
                        set.retain(|o| o.operator.eq_ignore_ascii_case("cs"));
                    } else {
                        set.clear();
                    }
                    set.push(op.clone());
                    let h: Rc<str> = hex(self.doc, res, set).into();
                    if low {
                        s.at.fill = h;
                    } else {
                        s.at.stroke = h;
                    }
                }
                "m" | "l" | "c" | "v" | "y" | "re" | "h" => {
                    let k = trace.start.get_or_insert(i);
                    trace.whole &= i == *k + trace.count;
                    trace.count += 1;
                    match op.operator.as_str() {
                        "re" => {
                            trace.subpaths += 1;
                            let (a, b) = (s.ctm.apply(n(0), n(1)), s.ctm.apply(n(0) + n(2), n(1) + n(3)));
                            for e in [
                                [a.0, a.1, b.0, a.1],
                                [a.0, b.1, b.0, b.1],
                                [a.0, a.1, a.0, b.1],
                                [b.0, a.1, b.0, b.1],
                            ] {
                                trace.edge(e);
                            }
                            for (x, y) in [(0.0, 0.0), (n(2), 0.0), (0.0, n(3)), (n(2), n(3))] {
                                trace.point(s.ctm.apply(n(0) + x, n(1) + y));
                            }
                        }
                        o => {
                            trace.subpaths += (o == "m") as usize;
                            trace.curved |= matches!(o, "c" | "v" | "y");
                            if o == "h" {
                                if let (Some(a), Some(b)) = (trace.pen, trace.home) {
                                    trace.edge([a.0, a.1, b.0, b.1]);
                                }
                                trace.pen = trace.home;
                                continue;
                            }
                            let k = op.operands.len().saturating_sub(2);
                            let to = s.ctm.apply(n(k), n(k + 1));
                            if o == "l" {
                                if let Some(a) = trace.pen {
                                    trace.edge([a.0, a.1, to.0, to.1]);
                                }
                            } else if o == "m" {
                                trace.home = Some(to);
                            }
                            trace.pen = Some(to);
                            for p in op.operands.as_chunks::<2>().0.iter() {
                                trace.point(s.ctm.apply(num(&p[0]).unwrap_or(0.0), num(&p[1]).unwrap_or(0.0)));
                            }
                        }
                    }
                }
                "W" | "W*" => trace.clips = true,
                "BT" => {
                    tm = Matrix::ID;
                    tlm = Matrix::ID;
                }
                "Tc" => s.tc = n(0),
                "Tw" => s.tw = n(0),
                "Tz" => s.th = n(0) / 100.0,
                "TL" => s.tl = n(0),
                "Ts" => s.rise = n(0),
                "Tr" => s.mode = n(0) as i64,
                "Tf" => {
                    s.size = n(1);
                    if let Some(k) = op.operands.first().and_then(|o| o.as_name().ok()) {
                        s.font = self.doc.sub(res, "Font").and_then(|f| {
                            let id = f.get(k).ok().and_then(|o| o.as_reference().ok());
                            let key = (
                                id,
                                if id.is_some() {
                                    vec![]
                                } else {
                                    [k, &path.len().to_be_bytes()[..]].concat()
                                },
                            );
                            if let Some(f) = self.fonts.get(&key) {
                                return Some((f.clone(), k.to_vec()));
                            }
                            let d = self.doc.get(f.get(k).ok()?).as_dict().ok()?;
                            let mut f = Font::load(self.doc, d);
                            f.id = id;
                            let f = Rc::new(f);
                            self.fonts.insert(key, f.clone());
                            Some((f, k.to_vec()))
                        });
                    }
                }
                "Td" => next_line(n(0), n(1), &mut tm),
                "TD" => {
                    s.tl = -n(1);
                    next_line(n(0), n(1), &mut tm);
                }
                "Tm" => {
                    tlm = Matrix([n(0), n(1), n(2), n(3), n(4), n(5)]);
                    tm = tlm;
                }
                "T*" => next_line(0.0, -s.tl, &mut tm),
                "Tj" | "TJ" | "'" | "\"" => {
                    if op.operator == "\"" {
                        s.tw = n(0);
                        s.tc = n(1);
                    }
                    if matches!(op.operator.as_str(), "'" | "\"") {
                        next_line(0.0, -s.tl, &mut tm);
                    }
                    let Some((font, key)) = s.font.clone() else { continue };
                    let mut show = Show {
                        path: path.iter().copied().chain([i]).collect(),
                        glyphs: vec![],
                        font: font.clone(),
                        font_key: key,
                        size: s.size,
                        char_space: s.tc,
                        word_space: s.tw,
                        stretch: s.th,
                        rise: s.rise,
                        mode: s.mode,
                        advance: 0.0,
                        matrix: tm.then(s.ctm),
                        at: s.at.clone(),
                        tm,
                        tlm,
                        said: self.marked.iter().rev().flatten().find_map(|s| s.0.clone()),
                        tags: tags(&self.marked, &mut self.budget)?,
                    };
                    let mut x = 0.0;
                    let mut put = |b: &[u8], x: &mut f64| {
                        for c in b.chunks(if font.wide { 2 } else { 1 }) {
                            let code = c.iter().fold(0u32, |a, b| a << 8 | *b as u32);
                            let mut adv = font.width(code) / 1000.0 * s.size + s.tc;
                            if !font.wide && code == 32 {
                                adv += s.tw;
                            }
                            let adv = adv * s.th;
                            show.glyphs.push(Glyph {
                                code,
                                text: font.text(code),
                                x: *x,
                                advance: adv,
                            });
                            *x += adv;
                        }
                    };
                    match op.operands.last() {
                        Some(Object::String(b, _)) => put(b, &mut x),
                        Some(Object::Array(a)) => {
                            for e in a {
                                match e {
                                    Object::String(b, _) => put(b, &mut x),
                                    e => x -= num(e).unwrap_or(0.0) / 1000.0 * s.size * s.th,
                                }
                            }
                        }
                        _ => {}
                    }
                    show.advance = x;
                    tm = Matrix::translate(x, 0.0).then(tm);
                    self.out.shows.push(show);
                }
                "BI" => {
                    self.out.pictures.push(Picture {
                        tags: tags(&self.marked, &mut self.budget)?,
                        at: s.at.clone(),
                        path: path.iter().copied().chain([i]).collect(),
                        id: None,
                        matrix: s.ctm,
                        width: 0,
                        height: 0,
                        cut: None,
                    });
                }
                "f" | "F" | "f*" | "S" | "s" | "B" | "B*" | "b" | "b*" | "n" => {
                    let t = std::mem::take(&mut trace);
                    let Some(b) = t.bounds else { continue };
                    if op.operator != "n" {
                        if self.out.edges.len() < 20_000 {
                            self.out.edges.extend(&t.edges);
                        }
                        let k = s.ctm.0;
                        self.out.shapes.push(Shape {
                            tags: tags(&self.marked, &mut self.budget)?,
                            path: path.iter().copied().chain([i]).collect(),
                            lead: if t.whole { t.count + t.clips as usize } else { 0 },
                            bounds: b,
                            filled: !matches!(op.operator.as_str(), "S" | "s"),
                            stroked: !matches!(op.operator.as_str(), "f" | "F" | "f*"),
                            width: s.pen * (k[0] * k[3] - k[1] * k[2]).abs().sqrt(),
                            clips: t.clips,
                            simple: !t.curved && t.subpaths == 1,
                            shade: false,
                            cut: None,
                            at: s.at.clone(),
                        });
                    }
                    if t.clips {
                        s.at.odd_clip |= t.curved || t.subpaths > 1;
                        s.at.clip = Some(overlap(s.at.clip, b));
                    }
                }
                "sh" => {
                    // Without a limit of its own it paints the whole page, which nobody means to drag around.
                    let c = cut(&ops, i, &stack, &s.at);
                    if let (Some(b), Some(c)) = (s.at.clip.filter(|b| b[2] > b[0] && b[3] > b[1]), c) {
                        self.out.shapes.push(Shape {
                            tags: tags(&self.marked, &mut self.budget)?,
                            path: path.iter().copied().chain([i]).collect(),
                            lead: c.lead,
                            bounds: b,
                            filled: true,
                            stroked: false,
                            width: 0.0,
                            clips: false,
                            simple: false,
                            shade: true,
                            cut: Some(c),
                            at: Place {
                                fill: "".into(),
                                ..s.at.clone()
                            },
                        });
                    }
                }
                "Do" => {
                    let Some(o) = op
                        .operands
                        .first()
                        .and_then(|o| o.as_name().ok())
                        .and_then(|k| self.doc.sub(res, "XObject")?.get(k).ok())
                    else {
                        continue;
                    };
                    let id = o.as_reference().ok();
                    let Ok(st) = self.doc.get(o).as_stream() else { continue };
                    let here: Vec<usize> = path.iter().copied().chain([i]).collect();
                    match self.doc.key(&st.dict, "Subtype").and_then(|x| x.as_name().ok()) {
                        Some(b"Image") => {
                            let g = |k| self.doc.key(&st.dict, k).and_then(num).unwrap_or(0.0) as u32;
                            self.out.pictures.push(Picture {
                                tags: tags(&self.marked, &mut self.budget)?,
                                at: s.at.clone(),
                                path: here,
                                id,
                                matrix: s.ctm,
                                width: g("Width"),
                                height: g("Height"),
                                cut: cut(&ops, i, &stack, &s.at),
                            });
                        }
                        Some(b"Form") if path.len() < 12 => {
                            let m: Option<[f64; 6]> = self
                                .doc
                                .key(&st.dict, "Matrix")
                                .map(|m| self.doc.numbers(m))
                                .and_then(|v| v.try_into().ok());
                            let mut inner = s.clone();
                            inner.ctm = m.map_or(Matrix::ID, Matrix).then(s.ctm);
                            inner.at.ctm = inner.ctm;
                            inner.at.base = inner.ctm;
                            // Names set outside mean nothing inside.
                            inner.at.look = Rc::default();
                            if let Some(b) = self.doc.rect_of(&st.dict, "BBox") {
                                inner.at.clip = Some(overlap(inner.at.clip, inner.ctm.bounds(b)));
                            }
                            let r = self.doc.sub(&st.dict, "Resources").unwrap_or(res).clone();
                            let data = self.doc.stream_data(st)?;
                            path.push(i);
                            let r = self.run(&data, &r, inner, path);
                            path.pop();
                            r?;
                        }
                        _ => {}
                    }
                }
                _ => {}
            }
        }
        self.marked.truncate(open);
        Ok(())
    }
}

fn overlap(a: Option<[f64; 4]>, b: [f64; 4]) -> [f64; 4] {
    a.map_or(b, |a| [a[0].max(b[0]), a[1].max(b[1]), a[2].min(b[2]), a[3].min(b[3])])
}
/// The path being built.
struct Trace {
    start: Option<usize>,
    count: usize,
    whole: bool,
    bounds: Option<[f64; 4]>,
    subpaths: usize,
    curved: bool,
    clips: bool,
    pen: Option<(f64, f64)>,
    home: Option<(f64, f64)>,
    edges: Vec<[f64; 4]>,
}
impl Default for Trace {
    fn default() -> Self {
        Self {
            start: None,
            count: 0,
            whole: true,
            bounds: None,
            subpaths: 0,
            curved: false,
            clips: false,
            pen: None,
            home: None,
            edges: vec![],
        }
    }
}
impl Trace {
    fn edge(&mut self, e: [f64; 4]) {
        let (w, h) = ((e[0] - e[2]).abs(), (e[1] - e[3]).abs());
        if w.min(h) < 0.1 && w.max(h) > 4.0 && self.edges.len() < 20_000 {
            self.edges
                .push([e[0].min(e[2]), e[1].min(e[3]), e[0].max(e[2]), e[1].max(e[3])]);
        }
    }
    fn point(&mut self, (x, y): (f64, f64)) {
        let b = self.bounds.get_or_insert([x, y, x, y]);
        *b = [b[0].min(x), b[1].min(y), b[2].max(x), b[3].max(y)];
    }
}

/// Consecutive operators that read as one line, with glyph positions along its baseline.
pub struct Line {
    pub shows: Vec<usize>,
    pub glyphs: Vec<Glyph>,
    pub text: String,
}

/// Joins fragments on the same baseline in the same style. Wide gaps start a new line so columns stay apart.
pub fn lines(c: &Contents) -> Vec<Line> {
    let mut out: Vec<Line> = vec![];
    for (i, s) in c.shows.iter().enumerate() {
        if s.glyphs.is_empty() {
            continue;
        }
        let joined = out.last_mut().and_then(|l| {
            let f = &c.shows[l.shows[0]];
            let m = f.matrix.0;
            let unit = m[0].hypot(m[1]);
            let same = s.path[..s.path.len() - 1] == f.path[..f.path.len() - 1]
                && Rc::ptr_eq(&s.font, &f.font)
                && s.mode == f.mode
                && s.rise == f.rise
                && (s.size - f.size).abs() < 1e-3
                && (0..4).all(|k| (s.matrix.0[k] - m[k]).abs() < 1e-3 * unit.max(1e-6));
            if !same || unit < 1e-9 {
                return None;
            }
            let (dx, dy) = (s.matrix.0[4] - m[4], s.matrix.0[5] - m[5]);
            let along = (dx * m[0] + dy * m[1]) / (unit * unit);
            let off = ((dy * m[0] - dx * m[1]) / unit).abs();
            let em = f.size.abs() * f.stretch.abs();
            let last = l.glyphs.last()?;
            let gap = along - (last.x + last.advance);
            (off < em * unit * 0.05 && gap > -0.3 * em && gap < 0.5 * em).then_some((along, gap, em, l))
        });
        match joined {
            Some((along, gap, em, l)) => {
                if gap > 0.18 * em && !l.text.ends_with(' ') && s.glyphs[0].text != " " {
                    l.text.push(' ');
                }
                l.glyphs.extend(s.glyphs.iter().map(|g| Glyph {
                    x: g.x + along,
                    ..g.clone()
                }));
                push_text(&mut l.text, &s.glyphs, em);
                l.shows.push(i);
            }
            None => {
                let mut t = String::new();
                push_text(&mut t, &s.glyphs, s.size.abs() * s.stretch.abs());
                out.push(Line {
                    shows: vec![i],
                    glyphs: s.glyphs.clone(),
                    text: t,
                });
            }
        }
    }
    out
}
/// Kerning wide enough to look like a space reads as one.
fn push_text(t: &mut String, g: &[Glyph], em: f64) {
    for (i, x) in g.iter().enumerate() {
        if i > 0 && x.x - (g[i - 1].x + g[i - 1].advance) > 0.18 * em && !t.ends_with(' ') && x.text != " " {
            t.push(' ');
        }
        t.push_str(&x.text);
    }
}

/// Whether two sets of letters on one baseline stand in each other's gaps, none covering a letter of the other.
/// Each letter is where it starts and ends along the baseline. Some programs paint the marks of a whole line
/// apart from its words, so the two share a stretch of it and are still one line.
pub fn fit_between(mut a: Vec<(f64, f64)>, mut b: Vec<(f64, f64)>) -> bool {
    a.sort_by(|p, q| p.0.total_cmp(&q.0));
    b.sort_by(|p, q| p.0.total_cmp(&q.0));
    let (mut i, mut k) = (0, 0);
    while let (Some(p), Some(q)) = (a.get(i), b.get(k)) {
        let narrow = (p.1 - p.0).min(q.1 - q.0);
        if narrow > 0.0 && p.1.min(q.1) - p.0.max(q.0) > 0.5 * narrow {
            return false;
        }
        if p.1 < q.1 {
            i += 1;
        } else {
            k += 1;
        }
    }
    true
}

/// Box of a glyph range in user space.
pub fn line_box(c: &Contents, l: &Line, r: std::ops::Range<usize>) -> [f64; 4] {
    let s = &c.shows[l.shows[0]];
    let g = &l.glyphs[r];
    let (a, b) = (
        g.first().map_or(0.0, |g| g.x),
        g.last().map_or(0.0, |g| g.x + g.advance),
    );
    s.matrix.bounds([a, s.rise - 0.22 * s.size, b, s.rise + 0.93 * s.size])
}

pub fn runs(c: &Contents, geo: &PageGeo) -> Vec<TextRun> {
    lines(c)
        .iter()
        .enumerate()
        .filter(|(_, l)| !l.text.trim().is_empty())
        .map(|(index, l)| {
            let s = &c.shows[l.shows[0]];
            let m = s.matrix.0;
            let mut blocked = s.font.blocked.clone();
            if blocked.is_empty() && s.mode == 3 {
                blocked = "this is a hidden recognition layer over a picture".into();
            }
            if blocked.is_empty() && s.mode >= 4 {
                blocked = "the text is used as a clipping shape".into();
            }
            TextRun {
                index,
                text: l.text.clone(),
                area: geo.user_to_area(line_box(c, l, 0..l.glyphs.len())),
                font: s.font.name.clone(),
                size: (s.size.abs() * m[2].hypot(m[3]) * geo.unit) as f32,
                blocked,
                hidden: s.mode == 3,
            }
        })
        .collect()
}

pub fn pictures(doc: &Doc, c: &Contents, geo: &PageGeo) -> Vec<ImageObject> {
    let mut uses: HashMap<ObjectId, usize> = HashMap::new();
    if c.pictures.iter().any(|p| p.id.is_some()) {
        uses = doc.usage(|p| page_xobjects(doc, p));
    }
    c.pictures
        .iter()
        .enumerate()
        .map(|(index, p)| ImageObject {
            index,
            area: geo.user_to_area(p.bounds()),
            width: p.width,
            height: p.height,
            cropped: p.cut.is_some(),
            shared: p.id.is_some_and(|id| {
                uses.get(&id).copied().unwrap_or(0) > 1 || c.pictures.iter().filter(|q| q.id == Some(id)).count() > 1
            }),
        })
        .collect()
}
/// XObjects reachable from a page's resources, including nested forms.
pub fn page_xobjects(doc: &Doc, page: ObjectId) -> Vec<ObjectId> {
    let (mut out, mut todo) = (vec![], vec![doc.resources(page)]);
    while let Some(r) = todo.pop() {
        for (_, o) in doc.sub(&r, "XObject").into_iter().flat_map(|x| x.iter()) {
            let Ok(id) = o.as_reference() else { continue };
            if out.contains(&id) {
                continue;
            }
            out.push(id);
            if let Some(r) = doc.get(o).as_stream().ok().and_then(|s| doc.sub(&s.dict, "Resources")) {
                todo.push(r.clone());
            }
        }
    }
    out
}
