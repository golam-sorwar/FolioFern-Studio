//! Safe, neutral spreadsheet, CSV and JSON exports for Data Studio.
//! Writes zero application or author branding and neutralizes spreadsheet formula injection.
use crate::ooxml::{column as xlsx_col, package, rels, types, HEAD, REL};
use ff_core::{DataTable, DecisionAction, FfError, MatchStatus, ReconcileEntry, ReconcileReport, Result};
use std::collections::BTreeMap;

/// Neutralizes leading formula-trigger characters (`=`, `+`, `-`, `@`, `\t`, `\r`)
/// while leaving pure numeric literals such as `-10.00` or `-0.05` untouched.
pub fn safe_spreadsheet_text(s: &str) -> String {
    if s.is_empty() || is_pure_number(s) {
        return s.to_owned();
    }
    let first_dangerous = matches!(s.as_bytes()[0], b'=' | b'+' | b'-' | b'@' | b'\t' | b'\r');
    let trimmed_dangerous = s
        .trim_start_matches(' ')
        .as_bytes()
        .first()
        .is_some_and(|&b| matches!(b, b'=' | b'@' | b'\t' | b'\r'));
    if first_dangerous || trimmed_dangerous {
        format!("'{s}")
    } else {
        s.to_owned()
    }
}

fn is_pure_number(s: &str) -> bool {
    let rest = s.strip_prefix(['-', '+']).unwrap_or(s);
    if rest.is_empty() {
        return false;
    }
    let mut saw_dot = false;
    let mut saw_digit = false;
    for b in rest.bytes() {
        match b {
            b'0'..=b'9' => saw_digit = true,
            b'.' if !saw_dot => saw_dot = true,
            _ => return false,
        }
    }
    saw_digit
}

/// Escapes XML text while preserving valid XML 1.0 whitespace (`\t`, `\n`, `\r`).
fn xml_text(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for c in s.chars() {
        match c {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\r' => out.push_str("&#xD;"),
            '\n' | '\t' => out.push(c),
            c if (c as u32) < 0x20 || c == '\u{FFFE}' || c == '\u{FFFF}' => {}
            c => out.push(c),
        }
    }
    out
}

fn sanitize_sheet_name(name: &str, used: &mut Vec<String>) -> String {
    let mut cleaned: String = name
        .chars()
        .filter(|c| !"[]:*?/\\".contains(*c) && !c.is_control())
        .collect();
    cleaned = cleaned.trim().trim_matches('\'').chars().take(31).collect();
    if cleaned.is_empty() {
        cleaned = "Sheet".into();
    }
    let mut candidate = cleaned.clone();
    let mut suffix = 2usize;
    while used.iter().any(|u| u.eq_ignore_ascii_case(&candidate)) {
        let tag = format!(" {suffix}");
        let base_max = 31usize.saturating_sub(tag.len());
        let base: String = cleaned.chars().take(base_max).collect();
        candidate = format!("{base}{tag}");
        suffix += 1;
    }
    used.push(candidate.clone());
    candidate
}

