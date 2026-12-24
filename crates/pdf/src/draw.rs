//! Building blocks for new page content: text, shapes, images and stamps.
use crate::{
    bidi,
    doc::{add_named, name, Doc},
    font::{Fonts, Style},
    geom::Matrix,
};
use ff_core::{Anchor, Area, FfError, NumberStyle, Point, Result, ShapeKind};
use lopdf::{Dictionary, Object, ObjectId};
use std::fmt::Write;

pub fn rgb(c: &str) -> Result<String> {
    let c = ff_imaging::geometry::colour(c)?;
    Ok(format!(
        "{:.4} {:.4} {:.4}",
        c[0] as f32 / 255.0,
        c[1] as f32 / 255.0,
        c[2] as f32 / 255.0
    ))
}

/// Accumulates commands and the resources they name.
#[derive(Default)]
pub struct Canvas {
    pub ops: String,
    pub fonts: Dictionary,
    pub states: Dictionary,
    pub images: Dictionary,
    /// Extra room after every word, in thousandths of the size.
    pub space: f64,
}

impl Canvas {
    pub fn alpha(&mut self, a: f32) {
        if a < 0.999 {
            let a = Object::Real(a.clamp(0.0, 1.0) as f64);
            let n = add_named(
                &mut self.states,
                "Gx",
                Object::Dictionary(Dictionary::from_iter([("ca", a.clone()), ("CA", a)])),
            );
            let _ = writeln!(self.ops, "/{n} gs");
        }
    }
    /// One line with its baseline origin at the matrix origin.
    #[allow(clippy::too_many_arguments)]
    pub fn line(
        &mut self,
        doc: &mut Doc,
        fonts: &mut Fonts,
        text: &str,
        style: Style,
        size: f64,
        colour: &str,
        m: Matrix,
    ) -> Result<()> {
        let mut glyphs = fonts.shape(text, style)?;
        // Glyphs come in the order they are read, and a page is painted from the left.
        if fonts.from_right == Some(true) || text.chars().any(bidi::is_rtl) {
            let mut said = "";
            // What a cluster stands for is named on its first glyph only; the others go where it goes.
            let texts: Vec<&str> = glyphs
                .iter()
                .map(|g| {
                    if !g.text.is_empty() {
                        said = &g.text;
                    }
                    said
                })
                .collect();
            let rtl = fonts
                .from_right
                .unwrap_or_else(|| bidi::reads_from_right([text].into_iter()));
            let order = bidi::reading(&texts, rtl).0;
            glyphs = order.into_iter().map(|i| glyphs[i].clone()).collect();
        }
        if glyphs.is_empty() {
            return Ok(());
        }
        let _ = write!(self.ops, "BT {colour} rg {} Tm", m.ops());
        let (mut face, mut open, mut rise) = (usize::MAX, false, 0.0);
        for g in &glyphs {
            if g.face != face || (g.dy - rise).abs() > 0.5 {
                if open {
                    self.ops += "] TJ";
                }
                if g.face != face {
                    let id = fonts.object(doc, g.face);
                    let n = self
                        .fonts
                        .iter()
                        .find(|(_, v)| v.as_reference().is_ok_and(|r| r == id))
                        .map(|(k, _)| String::from_utf8_lossy(k).into_owned())
                        .unwrap_or_else(|| add_named(&mut self.fonts, "Tx", id.into()));
                    let _ = write!(self.ops, " /{n} {size:.3} Tf");
                    face = g.face;
                }
                if (g.dy - rise).abs() > 0.5 {
                    let _ = write!(self.ops, " {:.3} Ts", g.dy * size / 1000.0);
                    rise = g.dy;
                }
                self.ops += " [";
                open = true;
            }
            let natural = fonts.natural(g);
            if g.dx.abs() > 0.5 {
                let _ = write!(self.ops, "{:.1} ", -g.dx);
            }
            let _ = write!(self.ops, "<{:04X}>", g.cid);
            let room = if g.text == " " { self.space } else { 0.0 };
            let after = natural + g.dx - g.advance - room;
            if after.abs() > 0.5 {
                let _ = write!(self.ops, " {after:.1} ");
            }
        }
        if open {
            self.ops += "] TJ";
        }
        if rise != 0.0 {
            self.ops += " 0 Ts";
        }
        self.ops += " ET\n";
        Ok(())
    }
    pub fn resources(&self) -> Dictionary {
        let mut r = Dictionary::new();
        for (k, d) in [
            ("Font", &self.fonts),
            ("ExtGState", &self.states),
            ("XObject", &self.images),
        ] {
            if !d.is_empty() {
                r.set(k, d.clone());
            }
        }
        r
    }
    /// Paints onto a page through a form object, which keeps resource names separate.
    pub fn place(self, doc: &mut Doc, page: ObjectId, behind: bool) -> Result<()> {
        let (w, h) = doc.geo(page)?.size();
        let form = self.form(doc, [0.0, 0.0, w, h]);
        let n = doc.add_resource(page, "XObject", "Fm", form.into())?;
        doc.draw(page, &format!("/{n} Do"), behind)
    }
    pub fn form(self, doc: &mut Doc, bbox: [f64; 4]) -> ObjectId {
        let res = self.resources();
        doc.add_stream(
            Dictionary::from_iter([
                ("Type", name("XObject")),
                ("Subtype", name("Form")),
                ("BBox", crate::doc::rect(bbox)),
                ("Resources", Object::Dictionary(res)),
            ]),
            self.ops.into_bytes(),
        )
    }
}

