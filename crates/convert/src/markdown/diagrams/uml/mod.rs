//! Diagrams in the PlantUML language. The lines say which kind it is; each kind has a reader of its own.
mod activity;
mod boxes;
mod messages;

use super::{
    graph::Tip,
    mermaid::{label, Line, Script, LONGEST},
    state, Notes,
};
use crate::markdown::board::{colour, trouble, Board, Made};
use std::collections::{HashMap, HashSet};

/// What stands around a drawing, whatever its kind.
#[derive(Default)]
struct Page {
    title: String,
    lines: Vec<Line>,
    notes: Notes,
    /// `left to right direction`
    level: bool,
    hidden: Vec<String>,
}
/// A line between two things: `A "1" *-[#red]-> "n" B`.
#[derive(Debug, Clone, PartialEq)]
struct Arrow {
    tips: [Tip; 2],
    dashed: bool,
    thick: bool,
    hidden: bool,
    colour: Option<[u8; 3]>,
    /// First letter of `left`, `right`, `up` and `down`.
    side: Option<char>,
    long: usize,
    from: usize,
    to: usize,
}
const LEFT: [(&str, Tip); 17] = [
    ("<|", Tip::Hollow),
    ("<<", Tip::Open),
    ("||", Tip::One),
    ("|o", Tip::ZeroOrOne),
    ("}o", Tip::ZeroOrMany),
    ("}|", Tip::Many),
    ("()", Tip::Ring),
    ("<", Tip::Arrow),
    ("^", Tip::Hollow),
    ("*", Tip::Diamond),
    ("o", Tip::HollowDiamond),
    ("+", Tip::Ring),
    ("#", Tip::Square),
    ("x", Tip::Cross),
    ("}", Tip::Many),
    ("0", Tip::Ring),
    ("@", Tip::Ball),
];
const RIGHT: [(&str, Tip); 17] = [
    ("|>", Tip::Hollow),
    (">>", Tip::Open),
    ("||", Tip::One),
    ("o|", Tip::ZeroOrOne),
    ("o{", Tip::ZeroOrMany),
    ("|{", Tip::Many),
    ("()", Tip::Ring),
    (">", Tip::Arrow),
    ("^", Tip::Hollow),
    ("*", Tip::Diamond),
    ("o", Tip::HollowDiamond),
    ("+", Tip::Ring),
    ("#", Tip::Square),
    ("x", Tip::Cross),
    ("{", Tip::Many),
    ("0", Tip::Ring),
    ("@", Tip::Ball),
];
/// Finds the line in a statement. Words in quotes, brackets and round brackets are names.
fn arrow(t: &str) -> Option<Arrow> {
    let b = t.as_bytes();
    let mut i = 0;
    let mut closing: Option<u8> = None;
    while i < b.len() {
        let c = b[i];
        if let Some(q) = closing {
            if c == q {
                closing = None;
            }
            i += 1;
            continue;
        }
        match c {
            b'"' => closing = Some(b'"'),
            b'[' => closing = Some(b']'),
            b'(' if b.get(i + 1) != Some(&b')') => closing = Some(b')'),
            // What follows belongs to the words of the line.
            b':' if i > 0 && b[i - 1] == b' ' => return None,
            b'-' | b'.' | b'=' | b'~' => {
                let run = b[i..].iter().take_while(|x| **x == c).count();
                let next = b.get(i + run).copied().unwrap_or(b' ');
                let before = if i == 0 { b' ' } else { b[i - 1] };
                let apart = !before.is_ascii_alphanumeric() && before != b'_';
                let sure = run > 1
                    || matches!(next, b'>' | b'[' | b'|' | b'*')
                    || apart && (c == b'-' || matches!(next, b'l' | b'r' | b'u' | b'd'));
                if sure && (apart || run > 1 || next == b'>') {
                    if let Some(a) = grown(t, i, c) {
                        return Some(a);
                    }
                }
                i += run;
                continue;
            }
            _ => {}
        }
        i += 1;
    }
    None
}
/// The whole line around its first stroke.
fn grown(t: &str, at: usize, stroke: u8) -> Option<Arrow> {
    let b = t.as_bytes();
    let mut a = Arrow {
        tips: [Tip::None; 2],
        dashed: matches!(stroke, b'.' | b'~'),
        thick: stroke == b'=',
        hidden: false,
        colour: None,
        side: None,
        long: 0,
        from: at,
        to: at,
    };
    let left = t.get(..at)?;
    for (s, tip) in LEFT {
        if let Some(rest) = left.strip_suffix(s) {
            // A letter is a sign only when it stands alone.
            let word =
                s.as_bytes()[0].is_ascii_alphanumeric() && !rest.is_empty() && !rest.ends_with([' ', '"', ']', ')']);
            if !word {
                (a.tips[0], a.from) = (tip, at - s.len());
                break;
            }
        }
    }
    let mut i = at;
    loop {
        let run = b[i..].iter().take_while(|x| **x == stroke).count();
        a.long += run;
        i += run;
        if b.get(i) == Some(&b'[') {
            let end = i + t.get(i..)?.find(']')?;
            for s in t[i + 1..end].split([',', ';']) {
                match s.trim() {
                    "hidden" => a.hidden = true,
                    "dashed" | "dotted" => a.dashed = true,
                    "bold" => a.thick = true,
                    "plain" => {}
                    c => a.colour = colour(c).or_else(|| colour(c.trim_start_matches('#'))),
                }
            }
            i = end + 1;
            continue;
        }
        let word: String = t[i..].chars().take_while(char::is_ascii_lowercase).collect();
        let known = matches!(
            word.as_str(),
            "l" | "le" | "left" | "r" | "ri" | "right" | "u" | "up" | "d" | "do" | "down"
        );
        if known && b.get(i + word.len()) == Some(&stroke) {
            a.side = word.chars().next();
            i += word.len();
            continue;
        }
        if run == 0 {
            break;
        }
        if b.get(i) != Some(&stroke) && b.get(i) != Some(&b'[') && !known {
            break;
        }
        if known {
            break;
        }
    }
    for (s, tip) in RIGHT {
        if let Some(rest) = t[i..].strip_prefix(s) {
            let word =
                s.as_bytes()[0].is_ascii_alphanumeric() && !rest.is_empty() && !rest.starts_with([' ', '"', '[', '(']);
            if !word {
                a.tips[1] = tip;
                i += s.len();
                break;
            }
        }
    }
    a.to = i;
    // A dash alone inside of words is no line.
    (a.long > 1 || a.tips != [Tip::None; 2] || t[..a.from].ends_with(' ') && t[a.to..].starts_with(' ')).then_some(a)
}
/// Takes `<<kind>>` and `#colour` off the end of a declaration.
fn extras(t: &str) -> (String, Option<String>, Option<[u8; 3]>) {
    let mut t = t.trim().to_owned();
    let (mut kind, mut fill) = (None, None);
    for _ in 0..6 {
        if let Some(i) = t.rfind("<<").filter(|_| t.ends_with(">>")) {
            kind = Some(t[i + 2..t.len() - 2].trim().to_owned());
            t = t[..i].trim().to_owned();
            continue;
        }
        match t.rsplit_once(' ').filter(|p| p.1.starts_with('#')) {
            Some((a, c)) => {
                let c = c.split([';', '/', '|', '\\']).next().unwrap_or("");
                let c = c.trim_start_matches("#back:");
                fill = colour(c).or_else(|| colour(c.trim_start_matches('#')));
                t = a.trim().to_owned();
            }
            None => break,
        }
    }
    (t, kind, fill)
}
/// Words with the simple marks of the language: `\n`, `**bold**`, `//slanted//`, `__under__`.
fn words(t: &str) -> String {
    let mut out = label(t);
    for (m, tag) in [("**", "b"), ("//", "i"), ("__", "u"), ("\"\"", "code")] {
        while out.matches(m).count() >= 2 {
            out = out
                .replacen(m, &format!("<{tag}>"), 1)
                .replacen(m, &format!("</{tag}>"), 1);
        }
    }
    // Colours and sizes inside of words are not used.
    while let Some(i) = out.find("<color") {
        match out[i..].find('>') {
            Some(e) => out.replace_range(i..=i + e, ""),
            None => break,
        }
    }
    out.replace("</color>", "")
}

