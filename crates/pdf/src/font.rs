//! Bundled, openly licensed faces: shaping, subsetting and embedding.
use crate::doc::{name, Doc};
use ff_core::{FfError, Result};
use lopdf::{Dictionary, Object, ObjectId};
use rustybuzz::{ttf_parser, UnicodeBuffer};
use std::{
    collections::HashMap,
    sync::{Arc, Mutex, OnceLock},
};

macro_rules! face {
    ($f:literal) => {
        include_bytes!(concat!("../../../assets/fonts/", $f, ".ttf"))
    };
}
static FACES: [(&str, &[u8]); 14] = [
    ("LiberationSans", face!("LiberationSans-Regular")),
    ("LiberationSans-Bold", face!("LiberationSans-Bold")),
    ("LiberationSans-Italic", face!("LiberationSans-Italic")),
    ("LiberationSans-BoldItalic", face!("LiberationSans-BoldItalic")),
    ("LiberationSerif", face!("LiberationSerif-Regular")),
    ("LiberationSerif-Bold", face!("LiberationSerif-Bold")),
    ("LiberationSerif-Italic", face!("LiberationSerif-Italic")),
    ("LiberationSerif-BoldItalic", face!("LiberationSerif-BoldItalic")),
    ("LiberationMono", face!("LiberationMono-Regular")),
    ("NotoSansBengali-Regular", face!("NotoSansBengali-Regular")),
    ("NotoSansBengali-Bold", face!("NotoSansBengali-Bold")),
    ("LiberationMono-Bold", face!("LiberationMono-Bold")),
    ("LiberationMono-Italic", face!("LiberationMono-Italic")),
    ("LiberationMono-BoldItalic", face!("LiberationMono-BoldItalic")),
];

#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct Style {
    pub serif: bool,
    pub mono: bool,
    pub bold: bool,
    pub italic: bool,
}
impl Style {
    pub fn bold(b: bool) -> Self {
        Self {
            bold: b,
            ..Default::default()
        }
    }
    /// Closest bundled style for a document font name.
    pub fn like(font: &str) -> Self {
        let n = font.to_ascii_lowercase();
        let has = |k: &[&str]| k.iter().any(|k| n.contains(k));
        Self {
            mono: has(&["mono", "courier", "consol"]),
            bold: has(&["bold", "black", "heavy", "semibd"]),
            italic: has(&["italic", "oblique"]),
            serif: has(&[
                "serif", "times", "roman", "georgia", "garamond", "cambria", "book", "palatino", "minion",
            ]) && !has(&["sans"]),
        }
    }
    pub fn face(self) -> usize {
        if self.mono {
            return [8, 11, 12, 13][self.bold as usize + 2 * self.italic as usize];
        }
        (if self.serif { 4 } else { 0 }) + self.bold as usize + 2 * self.italic as usize
    }
}

#[derive(Debug, Clone)]
pub struct Glyph {
    pub face: usize,
    pub cid: u16,
    /** 1/1000 em */
    pub advance: f64,
    pub dx: f64,
    pub dy: f64,
    pub text: String,
}

#[derive(Default)]
struct Used {
    map: subsetter::GlyphRemapper,
    widths: Vec<(u16, f64)>,
    unicode: Vec<(u16, String)>,
    /// Further codes of a glyph that stands for other text elsewhere, and the code of the glyph itself.
    twins: Vec<(u16, u16)>,
    id: Option<ObjectId>,
}
impl Used {
    /// A code for a glyph that reads as this text. One glyph can begin many syllables, and its code alone
    /// would read as the first of them everywhere.
    fn code(&mut self, cid: u16, text: &str, free: Option<u16>) -> u16 {
        let reads = |c: u16| self.unicode.iter().find(|x| x.0 == c).map(|x| x.1.as_str());
        match reads(cid) {
            None => {
                self.unicode.push((cid, text.to_owned()));
                return cid;
            }
            Some(t) if t == text => return cid,
            _ => {}
        }
        let mut twins = self.twins.iter().filter(|t| t.1 == cid);
        if let Some(t) = twins.find(|t| reads(t.0) == Some(text)) {
            return t.0;
        }
        // Codes behind the last glyph of the font are never given to a glyph.
        let next = free.and_then(|f| f.checked_add(self.twins.len() as u16));
        match next.filter(|_| self.twins.len() < 20_000) {
            Some(c) => {
                self.twins.push((c, cid));
                self.unicode.push((c, text.to_owned()));
                if let Some(w) = self.widths.iter().find(|w| w.0 == cid).map(|w| w.1) {
                    self.widths.push((c, w));
                }
                c
            }
            None => {
                if let Some(x) = self.unicode.iter_mut().find(|x| x.0 == cid && x.1.is_empty()) {
                    x.1 = text.to_owned();
                }
                cid
            }
        }
    }
}

/// A font installed on this computer.
#[derive(Clone)]
pub struct Installed {
    name: String,
    data: Arc<Vec<u8>>,
    index: u32,
}

/// Collects the glyphs used in one export and writes minimal font programs at the end.
#[derive(Default)]
pub struct Fonts {
    used: HashMap<usize, Used>,
    extra: Vec<Installed>,
    /// Letters stand side by side without pair adjustments or ligatures, as office programs set them.
    pub plain: bool,
    /// Letters that no bundled font has are taken from a font on this computer.
    pub installed_too: bool,
    /// The way a line reads when it is part of a longer paragraph. The line's own letters say otherwise.
    pub from_right: Option<bool>,
    /// Faces taken from this computer for letters the bundled ones lack.
    taken: Vec<usize>,
}

