//! Minimal, neutral Office Open XML packages. No application or author properties are written.
use crate::text::esc;
use ff_core::{CellKind, FfError, FoundTable, Result};
use std::io::Write;
use zip::{write::SimpleFileOptions, ZipWriter};

pub const HEAD: &str = "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\n";
pub const REL: &str = "http://schemas.openxmlformats.org/officeDocument/2006/relationships";
pub fn x(s: &str) -> String {
    esc(&s.chars().filter(|c| !c.is_control() || *c == '\t').collect::<String>())
}

pub fn package(parts: &[(String, Vec<u8>)]) -> Result<Vec<u8>> {
    let mut z = ZipWriter::new(std::io::Cursor::new(Vec::new()));
    let bad = |_| FfError::damaged("package");
    // A fixed timestamp keeps output reproducible and free of machine details.
    let o = SimpleFileOptions::default()
        .compression_method(zip::CompressionMethod::Deflated)
        .last_modified_time(zip::DateTime::default());
    for (n, d) in parts {
        z.start_file(n.as_str(), o).map_err(bad)?;
        z.write_all(d)?;
    }
    Ok(z.finish().map_err(bad)?.into_inner())
}
pub fn rels(items: &[(&str, &str, &str)]) -> String {
    format!("{HEAD}<Relationships xmlns=\"http://schemas.openxmlformats.org/package/2006/relationships\">{}</Relationships>", items.iter().map(|(i, t, p)| format!("<Relationship Id=\"{i}\" Type=\"{REL}/{t}\" Target=\"{p}\"{}/>", if *t == "hyperlink" { " TargetMode=\"External\"" } else { "" })).collect::<String>())
}
pub fn types(over: &[(String, &str)]) -> String {
    format!("{HEAD}<Types xmlns=\"http://schemas.openxmlformats.org/package/2006/content-types\"><Default Extension=\"rels\" ContentType=\"application/vnd.openxmlformats-package.relationships+xml\"/><Default Extension=\"xml\" ContentType=\"application/xml\"/><Default Extension=\"png\" ContentType=\"image/png\"/><Default Extension=\"jpeg\" ContentType=\"image/jpeg\"/>{}</Types>",
        over.iter().map(|(p, t)| format!("<Override PartName=\"{p}\" ContentType=\"application/vnd.openxmlformats-officedocument.{t}+xml\"/>")).collect::<String>())
}
pub fn emu(pt: f32) -> i64 {
    (pt * 12700.0) as i64
}

pub fn column(mut i: usize) -> String {
    let mut s = String::new();
    loop {
        s.insert(0, (b'A' + (i % 26) as u8) as char);
        if i < 26 {
            return s;
        }
        i = i / 26 - 1;
    }
}

