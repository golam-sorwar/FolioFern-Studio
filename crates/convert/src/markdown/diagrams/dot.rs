//! Graphs in the DOT language. Boxes are always placed in ranks.
use super::{
    graph::{Edge, Graph, Look, Node, Set, Shape, Tip, Trace},
    layers::{At, Way},
    mermaid::LONGEST,
};
use crate::markdown::board::{colour, raw, trouble, Made};
use std::collections::{BTreeMap, HashMap};

#[derive(Debug, Clone, PartialEq)]
enum Word {
    /// A name, and whether it stood in quotes.
    Id(String, bool),
    /// Words in `<…>`.
    Html(String),
    Sign(char),
    /// `->` or `--`.
    Join(bool),
}
#[derive(Debug, Clone)]
struct Token {
    word: Word,
    line: usize,
    column: usize,
}
fn split(source: &str) -> Made<Vec<Token>> {
    let mut out: Vec<Token> = vec![];
    let mut chars = source.chars().peekable();
    let (mut line, mut column) = (0usize, 0usize);
    let mut fresh = true;
    macro_rules! next {
        () => {{
            let c = chars.next();
            if c == Some('\n') {
                line += 1;
                column = 0;
                fresh = true;
            } else if c.is_some() {
                column += 1;
            }
            c
        }};
    }
    while let Some(c) = chars.peek().copied() {
        let at = (line, column);
        let mut put = |word| {
            out.push(Token {
                word,
                line: at.0,
                column: at.1,
            })
        };
        if c.is_whitespace() {
            next!();
            continue;
        }
        // Lines of a preprocessor are comments.
        if c == '#' && fresh {
            while chars.peek().is_some_and(|c| *c != '\n') {
                next!();
            }
            continue;
        }
        fresh = false;
        match c {
            '/' => {
                next!();
                match next!() {
                    Some('/') => {
                        while chars.peek().is_some_and(|c| *c != '\n') {
                            next!();
                        }
                    }
                    Some('*') => {
                        let mut last = ' ';
                        loop {
                            match next!() {
                                Some('/') if last == '*' => break,
                                Some(c) => last = c,
                                None => return Err(trouble(at.0, at.1, "this comment has no end")),
                            }
                        }
                    }
                    _ => return Err(trouble(at.0, at.1, "“/” is not expected here")),
                }
            }
            '"' => {
                next!();
                let mut t = String::new();
                loop {
                    match next!() {
                        Some('"') => break,
                        Some('\\') => match chars.peek().copied() {
                            Some('"') => {
                                next!();
                                t.push('"');
                            }
                            Some('\n') => {
                                next!();
                            }
                            _ => t.push('\\'),
                        },
                        Some(c) => t.push(c),
                        None => return Err(trouble(at.0, at.1, "a quotation mark is missing")),
                    }
                }
                put(Word::Id(t, true));
            }
            '<' => {
                next!();
                let (mut depth, mut t) = (1usize, String::new());
                loop {
                    match next!() {
                        Some('<') => {
                            depth += 1;
                            t.push('<');
                        }
                        Some('>') => {
                            depth -= 1;
                            if depth == 0 {
                                break;
                            }
                            t.push('>');
                        }
                        Some(c) => t.push(c),
                        None => return Err(trouble(at.0, at.1, "“>” is missing")),
                    }
                }
                put(Word::Html(t));
            }
            '-' => {
                next!();
                match chars.peek() {
                    Some('>') => {
                        next!();
                        put(Word::Join(true));
                    }
                    Some('-') => {
                        next!();
                        put(Word::Join(false));
                    }
                    Some(d) if d.is_ascii_digit() || *d == '.' => {
                        let mut t = "-".to_owned();
                        while let Some(d) = chars.peek().copied().filter(|d| d.is_ascii_digit() || *d == '.') {
                            t.push(d);
                            next!();
                        }
                        put(Word::Id(t, false));
                    }
                    _ => return Err(trouble(at.0, at.1, "“-” is not expected here; lines are -> or --")),
                }
            }
            '{' | '}' | '[' | ']' | '=' | ';' | ',' | ':' | '+' => {
                next!();
                put(Word::Sign(c));
            }
            c if c.is_alphanumeric() || c == '_' || c == '.' || !c.is_ascii() => {
                let mut t = String::new();
                while let Some(d) = chars
                    .peek()
                    .copied()
                    .filter(|d| !d.is_whitespace() && (d.is_alphanumeric() || matches!(d, '_' | '.') || !d.is_ascii()))
                {
                    t.push(d);
                    next!();
                }
                put(Word::Id(t, false));
            }
            c => return Err(trouble(at.0, at.1, format!("“{c}” is not expected here"))),
        }
    }
    Ok(out)
}

