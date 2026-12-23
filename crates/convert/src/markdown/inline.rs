//! Signs inside a line that standard Markdown does not know: marked words, sources, bare addresses.
//!
//! A sign counts only where it cannot be ordinary text; in doubt the letters stay as they are.
use ff_core::{MdAttributes, MdCitation, MdExtensions, MdInline, MdInlineKind as Kind, MdLinkForm, MdRange};

/// A part of a line while the tree is built.
#[derive(Debug, Clone)]
pub(super) struct Node {
    pub kind: Kind,
    pub range: MdRange,
    pub text: String,
    pub kids: Vec<Node>,
}
impl Node {
    pub fn text(range: MdRange, text: impl Into<String>) -> Self {
        Self {
            kind: Kind::Text,
            range,
            text: text.into(),
            kids: vec![],
        }
    }
    /// All words inside.
    pub fn words(nodes: &[Self]) -> String {
        nodes
            .iter()
            .map(|n| match n.kind {
                Kind::SoftBreak | Kind::HardBreak => " ".into(),
                Kind::Html | Kind::Note { .. } => String::new(),
                _ if n.kids.is_empty() => n.text.clone(),
                _ => Self::words(&n.kids),
            })
            .collect()
    }
    fn verbatim(&self, src: &str) -> bool {
        self.kind == Kind::Text && src.get(self.range.at()) == Some(&self.text)
    }
}
/// Turns nested parts into the list the contract speaks of.
pub(super) fn flat(nodes: Vec<Node>, parent: Option<u32>, out: &mut Vec<MdInline>) {
    for n in nodes {
        let i = out.len();
        out.push(MdInline {
            kind: n.kind,
            range: n.range,
            text: n.text,
            parent,
            next: 0,
        });
        flat(n.kids, Some(i as u32), out);
        out[i].next = out.len() as u32;
    }
}

pub(super) fn extend(nodes: Vec<Node>, src: &str, x: &MdExtensions, in_link: bool) -> Vec<Node> {
    let mut out: Vec<Node> = Vec::with_capacity(nodes.len());
    for mut n in nodes {
        let inside = in_link || matches!(n.kind, Kind::Link { .. });
        n.kids = extend(std::mem::take(&mut n.kids), src, x, inside);
        let slice = src.get(n.range.at()).unwrap_or("");
        match n.kind {
            // Raised words have no room in them, or `2^10 and 3^4` would change.
            Kind::Raised | Kind::Lowered
                if slice.contains(char::is_whitespace) || !Node::words(&n.kids).chars().all(small) =>
            {
                let sign = if n.kind == Kind::Raised { "^" } else { "~" };
                let (a, b) = (n.range.start as usize, n.range.end as usize);
                push(&mut out, Node::text(MdRange::new(a, a + 1), sign), src);
                n.kids.into_iter().for_each(|k| push(&mut out, k, src));
                push(&mut out, Node::text(MdRange::new(b - 1, b), sign), src);
            }
            // Two prices in a sentence are no formula.
            Kind::Maths { display: false } if src[n.range.end as usize..].starts_with(|c: char| c.is_ascii_digit()) => {
                push(&mut out, Node::text(n.range, slice), src);
            }
            _ => push(&mut out, n, src),
        }
    }
    if x.highlight {
        out = highlighted(out, src);
    }
    let mut last = Vec::with_capacity(out.len());
    for n in out {
        if n.verbatim(src) && n.text.contains(['@', ':', 'w', '^', '~']) {
            words(&n, src, x, in_link, &mut last);
        } else {
            last.push(n);
        }
    }
    last
}
/// Adds a part and joins plain text that belongs together.
fn push(out: &mut Vec<Node>, n: Node, src: &str) {
    if let Some(l) = out.last_mut() {
        if l.range.end == n.range.start && l.verbatim(src) && n.verbatim(src) {
            l.range.end = n.range.end;
            l.text += &n.text;
            return;
        }
    }
    out.push(n);
}

