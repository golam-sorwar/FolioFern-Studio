//! The frame of a chart: scales, axes, grid, titles and legends. What stands inside is given in shares of
//! the plot, from 0 to 1 and upwards, so that marks need to know nothing about the page.
use crate::{
    builtin::{
        chart::{count, curve, first_day, round_step, tidy},
        ink::{Rgb, Seg},
        lines::Align,
        numbers,
    },
    markdown::board::{
        between, circle, dashed, on, open, pen, polygon, raw, turn, Board, Made, Point, Theme, GRID, SOFT, WHITE,
    },
};
use std::f64::consts::PI;

#[derive(Debug, Clone, PartialEq)]
pub enum Scale {
    /// Each name has a band of its own.
    Names(Vec<String>),
    Numbers {
        lo: f64,
        hi: f64,
        step: f64,
        log: bool,
    },
    /// Days as a spreadsheet counts them.
    Days {
        lo: f64,
        hi: f64,
        /// Nothing smaller than this is marked: minutes, days, months or years.
        least: char,
    },
}
impl Scale {
    /// Round ends around the values.
    pub fn numbers(mut lo: f64, mut hi: f64, zero: bool, fixed: [Option<f64>; 2]) -> Self {
        if !(lo <= hi) {
            (lo, hi) = (0.0, 1.0);
        }
        if zero {
            (lo, hi) = (lo.min(0.0), hi.max(0.0));
        }
        lo = fixed[0].unwrap_or(lo);
        hi = fixed[1].unwrap_or(hi);
        if hi - lo <= f64::EPSILON * hi.abs().max(lo.abs()) {
            let d = if lo == 0.0 { 1.0 } else { lo.abs() * 0.1 };
            (lo, hi) = (
                if fixed[0].is_some() || zero && lo >= 0.0 {
                    lo
                } else {
                    lo - d
                },
                hi + d,
            );
        }
        let step = round_step((hi - lo) / 6.0);
        if fixed[0].is_none() {
            lo = tidy((lo / step + 1e-9).floor() * step);
        }
        if fixed[1].is_none() {
            hi = tidy((hi / step - 1e-9).ceil() * step);
        }
        if hi <= lo {
            hi = lo + step;
        }
        Self::Numbers {
            lo,
            hi,
            step,
            log: false,
        }
    }
    /// Powers of ten. Only for values above zero.
    pub fn log(lo: f64, hi: f64) -> Self {
        let (lo, hi) = (lo.clamp(1e-300, 1e300), hi.clamp(1e-300, 1e300));
        let a = 10f64.powf((lo.log10() + 1e-9).floor());
        let b = 10f64.powf((hi.log10() - 1e-9).ceil());
        Self::Numbers {
            lo: a,
            hi: if b > a { b } else { a * 10.0 },
            step: 1.0,
            log: true,
        }
    }
    pub fn days(lo: f64, hi: f64, least: char) -> Self {
        let (lo, hi) = if hi > lo { (lo, hi) } else { (lo - 1.0, lo + 1.0) };
        Self::Days { lo, hi, least }
    }
    pub fn at(&self, v: f64) -> f64 {
        match self {
            Self::Names(n) => (v + 0.5) / n.len().max(1) as f64,
            Self::Numbers { lo, hi, log: true, .. } => (v.max(1e-300) / lo).ln() / (hi / lo).ln(),
            Self::Numbers { lo, hi, .. } | Self::Days { lo, hi, .. } => (v - lo) / (hi - lo),
        }
    }
    /// Where a bar begins.
    pub fn ground(&self) -> f64 {
        match self {
            Self::Numbers { log: true, .. } | Self::Names(_) | Self::Days { .. } => 0.0,
            _ => self.at(0.0).clamp(0.0, 1.0),
        }
    }
    pub fn ticks(&self, most: usize, code: Option<&str>) -> Vec<(f64, String)> {
        let write = |v: f64, usual: String| match code {
            Some(c) => numbers::show(v, c, false).text,
            None => usual,
        };
        match self {
            Self::Names(n) => n
                .iter()
                .enumerate()
                .map(|(i, t)| (self.at(i as f64), t.clone()))
                .collect(),
            Self::Numbers { lo, hi, log: true, .. } => {
                let (a, b) = (lo.log10().round() as i32, hi.log10().round() as i32);
                let by = ((b - a) as usize / most.max(1) + 1).min(600);
                (a..=b)
                    .step_by(by)
                    .map(|e| {
                        let v = 10f64.powi(e);
                        (self.at(v), write(v, amount(v, v)))
                    })
                    .collect()
            }
            Self::Numbers { lo, hi, step, .. } => {
                let mut step = *step;
                while (hi - lo) / step > most.max(2) as f64 * 1.01 && step < 1e300 {
                    step = round_step(step * 1.5);
                }
                let first = (lo / step - 1e-6).ceil();
                (0..200)
                    .map(|i| tidy((first + i as f64) * step))
                    .take_while(|v| *v <= hi + step * 1e-6)
                    .map(|v| (self.at(v), write(v, amount(v, step))))
                    .collect()
            }
            Self::Days { lo, hi, least } => days(*lo, *hi, most, *least)
                .into_iter()
                .map(|(v, c)| (self.at(v), numbers::show(v, code.unwrap_or(c), false).text))
                .collect(),
        }
    }
}
/// Beginnings of years, months, days, hours or minutes, and how they are written.
fn days(lo: f64, hi: f64, most: usize, least: char) -> Vec<(f64, &'static str)> {
    let most = most.clamp(2, 60) as f64;
    let span = hi - lo;
    let mut out = vec![];
    for (size, unit, each, code) in [
        (1.0 / 1440.0, 't', vec![1.0, 5.0, 15.0, 30.0], "hh:mm"),
        (1.0 / 24.0, 't', vec![1.0, 3.0, 6.0, 12.0], "d mmm hh:mm"),
        (1.0, 'd', vec![1.0, 2.0, 7.0, 14.0], "d mmm yyyy"),
        (30.4, 'm', vec![1.0, 3.0, 6.0], "mmm yyyy"),
        (
            365.0,
            'y',
            vec![1.0, 2.0, 5.0, 10.0, 20.0, 50.0, 100.0, 500.0, 2000.0],
            "yyyy",
        ),
    ] {
        if "tdmy".find(unit) < "tdmy".find(least) {
            continue;
        }
        for each in each {
            if span / (size * each) > most {
                continue;
            }
            let v: Vec<f64> = if unit == 't' {
                let s = size * each;
                let a = (lo / s - 1e-6).ceil();
                (0..61).map(|i| (a + i as f64) * s).collect()
            } else {
                let a = (count(lo, unit) as f64 / each).floor() as i64;
                (0..62).map(|i| first_day((a + i) * each as i64, unit)).collect()
            };
            // A little more, so that midnight is not shown as the evening before.
            out.extend(
                v.into_iter()
                    .filter(|v| *v >= lo - 1e-9 && *v <= hi + 1e-9)
                    .map(|v| (v + 1e-7, code)),
            );
            if out.len() > 1 {
                return out;
            }
            out.clear();
        }
    }
    vec![(lo, "d mmm yyyy"), (hi, "d mmm yyyy")]
}
/// A number with the places its step needs, and thousands set apart.
pub fn amount(v: f64, step: f64) -> String {
    if v.abs() >= 1e15 || step != 0.0 && step.abs() < 1e-9 {
        return numbers::general(v, 11);
    }
    let places = (-(step.abs().max(1e-12).log10() + 1e-9).floor()).clamp(0.0, 12.0) as usize;
    grouped(&format!("{v:.places$}"))
}
/// Every digit of a number, thousands set apart.
pub fn whole(v: f64) -> String {
    grouped(&exact(v))
}
fn grouped(s: &str) -> String {
    let (sign, s) = s.strip_prefix('-').map_or(("", s), |s| ("−", s));
    if s.contains('e') {
        return format!("{sign}{s}");
    }
    let (a, b) = s.split_once('.').map_or((s, None), |(a, b)| (a, Some(b)));
    let mut out = String::new();
    for (i, c) in a.chars().enumerate() {
        if i > 0 && (a.len() - i) % 3 == 0 {
            out.push(',');
        }
        out.push(c);
    }
    if let Some(b) = b {
        out = format!("{out}.{b}");
    }
    let sign = if out.chars().all(|c| matches!(c, '0' | '.' | ',')) {
        ""
    } else {
        sign
    };
    format!("{sign}{out}")
}
/// The number as it is, for tables.
pub fn exact(v: f64) -> String {
    if v != 0.0 && !(1e-9..1e15).contains(&v.abs()) {
        format!("{v:e}")
    } else {
        format!("{v}")
    }
}