fn build_xlsx_workbook(sheets: &[(&str, Vec<Vec<String>>)]) -> Result<Vec<u8>> {
    let ns = "xmlns=\"http://schemas.openxmlformats.org/spreadsheetml/2006/main\"";
    let mut used_names: Vec<String> = Vec::with_capacity(sheets.len());
    let mut sheet_names: Vec<String> = Vec::with_capacity(sheets.len());
    let mut sheet_parts: Vec<Vec<u8>> = Vec::with_capacity(sheets.len());

    for (raw_name, rows) in sheets {
        let name = sanitize_sheet_name(raw_name, &mut used_names);
        sheet_names.push(name);

        let col_count = rows.iter().map(Vec::len).max().unwrap_or(1).max(1);
        let mut widths = vec![10usize; col_count];
        let mut data = String::new();

        for (r_idx, row) in rows.iter().enumerate() {
            let row_num = r_idx + 1;
            data.push_str(&format!("<row r=\"{row_num}\">"));
            for (c_idx, cell) in row.iter().enumerate() {
                let safe = safe_spreadsheet_text(cell);
                let line_max = safe.lines().map(|l| l.chars().count()).max().unwrap_or(0);
                if c_idx < widths.len() {
                    widths[c_idx] = widths[c_idx].max(line_max);
                }
                let at = format!("{}{}", xlsx_col(c_idx), row_num);
                // Style 1 = bold text header, Style 2 = wrapped text, Style 0 = plain text (all numFmtId=49).
                let style = if r_idx == 0 {
                    1
                } else if safe.contains('\n') || line_max > 60 {
                    2
                } else {
                    0
                };
                data.push_str(&format!(
                    "<c r=\"{at}\" s=\"{style}\" t=\"inlineStr\"><is><t xml:space=\"preserve\">{}</t></is></c>",
                    xml_text(&safe)
                ));
            }
            data.push_str("</row>");
        }

        let cols_xml: String = widths
            .iter()
            .enumerate()
            .map(|(i, w)| {
                format!(
                    "<col min=\"{0}\" max=\"{0}\" width=\"{1}\" customWidth=\"1\"/>",
                    i + 1,
                    (*w).clamp(10, 60) + 2
                )
            })
            .collect();
        let xml = format!("{HEAD}<worksheet {ns}><cols>{cols_xml}</cols><sheetData>{data}</sheetData></worksheet>");
        sheet_parts.push(xml.into_bytes());
    }

    // All styles use numFmtId="49" (Text '@') so spreadsheet apps preserve leading zeros and long IDs.
    let styles_xml = format!(
        "{HEAD}<styleSheet {ns}>\
         <fonts count=\"2\">\
           <font><sz val=\"11\"/><name val=\"Calibri\"/></font>\
           <font><b/><sz val=\"11\"/><name val=\"Calibri\"/></font>\
         </fonts>\
         <fills count=\"2\">\
           <fill><patternFill patternType=\"none\"/></fill>\
           <fill><patternFill patternType=\"gray125\"/></fill>\
         </fills>\
         <borders count=\"1\"><border><left/><right/><top/><bottom/><diagonal/></border></borders>\
         <cellStyleXfs count=\"1\"><xf numFmtId=\"0\" fontId=\"0\" fillId=\"0\" borderId=\"0\"/></cellStyleXfs>\
         <cellXfs count=\"3\">\
           <xf numFmtId=\"49\" fontId=\"0\" fillId=\"0\" borderId=\"0\" xfId=\"0\" applyNumberFormat=\"1\" applyAlignment=\"1\"><alignment vertical=\"top\"/></xf>\
           <xf numFmtId=\"49\" fontId=\"1\" fillId=\"0\" borderId=\"0\" xfId=\"0\" applyNumberFormat=\"1\" applyFont=\"1\" applyAlignment=\"1\"><alignment vertical=\"top\"/></xf>\
           <xf numFmtId=\"49\" fontId=\"0\" fillId=\"0\" borderId=\"0\" xfId=\"0\" applyNumberFormat=\"1\" applyAlignment=\"1\"><alignment vertical=\"top\" wrapText=\"1\"/></xf>\
         </cellXfs>\
         <cellStyles count=\"1\"><cellStyle name=\"Normal\" xfId=\"0\" builtinId=\"0\"/></cellStyles>\
         </styleSheet>"
    );

    let sheet_list: String = sheet_names
        .iter()
        .enumerate()
        .map(|(i, n)| format!("<sheet name=\"{}\" sheetId=\"{1}\" r:id=\"r{1}\"/>", xml_text(n), i + 1))
        .collect();
    let workbook_xml = format!("{HEAD}<workbook {ns} xmlns:r=\"{REL}\"><sheets>{sheet_list}</sheets></workbook>");

    let rel_entries: Vec<(String, String)> = (1..=sheet_names.len())
        .map(|i| (format!("r{i}"), format!("worksheets/sheet{i}.xml")))
        .collect();
    let mut wb_rels: Vec<(&str, &str, &str)> = rel_entries
        .iter()
        .map(|(id, target)| (id.as_str(), "worksheet", target.as_str()))
        .collect();
    wb_rels.push(("st", "styles", "styles.xml"));

    let mut overrides = vec![
        ("/xl/workbook.xml".to_owned(), "spreadsheetml.sheet.main"),
        ("/xl/styles.xml".to_owned(), "spreadsheetml.styles"),
    ];
    overrides
        .extend((1..=sheet_names.len()).map(|i| (format!("/xl/worksheets/sheet{i}.xml"), "spreadsheetml.worksheet")));

    let mut all_parts = vec![
        ("[Content_Types].xml".to_owned(), types(&overrides).into_bytes()),
        (
            "_rels/.rels".to_owned(),
            rels(&[("d1", "officeDocument", "xl/workbook.xml")]).into_bytes(),
        ),
        ("xl/workbook.xml".to_owned(), workbook_xml.into_bytes()),
        ("xl/styles.xml".to_owned(), styles_xml.into_bytes()),
        ("xl/_rels/workbook.xml.rels".to_owned(), rels(&wb_rels).into_bytes()),
    ];
    all_parts.extend(
        sheet_parts
            .into_iter()
            .enumerate()
            .map(|(i, bytes)| (format!("xl/worksheets/sheet{}.xml", i + 1), bytes)),
    );
    package(&all_parts)
}

