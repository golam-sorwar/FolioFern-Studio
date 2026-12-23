//! What every drawing is made with: words measured in their final font, lines, arrows and colours, and a
//! record of how far everything reaches, so that nothing is cut off at the edge.
use super::registry::{Drawing, Surface, Trouble};
use crate::{
    builtin::{
        css,
        flow::{Block, Press},
        ink::{Fill, Ink, Look, Op, Rgb, Rule, Seg, Stroke},
        lines::{Align, Para, Piece, Spacing},
    },
    text::rtl,
};
use ff_core::FfError;
use ff_pdf::geom::Matrix;
use std::{f64::consts::PI, rc::Rc};

pub type Point = (f64, f64);
pub type Made<T> = Result<T, Trouble>;

pub const TEXT: Rgb = [25, 25, 25];
pub const SOFT: Rgb = [89, 89, 89];
pub const GRID: Rgb = [226, 226, 226];
pub const WHITE: Rgb = [255; 3];
/// The shade a soft shadow is made of.
const SHADOW: Rgb = [15, 23, 42];
/// Colours that stay apart for people who see fewer of them, in this order.
pub const HUES: [Rgb; 8] = [
    [37, 125, 224],
    [244, 114, 48],
    [0, 184, 148],
    [242, 166, 0],
    [238, 127, 172],
    [0, 138, 23],
    [106, 76, 226],
    [236, 70, 71],
];
/// Shades for a drawing without colours.
const GREYS: [Rgb; 8] = [
    [70, 70, 70],
    [150, 150, 150],
    [110, 110, 110],
    [190, 190, 190],
    [90, 90, 90],
    [170, 170, 170],
    [130, 130, 130],
    [210, 210, 210],
];
/// More words than this are no label.
const LONGEST: usize = 4000;
/// Marks one drawing may be made of.
const MOST: usize = 200_000;
/// More would make a page slow.
const MOST_SPOTS: usize = 3000;

