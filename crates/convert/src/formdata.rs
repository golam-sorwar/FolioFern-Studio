//! Form values to and from JSON, XFDF and CSV.
use ff_core::{FfError, FieldValue, FormDataFormat, Result};

const LIMIT: usize = 64 << 20;

fn xml(s: &str) -> String {
    s.chars()
        .filter(|c| !c.is_control() || matches!(c, '\n' | '\t'))
        .map(|c| match c {
            '&' => "&amp;".into(),
            '<' => "&lt;".into(),
            '>' => "&gt;".into(),
            '"' => "&quot;".into(),
            c => c.to_string(),
        })
        .collect()
}

pub fn write(values: &[(String, String)], f: FormDataFormat) -> Result<(String, &'static str)> {
    Ok(match f {
        FormDataFormat::Json => {
            let m: serde_json::Map<_, _> = values
                .iter()
                .map(|(k, v)| (k.clone(), serde_json::Value::String(v.clone())))
                .collect();
            let s = serde_json::to_string_pretty(&m).map_err(|e| FfError::verify(e.to_string()))?;
            (s + "\n", "json")
        }
        FormDataFormat::Xfdf => {
            let body: String = values
                .iter()
                .map(|(k, v)| format!("    <field name=\"{}\"><value>{}</value></field>\n", xml(k), xml(v)))
                .collect();
            (format!("<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<xfdf xmlns=\"http://ns.adobe.com/xfdf/\" xml:space=\"preserve\">\n  <fields>\n{body}  </fields>\n</xfdf>\n"), "xfdf")
        }
        FormDataFormat::Csv => {
            let (names, row): (Vec<_>, Vec<_>) = values.iter().cloned().unzip();
            (format!("\u{FEFF}{}", crate::text::csv(&[names, row])), "csv")
        }
    })
}

/// Splits separated text. Quotes may hold separators, line breaks and doubled quotes.
fn rows(s: &str, sep: char) -> Result<Vec<Vec<String>>> {
    let (mut out, mut row, mut cell, mut quoted) = (vec![], vec![], String::new(), false);
    let mut c = s.chars().peekable();
    while let Some(ch) = c.next() {
        match ch {
            '"' if quoted && c.peek() == Some(&'"') => {
                cell.push('"');
                c.next();
            }
            '"' if quoted => quoted = false,
            '"' if cell.is_empty() => quoted = true,
            '\r' if !quoted && c.peek() == Some(&'\n') => {}
            '\n' | '\r' if !quoted => {
                row.push(std::mem::take(&mut cell));
                out.push(std::mem::take(&mut row));
            }
            ch if ch == sep && !quoted => row.push(std::mem::take(&mut cell)),
            ch => cell.push(ch),
        }
    }
    if quoted {
        return Err(FfError::damaged("a quoted cell is never closed"));
    }
    if !cell.is_empty() || !row.is_empty() {
        row.push(cell);
        out.push(row);
    }
    out.retain(|r| r.iter().any(|c| !c.trim().is_empty()));
    Ok(out)
}

