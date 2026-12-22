//! What a form field works out or accepts, as data. The few well-known calls that forms use for sums, limits
//! and formats are read and written as text; nothing in a document is ever run.
use crate::doc::{read_text, Doc};
use ff_core::{FfError, FieldRule, Reckon, Result};
use lopdf::{Dictionary, Object};

/// How a number is written.
#[derive(Clone, Default, PartialEq, Debug)]
pub struct Shape {
    pub decimals: Option<u8>,
    /// Groups thousands, and the comma is the decimal sign.
    pub grouped: bool,
    pub comma: bool,
    pub before: String,
    pub after: String,
}

/// `Name(argument, …)` with strings, numbers, true, false and flat lists as arguments.
fn call(s: &str) -> Option<(String, Vec<Vec<String>>)> {
    let s = s.trim().trim_end_matches(';').trim_end();
    let open = s.find('(')?;
    let name = s[..open].trim();
    let body: Vec<char> = s[open + 1..].strip_suffix(')')?.chars().collect();
    if name.is_empty() || !name.chars().all(|c| c.is_ascii_alphanumeric() || c == '_') {
        return None;
    }
    let (mut args, mut i) = (vec![], 0);
    let skip = |i: &mut usize| {
        while body.get(*i).is_some_and(|c| c.is_whitespace()) {
            *i += 1;
        }
    };
    let one = |i: &mut usize| -> Option<String> {
        let c = *body.get(*i)?;
        let mut out = String::new();
        if c == '"' || c == '\'' {
            *i += 1;
            loop {
                match *body.get(*i)? {
                    '\\' => {
                        *i += 1;
                        let e = *body.get(*i)?;
                        if e == 'u' {
                            let h: String = body.get(*i + 1..*i + 5)?.iter().collect();
                            out.push(char::from_u32(u32::from_str_radix(&h, 16).ok()?)?);
                            *i += 4;
                        } else if e.is_ascii_alphanumeric() {
                            return None;
                        } else {
                            out.push(e);
                        }
                    }
                    q if q == c => break,
                    q => out.push(q),
                }
                *i += 1;
            }
            *i += 1;
        } else {
            while let Some(c) = body
                .get(*i)
                .filter(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | '+'))
            {
                out.push(*c);
                *i += 1;
            }
            if out.is_empty() || out.parse::<f64>().is_err() && !matches!(out.as_str(), "true" | "false") {
                return None;
            }
        }
        Some(out)
    };
    skip(&mut i);
    while i < body.len() {
        let rest: String = body[i..].iter().take(12).collect();
        let close = if body[i] == '[' {
            i += 1;
            Some(']')
        } else if rest.starts_with("new Array") {
            i += 9;
            skip(&mut i);
            if body.get(i) != Some(&'(') {
                return None;
            }
            i += 1;
            Some(')')
        } else {
            None
        };
        let mut list = vec![];
        if let Some(close) = close {
            skip(&mut i);
            while body.get(i) != Some(&close) {
                list.push(one(&mut i)?);
                skip(&mut i);
                if body.get(i) == Some(&',') {
                    i += 1;
                    skip(&mut i);
                }
            }
            i += 1;
        } else {
            list.push(one(&mut i)?);
        }
        args.push(list);
        skip(&mut i);
        match body.get(i) {
            None => break,
            Some(',') => i += 1,
            _ => return None,
        }
        skip(&mut i);
    }
    Some((name.into(), args))
}
fn quoted(s: &str) -> String {
    let mut o = String::from("\"");
    for c in s.chars() {
        match c {
            '"' | '\\' => {
                o.push('\\');
                o.push(c);
            }
            c if c.is_ascii() && !c.is_ascii_control() => o.push(c),
            c => {
                let mut b = [0; 2];
                c.encode_utf16(&mut b).iter().for_each(|u| o += &format!("\\u{u:04x}"));
            }
        }
    }
    o + "\""
}

