//! Style sheets of saved web pages: the part of CSS that matters on paper.
use super::ink::Rgb;
use std::{collections::HashMap, rc::Rc};

/// What one element looks like to a selector.
pub trait Tree {
    fn tag(&self, n: usize) -> &str;
    fn attr(&self, n: usize, name: &str) -> Option<&str>;
    fn parent(&self, n: usize) -> Option<usize>;
    /// The element before it.
    fn previous(&self, n: usize) -> Option<usize>;
    /// Its place among the elements beside it, from one, and how many there are.
    fn place(&self, n: usize) -> (usize, usize);
}
#[derive(Debug, Clone)]
enum Test {
    Tag(String),
    Id(String),
    Class(String),
    Attr(String, char, String),
    /// a·n + b, counted from the start or the end.
    Nth(i64, i64, bool),
    Not(Vec<Test>),
    Root,
}
#[derive(Debug, Clone)]
struct Selector {
    /// From right to left, each with what joins it to the one on its right.
    parts: Vec<(char, Vec<Test>)>,
    weight: u32,
}
type Declarations = Rc<Vec<(String, String, bool)>>;
#[derive(Default)]
pub struct Sheet {
    rules: Vec<(Selector, Declarations)>,
    /// Rules by the tag, class or id their last part asks for.
    index: HashMap<String, Vec<usize>>,
    /// Size and margins asked for by the page.
    pub page: Vec<(String, String)>,
}
const RULES: usize = 60_000;

