//! Rewrites a paragraph: new words, looks and widths, with the document's own fonts wherever possible.
use crate::{
    bidi,
    block::{self, em, joins_without_space, turn, Block, Row, Rule},
    doc::Doc,
    edit::{apply, Patch},
    font::{self, Fonts, Style as Face},
    geom::{Matrix, PageGeo},
    render::union,
    walk::{self, Contents, Font},
};
use ff_core::{
    Area, Carried, FfError, MissingFont, NextPage, Result, Script, TextAlign, TextDraft, TextFit, TextLine, TextStyle,
};
use lopdf::{content::Operation, Dictionary, Object, ObjectId};
use std::{collections::HashMap, rc::Rc};

pub struct Request<'a> {
    pub page: usize,
    pub block: usize,
    pub linked: &'a [usize],
    pub old: &'a str,
    pub text: &'a str,
    pub styles: &'a [TextStyle],
    pub align: Option<TextAlign>,
    pub leading: Option<f32>,
    pub area: Option<Area>,
    pub substitute: bool,
    pub push: bool,
    pub fit: TextFit,
    /// Where lines without room on this page go.
    pub next: Option<&'a NextPage>,
}

impl<'a> Request<'a> {
    pub fn of(op: &'a ff_core::Operation) -> Option<Self> {
        let ff_core::Operation::EditText {
            page,
            block,
            linked,
            old,
            text,
            styles,
            align,
            leading,
            area,
            allow_substitute,
            push,
            fit,
            next,
        } = op
        else {
            return None;
        };
        Some(Self {
            page: *page,
            block: *block,
            linked,
            old,
            text,
            styles,
            align: *align,
            leading: *leading,
            area: *area,
            substitute: *allow_substitute,
            push: *push,
            fit: *fit,
            next: next.as_ref(),
        })
    }
}

/// How a character looks: that of an existing one, with changes on top.
#[derive(Clone, PartialEq, Debug)]
struct Look {
    show: usize,
    family: Option<String>,
    bold: Option<bool>,
    italic: Option<bool>,
    size: Option<f64>,
    colour: Option<String>,
    under: Option<Rule>,
    strike: Option<Rule>,
    /// Distances between letters and words along the line, in the turned frame.
    spacing: Option<f64>,
    words: Option<f64>,
    /// Width of the letters as a factor.
    stretch: Option<f64>,
    /// Height above the baseline, in the turned frame.
    rise: Option<f64>,
}
impl Look {
    fn of(b: &Block, at: (usize, usize)) -> Self {
        let i = &b.rows[at.0].items[at.1];
        Self {
            show: i.show,
            family: None,
            bold: None,
            italic: None,
            size: None,
            colour: None,
            under: i.under,
            strike: i.strike,
            spacing: None,
            words: None,
            stretch: None,
            rise: None,
        }
    }
    fn new_font(&self) -> bool {
        self.family.is_some() || self.bold.is_some() || self.italic.is_some()
    }
}
/// A character being laid out.
#[derive(Clone)]
struct Cell {
    text: String,
    look: usize,
    /// Row and position in the original.
    from: Option<(usize, usize)>,
    face: Option<Source>,
    /// First character in the new text.
    at: usize,
    /// Code of the shape a joined letter needs, when the document already uses it.
    code: Option<u32>,
    /// The original font has no code for this shape.
    unshaped: bool,
    /// Set for a bracket where text reads from the right: whether its mirror image stands in `text`.
    turned: Option<bool>,
    /// The words come from a tag, so they must be written as the description again.
    said: bool,
}
/// Where the glyphs of a cell come from.
#[derive(Clone)]
enum Source {
    Own,
    Document(ObjectId, Rc<Font>),
    Face(usize),
}
impl Source {
    fn same(&self, o: &Source) -> bool {
        match (self, o) {
            (Source::Own, Source::Own) => true,
            (Source::Document(a, _), Source::Document(b, _)) => a == b,
            (Source::Face(a), Source::Face(b)) => a == b,
            _ => false,
        }
    }
}
#[derive(Clone)]
struct Glyph {
    text: String,
    look: usize,
    from: Option<(usize, usize)>,
    ink: Ink,
    /// Advance in the turned frame.
    advance: f64,
    /// First character in the new text.
    at: usize,
    /// Like [`Cell::turned`].
    turned: Option<bool>,
    /// Glyphs that share a description form one group.
    group: Option<usize>,
    /// A hyphen taken out of sight, kept only to break at.
    invisible: bool,
}
#[derive(Clone)]
enum Ink {
    None,
    Code {
        font: Option<(ObjectId, Rc<Font>)>,
        code: u32,
    },
    Shaped {
        face: usize,
        cid: u16,
        dx: f64,
        dy: f64,
        natural: f64,
    },
}
impl Glyph {
    fn space(&self) -> bool {
        self.text.chars().all(char::is_whitespace) && self.text != "\n" && !self.text.is_empty()
    }
    /// A hyphen or break that was taken out of sight, not a glyph of a joined letter.
    fn hidden(&self) -> bool {
        self.invisible
    }
}
struct Line {
    glyphs: std::ops::Range<usize>,
    /// Set when the original row can stay exactly as it is.
    kept: Option<usize>,
    y: f64,
    x: Vec<f64>,
    /// Left edges on the page, which differ from `x` in lines that are not simply read from the left.
    real: Vec<f64>,
    against: Vec<bool>,
    size: f64,
    /// How wide the line may be.
    room: f64,
}

fn stale() -> FfError {
    FfError::edit("the page changed since it was selected")
}

/// Old character positions that survive, as `(old, new)` pairs, by comparing words.
fn matching(a: &[char], b: &[char]) -> Vec<(usize, usize)> {
    let pre = a.iter().zip(b).take_while(|(x, y)| x == y).count();
    let post = a[pre..]
        .iter()
        .rev()
        .zip(b[pre..].iter().rev())
        .take_while(|(x, y)| x == y)
        .count();
    let mut out: Vec<(usize, usize)> = (0..pre).map(|i| (i, i)).collect();
    let words = |s: &[char], base: usize| {
        let mut v: Vec<(usize, usize)> = vec![];
        for (i, c) in s.iter().enumerate() {
            match v.last_mut() {
                Some(l) if c.is_alphanumeric() && s[i - 1].is_alphanumeric() => l.1 = base + i + 1,
                _ => v.push((base + i, base + i + 1)),
            }
        }
        v
    };
    let (ma, mb) = (&a[pre..a.len() - post], &b[pre..b.len() - post]);
    let (wa, wb) = (words(ma, pre), words(mb, pre));
    if !wa.is_empty() && !wb.is_empty() && wa.len() * wb.len() < 4_000_000 {
        let (n, m) = (wa.len(), wb.len());
        let eq = |i: usize, j: usize| a[wa[i].0..wa[i].1] == b[wb[j].0..wb[j].1];
        let mut t = vec![0u32; (n + 1) * (m + 1)];
        for i in (0..n).rev() {
            for j in (0..m).rev() {
                t[i * (m + 1) + j] = if eq(i, j) {
                    t[(i + 1) * (m + 1) + j + 1] + 1
                } else {
                    t[(i + 1) * (m + 1) + j].max(t[i * (m + 1) + j + 1])
                };
            }
        }
        let (mut i, mut j) = (0, 0);
        while i < n && j < m {
            if eq(i, j) {
                out.extend((wa[i].0..wa[i].1).zip(wb[j].0..wb[j].1));
                i += 1;
                j += 1;
            } else if t[(i + 1) * (m + 1) + j] >= t[i * (m + 1) + j + 1] {
                i += 1;
            } else {
                j += 1;
            }
        }
    }
    out.extend((0..post).rev().map(|k| (a.len() - 1 - k, b.len() - 1 - k)));
    out
}

struct Editor<'a> {
    c: &'a Contents,
    b: &'a Block,
    looks: Vec<Look>,
    fonts: Fonts,
    known: Option<Vec<(ObjectId, Rc<Font>)>>,
    faces: HashMap<(String, bool, bool, String), Option<usize>>,
    /// Fonts that had to be replaced by a similar one.
    similar: Vec<MissingFont>,
    /// Factor and spacing that make long text fit.
    shrink: f64,
    tighten: f64,
    /// Even extra distance between the letters of each row, in units of the size.
    tracks: Vec<f64>,
    last: std::cell::Cell<usize>,
    /// The page the text comes from while it is painted on another one, which has its own names for fonts and colours.
    away: Option<ObjectId>,
}

