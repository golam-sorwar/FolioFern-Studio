//! Additional offline table importers for Data Studio: JSON, XML, HTML tables,
//! Markdown tables, clipboard TSV/CSV cells, and PDF/OCR extracted `FoundTable` values.
//! External XML entities, DTD expansion, and active HTML scripts/handlers are disabled.
use super::import::number_shared_headers;
use super::transform::infer_columns;
use ff_core::{DataImportOptions, DataRow, DataSourceKind, DataTable, FfError, FoundTable, Result, Warning};
use pulldown_cmark::{Event, Options, Parser, Tag, TagEnd};
use roxmltree::{Document, Node};
use serde_json::Value;
use std::collections::{HashMap, HashSet};

const MAX_INPUT_BYTES: usize = 256 << 20;
const MAX_COLUMNS: usize = 2_000;
const MAX_ROWS: usize = 1_000_000;
const MAX_CELLS: usize = 5_000_000;
const MAX_CELL_BYTES: usize = 10 << 20;

/// One imported row: the source line, its cells, and columns that still need a look.
type SourcedRow = (usize, Vec<String>, Vec<usize>);

// ---- JSON import ----

/// Imports a JSON array of records (or nested array addressed by `options.record_path`)
/// into a `DataTable`. Nested objects/arrays are stringified with an explicit warning.
pub fn import_json(bytes: &[u8], name: &str, options: &DataImportOptions) -> Result<DataTable> {
    if bytes.len() > MAX_INPUT_BYTES {
        return Err(FfError::invalid(
            "this JSON file is too large; split it into smaller files",
        ));
    }
    let (text, encoding) = decode_utf8_strict(bytes, "JSON")?;
    let root = json_records(text)?;
    let target = match options.record_path.as_deref().map(str::trim).filter(|p| !p.is_empty()) {
        Some(path) => navigate_json_path(&root, path)?,
        None => &root,
    };

    let mut warnings = Vec::new();
    let date_convention = options.date_convention.clone().unwrap_or_else(|| "ymd".to_owned());

    let records: Vec<&Value> = match target {
        Value::Array(items) => items.iter().collect(),
        Value::Object(_) => vec![target],
        _ => return Err(FfError::invalid("JSON target must be an array of records or an object")),
    };

    if records.is_empty() {
        return Ok(empty_table(
            name,
            DataSourceKind::Json,
            encoding,
            date_convention,
            warnings,
        ));
    }
    if records.len() > MAX_ROWS {
        return Err(FfError::invalid("this JSON file has too many records"));
    }

    // Handle arrays of arrays cleanly alongside arrays of objects.
    if records.iter().all(|v| matches!(v, Value::Array(_))) {
        return import_json_arrays(name, encoding, date_convention, &records, options, warnings);
    }

    let mut headers: Vec<String> = Vec::new();
    let mut header_pos: HashMap<String, usize> = HashMap::new();
    for item in &records {
        match item {
            Value::Object(map) => {
                for key in map.keys() {
                    if !header_pos.contains_key(key) {
                        if headers.len() >= MAX_COLUMNS {
                            return Err(FfError::invalid("this JSON table has too many columns"));
                        }
                        header_pos.insert(key.clone(), headers.len());
                        headers.push(key.clone());
                    }
                }
            }
            _ => {
                if !header_pos.contains_key("value") {
                    if headers.len() >= MAX_COLUMNS {
                        return Err(FfError::invalid("this JSON table has too many columns"));
                    }
                    header_pos.insert("value".to_owned(), headers.len());
                    headers.push("value".to_owned());
                }
            }
        }
    }

    if records.len().saturating_mul(headers.len()) > MAX_CELLS {
        return Err(FfError::invalid("this JSON table exceeds the safe cell limit"));
    }

    let mut stringified_count = 0usize;
    let mut ragged_count = 0usize;
    let mut rows = Vec::with_capacity(records.len());

    for (idx, item) in records.iter().enumerate() {
        let mut cells = vec![String::new(); headers.len()];
        let mut doubtful = Vec::new();
        let mut row_ragged = false;

        match item {
            Value::Object(map) => {
                for (ci, col) in headers.iter().enumerate() {
                    match map.get(col) {
                        Some(val) => {
                            let (text_val, stringified) = json_value_to_cell(val)?;
                            cells[ci] = text_val;
                            if stringified {
                                stringified_count += 1;
                                doubtful.push(ci);
                            }
                        }
                        None => {
                            row_ragged = true;
                            doubtful.push(ci);
                        }
                    }
                }
            }
            other => {
                row_ragged = true;
                let (text_val, stringified) = json_value_to_cell(other)?;
                if let Some(&vi) = header_pos.get("value") {
                    cells[vi] = text_val;
                    doubtful.push(vi);
                }
                if stringified {
                    stringified_count += 1;
                }
                for ci in 0..headers.len() {
                    if Some(ci) != header_pos.get("value").copied() {
                        doubtful.push(ci);
                    }
                }
            }
        }

        if row_ragged {
            ragged_count += 1;
        }
        doubtful.sort_unstable();
        doubtful.dedup();
        rows.push(DataRow {
            source_row: idx + 1,
            cells,
            formulas: Vec::new(),
            doubtful,
        });
    }

    if stringified_count > 0 {
        warnings.push(Warning::new(
            "nested-value-stringified",
            format!("{stringified_count} nested JSON value(s) were stringified into text cells."),
        ));
    }
    if ragged_count > 0 {
        warnings.push(Warning::new(
            "ragged_rows",
            format!("{ragged_count} JSON record(s) were missing one or more columns."),
        ));
    }

    let columns = infer_columns(&headers, &rows, &date_convention);
    Ok(DataTable {
        source_name: name.to_owned(),
        source_kind: DataSourceKind::Json,
        sheet_name: None,
        available_sheets: Vec::new(),
        delimiter: None,
        encoding,
        date_convention,
        headers,
        columns,
        rows,
        warnings,
    })
}

fn import_json_arrays(
    name: &str,
    encoding: String,
    date_convention: String,
    records: &[&Value],
    options: &DataImportOptions,
    mut warnings: Vec<Warning>,
) -> Result<DataTable> {
    let mut stringified_count = 0usize;
    let mut raw_rows: Vec<SourcedRow> = Vec::with_capacity(records.len());

    for (idx, item) in records.iter().enumerate() {
        let Some(arr) = item.as_array() else {
            continue;
        };
        if arr.len() > MAX_COLUMNS {
            return Err(FfError::invalid("this JSON table has too many columns"));
        }
        let mut cells = Vec::with_capacity(arr.len());
        let mut doubtful = Vec::new();
        for (ci, val) in arr.iter().enumerate() {
            let (s, stringified) = json_value_to_cell(val)?;
            if stringified {
                stringified_count += 1;
                doubtful.push(ci);
            }
            cells.push(s);
        }
        raw_rows.push((idx + 1, cells, doubtful));
    }

    if stringified_count > 0 {
        warnings.push(Warning::new(
            "nested-value-stringified",
            format!("{stringified_count} nested JSON value(s) were stringified into text cells."),
        ));
    }

    let use_header = options.has_header || options.header_row.is_some();
    finalize_raw_rows(
        TableShell {
            source_name: name,
            source_kind: DataSourceKind::Json,
            delimiter: None,
            encoding,
            date_convention,
            use_header,
            header_idx: options.header_row.unwrap_or(0),
        },
        raw_rows,
        warnings,
    )
}

pub(crate) fn json_records(text: &str) -> Result<Value> {
    crate::devtools::structured::unique_json(text, false)?;
    let quoted = quote_inexact_numbers(text);
    serde_json::from_str(quoted.as_deref().unwrap_or(text))
        .map_err(|_| FfError::damaged("JSON input is not valid JSON"))
}