impl Fonts {
    fn face(&self, i: usize) -> (&str, &[u8], u32) {
        match i.checked_sub(FACES.len()).and_then(|i| self.extra.get(i)) {
            Some(x) => (&x.name, &x.data, x.index),
            None => (FACES[i].0, FACES[i].1, 0),
        }
    }
    pub fn name(&self, i: usize) -> String {
        self.face(i).0.to_owned()
    }
    /// Makes an installed font available for [`Fonts::shape_in`].
    pub fn install(&mut self, f: Installed) -> usize {
        let i = self.extra.iter().position(|x| x.name == f.name).unwrap_or_else(|| {
            self.extra.push(f);
            self.extra.len() - 1
        });
        FACES.len() + i
    }
    /// Whether a face has an outline for a character.
    pub fn has(&self, face: usize, c: char) -> bool {
        let (_, data, i) = self.face(face);
        ttf_parser::Face::parse(data, i).is_ok_and(|f| {
            let t = f.tables();
            (t.glyf.is_some() || t.cff.is_some()) && f.glyph_index(c).is_some_and(|g| g.0 != 0)
        })
    }
    /// Whether a face can be reduced to the letters that are used.
    pub fn usable(&self, face: usize) -> bool {
        let (_, data, i) = self.face(face);
        rustybuzz::Face::from_slice(data, i).is_some()
            && subsetter::subset(data, i, &subsetter::GlyphRemapper::new()).is_ok()
    }
    /// Height above and below the baseline and the gap between lines, in units of the font size.
    pub fn measures(&self, face: usize) -> [f64; 3] {
        let (_, data, i) = self.face(face);
        ttf_parser::Face::parse(data, i).map_or([0.9, 0.22, 0.03], |f| {
            let k = f.units_per_em() as f64;
            [f.ascender(), -f.descender(), f.line_gap()].map(|v| (v as f64 / k).clamp(0.0, 4.0))
        })
    }
    pub fn shape(&mut self, text: &str, style: Style) -> Result<Vec<Glyph>> {
        let faces = self.itemise(text, style)?;
        // Direction belongs to the line as a whole, whatever fonts its letters come from.
        let line: String = faces.iter().map(|f| f.1).collect();
        let mut back = runs(&line, self.from_right)
            .into_iter()
            .flat_map(|(run, back)| run.chars().map(move |_| back));
        let mut parts: Vec<(usize, String, bool)> = vec![];
        for (face, c) in faces {
            let back = back.next().unwrap_or_default();
            match parts.last_mut() {
                Some(l) if l.0 == face && l.2 == back => l.1.push(c),
                _ => parts.push((face, c.into(), back)),
            }
        }
        self.shape_parts(parts)
    }
    /// Shapes text in one face; the caller has checked that it holds every character.
    pub fn shape_in(&mut self, text: &str, face: usize) -> Result<Vec<Glyph>> {
        if let Some(c) = text.chars().find(|c| c.is_control()) {
            return Err(FfError::UnsupportedFont {
                font: self.name(face),
                detail: format!("no letter stands for control character U+{:04X}", c as u32),
            });
        }
        let parts = runs(text, self.from_right);
        self.shape_parts(parts.into_iter().map(|(t, back)| (face, t.to_owned(), back)).collect())
    }
    /// Parts of a text in one face and one direction each.
    fn shape_parts(&mut self, parts: Vec<(usize, String, bool)>) -> Result<Vec<Glyph>> {
        let mut out = Vec::new();
        let off = |t: &[u8; 4]| rustybuzz::Feature::new(ttf_parser::Tag::from_bytes(t), 0, ..);
        let features = if self.plain {
            vec![off(b"kern"), off(b"liga"), off(b"clig")]
        } else {
            vec![]
        };
        for (face, part, back) in parts {
            let own = face.checked_sub(FACES.len()).map(|i| self.extra[i].clone());
            let (data, index) = own
                .as_ref()
                .map_or_else(|| (FACES[face].1, 0), |x| (&x.data[..], x.index));
            let f = rustybuzz::Face::from_slice(data, index).ok_or_else(|| FfError::damaged("font"))?;
            let k = 1000.0 / f.units_per_em() as f64;
            let mut b = UnicodeBuffer::new();
            b.push_str(&part);
            b.set_direction(if back {
                rustybuzz::Direction::RightToLeft
            } else {
                rustybuzz::Direction::LeftToRight
            });
            // Switched-off pair adjustments make the shaper return some fonts' Hebrew in the wrong order.
            let s = rustybuzz::shape(&f, if back { &[] } else { &features }, b);
            let mut shaped: Vec<_> = s
                .glyph_infos()
                .iter()
                .zip(s.glyph_positions())
                .map(|(g, p)| (g.cluster as usize, g.glyph_id, *p))
                .collect();
            // Always in reading order; whoever places the glyphs turns them round.
            if back {
                shaped.reverse();
            }
            let u = self.used.entry(face).or_default();
            // Only this kind of font has a table from codes to glyphs.
            let free = f.tables().glyf.map(|_| f.number_of_glyphs());
            for (i, (from, glyph, p)) in shaped.iter().enumerate() {
                // The first glyph of a cluster carries the whole cluster's text.
                let from = *from;
                let first = i == 0 || shaped[i - 1].0 != from;
                let to = shaped[i..]
                    .iter()
                    .map(|n| n.0)
                    .find(|c| *c > from)
                    .unwrap_or(part.len());
                let t = if first {
                    part[from..to].to_owned()
                } else {
                    String::new()
                };
                // One empty box stands for every letter a font lacks, so it can't be told which one it was.
                let known = if *glyph == 0 && !t.is_empty() {
                    "\u{FFFD}".to_owned()
                } else {
                    // Where every letter has its own glyph, each one reads as itself.
                    let n = shaped[..i].iter().rev().take_while(|g| g.0 == from).count();
                    let all = n + shaped[i..].iter().take_while(|g| g.0 == from).count();
                    let own = || part[from..to].chars().zip(&shaped[i - n..i - n + all]);
                    let apart = all > 1
                        && !back
                        && part[from..to].chars().count() == all
                        && own().all(|(c, g)| f.glyph_index(c).is_some_and(|x| x.0 as u32 == g.1));
                    match part[from..to].chars().nth(n) {
                        Some(c) if apart => c.to_string(),
                        _ => t.clone(),
                    }
                };
                let adv = f.glyph_hor_advance(ttf_parser::GlyphId(*glyph as u16)).unwrap_or(0) as f64 * k;
                let cid = u.map.remap(*glyph as u16);
                if u.widths.iter().all(|w| w.0 != cid) {
                    u.widths.push((cid, adv));
                }
                let cid = u.code(cid, &known, free);
                out.push(Glyph {
                    face,
                    cid,
                    advance: p.x_advance as f64 * k,
                    dx: p.x_offset as f64 * k,
                    dy: p.y_offset as f64 * k,
                    text: t,
                });
            }
        }
        Ok(out)
    }
    /// The bundled face for each character of a text.
    pub fn faces(&self, text: &str, style: Style) -> Result<Vec<usize>> {
        Ok(Self::default().itemise(text, style)?.into_iter().map(|f| f.0).collect())
    }
    /// The face for each character of a text; fails for a character that no font to be had holds.
    fn itemise(&mut self, text: &str, style: Style) -> Result<Vec<(usize, char)>> {
        let base = style.face();
        let beng = 9 + style.bold as usize;
        let covers = |f: usize, c: char| {
            ttf_parser::Face::parse(FACES[f].1, 0)
                .ok()
                .and_then(|x| x.glyph_index(c))
                .is_some_and(|g| g.0 != 0)
        };
        // Line breaks are handled by the caller that lays text out.
        let shown = |c: &(usize, char)| !matches!(c.1, '\u{FEFF}' | '\r' | '\n');
        let mut out: Vec<(usize, char)> = Vec::new();
        for (at, raw) in text.char_indices().filter(shown) {
            let c = if raw == '\t' { ' ' } else { raw };
            if c.is_control() {
                return Err(FfError::UnsupportedFont {
                    font: FACES[base].0.into(),
                    detail: format!("no letter stands for control character U+{:04X}", c as u32),
                });
            }
            let bengali = matches!(c, '\u{0964}' | '\u{0965}' | '\u{0980}'..='\u{09FF}');
            // Neutral characters continue the current run so conjuncts and spaces shape together.
            let neutral = matches!(c, ' ' | '\u{200C}' | '\u{200D}');
            let selector = matches!(c, '\u{FE0E}' | '\u{FE0F}');
            // A mark or a presentation selector stays with its letter wherever it stands.
            let before = out.last().map(|l| l.0).filter(|f| {
                neutral || selector || unicode_normalization::char::is_combining_mark(c) && self.has(*f, c)
            });
            let face = match before {
                Some(f) => f,
                None if selector => {
                    return Err(FfError::UnsupportedFont {
                        font: FACES[base].0.into(),
                        detail: format!("no letter stands before “{c}”"),
                    })
                }
                None if bengali && covers(beng, c) => beng,
                None if neutral || covers(base, c) => base,
                None if self.installed_too => self.borrow(&text[at..], c, style).ok_or_else(|| {
                    let detail = format!("no font on this computer has “{c}”");
                    FfError::UnsupportedFont {
                        font: FACES[base].0.into(),
                        detail,
                    }
                })?,
                None => {
                    return Err(FfError::UnsupportedFont {
                        font: FACES[base].0.into(),
                        detail: format!("no bundled font contains “{c}”"),
                    })
                }
            };
            out.push((face, c));
        }
        Ok(out)
    }
    /// A face from this computer for a letter. Neighbours in the same script share one where a font has them all.
    fn borrow(&mut self, from: &str, c: char, style: Style) -> Option<usize> {
        if let Some(&f) = self.taken.iter().find(|f| self.has(**f, c)) {
            return Some(f);
        }
        let foreign = |c: &char| !c.is_ascii() && !c.is_whitespace() && !matches!(c, '\u{FE0E}' | '\u{FE0F}');
        let near: String = from.chars().take_while(foreign).take(40).collect();
        for text in [near, c.to_string()] {
            for (_, found) in covering(&text, style) {
                let i = self.install(found);
                if self.has(i, c) && self.usable(i) {
                    self.taken.push(i);
                    return Some(i);
                }
            }
        }
        None
    }
    /// Width in units of the font size.
    pub fn width(&mut self, text: &str, style: Style) -> Result<f64> {
        Ok(self.shape(text, style)?.iter().map(|g| g.advance).sum::<f64>() / 1000.0)
    }
    /// Highest and lowest point of the letters, in units of the font size.
    pub fn ink(&mut self, text: &str, style: Style) -> Result<(f64, f64)> {
        let glyphs = self.shape(text, style)?;
        let mut b = (f64::MIN, f64::MAX);
        for g in &glyphs {
            let (_, data, i) = self.face(g.face);
            let Ok(f) = ttf_parser::Face::parse(data, i) else {
                continue;
            };
            let Some(own) = self.used[&g.face].map.remapped_gids().nth(g.cid as usize) else {
                continue;
            };
            if let Some(r) = f.glyph_bounding_box(ttf_parser::GlyphId(own)) {
                let k = f.units_per_em() as f64;
                b = (
                    b.0.max(r.y_max as f64 / k + g.dy / 1000.0),
                    b.1.min(r.y_min as f64 / k + g.dy / 1000.0),
                );
            }
        }
        Ok(if b.0 > b.1 { b } else { (0.7, 0.0) })
    }

