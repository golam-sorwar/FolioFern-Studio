//! What a printed cell means: numbers, money, percentages and dates by local habits. Nothing is
//! guessed: a text that can be read in two ways stays text and is reported.
use crate::ooxml::column;
use ff_core::{CellKind, DateOrder, DecimalMark, TableCell};

#[derive(Debug, Clone, PartialEq)]
pub enum Value {
    Text,
    /// Stays text, because of this.
    Doubt(&'static str),
    Is {
        kind: CellKind,
        number: String,
        format: String,
    },
}
#[derive(Debug, Clone, Copy, PartialEq)]
enum Mark {
    Point,
    Comma,
    /// The document uses both.
    Unsure,
}
pub struct Reader {
    mark: Mark,
    /// Nothing in the document shows which mark it uses.
    assumed: bool,
    dates: DateOrder,
}

const MONEY: [&str; 34] = [
    "R$", "US$", "€", "$", "£", "¥", "₹", "৳", "₩", "₺", "₽", "₪", "₫", "₦", "zł", "kr", "Kč", "Ft", "lei", "USD",
    "EUR", "GBP", "JPY", "CHF", "INR", "BDT", "CAD", "AUD", "SEK", "NOK", "DKK", "PLN", "BRL", "CNY",
];
const MONTHS: [&str; 12] = [
    "january",
    "february",
    "march",
    "april",
    "may",
    "june",
    "july",
    "august",
    "september",
    "october",
    "november",
    "december",
];
/// Headings of columns that hold names made of digits.
const CODES: [&str; 32] = [
    "id",
    "no",
    "nr",
    "nº",
    "number",
    "code",
    "codes",
    "ref",
    "reference",
    "account",
    "phone",
    "telephone",
    "tel",
    "mobile",
    "fax",
    "sku",
    "isbn",
    "iban",
    "zip",
    "postcode",
    "postal",
    "plz",
    "serial",
    "invoice",
    "order",
    "ticket",
    "barcode",
    "ean",
    "passport",
    "item",
    "article",
    "batch",
];
const TOTALS: [&str; 14] = [
    "total",
    "totals",
    "subtotal",
    "sub-total",
    "sum",
    "summe",
    "gesamt",
    "gesamtsumme",
    "zwischensumme",
    "totale",
    "totaal",
    "somme",
    "suma",
    "মোট",
];

fn space(c: char) -> bool {
    matches!(c, ' ' | '\u{A0}' | '\u{202F}' | '\u{2009}')
}

struct Figure<'a> {
    before: &'a str,
    /// Digits with their marks.
    body: &'a str,
    after: &'a str,
    negative: bool,
    brackets: bool,
    percent: bool,
}
/// Takes a printed amount apart. `None` when it is not a single number.
fn figure(text: &str) -> Option<Figure<'_>> {
    let mut t = text.trim();
    let mut f = Figure {
        before: "",
        body: "",
        after: "",
        negative: false,
        brackets: false,
        percent: false,
    };
    if let Some(x) = t.strip_prefix('(').and_then(|x| x.strip_suffix(')')) {
        (f.brackets, f.negative, t) = (true, true, x.trim());
    }
    let sign = |t: &mut &str, f: &mut Figure| {
        if let Some(x) = t.strip_prefix(['-', '−', '–']) {
            if !f.negative {
                (f.negative, *t) = (true, x.trim_start());
            }
        }
    };
    sign(&mut t, &mut f);
    if let Some(m) = MONEY.iter().find(|m| t.starts_with(**m)) {
        let rest = &t[m.len()..];
        let gap = rest.len() - rest.trim_start_matches(space).len();
        (f.before, t) = (&t[..m.len() + gap], &rest[gap..]);
        sign(&mut t, &mut f);
    } else if let Some(m) = MONEY.iter().find(|m| t.ends_with(**m)) {
        let rest = t[..t.len() - m.len()].trim_end_matches(space);
        (f.after, t) = (&t[rest.len()..], rest);
    } else if let Some(x) = t.strip_suffix('%') {
        (f.percent, t) = (true, x.trim_end_matches(space));
    }
    let plain = t.starts_with(|c: char| c.is_ascii_digit())
        && t.ends_with(|c: char| c.is_ascii_digit())
        && t.chars()
            .all(|c| c.is_ascii_digit() || matches!(c, '.' | ',' | '\'' | '’') || space(c));
    f.body = t;
    plain.then_some(f)
}
/// Whole part, decimals and whether thousands are grouped, if the marks stand where they should.
fn split(body: &str, decimal: char) -> Option<(String, &str, bool)> {
    let (whole, part) = match body.split_once(decimal) {
        Some((a, b)) => (a, b),
        None => (body, ""),
    };
    if body.contains(decimal) && (part.is_empty() || !part.bytes().all(|b| b.is_ascii_digit())) {
        return None;
    }
    let mark = whole.chars().find(|c| !c.is_ascii_digit());
    let Some(mark) = mark else {
        return Some((whole.to_owned(), part, false));
    };
    let g: Vec<&str> = whole.split(mark).collect();
    let good = mark != decimal
        && (1..=3).contains(&g[0].len())
        && g.iter().all(|p| p.bytes().all(|b| b.is_ascii_digit()))
        && g[1..].iter().all(|p| p.len() == 3);
    good.then(|| (g.concat(), part, true))
}

