//! Structured format validation, formatting, minification, and offline conversion
//! between JSON, YAML, TOML, and XML with exact 1-based line/column diagnostics.

use ff_core::{FfError, Result, Warning};
use serde::{Deserialize, Serialize};
use serde_json::{Map, Number, Value};
use std::collections::HashSet;

/// Upper bound on text size processed in memory to protect against hostile inputs.
const MAX_INPUT_BYTES: usize = 32 * 1024 * 1024;
/// Upper bound on container nesting depth across JSON, YAML, TOML, and XML.
const MAX_DEPTH: usize = 128;
/// Upper bound on XML nodes parsed by `roxmltree`.
const MAX_XML_NODES: u32 = 250_000;
/// Largest exact integer representable in IEEE-754 double precision (`2^53 - 1`).
const MAX_SAFE_INT: i64 = 9_007_199_254_740_991;
const MIN_SAFE_INT: i64 = -9_007_199_254_740_991;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum StructuredFormat {
    Json,
    Xml,
    Yaml,
    Toml,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PositionError {
    pub line: usize,
    pub column: usize,
    pub message: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ValidationResult {
    pub valid: bool,
    pub error: Option<PositionError>,
    pub warnings: Vec<Warning>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ConversionOutput {
    pub output: String,
    pub warnings: Vec<Warning>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DuplicateKey {
    pub path: String,
    pub key: String,
    pub line: usize,
    pub column: usize,
}

fn check_size(input: &str) -> Result<()> {
    if input.len() > MAX_INPUT_BYTES {
        return Err(FfError::invalid(format!(
            "input exceeds the {} MiB limit",
            MAX_INPUT_BYTES / (1024 * 1024)
        )));
    }
    Ok(())
}

/// Convert a UTF-8 byte offset in `input` to a 1-based `(line, column)` pair (counting Unicode scalar values).
pub fn byte_offset_to_line_col(input: &str, offset: usize) -> (usize, usize) {
    let clamped = offset.min(input.len());
    let mut line = 1usize;
    let mut col = 1usize;
    let mut chars = input.char_indices().peekable();
    while let Some((idx, ch)) = chars.next() {
        if idx >= clamped {
            break;
        }
        if ch == '\r' {
            if let Some(&(next_idx, '\n')) = chars.peek() {
                if next_idx < clamped {
                    chars.next();
                }
            }
            line += 1;
            col = 1;
        } else if ch == '\n' {
            line += 1;
            col = 1;
        } else {
            col += 1;
        }
    }
    (line, col)
}

// ============================================================================
// JSON scanning, duplicate-key detection, validation, formatting, minifying
// ============================================================================

/// Scan JSON text strictly per RFC 8259 to detect duplicate object keys before conversion
/// and report exact 1-based line and column error positions.
pub fn detect_duplicate_json_keys(input: &str) -> std::result::Result<Vec<DuplicateKey>, PositionError> {
    if input.len() > MAX_INPUT_BYTES {
        return Err(PositionError {
            line: 1,
            column: 1,
            message: format!("input exceeds the {} MiB limit", MAX_INPUT_BYTES / (1024 * 1024)),
        });
    }
    scan_json(input, false).map(|(_, duplicates)| duplicates)
}

/// Keep each number as written. Object keys and strings compare by decoded value.
pub(crate) enum ExactJson<'a> {
    Null,
    Bool(bool),
    String(String),
    Number(&'a str),
    Array(Vec<ExactJson<'a>>, &'a str),
    Object(std::collections::BTreeMap<String, ExactJson<'a>>, &'a str),
}

/// The caller checks its input budget. Refuse duplicates before creating a map that would erase one.
pub(crate) fn unique_json(input: &str, retain: bool) -> Result<ExactJson<'_>> {
    let (value, duplicates) = scan_json(input, retain).map_err(|e| {
        FfError::invalid(format!(
            "JSON error at line {}, column {}: {}",
            e.line, e.column, e.message
        ))
    })?;
    if let Some(first) = duplicates.first() {
        return Err(FfError::invalid(format!(
            "Duplicate JSON field at line {}, column {}. Give each field a unique name.",
            first.line, first.column
        )));
    }
    Ok(value)
}

fn scan_json(input: &str, retain: bool) -> std::result::Result<(ExactJson<'_>, Vec<DuplicateKey>), PositionError> {
    let mut scanner = JsonScanner::new(input);
    scanner.retain = retain;
    scanner.skip_ws();
    if scanner.is_eof() {
        return Err(scanner.err("empty JSON input"));
    }
    let value = scanner.parse_value("$", 0)?;
    scanner.skip_ws();
    if !scanner.is_eof() {
        return Err(scanner.err("unexpected trailing characters after JSON value"));
    }
    Ok((value, scanner.duplicates))
}

struct JsonScanner<'a> {
    src: &'a str,
    bytes: &'a [u8],
    pos: usize,
    line: usize,
    col: usize,
    duplicates: Vec<DuplicateKey>,
    retain: bool,
}

impl<'a> JsonScanner<'a> {
    fn new(src: &'a str) -> Self {
        Self {
            src,
            bytes: src.as_bytes(),
            pos: 0,
            line: 1,
            col: 1,
            duplicates: Vec::new(),
            retain: false,
        }
    }

    fn is_eof(&self) -> bool {
        self.pos >= self.bytes.len()
    }

    fn peek(&self) -> Option<u8> {
        self.bytes.get(self.pos).copied()
    }

    fn bump_ascii(&mut self) -> Option<u8> {
        let b = self.peek()?;
        self.pos += 1;
        if b == b'\r' {
            if self.peek() == Some(b'\n') {
                self.pos += 1;
            }
            self.line += 1;
            self.col = 1;
        } else if b == b'\n' {
            self.line += 1;
            self.col = 1;
        } else {
            self.col += 1;
        }
        Some(b)
    }

    fn bump_char(&mut self) -> Option<char> {
        let rest = self.src.get(self.pos..)?;
        let ch = rest.chars().next()?;
        self.pos += ch.len_utf8();
        if ch == '\r' {
            if self.peek() == Some(b'\n') {
                self.pos += 1;
            }
            self.line += 1;
            self.col = 1;
        } else if ch == '\n' {
            self.line += 1;
            self.col = 1;
        } else {
            self.col += 1;
        }
        Some(ch)
    }

    fn err(&self, msg: impl Into<String>) -> PositionError {
        PositionError {
            line: self.line,
            column: self.col,
            message: msg.into(),
        }
    }

    fn skip_ws(&mut self) {
        while let Some(b) = self.peek() {
            if matches!(b, b' ' | b'\t' | b'\r' | b'\n') {
                self.bump_ascii();
            } else {
                break;
            }
        }
    }

    fn parse_value(&mut self, path: &str, depth: usize) -> std::result::Result<ExactJson<'a>, PositionError> {
        if depth > MAX_DEPTH {
            return Err(self.err(format!("JSON nesting depth exceeds {MAX_DEPTH}")));
        }
        self.skip_ws();
        let Some(b) = self.peek() else {
            return Err(self.err("unexpected end of JSON input"));
        };
        match b {
            b'{' => self.parse_object(path, depth + 1),
            b'[' => self.parse_array(path, depth + 1),
            b'"' => self.parse_string().map(ExactJson::String),
            b't' => self.expect_literal("true").map(|()| ExactJson::Bool(true)),
            b'f' => self.expect_literal("false").map(|()| ExactJson::Bool(false)),
            b'n' => self.expect_literal("null").map(|()| ExactJson::Null),
            b'-' | b'0'..=b'9' => {
                let start = self.pos;
                self.parse_number()?;
                Ok(ExactJson::Number(&self.src[start..self.pos]))
            }
            _ => Err(self.err(format!("unexpected character '{}'", self.peek_char_display()))),
        }
    }

    fn peek_char_display(&self) -> String {
        self.src
            .get(self.pos..)
            .and_then(|s| s.chars().next())
            .map(|c| c.escape_default().to_string())
            .unwrap_or_else(|| "EOF".into())
    }

    fn expect_literal(&mut self, lit: &str) -> std::result::Result<(), PositionError> {
        for expected in lit.bytes() {
            match self.peek() {
                Some(b) if b == expected => {
                    self.bump_ascii();
                }
                _ => return Err(self.err(format!("expected '{lit}'"))),
            }
        }
        Ok(())
    }

    fn parse_object(&mut self, path: &str, depth: usize) -> std::result::Result<ExactJson<'a>, PositionError> {
        let start = self.pos;
        let mut map = std::collections::BTreeMap::new();
        self.bump_ascii(); // '{'
        self.skip_ws();
        if self.peek() == Some(b'}') {
            self.bump_ascii();
            return Ok(ExactJson::Object(map, &self.src[start..self.pos]));
        }
        let mut seen: HashSet<String> = HashSet::new();
        loop {
            self.skip_ws();
            if self.peek() != Some(b'"') {
                return Err(self.err("expected string key in JSON object"));
            }
            let key_line = self.line;
            let key_col = self.col;
            let key = self.parse_string()?;
            let child_path = format!("{path}.{key}");
            if (self.retain && map.contains_key(&key)) || (!self.retain && !seen.insert(key.clone())) {
                self.duplicates.push(DuplicateKey {
                    path: child_path.clone(),
                    key: key.clone(),
                    line: key_line,
                    column: key_col,
                });
            }
            self.skip_ws();
            if self.peek() != Some(b':') {
                return Err(self.err("expected ':' after object key"));
            }
            self.bump_ascii();
            let value = self.parse_value(&child_path, depth)?;
            if self.retain {
                map.insert(key, value);
            }
            self.skip_ws();
            match self.peek() {
                Some(b',') => {
                    self.bump_ascii();
                }
                Some(b'}') => {
                    self.bump_ascii();
                    return Ok(ExactJson::Object(map, &self.src[start..self.pos]));
                }
                _ => return Err(self.err("expected ',' or '}' in JSON object")),
            }
        }
    }

    fn parse_array(&mut self, path: &str, depth: usize) -> std::result::Result<ExactJson<'a>, PositionError> {
        let start = self.pos;
        let mut items = Vec::new();
        self.bump_ascii(); // '['
        self.skip_ws();
        if self.peek() == Some(b']') {
            self.bump_ascii();
            return Ok(ExactJson::Array(items, &self.src[start..self.pos]));
        }
        let mut idx = 0usize;
        loop {
            let child_path = format!("{path}[{idx}]");
            let value = self.parse_value(&child_path, depth)?;
            if self.retain {
                items.push(value);
            }
            idx += 1;
            self.skip_ws();
            match self.peek() {
                Some(b',') => {
                    self.bump_ascii();
                }
                Some(b']') => {
                    self.bump_ascii();
                    return Ok(ExactJson::Array(items, &self.src[start..self.pos]));
                }
                _ => return Err(self.err("expected ',' or ']' in JSON array")),
            }
        }
    }

    fn parse_string(&mut self) -> std::result::Result<String, PositionError> {
        self.bump_ascii(); // '"'
        let mut out = String::new();
        while let Some(ch) = self.bump_char() {
            match ch {
                '"' => return Ok(out),
                '\\' => {
                    let Some(esc) = self.bump_char() else {
                        return Err(self.err("unterminated escape sequence in string"));
                    };
                    match esc {
                        '"' => out.push('"'),
                        '\\' => out.push('\\'),
                        '/' => out.push('/'),
                        'b' => out.push('\u{0008}'),
                        'f' => out.push('\u{000C}'),
                        'n' => out.push('\n'),
                        'r' => out.push('\r'),
                        't' => out.push('\t'),
                        'u' => {
                            let code = self.parse_hex4()?;
                            if (0xD800..=0xDBFF).contains(&code) {
                                // High surrogate must be followed by \uXXXX low surrogate.
                                if self.peek() != Some(b'\\') {
                                    return Err(self.err("unpaired high surrogate in JSON string"));
                                }
                                self.bump_ascii();
                                if self.bump_char() != Some('u') {
                                    return Err(self.err("expected \\u low surrogate after high surrogate"));
                                }
                                let low = self.parse_hex4()?;
                                if !(0xDC00..=0xDFFF).contains(&low) {
                                    return Err(self.err("invalid low surrogate in JSON string"));
                                }
                                let combined = 0x10000 + (((code as u32 - 0xD800) << 10) | (low as u32 - 0xDC00));
                                let Some(decoded) = char::from_u32(combined) else {
                                    return Err(self.err("invalid Unicode scalar from surrogate pair"));
                                };
                                out.push(decoded);
                            } else if (0xDC00..=0xDFFF).contains(&code) {
                                return Err(self.err("unexpected lone low surrogate in JSON string"));
                            } else {
                                let Some(decoded) = char::from_u32(code as u32) else {
                                    return Err(self.err("invalid Unicode code point"));
                                };
                                out.push(decoded);
                            }
                        }
                        _ => return Err(self.err(format!("invalid JSON escape '\\{esc}'"))),
                    }
                }
                c if (c as u32) < 0x20 => {
                    return Err(self.err("unescaped control character in JSON string"));
                }
                c => out.push(c),
            }
        }
        Err(self.err("unterminated JSON string"))
    }

    fn parse_hex4(&mut self) -> std::result::Result<u16, PositionError> {
        let mut val = 0u16;
        for _ in 0..4 {
            let Some(b) = self.peek() else {
                return Err(self.err("incomplete \\uXXXX escape"));
            };
            let digit = match b {
                b'0'..=b'9' => (b - b'0') as u16,
                b'a'..=b'f' => (b - b'a' + 10) as u16,
                b'A'..=b'F' => (b - b'A' + 10) as u16,
                _ => return Err(self.err("invalid hex digit in \\uXXXX escape")),
            };
            self.bump_ascii();
            val = (val << 4) | digit;
        }
        Ok(val)
    }

    fn parse_number(&mut self) -> std::result::Result<(), PositionError> {
        if self.peek() == Some(b'-') {
            self.bump_ascii();
        }
        match self.peek() {
            Some(b'0') => {
                self.bump_ascii();
            }
            Some(b'1'..=b'9') => {
                self.bump_ascii();
                while matches!(self.peek(), Some(b'0'..=b'9')) {
                    self.bump_ascii();
                }
            }
            _ => return Err(self.err("invalid JSON number")),
        }
        if self.peek() == Some(b'.') {
            self.bump_ascii();
            if !matches!(self.peek(), Some(b'0'..=b'9')) {
                return Err(self.err("expected digit after decimal point"));
            }
            while matches!(self.peek(), Some(b'0'..=b'9')) {
                self.bump_ascii();
            }
        }
        if matches!(self.peek(), Some(b'e' | b'E')) {
            self.bump_ascii();
            if matches!(self.peek(), Some(b'+' | b'-')) {
                self.bump_ascii();
            }
            if !matches!(self.peek(), Some(b'0'..=b'9')) {
                return Err(self.err("expected digit in exponent"));
            }
            while matches!(self.peek(), Some(b'0'..=b'9')) {
                self.bump_ascii();
            }
        }
        Ok(())
    }
}