/// The rule of a field, how its numbers are written, and whether it holds a script beyond that.
pub fn read(doc: &Doc, d: &Dictionary) -> (Option<FieldRule>, Shape, bool) {
    let (mut r, mut shape, mut unknown, mut any) = (FieldRule::default(), Shape::default(), false, false);
    for (key, o) in doc.sub(d, "AA").into_iter().flat_map(|a| a.iter()) {
        let js = doc.get(o).as_dict().ok().and_then(|a| {
            let js = doc.key(a, "JS")?;
            match js {
                Object::Stream(s) => String::from_utf8(doc.stream_data(s).ok()?).ok(),
                o => read_text(o),
            }
        });
        let Some((name, a)) = js.as_deref().and_then(call) else {
            unknown = true;
            continue;
        };
        let flat = |i: usize| a.get(i).and_then(|v| v.first()).cloned().unwrap_or_default();
        let number = |i: usize| flat(i).parse::<f64>().ok();
        match (key.as_slice(), name.as_str()) {
            (b"C", "AFSimple_Calculate") => {
                r.reckon = match flat(0).as_str() {
                    "SUM" => Some(Reckon::Sum),
                    "PRD" => Some(Reckon::Product),
                    "AVG" => Some(Reckon::Average),
                    "MIN" => Some(Reckon::Least),
                    "MAX" => Some(Reckon::Greatest),
                    _ => None,
                };
                let names = a.get(1).cloned().unwrap_or_default();
                r.from = if names.len() == 1 {
                    names[0].split(',').map(|n| n.trim().to_owned()).collect()
                } else {
                    names
                };
                unknown |= r.reckon.is_none();
                any = true;
            }
            (b"V", "AFRange_Validate") => {
                r.least = (flat(0) == "true").then(|| number(1)).flatten();
                r.most = (flat(2) == "true").then(|| number(3)).flatten();
                any = true;
            }
            (b"F", "AFNumber_Format") => {
                let n = number(0).unwrap_or(2.0).clamp(0.0, 10.0) as u8;
                r.decimals = Some(n);
                let style = number(1).unwrap_or(0.0) as i64;
                let money = flat(4);
                let first = flat(5) == "true";
                shape = Shape {
                    decimals: Some(n),
                    grouped: matches!(style, 0 | 2),
                    comma: matches!(style, 2 | 3),
                    before: if first { money.clone() } else { String::new() },
                    after: if first { String::new() } else { money },
                };
                any = true;
            }
            (b"F", "AFDate_FormatEx") => {
                r.date = Some(flat(0));
                any = true;
            }
            // These only watch the typing for the formats above.
            (b"K", "AFNumber_Keystroke" | "AFDate_KeystrokeEx") => {}
            _ => unknown = true,
        }
    }
    if let Some(n) = doc.key(d, "MaxLen").and_then(crate::doc::num).filter(|n| *n > 0.0) {
        r.longest = Some(n as u32);
        any = true;
    }
    (any.then_some(r), shape, unknown)
}

/// Writes a rule in the form other programs understand.
pub fn write(d: &mut Dictionary, r: &FieldRule) -> Result<()> {
    let js = |s: String| {
        Object::Dictionary(Dictionary::from_iter([
            ("S", crate::doc::name("JavaScript")),
            ("JS", crate::doc::text(&s)),
        ]))
    };
    let bad = |s: &str| Err(FfError::invalid(s));
    if r.date.is_some() && (r.reckon.is_some() || r.decimals.is_some() || r.least.is_some() || r.most.is_some()) {
        return bad("a field holds either a date or a number");
    }
    if r.reckon.is_some() && r.from.is_empty() {
        return bad("choose the fields to calculate with");
    }
    if let (Some(a), Some(b)) = (r.least, r.most) {
        if a > b {
            return bad("the smallest value is larger than the largest");
        }
    }
    if [r.least, r.most].into_iter().flatten().any(|v| !v.is_finite()) {
        return bad("a limit is not a number");
    }
    let mut aa = Dictionary::new();
    if let Some(how) = r.reckon {
        let how = match how {
            Reckon::Sum => "SUM",
            Reckon::Product => "PRD",
            Reckon::Average => "AVG",
            Reckon::Least => "MIN",
            Reckon::Greatest => "MAX",
        };
        let names: Vec<String> = r.from.iter().map(|n| quoted(n)).collect();
        aa.set(
            "C",
            js(format!(
                "AFSimple_Calculate(\"{how}\", new Array({}));",
                names.join(", ")
            )),
        );
    }
    if r.least.is_some() || r.most.is_some() {
        aa.set(
            "V",
            js(format!(
                "AFRange_Validate({}, {}, {}, {});",
                r.least.is_some(),
                r.least.unwrap_or(0.0),
                r.most.is_some(),
                r.most.unwrap_or(0.0)
            )),
        );
    }
    let decimals = r
        .decimals
        .or((r.least.is_some() || r.most.is_some() || r.reckon.is_some()).then_some(2));
    if let Some(n) = decimals {
        if n > 10 {
            return bad("use at most 10 digits after the point");
        }
        for (k, f) in [("F", "Format"), ("K", "Keystroke")] {
            aa.set(k, js(format!("AFNumber_{f}({n}, 1, 0, 0, \"\", true);")));
        }
    }
    if let Some(p) = &r.date {
        if date(p, 2026, 1, 31).is_none() {
            return bad("write a date format with yyyy, mm and dd, such as dd/mm/yyyy");
        }
        for (k, f) in [("F", "FormatEx"), ("K", "KeystrokeEx")] {
            aa.set(k, js(format!("AFDate_{f}({});", quoted(p))));
        }
    }
    if aa.is_empty() {
        d.remove(b"AA");
    } else {
        d.set("AA", aa);
    }
    match r.longest {
        Some(n) if n > 0 => d.set("MaxLen", n as i64),
        _ => {
            d.remove(b"MaxLen");
        }
    }
    Ok(())
}