    /// The outline of a glyph that was shaped here, in thousandths of the font size with upwards counted
    /// positive. Each step has its letter from PDF and SVG: M, L, C or Z.
    pub fn outline(&self, face: usize, cid: u16) -> Vec<(char, [f64; 6])> {
        struct Steps {
            out: Vec<(char, [f64; 6])>,
            at: (f64, f64),
            k: f64,
        }
        impl Steps {
            fn put(&mut self, c: char, p: [f32; 6]) {
                self.out.push((c, p.map(|v| v as f64 * self.k)));
            }
        }
        impl ttf_parser::OutlineBuilder for Steps {
            fn move_to(&mut self, x: f32, y: f32) {
                self.at = (x as f64, y as f64);
                self.put('M', [x, y, 0.0, 0.0, 0.0, 0.0]);
            }
            fn line_to(&mut self, x: f32, y: f32) {
                self.at = (x as f64, y as f64);
                self.put('L', [x, y, 0.0, 0.0, 0.0, 0.0]);
            }
            fn quad_to(&mut self, a: f32, b: f32, x: f32, y: f32) {
                let on = |from: f64, c: f32| ((from + 2.0 * c as f64) / 3.0) as f32;
                let (c0, c1) = (on(self.at.0, a), on(self.at.1, b));
                let (c2, c3) = (on(x as f64, a), on(y as f64, b));
                self.at = (x as f64, y as f64);
                self.put('C', [c0, c1, c2, c3, x, y]);
            }
            fn curve_to(&mut self, a: f32, b: f32, c: f32, d: f32, x: f32, y: f32) {
                self.at = (x as f64, y as f64);
                self.put('C', [a, b, c, d, x, y]);
            }
            fn close(&mut self) {
                self.put('Z', [0.0; 6]);
            }
        }
        let (_, data, i) = self.face(face);
        let Ok(f) = ttf_parser::Face::parse(data, i) else {
            return vec![];
        };
        let own = self.used.get(&face).and_then(|u| {
            let cid = u.twins.iter().find(|t| t.0 == cid).map_or(cid, |t| t.1);
            u.map.remapped_gids().nth(cid as usize)
        });
        let mut s = Steps {
            out: vec![],
            at: (0.0, 0.0),
            k: 1000.0 / f.units_per_em() as f64,
        };
        if let Some(own) = own {
            f.outline_glyph(ttf_parser::GlyphId(own), &mut s);
        }
        s.out
    }

