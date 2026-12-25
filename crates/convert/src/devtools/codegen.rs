//! Offline code and query generation from reviewed `DataTable` values or JSON records.
//! Never executes generated code or connects to any database.

use ff_core::{DataCellType, DataColumnMeta, DataRow, DataSourceKind, DataTable, FfError, Result};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::{BTreeMap, HashSet};

const MAX_JSON_BYTES: usize = 32 * 1024 * 1024;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum SqlDialect {
    Postgres,
    Mysql,
    Sqlite,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ColumnKind {
    Int,
    Float,
    Bool,
    String,
}

#[derive(Debug, Clone)]
struct ColumnPlan {
    header: String,
    kind: ColumnKind,
    nullable: bool,
}

/// Build a `DataTable` from a JSON array of objects (or a single JSON object) so JSON records
/// can feed directly into the same code generators as tabular imports.
pub fn table_from_json_records(input: &str) -> Result<DataTable> {
    if input.len() > MAX_JSON_BYTES {
        return Err(FfError::invalid("JSON input exceeds size limit"));
    }
    let val = crate::data::sources::json_records(input)?;
    let records: Vec<&serde_json::Map<String, Value>> = match &val {
        Value::Array(items) => {
            let mut out = Vec::with_capacity(items.len());
            for (idx, item) in items.iter().enumerate() {
                let Some(obj) = item.as_object() else {
                    return Err(FfError::invalid(format!("record at index {idx} must be a JSON object")));
                };
                out.push(obj);
            }
            out
        }
        Value::Object(obj) => vec![obj],
        _ => return Err(FfError::invalid("JSON input must be an object or array of objects")),
    };

    let mut headers: Vec<String> = Vec::new();
    let mut seen: HashSet<String> = HashSet::new();
    for rec in &records {
        for k in rec.keys() {
            if seen.insert(k.clone()) {
                headers.push(k.clone());
            }
        }
    }

    let mut rows = Vec::with_capacity(records.len());
    for (idx, rec) in records.iter().enumerate() {
        let mut cells = Vec::with_capacity(headers.len());
        for h in &headers {
            let cell = match rec.get(h) {
                None | Some(Value::Null) => String::new(),
                Some(Value::String(s)) => s.clone(),
                Some(Value::Bool(b)) => b.to_string(),
                Some(Value::Number(n)) => n.to_string(),
                Some(other) => other.to_string(),
            };
            cells.push(cell);
        }
        rows.push(DataRow {
            source_row: idx + 1,
            cells,
            formulas: Vec::new(),
            doubtful: Vec::new(),
        });
    }

    let columns = infer_column_metas(&headers, &rows);
    Ok(DataTable {
        source_name: "records.json".into(),
        source_kind: DataSourceKind::Json,
        sheet_name: None,
        available_sheets: Vec::new(),
        delimiter: None,
        encoding: "UTF-8".into(),
        date_convention: "ymd".into(),
        headers,
        columns,
        rows,
        warnings: Vec::new(),
    })
}

fn infer_column_metas(headers: &[String], rows: &[DataRow]) -> Vec<DataColumnMeta> {
    headers
        .iter()
        .enumerate()
        .map(|(index, name)| {
            let mut empty_count = 0usize;
            let mut has_leading_zeros = false;
            let mut has_long_digits = false;
            let mut all_bool = true;
            let mut all_int = true;
            let mut all_dec = true;
            let mut non_empty = 0usize;

            for row in rows {
                let raw = row.cells.get(index).map(String::as_str).unwrap_or("");
                if raw.is_empty() {
                    empty_count += 1;
                    continue;
                }
                non_empty += 1;
                let t = raw.trim();
                if is_leading_zero_digits(t) {
                    has_leading_zeros = true;
                }
                if is_long_digits(t) {
                    has_long_digits = true;
                }
                if !matches!(t, "true" | "false") {
                    all_bool = false;
                }
                if has_leading_zeros || has_long_digits || t.parse::<i64>().is_err() {
                    all_int = false;
                }
                if has_leading_zeros || has_long_digits || t.parse::<f64>().is_err() {
                    all_dec = false;
                }
            }

            let inferred = if non_empty == 0 {
                DataCellType::Empty
            } else if all_bool {
                DataCellType::Boolean
            } else if all_int {
                DataCellType::Number
            } else if all_dec {
                DataCellType::Decimal
            } else {
                DataCellType::Text
            };

            DataColumnMeta {
                index,
                name: name.clone(),
                inferred,
                empty_count,
                has_leading_zeros,
                has_long_digits,
            }
        })
        .collect()
}

fn is_leading_zero_digits(s: &str) -> bool {
    s.len() > 1 && s.starts_with('0') && s.bytes().all(|b| b.is_ascii_digit())
}

fn is_long_digits(s: &str) -> bool {
    let digits = s.strip_prefix('-').unwrap_or(s);
    digits.len() > 15 && digits.bytes().all(|b| b.is_ascii_digit())
}

fn analyze_columns(table: &DataTable) -> Vec<ColumnPlan> {
    let col_count = table
        .headers
        .len()
        .max(table.columns.len())
        .max(table.rows.iter().map(|r| r.cells.len()).max().unwrap_or(0));

    let mut plans = Vec::with_capacity(col_count);
    for idx in 0..col_count {
        let header = table
            .headers
            .get(idx)
            .cloned()
            .or_else(|| table.columns.get(idx).map(|c| c.name.clone()))
            .unwrap_or_else(|| format!("column_{}", idx + 1));

        let meta = table.columns.get(idx);
        let preserve_as_string = meta.is_some_and(|m| m.has_leading_zeros || m.has_long_digits);

        let mut nullable = meta.is_some_and(|m| m.empty_count > 0);
        let mut non_empty = 0usize;
        let mut all_bool = true;
        let mut all_int = true;
        let mut all_float = true;

        for row in &table.rows {
            let cell = row.cells.get(idx).map(String::as_str).unwrap_or("");
            if cell.is_empty() {
                nullable = true;
                continue;
            }
            non_empty += 1;
            let trimmed = cell.trim();
            if is_leading_zero_digits(trimmed) || is_long_digits(trimmed) {
                all_int = false;
                all_float = false;
            }
            if !matches!(trimmed, "true" | "false") {
                all_bool = false;
            }
            if trimmed.parse::<i64>().is_err() {
                all_int = false;
            }
            if trimmed.parse::<f64>().ok().is_none_or(|f| !f.is_finite()) {
                all_float = false;
            }
        }

        let kind = if preserve_as_string {
            ColumnKind::String
        } else if non_empty == 0 {
            nullable = true;
            match meta.map(|m| m.inferred) {
                Some(DataCellType::Boolean) => ColumnKind::Bool,
                Some(DataCellType::Number) => ColumnKind::Int,
                Some(DataCellType::Decimal) => ColumnKind::Float,
                _ => ColumnKind::String,
            }
        } else if all_bool {
            ColumnKind::Bool
        } else if all_int {
            ColumnKind::Int
        } else if all_float {
            ColumnKind::Float
        } else {
            ColumnKind::String
        };

        plans.push(ColumnPlan { header, kind, nullable });
    }
    plans
}

// ============================================================================
// TypeScript interface generation
// ============================================================================

const TS_RESERVED: &[&str] = &[
    "abstract",
    "any",
    "as",
    "asserts",
    "async",
    "await",
    "bigint",
    "boolean",
    "break",
    "case",
    "catch",
    "class",
    "const",
    "continue",
    "debugger",
    "declare",
    "default",
    "delete",
    "do",
    "else",
    "enum",
    "export",
    "extends",
    "false",
    "finally",
    "for",
    "from",
    "function",
    "get",
    "if",
    "implements",
    "import",
    "in",
    "infer",
    "instanceof",
    "interface",
    "is",
    "keyof",
    "let",
    "module",
    "namespace",
    "never",
    "new",
    "null",
    "number",
    "object",
    "of",
    "override",
    "package",
    "private",
    "protected",
    "public",
    "readonly",
    "require",
    "return",
    "satisfies",
    "set",
    "static",
    "string",
    "super",
    "switch",
    "symbol",
    "this",
    "throw",
    "true",
    "try",
    "type",
    "typeof",
    "undefined",
    "unique",
    "unknown",
    "var",
    "void",
    "while",
    "with",
    "yield",
];

fn is_valid_ts_ident(name: &str) -> bool {
    let mut chars = name.chars();
    let Some(first) = chars.next() else {
        return false;
    };
    if !(first.is_ascii_alphabetic() || first == '_' || first == '$') {
        return false;
    }
    chars.all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '$')
}