/// Reads one record per form copy. JSON may hold one object or a list; CSV has a heading row.
pub fn read(b: &[u8]) -> Result<Vec<Vec<FieldValue>>> {
    if b.len() > LIMIT {
        return Err(FfError::invalid(
            "the data file is larger than 64 MB; split it into smaller ones",
        ));
    }
    let s = std::str::from_utf8(b)
        .map_err(|_| FfError::invalid("save the data file as UTF-8 text (in a spreadsheet, “CSV UTF-8”)"))?
        .trim_start_matches('\u{FEFF}');
    let head = s.trim_start();
    if head.starts_with('<') {
        let doc = roxmltree::Document::parse(s).map_err(|e| FfError::damaged(e.to_string()))?;
        let mut out = vec![];
        for v in doc.descendants().filter(|n| n.tag_name().name() == "value") {
            // Nested fields join their names with dots.
            let mut names: Vec<&str> = v
                .ancestors()
                .filter(|n| n.tag_name().name() == "field")
                .filter_map(|n| n.attribute("name"))
                .collect();
            names.reverse();
            if !names.is_empty() {
                out.push(FieldValue {
                    name: names.join("."),
                    value: v.text().unwrap_or("").into(),
                });
            }
        }
        return if out.is_empty() {
            Err(FfError::invalid("the file holds no field values"))
        } else {
            Ok(vec![out])
        };
    }
    if head.starts_with(['{', '[']) {
        let v: serde_json::Value = serde_json::from_str(head).map_err(|e| FfError::damaged(e.to_string()))?;
        let list = match v {
            serde_json::Value::Array(a) => a,
            one => vec![one],
        };
        return list
            .into_iter()
            .map(|r| {
                let serde_json::Value::Object(m) = r else {
                    return Err(FfError::invalid("each record must list field names and values"));
                };
                m.into_iter()
                    .map(|(name, v)| {
                        let value = match v {
                            serde_json::Value::String(s) => s,
                            serde_json::Value::Null => String::new(),
                            serde_json::Value::Bool(_) | serde_json::Value::Number(_) => v.to_string(),
                            _ => return Err(FfError::invalid(format!("“{name}” is not a plain value"))),
                        };
                        Ok(FieldValue { name, value })
                    })
                    .collect()
            })
            .collect();
    }
    let first = s.lines().next().unwrap_or("");
    let count = |c: char| first.matches(c).count();
    let sep = [',', ';', '\t']
        .into_iter()
        .max_by_key(|c| (count(*c), *c == ','))
        .unwrap_or(',');
    let mut all = rows(s, sep)?.into_iter();
    let names: Vec<String> = all
        .next()
        .ok_or_else(|| FfError::invalid("the data file is empty"))?
        .iter()
        .map(|n| n.trim().to_owned())
        .collect();
    let mut seen = std::collections::HashSet::new();
    if let Some(n) = names.iter().find(|n| !n.is_empty() && !seen.insert(n.as_str())) {
        return Err(FfError::invalid(format!("the heading “{n}” appears twice")));
    }
    let out: Vec<Vec<FieldValue>> = all
        .map(|r| {
            names
                .iter()
                .zip(r)
                .filter(|(n, _)| !n.is_empty())
                .map(|(name, value)| FieldValue {
                    name: name.clone(),
                    // The mark that keeps spreadsheets from running a cell is not part of its value.
                    value: value
                        .strip_prefix('\'')
                        .filter(|v| v.starts_with(['=', '@', '+', '-', '\t', '\r']))
                        .map_or(value.clone(), str::to_owned),
                })
                .collect()
        })
        .collect();
    if out.is_empty() {
        return Err(FfError::invalid("add at least one row below the headings"));
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn every_format_round_trips() {
        let v: Vec<(String, String)> = [
            ("name", "Ana \"Nena\" Ñandú, রহিম"),
            ("notes", "line 1\nline 2; <b>&"),
            ("code", "007"),
            ("sum", "=1+1"),
            ("delta", "-5.50"),
            ("a.b", ""),
        ]
        .map(|(a, b)| (a.into(), b.into()))
        .to_vec();
        for f in [FormDataFormat::Json, FormDataFormat::Xfdf, FormDataFormat::Csv] {
            let (s, _) = write(&v, f).unwrap();
            let mut back: Vec<_> = read(s.as_bytes()).unwrap()[0]
                .iter()
                .map(|f| (f.name.clone(), f.value.clone()))
                .collect();
            let mut want = v.clone();
            back.sort();
            want.sort();
            assert_eq!(back, want, "{f:?}: {s}");
        }
        assert!(write(&v, FormDataFormat::Csv).unwrap().0.contains("'=1+1"));
    }
    #[test]
    fn spreadsheets_in_the_wild() {
        let r = read(b"name;city\r\n\"Bo; Li\";Porto\r\n\r\nAda;\"Two\nlines\"").unwrap();
        assert_eq!(
            (r.len(), r[0][0].value.as_str(), r[1][1].value.as_str()),
            (2, "Bo; Li", "Two\nlines")
        );
        for bad in [&b"a,a\n1,2"[..], b"a,b", b"", b"a\n\"open", b"[1]", b"<x/>", b"a\n\xff"] {
            assert!(read(bad).is_err(), "{bad:?}");
        }
        // Entities are never fetched or expanded.
        assert!(read(b"<!DOCTYPE x [<!ENTITY e SYSTEM \"file:///etc/passwd\">]><xfdf><field name=\"a\"><value>&e;</value></field></xfdf>").is_err());
    }
}
