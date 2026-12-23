//! Messages between participants, one below the other.
use super::{
    graph::{sign, Tip},
    mermaid::{label, Script},
};
use crate::{
    builtin::{
        ink::{Rgb, Seg},
        lines::Align,
    },
    markdown::board::{
        between, circle, colour, dashed, on, open, pen, plain, polygon, trouble, Board, Made, Words, WHITE,
    },
};
use std::collections::HashMap;

const MOST: usize = 4000;
const MOST_ACTORS: usize = 200;

#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub enum Role {
    #[default]
    Box,
    Person,
    Boundary,
    Control,
    Entity,
    Database,
    Queue,
}
#[derive(Debug, Clone, Default)]
pub struct Actor {
    pub label: String,
    pub role: Role,
    pub group: Option<usize>,
    pub fill: Option<Rgb>,
}
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Side {
    Left,
    Right,
    Over,
}
#[derive(Debug, Clone)]
pub enum Event {
    Message {
        /// Nothing for the edge of the drawing.
        from: Option<usize>,
        to: Option<usize>,
        text: String,
        dashed: bool,
        tips: [Tip; 2],
        colour: Option<Rgb>,
    },
    Note {
        side: Side,
        from: usize,
        to: usize,
        text: String,
    },
    Wake(usize),
    Sleep(usize),
    /// A frame with its kind and condition.
    Open {
        kind: String,
        text: String,
        fill: Option<Rgb>,
    },
    Else(String),
    Close,
    Divider(String),
    Space(f64),
    Birth(usize),
    Death(usize),
    /// Counts messages from a number in steps, or stops.
    Count(Option<(f64, f64)>),
}
#[derive(Debug, Clone, Default)]
pub struct Sequence {
    pub title: String,
    pub actors: Vec<Actor>,
    pub groups: Vec<(String, Option<Rgb>)>,
    pub events: Vec<Event>,
    /// Participants are written again at the end.
    pub feet: bool,
}

