//! Places boxes in ranks, so that lines run one way, cross rarely and never go through a box.
//!
//! The steps are the usual ones: lines that run back are turned round, every box gets a rank, long lines
//! are divided into a point for each rank, ranks are ordered against crossings, and places across are
//! chosen so that boxes stand over what they lead to. Between two ranks there is nothing but lines.
//!
//! Inside, ranks always run downwards; `Way` turns the result. A frame that no line enters from outside is
//! laid out by itself and stands in the larger drawing like a box.
use std::collections::{HashMap, HashSet};

#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub enum Way {
    #[default]
    Down,
    Up,
    Right,
    Left,
}
impl Way {
    pub fn level(self) -> bool {
        matches!(self, Self::Right | Self::Left)
    }
    fn back(self) -> bool {
        matches!(self, Self::Up | Self::Left)
    }
}
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum At {
    Item(usize),
    Frame(usize),
}
#[derive(Debug, Clone, Default)]
pub struct Item {
    pub w: f64,
    pub h: f64,
    pub frame: Option<usize>,
    /// Items with the same number stand in one rank.
    pub same: Option<usize>,
    /// It keeps its size when many lines meet at one side.
    pub stiff: bool,
}
#[derive(Debug, Clone)]
pub struct Link {
    pub from: At,
    pub to: At,
    /// Width and height of the words in its middle.
    pub label: Option<[f64; 2]>,
    /// Words at its two ends.
    pub ends: [Option<[f64; 2]>; 2],
    /// Room for the signs at its two ends.
    pub tips: [f64; 2],
    /// How many ranks it spans at least.
    pub span: usize,
}
impl Link {
    pub fn new(from: At, to: At) -> Self {
        Self {
            from,
            to,
            label: None,
            ends: [None; 2],
            tips: [0.0; 2],
            span: 1,
        }
    }
}
#[derive(Debug, Clone, Default)]
pub struct Frame {
    pub parent: Option<usize>,
    /// Width and height of its title.
    pub title: [f64; 2],
    pub way: Option<Way>,
}
#[derive(Debug, Clone, Copy)]
pub struct Gaps {
    /// Between boxes of one rank.
    pub across: f64,
    /// Between ranks.
    pub along: f64,
    /// Between a frame and what is in it.
    pub pad: f64,
}
/// Where a line runs.
#[derive(Debug, Clone, Default)]
pub struct Route {
    /// Stretches along the ranks: a place across, and where the stretch starts and ends. Turned already.
    pub stretches: Vec<[(f64, f64); 2]>,
    /// Middle of the words.
    pub label: Option<(f64, f64)>,
    /// The stretch that the words stand on.
    pub broken: Option<usize>,
    pub ends: [Option<(f64, f64)>; 2],
    /// Goes round the side of its own box, or over others in the same rank.
    pub bow: bool,
    /// Its ranks follow each other across the page.
    pub level: bool,
    /// Items it leads to instead of a frame that has no free side.
    pub instead: [Option<usize>; 2],
}
#[derive(Debug, Clone, Default)]
pub struct Plan {
    /// Left, top, width and height.
    pub items: Vec<[f64; 4]>,
    pub frames: Vec<[f64; 4]>,
    pub links: Vec<Route>,
    pub w: f64,
    pub h: f64,
}

const MOST_POINTS: usize = 12_000;
const DEEPEST: usize = 40;
/// Room for one line at the side of a box.
const PORT: f64 = 9.0;

/// One box while a level is laid out: an item or a finished frame.
#[derive(Clone)]
struct Cell {
    w: f64,
    h: f64,
    frame: Option<usize>,
    same: Option<usize>,
    stiff: bool,
}

pub fn plan(items: &[Item], links: &[Link], frames: &[Frame], way: Way, gaps: Gaps) -> Result<Plan, String> {
    let above = |mut f: Option<usize>| {
        let mut v = vec![];
        while let Some(i) = f {
            v.push(i);
            if v.len() > DEEPEST {
                break;
            }
            f = frames[i].parent;
        }
        v
    };
    let chains: Vec<Vec<usize>> = (0..frames.len()).map(|f| above(Some(f))).collect();
    if chains.iter().any(|c| c.len() > DEEPEST) {
        return Err(format!("frames stand in each other more than {DEEPEST} times"));
    }
    let outer = |a: At| match a {
        At::Item(i) => above(items[i].frame),
        At::Frame(f) => above(frames[f].parent),
    };
    let mut alone = vec![true; frames.len()];
    for l in links {
        let (a, b) = (outer(l.from), outer(l.to));
        for f in a
            .iter()
            .filter(|f| !b.contains(f))
            .chain(b.iter().filter(|f| !a.contains(f)))
        {
            alone[*f] = false;
        }
    }
    let mut out = Plan {
        items: items.iter().map(|i| [0.0, 0.0, i.w, i.h]).collect(),
        frames: vec![[0.0; 4]; frames.len()],
        links: vec![Route::default(); links.len()],
        ..Default::default()
    };
    // The deepest frames first, then the drawing itself.
    let mut order: Vec<usize> = (0..frames.len()).filter(|f| alone[*f]).collect();
    order.sort_by_key(|f| std::cmp::Reverse(chains[*f].len()));
    let level = |home: Option<usize>| -> Vec<usize> {
        // Frames laid out together with this one: every frame up to it lets lines through.
        let inside = |f: usize| {
            for g in &chains[f] {
                if Some(*g) == home {
                    return true;
                }
                if alone[*g] {
                    return false;
                }
            }
            home.is_none()
        };
        (0..frames.len()).filter(|f| !alone[*f] && inside(*f)).collect()
    };
    let turned = |home: Option<usize>| {
        let own = home.map_or(vec![], |h| chains[h].clone());
        own.iter()
            .filter(|f| alone[**f])
            .find_map(|f| frames[*f].way)
            .unwrap_or(way)
    };
    // What belongs to a level: items and finished frames, by where they really are.
    let home_of = |f: Option<usize>| -> Option<usize> { above(f).into_iter().find(|g| alone[*g]) };
    let mut members: HashMap<Option<usize>, Vec<At>> = HashMap::new();
    for (i, it) in items.iter().enumerate() {
        members.entry(home_of(it.frame)).or_default().push(At::Item(i));
    }
    for f in 0..frames.len() {
        if alone[f] {
            members.entry(home_of(frames[f].parent)).or_default().push(At::Frame(f));
        }
    }
    // What stands in a finished frame moves with it.
    type Held = (Vec<At>, Vec<usize>, Vec<usize>);
    let mut held: HashMap<usize, Held> = HashMap::new();
    let mut by_home: HashMap<Option<usize>, Vec<usize>> = HashMap::new();
    for (i, l) in links.iter().enumerate() {
        let (a, b) = (outer(l.from), outer(l.to));
        let common = a.iter().find(|f| b.contains(f)).copied();
        by_home.entry(home_of(common)).or_default().push(i);
    }
    for home in order.into_iter().map(Some).chain([None]) {
        let own = members.remove(&home).unwrap_or_default();
        let inner = level(home);
        let way = turned(home);
        let mut index = HashMap::new();
        let cells: Vec<Cell> = own
            .iter()
            .enumerate()
            .map(|(k, a)| {
                let (b, frame, same, stiff, key) = match *a {
                    At::Item(i) => (out.items[i], items[i].frame, items[i].same, items[i].stiff, (0, i)),
                    At::Frame(f) => (out.frames[f], frames[f].parent, None, true, (1, f)),
                };
                index.insert(key, k);
                Cell {
                    w: b[2],
                    h: b[3],
                    frame: frame.filter(|f| inner.contains(f)),
                    same,
                    stiff,
                }
            })
            .collect();
        let place: HashMap<usize, usize> = inner.iter().enumerate().map(|(k, f)| (*f, k)).collect();
        let sub: Vec<Frame> = inner
            .iter()
            .map(|f| Frame {
                parent: frames[*f].parent.and_then(|p| place.get(&p)).copied(),
                ..frames[*f].clone()
            })
            .collect();
        let cells: Vec<Cell> = cells
            .into_iter()
            .map(|c| Cell {
                frame: c.frame.and_then(|f| place.get(&f)).copied(),
                ..c
            })
            .collect();
        let mine = by_home.remove(&home).unwrap_or_default();
        let at = |a: At| match a {
            At::Item(i) => index.get(&(0, i)).map(|k| At::Item(*k)),
            At::Frame(f) if alone[f] => index.get(&(1, f)).map(|k| At::Item(*k)),
            At::Frame(f) => place.get(&f).map(|k| At::Frame(*k)),
        };
        let mut wires = vec![];
        let mut kept = vec![];
        for i in mine {
            if let (Some(from), Some(to)) = (at(links[i].from), at(links[i].to)) {
                wires.push(Link {
                    from,
                    to,
                    ..links[i].clone()
                });
                kept.push(i);
            }
        }
        let p = pieces(&cells, &wires, &sub, way, gaps)?;
        let (mut dx, mut dy) = (0.0, 0.0);
        if let Some(f) = home {
            let title = frames[f].title;
            let w = p.w.max(title[0]) + 2.0 * gaps.pad;
            let h = p.h + 2.0 * gaps.pad + title[1];
            (dx, dy) = ((w - p.w) / 2.0, gaps.pad + title[1]);
            out.frames[f] = [0.0, 0.0, w, h];
        } else {
            (out.w, out.h) = (p.w, p.h);
        }
        let mut moved: (Vec<At>, Vec<usize>, Vec<usize>) = (vec![], vec![], vec![]);
        for (k, a) in own.iter().enumerate() {
            let [x, y, w, h] = p.items[k];
            let (x, y) = (x + dx, y + dy);
            match *a {
                At::Item(i) => {
                    out.items[i] = [x, y, w, h];
                    moved.0.push(*a);
                }
                At::Frame(f) => {
                    // Centred when the box was made wider for words at its lines.
                    let (x, y) = (x + (w - out.frames[f][2]) / 2.0, y + (h - out.frames[f][3]) / 2.0);
                    out.frames[f][0] = x;
                    out.frames[f][1] = y;
                    moved.1.push(f);
                    if let Some(own) = held.remove(&f) {
                        for a in &own.0 {
                            if let At::Item(i) = a {
                                out.items[*i][0] += x;
                                out.items[*i][1] += y;
                            }
                        }
                        for g in &own.1 {
                            out.frames[*g][0] += x;
                            out.frames[*g][1] += y;
                        }
                        for l in &own.2 {
                            out.links[*l].shift(x, y);
                        }
                        moved.0.extend(own.0);
                        moved.1.extend(own.1);
                        moved.2.extend(own.2);
                    }
                }
            }
        }
        for (k, f) in inner.iter().enumerate() {
            let [x, y, w, h] = p.frames[k];
            out.frames[*f] = [x + dx, y + dy, w, h];
            moved.1.push(*f);
        }
        for (k, i) in kept.iter().enumerate() {
            out.links[*i] = p.links[k].clone();
            out.links[*i].shift(dx, dy);
            for o in &mut out.links[*i].instead {
                *o = o.and_then(|k| if let At::Item(i) = own[k] { Some(i) } else { None });
            }
            moved.2.push(*i);
        }
        if let Some(f) = home {
            held.insert(f, moved);
        }
    }
    Ok(out)
}
impl Route {
    fn shift(&mut self, dx: f64, dy: f64) {
        let on = |p: &mut (f64, f64)| *p = (p.0 + dx, p.1 + dy);
        self.stretches.iter_mut().flatten().for_each(on);
        self.label.iter_mut().for_each(on);
        self.ends.iter_mut().flatten().for_each(on);
    }
    fn turn(&mut self, f: impl Fn((f64, f64)) -> (f64, f64)) {
        let on = |p: &mut (f64, f64)| *p = f(*p);
        self.stretches.iter_mut().flatten().for_each(on);
        self.label.iter_mut().for_each(on);
        self.ends.iter_mut().flatten().for_each(on);
    }
}