pub fn validate_json(input: &str) -> ValidationResult {
    let duplicates = match detect_duplicate_json_keys(input) {
        Ok(d) => d,
        Err(err) => {
            return ValidationResult {
                valid: false,
                error: Some(err),
                warnings: Vec::new(),
            };
        }
    };
    let val: Value = match serde_json::from_str(input) {
        Ok(v) => v,
        Err(err) => {
            return ValidationResult {
                valid: false,
                error: Some(PositionError {
                    line: err.line(),
                    column: err.column(),
                    message: err.to_string(),
                }),
                warnings: Vec::new(),
            };
        }
    };
    let mut warnings = duplicate_warnings(&duplicates);
    collect_value_warnings(&val, "$", &mut warnings);
    ValidationResult {
        valid: true,
        error: None,
        warnings,
    }
}

pub fn format_json(input: &str, indent: usize) -> Result<ConversionOutput> {
    check_size(input)?;
    let duplicates = detect_duplicate_json_keys(input).map_err(|e| {
        FfError::invalid(format!(
            "JSON error at line {}, column {}: {}",
            e.line, e.column, e.message
        ))
    })?;
    let val: Value = serde_json::from_str(input)
        .map_err(|e| FfError::invalid(format!("JSON error at line {}, column {}: {e}", e.line(), e.column())))?;
    let mut warnings = duplicate_warnings(&duplicates);
    collect_value_warnings(&val, "$", &mut warnings);
    let output = layout_json(input, indent.clamp(1, 8));
    Ok(ConversionOutput { output, warnings })
}

pub fn minify_json(input: &str) -> Result<ConversionOutput> {
    let result = validate_json(input);
    if let Some(e) = result.error {
        return Err(FfError::invalid(format!(
            "JSON error at line {}, column {}: {}",
            e.line, e.column, e.message
        )));
    }
    Ok(ConversionOutput {
        output: layout_json(input, 0),
        warnings: result.warnings,
    })
}

/// Change only whitespace between tokens of an already validated document.
pub(crate) fn layout_json(input: &str, indent: usize) -> String {
    let mut out = String::with_capacity(input.len());
    let mut depth = 0;
    let mut quoted = false;
    let mut escaped = false;
    let mut previous = ' ';
    for ch in input.chars() {
        if quoted {
            out.push(ch);
            if ch == '"' && !escaped {
                quoted = false;
            }
            escaped = ch == '\\' && !escaped;
            continue;
        }
        if ch.is_ascii_whitespace() {
            continue;
        }
        let closing = matches!(ch, ']' | '}');
        if closing {
            depth -= 1;
        }
        if indent > 0 {
            if previous == ':' {
                out.push(' ');
            } else if previous == ',' || (matches!(previous, '{' | '[') != closing) {
                out.push('\n');
                out.extend(std::iter::repeat_n(' ', indent * depth));
            }
        }
        if matches!(ch, '[' | '{') {
            depth += 1;
        }
        quoted = ch == '"';
        out.push(ch);
        previous = ch;
    }
    out
}

fn duplicate_warnings(duplicates: &[DuplicateKey]) -> Vec<Warning> {
    duplicates
        .iter()
        .map(|d| {
            Warning::new(
                "duplicate-key",
                format!(
                    "duplicate key '{}' at {} (line {}, column {}); readers may keep only the last value",
                    d.key, d.path, d.line, d.column
                ),
            )
        })
        .collect()
}

fn collect_value_warnings(val: &Value, path: &str, warnings: &mut Vec<Warning>) {
    match val {
        Value::Number(n) => {
            if let Some(i) = n.as_i64() {
                if !(MIN_SAFE_INT..=MAX_SAFE_INT).contains(&i) {
                    warnings.push(Warning::new(
                        "int64-precision-loss",
                        format!("integer {i} at {path} exceeds IEEE-754 53-bit exact precision"),
                    ));
                }
            } else if let Some(u) = n.as_u64() {
                if u > MAX_SAFE_INT as u64 {
                    warnings.push(Warning::new(
                        "int64-precision-loss",
                        format!("integer {u} at {path} exceeds IEEE-754 53-bit exact precision"),
                    ));
                }
            }
        }
        Value::Array(items) => {
            let mut kinds: HashSet<&'static str> = HashSet::new();
            for (idx, item) in items.iter().enumerate() {
                let k = match item {
                    Value::Null => "null",
                    Value::Bool(_) => "boolean",
                    Value::Number(_) => "number",
                    Value::String(_) => "string",
                    Value::Array(_) => "array",
                    Value::Object(_) => "object",
                };
                kinds.insert(k);
                collect_value_warnings(item, &format!("{path}[{idx}]"), warnings);
            }
            if kinds.len() > 1 {
                let mut sorted: Vec<&str> = kinds.into_iter().collect();
                sorted.sort_unstable();
                warnings.push(Warning::new(
                    "heterogeneous-array",
                    format!(
                        "array at {path} mixes multiple types ({}); check target format compatibility",
                        sorted.join(", ")
                    ),
                ));
            }
        }
        Value::Object(map) => {
            for (k, v) in map {
                collect_value_warnings(v, &format!("{path}.{k}"), warnings);
            }
        }
        _ => {}
    }
}

