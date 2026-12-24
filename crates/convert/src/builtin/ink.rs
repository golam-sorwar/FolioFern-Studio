//! What a page is made of, and how it becomes a PDF. Places are measured from the top left, in points.
use super::tags::{Tags, NONE};
use ff_core::{FfError, OutlineItem, Result, Warning};
use ff_pdf::{
    doc::{add_named, name, rect},
    font::{self, Fonts, Style},
    geom::Matrix,
    Doc,
};
use lopdf::{Dictionary, Object, ObjectId, StringFormat};
use std::{
    collections::{BTreeMap, HashMap},
    fmt::Write,
    rc::Rc,
};

pub type Rgb = [u8; 3];
pub const BLACK: Rgb = [0, 0, 0];

/// Reads `RRGGBB`, with or without its sign and with an opacity in front.
pub fn hex(s: &str) -> Option<Rgb> {
    let s = s.trim().trim_start_matches('#');
    if !s.is_ascii() {
        return None;
    }
    let s = if s.len() == 8 { &s[2..] } else { s };
    let v = (s.len() == 6).then(|| u32::from_str_radix(s, 16).ok())??;
    Some([(v >> 16) as u8, (v >> 8) as u8, v as u8])
}
/// Whether white letters are easier to read on a colour.
pub fn dark(c: Rgb) -> bool {
    c[0] as u32 * 299 + c[1] as u32 * 587 + c[2] as u32 * 114 < 60_000
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Seg {
    M(f64, f64),
    L(f64, f64),
    C(f64, f64, f64, f64, f64, f64),
    Z,
}
pub fn oblong(x: f64, y: f64, w: f64, h: f64) -> Vec<Seg> {
    vec![
        Seg::M(x, y),
        Seg::L(x + w, y),
        Seg::L(x + w, y + h),
        Seg::L(x, y + h),
        Seg::Z,
    ]
}

#[derive(Debug, Clone, PartialEq)]
pub enum Fill {
    Flat(Rgb, f64),
    /// Colours at places from 0 to 1 along an angle, or from the middle outwards, inside a box.
    Shade {
        stops: Vec<(f64, Rgb)>,
        angle: Option<f64>,
        area: [f64; 4],
        alpha: f64,
    },
}
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Stroke {
    pub colour: Rgb,
    pub alpha: f64,
    pub width: f64,
    pub dash: Vec<f64>,
    pub round: bool,
}
#[derive(Debug, Clone, PartialEq)]
pub enum Target {
    Web(String),
    Place(String),
}
#[derive(Debug, Clone, Copy)]
pub struct Mark {
    pub cid: u16,
    pub natural: f32,
    pub step: f32,
    pub dx: f32,
    pub dy: f32,
}
#[derive(Debug, Clone)]
pub struct Run {
    pub face: usize,
    pub size: f64,
    pub stretch: f64,
    pub thick: bool,
    pub slant: bool,
    pub colour: Rgb,
    pub alpha: f64,
    pub marks: Vec<Mark>,
    /// Its place in the reading structure.
    pub tag: usize,
}
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Shot {
    pub id: ObjectId,
    pub w: f64,
    pub h: f64,
}
#[derive(Debug, Clone)]
pub enum Op {
    Text {
        x: f64,
        y: f64,
        run: Rc<Run>,
    },
    Path {
        path: Vec<Seg>,
        fill: Option<Fill>,
        stroke: Option<Stroke>,
    },
    /// A picture in a box. The crop is a share of the picture on each side: left, top, right, bottom.
    Picture {
        shot: Shot,
        area: [f64; 4],
        crop: [f64; 4],
        alpha: f64,
    },
    Group {
        m: Matrix,
        clip: Option<Vec<Seg>>,
        ops: Vec<Op>,
    },
    Link {
        area: [f64; 4],
        to: Target,
        tag: usize,
    },
    /// What belongs to one part of the reading structure, whatever is in it. Without a part it is decoration.
    Tag {
        tag: usize,
        ops: Vec<Op>,
    },
    Place {
        name: String,
        y: f64,
    },
    Heading {
        level: usize,
        title: String,
        y: f64,
    },
}
impl Op {
    pub fn fill(x: f64, y: f64, w: f64, h: f64, c: Rgb) -> Self {
        Self::Path {
            path: oblong(x, y, w, h),
            fill: Some(Fill::Flat(c, 1.0)),
            stroke: None,
        }
    }
    pub fn moved(x: f64, y: f64, ops: Vec<Op>) -> Self {
        Self::Group {
            m: Matrix::translate(x, y),
            clip: None,
            ops,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub enum Rule {
    #[default]
    None,
    Single,
    Double,
    Thick,
    Dotted,
    Dashed,
    Wavy,
}
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub enum Caps {
    #[default]
    None,
    All,
    Small,
}
/// How letters look.
#[derive(Debug, Clone, PartialEq)]
pub struct Look {
    pub family: Rc<str>,
    pub size: f64,
    pub bold: bool,
    pub italic: bool,
    pub under: Rule,
    pub under_colour: Option<Rgb>,
    pub strike: Rule,
    pub colour: Rgb,
    pub alpha: f64,
    pub back: Option<Rgb>,
    /// Distance above the baseline.
    pub rise: f64,
    pub caps: Caps,
    /// Extra room after each letter.
    pub spacing: f64,
    pub stretch: f64,
    /// Pairs of letters are moved closer.
    pub kern: bool,
    pub rtl: bool,
    pub link: Option<Rc<Target>>,
    /// Its place in the reading structure; none for decoration.
    pub tag: usize,
}
impl Default for Look {
    fn default() -> Self {
        Self {
            family: "Times New Roman".into(),
            size: 10.0,
            bold: false,
            italic: false,
            under: Rule::None,
            under_colour: None,
            strike: Rule::None,
            colour: BLACK,
            alpha: 1.0,
            back: None,
            rise: 0.0,
            caps: Caps::None,
            spacing: 0.0,
            stretch: 1.0,
            kern: false,
            rtl: false,
            link: None,
            tag: NONE,
        }
    }
}

#[derive(Debug, Clone, Copy)]
pub struct Primary {
    pub face: usize,
    /// Makes letters of a stand-in as large as those they replace.
    pub scale: f64,
    pub measures: [f64; 3],
    pub thick: bool,
    pub slant: bool,
}
#[derive(Debug)]
pub struct Shaped {
    pub marks: Vec<Mark>,
    /// Text of each mark; empty for those that continue a cluster.
    pub texts: Vec<String>,
    pub width: f64,
}

/// Size of the stand-in, and height above and below the baseline of the font it replaces.
const MEASURES: [(&str, f64, f64, f64); 24] = [
    ("aptos", 0.98, 0.939, 0.282),
    ("arialnarrow", 0.82, 0.936, 0.212),
    ("bookantiqua", 1.0, 0.923, 0.283),
    ("bookmanoldstyle", 1.08, 0.93, 0.25),
    ("calibri", 0.9, 0.952, 0.269),
    ("calibrilight", 0.9, 0.952, 0.269),
    ("cambria", 1.02, 0.95, 0.222),
    ("candara", 0.93, 0.952, 0.269),
    ("centurygothic", 1.05, 1.006, 0.22),
    ("comicsansms", 1.03, 1.102, 0.291),
    ("consolas", 0.916, 0.908, 0.262),
    ("constantia", 1.0, 0.952, 0.269),
    ("corbel", 0.93, 0.952, 0.269),
    ("franklingothicbook", 0.94, 0.924, 0.21),
    ("garamond", 0.92, 0.862, 0.263),
    ("georgia", 1.06, 0.917, 0.219),
    ("gillsansmt", 0.93, 0.918, 0.231),
    ("lucidasansunicode", 1.05, 1.1, 0.44),
    ("palatinolinotype", 1.02, 1.05, 0.284),
    ("segoeui", 0.98, 1.079, 0.251),
    ("tahoma", 0.97, 1.0, 0.207),
    ("trebuchetms", 0.97, 0.939, 0.222),
    ("twcenmt", 0.92, 0.87, 0.22),
    ("verdana", 1.12, 1.005, 0.21),
];

/// One finished page.
#[derive(Debug, Clone, Default)]
pub struct Page {
    pub w: f64,
    pub h: f64,
    pub ops: Vec<Op>,
}

pub struct Ink {
    pub doc: Doc,
    fonts: Fonts,
    known: HashMap<(Rc<str>, bool, bool), Primary>,
    spare: Vec<(usize, bool)>,
    covers: HashMap<(usize, char), bool>,
    shaped: HashMap<(usize, bool, bool, String), Rc<Shaped>>,
    pictures: HashMap<String, Option<Shot>>,
    /// Letters no font on this computer has.
    absent: Vec<char>,
    /// What could not be carried over, with how often.
    left: BTreeMap<&'static str, (usize, Vec<String>)>,
    /// The slide or sheet that is being read, so that a loss can be found.
    pub place: String,
    /// Cells whose formula came without a result: the sheet, the first of them and how many there are.
    empty: Vec<(String, Vec<String>, usize)>,
    notes: Vec<Warning>,
    /// The reading structure, for formats that have one to give.
    pub tags: Option<Tags>,
}

impl Default for Ink {
    fn default() -> Self {
        Self::new()
    }
}
impl Ink {
    pub fn new() -> Self {
        Self {
            doc: Doc::blank(),
            fonts: Fonts::default(),
            known: HashMap::new(),
            spare: vec![],
            covers: HashMap::new(),
            shaped: HashMap::new(),
            pictures: HashMap::new(),
            absent: vec![],
            left: BTreeMap::new(),
            place: String::new(),
            empty: vec![],
            notes: vec![],
            tags: None,
        }
    }
    /// The part of the structure that words inside an element belong to.
    pub fn said(&mut self, inside: usize, words: &str) -> usize {
        self.tags.as_mut().map_or(NONE, |t| t.text(inside, words))
    }
    /// A new element of the structure inside another.
    pub fn element(&mut self, inside: usize, role: &'static str) -> usize {
        self.tags.as_mut().map_or(NONE, |t| t.open(inside, role))
    }
    /// Remembers something that is missing in the result. The name is a plural in plain words.
    pub fn miss(&mut self, what: &'static str) {
        let l = self.left.entry(what).or_default();
        l.0 += 1;
        if !self.place.is_empty() && !l.1.contains(&self.place) {
            l.1.push(self.place.clone());
        }
    }
    /// Remembers a cell of the sheet being read that stays empty because its result is not in the file.
    pub fn unworked(&mut self, sheet: &str, cell: String) {
        if self.empty.last().is_none_or(|e| e.0 != sheet) {
            self.empty.push((sheet.to_owned(), vec![], 0));
        }
        if let Some(e) = self.empty.last_mut() {
            if e.1.len() < 30 {
                e.1.push(cell);
            }
            e.2 += 1;
        }
    }
    pub fn warn(&mut self, code: &str, detail: impl Into<String>) {
        let w = Warning::new(code, detail.into());
        if !self.notes.iter().any(|n| n.code == w.code && n.detail == w.detail) {
            self.notes.push(w);
        }
    }

    fn has(&mut self, face: usize, c: char) -> bool {
        let fonts = &self.fonts;
        *self.covers.entry((face, c)).or_insert_with(|| fonts.has(face, c))
    }
    /// The font for a name, or the closest there is.
    pub fn primary(&mut self, family: &Rc<str>, bold: bool, italic: bool) -> Primary {
        if let Some(p) = self.known.get(&(family.clone(), bold, italic)) {
            return *p;
        }
        let mut own = |f: Option<font::Installed>, thick, slant| {
            let face = self.fonts.install(f?);
            self.fonts.usable(face).then(|| Primary {
                face,
                scale: 1.0,
                measures: self.fonts.measures(face),
                thick,
                slant,
            })
        };
        let p = own(font::installed(family, bold, italic, ""), false, false)
            .or_else(|| own(font::twin(family, bold, italic, "a"), false, false))
            .or_else(|| {
                let any = bold || italic;
                let f = any.then(|| font::installed(family, false, false, "")).flatten();
                own(f, bold, italic)
            })
            .unwrap_or_else(|| {
                let mut st = Style::like(family);
                (st.bold, st.italic) = (bold || st.bold, italic || st.italic);
                let face = st.face();
                let plain = family.replace(' ', "").to_lowercase();
                let m = MEASURES.iter().find(|m| m.0 == plain);
                Primary {
                    face,
                    scale: m.map_or(1.0, |m| m.1),
                    measures: m.map_or_else(|| self.fonts.measures(face), |m| [m.2, m.3, 0.0]),
                    thick: false,
                    slant: false,
                }
            });
        self.known.insert((family.clone(), bold, italic), p);
        p
    }
    /// Height above and below the baseline and the gap between lines of a face, for letters of size one.
    pub fn measured(&self, face: usize) -> [f64; 3] {
        self.fonts.measures(face)
    }
    /// Letters that no font here has, as far as they were met.
    pub fn absent(&self) -> &[char] {
        &self.absent
    }
    /// A face for letters the chosen font does not have.
    fn substitute(&mut self, c: char, rest: &str, look: &Look) -> Option<usize> {
        let mut st = Style::like(&look.family);
        (st.bold, st.italic) = (look.bold, look.italic);
        let bundled = [st.face(), Style::bold(look.bold).face(), 9 + look.bold as usize];
        for f in bundled {
            if self.has(f, c) {
                return Some(f);
            }
        }
        for (f, b) in self.spare.clone() {
            if b == look.bold && self.has(f, c) {
                return Some(f);
            }
        }
        // Neighbours in the same script share a font where one has them all.
        for t in [rest.to_owned(), c.to_string()] {
            for (_, f) in font::covering(&t, st) {
                let i = self.fonts.install(f);
                if self.has(i, c) && self.fonts.usable(i) {
                    self.spare.push((i, look.bold));
                    return Some(i);
                }
            }
        }
        if !self.absent.contains(&c) && self.absent.len() < 200 {
            self.absent.push(c);
        }
        None
    }
    /// Splits text into stretches with one face each, and the size of its letters.
    pub fn faces(&mut self, text: &str, look: &Look) -> Vec<(Primary, String)> {
        let p = self.primary(&look.family, look.bold, look.italic);
        let mut out: Vec<(Primary, String)> = vec![];
        for (i, c) in text.char_indices() {
            if c.is_control() || matches!(c, '\u{FEFF}' | '\u{FE0E}' | '\u{FE0F}') {
                continue;
            }
            let joins =
                matches!(c, ' ' | '\u{A0}' | '\u{200B}'..='\u{200F}' | '\u{300}'..='\u{36F}' | '\u{64B}'..='\u{65F}');
            let q = match out.last() {
                Some(l) if joins && (c == ' ' || ('\u{200B}'..='\u{200F}').contains(&c) || self.has(l.0.face, c)) => {
                    l.0
                }
                _ if self.has(p.face, c) || joins && !matches!(c, '\u{300}'..='\u{65F}') => p,
                _ => {
                    let foreign = |c: &char| !c.is_ascii() && !c.is_whitespace();
                    let rest: String = text[i..].chars().take_while(foreign).take(40).collect();
                    self.substitute(c, &rest, look).map_or(p, |face| Primary {
                        face,
                        scale: 1.0,
                        thick: false,
                        slant: false,
                        ..p
                    })
                }
            };
            match out.last_mut() {
                Some(l) if l.0.face == q.face => l.1.push(c),
                _ => out.push((q, c.to_string())),
            }
        }
        out
    }
    pub fn shape(&mut self, text: &str, face: usize, kern: bool, rtl: bool) -> Result<Rc<Shaped>> {
        let key = (face, kern, rtl, text.to_owned());
        if let Some(s) = self.shaped.get(&key) {
            return Ok(s.clone());
        }
        self.fonts.plain = !kern;
        // Brackets among letters from the right open the other way.
        let turned: String;
        let t = if rtl && !text.chars().any(ff_pdf::bidi::is_rtl) {
            turned = text.chars().map(|c| ff_pdf::bidi::mirrored(c).unwrap_or(c)).collect();
            &turned
        } else {
            text
        };
        let g = self.fonts.shape_in(t, face)?;
        let marks: Vec<Mark> = g
            .iter()
            .map(|g| Mark {
                cid: g.cid,
                natural: self.fonts.natural(g) as f32,
                step: g.advance as f32,
                dx: g.dx as f32,
                dy: g.dy as f32,
            })
            .collect();
        let s = Rc::new(Shaped {
            width: marks.iter().map(|m| m.step as f64).sum::<f64>() / 1000.0,
            marks,
            texts: g.into_iter().map(|g| g.text).collect(),
        });
        if self.shaped.len() > 100_000 {
            self.shaped.clear();
        }
        self.shaped.insert(key, s.clone());
        Ok(s)
    }
    /// Steps of the outline of a letter, in thousandths of its size.
    pub fn outline(&self, face: usize, cid: u16) -> Vec<(char, [f64; 6])> {
        self.fonts.outline(face, cid)
    }
    /// Width of a text on one line.
    pub fn width(&mut self, text: &str, look: &Look) -> Result<f64> {
        let mut w = 0.0;
        for (p, t) in self.faces(text, look) {
            let n = t.chars().count() as f64;
            let s = self.shape(&t, p.face, look.kern, false)?;
            w += s.width * look.size * p.scale * look.stretch + n * look.spacing;
        }
        Ok(w)
    }

    /// Stores a picture once. Formats without a reader here are counted as left out.
    pub fn picture(&mut self, key: &str, bytes: impl FnOnce() -> Option<Vec<u8>>) -> Option<Shot> {
        if let Some(p) = self.pictures.get(key) {
            return *p;
        }
        let b = bytes();
        let shot = b.as_deref().and_then(|b| ff_pdf::images::embed(&mut self.doc, b).ok());
        let shot = shot.filter(|s| s.1 > 0 && s.2 > 0).map(|(id, w, h)| Shot {
            id,
            w: w as f64,
            h: h as f64,
        });
        if shot.is_none() {
            let ext = key.rsplit('.').next().unwrap_or("").to_lowercase();
            self.miss(match ext.as_str() {
                "emf" | "wmf" | "emz" | "wmz" => "Windows drawings (EMF or WMF)",
                _ => "pictures that could not be read",
            });
        }
        self.pictures.insert(key.to_owned(), shot);
        shot
    }

    /// Writes the pages and closes the document.
    pub fn finish(mut self, pages: Vec<Page>) -> Result<(Doc, Vec<Warning>)> {
        if pages.is_empty() {
            return Err(FfError::invalid("the document is empty"));
        }
        if pages.len() > 20_000 {
            return Err(FfError::invalid("the document has more than 20,000 pages"));
        }
        let mut w = Writer {
            tags: self.tags.take(),
            ..Default::default()
        };
        let mut ids = vec![];
        let mut pieces = vec![];
        for p in &pages {
            // Sizes PDF readers accept.
            let (pw, ph) = (p.w.clamp(3.0, 14_400.0), p.h.clamp(3.0, 14_400.0));
            w.begin();
            w.height = ph;
            w.ops(
                &mut self,
                &p.ops,
                Matrix([1.0, 0.0, 0.0, -1.0, 0.0, ph]),
                1.0,
                0,
                ids.len(),
            );
            w.unmark();
            pieces.push(w.pieces);
            let content = self
                .doc
                .add_stream(Dictionary::new(), std::mem::take(&mut w.out).into_bytes());
            let page = Dictionary::from_iter([
                ("Type", name("Page")),
                ("MediaBox", rect([0.0, 0.0, pw, ph])),
                ("Resources", Object::Dictionary(w.resources())),
                ("Contents", content.into()),
            ]);
            ids.push(self.doc.d.add_object(page));
        }
        self.fonts.finish(&mut self.doc)?;
        self.doc.set_pages(&ids)?;
        let mut notes: HashMap<usize, Vec<Object>> = HashMap::new();
        for (page, r, to, tag) in std::mem::take(&mut w.links) {
            let mut d = Dictionary::from_iter([
                ("Type", name("Annot")),
                ("Subtype", name("Link")),
                ("Rect", rect(r)),
                ("Border", Object::Array(vec![0.into(), 0.into(), 0.into()])),
                ("F", 4.into()),
                ("P", ids[page].into()),
            ]);
            match to {
                Target::Web(u) => {
                    let Some(u) = address(&u) else { continue };
                    let a = Dictionary::from_iter([
                        ("S", name("URI")),
                        ("URI", Object::String(u.into_bytes(), StringFormat::Literal)),
                    ]);
                    d.set("A", Object::Dictionary(a));
                }
                Target::Place(n) => {
                    let Some((p, y)) = w.places.get(&n) else { continue };
                    d.set(
                        "Dest",
                        Object::Array(vec![
                            ids[*p].into(),
                            name("XYZ"),
                            Object::Null,
                            Object::Real(*y),
                            Object::Null,
                        ]),
                    );
                }
            }
            let id = self.doc.d.add_object(d);
            if let Some(t) = &mut w.tags {
                t.link(tag, page, id);
            }
            notes.entry(page).or_default().push(id.into());
        }
        let mut notes: Vec<_> = notes.into_iter().collect();
        notes.sort_by_key(|n| n.0);
        for (p, v) in notes {
            self.doc.dict_mut(ids[p])?.set("Annots", Object::Array(v));
        }
        if !w.headings.is_empty() {
            ff_pdf::outline::write(&mut self.doc, &nested(&w.headings))?;
        }
        if let Some(t) = w.tags {
            let pages: Vec<_> = ids.into_iter().zip(pieces).collect();
            t.write(&mut self.doc, &pages)?;
        }
        let mut v = std::mem::take(&mut self.doc.warnings);
        v.extend(self.notes);
        if !self.empty.is_empty() {
            let mut sheets: Vec<String> = self
                .empty
                .iter()
                .take(20)
                .map(|(sheet, cells, n)| {
                    let more = if *n > cells.len() {
                        format!(" and {} more", n - cells.len())
                    } else {
                        String::new()
                    };
                    format!("“{sheet}” {}{more}", cells.join(", "))
                })
                .collect();
            if self.empty.len() > 20 {
                sheets.push(format!("and {} more sheets", self.empty.len() - 20));
            }
            v.push(Warning::new("formulas-empty", sheets.join("; ")));
        }
        if !self.absent.is_empty() {
            let s: String = self.absent.iter().take(40).collect();
            v.push(Warning::new("letters-missing", s));
        }
        if !self.left.is_empty() {
            let s: Vec<String> = self
                .left
                .iter()
                .map(|(what, (n, at))| match at.len() {
                    0 => format!("{what} ({n})"),
                    k => {
                        let more = if k > 5 {
                            format!(" and {} more", k - 5)
                        } else {
                            String::new()
                        };
                        format!("{what} ({n}, on {}{more})", at[..k.min(5)].join(", "))
                    }
                })
                .collect();
            v.push(Warning::new("office-left-out", s.join(", ")));
        }
        Ok((self.doc, v))
    }
}
/// Headings as a tree. A level that is skipped counts as the next one.
fn nested(h: &[(usize, String, usize, f64)]) -> Vec<OutlineItem> {
    fn take(h: &[(usize, String, usize, f64)], i: &mut usize, above: usize, depth: usize) -> Vec<OutlineItem> {
        let mut out: Vec<OutlineItem> = vec![];
        while *i < h.len() && h[*i].0 > above {
            let own = &h[*i];
            *i += 1;
            let children = if depth < 12 {
                take(h, i, own.0, depth + 1)
            } else {
                vec![]
            };
            out.push(OutlineItem {
                title: own.1.clone(),
                page: Some(own.2),
                top: Some(own.3 as f32),
                children,
                ..Default::default()
            });
        }
        out
    }
    take(&h[..h.len().min(5000)], &mut 0, 0, 0)
}
/// A web address that is safe to store, or nothing for other kinds such as files and scripts.
fn address(u: &str) -> Option<String> {
    let u = u.trim();
    let low = u.to_ascii_lowercase();
    if !["https://", "http://", "mailto:"].iter().any(|p| low.starts_with(p)) || u.len() > 4000 {
        return None;
    }
    let mut out = String::new();
    for b in u.bytes() {
        if (0x21..0x7F).contains(&b) && !matches!(b, b'<' | b'>' | b'"') {
            out.push(b as char);
        } else {
            let _ = write!(out, "%{b:02X}");
        }
    }
    Some(out)
}

#[derive(Default)]
struct Writer {
    out: String,
    height: f64,
    fonts: Dictionary,
    states: Dictionary,
    images: Dictionary,
    shades: Dictionary,
    links: Vec<(usize, [f64; 4], Target, usize)>,
    places: HashMap<String, (usize, f64)>,
    headings: Vec<(usize, String, usize, f64)>,
    tags: Option<Tags>,
    /// The part of the structure that is being written, how many the page has, and one that holds all inside it.
    marked: Option<usize>,
    pieces: usize,
    whole: Option<usize>,
}
fn colour(c: Rgb) -> String {
    let [r, g, b] = c.map(|v| v as f64 / 255.0);
    if c[0] == c[1] && c[1] == c[2] {
        format!("{r:.3} {r:.3} {r:.3}")
    } else {
        format!("{r:.3} {g:.3} {b:.3}")
    }
}
impl Writer {
    fn begin(&mut self) {
        self.out.clear();
        self.pieces = 0;
        for d in [&mut self.fonts, &mut self.states, &mut self.images, &mut self.shades] {
            *d = Dictionary::new();
        }
    }
    fn resources(&self) -> Dictionary {
        let mut r = Dictionary::new();
        for (k, d) in [
            ("Font", &self.fonts),
            ("ExtGState", &self.states),
            ("XObject", &self.images),
            ("Shading", &self.shades),
        ] {
            if !d.is_empty() {
                r.set(k, d.clone());
            }
        }
        r
    }
    /// Closes the marked piece that is open.
    fn unmark(&mut self) {
        if self.marked.take().is_some() {
            self.out += "EMC\n";
        }
    }
    /// Says what comes next is, unless that was said already.
    fn mark(&mut self, tag: usize, page: usize) {
        let tag = self.whole.unwrap_or(tag);
        if self.tags.is_none() || self.marked == Some(tag) {
            return;
        }
        self.unmark();
        if let Some(t) = self.tags.as_mut().filter(|_| tag != NONE) {
            let role = t.mark(tag, page, self.pieces);
            let _ = writeln!(self.out, "/{role} <</MCID {}>> BDC", self.pieces);
            self.pieces += 1;
        } else {
            self.out += "/Artifact BMC\n";
        }
        self.marked = Some(tag);
    }
    fn alpha(&mut self, a: f64) {
        let n = format!("G{}", (a.clamp(0.0, 1.0) * 100.0).round() as i64);
        let a = Object::Real((a.clamp(0.0, 1.0) * 100.0).round() / 100.0);
        self.states.set(
            n.as_str(),
            Object::Dictionary(Dictionary::from_iter([("ca", a.clone()), ("CA", a)])),
        );
        let _ = writeln!(self.out, "/{n} gs");
    }
    fn path(&mut self, path: &[Seg], m: Matrix) {
        for s in path {
            let _ = match *s {
                Seg::M(x, y) => {
                    let (x, y) = m.apply(x, y);
                    write!(self.out, "{x:.3} {y:.3} m ")
                }
                Seg::L(x, y) => {
                    let (x, y) = m.apply(x, y);
                    write!(self.out, "{x:.3} {y:.3} l ")
                }
                Seg::C(a, b, c, d, e, f) => {
                    let (a, b) = m.apply(a, b);
                    let (c, d) = m.apply(c, d);
                    let (e, f) = m.apply(e, f);
                    write!(self.out, "{a:.3} {b:.3} {c:.3} {d:.3} {e:.3} {f:.3} c ")
                }
                Seg::Z => write!(self.out, "h "),
            };
        }
    }
    fn ops(&mut self, ink: &mut Ink, ops: &[Op], m: Matrix, alpha: f64, depth: usize, page: usize) {
        if depth > 60 {
            return;
        }
        for o in ops {
            match o {
                Op::Text { x, y, run } => {
                    self.mark(run.tag, page);
                    self.text(ink, *x, *y, run, m, alpha)
                }
                Op::Path { path, fill, stroke } => {
                    self.mark(NONE, page);
                    match fill {
                        Some(Fill::Flat(c, a)) if *a > 0.0 => {
                            let a = a * alpha;
                            if a < 0.995 {
                                self.out += "q ";
                                self.alpha(a);
                            }
                            let _ = write!(self.out, "{} rg ", colour(*c));
                            self.path(path, m);
                            self.out += if a < 0.995 { "f Q\n" } else { "f\n" };
                        }
                        Some(Fill::Shade {
                            stops,
                            angle,
                            area,
                            alpha: a,
                        }) => {
                            let sh = shade(ink, stops, *angle, *area);
                            let n = add_named(&mut self.shades, "S", sh);
                            self.out += "q ";
                            if a * alpha < 0.995 {
                                self.alpha(a * alpha);
                            }
                            self.path(path, m);
                            let _ = writeln!(self.out, "W n {} cm /{n} sh Q", m.ops());
                        }
                        _ => {}
                    }
                    if let Some(s) = stroke.as_ref().filter(|s| s.alpha > 0.0) {
                        let k = (m.0[0] * m.0[3] - m.0[1] * m.0[2]).abs().sqrt();
                        let w = (s.width * k).max(0.1);
                        let a = s.alpha * alpha;
                        self.out += "q ";
                        if a < 0.995 {
                            self.alpha(a);
                        }
                        let _ = write!(self.out, "{} RG {w:.3} w ", colour(s.colour));
                        if s.round {
                            self.out += "1 J 1 j ";
                        }
                        if !s.dash.is_empty() {
                            let d: Vec<String> = s.dash.iter().map(|d| format!("{:.2}", d * k)).collect();
                            let _ = write!(self.out, "[{}] 0 d ", d.join(" "));
                        }
                        self.path(path, m);
                        self.out += "S Q\n";
                    }
                }
                Op::Picture {
                    shot,
                    area: [x, y, w, h],
                    crop,
                    alpha: a,
                } => {
                    let (l, t) = (crop[0], crop[1]);
                    let (sx, sy) = (1.0 - l - crop[2], 1.0 - t - crop[3]);
                    if sx <= 0.001 || sy <= 0.001 || *w <= 0.0 || *h <= 0.0 {
                        continue;
                    }
                    self.mark(NONE, page);
                    let n = format!("I{}", shot.id.0);
                    self.images.set(n.as_str(), shot.id);
                    self.out += "q ";
                    if a * alpha < 0.995 {
                        self.alpha(a * alpha);
                    }
                    if crop.iter().any(|c| c.abs() > 1e-6) {
                        self.path(&oblong(*x, *y, *w, *h), m);
                        self.out += "W n ";
                    }
                    let (fw, fh) = (w / sx, h / sy);
                    // Pictures stand on their lower edge.
                    let at = Matrix([fw, 0.0, 0.0, -fh, x - l * fw, y - t * fh + fh]).then(m);
                    let _ = writeln!(self.out, "{} cm /{n} Do Q", at.ops());
                }
                Op::Group { m: own, clip, ops } => {
                    let m = own.then(m);
                    // A marked piece never ends in another state than it began in.
                    let apart = clip.is_some() && self.whole.is_none();
                    if apart {
                        self.unmark();
                    }
                    if let Some(c) = clip {
                        self.out += "q ";
                        self.path(c, m);
                        self.out += "W n\n";
                    }
                    self.ops(ink, ops, m, alpha, depth + 1, page);
                    if apart {
                        self.unmark();
                    }
                    if clip.is_some() {
                        self.out += "Q\n";
                    }
                }
                Op::Tag { tag, ops } => {
                    let outer = self.whole;
                    self.whole = outer.or(Some(*tag));
                    if outer.is_none() && !ops.is_empty() {
                        self.unmark();
                        self.mark(*tag, page);
                    }
                    self.ops(ink, ops, m, alpha, depth + 1, page);
                    self.whole = outer;
                    if outer.is_none() {
                        self.unmark();
                    }
                }
                Op::Link {
                    area: [x, y, w, h],
                    to,
                    tag,
                } => {
                    if self.links.len() < 200_000 {
                        self.links
                            .push((page, m.bounds([*x, *y, x + w, y + h]), to.clone(), *tag));
                    }
                }
                Op::Place { name, y } => {
                    self.places
                        .entry(name.clone())
                        .or_insert_with(|| (page, m.apply(0.0, *y).1));
                }
                Op::Heading { level, title, y } => {
                    // The outline counts from the top of the page.
                    let h = self.height - m.apply(0.0, *y).1;
                    self.headings.push((*level, title.clone(), page, h));
                }
            }
        }
    }
    fn text(&mut self, ink: &mut Ink, x: f64, y: f64, r: &Run, m: Matrix, alpha: f64) {
        if r.marks.is_empty() || r.size <= 0.0 {
            return;
        }
        let id = ink.fonts.object(&mut ink.doc, r.face);
        let n = format!("F{}", r.face);
        self.fonts.set(n.as_str(), id);
        let a = r.alpha * alpha;
        if a < 0.995 {
            self.out += "q ";
            self.alpha(a);
        }
        // Letters of a turned or enlarged group keep their size in the font size where that is possible.
        let k = (m.0[0] * m.0[3] - m.0[1] * m.0[2]).abs().sqrt().max(1e-6);
        let size = r.size * k;
        let lean = if r.slant { 0.2 } else { 0.0 };
        let t = Matrix([r.stretch / k, 0.0, lean / k, -1.0 / k, x, y]).then(m);
        let _ = write!(self.out, "BT {} rg ", colour(r.colour));
        if r.thick {
            let _ = write!(self.out, "{} RG {:.3} w 2 Tr ", colour(r.colour), size / 35.0);
        }
        let _ = write!(self.out, "{} Tm /{n} {size:.3} Tf [", t.ops());
        let mut rise = 0.0f32;
        for g in &r.marks {
            if (g.dy - rise).abs() > 0.5 {
                let _ = write!(self.out, "] TJ {:.3} Ts [", g.dy as f64 * size / 1000.0);
                rise = g.dy;
            }
            if g.dx.abs() > 0.5 {
                let _ = write!(self.out, "{:.1} ", -g.dx);
            }
            let _ = write!(self.out, "<{:04X}>", g.cid);
            let after = g.natural + g.dx - g.step;
            if after.abs() > 0.5 {
                let _ = write!(self.out, "{after:.1} ");
            }
        }
        self.out += "] TJ";
        if rise != 0.0 {
            self.out += " 0 Ts";
        }
        if r.thick {
            self.out += " 0 Tr";
        }
        self.out += if a < 0.995 { " ET Q\n" } else { " ET\n" };
    }
}
fn shade(ink: &mut Ink, stops: &[(f64, Rgb)], angle: Option<f64>, [x, y, w, h]: [f64; 4]) -> Object {
    let real = |v: Vec<f64>| Object::Array(v.into_iter().map(Object::Real).collect());
    let c = |c: Rgb| real(c.iter().map(|v| *v as f64 / 255.0).collect());
    let mut s: Vec<(f64, Rgb)> = stops.iter().map(|s| (s.0.clamp(0.0, 1.0), s.1)).take(100).collect();
    s.sort_by(|a, b| a.0.total_cmp(&b.0));
    if s.is_empty() {
        s.push((0.0, BLACK));
    }
    if s[0].0 > 0.0 {
        s.insert(0, (0.0, s[0].1));
    }
    let last = s[s.len() - 1];
    if last.0 < 1.0 || s.len() == 1 {
        s.push((1.0, last.1));
    }
    s.dedup_by(|b, a| b.0 - a.0 < 1e-4 && b.1 == a.1);
    if s.len() == 1 {
        s.push((1.0, s[0].1));
    }
    let part = |a: Rgb, b: Rgb| {
        Object::Dictionary(Dictionary::from_iter([
            ("FunctionType", 2.into()),
            ("Domain", real(vec![0.0, 1.0])),
            ("C0", c(a)),
            ("C1", c(b)),
            ("N", 1.into()),
        ]))
    };
    let f = if s.len() == 2 {
        part(s[0].1, s[1].1)
    } else {
        Object::Dictionary(Dictionary::from_iter([
            ("FunctionType", 3.into()),
            ("Domain", real(vec![0.0, 1.0])),
            (
                "Functions",
                Object::Array(s.windows(2).map(|p| part(p[0].1, p[1].1)).collect()),
            ),
            ("Bounds", real(s[1..s.len() - 1].iter().map(|s| s.0).collect())),
            ("Encode", real(s.windows(2).flat_map(|_| [0.0, 1.0]).collect())),
        ]))
    };
    let (cx, cy) = (x + w / 2.0, y + h / 2.0);
    let (kind, coords) = match angle {
        Some(a) => {
            let (dy, dx) = a.to_radians().sin_cos();
            let l = (w * dx.abs() + h * dy.abs()) / 2.0;
            (2, vec![cx - dx * l, cy - dy * l, cx + dx * l, cy + dy * l])
        }
        None => (3, vec![cx, cy, 0.0, cx, cy, (w * w + h * h).sqrt() / 2.0]),
    };
    let d = Dictionary::from_iter([
        ("ShadingType", Object::Integer(kind)),
        ("ColorSpace", name("DeviceRGB")),
        ("Coords", real(coords)),
        ("Function", f),
        ("Extend", Object::Array(vec![true.into(), true.into()])),
    ]);
    ink.doc.d.add_object(d).into()
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn only_harmless_addresses_become_links() {
        assert_eq!(
            address(" https://a.example/ü?b=1").unwrap(),
            "https://a.example/%C3%BC?b=1"
        );
        for bad in ["file:///etc/passwd", "javascript:alert(1)", "\\\\host\\share", ""] {
            assert!(address(bad).is_none(), "{bad}");
        }
    }
    #[test]
    fn colours_are_read_with_and_without_opacity() {
        assert_eq!(hex("FF102030"), Some([16, 32, 48]));
        assert_eq!(hex("#102030"), Some([16, 32, 48]));
        assert!(hex("auto").is_none() && hex("éé").is_none());
    }
}