fn format_ts_property(name: &str) -> String {
    if is_valid_ts_ident(name) && !TS_RESERVED.contains(&name) {
        name.to_string()
    } else {
        let mut out = String::with_capacity(name.len() + 2);
        out.push('"');
        for ch in name.chars() {
            match ch {
                '"' => out.push_str("\\\""),
                '\\' => out.push_str("\\\\"),
                '\n' => out.push_str("\\n"),
                '\r' => out.push_str("\\r"),
                '\t' => out.push_str("\\t"),
                c => out.push(c),
            }
        }
        out.push('"');
        out
    }
}

fn sanitize_pascal_type_name(raw: &str) -> String {
    let mut out = String::new();
    for word in split_identifier_words(raw) {
        let mut chars = word.chars();
        if let Some(first) = chars.next() {
            for up in first.to_uppercase() {
                out.push(up);
            }
            for rest in chars {
                for lo in rest.to_lowercase() {
                    out.push(lo);
                }
            }
        }
    }
    if out.is_empty() || out.chars().next().is_some_and(|c| c.is_ascii_digit()) {
        format!("Record{out}")
    } else {
        out
    }
}

fn split_identifier_words(raw: &str) -> Vec<String> {
    let mut words = Vec::new();
    let mut cur = String::new();
    let chars: Vec<char> = raw.chars().collect();
    for (i, &c) in chars.iter().enumerate() {
        if !c.is_ascii_alphanumeric() {
            if !cur.is_empty() {
                words.push(std::mem::take(&mut cur));
            }
            continue;
        }
        if !cur.is_empty() && c.is_ascii_uppercase() {
            let prev = chars[i - 1];
            let next_lower = chars.get(i + 1).is_some_and(|n| n.is_ascii_lowercase());
            if prev.is_ascii_lowercase() || prev.is_ascii_digit() || (prev.is_ascii_uppercase() && next_lower) {
                words.push(std::mem::take(&mut cur));
            }
        }
        cur.push(c);
    }
    if !cur.is_empty() {
        words.push(cur);
    }
    words
}