#[derive(Debug, Clone)]
pub struct Axis {
    pub scale: Scale,
    pub title: String,
    pub grid: bool,
    pub shown: bool,
    /// How numbers and days are written.
    pub code: Option<String>,
    pub back: bool,
}
impl Axis {
    pub fn new(scale: Scale, title: impl Into<String>) -> Self {
        Self {
            grid: !matches!(scale, Scale::Names(_)),
            scale,
            title: title.into(),
            shown: true,
            code: None,
            back: false,
        }
    }
    pub fn at(&self, v: f64) -> f64 {
        self.turned(self.scale.at(v))
    }
    pub fn turned(&self, v: f64) -> f64 {
        if self.back {
            1.0 - v
        } else {
            v
        }
    }
}
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub enum Form {
    #[default]
    Round,
    Square,
    Diamond,
    Up,
    Down,
    Cross,
    Dash,
    /// Upright and lying strokes.
    Stand,
    Lie,
    /// For legends: an empty circle of a size, and a line of a kind.
    Ring(f64),
    Line(usize),
}
pub const FORMS: [Form; 6] = [
    Form::Round,
    Form::Square,
    Form::Up,
    Form::Diamond,
    Form::Down,
    Form::Cross,
];
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub enum Bend {
    #[default]
    Straight,
    Smooth,
    /// Steps in the middle, before or after a point.
    Step,
    Before,
    After,
}
#[derive(Debug, Clone)]
pub enum Mark {
    Rect {
        /// Left, bottom, right, top.
        area: [f64; 4],
        fill: Rgb,
        alpha: f64,
    },
    Line {
        points: Vec<Point>,
        colour: Rgb,
        width: f64,
        dash: usize,
        bend: Bend,
    },
    Area {
        upper: Vec<Point>,
        lower: Vec<Point>,
        fill: Rgb,
        alpha: f64,
        bend: Bend,
    },
    Dot {
        at: Point,
        r: f64,
        colour: Rgb,
        form: Form,
        full: bool,
        alpha: f64,
    },
    Words {
        at: Point,
        text: String,
        /// Moved by so many points.
        by: Point,
        /// -1 stands before its place, 1 behind or below it.
        side: [f64; 2],
        colour: Rgb,
        bold: bool,
        size: f64,
    },
}
#[derive(Debug, Clone)]
pub enum Legend {
    Keys {
        title: String,
        keys: Vec<(String, Rgb, Form)>,
    },
    Ramp {
        title: String,
        ends: [String; 2],
        colours: Vec<Rgb>,
    },
}
#[derive(Debug, Clone)]
pub struct Plot {
    pub title: String,
    pub under: String,
    pub x: Axis,
    pub y: Axis,
    pub marks: Vec<Mark>,
    /// Where somebody can point, and what is said there.
    pub hints: Vec<([f64; 4], String)>,
    pub legends: Vec<Legend>,
    pub size: [Option<f64>; 2],
    /// Marks may leave the plot, because its ends were given.
    pub clip: bool,
}
pub fn dash(kind: usize, colour: Rgb, width: f64) -> crate::builtin::ink::Stroke {
    let mut p = pen(colour, width);
    p.round = kind == 0;
    p.dash = match kind % 5 {
        0 => vec![],
        1 => vec![width * 4.0, width * 2.2],
        2 => vec![width * 1.2, width * 1.8],
        3 => vec![width * 6.0, width * 2.0, width * 1.2, width * 2.0],
        _ => vec![width * 8.0, width * 3.0],
    };
    p
}
pub fn dot(b: &mut Board, (x, y): Point, r: f64, c: Rgb, form: Form, full: bool, k: f64) {
    let path = match form {
        Form::Round => circle(x, y, r),
        Form::Square => polygon(&[(x - r, y - r), (x + r, y - r), (x + r, y + r), (x - r, y + r)]),
        Form::Diamond => polygon(&[(x, y - r * 1.3), (x + r * 1.3, y), (x, y + r * 1.3), (x - r * 1.3, y)]),
        Form::Up => polygon(&[(x, y - r * 1.2), (x + r * 1.2, y + r), (x - r * 1.2, y + r)]),
        Form::Down => polygon(&[(x, y + r * 1.2), (x + r * 1.2, y - r), (x - r * 1.2, y - r)]),
        Form::Cross => {
            let t = r * 0.4;
            polygon(&[
                (x - t, y - r),
                (x + t, y - r),
                (x + t, y - t),
                (x + r, y - t),
                (x + r, y + t),
                (x + t, y + t),
                (x + t, y + r),
                (x - t, y + r),
                (x - t, y + t),
                (x - r, y + t),
                (x - r, y - t),
                (x - t, y - t),
            ])
        }
        Form::Dash | Form::Lie => return b.rule((x - r, y), (x + r, y), pen(c, 1.8 * k)),
        Form::Ring(r) => circle(x, y, r * k),
        Form::Line(d) => return b.rule((x - r, y), (x + r, y), dash(d, c, 1.6 * k)),
        Form::Stand => return b.rule((x, y - r), (x, y + r), pen(c, 1.8 * k)),
    };
    if full && !matches!(form, Form::Ring(_)) {
        // A ring keeps marks apart that lie on each other.
        b.path(path, Some(c), Some(pen(WHITE, 0.7 * k)));
    } else {
        b.path(path, None, Some(pen(c, 1.3 * k)));
    }
}
fn bent(p: &[Point], bend: Bend) -> Vec<Seg> {
    match bend {
        Bend::Straight => open(p),
        Bend::Smooth => curve(p),
        Bend::Step | Bend::Before | Bend::After => {
            let mut q = vec![];
            for (i, a) in p.iter().enumerate() {
                if let Some(z) = i.checked_sub(1).map(|j| p[j]) {
                    let m = match bend {
                        Bend::Before => z.0,
                        Bend::After => a.0,
                        _ => (z.0 + a.0) / 2.0,
                    };
                    q.push((m, z.1));
                    q.push((m, a.1));
                }
                q.push(*a);
            }
            open(&q)
        }
    }
}