/// The parts of a word that may stand on lines of their own. Chinese and Japanese are written without spaces and
/// break between any two characters, though not before a mark that closes or after one that opens.
fn parts(word: &str) -> Vec<&str> {
    let wide = |c: char| matches!(c, '\u{2E80}'..='\u{9FFF}' | '\u{F900}'..='\u{FAFF}' | '\u{FF00}'..='\u{FF9F}' | '\u{20000}'..='\u{3FFFF}');
    let (mut out, mut start, mut last) = (vec![], 0, None);
    for (i, c) in word.char_indices() {
        let held = "、。，．・：；？！）」』】〉》〕｝ー々".contains(c)
            || last.is_some_and(|l| "（「『【〈《〔｛".contains(l));
        if i > 0 && !held && (wide(c) || last.is_some_and(wide)) {
            out.push(&word[start..i]);
            start = i;
        }
        last = Some(c);
    }
    out.push(&word[start..]);
    out
}

/// Breaks text at spaces to fit a width; explicit line breaks are kept.
pub fn wrap(fonts: &mut Fonts, text: &str, style: Style, size: f64, width: f64) -> Result<Vec<String>> {
    let mut out = Vec::new();
    for para in text.split('\n') {
        let mut line = String::new();
        for word in para.split(' ') {
            for (i, part) in parts(word).into_iter().enumerate() {
                let cand = if line.is_empty() {
                    part.to_owned()
                } else if i == 0 {
                    format!("{line} {part}")
                } else {
                    format!("{line}{part}")
                };
                if !line.is_empty() && fonts.width(&cand, style)? * size > width {
                    out.push(std::mem::replace(&mut line, part.to_owned()));
                } else {
                    line = cand;
                }
            }
        }
        out.push(line);
    }
    Ok(out)
}