// ============================================================================
// XML validation, DTD/entity rejection, formatting, minifying
// ============================================================================

/// Reject `<!DOCTYPE` and `<!ENTITY` declarations anywhere outside XML comments and CDATA sections.
fn find_forbidden_xml_declaration(input: &str) -> Option<(usize, &'static str)> {
    let bytes = input.as_bytes();
    let mut i = 0usize;
    while i < bytes.len() {
        if bytes.get(i..i + 4) == Some(b"<!--") {
            if let Some(end) = input.get(i + 4..).and_then(|s| s.find("-->")) {
                i += 4 + end + 3;
                continue;
            }
            break;
        }
        if bytes.get(i..i + 9) == Some(b"<![CDATA[") {
            if let Some(end) = input.get(i + 9..).and_then(|s| s.find("]]>")) {
                i += 9 + end + 3;
                continue;
            }
            break;
        }
        if bytes.get(i) == Some(&b'<') && bytes.get(i + 1) == Some(&b'!') {
            if let Some(slice) = input.get(i + 2..) {
                let upper_prefix: String = slice.chars().take(7).collect::<String>().to_ascii_uppercase();
                if upper_prefix.starts_with("DOCTYPE") {
                    return Some((i, "external or inline XML <!DOCTYPE declarations are not allowed"));
                }
                if upper_prefix.starts_with("ENTITY") {
                    return Some((i, "XML <!ENTITY declarations are not allowed"));
                }
            }
        }
        let step = input.get(i..).and_then(|s| s.chars().next()).map_or(1, char::len_utf8);
        i += step;
    }
    None
}

pub(super) fn parse_xml_safe(input: &str) -> std::result::Result<roxmltree::Document<'_>, PositionError> {
    if input.len() > MAX_INPUT_BYTES {
        return Err(PositionError {
            line: 1,
            column: 1,
            message: format!("input exceeds the {} MiB limit", MAX_INPUT_BYTES / (1024 * 1024)),
        });
    }
    if let Some((offset, msg)) = find_forbidden_xml_declaration(input) {
        let (line, column) = byte_offset_to_line_col(input, offset);
        return Err(PositionError {
            line,
            column,
            message: msg.into(),
        });
    }
    let opts = roxmltree::ParsingOptions {
        allow_dtd: false,
        nodes_limit: MAX_XML_NODES,
        ..roxmltree::ParsingOptions::default()
    };
    roxmltree::Document::parse_with_options(input, opts).map_err(|err| {
        let pos = err.pos();
        PositionError {
            line: pos.row as usize,
            column: pos.col as usize,
            message: err.to_string(),
        }
    })
}

pub fn validate_xml(input: &str) -> ValidationResult {
    match parse_xml_safe(input) {
        Ok(_) => ValidationResult {
            valid: true,
            error: None,
            warnings: Vec::new(),
        },
        Err(err) => ValidationResult {
            valid: false,
            error: Some(err),
            warnings: Vec::new(),
        },
    }
}

pub fn format_xml(input: &str, indent: usize) -> Result<ConversionOutput> {
    check_size(input)?;
    let doc = parse_xml_safe(input).map_err(|e| {
        FfError::invalid(format!(
            "XML error at line {}, column {}: {}",
            e.line, e.column, e.message
        ))
    })?;
    let mut out = String::new();
    let trimmed = input.trim_start_matches('\u{FEFF}').trim_start();
    if trimmed.starts_with("<?xml") {
        if let Some(end) = trimmed.find("?>") {
            if let Some(decl) = trimmed.get(..end + 2) {
                out.push_str(decl);
                out.push('\n');
            }
        }
    }
    let indent_str = " ".repeat(indent.clamp(1, 8));
    for child in doc.root().children() {
        write_xml_node(&child, &mut out, Some(&indent_str), 0)?;
    }
    let output = out.trim_end_matches('\n').to_string();
    Ok(ConversionOutput {
        output,
        warnings: Vec::new(),
    })
}

pub fn minify_xml(input: &str) -> Result<ConversionOutput> {
    check_size(input)?;
    let doc = parse_xml_safe(input).map_err(|e| {
        FfError::invalid(format!(
            "XML error at line {}, column {}: {}",
            e.line, e.column, e.message
        ))
    })?;
    let mut out = String::new();
    let trimmed = input.trim_start_matches('\u{FEFF}').trim_start();
    if trimmed.starts_with("<?xml") {
        if let Some(end) = trimmed.find("?>") {
            if let Some(decl) = trimmed.get(..end + 2) {
                out.push_str(decl);
            }
        }
    }
    for child in doc.root().children() {
        write_xml_node(&child, &mut out, None, 0)?;
    }
    Ok(ConversionOutput {
        output: out,
        warnings: Vec::new(),
    })
}

fn write_xml_node(node: &roxmltree::Node<'_, '_>, out: &mut String, indent: Option<&str>, depth: usize) -> Result<()> {
    if depth > MAX_DEPTH {
        return Err(FfError::invalid(format!("XML nesting depth exceeds {MAX_DEPTH}")));
    }
    match node.node_type() {
        roxmltree::NodeType::Element => {
            if let Some(ind) = indent {
                for _ in 0..depth {
                    out.push_str(ind);
                }
            }
            let tag = qualified_tag_name(node);
            out.push('<');
            out.push_str(&tag);

            // Emit namespace declarations introduced on this element.
            let parent_ns: Vec<(Option<&str>, &str)> = node
                .parent()
                .filter(|p| p.is_element())
                .map(|p| p.namespaces().map(|ns| (ns.name(), ns.uri())).collect())
                .unwrap_or_default();
            for ns in node.namespaces() {
                if !parent_ns.iter().any(|&(n, u)| n == ns.name() && u == ns.uri()) {
                    match ns.name() {
                        Some(prefix) => {
                            out.push_str(" xmlns:");
                            out.push_str(prefix);
                        }
                        None => out.push_str(" xmlns"),
                    }
                    out.push_str("=\"");
                    push_xml_escaped_attr(out, ns.uri());
                    out.push('"');
                }
            }

            for attr in node.attributes() {
                out.push(' ');
                if let Some(ns_uri) = attr.namespace() {
                    if let Some(prefix) = node.lookup_prefix(ns_uri) {
                        out.push_str(prefix);
                        out.push(':');
                    }
                }
                out.push_str(attr.name());
                out.push_str("=\"");
                push_xml_escaped_attr(out, attr.value());
                out.push('"');
            }

            let meaningful_children: Vec<roxmltree::Node<'_, '_>> = node
                .children()
                .filter(|c| match c.node_type() {
                    roxmltree::NodeType::Text => c.text().is_some_and(|t| !t.trim().is_empty()),
                    roxmltree::NodeType::Comment => indent.is_some(),
                    _ => true,
                })
                .collect();

            if meaningful_children.is_empty() {
                out.push_str("/>");
                if indent.is_some() {
                    out.push('\n');
                }
                return Ok(());
            }

            out.push('>');
            let single_text =
                meaningful_children.len() == 1 && meaningful_children[0].node_type() == roxmltree::NodeType::Text;
            if single_text {
                if let Some(t) = meaningful_children[0].text() {
                    push_xml_escaped_text(out, t);
                }
                out.push_str("</");
                out.push_str(&tag);
                out.push('>');
                if indent.is_some() {
                    out.push('\n');
                }
                return Ok(());
            }

            if indent.is_some() {
                out.push('\n');
            }
            for child in meaningful_children {
                if child.node_type() == roxmltree::NodeType::Text {
                    if let Some(t) = child.text() {
                        if let Some(ind) = indent {
                            for _ in 0..=depth {
                                out.push_str(ind);
                            }
                            push_xml_escaped_text(out, t.trim());
                            out.push('\n');
                        } else {
                            push_xml_escaped_text(out, t);
                        }
                    }
                } else {
                    write_xml_node(&child, out, indent, depth + 1)?;
                }
            }
            if let Some(ind) = indent {
                for _ in 0..depth {
                    out.push_str(ind);
                }
            }
            out.push_str("</");
            out.push_str(&tag);
            out.push('>');
            if indent.is_some() {
                out.push('\n');
            }
        }
        roxmltree::NodeType::Comment => {
            if let Some(ind) = indent {
                for _ in 0..depth {
                    out.push_str(ind);
                }
                out.push_str("<!--");
                if let Some(t) = node.text() {
                    out.push_str(t);
                }
                out.push_str("-->\n");
            }
        }
        roxmltree::NodeType::PI => {
            if let Some(pi) = node.pi() {
                if let Some(ind) = indent {
                    for _ in 0..depth {
                        out.push_str(ind);
                    }
                }
                out.push_str("<?");
                out.push_str(pi.target);
                if let Some(v) = pi.value {
                    out.push(' ');
                    out.push_str(v);
                }
                out.push_str("?>");
                if indent.is_some() {
                    out.push('\n');
                }
            }
        }
        _ => {}
    }
    Ok(())
}

fn qualified_tag_name(node: &roxmltree::Node<'_, '_>) -> String {
    let tag = node.tag_name();
    if let Some(ns_uri) = tag.namespace() {
        // Only add prefix if the namespace is bound to a non-default prefix.
        let is_default = node.namespaces().any(|ns| ns.name().is_none() && ns.uri() == ns_uri);
        if !is_default {
            if let Some(prefix) = node.lookup_prefix(ns_uri) {
                return format!("{prefix}:{}", tag.name());
            }
        }
    }
    tag.name().to_string()
}

pub(super) fn push_xml_escaped_text(out: &mut String, s: &str) {
    for ch in s.chars() {
        match ch {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            _ => out.push(ch),
        }
    }
}

