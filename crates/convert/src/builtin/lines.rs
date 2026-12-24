//! Paragraphs as lines: where words break, how tabs and alignment place them, and both reading directions.
use super::ink::{Caps, Ink, Look, Op, Rgb, Rule, Run, Seg, Shaped, Stroke, Target};
use ff_core::Result;
use ff_pdf::bidi;
use std::{collections::HashMap, rc::Rc};

#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub enum Align {
    /// The side reading starts from.
    #[default]
    Start,
    End,
    Centre,
    Justify,
    /// Every line is stretched, the last one too.
    Spread,
}
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Spacing {
    Times(f64),
    Exactly(f64),
    AtLeast(f64),
}
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Stop {
    Left,
    Right,
    Centre,
    Decimal,
}
#[derive(Debug, Clone, PartialEq)]
pub struct Tab {
    pub at: f64,
    pub stop: Stop,
    pub leader: Option<char>,
}
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Edge {
    pub width: f64,
    pub colour: Rgb,
    pub rule: Rule,
    /// Room between the line and the text.
    pub gap: f64,
}
/// Something that stands in a line like a letter.
#[derive(Debug, Clone)]
pub struct Inline {
    pub w: f64,
    pub h: f64,
    /// How far it reaches below the baseline.
    pub drop: f64,
    pub ops: Vec<Op>,
}
#[derive(Debug, Clone, PartialEq)]
pub enum Number {
    Page,
    Pages,
    /// The page a named place is on, and what stands there until that is known.
    PageOf(String, String),
    /// The heading a page stands under.
    Section,
}
#[derive(Debug, Clone)]
pub enum Piece {
    Text(String, Rc<Look>),
    Tab(Rc<Look>),
    Break(Rc<Look>),
    Page,
    Column,
    Object(Rc<Inline>),
    Float(Rc<super::flow::Float>),
    Number(Number, Rc<Look>),
    Note(usize, String, Rc<Look>),
    Place(String),
}
#[derive(Debug, Clone)]
pub struct Para {
    pub pieces: Vec<Piece>,
    pub align: Align,
    pub left: f64,
    pub right: f64,
    /// Extra indent of the first line; below zero for a hanging one.
    pub first: f64,
    pub before: f64,
    pub after: f64,
    pub line: Spacing,
    pub tabs: Vec<Tab>,
    /// Distance between the stops that are always there.
    pub tab: f64,
    pub rtl: bool,
    pub keep_next: bool,
    pub keep_lines: bool,
    pub new_page: bool,
    pub widow: bool,
    pub back: Option<Rgb>,
    /// Top, right, bottom, left and between paragraphs that look alike.
    pub edges: [Option<Edge>; 5],
    /// No room between paragraphs of the same style.
    pub contextual: bool,
    pub style: Rc<str>,
    pub level: Option<usize>,
    /// Look of the paragraph's end, which gives an empty paragraph its height.
    pub end: Rc<Look>,
    /// Text stays on one line whatever its length.
    pub single: bool,
    /// Lines after the first get a small mark in this colour, which is drawn and never becomes text.
    pub hook: Option<Rgb>,
}
impl Default for Para {
    fn default() -> Self {
        Self {
            pieces: vec![],
            align: Align::Start,
            left: 0.0,
            right: 0.0,
            first: 0.0,
            before: 0.0,
            after: 0.0,
            line: Spacing::Times(1.0),
            tabs: vec![],
            tab: 36.0,
            rtl: false,
            keep_next: false,
            keep_lines: false,
            new_page: false,
            widow: false,
            back: None,
            edges: [None; 5],
            contextual: false,
            style: "".into(),
            level: None,
            end: Rc::new(Look::default()),
            single: false,
            hook: None,
        }
    }
}
/// What page numbers stand for while lines are made.
#[derive(Debug, Clone, Default)]
pub struct Env {
    pub page: String,
    pub pages: String,
    pub places: HashMap<String, String>,
    pub section: String,
}

