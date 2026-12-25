//! Streaming bounded-memory log reader and masked `.env` comparison.
//!
//! Log files are read line by line so large logs do not exhaust memory.
//! Secret values in `.env` files are detected by key name and value shape,
//! compared internally by SHA-256 digest, and masked by default in all outputs.

use crate::devtools::masking::{key_sensitive, text_has_secret, value_has_credential_shape};
use ff_core::Result;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use sha2::{Digest, Sha256};
use std::collections::{BTreeMap, HashSet};
use std::fs::File;
use std::io::{BufRead, BufReader};
use std::path::Path;

/// Maximum bytes kept for a single log line before truncating the remainder of that line.
const MAX_LINE_BYTES: usize = 1024 * 1024;
/// Maximum entries returned in a single page to keep memory bounded.
const MAX_PAGE_LIMIT: usize = 5_000;
/// Maximum stack frames attached to a single log entry.
const MAX_STACK_FRAMES: usize = 200;
/// Maximum bytes accepted when comparing a single `.env` document.
const MAX_ENV_BYTES: usize = 16 * 1024 * 1024;
/// Placeholder shown when a secret value is masked.
const MASKED_LABEL: &str = "[MASKED]";

/// Filter and pagination parameters for [`read_log_page`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LogQuery {
    /// Zero-based index into matching log entries to start returning from.
    pub offset_line: usize,
    /// Maximum number of matching entries to include in this page.
    pub limit: usize,
    /// Allowed log levels (case-insensitive). Empty means all levels.
    pub levels: Vec<String>,
    /// Optional substring query matched against message, stack frames, and structured fields.
    pub search: Option<String>,
    /// Whether `search` is case-sensitive.
    pub case_sensitive: bool,
}

impl Default for LogQuery {
    fn default() -> Self {
        Self {
            offset_line: 0,
            limit: 200,
            levels: Vec::new(),
            search: None,
            case_sensitive: false,
        }
    }
}

/// One parsed log record with optional structured fields and attached stack trace frames.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct LogEntry {
    pub line_number: usize,
    pub level: String,
    pub timestamp: Option<String>,
    pub message: String,
    pub structured_fields: Option<Value>,
    pub stack_frames: Vec<String>,
    pub matched: bool,
}

/// A single page of filtered log entries plus scan counters.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct LogPage {
    pub entries: Vec<LogEntry>,
    pub total_lines_scanned: usize,
    pub total_matches: usize,
    pub has_more: bool,
    pub bytes_read: u64,
}

/// Streams a log file line by line with bounded memory, detecting JSONL and plain-text
/// records, attaching multi-line stack frames, and applying level and search filters.
pub fn read_log_page(path: &Path, query: &LogQuery) -> Result<LogPage> {
    let file = File::open(path)?;
    let mut reader = BufReader::with_capacity(64 * 1024, file);
    read_log_page_from_reader(&mut reader, query)
}

fn read_log_page_from_reader<R: BufRead>(reader: &mut R, query: &LogQuery) -> Result<LogPage> {
    let filter = CompiledLogFilter {
        levels: query
            .levels
            .iter()
            .map(|l| canonical_level(l))
            .filter(|l| !l.is_empty())
            .collect(),
        search_needle: query.search.as_deref().filter(|s| !s.is_empty()).map(|s| {
            if query.case_sensitive {
                s.to_owned()
            } else {
                s.to_lowercase()
            }
        }),
        case_sensitive: query.case_sensitive,
    };
    let effective_limit = query.limit.min(MAX_PAGE_LIMIT);
    let mut state = LogScanState {
        offset_line: query.offset_line,
        effective_limit,
        entries: Vec::with_capacity(effective_limit.min(256)),
        total_matches: 0,
        has_more: false,
    };

    let mut total_lines_scanned: usize = 0;
    let mut bytes_read: u64 = 0;

    let mut pending: Option<LogEntry> = None;
    let mut pending_saw_python_file_frame = false;
    let mut raw_buf = Vec::with_capacity(4096);

    loop {
        let (read_n, truncated) = read_bounded_line(reader, &mut raw_buf, MAX_LINE_BYTES)?;
        if read_n == 0 {
            break;
        }
        bytes_read = bytes_read.saturating_add(read_n as u64);
        total_lines_scanned = total_lines_scanned.saturating_add(1);

        let mut line = String::from_utf8_lossy(&raw_buf).into_owned();
        if line.ends_with('\n') {
            line.pop();
        }
        if line.ends_with('\r') {
            line.pop();
        }
        if truncated {
            line.push_str(" [truncated]");
        }

        if let Some(current) = pending.as_mut() {
            if is_stack_continuation(&line, current, pending_saw_python_file_frame) {
                let trimmed = line.trim();
                if !trimmed.is_empty() && current.stack_frames.len() < MAX_STACK_FRAMES {
                    if trimmed.starts_with("File \"") && trimmed.contains(", line ") {
                        pending_saw_python_file_frame = true;
                    }
                    current.stack_frames.push(trimmed.to_owned());
                }
                continue;
            }
        }

        if let Some(finished) = pending.take() {
            state.record(finished, &filter);
        }
        pending_saw_python_file_frame = false;

        if line.trim().is_empty() {
            continue;
        }

        let entry = parse_log_line(total_lines_scanned, &line);
        pending_saw_python_file_frame = entry
            .message
            .trim_start()
            .starts_with("Traceback (most recent call last):");
        pending = Some(entry);
    }

    if let Some(finished) = pending.take() {
        state.record(finished, &filter);
    }

    Ok(LogPage {
        entries: state.entries,
        total_lines_scanned,
        total_matches: state.total_matches,
        has_more: state.has_more,
        bytes_read,
    })
}

