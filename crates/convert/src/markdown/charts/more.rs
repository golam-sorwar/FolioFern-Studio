//! Charts with a short grammar of their own in Mermaid: pie, XY, quadrant and Sankey.
use super::plot::{percent, pie, titles, whole, Axis, Bend, Form, Legend, Mark, Plot, Scale, Slice};
use crate::{
    builtin::{
        ink::{Rgb, Seg},
        lines::Align,
        xlsx::fields,
    },
    markdown::{
        board::{between, circle, colour, pen, plain, trouble, Board, Made, SOFT, WHITE},
        diagrams::mermaid::{label, look, Line, Script},
    },
};
use std::collections::HashMap;

const MOST: usize = 2000;

/// A label in quotes and what follows it.
fn quoted(t: &str) -> Option<(String, &str)> {
    let t = t.trim_start();
    let q = t.chars().next().filter(|c| matches!(c, '"' | '\''))?;
    let e = t[1..].find(q)?;
    Some((label(&t[1..e + 1]), t[e + 2..].trim_start()))
}
fn number(t: &str) -> Option<f64> {
    t.trim()
        .parse::<f64>()
        .ok()
        .filter(|v| v.is_finite() && v.abs() < 1e300)
}

pub fn round(s: &Script, b: &mut Board) -> Made<String> {
    let mut title = s.title.clone();
    let mut rest = s.rest.trim();
    let mut data = false;
    let mut slices: Vec<Slice> = vec![];
    if let Some(r) = rest.strip_prefix("showData") {
        (data, rest) = (true, r.trim());
    }
    if let Some(t) = rest.strip_prefix("title") {
        title = label(t);
    }
    for l in &s.lines {
        let (word, rest) = l.word();
        match word {
            "title" => {
                title = label(rest);
                continue;
            }
            "showData" => {
                data = true;
                continue;
            }
            _ => {}
        }
        let Some((name, rest)) = quoted(&l.text) else {
            return l.bad("a part is written as \"Name\" : 12.5");
        };
        let Some(v) = rest.strip_prefix(':') else {
            return l.bad("“:” is missing behind the name");
        };
        let Some(v) = number(v) else {
            return l.bad_at(v.trim(), format!("“{}” is no number", v.trim()));
        };
        if v < 0.0 {
            return l.bad_at("-", "a pie cannot show a negative amount");
        }
        slices.push(Slice {
            label: plain(&name),
            value: v,
            colour: b.theme.hue(slices.len()),
            shown: String::new(),
        });
        if slices.len() > 200 {
            return l.bad("a pie with more than 200 parts cannot be read");
        }
    }
    let sum: f64 = slices.iter().map(|s| s.value).sum();
    if sum.is_nan() || sum <= 0.0 {
        return Err(trouble(s.first, 0, "there are no amounts to draw"));
    }
    if slices.len() > 8 {
        b.note(s.first, 0, format!("{} parts share 8 colours", slices.len()));
    }
    b.table = vec![vec!["Part".into(), "Amount".into(), "Share".into()]];
    for s in &mut slices {
        s.shown = percent(s.value / sum);
        b.table
            .push(vec![s.label.clone(), super::plot::exact(s.value), s.shown.clone()]);
        if data {
            s.label = format!("{} [{}]", s.label, whole(s.value));
        }
    }
    let parts: Vec<String> = slices
        .iter()
        .take(20)
        .map(|s| format!("{} {}", s.label, s.shown))
        .collect();
    pie(b, [&title, ""], "", &slices, 0.0, None)?;
    Ok(format!(
        "Pie chart{}: {}",
        if title.is_empty() {
            String::new()
        } else {
            format!(" “{title}”")
        },
        parts.join(", ")
    ))
}