    pub fn natural(&self, g: &Glyph) -> f64 {
        self.used[&g.face]
            .widths
            .iter()
            .find(|w| w.0 == g.cid)
            .map_or(0.0, |w| w.1)
    }

    /// The font object, reserved now and filled in by [`Fonts::finish`].
    pub fn object(&mut self, doc: &mut Doc, face: usize) -> ObjectId {
        *self
            .used
            .entry(face)
            .or_default()
            .id
            .get_or_insert_with(|| doc.d.new_object_id())
    }

    pub fn finish(self, doc: &mut Doc) -> Result<()> {
        for (&face, u) in &self.used {
            let Some(id) = u.id else { continue };
            let (ps, data, index) = self.face(face);
            let f = ttf_parser::Face::parse(data, index).map_err(|_| FfError::damaged("font"))?;
            let k = 1000.0 / f.units_per_em() as f64;
            let sub = subsetter::subset(data, index, &u.map).map_err(|_| FfError::damaged("font subsetting"))?;
            // Outlines in PostScript form are stored as the bare table.
            let cff = ttf_parser::RawFace::parse(&sub, 0)
                .ok()
                .and_then(|r| r.table(ttf_parser::Tag::from_bytes(b"CFF ")).map(<[u8]>::to_vec));
            let post = cff.is_some();
            // Deterministic subset tag derived from the glyph count and face.
            let n = u.widths.len() * 31 + face;
            let tag: String = (0..6)
                .map(|i| (b'A' + ((n / 7usize.pow(i) + i as usize * 5) % 26) as u8) as char)
                .collect();
            let base = format!("{tag}+{ps}");
            let file = match cff {
                Some(t) => doc.add_stream(Dictionary::from_iter([("Subtype", name("CIDFontType0C"))]), t),
                None => {
                    let len = sub.len() as i64;
                    doc.add_stream(Dictionary::from_iter([("Length1", len.into())]), sub)
                }
            };
            let bb = f.global_bounding_box();
            let r = |v: i16| Object::Integer((v as f64 * k) as i64);
            let desc = doc.d.add_object(Dictionary::from_iter([
                ("Type", name("FontDescriptor")),
                ("FontName", name(&base)),
                (
                    "Flags",
                    (if ps.starts_with("LiberationMono") { 5 } else { 4i64 }).into(),
                ),
                (
                    "FontBBox",
                    Object::Array(vec![r(bb.x_min), r(bb.y_min), r(bb.x_max), r(bb.y_max)]),
                ),
                ("ItalicAngle", (f.italic_angle() as i64).into()),
                ("Ascent", r(f.ascender())),
                ("Descent", r(f.descender())),
                ("CapHeight", r(f.capital_height().unwrap_or(1400))),
                ("StemV", 80.into()),
                (if post { "FontFile3" } else { "FontFile2" }, file.into()),
            ]));
            let mut w = u.widths.clone();
            w.sort_by_key(|w| w.0);
            let w = w
                .into_iter()
                .flat_map(|(c, a)| [Object::Integer(c as i64), Object::Array(vec![Object::Real(a)])])
                .collect();
            let mut cid = Dictionary::from_iter([
                ("Type", name("Font")),
                ("Subtype", name(if post { "CIDFontType0" } else { "CIDFontType2" })),
                ("BaseFont", name(&base)),
                ("DW", 0.into()),
                ("W", Object::Array(w)),
                ("FontDescriptor", desc.into()),
                (
                    "CIDSystemInfo",
                    Object::Dictionary(Dictionary::from_iter([
                        ("Registry", Object::string_literal("Adobe")),
                        ("Ordering", Object::string_literal("Identity")),
                        ("Supplement", 0.into()),
                    ])),
                ),
            ]);
            if !post {
                let map = match u.twins.iter().map(|t| t.0).max() {
                    None => name("Identity"),
                    Some(last) => {
                        let mut to: Vec<u16> = (0..=last).collect();
                        for (code, cid) in &u.twins {
                            to[*code as usize] = *cid;
                        }
                        let to = to.iter().flat_map(|g| g.to_be_bytes()).collect();
                        doc.add_stream(Dictionary::new(), to).into()
                    }
                };
                cid.set("CIDToGIDMap", map);
            }
            let cid = doc.d.add_object(cid);
            // Without an entry, some programs show the bare code as a letter. Zero is left out.
            let entries = u
                .unicode
                .iter()
                .map(|e| (e.0, if e.1.is_empty() { "\0" } else { e.1.as_str() }));
            let uni = doc.add_stream(Dictionary::new(), unicode_map(entries.map(|(g, t)| (g as usize, t))));
            doc.d.objects.insert(
                id,
                Object::Dictionary(Dictionary::from_iter([
                    ("Type", name("Font")),
                    ("Subtype", name("Type0")),
                    ("BaseFont", name(&base)),
                    ("Encoding", name("Identity-H")),
                    ("DescendantFonts", Object::Array(vec![cid.into()])),
                    ("ToUnicode", uni.into()),
                ])),
            );
        }
        Ok(())
    }
}

