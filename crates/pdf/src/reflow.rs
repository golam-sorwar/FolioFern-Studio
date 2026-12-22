//! Rewrites a paragraph: new words, looks and widths, with the document's own fonts wherever possible.
use crate::{
    block::{self, em, joins_without_space, turn, Block, Row, Rule},
    doc::Doc,
    edit::{apply, Patch},
    font::{self, Fonts, Style as Face},
    geom::Matrix,
    walk::{self, Contents, Font},
};
use ff_core::{Area, FfError, Result, TextAlign, TextStyle};
use lopdf::{content::Operation, Dictionary, Object, ObjectId};
use std::{collections::HashMap, rc::Rc};

pub struct Request<'a> {
    pub page: usize,
    pub block: usize,
    pub old: &'a str,
    pub text: &'a str,
    pub styles: &'a [TextStyle],
    pub align: Option<TextAlign>,
    pub leading: Option<f32>,
    pub area: Option<Area>,
    pub substitute: bool,
    pub push: bool,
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
}
impl Look {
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
}
struct Line {
    glyphs: std::ops::Range<usize>,
    /// Set when the original row can stay exactly as it is.
    kept: Option<usize>,
    y: f64,
    x: Vec<f64>,
    size: f64,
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
    similar: Vec<String>,
}

impl Editor<'_> {
    fn look(&mut self, l: Look) -> usize {
        self.looks.iter().position(|x| *x == l).unwrap_or_else(|| {
            self.looks.push(l);
            self.looks.len() - 1
        })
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
        l.size.unwrap_or(self.c.shows[l.show].size)
    }
    fn em(&self, l: &Look) -> f64 {
        self.size(l) * self.uy(l)
    }
    /// Offset from the row's baseline, for raised and lowered text.
    fn lift(&self, l: &Look) -> f64 {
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
    fn exact(&mut self, doc: &Doc, l: &Look, text: &str) -> Option<Source> {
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
        let f = font::installed(&name, bold, italic, text).map(|f| self.fonts.install(f));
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
            while j < cells.len() && cells[j].look == cells[i].look && !cells[j].text.chars().all(char::is_whitespace) {
                j += 1;
            }
            let l = self.looks[cells[i].look].clone();
            let need: Vec<usize> = (i..j)
                .filter(|&k| {
                    let c = &cells[k];
                    l.new_font() || c.from.is_none() && !c.text.chars().all(|ch| self.own(doc, &l, ch))
                })
                .collect();
            for c in cells[i..j].iter_mut() {
                c.face = Some(Source::Own);
            }
            if !need.is_empty() {
                let text: String = need.iter().map(|&k| cells[k].text.as_str()).collect();
                if let Some(s) = self.exact(doc, &l, &text) {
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
                    // Fails here, before anything is changed, when no font has a character.
                    let faces = self.fonts.faces(&word, st)?;
                    let mut at = 0;
                    for c in cells[i..j].iter_mut() {
                        c.face = Some(Source::Face(faces[at.min(faces.len() - 1)]));
                        at += c.text.chars().count();
                    }
                    let known = plain_match(&name, st);
                    if !known && !self.similar.contains(&name) {
                        self.similar.push(name);
                    }
                }
            }
            i = j;
        }
        Ok(())
    }

    fn glyphs(&mut self, cells: &[Cell]) -> Result<Vec<Glyph>> {
        let mut out: Vec<Glyph> = vec![];
        let mut i = 0;
        while i < cells.len() {
            let c = &cells[i];
            let l = self.looks[c.look].clone();
            let s = &self.c.shows[l.show];
            let (size, th, ux) = (self.size(&l), s.stretch, self.ux(&l));
            // Letter spacing grows with the letters.
            let tc = s.char_space * size / s.size;
            let wide = |w: f64| ((w / 1000.0 * size + tc) * th * ux).max(0.0);
            let mut put = |text: String, ink: Ink, advance: f64| {
                out.push(Glyph {
                    text,
                    look: c.look,
                    from: c.from,
                    ink,
                    advance,
                });
            };
            if c.text == "\n" {
                put("\n".into(), Ink::None, 0.0);
                i += 1;
                continue;
            }
            if c.text.chars().all(char::is_whitespace) {
                let code = s.font.encode(' ').filter(|_| !l.new_font());
                let mut w = code.map(|k| s.font.width(k)).filter(|w| *w > 1.0).unwrap_or(250.0);
                w = w / 1000.0 * size + tc;
                if !s.font.is_wide() && code == Some(32) {
                    w += s.word_space * size / s.size;
                }
                // Kept text keeps the spacing its own row uses.
                let real = code.filter(|k| s.font.width(*k) > 1.0);
                put(
                    " ".into(),
                    real.map_or(Ink::None, |code| Ink::Code { font: None, code }),
                    (w * th * ux).max(0.0),
                );
                i += 1;
                continue;
            }
            match c.face.clone().unwrap_or(Source::Own) {
                Source::Own => {
                    let kept = c.from.map(|(r, k)| &self.b.rows[r].items[k]);
                    match kept.and_then(|k| k.code) {
                        Some(code) => put(c.text.clone(), Ink::Code { font: None, code }, wide(s.font.width(code))),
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
                    // Neighbouring characters are shaped together.
                    let mut j = i;
                    let mut t = String::new();
                    while j < cells.len()
                        && cells[j].look == c.look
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
        Ok(out)
    }

    /// Distance the original leaves between two neighbours beyond their advance, or None if they were apart.
    fn kern(&self, a: &Glyph, b: &Glyph) -> Option<f64> {
        let ((r, i), (q, j)) = (a.from?, b.from?);
        if r != q || j != i + 1 || matches!(a.ink, Ink::Shaped { .. }) || matches!(b.ink, Ink::Shaped { .. }) {
            return None;
        }
        let (x, y) = (&self.b.rows[r].items[i], &self.b.rows[q].items[j]);
        let k = self.em(&self.looks[a.look]) / em(&self.c.shows[x.show]);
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
        let same = g.len() >= at + n
            && g[at..at + n].iter().enumerate().all(|(k, x)| {
                let l = &self.looks[x.look];
                x.from == Some((r, k))
                    && !matches!(x.ink, Ink::Shaped { .. })
                    && !matches!(&x.ink, Ink::Code { font: Some(_), .. })
                    && l.show == row.items[k].show
                    && l.size.is_none()
                    && l.colour.is_none()
                    && l.under == row.items[k].under
                    && l.strike == row.items[k].strike
            });
        let end = at + n;
        // The row must also end where it did: at a space, a forced break or a hyphen.
        (same && (end == g.len() || g[end].space() || g[end].text == "\n" || joins_without_space(row))).then_some(end)
    }
}

impl Editor<'_> {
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

/// The bundled faces have the measurements of these families, so using them is not a visible change.
fn plain_match(name: &str, _: Face) -> bool {
    let f = font::family(name);
    f.starts_with("liberation") || f.starts_with("notosansbengali")
}

struct Column {
    left: f64,
    right: f64,
}
/// Room for text to grow before it meets the page margin, a drawn line or other text.
fn column(c: &Contents, all: &[Block], k: usize, crop: [f64; 4]) -> Column {
    let b = &all[k];
    let e = b.size();
    let me = b.bounds();
    let page = turn(-b.angle).bounds(crop);
    let mut right = page[2] - (me[0] - page[0]).clamp(0.5 * e, 0.15 * (page[2] - page[0]));
    let mut peers = f64::MIN;
    for (i, o) in all.iter().enumerate() {
        if i == k || (o.angle - b.angle).abs() > 0.002 {
            continue;
        }
        let q = o.bounds();
        if (o.left - b.left).abs() < 0.5 * e || (o.first - b.left).abs() < 0.5 * e {
            peers = peers.max(q[2]);
        }
        if q[0] > me[2] - 0.2 * e && q[1] < me[3] - 0.2 * e && q[3] > me[1] + 0.2 * e {
            right = right.min(q[0] - 0.8 * e);
        }
    }
    if peers > me[2] && peers < right {
        right = peers;
    }
    for e2 in &c.edges {
        let q = turn(-b.angle).bounds(*e2);
        if q[2] - q[0] > 0.5 {
            continue;
        }
        if q[1] > me[1] + 0.3 * e || q[3] < me[3] - 0.3 * e {
            continue;
        }
        for x in [q[0], q[2]] {
            if x > me[2] {
                right = right.min(x - 0.25 * e);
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
fn lay_out(
    ed: &Editor,
    g: &[Glyph],
    align: TextAlign,
    left: f64,
    right: f64,
    indent: f64,
    top: f64,
    leading: Option<f64>,
    keep: bool,
) -> Vec<Line> {
    let b = ed.b;
    let mut out: Vec<Line> = vec![];
    let mut at = 0;
    let old = b.size();
    let mut fresh = true;
    let squeezes = ed.squeezes();
    let width = |r: usize| right - left - if r == 0 { indent } else { 0.0 };
    loop {
        let r = out.len();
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
                    if let Some(k) = ed.kern(&g[i - 1], &g[i]) {
                        let gap = g[i - 1].space() || g[i].space();
                        // Stretched spaces belong to the old line, not to the words.
                        let tab = g[i - 1].space() && k > 1.2 * old;
                        if !gap || tab && b.rows.len() == 1 {
                            pen += k;
                        }
                    }
                    if tabbed(ed, g, i) && b.rows.len() == 1 && align != TextAlign::Justify {
                        // Columns inside one row stay where they were while there is room.
                        if let Some((q, j)) = g[i].from {
                            pen = f64::max(pen, b.rows[q].items[j].x - left - if r == 0 { indent } else { 0.0 });
                        }
                    }
                }
                let w = g[i].advance;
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
                } else if (g[i].text == "-" || g[i].text == "\u{AD}" || ideograph(&g[i].text))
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
            None => top,
            Some(p) => {
                let natural = match (b.rows.get(r - 1), b.rows.get(r)) {
                    (Some(p), Some(q)) => p.y - q.y,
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
            x,
            size,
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
            let (size, th, ux) = (self.size(&l), s.stretch, self.ux(&l));
            // The original's own scale and slant, turned back to the page's axes.
            let m = s.matrix.0;
            let lin = Matrix([m[0], m[1], m[2], m[3], 0.0, 0.0]);
            let (px, py) = turn(self.b.angle).apply(x[i], y + self.lift(&l));
            let tm = lin.then(Matrix::translate(px, py)).then(inv);
            let want = l.colour.clone().unwrap_or_else(|| format!("={}", l.show));
            if want != colour && !self.same_fill(&want, &colour) {
                out.extend(match &l.colour {
                    Some(h) => colour_ops(h)?,
                    None => self.fill_ops(l.show)?,
                });
                colour = want;
            }
            let font = match &g[i].ink {
                Ink::Code {
                    font: Some((id, _)), ..
                } => Object::Reference(*id),
                Ink::Shaped { face, .. } => Object::Reference(self.fonts.object(doc, *face)),
                _ => Object::Name(s.font_key.clone()),
            };
            out.push(op("Tf", vec![font, r5(size)]));
            out.push(op("Tz", vec![r5(th * 100.0)]));
            out.push(op("Tr", vec![s.mode.into()]));
            out.push(matrix_ops("Tm", tm));
            let per = |d: f64| Object::Real((-d * 1000.0 / (size * th) * 100.0).round() / 100.0);
            let (mut arr, mut pen, mut rise): (Vec<Object>, f64, f64) = (vec![], 0.0, 0.0);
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
                match arr.last_mut() {
                    Some(Object::String(b, _)) => b.extend(bytes),
                    _ => arr.push(Object::String(bytes, lopdf::StringFormat::Hexadecimal)),
                }
                pen = tx + natural / 1000.0 * size * th;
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

pub fn edit_text(doc: &mut Doc, q: &Request) -> Result<()> {
    let page = doc.page(q.page)?;
    let geo = doc.geo(page)?;
    let c = walk::walk(doc, page)?;
    let all = block::blocks(&c, &geo);
    let b = all.get(q.block).filter(|b| b.text() == q.old).ok_or_else(stale)?;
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
        let v = [crate::object::Item::Text(q.block)];
        return crate::object::delete(doc, q.page, &v);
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
    };

    // Old characters with the glyph each belongs to; None is a space between rows.
    let mut old: Vec<(char, Option<(usize, usize)>)> = vec![];
    for (r, row) in b.rows.iter().enumerate() {
        if r > 0 && !joins_without_space(&b.rows[r - 1]) {
            old.push((' ', None));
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
    let plain = |at: (usize, usize)| {
        let i = &b.rows[at.0].items[at.1];
        Look {
            show: i.show,
            family: None,
            bold: None,
            italic: None,
            size: None,
            colour: None,
            under: i.under,
            strike: i.strike,
        }
    };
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
        looks.push(plain(from.ok_or_else(stale)?));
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
    for st in q.styles {
        for (k, l) in looks.iter_mut().enumerate() {
            if places[k] < st.from || places[k] >= st.to {
                continue;
            }
            let s = &c.shows[l.show];
            restyled = true;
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
                });
                k += m.max(1);
            }
            None => {
                cells.push(Cell {
                    text: n[k].into(),
                    look,
                    from: None,
                    face: None,
                });
                k += 1;
            }
        }
    }
    // A new font turns joined letters back into single ones.
    for cell in &mut cells {
        if ed.looks[cell.look].new_font() && !cell.text.trim().is_empty() {
            cell.from = None;
        }
    }
    ed.choose(doc, &mut cells, q.substitute)?;
    let g = ed.glyphs(&cells)?;

    // The box the text flows in.
    let frame = turn(-b.angle);
    let col = column(&c, &all, q.block, geo.crop);
    let align = q.align.unwrap_or(b.align);
    let single = b.rows.len() == 1;
    let (mut left, mut right) = (b.left.min(if single { b.first } else { b.left }), b.right);
    if !single && align == TextAlign::Left && b.align == align {
        // The true edge lies somewhere before the point where the next word would still have fitted.
        let least = b
            .rows
            .windows(2)
            .map(|w| w[0].right() + w[1].first_word())
            .fold(f64::MAX, f64::min);
        right = right.max(least.min(col.right));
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
    if let Some(a) = &q.area {
        let r = frame.bounds(geo.area_to_user(a));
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
    let lines = lay_out(&ed, &g, align, left, right, indent, top, leading, keep);
    if lines.iter().all(|l| l.kept.is_some()) && lines.len() == b.rows.len() && !restyled {
        return Ok(());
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
        let end = l.x.last().copied().unwrap_or(0.0) + gs.last().map_or(0.0, |g| g.advance);
        let area = to_user.bounds([l.x[0], l.y - 0.2 * l.size, end, l.y + 0.75 * l.size]);
        let fits = |k: [f64; 4]| {
            area[0] >= k[0] - 0.5 && area[1] >= k[1] - 0.5 && area[2] <= k[2] + 0.5 && area[3] <= k[3] + 0.5
        };
        outside |= !fits(geo.crop);
        if s.at.clip.is_none_or(fits) {
            let ops = ed.paint(doc, gs, &l.x, l.y, s.at.ctm, &format!("={host}"))?;
            heads.entry(host).or_default().extend(ops);
        } else if b.home.is_empty() {
            // The place it was painted in is cut off here, so paint it after everything else.
            let ops = ed.paint(doc, gs, &l.x, l.y, Matrix::ID, "")?;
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
        for pick in [|l: &Look| l.under, |l: &Look| l.strike] {
            let mut i = 0;
            while i < gs.len() {
                let look = ed.looks[gs[i].look].clone();
                let Some(d) = pick(&look) else {
                    i += 1;
                    continue;
                };
                let mut j = i;
                while j < gs.len() && pick(&ed.looks[gs[j].look]) == Some(d) {
                    j += 1;
                }
                let (x0, x1) = (l.x[i], l.x[j - 1] + gs[j - 1].advance);
                let hex = match (c.shapes.get(d.shape), &look.colour) {
                    (_, Some(h)) => h.clone(),
                    (Some(s), _) => {
                        if s.filled {
                            s.at.fill.to_string()
                        } else {
                            s.at.stroke.to_string()
                        }
                    }
                    _ => c.shows[look.show].at.fill.to_string(),
                };
                let m = to_user.then(s.at.base.invert().ok_or_else(stale)?);
                tail.push(op("q", vec![]));
                tail.push(matrix_ops("cm", m));
                tail.extend(colour_ops(if hex.is_empty() { "#000000" } else { &hex })?);
                tail.push(op(
                    "re",
                    [x0, l.y + d.y - d.thick / 2.0, x1 - x0, d.thick].map(r5).to_vec(),
                ));
                tail.push(op("f", vec![]));
                tail.push(op("Q", vec![]));
                i = j;
            }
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
    if q.push && !moved && grown > 0.01 {
        follow = crate::object::make_room(&c, &all, q.block, &geo, grown);
    }
    let mut clash = false;
    if !lines.is_empty() {
        let mut me = [f64::MAX, f64::MAX, f64::MIN, f64::MIN];
        for l in lines.iter().filter(|l| l.kept.is_none() && !l.glyphs.is_empty()) {
            let end = l.x.last().copied().unwrap_or(0.0) + g[l.glyphs.end - 1].advance;
            me = [
                me[0].min(l.x[0]),
                me[1].min(l.y - 0.1 * l.size),
                me[2].max(end),
                me[3].max(l.y + 0.6 * l.size),
            ];
        }
        let me = to_user.bounds(me);
        let was = b.user_bounds();
        clash = all.iter().enumerate().any(|(k, o)| {
            let h = |r: [f64; 4]| {
                let z = o.user_bounds();
                r[0] < z[2] - 0.5 && r[2] > z[0] + 0.5 && r[1] < z[3] - 0.25 * o.size() && r[3] > z[1] + 0.3 * o.size()
            };
            k != q.block && follow.as_ref().is_none_or(|f| !f.blocks.contains(&k)) && h(me) && !h(was)
        });
    }
    let links = link_moves(doc, page, &ed, &g, &lines);
    let similar = std::mem::take(&mut ed.similar);
    let fonts = std::mem::take(&mut ed.fonts);
    if !tail.is_empty() {
        patches.push(Patch::after(&b.home, tail));
    }
    if let Some(f) = &follow {
        patches.extend(f.patches(&c, &all)?);
        f.touch(&all, &mut touched);
    }
    checked(doc, page, &c, &touched, |doc| {
        apply(doc, page, patches)?;
        fonts.finish(doc)
    })?;
    doc.drop_actual_text(page)?;
    if let Some(f) = &follow {
        f.annotations(doc, page)?;
    }
    for (id, areas) in links {
        crate::object::set_link(doc, id, &areas)?;
    }
    if !similar.is_empty() {
        doc.warn("font-similar", similar.join(", "));
    }
    if outside {
        doc.warn("text-overflow", "the text now reaches past the page edge");
    } else if clash {
        doc.warn("text-overflow", "the text now overlaps other content");
    }
    Ok(())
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
            let (x, y) = to_user.apply(i.x + i.advance / 2.0, row.y + 0.3 * row.size);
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
                let at = |k: usize| match l.kept {
                    Some(r) => ed.b.rows[r].items[k - l.glyphs.start].x,
                    None => l.x[k - l.glyphs.start],
                };
                Some(to_user.bounds([
                    at(s),
                    l.y - 0.2 * l.size,
                    at(e - 1) + g[e - 1].advance,
                    l.y + 0.9 * l.size,
                ]))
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
        .chunks_exact(8)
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
