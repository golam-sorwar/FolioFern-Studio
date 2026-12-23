//! A part of the Vega-Lite grammar: one plot or several layers over each other. Whatever is not known here
//! is named with its place, and never changes a number in silence.
use super::{
    data::{self, Cell, Row, Rows},
    format,
    json::{place, read},
    plot::{exact, pie, ramp, shade, whole, Axis, Bend, Form, Legend, Mark, Plot, Scale, Slice, FORMS},
};
use crate::{
    builtin::{
        chart::{count, first_day, round_step},
        ink::Rgb,
        numbers,
    },
    markdown::board::{colour, on, trouble, Board, Made, TEXT},
};
use serde_json::{Map, Value};
use std::collections::{BTreeMap, HashMap, HashSet};

const LONGEST: usize = 4 << 20;
/// More marks than this can neither be told apart nor printed in reasonable time.
const MOST_MARKS: usize = 20_000;
const MOST_NAMES: usize = 2000;
const TABLE: usize = 5000;

/// A point of a line or area: its number, its place and its two sides.
type Step = (usize, f64, (f64, f64));
#[derive(Debug, Clone, Copy, PartialEq)]
enum Kind {
    Amount,
    Name,
    Day,
}
#[derive(Debug, Clone, Copy, PartialEq)]
enum Sum {
    Count,
    Total,
    Mean,
    Median,
    Min,
    Max,
    Distinct,
}
#[derive(Debug, Clone, Copy, PartialEq)]
enum Pile {
    Zero,
    Share,
    Middle,
    Off,
}
#[derive(Debug, Clone, PartialEq, Default)]
enum Sort {
    #[default]
    Up,
    Down,
    AsGiven,
    List(Vec<String>),
    /// By the other channel or a field, from small to large or the other way.
    By(String, bool),
}
#[derive(Debug, Clone)]
struct Channel {
    field: Option<String>,
    kind: Kind,
    sum: Option<Sum>,
    unit: Option<char>,
    /// `month` alone: the year does not count.
    yearly: bool,
    bin: Option<f64>,
    bins: Option<f64>,
    pile: Option<Pile>,
    sort: Sort,
    title: Option<String>,
    code: Option<String>,
    zero: Option<bool>,
    ends: Option<Vec<Value>>,
    range: Vec<String>,
    scheme: String,
    log: bool,
    back: bool,
    axis: bool,
    grid: Option<bool>,
    /// The same for every row: `value` for looks, `datum` for places.
    value: Option<Value>,
    datum: Option<Val>,
}
#[derive(Debug, Clone, PartialEq)]
enum Val {
    Num(f64),
    Name(String),
}
#[derive(Debug, Clone, Default)]
struct Point {
    v: BTreeMap<&'static str, Val>,
}
impl Point {
    fn num(&self, c: &str) -> Option<f64> {
        match self.v.get(c) {
            Some(Val::Num(v)) => Some(*v),
            _ => None,
        }
    }
    fn key(&self, c: &str) -> String {
        match self.v.get(c) {
            Some(Val::Num(v)) => exact(*v),
            Some(Val::Name(n)) => n.clone(),
            None => String::new(),
        }
    }
}
struct Unit {
    mark: String,
    look: Map<String, Value>,
    channels: BTreeMap<&'static str, Channel>,
    points: Vec<Point>,
    /// From and to on the axis of amounts, when parts are piled up.
    piled: Vec<Option<(f64, f64)>>,
    lying: bool,
}
const CHANNELS: [&str; 16] = [
    "x",
    "y",
    "x2",
    "y2",
    "color",
    "xOffset",
    "yOffset",
    "theta",
    "size",
    "shape",
    "strokeDash",
    "opacity",
    "text",
    "detail",
    "order",
    "tooltip",
];
const MARKS: [&str; 11] = [
    "bar", "line", "area", "point", "circle", "square", "tick", "rect", "arc", "text", "rule",
];

struct Reader<'s> {
    source: &'s str,
}
impl Reader<'_> {
    fn bad<T>(&self, path: &[&str], m: impl Into<String>) -> Made<T> {
        let p = place(self.source, path);
        Err(trouble(p.0, p.1, m))
    }
    fn note(&self, b: &mut Board, path: &[&str], m: impl Into<String>) {
        let p = place(self.source, path);
        b.note(p.0, p.1, m);
    }
    /// Names what is not read, once for each word.
    fn known(&self, b: &mut Board, path: &[&str], o: &Map<String, Value>, names: &[&str]) {
        for k in o.keys().filter(|k| !names.contains(&k.as_str())).take(20) {
            let mut p = path.to_vec();
            p.push(k);
            self.note(b, &p, format!("“{k}” is not supported here and was left out"));
        }
    }
}
fn words(v: Option<&Value>) -> Option<String> {
    match v? {
        Value::String(s) => Some(s.clone()),
        // Several lines.
        Value::Array(a) => Some(a.iter().filter_map(Value::as_str).collect::<Vec<_>>().join("\n")),
        _ => None,
    }
}
/// The text of a day, with its time where it has one.
fn day_text(v: f64) -> String {
    let code = if (v - v.round()).abs() < 1e-6 {
        "yyyy-mm-dd"
    } else {
        "yyyy-mm-dd hh:mm"
    };
    numbers::show(v + 1e-7, code, false).text
}
impl Channel {
    fn unit_code(&self) -> Option<&'static str> {
        match (self.unit?, self.yearly) {
            ('m', true) => Some("mmm"),
            ('y', _) => Some("yyyy"),
            ('m', _) => Some("mmm yyyy"),
            _ => Some("yyyy-mm-dd"),
        }
    }
    /// A value in words, with every digit.
    fn say(&self, v: &Val) -> String {
        match v {
            Val::Name(n) => n.clone(),
            Val::Num(v) if self.kind == Kind::Day => match self.unit_code() {
                Some(c) => numbers::show(*v + 1e-7, c, false).text,
                None => day_text(*v),
            },
            Val::Num(v) => match self.bin {
                Some(w) => format!("{}–{}", exact(*v), exact(crate::builtin::chart::tidy(v + w))),
                None => exact(*v),
            },
        }
    }
    fn shown(&self, v: &Val) -> String {
        match (v, &self.code) {
            (Val::Num(v), Some(c)) => numbers::show(*v, c, false).text,
            (Val::Num(v), None) if self.kind == Kind::Amount && self.bin.is_none() => whole((v * 1e10).round() / 1e10),
            _ => self.say(v),
        }
    }
    fn heading(&self, name: &str) -> String {
        if let Some(t) = &self.title {
            return t.clone();
        }
        let f = self.field.clone().unwrap_or_default();
        match (self.sum, self.unit, self.bin) {
            (Some(Sum::Count), ..) => "Number of rows".into(),
            (Some(s), ..) => {
                let w = match s {
                    Sum::Total => "Sum",
                    Sum::Mean => "Mean",
                    Sum::Median => "Median",
                    Sum::Min => "Smallest",
                    Sum::Max => "Largest",
                    _ => "Different values",
                };
                format!("{w} of {f}")
            }
            _ if f.is_empty() => name.into(),
            _ => f,
        }
    }
    /// The room a value takes on its axis: a bin, a month and the like.
    fn wide(&self, v: f64) -> Option<(f64, f64)> {
        if let Some(w) = self.bin {
            return Some((v, v + w));
        }
        let u = self.unit?;
        Some((v, first_day(count(v + 1e-7, u) + 1, u)))
    }
}
/// The other axis.
fn other(c: &str) -> &'static str {
    if c == "x" {
        "y"
    } else {
        "x"
    }
}