/// Takes comments, settings and headings out of the source.
fn page(source: &str) -> Made<Page> {
    if source.len() > LONGEST {
        return Err(trouble(0, 0, "this diagram is longer than 256 KB"));
    }
    let mut p = Page::default();
    let mut comment = false;
    // The word that ends a part which is not drawn.
    let mut until: Option<(&str, usize)> = None;
    let mut ended = false;
    for (no, whole) in source.lines().enumerate() {
        let mut t = whole.trim();
        let at = whole.chars().take_while(|c| c.is_whitespace()).count();
        if comment {
            match t.find("'/") {
                Some(i) => {
                    comment = false;
                    t = t[i + 2..].trim();
                }
                None => continue,
            }
        }
        if let Some(i) = t.find("/'") {
            comment = !t[i..].contains("'/");
            t = if i == 0 && !comment {
                t[t.find("'/").map_or(0, |e| e + 2)..].trim()
            } else {
                t[..i].trim()
            };
        }
        if t.is_empty() || t.starts_with('\'') || ended {
            continue;
        }
        if let Some((end, _)) = until {
            if t.replace(' ', "").eq_ignore_ascii_case(end) || end == "}" && t == "}" {
                until = None;
            }
            continue;
        }
        let bad = |m: String| Err(trouble(no, at, m));
        if let Some(k) = t.strip_prefix("@start") {
            if !k.starts_with("uml") {
                return bad(format!("“{t}” is not supported; @startuml is"));
            }
            continue;
        }
        if t.starts_with("@end") {
            ended = true;
            continue;
        }
        if let Some(k) = t.strip_prefix('!') {
            let word = k.split_whitespace().next().unwrap_or("");
            if matches!(word, "theme" | "pragma") {
                p.notes.push((no, at, format!("“!{word}” is not used")));
                continue;
            }
            return bad(format!(
                "“!{word}” is not supported: no other file is read and nothing is replaced in the source"
            ));
        }
        let (word, rest) = t.split_once(char::is_whitespace).unwrap_or((t, ""));
        let rest = rest.trim();
        match word.to_ascii_lowercase().as_str() {
            "title" if !rest.is_empty() => p.title = words(rest),
            "title" => return bad("a title stands in the same line; “end title” is not supported".into()),
            "skinparam" | "skin" | "style" | "<style>" => {
                p.notes.push((
                    no,
                    at,
                    format!("“{word}” is not used; {{theme=grey}} behind the language draws without colours"),
                ));
                if t.ends_with('{') {
                    until = Some(("}", no));
                } else if word == "<style>" {
                    until = Some(("</style>", no));
                }
            }
            "legend" => {
                p.notes
                    .push((no, at, "a legend is not supported and was left out".into()));
                until = Some(("endlegend", no));
            }
            "header" | "footer" | "caption" | "scale" | "sprite" | "url" => {
                p.notes.push((no, at, format!("“{word}” is not used")));
            }
            "hide" | "show" | "remove" => p.hidden.push(t.to_ascii_lowercase()),
            "left" if rest == "to right direction" => p.level = true,
            "top" if rest == "to bottom direction" => p.level = false,
            "newpage" => return bad("“newpage” is not supported; write one diagram for each page".into()),
            _ => p.lines.push(Line {
                no,
                at,
                text: t.to_owned(),
            }),
        }
    }
    if let Some((end, no)) = until {
        return Err(trouble(no, 0, format!("“{end}” is missing for what begins here")));
    }
    if p.lines.is_empty() {
        return Err(trouble(0, 0, "this drawing is empty"));
    }
    Ok(p)
}

