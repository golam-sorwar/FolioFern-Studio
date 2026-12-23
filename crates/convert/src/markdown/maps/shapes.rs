//! Points, lines and areas out of GeoJSON and TopoJSON, and how the round earth is laid flat.
use crate::markdown::board::{trouble, Made};
use serde_json::{Map, Value};

/// Longitude and latitude, or a place on paper.
pub type P = (f64, f64);
/// More positions than this are not read.
const MOST: usize = 600_000;
const DEEPEST: usize = 8;

#[derive(Debug, Clone, Default)]
pub struct Shape {
    pub points: Vec<P>,
    pub lines: Vec<Vec<P>>,
    /// The first ring of each area is its outside; the others are holes.
    pub areas: Vec<Vec<Vec<P>>>,
    pub about: Map<String, Value>,
    pub id: Option<String>,
    /// Counted from 1, as a person would.
    pub no: usize,
}
impl Shape {
    pub fn text(&self, field: &str) -> Option<String> {
        words(self.about.get(field)?)
    }
    pub fn name(&self) -> Option<String> {
        ["name", "title", "NAME", "Name"].iter().find_map(|k| self.text(k))
    }
    fn count(&self) -> usize {
        self.points.len()
            + self.lines.iter().map(Vec::len).sum::<usize>()
            + self.areas.iter().flatten().map(Vec::len).sum::<usize>()
    }
    fn all(&mut self) -> impl Iterator<Item = &mut Vec<P>> {
        self.lines.iter_mut().chain(self.areas.iter_mut().flatten())
    }
}
pub fn words(v: &Value) -> Option<String> {
    match v {
        Value::String(s) if !s.trim().is_empty() => Some(s.trim().to_owned()),
        Value::Number(n) => Some(n.to_string()),
        _ => None,
    }
}
/// What was read, and what had to be left out.
#[derive(Debug, Default)]
pub struct Shapes {
    pub all: Vec<Shape>,
    /// The feature, counted from 1, and what is wrong with it.
    pub wrong: Vec<(usize, String)>,
}
struct Reader<'a> {
    out: Shapes,
    count: usize,
    /// Lines that TopoJSON shapes share.
    arcs: Vec<Vec<P>>,
    topo: Option<&'a Value>,
}