/// Draws a chart and gives a description of it.
pub fn draw(b: &mut Board, source: &str) -> Made<String> {
    if source.len() > LONGEST {
        return Err(trouble(
            0,
            0,
            "this chart is longer than 4 MB; its data can stand in a file",
        ));
    }
    let r = Reader { source };
    let root = read(source)?;
    let Value::Object(top) = &root else {
        return r.bad(&[], "a chart is written as { … }");
    };
    for k in ["facet", "repeat", "concat", "hconcat", "vconcat", "spec"] {
        if top.contains_key(k) {
            return r.bad(
                &[k],
                format!("“{k}” puts several charts together, which is not supported; write one chart for each"),
            );
        }
    }
    r.known(
        b,
        &[],
        top,
        &[
            "$schema",
            "title",
            "description",
            "name",
            "data",
            "mark",
            "encoding",
            "layer",
            "width",
            "height",
            "transform",
            "usermeta",
            "autosize",
            "padding",
        ],
    );
    let rows = match top.get("data") {
        Some(d) => data::read(b, d, source, &["data"])?,
        None if top.get("layer").is_some() => Rows::default(),
        None => return r.bad(&["data"], "“data” is missing"),
    };
    let mut rows = rows;
    if let Some(t) = top.get("transform") {
        transform(&r, &["transform"], t, &mut rows)?;
    }
    let empty = Map::new();
    let shared = top.get("encoding").and_then(Value::as_object).unwrap_or(&empty);
    let mut units = vec![];
    if let Some(l) = top.get("layer") {
        let Some(l) = l.as_array().filter(|l| !l.is_empty() && l.len() <= 20) else {
            return r.bad(&["layer"], "“layer” is a list of 1 to 20 charts");
        };
        for (i, u) in l.iter().enumerate() {
            let i = i.to_string();
            let path = ["layer", i.as_str()];
            let Some(o) = u.as_object() else {
                return r.bad(&path, "a layer is written as { … }");
            };
            r.known(
                b,
                &path,
                o,
                &["mark", "encoding", "transform", "name", "description", "title"],
            );
            let mut enc = shared.clone();
            if let Some(e) = o.get("encoding").and_then(Value::as_object) {
                enc.extend(e.iter().map(|(k, v)| (k.clone(), v.clone())));
            }
            let mut own = rows.clone();
            if let Some(t) = o.get("transform") {
                transform(&r, &["layer", &i, "transform"], t, &mut own)?;
            }
            units.push(unit(b, &r, &path, o.get("mark"), &enc, &own)?);
        }
    } else {
        units.push(unit(b, &r, &[], top.get("mark"), shared, &rows)?);
    }
    let (title, under) = match top.get("title") {
        Some(Value::Object(o)) => (
            words(o.get("text")).unwrap_or_default(),
            words(o.get("subtitle")).unwrap_or_default(),
        ),
        t => (words(t).unwrap_or_default(), String::new()),
    };
    b.table = table(b, &units);
    let told = match words(top.get("description")) {
        Some(d) => d,
        None => told(&units, &title),
    };
    let size = |k: &str, names: usize| match top.get(k) {
        Some(Value::Number(n)) => n.as_f64().map(|v| v * 0.75),
        Some(Value::Object(o)) => o
            .get("step")
            .and_then(Value::as_f64)
            .map(|v| v * 0.75 * names.max(1) as f64),
        _ => None,
    };
    if units.iter().any(|u| u.mark == "arc") {
        if units.iter().any(|u| !matches!(u.mark.as_str(), "arc" | "text")) {
            return r.bad(
                &["layer"],
                "round charts and charts with axes cannot stand over each other",
            );
        }
        let u = units.iter().find(|u| u.mark == "arc").unwrap_or(&units[0]);
        round(b, &r, u, [&title, &under], size("width", 1).or(size("height", 1)))?;
        return Ok(told);
    }
    let mut p = framed(b, &r, &mut units)?;
    let names = |a: &Axis| match &a.scale {
        Scale::Names(n) => n.len(),
        _ => 20,
    };
    p.size = [size("width", names(&p.x)), size("height", names(&p.y))];
    (p.title, p.under) = (title, under);
    p.draw(b)?;
    Ok(told)
}

fn transform(r: &Reader, path: &[&str], t: &Value, rows: &mut Rows) -> Made<()> {
    let all = t.as_array().map_or(std::slice::from_ref(t), Vec::as_slice);
    for (i, t) in all.iter().enumerate() {
        let i = i.to_string();
        let mut p = path.to_vec();
        p.push(&i);
        if let Some(f) = t.get("filter") {
            p.push("filter");
            let Some(test) = filter(f) else {
                return r.bad(&p, "a filter is written as {\"field\": …, \"equal\"/\"lt\"/\"lte\"/\"gt\"/\"gte\"/\"range\"/\"oneOf\": …}; formulas are not supported");
            };
            rows.rows.retain(|r| test(r));
        } else if let Some(f) = t.get("fold").and_then(Value::as_array) {
            let names: Vec<&str> = f.iter().filter_map(Value::as_str).collect();
            let to = t.get("as").and_then(Value::as_array);
            let to = |k: usize, usual: &str| {
                let n = to.and_then(|t| t.get(k)).and_then(Value::as_str);
                n.unwrap_or(usual).to_owned()
            };
            let (key, value) = (to(0, "key"), to(1, "value"));
            if rows.rows.len() * names.len() > 100_000 {
                return r.bad(&p, "this makes more than 100,000 rows");
            }
            let old = std::mem::take(&mut rows.rows);
            for row in old {
                for n in &names {
                    let mut new = row.clone();
                    new.cells.insert(key.clone(), Cell::Text((*n).to_owned()));
                    match row.cells.get(*n) {
                        Some(v) => new.cells.insert(value.clone(), v.clone()),
                        None => new.cells.remove(&value),
                    };
                    rows.rows.push(new);
                }
            }
        } else {
            let what = t.as_object().and_then(|o| o.keys().next()).map_or("", String::as_str);
            return r.bad(
                &p,
                format!("the transform “{what}” is not supported; “filter” and “fold” are"),
            );
        }
    }
    Ok(())
}
type Test = Box<dyn Fn(&Row) -> bool>;
fn filter(f: &Value) -> Option<Test> {
    let o = f.as_object()?;
    if let Some(all) = o.get("and").and_then(Value::as_array) {
        let t: Vec<Test> = all.iter().take(50).map(filter).collect::<Option<_>>()?;
        return Some(Box::new(move |r| t.iter().all(|t| t(r))));
    }
    if let Some(any) = o.get("or").and_then(Value::as_array) {
        let t: Vec<Test> = any.iter().take(50).map(filter).collect::<Option<_>>()?;
        return Some(Box::new(move |r| t.iter().any(|t| t(r))));
    }
    let field = o.get("field")?.as_str()?.to_owned();
    fn order(a: &Cell, b: &Cell) -> Option<std::cmp::Ordering> {
        match (a, b) {
            (Cell::Number(a), Cell::Number(b)) => a.partial_cmp(b),
            (Cell::Text(a), Cell::Text(b)) => match (data::day(a), data::day(b)) {
                (Some(a), Some(b)) => a.partial_cmp(&b),
                _ => Some(a.cmp(b)),
            },
            _ => None,
        }
    }
    for (k, test) in [
        ("equal", (|o| o.is_eq()) as fn(std::cmp::Ordering) -> bool),
        ("lt", |o| o.is_lt()),
        ("lte", |o| o.is_le()),
        ("gt", |o| o.is_gt()),
        ("gte", |o| o.is_ge()),
    ] {
        if let Some(v) = o.get(k) {
            let v = data::text(v)?;
            return Some(Box::new(move |r| {
                r.cells.get(&field).and_then(|c| order(c, &v)).is_some_and(test)
            }));
        }
    }
    let list = |k: &str| -> Option<Vec<Cell>> { o.get(k)?.as_array()?.iter().map(data::text).collect() };
    if let Some(v) = list("range").filter(|v| v.len() == 2) {
        return Some(Box::new(move |r| {
            r.cells.get(&field).is_some_and(|c| {
                order(c, &v[0]).is_some_and(|o| o.is_ge()) && order(c, &v[1]).is_some_and(|o| o.is_le())
            })
        }));
    }
    let v = list("oneOf")?;
    Some(Box::new(move |r| r.cells.get(&field).is_some_and(|c| v.contains(c))))
}