pub fn trouble(line: usize, column: usize, message: impl Into<String>) -> Trouble {
    Trouble {
        line,
        column,
        message: message.into(),
    }
}
/// Something the engine refused, which has no place in the source.
pub fn refused(e: FfError) -> Trouble {
    trouble(0, 0, e.to_string())
}
/// A colour a person wrote, over white.
pub fn colour(v: &str) -> Option<Rgb> {
    let (c, a) = css::colour(v)?;
    let a = a.clamp(0.0, 1.0);
    Some(c.map(|v| (v as f64 * a + 255.0 * (1.0 - a)).round() as u8))
}
/// Goes from one colour to another.
pub fn between(a: Rgb, b: Rgb, k: f64) -> Rgb {
    let k = k.clamp(0.0, 1.0);
    std::array::from_fn(|i| (a[i] as f64 + (b[i] as f64 - a[i] as f64) * k).round() as u8)
}
/// Letters that can be read on a colour.
pub fn on(ground: Rgb) -> Rgb {
    if contrast(ground, WHITE) > contrast(ground, TEXT) {
        WHITE
    } else {
        TEXT
    }
}
/// How far two colours are apart in brightness, from 1 to 21.
pub fn contrast(a: Rgb, b: Rgb) -> f64 {
    let light = |c: Rgb| {
        let f = c.map(|v| {
            let v = v as f64 / 255.0;
            if v <= 0.04045 {
                v / 12.92
            } else {
                ((v + 0.055) / 1.055).powf(2.4)
            }
        });
        0.2126 * f[0] + 0.7152 * f[1] + 0.0722 * f[2] + 0.05
    };
    let (a, b) = (light(a), light(b));
    a.max(b) / a.min(b)
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Type {
    pub size: f64,
    pub bold: bool,
    pub italic: bool,
    pub code: bool,
    pub colour: Rgb,
}
impl Type {
    pub fn new(size: f64) -> Self {
        Self {
            size,
            bold: false,
            italic: false,
            code: false,
            colour: TEXT,
        }
    }
    pub fn bold(self) -> Self {
        Self { bold: true, ..self }
    }
    pub fn colour(self, colour: Rgb) -> Self {
        Self { colour, ..self }
    }
    pub fn sized(self, k: f64) -> Self {
        Self {
            size: self.size * k,
            ..self
        }
    }
}
#[derive(Debug, Clone, Default, PartialEq)]
struct Span {
    text: String,
    bold: bool,
    italic: bool,
    under: bool,
    code: bool,
}
/// Stands behind a sign that must not be read as the beginning of a tag.
const KEPT: char = '\u{1}';
/// Words that hold no tags, such as the name of a type.
pub fn raw(text: &str) -> String {
    text.replace('<', "<\u{1}")
}
/// Lines of a label. Reads line breaks and simple emphasis in HTML; every other sign stays as it is.
fn spans(text: &str) -> Vec<Vec<Span>> {
    let mut out = vec![vec![]];
    let mut now = Span::default();
    fn flush(now: &mut Span, out: &mut [Vec<Span>]) {
        if !now.text.is_empty() {
            if let Some(l) = out.last_mut() {
                l.push(now.clone());
            }
            now.text.clear();
        }
    }
    let mut rest = text;
    while let Some(c) = rest.chars().next() {
        if c == '<' {
            if let Some(e) = rest.bytes().take(12).position(|b| b == b'>') {
                let tag = rest[1..e].trim().to_ascii_lowercase();
                let (off, name) = match tag.strip_prefix('/') {
                    Some(n) => (true, n),
                    None => (false, tag.trim_end_matches('/').trim()),
                };
                let known = matches!(name, "br" | "b" | "strong" | "i" | "em" | "u" | "code");
                if known {
                    flush(&mut now, &mut out);
                    match name {
                        "br" => out.push(vec![]),
                        "b" | "strong" => now.bold = !off,
                        "i" | "em" => now.italic = !off,
                        "u" => now.under = !off,
                        _ => now.code = !off,
                    }
                    rest = &rest[e + 1..];
                    continue;
                }
            }
        }
        if c == KEPT {
            rest = &rest[1..];
            continue;
        }
        if c == '\n' {
            flush(&mut now, &mut out);
            out.push(vec![]);
        } else {
            now.text.push(if c == '\t' { ' ' } else { c });
        }
        rest = &rest[c.len_utf8()..];
    }
    flush(&mut now, &mut out);
    out
}
/// The words of a label without its signs.
pub fn plain(text: &str) -> String {
    let lines: Vec<String> = spans(text)
        .iter()
        .map(|l| l.iter().map(|s| s.text.as_str()).collect())
        .collect();
    lines.join(" ").trim().to_owned()
}

/// Set words with their size.
#[derive(Debug, Clone, Default)]
pub struct Words {
    pub ops: Vec<Op>,
    pub w: f64,
    pub h: f64,
}
/// What a drawing looks like as a whole.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Theme {
    pub fill: Rgb,
    pub edge: Rgb,
    pub line: Rgb,
    pub group: Rgb,
    pub group_edge: Rgb,
    pub note: Rgb,
    pub grey: bool,
}
impl Theme {
    pub const PLAIN: Self = Self {
        fill: [238, 242, 255],
        edge: [79, 70, 229],
        line: [71, 85, 105],
        group: [248, 250, 252],
        group_edge: [148, 163, 184],
        note: [254, 243, 199],
        grey: false,
    };
    pub const GREY: Self = Self {
        fill: [255; 3],
        edge: [60; 3],
        line: [60; 3],
        group: [247; 3],
        group_edge: [130; 3],
        note: [240; 3],
        grey: true,
    };
    pub fn hue(&self, i: usize) -> Rgb {
        if self.grey {
            GREYS[i % 8]
        } else {
            HUES[i % 8]
        }
    }
    /// A light ground in the hue of a series, for boxes with words.
    pub fn light(&self, i: usize) -> Rgb {
        between(WHITE, self.hue(i), 0.18)
    }
}

