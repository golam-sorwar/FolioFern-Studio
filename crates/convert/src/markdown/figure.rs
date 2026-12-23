//! One drawing alone: for the preview, and as a file in SVG, PNG or PDF.
//!
//! An export always draws the source it is given. A drawing that is kept from before is only ever shown,
//! together with a mark that it is out of date.
use super::registry::{Drawing, Fence, Registry, Surface, Trouble};
use crate::{
    builtin::ink::{Fill, Ink, Op, Page, Rgb, Seg},
    text::esc,
};
use ff_core::{FfError, MdDrawing, MdDrawingNote, MdDrawingSpot, MdFamily, Result};
use ff_pdf::{geom::Matrix, Pdfium};
use serde_json::Value;
use std::{
    collections::{hash_map::DefaultHasher, HashMap},
    fmt::Write,
    hash::{Hash, Hasher},
    sync::Arc,
};

/// The largest picture, in pixels, and its longest side.
const MOST_PIXELS: f64 = 60e6;
const LONGEST_SIDE: f64 = 20_000.0;
/// No drawing uses more files than this.
const MOST_FILES: usize = 50;

/// A fence and the room it is drawn for.
#[derive(Debug, Clone, Copy)]
pub struct Ask<'a> {
    pub language: &'a str,
    pub info: &'a str,
    pub source: &'a str,
    /// Room on the page, in points.
    pub width: f64,
    pub height: f64,
    /// Size of ordinary text, in points.
    pub size: f64,
    pub files: &'a [(String, Vec<u8>)],
}
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Kind {
    Svg,
    /// Dots for each inch.
    Png(f64),
    Pdf,
}
/// What the page shows of a drawing.
#[derive(Debug, Clone, PartialEq)]
pub struct Shown {
    pub svg: String,
    /// In points.
    pub w: f64,
    pub h: f64,
    pub alt: String,
    pub notes: Vec<Trouble>,
    pub table: Vec<Vec<String>>,
    /// Places from the top left corner, and the words they show when somebody points at them.
    pub spots: Vec<([f64; 4], String)>,
}

/// Whether this version draws the language.
pub fn known(language: &str) -> bool {
    super::registry::family(language).is_some_and(|f| Registry::standard().find(f, language).is_some())
}
/// Names of the files a chart or map wants, as its source writes them.
pub fn files(language: &str, source: &str) -> Vec<String> {
    fn walk(v: &Value, map: bool, out: &mut Vec<String>) {
        match v {
            Value::Array(a) => a.iter().for_each(|v| walk(v, map, out)),
            Value::Object(o) => {
                for (k, v) in o {
                    match v {
                        Value::String(s) if k == "url" || map && matches!(k.as_str(), "data" | "base") => {
                            if out.len() < MOST_FILES && !out.contains(s) {
                                out.push(s.clone());
                            }
                        }
                        v => walk(v, map, out),
                    }
                }
            }
            _ => {}
        }
    }
    let mut out = vec![];
    if let Some(f @ (MdFamily::Chart | MdFamily::Map)) = super::registry::family(language) {
        if let Ok(v) = serde_json::from_str(source) {
            walk(&v, f == MdFamily::Map, &mut out);
        }
    }
    out
}

