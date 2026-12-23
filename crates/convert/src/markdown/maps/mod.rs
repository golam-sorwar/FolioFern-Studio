//! Maps from shapes and rows. Nothing is fetched: outlines come from the source or from a file that a person
//! chose, and a map without them shows its data alone.
mod shapes;

use super::{
    board::{between, colour, contrast, on, pen, raw, trouble, Board, Made, Point, GRID, SOFT, WHITE},
    charts::{
        data::{self, Cell, Row},
        format,
        json::{self, place},
        plot::{dot, exact, legends_below, legends_beside, ramp, shade, titles, whole, Form, Legend, FORMS},
    },
    diagrams::theme,
    registry::{Drawing, Fence, FenceRenderer, Surface, Trouble},
};
use crate::builtin::{
    ink::{Rgb, Seg},
    lines::Align,
    numbers::show,
};
use ff_core::MdFamily;
use serde_json::Value;
use shapes::{Projection, Shape, Shapes, P};
use std::collections::HashMap;

/// Larger files are not read as shapes.
const LARGEST: usize = 24 << 20;
const MOST_POINTS: usize = 5000;
/// Regions without a number.
const EMPTY: Rgb = [226, 228, 231];

pub struct Maps;
impl FenceRenderer for Maps {
    fn family(&self) -> MdFamily {
        MdFamily::Map
    }
    fn reads(&self, language: &str) -> bool {
        ["map", "geojson", "topojson"]
            .iter()
            .any(|l| l.eq_ignore_ascii_case(language))
    }
    fn draw(&self, fence: &Fence, on: &mut Surface) -> Result<Drawing, Trouble> {
        let mut b = Board::new(on, theme(fence, false));
        let whole = json::read(fence.source)?;
        let map = fence.language.eq_ignore_ascii_case("map");
        let set = Settings {
            source: fence.source,
            // Shapes carry their settings with them, under a name that other programs pass over.
            top: if map { Some(&whole) } else { whole.get("map") },
            under: !map,
        };
        let told = draw(&mut b, &set, (!map).then_some(&whole))?;
        b.done(told)
    }
}

struct Settings<'a> {
    source: &'a str,
    top: Option<&'a Value>,
    under: bool,
}
impl<'a> Settings<'a> {
    fn get(&self, path: &[&str]) -> Option<&'a Value> {
        path.iter()
            .try_fold(self.top?, |v, k| v.get(k))
            .filter(|v| !v.is_null())
    }
    fn at(&self, path: &[&str]) -> (usize, usize) {
        place(self.source, &self.whole(path))
    }
    fn whole<'p>(&self, path: &[&'p str]) -> Vec<&'p str> {
        self.under
            .then_some("map")
            .into_iter()
            .chain(path.iter().copied())
            .collect()
    }
    fn bad<T>(&self, path: &[&str], m: impl Into<String>) -> Made<T> {
        let p = self.at(path);
        Err(trouble(p.0, p.1, m))
    }
    fn text(&self, path: &[&str]) -> Made<Option<&'a str>> {
        match self.get(path) {
            None => Ok(None),
            Some(Value::String(s)) => Ok(Some(s)),
            Some(_) => self.bad(path, format!("“{}” is written as words", path.last().unwrap_or(&""))),
        }
    }
    fn known(&self, b: &mut Board, path: &[&str], names: &[&str]) {
        let Some(Value::Object(o)) = self.get(path) else { return };
        for k in o.keys().filter(|k| !names.contains(&k.as_str())) {
            let mut all = path.to_vec();
            all.push(k);
            let p = self.at(&all);
            b.note(p.0, p.1, format!("“{k}” is not used by maps"));
        }
    }
}

/// How a number is written on the map.
struct Numbers(Option<String>);
impl Numbers {
    fn read(b: &mut Board, s: &Settings, path: &[&str]) -> Made<Self> {
        let Some(f) = s.text(path)? else {
            return Ok(Self(None));
        };
        let code = format::number(f);
        if code.is_none() {
            let p = s.at(path);
            b.note(
                p.0,
                p.1,
                format!("the pattern “{f}” is not supported; numbers are written in full"),
            );
        }
        Ok(Self(code))
    }
    fn text(&self, v: f64) -> String {
        self.0.as_ref().map_or_else(|| whole(v), |c| show(v, c, false).text)
    }
}
fn written(c: &Cell) -> String {
    match c {
        Cell::Number(n) => exact(*n),
        Cell::Text(t) => t.trim().to_owned(),
    }
}
/// Shapes out of the source or a chosen file.
fn shapes(b: &mut Board, s: &Settings, path: &[&str], object: Option<&str>) -> Made<Shapes> {
    let Some(v) = s.get(path) else {
        return s.bad(
            path,
            "“data” is missing: GeoJSON, TopoJSON, or the name of a chosen file",
        );
    };
    let p = s.at(path);
    let (read, file) = match v {
        Value::String(name) => {
            let bytes = data::file(b, name, p)?;
            if bytes.len() > LARGEST {
                return Err(trouble(
                    p.0,
                    p.1,
                    format!("“{name}” is larger than {} MB", LARGEST >> 20),
                ));
            }
            let v: Value = serde_json::from_slice(bytes.strip_prefix(b"\xEF\xBB\xBF").unwrap_or(bytes))
                .map_err(|e| trouble(p.0, p.1, format!("“{name}” is no valid JSON: {e}")))?;
            (shapes::read(&v, object), Some(name.as_str()))
        }
        v => (shapes::read(v, object), None),
    };
    let r = shapes::at(read, p, file)?;
    let prefix = file.map_or(String::new(), |f| format!("“{f}”, "));
    tell(
        b,
        r.wrong.iter().map(|(no, m)| {
            let at = if file.is_some() {
                p
            } else {
                let i = (no - 1).to_string();
                let mut all = path.to_vec();
                all.extend(["features", &i]);
                s.at(&all)
            };
            (at, format!("{prefix}{m}; it was left out"))
        }),
    );
    Ok(r)
}
/// Notes, but not more than a person would read.
fn tell(b: &mut Board, all: impl Iterator<Item = ((usize, usize), String)>) {
    const SOME: usize = 20;
    let mut more = 0;
    let mut last = (0, 0);
    for (n, (p, m)) in all.enumerate() {
        if n < SOME {
            b.note(p.0, p.1, m);
            last = p;
        } else {
            more += 1;
        }
    }
    if more > 0 {
        b.note(last.0, last.1, format!("{more} more like this were left out"));
    }
}