/// Parts of a text that read in one direction, and whether they read from the right.
fn runs(t: &str, from_right: Option<bool>) -> Vec<(&str, bool)> {
    if from_right != Some(true) && !t.chars().any(crate::bidi::is_rtl) {
        return vec![(t, false)];
    }
    let at: Vec<(usize, &str)> = t.char_indices().map(|(i, c)| (i, &t[i..i + c.len_utf8()])).collect();
    let texts: Vec<&str> = at.iter().map(|a| a.1).collect();
    let rtl = from_right.unwrap_or_else(|| crate::bidi::reads_from_right([t].into_iter()));
    let against = crate::bidi::against(&texts, rtl);
    let mut out: Vec<(usize, usize, bool)> = vec![];
    for (k, (i, s)) in at.iter().enumerate() {
        let back = against[k] != rtl;
        match out.last_mut() {
            Some(l) if l.2 == back => l.1 = i + s.len(),
            _ => out.push((*i, i + s.len(), back)),
        }
    }
    out.into_iter().map(|(a, b, back)| (&t[a..b], back)).collect()
}

/// The table that turns two-byte codes back into characters.
pub(crate) fn unicode_map<'a>(entries: impl Iterator<Item = (usize, &'a str)>) -> Vec<u8> {
    let mut map = String::from("/CIDInit /ProcSet findresource begin\n12 dict begin\nbegincmap\n/CMapName /Adobe-Identity-UCS def\n/CMapType 2 def\n1 begincodespacerange\n<0000> <FFFF>\nendcodespacerange\n");
    let entries: Vec<_> = entries.collect();
    for c in entries.chunks(100) {
        map += &format!("{} beginbfchar\n", c.len());
        for (g, t) in c {
            map += &format!(
                "<{g:04X}> <{}>\n",
                t.encode_utf16().map(|u| format!("{u:04X}")).collect::<String>()
            );
        }
        map += "endbfchar\n";
    }
    map += "endcmap\nCMapName currentdict /CMap defineresource pop\nend\nend\n";
    map.into_bytes()
}