#[derive(Debug, Clone)]
enum Kind {
    Word,
    Space,
    /// A place where a word may be divided.
    Soft,
    Tab,
    Break,
    Page,
    Column,
    Object(Rc<Inline>),
    Place(String),
}
#[derive(Debug, Clone)]
pub struct Atom {
    kind: Kind,
    w: f64,
    up: f64,
    down: f64,
    look: Rc<Look>,
    /// Shaped letters, their face and size.
    text: Option<Glyphs>,
    brk: bool,
    note: Option<usize>,
    rtl: bool,
}
impl Atom {
    /// Whether this is the next piece of the same word.
    fn follows(&self, b: &Self) -> bool {
        let same = |g: &Glyphs, h: &Glyphs| {
            g.face == h.face && g.size == h.size && g.shaped.marks.len() + h.shaped.marks.len() < 4 * PIECE
        };
        matches!(self.kind, Kind::Word)
            && Rc::ptr_eq(&self.look, &b.look)
            && self.rtl == b.rtl
            && self.note == b.note
            && matches!((&self.text, &b.text), (Some(g), Some(h)) if same(g, h))
    }
}
/// Letters in one piece of a very long word.
const PIECE: usize = 256;
fn pieces(s: Rc<Shaped>) -> Vec<Rc<Shaped>> {
    if s.marks.len() <= 2 * PIECE {
        return vec![s];
    }
    let mut cuts = vec![0];
    for (i, t) in s.texts.iter().enumerate() {
        if !t.is_empty() && i >= cuts[cuts.len() - 1] + PIECE {
            cuts.push(i);
        }
    }
    cuts.push(s.marks.len());
    let part = |c: &[usize]| {
        let marks = s.marks[c[0]..c[1]].to_vec();
        Rc::new(Shaped {
            width: marks.iter().map(|m| m.step as f64).sum::<f64>() / 1000.0,
            texts: s.texts[c[0]..c[1]].to_vec(),
            marks,
        })
    };
    cuts.windows(2).map(part).collect()
}
#[derive(Debug, Clone)]
struct Glyphs {
    shaped: Rc<Shaped>,
    face: usize,
    size: f64,
    thick: bool,
    slant: bool,
}
/// Why a line ended.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum End {
    Wrap,
    Break,
    Page,
    Column,
    Para,
}
#[derive(Debug, Clone)]
pub struct Line {
    pub h: f64,
    pub base: f64,
    /// Right end of what is on it, and the room it had.
    pub used: f64,
    pub ops: Vec<Op>,
    pub notes: Vec<usize>,
    pub end: End,
    /// The atom the next line starts with.
    pub next: usize,
}

fn wide(c: char) -> bool {
    matches!(c, '\u{2E80}'..='\u{A4CF}' | '\u{F900}'..='\u{FAFF}' | '\u{FE30}'..='\u{FE4F}' | '\u{FF00}'..='\u{FFEF}' | '\u{20000}'..='\u{3FFFF}')
}
/// Marks that may not start a line.
fn closes(c: char) -> bool {
    "、。，．：；！？）］｝」』】〉》〕ー々ぁぃぅぇぉっゃゅょゎァィゥェォッャュョヮ・％".contains(c)
}
fn opens(c: char) -> bool {
    "（［｛「『【〈《〔".contains(c)
}
fn spaces(c: char) -> bool {
    matches!(c, ' ' | '\u{1680}' | '\u{2000}'..='\u{2006}' | '\u{2008}'..='\u{200A}' | '\u{205F}' | '\u{3000}')
}
/// Pieces of a text between which a line may end: the piece, whether it is a space, and whether a line may end after it.
fn chunks(t: &str) -> Vec<(String, bool, bool)> {
    let c: Vec<char> = t.chars().collect();
    let mut out: Vec<(String, bool, bool)> = vec![];
    let mut fresh = true;
    for (i, &ch) in c.iter().enumerate() {
        let next = c.get(i + 1).copied();
        if spaces(ch) {
            match out.last_mut() {
                Some(l) if l.1 => l.0.push(ch),
                _ => out.push((ch.to_string(), true, true)),
            }
            fresh = true;
            continue;
        }
        if ch == '\u{200B}' || ch == '\u{AD}' {
            match out.last_mut() {
                Some(l) if ch == '\u{200B}' => l.2 = true,
                None if ch == '\u{200B}' => {}
                _ => out.push(("\u{AD}".into(), false, true)),
            }
            fresh = true;
            continue;
        }
        let ch = if ch == '\u{2011}' { '-' } else { ch };
        if wide(ch) && !fresh {
            if let Some(l) = out.last_mut().filter(|l| !l.1) {
                l.2 = !closes(ch) && !l.0.ends_with(opens);
            }
            fresh = true;
        }
        match out.last_mut() {
            Some(l) if !fresh => l.0.push(ch),
            _ => out.push((ch.to_string(), false, false)),
        }
        fresh = false;
        let ends = if wide(ch) {
            !opens(ch) && next.is_none_or(|n| !closes(n))
        } else {
            let before = i.checked_sub(1).map(|b| c[b]).is_some_and(char::is_alphanumeric);
            match ch {
                '-' | '\u{2010}' => c[i] != '\u{2011}' && before && next.is_some_and(char::is_alphabetic),
                '\u{2013}' | '\u{2014}' => before && next.is_some_and(char::is_alphanumeric),
                _ => false,
            }
        };
        if ends {
            if let Some(l) = out.last_mut() {
                l.2 = true;
            }
            fresh = true;
        } else if wide(ch) {
            fresh = true;
        }
    }
    out
}

