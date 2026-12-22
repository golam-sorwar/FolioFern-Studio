//! Shapes, colours and fills that Word, Excel and PowerPoint files describe in the same way.
use super::{
    ink::{hex, Fill, Ink, Op, Rgb, Seg, Stroke},
    pack::{El, Pack, Rels, Step},
};
use ff_pdf::geom::Matrix;
use std::collections::HashMap;

/// English Metric Units per point.
pub const EMU: f64 = 12_700.0;

/// A colour as it is written: its source and what is done to it.
#[derive(Debug, Clone, PartialEq)]
pub struct Tint {
    base: Base,
    mods: Vec<(String, f64)>,
}
#[derive(Debug, Clone, PartialEq)]
enum Base {
    Own(Rgb),
    Theme(String),
}
#[derive(Debug, Clone, PartialEq)]
pub enum Paint {
    None,
    Flat(Tint),
    Shade(Vec<(f64, Tint)>, Option<f64>),
    /// Relationship of a picture, its crop, whether it is repeated, and its opacity.
    Picture(String, [f64; 4], bool, f64),
    /// The fill of the group around it.
    Group,
}
#[derive(Debug, Clone, Default)]
pub struct Theme {
    pub colours: HashMap<String, Rgb>,
    /// Fonts for headings and text, by script: `latin`, `ea`, `cs`.
    pub major: HashMap<String, String>,
    pub minor: HashMap<String, String>,
    fills: Vec<Paint>,
    backs: Vec<Paint>,
    lines: Vec<Pen>,
}
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Pen {
    pub width: Option<f64>,
    pub paint: Option<Paint>,
    pub dash: Option<String>,
    pub head: Option<(String, f64, f64)>,
    pub tail: Option<(String, f64, f64)>,
    pub round: bool,
}
/// The theme with the names a slide or document uses for its colours.
#[derive(Debug, Clone, Default)]
pub struct Palette {
    pub theme: std::rc::Rc<Theme>,
    pub map: HashMap<String, String>,
    /// The colour a style leaves open.
    pub open: Option<(Rgb, f64)>,
}

fn named(n: &str) -> Option<Rgb> {
    let s = match n {
        "black" => "000000",
        "white" => "FFFFFF",
        "red" => "FF0000",
        "green" => "008000",
        "blue" => "0000FF",
        "yellow" => "FFFF00",
        "gray" | "grey" => "808080",
        "lightGray" | "ltGray" => "D3D3D3",
        "darkGray" | "dkGray" => "A9A9A9",
        "orange" => "FFA500",
        "purple" => "800080",
        "cyan" => "00FFFF",
        "magenta" => "FF00FF",
        "navy" => "000080",
        "silver" => "C0C0C0",
        "maroon" => "800000",
        "lime" => "00FF00",
        "teal" => "008080",
        _ => return None,
    };
    hex(s)
}
fn hsl([r, g, b]: [f64; 3]) -> [f64; 3] {
    let (max, min) = (r.max(g).max(b), r.min(g).min(b));
    let (l, d) = ((max + min) / 2.0, max - min);
    if d < 1e-9 {
        return [0.0, 0.0, l];
    }
    let s = d / (1.0 - (2.0 * l - 1.0).abs()).max(1e-9);
    let h = if max == r {
        ((g - b) / d).rem_euclid(6.0)
    } else if max == g {
        (b - r) / d + 2.0
    } else {
        (r - g) / d + 4.0
    };
    [h / 6.0, s, l]
}
fn unhsl([h, s, l]: [f64; 3]) -> [f64; 3] {
    let c = (1.0 - (2.0 * l - 1.0).abs()) * s;
    let h = h.rem_euclid(1.0) * 6.0;
    let x = c * (1.0 - (h % 2.0 - 1.0).abs());
    let m = l - c / 2.0;
    let v = match h as u8 {
        0 => [c, x, 0.0],
        1 => [x, c, 0.0],
        2 => [0.0, c, x],
        3 => [0.0, x, c],
        4 => [x, 0.0, c],
        _ => [c, 0.0, x],
    };
    v.map(|v| (v + m).clamp(0.0, 1.0))
}
/// Lightens or darkens a colour as spreadsheets do, from -1 to 1.
pub fn lighter(c: Rgb, by: f64) -> Rgb {
    let mut h = hsl(c.map(|v| v as f64 / 255.0));
    h[2] = if by < 0.0 {
        h[2] * (1.0 + by)
    } else {
        h[2] * (1.0 - by) + by
    };
    unhsl(h).map(|v| (v * 255.0).round() as u8)
}
impl Tint {
    pub fn flat(c: Rgb) -> Self {
        Self {
            base: Base::Own(c),
            mods: vec![],
        }
    }
    pub fn theme(n: &str) -> Self {
        Self {
            base: Base::Theme(n.into()),
            mods: vec![],
        }
    }
    /// Reads the colour inside an element.
    pub fn read(e: El) -> Option<Self> {
        let c = e
            .children()
            .filter(|c| c.is_element())
            .find(|c| c.tag_name().name().ends_with("Clr"))?;
        let base = match c.tag_name().name() {
            "srgbClr" => Base::Own(hex(c.at("val")?)?),
            "sysClr" => Base::Own(c.at("lastClr").and_then(hex).unwrap_or(match c.at("val") {
                Some("window") => [255; 3],
                _ => [0; 3],
            })),
            "schemeClr" => Base::Theme(c.at("val")?.to_owned()),
            "prstClr" => Base::Own(named(c.at("val")?).unwrap_or([128; 3])),
            "scrgbClr" => Base::Own(["r", "g", "b"].map(|k| {
                let v = (c.number(k).unwrap_or(0.0) / 100_000.0).clamp(0.0, 1.0);
                (v.powf(1.0 / 2.2) * 255.0).round() as u8
            })),
            "hslClr" => {
                let v = [
                    c.number("hue").unwrap_or(0.0) / 21_600_000.0,
                    c.number("sat").unwrap_or(0.0) / 100_000.0,
                    c.number("lum").unwrap_or(0.0) / 100_000.0,
                ];
                Base::Own(unhsl(v).map(|v| (v * 255.0).round() as u8))
            }
            _ => return None,
        };
        let mods = c
            .children()
            .filter(|m| m.is_element())
            .take(20)
            .map(|m| {
                (
                    m.tag_name().name().to_owned(),
                    m.number("val").unwrap_or(0.0) / 100_000.0,
                )
            })
            .collect();
        Some(Self { base, mods })
    }
}
impl Palette {
    pub fn named(&self, n: &str) -> Option<Rgb> {
        let n = self.map.get(n).map_or(n, String::as_str);
        let n = match n {
            "tx1" | "dark1" | "text1" => "dk1",
            "tx2" | "dark2" | "text2" => "dk2",
            "bg1" | "light1" | "background1" => "lt1",
            "bg2" | "light2" | "background2" => "lt2",
            "hyperlink" => "hlink",
            "followedHyperlink" => "folHlink",
            n => n,
        };
        self.theme.colours.get(n).copied().or(match n {
            "dk1" | "dk2" => Some([0; 3]),
            "lt1" | "lt2" => Some([255; 3]),
            _ => None,
        })
    }
    /// The colour that is seen, and its opacity.
    pub fn colour(&self, t: &Tint) -> (Rgb, f64) {
        let (c, mut alpha) = match &t.base {
            Base::Own(c) => (*c, 1.0),
            Base::Theme(n) if n == "phClr" => self.open.unwrap_or(([0; 3], 1.0)),
            Base::Theme(n) => (self.named(n).unwrap_or([0; 3]), 1.0),
        };
        let mut v = c.map(|v| v as f64 / 255.0);
        for (k, a) in &t.mods {
            let light = |v: [f64; 3], i: usize, f: &dyn Fn(f64) -> f64| {
                let mut h = hsl(v);
                h[i] = f(h[i]);
                if i > 0 {
                    h[i] = h[i].clamp(0.0, 1.0);
                }
                unhsl(h)
            };
            match k.as_str() {
                "alpha" => alpha = a.clamp(0.0, 1.0),
                "alphaMod" => alpha *= a.clamp(0.0, 1.0),
                "lumMod" => v = light(v, 2, &|l| l * a),
                "lumOff" => v = light(v, 2, &|l| l + a),
                "satMod" => v = light(v, 1, &|s| s * a),
                "satOff" => v = light(v, 1, &|s| s + a),
                "hueOff" => v = light(v, 0, &|h| h + a * 100_000.0 / 21_600_000.0),
                "shade" => v = v.map(|c| (c.powf(2.2) * a).max(0.0).powf(1.0 / 2.2)),
                "tint" => v = v.map(|c| (c.powf(2.2) * a + 1.0 - a).clamp(0.0, 1.0).powf(1.0 / 2.2)),
                "gray" => v = [v[0] * 0.3 + v[1] * 0.59 + v[2] * 0.11; 3],
                "inv" => v = v.map(|c| 1.0 - c),
                _ => {}
            }
        }
        (v.map(|c| (c.clamp(0.0, 1.0) * 255.0).round() as u8), alpha)
    }
}