fn channel(
    b: &mut Board,
    r: &Reader,
    path: &[&str],
    name: &'static str,
    v: &Value,
    rows: &Rows,
) -> Made<Option<Channel>> {
    let Some(o) = v.as_object() else {
        return r.bad(path, format!("“{name}” is written as {{ … }}"));
    };
    let at = |k: &'static str| -> Vec<&str> { path.iter().copied().chain([k]).collect() };
    r.known(
        b,
        path,
        o,
        &[
            "field",
            "type",
            "aggregate",
            "timeUnit",
            "bin",
            "stack",
            "sort",
            "title",
            "format",
            "scale",
            "axis",
            "legend",
            "value",
            "datum",
        ],
    );
    let mut c = Channel {
        field: None,
        kind: Kind::Name,
        sum: None,
        unit: None,
        yearly: false,
        bin: None,
        bins: None,
        pile: None,
        sort: Sort::Up,
        title: o.get("title").map(|t| words(Some(t)).unwrap_or_default()),
        code: None,
        zero: None,
        ends: None,
        range: vec![],
        scheme: String::new(),
        log: false,
        back: false,
        axis: true,
        grid: None,
        value: o.get("value").cloned(),
        datum: None,
    };
    match o.get("field") {
        Some(Value::String(f)) => c.field = Some(f.clone()),
        Some(_) => return r.bad(&at("field"), "a field is given by its name"),
        None => {}
    }
    if let Some(a) = o.get("aggregate") {
        c.sum = Some(match a.as_str().unwrap_or("") {
            "count" => Sum::Count,
            "sum" => Sum::Total,
            "mean" | "average" => Sum::Mean,
            "median" => Sum::Median,
            "min" => Sum::Min,
            "max" => Sum::Max,
            "distinct" => Sum::Distinct,
            k => {
                return r.bad(
                    &at("aggregate"),
                    format!("“{k}” is not supported; count, sum, mean, median, min, max and distinct are"),
                )
            }
        });
    }
    if let Some(t) = o.get("timeUnit") {
        let t = t.as_str().unwrap_or("");
        c.unit = Some(match t.trim_start_matches("utc") {
            "year" => 'y',
            "yearmonth" => 'm',
            "month" => 'm',
            "yearmonthdate" => 'd',
            _ => {
                return r.bad(
                    &at("timeUnit"),
                    format!("“{t}” is not supported; year, yearmonth, month and yearmonthdate are"),
                )
            }
        });
        c.yearly = t.ends_with("month") && !t.contains("year");
    }
    match o.get("bin") {
        Some(Value::Bool(true)) => c.bins = Some(0.0),
        Some(Value::Object(q)) => {
            let most = q.get("maxbins").and_then(Value::as_f64).unwrap_or(10.0);
            c.bins = Some(
                q.get("step")
                    .and_then(Value::as_f64)
                    .filter(|s| *s > 0.0)
                    .unwrap_or(-most.clamp(1.0, 500.0)),
            );
        }
        _ => {}
    }
    match o.get("stack") {
        Some(Value::Null | Value::Bool(false)) => c.pile = Some(Pile::Off),
        Some(Value::Bool(true)) => c.pile = Some(Pile::Zero),
        Some(Value::String(s)) => {
            c.pile = Some(match s.as_str() {
                "zero" => Pile::Zero,
                "normalize" => Pile::Share,
                "center" => Pile::Middle,
                k => {
                    return r.bad(
                        &at("stack"),
                        format!("“{k}” is no way to stack; zero, normalize and center are"),
                    )
                }
            });
        }
        _ => {}
    }
    match o.get("sort") {
        Some(Value::Null) => c.sort = Sort::AsGiven,
        Some(Value::String(s)) => {
            c.sort = match s.as_str() {
                "ascending" => Sort::Up,
                "descending" => Sort::Down,
                s => {
                    let (n, up) = s.strip_prefix('-').map_or((s, true), |s| (s, false));
                    if !matches!(n, "x" | "y" | "color" | "size") {
                        return r.bad(&at("sort"), format!("nothing can be sorted by “{n}”"));
                    }
                    Sort::By(n.into(), up)
                }
            }
        }
        Some(Value::Array(a)) => {
            let names = a.iter().filter_map(data::text);
            c.sort = Sort::List(names.map(|c| cell_name(&c)).collect());
        }
        Some(Value::Object(q)) => {
            let by = q.get("encoding").and_then(Value::as_str);
            let up = q.get("order").and_then(Value::as_str) != Some("descending");
            match by {
                Some(n) => c.sort = Sort::By(n.into(), up),
                None => {
                    return r.bad(
                        &at("sort"),
                        "sorting by a field is not supported; {\"encoding\": \"y\", \"order\": …} is",
                    )
                }
            }
        }
        _ => {}
    }
    let kind = match o.get("type").and_then(Value::as_str) {
        Some("quantitative") => Some(Kind::Amount),
        Some("nominal" | "ordinal") => Some(Kind::Name),
        Some("temporal") => Some(Kind::Day),
        Some(k) => {
            return r.bad(
                &at("type"),
                format!("“{k}” is no type of a field; quantitative, temporal, ordinal and nominal are"),
            )
        }
        None => None,
    };
    c.kind = match kind {
        Some(k) => k,
        None if c.sum.is_some() || c.bins.is_some() => Kind::Amount,
        None if c.unit.is_some() => Kind::Day,
        // Without a type the values decide.
        None => {
            let f = c.field.as_deref().unwrap_or("");
            let mut own = rows.rows.iter().filter_map(|r| r.cells.get(f)).peekable();
            let any = own.peek().is_some();
            let v: Vec<&Cell> = own.take(2000).collect();
            if any && v.iter().all(|c| matches!(c, Cell::Number(_))) {
                Kind::Amount
            } else if any && v.iter().all(|c| matches!(c, Cell::Text(t) if data::day(t).is_some())) {
                Kind::Day
            } else {
                Kind::Name
            }
        }
    };
    if c.sum.is_some() {
        c.kind = Kind::Amount;
    }
    if let Some(d) = o.get("datum").and_then(data::text) {
        if kind.is_none() {
            c.kind = match &d {
                Cell::Number(_) => Kind::Amount,
                Cell::Text(t) if data::day(t).is_some() => Kind::Day,
                _ => Kind::Name,
            };
        }
        c.datum = value(&c, &d).ok();
    }
    let mut code = o.get("format").and_then(Value::as_str);
    let mut from = at("format");
    match o.get(if matches!(name, "x" | "y") { "axis" } else { "legend" }) {
        Some(Value::Null) => c.axis = false,
        Some(Value::Object(a)) => {
            let own = if matches!(name, "x" | "y") { "axis" } else { "legend" };
            r.known(
                b,
                &at(own),
                a,
                &[
                    "title",
                    "format",
                    "grid",
                    "labels",
                    "ticks",
                    "tickCount",
                    "domain",
                    "orient",
                ],
            );
            if a.contains_key("title") {
                c.title = Some(words(a.get("title")).unwrap_or_default());
            }
            if let Some(f) = a.get("format").and_then(Value::as_str) {
                code = Some(f);
                from = at(own);
            }
            c.grid = a.get("grid").and_then(Value::as_bool);
            c.axis = a.get("labels").and_then(Value::as_bool).unwrap_or(true);
        }
        _ => {}
    }
    if let Some(f) = code {
        c.code = if c.kind == Kind::Day {
            format::day(f)
        } else {
            format::number(f)
        };
        if c.code.is_none() {
            r.note(
                b,
                &from,
                format!("the pattern “{f}” is not supported; numbers are written in full"),
            );
        }
    }
    if let Some(s) = o.get("scale").and_then(Value::as_object) {
        r.known(
            b,
            &at("scale"),
            s,
            &[
                "type",
                "domain",
                "range",
                "scheme",
                "zero",
                "nice",
                "reverse",
                "padding",
                "paddingInner",
                "paddingOuter",
            ],
        );
        match s.get("type").and_then(Value::as_str) {
            Some("log") => c.log = true,
            None | Some("linear" | "time" | "utc" | "band" | "point" | "ordinal") => {}
            Some(k) => {
                return r.bad(
                    &at("scale"),
                    format!("the scale “{k}” is not supported; linear, log, time, band and point are"),
                )
            }
        }
        c.zero = s.get("zero").and_then(Value::as_bool);
        c.back = s.get("reverse").and_then(Value::as_bool).unwrap_or(false);
        c.ends = s.get("domain").and_then(Value::as_array).cloned();
        if let Some(a) = s.get("range").and_then(Value::as_array) {
            c.range = a.iter().filter_map(Value::as_str).map(str::to_owned).collect();
        }
        c.scheme = s.get("scheme").and_then(Value::as_str).unwrap_or("").to_owned();
    }
    if c.field.is_none() && c.sum != Some(Sum::Count) && c.value.is_none() && c.datum.is_none() {
        return r.bad(path, format!("“{name}” needs a “field”"));
    }
    if let (Some(f), false) = (&c.field, rows.rows.is_empty()) {
        if !rows.rows.iter().any(|r| r.cells.contains_key(f)) {
            let have: std::collections::BTreeSet<&str> = rows
                .rows
                .iter()
                .take(50)
                .flat_map(|r| r.cells.keys().map(String::as_str))
                .take(200)
                .collect();
            let have: Vec<&str> = have.into_iter().take(12).collect();
            return r.bad(
                &at("field"),
                format!("no row has a field “{f}”; there are: {}", have.join(", ")),
            );
        }
    }
    Ok(Some(c))
}
fn cell_name(c: &Cell) -> String {
    match c {
        Cell::Number(v) => exact(*v),
        Cell::Text(t) => t.clone(),
    }
}
/// The value of a cell for a channel, or why it has none.
fn value(c: &Channel, v: &Cell) -> Result<Val, &'static str> {
    Ok(match c.kind {
        Kind::Name => Val::Name(cell_name(v)),
        Kind::Amount => match v {
            Cell::Number(v) if v.is_finite() && v.abs() < 1e300 => Val::Num(*v),
            Cell::Text(t) => match t.trim().parse::<f64>() {
                Ok(v) if v.is_finite() && v.abs() < 1e300 => Val::Num(v),
                _ => return Err("is no number"),
            },
            _ => return Err("is no number that can be drawn"),
        },
        Kind::Day => {
            let d = match v {
                // A year is written as a plain number more often than a count of milliseconds.
                Cell::Number(v) if (1000.0..=3000.0).contains(v) && v.fract() == 0.0 => first_day(*v as i64, 'y'),
                Cell::Number(v) if v.abs() < 2.5e14 => v / 86_400_000.0 + 25_569.0,
                Cell::Text(t) => data::day(t).ok_or("is no day such as 2024-05-31")?,
                _ => return Err("is no day such as 2024-05-31"),
            };
            Val::Num(match c.unit {
                Some('m') if c.yearly => first_day(1900 * 12 + count(d + 1e-7, 'm').rem_euclid(12), 'm'),
                Some(u) => first_day(count(d + 1e-7, u), u),
                None => d,
            })
        }
    })
}

