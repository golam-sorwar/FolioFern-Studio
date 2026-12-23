//! Steps, decisions, loops and forks, in the newer of the two grammars for activities.
use super::{extras, words, Page};
use crate::markdown::{
    board::{colour, trouble, Made},
    diagrams::{
        class::tie,
        graph::{Edge, Graph, Look, Node, Set, Shape, Trace},
        layers::At,
        mermaid::Line,
    },
};

/// A line that waits for the next step.
#[derive(Clone, Default)]
struct End {
    node: usize,
    label: String,
    colour: Option<[u8; 3]>,
    dashed: bool,
}
impl End {
    fn new(node: usize, label: &str) -> Self {
        Self {
            node,
            label: words(label),
            ..Default::default()
        }
    }
}
enum Block {
    /// The last question, the ends of all branches so far, and whether the last branch was given.
    If(usize, Vec<End>, bool),
    /// `switch` and its question.
    Switch(usize, Vec<End>),
    /// A loop with its question or its first step, and the lines that leave it early.
    While(usize, Vec<End>),
    Repeat(usize, Vec<End>),
    Fork(usize, Vec<End>),
    Part(Option<usize>),
}
#[derive(Default)]
struct Steps {
    g: Graph,
    ends: Vec<End>,
    open: Vec<(Block, usize)>,
    frame: Option<usize>,
    last: Option<usize>,
}
impl Steps {
    fn add(&mut self, label: String, shape: Shape, fill: Option<[u8; 3]>) -> usize {
        self.g.nodes.push(Node {
            label,
            shape,
            look: Look {
                fill,
                ..Default::default()
            },
            frame: self.frame,
            ..Default::default()
        });
        let i = self.g.nodes.len() - 1;
        self.lead(i);
        self.last = Some(i);
        self.ends = vec![End::new(i, "")];
        i
    }
    /// Leads all waiting lines to a step.
    fn lead(&mut self, to: usize) {
        for e in std::mem::take(&mut self.ends) {
            self.g.edges.push(Edge {
                label: e.label,
                trace: if e.dashed { Trace::Dashed } else { Trace::Solid },
                look: Look {
                    edge: e.colour,
                    ..Default::default()
                },
                ..Edge::new(At::Item(e.node), At::Item(to))
            });
        }
    }
    fn ask(&mut self, q: &str) -> usize {
        self.add(
            words(q),
            if q.is_empty() { Shape::Diamond } else { Shape::Hexagon },
            None,
        )
    }
}
/// Reads `word (one) word (two)`: what stands in brackets behind each word.
fn brackets(t: &str) -> Vec<(String, String)> {
    let mut out = vec![];
    let mut rest = t;
    while let Some(i) = rest.find('(') {
        let mut depth = 0usize;
        let Some(e) = rest[i..].char_indices().find_map(|(j, c)| {
            match c {
                '(' => depth += 1,
                ')' => depth -= 1,
                _ => {}
            }
            (depth == 0).then_some(i + j)
        }) else {
            break;
        };
        out.push((rest[..i].trim().to_ascii_lowercase(), rest[i + 1..e].trim().to_owned()));
        rest = &rest[e + 1..];
    }
    out
}
/// The shape that the last sign of a step asks for.
fn shaped(c: char) -> Option<Shape> {
    Some(match c {
        ';' => Shape::Round,
        '|' => Shape::Doubled,
        '<' | '>' => Shape::Flag,
        '/' | '\\' => Shape::LeanRight,
        ']' | '}' => Shape::Box,
        _ => return None,
    })
}

