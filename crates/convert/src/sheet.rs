//! Reads the values of one sheet of an XLSX workbook. Formulas are not worked out; their saved results count.
use ff_core::{FfError, Result};
use roxmltree::{Document, Node};
use std::{collections::HashMap, io::Read};

const PART: u64 = 256 << 20;
const COLUMNS: usize = 2000;
const CELLS: usize = 5_000_000;

pub struct Sheet {
    pub rows: Vec<Vec<String>>,
    pub names: Vec<String>,
    pub name: String,
}
type Zip<'a> = zip::ZipArchive<std::io::Cursor<&'a [u8]>>;

fn bad() -> FfError {
    FfError::damaged("the workbook is damaged")
}
fn part(z: &mut Zip, name: &str) -> Result<Option<String>> {
    let Ok(f) = z.by_name(name) else { return Ok(None) };
    if f.size() > PART {
        return Err(FfError::invalid(
            "this workbook is too large; split it into smaller ones",
        ));
    }
    let mut s = String::new();
    // The stated size can lie, so reading stops by itself as well.
    f.take(PART + 1).read_to_string(&mut s).map_err(|_| bad())?;
    if s.len() as u64 > PART {
        return Err(FfError::invalid(
            "this workbook is too large; split it into smaller ones",
        ));
    }
    Ok(Some(s))
}
fn kids<'a>(n: Node<'a, 'a>, name: &'static str) -> impl Iterator<Item = Node<'a, 'a>> {
    n.descendants().filter(move |c| c.tag_name().name() == name)
}
/// All text of a cell, without the reading aids above East Asian words.
fn words(n: Node) -> String {
    n.descendants()
        .filter(|t| t.tag_name().name() == "t" && !t.ancestors().any(|a| a.tag_name().name() == "rPh"))
        .filter_map(|t| t.text())
        .collect()
}
fn attr<'a>(n: Node<'a, '_>, name: &str) -> Option<&'a str> {
    n.attributes().find(|a| a.name() == name).map(|a| a.value())
}