fn unit(
    b: &mut Board,
    r: &Reader,
    path: &[&str],
    mark: Option<&Value>,
    enc: &Map<String, Value>,
    rows: &Rows,
) -> Made<Unit> {
    let to = |k: &'static str| -> Vec<&str> { path.iter().copied().chain([k]).collect() };
    let (name, look) = match mark {
        Some(Value::String(s)) => (s.clone(), Map::new()),
        Some(Value::Object(o)) => (
            o.get("type").and_then(Value::as_str).unwrap_or("").to_owned(),
            o.clone(),
        ),
        _ => return r.bad(&to("mark"), "“mark” is missing: bar, line, area, point …"),
    };
    if !MARKS.contains(&name.as_str()) {
        return r.bad(
            &to("mark"),
            format!("the mark “{name}” is not supported; {} are", MARKS.join(", ")),
        );
    }
    r.known(
        b,
        &to("mark"),
        &look,
        &[
            "type",
            "color",
            "fill",
            "stroke",
            "filled",
            "opacity",
            "point",
            "interpolate",
            "strokeDash",
            "strokeWidth",
            "size",
            "innerRadius",
            "outerRadius",
            "dx",
            "dy",
            "align",
            "baseline",
            "orient",
            "tooltip",
            "shape",
            "line",
            "fontWeight",
            "fontSize",
            "clip",
        ],
    );
    let mut channels = BTreeMap::new();
    for (k, v) in enc {
        let Some(name) = CHANNELS.iter().find(|c| *c == k) else {
            let more = matches!(k.as_str(), "row" | "column" | "facet");
            if more {
                return r.bad(
                    &["encoding", k],
                    format!("“{k}” puts several charts together, which is not supported; write one chart for each"),
                );
            }
            let mut p = to("encoding");
            p.push(k);
            r.note(b, &p, format!("the channel “{k}” is not supported and was left out"));
            continue;
        };
        // Takes away what all layers share.
        if v.is_null() {
            continue;
        }
        // Pointing at a mark shows all its values anyway.
        if *name == "tooltip" {
            continue;
        }
        let mut p = to("encoding");
        if !path.is_empty() && place(r.source, &p) == place(r.source, path) {
            p = vec!["encoding"];
        }
        p.push(k);
        if let Some(c) = channel(b, r, &p, name, v, rows)? {
            if name == &"opacity" && c.field.is_some() {
                r.note(b, &p, "marks cannot fade by a field; this was left out");
                continue;
            }
            channels.insert(*name, c);
        }
    }
    let points = points(b, r, &mut channels, rows)?;
    if points.is_empty() {
        return r.bad(&["data"], "there are no values to draw");
    }
    if points.len() > MOST_MARKS {
        return r.bad(
            &["data"],
            format!("more than {MOST_MARKS} marks are not drawn; “aggregate” or “bin” sums them up"),
        );
    }
    let kind = |c: &str| channels.get(c).map(|c| (c.kind, c.bin.is_some() || c.unit.is_some()));
    let lying = match look.get("orient").and_then(Value::as_str) {
        Some("horizontal") => true,
        Some("vertical") => false,
        _ => {
            matches!(
                (kind("x"), kind("y")),
                (
                    Some((Kind::Amount, false)),
                    Some((Kind::Name | Kind::Day, _) | (_, true))
                )
            ) || channels.contains_key("x2")
                && !channels.contains_key("y2")
                && kind("y").is_some_and(|k| k.0 != Kind::Amount)
        }
    };
    let mut u = Unit {
        mark: name,
        look,
        channels,
        points,
        piled: vec![],
        lying,
    };
    u.pile();
    Ok(u)
}
/// Rows become points: bins, days and sums are worked out here.
fn points(b: &mut Board, r: &Reader, channels: &mut BTreeMap<&'static str, Channel>, rows: &Rows) -> Made<Vec<Point>> {
    let fixed = channels.values().all(|c| c.field.is_none() && c.sum.is_none());
    if fixed {
        let v = channels
            .iter()
            .filter_map(|(k, c)| Some((*k, c.datum.clone()?)))
            .collect();
        return Ok(vec![Point { v }]);
    }
    for c in channels.values_mut() {
        let (Some(want), Some(f)) = (c.bins, &c.field) else {
            continue;
        };
        let own = || {
            rows.rows
                .iter()
                .filter_map(|r| r.cells.get(f))
                .filter_map(|v| value(c, v).ok())
        };
        let nums = || {
            own().filter_map(|v| match v {
                Val::Num(v) => Some(v),
                Val::Name(_) => None,
            })
        };
        let (lo, hi) = (nums().fold(f64::MAX, f64::min), nums().fold(f64::MIN, f64::max));
        let step = if want > 0.0 {
            want
        } else {
            round_step((hi - lo).max(1e-300) / if want < 0.0 { -want } else { 10.0 })
        };
        if lo > hi || (hi - lo) / step > 2000.0 {
            return Err(trouble(0, 0, "these bins would be too many"));
        }
        c.bin = Some(step);
    }
    let mut said = 0usize;
    let mut missing: BTreeMap<String, (usize, usize)> = BTreeMap::new();
    let mut out: Vec<Point> = vec![];
    // Where each group stands, and the values that belong together.
    let mut places: HashMap<String, usize> = HashMap::new();
    let mut lists: Vec<BTreeMap<&'static str, Vec<Cell>>> = vec![];
    let sums = channels.values().any(|c| c.sum.is_some());
    let mut blamed = HashSet::new();
    for row in &rows.rows {
        let mut p = Point::default();
        let mut own: BTreeMap<&'static str, Vec<Cell>> = BTreeMap::new();
        for (name, c) in channels.iter() {
            if let Some(d) = &c.datum {
                p.v.insert(name, d.clone());
                continue;
            }
            let Some(f) = &c.field else {
                if c.sum == Some(Sum::Count) {
                    own.insert(name, vec![Cell::Number(1.0)]);
                }
                continue;
            };
            let Some(cell) = row.cells.get(f) else {
                if c.sum != Some(Sum::Count) && blamed.insert((row.no, f.clone())) {
                    let m = missing.entry(f.clone()).or_insert((0, row.no));
                    m.0 += 1;
                }
                continue;
            };
            match value(c, cell) {
                Ok(v) if c.sum.is_none() => {
                    let v = match (v, c.bin) {
                        (Val::Num(v), Some(w)) => Val::Num(crate::builtin::chart::tidy((v / w + 1e-9).floor() * w)),
                        (v, _) => v,
                    };
                    p.v.insert(name, v);
                }
                Ok(Val::Num(v)) => {
                    own.insert(name, vec![Cell::Number(v)]);
                }
                Ok(Val::Name(_)) => {}
                Err(_) if matches!(c.sum, Some(Sum::Count | Sum::Distinct)) => {
                    own.insert(name, vec![cell.clone()]);
                }
                Err(why) => {
                    if blamed.insert((row.no, f.clone())) {
                        said += 1;
                        if said <= 20 {
                            let at = rows.place(r.source, row.no, f);
                            let v: String = cell_name(cell).chars().take(40).collect();
                            b.note(
                                at.0,
                                at.1,
                                format!("row {}: “{f}” is “{v}”, which {why}; it was left out", row.no),
                            );
                        }
                    }
                }
            }
        }
        if !sums {
            out.push(p);
            continue;
        }
        let key: String = p.v.keys().map(|k| format!("{k}\u{1}{}\u{2}", p.key(k))).collect();
        let i = *places.entry(key).or_insert_with(|| {
            out.push(p);
            lists.push(BTreeMap::new());
            out.len() - 1
        });
        for (k, v) in own {
            lists[i].entry(k).or_default().extend(v);
        }
    }
    for (p, l) in out.iter_mut().zip(lists) {
        for (k, v) in l {
            let Some(s) = channels.get(k).and_then(|c| c.sum) else {
                continue;
            };
            let mut n: Vec<f64> = v
                .iter()
                .filter_map(|c| match c {
                    Cell::Number(v) => Some(*v),
                    Cell::Text(_) => None,
                })
                .collect();
            n.sort_by(f64::total_cmp);
            let sum: f64 = exactly(&n);
            let x = match s {
                Sum::Count => v.len() as f64,
                Sum::Distinct => v.iter().map(cell_name).collect::<HashSet<_>>().len() as f64,
                _ if n.is_empty() => continue,
                Sum::Total => sum,
                Sum::Mean => sum / n.len() as f64,
                Sum::Median => (n[(n.len() - 1) / 2] + n[n.len() / 2]) / 2.0,
                Sum::Min => n[0],
                Sum::Max => n[n.len() - 1],
            };
            p.v.insert(k, Val::Num(x));
        }
    }
    if said > 20 {
        b.note(
            0,
            0,
            format!("{} more values were left out for the same reasons", said - 20),
        );
    }
    for (f, (n, first)) in missing {
        let at = rows.place(r.source, first, &f);
        let m = if n == 1 {
            format!("row {first} has no value for “{f}”")
        } else {
            format!("{n} rows have no value for “{f}”, the first is row {first}")
        };
        b.note(at.0, at.1, m);
    }
    Ok(out)
}
/// Adds numbers so that 0.1 + 0.2 gives 0.3: the rounding of single steps is carried along.
fn exactly(v: &[f64]) -> f64 {
    let (mut sum, mut carry) = (0.0f64, 0.0f64);
    for x in v {
        let t = sum + x;
        carry += if sum.abs() >= x.abs() {
            (sum - t) + x
        } else {
            (x - t) + sum
        };
        sum = t;
    }
    // Digits that no number had are the rounding of the machine.
    let s = sum + carry;
    let near: f64 = format!("{s:.14e}").parse().unwrap_or(s);
    if (near - s).abs() <= s.abs() * 4e-16 {
        near
    } else {
        s
    }
}