struct CompiledLogFilter {
    levels: HashSet<String>,
    search_needle: Option<String>,
    case_sensitive: bool,
}

struct LogScanState {
    offset_line: usize,
    effective_limit: usize,
    entries: Vec<LogEntry>,
    total_matches: usize,
    has_more: bool,
}

impl LogScanState {
    fn record(&mut self, mut entry: LogEntry, filter: &CompiledLogFilter) {
        if !matches_query(
            &entry,
            &filter.levels,
            filter.search_needle.as_deref(),
            filter.case_sensitive,
        ) {
            return;
        }
        let match_index = self.total_matches;
        self.total_matches = self.total_matches.saturating_add(1);
        entry.matched = true;

        if match_index >= self.offset_line {
            if self.entries.len() < self.effective_limit {
                self.entries.push(entry);
            } else {
                self.has_more = true;
            }
        }
    }
}

/// Reads a single `\n`-terminated line while keeping at most `max_bytes` in `buf`.
/// Any excess bytes up to the newline are still counted and discarded so memory stays bounded.
fn read_bounded_line<R: BufRead>(reader: &mut R, buf: &mut Vec<u8>, max_bytes: usize) -> Result<(usize, bool)> {
    buf.clear();
    let mut total_read: usize = 0;
    let mut truncated = false;

    loop {
        let available = reader.fill_buf()?;
        if available.is_empty() {
            break;
        }
        let (consume, found_newline) = match available.iter().position(|&b| b == b'\n') {
            Some(pos) => (pos + 1, true),
            None => (available.len(), false),
        };
        let remaining_cap = max_bytes.saturating_sub(buf.len());
        if remaining_cap > 0 {
            let take = consume.min(remaining_cap);
            buf.extend_from_slice(&available[..take]);
            if take < consume {
                truncated = true;
            }
        } else {
            truncated = true;
        }
        reader.consume(consume);
        total_read = total_read.saturating_add(consume);
        if found_newline {
            break;
        }
    }

    Ok((total_read, truncated))
}

fn matches_query(
    entry: &LogEntry,
    level_filter: &HashSet<String>,
    search_needle: Option<&str>,
    case_sensitive: bool,
) -> bool {
    if !level_filter.is_empty() && !level_filter.contains(&entry.level) {
        return false;
    }
    let Some(needle) = search_needle else {
        return true;
    };
    let contains = |haystack: &str| -> bool {
        if case_sensitive {
            haystack.contains(needle)
        } else {
            haystack.to_lowercase().contains(needle)
        }
    };
    if contains(&entry.message) || contains(&entry.level) {
        return true;
    }
    if entry.timestamp.as_deref().is_some_and(contains) {
        return true;
    }
    if entry.stack_frames.iter().any(|frame| contains(frame)) {
        return true;
    }
    entry
        .structured_fields
        .as_ref()
        .is_some_and(|fields| value_contains(fields, needle, case_sensitive))
}

fn value_contains(value: &Value, needle: &str, case_sensitive: bool) -> bool {
    match value {
        Value::String(s) => {
            if case_sensitive {
                s.contains(needle)
            } else {
                s.to_lowercase().contains(needle)
            }
        }
        Value::Number(n) => {
            let s = n.to_string();
            if case_sensitive {
                s.contains(needle)
            } else {
                s.to_lowercase().contains(needle)
            }
        }
        Value::Bool(b) => {
            let s = if *b { "true" } else { "false" };
            s.contains(needle)
        }
        Value::Array(items) => items.iter().any(|item| value_contains(item, needle, case_sensitive)),
        Value::Object(map) => map.iter().any(|(k, v)| {
            let key_hit = if case_sensitive {
                k.contains(needle)
            } else {
                k.to_lowercase().contains(needle)
            };
            key_hit || value_contains(v, needle, case_sensitive)
        }),
        Value::Null => false,
    }
}

fn parse_log_line(line_number: usize, line: &str) -> LogEntry {
    let trimmed = line.trim();
    if trimmed.starts_with('{') && trimmed.ends_with('}') {
        if let Ok(Value::Object(map)) = serde_json::from_str::<Value>(trimmed) {
            return parse_json_entry(line_number, trimmed, map);
        }
    }
    parse_plain_entry(line_number, line)
}

fn parse_json_entry(line_number: usize, raw: &str, map: serde_json::Map<String, Value>) -> LogEntry {
    let level = extract_json_level(&map).unwrap_or_else(|| "UNKNOWN".to_owned());
    let timestamp = extract_json_string(&map, &["timestamp", "time", "ts", "@timestamp", "date", "datetime"]);
    let message = extract_json_string(&map, &["message", "msg", "error", "err", "text", "body"])
        .unwrap_or_else(|| raw.to_owned());

    let mut stack_frames = Vec::new();
    for key in ["stack", "stack_trace", "stacktrace", "backtrace", "exception"] {
        if let Some(val) = map.get(key) {
            match val {
                Value::String(s) => {
                    for frame in s.lines() {
                        let f = frame.trim();
                        if !f.is_empty() && stack_frames.len() < MAX_STACK_FRAMES {
                            stack_frames.push(f.to_owned());
                        }
                    }
                }
                Value::Array(items) => {
                    for item in items {
                        if let Some(s) = item.as_str() {
                            let f = s.trim();
                            if !f.is_empty() && stack_frames.len() < MAX_STACK_FRAMES {
                                stack_frames.push(f.to_owned());
                            }
                        }
                    }
                }
                _ => {}
            }
        }
    }

    LogEntry {
        line_number,
        level,
        timestamp,
        message,
        structured_fields: Some(Value::Object(map)),
        stack_frames,
        matched: false,
    }
}