pub struct Board<'a> {
    pub ink: &'a mut Ink,
    /// Size of ordinary letters.
    pub size: f64,
    /// Room there is on a page.
    pub room: [f64; 2],
    pub files: &'a [(String, Vec<u8>)],
    pub theme: Theme,
    pub notes: Vec<Trouble>,
    pub table: Vec<Vec<String>>,
    spots: Vec<([f64; 4], String)>,
    ops: Vec<Op>,
    reach: [f64; 4],
}
pub fn pen(colour: Rgb, width: f64) -> Stroke {
    Stroke {
        colour,
        alpha: 1.0,
        width,
        dash: vec![],
        round: false,
    }
}
pub fn dashed(colour: Rgb, width: f64) -> Stroke {
    Stroke {
        dash: vec![width * 3.5, width * 2.5],
        ..pen(colour, width)
    }
}
impl<'a> Board<'a> {
    pub fn new<'s: 'a>(on: &'a mut Surface<'s>, theme: Theme) -> Self {
        Self {
            ink: on.ink,
            size: (on.size * 0.88).clamp(5.0, 40.0),
            room: [on.width, on.height],
            files: on.files,
            theme,
            notes: vec![],
            table: vec![],
            spots: vec![],
            ops: vec![],
            reach: [f64::MAX, f64::MAX, f64::MIN, f64::MIN],
        }
    }
    /// An empty board for a part that is placed later.
    pub fn sheet(&mut self) -> Board<'_> {
        Board {
            ink: self.ink,
            size: self.size,
            room: self.room,
            files: self.files,
            theme: self.theme,
            notes: vec![],
            table: vec![],
            spots: vec![],
            ops: vec![],
            reach: [f64::MAX, f64::MAX, f64::MIN, f64::MIN],
        }
    }
    /// How far up the drawing reaches.
    pub fn top(&self) -> f64 {
        self.reach[1]
    }
    /// Everything drawn so far, and how far it reaches: left, top, right and bottom.
    pub fn taken(self) -> (Vec<Op>, [f64; 4]) {
        (self.ops, self.reach)
    }
    pub fn letters(&self) -> Type {
        Type::new(self.size)
    }
    pub fn note(&mut self, line: usize, column: usize, message: impl Into<String>) {
        let t = trouble(line, column, message);
        if self.notes.len() < 200 && !self.notes.contains(&t) {
            self.notes.push(t);
        }
    }

    /// Sets words. Lines are broken where they are wider than `most`; a long word is divided.
    pub fn words(&mut self, text: &str, t: Type, most: f64, align: Align) -> Made<Words> {
        let short: String = text.chars().take(LONGEST).collect();
        let look = |s: &Span| {
            Rc::new(Look {
                family: if t.code || s.code { "Courier New" } else { "Arial" }.into(),
                size: t.size,
                bold: t.bold || s.bold,
                italic: t.italic || s.italic,
                under: if s.under { Rule::Single } else { Rule::None },
                colour: t.colour,
                kern: true,
                rtl: rtl(&s.text),
                ..Default::default()
            })
        };
        let end = look(&Span::default());
        let mut blocks = vec![];
        let lines = spans(&short);
        let (tall, more) = self.lines(&lines, look);
        for l in &lines {
            let whole: String = l.iter().map(|s| s.text.as_str()).collect();
            let pieces = l
                .iter()
                .enumerate()
                .map(|(i, s)| {
                    // Room at the ends of a line would push centred words aside.
                    let w = if i == 0 { s.text.trim_start() } else { &s.text };
                    let w = if i + 1 == l.len() { w.trim_end() } else { w };
                    Piece::Text(w.to_owned(), look(s))
                })
                .collect();
            blocks.push(Block::Para(Rc::new(Para {
                pieces,
                align,
                line: if more > 0.0 {
                    Spacing::AtLeast(tall)
                } else {
                    Spacing::Times(1.0)
                },
                rtl: rtl(&whole),
                end: end.clone(),
                ..Default::default()
            })));
        }
        let mut press = Press::new(self.ink);
        let (least, natural) = press.extent(&blocks).map_err(refused)?;
        let most = most.max(t.size);
        let w = (natural + 0.2).min(most.max(least.min(most * 1.4))).max(0.1);
        let (ops, h) = press.boxed(&blocks, w).map_err(refused)?;
        if more > 0.0 {
            // The room belongs between lines. Above the first one it would push the words off their middle.
            return Ok(Words {
                ops: vec![Op::moved(0.0, -more, ops)],
                w,
                h: h - more,
            });
        }
        Ok(Words { ops, w, h })
    }
    /// How far lines must be apart for the tallest font in use, and how much of that the label's own font lacks.
    fn lines(&mut self, lines: &[Vec<Span>], look: impl Fn(&Span) -> Rc<Look>) -> (f64, f64) {
        let (mut own, mut all) = ([0f64; 2], [0f64; 2]);
        for s in lines.iter().flatten() {
            let l = look(s);
            let [a, d, g] = self.ink.primary(&l.family, l.bold, l.italic).measures;
            let mut wider = |m: [f64; 2]| all = [all[0].max(m[0]), all[1].max(m[1])];
            wider([a + g, d]);
            own = [own[0].max(a + g), own[1].max(d)];
            for (p, t) in self.ink.faces(&s.text, &l) {
                // Signs such as a tick are no taller than Latin letters, whatever their font says.
                if t.chars().any(char::is_alphabetic) {
                    let [a, d, _] = self.ink.measured(p.face);
                    wider([a, d]);
                }
            }
        }
        // Some fonts ask for far more than their letters need.
        let (own, all) = (own[0] + own[1], (all[0] + all[1]).min(2.0));
        (
            all * look(&Span::default()).size,
            (all - own).max(0.0) * look(&Span::default()).size,
        )
    }
    fn grow(&mut self, [l, t, r, b]: [f64; 4]) {
        let e = &mut self.reach;
        *e = [e[0].min(l), e[1].min(t), e[2].max(r), e[3].max(b)];
    }
    pub fn put(&mut self, w: Words, x: f64, y: f64) {
        if w.w > 0.0 {
            self.grow([x, y, x + w.w, y + w.h]);
        }
        self.ops.push(Op::moved(x, y, w.ops));
    }
    /// Puts words with their middle at a place.
    pub fn centre(&mut self, w: Words, x: f64, y: f64) {
        let (dx, dy) = (w.w / 2.0, w.h / 2.0);
        self.put(w, x - dx, y - dy);
    }
    /// Words that read upwards, with their box starting at a place.
    pub fn upwards(&mut self, w: Words, x: f64, y: f64) {
        self.grow([x, y, x + w.h, y + w.w]);
        self.ops.push(Op::Group {
            m: Matrix([0.0, -1.0, 1.0, 0.0, x, y + w.w]),
            clip: None,
            ops: w.ops,
        });
    }
    /// Anything drawn elsewhere, with the box it needs.
    pub fn stamp(&mut self, ops: Vec<Op>, x: f64, y: f64, w: f64, h: f64) {
        self.grow([x, y, x + w, y + h]);
        self.ops.push(Op::moved(x, y, ops));
    }
    pub fn path(&mut self, path: Vec<Seg>, fill: Option<Rgb>, stroke: Option<Stroke>) {
        let half = stroke.as_ref().map_or(0.0, |s| s.width / 2.0);
        let b = extent(&path);
        if let Some(b) = b {
            self.grow([b[0] - half, b[1] - half, b[2] + half, b[3] + half]);
        }
        self.ops.push(Op::Path {
            path,
            fill: fill.map(|c| Fill::Flat(c, 1.0)),
            stroke,
        });
    }
    /// A soft shadow below a shape.
    pub fn shadow(&mut self, path: Vec<Seg>, alpha: f64) {
        self.tint(path, SHADOW, alpha);
    }
    /// A translucent ground under a shape, such as a soft shadow.
    pub fn tint(&mut self, path: Vec<Seg>, colour: Rgb, alpha: f64) {
        if let Some(b) = extent(&path) {
            self.grow(b);
        }
        self.ops.push(Op::Path {
            path,
            fill: Some(Fill::Flat(colour, alpha)),
            stroke: None,
        });
    }
    /// Words that a part shows when somebody points at it.
    pub fn spot(&mut self, area: [f64; 4], words: String) {
        if self.spots.len() < MOST_SPOTS && !words.is_empty() {
            self.spots.push((area, words));
        }
    }
    /// Draws something of which only the part inside a box is seen.
    pub fn within(&mut self, [x, y, w, h]: [f64; 4], f: impl FnOnce(&mut Self)) {
        let (ops, reach) = (std::mem::take(&mut self.ops), self.reach);
        f(self);
        let inside = std::mem::replace(&mut self.ops, ops);
        self.reach = reach;
        self.grow([x, y, x + w, y + h]);
        self.ops.push(Op::Group {
            m: Matrix([1.0, 0.0, 0.0, 1.0, 0.0, 0.0]),
            clip: Some(crate::builtin::ink::oblong(x, y, w, h)),
            ops: inside,
        });
    }
    pub fn rule(&mut self, a: Point, b: Point, s: Stroke) {
        self.path(vec![Seg::M(a.0, a.1), Seg::L(b.0, b.1)], None, Some(s));
    }
    pub fn rect(&mut self, [x, y, w, h]: [f64; 4], round: f64, fill: Option<Rgb>, stroke: Option<Stroke>) {
        self.path(rounded(x, y, w, h, round), fill, stroke);
    }
    /// The whole drawing. Fails when it has more parts than can be shown.
    pub fn done(self, alt: String) -> Made<Drawing> {
        if self.ops.len() > MOST {
            return Err(trouble(0, 0, "this drawing has too many parts"));
        }
        let [l, t, r, b] = self.reach;
        if !(r > l && b > t) || ![l, t, r, b].iter().all(|v| v.abs() < 1e7) {
            return Err(trouble(0, 0, "there is nothing to draw"));
        }
        let (m, t0) = (1.5, t);
        Ok(Drawing {
            w: r - l + 2.0 * m,
            h: b - t + 2.0 * m,
            drop: 0.0,
            ops: vec![Op::moved(m - l, m - t, self.ops)],
            alt,
            notes: self.notes,
            table: self.table,
            spots: self
                .spots
                .into_iter()
                .map(|([x, y, w, h], t)| ([x + m - l, y + m - t0, w, h], t))
                .collect(),
        })
    }
}