impl Theme {
    pub fn read(e: El) -> Self {
        let mut t = Self::default();
        let Some(all) = e.kid("themeElements") else { return t };
        let none = Palette::default();
        for c in all
            .kid("clrScheme")
            .into_iter()
            .flat_map(|c| c.children())
            .filter(|c| c.is_element())
        {
            if let Some(v) = Tint::read(c) {
                t.colours.insert(c.tag_name().name().to_owned(), none.colour(&v).0);
            }
        }
        let fonts = |n: &str| -> HashMap<String, String> {
            let f = all.path("fontScheme").and_then(|f| f.kid(n));
            f.into_iter()
                .flat_map(|f| f.children())
                .filter(|c| c.is_element())
                .filter_map(|c| {
                    let key = c.at("script").unwrap_or(c.tag_name().name());
                    let v = c.at("typeface").filter(|v| !v.is_empty())?;
                    Some((key.to_owned(), v.to_owned()))
                })
                .collect()
        };
        (t.major, t.minor) = (fonts("majorFont"), fonts("minorFont"));
        let format = all.kid("fmtScheme");
        let paints = |n: &str| -> Vec<Paint> {
            let l = format.and_then(|f| f.kid(n));
            l.into_iter()
                .flat_map(|l| l.children())
                .filter(|c| c.is_element())
                .map(|c| Paint::one(c).unwrap_or(Paint::None))
                .collect()
        };
        t.fills = paints("fillStyleLst");
        t.backs = paints("bgFillStyleLst");
        let l = format.and_then(|f| f.kid("lnStyleLst"));
        t.lines = l.into_iter().flat_map(|l| l.kids("ln")).map(Pen::read).collect();
        t
    }
    /// The font behind a name such as `+mj-lt`.
    pub fn font<'t>(&'t self, n: &'t str) -> &'t str {
        let (set, script) = match n {
            "+mj-lt" => (&self.major, "latin"),
            "+mn-lt" => (&self.minor, "latin"),
            "+mj-ea" => (&self.major, "ea"),
            "+mn-ea" => (&self.minor, "ea"),
            "+mj-cs" => (&self.major, "cs"),
            "+mn-cs" => (&self.minor, "cs"),
            n => return n,
        };
        set.get(script)
            .or_else(|| set.get("latin"))
            .map_or("Calibri", String::as_str)
    }
}
impl Paint {
    /// The fill among the children of an element.
    pub fn read(e: El) -> Option<Self> {
        e.children().filter(|c| c.is_element()).find_map(Self::one)
    }
    fn one(c: El) -> Option<Self> {
        Some(match c.tag_name().name() {
            "noFill" => Self::None,
            "solidFill" => Self::Flat(Tint::read(c)?),
            "grpFill" => Self::Group,
            "gradFill" => {
                let stops: Vec<_> = c
                    .kid("gsLst")?
                    .kids("gs")
                    .take(60)
                    .filter_map(|g| Some((g.number("pos").unwrap_or(0.0) / 100_000.0, Tint::read(g)?)))
                    .collect();
                if stops.is_empty() {
                    return None;
                }
                let lin = c.kid("lin").map(|l| l.number("ang").unwrap_or(0.0) / 60_000.0);
                match (lin, c.kid("path")) {
                    (None, Some(_)) => Self::Shade(stops, None),
                    (a, _) => Self::Shade(stops, Some(a.unwrap_or(0.0))),
                }
            }
            "pattFill" => {
                // A pattern becomes the colour it has from far away.
                let share = c
                    .at("prst")
                    .and_then(|p| p.strip_prefix("pct"))
                    .and_then(|p| p.parse::<f64>().ok());
                let mut t = Tint::read(c.kid("fgClr")?)?;
                if let Some(back) = c.kid("bgClr").and_then(Tint::read) {
                    if let (Base::Own(a), Base::Own(b)) = (&t.base, &back.base) {
                        let k = share.unwrap_or(40.0) / 100.0;
                        let mix = |i: usize| (a[i] as f64 * k + b[i] as f64 * (1.0 - k)).round() as u8;
                        t = Tint::flat([mix(0), mix(1), mix(2)]);
                    }
                }
                Self::Flat(t)
            }
            "blipFill" => {
                let b = c.kid("blip")?;
                let alpha = b.kid("alphaModFix").and_then(|a| a.number("amt")).unwrap_or(100_000.0) / 100_000.0;
                Self::Picture(b.rel("embed")?.to_owned(), crop(c), c.kid("tile").is_some(), alpha)
            }
            _ => return None,
        })
    }
    /// The fill as it is drawn in a box. Pictures are drawn by [`fill`].
    pub fn ink(&self, p: &Palette, area: [f64; 4]) -> Option<Fill> {
        match self {
            Self::Flat(t) => {
                let (c, a) = p.colour(t);
                Some(Fill::Flat(c, a))
            }
            Self::Shade(s, angle) => {
                let v: Vec<_> = s.iter().map(|(at, t)| (*at, p.colour(t))).collect();
                Some(Fill::Shade {
                    alpha: v.iter().map(|s| s.1 .1).sum::<f64>() / v.len().max(1) as f64,
                    stops: v.into_iter().map(|s| (s.0, s.1 .0)).collect(),
                    angle: *angle,
                    area,
                })
            }
            _ => None,
        }
    }
}
/// Share of a picture that is cut off: left, top, right, bottom.
pub fn crop(fill: El) -> [f64; 4] {
    let r = fill.kid("srcRect");
    ["l", "t", "r", "b"].map(|k| {
        let v = r.and_then(|r| r.number(k)).unwrap_or(0.0) / 100_000.0;
        v.clamp(-10.0, 0.99)
    })
}
impl Pen {
    pub fn read(e: El) -> Self {
        let end = |n: &str| {
            let h = e.kid(n)?;
            let size = |k: &str| match h.at(k) {
                Some("sm") => 2.0,
                Some("lg") => 5.0,
                _ => 3.0,
            };
            let kind = h.at("type").unwrap_or("none");
            Some((kind.to_owned(), size("w"), size("len")))
        };
        Self {
            width: e.number("w").map(|w| (w / EMU).clamp(0.0, 200.0)),
            paint: Paint::read(e),
            dash: e.kid("prstDash").and_then(|d| d.at("val")).map(str::to_owned),
            head: end("headEnd"),
            tail: end("tailEnd"),
            round: e.at("cap") == Some("rnd"),
        }
    }
    fn over(self, o: Pen) -> Pen {
        Pen {
            width: o.width.or(self.width),
            paint: o.paint.or(self.paint),
            dash: o.dash.or(self.dash),
            head: o.head.or(self.head),
            tail: o.tail.or(self.tail),
            round: o.round || self.round,
        }
    }
    pub fn stroke(&self, p: &Palette) -> Option<Stroke> {
        let t = match self.paint.as_ref()? {
            Paint::Flat(t) => t,
            Paint::Shade(s, _) => &s.first()?.1,
            _ => return None,
        };
        let (colour, alpha) = p.colour(t);
        let width = self.width.unwrap_or(0.75).max(0.25);
        let d = |v: &[f64]| v.iter().map(|v| v * width).collect::<Vec<_>>();
        Some(Stroke {
            colour,
            alpha,
            width,
            dash: match self.dash.as_deref() {
                Some("dot" | "sysDot") => d(&[1.0, 1.0]),
                Some("dash") => d(&[4.0, 3.0]),
                Some("sysDash") => d(&[3.0, 1.0]),
                Some("lgDash") => d(&[8.0, 3.0]),
                Some("dashDot" | "sysDashDot") => d(&[4.0, 3.0, 1.0, 3.0]),
                Some("lgDashDot") => d(&[8.0, 3.0, 1.0, 3.0]),
                Some("lgDashDotDot" | "sysDashDotDot") => d(&[8.0, 3.0, 1.0, 3.0, 1.0, 3.0]),
                _ => vec![],
            },
            round: self.round,
        })
    }
}

