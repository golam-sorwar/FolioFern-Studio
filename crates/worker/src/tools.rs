//! Sandboxed tool dispatch inside the worker process for Data Studio, structured comparisons,
//! templates, visual assets and developer tools.
use crate::pipeline;
use ff_convert::{data, diff};
use ff_core::{protocol::Input, *};
use serde_json::{json, Value};
use std::path::Path;

fn parse_param<T: serde::de::DeserializeOwned>(v: &Value, key: &str) -> Result<T> {
    let raw = v.get(key).cloned().unwrap_or(Value::Null);
    serde_json::from_value(raw).map_err(|e| FfError::invalid(format!("invalid {key}: {e}")))
}

fn parse_opt<T: serde::de::DeserializeOwned + Default>(v: &Value, key: &str) -> Result<T> {
    match v.get(key) {
        None | Some(Value::Null) => Ok(T::default()),
        Some(raw) => serde_json::from_value(raw.clone()).map_err(|e| FfError::invalid(format!("invalid {key}: {e}"))),
    }
}

fn transform_steps(params: &Value) -> Result<Vec<TransformStep>> {
    let steps: Vec<TransformStep> = parse_opt(params, "steps")?;
    if steps.len() > 64 {
        return Err(FfError::invalid("too many transform steps"));
    }
    Ok(steps)
}

// Only pass recognised steps to the preview. Mapping profiles from earlier versions
// have no steps and continue to load separately.
fn checked_profile(profile: Value) -> Result<Value> {
    if profile.get("steps").is_none() {
        return Ok(profile);
    }
    if profile["version"] != 1 || !profile["steps"].is_array() {
        return Err(FfError::invalid("choose a saved list of transform steps"));
    }
    Ok(json!({"version":1,"steps":transform_steps(&profile)?}))
}