/// A number that would come back with other digits is read as the text it was written as, so long
/// identifiers and decimals stay whole. `text` must already be known to be valid JSON.
fn quote_inexact_numbers(text: &str) -> Option<String> {
    let bytes = text.as_bytes();
    let (mut out, mut copied, mut at, mut in_text) = (String::new(), 0, 0, false);
    while let Some(&byte) = bytes.get(at) {
        if in_text {
            at += if byte == b'\\' { 2 } else { 1 };
            in_text = byte != b'"';
        } else if byte == b'-' || byte.is_ascii_digit() {
            let length = bytes[at..]
                .iter()
                .take_while(|b| b.is_ascii_digit() || b"+-.eE".contains(b))
                .count();
            let number = &text[at..at + length];
            if serde_json::from_str::<serde_json::Number>(number).map_or(true, |n| n.to_string() != number) {
                out.push_str(&text[copied..at]);
                out.push('"');
                out.push_str(number);
                out.push('"');
                copied = at + length;
            }
            at += length;
        } else {
            in_text = byte == b'"';
            at += 1;
        }
    }
    (copied > 0).then(|| {
        out.push_str(&text[copied..]);
        out
    })
}

fn navigate_json_path<'a>(root: &'a Value, path: &str) -> Result<&'a Value> {
    let mut current = root;
    for seg in path.split('.') {
        if seg.is_empty() {
            return Err(FfError::invalid(format!("invalid JSON record path \"{path}\"")));
        }
        current = match current {
            Value::Object(map) => map
                .get(seg)
                .ok_or_else(|| FfError::invalid(format!("JSON record path \"{path}\" was not found")))?,
            Value::Array(arr) => {
                let idx = seg
                    .parse::<usize>()
                    .map_err(|_| FfError::invalid(format!("JSON record path \"{path}\" was not found")))?;
                arr.get(idx)
                    .ok_or_else(|| FfError::invalid(format!("JSON record path \"{path}\" was not found")))?
            }
            _ => return Err(FfError::invalid(format!("JSON record path \"{path}\" was not found"))),
        };
    }
    Ok(current)
}

fn json_value_to_cell(value: &Value) -> Result<(String, bool)> {
    let (s, stringified) = match value {
        Value::Null => (String::new(), false),
        Value::Bool(b) => (b.to_string(), false),
        Value::Number(n) => (n.to_string(), false),
        Value::String(s) => (s.clone(), false),
        Value::Array(_) | Value::Object(_) => {
            let encoded = serde_json::to_string(value).unwrap_or_default();
            (encoded, true)
        }
    };
    if s.len() > MAX_CELL_BYTES {
        return Err(FfError::invalid("a JSON cell exceeds the safe size limit"));
    }
    Ok((s, stringified))
}

// ---- XML import ----

/// Imports repeating XML elements into a `DataTable`.
/// Rejects `<!DOCTYPE` and `<!ENTITY` declarations to disable DTD expansion and external entities.
pub fn import_xml(bytes: &[u8], name: &str, options: &DataImportOptions) -> Result<DataTable> {
    if bytes.len() > MAX_INPUT_BYTES {
        return Err(FfError::invalid(
            "this XML file is too large; split it into smaller files",
        ));
    }
    let (text, encoding) = decode_utf8_strict(bytes, "XML")?;

    // Explicitly refuse DTD and entity declarations before parsing so external XML resources are never allowed.
    if contains_ascii_ci(text, "<!doctype") || contains_ascii_ci(text, "<!entity") {
        return Err(FfError::invalid(
            "XML external entities and DTD declarations are disabled for security",
        ));
    }

    let doc = Document::parse(text).map_err(|_| FfError::damaged("XML input is not well-formed XML"))?;
    let root = doc.root_element();
    let date_convention = options.date_convention.clone().unwrap_or_else(|| "ymd".to_owned());
    let mut warnings = Vec::new();

    let records: Vec<Node<'_, '_>> = match options.record_path.as_deref().map(str::trim).filter(|p| !p.is_empty()) {
        Some(path) => select_xml_records(root, path)?,
        None => auto_select_xml_records(root),
    };

    if records.is_empty() {
        return Ok(empty_table(
            name,
            DataSourceKind::Xml,
            encoding,
            date_convention,
            warnings,
        ));
    }
    if records.len() > MAX_ROWS {
        return Err(FfError::invalid("this XML file has too many records"));
    }

    // Collect all child element names first so colliding attributes get an `@` prefix.
    let mut child_tag_names: HashSet<String> = HashSet::new();
    for node in &records {
        for child in node.children().filter(|c| c.is_element()) {
            child_tag_names.insert(child.tag_name().name().to_owned());
        }
    }

    let mut headers: Vec<String> = Vec::new();
    let mut header_pos: HashMap<String, usize> = HashMap::new();
    let mut register_header = |col: String| -> Result<usize> {
        if let Some(&idx) = header_pos.get(&col) {
            return Ok(idx);
        }
        if headers.len() >= MAX_COLUMNS {
            return Err(FfError::invalid("this XML table has too many columns"));
        }
        let idx = headers.len();
        header_pos.insert(col.clone(), idx);
        headers.push(col);
        Ok(idx)
    };

    let line_starts = compute_line_starts(text);
    let mut parsed_records: Vec<(usize, HashMap<usize, String>, Vec<usize>)> = Vec::with_capacity(records.len());
    let mut nested_count = 0usize;
    let mut repeated_count = 0usize;

    for node in &records {
        let source_row = line_number_at(&line_starts, node.range().start);
        let mut values: HashMap<usize, String> = HashMap::new();
        let mut doubtful: Vec<usize> = Vec::new();
        let mut had_any_field = false;

        for attr in node.attributes() {
            had_any_field = true;
            let raw_name = attr.name();
            let col_name = if child_tag_names.contains(raw_name) {
                format!("@{raw_name}")
            } else {
                raw_name.to_owned()
            };
            let ci = register_header(col_name)?;
            let val = attr.value().to_owned();
            if val.len() > MAX_CELL_BYTES {
                return Err(FfError::invalid("an XML attribute exceeds the safe cell size limit"));
            }
            values.insert(ci, val);
        }

        for child in node.children().filter(|c| c.is_element()) {
            had_any_field = true;
            let ci = register_header(child.tag_name().name().to_owned())?;
            let has_nested = child.children().any(|grand| grand.is_element());
            let cell_val = if has_nested {
                nested_count += 1;
                doubtful.push(ci);
                flatten_xml_node_text(child)
            } else {
                child.text().unwrap_or("").trim().to_owned()
            };
            if cell_val.len() > MAX_CELL_BYTES {
                return Err(FfError::invalid("an XML element exceeds the safe cell size limit"));
            }
            if let Some(prev) = values.get_mut(&ci) {
                repeated_count += 1;
                doubtful.push(ci);
                if prev.len() + cell_val.len() + 2 > MAX_CELL_BYTES {
                    return Err(FfError::invalid("an XML element exceeds the safe cell size limit"));
                }
                if !prev.is_empty() && !cell_val.is_empty() {
                    prev.push_str("; ");
                }
                prev.push_str(&cell_val);
            } else {
                values.insert(ci, cell_val);
            }
        }

        if !had_any_field {
            let ci = register_header("value".to_owned())?;
            let val = node.text().unwrap_or("").trim().to_owned();
            if val.len() > MAX_CELL_BYTES {
                return Err(FfError::invalid("an XML element exceeds the safe cell size limit"));
            }
            values.insert(ci, val);
        }

        parsed_records.push((source_row, values, doubtful));
    }

    if parsed_records.len().saturating_mul(headers.len()) > MAX_CELLS {
        return Err(FfError::invalid("this XML table exceeds the safe cell limit"));
    }

    let mut ragged_count = 0usize;
    let mut rows = Vec::with_capacity(parsed_records.len());
    for (source_row, mut values, mut doubtful) in parsed_records {
        let mut cells = vec![String::new(); headers.len()];
        let mut row_ragged = false;
        for (ci, slot) in cells.iter_mut().enumerate() {
            match values.remove(&ci) {
                Some(v) => *slot = v,
                None => {
                    row_ragged = true;
                    doubtful.push(ci);
                }
            }
        }
        if row_ragged {
            ragged_count += 1;
        }
        doubtful.sort_unstable();
        doubtful.dedup();
        rows.push(DataRow {
            source_row,
            cells,
            formulas: Vec::new(),
            doubtful,
        });
    }

    if nested_count > 0 {
        warnings.push(Warning::new(
            "nested-value-stringified",
            format!("{nested_count} nested XML element(s) were flattened into text cells."),
        ));
    }
    if repeated_count > 0 {
        warnings.push(Warning::new(
            "repeated_xml_element",
            format!("{repeated_count} repeated XML child element(s) were joined with semicolons."),
        ));
    }
    if ragged_count > 0 {
        warnings.push(Warning::new(
            "ragged_rows",
            format!("{ragged_count} XML record(s) were missing one or more columns."),
        ));
    }

    let columns = infer_columns(&headers, &rows, &date_convention);
    Ok(DataTable {
        source_name: name.to_owned(),
        source_kind: DataSourceKind::Xml,
        sheet_name: None,
        available_sheets: Vec::new(),
        delimiter: None,
        encoding,
        date_convention,
        headers,
        columns,
        rows,
        warnings,
    })
}