/// Reads a number as people type it: `1,250.50`, `1.250,50`, `1 250.50`.
pub fn number(s: &str, shape: &Shape) -> Option<f64> {
    let mut t: String = s
        .trim()
        .trim_start_matches(shape.before.trim())
        .trim_end_matches(shape.after.trim())
        .chars()
        .filter(|c| !c.is_whitespace() && *c != '\u{A0}' && *c != '\u{202F}')
        .collect();
    let (dot, comma) = (t.rfind('.'), t.rfind(','));
    let point = match (dot, comma) {
        (Some(d), Some(c)) => Some(d.max(c)),
        (None, Some(c)) => {
            let thousands = t.matches(',').count() > 1 || !shape.comma && t.len() - c == 4;
            (!thousands).then_some(c)
        }
        (Some(d), None) => {
            let thousands = t.matches('.').count() > 1 || shape.comma && t.len() - d == 4;
            (!thousands).then_some(d)
        }
        _ => None,
    };
    t = t
        .char_indices()
        .filter_map(|(i, c)| match c {
            '.' | ',' if Some(i) == point => Some('.'),
            '.' | ',' => None,
            c => Some(c),
        })
        .collect();
    let plain = !t.is_empty() && t.chars().all(|c| c.is_ascii_digit() || matches!(c, '.' | '-' | '+'));
    plain.then(|| t.parse().ok()).flatten()
}
/// A number for the file: a plain point, and only the digits that are wanted.
pub fn stored(v: f64, decimals: Option<u8>) -> String {
    let s = match decimals {
        // Halves are rounded away from zero, as on paper. The nudge undoes binary fractions such as 1.005.
        Some(n) => {
            let k = 10f64.powi(n as i32);
            format!("{:.*}", n as usize, (v * k * (1.0 + 1e-14)).round() / k)
        }
        None => {
            let t = format!("{v:.9}");
            t.trim_end_matches('0').trim_end_matches('.').to_owned()
        }
    };
    if s.trim_start_matches('-').chars().all(|c| matches!(c, '0' | '.')) {
        s.trim_start_matches('-').to_owned()
    } else {
        s
    }
}
/// The value as its field shows it.
pub fn shown(value: &str, shape: &Shape) -> String {
    let Some((n, v)) = shape.decimals.zip(number(value, shape)) else {
        return value.to_owned();
    };
    let s = stored(v, Some(n));
    let (sign, s) = s.strip_prefix('-').map_or(("", s.as_str()), |r| ("-", r));
    let (whole, part) = s.split_once('.').unwrap_or((s, ""));
    let mut w = String::new();
    for (i, c) in whole.chars().enumerate() {
        if shape.grouped && i > 0 && (whole.len() - i) % 3 == 0 {
            w.push(if shape.comma { '.' } else { ',' });
        }
        w.push(c);
    }
    if !part.is_empty() {
        w.push(if shape.comma { ',' } else { '.' });
        w += part;
    }
    format!("{sign}{}{w}{}", shape.before, shape.after)
}

