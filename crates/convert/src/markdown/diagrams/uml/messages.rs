//! Messages between participants.
use super::{extras, words, Page};
use crate::markdown::{
    board::{colour, trouble, Made},
    diagrams::{
        graph::Tip,
        mermaid::Line,
        sequence::{Cast, Event, Role, Sequence, Side},
    },
};

const ROLES: [(&str, Role); 9] = [
    ("participant", Role::Box),
    ("actor", Role::Person),
    ("boundary", Role::Boundary),
    ("control", Role::Control),
    ("entity", Role::Entity),
    ("database", Role::Database),
    ("collections", Role::Box),
    ("queue", Role::Queue),
    ("person", Role::Person),
];
struct Sign {
    from: usize,
    to: usize,
    dashed: bool,
    tips: [Tip; 2],
    colour: Option<[u8; 3]>,
}
/// Finds `->`, `<-->`, `-[#red]>>`, `->x` and the like.
fn sign(t: &str) -> Option<Sign> {
    let b = t.as_bytes();
    let mut quoted = false;
    for i in 0..b.len() {
        if b[i] == b'"' {
            quoted = !quoted;
        }
        if quoted || b[i] != b'-' {
            continue;
        }
        let mut from = i;
        while from > 0 && matches!(b[from - 1], b'<' | b'\\' | b'/') {
            from -= 1;
        }
        let mut first = match &t[from..i] {
            "" => Tip::None,
            "<" => Tip::Arrow,
            "<<" => Tip::Open,
            _ => Tip::Half,
        };
        let lone = |j: usize| j == 0 || matches!(b[j - 1], b' ' | b'"');
        if from > 0 && matches!(b[from - 1], b'x' | b'o') && lone(from - 1) {
            from -= 1;
            first = if b[from] == b'x' { Tip::Cross } else { first };
        }
        let mut j = i;
        let (mut strokes, mut tint) = (0, None);
        while j < b.len() {
            if b[j] == b'-' {
                strokes += 1;
                j += 1;
            } else if b[j] == b'[' && t[j..].starts_with("[#") {
                let e = j + t[j..].find(']')?;
                let c = &t[j + 1..e];
                tint = colour(c).or_else(|| colour(c.trim_start_matches('#')));
                j = e + 1;
            } else {
                break;
            }
        }
        let end = j;
        while j < b.len() && matches!(b[j], b'>' | b'\\' | b'/') {
            j += 1;
        }
        let mut last = match &t[end..j] {
            "" => Tip::None,
            ">" => Tip::Arrow,
            ">>" => Tip::Open,
            _ => Tip::Half,
        };
        if j < b.len() && matches!(b[j], b'x' | b'o') && b.get(j + 1).is_none_or(|c| matches!(c, b' ' | b':' | b'"')) {
            last = if b[j] == b'x' { Tip::Cross } else { last };
            j += 1;
        }
        // A dash inside of a name.
        if first == Tip::None && last == Tip::None && !(from > 0 && b[from - 1] == b' ' && b.get(j) == Some(&b' ')) {
            continue;
        }
        return Some(Sign {
            from,
            to: j,
            dashed: strokes > 1,
            tips: [first, last],
            colour: tint,
        });
    }
    None
}
fn name(t: &str) -> &str {
    t.trim().trim_matches('"')
}
/// Splits at the first colon that stands outside of quotation marks.
fn cut(t: &str) -> (&str, &str) {
    let mut quoted = false;
    for (i, c) in t.char_indices() {
        match c {
            '"' => quoted = !quoted,
            ':' if !quoted => return (t[..i].trim(), &t[i + 1..]),
            _ => {}
        }
    }
    (t, "")
}
/// What a reader remembers from one message to the next.
#[derive(Default)]
struct Talk {
    last: Option<(Option<usize>, Option<usize>)>,
    /// Who was called by whom, for `return`.
    calls: Vec<(usize, usize)>,
    born: Option<usize>,
}
fn message(c: &mut Cast, l: &Line, body: &str, s: Sign, text: String, talk: &mut Talk) -> Made<()> {
    let (mut left, mut right) = (body[..s.from].trim(), body[s.to..].trim().to_owned());
    // Signs behind the second name wake, end, make or destroy.
    let mut acts = vec![];
    loop {
        let before = right.len();
        // The colour of a bar is not used.
        if let Some((r, _)) = right.rsplit_once(' ').filter(|p| p.1.starts_with('#')) {
            right = r.trim().to_owned();
        }
        for k in ["++", "--", "**", "!!"] {
            if let Some(r) = right.strip_suffix(k) {
                right = r.trim().to_owned();
                acts.push(k);
            }
        }
        if right.len() == before || acts.len() > 4 {
            break;
        }
    }
    acts.reverse();
    if matches!(left, "[" | "?" | "[o" | "[x") {
        left = "";
    }
    if matches!(right.as_str(), "]" | "?" | "o]" | "x]") {
        right.clear();
    }
    let mut who = |t: &str| {
        if t.is_empty() {
            return None;
        }
        Some(match t.split_once(" as ") {
            Some((a, z)) if a.trim().starts_with('"') => {
                let i = c.actor(name(z));
                c.s.actors[i].label = words(a.trim());
                i
            }
            _ => c.actor(name(t)),
        })
    };
    let (from, to) = (who(left), who(&right));
    if from.is_none() && to.is_none() {
        return l.bad("a message needs somebody at one end");
    }
    if acts.contains(&"**") {
        talk.born = to;
    }
    c.s.events.push(Event::Message {
        from,
        to,
        text,
        dashed: s.dashed,
        tips: s.tips,
        colour: s.colour,
    });
    if let Some(i) = talk.born.filter(|i| Some(*i) == to) {
        c.s.events.push(Event::Birth(i));
        talk.born = None;
    }
    for k in acts {
        match (k, from, to) {
            ("++", from, Some(z)) => {
                c.s.events.push(Event::Wake(z));
                talk.calls.push((z, from.unwrap_or(z)));
            }
            ("--", Some(a), _) => c.s.events.push(Event::Sleep(a)),
            ("!!", _, Some(z)) => c.s.events.push(Event::Death(z)),
            _ => {}
        }
    }
    talk.last = Some((from, to));
    Ok(())
}
/// Puts participants with a number where it says; the others keep their places behind them.
fn sorted(s: &mut Sequence, order: &[(usize, f64)]) {
    let rank = |i: usize| order.iter().rev().find(|o| o.0 == i).map_or(0.0, |o| o.1);
    let mut all: Vec<usize> = (0..s.actors.len()).collect();
    all.sort_by(|a, z| rank(*a).total_cmp(&rank(*z)));
    let mut now = vec![0; all.len()];
    for (new, old) in all.iter().enumerate() {
        now[*old] = new;
    }
    s.actors = all.iter().map(|i| s.actors[*i].clone()).collect();
    for e in &mut s.events {
        match e {
            Event::Message { from, to, .. } => {
                for i in from.iter_mut().chain(to) {
                    *i = now[*i];
                }
            }
            Event::Note { from, to, .. } => (*from, *to) = (now[*from], now[*to]),
            Event::Wake(i) | Event::Sleep(i) | Event::Birth(i) | Event::Death(i) => *i = now[*i],
            _ => {}
        }
    }
}
/// A note or reference whose lines follow.
struct Long {
    side: Side,
    from: usize,
    to: usize,
    lines: Vec<String>,
    no: usize,
}
pub fn read(p: &Page) -> Made<Sequence> {
    let mut c = Cast::default();
    c.s.title = p.title.clone();
    c.s.feet = !p.hidden.iter().any(|h| h.contains("footbox"));
    let mut order: Vec<(usize, f64)> = vec![];
    let mut open: Vec<(bool, usize)> = vec![];
    let mut group = None;
    let mut long: Option<Long> = None;
    let mut talk = Talk::default();
    let push_note = |c: &mut Cast, side, from, to, text: String| {
        c.s.events.push(Event::Note { side, from, to, text });
    };
    for l in &p.lines {
        let t = l.text.as_str();
        if let Some(n) = &mut long {
            let low = t.replace(' ', "").to_ascii_lowercase();
            if matches!(low.as_str(), "endnote" | "endref" | "endhnote" | "endrnote") {
                push_note(&mut c, n.side, n.from, n.to, n.lines.join("\n"));
                long = None;
            } else {
                n.lines.push(words(t));
            }
            continue;
        }
        let (mut word, mut rest) = l.word();
        let mut maker = false;
        if word == "create" {
            maker = true;
            (word, rest) = rest.split_once(' ').unwrap_or((rest, ""));
            if !ROLES.iter().any(|r| r.0 == word) {
                (word, rest) = ("participant", l.word().1);
            }
        }
        if let Some((_, role)) = ROLES.iter().find(|r| r.0 == word && !rest.is_empty()) {
            let (mut head, kind, fill) = extras(rest);
            let mut place = None;
            if let Some((h, n)) = head
                .rsplit_once(" order ")
                .map(|(h, n)| (h.to_owned(), n.parse::<f64>().ok()))
            {
                (head, place) = (h, n);
            }
            let (id, shown) = match head.split_once(" as ") {
                // The words stand in quotes, on either side.
                Some((a, z)) if z.trim().starts_with('"') => (name(a).to_owned(), words(z.trim())),
                Some((a, z)) => (name(z).to_owned(), words(a.trim())),
                None => (name(&head).to_owned(), words(&head)),
            };
            let i = c.actor(&id);
            let a = &mut c.s.actors[i];
            a.label = match kind {
                Some(k) => format!("<i>\u{AB}{k}\u{BB}</i><br/>{shown}"),
                None => shown,
            };
            (a.role, a.fill, a.group) = (*role, fill, group);
            order.extend(place.map(|p| (i, p)));
            if maker {
                talk.born = Some(i);
            }
            continue;
        }
        match word {
            "box" => {
                let (head, _, fill) = extras(&format!("box {rest}"));
                c.s.groups.push((words(head.trim_start_matches("box").trim()), fill));
                group = Some(c.s.groups.len() - 1);
                open.push((true, l.no));
                continue;
            }
            "activate" | "deactivate" => {
                let (who, _, _) = extras(rest);
                let i = c.actor(name(&who));
                c.s.events.push(if word == "activate" {
                    Event::Wake(i)
                } else {
                    Event::Sleep(i)
                });
                continue;
            }
            "destroy" => {
                let i = c.actor(name(rest));
                c.s.events.push(Event::Sleep(i));
                c.s.events.push(Event::Death(i));
                continue;
            }
            "autonumber" => {
                let v: Vec<f64> = rest
                    .split_whitespace()
                    .filter_map(|v| v.parse().ok())
                    .filter(|v: &f64| v.abs() < 1e9)
                    .collect();
                c.s.events.push(Event::Count(
                    (rest != "stop").then(|| (v.first().copied().unwrap_or(1.0), v.get(1).copied().unwrap_or(1.0))),
                ));
                continue;
            }
            "autoactivate" => return l.bad("“autoactivate” is not supported; ++ and -- are"),
            "alt" | "opt" | "loop" | "par" | "break" | "critical" | "group" => {
                if open.len() > 30 {
                    return l.bad("frames stand in each other more than 30 times");
                }
                let own = word == "group" && !rest.is_empty();
                c.s.events.push(Event::Open {
                    kind: if own { words(rest) } else { word.to_owned() },
                    text: if own { String::new() } else { words(rest) },
                    fill: None,
                });
                open.push((false, l.no));
                continue;
            }
            "else" => {
                if open.last().is_none_or(|o| o.0) {
                    return l.bad("“else” stands outside of a frame");
                }
                c.s.events.push(Event::Else(words(rest)));
                continue;
            }
            "end" => {
                match open.pop() {
                    Some((true, _)) => group = None,
                    Some(_) => c.s.events.push(Event::Close),
                    None => return l.bad("“end” without a beginning"),
                }
                continue;
            }
            "return" => {
                let Some((from, to)) = talk.calls.pop() else {
                    return l.bad("“return” needs a message with ++ before it");
                };
                c.s.events.push(Event::Message {
                    from: Some(from),
                    to: Some(to),
                    text: words(rest),
                    dashed: true,
                    tips: [Tip::None, Tip::Arrow],
                    colour: None,
                });
                c.s.events.push(Event::Sleep(from));
                continue;
            }
            "note" | "hnote" | "rnote" | "ref" => {
                let (head, text) = match rest.split_once(':') {
                    Some((a, z)) => (a, Some(words(z))),
                    None => (rest, None),
                };
                let (head, _, _) = extras(head);
                let refers = word == "ref";
                let sides = [("left", Side::Left), ("right", Side::Right), ("over", Side::Over)];
                let Some((side, r)) = sides.iter().find_map(|(k, s)| Some((*s, head.strip_prefix(k)?))) else {
                    return l.bad("a note stands “left”, “right” or “over” somebody");
                };
                let r = r.trim().strip_prefix("of ").unwrap_or(r.trim());
                let (from, to) = if r.is_empty() {
                    match talk.last {
                        Some((a, z)) => {
                            let ends: Vec<usize> = a.into_iter().chain(z).collect();
                            // Beside the last message, on the outer side.
                            let i = if side == Side::Left {
                                ends.iter().min()
                            } else {
                                ends.iter().max()
                            };
                            i.map_or((0, 0), |i| (*i, *i))
                        }
                        None => return l.bad("this note needs a message before it, or the name of somebody"),
                    }
                } else {
                    let mut who = r.split(',').map(name);
                    let a = c.actor(who.next().unwrap_or(""));
                    let z = who.next_back().map_or(a, |z| c.actor(z));
                    (a, z)
                };
                let text = text.map(|t| if refers { format!("<b>ref</b>  {t}") } else { t });
                match text {
                    Some(t) => push_note(&mut c, side, from, to, t),
                    None => {
                        long = Some(Long {
                            side,
                            from,
                            to,
                            lines: if refers { vec!["<b>ref</b>".into()] } else { vec![] },
                            no: l.no,
                        });
                    }
                }
                continue;
            }
            _ => {}
        }
        if t.starts_with("==") {
            c.s.events.push(Event::Divider(words(t.trim_matches('='))));
            continue;
        }
        if t.starts_with("...") {
            let w = words(t.trim_matches('.'));
            c.s.events.push(if w.is_empty() {
                Event::Space(16.0)
            } else {
                Event::Divider(w)
            });
            continue;
        }
        if t.starts_with("||") {
            let v = t.trim_matches('|').parse::<f64>().unwrap_or(14.0);
            c.s.events.push(Event::Space(v.clamp(0.0, 400.0)));
            continue;
        }
        let (body, text) = cut(t);
        let Some(s) = sign(body) else {
            return l.bad(format!(
                "“{}” is not understood in a sequence",
                t.chars().take(40).collect::<String>()
            ));
        };
        message(&mut c, l, body, s, words(text), &mut talk)?;
        if c.s.events.len() > 4000 || c.s.actors.len() > 200 {
            return l.bad("more than 200 participants or 4000 steps are not drawn");
        }
    }
    if let Some(n) = long {
        return Err(trouble(n.no, 0, "“end note” is missing for what begins here"));
    }
    if let Some((_, no)) = open.last() {
        return Err(trouble(*no, 0, "“end” is missing for what begins here"));
    }
    if !order.is_empty() {
        sorted(&mut c.s, &order);
    }
    Ok(c.s)
}