/// Parts without a line between them are laid out one by one and set in rows.
fn pieces(cells: &[Cell], links: &[Link], frames: &[Frame], way: Way, gaps: Gaps) -> Result<Plan, String> {
    let (n, m) = (cells.len(), frames.len());
    let mut group: Vec<usize> = (0..n + m).collect();
    fn root(g: &mut [usize], mut i: usize) -> usize {
        while g[i] != i {
            g[i] = g[g[i]];
            i = g[i];
        }
        i
    }
    let mut join = |a: usize, b: usize| {
        let (a, b) = (root(&mut group, a), root(&mut group, b));
        group[a.max(b)] = a.min(b);
    };
    let mut rows: HashMap<usize, usize> = HashMap::new();
    for (i, c) in cells.iter().enumerate() {
        if let Some(f) = c.frame {
            join(i, n + f);
        }
        if let Some(s) = c.same {
            join(i, *rows.entry(s).or_insert(i));
        }
    }
    for (f, x) in frames.iter().enumerate() {
        if let Some(p) = x.parent {
            join(n + f, n + p);
        }
    }
    let id = |a: At| match a {
        At::Item(i) => i,
        At::Frame(f) => n + f,
    };
    for l in links {
        join(id(l.from), id(l.to));
    }
    let mut parts: Vec<(usize, Vec<usize>)> = vec![];
    let mut known: HashMap<usize, usize> = HashMap::new();
    for i in 0..n + m {
        let r = root(&mut group, i);
        let k = *known.entry(r).or_insert_with(|| {
            parts.push((r, vec![]));
            parts.len() - 1
        });
        parts[k].1.push(i);
    }
    let mut out = Plan {
        items: vec![[0.0; 4]; n],
        frames: vec![[0.0; 4]; m],
        links: vec![Route::default(); links.len()],
        ..Default::default()
    };
    let mut of: Vec<Vec<usize>> = vec![vec![]; parts.len()];
    for (i, l) in links.iter().enumerate() {
        of[known[&root(&mut group, id(l.from))]].push(i);
    }
    let mut plans = vec![];
    for (k, (_, list)) in parts.iter().enumerate() {
        let place: HashMap<usize, usize> = list.iter().enumerate().map(|(k, i)| (*i, k)).collect();
        let c = list.iter().filter(|i| **i < n).count();
        let own: Vec<Cell> = list[..c]
            .iter()
            .map(|i| Cell {
                frame: cells[*i].frame.map(|f| place[&(n + f)] - c),
                ..cells[*i].clone()
            })
            .collect();
        let fr: Vec<Frame> = list[c..]
            .iter()
            .map(|i| Frame {
                parent: frames[*i - n].parent.map(|p| place[&(n + p)] - c),
                ..frames[*i - n].clone()
            })
            .collect();
        let at = |a: At| match a {
            At::Item(i) => At::Item(place[&i]),
            At::Frame(f) => At::Frame(place[&(n + f)] - c),
        };
        let wires: Vec<Link> = of[k]
            .iter()
            .map(|i| Link {
                from: at(links[*i].from),
                to: at(links[*i].to),
                ..links[*i].clone()
            })
            .collect();
        plans.push(Layers::of(&own, &wires, &fr, way, gaps)?);
    }
    let area: f64 = plans.iter().map(|p| (p.w + gaps.across) * (p.h + gaps.across)).sum();
    let widest = plans.iter().map(|p| p.w).fold(0.0, f64::max);
    let most = widest.max((area * 1.7).sqrt());
    let (mut x, mut y, mut high) = (0.0, 0.0, 0.0f64);
    for (k, p) in plans.into_iter().enumerate() {
        if x > 0.0 && x + p.w > most + 0.01 {
            y += high + gaps.across.max(gaps.along * 0.6);
            (x, high) = (0.0, 0.0);
        }
        let c = p.items.len();
        for (j, i) in parts[k].1.iter().enumerate() {
            let (from, to) = if j < c {
                (p.items[j], &mut out.items[*i])
            } else {
                (p.frames[j - c], &mut out.frames[*i - n])
            };
            *to = [from[0] + x, from[1] + y, from[2], from[3]];
        }
        for (j, i) in of[k].iter().enumerate() {
            out.links[*i] = p.links[j].clone();
            out.links[*i].shift(x, y);
            for o in out.links[*i].instead.iter_mut().flatten() {
                *o = parts[k].1[*o];
            }
        }
        out.w = out.w.max(x + p.w);
        high = high.max(p.h);
        out.h = out.h.max(y + p.h);
        x += p.w + gaps.across * 1.4;
    }
    Ok(out)
}

/// A place in a rank: a box, a point of a long line, words of a line, or what keeps a frame open.
#[derive(Clone)]
struct Spot {
    rank: usize,
    /// How far it reaches to both sides.
    side: [f64; 2],
    tall: f64,
    frame: Option<usize>,
    real: bool,
}
struct Layers<'a> {
    frames: &'a [Frame],
    gaps: Gaps,
    spots: Vec<Spot>,
    ranks: Vec<Vec<usize>>,
    /// Neighbours in the rank above and below, with how strongly a line pulls.
    up: Vec<Vec<(usize, f64)>>,
    down: Vec<Vec<(usize, f64)>>,
    pos: Vec<f64>,
    chains: Vec<Vec<usize>>,
}
/// One line while it is laid out.
struct Wire {
    /// Spots from the upper rank to the lower one.
    path: Vec<usize>,
    /// It runs against the ranks.
    back: bool,
    flat: bool,
    label: Option<usize>,
    instead: [Option<usize>; 2],
}