const MONTHS: [&str; 12] = [
    "January",
    "February",
    "March",
    "April",
    "May",
    "June",
    "July",
    "August",
    "September",
    "October",
    "November",
    "December",
];
fn tokens(p: &str) -> Vec<String> {
    let mut v: Vec<String> = vec![];
    for c in p.chars() {
        match v.last_mut() {
            Some(l) if c.is_ascii_alphabetic() && l.starts_with(c) => l.push(c),
            _ => v.push(c.into()),
        }
    }
    v
}
/// A date in a format of `d`, `dd`, `m`, `mm`, `mmm`, `mmmm`, `yy` and `yyyy`.
fn date(p: &str, y: u32, m: u32, d: u32) -> Option<String> {
    let (mut out, mut seen) = (String::new(), [false; 3]);
    let month = MONTHS.get(m.checked_sub(1)? as usize)?;
    for t in tokens(p) {
        match t.as_str() {
            "yyyy" => out += &format!("{y:04}"),
            "yy" => out += &format!("{:02}", y % 100),
            "m" => out += &m.to_string(),
            "mm" => out += &format!("{m:02}"),
            "mmm" => out += &month[..3],
            "mmmm" => out += month,
            "d" => out += &d.to_string(),
            "dd" => out += &format!("{d:02}"),
            t if t.chars().all(|c| !c.is_ascii_alphabetic()) => out += t,
            _ => return None,
        }
        match t.as_bytes()[0] {
            b'y' => seen[0] = true,
            b'm' => seen[1] = true,
            b'd' => seen[2] = true,
            _ => {}
        }
    }
    seen.iter().all(|s| *s).then_some(out)
}
/// Brings a date, typed in the field's own format or as 2026-01-31, into the field's format.
fn dated(s: &str, p: &str) -> Option<String> {
    let s = s.trim();
    let parse = |p: &str| -> Option<(u32, u32, u32)> {
        let (mut rest, mut v) = (s, [0u32; 3]);
        for t in tokens(p) {
            let digits = |most: usize| {
                let n = rest.bytes().take(most).take_while(u8::is_ascii_digit).count();
                (n > 0).then(|| (rest[..n].parse::<u32>().unwrap_or(0), n))
            };
            match t.as_str() {
                "yyyy" => {
                    let (y, n) = digits(4)?;
                    if n != 4 {
                        return None;
                    }
                    (v[0], rest) = (y, &rest[n..]);
                }
                "yy" => {
                    let (y, n) = digits(4)?;
                    v[0] = match n {
                        2 if y < 50 => 2000 + y,
                        2 => 1900 + y,
                        4 => y,
                        _ => return None,
                    };
                    rest = &rest[n..];
                }
                "m" | "mm" => {
                    let (m, n) = digits(2)?;
                    (v[1], rest) = (m, &rest[n..]);
                }
                "mmm" | "mmmm" => {
                    let n = rest.bytes().take_while(u8::is_ascii_alphabetic).count();
                    let w = rest[..n].to_ascii_lowercase();
                    let i = MONTHS
                        .iter()
                        .position(|m| n >= 3 && m.to_ascii_lowercase().starts_with(&w))?;
                    (v[1], rest) = (i as u32 + 1, &rest[n..]);
                }
                "d" | "dd" => {
                    let (d, n) = digits(2)?;
                    (v[2], rest) = (d, &rest[n..]);
                }
                t => rest = rest.strip_prefix(t)?,
            }
        }
        let [y, m, d] = v;
        let leap = y % 4 == 0 && y % 100 != 0 || y % 400 == 0;
        let last = match m {
            2 => 28 + u32::from(leap),
            4 | 6 | 9 | 11 => 30,
            1..=12 => 31,
            _ => return None,
        };
        (rest.is_empty() && (1..=last).contains(&d)).then_some((y, m, d))
    };
    let (y, m, d) = parse(p).or_else(|| parse("yyyy-mm-dd"))?;
    date(p, y, m, d)
}

/// The value to store, or why the field refuses it.
pub fn accept(field: &str, value: &str, r: &FieldRule, shape: &Shape) -> Result<String> {
    if value.trim().is_empty() {
        return Ok(value.to_owned());
    }
    let no = |why: String| Err(FfError::invalid(format!("“{field}” {why}")));
    if let Some(p) = &r.date {
        // A format with other parts, such as the time, can't be judged here.
        if date(p, 2026, 1, 31).is_none() {
            return Ok(value.to_owned());
        }
        return match dated(value, p) {
            Some(d) => Ok(d),
            None => no(format!("needs a date written as {p}")),
        };
    }
    if r.decimals.is_none() && r.least.is_none() && r.most.is_none() {
        return Ok(value.to_owned());
    }
    let Some(v) = number(value, shape) else {
        return no("needs a number".into());
    };
    if let Some(l) = r.least.filter(|l| v < *l) {
        return no(format!("needs {l} or more"));
    }
    if let Some(m) = r.most.filter(|m| v > *m) {
        return no(format!("needs {m} or less"));
    }
    Ok(stored(v, r.decimals))
}