/// Cuts a word where its direction may change, so that punctuation next to letters or numbers of the other
/// direction takes its own place on the line. A bracket stands alone where it encloses such letters or its partner
/// is in another word, since which way it opens then depends on the whole line; otherwise it stays with what it
/// encloses. The signs of a figure, such as a percentage, stay with its digits.
fn sides(t: String, mixed: bool) -> Vec<String> {
    if !mixed {
        return vec![t];
    }
    let mut open = vec![];
    for (c, m) in t.chars().filter_map(|c| Some((c, bidi::mirrored(c)?))) {
        if open.last() == Some(&m) {
            open.pop();
        } else {
            open.push(c);
        }
    }
    let whole = open.is_empty() && !t.chars().any(bidi::is_rtl);
    let kind = |c: char| {
        if bidi::mirrored(c).is_some() {
            (!whole).then_some(3)
        } else if bidi::is_rtl(c) {
            Some(0)
        } else if c.is_alphanumeric() {
            Some(1)
        } else if (c.is_ascii_punctuation() || matches!(c, '\u{2010}'..='\u{2027}')) && !matches!(c, '%' | '$' | '#') {
            Some(2)
        } else {
            None
        }
    };
    let mut out = vec![String::new()];
    let mut now = None;
    for c in t.chars() {
        let k = kind(c);
        if k.is_some() && now.is_some() && (k != now || k == Some(3)) {
            out.push(String::new());
        }
        now = k.or(now);
        if let Some(l) = out.last_mut() {
            l.push(c);
        }
    }
    out
}