impl Sequence {
    pub fn draw(&self, b: &mut Board) -> Made<()> {
        let k = b.size / 9.7;
        let n = self.actors.len();
        if n == 0 {
            return Err(trouble(0, 0, "there are no participants"));
        }
        if n > MOST_ACTORS || self.events.len() > MOST {
            return Err(trouble(
                0,
                0,
                format!("more than {MOST_ACTORS} participants or {MOST} steps are not drawn"),
            ));
        }
        let most = 21.0 * b.size;
        // --- words ---
        let mut heads: Vec<Words> = vec![];
        for a in &self.actors {
            let fill = if a.role == Role::Box {
                a.fill.unwrap_or(b.theme.fill)
            } else {
                WHITE
            };
            let t = b.letters().colour(on(fill));
            heads.push(b.words(&a.label, t, 12.0 * b.size, Align::Centre)?);
        }
        let small = b.letters().sized(0.94);
        let mut texts: Vec<Option<Words>> = vec![];
        let mut count: Option<(f64, f64)> = None;
        for e in &self.events {
            texts.push(match e {
                Event::Message { text, .. } => {
                    let text = match &mut count {
                        Some((at, step)) => {
                            let t = format!("<b>{}</b>  {text}", (*at * 1000.0).round() / 1000.0);
                            *at += *step;
                            t
                        }
                        None => text.clone(),
                    };
                    (!text.trim().is_empty())
                        .then(|| b.words(&text, small, most, Align::Centre))
                        .transpose()?
                }
                Event::Note { text, .. } => {
                    Some(b.words(text, small.colour(on(b.theme.note)), most * 0.8, Align::Centre)?)
                }
                Event::Open { text, .. } | Event::Else(text) | Event::Divider(text) => {
                    let t = if text.trim().is_empty() || matches!(e, Event::Divider(_)) {
                        text.clone()
                    } else {
                        format!("[{text}]")
                    };
                    (!t.trim().is_empty())
                        .then(|| b.words(&t, small.bold(), most * 1.4, Align::Start))
                        .transpose()?
                }
                Event::Count(c) => {
                    count = *c;
                    None
                }
                _ => None,
            });
        }
        // --- columns ---
        // How far apart neighbours stand, for heads, words of messages and notes.
        let mut gaps: Vec<f64> = (1..n).map(|i| (heads[i - 1].w + heads[i].w) / 2.0 + 34.0 * k).collect();
        let (mut left, mut right) = (heads[0].w / 2.0 + 9.0 * k, heads[n - 1].w / 2.0 + 9.0 * k);
        let mut spans: Vec<(usize, usize, f64)> = vec![];
        for (e, t) in self.events.iter().zip(&texts) {
            let w = t.as_ref().map_or(0.0, |t| t.w);
            match e {
                Event::Message {
                    from: Some(a),
                    to: Some(z),
                    ..
                } if a == z => {
                    let need = w.max(26.0 * k) + 26.0 * k;
                    if *a + 1 < n {
                        spans.push((*a, a + 1, need));
                    } else {
                        right = right.max(need);
                    }
                }
                Event::Message {
                    from: Some(a),
                    to: Some(z),
                    ..
                } => spans.push((*a.min(z), *a.max(z), w + 24.0 * k)),
                Event::Message {
                    from: None,
                    to: Some(a),
                    ..
                }
                | Event::Message {
                    from: Some(a),
                    to: None,
                    ..
                } => {
                    // From the edge: the words stand between it and the line.
                    let need = w + 24.0 * k;
                    let first = matches!(e, Event::Message { from: None, .. });
                    if first {
                        let before: f64 = gaps[..*a].iter().sum();
                        left = left.max(need - before);
                    } else {
                        let after: f64 = gaps[*a..].iter().sum();
                        right = right.max(need - after);
                    }
                }
                Event::Note { side, from, to, .. } => {
                    let w = w + 14.0 * k;
                    match side {
                        Side::Over if from == to => {
                            let half = w / 2.0 + 6.0 * k;
                            if *from > 0 {
                                spans.push((from - 1, *from, half + 10.0 * k));
                            } else {
                                left = left.max(half);
                            }
                            if from + 1 < n {
                                spans.push((*from, from + 1, half + 10.0 * k));
                            } else {
                                right = right.max(half);
                            }
                        }
                        Side::Over => spans.push((*from.min(to), *from.max(to), w - 20.0 * k)),
                        Side::Right if from + 1 < n => spans.push((*from, from + 1, w + 24.0 * k)),
                        Side::Right => right = right.max(w + 14.0 * k),
                        Side::Left if *from > 0 => spans.push((from - 1, *from, w + 24.0 * k)),
                        Side::Left => left = left.max(w + 14.0 * k),
                    }
                }
                _ => {}
            }
        }
        spans.sort_by_key(|s| s.1 - s.0);
        for (a, z, need) in spans {
            let have: f64 = gaps[a..z].iter().sum();
            if have < need {
                let more = (need - have) / (z - a) as f64;
                gaps[a..z].iter_mut().for_each(|g| *g += more);
            }
        }
        let mut deepest = 0;
        let mut depth = 0usize;
        for e in &self.events {
            match e {
                Event::Open { .. } => depth += 1,
                Event::Close => depth = depth.saturating_sub(1),
                _ => {}
            }
            deepest = deepest.max(depth);
        }
        let pad = 7.0 * k;
        let side = deepest as f64 * pad;
        let mut x = vec![left + side];
        for g in &gaps {
            x.push(x[x.len() - 1] + g);
        }
        let mut wide = x[n - 1] + right + side;
        // Conditions of frames may be wider than everything in them.
        for (e, t) in self.events.iter().zip(&texts) {
            if let (Event::Open { kind, .. }, Some(t)) = (e, t) {
                wide = wide.max(t.w + 2.0 * side + (kind.len() as f64 * 6.5 + 30.0) * k);
            } else if let (Event::Else(_) | Event::Divider(_), Some(t)) = (e, t) {
                wide = wide.max(t.w + 2.0 * side + 24.0 * k);
            }
        }
        // --- heads ---
        let mut top = 0.0;
        if !self.title.trim().is_empty() {
            let w = b.words(
                &self.title,
                b.letters().bold().sized(1.2),
                wide.max(most),
                Align::Centre,
            )?;
            top = w.h + 8.0 * k;
            b.put(w.clone(), ((wide - w.w) / 2.0).max(0.0), 0.0);
        }
        let mut names = vec![];
        for (label, _) in &self.groups {
            names.push(b.words(label, b.letters().bold(), most, Align::Centre)?);
        }
        let grouped = names.iter().map(|w| w.h).fold(0.0, f64::max);
        let first = top;
        if !self.groups.is_empty() {
            top += grouped + 8.0 * k;
        }
        let high = |a: usize| {
            heads[a].h
                + match self.actors[a].role {
                    Role::Box => 13.0 * k,
                    Role::Database | Role::Queue => 24.0 * k,
                    _ => 38.0 * k,
                }
        };
        let tall = (0..n).map(high).fold(0.0, f64::max);
        let mut y = top + tall + 12.0 * k;
        // --- events ---
        // Everything is placed first; lifelines and frames go below what is written on them.
        let mut born = vec![top + tall; n];
        let mut dead: Vec<Option<f64>> = vec![None; n];
        let mut awake: Vec<Vec<f64>> = vec![vec![]; n];
        let mut bars: Vec<(usize, usize, f64, f64)> = vec![];
        struct Frame {
            y: f64,
            depth: usize,
            kind: String,
            text: Option<Words>,
            fill: Option<Rgb>,
            parts: Vec<(f64, Option<Words>)>,
        }
        let mut frames: Vec<(Frame, f64)> = vec![];
        let mut opened: Vec<Frame> = vec![];
        type Later<'x> = Box<dyn FnOnce(&mut Board) + 'x>;
        let mut later: Vec<Later> = vec![];
        // Lifelines pause where words stand.
        let mut words: Vec<[f64; 4]> = vec![];
        let theme = b.theme;
        let level = |awake: &[Vec<f64>], a: usize| awake[a].len();
        for (i, (e, t)) in self.events.iter().zip(texts).enumerate() {
            match e {
                Event::Message {
                    from,
                    to,
                    dashed: broken,
                    tips,
                    colour,
                    ..
                } => {
                    let line = {
                        let c = colour.unwrap_or(theme.line);
                        if *broken {
                            dashed(c, 0.9 * k)
                        } else {
                            pen(c, 0.9 * k)
                        }
                    };
                    let half = |awake: &[Vec<f64>], a: usize| {
                        if awake[a].is_empty() {
                            0.0
                        } else {
                            3.5 * k + (awake[a].len() - 1) as f64 * 3.0 * k
                        }
                    };
                    let tips = *tips;
                    // A participant that is made by this message stands at its line.
                    let birth =
                        to.filter(|_| matches!(self.events.get(i + 1), Some(Event::Birth(z)) if Some(*z) == *to));
                    if let (Some(a), true) = (from, from == to) {
                        let start = x[*a] + half(&awake, *a);
                        let h = 15.0 * k;
                        if let Some(t) = t {
                            let th = t.h;
                            let at = (start + 6.0 * k, y);
                            later.push(Box::new(move |b| b.put(t, at.0, at.1)));
                            y += th + 2.0 * k;
                        }
                        let (y0, y1) = (y, y + h);
                        let far = start + 26.0 * k;
                        later.push(Box::new(move |b| {
                            let cut = if tips[1] == Tip::Arrow { 6.5 * k } else { 0.0 };
                            let r = 5.0 * k;
                            b.path(
                                vec![
                                    Seg::M(start, y0),
                                    Seg::L(far - r, y0),
                                    Seg::C(far, y0, far, y0, far, y0 + r),
                                    Seg::L(far, y1 - r),
                                    Seg::C(far, y1, far, y1, far - r, y1),
                                    Seg::L(start + cut, y1),
                                ],
                                None,
                                Some(line.clone()),
                            );
                            let solid = pen(line.colour, line.width);
                            sign(b, tips[1], (start, y1), (-1.0, 0.0), k, &solid);
                        }));
                        y = y1 + 10.0 * k;
                    } else {
                        let (xa, xz) = (from.map(|a| x[a]), to.map(|a| x[a]));
                        let right = match (xa, xz) {
                            (Some(a), Some(z)) => z > a,
                            _ => true,
                        };
                        let s = if right { 1.0 } else { -1.0 };
                        let a = from.map_or(2.0 * k, |a| x[a] + s * half(&awake, a));
                        let mut z = to.map_or(wide - 2.0 * k, |a| x[a] - s * half(&awake, a));
                        // It meets the bar that begins with it at its side.
                        if matches!((self.events.get(i + 1), to), (Some(Event::Wake(w)), Some(t)) if w == t) {
                            z -= s * 3.5 * k;
                        }
                        if let Some(t) = t {
                            let (tw, th) = (t.w, t.h);
                            // Over a line that spans more than its words, they stay in its middle.
                            let at = ((a + z) / 2.0 - tw / 2.0, y);
                            words.push([at.0, at.1, tw, th]);
                            later.push(Box::new(move |b| {
                                b.put(t, at.0, at.1);
                            }));
                            y += th + 2.5 * k;
                        }
                        if let Some(c) = birth {
                            z = x[c] - s * (heads[c].w / 2.0 + 9.0 * k);
                            y = y.max(born[c]);
                            born[c] = y + high(c) / 2.0;
                        }
                        let ya = y;
                        later.push(Box::new(move |b| {
                            let cut = |t: Tip| match t {
                                Tip::Arrow => 6.5 * k,
                                Tip::Ring | Tip::Ball => 7.5 * k,
                                _ => 0.0,
                            };
                            b.rule((a + s * cut(tips[0]), ya), (z - s * cut(tips[1]), ya), line.clone());
                            let solid = pen(line.colour, line.width);
                            sign(b, tips[0], (a, ya), (-s, 0.0), k, &solid);
                            sign(b, tips[1], (z, ya), (s, 0.0), k, &solid);
                        }));
                        y += 11.0 * k + birth.map_or(0.0, |c| high(c) / 2.0);
                    }
                }
                Event::Note { side, from, to, .. } => {
                    let t = t.unwrap_or_default();
                    let (w, h) = (t.w + 14.0 * k, t.h + 9.0 * k);
                    let (lo, hi) = (x[*from.min(to)], x[*from.max(to)]);
                    let (at, w) = match side {
                        Side::Left => (lo - w - 8.0 * k, w),
                        Side::Right => (lo + 8.0 * k, w),
                        Side::Over => {
                            let w = w.max(hi - lo + if from == to { 0.0 } else { 26.0 * k });
                            ((lo + hi - w) / 2.0, w)
                        }
                    };
                    let y0 = y;
                    later.push(Box::new(move |b| {
                        let c = between(theme.note, [90, 70, 0], 0.55);
                        let d = 6.0 * k;
                        let p = [
                            (at, y0),
                            (at + w - d, y0),
                            (at + w, y0 + d),
                            (at + w, y0 + h),
                            (at, y0 + h),
                        ];
                        b.path(polygon(&p), Some(theme.note), Some(pen(c, 0.8 * k)));
                        b.path(
                            open(&[(at + w - d, y0), (at + w - d, y0 + d), (at + w, y0 + d)]),
                            None,
                            Some(pen(c, 0.8 * k)),
                        );
                        b.centre(t, at + w / 2.0, y0 + h / 2.0);
                    }));
                    y += h + 9.0 * k;
                }
                Event::Wake(a) => {
                    if awake[*a].len() < 12 {
                        awake[*a].push((y - 11.0 * k).max(born[*a]));
                    }
                }
                Event::Sleep(a) => {
                    if let Some(from) = awake[*a].pop() {
                        bars.push((*a, level(&awake, *a), from, (y - 11.0 * k).max(from + 5.0 * k)));
                    }
                }
                Event::Open { kind, fill, .. } => {
                    opened.push(Frame {
                        y,
                        depth: opened.len(),
                        kind: kind.clone(),
                        fill: *fill,
                        parts: vec![],
                        text: None,
                    });
                    let h = t.as_ref().map_or(0.0, |t| t.h);
                    if let Some(f) = opened.last_mut() {
                        f.text = t;
                    }
                    y += if kind.is_empty() {
                        7.0 * k
                    } else {
                        h.max(13.0 * k) + 9.0 * k
                    };
                }
                Event::Else(_) => {
                    let h = t.as_ref().map_or(0.0, |t| t.h);
                    if let Some(f) = opened.last_mut() {
                        f.parts.push((y, t));
                        y += h + 9.0 * k;
                    }
                }
                Event::Close => {
                    if let Some(f) = opened.pop() {
                        y += 1.0 * k;
                        frames.push((f, y));
                        y += 9.0 * k;
                    }
                }
                Event::Divider(_) => {
                    let h = t.as_ref().map_or(0.0, |t| t.h) + 6.0 * k;
                    let y0 = y;
                    later.push(Box::new(move |b| {
                        let m = y0 + h / 2.0;
                        let l = pen(theme.group_edge, 0.8 * k);
                        for d in [-1.2 * k, 1.2 * k] {
                            b.rule((0.0, m + d), (wide, m + d), l.clone());
                        }
                        if let Some(t) = t {
                            let w = t.w + 14.0 * k;
                            b.rect([(wide - w) / 2.0, y0, w, h], 0.0, Some(theme.group), Some(l));
                            b.centre(t, wide / 2.0, m);
                        }
                    }));
                    y += h + 10.0 * k;
                }
                Event::Space(v) => y += v * k,
                Event::Birth(_) | Event::Count(_) => {}
                Event::Death(a) => {
                    let (at, y0) = (x[*a], y - 11.0 * k);
                    dead[*a] = Some(y0);
                    later.push(Box::new(move |b| {
                        for s in [1.0, -1.0] {
                            let d = 5.0 * k;
                            b.rule((at - d, y0 - s * d), (at + d, y0 + s * d), pen(theme.line, 1.6 * k));
                        }
                    }));
                }
            }
        }
        let bottom = y + 2.0 * k;
        for (a, list) in awake.iter_mut().enumerate() {
            while let Some(from) = list.pop() {
                bars.push((a, list.len(), from, bottom));
            }
        }
        // --- drawing, from the ground up ---
        for (g, (_, fill)) in self.groups.iter().enumerate() {
            let own: Vec<usize> = (0..n).filter(|a| self.actors[*a].group == Some(g)).collect();
            let (Some(a), Some(z)) = (own.first(), own.last()) else {
                continue;
            };
            let l = x[*a] - heads[*a].w / 2.0 - 15.0 * k;
            let r = x[*z] + heads[*z].w / 2.0 + 15.0 * k;
            let half = (names[g].w / 2.0 + 4.0 * k).max((r - l) / 2.0);
            let m = (l + r) / 2.0;
            let fill = fill.unwrap_or(theme.group);
            let end = bottom + if self.feet { tall + 6.0 * k } else { 0.0 };
            b.rect(
                [m - half, first, 2.0 * half, end - first],
                0.0,
                Some(fill),
                Some(pen(theme.group_edge, 0.8 * k)),
            );
            let w = std::mem::take(&mut names[g]);
            b.put(w.clone(), m - w.w / 2.0, first + 3.0 * k);
        }
        frames.sort_by_key(|f| f.0.depth);
        for (f, end) in &frames {
            if let Some(c) = f.fill {
                let d = f.depth as f64 * pad;
                b.rect([d, f.y, wide - 2.0 * d, end - f.y], 0.0, Some(c), None);
            }
        }
        for (f, _) in &frames {
            let d = f.depth as f64 * pad;
            words.extend(
                f.text
                    .iter()
                    .map(|t| [d + 30.0 * k, f.y + 2.0 * k, t.w + 14.0 * k, t.h]),
            );
            words.extend(
                f.parts
                    .iter()
                    .filter_map(|(y, t)| t.as_ref().map(|t| [d + 7.0 * k, y + 3.0 * k, t.w, t.h])),
            );
        }
        words.sort_by(|a, b| a[1].total_cmp(&b[1]));
        for a in 0..n {
            let end = dead[a].unwrap_or(bottom);
            let mut from = born[a];
            for [l, t, w, h] in &words {
                if (l - 2.0..l + w + 2.0).contains(&x[a]) && *t > from && t + h < end {
                    b.rule((x[a], from), (x[a], *t), dashed(theme.group_edge, 0.8 * k));
                    from = t + h;
                }
            }
            b.rule((x[a], from), (x[a], end.max(from)), dashed(theme.group_edge, 0.8 * k));
        }
        bars.sort_by(|a, b| a.1.cmp(&b.1).then(a.2.total_cmp(&b.2)));
        for (a, depth, y0, y1) in bars {
            let d = depth as f64 * 3.0 * k;
            b.rect(
                [x[a] - 3.5 * k + d, y0, 7.0 * k, (y1 - y0).max(4.0 * k)],
                0.0,
                Some(between(WHITE, theme.fill, 0.9)),
                Some(pen(theme.edge, 0.8 * k)),
            );
        }
        for (f, end) in frames {
            if f.kind.is_empty() {
                continue;
            }
            let d = f.depth as f64 * pad;
            let line = pen(theme.group_edge, 0.9 * k);
            b.rect([d, f.y, wide - 2.0 * d, end - f.y], 0.0, None, Some(line.clone()));
            let w = b.words(&f.kind, small.bold(), most, Align::Start)?;
            let (tw, th) = (w.w + 14.0 * k, w.h + 4.0 * k);
            let p = [
                (d, f.y),
                (d + tw, f.y),
                (d + tw, f.y + th - 4.0 * k),
                (d + tw - 4.0 * k, f.y + th),
                (d, f.y + th),
            ];
            b.path(polygon(&p), Some(theme.group), Some(line));
            b.put(w, d + 5.0 * k, f.y + 2.0 * k);
            if let Some(t) = f.text {
                b.put(t, d + tw + 7.0 * k, f.y + 2.0 * k);
            }
            for (y, t) in f.parts {
                b.rule((d, y), (wide - d, y), dashed(theme.group_edge, 0.9 * k));
                if let Some(t) = t {
                    b.put(t, d + 7.0 * k, y + 3.0 * k);
                }
            }
        }
        for l in later {
            l(b);
        }
        for (a, w) in heads.iter().enumerate() {
            // One that is made later stands where that happens.
            let h = high(a);
            let y0 = if born[a] > top + tall + 0.01 {
                born[a] - h
            } else {
                top + tall - h
            };
            self.head(b, a, w, x[a], y0, k);
            if self.feet && dead[a].is_none() {
                self.head(b, a, w, x[a], bottom, k);
            }
        }
        Ok(())
    }
    fn head(&self, b: &mut Board, a: usize, words: &Words, x: f64, y: f64, k: f64) {
        let own = &self.actors[a];
        let fill = own.fill.unwrap_or(b.theme.fill);
        let line = pen(b.theme.edge, 0.9 * k);
        let mid = |d: f64| y + d * k;
        match own.role {
            Role::Box => {
                let (w, h) = (words.w + 18.0 * k, words.h + 13.0 * k);
                b.rect([x - w / 2.0, y, w, h], 2.0 * k, Some(fill), Some(line));
                return b.centre(words.clone(), x, y + h / 2.0);
            }
            Role::Person => {
                b.path(circle(x, mid(5.5), 5.0 * k), Some(fill), Some(line.clone()));
                b.rule((x, mid(10.5)), (x, mid(23.0)), line.clone());
                b.rule((x - 9.0 * k, mid(15.0)), (x + 9.0 * k, mid(15.0)), line.clone());
                b.path(
                    open(&[(x - 8.0 * k, mid(34.0)), (x, mid(23.0)), (x + 8.0 * k, mid(34.0))]),
                    None,
                    Some(line),
                );
            }
            Role::Boundary | Role::Control | Role::Entity => {
                b.path(circle(x, mid(21.0), 12.0 * k), Some(fill), Some(line.clone()));
                match own.role {
                    Role::Boundary => {
                        b.rule((x - 20.0 * k, mid(9.0)), (x - 20.0 * k, mid(33.0)), line.clone());
                        b.rule((x - 20.0 * k, mid(21.0)), (x - 12.0 * k, mid(21.0)), line);
                    }
                    Role::Control => {
                        b.path(
                            open(&[(x + 5.0 * k, mid(5.0)), (x, mid(9.0)), (x + 5.0 * k, mid(13.0))]),
                            None,
                            Some(line),
                        );
                    }
                    _ => b.rule((x - 13.0 * k, mid(34.0)), (x + 13.0 * k, mid(34.0)), line),
                }
            }
            Role::Database => {
                let (l, r, t, z) = (x - 14.0 * k, x + 14.0 * k, mid(3.0), mid(19.0));
                let c = 3.2 * k;
                b.path(
                    vec![
                        Seg::M(l, t),
                        Seg::C(l, t - c, r, t - c, r, t),
                        Seg::L(r, z),
                        Seg::C(r, z + c, l, z + c, l, z),
                        Seg::Z,
                    ],
                    Some(fill),
                    Some(line.clone()),
                );
                b.path(vec![Seg::M(l, t), Seg::C(l, t + c, r, t + c, r, t)], None, Some(line));
            }
            Role::Queue => {
                b.rect(
                    [x - 16.0 * k, mid(4.0), 32.0 * k, 15.0 * k],
                    7.0 * k,
                    Some(fill),
                    Some(line.clone()),
                );
                b.rule((x + 9.0 * k, mid(4.0)), (x + 9.0 * k, mid(19.0)), line);
            }
        }
        let h = words.h
            + match own.role {
                Role::Database | Role::Queue => 24.0 * k,
                _ => 38.0 * k,
            };
        b.put(words.clone(), x - words.w / 2.0, y + h - words.h - 1.0 * k);
    }
    pub fn told(&self) -> String {
        let name = |a: &Option<usize>| a.map_or("outside".to_owned(), |a| plain(&self.actors[a].label));
        let names: Vec<String> = self.actors.iter().take(20).map(|a| plain(&a.label)).collect();
        let mut out = format!("Sequence of messages between {}", names.join(", "));
        let list = self.events.iter().filter_map(|e| match e {
            Event::Message { from, to, text, .. } => Some(format!("{} to {}: {}", name(from), name(to), plain(text))),
            _ => None,
        });
        for (i, t) in list.take(12).enumerate() {
            out += if i == 0 { ". " } else { "; " };
            out += &t;
        }
        out
    }
}