impl Reader {
    pub fn new(texts: impl Iterator<Item = String>, decimal: DecimalMark, dates: DateOrder) -> Self {
        let (mut point, mut comma, mut day, mut month) = (false, false, false, false);
        for t in texts {
            if let Some(f) = figure(&t) {
                let (p, c) = (f.body.matches('.').count(), f.body.matches(',').count());
                let end = |m: char| f.body.rsplit(m).next().map_or(0, str::len);
                match (p, c) {
                    (1, 1) => {
                        if f.body.find('.') < f.body.find(',') {
                            comma = true
                        } else {
                            point = true
                        }
                    }
                    (1, 0) if end('.') != 3 || f.body.starts_with('0') => point = true,
                    (0, 1) if end(',') != 3 || f.body.starts_with('0') => comma = true,
                    (0, 2..) => point = true,
                    (2.., 0) if split(f.body, ',').is_some() => comma = true,
                    (1, 2..) => point = true,
                    (2.., 1) => comma = true,
                    _ => {}
                }
            }
            if let Some((a, b, _, '/' | '-')) = digits(&t) {
                day |= a.0 > 12 && a.0 <= 31;
                month |= b.0 > 12 && b.0 <= 31;
            }
        }
        Self {
            mark: match decimal {
                DecimalMark::Point => Mark::Point,
                DecimalMark::Comma => Mark::Comma,
                DecimalMark::Auto if point && comma => Mark::Unsure,
                DecimalMark::Auto if comma => Mark::Comma,
                DecimalMark::Auto => Mark::Point,
            },
            assumed: decimal == DecimalMark::Auto && !point && !comma,
            dates: match dates {
                DateOrder::Auto if day && !month => DateOrder::DayFirst,
                DateOrder::Auto if month && !day => DateOrder::MonthFirst,
                d => d,
            },
        }
    }

    pub fn read(&self, text: &str) -> Value {
        let t = text.trim();
        if t.is_empty() || !t.contains(|c: char| c.is_ascii_digit()) {
            return Value::Text;
        }
        match self.date(t) {
            Value::Text => {}
            v => return v,
        }
        let Some(f) = figure(t) else {
            let odd = t.len() < 16
                && t.bytes().filter(u8::is_ascii_digit).count() > 1
                && t.contains(['O', 'o', 'l', 'I', '|'])
                && t.chars()
                    .all(|c| c.is_ascii_digit() || matches!(c, 'O' | 'o' | 'l' | 'I' | '|' | '.' | ','));
            return if odd {
                Value::Doubt("A letter may stand where a digit belongs")
            } else {
                Value::Text
            };
        };
        let two = |a: char| f.body.matches(a).count() == 1 && f.body.rsplit(a).next().map_or(0, str::len) == 3;
        let single = f.body.matches(['.', ',']).count() == 1 && !f.body.starts_with('0');
        let decimal = match self.mark {
            Mark::Point => '.',
            Mark::Comma => ',',
            Mark::Unsure => match (f.body.rfind('.'), f.body.rfind(',')) {
                _ if single && (two('.') || two(',')) => {
                    return Value::Doubt("The mark could separate thousands or decimals")
                }
                (Some(p), Some(c)) if p > c => '.',
                (Some(_), Some(_)) => ',',
                (Some(_), None) if f.body.matches('.').count() == 1 => '.',
                (None, Some(_)) if f.body.matches(',').count() == 1 => ',',
                (Some(_), None) => ',',
                _ => '.',
            },
        };
        if self.assumed && single && two('.') {
            return Value::Doubt("The mark could separate thousands or decimals");
        }
        let Some((whole, part, grouped)) = split(f.body, decimal) else {
            // 12,34 or 1.2.3 is a reference more often than a number.
            return Value::Text;
        };
        let zeros = whole.len() > 1 && whole.starts_with('0');
        if zeros || whole.len() + part.len() > 15 {
            return Value::Text;
        }
        let money = !f.before.is_empty() || !f.after.is_empty();
        if grouped && part.is_empty() && !money && f.body.contains(space) && self.mark == Mark::Point {
            return Value::Doubt("This may be two numbers from neighbouring columns");
        }
        let mut number = whole;
        let mut part = part.to_owned();
        let shown = part.len();
        if f.percent {
            // Two places to the left, digit by digit, so nothing is rounded.
            let all = format!("{:0>3}", number);
            let (a, b) = all.split_at(all.len() - 2);
            part = format!("{b}{part}");
            number = a.trim_start_matches('0').to_owned();
            if number.is_empty() {
                number.push('0');
            }
        }
        if !part.is_empty() {
            number = format!("{number}.{part}");
        }
        if f.negative {
            number.insert(0, '-');
        }
        let mut format: String = if grouped { "#,##0" } else { "0" }.into();
        if shown > 0 {
            format = format!("{format}.{}", "0".repeat(shown));
        }
        let quoted = |s: &str| {
            if s.is_empty() {
                String::new()
            } else {
                format!("\"{s}\"")
            }
        };
        format = format!(
            "{}{format}{}{}",
            quoted(f.before),
            quoted(f.after),
            if f.percent { "%" } else { "" }
        );
        if f.brackets {
            format = format!("{format};({format})");
        }
        Value::Is {
            kind: if f.percent {
                CellKind::Percent
            } else if money {
                CellKind::Currency
            } else {
                CellKind::Number
            },
            number,
            format,
        }
    }