/// Position, turn and mirroring of a shape.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct Frame {
    pub x: f64,
    pub y: f64,
    pub w: f64,
    pub h: f64,
    pub turn: f64,
    pub flip: [bool; 2],
    /// The coordinates its children use.
    pub inner: Option<[f64; 4]>,
}
impl Frame {
    pub fn read(x: El) -> Option<Self> {
        let pair = |n: &str, a: &str, b: &str| {
            let e = x.kid(n)?;
            Some((e.number(a)? / EMU, e.number(b)? / EMU))
        };
        let (px, py) = pair("off", "x", "y")?;
        let (w, h) = pair("ext", "cx", "cy")?;
        let yes = |k: &str| x.at(k).is_some_and(super::pack::on);
        Some(Self {
            x: px,
            y: py,
            w: w.max(0.0),
            h: h.max(0.0),
            turn: x.number("rot").unwrap_or(0.0) / 60_000.0,
            flip: [yes("flipH"), yes("flipV")],
            inner: pair("chOff", "x", "y")
                .zip(pair("chExt", "cx", "cy"))
                .map(|(o, e)| [o.0, o.1, e.0, e.1]),
        })
    }
    /// From the shape's own box, which starts at zero, to where it stands.
    pub fn matrix(&self, mirror: bool) -> Matrix {
        let (cx, cy) = (self.w / 2.0, self.h / 2.0);
        let s = |f: bool| if f && mirror { -1.0 } else { 1.0 };
        Matrix::translate(-cx, -cy)
            .then(Matrix::scale(s(self.flip[0]), s(self.flip[1])))
            .then(Matrix::rotate(self.turn))
            .then(Matrix::translate(self.x + cx, self.y + cy))
    }
    /// From the coordinates of a group's children to those around the group.
    pub fn group(&self) -> Matrix {
        let [x, y, w, h] = self.inner.unwrap_or([self.x, self.y, self.w, self.h]);
        let k = |a: f64, b: f64| if b > 0.0 { a / b } else { 1.0 };
        Matrix::translate(-x, -y)
            .then(Matrix::scale(k(self.w, w), k(self.h, h)))
            .then(self.matrix(true))
    }
}

