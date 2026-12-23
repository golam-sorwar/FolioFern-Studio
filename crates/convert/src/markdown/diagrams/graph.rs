//! Boxes, lines and frames: what flowcharts, classes, states, entities, components and graphs share.
use super::layers::{self, At, Frame, Gaps, Item, Link, Way};
use crate::{
    builtin::{
        ink::{Rgb, Seg, Stroke},
        lines::Align,
    },
    markdown::board::{
        between, circle, dashed, on, open, pen, plain, polygon, rounded, trouble, Board, Made, Point, Words, WHITE,
    },
};

/// More than this can neither be read nor laid out in reasonable time.
pub const MOST_NODES: usize = 1500;
pub const MOST_EDGES: usize = 3000;

#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub enum Shape {
    #[default]
    Box,
    Round,
    Pill,
    Doubled,
    Cylinder,
    Circle,
    Rings,
    Flag,
    Diamond,
    Hexagon,
    LeanRight,
    LeanLeft,
    Narrow,
    Wide,
    Ellipse,
    Note,
    Cloud,
    Block,
    Folder,
    Component,
    Actor,
    Document,
    Queue,
    /// Signs without words inside.
    Start,
    End,
    Bar,
    /// Words alone.
    Bare,
    Triangle,
    Dot,
    /// A small circle over its words: interfaces.
    Knob,
}
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub enum Tip {
    #[default]
    None,
    Arrow,
    Open,
    Hollow,
    Diamond,
    HollowDiamond,
    Ring,
    Ball,
    Cross,
    One,
    ZeroOrOne,
    Many,
    ZeroOrMany,
    Half,
    Square,
}
impl Tip {
    fn long(self, k: f64) -> f64 {
        k * match self {
            Self::None => 0.0,
            Self::Arrow | Self::Open => 8.0,
            Self::Hollow => 11.0,
            Self::Diamond | Self::HollowDiamond => 15.0,
            Self::Ring | Self::Ball | Self::Cross | Self::Square => 8.0,
            Self::One => 9.0,
            Self::ZeroOrOne | Self::Many | Self::ZeroOrMany => 17.0,
            Self::Half => 9.0,
        }
    }
}
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub enum Trace {
    #[default]
    Solid,
    Dashed,
    Thick,
    Hidden,
}
/// How a person wants something to look.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct Look {
    pub fill: Option<Rgb>,
    pub edge: Option<Rgb>,
    pub text: Option<Rgb>,
    pub width: Option<f64>,
    pub dashed: Option<bool>,
    pub bold: bool,
    pub italic: bool,
}
impl Look {
    pub fn over(&mut self, o: &Look) {
        self.fill = o.fill.or(self.fill);
        self.edge = o.edge.or(self.edge);
        self.text = o.text.or(self.text);
        self.width = o.width.or(self.width);
        self.dashed = o.dashed.or(self.dashed);
        self.bold |= o.bold;
        self.italic |= o.italic;
    }
}
#[derive(Debug, Clone, Default)]
pub struct Node {
    pub label: String,
    pub shape: Shape,
    pub look: Look,
    pub frame: Option<usize>,
    pub same: Option<usize>,
    /// Sections of a table: lines of words, set from the start, with tabs between their cells.
    pub rows: Vec<Vec<String>>,
    /// A smaller line above the label.
    pub above: String,
}
#[derive(Debug, Clone)]
pub struct Edge {
    pub from: At,
    pub to: At,
    pub label: String,
    pub tips: [Tip; 2],
    pub ends: [String; 2],
    pub trace: Trace,
    pub look: Look,
    pub span: usize,
}
impl Edge {
    pub fn new(from: At, to: At) -> Self {
        Self {
            from,
            to,
            label: String::new(),
            tips: [Tip::None, Tip::Arrow],
            ends: Default::default(),
            trace: Trace::Solid,
            look: Look::default(),
            span: 1,
        }
    }
}
#[derive(Debug, Clone, Default)]
pub struct Set {
    pub label: String,
    pub parent: Option<usize>,
    pub way: Option<Way>,
    pub look: Look,
    /// Drawn like a state that holds others.
    pub round: bool,
}
#[derive(Debug, Clone, Default)]
pub struct Graph {
    pub way: Way,
    pub nodes: Vec<Node>,
    pub edges: Vec<Edge>,
    pub sets: Vec<Set>,
    pub title: String,
    /// Widest label before it is broken, in sizes of a letter.
    pub wrap: Option<f64>,
    /// Between neighbours and between ranks, in points.
    pub gaps: [Option<f64>; 2],
}

/// A box with its words, before it has a place.
pub struct Body {
    pub w: f64,
    pub h: f64,
    words: Option<Words>,
    /// Where a line separates sections.
    rules: Vec<f64>,
    rows: Vec<(f64, f64, Words)>,
}