    fn date(&self, t: &str) -> Value {
        if let Some((a, b, c, mark)) = digits(t) {
            let (y, m, d, f);
            if a.1 == 4 {
                (y, m, d) = (a.0, b, c);
                f = format!("yyyy{mark}{}{mark}{}", "m".repeat(b.1), "d".repeat(c.1));
            } else {
                let order = if mark == '.' && self.dates == DateOrder::Auto {
                    DateOrder::DayFirst
                } else {
                    self.dates
                };
                let day_first = match order {
                    DateOrder::DayFirst => true,
                    DateOrder::MonthFirst => false,
                    _ if a.0 > 12 => true,
                    _ if b.0 > 12 => false,
                    _ if a.0 == b.0 => true,
                    _ => return Value::Doubt("Day and month of this date could be the other way round"),
                };
                if c.1 != 4 {
                    return Value::Doubt("The year of this date has two digits");
                }
                y = c.0;
                (m, d) = if day_first { (b, a) } else { (a, b) };
                f = if day_first {
                    format!("{}{mark}{}{mark}yyyy", "d".repeat(a.1), "m".repeat(b.1))
                } else {
                    format!("{}{mark}{}{mark}yyyy", "m".repeat(a.1), "d".repeat(b.1))
                };
            }
            // Marks other than these have a meaning of their own in a number format.
            let f = f.replace('.', "\\.").replace('-', "\\-");
            return match serial(y, m.0, d.0) {
                Some(n) => Value::Is {
                    kind: CellKind::Date,
                    number: n.to_string(),
                    format: f,
                },
                None => Value::Doubt("This is not a date in the calendar"),
            };
        }
        let w: Vec<&str> = t.split([' ', ',']).filter(|w| !w.is_empty()).collect();
        let [a, b, c] = w.as_slice() else { return Value::Text };
        let month = |s: &str| {
            let l = s.trim_end_matches('.').to_lowercase();
            MONTHS
                .iter()
                .position(|m| *m == l || l.len() >= 3 && l.len() <= 4 && m.starts_with(&l))
                .map(|i| {
                    (
                        i as u32 + 1,
                        if l.len() > 4 || l == "may" || l == "june" || l == "july" {
                            "mmmm"
                        } else {
                            "mmm"
                        },
                    )
                })
        };
        let num = |s: &str| {
            (s.len() <= 4 && s.bytes().all(|b| b.is_ascii_digit()))
                .then(|| s.parse::<u32>().ok())
                .flatten()
        };
        let (d, m, f) = match (num(a), month(a), num(b), month(b)) {
            (Some(d), _, _, Some(m)) => (d, m.0, format!("{} {} yyyy", "d".repeat(a.len().min(2)), m.1)),
            (_, Some(m), Some(d), _) => {
                let comma = if t.contains(',') { "\\," } else { "" };
                (d, m.0, format!("{} {}{comma} yyyy", m.1, "d".repeat(b.len().min(2))))
            }
            _ => return Value::Text,
        };
        match num(c).filter(|_| c.len() == 4).and_then(|y| serial(y, m, d)) {
            Some(n) => Value::Is {
                kind: CellKind::Date,
                number: n.to_string(),
                format: format!("[$-409]{f}"),
            },
            None => Value::Text,
        }
    }
}

