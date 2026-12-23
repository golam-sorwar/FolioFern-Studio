//! Classes, use cases, components and what they run on: boxes with lines between them.
use super::{arrow, extras, words, Arrow, Page};
use crate::markdown::{
    board::{raw, trouble, Board, Made},
    diagrams::{
        class::tie,
        graph::{Edge, Graph, Look, Node, Set, Shape, Tip, Trace},
        layers::{At, Way},
        mermaid::Line,
    },
};
use std::collections::HashMap;

/// Words that declare a box, with its shape.
pub const WORDS: [(&str, Shape); 30] = [
    ("actor", Shape::Actor),
    ("person", Shape::Actor),
    ("usecase", Shape::Ellipse),
    ("component", Shape::Component),
    ("interface", Shape::Knob),
    ("circle", Shape::Knob),
    ("node", Shape::Block),
    ("database", Shape::Cylinder),
    ("cloud", Shape::Cloud),
    ("folder", Shape::Folder),
    ("package", Shape::Folder),
    ("frame", Shape::Box),
    ("rectangle", Shape::Box),
    ("agent", Shape::Box),
    ("process", Shape::Flag),
    ("action", Shape::Flag),
    ("card", Shape::Round),
    ("artifact", Shape::Document),
    ("file", Shape::Note),
    ("queue", Shape::Queue),
    ("storage", Shape::Pill),
    ("stack", Shape::Doubled),
    ("collections", Shape::Doubled),
    ("hexagon", Shape::Hexagon),
    ("label", Shape::Bare),
    ("boundary", Shape::Knob),
    ("control", Shape::Knob),
    ("entity", Shape::Knob),
    ("port", Shape::Box),
    ("portin", Shape::Box),
];
/// Words that declare a class, with what stands above its name.
const CLASSES: [(&str, &str); 11] = [
    ("class", ""),
    ("abstract", "abstract"),
    ("interface", "interface"),
    ("enum", "enumeration"),
    ("annotation", "annotation"),
    ("object", ""),
    ("struct", "struct"),
    ("exception", "exception"),
    ("dataclass", "dataclass"),
    ("record", "record"),
    ("entity", "entity"),
];
const DEEPEST: usize = 30;

/// A name as it is written: `"Words" as id`, `[id]`, `(id)`, `:id:`.
struct Name {
    id: String,
    label: String,
    shape: Option<Shape>,
}
fn bare(t: &str) -> (String, Option<Shape>) {
    let t = t.trim();
    for (a, z, s) in [
        ('[', ']', Shape::Component),
        ('(', ')', Shape::Ellipse),
        (':', ':', Shape::Actor),
    ] {
        if let Some(m) = t
            .strip_prefix(a)
            .and_then(|m| m.strip_suffix(z))
            .filter(|m| !m.is_empty())
        {
            return (m.trim().to_owned(), Some(s));
        }
    }
    if let Some(m) = t.strip_prefix("()") {
        return (m.trim().trim_matches('"').to_owned(), Some(Shape::Knob));
    }
    (t.trim_matches('"').to_owned(), None)
}
fn named(t: &str) -> Name {
    let t = t.trim();
    if let Some((a, z)) = t.split_once(" as ") {
        let (first, s) = bare(a);
        let (second, q) = bare(z);
        // The words stand in quotation marks or brackets; the other side is the name.
        let turned = z.trim().starts_with('"') || q.is_some() && s.is_none();
        let (label, id) = if turned { (second, first) } else { (first, second) };
        return Name {
            id,
            label: words(&label),
            shape: s.or(q),
        };
    }
    let (id, shape) = bare(t);
    Name {
        label: words(&id),
        id,
        shape,
    }
}
/// Splits `B : words` behind a line; a colon can also belong to a name.
fn cut(t: &str) -> (&str, &str) {
    let t = t.trim();
    let skip = if t.starts_with(':') {
        t[1..].find(':').map_or(0, |i| i + 2)
    } else {
        0
    };
    let mut closing = None;
    let mut last = ' ';
    for (i, c) in t.char_indices().skip_while(|p| p.0 < skip) {
        match (closing, c) {
            (Some(q), c) if c == q => closing = None,
            (Some(_), _) => {}
            (None, '"') => closing = Some('"'),
            (None, '[') => closing = Some(']'),
            (None, '(') => closing = Some(')'),
            (None, ':') if last != ':' && !t[i + 1..].starts_with(':') => return (t[..i].trim(), t[i + 1..].trim()),
            _ => {}
        }
        last = c;
    }
    (t, "")
}
/// Takes the quoted number that stands beside a line off a name.
fn many(t: &str, left: bool) -> (&str, &str) {
    let t = t.trim();
    if left {
        if let Some((a, m)) = t.strip_suffix('"').and_then(|t| t.rsplit_once('"')) {
            if !a.trim().is_empty() {
                return (a.trim(), m);
            }
        }
    } else if let Some((m, z)) = t.strip_prefix('"').and_then(|t| t.split_once('"')) {
        if !z.trim().is_empty() && !z.trim().starts_with("as ") {
            return (z.trim(), m);
        }
    }
    (t, "")
}

