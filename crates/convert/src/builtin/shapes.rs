//! Shapes with text, pictures, groups and tables as slides and spreadsheets hold them.
use super::{
    drawing::{crop, Frame, Paint, Palette, Shape, Theme, Tint, EMU},
    flow::{Block, Cell, Press, Row, Table},
    ink::{dark, Caps, Fill, Ink, Look, Op, Rgb, Rule, Target},
    lines::{Align, Edge, Number, Para, Piece, Spacing, Stop, Tab},
    pack::{on, tree, El, Pack, Rels, Step},
    symbols,
};
use ff_core::Result;
use std::{collections::HashMap, rc::Rc};

#[derive(Debug, Clone, Default)]
pub struct Letters {
    pub size: Option<f64>,
    pub bold: Option<bool>,
    italic: Option<bool>,
    under: Option<Rule>,
    strike: Option<Rule>,
    caps: Option<Caps>,
    pub colour: Option<Tint>,
    fonts: [Option<String>; 3],
    /// Share of the size that letters are raised.
    raise: Option<f64>,
    spacing: Option<f64>,
    kern: Option<f64>,
    back: Option<Tint>,
}
#[derive(Debug, Clone, PartialEq)]
enum Bullet {
    None,
    Letter(String),
    Count(String, i64),
    Picture(String),
}
#[derive(Debug, Clone, Copy, PartialEq)]
enum Room {
    Share(f64),
    Points(f64),
}
/// Paragraph and letters of one level of a list.
#[derive(Debug, Clone, Default)]
pub struct Level {
    align: Option<Align>,
    left: Option<f64>,
    right: Option<f64>,
    first: Option<f64>,
    before: Option<Room>,
    after: Option<Room>,
    line: Option<Room>,
    rtl: Option<bool>,
    tab: Option<f64>,
    tabs: Option<Vec<Tab>>,
    bullet: Option<Bullet>,
    bullet_font: Option<String>,
    bullet_colour: Option<Tint>,
    bullet_size: Option<Room>,
    pub letters: Letters,
}
pub type Levels = [Level; 9];

macro_rules! over {
    ($a:ident, $b:ident, $($f:ident),*) => { $(if $b.$f.is_some() { $a.$f = $b.$f.clone(); })* };
}
impl Letters {
    pub fn sized(size: f64) -> Self {
        Self {
            size: Some(size),
            ..Default::default()
        }
    }
    pub fn read(e: El) -> Self {
        let font = |k: &str| {
            e.kid(k)
                .and_then(|f| f.at("typeface"))
                .filter(|f| !f.is_empty())
                .map(str::to_owned)
        };
        Self {
            size: e.number("sz").map(|v| (v / 100.0).clamp(1.0, 4000.0)),
            bold: e.at("b").map(on),
            italic: e.at("i").map(on),
            under: e.at("u").map(|u| match u {
                "none" => Rule::None,
                "dbl" => Rule::Double,
                "heavy" => Rule::Thick,
                u if u.starts_with("dotted") => Rule::Dotted,
                u if u.starts_with("dash") || u.starts_with("dotDash") || u.starts_with("dotDotDash") => Rule::Dashed,
                u if u.starts_with("wavy") => Rule::Wavy,
                _ => Rule::Single,
            }),
            strike: e.at("strike").map(|s| match s {
                "sngStrike" => Rule::Single,
                "dblStrike" => Rule::Double,
                _ => Rule::None,
            }),
            caps: e.at("cap").map(|c| match c {
                "all" => Caps::All,
                "small" => Caps::Small,
                _ => Caps::None,
            }),
            colour: match Paint::read(e) {
                Some(Paint::Flat(t)) => Some(t),
                Some(Paint::Shade(s, _)) => s.into_iter().next().map(|s| s.1),
                _ => None,
            },
            fonts: [font("latin"), font("ea"), font("cs")],
            raise: e.number("baseline").map(|v| (v / 100_000.0).clamp(-1.0, 1.0)),
            spacing: e.number("spc").map(|v| (v / 100.0).clamp(-50.0, 200.0)),
            kern: e.number("kern").map(|v| v / 100.0),
            back: e.kid("highlight").and_then(Tint::read),
        }
    }
    pub fn over(&mut self, o: &Letters) {
        over!(self, o, size, bold, italic, under, strike, caps, colour, raise, spacing, kern, back);
        for (a, b) in self.fonts.iter_mut().zip(&o.fonts) {
            if b.is_some() {
                a.clone_from(b);
            }
        }
    }
}
fn room(e: El, name: &str) -> Option<Room> {
    let s = e.kid(name)?;
    if let Some(p) = s.kid("spcPct").and_then(|p| p.at("val")) {
        let v = match p.strip_suffix('%') {
            Some(v) => v.parse::<f64>().ok()? / 100.0,
            None => p.parse::<f64>().ok()? / 100_000.0,
        };
        return Some(Room::Share(v.clamp(0.0, 20.0)));
    }
    let p = s.kid("spcPts")?.number("val")?;
    Some(Room::Points((p / 100.0).clamp(0.0, 2000.0)))
}
impl Level {
    /// Reads `pPr` or one level of a list style.
    pub fn read(e: El) -> Self {
        let far = |k: &str| e.number(k).map(|v| (v / EMU).clamp(-4000.0, 4000.0));
        let mut l = Self {
            align: e.at("algn").map(|a| match a {
                "ctr" => Align::Centre,
                "r" => Align::End,
                "just" | "justLow" => Align::Justify,
                "dist" | "thaiDist" => Align::Spread,
                _ => Align::Start,
            }),
            left: far("marL"),
            right: far("marR"),
            first: far("indent"),
            before: room(e, "spcBef"),
            after: room(e, "spcAft"),
            line: room(e, "lnSpc"),
            rtl: e.at("rtl").map(on),
            tab: far("defTabSz"),
            tabs: e.kid("tabLst").map(|t| {
                t.kids("tab")
                    .take(50)
                    .filter_map(|t| {
                        Some(Tab {
                            at: t.number("pos")? / EMU,
                            stop: match t.at("algn") {
                                Some("r") => Stop::Right,
                                Some("ctr") => Stop::Centre,
                                Some("dec") => Stop::Decimal,
                                _ => Stop::Left,
                            },
                            leader: None,
                        })
                    })
                    .collect()
            }),
            letters: e.kid("defRPr").map(Letters::read).unwrap_or_default(),
            ..Default::default()
        };
        for c in e.children().filter(|c| c.is_element()) {
            match c.tag_name().name() {
                "buNone" => l.bullet = Some(Bullet::None),
                "buChar" => l.bullet = Some(Bullet::Letter(c.at("char").unwrap_or("•").to_owned())),
                "buAutoNum" => {
                    l.bullet = Some(Bullet::Count(
                        c.at("type").unwrap_or("arabicPeriod").to_owned(),
                        c.whole("startAt").unwrap_or(1).clamp(0, 100_000),
                    ))
                }
                "buBlip" => {
                    l.bullet = c
                        .kid("blip")
                        .and_then(|b| b.rel("embed"))
                        .map(|r| Bullet::Picture(r.to_owned()))
                }
                "buFont" => l.bullet_font = c.at("typeface").map(str::to_owned),
                "buFontTx" => l.bullet_font = Some(String::new()),
                "buClr" => l.bullet_colour = Tint::read(c),
                "buSzPct" => l.bullet_size = c.number("val").map(|v| Room::Share((v / 100_000.0).clamp(0.1, 4.0))),
                "buSzPts" => l.bullet_size = c.number("val").map(|v| Room::Points((v / 100.0).clamp(1.0, 1000.0))),
                _ => {}
            }
        }
        l
    }
    pub fn over(&mut self, o: &Level) {
        over!(
            self,
            o,
            align,
            left,
            right,
            first,
            before,
            after,
            line,
            rtl,
            tab,
            tabs,
            bullet,
            bullet_font,
            bullet_colour,
            bullet_size
        );
        self.letters.over(&o.letters);
    }
}
/// Puts the levels of a list style on top of others.
pub fn levels(e: Option<El>, base: &Levels) -> Levels {
    let mut v = base.clone();
    let Some(e) = e else { return v };
    for c in e.children().filter(|c| c.is_element()) {
        let n = c.tag_name().name();
        if n == "defPPr" {
            let l = Level::read(c);
            v.iter_mut().for_each(|o| o.over(&l));
        }
        let i = n
            .strip_prefix("lvl")
            .and_then(|n| n.strip_suffix("pPr"))
            .and_then(|n| n.parse::<usize>().ok());
        if let Some(i) = i.filter(|i| (1..=9).contains(i)) {
            v[i - 1].over(&Level::read(c));
        }
    }
    v
}

