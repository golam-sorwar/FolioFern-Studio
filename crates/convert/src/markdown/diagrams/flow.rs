//! Flowcharts, decision trees, organisation charts and networks in the Mermaid grammar.
use super::{
    graph::{Edge, Graph, Look, Node, Set, Shape, Tip, Trace},
    layers::{At, Way},
    mermaid::{label, look},
};
use crate::markdown::board::{trouble, Made};
use std::collections::HashMap;

/// Reads letters one after the other and knows where they stand.
pub struct Reader<'a> {
    text: &'a str,
    pub at: usize,
}
impl<'a> Reader<'a> {
    pub fn new(text: &'a str) -> Self {
        Self { text, at: 0 }
    }
    pub fn rest(&self) -> &'a str {
        &self.text[self.at..]
    }
    pub fn peek(&self) -> Option<char> {
        self.rest().chars().next()
    }
    pub fn next(&mut self) -> Option<char> {
        let c = self.peek()?;
        self.at += c.len_utf8();
        Some(c)
    }
    pub fn eat(&mut self, t: &str) -> bool {
        let yes = self.rest().starts_with(t);
        if yes {
            self.at += t.len();
        }
        yes
    }
    pub fn while_(&mut self, f: impl Fn(char) -> bool) -> &'a str {
        let from = self.at;
        while self.peek().is_some_and(&f) {
            self.next();
        }
        &self.text[from..self.at]
    }
    pub fn blank(&mut self) {
        self.while_(|c| c == ' ' || c == '\t' || c == '\r');
    }
    /// Everything up to a mark, which is taken too.
    pub fn until(&mut self, end: &str) -> Option<&'a str> {
        let i = self.rest().find(end)?;
        let t = &self.rest()[..i];
        self.at += i + end.len();
        Some(t)
    }
    pub fn line(&mut self) -> &'a str {
        self.while_(|c| c != '\n').trim()
    }
    /// Line and column of a place.
    pub fn place(&self, at: usize) -> (usize, usize) {
        let before = &self.text[..at.min(self.text.len())];
        let line = before.matches('\n').count();
        let start = before.rfind('\n').map_or(0, |i| i + 1);
        (line, before[start..].chars().count())
    }
    pub fn bad<T>(&self, at: usize, message: impl Into<String>) -> Made<T> {
        let (l, c) = self.place(at);
        Err(trouble(l, c, message))
    }
}

pub fn way(t: &str) -> Option<Way> {
    Some(match t.trim() {
        "TB" | "TD" | "v" => Way::Down,
        "BT" | "^" => Way::Up,
        "LR" | ">" => Way::Right,
        "RL" | "<" => Way::Left,
        _ => return None,
    })
}
/// Shapes by the names of the long notation.
fn named(s: &str) -> Option<Shape> {
    Some(match s {
        "rect" | "proc" | "process" | "rectangle" => Shape::Box,
        "rounded" | "event" => Shape::Round,
        "stadium" | "pill" | "terminal" => Shape::Pill,
        "subproc" | "subprocess" | "subroutine" | "framed-rectangle" | "fr-rect" => Shape::Doubled,
        "cyl" | "cylinder" | "database" | "db" => Shape::Cylinder,
        "circle" | "circ" => Shape::Circle,
        "dbl-circ" | "double-circle" => Shape::Rings,
        "odd" => Shape::Flag,
        "diam" | "diamond" | "decision" | "question" => Shape::Diamond,
        "hex" | "hexagon" | "prepare" => Shape::Hexagon,
        "lean-r" | "lean-right" | "in-out" => Shape::LeanRight,
        "lean-l" | "lean-left" | "out-in" => Shape::LeanLeft,
        "trap-b" | "trapezoid" | "trapezoid-bottom" | "priority" => Shape::Narrow,
        "trap-t" | "trapezoid-top" | "inv-trapezoid" | "manual" => Shape::Wide,
        "doc" | "document" => Shape::Document,
        "cloud" => Shape::Cloud,
        "notch-rect" | "card" | "notched-rectangle" => Shape::Note,
        "tri" | "triangle" | "extract" => Shape::Triangle,
        "das" | "h-cyl" | "horizontal-cylinder" | "direct-access-storage" => Shape::Queue,
        "sm-circ" | "small-circle" | "start" => Shape::Start,
        "fr-circ" | "framed-circle" | "stop" => Shape::End,
        "f-circ" | "filled-circle" | "junction" => Shape::Dot,
        "fork" | "join" => Shape::Bar,
        "text" => Shape::Bare,
        _ => return None,
    })
}