type Part = (u32, usize);
/// Three groups of digits with the same mark between them, each with its length.
fn digits(t: &str) -> Option<(Part, Part, Part, char)> {
    let mark = t.chars().find(|c| !c.is_ascii_digit())?;
    if !matches!(mark, '/' | '-' | '.') {
        return None;
    }
    let p: Vec<&str> = t.trim().split(mark).collect();
    let [a, b, c] = p.as_slice() else { return None };
    let good = p.iter().all(|x| !x.is_empty() && x.bytes().all(|b| b.is_ascii_digit()))
        && b.len() <= 2
        && matches!((a.len(), c.len()), (4, 1..=2) | (1..=2, 4) | (1..=2, 2));
    let n = |s: &str| Some((s.parse().ok()?, s.len()));
    good.then_some(())?;
    // 1.2.3 and 10.4.12 are versions or sections, not dates.
    if mark == '.' && a.len() < 4 && c.len() < 4 {
        return None;
    }
    Some((n(a)?, n(b)?, n(c)?, mark))
}
/// Day number that spreadsheets use, for dates that every program counts the same way.
fn serial(y: u32, m: u32, d: u32) -> Option<i64> {
    let leap = y.is_multiple_of(4) && !y.is_multiple_of(100) || y.is_multiple_of(400);
    let days = [31, if leap { 29 } else { 28 }, 31, 30, 31, 30, 31, 31, 30, 31, 30, 31];
    if !(1901..=9999).contains(&y) || !(1..=12).contains(&m) || d == 0 || d > days[m as usize - 1] {
        return None;
    }
    let (y0, m0) = if m > 2 { (y, m - 3) } else { (y - 1, m + 9) };
    let (y0, m0) = (y0 as i64, m0 as i64);
    // Days since 1 March of year 0, then moved to 30 December 1899.
    Some(y0 * 365 + y0 / 4 - y0 / 100 + y0 / 400 + (m0 * 153 + 2) / 5 + d as i64 - 1 - 693_899)
}

/// Month names of statements in other languages. Three letters or more of one are enough.
const ABROAD: [&str; 12] = [
    "januar jänner janvier enero gennaio janeiro januari",
    "februar février fevrier febrero febbraio fevereiro februari",
    "märz mrz mars marzo março maart mrt",
    "avril abril aprile",
    "mai mayo maggio maio mei",
    "juin junio giugno junho juni",
    "juillet julio luglio julho juli",
    "août aout agosto augustus",
    "septembre septiembre settembre setembro",
    "oktober octobre octubre ottobre outubro",
    "novembre noviembre novembro",
    "dezember décembre decembre diciembre dicembre dezembro",
];
const WEEKDAYS: [&str; 7] = ["mon", "tue", "wed", "thu", "fri", "sat", "sun"];