impl Editor<'_> {
    fn look(&mut self, l: Look) -> usize {
        self.looks.iter().position(|x| *x == l).unwrap_or_else(|| {
            self.looks.push(l);
            self.looks.len() - 1
        })
    }
    /// Whether two looks set letters the same way, whichever operators they were taken from. Letters that join
    /// have to be shaped together even where the file painted each on its own.
    fn alike(&self, a: usize, b: usize) -> bool {
        if a == b {
            return true;
        }
        let (x, y) = (&self.looks[a], &self.looks[b]);
        let (s, t) = (&self.c.shows[x.show], &self.c.shows[y.show]);
        let line = |r: Option<Rule>| r.map(|r| (r.y, r.thick));
        let plain = |l: &Look| Look {
            show: 0,
            under: None,
            strike: None,
            ..l.clone()
        };
        plain(x) == plain(y)
            && line(x.under) == line(y.under)
            && line(x.strike) == line(y.strike)
            && s.font.id == t.font.id
            && s.font.name == t.font.name
            && s.matrix.0[..4] == t.matrix.0[..4]
            && s.at.fill == t.at.fill
            && [s.size, s.stretch, s.char_space, s.rise] == [t.size, t.stretch, t.char_space, t.rise]
            && s.mode == t.mode
    }
    /// Horizontal scale from text space to the turned frame.
    fn ux(&self, l: &Look) -> f64 {
        let m = self.c.shows[l.show].matrix.0;
        m[0].hypot(m[1])
    }
    fn uy(&self, l: &Look) -> f64 {
        let m = self.c.shows[l.show].matrix.0;
        m[2].hypot(m[3])
    }
    /// Font size in text space.
    fn size(&self, l: &Look) -> f64 {
        l.size.unwrap_or(self.c.shows[l.show].size) * self.shrink
    }
    fn stretch(&self, l: &Look) -> f64 {
        l.stretch.unwrap_or(self.c.shows[l.show].stretch)
    }
    /// Distance between letters in text space, which grows with the letters.
    fn spacing(&self, l: &Look) -> f64 {
        let s = &self.c.shows[l.show];
        let v = match l.spacing {
            Some(v) => v / (self.ux(l) * self.stretch(l)),
            None => s.char_space * self.size(l) / s.size,
        };
        v - self.tighten * self.size(l)
    }
    /// The code this page uses for a space in a font. Other codes may draw something.
    fn blank(&self, f: &Font) -> Option<u32> {
        let mine = |s: &&walk::Show| s.font.id == f.id && s.font.name == f.name;
        let seen = |g: &walk::Glyph| (g.text == " " || g.text == "\u{A0}") && f.width(g.code) > 1.0;
        self.c
            .shows
            .iter()
            .filter(mine)
            .find_map(|s| s.glyphs.iter().find(|g| seen(g)).map(|g| g.code))
    }
    /// Width of a space in 1/1000 of the size, from what the paragraph does when its font has none.
    fn space(&self, f: &Font) -> f64 {
        if let Some(k) = self.blank(f) {
            return f.width(k);
        }
        let mut v: Vec<f64> = self
            .b
            .rows
            .iter()
            .flat_map(|r| {
                r.items
                    .iter()
                    .filter(|i| i.code.is_none())
                    .map(|i| i.advance / r.size * 1000.0)
            })
            .filter(|w| *w < 600.0)
            .collect();
        v.sort_by(f64::total_cmp);
        let plain = f.encode(' ').map(|k| f.width(k)).filter(|w| *w > 1.0).unwrap_or(250.0);
        v.get(v.len() / 2).copied().unwrap_or(plain)
    }
    fn em(&self, l: &Look) -> f64 {
        self.size(l) * self.uy(l)
    }
    /// Offset from the row's baseline, for raised and lowered text.
    fn lift(&self, l: &Look) -> f64 {
        if let Some(v) = l.rise {
            return v * self.shrink;
        }
        let s = &self.c.shows[l.show];
        let row = self.b.rows.iter().find(|r| r.items.iter().any(|i| i.show == l.show));
        let m = s.matrix.0;
        let y = turn(-self.b.angle).apply(m[4], m[5]).1 + s.rise * self.uy(l);
        let d = row.map_or(0.0, |r| y - r.y);
        let old = em(s);
        d * if old.abs() > 1e-9 { self.em(l) / old } else { 1.0 }
    }
    fn wanted(&self, l: &Look) -> (String, bool, bool) {
        let f = &self.c.shows[l.show].font;
        (
            l.family.clone().unwrap_or_else(|| f.name.clone()),
            l.bold.unwrap_or(f.style.bold),
            l.italic.unwrap_or(f.style.italic),
        )
    }

    /// Whether a code that this page never used really draws something.
    fn proven(&self, doc: &Doc, id: Option<ObjectId>, f: &Font, code: u32, ch: char) -> bool {
        if ch.is_whitespace() {
            return true;
        }
        if self
            .c
            .shows
            .iter()
            .any(|s| s.font.id == f.id && s.font.name == f.name && s.glyphs.iter().any(|g| g.code == code))
        {
            return true;
        }
        id.and_then(|i| doc.dict(i).ok())
            .is_none_or(|d| font::draws(doc, d, code, ch, f.is_wide()) != Some(false))
    }
    fn own(&self, doc: &Doc, l: &Look, ch: char) -> bool {
        let f = &self.c.shows[l.show].font;
        f.encode(ch).is_some_and(|k| self.proven(doc, f.id, f, k, ch))
    }

    /// The same font, or the asked-for weight of it, from elsewhere in the document or from this computer.
    fn exact(&mut self, doc: &Doc, l: &Look, text: &str, joined: bool) -> Option<Source> {
        let (name, bold, italic) = self.wanted(l);
        let fam = font::family(&name);
        if self.known.is_none() {
            let v = doc
                .d
                .objects
                .iter()
                .filter_map(|(id, o)| {
                    let d = o.as_dict().ok()?;
                    let font = doc.key(d, "Type").and_then(|t| t.as_name().ok()) == Some(b"Font");
                    if !font || !d.has(b"BaseFont") || d.has(b"CIDSystemInfo") {
                        return None;
                    }
                    let mut f = Font::load(doc, d);
                    f.id = Some(*id);
                    f.blocked.is_empty().then(|| (*id, Rc::new(f)))
                })
                .collect();
            self.known = Some(v);
        }
        let known = self.known.take().unwrap_or_default();
        let hit = known
            .iter()
            // Which code holds which shape of a joined letter is not known for text elsewhere.
            .filter(|_| !joined)
            .find(|(id, f)| {
                font::family(&f.name) == fam
                    && f.style.bold == bold
                    && f.style.italic == italic
                    && text.chars().all(|ch| {
                        f.encode(ch).is_some_and(|k| self.proven(doc, Some(*id), f, k, ch)) || ch.is_whitespace()
                    })
            })
            .map(|(id, f)| Source::Document(*id, f.clone()));
        self.known = Some(known);
        if hit.is_some() {
            return hit;
        }
        let key = (name.clone(), bold, italic, text.to_owned());
        if let Some(f) = self.faces.get(&key) {
            return f.map(Source::Face);
        }
        // The application carries some of the very fonts documents are set in.
        let own = || {
            let faces = self
                .fonts
                .faces(
                    text,
                    Face {
                        bold,
                        italic,
                        ..Face::like(&name)
                    },
                )
                .ok()?;
            let f = *faces.first()?;
            (faces.iter().all(|x| *x == f) && font::family(&self.fonts.name(f)) == fam).then_some(f)
        };
        let f = match own() {
            Some(f) => Some(f),
            None => font::installed(&name, bold, italic, text).map(|f| self.fonts.install(f)),
        };
        self.faces.insert(key, f);
        f.map(Source::Face)
    }

    /// Chooses a font for every cell that cannot simply keep its glyph.
    fn choose(&mut self, doc: &Doc, cells: &mut [Cell], substitute: bool) -> Result<()> {
        let mut i = 0;
        while i < cells.len() {
            if cells[i].text.chars().all(char::is_whitespace) {
                i += 1;
                continue;
            }
            // One word in one look.
            let mut j = i;
            while j < cells.len()
                && self.alike(cells[j].look, cells[i].look)
                && !cells[j].text.chars().all(char::is_whitespace)
            {
                j += 1;
            }
            let l = self.looks[cells[i].look].clone();
            let mut need: Vec<usize> = (i..j)
                .filter(|&k| {
                    let c = &cells[k];
                    l.new_font()
                        || c.unshaped
                        || c.from.is_none() && c.code.is_none() && !c.text.chars().all(|ch| self.own(doc, &l, ch))
                })
                .collect();
            // Letters that join have to come from one font.
            let joined = need
                .iter()
                .any(|k| bidi::is_joining(&cells[*k].text) || cells[*k].text.chars().any(bidi::is_mark));
            if joined {
                need = (i..j).collect();
            }
            for c in cells[i..j].iter_mut() {
                c.face = Some(Source::Own);
            }
            if !need.is_empty() {
                let text: String = need.iter().map(|&k| cells[k].text.as_str()).collect();
                if let Some(s) = self.exact(doc, &l, &text, joined) {
                    for k in need {
                        cells[k].face = Some(s.clone());
                    }
                } else {
                    let name = l
                        .family
                        .clone()
                        .unwrap_or_else(|| self.c.shows[l.show].font.name.clone());
                    if !substitute {
                        return Err(FfError::UnsupportedFont {
                            font: name,
                            detail: format!("missing “{text}”"),
                        });
                    }
                    // Whole words change, so two typefaces never meet inside one.
                    let (_, bold, italic) = self.wanted(&l);
                    let base = match &l.family {
                        Some(f) => Face::like(f),
                        None => self.c.shows[l.show].font.style,
                    };
                    let st = Face { bold, italic, ..base };
                    let word: String = cells[i..j].iter().map(|c| c.text.as_str()).collect();
                    // A font with the same measurements, the bundled faces, then whatever this computer has.
                    let others = font::covering(&text, st);
                    let offers: Vec<String> = others.iter().map(|o| o.0.clone()).collect();
                    let mut whole = true;
                    let faces = match font::twin(&name, bold, italic, &word) {
                        Some(f) => vec![self.fonts.install(f)],
                        None => match self.fonts.faces(&word, st) {
                            Ok(f) => f,
                            // Fails here, before anything is changed, when no font has a character.
                            Err(e) => {
                                let all = font::covering(&word, st).into_iter().next();
                                whole = all.is_some();
                                let Some(o) = all.or(others.into_iter().next()) else {
                                    return Err(e);
                                };
                                vec![self.fonts.install(o.1)]
                            }
                        },
                    };
                    let used = self.fonts.name(faces[0]);
                    let mut at = 0;
                    for (k, c) in cells.iter_mut().enumerate().take(j).skip(i) {
                        // A font with only the missing characters leaves the rest of the word alone.
                        if !whole && !need.contains(&k) {
                            continue;
                        }
                        c.face = Some(Source::Face(faces[at.min(faces.len() - 1)]));
                        at += c.text.chars().count();
                    }
                    let known = plain_match(&name, st);
                    match self.similar.iter_mut().find(|m| m.font == name) {
                        Some(m) => {
                            for c in text.chars() {
                                if !m.text.contains(c) {
                                    m.text.push(c);
                                }
                            }
                        }
                        None if !known => self.similar.push(MissingFont {
                            font: name,
                            text,
                            used,
                            offers,
                        }),
                        None => {}
                    }
                }
            }
            i = j;
        }
        Ok(())
    }

    /// `even` gives spaces their plain width, for lines whose spaces are stretched to fit.
    fn glyphs(&mut self, cells: &[Cell], even: bool) -> Result<Vec<Glyph>> {
        let mut out: Vec<Glyph> = vec![];
        let mut group_id = 0usize;
        let mut i = 0;
        while i < cells.len() {
            let c = &cells[i];
            let l = self.looks[c.look].clone();
            let s = &self.c.shows[l.show];
            let (size, th, ux) = (self.size(&l), self.stretch(&l), self.ux(&l));
            let tc = self.spacing(&l);
            let wide = |w: f64| ((w / 1000.0 * size + tc) * th * ux).max(0.0);
            let mut put = |text: String, ink: Ink, advance: f64| {
                out.push(Glyph {
                    text,
                    look: c.look,
                    from: c.from,
                    ink,
                    advance,
                    at: 0,
                    turned: c.turned,
                    group: None,
                    invisible: false,
                });
            };
            if c.text == "\n" {
                put("\n".into(), Ink::None, 0.0);
                i += 1;
                continue;
            }
            if c.text.chars().all(char::is_whitespace) {
                let code = self.blank(&s.font).filter(|_| !l.new_font());
                let mut w = self.space(&s.font) / 1000.0 * size + tc;
                if let Some(v) = l.words {
                    w += v / (ux * th);
                } else if !s.font.is_wide() && code == Some(32) {
                    w += s.word_space * size / s.size;
                }
                // Changed spacing replaces what the original did.
                let even = even || l.words.is_some() || l.spacing.is_some() || self.tighten > 0.0;
                // The distance the original leaves here, whether by a space, a tab or a move of the pen.
                let gap = c.from.filter(|_| !even).and_then(|(r, k)| {
                    let (i, next) = (&self.b.rows[r].items[k], self.b.rows[r].items.get(k + 1)?);
                    let was = &self.c.shows[i.show];
                    Some((next.x - i.x) * size / was.size * th / was.stretch)
                });
                put(
                    " ".into(),
                    code.map_or(Ink::None, |code| Ink::Code { font: None, code }),
                    gap.unwrap_or(w * th * ux).max(0.0),
                );
                i += 1;
                continue;
            }
            match c.face.clone().unwrap_or(Source::Own) {
                Source::Own => {
                    let kept = c.from.map(|(r, k)| &self.b.rows[r].items[k]);
                    match c.code.or(kept.and_then(|k| k.code)) {
                        Some(code) => {
                            put(c.text.clone(), Ink::Code { font: None, code }, wide(s.font.width(code)));
                            let group = if c.said && !c.text.is_empty() {
                                let id = group_id;
                                group_id += 1;
                                if let Some(g) = out.last_mut() {
                                    g.group = Some(id);
                                }
                                Some(id)
                            } else {
                                None
                            };
                            // The other glyphs of a joined cluster stand at the same place in the text.
                            if let (Some((r, k)), Some(item)) = (c.from, kept) {
                                if item.text == c.text {
                                    for (k, next) in self.b.rows[r].items.iter().enumerate().skip(k + 1) {
                                        if next.text.is_empty() {
                                            if next.show != item.show {
                                                break;
                                            }
                                            let Some(code) = next.code else { break };
                                            out.push(Glyph {
                                                text: String::new(),
                                                look: c.look,
                                                from: Some((r, k)),
                                                ink: Ink::Code { font: None, code },
                                                advance: wide(s.font.width(code)),
                                                at: 0,
                                                turned: c.turned,
                                                group,
                                                invisible: false,
                                            });
                                            continue;
                                        }
                                        break;
                                    }
                                }
                            }
                        }
                        None => {
                            for ch in c.text.chars() {
                                let code = s.font.encode(ch).ok_or_else(stale)?;
                                put(ch.into(), Ink::Code { font: None, code }, wide(s.font.width(code)));
                            }
                        }
                    }
                    i += 1;
                }
                Source::Document(id, f) => {
                    for ch in c.text.chars() {
                        let code = f.encode(ch).ok_or_else(stale)?;
                        let ink = Ink::Code {
                            font: Some((id, f.clone())),
                            code,
                        };
                        put(ch.into(), ink, wide(f.width(code)));
                    }
                    i += 1;
                }
                Source::Face(face) => {
                    // Neighbouring characters are shaped together. A bracket already has the side it is seen
                    // from, which shaping it with letters from the right would turn once more.
                    let mut j = i;
                    let mut t = String::new();
                    while j < cells.len()
                        && (j == i || c.turned.is_none() && cells[j].turned.is_none())
                        && self.alike(cells[j].look, c.look)
                        && cells[j].face.as_ref().is_some_and(|x| x.same(&Source::Face(face)))
                    {
                        t += &cells[j].text;
                        j += 1;
                    }
                    let shaped = self.fonts.shape_in(&t, face)?;
                    for g in shaped {
                        let natural = self.fonts.natural(&g);
                        out.push(Glyph {
                            text: g.text.clone(),
                            look: c.look,
                            from: None,
                            at: 0,
                            turned: c.turned,
                            group: None,
                            invisible: false,
                            advance: ((g.advance / 1000.0 * size + tc) * th * ux).max(0.0),
                            ink: Ink::Shaped {
                                face,
                                cid: g.cid,
                                dx: g.dx,
                                dy: g.dy,
                                natural,
                            },
                        });
                    }
                    i = j;
                }
            }
        }
        // Glyphs come in the order of the text, so each starts where the one before it ended.
        let mut at = cells.first().map_or(0, |c| c.at);
        for g in &mut out {
            g.at = at;
            at += g.text.chars().count();
        }
        Ok(out)
    }

    /// Distance the original leaves between two neighbours beyond their advance, or None if they were apart.
    fn kern(&self, a: &Glyph, b: &Glyph) -> Option<f64> {
        if matches!(a.ink, Ink::Shaped { .. }) || matches!(b.ink, Ink::Shaped { .. }) {
            return None;
        }
        let near = match (a.from, b.from) {
            (Some((r, i)), Some((q, j))) if r == q && j == i + 1 => Some(((r, i), (q, j))),
            _ => None,
        };
        let Some(((r, i), (q, j))) = near else {
            // New letters are set as far apart as their neighbours are.
            let row = a.from.or(b.from).map_or(self.last.get(), |f| f.0);
            self.last.set(row);
            let e = self.em(&self.looks[a.look]);
            return self.tracks.get(row).map(|t| t * e).filter(|t| *t != 0.0);
        };
        self.last.set(r);
        let (x, y) = (&self.b.rows[r].items[i], &self.b.rows[q].items[j]);
        let l = &self.looks[a.look];
        let k = self.em(l) / em(&self.c.shows[x.show]) * self.stretch(l) / self.c.shows[x.show].stretch;
        // Spacing between letters is already part of the advance.
        let s = &self.c.shows[x.show];
        let set = x.code.map_or(x.advance, |c| {
            ((s.font.width(c) / 1000.0 * s.size + s.char_space) * s.stretch).max(0.0) * self.ux(&self.looks[a.look])
        });
        Some((y.x - x.x - set) * k)
    }

    /// Whether glyphs from `at` repeat an original row exactly; gives the end of the row.
    fn repeats(&self, g: &[Glyph], at: usize, r: usize) -> Option<usize> {
        let row = self.b.rows.get(r)?;
        let n = row.items.len();
        let same = self.shrink == 1.0
            && self.tighten == 0.0
            && g.len() >= at + n
            && g[at..at + n].iter().enumerate().all(|(k, x)| {
                let l = &self.looks[x.look];
                x.from == Some((r, k))
                    && !matches!(x.ink, Ink::Shaped { .. })
                    && !matches!(&x.ink, Ink::Code { font: Some(_), .. })
                    && *l == Look::of(self.b, (r, k))
            });
        let end = at + n;
        // The row must also end where it did: at a space, a forced break or a hyphen.
        (same && (end == g.len() || g[end].space() || g[end].text == "\n" || joins_without_space(row))).then_some(end)
    }
}