/// Generate a TypeScript `export interface` from a reviewed `DataTable`.
pub fn to_typescript_interface(table: &DataTable, name: &str) -> String {
    let type_name = sanitize_pascal_type_name(name);
    let plans = analyze_columns(table);
    let mut out = String::new();
    out.push_str("export interface ");
    out.push_str(&type_name);
    out.push_str(" {\n");
    for col in &plans {
        let prop = format_ts_property(&col.header);
        let base_ty = match col.kind {
            ColumnKind::Int | ColumnKind::Float => "number",
            ColumnKind::Bool => "boolean",
            ColumnKind::String => "string",
        };
        out.push_str("  ");
        out.push_str(&prop);
        out.push_str(": ");
        out.push_str(base_ty);
        if col.nullable {
            out.push_str(" | null");
        }
        out.push_str(";\n");
    }
    out.push_str("}\n");
    out
}

// ============================================================================
// Null-safe Dart model generation
// ============================================================================

const DART_RESERVED: &[&str] = &[
    "abstract",
    "as",
    "assert",
    "async",
    "await",
    "base",
    "break",
    "case",
    "catch",
    "class",
    "const",
    "continue",
    "covariant",
    "default",
    "deferred",
    "do",
    "dynamic",
    "else",
    "enum",
    "export",
    "extends",
    "extension",
    "external",
    "factory",
    "false",
    "final",
    "finally",
    "for",
    "function",
    "get",
    "hide",
    "if",
    "implements",
    "import",
    "in",
    "interface",
    "is",
    "late",
    "library",
    "mixin",
    "new",
    "null",
    "of",
    "on",
    "operator",
    "part",
    "required",
    "rethrow",
    "return",
    "sealed",
    "set",
    "show",
    "static",
    "super",
    "switch",
    "sync",
    "this",
    "throw",
    "true",
    "try",
    "type",
    "typedef",
    "var",
    "void",
    "when",
    "while",
    "with",
    "yield",
];