/// Everything about how one shape is drawn.
#[derive(Debug, Clone, Default)]
pub struct Shape {
    pub preset: String,
    pub adjust: HashMap<String, f64>,
    pub paths: Option<Vec<Outline>>,
    pub paint: Option<Paint>,
    pub pen: Pen,
    /// It has a shadow, a glow or the like, which is not drawn.
    pub effects: bool,
}
#[derive(Debug, Clone, Default)]
pub struct Outline {
    path: Vec<Seg>,
    /// The size its points are measured in.
    size: Option<(f64, f64)>,
    fill: bool,
    stroke: bool,
}
impl Shape {
    /// Reads `spPr`, on top of a style and of what a placeholder inherits.
    pub fn read(pr: Option<El>, style: Option<El>, theme: &Theme, base: Option<&Shape>) -> Self {
        let mut s = base.cloned().unwrap_or_default();
        if let Some(st) = style {
            let pick = |n: &str| {
                let r = st.kid(n)?;
                let i = r.whole("idx").filter(|i| *i > 0)? as usize;
                Some((i, Tint::read(r)))
            };
            let give = |p: &Paint, c: &Option<Tint>| match (p, c) {
                (Paint::Flat(t), Some(c)) => Paint::Flat(joined(c, t)),
                (Paint::Shade(v, a), Some(c)) => {
                    Paint::Shade(v.iter().map(|(at, t)| (*at, joined(c, t))).collect(), *a)
                }
                (p, _) => p.clone(),
            };
            if let Some((i, c)) = pick("fillRef") {
                let (list, i) = if i > 1000 {
                    (&theme.backs, i - 1000)
                } else {
                    (&theme.fills, i)
                };
                s.paint = Some(match (list.get(i - 1), &c) {
                    (Some(p), _) => give(p, &c),
                    (None, Some(c)) => Paint::Flat(c.clone()),
                    _ => Paint::None,
                });
            }
            if let Some((i, c)) = pick("lnRef") {
                let mut p = theme.lines.get(i - 1).cloned().unwrap_or_default();
                p.paint = match (&p.paint, &c) {
                    (Some(q), _) => Some(give(q, &c)),
                    (None, Some(c)) => Some(Paint::Flat(c.clone())),
                    _ => None,
                };
                s.pen = p;
            }
        }
        let Some(pr) = pr else { return s };
        if let Some(g) = pr.kid("prstGeom") {
            s.preset = g.at("prst").unwrap_or("rect").to_owned();
            s.paths = None;
            s.adjust = guides(g.kid("avLst"), &HashMap::new());
        }
        if let Some(g) = pr.kid("custGeom") {
            s.paths = Some(custom(g));
            s.preset = "custom".into();
        }
        if let Some(p) = Paint::read(pr) {
            s.paint = Some(p);
        }
        s.effects = pr.kid("effectLst").is_some_and(|e| e.first_element_child().is_some());
        if let Some(l) = pr.kid("ln") {
            s.pen = std::mem::take(&mut s.pen).over(Pen::read(l));
        }
        s
    }
    /// The fill of a page, from its own description or the theme's list.
    pub fn back(bg: El, p: &mut Palette) -> Option<Shape> {
        let mut s = Shape::default();
        if let Some(own) = bg.kid("bgPr") {
            s.paint = Paint::read(own);
        } else {
            let r = bg.kid("bgRef")?;
            let i = r.whole("idx").and_then(|i| usize::try_from(i).ok())?;
            p.open = Tint::read(r).map(|t| p.colour(&t));
            let t = &p.theme;
            let list = if i > 1000 {
                t.backs.get(i - 1001)
            } else {
                t.fills.get(i.checked_sub(1)?)
            };
            s.paint = list.cloned();
        }
        s.paint.is_some().then_some(s)
    }
    /// Draws the shape into a box of a size that starts at zero.
    pub fn draw(&self, ink: &mut Ink, pack: &mut Pack, rels: &Rels, p: &Palette, w: f64, h: f64) -> Vec<Op> {
        let mut out = vec![];
        let preset = if self.preset.is_empty() { "rect" } else { &self.preset };
        let paths = match &self.paths {
            Some(c) => c
                .iter()
                .map(|o| {
                    let (sw, sh) = o.size.unwrap_or((w * EMU, h * EMU));
                    let m = Matrix::scale(w / sw.max(1e-6), h / sh.max(1e-6));
                    Outline {
                        path: moved(&o.path, m),
                        ..o.clone()
                    }
                })
                .collect(),
            None => outline(preset, w, h, &self.adjust).unwrap_or_else(|| {
                ink.miss("unusual shapes drawn as rectangles");
                vec![Outline::whole(super::ink::oblong(0.0, 0.0, w, h))]
            }),
        };
        if self.effects {
            ink.miss("shadows and other effects");
        }
        let area = [0.0, 0.0, w, h];
        let stroke = self.pen.stroke(p);
        for o in &paths {
            if let (Some(paint), true) = (&self.paint, o.fill) {
                match paint {
                    Paint::Picture(id, crop, tile, alpha) => {
                        let part = rels.get(id).filter(|r| !r.outside).map(|r| r.target.clone());
                        if let Some(shot) = part.and_then(|t| ink.picture(&t, || pack.bytes(&t))) {
                            let mut ops = vec![];
                            if *tile {
                                // A picture of 96 dots per inch, repeated.
                                let (tw, th) = ((shot.w * 0.75).max(4.0), (shot.h * 0.75).max(4.0));
                                let (nx, ny) = ((w / tw).ceil().min(80.0) as usize, (h / th).ceil().min(80.0) as usize);
                                for i in 0..nx * ny {
                                    ops.push(Op::Picture {
                                        shot,
                                        area: [(i % nx) as f64 * tw, (i / nx) as f64 * th, tw, th],
                                        crop: *crop,
                                        alpha: *alpha,
                                    });
                                }
                            } else {
                                ops.push(Op::Picture {
                                    shot,
                                    area,
                                    crop: *crop,
                                    alpha: *alpha,
                                });
                            }
                            out.push(Op::Group {
                                m: Matrix::ID,
                                clip: Some(o.path.clone()),
                                ops,
                            });
                        }
                    }
                    paint => {
                        if let Some(f) = paint.ink(p, area) {
                            out.push(Op::Path {
                                path: o.path.clone(),
                                fill: Some(f),
                                stroke: None,
                            });
                        }
                    }
                }
            }
            if let (Some(s), true) = (&stroke, o.stroke) {
                let mut path = o.path.clone();
                let mut ends = vec![];
                if !matches!(path.last(), Some(Seg::Z)) {
                    for (end, first) in [(&self.pen.head, true), (&self.pen.tail, false)] {
                        if let Some((kind, a, b)) = end.as_ref().filter(|e| e.0 != "none") {
                            ends.extend(arrow(&mut path, first, kind, s, *a, *b));
                        }
                    }
                }
                out.push(Op::Path {
                    path,
                    fill: None,
                    stroke: Some(s.clone()),
                });
                out.extend(ends);
            }
        }
        out
    }
    /// Where text goes: left, top, right, bottom.
    pub fn inside(&self, w: f64, h: f64) -> [f64; 4] {
        let s = w.min(h);
        let adj = |n: &str, d: f64| self.adjust.get(n).copied().unwrap_or(d) / 100_000.0;
        match self.preset.as_str() {
            "ellipse" | "flowChartConnector" | "flowChartOr" | "wedgeEllipseCallout" | "cloud" | "cloudCallout" => {
                let k = 0.1464;
                [w * k, h * k, w * (1.0 - k), h * (1.0 - k)]
            }
            "roundRect" | "round2SameRect" | "wedgeRoundRectCallout" | "flowChartAlternateProcess" => {
                let d = s * adj("adj", 16_667.0).clamp(0.0, 0.5) * 0.2929;
                [d, d, w - d, h - d]
            }
            "diamond" | "flowChartDecision" => [w * 0.25, h * 0.25, w * 0.75, h * 0.75],
            "triangle" => [w * 0.25, h * 0.5, w * 0.75, h],
            "hexagon" | "octagon" => [w * 0.12, h * 0.12, w * 0.88, h * 0.88],
            "homePlate" => [0.0, 0.0, w - s * adj("adj", 50_000.0) / 2.0, h],
            "chevron" => {
                let d = s * adj("adj", 50_000.0);
                if w > 2.0 * d {
                    [d, 0.0, w - d, h]
                } else {
                    [0.0, 0.0, w, h]
                }
            }
            "rightArrow" | "leftArrow" | "leftRightArrow" | "notchedRightArrow" => {
                let d = h * (1.0 - adj("adj1", 50_000.0).clamp(0.0, 1.0)) / 2.0;
                [0.0, d, w, h - d]
            }
            "upArrow" | "downArrow" => {
                let d = w * (1.0 - adj("adj1", 50_000.0).clamp(0.0, 1.0)) / 2.0;
                [d, 0.0, w - d, h]
            }
            "star5" | "star6" | "star8" | "star4" | "star7" | "star10" | "star12" | "sun" => {
                [w * 0.3, h * 0.35, w * 0.7, h * 0.75]
            }
            "donut" | "smileyFace" | "blockArc" => [w * 0.1464, h * 0.1464, w * 0.8536, h * 0.8536],
            "heart" => [w * 0.17, h * 0.23, w * 0.83, h * 0.66],
            "leftBrace" | "leftBracket" => [w * 0.5, 0.0, w, h],
            "rightBrace" | "rightBracket" => [0.0, 0.0, w * 0.5, h],
            "flowChartDocument" => [0.0, 0.0, w, h * 0.8],
            "parallelogram" | "trapezoid" | "flowChartInputOutput" => [w * 0.2, h * 0.1, w * 0.8, h * 0.9],
            "can" | "flowChartMagneticDisk" => [0.0, h * 0.25, w, h * 0.92],
            _ => [0.0, 0.0, w, h],
        }
    }
}
/// A colour of a style with the colour it leaves open filled in.
fn joined(open: &Tint, t: &Tint) -> Tint {
    if t.base != Base::Theme("phClr".into()) {
        return t.clone();
    }
    Tint {
        base: open.base.clone(),
        mods: open.mods.iter().chain(&t.mods).cloned().collect(),
    }
}
fn moved(p: &[Seg], m: Matrix) -> Vec<Seg> {
    p.iter()
        .map(|s| match *s {
            Seg::M(x, y) => {
                let p = m.apply(x, y);
                Seg::M(p.0, p.1)
            }
            Seg::L(x, y) => {
                let p = m.apply(x, y);
                Seg::L(p.0, p.1)
            }
            Seg::C(a, b, c, d, e, f) => {
                let (p, q, r) = (m.apply(a, b), m.apply(c, d), m.apply(e, f));
                Seg::C(p.0, p.1, q.0, q.1, r.0, r.1)
            }
            Seg::Z => Seg::Z,
        })
        .collect()
}
fn point(s: Seg) -> Option<(f64, f64)> {
    match s {
        Seg::M(x, y) | Seg::L(x, y) | Seg::C(_, _, _, _, x, y) => Some((x, y)),
        Seg::Z => None,
    }
}
/// The end of a line. The line is made shorter so that it does not show through the tip.
fn arrow(path: &mut [Seg], first: bool, kind: &str, s: &Stroke, wide: f64, long: f64) -> Option<Op> {
    let n = path.len();
    if n < 2 {
        return None;
    }
    let (tip, from) = if first {
        let to = match path[1] {
            Seg::C(a, b, ..) => (a, b),
            s => point(s)?,
        };
        (point(path[0])?, to)
    } else {
        let to = match path[n - 1] {
            Seg::C(_, _, c, d, ..) => (c, d),
            _ => point(path[n - 2])?,
        };
        (point(path[n - 1])?, to)
    };
    let (dx, dy) = (tip.0 - from.0, tip.1 - from.1);
    let l = (dx * dx + dy * dy).sqrt();
    if l < 1e-6 {
        return None;
    }
    let (ux, uy) = (dx / l, dy / l);
    let k = s.width.max(1.0);
    let (long, half) = (long * k, wide * k / 2.0);
    let at = |along: f64, side: f64| (tip.0 - ux * along - uy * side, tip.1 - uy * along + ux * side);
    let (a, b) = (at(long, half), at(long, -half));
    let fill = Some(Fill::Flat(s.colour, s.alpha));
    if kind == "arrow" {
        return Some(Op::Path {
            path: vec![Seg::M(a.0, a.1), Seg::L(tip.0, tip.1), Seg::L(b.0, b.1)],
            fill: None,
            stroke: Some(Stroke {
                dash: vec![],
                round: true,
                ..s.clone()
            }),
        });
    }
    if kind == "oval" {
        return Some(Op::Path {
            path: ellipse(tip.0 - half, tip.1 - half, half * 2.0, half * 2.0),
            fill,
            stroke: None,
        });
    }
    let back = at((long * 0.6).min(l * 0.9), 0.0);
    let end = if first { &mut path[0] } else { &mut path[n - 1] };
    match end {
        Seg::M(x, y) | Seg::L(x, y) | Seg::C(_, _, _, _, x, y) if kind != "diamond" => (*x, *y) = back,
        _ => {}
    }
    let mut p = vec![Seg::M(tip.0, tip.1), Seg::L(a.0, a.1)];
    match kind {
        "stealth" => {
            let m = at(long * 0.7, 0.0);
            p.push(Seg::L(m.0, m.1));
        }
        "diamond" => {
            let (c, d, e, f) = (at(0.0, half), at(half, 0.0), at(0.0, -half), at(-half, 0.0));
            p = vec![
                Seg::M(c.0, c.1),
                Seg::L(d.0, d.1),
                Seg::L(e.0, e.1),
                Seg::L(f.0, f.1),
                Seg::Z,
            ];
            return Some(Op::Path {
                path: p,
                fill,
                stroke: None,
            });
        }
        _ => {}
    }
    p.extend([Seg::L(b.0, b.1), Seg::Z]);
    Some(Op::Path {
        path: p,
        fill,
        stroke: None,
    })
}