/// Arrows of the Mermaid grammar, the longest first.
const ARROWS: [(&str, bool, [Tip; 2]); 12] = [
    ("<<-->>", true, [Tip::Arrow, Tip::Arrow]),
    ("<<->>", false, [Tip::Arrow, Tip::Arrow]),
    ("-->>", true, [Tip::None, Tip::Arrow]),
    ("->>", false, [Tip::None, Tip::Arrow]),
    ("--x", true, [Tip::None, Tip::Cross]),
    ("--)", true, [Tip::None, Tip::Open]),
    ("-->", true, [Tip::None, Tip::None]),
    ("-x", false, [Tip::None, Tip::Cross]),
    ("-)", false, [Tip::None, Tip::Open]),
    ("->", false, [Tip::None, Tip::None]),
    ("--||", true, [Tip::None, Tip::None]),
    ("-||", false, [Tip::None, Tip::None]),
];
#[derive(Default)]
pub struct Cast {
    pub s: Sequence,
    pub ids: HashMap<String, usize>,
}
impl Cast {
    pub fn actor(&mut self, id: &str) -> usize {
        if let Some(i) = self.ids.get(id) {
            return *i;
        }
        self.s.actors.push(Actor {
            label: label(id),
            ..Default::default()
        });
        self.ids.insert(id.to_owned(), self.s.actors.len() - 1);
        self.s.actors.len() - 1
    }
}
pub fn read(s: &Script) -> Made<(Sequence, Vec<(usize, usize, String)>)> {
    let mut c = Cast::default();
    c.s.title = s.title.clone();
    c.s.feet = s
        .settings
        .iter()
        .rev()
        .find(|k| k.0 == "mirrorActors")
        .is_none_or(|k| k.1 != "false");
    let mut notes = vec![];
    // What is open: groups of participants, frames.
    let mut open: Vec<(&str, usize)> = vec![];
    let mut group: Option<usize> = None;
    let mut born: Option<usize> = None;
    let mut dying: Option<usize> = None;
    for l in &s.lines {
        let t = l.text.trim_end_matches(';').trim();
        let (word, rest) = l.word();
        let rest = rest.trim_end_matches(';').trim();
        let mut maker = false;
        let (word, rest) = if word == "create" {
            maker = true;
            let i = rest.find(char::is_whitespace).unwrap_or(rest.len());
            (&rest[..i], rest[i..].trim())
        } else {
            (word, rest)
        };
        match word {
            "participant" | "actor" => {
                let (id, name) = match rest.split_once(" as ") {
                    Some((a, b)) => (a.trim(), Some(label(b))),
                    None => (rest, None),
                };
                let (id, more) = id.split_once("@{").map_or((id, ""), |(a, b)| (a.trim(), b));
                if id.is_empty() {
                    return l.bad("the name of the participant is missing");
                }
                let i = c.actor(id);
                let a = &mut c.s.actors[i];
                if let Some(n) = name {
                    a.label = n;
                }
                a.role = if word == "actor" { Role::Person } else { a.role };
                for (k, r) in [
                    ("boundary", Role::Boundary),
                    ("control", Role::Control),
                    ("entity", Role::Entity),
                    ("database", Role::Database),
                    ("collections", Role::Box),
                    ("queue", Role::Queue),
                ] {
                    if more.contains(k) {
                        a.role = r;
                    }
                }
                a.group = group.or(a.group);
                if maker {
                    born = Some(i);
                }
                continue;
            }
            "box" => {
                let (first, others) = rest.split_once(char::is_whitespace).unwrap_or((rest, ""));
                let brackets = first.contains('(') && !first.contains(')');
                let (first, others) = if brackets {
                    rest.split_at(rest.find(')').map_or(rest.len(), |i| i + 1))
                } else {
                    (first, others)
                };
                let (fill, name) = match colour(first) {
                    Some(c) => (Some(c), others),
                    None if first == "transparent" => (None, others),
                    None => (None, rest),
                };
                c.s.groups.push((label(name), fill));
                group = Some(c.s.groups.len() - 1);
                open.push(("box", l.no));
                continue;
            }
            "activate" | "deactivate" => {
                let i = c.actor(rest);
                c.s.events.push(if word == "activate" {
                    Event::Wake(i)
                } else {
                    Event::Sleep(i)
                });
                continue;
            }
            "destroy" => {
                dying = Some(c.actor(rest));
                continue;
            }
            "autonumber" => {
                let v: Vec<f64> = rest
                    .split_whitespace()
                    .filter_map(|v| v.parse().ok())
                    .filter(|v: &f64| v.abs() < 1e9)
                    .collect();
                c.s.events.push(Event::Count(
                    (rest != "off").then(|| (v.first().copied().unwrap_or(1.0), v.get(1).copied().unwrap_or(1.0))),
                ));
                continue;
            }
            "title" => {
                c.s.title = label(rest.trim_start_matches(':'));
                continue;
            }
            "title:" => {
                c.s.title = label(rest);
                continue;
            }
            "Note" | "note" => {
                let r = [("left of", Side::Left), ("right of", Side::Right), ("over", Side::Over)];
                let Some((side, r)) = r.iter().find_map(|(k, s)| Some((*s, rest.strip_prefix(k)?))) else {
                    return l.bad("a note stands “left of”, “right of” or “over” a participant");
                };
                let Some((who, words)) = r.split_once(':') else {
                    return l.bad("“:” is missing before the words of this note");
                };
                let mut who = who.split(',').map(str::trim).filter(|w| !w.is_empty());
                let Some(a) = who.next() else {
                    return l.bad("the participant of this note is missing");
                };
                let from = c.actor(a);
                let to = who.next().map_or(from, |b| c.actor(b));
                c.s.events.push(Event::Note {
                    side,
                    from,
                    to: if side == Side::Over { to } else { from },
                    text: label(words),
                });
                continue;
            }
            "loop" | "alt" | "opt" | "par" | "critical" | "break" | "rect" | "par_over" => {
                if open.len() > 30 {
                    return l.bad("frames stand in each other more than 30 times");
                }
                let fill = if word == "rect" { colour(rest) } else { None };
                c.s.events.push(Event::Open {
                    kind: match word {
                        "rect" => String::new(),
                        "par_over" => "par".into(),
                        w => w.to_owned(),
                    },
                    text: if word == "rect" { String::new() } else { label(rest) },
                    fill,
                });
                open.push(("frame", l.no));
                continue;
            }
            "else" | "and" | "option" => {
                if open.last().is_none_or(|o| o.0 != "frame") {
                    return l.bad(format!("“{word}” stands outside of a frame"));
                }
                c.s.events.push(Event::Else(label(rest)));
                continue;
            }
            "end" => {
                match open.pop() {
                    Some(("box", _)) => group = None,
                    Some(_) => c.s.events.push(Event::Close),
                    None => return l.bad("“end” without a beginning"),
                }
                continue;
            }
            "link" | "links" | "properties" | "details" => {
                notes.push((l.no, l.at, "links and scripts of a diagram are not followed".into()));
                continue;
            }
            _ => {}
        }
        let found = t.char_indices().find_map(|(i, _)| {
            let a = ARROWS.iter().find(|a| t[i..].starts_with(a.0))?;
            (i > 0).then_some((i, a))
        });
        let Some((i, (sign, dashed, tips))) = found else {
            return l.bad(format!(
                "“{}” is not understood",
                t.chars().take(40).collect::<String>()
            ));
        };
        let (a, b) = (&t[..i], &t[i + sign.len()..]);
        let (b, words) = b.split_once(':').unwrap_or((b, ""));
        let b = b.trim_start();
        let (b, wake) = match b.strip_prefix('+') {
            Some(b) => (b, Some(true)),
            None => match b.strip_prefix('-') {
                Some(b) => (b, Some(false)),
                None => (b, None),
            },
        };
        let (a, b) = (a.trim(), b.trim());
        if a.is_empty() || b.is_empty() {
            return l.bad("a message needs a participant at both ends");
        }
        let (from, to) = (c.actor(a), c.actor(b));
        c.s.events.push(Event::Message {
            from: Some(from),
            to: Some(to),
            text: label(words),
            dashed: *dashed,
            tips: *tips,
            colour: None,
        });
        if let Some(i) = born.take() {
            c.s.events.push(Event::Birth(i));
        }
        match wake {
            Some(true) => c.s.events.push(Event::Wake(to)),
            Some(false) => c.s.events.push(Event::Sleep(from)),
            None => {}
        }
        if let Some(i) = dying.filter(|d| *d == from || *d == to) {
            c.s.events.push(Event::Death(i));
            dying = None;
        }
        if c.s.events.len() > MOST || c.s.actors.len() > MOST_ACTORS {
            return l.bad(format!(
                "more than {MOST_ACTORS} participants or {MOST} steps are not drawn"
            ));
        }
    }
    if let Some((_, no)) = open.last() {
        return Err(trouble(*no, 0, "“end” is missing for what begins here"));
    }
    if c.s.actors.is_empty() {
        return Err(trouble(s.first, 0, "there are no participants"));
    }
    Ok((c.s, notes))
}