fn extract_json_level(map: &serde_json::Map<String, Value>) -> Option<String> {
    for key in ["level", "severity", "lvl", "log.level", "loglevel"] {
        if let Some(val) = map.get(key) {
            if let Some(s) = val.as_str() {
                let norm = canonical_level(s);
                if !norm.is_empty() {
                    return Some(norm);
                }
            } else if let Some(n) = val.as_u64() {
                // Pino / Bunyan numeric levels.
                let label = match n {
                    0..=15 => "TRACE",
                    16..=25 => "DEBUG",
                    26..=35 => "INFO",
                    36..=45 => "WARN",
                    46..=55 => "ERROR",
                    _ => "FATAL",
                };
                return Some(label.to_owned());
            }
        }
    }
    None
}

fn extract_json_string(map: &serde_json::Map<String, Value>, keys: &[&str]) -> Option<String> {
    for &key in keys {
        if let Some(val) = map.get(key) {
            match val {
                Value::String(s) if !s.trim().is_empty() => return Some(s.clone()),
                Value::Number(n) => return Some(n.to_string()),
                _ => {}
            }
        }
    }
    None
}

fn parse_plain_entry(line_number: usize, line: &str) -> LogEntry {
    let mut rest = line.trim();
    let mut timestamp = None;

    if let Some((ts, after)) = peel_timestamp(rest) {
        timestamp = Some(ts.to_owned());
        rest = after.trim_start();
    }

    let mut level = "UNKNOWN".to_owned();
    if let Some((lvl, after)) = peel_level(rest) {
        level = lvl;
        rest = after.trim_start_matches([' ', '\t', ':', '-', '|']);
    } else if let Some(lvl) = scan_inline_level(rest) {
        level = lvl;
    }

    let message = if rest.is_empty() {
        line.trim().to_owned()
    } else {
        rest.to_owned()
    };

    LogEntry {
        line_number,
        level,
        timestamp,
        message,
        structured_fields: None,
        stack_frames: Vec::new(),
        matched: false,
    }
}

fn peel_timestamp(s: &str) -> Option<(&str, &str)> {
    // Bracketed timestamp: [2026-12-23T23:04:50Z] ...
    if let Some(inner) = s.strip_prefix('[') {
        if let Some(end) = inner.find(']') {
            let candidate = inner[..end].trim();
            if looks_like_timestamp(candidate) {
                return Some((candidate, &inner[end + 1..]));
            }
        }
    }

    // ISO-8601 date + space + time: "2026-12-23 23:04:50.123 ..."
    if s.len() >= 19 && is_date_prefix(s) {
        let bytes = s.as_bytes();
        if bytes.get(10) == Some(&b'T') || bytes.get(10) == Some(&b't') {
            let end = s.find(char::is_whitespace).unwrap_or(s.len());
            let candidate = &s[..end];
            if looks_like_timestamp(candidate) {
                return Some((candidate, &s[end..]));
            }
        } else if bytes.get(10) == Some(&b' ') {
            let after_date = &s[11..];
            let time_end = after_date.find(char::is_whitespace).unwrap_or(after_date.len());
            let candidate = &s[..11 + time_end];
            if looks_like_timestamp(candidate) {
                return Some((candidate, &s[11 + time_end..]));
            }
        }
    }

    // Time-only prefix: "23:04:50.123 ..."
    let first_end = s.find(char::is_whitespace).unwrap_or(s.len());
    let first = &s[..first_end];
    if is_time_token(first) {
        return Some((first, &s[first_end..]));
    }

    None
}

fn is_date_prefix(s: &str) -> bool {
    let b = s.as_bytes();
    b.len() >= 10
        && b[0].is_ascii_digit()
        && b[1].is_ascii_digit()
        && b[2].is_ascii_digit()
        && b[3].is_ascii_digit()
        && (b[4] == b'-' || b[4] == b'/')
        && b[5].is_ascii_digit()
        && b[6].is_ascii_digit()
        && (b[7] == b'-' || b[7] == b'/')
        && b[8].is_ascii_digit()
        && b[9].is_ascii_digit()
}

fn is_time_token(s: &str) -> bool {
    let b = s.as_bytes();
    b.len() >= 8
        && b[0].is_ascii_digit()
        && b[1].is_ascii_digit()
        && b[2] == b':'
        && b[3].is_ascii_digit()
        && b[4].is_ascii_digit()
        && b[5] == b':'
        && b[6].is_ascii_digit()
        && b[7].is_ascii_digit()
}

fn looks_like_timestamp(s: &str) -> bool {
    let sep_ok = s.as_bytes().get(10).is_some_and(|b| matches!(b, b'T' | b't' | b' '));
    (is_date_prefix(s) && sep_ok && s.len() >= 19 && is_time_token(&s[11..])) || is_time_token(s)
}