fn select_xml_records<'a>(root: Node<'a, 'a>, path: &str) -> Result<Vec<Node<'a, 'a>>> {
    let segs: Vec<&str> = path
        .split(['.', '/'])
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .collect();
    if segs.is_empty() {
        return Err(FfError::invalid(format!("invalid XML record path \"{path}\"")));
    }

    let start_idx = usize::from(segs[0] == root.tag_name().name());
    let mut current = vec![root];
    for &seg in &segs[start_idx..] {
        let mut next = Vec::new();
        for node in current {
            for child in node.children().filter(|c| c.is_element() && c.tag_name().name() == seg) {
                next.push(child);
            }
        }
        current = next;
        if current.is_empty() {
            return Err(FfError::invalid(format!(
                "XML record path \"{path}\" matched no elements"
            )));
        }
    }
    Ok(current)
}

fn auto_select_xml_records<'a>(root: Node<'a, 'a>) -> Vec<Node<'a, 'a>> {
    if let Some(found) = repeating_child_elements(root) {
        return found;
    }
    let direct: Vec<Node<'a, 'a>> = root.children().filter(|c| c.is_element()).collect();
    if direct.len() == 1 {
        if let Some(nested) = repeating_child_elements(direct[0]) {
            return nested;
        }
    }
    if !direct.is_empty() {
        return direct;
    }
    vec![root]
}

fn repeating_child_elements<'a>(parent: Node<'a, 'a>) -> Option<Vec<Node<'a, 'a>>> {
    let mut order: Vec<&'a str> = Vec::new();
    let mut counts: HashMap<&'a str, usize> = HashMap::new();
    for child in parent.children().filter(|c| c.is_element()) {
        let tag = child.tag_name().name();
        let entry = counts.entry(tag).or_insert_with(|| {
            order.push(tag);
            0
        });
        *entry += 1;
    }
    let best_tag = order
        .into_iter()
        .filter(|tag| counts.get(tag).copied().unwrap_or(0) >= 2)
        .max_by_key(|tag| counts.get(tag).copied().unwrap_or(0))?;
    Some(
        parent
            .children()
            .filter(|c| c.is_element() && c.tag_name().name() == best_tag)
            .collect(),
    )
}

fn flatten_xml_node_text(node: Node<'_, '_>) -> String {
    let parts: Vec<&str> = node
        .descendants()
        .filter(|d| d.is_text())
        .filter_map(|d| d.text())
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .collect();
    parts.join(" ")
}

// ---- Inert HTML table import ----

/// Extracts one `<table>` from HTML bytes without executing or retaining scripts, styles or event handlers.
pub fn import_html_tables(bytes: &[u8], name: &str, table_index: usize) -> Result<DataTable> {
    import_html_tables_with_options(bytes, name, table_index, &DataImportOptions::default())
}

pub(crate) fn import_html_tables_with_options(
    bytes: &[u8],
    name: &str,
    table_index: usize,
    options: &DataImportOptions,
) -> Result<DataTable> {
    if bytes.len() > MAX_INPUT_BYTES {
        return Err(FfError::invalid(
            "this HTML file is too large; split it into smaller files",
        ));
    }
    let mut warnings = Vec::new();
    let (raw_text, encoding) = decode_utf8_or_latin1(bytes, &mut warnings);

    let (sanitized, scripts_removed) = neutralize_html_active_blocks(&raw_text);
    if scripts_removed > 0 {
        warnings.push(Warning::new(
            "html_scripts_stripped",
            format!("{scripts_removed} active script block(s) were removed during HTML table import."),
        ));
    }

    let tables = extract_html_table_spans(&sanitized);
    let Some(span) = tables.get(table_index).copied() else {
        return Err(FfError::invalid(format!(
            "HTML table index {table_index} is out of range ({} table(s) found)",
            tables.len()
        )));
    };

    let line_starts = compute_line_starts(&sanitized);
    let raw_rows = extract_html_rows(&sanitized, span.0, span.1, &line_starts)?;

    finalize_raw_rows(
        TableShell {
            source_name: name,
            source_kind: DataSourceKind::Html,
            delimiter: None,
            encoding,
            date_convention: options.date_convention.clone().unwrap_or_else(|| "ymd".to_owned()),
            use_header: options.has_header || options.header_row.is_some(),
            header_idx: options.header_row.unwrap_or(0),
        },
        raw_rows,
        warnings,
    )
}

/// Replaces HTML comments, `<script>...</script>` and `<style>...</style>` blocks with spaces
/// while keeping newlines intact so original 1-based physical line numbers are preserved.
fn neutralize_html_active_blocks(html: &str) -> (String, usize) {
    let bytes = html.as_bytes();
    let mut out = String::with_capacity(html.len());
    let mut i = 0usize;
    let mut scripts_removed = 0usize;

    while i < bytes.len() {
        if bytes[i] == b'<' {
            if html[i..].starts_with("<!--") {
                let end = html[i + 4..].find("-->").map_or(bytes.len(), |rel| i + 4 + rel + 3);
                push_preserved_newlines(&mut out, &html[i..end]);
                i = end;
                continue;
            }
            if starts_with_html_tag(&html[i..], "script") {
                scripts_removed += 1;
                let end = find_closing_html_tag(html, i + 7, "script").unwrap_or(bytes.len());
                push_preserved_newlines(&mut out, &html[i..end]);
                i = end;
                continue;
            }
            if starts_with_html_tag(&html[i..], "style") {
                let end = find_closing_html_tag(html, i + 6, "style").unwrap_or(bytes.len());
                push_preserved_newlines(&mut out, &html[i..end]);
                i = end;
                continue;
            }
        }
        if let Some(ch) = html[i..].chars().next() {
            out.push(ch);
            i += ch.len_utf8();
        } else {
            break;
        }
    }

    (out, scripts_removed)
}

fn push_preserved_newlines(out: &mut String, slice: &str) {
    for b in slice.bytes() {
        if b == b'\n' {
            out.push('\n');
        } else {
            out.push(' ');
        }
    }
}