impl Unit {
    /// Names of the axis of amounts and of the other one.
    fn axes(&self) -> (&'static str, &'static str) {
        if self.lying {
            ("x", "y")
        } else {
            ("y", "x")
        }
    }
    fn num(&self, k: &str) -> Option<f64> {
        self.look.get(k).and_then(Value::as_f64)
    }
    fn series(&self, p: &Point) -> String {
        ["color", "detail", "strokeDash", "shape"]
            .map(|c| p.key(c))
            .join("\u{1}")
    }
    /// Puts parts of the same place on top of each other.
    fn pile(&mut self) {
        let (up, along) = self.axes();
        self.piled = vec![None; self.points.len()];
        let Some(c) = self.channels.get(up) else { return };
        let usual = matches!(self.mark.as_str(), "bar" | "area")
            && !self.channels.contains_key(if up == "x" { "x2" } else { "y2" })
            && ["color", "detail"]
                .iter()
                .any(|c| self.channels.get(c).is_some_and(|c| c.field.is_some()));
        let how = match c.pile {
            Some(p) => p,
            None if usual => Pile::Zero,
            None => Pile::Off,
        };
        if how == Pile::Off || c.kind != Kind::Amount || c.bin.is_some() || c.log {
            return;
        }
        let offset = if up == "y" { "xOffset" } else { "yOffset" };
        let mut groups: BTreeMap<String, Vec<usize>> = BTreeMap::new();
        for (i, p) in self.points.iter().enumerate() {
            groups
                .entry(format!("{}\u{1}{}", p.key(along), p.key(offset)))
                .or_default()
                .push(i);
        }
        // The first name of the legend lies on top.
        let names = self
            .channels
            .get("color")
            .map(|_| names(&[&*self], "color"))
            .unwrap_or_default();
        let rank: HashMap<&str, usize> = names.iter().enumerate().map(|(i, n)| (n.as_str(), i)).collect();
        for g in groups.values_mut() {
            g.sort_by_key(|i| std::cmp::Reverse(rank.get(self.points[*i].key("color").as_str()).copied()));
            let all: f64 = g.iter().filter_map(|i| self.points[*i].num(up)).map(f64::abs).sum();
            let (mut plus, mut minus) = (if how == Pile::Middle { -all / 2.0 } else { 0.0 }, 0.0);
            for i in g {
                let Some(mut v) = self.points[*i].num(up) else { continue };
                if how == Pile::Share {
                    v = if all > 0.0 { v / all } else { 0.0 };
                }
                if how == Pile::Middle {
                    v = v.abs();
                }
                let side = if v >= 0.0 { &mut plus } else { &mut minus };
                self.piled[*i] = Some((*side, *side + v));
                *side += v;
            }
        }
        if how == Pile::Share {
            if let Some(c) = self.channels.get_mut(up) {
                c.code.get_or_insert_with(|| "0%".into());
                c.ends.get_or_insert_with(|| vec![0.into(), 1.into()]);
            }
        }
    }
    fn hint(&self, p: &Point) -> String {
        let mut out: Vec<String> = vec![];
        for k in CHANNELS {
            if let (Some(c), Some(v)) = (self.channels.get(k), p.v.get(k)) {
                let t = format!("{}: {}", c.heading(k), c.say(v));
                if c.datum.is_none() && !out.contains(&t) {
                    out.push(t);
                }
            }
        }
        out.join("\n")
    }
}
/// The names of a channel in their order.
fn names(units: &[&Unit], channel: &str) -> Vec<String> {
    let mut out: Vec<String> = vec![];
    let mut seen = HashSet::new();
    let mut sort = &Sort::Up;
    let mut ends = None;
    let mut weights: HashMap<String, f64> = HashMap::new();
    for u in units {
        let Some(c) = u.channels.get(channel) else { continue };
        if c.kind != Kind::Name && channel != "xOffset" && channel != "yOffset" && c.kind == Kind::Amount {
            continue;
        }
        if c.sort != Sort::Up {
            sort = &c.sort;
        }
        ends = ends.or(c.ends.as_ref());
        for p in &u.points {
            if let Some(v) = p.v.get(channel) {
                let n = if c.kind == Kind::Day { c.say(v) } else { p.key(channel) };
                if let Sort::By(by, _) = &c.sort {
                    *weights.entry(n.clone()).or_default() += p.num(by).unwrap_or(0.0);
                }
                if seen.insert(n.clone()) {
                    out.push(n);
                }
            }
        }
    }
    let numeric = out.iter().all(|n| n.parse::<f64>().is_ok());
    let up = |a: &String, b: &String| {
        if numeric {
            let v = |s: &String| s.parse::<f64>().unwrap_or(0.0);
            v(a).total_cmp(&v(b))
        } else {
            a.cmp(b)
        }
    };
    match sort {
        Sort::Up => out.sort_by(up),
        Sort::Down => out.sort_by(|a, b| up(b, a)),
        Sort::AsGiven => {}
        Sort::List(l) => {
            let at = |n: &String| l.iter().position(|x| x == n).unwrap_or(l.len());
            out.sort_by(|a, b| at(a).cmp(&at(b)).then_with(|| up(a, b)));
        }
        Sort::By(_, rising) => {
            let w = |n: &String| weights.get(n).copied().unwrap_or(0.0);
            out.sort_by(|a, b| {
                if *rising {
                    w(a).total_cmp(&w(b))
                } else {
                    w(b).total_cmp(&w(a))
                }
            });
        }
    }
    if let Some(e) = ends {
        // Names that were given stand first, also those without a value.
        let mut given: Vec<String> = e.iter().filter_map(data::text).map(|c| cell_name(&c)).collect();
        out.retain(|n| !given.contains(n));
        given.append(&mut out);
        return given;
    }
    out
}