/// Something to draw, with its colours decided.
struct Area {
    shape: Shape,
    fill: Option<Rgb>,
    line: Option<Rgb>,
    width: f64,
    name: Option<String>,
    said: String,
}
struct Spot {
    at: P,
    name: Option<String>,
    size: f64,
    colour: Rgb,
    form: Form,
    said: String,
}

fn draw(b: &mut Board, s: &Settings, own: Option<&Value>) -> Made<String> {
    s.known(
        b,
        &[],
        &[
            "title",
            "subtitle",
            "description",
            "projection",
            "bounds",
            "grid",
            "base",
            "attribution",
            "regions",
            "points",
            "width",
        ],
    );
    if let Some(v) = s.top.filter(|v| !v.is_object()) {
        return s.bad(&[], format!("a map is written in braces, not as {v}"));
    }
    let title = s.text(&["title"])?.unwrap_or("");
    let k = b.size / 9.7;
    let mut legends = vec![];
    let mut table: Vec<Vec<String>> = vec![];
    let mut told = vec![];

    let mut base = ground(b, s)?;
    let mut areas = regions(b, s, own, &mut legends, &mut table, &mut told)?;
    let mut spots = points(b, s, &mut legends, &mut table, &mut told)?;
    // Points of shapes become markers.
    for a in &areas {
        for p in &a.shape.points {
            spots.push(Spot {
                at: *p,
                name: a.name.clone(),
                size: match a.shape.text("marker-size").as_deref() {
                    Some("small") => 2.6,
                    Some("large") => 5.4,
                    _ => 3.8,
                },
                colour: a
                    .shape
                    .text("marker-color")
                    .and_then(|c| colour(&c))
                    .unwrap_or(if b.theme.grey { [60; 3] } else { [190, 48, 48] }),
                form: Form::Round,
                said: a.said.clone(),
            });
        }
    }
    if spots.len() > MOST_POINTS {
        return s.bad(&[], format!("more than {MOST_POINTS} markers are not drawn"));
    }
    if areas.is_empty() && spots.is_empty() && base.is_empty() {
        return s.bad(&[], "there is nothing to draw: no shape and no point is valid");
    }

    // --- the part of the world ---
    let fixed = window(s)?;
    let mut found = [f64::MAX, f64::MAX, f64::MIN, f64::MIN];
    if let Some(f) = fixed {
        found = f;
        let middle = (f[0] + f[2]) / 2.0;
        areas.iter_mut().for_each(|a| shapes::around(&mut a.shape, middle));
        for p in &mut spots {
            p.at.0 -= ((p.at.0 - middle) / 360.0).round() * 360.0;
        }
    } else {
        let mut grow = |p: &P| {
            found = [
                found[0].min(p.0),
                found[1].min(p.1),
                found[2].max(p.0),
                found[3].max(p.1),
            ];
        };
        spots.iter().for_each(|p| grow(&p.at));
        let own = areas.iter().map(|a| &a.shape);
        // The base decides only where there is no more than one place.
        let single = spots.windows(2).all(|w| w[0].at == w[1].at);
        let all: Vec<&Shape> = if areas.is_empty() && single && !base.is_empty() {
            base.iter().collect()
        } else {
            own.collect()
        };
        for a in all {
            a.lines
                .iter()
                .chain(a.areas.iter().flatten())
                .flatten()
                .for_each(&mut grow);
            a.points.iter().for_each(&mut grow);
        }
        // Places in a row still show the land above and below them.
        let slim = |lo: f64, hi: f64, least: f64| ((least - (hi - lo)) / 2.0).max(0.0);
        let add = slim(found[1], found[3], (found[2] - found[0]).min(300.0) * 0.4);
        (found[1], found[3]) = (found[1] - add, found[3] + add);
        let add = slim(found[0], found[2], (found[3] - found[1]) * 0.4);
        (found[0], found[2]) = (found[0] - add, found[2] + add);
        // A single place still needs some land around it.
        for (i, most) in [(0, 180.0), (1, 90.0)] {
            let wide = found[i + 2] - found[i];
            let add = if wide < 1e-6 {
                0.5
            } else {
                wide * if spots.is_empty() { 0.02 } else { 0.07 }
            };
            let whole: f64 = if i == 0 { found[i].min(-most) } else { -most };
            let end: f64 = if i == 0 { found[i + 2].max(most) } else { most };
            found[i] = (found[i] - add).max(whole);
            found[i + 2] = (found[i + 2] + add).min(end);
        }
    }
    let middle = ((found[0] + found[2]) / 2.0, (found[1] + found[3]) / 2.0);
    base.iter_mut().for_each(|a| shapes::around(a, middle.0));
    let projection = match s.text(&["projection"])? {
        Some(t) => match Projection::named(t) {
            Some(p) => p,
            None => {
                return s.bad(
                    &["projection"],
                    format!("the projection “{t}” is not supported; equal-earth, mercator and equirectangular are"),
                )
            }
        },
        // A small part of the world keeps its shape, a large one the size of its countries.
        None if found[2] - found[0] < 60.0 => Projection::Plain,
        None => Projection::EqualEarth,
    };
    let [w, y0, e, y1] = found;
    let round = [(w, y0), (e, y0), (e, y1), (w, y1), (w, y0)];
    // Bent sides need places between the corners, also where the projection is straight.
    let round: Vec<P> = round
        .windows(2)
        .flat_map(|c| {
            (0..40)
                .map(|i| i as f64 / 40.0)
                .map(|t| (c[0].0 + (c[1].0 - c[0].0) * t, c[0].1 + (c[1].1 - c[0].1) * t))
        })
        .map(|p| projection.flat(p, middle))
        .collect();
    let side = |f: fn(&P) -> f64| {
        round
            .iter()
            .map(f)
            .fold((f64::MAX, f64::MIN), |a, v| (a.0.min(v), a.1.max(v)))
    };
    let ((l, r), (d, u)) = (side(|p| p.0), side(|p| p.1));

    // --- size ---
    let beside = !legends.is_empty() && legends_beside_fit(&legends);
    let room = b.room[0].min(620.0 * k) - if beside { 110.0 * k } else { 0.0 };
    let wide = match s.get(&["width"]) {
        Some(v) => match v.as_f64().filter(|v| (60.0..=2000.0).contains(v)) {
            Some(v) => v * 0.75,
            None => return s.bad(&["width"], "“width” is a number from 60 to 2000"),
        },
        None => room.max(80.0),
    };
    let zoom = (wide / (r - l)).min((b.room[1] * 0.62).max(80.0) / (u - d));
    // Long and narrow parts of the world get some room at their sides.
    let (w, h) = (((r - l) * zoom).max(110.0 * k), ((u - d) * zoom).max(60.0 * k));
    let paper = |p: P| {
        (
            (p.0 - (l + r) / 2.0) * zoom + w / 2.0,
            h / 2.0 - (p.1 - (u + d) / 2.0) * zoom,
        )
    };
    let flat = |line: &[P]| -> Vec<Point> {
        let mut out: Vec<Point> = vec![];
        let all = projection.line(line, middle);
        let last = all.len().saturating_sub(1);
        for (i, p) in all.into_iter().enumerate() {
            let q = paper(p);
            // What is nearer than print can show is left out.
            if i == 0 || i == last || out.last().is_none_or(|o| (o.0 - q.0).hypot(o.1 - q.1) > 0.2) {
                out.push(q);
            }
        }
        out
    };
    let grid = s.get(&["grid"]).and_then(Value::as_bool).unwrap_or(false);
    let sea = if b.theme.grey { WHITE } else { [244, 248, 252] };
    let land = if b.theme.grey { [240; 3] } else { [232, 232, 226] };
    let mut places: Vec<Option<(Point, f64)>> = vec![];
    b.within([0.0, 0.0, w, h], |b| {
        b.rect([0.0, 0.0, w, h], 0.0, Some(sea), None);
        if grid {
            let step = [1.0, 2.0, 5.0, 10.0, 15.0, 30.0]
                .into_iter()
                .find(|s| (found[2] - found[0]).max(found[3] - found[1]) / s <= 13.0);
            let step = step.unwrap_or(30.0);
            let thin = pen(GRID, 0.5 * k);
            let ends = |lo: f64, hi: f64| {
                ((lo / step).floor() as i64..=(hi / step).ceil() as i64).map(move |i| i as f64 * step)
            };
            for x in ends(found[0], found[2]) {
                let line = flat(&[(x, (found[1] - step).max(-90.0)), (x, (found[3] + step).min(90.0))]);
                b.path(super::board::open(&line), None, Some(thin.clone()));
            }
            for y in ends(found[1], found[3]).filter(|y| y.abs() <= 90.0) {
                b.path(
                    super::board::open(&flat(&[(found[0] - step, y), (found[2] + step, y)])),
                    None,
                    Some(thin.clone()),
                );
            }
        }
        let edge = between(land, [90; 3], 0.45);
        for a in &base {
            let area = [w, h];
            for rings in &a.areas {
                b.path_in(area, rings, &flat, Some(land), pen(edge, 0.4 * k));
            }
            for l in &a.lines {
                b.path(super::board::open(&flat(l)), None, Some(pen(edge, 0.5 * k)));
            }
        }
        for a in &areas {
            let mut best: Option<(Point, f64)> = None;
            let fill = a.fill.unwrap_or(b.theme.fill);
            let line = a.line.unwrap_or(if a.fill.is_some() { WHITE } else { b.theme.edge });
            // A white line cannot be seen beside a light ground.
            let line = if a.line.is_none() && a.fill.is_some() {
                between(line, [70; 3], if contrast(fill, WHITE) < 1.6 { 0.55 } else { 0.0 })
            } else {
                line
            };
            for rings in &a.shape.areas {
                let on_paper = b.path_in([w, h], rings, &flat, Some(fill), pen(line, a.width * k));
                if let Some(p) = shapes::inside(&on_paper).filter(|p| best.is_none_or(|q| p.1 > q.1)) {
                    best = Some(p);
                }
            }
            for l in &a.shape.lines {
                let p = flat(l);
                let own = a.line.unwrap_or(b.theme.hue(0));
                let mut st = pen(own, a.width.max(1.4) * k);
                st.round = true;
                b.path(super::board::open(&p), None, Some(st));
                if best.is_none() {
                    best = p.get(p.len() / 2).map(|p| (*p, f64::MAX));
                }
            }
            places.push(best);
        }
    });
    b.rect([0.0, 0.0, w, h], 0.0, None, Some(pen(b.theme.group_edge, 0.6 * k)));

    // --- markers and names ---
    let mut taken: Vec<[f64; 4]> = vec![];
    let free = |taken: &[[f64; 4]], a: [f64; 4]| {
        a[0] >= 1.0
            && a[1] >= 1.0
            && a[2] <= w - 1.0
            && a[3] <= h - 1.0
            && taken
                .iter()
                .all(|t| a[0] >= t[2] || a[2] <= t[0] || a[1] >= t[3] || a[3] <= t[1])
    };
    let mut outside = 0;
    let mut marks = vec![];
    // Large ones first, so that small ones stay in sight.
    spots.sort_by(|a, z| z.size.total_cmp(&a.size));
    for p in &spots {
        let q = paper(projection.flat(p.at, middle));
        if !(0.0..=w).contains(&q.0) || !(0.0..=h).contains(&q.1) {
            outside += 1;
            continue;
        }
        let r = p.size * k;
        if p.form == Form::Round {
            b.path(
                super::board::circle(q.0, q.1, r),
                Some(p.colour),
                Some(pen(WHITE, 0.8 * k)),
            );
        } else {
            dot(b, q, r, p.colour, p.form, true, k);
        }
        taken.push([q.0 - r, q.1 - r, q.0 + r, q.1 + r]);
        b.spot(
            [q.0 - r - 2.0, q.1 - r - 2.0, 2.0 * r + 4.0, 2.0 * r + 4.0],
            p.said.clone(),
        );
        marks.push((q, r, p));
    }
    let mut lost = 0;
    let small = b.letters().sized(0.88);
    for (q, r, p) in marks {
        let Some(n) = p.name.as_deref() else { continue };
        let t = b.words(&raw(n), small, 120.0 * k, Align::Start)?;
        let (g, tw, th) = (r + 2.5 * k, t.w, t.h);
        let tries = [
            (q.0 + g, q.1 - th / 2.0),
            (q.0 - g - tw, q.1 - th / 2.0),
            (q.0 - tw / 2.0, q.1 - g - th),
            (q.0 - tw / 2.0, q.1 + g),
        ];
        match tries.into_iter().find(|c| free(&taken, [c.0, c.1, c.0 + tw, c.1 + th])) {
            Some((x, y)) => {
                taken.push([x, y, x + tw, y + th]);
                halo(b, [x, y, tw, th], k);
                b.put(t, x, y);
            }
            None => lost += 1,
        }
    }
    // The widest places first.
    let mut order: Vec<usize> = (0..areas.len()).collect();
    let width = |i: &usize| places[*i].map_or(0.0, |p| p.1);
    order.sort_by(|a, z| width(z).total_cmp(&width(a)));
    for i in order {
        let (a, Some((q, room))) = (&areas[i], places[i]) else {
            continue;
        };
        b.spot([q.0 - 8.0 * k, q.1 - 8.0 * k, 16.0 * k, 16.0 * k], a.said.clone());
        let Some(n) = a.name.as_deref() else { continue };
        let line = a.shape.areas.is_empty();
        let ground = a.fill.unwrap_or(b.theme.fill);
        let t = b.words(
            &raw(n),
            if line { small } else { small.colour(on(ground)) },
            90.0 * k,
            Align::Centre,
        )?;
        // The name of a line can stand anywhere along it.
        let mut tries = vec![q];
        if let (true, Some(l)) = (line, a.shape.lines.first()) {
            let l = flat(l);
            for i in [2, 6, 1, 7, 3, 5] {
                let at = i as f64 / 8.0 * (l.len().saturating_sub(1)) as f64;
                let (p, z) = (l[at as usize], l[(at as usize + 1).min(l.len() - 1)]);
                let k = at.fract();
                tries.push((p.0 + (z.0 - p.0) * k, p.1 + (z.1 - p.1) * k));
            }
        }
        let area = |q: Point| [q.0 - t.w / 2.0, q.1 - t.h / 2.0, q.0 + t.w / 2.0, q.1 + t.h / 2.0];
        let found = tries.into_iter().map(area).find(|c| free(&taken, *c));
        let Some(c) = found.filter(|_| t.w <= room * 1.5) else {
            lost += 1;
            continue;
        };
        taken.push(c);
        if line {
            halo(b, [c[0], c[1], t.w, t.h], k);
        }
        b.put(t, c[0], c[1]);
    }
    let start = s.at(&[]);
    if lost > 0 {
        let m = if lost == 1 {
            "1 name did not fit on the map and stands only in its table".to_owned()
        } else {
            format!("{lost} names did not fit on the map and stand only in its table")
        };
        b.note(start.0, start.1, m);
    }
    if outside > 0 {
        let p = s.at(&["bounds"]);
        b.note(
            p.0,
            p.1,
            format!("{outside} markers lie outside of “bounds” and are not seen"),
        );
    }

    // --- around the map ---
    let mut low = h;
    let mut thanks = vec![];
    for p in [&["base", "attribution"][..], &["attribution"]] {
        thanks.extend(s.text(p)?.map(str::trim).filter(|t| !t.is_empty()));
    }
    if !thanks.is_empty() {
        let t = b.words(&raw(&thanks.join(" · ")), small.colour(SOFT), w, Align::Start)?;
        low += 3.0 * k + t.h;
        b.put(t, 0.0, h + 3.0 * k);
    }
    if beside {
        legends_beside(b, &legends, w + 12.0 * k)?;
    } else if !legends.is_empty() {
        legends_below(b, &legends, w, low + 9.0 * k)?;
    }
    titles(b, title, s.text(&["subtitle"])?.unwrap_or(""), w / 2.0, w)?;
    if table.len() > 1 {
        b.table = table;
    }
    if let Some(d) = s.text(&["description"])? {
        return Ok(d.to_owned());
    }
    let head = if title.is_empty() {
        "Map".to_owned()
    } else {
        format!("Map: {title}")
    };
    if told.is_empty() {
        told.push("an outline without data".into());
    }
    Ok(format!("{head}. {}.", told.join("; ")))
}
fn legends_beside_fit(all: &[Legend]) -> bool {
    all.iter().all(|l| match l {
        Legend::Keys { keys, .. } => keys.len() <= 14 && keys.iter().all(|k| k.0.chars().count() <= 16),
        Legend::Ramp { .. } => true,
    })
}
/// A light ground, so that words can be read above lines.
fn halo(b: &mut Board, [x, y, w, h]: [f64; 4], k: f64) {
    b.rect([x - 1.0 * k, y, w + 2.0 * k, h], 1.5 * k, Some([250; 3]), None);
}
impl Board<'_> {
    /// Fills an area whose holes stay open, unless it lies outside of the map. Gives its rings on paper.
    fn path_in(
        &mut self,
        [w, h]: [f64; 2],
        rings: &[Vec<P>],
        flat: &dyn Fn(&[P]) -> Vec<Point>,
        fill: Option<Rgb>,
        line: crate::builtin::ink::Stroke,
    ) -> Vec<Vec<Point>> {
        let mut all: Vec<Vec<Point>> = rings.iter().map(|r| flat(r)).collect();
        let reach = |f: fn(&Point) -> f64| {
            all[0]
                .iter()
                .map(f)
                .fold((f64::MAX, f64::MIN), |a, v| (a.0.min(v), a.1.max(v)))
        };
        let ((x0, x1), (y0, y1)) = (reach(|p| p.0), reach(|p| p.1));
        if x1 < 0.0 || y1 < 0.0 || x0 > w || y0 > h {
            return vec![];
        }
        let mut path = vec![];
        for (i, r) in all.iter_mut().enumerate() {
            // Holes turn the other way.
            if (shapes::turning(r) > 0.0) != (i == 0) {
                r.reverse();
            }
            path.extend(
                r.iter()
                    .enumerate()
                    .map(|(j, p)| if j == 0 { Seg::M(p.0, p.1) } else { Seg::L(p.0, p.1) }),
            );
            path.push(Seg::Z);
        }
        self.path(path, fill, Some(line));
        all
    }
}

