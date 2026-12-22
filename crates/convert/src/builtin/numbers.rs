//! Numbers as a spreadsheet shows them: format codes, dates and times.
use super::ink::Rgb;

/// Format codes that files refer to by number only.
pub fn built_in(id: i64) -> &'static str {
    match id {
        1 => "0",
        2 => "0.00",
        3 => "#,##0",
        4 => "#,##0.00",
        5 => "$#,##0_);($#,##0)",
        6 => "$#,##0_);[Red]($#,##0)",
        7 => "$#,##0.00_);($#,##0.00)",
        8 => "$#,##0.00_);[Red]($#,##0.00)",
        9 => "0%",
        10 => "0.00%",
        11 => "0.00E+00",
        12 => "# ?/?",
        13 => "# ??/??",
        14 => "m/d/yyyy",
        15 => "d-mmm-yy",
        16 => "d-mmm",
        17 => "mmm-yy",
        18 => "h:mm AM/PM",
        19 => "h:mm:ss AM/PM",
        20 => "h:mm",
        21 => "h:mm:ss",
        22 => "m/d/yyyy h:mm",
        37 => "#,##0_);(#,##0)",
        38 => "#,##0_);[Red](#,##0)",
        39 => "#,##0.00_);(#,##0.00)",
        40 => "#,##0.00_);[Red](#,##0.00)",
        41 => "_(* #,##0_);_(* (#,##0);_(* \"-\"_);_(@_)",
        42 => "_($* #,##0_);_($* (#,##0);_($* \"-\"_);_(@_)",
        43 => "_(* #,##0.00_);_(* (#,##0.00);_(* \"-\"??_);_(@_)",
        44 => "_($* #,##0.00_);_($* (#,##0.00);_($* \"-\"??_);_(@_)",
        45 => "mm:ss",
        46 => "[h]:mm:ss",
        47 => "mm:ss.0",
        48 => "##0.0E+0",
        49 => "@",
        _ => "General",
    }
}

#[derive(Debug, Clone, PartialEq)]
enum Part {
    Text(String),
    /// Digit places: `0`, `#` or `?`.
    Digit(char),
    Point,
    Comma,
    Percent,
    Exponent(bool),
    Slash,
    /// Letters of a date or time, such as `yyyy`.
    Date(char, usize),
    Half(bool),
    /// Hours, minutes or seconds that keep counting.
    Total(char, usize),
    Fill(char),
    General,
    Value,
}
#[derive(Debug, Clone, Default)]
struct Section {
    parts: Vec<Part>,
    colour: Option<Rgb>,
    when: Option<(String, f64)>,
}
/// What is shown for a value.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Shown {
    pub text: String,
    pub colour: Option<Rgb>,
    /// A letter that fills the rest of the cell, and where it stands in the text.
    pub fill: Option<(usize, char)>,
    /// The number has no format of its own, so it may be shortened to fit.
    pub general: bool,
}