/// The scale of an axis over all layers.
fn axis(r: &Reader, units: &[Unit], name: &'static str, clip: &mut bool) -> Made<Axis> {
    let mut own = units
        .iter()
        .filter_map(|u| Some((u, u.channels.get(name)?)))
        .filter(|c| c.1.value.is_none());
    let Some((_, first)) = own.clone().find(|c| c.1.field.is_some()).or_else(|| own.next()) else {
        let mut a = Axis::new(Scale::Names(vec![String::new()]), "");
        a.shown = false;
        return Ok(a);
    };
    if own
        .clone()
        .any(|c| (c.1.kind == Kind::Name) != (first.kind == Kind::Name))
    {
        return r.bad(
            &["layer"],
            format!("the layers use “{name}” for names and for amounts at once"),
        );
    }
    let title = own
        .clone()
        .find_map(|c| c.1.title.clone())
        .unwrap_or_else(|| first.heading(name));
    if first.kind == Kind::Name {
        let all: Vec<&Unit> = units.iter().collect();
        let n = names(&all, name);
        if n.len() > MOST_NAMES {
            return r.bad(
                &["encoding", name],
                format!("more than {MOST_NAMES} names do not fit on an axis"),
            );
        }
        let mut a = Axis::new(Scale::Names(n), title);
        a.shown = first.axis;
        a.grid = first.grid.unwrap_or(false);
        // The first name stands on top.
        a.back = first.back != (name == "y");
        return Ok(a);
    }
    let (mut lo, mut hi) = (f64::MAX, f64::MIN);
    let mut put = |v: f64| (lo, hi) = (lo.min(v), hi.max(v));
    let second = if name == "x" { "x2" } else { "y2" };
    let mut bars = false;
    for u in units {
        let Some(c) = u.channels.get(name) else { continue };
        let up = u.axes().0 == name;
        bars |= matches!(u.mark.as_str(), "bar" | "area") && up;
        for (p, pile) in u.points.iter().zip(&u.piled) {
            let v = p.num(name).filter(|v| !c.log || *v > 0.0);
            match pile.filter(|_| up) {
                Some((a, z)) => {
                    put(a);
                    put(z);
                }
                None => v.into_iter().for_each(&mut put),
            }
            p.num(second)
                .filter(|v| !c.log || *v > 0.0)
                .into_iter()
                .for_each(&mut put);
            if let Some((a, z)) = v.and_then(|v| c.wide(v)) {
                put(a);
                if u.mark == "bar" || u.mark == "rect" {
                    put(z);
                }
            }
        }
    }
    let end = |i: usize| {
        let v = first.ends.as_ref()?.get(i)?;
        match value(first, &data::text(v)?).ok()? {
            Val::Num(v) => Some(v),
            Val::Name(_) => None,
        }
    };
    let given = [end(0), end(1)];
    if first.ends.is_some() {
        if given.contains(&None) || given[0] >= given[1] {
            return r.bad(
                &["encoding", name, "scale"],
                "a “domain” is written as [smallest, largest]",
            );
        }
        *clip = true;
    }
    let scale = if first.kind == Kind::Day {
        // Bars at single days need room for their width.
        let pad = if units.iter().any(|u| u.mark == "bar" && u.axes().1 == name) && first.unit.is_none() {
            gap(units, name).unwrap_or(1.0) / 2.0
        } else {
            0.0
        };
        Scale::days(
            given[0].unwrap_or(lo - pad),
            given[1].unwrap_or(hi + pad),
            first.unit.unwrap_or('t'),
        )
    } else if first.log {
        if (hi.is_nan() || hi <= 0.0) && first.ends.is_none() {
            return r.bad(&["encoding", name], "a logarithmic scale needs values above zero");
        }
        if given.iter().flatten().any(|v| *v <= 0.0) {
            return r.bad(&["encoding", name, "scale"], "a logarithmic scale begins above zero");
        }
        Scale::log(given[0].unwrap_or(lo), given[1].unwrap_or(hi))
    } else {
        let zero = first.zero.unwrap_or(first.bin.is_none()) || bars && first.ends.is_none();
        Scale::numbers(lo, hi, zero, given)
    };
    let mut a = Axis::new(scale, title);
    a.shown = first.axis;
    a.grid = first.grid.unwrap_or(true);
    a.back = first.back;
    a.code = first.code.clone().or_else(|| first.yearly.then(|| "mmm".to_owned()));
    Ok(a)
}
/// The least distance between two different places.
fn gap(units: &[Unit], name: &str) -> Option<f64> {
    let mut v: Vec<f64> = units
        .iter()
        .flat_map(|u| u.points.iter().filter_map(|p| p.num(name)))
        .collect();
    v.sort_by(f64::total_cmp);
    v.dedup();
    v.windows(2).map(|w| w[1] - w[0]).reduce(f64::min)
}
enum Colours {
    Names(HashMap<String, Rgb>),
    Ramp { lo: f64, hi: f64, shades: [Rgb; 3] },
    None,
}
fn colours(b: &mut Board, r: &Reader, units: &[Unit], legends: &mut Vec<Legend>) -> Made<Colours> {
    let own: Vec<&Unit> = units
        .iter()
        .filter(|u| u.channels.get("color").is_some_and(|c| c.value.is_none()))
        .collect();
    let Some(c) = own.first().and_then(|u| u.channels.get("color")) else {
        return Ok(Colours::None);
    };
    let form = |u: &Unit| match u.mark.as_str() {
        "line" | "rule" => Form::Dash,
        "point" | "circle" | "tick" => Form::Round,
        _ => Form::Square,
    };
    let title = c.heading("color");
    if c.kind != Kind::Name {
        let v = || own.iter().flat_map(|u| u.points.iter().filter_map(|p| p.num("color")));
        let end = |i: usize| c.ends.as_ref().and_then(|e| e.get(i)).and_then(Value::as_f64);
        let lo = end(0).unwrap_or_else(|| v().fold(f64::MAX, f64::min));
        let hi = end(1).unwrap_or_else(|| v().fold(f64::MIN, f64::max));
        if lo > hi {
            return r.bad(&["encoding", "color"], "no colour has a value");
        }
        let given: Vec<Rgb> = c.range.iter().filter_map(|v| colour(v)).collect();
        let shades = match given[..] {
            [a, z] => [a, crate::markdown::board::between(a, z, 0.5), z],
            [a, m, z] => [a, m, z],
            _ => match ramp(&b.theme, &c.scheme) {
                Some(s) => s,
                None => {
                    let m = format!("the colours “{}” are not known; blues, greens, reds, oranges, purples, greys, redblue and blueorange are", c.scheme);
                    r.note(b, &["encoding", "color", "scale"], m);
                    ramp(&b.theme, "").unwrap_or_default()
                }
            },
        };
        if c.axis {
            legends.push(Legend::Ramp {
                title,
                ends: [c.shown(&Val::Num(lo)), c.shown(&Val::Num(hi))],
                colours: (0..24).map(|i| shade(&shades, i as f64 / 23.0)).collect(),
            });
        }
        return Ok(Colours::Ramp { lo, hi, shades });
    }
    let all = names(&own, "color");
    if all.len() > MOST_NAMES {
        return r.bad(
            &["encoding", "color"],
            format!("more than {MOST_NAMES} names cannot have colours"),
        );
    }
    if all.len() > 8 && c.range.len() < all.len() {
        r.note(
            b,
            &["encoding", "color"],
            format!(
                "{} names share 8 colours; fewer names, or a “range” with more colours, keep them apart",
                all.len()
            ),
        );
    }
    let given: Vec<Option<Rgb>> = c.range.iter().map(|v| colour(v)).collect();
    let theme = b.theme;
    let hue = |i: usize| match given.get(if given.is_empty() { 0 } else { i % given.len() }) {
        Some(Some(c)) => *c,
        _ => theme.hue(i),
    };
    // Forms tell the same names apart, where a shape or a dash goes along with the colour.
    let same = |u: &Unit, k: &str| {
        u.channels
            .get(k)
            .is_some_and(|s| s.field == c.field && c.field.is_some())
    };
    let shaped = own.iter().any(|u| same(u, "shape"));
    if c.axis {
        let f = own.iter().map(|u| form(u)).next().unwrap_or(Form::Square);
        let keys = all.iter().enumerate();
        legends.push(Legend::Keys {
            title,
            keys: keys
                .map(|(i, n)| (n.clone(), hue(i), if shaped { FORMS[i % 6] } else { f }))
                .take(200)
                .collect(),
        });
    }
    Ok(Colours::Names(
        all.into_iter().enumerate().map(|(i, n)| (n, hue(i))).collect(),
    ))
}
/// Places everything on the axes.
fn framed(b: &mut Board, r: &Reader, units: &mut [Unit]) -> Made<Plot> {
    let mut clip = false;
    let x = axis(r, units, "x", &mut clip)?;
    let y = axis(r, units, "y", &mut clip)?;
    let mut legends = vec![];
    let hues = colours(b, r, units, &mut legends)?;
    let mut p = Plot::new(x, y);
    p.clip = clip;
    let index = |a: &Axis| -> HashMap<String, usize> {
        match &a.scale {
            Scale::Names(n) => n.iter().cloned().enumerate().map(|(i, n)| (n, i)).collect(),
            _ => HashMap::new(),
        }
    };
    let maps = [index(&p.x), index(&p.y)];
    for u in units.iter() {
        layer(b, r, u, &mut p, &maps, &hues, &mut legends)?;
    }
    p.legends = legends;
    Ok(p)
}
fn layer(
    b: &mut Board,
    r: &Reader,
    u: &Unit,
    p: &mut Plot,
    maps: &[HashMap<String, usize>; 2],
    hues: &Colours,
    legends: &mut Vec<Legend>,
) -> Made<()> {
    let theme = b.theme;
    let fixed = |k: &str| u.channels.get(k).and_then(|c| c.value.as_ref());
    let own = ["color", "fill", "stroke"]
        .iter()
        .find_map(|k| u.look.get(*k).and_then(Value::as_str).and_then(colour));
    let own = fixed("color").and_then(Value::as_str).and_then(colour).or(own);
    let paint = |q: &Point| match (hues, q.v.get("color")) {
        (Colours::Names(m), Some(_)) => m.get(&q.key("color")).copied().unwrap_or(theme.hue(0)),
        (Colours::Ramp { lo, hi, shades }, Some(Val::Num(v))) => shade(
            shades,
            if hi > lo {
                ((v - lo) / (hi - lo)).clamp(0.0, 1.0)
            } else {
                0.5
            },
        ),
        _ => own.unwrap_or(match u.mark.as_str() {
            "text" | "rule" => TEXT,
            _ => theme.hue(0),
        }),
    };
    let alpha = u
        .num("opacity")
        .or(fixed("opacity").and_then(Value::as_f64))
        .unwrap_or(1.0)
        .clamp(0.05, 1.0);
    // The middle of a place on an axis, and its two sides.
    let axis = |k: usize| if k == 0 { &p.x } else { &p.y };
    let (offsets, inner) = {
        let k = if u.channels.contains_key("xOffset") {
            "xOffset"
        } else {
            "yOffset"
        };
        (names(&[u], k), k)
    };
    let span = |q: &Point, k: usize, full: bool| -> Option<(f64, f64)> {
        let name = ["x", "y"][k];
        let a = axis(k);
        let Some(c) = u.channels.get(name) else {
            return Some((0.0, 1.0));
        };
        let v = q.v.get(name)?;
        let (lo, hi) = match v {
            Val::Name(n) => {
                let i = *maps[k].get(n)? as f64;
                let half = if full { 0.5 } else { 0.4 };
                let n = maps[k].len().max(1) as f64;
                (a.turned((i + 0.5 - half) / n), a.turned((i + 0.5 + half) / n))
            }
            Val::Num(v) => match c.wide(*v) {
                Some((l, h)) => {
                    let g = if full || c.bin.is_some() { 0.0 } else { (h - l) * 0.1 };
                    (a.at(l + g), a.at(h - g))
                }
                None => {
                    let g = gap(std::slice::from_ref(u), name).unwrap_or(1.0) * 0.4;
                    (a.at(v - g), a.at(v + g))
                }
            },
        };
        // Groups stand side by side in their place.
        if offsets.is_empty() || (inner == "xOffset") != (k == 0) {
            return Some((lo, hi));
        }
        let i = offsets.iter().position(|o| *o == q.key(inner))? as f64;
        let i = if k == 1 { offsets.len() as f64 - 1.0 - i } else { i };
        let (lo, hi) = (lo.min(hi), lo.max(hi));
        let w = (hi - lo) / offsets.len() as f64;
        Some((lo + w * i, lo + w * (i + 1.0)))
    };
    let middle = |q: &Point, k: usize| -> Option<f64> {
        let name = ["x", "y"][k];
        match (u.channels.get(name), q.v.get(name)?) {
            (Some(c), Val::Num(v)) if c.wide(*v).is_none() => (!c.log || *v > 0.0).then(|| axis(k).at(*v)),
            // A month on a line stands at its beginning, as in the data.
            (Some(c), Val::Num(v)) if c.bin.is_none() && u.mark != "text" => Some(axis(k).at(*v)),
            _ => span(q, k, true).map(|s| (s.0 + s.1) / 2.0),
        }
    };
    let (up, _) = u.axes();
    let (ku, ka) = if up == "y" { (1, 0) } else { (0, 1) };
    // From where to where an amount reaches.
    let reach = |i: usize, q: &Point| -> Option<(f64, f64)> {
        let a = axis(ku);
        if let Some((lo, hi)) = u.piled[i] {
            return Some((a.at(lo), a.at(hi)));
        }
        let v = q
            .num(up)
            .filter(|v| !u.channels.get(up).is_some_and(|c| c.log) || *v > 0.0)?;
        let from = match q.num(if up == "x" { "x2" } else { "y2" }) {
            Some(z) => a.at(z),
            None => a.turned(a.scale.ground()),
        };
        Some((from, a.at(v)))
    };
    let mut logged = 0;
    for name in ["x", "y"] {
        if u.channels.get(name).is_some_and(|c| c.log) {
            logged += u
                .points
                .iter()
                .filter(|q| q.num(name).is_some_and(|v| v <= 0.0))
                .count();
        }
    }
    if logged > 0 {
        r.note(
            b,
            &["encoding"],
            format!("{logged} values of zero or less have no place on a logarithmic scale and were left out"),
        );
    }
    let along = |lo: (f64, f64), v: (f64, f64)| {
        if ku == 1 {
            [lo.0, v.0, lo.1, v.1]
        } else {
            [v.0, lo.0, v.1, lo.1]
        }
    };
    let both = |a: f64, v: f64| if ku == 1 { (a, v) } else { (v, a) };
    let mut marks = vec![];
    let mut hints = vec![];
    let sizes: Vec<f64> = u.points.iter().filter_map(|q| q.num("size")).collect();
    let most = sizes.iter().copied().fold(0.0, f64::max);
    let size = |q: &Point| match q.num("size") {
        // The area shows the amount.
        Some(v) if most > 0.0 => (v.max(0.0) / most).sqrt() * 8.0,
        _ => (u
            .num("size")
            .or(fixed("size").and_then(Value::as_f64))
            .unwrap_or(40.0)
            .clamp(1.0, 5000.0)
            * 0.5625
            / std::f64::consts::PI)
            .sqrt()
            .max(0.5),
    };
    if let (Some(c), true) = (u.channels.get("size"), most > 0.0) {
        let half = round_step(most / 5.0);
        let keys = [half, half * 2.0].into_iter().filter(|v| *v < most * 0.8).chain([most]);
        let keys: Vec<f64> = keys.collect();
        legends.push(Legend::Keys {
            title: c.heading("size"),
            keys: keys
                .iter()
                .map(|v| (whole(*v), theme.line, Form::Ring((v / most).sqrt() * 8.0)))
                .collect(),
        });
    }
    let forms = names(&[u], "shape");
    if let Some(c) = u.channels.get("shape").filter(|c| c.field.is_some()) {
        if u.channels.get("color").is_none_or(|k| k.field != c.field) {
            legends.push(Legend::Keys {
                title: c.heading("shape"),
                keys: forms
                    .iter()
                    .enumerate()
                    .map(|(i, n)| (n.clone(), theme.line, FORMS[i % 6]))
                    .take(200)
                    .collect(),
            });
        }
    }
    let form = |q: &Point| match forms.iter().position(|f| *f == q.key("shape")) {
        Some(i) if !forms.is_empty() => FORMS[i % 6],
        _ => match (u.mark.as_str(), u.look.get("shape").and_then(Value::as_str)) {
            ("square", _) | (_, Some("square")) => Form::Square,
            (_, Some("diamond")) => Form::Diamond,
            (_, Some("triangle-up" | "triangle")) => Form::Up,
            (_, Some("triangle-down")) => Form::Down,
            (_, Some("cross")) => Form::Cross,
            _ => Form::Round,
        },
    };
    match u.mark.as_str() {
        "bar" => {
            for (i, q) in u.points.iter().enumerate() {
                let (Some(s), Some(v)) = (span(q, ka, false), reach(i, q)) else {
                    continue;
                };
                let area = along(s, v);
                marks.push(Mark::Rect {
                    area,
                    fill: paint(q),
                    alpha,
                });
                hints.push((area, u.hint(q)));
            }
        }
        "rect" => {
            for q in &u.points {
                let side = |k: usize| -> Option<(f64, f64)> {
                    match q.num(["x2", "y2"][k]) {
                        Some(z) => Some((middle(q, k)?, axis(k).at(z))),
                        None => span(q, k, true),
                    }
                };
                let (Some(x), Some(y)) = (side(0), side(1)) else {
                    continue;
                };
                let area = [x.0, y.0, x.1, y.1];
                marks.push(Mark::Rect {
                    area,
                    fill: paint(q),
                    alpha,
                });
                hints.push((area, u.hint(q)));
            }
        }
        "line" | "area" => {
            let mut series: Vec<(String, Vec<usize>)> = vec![];
            let mut at: HashMap<String, usize> = HashMap::new();
            for (i, q) in u.points.iter().enumerate() {
                let k = u.series(q);
                let j = *at.entry(k.clone()).or_insert_with(|| {
                    series.push((k, vec![]));
                    series.len() - 1
                });
                series[j].1.push(i);
            }
            if u.mark == "area" {
                // Parts that lie on each other are drawn from the ground.
                series.reverse();
            }
            let dashes = names(&[u], "strokeDash");
            if let Some(c) = u
                .channels
                .get("strokeDash")
                .filter(|c| c.field.is_some() && !dashes.is_empty())
            {
                if u.channels.get("color").is_none_or(|k| k.field != c.field) {
                    legends.push(Legend::Keys {
                        title: c.heading("strokeDash"),
                        keys: dashes
                            .iter()
                            .enumerate()
                            .map(|(i, n)| (n.clone(), theme.line, Form::Line(i)))
                            .take(200)
                            .collect(),
                    });
                }
            }
            let bend = match u.look.get("interpolate").and_then(Value::as_str) {
                None | Some("linear") => Bend::Straight,
                Some("monotone" | "cardinal" | "basis" | "natural" | "catmull-rom") => Bend::Smooth,
                Some("step") => Bend::Step,
                Some("step-before") => Bend::Before,
                Some("step-after") => Bend::After,
                Some(k) => {
                    r.note(b, &["mark"], format!("lines of the kind “{k}” are drawn straight"));
                    Bend::Straight
                }
            };
            let width = u.num("strokeWidth").map_or(1.6, |w| w * 0.75).clamp(0.3, 12.0);
            let dotted = match u.look.get("point") {
                Some(Value::Bool(v)) => *v,
                Some(Value::Object(_)) => true,
                _ => false,
            };
            for (_, mut list) in series {
                let place = |i: usize| middle(&u.points[i], ka);
                if u.channels.contains_key("order") {
                    list.sort_by(|a, b| {
                        let v = |i: &usize| u.points[*i].num("order").unwrap_or(0.0);
                        v(a).total_cmp(&v(b))
                    });
                } else {
                    list.sort_by(|a, b| place(*a).unwrap_or(0.0).total_cmp(&place(*b).unwrap_or(0.0)));
                }
                let (Some(first), n) = (list.first().copied(), list.len()) else {
                    continue;
                };
                let c = paint(&u.points[first]);
                let kind = match dashes.iter().position(|d| *d == u.points[first].key("strokeDash")) {
                    Some(i) if !dashes.is_empty() => i,
                    _ => usize::from(
                        u.look
                            .get("strokeDash")
                            .and_then(Value::as_array)
                            .is_some_and(|a| !a.is_empty()),
                    ),
                };
                // A place without a value leaves a gap instead of a line that nobody measured.
                let mut runs: Vec<Vec<Step>> = vec![vec![]];
                for i in list {
                    let q = &u.points[i];
                    match (place(i), reach(i, q)) {
                        (Some(a), Some(v)) => {
                            if let Some(r) = runs.last_mut() {
                                r.push((i, a, v));
                            }
                        }
                        _ => runs.push(vec![]),
                    }
                }
                for run in runs.iter().filter(|r| !r.is_empty()) {
                    let line: Vec<_> = run.iter().map(|(_, a, v)| both(*a, v.1)).collect();
                    if u.mark == "area" {
                        let lower: Vec<_> = run.iter().map(|(_, a, v)| both(*a, v.0)).collect();
                        let piled = u.piled.iter().any(Option::is_some);
                        let see = if piled || u.num("opacity").is_some() {
                            alpha
                        } else {
                            0.55
                        };
                        marks.push(Mark::Area {
                            upper: line.clone(),
                            lower,
                            fill: c,
                            alpha: see,
                            bend,
                        });
                    }
                    if u.mark == "line" || !u.piled.iter().any(Option::is_some) {
                        marks.push(Mark::Line {
                            points: line.clone(),
                            colour: c,
                            width,
                            dash: kind,
                            bend,
                        });
                    }
                    for (i, at) in run.iter().map(|r| r.0).zip(line) {
                        // One value alone would be no line at all.
                        if dotted || run.len() == 1 && n > 0 {
                            marks.push(Mark::Dot {
                                at,
                                r: 2.6,
                                colour: c,
                                form: form(&u.points[i]),
                                full: true,
                                alpha: 1.0,
                            });
                        }
                        hints.push(([at.0, at.1, at.0, at.1], u.hint(&u.points[i])));
                    }
                }
            }
        }
        "point" | "circle" | "square" => {
            let full = u
                .look
                .get("filled")
                .and_then(Value::as_bool)
                .unwrap_or(u.mark != "point");
            for q in &u.points {
                let at = |k: usize| {
                    if u.channels.contains_key(["x", "y"][k]) {
                        middle(q, k)
                    } else {
                        Some(0.5)
                    }
                };
                let (Some(x), Some(y)) = (at(0), at(1)) else { continue };
                marks.push(Mark::Dot {
                    at: (x, y),
                    r: size(q),
                    colour: paint(q),
                    form: form(q),
                    full,
                    alpha,
                });
                hints.push(([x, y, x, y], u.hint(q)));
            }
        }
        "tick" => {
            // The stroke stands across the axis of amounts.
            for q in &u.points {
                let at = |k: usize| {
                    if u.channels.contains_key(["x", "y"][k]) {
                        middle(q, k)
                    } else {
                        Some(0.5)
                    }
                };
                let (Some(x), Some(y)) = (at(0), at(1)) else { continue };
                marks.push(Mark::Dot {
                    at: (x, y),
                    r: 6.0,
                    colour: paint(q),
                    form: if ku == 0 { Form::Stand } else { Form::Lie },
                    full: true,
                    alpha,
                });
                hints.push(([x, y, x, y], u.hint(q)));
            }
        }
        "rule" => {
            for q in &u.points {
                let end = |k: usize| -> Option<(f64, f64)> {
                    if !u.channels.contains_key(["x", "y"][k]) {
                        return Some((0.0, 1.0));
                    }
                    let a = middle(q, k)?;
                    Some((a, q.num(["x2", "y2"][k]).map_or(a, |z| axis(k).at(z))))
                };
                let (Some(x), Some(y)) = (end(0), end(1)) else { continue };
                marks.push(Mark::Line {
                    points: vec![(x.0, y.0), (x.1, y.1)],
                    colour: paint(q),
                    width: u.num("strokeWidth").map_or(1.0, |w| w * 0.75).clamp(0.3, 12.0),
                    dash: usize::from(u.look.contains_key("strokeDash")),
                    bend: Bend::Straight,
                });
                hints.push(([x.0, y.0, x.1, y.1], u.hint(q)));
            }
        }
        _ => {
            let Some(c) = u.channels.get("text") else {
                return r.bad(&["encoding"], "the mark “text” needs a channel “text”");
            };
            let word = |k: &str| u.look.get(k).and_then(Value::as_str);
            let side = [
                match word("align") {
                    Some("left") => 1.0,
                    Some("right") => -1.0,
                    _ => 0.0,
                },
                match word("baseline") {
                    Some("top") => 1.0,
                    Some("bottom" | "alphabetic") => -1.0,
                    _ => 0.0,
                },
            ];
            for (i, q) in u.points.iter().enumerate() {
                let text = match (q.v.get("text"), &c.value) {
                    (Some(v), _) => c.shown(v),
                    (None, Some(Value::String(s))) => s.clone(),
                    _ => continue,
                };
                let at = |k: usize| {
                    if !u.channels.contains_key(["x", "y"][k]) {
                        return Some(0.5);
                    }
                    match u.piled[i] {
                        // Words of a pile stand in the middle of their part.
                        Some((lo, hi)) if k == ku => Some(axis(k).at((lo + hi) / 2.0)),
                        _ => middle(q, k),
                    }
                };
                let (Some(x), Some(y)) = (at(0), at(1)) else { continue };
                marks.push(Mark::Words {
                    at: (x, y),
                    text,
                    by: (u.num("dx").unwrap_or(0.0) * 0.75, u.num("dy").unwrap_or(0.0) * 0.75),
                    side,
                    // Words on a pile would vanish in the colour of their part.
                    colour: match own {
                        Some(c) => c,
                        None if u.piled[i].is_some() => on(paint(q)),
                        None => paint(q),
                    },
                    bold: word("fontWeight") == Some("bold"),
                    size: u.num("fontSize").map_or(1.0, |s| (s / 11.0).clamp(0.4, 5.0)),
                });
            }
        }
    }
    p.marks.extend(marks);
    p.hints.extend(hints);
    Ok(())
}
fn round(b: &mut Board, r: &Reader, u: &Unit, title: [&str; 2], size: Option<f64>) -> Made<()> {
    let Some(t) = u.channels.get("theta") else {
        return r.bad(&["encoding"], "the mark “arc” needs a channel “theta” with amounts");
    };
    let mut legends = vec![];
    let units = std::slice::from_ref(u);
    let hues = colours(b, r, units, &mut legends)?;
    let order = names(&[u], "color");
    let mut all = vec![];
    for q in &u.points {
        let Some(v) = q.num("theta") else { continue };
        if v < 0.0 {
            return r.bad(
                &["encoding", "theta"],
                format!("a round chart cannot show the negative amount {}", exact(v)),
            );
        }
        let n = q.key("color");
        let c = match &hues {
            Colours::Names(m) => m.get(&n).copied(),
            _ => None,
        };
        let c = c.unwrap_or_else(|| b.theme.hue(all.len()));
        all.push((
            order.iter().position(|o| *o == n),
            Slice {
                label: n,
                value: v,
                colour: c,
                shown: String::new(),
            },
        ));
    }
    all.sort_by_key(|s| s.0);
    let mut all: Vec<Slice> = all.into_iter().map(|s| s.1).collect();
    let sum: f64 = all.iter().map(|s| s.value).sum();
    if sum.is_nan() || sum <= 0.0 {
        return r.bad(&["encoding", "theta"], "all amounts are zero");
    }
    if all.len() > 200 {
        return r.bad(
            &["encoding", "theta"],
            "a round chart with more than 200 parts cannot be read",
        );
    }
    for s in &mut all {
        s.shown = match &t.code {
            Some(_) => t.shown(&Val::Num(s.value)),
            None => super::plot::percent(s.value / sum),
        };
    }
    let outer = u.num("outerRadius").unwrap_or(120.0).max(1.0);
    let hole = u.num("innerRadius").unwrap_or(0.0) / outer;
    let legend = u.channels.get("color").map(|c| c.heading("color")).unwrap_or_default();
    pie(b, title, &legend, &all, hole, size)
}