fn peel_level(s: &str) -> Option<(String, &str)> {
    let trimmed = s.trim_start();
    // Bracketed or parenthesized level: [ERROR], (WARN)
    if let Some(close_ch) = trimmed
        .starts_with('[')
        .then_some(']')
        .or_else(|| trimmed.starts_with('(').then_some(')'))
    {
        if let Some(end) = trimmed[1..].find(close_ch) {
            let token = trimmed[1..1 + end].trim();
            if let Some(norm) = strict_level_token(token) {
                return Some((norm.to_owned(), &trimmed[2 + end..]));
            }
        }
    }

    // Key=value prefix: level=ERROR
    for prefix in ["level=", "lvl=", "severity="] {
        if trimmed
            .as_bytes()
            .get(..prefix.len())
            .is_some_and(|head| head.eq_ignore_ascii_case(prefix.as_bytes()))
        {
            let rest = &trimmed[prefix.len()..];
            let end = rest.find(char::is_whitespace).unwrap_or(rest.len());
            let token = rest[..end].trim_matches(['"', '\'']);
            if let Some(norm) = strict_level_token(token) {
                return Some((norm.to_owned(), &rest[end..]));
            }
        }
    }

    // Bare leading level token: "ERROR: failed", "WARN something"
    let end = trimmed
        .find(|c: char| c.is_whitespace() || matches!(c, ':' | '-' | '|'))
        .unwrap_or(trimmed.len());
    let token = &trimmed[..end];
    strict_level_token(token).map(|norm| (norm.to_owned(), &trimmed[end..]))
}

fn scan_inline_level(s: &str) -> Option<String> {
    for word in s.split_whitespace().take(6) {
        let cleaned = word.trim_matches(|c: char| matches!(c, '[' | ']' | '(' | ')' | ':' | ',' | '"' | '\''));
        if let Some((_, rhs)) = cleaned.split_once('=') {
            if let Some(norm) = strict_level_token(rhs.trim_matches(['"', '\''])) {
                return Some(norm.to_owned());
            }
        } else if let Some(norm) = strict_level_token(cleaned) {
            return Some(norm.to_owned());
        }
    }
    None
}

fn strict_level_token(token: &str) -> Option<&'static str> {
    match token.to_ascii_uppercase().as_str() {
        "TRACE" | "TRC" | "VERBOSE" | "FINEST" => Some("TRACE"),
        "DEBUG" | "DBG" | "FINE" => Some("DEBUG"),
        "INFO" | "INF" | "INFORMATION" | "NOTICE" => Some("INFO"),
        "WARN" | "WARNING" | "WRN" => Some("WARN"),
        "ERROR" | "ERR" | "SEVERE" => Some("ERROR"),
        "FATAL" | "CRIT" | "CRITICAL" | "PANIC" | "EMERG" | "ALERT" => Some("FATAL"),
        _ => None,
    }
}

fn canonical_level(token: &str) -> String {
    let trimmed = token.trim();
    if let Some(norm) = strict_level_token(trimmed) {
        norm.to_owned()
    } else {
        trimmed.to_ascii_uppercase()
    }
}

fn is_stack_continuation(line: &str, pending: &LogEntry, saw_python_file_frame: bool) -> bool {
    let trimmed = line.trim();
    if trimmed.is_empty() {
        return false;
    }
    // A new JSON object or timestamped log line starts a fresh record.
    if (trimmed.starts_with('{') && trimmed.ends_with('}')) || peel_timestamp(trimmed).is_some() {
        return false;
    }
    if peel_level(trimmed).is_some() {
        return false;
    }

    let indented = line.starts_with('\t') || line.starts_with("  ");

    // Java / JavaScript / C# / Dart frames.
    if indented && trimmed.starts_with("at ") {
        return true;
    }
    if trimmed.starts_with("Caused by:")
        || trimmed.starts_with("Suppressed:")
        || (trimmed.starts_with("... ") && trimmed.ends_with(" more"))
    {
        return true;
    }

    // Python tracebacks.
    if trimmed.starts_with("Traceback (most recent call last):")
        || (indented && trimmed.starts_with("File \"") && trimmed.contains(", line "))
    {
        return true;
    }
    if saw_python_file_frame && (indented || looks_like_python_exception(trimmed)) {
        return true;
    }

    // Rust backtraces.
    if trimmed == "stack backtrace:"
        || (trimmed.starts_with("note: ") && trimmed.contains("RUST_BACKTRACE"))
        || is_rust_backtrace_frame(line, trimmed)
    {
        return true;
    }

    // Go panic stack traces.
    if trimmed.starts_with("goroutine ") && trimmed.ends_with(':') {
        return true;
    }
    if line.starts_with('\t') && trimmed.contains(".go:") {
        return true;
    }

    // Indented continuation when a stack trace has already begun on this entry.
    indented && !pending.stack_frames.is_empty()
}

fn is_rust_backtrace_frame(raw: &str, trimmed: &str) -> bool {
    // e.g. "   0: app::worker::run" or "             at ./src/main.rs:42:9"
    if (raw.starts_with(' ') || raw.starts_with('\t')) && trimmed.starts_with("at ") && trimmed.contains(':') {
        return true;
    }
    trimmed.split_once(": ").is_some_and(|(num, rest)| {
        !num.is_empty() && num.len() <= 4 && num.bytes().all(|b| b.is_ascii_digit()) && !rest.is_empty()
    })
}