fn sections(code: &str) -> Vec<Section> {
    let mut out = vec![Section::default()];
    let c: Vec<char> = code.chars().take(2000).collect();
    let mut i = 0;
    while i < c.len() {
        let ch = c[i];
        i += 1;
        let part = match ch {
            ';' => {
                out.push(Section::default());
                continue;
            }
            '"' => {
                let mut t = String::new();
                while i < c.len() && c[i] != '"' {
                    t.push(c[i]);
                    i += 1;
                }
                i += 1;
                Part::Text(t)
            }
            '\\' | '!' => {
                i += 1;
                Part::Text(c.get(i - 1).map(char::to_string).unwrap_or_default())
            }
            '_' => {
                i += 1;
                Part::Text(" ".into())
            }
            '*' => {
                i += 1;
                Part::Fill(c.get(i - 1).copied().unwrap_or(' '))
            }
            '[' => {
                let mut t = String::new();
                while i < c.len() && c[i] != ']' {
                    t.push(c[i]);
                    i += 1;
                }
                i += 1;
                let low = t.to_ascii_lowercase();
                let s = out.last_mut();
                if let Some(m) = t.strip_prefix('$') {
                    Part::Text(m.split('-').next().unwrap_or("").to_owned())
                } else if matches!(low.trim_matches(['h', 'm', 's']), "") && !low.is_empty() {
                    Part::Total(low.chars().next().unwrap_or('h'), low.len())
                } else {
                    let Some(s) = s else { continue };
                    if let Some(n) = low
                        .find(|c: char| c.is_ascii_digit() || c == '-')
                        .filter(|_| low.starts_with(['<', '>', '=']))
                    {
                        s.when = low[n..].parse().ok().map(|v| (low[..n].to_owned(), v));
                    } else {
                        s.colour = match low.as_str() {
                            "red" => Some([255, 0, 0]),
                            "blue" => Some([0, 0, 255]),
                            "green" => Some([0, 255, 0]),
                            "yellow" => Some([255, 255, 0]),
                            "magenta" => Some([255, 0, 255]),
                            "cyan" => Some([0, 255, 255]),
                            "white" => Some([255; 3]),
                            "black" => Some([0; 3]),
                            n => n
                                .strip_prefix("color")
                                .and_then(|n| n.trim().parse::<usize>().ok())
                                .and_then(|n| INDEXED.get(n.wrapping_sub(1)).copied()),
                        };
                    }
                    continue;
                }
            }
            '0' | '#' | '?' => Part::Digit(ch),
            '.' => Part::Point,
            ',' => Part::Comma,
            '%' => Part::Percent,
            '@' => Part::Value,
            '/' => Part::Slash,
            'E' | 'e' if matches!(c.get(i), Some('+' | '-')) => {
                i += 1;
                Part::Exponent(c[i - 1] == '+')
            }
            'G' | 'g'
                if c[i - 1..]
                    .iter()
                    .take(7)
                    .collect::<String>()
                    .eq_ignore_ascii_case("general") =>
            {
                i += 6;
                Part::General
            }
            'A' | 'a'
                if c[i - 1..]
                    .iter()
                    .take(5)
                    .collect::<String>()
                    .eq_ignore_ascii_case("am/pm") =>
            {
                i += 4;
                Part::Half(true)
            }
            'A' | 'a'
                if c[i - 1..]
                    .iter()
                    .take(3)
                    .collect::<String>()
                    .eq_ignore_ascii_case("a/p") =>
            {
                i += 2;
                Part::Half(false)
            }
            'y' | 'Y' | 'm' | 'M' | 'd' | 'D' | 'h' | 'H' | 's' | 'S' => {
                let from = i;
                while i < c.len() && c[i].eq_ignore_ascii_case(&ch) {
                    i += 1;
                }
                let n = i - from + 1;
                Part::Date(ch.to_ascii_lowercase(), n)
            }
            c => Part::Text(c.to_string()),
        };
        if let Some(s) = out.last_mut() {
            s.parts.push(part);
        }
    }
    out
}

/// The palette that numbers refer to, from the first of the sixty-four own colours.
pub const INDEXED: [Rgb; 56] = [
    [0, 0, 0],
    [255, 255, 255],
    [255, 0, 0],
    [0, 255, 0],
    [0, 0, 255],
    [255, 255, 0],
    [255, 0, 255],
    [0, 255, 255],
    [128, 0, 0],
    [0, 128, 0],
    [0, 0, 128],
    [128, 128, 0],
    [128, 0, 128],
    [0, 128, 128],
    [192, 192, 192],
    [128, 128, 128],
    [153, 153, 255],
    [153, 51, 102],
    [255, 255, 204],
    [204, 255, 255],
    [102, 0, 102],
    [255, 128, 128],
    [0, 102, 204],
    [204, 204, 255],
    [0, 0, 128],
    [255, 0, 255],
    [255, 255, 0],
    [0, 255, 255],
    [128, 0, 128],
    [128, 0, 0],
    [0, 128, 128],
    [0, 0, 255],
    [0, 204, 255],
    [204, 255, 255],
    [204, 255, 204],
    [255, 255, 153],
    [153, 204, 255],
    [255, 153, 204],
    [204, 153, 255],
    [255, 204, 153],
    [51, 102, 255],
    [51, 204, 204],
    [153, 204, 0],
    [255, 204, 0],
    [255, 153, 0],
    [255, 102, 0],
    [102, 102, 153],
    [150, 150, 150],
    [0, 51, 102],
    [51, 153, 102],
    [0, 51, 0],
    [51, 51, 0],
    [153, 51, 0],
    [153, 51, 102],
    [51, 51, 153],
    [51, 51, 51],
];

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
const DAYS: [&str; 7] = [
    "Sunday",
    "Monday",
    "Tuesday",
    "Wednesday",
    "Thursday",
    "Friday",
    "Saturday",
];