static SYSTEM: OnceLock<fontdb::Database> = OnceLock::new();
fn system() -> &'static fontdb::Database {
    SYSTEM.get_or_init(|| {
        let mut d = fontdb::Database::new();
        // Tests use only the bundled fonts, so results do not depend on the computer.
        if std::env::var_os("FF_NO_SYSTEM_FONTS").is_none() {
            d.load_system_fonts();
            // Workers have a private home, so the person's own font folders are passed in.
            for p in std::env::split_paths(&std::env::var_os("FF_FONTS").unwrap_or_default()) {
                d.load_fonts_dir(p);
            }
        }
        d
    })
}
/// Names of installed font families, for a list.
pub fn families() -> Vec<String> {
    let mut v: Vec<String> = system()
        .faces()
        .filter_map(|f| f.families.first().map(|n| n.0.clone()))
        .filter(|n| !n.starts_with('.'))
        .collect();
    v.sort_by_key(|n| n.to_lowercase());
    v.dedup();
    v
}
fn plain(n: &str) -> String {
    n.chars()
        .filter(|c| c.is_alphanumeric())
        .collect::<String>()
        .to_lowercase()
}
/// Family part of a document font name, without the words that describe a style.
pub fn family(n: &str) -> String {
    let mut s = plain(n);
    loop {
        let cut = [
            "bolditalicmt",
            "bolditalic",
            "boldoblique",
            "boldmt",
            "italicmt",
            "psmt",
            "semibold",
            "demibold",
            "bold",
            "italic",
            "oblique",
            "regular",
            "medium",
            "roman",
            "mt",
            "ps",
        ]
        .iter()
        .find_map(|x| s.strip_suffix(x).filter(|r| r.len() > 2));
        match cut {
            Some(r) => s = r.to_owned(),
            None => return s,
        }
    }
}
/// An installed font of the same family, weight and slant that holds all the characters and may be embedded.
pub fn installed(name: &str, bold: bool, italic: bool, text: &str) -> Option<Installed> {
    let (want, exact) = (family(name), plain(name));
    let fit = |f: &&fontdb::FaceInfo| {
        let upright = f.style == fontdb::Style::Normal;
        plain(&f.post_script_name) == exact && bold == (f.weight.0 >= 600) && italic != upright
            || f.families.iter().any(|x| plain(&x.0) == want || family(&x.0) == want)
                && bold == (f.weight.0 >= 600)
                && italic != upright
                && f.stretch == fontdb::Stretch::Normal
    };
    let mut c: Vec<_> = system().faces().filter(fit).collect();
    // The usual weights first: 400 for regular, 700 for bold.
    c.sort_by_key(|f| f.weight.0.abs_diff(if bold { 700 } else { 400 }));
    c.into_iter().find_map(|f| {
        system().with_face_data(f.id, |data, index| {
            let face = ttf_parser::Face::parse(data, index).ok()?;
            let whole = text
                .chars()
                .all(|c| c.is_whitespace() || face.glyph_index(c).is_some_and(|g| g.0 != 0));
            (whole && embeddable(&face)).then(|| Installed {
                name: f.post_script_name.clone(),
                data: Arc::new(data.to_vec()),
                index,
            })
        })?
    })
}

/// Families drawn to the same measurements as well-known ones that are seldom free to pass on.
const TWINS: [(&str, &[&str]); 9] = [
    ("calibri", &["Carlito"]),
    ("cambria", &["Caladea"]),
    ("georgia", &["Gelasio"]),
    ("arial", &["Liberation Sans", "Arimo"]),
    ("helvetica", &["Liberation Sans", "Nimbus Sans", "TeX Gyre Heros"]),
    ("timesnewroman", &["Liberation Serif", "Tinos"]),
    ("times", &["Liberation Serif", "Nimbus Roman", "TeX Gyre Termes"]),
    ("couriernew", &["Liberation Mono", "Cousine"]),
    ("segoeui", &["Selawik"]),
];
/// An installed font with the same measurements as the named one.
pub fn twin(name: &str, bold: bool, italic: bool, text: &str) -> Option<Installed> {
    let want = family(name);
    let list = TWINS.iter().find(|t| t.0 == want)?.1;
    list.iter().find_map(|n| installed(n, bold, italic, text))
}
/// Installed families that hold all the characters, the most similar first, each with its best face.
pub fn covering(text: &str, st: Style) -> Vec<(String, Installed)> {
    type Found = Vec<(String, fontdb::ID)>;
    static KNOWN: Mutex<Vec<(String, Found)>> = Mutex::new(vec![]);
    let mut need: Vec<char> = text.chars().filter(|c| !c.is_whitespace() && !c.is_control()).collect();
    need.sort_unstable();
    need.dedup();
    let key = format!("{st:?}{}", need.iter().collect::<String>());
    let load = |id: fontdb::ID| {
        system().with_face_data(id, |data, index| Installed {
            name: system()
                .face(id)
                .map(|f| f.post_script_name.clone())
                .unwrap_or_default(),
            data: Arc::new(data.to_vec()),
            index,
        })
    };
    let mut known = KNOWN.lock().unwrap_or_else(|e| e.into_inner());
    if known.iter().all(|k| k.0 != key) {
        let rank = |f: &fontdb::FaceInfo| {
            let n = f.families.first().map_or("", |n| &n.0).to_lowercase();
            let is = |k: &[&str]| k.iter().any(|k| n.contains(k));
            let serif = is(&[
                "serif", "times", "roman", "naskh", "georgia", "garamond", "book", "mincho", "song",
            ]) && !is(&["sans"]);
            let odd = is(&[
                "emoji",
                "symbol",
                "last resort",
                "condensed",
                "display",
                "black",
                "light",
                "nastaliq",
            ]);
            (
                odd,
                f.monospaced != st.mono,
                serif != st.serif,
                (f.weight.0 >= 600) != st.bold,
                (f.style != fontdb::Style::Normal) != st.italic,
                f.weight.0.abs_diff(if st.bold { 700 } else { 400 }),
                !is(&["noto", "arial", "dejavu", "segoe", "helvetica"]),
                n,
            )
        };
        let mut faces: Vec<_> = system()
            .faces()
            .filter(|f| f.stretch == fontdb::Stretch::Normal)
            .collect();
        faces.sort_by_cached_key(|f| rank(f));
        let mut found: Found = vec![];
        for f in faces {
            let Some(n) = f.families.first().map(|n| n.0.clone()) else {
                continue;
            };
            if n.starts_with('.') || found.iter().any(|x| x.0 == n) {
                continue;
            }
            let fits = system().with_face_data(f.id, |data, index| {
                ttf_parser::Face::parse(data, index).is_ok_and(|face| {
                    embeddable(&face) && need.iter().all(|c| face.glyph_index(*c).is_some_and(|g| g.0 != 0))
                })
            });
            if fits == Some(true) {
                found.push((n, f.id));
                if found.len() == 6 {
                    break;
                }
            }
        }
        if known.len() > 40 {
            known.remove(0);
        }
        known.push((key.clone(), found));
    }
    let found = known
        .iter()
        .find(|k| k.0 == key)
        .map(|k| k.1.clone())
        .unwrap_or_default();
    drop(known);
    found.into_iter().filter_map(|(n, id)| Some((n, load(id)?))).collect()
}
/// Whether a font's own terms and format allow a subset inside a document.
fn embeddable(face: &ttf_parser::Face) -> bool {
    face.permissions() != Some(ttf_parser::Permissions::Restricted)
        && (face.tables().os2.is_none() || face.is_subsetting_allowed())
        && !face.is_variable()
}
/// Checks a font file somebody wants to add, and gives the families in it.
pub fn check_file(data: &[u8]) -> Result<Vec<String>> {
    let mut d = fontdb::Database::new();
    d.load_font_data(data.to_vec());
    let bad = |detail: &str| FfError::UnsupportedFont {
        font: "This file".into(),
        detail: detail.into(),
    };
    if d.is_empty() {
        return Err(bad("is not a TrueType or OpenType font"));
    }
    let n = ttf_parser::fonts_in_collection(data).unwrap_or(1).min(64);
    let faces: Vec<_> = (0..n).filter_map(|i| ttf_parser::Face::parse(data, i).ok()).collect();
    if faces.iter().all(|f| f.is_variable()) {
        return Err(bad("is a variable font. Add one of its fixed styles instead"));
    }
    if !faces.iter().any(embeddable) {
        return Err(bad("does not allow being placed inside documents"));
    }
    let mut v: Vec<String> = d
        .faces()
        .filter_map(|f| f.families.first().map(|n| n.0.clone()))
        .collect();
    v.sort();
    v.dedup();
    Ok(v)
}