pub fn run(kind: &str, inputs: &[Input], params: &Value, out: Option<&Path>) -> Result<Value> {
    match kind {
        "data.import" => {
            let input = inputs
                .first()
                .ok_or_else(|| FfError::invalid("choose a data file to open"))?;
            let bytes = pipeline::read(input)?;
            let opts: DataImportOptions = parse_opt(params, "options")?;
            let table = data::import_bytes(&bytes, &input.name, &opts)?;
            serde_json::to_value(table).map_err(|_| FfError::invalid("data table"))
        }
        "data.reconcile" => {
            let options: ReconcileOptions = parse_param(params, "options")?;
            // Only a side without a table of its own has a file, in left, right order.
            let mut files = inputs.iter();
            let left_table: DataTable = if let Some(v) = params.get("leftTable").filter(|v| !v.is_null()) {
                serde_json::from_value(v.clone()).map_err(|e| FfError::invalid(format!("left table: {e}")))?
            } else {
                let left_in = files.next().ok_or_else(|| FfError::invalid("choose a left dataset"))?;
                let left_opts: DataImportOptions = parse_opt(params, "leftOptions")?;
                data::import_bytes(&pipeline::read(left_in)?, &left_in.name, &left_opts)?
            };
            let right_table: DataTable = if let Some(v) = params.get("rightTable").filter(|v| !v.is_null()) {
                serde_json::from_value(v.clone()).map_err(|e| FfError::invalid(format!("right table: {e}")))?
            } else {
                let right_in = files.next().ok_or_else(|| FfError::invalid("choose a right dataset"))?;
                let right_opts: DataImportOptions = parse_opt(params, "rightOptions")?;
                data::import_bytes(&pipeline::read(right_in)?, &right_in.name, &right_opts)?
            };
            let limit = protocol::JSON_LIMIT as usize - br#"{"tool":}"#.len();
            let report = data::reconcile::compare_for_worker(&left_table, &right_table, &options, limit)?;
            let groups = data::pair_repeated_keys(&left_table, &right_table, &report)?;
            drop((left_table, right_table));
            let adds_pairs = !groups.is_empty();
            let mut value = serde_json::to_value(report).map_err(|_| FfError::invalid("reconcile report"))?;
            // The page splits a group by these when a person accepts it, so the rules stay here.
            for (entry, pairs) in groups {
                value["entries"][entry]["pairs"] = pairs
                    .into_iter()
                    .map(|p| json!({ "left": p.left, "right": p.right, "diffs": p.diffs }))
                    .collect();
            }
            if adds_pairs {
                data::reconcile::check_message(&value, limit)?;
            }
            Ok(value)
        }
        "data.loadProfile" => {
            let input = inputs
                .first()
                .ok_or_else(|| FfError::invalid("choose a profile JSON file"))?;
            let bytes = pipeline::read(input)?;
            if bytes.len() > 4 << 20 {
                return Err(FfError::invalid("the profile file is too large"));
            }
            let val: Value =
                serde_json::from_slice(&bytes).map_err(|e| FfError::invalid(format!("invalid profile JSON: {e}")))?;
            checked_profile(val)
        }
        "data.saveProfile" => {
            let dest = out.ok_or_else(|| FfError::invalid("missing output staging path"))?;
            let profile = params
                .get("profile")
                .ok_or_else(|| FfError::invalid("missing profile data"))?;
            let bytes = serde_json::to_vec_pretty(&checked_profile(profile.clone())?)
                .map_err(|_| FfError::invalid("profile"))?;
            if bytes.len() > 4 << 20 {
                return Err(FfError::invalid("the profile is too large to reopen"));
            }
            std::fs::write(dest, &bytes)?;
            Ok(json!({ "bytes": bytes.len() }))
        }
        "data.export" => {
            let dest = out.ok_or_else(|| FfError::invalid("missing output staging path"))?;
            let format = params
                .get("format")
                .and_then(Value::as_str)
                .unwrap_or("xlsx")
                .to_ascii_lowercase();
            let mut report: ReconcileReport = parse_param(params, "report")?;
            data::settle(&mut report)?;
            let bytes = match format.as_str() {
                "xlsx" => data::export_xlsx(&report)?,
                "csv" => data::export_csv_exceptions(&report).into_bytes(),
                "json" => data::export_json(&report)?.into_bytes(),
                other => return Err(FfError::unsupported(format!("export format {other}"))),
            };
            std::fs::write(dest, &bytes)?;
            Ok(json!({ "bytes": bytes.len(), "format": format }))
        }
        "data.transform" => {
            let steps = transform_steps(params)?;
            let opts: DataImportOptions = parse_opt(params, "options")?;
            let mut files = inputs.iter();
            let mut table: DataTable = if let Some(v) = params.get("table").filter(|v| !v.is_null()) {
                serde_json::from_value(v.clone()).map_err(|e| FfError::invalid(format!("table: {e}")))?
            } else {
                let input = files
                    .next()
                    .ok_or_else(|| FfError::invalid("choose a table to change"))?;
                data::import_bytes(&pipeline::read(input)?, &input.name, &opts)?
            };
            let right = if let Some(v) = params.get("rightTable").filter(|v| !v.is_null()) {
                Some(serde_json::from_value(v.clone()).map_err(|e| FfError::invalid(format!("right table: {e}")))?)
            } else if let Some(input) = files.next() {
                Some(data::import_bytes(&pipeline::read(input)?, &input.name, &opts)?)
            } else {
                None
            };
            for step in &steps {
                table = data::apply_transform(&table, step, right.as_ref())?;
            }
            serde_json::to_value(table).map_err(|_| FfError::invalid("transformed table"))
        }
        "data.paste" => {
            let text = params.get("text").and_then(Value::as_str).unwrap_or("");
            if text.trim().is_empty() {
                return Err(FfError::invalid("paste a table first"));
            }
            let table = data::import_clipboard_cells(text)?;
            serde_json::to_value(table).map_err(|_| FfError::invalid("data table"))
        }
        "devtools.logPage" => {
            let input = inputs.first().ok_or_else(|| FfError::invalid("Choose a log file."))?;
            crate::text_files::page(&input.path, params)
        }
        "devtools.open" if params.get("encoding").is_some() => {
            let input = inputs.first().ok_or_else(|| FfError::invalid("Choose a text file."))?;
            crate::text_files::open(&input.path, params)
        }
        "devtools.open" => {
            use std::io::Read;
            let file = inputs.first().ok_or_else(|| FfError::invalid("Choose a text file."))?;
            let mut text = String::new();
            std::fs::File::open(&file.path)?
                .take((2 << 20) + 1)
                .read_to_string(&mut text)
                .map_err(|_| FfError::invalid("Choose a UTF-8 text file up to 2 MiB."))?;
            if text.len() > 2 << 20 || text.contains('\0') {
                return Err(FfError::invalid("Choose a UTF-8 text file up to 2 MiB."));
            }
            Ok(json!({"text": text.strip_prefix('\u{feff}').unwrap_or(&text)}))
        }
        "devtools.convert" => {
            use ff_convert::devtools::{
                structured::{convert_structured, StructuredFormat},
                studio,
            };
            let text = params["text"]
                .as_str()
                .filter(|s| s.len() <= 2 << 20)
                .ok_or_else(|| FfError::invalid("Choose up to 2 MiB of text."))?;
            let from = parse_param(params, "from")?;
            let to = parse_param(params, "to")?;
            let result = match (from, to) {
                (StructuredFormat::Xml, StructuredFormat::Json) => {
                    json!({"output":studio::xml_to_json(text)?,"warnings":[]})
                }
                (StructuredFormat::Json, StructuredFormat::Xml) => {
                    json!({"output":studio::json_to_xml(text,params["root"].as_str().unwrap_or("root"))?,"warnings":[]})
                }
                _ => serde_json::to_value(convert_structured(text, from, to)?)
                    .map_err(|_| FfError::invalid("Conversion failed."))?,
            };
            Ok(result)
        }
        "devtools.har" => {
            let input = inputs.first().ok_or_else(|| FfError::invalid("choose a HAR file"))?;
            let report = ff_convert::devtools::http_jwt::inspect_har(&pipeline::read(input)?, &Default::default())?;
            serde_json::to_value(report).map_err(|_| FfError::invalid("could not prepare the HAR report"))
        }
        "devtools.decode" => {
            let input = inputs.first().ok_or_else(|| FfError::invalid("choose a code image"))?;
            crate::codes::inspect(&input.path)
        }
        "devtools.sheet" => {
            let dest = out.ok_or_else(|| FfError::invalid("Choose a PDF destination."))?;
            let sheet: ff_convert::devtools::labels::Sheet = serde_json::from_value(params.clone())
                .map_err(|_| FfError::invalid("Check the sheet options and rows."))?;
            let (pdf, pages, labels) = sheet.render()?;
            std::fs::write(dest, &pdf)?;
            let saved = std::fs::read(dest)?;
            if saved != pdf || ff_pdf::Doc::open(&saved, None)?.page_ids().len() != pages {
                return Err(FfError::damaged("The saved sheet could not be verified."));
            }
            Ok(json!({"pages":pages,"labels":labels}))
        }
        "devtools.code" => crate::codes::run(params, out),
        "devtools.save" => {
            let dest = out.ok_or_else(|| FfError::invalid("missing output staging path"))?;
            let content = params
                .get("content")
                .and_then(Value::as_str)
                .ok_or_else(|| FfError::invalid("nothing to save"))?;
            if content.len() > 8 << 20 {
                return Err(FfError::invalid("the text is too large to save"));
            }
            if params.get("encoding").is_some() {
                return crate::text_files::save(dest, content, params);
            }
            std::fs::write(dest, content.as_bytes())?;
            Ok(json!({ "bytes": content.len() }))
        }
        "compare.files" => {
            let left = inputs
                .first()
                .ok_or_else(|| FfError::invalid("choose a left file to compare"))?;
            let right = inputs
                .get(1)
                .ok_or_else(|| FfError::invalid("choose a right file to compare"))?;
            let lb = pipeline::read(left)?;
            let rb = pipeline::read(right)?;
            let mode = params
                .get("mode")
                .and_then(Value::as_str)
                .map(str::to_ascii_lowercase)
                .unwrap_or_else(|| detect_compare_mode(&left.name, &right.name));
            let mut report = match mode.as_str() {
                "json" => diff::diff_json(&lb, &rb, &left.name, &right.name)?,
                "xlsx" => diff::diff_xlsx(&lb, &rb, &left.name, &right.name)?,
                "docx" => diff::diff_docx(&lb, &rb, &left.name, &right.name)?,
                _ => {
                    let opts: TextDiffOptions = parse_opt(params, "options")?;
                    diff::diff_text(&lb, &rb, &left.name, &right.name, &opts)?
                }
            };
            if let Some(prof_val) = params.get("profile").filter(|v| !v.is_null()) {
                let profile: diff::CompareProfile = serde_json::from_value(prof_val.clone())
                    .map_err(|e| FfError::invalid(format!("compare profile: {e}")))?;
                diff::apply_profile(&mut report, &profile);
            }
            if let Some(dest) = out {
                let fmt = params
                    .get("reportFormat")
                    .and_then(Value::as_str)
                    .unwrap_or("json")
                    .to_ascii_lowercase();
                let bytes = match fmt.as_str() {
                    "md" | "markdown" => diff::render_markdown_report(&report).into_bytes(),
                    "html" => diff::render_html_report(&report).into_bytes(),
                    _ => serde_json::to_vec_pretty(&report).map_err(|_| FfError::invalid("report"))?,
                };
                std::fs::write(dest, bytes)?;
            }
            serde_json::to_value(report).map_err(|_| FfError::invalid("diff report"))
        }
        other => Err(FfError::unsupported(format!("tool {other}"))),
    }
}