/// Draws a fence. Mistakes carry their line and column inside the source, counted from 0.
fn draw(ask: &Ask, ink: &mut Ink) -> std::result::Result<Drawing, Trouble> {
    let none = || Trouble {
        line: 0,
        column: 0,
        message: format!("“{}” is not drawn by this version", ask.language),
    };
    let family = super::registry::family(ask.language).ok_or_else(none)?;
    let registry = Registry::standard();
    let r = registry.find(family, ask.language).ok_or_else(none)?;
    let fence = Fence {
        family,
        language: ask.language,
        info: ask.info,
        source: ask.source,
    };
    let mut d = r.draw(
        &fence,
        &mut Surface {
            ink: &mut *ink,
            width: ask.width.clamp(72.0, 14_400.0),
            height: ask.height.clamp(72.0, 14_400.0),
            size: ask.size.clamp(4.0, 72.0),
            files: ask.files,
        },
    )?;
    if !ink.absent().is_empty() {
        let s: String = ink.absent().iter().take(40).collect();
        d.notes.push(Trouble {
            line: 0,
            column: 0,
            message: format!("no font on this computer has these characters: {s}"),
        });
    }
    Ok(d)
}
fn failed(e: FfError) -> Trouble {
    Trouble {
        line: 0,
        column: 0,
        message: e.to_string(),
    }
}
/// Draws the present source and gives a file. Fails, and gives nothing, when the source has a mistake.
pub fn export(ask: &Ask, kind: Kind) -> std::result::Result<Vec<u8>, Trouble> {
    let mut ink = Ink::new();
    let d = draw(ask, &mut ink)?;
    match kind {
        Kind::Svg => svg(&d, &ink).map(String::into_bytes),
        Kind::Pdf => pdf(d, ink),
        Kind::Png(dpi) => png(d, ink, dpi),
    }
    .map_err(failed)
}
fn pdf(d: Drawing, ink: Ink) -> Result<Vec<u8>> {
    // Readers refuse pages of more than 200 inches.
    let k = (14_000.0 / d.w.max(d.h)).min(1.0);
    let page = Page {
        w: d.w * k,
        h: d.h * k,
        ops: vec![Op::Group {
            m: Matrix::scale(k, k),
            clip: None,
            ops: d.ops,
        }],
    };
    ink.finish(vec![page])?.0.save()
}
fn png(d: Drawing, ink: Ink, dpi: f64) -> Result<Vec<u8>> {
    let dpi = if dpi.is_finite() {
        dpi.clamp(36.0, 1200.0)
    } else {
        144.0
    };
    let (w, h) = (d.w / 72.0, d.h / 72.0);
    let dpi = dpi.min((MOST_PIXELS / (w * h)).sqrt()).min(LONGEST_SIDE / w.max(h));
    let shrunk = (14_000.0 / d.w.max(d.h)).min(1.0);
    let b = pdf(d, ink)?;
    let i = Pdfium::get()?.open(b, None)?.render(0, (dpi / shrunk) as f32)?;
    let mut out = std::io::Cursor::new(vec![]);
    image::DynamicImage::ImageRgba8(i)
        .into_rgb8()
        .write_to(&mut out, image::ImageFormat::Png)
        .map_err(|e| FfError::invalid(e.to_string()))?;
    Ok(out.into_inner())
}