/// `==words==`, also around other formatting.
fn highlighted(nodes: Vec<Node>, src: &str) -> Vec<Node> {
    if !nodes.iter().any(|n| n.text.contains("==") && n.verbatim(src)) {
        return nodes;
    }
    let mut out: Vec<Node> = vec![];
    let mut open: Option<(usize, usize)> = None;
    let bytes = src.as_bytes();
    for n in nodes {
        if !n.verbatim(src) {
            out.push(n);
            continue;
        }
        let base = n.range.start as usize;
        let mut from = 0;
        for (i, _) in n.text.match_indices("==") {
            let at = base + i;
            if i < from || bytes.get(at + 2) == Some(&b'=') || at > 0 && bytes[at - 1] == b'=' {
                continue;
            }
            let before = src[..at].chars().next_back();
            let after = src[at + 2..].chars().next();
            let free = |c: Option<char>| c.is_none_or(|c| !c.is_ascii_alphanumeric());
            let solid = |c: Option<char>| c.is_some_and(|c| !c.is_whitespace());
            let part = |a: usize, b: usize| Node::text(MdRange::new(base + a, base + b), &n.text[a..b]);
            match open {
                Some((slot, start)) if solid(before) && free(after) && at > start + 2 => {
                    out.extend((i > from).then(|| part(from, i)));
                    let kids = out.split_off(slot);
                    out.push(Node {
                        kind: Kind::Highlight,
                        range: MdRange::new(start, at + 2),
                        text: String::new(),
                        kids,
                    });
                    (open, from) = (None, i + 2);
                }
                None if solid(after) && free(before) => {
                    // It opens only if something closes it.
                    let closes = src[at + 2..n.range.end as usize].contains("==")
                        || src[n.range.end as usize..]
                            .split("\n\n")
                            .next()
                            .is_some_and(|l| l.contains("=="));
                    if closes {
                        out.extend((i > from).then(|| part(from, i)));
                        (open, from) = (Some((out.len(), at)), i + 2);
                    }
                }
                _ => {}
            }
        }
        if from < n.text.len() {
            let mut rest = n.clone();
            rest.range.start += from as u32;
            rest.text.drain(..from);
            out.push(rest);
        }
    }
    // One that was never closed is put back.
    if let Some((slot, start)) = open {
        let sign = Node::text(MdRange::new(start, start + 2), "==");
        let tail = out.split_off(slot);
        push(&mut out, sign, src);
        tail.into_iter().for_each(|n| push(&mut out, n, src));
    }
    out
}

/// Addresses, sources and references in plain text.
fn words(n: &Node, src: &str, x: &MdExtensions, in_link: bool, out: &mut Vec<Node>) {
    let (t, base) = (&n.text, n.range.start as usize);
    let mut from = 0;
    let mut i = 0;
    while i < t.len() {
        let rest = &t[i..];
        let free = src[..base + i]
            .chars()
            .next_back()
            .is_none_or(|c| !c.is_alphanumeric() && c != '/');
        let found = if x.raised && rest.starts_with(['^', '~']) {
            attached(&src[..base + i], rest).map(|e| {
                let kind = if rest.starts_with('^') {
                    Kind::Raised
                } else {
                    Kind::Lowered
                };
                let inside = MdRange::new(base + i + 1, base + i + e - 1);
                (e, kind, String::new(), vec![Node::text(inside, &rest[1..e - 1])])
            })
        } else if !free {
            None
        } else if x.bare_links && !in_link && (rest.starts_with("http") || rest.starts_with("www.")) {
            address(rest).map(|e| {
                let to = &rest[..e];
                let full = if to.starts_with("www.") {
                    format!("http://{to}")
                } else {
                    to.to_owned()
                };
                let kids = vec![Node::text(MdRange::new(base + i, base + i + e), to)];
                let kind = Kind::Link {
                    to: full,
                    title: String::new(),
                    form: MdLinkForm::Bare,
                };
                (e, kind, String::new(), kids)
            })
        } else if x.citations && rest.starts_with('[') {
            cited(rest).map(|(e, items)| {
                let kind = Kind::Citation {
                    items,
                    narrative: false,
                };
                (e, kind, rest[..e].to_owned(), vec![])
            })
        } else if x.citations && rest.starts_with('@') {
            let e = 1 + key(&rest[1..]);
            let name = &rest[1..e];
            let target = ["fig:", "tbl:", "eq:", "sec:"]
                .iter()
                .any(|p| name.starts_with(p) && name.len() > p.len());
            (e > 1).then(|| {
                let kind = if target {
                    Kind::Reference { to: name.to_owned() }
                } else {
                    let items = vec![MdCitation {
                        key: name.to_owned(),
                        ..Default::default()
                    }];
                    Kind::Citation { items, narrative: true }
                };
                (e, kind, rest[..e].to_owned(), vec![])
            })
        } else {
            None
        };
        let Some((e, kind, text, kids)) = found else {
            i += rest.chars().next().map_or(1, char::len_utf8);
            continue;
        };
        if i > from {
            out.push(Node::text(MdRange::new(base + from, base + i), &t[from..i]));
        }
        let range = MdRange::new(base + i, base + i + e);
        out.push(Node {
            kind,
            range,
            text,
            kids,
        });
        i += e;
        from = i;
    }
    if from < t.len() {
        out.push(Node::text(MdRange::new(base + from, base + t.len()), &t[from..]));
    }
}
/// What a raised or lowered part is made of. Paths and faces such as `^_^` hold other signs.
fn small(c: char) -> bool {
    c.is_alphanumeric() || "+-=(),.*'".contains(c) || !c.is_ascii() && !c.is_whitespace()
}
/// Length of a raised or lowered part right after a letter or a bracket, such as the one in `H~2~O`.
fn attached(before: &str, s: &str) -> Option<usize> {
    let sign = s.chars().next()?;
    let fits = before.ends_with(|c: char| c.is_alphanumeric() || matches!(c, ')' | ']'));
    let len = s[1..].find(sign).filter(|l| *l > 0 && *l < 100)?;
    (fits && s[1..=len].chars().all(small) && !s[len + 2..].starts_with(sign)).then_some(len + 2)
}
/// Length of a web address without the punctuation of the sentence around it.
fn address(s: &str) -> Option<usize> {
    let head = ["https://", "http://", "www."].into_iter().find(|p| s.starts_with(p))?;
    let mut e = s
        .find(|c: char| c.is_whitespace() || matches!(c, '<' | '>' | '"' | '`'))
        .unwrap_or(s.len());
    loop {
        let t = &s[..e];
        let c = t.chars().next_back()?;
        let extra = c == ')' && t.matches(')').count() > t.matches('(').count();
        if !(extra || matches!(c, '.' | ',' | ';' | ':' | '!' | '?' | '\'' | '*' | '_' | '~' | ']')) {
            break;
        }
        e -= c.len_utf8();
        if e <= head.len() {
            return None;
        }
    }
    (e > head.len() && s[head.len()..e].starts_with(char::is_alphanumeric)).then_some(e)
}
/// Length of the name of a source.
fn key(s: &str) -> usize {
    let e = s
        .find(|c: char| !(c.is_alphanumeric() || matches!(c, '_' | ':' | '.' | '-' | '/' | '+')))
        .unwrap_or(s.len());
    s[..e].trim_end_matches([':', '.', '-', '/', '+']).len()
}
/// `[see @one, p. 3; -@two]`
fn cited(s: &str) -> Option<(usize, Vec<MdCitation>)> {
    let e = s.find(']')?;
    let inside = &s[1..e];
    if !inside.contains('@') || inside.contains('[') || inside.len() > 2000 {
        return None;
    }
    let one = |p: &str| {
        let at = p.find('@')?;
        let (before, rest) = (&p[..at], &p[at + 1..]);
        let bare = before.ends_with('-');
        let before = before.strip_suffix('-').unwrap_or(before);
        let k = key(rest);
        let after = rest[k..].trim();
        let clean = before.is_empty() || before.ends_with(' ');
        (k > 0 && clean && (after.is_empty() || after.starts_with(','))).then(|| MdCitation {
            key: rest[..k].to_owned(),
            before: before.trim().to_owned(),
            after: after.trim_start_matches(',').trim().to_owned(),
            bare,
        })
    };
    let items: Option<Vec<_>> = inside.split(';').map(one).collect();
    items.map(|i| (e + 1, i))
}