impl Graph {
    pub fn check(&self, line: usize) -> Made<()> {
        if self.nodes.len() > MOST_NODES || self.sets.len() > MOST_NODES {
            return Err(trouble(line, 0, format!("more than {MOST_NODES} boxes are not drawn")));
        }
        if self.edges.len() > MOST_EDGES {
            return Err(trouble(line, 0, format!("more than {MOST_EDGES} lines are not drawn")));
        }
        Ok(())
    }
    /// Lays everything out and draws it on the board, below what is there.
    pub fn draw(&self, b: &mut Board, mut top: f64) -> Made<()> {
        self.check(0)?;
        let k = b.size / 9.7;
        let most = self.wrap.unwrap_or(20.0).clamp(4.0, 200.0) * b.size;
        let mut bodies = vec![];
        for n in &self.nodes {
            bodies.push(body(b, n, most, k)?);
        }
        let mut labels = vec![];
        for e in &self.edges {
            let t = b.letters().sized(0.92);
            let ink = e.look.text.unwrap_or(b.theme.line);
            let t = t.colour(ink);
            let set = |b: &mut Board, s: &str, most| -> Made<Option<Words>> {
                if s.trim().is_empty() || e.trace == Trace::Hidden {
                    Ok(None)
                } else {
                    b.words(s, t, most, Align::Centre).map(Some)
                }
            };
            labels.push([
                set(b, &e.label, most * 0.9)?,
                set(b, &e.ends[0], most * 0.6)?,
                set(b, &e.ends[1], most * 0.6)?,
            ]);
        }
        let mut titles = vec![];
        for s in &self.sets {
            let ground = s.look.fill.unwrap_or(b.theme.group);
            let t = b.letters().bold().colour(s.look.text.unwrap_or(on(ground)));
            titles.push(if s.label.trim().is_empty() {
                Words::default()
            } else {
                b.words(&s.label, t, most * 1.6, Align::Centre)?
            });
        }
        let items: Vec<Item> = self
            .nodes
            .iter()
            .zip(&bodies)
            .map(|(n, y)| Item {
                w: y.w,
                h: y.h,
                frame: n.frame,
                same: n.same,
                stiff: stiff(n.shape),
            })
            .collect();
        let size = |w: &Option<Words>| w.as_ref().map(|w| [w.w, w.h]);
        let links: Vec<Link> = self
            .edges
            .iter()
            .zip(&labels)
            .map(|(e, l)| Link {
                label: size(&l[0]),
                ends: [size(&l[1]), size(&l[2])],
                tips: e.tips.map(|t| t.long(k)),
                span: e.span,
                ..Link::new(e.from, e.to)
            })
            .collect();
        let frames: Vec<Frame> = self
            .sets
            .iter()
            .zip(&titles)
            .map(|(s, t)| Frame {
                parent: s.parent,
                title: [t.w, if t.h > 0.0 { t.h + 3.0 * k } else { 0.0 }],
                way: s.way,
            })
            .collect();
        let gaps = Gaps {
            across: self.gaps[0].unwrap_or(30.0 * k).clamp(6.0, 400.0),
            along: self.gaps[1].unwrap_or(38.0 * k).clamp(10.0, 400.0),
            pad: 11.0 * k,
        };
        let p = layers::plan(&items, &links, &frames, self.way, gaps).map_err(|m| trouble(0, 0, m))?;
        for (i, y) in bodies.iter_mut().enumerate() {
            if !stiff(self.nodes[i].shape) {
                (y.w, y.h) = (p.items[i][2], p.items[i][3]);
            }
        }
        if !self.title.trim().is_empty() {
            let t = b.letters().bold().sized(1.2);
            let w = b.words(&self.title, t, p.w.max(most), Align::Centre)?;
            let h = w.h;
            b.put(w.clone(), ((p.w - w.w) / 2.0).max(0.0), top);
            top += h + 8.0 * k;
        }

        // Frames from the outside in, then lines, then boxes, then words.
        let mut order: Vec<usize> = (0..self.sets.len()).collect();
        let depth = |mut s: usize| {
            let mut n = 0;
            while let Some(p) = self.sets[s].parent.filter(|_| n < 100) {
                (s, n) = (p, n + 1);
            }
            n
        };
        order.sort_by_key(|s| depth(*s));
        for s in &order {
            let ([x, y, w, h], set) = (p.frames[*s], &self.sets[*s]);
            let line = stroke(&set.look, b.theme.group_edge, 0.9 * k);
            let fill = set.look.fill.unwrap_or(b.theme.group);
            b.rect(
                [x, y + top, w, h],
                if set.round { 7.0 * k } else { 3.0 * k },
                Some(fill),
                Some(line),
            );
        }
        let mut words = vec![];
        for (i, (e, l)) in self.edges.iter().zip(labels).enumerate() {
            let r = &p.links[i];
            let [middle, first, last] = l;
            for (w, at) in [(middle, r.label), (first, r.ends[0]), (last, r.ends[1])] {
                if let (Some(w), Some(at)) = (w, at) {
                    words.push((w, at));
                }
            }
            if e.trace == Trace::Hidden || r.stretches.is_empty() {
                continue;
            }
            let hue = e.look.edge.unwrap_or(b.theme.line);
            let width = e.look.width.unwrap_or(if e.trace == Trace::Thick { 2.6 } else { 1.2 }) * k;
            let mut line = pen(hue, width.clamp(0.3, 12.0));
            if e.look.dashed.unwrap_or(e.trace == Trace::Dashed) {
                line.dash = vec![3.2 * k, 2.6 * k];
            }
            // The ends go on to the outline of the shape they lead to.
            let mut path: Vec<[Point; 2]> = r.stretches.clone();
            for s in path.iter_mut().flatten() {
                s.1 += top;
            }
            let count = path.len();
            let ends = [
                (e.from, path[0][0], path[0][1]),
                (e.to, path[count - 1][1], path[count - 1][0]),
            ];
            let mut real = [ends[0].1, ends[1].1];
            for (j, (at, end, back)) in ends.into_iter().enumerate() {
                if let At::Item(n) = r.instead[j].map_or(at, At::Item) {
                    let [x, y, w, h] = p.items[n];
                    let y = y + top;
                    let own = (bodies[n].w, bodies[n].h);
                    let place = (x + (w - own.0) / 2.0, y + (h - own.1) / 2.0);
                    real[j] = reach(self.nodes[n].shape, place, own, end, back, k);
                }
            }
            path[0][0] = real[0];
            path[count - 1][1] = real[1];
            let mut signs = vec![];
            for (j, tip) in e.tips.iter().enumerate() {
                let (end, back) = if j == 0 {
                    (path[0][0], path[0][1])
                } else {
                    (path[count - 1][1], path[count - 1][0])
                };
                let (dx, dy) = (end.0 - back.0, end.1 - back.1);
                let d = dx.hypot(dy);
                let u = if d > 1e-6 { (dx / d, dy / d) } else { (0.0, 1.0) };
                let cut = tip_cut(*tip, k);
                let short = (end.0 - u.0 * cut, end.1 - u.1 * cut);
                if j == 0 {
                    path[0][0] = short;
                } else {
                    path[count - 1][1] = short;
                }
                signs.push((*tip, end, u));
            }
            let mut out = vec![];
            for (j, [a, z]) in path.iter().enumerate() {
                if j == 0 {
                    out.push(Seg::M(a.0, a.1));
                } else {
                    let from = path[j - 1][1];
                    if r.bow {
                        out.extend(bow(path[j - 1][0], from, *a));
                    } else if r.level {
                        let m = (from.0 + a.0) / 2.0;
                        out.push(Seg::C(m, from.1, m, a.1, a.0, a.1));
                    } else {
                        let m = (from.1 + a.1) / 2.0;
                        out.push(Seg::C(from.0, m, a.0, m, a.0, a.1));
                    }
                }
                if r.broken == Some(j) {
                    // The line pauses at its words.
                    if let Some((lx, ly)) = r.label {
                        let ly = ly + top;
                        let half = words.iter().find(|w| w.1 == (lx, ly - top)).map(|w| (w.0.w, w.0.h));
                        let (w, h) = half.unwrap_or_default();
                        let (dx, dy) = (z.0 - a.0, z.1 - a.1);
                        if dx.abs() > dy.abs() {
                            let s = dx.signum();
                            out.push(Seg::L(lx - s * (w / 2.0 + 4.5 * k), a.1));
                            out.push(Seg::M(lx + s * (w / 2.0 + 4.5 * k), a.1));
                        } else {
                            let s = dy.signum();
                            out.push(Seg::L(a.0, ly - s * (h / 2.0 + 2.4 * k)));
                            out.push(Seg::M(a.0, ly + s * (h / 2.0 + 2.4 * k)));
                        }
                    }
                }
                out.push(Seg::L(z.0, z.1));
            }
            let solid = Stroke {
                dash: vec![],
                ..line.clone()
            };
            b.path(out, None, Some(line));
            for (tip, end, u) in signs {
                sign(b, tip, end, u, k, &solid);
            }
        }
        for (i, n) in self.nodes.iter().enumerate() {
            let [x, y, w, h] = p.items[i];
            let y = y + top;
            let own = &bodies[i];
            let (x, y) = (x + (w - own.w) / 2.0, y + (h - own.h) / 2.0);
            stand(b, n, own, (x, y), k);
        }
        for (i, t) in titles.into_iter().enumerate() {
            let [x, y, w, _] = p.frames[i];
            if t.w > 0.0 {
                // A plate keeps lines that enter here out of the letters.
                let fill = self.sets[i].look.fill.unwrap_or(b.theme.group);
                let at = (x + (w - t.w) / 2.0, y + top + 5.0 * k);
                b.rect([at.0 - 2.0, at.1, t.w + 4.0, t.h], 0.0, Some(fill), None);
                b.put(t, at.0, at.1);
            }
        }
        for (w, (x, y)) in words {
            // A pill behind each label keeps lines and letters apart.
            let (pad_x, pad_y) = (3.5 * k, 1.8 * k);
            let edge = Stroke {
                colour: between(b.theme.group, b.theme.group_edge, 0.45),
                width: 0.6 * k,
                ..pen(WHITE, 0.6 * k)
            };
            b.rect(
                [
                    x - w.w / 2.0 - pad_x,
                    y + top - w.h / 2.0 - pad_y,
                    w.w + 2.0 * pad_x,
                    w.h + 2.0 * pad_y,
                ],
                4.0 * k,
                Some(b.theme.group),
                (!b.theme.grey).then_some(edge),
            );
            b.centre(w, x, y + top);
        }
        Ok(())
    }
    /// What the drawing shows, in words.
    pub fn told(&self, kind: &str) -> String {
        let name = |a: At| match a {
            At::Item(i) => plain(&self.nodes[i].label),
            At::Frame(f) => plain(&self.sets[f].label),
        };
        let mut out = format!(
            "{kind} with {} and {}",
            some(self.nodes.len(), "box", "boxes"),
            some(self.edges.len(), "line", "lines")
        );
        for (i, e) in self
            .edges
            .iter()
            .filter(|e| e.trace != Trace::Hidden)
            .take(12)
            .enumerate()
        {
            out += if i == 0 { ": " } else { "; " };
            out += &format!("{} to {}", name(e.from), name(e.to));
            if !e.label.is_empty() {
                out += &format!(" ({})", plain(&e.label));
            }
        }
        if self.edges.len() > 12 {
            out += "; and more";
        }
        out
    }
}
/// Draws a box with its words. Its place is the left upper corner.
pub fn stand(b: &mut Board, n: &Node, own: &Body, (x, y): Point, k: f64) {
    let fill = match n.shape {
        Shape::Note => n.look.fill.unwrap_or(b.theme.note),
        _ => n.look.fill.unwrap_or(b.theme.fill),
    };
    let line = stroke(&n.look, b.theme.edge, 1.0 * k);
    if !b.theme.grey && !matches!(n.shape, Shape::Bare | Shape::Actor | Shape::Knob) {
        for (drop, alpha) in [(2.6 * k, 0.035), (1.3 * k, 0.05)] {
            b.shadow(edge(n.shape, [x, y + drop, own.w, own.h], k), alpha);
        }
    }
    outline(b, n.shape, [x, y, own.w, own.h], fill, line.clone(), k);
    for r in &own.rules {
        b.rule((x, y + r), (x + own.w, y + r), line.clone());
    }
    for (dx, dy, w) in &own.rows {
        b.put(w.clone(), x + 7.0 * k + dx, y + dy);
    }
    if let Some(w) = &own.words {
        let (cx, cy) = middle(n.shape, [x, y, own.w, own.h], w, k);
        let cy = if own.rows.is_empty() && own.rules.is_empty() {
            cy
        } else {
            y + 5.0 * k + w.h / 2.0
        };
        b.centre(w.clone(), cx, cy);
    }
}
/// Signs that would look wrong when they are stretched.
fn stiff(s: Shape) -> bool {
    matches!(
        s,
        Shape::Circle
            | Shape::Rings
            | Shape::Start
            | Shape::End
            | Shape::Dot
            | Shape::Actor
            | Shape::Knob
            | Shape::Bare
    )
}
pub fn some(n: usize, one: &str, many: &str) -> String {
    format!("{n} {}", if n == 1 { one } else { many })
}
fn stroke(l: &Look, usual: Rgb, width: f64) -> Stroke {
    let w = l.width.map_or(width, |w| w.clamp(0.0, 12.0));
    let c = l.edge.unwrap_or(usual);
    if l.dashed == Some(true) {
        dashed(c, w)
    } else {
        pen(c, w)
    }
}
/// The bend of a line that goes back where it came from: on from `a`, across and back into `z`.
fn bow(before: Point, a: Point, z: Point) -> Vec<Seg> {
    let unit = |p: Point, q: Point| {
        let d = (q.0 - p.0).hypot(q.1 - p.1).max(1e-9);
        ((q.0 - p.0) / d, (q.1 - p.1) / d)
    };
    let (u, s) = (unit(before, a), unit(a, z));
    let r = ((z.0 - a.0).hypot(z.1 - a.1) / 2.0).min(8.0);
    let go = |p: Point, on: f64, side: f64| (p.0 + (u.0 * on + s.0 * side) * r, p.1 + (u.1 * on + s.1 * side) * r);
    let curve = |a: Point, b: Point, c: Point| Seg::C(a.0, a.1, b.0, b.1, c.0, c.1);
    let far = go(z, 1.0, -1.0);
    vec![
        curve(go(a, 0.6, 0.0), go(a, 1.0, 0.4), go(a, 1.0, 1.0)),
        Seg::L(far.0, far.1),
        curve(go(z, 1.0, -0.4), go(z, 0.6, 0.0), z),
    ]
}