impl Ink {
    fn heights(&mut self, l: &Look) -> (f64, f64) {
        let p = self.primary(&l.family, l.bold, l.italic);
        let [a, d, g] = p.measures;
        (((a + g) * l.size + l.rise).max(0.0), (d * l.size - l.rise).max(0.0))
    }
    /// `mixed` says that the paragraph holds writing that runs from the right.
    fn words(
        &mut self,
        text: &str,
        look: &Rc<Look>,
        note: Option<usize>,
        mixed: bool,
        out: &mut Vec<Atom>,
    ) -> Result<()> {
        let size = look.size;
        let (up, down) = self.heights(look);
        if note.is_some() && matches!(text, "" | "\u{200D}") {
            // A note without a number still needs a place on a line.
            out.push(Atom {
                kind: Kind::Word,
                w: 0.0,
                up,
                down,
                look: look.clone(),
                text: None,
                brk: false,
                note,
                rtl: false,
            });
            return Ok(());
        }
        let mut parts: Vec<(String, f64)> = vec![];
        match look.caps {
            Caps::None => parts.push((text.to_owned(), size)),
            Caps::All => parts.push((text.to_uppercase(), size)),
            Caps::Small => {
                for c in text.chars() {
                    let small = c.is_lowercase();
                    let s = if small { size * 0.8 } else { size };
                    if parts.last().is_none_or(|p| p.1 != s && !c.is_whitespace()) {
                        parts.push((String::new(), s));
                    }
                    if let Some(l) = parts.last_mut() {
                        l.0.extend(c.to_uppercase());
                    }
                }
            }
        }
        for (text, size) in parts {
            if text.starts_with(wide) {
                if let Some(l) = out.last_mut().filter(|l| matches!(l.kind, Kind::Word)) {
                    l.brk = true;
                }
            }
            let parts = chunks(&text).into_iter().flat_map(|(t, space, brk)| {
                let mut v = if space { vec![t] } else { sides(t, mixed || look.rtl) };
                let last = v.pop().map(|t| (t, space, brk));
                v.into_iter().map(move |t| (t, space, false)).chain(last)
            });
            for (t, space, brk) in parts {
                let atom = Atom {
                    kind: if space { Kind::Space } else { Kind::Word },
                    w: 0.0,
                    up,
                    down,
                    look: look.clone(),
                    text: None,
                    brk: false,
                    note,
                    rtl: false,
                };
                if t == "\u{AD}" {
                    out.push(Atom {
                        kind: Kind::Soft,
                        brk: true,
                        ..atom
                    });
                    continue;
                }
                let rtl = t.chars().any(bidi::is_rtl);
                let from = out.len();
                for (p, t) in self.faces(&t, look) {
                    // Which way a mark without a direction of its own faces is settled with the whole line.
                    let shaped = self.shape(&t, p.face, look.kern, t.chars().any(bidi::is_rtl))?;
                    let size = size * p.scale;
                    // Very long words come in pieces, so that dividing them does not touch all the rest each time.
                    for shaped in pieces(shaped) {
                        let n = shaped.texts.iter().filter(|t| !t.is_empty()).count() as f64;
                        out.push(Atom {
                            w: (shaped.width * size * look.stretch + n * look.spacing).max(0.0),
                            text: Some(Glyphs {
                                shaped,
                                face: p.face,
                                size,
                                thick: p.thick,
                                slant: p.slant,
                            }),
                            rtl,
                            ..atom.clone()
                        });
                    }
                }
                if let Some(l) = out[from..].last_mut() {
                    l.brk = brk;
                }
            }
        }
        Ok(())
    }
    /// A paragraph in the smallest parts a line can hold.
    pub fn atoms(&mut self, p: &Para, env: &Env) -> Result<Vec<Atom>> {
        let mut out = vec![];
        let (mut up, mut down) = self.heights(&p.end);
        let mixed = p.rtl
            || p.pieces
                .iter()
                .any(|x| matches!(x, Piece::Text(t, _) | Piece::Note(_, t, _) if t.chars().any(bidi::is_rtl)));
        for x in &p.pieces {
            let plain = |kind, look: &Rc<Look>, up, down, w, brk| Atom {
                kind,
                w,
                up,
                down,
                look: look.clone(),
                text: None,
                brk,
                note: None,
                rtl: false,
            };
            if let Piece::Text(_, l) | Piece::Tab(l) | Piece::Break(l) | Piece::Number(_, l) = x {
                (up, down) = self.heights(l);
            }
            match x {
                Piece::Text(t, l) => self.words(t, l, None, mixed, &mut out)?,
                Piece::Note(i, t, l) => self.words(t, l, Some(*i), mixed, &mut out)?,
                Piece::Number(n, l) => {
                    let t = match n {
                        Number::Page => env.page.clone(),
                        Number::Pages => env.pages.clone(),
                        Number::Section => env.section.clone(),
                        Number::PageOf(n, cached) => env.places.get(n).unwrap_or(cached).clone(),
                    };
                    self.words(&t, l, None, mixed, &mut out)?;
                }
                Piece::Tab(l) => out.push(plain(Kind::Tab, l, up, down, 0.0, true)),
                Piece::Break(l) => out.push(plain(Kind::Break, l, up, down, 0.0, true)),
                Piece::Page => out.push(plain(Kind::Page, &p.end, up, down, 0.0, true)),
                Piece::Column => out.push(plain(Kind::Column, &p.end, up, down, 0.0, true)),
                Piece::Object(o) => out.push(plain(
                    Kind::Object(o.clone()),
                    &p.end,
                    (o.h - o.drop).max(0.0),
                    o.drop.max(0.0),
                    o.w,
                    true,
                )),
                Piece::Place(n) => out.push(plain(Kind::Place(n.clone()), &p.end, 0.0, 0.0, 0.0, false)),
                Piece::Float(_) => {}
            }
        }
        Ok(out)
    }
    /// Widest part that can't be divided, and the width without any break.
    pub fn extent(&mut self, p: &Para, env: &Env) -> Result<(f64, f64)> {
        let atoms = self.atoms(p, env)?;
        let (mut least, mut most, mut word, mut line) = (0.0f64, 0.0f64, 0.0, p.first.max(-p.left));
        for a in &atoms {
            match a.kind {
                Kind::Break | Kind::Page | Kind::Column => line = 0.0,
                Kind::Tab => line += p.tab,
                Kind::Space => {}
                _ => word += a.w,
            }
            least = least.max(word);
            if a.brk {
                word = 0.0;
            }
            line += a.w;
            if !matches!(a.kind, Kind::Space) {
                most = most.max(line);
            }
        }
        let side = p.left + p.right;
        Ok((if p.single { most } else { least } + side, most + side))
    }
    /// Divides a word that is wider than a whole line.
    fn divide(&mut self, atoms: &mut Vec<Atom>, i: usize, room: f64) -> bool {
        let Some(g) = &atoms[i].text else { return false };
        let k = g.size * atoms[i].look.stretch / 1000.0;
        let (mut w, mut cut) = (0.0, 0);
        for (j, m) in g.shaped.marks.iter().enumerate() {
            let starts = !g.shaped.texts[j].is_empty();
            if starts && j > 0 && w <= room {
                cut = j;
            }
            w += m.step as f64 * k + if starts { atoms[i].look.spacing } else { 0.0 };
            if w > room && cut > 0 {
                break;
            }
            if w > room && j > 0 && starts && cut == 0 {
                cut = j;
                break;
            }
        }
        if cut == 0 {
            return false;
        }
        let half = |a: &Atom, r: std::ops::Range<usize>| {
            let mut a = a.clone();
            if let Some(g) = &mut a.text {
                let marks = g.shaped.marks[r.clone()].to_vec();
                let texts = g.shaped.texts[r].to_vec();
                let width = marks.iter().map(|m| m.step as f64).sum::<f64>() / 1000.0;
                let n = texts.iter().filter(|t| !t.is_empty()).count() as f64;
                a.w = width * g.size * a.look.stretch + n * a.look.spacing;
                g.shaped = Rc::new(Shaped { marks, texts, width });
            }
            a
        };
        let all = g.shaped.marks.len();
        let mut a = half(&atoms[i], 0..cut);
        let mut b = half(&atoms[i], cut..all);
        a.brk = true;
        let goes_on = !std::mem::replace(&mut atoms[i], a).brk;
        // What is left joins the next piece of the same word. Making room for it would move everything behind.
        let next = atoms.get_mut(i + 1).filter(|n| goes_on && n.follows(&b));
        if let (Some(n), Some(g)) = (next, &mut b.text) {
            if let Some(t) = &mut n.text {
                let marks = [&g.shaped.marks[..], &t.shaped.marks].concat();
                let texts = [&g.shaped.texts[..], &t.shaped.texts].concat();
                let width = g.shaped.width + t.shaped.width;
                t.shaped = Rc::new(Shaped { marks, texts, width });
                n.w += b.w;
                return true;
            }
        }
        atoms.insert(i + 1, b);
        true
    }
    /// Makes the line that starts with an atom between two places, measured from the paragraph's area.
    pub fn line(
        &mut self,
        p: &Para,
        atoms: &mut Vec<Atom>,
        from: usize,
        [start, end]: [f64; 2],
        width: f64,
    ) -> Result<Line> {
        let mut x = start;
        let mut i = from;
        // The end of the last whole word, and where the next line would start.
        let mut ok: Option<usize> = None;
        let mut advance: Vec<f64> = vec![];
        let mut last_tab = 0;
        let mut reach = end;
        let end_kind = loop {
            let Some(a) = atoms.get(i) else { break End::Para };
            match &a.kind {
                Kind::Break => {
                    i += 1;
                    advance.push(0.0);
                    break End::Break;
                }
                Kind::Page | Kind::Column => {
                    let e = if matches!(a.kind, Kind::Page) {
                        End::Page
                    } else {
                        End::Column
                    };
                    i += 1;
                    advance.push(0.0);
                    break e;
                }
                Kind::Tab => {
                    let (at, stop, _) = next_stop(p, x, end);
                    if p.tabs.iter().any(|t| t.at == at) {
                        // A stop set beyond the edge takes the line out there.
                        reach = reach.max(at);
                    }
                    if at > reach + 0.5 && stop == Stop::Left && i > from && !p.single {
                        break End::Wrap;
                    }
                    let mut rest = 0.0;
                    let mut point = None;
                    for b in &atoms[i + 1..] {
                        if matches!(b.kind, Kind::Tab | Kind::Break | Kind::Page | Kind::Column) {
                            break;
                        }
                        if stop == Stop::Decimal && point.is_none() {
                            if let Some(g) = &b.text {
                                let mut w = rest;
                                for (m, t) in g.shaped.marks.iter().zip(&g.shaped.texts) {
                                    if t.starts_with(['.', ',']) {
                                        point = Some(w);
                                    }
                                    w += m.step as f64 * g.size / 1000.0;
                                }
                            }
                        }
                        rest += b.w;
                    }
                    let to = match stop {
                        Stop::Left => at,
                        Stop::Right => at - rest,
                        Stop::Centre => at - rest / 2.0,
                        Stop::Decimal => at - point.unwrap_or(rest),
                    };
                    let w = (to - x).max(if stop == Stop::Left { 0.0 } else { 1.0 });
                    advance.push(w);
                    x += w;
                    i += 1;
                    ok = Some(i);
                    last_tab = advance.len();
                }
                Kind::Space => {
                    let w = a.w;
                    advance.push(w);
                    x += w;
                    i += 1;
                    ok = Some(i);
                }
                _ => {
                    if x + a.w > reach + 0.01 && !p.single {
                        match ok {
                            Some(k) if k > from => {
                                i = k;
                                advance.truncate(i - from);
                                break End::Wrap;
                            }
                            _ if i > from => {
                                // One word made of several looks.
                                if !self.divide(atoms, i, reach - x) {
                                    break End::Wrap;
                                }
                                if x + atoms[i].w > reach + 0.01 {
                                    break End::Wrap;
                                }
                            }
                            _ => {
                                self.divide(atoms, i, reach - x);
                            }
                        }
                    }
                    let a = &atoms[i];
                    advance.push(a.w);
                    x += a.w;
                    i += 1;
                    if a.brk {
                        ok = Some(i);
                    }
                }
            }
        };
        let line = &atoms[from..i];
        // Spaces at the end hang over the edge.
        let last = line
            .iter()
            .rposition(|a| {
                !matches!(
                    a.kind,
                    Kind::Space | Kind::Break | Kind::Page | Kind::Column | Kind::Place(_)
                )
            })
            .map_or(0, |l| l + 1);
        let used: f64 = advance[..last].iter().sum();
        let slack = end - start - used;
        let mut shift = 0.0;
        let stretch = p.align == Align::Justify && end_kind == End::Wrap || p.align == Align::Spread;
        match p.align {
            Align::Centre => shift = slack / 2.0,
            Align::End => shift = slack,
            _ if stretch && slack > 0.0 => {
                let gaps: Vec<usize> = (last_tab..last)
                    .filter(|k| matches!(line[*k].kind, Kind::Space))
                    .collect();
                if !gaps.is_empty() {
                    let each = slack / gaps.len() as f64;
                    gaps.iter().for_each(|k| advance[*k] += each);
                } else if last > last_tab + 1 && line[..last].iter().any(|a| a.brk) {
                    // Writing without spaces is stretched between its letters.
                    let each = slack / (last - last_tab - 1) as f64;
                    advance[last_tab..last - 1].iter_mut().for_each(|w| *w += each);
                }
            }
            _ => {}
        }
        if p.single && slack < 0.0 && p.align == Align::Start {
            shift = 0.0;
        }
        // Heights.
        let (mut up, mut down) = (0.0f64, 0.0f64);
        let mut letters = 0.0f64;
        for a in line {
            up = up.max(a.up);
            down = down.max(a.down);
            if !matches!(a.kind, Kind::Object(_)) {
                letters = letters.max(a.up + a.down);
            }
        }
        if up + down == 0.0 {
            (up, down) = self.heights(&p.end);
            letters = up + down;
        }
        let tall = up + down;
        let (h, base) = match p.line {
            // Pictures are not made taller by the distance of lines.
            Spacing::Times(k) => {
                let more = (letters * k - tall).max(if k < 1.0 { tall * (k - 1.0) } else { 0.0 });
                (tall + more, up + more)
            }
            Spacing::Exactly(e) => (e, e - (down + (e - tall) * 0.2).max(0.0)),
            Spacing::AtLeast(l) => (tall.max(l), up + (l - tall).max(0.0)),
        };
        // From left to right as seen.
        let dash = matches!(line[..last].last(), Some(a) if matches!(a.kind, Kind::Soft));
        let mut order: Vec<usize> = (0..line.len()).collect();
        // Which atoms read from the right.
        let mut leftward = vec![p.rtl; line.len()];
        if p.rtl || line.iter().any(|a| a.rtl) {
            let texts: Vec<String> = line
                .iter()
                .map(|a| match (&a.kind, &a.text) {
                    (Kind::Word, Some(g)) => g.shaped.texts.concat(),
                    _ => " ".into(),
                })
                .collect();
            let texts: Vec<&str> = texts.iter().map(String::as_str).collect();
            let against = bidi::against(&texts, p.rtl);
            leftward = against.iter().map(|a| *a != p.rtl).collect();
            if p.rtl {
                order.reverse();
            }
            let mut k = 0;
            while k < order.len() {
                let j = (k..order.len())
                    .find(|j| against[order[*j]] != against[order[k]])
                    .unwrap_or(order.len());
                if against[order[k]] {
                    order[k..j].reverse();
                }
                k = j;
            }
        }
        let total: f64 = advance.iter().sum();
        let mut pen = if p.rtl {
            width - start - shift - total
        } else {
            start + shift
        };
        let mut b = Drawn {
            ops: vec![],
            under: vec![],
            base,
            up,
            down,
        };
        let mut current: Option<(usize, f64, Run)> = None;
        let mut notes = vec![];
        for k in order {
            let (a, w) = (&line[k], advance[k]);
            let l = &a.look;
            notes.extend(a.note);
            // Readers need the space between two lines, which nobody sees.
            let read = l.tag > 0 && k >= last && matches!(a.kind, Kind::Space) && a.w < l.size;
            let drawn = k < last || matches!(a.kind, Kind::Tab);
            if drawn && w > 0.0 {
                b.marks(l, pen, w);
            }
            match (&a.kind, &a.text) {
                (Kind::Word | Kind::Space, Some(g)) if k < last || read && k == last => {
                    let has = |f: fn(char) -> bool| g.shaped.texts.iter().any(|t| t.contains(f));
                    let mut shaped = g.shaped.clone();
                    let mut back = a.rtl;
                    if !has(bidi::is_rtl) && !has(char::is_alphanumeric) {
                        // A run said to read from the right does so in a paragraph from the left too.
                        back = l.rtl && !p.rtl || leftward[k];
                        let text = g.shaped.texts.concat();
                        // Brackets among letters from the right open the other way.
                        if back && text.chars().any(|c| bidi::mirrored(c).is_some()) {
                            shaped = self.shape(&text, g.face, l.kern, true)?;
                        }
                    }
                    let mut marks = shaped.marks.clone();
                    let unit = 1000.0 / (g.size * l.stretch).max(0.01);
                    if l.spacing != 0.0 {
                        for (m, t) in marks.iter_mut().zip(&shaped.texts) {
                            if !t.is_empty() {
                                m.step += (l.spacing * unit) as f32;
                            }
                        }
                    }
                    if back {
                        marks.reverse();
                    }
                    if let Some(m) = marks.last_mut() {
                        m.step += ((w - a.w) * unit) as f32;
                    }
                    match &mut current {
                        Some((look, _, r))
                            if *look == Rc::as_ptr(l) as usize && r.face == g.face && r.size == g.size =>
                        {
                            r.marks.extend(marks)
                        }
                        _ => {
                            b.flush(&mut current);
                            current = Some((
                                Rc::as_ptr(l) as usize,
                                pen,
                                Run {
                                    face: g.face,
                                    size: g.size,
                                    stretch: l.stretch,
                                    thick: g.thick,
                                    slant: g.slant,
                                    colour: l.colour,
                                    alpha: l.alpha,
                                    marks,
                                    tag: l.tag,
                                },
                            ));
                            b.under.push(l.rise);
                        }
                    }
                }
                (Kind::Tab, _) => {
                    b.flush(&mut current);
                    // The leader of the stop this tab went to.
                    let logical = start + advance[..k].iter().sum::<f64>();
                    if let Some(c) = next_stop(p, logical, end).2 {
                        self.leader(c, l, pen, w, base, &mut b.ops)?;
                    }
                }
                (Kind::Object(o), _) => {
                    b.flush(&mut current);
                    b.ops.push(Op::moved(pen, base - o.h + o.drop, o.ops.clone()));
                }
                (Kind::Place(n), _) => b.ops.push(Op::Place {
                    name: n.clone(),
                    y: 0.0,
                }),
                _ => {}
            }
            pen += w;
        }
        b.flush(&mut current);
        if dash {
            if let Some(a) = line[..last].last() {
                let x = start + shift + used;
                self.put("-", &a.look, x, base, &mut b.ops)?;
            }
        }
        Ok(Line {
            h,
            base,
            used: start + shift + used,
            ops: b.ops,
            notes,
            end: end_kind,
            next: i,
        })
    }
    /// Writes a few letters at a place on the baseline.
    pub fn put(&mut self, t: &str, l: &Look, mut x: f64, y: f64, out: &mut Vec<Op>) -> Result<f64> {
        for (p, t) in self.faces(t, l) {
            let s = self.shape(&t, p.face, l.kern, false)?;
            let size = l.size * p.scale;
            out.push(Op::Text {
                x,
                y: y - l.rise,
                run: Rc::new(Run {
                    face: p.face,
                    size,
                    stretch: l.stretch,
                    thick: p.thick,
                    slant: p.slant,
                    colour: l.colour,
                    alpha: l.alpha,
                    marks: s.marks.clone(),
                    // Dots before a number and hyphens of divided words are not read.
                    tag: 0,
                }),
            });
            x += s.width * size * l.stretch;
        }
        Ok(x)
    }
    fn leader(&mut self, c: char, l: &Look, x: f64, w: f64, y: f64, out: &mut Vec<Op>) -> Result<()> {
        let one = self.width(&c.to_string(), l)?.max(0.5);
        let n = (w / one) as usize;
        if n > 0 && n < 2000 {
            // Leaders of lines below each other stand in columns.
            self.put(&c.to_string().repeat(n), l, x + w - n as f64 * one, y, out)?;
        }
        Ok(())
    }
}
/// The stop a tab at a place leads to.
fn next_stop(p: &Para, x: f64, end: f64) -> (f64, Stop, Option<char>) {
    let own = p
        .tabs
        .iter()
        .filter(|t| t.at > x + 0.05)
        .min_by(|a, b| a.at.total_cmp(&b.at));
    let hang = (p.first < 0.0 && x < p.left - 0.05).then_some(p.left);
    match own {
        Some(t) if hang.is_none_or(|h| t.at <= h) => {
            // A stop on the right edge is meant to end there, also when the edge is a little nearer.
            let at = if t.stop == Stop::Right && t.at > end && t.at - end < 12.0 {
                end
            } else {
                t.at
            };
            (at, t.stop, t.leader)
        }
        _ => {
            let step = p.tab.max(1.0);
            let at = hang.unwrap_or_else(|| ((x + 0.05) / step).floor() * step + step);
            (at, Stop::Left, None)
        }
    }
}

