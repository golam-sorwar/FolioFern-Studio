//! State diagrams in the Mermaid grammar.
use super::{
    class::tie,
    flow::way,
    graph::{Edge, Graph, Look, Node, Set, Shape},
    layers::At,
    mermaid::{label, look, Line, Script},
};
use crate::markdown::board::{trouble, Made};
use std::collections::HashMap;

#[derive(Default)]
struct States {
    g: Graph,
    ids: HashMap<String, At>,
    /// Beginning and end of each state that holds others.
    ends: HashMap<(Option<usize>, bool), usize>,
    looks: HashMap<String, Look>,
    worn: Vec<(At, String)>,
    /// Lines of a description.
    said: HashMap<usize, Vec<String>>,
}
impl States {
    fn push(&mut self, n: Node) -> usize {
        self.g.nodes.push(n);
        self.g.nodes.len() - 1
    }
    fn at(&mut self, t: &str, frame: Option<usize>, first: bool, l: &Line) -> Made<At> {
        let t = t.trim();
        if t == "[*]" {
            if let Some(i) = self.ends.get(&(frame, first)) {
                return Ok(At::Item(*i));
            }
            let i = self.push(Node {
                shape: if first { Shape::Start } else { Shape::End },
                frame,
                ..Default::default()
            });
            self.ends.insert((frame, first), i);
            return Ok(At::Item(i));
        }
        let (id, class) = t
            .split_once(":::")
            .map_or((t, None), |(a, b)| (a.trim(), Some(b.trim())));
        if id.is_empty() || id.contains(char::is_whitespace) || id.contains(['{', '}', '[', ']', '"']) {
            return l.bad(format!("“{id}” is no name of a state"));
        }
        let a = match self.ids.get(id) {
            Some(a) => *a,
            None => {
                let i = self.push(Node {
                    label: id.to_owned(),
                    shape: Shape::Round,
                    frame,
                    ..Default::default()
                });
                self.ids.insert(id.to_owned(), At::Item(i));
                At::Item(i)
            }
        };
        if let Some(c) = class {
            self.worn.push((a, c.to_owned()));
        }
        Ok(a)
    }
    fn look(&mut self, a: At) -> &mut Look {
        match a {
            At::Item(i) => &mut self.g.nodes[i].look,
            At::Frame(f) => &mut self.g.sets[f].look,
        }
    }
}
/// A state that is open: its frame, the part of it that is filled, and how many parts it has.
struct Open {
    frame: usize,
    part: Option<usize>,
}