/// The box around a path: left, top, right and bottom.
fn extent(path: &[Seg]) -> Option<[f64; 4]> {
    let mut b = [f64::MAX, f64::MAX, f64::MIN, f64::MIN];
    let mut at = |x: f64, y: f64| b = [b[0].min(x), b[1].min(y), b[2].max(x), b[3].max(y)];
    for s in path {
        match *s {
            Seg::M(x, y) | Seg::L(x, y) => at(x, y),
            Seg::C(a, b, c, d, e, f) => {
                at(a, b);
                at(c, d);
                at(e, f);
            }
            Seg::Z => {}
        }
    }
    (b[0] <= b[2]).then_some(b)
}
pub fn rounded(x: f64, y: f64, w: f64, h: f64, r: f64) -> Vec<Seg> {
    let r = r.min(w / 2.0).min(h / 2.0).max(0.0);
    if r < 0.01 {
        return crate::builtin::ink::oblong(x, y, w, h);
    }
    let k = r * 0.4477;
    vec![
        Seg::M(x + r, y),
        Seg::L(x + w - r, y),
        Seg::C(x + w - k, y, x + w, y + k, x + w, y + r),
        Seg::L(x + w, y + h - r),
        Seg::C(x + w, y + h - k, x + w - k, y + h, x + w - r, y + h),
        Seg::L(x + r, y + h),
        Seg::C(x + k, y + h, x, y + h - k, x, y + h - r),
        Seg::L(x, y + r),
        Seg::C(x, y + k, x + k, y, x + r, y),
        Seg::Z,
    ]
}
pub fn polygon(p: &[Point]) -> Vec<Seg> {
    let mut v = open(p);
    v.push(Seg::Z);
    v
}
pub fn open(p: &[Point]) -> Vec<Seg> {
    let go = |(i, p): (usize, &Point)| if i == 0 { Seg::M(p.0, p.1) } else { Seg::L(p.0, p.1) };
    p.iter().enumerate().map(go).collect()
}
pub fn circle(x: f64, y: f64, r: f64) -> Vec<Seg> {
    let mut v = vec![];
    turn(&mut v, (x, y), r, 0.0, 2.0 * PI, true);
    v.push(Seg::Z);
    v
}
/// Part of a circle, in pieces of at most a quarter. `start` moves to its beginning first.
pub fn turn(out: &mut Vec<Seg>, (x, y): Point, r: f64, from: f64, sweep: f64, start: bool) {
    let n = (sweep.abs() / (PI / 2.0) - 1e-9).ceil().clamp(1.0, 64.0);
    let step = sweep / n;
    let k = 4.0 / 3.0 * (step / 4.0).tan() * r;
    let first = (x + from.cos() * r, y + from.sin() * r);
    out.push(if start {
        Seg::M(first.0, first.1)
    } else {
        Seg::L(first.0, first.1)
    });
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
    fn labels_break_and_keep_signs_they_do_not_know() {
        let l = spans("a <b>c</b><br/>x < y <span>");
        assert_eq!(l.len(), 2);
        assert!(l[0][1].bold && l[0][1].text == "c");
        assert_eq!(plain("a <b>c</b><br/>x < y <span>"), "a c x < y <span>");
        assert_eq!(plain("ü<é"), "ü<é");
        assert_eq!(plain("<aaaaaaaaaaب"), "<aaaaaaaaaaب");
        assert_eq!(plain(&raw("List<B>")), "List<B>");
    }
    #[test]
    fn letters_can_be_read_on_every_series() {
        for t in [Theme::PLAIN, Theme::GREY] {
            for i in 0..8 {
                assert!(contrast(t.hue(i), on(t.hue(i))) >= 4.0, "{i}");
                assert!(contrast(t.light(i), TEXT) >= 7.0, "{i}");
            }
            assert!(contrast(WHITE, t.line) > 4.5 && contrast(WHITE, t.edge) > 4.5);
            assert!(contrast(WHITE, SOFT) > 4.5);
        }
    }
}