type Marks = BTreeMap<String, Text>;
#[derive(Debug, Clone)]
struct Text {
    t: String,
    html: bool,
}
#[derive(Clone, Default)]
struct Scope {
    node: Marks,
    edge: Marks,
    frame: Option<usize>,
    same: Option<usize>,
}
struct Reader {
    all: Vec<Token>,
    at: usize,
    g: Graph,
    directed: bool,
    ids: HashMap<String, usize>,
    marks: Vec<Marks>,
    clusters: HashMap<String, usize>,
    set_marks: Vec<Marks>,
    root: Marks,
    /// Lines with their marks, and the clusters they are cut at.
    lines: Vec<(usize, usize, Marks)>,
    notes: Vec<(usize, usize, String)>,
    groups: usize,
}
const DEEPEST: usize = 40;
impl Reader {
    fn peek(&self) -> Option<&Word> {
        self.all.get(self.at).map(|t| &t.word)
    }
    fn place(&self) -> (usize, usize) {
        let t = self.all.get(self.at).or(self.all.last());
        t.map_or((0, 0), |t| (t.line, t.column))
    }
    fn bad<T>(&self, m: impl Into<String>) -> Made<T> {
        let p = self.place();
        Err(trouble(p.0, p.1, m))
    }
    fn eat(&mut self, c: char) -> bool {
        let yes = self.peek() == Some(&Word::Sign(c));
        self.at += usize::from(yes);
        yes
    }
    fn need(&mut self, c: char) -> Made<()> {
        if self.eat(c) {
            Ok(())
        } else {
            self.bad(format!("“{c}” is missing here"))
        }
    }
    /// A name or value. Strings may be joined with `+`.
    fn text(&mut self) -> Made<Text> {
        let mut t = match self.peek() {
            Some(Word::Id(t, _)) => Text {
                t: t.clone(),
                html: false,
            },
            Some(Word::Html(t)) => Text {
                t: t.clone(),
                html: true,
            },
            _ => return self.bad("a name is expected here"),
        };
        self.at += 1;
        while !t.html && self.eat('+') {
            match self.peek() {
                Some(Word::Id(m, true)) => t.t += m,
                _ => return self.bad("only words in quotation marks can be joined with +"),
            }
            self.at += 1;
        }
        Ok(t)
    }
    fn marks(&mut self) -> Made<Marks> {
        let mut out = Marks::new();
        while self.eat('[') {
            while !self.eat(']') {
                let k = self.text()?;
                let v = if self.eat('=') {
                    self.text()?
                } else {
                    Text {
                        t: "true".into(),
                        html: false,
                    }
                };
                out.insert(k.t.to_ascii_lowercase(), v);
                let _ = self.eat(',') || self.eat(';');
            }
        }
        Ok(out)
    }
    fn word(&self, w: &str) -> bool {
        matches!(self.peek(), Some(Word::Id(t, false)) if t.eq_ignore_ascii_case(w))
    }
    fn node(&mut self, id: &str, s: &Scope) -> usize {
        if let Some(i) = self.ids.get(id) {
            let n = &mut self.g.nodes[*i];
            n.frame = n.frame.or(s.frame);
            n.same = n.same.or(s.same);
            return *i;
        }
        self.g.nodes.push(Node {
            label: id.to_owned(),
            frame: s.frame,
            same: s.same,
            ..Default::default()
        });
        self.marks.push(s.node.clone());
        self.ids.insert(id.to_owned(), self.g.nodes.len() - 1);
        self.g.nodes.len() - 1
    }
    /// Statements up to the closing bracket. Gives the boxes that were named in them.
    fn body(&mut self, s: &mut Scope, depth: usize) -> Made<Vec<usize>> {
        if depth > DEEPEST {
            return self.bad(format!("parts stand in each other more than {DEEPEST} times"));
        }
        let mut all = vec![];
        loop {
            if self.eat('}') {
                return Ok(all);
            }
            if self.eat(';') || self.eat(',') {
                continue;
            }
            if self.peek().is_none() {
                return self.bad("“}” is missing");
            }
            all.extend(self.statement(s, depth)?);
            let line = self.place().0;
            self.g.check(line)?;
            if all.len() > 100_000 {
                return self.bad("this graph has too many parts");
            }
        }
    }
    fn statement(&mut self, s: &mut Scope, depth: usize) -> Made<Vec<usize>> {
        for (k, name) in ["graph", "node", "edge"].into_iter().enumerate() {
            if self.word(name) && self.all.get(self.at + 1).is_some_and(|t| t.word == Word::Sign('[')) {
                self.at += 1;
                let m = self.marks()?;
                match k {
                    0 => m.into_iter().for_each(|(k, v)| self.about(s, k, v)),
                    1 => s.node.extend(m),
                    _ => s.edge.extend(m),
                }
                return Ok(vec![]);
            }
        }
        if matches!(self.peek(), Some(Word::Id(..)))
            && self.all.get(self.at + 1).is_some_and(|t| t.word == Word::Sign('='))
        {
            let k = self.text()?;
            self.at += 1;
            let v = self.text()?;
            self.about(s, k.t.to_ascii_lowercase(), v);
            return Ok(vec![]);
        }
        let start = self.place().0;
        let mut chain = vec![self.end(s, depth)?];
        while let Some(Word::Join(to)) = self.peek() {
            if *to != self.directed {
                return self.bad(if self.directed {
                    "in a digraph lines are written as ->"
                } else {
                    "in a graph lines are written as --"
                });
            }
            self.at += 1;
            chain.push(self.end(s, depth)?);
        }
        let single = chain.len() == 1;
        let braces = chain[0].1;
        let m = if single && braces { Marks::new() } else { self.marks()? };
        if single {
            if let (Some(i), false) = (chain[0].0.first(), braces) {
                self.marks[*i].extend(m);
            }
        } else {
            let mut own = s.edge.clone();
            own.extend(m);
            for w in chain.windows(2) {
                for a in &w[0].0 {
                    for z in &w[1].0 {
                        self.lines.push((*a, *z, own.clone()));
                        if self.lines.len() > super::graph::MOST_EDGES {
                            return Err(trouble(
                                start,
                                0,
                                format!("more than {} lines are not drawn", super::graph::MOST_EDGES),
                            ));
                        }
                    }
                }
            }
        }
        Ok(chain.into_iter().flat_map(|c| c.0).collect())
    }
    /// A box, or all boxes of a part.
    fn end(&mut self, s: &mut Scope, depth: usize) -> Made<(Vec<usize>, bool)> {
        let mut name = None;
        let part = self.word("subgraph");
        if part {
            self.at += 1;
            if matches!(self.peek(), Some(Word::Id(..))) {
                name = Some(self.text()?.t);
            }
        }
        if self.eat('{') {
            let mut own = s.clone();
            own.same = None;
            if let Some(n) = name.filter(|n| n.starts_with("cluster")) {
                let f = match self.clusters.get(&n) {
                    Some(f) => *f,
                    None => {
                        self.g.sets.push(Set {
                            parent: s.frame,
                            ..Default::default()
                        });
                        self.set_marks.push(Marks::new());
                        self.clusters.insert(n, self.g.sets.len() - 1);
                        self.g.sets.len() - 1
                    }
                };
                own.frame = Some(f);
            }
            // `rank=same` may stand anywhere in its part.
            let inside = self.body(&mut own, depth + 1)?;
            if let Some(r) = own.same {
                for i in &inside {
                    self.g.nodes[*i].same.get_or_insert(r);
                }
            }
            return Ok((inside, true));
        }
        if part {
            return self.bad("“{” is missing here");
        }
        let id = self.text()?.t;
        let i = self.node(&id, s);
        // A port only says at which side a line arrives, which the layout decides here.
        if self.eat(':') {
            self.text()?;
            if self.eat(':') {
                self.text()?;
            }
        }
        Ok((vec![i], false))
    }
    /// A mark of the graph or of the part that is open.
    fn about(&mut self, s: &mut Scope, k: String, v: Text) {
        let p = self.place();
        match (k.as_str(), v.t.as_str()) {
            ("rank", "same") => {
                self.groups += 1;
                s.same = Some(1_000_000 + self.groups);
            }
            ("rank", r) => self.notes.push((
                p.0,
                p.1,
                format!("“rank={r}” is not supported; the lines decide the rank"),
            )),
            _ => match s.frame {
                Some(f) => {
                    self.set_marks[f].insert(k, v);
                }
                None => {
                    self.root.insert(k, v);
                }
            },
        }
    }
}