/// A day as statements print it, perhaps without its year.
#[derive(Debug, Clone, PartialEq)]
pub struct Day {
    pub year: Option<u32>,
    /// Day and month, or two numbers in the order they are printed when `open`.
    pub a: u32,
    pub b: u32,
    pub open: bool,
    named: bool,
    mark: char,
}
impl Day {
    fn parts(&self, day_first: Option<bool>) -> (u32, u32) {
        if self.open && day_first == Some(false) {
            (self.b, self.a)
        } else {
            (self.a, self.b)
        }
    }
    pub fn serial(&self, year: u32, day_first: Option<bool>) -> Option<i64> {
        let (d, m) = self.parts(day_first);
        serial(year, m, d)
    }
    /// The year that brings the day closest to one of these, if it is at most half a year away.
    pub fn nearest(&self, days: &[i64], day_first: Option<bool>) -> Option<u32> {
        let best = days.iter().flat_map(|n| {
            let about = (1900.0 + *n as f64 / 365.2425) as u32;
            (about.saturating_sub(1)..=about + 1).filter_map(move |y| Some(((self.serial(y, day_first)? - n).abs(), y)))
        });
        best.min().filter(|b| b.0 < 184).map(|b| b.1)
    }
    pub fn format(&self, day_first: Option<bool>) -> String {
        if self.named {
            return "[$-409]d mmm yyyy".into();
        }
        let m = if self.mark == '/' {
            "/".into()
        } else {
            format!("\\{}", self.mark)
        };
        match (self.open, day_first) {
            (false, _) => "yyyy\\-mm\\-dd".into(),
            (_, Some(false)) => format!("mm{m}dd{m}yyyy"),
            _ => format!("dd{m}mm{m}yyyy"),
        }
    }
}
/// Reads a text that is nothing but a day, such as `02/11/26`, `2 Nov`, `02NOV26` or `02.11.`
pub fn day(t: &str) -> Option<Day> {
    let t = t.trim().to_lowercase();
    if t.is_empty() || t.chars().count() > 24 || !t.contains(|c: char| c.is_ascii_digit()) {
        return None;
    }
    let mut w: Vec<String> = vec![String::new()];
    let mut mark = '/';
    let mut kind = 0;
    for c in t.chars() {
        let k = if c.is_ascii_digit() {
            1
        } else if c.is_alphabetic() {
            2
        } else if matches!(c, '/' | '-' | '.' | ',' | ' ' | '’' | '\'') {
            if matches!(c, '/' | '-' | '.') {
                mark = c;
            }
            0
        } else {
            return None;
        };
        if k != kind {
            w.push(String::new());
        }
        if let Some(l) = w.last_mut().filter(|_| k > 0) {
            l.push(c);
        }
        kind = k;
    }
    w.retain(|x| !x.is_empty());
    if w.len() > 1 && WEEKDAYS.iter().any(|d| w[0].starts_with(d)) && w[0].len() <= 9 {
        w.remove(0);
    }
    if w.len() > 2 && matches!(w[1].as_str(), "st" | "nd" | "rd" | "th") {
        w.remove(1);
    }
    let num = |s: &str| (s.len() <= 4).then(|| s.parse::<u32>().ok()).flatten();
    let month = |s: &str| {
        let fits = |m: &str| *m == *s || s.chars().count() >= 3 && m.starts_with(s);
        let here = MONTHS.iter().position(|m| fits(m));
        here.or_else(|| ABROAD.iter().position(|l| l.split(' ').any(fits)))
            .map(|i| i as u32 + 1)
    };
    let year = |s: Option<&String>| -> Option<Option<u32>> {
        match s {
            None => Some(None),
            Some(s) => match (num(s)?, s.len()) {
                (y, 4) if (1950..2100).contains(&y) => Some(Some(y)),
                (y, 2) if y < 80 => Some(Some(2000 + y)),
                _ => None,
            },
        }
    };
    if !(2..=3).contains(&w.len()) {
        return None;
    }
    let made = |year, a, b, open, named| {
        let good = if open {
            (1..=31).contains(&a) && (1..=31).contains(&b) && (a <= 12 || b <= 12)
        } else {
            (1..=31).contains(&a) && (1..=12).contains(&b)
        };
        good.then_some(Day {
            year,
            a,
            b,
            open,
            named,
            mark,
        })
    };
    if w[0].len() == 4 && w.len() == 3 {
        return made(year(Some(&w[0]))?, num(&w[2])?, num(&w[1])?, false, false);
    }
    if let (Some(d), Some(m)) = (num(&w[0]), month(&w[1])) {
        return made(year(w.get(2))?, d, m, false, true);
    }
    if let (Some(m), Some(d)) = (month(&w[0]), num(&w[1])) {
        return made(year(w.get(2))?, d, m, false, true);
    }
    // 12.50 is an amount and 02.11. a day.
    let dots = t.matches(['/', '-', '.']).count();
    if w.iter().any(|x| x.len() > 2 && x.len() != 4) || w[0].len() > 2 || w[1].len() > 2 || dots < 2 && mark != '/' {
        return None;
    }
    made(year(w.get(2))?, num(&w[0])?, num(&w[1])?, true, false)
}

