//! How charts write numbers and days: the common patterns of Vega-Lite as patterns of a spreadsheet.

/// `,.2f`, `$,.0f`, `.1%`, `+d` and the like.
pub fn number(p: &str) -> Option<String> {
    let mut rest = p.trim();
    let mut take = |c: char| {
        let has = rest.starts_with(c);
        if has {
            rest = &rest[1..];
        }
        has
    };
    let plus = take('+');
    let money = take('$');
    let comma = take(',');
    let places = match rest.strip_prefix('.') {
        Some(r) => {
            let end = r.find(|c: char| !c.is_ascii_digit()).unwrap_or(r.len());
            rest = &r[end..];
            Some(r[..end].parse::<usize>().ok().filter(|v| *v <= 12)?)
        }
        None => None,
    };
    let cut = rest.starts_with('~');
    let kind = rest.trim_start_matches('~');
    let digit = if cut { "#" } else { "0" };
    let tail = |n: usize| {
        if n > 0 {
            format!(".{}", digit.repeat(n))
        } else {
            String::new()
        }
    };
    let whole = if comma { "#,##0" } else { "0" };
    let body = match kind {
        "f" => format!("{whole}{}", tail(places.unwrap_or(6))),
        "%" => format!("{whole}{}%", tail(places.unwrap_or(6))),
        "d" => whole.to_owned(),
        "e" => format!("0{}E+00", tail(places.unwrap_or(6))),
        "" if places.is_none() => format!("{whole}{}", if comma { "" } else { ".############" }),
        _ => return None,
    };
    let body = if money { format!("\"$\"{body}") } else { body };
    Some(if plus { format!("+{body};-{body};{body}") } else { body })
}
/// `%Y-%m-%d`, `%b %Y`, `%H:%M` and the like.
pub fn day(p: &str) -> Option<String> {
    let mut out = String::new();
    let mut chars = p.chars();
    while let Some(c) = chars.next() {
        if c != '%' {
            if c.is_ascii_alphabetic() || c == '"' {
                out.push('\\');
            }
            out.push(c);
            continue;
        }
        out += match chars.next()? {
            'Y' => "yyyy",
            'y' => "yy",
            'm' => "mm",
            'B' => "mmmm",
            'b' => "mmm",
            'd' => "dd",
            'e' => "d",
            'a' => "ddd",
            'A' => "dddd",
            'H' => "hh",
            'M' => "mm",
            'S' => "ss",
            '%' => "%",
            _ => return None,
        };
    }
    Some(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::builtin::numbers::show;
    #[test]
    fn patterns_write_what_they_promise() {
        let n = |v: f64, p: &str| show(v, &number(p).unwrap(), false).text;
        assert_eq!(n(1234.5, ",.2f"), "1,234.50");
        assert_eq!(n(0.256, ".1%"), "25.6%");
        assert_eq!(n(1234.4, "$,.0f"), "$1,234");
        assert_eq!(n(3.0, "+d"), "+3");
        assert_eq!(number("s"), None);
        let d = |p: &str| show(45_351.5, &day(p).unwrap(), false).text;
        assert_eq!(d("%Y-%m-%d"), "2024-02-29");
        assert_eq!(d("%b %Y"), "Feb 2024");
        assert_eq!(d("%H:%M"), "12:00");
        assert_eq!(day("%Q"), None);
    }
}
