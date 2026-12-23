//! Class diagrams in the Mermaid grammar.
use super::{
    flow::way,
    graph::{Edge, Graph, Look, Node, Set, Shape, Tip, Trace},
    layers::At,
    mermaid::{label, look, Line, Script},
    Notes,
};
use crate::markdown::board::{raw, trouble, Made};
use std::collections::HashMap;

/// `~T~` as `<T>`, and nothing that could be read as a tag.
fn generic(t: &str) -> String {
    let mut out = String::new();
    let mut open = 0;
    let mut chars = t.trim().chars().peekable();
    let marks = t.matches('~').count();
    let mut seen = 0;
    while let Some(c) = chars.next() {
        if c != '~' {
            out.push(c);
            continue;
        }
        seen += 1;
        // The second half of the marks closes: `List~List~int~~`.
        let closes = open > 0 && (chars.peek().is_none_or(|n| !n.is_alphanumeric()) || seen > marks / 2 + marks % 2);
        if closes {
            open -= 1;
            out.push('>');
        } else {
            open += 1;
            out.push('<');
        }
    }
    raw(&out)
}
/// A member with its signs for abstract and static.
pub fn member(t: &str) -> String {
    let t = t.trim();
    let mut t = t.to_owned();
    // The sign stands behind the brackets or at the very end.
    let after = t.rfind(')').map(|i| i + 1).filter(|i| *i < t.len());
    let at = [after, t.len().checked_sub(1)]
        .into_iter()
        .flatten()
        .find(|i| matches!(t.as_bytes()[*i], b'*' | b'$'));
    let tag = match at {
        Some(i) if t.remove(i) == '*' => "i",
        Some(_) => "u",
        None => "",
    };
    let t = generic(&t);
    if tag.is_empty() {
        t
    } else {
        format!("<{tag}>{t}</{tag}>")
    }
}
/// Puts a member with the fields or with the operations.
pub fn add_member(n: &mut Node, t: &str) {
    if n.rows.is_empty() {
        n.rows = vec![vec![], vec![]];
    }
    let k = usize::from(t.contains('('));
    n.rows[k].push(member(t));
}

#[derive(Default)]
struct Classes {
    g: Graph,
    ids: HashMap<String, usize>,
    looks: HashMap<String, Look>,
    worn: Vec<(usize, String)>,
    notes: Notes,
}
impl Classes {
    fn node(&mut self, id: &str, frame: Option<usize>) -> usize {
        let id = id.trim().trim_matches('`');
        // The parameters of a type are not part of its name.
        let (name, _) = id.split_once('~').unwrap_or((id, ""));
        if let Some(i) = self.ids.get(name) {
            if id.contains('~') && !self.g.nodes[*i].label.contains('<') {
                self.g.nodes[*i].label = generic(id);
            }
            return *i;
        }
        self.g.nodes.push(Node {
            label: generic(id),
            rows: vec![vec![], vec![]],
            frame,
            ..Default::default()
        });
        self.ids.insert(name.to_owned(), self.g.nodes.len() - 1);
        self.g.nodes.len() - 1
    }
    fn named(&mut self, t: &str, frame: Option<usize>, l: &Line) -> Made<usize> {
        let (t, class) = match t.split_once(":::") {
            Some((a, b)) => (a.trim(), Some(b.trim().to_owned())),
            None => (t.trim(), None),
        };
        let (id, shown) = match t.split_once('[') {
            Some((id, s)) => match s.strip_suffix(']') {
                Some(s) => (id.trim(), Some(label(s))),
                None => return l.bad_at("[", "“]” is missing"),
            },
            None => (t, None),
        };
        if id.is_empty() || id.contains(' ') && !id.starts_with('`') {
            return l.bad(format!("“{id}” is no name of a class"));
        }
        let i = self.node(id, frame);
        if frame.is_some() {
            self.g.nodes[i].frame = frame;
        }
        if let Some(s) = shown {
            self.g.nodes[i].label = s;
        }
        if let Some(c) = class {
            self.worn.push((i, c));
        }
        Ok(i)
    }
}
/// The line between two classes: its signs and what is left and right of it.
struct Relation<'a> {
    left: &'a str,
    right: &'a str,
    tips: [Tip; 2],
    dashed: bool,
}
fn relation(t: &str) -> Option<Relation<'_>> {
    // Words in quotation marks may hold any sign.
    let mut quoted = false;
    let at = t.char_indices().find_map(|(i, c)| {
        if c == '"' {
            quoted = !quoted;
        }
        (!quoted && (t[i..].starts_with("--") || t[i..].starts_with(".."))).then_some(i)
    })?;
    let dashed = t[at..].starts_with('.');
    let (mut left, mut right) = (&t[..at], &t[at + 2..]);
    right = right.trim_start_matches(if dashed { '.' } else { '-' });
    let mut tips = [Tip::None; 2];
    for (s, tip) in [
        ("<|", Tip::Hollow),
        ("*", Tip::Diamond),
        ("()", Tip::Ring),
        ("<", Tip::Open),
    ] {
        if let Some(l) = left.strip_suffix(s) {
            (left, tips[0]) = (l, tip);
            break;
        }
    }
    if let Some(l) = left.strip_suffix('o').filter(|l| l.ends_with([' ', '"'])) {
        (left, tips[0]) = (l, Tip::HollowDiamond);
    }
    for (s, tip) in [
        ("|>", Tip::Hollow),
        ("*", Tip::Diamond),
        ("()", Tip::Ring),
        (">", Tip::Open),
    ] {
        if let Some(r) = right.strip_prefix(s) {
            (right, tips[1]) = (r, tip);
            break;
        }
    }
    if let Some(r) = right.strip_prefix('o').filter(|r| r.starts_with([' ', '"'])) {
        (right, tips[1]) = (r, Tip::HollowDiamond);
    }
    Some(Relation {
        left: left.trim(),
        right: right.trim(),
        tips,
        dashed,
    })
}