/// Whether an embedded font program really has an outline for a code. None when that can't be told.
pub fn draws(doc: &Doc, font: &Dictionary, code: u32, ch: char, wide: bool) -> Option<bool> {
    let holder = if wide {
        let a = doc.key(font, "DescendantFonts")?.as_array().ok()?;
        doc.get(a.first()?).as_dict().ok()?
    } else {
        font
    };
    let desc = doc.sub(holder, "FontDescriptor")?;
    let program = |k: &str| {
        let s = doc.key(desc, k)?.as_stream().ok()?;
        doc.stream_data(s).ok()
    };
    if let Some(b) = program("FontFile2") {
        let f = ttf_parser::Face::parse(&b, 0).ok()?;
        let g = if wide {
            match doc.key(holder, "CIDToGIDMap") {
                None => code as u16,
                Some(Object::Name(n)) if n == b"Identity" => code as u16,
                Some(o) => {
                    let m = doc.stream_data(o.as_stream().ok()?).ok()?;
                    let at = code as usize * 2;
                    u16::from_be_bytes([*m.get(at)?, *m.get(at + 1)?])
                }
            }
        } else {
            let t = f.tables().cmap?;
            // Symbolic subsets map codes directly or in the private range; others map characters.
            t.subtables.into_iter().find_map(|t| {
                [ch as u32, 0xF000 + code, code]
                    .iter()
                    .find_map(|c| t.glyph_index(*c))
                    .map(|g| g.0)
            })?
        };
        return Some(g != 0 && f.glyph_bounding_box(ttf_parser::GlyphId(g)).is_some());
    }
    let b = program("FontFile3")?;
    if wide {
        return None;
    }
    let t = ttf_parser::cff::Table::parse(&b)?;
    let name = match ch {
        'a'..='z' | 'A'..='Z' => ch.to_string(),
        '0'..='9' => [
            "zero", "one", "two", "three", "four", "five", "six", "seven", "eight", "nine",
        ][ch as usize - '0' as usize]
            .to_owned(),
        _ => return None,
    };
    Some(t.glyph_index_by_name(&name).is_some())
}

/// What a list of exceptions says, written over an encoding that an archive may name. Where the list has no base of
/// its own the standard one is meant, whose punctuation and accents sit elsewhere.
fn listed(doc: &Doc, e: &Dictionary) -> Option<Object> {
    let base = doc.key(e, "BaseEncoding").and_then(|n| n.as_name().ok());
    if base == Some(b"MacExpertEncoding") {
        return None;
    }
    let mut to: std::collections::BTreeMap<u8, &[u8]> = Default::default();
    if base.is_none() {
        to.extend(STANDARD.iter().map(|(c, n)| (*c, n.as_bytes())));
    }
    let mut code = 0u8;
    let list = doc.key(e, "Differences").and_then(|a| a.as_array().ok());
    for o in list.into_iter().flatten() {
        match doc.get(o) {
            Object::Integer(c) => code = u8::try_from(*c).ok()?,
            Object::Name(n) => {
                // A code that stands for no glyph is one the text does not use.
                if n != b".notdef" {
                    to.insert(code, n);
                }
                code = code.wrapping_add(1);
            }
            _ => return None,
        }
    }
    let base = Object::Name(base.unwrap_or(b"WinAnsiEncoding").to_vec());
    if to.is_empty() {
        return Some(base);
    }
    let differences = to
        .into_iter()
        .flat_map(|(c, n)| [Object::Integer(c.into()), Object::Name(n.to_vec())])
        .collect();
    Some(Object::Dictionary(Dictionary::from_iter([
        ("Type", name("Encoding")),
        ("BaseEncoding", base),
        ("Differences", Object::Array(differences)),
    ])))
}