/// Sets what stands in a box and finds the size its shape needs.
pub fn body(b: &mut Board, n: &Node, most: f64, k: f64) -> Made<Body> {
    let ground = match n.shape {
        Shape::Bare | Shape::Actor | Shape::Knob => WHITE,
        Shape::Note => n.look.fill.unwrap_or(b.theme.note),
        _ => n.look.fill.unwrap_or(b.theme.fill),
    };
    let mut t = b.letters().colour(n.look.text.unwrap_or(on(ground)));
    t.bold = n.look.bold;
    t.italic = n.look.italic;
    let none = matches!(n.shape, Shape::Start | Shape::End | Shape::Bar | Shape::Dot);
    let mut label = n.label.clone();
    if !n.above.is_empty() {
        label = format!("<i>\u{AB}{}\u{BB}</i><br/>{label}", n.above);
    }
    let words = if none || label.trim().is_empty() {
        None
    } else {
        if !n.rows.is_empty() {
            t.bold = true;
        }
        Some(b.words(
            &label,
            t,
            if n.rows.is_empty() { most } else { most * 1.6 },
            Align::Centre,
        )?)
    };
    let (w, h) = words.as_ref().map_or((0.0, 0.0), |w| (w.w, w.h));
    let mut out = Body {
        w,
        h,
        words,
        rules: vec![],
        rows: vec![],
    };
    if !n.rows.is_empty() {
        t.bold = false;
        let headed = out.words.is_some();
        let mut y = if headed { h + 9.0 * k } else { 0.0 };
        let mut wide = w;
        for (i, part) in n.rows.iter().enumerate() {
            if headed || i > 0 {
                out.rules.push(y);
            }
            y += 4.0 * k;
            // Cells of a row are divided by tabs and stand below each other.
            let mut set = vec![];
            let mut columns: Vec<f64> = vec![];
            for r in part {
                let mut row = vec![];
                for (i, c) in r.split('\t').enumerate() {
                    let w = b.words(c, t, most * 2.2, Align::Start)?;
                    if columns.len() <= i {
                        columns.push(0.0);
                    }
                    columns[i] = columns[i].max(w.w);
                    row.push(w);
                }
                set.push(row);
            }
            wide = wide.max(columns.iter().sum::<f64>() + 9.0 * k * (columns.len().max(1) - 1) as f64);
            for row in set {
                let high = row.iter().map(|w| w.h).fold(0.0, f64::max);
                let mut x = 0.0;
                for (i, w) in row.into_iter().enumerate() {
                    out.rows.push((x, y, w));
                    x += columns[i] + 9.0 * k;
                }
                y += high + 1.0 * k;
            }
            y += if part.is_empty() { 5.0 } else { 3.0 } * k;
        }
        (out.w, out.h) = (wide + 14.0 * k, y);
        return Ok(out);
    }
    let least = |v: f64, m: f64| v.max(m * k);
    let (pw, ph) = (w + 18.0 * k, h + 13.0 * k);
    (out.w, out.h) = match n.shape {
        Shape::Box | Shape::Round => (least(pw, 34.0), least(ph, 24.0)),
        Shape::Pill => (least(w + h * 0.6 + 14.0 * k, 40.0), least(ph, 24.0)),
        Shape::Doubled => (pw + 12.0 * k, least(ph, 24.0)),
        Shape::Cylinder => (least(pw, 40.0), ph + 14.0 * k),
        Shape::Circle | Shape::Ellipse | Shape::Rings => {
            let s = std::f64::consts::SQRT_2;
            if n.shape == Shape::Ellipse {
                (least(w * s + 8.0 * k, 44.0), least(h * s + 8.0 * k, 26.0))
            } else {
                let d = least(w.hypot(h) + 8.0 * k, 26.0) + if n.shape == Shape::Rings { 7.0 * k } else { 0.0 };
                (d, d)
            }
        }
        Shape::Flag => (pw + 10.0 * k, least(ph, 24.0)),
        Shape::Diamond => {
            // The words touch the sides only with some room left.
            let (tw, th) = (w + 8.0 * k, h + 5.0 * k);
            let high = th + (tw * 0.42).clamp(th * 0.8, th * 3.0);
            (tw / (1.0 - th / high), high)
        }
        Shape::Hexagon => (pw + 14.0 * k, least(ph, 24.0)),
        Shape::LeanRight | Shape::LeanLeft => (pw + 18.0 * k, least(ph, 24.0)),
        Shape::Narrow | Shape::Wide => (pw + 24.0 * k, least(ph, 24.0)),
        Shape::Note => (pw + 6.0 * k, least(ph, 22.0)),
        Shape::Cloud => (w * 1.35 + 24.0 * k, h * 1.6 + 26.0 * k),
        Shape::Block => (pw + 8.0 * k, ph + 8.0 * k),
        Shape::Folder => (pw, ph + 9.0 * k),
        Shape::Component => (pw + 16.0 * k, least(ph, 28.0)),
        Shape::Actor => (least(w, 26.0), h + 40.0 * k),
        Shape::Knob => (least(w, 18.0), h + 18.0 * k),
        Shape::Document => (least(pw, 36.0), ph + 8.0 * k),
        Shape::Queue => (pw + 14.0 * k, least(ph, 24.0)),
        Shape::Start => (15.0 * k, 15.0 * k),
        Shape::End => (18.0 * k, 18.0 * k),
        Shape::Dot => (7.0 * k, 7.0 * k),
        Shape::Bar => (64.0 * k, 5.0 * k),
        Shape::Bare => (w + 4.0 * k, h + 4.0 * k),
        Shape::Triangle => ((w + 10.0 * k) * 2.0, (h + 6.0 * k) * 2.0),
    };
    Ok(out)
}
/// Where the words of a shape have their middle.
fn middle(s: Shape, [x, y, w, h]: [f64; 4], words: &Words, k: f64) -> Point {
    let (cx, cy) = (x + w / 2.0, y + h / 2.0);
    match s {
        Shape::Cylinder => (cx, cy + 4.5 * k),
        Shape::Flag => (cx + 4.0 * k, cy),
        Shape::Block => (cx - 4.0 * k, cy + 4.0 * k),
        Shape::Folder => (cx, cy + 4.5 * k),
        Shape::Component => (cx - 5.0 * k, cy),
        Shape::Actor | Shape::Knob => (cx, y + h - words.h / 2.0),
        Shape::Document => (cx, cy - 4.0 * k),
        Shape::Queue => (cx - 4.0 * k, cy),
        Shape::Triangle => (cx, y + h - 3.0 * k - words.h / 2.0),
        Shape::Cloud => (cx, cy + 1.0 * k),
        _ => (cx, cy),
    }
}
/// The outer edge of a shape.
fn edge(s: Shape, [x, y, w, h]: [f64; 4], k: f64) -> Vec<Seg> {
    let (r, b) = (x + w, y + h);
    match s {
        Shape::Box => rounded(x, y, w, h, 6.0 * k),
        Shape::Round => rounded(x, y, w, h, 8.0 * k),
        Shape::Pill => rounded(x, y, w, h, h / 2.0),
        Shape::Circle | Shape::Rings | Shape::Start | Shape::End | Shape::Dot => {
            circle(x + w / 2.0, y + h / 2.0, w / 2.0)
        }
        Shape::Ellipse => crate::builtin::drawing::ellipse(x, y, w, h),
        Shape::Flag => polygon(&[(x, y), (r, y), (r, b), (x, b), (x + 9.0 * k, y + h / 2.0)]),
        Shape::Diamond => polygon(&[(x + w / 2.0, y), (r, y + h / 2.0), (x + w / 2.0, b), (x, y + h / 2.0)]),
        Shape::Hexagon => {
            let d = 9.0 * k;
            polygon(&[
                (x + d, y),
                (r - d, y),
                (r, y + h / 2.0),
                (r - d, b),
                (x + d, b),
                (x, y + h / 2.0),
            ])
        }
        Shape::LeanRight => polygon(&[(x + 11.0 * k, y), (r, y), (r - 11.0 * k, b), (x, b)]),
        Shape::LeanLeft => polygon(&[(x, y), (r - 11.0 * k, y), (r, b), (x + 11.0 * k, b)]),
        Shape::Narrow => polygon(&[(x + 12.0 * k, y), (r - 12.0 * k, y), (r, b), (x, b)]),
        Shape::Wide => polygon(&[(x, y), (r, y), (r - 12.0 * k, b), (x + 12.0 * k, b)]),
        Shape::Triangle => polygon(&[(x + w / 2.0, y), (r, b), (x, b)]),
        Shape::Note => {
            let d = 7.0 * k;
            polygon(&[(x, y), (r - d, y), (r, y + d), (r, b), (x, b)])
        }
        Shape::Cylinder => {
            let d = 5.0 * k;
            let c = d * 0.55;
            vec![
                Seg::M(x, y + d),
                Seg::C(x, y + d - c, x + w * 0.22, y, x + w / 2.0, y),
                Seg::C(r - w * 0.22, y, r, y + d - c, r, y + d),
                Seg::L(r, b - d),
                Seg::C(r, b - d + c, r - w * 0.22, b, x + w / 2.0, b),
                Seg::C(x + w * 0.22, b, x, b - d + c, x, b - d),
                Seg::Z,
            ]
        }
        Shape::Queue => {
            let d = 5.0 * k;
            let c = d * 0.55;
            vec![
                Seg::M(x + d, y),
                Seg::L(r - d, y),
                Seg::C(r - d + c, y, r, y + h * 0.22, r, y + h / 2.0),
                Seg::C(r, b - h * 0.22, r - d + c, b, r - d, b),
                Seg::L(x + d, b),
                Seg::C(x + d - c, b, x, b - h * 0.22, x, y + h / 2.0),
                Seg::C(x, y + h * 0.22, x + d - c, y, x + d, y),
                Seg::Z,
            ]
        }
        Shape::Block => {
            let d = 8.0 * k;
            polygon(&[(x, y + d), (x + d, y), (r, y), (r, b - d), (r - d, b), (x, b)])
        }
        Shape::Folder => {
            let (d, t) = (8.0 * k, (w * 0.4).min(34.0 * k));
            polygon(&[(x, y), (x + t, y), (x + t + 5.0 * k, y + d), (r, y + d), (r, b), (x, b)])
        }
        Shape::Document => {
            let d = 5.0 * k;
            vec![
                Seg::M(x, y),
                Seg::L(r, y),
                Seg::L(r, b - d),
                Seg::C(r - w * 0.2, b - 3.0 * d, x + w * 0.62, b - 2.2 * d, x + w / 2.0, b - d),
                Seg::C(x + w * 0.38, b + 0.2 * d, x + w * 0.2, b + 0.6 * d, x, b - d),
                Seg::Z,
            ]
        }
        Shape::Cloud => {
            // Bumps around an ellipse that holds the words.
            let n = 9;
            let at = |i: usize| {
                let a = i as f64 / n as f64 * std::f64::consts::TAU;
                (x + w / 2.0 + a.cos() * w * 0.42, y + h / 2.0 + a.sin() * h * 0.38)
            };
            let first = at(0);
            let mut v = vec![Seg::M(first.0, first.1)];
            for i in 0..n {
                let (p, q) = (at(i), at(i + 1));
                let m = ((p.0 + q.0) / 2.0 - x - w / 2.0, (p.1 + q.1) / 2.0 - y - h / 2.0);
                let out = |c: Point| (c.0 + m.0 * 0.28, c.1 + m.1 * 0.36);
                let (c, d) = (out(p), out(q));
                v.push(Seg::C(c.0, c.1, d.0, d.1, q.0, q.1));
            }
            v.push(Seg::Z);
            v
        }
        _ => crate::builtin::ink::oblong(x, y, w, h),
    }
}
pub fn outline(b: &mut Board, s: Shape, area @ [x, y, w, h]: [f64; 4], fill: Rgb, line: Stroke, k: f64) {
    let (r, m) = (x + w, x + w / 2.0);
    match s {
        Shape::Bare => return,
        Shape::Start | Shape::Bar | Shape::Dot => {
            let c = line.colour;
            return b.path(edge(s, area, k), Some(c), None);
        }
        Shape::End => {
            let c = line.colour;
            b.path(edge(s, area, k), Some(WHITE), Some(line));
            return b.path(circle(m, y + h / 2.0, w * 0.29), Some(c), None);
        }
        Shape::Knob => return b.path(circle(m, y + 8.0 * k, 7.0 * k), Some(fill), Some(line)),
        Shape::Actor => {
            let l = Stroke { round: true, ..line };
            b.path(circle(m, y + 6.0 * k, 5.0 * k), Some(fill), Some(l.clone()));
            b.rule((m, y + 11.0 * k), (m, y + 24.0 * k), l.clone());
            b.rule((m - 9.0 * k, y + 16.0 * k), (m + 9.0 * k, y + 16.0 * k), l.clone());
            let legs = [
                (m - 8.0 * k, y + 35.0 * k),
                (m, y + 24.0 * k),
                (m + 8.0 * k, y + 35.0 * k),
            ];
            return b.path(open(&legs), None, Some(l));
        }
        _ => {}
    }
    b.path(edge(s, area, k), Some(fill), Some(line.clone()));
    match s {
        Shape::Doubled => {
            for x in [x + 6.0 * k, r - 6.0 * k] {
                b.rule((x, y), (x, y + h), line.clone());
            }
        }
        Shape::Rings => b.path(circle(m, y + h / 2.0, w / 2.0 - 3.5 * k), None, Some(line)),
        Shape::Cylinder => {
            let d = 5.0 * k;
            let c = d * 0.55;
            let lid = vec![
                Seg::M(x, y + d),
                Seg::C(x, y + d + c, x + w * 0.22, y + 2.0 * d, m, y + 2.0 * d),
                Seg::C(r - w * 0.22, y + 2.0 * d, r, y + d + c, r, y + d),
            ];
            b.path(lid, None, Some(line));
        }
        Shape::Queue => {
            let d = 5.0 * k;
            let c = d * 0.55;
            let lid = vec![
                Seg::M(r - d, y),
                Seg::C(r - d - c, y, r - 2.0 * d, y + h * 0.22, r - 2.0 * d, y + h / 2.0),
                Seg::C(r - 2.0 * d, y + h * 0.78, r - d - c, y + h, r - d, y + h),
            ];
            b.path(lid, None, Some(line));
        }
        Shape::Note => {
            let d = 7.0 * k;
            b.path(open(&[(r - d, y), (r - d, y + d), (r, y + d)]), None, Some(line));
        }
        Shape::Block => {
            let d = 8.0 * k;
            b.path(open(&[(x, y + d), (r - d, y + d), (r, y)]), None, Some(line.clone()));
            b.rule((r - d, y + d), (r - d, y + h), line);
        }
        Shape::Folder => {
            let t = (w * 0.4).min(34.0 * k);
            b.rule((x, y + 8.0 * k), (x + t + 5.0 * k, y + 8.0 * k), line);
        }
        Shape::Component => {
            // The small sign in the corner.
            let (bx, by) = (r - 15.0 * k, y + 4.0 * k);
            let thin = Stroke {
                width: line.width * 0.8,
                ..line
            };
            b.rect(
                [bx + 2.0 * k, by, 9.0 * k, 11.0 * k],
                0.0,
                Some(fill),
                Some(thin.clone()),
            );
            for d in [2.0, 6.5] {
                b.rect([bx, by + d * k, 4.5 * k, 2.4 * k], 0.0, Some(fill), Some(thin.clone()));
            }
        }
        _ => {}
    }
}