pub fn read(s: &Script) -> Made<(Graph, Notes)> {
    let mut c = Classes::default();
    c.g.title = s.title.clone();
    // A class whose members follow, and the packages that are open.
    let mut inside: Option<usize> = None;
    let mut frames: Vec<usize> = vec![];
    for l in &s.lines {
        let t = l.text.trim_end_matches(';').trim();
        if let Some(i) = inside {
            if t == "}" {
                inside = None;
            } else if let Some(m) = t.strip_suffix('}') {
                if !m.contains('{') {
                    member_or_kind(&mut c.g.nodes[i], m);
                    inside = None;
                } else {
                    member_or_kind(&mut c.g.nodes[i], t);
                }
            } else {
                member_or_kind(&mut c.g.nodes[i], t);
            }
            continue;
        }
        let frame = frames.last().copied();
        let (word, rest) = l.word();
        match word {
            "}" => {
                if frames.pop().is_none() {
                    return l.bad("“}” without a beginning");
                }
                continue;
            }
            "direction" => {
                c.g.way = way(rest).map_or_else(|| l.bad("a direction is TB, BT, LR or RL"), Ok)?;
                continue;
            }
            "namespace" => {
                let Some(name) = rest.strip_suffix('{') else {
                    return l.bad("“{” is missing behind the name");
                };
                if frames.len() > 30 {
                    return l.bad("packages stand in each other more than 30 times");
                }
                c.g.sets.push(Set {
                    label: label(name),
                    parent: frame,
                    ..Default::default()
                });
                frames.push(c.g.sets.len() - 1);
                continue;
            }
            "class" => {
                let (head, body) = match rest.find('{') {
                    Some(i) => (&rest[..i], Some(&rest[i + 1..])),
                    None => (rest, None),
                };
                let i = c.named(head, frame, l)?;
                if let Some(b) = body {
                    match b.trim().strip_suffix('}') {
                        Some(b) => {
                            for m in b.split(';').filter(|m| !m.trim().is_empty()) {
                                member_or_kind(&mut c.g.nodes[i], m);
                            }
                        }
                        None => {
                            for m in b.split(';').filter(|m| !m.trim().is_empty()) {
                                member_or_kind(&mut c.g.nodes[i], m);
                            }
                            inside = Some(i);
                        }
                    }
                }
                continue;
            }
            "note" => {
                let (to, words) = match rest.strip_prefix("for ") {
                    Some(r) => match r.trim().split_once(char::is_whitespace) {
                        Some((id, w)) => (Some(id), w),
                        None => return l.bad("the words of this note are missing"),
                    },
                    None => (None, rest),
                };
                c.g.nodes.push(Node {
                    label: label(words),
                    shape: Shape::Note,
                    frame,
                    ..Default::default()
                });
                let i = c.g.nodes.len() - 1;
                if let Some(id) = to {
                    let j = c.node(id, None);
                    c.g.nodes[i].frame = c.g.nodes[j].frame;
                    c.g.edges.push(tie(i, j));
                }
                continue;
            }
            "classDef" => {
                let (names, css) = rest.split_once(char::is_whitespace).unwrap_or((rest, ""));
                for n in names.split(',') {
                    c.looks.insert(n.to_owned(), look(css).0);
                }
                continue;
            }
            "cssClass" => {
                let mut p = rest.rsplitn(2, char::is_whitespace);
                let class = p.next().unwrap_or("").to_owned();
                for n in p.next().unwrap_or("").trim_matches('"').split(',') {
                    let i = c.node(n, None);
                    c.worn.push((i, class.clone()));
                }
                continue;
            }
            "style" => {
                let (name, css) = rest.split_once(char::is_whitespace).unwrap_or((rest, ""));
                let i = c.node(name, None);
                c.g.nodes[i].look.over(&look(css).0);
                continue;
            }
            "click" | "link" | "callback" => {
                c.notes
                    .push((l.no, l.at, "links and scripts of a diagram are not followed".into()));
                continue;
            }
            _ => {}
        }
        if let Some(k) = t.strip_prefix("<<").and_then(|t| t.split_once(">>")) {
            let i = c.node(k.1, frame);
            c.g.nodes[i].above = k.0.trim().to_owned();
            continue;
        }
        if let Some(r) = relation(t) {
            let (right, words) = match r.right.find(':').filter(|i| !r.right[*i..].starts_with(":::")) {
                Some(i) => (r.right[..i].trim(), label(&r.right[i + 1..])),
                None => (r.right, String::new()),
            };
            let (a, many_a) = match r.left.split_once('"') {
                Some((a, m)) => (a.trim(), m.trim_end_matches('"')),
                None => (r.left, ""),
            };
            let (b, many_b) = match right.strip_prefix('"').and_then(|x| x.split_once('"')) {
                Some((m, b)) => (b.trim(), m),
                None => (right, ""),
            };
            if a.is_empty() || b.is_empty() {
                return l.bad("a line needs a class at both ends");
            }
            let (from, to) = (c.named(a, frame, l)?, c.named(b, frame, l)?);
            c.g.edges.push(Edge {
                label: words,
                tips: r.tips,
                ends: [label(many_a), label(many_b)],
                trace: if r.dashed { Trace::Dashed } else { Trace::Solid },
                ..Edge::new(At::Item(from), At::Item(to))
            });
        } else if let Some((id, m)) = t.split_once(':').filter(|p| !p.1.starts_with(':')) {
            let i = c.named(id, frame, l)?;
            member_or_kind(&mut c.g.nodes[i], m);
        } else if t.contains(":::")
            || !t.contains(char::is_whitespace) && t.chars().all(|c| c.is_alphanumeric() || "_~`-".contains(c))
        {
            c.named(t, frame, l)?;
        } else {
            return l.bad(format!("“{t}” is not understood"));
        }
        c.g.check(l.no)?;
    }
    if inside.is_some() || !frames.is_empty() {
        return Err(trouble(s.lines.last().map_or(0, |l| l.no), 0, "“}” is missing"));
    }
    if c.g.nodes.is_empty() {
        return Err(trouble(s.first, 0, "there are no classes to draw"));
    }
    for (i, k) in &c.worn {
        if let Some(l) = c.looks.get(k) {
            c.g.nodes[*i].look.over(l);
        }
    }
    for n in &mut c.g.nodes {
        if n.shape == Shape::Box && n.rows.is_empty() {
            n.rows = vec![vec![], vec![]];
        }
    }
    Ok((c.g, c.notes))
}
/// The line between a note and what it is about.
pub fn tie(note: usize, to: usize) -> Edge {
    Edge {
        tips: [Tip::None; 2],
        trace: Trace::Dashed,
        ..Edge::new(At::Item(note), At::Item(to))
    }
}
fn member_or_kind(n: &mut Node, t: &str) {
    let t = t.trim();
    match t.strip_prefix("<<").and_then(|t| t.strip_suffix(">>")) {
        Some(k) => n.above = k.trim().to_owned(),
        None if t.is_empty() => {}
        None => add_member(n, t),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn members_keep_their_types() {
        assert_eq!(
            member("+List~List~int~~ all()*"),
            format!("<i>+{} all()</i>", raw("List<List<int>>"))
        );
        assert_eq!(member("+all() bool*"), "<i>+all() bool</i>");
        assert_eq!(member("count int$"), "<u>count int</u>");
        assert_eq!(member("+eat(food) bool"), "+eat(food) bool");
        let r = relation("A \"1..*\" o-- \"x -- y\" B : has").unwrap();
        assert_eq!(
            (r.tips, r.dashed, r.right),
            ([Tip::HollowDiamond, Tip::None], false, "\"x -- y\" B : has")
        );
        assert_eq!(relation("Foo --|> Bar").unwrap().left, "Foo");
    }
}