/// Shortest way to write a place.
fn n(v: f64) -> String {
    let s = format!("{v:.2}");
    let s = s.trim_end_matches('0').trim_end_matches('.');
    if s == "-0" || s.is_empty() { "0" } else { s }.to_owned()
}
fn hex(c: Rgb) -> String {
    format!("#{:02x}{:02x}{:02x}", c[0], c[1], c[2])
}
struct Svg<'a> {
    ink: &'a Ink,
    out: String,
    letters: HashMap<(usize, u16), usize>,
    shapes: String,
    clips: usize,
    mark: String,
}
impl Svg<'_> {
    fn path(path: &[Seg]) -> String {
        let mut d = String::new();
        for s in path {
            let _ = match *s {
                Seg::M(x, y) => write!(d, "M{} {}", n(x), n(y)),
                Seg::L(x, y) => write!(d, "L{} {}", n(x), n(y)),
                Seg::C(a, b, c, e, x, y) => {
                    write!(d, "C{} {} {} {} {} {}", n(a), n(b), n(c), n(e), n(x), n(y))
                }
                Seg::Z => write!(d, "Z"),
            };
        }
        d
    }
    fn letter(&mut self, face: usize, cid: u16) -> Option<usize> {
        if let Some(i) = self.letters.get(&(face, cid)) {
            return Some(*i);
        }
        let o = self.ink.outline(face, cid);
        if o.is_empty() {
            return None;
        }
        let i = self.letters.len();
        let mut d = String::new();
        for (c, p) in o {
            d.push(c);
            let count = match c {
                'M' | 'L' => 2,
                'C' => 6,
                _ => 0,
            };
            let v: Vec<String> = p[..count].iter().map(|v| n(v.round())).collect();
            d += &v.join(" ");
        }
        let _ = write!(self.shapes, "<path id=\"{}{i}\" d=\"{d}\"/>", self.mark);
        self.letters.insert((face, cid), i);
        Some(i)
    }
    fn ops(&mut self, ops: &[Op], depth: usize) -> Result<()> {
        if depth > 60 {
            return Ok(());
        }
        for o in ops {
            match o {
                Op::Text { x, y, run } => {
                    let k = run.size / 1000.0;
                    let lean = if run.slant { 0.2 } else { 0.0 };
                    let mut own = String::new();
                    let mut pen = 0.0f64;
                    for m in &run.marks {
                        if let Some(i) = self.letter(run.face, m.cid) {
                            let _ = write!(own, "<use href=\"#{}{i}\" x=\"{}\"", self.mark, n(pen + m.dx as f64));
                            if m.dy.abs() > 0.5 {
                                let _ = write!(own, " y=\"{}\"", n(m.dy as f64));
                            }
                            own += "/>";
                        }
                        pen += m.step as f64;
                    }
                    if own.is_empty() {
                        continue;
                    }
                    let _ = write!(
                        self.out,
                        "<g transform=\"matrix({:.5} 0 {:.5} {:.5} {} {})\" fill=\"{}\"",
                        k * run.stretch,
                        lean * k,
                        -k,
                        n(*x),
                        n(*y),
                        hex(run.colour)
                    );
                    if run.alpha < 0.995 {
                        let _ = write!(self.out, " opacity=\"{}\"", n(run.alpha));
                    }
                    if run.thick {
                        let _ = write!(self.out, " stroke=\"{}\" stroke-width=\"28.6\"", hex(run.colour));
                    }
                    let _ = write!(self.out, ">{own}</g>");
                }
                Op::Path { path, fill, stroke } => {
                    let _ = write!(self.out, "<path d=\"{}\"", Self::path(path));
                    match fill {
                        Some(Fill::Flat(c, a)) => {
                            let _ = write!(self.out, " fill=\"{}\"", hex(*c));
                            if *a < 0.995 {
                                let _ = write!(self.out, " fill-opacity=\"{}\"", n(*a));
                            }
                        }
                        Some(Fill::Shade { .. }) => {
                            return Err(FfError::unsupported("colours that run into each other"))
                        }
                        None => self.out += " fill=\"none\"",
                    }
                    if let Some(s) = stroke.as_ref().filter(|s| s.width > 0.0) {
                        let _ = write!(
                            self.out,
                            " stroke=\"{}\" stroke-width=\"{}\"",
                            hex(s.colour),
                            n(s.width)
                        );
                        if s.alpha < 0.995 {
                            let _ = write!(self.out, " stroke-opacity=\"{}\"", n(s.alpha));
                        }
                        if s.round {
                            self.out += " stroke-linecap=\"round\" stroke-linejoin=\"round\"";
                        }
                        if !s.dash.is_empty() {
                            let d: Vec<String> = s.dash.iter().map(|d| n(*d)).collect();
                            let _ = write!(self.out, " stroke-dasharray=\"{}\"", d.join(" "));
                        }
                    }
                    self.out += "/>";
                }
                Op::Group { m, clip, ops } => {
                    let m = m.0;
                    let still = m[..4] == [1.0, 0.0, 0.0, 1.0];
                    if still {
                        let _ = write!(self.out, "<g transform=\"translate({} {})\">", n(m[4]), n(m[5]));
                    } else {
                        let _ = write!(
                            self.out,
                            "<g transform=\"matrix({:.5} {:.5} {:.5} {:.5} {} {})\">",
                            m[0],
                            m[1],
                            m[2],
                            m[3],
                            n(m[4]),
                            n(m[5])
                        );
                    }
                    if let Some(c) = clip {
                        self.clips += 1;
                        let (mark, i) = (&self.mark, self.clips);
                        let _ = write!(
                            self.out,
                            "<clipPath id=\"{mark}c{i}\"><path d=\"{}\"/></clipPath><g clip-path=\"url(#{mark}c{i})\">",
                            Self::path(c)
                        );
                    }
                    self.ops(ops, depth + 1)?;
                    self.out += if clip.is_some() { "</g></g>" } else { "</g>" };
                }
                Op::Tag { ops, .. } => self.ops(ops, depth + 1)?,
                Op::Picture { .. } => return Err(FfError::unsupported("pictures in drawings")),
                // Drawings lead nowhere.
                Op::Link { .. } | Op::Place { .. } | Op::Heading { .. } => {}
            }
        }
        Ok(())
    }
}
/// The drawing as lines and outlines of letters: nothing has to be installed or loaded to show it.
pub fn svg(d: &Drawing, ink: &Ink) -> Result<String> {
    let mut h = DefaultHasher::new();
    (format!("{:?}", d.ops), d.w.to_bits()).hash(&mut h);
    // Several drawings in one page must not share names.
    svg_named(d, ink, format!("g{:x}-", h.finish() & 0xFF_FFFF))
}
/// The same with its own start for the names inside of it. Equal drawings in one page need different ones.
pub fn svg_named(d: &Drawing, ink: &Ink, mark: String) -> Result<String> {
    let mut s = Svg {
        ink,
        out: String::new(),
        letters: HashMap::new(),
        shapes: String::new(),
        clips: 0,
        mark,
    };
    s.ops(&d.ops, 0)?;
    for ([x, y, w, h], words) in &d.spots {
        let _ = write!(
            s.out,
            "<rect x=\"{}\" y=\"{}\" width=\"{}\" height=\"{}\" fill=\"none\" pointer-events=\"all\"><title>{}</title></rect>",
            n(*x),
            n(*y),
            n(*w),
            n(*h),
            esc(words)
        );
    }
    let (w, h) = (n(d.w), n(d.h));
    Ok(format!(
        "<svg xmlns=\"http://www.w3.org/2000/svg\" width=\"{w}pt\" height=\"{h}pt\" viewBox=\"0 0 {w} {h}\" role=\"img\"><title>{}</title><defs>{}</defs><rect width=\"{w}\" height=\"{h}\" fill=\"#fff\"/>{}</svg>\n",
        esc(&d.alt),
        s.shapes,
        s.out
    ))
}