/// Adds wrapped text inside a display-space box. Overflow is reported, never cut.
pub fn add_text(doc: &mut Doc, page: usize, a: &Area, text: &str, size: f64, colour: &str, bold: bool) -> Result<()> {
    if text.trim().is_empty() {
        return Err(FfError::invalid("enter some text"));
    }
    if !(1.0..=1000.0).contains(&size) {
        return Err(FfError::invalid("the text size is out of range"));
    }
    let id = doc.page(page)?;
    let h = doc.geo(id)?.size().1;
    let (mut f, st, col) = (Fonts::default(), Style::bold(bold), rgb(colour)?);
    f.installed_too = true;
    let mut c = Canvas::default();
    let mut n = 0;
    for para in text.split('\n') {
        let rtl = bidi::reads_from_right([para].into_iter());
        let lines = wrap(&mut f, para, st, size, a.w as f64)?;
        f.from_right = Some(rtl);
        for l in lines {
            // Text from the right stands against the right edge of its box.
            let room = if rtl { a.w as f64 - f.width(&l, st)? * size } else { 0.0 };
            let at = Matrix::translate(a.x as f64 + room, h - a.y as f64 - size * (0.9 + 1.2 * n as f64));
            c.line(doc, &mut f, &l, st, size, &col, at)?;
            n += 1;
        }
        f.from_right = None;
    }
    if n as f64 * size * 1.2 > a.h as f64 + size {
        doc.warn("text-overflow", "the text is taller than its box");
    }
    f.finish(doc)?;
    c.place(doc, id, false)
}

pub struct Stamp<'a> {
    pub text: &'a str,
    pub position: Anchor,
    pub size: f64,
    pub margin: f64,
    pub colour: &'a str,
    pub opacity: f32,
    pub angle: f64,
    pub tile: bool,
    pub start: i64,
    pub style: NumberStyle,
    pub digits: usize,
}

pub fn stamp(doc: &mut Doc, pages: &[usize], s: &Stamp) -> Result<()> {
    if s.text.trim().is_empty() {
        return Err(FfError::invalid("enter the text to stamp"));
    }
    if !(1.0..=1000.0).contains(&s.size) {
        return Err(FfError::invalid("the text size is out of range"));
    }
    let ids = doc.page_ids();
    let (total, col, mut f) = (pages.len(), rgb(s.colour)?, Fonts::default());
    f.installed_too = true;
    // Only a Bates number is filled up with zeros; a page number stays as it is said.
    let number = |n: i64, width: usize| match s.style {
        NumberStyle::Arabic => format!("{n:0width$}"),
        NumberStyle::RomanLower => ff_core::pages::roman(n.max(0) as u32, false),
        NumberStyle::RomanUpper => ff_core::pages::roman(n.max(0) as u32, true),
    };
    for (i, &p) in pages.iter().enumerate() {
        let id = *ids.get(p).ok_or_else(|| FfError::invalid("that page does not exist"))?;
        let (w, h) = doc.geo(id)?.size();
        let n = s.start + i as i64;
        let t = s
            .text
            .replace("{page}", &number(n, 0))
            .replace("{bates}", &number(n, s.digits.min(18)))
            .replace("{total}", &(s.start - 1 + total as i64).max(total as i64).to_string());
        let mut c = Canvas::default();
        c.alpha(s.opacity);
        let tw = f.width(&t, Style::default())? * s.size;
        let rot = Matrix::rotate(s.angle);
        let mut at = |doc: &mut Doc, c: &mut Canvas, cx: f64, cy: f64| {
            c.line(
                doc,
                &mut f,
                &t,
                Style::default(),
                s.size,
                &col,
                Matrix::translate(-tw / 2.0, -s.size * 0.35)
                    .then(rot)
                    .then(Matrix::translate(cx, cy)),
            )
        };
        if s.tile {
            let (sx, sy) = ((tw + s.size * 3.0).max(20.0), (s.size * 4.0).max(20.0));
            if (w / sx) * (h / sy) > 4000.0 {
                return Err(FfError::invalid("the repeated text is too small"));
            }
            let (mut y, mut row) = (sy / 2.0, 0);
            while y < h + sy {
                let mut x = if row % 2 == 0 { 0.0 } else { sx / 2.0 };
                while x < w + sx {
                    at(doc, &mut c, x, y)?;
                    x += sx;
                }
                y += sy;
                row += 1;
            }
        } else {
            use Anchor::*;
            let (l, r) = (s.margin + tw / 2.0, w - s.margin - tw / 2.0);
            let (b, t) = (s.margin + s.size / 2.0, h - s.margin - s.size / 2.0);
            let x = match s.position {
                TopLeft | Left | BottomLeft => l,
                TopRight | Right | BottomRight => r,
                _ => w / 2.0,
            };
            let y = match s.position {
                TopLeft | Top | TopRight => t,
                BottomLeft | Bottom | BottomRight => b,
                _ => h / 2.0,
            };
            at(doc, &mut c, x, y)?;
        }
        c.place(doc, id, false)?;
    }
    f.finish(doc)
}