/// An amount with the marks that statements add.
#[derive(Debug, Clone, PartialEq)]
pub struct Booked {
    /// The amount without them.
    pub core: String,
    /// 1 for credit, -1 for debit, 0 without a mark.
    pub mark: i8,
    pub after: String,
    /// A minus behind the amount.
    pub minus: bool,
}
const CREDIT: [&str; 5] = ["CR", "Cr", "cr", "H", "C"];
const DEBIT: [&str; 7] = ["DR", "Dr", "dr", "OD", "S", "D", "Od"];
/// Whether a text is only a mark or a currency that belongs to the amount beside it.
pub fn mark(t: &str) -> bool {
    CREDIT.contains(&t) || DEBIT.contains(&t) || MONEY.contains(&t) || matches!(t, "-" | "+" | "−")
}
pub fn booked(t: &str) -> Option<Booked> {
    let t = t.trim();
    if t.len() > 40 || !t.contains(|c: char| c.is_ascii_digit()) {
        return None;
    }
    let mut b = Booked {
        core: t.into(),
        mark: 0,
        after: String::new(),
        minus: false,
    };
    let digit = |s: &str| s.trim_end().ends_with(|c: char| c.is_ascii_digit() || c == ')');
    for (list, m) in [(&CREDIT[..], 1), (&DEBIT[..], -1)] {
        if let Some((x, r)) = list.iter().find_map(|x| Some((*x, t.strip_suffix(*x)?))) {
            if digit(r) && b.mark == 0 {
                (b.core, b.mark, b.after) = (r.trim_end().into(), m, x.into());
            }
        }
    }
    if let Some(r) = b.core.strip_suffix(['-', '−']).filter(|r| digit(r)) {
        (b.core, b.minus) = (r.trim_end().into(), true);
    } else if let Some(r) = b.core.strip_suffix('+').or_else(|| b.core.strip_prefix('+')) {
        b.core = r.trim().into();
    }
    let f = figure(&b.core)?;
    // Codes and references are digits too.
    let good =
        !f.percent && split(f.body, if comma(f.body) { ',' } else { '.' }).is_some() && !f.body.starts_with("00");
    good.then_some(b)
}
/// Whether a comma stands before the decimals of a number.
fn comma(body: &str) -> bool {
    let end = body.rsplit(',').next().map_or(0, str::len);
    match (body.rfind(','), body.rfind('.')) {
        (Some(c), Some(p)) => c > p,
        (Some(_), None) => end != 3 && body.matches(',').count() == 1,
        _ => body.matches('.').count() > 1,
    }
}
/// Whether a line gives a total of others.
pub fn total(t: &str) -> bool {
    let l = t.to_lowercase();
    l.split(|c: char| !c.is_alphabetic() && c != '-')
        .any(|w| TOTALS.contains(&w))
}

/// Whether a column holds codes such as article numbers, which must not lose a digit.
pub fn codes(column: &[String]) -> bool {
    let whole = |t: &str| !t.is_empty() && t.bytes().all(|b| b.is_ascii_digit());
    let figures: Vec<&String> = column.iter().filter(|t| whole(t)).collect();
    if figures.iter().any(|t| t.len() > 1 && t.starts_with('0')) {
        return true;
    }
    let Some(head) = column.iter().find(|t| !t.is_empty()).filter(|t| !whole(t)) else {
        return false;
    };
    let head = head.to_lowercase();
    let last = head
        .split_whitespace()
        .last()
        .unwrap_or("")
        .trim_matches(['.', ':', '#']);
    !figures.is_empty()
        && !head.contains(" of ")
        && (CODES.contains(&last) || head.trim() == "#")
        && column.iter().skip(1).all(|t| whole(t) || figure(t).is_none())
}

pub(crate) fn scaled(n: &str) -> Option<i128> {
    let (a, b) = n
        .trim_start_matches('-')
        .split_once('.')
        .unwrap_or((n.trim_start_matches('-'), ""));
    let v: i128 = format!("{a}{b:0<9}").parse().ok().filter(|_| b.len() <= 9)?;
    Some(if n.starts_with('-') { -v } else { v })
}
fn shown(v: i128) -> String {
    let (a, b) = (v.abs() / 1_000_000_000, v.abs() % 1_000_000_000);
    let part = format!("{b:09}");
    let part = part.trim_end_matches('0');
    let part = if part.is_empty() {
        String::new()
    } else {
        format!(".{part:0<2}")
    };
    format!("{}{a}{part}", if v < 0 { "-" } else { "" })
}