fn push_xml_escaped_attr(out: &mut String, s: &str) {
    for ch in s.chars() {
        match ch {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&apos;"),
            _ => out.push(ch),
        }
    }
}

// ============================================================================
// Offline YAML parser (mappings, sequences, scalars, flow, multiline, comments)
// and YAML emitter
// ============================================================================

struct YamlLine<'a> {
    line_no: usize,
    indent: usize,
    raw: &'a str,
    content: &'a str,
}

struct YamlParser<'a> {
    lines: Vec<YamlLine<'a>>,
    idx: usize,
    duplicates: Vec<DuplicateKey>,
}

struct InlineMapCtx<'a> {
    line_no: usize,
    map_indent: usize,
    parent_indent: usize,
    path: &'a str,
    depth: usize,
}

fn parse_yaml(input: &str) -> std::result::Result<(Value, Vec<DuplicateKey>), PositionError> {
    if input.len() > MAX_INPUT_BYTES {
        return Err(PositionError {
            line: 1,
            column: 1,
            message: format!("input exceeds the {} MiB limit", MAX_INPUT_BYTES / (1024 * 1024)),
        });
    }
    let mut lines = Vec::new();
    for (i, raw_line) in input.lines().enumerate() {
        let line_no = i + 1;
        let raw = raw_line.strip_suffix('\r').unwrap_or(raw_line);
        let mut indent = 0usize;
        for b in raw.bytes() {
            if b == b' ' {
                indent += 1;
            } else if b == b'\t' {
                return Err(PositionError {
                    line: line_no,
                    column: indent + 1,
                    message: "tabs are not allowed for YAML indentation".into(),
                });
            } else {
                break;
            }
        }
        let content = raw.get(indent..).unwrap_or("");
        lines.push(YamlLine {
            line_no,
            indent,
            raw,
            content,
        });
    }

    let mut parser = YamlParser {
        lines,
        idx: 0,
        duplicates: Vec::new(),
    };
    parser.skip_blank_and_comments();
    // Skip leading document start marker `---` if present.
    if let Some(l) = parser.current() {
        if l.indent == 0 && (l.content == "---" || l.content.starts_with("--- ")) {
            let rest = l.content.strip_prefix("---").unwrap_or("").trim();
            if rest.is_empty() || rest.starts_with('#') {
                parser.idx += 1;
                parser.skip_blank_and_comments();
            }
        }
    }
    if parser.current().is_none() {
        return Ok((Value::Null, parser.duplicates));
    }
    let start_indent = parser.current().map_or(0, |l| l.indent);
    let val = parser.parse_block(start_indent, "$", 0)?;
    parser.skip_blank_and_comments();
    // Allow optional trailing document end marker `...`.
    if let Some(l) = parser.current() {
        if l.indent == 0 && (l.content == "..." || l.content.starts_with("... ")) {
            parser.idx += 1;
            parser.skip_blank_and_comments();
        }
    }
    if let Some(l) = parser.current() {
        return Err(PositionError {
            line: l.line_no,
            column: l.indent + 1,
            message: "unexpected content after YAML document".into(),
        });
    }
    Ok((val, parser.duplicates))
}

impl<'a> YamlParser<'a> {
    fn current(&self) -> Option<&YamlLine<'a>> {
        self.lines.get(self.idx)
    }

    fn skip_blank_and_comments(&mut self) {
        while let Some(l) = self.current() {
            let t = l.content.trim();
            if t.is_empty() || t.starts_with('#') {
                self.idx += 1;
            } else {
                break;
            }
        }
    }

    fn parse_block(
        &mut self,
        min_indent: usize,
        path: &str,
        depth: usize,
    ) -> std::result::Result<Value, PositionError> {
        if depth > MAX_DEPTH {
            let line = self.current().map_or(1, |l| l.line_no);
            return Err(PositionError {
                line,
                column: 1,
                message: format!("YAML nesting depth exceeds {MAX_DEPTH}"),
            });
        }
        self.skip_blank_and_comments();
        let Some(line) = self.current() else {
            return Ok(Value::Null);
        };
        if line.indent < min_indent {
            return Ok(Value::Null);
        }
        let block_indent = line.indent;
        let content = line.content;
        let line_no = line.line_no;

        if is_seq_item(content) {
            return self.parse_sequence(block_indent, path, depth + 1);
        }
        if content.starts_with('[') || content.starts_with('{') {
            self.idx += 1;
            let stripped = strip_yaml_comment(content);
            return parse_flow_value(
                stripped,
                line_no,
                block_indent + 1,
                path,
                &mut self.duplicates,
                depth + 1,
            );
        }
        if split_mapping_entry(content).is_some() {
            return self.parse_mapping(block_indent, path, depth + 1);
        }
        self.idx += 1;
        parse_yaml_scalar(content, line_no, block_indent + 1)
    }

    fn parse_sequence(&mut self, indent: usize, path: &str, depth: usize) -> std::result::Result<Value, PositionError> {
        let mut items = Vec::new();
        loop {
            self.skip_blank_and_comments();
            let Some(line) = self.current() else {
                break;
            };
            if line.indent < indent {
                break;
            }
            if line.indent > indent {
                return Err(PositionError {
                    line: line.line_no,
                    column: line.indent + 1,
                    message: "unexpected indentation inside YAML sequence".into(),
                });
            }
            if !is_seq_item(line.content) {
                break;
            }
            let line_no = line.line_no;
            let content = line.content;
            let item_path = format!("{path}[{}]", items.len());
            let after_dash = content.strip_prefix('-').unwrap_or("");
            let trimmed_after = after_dash.trim_start_matches(' ');
            let inline_col_indent = indent + 1 + (after_dash.len() - trimmed_after.len());
            self.idx += 1;

            let cleaned = strip_yaml_comment(trimmed_after).trim();
            let val = if cleaned.is_empty() {
                self.skip_blank_and_comments();
                if self.current().is_some_and(|next| next.indent > indent) {
                    let next_indent = self.current().map_or(indent + 1, |n| n.indent);
                    self.parse_block(next_indent, &item_path, depth + 1)?
                } else {
                    Value::Null
                }
            } else if is_block_scalar_header(cleaned) {
                self.parse_block_scalar(cleaned, indent, line_no)?
            } else if is_seq_item(trimmed_after) {
                // Nested inline sequence `- - item`.
                self.parse_inline_sequence(trimmed_after, line_no, inline_col_indent, &item_path, depth + 1)?
            } else if let Some((k_raw, v_raw)) = split_mapping_entry(trimmed_after) {
                // Inline mapping inside sequence item: `- key: val` followed by sibling keys at `inline_col_indent`.
                let ctx = InlineMapCtx {
                    line_no,
                    map_indent: inline_col_indent,
                    parent_indent: indent,
                    path: &item_path,
                    depth: depth + 1,
                };
                self.parse_inline_mapping(k_raw, v_raw, ctx)?
            } else if cleaned.starts_with('[') || cleaned.starts_with('{') {
                parse_flow_value(
                    cleaned,
                    line_no,
                    inline_col_indent + 1,
                    &item_path,
                    &mut self.duplicates,
                    depth + 1,
                )?
            } else {
                parse_yaml_scalar(trimmed_after, line_no, inline_col_indent + 1)?
            };
            items.push(val);
        }
        Ok(Value::Array(items))
    }

    fn parse_inline_sequence(
        &mut self,
        first_text: &'a str,
        line_no: usize,
        col_indent: usize,
        path: &str,
        depth: usize,
    ) -> std::result::Result<Value, PositionError> {
        if depth > MAX_DEPTH {
            return Err(PositionError {
                line: line_no,
                column: col_indent + 1,
                message: format!("YAML nesting depth exceeds {MAX_DEPTH}"),
            });
        }
        let rest = first_text.strip_prefix('-').unwrap_or("").trim_start_matches(' ');
        let first_val = if strip_yaml_comment(rest).trim().is_empty() {
            Value::Null
        } else {
            parse_yaml_scalar(rest, line_no, col_indent + 3)?
        };
        let mut items = vec![first_val];
        self.skip_blank_and_comments();
        if self
            .current()
            .is_some_and(|n| n.indent == col_indent && is_seq_item(n.content))
        {
            if let Value::Array(mut more) = self.parse_sequence(col_indent, path, depth + 1)? {
                items.append(&mut more);
            }
        }
        Ok(Value::Array(items))
    }

    fn parse_inline_mapping(
        &mut self,
        first_key_raw: &'a str,
        first_val_raw: &'a str,
        ctx: InlineMapCtx<'_>,
    ) -> std::result::Result<Value, PositionError> {
        if ctx.depth > MAX_DEPTH {
            return Err(PositionError {
                line: ctx.line_no,
                column: ctx.map_indent + 1,
                message: format!("YAML nesting depth exceeds {MAX_DEPTH}"),
            });
        }
        let mut map = Map::new();
        let mut seen = HashSet::new();
        let first_key = parse_yaml_key(first_key_raw, ctx.line_no, ctx.map_indent + 1)?;
        let child_path = format!("{}.{first_key}", ctx.path);
        seen.insert(first_key.clone());
        let first_val = self.parse_mapping_value(
            first_val_raw,
            ctx.line_no,
            ctx.map_indent + first_key_raw.len() + 2,
            ctx.parent_indent,
            &child_path,
            ctx.depth + 1,
        )?;
        map.insert(first_key, first_val);
        self.parse_mapping_entries(&mut map, &mut seen, ctx.map_indent, ctx.path, ctx.depth + 1)?;
        Ok(Value::Object(map))
    }

    fn parse_mapping(&mut self, indent: usize, path: &str, depth: usize) -> std::result::Result<Value, PositionError> {
        let mut map = Map::new();
        let mut seen = HashSet::new();
        self.parse_mapping_entries(&mut map, &mut seen, indent, path, depth)?;
        Ok(Value::Object(map))
    }

    fn parse_mapping_entries(
        &mut self,
        map: &mut Map<String, Value>,
        seen: &mut HashSet<String>,
        indent: usize,
        path: &str,
        depth: usize,
    ) -> std::result::Result<(), PositionError> {
        loop {
            self.skip_blank_and_comments();
            let Some(line) = self.current() else {
                break;
            };
            if line.indent < indent {
                break;
            }
            if line.indent > indent {
                return Err(PositionError {
                    line: line.line_no,
                    column: line.indent + 1,
                    message: "unexpected indentation inside YAML mapping".into(),
                });
            }
            if line.content == "..." || line.content == "---" {
                break;
            }
            let line_no = line.line_no;
            let content = line.content;
            let Some((key_raw, val_raw)) = split_mapping_entry(content) else {
                return Err(PositionError {
                    line: line_no,
                    column: indent + 1,
                    message: "expected 'key: value' entry in YAML mapping".into(),
                });
            };
            let key = parse_yaml_key(key_raw, line_no, indent + 1)?;
            let child_path = format!("{path}.{key}");
            if !seen.insert(key.clone()) {
                self.duplicates.push(DuplicateKey {
                    path: child_path.clone(),
                    key: key.clone(),
                    line: line_no,
                    column: indent + 1,
                });
            }
            self.idx += 1;
            let val_col = indent + key_raw.len() + 2;
            let val = self.parse_mapping_value(val_raw, line_no, val_col, indent, &child_path, depth + 1)?;
            map.insert(key, val);
        }
        Ok(())
    }

    fn parse_mapping_value(
        &mut self,
        val_raw: &'a str,
        line_no: usize,
        val_col: usize,
        key_indent: usize,
        path: &str,
        depth: usize,
    ) -> std::result::Result<Value, PositionError> {
        let trimmed = val_raw.trim_start_matches(' ');
        let cleaned = strip_yaml_comment(trimmed).trim();
        if cleaned.is_empty() {
            self.skip_blank_and_comments();
            if let Some(next) = self.current() {
                // YAML allows block sequences at the same indent as their mapping key (`items:\n- a`).
                if next.indent > key_indent || (next.indent == key_indent && is_seq_item(next.content)) {
                    let next_indent = next.indent;
                    return self.parse_block(next_indent, path, depth + 1);
                }
            }
            return Ok(Value::Null);
        }
        if is_block_scalar_header(cleaned) {
            return self.parse_block_scalar(cleaned, key_indent, line_no);
        }
        if cleaned.starts_with('[') || cleaned.starts_with('{') {
            return parse_flow_value(cleaned, line_no, val_col, path, &mut self.duplicates, depth + 1);
        }
        parse_yaml_scalar(trimmed, line_no, val_col)
    }

    fn parse_block_scalar(
        &mut self,
        header: &str,
        parent_indent: usize,
        header_line: usize,
    ) -> std::result::Result<Value, PositionError> {
        let folded = header.starts_with('>');
        let rest = header.get(1..).unwrap_or("");
        let mut chomp = 'c'; // clip
        let mut explicit_indent: Option<usize> = None;
        for ch in rest.chars() {
            match ch {
                '-' | '+' => chomp = ch,
                '1'..='9' => explicit_indent = Some((ch as u8 - b'0') as usize),
                _ => {
                    return Err(PositionError {
                        line: header_line,
                        column: parent_indent + 1,
                        message: format!("invalid YAML block scalar header '{header}'"),
                    });
                }
            }
        }

        let mut raw_lines: Vec<(usize, &str)> = Vec::new();
        let mut content_indent: Option<usize> = explicit_indent.map(|d| parent_indent + d);

        while let Some(l) = self.current() {
            let is_blank = l.raw.trim().is_empty();
            if is_blank {
                raw_lines.push((l.indent, ""));
                self.idx += 1;
                continue;
            }
            let target_indent = match content_indent {
                Some(ci) => ci,
                None => {
                    if l.indent <= parent_indent {
                        break;
                    }
                    content_indent = Some(l.indent);
                    l.indent
                }
            };
            if l.indent < target_indent {
                break;
            }
            let slice = l.raw.get(target_indent..).unwrap_or("");
            raw_lines.push((l.indent, slice));
            self.idx += 1;
        }

        // Count and trim trailing empty lines according to chomping mode.
        let mut trailing_empties = 0usize;
        while raw_lines.last().is_some_and(|(_, s)| s.is_empty()) {
            raw_lines.pop();
            trailing_empties += 1;
        }

        let mut text = String::new();
        if folded {
            for (idx, (_, s)) in raw_lines.iter().enumerate() {
                if idx > 0 {
                    let prev_empty = raw_lines[idx - 1].1.is_empty();
                    if s.is_empty() || prev_empty {
                        text.push('\n');
                    } else {
                        text.push(' ');
                    }
                }
                text.push_str(s);
            }
        } else {
            for (idx, (_, s)) in raw_lines.iter().enumerate() {
                if idx > 0 {
                    text.push('\n');
                }
                text.push_str(s);
            }
        }

        match chomp {
            '-' => {}
            '+' => {
                if !raw_lines.is_empty() {
                    text.push('\n');
                }
                for _ in 0..trailing_empties {
                    text.push('\n');
                }
            }
            _ => {
                if !raw_lines.is_empty() {
                    text.push('\n');
                }
            }
        }
        Ok(Value::String(text))
    }
}