/// `[a, b, "c, d"]`
fn list(l: &Line, t: &str) -> Made<Vec<String>> {
    let Some(t) = t.trim().strip_prefix('[').and_then(|t| t.strip_suffix(']')) else {
        return l.bad_at("[", "a list is written as [a, b, c]");
    };
    let (mut out, mut now, mut inside) = (vec![], String::new(), false);
    for c in t.chars() {
        match c {
            '"' => {
                inside = !inside;
                now.push(c);
            }
            ',' if !inside => out.push(label(&std::mem::take(&mut now))),
            c => now.push(c),
        }
    }
    out.push(label(&now));
    Ok(out)
}
/// A title in front of a list or a range.
fn titled(t: &str) -> (String, &str) {
    if let Some(q) = quoted(t) {
        return q;
    }
    let i = t.find('[').or_else(|| {
        let first = t.split_whitespace().next()?;
        (t.contains("-->") && number(first).is_none())
            .then(|| t.find(char::is_whitespace))
            .flatten()
    });
    match i {
        Some(i) => (label(&t[..i]), t[i..].trim()),
        None if t.contains("-->") => (String::new(), t),
        None => (label(t), ""),
    }
}
fn range(l: &Line, t: &str) -> Made<(f64, f64)> {
    let r = t.split_once("-->").and_then(|(a, b)| Some((number(a)?, number(b)?)));
    match r {
        Some((a, b)) if a < b => Ok((a, b)),
        _ => l.bad(format!("“{t}” is no range such as 0 --> 100")),
    }
}
pub fn xy(s: &Script, b: &mut Board) -> Made<String> {
    let lying = match s.rest.trim() {
        "" | "vertical" => false,
        "horizontal" => true,
        r => {
            return Err(trouble(
                s.first,
                s.at + s.kind.len() + 1,
                format!("“{r}” is not understood; horizontal is"),
            ))
        }
    };
    let mut title = s.title.clone();
    let mut names: Option<Vec<String>> = None;
    let mut across: Option<(f64, f64)> = None;
    let mut up: Option<(f64, f64)> = None;
    let mut heads = [String::new(), String::new()];
    let mut series: Vec<(bool, String, Vec<f64>)> = vec![];
    for l in &s.lines {
        let (word, rest) = l.word();
        match word {
            "title" => title = label(rest),
            "x-axis" => {
                let (t, r) = titled(rest);
                heads[0] = t;
                if r.starts_with('[') {
                    names = Some(list(l, r)?);
                } else if !r.is_empty() {
                    across = Some(range(l, r)?);
                }
            }
            "y-axis" => {
                let (t, r) = titled(rest);
                heads[1] = t;
                if !r.is_empty() {
                    up = Some(range(l, r)?);
                }
            }
            "bar" | "line" => {
                let (t, r) = titled(rest);
                let mut v = vec![];
                for x in list(l, r)? {
                    match number(&x) {
                        Some(x) => v.push(x),
                        None => return l.bad_at(&x, format!("“{x}” is no number")),
                    }
                }
                if v.len() > MOST || series.len() >= 50 {
                    return l.bad(format!("more than 50 series or {MOST} values are not drawn"));
                }
                series.push((word == "bar", t, v));
            }
            w => {
                return l.bad(format!(
                    "“{w}” is not understood; title, x-axis, y-axis, bar and line are"
                ))
            }
        }
    }
    let n = series.iter().map(|s| s.2.len()).max().unwrap_or(0);
    if n == 0 {
        return Err(trouble(s.first, 0, "there is no “bar” or “line” with values"));
    }
    if let Some(names) = names.as_ref().filter(|v| v.len() != n) {
        b.note(
            s.first,
            0,
            format!("the x-axis has {} names for {n} values", names.len()),
        );
    }
    // Between the ends of a range the values stand at equal distances.
    let place = |i: usize| match across {
        Some((a, z)) => a + (z - a) * i as f64 / (n.max(2) - 1) as f64,
        None => i as f64,
    };
    let mut labels = names.clone().unwrap_or_default();
    for i in labels.len()..n {
        labels.push(super::plot::exact(crate::builtin::chart::tidy(
            place(i) + if across.is_none() { 1.0 } else { 0.0 },
        )));
    }
    let all = || series.iter().flat_map(|s| s.2.iter().copied());
    let bars = series.iter().filter(|s| s.0).count();
    let ends = up.map_or([None; 2], |u| [Some(u.0), Some(u.1)]);
    let scale = Scale::numbers(
        all().fold(f64::MAX, f64::min),
        all().fold(f64::MIN, f64::max),
        bars > 0 && up.is_none(),
        ends,
    );
    let mut first = Axis::new(
        match across {
            Some((a, z)) if bars == 0 => Scale::numbers(a, z, false, [Some(a), Some(z)]),
            _ => Scale::Names(labels.clone()),
        },
        heads[0].clone(),
    );
    first.back = lying && matches!(first.scale, Scale::Names(_));
    let second = Axis::new(scale, heads[1].clone());
    let ground = second.scale.ground();
    let (mut marks, mut hints, mut keys) = (vec![], vec![], vec![]);
    let turn = |a: f64, v: f64| if lying { (v, a) } else { (a, v) };
    let mut nth = 0;
    b.table = vec![vec![if heads[0].is_empty() {
        "Name".into()
    } else {
        plain(&heads[0])
    }]];
    b.table.extend(labels.iter().map(|l| vec![plain(l)]));
    for (i, (bar, name, v)) in series.iter().enumerate() {
        let c = b.theme.hue(i);
        let head = match (name.is_empty(), series.len()) {
            (false, _) => name.clone(),
            (true, 1) if !heads[1].is_empty() => heads[1].clone(),
            _ => format!("Series {}", i + 1),
        };
        b.table[0].push(plain(&head));
        for (j, row) in b.table.iter_mut().skip(1).enumerate() {
            row.push(v.get(j).map(|v| super::plot::exact(*v)).unwrap_or_default());
        }
        let say = |j: usize| format!("{}\n{}: {}", plain(&labels[j]), plain(&head), whole(v[j]));
        if *bar {
            let w = 0.8 / bars as f64 / labels.len() as f64;
            for (j, v) in v.iter().enumerate() {
                let m = (j as f64 + 0.1) / labels.len() as f64 + w * nth as f64;
                let (a, z) = if first.back { (1.0 - m, 1.0 - m - w) } else { (m, m + w) };
                let (p, q) = (turn(a, ground), turn(z, second.at(*v)));
                let area = [p.0, p.1, q.0, q.1];
                marks.push(Mark::Rect {
                    area,
                    fill: c,
                    alpha: 1.0,
                });
                hints.push((area, say(j)));
            }
            nth += 1;
        } else {
            let numeric = !matches!(first.scale, Scale::Names(_));
            let at = |j: usize| first.at(if numeric { place(j) } else { j as f64 });
            let points: Vec<_> = v.iter().enumerate().map(|(j, v)| turn(at(j), second.at(*v))).collect();
            hints.extend(points.iter().enumerate().map(|(j, p)| ([p.0, p.1, p.0, p.1], say(j))));
            let spots = points.clone();
            marks.push(Mark::Line {
                points,
                colour: c,
                width: 1.8,
                dash: 0,
                bend: Bend::Straight,
            });
            marks.extend(spots.into_iter().filter(|_| v.len() <= 60).map(|at| Mark::Dot {
                at,
                r: 2.6,
                colour: c,
                form: Form::Round,
                full: true,
                alpha: 1.0,
            }));
        }
        keys.push((plain(&head), c, if *bar { Form::Square } else { Form::Dash }));
    }
    // Lines lie on the bars.
    marks.sort_by_key(|m| !matches!(m, Mark::Rect { .. }));
    let (x, y) = if lying { (second, first) } else { (first, second) };
    let mut p = Plot::new(x, y);
    (p.marks, p.hints, p.clip) = (marks, hints, up.is_some());
    p.title = plain(&title);
    if keys.len() > 1 {
        p.legends.push(Legend::Keys {
            title: String::new(),
            keys: keys.clone(),
        });
    }
    p.draw(b)?;
    let names: Vec<String> = keys.into_iter().map(|k| k.0).collect();
    Ok(format!(
        "Chart{} with {} values: {}",
        if title.is_empty() {
            String::new()
        } else {
            format!(" “{}”", plain(&title))
        },
        n,
        names.join(", ")
    ))
}