impl<'a> Layers<'a> {
    fn of(cells: &[Cell], links: &[Link], frames: &'a [Frame], way: Way, gaps: Gaps) -> Result<Plan, String> {
        let level = way.level();
        let flip = |[a, b]: [f64; 2]| if level { [b, a] } else { [a, b] };
        let n = cells.len();
        let sizes: Vec<[f64; 2]> = cells.iter().map(|c| flip([c.w, c.h])).collect();
        let labels = links.iter().any(|l| l.label.is_some());
        let unit = if labels { 2 } else { 1 };
        let along = gaps.along / unit as f64;

        // --- ranks ---
        let m = frames.len();
        // Every frame a line leads to gets an upper and a lower end.
        let mut nodes = n;
        let mut ends: HashMap<usize, usize> = HashMap::new();
        let mut arcs: Vec<(usize, usize, usize)> = vec![];
        let asked: HashSet<usize> = links
            .iter()
            .flat_map(|l| [l.from, l.to])
            .filter_map(|a| if let At::Frame(f) = a { Some(f) } else { None })
            .collect();
        let chain = |mut f: Option<usize>| {
            let mut v = vec![];
            while let Some(i) = f {
                v.push(i);
                f = frames[i].parent;
            }
            v
        };
        let mut asked: Vec<usize> = asked.into_iter().collect();
        asked.sort_unstable();
        for f in asked {
            ends.insert(f, nodes);
            for (i, c) in cells.iter().enumerate() {
                if chain(c.frame).contains(&f) {
                    arcs.push((nodes, i, 0));
                    arcs.push((i, nodes + 1, 0));
                }
            }
            nodes += 2;
        }
        // Boxes that share a rank count as one.
        let mut same: HashMap<usize, usize> = HashMap::new();
        let one: Vec<usize> = (0..nodes)
            .map(|i| match cells.get(i).and_then(|c| c.same) {
                Some(s) => *same.entry(s).or_insert(i),
                None => i,
            })
            .collect();
        let node = |a: At, lower: bool| match a {
            At::Item(i) => one[i],
            At::Frame(f) => ends[&f] + usize::from(lower),
        };
        for l in links {
            let (a, b) = (node(l.from, true), node(l.to, false));
            if a != b {
                arcs.push((a, b, l.span.clamp(1, 20) * unit));
            }
        }
        for a in &mut arcs {
            (a.0, a.1) = (one[a.0], one[a.1]);
        }
        arcs.retain(|a| a.0 != a.1);
        let rank = ranked(nodes, &arcs);

        // --- spots ---
        let mut s = Layers {
            frames,
            gaps,
            spots: vec![],
            ranks: vec![],
            up: vec![],
            down: vec![],
            pos: vec![],
            chains: (0..m).map(|f| chain(Some(f))).collect(),
        };
        // Loops take room at the side of their box.
        let mut loops: Vec<Vec<usize>> = vec![vec![]; n];
        for (i, l) in links.iter().enumerate() {
            if let (At::Item(a), At::Item(b)) = (l.from, l.to) {
                if a == b {
                    loops[a].push(i);
                }
            }
        }
        // Words at the ends of lines need room beside each other.
        let mut slots = vec![[0.0f64; 2]; n];
        for l in links {
            for (k, a) in [l.from, l.to].into_iter().enumerate() {
                let At::Item(i) = a else { continue };
                let least = if cells[i].stiff { 0.0 } else { PORT };
                let other = match [l.to, l.from][k] {
                    At::Item(j) if j == i => continue,
                    At::Item(j) => rank[one[j]],
                    At::Frame(f) => rank[ends[&f]],
                };
                slots[i][usize::from(other > rank[one[i]])] += l.ends[k].map_or(least, |e| flip(e)[0] + 10.0);
            }
        }
        for i in 0..n {
            let wide = sizes[i][0].max(slots[i][0]).max(slots[i][1]);
            let extra: f64 = loops[i]
                .iter()
                .map(|l| 16.0 + links[*l].label.map_or(0.0, |w| flip(w)[0] + 4.0))
                .sum();
            s.add(Spot {
                rank: rank[one[i]],
                side: [wide / 2.0, wide / 2.0 + extra],
                tall: sizes[i][1],
                frame: cells[i].frame,
                real: true,
            });
        }
        // Ranks of the frames.
        let mut span = vec![[usize::MAX, 0]; m];
        for (i, c) in cells.iter().enumerate() {
            for f in chain(c.frame) {
                span[f] = [span[f][0].min(rank[one[i]]), span[f][1].max(rank[one[i]])];
            }
        }
        // Whether one end is a frame that holds the other.
        let inside = |a: At, b: At| {
            let held = |x: At, f: At| match (x, f) {
                (At::Item(i), At::Frame(f)) => chain(cells[i].frame).contains(&f),
                (At::Frame(g), At::Frame(f)) => g != f && chain(Some(g)).contains(&f),
                _ => false,
            };
            held(a, b) || held(b, a)
        };
        let mut wires = vec![];
        for l in links {
            let (mut a, mut b) = (l.from, l.to);
            if a == b {
                wires.push(Wire {
                    path: vec![],
                    back: false,
                    flat: false,
                    label: None,
                    instead: [None; 2],
                });
                continue;
            }
            // A line that ends at a frame ends at a point in its first or last rank.
            let r = |a: At, last: bool| match a {
                At::Item(i) => rank[one[i]],
                At::Frame(f) if span[f][0] > span[f][1] => 0,
                At::Frame(f) => span[f][usize::from(last)],
            };
            let within = inside(a, b);
            if !within {
                // A frame that reaches over the rank of the other end, as happens in circles, has no free
                // side. The line leads to a box in it instead.
                let member = |f: usize, own: usize| {
                    let mut all = (0..n).filter(|i| chain(cells[*i].frame).contains(&f));
                    let first = all.clone().next();
                    all.find(|i| rank[one[*i]] != own).or(first).map(At::Item)
                };
                let over = |x: At, y: At| match (x, y) {
                    (At::Frame(f), At::Item(i)) => {
                        let own = rank[one[i]];
                        (span[f][0]..=span[f][1])
                            .contains(&own)
                            .then(|| member(f, own))
                            .flatten()
                    }
                    (At::Frame(f), At::Frame(g)) if span[f][0] <= span[g][1] && span[g][0] <= span[f][1] => {
                        member(f, usize::MAX)
                    }
                    _ => None,
                };
                a = over(a, b).unwrap_or(a);
                b = over(b, a).unwrap_or(b);
            }
            let put = |was: At, now: At| match now {
                At::Item(i) if was != now => Some(i),
                _ => None,
            };
            let instead = [put(l.from, a), put(l.to, b)];
            let (mut ra, mut rb) = (r(a, true), r(b, false));
            if ra > rb && !within {
                // Against the ranks, the line leaves at the other side of a frame.
                (ra, rb) = (r(a, false), r(b, true));
            }
            if within {
                // From a box to a frame around it: to the end that is not in its own rank.
                let far = |f: usize, own: usize| if span[f][0] == own { span[f][1] } else { span[f][0] };
                match (a, b) {
                    (At::Item(_), At::Frame(f)) => rb = far(f, ra),
                    (At::Frame(f), At::Item(_)) => ra = far(f, rb),
                    // Two frames, one in the other: from edge to edge at their beginning.
                    _ => {}
                }
            }
            let end = |s: &mut Self, a: At, rank: usize| match a {
                At::Item(i) => i,
                At::Frame(f) => s.add(Spot {
                    rank,
                    side: [2.0; 2],
                    tall: 0.0,
                    frame: Some(f),
                    real: false,
                }),
            };
            let (va, vb) = (end(&mut s, a, ra), end(&mut s, b, rb));
            let back = ra > rb;
            let (hi, lo, r0, r1) = if back { (vb, va, rb, ra) } else { (va, vb, ra, rb) };
            // Points in between belong to the frames that hold both ends.
            let outer = |a: At| match a {
                At::Item(i) => chain(cells[i].frame),
                At::Frame(f) => chain(frames[f].parent),
            };
            let (ca, cb) = (outer(a), outer(b));
            let common = ca.iter().find(|f| cb.contains(f)).copied();
            let mut path = vec![hi];
            let mut label = None;
            if r0 != r1 {
                let mid = if (r1 - r0).is_multiple_of(2) {
                    (r0 + r1) / 2
                } else {
                    (r0 + r1).div_ceil(2)
                };
                for r in r0 + 1..r1 {
                    let words = l.label.filter(|_| r == mid).map(flip);
                    let v = s.add(Spot {
                        rank: r,
                        side: words.map_or([1.0; 2], |w| [w[0] / 2.0 + 3.0; 2]),
                        tall: words.map_or(0.0, |w| w[1]),
                        frame: common,
                        real: false,
                    });
                    if words.is_some() {
                        label = Some(path.len());
                    }
                    path.push(v);
                }
                path.push(lo);
                if s.spots.len() > MOST_POINTS {
                    return Err("this drawing has too many long lines to be laid out".into());
                }
                for p in path.windows(2) {
                    let bent = [p[0], p[1]].iter().filter(|v| !s.spots[**v].real).count();
                    s.tie(p[0], p[1], [1.0, 2.5, 10.0][bent]);
                }
            } else {
                path.push(lo);
            }
            wires.push(Wire {
                path,
                back,
                flat: r0 == r1,
                label,
                instead,
            });
        }
        // A frame is held open in ranks where nothing of it stands.
        let mut filled: HashSet<(usize, usize)> = HashSet::new();
        for v in &s.spots {
            for f in chain(v.frame) {
                filled.insert((f, v.rank));
            }
        }
        for (f, own) in span.iter_mut().enumerate().take(m) {
            if own[0] > own[1] {
                *own = [0, 0];
            }
            for r in own[0]..=own[1] {
                if !filled.contains(&(f, r)) {
                    s.add(Spot {
                        rank: r,
                        side: [1.0; 2],
                        tall: 0.0,
                        frame: Some(f),
                        real: false,
                    });
                    for g in chain(Some(f)) {
                        filled.insert((g, r));
                    }
                }
            }
        }
        let last = s.spots.iter().map(|v| v.rank).max().unwrap_or(0);
        s.ranks = vec![vec![]; last + 1];
        s.start();
        s.uncross();
        let bounds = s.settle(level);

        // --- places along the ranks ---
        let mut tall = vec![0.0f64; last + 1];
        for v in &s.spots {
            tall[v.rank] = tall[v.rank].max(v.tall);
        }
        // Room for frames that start before a rank or end after it. Titles stand at the top.
        let title = |f: usize| frames[f].title[1];
        let (first, final_) = match way {
            Way::Down => (1.0, 0.0),
            Way::Up => (0.0, 1.0),
            _ => (0.0, 0.0),
        };
        let mut outer = vec![[0.0f64; 2]; m];
        let mut deep: Vec<usize> = (0..m).collect();
        deep.sort_by_key(|f| std::cmp::Reverse(s.chains[*f].len()));
        for f in &deep {
            let own = [gaps.pad + first * title(*f), gaps.pad + final_ * title(*f)];
            for k in 0..2 {
                outer[*f][k] += own[k];
                if let Some(p) = frames[*f].parent.filter(|p| span[*p][k] == span[*f][k]) {
                    outer[p][k] = outer[p][k].max(outer[*f][k]);
                }
            }
        }
        let mut before = vec![0.0f64; last + 2];
        let mut after = vec![0.0f64; last + 2];
        for f in 0..m {
            before[span[f][0]] = before[span[f][0]].max(outer[f][0]);
            after[span[f][1]] = after[span[f][1]].max(outer[f][1]);
        }
        // Straight stretches at both sides of a gap hold arrows and words at the ends of lines.
        let mut stub = vec![[0.0f64; 2]; last + 2];
        let mut steep = vec![0.0f64; last + 2];
        let mut arches = vec![0.0f64; last + 2];
        for (l, w) in links.iter().zip(&wires) {
            if w.path.is_empty() {
                continue;
            }
            let tip = |k: usize| l.tips[k] + 3.0 + l.ends[k].map_or(0.0, |e| flip(e)[1] + 2.0);
            let (hi, lo) = if w.back { (tip(1), tip(0)) } else { (tip(0), tip(1)) };
            let (a, z) = (s.spots[w.path[0]].rank, s.spots[w.path[w.path.len() - 1]].rank);
            if w.flat {
                let words = l.label.map_or(0.0, |w| flip(w)[1] + 6.0);
                arches[a] = arches[a].max(hi.max(lo) + 22.0 + words);
                continue;
            }
            stub[a][0] = stub[a][0].max(hi);
            stub[z][1] = stub[z][1].max(lo);
            for p in w.path.windows(2) {
                let r = s.spots[p[1]].rank;
                steep[r] = steep[r].max((s.pos[p[0]] - s.pos[p[1]]).abs());
            }
        }
        let mut top = vec![0.0f64; last + 1];
        let mut y = before[0] + arches[0];
        for r in 0..=last {
            if r > 0 {
                let curve = (along * 0.5).max((steep[r] * 0.16).min(gaps.along * 1.6));
                let gap = (stub[r - 1][0] + stub[r][1] + curve).max(along);
                y += gap + after[r - 1] + before[r] + arches[r];
            }
            top[r] = y;
            y += tall[r];
        }
        let mut whole = y + after[last];
        let mut frame_boxes: Vec<[f64; 4]> = (0..m)
            .map(|f| {
                let (a, b) = (
                    top[span[f][0]] - outer[f][0],
                    top[span[f][1]] + tall[span[f][1]] + outer[f][1],
                );
                [bounds[f][0], a, bounds[f][1], b]
            })
            .collect();
        if level {
            // Titles are written across; a short frame grows at its end.
            for f in 0..m {
                let lack = frames[f].title[0] + 2.0 * gaps.pad - (frame_boxes[f][3] - frame_boxes[f][1]);
                if lack > 0.0 {
                    let (from, r) = (frame_boxes[f][3], span[f][1]);
                    for v in &mut top[r + 1..] {
                        *v += lack;
                    }
                    whole += lack;
                    let inside = |g: usize| s.chains[f].contains(&g);
                    for g in 0..m {
                        let b = &mut frame_boxes[g];
                        if span[g][0] > r {
                            b[1] += lack;
                        }
                        if span[g][1] > r || inside(g) && b[3] >= from - 0.01 {
                            b[3] += lack;
                        }
                    }
                }
            }
        }

        // --- lines ---
        // Neighbours in a rank are joined straight, without words between them.
        let beside: Vec<bool> = links
            .iter()
            .zip(&wires)
            .map(|(l, w)| {
                let [a, z] = w.path[..] else { return false };
                let order = |v: usize| s.ranks[s.spots[v].rank].iter().position(|x| *x == v);
                w.flat
                    && a < n
                    && z < n
                    && l.label.is_none()
                    && l.ends == [None; 2]
                    && s.spots[a].frame == s.spots[z].frame
                    && order(a).zip(order(z)).is_some_and(|(a, z)| a.abs_diff(z) == 1)
            })
            .collect();
        let middle = |r: usize| top[r] + tall[r] / 2.0;
        let mut ports: Vec<[Vec<(f64, usize, usize)>; 2]> = vec![[vec![], vec![]]; n];
        for (i, w) in wires.iter().enumerate() {
            if w.path.is_empty() || beside[i] {
                continue;
            }
            let (a, z) = (w.path[0], w.path[w.path.len() - 1]);
            let (next, prior) = (w.path[1], w.path[w.path.len() - 2]);
            // Lines within a rank leave upwards.
            if a < n {
                ports[a][usize::from(!w.flat)].push((s.pos[next], i, 0));
            }
            if z < n {
                ports[z][0].push((s.pos[prior], i, 1));
            }
        }
        // Place across of both ends of each line, and of the words beside them.
        let mut port = vec![[(0.0f64, 0.0f64); 2]; links.len()];
        for (v, both) in ports.iter_mut().enumerate() {
            for list in both.iter_mut() {
                list.sort_by(|a, b| a.0.total_cmp(&b.0).then(a.1.cmp(&b.1)));
                let k = list.len() as f64;
                let end = |i: usize, e: usize| {
                    let e = if wires[i].back { 1 - e } else { e };
                    links[i].ends[e].map_or(0.0, |w| flip(w)[0] + 10.0)
                };
                let words: f64 = list.iter().map(|p| end(p.1, p.2)).sum();
                let wide = sizes[v][0].max(slots[v][0]).max(slots[v][1]);
                if words > 0.0 {
                    let rest = (wide - words).max(0.0) / k;
                    let mut x = s.pos[v] - (words + rest * k) / 2.0;
                    for p in list.iter() {
                        let w = end(p.1, p.2);
                        let slot = w + rest;
                        // Words stand on the side the line does not turn to.
                        let right = p.0 < x + slot / 2.0;
                        let at = if w == 0.0 {
                            x + slot / 2.0
                        } else if right {
                            x + rest / 2.0 + 4.0
                        } else {
                            x + slot - rest / 2.0 - 4.0
                        };
                        let words = if right { at + w / 2.0 - 1.0 } else { at - w / 2.0 + 1.0 };
                        // A sign that keeps its size is narrower than the words beside its lines.
                        let k = if cells[v].stiff {
                            (sizes[v][0] * 0.7 / wide).min(1.0)
                        } else {
                            1.0
                        };
                        port[p.1][p.2] = (s.pos[v] + (at - s.pos[v]) * k, words);
                        x += slot;
                    }
                } else {
                    let wide = if cells[v].stiff {
                        sizes[v][0] * 0.72
                    } else {
                        wide * 0.94
                    };
                    let step = (wide / k).min(26.0);
                    for (j, p) in list.iter().enumerate() {
                        let x = s.pos[v] + (j as f64 - (k - 1.0) / 2.0) * step;
                        port[p.1][p.2] = (x, x);
                    }
                }
            }
        }
        let mut routes = vec![];
        for (i, (l, w)) in links.iter().zip(&wires).enumerate() {
            let mut r = Route {
                level,
                instead: w.instead,
                ..Default::default()
            };
            if w.path.is_empty() {
                if let (At::Item(v), true) = (l.from, l.from == l.to) {
                    // Round the side, one behind the other.
                    let k = loops[v].iter().position(|x| *x == i).unwrap_or(0);
                    let mut x = s.pos[v] + s.spots[v].side[0];
                    for o in &loops[v][..k] {
                        x += 16.0 + links[*o].label.map_or(0.0, |w| flip(w)[0] + 4.0);
                    }
                    let edge = s.pos[v] + sizes[v][0] / 2.0;
                    let (y, d) = (middle(s.spots[v].rank), (sizes[v][1] * 0.25).min(14.0));
                    r.stretches = vec![[(edge, y - d), (x + 6.0, y - d)], [(x + 6.0, y + d), (edge, y + d)]];
                    r.label = l.label.map(|w| (x + 16.0 + flip(w)[0] / 2.0, y));
                    r.bow = true;
                }
                routes.push(r);
                continue;
            }
            let (a, z) = (w.path[0], w.path[w.path.len() - 1]);
            let across = |v: usize, k: usize| if v < n { port[i][k].0 } else { s.pos[v] };
            let (xa, xz) = (across(a, 0), across(z, 1));
            // Where a box ends; a line to a frame ends at its edge.
            let frame_end = |v: usize, lower: bool| {
                let f = s.spots[v].frame.unwrap_or(0);
                frame_boxes[f][if lower { 3 } else { 1 }]
            };
            let (ra, rz) = (s.spots[a].rank, s.spots[z].rank);
            if beside[i] {
                let side = |v: usize, o: usize| s.pos[v] + sizes[v][0] / 2.0 * (s.pos[o] - s.pos[v]).signum();
                r.stretches = vec![[(side(a, z), middle(ra)), (side(z, a), middle(ra))]];
                routes.push(r);
                continue;
            }
            if w.flat {
                let head = |v: usize| {
                    if v < n {
                        middle(ra) - sizes[v][1] / 2.0
                    } else {
                        frame_end(v, false)
                    }
                };
                let peak = top[ra] - arches[ra] + 10.0 + l.label.map_or(0.0, |w| flip(w)[1] + 4.0);
                r.stretches = vec![[(xa, head(a)), (xa, peak)], [(xz, peak), (xz, head(z))]];
                r.label = l.label.map(|w| ((xa + xz) / 2.0, peak - 10.0 - flip(w)[1] / 2.0));
                r.bow = true;
                let side = |k: usize, v: usize| {
                    l.ends[k].map(|e| (port[i][k].1, head(v) - 2.0 - l.tips[k] - flip(e)[1] / 2.0))
                };
                r.ends = [side(0, a), side(1, z)];
                routes.push(r);
                continue;
            }
            let count = w.path.len();
            let within = inside(l.from, l.to);
            for (k, v) in w.path.iter().enumerate() {
                let (r0, x) = (s.spots[*v].rank, s.pos[*v]);
                let (y0, y1) = (top[r0], top[r0] + tall[r0]);
                let lead = stub[r0][1];
                let tail = stub[r0][0];
                let own = if k == 0 {
                    let from = if a < n {
                        middle(ra) + sizes[a][1] / 2.0
                    } else {
                        frame_end(a, !within)
                    };
                    let on = y1 + after[r0] + tail;
                    [(xa, from), (xa, if within && a >= n { on } else { on.max(from) })]
                } else if k + 1 == count {
                    let to = if z < n {
                        middle(rz) - sizes[z][1] / 2.0
                    } else {
                        frame_end(z, within)
                    };
                    let on = y0 - before[r0] - arches[r0] - lead;
                    [(xz, if within && z >= n { on } else { on.min(to) }), (xz, to)]
                } else {
                    [(x, y0 - before[r0] - arches[r0] - lead), (x, y1 + after[r0] + tail)]
                };
                // Where nothing stands in a rank there is nothing to go round.
                if k > 0 && k + 1 < count && tall[r0] == 0.0 {
                    continue;
                }
                if w.label == Some(k) {
                    r.broken = Some(r.stretches.len());
                    r.label = Some((x, middle(r0)));
                }
                r.stretches.push(own);
            }
            let count = r.stretches.len();
            let words = |v: usize, k: usize| {
                let e = if w.back { 1 - k } else { k };
                l.ends[e].map(|size| {
                    let half = flip(size)[1] / 2.0 + l.tips[e] + 3.0;
                    let edge = if k == 0 {
                        r.stretches[0][0].1 + half
                    } else {
                        r.stretches[count - 1][1].1 - half
                    };
                    (
                        if v < n {
                            port[i][k].1
                        } else {
                            s.pos[v] + flip(size)[0] / 2.0 + 4.0
                        },
                        edge,
                    )
                })
            };
            r.ends = [words(a, 0), words(z, 1)];
            if w.back {
                r.stretches.reverse();
                r.stretches.iter_mut().for_each(|s| s.swap(0, 1));
                r.ends.swap(0, 1);
                r.broken = r.broken.map(|b| count - 1 - b);
            }
            routes.push(r);
        }

        // --- the final direction ---
        let mut wide = 0.0f64;
        let mut least = f64::MAX;
        for v in s.spots.iter().zip(&s.pos) {
            least = least.min(v.1 - v.0.side[0]);
            wide = wide.max(v.1 + v.0.side[1]);
        }
        for b in &frame_boxes {
            least = least.min(b[0]);
            wide = wide.max(b[2]);
        }
        let turn = |(x, y): (f64, f64)| {
            let x = x - least;
            let y = if way.back() { whole - y } else { y };
            if level {
                (y, x)
            } else {
                (x, y)
            }
        };
        let square = |[l, t, r, b]: [f64; 4]| {
            let (p, q) = (turn((l, t)), turn((r, b)));
            [p.0.min(q.0), p.1.min(q.1), (p.0 - q.0).abs(), (p.1 - q.1).abs()]
        };
        for r in &mut routes {
            r.turn(turn);
        }
        let items = (0..n)
            .map(|i| {
                let (x, y) = (s.pos[i], middle(s.spots[i].rank));
                let [w, h] = [2.0 * s.spots[i].side[0], sizes[i][1]];
                square([x - w / 2.0, y - h / 2.0, x + w / 2.0, y + h / 2.0])
            })
            .collect();
        let size = [wide - least, whole];
        let size = if level { [size[1], size[0]] } else { size };
        Ok(Plan {
            items,
            frames: frame_boxes.into_iter().map(square).collect(),
            links: routes,
            w: size[0],
            h: size[1],
        })
    }
    fn add(&mut self, s: Spot) -> usize {
        self.spots.push(s);
        self.up.push(vec![]);
        self.down.push(vec![]);
        self.spots.len() - 1
    }
    fn tie(&mut self, a: usize, b: usize, pull: f64) {
        self.down[a].push((b, pull));
        self.up[b].push((a, pull));
    }