fn starts_with_html_tag(slice: &str, tag: &str) -> bool {
    let bytes = slice.as_bytes();
    let tag_bytes = tag.as_bytes();
    if bytes.len() < 1 + tag_bytes.len() || bytes[0] != b'<' {
        return false;
    }
    if !bytes[1..1 + tag_bytes.len()].eq_ignore_ascii_case(tag_bytes) {
        return false;
    }
    match bytes.get(1 + tag_bytes.len()) {
        None => true,
        Some(&b) => b.is_ascii_whitespace() || b == b'>' || b == b'/',
    }
}

fn starts_with_closing_html_tag(slice: &str, tag: &str) -> bool {
    let bytes = slice.as_bytes();
    let tag_bytes = tag.as_bytes();
    if bytes.len() < 2 + tag_bytes.len() || bytes[0] != b'<' || bytes[1] != b'/' {
        return false;
    }
    if !bytes[2..2 + tag_bytes.len()].eq_ignore_ascii_case(tag_bytes) {
        return false;
    }
    match bytes.get(2 + tag_bytes.len()) {
        None => true,
        Some(&b) => b.is_ascii_whitespace() || b == b'>',
    }
}

fn find_tag_close(html: &str, start: usize) -> usize {
    let bytes = html.as_bytes();
    let mut i = start;
    let mut quote: Option<u8> = None;
    while i < bytes.len() {
        let b = bytes[i];
        match quote {
            Some(q) if b == q => quote = None,
            Some(_) => {}
            None if b == b'"' || b == b'\'' => quote = Some(b),
            None if b == b'>' => return i + 1,
            None => {}
        }
        i += 1;
    }
    bytes.len()
}

fn find_closing_html_tag(html: &str, from: usize, tag: &str) -> Option<usize> {
    let bytes = html.as_bytes();
    let mut i = from;
    while i < bytes.len() {
        if bytes[i] == b'<' && starts_with_closing_html_tag(&html[i..], tag) {
            return Some(find_tag_close(html, i + 2 + tag.len()));
        }
        i += 1;
    }
    None
}

fn extract_html_table_spans(html: &str) -> Vec<(usize, usize)> {
    let bytes = html.as_bytes();
    let mut spans = Vec::new();
    let mut i = 0usize;
    let mut depth = 0usize;
    let mut current_start = 0usize;

    while i < bytes.len() {
        if bytes[i] == b'<' {
            if starts_with_html_tag(&html[i..], "table") {
                let after = find_tag_close(html, i + 6);
                if depth == 0 {
                    current_start = after;
                }
                depth += 1;
                i = after;
                continue;
            }
            if starts_with_closing_html_tag(&html[i..], "table") {
                let after = find_tag_close(html, i + 7);
                if depth > 0 {
                    depth -= 1;
                    if depth == 0 {
                        spans.push((current_start, i));
                    }
                }
                i = after;
                continue;
            }
        }
        i += 1;
    }
    if depth > 0 && current_start <= bytes.len() {
        spans.push((current_start, bytes.len()));
    }
    spans
}

fn extract_html_rows(html: &str, start: usize, end: usize, line_starts: &[usize]) -> Result<Vec<SourcedRow>> {
    let bytes = html.as_bytes();
    let mut rows = Vec::new();
    let mut total_cells = 0usize;
    let mut i = start;

    while i < end {
        if bytes[i] == b'<' && starts_with_html_tag(&html[i..end], "tr") {
            let row_line = line_number_at(line_starts, i);
            let tr_inner_start = find_tag_close(html, i + 3).min(end);
            let tr_end = find_tr_end(html, tr_inner_start, end);
            let cells = extract_html_cells(html, tr_inner_start, tr_end)?;
            if !cells.is_empty() {
                total_cells = total_cells.saturating_add(cells.len());
                if rows.len() >= MAX_ROWS || total_cells > MAX_CELLS {
                    return Err(FfError::invalid("this HTML table exceeds the safe size limit"));
                }
                rows.push((row_line, cells, Vec::new()));
            }
            i = if tr_end < end && starts_with_closing_html_tag(&html[tr_end..end], "tr") {
                find_tag_close(html, tr_end + 4).min(end)
            } else {
                tr_end
            };
            continue;
        }
        i += 1;
    }

    Ok(rows)
}

fn find_tr_end(html: &str, start: usize, end: usize) -> usize {
    let bytes = html.as_bytes();
    let mut i = start;
    while i < end {
        if bytes[i] == b'<'
            && (starts_with_closing_html_tag(&html[i..end], "tr") || starts_with_html_tag(&html[i..end], "tr"))
        {
            return i;
        }
        i += 1;
    }
    end
}

fn extract_html_cells(html: &str, start: usize, end: usize) -> Result<Vec<String>> {
    let bytes = html.as_bytes();
    let mut cells = Vec::new();
    let mut i = start;

    while i < end {
        if bytes[i] == b'<' {
            let cell_tag = if starts_with_html_tag(&html[i..end], "th") {
                Some("th")
            } else if starts_with_html_tag(&html[i..end], "td") {
                Some("td")
            } else {
                None
            };
            if let Some(tag) = cell_tag {
                if cells.len() >= MAX_COLUMNS {
                    return Err(FfError::invalid("this HTML table has too many columns"));
                }
                let inner_start = find_tag_close(html, i + 3).min(end);
                let inner_end = find_cell_end(html, inner_start, end, tag);
                let plain = strip_html_tags_and_decode(&html[inner_start..inner_end]);
                if plain.len() > MAX_CELL_BYTES {
                    return Err(FfError::invalid("an HTML cell exceeds the safe size limit"));
                }
                cells.push(plain);
                i = if inner_end < end && starts_with_closing_html_tag(&html[inner_end..end], tag) {
                    find_tag_close(html, inner_end + 4).min(end)
                } else {
                    inner_end
                };
                continue;
            }
        }
        i += 1;
    }

    Ok(cells)
}

fn find_cell_end(html: &str, start: usize, end: usize, tag: &str) -> usize {
    let bytes = html.as_bytes();
    let mut i = start;
    while i < end {
        if bytes[i] == b'<'
            && (starts_with_closing_html_tag(&html[i..end], tag)
                || starts_with_html_tag(&html[i..end], "td")
                || starts_with_html_tag(&html[i..end], "th")
                || starts_with_closing_html_tag(&html[i..end], "tr"))
        {
            return i;
        }
        i += 1;
    }
    end
}

fn strip_html_tags_and_decode(fragment: &str) -> String {
    let bytes = fragment.as_bytes();
    let mut stripped = String::with_capacity(fragment.len());
    let mut i = 0usize;

    while i < bytes.len() {
        if bytes[i] == b'<' {
            if starts_with_html_tag(&fragment[i..], "br") {
                stripped.push('\n');
            }
            i = find_tag_close(fragment, i + 1);
            continue;
        }
        if let Some(ch) = fragment[i..].chars().next() {
            stripped.push(ch);
            i += ch.len_utf8();
        } else {
            break;
        }
    }

    let decoded = decode_html_entities(&stripped);
    decoded
        .lines()
        .map(|l| l.split_whitespace().collect::<Vec<_>>().join(" "))
        .collect::<Vec<_>>()
        .join("\n")
        .trim()
        .to_owned()
}

fn decode_html_entities(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    let mut chars = input.char_indices().peekable();

    while let Some((idx, ch)) = chars.next() {
        if ch != '&' {
            out.push(ch);
            continue;
        }
        let rest = &input[idx + 1..];
        let semi = rest.find(';').filter(|&len| len > 0 && len <= 12);
        if let Some(len) = semi {
            let entity = &rest[..len];
            if let Some(decoded) = decode_single_entity(entity) {
                out.push(decoded);
                let target = idx + 1 + len;
                while chars.peek().is_some_and(|&(pos, _)| pos <= target) {
                    chars.next();
                }
                continue;
            }
        }
        out.push('&');
    }
    out
}