/// Exports a single `DataTable` to a lossless, neutral XLSX workbook.
pub fn export_table_xlsx(table: &DataTable) -> Result<Vec<u8>> {
    let mut rows = Vec::with_capacity(table.rows.len() + 1);
    if !table.headers.is_empty() {
        rows.push(table.headers.clone());
    }
    for r in &table.rows {
        rows.push(r.cells.clone());
    }
    let name = table.sheet_name.as_deref().unwrap_or("Sheet1");
    build_xlsx_workbook(&[(name, rows)])
}

/// Exports a single `DataTable` to RFC-4180 CSV with formula-injection protection.
pub fn export_table_csv(table: &DataTable) -> String {
    let mut out = String::new();
    if !table.headers.is_empty() {
        write_csv_row(&mut out, &table.headers);
    }
    for row in &table.rows {
        write_csv_row(&mut out, &row.cells);
    }
    out
}

/// Exports a multi-sheet reconciliation workbook with neutral metadata and formula protection.
pub fn export_xlsx(report: &ReconcileReport) -> Result<Vec<u8>> {
    let summary_rows = build_summary_sheet(report);
    let exceptions_rows = build_entries_sheet(report.entries.iter().filter(|e| e.status != MatchStatus::Matched));
    let matched_rows = build_entries_sheet(report.entries.iter().filter(|e| e.status == MatchStatus::Matched));
    let changed_rows = build_entries_sheet(report.entries.iter().filter(|e| e.status == MatchStatus::Changed));
    let left_only_rows = build_entries_sheet(report.entries.iter().filter(|e| e.status == MatchStatus::LeftOnly));
    let right_only_rows = build_entries_sheet(report.entries.iter().filter(|e| e.status == MatchStatus::RightOnly));
    let ambiguous_rows = build_entries_sheet(report.entries.iter().filter(|e| e.status == MatchStatus::Ambiguous));
    let invalid_rows = build_entries_sheet(report.entries.iter().filter(|e| e.status == MatchStatus::Invalid));
    let mappings_rows = build_mappings_sheet(report);
    let decisions_rows = build_decisions_sheet(report);

    build_xlsx_workbook(&[
        ("Summary", summary_rows),
        ("Exceptions", exceptions_rows),
        ("Matched", matched_rows),
        ("Changed", changed_rows),
        ("LeftOnly", left_only_rows),
        ("RightOnly", right_only_rows),
        ("Ambiguous", ambiguous_rows),
        ("Invalid", invalid_rows),
        ("Mappings", mappings_rows),
        ("Decisions", decisions_rows),
    ])
}

/// Exports all non-matched reconciliation entries as RFC-4180 CSV with formula-injection protection.
pub fn export_csv_exceptions(report: &ReconcileReport) -> String {
    let rows = build_entries_sheet(report.entries.iter().filter(|e| e.status != MatchStatus::Matched));
    let mut out = String::new();
    for row in &rows {
        write_csv_row(&mut out, row);
    }
    out
}

/// Exports the reconciliation report as structured JSON with explicit mappings, decisions and totals.
pub fn export_json(report: &ReconcileReport) -> Result<String> {
    let decisions: Vec<_> = report.entries.iter().filter_map(|e| e.decision.as_ref()).collect();
    let payload = serde_json::json!({
        "version": report.version,
        "leftSource": report.left_source,
        "rightSource": report.right_source,
        "options": report.options,
        "decisions": decisions,
        "totals": report.summary.currency_totals,
        "summary": report.summary,
        "entries": report.entries,
        "warnings": report.warnings,
    });
    serde_json::to_string_pretty(&payload).map_err(|_| FfError::damaged("could not serialize reconciliation report"))
}