/// The language a document says it is written in, or English.
fn language(doc: &Doc) -> hypher::Lang {
    let said = doc
        .d
        .catalog()
        .ok()
        .and_then(|c| doc.key(c, "Lang"))
        .and_then(|l| l.as_str().ok().map(<[u8]>::to_ascii_lowercase));
    said.filter(|l| l.len() > 1)
        .and_then(|l| hypher::Lang::from_iso([l[0], l[1]]))
        .unwrap_or(hypher::Lang::English)
}
/// Character counts after which a word may be split.
fn splits(word: &str, lang: hypher::Lang) -> Vec<usize> {
    let mut at = 0;
    let mut v: Vec<usize> = hypher::hyphenate(word, lang)
        .map(|s| {
            at += s.chars().count();
            at
        })
        .collect();
    v.pop();
    v
}

impl Editor<'_> {
    /// Hyphens at the end of a row that only split a word there are taken out of sight, to be set again where needed.
    fn forget_hyphens(&self, g: &mut [Glyph], lang: hypher::Lang, keep: bool) {
        // Rows before the first change stay as they are.
        let mut r = 0;
        let mut at = 0;
        while let Some(e) = self.repeats(g, at, r).filter(|_| keep) {
            (r, at) = (r + 1, e + g[e..].iter().take_while(|x| x.space()).count());
        }
        for k in at + 1..g.len().saturating_sub(1) {
            let last = g[k]
                .from
                .is_some_and(|(r, i)| i + 1 == self.b.rows[r].items.len() && r + 1 < self.b.rows.len());
            if g[k].text != "-" || !last {
                continue;
            }
            let letters = |x: &&Glyph| x.text.chars().all(char::is_alphabetic) && !x.text.is_empty();
            let head: Vec<&str> = g[..k]
                .iter()
                .rev()
                .take_while(letters)
                .map(|x| x.text.as_str())
                .collect();
            let head: String = head.into_iter().rev().collect();
            let tail: String = g[k + 1..].iter().take_while(letters).map(|x| x.text.as_str()).collect();
            if splits(&format!("{head}{tail}"), lang).contains(&head.chars().count()) {
                (g[k].ink, g[k].advance, g[k].from) = (Ink::None, 0.0, None);
            }
        }
    }
    /// Splits the word after line `r` when a part of it fits on that line.
    fn split(&mut self, doc: &Doc, g: &mut Vec<Glyph>, lines: &[Line], r: usize) -> bool {
        let (l, next) = (&lines[r], &lines[r + 1]);
        let from = next.glyphs.start;
        let ended = |l: &Line| l.glyphs.end > 0 && g[l.glyphs.end - 1].hidden();
        // Never three split words in a row, and nothing where a break was typed.
        let ladder = r > 0 && ended(l) && ended(&lines[r - 1]);
        if l.kept.is_some() || ladder || from == 0 || !g[from - 1].space() {
            return false;
        }
        let used: f64 = l.glyphs.clone().map(|k| g[k].advance).sum::<f64>() + g[from - 1].advance;
        let room = l.room - used;
        let to = (from..g.len())
            .find(|k| g[*k].space() || g[*k].text == "\n")
            .unwrap_or(g.len());
        // Half a word makes a poor last line.
        if to == g.len() || g[to].text == "\n" {
            return false;
        }
        let letters = |x: &Glyph| x.text.chars().any(char::is_alphabetic) || x.text.is_empty();
        let Some(a) = (from..to).find(|k| letters(&g[*k])) else {
            return false;
        };
        let z = (a..to).find(|k| !letters(&g[*k]) && g[*k].advance > 0.0).unwrap_or(to);
        let word: String = g[a..z]
            .iter()
            .filter(|x| x.advance > 0.0)
            .map(|x| x.text.as_str())
            .collect();
        let points = splits(&word, language(doc));
        if points.is_empty() {
            return false;
        }
        let mut dash = [Cell {
            text: "-".into(),
            look: g[a].look,
            from: None,
            face: None,
            at: 0,
            code: None,
            unshaped: false,
            turned: None,
            said: false,
        }];
        // Without a hyphen in the font the word stays whole.
        if self.choose(doc, &mut dash, false).is_err() {
            return false;
        }
        let Some(mut dash) = self.glyphs(&dash, false).ok().and_then(|mut v| v.pop()) else {
            return false;
        };
        let (mut pen, mut count, mut best) = (g[from..a].iter().map(|x| x.advance).sum::<f64>(), 0, None);
        for (k, q) in g.iter().enumerate().take(z).skip(a) {
            if points.contains(&count) && pen + dash.advance <= room {
                best = Some(k);
            }
            if q.advance > 0.0 {
                count += q.text.chars().count();
            }
            pen += q.advance;
        }
        let Some(k) = best else { return false };
        (dash.text, dash.at) = (String::new(), g[k].at);
        dash.invisible = true;
        g.insert(k, dash);
        true
    }
}

impl Editor<'_> {
    /// Finds the right shape for letters that join, among those the page already uses.
    fn join(&self, all: &[Block], cells: &mut [Cell]) {
        let font = |show: usize| {
            let f = &self.c.shows[show].font;
            (f.id, f.name.clone())
        };
        let mut known = HashMap::new();
        for b in all.iter().filter_map(Block::straight) {
            for r in &b.rows {
                let texts: Vec<&str> = r.items.iter().map(|i| i.text.as_str()).collect();
                for (i, shape) in r.items.iter().zip(bidi::shapes(&texts)) {
                    if let Some(code) = i.code.filter(|_| i.text.chars().any(|c| !c.is_whitespace())) {
                        known.entry((font(i.show), i.text.clone(), shape)).or_insert(code);
                    }
                }
            }
        }
        let old: Vec<Vec<u8>> = self
            .b
            .rows
            .iter()
            .map(|r| bidi::shapes(&r.items.iter().map(|i| i.text.as_str()).collect::<Vec<_>>()))
            .collect();
        let texts: Vec<String> = cells.iter().map(|c| c.text.clone()).collect();
        let shapes = bidi::shapes(&texts.iter().map(String::as_str).collect::<Vec<_>>());
        for (c, shape) in cells.iter_mut().zip(shapes) {
            let l = &self.looks[c.look];
            let joins = bidi::is_joining(&c.text);
            let special = joins || c.text.chars().any(bidi::is_mark);
            if l.new_font() || !special || c.from.is_some_and(|(r, k)| !joins || old[r][k] == shape) {
                continue;
            }
            c.from = None;
            c.said = false;
            c.code = known.get(&(font(l.show), c.text.clone(), shape)).copied();
            c.unshaped = c.code.is_none() && (joins || self.b.rtl);
        }
    }
    /// Brackets among text read from the right are drawn as their mirror image, and one that changes sides of
    /// the reading direction needs the other glyph.
    fn mirror_brackets(&self, doc: &Doc, all: &[Block], cells: &mut [Cell]) {
        let font = |show: usize| {
            let f = &self.c.shows[show].font;
            (f.id, f.name.clone())
        };
        let bracket = |t: &str| {
            let mut c = t.chars();
            c.next()
                .filter(|_| c.next().is_none())
                .and_then(|a| Some((a, bidi::mirrored(a)?)))
        };
        // For each piece of a straightened row, whether it is read from the right.
        let back = |texts: &[&str], rtl: bool| -> Vec<bool> {
            bidi::against(texts, rtl).into_iter().map(|a| a != rtl).collect()
        };
        let texts = |r: &Row| -> Vec<String> { r.items.iter().map(|i| i.text.clone()).collect() };
        let of = |v: &[String], rtl: bool| back(&v.iter().map(String::as_str).collect::<Vec<_>>(), rtl);
        // The code that draws each shape, whatever the file says it means.
        let mut known = HashMap::new();
        for a in all {
            let straight = a.straight();
            let b = straight.as_ref().unwrap_or(a);
            for r in &b.rows {
                for (i, turned) in r.items.iter().zip(of(&texts(r), b.rtl)) {
                    if let (Some((c, m)), Some(code)) = (bracket(&i.text), i.code) {
                        known.entry((font(i.show), if turned { m } else { c })).or_insert(code);
                    }
                }
            }
        }
        let old: Vec<Vec<bool>> = self.b.rows.iter().map(|r| of(&texts(r), self.b.rtl)).collect();
        let now: Vec<String> = cells.iter().map(|c| c.text.clone()).collect();
        for (c, turned) in cells.iter_mut().zip(of(&now, self.b.rtl)) {
            let Some((typed, mirror)) = bracket(&c.text) else {
                continue;
            };
            let shown = if turned { mirror } else { typed };
            let exact = c.said;
            c.turned = Some(turned);
            // A description keeps the words as meant; only the shape drawn for them changes sides.
            if !exact {
                c.text = shown.into();
            }
            let l = &self.looks[c.look];
            if !l.new_font() && c.from.is_some_and(|(r, k)| old[r][k] == turned) {
                continue;
            }
            c.from = None;
            c.said = exact;
            c.code = known.get(&(font(l.show), shown)).copied().filter(|_| !l.new_font());
            c.unshaped = c.code.is_none() && !l.new_font() && !self.own(doc, l, shown);
        }
    }
    /// Whether the program that made the paragraph narrowed spaces to fit a line.
    fn squeezes(&self) -> bool {
        self.b.rows.iter().any(|r| {
            let mut gaps = (0.0, 0.0);
            for (k, i) in r.items.iter().enumerate().filter(|(_, i)| i.space()) {
                let s = &self.c.shows[i.show];
                let Some(n) = r.items.get(k + 1) else { continue };
                let Some(code) = s.font.encode(' ') else { continue };
                gaps.0 += n.x - i.x;
                gaps.1 += s.font.width(code) / 1000.0 * s.size * s.stretch * s.matrix.0[0].hypot(s.matrix.0[1]);
            }
            gaps.0 < 0.97 * gaps.1
        })
    }
    /// Whether the word after an unchanged row is a new one that would now fit on that row.
    fn takes_more(&self, g: &[Glyph], at: usize, end: usize, r: usize, room: f64) -> bool {
        let next = g[end..].iter().position(|x| !x.space()).map_or(g.len(), |k| end + k);
        if next >= g.len() || g[end..next].iter().any(|x| x.text == "\n") || g[next].text == "\n" || next == end {
            return false;
        }
        let stop = g[next..]
            .iter()
            .position(|x| x.space() || x.text == "\n")
            .map_or(g.len(), |k| next + k);
        // The word that already did not fit before still does not.
        let known = self.b.rows.get(r + 1).is_some_and(|q| {
            let n = stop - next;
            let ends = q.items.get(n).is_none_or(|i| i.text.chars().all(char::is_whitespace));
            ends && (0..n).all(|k| g[next + k].from == Some((r + 1, k)) && !self.looks[g[next + k].look].new_font())
        });
        if known {
            return false;
        }
        let long = |a: usize, b: usize| -> f64 {
            (a..b)
                .map(|i| {
                    let near = i > a && !g[i - 1].space() && !g[i].space();
                    g[i].advance
                        + if near {
                            self.kern(&g[i - 1], &g[i]).unwrap_or(0.0)
                        } else {
                            0.0
                        }
                })
                .sum()
        };
        let space = 0.25 * self.b.size();
        long(at, end) + g[end..next].iter().map(|x| x.advance).sum::<f64>().max(space) + long(next, stop) <= room
    }
}

/// Distance a row leaves between all its letters by moving the pen, in units of the size. Zero for mere kerning.
fn track(c: &Contents, r: &Row) -> f64 {
    let mut v: Vec<f64> = r
        .items
        .windows(2)
        .filter(|w| !w[0].space() && !w[1].space())
        .map(|w| (w[1].x - w[0].x - w[0].advance) / em(&c.shows[w[0].show]).abs().max(1e-6))
        .collect();
    v.sort_by(f64::total_cmp);
    let Some(mid) = v.get(v.len() / 2).copied() else {
        return 0.0;
    };
    let close = v.iter().filter(|x| (*x - mid).abs() < 0.03).count();
    if v.len() > 1 && mid.abs() > 0.004 && close * 4 >= v.len() * 3 {
        mid
    } else {
        0.0
    }
}

/// The bundled faces have the measurements of these families, so using them is not a visible change.
fn plain_match(name: &str, _: Face) -> bool {
    let f = font::family(name);
    f.starts_with("liberation") || f.starts_with("notosansbengali")
}

/// A box seen from the other side.
fn flip(r: [f64; 4]) -> [f64; 4] {
    [-r[2], r[1], -r[0], r[3]]
}
struct Column {
    left: f64,
    right: f64,
}
/// Room for text to grow before it meets the page margin, a drawn line or other text.
fn column(c: &Contents, all: &[Block], k: usize, b: &Block, crop: [f64; 4]) -> Column {
    let side = |r| if b.rtl { flip(r) } else { r };
    let e = b.size();
    let me = b.bounds();
    let page = side(turn(-b.angle).bounds(crop));
    let margin = |part: f64| page[2] - part * (me[0] - page[0]).min(0.15 * (page[2] - page[0])).max(0.5 * e);
    let mut right = f64::MAX;
    let mut peers = f64::MIN;
    for (i, o) in all.iter().enumerate() {
        if i == k || (o.angle - b.angle).abs() > 0.002 {
            continue;
        }
        let q = side(o.bounds());
        let (left, first) = if b.rtl { (q[0], q[0]) } else { (o.left, o.first) };
        if (left - b.left).abs() < 0.5 * e || (first - b.left).abs() < 0.5 * e {
            peers = peers.max(q[2]);
        }
        if q[0] > me[2] - 0.2 * e && q[1] < me[3] - 0.2 * e && q[3] > me[1] + 0.2 * e {
            right = right.min(q[0] - 0.15 * e);
        }
    }
    // A line with nothing else in its column may use some of the margin before it breaks.
    right = right.min(margin(if b.rows.len() == 1 && peers <= me[2] { 0.4 } else { 1.0 }));
    if peers > me[2] && peers < right {
        right = peers;
    }
    for e2 in &c.edges {
        let q = side(turn(-b.angle).bounds(*e2));
        if q[2] - q[0] > 0.5 {
            continue;
        }
        if q[1] > me[1] + 0.3 * e || q[3] < me[3] - 0.3 * e {
            continue;
        }
        for x in [q[0], q[2]] {
            if x > me[2] {
                right = right.min(x - 0.1 * e);
            }
        }
    }
    Column {
        left: b.left,
        right: right.max(b.right),
    }
}