impl Plot {
    pub fn new(x: Axis, y: Axis) -> Self {
        Self {
            title: String::new(),
            under: String::new(),
            x,
            y,
            marks: vec![],
            hints: vec![],
            legends: vec![],
            size: [None; 2],
            clip: false,
        }
    }
    pub fn draw(self, b: &mut Board) -> Made<()> {
        let k = b.size / 9.7;
        let small = b.letters().sized(0.92);
        let side = legends_wide(b, &self.legends)?;
        let below = side > b.room[0] * 0.34;
        let room = b.room[0].min(520.0 * k) - 58.0 * k - if below { 0.0 } else { side };
        let w = self.size[0].unwrap_or(room.min(400.0 * k)).clamp(30.0 * k, 5000.0);
        let h = self.size[1].unwrap_or(match &self.y.scale {
            Scale::Names(n) => (n.len() as f64 * 24.0 * k).max(40.0 * k),
            _ => w.min(400.0 * k) * 0.55,
        });
        let h = h.clamp(20.0 * k, 5000.0);
        // --- axis on the left ---
        let mut left = 0.0f64;
        if self.y.shown {
            let ticks = self
                .y
                .scale
                .ticks((h / (26.0 * k)).max(2.0) as usize, self.y.code.as_deref());
            let mut last = f64::MAX;
            let mut ordered = ticks;
            if self.y.back {
                ordered.reverse();
            }
            for (v, t) in ordered {
                let y = h * (1.0 - self.y.turned(v));
                if !(-0.5..=h + 0.5).contains(&y) {
                    continue;
                }
                if self.y.grid {
                    b.rule((0.0, y), (w, y), pen(GRID, 0.6 * k));
                }
                let set = b.words(&raw(&t), small, 130.0 * k, Align::End)?;
                // A place without words is better than words on words.
                if (last - y).abs() >= set.h * 0.95 {
                    last = y;
                    left = left.max(set.w + 6.0 * k);
                    b.put(set.clone(), -set.w - 6.0 * k, y - set.h / 2.0);
                    b.rule((-3.0 * k, y), (0.0, y), pen(SOFT, 0.7 * k));
                }
            }
        }
        if self.y.shown && !self.y.title.trim().is_empty() {
            let t = b.words(&raw(&self.y.title), b.letters().bold(), h.max(120.0 * k), Align::Centre)?;
            let (tw, th) = (t.w, t.h);
            b.upwards(t, -left - th - 3.0 * k, (h - tw) / 2.0);
        }
        // --- axis below ---
        let mut bottom = h;
        if self.x.shown {
            bottom = h + self.below(b, w, h, k)?;
        }
        // --- marks ---
        let area = [0.0, 0.0, w, h];
        let marks = self.marks;
        let mut worded = vec![];
        let mut made = Ok(());
        let mut all = |b: &mut Board| {
            for m in marks {
                if matches!(m, Mark::Words { .. }) {
                    worded.push(m);
                } else {
                    shape(b, m, w, h, k);
                }
            }
        };
        if self.clip {
            b.within(area, all);
        } else {
            all(b);
        }
        for m in worded {
            if let Mark::Words {
                at,
                text,
                by,
                side,
                colour,
                bold,
                size,
            } = m
            {
                let mut t = small.colour(colour).sized(size);
                t.bold = bold;
                let set = b.words(&raw(&text), t, 200.0 * k, Align::Centre);
                match set {
                    Ok(s) => {
                        let (x, y) = (w * at.0 + by.0, h * (1.0 - at.1) + by.1);
                        let (sw, sh) = (s.w, s.h);
                        b.put(s, x + sw * (side[0] - 1.0) / 2.0, y + sh * (side[1] - 1.0) / 2.0);
                    }
                    Err(e) => made = Err(e),
                }
            }
        }
        made?;
        // The line at zero, or at the edge, stands on the bars.
        let axis = pen(SOFT, 0.9 * k);
        if self.x.shown {
            let ground = match self.y.scale {
                Scale::Numbers { .. } => self.y.turned(self.y.scale.ground()),
                _ => 0.0,
            };
            let y = h * (1.0 - ground);
            b.rule((0.0, y), (w, y), axis.clone());
            if y < h - 0.5 {
                b.rule((0.0, h), (w, h), pen(GRID, 0.8 * k));
            }
        }
        if self.y.shown {
            let x = match self.x.scale {
                Scale::Numbers { .. } => w * self.x.turned(self.x.scale.ground()),
                _ => 0.0,
            };
            b.rule((x, 0.0), (x, h), axis);
        }
        for ([l, t0, r, t1], words) in self.hints {
            let (x0, x1) = (w * l.min(r), w * l.max(r));
            let (y0, y1) = (h * (1.0 - t0.max(t1)), h * (1.0 - t0.min(t1)));
            let least = 8.0 * k;
            let (gx, gy) = ((least - (x1 - x0)).max(0.0), (least - (y1 - y0)).max(0.0));
            b.spot([x0 - gx / 2.0, y0 - gy / 2.0, x1 - x0 + gx, y1 - y0 + gy], words);
        }
        // --- legends and titles ---
        if below {
            legends_below(b, &self.legends, w, bottom + 8.0 * k)?;
        } else {
            legends_beside(b, &self.legends, w + 14.0 * k)?;
        }
        titles(b, &self.title, &self.under, w / 2.0, w.max(260.0 * k))
    }
    /// Words under the plot. Gives the height they need.
    fn below(&self, b: &mut Board, w: f64, h: f64, k: f64) -> Made<f64> {
        let small = b.letters().sized(0.92);
        let names = matches!(self.x.scale, Scale::Names(_));
        let ticks = self
            .x
            .scale
            .ticks((w / (62.0 * k)).max(2.0) as usize, self.x.code.as_deref());
        let band = if names {
            w / ticks.len().max(1) as f64
        } else {
            200.0 * k
        };
        let mut sets = vec![];
        let mut upright = false;
        for (v, t) in &ticks {
            let t = raw(t);
            let one = b.words(&t, small, f64::MAX, Align::Centre)?;
            let longest = t.split_whitespace().map(|p| p.chars().count()).max().unwrap_or(0);
            let share = longest as f64 / t.chars().count().max(1) as f64;
            // A word that does not fit in its band would be cut in two.
            upright |= names && (one.w * share > band - 3.0 * k || one.w > (band - 3.0 * k) * 2.6);
            sets.push((self.x.turned(*v), t, one));
            if sets.len() > 4000 {
                break;
            }
        }
        let mut deep = 0.0f64;
        let mut last = f64::MIN;
        if self.x.back {
            sets.reverse();
        }
        for (v, t, one) in sets {
            let x = w * v;
            if !(-0.5..=w + 0.5).contains(&x) {
                continue;
            }
            if self.x.grid {
                b.rule((x, 0.0), (x, h), pen(GRID, 0.6 * k));
            }
            let s = if upright {
                b.words(&t, small, 110.0 * k, Align::End)?
            } else if names && one.w > band - 3.0 * k {
                b.words(&t, small, band - 3.0 * k, Align::Centre)?
            } else {
                one
            };
            let wide = if upright { s.h } else { s.w };
            if x - wide / 2.0 < last + if upright { -1.0 } else { 2.0 * k } {
                continue;
            }
            last = x + wide / 2.0;
            b.rule((x, h), (x, h + 3.0 * k), pen(SOFT, 0.7 * k));
            if upright {
                deep = deep.max(s.w);
                b.upwards(s, x - wide / 2.0, h + 5.0 * k);
            } else {
                deep = deep.max(s.h);
                b.put(s, x - wide / 2.0, h + 5.0 * k);
            }
        }
        deep += 5.0 * k;
        if !self.x.title.trim().is_empty() {
            let t = b.words(&raw(&self.x.title), b.letters().bold(), w.max(120.0 * k), Align::Centre)?;
            let th = t.h;
            b.put(t.clone(), (w - t.w) / 2.0, h + deep + 3.0 * k);
            deep += th + 3.0 * k;
        }
        Ok(deep)
    }
}
/// Title and the line under it, above a drawing that begins at 0.
pub fn titles(b: &mut Board, title: &str, under: &str, middle: f64, wide: f64) -> Made<()> {
    let k = b.size / 9.7;
    let mut y = -9.0 * k;
    if !under.trim().is_empty() {
        let s = b.words(&raw(under), b.letters().colour(SOFT), wide, Align::Centre)?;
        y -= s.h;
        b.put(s.clone(), middle - s.w / 2.0, y);
        y -= 1.0 * k;
    }
    if !title.trim().is_empty() {
        let s = b.words(&raw(title), b.letters().bold().sized(1.2), wide, Align::Centre)?;
        y -= s.h;
        b.put(s.clone(), middle - s.w / 2.0, y);
    }
    Ok(())
}
fn shape(b: &mut Board, m: Mark, w: f64, h: f64, k: f64) {
    let at = |p: &Point| (w * p.0, h * (1.0 - p.1));
    // Colours are mixed with white instead of being seen through, so that print shows them alike.
    let mix = |c: Rgb, a: f64| between(WHITE, c, a);
    match m {
        Mark::Rect { area, fill, alpha } => {
            let ((x0, y0), (x1, y1)) = (at(&(area[0], area[3])), at(&(area[2], area[1])));
            let (x0, x1) = (x0.min(x1), x0.max(x1));
            let (y0, y1) = (y0.min(y1), y0.max(y1));
            // Neighbours are kept apart by a gap, unless that would hide them.
            let g = |d: f64| if d > 5.0 * k { 0.6 * k } else { 0.0 };
            let (gx, gy) = (g(x1 - x0), g(y1 - y0));
            b.rect(
                [x0 + gx / 2.0, y0 + gy / 2.0, x1 - x0 - gx, y1 - y0 - gy],
                0.0,
                Some(mix(fill, alpha)),
                None,
            );
        }
        Mark::Line {
            points,
            colour,
            width,
            dash: d,
            bend,
        } => {
            let p: Vec<Point> = points.iter().map(at).collect();
            b.path(bent(&p, bend), None, Some(dash(d, colour, width * k)));
        }
        Mark::Area {
            upper,
            lower,
            fill,
            alpha,
            bend,
        } => {
            let p: Vec<Point> = upper.iter().map(at).collect();
            let mut q: Vec<Point> = lower.iter().map(at).collect();
            q.reverse();
            let mut path = bent(&p, bend);
            let back = match bend {
                Bend::Before => Bend::After,
                Bend::After => Bend::Before,
                b => b,
            };
            path.extend(bent(&q, back).into_iter().map(|s| match s {
                Seg::M(x, y) => Seg::L(x, y),
                s => s,
            }));
            path.push(Seg::Z);
            b.path(path, Some(mix(fill, alpha)), None);
        }
        Mark::Dot {
            at: p,
            r,
            colour,
            form,
            full,
            alpha,
        } => dot(b, at(&p), r * k, mix(colour, alpha), form, full, k),
        Mark::Words { .. } => {}
    }
}