fn is_seq_item(content: &str) -> bool {
    content == "-" || content.starts_with("- ")
}

fn is_block_scalar_header(s: &str) -> bool {
    let mut chars = s.chars();
    let Some(first) = chars.next() else {
        return false;
    };
    if first != '|' && first != '>' {
        return false;
    }
    chars.all(|c| matches!(c, '-' | '+' | '1'..='9'))
}

fn strip_yaml_comment(s: &str) -> &str {
    let bytes = s.as_bytes();
    let mut in_single = false;
    let mut in_double = false;
    let mut i = 0usize;
    while i < bytes.len() {
        let b = bytes[i];
        if in_single {
            if b == b'\'' {
                if bytes.get(i + 1) == Some(&b'\'') {
                    i += 2;
                    continue;
                }
                in_single = false;
            }
        } else if in_double {
            if b == b'\\' {
                i += 2;
                continue;
            }
            if b == b'"' {
                in_double = false;
            }
        } else {
            match b {
                b'\'' => in_single = true,
                b'"' => in_double = true,
                b'#' if i == 0 || bytes[i - 1] == b' ' || bytes[i - 1] == b'\t' => {
                    return s.get(..i).unwrap_or(s);
                }
                _ => {}
            }
        }
        i += 1;
    }
    s
}

/// Split a YAML mapping line into `(key_raw, val_raw)` at the first unquoted `:` followed by space or EOL.
fn split_mapping_entry(content: &str) -> Option<(&str, &str)> {
    let bytes = content.as_bytes();
    let mut in_single = false;
    let mut in_double = false;
    let mut i = 0usize;
    while i < bytes.len() {
        let b = bytes[i];
        if in_single {
            if b == b'\'' {
                if bytes.get(i + 1) == Some(&b'\'') {
                    i += 2;
                    continue;
                }
                in_single = false;
            }
        } else if in_double {
            if b == b'\\' {
                i += 2;
                continue;
            }
            if b == b'"' {
                in_double = false;
            }
        } else {
            match b {
                b'\'' => in_single = true,
                b'"' => in_double = true,
                b'#' if i == 0 || bytes[i - 1] == b' ' => return None,
                b':' => {
                    let next = bytes.get(i + 1).copied();
                    if next.is_none() || matches!(next, Some(b' ' | b'\t')) {
                        let key = content.get(..i)?;
                        let val = content.get(i + 1..)?;
                        if !key.trim().is_empty() {
                            return Some((key, val));
                        }
                    }
                }
                _ => {}
            }
        }
        i += 1;
    }
    None
}

fn parse_yaml_key(raw: &str, line: usize, col: usize) -> std::result::Result<String, PositionError> {
    let t = raw.trim();
    if t.starts_with('"') {
        parse_double_quoted(t, line, col)
    } else if t.starts_with('\'') {
        parse_single_quoted(t, line, col)
    } else {
        Ok(t.to_string())
    }
}

fn parse_yaml_scalar(raw: &str, line: usize, col: usize) -> std::result::Result<Value, PositionError> {
    let cleaned = strip_yaml_comment(raw).trim();
    if cleaned.is_empty() {
        return Ok(Value::Null);
    }
    if cleaned.starts_with('"') {
        return Ok(Value::String(parse_double_quoted(cleaned, line, col)?));
    }
    if cleaned.starts_with('\'') {
        return Ok(Value::String(parse_single_quoted(cleaned, line, col)?));
    }
    Ok(parse_plain_scalar(cleaned))
}

fn parse_plain_scalar(s: &str) -> Value {
    match s {
        "null" | "Null" | "NULL" | "~" => return Value::Null,
        "true" | "True" | "TRUE" => return Value::Bool(true),
        "false" | "False" | "FALSE" => return Value::Bool(false),
        _ => {}
    }
    if let Some(hex) = s.strip_prefix("0x").or_else(|| s.strip_prefix("0X")) {
        if let Ok(v) = i64::from_str_radix(hex, 16) {
            return Value::Number(v.into());
        }
    }
    if let Some(oct) = s.strip_prefix("0o").or_else(|| s.strip_prefix("0O")) {
        if let Ok(v) = i64::from_str_radix(oct, 8) {
            return Value::Number(v.into());
        }
    }
    if let Ok(v) = s.parse::<i64>() {
        return Value::Number(v.into());
    }
    if let Ok(v) = s.parse::<u64>() {
        return Value::Number(v.into());
    }
    if s.contains('.') || s.contains('e') || s.contains('E') {
        if let Ok(f) = s.parse::<f64>() {
            if let Some(n) = Number::from_f64(f) {
                return Value::Number(n);
            }
        }
    }
    Value::String(s.to_string())
}