/// The codes of the standard Latin encoding that mean something else in the Windows one.
const STANDARD: [(u8, &str); 48] = [
    (39, "quoteright"),
    (96, "quoteleft"),
    (164, "fraction"),
    (166, "florin"),
    (168, "currency"),
    (169, "quotesingle"),
    (170, "quotedblleft"),
    (172, "guilsinglleft"),
    (173, "guilsinglright"),
    (174, "fi"),
    (175, "fl"),
    (177, "endash"),
    (178, "dagger"),
    (179, "daggerdbl"),
    (180, "periodcentered"),
    (182, "paragraph"),
    (183, "bullet"),
    (184, "quotesinglbase"),
    (185, "quotedblbase"),
    (186, "quotedblright"),
    (188, "ellipsis"),
    (189, "perthousand"),
    (193, "grave"),
    (194, "acute"),
    (195, "circumflex"),
    (196, "tilde"),
    (197, "macron"),
    (198, "breve"),
    (199, "dotaccent"),
    (200, "dieresis"),
    (202, "ring"),
    (203, "cedilla"),
    (205, "hungarumlaut"),
    (206, "ogonek"),
    (207, "caron"),
    (208, "emdash"),
    (225, "AE"),
    (227, "ordfeminine"),
    (232, "Lslash"),
    (233, "Oslash"),
    (234, "OE"),
    (235, "ordmasculine"),
    (241, "ae"),
    (245, "dotlessi"),
    (248, "lslash"),
    (249, "oslash"),
    (250, "oe"),
    (251, "germandbls"),
];

/// Embeds a complete face under an existing simple font whose file is missing. The Latin faces share the
/// standard fonts' measurements, so nothing on the page moves.
pub fn embed_standard(doc: &mut Doc, font: ObjectId) -> Result<()> {
    let d = doc.dict(font)?.clone();
    let base = doc
        .key(&d, "BaseFont")
        .and_then(|n| n.as_name().ok())
        .map(|n| String::from_utf8_lossy(n).into_owned())
        .unwrap_or_default();
    let plain = base.to_ascii_lowercase().replace([' ', '-', ','], "");
    let known = ["helvetica", "arial", "times", "courier"]
        .iter()
        .any(|k| plain.starts_with(k))
        && !["narrow", "black", "rounded", "unicode"]
            .iter()
            .any(|k| plain.contains(k));
    let missing = || FfError::UnsupportedFont {
        font: base.clone(),
        detail: "it is not included in the file and no matching font is available".into(),
    };
    if !known {
        return Err(missing());
    }
    let face = Style::like(&base).face();
    let (ps, data) = FACES[face];
    let f = ttf_parser::Face::parse(data, 0).map_err(|_| FfError::damaged("bundled font"))?;
    let k = 1000.0 / f.units_per_em() as f64;
    // Only encodings named from the Latin lists map to the replacement without guesswork.
    let enc = match doc.key(&d, "Encoding") {
        Some(Object::Name(n)) if n == b"WinAnsiEncoding" || n == b"MacRomanEncoding" => Object::Name(n.clone()),
        None => name("WinAnsiEncoding"),
        Some(Object::Dictionary(e)) => listed(doc, e).ok_or_else(missing)?,
        _ => return Err(missing()),
    };
    let probe = Dictionary::from_iter([
        ("Type", name("Font")),
        ("Subtype", name("TrueType")),
        ("Encoding", enc.clone()),
    ]);
    let table = probe.get_font_encoding(&doc.d).map_err(|_| missing())?;
    let mut widths = vec![];
    for c in 0..=255u8 {
        let g = table
            .bytes_to_string(&[c])
            .ok()
            .and_then(|s| s.chars().next())
            .and_then(|ch| f.glyph_index(ch));
        widths.push(Object::Integer(
            (g.and_then(|g| f.glyph_hor_advance(g)).unwrap_or(0) as f64 * k).round() as i64,
        ));
    }
    let file = doc.add_stream(
        Dictionary::from_iter([("Length1", (data.len() as i64).into())]),
        data.to_vec(),
    );
    let bb = f.global_bounding_box();
    let r = |v: i16| Object::Integer((v as f64 * k) as i64);
    let desc = doc.d.add_object(Dictionary::from_iter([
        ("Type", name("FontDescriptor")),
        ("FontName", name(ps)),
        (
            "Flags",
            (if ps.starts_with("LiberationMono") { 33 } else { 32i64 }).into(),
        ),
        (
            "FontBBox",
            Object::Array(vec![r(bb.x_min), r(bb.y_min), r(bb.x_max), r(bb.y_max)]),
        ),
        ("ItalicAngle", (f.italic_angle() as i64).into()),
        ("Ascent", r(f.ascender())),
        ("Descent", r(f.descender())),
        ("CapHeight", r(f.capital_height().unwrap_or(1400))),
        ("StemV", 80.into()),
        ("FontFile2", file.into()),
    ]));
    let t = doc.dict_mut(font)?;
    for (k, v) in [
        ("Subtype", name("TrueType")),
        ("BaseFont", name(ps)),
        ("Encoding", enc),
        ("FirstChar", 0.into()),
        ("LastChar", 255.into()),
        ("Widths", Object::Array(widths)),
        ("FontDescriptor", desc.into()),
    ] {
        t.set(k, v);
    }
    doc.warn(
        "font-substituted",
        format!("{base} was missing and {ps} was embedded in its place"),
    );
    Ok(())
}