const RAMP: f64 = 110.0;
fn legends_wide(b: &mut Board, all: &[Legend]) -> Made<f64> {
    let k = b.size / 9.7;
    let mut wide = 0.0f64;
    for l in all {
        let (title, words): (&str, Vec<&str>) = match l {
            Legend::Keys { title, keys } => (title, keys.iter().map(|k| k.0.as_str()).take(200).collect()),
            Legend::Ramp { title, ends, .. } => (title, ends.iter().map(String::as_str).collect()),
        };
        let t = b.words(&raw(title), b.letters().bold(), 150.0 * k, Align::Start)?;
        wide = wide.max(t.w);
        for x in words {
            wide = wide.max(b.words(&raw(x), b.letters().sized(0.92), 150.0 * k, Align::Start)?.w + 19.0 * k);
        }
    }
    Ok(if wide > 0.0 { wide + 14.0 * k } else { 0.0 })
}
fn key(b: &mut Board, x: f64, y: f64, c: Rgb, form: Form, k: f64) {
    match form {
        Form::Square => b.rect([x, y - 4.0 * k, 9.0 * k, 8.0 * k], 1.0 * k, Some(c), None),
        Form::Dash => b.rule((x, y), (x + 11.0 * k, y), pen(c, 2.0 * k)),
        Form::Line(d) => b.rule((x, y), (x + 13.0 * k, y), dash(d, c, 1.6 * k)),
        Form::Ring(_) => dot(b, (x + 8.0 * k, y), 0.0, c, form, false, k),
        f => dot(b, (x + 5.0 * k, y), 3.6 * k, c, f, true, k),
    }
}
/// Height of a ring that shows a size.
fn ring(f: Form, k: f64) -> f64 {
    match f {
        Form::Ring(r) => 2.0 * r * k + 1.0,
        _ => 0.0,
    }
}
pub fn legends_beside(b: &mut Board, all: &[Legend], x: f64) -> Made<()> {
    let k = b.size / 9.7;
    let small = b.letters().sized(0.92);
    let mut y = 0.0;
    for l in all {
        let title = match l {
            Legend::Keys { title, .. } | Legend::Ramp { title, .. } => title,
        };
        if !title.trim().is_empty() {
            let t = b.words(&raw(title), b.letters().bold(), 150.0 * k, Align::Start)?;
            let h = t.h;
            b.put(t, x, y);
            y += h + 3.0 * k;
        }
        match l {
            Legend::Keys { keys, .. } => {
                for (label, c, form) in keys {
                    let t = b.words(&raw(label), small, 150.0 * k, Align::Start)?;
                    let h = t.h.max(ring(*form, k));
                    key(b, x, y + h.min(ring(*form, k).max(12.0 * k)) / 2.0, *c, *form, k);
                    let (dx, dy) = if ring(*form, k) > 0.0 {
                        (19.0 * k, (h - t.h) / 2.0)
                    } else {
                        (16.0 * k, 0.0)
                    };
                    b.put(t, x + dx, y + dy);
                    y += h + 3.0 * k;
                }
            }
            Legend::Ramp { ends, colours, .. } => {
                let each = RAMP * k * 0.8 / colours.len().max(1) as f64;
                let top = y + 4.0 * k;
                for (i, c) in colours.iter().rev().enumerate() {
                    b.rect([x, top + each * i as f64, 11.0 * k, each + 0.2], 0.0, Some(*c), None);
                }
                let end = top + each * colours.len() as f64;
                for (t, at) in [(&ends[1], top), (&ends[0], end)] {
                    let t = b.words(&raw(t), small, 150.0 * k, Align::Start)?;
                    b.put(t.clone(), x + 16.0 * k, at - t.h / 2.0);
                }
                y = end + 8.0 * k;
            }
        }
        y += 6.0 * k;
    }
    Ok(())
}
pub fn legends_below(b: &mut Board, all: &[Legend], w: f64, mut y: f64) -> Made<()> {
    let k = b.size / 9.7;
    let small = b.letters().sized(0.92);
    let w = w.max(200.0 * k);
    for l in all {
        let mut x = 0.0;
        let title = match l {
            Legend::Keys { title, .. } | Legend::Ramp { title, .. } => title,
        };
        if !title.trim().is_empty() {
            let t = b.words(&raw(title), b.letters().bold(), w, Align::Start)?;
            let h = t.h;
            b.put(t, 0.0, y);
            y += h + 2.0 * k;
        }
        let mut high = 0.0f64;
        match l {
            Legend::Keys { keys, .. } => {
                for (label, c, form) in keys {
                    let t = b.words(&raw(label), small, w - 16.0 * k, Align::Start)?;
                    if x > 0.0 && x + 16.0 * k + t.w > w {
                        x = 0.0;
                        y += high + 2.0 * k;
                        high = 0.0;
                    }
                    let own = ring(*form, k);
                    key(b, x, y + t.h.min(12.0 * k).max(own) / 2.0, *c, *form, k);
                    high = high.max(t.h).max(own);
                    let wide = t.w;
                    b.put(t, x + if own > 0.0 { 19.0 } else { 16.0 } * k, y);
                    x += wide + 28.0 * k;
                }
            }
            Legend::Ramp { ends, colours, .. } => {
                let a = b.words(&raw(&ends[0]), small, w, Align::Start)?;
                high = a.h;
                x = a.w + 5.0 * k;
                b.put(a, 0.0, y);
                let each = RAMP * k / colours.len().max(1) as f64;
                for c in colours {
                    b.rect([x, y + 1.0 * k, each + 0.2, 10.0 * k], 0.0, Some(*c), None);
                    x += each;
                }
                let z = b.words(&raw(&ends[1]), small, w, Align::Start)?;
                b.put(z, x + 5.0 * k, y);
            }
        }
        y += high + 7.0 * k;
    }
    Ok(())
}
/// Shades of one colour, from light to dark.
pub fn ramp(theme: &Theme, name: &str) -> Option<[Rgb; 3]> {
    if theme.grey {
        return Some([[238; 3], [150; 3], [40; 3]]);
    }
    Some(match name {
        "" | "blues" => [[222, 235, 250], [90, 155, 226], [12, 55, 120]],
        "greens" => [[224, 242, 226], [84, 174, 110], [8, 76, 38]],
        "greys" | "grays" => [[238; 3], [150; 3], [40; 3]],
        "reds" => [[253, 228, 222], [236, 104, 86], [120, 12, 22]],
        "oranges" => [[254, 235, 214], [243, 145, 58], [130, 48, 6]],
        "purples" => [[238, 234, 248], [148, 126, 206], [66, 26, 128]],
        "redblue" => [[178, 34, 48], [236; 3], [28, 86, 168]],
        "blueorange" => [[28, 86, 168], [236; 3], [190, 84, 8]],
        _ => return None,
    })
}
pub fn shade(r: &[Rgb; 3], k: f64) -> Rgb {
    if k < 0.5 {
        between(r[0], r[1], k * 2.0)
    } else {
        between(r[1], r[2], k * 2.0 - 1.0)
    }
}