/// Values of the guides in a list, by name.
fn guides(list: Option<El>, known: &HashMap<String, f64>) -> HashMap<String, f64> {
    let mut v = known.clone();
    for g in list.into_iter().flat_map(|l| l.kids("gd")).take(2000) {
        let (Some(n), Some(f)) = (g.at("name"), g.at("fmla")) else {
            continue;
        };
        let p: Vec<&str> = f.split_whitespace().collect();
        let a = |i: usize| p.get(i).map_or(0.0, |t| value(t, &v));
        let rad = |x: f64| (x / 60_000.0).to_radians();
        let deg = |x: f64| x.to_degrees() * 60_000.0;
        let r = match p.first().copied().unwrap_or("") {
            "val" => a(1),
            "*/" => a(1) * a(2) / a(3),
            "+-" => a(1) + a(2) - a(3),
            "+/" => (a(1) + a(2)) / a(3),
            "?:" => {
                if a(1) > 0.0 {
                    a(2)
                } else {
                    a(3)
                }
            }
            "abs" => a(1).abs(),
            "max" => a(1).max(a(2)),
            "min" => a(1).min(a(2)),
            "mod" => (a(1).powi(2) + a(2).powi(2) + a(3).powi(2)).sqrt(),
            "pin" => a(2).max(a(1)).min(a(3)),
            "sqrt" => a(1).max(0.0).sqrt(),
            "sin" => a(1) * rad(a(2)).sin(),
            "cos" => a(1) * rad(a(2)).cos(),
            "tan" => a(1) * rad(a(2)).tan(),
            "at2" => deg(a(2).atan2(a(1))),
            "cat2" => a(1) * a(3).atan2(a(2)).cos(),
            "sat2" => a(1) * a(3).atan2(a(2)).sin(),
            _ => 0.0,
        };
        v.insert(n.to_owned(), if r.is_finite() { r } else { 0.0 });
    }
    v
}
fn value(t: &str, v: &HashMap<String, f64>) -> f64 {
    let n = t.parse::<f64>().ok().filter(|n| n.is_finite());
    n.or_else(|| v.get(t).copied()).unwrap_or(0.0)
}
fn custom(g: El) -> Vec<Outline> {
    let mut out = vec![];
    for p in g.kid("pathLst").into_iter().flat_map(|l| l.kids("path")).take(500) {
        let (w, h) = (p.number("w").unwrap_or(0.0), p.number("h").unwrap_or(0.0));
        let mut v = HashMap::new();
        let (gw, gh) = (if w > 0.0 { w } else { 1.0 }, if h > 0.0 { h } else { 1.0 });
        let short = gw.min(gh);
        for (k, n) in [
            ("w", gw),
            ("h", gh),
            ("l", 0.0),
            ("t", 0.0),
            ("r", gw),
            ("b", gh),
            ("hc", gw / 2.0),
            ("vc", gh / 2.0),
            ("wd2", gw / 2.0),
            ("hd2", gh / 2.0),
            ("wd4", gw / 4.0),
            ("hd4", gh / 4.0),
            ("ss", short),
            ("ssd2", short / 2.0),
            ("cd4", 5_400_000.0),
            ("cd2", 10_800_000.0),
            ("3cd4", 16_200_000.0),
        ] {
            v.insert(k.to_owned(), n);
        }
        let v = guides(g.kid("gdLst"), &guides(g.kid("avLst"), &v));
        let pt = |e: El| {
            (
                e.at("x").map_or(0.0, |t| value(t, &v)),
                e.at("y").map_or(0.0, |t| value(t, &v)),
            )
        };
        let mut path: Vec<Seg> = vec![];
        let mut now = (0.0, 0.0);
        for c in p.children().filter(|c| c.is_element()).take(100_000) {
            let q: Vec<(f64, f64)> = c.kids("pt").map(pt).collect();
            match (c.tag_name().name(), &q[..]) {
                ("moveTo", [a, ..]) => path.push(Seg::M(a.0, a.1)),
                ("lnTo", [a, ..]) => path.push(Seg::L(a.0, a.1)),
                ("cubicBezTo", [a, b, c, ..]) => path.push(Seg::C(a.0, a.1, b.0, b.1, c.0, c.1)),
                ("quadBezTo", [a, b, ..]) => {
                    let k = |p: f64, q: f64| p + (q - p) * 2.0 / 3.0;
                    path.push(Seg::C(k(now.0, a.0), k(now.1, a.1), k(b.0, a.0), k(b.1, a.1), b.0, b.1));
                }
                ("arcTo", _) => {
                    let a = |k: &str| c.at(k).map_or(0.0, |t| value(t, &v));
                    let (rx, ry) = (a("wR"), a("hR"));
                    let (from, sweep) = (a("stAng") / 60_000.0, a("swAng") / 60_000.0);
                    let (s, c) = from.to_radians().sin_cos();
                    let mid = (now.0 - rx * c, now.1 - ry * s);
                    path.extend(arc(mid.0, mid.1, rx, ry, from, sweep));
                }
                ("close", _) => path.push(Seg::Z),
                _ => {}
            }
            if let Some(p) = path.last().and_then(|s| point(*s)) {
                now = p;
            }
        }
        if !matches!(path.first(), Some(Seg::M(..))) {
            continue;
        }
        out.push(Outline {
            path,
            size: (w > 0.0 && h > 0.0).then_some((w, h)),
            fill: p.at("fill") != Some("none"),
            stroke: p.at("stroke").is_none_or(super::pack::on),
        });
    }
    out
}