/// `\n`, `\l` and `\r` end lines, `\N` is the name of the box.
fn escaped(t: &str, name: &str) -> String {
    let mut out = String::new();
    let mut chars = t.chars();
    while let Some(c) = chars.next() {
        if c != '\\' {
            out.push(c);
            continue;
        }
        match chars.next() {
            Some('n' | 'l' | 'r') => out.push('\n'),
            Some('N' | 'G' | 'E' | 'T' | 'H' | 'L') => out += name,
            Some(c) => out.push(c),
            None => {}
        }
    }
    out.trim_end_matches('\n').to_owned()
}
/// Words of an HTML label: tags of tables only separate, emphasis stays.
fn html(t: &str) -> (String, bool) {
    let mut out = String::new();
    let mut lost = false;
    let mut rest = t;
    while let Some(i) = rest.find('<') {
        out += &rest[..i];
        let Some(e) = rest[i..].find('>') else { break };
        let tag = rest[i + 1..i + e].trim().to_ascii_lowercase();
        let name = tag.trim_matches('/').split_whitespace().next().unwrap_or("").to_owned();
        let closes = tag.starts_with('/');
        match name.as_str() {
            "br" => out.push('\n'),
            "b" | "i" | "u" => {
                out += if closes { "</" } else { "<" };
                out += &name;
                out.push('>');
            }
            "tr" if closes => {
                out.push('\n');
                lost = true;
            }
            "td" if closes => out.push_str("  "),
            _ => lost = true,
        }
        rest = &rest[i + e + 1..];
    }
    out += rest;
    let lines: Vec<&str> = out.lines().map(str::trim).filter(|l| !l.is_empty()).collect();
    (super::mermaid::entities(&lines.join("\n")), lost)
}
/// `{a|b}|c` as rows of cells. A deeper field keeps its words on lines of their own.
fn record(t: &str, level: bool) -> Vec<Vec<String>> {
    fn cut(t: &str) -> Vec<String> {
        let (mut out, mut now, mut depth) = (vec![], String::new(), 0usize);
        let mut chars = t.chars();
        while let Some(c) = chars.next() {
            match c {
                '\\' => {
                    now.push(c);
                    now.extend(chars.next());
                    continue;
                }
                '{' => depth += 1,
                '}' => depth = depth.saturating_sub(1),
                '|' if depth == 0 => {
                    out.push(std::mem::take(&mut now));
                    continue;
                }
                _ => {}
            }
            now.push(c);
        }
        out.push(now);
        out
    }
    fn field(t: &str) -> String {
        let t = t.trim();
        // `<port>` has a name for lines only.
        let t = match (t.strip_prefix('<'), t.find('>')) {
            (Some(_), Some(i)) => t[i + 1..].trim(),
            _ => t,
        };
        escaped(t, "")
    }
    fn flat(t: &str) -> String {
        let t = t.trim();
        match t.strip_prefix('{').and_then(|t| t.strip_suffix('}')) {
            Some(t) if t.len() < 4000 => cut(t)
                .iter()
                .map(|f| field(&f.replace(['{', '}'], " ")))
                .collect::<Vec<_>>()
                .join("\n"),
            _ => field(&t.replace(['{', '}'], " ")),
        }
    }
    let inner = t
        .trim()
        .strip_prefix('{')
        .and_then(|t| t.strip_suffix('}'))
        .filter(|_| cut(t).len() == 1);
    // Fields stand beside each other when ranks go down, and a pair of brackets turns that.
    let (t, down) = match inner {
        Some(t) => (t, !level),
        None => (t, level),
    };
    if !down {
        return vec![vec![cut(t)
            .iter()
            .map(|f| raw(&flat(f)).replace('\n', "<br/>"))
            .collect::<Vec<_>>()
            .join("\t")]];
    }
    cut(t)
        .iter()
        .map(|f| {
            let f = f.trim();
            let cells = match f.strip_prefix('{').and_then(|f| f.strip_suffix('}')) {
                Some(f) => cut(f).iter().map(|f| flat(f)).collect(),
                None => vec![field(f)],
            };
            vec![cells
                .iter()
                .map(|c| raw(c).replace('\n', "<br/>"))
                .collect::<Vec<_>>()
                .join("\t")]
        })
        .collect()
}
fn tint(v: &str) -> Option<[u8; 3]> {
    let v = v.split([':', ';']).next().unwrap_or("").trim();
    if v == "transparent" || v == "none" {
        return Some([255; 3]);
    }
    colour(v).or_else(|| {
        // `blue3`: the numbered shades have the hue of their name.
        colour(v.trim_end_matches(|c: char| c.is_ascii_digit()))
    })
}
fn tip(v: &str) -> Option<Tip> {
    Some(match v {
        "normal" | "vee" | "inv" => Tip::Arrow,
        "none" => Tip::None,
        "open" | "curve" | "icurve" | "ediamondopen" => Tip::Open,
        "empty" | "onormal" | "invempty" | "oinv" => Tip::Hollow,
        "dot" | "invdot" => Tip::Ball,
        "odot" | "invodot" => Tip::Ring,
        "diamond" => Tip::Diamond,
        "odiamond" | "ediamond" => Tip::HollowDiamond,
        "crow" => Tip::Many,
        "tee" => Tip::One,
        "box" => Tip::Square,
        "halfopen" | "lnormal" | "rnormal" => Tip::Half,
        _ => return None,
    })
}
const SHAPES: [(&str, Shape); 44] = [
    ("box", Shape::Box),
    ("rect", Shape::Box),
    ("rectangle", Shape::Box),
    ("square", Shape::Box),
    ("ellipse", Shape::Ellipse),
    ("oval", Shape::Ellipse),
    ("egg", Shape::Ellipse),
    ("circle", Shape::Circle),
    ("doublecircle", Shape::Rings),
    ("point", Shape::Dot),
    ("diamond", Shape::Diamond),
    ("mdiamond", Shape::Diamond),
    ("hexagon", Shape::Hexagon),
    ("octagon", Shape::Hexagon),
    ("doubleoctagon", Shape::Hexagon),
    ("parallelogram", Shape::LeanRight),
    ("trapezium", Shape::Narrow),
    ("invtrapezium", Shape::Wide),
    ("house", Shape::Narrow),
    ("invhouse", Shape::Wide),
    ("triangle", Shape::Triangle),
    ("invtriangle", Shape::Triangle),
    ("cylinder", Shape::Cylinder),
    ("note", Shape::Note),
    ("tab", Shape::Folder),
    ("folder", Shape::Folder),
    ("box3d", Shape::Block),
    ("component", Shape::Component),
    ("cds", Shape::Flag),
    ("plaintext", Shape::Bare),
    ("plain", Shape::Bare),
    ("none", Shape::Bare),
    ("underline", Shape::Bare),
    ("record", Shape::Box),
    ("mrecord", Shape::Round),
    ("msquare", Shape::Box),
    ("mcircle", Shape::Circle),
    ("larrow", Shape::LeanLeft),
    ("rarrow", Shape::Flag),
    ("lpromoter", Shape::Box),
    ("star", Shape::Circle),
    ("pentagon", Shape::Hexagon),
    ("septagon", Shape::Hexagon),
    ("polygon", Shape::Box),
];
/// Shapes that are drawn as a similar one.
const ALIKE: [&str; 20] = [
    "square",
    "egg",
    "octagon",
    "doubleoctagon",
    "house",
    "invhouse",
    "invtriangle",
    "mdiamond",
    "msquare",
    "mcircle",
    "larrow",
    "rarrow",
    "lpromoter",
    "star",
    "pentagon",
    "septagon",
    "polygon",
    "underline",
    "cds",
    "tab",
];
/// Marks that only say where something links to, or how the program behind DOT should work.
const QUIET: [&str; 20] = [
    "fontname",
    "margin",
    "pad",
    "splines",
    "overlap",
    "concentrate",
    "charset",
    "weight",
    "group",
    "ordering",
    "id",
    "comment",
    "class",
    "outputorder",
    "newrank",
    "nslimit",
    "fontpath",
    "style",
    "rank",
    "shape",
];