struct Drawn {
    ops: Vec<Op>,
    under: Vec<f64>,
    base: f64,
    up: f64,
    down: f64,
}
impl Drawn {
    fn flush(&mut self, r: &mut Option<(usize, f64, Run)>) {
        if let Some((_, x, run)) = r.take() {
            let rise = self.under.pop().unwrap_or(0.0);
            self.ops.push(Op::Text {
                x,
                y: self.base - rise,
                run: Rc::new(run),
            });
        }
    }
    /// Background, lines and link of a stretch of text. Text is drawn over them.
    fn marks(&mut self, l: &Look, x: f64, w: f64) {
        let same = |a: f64, b: f64| (a - b).abs() < 0.02;
        if let Some(c) = l.back {
            let (y, h) = (self.base - self.up, self.up + self.down);
            match self.ops.iter_mut().rev().find_map(|o| match o {
                Op::Path {
                    path,
                    fill: Some(super::ink::Fill::Flat(k, _)),
                    ..
                } if *k == c => Some(path),
                _ => None,
            }) {
                Some(p) if matches!(p[..], [_, Seg::L(e, t), ..] if same(e, x) && same(t, y)) => {
                    let Seg::M(s, _) = p[0] else { return };
                    *p = super::ink::oblong(s, y, x + w - s, h);
                }
                _ => self.ops.insert(0, Op::fill(x, y, w, h, c)),
            }
        }
        if l.under != Rule::None {
            let y = self.base - l.rise.min(0.0) + l.size * 0.12;
            self.rule(l.under, l.under_colour.unwrap_or(l.colour), l.size, x, y, w);
        }
        if l.strike != Rule::None {
            let y = self.base - l.rise - l.size * 0.27;
            self.rule(l.strike, l.colour, l.size, x, y, w);
        }
        if let Some(t) = &l.link {
            let (y, h) = (self.base - l.size * 0.8, l.size);
            let last = self.ops.iter_mut().rev().find(|o| matches!(o, Op::Link { .. }));
            if let Some(Op::Link { area, to, tag }) = last {
                if to == t.as_ref() && (*tag > 0) == (l.tag > 0) && same(area[0] + area[2], x) {
                    area[2] += w;
                    return;
                }
            }
            self.ops.push(Op::Link {
                area: [x, y, w, h],
                to: Target::clone(t),
                tag: l.tag,
            });
        }
    }
    fn rule(&mut self, r: Rule, c: Rgb, size: f64, x: f64, y: f64, w: f64) {
        let thin = (size * 0.05).max(0.3);
        let s = Stroke {
            colour: c,
            alpha: 1.0,
            width: if r == Rule::Thick { thin * 2.0 } else { thin },
            dash: match r {
                Rule::Dotted => vec![thin, thin],
                Rule::Dashed => vec![thin * 4.0, thin * 2.0],
                _ => vec![],
            },
            round: false,
        };
        // Neighbouring stretches share one line.
        for o in self.ops.iter_mut().rev() {
            if let Op::Path {
                path,
                stroke: Some(t),
                fill: None,
            } = o
            {
                if *t == s && r != Rule::Wavy {
                    if let [Seg::M(_, a), Seg::L(e, _)] = &mut path[..] {
                        if (*e - x).abs() < 0.02 && (*a - y).abs() < 0.02 {
                            *e = x + w;
                            if r != Rule::Double {
                                return;
                            }
                        }
                    }
                }
            }
        }
        let mut one = |y: f64| {
            let path = if r == Rule::Wavy {
                let n = ((w / (thin * 4.0)) as usize).clamp(1, 2000);
                let step = w / n as f64;
                let mut v = vec![Seg::M(x, y)];
                for k in 0..n {
                    let a = x + k as f64 * step;
                    let d = thin * 1.5 * if k % 2 == 0 { -1.0 } else { 1.0 };
                    v.push(Seg::C(a + step / 3.0, y + d, a + step / 1.5, y + d, a + step, y));
                }
                v
            } else {
                vec![Seg::M(x, y), Seg::L(x + w, y)]
            };
            self.ops.push(Op::Path {
                path,
                fill: None,
                stroke: Some(s.clone()),
            });
        };
        if r == Rule::Double {
            one(y - thin);
            one(y + thin);
        } else {
            one(y);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn cut(t: &str) -> Vec<String> {
        let mut v = vec![String::new()];
        for (s, _, b) in chunks(t) {
            *v.last_mut().unwrap() += &s;
            if b {
                v.push(String::new());
            }
        }
        v.retain(|s| !s.is_empty());
        v
    }
    #[test]
    fn lines_end_only_where_a_reader_expects_it() {
        assert_eq!(cut("a well-known 2-3 -x"), ["a ", "well-", "known ", "2-3 ", "-x"]);
        assert_eq!(cut("no\u{A0}break"), ["no\u{A0}break"]);
        assert_eq!(cut("漢字。かな"), ["漢", "字。", "か", "な"]);
        assert_eq!(cut("これは「本」"), ["こ", "れ", "は", "「本」"]);
    }
    #[test]
    fn a_word_wider_than_the_page_is_divided_and_nothing_is_lost() {
        let mut ink = Ink::new();
        let l = Rc::new(Look::default());
        let p = Para {
            pieces: vec![Piece::Text("x".repeat(300) + " end", l)],
            ..Default::default()
        };
        let mut a = ink.atoms(&p, &Env::default()).unwrap();
        let (mut at, mut n, mut marks) = (0, 0, 0);
        loop {
            let l = ink.line(&p, &mut a, at, [0.0, 100.0], 100.0).unwrap();
            assert!(l.next > at && l.used <= 100.1);
            for o in &l.ops {
                if let Op::Text { run, .. } = o {
                    marks += run.marks.len();
                }
            }
            (at, n) = (l.next, n + 1);
            if l.end == End::Para {
                break;
            }
        }
        assert!(n > 10 && marks >= 303, "{n} {marks}");
    }
}