/// Part of an ellipse from an angle, clockwise as seen, without its starting point.
fn arc(cx: f64, cy: f64, rx: f64, ry: f64, from: f64, sweep: f64) -> Vec<Seg> {
    let n = ((sweep.abs() / 90.0).ceil() as usize).clamp(1, 16);
    let step = (sweep / n as f64).to_radians();
    let k = 4.0 / 3.0 * (step / 4.0).tan();
    (0..n)
        .map(|i| {
            let a = from.to_radians() + step * i as f64;
            let b = a + step;
            Seg::C(
                cx + rx * (a.cos() - k * a.sin()),
                cy + ry * (a.sin() + k * a.cos()),
                cx + rx * (b.cos() + k * b.sin()),
                cy + ry * (b.sin() - k * b.cos()),
                cx + rx * b.cos(),
                cy + ry * b.sin(),
            )
        })
        .collect()
}
pub fn ellipse(x: f64, y: f64, w: f64, h: f64) -> Vec<Seg> {
    let (rx, ry) = (w / 2.0, h / 2.0);
    let mut v = vec![Seg::M(x + w, y + ry)];
    v.extend(arc(x + rx, y + ry, rx, ry, 0.0, 360.0));
    v.push(Seg::Z);
    v
}
/// A box whose corners, from the top left clockwise, are round or cut off.
fn corners(w: f64, h: f64, r: [f64; 4], cut: bool) -> Vec<Seg> {
    let mut v = vec![Seg::M(r[0], 0.0), Seg::L(w - r[1], 0.0)];
    let mut turn = |cx: f64, cy: f64, r: f64, from: f64, to: (f64, f64)| {
        if r > 0.0 {
            if cut {
                v.push(Seg::L(to.0, to.1));
            } else {
                v.extend(arc(cx, cy, r, r, from, 90.0));
            }
        }
    };
    turn(w - r[1], r[1], r[1], 270.0, (w, r[1]));
    v.push(Seg::L(w, h - r[2]));
    let mut turn = |cx: f64, cy: f64, r: f64, from: f64, to: (f64, f64)| {
        if r > 0.0 {
            if cut {
                v.push(Seg::L(to.0, to.1));
            } else {
                v.extend(arc(cx, cy, r, r, from, 90.0));
            }
        }
    };
    turn(w - r[2], h - r[2], r[2], 0.0, (w - r[2], h));
    v.push(Seg::L(r[3], h));
    if r[3] > 0.0 {
        if cut {
            v.push(Seg::L(0.0, h - r[3]));
        } else {
            v.extend(arc(r[3], h - r[3], r[3], r[3], 90.0, 90.0));
        }
    }
    v.push(Seg::L(0.0, r[0]));
    if r[0] > 0.0 {
        if cut {
            v.push(Seg::L(r[0], 0.0));
        } else {
            v.extend(arc(r[0], r[0], r[0], r[0], 180.0, 90.0));
        }
    }
    v.push(Seg::Z);
    v
}
impl Outline {
    fn whole(path: Vec<Seg>) -> Self {
        Self {
            path,
            size: None,
            fill: true,
            stroke: true,
        }
    }
    fn line(path: Vec<Seg>) -> Self {
        Self {
            fill: false,
            ..Self::whole(path)
        }
    }
}
/// The outline of a ready-made shape, or nothing for one that isn't known.
fn outline(name: &str, w: f64, h: f64, adjust: &HashMap<String, f64>) -> Option<Vec<Outline>> {
    let s = w.min(h);
    let adj = |n: &str, d: f64| adjust.get(n).copied().unwrap_or(d) / 100_000.0;
    let one = |n: &str, d: f64| adj(n, d).clamp(0.0, 0.5);
    let poly = |p: &[(f64, f64)]| {
        let mut v: Vec<Seg> = p
            .iter()
            .enumerate()
            .map(|(i, p)| if i == 0 { Seg::M(p.0, p.1) } else { Seg::L(p.0, p.1) })
            .collect();
        v.push(Seg::Z);
        v
    };
    let share = |p: &[(f64, f64)]| poly(&p.iter().map(|p| (p.0 * w, p.1 * h)).collect::<Vec<_>>());
    let star = |n: usize, k: f64| {
        let p: Vec<(f64, f64)> = (0..n * 2)
            .map(|i| {
                let a = std::f64::consts::PI * i as f64 / n as f64 - std::f64::consts::FRAC_PI_2;
                let r = if i % 2 == 0 { 0.5 } else { 0.5 * k };
                (0.5 + a.cos() * r, 0.5 + a.sin() * r)
            })
            .collect();
        share(&p)
    };
    let regular = |n: usize, from: f64| {
        let p: Vec<(f64, f64)> = (0..n)
            .map(|i| {
                let a = std::f64::consts::TAU * i as f64 / n as f64 + from.to_radians();
                (0.5 + a.cos() / 2.0, 0.5 + a.sin() / 2.0)
            })
            .collect();
        share(&p)
    };
    let whole = |v| Some(vec![Outline::whole(v)]);
    let line = |v| Some(vec![Outline::line(v)]);
    match name {
        "rect" | "flowChartProcess" | "actionButtonBlank" => whole(super::ink::oblong(0.0, 0.0, w, h)),
        "roundRect" => whole(corners(w, h, [s * one("adj", 16_667.0); 4], false)),
        "flowChartAlternateProcess" => whole(corners(w, h, [s / 6.0; 4], false)),
        "flowChartTerminator" => whole(corners(w, h, [s / 2.0; 4], false)),
        "round1Rect" => whole(corners(w, h, [0.0, s * one("adj", 16_667.0), 0.0, 0.0], false)),
        "round2SameRect" => {
            let (a, b) = (s * one("adj1", 16_667.0), s * one("adj2", 0.0));
            whole(corners(w, h, [a, a, b, b], false))
        }
        "round2DiagRect" => {
            let (a, b) = (s * one("adj1", 16_667.0), s * one("adj2", 0.0));
            whole(corners(w, h, [a, b, a, b], false))
        }
        "snip1Rect" => whole(corners(w, h, [0.0, s * one("adj", 16_667.0), 0.0, 0.0], true)),
        "snip2SameRect" => {
            let (a, b) = (s * one("adj1", 16_667.0), s * one("adj2", 0.0));
            whole(corners(w, h, [a, a, b, b], true))
        }
        "snip2DiagRect" => {
            let (a, b) = (s * one("adj1", 0.0), s * one("adj2", 16_667.0));
            whole(corners(w, h, [a, b, a, b], true))
        }
        "plaque" => whole(corners(w, h, [s * one("adj", 16_667.0); 4], true)),
        "ellipse" | "flowChartConnector" => whole(ellipse(0.0, 0.0, w, h)),
        "triangle" | "flowChartExtract" => whole(share(&[
            (adj("adj", 50_000.0).clamp(0.0, 1.0), 0.0),
            (1.0, 1.0),
            (0.0, 1.0),
        ])),
        "flowChartMerge" => whole(share(&[(0.0, 0.0), (1.0, 0.0), (0.5, 1.0)])),
        "rtTriangle" => whole(share(&[(0.0, 0.0), (1.0, 1.0), (0.0, 1.0)])),
        "diamond" | "flowChartDecision" => whole(share(&[(0.5, 0.0), (1.0, 0.5), (0.5, 1.0), (0.0, 0.5)])),
        "parallelogram" | "flowChartInputOutput" => {
            let d = if name == "parallelogram" {
                s * adj("adj", 25_000.0)
            } else {
                w / 5.0
            }
            .clamp(0.0, w);
            whole(poly(&[(d, 0.0), (w, 0.0), (w - d, h), (0.0, h)]))
        }
        "trapezoid" => {
            let d = (s * adj("adj", 25_000.0)).clamp(0.0, w / 2.0);
            whole(poly(&[(d, 0.0), (w - d, 0.0), (w, h), (0.0, h)]))
        }
        "flowChartManualOperation" => whole(share(&[(0.0, 0.0), (1.0, 0.0), (0.8, 1.0), (0.2, 1.0)])),
        "flowChartManualInput" => whole(share(&[(0.0, 0.2), (1.0, 0.0), (1.0, 1.0), (0.0, 1.0)])),
        "flowChartPreparation" => whole(share(&[
            (0.2, 0.0),
            (0.8, 0.0),
            (1.0, 0.5),
            (0.8, 1.0),
            (0.2, 1.0),
            (0.0, 0.5),
        ])),
        "flowChartPredefinedProcess" => Some(vec![
            Outline::whole(super::ink::oblong(0.0, 0.0, w, h)),
            Outline::line(vec![
                Seg::M(w / 8.0, 0.0),
                Seg::L(w / 8.0, h),
                Seg::M(w * 0.875, 0.0),
                Seg::L(w * 0.875, h),
            ]),
        ]),
        "flowChartDocument" => whole(vec![
            Seg::M(0.0, 0.0),
            Seg::L(w, 0.0),
            Seg::L(w, h * 0.8),
            Seg::C(w * 0.5, h * 0.8, w * 0.5, h * 1.08, 0.0, h * 0.93),
            Seg::Z,
        ]),
        "flowChartDelay" => {
            let mut v = vec![Seg::M(0.0, 0.0), Seg::L(w / 2.0, 0.0)];
            v.extend(arc(w / 2.0, h / 2.0, w / 2.0, h / 2.0, 270.0, 180.0));
            v.extend([Seg::L(0.0, h), Seg::Z]);
            whole(v)
        }
        "pentagon" => whole(regular(5, -90.0)),
        "heptagon" => whole(regular(7, -90.0)),
        "decagon" => whole(regular(10, 0.0)),
        "dodecagon" => whole(regular(12, 15.0)),
        "hexagon" => {
            let d = (s * adj("adj", 25_000.0)).clamp(0.0, w / 2.0);
            whole(poly(&[
                (d, 0.0),
                (w - d, 0.0),
                (w, h / 2.0),
                (w - d, h),
                (d, h),
                (0.0, h / 2.0),
            ]))
        }
        "octagon" => whole(corners(w, h, [s * one("adj", 29_289.0); 4], true)),
        "plus" | "mathPlus" => {
            let d = s * one("adj", 25_000.0);
            let (d, e) = if name == "plus" { (d, d) } else { (w * 0.38, h * 0.38) };
            whole(poly(&[
                (d, 0.0),
                (w - d, 0.0),
                (w - d, e),
                (w, e),
                (w, h - e),
                (w - d, h - e),
                (w - d, h),
                (d, h),
                (d, h - e),
                (0.0, h - e),
                (0.0, e),
                (d, e),
            ]))
        }
        "mathMinus" => whole(super::ink::oblong(w * 0.13, h * 0.38, w * 0.74, h * 0.24)),
        "homePlate" => {
            let d = (s * adj("adj", 50_000.0)).clamp(0.0, w);
            whole(poly(&[(0.0, 0.0), (w - d, 0.0), (w, h / 2.0), (w - d, h), (0.0, h)]))
        }
        "chevron" => {
            let d = (s * adj("adj", 50_000.0)).clamp(0.0, w);
            whole(poly(&[
                (0.0, 0.0),
                (w - d, 0.0),
                (w, h / 2.0),
                (w - d, h),
                (0.0, h),
                (d, h / 2.0),
            ]))
        }
        "rightArrow" | "leftArrow" | "upArrow" | "downArrow" | "notchedRightArrow" => {
            let up = matches!(name, "upArrow" | "downArrow");
            let (l, t) = if up { (h, w) } else { (w, h) };
            let shaft = t * (1.0 - adj("adj1", 50_000.0).clamp(0.0, 1.0)) / 2.0;
            let head = (s * adj("adj2", 50_000.0)).clamp(0.0, l);
            let mut p = vec![
                (0.0, shaft),
                (l - head, shaft),
                (l - head, 0.0),
                (l, t / 2.0),
                (l - head, t),
                (l - head, t - shaft),
                (0.0, t - shaft),
            ];
            if name == "notchedRightArrow" {
                p.push((head / 2.0, t / 2.0));
            }
            let p: Vec<_> = p
                .into_iter()
                .map(|(a, b)| match name {
                    "leftArrow" => (l - a, b),
                    "downArrow" => (b, a),
                    "upArrow" => (b, l - a),
                    _ => (a, b),
                })
                .collect();
            whole(poly(&p))
        }
        "leftRightArrow" | "upDownArrow" => {
            let up = name == "upDownArrow";
            let (l, t) = if up { (h, w) } else { (w, h) };
            let shaft = t * (1.0 - adj("adj1", 50_000.0).clamp(0.0, 1.0)) / 2.0;
            let head = (s * adj("adj2", 50_000.0)).clamp(0.0, l / 2.0);
            let p = [
                (0.0, t / 2.0),
                (head, 0.0),
                (head, shaft),
                (l - head, shaft),
                (l - head, 0.0),
                (l, t / 2.0),
                (l - head, t),
                (l - head, t - shaft),
                (head, t - shaft),
                (head, t),
            ];
            whole(poly(&p.map(|(a, b)| if up { (b, a) } else { (a, b) })))
        }
        "star4" => whole(star(4, adj("adj", 12_500.0) * 2.0)),
        "star5" => whole(star(5, adj("adj", 19_098.0) * 2.0)),
        "star6" => whole(star(6, adj("adj", 28_868.0) * 2.0)),
        "star8" => whole(star(8, adj("adj", 37_500.0) * 2.0)),
        "star10" => whole(star(10, 0.85)),
        "star12" => whole(star(12, adj("adj", 37_500.0) * 2.0)),
        "star16" => whole(star(16, adj("adj", 37_500.0) * 2.0)),
        "star24" => whole(star(24, adj("adj", 37_500.0) * 2.0)),
        "star32" => whole(star(32, adj("adj", 37_500.0) * 2.0)),
        "smileyFace" => {
            let mut mouth = vec![Seg::M(w * 0.22, h * 0.72)];
            mouth.push(Seg::C(w * 0.38, h * 0.88, w * 0.62, h * 0.88, w * 0.78, h * 0.72));
            let line = Outline {
                fill: false,
                ..Outline::whole(mouth)
            };
            let eye = |x: f64| Outline::whole(ellipse(w * x, h * 0.31, w * 0.09, h * 0.09));
            Some(vec![Outline::whole(ellipse(0.0, 0.0, w, h)), eye(0.31), eye(0.6), line])
        }
        "donut" => {
            let d = s * one("adj", 25_000.0);
            let mut v = ellipse(0.0, 0.0, w, h);
            // The hole runs the other way round.
            v.push(Seg::M(w - d, h / 2.0));
            v.extend(arc(w / 2.0, h / 2.0, w / 2.0 - d, h / 2.0 - d, 0.0, -360.0));
            v.push(Seg::Z);
            whole(v)
        }
        "frame" => {
            let d = s * one("adj1", 12_500.0);
            let mut v = super::ink::oblong(0.0, 0.0, w, h);
            v.extend(poly(&[(d, d), (d, h - d), (w - d, h - d), (w - d, d)]));
            whole(v)
        }
        "pie" | "arc" | "chord" => {
            let a = |n: &str, d: f64| adjust.get(n).copied().unwrap_or(d) / 60_000.0;
            let (from, to) = match name {
                "pie" => (a("adj1", 0.0), a("adj2", 16_200_000.0)),
                "arc" => (a("adj1", 16_200_000.0), a("adj2", 0.0)),
                _ => (a("adj1", 2_700_000.0), a("adj2", 16_200_000.0)),
            };
            let sweep = (to - from).rem_euclid(360.0);
            let (sin, cos) = from.to_radians().sin_cos();
            let mut v = vec![Seg::M(w / 2.0 * (1.0 + cos), h / 2.0 * (1.0 + sin))];
            v.extend(arc(w / 2.0, h / 2.0, w / 2.0, h / 2.0, from, sweep));
            if name == "arc" {
                return line(v);
            }
            if name == "pie" {
                v.push(Seg::L(w / 2.0, h / 2.0));
            }
            v.push(Seg::Z);
            whole(v)
        }
        "blockArc" => {
            let a = |n: &str, d: f64| adjust.get(n).copied().unwrap_or(d) / 60_000.0;
            let (from, to) = (a("adj1", 10_800_000.0), a("adj2", 0.0));
            let sweep = (to - from).rem_euclid(360.0);
            let d = s * one("adj3", 25_000.0);
            let (rx, ry) = (w / 2.0, h / 2.0);
            let at = |ang: f64, d: f64| {
                let (s, c) = ang.to_radians().sin_cos();
                (rx + (rx - d) * c, ry + (ry - d) * s)
            };
            let (p, q) = (at(from, 0.0), at(from + sweep, d));
            let mut v = vec![Seg::M(p.0, p.1)];
            v.extend(arc(rx, ry, rx, ry, from, sweep));
            v.push(Seg::L(q.0, q.1));
            v.extend(arc(rx, ry, rx - d, ry - d, from + sweep, -sweep));
            v.push(Seg::Z);
            whole(v)
        }
        "can" | "flowChartMagneticDisk" => {
            let r = if name == "can" {
                s * one("adj", 25_000.0) / 2.0
            } else {
                h / 6.0
            };
            let mut v = vec![Seg::M(0.0, r)];
            v.extend(arc(w / 2.0, r, w / 2.0, r, 180.0, 180.0));
            v.push(Seg::L(w, h - r));
            v.extend(arc(w / 2.0, h - r, w / 2.0, r, 0.0, 180.0));
            v.push(Seg::Z);
            let mut lid = vec![Seg::M(w, r)];
            lid.extend(arc(w / 2.0, r, w / 2.0, r, 0.0, 180.0));
            Some(vec![Outline::whole(v), Outline::line(lid)])
        }
        "cube" => {
            let d = s * adj("adj", 25_000.0).clamp(0.0, 1.0);
            Some(vec![
                Outline::whole(poly(&[(0.0, d), (d, 0.0), (w, 0.0), (w, h - d), (w - d, h), (0.0, h)])),
                Outline::line(vec![
                    Seg::M(0.0, d),
                    Seg::L(w - d, d),
                    Seg::L(w, 0.0),
                    Seg::M(w - d, d),
                    Seg::L(w - d, h),
                ]),
            ])
        }
        "foldedCorner" => {
            let d = s * one("adj", 16_667.0);
            Some(vec![
                Outline::whole(poly(&[(0.0, 0.0), (w, 0.0), (w, h - d), (w - d, h), (0.0, h)])),
                Outline::line(vec![
                    Seg::M(w - d, h),
                    Seg::L(w - d * 0.8, h - d * 0.8),
                    Seg::L(w, h - d),
                ]),
            ])
        }
        "heart" => whole(vec![
            Seg::M(w * 0.5, h * 0.25),
            Seg::C(w * 0.7, -h * 0.22, w * 1.49, h * 0.25, w * 0.5, h),
            Seg::C(-w * 0.49, h * 0.25, w * 0.3, -h * 0.22, w * 0.5, h * 0.25),
            Seg::Z,
        ]),
        "teardrop" => {
            let mut v = vec![Seg::M(0.0, h / 2.0)];
            v.extend(arc(w / 2.0, h / 2.0, w / 2.0, h / 2.0, 180.0, 90.0));
            v.push(Seg::L(w, 0.0));
            v.push(Seg::L(w, h / 2.0));
            v.extend(arc(w / 2.0, h / 2.0, w / 2.0, h / 2.0, 0.0, 180.0));
            v.push(Seg::Z);
            whole(v)
        }
        "cloud" | "cloudCallout" => {
            // Eight bumps around an ellipse.
            let at = |i: usize| {
                let a = std::f64::consts::TAU * i as f64 / 9.0;
                (0.5 + 0.38 * a.cos(), 0.5 + 0.36 * a.sin(), a)
            };
            let first = at(0);
            let mut v = vec![Seg::M(first.0 * w, first.1 * h)];
            for i in 0..9 {
                let (p, q) = (at(i), at(i + 1));
                let out = |p: (f64, f64, f64)| ((p.0 + 0.17 * p.2.cos()) * w, (p.1 + 0.2 * p.2.sin()) * h);
                let (a, b) = (out(p), out(q));
                v.push(Seg::C(a.0, a.1, b.0, b.1, q.0 * w, q.1 * h));
            }
            v.push(Seg::Z);
            whole(v)
        }
        "wedgeRectCallout" | "wedgeRoundRectCallout" | "wedgeEllipseCallout" => {
            let (dx, dy) = (adj("adj1", -20_833.0) * w, adj("adj2", 62_500.0) * h);
            let tip = (w / 2.0 + dx, h / 2.0 + dy);
            let body = match name {
                "wedgeRectCallout" => super::ink::oblong(0.0, 0.0, w, h),
                "wedgeRoundRectCallout" => corners(w, h, [s * one("adj3", 16_667.0); 4], false),
                _ => ellipse(0.0, 0.0, w, h),
            };
            // The pointer starts from the side it leaves through.
            let inset = if name == "wedgeEllipseCallout" { 0.1 } else { 0.0 };
            let up = (dx / w.max(0.1)).abs() < (dy / h.max(0.1)).abs();
            let wedge = if up {
                let y = if dy > 0.0 { h * (1.0 - inset) } else { h * inset };
                let c = if dx < 0.0 { 0.29 } else { 0.71 };
                [(w * (c - 0.125), y), tip, (w * (c + 0.125), y)]
            } else {
                let x = if dx > 0.0 { w * (1.0 - inset) } else { w * inset };
                let c = if dy < 0.0 { 0.29 } else { 0.71 };
                [(x, h * (c - 0.125)), tip, (x, h * (c + 0.125))]
            };
            let p = wedge;
            Some(vec![
                Outline::whole(body),
                Outline {
                    stroke: false,
                    ..Outline::whole(poly(&p))
                },
                Outline::line(vec![
                    Seg::M(p[0].0, p[0].1),
                    Seg::L(p[1].0, p[1].1),
                    Seg::L(p[2].0, p[2].1),
                ]),
            ])
        }
        "leftBracket" | "rightBracket" | "bracketPair" => {
            let r = (s * one("adj", if name == "bracketPair" { 16_667.0 } else { 8_333.0 })).min(w);
            let left = |x: f64, r: f64| {
                let mut v = vec![Seg::M(x + r, 0.0)];
                v.extend(arc(x + r, r, r, r, 270.0, -90.0));
                v.push(Seg::L(x, h - r));
                v.extend(arc(x + r, h - r, r, r, 180.0, -90.0));
                v
            };
            let right = |x: f64, r: f64| {
                let mut v = vec![Seg::M(x - r, 0.0)];
                v.extend(arc(x - r, r, r, r, 270.0, 90.0));
                v.push(Seg::L(x, h - r));
                v.extend(arc(x - r, h - r, r, r, 0.0, 90.0));
                v
            };
            match name {
                "leftBracket" => line(left(0.0, r)),
                "rightBracket" => line(right(w, r)),
                _ => Some(vec![Outline::line(left(0.0, r)), Outline::line(right(w, r))]),
            }
        }
        "leftBrace" | "rightBrace" => {
            let r = (s * one("adj1", 8_333.0)).min(h / 4.0);
            let mid = h * adj("adj2", 50_000.0).clamp(0.1, 0.9);
            let m = w / 2.0;
            let mut v = vec![Seg::M(w, 0.0)];
            v.extend([
                Seg::C(w * 0.72, 0.0, m, r * 0.45, m, r),
                Seg::L(m, mid - r),
                Seg::C(m, mid - r * 0.45, w * 0.28, mid, 0.0, mid),
                Seg::C(w * 0.28, mid, m, mid + r * 0.45, m, mid + r),
                Seg::L(m, h - r),
                Seg::C(m, h - r * 0.45, w * 0.72, h, w, h),
            ]);
            if name == "rightBrace" {
                v = moved(&v, Matrix([-1.0, 0.0, 0.0, 1.0, w, 0.0]));
            }
            line(v)
        }
        "line" | "straightConnector1" => line(vec![Seg::M(0.0, 0.0), Seg::L(w, h)]),
        "bentConnector2" => line(vec![Seg::M(0.0, 0.0), Seg::L(w, 0.0), Seg::L(w, h)]),
        "bentConnector3" | "bentConnector4" | "bentConnector5" => {
            let x = w * adj("adj1", 50_000.0);
            line(vec![Seg::M(0.0, 0.0), Seg::L(x, 0.0), Seg::L(x, h), Seg::L(w, h)])
        }
        "curvedConnector2" => line(vec![Seg::M(0.0, 0.0), Seg::C(w / 2.0, 0.0, w, h / 2.0, w, h)]),
        "curvedConnector3" | "curvedConnector4" | "curvedConnector5" => {
            let x = w * adj("adj1", 50_000.0);
            line(vec![
                Seg::M(0.0, 0.0),
                Seg::C(x / 2.0, 0.0, x, h / 4.0, x, h / 2.0),
                Seg::C(x, h * 0.75, (x + w) / 2.0, h, w, h),
            ])
        }
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::builtin::pack::tree;
    #[test]
    fn theme_colours_follow_their_changes() {
        let x = "<a><solidFill><schemeClr val=\"accent1\"><lumMod val=\"50000\"/><alpha val=\"40000\"/></schemeClr></solidFill></a>";
        let d = tree(x).unwrap();
        let mut t = Theme::default();
        t.colours.insert("accent1".into(), [200, 100, 100]);
        let p = Palette {
            theme: t.into(),
            ..Default::default()
        };
        let Some(Paint::Flat(c)) = Paint::read(d.root_element()) else {
            panic!()
        };
        let (c, a) = p.colour(&c);
        assert!(c[0] < 130 && c[0] > c[1] && a == 0.4, "{c:?} {a}");
        assert_eq!(lighter([0, 0, 0], 0.5), [128, 128, 128]);
    }
    #[test]
    fn every_ready_made_shape_stays_near_its_box() {
        for n in [
            "roundRect",
            "star5",
            "rightArrow",
            "can",
            "heart",
            "blockArc",
            "leftBrace",
            "cloud",
            "donut",
        ] {
            for o in outline(n, 100.0, 50.0, &HashMap::new()).unwrap() {
                for p in o.path.iter().filter_map(|s| point(*s)) {
                    assert!(
                        (-1.0..=101.0).contains(&p.0) && (-1.0..=51.0).contains(&p.1),
                        "{n} {p:?}"
                    );
                }
            }
        }
    }
    #[test]
    fn formulas_that_divide_by_nothing_do_no_harm() {
        let x = "<g><gdLst><gd name=\"a\" fmla=\"*/ 1 1 0\"/><gd name=\"b\" fmla=\"nonsense\"/></gdLst></g>";
        let d = tree(x).unwrap();
        let v = guides(d.root_element().kid("gdLst"), &HashMap::new());
        assert_eq!((v["a"], v["b"]), (0.0, 0.0));
    }
}