/// A chart in the form that came after the one read here, such as a waterfall or a tree map.
pub fn newer(e: El) -> bool {
    e.kids("Choice").any(|c| {
        c.at("Requires")
            .is_some_and(|r| r.split_whitespace().any(|r| r.starts_with("cx")))
    })
}
/// The box of a text.
#[derive(Debug, Clone, PartialEq)]
pub struct Body {
    /// Top, right, bottom, left.
    pub pad: [f64; 4],
    pub valign: f64,
    pub centred: bool,
    pub wrap: bool,
    pub turn: i32,
    /// Share of the letters' size, and what is taken off the distance of lines.
    pub shrink: Option<(f64, f64)>,
    pub grows: bool,
    pub columns: (usize, f64),
}
impl Default for Body {
    fn default() -> Self {
        Self {
            pad: [3.6, 7.2, 3.6, 7.2],
            valign: 0.0,
            centred: false,
            wrap: true,
            turn: 0,
            shrink: None,
            grows: false,
            columns: (1, 0.0),
        }
    }
}
impl Body {
    pub fn read(e: Option<El>, base: &Body) -> Self {
        let mut b = base.clone();
        let Some(e) = e else { return b };
        for (i, k) in ["tIns", "rIns", "bIns", "lIns"].into_iter().enumerate() {
            if let Some(v) = e.number(k) {
                b.pad[i] = (v / EMU).clamp(-500.0, 2000.0);
            }
        }
        match e.at("anchor") {
            Some("ctr") => b.valign = 0.5,
            Some("b") => b.valign = 1.0,
            Some(_) => b.valign = 0.0,
            None => {}
        }
        if let Some(c) = e.at("anchorCtr") {
            b.centred = on(c);
        }
        if let Some(w) = e.at("wrap") {
            b.wrap = w != "none";
        }
        match e.at("vert") {
            Some("vert" | "eaVert" | "wordArtVert") => b.turn = 90,
            Some("vert270") => b.turn = 270,
            Some(_) => b.turn = 0,
            None => {}
        }
        if let Some(n) = e.kid("normAutofit") {
            let share = |k: &str, d: f64| n.number(k).map_or(d, |v| v / 100_000.0);
            b.shrink = Some((
                share("fontScale", 1.0).clamp(0.05, 1.0),
                share("lnSpcReduction", 0.0).clamp(0.0, 0.9),
            ));
            b.grows = false;
        }
        if e.kid("spAutoFit").is_some() {
            (b.shrink, b.grows) = (None, true);
        }
        if e.kid("noAutofit").is_some() {
            (b.shrink, b.grows) = (None, false);
        }
        if let Some(n) = e.whole("numCol") {
            b.columns = (n.clamp(1, 16) as usize, e.number("spcCol").unwrap_or(0.0) / EMU);
        }
        b
    }
}
/// What a placeholder hands down to the one that fills it.
#[derive(Debug, Clone, Default)]
pub struct Held {
    pub kind: String,
    pub index: String,
    pub frame: Option<Frame>,
    pub shape: Shape,
    pub body: Body,
    pub levels: Levels,
}