/// Checks a position and says in words what is wrong.
pub fn valid(lon: f64, lat: f64) -> Result<P, String> {
    if !lon.is_finite() || !lat.is_finite() {
        return Err("a coordinate is no number".into());
    }
    if lat.abs() > 90.0 {
        let hint = if lat.abs() <= 180.0 && lon.abs() <= 90.0 {
            "; the longitude comes first"
        } else {
            ""
        };
        return Err(format!("the latitude {lat} is not between −90 and 90{hint}"));
    }
    if lon.abs() > 180.0 {
        return Err(format!("the longitude {lon} is not between −180 and 180"));
    }
    Ok((lon, lat))
}
fn position(v: &Value) -> Result<P, String> {
    let a = v
        .as_array()
        .filter(|a| a.len() >= 2)
        .ok_or("a position needs a longitude and a latitude")?;
    match (a[0].as_f64(), a[1].as_f64()) {
        (Some(x), Some(y)) => valid(x, y),
        _ => Err("a coordinate is no number".into()),
    }
}
fn list(v: Option<&Value>) -> Result<&Vec<Value>, String> {
    v.and_then(Value::as_array)
        .ok_or_else(|| "its coordinates are missing".into())
}
impl Reader<'_> {
    fn path(&mut self, v: &Value, least: usize) -> Result<Vec<P>, String> {
        let mut out = vec![];
        if self.topo.is_some() {
            for (i, a) in list(Some(v))?.iter().enumerate() {
                let no = a.as_i64().ok_or("a part of a line is no number")?;
                let at = usize::try_from(if no < 0 { !no } else { no }).unwrap_or(usize::MAX);
                let arc = self
                    .arcs
                    .get(at)
                    .ok_or_else(|| format!("the shared line {no} is missing"))?;
                self.count += arc.len();
                if self.count > MOST {
                    return Err("too many positions".into());
                }
                // Neighbouring parts share a position.
                let from = usize::from(i > 0);
                if no < 0 {
                    out.extend(arc.iter().rev().skip(from));
                } else {
                    out.extend(arc.iter().skip(from));
                }
            }
        } else {
            for (i, p) in list(Some(v))?.iter().enumerate() {
                out.push(position(p).map_err(|m| format!("position {}: {m}", i + 1))?);
            }
            self.count += out.len();
        }
        if out.len() < least {
            return Err(format!("{} positions are too few here; {least} are needed", out.len()));
        }
        Ok(out)
    }
    fn area(&mut self, v: &Value) -> Result<Vec<Vec<P>>, String> {
        let mut rings = vec![];
        for (i, r) in list(Some(v))?.iter().enumerate() {
            let mut r = self
                .path(r, 3)
                .map_err(|m| if i == 0 { m } else { format!("hole {i}: {m}") })?;
            if r.first() != r.last() {
                r.push(r[0]);
            }
            if r.len() < 4 {
                return Err("a ring needs four positions, the last one like the first".into());
            }
            rings.push(r);
        }
        if rings.is_empty() {
            return Err("its rings are missing".into());
        }
        Ok(rings)
    }
    fn point(&self, v: &Value) -> Result<P, String> {
        let Some(t) = self.topo.and_then(|t| t.get("transform")) else {
            return position(v);
        };
        let p = v
            .as_array()
            .filter(|a| a.len() >= 2)
            .ok_or("a position needs two numbers")?;
        let (s, m) = moves(t)?;
        match (p[0].as_f64(), p[1].as_f64()) {
            (Some(x), Some(y)) => valid(x * s.0 + m.0, y * s.1 + m.1),
            _ => Err("a coordinate is no number".into()),
        }
    }
    fn geometry(&mut self, g: &Value, s: &mut Shape, depth: usize) -> Result<(), String> {
        if depth > DEEPEST {
            return Err("collections stand in each other too deeply".into());
        }
        let key = if self.topo.is_some() { "arcs" } else { "coordinates" };
        let c = g.get(key);
        match g.get("type").and_then(Value::as_str) {
            Some("Point") => {
                let p = self.point(g.get("coordinates").ok_or("its coordinates are missing")?)?;
                s.points.push(p);
            }
            Some("MultiPoint") => {
                for (i, p) in list(g.get("coordinates"))?.iter().enumerate() {
                    s.points
                        .push(self.point(p).map_err(|m| format!("position {}: {m}", i + 1))?);
                }
            }
            Some("LineString") => s.lines.push(self.path(c.ok_or("its coordinates are missing")?, 2)?),
            Some("MultiLineString") => {
                for l in list(c)? {
                    s.lines.push(self.path(l, 2)?);
                }
            }
            Some("Polygon") => s.areas.push(self.area(c.ok_or("its coordinates are missing")?)?),
            Some("MultiPolygon") => {
                for a in list(c)? {
                    s.areas.push(self.area(a)?);
                }
            }
            Some("GeometryCollection") => {
                for g in list(g.get("geometries"))? {
                    self.geometry(g, s, depth + 1)?;
                }
            }
            Some(k) => return Err(format!("the kind “{k}” is not known")),
            None => return Err("“type” is missing".into()),
        }
        Ok(())
    }
    /// One feature. A wrong part leaves the whole feature out, so that half of it is never shown as all.
    fn feature(&mut self, g: Option<&Value>, about: Option<&Value>, id: Option<&Value>, no: usize) {
        let mut s = Shape {
            about: about.and_then(Value::as_object).cloned().unwrap_or_default(),
            id: id.and_then(words),
            no,
            ..Default::default()
        };
        let done = match g {
            None | Some(Value::Null) => Err("it has no geometry".into()),
            Some(g) => self.geometry(g, &mut s, 0),
        };
        match done {
            Ok(()) => self.out.all.push(s),
            Err(m) => {
                let name = s.name().or(s.id).map(|n| format!(" “{n}”")).unwrap_or_default();
                self.out.wrong.push((no, format!("feature {no}{name}: {m}")));
            }
        }
    }
}
fn moves(t: &Value) -> Result<(P, P), String> {
    let two = |k: &str| {
        let a = t.get(k)?.as_array()?;
        Some((a.first()?.as_f64()?, a.get(1)?.as_f64()?))
    };
    two("scale")
        .zip(two("translate"))
        .ok_or_else(|| "“transform” needs “scale” and “translate”".into())
}
fn arcs(v: &Value) -> Result<Vec<Vec<P>>, String> {
    let t = v.get("transform").map(moves).transpose()?;
    let mut count = 0;
    let mut out = vec![];
    for (no, a) in list(v.get("arcs"))?.iter().enumerate() {
        let mut now = (0.0, 0.0);
        let mut line = vec![];
        for p in list(Some(a))? {
            let bad = || format!("the shared line {no} has a wrong position");
            let q = p.as_array().filter(|p| p.len() >= 2).ok_or_else(bad)?;
            let q = q[0].as_f64().zip(q[1].as_f64()).ok_or_else(bad)?;
            let q = match t {
                Some((s, m)) => {
                    // Each position counts from the one before it.
                    now = (now.0 + q.0, now.1 + q.1);
                    let (x, y) = (now.0 * s.0 + m.0, now.1 * s.1 + m.1);
                    // Rounding may pass the edge of the world by a hair.
                    let near = |v: f64, most: f64| if v.abs() < most + 1e-6 { v.clamp(-most, most) } else { v };
                    (near(x, 180.0), near(y, 90.0))
                }
                None => q,
            };
            line.push(valid(q.0, q.1).map_err(|m| format!("the shared line {no}: {m}"))?);
            count += 1;
            if count > MOST {
                return Err(format!("more than {MOST} positions are not read"));
            }
        }
        out.push(line);
    }
    Ok(out)
}
/// Reads a file or the source of a fence. `object` chooses one of the objects of a TopoJSON file.
pub fn read(v: &Value, object: Option<&str>) -> Result<Shapes, String> {
    let kind = v.get("type").and_then(Value::as_str);
    let topo = kind == Some("Topology");
    let mut r = Reader {
        out: Shapes::default(),
        count: 0,
        arcs: if topo { arcs(v)? } else { vec![] },
        topo: topo.then_some(v),
    };
    match kind {
        Some("Topology") => {
            let all = v
                .get("objects")
                .and_then(Value::as_object)
                .ok_or("“objects” is missing")?;
            let names = || all.keys().map(|k| format!("“{k}”")).collect::<Vec<_>>().join(", ");
            let o = match object {
                Some(n) => all
                    .get(n)
                    .ok_or_else(|| format!("there is no object “{n}”; there are {}", names()))?,
                None if all.len() > 1 => return Err(format!("“object” must say which one is meant: {}", names())),
                None => all.values().next().ok_or("“objects” is empty")?,
            };
            let one = std::slice::from_ref(o);
            let list = match o.get("geometries").and_then(Value::as_array) {
                Some(l) => l.as_slice(),
                None => one,
            };
            for (i, g) in list.iter().enumerate() {
                r.feature(Some(g), g.get("properties"), g.get("id"), i + 1);
            }
        }
        Some("FeatureCollection") => {
            for (i, f) in list(v.get("features"))
                .map_err(|_| "“features” is missing")?
                .iter()
                .enumerate()
            {
                r.feature(f.get("geometry"), f.get("properties"), f.get("id"), i + 1);
                if r.count > MOST {
                    break;
                }
            }
        }
        Some("Feature") => r.feature(v.get("geometry"), v.get("properties"), v.get("id"), 1),
        Some(_) => r.feature(Some(v), None, None, 1),
        None => return Err("“type” is missing; this is neither GeoJSON nor TopoJSON".into()),
    }
    if r.count > MOST || r.out.all.iter().map(Shape::count).sum::<usize>() > MOST {
        return Err(format!("more than {MOST} positions are not read"));
    }
    for s in &mut r.out.all {
        for l in s.all() {
            joined(l);
        }
    }
    Ok(r.out)
}
/// A line that passes the 180th degree goes on beyond it instead of around the world.
fn joined(l: &mut [P]) {
    let mut by = 0.0;
    for i in 1..l.len() {
        let d = l[i].0 + by - l[i - 1].0;
        if d > 180.0 {
            by -= 360.0;
        } else if d < -180.0 {
            by += 360.0;
        }
        l[i].0 += by;
    }
}
/// Moves whole parts by full turns so that they stand nearest to a longitude.
pub fn around(s: &mut Shape, middle: f64) {
    let by = |l: &[P]| {
        let (lo, hi) = l.iter().fold((f64::MAX, f64::MIN), |a, p| (a.0.min(p.0), a.1.max(p.0)));
        -(((lo + hi) / 2.0 - middle) / 360.0).round() * 360.0
    };
    for p in &mut s.points {
        p.0 += by(&[*p]);
    }
    for l in &mut s.lines {
        let d = by(l);
        l.iter_mut().for_each(|p| p.0 += d);
    }
    for a in &mut s.areas {
        let d = by(&a[0]);
        a.iter_mut().flatten().for_each(|p| p.0 += d);
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Projection {
    /// Degrees as they are, narrower by how far the middle lies from the equator.
    Plain,
    Mercator,
    /// Keeps the size of areas.
    EqualEarth,
}
impl Projection {
    pub fn named(t: &str) -> Option<Self> {
        Some(match t.to_ascii_lowercase().replace([' ', '-', '_'], "").as_str() {
            "equirectangular" | "platecarree" => Self::Plain,
            "mercator" | "webmercator" => Self::Mercator,
            "equalearth" => Self::EqualEarth,
            _ => return None,
        })
    }
    /// A place on paper, upwards positive, in degrees at the equator.
    pub fn flat(self, (lon, lat): P, middle: P) -> P {
        let x = lon - middle.0;
        match self {
            Self::Plain => (x * middle.1.to_radians().cos().max(0.05), lat),
            Self::Mercator => {
                let a = lat.clamp(-85.0511, 85.0511).to_radians();
                (x, (std::f64::consts::FRAC_PI_4 + a / 2.0).tan().ln().to_degrees())
            }
            Self::EqualEarth => {
                const A: [f64; 4] = [1.340264, -0.081106, 0.000893, 0.003796];
                let m = 3f64.sqrt() / 2.0;
                let t = (m * lat.to_radians().sin()).asin();
                let (q, q6) = (t * t, t.powi(6));
                let down = m * (A[0] + 3.0 * A[1] * q + q6 * (7.0 * A[2] + 9.0 * A[3] * q));
                (
                    x * t.cos() / down,
                    (t * (A[0] + A[1] * q + q6 * (A[2] + A[3] * q))).to_degrees(),
                )
            }
        }
    }
    /// A line with places between its positions where the projection bends it.
    pub fn line(self, l: &[P], middle: P) -> Vec<P> {
        let mut out = Vec::with_capacity(l.len());
        for (i, p) in l.iter().enumerate() {
            if let (Some(q), true) = (i.checked_sub(1).map(|i| l[i]), self != Self::Plain) {
                let far = (p.0 - q.0).abs().max((p.1 - q.1).abs());
                let n = (far / 3.0).ceil().clamp(1.0, 240.0) as usize;
                for j in 1..n {
                    let k = j as f64 / n as f64;
                    out.push(self.flat((q.0 + (p.0 - q.0) * k, q.1 + (p.1 - q.1) * k), middle));
                }
            }
            out.push(self.flat(*p, middle));
        }
        out
    }
}
/// Twice the area inside a ring; the sign tells its direction.
pub fn turning(r: &[P]) -> f64 {
    r.windows(2).map(|w| w[0].0 * w[1].1 - w[1].0 * w[0].1).sum()
}
/// A place inside of an area where words fit best: the middle of its widest stretch near its middle.
pub fn inside(rings: &[Vec<P>]) -> Option<(P, f64)> {
    let r = rings.first()?;
    let (lo, hi) = r.iter().fold((f64::MAX, f64::MIN), |a, p| (a.0.min(p.1), a.1.max(p.1)));
    let stretches = |y: f64| -> Vec<[f64; 2]> {
        let mut cuts: Vec<f64> = rings
            .iter()
            .flat_map(|r| r.windows(2))
            .filter(|w| (w[0].1 <= y) != (w[1].1 <= y))
            .map(|w| w[0].0 + (y - w[0].1) / (w[1].1 - w[0].1) * (w[1].0 - w[0].0))
            .collect();
        cuts.sort_by(f64::total_cmp);
        cuts.as_chunks::<2>().0.to_vec()
    };
    let mut best: Option<(P, f64)> = None;
    for i in 1..12 {
        let k = i as f64 / 12.0;
        let y = lo + (hi - lo) * k;
        // Words have a height, so what lies just above and below counts too.
        let near = [-0.05, 0.05].map(|d| stretches(y + (hi - lo) * d));
        for c in stretches(y) {
            let middle = (c[0] + c[1]) / 2.0;
            let mut own = c;
            for n in &near {
                match n.iter().find(|n| n[0] <= middle && middle <= n[1]) {
                    Some(n) => own = [own[0].max(n[0]), own[1].min(n[1])],
                    None => own = [middle; 2],
                }
            }
            // Words look best away from the ends.
            let worth = (own[1] - own[0]) * (1.0 - (k - 0.5).abs());
            if best.is_none_or(|b| worth > b.1 * 1.02) {
                best = Some((((own[0] + own[1]) / 2.0, y), worth));
            }
        }
    }
    best
}

/// A mistake in the source or in a chosen file, as a trouble at a place.
pub fn at<T>(r: Result<T, String>, p: (usize, usize), file: Option<&str>) -> Made<T> {
    r.map_err(|m| match file {
        Some(f) => trouble(p.0, p.1, format!("“{f}”: {m}")),
        None => trouble(p.0, p.1, m),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    #[test]
    fn projections_match_known_places() {
        let near = |a: P, b: P| assert!((a.0 - b.0).abs() < 1e-3 && (a.1 - b.1).abs() < 1e-3, "{a:?} {b:?}");
        near(Projection::Mercator.flat((90.0, 85.0511), (0.0, 0.0)), (90.0, 180.0));
        near(Projection::Mercator.flat((10.0, 0.0), (10.0, 0.0)), (0.0, 0.0));
        near(Projection::Plain.flat((10.0, 60.0), (0.0, 60.0)), (5.0, 60.0));
        // The pole is a line of 0.5922 times the equator, and the map is 2.0546 times as wide as high.
        let (e, p) = (
            Projection::EqualEarth.flat((180.0, 0.0), (0.0, 0.0)),
            Projection::EqualEarth.flat((180.0, 90.0), (0.0, 0.0)),
        );
        assert!((e.0 / p.1 - 2.05458).abs() < 1e-3, "{e:?} {p:?}");
        assert!((p.0 / e.0 - 0.59247).abs() < 1e-3, "{e:?} {p:?}");
        // Equal areas on the ground are equal on paper.
        let size = |lat: f64| {
            let r = [(0.0, lat), (1.0, lat), (1.0, lat + 1.0), (0.0, lat + 1.0), (0.0, lat)];
            turning(&Projection::EqualEarth.line(&r, (0.0, 0.0))) / (lat + 0.5).to_radians().cos()
        };
        assert!((size(0.0) / size(70.0) - 1.0).abs() < 1e-3);
    }
    #[test]
    fn shared_lines_become_rings() {
        let v = json!({"type":"Topology","transform":{"scale":[0.5,0.5],"translate":[10,20]},
            "arcs":[[[0,0],[2,0],[0,2]],[[2,2],[-2,0],[0,-2]]],
            "objects":{"a":{"type":"GeometryCollection","geometries":[
                {"type":"Polygon","arcs":[[0,1]],"id":7,"properties":{"name":"Box"}},
                {"type":"LineString","arcs":[-1]},{"type":"Point","coordinates":[2,2]},{"type":"Polygon","arcs":[[9]]}]}}});
        let s = read(&v, None).unwrap();
        assert_eq!(
            s.all[0].areas[0][0],
            [(10.0, 20.0), (11.0, 20.0), (11.0, 21.0), (10.0, 21.0), (10.0, 20.0)]
        );
        assert_eq!(
            (s.all[0].id.as_deref(), s.all[0].name().as_deref()),
            (Some("7"), Some("Box"))
        );
        assert_eq!(s.all[1].lines[0], [(11.0, 21.0), (11.0, 20.0), (10.0, 20.0)]);
        assert_eq!(s.all[2].points, [(11.0, 21.0)]);
        assert_eq!(s.wrong, [(4, "feature 4: the shared line 9 is missing".into())]);
        assert!(read(&v, Some("b")).unwrap_err().contains("“a”"));
    }
    #[test]
    fn wrong_positions_are_named() {
        let v = json!({"type":"FeatureCollection","features":[
            {"type":"Feature","properties":{"name":"P"},"geometry":{"type":"Point","coordinates":[10,95]}},
            {"type":"Feature","geometry":{"type":"LineString","coordinates":[[1,2],[200,1]]}},
            {"type":"Feature","geometry":null}]});
        let w = read(&v, None).unwrap().wrong;
        assert_eq!(
            w[0].1,
            "feature 1 “P”: the latitude 95 is not between −90 and 90; the longitude comes first"
        );
        assert_eq!(
            w[1].1,
            "feature 2: position 2: the longitude 200 is not between −180 and 180"
        );
        assert_eq!(w[2].1, "feature 3: it has no geometry");
    }
    #[test]
    fn lines_across_the_date_line_stay_together() {
        let mut l = [(170.0, 0.0), (-170.0, 1.0), (175.0, 2.0)];
        joined(&mut l);
        assert_eq!(l, [(170.0, 0.0), (190.0, 1.0), (175.0, 2.0)]);
    }
    #[test]
    fn words_stand_inside_of_an_area() {
        let square = vec![(0.0, 0.0), (10.0, 0.0), (10.0, 10.0), (0.0, 10.0), (0.0, 0.0)];
        let hole = vec![(3.0, 1.0), (9.0, 1.0), (9.0, 9.0), (3.0, 9.0), (3.0, 1.0)];
        let ((x, y), _) = inside(std::slice::from_ref(&square)).unwrap();
        assert!((x - 5.0).abs() < 0.1 && (y - 5.0).abs() < 1.0);
        let ((x, y), _) = inside(&[square, hole]).unwrap();
        assert!(x < 3.0 || !(1.0..9.0).contains(&y), "{x} {y}");
    }
}