/// Goes on from the edge of the box around a shape to the shape itself.
fn reach(s: Shape, (x, y): Point, (w, h): Point, end: Point, back: Point, k: f64) -> Point {
    let (dx, dy) = (end.0 - back.0, end.1 - back.1);
    let d = dx.hypot(dy);
    // A stretch without length still leads straight to the box.
    let u = if d > 1e-6 {
        (dx / d, dy / d)
    } else if (end.0 - x).abs() < 0.01 {
        (1.0, 0.0)
    } else if (end.0 - x - w).abs() < 0.01 {
        (-1.0, 0.0)
    } else if (end.1 - y).abs() < 0.01 {
        (0.0, 1.0)
    } else {
        (0.0, -1.0)
    };
    // Words of a figure and signs without an edge are reached at their box.
    let path = match s {
        Shape::Actor | Shape::Knob | Shape::Bare => return end,
        _ => flat(&edge(s, [x, y, w, h], k)),
    };
    let start = (end.0 - u.0, end.1 - u.1);
    let mut best = f64::MAX;
    for p in path.windows(2) {
        let (a, b) = (p[0], p[1]);
        let e = (b.0 - a.0, b.1 - a.1);
        let det = u.0 * e.1 - u.1 * e.0;
        if det.abs() < 1e-9 {
            continue;
        }
        let q = (a.0 - start.0, a.1 - start.1);
        let t = (q.0 * e.1 - q.1 * e.0) / det;
        let v = (q.0 * u.1 - q.1 * u.0) / det;
        if t >= -1e-6 && (-1e-6..=1.000001).contains(&v) {
            best = best.min(t);
        }
    }
    if best <= w.max(h) + 2.0 {
        (start.0 + u.0 * best, start.1 + u.1 * best)
    } else {
        end
    }
}
/// Corners of an outline, with curves in short straight pieces.
pub fn flat(path: &[Seg]) -> Vec<Point> {
    let mut out: Vec<Point> = vec![];
    for s in path {
        match *s {
            Seg::M(x, y) | Seg::L(x, y) => out.push((x, y)),
            Seg::C(a, b, c, d, e, f) => {
                let p = out.last().copied().unwrap_or((a, b));
                for i in 1..=16 {
                    let t = i as f64 / 16.0;
                    let n = 1.0 - t;
                    let mix = |p0: f64, p1: f64, p2: f64, p3: f64| {
                        n * n * n * p0 + 3.0 * n * n * t * p1 + 3.0 * n * t * t * p2 + t * t * t * p3
                    };
                    out.push((mix(p.0, a, c, e), mix(p.1, b, d, f)));
                }
            }
            Seg::Z => {
                if let Some(p) = out.first().copied() {
                    out.push(p);
                }
            }
        }
    }
    out
}