fn parse_single_quoted(s: &str, line: usize, col: usize) -> std::result::Result<String, PositionError> {
    let Some(inner) = s.strip_prefix('\'').and_then(|x| x.strip_suffix('\'')) else {
        return Err(PositionError {
            line,
            column: col,
            message: "unterminated single-quoted YAML string".into(),
        });
    };
    let mut out = String::with_capacity(inner.len());
    let mut chars = inner.chars().peekable();
    while let Some(c) = chars.next() {
        if c == '\'' {
            if chars.peek() == Some(&'\'') {
                chars.next();
                out.push('\'');
            } else {
                return Err(PositionError {
                    line,
                    column: col,
                    message: "unescaped single quote inside single-quoted YAML string".into(),
                });
            }
        } else {
            out.push(c);
        }
    }
    Ok(out)
}

fn parse_double_quoted(s: &str, line: usize, col: usize) -> std::result::Result<String, PositionError> {
    let Some(inner) = s.strip_prefix('"').and_then(|x| x.strip_suffix('"')) else {
        return Err(PositionError {
            line,
            column: col,
            message: "unterminated double-quoted YAML string".into(),
        });
    };
    let mut out = String::with_capacity(inner.len());
    let mut chars = inner.chars();
    while let Some(c) = chars.next() {
        if c != '\\' {
            out.push(c);
            continue;
        }
        let Some(esc) = chars.next() else {
            return Err(PositionError {
                line,
                column: col,
                message: "unterminated escape in double-quoted YAML string".into(),
            });
        };
        match esc {
            '"' => out.push('"'),
            '\\' => out.push('\\'),
            '/' => out.push('/'),
            'n' => out.push('\n'),
            'r' => out.push('\r'),
            't' => out.push('\t'),
            'b' => out.push('\u{0008}'),
            'f' => out.push('\u{000C}'),
            '0' => out.push('\0'),
            'u' => {
                let hex: String = chars.by_ref().take(4).collect();
                if hex.len() != 4 {
                    return Err(PositionError {
                        line,
                        column: col,
                        message: "incomplete \\uXXXX escape in YAML string".into(),
                    });
                }
                let code = u32::from_str_radix(&hex, 16).map_err(|_| PositionError {
                    line,
                    column: col,
                    message: "invalid hex digit in \\uXXXX escape".into(),
                })?;
                let ch = char::from_u32(code).ok_or_else(|| PositionError {
                    line,
                    column: col,
                    message: "invalid Unicode scalar in \\uXXXX escape".into(),
                })?;
                out.push(ch);
            }
            _ => {
                return Err(PositionError {
                    line,
                    column: col,
                    message: format!("unsupported YAML escape '\\{esc}'"),
                });
            }
        }
    }
    Ok(out)
}

fn parse_flow_value(
    input: &str,
    line: usize,
    base_col: usize,
    path: &str,
    duplicates: &mut Vec<DuplicateKey>,
    depth: usize,
) -> std::result::Result<Value, PositionError> {
    let mut fp = FlowParser {
        src: input,
        pos: 0,
        line,
        base_col,
        duplicates,
    };
    let val = fp.parse_value(path, depth)?;
    fp.skip_ws();
    if fp.pos < fp.src.len() {
        return Err(fp.err("unexpected trailing characters in YAML flow value"));
    }
    Ok(val)
}

struct FlowParser<'a, 'd> {
    src: &'a str,
    pos: usize,
    line: usize,
    base_col: usize,
    duplicates: &'d mut Vec<DuplicateKey>,
}

impl<'a, 'd> FlowParser<'a, 'd> {
    fn col(&self) -> usize {
        self.base_col + self.src.get(..self.pos).map_or(0, |s| s.chars().count())
    }

    fn err(&self, msg: impl Into<String>) -> PositionError {
        PositionError {
            line: self.line,
            column: self.col(),
            message: msg.into(),
        }
    }

    fn peek(&self) -> Option<u8> {
        self.src.as_bytes().get(self.pos).copied()
    }

    fn skip_ws(&mut self) {
        while matches!(self.peek(), Some(b' ' | b'\t')) {
            self.pos += 1;
        }
    }

    fn parse_value(&mut self, path: &str, depth: usize) -> std::result::Result<Value, PositionError> {
        if depth > MAX_DEPTH {
            return Err(self.err(format!("YAML nesting depth exceeds {MAX_DEPTH}")));
        }
        self.skip_ws();
        match self.peek() {
            Some(b'[') => self.parse_seq(path, depth + 1),
            Some(b'{') => self.parse_map(path, depth + 1),
            Some(b'"') => self.parse_quoted_double().map(Value::String),
            Some(b'\'') => self.parse_quoted_single().map(Value::String),
            None => Err(self.err("unexpected end of YAML flow value")),
            _ => {
                let start = self.pos;
                while let Some(b) = self.peek() {
                    if matches!(b, b',' | b']' | b'}') {
                        break;
                    }
                    self.pos += 1;
                }
                let token = self.src.get(start..self.pos).unwrap_or("").trim();
                Ok(parse_plain_scalar(token))
            }
        }
    }

    fn parse_seq(&mut self, path: &str, depth: usize) -> std::result::Result<Value, PositionError> {
        self.pos += 1; // '['
        let mut items = Vec::new();
        self.skip_ws();
        if self.peek() == Some(b']') {
            self.pos += 1;
            return Ok(Value::Array(items));
        }
        loop {
            let item_path = format!("{path}[{}]", items.len());
            items.push(self.parse_value(&item_path, depth)?);
            self.skip_ws();
            match self.peek() {
                Some(b',') => {
                    self.pos += 1;
                    self.skip_ws();
                    if self.peek() == Some(b']') {
                        self.pos += 1;
                        return Ok(Value::Array(items));
                    }
                }
                Some(b']') => {
                    self.pos += 1;
                    return Ok(Value::Array(items));
                }
                _ => return Err(self.err("expected ',' or ']' in YAML flow sequence")),
            }
        }
    }

    fn parse_map(&mut self, path: &str, depth: usize) -> std::result::Result<Value, PositionError> {
        self.pos += 1; // '{'
        let mut map = Map::new();
        let mut seen = HashSet::new();
        self.skip_ws();
        if self.peek() == Some(b'}') {
            self.pos += 1;
            return Ok(Value::Object(map));
        }
        loop {
            self.skip_ws();
            let key_col = self.col();
            let key = match self.peek() {
                Some(b'"') => self.parse_quoted_double()?,
                Some(b'\'') => self.parse_quoted_single()?,
                _ => {
                    let start = self.pos;
                    while let Some(b) = self.peek() {
                        if matches!(b, b':' | b',' | b'}') {
                            break;
                        }
                        self.pos += 1;
                    }
                    let k = self.src.get(start..self.pos).unwrap_or("").trim();
                    if k.is_empty() {
                        return Err(self.err("expected key in YAML flow mapping"));
                    }
                    k.to_string()
                }
            };
            self.skip_ws();
            if self.peek() != Some(b':') {
                return Err(self.err("expected ':' after key in YAML flow mapping"));
            }
            self.pos += 1;
            let child_path = format!("{path}.{key}");
            if !seen.insert(key.clone()) {
                self.duplicates.push(DuplicateKey {
                    path: child_path.clone(),
                    key: key.clone(),
                    line: self.line,
                    column: key_col,
                });
            }
            let val = self.parse_value(&child_path, depth)?;
            map.insert(key, val);
            self.skip_ws();
            match self.peek() {
                Some(b',') => {
                    self.pos += 1;
                    self.skip_ws();
                    if self.peek() == Some(b'}') {
                        self.pos += 1;
                        return Ok(Value::Object(map));
                    }
                }
                Some(b'}') => {
                    self.pos += 1;
                    return Ok(Value::Object(map));
                }
                _ => return Err(self.err("expected ',' or '}' in YAML flow mapping")),
            }
        }
    }

    fn parse_quoted_double(&mut self) -> std::result::Result<String, PositionError> {
        let start = self.pos;
        let col = self.col();
        self.pos += 1;
        while let Some(b) = self.peek() {
            if b == b'\\' {
                self.pos = (self.pos + 2).min(self.src.len());
                continue;
            }
            if b == b'"' {
                self.pos += 1;
                return parse_double_quoted(self.src.get(start..self.pos).unwrap_or(""), self.line, col);
            }
            self.pos += 1;
        }
        Err(self.err("unterminated double-quoted string in YAML flow value"))
    }

    fn parse_quoted_single(&mut self) -> std::result::Result<String, PositionError> {
        let start = self.pos;
        let col = self.col();
        self.pos += 1;
        while let Some(b) = self.peek() {
            if b == b'\'' {
                if self.src.as_bytes().get(self.pos + 1) == Some(&b'\'') {
                    self.pos += 2;
                    continue;
                }
                self.pos += 1;
                return parse_single_quoted(self.src.get(start..self.pos).unwrap_or(""), self.line, col);
            }
            self.pos += 1;
        }
        Err(self.err("unterminated single-quoted string in YAML flow value"))
    }
}

fn emit_yaml(val: &Value) -> String {
    let mut out = String::new();
    write_yaml_value(val, &mut out, 0);
    if !out.ends_with('\n') {
        out.push('\n');
    }
    out
}

fn write_yaml_value(val: &Value, out: &mut String, indent: usize) {
    match val {
        Value::Null => out.push_str("null"),
        Value::Bool(b) => out.push_str(if *b { "true" } else { "false" }),
        Value::Number(n) => out.push_str(&n.to_string()),
        Value::String(s) => write_yaml_string(s, out, indent),
        Value::Array(items) => {
            if items.is_empty() {
                out.push_str("[]");
                return;
            }
            for (i, item) in items.iter().enumerate() {
                if i > 0 {
                    out.push('\n');
                    for _ in 0..indent {
                        out.push(' ');
                    }
                }
                match item {
                    Value::Object(map) if !map.is_empty() => {
                        out.push_str("- ");
                        write_yaml_mapping(map, out, indent + 2, true);
                    }
                    Value::Array(sub) if !sub.is_empty() => {
                        out.push_str("-\n");
                        for _ in 0..indent + 2 {
                            out.push(' ');
                        }
                        write_yaml_value(item, out, indent + 2);
                    }
                    _ => {
                        out.push_str("- ");
                        write_yaml_value(item, out, indent + 2);
                    }
                }
            }
        }
        Value::Object(map) => {
            if map.is_empty() {
                out.push_str("{}");
            } else {
                write_yaml_mapping(map, out, indent, false);
            }
        }
    }
}