pub fn read(p: &Page) -> Made<Graph> {
    let mut x = Steps::default();
    x.g.title = p.title.clone();
    // Words of a step or a note that go on in the next line.
    let mut step: Option<(Vec<String>, Option<[u8; 3]>, usize)> = None;
    let mut note: Option<(Option<usize>, Vec<String>, usize)> = None;
    for l in &p.lines {
        let mut t = l.text.as_str();
        x.g.check(l.no)?;
        if let Some((to, lines, _)) = &mut note {
            if t.replace(' ', "").eq_ignore_ascii_case("endnote") {
                let (to, text) = (*to, lines.join("\n"));
                remark(&mut x, text, to);
                note = None;
            } else {
                lines.push(words(t));
            }
            continue;
        }
        if let Some((lines, fill, _)) = &mut step {
            let end = t.chars().last().and_then(shaped);
            lines.push(words(if end.is_some() { &t[..t.len() - 1] } else { t }));
            if let Some(s) = end {
                let (text, fill) = (lines.join("\n"), *fill);
                x.add(text, s, fill);
                step = None;
            }
            continue;
        }
        if x.open.len() > 60 {
            return l.bad("parts stand in each other more than 60 times");
        }
        // The first step of a loop can stand in its line.
        if let Some(r) = t.strip_prefix("repeat ").map(str::trim).filter(|r| r.starts_with(':')) {
            begin(&mut x, l.no);
            t = r;
        }
        let (word, rest) = t.split_once(char::is_whitespace).unwrap_or((t, ""));
        let rest = rest.trim();
        // `if(` and `while(` may stand without a space.
        let word = word.split('(').next().unwrap_or("");
        let asked = brackets(t);
        let after = |k: &str| {
            asked
                .iter()
                .find(|a| a.0.trim_start_matches(')').trim() == k)
                .map_or("", |a| a.1.as_str())
        };
        if let Some(i) = t.find(':').filter(|i| *i == 0 || t.starts_with('#')) {
            let fill = colour(&t[..i]).or_else(|| colour(t[..i].trim_start_matches('#')));
            let body = &t[i + 1..];
            // Words about the kind of a step stand behind its last sign.
            let body = body
                .split_once(";<<")
                .or(body.split_once("; <<"))
                .map_or(body, |b| &body[..=b.0.len()]);
            match body.chars().last().and_then(shaped) {
                Some(s) => {
                    x.add(words(&body[..body.len() - 1]), s, fill);
                }
                None => step = Some((vec![words(body)], fill, l.no)),
            }
            continue;
        }
        if t.starts_with("(*)") || t.contains("-->") {
            return l.bad("the older grammar with (*) and --> is not supported; “start” and “:step;” are");
        }
        if t.starts_with('|') {
            return l.bad("lanes are not supported; “partition” is");
        }
        if t.starts_with("->") || t.starts_with("-[") {
            let Some((head, text)) = t.split_once('>') else {
                return l.bad("“->” is missing");
            };
            let style = head
                .split_once('[')
                .and_then(|h| h.1.split_once(']'))
                .map_or("", |h| h.0);
            for e in &mut x.ends {
                let w = words(text.trim_end_matches(';'));
                if !w.is_empty() {
                    e.label = w;
                }
                for s in style.split([',', ';']) {
                    match s.trim() {
                        "dashed" | "dotted" => e.dashed = true,
                        c => e.colour = colour(c).or_else(|| colour(c.trim_start_matches('#'))).or(e.colour),
                    }
                }
            }
            continue;
        }
        match word {
            "start" => {
                x.ends.clear();
                x.add(String::new(), Shape::Start, None);
                continue;
            }
            "stop" | "end" if rest.is_empty() => {
                x.add(String::new(), Shape::End, None);
                x.ends.clear();
                continue;
            }
            "kill" | "detach" => {
                x.ends.clear();
                continue;
            }
            "if" | "while" | "switch" => {
                let Some(q) = asked.first() else {
                    return l.bad(format!("the question behind “{word}” stands in ( )"));
                };
                let d = x.ask(&q.1);
                match word {
                    "if" => {
                        // `if (a) is (b) then` and `if (a) then (b)` name the branch.
                        let yes = [after("then"), after("is"), after("equals")]
                            .into_iter()
                            .find(|w| !w.is_empty());
                        x.ends = vec![End::new(d, yes.unwrap_or(""))];
                        x.open.push((Block::If(d, vec![], false), l.no));
                    }
                    "while" => {
                        x.ends = vec![End::new(d, after("is"))];
                        x.open.push((Block::While(d, vec![]), l.no));
                    }
                    _ => {
                        x.ends.clear();
                        x.open.push((Block::Switch(d, vec![]), l.no));
                    }
                }
                continue;
            }
            "case" => {
                let ends = std::mem::take(&mut x.ends);
                let Some((Block::Switch(d, out), _)) = x.open.last_mut() else {
                    return l.bad("“case” stands outside of “switch”");
                };
                out.extend(ends);
                x.ends = vec![End::new(*d, asked.first().map_or("", |a| a.1.as_str()))];
                continue;
            }
            "elseif" | "else" => {
                let ends = std::mem::take(&mut x.ends);
                let Some((Block::If(d, out, done), _)) = x.open.last_mut() else {
                    return l.bad(format!("“{word}” stands outside of “if”"));
                };
                if *done {
                    return l.bad(format!("“{word}” stands behind the last branch"));
                }
                out.extend(ends);
                let from = *d;
                if word == "else" && !rest.starts_with("if") {
                    *done = true;
                    x.ends = vec![End::new(from, asked.first().map_or("", |a| a.1.as_str()))];
                    continue;
                }
                let Some(q) = asked.first() else {
                    return l.bad("the question behind “elseif” stands in ( )");
                };
                x.ends = vec![End::new(from, "")];
                let next = x.ask(&q.1);
                if let Some((Block::If(d, ..), _)) = x.open.last_mut() {
                    *d = next;
                }
                x.ends = vec![End::new(next, after("then"))];
                continue;
            }
            "endif" | "endswitch" | "endwhile" | "endfork" | "endsplit" | "endgroup" | "end" | "}" => {
                let what = match word {
                    "}" => "}".to_owned(),
                    w => format!("{}{rest}", if w == "end" { "" } else { &w[3..] }),
                };
                close(&mut x, l, &what, asked.first().map_or("", |a| a.1.as_str()))?;
                continue;
            }
            "repeat" => {
                if !rest.starts_with("while") {
                    begin(&mut x, l.no);
                    continue;
                }
                let Some((Block::Repeat(first, out), _)) = x.open.pop() else {
                    return l.bad("“repeat while” without “repeat” before it");
                };
                let d = x.ask(asked.first().map_or("", |a| a.1.as_str()));
                x.ends = vec![End::new(d, after("is"))];
                x.lead(first);
                x.ends = vec![End::new(d, after("not"))];
                x.ends.extend(out);
                continue;
            }
            "break" => {
                let ends = std::mem::take(&mut x.ends);
                let around = x.open.iter_mut().rev().find_map(|b| match &mut b.0 {
                    Block::While(_, out) | Block::Repeat(_, out) => Some(out),
                    _ => None,
                });
                match around {
                    Some(out) => out.extend(ends),
                    None => return l.bad("“break” stands outside of a loop"),
                }
                continue;
            }
            "fork" | "split" => {
                if rest == "again" {
                    let ends = std::mem::take(&mut x.ends);
                    let Some((Block::Fork(d, out), _)) = x.open.last_mut() else {
                        return l.bad(format!("“{word} again” without “{word}” before it"));
                    };
                    out.extend(ends);
                    x.ends = vec![End::new(*d, "")];
                } else {
                    let d = x.add(String::new(), Shape::Bar, None);
                    x.open.push((Block::Fork(d, vec![]), l.no));
                }
                continue;
            }
            "partition" | "group" | "package" | "rectangle" | "card" => {
                let (head, _, fill) = extras(rest.trim_end_matches('{'));
                x.g.sets.push(Set {
                    label: words(&head),
                    parent: x.frame,
                    look: Look {
                        fill,
                        ..Default::default()
                    },
                    ..Default::default()
                });
                x.open.push((Block::Part(x.frame), l.no));
                x.frame = Some(x.g.sets.len() - 1);
                continue;
            }
            "note" | "floating" => {
                let rest = rest.strip_prefix("note").map_or(rest, str::trim);
                let to = x.last.filter(|_| word == "note");
                match rest.split_once(':') {
                    Some((_, w)) => remark(&mut x, words(w), to),
                    None => note = Some((to, vec![], l.no)),
                }
                continue;
            }
            _ => {}
        }
        return l.bad(format!(
            "“{}” is not understood in an activity",
            t.chars().take(40).collect::<String>()
        ));
    }
    let missing = step
        .map(|s| (s.2, "“;” is missing for the step that begins here"))
        .or(note.map(|n| (n.2, "“end note” is missing for what begins here")))
        .or(x.open.last().map(|o| (o.1, "what begins here has no end")));
    if let Some((no, m)) = missing {
        return Err(trouble(no, 0, m));
    }
    Ok(x.g)
}
/// Begins a loop that asks at its end.
fn begin(x: &mut Steps, no: usize) {
    let d = x.ask("");
    x.open.push((Block::Repeat(d, vec![]), no));
}
fn remark(x: &mut Steps, text: String, to: Option<usize>) {
    // Beside its step.
    let same = to.map(|i| *x.g.nodes[i].same.get_or_insert(i));
    x.g.nodes.push(Node {
        label: text,
        shape: Shape::Note,
        same,
        frame: to.map_or(x.frame, |i| x.g.nodes[i].frame),
        ..Default::default()
    });
    if let Some(i) = to {
        x.g.edges.push(tie(x.g.nodes.len() - 1, i));
    }
}
fn close(x: &mut Steps, l: &Line, what: &str, words: &str) -> Made<()> {
    let ends = std::mem::take(&mut x.ends);
    let Some((b, _)) = x.open.pop() else {
        return l.bad("nothing is open that could end here");
    };
    let what = what
        .split(['(', '{', ' '])
        .next()
        .filter(|w| !w.is_empty())
        .unwrap_or(what);
    match (b, what) {
        (Block::If(d, out, done), "if") => {
            x.ends = out;
            x.ends.extend(ends);
            if !done {
                x.ends.push(End::new(d, ""));
            }
        }
        (Block::Switch(_, out), "switch") => {
            x.ends = out;
            x.ends.extend(ends);
        }
        (Block::While(d, out), "while") => {
            x.ends = ends;
            x.lead(d);
            x.ends = vec![End::new(d, words)];
            x.ends.extend(out);
        }
        (Block::Fork(_, out), "fork" | "split" | "merge") => {
            x.ends = out;
            x.ends.extend(ends);
            if !x.ends.is_empty() {
                x.add(
                    String::new(),
                    if what == "merge" { Shape::Diamond } else { Shape::Bar },
                    None,
                );
            }
        }
        (Block::Part(before), "}" | "group") => {
            x.ends = ends;
            x.frame = before;
        }
        _ => return l.bad("something else is still open here"),
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn questions_and_answers_are_read() {
        let b = brackets("if (is (a) ok?) then (yes)");
        assert_eq!(b, [("if".into(), "is (a) ok?".into()), ("then".into(), "yes".into())]);
        assert!(brackets("if (a").is_empty());
    }
}