fn decode_single_entity(entity: &str) -> Option<char> {
    match entity {
        "amp" => Some('&'),
        "lt" => Some('<'),
        "gt" => Some('>'),
        "quot" => Some('"'),
        "apos" => Some('\''),
        "nbsp" => Some(' '),
        _ => {
            if let Some(hex) = entity.strip_prefix("#x").or_else(|| entity.strip_prefix("#X")) {
                u32::from_str_radix(hex, 16).ok().and_then(char::from_u32)
            } else if let Some(dec) = entity.strip_prefix('#') {
                dec.parse::<u32>().ok().and_then(char::from_u32)
            } else {
                None
            }
        }
    }
}

// ---- Markdown table import ----

/// Extracts one pipe table from Markdown bytes using `pulldown_cmark` with `Options::ENABLE_TABLES`.
pub fn import_markdown_tables(bytes: &[u8], name: &str, table_index: usize) -> Result<DataTable> {
    import_markdown_tables_with_options(bytes, name, table_index, &DataImportOptions::default())
}

pub(crate) fn import_markdown_tables_with_options(
    bytes: &[u8],
    name: &str,
    table_index: usize,
    options: &DataImportOptions,
) -> Result<DataTable> {
    if bytes.len() > MAX_INPUT_BYTES {
        return Err(FfError::invalid(
            "this Markdown file is too large; split it into smaller files",
        ));
    }
    let (text, encoding) = decode_utf8_strict(bytes, "Markdown")?;
    let line_starts = compute_line_starts(text);

    let mut tables: Vec<Vec<SourcedRow>> = Vec::new();
    let mut current_table: Option<Vec<SourcedRow>> = None;
    let mut current_row: Option<(usize, Vec<String>)> = None;
    let mut current_cell: Option<String> = None;
    let mut total_cells = 0usize;

    let parser = Parser::new_ext(text, Options::ENABLE_TABLES).into_offset_iter();
    for (event, range) in parser {
        match event {
            Event::Start(Tag::Table(_)) => {
                current_table = Some(Vec::new());
            }
            Event::End(TagEnd::Table) => {
                if let Some(tbl) = current_table.take() {
                    tables.push(tbl);
                }
            }
            Event::Start(Tag::TableHead | Tag::TableRow) if current_table.is_some() => {
                current_row = Some((line_number_at(&line_starts, range.start), Vec::new()));
            }
            Event::End(TagEnd::TableHead | TagEnd::TableRow) => {
                if let (Some(tbl), Some((line, cells))) = (current_table.as_mut(), current_row.take()) {
                    if tbl.len() >= MAX_ROWS {
                        return Err(FfError::invalid("this Markdown table has too many rows"));
                    }
                    tbl.push((line, cells, Vec::new()));
                }
            }
            Event::Start(Tag::TableCell) if current_row.is_some() => {
                current_cell = Some(String::new());
            }
            Event::End(TagEnd::TableCell) => {
                if let (Some((_, cells)), Some(cell)) = (current_row.as_mut(), current_cell.take()) {
                    if cells.len() >= MAX_COLUMNS {
                        return Err(FfError::invalid("this Markdown table has too many columns"));
                    }
                    total_cells += 1;
                    if total_cells > MAX_CELLS {
                        return Err(FfError::invalid("this Markdown table exceeds the safe cell limit"));
                    }
                    cells.push(cell.trim().to_owned());
                }
            }
            Event::Text(s) | Event::Code(s) => {
                if let Some(cell) = current_cell.as_mut() {
                    if cell.len() + s.len() > MAX_CELL_BYTES {
                        return Err(FfError::invalid("a Markdown cell exceeds the safe size limit"));
                    }
                    cell.push_str(&s);
                }
            }
            Event::SoftBreak | Event::HardBreak => {
                if let Some(cell) = current_cell.as_mut() {
                    cell.push(' ');
                }
            }
            _ => {}
        }
    }

    let Some(raw_rows) = tables.into_iter().nth(table_index) else {
        return Err(FfError::invalid(format!(
            "Markdown table index {table_index} is out of range"
        )));
    };

    finalize_raw_rows(
        TableShell {
            source_name: name,
            source_kind: DataSourceKind::Markdown,
            delimiter: None,
            encoding,
            date_convention: options.date_convention.clone().unwrap_or_else(|| "ymd".to_owned()),
            use_header: options.has_header || options.header_row.is_some(),
            header_idx: options.header_row.unwrap_or(0),
        },
        raw_rows,
        Vec::new(),
    )
}

// ---- Clipboard cells import ----

/// Parses pasted spreadsheet cells (TSV/CSV auto-detected, handling quoted newlines) into a `DataTable`.
pub fn import_clipboard_cells(text: &str) -> Result<DataTable> {
    if text.len() > MAX_INPUT_BYTES {
        return Err(FfError::invalid("pasted table text exceeds the safe size limit"));
    }
    let clean = text.strip_prefix('\u{FEFF}').unwrap_or(text);
    let delimiter = detect_clipboard_delimiter(clean);
    let (raw_rows, unclosed_quote) = parse_delimited_records(clean, delimiter)?;
    let mut warnings = Vec::new();
    if unclosed_quote {
        warnings.push(Warning::new(
            "unclosed_quote",
            "A quoted field reached the end of the pasted text without a closing quote.",
        ));
    }

    finalize_raw_rows(
        TableShell {
            source_name: "clipboard",
            source_kind: DataSourceKind::Clipboard,
            delimiter: Some(delimiter),
            encoding: "utf-8".to_owned(),
            date_convention: "ymd".to_owned(),
            use_header: true,
            header_idx: 0,
        },
        raw_rows,
        warnings,
    )
}

fn detect_clipboard_delimiter(text: &str) -> char {
    let candidates = ['\t', ',', ';', '|'];
    let mut best_delim = '\t';
    let mut best_score: (usize, usize, usize) = (0, 0, 0);

    for &delim in &candidates {
        let Ok((rows, _)) = parse_delimited_sample(text, delim, 20) else {
            continue;
        };
        if rows.is_empty() {
            continue;
        }
        let mut freq: HashMap<usize, usize> = HashMap::new();
        for (_, cells, _) in &rows {
            *freq.entry(cells.len()).or_insert(0) += 1;
        }
        let (mode_cols, mode_rows) = freq
            .into_iter()
            .filter(|(cols, _)| *cols >= 2)
            .max_by_key(|(cols, count)| (*count, *cols))
            .unwrap_or((0, 0));
        if mode_cols < 2 {
            continue;
        }
        let ratio = (mode_rows * 100) / rows.len();
        let score = (ratio, mode_rows, mode_cols);
        if score > best_score {
            best_score = score;
            best_delim = delim;
        }
    }
    best_delim
}

fn parse_delimited_records(text: &str, delimiter: char) -> Result<(Vec<SourcedRow>, bool)> {
    parse_delimited_sample(text, delimiter, usize::MAX)
}