/// Year, month and day of a day number, and its day of the week from Sunday.
fn day(n: i64, late: bool) -> (i64, usize, i64, usize) {
    // Day 60 of the older system is a 29 February 1900 that never was.
    if !late && n == 60 {
        return (1900, 2, 29, 3);
    }
    let base = if late { 24_107 } else { 25_569 } + if !late && n < 60 { -1 } else { 0 };
    let z = n - base + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = yoe + era * 400 + (m <= 2) as i64;
    let week = if late { n + 5 } else { n - 1 };
    (y, m as usize, d, week.rem_euclid(7) as usize)
}

/// A number without a format: up to eleven characters, as a cell of ordinary width shows it.
pub fn general(v: f64, most: usize) -> String {
    if v == 0.0 {
        return "0".into();
    }
    let a = v.abs();
    let sign = if v < 0.0 { "-" } else { "" };
    let trim = |s: String| {
        if s.contains('.') {
            s.trim_end_matches('0').trim_end_matches('.').to_owned()
        } else {
            s
        }
    };
    if (1e-4..1e11).contains(&a) || a < 1e-4 && trim(format!("{a:.9}")).len() <= 10 && trim(format!("{a:.9}")) != "0" {
        let whole = format!("{:.0}", a.trunc()).len();
        if whole <= most.max(1) {
            let places = most.saturating_sub(whole + 1).min(9);
            let s = trim(format!("{a:.places$}"));
            if s != "0" {
                return format!("{sign}{s}");
            }
        }
    }
    let places = most.saturating_sub(6).clamp(0, 5);
    let s = format!("{a:.places$e}");
    let (m, e) = s.split_once('e').unwrap_or((&s, "0"));
    let e: i32 = e.parse().unwrap_or(0);
    format!(
        "{sign}{}E{}{:02}",
        trim(m.to_owned()),
        if e < 0 { '-' } else { '+' },
        e.abs()
    )
}