fn write_yaml_mapping(map: &Map<String, Value>, out: &mut String, indent: usize, first_already_indented: bool) {
    for (i, (k, v)) in map.iter().enumerate() {
        if i > 0 {
            out.push('\n');
        }
        if i > 0 || !first_already_indented {
            for _ in 0..indent {
                out.push(' ');
            }
        }
        write_yaml_key(k, out);
        match v {
            Value::Object(m) if !m.is_empty() => {
                out.push_str(":\n");
                write_yaml_mapping(m, out, indent + 2, false);
            }
            Value::Array(a) if !a.is_empty() => {
                out.push_str(":\n");
                for _ in 0..indent + 2 {
                    out.push(' ');
                }
                write_yaml_value(v, out, indent + 2);
            }
            _ => {
                out.push_str(": ");
                write_yaml_value(v, out, indent + 2);
            }
        }
    }
}

fn write_yaml_key(key: &str, out: &mut String) {
    if needs_yaml_quoting(key) || key.contains('\n') {
        write_yaml_double_quoted(key, out);
    } else {
        out.push_str(key);
    }
}

fn write_yaml_string(s: &str, out: &mut String, indent: usize) {
    let can_block = s.contains('\n')
        && !s.contains('\r')
        && !s.ends_with("\n\n")
        && !s.starts_with(' ')
        && !s.trim().is_empty()
        && !s.chars().any(|c| (c as u32) < 0x20 && c != '\n' && c != '\t');
    if can_block {
        let chomp = if s.ends_with('\n') { "|" } else { "|-" };
        out.push_str(chomp);
        let body = s.strip_suffix('\n').unwrap_or(s);
        for line in body.split('\n') {
            out.push('\n');
            if !line.is_empty() {
                for _ in 0..indent + 2 {
                    out.push(' ');
                }
                out.push_str(line);
            }
        }
        return;
    }
    if needs_yaml_quoting(s) || s.contains('\n') {
        write_yaml_double_quoted(s, out);
    } else {
        out.push_str(s);
    }
}

fn needs_yaml_quoting(s: &str) -> bool {
    if s.is_empty() {
        return true;
    }
    if s.starts_with(' ') || s.ends_with(' ') || s.starts_with('\t') || s.ends_with('\t') {
        return true;
    }
    if matches!(
        s,
        "null" | "Null" | "NULL" | "~" | "true" | "True" | "TRUE" | "false" | "False" | "FALSE"
    ) {
        return true;
    }
    if s.parse::<i64>().is_ok() || s.parse::<f64>().is_ok() {
        return true;
    }
    if let Some(first) = s.chars().next() {
        if matches!(
            first,
            '-' | '?'
                | ':'
                | ','
                | '['
                | ']'
                | '{'
                | '}'
                | '#'
                | '&'
                | '*'
                | '!'
                | '|'
                | '>'
                | '\''
                | '"'
                | '%'
                | '@'
                | '`'
        ) {
            return true;
        }
    }
    s.contains(": ") || s.ends_with(':') || s.contains(" #") || s.chars().any(|c| (c as u32) < 0x20 || c == '\u{007F}')
}

fn write_yaml_double_quoted(s: &str, out: &mut String) {
    out.push('"');
    for c in s.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            '\0' => out.push_str("\\0"),
            c if (c as u32) < 0x20 => {
                out.push_str(&format!("\\u{:04x}", c as u32));
            }
            c => out.push(c),
        }
    }
    out.push('"');
}

pub fn validate_yaml(input: &str) -> ValidationResult {
    match parse_yaml(input) {
        Ok((val, dups)) => {
            let mut warnings = duplicate_warnings(&dups);
            collect_value_warnings(&val, "$", &mut warnings);
            ValidationResult {
                valid: true,
                error: None,
                warnings,
            }
        }
        Err(err) => ValidationResult {
            valid: false,
            error: Some(err),
            warnings: Vec::new(),
        },
    }
}

// ============================================================================
// TOML parsing, validation, and JSON <-> TOML value conversion
// ============================================================================

fn parse_toml_with_pos(input: &str) -> std::result::Result<toml::Value, PositionError> {
    if input.len() > MAX_INPUT_BYTES {
        return Err(PositionError {
            line: 1,
            column: 1,
            message: format!("input exceeds the {} MiB limit", MAX_INPUT_BYTES / (1024 * 1024)),
        });
    }
    toml::from_str::<toml::Value>(input).map_err(|err| {
        let (line, column) = err
            .span()
            .map(|span| byte_offset_to_line_col(input, span.start))
            .unwrap_or((1, 1));
        PositionError {
            line,
            column,
            message: err.message().to_string(),
        }
    })
}

pub fn validate_toml(input: &str) -> ValidationResult {
    match parse_toml_with_pos(input) {
        Ok(tv) => {
            let mut warnings = Vec::new();
            let jv = toml_to_json(&tv, "$", &mut warnings);
            collect_value_warnings(&jv, "$", &mut warnings);
            ValidationResult {
                valid: true,
                error: None,
                warnings,
            }
        }
        Err(err) => ValidationResult {
            valid: false,
            error: Some(err),
            warnings: Vec::new(),
        },
    }
}

fn toml_to_json(val: &toml::Value, path: &str, warnings: &mut Vec<Warning>) -> Value {
    match val {
        toml::Value::String(s) => Value::String(s.clone()),
        toml::Value::Integer(i) => Value::Number((*i).into()),
        toml::Value::Float(f) => Number::from_f64(*f).map(Value::Number).unwrap_or_else(|| {
            warnings.push(Warning::new(
                "non-finite-float",
                format!("non-finite float at {path} cannot be represented in JSON; emitted as null"),
            ));
            Value::Null
        }),
        toml::Value::Boolean(b) => Value::Bool(*b),
        toml::Value::Datetime(dt) => Value::String(dt.to_string()),
        toml::Value::Array(arr) => Value::Array(
            arr.iter()
                .enumerate()
                .map(|(i, item)| toml_to_json(item, &format!("{path}[{i}]"), warnings))
                .collect(),
        ),
        toml::Value::Table(tbl) => {
            let mut map = Map::new();
            for (k, v) in tbl {
                map.insert(k.clone(), toml_to_json(v, &format!("{path}.{k}"), warnings));
            }
            Value::Object(map)
        }
    }
}

fn json_to_toml_root(val: &Value, warnings: &mut Vec<Warning>) -> Result<toml::Value> {
    match val {
        Value::Object(_) => {
            json_to_toml(val, "$", warnings, 0)?.ok_or_else(|| FfError::invalid("document produced an empty TOML root"))
        }
        other => {
            warnings.push(Warning::new(
                "unsupported-toml-root",
                "TOML requires a top-level table; wrapped root value under key 'value'",
            ));
            let mut root = toml::map::Map::new();
            if let Some(converted) = json_to_toml(other, "$.value", warnings, 1)? {
                root.insert("value".into(), converted);
            }
            Ok(toml::Value::Table(root))
        }
    }
}

fn json_to_toml(val: &Value, path: &str, warnings: &mut Vec<Warning>, depth: usize) -> Result<Option<toml::Value>> {
    if depth > MAX_DEPTH {
        return Err(FfError::invalid(format!("nesting depth exceeds {MAX_DEPTH}")));
    }
    match val {
        Value::Null => {
            warnings.push(Warning::new(
                "unsupported-toml-null",
                format!("TOML does not support null values; omitted {path}"),
            ));
            Ok(None)
        }
        Value::Bool(b) => Ok(Some(toml::Value::Boolean(*b))),
        Value::Number(n) => {
            if let Some(i) = n.as_i64() {
                Ok(Some(toml::Value::Integer(i)))
            } else if let Some(u) = n.as_u64() {
                if let Ok(i) = i64::try_from(u) {
                    Ok(Some(toml::Value::Integer(i)))
                } else {
                    warnings.push(Warning::new(
                        "toml-u64-overflow",
                        format!("unsigned integer {u} at {path} exceeds TOML signed 64-bit integer range; emitted as string"),
                    ));
                    Ok(Some(toml::Value::String(u.to_string())))
                }
            } else if let Some(f) = n.as_f64() {
                Ok(Some(toml::Value::Float(f)))
            } else {
                Err(FfError::invalid(format!("unsupported numeric value at {path}")))
            }
        }
        Value::String(s) => Ok(Some(toml::Value::String(s.clone()))),
        Value::Array(items) => {
            let mut out = Vec::with_capacity(items.len());
            for (i, item) in items.iter().enumerate() {
                if let Some(v) = json_to_toml(item, &format!("{path}[{i}]"), warnings, depth + 1)? {
                    out.push(v);
                }
            }
            Ok(Some(toml::Value::Array(out)))
        }
        Value::Object(map) => {
            let mut tbl = toml::map::Map::new();
            for (k, v) in map {
                if let Some(tv) = json_to_toml(v, &format!("{path}.{k}"), warnings, depth + 1)? {
                    tbl.insert(k.clone(), tv);
                }
            }
            Ok(Some(toml::Value::Table(tbl)))
        }
    }
}

// ============================================================================
// Unified validation & cross-format conversion (JSON <-> YAML <-> TOML)
// ============================================================================

pub fn validate_structured(input: &str, format: StructuredFormat) -> ValidationResult {
    match format {
        StructuredFormat::Json => validate_json(input),
        StructuredFormat::Xml => validate_xml(input),
        StructuredFormat::Yaml => validate_yaml(input),
        StructuredFormat::Toml => validate_toml(input),
    }
}