fn parse_delimited_sample(text: &str, delimiter: char, max_records: usize) -> Result<(Vec<SourcedRow>, bool)> {
    let mut rows = Vec::new();
    let mut chars = text.chars().peekable();
    let mut line_no = 1usize;
    let mut total_cells = 0usize;
    let mut unclosed_quote = false;

    while let Some(&first) = chars.peek() {
        if rows.len() >= max_records {
            break;
        }
        if first == '\r' {
            chars.next();
            if chars.peek() == Some(&'\n') {
                chars.next();
            }
            line_no += 1;
            continue;
        }
        if first == '\n' {
            chars.next();
            line_no += 1;
            continue;
        }

        let start_line = line_no;
        let mut cells = Vec::new();
        loop {
            if cells.len() >= MAX_COLUMNS {
                return Err(FfError::invalid("pasted table has too many columns"));
            }
            let mut field = String::new();
            if chars.peek() == Some(&'"') {
                chars.next();
                loop {
                    match chars.next() {
                        Some('"') => {
                            if chars.peek() == Some(&'"') {
                                chars.next();
                                push_bounded_char(&mut field, '"')?;
                            } else {
                                break;
                            }
                        }
                        Some('\r') => {
                            if chars.peek() == Some(&'\n') {
                                chars.next();
                                push_bounded_char(&mut field, '\r')?;
                                push_bounded_char(&mut field, '\n')?;
                            } else {
                                push_bounded_char(&mut field, '\r')?;
                            }
                            line_no += 1;
                        }
                        Some('\n') => {
                            push_bounded_char(&mut field, '\n')?;
                            line_no += 1;
                        }
                        Some(c) => push_bounded_char(&mut field, c)?,
                        None => {
                            unclosed_quote = true;
                            break;
                        }
                    }
                }
                while let Some(&c) = chars.peek() {
                    if c == delimiter || c == '\r' || c == '\n' {
                        break;
                    }
                    chars.next();
                }
            } else {
                while let Some(&c) = chars.peek() {
                    if c == delimiter || c == '\r' || c == '\n' {
                        break;
                    }
                    chars.next();
                    push_bounded_char(&mut field, c)?;
                }
            }

            cells.push(field);
            total_cells += 1;
            if total_cells > MAX_CELLS {
                return Err(FfError::invalid("pasted table exceeds the safe cell limit"));
            }

            match chars.peek().copied() {
                Some(c) if c == delimiter => {
                    chars.next();
                }
                Some('\r') => {
                    chars.next();
                    if chars.peek() == Some(&'\n') {
                        chars.next();
                    }
                    line_no += 1;
                    break;
                }
                Some('\n') => {
                    chars.next();
                    line_no += 1;
                    break;
                }
                _ => break,
            }
        }

        if rows.len() >= MAX_ROWS {
            return Err(FfError::invalid("pasted table has too many rows"));
        }
        rows.push((start_line, cells, Vec::new()));
    }

    Ok((rows, unclosed_quote))
}

fn push_bounded_char(field: &mut String, ch: char) -> Result<()> {
    if field.len() + ch.len_utf8() > MAX_CELL_BYTES {
        return Err(FfError::invalid("a single cell exceeds the safe size limit"));
    }
    field.push(ch);
    Ok(())
}

// ---- PDF / OCR FoundTable conversion ----

/// Converts an extracted PDF or OCR `FoundTable` into a Data Studio `DataTable`,
/// preserving doubtful cells in `row.doubtful` and carrying `table.notes` into `warnings`.
pub fn from_found_table(table: &FoundTable, source_name: &str, from_ocr: bool) -> DataTable {
    let source_kind = if from_ocr {
        DataSourceKind::OcrTable
    } else {
        DataSourceKind::PdfTable
    };
    let sheet_name = (!table.name.trim().is_empty()).then(|| table.name.clone());

    let mut warnings: Vec<Warning> = table
        .notes
        .iter()
        .filter(|n| !n.trim().is_empty())
        .map(|n| Warning::new("table_note", n.clone()))
        .collect();

    let inferred_rows = table.cells.iter().map(|c| c.row.saturating_add(1)).max().unwrap_or(0);
    let inferred_cols = table
        .cells
        .iter()
        .map(|c| c.column.saturating_add(1))
        .max()
        .unwrap_or(0);

    let mut num_rows = table.rows.max(inferred_rows).min(MAX_ROWS);
    let num_cols = table.columns.max(inferred_cols).min(MAX_COLUMNS);

    if num_rows == 0 || num_cols == 0 {
        return DataTable {
            source_name: source_name.to_owned(),
            source_kind,
            sheet_name,
            available_sheets: Vec::new(),
            delimiter: None,
            encoding: "utf-8".to_owned(),
            date_convention: "ymd".to_owned(),
            headers: Vec::new(),
            columns: Vec::new(),
            rows: Vec::new(),
            warnings,
        };
    }

    if num_rows.saturating_mul(num_cols) > MAX_CELLS {
        num_rows = MAX_CELLS / num_cols;
        warnings.push(Warning::new(
            "table_truncated",
            "Extracted table exceeded safe cell limits and was truncated.",
        ));
    }

    let mut grid = vec![vec![String::new(); num_cols]; num_rows];
    let mut doubt_grid = vec![vec![false; num_cols]; num_rows];
    let mut doubtful_count = 0usize;
    let mut header_doubtful = false;

    for cell in &table.cells {
        if cell.row >= num_rows || cell.column >= num_cols {
            continue;
        }
        grid[cell.row][cell.column] = cell.text.clone();
        if !cell.doubt.trim().is_empty() {
            doubt_grid[cell.row][cell.column] = true;
            doubtful_count += 1;
            if cell.row == 0 {
                header_doubtful = true;
            }
        }
    }

    if doubtful_count > 0 {
        warnings.push(Warning::new(
            "doubtful_cells",
            format!("{doubtful_count} extracted cell(s) were flagged for visual review."),
        ));
    }
    if header_doubtful {
        warnings.push(Warning::new(
            "doubtful_headers",
            "One or more extracted header cells were marked uncertain.",
        ));
    }

    let mut headers: Vec<String> = grid[0]
        .iter()
        .enumerate()
        .map(|(i, h)| {
            if h.trim().is_empty() {
                format!("Column {}", i + 1)
            } else {
                h.clone()
            }
        })
        .collect();
    warnings.extend(number_shared_headers(&mut headers));

    let mut rows = Vec::with_capacity(num_rows.saturating_sub(1));
    for (r, (cells, doubt_row)) in grid.into_iter().zip(doubt_grid).enumerate().skip(1) {
        let doubtful: Vec<usize> = doubt_row
            .into_iter()
            .enumerate()
            .filter_map(|(ci, flagged)| flagged.then_some(ci))
            .collect();
        rows.push(DataRow {
            source_row: r + 1,
            cells,
            formulas: Vec::new(),
            doubtful,
        });
    }

    let columns = infer_columns(&headers, &rows, "ymd");
    DataTable {
        source_name: source_name.to_owned(),
        source_kind,
        sheet_name,
        available_sheets: Vec::new(),
        delimiter: None,
        encoding: "utf-8".to_owned(),
        date_convention: "ymd".to_owned(),
        headers,
        columns,
        rows,
        warnings,
    }
}

// ---- Shared table finalization and text utilities ----

struct TableShell<'a> {
    source_name: &'a str,
    source_kind: DataSourceKind,
    delimiter: Option<char>,
    encoding: String,
    date_convention: String,
    use_header: bool,
    header_idx: usize,
}