fn write_csv_row(out: &mut String, cells: &[String]) {
    for (idx, cell) in cells.iter().enumerate() {
        if idx > 0 {
            out.push(',');
        }
        let safe = safe_spreadsheet_text(cell);
        if safe.contains([',', '"', '\n', '\r']) {
            out.push('"');
            for ch in safe.chars() {
                if ch == '"' {
                    out.push_str("\"\"");
                } else {
                    out.push(ch);
                }
            }
            out.push('"');
        } else {
            out.push_str(&safe);
        }
    }
    out.push_str("\r\n");
}

fn build_summary_sheet(report: &ReconcileReport) -> Vec<Vec<String>> {
    let s = &report.summary;
    let mut rows = vec![
        vec!["Metric".into(), "Value".into()],
        vec!["Left source".into(), report.left_source.clone()],
        vec!["Right source".into(), report.right_source.clone()],
        vec!["Left total rows".into(), s.left_total_rows.to_string()],
        vec!["Right total rows".into(), s.right_total_rows.to_string()],
        vec!["Left accounted rows".into(), s.left_accounted_rows.to_string()],
        vec!["Right accounted rows".into(), s.right_accounted_rows.to_string()],
        vec!["Matched".into(), s.matched.to_string()],
        vec!["Changed".into(), s.changed.to_string()],
        vec!["Left only".into(), s.left_only.to_string()],
        vec!["Right only".into(), s.right_only.to_string()],
        vec!["Ambiguous groups".into(), s.ambiguous_groups.to_string()],
        vec!["Ambiguous left rows".into(), s.ambiguous_left_rows.to_string()],
        vec!["Ambiguous right rows".into(), s.ambiguous_right_rows.to_string()],
        vec!["Invalid left rows".into(), s.invalid_left_rows.to_string()],
        vec!["Invalid right rows".into(), s.invalid_right_rows.to_string()],
    ];

    if !s.currency_totals.is_empty() {
        rows.push(vec![]);
        rows.push(vec![
            "Currency".into(),
            "Left total".into(),
            "Right total".into(),
            "Difference".into(),
            "Matched total".into(),
            "Changed left total".into(),
            "Changed right total".into(),
        ]);
        for t in &s.currency_totals {
            rows.push(vec![
                t.currency.clone(),
                t.left_total.clone(),
                t.right_total.clone(),
                t.difference.clone(),
                t.matched_total.clone(),
                t.changed_left_total.clone(),
                t.changed_right_total.clone(),
            ]);
        }
    }
    if !report.warnings.is_empty() {
        rows.push(vec![]);
        rows.extend(report.warnings.iter().map(|w| vec!["Note".into(), w.detail.clone()]));
    }
    rows
}

fn build_entries_sheet<'a>(entries: impl Iterator<Item = &'a ReconcileEntry>) -> Vec<Vec<String>> {
    let mut rows = vec![vec![
        "Entry ID".into(),
        "Status".into(),
        "Key".into(),
        "Left Rows".into(),
        "Right Rows".into(),
        "Currency".into(),
        "Left Amount".into(),
        "Right Amount".into(),
        "Reason".into(),
        "Diffs".into(),
        "Decision".into(),
        "Note".into(),
        "Left Values".into(),
        "Right Values".into(),
    ]];

    for e in entries {
        let left_rows = e
            .left_rows
            .iter()
            .map(|r| r.source_row.to_string())
            .collect::<Vec<_>>()
            .join(", ");
        let right_rows = e
            .right_rows
            .iter()
            .map(|r| r.source_row.to_string())
            .collect::<Vec<_>>()
            .join(", ");
        let diffs = e
            .diffs
            .iter()
            .map(|d| {
                let delta = d.delta.as_deref().map(|v| format!(" (delta {v})")).unwrap_or_default();
                format!(
                    "{}/{}: {} -> {}{} [{}]",
                    d.left_column, d.right_column, d.left_value, d.right_value, delta, d.reason
                )
            })
            .collect::<Vec<_>>()
            .join("; ");
        let (decision_label, note) = match &e.decision {
            Some(d) => (format_action(&d.action), d.note.clone()),
            None => (String::new(), String::new()),
        };

        rows.push(vec![
            e.id.clone(),
            status_label(e.status).into(),
            e.key_values.join(" | "),
            left_rows,
            right_rows,
            e.currency.clone().unwrap_or_default(),
            e.left_amount.clone().unwrap_or_default(),
            e.right_amount.clone().unwrap_or_default(),
            e.reason.clone(),
            diffs,
            decision_label,
            note,
            format_row_maps(&e.left_values),
            format_row_maps(&e.right_values),
        ]);
    }
    rows
}