/// Whether each cell format shows a day or a time.
fn dates(styles: &str) -> Result<Vec<bool>> {
    let d = Document::parse(styles).map_err(|_| bad())?;
    let own: HashMap<&str, bool> = kids(d.root(), "numFmt")
        .filter_map(|n| {
            // Colours, conditions and quoted words are not part of the date.
            let (mut plain, mut quoted, mut bracket, mut skip) = (String::new(), false, false, false);
            for c in attr(n, "formatCode")?.chars() {
                match c {
                    _ if skip => skip = false,
                    '\\' | '_' | '*' => skip = true,
                    '"' => quoted = !quoted,
                    '[' if !quoted => bracket = true,
                    ']' if !quoted => bracket = false,
                    c if !quoted && !bracket => plain.push(c.to_ascii_lowercase()),
                    _ => {}
                }
            }
            let first = plain.split(';').next().unwrap_or("").to_owned();
            Some((
                attr(n, "numFmtId")?,
                first.contains(['y', 'd', 'h', 's']) || first.contains("mm"),
            ))
        })
        .collect();
    Ok(kids(d.root(), "cellXfs")
        .flat_map(|x| x.children().filter(|c| c.tag_name().name() == "xf"))
        .map(|x| {
            let id = attr(x, "numFmtId").unwrap_or("0");
            own.get(id).copied().unwrap_or_else(|| {
                id.parse::<u32>()
                    .is_ok_and(|n| matches!(n, 14..=22 | 27..=36 | 45..=47 | 50..=58))
            })
        })
        .collect())
}
/// Days since 1970 as year, month and day.
fn civil(z: i64) -> (i64, i64, i64) {
    let z = z + 719_468;
    let era = z.div_euclid(146_097);
    let e = z.rem_euclid(146_097);
    let y = (e - e / 1460 + e / 36_524 - e / 146_096) / 365;
    let d = e - (365 * y + y / 4 - y / 100);
    let m = (5 * d + 2) / 153;
    let month = if m < 10 { m + 3 } else { m - 9 };
    (y + era * 400 + i64::from(month <= 2), month, d - (153 * m + 2) / 5 + 1)
}
/// A spreadsheet's day number as 2026-01-31, with the time when there is one.
fn day(v: f64, from_1904: bool) -> Option<String> {
    if !(0.0..2_958_466.0).contains(&v) {
        return None;
    }
    let mut secs = (v.fract() * 86_400.0).round() as i64;
    let mut days = v.trunc() as i64;
    if secs == 86_400 {
        (secs, days) = (0, days + 1);
    }
    let time = || {
        let (h, m, s) = (secs / 3600, secs / 60 % 60, secs % 60);
        if s == 0 {
            format!("{h:02}:{m:02}")
        } else {
            format!("{h:02}:{m:02}:{s:02}")
        }
    };
    if days == 0 && !from_1904 {
        return Some(time());
    }
    // The other calendar counts a 29 February 1900 that never was.
    let base = if from_1904 {
        -24_107
    } else if days < 60 {
        -25_568
    } else {
        -25_569
    };
    let (y, m, d) = civil(days + base);
    let date = format!("{y:04}-{m:02}-{d:02}");
    Some(if secs == 0 { date } else { format!("{date} {}", time()) })
}
fn number(s: &str) -> String {
    match s.trim().parse::<f64>() {
        // Saved numbers carry binary dust such as 1.1000000000000001; 15 digits are what people see.
        Ok(v) if v.is_finite() && v.abs() < 1e15 && (v == 0.0 || v.abs() >= 1e-9) => {
            let whole = if v.abs() < 1.0 { 0 } else { v.abs().log10() as usize + 1 };
            let t = format!("{v:.*}", 15 - whole.min(15));
            if t.contains('.') {
                t.trim_end_matches('0').trim_end_matches('.').into()
            } else {
                t
            }
        }
        _ => s.trim().into(),
    }
}
/// `BC12` is column 54, counted from zero.
fn column(r: &str) -> Option<usize> {
    let mut n = 0usize;
    for b in r.bytes().take_while(u8::is_ascii_alphabetic) {
        n = n.checked_mul(26)? + (b.to_ascii_uppercase() - b'A') as usize + 1;
    }
    n.checked_sub(1).filter(|n| *n < 1 << 14)
}