#[derive(Default)]
struct Boxes {
    g: Graph,
    ids: HashMap<String, At>,
    /// Lines inside of a class, before they are put into sections.
    members: HashMap<usize, Vec<String>>,
    /// Classes with fields and operations apart.
    parted: Vec<usize>,
    /// Whether names that were not declared are classes.
    class: bool,
    last: Option<At>,
}
impl Boxes {
    fn push(&mut self, n: Node) -> usize {
        self.g.nodes.push(n);
        self.g.nodes.len() - 1
    }
    fn at(&mut self, n: Name, frame: Option<usize>, l: &Line) -> Made<At> {
        // `Class::member` leads to the class.
        let id = n.id.split("::").next().unwrap_or("").trim().to_owned();
        if id.is_empty() {
            return l.bad("a name is missing");
        }
        if let Some(a) = self.ids.get(&id) {
            return Ok(*a);
        }
        let shape = n.shape.unwrap_or(Shape::Box);
        let label = if n.id.contains("::") { words(&id) } else { n.label };
        let i = self.push(Node {
            label: if self.class {
                raw(&crate::markdown::board::plain(&label))
            } else {
                label
            },
            shape,
            frame,
            ..Default::default()
        });
        if self.class && n.shape.is_none() {
            self.parted.push(i);
        }
        self.ids.insert(id, At::Item(i));
        Ok(At::Item(i))
    }
    fn line(&mut self, l: &Line, a: &Arrow, frame: Option<usize>) -> Made<()> {
        let t = l.text.as_str();
        let (left, from) = many(&t[..a.from], true);
        let (right, text) = cut(&t[a.to..]);
        let (right, to) = many(right, false);
        let (right, _, tint) = extras(right);
        if self.class && [left, &right].iter().any(|e| e.starts_with('(') && e.contains(',')) {
            return l.bad("a class that belongs to a line, “(A, B)”, is not supported");
        }
        let (x, z) = (self.at(named(left), frame, l)?, self.at(named(&right), frame, l)?);
        // `>` beside the words says how to read them.
        let mut label = words(text.trim_matches(|c| c == '<' || c == '>').trim());
        if text.ends_with('>') && !text.ends_with(">>") {
            label += " \u{25B8}";
        } else if text.starts_with('<') && !text.starts_with("<<") {
            label = format!("\u{25C2} {label}");
        }
        let level = a.long == 1 && a.side.is_none() || matches!(a.side, Some('l' | 'r'));
        if let (true, At::Item(i), At::Item(j)) = (level && i_apart(x, z), x, z) {
            self.same(i, j);
        }
        let mut e = Edge {
            label,
            tips: a.tips,
            ends: [words(from), words(to)],
            trace: match a {
                _ if a.hidden => Trace::Hidden,
                _ if a.dashed => Trace::Dashed,
                _ if a.thick => Trace::Thick,
                _ => Trace::Solid,
            },
            look: Look {
                edge: a.colour.or(tint),
                ..Default::default()
            },
            span: a.long.saturating_sub(1).clamp(1, 12),
            ..Edge::new(x, z)
        };
        if matches!(a.side, Some('l' | 'u')) {
            (e.from, e.to) = (z, x);
            e.tips.reverse();
            e.ends.reverse();
        }
        self.g.edges.push(e);
        self.last = Some(z);
        Ok(())
    }
    /// Two boxes stand in one rank.
    fn same(&mut self, i: usize, j: usize) {
        let (a, z) = (self.g.nodes[i].same, self.g.nodes[j].same);
        let to = a.or(z).unwrap_or(i);
        for n in &mut self.g.nodes {
            if n.same.is_some() && (n.same == a || n.same == z) {
                n.same = Some(to);
            }
        }
        self.g.nodes[i].same = Some(to);
        self.g.nodes[j].same = Some(to);
    }
    fn note(&mut self, text: String, to: Option<At>, frame: Option<usize>, beside: bool) -> usize {
        let frame = match to {
            Some(At::Item(j)) => self.g.nodes[j].frame,
            Some(At::Frame(f)) => self.g.sets[f].parent,
            None => frame,
        };
        let i = self.push(Node {
            label: text,
            shape: Shape::Note,
            frame,
            ..Default::default()
        });
        match to {
            Some(At::Item(j)) => {
                self.g.edges.push(tie(i, j));
                if beside {
                    self.same(j, i);
                }
            }
            Some(f) => self.g.edges.push(Edge {
                from: At::Item(i),
                to: f,
                ..tie(i, i)
            }),
            None => {}
        }
        i
    }
}
fn i_apart(a: At, z: At) -> bool {
    a != z
}
/// Lines that belong to what was begun before them.
enum Long {
    Members(usize),
    Words(usize, Vec<String>),
    Note(Option<At>, Option<String>, bool, Vec<String>),
}