fn to_dart_field_name(header: &str, used: &mut HashSet<String>) -> String {
    let words = split_identifier_words(header);
    let mut base = String::new();
    for (idx, word) in words.iter().enumerate() {
        let mut chars = word.chars();
        if let Some(first) = chars.next() {
            if idx == 0 {
                for lo in first.to_lowercase() {
                    base.push(lo);
                }
            } else {
                for up in first.to_uppercase() {
                    base.push(up);
                }
            }
            for rest in chars {
                for lo in rest.to_lowercase() {
                    base.push(lo);
                }
            }
        }
    }
    if base.is_empty() {
        base.push_str("field");
    } else if base.chars().next().is_some_and(|c| c.is_ascii_digit()) {
        base = format!("field{base}");
    }
    if DART_RESERVED.contains(&base.as_str()) {
        base.push('_');
    }
    let mut candidate = base.clone();
    let mut suffix = 2usize;
    while !used.insert(candidate.clone()) {
        candidate = format!("{base}{suffix}");
        suffix += 1;
    }
    candidate
}

fn escape_dart_string(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for ch in s.chars() {
        match ch {
            '\\' => out.push_str("\\\\"),
            '\'' => out.push_str("\\'"),
            '$' => out.push_str("\\$"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c => out.push(c),
        }
    }
    out
}

/// Generate a null-safe Dart model class with `final` fields, `fromJson`, and `toJson`.
pub fn to_dart_model(table: &DataTable, name: &str) -> String {
    let class_name = sanitize_pascal_type_name(name);
    let plans = analyze_columns(table);
    let mut used_fields = HashSet::new();
    let fields: Vec<(&ColumnPlan, String)> = plans
        .iter()
        .map(|col| (col, to_dart_field_name(&col.header, &mut used_fields)))
        .collect();

    let mut out = String::new();
    out.push_str("class ");
    out.push_str(&class_name);
    out.push_str(" {\n");

    for (col, field) in &fields {
        let base = match col.kind {
            ColumnKind::Int => "int",
            ColumnKind::Float => "double",
            ColumnKind::Bool => "bool",
            ColumnKind::String => "String",
        };
        let suffix = if col.nullable { "?" } else { "" };
        out.push_str(&format!("  final {base}{suffix} {field};\n"));
    }

    out.push('\n');
    if fields.is_empty() {
        out.push_str(&format!("  const {class_name}();\n"));
    } else {
        out.push_str(&format!("  const {class_name}({{\n"));
        for (col, field) in &fields {
            if col.nullable {
                out.push_str(&format!("    this.{field},\n"));
            } else {
                out.push_str(&format!("    required this.{field},\n"));
            }
        }
        out.push_str("  });\n");
    }

    out.push('\n');
    out.push_str(&format!(
        "  factory {class_name}.fromJson(Map<String, dynamic> json) {{\n"
    ));
    out.push_str(&format!("    return {class_name}(\n"));
    for (col, field) in &fields {
        let key = escape_dart_string(&col.header);
        let expr = match (col.kind, col.nullable) {
            (ColumnKind::Int, false) => format!("(json['{key}'] as num).toInt()"),
            (ColumnKind::Int, true) => format!("(json['{key}'] as num?)?.toInt()"),
            (ColumnKind::Float, false) => format!("(json['{key}'] as num).toDouble()"),
            (ColumnKind::Float, true) => format!("(json['{key}'] as num?)?.toDouble()"),
            (ColumnKind::Bool, false) => format!("json['{key}'] as bool"),
            (ColumnKind::Bool, true) => format!("json['{key}'] as bool?"),
            (ColumnKind::String, false) => format!("json['{key}'] as String"),
            (ColumnKind::String, true) => format!("json['{key}'] as String?"),
        };
        out.push_str(&format!("      {field}: {expr},\n"));
    }
    out.push_str("    );\n");
    out.push_str("  }\n\n");

    out.push_str("  Map<String, dynamic> toJson() {\n");
    out.push_str("    return {\n");
    for (col, field) in &fields {
        let key = escape_dart_string(&col.header);
        out.push_str(&format!("      '{key}': {field},\n"));
    }
    out.push_str("    };\n");
    out.push_str("  }\n");
    out.push_str("}\n");
    out
}

// ============================================================================
// PHP associative array generation
// ============================================================================

fn escape_php_string(s: &str) -> String {
    if s.contains('\n') || s.contains('\r') || s.contains('\t') || s.contains('\0') {
        let mut out = String::with_capacity(s.len() + 2);
        out.push('"');
        for ch in s.chars() {
            match ch {
                '\\' => out.push_str("\\\\"),
                '"' => out.push_str("\\\""),
                '$' => out.push_str("\\$"),
                '\n' => out.push_str("\\n"),
                '\r' => out.push_str("\\r"),
                '\t' => out.push_str("\\t"),
                '\0' => out.push_str("\\0"),
                c => out.push(c),
            }
        }
        out.push('"');
        out
    } else {
        let mut out = String::with_capacity(s.len() + 2);
        out.push('\'');
        for ch in s.chars() {
            match ch {
                '\\' => out.push_str("\\\\"),
                '\'' => out.push_str("\\'"),
                c => out.push(c),
            }
        }
        out.push('\'');
        out
    }
}

fn format_php_value(cell: &str, kind: ColumnKind) -> String {
    if cell.is_empty() {
        return "null".into();
    }
    let trimmed = cell.trim();
    match kind {
        ColumnKind::Bool if matches!(trimmed, "true" | "false") => trimmed.into(),
        ColumnKind::Int if trimmed.parse::<i64>().is_ok() => trimmed.into(),
        ColumnKind::Float if trimmed.parse::<f64>().ok().is_some_and(f64::is_finite) => trimmed.into(),
        _ => escape_php_string(cell),
    }
}

/// Generate a PHP `<?php return [ ... ];` array literal from a reviewed `DataTable`.
pub fn to_php_array(table: &DataTable) -> String {
    let plans = analyze_columns(table);
    let mut out = String::from("<?php\n\nreturn [\n");
    for row in &table.rows {
        out.push_str("    [\n");
        for (idx, col) in plans.iter().enumerate() {
            let cell = row.cells.get(idx).map(String::as_str).unwrap_or("");
            let key = escape_php_string(&col.header);
            let val = format_php_value(cell, col.kind);
            out.push_str(&format!("        {key} => {val},\n"));
        }
        out.push_str("    ],\n");
    }
    out.push_str("];\n");
    out
}

// ============================================================================
// SQL INSERT statement generation (dialect-aware, never executed)
// ============================================================================

fn quote_sql_ident(ident: &str, dialect: SqlDialect) -> String {
    let clean = if ident.is_empty() { "records" } else { ident };
    match dialect {
        SqlDialect::Postgres | SqlDialect::Sqlite => {
            format!("\"{}\"", clean.replace('"', "\"\""))
        }
        SqlDialect::Mysql => {
            format!("`{}`", clean.replace('`', "``"))
        }
    }
}

fn escape_sql_simple_segment(seg: &str, dialect: SqlDialect) -> String {
    let mut out = String::with_capacity(seg.len() + 2);
    out.push('\'');
    for ch in seg.chars() {
        match ch {
            '\'' => out.push_str("''"),
            '\\' if dialect == SqlDialect::Mysql => out.push_str("\\\\"),
            c => out.push(c),
        }
    }
    out.push('\'');
    out
}

fn format_sql_string(s: &str, dialect: SqlDialect) -> String {
    if !s.contains('\n') && !s.contains('\r') && !s.contains('\0') {
        return escape_sql_simple_segment(s, dialect);
    }
    // Split around newline/CR/NUL control characters so each INSERT stays a safe single line.
    let mut parts: Vec<String> = Vec::new();
    let mut buf = String::new();
    let char_fn = match dialect {
        SqlDialect::Postgres => "CHR",
        SqlDialect::Sqlite => "char",
        SqlDialect::Mysql => "CHAR",
    };
    for ch in s.chars() {
        if matches!(ch, '\n' | '\r' | '\0') {
            if !buf.is_empty() {
                parts.push(escape_sql_simple_segment(&buf, dialect));
                buf.clear();
            }
            parts.push(format!("{char_fn}({})", ch as u32));
        } else {
            buf.push(ch);
        }
    }
    if !buf.is_empty() {
        parts.push(escape_sql_simple_segment(&buf, dialect));
    }
    if parts.is_empty() {
        return "''".into();
    }
    match dialect {
        SqlDialect::Postgres | SqlDialect::Sqlite => parts.join(" || "),
        SqlDialect::Mysql => format!("CONCAT({})", parts.join(", ")),
    }
}

fn format_sql_value(cell: &str, kind: ColumnKind, dialect: SqlDialect) -> String {
    if cell.is_empty() {
        return "NULL".into();
    }
    let trimmed = cell.trim();
    match kind {
        ColumnKind::Bool if trimmed == "true" => "TRUE".into(),
        ColumnKind::Bool if trimmed == "false" => "FALSE".into(),
        ColumnKind::Int if trimmed.parse::<i64>().is_ok() => trimmed.into(),
        ColumnKind::Float if trimmed.parse::<f64>().ok().is_some_and(f64::is_finite) => trimmed.into(),
        _ => format_sql_string(cell, dialect),
    }
}

/// Generate dialect-specific SQL `INSERT INTO` statements from a reviewed `DataTable`.
pub fn to_sql_inserts(table: &DataTable, table_name: &str, dialect: SqlDialect) -> String {
    let plans = analyze_columns(table);
    if plans.is_empty() || table.rows.is_empty() {
        return String::new();
    }
    let quoted_table = quote_sql_ident(table_name, dialect);
    let quoted_cols: Vec<String> = plans.iter().map(|c| quote_sql_ident(&c.header, dialect)).collect();
    let col_list = quoted_cols.join(", ");

    let mut out = String::new();
    for row in &table.rows {
        let values: Vec<String> = plans
            .iter()
            .enumerate()
            .map(|(idx, col)| {
                let cell = row.cells.get(idx).map(String::as_str).unwrap_or("");
                format_sql_value(cell, col.kind, dialect)
            })
            .collect();
        out.push_str(&format!(
            "INSERT INTO {quoted_table} ({col_list}) VALUES ({});\n",
            values.join(", ")
        ));
    }
    out
}

/// Convenience helper: return a sorted map of all four code outputs for previewing at once.
pub fn generate_all_previews(table: &DataTable, name: &str, dialect: SqlDialect) -> BTreeMap<&'static str, String> {
    let mut map = BTreeMap::new();
    map.insert("typescript", to_typescript_interface(table, name));
    map.insert("dart", to_dart_model(table, name));
    map.insert("php", to_php_array(table));
    map.insert("sql", to_sql_inserts(table, name, dialect));
    map
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample_table() -> DataTable {
        let json = r#"[
            {"id": 1, "full-name": "O'Reilly", "class": "admin", "default": true, "score": 98.5, "note": "line1\nline2", "in": "quoted \"text\""},
            {"id": 2, "full-name": "Ada", "class": null, "default": false, "score": null, "note": "", "in": "path\\file"}
        ]"#;
        table_from_json_records(json).unwrap()
    }

    #[test]
    fn exact_json_codegen_keeps_large_ids_and_refuses_duplicate_fields() {
        let table = table_from_json_records(r#"[{"id":1234567890123456789012345}]"#).unwrap();
        assert_eq!(table.rows[0].cells[0], "1234567890123456789012345");
        assert!(table_from_json_records(r#"[{"id":1,"id":2}]"#).is_err());
    }

    #[test]
    fn typescript_infers_types_nullability_and_quotes_reserved_or_invalid_names() {
        let table = sample_table();
        let ts = to_typescript_interface(&table, "user_profile");
        assert!(ts.contains("export interface UserProfile {"));
        assert!(ts.contains("  id: number;"));
        assert!(ts.contains("  \"full-name\": string;"));
        assert!(ts.contains("  \"class\": string | null;"));
        assert!(ts.contains("  \"default\": boolean;"));
        assert!(ts.contains("  score: number | null;"));
        assert!(ts.contains("  note: string | null;"));
        assert!(ts.contains("  \"in\": string;"));
    }

    #[test]
    fn dart_model_escapes_reserved_words_and_supports_null_safety() {
        let table = sample_table();
        let dart = to_dart_model(&table, "user_profile");
        assert!(dart.contains("class UserProfile {"));
        assert!(dart.contains("  final int id;"));
        assert!(dart.contains("  final String fullName;"));
        assert!(dart.contains("  final String? class_;"));
        assert!(dart.contains("  final bool default_;"));
        assert!(dart.contains("  final double? score;"));
        assert!(dart.contains("  final String in_;"));
        assert!(dart.contains("    required this.id,"));
        assert!(dart.contains("    this.class_,"));
        assert!(dart.contains("factory UserProfile.fromJson(Map<String, dynamic> json)"));
        assert!(dart.contains("class_: json['class'] as String?,"));
        assert!(dart.contains("'full-name': fullName,"));
    }

    #[test]
    fn php_array_escapes_quotes_backslashes_newlines_and_nulls() {
        let table = sample_table();
        let php = to_php_array(&table);
        assert!(php.starts_with("<?php\n\nreturn [\n"));
        assert!(php.contains("'id' => 1,"));
        assert!(php.contains("'full-name' => 'O\\'Reilly',"));
        assert!(php.contains("'class' => null,"));
        assert!(php.contains("'default' => true,"));
        assert!(php.contains("'note' => \"line1\\nline2\","));
        assert!(php.contains("'in' => 'path\\\\file',"));
    }

    #[test]
    fn sql_inserts_handle_dialects_embedded_quotes_newlines_and_nulls() {
        let table = sample_table();
        let pg = to_sql_inserts(&table, "users", SqlDialect::Postgres);
        assert!(pg.contains("INSERT INTO \"users\" ("));
        for c in ["id", "full-name", "class", "default", "score", "note", "in"] {
            assert!(pg.contains(&format!("\"{c}\"")), "{c}");
        }
        assert!(pg.contains("'O''Reilly'"));
        assert!(pg.contains("'line1' || CHR(10) || 'line2'"));
        assert!(pg.contains("NULL"));
        assert!(pg.contains("'quoted \"text\"'"));
        assert_eq!(pg.lines().count(), 2);

        let mysql = to_sql_inserts(&table, "my`users", SqlDialect::Mysql);
        assert!(mysql.contains("INSERT INTO `my``users` ("));
        assert!(mysql.contains("`full-name`"));
        assert!(mysql.contains("CONCAT('line1', CHAR(10), 'line2')"));
        assert!(mysql.contains("'path\\\\file'"));

        let sqlite = to_sql_inserts(&table, "users", SqlDialect::Sqlite);
        assert!(sqlite.contains("INSERT INTO \"users\""));
        assert!(sqlite.contains("'line1' || char(10) || 'line2'"));
    }

    #[test]
    fn leading_zeros_and_long_ids_stay_strings() {
        let json = r#"[{"zip": "00742", "account_id": "123456789012345678"}]"#;
        let table = table_from_json_records(json).unwrap();
        let ts = to_typescript_interface(&table, "Account");
        assert!(ts.contains("  zip: string;"));
        assert!(ts.contains("  account_id: string;"));
        let sql = to_sql_inserts(&table, "accounts", SqlDialect::Postgres);
        assert!(sql.contains("'00742'") && sql.contains("'123456789012345678'"));
    }
}