/// How much of a line its sign covers.
fn tip_cut(t: Tip, k: f64) -> f64 {
    match t {
        Tip::Arrow => 6.5 * k,
        Tip::Hollow | Tip::Diamond | Tip::HollowDiamond | Tip::Ring | Tip::Ball | Tip::Square => t.long(k) - 0.5 * k,
        Tip::Half => 9.0 * k,
        _ => 0.0,
    }
}
/// Draws the sign at the end of a line. `u` points towards the end.
pub fn sign(b: &mut Board, t: Tip, end: Point, u: Point, k: f64, line: &Stroke) {
    let at = |back: f64, side: f64| {
        (
            end.0 - u.0 * back * k - u.1 * side * k,
            end.1 - u.1 * back * k + u.0 * side * k,
        )
    };
    let c = line.colour;
    let thin = pen(c, line.width.min(1.2 * k));
    match t {
        Tip::None => {}
        Tip::Arrow => b.path(
            polygon(&[at(0.0, 0.0), at(8.0, 3.4), at(6.5, 0.0), at(8.0, -3.4)]),
            Some(c),
            None,
        ),
        Tip::Open => b.path(open(&[at(7.5, 3.6), at(0.4, 0.0), at(7.5, -3.6)]), None, Some(thin)),
        Tip::Hollow => b.path(
            polygon(&[at(0.4, 0.0), at(11.0, 5.4), at(11.0, -5.4)]),
            Some(WHITE),
            Some(thin),
        ),
        Tip::Diamond | Tip::HollowDiamond => b.path(
            polygon(&[at(0.4, 0.0), at(7.5, 4.2), at(15.0, 0.0), at(7.5, -4.2)]),
            Some(if t == Tip::Diamond { c } else { WHITE }),
            Some(thin),
        ),
        Tip::Ring | Tip::Ball => {
            let m = at(4.0, 0.0);
            b.path(
                circle(m.0, m.1, 3.6 * k),
                Some(if t == Tip::Ball { c } else { WHITE }),
                Some(thin),
            );
        }
        Tip::Square => b.path(
            polygon(&[at(0.4, 3.6), at(0.4, -3.6), at(8.0, -3.6), at(8.0, 3.6)]),
            Some(c),
            None,
        ),
        Tip::Cross => {
            for s in [1.0, -1.0] {
                b.rule(at(2.0, 3.0 * s), at(8.0, -3.0 * s), pen(c, 1.3 * k));
            }
        }
        Tip::One | Tip::ZeroOrOne | Tip::Many | Tip::ZeroOrMany => {
            let many = matches!(t, Tip::Many | Tip::ZeroOrMany);
            if many {
                b.path(
                    open(&[at(0.0, 5.0), at(9.0, 0.0), at(0.0, -5.0)]),
                    None,
                    Some(thin.clone()),
                );
            } else {
                b.rule(at(4.5, 5.0), at(4.5, -5.0), thin.clone());
            }
            match t {
                Tip::One => b.rule(at(8.0, 5.0), at(8.0, -5.0), thin),
                Tip::Many => b.rule(at(12.0, 5.0), at(12.0, -5.0), thin),
                _ => {
                    let m = at(if many { 12.5 } else { 11.0 }, 0.0);
                    b.path(circle(m.0, m.1, 3.4 * k), Some(WHITE), Some(thin));
                }
            }
        }
        Tip::Half => {
            let m = at(0.0, 0.0);
            let a = u.1.atan2(u.0);
            let mut p = vec![];
            crate::markdown::board::turn(
                &mut p,
                m,
                9.0 * k,
                a + std::f64::consts::FRAC_PI_2,
                std::f64::consts::PI,
                true,
            );
            b.path(p, None, Some(thin));
        }
    }
}
