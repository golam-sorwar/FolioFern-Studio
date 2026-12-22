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
}
pub struct Picture {
    pub path: Vec<usize>,
    pub id: Option<ObjectId>,
    pub matrix: Matrix,
    pub width: u32,
    pub height: u32,
}

#[derive(Default)]
pub struct Contents {
    pub shows: Vec<Show>,
    pub pictures: Vec<Picture>,
    pub vector_paths: usize,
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
        };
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
            }
            if let Some(m) = cmap {
                f.to_unicode = m;
            } else {
                f.blocked = "the font has no character map".into();
            }
        } else {
            let first = doc.key(d, "FirstChar").and_then(num).unwrap_or(0.0) as u32;
            let widths = doc.key(d, "Widths").map(|w| doc.numbers(w)).unwrap_or_default();
            let std14 = widths.is_empty();
            for (i, w) in widths.iter().enumerate() {
                f.widths.insert(first + i as u32, *w);
            }
            let type3 = doc.key(d, "Subtype").and_then(|s| s.as_name().ok()) == Some(b"Type3");
            if type3 {
                f.blocked = "the characters are drawings".into();
            }
            let enc = d.get_font_encoding(&doc.d).ok();
            for c in 0..=255u32 {
                let t = cmap.as_ref().and_then(|m| m.get(&c).cloned()).or_else(|| {
                    enc.as_ref()
                        .and_then(|e| e.bytes_to_string(&[c as u8]).ok())
                        .filter(|t| !t.is_empty() && *t != "\u{FFFD}")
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
        }
        let mut codes: Vec<_> = f.to_unicode.iter().collect();
        codes.sort_by_key(|c| c.0);
        for (c, t) in codes {
            let mut it = t.chars();
            if let (Some(ch), None) = (it.next(), it.next()) {
                f.from_unicode.entry(ch).or_insert(*c);
            }
        }
        if f.blocked.is_empty() && f.from_unicode.is_empty() {
            f.blocked = "the font's characters cannot be identified".into();
        }
        f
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
        char::decode_utf16(h.chunks_exact(2).map(|c| u16::from_be_bytes([c[0], c[1]])))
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
                        let mut u: Vec<u16> = t.chunks_exact(2).map(|c| u16::from_be_bytes([c[0], c[1]])).collect();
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
    };
    w.run(&doc.page_content(page)?, &doc.resources(page), st, &mut vec![])?;
    Ok(w.out)
}

struct Walker<'a> {
    doc: &'a Doc,
    fonts: HashMap<(Option<ObjectId>, Vec<u8>), Rc<Font>>,
    out: Contents,
    budget: usize,
}
impl Walker<'_> {
    fn run(&mut self, data: &[u8], res: &Dictionary, mut s: State, path: &mut Vec<usize>) -> Result<()> {
        let ops = decode(data)?;
        self.budget = self
            .budget
            .checked_sub(ops.len())
            .ok_or_else(|| FfError::damaged("the page is too complex"))?;
        let mut stack: Vec<State> = vec![];
        let (mut tm, mut tlm) = (Matrix::ID, Matrix::ID);
        for (i, op) in ops.iter().enumerate() {
            let n = |k: usize| op.operands.get(k).and_then(num).unwrap_or(0.0);
            let mut next_line = |x: f64, y: f64, tm: &mut Matrix| {
                tlm = Matrix::translate(x, y).then(tlm);
                *tm = tlm;
            };
            match op.operator.as_str() {
                "q" => {
                    if stack.len() < 4096 {
                        stack.push(s.clone());
                    }
                }
                "Q" => {
                    if let Some(p) = stack.pop() {
                        s = p;
                    }
                }
                "cm" => s.ctm = Matrix([n(0), n(1), n(2), n(3), n(4), n(5)]).then(s.ctm),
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
                            let f = Rc::new(Font::load(self.doc, d));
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
                                text: font.to_unicode.get(&code).cloned().unwrap_or_else(|| "\u{FFFD}".into()),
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
                        path: path.iter().copied().chain([i]).collect(),
                        id: None,
                        matrix: s.ctm,
                        width: 0,
                        height: 0,
                    });
                }
                "f" | "F" | "f*" | "S" | "s" | "B" | "B*" | "b" | "b*" => self.out.vector_paths += 1,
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
                                path: here,
                                id,
                                matrix: s.ctm,
                                width: g("Width"),
                                height: g("Height"),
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
        Ok(())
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
            area: geo.user_to_area(p.matrix.bounds([0.0, 0.0, 1.0, 1.0])),
            width: p.width,
            height: p.height,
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