fn build_mappings_sheet(report: &ReconcileReport) -> Vec<Vec<String>> {
    let o = &report.options;
    let mut rows = vec![vec![
        "Left Column".into(),
        "Right Column".into(),
        "Key".into(),
        "Amount".into(),
        "Date".into(),
        "Currency".into(),
        "Phone".into(),
    ]];
    for m in &o.mappings {
        rows.push(vec![
            m.left.clone(),
            m.right.clone(),
            m.is_key.to_string(),
            m.is_amount.to_string(),
            m.is_date.to_string(),
            m.is_currency.to_string(),
            m.is_phone.to_string(),
        ]);
    }
    rows.push(vec![]);
    rows.push(vec!["Option".into(), "Value".into()]);
    rows.push(vec!["trim".into(), o.trim.to_string()]);
    rows.push(vec!["ignore_case".into(), o.ignore_case.to_string()]);
    rows.push(vec!["normalize_phone".into(), o.normalize_phone.to_string()]);
    rows.push(vec![
        "default_country_code".into(),
        o.default_country_code.clone().unwrap_or_default(),
    ]);
    rows.push(vec![
        "date_window_days".into(),
        o.date_window_days.map(|d| d.to_string()).unwrap_or_default(),
    ]);
    rows.push(vec![
        "amount_tolerance".into(),
        o.amount_tolerance.clone().unwrap_or_default(),
    ]);
    rows.push(vec![
        "default_currency".into(),
        o.default_currency.clone().unwrap_or_default(),
    ]);
    rows.push(vec![
        "require_matching_currency".into(),
        o.require_matching_currency.to_string(),
    ]);
    rows
}

fn build_decisions_sheet(report: &ReconcileReport) -> Vec<Vec<String>> {
    let mut rows = vec![vec![
        "Entry ID".into(),
        "Status".into(),
        "Key".into(),
        "Action".into(),
        "Note".into(),
    ]];
    for e in &report.entries {
        if let Some(d) = &e.decision {
            rows.push(vec![
                e.id.clone(),
                status_label(e.status).into(),
                e.key_values.join(" | "),
                format_action(&d.action),
                d.note.clone(),
            ]);
        }
    }
    rows
}

fn status_label(status: MatchStatus) -> &'static str {
    match status {
        MatchStatus::Matched => "matched",
        MatchStatus::Changed => "changed",
        MatchStatus::LeftOnly => "left-only",
        MatchStatus::RightOnly => "right-only",
        MatchStatus::Ambiguous => "ambiguous",
        MatchStatus::Invalid => "invalid",
    }
}

fn format_action(action: &DecisionAction) -> String {
    match action {
        DecisionAction::AcceptLeft => "accept-left".into(),
        DecisionAction::AcceptRight => "accept-right".into(),
        DecisionAction::MarkMatched => "mark-matched".into(),
        DecisionAction::PairRows {
            left_source_row,
            right_source_row,
        } => format!("pair-rows({left_source_row},{right_source_row})"),
        DecisionAction::Ignore => "ignore".into(),
    }
}