impl Sheet {
    /// Adds a style sheet. `wide` is the width of the page in pixels.
    pub fn add(&mut self, css: &str, wide: f64) {
        let mut plain = String::with_capacity(css.len());
        let mut rest = css;
        while let Some(i) = rest.find("/*") {
            plain += &rest[..i];
            rest = rest[i + 2..].split_once("*/").map_or("", |r| r.1);
        }
        plain += rest;
        self.block(&plain, wide, 0);
    }
    fn block(&mut self, css: &str, wide: f64, depth: usize) {
        let mut rest = css;
        while let Some(open) = find(rest, &['{', ';']) {
            let head = rest[..open]
                .trim()
                .trim_start_matches("<!--")
                .trim_start_matches("-->")
                .trim();
            if rest.as_bytes()[open] == b';' {
                rest = &rest[open + 1..];
                continue;
            }
            let body = &rest[open + 1..];
            let end = close(body);
            let inside = &body[..end];
            rest = body.get(end + 1..).unwrap_or("");
            if let Some(at) = head.strip_prefix('@') {
                let (name, ask) = at
                    .split_once(|c: char| c.is_whitespace() || c == '(')
                    .unwrap_or((at, ""));
                match name.to_ascii_lowercase().as_str() {
                    "media" if depth < 8 && media(&at[name.len()..], wide) => self.block(inside, wide, depth + 1),
                    "supports" | "layer" | "container" if depth < 8 => self.block(inside, wide, depth + 1),
                    "page" if ask.trim().is_empty() => {
                        self.page.extend(declarations(inside).into_iter().map(|d| (d.0, d.1)));
                    }
                    _ => {}
                }
                continue;
            }
            let list = Rc::new(declarations(inside));
            for s in split(head, ',') {
                if self.rules.len() >= RULES {
                    return;
                }
                let Some(s) = selector(s) else { continue };
                let last = &s.parts[0].1;
                let key = last.iter().find_map(|t| match t {
                    Test::Id(v) => Some(format!("#{v}")),
                    _ => None,
                });
                let key = key.or_else(|| {
                    last.iter().find_map(|t| match t {
                        Test::Class(v) => Some(format!(".{v}")),
                        _ => None,
                    })
                });
                let key = key.or_else(|| {
                    last.iter().find_map(|t| match t {
                        Test::Tag(v) => Some(v.clone()),
                        _ => None,
                    })
                });
                self.index
                    .entry(key.unwrap_or_default())
                    .or_default()
                    .push(self.rules.len());
                self.rules.push((s, list.clone()));
            }
        }
    }
    /// What applies to an element, the strongest last.
    pub fn of(&self, t: &impl Tree, n: usize) -> Vec<(String, String, bool)> {
        let mut keys = vec![String::new(), t.tag(n).to_owned()];
        keys.extend(t.attr(n, "id").map(|i| format!("#{i}")));
        let classes = t.attr(n, "class").unwrap_or("").split_ascii_whitespace();
        keys.extend(classes.take(100).map(|c| format!(".{c}")));
        let mut found: Vec<(u32, usize)> = vec![];
        for i in keys.iter().filter_map(|k| self.index.get(k)).flatten() {
            let s = &self.rules[*i].0;
            if matches(t, n, &s.parts, &mut 2_000) {
                found.push((s.weight, *i));
            }
        }
        found.sort_unstable();
        found.dedup();
        let all = found.iter().flat_map(|(_, i)| self.rules[*i].1.iter().cloned());
        all.collect()
    }
}
/// The first of some characters outside quotes and brackets.
fn find(s: &str, what: &[char]) -> Option<usize> {
    let (mut quote, mut deep, mut skip) = (None, 0usize, false);
    for (i, c) in s.char_indices() {
        if skip {
            skip = false;
            continue;
        }
        match (quote, c) {
            (_, '\\') => skip = true,
            (Some(q), _) => {
                if c == q || c == '\n' {
                    quote = None;
                }
            }
            (None, '"' | '\'') => quote = Some(c),
            (None, _) if deep == 0 && what.contains(&c) => return Some(i),
            (None, '(' | '[') => deep += 1,
            (None, ')' | ']') => deep = deep.saturating_sub(1),
            _ => {}
        }
    }
    None
}
/// Where the brace that is open is closed.
fn close(s: &str) -> usize {
    let (mut from, mut deep) = (0, 0);
    while let Some(i) = find(&s[from..], &['{', '}']) {
        let at = from + i;
        if s.as_bytes()[at] == b'{' {
            deep += 1;
        } else if deep == 0 {
            return at;
        } else {
            deep -= 1;
        }
        from = at + 1;
    }
    s.len()
}
/// Parts between a character that stands outside quotes and brackets.
pub fn split(s: &str, by: char) -> Vec<&str> {
    let mut out = vec![];
    let mut rest = s;
    while let Some(i) = find(rest, &[by]) {
        out.push(rest[..i].trim());
        rest = &rest[i + by.len_utf8()..];
    }
    out.push(rest.trim());
    out
}
pub fn declarations(s: &str) -> Vec<(String, String, bool)> {
    split(s, ';')
        .into_iter()
        .filter_map(|d| {
            let (k, v) = d.split_once(':')?;
            let k = k.trim();
            let k = if k.starts_with("--") {
                k.to_owned()
            } else {
                k.to_ascii_lowercase()
            };
            let v = v.trim();
            let (v, strong) = match v.rfind('!') {
                Some(i) if v[i + 1..].trim().eq_ignore_ascii_case("important") => (v[..i].trim(), true),
                _ => (v, false),
            };
            (!k.is_empty() && !k.contains(['{', '}']) && v.len() < 4_000_000).then(|| (k, v.to_owned(), strong))
        })
        .collect()
}
fn media(ask: &str, wide: f64) -> bool {
    split(&ask.to_ascii_lowercase(), ',').iter().any(|q| {
        let no = q.starts_with("not ");
        let q = q.trim_start_matches("not ").trim_start_matches("only ");
        let fits = q.split(" and ").all(|part| {
            let p = part.trim();
            let Some(p) = p.strip_prefix('(') else {
                return matches!(p, "" | "all" | "print");
            };
            let (k, v) = p.trim_end_matches(')').split_once(':').unwrap_or((p, ""));
            let px = length(v.trim(), 16.0, 16.0).map(|l| l / 0.75);
            match (k.trim(), px) {
                ("min-width", Some(v)) => wide >= v,
                ("max-width", Some(v)) => wide <= v,
                ("orientation", _) => v.trim() == "portrait",
                ("prefers-color-scheme", _) => v.trim() == "light",
                _ => false,
            }
        });
        fits != no
    })
}
fn selector(s: &str) -> Option<Selector> {
    let mut parts: Vec<(char, Vec<Test>)> = vec![];
    let (mut join, mut weight) = (' ', 0);
    let mut rest = s.trim();
    while !rest.is_empty() {
        let end = find(rest, &[' ', '\t', '\n', '\r', '>', '+', '~']).unwrap_or(rest.len());
        if end > 0 {
            let (t, w) = compound(&rest[..end])?;
            parts.push((join, t));
            weight += w;
            join = ' ';
        }
        rest = &rest[end..];
        while let Some(c) = rest
            .chars()
            .next()
            .filter(|c| c.is_whitespace() || matches!(c, '>' | '+' | '~'))
        {
            if !c.is_whitespace() {
                join = c;
            }
            rest = &rest[c.len_utf8()..];
        }
    }
    if parts.is_empty() || parts.len() > 40 {
        return None;
    }
    // Each part keeps what joins it to the part on its right.
    let joins: Vec<char> = parts.iter().map(|p| p.0).collect();
    for (i, p) in parts.iter_mut().enumerate() {
        p.0 = joins.get(i + 1).copied().unwrap_or(' ');
    }
    parts.reverse();
    Some(Selector { parts, weight })
}
fn compound(s: &str) -> Option<(Vec<Test>, u32)> {
    let mut out = vec![];
    let mut weight = 0;
    let mut rest = s;
    let name = |s: &str| {
        let e = s.find(|c: char| !(c.is_alphanumeric() || matches!(c, '-' | '_' | '\\') || !c.is_ascii()));
        e.unwrap_or(s.len())
    };
    while let Some(c) = rest.chars().next() {
        match c {
            '*' => rest = &rest[1..],
            '.' | '#' => {
                let e = 1 + name(&rest[1..]);
                let v = rest[1..e].replace('\\', "");
                if v.is_empty() {
                    return None;
                }
                weight += if c == '#' { 10_000 } else { 100 };
                out.push(if c == '#' { Test::Id(v) } else { Test::Class(v) });
                rest = &rest[e..];
            }
            '[' => {
                let e = rest.find(']')?;
                let t = &rest[1..e];
                let (k, op, v) = match t.find('=') {
                    Some(i) => {
                        let op = t[..i].chars().last().filter(|c| "~|^$*".contains(*c));
                        let k = &t[..i - op.map_or(0, char::len_utf8)];
                        (k, op.unwrap_or('='), t[i + 1..].trim().trim_matches(['"', '\'']))
                    }
                    None => (t, ' ', ""),
                };
                out.push(Test::Attr(k.trim().to_ascii_lowercase(), op, v.to_owned()));
                weight += 100;
                rest = &rest[e + 1..];
            }
            ':' => {
                let e = 1 + name(&rest[1..]);
                let word = rest[1..e].to_ascii_lowercase();
                rest = &rest[e..];
                let mut ask = "";
                if rest.starts_with('(') {
                    let e = find(&rest[1..], &[')'])? + 1;
                    ask = &rest[1..e];
                    rest = &rest[e + 1..];
                }
                weight += 100;
                match word.as_str() {
                    "first-child" | "first-of-type" => out.push(Test::Nth(0, 1, false)),
                    "last-child" | "last-of-type" => out.push(Test::Nth(0, 1, true)),
                    "nth-child" | "nth-of-type" | "nth-last-child" => {
                        let (a, b) = nth(ask)?;
                        out.push(Test::Nth(a, b, word == "nth-last-child"));
                    }
                    "not" => out.push(Test::Not(compound(ask.trim())?.0)),
                    "root" => out.push(Test::Root),
                    "link" | "any-link" => out.push(Test::Attr("href".into(), ' ', String::new())),
                    _ => return None,
                }
            }
            _ => {
                let e = name(rest);
                if e == 0 {
                    return None;
                }
                out.push(Test::Tag(rest[..e].to_ascii_lowercase()));
                weight += 1;
                rest = &rest[e..];
            }
        }
    }
    Some((out, weight))
}
fn nth(s: &str) -> Option<(i64, i64)> {
    let s: String = s.to_ascii_lowercase().split_whitespace().collect();
    match s.as_str() {
        "odd" => Some((2, 1)),
        "even" => Some((2, 0)),
        _ => match s.split_once('n') {
            Some((a, b)) => Some((
                match a {
                    "" | "+" => 1,
                    "-" => -1,
                    a => i64::from(a.parse::<i32>().ok()?),
                },
                if b.is_empty() {
                    0
                } else {
                    i64::from(b.parse::<i32>().ok()?)
                },
            )),
            None => Some((0, i64::from(s.parse::<i32>().ok()?))),
        },
    }
}
fn passes(t: &impl Tree, n: usize, tests: &[Test]) -> bool {
    tests.iter().all(|x| match x {
        Test::Tag(v) => t.tag(n) == v,
        Test::Id(v) => t.attr(n, "id") == Some(v),
        Test::Class(v) => t
            .attr(n, "class")
            .is_some_and(|c| c.split_ascii_whitespace().any(|c| c == v)),
        Test::Attr(k, op, v) => t.attr(n, k).is_some_and(|a| match op {
            '=' => a == v,
            '~' => a.split_ascii_whitespace().any(|a| a == v),
            '|' => a == v || a.strip_prefix(v.as_str()).is_some_and(|r| r.starts_with('-')),
            '^' => !v.is_empty() && a.starts_with(v.as_str()),
            '$' => !v.is_empty() && a.ends_with(v.as_str()),
            '*' => !v.is_empty() && a.contains(v.as_str()),
            _ => true,
        }),
        Test::Nth(a, b, back) => {
            let (i, all) = t.place(n);
            let i = if *back { all + 1 - i } else { i } as i64;
            if *a == 0 {
                i == *b
            } else {
                (i - b) % a == 0 && (i - b) / a >= 0
            }
        }
        Test::Not(v) => !passes(t, n, v),
        Test::Root => t.parent(n).is_none(),
    })
}
fn matches(t: &impl Tree, n: usize, parts: &[(char, Vec<Test>)], left: &mut usize) -> bool {
    if *left == 0 {
        return false;
    }
    *left -= 1;
    if !passes(t, n, &parts[0].1) {
        return false;
    }
    let Some(next) = parts.get(1) else { return true };
    let step = |n| match next.0 {
        '+' | '~' => t.previous(n),
        _ => t.parent(n),
    };
    let mut at = step(n);
    while let Some(m) = at {
        if matches(t, m, &parts[1..], left) {
            return true;
        }
        if matches!(next.0, '>' | '+') {
            return false;
        }
        at = step(m);
    }
    false
}