/// The result over the values of other fields. An empty field counts as zero, as in other viewers.
pub fn reckon(how: Reckon, values: &[f64]) -> f64 {
    let n = values.len().max(1) as f64;
    match how {
        Reckon::Sum => values.iter().sum(),
        Reckon::Product => values.iter().product(),
        Reckon::Average => values.iter().sum::<f64>() / n,
        Reckon::Least => values.iter().copied().reduce(f64::min).unwrap_or(0.0),
        Reckon::Greatest => values.iter().copied().reduce(f64::max).unwrap_or(0.0),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn well_known_calls_are_read_and_others_are_not() {
        let c = call(r#"AFSimple_Calculate("SUM", new Array ("a \"b\"", "c.d"));"#).unwrap();
        assert_eq!(c.1[1], ["a \"b\"", "c.d"]);
        assert_eq!(call("AFRange_Validate(true, 0, false, -1.5)").unwrap().1.len(), 4);
        assert_eq!(call(r#"f(["x", "y"], 'z')"#).unwrap().1, [vec!["x", "y"], vec!["z"]]);
        for s in [
            "event.value = 1",
            "f(g())",
            "f(a)",
            "f(1); g(2)",
            "app.alert('x')",
            "f(\"a\" + \"b\")",
            "f(",
            "",
        ] {
            assert!(call(s).is_none(), "{s}");
        }
    }
    #[test]
    fn rules_survive_a_round_trip() {
        let d = Doc::blank();
        for r in [
            FieldRule {
                reckon: Some(Reckon::Average),
                from: vec!["Größe \"x\"".into(), "b".into()],
                decimals: Some(1),
                ..Default::default()
            },
            FieldRule {
                decimals: Some(0),
                least: Some(-2.5),
                most: Some(9.0),
                longest: Some(4),
                ..Default::default()
            },
            FieldRule {
                date: Some("dd/mm/yyyy".into()),
                ..Default::default()
            },
        ] {
            let mut f = Dictionary::new();
            write(&mut f, &r).unwrap();
            assert_eq!(read(&d, &f), (Some(r.clone()), read(&d, &f).1, false), "{r:?}");
        }
        let odd = FieldRule {
            date: Some("dd/mm".into()),
            ..Default::default()
        };
        assert!(write(&mut Dictionary::new(), &odd).is_err());
    }
    #[test]
    fn numbers_and_dates_are_understood_as_typed() {
        let (us, eu) = (
            Shape {
                decimals: Some(2),
                grouped: true,
                before: "€".into(),
                ..Default::default()
            },
            Shape {
                decimals: Some(2),
                grouped: true,
                comma: true,
                ..Default::default()
            },
        );
        for (s, shape, v) in [
            ("1,250.50", &us, 1250.5),
            ("€1,250", &us, 1250.0),
            ("1.250,50", &eu, 1250.5),
            ("1.250", &eu, 1250.0),
            ("0,5", &us, 0.5),
            ("-3", &us, -3.0),
            ("1 250 000", &us, 1_250_000.0),
        ] {
            assert_eq!(number(s, shape), Some(v), "{s}");
        }
        assert!(number("12a", &us).is_none() && number("", &us).is_none() && number("1e5", &us).is_none());
        assert_eq!(shown("1234567.891", &us), "€1,234,567.89");
        assert_eq!(shown("-1234.5", &eu), "-1.234,50");
        assert_eq!(
            (stored(1.005, Some(2)), stored(0.1 + 0.2, None)),
            ("1.01".into(), "0.3".into())
        );
        assert_eq!(stored(-0.001, Some(2)), "0.00");
        assert_eq!(dated("2024-02-29", "d mmmm yyyy").as_deref(), Some("29 February 2024"));
        assert_eq!(dated("29 feb 2024", "d mmm yyyy").as_deref(), Some("29 Feb 2024"));
        assert_eq!(dated("3/4/26", "dd/mm/yyyy"), None);
        for bad in ["2025-02-29", "31/04/2026", "2026-13-01", "soon"] {
            assert_eq!(dated(bad, "dd/mm/yyyy"), None, "{bad}");
        }
    }
}