pub struct Mark<'a> {
    pub picture: &'a [u8],
    pub position: Anchor,
    /// Share of the page width.
    pub width: f64,
    pub margin: f64,
    pub opacity: f32,
    pub angle: f64,
    pub tile: bool,
    pub behind: bool,
}
/// Puts one picture on many pages. It is stored once.
pub fn stamp_image(doc: &mut Doc, pages: &[usize], s: &Mark) -> Result<()> {
    if !(0.01..=1.0).contains(&s.width) {
        return Err(FfError::invalid(
            "the width must be between 1 and 100 percent of the page",
        ));
    }
    if !(0.0..=7200.0).contains(&s.margin) || !s.angle.is_finite() {
        return Err(FfError::invalid("the margin is out of range"));
    }
    let (img, iw, ih) = crate::images::embed(doc, s.picture)?;
    let ratio = ih as f64 / iw.max(1) as f64;
    for &p in pages {
        let id = doc.page(p)?;
        let (w, h) = doc.geo(id)?.size();
        let (pw, ph) = (w * s.width, w * s.width * ratio);
        let turned = Matrix::translate(-pw / 2.0, -ph / 2.0)
            .then(Matrix::rotate(s.angle))
            .bounds([0.0, 0.0, pw, ph]);
        // Half the space it takes after turning.
        let (rx, ry) = ((turned[2] - turned[0]) / 2.0, (turned[3] - turned[1]) / 2.0);
        let mut c = Canvas::default();
        c.alpha(s.opacity);
        c.images.set("Im0", img);
        let mut at = |cx: f64, cy: f64| {
            let m = Matrix::scale(pw, ph)
                .then(Matrix::translate(-pw / 2.0, -ph / 2.0))
                .then(Matrix::rotate(s.angle))
                .then(Matrix::translate(cx, cy));
            let _ = writeln!(c.ops, "q {} cm /Im0 Do Q", m.ops());
        };
        if s.tile {
            let gap = s.margin.max(w * 0.01);
            let (sx, sy) = (rx * 2.0 + gap, ry * 2.0 + gap);
            if (w / sx + 2.0) * (h / sy + 2.0) > 4000.0 {
                return Err(FfError::invalid("the repeated picture is too small"));
            }
            let (mut y, mut row) = (h - ry, 0);
            while y > -ry {
                let mut x = if row % 2 == 0 { rx } else { rx - sx / 2.0 };
                while x < w + rx {
                    at(x, y);
                    x += sx;
                }
                y -= sy;
                row += 1;
            }
        } else {
            use Anchor::*;
            let x = match s.position {
                TopLeft | Left | BottomLeft => s.margin + rx,
                TopRight | Right | BottomRight => w - s.margin - rx,
                _ => w / 2.0,
            };
            let y = match s.position {
                TopLeft | Top | TopRight => h - s.margin - ry,
                BottomLeft | Bottom | BottomRight => s.margin + ry,
                _ => h / 2.0,
            };
            at(x, y);
        }
        c.place(doc, id, s.behind)?;
    }
    Ok(())
}

