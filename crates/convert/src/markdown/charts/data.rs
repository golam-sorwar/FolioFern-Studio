//! Rows of a chart or map: written into the source, or in a table or JSON file that a person chose.
use super::json::place;
use crate::{
    builtin::{chart::first_day, xlsx::fields},
    markdown::board::{trouble, Board, Made},
};
use serde_json::Value;
use std::collections::BTreeMap;

const MOST_ROWS: usize = 50_000;
const MOST_CELLS: usize = 600_000;

#[derive(Debug, Clone, PartialEq)]
pub enum Cell {
    Number(f64),
    Text(String),
}
#[derive(Debug, Clone, Default)]
pub struct Row {
    pub cells: BTreeMap<String, Cell>,
    /// Counted from 1, as a person would.
    pub no: usize,
}
#[derive(Debug, Clone, Default)]
pub struct Rows {
    pub rows: Vec<Row>,
    /// Name of the file, or nothing for rows in the source.
    pub file: Option<String>,
    path: Vec<String>,
}
impl Rows {
    /// Line and column of a row, as far as it stands in the source.
    pub fn place(&self, source: &str, no: usize, field: &str) -> (usize, usize) {
        let mut all: Vec<&str> = self.path.iter().map(String::as_str).collect();
        let no = no.saturating_sub(1).to_string();
        match self.file {
            Some(_) => all.push("url"),
            None => all.extend(["values", &no, field]),
        }
        place(source, &all)
    }
}
pub fn text(v: &Value) -> Option<Cell> {
    match v {
        Value::Null => None,
        Value::Number(n) => n.as_f64().map(Cell::Number),
        Value::String(s) => Some(Cell::Text(s.clone())),
        Value::Bool(b) => Some(Cell::Text(b.to_string())),
        // Values inside of values are not used by any chart here.
        v => Some(Cell::Text(v.to_string().chars().take(200).collect())),
    }
}
fn many(at: (usize, usize)) -> crate::markdown::registry::Trouble {
    trouble(
        at.0,
        at.1,
        format!("more than {MOST_ROWS} rows or {MOST_CELLS} values are not drawn"),
    )
}
fn listed(all: &[Value], at: (usize, usize)) -> Made<Vec<Row>> {
    let mut rows = vec![];
    let mut cells = 0;
    for (i, v) in all.iter().enumerate() {
        let mut r = Row {
            no: i + 1,
            ..Default::default()
        };
        match v {
            Value::Object(o) => r.cells = o.iter().filter_map(|(k, v)| Some((k.clone(), text(v)?))).collect(),
            // A list of plain values has one column.
            v => r.cells.extend(text(v).map(|c| ("data".to_owned(), c))),
        }
        cells += r.cells.len();
        if i >= MOST_ROWS || cells > MOST_CELLS {
            return Err(many(at));
        }
        rows.push(r);
    }
    Ok(rows)
}
/// A table as text: the first row holds the names.
pub fn table(t: &str, at: (usize, usize)) -> Made<Vec<Row>> {
    let mut all = fields(t).into_iter().filter(|r| r.iter().any(|c| !c.trim().is_empty()));
    let names = all.next().unwrap_or_default();
    let mut rows = vec![];
    let mut cells = 0;
    for (i, r) in all.enumerate() {
        let cells_of = names.iter().zip(r).filter(|(_, c)| !c.trim().is_empty());
        let row = Row {
            cells: cells_of
                .map(|(k, c)| {
                    (
                        k.trim().to_owned(),
                        number(&c).map_or_else(|| Cell::Text(c.trim().to_owned()), Cell::Number),
                    )
                })
                .collect(),
            no: i + 1,
        };
        cells += row.cells.len();
        if i >= MOST_ROWS || cells > MOST_CELLS {
            return Err(many(at));
        }
        rows.push(row);
    }
    Ok(rows)
}
/// A number in the usual form with a point. A leading zero makes it a name, as in a post code.
fn number(t: &str) -> Option<f64> {
    let t = t.trim();
    let digits = t.trim_start_matches(['-', '+']);
    let name = digits.len() > 1 && digits.starts_with('0') && !digits.starts_with("0.");
    let sane = digits.starts_with(|c: char| c.is_ascii_digit() || c == '.');
    t.parse::<f64>().ok().filter(|v| v.is_finite() && !name && sane)
}
pub(crate) fn chosen(files: &[(String, Vec<u8>)], name: &str) -> Option<usize> {
    let tail = |n: &str| n.rsplit(['/', '\\']).next().unwrap_or(n).to_owned();
    files.iter().position(|f| f.0 == name).or_else(|| {
        let mut same = files.iter().enumerate().filter(|(_, f)| tail(&f.0) == tail(name));
        let (i, first) = same.next()?;
        // Two different files of the same name could be mixed up. One that was chosen twice can't.
        same.all(|(_, f)| f.1 == first.1).then_some(i)
    })
}
/// The bytes of a chosen file. Addresses are never followed.
pub fn file<'a>(b: &Board<'a>, name: &str, at: (usize, usize)) -> Made<&'a [u8]> {
    if name.contains("://") || name.starts_with("//") || name.starts_with("data:") {
        return Err(trouble(
            at.0,
            at.1,
            "addresses are not followed; choose the file from this computer instead",
        ));
    }
    let found = chosen(b.files, name).map(|i| &b.files[i]);
    found.map(|f| f.1.as_slice()).ok_or_else(|| {
        trouble(
            at.0,
            at.1,
            format!("the file “{name}” was not chosen for this document"),
        )
    })
}
/// Reads the rows that a chart or map names. `path` leads to them in the source.
pub fn read(b: &mut Board, data: &Value, source: &str, path: &[&str]) -> Made<Rows> {
    let at = |p: &[&str]| {
        let mut all = path.to_vec();
        all.extend(p);
        place(source, &all)
    };
    let form = data.get("format");
    let kind = form.and_then(|f| f.get("type")).and_then(Value::as_str);
    if let Some(v) = data.get("values") {
        let rows = match v {
            Value::Array(a) => listed(a, at(&["values"]))?,
            Value::String(s) => table(s, at(&["values"]))?,
            Value::Object(_) => listed(std::slice::from_ref(v), at(&["values"]))?,
            _ => {
                let p = at(&["values"]);
                return Err(trouble(p.0, p.1, "“values” is a list of rows, or a table as text"));
            }
        };
        return Ok(Rows {
            rows,
            file: None,
            path: path.iter().map(|p| (*p).to_owned()).collect(),
        });
    }
    let Some(url) = data.get("url").and_then(Value::as_str) else {
        let p = at(&[]);
        return Err(trouble(
            p.0,
            p.1,
            "data needs “values” or the name of a chosen file in “url”",
        ));
    };
    let p = at(&["url"]);
    let bytes = file(b, url, p)?;
    if bytes.len() > 64 << 20 {
        return Err(trouble(p.0, p.1, "this file is larger than 64 MB"));
    }
    let t = crate::builtin::pack::decoded(bytes);
    let end = url.rsplit('.').next().unwrap_or("").to_ascii_lowercase();
    let rows = match kind.unwrap_or(end.as_str()) {
        "json" => {
            let v: Value =
                serde_json::from_str(&t).map_err(|e| trouble(p.0, p.1, format!("“{url}” is no valid JSON: {e}")))?;
            let mut own = &v;
            if let Some(q) = form.and_then(|f| f.get("property")).and_then(Value::as_str) {
                for step in q.split('.') {
                    own = own
                        .get(step)
                        .ok_or_else(|| trouble(p.0, p.1, format!("“{url}” holds nothing named “{q}”")))?;
                }
            }
            match own {
                Value::Array(a) => listed(a, p)?,
                _ => return Err(trouble(p.0, p.1, format!("“{url}” holds no list of rows"))),
            }
        }
        "csv" | "tsv" | "txt" => table(&t, p)?,
        k => {
            return Err(trouble(
                p.0,
                p.1,
                format!("files of the type “{k}” cannot be read here; CSV, TSV and JSON can"),
            ))
        }
    };
    Ok(Rows {
        rows,
        file: Some(url.to_owned()),
        path: path.iter().map(|p| (*p).to_owned()).collect(),
    })
}