fn detect_compare_mode(left_name: &str, right_name: &str) -> String {
    let ext = |n: &str| {
        n.rsplit_once('.')
            .map(|(_, e)| e.to_ascii_lowercase())
            .unwrap_or_default()
    };
    match (ext(left_name).as_str(), ext(right_name).as_str()) {
        ("json", "json") => "json".into(),
        ("xlsx", "xlsx") => "xlsx".into(),
        ("docx", "docx") => "docx".into(),
        _ => "text".into(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;

    const LEFT: &str = "id,amount,date,ref\n\
        000123,10.00,2025-01-31,0042\n\
        000124,\"2,300.00\",2025-02-01,B\n\
        12345678901234567890,0.000001,2025-03-01,C\n\
        DUP,5.00,2025-04-01,D\n\
        DUP,5.00,2025-04-01,D\n\
        TWO,1.00,2025-04-02,E\n\
        TWO,2.00,2025-04-02,E\n\
        IGN,7.00,2025-04-03,F\n\
        IGN,8.00,2025-04-03,F\n\
        ONLY,(40.00),2025-04-04,G\n";
    const RIGHT: &str = "id,amount,date,ref\n\
        000123,10.00,2025-01-31,0042\n\
        000124,$2300,2025-02-01,B\n\
        12345678901234567890,0.000002,2025-03-01,C\n\
        DUP,5.00,2025-04-01,D\n\
        TWO,3.00,2025-04-02,E\n\
        TWO,1.00,2025-04-02,E\n\
        IGN,7.00,2025-04-03,F\n\
        IGN,9.00,2025-04-03,F\n\
        NEW,$250,2025-04-05,H\n";

    /// The page's tests read the same two files, so both halves are held to one set of rows.
    fn shared(name: &str) -> Value {
        let path = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("../../apps/desktop/tests/fixtures")
            .join(name);
        serde_json::from_slice(&std::fs::read(path).unwrap()).unwrap()
    }

    fn file(dir: &Path, name: &str, text: &str) -> Input {
        let path = dir.join(name);
        std::fs::write(&path, text).unwrap();
        Input {
            path,
            name: name.into(),
            ..Default::default()
        }
    }

    #[test]
    fn studio_reads_bounded_utf8_and_never_changes_the_input() {
        let dir = tempfile::tempdir().unwrap();
        let original = "\u{feff}{\"id\":9007199254740993}";
        let source = file(dir.path(), "sample.json", original);
        let opened = run("devtools.open", std::slice::from_ref(&source), &Value::Null, None).unwrap();
        assert_eq!(opened["text"], &original[3..]);
        let result = run(
            "devtools.convert",
            &[],
            &json!({"from":"json","to":"xml","root":"invoice","text":opened["text"]}),
            None,
        )
        .unwrap();
        assert!(result["output"].as_str().unwrap().contains("9007199254740993"));
        assert_eq!(std::fs::read_to_string(&source.path).unwrap(), original);
        for bad in ["a\0b".into(), "x".repeat((2 << 20) + 1)] {
            let input = file(dir.path(), "bad.json", &bad);
            assert!(run("devtools.open", &[input], &Value::Null, None).is_err());
        }
        let invalid = file(dir.path(), "broken.txt", "x");
        std::fs::write(&invalid.path, [0xff, 0xff]).unwrap();
        assert!(run("devtools.open", &[invalid], &Value::Null, None).is_err());
    }

    #[test]
    fn studio_converts_simple_records_in_both_directions() {
        for kind in ["yaml", "toml", "xml"] {
            let output = run(
                "devtools.convert",
                &[],
                &json!({"from":"json","to":kind,"text":r#"{"id":42}"#}),
                None,
            )
            .unwrap();
            let back = run(
                "devtools.convert",
                &[],
                &json!({"from":kind,"to":"json","text":output["output"]}),
                None,
            )
            .unwrap();
            assert_eq!(
                serde_json::from_str::<Value>(back["output"].as_str().unwrap()).unwrap(),
                json!({"id":42})
            );
        }
    }

    fn options() -> Value {
        let map = |column: &str, key: bool, amount: bool, date: bool| {
            json!({ "left": column, "right": column, "isKey": key, "isAmount": amount, "isDate": date,
                "isCurrency": false, "isPhone": false })
        };
        json!({ "version": 1, "trim": false, "ignoreCase": false, "normalizePhone": false,
            "requireMatchingCurrency": false, "mappings": [
                map("id", true, false, false), map("amount", false, true, false),
                map("date", false, false, true), map("ref", false, false, false)] })
    }

    fn compared(dir: &Path) -> Value {
        let inputs = [file(dir, "left.csv", LEFT), file(dir, "right.csv", RIGHT)];
        run("data.reconcile", &inputs, &json!({ "options": options() }), None).unwrap()
    }

    #[test]
    fn a_repeated_key_comes_with_the_rows_that_belong_together() {
        let dir = tempfile::tempdir().unwrap();
        assert_eq!(compared(dir.path()), shared("data-review-compared.json"));
    }

    fn sheet(bytes: &[u8], name: &str) -> Vec<Vec<String>> {
        let options = DataImportOptions {
            sheet: Some(name.into()),
            has_header: false,
            ..Default::default()
        };
        let table = data::import_bytes(bytes, "report.xlsx", &options).unwrap();
        table.rows.into_iter().map(|r| r.cells).collect()
    }

    /// Source row numbers named in one column of some report rows, in order.
    fn source_rows(rows: &[&Vec<String>], column: usize) -> Vec<usize> {
        let mut all: Vec<usize> = rows
            .iter()
            .flat_map(|r| r.get(column).map(String::as_str).unwrap_or("").split(", "))
            .filter_map(|n| n.parse().ok())
            .collect();
        all.sort_unstable();
        all
    }

    #[test]
    fn every_saved_format_agrees_with_what_was_reviewed() {
        let dir = tempfile::tempdir().unwrap();
        let reviewed = shared("data-review-decided.json");
        let saved = |format: &str| {
            let out = dir.path().join(format!("report.{format}"));
            run(
                "data.export",
                &[],
                &json!({ "format": format, "report": reviewed }),
                Some(&out),
            )
            .unwrap();
            std::fs::read(out).unwrap()
        };
        let (csv, xlsx, json_bytes) = (saved("csv"), saved("xlsx"), saved("json"));

        let report: Value = serde_json::from_slice(&json_bytes).unwrap();
        for count in [
            "matched",
            "changed",
            "leftOnly",
            "rightOnly",
            "ambiguousGroups",
            "ambiguousLeftRows",
            "ambiguousRightRows",
            "leftAccountedRows",
            "rightAccountedRows",
        ] {
            assert_eq!(report["summary"][count], reviewed["summary"][count], "{count}");
        }
        let total = &report["summary"]["currencyTotals"][0];
        let shown = &reviewed["summary"]["currencyTotals"][0];
        for sum in [
            "currency",
            "leftTotal",
            "rightTotal",
            "difference",
            "matchedTotal",
            "changedLeftTotal",
            "changedRightTotal",
        ] {
            assert_eq!(total[sum], shown[sum], "{sum}");
        }
        assert_eq!(total["leftTotal"], "2298.000001");
        assert_eq!(total["rightTotal"], "2585.000002");
        // 10.00, 2300.00, one 5.00 pair and one 1.00 pair.
        assert_eq!(total["matchedTotal"], "2316.00");
        assert_eq!(total["changedLeftTotal"], "2.000001");

        let summary = sheet(&xlsx, "Summary");
        let value = |name: &str| {
            let row = summary.iter().find(|r| r[0] == name).unwrap();
            row[1].clone()
        };
        for (label, count) in [
            ("Matched", "matched"),
            ("Changed", "changed"),
            ("Left only", "leftOnly"),
            ("Right only", "rightOnly"),
            ("Ambiguous groups", "ambiguousGroups"),
            ("Left accounted rows", "leftAccountedRows"),
            ("Right accounted rows", "rightAccountedRows"),
        ] {
            assert_eq!(value(label), report["summary"][count].to_string(), "{label}");
        }
        let money = summary.iter().find(|r| r[0] == "UNSPECIFIED").unwrap();
        assert_eq!(money[1..4], ["2298.000001", "2585.000002", "287.000001"]);
        assert_eq!(money[4], "2316.00");
        assert!(summary.iter().any(|r| r[0] == "Note" && r[1].contains("2,300.00")));

        let as_written = DataImportOptions {
            has_header: false,
            ..Default::default()
        };
        let csv_rows = data::import_bytes(&csv, "exceptions.csv", &as_written).unwrap();
        let exceptions = sheet(&xlsx, "Exceptions");
        assert_eq!(csv_rows.rows.len(), exceptions.len());
        for (a, b) in csv_rows.rows.iter().zip(&exceptions) {
            assert_eq!(&a.cells, b);
        }
        let matched = sheet(&xlsx, "Matched");
        let every: Vec<&Vec<String>> = matched.iter().skip(1).chain(exceptions.iter().skip(1)).collect();
        assert_eq!(source_rows(&every, 3), (2..=11).collect::<Vec<_>>());
        assert_eq!(source_rows(&every, 4), (2..=10).collect::<Vec<_>>());
        let listed = report["entries"].as_array().unwrap();
        assert_eq!(listed.len(), every.len());
        for (status, count) in [("left-only", 2), ("right-only", 1), ("changed", 2), ("ambiguous", 1)] {
            assert_eq!(exceptions.iter().filter(|r| r[1] == status).count(), count, "{status}");
        }
        let ignored: Vec<_> = exceptions.iter().filter(|r| r[10] == "ignore").collect();
        assert_eq!(ignored.len(), 2, "ignored rows stay in the exceptions");

        let text = [
            String::from_utf8(csv).unwrap(),
            format!("{matched:?}{exceptions:?}"),
            String::from_utf8(json_bytes).unwrap(),
        ];
        for kept in ["12345678901234567890", "0.000001", "2025-03-01", "(40.00)"] {
            assert!(text.iter().all(|t| t.contains(kept)), "{kept}");
        }
        for kept in ["000123", "0042", "2,300.00"] {
            assert!(
                format!("{matched:?}").contains(kept) && text[2].contains(kept),
                "{kept}"
            );
        }
    }

    #[test]
    fn a_table_for_one_side_leaves_the_file_for_the_other() {
        let dir = tempfile::tempdir().unwrap();
        let table = run("data.paste", &[], &json!({ "text": "id\tamount\nA1\t10\n" }), None).unwrap();
        let right = [file(dir.path(), "right.csv", "id,amount\nA1,10\n")];
        let map = json!({ "version": 1, "trim": false, "ignoreCase": false, "normalizePhone": false,
            "requireMatchingCurrency": false, "mappings": [{ "left": "id", "right": "id", "isKey": true,
            "isAmount": false, "isDate": false, "isCurrency": false, "isPhone": false }] });
        let report = run(
            "data.reconcile",
            &right,
            &json!({ "options": map, "leftTable": table }),
            None,
        )
        .unwrap();
        assert_eq!(report["summary"]["matched"], 1);

        let joined = run(
            "data.transform",
            &right,
            &json!({ "table": table, "steps": [{ "op": "append" }] }),
            None,
        )
        .unwrap();
        assert_eq!(joined["rows"].as_array().unwrap().len(), 2);
    }

    #[test]
    fn a_saved_transform_recipe_reopens_without_table_rows() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("steps.json");
        let recipe = json!({"version":1,"steps":[{"op":"sort","column":"id","numeric":false,"descending":true}]});
        run("data.saveProfile", &[], &json!({"profile":recipe}), Some(&path)).unwrap();
        let on_disk: Value = serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
        assert_eq!(on_disk, recipe);
        let reopened = run(
            "data.loadProfile",
            &[Input {
                path,
                name: "steps.json".into(),
                ..Default::default()
            }],
            &json!({}),
            None,
        )
        .unwrap();
        assert_eq!(reopened, recipe);
        let damaged = file(dir.path(), "bad.json", r#"{"version":1,"steps":[{"op":"filter"}]}"#);
        assert!(run("data.loadProfile", &[damaged], &json!({}), None).is_err());
    }
}