/// Breaks glyphs into lines. Rows that did not change are recognised and kept.
#[allow(clippy::too_many_arguments)]
/// A box text is set in, in the turned frame.
#[derive(Clone, Copy)]
struct Frame {
    left: f64,
    right: f64,
    /// Baselines of the first line and of the last one the box had.
    top: f64,
    last: f64,
}
fn lay_out(
    ed: &Editor,
    g: &[Glyph],
    align: TextAlign,
    frames: &[Frame],
    indent: f64,
    leading: Option<f64>,
    keep: bool,
) -> Vec<Line> {
    let b = ed.b;
    let mut out: Vec<Line> = vec![];
    let mut at = 0;
    let old = b.size();
    let mut fresh = true;
    let squeezes = ed.squeezes();
    let even = align == TextAlign::Justify || b.align == TextAlign::Justify;
    let mut inside = 0;
    loop {
        let r = out.len();
        // Text goes on in the next box once the lines of this one are used up.
        let mut begins = r == 0;
        if let (Some(p), true) = (out.last(), inside + 1 < frames.len()) {
            let lead = leading.unwrap_or(b.leading);
            if p.y - lead < frames[inside].last - 0.3 * lead {
                (inside, begins) = (inside + 1, true);
            }
        }
        let Frame { left, right, top, .. } = frames[inside];
        let width = |r: usize| right - left - if r == 0 { indent } else { 0.0 };
        // Unchanged row in its own place, reached after an equally unchanged start.
        let start = at;
        let mut kept = None;
        let mut end = start;
        if keep {
            if let Some(e) = ed
                .repeats(g, start, r)
                .filter(|e| !ed.takes_more(g, start, *e, r, width(r)))
            {
                kept = Some(r);
                end = e;
            }
        }
        let mut x: Vec<f64> = vec![];
        if kept.is_none() {
            // Pen positions from zero, breaking at the last chance that fits.
            let room = width(r).max(0.0) + 0.02 * old;
            let (mut pen, mut chance, mut i) = (0.0, None, start);
            // Justified lines may close their spaces a little, as typesetting programs do.
            let mut give = 0.0;
            let mut xs = vec![];
            loop {
                if i >= g.len() || g[i].text == "\n" {
                    end = i;
                    break;
                }
                if i > start {
                    // Spaces already have their full width.
                    let gap = g[i - 1].space() || even && g[i].space();
                    if let Some(k) = ed.kern(&g[i - 1], &g[i]).filter(|_| !gap) {
                        pen += k;
                    }
                    if tabbed(ed, g, i) && b.rows.len() == 1 && align != TextAlign::Justify {
                        // Columns inside one row stay where they were while there is room.
                        if let Some((q, j)) = g[i].from {
                            pen = f64::max(pen, b.rows[q].items[j].x - left - if r == 0 { indent } else { 0.0 });
                        }
                    }
                }
                let w = g[i].advance;
                // Words that began a line keep beginning one, unless there is now room in the original's width.
                if let (Some(c), Some((q, 0))) = (chance, g[i].from) {
                    let word = g[i..]
                        .iter()
                        .take_while(|x| !x.space() && x.text != "\n" && !x.hidden())
                        .map(|x| x.advance)
                        .sum::<f64>();
                    let had = b.right - left - if r == 0 { indent } else { 0.0 };
                    if q > 0 && keep && c >= start && pen + word > had + 0.02 * old {
                        end = c;
                        break;
                    }
                }
                if pen + w > room + give && !g[i].space() && i > start {
                    if let Some(c) = chance {
                        end = c;
                        break;
                    }
                }
                xs.push(pen);
                pen += w;
                if g[i].space() {
                    chance = Some(i);
                    if align == TextAlign::Justify && squeezes {
                        give += w / 3.0;
                    }
                } else if g[i].hidden()
                    || (g[i].text == "-" && w > 0.0 || g[i].text == "\u{AD}" || ideograph(&g[i].text))
                        && i > start
                        && i + 1 < g.len()
                        && !g[i - 1].space()
                        && !g[i + 1].space()
                {
                    chance = Some(i + 1);
                }
                i += 1;
            }
            let mut last = end;
            while last > start && g[last - 1].space() {
                last -= 1;
            }
            xs.truncate(last - start);
            x = xs;
            let used = x.last().map_or(0.0, |v| v + g[last - 1].advance);
            let done = end >= g.len() || g[end].text == "\n";
            let shift = if r == 0 || fresh { indent } else { 0.0 };
            let origin = match align {
                TextAlign::Left | TextAlign::Justify => left + shift,
                TextAlign::Right => right - used,
                TextAlign::Centre => (left + right - used) / 2.0,
            };
            let mut slack = right - left - shift - used;
            if align != TextAlign::Justify || done && slack > 0.0 {
                slack = 0.0;
            }
            let gaps = g[start..last].iter().filter(|q| q.space()).count();
            let each = if gaps > 0 { slack / gaps as f64 } else { 0.0 };
            let mut n = 0;
            for (k, v) in x.iter_mut().enumerate() {
                *v += origin + each * n as f64;
                n += g[start + k].space() as usize;
            }
        }
        let shown = start..start + if kept.is_some() { end - start } else { x.len() };
        let size = g[shown.clone()]
            .iter()
            .filter(|q| !q.space())
            .map(|q| ed.em(&ed.looks[q.look]))
            .fold(0.0, f64::max);
        let size = if size > 0.0 { size } else { old };
        // Rows keep their distance; new ones follow the paragraph's rhythm.
        let y = match out.last() {
            _ if begins => top,
            None => top,
            Some(p) => {
                let natural = match (b.rows.get(r - 1), b.rows.get(r)) {
                    (Some(p), Some(q)) if p.y > q.y && !b.boxes.contains(&r) => p.y - q.y,
                    _ => b.leading,
                };
                let grown = size.max(p.size) / old;
                let all = if (grown - 1.0).abs() < 0.01 { 1.0 } else { grown };
                p.y - leading.unwrap_or(natural * all)
            }
        };
        let kept = kept.filter(|r| (b.rows[*r].y - y).abs() < 0.01);
        if kept.is_none() && x.is_empty() && !shown.is_empty() {
            // The row repeats but sits elsewhere now: keep its spacing, move it as a whole.
            let row = &b.rows[r.min(b.rows.len() - 1)];
            x = row.items.iter().map(|i| i.x).collect();
        }
        out.push(Line {
            glyphs: shown,
            kept,
            y,
            real: vec![],
            against: vec![],
            x,
            size,
            room: width(r),
        });
        at = end;
        fresh = g.get(at).is_some_and(|q| q.text == "\n");
        if fresh {
            at += 1;
            if at == g.len() {
                break;
            }
            continue;
        }
        while at < g.len() && g[at].space() {
            at += 1;
        }
        if at >= g.len() {
            break;
        }
    }
    out
}
fn tabbed(ed: &Editor, g: &[Glyph], i: usize) -> bool {
    let Some((r, k)) = g[i].from else { return false };
    let row: &Row = &ed.b.rows[r];
    k > 0 && {
        let p = &row.items[k - 1];
        p.space() && row.items[k].x - p.x > 1.2 * row.size
    }
}
fn ideograph(t: &str) -> bool {
    t.chars()
        .any(|c| matches!(c, '\u{3040}'..='\u{30FF}' | '\u{3400}'..='\u{9FFF}' | '\u{AC00}'..='\u{D7AF}'))
}

fn r5(v: f64) -> Object {
    Object::Real((v * 1e5).round() / 1e5)
}
fn op(o: &str, v: Vec<Object>) -> Operation {
    Operation::new(o, v)
}
pub fn matrix_ops(o: &str, m: Matrix) -> Operation {
    op(o, m.0.iter().map(|v| r5(*v)).collect())
}
fn colour_ops(hex: &str) -> Result<Vec<Operation>> {
    let c = ff_imaging::geometry::colour(hex)?;
    Ok(vec![op("rg", (0..3).map(|i| r5(c[i] as f64 / 255.0)).collect())])
}

impl Editor<'_> {
    /// Paints one line. Every change of look sets its own position, so nothing depends on what came before.
    fn paint(
        &mut self,
        doc: &mut Doc,
        g: &[Glyph],
        x: &[f64],
        y: f64,
        ctm: Matrix,
        base: &str,
    ) -> Result<Vec<Operation>> {
        let inv = ctm.invert().ok_or_else(|| FfError::edit("the text has no size"))?;
        let mut out = vec![
            op("Tc", vec![0.into()]),
            op("Tw", vec![0.into()]),
            op("Ts", vec![0.into()]),
        ];
        let mut colour = base.to_owned();
        // Readers turn brackets back by the letters around them. Where those mislead, the file has to say which
        // bracket is meant.
        let mirrors = bidi::mirrored_by_readers(&g.iter().map(|g| g.text.as_str()).collect::<Vec<_>>());
        let meant: Vec<Option<char>> = g
            .iter()
            .zip(mirrors)
            .map(|(g, mirrors)| {
                let c = g
                    .text
                    .chars()
                    .next()
                    .filter(|_| g.group.is_none() && g.turned == Some(true) && !mirrors);
                c.and_then(bidi::mirrored)
            })
            .collect();
        let mut group_text: HashMap<usize, String> = HashMap::new();
        for x in g {
            if let (Some(id), false) = (x.group, x.text.is_empty()) {
                group_text.entry(id).or_insert_with(|| x.text.clone());
            }
        }
        let mut i = 0;
        while i < g.len() {
            let l = self.looks[g[i].look].clone();
            let same = |a: &Ink, b: &Ink| match (a, b) {
                (Ink::None, _) | (_, Ink::None) => true,
                (Ink::Code { font: a, .. }, Ink::Code { font: b, .. }) => {
                    a.as_ref().map(|x| x.0) == b.as_ref().map(|x| x.0)
                }
                (Ink::Shaped { face: a, .. }, Ink::Shaped { face: b, .. }) => a == b,
                _ => false,
            };
            if matches!(g[i].ink, Ink::None) {
                i += 1;
                continue;
            }
            let mut j = i;
            while j < g.len() && g[j].look == g[i].look && same(&g[i].ink, &g[j].ink) {
                j += 1;
            }
            let s = &self.c.shows[l.show];
            let (size, th, ux) = (self.size(&l), self.stretch(&l), self.ux(&l));
            // The original's own scale and slant, turned back to the page's axes.
            let m = s.matrix.0;
            let lin = Matrix([m[0], m[1], m[2], m[3], 0.0, 0.0]);
            let (px, py) = turn(self.b.angle).apply(x[i], y + self.lift(&l));
            let tm = lin.then(Matrix::translate(px, py)).then(inv);
            let want = l.colour.clone().unwrap_or_else(|| format!("={}", l.show));
            if want != colour && !self.same_fill(&want, &colour) {
                out.extend(match &l.colour {
                    Some(h) => colour_ops(h)?,
                    None => match self.away {
                        Some(from) => unnamed(doc, from, self.fill_ops(l.show)?)?,
                        None => self.fill_ops(l.show)?,
                    },
                });
                colour = want;
            }
            let font = match &g[i].ink {
                Ink::Code {
                    font: Some((id, _)), ..
                } => Object::Reference(*id),
                Ink::Shaped { face, .. } => Object::Reference(self.fonts.object(doc, *face)),
                _ if self.away.is_some() => Object::Reference(s.font.id.ok_or_else(cannot_carry)?),
                _ => Object::Name(s.font_key.clone()),
            };
            out.push(op("Tf", vec![font, r5(size)]));
            out.push(op("Tz", vec![r5(th * 100.0)]));
            out.push(op("Tr", vec![s.mode.into()]));
            out.push(matrix_ops("Tm", tm));
            let per = |d: f64| Object::Real((-d * 1000.0 / (size * th) * 100.0).round() / 100.0);
            let (mut arr, mut pen, mut rise): (Vec<Object>, f64, f64) = (vec![], 0.0, 0.0);
            let mut open_group: Option<usize> = None;
            for k in i..j {
                let (dx, dy, natural, bytes) = match &g[k].ink {
                    Ink::None => continue,
                    Ink::Code { font, code } => {
                        let f = font.as_ref().map_or(&s.font, |f| &f.1);
                        let b = if f.is_wide() {
                            (*code as u16).to_be_bytes().to_vec()
                        } else {
                            vec![*code as u8]
                        };
                        (0.0, 0.0, f.width(*code), b)
                    }
                    Ink::Shaped {
                        cid, dx, dy, natural, ..
                    } => (*dx, *dy, *natural, cid.to_be_bytes().to_vec()),
                };
                let gid = g[k]
                    .group
                    .filter(|id| group_text.contains_key(id) && meant[k].is_none());
                if open_group.is_some() && open_group != gid {
                    out.push(op("TJ", vec![Object::Array(std::mem::take(&mut arr))]));
                    out.push(op("EMC", vec![]));
                    open_group = None;
                }
                if (dy - rise).abs() > 0.5 {
                    if !arr.is_empty() {
                        out.push(op("TJ", vec![Object::Array(std::mem::take(&mut arr))]));
                    }
                    out.push(op("Ts", vec![r5(dy / 1000.0 * size)]));
                    rise = dy;
                }
                let tx = (x[k] - x[i]) / ux + dx / 1000.0 * size * th;
                if (tx - pen).abs() > 0.0005 * size.abs() {
                    arr.push(per(tx - pen));
                }
                if open_group.is_none() {
                    if let Some(id) = gid {
                        if !arr.is_empty() {
                            out.push(op("TJ", vec![Object::Array(std::mem::take(&mut arr))]));
                        }
                        let tag = Dictionary::from_iter([(
                            "ActualText",
                            lopdf::text_string(group_text.get(&id).map_or("", String::as_str)),
                        )]);
                        out.push(op("BDC", vec!["Span".into(), Object::Dictionary(tag)]));
                        open_group = Some(id);
                    } else if let Some(c) = meant[k] {
                        if !arr.is_empty() {
                            out.push(op("TJ", vec![Object::Array(std::mem::take(&mut arr))]));
                        }
                        let tag = Dictionary::from_iter([("ActualText", lopdf::text_string(&c.to_string()))]);
                        out.push(op("BDC", vec!["Span".into(), Object::Dictionary(tag)]));
                    }
                }
                match arr.last_mut() {
                    Some(Object::String(b, _)) => b.extend(bytes),
                    _ => arr.push(Object::String(bytes, lopdf::StringFormat::Hexadecimal)),
                }
                if open_group.is_some() {
                    if k + 1 >= j || g[k + 1].group != open_group || meant[k + 1].is_some() {
                        out.push(op("TJ", vec![Object::Array(std::mem::take(&mut arr))]));
                        out.push(op("EMC", vec![]));
                        open_group = None;
                    }
                } else if meant[k].is_some() {
                    out.push(op("TJ", vec![Object::Array(std::mem::take(&mut arr))]));
                    out.push(op("EMC", vec![]));
                }
                pen = tx + natural / 1000.0 * size * th;
            }
            if open_group.is_some() {
                out.push(op("TJ", vec![Object::Array(std::mem::take(&mut arr))]));
                out.push(op("EMC", vec![]));
            }
            if !arr.is_empty() {
                out.push(op("TJ", vec![Object::Array(arr)]));
            }
            if rise != 0.0 {
                out.push(op("Ts", vec![0.into()]));
            }
            i = j;
        }
        Ok(out)
    }
    fn same_fill(&self, a: &str, b: &str) -> bool {
        let set = |k: &str| {
            k.strip_prefix('=')
                .and_then(|n| n.parse::<usize>().ok())
                .map(|n| format!("{:?}", self.c.shows[n].at.look.fill))
        };
        a == b || set(a).is_some() && set(a) == set(b)
    }
    /// Operators that bring back the fill colour an original operator had.
    fn fill_ops(&self, show: usize) -> Result<Vec<Operation>> {
        let s = &self.c.shows[show];
        if !s.at.look.fill.is_empty() {
            return Ok(s.at.look.fill.clone());
        }
        if s.path.len() == 1 {
            return Ok(vec![op("g", vec![0.into()])]);
        }
        if s.at.fill.is_empty() {
            return Err(FfError::edit("the colour of this text comes from outside its group"));
        }
        colour_ops(&s.at.fill)
    }
    /// Puts back everything a painted line changed, then moves on as the original operator did.
    fn restore(&self, show: usize) -> Result<Vec<Operation>> {
        let s = &self.c.shows[show];
        let mut v = self.fill_ops(show)?;
        v.push(op("Tf", vec![Object::Name(s.font_key.clone()), Object::Real(s.size)]));
        v.push(op("Tc", vec![Object::Real(s.char_space)]));
        v.push(op("Tw", vec![Object::Real(s.word_space)]));
        v.push(op("Tz", vec![Object::Real(s.stretch * 100.0)]));
        v.push(op("Ts", vec![Object::Real(s.rise)]));
        v.push(op("Tr", vec![s.mode.into()]));
        v.push(op("Tm", s.tlm.0.iter().map(|v| Object::Real(*v)).collect()));
        let along = s.tlm.invert().map_or(0.0, |i| i.apply(s.tm.0[4], s.tm.0[5]).0);
        v.push(skip(s, along + s.advance));
        Ok(v)
    }
}
/// Moves the pen without painting.
pub fn skip(s: &walk::Show, by: f64) -> Operation {
    op(
        "TJ",
        vec![Object::Array(vec![Object::Real(-by * 1000.0 / (s.size * s.stretch))])],
    )
}