/// What there is to show for a fence.
#[derive(Debug, Clone)]
pub struct View {
    /// Nothing before the first source that can be drawn.
    pub shown: Option<Arc<Shown>>,
    /// `shown` belongs to an earlier source, because the present one has a mistake.
    pub stale: bool,
    pub trouble: Option<Trouble>,
    /// It was drawn for this question, not found.
    pub drawn: bool,
}
fn note(t: &Trouble) -> MdDrawingNote {
    MdDrawingNote {
        line: t.line as u32,
        column: t.column as u32,
        message: t.message.clone(),
    }
}
impl From<View> for MdDrawing {
    fn from(v: View) -> Self {
        let trouble = v.trouble.as_ref().map(note);
        let Some(s) = v.shown else {
            return Self {
                trouble,
                ..Default::default()
            };
        };
        Self {
            svg: s.svg.clone(),
            w: s.w,
            h: s.h,
            alt: s.alt.clone(),
            notes: s.notes.iter().map(note).collect(),
            table: s.table.clone(),
            spots: s
                .spots
                .iter()
                .map(|([x, y, w, h], t)| MdDrawingSpot {
                    x: *x,
                    y: *y,
                    w: *w,
                    h: *h,
                    words: t.clone(),
                })
                .collect(),
            stale: v.stale,
            trouble,
        }
    }
}
/// Keeps drawings, so that only changed ones are drawn again.
#[derive(Default)]
pub struct Shelf {
    made: HashMap<u64, (std::result::Result<Arc<Shown>, Trouble>, u64)>,
    /// The last good drawing of each fence.
    last: HashMap<u32, (Arc<Shown>, u64)>,
    clock: u64,
    weight: usize,
}
/// Bytes of all drawings that are kept.
const HEAVIEST: usize = 64 << 20;
impl Shelf {
    /// `block` tells fences apart while their sources change.
    pub fn show(&mut self, block: u32, ask: &Ask) -> View {
        self.clock += 1;
        let mut h = DefaultHasher::new();
        (ask.language, ask.info, ask.source).hash(&mut h);
        [ask.width, ask.height, ask.size].map(f64::to_bits).hash(&mut h);
        for (name, b) in ask.files {
            (name, b).hash(&mut h);
        }
        let key = h.finish();
        let found = self.made.get_mut(&key).map(|m| {
            m.1 = self.clock;
            m.0.clone()
        });
        let drawn = found.is_none();
        let made = found.unwrap_or_else(|| {
            let mut ink = Ink::new();
            let r = draw(ask, &mut ink).and_then(|d| {
                let svg = svg(&d, &ink).map_err(failed)?;
                Ok(Arc::new(Shown {
                    svg,
                    w: d.w,
                    h: d.h,
                    alt: d.alt,
                    notes: d.notes,
                    table: d.table,
                    spots: d.spots,
                }))
            });
            self.weight += r.as_ref().map_or(0, |s| s.svg.len());
            self.made.insert(key, (r.clone(), self.clock));
            self.tidy();
            r
        });
        match made {
            Ok(s) => {
                self.last.insert(block, (s.clone(), self.clock));
                View {
                    shown: Some(s),
                    stale: false,
                    trouble: None,
                    drawn,
                }
            }
            Err(t) => {
                let shown = self.last.get(&block).map(|l| l.0.clone());
                View {
                    stale: shown.is_some(),
                    shown,
                    trouble: Some(t),
                    drawn,
                }
            }
        }
    }
    /// Forgets fences that are gone.
    pub fn keep(&mut self, blocks: &[u32]) {
        self.last.retain(|b, _| blocks.contains(b));
    }
    fn tidy(&mut self) {
        while self.made.len() > 400 || self.weight > HEAVIEST && self.made.len() > 1 {
            let Some(oldest) = self.made.iter().min_by_key(|m| m.1 .1).map(|m| *m.0) else {
                return;
            };
            if let Some((Ok(s), _)) = self.made.remove(&oldest) {
                self.weight -= s.svg.len();
            }
        }
        while self.last.len() > 400 {
            let Some(oldest) = self.last.iter().min_by_key(|m| m.1 .1).map(|m| *m.0) else {
                return;
            };
            self.last.remove(&oldest);
        }
    }
}