fn window(s: &Settings) -> Made<Option<[f64; 4]>> {
    let Some(v) = s.get(&["bounds"]) else { return Ok(None) };
    let v: Vec<f64> = v
        .as_array()
        .map(|a| a.iter().filter_map(Value::as_f64).collect())
        .unwrap_or_default();
    let [w, a, mut e, z] = v[..] else {
        return s.bad(&["bounds"], "“bounds” is [west, south, east, north]");
    };
    for (x, y) in [(w, a), (e, z)] {
        if let Err(m) = shapes::valid(x, y) {
            return s.bad(&["bounds"], m);
        }
    }
    if e <= w {
        // From one side of the 180th degree to the other.
        e += 360.0;
    }
    if z - a < 1e-4 || e - w < 1e-4 {
        return s.bad(
            &["bounds"],
            "“bounds” is [west, south, east, north], and north lies above south",
        );
    }
    Ok(Some([w, a, e, z]))
}
/// The outline under the data.
fn ground(b: &mut Board, s: &Settings) -> Made<Vec<Shape>> {
    let Some(v) = s.get(&["base"]) else { return Ok(vec![]) };
    let (path, object): (&[&str], _) = if v.is_string() {
        (&["base"], None)
    } else {
        s.known(b, &["base"], &["data", "object", "attribution"]);
        (&["base", "data"], s.text(&["base", "object"])?)
    };
    if s.text(&["base", "attribution"])
        .ok()
        .flatten()
        .or(s.text(&["attribution"])?)
        .is_none_or(|t| t.trim().is_empty())
    {
        return s.bad(
            &["base"],
            "a base map needs “attribution”: who made it, as its licence asks",
        );
    }
    Ok(shapes(b, s, path, object)?.all)
}