#[derive(Debug, Clone, Copy, PartialEq)]
enum Kind {
    Activity,
    State,
    Class,
    Boxes,
    Messages,
}
fn kind(p: &Page) -> Kind {
    let mut out = Kind::Messages;
    let mut spoken = false;
    let mut deep = 0usize;
    // Packages and interfaces stand in more than one kind.
    let mut soft = None;
    for l in &p.lines {
        let t = l.text.as_str();
        let word = t.split([' ', '{']).next().unwrap_or("");
        match word {
            "start" | "stop" | "(*)" | "partition" | "fork" => return Kind::Activity,
            "if" | "while" | "repeat" if t.contains('(') => return Kind::Activity,
            "state" => return Kind::State,
            "class" | "abstract" | "enum" | "annotation" | "object" | "struct" | "exception" | "dataclass"
            | "record" => return Kind::Class,
            "interface" if t.ends_with('{') => return Kind::Class,
            "package" | "together" => soft = soft.or(Some(Kind::Boxes)),
            "interface" => soft = Some(Kind::Class),
            "participant" | "activate" | "autonumber" | "alt" | "loop" | "opt" | "par" => spoken = true,
            _ => {}
        }
        if t.starts_with("[*]") || t.ends_with("[*]") {
            return Kind::State;
        }
        if t.starts_with(':') && t.ends_with([';', '|', '<', '>', '/', ']', '}']) && arrow(t).is_none() {
            return Kind::Activity;
        }
        if boxes::WORDS.iter().any(|w| w.0 == word)
            && !matches!(
                word,
                "package"
                    | "interface"
                    | "actor"
                    | "boundary"
                    | "control"
                    | "entity"
                    | "database"
                    | "collections"
                    | "queue"
            )
        {
            out = Kind::Boxes;
        }
        if t.starts_with(['[', '(']) && arrow(t).is_none() {
            out = Kind::Boxes;
        }
        if t.ends_with('{') {
            deep += 1;
        }
        if let Some(a) = arrow(t) {
            let ends = [&t[..a.from], t[a.to..].split(" :").next().unwrap_or("")].map(str::trim);
            let boxed = |e: &str| {
                e.starts_with('[') && e.len() > 1 && e.contains(']')
                    || e.starts_with('(')
                    || e.starts_with(':') && e.ends_with(':')
            };
            if ends.iter().any(|e| boxed(e)) {
                out = Kind::Boxes;
            } else if a.tips.iter().any(|t| {
                matches!(
                    t,
                    Tip::Hollow
                        | Tip::Diamond
                        | Tip::HollowDiamond
                        | Tip::One
                        | Tip::Many
                        | Tip::ZeroOrOne
                        | Tip::ZeroOrMany
                )
            }) || t.contains("\" *") && ends.iter().any(|e| e.contains('"'))
            {
                if out == Kind::Messages && !spoken {
                    return Kind::Class;
                }
            } else if a.dashed && a.long > 1 && !spoken && out == Kind::Messages && t.contains("..") {
                return Kind::Class;
            }
        }
    }
    if out == Kind::Boxes && spoken && deep == 0 {
        return Kind::Messages;
    }
    match soft {
        Some(k) if out == Kind::Messages => k,
        _ => out,
    }
}