/// Compares printed totals with the numbers they should add up. Nothing is corrected.
pub fn totals(cells: &mut [TableCell], r: &Reader, notes: &mut Vec<String>) {
    let rows = cells.iter().map(|c| c.row + c.down).max().unwrap_or(0);
    let cols = cells.iter().map(|c| c.column + c.across).max().unwrap_or(0);
    if rows * cols > 4_000_000 {
        return;
    }
    let mut at = vec![vec![None; cols]; rows];
    let mut label = vec![false; rows];
    for (i, c) in cells.iter().enumerate() {
        let n = match (&c.value, c.kind) {
            (Some(v), CellKind::Number | CellKind::Currency) => scaled(v),
            (None, _) if c.doubt.is_empty() => match r.read(&c.text) {
                Value::Is {
                    kind: CellKind::Number | CellKind::Currency,
                    number,
                    ..
                } => scaled(&number),
                _ => None,
            },
            _ => None,
        };
        at[c.row][c.column] = n.map(|n| (i, n));
        let words = c.text.to_lowercase();
        let is = words
            .split(|c: char| !c.is_alphabetic() && c != '-' && !('\u{980}'..='\u{9FF}').contains(&c))
            .any(|w| TOTALS.contains(&w));
        label[c.row] |= is && c.column < 2.max(cols / 2) && n.is_none();
    }
    let mut found = vec![];
    // A row of headings is not a total.
    label.first_mut().into_iter().for_each(|l| *l = false);
    for (y, _) in label.iter().enumerate().filter(|l| *l.1) {
        for (x, cell) in at[y].iter().enumerate() {
            let Some((i, printed)) = *cell else { continue };
            let above = |from: usize, total: bool| -> Vec<i128> {
                (from..y)
                    .filter(|r| label[*r] == total)
                    .filter_map(|r| at[r][x].map(|v| v.1))
                    .collect()
            };
            let since = (0..y).rev().find(|r| label[*r]).map_or(0, |r| r + 1);
            let near = above(since, false);
            let all = above(0, false);
            let subs = above(0, true);
            let most = if near.is_empty() { &all } else { &near };
            if most.len() < 2 && subs.len() < 2 {
                continue;
            }
            let sum = |v: &[i128]| v.iter().sum::<i128>();
            if [&near, &all, &subs].iter().any(|v| !v.is_empty() && sum(v) == printed) {
                continue;
            }
            // Totals under a net amount and a tax add the lines above them, themselves included.
            let mixed: i128 = subs.iter().sum::<i128>() + sum(&near);
            if mixed == printed {
                continue;
            }
            found.push((i, printed, sum(most), "above it"));
        }
    }
    // A last column called total, if most rows prove that it adds the others up.
    let last = cols.wrapping_sub(1);
    let head = cells
        .iter()
        .any(|c| c.row == 0 && c.column == last && TOTALS.contains(&c.text.trim().to_lowercase().as_str()));
    if head && cols > 3 {
        let lines: Vec<(usize, i128, i128)> = (1..rows)
            .filter_map(|y| {
                let (i, p) = at[y][last]?;
                let v: Vec<i128> = at[y][..last].iter().flatten().map(|v| v.1).collect();
                (v.len() > 1).then(|| (i, p, v.iter().sum()))
            })
            .collect();
        let good = lines.iter().filter(|l| l.1 == l.2).count();
        if good >= 2 && good * 2 > lines.len() {
            found.extend(
                lines
                    .into_iter()
                    .filter(|l| l.1 != l.2)
                    .map(|l| (l.0, l.1, l.2, "beside it")),
            );
        }
    }
    for (i, printed, sum, place) in found {
        let c = &mut cells[i];
        c.doubt = "The printed total differs from the sum".into();
        notes.push(format!(
            "The total in {}{} is printed as {}, but the numbers {place} add up to {}",
            column(c.column),
            c.row + 1,
            shown(printed),
            shown(sum)
        ));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn reader(t: &[&str]) -> Reader {
        Reader::new(t.iter().map(|s| s.to_string()), DecimalMark::Auto, DateOrder::Auto)
    }
    fn number(r: &Reader, t: &str) -> Option<(String, String)> {
        match r.read(t) {
            Value::Is { number, format, .. } => Some((number, format)),
            _ => None,
        }
    }
    fn is(r: &Reader, t: &str, n: &str, f: &str) {
        assert_eq!(number(r, t), Some((n.into(), f.into())), "{t}");
    }
    #[test]
    fn numbers_follow_the_habits_of_the_document() {
        let en = reader(&["1,250.50"]);
        is(&en, "1,234.50", "1234.50", "#,##0.00");
        is(&en, "-75", "-75", "0");
        is(&en, "(1,250.00)", "-1250.00", "#,##0.00;(#,##0.00)");
        is(&en, "$ 9.99", "9.99", "\"$ \"0.00");
        is(&en, "12.5%", "0.125", "0.0%");
        is(&en, "7%", "0.07", "0%");
        let de = reader(&["1.250,50 €"]);
        is(&de, "1.234", "1234", "#,##0");
        is(&de, "3,5", "3.5", "0.0");
        is(&de, "1 250,00 €", "1250.00", "#,##0.00\" €\"");
        assert_eq!(number(&de, "1,234.50"), None);
    }
    #[test]
    fn literal_values_survive() {
        let r = reader(&[]);
        for s in [
            "00123",
            "12,34",
            "1.2.3",
            "+44",
            "1e5",
            "",
            "-",
            "1234567890123456",
            "=1+1",
            "12-05",
            "A1",
        ] {
            assert_eq!(r.read(s), Value::Text, "{s}");
        }
        let col = |v: &[&str]| codes(&v.iter().map(|s| s.to_string()).collect::<Vec<_>>());
        assert!(col(&["Any", "00123", "456"]) && col(&["Account No.", "48213", "48214"]) && col(&["#", "1", "2"]));
        assert!(
            !col(&["Number of visitors", "48213"]) && !col(&["Amount", "12"]) && !col(&["Order", "12", "1,250.00"])
        );
    }
    #[test]
    fn what_can_be_read_in_two_ways_is_reported() {
        assert!(matches!(reader(&[]).read("1.234"), Value::Doubt(_)));
        assert!(matches!(reader(&["1.5", "2,5"]).read("1,234"), Value::Doubt(_)));
        assert!(matches!(reader(&[]).read("03/04/2026"), Value::Doubt(_)));
        assert!(matches!(reader(&[]).read("31/02/2026"), Value::Doubt(_)));
        assert!(matches!(reader(&["1.5"]).read("1O5"), Value::Doubt(_)));
        assert!(matches!(reader(&["1.5"]).read("12 500"), Value::Doubt(_)));
    }
    #[test]
    fn dates_become_days() {
        let r = reader(&["25/12/2026"]);
        is(&r, "03/04/2026", "46115", "dd/mm/yyyy");
        is(&reader(&["12/25/2026"]), "03/04/2026", "46085", "mm/dd/yyyy");
        is(&r, "2026-12-22", "46378", "yyyy\\-mm\\-dd");
        is(&r, "22.12.2026", "46378", "dd\\.mm\\.yyyy");
        is(&r, "22 December 2026", "46378", "[$-409]dd mmmm yyyy");
        is(&r, "Dec 22, 2026", "46378", "[$-409]mmm dd\\, yyyy");
        is(&r, "1/3/1901", "426", "d/m/yyyy");
    }
    fn sheet(rows: &[&[&str]]) -> (Vec<TableCell>, Vec<String>) {
        let r = reader(&["1.5"]);
        let mut v: Vec<TableCell> = rows
            .iter()
            .enumerate()
            .flat_map(|(row, l)| {
                l.iter().enumerate().map(move |(column, t)| TableCell {
                    row,
                    column,
                    down: 1,
                    across: 1,
                    text: t.to_string(),
                    ..Default::default()
                })
            })
            .collect();
        let mut n = vec![];
        totals(&mut v, &r, &mut n);
        (v, n)
    }
    #[test]
    fn days_and_amounts_of_statements() {
        let d = |t: &str| day(t).map(|d| (d.year, d.a, d.b, d.open));
        for (t, want) in [
            ("02/11/26", Some((Some(2026), 2, 11, true))),
            ("2 Nov", Some((None, 2, 11, false))),
            ("02NOV26", Some((Some(2026), 2, 11, false))),
            ("02.11.", Some((None, 2, 11, true))),
            ("Mon 2nd November 2026", Some((Some(2026), 2, 11, false))),
            ("Dec 24, 2026", Some((Some(2026), 24, 12, false))),
            ("15 déc. 2026", Some((Some(2026), 15, 12, false))),
            ("2026-11-02", Some((Some(2026), 2, 11, false))),
            ("12.50", None),
            ("31/31/26", None),
            ("12 MAIN", None),
            ("1.2.3", None),
            ("ATM 12", None),
        ] {
            assert_eq!(d(t), want, "{t}");
        }
        let b = |t: &str| booked(t).map(|b| (b.core, b.mark, b.minus));
        for (t, want) in [
            ("3,466.65 CR", Some(("3,466.65", 1, false))),
            ("12.50DR", Some(("12.50", -1, false))),
            ("1.250,00 S", Some(("1.250,00", -1, false))),
            ("56.69-", Some(("56.69", 0, true))),
            ("+€12.00", Some(("€12.00", 0, false))),
            ("IE24120309123456", None),
            ("50%", None),
            ("00123", None),
        ] {
            assert_eq!(b(t), want.map(|w| (w.0.to_owned(), w.1, w.2)), "{t}");
        }
    }
    #[test]
    fn printed_totals_are_compared_and_never_corrected() {
        let (v, n) = sheet(&[&["Item", "Sum"], &["A", "10.10"], &["B", "20.20"], &["Total", "30.30"]]);
        assert!(n.is_empty() && v.iter().all(|c| c.doubt.is_empty()), "{n:?}");
        let (v, n) = sheet(&[&["Item", "Sum"], &["A", "10.10"], &["B", "20.20"], &["Total", "31.30"]]);
        assert_eq!(
            n,
            ["The total in B4 is printed as 31.30, but the numbers above it add up to 30.30"]
        );
        assert_eq!((v[7].text.as_str(), v[7].doubt.is_empty()), ("31.30", false));
        // Subtotals, then a total of all.
        let (_, n) = sheet(&[
            &["Item", "Sum"],
            &["A", "1"],
            &["B", "2"],
            &["Subtotal", "3"],
            &["C", "4"],
            &["D", "5"],
            &["Subtotal", "9"],
            &["Grand total", "12"],
        ]);
        assert!(n.is_empty(), "{n:?}");
    }
}