struct Spot {
    name: String,
    at: (f64, f64),
    r: f64,
    fill: Option<Rgb>,
    edge: Option<Rgb>,
    width: f64,
}
pub fn quadrant(s: &Script, b: &mut Board) -> Made<String> {
    let mut title = s.title.clone();
    let mut ends: [String; 4] = Default::default();
    let mut names: [String; 4] = Default::default();
    let mut spots: Vec<Spot> = vec![];
    let mut kinds: HashMap<String, String> = HashMap::new();
    let mut worn: Vec<(usize, String)> = vec![];
    fn dress(p: &mut Spot, css: &str) {
        let l = look(css).0;
        p.fill = l.text.or(p.fill);
        for part in css.split(',') {
            let Some((k, v)) = part.split_once(':') else { continue };
            let v = v.trim();
            match k.trim() {
                "radius" => p.r = number(v).unwrap_or(5.0).clamp(1.0, 60.0),
                "stroke-color" => p.edge = colour(v),
                "stroke-width" => p.width = number(v.trim_end_matches("px")).unwrap_or(0.0).clamp(0.0, 10.0),
                _ => {}
            }
        }
    }
    for l in &s.lines {
        let (word, rest) = l.word();
        match word {
            "title" => {
                title = label(rest);
                continue;
            }
            "x-axis" | "y-axis" => {
                let k = if word == "x-axis" { 0 } else { 2 };
                let (a, z) = rest.split_once("-->").unwrap_or((rest, ""));
                (ends[k], ends[k + 1]) = (label(a), label(z));
                continue;
            }
            "quadrant-1" | "quadrant-2" | "quadrant-3" | "quadrant-4" => {
                names[(word.as_bytes()[9] - b'1') as usize] = label(rest);
                continue;
            }
            "classDef" => {
                let (n, css) = rest.split_once(char::is_whitespace).unwrap_or((rest, ""));
                kinds.insert(n.to_owned(), css.to_owned());
                continue;
            }
            _ => {}
        }
        let Some((name, place)) = l
            .text
            .rsplit_once('[')
            .and_then(|(a, b)| Some((a.trim().strip_suffix(':')?, b)))
        else {
            return l.bad("a point is written as Name: [0.3, 0.6]");
        };
        let Some((at, css)) = place.split_once(']') else {
            return l.bad_at("[", "“]” is missing");
        };
        let at = at.split_once(',').and_then(|(x, y)| Some((number(x)?, number(y)?)));
        let Some(at) = at.filter(|p| (0.0..=1.0).contains(&p.0) && (0.0..=1.0).contains(&p.1)) else {
            return l.bad_at("[", "a place is two numbers from 0 to 1");
        };
        let (name, class) = name
            .split_once(":::")
            .map_or((name, None), |(a, c)| (a, Some(c.trim().to_owned())));
        let mut p = Spot {
            name: label(name),
            at,
            r: 5.0,
            fill: None,
            edge: None,
            width: 0.0,
        };
        dress(&mut p, css);
        if let Some(c) = class {
            worn.push((spots.len(), c));
        }
        spots.push(p);
        if spots.len() > MOST {
            return l.bad(format!("more than {MOST} points are not drawn"));
        }
    }
    for (i, c) in worn {
        if let Some(css) = kinds.get(&c) {
            dress(&mut spots[i], css);
        }
    }
    let k = b.size / 9.7;
    let size = (b.room[0] * 0.8).min(330.0 * k);
    let half = size / 2.0;
    let grounds = [0.16, 0.07, 0.03, 0.10];
    for (i, (x, y)) in [(half, 0.0), (0.0, 0.0), (0.0, half), (half, half)]
        .into_iter()
        .enumerate()
    {
        b.rect(
            [x, y, half, half],
            0.0,
            Some(between(WHITE, b.theme.edge, grounds[i])),
            None,
        );
        if !names[i].is_empty() {
            let w = b.words(&names[i], b.letters().bold().colour(SOFT), half * 0.9, Align::Centre)?;
            // Where points stand, the name keeps to the top.
            let y = if spots.is_empty() {
                y + (half - w.h) / 2.0
            } else {
                y + 5.0 * k
            };
            b.put(w.clone(), x + (half - w.w) / 2.0, y);
        }
    }
    b.rect(
        [0.0, 0.0, size, size],
        0.0,
        None,
        Some(pen(b.theme.group_edge, 1.0 * k)),
    );
    b.rule((half, 0.0), (half, size), pen(b.theme.group_edge, 0.8 * k));
    b.rule((0.0, half), (size, half), pen(b.theme.group_edge, 0.8 * k));
    for (i, e) in ends.iter().enumerate().filter(|e| !e.1.is_empty()) {
        // One name alone stands in the middle of its axis.
        let alone = ends[i ^ 1].is_empty();
        let w = b.words(e, b.letters(), if alone { size } else { half } * 0.96, Align::Centre)?;
        let m = if alone { half } else { half * (0.5 + (i % 2) as f64) };
        if i < 2 {
            b.put(w.clone(), m - w.w / 2.0, size + 5.0 * k);
        } else {
            let at = size - m - w.w / 2.0;
            let h = w.h;
            b.upwards(w, -h - 5.0 * k, at);
        }
    }
    // Words go below their point, or above it where another one stands.
    let mut taken: Vec<[f64; 4]> = spots
        .iter()
        .map(|p| {
            let r = p.r * 0.75 * k;
            [size * p.at.0 - r, size * (1.0 - p.at.1) - r, 2.0 * r, 2.0 * r]
        })
        .collect();
    let mut words = vec![];
    b.table = vec![vec!["Name".into(), "x".into(), "y".into()]];
    for (i, p) in spots.iter().enumerate() {
        let (x, y, r) = (size * p.at.0, size * (1.0 - p.at.1), p.r * 0.75 * k);
        let fill = p.fill.unwrap_or(b.theme.hue(0));
        let edge = p.edge.filter(|_| p.width > 0.0).map(|c| pen(c, p.width * 0.75 * k));
        b.path(circle(x, y, r), Some(fill), Some(edge.unwrap_or(pen(WHITE, 0.7 * k))));
        let place = format!("{}, {}", super::plot::exact(p.at.0), super::plot::exact(p.at.1));
        b.spot([x - r, y - r, 2.0 * r, 2.0 * r], format!("{}: {place}", plain(&p.name)));
        b.table.push(vec![
            plain(&p.name),
            super::plot::exact(p.at.0),
            super::plot::exact(p.at.1),
        ]);
        let w = b.words(&p.name, b.letters().sized(0.92), 110.0 * k, Align::Centre)?;
        let (left, mid) = ((x - w.w / 2.0).clamp(1.0, (size - w.w - 1.0).max(1.0)), y - w.h / 2.0);
        let tries = [1.5, 6.0, 12.0, 18.0].into_iter().flat_map(|d| {
            let d = d * k;
            [
                (left, y + r + d),
                (left, y - r - d - w.h),
                (x + r + d + 1.5 * k, mid),
                (x - r - d - 1.5 * k - w.w, mid),
            ]
        });
        let free = |(a, t): &(f64, f64)| {
            let hits = taken
                .iter()
                .enumerate()
                .any(|(j, o)| j != i && *a < o[0] + o[2] && o[0] < a + w.w && *t < o[1] + o[3] && o[1] < t + w.h);
            !hits && *a >= 0.0 && a + w.w <= size && *t >= 0.0 && t + w.h <= size
        };
        match tries.into_iter().find(free) {
            Some(t) => {
                taken.push([t.0, t.1, w.w, w.h]);
                words.push((w, t));
            }
            None => b.note(
                s.first,
                0,
                format!(
                    "there is no room for the name of “{}”; it stands in the table of values",
                    plain(&p.name)
                ),
            ),
        }
    }
    for (w, (x, y)) in words {
        b.put(w, x, y);
    }
    titles(b, &plain(&title), "", half, size)?;
    let list: Vec<String> = spots.iter().take(20).map(|p| plain(&p.name)).collect();
    Ok(format!(
        "Chart with four quadrants{}{}",
        if title.is_empty() {
            String::new()
        } else {
            format!(" “{}”", plain(&title))
        },
        if list.is_empty() {
            String::new()
        } else {
            format!(": {}", list.join(", "))
        }
    ))
}