pub struct Scene<'a, 'b> {
    pub pack: &'a mut Pack<'b>,
    pub ink: &'a mut Ink,
    pub rels: Rc<Rels>,
    pub palette: Palette,
    /// Text in shapes that are no placeholders.
    pub other: Levels,
    /// Number of the slide, where text asks for it.
    pub number: String,
    pub tables: Rc<HashMap<String, TableStyle>>,
    /// The box the next object is drawn in, whatever box it names itself.
    pub placed: Option<Frame>,
}
/// Colours of a table's cells by their place in it.
#[derive(Debug, Clone, Default)]
pub struct TableStyle {
    parts: HashMap<String, TablePart>,
}
#[derive(Debug, Clone, Default)]
struct TablePart {
    fill: Option<Paint>,
    letters: Letters,
    /// Top, right, bottom, left, inside across, inside down.
    edges: [Option<super::drawing::Pen>; 6],
}
impl TableStyle {
    pub fn read(e: El) -> Self {
        let mut s = Self::default();
        for c in e.children().filter(|c| c.is_element()) {
            let mut p = TablePart::default();
            if let Some(t) = c.kid("tcTxStyle") {
                p.letters.bold = t.at("b").map(|b| b == "on");
                p.letters.italic = t.at("i").map(|b| b == "on");
                p.letters.colour = Tint::read(t);
            }
            if let Some(t) = c.kid("tcStyle") {
                p.fill = t.kid("fill").and_then(Paint::read);
                if let Some(b) = t.kid("tcBdr") {
                    for (i, k) in ["top", "right", "bottom", "left", "insideH", "insideV"]
                        .into_iter()
                        .enumerate()
                    {
                        p.edges[i] = b.path(k).and_then(|b| b.kid("ln")).map(super::drawing::Pen::read);
                    }
                }
            }
            s.parts.insert(c.tag_name().name().to_owned(), p);
        }
        s
    }
    /// The style new tables get, for files that name it without describing it.
    fn usual() -> Self {
        let shade = |t: &str| {
            let x = format!("<a><solidFill><schemeClr val=\"accent1\">{t}</schemeClr></solidFill></a>");
            tree(&x).ok().and_then(|d| Paint::read(d.root_element()))
        };
        let white = Some(super::drawing::Pen {
            width: Some(1.0),
            paint: Some(Paint::Flat(Tint::theme("lt1"))),
            ..Default::default()
        });
        let head = || TablePart {
            fill: shade(""),
            letters: Letters {
                bold: Some(true),
                colour: Some(Tint::theme("lt1")),
                ..Default::default()
            },
            ..Default::default()
        };
        let mut s = Self::default();
        let whole = TablePart {
            fill: shade("<tint val=\"20000\"/>"),
            letters: Letters {
                colour: Some(Tint::theme("dk1")),
                ..Default::default()
            },
            edges: [0; 6].map(|_| white.clone()),
        };
        s.parts.insert("wholeTbl".into(), whole);
        for k in ["band1H", "band1V"] {
            let p = TablePart {
                fill: shade("<tint val=\"40000\"/>"),
                ..Default::default()
            };
            s.parts.insert(k.into(), p);
        }
        for k in ["firstRow", "lastRow", "firstCol", "lastCol"] {
            s.parts.insert(k.into(), head());
        }
        s
    }
}