/// Reads `{#name .class key="value"}` at the start of a text, and how long it is.
pub(super) fn attributes(s: &str) -> Option<(MdAttributes, usize)> {
    let s2 = s.strip_prefix('{')?;
    let mut a = MdAttributes::default();
    let mut at = 0;
    loop {
        let rest = &s2[at..];
        at += rest.len() - rest.trim_start_matches([' ', '\t']).len();
        let rest = &s2[at..];
        if rest.starts_with('}') {
            break;
        }
        let stop = |t: &str| t.find([' ', '\t', '}', '=', '\n', '"']).unwrap_or(t.len());
        let e = stop(rest);
        let word = &rest[..e];
        if word.is_empty() || at > 2000 {
            return None;
        }
        at += e;
        if let Some(v) = s2[at..].strip_prefix('=') {
            let (value, len) = match v.strip_prefix('"') {
                Some(q) => q.split_once('"').map(|q| (q.0, q.0.len() + 2))?,
                None => (&v[..stop(v)], stop(v)),
            };
            a.pairs.push((word.to_owned(), value.to_owned()));
            at += 1 + len;
        } else if let Some(id) = word.strip_prefix('#').filter(|i| !i.is_empty()) {
            a.id = Some(id.to_owned());
        } else {
            let c = word.strip_prefix('.').filter(|c| !c.is_empty())?;
            a.classes.push(c.to_owned());
        }
    }
    (a != MdAttributes::default()).then_some((a, at + 2))
}
/// Takes attributes from the end of a line.
pub(super) fn trailing(nodes: &mut Vec<Node>, src: &str) -> Option<MdAttributes> {
    let n = nodes.last_mut().filter(|n| n.verbatim(src))?;
    let t = n.text.trim_end();
    let i = t.rfind('{')?;
    let (a, len) = attributes(&t[i..])?;
    if i + len != t.len() {
        return None;
    }
    let keep = t[..i].trim_end().len();
    n.text.truncate(keep);
    n.range.end = n.range.start + keep as u32;
    if keep == 0 {
        nodes.pop();
    }
    Some(a)
}