pub fn read(source: &str) -> Made<(Graph, Vec<(usize, usize, String)>)> {
    if source.len() > LONGEST {
        return Err(trouble(0, 0, "this graph is longer than 256 KB"));
    }
    let mut r = Reader {
        all: split(source)?,
        at: 0,
        g: Graph::default(),
        directed: true,
        ids: HashMap::new(),
        marks: vec![],
        clusters: HashMap::new(),
        set_marks: vec![],
        root: Marks::new(),
        lines: vec![],
        notes: vec![],
        groups: 0,
    };
    if r.word("strict") {
        r.at += 1;
    }
    let strict = r.at > 0;
    r.directed = r.word("digraph");
    if !r.directed && !r.word("graph") {
        return r.bad("a graph begins with “graph” or “digraph”");
    }
    r.at += 1;
    if matches!(r.peek(), Some(Word::Id(..))) {
        r.at += 1;
    }
    r.need('{')?;
    r.body(&mut Scope::default(), 0)?;
    if r.peek().is_some() {
        return r.bad("only one graph fits in a drawing");
    }
    if r.g.nodes.is_empty() {
        return Err(trouble(0, 0, "there are no boxes to draw"));
    }
    let mut odd: BTreeMap<String, ()> = BTreeMap::new();
    let mut notes = std::mem::take(&mut r.notes);
    let root = &r.root;
    let one = |m: &Marks, k: &str| m.get(k).map(|v| v.t.clone());
    r.g.way = match one(root, "rankdir").as_deref().map(str::to_ascii_uppercase).as_deref() {
        Some("LR") => Way::Right,
        Some("RL") => Way::Left,
        Some("BT") => Way::Up,
        _ => Way::Down,
    };
    let inches = |k: &str| {
        one(root, k)
            .and_then(|v| v.split_whitespace().next()?.parse::<f64>().ok())
            .filter(|v| v.is_finite())
    };
    r.g.gaps = [inches("nodesep").map(|v| v * 72.0), inches("ranksep").map(|v| v * 72.0)];
    let words = |v: &Text, name: &str, lost: &mut bool| {
        if v.html {
            let (t, l) = html(&v.t);
            *lost |= l;
            t
        } else {
            raw(&escaped(&v.t, name))
        }
    };
    let mut lost = false;
    if let Some(l) = root.get("label") {
        r.g.title = words(l, "", &mut lost);
    }
    if let Some(l) = one(root, "layout").filter(|l| l != "dot") {
        notes.push((
            0,
            0,
            format!("the layout “{l}” is not supported; boxes are placed in ranks"),
        ));
    }
    let mut look = |m: &Marks, known: &[&str], odd: &mut BTreeMap<String, ()>| {
        let mut l = Look::default();
        let style = one(m, "style").unwrap_or_default();
        let has = |s: &str| style.split(',').any(|p| p.trim() == s);
        let mut paint = |k: &str| {
            let v = one(m, k)?;
            let c = tint(&v);
            if c.is_none() {
                odd.insert(format!("the colour “{v}” is not known"), ());
            }
            c
        };
        l.edge = paint("color").or_else(|| paint("pencolor"));
        l.text = paint("fontcolor");
        if has("filled") || m.contains_key("bgcolor") {
            l.fill = paint("fillcolor")
                .or_else(|| paint("bgcolor"))
                .or(l.edge)
                .or(Some([211; 3]));
        }
        if has("dashed") || has("dotted") {
            l.dashed = Some(true);
        }
        l.width = one(m, "penwidth")
            .and_then(|w| w.parse().ok())
            .filter(|w: &f64| w.is_finite())
            .map(|w| w.clamp(0.0, 12.0));
        if has("bold") {
            l.width = l.width.or(Some(2.0));
        }
        for k in m.keys() {
            let used = [
                "color",
                "pencolor",
                "fontcolor",
                "fillcolor",
                "bgcolor",
                "penwidth",
                "label",
            ];
            if !known.contains(&k.as_str()) && !used.contains(&k.as_str()) && !QUIET.contains(&k.as_str()) {
                odd.insert(
                    match k.as_str() {
                        "url" | "href" | "target" | "edgeurl" | "labelurl" => {
                            "links of a diagram are not followed".into()
                        }
                        "image" => "pictures in a diagram are not loaded".into(),
                        _ => format!("“{k}” is not used"),
                    },
                    (),
                );
            }
        }
        (l, has("rounded"), has("invis"))
    };
    look(root, &["rankdir", "nodesep", "ranksep", "layout", "compound"], &mut odd);
    for (i, m) in r.set_marks.iter().enumerate() {
        let (l, round, _) = look(m, &["rankdir"], &mut odd);
        r.g.sets[i].look = l;
        r.g.sets[i].round = round;
        if let Some(l) = m.get("label") {
            r.g.sets[i].label = words(l, "", &mut lost);
        }
    }
    let names: Vec<String> = r.g.nodes.iter().map(|n| n.label.clone()).collect();
    let level = matches!(r.g.way, Way::Right | Way::Left);
    let mut hidden = vec![false; names.len()];
    for (i, m) in r.marks.iter().enumerate() {
        let (l, round, gone) = look(m, &["peripheries", "xlabel"], &mut odd);
        let n = &mut r.g.nodes[i];
        n.look = l;
        hidden[i] = gone;
        let shape = one(m, "shape").unwrap_or_else(|| "ellipse".into()).to_ascii_lowercase();
        n.shape = match SHAPES.iter().find(|s| s.0 == shape) {
            Some(s) => s.1,
            None => {
                odd.insert(
                    format!("the shape “{shape}” is not known; a box stands in its place"),
                    (),
                );
                Shape::Box
            }
        };
        if ALIKE.contains(&shape.as_str()) {
            odd.insert(format!("the shape “{shape}” is drawn as a similar one"), ());
        }
        if round && n.shape == Shape::Box {
            n.shape = Shape::Round;
        }
        if one(m, "peripheries").as_deref() == Some("2") {
            n.shape = match n.shape {
                Shape::Circle | Shape::Ellipse => Shape::Rings,
                Shape::Box => Shape::Doubled,
                s => s,
            };
        }
        n.label = match m.get("label") {
            Some(v) if shape.ends_with("record") && !v.html => {
                n.rows = record(&v.t, level);
                String::new()
            }
            Some(v) => words(v, &names[i], &mut lost),
            None => raw(&names[i]),
        };
        if gone {
            // It keeps its room, as in DOT.
            n.shape = Shape::Bare;
            n.label = String::new();
            n.rows.clear();
        }
    }
    let mut seen = std::collections::HashSet::new();
    for (a, z, m) in &r.lines {
        if strict && !seen.insert(if r.directed { (*a, *z) } else { (*a.min(z), *a.max(z)) }) {
            continue;
        }
        let known = [
            "dir",
            "arrowhead",
            "arrowtail",
            "headlabel",
            "taillabel",
            "minlen",
            "lhead",
            "ltail",
            "xlabel",
        ];
        let (l, _, gone) = look(m, &known, &mut odd);
        if one(m, "constraint").as_deref() == Some("false") {
            odd.insert(
                "“constraint=false” is not supported; the line counts for the ranks".into(),
                (),
            );
        }
        let mut end = |k: &str, usual: Tip| match one(m, k) {
            Some(v) => tip(&v).unwrap_or_else(|| {
                odd.insert(format!("the arrow “{v}” is not known"), ());
                usual
            }),
            None => usual,
        };
        let (head, tail) = (end("arrowhead", Tip::Arrow), end("arrowtail", Tip::Arrow));
        let dir = one(m, "dir").unwrap_or_else(|| if r.directed { "forward" } else { "none" }.into());
        let tips = match dir.as_str() {
            "none" => [Tip::None; 2],
            "back" => [tail, Tip::None],
            "both" => [tail, head],
            _ => [Tip::None, head],
        };
        let mut text = |k: &str| m.get(k).map(|v| words(v, "", &mut lost)).unwrap_or_default();
        let frame = |k: &str, i: usize| {
            one(m, k)
                .and_then(|n| r.clusters.get(&n).copied())
                .map_or(At::Item(i), At::Frame)
        };
        let label = match (text("label"), text("xlabel")) {
            (a, b) if a.is_empty() => b,
            (a, _) => a,
        };
        let span = one(m, "minlen")
            .and_then(|v| v.parse::<usize>().ok())
            .unwrap_or(1)
            .clamp(1, 20);
        r.g.edges.push(Edge {
            label,
            tips,
            ends: [text("taillabel"), text("headlabel")],
            trace: if gone || hidden[*a] || hidden[*z] {
                Trace::Hidden
            } else {
                Trace::Solid
            },
            look: l,
            span,
            ..Edge::new(frame("ltail", *a), frame("lhead", *z))
        });
    }
    if lost {
        odd.insert("tables in HTML labels are shown as lines of words".into(), ());
    }
    notes.extend(odd.into_keys().map(|m| (0, 0, m)));
    Ok((r.g, notes))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn records_become_rows_of_cells() {
        assert_eq!(record("a|<p>b|{c|d}", false), [["a\tb\tc<br/>d"]]);
        assert_eq!(record("{a|{b|c}|d\\|e}", false), [["a"], ["b\tc"], ["d|e"]]);
        assert_eq!(record("a|b", true), [["a"], ["b"]]);
        for t in ["{", "}|{", "|", "\\", "<", "é|{ü"] {
            record(t, false);
        }
    }
    #[test]
    fn words_of_tables_stay_readable() {
        assert_eq!(
            html("<TABLE><TR><TD>a</TD><TD><B>b</B></TD></TR><TR><TD>c &amp; d</TD></TR></TABLE>"),
            ("a  <b>b</b>\nc & d".into(), true)
        );
        assert_eq!(escaped("a\\nb\\l\\N", "x"), "a\nb\nx");
    }
}