pub fn read(s: &Script) -> Made<Graph> {
    let mut x = States::default();
    x.g.title = s.title.clone();
    let mut open: Vec<Open> = vec![];
    // A note whose lines follow.
    let mut note: Option<(At, Vec<String>)> = None;
    let mut top: Option<usize> = None;
    for l in &s.lines {
        let t = l.text.as_str();
        if let Some((to, lines)) = &mut note {
            if t == "end note" {
                let (to, words) = (*to, lines.join("\n"));
                note = None;
                add_note(&mut x, to, &words);
            } else {
                lines.push(t.to_owned());
            }
            continue;
        }
        let frame = open.last().map_or(top, |o| o.part.or(Some(o.frame)));
        let (word, rest) = l.word();
        match word {
            "}" => {
                if open.pop().is_none() {
                    return l.bad("“}” without a beginning");
                }
                continue;
            }
            "--" => {
                // Parts that run at the same time stand side by side.
                let whole = open.last().map(|o| o.frame);
                let part = |x: &mut States| {
                    x.g.sets.push(Set {
                        parent: whole,
                        round: true,
                        look: Look {
                            dashed: Some(true),
                            ..Default::default()
                        },
                        ..Default::default()
                    });
                    x.g.sets.len() - 1
                };
                let first = open.last().map_or(top.is_none(), |o| o.part.is_none());
                if first {
                    let p = part(&mut x);
                    for n in x.g.nodes.iter_mut().filter(|n| n.frame == whole) {
                        n.frame = Some(p);
                    }
                    for (i, f) in x.g.sets.iter_mut().enumerate() {
                        if f.parent == whole && i != p && Some(i) != whole {
                            f.parent = Some(p);
                        }
                    }
                }
                // Beginnings and ends belong to the part before.
                x.ends.retain(|k, _| k.0 != whole);
                let p = part(&mut x);
                match open.last_mut() {
                    Some(o) => o.part = Some(p),
                    None => top = Some(p),
                }
                continue;
            }
            "direction" => {
                let Some(w) = way(rest) else {
                    return l.bad("a direction is TB, BT, LR or RL");
                };
                match open.last() {
                    Some(o) => x.g.sets[o.frame].way = Some(w),
                    None => x.g.way = w,
                }
                continue;
            }
            "hide" | "scale" => continue,
            "classDef" => {
                let (names, css) = rest.split_once(char::is_whitespace).unwrap_or((rest, ""));
                for n in names.split(',') {
                    x.looks.insert(n.to_owned(), look(css).0);
                }
                continue;
            }
            "class" | "style" => {
                let (names, what) = rest.split_once(char::is_whitespace).unwrap_or((rest, ""));
                for n in names.split(',') {
                    let a = x.at(n, frame, true, l)?;
                    if word == "class" {
                        x.worn.push((a, what.trim().to_owned()));
                    } else {
                        x.look(a).over(&look(what).0);
                    }
                }
                continue;
            }
            "note" => {
                let r = ["left of", "right of"].iter().find_map(|k| rest.strip_prefix(k));
                let Some(r) = r else {
                    return l.bad("a note stands “left of” or “right of” a state");
                };
                let (id, words) = r.split_once(':').map_or((r, None), |(a, b)| (a, Some(b)));
                let to = x.at(id, frame, true, l)?;
                match words {
                    Some(w) => add_note(&mut x, to, w),
                    None => note = Some((to, vec![])),
                }
                continue;
            }
            "state" => {
                let (head, opens) = match rest.strip_suffix('{') {
                    Some(h) => (h.trim(), true),
                    None => (rest, false),
                };
                let (head, kind) = match head.split_once("<<") {
                    Some((h, k)) => (h.trim(), k.trim_end_matches(">>").trim()),
                    None => (head, ""),
                };
                let (id, words) = match head.strip_prefix('"') {
                    Some(h) => match h.split_once('"') {
                        Some((w, r)) => match r.trim().strip_prefix("as ") {
                            Some(id) => (id.trim(), Some(label(w))),
                            None => return l.bad("a state with words needs a name: state \"Words\" as name"),
                        },
                        None => return l.bad("a quotation mark is missing"),
                    },
                    None => match head.split_once(" as ") {
                        Some((w, id)) => (id.trim(), Some(label(w))),
                        None => (head, None),
                    },
                };
                if opens {
                    if open.len() > 30 {
                        return l.bad("states stand in each other more than 30 times");
                    }
                    let f = x.g.sets.len();
                    let name = id.split(":::").next().unwrap_or(id).trim();
                    let mut set = Set {
                        label: words.unwrap_or_else(|| name.to_owned()),
                        parent: frame,
                        round: true,
                        ..Default::default()
                    };
                    match x.ids.get(name).copied() {
                        Some(At::Frame(_)) => return l.bad(format!("the state “{name}” is written twice")),
                        Some(At::Item(i)) => {
                            // Lines written before lead to the frame from now on.
                            if x.g.nodes[i].label != name {
                                set.label = x.g.nodes[i].label.clone();
                            }
                            set.parent = x.g.nodes[i].frame.or(frame);
                            for e in &mut x.g.edges {
                                for a in [&mut e.from, &mut e.to] {
                                    if *a == At::Item(i) {
                                        *a = At::Frame(f);
                                    }
                                }
                            }
                            x.g.nodes[i].label = GONE.into();
                        }
                        None => {}
                    }
                    x.g.sets.push(set);
                    x.ids.insert(name.to_owned(), At::Frame(f));
                    if let Some((_, c)) = id.split_once(":::") {
                        x.worn.push((At::Frame(f), c.trim().to_owned()));
                    }
                    open.push(Open { frame: f, part: None });
                    continue;
                }
                let a = x.at(id, frame, true, l)?;
                if let At::Item(i) = a {
                    if let Some(w) = words {
                        x.g.nodes[i].label = w;
                    }
                    x.g.nodes[i].shape = match kind {
                        "" => x.g.nodes[i].shape,
                        "fork" | "join" => Shape::Bar,
                        "choice" => Shape::Diamond,
                        k => return l.bad(format!("states of the kind “{k}” are not supported")),
                    };
                    if !kind.is_empty() {
                        x.g.nodes[i].label.clear();
                    }
                }
                continue;
            }
            _ => {}
        }
        if let Some((a, b)) = t.split_once("-->") {
            let (b, words) = match b.find(':').filter(|i| !b[*i..].starts_with(":::")) {
                Some(i) => (&b[..i], label(&b[i + 1..])),
                None => (b, String::new()),
            };
            let (from, to) = (x.at(a, frame, true, l)?, x.at(b, frame, false, l)?);
            x.g.edges.push(Edge {
                label: words,
                ..Edge::new(from, to)
            });
        } else if let Some((id, words)) = t.split_once(':').filter(|p| !p.1.starts_with(':')) {
            match x.at(id, frame, true, l)? {
                At::Item(i) => x.said.entry(i).or_default().push(label(words)),
                At::Frame(f) => x.g.sets[f].label = label(words),
            }
        } else {
            x.at(t, frame, true, l)?;
        }
        x.g.check(l.no)?;
    }
    if !open.is_empty() || note.is_some() {
        let what = if note.is_some() {
            "“end note” is missing"
        } else {
            "“}” is missing"
        };
        return Err(trouble(s.lines.last().map_or(0, |l| l.no), 0, what));
    }
    if x.g.nodes.is_empty() {
        return Err(trouble(s.first, 0, "there are no states to draw"));
    }
    for (i, lines) in std::mem::take(&mut x.said) {
        let n = &mut x.g.nodes[i];
        if lines.len() == 1 {
            n.label.clone_from(&lines[0]);
        } else {
            n.rows = vec![lines];
        }
    }
    for (a, c) in std::mem::take(&mut x.worn) {
        if let Some(l) = x.looks.get(&c).copied() {
            x.look(a).over(&l);
        }
    }
    Ok(without(x.g, GONE))
}
/// Label of a box that became a frame.
const GONE: &str = "\u{1}gone";
/// Takes boxes with a label out. No line leads to them any more.
pub fn without(mut g: Graph, label: &str) -> Graph {
    let mut to = vec![];
    let mut kept = 0;
    for n in &g.nodes {
        to.push(kept);
        kept += usize::from(n.label != label);
    }
    if kept < g.nodes.len() {
        g.nodes.retain(|n| n.label != label);
        for e in &mut g.edges {
            for a in [&mut e.from, &mut e.to] {
                if let At::Item(i) = a {
                    *i = to[*i];
                }
            }
        }
    }
    g
}
fn add_note(x: &mut States, to: At, words: &str) {
    let frame = match to {
        At::Item(i) => x.g.nodes[i].frame,
        At::Frame(f) => x.g.sets[f].parent,
    };
    // Beside its state where that is a box of its own.
    let same = match to {
        At::Item(i) => Some(*x.g.nodes[i].same.get_or_insert(i)),
        At::Frame(_) => None,
    };
    let i = x.push(Node {
        label: label(words),
        shape: Shape::Note,
        frame,
        same,
        ..Default::default()
    });
    let mut e = tie(i, 0);
    e.to = to;
    x.g.edges.push(e);
}