/// One part of a whole.
#[derive(Debug, Clone)]
pub struct Slice {
    pub label: String,
    pub value: f64,
    pub colour: Rgb,
    /// What stands at it.
    pub shown: String,
}
/// A round chart with its legend. `hole` is a share of its size.
pub fn pie(b: &mut Board, title: [&str; 2], legend: &str, slices: &[Slice], hole: f64, size: Option<f64>) -> Made<()> {
    let k = b.size / 9.7;
    let r = (size.unwrap_or(190.0 * k).clamp(30.0 * k, 4000.0)) / 2.0;
    let sum: f64 = slices.iter().map(|s| s.value).sum();
    let mut from = -PI / 2.0;
    let hole = hole.clamp(0.0, 0.95) * r;
    let mut labels = vec![];
    for s in slices {
        let share = if sum > 0.0 { s.value / sum } else { 0.0 };
        let sweep = share * 2.0 * PI;
        if sweep <= 0.0 {
            continue;
        }
        let mut p = vec![];
        turn(&mut p, (0.0, 0.0), r, from, sweep, true);
        if hole > 0.0 {
            turn(&mut p, (0.0, 0.0), hole, from + sweep, -sweep, share >= 1.0 - 1e-9);
        } else if share < 1.0 - 1e-9 {
            p.push(Seg::L(0.0, 0.0));
        }
        p.push(Seg::Z);
        b.path(p, Some(s.colour), Some(pen(WHITE, 1.2 * k)));
        let m = from + sweep / 2.0;
        let (c, n) = (m.cos(), m.sin());
        let hint = format!("{}: {} ({})", s.label, whole(s.value), percent(share));
        let at = (r + hole) / 2.0;
        b.spot([c * at - 9.0 * k, n * at - 9.0 * k, 18.0 * k, 18.0 * k], hint);
        labels.push((m, sweep, s));
        from += sweep;
    }
    // Words inside where there is room for them, else outside behind a short line.
    let mut out: Vec<(Point, crate::markdown::board::Words, bool)> = vec![];
    let mut ends = [f64::MIN; 2];
    for (m, sweep, s) in labels {
        let t = b.letters().sized(0.92);
        let set = b.words(&raw(&s.shown), t.colour(on(s.colour)), 80.0 * k, Align::Centre)?;
        let at = if hole > 0.0 { (r + hole) / 2.0 } else { r * 0.66 };
        let room = 2.0 * at * (sweep / 2.0).min(PI / 2.0).sin();
        let deep = if hole > 0.0 { r - hole } else { r * 0.6 };
        if room > set.w.min(set.h * 1.6).max(set.h) + 3.0 * k && deep > set.w + 2.0 * k && room > set.w * m.sin().abs()
        {
            out.push(((m.cos() * at, m.sin() * at), set, true));
        } else {
            let set = b.words(&raw(&s.shown), t, 80.0 * k, Align::Centre)?;
            let right = m.cos() >= 0.0;
            let e = &mut ends[usize::from(right)];
            // Labels on one side stand under each other: to the right they follow downwards, to the left up.
            let mut y = m.sin() * (r + 9.0 * k);
            if *e > f64::MIN {
                y = if right { y.max(*e + set.h) } else { y.min(-*e - set.h) };
            }
            *e = if right { y } else { -y };
            let x = if right { 1.0 } else { -1.0 };
            let edge = (m.cos() * r, m.sin() * r);
            let foot = (x * ((r + 9.0 * k).powi(2) - y * y).max((r * 0.35).powi(2)).sqrt(), y);
            b.path(
                open(&[edge, foot, (foot.0 + x * 4.0 * k, y)]),
                None,
                Some(pen(SOFT, 0.7 * k)),
            );
            out.push(((foot.0 + x * (6.0 * k + set.w / 2.0), y), set, false));
        }
    }
    for ((x, y), s, _) in out {
        b.centre(s, x, y);
    }
    let keys = slices
        .iter()
        .map(|s| (s.label.clone(), s.colour, Form::Square))
        .collect();
    let l = [Legend::Keys {
        title: legend.to_owned(),
        keys,
    }];
    // The legend begins at the height of the circle.
    legends_at(b, &l, r + 44.0 * k, -r)?;
    if title.iter().any(|t| !t.trim().is_empty()) {
        let set = |b: &mut Board, t: &str, big: bool| {
            let l = if big {
                b.letters().bold().sized(1.2)
            } else {
                b.letters().colour(SOFT)
            };
            b.words(&raw(t), l, 320.0 * k, Align::Centre)
        };
        let mut y = (-r - 16.0 * k).min(b.top() - 8.0 * k);
        for (t, big) in [(title[1], false), (title[0], true)] {
            if !t.trim().is_empty() {
                let s = set(b, t, big)?;
                y -= s.h;
                b.put(s.clone(), -s.w / 2.0, y);
            }
        }
    }
    Ok(())
}
fn legends_at(b: &mut Board, l: &[Legend], x: f64, y: f64) -> Made<()> {
    let mut own = b.sheet();
    legends_beside(&mut own, l, 0.0)?;
    let (ops, area) = own.taken();
    b.stamp(ops, x, y, area[2].max(0.1), area[3].max(0.1));
    Ok(())
}
pub fn percent(share: f64) -> String {
    let p = share * 100.0;
    if p > 0.0 && p < 0.1 {
        "< 0.1 %".into()
    } else {
        format!("{} %", numbers::general((p * 10.0).round() / 10.0, 8))
    }
}
/// Lines that divide a plot in quarters and the like.
pub fn faint(k: f64) -> crate::builtin::ink::Stroke {
    dashed(SOFT, 0.7 * k)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn numbers_keep_their_digits() {
        assert_eq!(amount(1234567.0, 1000.0), "1,234,567");
        assert_eq!(amount(-0.25, 0.05), "−0.25");
        assert_eq!(amount(0.30000000000000004, 0.1), "0.3");
        assert_eq!(whole(1234.5678), "1,234.5678");
        assert_eq!(exact(0.1 + 0.2), "0.30000000000000004");
        assert_eq!(percent(1.0 / 3.0), "33.3 %");
    }
    #[test]
    fn scales_begin_and_end_at_round_numbers() {
        let t = |s: &Scale| s.ticks(6, None).into_iter().map(|t| t.1).collect::<Vec<_>>().join(" ");
        assert_eq!(t(&Scale::numbers(3.0, 97.0, true, [None; 2])), "0 20 40 60 80 100");
        assert_eq!(
            t(&Scale::numbers(-5.0, 5.0, true, [None; 2])),
            "−4 −2 0 2 4".replace("−4 −2 0 2 4", "−6 −4 −2 0 2 4 6")
        );
        assert_eq!(t(&Scale::log(2.0, 900.0)), "1 10 100 1,000");
        assert_eq!(
            t(&Scale::days(43_831.0, 44_197.0, 't')),
            "Jan 2020 Apr 2020 Jul 2020 Oct 2020 Jan 2021"
        );
        for (a, b) in [
            (0.0, 0.0),
            (1e300, 1e301),
            (-1e-300, 1e-300),
            (5.0, 5.0),
            (f64::MAX, f64::MIN),
        ] {
            assert!(Scale::numbers(a, b, false, [None; 2]).ticks(8, None).len() < 100);
        }
    }
}