/// Shows a number. `late` counts days from 1904.
pub fn show(v: f64, code: &str, late: bool) -> Shown {
    let all = sections(code);
    let v = if v.is_finite() { v } else { 0.0 };
    let numeric: Vec<&Section> = all.iter().take(3).collect();
    let fits = |s: &Section| {
        s.when.as_ref().map(|(op, n)| match op.as_str() {
            "<" => v < *n,
            "<=" => v <= *n,
            ">" => v > *n,
            ">=" => v >= *n,
            "<>" => v != *n,
            _ => v == *n,
        })
    };
    let conditional = all.iter().any(|s| s.when.is_some());
    let (s, own_sign) = if conditional {
        let i = numeric
            .iter()
            .position(|s| fits(s) == Some(true))
            .or_else(|| numeric.iter().rposition(|s| s.when.is_none()))
            .unwrap_or(0);
        (numeric[i], i > 0)
    } else if v < 0.0 && all.len() > 1 {
        (&all[1], true)
    } else if v == 0.0 && all.len() > 2 {
        (&all[2], true)
    } else {
        (&all[0], false)
    };
    let mut out = Shown {
        colour: s.colour,
        ..Default::default()
    };
    let negative = v < 0.0 && !own_sign;
    if s.parts.is_empty() {
        // An empty part of a format hides the value.
        if code.trim().is_empty() {
            out.text = general(v, 11);
        }
        return out;
    }
    if s.parts
        .iter()
        .any(|p| matches!(p, Part::Date(..) | Part::Total(..) | Part::Half(_)))
    {
        if v < 0.0 {
            out.text = "########".into();
        } else {
            date(v, s, late, &mut out);
        }
        return out;
    }
    if s.parts.contains(&Part::General) || s.parts.contains(&Part::Value) {
        for p in &s.parts {
            match p {
                Part::General | Part::Value => {
                    out.general = s.parts.len() == 1;
                    let v = if own_sign { v.abs() } else { v };
                    out.text += &general(v, 11);
                }
                p => plain(p, &mut out),
            }
        }
        return out;
    }
    if s.parts.contains(&Part::Slash) && s.parts.iter().any(|p| matches!(p, Part::Digit(_))) {
        fraction(v.abs(), negative, s, &mut out);
        return out;
    }
    number(v.abs(), negative, s, &mut out);
    out
}
fn plain(p: &Part, out: &mut Shown) {
    match p {
        Part::Text(t) => out.text += t,
        Part::Fill(c) => out.fill = Some((out.text.chars().count(), *c)),
        Part::Percent => out.text.push('%'),
        Part::Comma => out.text.push(','),
        Part::Point => out.text.push('.'),
        Part::Slash => out.text.push('/'),
        _ => {}
    }
}
/// How text looks in a cell with a number format.
pub fn text(t: &str, code: &str) -> String {
    let all = sections(code);
    let s = all.iter().find(|s| s.parts.contains(&Part::Value));
    let s = s.or(all.get(3));
    let Some(s) = s else { return t.to_owned() };
    let mut out = Shown::default();
    for p in &s.parts {
        match p {
            Part::Value => out.text += t,
            Part::Fill(_) => {}
            p => plain(p, &mut out),
        }
    }
    out.text
}
fn number(v: f64, negative: bool, s: &Section, out: &mut Shown) {
    let last = s.parts.iter().rposition(|p| matches!(p, Part::Digit(_)));
    let Some(last) = last else {
        // Only words.
        if negative {
            out.text.push('-');
        }
        s.parts.iter().for_each(|p| plain(p, out));
        return;
    };
    let point = s.parts.iter().position(|p| *p == Part::Point).unwrap_or(s.parts.len());
    let power = s.parts.iter().position(|p| matches!(p, Part::Exponent(_)));
    let whole_end = point.min(power.unwrap_or(s.parts.len()));
    let first = s.parts.iter().position(|p| matches!(p, Part::Digit(_))).unwrap_or(0);
    // A comma among digits groups them; commas behind the last digit divide by a thousand.
    let tail = s.parts[..whole_end].iter().rposition(|p| matches!(p, Part::Digit(_)));
    let grouped = tail.is_some_and(|t| s.parts[first..=t].contains(&Part::Comma));
    let scaled = s.parts[last + 1..].iter().take_while(|p| **p == Part::Comma).count()
        + tail.filter(|t| point < s.parts.len() && *t < point).map_or(0, |t| {
            s.parts[t + 1..point].iter().take_while(|p| **p == Part::Comma).count()
        });
    let percent = s.parts.iter().filter(|p| **p == Part::Percent).count();
    let mut v = v * 100f64.powi(percent.min(5) as i32) / 1000f64.powi(scaled.min(5) as i32);
    let digits = |r: &[Part]| r.iter().filter(|p| matches!(p, Part::Digit(_))).count();
    let places = if point < s.parts.len() {
        digits(&s.parts[point..power.unwrap_or(s.parts.len())])
    } else {
        0
    }
    .min(30);
    let mut e = 0i32;
    if power.is_some() && v != 0.0 {
        let step = digits(&s.parts[..whole_end]).max(1) as i32;
        e = v.log10().floor() as i32;
        e = if step > 1 && s.parts[..whole_end].contains(&Part::Digit('#')) {
            e.div_euclid(step) * step
        } else {
            e - step + 1
        };
        v /= 10f64.powi(e);
        if rounded(v, places).starts_with(&"1".to_owned())
            && v >= 10f64.powi(step) - 0.5 * 10f64.powi(-(places as i32))
            && v < 10f64.powi(step)
        {
            v /= 10.0;
            e += 1;
        }
    }
    let r = rounded(v, places);
    let (whole, part) = r.split_once('.').unwrap_or((&r, ""));
    let whole = if whole == "0" { "" } else { whole };
    if negative && r.bytes().any(|b| (b'1'..=b'9').contains(&b)) {
        out.text.push('-');
    }
    let want = digits(&s.parts[..whole_end]);
    let whole: Vec<char> = whole.chars().collect();
    let mut place = 0;
    let part: Vec<char> = part.chars().collect();
    let shown = part.iter().rposition(|c| *c != '0').map_or(0, |i| i + 1);
    let mut k = 0;
    for (i, p) in s.parts.iter().enumerate() {
        match p {
            Part::Digit(d) if i < whole_end => {
                // Places counted from the right; the first one takes what is left over.
                let right = want - place;
                place += 1;
                let from = if place == 1 {
                    0
                } else {
                    whole.len().saturating_sub(right)
                };
                let to = whole.len().saturating_sub(right - 1);
                let mut one = |c: char, left: usize| {
                    out.text.push(c);
                    if grouped && left > 0 && left.is_multiple_of(3) {
                        out.text.push(',');
                    }
                };
                if from < to {
                    for (j, c) in whole.iter().enumerate().take(to).skip(from) {
                        one(*c, whole.len() - j - 1);
                    }
                } else if *d == '0' {
                    one('0', right - 1);
                } else if *d == '?' {
                    out.text.push(' ');
                }
            }
            Part::Digit(d) if power.is_none_or(|p| i < p) => {
                match part.get(k) {
                    Some(c) if *d == '0' || k < shown => out.text.push(*c),
                    _ if *d == '?' => out.text.push(' '),
                    _ => {}
                }
                k += 1;
            }
            Part::Digit(_) => {}
            Part::Exponent(plus) => {
                out.text.push('E');
                if e < 0 {
                    out.text.push('-');
                } else if *plus {
                    out.text.push('+');
                }
                let n = digits(&s.parts[i..]).max(1);
                out.text += &format!("{:0n$}", e.abs());
            }
            Part::Comma => {}
            Part::Point => out.text.push('.'),
            p => plain(p, out),
        }
    }
}
/// Rounds halves away from zero on the decimal digits a person sees.
fn rounded(v: f64, places: usize) -> String {
    let exact = format!("{v:.places$}");
    // 1.005 is stored a little below, but everybody expects 1.01.
    let near = format!("{:.places$}", v * (1.0 + 4.0 * f64::EPSILON));
    if places < 15 {
        near
    } else {
        exact
    }
}
fn fraction(v: f64, negative: bool, s: &Section, out: &mut Shown) {
    let slash = s.parts.iter().position(|p| *p == Part::Slash).unwrap_or(0);
    let fixed: String = s.parts[slash + 1..]
        .iter()
        .take_while(|p| {
            matches!(p, Part::Text(t) if t.chars().all(|c| c.is_ascii_digit())) || matches!(p, Part::Digit('0'))
        })
        .map(|p| if let Part::Text(t) = p { t.clone() } else { "0".into() })
        .collect();
    let fixed = fixed.parse::<u64>().ok().filter(|n| *n > 0);
    let places = s.parts[slash + 1..]
        .iter()
        .filter(|p| matches!(p, Part::Digit(_)))
        .count()
        .clamp(1, 4);
    let split = s.parts[..slash].iter().any(|p| matches!(p, Part::Text(t) if t == " "));
    let whole = if split { v.trunc() } else { 0.0 };
    let rest = v - whole;
    let (mut top, mut low) = (0u64, 1u64);
    if let Some(n) = fixed {
        (top, low) = ((rest * n as f64).round() as u64, n);
    } else {
        let mut best = f64::MAX;
        for d in 1..10u64.pow(places as u32) {
            let n = (rest * d as f64).round();
            let miss = (rest - n / d as f64).abs();
            if miss < best - 1e-12 {
                (best, top, low) = (miss, n as u64, d);
            }
        }
    }
    let (mut whole, mut top) = (whole as u64, top);
    if split && top == low {
        (whole, top) = (whole + 1, 0);
    }
    if negative {
        out.text.push('-');
    }
    out.text += &match (split, top) {
        (true, 0) => whole.to_string(),
        (true, _) if whole == 0 => format!("{top}/{low}"),
        (true, _) => format!("{whole} {top}/{low}"),
        _ => format!("{top}/{low}"),
    };
}
fn date(v: f64, s: &Section, late: bool, out: &mut Shown) {
    let v = v.min(2_958_466.0);
    let places = s
        .parts
        .windows(2)
        .position(|w| w[0] == Part::Point && matches!(w[1], Part::Digit('0')))
        .map_or(0, |i| {
            s.parts[i + 1..]
                .iter()
                .take_while(|p| **p == Part::Digit('0'))
                .count()
                .min(3)
        });
    let unit = 10f64.powi(places as i32);
    // Rounded once, so that 59.9996 seconds never show as 60.
    let ticks = (v * 86_400.0 * unit).round();
    let whole = (ticks / unit).floor() as i64;
    let part = (ticks - whole as f64 * unit).round() as i64;
    let (n, secs) = (whole.div_euclid(86_400), whole.rem_euclid(86_400));
    let (y, m, d, week) = day(n, late);
    let (h, min, sec) = (secs / 3600, secs / 60 % 60, secs % 60);
    let half = s.parts.iter().any(|p| matches!(p, Part::Half(_)));
    let times: Vec<Option<char>> = s
        .parts
        .iter()
        .map(|p| match p {
            Part::Date(c, _) | Part::Total(c, _) => Some(*c),
            _ => None,
        })
        .collect();
    let mut i = 0;
    while i < s.parts.len() {
        let p = &s.parts[i];
        match p {
            Part::Date('y', n) => {
                out.text += &if *n <= 2 {
                    format!("{:02}", y % 100)
                } else {
                    format!("{y:04}")
                }
            }
            Part::Date('m', n) => {
                // Beside hours or seconds the letter means minutes.
                let before = times[..i].iter().rev().flatten().next();
                let after = times[i + 1..].iter().flatten().next();
                if *n <= 2 && (before == Some(&'h') || after == Some(&'s')) {
                    out.text += &if *n == 2 { format!("{min:02}") } else { min.to_string() };
                } else {
                    let name = MONTHS[(m.max(1) - 1).min(11)];
                    out.text += &match n {
                        1 => m.to_string(),
                        2 => format!("{m:02}"),
                        3 => name[..3].to_owned(),
                        4 => name.to_owned(),
                        _ => name[..1].to_owned(),
                    };
                }
            }
            Part::Date('d', n) => {
                out.text += &match n {
                    1 => d.to_string(),
                    2 => format!("{d:02}"),
                    3 => DAYS[week][..3].to_owned(),
                    _ => DAYS[week].to_owned(),
                }
            }
            Part::Date('h', n) => {
                let h = if half { (h + 11) % 12 + 1 } else { h };
                out.text += &if *n >= 2 { format!("{h:02}") } else { h.to_string() };
            }
            Part::Date('s', n) => out.text += &if *n >= 2 { format!("{sec:02}") } else { sec.to_string() },
            Part::Total(c, n) => {
                let t = match c {
                    'h' => whole / 3600,
                    'm' => whole / 60,
                    _ => whole,
                };
                out.text += &format!("{t:0n$}");
            }
            Part::Half(long) => {
                out.text += match (h >= 12, long) {
                    (true, true) => "PM",
                    (false, true) => "AM",
                    (true, false) => "P",
                    (false, false) => "A",
                }
            }
            Part::Point if places > 0 && matches!(s.parts.get(i + 1), Some(Part::Digit('0'))) => {
                out.text += &format!(".{part:0places$}");
                i += places;
            }
            Part::Digit(_) => {}
            p => plain(p, out),
        }
        i += 1;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn s(v: f64, c: &str) -> String {
        show(v, c, false).text
    }
    #[test]
    fn numbers_look_as_their_format_says() {
        for (v, c, want) in [
            (1234.5, "#,##0.00", "1,234.50"),
            (-1234.5, "#,##0.00", "-1,234.50"),
            (0.0, "#,##0", "0"),
            (0.0, "#", ""),
            (1234567.0, "#,##0,", "1,235"),
            (1234567.0, "0.0,,\"M\"", "1.2M"),
            (0.1234, "0.0%", "12.3%"),
            (5.0, "000", "005"),
            (1.005, "0.00", "1.01"),
            (-3.0, "0;(0)", "(3)"),
            (-0.001, "0.00", "0.00"),
            (12345.678, "0.00E+00", "1.23E+04"),
            (0.00012, "0.0E+0", "1.2E-4"),
            (99999.0, "0.00E+00", "1.00E+05"),
            (1.5, "# ?/?", "1 1/2"),
            (0.75, "# ?/?", "3/4"),
            (1.25, "0.0##", "1.25"),
            (42.0, "\"No. \"0", "No. 42"),
            (1234.0, "[$€-407] #,##0", "€ 1,234"),
            (1234.5, "General", "1234.5"),
            (0.1 + 0.2, "General", "0.3"),
            (123456789012.0, "General", "1.23457E+11"),
            (5551234567.0, "(000) 000-0000", "(555) 123-4567"),
            (150.0, "[>=100]\"high\";\"low\"", "high"),
            (-5.0, "0;;", ""),
        ] {
            assert_eq!(s(v, c), want, "{v} {c}");
        }
        assert_eq!(show(-1.0, "0;[Red]-0", false).colour, Some([255, 0, 0]));
        assert_eq!(text("ab", "0;-0;0;\"<\"@\">\""), "<ab>");
    }
    #[test]
    fn dates_and_times_follow_both_calendars() {
        for (v, c, want) in [
            (45366.0, "yyyy-mm-dd", "2024-03-15"),
            (45366.5, "d mmm yy h:mm", "15 Mar 24 12:00"),
            (45366.75, "h:mm AM/PM", "6:00 PM"),
            (45366.0, "dddd", "Friday"),
            (60.0, "d/m/yyyy", "29/2/1900"),
            (1.0, "d/m/yyyy", "1/1/1900"),
            (61.0, "d/m/yyyy", "1/3/1900"),
            (1.5, "[h]:mm:ss", "36:00:00"),
            (0.5 + 1.0 / 86400.0, "mm:ss", "00:01"),
            (0.000011574, "ss.00", "01.00"),
        ] {
            assert_eq!(s(v, c), want, "{v} {c}");
        }
        assert_eq!(show(0.0, "yyyy-mm-dd", true).text, "1904-01-01");
        assert_eq!(show(0.0, "dddd", true).text, "Friday");
    }
    #[test]
    fn strange_formats_do_no_harm() {
        for c in [
            "[",
            "\"",
            "\\",
            "_",
            "*",
            "0.0.0",
            ";;;;;",
            "[h",
            "/",
            "0/0",
            "E+",
            "[>x]0",
            "[Color99]0",
            "?/?????????",
        ] {
            for v in [0.0, -1.5, 1e300, 5e-324, f64::NAN, f64::INFINITY] {
                show(v, c, false);
            }
            text("a", c);
        }
    }
}