fn table(b: &mut Board, units: &[Unit]) -> Vec<Vec<String>> {
    let mut heads: Vec<String> = vec![];
    let mut rows: Vec<Vec<String>> = vec![];
    for u in units {
        let mut own: Vec<(&'static str, String)> = vec![];
        for k in CHANNELS {
            if let Some(c) = u.channels.get(k).filter(|c| c.field.is_some() || c.sum.is_some()) {
                let h = c.heading(k);
                // The same field may give a place and a colour.
                if !own
                    .iter()
                    .any(|o| u.channels[o.0].field == c.field && u.channels[o.0].sum == c.sum)
                {
                    own.push((k, h));
                }
            }
        }
        if own.iter().all(|o| heads.contains(&o.1)) {
            continue;
        }
        let at: Vec<usize> = own
            .iter()
            .map(|(_, h)| {
                heads.iter().position(|x| x == h).unwrap_or_else(|| {
                    heads.push(h.clone());
                    heads.len() - 1
                })
            })
            .collect();
        for p in &u.points {
            if rows.len() >= TABLE {
                b.note(0, 0, format!("the table of values ends after {TABLE} rows"));
                break;
            }
            let mut row = vec![];
            for ((k, _), i) in own.iter().zip(&at) {
                row.resize(row.len().max(i + 1), String::new());
                if let (Some(v), Some(c)) = (p.v.get(k), u.channels.get(k)) {
                    row[*i] = c.say(v);
                }
            }
            rows.push(row);
        }
    }
    if heads.is_empty() {
        return vec![];
    }
    let n = heads.len();
    rows.iter_mut().for_each(|r| r.resize(n, String::new()));
    rows.insert(0, heads);
    rows
}
fn told(units: &[Unit], title: &str) -> String {
    let u = &units[0];
    let kind = match u.mark.as_str() {
        "bar" if u.lying => "Chart with lying bars",
        "bar" => "Bar chart",
        "line" | "rule" => "Line chart",
        "area" => "Area chart",
        "rect" => "Heat map",
        "arc" => "Round chart",
        _ => "Scatter chart",
    };
    let mut out = if title.is_empty() {
        kind.to_owned()
    } else {
        format!("{kind}: {title}")
    };
    let name = |c: &str| u.channels.get(c).map(|x| x.heading(c));
    let up = if u.mark == "arc" { "theta" } else { u.axes().0 };
    if let Some(a) = name(up) {
        out += &format!(". Shows {a}");
        let by: Vec<String> = [other(up), "color"]
            .iter()
            .filter_map(|c| name(c))
            .filter(|n| *n != a)
            .collect();
        let mut by = by;
        by.dedup();
        if !by.is_empty() {
            out += &format!(" by {}", by.join(" and "));
        }
        if let Some(c) = u.channels.get(up).filter(|c| c.kind != Kind::Name) {
            let v = || u.points.iter().filter_map(|p| p.num(up));
            let (lo, hi) = (v().fold(f64::MAX, f64::min), v().fold(f64::MIN, f64::max));
            if lo <= hi {
                out += &format!(", from {} to {}", c.say(&Val::Num(lo)), c.say(&Val::Num(hi)));
            }
        }
    }
    out
}