pub fn path(kind: ShapeKind, p: &[(f64, f64)], breaks: &[usize], width: f64) -> Result<String> {
    if p.len() < 2 {
        return Err(FfError::invalid("draw a longer shape"));
    }
    let ((x0, y0), (x1, y1)) = (p[0], p[1]);
    let mut s = String::new();
    match kind {
        ShapeKind::Rectangle => {
            let _ = write!(
                s,
                "{:.2} {:.2} {:.2} {:.2} re",
                x0.min(x1),
                y0.min(y1),
                (x1 - x0).abs(),
                (y1 - y0).abs()
            );
        }
        ShapeKind::Ellipse => {
            let (cx, cy, rx, ry) = (
                (x0 + x1) / 2.0,
                (y0 + y1) / 2.0,
                (x1 - x0).abs() / 2.0,
                (y1 - y0).abs() / 2.0,
            );
            let (kx, ky) = (rx * 0.5523, ry * 0.5523);
            let _ = write!(s, "{:.2} {cy:.2} m {:.2} {:.2} {:.2} {:.2} {cx:.2} {:.2} c {:.2} {:.2} {:.2} {:.2} {:.2} {cy:.2} c {:.2} {:.2} {:.2} {:.2} {cx:.2} {:.2} c {:.2} {:.2} {:.2} {:.2} {:.2} {cy:.2} c h",
                cx + rx, cx + rx, cy + ky, cx + kx, cy + ry, cy + ry, cx - kx, cy + ry, cx - rx, cy + ky, cx - rx, cx - rx, cy - ky, cx - kx, cy - ry, cy - ry, cx + kx, cy - ry, cx + rx, cy - ky, cx + rx);
        }
        _ => {
            for (i, (x, y)) in p.iter().enumerate() {
                let _ = write!(
                    s,
                    "{x:.2} {y:.2} {} ",
                    if i == 0 || breaks.contains(&i) { "m" } else { "l" }
                );
            }
            if kind == ShapeKind::Arrow {
                let (a, l) = ((y1 - y0).atan2(x1 - x0), (width * 4.0).max(8.0));
                for d in [2.6f64, -2.6] {
                    let _ = write!(
                        s,
                        "{x1:.2} {y1:.2} m {:.2} {:.2} l ",
                        x1 + l * (a + d).cos(),
                        y1 + l * (a + d).sin()
                    );
                }
            }
        }
    }
    Ok(s)
}

#[allow(clippy::too_many_arguments)]
pub fn add_shape(
    doc: &mut Doc,
    page: usize,
    kind: ShapeKind,
    points: &[Point],
    breaks: &[usize],
    stroke: &str,
    width: f64,
    fill: Option<&str>,
    opacity: f32,
) -> Result<()> {
    if !(0.1..=200.0).contains(&width) {
        return Err(FfError::invalid("the line width is out of range"));
    }
    let id = doc.page(page)?;
    let h = doc.geo(id)?.size().1;
    let p: Vec<_> = points.iter().map(|p| (p.x as f64, h - p.y as f64)).collect();
    let mut c = Canvas::default();
    c.alpha(opacity);
    let body = path(kind, &p, breaks, width)?;
    let closed = matches!(kind, ShapeKind::Rectangle | ShapeKind::Ellipse);
    let paint = match fill {
        Some(f) if closed => {
            let _ = writeln!(c.ops, "{} rg", rgb(f)?);
            "B"
        }
        _ => "S",
    };
    let _ = write!(c.ops, "{} RG {width:.2} w 1 J 1 j {body} {paint}", rgb(stroke)?);
    c.place(doc, id, false)
}

/// Places a decoded or JPEG image inside a display-space box, preserving proportions.
pub fn add_image(doc: &mut Doc, page: usize, a: &Area, bytes: &[u8], opacity: f32) -> Result<()> {
    let (xo, w, h) = crate::images::embed(doc, bytes)?;
    let id = doc.page(page)?;
    let ph = doc.geo(id)?.size().1;
    let k = (a.w as f64 / w as f64).min(a.h as f64 / h as f64);
    if !(k.is_finite() && k > 0.0) {
        return Err(FfError::invalid("the image area is empty"));
    }
    let (dw, dh) = (w as f64 * k, h as f64 * k);
    let (x, y) = (
        a.x as f64 + (a.w as f64 - dw) / 2.0,
        ph - a.y as f64 - (a.h as f64 + dh) / 2.0,
    );
    let mut c = Canvas::default();
    c.alpha(opacity);
    let n = add_named(&mut c.images, "Im", xo.into());
    let _ = write!(c.ops, "q {dw:.3} 0 0 {dh:.3} {x:.3} {y:.3} cm /{n} Do Q");
    c.place(doc, id, false)
}