/// What the edit touched, so that everything else can be checked afterwards.
#[derive(Default)]
pub struct Touched {
    pub shows: Vec<usize>,
    pub shapes: Vec<usize>,
    pub pictures: Vec<usize>,
}
/// Compares everything that should not have changed with a fresh reading of the page.
pub fn guard(doc: &Doc, page: ObjectId, before: &Contents, t: &Touched) -> Result<()> {
    let after = walk::walk(doc, page)?;
    let bad = || FfError::edit("the change would have moved other content, so it was not made");
    let near = |a: Matrix, b: Matrix| a.0.iter().zip(b.0).all(|(a, b)| (a - b).abs() < 0.03 + a.abs() * 1e-5);
    // Everything untouched must still be there, in the same order.
    let mut it = after.shows.iter();
    for (k, s) in before.shows.iter().enumerate() {
        if t.shows.contains(&k) || s.glyphs.is_empty() {
            continue;
        }
        let same = |o: &walk::Show| {
            o.glyphs.len() == s.glyphs.len()
                && o.glyphs.iter().zip(&s.glyphs).all(|(a, b)| a.code == b.code)
                && o.font.name == s.font.name
                && (o.size - s.size).abs() < 1e-3
                && o.mode == s.mode
                && o.at.fill == s.at.fill
                && near(o.matrix, s.matrix)
                && (o.advance - s.advance).abs() < 0.01 + s.advance.abs() * 1e-4
        };
        if !it.any(same) {
            return Err(bad());
        }
    }
    let mut it = after.shapes.iter();
    for (k, s) in before.shapes.iter().enumerate() {
        if t.shapes.contains(&k) {
            continue;
        }
        let same = |o: &walk::Shape| {
            o.at.fill == s.at.fill
                && o.at.stroke == s.at.stroke
                && (o.width - s.width).abs() < 0.01
                && o.bounds.iter().zip(s.bounds).all(|(a, b)| (a - b).abs() < 0.03)
        };
        if !it.any(same) {
            return Err(bad());
        }
    }
    let mut it = after.pictures.iter();
    for (k, p) in before.pictures.iter().enumerate() {
        if !t.pictures.contains(&k) && !it.any(|o| near(o.matrix, p.matrix) && o.width == p.width) {
            return Err(bad());
        }
    }
    Ok(())
}

/// Runs a change to one page, checks the rest of the page, and undoes it when anything else was affected.
/// Edits write new streams, so the old page entry is all that is needed to go back.
pub fn checked(
    doc: &mut Doc,
    page: ObjectId,
    before: &Contents,
    t: &Touched,
    f: impl FnOnce(&mut Doc) -> Result<()>,
) -> Result<()> {
    let old = doc.dict(page)?.clone();
    let r = f(doc).and_then(|_| guard(doc, page, before, t));
    if r.is_err() {
        *doc.dict_mut(page)? = old;
    }
    r
}