impl Scene<'_, '_> {
    fn family(&self, l: &Letters, like: char) -> String {
        let t: &Theme = &self.palette.theme;
        let rtl = ff_pdf::bidi::is_rtl(like);
        let east = matches!(like as u32, 0x2E80..=0x9FFF | 0xAC00..=0xD7AF | 0xF900..=0xFAFF | 0xFF00..=0xFFEF);
        let own = if rtl {
            l.fonts[2].as_deref()
        } else if east {
            l.fonts[1].as_deref()
        } else {
            None
        };
        let latin = l.fonts[0].as_deref().unwrap_or("+mn-lt");
        t.font(own.map(|o| t.font(o)).filter(|o| !o.is_empty()).unwrap_or(latin))
            .to_owned()
    }
    pub fn look(&self, l: &Letters, shrink: f64, link: Option<Rc<Target>>, like: char, ground: Option<Rgb>) -> Look {
        let size = l.size.unwrap_or(18.0) * shrink;
        let raise = l.raise.unwrap_or(0.0);
        let mut look = Look {
            family: self.family(l, like).into(),
            size: if raise != 0.0 { size * 0.66 } else { size },
            bold: l.bold.unwrap_or(false),
            italic: l.italic.unwrap_or(false),
            under: l.under.unwrap_or_default(),
            strike: l.strike.unwrap_or_default(),
            caps: l.caps.unwrap_or_default(),
            rise: raise * size,
            spacing: l.spacing.unwrap_or(0.0) * shrink,
            kern: l.kern.is_some_and(|k| k > 0.0 && size >= k),
            back: l.back.as_ref().map(|t| self.palette.colour(t).0),
            ..Default::default()
        };
        match &l.colour {
            Some(t) => (look.colour, look.alpha) = self.palette.colour(t),
            None if ground.is_some_and(dark) => look.colour = [255; 3],
            None => {}
        }
        if link.is_some() {
            look.colour = self.palette.named("hlink").unwrap_or([5, 99, 193]);
            look.under = Rule::Single;
            look.link = link;
        }
        look
    }
    /// The paragraphs of a text.
    pub fn text(&mut self, e: El, base: &Levels, body: &Body, ground: Option<Rgb>) -> Result<Vec<Block>> {
        let own = levels(e.kid("lstStyle"), base);
        let (shrink, less) = body.shrink.unwrap_or((1.0, 0.0));
        let mut counts: [Option<(String, i64)>; 9] = Default::default();
        let mut out = vec![];
        for p in e.kids("p").take(200_000) {
            let pr = p.kid("pPr");
            let depth = pr.and_then(|p| p.whole("lvl")).unwrap_or(0).clamp(0, 8) as usize;
            let mut l = own[depth].clone();
            if let Some(pr) = pr {
                l.over(&Level::read(pr));
            }
            let mut pieces = vec![];
            let mut top = 0.0f64;
            let mut first: Option<Letters> = None;
            let mut empty = true;
            let mut items: Vec<El> = vec![];
            for c in p.children().filter(|c| c.is_element()) {
                if c.is("AlternateContent") {
                    // Equations bring a plain variant along.
                    let inner = c.kid("Choice").or(c.kid("Fallback"));
                    items.extend(inner.into_iter().flat_map(|i| i.children()).filter(|c| c.is_element()));
                } else {
                    items.push(c);
                }
            }
            for c in items {
                let kind = c.tag_name().name();
                if !matches!(kind, "r" | "br" | "fld" | "m" | "oMathPara" | "oMath") {
                    continue;
                }
                let mut r = l.letters.clone();
                let rp = c.kid("rPr");
                if let Some(rp) = rp {
                    r.over(&Letters::read(rp));
                }
                let to = rp
                    .and_then(|r| r.kid("hlinkClick"))
                    .and_then(|h| h.rel("id"))
                    .and_then(|i| self.rels.get(i));
                let link = to.filter(|r| r.outside).map(|r| Rc::new(Target::Web(r.target.clone())));
                top = top.max(r.size.unwrap_or(18.0) * shrink);
                let look = Rc::new(self.look(&r, shrink, link.clone(), 'a', ground));
                first.get_or_insert(r.clone());
                match kind {
                    "br" => pieces.push(Piece::Break(look)),
                    "m" | "oMathPara" | "oMath" => {
                        self.ink.miss("equations, shown as plain text");
                        let t = super::docx::math(c, 0);
                        empty &= t.is_empty();
                        pieces.push(Piece::Text(t, look));
                    }
                    "fld" if c.at("type") == Some("slidenum") => {
                        empty = false;
                        pieces.push(Piece::Text(self.number.clone(), look));
                    }
                    _ => {
                        let t = c.kid("t").map(|t| t.words()).unwrap_or_default();
                        empty &= t.is_empty();
                        for (i, line) in t.split(['\u{B}', '\n']).enumerate() {
                            if i > 0 {
                                pieces.push(Piece::Break(look.clone()));
                            }
                            for (j, part) in line.split('\t').enumerate() {
                                if j > 0 {
                                    pieces.push(Piece::Tab(look.clone()));
                                }
                                for (like, s) in scripts(part) {
                                    let look = if like == 'a' {
                                        look.clone()
                                    } else {
                                        Rc::new(self.look(&r, shrink, link.clone(), like, ground))
                                    };
                                    pieces.push(Piece::Text(s, look));
                                }
                            }
                        }
                    }
                }
            }
            let mut end = l.letters.clone();
            if let Some(e) = p.kid("endParaRPr") {
                end.over(&Letters::read(e));
            }
            let size = if top > 0.0 {
                top
            } else {
                end.size.unwrap_or(18.0) * shrink
            };
            let far = |r: Option<Room>| match r {
                Some(Room::Share(v)) => v * size * 1.2,
                Some(Room::Points(v)) => v * shrink,
                None => 0.0,
            };
            let left = l.left.unwrap_or(0.0).max(0.0);
            let mut para = Para {
                align: l.align.unwrap_or_default(),
                left,
                right: l.right.unwrap_or(0.0).max(0.0),
                first: l.first.unwrap_or(0.0).max(-left),
                before: if out.is_empty() { 0.0 } else { far(l.before) },
                after: far(l.after),
                line: match l.line {
                    Some(Room::Share(v)) => Spacing::Times((v - less).max(0.1)),
                    Some(Room::Points(v)) => Spacing::Exactly((v * shrink).max(0.5)),
                    None => Spacing::Times(1.0 - less),
                },
                tab: l.tab.filter(|t| *t > 1.0).unwrap_or(72.0),
                tabs: l.tabs.clone().unwrap_or_default(),
                rtl: l.rtl.unwrap_or(false),
                end: Rc::new(self.look(&end, shrink, None, 'a', ground)),
                single: !body.wrap,
                ..Default::default()
            };
            if para.rtl {
                para.align = match para.align {
                    // Sides are named as they are seen.
                    Align::Start if l.align.is_some() => Align::End,
                    Align::End => Align::Start,
                    a => a,
                };
            }
            let label = match l.bullet.as_ref().filter(|_| !empty) {
                Some(Bullet::Letter(t)) => Some(t.clone()),
                Some(Bullet::Count(kind, start)) => {
                    let n = match &counts[depth] {
                        Some((k, n)) if k == kind => n + 1,
                        _ => *start,
                    };
                    counts[depth] = Some((kind.clone(), n));
                    Some(auto_number(kind, n))
                }
                Some(Bullet::Picture(id)) => {
                    let part = self.rels.get(id).filter(|r| !r.outside).map(|r| r.target.clone());
                    let pack = &mut *self.pack;
                    let shot = part.and_then(|t| self.ink.picture(&t, || pack.bytes(&t)));
                    if let Some(shot) = shot {
                        let h = size * 0.7;
                        let w = h * shot.w / shot.h;
                        let ops = vec![Op::Picture {
                            shot,
                            area: [0.0, 0.0, w, h],
                            crop: [0.0; 4],
                            alpha: 1.0,
                        }];
                        pieces.insert(0, Piece::Object(Rc::new(super::lines::Inline { w, h, drop: 0.0, ops })));
                        pieces.insert(1, Piece::Tab(para.end.clone()));
                    }
                    None
                }
                _ => None,
            };
            if !empty {
                counts[depth + 1..].iter_mut().for_each(|c| *c = None);
                if !matches!(l.bullet, Some(Bullet::Count(..))) {
                    counts[depth] = None;
                }
            }
            if let Some(t) = label {
                let mut b = first.clone().unwrap_or(end);
                (b.under, b.strike, b.raise) = (None, None, None);
                if l.bullet_colour.is_some() {
                    b.colour.clone_from(&l.bullet_colour);
                }
                let mut t = t;
                if let Some(f) = l.bullet_font.as_ref().filter(|f| !f.is_empty()) {
                    if symbols::is_symbolic(f) {
                        t = symbols::plain(f, &t);
                        b.fonts = [Some("Arial".into()), None, None];
                    } else {
                        b.fonts[0] = Some(f.clone());
                    }
                }
                let full = b.size.unwrap_or(18.0);
                b.size = Some(match l.bullet_size {
                    Some(Room::Share(v)) => full * v,
                    Some(Room::Points(v)) => v,
                    None => full,
                });
                let look = Rc::new(self.look(&b, shrink, None, 'a', ground));
                pieces.insert(0, Piece::Text(t, look.clone()));
                pieces.insert(1, Piece::Tab(look));
                if para.first >= 0.0 {
                    // Without a hanging indent the text follows the bullet directly.
                    pieces.remove(1);
                }
            }
            para.pieces = pieces;
            out.push(Block::Para(Rc::new(para)));
        }
        Ok(out)
    }
    /// Text placed in a box: left, top, right, bottom.
    pub fn place(&mut self, blocks: &[Block], [l, t, r, b]: [f64; 4], body: &Body) -> Result<Vec<Op>> {
        let (w, h) = (r - l, b - t);
        let turned = body.turn != 0;
        let (w, h) = if turned { (h, w) } else { (w, h) };
        let mut width = (w - body.pad[1] - body.pad[3]).max(1.0);
        let (n, gap) = body.columns;
        if n > 1 {
            width = ((width - gap * (n - 1) as f64) / n as f64).max(5.0);
        }
        let mut press = Press::new(self.ink);
        let mut shift = 0.0;
        if !body.wrap {
            // The text is as wide as it is, around the box's own alignment.
            let own = press.extent(blocks)?.1;
            let centred = matches!(blocks.first(), Some(Block::Para(p)) if p.align == Align::Centre);
            let end = matches!(blocks.first(), Some(Block::Para(p)) if p.align == Align::End);
            if centred || body.centred {
                shift = (width - own) / 2.0;
            } else if end {
                shift = width - own;
            }
            width = own.max(1.0);
        } else if body.centred {
            let own = press.extent(blocks)?.1.min(width) + 0.1;
            shift = (width - own) / 2.0;
            width = own;
        }
        let (mut ops, mut tall) = press.boxed(blocks, width)?;
        let room = h - body.pad[0] - body.pad[2];
        if n > 1 && tall > room {
            (ops, tall) = press.columns_in(blocks, width, room, n, gap)?;
        }
        let down = (room - tall) * body.valign;
        // Text taller than its box runs over the lower edge first.
        let down = if body.valign < 0.75 && tall > room && body.valign > 0.0 {
            down.max(-body.pad[0])
        } else {
            down
        };
        let at = Op::moved(body.pad[3] + shift, body.pad[0] + down, ops);
        let m = match body.turn {
            90 => ff_pdf::geom::Matrix([0.0, 1.0, -1.0, 0.0, r, t]),
            270 => ff_pdf::geom::Matrix([0.0, -1.0, 1.0, 0.0, l, b]),
            _ => ff_pdf::geom::Matrix::translate(l, t),
        };
        Ok(vec![Op::Group {
            m,
            clip: None,
            ops: vec![at],
        }])
    }
    /// Everything in a tree of shapes, in drawing order.
    pub fn tree(&mut self, e: El, find: &dyn Fn(El) -> Option<Held>, depth: usize) -> Result<Vec<Op>> {
        let mut out = vec![];
        if depth > 30 {
            return Ok(out);
        }
        for c in e.children().filter(|c| c.is_element()) {
            out.extend(self.one(c, find, depth)?);
        }
        Ok(out)
    }
    /// The box of an object: the one set for it, or its own.
    fn frame(&mut self, x: Option<El>) -> Option<Frame> {
        let own = x.and_then(Frame::read);
        match self.placed.take() {
            Some(p) => {
                let o = own.unwrap_or(p);
                Some(Frame {
                    x: p.x,
                    y: p.y,
                    w: p.w,
                    h: p.h,
                    ..o
                })
            }
            None => own,
        }
    }
    pub fn one(&mut self, c: El, find: &dyn Fn(El) -> Option<Held>, depth: usize) -> Result<Vec<Op>> {
        let hidden = c
            .children()
            .filter(|n| n.is_element())
            .take(1)
            .any(|n| n.kid("cNvPr").and_then(|p| p.at("hidden")).is_some_and(on));
        if hidden {
            return Ok(vec![]);
        }
        Ok(match c.tag_name().name() {
            "sp" | "cxnSp" => self.shape(c, find(c))?,
            "pic" => {
                let held = find(c).unwrap_or_default();
                let pr = c.kid("spPr");
                let mut s = Shape::read(pr, c.kid("style"), &self.palette.theme.clone(), None);
                let Some(f) = self.frame(pr.and_then(|p| p.kid("xfrm"))).or(held.frame) else {
                    return Ok(vec![]);
                };
                if let Some(b) = c.kid("blipFill") {
                    let q = b.kid("blip").and_then(|b| b.rel("embed"));
                    if q.is_none() {
                        self.ink.miss("pictures stored outside the file");
                    }
                    s.paint = q.map(|q| Paint::Picture(q.to_owned(), crop(b), false, 1.0));
                }
                let nv = c.kid("nvPicPr").and_then(|n| n.kid("nvPr"));
                if nv.is_some_and(|n| n.kid("videoFile").is_some() || n.kid("audioFile").is_some()) {
                    self.ink.miss("films and sounds, shown as a picture");
                }
                let ops = s.draw(self.ink, self.pack, &self.rels.clone(), &self.palette, f.w, f.h);
                vec![Op::Group {
                    m: f.matrix(true),
                    clip: None,
                    ops,
                }]
            }
            "grpSp" => {
                let f = self.frame(c.path("grpSpPr/xfrm"));
                let ops = self.tree(c, find, depth + 1)?;
                match f {
                    Some(f) => vec![Op::Group {
                        m: f.group(),
                        clip: None,
                        ops,
                    }],
                    None => ops,
                }
            }
            "graphicFrame" => {
                let Some(f) = self.frame(c.kid("xfrm")) else {
                    return Ok(vec![]);
                };
                let Some(data) = c.path("graphic/graphicData") else {
                    return Ok(vec![]);
                };
                let mut ops = vec![];
                for g in data.children().filter(|g| g.is_element()) {
                    match g.tag_name().name() {
                        "tbl" => {
                            let t = self.table(g)?;
                            let wide: f64 = t.grid.iter().sum();
                            let (o, _) = Press::new(self.ink).boxed(&[Block::Table(Rc::new(t))], wide.max(1.0))?;
                            ops.extend(o);
                        }
                        "chart" => {
                            let part = g.rel("id").and_then(|i| self.rels.get(i)).filter(|r| !r.outside);
                            let part = part.filter(|r| r.kind == "chart").map(|r| r.target.clone());
                            let drawn = match part {
                                Some(p) => super::chart::draw(self, &p, f.w, f.h)?,
                                None => None,
                            };
                            match drawn {
                                Some(o) => ops.extend(o),
                                None => {
                                    self.ink.miss("charts");
                                    ops.push(super::docx::outline(f.w, f.h));
                                }
                            }
                        }
                        "relIds" => match self.diagram(g)? {
                            Some(o) => ops.extend(o),
                            None => {
                                self.ink.miss("SmartArt drawings");
                                ops.push(super::docx::outline(f.w, f.h));
                            }
                        },
                        "oleObj" | "AlternateContent" => {
                            // An embedded document brings a picture of itself.
                            if let Some(p) = g.descendants().filter(|d| d.is("pic")).fold(None, |_, d| Some(d)) {
                                let q = p.path("blipFill/blip").and_then(|b| b.rel("embed"));
                                let part = q
                                    .and_then(|q| self.rels.get(q))
                                    .filter(|r| !r.outside)
                                    .map(|r| r.target.clone());
                                let pack = &mut *self.pack;
                                if let Some(shot) = part.and_then(|t| self.ink.picture(&t, || pack.bytes(&t))) {
                                    ops.push(Op::Picture {
                                        shot,
                                        area: [0.0, 0.0, f.w, f.h],
                                        crop: [0.0; 4],
                                        alpha: 1.0,
                                    });
                                    continue;
                                }
                            }
                            self.ink.miss("embedded objects");
                            ops.push(super::docx::outline(f.w, f.h));
                        }
                        _ => {}
                    }
                }
                vec![Op::moved(f.x, f.y, ops)]
            }
            "AlternateContent" => {
                // The first variant may need abilities this reader does not have.
                let known = |c: &El| {
                    c.is("Choice")
                        && matches!(c.at("Requires"), Some("p14" | "a14" | "wps" | "p15" | "v"))
                        && c.children()
                            .any(|d| d.is("sp") || d.is("pic") || d.is("grpSp") || d.is("graphicFrame"))
                };
                let pick = c.children().find(known).or(c.kid("Fallback"));
                if newer(c) {
                    self.ink.miss("charts of the newest kinds, such as waterfalls");
                }
                match pick {
                    Some(p) => self.tree(p, find, depth + 1)?,
                    None => {
                        self.ink.miss("objects of a newer kind");
                        vec![]
                    }
                }
            }
            "contentPart" => {
                self.ink.miss("handwriting");
                vec![]
            }
            _ => vec![],
        })
    }
    fn shape(&mut self, c: El, held: Option<Held>) -> Result<Vec<Op>> {
        let pr = c.kid("spPr");
        let theme = self.palette.theme.clone();
        let s = Shape::read(pr, c.kid("style"), &theme, held.as_ref().map(|h| &h.shape));
        let own = self.frame(pr.and_then(|p| p.kid("xfrm")));
        let Some(mut f) = own.or(held.as_ref().and_then(|h| h.frame)) else {
            return Ok(vec![]);
        };
        let mut words = vec![];
        if let Some(t) = c.kid("txBody") {
            let body = Body::read(t.kid("bodyPr"), held.as_ref().map_or(&Body::default(), |h| &h.body));
            let mut base = held.as_ref().map_or(&self.other, |h| &h.levels).clone();
            if let Some(tint) = c.path("style/fontRef").and_then(Tint::read) {
                for l in &mut base {
                    l.letters.colour = Some(tint.clone());
                }
            }
            let blocks = self.text(t, &base, &body, None)?;
            let some = blocks
                .iter()
                .any(|b| matches!(b, Block::Para(p) if !p.pieces.is_empty()));
            if some {
                let at = |f: &Frame| {
                    let turn = t.kid("txXfrm").is_none();
                    let _ = turn;
                    s.inside(f.w, f.h)
                };
                if body.grows && body.wrap && body.turn == 0 {
                    // The program that saved the file already fitted the box; only a missing height is filled in.
                    if f.h < 1.0 {
                        f.h = Press::new(self.ink)
                            .boxed(&blocks, (f.w - body.pad[1] - body.pad[3]).max(1.0))?
                            .1
                            + body.pad[0]
                            + body.pad[2];
                    }
                }
                let flipped = f.flip[1];
                let ops = self.place(&blocks, at(&f), &body)?;
                let turn = body_turn(t);
                // Text in a shape that stands on its head is turned with it.
                let f = Frame {
                    turn: f.turn + turn + if flipped { 180.0 } else { 0.0 },
                    ..f
                };
                words = vec![Op::Group {
                    m: f.matrix(false),
                    clip: None,
                    ops,
                }];
            }
        }
        // A text in a diagram may stand in a box of its own.
        if let (Some(x), Some(t)) = (c.kid("txXfrm").and_then(Frame::read), c.kid("txBody")) {
            let body = Body::read(t.kid("bodyPr"), &Body::default());
            let mut base = self.other.clone();
            if let Some(tint) = c.path("style/fontRef").and_then(Tint::read) {
                for l in &mut base {
                    l.letters.colour = Some(tint.clone());
                }
            }
            let blocks = self.text(t, &base, &body, None)?;
            let ops = self.place(&blocks, [0.0, 0.0, x.w, x.h], &body)?;
            words = vec![Op::Group {
                m: x.matrix(false),
                clip: None,
                ops,
            }];
        }
        let mut out = vec![Op::Group {
            m: f.matrix(true),
            clip: None,
            ops: s.draw(self.ink, self.pack, &self.rels.clone(), &self.palette, f.w, f.h),
        }];
        out.extend(words);
        let to = c
            .descendants()
            .find(|d| d.is("cNvPr"))
            .and_then(|n| n.kid("hlinkClick"))
            .and_then(|h| h.rel("id"));
        if let Some(r) = to.and_then(|i| self.rels.get(i)).filter(|r| r.outside) {
            out.push(Op::Link {
                area: [f.x, f.y, f.w, f.h],
                to: Target::Web(r.target.clone()),
                tag: 0,
            });
        }
        Ok(out)
    }
    /// The drawing a program stored for a diagram.
    pub fn diagram(&mut self, g: El) -> Result<Option<Vec<Op>>> {
        let Some(data) = g.rel("dm").and_then(|i| self.rels.get(i)).map(|r| r.target.clone()) else {
            return Ok(None);
        };
        let Some(t) = self.pack.text(&data) else {
            return Ok(None);
        };
        let Ok(d) = tree(&t) else { return Ok(None) };
        let id = d
            .descendants()
            .find(|n| n.is("dataModelExt"))
            .and_then(|n| n.at("relId"));
        let Some(part) = id.and_then(|i| self.rels.get(i)).map(|r| r.target.clone()) else {
            return Ok(None);
        };
        let Some(t) = self.pack.text(&part) else {
            return Ok(None);
        };
        let Ok(d) = tree(&t) else { return Ok(None) };
        let Some(tree) = d.root_element().kid("spTree") else {
            return Ok(None);
        };
        let own = Rc::new(self.pack.rels(&part));
        let outer = std::mem::replace(&mut self.rels, own);
        let r = self.tree(tree, &|_| None, 1);
        self.rels = outer;
        Ok(Some(r?).filter(|o| !o.is_empty()))
    }
    fn table(&mut self, g: El) -> Result<Table> {
        let pr = g.kid("tblPr");
        let yes = |k: &str| pr.and_then(|p| p.at(k)).is_some_and(on);
        let id = pr
            .and_then(|p| p.kid("tableStyleId"))
            .map(|i| i.words())
            .unwrap_or_default();
        let id = id.trim();
        let style = match self.tables.get(id) {
            Some(s) => s.clone(),
            None if id.eq_ignore_ascii_case("{5C22544A-7EE6-4342-B048-85BDC9FD1C3A}") => TableStyle::usual(),
            None => {
                if !id.is_empty() && !id.starts_with("{2D5ABB26") {
                    self.ink.miss("ready-made colours of a table");
                }
                TableStyle::default()
            }
        };
        let grid: Vec<f64> = g
            .kid("tblGrid")
            .into_iter()
            .flat_map(|g| g.kids("gridCol"))
            .take(500)
            .map(|c| (c.number("w").unwrap_or(0.0) / EMU).clamp(1.0, 10_000.0))
            .collect();
        let rows: Vec<El> = g.kids("tr").take(2000).collect();
        let (nr, nc) = (rows.len(), grid.len());
        let mut t = Table {
            grid,
            fixed: true,
            ..Default::default()
        };
        for (i, r) in rows.iter().enumerate() {
            let mut row = Row {
                height: (r.number("h").unwrap_or(0.0) / EMU).clamp(0.0, 14_000.0),
                ..Default::default()
            };
            for (j, c) in r.kids("tc").enumerate().take(nc) {
                if c.at("hMerge").is_some_and(on) || c.at("vMerge").is_some_and(on) {
                    continue;
                }
                let span = c.whole("gridSpan").unwrap_or(1).clamp(1, (nc - j) as i64) as usize;
                let down = c.whole("rowSpan").unwrap_or(1).clamp(1, (nr - i) as i64) as usize;
                let (head, foot) = (yes("firstRow") && i == 0, yes("lastRow") && i + 1 == nr);
                let (left, right) = (yes("firstCol") && j == 0, yes("lastCol") && j + span == nc);
                let across = i - (yes("firstRow") && i > 0) as usize;
                let along = j - (yes("firstCol") && j > 0) as usize;
                let mut fill: Option<Paint> = None;
                let mut letters = Letters::default();
                let mut edges: [Option<Edge>; 4] = [None; 4];
                for (name, applies) in [
                    ("wholeTbl", true),
                    ("band1V", yes("bandCol") && along.is_multiple_of(2)),
                    ("band2V", yes("bandCol") && !along.is_multiple_of(2)),
                    ("band1H", yes("bandRow") && !head && !foot && across.is_multiple_of(2)),
                    ("band2H", yes("bandRow") && !head && !foot && !across.is_multiple_of(2)),
                    ("lastCol", right),
                    ("firstCol", left),
                    ("lastRow", foot),
                    ("firstRow", head),
                ] {
                    let Some(p) = style.parts.get(name).filter(|_| applies) else {
                        continue;
                    };
                    if p.fill.is_some() {
                        fill.clone_from(&p.fill);
                    }
                    letters.over(&p.letters);
                    let whole = name == "wholeTbl";
                    for (k, (outer, inner)) in [
                        (i == 0 || !whole, 4),
                        (j + span == nc || !whole, 5),
                        (i + down == nr || !whole, 4),
                        (j == 0 || !whole, 5),
                    ]
                    .into_iter()
                    .enumerate()
                    {
                        if let Some(p) = &p.edges[if outer { k } else { inner }] {
                            edges[k] = self.edge(p);
                        }
                    }
                }
                let cp = c.kid("tcPr");
                if let Some(p) = cp.and_then(Paint::read) {
                    fill = Some(p);
                }
                for (k, n) in ["lnT", "lnR", "lnB", "lnL"].into_iter().enumerate() {
                    if let Some(l) = cp.and_then(|c| c.kid(n)) {
                        let pen = super::drawing::Pen::read(l);
                        if pen.paint.is_some() {
                            edges[k] = self.edge(&pen);
                        }
                    }
                }
                let far = |k: &str, d: f64| cp.and_then(|c| c.number(k)).map_or(d, |v| (v / EMU).clamp(0.0, 500.0));
                let back = fill.as_ref().and_then(|p| p.ink(&self.palette, [0.0; 4]));
                if matches!(fill, Some(Paint::Picture(..))) {
                    self.ink.miss("pictures behind table cells");
                }
                let ground = match &back {
                    Some(Fill::Flat(c, _)) => Some(*c),
                    _ => None,
                };
                let mut base = self.other.clone();
                base.iter_mut().for_each(|l| l.letters.over(&letters));
                let blocks = match c.kid("txBody") {
                    Some(b) => self.text(b, &base, &Body::default(), ground)?,
                    None => vec![],
                };
                row.cells.push(Cell {
                    col: j,
                    span,
                    rows: down,
                    blocks,
                    pad: [far("marT", 3.6), far("marR", 7.2), far("marB", 3.6), far("marL", 7.2)],
                    edges,
                    back,
                    valign: match cp.and_then(|c| c.at("anchor")) {
                        Some("ctr") => 0.5,
                        Some("b") => 1.0,
                        _ => 0.0,
                    },
                    turn: match cp.and_then(|c| c.at("vert")) {
                        Some("vert") => 90,
                        Some("vert270") => 270,
                        _ => 0,
                    },
                });
            }
            t.rows.push(row);
        }
        Ok(t)
    }
    fn edge(&self, p: &super::drawing::Pen) -> Option<Edge> {
        let s = p.stroke(&self.palette)?;
        Some(Edge {
            width: s.width,
            colour: s.colour,
            rule: if s.dash.is_empty() { Rule::Single } else { Rule::Dashed },
            gap: 0.0,
        })
    }
}
/// The turn a text has on top of its shape's.
fn body_turn(t: El) -> f64 {
    t.kid("bodyPr").and_then(|b| b.number("rot")).unwrap_or(0.0) / 60_000.0
}
/// Text divided by the kind of its letters, each with a letter that stands for it.
pub fn scripts(t: &str) -> Vec<(char, String)> {
    let kind = |c: char| {
        if ff_pdf::bidi::is_rtl(c)
            || matches!(c as u32, 0x2E80..=0x9FFF | 0xAC00..=0xD7AF | 0xF900..=0xFAFF | 0xFF00..=0xFFEF)
        {
            c
        } else {
            'a'
        }
    };
    let mut out: Vec<(char, String)> = vec![];
    for c in t.chars() {
        let k = kind(c);
        match out.last_mut() {
            Some(l) if (l.0 == 'a') == (k == 'a') || !c.is_alphanumeric() => l.1.push(c),
            _ => out.push((k, c.to_string())),
        }
    }
    out
}
fn auto_number(kind: &str, n: i64) -> String {
    let format = if kind.starts_with("alphaLc") {
        "lowerLetter"
    } else if kind.starts_with("alphaUc") {
        "upperLetter"
    } else if kind.starts_with("romanLc") {
        "lowerRoman"
    } else if kind.starts_with("romanUc") {
        "upperRoman"
    } else {
        "decimal"
    };
    let t = super::flow::numbered(n, format);
    if kind.ends_with("ParenBoth") {
        format!("({t})")
    } else if kind.ends_with("ParenR") {
        format!("{t})")
    } else if kind.ends_with("Period") {
        format!("{t}.")
    } else {
        t
    }
}
/// Whether paragraphs hold the number of the page. Used for notes.
pub fn numbered(b: &[Block]) -> bool {
    b.iter()
        .any(|b| matches!(b, Block::Para(p) if p.pieces.iter().any(|x| matches!(x, Piece::Number(Number::Page, _)))))
}