struct Flow<'a> {
    r: Reader<'a>,
    g: Graph,
    ids: HashMap<String, usize>,
    /// Frames by their name, and those that are open.
    sets: HashMap<String, usize>,
    open: Vec<(usize, usize)>,
    classes: HashMap<String, Look>,
    worn: Vec<(usize, String)>,
    worn_sets: Vec<(usize, String)>,
    styled: Vec<(usize, Look)>,
    lines: Vec<(Option<usize>, Look)>,
    notes: Vec<(usize, usize, String)>,
}

/// `source` holds everything behind the first line; places count from its beginning.
pub fn read(source: &str, way: Way) -> Made<(Graph, Vec<(usize, usize, String)>)> {
    let mut f = Flow {
        r: Reader::new(source),
        g: Graph {
            way,
            ..Default::default()
        },
        ids: HashMap::new(),
        sets: HashMap::new(),
        open: vec![],
        classes: HashMap::new(),
        worn: vec![],
        worn_sets: vec![],
        styled: vec![],
        lines: vec![],
        notes: vec![],
    };
    loop {
        f.r.while_(|c| c.is_whitespace() || c == ';');
        if f.r.peek().is_none() {
            break;
        }
        f.statement()?;
        let line = f.r.place(f.r.at).0;
        f.g.check(line)?;
    }
    if let Some((_, at)) = f.open.last() {
        return f.r.bad(*at, "this subgraph has no end");
    }
    f.dress();
    // Names of frames may be used before the frame begins.
    f.settle();
    if f.g.nodes.is_empty() {
        return Err(trouble(0, 0, "there are no boxes to draw"));
    }
    Ok((f.g, f.notes))
}
impl Flow<'_> {
    fn note(&mut self, at: usize, m: impl Into<String>) {
        let (l, c) = self.r.place(at);
        self.notes.push((l, c, m.into()));
    }
    fn keyword(&mut self, k: &str) -> bool {
        let r = self.r.rest();
        let yes = r.strip_prefix(k).is_some_and(|t| t.starts_with([' ', '\t']));
        if yes {
            self.r.at += k.len();
            self.r.blank();
        }
        yes
    }
    fn css(&mut self, css: &str, at: usize) -> Look {
        let (l, odd) = look(css);
        for o in odd {
            self.note(at, format!("the style “{o}” is not used"));
        }
        l
    }
    fn statement(&mut self) -> Made<()> {
        let at = self.r.at;
        if self.r.eat("%%") {
            self.r.line();
            return Ok(());
        }
        let alone = |r: &str, k: &str| {
            r.strip_prefix(k)
                .is_some_and(|t| t.is_empty() || t.starts_with(['\n', '\r', ' ', ';', '\t']))
        };
        if alone(self.r.rest(), "subgraph") {
            self.r.at += 8;
            self.r.blank();
            return self.frame(at);
        }
        if alone(self.r.rest(), "end") {
            self.r.at += 3;
            if self.open.pop().is_none() {
                return self
                    .r
                    .bad(at, "“end” without a subgraph; as a name it needs a capital letter");
            }
            return Ok(());
        }
        if self.keyword("direction") {
            let word = self.r.while_(|c| c.is_ascii_alphabetic());
            let Some(w) = way(word) else {
                return self.r.bad(at, "a direction is TB, BT, LR or RL");
            };
            match self.open.last() {
                Some((s, _)) => self.g.sets[*s].way = Some(w),
                None => self.g.way = w,
            }
            return Ok(());
        }
        if self.keyword("classDef") {
            let names = self.r.while_(|c| !c.is_whitespace());
            let css = self.r.while_(|c| c != '\n' && c != ';').trim();
            let l = self.css(css, at);
            for n in names.split(',') {
                self.classes.insert(n.to_owned(), l);
            }
            return Ok(());
        }
        if self.keyword("class") {
            let names = self.r.while_(|c| !matches!(c, ' ' | '\t' | '\n'));
            let class = self.r.while_(|c| c != '\n' && c != ';').trim().to_owned();
            for n in names.split(',') {
                self.wear(n.trim(), &class);
            }
            return Ok(());
        }
        if self.keyword("style") {
            let names = self.r.while_(|c| !c.is_whitespace());
            let css = self.r.while_(|c| c != '\n' && c != ';').trim();
            let l = self.css(css, at);
            for n in names.split(',') {
                match self.sets.get(n) {
                    Some(s) => self.g.sets[*s].look.over(&l),
                    None => {
                        let i = self.node(n);
                        self.styled.push((i, l));
                    }
                }
            }
            return Ok(());
        }
        if self.keyword("linkStyle") {
            let which = self
                .r
                .while_(|c| c.is_ascii_digit() || c == ',' || c.is_ascii_alphabetic());
            let css = self.r.while_(|c| c != '\n' && c != ';').trim();
            let css = css.strip_prefix("interpolate").map_or(css, |c| {
                let c = c.trim_start();
                c.split_once(' ').map_or("", |c| c.1)
            });
            let l = self.css(css, at);
            for w in which.split(',') {
                match (w, w.parse::<usize>()) {
                    ("default", _) => self.lines.push((None, l)),
                    (_, Ok(n)) => self.lines.push((Some(n), l)),
                    _ => return self.r.bad(at, "linkStyle needs the number of a line, or default"),
                }
            }
            return Ok(());
        }
        if self.keyword("click") {
            self.r.line();
            self.note(at, "links and scripts of a diagram are not followed");
            return Ok(());
        }
        self.chain()
    }
    fn frame(&mut self, at: usize) -> Made<()> {
        let head = self.r.while_(|c| c != '\n' && c != ';').trim();
        let (id, name) = match head.find('[') {
            Some(i) if head.ends_with(']') && !head.starts_with('"') => {
                (head[..i].trim(), &head[i + 1..head.len() - 1])
            }
            _ => (head.trim_matches('"'), head),
        };
        let id = if id.is_empty() { format!("#{at}") } else { id.to_owned() };
        let name = self.text(name, at);
        let s = match self.sets.get(&id) {
            Some(s) => *s,
            None => {
                self.g.sets.push(Set::default());
                self.g.sets.len() - 1
            }
        };
        if self.open.len() >= 30 {
            return self.r.bad(at, "subgraphs stand in each other more than 30 times");
        }
        if self.open.iter().any(|o| o.0 == s) {
            return self.r.bad(at, "a subgraph can't stand in itself");
        }
        self.sets.insert(id, s);
        let own = &mut self.g.sets[s];
        own.label = name;
        if own.parent.is_none() {
            let parent = self.open.last().map(|o| o.0);
            // Opened a second time inside of its own child, it would hold itself.
            let mut p = parent;
            let mut fine = true;
            for _ in 0..40 {
                match p {
                    Some(q) if q == s => fine = false,
                    Some(q) => p = self.g.sets[q].parent,
                    None => break,
                }
            }
            if fine {
                self.g.sets[s].parent = parent;
            }
        }
        self.open.push((s, at));
        Ok(())
    }
    fn text(&mut self, t: &str, at: usize) -> String {
        let mut t = label(t);
        // Pictures from a font of signs are not part of this program.
        while let Some(i) = t.find(":fa-") {
            let from = t[..i]
                .rfind(|c: char| !c.is_ascii_alphabetic())
                .map_or(0, |j| j + t[j..].chars().next().map_or(1, char::len_utf8));
            let end = t[i + 1..]
                .find(|c: char| !(c.is_ascii_alphanumeric() || c == '-'))
                .map_or(t.len(), |e| i + 1 + e);
            self.note(at, format!("the sign “{}” is left out", &t[i + 1..end]));
            t = format!("{}{}", &t[..from], t[end..].trim_start());
        }
        t.trim().to_owned()
    }
    fn node(&mut self, id: &str) -> usize {
        let frame = self.open.last().map(|o| o.0);
        if let Some(i) = self.ids.get(id) {
            // A box belongs to the first frame that names it.
            let n = &mut self.g.nodes[*i];
            if n.frame.is_none() {
                n.frame = frame;
            }
            return *i;
        }
        self.g.nodes.push(Node {
            label: id.to_owned(),
            frame,
            ..Default::default()
        });
        self.ids.insert(id.to_owned(), self.g.nodes.len() - 1);
        self.g.nodes.len() - 1
    }
    fn wear(&mut self, id: &str, class: &str) {
        match self.sets.get(id) {
            Some(s) => self.worn_sets.push((*s, class.to_owned())),
            None => {
                let i = self.node(id);
                self.worn.push((i, class.to_owned()));
            }
        }
    }
    fn id(&mut self) -> &str {
        let from = self.r.at;
        while let Some(c) = self.r.peek() {
            let next = self.r.rest()[c.len_utf8()..].chars().next();
            let ok = match c {
                '-' => !matches!(next, Some('-' | '>' | '.') | None) && self.r.at > from,
                '=' => next != Some('=') && self.r.at > from,
                '.' => true,
                _ => {
                    c.is_alphanumeric()
                        || matches!(c, '_' | '$' | '%' | '\'' | '*' | '+' | '?' | '!' | '#' | '/' | '\\')
                        || !c.is_ascii()
                }
            };
            if !ok || c.is_whitespace() {
                break;
            }
            self.r.next();
        }
        &self.r.text[from..self.r.at]
    }
    /// A box with its shape and class, or the name of a frame.
    fn unit(&mut self) -> Made<At> {
        let at = self.r.at;
        let id = self.id().to_owned();
        if id.is_empty() {
            let what = self.r.peek().map_or("the end".into(), |c| format!("“{c}”"));
            return self.r.bad(at, format!("a box is expected here, not {what}"));
        }
        if let Some(s) = self.sets.get(&id) {
            if !matches!(self.r.peek(), Some('[' | '(' | '{' | '>')) {
                return Ok(At::Frame(*s));
            }
        }
        let i = self.node(&id);
        let open = self.r.at;
        const SHAPES: [(&str, &[(&str, Shape)]); 13] = [
            ("(((", &[(")))", Shape::Rings)]),
            ("((", &[("))", Shape::Circle)]),
            ("([", &[("])", Shape::Pill)]),
            ("(-", &[("-)", Shape::Ellipse)]),
            ("(", &[(")", Shape::Round)]),
            ("[[", &[("]]", Shape::Doubled)]),
            ("[(", &[(")]", Shape::Cylinder)]),
            ("[/", &[("/]", Shape::LeanRight), ("\\]", Shape::Narrow)]),
            ("[\\", &[("\\]", Shape::LeanLeft), ("/]", Shape::Wide)]),
            ("[", &[("]", Shape::Box)]),
            ("{{", &[("}}", Shape::Hexagon)]),
            ("{", &[("}", Shape::Diamond)]),
            (">", &[("]", Shape::Flag)]),
        ];
        if self.r.eat("@{") {
            let Some(body) = self.r.until("}") else {
                return self.r.bad(open, "“}” is missing");
            };
            self.long(i, body, open)?;
        } else if let Some((_, ends)) = SHAPES.iter().find(|s| self.r.eat(s.0)) {
            self.r.while_(|c| c == ' ');
            let quoted = self.r.peek() == Some('"');
            let text = if quoted {
                self.r.next();
                let Some(t) = self.r.until("\"") else {
                    return self.r.bad(open, "a quotation mark is missing");
                };
                self.r.while_(|c| c.is_whitespace());
                format!("\"{t}\"")
            } else {
                let line = self.r.rest().lines().next().unwrap_or("");
                let end = ends.iter().filter_map(|e| line.find(e.0)).min();
                let Some(end) = end else {
                    return self.r.bad(open, format!("“{}” is missing", ends[0].0));
                };
                let t = line[..end].to_owned();
                self.r.at += end;
                t
            };
            let Some(shape) = ends.iter().find(|e| self.r.eat(e.0)).map(|e| e.1) else {
                return self.r.bad(self.r.at, format!("“{}” is missing", ends[0].0));
            };
            let text = self.text(&text, open);
            let n = &mut self.g.nodes[i];
            n.label = text;
            n.shape = shape;
        }
        while self.r.eat(":::") {
            let c = self
                .r
                .while_(|c| c.is_alphanumeric() || c == '_' || c == '-')
                .to_owned();
            self.worn.push((i, c));
        }
        Ok(At::Item(i))
    }
    /// `@{ shape: rounded, label: "Words" }`
    fn long(&mut self, i: usize, body: &str, at: usize) -> Made<()> {
        let mut rest = body.trim();
        while let Some((k, v)) = rest.split_once(':') {
            let v = v.trim_start();
            let (value, tail) = match v.strip_prefix('"').and_then(|q| q.split_once('"')) {
                Some((a, b)) => (a, b),
                None => {
                    let e = v.find([',', '\n']).unwrap_or(v.len());
                    (&v[..e], &v[e..])
                }
            };
            let value = value.trim();
            match k.trim() {
                "shape" => match named(value) {
                    Some(s) => self.g.nodes[i].shape = s,
                    None => return self.r.bad(at, format!("the shape “{value}” is not supported")),
                },
                "label" => self.g.nodes[i].label = label(value),
                k @ ("img" | "icon") => {
                    return self.r.bad(at, format!("boxes with “{k}” are not supported"));
                }
                k => self.note(at, format!("the setting “{k}” is not used")),
            }
            rest = tail.trim_start_matches([',', '\n', ' ', '\r', '\t']);
        }
        Ok(())
    }
    fn units(&mut self) -> Made<Vec<At>> {
        let mut out = vec![self.unit()?];
        loop {
            let keep = self.r.at;
            self.r.blank();
            if !self.r.eat("&") {
                self.r.at = keep;
                return Ok(out);
            }
            self.r.while_(|c| c.is_whitespace());
            out.push(self.unit()?);
        }
    }
    fn chain(&mut self) -> Made<()> {
        // A line may have a name of its own, which only animations use.
        let start = self.r.at;
        if self.r.rest().lines().next().is_some_and(|l| {
            l.split_once("@{")
                .is_some_and(|(id, b)| (b.contains("animat") || b.contains("curve")) && !id.contains([' ', '[', '(']))
        }) {
            self.r.line();
            self.note(start, "movement of lines is not drawn");
            return Ok(());
        }
        let mut from = self.units()?;
        loop {
            self.r.blank();
            match self.r.peek() {
                None | Some('\n' | ';') => return Ok(()),
                _ => {}
            }
            if self.r.rest().starts_with("%%") {
                self.r.line();
                return Ok(());
            }
            let at = self.r.at;
            let Some(mut e) = self.link()? else {
                let c = self.r.peek().unwrap_or(' ');
                return self.r.bad(
                    at,
                    format!("“{c}” is not expected here; a line looks like --> or --- or -.->"),
                );
            };
            // The next box may stand on the next line.
            self.r.while_(|c| c.is_whitespace());
            let to = self.units()?;
            for a in &from {
                for b in &to {
                    (e.from, e.to) = (*a, *b);
                    self.g.edges.push(e.clone());
                    let line = self.r.place(at).0;
                    self.g.check(line)?;
                }
            }
            from = to;
        }
    }
    fn link(&mut self) -> Made<Option<Edge>> {
        let at = self.r.at;
        // The name of a line: `e1@-->`.
        let rest = self.r.rest();
        if let Some(i) = rest.find('@') {
            let fine = i > 0 && rest[..i].chars().all(|c| c.is_alphanumeric() || c == '_');
            if fine && rest[i + 1..].starts_with(['-', '=', '<', '~', 'x', 'o']) {
                self.r.at += i + 1;
            }
        }
        let mut e = Edge::new(At::Item(0), At::Item(0));
        e.tips[1] = Tip::None;
        let sign = |c: Option<char>| match c {
            Some('>') | Some('<') => Some(Tip::Arrow),
            Some('x') => Some(Tip::Cross),
            Some('o') => Some(Tip::Ball),
            _ => None,
        };
        let r = self.r.rest();
        let body = r.strip_prefix(['<', 'x', 'o']).unwrap_or(r);
        if !["--", "==", "-.", "~~~"].iter().any(|b| body.starts_with(b)) {
            self.r.at = at;
            return Ok(None);
        }
        if body.len() < r.len() {
            e.tips[0] = sign(self.r.next()).unwrap_or_default();
        }
        if self.r.rest().starts_with('~') {
            self.r.while_(|c| c == '~');
            e.trace = Trace::Hidden;
            return Ok(Some(e));
        }
        // What the line is made of, and how it ends.
        let (mark, words): (char, bool) = if self.r.eat("-.") {
            e.trace = Trace::Dashed;
            let dots = 1 + self.r.while_(|c| c == '.').len();
            if self.r.eat("-") {
                e.span = dots;
                ('.', false)
            } else {
                ('.', true)
            }
        } else {
            let c = self.r.peek().unwrap_or('-');
            let n = self.r.while_(|x| x == c).len();
            if c == '=' {
                e.trace = Trace::Thick;
            }
            let tipped = matches!(self.r.peek(), Some('>' | 'x' | 'o'));
            e.span = if tipped { n - 1 } else { n.saturating_sub(2) }.max(1);
            (c, n == 2 && !tipped)
        };
        if !words {
            if let Some(t) = sign(self.r.peek().filter(|c| *c != '<')) {
                self.r.next();
                e.tips[1] = t;
            }
        } else {
            let rest = self.r.rest();
            let line = rest.lines().next().unwrap_or("");
            let quoted = line.trim_start().starts_with('"');
            let from = if quoted {
                let i = rest.find('"').unwrap_or(0);
                rest[i + 1..].find('"').map_or(0, |j| i + j + 2)
            } else {
                0
            };
            let area = if quoted { rest } else { line };
            let end = match mark {
                '.' => area[from..].find(".-").map(|i| i + from),
                c => {
                    let two: String = [c, c].iter().collect();
                    let mut found = None;
                    let mut i = from;
                    while let Some(j) = area[i..].find(&two) {
                        let k = i + j;
                        let tail = area[k..].trim_start_matches(c);
                        let n = area[k..].len() - tail.len();
                        if n > 2 || tail.starts_with(['>', 'x', 'o']) {
                            found = Some(k);
                            break;
                        }
                        i = k + n;
                    }
                    found
                }
            };
            let Some(end) = end else {
                return self.r.bad(at, "this line has words but no end, such as -->");
            };
            let t = area[..end].to_owned();
            e.label = self.text(&t, at);
            self.r.at += end;
            if mark == '.' {
                e.span = self.r.while_(|c| c == '.').len().max(1);
                self.r.eat("-");
            } else {
                let n = self.r.while_(|c| c == mark).len();
                let tipped = matches!(self.r.peek(), Some('>' | 'x' | 'o'));
                e.span = if tipped {
                    n.saturating_sub(1)
                } else {
                    n.saturating_sub(2)
                }
                .max(1);
            }
            if let Some(t) = sign(self.r.peek().filter(|c| *c != '<')) {
                self.r.next();
                e.tips[1] = t;
            }
        }
        e.span = e.span.min(20);
        self.r.blank();
        if self.r.eat("|") {
            let Some(t) = self.r.until("|") else {
                return self.r.bad(at, "“|” is missing behind the words of this line");
            };
            let t = t.to_owned();
            e.label = self.text(&t, at);
        }
        Ok(Some(e))
    }
    /// Classes, then styles of single boxes and lines.
    fn dress(&mut self) {
        let usual = self.classes.get("default").copied();
        for n in &mut self.g.nodes {
            if let Some(l) = &usual {
                n.look.over(l);
            }
        }
        for (i, c) in &self.worn {
            if let Some(l) = self.classes.get(c) {
                self.g.nodes[*i].look.over(l);
            }
        }
        for (i, c) in &self.worn_sets {
            if let Some(l) = self.classes.get(c) {
                self.g.sets[*i].look.over(l);
            }
        }
        for (i, l) in &self.styled {
            self.g.nodes[*i].look.over(l);
        }
        for (i, l) in &self.lines {
            for (k, e) in self.g.edges.iter_mut().enumerate() {
                if i.is_none_or(|i| i == k) {
                    e.look.over(l);
                }
            }
        }
    }
    /// Lines to a box that has the name of a frame mean the frame.
    fn settle(&mut self) {
        let twins: HashMap<usize, usize> = self
            .sets
            .iter()
            .filter_map(|(id, s)| Some((*self.ids.get(id)?, *s)))
            .collect();
        if !twins.is_empty() {
            for e in &mut self.g.edges {
                for a in [&mut e.from, &mut e.to] {
                    if let At::Item(i) = a {
                        if let Some(s) = twins.get(i) {
                            *a = At::Frame(*s);
                        }
                    }
                }
            }
            let mut to = vec![];
            let mut kept = vec![];
            for (i, n) in std::mem::take(&mut self.g.nodes).into_iter().enumerate() {
                to.push(kept.len());
                if !twins.contains_key(&i) {
                    kept.push(n);
                }
            }
            self.g.nodes = kept;
            for e in &mut self.g.edges {
                for a in [&mut e.from, &mut e.to] {
                    if let At::Item(i) = a {
                        *i = to[*i];
                    }
                }
            }
        }
    }
}