    /// The first order: along the lines, from the boxes that were written first.
    fn start(&mut self) {
        let mut seen = vec![false; self.spots.len()];
        let mut roots: Vec<usize> = (0..self.spots.len()).collect();
        roots.sort_by_key(|v| (self.spots[*v].rank, *v));
        for r in roots {
            let mut stack = vec![r];
            while let Some(v) = stack.pop() {
                if std::mem::replace(&mut seen[v], true) {
                    continue;
                }
                self.ranks[self.spots[v].rank].push(v);
                stack.extend(self.down[v].iter().rev().map(|n| n.0).filter(|n| !seen[*n]));
            }
        }
        self.number();
        let keep = self.places();
        self.sort_all(&keep);
    }
    fn number(&mut self) {
        self.pos.resize(self.spots.len(), 0.0);
        for r in &self.ranks {
            for (i, v) in r.iter().enumerate() {
                self.pos[*v] = i as f64;
            }
        }
    }
    fn places(&self) -> Vec<f64> {
        self.pos.clone()
    }
    /// One number for each frame, so that frames keep their order in every rank.
    fn frame_keys(&self, key: &[f64]) -> Vec<f64> {
        let mut sum = vec![(0.0, 0.0); self.frames.len()];
        for (v, s) in self.spots.iter().enumerate() {
            for f in s.frame.map_or(&[][..], |f| &self.chains[f]) {
                sum[*f].0 += key[v];
                sum[*f].1 += 1.0;
            }
        }
        sum.iter().map(|s| if s.1 > 0.0 { s.0 / s.1 } else { 0.0 }).collect()
    }
    fn sort_all(&mut self, key: &[f64]) {
        let frames = self.frame_keys(key);
        for r in 0..self.ranks.len() {
            self.sort(r, key, &frames);
        }
    }
    /// Orders a rank by a key. What stands in a frame stays together.
    fn sort(&mut self, r: usize, key: &[f64], frames: &[f64]) {
        let mut list = std::mem::take(&mut self.ranks[r]);
        if self.frames.is_empty() {
            list.sort_by(|a, b| key[*a].total_cmp(&key[*b]));
        } else {
            // A path of keys from the outermost frame inwards; equal beginnings mean the same frame.
            let path = |v: usize| {
                let mut p: Vec<(f64, usize)> = self.spots[v]
                    .frame
                    .map_or(&[][..], |f| &self.chains[f])
                    .iter()
                    .rev()
                    .map(|f| (frames[*f], *f + 1))
                    .collect();
                p.push((key[v], 0));
                p
            };
            let mut with: Vec<(Vec<(f64, usize)>, usize)> = list.iter().map(|v| (path(*v), *v)).collect();
            with.sort_by(|a, b| {
                for (x, y) in a.0.iter().zip(&b.0) {
                    let o = x.0.total_cmp(&y.0).then(x.1.cmp(&y.1));
                    if o.is_ne() {
                        return o;
                    }
                }
                a.0.len().cmp(&b.0.len())
            });
            list = with.into_iter().map(|w| w.1).collect();
        }
        for (i, v) in list.iter().enumerate() {
            self.pos[*v] = i as f64;
        }
        self.ranks[r] = list;
    }
    fn crossings(&self) -> usize {
        let mut all = 0;
        for r in &self.ranks {
            let mut ends: Vec<usize> = vec![];
            for v in r {
                let mut own: Vec<usize> = self.down[*v].iter().map(|n| self.pos[n.0] as usize).collect();
                own.sort_unstable();
                ends.extend(own);
            }
            // Pairs in the wrong order, counted with a tree of sums.
            let n = ends.iter().max().map_or(0, |m| m + 1);
            let mut tree = vec![0usize; n + 1];
            for (seen, e) in ends.iter().enumerate() {
                let (mut i, mut less) = (e + 1, 0);
                while i > 0 {
                    less += tree[i];
                    i &= i - 1;
                }
                all += seen - less;
                i = e + 1;
                while i <= n {
                    tree[i] += 1;
                    i += i.isolate_lowest_one();
                }
            }
        }
        all
    }
    /// Place of a neighbour. One in a frame of its own counts as the frame, on the side that is nearer to
    /// where the line goes on, so that lines leave frames without going round them.
    fn seen(&self, v: usize, near: usize, far: &[(usize, f64)], frames: &[f64]) -> f64 {
        let around = |u: usize| {
            let own = self.spots[v].frame.map_or(&[][..], |f| &self.chains[f]);
            let other = self.spots[u].frame.map_or(&[][..], |f| &self.chains[f]);
            other.iter().rev().find(|f| !own.contains(f)).copied()
        };
        let Some(f) = around(near) else {
            return self.pos[near];
        };
        let to = far.first().map(|o| around(o.0).map_or(self.pos[o.0], |g| frames[g]));
        frames[f] + to.map_or(0.0, |t| 0.01 * (t - frames[f]).signum())
    }
    fn uncross(&mut self) {
        let mut best = (self.crossings(), self.ranks.clone());
        let small = self.spots.len() <= 1500;
        let rounds = if small { 24 } else { 8 };
        let mut stale = 0;
        for round in 0..rounds {
            if best.0 == 0 || stale > 6 {
                break;
            }
            let mut key = self.places();
            let down = round % 2 == 0;
            let last = self.ranks.len();
            let order: Vec<usize> = if down {
                (0..last).collect()
            } else {
                (0..last).rev().collect()
            };
            let held = self.frame_keys(&key);
            let mut ideal = |s: &Self, v: usize| {
                let (near, far) = if down {
                    (&s.up[v], &s.down[v])
                } else {
                    (&s.down[v], &s.up[v])
                };
                if !near.is_empty() {
                    let sum: f64 = near.iter().map(|n| s.seen(v, n.0, far, &held)).sum();
                    key[v] = sum / near.len() as f64;
                }
                key[v]
            };
            if self.frames.is_empty() {
                let none = vec![];
                for r in order {
                    let list = self.ranks[r].clone();
                    let mut own = self.places();
                    for v in list {
                        own[v] = ideal(self, v);
                    }
                    self.sort(r, &own, &none);
                }
            } else {
                let all: Vec<f64> = (0..self.spots.len()).map(|v| ideal(self, v)).collect();
                let frames = self.frame_keys(&all);
                for r in order {
                    let list = self.ranks[r].clone();
                    let mut own = self.places();
                    for v in list {
                        own[v] = ideal(self, v);
                    }
                    self.sort(r, &own, &frames);
                }
            }
            if small {
                self.swap();
            }
            let c = self.crossings();
            if c < best.0 {
                best = (c, self.ranks.clone());
                stale = 0;
            } else {
                stale += 1;
            }
        }
        self.ranks = best.1;
        self.number();
    }
    /// Changes neighbours where that takes crossings away.
    fn swap(&mut self) {
        let cost = |s: &Self, a: usize, b: usize| {
            let mut n = 0i64;
            for list in [&s.up, &s.down] {
                for x in &list[a] {
                    for y in &list[b] {
                        n += i64::from(s.pos[x.0] > s.pos[y.0]) - i64::from(s.pos[x.0] < s.pos[y.0]);
                    }
                }
            }
            n
        };
        for _ in 0..4 {
            let mut any = false;
            for r in 0..self.ranks.len() {
                for i in 1..self.ranks[r].len() {
                    let (a, b) = (self.ranks[r][i - 1], self.ranks[r][i]);
                    if self.spots[a].frame != self.spots[b].frame || self.up[a].len() * self.up[b].len() > 10_000 {
                        continue;
                    }
                    if cost(self, a, b) > 0 {
                        self.ranks[r].swap(i - 1, i);
                        (self.pos[a], self.pos[b]) = (i as f64, i as f64 - 1.0);
                        any = true;
                    }
                }
            }
            if !any {
                break;
            }
        }
    }