pub fn edit_text(doc: &mut Doc, q: &Request) -> Result<TextDraft> {
    rewrite(doc, q, false)
}
/// `strict` refuses a result that would cover other content or leave the page.
fn rewrite(doc: &mut Doc, q: &Request, strict: bool) -> Result<TextDraft> {
    let page = doc.page(q.page)?;
    let geo = doc.geo(page)?;
    let c = walk::walk(doc, page)?;
    let all = block::blocks(&c, &geo);
    let which: Vec<usize> = std::iter::once(q.block).chain(q.linked.iter().copied()).collect();
    let joined = if q.linked.is_empty() {
        None
    } else {
        Some(block::link(&all, &which)?)
    };
    let whole = joined
        .as_ref()
        .or(all.get(q.block))
        .filter(|b| b.text() == q.old)
        .ok_or_else(stale)?;
    // Everything up to the finished lines happens in reading order.
    let straight = whole.straight();
    let b = straight.as_ref().unwrap_or(whole);
    if !b.blocked.is_empty() {
        return Err(FfError::edit(b.blocked.clone()));
    }
    let text: String = q
        .text
        .replace("\r\n", "\n")
        .chars()
        .map(|c| if c == '\t' || c == '\r' { ' ' } else { c })
        .collect();
    if text.trim().is_empty() {
        let v: Vec<_> = which.iter().map(|k| crate::object::Item::Text(*k)).collect();
        return crate::object::delete(doc, q.page, &v).map(|_| TextDraft::default());
    }
    if text.chars().count() > 100_000 {
        return Err(FfError::invalid("the text is too long"));
    }
    let mut ed = Editor {
        c: &c,
        b,
        looks: vec![],
        fonts: Fonts::default(),
        known: None,
        faces: HashMap::new(),
        similar: vec![],
        shrink: 1.0,
        tighten: 0.0,
        tracks: b.rows.iter().map(|r| track(&c, r)).collect(),
        last: Default::default(),
        away: None,
    };

    // Old characters with the glyph each belongs to; None is a space between rows.
    let mut old: Vec<(char, Option<(usize, usize)>)> = vec![];
    for (r, row) in b.rows.iter().enumerate() {
        if let Some(c) = b.joint(&b.rows, r).chars().next() {
            old.push((c, None));
        }
        for (k, i) in row.items.iter().enumerate() {
            old.extend(i.text.chars().map(|ch| (ch, Some((r, k)))));
        }
    }
    let (a, n): (Vec<char>, Vec<char>) = (old.iter().map(|o| o.0).collect(), text.chars().collect());
    let mut back: Vec<Option<usize>> = vec![None; n.len()];
    for (o, k) in matching(&a, &n) {
        back[k] = Some(o);
    }
    // Look of every new character: its own, else that of what it replaces, else that of its neighbour.
    let glyph_near = |o: usize| (0..=o).rev().chain(o..old.len()).find_map(|k| old[k].1);
    let mut looks: Vec<Look> = vec![];
    for k in 0..n.len() {
        let from = match back[k] {
            Some(o) => glyph_near(o),
            None => {
                let before = (0..k).rev().find_map(|j| back[j]);
                let replaced = before.map_or(0, |o| o + 1);
                let gone = !back.contains(&Some(replaced)) && replaced < old.len() && old[replaced].0 != ' ';
                if gone {
                    glyph_near(replaced)
                } else {
                    before
                        .or_else(|| back.iter().flatten().next().copied())
                        .or(Some(0))
                        .and_then(glyph_near)
                }
            }
        };
        looks.push(Look::of(b, from.ok_or_else(stale)?));
    }
    // Requested changes, addressed in UTF-16 units.
    let mut unit = 0;
    let places: Vec<usize> = n
        .iter()
        .map(|ch| {
            let u = unit;
            unit += ch.len_utf16();
            u
        })
        .collect();
    let mut restyled = false;
    // New text that was told which text to look like, even where equal words stood before.
    for st in q.styles.iter().filter(|s| s.like.is_some()) {
        let mut unit = 0;
        let near = old.iter().position(|o| {
            unit += o.0.len_utf16();
            st.like.is_some_and(|l| unit > l)
        });
        let look = Look::of(b, near.and_then(glyph_near).ok_or_else(stale)?);
        for (k, l) in looks.iter_mut().enumerate() {
            if places[k] >= st.from && places[k] < st.to && *l != look {
                (*l, back[k]) = (look.clone(), None);
            }
        }
    }
    for st in q.styles {
        for (k, l) in looks.iter_mut().enumerate() {
            if places[k] < st.from || places[k] >= st.to {
                continue;
            }
            let s = &c.shows[l.show];
            restyled |= *st
                != TextStyle {
                    from: st.from,
                    to: st.to,
                    like: st.like,
                    ..Default::default()
                };
            if let Some(f) = st
                .font
                .as_ref()
                .filter(|f| font::family(f) != font::family(&s.font.name))
            {
                l.family = Some(f.clone());
            }
            l.bold = st.bold.filter(|v| *v != s.font.style.bold).or(l.bold);
            l.italic = st.italic.filter(|v| *v != s.font.style.italic).or(l.italic);
            if let Some(v) = st.size {
                if !(1.0..=1000.0).contains(&v) {
                    return Err(FfError::invalid("the text size is out of range"));
                }
                let raised = em(s) < 0.85 * b.size();
                if !raised {
                    l.size = Some(v as f64 / geo.unit / s.matrix.0[2].hypot(s.matrix.0[3]))
                        .filter(|z| (z - s.size).abs() > 0.005 * s.size);
                }
            }
            if let Some(v) = &st.colour {
                colour_ops(v)?;
                l.colour = (v.to_lowercase() != *s.at.fill).then(|| v.clone());
            }
            // Distances are given in points on the page.
            let far = |v: f32, name: &str| {
                if (-1000.0..=1000.0).contains(&v) {
                    Ok(v as f64 / geo.unit)
                } else {
                    Err(FfError::invalid(format!("the {name} is out of range")))
                }
            };
            if let Some(v) = st.spacing {
                l.spacing = Some(far(v, "letter spacing")?);
            }
            if let Some(v) = st.words {
                l.words = Some(far(v, "word spacing")?);
            }
            if let Some(v) = st.stretch {
                if !(10.0..=1000.0).contains(&v) {
                    return Err(FfError::invalid("the letter width is out of range"));
                }
                l.stretch = Some(v as f64 / 100.0).filter(|v| (v - s.stretch).abs() > 0.0005);
            }
            if let Some(v) = st.script {
                let row = b.rows.iter().find(|r| r.shows.contains(&l.show)).unwrap_or(&b.rows[0]);
                if v != block::script(row, s, b.angle) {
                    // The size the text would have on the baseline.
                    let full = match (l.size, em(s) < 0.88 * row.size) {
                        (Some(z), false) => z,
                        (None, false) => s.size,
                        _ => s.size * row.size / em(s),
                    };
                    let tall = full * s.matrix.0[2].hypot(s.matrix.0[3]);
                    (l.size, l.rise) = match v {
                        Script::Normal => (Some(full), Some(0.0)),
                        Script::Raised => (Some(full * 0.62), Some(0.34 * tall)),
                        Script::Lowered => (Some(full * 0.62), Some(-0.14 * tall)),
                    };
                }
            }
            let e = l.size.unwrap_or(s.size) * s.matrix.0[2].hypot(s.matrix.0[3]);
            let rule = |y: f64| Rule {
                y: y * e,
                thick: 0.06 * e,
                shape: usize::MAX,
            };
            if let Some(v) = st.underline {
                l.under = if v { l.under.or(Some(rule(-0.13))) } else { None };
            }
            if let Some(v) = st.strike {
                l.strike = if v { l.strike.or(Some(rule(0.28))) } else { None };
            }
        }
    }
    // Glyphs survive only when all their characters do; the rest is typed again.
    let mut cells: Vec<Cell> = vec![];
    let mut k = 0;
    while k < n.len() {
        let look = ed.look(looks[k].clone());
        let whole = back[k].and_then(|o| {
            let at = old[o].1?;
            let i = &b.rows[at.0].items[at.1];
            let m = i.text.chars().count();
            let first = o == 0 || old[o - 1].1 != Some(at);
            (first && (0..m).all(|d| back.get(k + d) == Some(&Some(o + d)) && looks[k + d] == looks[k]))
                .then_some((at, m))
        });
        match whole {
            Some((at, m)) => {
                cells.push(Cell {
                    text: n[k..k + m].iter().collect(),
                    look,
                    from: Some(at),
                    face: None,
                    at: k,
                    code: None,
                    unshaped: false,
                    turned: None,
                    said: b.rows[at.0].items[at.1].said,
                });
                k += m.max(1);
            }
            None => {
                let two = n.get(k + 1).is_some_and(|c| bidi::one_letter(n[k], *c)) && looks[k] == looks[k + 1];
                let m = 1 + two as usize;
                cells.push(Cell {
                    text: n[k..k + m].iter().collect(),
                    look,
                    from: None,
                    face: None,
                    at: k,
                    code: None,
                    unshaped: false,
                    turned: None,
                    said: false,
                });
                k += m;
            }
        }
    }
    // A new font turns joined letters back into single ones.
    for cell in &mut cells {
        if ed.looks[cell.look].new_font() && !cell.text.trim().is_empty() {
            cell.from = None;
        }
    }
    if straight.is_some() {
        ed.join(&all, &mut cells);
        ed.mirror_brackets(doc, &all, &mut cells);
    }
    ed.choose(doc, &mut cells, q.substitute)?;
    let align = q.align.map_or(b.align, |a| block::seen(a, b.rtl));
    let even = align == TextAlign::Justify || b.align == TextAlign::Justify;
    let mut g = ed.glyphs(&cells, even)?;

    // The box the text flows in.
    let frame = turn(-b.angle);
    let col = column(&c, &all, q.block, b, geo.crop);
    let side = |r| if b.rtl { flip(r) } else { r };
    let single = b.rows.len() == 1;
    let (mut left, mut right) = (b.left.min(if single { b.first } else { b.left }), b.right);
    let most = |f: &dyn Fn(&Row) -> f64| {
        b.rows
            .windows(2)
            .map(|w| f(&w[0]) + w[1].first_word())
            .fold(f64::MAX, f64::min)
    };
    if !single && align == TextAlign::Left && b.align == align {
        // The true edge lies somewhere before the point where the next word would still have fitted.
        right = right.max(most(&|r| r.right()).min(col.right));
    } else if !single && b.align == align && align != TextAlign::Justify {
        let more = (most(&|r| r.right() - r.left()) - (right - left)).max(0.0);
        if align == TextAlign::Centre {
            let more = more.min(2.0 * (col.right - right)).max(0.0);
            left -= more / 2.0;
            right += more / 2.0;
        } else {
            left -= more;
        }
    }
    let mut top = b.rows[0].y;
    let mut indent = b.first - b.left;
    let (l0, r0) = (b.left, b.right);
    if single {
        match align {
            TextAlign::Left | TextAlign::Justify => right = col.right,
            TextAlign::Centre if b.align == TextAlign::Centre => {
                // Grow evenly around the middle.
                let (mid, half) = (
                    (left + right) / 2.0,
                    (col.right - (left + right) / 2.0).max((right - left) / 2.0),
                );
                left = mid - half;
                right = mid + half;
            }
            _ => {
                left = col.left;
                right = col.right;
            }
        }
    }
    let mut moved = false;
    if let Some(a) = q.area.as_ref().filter(|_| joined.is_none()) {
        let r = side(frame.bounds(geo.area_to_user(a)));
        let o = b.bounds();
        if (r[2] - r[0]) < 0.5 * b.size() {
            return Err(FfError::invalid("the text box is too narrow"));
        }
        moved = r
            .iter()
            .zip(o)
            .take(4)
            .enumerate()
            .any(|(k, (a, b))| k != 1 && (a - b).abs() > 0.05);
        if moved {
            top += r[3] - o[3];
            left = r[0];
            right = r[2];
            indent = indent.max(0.0);
            // Moving without resizing keeps the line breaks.
            if ((r[2] - r[0]) - (o[2] - o[0])).abs() < 0.05 {
                left = l0 + r[0] - o[0];
                right = if single {
                    right.max(left + r0 - l0)
                } else {
                    r0 + r[0] - o[0]
                };
                indent = b.first - b.left;
            }
        }
    }
    if align != b.align && matches!(align, TextAlign::Centre | TextAlign::Right) {
        indent = 0.0;
    }
    let leading = match q.leading {
        Some(v) if !(0.5..=2000.0).contains(&v) => return Err(FfError::invalid("the line spacing is out of range")),
        Some(v) => Some(v as f64 / geo.unit).filter(|v| (v - b.leading).abs() > 0.02),
        None => None,
    };
    let keep = !moved && align == b.align;
    if q.fit == TextFit::Extend && joined.is_none() {
        // Only breaks that were typed remain, as far as the page goes.
        let page = side(frame.bounds(geo.crop));
        let far = match align {
            TextAlign::Left | TextAlign::Justify => page[2] - 0.2 * b.size(),
            _ => right,
        };
        right = if single { far.max(right) } else { col.right.max(right) };
    }
    if q.fit == TextFit::Hyphenate {
        ed.forget_hyphens(&mut g, language(doc), keep);
    }
    let mut frames = vec![Frame {
        left,
        right,
        top,
        last: b.rows[b.boxes.get(1).map_or(b.rows.len(), |n| *n) - 1].y,
    }];
    for (n, &from) in b.boxes.iter().enumerate().skip(1) {
        let rows = &b.rows[from..b.boxes.get(n + 1).copied().unwrap_or(b.rows.len())];
        let start = rows.iter().map(Row::left).fold(f64::MAX, f64::min);
        let end = rows.iter().map(Row::right).fold(f64::MIN, f64::max);
        // Boxes of one text are usually equally wide, though their lines may not show it.
        let alike = end - start < right - left && right - left < 1.35 * (end - start);
        frames.push(Frame {
            left: start,
            right: if alike || rows.len() == 1 {
                start + right - left
            } else {
                end
            },
            top: rows[0].y,
            last: rows[rows.len() - 1].y,
        });
    }
    let mut lines = lay_out(&ed, &g, align, &frames, indent, leading, keep);
    if q.fit == TextFit::Hyphenate {
        let mut r = 0;
        while r + 1 < lines.len() && r < 500 {
            if ed.split(doc, &mut g, &lines, r) {
                lines = lay_out(&ed, &g, align, &frames, indent, leading, keep);
            }
            r += 1;
        }
    }
    if matches!(q.fit, TextFit::Tighten | TextFit::Shrink) && lines.len() > b.rows.len() {
        // The least change that brings the text back to the lines it had.
        let most = if q.fit == TextFit::Shrink { 0.5 } else { 0.05 };
        let (mut lo, mut hi) = (0.0, most);
        for step in 0..9 {
            let by = if step == 0 { most } else { (lo + hi) / 2.0 };
            (ed.shrink, ed.tighten) = if q.fit == TextFit::Shrink {
                (1.0 - by, 0.0)
            } else {
                (1.0, by)
            };
            let g2 = ed.glyphs(&cells, even)?;
            let l2 = lay_out(&ed, &g2, align, &frames, indent, leading, keep);
            let fits = l2.len() <= b.rows.len();
            if fits || step == 0 {
                (g, lines) = (g2, l2);
            }
            if fits {
                hi = by;
            } else if step == 0 {
                break;
            } else {
                lo = by;
            }
        }
        let by = if lines.len() <= b.rows.len() { hi } else { most };
        (ed.shrink, ed.tighten) = if q.fit == TextFit::Shrink {
            (1.0 - by, 0.0)
        } else {
            (1.0, by)
        };
    }
    place(b, &g, &mut lines);
    let was = whole.user_bounds();
    // Lines beyond the lower edge of the text stay, or go to the following page when somebody chose that.
    let cut = joined
        .is_none()
        .then(|| cut_at(&c, &all, q.block, &geo, &lines))
        .flatten();
    let over = cut.map_or(0, |n| lines.len() - n);
    let mut rest: Vec<Line> = vec![];
    if q.next.is_some() {
        let Some(n) = cut else {
            return Err(FfError::edit(
                "other text follows this paragraph on its page, so it can’t continue on the next one",
            ));
        };
        rest = lines.split_off(n);
    }
    let shown = rest.first().map_or(g.len(), |l| l.glyphs.start);
    let mut draft = TextDraft {
        over,
        lines: carets(b, &geo, &g[..shown], &lines, &places),
        angle: block::angle(whole, &geo),
        area: drawn(b, &geo, &g, &lines),
        changed: geo.user_to_area(was),
        ..Default::default()
    };
    draft.changed = union(&draft.changed, &draft.area);
    if lines.iter().all(|l| l.kept.is_some()) && lines.len() == b.rows.len() && rest.is_empty() && !restyled {
        return Ok(draft);
    }

    // Paint each changed line where its row was painted, so stacking and clipping stay the same.
    let mut patches: Vec<Patch> = vec![];
    let mut touched = Touched::default();
    let mut gone: Vec<usize> = vec![];
    let changed = |r: usize| lines.get(r).is_none_or(|l| l.kept.is_none());
    for (r, row) in b.rows.iter().enumerate() {
        if changed(r) {
            for s in &row.shows {
                if !gone.contains(s) {
                    gone.push(*s);
                }
            }
            for i in &row.items {
                for d in [i.under, i.strike].into_iter().flatten() {
                    if !touched.shapes.contains(&d.shape) {
                        touched.shapes.push(d.shape);
                    }
                }
            }
        }
    }
    let mut heads: HashMap<usize, Vec<Operation>> = HashMap::new();
    let mut tail: Vec<Operation> = vec![];
    let to_user = turn(b.angle);
    let mut outside = false;
    for (r, l) in lines.iter().enumerate() {
        if l.kept.is_some() || l.glyphs.is_empty() {
            continue;
        }
        let row = &b.rows[r.min(b.rows.len() - 1)];
        // The last operator of a row that stays, so that its own painting is finished first.
        let host = if changed(r.min(b.rows.len() - 1)) {
            row.items[0].show
        } else {
            row.shows.iter().copied().max().unwrap_or(row.items[0].show)
        };
        let s = &c.shows[host];
        let gs = &g[l.glyphs.clone()];
        let (from, end) = reach(&l.real, gs);
        let area = to_user.bounds([from, l.y - 0.2 * l.size, end, l.y + 0.75 * l.size]);
        // Painted from left to right, whatever way it is read.
        let mut order: Vec<usize> = (0..gs.len()).collect();
        if straight.is_some() {
            order.sort_by(|a, b| l.real[*a].total_cmp(&l.real[*b]));
        }
        let ink: Vec<Glyph> = order.iter().map(|k| gs[*k].clone()).collect();
        let pens: Vec<f64> = order.iter().map(|k| l.real[*k]).collect();
        let fits = |k: [f64; 4]| {
            area[0] >= k[0] - 0.5 && area[1] >= k[1] - 0.5 && area[2] <= k[2] + 0.5 && area[3] <= k[3] + 0.5
        };
        outside |= !fits(geo.crop);
        if s.at.clip.is_none_or(fits) {
            let ops = ed.paint(doc, &ink, &pens, l.y, s.at.ctm, &format!("={host}"))?;
            heads.entry(host).or_default().extend(ops);
        } else if b.home.is_empty() {
            // The place it was painted in is cut off here, so paint it after everything else.
            let ops = ed.paint(doc, &ink, &pens, l.y, Matrix::ID, "")?;
            tail.push(op("q", vec![]));
            tail.extend(s.at.look.states.clone());
            tail.extend(s.at.look.lines.clone());
            tail.push(op("BT", vec![]));
            tail.extend(ops);
            tail.push(op("ET", vec![]));
            tail.push(op("Q", vec![]));
        } else {
            return Err(FfError::edit("the text would leave the area its group can show"));
        }
        // Lines under and through text follow the words.
        let m = to_user.then(s.at.base.invert().ok_or_else(stale)?);
        tail.extend(ed.rules(gs, &l.real, l.y, m)?);
    }
    let carried = match q.next.filter(|_| !rest.is_empty()) {
        None => None,
        Some(n) => {
            if !link_moves(doc, page, &ed, &g, &rest).is_empty() {
                return Err(FfError::edit("a link can’t move to the next page with its words"));
            }
            let first = g[shown].at;
            Some(if n.join {
                Onward::Join(text.chars().skip(first).collect::<String>().trim().to_owned())
            } else {
                Onward::Above(Box::new(ed.above(doc, q, n, &all, &geo, page, &g, &rest)?))
            })
        }
    };
    // A tag around words that change would keep the old ones; the others say what they said.
    // New lines are painted beside a text operator that stays, inside whatever tag holds that one.
    let mut tags: Vec<&Vec<usize>> = vec![];
    for t in gone.iter().chain(heads.keys()).flat_map(|k| &c.shows[*k].tags) {
        if !tags.contains(&&t.path) {
            tags.push(&t.path);
            patches.push(Patch::unsay(t));
        }
    }
    for &k in &gone {
        let s = &c.shows[k];
        let new = match heads.remove(&k) {
            Some(mut v) => {
                v.extend(ed.restore(k)?);
                v
            }
            None => vec![skip(s, s.advance)],
        };
        patches.push(Patch::show(s, new));
    }
    for (k, mut v) in heads {
        v.extend(ed.restore(k)?);
        patches.push(Patch::around(&c.shows[k].path, 0, vec![], v, true, None));
    }
    for &k in &touched.shapes {
        if let Some(s) = c.shapes.get(k) {
            patches.push(Patch::shape(s, vec![]));
        }
    }
    touched.shows = gone;

    // Room for what follows, before anything is written.
    let old_bottom = b.rows[b.rows.len() - 1].y;
    let grown = old_bottom - lines.last().map_or(old_bottom, |l| l.y);
    let mut follow = None;
    // A box made narrower or wider in its place makes room as well; one that went elsewhere does not.
    let same_place = (top - b.rows[0].y).abs() < 0.05;
    if q.push && carried.is_none() && same_place && grown > 0.01 {
        follow = crate::object::make_room(&c, &all, which[which.len() - 1], &geo, grown);
    }
    let mut clash = false;
    if !lines.is_empty() {
        let mut me = [f64::MAX, f64::MAX, f64::MIN, f64::MIN];
        for l in lines.iter().filter(|l| l.kept.is_none() && !l.glyphs.is_empty()) {
            let (from, end) = reach(&l.real, &g[l.glyphs.clone()]);
            me = [
                me[0].min(from),
                me[1].min(l.y - 0.1 * l.size),
                me[2].max(end),
                me[3].max(l.y + 0.6 * l.size),
            ];
        }
        let me = to_user.bounds(me);
        let was = whole.user_bounds();
        clash = all.iter().enumerate().any(|(k, o)| {
            let h = |r: [f64; 4]| {
                let z = o.user_bounds();
                r[0] < z[2] - 0.5 && r[2] > z[0] + 0.5 && r[1] < z[3] - 0.25 * o.size() && r[3] > z[1] + 0.3 * o.size()
            };
            !which.contains(&k) && follow.as_ref().is_none_or(|f| !f.blocks.contains(&k)) && h(me) && !h(was)
        });
    }
    if strict && (outside || clash) {
        return Err(no_room());
    }
    let links = link_moves(doc, page, &ed, &g, &lines);
    let similar = std::mem::take(&mut ed.similar);
    let fonts = std::mem::take(&mut ed.fonts);
    if !tail.is_empty() {
        patches.push(Patch::after(&b.home, tail));
    }
    if let Some(f) = &follow {
        // Everything below may have moved.
        let page = geo.user_to_area(geo.crop);
        draft.changed = page;
        patches.extend(f.patches(&c, &all)?);
        f.touch(&all, &mut touched);
    }
    if let Some(Onward::Join(..)) = &carried {
        same_look(doc, q, &c, b, &ed, &g[shown..])?;
    }
    let before = doc.dict(page)?.clone();
    checked(doc, page, &c, &touched, |doc| {
        apply(doc, page, patches)?;
        fonts.finish(doc)
    })?;
    if let (Some(o), Some(n)) = (carried, q.next) {
        // Both pages change, or none does.
        let there = o.finish(doc, q, n);
        if there.is_err() {
            *doc.dict_mut(page)? = before;
        }
        let (changed, missing) = there?;
        draft.missing = missing;
        draft.carried = Some(Carried {
            page: q.page + 1,
            lines: rest.len(),
            changed,
        });
    }
    if let Some(f) = &follow {
        f.annotations(doc, page)?;
    }
    for (id, areas) in links {
        crate::object::set_link(doc, id, &areas)?;
    }
    if !similar.is_empty() {
        let names: Vec<&str> = similar.iter().map(|m| m.font.as_str()).collect();
        doc.warn("font-similar", names.join(", "));
        draft.missing.extend(similar);
    }
    if outside {
        doc.warn("text-overflow", "the text now reaches past the page edge");
    } else if clash {
        doc.warn("text-overflow", "the text now overlaps other content");
    }
    Ok(draft)
}
fn no_room() -> FfError {
    FfError::edit("the next page has no room for these lines")
}
fn cannot_carry() -> FfError {
    FfError::edit("the font or colour of this text can’t be used on another page")
}
/// Names from the resources of a page, replaced by what they stand for.
fn unnamed(doc: &mut Doc, page: ObjectId, mut ops: Vec<Operation>) -> Result<Vec<Operation>> {
    let res = doc.resources(page);
    for o in &mut ops {
        let table = match o.operator.as_str() {
            "gs" => "ExtGState",
            "cs" => "ColorSpace",
            // Patterns are made for the place they were on.
            _ if o.operands.iter().any(|x| x.as_name().is_ok()) => return Err(cannot_carry()),
            _ => continue,
        };
        let Some(Object::Name(n)) = o.operands.first().cloned() else {
            continue;
        };
        if table == "ColorSpace" && matches!(&n[..], b"DeviceGray" | b"DeviceRGB" | b"DeviceCMYK") {
            continue;
        }
        let found = doc.sub(&res, table).and_then(|d| d.get(&n).ok()).cloned();
        o.operands[0] = match found.ok_or_else(cannot_carry)? {
            Object::Reference(id) => Object::Reference(id),
            direct => Object::Reference(doc.d.add_object(direct)),
        };
    }
    Ok(ops)
}
/// The first line without room above the lower edge of the text on its page. Nothing when other text follows closely.
fn cut_at(c: &Contents, all: &[Block], k: usize, geo: &PageGeo, lines: &[Line]) -> Option<usize> {
    let b = &all[k];
    let page = geo.crop;
    if b.angle.abs() > 0.002 || !b.home.is_empty() {
        return None;
    }
    let me = b.bounds();
    let last = b.rows.last()?;
    let own = last.y - 0.22 * last.size;
    let high = page[3] - page[1];
    let mut floor = page[1] + (me[0] - page[0]).min(page[2] - me[2]).min(own - page[1]).max(0.0);
    for (i, o) in all.iter().enumerate() {
        let q = o.user_bounds();
        if i == k || q[0] >= me[2] || q[2] <= me[0] || q[3] > last.y {
            continue;
        }
        // Page numbers and footnotes may stand below; any other text would be read before the rest.
        let foot = o.rows.len() == 1 && q[1] < page[1] + 0.1 * high || o.size() < 0.9 * b.size();
        if !foot || last.y - o.rows[0].y < 1.6 * b.leading.max(b.size()) {
            return None;
        }
        floor = floor.max(q[3] + 0.3 * o.size());
    }
    // Text in a frame or a table cell belongs there.
    let framed = |q: &[f64; 4]| {
        q[0] <= me[0] + 0.5 && q[2] >= me[2] - 0.5 && q[1] <= own && q[3] >= me[1] && q[1] > page[1] + 0.12 * high
    };
    let ruled = |q: &[f64; 4]| q[0] < me[2] && q[2] > me[0] && q[1] <= own && q[3] > own - b.leading.max(b.size());
    if c.shapes.iter().any(|s| framed(&s.bounds))
        || c.pictures
            .iter()
            .any(|p| framed(&p.matrix.bounds([0.0, 0.0, 1.0, 1.0])))
        || c.edges.iter().any(|q| ruled(q) && q[3] - q[1] < 1.0)
    {
        return None;
    }
    let things = c.pictures.iter().map(|p| p.matrix.bounds([0.0, 0.0, 1.0, 1.0]));
    for q in things.chain(c.shapes.iter().map(|s| s.bounds)) {
        if q[0] < me[2] && q[2] > me[0] && q[3] <= own {
            floor = floor.max(q[3]);
        }
    }
    // What stood there before still has its place.
    let floor = floor.min(own) - 0.05;
    Some(
        lines
            .iter()
            .position(|l| l.y - 0.22 * l.size < floor)
            .unwrap_or(lines.len())
            .max(1),
    )
}
/// Lines that join a paragraph take its look, so it has to be the one they have.
fn same_look(doc: &Doc, q: &Request, c: &Contents, b: &Block, ed: &Editor, g: &[Glyph]) -> Result<()> {
    let Some(n) = q.next else { return Ok(()) };
    let page = doc.page(q.page + 1)?;
    let there = walk::walk(doc, page)?;
    let all = block::blocks(&there, &doc.geo(page)?);
    let a = n
        .block
        .and_then(|k| all.get(k))
        .filter(|a| a.text() == n.old)
        .ok_or_else(stale)?;
    let s = &there.shows[a.rows[0].items[0].show];
    let fits = |x: &Glyph| {
        let l = &ed.looks[x.look];
        let o = &c.shows[l.show];
        *l == (Look {
            show: l.show,
            ..Look::of(b, (0, 0))
        }) && font::family(&o.font.name) == font::family(&s.font.name)
            && o.font.style.bold == s.font.style.bold
            && o.font.style.italic == s.font.style.italic
            && (em(o) - em(s)).abs() < 0.02 * em(s)
            && o.at.fill == s.at.fill
    };
    if g.iter().filter(|x| !x.space() && x.text != "\n").all(fits) {
        Ok(())
    } else {
        Err(FfError::edit(
            "these lines look different from that paragraph; put them above it instead",
        ))
    }
}
/// The part of a change that belongs to the following page.
enum Onward {
    /// The text from a character on, which begins another paragraph.
    Join(String),
    Above(Box<Above>),
}
/// Finished lines for the following page.
struct Above {
    page: ObjectId,
    before: Contents,
    patches: Vec<Patch>,
    touched: Touched,
    follow: Option<crate::object::Follow>,
    changed: Area,
}
impl Onward {
    fn finish(self, doc: &mut Doc, q: &Request, n: &NextPage) -> Result<(Area, Vec<MissingFont>)> {
        match self {
            Onward::Join(text) => {
                let text = format!("{text} {}", n.old);
                let r = Request {
                    page: q.page + 1,
                    block: n.block.ok_or_else(stale)?,
                    linked: &[],
                    old: &n.old,
                    text: &text,
                    styles: &[],
                    align: None,
                    leading: None,
                    area: None,
                    substitute: q.substitute,
                    push: true,
                    fit: TextFit::Wrap,
                    next: None,
                };
                rewrite(doc, &r, true).map(|d| (d.changed, d.missing))
            }
            Onward::Above(mut a) => {
                let patches = std::mem::take(&mut a.patches);
                checked(doc, a.page, &a.before, &a.touched, |doc| apply(doc, a.page, patches))?;
                if let Some(f) = &a.follow {
                    f.annotations(doc, a.page)?;
                }
                Ok((a.changed, vec![]))
            }
        }
    }
}
impl Editor<'_> {
    /// Lines under and through a line of text, drawn where `m` leads.
    fn rules(&self, gs: &[Glyph], real: &[f64], y: f64, m: Matrix) -> Result<Vec<Operation>> {
        let mut out = vec![];
        for pick in [|l: &Look| l.under, |l: &Look| l.strike] {
            let mut i = 0;
            while i < gs.len() {
                let look = &self.looks[gs[i].look];
                let Some(d) = pick(look) else {
                    i += 1;
                    continue;
                };
                let mut j = i;
                while j < gs.len() && pick(&self.looks[gs[j].look]) == Some(d) {
                    j += 1;
                }
                let (x0, x1) = reach(&real[i..j], &gs[i..j]);
                let hex = match (self.c.shapes.get(d.shape), &look.colour) {
                    (_, Some(h)) => h.clone(),
                    (Some(s), _) => {
                        if s.filled {
                            s.at.fill.to_string()
                        } else {
                            s.at.stroke.to_string()
                        }
                    }
                    _ => self.c.shows[look.show].at.fill.to_string(),
                };
                out.push(op("q", vec![]));
                out.push(matrix_ops("cm", m));
                out.extend(colour_ops(if hex.is_empty() { "#000000" } else { &hex })?);
                out.push(op(
                    "re",
                    [x0, y + d.y - d.thick / 2.0, x1 - x0, d.thick].map(r5).to_vec(),
                ));
                out.push(op("f", vec![]));
                out.push(op("Q", vec![]));
                i = j;
            }
        }
        Ok(out)
    }
    /// Sets lines above a paragraph of the following page and makes room for them there.
    #[allow(clippy::too_many_arguments)]
    fn above(
        &mut self,
        doc: &mut Doc,
        q: &Request,
        n: &NextPage,
        all: &[Block],
        geo: &PageGeo,
        from: ObjectId,
        g: &[Glyph],
        rest: &[Line],
    ) -> Result<Above> {
        let page = doc.page(q.page + 1)?;
        let there = doc.geo(page)?;
        if there.rotation != geo.rotation || (there.unit - geo.unit).abs() > 1e-6 {
            return Err(FfError::edit("the next page is turned or measured differently"));
        }
        let c = walk::walk(doc, page)?;
        let others = block::blocks(&c, &there);
        let anchor = match n.block {
            Some(k) => Some((k, others.get(k).filter(|a| a.text() == n.old).ok_or_else(stale)?)),
            None if others.is_empty() => None,
            None => return Err(stale()),
        };
        if anchor.is_some_and(|(_, a)| a.angle.abs() > 0.002) {
            return Err(FfError::edit("that paragraph is turned"));
        }
        let cap = |r: &Row| r.y + 0.75 * r.size;
        // On an empty page the text begins as high as it does here.
        let top = match anchor {
            Some((_, a)) => cap(&a.rows[0]),
            None => all.iter().map(|b| cap(&b.rows[0])).fold(f64::MIN, f64::max) - geo.crop[3] + there.crop[3],
        };
        let me = all[q.block].user_bounds();
        let dx = match anchor {
            // A heading in the middle doesn't show where text begins.
            Some((_, a)) if matches!(a.align, TextAlign::Centre) || a.align == TextAlign::Right && !self.b.rtl => {
                there.crop[0] - geo.crop[0]
            }
            Some((_, a)) if self.b.rtl => a.user_bounds()[2] - me[2],
            Some((_, a)) => a.user_bounds()[0].max(a.left) - me[0],
            None => there.crop[0] - geo.crop[0],
        };
        let dy = top - 0.75 * rest[0].size - rest[0].y;
        self.away = Some(from);
        let mut ops = vec![];
        let mut area = [f64::MAX, f64::MAX, f64::MIN, f64::MIN];
        for l in rest.iter().filter(|l| !l.glyphs.is_empty()) {
            let gs = &g[l.glyphs.clone()];
            let mut order: Vec<usize> = (0..gs.len()).collect();
            order.sort_by(|a, b| l.real[*a].total_cmp(&l.real[*b]));
            let ink: Vec<Glyph> = order.iter().map(|k| gs[*k].clone()).collect();
            let pens: Vec<f64> = order.iter().map(|k| l.real[*k] + dx).collect();
            let real: Vec<f64> = l.real.iter().map(|x| x + dx).collect();
            let y = l.y + dy;
            let look = self.c.shows[self.looks[gs[0].look].show].at.look.clone();
            ops.push(op("q", vec![]));
            ops.extend(unnamed(doc, from, look.states.clone())?);
            ops.extend(look.lines.clone());
            ops.push(op("BT", vec![]));
            ops.extend(self.paint(doc, &ink, &pens, y, Matrix::ID, "")?);
            ops.push(op("ET", vec![]));
            ops.push(op("Q", vec![]));
            ops.extend(self.rules(gs, &real, y, Matrix::ID)?);
            let (a, z) = reach(&real, gs);
            area = [
                area[0].min(a),
                area[1].min(y - 0.22 * l.size),
                area[2].max(z),
                area[3].max(y + 0.75 * l.size),
            ];
        }
        self.away = None;
        let last = rest.last().map_or(0.0, |l| l.y) + dy;
        let mut patches = vec![Patch::after(&[], ops)];
        let (mut touched, mut follow) = (Touched::default(), None);
        if let Some((k, a)) = anchor {
            // The distance paragraphs have on that page, or a little more than between lines.
            let below = others
                .iter()
                .map(|o| a.rows[a.rows.len() - 1].y - o.rows[0].y)
                .filter(|d| *d > 0.0 && *d <= 3.0 * a.leading)
                .fold(f64::MAX, f64::min);
            // Tall letters reach further up.
            let tall = 0.75 * (a.size() - self.b.size()).max(0.0);
            let gap = tall
                + if below == f64::MAX {
                    1.5 * self.b.leading
                } else {
                    below.max(a.leading)
                };
            let f =
                crate::object::make_room_above(&c, &others, k, &there, a.rows[0].y - last + gap).ok_or_else(no_room)?;
            patches.extend(f.patches(&c, &others)?);
            f.touch(&others, &mut touched);
            follow = Some(f);
        }
        let page_box = there.crop;
        let covered = others.iter().enumerate().any(|(k, o)| {
            let z = o.user_bounds();
            !follow.as_ref().is_some_and(|f| f.blocks.contains(&k))
                && area[0] < z[2] - 0.5
                && area[2] > z[0] + 0.5
                && area[1] < z[3] - 0.25 * o.size()
                && area[3] > z[1] + 0.3 * o.size()
        });
        if covered || area[0] < page_box[0] || area[1] < page_box[1] || area[2] > page_box[2] {
            return Err(no_room());
        }
        Ok(Above {
            page,
            before: c,
            patches,
            touched,
            follow,
            changed: there.user_to_area(page_box),
        })
    }
}
/// Left and right end of some glyphs on the page.
fn reach(real: &[f64], g: &[Glyph]) -> (f64, f64) {
    real.iter().zip(g).fold((f64::MAX, f64::MIN), |(a, b), (x, g)| {
        (a.min(*x), if g.space() { b.max(*x) } else { b.max(x + g.advance) })
    })
}
/// Finds the real place of every glyph.
fn place(b: &Block, g: &[Glyph], lines: &mut [Line]) {
    for l in lines {
        if let Some(r) = l.kept {
            l.real = b.rows[r].items.iter().map(|i| i.real).collect();
        }
        let gs = &g[l.glyphs.clone()];
        let texts: Vec<&str> = gs.iter().map(|g| g.text.as_str()).collect();
        if !b.rtl && !texts.iter().any(|t| t.chars().any(bidi::is_rtl)) {
            if l.kept.is_none() {
                l.real = l.x.clone();
            }
            continue;
        }
        l.against = bidi::against(&texts, b.rtl);
        // Which side a bracket stands on was settled over the whole paragraph, and its shape follows that.
        for (a, g) in l.against.iter_mut().zip(gs) {
            if let Some(back) = g.turned {
                *a = back != b.rtl;
            }
        }
        if l.kept.is_none() {
            let mut v: Vec<[f64; 2]> = l.x.iter().zip(gs).map(|(x, g)| [*x, x + g.advance]).collect();
            bidi::mirror(&mut v, &l.against, b.rtl, true);
            l.real = v.iter().map(|v| v[0]).collect();
        }
    }
}
/// Where a glyph of a line starts, and the end of the line's last visible glyph.
fn starts(b: &Block, g: &[Glyph], l: &Line) -> (Vec<f64>, f64) {
    let x: Vec<f64> = match l.kept {
        Some(r) => b.rows[r].items.iter().map(|i| i.x).collect(),
        None => l.x.clone(),
    };
    let end = match (l.kept, x.last()) {
        (Some(r), _) => b.rows[r].right(),
        (_, Some(x)) => x + g[l.glyphs.start + l.x.len() - 1].advance,
        _ => b.left,
    };
    (x, end)
}
/// Positions of every character on the page, for the caret.
fn carets(b: &Block, geo: &PageGeo, g: &[Glyph], lines: &[Line], places: &[usize]) -> Vec<TextLine> {
    let (to_user, down) = (turn(b.angle), geo.to_display());
    // Text that is shown elsewhere has no place here.
    let all = places.last().map_or(0, |p| p + 1);
    let total = g.last().map_or(all, |q| {
        places.get(q.at + q.text.chars().count()).copied().unwrap_or(all)
    });
    let unit = |at: usize| places.get(at).copied().unwrap_or(total);
    lines
        .iter()
        .enumerate()
        .map(|(n, l)| {
            let stop = lines.get(n + 1).map_or(g.len(), |m| m.glyphs.start);
            let (x, end) = starts(b, g, l);
            // Glyphs with text, and where each begins; what follows the visible part trails after it.
            let mut spots: Vec<(usize, f64)> = vec![];
            let mut pen = end;
            for (i, q) in g[l.glyphs.start..stop].iter().enumerate() {
                let at = x.get(i).copied().unwrap_or(pen);
                if i >= x.len() {
                    pen = at + q.advance;
                }
                if !q.text.is_empty() {
                    spots.push((l.glyphs.start + i, at));
                }
            }
            let origin = spots.first().map_or(end, |s| s.1) * if b.rtl { -1.0 } else { 1.0 };
            let (from, to) = (
                g.get(l.glyphs.start).map_or(total, |q| unit(q.at)),
                g.get(stop).map_or(total, |q| unit(q.at)),
            );
            // In reading order first; the real place follows from the direction of each part.
            let texts: Vec<&str> = spots.iter().map(|s| g[s.0].text.as_str()).collect();
            let turned = if b.rtl || l.against.contains(&true) {
                bidi::against(&texts, b.rtl)
            } else {
                vec![false; spots.len()]
            };
            let mut chars = Vec::with_capacity(to - from);
            for (i, (k, at)) in spots.iter().enumerate() {
                let visible = k - l.glyphs.start < x.len();
                let after = match spots.get(i + 1) {
                    Some(s) if visible && s.0 - l.glyphs.start >= x.len() => end,
                    Some(s) => s.1,
                    None => pen.max(if visible { end } else { *at }),
                };
                let m = g[*k].text.chars().count();
                let place = |x: f64| {
                    let mut x = x;
                    if turned[i] {
                        let s = (0..i).rev().find(|j| !turned[*j]).map_or(0, |j| j + 1);
                        let e = (i..spots.len()).find(|j| !turned[*j]).unwrap_or(spots.len());
                        x = spots[s].1 + spots.get(e).map_or(end, |s| s.1) - x;
                    }
                    if b.rtl {
                        -x
                    } else {
                        x
                    }
                };
                for c in 0..m {
                    let x = |c: usize| place(at + (after - at) * c as f64 / m as f64);
                    let part = |c: usize| ((x(c) - origin) * geo.unit) as f32;
                    chars.push([part(c), part(c + 1)]);
                    // The second half of a pair of units has no width of its own.
                    let u = unit(g[*k].at + c + 1) - unit(g[*k].at + c);
                    chars.extend((1..u).map(|_| [part(c + 1); 2]));
                }
            }
            let (ux, uy) = to_user.apply(origin, l.y);
            let (px, py) = down.apply(ux, uy);
            TextLine {
                from,
                to,
                x: px as f32,
                y: py as f32,
                up: (0.93 * l.size * geo.unit) as f32,
                down: (0.22 * l.size * geo.unit) as f32,
                chars,
            }
        })
        .collect()
}
/// The box around the lines, as displayed.
fn drawn(b: &Block, geo: &PageGeo, g: &[Glyph], lines: &[Line]) -> Area {
    let mut r = [f64::MAX, f64::MAX, f64::MIN, f64::MIN];
    for l in lines {
        let (from, end) = if l.real.is_empty() {
            let x = if b.rtl { -b.left } else { b.left };
            (x, x)
        } else {
            reach(&l.real, &g[l.glyphs.clone()])
        };
        r = [
            r[0].min(from),
            r[1].min(l.y - 0.22 * l.size),
            r[2].max(end),
            r[3].max(l.y + 0.93 * l.size),
        ];
    }
    geo.user_to_area(turn(b.angle).bounds(r))
}
/// New boxes for links whose words moved.
fn link_moves(doc: &Doc, page: ObjectId, ed: &Editor, g: &[Glyph], lines: &[Line]) -> Vec<(ObjectId, Vec<[f64; 4]>)> {
    let mut out = vec![];
    let to_user = turn(ed.b.angle);
    let annots = doc
        .dict(page)
        .ok()
        .and_then(|d| doc.key(d, "Annots"))
        .and_then(|a| a.as_array().ok())
        .cloned()
        .unwrap_or_default();
    for a in annots {
        let Ok(id) = a.as_reference() else { continue };
        let Ok(d) = doc.dict(id) else { continue };
        if doc.key(d, "Subtype").and_then(|s| s.as_name().ok()) != Some(b"Link") {
            continue;
        }
        let areas = link_areas(doc, d);
        let inside = |at: (usize, usize)| {
            let (row, i) = (&ed.b.rows[at.0], &ed.b.rows[at.0].items[at.1]);
            let (x, y) = to_user.apply(i.real + i.advance / 2.0, row.y + 0.3 * row.size);
            areas.iter().any(|r| x > r[0] && x < r[2] && y > r[1] && y < r[3])
        };
        let held: Vec<usize> = (0..g.len()).filter(|k| g[*k].from.is_some_and(inside)).collect();
        let (Some(&a), Some(&z)) = (held.first(), held.last()) else {
            continue;
        };
        let touched = lines
            .iter()
            .any(|l| l.kept.is_none() && l.glyphs.start <= z && l.glyphs.end > a);
        if !touched {
            continue;
        }
        let boxes = lines
            .iter()
            .filter_map(|l| {
                let (s, e) = (l.glyphs.start.max(a), l.glyphs.end.min(z + 1));
                if s >= e {
                    return None;
                }
                let (x0, x1) = reach(&l.real[s - l.glyphs.start..e - l.glyphs.start], &g[s..e]);
                Some(to_user.bounds([x0, l.y - 0.2 * l.size, x1, l.y + 0.9 * l.size]))
            })
            .collect::<Vec<_>>();
        if !boxes.is_empty() {
            out.push((id, boxes));
        }
    }
    out
}
fn link_areas(doc: &Doc, d: &Dictionary) -> Vec<[f64; 4]> {
    let q = doc.key(d, "QuadPoints").map(|q| doc.numbers(q)).unwrap_or_default();
    let v: Vec<[f64; 4]> = q
        .as_chunks::<8>()
        .0
        .iter()
        .map(|c| {
            let (x, y) = ([c[0], c[2], c[4], c[6]], [c[1], c[3], c[5], c[7]]);
            let f = |v: [f64; 4], g: fn(f64, f64) -> f64| v.into_iter().reduce(g).unwrap_or(0.0);
            [f(x, f64::min), f(y, f64::min), f(x, f64::max), f(y, f64::max)]
        })
        .collect();
    if v.is_empty() {
        doc.rect_of(d, "Rect").into_iter().collect()
    } else {
        v
    }
}
