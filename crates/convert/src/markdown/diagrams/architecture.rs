//! Services in groups, joined at given sides, in the grammar of `architecture-beta`.
use super::{
    graph::{Edge, Graph, Node, Set, Shape, Tip, MOST_NODES},
    layers::{At, Way},
    mermaid::{label, Line, Script},
};
use crate::{
    builtin::lines::Align,
    markdown::board::{circle, open, pen, plain, rounded, trouble, Board, Made, Words, WHITE},
};
use std::collections::{HashMap, HashSet, VecDeque};

#[derive(Debug, Clone, Default)]
struct Place {
    icon: String,
    title: String,
    group: Option<usize>,
    /// Only a point where lines meet.
    joint: bool,
}
#[derive(Debug, Clone, Copy)]
struct Tie {
    from: usize,
    to: usize,
    sides: [char; 2],
    tips: [bool; 2],
    /// The line ends at the group around its place.
    group: [bool; 2],
}
#[derive(Default)]
struct Plan {
    groups: Vec<Place>,
    places: Vec<Place>,
    ties: Vec<Tie>,
}
/// `name(icon)[Title] in group`
fn place(l: &Line, t: &str, groups: &HashMap<String, usize>) -> Made<(String, Place)> {
    let mut p = Place::default();
    let (t, home) = match t.rsplit_once(" in ") {
        Some((a, g)) if !g.contains(']') => (a, Some(g.trim())),
        _ => (t, None),
    };
    if let Some(g) = home {
        match groups.get(g) {
            Some(i) => p.group = Some(*i),
            None => return l.bad_at(g, format!("no group before this line is called “{g}”")),
        }
    }
    let end = t.find(['(', '[']).unwrap_or(t.len());
    let name = t[..end].trim().to_owned();
    if name.is_empty() || name.contains(char::is_whitespace) {
        return l.bad(format!("“{name}” is no name"));
    }
    let rest = &t[end..];
    if let Some(i) = rest.strip_prefix('(').and_then(|r| r.split_once(')')) {
        p.icon = i.0.trim().to_owned();
    }
    p.title = match rest.split_once('[').map(|r| r.1.trim().strip_suffix(']')) {
        Some(Some(w)) => label(w),
        Some(None) => return l.bad_at("[", "“]” is missing"),
        None => String::new(),
    };
    Ok((name, p))
}
/// `name{group}:R` or `R:name{group}`
fn end(l: &Line, t: &str, first: bool, names: &HashMap<String, usize>) -> Made<(usize, char, bool)> {
    let t = t.trim();
    let parts = if first {
        t.rsplit_once(':')
    } else {
        t.split_once(':').map(|(a, b)| (b, a))
    };
    let Some((name, side)) = parts else {
        return l.bad("a line is written as one:R -- L:two");
    };
    let side = match side.trim() {
        "L" => 'L',
        "R" => 'R',
        "T" => 'T',
        "B" => 'B',
        s => return l.bad(format!("“{s}” is no side; L, R, T and B are")),
    };
    let (name, group) = match name.trim().strip_suffix("{group}") {
        Some(n) => (n, true),
        None => (name.trim(), false),
    };
    match names.get(name) {
        Some(i) => Ok((*i, side, group)),
        None => l.bad_at(name, format!("no service before this line is called “{name}”")),
    }
}
fn read(s: &Script) -> Made<Plan> {
    let mut p = Plan::default();
    let mut groups = HashMap::new();
    let mut names = HashMap::new();
    for l in &s.lines {
        let (word, rest) = l.word();
        match word {
            "group" => {
                let (n, g) = place(l, rest, &groups)?;
                groups.insert(n, p.groups.len());
                p.groups.push(g);
            }
            "service" | "junction" => {
                let (n, mut v) = place(l, rest, &groups)?;
                v.joint = word == "junction";
                if names.insert(n.clone(), p.places.len()).is_some() {
                    return l.bad(format!("“{n}” is written twice"));
                }
                p.places.push(v);
            }
            "align" => return l.bad("“align” is not supported"),
            _ => {
                let Some(i) = l.text.find("--").or_else(|| l.text.find("-[")) else {
                    return l.bad(format!("“{}” is not understood", l.text));
                };
                let (a, z) = (&l.text[..i], &l.text[i + 2..]);
                if l.text[i..].starts_with("-[") {
                    return l.bad("words on lines are not supported here");
                }
                let (a, ta) = a.trim_end().strip_suffix('<').map_or((a, false), |a| (a, true));
                let (z, tz) = z.trim_start().strip_prefix('>').map_or((z, false), |z| (z, true));
                let (a, z) = (end(l, a, true, &names)?, end(l, z, false, &names)?);
                p.ties.push(Tie {
                    from: a.0,
                    to: z.0,
                    sides: [a.1, z.1],
                    tips: [ta, tz],
                    group: [a.2, z.2],
                });
            }
        }
        if p.places.len() > MOST_NODES || p.groups.len() > 200 || p.ties.len() > 2 * MOST_NODES {
            return l.bad(format!("more than {MOST_NODES} services or 200 groups are not drawn"));
        }
    }
    if p.places.is_empty() {
        return Err(trouble(s.first, 0, "there are no services to draw"));
    }
    Ok(p)
}
fn step(side: char) -> (i32, i32) {
    match side {
        'L' => (-1, 0),
        'R' => (1, 0),
        'T' => (0, -1),
        _ => (0, 1),
    }
}
impl Plan {
    fn homes(&self, i: usize) -> Vec<usize> {
        let mut out = vec![];
        let mut g = self.places[i].group;
        while let Some(x) = g.filter(|_| out.len() < 100) {
            out.push(x);
            g = self.groups[x].group;
        }
        out
    }
    /// Columns and rows in which every line leaves at its side and nothing stands in between. Nothing if
    /// there is no such order.
    fn grid(&self) -> Option<Vec<(i32, i32)>> {
        if self.places.len() > 200 {
            return None;
        }
        let mut at: Vec<Option<(i32, i32)>> = vec![None; self.places.len()];
        let mut right = 0;
        for start in 0..at.len() {
            if at[start].is_some() {
                continue;
            }
            let mut own: HashMap<(i32, i32), usize> = HashMap::from([((0, 0), start)]);
            let mut seen: HashMap<usize, (i32, i32)> = HashMap::from([(start, (0, 0))]);
            let mut queue = VecDeque::from([start]);
            while let Some(i) = queue.pop_front() {
                let (x, y) = seen[&i];
                for t in &self.ties {
                    let (o, sides) = if t.from == i {
                        (t.to, t.sides)
                    } else if t.to == i {
                        (t.from, [t.sides[1], t.sides[0]])
                    } else {
                        continue;
                    };
                    if seen.contains_key(&o) {
                        continue;
                    }
                    let ((ax, ay), (bx, by)) = (step(sides[0]), step(sides[1]));
                    let d = ((ax - bx).signum(), (ay - by).signum());
                    if d == (0, 0) {
                        return None;
                    }
                    let mut p = (x + d.0, y + d.1);
                    let mut n = 0;
                    while own.contains_key(&p) {
                        // Aside, so that no line runs through the one that is there.
                        n += 1;
                        let s = if n % 2 == 1 { (n + 1) / 2 } else { -(n / 2) };
                        p = if d.0 != 0 && d.1 == 0 {
                            (x + d.0, y + s)
                        } else {
                            (x + s, y + d.1)
                        };
                        if n > 400 {
                            return None;
                        }
                    }
                    own.insert(p, o);
                    seen.insert(o, p);
                    queue.push_back(o);
                }
            }
            let least = own.keys().map(|p| p.0).min().unwrap_or(0);
            let top = own.keys().map(|p| p.1).min().unwrap_or(0);
            let far = own.keys().map(|p| p.0).max().unwrap_or(0);
            for (i, p) in &seen {
                at[*i] = Some((p.0 - least + right, p.1 - top));
            }
            right += far - least + 1;
        }
        let at: Vec<(i32, i32)> = at.into_iter().collect::<Option<_>>()?;
        // No group may surround a stranger, and groups must keep apart.
        let mut boxes: Vec<Option<[i32; 4]>> = vec![None; self.groups.len()];
        for (i, p) in at.iter().enumerate() {
            for g in self.homes(i) {
                let b = boxes[g].get_or_insert([p.0, p.1, p.0, p.1]);
                *b = [b[0].min(p.0), b[1].min(p.1), b[2].max(p.0), b[3].max(p.1)];
            }
        }
        for (i, p) in at.iter().enumerate() {
            let own = self.homes(i);
            for (g, b) in boxes.iter().enumerate() {
                if let Some(b) = b {
                    if !own.contains(&g) && (b[0]..=b[2]).contains(&p.0) && (b[1]..=b[3]).contains(&p.1) {
                        return None;
                    }
                }
            }
        }
        let inside = |a: usize, b: usize| {
            let mut g = Some(a);
            for _ in 0..100 {
                let Some(x) = g else { return false };
                if x == b {
                    return true;
                }
                g = self.groups[x].group;
            }
            false
        };
        for (i, a) in boxes.iter().enumerate() {
            for (j, b) in boxes.iter().enumerate().skip(i + 1) {
                if let (Some(a), Some(b)) = (a, b) {
                    let meet = a[0] <= b[2] && b[0] <= a[2] && a[1] <= b[3] && b[1] <= a[3];
                    if meet && !inside(i, j) && !inside(j, i) {
                        return None;
                    }
                }
            }
        }
        let taken: HashSet<(i32, i32)> = at.iter().copied().collect();
        for t in &self.ties {
            let (a, z) = (at[t.from], at[t.to]);
            let (sa, sz) = (step(t.sides[0]), step(t.sides[1]));
            // Straight lines need a free way, and corners must turn towards their end.
            if sa.0 == -sz.0 && sa.1 == -sz.1 {
                let d = ((z.0 - a.0).signum(), (z.1 - a.1).signum());
                if d != sa {
                    return None;
                }
                let mut p = (a.0 + d.0, a.1 + d.1);
                while p != z {
                    if taken.contains(&p) {
                        return None;
                    }
                    p = (p.0 + d.0, p.1 + d.1);
                }
            } else {
                let corner = if sa.0 != 0 { (z.0, a.1) } else { (a.0, z.1) };
                let ok =
                    |from: (i32, i32), s: (i32, i32)| ((corner.0 - from.0).signum(), (corner.1 - from.1).signum()) == s;
                if !ok(a, sa) || !ok(z, sz) || taken.contains(&corner) {
                    return None;
                }
            }
        }
        Some(at)
    }
    fn draw(&self, b: &mut Board, at: &[(i32, i32)]) -> Made<()> {
        let k = b.size / 9.7;
        let mut words: Vec<Words> = vec![];
        for p in &self.places {
            words.push(b.words(&p.title, b.letters(), 95.0 * k, Align::Centre)?);
        }
        let mut heads: Vec<Words> = vec![];
        for g in &self.groups {
            heads.push(b.words(&g.title, b.letters().bold(), 160.0 * k, Align::Start)?);
        }
        let icon = 34.0 * k;
        let (cols, rows) = (
            at.iter().map(|p| p.0).max().unwrap_or(0) as usize + 1,
            at.iter().map(|p| p.1).max().unwrap_or(0) as usize + 1,
        );
        let mut wide = vec![icon; cols];
        let mut tall = vec![icon; rows];
        for (p, w) in at.iter().zip(&words) {
            wide[p.0 as usize] = wide[p.0 as usize].max(w.w);
            tall[p.1 as usize] = tall[p.1 as usize].max(icon + 2.0 * (w.h + 3.0 * k));
        }
        // Room for the edges of groups and for lines between the places.
        let deep = (0..self.places.len()).map(|i| self.homes(i).len()).max().unwrap_or(0) as f64;
        let gap = [34.0 * k + deep * 18.0 * k, 26.0 * k + deep * 34.0 * k];
        let middles = |v: &[f64], gap: f64| -> Vec<f64> {
            let mut at = 0.0;
            v.iter()
                .map(|w| {
                    let m = at + w / 2.0;
                    at += w + gap;
                    m
                })
                .collect()
        };
        let (cx, cy) = (middles(&wide, gap[0]), middles(&tall, gap[1]));
        let mid = |i: usize| (cx[at[i].0 as usize], cy[at[i].1 as usize]);
        let area = |i: usize| {
            let (x, y) = mid(i);
            let w = words[i].w.max(icon) / 2.0;
            [
                x - w,
                y - icon / 2.0,
                x + w,
                y + icon / 2.0 + if words[i].w > 0.0 { words[i].h + 3.0 * k } else { 0.0 },
            ]
        };
        // Inner groups first, because outer ones go around them.
        let mut frames: Vec<Option<[f64; 4]>> = vec![None; self.groups.len()];
        let depth = |g: usize| {
            let mut n = 0;
            let mut g = self.groups[g].group;
            while let Some(x) = g.filter(|_| n < 100) {
                n += 1;
                g = self.groups[x].group;
            }
            n
        };
        let mut order: Vec<usize> = (0..self.groups.len()).collect();
        order.sort_by_key(|g| std::cmp::Reverse(depth(*g)));
        for g in &order {
            let own = (0..self.places.len())
                .filter(|i| self.places[*i].group == Some(*g))
                .map(area);
            let inner = (0..self.groups.len())
                .filter(|i| self.groups[*i].group == Some(*g))
                .filter_map(|i| frames[i]);
            let all: Vec<[f64; 4]> = own.chain(inner).collect();
            let Some(a) = all
                .into_iter()
                .reduce(|a, b| [a[0].min(b[0]), a[1].min(b[1]), a[2].max(b[2]), a[3].max(b[3])])
            else {
                continue;
            };
            let p = 9.0 * k;
            let l = a[0] - p;
            frames[*g] = Some([
                l,
                a[1] - p - heads[*g].h - 3.0 * k,
                (a[2] + p).max(l + heads[*g].w + 2.0 * p),
                a[3] + p,
            ]);
        }
        for g in order.iter().rev() {
            if let Some([l, t, r, z]) = frames[*g] {
                let mut line = pen(b.theme.group_edge, 0.9 * k);
                line.dash = vec![4.0 * k, 3.0 * k];
                b.rect([l, t, r - l, z - t], 3.0 * k, Some(b.theme.group), Some(line));
                b.put(heads[*g].clone(), l + 6.0 * k, t + 4.0 * k);
            }
        }
        for t in &self.ties {
            let foot = |j: usize| {
                let i = [t.from, t.to][j];
                let (x, y) = mid(i);
                let s = step(t.sides[j]);
                if self.places[i].joint {
                    return (x, y);
                }
                match self.places[i].group.and_then(|g| frames[g]).filter(|_| t.group[j]) {
                    Some(f) => match t.sides[j] {
                        'L' => (f[0], y),
                        'R' => (f[2], y),
                        'T' => (x, f[1]),
                        _ => (x, f[3]),
                    },
                    None if t.sides[j] == 'B' => (x, area(i)[3] + 1.5 * k),
                    None => (x + s.0 as f64 * icon / 2.0, y + s.1 as f64 * icon / 2.0),
                }
            };
            let (a, z) = (foot(0), foot(1));
            let mut p = vec![a];
            if (a.0 - z.0).abs() > 0.01 && (a.1 - z.1).abs() > 0.01 {
                p.push(if step(t.sides[0]).0 != 0 {
                    (z.0, a.1)
                } else {
                    (a.0, z.1)
                });
            }
            p.push(z);
            let line = pen(b.theme.line, 1.1 * k);
            let n = p.len();
            for (j, on) in t.tips.into_iter().enumerate() {
                if on {
                    let (e, f) = if j == 0 { (p[0], p[1]) } else { (p[n - 1], p[n - 2]) };
                    let d = (e.0 - f.0).hypot(e.1 - f.1).max(1e-6);
                    let u = ((e.0 - f.0) / d, (e.1 - f.1) / d);
                    super::graph::sign(b, Tip::Arrow, e, u, k, &line);
                    let cut = 6.5 * k;
                    let q = (e.0 - u.0 * cut, e.1 - u.1 * cut);
                    if j == 0 {
                        p[0] = q;
                    } else {
                        p[n - 1] = q;
                    }
                }
            }
            b.path(open(&p), None, Some(line));
        }
        for (i, p) in self.places.iter().enumerate() {
            let (x, y) = mid(i);
            if p.joint {
                b.path(circle(x, y, 2.4 * k), Some(b.theme.line), None);
                continue;
            }
            picture(b, &p.icon, x, y, icon, k);
            let w = words[i].clone();
            b.put(w.clone(), x - w.w / 2.0, y + icon / 2.0 + 2.0 * k);
        }
        Ok(())
    }
}
/// A sign for a service, drawn here because icon fonts are not read.
fn picture(b: &mut Board, icon: &str, x: f64, y: f64, size: f64, k: f64) {
    let e = b.theme.edge;
    let r = size / 2.0;
    b.path(
        rounded(x - r, y - r, size, size, 4.0 * k),
        Some(b.theme.fill),
        Some(pen(e, 1.0 * k)),
    );
    let line = pen(e, 1.2 * k);
    let u = size / 34.0;
    let at = |dx: f64, dy: f64| (x + dx * u, y + dy * u);
    let shape = |b: &mut Board, s: Shape, w: f64, h: f64| {
        let a = [x - w * u / 2.0, y - h * u / 2.0, w * u, h * u];
        super::graph::outline(b, s, a, WHITE, line.clone(), k);
    };
    match icon {
        "database" => shape(b, Shape::Cylinder, 18.0, 22.0),
        "cloud" => shape(b, Shape::Cloud, 25.0, 17.0),
        "disk" => {
            b.rect(
                [at(-10.0, -10.0).0, at(0.0, -10.0).1, 20.0 * u, 20.0 * u],
                3.0 * k,
                Some(WHITE),
                Some(line.clone()),
            );
            b.path(circle(x, y - 1.0 * u, 6.5 * u), None, Some(line.clone()));
            b.path(circle(x, y - 1.0 * u, 1.6 * u), Some(e), None);
        }
        "internet" => {
            let r = 11.0 * u;
            b.path(circle(x, y, r), Some(WHITE), Some(line.clone()));
            b.rule((x - r, y), (x + r, y), line.clone());
            b.rule((x, y - r), (x, y + r), line.clone());
            b.path(
                rounded(x - r * 0.5, y - r, r, 2.0 * r, r * 0.5).into_iter().collect(),
                None,
                Some(line),
            );
        }
        "server" | "" => {
            for i in 0..3 {
                let t = at(-11.0, -11.0 + 7.7 * i as f64);
                b.rect([t.0, t.1, 22.0 * u, 6.4 * u], 1.2 * k, Some(WHITE), Some(line.clone()));
                b.path(circle(t.0 + 4.0 * u, t.1 + 3.2 * u, 1.1 * u), Some(e), None);
            }
        }
        _ => {
            b.rect(
                [at(-10.0, 0.0).0, at(0.0, -8.0).1, 20.0 * u, 16.0 * u],
                1.5 * k,
                Some(WHITE),
                Some(line.clone()),
            );
            b.rule(at(-10.0, -3.5), at(10.0, -3.5), line);
        }
    }
}
pub fn draw(s: &Script, b: &mut Board) -> Made<String> {
    let p = read(s)?;
    let odd: HashSet<&str> = p
        .places
        .iter()
        .chain(&p.groups)
        .map(|p| p.icon.as_str())
        .filter(|i| !matches!(*i, "" | "cloud" | "database" | "disk" | "internet" | "server"))
        .collect();
    for i in odd {
        b.note(
            s.first,
            0,
            format!("the sign “{i}” is not known; a plain one stands in its place"),
        );
    }
    match p.grid() {
        Some(at) => {
            p.draw(b, &at)?;
            if !s.title.is_empty() {
                let t = b.words(&s.title, b.letters().bold().sized(1.2), 400.0, Align::Centre)?;
                let y = b.top() - t.h - 8.0;
                b.put(t, 0.0, y);
            }
        }
        None => {
            b.note(
                s.first,
                0,
                "not every line can leave at the side that is written; the services are placed in ranks instead",
            );
            graph(&p, &s.title).draw(b, 0.0)?;
        }
    }
    let names: Vec<String> = p
        .places
        .iter()
        .filter(|p| !p.joint)
        .take(20)
        .map(|p| plain(&p.title))
        .collect();
    Ok(format!(
        "Architecture with {} services: {}",
        p.places.iter().filter(|p| !p.joint).count(),
        names.join(", ")
    ))
}
fn graph(p: &Plan, title: &str) -> Graph {
    let mut g = Graph {
        way: Way::Right,
        title: title.to_owned(),
        ..Default::default()
    };
    g.sets = p
        .groups
        .iter()
        .map(|g| Set {
            label: g.title.clone(),
            parent: g.group,
            ..Default::default()
        })
        .collect();
    g.nodes = p
        .places
        .iter()
        .map(|p| Node {
            label: p.title.clone(),
            frame: p.group,
            shape: match p.icon.as_str() {
                _ if p.joint => Shape::Dot,
                "database" | "disk" => Shape::Cylinder,
                "cloud" => Shape::Cloud,
                "internet" => Shape::Circle,
                _ => Shape::Box,
            },
            ..Default::default()
        })
        .collect();
    for t in &p.ties {
        // Lines that leave to the left or the top lead backwards.
        let back = matches!(t.sides[0], 'L' | 'T') && !matches!(t.sides[1], 'L' | 'T');
        let tips = t.tips.map(|t| if t { Tip::Arrow } else { Tip::None });
        let ends = [0, 1].map(|j| {
            let i = [t.from, t.to][j];
            p.places[i].group.filter(|_| t.group[j]).map_or(At::Item(i), At::Frame)
        });
        g.edges.push(if back {
            Edge {
                tips: [tips[1], tips[0]],
                ..Edge::new(ends[1], ends[0])
            }
        } else {
            Edge {
                tips,
                ..Edge::new(ends[0], ends[1])
            }
        });
    }
    g
}