/// The rows of a sheet: the asked one, or the first visible one that holds anything.
pub fn read(b: &[u8], wanted: Option<&str>) -> Result<Sheet> {
    let mut z = zip::ZipArchive::new(std::io::Cursor::new(b)).map_err(|_| bad())?;
    let book = part(&mut z, "xl/workbook.xml")?
        .ok_or_else(|| FfError::unsupported("this data file; save it as XLSX, CSV, JSON or XFDF"))?;
    let book = Document::parse(&book).map_err(|_| bad())?;
    let from_1904 = kids(book.root(), "workbookPr").any(|n| matches!(attr(n, "date1904"), Some("1" | "true")));
    let rels = part(&mut z, "xl/_rels/workbook.xml.rels")?.ok_or_else(bad)?;
    let rels = Document::parse(&rels).map_err(|_| bad())?;
    let target: HashMap<&str, String> = kids(rels.root(), "Relationship")
        .filter_map(|r| {
            let t = attr(r, "Target")?;
            let t = t.strip_prefix('/').map_or_else(|| format!("xl/{t}"), str::to_owned);
            Some((attr(r, "Id")?, t))
        })
        .collect();
    let sheets: Vec<(&str, &String)> = kids(book.root(), "sheet")
        .filter(|s| !matches!(attr(*s, "state"), Some("hidden" | "veryHidden")))
        .filter_map(|s| {
            let id = s.attributes().find(|a| a.name() == "id")?.value();
            Some((attr(s, "name")?, target.get(id)?))
        })
        .collect();
    let names: Vec<String> = sheets.iter().map(|s| s.0.to_owned()).collect();
    let shared = part(&mut z, "xl/sharedStrings.xml")?.unwrap_or_default();
    let shared: Vec<String> = if shared.is_empty() {
        vec![]
    } else {
        let d = Document::parse(&shared).map_err(|_| bad())?;
        kids(d.root(), "si").map(words).collect()
    };
    let dated = match part(&mut z, "xl/styles.xml")? {
        Some(s) => dates(&s)?,
        None => vec![],
    };
    if let Some(w) = wanted.filter(|w| !names.iter().any(|n| n == w)) {
        return Err(FfError::invalid(format!("the workbook has no sheet “{w}”")));
    }
    for (name, at) in sheets {
        if wanted.is_some_and(|w| w != name) {
            continue;
        }
        let s = part(&mut z, at)?.ok_or_else(bad)?;
        let d = Document::parse(&s).map_err(|_| bad())?;
        let (mut rows, mut total) = (vec![], 0);
        for r in kids(d.root(), "row") {
            let mut row: Vec<String> = vec![];
            for c in r.children().filter(|c| c.tag_name().name() == "c") {
                let at = attr(c, "r").and_then(column).unwrap_or(row.len());
                if at >= COLUMNS {
                    return Err(FfError::invalid("this sheet has too many columns"));
                }
                let raw = c
                    .children()
                    .find(|v| v.tag_name().name() == "v")
                    .and_then(|v| v.text())
                    .unwrap_or("");
                let v = match attr(c, "t").unwrap_or("n") {
                    "s" => raw
                        .trim()
                        .parse()
                        .ok()
                        .and_then(|i: usize| shared.get(i))
                        .ok_or_else(bad)?
                        .clone(),
                    "inlineStr" => words(c),
                    "str" => raw.into(),
                    "b" => if raw.trim() == "1" { "true" } else { "false" }.into(),
                    "e" => {
                        return Err(FfError::invalid(format!(
                            "cell {} of “{name}” holds the error {raw}",
                            attr(c, "r").unwrap_or("?")
                        )))
                    }
                    _ => {
                        let style = attr(c, "s").and_then(|s| s.parse::<usize>().ok()).unwrap_or(0);
                        dated
                            .get(style)
                            .copied()
                            .unwrap_or(false)
                            .then(|| day(raw.trim().parse().ok()?, from_1904))
                            .flatten()
                            .unwrap_or_else(|| number(raw))
                    }
                };
                if at >= row.len() {
                    total += at + 1 - row.len();
                    row.resize(at + 1, String::new());
                }
                row[at] = v;
            }
            if total > CELLS {
                return Err(FfError::invalid("this sheet is too large; split it into smaller ones"));
            }
            if row.iter().any(|c| !c.trim().is_empty()) {
                rows.push(row);
            }
        }
        if !rows.is_empty() || wanted.is_some() {
            return Ok(Sheet {
                rows,
                names,
                name: name.into(),
            });
        }
    }
    Err(FfError::invalid("the workbook has no sheet with data"))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn days_and_numbers_read_as_people_see_them() {
        for (v, old, want) in [
            (1.0, false, "1900-01-01"),
            (61.0, false, "1900-03-01"),
            (45351.0, false, "2024-02-29"),
            (45351.75, false, "2024-02-29 18:00"),
            (0.5, false, "12:00"),
            (43889.0, true, "2024-02-29"),
        ] {
            assert_eq!(day(v, old).as_deref(), Some(want), "{v}");
        }
        for (s, want) in [
            ("1.1000000000000001", "1.1"),
            ("1250", "1250"),
            ("-0.05", "-0.05"),
            ("100", "100"),
            ("0", "0"),
            ("1E+20", "1E+20"),
            ("123456789012345", "123456789012345"),
        ] {
            assert_eq!(number(s), want);
        }
        assert_eq!((column("A1"), column("BC12"), column("7")), (Some(0), Some(54), None));
    }
}