pub fn draw(source: &str, b: &mut Board) -> Made<String> {
    let mut p = page(source)?;
    let kind = kind(&p);
    for (l, c, m) in std::mem::take(&mut p.notes) {
        b.note(l, c, m);
    }
    match kind {
        Kind::Messages => {
            let s = messages::read(&p)?;
            s.draw(b)?;
            Ok(s.told())
        }
        Kind::Activity => {
            let g = activity::read(&p)?;
            g.draw(b, 0.0)?;
            Ok(g.told("Activity"))
        }
        Kind::Class | Kind::Boxes => {
            let g = boxes::read(&p, kind == Kind::Class, b)?;
            g.draw(b, 0.0)?;
            Ok(g.told(if kind == Kind::Class { "Classes" } else { "Parts" }))
        }
        Kind::State => {
            let g = states(&p, b)?;
            g.draw(b, 0.0)?;
            Ok(g.told("States"))
        }
    }
}
/// States differ from Mermaid only in their lines and colours, so the same reader is used.
fn states(p: &Page, b: &mut Board) -> Made<super::graph::Graph> {
    let mut s = Script {
        title: p.title.clone(),
        kind: "state".into(),
        first: p.lines[0].no,
        ..Default::default()
    };
    if p.level {
        s.lines.push(Line {
            no: p.lines[0].no,
            at: 0,
            text: "direction LR".into(),
        });
    }
    let mut turned = false;
    // A name stays above the words that describe its state.
    let mut names: HashMap<String, String> = HashMap::new();
    let mut said: HashSet<String> = HashSet::new();
    for l in &p.lines {
        let t = l.text.as_str();
        let mut push = |text: String| {
            s.lines.push(Line {
                no: l.no,
                at: l.at,
                text,
            });
        };
        if t.contains("[H") || t.contains("<<history") {
            return l.bad("“[H]” (history) is not supported");
        }
        if t.starts_with("state ") {
            let (head, opens) = t.strip_suffix('{').map_or((t, ""), |h| (h.trim(), " {"));
            let (head, rest) = match head.split_once(" : ") {
                Some((a, b)) => (a, Some(b)),
                None => (head, None),
            };
            let (head, kind, fill) = extras(head);
            let id = head
                .rsplit(" as ")
                .next()
                .unwrap_or("")
                .trim_start_matches("state ")
                .trim()
                .to_owned();
            let id = id.trim_matches('"').to_owned();
            let kind = kind.filter(|k| matches!(k.as_str(), "choice" | "fork" | "join" | "start" | "end"));
            if matches!(kind.as_deref(), Some("start" | "end")) {
                return l.bad("“<<start>>” and “<<end>>” are not supported; [*] is");
            }
            push(format!(
                "{head}{}{opens}",
                kind.map(|k| format!(" <<{k}>>")).unwrap_or_default()
            ));
            if let Some((shown, _)) = head.trim_start_matches("state ").split_once(" as ") {
                names.insert(id.clone(), shown.trim().trim_matches('"').to_owned());
            }
            if let Some(r) = rest {
                if said.insert(id.clone()) {
                    push(format!("{id} : {}", names.get(&id).unwrap_or(&id)));
                }
                push(format!("{id} : {r}"));
            }
            if let Some([r, g, b]) = fill {
                push(format!("style {id} fill:#{r:02x}{g:02x}{b:02x}"));
            }
            continue;
        }
        if t.starts_with("note ") || t.starts_with("end note") || t == "endnote" {
            let t = t.replacen("endnote", "end note", 1);
            if ["top of", "bottom of", "on link"].iter().any(|k| t.contains(k)) {
                return l.bad("a note stands “left of” or “right of” a state");
            }
            push(t);
            continue;
        }
        if t == "||" {
            push("--".into());
            continue;
        }
        if t.chars().all(|c| c == '-') {
            push("--".into());
            continue;
        }
        match arrow(t) {
            Some(a) => {
                let (from, to) = (t[..a.from].trim(), t[a.to..].trim());
                turned |= a.side.is_some();
                if a.tips[0] == Tip::Arrow && a.tips[1] == Tip::None {
                    let (z, w) = to
                        .split_once(':')
                        .map_or((to, String::new()), |(z, w)| (z.trim(), format!(" :{w}")));
                    push(format!("{z} --> {from}{w}"));
                } else {
                    push(format!("{from} --> {to}"));
                }
            }
            None => {
                if let Some((id, _)) = t.split_once(" : ") {
                    if said.insert(id.trim().to_owned()) {
                        push(format!("{id} : {}", names.get(id.trim()).map_or(id, |n| n)));
                    }
                }
                push(t.to_owned());
            }
        }
    }
    if turned {
        b.note(
            p.lines[0].no,
            0,
            "the sides that lines are drawn to are chosen here, not by “left”, “up” and the like",
        );
    }
    let mut g = state::read(&s)?;
    for n in &mut g.nodes {
        // The name was only given to keep it above.
        if let Some(r) = n.rows.first_mut().filter(|r| r.len() > 1) {
            n.label = r.remove(0);
        }
    }
    g.title = p.title.clone();
    Ok(g)
}