/// An absolute length in points. `em` and `rem` are given in points or pixels alike.
pub fn length(v: &str, em: f64, rem: f64) -> Option<f64> {
    let v = v.trim();
    let e = v.find(|c: char| c.is_ascii_alphabetic() || c == '%').unwrap_or(v.len());
    let n: f64 = v[..e].trim().parse().ok().filter(|n: &f64| n.is_finite())?;
    let k = match v[e..].to_ascii_lowercase().as_str() {
        "" if n == 0.0 => 0.0,
        "px" => 0.75,
        "pt" => 1.0,
        "em" => em,
        "rem" => rem,
        "ex" | "ch" => em * 0.5,
        "in" => 72.0,
        "cm" => 72.0 / 2.54,
        "mm" => 7.2 / 2.54,
        "pc" => 12.0,
        _ => return None,
    };
    Some((n * k).clamp(-20_000.0, 20_000.0))
}
/// A colour and how much it covers.
pub fn colour(v: &str) -> Option<(Rgb, f64)> {
    let v = v.trim().to_ascii_lowercase();
    if let Some(h) = v.strip_prefix('#') {
        let d: Vec<u8> = h
            .chars()
            .map(|c| c.to_digit(16).map(|d| d as u8))
            .collect::<Option<_>>()?;
        let two = |i: usize| {
            if d.len() < 6 {
                d[i] * 17
            } else {
                d[i * 2] * 16 + d[i * 2 + 1]
            }
        };
        return match d.len() {
            3 | 6 => Some(([two(0), two(1), two(2)], 1.0)),
            4 | 8 => Some(([two(0), two(1), two(2)], two(3) as f64 / 255.0)),
            _ => None,
        };
    }
    if let Some((f, rest)) = v.split_once('(') {
        let p: Vec<&str> = rest
            .trim_end_matches(')')
            .split([',', ' ', '/'])
            .filter(|p| !p.is_empty())
            .collect();
        let share = |i: usize, whole: f64| -> Option<f64> {
            let t = p.get(i)?.trim_end_matches("deg");
            match t.strip_suffix('%') {
                Some(t) => t.parse::<f64>().ok().map(|v| v / 100.0),
                None => t.parse::<f64>().ok().map(|v| v / whole),
            }
        };
        let alpha = share(3, 1.0).unwrap_or(1.0).clamp(0.0, 1.0);
        let byte = |v: f64| (v * 255.0).round().clamp(0.0, 255.0) as u8;
        return match f {
            "rgb" | "rgba" => Some((
                [byte(share(0, 255.0)?), byte(share(1, 255.0)?), byte(share(2, 255.0)?)],
                alpha,
            )),
            "hsl" | "hsla" => {
                let (h, s, l) = (share(0, 360.0)?.rem_euclid(1.0), share(1, 100.0)?, share(2, 100.0)?);
                let part = |n: f64| {
                    let k = (n + h * 12.0) % 12.0;
                    byte(l - s * l.min(1.0 - l) * (k - 3.0).min(9.0 - k).clamp(-1.0, 1.0))
                };
                Some(([part(0.0), part(8.0), part(4.0)], alpha))
            }
            _ => None,
        };
    }
    if v == "transparent" {
        return Some(([0; 3], 0.0));
    }
    let i = NAMES.binary_search_by(|n| n.0.cmp(v.as_str())).ok()?;
    let c = NAMES[i].1;
    Some(([(c >> 16) as u8, (c >> 8) as u8, c as u8], 1.0))
}
/// Named colours, in alphabetical order.
#[rustfmt::skip]
const NAMES: [(&str, u32); 148] = [
    ("aliceblue", 0xF0F8FF), ("antiquewhite", 0xFAEBD7), ("aqua", 0x00FFFF), ("aquamarine", 0x7FFFD4),
    ("azure", 0xF0FFFF), ("beige", 0xF5F5DC), ("bisque", 0xFFE4C4), ("black", 0x000000),
    ("blanchedalmond", 0xFFEBCD), ("blue", 0x0000FF), ("blueviolet", 0x8A2BE2), ("brown", 0xA52A2A),
    ("burlywood", 0xDEB887), ("cadetblue", 0x5F9EA0), ("chartreuse", 0x7FFF00), ("chocolate", 0xD2691E),
    ("coral", 0xFF7F50), ("cornflowerblue", 0x6495ED), ("cornsilk", 0xFFF8DC), ("crimson", 0xDC143C),
    ("cyan", 0x00FFFF), ("darkblue", 0x00008B), ("darkcyan", 0x008B8B), ("darkgoldenrod", 0xB8860B),
    ("darkgray", 0xA9A9A9), ("darkgreen", 0x006400), ("darkgrey", 0xA9A9A9), ("darkkhaki", 0xBDB76B),
    ("darkmagenta", 0x8B008B), ("darkolivegreen", 0x556B2F), ("darkorange", 0xFF8C00), ("darkorchid", 0x9932CC),
    ("darkred", 0x8B0000), ("darksalmon", 0xE9967A), ("darkseagreen", 0x8FBC8F), ("darkslateblue", 0x483D8B),
    ("darkslategray", 0x2F4F4F), ("darkslategrey", 0x2F4F4F), ("darkturquoise", 0x00CED1),
    ("darkviolet", 0x9400D3), ("deeppink", 0xFF1493), ("deepskyblue", 0x00BFFF), ("dimgray", 0x696969),
    ("dimgrey", 0x696969), ("dodgerblue", 0x1E90FF), ("firebrick", 0xB22222), ("floralwhite", 0xFFFAF0),
    ("forestgreen", 0x228B22), ("fuchsia", 0xFF00FF), ("gainsboro", 0xDCDCDC), ("ghostwhite", 0xF8F8FF),
    ("gold", 0xFFD700), ("goldenrod", 0xDAA520), ("gray", 0x808080), ("green", 0x008000),
    ("greenyellow", 0xADFF2F), ("grey", 0x808080), ("honeydew", 0xF0FFF0), ("hotpink", 0xFF69B4),
    ("indianred", 0xCD5C5C), ("indigo", 0x4B0082), ("ivory", 0xFFFFF0), ("khaki", 0xF0E68C),
    ("lavender", 0xE6E6FA), ("lavenderblush", 0xFFF0F5), ("lawngreen", 0x7CFC00), ("lemonchiffon", 0xFFFACD),
    ("lightblue", 0xADD8E6), ("lightcoral", 0xF08080), ("lightcyan", 0xE0FFFF),
    ("lightgoldenrodyellow", 0xFAFAD2), ("lightgray", 0xD3D3D3), ("lightgreen", 0x90EE90),
    ("lightgrey", 0xD3D3D3), ("lightpink", 0xFFB6C1), ("lightsalmon", 0xFFA07A), ("lightseagreen", 0x20B2AA),
    ("lightskyblue", 0x87CEFA), ("lightslategray", 0x778899), ("lightslategrey", 0x778899),
    ("lightsteelblue", 0xB0C4DE), ("lightyellow", 0xFFFFE0), ("lime", 0x00FF00), ("limegreen", 0x32CD32),
    ("linen", 0xFAF0E6), ("magenta", 0xFF00FF), ("maroon", 0x800000), ("mediumaquamarine", 0x66CDAA),
    ("mediumblue", 0x0000CD), ("mediumorchid", 0xBA55D3), ("mediumpurple", 0x9370DB),
    ("mediumseagreen", 0x3CB371), ("mediumslateblue", 0x7B68EE), ("mediumspringgreen", 0x00FA9A),
    ("mediumturquoise", 0x48D1CC), ("mediumvioletred", 0xC71585), ("midnightblue", 0x191970),
    ("mintcream", 0xF5FFFA), ("mistyrose", 0xFFE4E1), ("moccasin", 0xFFE4B5), ("navajowhite", 0xFFDEAD),
    ("navy", 0x000080), ("oldlace", 0xFDF5E6), ("olive", 0x808000), ("olivedrab", 0x6B8E23),
    ("orange", 0xFFA500), ("orangered", 0xFF4500), ("orchid", 0xDA70D6), ("palegoldenrod", 0xEEE8AA),
    ("palegreen", 0x98FB98), ("paleturquoise", 0xAFEEEE), ("palevioletred", 0xDB7093), ("papayawhip", 0xFFEFD5),
    ("peachpuff", 0xFFDAB9), ("peru", 0xCD853F), ("pink", 0xFFC0CB), ("plum", 0xDDA0DD),
    ("powderblue", 0xB0E0E6), ("purple", 0x800080), ("rebeccapurple", 0x663399), ("red", 0xFF0000),
    ("rosybrown", 0xBC8F8F), ("royalblue", 0x4169E1), ("saddlebrown", 0x8B4513), ("salmon", 0xFA8072),
    ("sandybrown", 0xF4A460), ("seagreen", 0x2E8B57), ("seashell", 0xFFF5EE), ("sienna", 0xA0522D),
    ("silver", 0xC0C0C0), ("skyblue", 0x87CEEB), ("slateblue", 0x6A5ACD), ("slategray", 0x708090),
    ("slategrey", 0x708090), ("snow", 0xFFFAFA), ("springgreen", 0x00FF7F), ("steelblue", 0x4682B4),
    ("tan", 0xD2B48C), ("teal", 0x008080), ("thistle", 0xD8BFD8), ("tomato", 0xFF6347), ("turquoise", 0x40E0D0),
    ("violet", 0xEE82EE), ("wheat", 0xF5DEB3), ("white", 0xFFFFFF), ("whitesmoke", 0xF5F5F5),
    ("yellow", 0xFFFF00), ("yellowgreen", 0x9ACD32),
];

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn colours_and_lengths_are_read_in_every_notation() {
        for v in [
            "red",
            "#f00",
            "#FF0000",
            "rgb(255, 0, 0)",
            "hsl(0 100% 50%)",
            "rgb(100%,0%,0%)",
        ] {
            assert_eq!(colour(v), Some(([255, 0, 0], 1.0)), "{v}");
        }
        assert_eq!(colour("rgba(0,0,0,.5)"), Some(([0; 3], 0.5)));
        assert_eq!(colour("#12345"), None);
        assert_eq!(colour("#äöü"), None);
        assert_eq!(length("16px", 10.0, 10.0), Some(12.0));
        assert_eq!(length("1.5em", 10.0, 12.0), Some(15.0));
        assert_eq!(length("5", 10.0, 10.0), None);
    }
    #[test]
    fn odd_style_sheets_end() {
        for s in [
            "{",
            "a{b:c",
            "a{{{{",
            "}}}",
            "@media{",
            "a[",
            "a[=",
            ":not(",
            "/*",
            "a:nth-child(99999999999n)",
            "ä{ö:ü}",
            "@",
        ] {
            Sheet::default().add(s, 700.0);
            Sheet::default().add(&format!("{s}{{x:y}}"), 700.0);
        }
    }
}