    /// Distance between the middles of two neighbours, without frames.
    fn apart(&self, a: usize, b: usize) -> f64 {
        let (x, y) = (&self.spots[a], &self.spots[b]);
        let gap = match (x.real, y.real) {
            (true, true) => self.gaps.across,
            (false, false) => self.gaps.across * 0.45,
            _ => self.gaps.across * 0.6,
        };
        x.side[1] + gap + y.side[0]
    }
    /// Chooses places across. Gives both sides of every frame.
    fn settle(&mut self, level: bool) -> Vec<[f64; 2]> {
        let n = self.spots.len();
        let m = self.frames.len();
        // Room at both sides inside a frame; its title needs room above, which is a side when turned.
        let pads: Vec<[f64; 2]> = self
            .frames
            .iter()
            .map(|f| [self.gaps.pad + if level { f.title[1] } else { 0.0 }, self.gaps.pad])
            .collect();
        // Distances that must be kept: from, to, how far. Behind the spots come both sides of each frame.
        let mut rules: HashMap<(usize, usize), f64> = HashMap::new();
        let mut near: Vec<Vec<f64>> = vec![];
        for r in &self.ranks {
            let mut gaps = vec![];
            for (i, v) in r.iter().enumerate() {
                let own: Vec<usize> = self.spots[*v].frame.map_or(vec![], |f| {
                    let mut c = self.chains[f].clone();
                    c.reverse();
                    c
                });
                let prior = i.checked_sub(1).map(|i| r[i]);
                let before: Vec<usize> = prior.and_then(|p| self.spots[p].frame).map_or(vec![], |f| {
                    let mut c = self.chains[f].clone();
                    c.reverse();
                    c
                });
                let common = own.iter().zip(&before).take_while(|(a, b)| a == b).count();
                let mut total = 0.0;
                // From the last spot out of its frames, then into those of this one.
                let mut at = prior.map(|p| (p, self.spots[p].side[1]));
                let mut put = |at: &mut Option<(usize, f64)>, to: usize, room: f64| {
                    if let Some((from, side)) = *at {
                        let d = side + room;
                        let e = rules.entry((from, to)).or_insert(d);
                        *e = e.max(d);
                        total += d;
                    }
                    *at = Some((to, 0.0));
                };
                for f in before[common..].iter().rev() {
                    put(&mut at, n + 2 * f + 1, pads[*f][1]);
                }
                let mut gap = prior.map_or(0.0, |p| {
                    self.apart(p, *v) - self.spots[p].side[1] - self.spots[*v].side[0]
                });
                for f in &own[common..] {
                    put(&mut at, n + 2 * f, gap);
                    gap = pads[*f][0];
                }
                put(&mut at, *v, gap + self.spots[*v].side[0]);
                if i > 0 {
                    gaps.push(total);
                }
            }
            // Frames that end with the rank.
            if let Some(v) = r.last() {
                let mut at = (*v, self.spots[*v].side[1]);
                for f in self.spots[*v].frame.map_or(&[][..], |f| &self.chains[f]) {
                    let to = n + 2 * f + 1;
                    let e = rules.entry((at.0, to)).or_insert(0.0);
                    *e = e.max(at.1 + pads[*f][1]);
                    at = (to, 0.0);
                }
            }
            near.push(gaps);
        }
        for f in 0..m {
            let wide = if level { 0.0 } else { self.frames[f].title[0] };
            rules.insert((n + 2 * f, n + 2 * f + 1), wide + 2.0 * self.gaps.pad);
        }

        // Start with every rank centred, then pull boxes over their neighbours, rank by rank.
        for (r, list) in self.ranks.iter().enumerate() {
            let mut x = -near[r].iter().sum::<f64>() / 2.0;
            for (i, v) in list.iter().enumerate() {
                self.pos[*v] = x;
                x += near[r].get(i).copied().unwrap_or(0.0);
            }
        }
        let rounds = if n > 3000 { 12 } else { 40 };
        let last = self.ranks.len();
        for round in 0..rounds {
            let order: Vec<usize> = if round % 2 == 0 {
                (0..last).collect()
            } else {
                (0..last).rev().collect()
            };
            // First only one side counts, so that the shape forms; then both.
            let both = round >= 4;
            for r in order {
                let mut want = vec![];
                for v in &self.ranks[r] {
                    let (mut sum, mut all) = (0.0, 0.0);
                    let mut take = |list: &[(usize, f64)]| {
                        for (o, k) in list {
                            sum += self.pos[*o] * k;
                            all += k;
                        }
                    };
                    if both || round % 2 == 0 {
                        take(&self.up[*v]);
                    }
                    if both || round % 2 == 1 {
                        take(&self.down[*v]);
                    }
                    want.push(if all > 0.0 {
                        (sum / all, all)
                    } else {
                        (self.pos[*v], 0.05)
                    });
                }
                for (v, x) in self.ranks[r].iter().zip(spread(&want, &near[r])) {
                    self.pos[*v] = x;
                }
            }
        }
        if m == 0 {
            return vec![];
        }
        self.framed(rules)
    }
    /// Moves everything until frames have straight sides and nothing foreign stands in them.
    fn framed(&mut self, rules: HashMap<(usize, usize), f64>) -> Vec<[f64; 2]> {
        let n = self.spots.len();
        let m = self.frames.len();
        let all = n + 2 * m;
        let mut rules: Vec<(usize, usize, f64)> = rules.into_iter().map(|((a, b), d)| (a, b, d)).collect();
        rules.sort_by_key(|r| (r.0, r.1));
        let mut x = self.pos.clone();
        x.resize(all, 0.0);
        for f in 0..m {
            let (mut lo, mut hi) = (f64::MAX, f64::MIN);
            for (v, s) in self.spots.iter().enumerate() {
                if s.frame.is_some_and(|g| self.chains[g].contains(&f)) {
                    lo = lo.min(x[v] - s.side[0]);
                    hi = hi.max(x[v] + s.side[1]);
                }
            }
            if lo > hi {
                (lo, hi) = (0.0, 0.0);
            }
            (x[n + 2 * f], x[n + 2 * f + 1]) = (lo - self.gaps.pad, hi + self.gaps.pad);
        }
        // The nearest places that keep all distances, found by correcting one after the other.
        let mut force = vec![0.0f64; rules.len()];
        for _ in 0..120 {
            let mut worst = 0.0f64;
            for (k, (a, b, d)) in rules.iter().enumerate() {
                let lack = d - (x[*b] - x[*a]);
                let step = (lack / 2.0).max(-force[k]);
                force[k] += step;
                x[*a] -= step;
                x[*b] += step;
                worst = worst.max(lack);
            }
            if worst < 0.05 {
                break;
            }
        }
        // What is left is corrected for good, from one side to the other.
        let mut after: Vec<Vec<(usize, f64)>> = vec![vec![]; all];
        let mut prior: Vec<Vec<(usize, f64)>> = vec![vec![]; all];
        let mut open = vec![0usize; all];
        for (a, b, d) in &rules {
            after[*a].push((*b, *d));
            prior[*b].push((*a, *d));
            open[*b] += 1;
        }
        let mut order: Vec<usize> = (0..all).filter(|v| open[*v] == 0).collect();
        let mut i = 0;
        while i < order.len() {
            let v = order[i];
            i += 1;
            for (o, d) in &after[v] {
                x[*o] = x[*o].max(x[v] + d);
                open[*o] -= 1;
                if open[*o] == 0 {
                    order.push(*o);
                }
            }
        }
        // Then each moves towards its neighbours as far as there is room.
        for round in 0..16 {
            let step = |v: usize, x: &mut Vec<f64>| {
                let lo = prior[v].iter().map(|(o, d)| x[*o] + d).fold(f64::MIN, f64::max);
                let hi = after[v].iter().map(|(o, d)| x[*o] - d).fold(f64::MAX, f64::min);
                let want = if v < n {
                    let list = || self.up[v].iter().chain(&self.down[v]);
                    let all: f64 = list().map(|o| o.1).sum();
                    if all == 0.0 {
                        // Loose boxes stay where the middle of their room is.
                        x[v]
                    } else {
                        list().map(|o| x[o.0] * o.1).sum::<f64>() / all
                    }
                } else if (v - n).is_multiple_of(2) {
                    hi
                } else {
                    lo
                };
                if lo <= hi {
                    x[v] = want.clamp(lo, hi);
                }
            };
            if round % 2 == 0 {
                order.iter().for_each(|v| step(*v, &mut x));
            } else {
                order.iter().rev().for_each(|v| step(*v, &mut x));
            }
        }
        self.pos = x[..n].to_vec();
        (0..m).map(|f| [x[n + 2 * f], x[n + 2 * f + 1]]).collect()
    }
}