fn looks_like_python_exception(trimmed: &str) -> bool {
    let head = trimmed.split(':').next().unwrap_or("");
    !head.is_empty()
        && head
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'.')
        && (head.ends_with("Error") || head.ends_with("Exception") || head.ends_with("Warning"))
}

// ---------------------------------------------------------------------------
// Masked `.env` parsing and comparison
// ---------------------------------------------------------------------------

/// One parsed key-value entry from a `.env` file.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct EnvEntry {
    pub key: String,
    pub value: String,
    pub line_number: usize,
    pub is_secret: bool,
}

/// Difference category for a single `.env` key.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum EnvDiffStatus {
    Unchanged,
    Added,
    Removed,
    Changed,
}

/// Comparison result for one `.env` key, with secret display values masked by default.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct EnvDiffItem {
    pub key: String,
    pub status: EnvDiffStatus,
    pub is_secret: bool,
    pub left_display: Option<String>,
    pub right_display: Option<String>,
}

/// Structured comparison report for two `.env` documents.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct EnvCompareReport {
    pub reveal_secrets: bool,
    pub items: Vec<EnvDiffItem>,
    pub added_count: usize,
    pub removed_count: usize,
    pub changed_count: usize,
    pub unchanged_count: usize,
    pub masked_count: usize,
}

/// Parses `.env` text into entries, handling comments, `export KEY=VAL`, quotes,
/// and marking likely secrets by key pattern or high-entropy/JWT value shape.
pub fn parse_env(text: &str) -> Vec<EnvEntry> {
    let capped = if text.len() > MAX_ENV_BYTES {
        truncate_utf8(text, MAX_ENV_BYTES)
    } else {
        text
    };
    let mut entries = Vec::new();

    let mut lines = capped.lines().enumerate();
    while let Some((idx, raw_line)) = lines.next() {
        let line_number = idx + 1;
        let line = if idx == 0 {
            raw_line.trim_start_matches('\u{FEFF}').trim()
        } else {
            raw_line.trim()
        };
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        let body = strip_export_prefix(line);
        let Some((raw_key, raw_val)) = body.split_once('=') else {
            continue;
        };
        let key = raw_key.trim();
        if key.is_empty() {
            continue;
        }
        let mut raw = raw_val.trim_start().to_owned();
        if let Some(quote @ ('"' | '\'')) = raw.chars().next() {
            // A line inside a quoted certificate might itself look like KEY=VALUE.
            let closed = |line: &str| {
                let mut chars = line.chars();
                while let Some(c) = chars.next() {
                    if c == quote {
                        return true;
                    }
                    if quote == '"' && c == '\\' {
                        chars.next();
                    }
                }
                false
            };
            if !closed(&raw[1..]) {
                for (_, continuation) in lines.by_ref() {
                    raw.push('\n');
                    raw.push_str(continuation);
                    if closed(continuation) {
                        break;
                    }
                }
            }
        }
        let value = parse_env_value(&raw);
        let is_secret = is_secret_key(key) || is_secret_value(&value);
        entries.push(EnvEntry {
            key: key.to_owned(),
            value,
            line_number,
            is_secret,
        });
    }

    entries
}

/// Compares two `.env` documents by key and exact value (using SHA-256 hashes internally
/// for secret equality) while masking secret values unless `reveal_secrets` is `true`.
pub fn compare_env(left: &str, right: &str, reveal_secrets: bool) -> EnvCompareReport {
    let mut left_map = BTreeMap::new();
    for entry in parse_env(left) {
        left_map.insert(entry.key.clone(), entry);
    }
    let mut right_map = BTreeMap::new();
    for entry in parse_env(right) {
        right_map.insert(entry.key.clone(), entry);
    }

    let mut all_keys = BTreeMap::<String, ()>::new();
    for k in left_map.keys() {
        all_keys.insert(k.clone(), ());
    }
    for k in right_map.keys() {
        all_keys.insert(k.clone(), ());
    }

    let mut items = Vec::with_capacity(all_keys.len());
    let mut added_count = 0;
    let mut removed_count = 0;
    let mut changed_count = 0;
    let mut unchanged_count = 0;
    let mut masked_count = 0;

    for key in all_keys.into_keys() {
        let l = left_map.get(&key);
        let r = right_map.get(&key);
        let is_secret = l.is_some_and(|e| e.is_secret) || r.is_some_and(|e| e.is_secret);

        let status = match (l, r) {
            (None, Some(_)) => {
                added_count += 1;
                EnvDiffStatus::Added
            }
            (Some(_), None) => {
                removed_count += 1;
                EnvDiffStatus::Removed
            }
            (Some(le), Some(re)) => {
                // Compare via SHA-256 digests so secret equality is exact without exposing values.
                if sha256_bytes(le.value.as_bytes()) == sha256_bytes(re.value.as_bytes()) && le.value == re.value {
                    unchanged_count += 1;
                    EnvDiffStatus::Unchanged
                } else {
                    changed_count += 1;
                    EnvDiffStatus::Changed
                }
            }
            (None, None) => continue,
        };

        let mask = is_secret && !reveal_secrets;
        if mask {
            masked_count += 1;
        }
        let left_display = l.map(|e| format_env_display(&e.value, mask));
        let right_display = r.map(|e| format_env_display(&e.value, mask));

        items.push(EnvDiffItem {
            key,
            status,
            is_secret,
            left_display,
            right_display,
        });
    }

    EnvCompareReport {
        reveal_secrets,
        items,
        added_count,
        removed_count,
        changed_count,
        unchanged_count,
        masked_count,
    }
}