pub fn convert_structured(input: &str, from: StructuredFormat, to: StructuredFormat) -> Result<ConversionOutput> {
    check_size(input)?;
    if from == StructuredFormat::Json && to == StructuredFormat::Json {
        return format_json(input, 2);
    }
    if from == StructuredFormat::Xml || to == StructuredFormat::Xml {
        if from == StructuredFormat::Xml && to == StructuredFormat::Xml {
            return format_xml(input, 2);
        }
        return Err(FfError::unsupported(
            "XML conversion is not supported; convert between JSON, YAML, and TOML",
        ));
    }

    let mut warnings = Vec::new();
    let value: Value = match from {
        StructuredFormat::Json => {
            let dups = detect_duplicate_json_keys(input).map_err(|e| {
                FfError::invalid(format!(
                    "JSON error at line {}, column {}: {}",
                    e.line, e.column, e.message
                ))
            })?;
            warnings.extend(duplicate_warnings(&dups));
            serde_json::from_str(input)
                .map_err(|e| FfError::invalid(format!("JSON error at line {}, column {}: {e}", e.line(), e.column())))?
        }
        StructuredFormat::Yaml => {
            let (val, dups) = parse_yaml(input).map_err(|e| {
                FfError::invalid(format!(
                    "YAML error at line {}, column {}: {}",
                    e.line, e.column, e.message
                ))
            })?;
            warnings.extend(duplicate_warnings(&dups));
            val
        }
        StructuredFormat::Toml => {
            let tv = parse_toml_with_pos(input).map_err(|e| {
                FfError::invalid(format!(
                    "TOML error at line {}, column {}: {}",
                    e.line, e.column, e.message
                ))
            })?;
            toml_to_json(&tv, "$", &mut warnings)
        }
        StructuredFormat::Xml => unreachable!(),
    };

    collect_value_warnings(&value, "$", &mut warnings);

    let output = match to {
        StructuredFormat::Json => {
            serde_json::to_string_pretty(&value).map_err(|e| FfError::invalid(format!("failed to emit JSON: {e}")))?
        }
        StructuredFormat::Yaml => emit_yaml(&value),
        StructuredFormat::Toml => {
            let tv = json_to_toml_root(&value, &mut warnings)?;
            toml::to_string_pretty(&tv).map_err(|e| FfError::invalid(format!("failed to emit TOML: {e}")))?
        }
        StructuredFormat::Xml => unreachable!(),
    };

    Ok(ConversionOutput { output, warnings })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn exact_json_reformatting_preserves_duplicates_escapes_and_numbers() {
        let src = r#"{"z":1234567890123456789012345,"z":1.2300,"a":["a, b{}\": x",[],{},-0,1e+15]}"#;
        let formatted = format_json(src, 2).unwrap();
        assert!(formatted.warnings.iter().any(|w| w.code == "duplicate-key"));
        assert_eq!(minify_json(&formatted.output).unwrap().output, src);
        assert_eq!(minify_json(src).unwrap().output, src);
    }

    #[test]
    fn json_format_minify_and_exact_error_position() {
        let formatted = format_json(r#"{"a":1,"b":[true,"hi"]}"#, 2).unwrap();
        assert!(formatted.output.contains("\n  \"a\": 1"));
        let minified = minify_json(&formatted.output).unwrap();
        assert_eq!(minified.output, r#"{"a":1,"b":[true,"hi"]}"#);

        let bad = "{\n  \"ok\": 1,\n  \"bad\": @\n}";
        let res = validate_json(bad);
        assert!(!res.valid);
        let err = res.error.unwrap();
        assert_eq!(err.line, 3);
        assert_eq!(err.column, 10);
    }

    #[test]
    fn duplicate_json_keys_are_flagged_before_conversion() {
        let src = "{\n  \"id\": 1,\n  \"id\": 2,\n  \"nested\": { \"x\": true, \"x\": false }\n}";
        let dups = detect_duplicate_json_keys(src).unwrap();
        assert_eq!(dups.len(), 2);
        assert_eq!(dups[0].key, "id");
        assert_eq!(dups[0].line, 3);
        assert_eq!(dups[0].column, 3);
        assert_eq!(dups[1].path, "$.nested.x");

        let conv = convert_structured(src, StructuredFormat::Json, StructuredFormat::Yaml).unwrap();
        assert!(conv.warnings.iter().any(|w| w.code == "duplicate-key"));
    }

    #[test]
    fn xml_validates_formats_minifies_and_rejects_dtd_entities() {
        let raw = r#"<?xml version="1.0"?><root id="1"><item>Hello &amp; world</item><empty/></root>"#;
        assert!(validate_xml(raw).valid);
        let fmt = format_xml(raw, 2).unwrap();
        assert!(fmt.output.contains("  <item>Hello &amp; world</item>"));
        let mini = minify_xml(&fmt.output).unwrap();
        assert!(!mini.output.contains('\n'));

        let dtd = "<?xml version=\"1.0\"?>\n<!DOCTYPE foo [<!ENTITY xxe SYSTEM \"file:///etc/passwd\">]>\n<foo/>";
        let res = validate_xml(dtd);
        assert!(!res.valid);
        let err = res.error.unwrap();
        assert_eq!(err.line, 2);
        assert_eq!(err.column, 1);

        let broken = "<root>\n  <unclosed>\n</root>";
        let res2 = validate_xml(broken);
        assert!(!res2.valid);
        let err2 = res2.error.unwrap();
        assert_eq!(err2.line, 3);
    }

    #[test]
    fn json_to_yaml_and_yaml_to_json_roundtrip() {
        let json = r#"{"name":"Quire","count":42,"active":true,"tags":["pdf","dev"],"meta":{"note":"line1\nline2"}}"#;
        let to_yaml = convert_structured(json, StructuredFormat::Json, StructuredFormat::Yaml).unwrap();
        assert!(to_yaml.output.contains("name: Quire"));
        assert!(to_yaml.output.contains("count: 42"));
        assert!(to_yaml.output.contains("- pdf"));

        let back = convert_structured(&to_yaml.output, StructuredFormat::Yaml, StructuredFormat::Json).unwrap();
        let orig_val: Value = serde_json::from_str(json).unwrap();
        let back_val: Value = serde_json::from_str(&back.output).unwrap();
        assert_eq!(orig_val, back_val);
    }

    #[test]
    fn json_to_toml_and_toml_to_json_roundtrip() {
        let json = r#"{"title":"Demo","port":8080,"enabled":true,"server":{"host":"localhost"}}"#;
        let to_toml = convert_structured(json, StructuredFormat::Json, StructuredFormat::Toml).unwrap();
        assert!(to_toml.output.contains("title = \"Demo\""));
        assert!(to_toml.output.contains("port = 8080"));

        let back = convert_structured(&to_toml.output, StructuredFormat::Toml, StructuredFormat::Json).unwrap();
        let orig_val: Value = serde_json::from_str(json).unwrap();
        let back_val: Value = serde_json::from_str(&back.output).unwrap();
        assert_eq!(orig_val, back_val);
    }

    #[test]
    fn yaml_to_toml_and_toml_to_yaml_roundtrip() {
        let yaml = "service: api\nport: 9000\n# comment\ndatabase:\n  host: 127.0.0.1\n  retries: 3\n";
        let to_toml = convert_structured(yaml, StructuredFormat::Yaml, StructuredFormat::Toml).unwrap();
        assert!(to_toml.output.contains("service = \"api\""));
        assert!(to_toml.output.contains("retries = 3"));

        let to_yaml = convert_structured(&to_toml.output, StructuredFormat::Toml, StructuredFormat::Yaml).unwrap();
        let from_orig = convert_structured(yaml, StructuredFormat::Yaml, StructuredFormat::Json).unwrap();
        let from_rt = convert_structured(&to_yaml.output, StructuredFormat::Yaml, StructuredFormat::Json).unwrap();
        assert_eq!(
            serde_json::from_str::<Value>(&from_orig.output).unwrap(),
            serde_json::from_str::<Value>(&from_rt.output).unwrap()
        );
    }

    #[test]
    fn unsupported_toml_null_root_precision_and_heterogeneous_warnings() {
        let src = r#"{"ok": 1, "missing": null, "big": 9007199254740993, "mixed": [1, "two"]}"#;
        let conv = convert_structured(src, StructuredFormat::Json, StructuredFormat::Toml).unwrap();
        assert!(conv.warnings.iter().any(|w| w.code == "unsupported-toml-null"));
        assert!(conv.warnings.iter().any(|w| w.code == "int64-precision-loss"));
        assert!(conv.warnings.iter().any(|w| w.code == "heterogeneous-array"));
        assert!(!conv.output.contains("missing"));
        assert!(validate_toml(&conv.output).valid);

        let arr_root = convert_structured("[1, 2, 3]", StructuredFormat::Json, StructuredFormat::Toml).unwrap();
        assert!(arr_root.warnings.iter().any(|w| w.code == "unsupported-toml-root"));
        assert!(validate_toml(&arr_root.output).valid);
    }

    #[test]
    fn malformed_yaml_and_toml_report_exact_line_and_column() {
        let bad_yaml = "a: 1\n\tb: 2\n";
        let yres = validate_yaml(bad_yaml);
        assert!(!yres.valid);
        let yerr = yres.error.unwrap();
        assert_eq!(yerr.line, 2);
        assert_eq!(yerr.column, 1);

        let dup_yaml = "key: 1\nkey: 2\n";
        let ydup = validate_yaml(dup_yaml);
        assert!(ydup.valid);
        assert!(ydup.warnings.iter().any(|w| w.code == "duplicate-key"));

        let bad_toml = "ok = 1\nbroken = [1, 2\n";
        let tres = validate_toml(bad_toml);
        assert!(!tres.valid);
        let terr = tres.error.unwrap();
        assert_eq!(terr.line, 2);
    }
}