/// A workbook with one sheet per table. Values keep the look they were printed with, everything else is
/// literal text, and nothing is ever a formula. `review` adds a sheet of what should be checked.
pub fn xlsx(tables: &[FoundTable], review: bool) -> Result<Vec<u8>> {
    let ns = "xmlns=\"http://schemas.openxmlformats.org/spreadsheetml/2006/main\"";
    let mut formats: Vec<String> = vec![];
    // Number format, doubt and wrapped text of each style, after the plain one.
    let mut styles: Vec<(usize, bool, bool)> = vec![(0, false, false)];
    let mut parts = vec![];
    let mut names: Vec<String> = vec![];
    let text = |at: &str, s: usize, t: &str| {
        format!(
            "<c r=\"{at}\" s=\"{s}\" t=\"inlineStr\"><is><t xml:space=\"preserve\">{}</t></is></c>",
            x(t)
        )
    };
    let sheet = |widths: Vec<usize>, data: String, merged: String| {
        let w: String = widths
            .iter()
            .enumerate()
            .map(|(c, w)| {
                format!(
                    "<col min=\"{0}\" max=\"{0}\" width=\"{1}\" customWidth=\"1\"/>",
                    c + 1,
                    (*w).clamp(8, 60) + 2
                )
            })
            .collect();
        format!("{HEAD}<worksheet {ns}><cols>{w}</cols><sheetData>{data}</sheetData>{merged}</worksheet>").into_bytes()
    };
    let mut doubts: Vec<[String; 4]> = vec![];
    for t in tables {
        // Keep the printed column relationships when the table's column lines are known.
        let mut widths: Vec<usize> = t
            .parts
            .first()
            .and_then(|p| {
                let mut edges = vec![p.area.x];
                edges.extend(
                    p.columns
                        .iter()
                        .copied()
                        .filter(|x| *x > p.area.x && *x < p.area.right()),
                );
                edges.push(p.area.right());
                edges.sort_by(f32::total_cmp);
                edges.dedup_by(|a, b| (*a - *b).abs() < 0.5);
                (edges.len() == t.columns + 1 && t.columns > 0).then(|| {
                    edges
                        .windows(2)
                        .map(|w| (((w[1] - w[0]) / 6.5).round() as usize).clamp(8, 60))
                        .collect()
                })
            })
            .unwrap_or_else(|| vec![8; t.columns.max(1)]);
        let (mut data, mut merged) = (String::new(), vec![]);
        let mut cells: Vec<_> = t.cells.iter().collect();
        cells.sort_by_key(|c| (c.row, c.column));
        let mut row = usize::MAX;
        for c in cells {
            let at = format!("{}{}", column(c.column), c.row + 1);
            if c.across > 1 || c.down > 1 {
                merged.push(format!(
                    "<mergeCell ref=\"{at}:{}{}\"/>",
                    column(c.column + c.across - 1),
                    c.row + c.down
                ));
            }
            if c.text.is_empty() {
                continue;
            }
            if c.across == 1 {
                widths[c.column] = widths[c.column].max(c.text.chars().count());
            }
            if row != c.row {
                if row != usize::MAX {
                    data += "</row>";
                }
                data += &format!("<row r=\"{}\">", c.row + 1);
                row = c.row;
            }
            let value = c.value.as_ref().filter(|_| c.kind != CellKind::Text);
            let format = match value {
                // Digits that stay text keep doing so when the cell is edited.
                None if c.text.contains(|c: char| c.is_ascii_digit()) => 49,
                None => 0,
                Some(_) if c.format == "0" || c.format.is_empty() => 0,
                Some(_) => {
                    164 + formats.iter().position(|f| *f == c.format).unwrap_or_else(|| {
                        formats.push(c.format.clone());
                        formats.len() - 1
                    })
                }
            };
            let style = (format, !c.doubt.is_empty(), c.text.chars().count() > 60);
            let s = styles.iter().position(|s| *s == style).unwrap_or_else(|| {
                styles.push(style);
                styles.len() - 1
            });
            data += &match value {
                Some(n) => format!("<c r=\"{at}\" s=\"{s}\"><v>{n}</v></c>"),
                None => text(&at, s, &c.text),
            };
            if !c.doubt.is_empty() {
                doubts.push([t.name.clone(), at, c.text.clone(), c.doubt.clone()]);
            }
        }
        if row != usize::MAX {
            data += "</row>";
        }
        doubts.extend(
            t.notes
                .iter()
                .map(|n| [t.name.clone(), String::new(), String::new(), n.clone()]),
        );
        let merged = if merged.is_empty() {
            String::new()
        } else {
            format!(
                "<mergeCells count=\"{}\">{}</mergeCells>",
                merged.len(),
                merged.concat()
            )
        };
        parts.push(sheet(widths, data, merged));
        names.push(t.name.clone());
    }
    if review && !doubts.is_empty() {
        let head = ["Sheet", "Cell", "As printed", "What to compare with the page"].map(str::to_owned);
        let data: String = [head]
            .iter()
            .chain(&doubts)
            .enumerate()
            .map(|(r, row)| {
                let cells: String = row
                    .iter()
                    .enumerate()
                    .filter(|(_, t)| !t.is_empty())
                    .map(|(c, t)| text(&format!("{}{}", column(c), r + 1), 0, t))
                    .collect();
                format!("<row r=\"{}\">{cells}</row>", r + 1)
            })
            .collect();
        parts.push(sheet(vec![14, 8, 20, 60], data, String::new()));
        names.push("To check".into());
    }
    let formats: String = formats
        .iter()
        .enumerate()
        .map(|(i, f)| format!("<numFmt numFmtId=\"{}\" formatCode=\"{}\"/>", 164 + i, x(f)))
        .collect();
    let formats = if formats.is_empty() {
        formats
    } else {
        format!(
            "<numFmts count=\"{}\">{formats}</numFmts>",
            formats.matches("<numFmt ").count()
        )
    };
    let cell: String = styles
        .iter()
        .map(|(f, doubt, wrap)| {
            format!(
                "<xf numFmtId=\"{f}\" fontId=\"0\" fillId=\"{}\" borderId=\"0\" xfId=\"0\" applyNumberFormat=\"1\" applyFill=\"1\" applyAlignment=\"1\"><alignment vertical=\"top\"{}/></xf>",
                if *doubt { 2 } else { 0 },
                if *wrap { " wrapText=\"1\"" } else { "" }
            )
        })
        .collect();
    let styles = format!("{HEAD}<styleSheet {ns}>{formats}<fonts count=\"1\"><font><sz val=\"11\"/><name val=\"Calibri\"/></font></fonts><fills count=\"3\"><fill><patternFill patternType=\"none\"/></fill><fill><patternFill patternType=\"gray125\"/></fill><fill><patternFill patternType=\"solid\"><fgColor rgb=\"FFFFE9A8\"/></patternFill></fill></fills><borders count=\"1\"><border><left/><right/><top/><bottom/><diagonal/></border></borders><cellStyleXfs count=\"1\"><xf numFmtId=\"0\" fontId=\"0\" fillId=\"0\" borderId=\"0\"/></cellStyleXfs><cellXfs count=\"{}\">{cell}</cellXfs><cellStyles count=\"1\"><cellStyle name=\"Normal\" xfId=\"0\" builtinId=\"0\"/></cellStyles></styleSheet>", cell.matches("<xf ").count());
    let list: String = names
        .iter()
        .enumerate()
        .map(|(i, n)| {
            let n: String = n.chars().filter(|c| !"[]:*?/\\".contains(*c)).take(31).collect();
            format!("<sheet name=\"{}\" sheetId=\"{1}\" r:id=\"r{1}\"/>", x(&n), i + 1)
        })
        .collect();
    let ids: Vec<(String, String)> = (1..=names.len())
        .map(|i| (format!("r{i}"), format!("worksheets/sheet{i}.xml")))
        .collect();
    let mut r: Vec<_> = ids.iter().map(|(a, b)| (a.as_str(), "worksheet", b.as_str())).collect();
    r.push(("st", "styles", "styles.xml"));
    let mut over = vec![
        ("/xl/workbook.xml".to_string(), "spreadsheetml.sheet.main"),
        ("/xl/styles.xml".into(), "spreadsheetml.styles"),
    ];
    over.extend((1..=names.len()).map(|i| (format!("/xl/worksheets/sheet{i}.xml"), "spreadsheetml.worksheet")));
    let mut all = vec![
        ("[Content_Types].xml".into(), types(&over).into_bytes()),
        (
            "_rels/.rels".into(),
            rels(&[("d1", "officeDocument", "xl/workbook.xml")]).into_bytes(),
        ),
        (
            "xl/workbook.xml".into(),
            format!("{HEAD}<workbook {ns} xmlns:r=\"{REL}\"><sheets>{list}</sheets></workbook>").into_bytes(),
        ),
        ("xl/styles.xml".into(), styles.into_bytes()),
        ("xl/_rels/workbook.xml.rels".into(), rels(&r).into_bytes()),
    ];
    all.extend(
        parts
            .into_iter()
            .enumerate()
            .map(|(i, p)| (format!("xl/worksheets/sheet{}.xml", i + 1), p)),
    );
    package(&all)
}

#[cfg(test)]
mod tests {
    #[test]
    fn columns_count_like_a_spreadsheet() {
        assert_eq!((super::column(0), super::column(27)), ("A".into(), "AB".into()));
    }
}