/// Serializes an [`EnvCompareReport`] to formatted JSON, re-enforcing masking on every
/// secret entry whenever `report.reveal_secrets` is `false`.
pub fn export_env_diff_json(report: &EnvCompareReport) -> String {
    let mut safe = report.clone();
    if !safe.reveal_secrets {
        for item in &mut safe.items {
            let looks_secret = is_secret_key(&item.key)
                || item.left_display.as_deref().is_some_and(is_secret_value)
                || item.right_display.as_deref().is_some_and(is_secret_value);
            if item.is_secret || looks_secret {
                if !item.is_secret {
                    item.is_secret = true;
                    safe.masked_count = safe.masked_count.saturating_add(1);
                }
                if let Some(ref mut v) = item.left_display {
                    if !v.starts_with(MASKED_LABEL) {
                        *v = MASKED_LABEL.to_owned();
                    }
                }
                if let Some(ref mut v) = item.right_display {
                    if !v.starts_with(MASKED_LABEL) {
                        *v = MASKED_LABEL.to_owned();
                    }
                }
            }
        }
    }
    serde_json::to_string_pretty(&safe).unwrap_or_else(|_| "{}".to_owned())
}

fn format_env_display(value: &str, mask: bool) -> String {
    if mask {
        MASKED_LABEL.to_owned()
    } else {
        value.to_owned()
    }
}

fn strip_export_prefix(line: &str) -> &str {
    line.strip_prefix("export")
        .filter(|rest| rest.starts_with([' ', '\t']))
        .map(str::trim_start)
        .unwrap_or(line)
}

fn parse_env_value(raw: &str) -> String {
    let s = raw.trim_start_matches([' ', '\t']);
    if let Some(after_open) = s.strip_prefix('"') {
        let mut out = String::new();
        let mut chars = after_open.chars();
        while let Some(c) = chars.next() {
            match c {
                '\\' => match chars.next() {
                    Some('n') => out.push('\n'),
                    Some('r') => out.push('\r'),
                    Some('t') => out.push('\t'),
                    Some('"') => out.push('"'),
                    Some('\\') => out.push('\\'),
                    Some(other) => {
                        out.push('\\');
                        out.push(other);
                    }
                    None => out.push('\\'),
                },
                '"' => break,
                other => out.push(other),
            }
        }
        return out;
    }

    if let Some(after_open) = s.strip_prefix('\'') {
        if let Some(end) = after_open.find('\'') {
            return after_open[..end].to_owned();
        }
        return after_open.to_owned();
    }

    // Unquoted value: strip inline comment when `#` follows whitespace.
    let mut prev_ws = false;
    let mut cut = s.len();
    for (idx, c) in s.char_indices() {
        if c == '#' && prev_ws {
            cut = idx;
            break;
        }
        prev_ws = c.is_whitespace();
    }
    s[..cut].trim_end().to_owned()
}

fn is_secret_key(key: &str) -> bool {
    key_sensitive(key)
}

fn is_secret_value(value: &str) -> bool {
    let trimmed = value.trim();
    if trimmed.is_empty() {
        return false;
    }
    value_has_credential_shape(trimmed) || text_has_secret(trimmed)
}
fn sha256_bytes(bytes: &[u8]) -> [u8; 32] {
    let mut hasher = Sha256::new();
    hasher.update(bytes);
    let digest = hasher.finalize();
    let mut out = [0u8; 32];
    out.copy_from_slice(&digest);
    out
}