pub fn sankey(s: &Script, b: &mut Board) -> Made<String> {
    let mut names: Vec<String> = vec![];
    let mut ids: HashMap<String, usize> = HashMap::new();
    let mut flows: Vec<(usize, usize, f64)> = vec![];
    for l in &s.lines {
        let row = fields(&format!("sep=,\n{}", l.text))
            .into_iter()
            .next()
            .unwrap_or_default();
        let [a, z, v] = &row[..] else {
            return l.bad("a flow is written as from,to,amount");
        };
        let Some(v) = number(v) else {
            return l.bad_at(v.trim(), format!("“{}” is no number", v.trim()));
        };
        if v < 0.0 {
            return l.bad("a flow cannot be negative");
        }
        let mut id = |n: &str| {
            let n = n.trim().to_owned();
            *ids.entry(n.clone()).or_insert_with(|| {
                names.push(n);
                names.len() - 1
            })
        };
        let (a, z) = (id(a), id(z));
        if a == z {
            return l.bad("a flow cannot lead back to where it begins");
        }
        flows.push((a, z, v));
        if flows.len() > MOST || names.len() > 500 {
            return l.bad(format!("more than {MOST} flows or 500 places are not drawn"));
        }
    }
    let n = names.len();
    if !flows.iter().any(|f| f.2 > 0.0) {
        return Err(trouble(s.first, 0, "there are no flows to draw"));
    }
    // The longest way from a beginning gives the column.
    let mut rank = vec![0usize; n];
    for round in 0.. {
        let mut still = true;
        for (a, z, _) in &flows {
            if rank[*z] < rank[*a] + 1 {
                rank[*z] = rank[*a] + 1;
                still = false;
            }
        }
        if still {
            break;
        }
        if round > n {
            return Err(trouble(
                s.first,
                0,
                "these flows go round in a circle, which this chart cannot show",
            ));
        }
    }
    let last = rank.iter().copied().max().unwrap_or(0);
    for (i, r) in rank.iter_mut().enumerate() {
        // Ends stand at the right side.
        if !flows.iter().any(|f| f.0 == i) {
            *r = last;
        }
    }
    let k = b.size / 9.7;
    let sums = |i: usize| {
        let of = |k: usize| {
            flows
                .iter()
                .filter(|f| if k == 0 { f.0 == i } else { f.1 == i })
                .map(|f| f.2)
                .sum::<f64>()
        };
        (of(0), of(1))
    };
    let amount: Vec<f64> = (0..n).map(|i| sums(i).0.max(sums(i).1)).collect();
    let mut columns: Vec<Vec<usize>> = vec![vec![]; last + 1];
    (0..n).for_each(|i| columns[rank[i]].push(i));
    let deepest = columns.iter().map(Vec::len).max().unwrap_or(1) as f64;
    let gap = 11.0 * k;
    let high = (240.0 * k).max(deepest * (gap + 6.0 * k));
    let unit = columns
        .iter()
        .map(|c| (high - gap * (c.len() as f64 - 1.0)) / c.iter().map(|i| amount[*i]).sum::<f64>().max(1e-300))
        .fold(f64::MAX, f64::min);
    let tall: Vec<f64> = amount.iter().map(|a| (a * unit).max(0.6)).collect();
    let mut top = vec![0.0f64; n];
    let settle = |c: &[usize], top: &mut [f64]| {
        let mut y = 0.0;
        for i in c {
            top[*i] = top[*i].max(y);
            y = top[*i] + tall[*i] + gap;
        }
        let mut y = high;
        for i in c.iter().rev() {
            top[*i] = top[*i].min(y - tall[*i]);
            y = top[*i] - gap;
        }
    };
    for c in &columns {
        let sum: f64 = c.iter().map(|i| tall[*i] + gap).sum::<f64>() - gap;
        let mut y = (high - sum) / 2.0;
        for i in c {
            top[*i] = y;
            y += tall[*i] + gap;
        }
    }
    // Places move towards the ones they are joined with.
    for round in 0..24 {
        let order: Vec<usize> = if round % 2 == 0 {
            (0..=last).collect()
        } else {
            (0..=last).rev().collect()
        };
        for r in order {
            for i in columns[r].clone() {
                let (mut sum, mut weight) = (0.0, 0.0);
                for (a, z, v) in &flows {
                    let o = match (round % 2 == 0, *a == i, *z == i) {
                        (true, _, true) => *a,
                        (false, true, _) => *z,
                        _ => continue,
                    };
                    sum += (top[o] + tall[o] / 2.0) * v;
                    weight += v;
                }
                if weight > 0.0 {
                    top[i] = sum / weight - tall[i] / 2.0;
                }
            }
            columns[r].sort_by(|a, b| (top[*a] + tall[*a] / 2.0).total_cmp(&(top[*b] + tall[*b] / 2.0)));
            settle(&columns[r].clone(), &mut top);
        }
    }
    let wide = (b.room[0] * 0.92).min(560.0 * k).max(last as f64 * 90.0 * k);
    let bar = 11.0 * k;
    let step = (wide - bar) / last.max(1) as f64;
    let x = |i: usize| rank[i] as f64 * step;
    // Bands leave and arrive in the order of their other ends.
    let mut order: Vec<usize> = (0..flows.len()).collect();
    order.sort_by(|a, b| top[flows[*a].1].total_cmp(&top[flows[*b].1]));
    let mut out = vec![0.0f64; n];
    let mut left = vec![0.0; flows.len()];
    for i in &order {
        let (a, _, v) = flows[*i];
        left[*i] = top[a] + out[a];
        out[a] += v * unit;
    }
    order.sort_by(|a, b| top[flows[*a].0].total_cmp(&top[flows[*b].0]));
    let mut into = vec![0.0f64; n];
    let mut right = vec![0.0; flows.len()];
    for i in &order {
        let (_, z, v) = flows[*i];
        right[*i] = top[z] + into[z];
        into[z] += v * unit;
    }
    b.table = vec![vec!["From".into(), "To".into(), "Amount".into()]];
    for (i, (a, z, v)) in flows.iter().enumerate() {
        b.table
            .push(vec![names[*a].clone(), names[*z].clone(), super::plot::exact(*v)]);
        let h = (v * unit).max(0.4);
        let (x0, x1) = (x(*a) + bar, x(*z));
        let m = (x0 + x1) / 2.0;
        let (l, r) = (left[i], right[i]);
        let c = between(WHITE, b.theme.hue(*a), 0.38);
        // A thin light edge keeps bands apart where they cross.
        b.path(
            vec![
                Seg::M(x0, l),
                Seg::C(m, l, m, r, x1, r),
                Seg::L(x1, r + h),
                Seg::C(m, r + h, m, l + h, x0, l + h),
                Seg::Z,
            ],
            Some(c),
            Some(pen(WHITE, 0.5 * k)),
        );
        let hint = format!("{} to {}: {}", names[*a], names[*z], whole(*v));
        b.spot([m - 14.0 * k, (l + r) / 2.0, 28.0 * k, h.max(6.0 * k)], hint);
    }
    let mut lost = 0;
    for (r, c) in columns.iter().enumerate() {
        let mut end = f64::MIN;
        for i in c {
            b.rect([x(*i), top[*i], bar, tall[*i]], 0.0, Some(b.theme.hue(*i)), None);
            let t = format!(
                "{} {}",
                crate::markdown::board::raw(&names[*i]),
                whole((amount[*i] * 1e10).round() / 1e10)
            );
            // Words lie on light bands, so dark letters can be read everywhere.
            let w = b.words(
                &t,
                b.letters().sized(0.92),
                (step - bar - 8.0 * k).max(50.0 * k),
                if r == last { Align::End } else { Align::Start },
            )?;
            let y = top[*i] + (tall[*i] - w.h) / 2.0;
            if y < end - 1.0 {
                lost += 1;
                continue;
            }
            end = y + w.h;
            let at = if r == last {
                x(*i) - w.w - 4.0 * k
            } else {
                x(*i) + bar + 4.0 * k
            };
            b.put(w, at, y);
        }
    }
    if lost > 0 {
        b.note(
            s.first,
            0,
            format!("there is no room for the names of {lost} places; they stand in the table of values"),
        );
    }
    titles(b, &plain(&s.title), "", wide / 2.0, wide)?;
    Ok(format!(
        "Flow of amounts between {n} places: {}",
        flows
            .iter()
            .take(12)
            .map(|(a, z, v)| format!("{} to {} {}", names[*a], names[*z], whole(*v)))
            .collect::<Vec<_>>()
            .join("; ")
    ))
}