pub fn read(p: &Page, class: bool, b: &mut Board) -> Made<Graph> {
    let mut x = Boxes {
        class,
        ..Default::default()
    };
    x.g.title = p.title.clone();
    if p.level {
        x.g.way = Way::Right;
    }
    let mut frames: Vec<(Option<usize>, usize)> = vec![];
    let mut long: Option<(Long, usize)> = None;
    let mut plain_frames = false;
    for l in &p.lines {
        let t = l.text.as_str();
        match &mut long {
            Some((Long::Members(i), _)) => {
                if t == "}" {
                    long = None;
                } else {
                    x.members.entry(*i).or_default().push(t.to_owned());
                }
                continue;
            }
            Some((Long::Words(i, all), _)) => {
                if let Some(rest) = t.strip_suffix(']') {
                    all.push(words(rest));
                    x.g.nodes[*i].label = all.join("\n").trim().to_owned();
                    long = None;
                } else {
                    all.push(words(t));
                }
                continue;
            }
            Some((Long::Note(to, id, beside, all), _)) => {
                if t.replace(' ', "").eq_ignore_ascii_case("endnote") {
                    let (to, id, text) = (*to, id.take(), all.join("\n"));
                    let frame = frames.last().and_then(|f| f.0);
                    let i = x.note(text, to, frame, *beside);
                    if let Some(id) = id {
                        x.ids.insert(id, At::Item(i));
                    }
                    long = None;
                } else {
                    all.push(words(t));
                }
                continue;
            }
            None => {}
        }
        x.g.check(l.no)?;
        let frame = frames.last().and_then(|f| f.0);
        let (word, rest) = l.word();
        if t.matches('"').count() % 2 == 1 {
            return l.bad("a quotation mark is missing; \\n breaks a line inside of words");
        }
        if t == "}" {
            if frames.pop().is_none() {
                return l.bad("“}” without a beginning");
            }
            continue;
        }
        if frames.len() > DEEPEST {
            return l.bad(format!("parts stand in each other more than {DEEPEST} times"));
        }
        if t == "together {" {
            frames.push((frame, l.no));
            continue;
        }
        if matches!(word, "set" | "allowmixing" | "allow_mixing" | "undefined") {
            continue;
        }
        if matches!(word, "map" | "json" | "yaml" | "diamond" | "state" | "salt")
            && !rest.is_empty()
            && arrow(t).is_none()
        {
            return l.bad(format!("“{word}” is not supported here"));
        }
        if matches!(word, "note" | "floating") {
            let rest = rest.strip_prefix("note").map_or(rest, str::trim);
            if let Some(r) = rest.strip_prefix('"') {
                let Some((text, id)) = r.split_once('"') else {
                    return l.bad("a quotation mark is missing");
                };
                let i = x.note(words(text), None, frame, false);
                if let Some(id) = id.trim().strip_prefix("as ") {
                    x.ids.insert(extras(id).0, At::Item(i));
                }
                continue;
            }
            if rest.starts_with("on link") {
                return l.bad("a note on a line is not supported; words behind “:” are");
            }
            let (head, text) = match rest
                .split_once(" : ")
                .or(rest.split_once(':').filter(|p| !p.1.contains(':')))
            {
                Some((h, w)) => (h, Some(words(w))),
                None => (rest, None),
            };
            let (head, _, _) = extras(head);
            let (mut to, mut id) = (x.last, None);
            let beside = head.starts_with("left") || head.starts_with("right");
            if let Some(n) = head.strip_prefix("as ") {
                (to, id) = (None, Some(n.trim().to_owned()));
            } else {
                let Some(h) = ["left", "right", "top", "bottom"]
                    .iter()
                    .find_map(|s| head.strip_prefix(s))
                else {
                    return l.bad("a note stands “left”, “right”, “top” or “bottom” of something");
                };
                if let Some(n) = h.trim().strip_prefix("of ") {
                    to = Some(x.at(named(n), frame, l)?);
                } else if to.is_none() {
                    return l.bad("this note needs something before it, or “of” with a name");
                }
            }
            match text {
                Some(w) => {
                    x.note(w, to, frame, beside);
                }
                None => long = Some((Long::Note(to, id, beside, vec![]), l.no)),
            }
            continue;
        }
        if class {
            if let Some((_, above)) = CLASSES.iter().find(|c| c.0 == word && !rest.is_empty()) {
                let rest = rest.strip_prefix("class ").unwrap_or(rest).trim();
                let (head, opens) = rest.strip_suffix('{').map_or((rest, false), |h| (h.trim(), true));
                let (head, body) = match head.split_once('{').filter(|_| head.ends_with('}')) {
                    Some((h, b)) => (h.trim(), b.trim_end_matches('}')),
                    None => (head, ""),
                };
                let (head, kind, fill) = extras(head);
                // Classes that are named as parents are drawn above.
                let mut parents = vec![];
                let mut own = head.as_str();
                for (k, dashed) in [(" implements ", true), (" extends ", false)] {
                    if let Some((h, r)) = own.split_once(k) {
                        parents.extend(r.split(',').map(|r| (r.trim().to_owned(), dashed)));
                        own = h.trim();
                    }
                }
                let mut n = named(own);
                // `Name<T>`: the parameters are not part of the name.
                n.id = n.id.split('<').next().unwrap_or("").trim().to_owned();
                let a = x.at(n, frame, l)?;
                let At::Item(i) = a else {
                    return l.bad("this name belongs to a package already");
                };
                if own.contains('<') {
                    x.g.nodes[i].label = raw(named(own).label.as_str());
                }
                x.g.nodes[i].frame = x.g.nodes[i].frame.or(frame);
                x.g.nodes[i].above = match kind {
                    // `(S,#colour)` is a sign in the corner, which is not drawn.
                    Some(k) => k.rsplit_once(')').map_or(k.as_str(), |k| k.1).trim().to_owned(),
                    None => (*above).to_owned(),
                };
                x.g.nodes[i].look.fill = fill.or(x.g.nodes[i].look.fill);
                if matches!(word, "abstract" | "interface") && !x.g.nodes[i].label.starts_with("<i>") {
                    x.g.nodes[i].label = format!("<i>{}</i>", x.g.nodes[i].label);
                }
                if matches!(word, "enum" | "object") {
                    x.parted.retain(|k| *k != i);
                }
                x.members.entry(i).or_default().extend(
                    body.split(';')
                        .map(str::trim)
                        .filter(|m| !m.is_empty())
                        .map(str::to_owned),
                );
                for (parent, dashed) in parents {
                    let q = x.at(named(&parent), None, l)?;
                    x.g.edges.push(Edge {
                        tips: [Tip::Hollow, Tip::None],
                        trace: if dashed { Trace::Dashed } else { Trace::Solid },
                        ..Edge::new(q, a)
                    });
                }
                x.last = Some(a);
                if opens {
                    long = Some((Long::Members(i), l.no));
                }
                continue;
            }
        }
        let shape = WORDS
            .iter()
            .find(|w| w.0 == word.trim_end_matches('/') && !rest.is_empty())
            .map(|w| w.1);
        let shape = shape.or((word == "namespace").then_some(Shape::Folder));
        if let Some(shape) = shape {
            if let Some(head) = rest.strip_suffix('{') {
                let (head, _, fill) = extras(head);
                let n = named(&head);
                plain_frames |= !matches!(word, "rectangle" | "frame" | "package" | "namespace" | "card" | "agent");
                x.g.sets.push(Set {
                    label: n.label,
                    parent: frame,
                    look: Look {
                        fill,
                        ..Default::default()
                    },
                    round: word == "card",
                    ..Default::default()
                });
                let f = x.g.sets.len() - 1;
                if !n.id.is_empty() && matches!(x.ids.insert(n.id, At::Frame(f)), Some(At::Item(_))) {
                    return l.bad("lines to this part must stand behind it, not before it");
                }
                frames.push((Some(f), l.no));
                continue;
            }
            // The words of a box can follow in brackets.
            let (head, follows) = match rest.strip_suffix('[') {
                Some(h) => (h, true),
                None => (rest, false),
            };
            let (head, inner) = match head
                .split_once(" [")
                .filter(|p| p.1.ends_with(']') && !p.0.contains(" as"))
            {
                Some((h, w)) => (h.trim(), Some(words(w.trim_end_matches(']')))),
                None => (head, None),
            };
            let (head, kind, fill) = extras(head);
            let mut n = named(&head);
            n.shape = Some(shape);
            let a = x.at(n, frame, l)?;
            if let At::Item(i) = a {
                let n = &mut x.g.nodes[i];
                n.shape = shape;
                n.above = kind.unwrap_or_default();
                n.look.fill = fill;
                n.label = inner.unwrap_or(std::mem::take(&mut n.label));
                if follows {
                    long = Some((Long::Words(i, vec![]), l.no));
                }
            }
            x.last = Some(a);
            continue;
        }
        if let Some(a) = arrow(t) {
            x.line(l, &a, frame)?;
            continue;
        }
        if t.starts_with(['[', '(', ':']) {
            let (head, kind, fill) = extras(t);
            let (head, opens) = (head.trim(), t.ends_with('['));
            if opens {
                return l.bad("“]” is missing");
            }
            let n = named(head);
            if n.shape.is_none() {
                return l.bad("a bracket is missing at the end of this name");
            }
            let a = x.at(n, frame, l)?;
            if let At::Item(i) = a {
                x.g.nodes[i].above = kind.unwrap_or_default();
                x.g.nodes[i].look.fill = fill;
            }
            x.last = Some(a);
            continue;
        }
        let (id, member) = cut(t);
        if class && !member.is_empty() {
            if let At::Item(i) = x.at(named(id), frame, l)? {
                x.members.entry(i).or_default().push(member.to_owned());
                continue;
            }
        }
        return l.bad(format!(
            "“{}” is not understood here",
            t.chars().take(40).collect::<String>()
        ));
    }
    if let Some((k, no)) = long {
        let end = match k {
            Long::Members(_) => "}",
            Long::Words(..) => "]",
            Long::Note(..) => "end note",
        };
        return Err(trouble(no, 0, format!("“{end}” is missing for what begins here")));
    }
    if let Some((_, no)) = frames.last() {
        return Err(trouble(*no, 0, "“}” is missing for what begins here"));
    }
    if x.g.nodes.is_empty() && x.g.sets.is_empty() {
        return Err(trouble(0, 0, "there is nothing to draw"));
    }
    let first = p.lines[0].no;
    if plain_frames {
        b.note(
            first,
            0,
            "what holds other boxes is drawn as a plain frame, whatever its kind",
        );
    }
    sections(&mut x, p, b);
    Ok(x.g)
}
/// Puts the members of classes into their sections.
fn sections(x: &mut Boxes, p: &Page, b: &mut Board) {
    let hides = |what: &str| p.hidden.iter().any(|h| h.starts_with("hide") && h.contains(what));
    let (none, empty) = (hides("members") && !hides("empty members"), hides("empty"));
    for h in &p.hidden {
        if !["members", "empty", "circle", "footbox", "stereotype"]
            .iter()
            .any(|k| h.contains(k))
        {
            b.note(p.lines[0].no, 0, format!("“{h}” is not used"));
        }
    }
    let mut members = std::mem::take(&mut x.members);
    for i in 0..x.g.nodes.len() {
        let all = members.remove(&i).unwrap_or_default();
        let parted = x.parted.contains(&i);
        if none || !parted && all.is_empty() {
            continue;
        }
        let own = all.iter().any(|m| rule(m).is_some());
        let mut rows: Vec<Vec<String>> = if parted && !own {
            vec![vec![], vec![]]
        } else {
            vec![vec![]]
        };
        for m in &all {
            if let Some(title) = rule(m) {
                rows.push(if title.is_empty() {
                    vec![]
                } else {
                    vec![format!("<b>{}</b>", raw(title))]
                });
                continue;
            }
            let low = m.to_ascii_lowercase();
            let k = if parted && !own {
                usize::from(low.contains("{method}") || m.contains('(') && !low.contains("{field}"))
            } else {
                rows.len() - 1
            };
            let mut t = m.clone();
            for s in ["{static}", "{abstract}", "{classifier}", "{field}", "{method}"] {
                while let Some(at) = t.to_ascii_lowercase().find(s) {
                    t.replace_range(at..at + s.len(), "");
                }
            }
            let t = raw(t.split_whitespace().collect::<Vec<_>>().join(" ").as_str());
            rows[k].push(if low.contains("{abstract}") {
                format!("<i>{t}</i>")
            } else if low.contains("{static}") || low.contains("{classifier}") {
                format!("<u>{t}</u>")
            } else {
                t
            });
        }
        if empty || !parted || own {
            rows.retain(|r| !r.is_empty());
        }
        x.g.nodes[i].rows = rows;
    }
}
/// The words of a line that separates members: `-- title --`.
fn rule(m: &str) -> Option<&str> {
    ["--", "..", "==", "__"]
        .iter()
        .find(|s| m.starts_with(**s))
        .map(|s| m.trim_matches(|c| s.contains(c)).trim())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn names_are_read_on_both_sides() {
        let n = |t: &str| {
            let n = named(t);
            (n.id, n.label, n.shape)
        };
        assert_eq!(n("\"Long name\" as L"), ("L".into(), "Long name".into(), None));
        assert_eq!(n("L as \"Long name\""), ("L".into(), "Long name".into(), None));
        assert_eq!(n("[Shop] as S"), ("S".into(), "Shop".into(), Some(Shape::Component)));
        assert_eq!(n("(Buy it)"), ("Buy it".into(), "Buy it".into(), Some(Shape::Ellipse)));
        assert_eq!(n(":Me: as M"), ("M".into(), "Me".into(), Some(Shape::Actor)));
        assert_eq!(cut(":Me: : says"), (":Me:", "says"));
        assert_eq!(cut("A::b : c"), ("A::b", "c"));
        assert_eq!(many("A \"1\"", true), ("A", "1"));
        assert_eq!(many("\"1\" A", false), ("A", "1"));
        assert_eq!(many("\"A b\"", true), ("\"A b\"", ""));
        assert_eq!(rule("-- keys --"), Some("keys"));
    }
}