/// Areas and lines, coloured by a number or a name.
fn regions(
    b: &mut Board,
    s: &Settings,
    own: Option<&Value>,
    legends: &mut Vec<Legend>,
    table: &mut Vec<Vec<String>>,
    told: &mut Vec<String>,
) -> Made<Vec<Area>> {
    let at = |k: &'static str| ["regions", k];
    s.known(
        b,
        &["regions"],
        &[
            "data", "object", "id", "label", "value", "color", "legend", "scheme", "steps", "domain", "format", "rows",
            "key",
        ],
    );
    let object = s.text(&at("object"))?;
    let shapes = match own {
        Some(v) => {
            let r = shapes::at(shapes::read(v, object), (0, 0), None)?;
            tell(
                b,
                r.wrong.iter().map(|(no, m)| {
                    (
                        place(s.source, &["features", &(no - 1).to_string()]),
                        format!("{m}; it was left out"),
                    )
                }),
            );
            r
        }
        None if s.get(&["regions"]).is_some() => shapes(b, s, &at("data"), object)?,
        None => return Ok(vec![]),
    };
    let label = match s.get(&at("label")) {
        Some(Value::Bool(false)) => Some(None),
        _ => s.text(&at("label"))?.map(Some),
    };
    let name = |a: &Shape| a.name().or_else(|| a.id.clone());
    // --- rows that belong to the shapes ---
    let id = s.text(&at("id"))?;
    let code = |a: &Shape| match id {
        Some(f) => a.text(f).or_else(|| a.id.clone().filter(|_| f == "id")),
        None => a.id.clone().or_else(|| a.name()),
    };
    let mut joined: HashMap<String, Row> = HashMap::new();
    if let Some(v) = s.get(&at("rows")) {
        let path = s.whole(&at("rows"));
        let rows = data::read(b, v, s.source, &path)?;
        let Some(key) = s.text(&at("key"))? else {
            return s.bad(
                &at("rows"),
                "“key” must name the column that holds the name of the region",
            );
        };
        let known: std::collections::HashSet<String> = shapes.all.iter().filter_map(&code).collect();
        let mut wrong = vec![];
        for r in &rows.rows {
            let mut say = |m: String| wrong.push((rows.place(s.source, r.no, key), format!("row {}: {m}", r.no)));
            match r.cells.get(key).map(written) {
                None => say(format!("“{key}” is missing")),
                Some(k) if !known.contains(&k) => say(format!("no region is called “{k}”")),
                Some(k) if joined.contains_key(&k) => say(format!("“{k}” is there already; the first row counts")),
                Some(k) => {
                    joined.insert(k, r.clone());
                }
            }
        }
        tell(b, wrong.into_iter());
    }
    let cell = |a: &Shape, f: &str| -> Option<Cell> {
        if let Some(c) = code(a).and_then(|c| joined.get(&c)).and_then(|r| r.cells.get(f)) {
            return Some(c.clone());
        }
        data::text(a.about.get(f)?)
    };
    let (value, kind) = (s.text(&at("value"))?, s.text(&at("color"))?);
    if value.is_some() && kind.is_some() {
        return s.bad(
            &at("color"),
            "regions are coloured by “value” or by “color”, not by both",
        );
    }
    let numbers = Numbers::read(b, s, &at("format"))?;
    let heading = s.text(&at("legend"))?;
    let mut values: Vec<Option<f64>> = vec![None; shapes.all.len()];
    let mut fills: Vec<Option<Rgb>> = vec![None; shapes.all.len()];
    let mut sayings: Vec<String> = vec![String::new(); shapes.all.len()];
    if let Some(f) = value {
        let p = s.at(&at("value"));
        let mut none = vec![];
        for (i, a) in shapes.all.iter().enumerate().filter(|a| !a.1.areas.is_empty()) {
            match cell(a, f) {
                Some(Cell::Number(n)) => values[i] = Some(n),
                other => none.push(match other {
                    Some(c) => format!(
                        "{} (“{}” is no number)",
                        name(a).unwrap_or(format!("feature {}", a.no)),
                        written(&c)
                    ),
                    None => name(a).unwrap_or(format!("feature {}", a.no)),
                }),
            }
        }
        let known: Vec<f64> = values.iter().flatten().copied().collect();
        if known.is_empty() {
            return s.bad(&at("value"), format!("no region has a number in “{f}”"));
        }
        if !none.is_empty() {
            let more = none.len().saturating_sub(12);
            none.truncate(12);
            let more = if more > 0 {
                format!(" and {more} more")
            } else {
                String::new()
            };
            b.note(p.0, p.1, format!("no number in “{f}” for {}{more}", none.join(", ")));
        }
        let mut lo = known.iter().copied().fold(f64::MAX, f64::min);
        let mut hi = known.iter().copied().fold(f64::MIN, f64::max);
        told.push(format!("{f} from {} to {}", numbers.text(lo), numbers.text(hi)));
        if let Some(d) = s.get(&at("domain")) {
            let d: Vec<f64> = d
                .as_array()
                .map(|d| d.iter().filter_map(Value::as_f64).collect())
                .unwrap_or_default();
            match d[..] {
                [a, z] if a < z => (lo, hi) = (a, z),
                _ => return s.bad(&at("domain"), "“domain” is [lowest, highest]"),
            }
        }
        let scheme = s.text(&at("scheme"))?.unwrap_or("");
        let Some(shades) = ramp(&b.theme, scheme) else {
            return s.bad(
                &at("scheme"),
                format!("the colours “{scheme}” are not known; blues, greens, greys, oranges, purples, reds, redblue and blueorange are"),
            );
        };
        let steps = match s.get(&at("steps")) {
            None => None,
            Some(v) => match v.as_u64().filter(|n| (2..=9).contains(n)) {
                Some(n) => Some(n as usize),
                None => return s.bad(&at("steps"), "“steps” is a number from 2 to 9"),
            },
        };
        let wide = hi - lo;
        let share = |v: f64| {
            if wide > 0.0 {
                ((v - lo) / wide).clamp(0.0, 1.0)
            } else {
                0.5
            }
        };
        let class = |v: f64, n: usize| ((share(v) * n as f64) as usize).min(n - 1);
        let tint = |c: usize, n: usize| shade(&shades, c as f64 / (n - 1) as f64);
        for (i, v) in values.iter().enumerate().filter(|v| !shapes.all[v.0].areas.is_empty()) {
            fills[i] = Some(match (v, steps) {
                (None, _) => EMPTY,
                (Some(v), Some(n)) => tint(class(*v, n), n),
                (Some(v), None) => shade(&shades, share(*v)),
            });
            sayings[i] = v.map_or(format!("{f}: no number"), |v| format!("{f}: {}", numbers.text(v)));
        }
        let title = heading.unwrap_or(f).to_owned();
        let blank = values
            .iter()
            .zip(&shapes.all)
            .any(|(v, a)| v.is_none() && !a.areas.is_empty());
        let nothing = ("No data".to_owned(), EMPTY, Form::Square);
        match steps {
            Some(n) if wide > 0.0 => {
                let cut = |i: usize| numbers.text(tidied(lo + wide * i as f64 / n as f64, wide));
                let mut keys: Vec<_> = (0..n)
                    .map(|i| (format!("{} – {}", cut(i), cut(i + 1)), tint(i, n), Form::Square))
                    .collect();
                keys.extend(blank.then_some(nothing));
                legends.push(Legend::Keys { title, keys });
            }
            _ => {
                legends.push(Legend::Ramp {
                    title,
                    ends: [numbers.text(lo), numbers.text(hi)],
                    colours: (0..24).map(|i| shade(&shades, i as f64 / 23.0)).collect(),
                });
                if blank {
                    legends.push(Legend::Keys {
                        title: String::new(),
                        keys: vec![nothing],
                    });
                }
            }
        }
    }
    if let Some(f) = kind {
        let mut names: Vec<String> = vec![];
        for (i, a) in shapes.all.iter().enumerate().filter(|a| a.1.points.is_empty()) {
            let Some(n) = cell(a, f).map(|c| written(&c)) else {
                fills[i] = Some(EMPTY);
                continue;
            };
            let j = names.iter().position(|m| *m == n).unwrap_or_else(|| {
                names.push(n.clone());
                names.len() - 1
            });
            fills[i] = Some(between(WHITE, b.theme.hue(j), 0.72));
            sayings[i] = format!("{f}: {n}");
        }
        if names.is_empty() {
            return s.bad(&at("color"), format!("no region has “{f}”"));
        }
        if names.len() > 8 {
            let p = s.at(&at("color"));
            b.note(
                p.0,
                p.1,
                format!("{} names share 8 colours; the table tells them apart", names.len()),
            );
        }
        told.push(format!(
            "coloured by {f}: {}",
            names.join(", ").chars().take(300).collect::<String>()
        ));
        legends.push(Legend::Keys {
            title: heading.unwrap_or(f).to_owned(),
            keys: names
                .iter()
                .take(24)
                .enumerate()
                .map(|(j, n)| (n.clone(), between(WHITE, b.theme.hue(j), 0.72), Form::Square))
                .collect(),
        });
    }

    // --- table and what is drawn ---
    let used: Vec<&str> = value.into_iter().chain(kind).collect();
    let mut head = vec!["Name".to_owned(), "Kind".to_owned()];
    head.extend(used.iter().map(|f| (*f).to_owned()));
    table.push(head);
    let mut out = vec![];
    let mut counts = [0usize; 3];
    let mut colours = vec![];
    for (i, a) in shapes.all.into_iter().enumerate() {
        let what = if !a.areas.is_empty() {
            0
        } else if !a.lines.is_empty() {
            1
        } else {
            2
        };
        counts[what] += 1;
        let shown = name(&a).unwrap_or_default();
        let mut row = vec![shown.clone(), ["Area", "Line", "Point"][what].to_owned()];
        row.extend(
            used.iter()
                .map(|f| cell(&a, f).map(|c| written(&c)).unwrap_or_default()),
        );
        table.push(row);
        let mut paint = |k: &str| {
            let t = a.text(k)?;
            let c = colour(&t);
            if c.is_none() {
                colours.push(t);
            }
            c
        };
        let faint = a
            .about
            .get("fill-opacity")
            .and_then(Value::as_f64)
            .unwrap_or(1.0)
            .clamp(0.0, 1.0);
        let fill = fills[i].or_else(|| paint("fill").map(|c| between(WHITE, c, faint)));
        let line = paint("stroke");
        let _ = paint("marker-color");
        let mut said = shown.clone();
        if !sayings[i].is_empty() {
            said = format!("{said}\n{}", sayings[i]).trim().to_owned();
        }
        out.push(Area {
            fill,
            line,
            width: a
                .about
                .get("stroke-width")
                .and_then(Value::as_f64)
                .filter(|w| w.is_finite())
                .map_or(0.7, |w| (w * 0.75).clamp(0.0, 10.0)),
            name: match label {
                Some(None) => None,
                Some(Some(f)) => cell(&a, f).map(|c| match c {
                    Cell::Number(n) => numbers.text(n),
                    Cell::Text(t) => t,
                }),
                None => a.name(),
            },
            said,
            shape: a,
        });
    }
    if let (Some(Some(f)), true) = (label, !out.is_empty() && out.iter().all(|a| a.name.is_none())) {
        let p = s.at(&at("label"));
        b.note(p.0, p.1, format!("no region has “{f}”, so there are no names"));
    }
    for c in colours.into_iter().take(20) {
        b.note(0, 0, format!("the colour “{c}” is not known"));
    }
    for (n, (one, many)) in counts
        .into_iter()
        .zip([("area", "areas"), ("line", "lines"), ("point", "points")])
    {
        if n > 0 {
            told.push(super::diagrams::some(n, one, many));
        }
    }
    Ok(out)
}
/// Without the last digits that come from dividing.
fn tidied(v: f64, wide: f64) -> f64 {
    let unit = 10f64.powf((wide.log10() - 3.0).floor());
    let v = (v / unit).round() * unit;
    format!("{v:.9}").parse().unwrap_or(v)
}