fn finalize_raw_rows(
    shell: TableShell<'_>,
    raw_rows: Vec<SourcedRow>,
    mut warnings: Vec<Warning>,
) -> Result<DataTable> {
    if raw_rows.is_empty() {
        return Ok(empty_table(
            shell.source_name,
            shell.source_kind,
            shell.encoding,
            shell.date_convention,
            warnings,
        ));
    }

    let (mut headers, data_start) = if shell.use_header {
        if shell.header_idx >= raw_rows.len() {
            return Err(FfError::invalid(format!(
                "header row {} is past the end of the table ({} rows)",
                shell.header_idx,
                raw_rows.len()
            )));
        }
        let hdrs: Vec<String> = raw_rows[shell.header_idx]
            .1
            .iter()
            .enumerate()
            .map(|(i, h)| {
                if h.trim().is_empty() {
                    format!("Column {}", i + 1)
                } else {
                    h.clone()
                }
            })
            .collect();
        (hdrs, shell.header_idx + 1)
    } else {
        let max_cols = raw_rows.iter().map(|(_, c, _)| c.len()).max().unwrap_or(0);
        let hdrs = (0..max_cols).map(|i| format!("Column {}", i + 1)).collect();
        (hdrs, 0)
    };

    let header_len = headers.len();
    let max_cols = raw_rows[data_start..]
        .iter()
        .map(|(_, c, _)| c.len())
        .max()
        .unwrap_or(0)
        .max(header_len);
    if max_cols > MAX_COLUMNS {
        return Err(FfError::invalid("this table has too many columns"));
    }
    while headers.len() < max_cols {
        headers.push(format!("Column {}", headers.len() + 1));
    }
    warnings.extend(number_shared_headers(&mut headers));

    let mut ragged_count = 0usize;
    let mut rows = Vec::with_capacity(raw_rows.len().saturating_sub(data_start));
    for (source_row, orig_cells, orig_doubtful) in raw_rows.into_iter().skip(data_start) {
        let orig_len = orig_cells.len();
        let mut cells = orig_cells;
        let mut doubtful = orig_doubtful;
        if shell.use_header && orig_len != header_len {
            ragged_count += 1;
            let start = orig_len.min(header_len);
            let end = orig_len.max(header_len).min(max_cols);
            for idx in start..end {
                if !doubtful.contains(&idx) {
                    doubtful.push(idx);
                }
            }
        }
        if cells.len() < max_cols {
            cells.resize(max_cols, String::new());
        }
        doubtful.sort_unstable();
        doubtful.dedup();
        rows.push(DataRow {
            source_row,
            cells,
            formulas: Vec::new(),
            doubtful,
        });
    }

    if ragged_count > 0 {
        warnings.push(Warning::new(
            "ragged_rows",
            format!("{ragged_count} row(s) had a different column count than the header row."),
        ));
    }

    let columns = infer_columns(&headers, &rows, &shell.date_convention);
    Ok(DataTable {
        source_name: shell.source_name.to_owned(),
        source_kind: shell.source_kind,
        sheet_name: None,
        available_sheets: Vec::new(),
        delimiter: shell.delimiter,
        encoding: shell.encoding,
        date_convention: shell.date_convention,
        headers,
        columns,
        rows,
        warnings,
    })
}

fn empty_table(
    name: &str,
    source_kind: DataSourceKind,
    encoding: String,
    date_convention: String,
    warnings: Vec<Warning>,
) -> DataTable {
    DataTable {
        source_name: name.to_owned(),
        source_kind,
        sheet_name: None,
        available_sheets: Vec::new(),
        delimiter: None,
        encoding,
        date_convention,
        headers: Vec::new(),
        columns: Vec::new(),
        rows: Vec::new(),
        warnings,
    }
}

fn decode_utf8_strict<'a>(bytes: &'a [u8], label: &str) -> Result<(&'a str, String)> {
    let (slice, enc) = match bytes.strip_prefix(&[0xEF, 0xBB, 0xBF]) {
        Some(rest) => (rest, "utf-8-bom"),
        None => (bytes, "utf-8"),
    };
    let text = std::str::from_utf8(slice).map_err(|_| FfError::damaged(format!("{label} input is not valid UTF-8")))?;
    Ok((text, enc.to_owned()))
}

fn decode_utf8_or_latin1(bytes: &[u8], warnings: &mut Vec<Warning>) -> (String, String) {
    let (slice, label) = match bytes.strip_prefix(&[0xEF, 0xBB, 0xBF]) {
        Some(rest) => (rest, "utf-8-bom"),
        None => (bytes, "utf-8"),
    };
    if let Ok(text) = std::str::from_utf8(slice) {
        return (text.to_owned(), label.to_owned());
    }
    warnings.push(Warning::new(
        "encoding_fallback",
        "HTML input was not valid UTF-8; decoded as ISO-8859-1.",
    ));
    let text: String = slice.iter().map(|&b| b as char).collect();
    (text, "iso-8859-1".to_owned())
}

fn contains_ascii_ci(haystack: &str, needle_lower: &str) -> bool {
    let h = haystack.as_bytes();
    let n = needle_lower.as_bytes();
    if n.is_empty() || n.len() > h.len() {
        return false;
    }
    h.windows(n.len()).any(|w| w.eq_ignore_ascii_case(n))
}

fn compute_line_starts(text: &str) -> Vec<usize> {
    let mut starts = vec![0usize];
    for (idx, b) in text.bytes().enumerate() {
        if b == b'\n' {
            starts.push(idx + 1);
        }
    }
    starts
}

fn line_number_at(line_starts: &[usize], byte_offset: usize) -> usize {
    line_starts.partition_point(|&start| start <= byte_offset).max(1)
}

#[cfg(test)]
mod tests {
    use super::*;
    use ff_core::{CellKind, TableCell};

    #[test]
    fn exact_json_import_refuses_duplicate_headers_in_one_record() {
        let data = br#"[{"id":123,"\u0069d":456}]"#;
        assert!(import_json(data, "ids.json", &DataImportOptions::default()).is_err());
    }

    #[test]
    fn json_nested_record_path_imports_and_flags_stringified_and_ragged_cells() {
        let json = r#"{
            "data": {
                "items": [
                    {"id": "001", "amount": 12.5, "meta": {"tag": "vip"}},
                    {"id": "002"}
                ]
            }
        }"#;
        let opts = DataImportOptions {
            record_path: Some("data.items".into()),
            ..Default::default()
        };
        let table = import_json(json.as_bytes(), "invoices.json", &opts).unwrap();
        assert_eq!(table.source_kind, DataSourceKind::Json);
        assert_eq!(table.rows.len(), 2);
        assert_eq!(table.rows[0].source_row, 1);
        assert_eq!(table.rows[1].source_row, 2);

        let id_col = table.headers.iter().position(|h| h == "id").unwrap();
        let meta_col = table.headers.iter().position(|h| h == "meta").unwrap();
        let amount_col = table.headers.iter().position(|h| h == "amount").unwrap();

        assert_eq!(table.rows[0].cells[id_col], "001");
        assert_eq!(table.rows[0].cells[meta_col], r#"{"tag":"vip"}"#);
        assert!(table.rows[0].doubtful.contains(&meta_col));
        assert!(table.rows[1].doubtful.contains(&amount_col));
        assert!(table.rows[1].doubtful.contains(&meta_col));
        assert!(table.warnings.iter().any(|w| w.code == "nested-value-stringified"));
        assert!(table.warnings.iter().any(|w| w.code == "ragged_rows"));
    }

    #[test]
    fn xml_imports_records_and_explicitly_rejects_xxe_doctype() {
        let xxe = r#"<?xml version="1.0"?>
<!DOCTYPE foo [<!ENTITY xxe SYSTEM "file:///etc/passwd">]>
<rows><row><name>&xxe;</name></row></rows>"#;
        let err = import_xml(xxe.as_bytes(), "evil.xml", &DataImportOptions::default()).unwrap_err();
        assert!(err.to_string().to_lowercase().contains("dtd"));

        let valid = r#"<?xml version="1.0"?>
<report>
  <rows>
    <row id="001"><name>Asha</name><amount>10.50</amount></row>
    <row id="002"><name>Bina</name></row>
  </rows>
</report>"#;
        let opts = DataImportOptions {
            record_path: Some("rows.row".into()),
            ..Default::default()
        };
        let table = import_xml(valid.as_bytes(), "report.xml", &opts).unwrap();
        assert_eq!(table.source_kind, DataSourceKind::Xml);
        assert_eq!(table.headers, vec!["id", "name", "amount"]);
        assert_eq!(table.rows.len(), 2);
        assert_eq!(table.rows[0].cells, vec!["001", "Asha", "10.50"]);
        assert_eq!(table.rows[0].source_row, 4);
        assert_eq!(table.rows[1].cells, vec!["002", "Bina", ""]);
        assert_eq!(table.rows[1].doubtful, vec![2]);
        assert!(table.warnings.iter().any(|w| w.code == "ragged_rows"));
    }

