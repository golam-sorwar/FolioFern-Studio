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
            let left_table: DataTable = if let Some(v) = params.get("leftTable").filter(|v| !v.is_null()) {
                serde_json::from_value(v.clone()).map_err(|e| FfError::invalid(format!("left table: {e}")))?
            } else {
                let left_in = inputs
                    .first()
                    .ok_or_else(|| FfError::invalid("choose a left dataset"))?;
                let left_opts: DataImportOptions = parse_opt(params, "leftOptions")?;
                data::import_bytes(&pipeline::read(left_in)?, &left_in.name, &left_opts)?
            };
            let right_table: DataTable = if let Some(v) = params.get("rightTable").filter(|v| !v.is_null()) {
                serde_json::from_value(v.clone()).map_err(|e| FfError::invalid(format!("right table: {e}")))?
            } else {
                let right_in = inputs
                    .get(1)
                    .ok_or_else(|| FfError::invalid("choose a right dataset"))?;
                let right_opts: DataImportOptions = parse_opt(params, "rightOptions")?;
                data::import_bytes(&pipeline::read(right_in)?, &right_in.name, &right_opts)?
            };
            let report = data::reconcile(&left_table, &right_table, &options)?;
            serde_json::to_value(report).map_err(|_| FfError::invalid("reconcile report"))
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
            Ok(val)
        }
        "data.saveProfile" => {
            let dest = out.ok_or_else(|| FfError::invalid("missing output staging path"))?;
            let profile = params
                .get("profile")
                .ok_or_else(|| FfError::invalid("missing profile data"))?;
            let bytes = serde_json::to_vec_pretty(profile).map_err(|_| FfError::invalid("profile"))?;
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
            let report: ReconcileReport = parse_param(params, "report")?;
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
            let steps: Vec<TransformStep> = match params.get("steps") {
                None | Some(Value::Null) => Vec::new(),
                Some(raw) => serde_json::from_value(raw.clone())
                    .map_err(|e| FfError::invalid(format!("transform steps: {e}")))?,
            };
            if steps.len() > 64 {
                return Err(FfError::invalid("too many transform steps"));
            }
            let opts: DataImportOptions = parse_opt(params, "options")?;
            let mut table: DataTable = if let Some(v) = params.get("table").filter(|v| !v.is_null()) {
                serde_json::from_value(v.clone()).map_err(|e| FfError::invalid(format!("table: {e}")))?
            } else {
                let input = inputs
                    .first()
                    .ok_or_else(|| FfError::invalid("choose a table to change"))?;
                data::import_bytes(&pipeline::read(input)?, &input.name, &opts)?
            };
            let right = if let Some(v) = params.get("rightTable").filter(|v| !v.is_null()) {
                Some(serde_json::from_value(v.clone()).map_err(|e| FfError::invalid(format!("right table: {e}")))?)
            } else if let Some(input) = inputs.get(1) {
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
        "devtools.save" => {
            let dest = out.ok_or_else(|| FfError::invalid("missing output staging path"))?;
            let content = params
                .get("content")
                .and_then(Value::as_str)
                .ok_or_else(|| FfError::invalid("nothing to save"))?;
            if content.len() > 8 << 20 {
                return Err(FfError::invalid("the text is too large to save"));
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