#[cfg(test)]
mod tests {
    use super::*;
    fn a(t: &str) -> Arrow {
        arrow(t).unwrap_or_else(|| panic!("{t}"))
    }
    #[test]
    fn lines_are_found_between_names() {
        let x = a("A \"1\" *-- \"0..n\" B : has -> it");
        assert_eq!((x.tips, x.dashed, x.long), ([Tip::Diamond, Tip::None], false, 2));
        assert_eq!(a("Foo <|.. Bar").tips, [Tip::Hollow, Tip::None]);
        assert!(a("Foo <|.. Bar").dashed);
        let x = a("(Use - it) -up-> [a--b]");
        assert_eq!((x.side, x.tips), (Some('u'), [Tip::None, Tip::Arrow]));
        let x = a("A -[#red,dashed]-> B");
        assert_eq!((x.colour, x.dashed, x.long), (Some([255, 0, 0]), true, 2));
        assert_eq!(a("foo --o bar").tips, [Tip::None, Tip::HollowDiamond]);
        assert_eq!(a("foo -- other").tips, [Tip::None; 2]);
        assert_eq!(a("foo - bar").long, 1);
        assert_eq!(a("one ||--o{ two").tips, [Tip::One, Tip::ZeroOrMany]);
        assert!(a("A -[hidden]- B").hidden);
        for t in [
            "com.foo.Bar",
            "a-b",
            "x : a -> b",
            "[a -> b]",
            "class A",
            "é-ü",
            "-[",
            "(a",
        ] {
            assert_eq!(arrow(t), None, "{t}");
        }
    }
    #[test]
    fn kinds_are_told_apart() {
        let k = |t: &str| kind(&page(t).unwrap());
        assert_eq!(k("Alice -> Bob : hi"), Kind::Messages);
        assert_eq!(k("actor A\nA -> (Buy)"), Kind::Boxes);
        assert_eq!(k("[A] --> [B]"), Kind::Boxes);
        assert_eq!(k("A <|-- B"), Kind::Class);
        assert_eq!(k("[*] --> A"), Kind::State);
        assert_eq!(k("start\n:x;\nstop"), Kind::Activity);
        assert_eq!(k("package P {\n[A] as a\ninterface I\n}\na --> I"), Kind::Boxes);
        assert_eq!(k("actor A\ndatabase B\nA -> B : x"), Kind::Messages);
        assert_eq!(k("node N {\n database D\n}"), Kind::Boxes);
    }
    #[test]
    fn declarations_lose_their_extras() {
        assert_eq!(
            extras("X as Y <<web>> #red"),
            ("X as Y".into(), Some("web".into()), Some([255, 0, 0]))
        );
        assert_eq!(words("**a** //b//\\nc"), "<b>a</b> <i>b</i>\nc");
    }
}