/// Markers out of rows with a longitude and a latitude.
fn points(
    b: &mut Board,
    s: &Settings,
    legends: &mut Vec<Legend>,
    table: &mut Vec<Vec<String>>,
    told: &mut Vec<String>,
) -> Made<Vec<Spot>> {
    let at = |k: &'static str| ["points", k];
    if s.get(&["points"]).is_none() {
        return Ok(vec![]);
    }
    s.known(
        b,
        &["points"],
        &[
            "data",
            "longitude",
            "latitude",
            "label",
            "size",
            "color",
            "legend",
            "format",
        ],
    );
    let Some(v) = s.get(&at("data")) else {
        return s.bad(
            &["points"],
            "“data” is missing: {\"values\": […]} or {\"url\": \"chosen file\"}",
        );
    };
    let path = s.whole(&at("data"));
    let rows = data::read(b, v, s.source, &path)?;
    if rows.rows.len() > MOST_POINTS {
        return s.bad(&at("data"), format!("more than {MOST_POINTS} markers are not drawn"));
    }
    let (lon, lat) = (
        s.text(&at("longitude"))?.unwrap_or("longitude"),
        s.text(&at("latitude"))?.unwrap_or("latitude"),
    );
    let (label, size, kind) = (s.text(&at("label"))?, s.text(&at("size"))?, s.text(&at("color"))?);
    let numbers = Numbers::read(b, s, &at("format"))?;
    let mut wrong = vec![];
    let mut found = vec![];
    for r in &rows.rows {
        let mut say = |f: &str, m: String| {
            wrong.push((
                rows.place(s.source, r.no, f),
                format!("row {}: {m}; it was left out", r.no),
            ))
        };
        let mut get = |f: &str| match r.cells.get(f) {
            Some(Cell::Number(n)) => Some(*n),
            Some(Cell::Text(t)) => {
                say(f, format!("“{t}” in “{f}” is no number"));
                None
            }
            None => {
                say(f, format!("“{f}” is missing"));
                None
            }
        };
        let (Some(x), Some(y)) = (get(lon), get(lat)) else {
            continue;
        };
        let amount = match size.map(&mut get) {
            None => None,
            Some(None) => continue,
            Some(Some(n)) if n < 0.0 => {
                say(size.unwrap_or(""), format!("the size {} is below zero", exact(n)));
                continue;
            }
            Some(n) => n,
        };
        match shapes::valid(x, y) {
            Ok(p) => found.push((r, p, amount)),
            Err(m) => say(if y.abs() > 90.0 { lat } else { lon }, m),
        }
    }
    let left = wrong.len();
    tell(b, wrong.into_iter());
    if found.is_empty() {
        return s.bad(&at("data"), "no row has a valid place");
    }
    for (k, f) in [("label", label), ("color", kind)] {
        if let Some(f) = f.filter(|f| !found.iter().any(|r| r.0.cells.contains_key(*f))) {
            let p = s.at(&["points", k]);
            b.note(p.0, p.1, format!("no row has “{f}”"));
        }
    }
    let most = found.iter().filter_map(|f| f.2).fold(0.0, f64::max);
    let mut names: Vec<String> = vec![];
    let mut used: Vec<&str> = vec![];
    for f in [size, kind].into_iter().flatten() {
        if !used.contains(&f) {
            used.push(f);
        }
    }
    // Rows go under the table of the regions, with columns of their own behind it.
    if table.is_empty() {
        table.push(vec!["Name".into(), "Kind".into()]);
    }
    let first = table[0].len();
    table[0].extend(used.iter().copied().chain(["Longitude", "Latitude"]).map(str::to_owned));
    let wide = table[0].len();
    table.iter_mut().for_each(|r| r.resize(wide, String::new()));
    let mut out = vec![];
    for (r, p, amount) in &found {
        let name = label
            .and_then(|f| r.cells.get(f))
            .map(written)
            .filter(|n| !n.is_empty());
        let group = kind.and_then(|f| r.cells.get(f)).map(written);
        let j = group.map(|n| {
            names.iter().position(|m| *m == n).unwrap_or_else(|| {
                names.push(n);
                names.len() - 1
            })
        });
        let mut said = name.clone().unwrap_or_default();
        for f in &used {
            if let Some(c) = r.cells.get(*f) {
                said += &format!(
                    "\n{f}: {}",
                    if let Cell::Number(n) = c {
                        numbers.text(*n)
                    } else {
                        written(c)
                    }
                );
            }
        }
        let mut row = vec![name.clone().unwrap_or_default(), "Point".into()];
        row.resize(first, String::new());
        row.extend(used.iter().map(|f| r.cells.get(*f).map(written).unwrap_or_default()));
        row.extend([exact(p.0), exact(p.1)]);
        table.push(row);
        out.push(Spot {
            at: *p,
            name,
            // The area of a marker shows its number.
            size: match amount {
                Some(n) if most > 0.0 => (n / most).sqrt() * 11.0,
                Some(_) => 0.0,
                None => 3.8,
            }
            .max(1.2),
            colour: match (kind, j) {
                (None, _) if b.theme.grey => [60; 3],
                (None, _) => [190, 48, 48],
                (_, Some(j)) => b.theme.hue(j),
                (_, None) => [120; 3],
            },
            form: j
                .filter(|_| size.is_none())
                .map_or(Form::Round, |j| FORMS[j % FORMS.len()]),
            said: said.trim().to_owned(),
        });
    }
    if names.len() > 8 {
        let p = s.at(&at("color"));
        b.note(
            p.0,
            p.1,
            format!("{} names share 8 colours; the table tells them apart", names.len()),
        );
    }
    if !names.is_empty() {
        let form = |j: usize| {
            if size.is_none() {
                FORMS[j % FORMS.len()]
            } else {
                Form::Round
            }
        };
        legends.push(Legend::Keys {
            title: s.text(&at("legend"))?.or(kind).unwrap_or("").to_owned(),
            keys: names
                .iter()
                .take(24)
                .enumerate()
                .map(|(j, n)| (n.clone(), b.theme.hue(j), form(j)))
                .collect(),
        });
    }
    if let (Some(f), true) = (size, most > 0.0) {
        let top = 10f64.powf(most.log10().floor());
        let top = top
            * [5.0, 2.0, 1.0]
                .into_iter()
                .find(|m| m * top <= most * 1.0001)
                .unwrap_or(1.0);
        legends.push(Legend::Keys {
            title: f.to_owned(),
            keys: [top, top / 5.0]
                .into_iter()
                .map(|v| {
                    (
                        numbers.text(tidied(v, most)),
                        b.theme.line,
                        Form::Ring((v / most).sqrt() * 11.0),
                    )
                })
                .collect(),
        });
    }
    told.push(super::diagrams::some(out.len(), "marker", "markers"));
    if left > 0 {
        told.push(format!("{left} rows without a valid place were left out"));
    }
    Ok(out)
}