fn truncate_utf8(s: &str, max_bytes: usize) -> &str {
    if s.len() <= max_bytes {
        return s;
    }
    let mut end = max_bytes;
    while end > 0 && !s.is_char_boundary(end) {
        end -= 1;
    }
    &s[..end]
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;
    use tempfile::NamedTempFile;

    #[test]
    fn shared_env_cases_keep_public_settings_and_do_not_list_quoted_lines_as_keys() {
        let cases: serde_json::Value =
            serde_json::from_str(include_str!("../../../../tests/fixtures/devtools-masking.json")).unwrap();
        let keys = cases["secretEnv"].as_array().unwrap();
        let plain = cases["plainEnv"].as_object().unwrap();
        let mut raw = String::from("PRIVATE_KEY=\"begin\nMARKER=secret\nend\"\n");
        for key in keys {
            raw.push_str(&format!("{}=MARKER\n", key.as_str().unwrap()));
        }
        for (k, v) in plain {
            raw.push_str(&format!("{}={}\n", k, v.as_str().unwrap()));
        }
        let hidden = compare_env(&raw, "", false);
        assert_eq!(hidden.items.len(), keys.len() + plain.len() + 1);
        assert!(!export_env_diff_json(&hidden).contains("MARKER"));
        for (key, value) in plain {
            let item = hidden.items.iter().find(|row| &row.key == key).unwrap();
            assert!(!item.is_secret, "{key}");
            assert_eq!(item.left_display.as_deref(), value.as_str());
        }
        let shown = compare_env(&raw, "", true);
        assert!(shown
            .items
            .iter()
            .any(|i| i.left_display.as_deref() == Some("begin\nMARKER=secret\nend")));
    }

    #[test]
    fn streams_large_mixed_log_with_stack_traces_and_pagination() {
        let mut tmp = NamedTempFile::new().unwrap();
        let mut expected_errors = 0usize;

        for i in 0..15_000usize {
            match i % 10 {
                0 => {
                    expected_errors += 1;
                    writeln!(
                        tmp,
                        "{{\"timestamp\":\"2026-12-23T10:00:{:02}Z\",\"level\":\"error\",\"message\":\"db query failed #{i}\",\"request_id\":\"req-{i}\"}}",
                        i % 60
                    )
                    .unwrap();
                }
                5 => {
                    expected_errors += 1;
                    writeln!(tmp, "2026-12-23 10:01:{:02} ERROR worker crashed on job {i}", i % 60).unwrap();
                    writeln!(tmp, "    at com.example.Worker.run(Worker.java:88)").unwrap();
                    writeln!(tmp, "    at com.example.Pool.dispatch(Pool.java:42)").unwrap();
                }
                2 | 7 => {
                    writeln!(
                        tmp,
                        "2026-12-23T10:02:{:02}Z [WARN] retry scheduled for item {i}",
                        i % 60
                    )
                    .unwrap();
                }
                _ => {
                    writeln!(
                        tmp,
                        "{{\"time\":\"2026-12-23T10:03:{:02}Z\",\"level\":\"info\",\"msg\":\"heartbeat {i}\"}}",
                        i % 60
                    )
                    .unwrap();
                }
            }
        }
        tmp.flush().unwrap();

        let page1 = read_log_page(
            tmp.path(),
            &LogQuery {
                offset_line: 0,
                limit: 50,
                levels: vec!["error".to_owned()],
                search: None,
                case_sensitive: false,
            },
        )
        .unwrap();

        assert_eq!(page1.entries.len(), 50);
        assert_eq!(page1.total_matches, expected_errors);
        assert!(page1.has_more);
        assert!(page1.total_lines_scanned >= 15_000);
        assert!(page1.bytes_read > 0);
        assert!(page1.entries.iter().all(|e| e.level == "ERROR" && e.matched));

        // Verify structured JSONL entry and plain text stack trace entry both parsed cleanly.
        assert!(page1.entries[0].structured_fields.is_some());
        assert_eq!(page1.entries[1].stack_frames.len(), 2);
        assert!(page1.entries[1].stack_frames[0].contains("Worker.java:88"));

        // Second page starts right after first page without overlap.
        let page2 = read_log_page(
            tmp.path(),
            &LogQuery {
                offset_line: 50,
                limit: 50,
                levels: vec!["ERROR".to_owned()],
                search: None,
                case_sensitive: false,
            },
        )
        .unwrap();
        assert_eq!(page2.entries.len(), 50);
        assert_eq!(page2.total_matches, expected_errors);
        assert!(page2.entries[0].line_number > page1.entries[49].line_number);

        // Search inside stack trace frames works.
        let frame_search = read_log_page(
            tmp.path(),
            &LogQuery {
                offset_line: 0,
                limit: 10,
                levels: vec!["ERROR".to_owned()],
                search: Some("Pool.dispatch".to_owned()),
                case_sensitive: true,
            },
        )
        .unwrap();
        assert_eq!(frame_search.entries.len(), 10);
        assert_eq!(frame_search.total_matches, 1_500);
    }

    #[test]
    fn env_diff_masks_secrets_by_default_and_never_leaks_to_json() {
        let left = r#"
# Application config
APP_ENV=staging
PORT=8080
export API_SECRET="SUPER_SECRET_LEFT_VALUE_9911"
DB_PASSWORD=LEFT_DB_PASS_XYZ_777
JWT_SAMPLE=eyJhbGciOiJIUzI1NiIsInR5cCI6IkpXVCJ9.eyJzdWIiOiIxMjM0NTY3ODkwIn0.SflKxwRJSMeKKF2QT4fwpMeJf36POk6yJV_adQssw5c
SAME_TOKEN="IDENTICAL_SECRET_TOKEN_ABC"
"#;
        let right = r#"
APP_ENV=production
PORT=8080
API_SECRET="SUPER_SECRET_RIGHT_VALUE_2244"
DB_PASSWORD=RIGHT_DB_PASS_ABC_888
JWT_SAMPLE=eyJhbGciOiJIUzI1NiIsInR5cCI6IkpXVCJ9.eyJzdWIiOiIxMjM0NTY3ODkwIn0.SflKxwRJSMeKKF2QT4fwpMeJf36POk6yJV_adQssw5c
SAME_TOKEN="IDENTICAL_SECRET_TOKEN_ABC"
NEW_FLAG=enabled # trailing comment
"#;

        let report = compare_env(left, right, false);
        assert!(!report.reveal_secrets);
        assert_eq!(report.added_count, 1);
        assert_eq!(report.removed_count, 0);
        assert_eq!(report.changed_count, 3); // APP_ENV, API_SECRET, DB_PASSWORD
        assert_eq!(report.unchanged_count, 3); // PORT, JWT_SAMPLE, SAME_TOKEN
        assert_eq!(report.masked_count, 4); // API_SECRET, DB_PASSWORD, JWT_SAMPLE, SAME_TOKEN

        let api_item = report.items.iter().find(|i| i.key == "API_SECRET").unwrap();
        assert_eq!(api_item.status, EnvDiffStatus::Changed);
        assert!(api_item.is_secret);
        assert!(api_item.left_display.as_deref().unwrap().starts_with("[MASKED]"));

        let same_token = report.items.iter().find(|i| i.key == "SAME_TOKEN").unwrap();
        assert_eq!(same_token.status, EnvDiffStatus::Unchanged);
        assert!(same_token.is_secret);

        let exported = export_env_diff_json(&report);
        for forbidden in [
            "SUPER_SECRET_LEFT_VALUE_9911",
            "SUPER_SECRET_RIGHT_VALUE_2244",
            "LEFT_DB_PASS_XYZ_777",
            "RIGHT_DB_PASS_ABC_888",
            "IDENTICAL_SECRET_TOKEN_ABC",
            "SflKxwRJSMeKKF2QT4fwpMeJf36POk6yJV_adQssw5c",
        ] {
            assert!(!exported.contains(forbidden), "leaked secret {forbidden} in export");
        }
        assert!(exported.contains("production"));
        assert!(exported.contains("enabled"));
    }

    #[test]
    fn env_diff_masks_webhooks_reset_links_and_credentials_under_plain_names() {
        let raw = r#"
PLAIN_PAGE=https://example.test/docs?page=2
NOTIFY_LINK=https://example.test/reset/ENV_MARKER_RESET
SLACK_ENDPOINT=https://hooks.slack.com/services/T000/B000/ENV_MARKER_WEBHOOK
SOME_FIELD=ghp_ENV_MARKER_TOKEN
BEARER_NOTE="Bearer ENV_MARKER_BEARER"
OTP_CODE=123456
POSTGRES_TARGET=postgres://user:ENV_MARKER_DB@db.example/app
"#;
        let report = compare_env(raw, raw, false);
        assert!(!report.reveal_secrets);
        let exported = export_env_diff_json(&report);
        for secret in [
            "ENV_MARKER_RESET",
            "ENV_MARKER_WEBHOOK",
            "ENV_MARKER_TOKEN",
            "ENV_MARKER_BEARER",
            "ENV_MARKER_DB",
            "123456",
        ] {
            assert!(!exported.contains(secret), "leaked {secret}: {exported}");
        }
        assert!(exported.contains("https://example.test/docs?page=2"));
        assert!(report.items.iter().find(|i| i.key == "NOTIFY_LINK").unwrap().is_secret);
        assert!(
            report
                .items
                .iter()
                .find(|i| i.key == "SLACK_ENDPOINT")
                .unwrap()
                .is_secret
        );
        assert!(report.items.iter().find(|i| i.key == "SOME_FIELD").unwrap().is_secret);
        let plain = report.items.iter().find(|i| i.key == "PLAIN_PAGE").unwrap();
        assert!(!plain.is_secret, "a plain page URL is not a secret");
    }

    #[test]
    fn env_export_masks_values_even_if_a_report_item_was_not_marked_secret() {
        let report = EnvCompareReport {
            reveal_secrets: false,
            items: vec![EnvDiffItem {
                key: "UNEXPECTED".into(),
                status: EnvDiffStatus::Changed,
                is_secret: false,
                left_display: Some("ghp_EXPORT_MARKER_LEFT".into()),
                right_display: Some("https://hooks.slack.com/services/T/B/EXPORT_MARKER_RIGHT".into()),
            }],
            added_count: 0,
            removed_count: 0,
            changed_count: 1,
            unchanged_count: 0,
            masked_count: 0,
        };
        let exported = export_env_diff_json(&report);
        assert!(!exported.contains("EXPORT_MARKER"), "{exported}");
        assert!(exported.contains("[MASKED]"));
    }

    #[test]
    fn env_diff_can_reveal_when_explicitly_requested() {
        let report = compare_env("API_SECRET=alpha\n", "API_SECRET=beta\n", true);
        assert!(report.reveal_secrets);
        assert_eq!(report.masked_count, 0);
        assert_eq!(report.items[0].left_display.as_deref(), Some("alpha"));
        assert_eq!(report.items[0].right_display.as_deref(), Some("beta"));
    }

    #[test]
    fn handles_utf8_and_rust_python_stack_traces_without_panicking() {
        let mut tmp = NamedTempFile::new().unwrap();
        writeln!(tmp, "2026-12-23ééé non-ascii prefix line").unwrap();
        writeln!(tmp, "ééééééééé plain utf8 line").unwrap();
        writeln!(tmp, "2026-12-23T12:00:00Z ERROR python worker failed").unwrap();
        writeln!(tmp, "Traceback (most recent call last):").unwrap();
        writeln!(tmp, "  File \"app.py\", line 14, in run").unwrap();
        writeln!(tmp, "    raise ValueError('bad')").unwrap();
        writeln!(tmp, "ValueError: bad").unwrap();
        writeln!(tmp, "2026-12-23T12:00:01Z FATAL rust thread panicked").unwrap();
        writeln!(tmp, "stack backtrace:").unwrap();
        writeln!(tmp, "   0: worker::run").unwrap();
        writeln!(tmp, "             at ./src/main.rs:42:9").unwrap();
        tmp.flush().unwrap();

        let page = read_log_page(tmp.path(), &LogQuery::default()).unwrap();
        assert_eq!(page.entries.len(), 4);
        assert_eq!(page.entries[2].level, "ERROR");
        assert_eq!(page.entries[2].stack_frames.len(), 4);
        assert_eq!(page.entries[3].level, "FATAL");
        assert_eq!(page.entries[3].stack_frames.len(), 3);
    }
}