    #[test]
    fn html_table_strips_scripts_decodes_entities_and_flags_ragged_rows() {
        let html = r#"<!doctype html>
<html>
<head><style>table { color: red; }</style></head>
<body>
<script>alert(1)</script>
<table onclick="alert(2)">
  <tr><th>Item</th><th>Note</th></tr>
  <tr><td>Fish &amp; Chips</td><td><a href="javascript:alert(3)" onmouseover="x()">5 &lt; 10 &#39;ok&#39;</a><script>alert(4)</script></td></tr>
  <tr><td>OnlyOneCell</td></tr>
</table>
</body>
</html>"#;

        let table = import_html_tables(html.as_bytes(), "page.html", 0).unwrap();
        assert_eq!(table.source_kind, DataSourceKind::Html);
        assert_eq!(table.headers, vec!["Item", "Note"]);
        assert_eq!(table.rows.len(), 2);
        assert_eq!(table.rows[0].cells[0], "Fish & Chips");
        assert_eq!(table.rows[0].cells[1], "5 < 10 'ok'");
        assert!(!table.rows[0].cells[1].contains("alert"));
        assert!(!table.rows[0].cells[1].contains("script"));
        assert_eq!(table.rows[1].cells, vec!["OnlyOneCell", ""]);
        assert_eq!(table.rows[1].doubtful, vec![1]);
        assert!(table.warnings.iter().any(|w| w.code == "ragged_rows"));
        assert!(table.warnings.iter().any(|w| w.code == "html_scripts_stripped"));
    }

    #[test]
    fn markdown_table_extracts_selected_pipe_table() {
        let md = r#"# Summary

| Key | Value |
| --- | ----- |
| k1  | v1    |

## Details

| Code | Amount | Note |
| :--- | -----: | ---- |
| 001  | 42.00  | `ok` |
| 002  | 19.95  | done |
"#;
        let table = import_markdown_tables(md.as_bytes(), "notes.md", 1).unwrap();
        assert_eq!(table.source_kind, DataSourceKind::Markdown);
        assert_eq!(table.headers, vec!["Code", "Amount", "Note"]);
        assert_eq!(table.rows.len(), 2);
        assert_eq!(table.rows[0].cells, vec!["001", "42.00", "ok"]);
        assert_eq!(table.rows[1].cells, vec!["002", "19.95", "done"]);
        assert!(table.rows[0].source_row >= 11);
    }

    #[test]
    fn clipboard_tsv_paste_handles_quoted_newlines_and_leading_zeros() {
        let pasted = "id\tnote\tamount\r\n0042\t\"line 1\nline 2\"\t15.00\r\n0043\tsimple\t20.00\r\n";
        let table = import_clipboard_cells(pasted).unwrap();
        assert_eq!(table.source_kind, DataSourceKind::Clipboard);
        assert_eq!(table.delimiter, Some('\t'));
        assert_eq!(table.headers, vec!["id", "note", "amount"]);
        assert_eq!(table.rows.len(), 2);
        assert_eq!(table.rows[0].source_row, 2);
        assert_eq!(table.rows[0].cells, vec!["0042", "line 1\nline 2", "15.00"]);
        assert_eq!(table.rows[1].source_row, 4);
        assert_eq!(table.rows[1].cells, vec!["0043", "simple", "20.00"]);
    }

    #[test]
    fn found_table_converts_pdf_and_ocr_carrying_doubt_and_notes() {
        let found = FoundTable {
            name: "Page 1 Table".into(),
            parts: Vec::new(),
            rows: 3,
            columns: 2,
            cells: vec![
                TableCell {
                    row: 0,
                    column: 0,
                    down: 1,
                    across: 1,
                    text: "Invoice".into(),
                    kind: CellKind::Text,
                    value: None,
                    format: String::new(),
                    doubt: String::new(),
                },
                TableCell {
                    row: 0,
                    column: 1,
                    down: 1,
                    across: 1,
                    text: "Total".into(),
                    kind: CellKind::Text,
                    value: None,
                    format: String::new(),
                    doubt: String::new(),
                },
                TableCell {
                    row: 1,
                    column: 0,
                    down: 1,
                    across: 1,
                    text: "INV-01".into(),
                    kind: CellKind::Text,
                    value: None,
                    format: String::new(),
                    doubt: String::new(),
                },
                TableCell {
                    row: 1,
                    column: 1,
                    down: 1,
                    across: 1,
                    text: "120.00".into(),
                    kind: CellKind::Currency,
                    value: Some("120.00".into()),
                    format: "0.00".into(),
                    doubt: String::new(),
                },
                TableCell {
                    row: 2,
                    column: 0,
                    down: 1,
                    across: 1,
                    text: "INV-02".into(),
                    kind: CellKind::Text,
                    value: None,
                    format: String::new(),
                    doubt: String::new(),
                },
                TableCell {
                    row: 2,
                    column: 1,
                    down: 1,
                    across: 1,
                    text: "8O.00".into(),
                    kind: CellKind::Text,
                    value: None,
                    format: String::new(),
                    doubt: "Low OCR confidence".into(),
                },
            ],
            notes: vec!["Printed total differs from column sum".into()],
        };

        let pdf_table = from_found_table(&found, "statement.pdf", false);
        assert_eq!(pdf_table.source_kind, DataSourceKind::PdfTable);
        assert_eq!(pdf_table.sheet_name.as_deref(), Some("Page 1 Table"));
        assert_eq!(pdf_table.headers, vec!["Invoice", "Total"]);
        assert_eq!(pdf_table.rows.len(), 2);
        assert_eq!(pdf_table.rows[0].source_row, 2);
        assert!(pdf_table.rows[0].doubtful.is_empty());
        assert_eq!(pdf_table.rows[1].source_row, 3);
        assert_eq!(pdf_table.rows[1].doubtful, vec![1]);
        assert!(pdf_table
            .warnings
            .iter()
            .any(|w| w.code == "table_note" && w.detail.contains("Printed total")));
        assert!(pdf_table.warnings.iter().any(|w| w.code == "doubtful_cells"));

        let ocr_table = from_found_table(&found, "scan.png", true);
        assert_eq!(ocr_table.source_kind, DataSourceKind::OcrTable);
        assert_eq!(ocr_table.rows[1].doubtful, vec![1]);
    }

    #[test]
    fn long_numbers_in_json_keep_every_digit() {
        let json =
            r#"[{"id":12345678901234567890123,"d":0.1234567890123456789,"e":1.10,"s":"a \"2.50\" b","n":{"v":2.50}}]"#;
        let table = import_json(json.as_bytes(), "n.json", &DataImportOptions::default()).unwrap();
        let cell = |name: &str| {
            let at = table.headers.iter().position(|h| h == name).unwrap();
            table.rows[0].cells[at].as_str()
        };
        assert_eq!(cell("id"), "12345678901234567890123");
        assert_eq!(cell("d"), "0.1234567890123456789");
        assert_eq!(cell("e"), "1.10");
        assert_eq!(cell("s"), "a \"2.50\" b");
        assert!(cell("n").contains("2.50"), "{}", cell("n"));
        assert!(import_json(b"{1.10:2}", "bad.json", &DataImportOptions::default()).is_err());
    }
}