/// `2024`, `2024-05`, `2024-05-06` and `2024-05-06T07:08:09`, as a spreadsheet counts days.
pub fn day(t: &str) -> Option<f64> {
    let t = t.trim();
    let (date, time) = match t.find(['T', ' ']) {
        Some(i) => (&t[..i], Some(t[i + 1..].trim())),
        None => (t, None),
    };
    let p: Vec<&str> = date.split(['-', '/']).collect();
    if p.len() > 3 || p[0].len() != 4 || p.iter().skip(1).any(|p| p.is_empty() || p.len() > 2) {
        return None;
    }
    let v: Vec<i64> = p
        .iter()
        .map(|p| p.bytes().all(|b| b.is_ascii_digit()).then(|| p.parse().ok()).flatten())
        .collect::<Option<_>>()?;
    let (m, d) = (v.get(1).copied().unwrap_or(1), v.get(2).copied().unwrap_or(1));
    if !(1..=12).contains(&m) || d < 1 {
        return None;
    }
    let first = first_day(v[0] * 12 + m - 1, 'm');
    if first + d as f64 - 1.0 >= first_day(v[0] * 12 + m, 'm') {
        return None;
    }
    let mut out = first + d as f64 - 1.0;
    if let Some(t) = time {
        let t = t.trim_end_matches('Z');
        let q: Vec<f64> = t.split(':').map(|p| p.parse().ok()).collect::<Option<_>>()?;
        let ok = |i: usize, most: f64| q.get(i).is_none_or(|v| (0.0..most).contains(v));
        if q.len() > 3 || !ok(0, 24.0) || !ok(1, 60.0) || !ok(2, 60.0) {
            return None;
        }
        let at = |i: usize| q.get(i).copied().unwrap_or(0.0);
        out += (at(0) * 3600.0 + at(1) * 60.0 + at(2)) / 86_400.0;
    }
    Some(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn days_are_read_and_impossible_ones_refused() {
        assert_eq!(day("1970-01-01"), Some(25_569.0));
        assert_eq!(day("2024-02-29T12:00"), Some(45_351.5));
        assert_eq!(day("2024"), day("2024-01-01"));
        for t in [
            "2023-02-29",
            "2024-13",
            "12-05-2024",
            "x",
            "",
            "2024-01-01T25:00",
            "é024",
            "2024-é",
        ] {
            assert_eq!(day(t), None, "{t}");
        }
    }
    #[test]
    fn a_table_keeps_names_and_numbers_apart() {
        let r = table("place,code,n\n\"A, b\",007,1.50\nC,12,\n", (0, 0)).unwrap();
        assert_eq!(r[0].cells["place"], Cell::Text("A, b".into()));
        assert_eq!(r[0].cells["code"], Cell::Text("007".into()));
        assert_eq!(r[0].cells["n"], Cell::Number(1.5));
        assert!(!r[1].cells.contains_key("n") && r[1].no == 2);
    }
}
