//! Entities and how they relate, in the Mermaid grammar.
use super::{
    flow::way,
    graph::{Edge, Graph, Look, Node, Tip, Trace},
    layers::At,
    mermaid::{label, look, Line, Script},
};
use crate::markdown::board::{raw, trouble, Made};
use std::collections::HashMap;

fn tip(t: &str) -> Option<Tip> {
    Some(match t.trim() {
        "||" | "only one" | "1" | "one" => Tip::One,
        "|o" | "o|" | "zero or one" | "one or zero" => Tip::ZeroOrOne,
        "}|" | "|{" | "one or more" | "one or many" | "many(1)" | "1+" => Tip::Many,
        "}o" | "o{" | "zero or more" | "zero or many" | "many(0)" | "0+" => Tip::ZeroOrMany,
        _ => return None,
    })
}
#[derive(Default)]
struct Entities {
    g: Graph,
    ids: HashMap<String, usize>,
    looks: HashMap<String, Look>,
    worn: Vec<(usize, String)>,
}
impl Entities {
    fn node(&mut self, t: &str, l: &Line) -> Made<usize> {
        let t = t.trim();
        let (t, class) = t
            .split_once(":::")
            .map_or((t, None), |(a, b)| (a.trim(), Some(b.trim().to_owned())));
        let (id, shown) = match t.split_once('[') {
            Some((id, s)) => match s.strip_suffix(']') {
                Some(s) => (id, Some(label(s))),
                None => return l.bad_at("[", "“]” is missing"),
            },
            None => (t, None),
        };
        let id = id.trim().trim_matches('"');
        if id.is_empty() || t.contains(' ') && !t.contains('"') && !t.contains('[') {
            return l.bad(format!("“{t}” is no name of an entity"));
        }
        let i = match self.ids.get(id) {
            Some(i) => *i,
            None => {
                self.g.nodes.push(Node {
                    label: raw(id),
                    ..Default::default()
                });
                self.ids.insert(id.to_owned(), self.g.nodes.len() - 1);
                self.g.nodes.len() - 1
            }
        };
        if let Some(s) = shown {
            self.g.nodes[i].label = s;
        }
        if let Some(c) = class {
            self.worn.push((i, c));
        }
        Ok(i)
    }
}
/// `string name PK, FK "words"` as cells. Several fields may stand on one line.
fn fields(t: &str, l: &Line) -> Made<Vec<String>> {
    let mut out = vec![];
    let mut rest = t.trim();
    let word = |rest: &mut &str| -> Option<String> {
        let end = rest.find(|c: char| c.is_whitespace() || c == '"').unwrap_or(rest.len());
        let w = (end > 0).then(|| rest[..end].to_owned());
        *rest = rest[end..].trim_start();
        w
    };
    while !rest.is_empty() {
        let (Some(kind), Some(name)) = (word(&mut rest), word(&mut rest)) else {
            return l.bad("a field needs a type and a name");
        };
        let mut keys: Vec<String> = vec![];
        let key = |k: &str| matches!(k, "PK" | "FK" | "UK");
        loop {
            let mut next = rest;
            let Some(w) = word(&mut next) else { break };
            let mut parts = w.split(',').filter(|k| !k.is_empty());
            if parts.clone().all(key) {
                keys.extend(parts.map(str::to_owned));
                rest = next;
            } else if next.is_empty() || next.starts_with('"') {
                // Alone it can't begin another field.
                let k = parts.find(|k| !key(k)).unwrap_or_default().to_owned();
                return l.bad_at(&k, format!("“{k}” is no key; keys are PK, FK and UK"));
            } else {
                break;
            }
        }
        let mut words = "";
        if let Some(r) = rest.strip_prefix('"') {
            let (w, after) = r.split_once('"').unwrap_or((r, ""));
            (words, rest) = (w, after.trim_start());
        }
        out.push(
            [
                raw(&kind),
                format!("<b>{}</b>", raw(&name)),
                keys.join(", "),
                raw(words),
            ]
            .join("\t"),
        );
    }
    Ok(out)
}
pub fn read(s: &Script) -> Made<Graph> {
    let mut e = Entities::default();
    e.g.title = s.title.clone();
    let mut inside: Option<usize> = None;
    for l in &s.lines {
        let t = l.text.trim();
        if let Some(i) = inside {
            let (t, ends) = match t.strip_suffix('}') {
                Some(t) => (t.trim(), true),
                None => (t, false),
            };
            if !t.is_empty() {
                let f = fields(t, l)?;
                let rows = &mut e.g.nodes[i].rows;
                if rows.is_empty() {
                    rows.push(vec![]);
                }
                rows[0].extend(f);
            }
            if ends {
                inside = None;
            }
            continue;
        }
        let (word, rest) = l.word();
        match word {
            "direction" => {
                e.g.way = way(rest).map_or_else(|| l.bad("a direction is TB, BT, LR or RL"), Ok)?;
                continue;
            }
            "classDef" => {
                let (names, css) = rest.split_once(char::is_whitespace).unwrap_or((rest, ""));
                for n in names.split(',') {
                    e.looks.insert(n.to_owned(), look(css).0);
                }
                continue;
            }
            "class" | "style" => {
                let (names, what) = rest.split_once(char::is_whitespace).unwrap_or((rest, ""));
                for n in names.split(',') {
                    let i = e.node(n, l)?;
                    if word == "class" {
                        e.worn.push((i, what.trim().to_owned()));
                    } else {
                        e.g.nodes[i].look.over(&look(what).0);
                    }
                }
                continue;
            }
            _ => {}
        }
        // The line stands between two signs of two letters each, or between words.
        let line = ["--", ".."].iter().filter_map(|m| Some((t.find(m)?, *m))).min();
        let wordy = [" optionally to ", " to "].iter().find_map(|m| Some((t.find(m)?, *m)));
        let parts = match (line, wordy) {
            (Some((i, m)), _) => {
                let (a, b) = (&t[..i], &t[i + 2..]);
                let cut = |s: &str, k: usize| s.is_char_boundary(k).then_some(k);
                let ka = a.len().checked_sub(2).and_then(|k| cut(a, k));
                let kb = cut(b, 2.min(b.len()));
                match (ka, kb) {
                    (Some(ka), Some(kb)) if b.len() >= 2 => Some((&a[..ka], &a[ka..], &b[..kb], &b[kb..], m == "..")),
                    _ => return l.bad("this line needs a sign at both ends, such as ||--o{"),
                }
            }
            (None, Some((i, m))) => {
                let (a, b) = (&t[..i], &t[i + m.len()..]);
                const NAMES: [&str; 14] = [
                    "zero or one",
                    "one or zero",
                    "one or more",
                    "one or many",
                    "zero or more",
                    "zero or many",
                    "only one",
                    "many(0)",
                    "many(1)",
                    "1+",
                    "0+",
                    "one",
                    "1",
                    "many",
                ];
                let left = NAMES.iter().find(|n| a.trim_end().ends_with(**n));
                let right = NAMES.iter().find(|n| b.trim_start().starts_with(**n));
                match (left, right) {
                    (Some(x), Some(y)) => {
                        let (a, b) = (a.trim_end(), b.trim_start());
                        Some((
                            &a[..a.len() - x.len()],
                            &a[a.len() - x.len()..],
                            &b[..y.len()],
                            &b[y.len()..],
                            m.contains("opt"),
                        ))
                    }
                    _ => None,
                }
            }
            _ => None,
        };
        if let Some((a, x, y, rest, dashed)) = parts {
            let (Some(x), Some(y)) = (tip(x), tip(y)) else {
                return l.bad("the ends of a line are ||, |o, }| or }o on the left and ||, o|, |{ or o{ on the right");
            };
            // The words follow a colon that is not in a name.
            let mut quoted = false;
            let colon = rest.char_indices().find(|(i, c)| {
                quoted ^= *c == '"';
                *c == ':' && !quoted && !rest[*i..].starts_with(":::") && !rest[..*i].ends_with(':')
            });
            let (b, words) = colon.map_or((rest, ""), |(i, _)| (&rest[..i], &rest[i + 1..]));
            let (from, to) = (e.node(a, l)?, e.node(b, l)?);
            e.g.edges.push(Edge {
                label: label(words),
                tips: [x, y],
                trace: if dashed { Trace::Dashed } else { Trace::Solid },
                ..Edge::new(At::Item(from), At::Item(to))
            });
        } else if let Some((name, body)) = t.split_once('{') {
            let i = e.node(name, l)?;
            let (body, ends) = match body.trim().strip_suffix('}') {
                Some(b) => (b.trim(), true),
                None => (body.trim(), false),
            };
            if !body.is_empty() {
                e.g.nodes[i].rows = vec![fields(body, l)?];
            }
            if !ends {
                inside = Some(i);
            }
        } else {
            e.node(t, l)?;
        }
        e.g.check(l.no)?;
    }
    if inside.is_some() {
        return Err(trouble(s.lines.last().map_or(0, |l| l.no), 0, "“}” is missing"));
    }
    if e.g.nodes.is_empty() {
        return Err(trouble(s.first, 0, "there are no entities to draw"));
    }
    for (i, c) in &e.worn {
        if let Some(l) = e.looks.get(c) {
            e.g.nodes[*i].look.over(l);
        }
    }
    Ok(e.g)
}