fn format_row_maps(maps: &[BTreeMap<String, String>]) -> String {
    maps.iter()
        .map(|m| m.iter().map(|(k, v)| format!("{k}={v}")).collect::<Vec<_>>().join(", "))
        .collect::<Vec<_>>()
        .join(" || ")
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::data::import::import_bytes;
    use crate::data::reconcile::reconcile;
    use ff_core::{ColumnMapping, DataImportOptions, ReconcileOptions};
    use std::io::Read;

    fn import_csv(csv: &str, name: &str) -> DataTable {
        import_bytes(
            csv.as_bytes(),
            name,
            &DataImportOptions {
                has_header: true,
                ..Default::default()
            },
        )
        .unwrap()
    }

    #[test]
    fn formula_injection_protection_neutralizes_triggers_but_keeps_negative_numbers() {
        assert_eq!(safe_spreadsheet_text("=1+1"), "'=1+1");
        assert_eq!(safe_spreadsheet_text("@SUM(A1)"), "'@SUM(A1)");
        assert_eq!(safe_spreadsheet_text("+cmd|' /C calc'!A0"), "'+cmd|' /C calc'!A0");
        assert_eq!(safe_spreadsheet_text("-1+1"), "'-1+1");
        assert_eq!(safe_spreadsheet_text("\t=1+1"), "'\t=1+1");
        assert_eq!(safe_spreadsheet_text("\r=1+1"), "'\r=1+1");
        assert_eq!(safe_spreadsheet_text("-10.00"), "-10.00");
        assert_eq!(safe_spreadsheet_text("-0.05"), "-0.05");
        assert_eq!(safe_spreadsheet_text("00123"), "00123");
    }

    #[test]
    fn d04_multisheet_xlsx_reopens_cleanly_with_no_branding_or_formula_nodes() {
        let left = import_csv(
            "id,amount,note\n001,10.00,=1+1\n002,20.00,@SUM(A1)\n003,30.00,-10.00\n004,40.00,dup1\n004,41.00,dup2\n",
            "left.csv",
        );
        let right = import_csv(
            "id,amount,note\n001,10.00,=1+1\n002,20.01,@SUM(A1)\n005,50.00,only_right\n004,40.00,dup_r\n",
            "right.csv",
        );
        let opts = ReconcileOptions {
            version: 1,
            mappings: vec![
                ColumnMapping {
                    left: "id".into(),
                    right: "id".into(),
                    is_key: true,
                    is_amount: false,
                    is_date: false,
                    is_currency: false,
                    is_phone: false,
                },
                ColumnMapping {
                    left: "amount".into(),
                    right: "amount".into(),
                    is_key: false,
                    is_amount: true,
                    is_date: false,
                    is_currency: false,
                    is_phone: false,
                },
                ColumnMapping {
                    left: "note".into(),
                    right: "note".into(),
                    is_key: false,
                    is_amount: false,
                    is_date: false,
                    is_currency: false,
                    is_phone: false,
                },
            ],
            default_currency: Some("USD".into()),
            ..Default::default()
        };
        let report = reconcile(&left, &right, &opts).unwrap();
        let xlsx_bytes = export_xlsx(&report).unwrap();

        // Independently verify every XML part has no branding and no <f> formula nodes.
        let mut zip = zip::ZipArchive::new(std::io::Cursor::new(&xlsx_bytes)).unwrap();
        for i in 0..zip.len() {
            let mut f = zip.by_index(i).unwrap();
            let mut xml = String::new();
            f.read_to_string(&mut xml).unwrap();
            assert!(!xml.to_ascii_lowercase().contains("quirehut"));
            assert!(!xml.contains("<f>") && !xml.contains("<f "));
        }

        // Reopen multi-sheet XLSX via import_bytes and verify sheets and contents.
        let summary_sheet = import_bytes(
            &xlsx_bytes,
            "report.xlsx",
            &DataImportOptions {
                has_header: true,
                sheet: Some("Summary".into()),
                ..Default::default()
            },
        )
        .unwrap();
        assert_eq!(
            summary_sheet.available_sheets,
            vec![
                "Summary",
                "Exceptions",
                "Matched",
                "Changed",
                "LeftOnly",
                "RightOnly",
                "Ambiguous",
                "Invalid",
                "Mappings",
                "Decisions"
            ]
        );
        assert!(summary_sheet
            .rows
            .iter()
            .any(|r| r.cells.first().map(String::as_str) == Some("Matched")
                && r.cells.get(1).map(String::as_str) == Some("1")));

        let exceptions_sheet = import_bytes(
            &xlsx_bytes,
            "report.xlsx",
            &DataImportOptions {
                has_header: true,
                sheet: Some("Exceptions".into()),
                ..Default::default()
            },
        )
        .unwrap();
        // 4 exception entries: 002 (changed), 003 (left-only), 004 (ambiguous), 005 (right-only).
        assert_eq!(exceptions_sheet.rows.len(), 4);

        // Verify CSV exceptions and table CSV formula injection protection, plus JSON export.
        let csv_exc = export_csv_exceptions(&report);
        assert!(csv_exc.contains("changed"));
        assert!(csv_exc.contains("ambiguous"));

        let table_csv = export_table_csv(&left);
        assert!(table_csv.contains("'=1+1"));
        assert!(table_csv.contains("'@SUM(A1)"));
        assert!(table_csv.contains(",-10.00\r\n"));

        let json_str = export_json(&report).unwrap();
        let parsed: serde_json::Value = serde_json::from_str(&json_str).unwrap();
        assert_eq!(parsed["version"], 1);
        assert_eq!(parsed["summary"]["matched"], 1);
        assert_eq!(parsed["totals"][0]["currency"], "USD");
    }
}