/// Places next to each other with at least the given distances, as near as can be to what each one wants.
/// Neighbours that are in each other's way share the middle of their wishes.
fn spread(want: &[(f64, f64)], gaps: &[f64]) -> Vec<f64> {
    let mut start = 0.0;
    // Sum of wishes, weight, and how many stand together.
    let mut heaps: Vec<(f64, f64, usize)> = vec![];
    let mut before = vec![];
    for (i, (x, w)) in want.iter().enumerate() {
        if i > 0 {
            start += gaps[i - 1];
        }
        before.push(start);
        heaps.push(((x - start) * w, *w, 1));
        while heaps.len() > 1 {
            let (a, b) = (heaps[heaps.len() - 2], heaps[heaps.len() - 1]);
            if a.0 / a.1 <= b.0 / b.1 {
                break;
            }
            heaps.pop();
            if let Some(l) = heaps.last_mut() {
                *l = (a.0 + b.0, a.1 + b.1, a.2 + b.2);
            }
        }
    }
    let mut out = vec![];
    for (sum, w, k) in heaps {
        for _ in 0..k {
            out.push(sum / w + before[out.len()]);
        }
    }
    out
}

/// A rank for every node, with as few long lines as simple moves can reach.
fn ranked(n: usize, arcs: &[(usize, usize, usize)]) -> Vec<usize> {
    let mut out: Vec<Vec<usize>> = vec![vec![]; n];
    let mut into = vec![0usize; n];
    for (i, a) in arcs.iter().enumerate() {
        out[a.0].push(i);
        into[a.1] += 1;
    }
    // Lines that lead back to a node on the way are turned round.
    let mut state = vec![0u8; n];
    let mut turned = vec![false; arcs.len()];
    let mut roots: Vec<usize> = (0..n).filter(|v| into[*v] == 0).collect();
    roots.extend((0..n).filter(|v| into[*v] > 0));
    for r in roots {
        if state[r] != 0 {
            continue;
        }
        state[r] = 1;
        let mut stack = vec![(r, 0usize)];
        while let Some((v, k)) = stack.last_mut() {
            let v = *v;
            if let Some(a) = out[v].get(*k) {
                *k += 1;
                let to = arcs[*a].1;
                match state[to] {
                    0 => {
                        state[to] = 1;
                        stack.push((to, 0));
                    }
                    1 => turned[*a] = true,
                    _ => {}
                }
            } else {
                state[v] = 2;
                stack.pop();
            }
        }
    }
    let arcs: Vec<(usize, usize, usize)> = arcs
        .iter()
        .zip(&turned)
        .map(|(a, t)| if *t { (a.1, a.0, a.2) } else { *a })
        .collect();
    let (mut next, mut prior) = (vec![vec![]; n], vec![vec![]; n]);
    let mut open = vec![0usize; n];
    for a in &arcs {
        next[a.0].push((a.1, a.2));
        prior[a.1].push((a.0, a.2));
        open[a.1] += 1;
    }
    let mut order: Vec<usize> = (0..n).filter(|v| open[*v] == 0).collect();
    let mut rank = vec![0usize; n];
    let mut i = 0;
    while i < order.len() {
        let v = order[i];
        i += 1;
        for (o, d) in &next[v] {
            rank[*o] = rank[*o].max(rank[v] + d);
            open[*o] -= 1;
            if open[*o] == 0 {
                order.push(*o);
            }
        }
    }
    for _ in 0..6 {
        let mut any = false;
        for v in order.iter().rev() {
            let hi = next[*v].iter().map(|(o, d)| rank[*o].saturating_sub(*d)).min();
            let lo = prior[*v].iter().map(|(o, d)| rank[*o] + d).max();
            let real = |l: &[(usize, usize)]| l.iter().filter(|a| a.1 > 0).count();
            let to = match (lo, hi) {
                (_, Some(hi)) if real(&next[*v]) > real(&prior[*v]) => hi,
                (Some(lo), _) => lo.min(rank[*v].max(lo)),
                (None, Some(hi)) => hi,
                (None, None) => rank[*v],
            };
            if to != rank[*v] {
                rank[*v] = to;
                any = true;
            }
        }
        if !any {
            break;
        }
    }
    let least = rank.iter().min().copied().unwrap_or(0);
    rank.iter().map(|r| r - least).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    const GAPS: Gaps = Gaps {
        across: 30.0,
        along: 38.0,
        pad: 11.0,
    };
    fn dice(seed: &mut u64) -> usize {
        *seed ^= *seed << 13;
        *seed ^= *seed >> 7;
        *seed ^= *seed << 17;
        (*seed >> 8) as usize
    }
    fn apart(a: [f64; 4], b: [f64; 4]) -> bool {
        let e = 0.01;
        a[0] + a[2] <= b[0] + e || b[0] + b[2] <= a[0] + e || a[1] + a[3] <= b[1] + e || b[1] + b[3] <= a[1] + e
    }
    fn holds(a: [f64; 4], b: [f64; 4]) -> bool {
        let e = 0.01;
        a[0] <= b[0] + e && a[1] <= b[1] + e && a[0] + a[2] >= b[0] + b[2] - e && a[1] + a[3] >= b[1] + b[3] - e
    }
    /// Boxes, frames and words never lie on each other, and straight stretches of lines pass boxes.
    fn sound(items: &[Item], links: &[Link], frames: &[Frame], way: Way) -> Plan {
        let p = plan(items, links, frames, way, GAPS).unwrap();
        let whole = [0.0, 0.0, p.w, p.h];
        let up = |mut f: Option<usize>| {
            let mut v = vec![];
            while let Some(i) = f {
                v.push(i);
                f = frames[i].parent;
            }
            v
        };
        for (i, a) in p.items.iter().enumerate() {
            assert!(holds(whole, *a), "{way:?}: box {i} {a:?} is outside of {whole:?}");
            assert!(a[2] >= items[i].w - 0.01 && a[3] >= items[i].h - 0.01);
            for (j, b) in p.items.iter().enumerate().skip(i + 1) {
                assert!(apart(*a, *b), "{way:?}: boxes {i} {a:?} and {j} {b:?}");
            }
            let own = up(items[i].frame);
            for (f, b) in p.frames.iter().enumerate() {
                if own.contains(&f) {
                    assert!(holds(*b, *a), "{way:?}: frame {f} {b:?} does not hold {i} {a:?}");
                } else {
                    assert!(apart(*a, *b), "{way:?}: frame {f} {b:?} and box {i} {a:?}");
                }
            }
        }
        for f in 0..frames.len() {
            for g in 0..f {
                let (a, b) = (p.frames[f], p.frames[g]);
                if !up(Some(f)).contains(&g) && !up(Some(g)).contains(&f) {
                    assert!(apart(a, b), "{way:?}: frames {f} {a:?} and {g} {b:?}");
                }
            }
        }
        for (k, (l, r)) in links.iter().zip(&p.links).enumerate() {
            assert!(!r.stretches.is_empty(), "line {k} is missing");
            for [a, b] in &r.stretches {
                let line = [a.0.min(b.0), a.1.min(b.1), (a.0 - b.0).abs(), (a.1 - b.1).abs()];
                for (i, b) in p.items.iter().enumerate() {
                    if l.from != At::Item(i) && l.to != At::Item(i) && !r.instead.contains(&Some(i)) {
                        assert!(apart(line, *b), "{way:?}: line {k} {line:?} and box {i} {b:?}");
                    }
                }
            }
            if let (Some(w), Some((x, y))) = (l.label, r.label) {
                let own = [x - w[0] / 2.0, y - w[1] / 2.0, w[0], w[1]];
                for (i, b) in p.items.iter().enumerate() {
                    assert!(apart(own, *b), "{way:?}: words {k} {own:?} and box {i} {b:?}");
                }
            }
        }
        p
    }
    #[test]
    fn boxes_lines_and_frames_keep_apart_in_random_drawings() {
        let ways = [Way::Down, Way::Up, Way::Right, Way::Left];
        for seed in 1..300u64 {
            let mut s = seed.wrapping_mul(0x9E37_79B9_7F4A_7C15) | 1;
            let m = if seed.is_multiple_of(3) { 0 } else { dice(&mut s) % 5 };
            let frames: Vec<Frame> = (0..m)
                .map(|f| Frame {
                    parent: (f > 0 && dice(&mut s).is_multiple_of(2)).then(|| dice(&mut s) % f.max(1)),
                    title: [(dice(&mut s) % 90) as f64, 12.0],
                    way: (dice(&mut s).is_multiple_of(3)).then(|| ways[dice(&mut s) % 4]),
                })
                .collect();
            let n = 2 + dice(&mut s) % 22;
            let items: Vec<Item> = (0..n)
                .map(|i| Item {
                    w: 20.0 + (dice(&mut s) % 90) as f64,
                    h: 15.0 + (dice(&mut s) % 60) as f64,
                    // Every frame holds something.
                    frame: if i < m {
                        Some(i)
                    } else {
                        (m > 0 && dice(&mut s).is_multiple_of(2)).then(|| dice(&mut s) % m)
                    },
                    same: None,
                    stiff: dice(&mut s).is_multiple_of(5),
                })
                .collect();
            let links: Vec<Link> = (0..dice(&mut s) % 40)
                .map(|_| {
                    let mut l = Link::new(At::Item(dice(&mut s) % n), At::Item(dice(&mut s) % n));
                    if dice(&mut s).is_multiple_of(3) {
                        l.label = Some([10.0 + (dice(&mut s) % 70) as f64, 11.0]);
                    }
                    if dice(&mut s).is_multiple_of(4) {
                        l.ends = [Some([12.0, 9.0]), Some([22.0, 9.0])];
                    }
                    if m > 0 && dice(&mut s).is_multiple_of(6) {
                        l.to = At::Frame(dice(&mut s) % m);
                    }
                    l.span = 1 + dice(&mut s) % 3;
                    l
                })
                .collect();
            sound(&items, &links, &frames, ways[seed as usize % 4]);
        }
    }
    #[test]
    fn parents_stand_over_the_middle_of_their_children() {
        let items = vec![
            Item {
                w: 40.0,
                h: 20.0,
                ..Default::default()
            };
            4
        ];
        let links: Vec<Link> = (1..4).map(|i| Link::new(At::Item(0), At::Item(i))).collect();
        let p = sound(&items, &links, &[], Way::Down);
        let middle = |i: usize| p.items[i][0] + 20.0;
        assert!((middle(0) - middle(2)).abs() < 0.5, "{:?}", p.items);
        assert!(p.items[1][1] > p.items[0][1] + 20.0);
    }
    #[test]
    fn a_long_chain_and_a_dense_graph_end_in_time() {
        let one = Item {
            w: 40.0,
            h: 20.0,
            ..Default::default()
        };
        let chain: Vec<Link> = (1..400).map(|i| Link::new(At::Item(i - 1), At::Item(i))).collect();
        sound(&vec![one.clone(); 400], &chain, &[], Way::Down);
        let mut dense = vec![];
        for i in 0..40 {
            for j in 0..40 {
                dense.push(Link::new(At::Item(i), At::Item(j)));
            }
        }
        let t = std::time::Instant::now();
        let _ = plan(&vec![one; 40], &dense, &[], Way::Right, GAPS);
        assert!(t.elapsed().as_secs() < 60);
    }
}
