//! Structured, plain-text, spreadsheet and Word document comparisons, regression profiles and neutral reports.
use crate::devtools::structured::{layout_json, unique_json, ExactJson as Value};
use crate::{ooxml, text::esc};
use ff_core::{
    Area, DiffLineKind, FfError, FileDiffReport, Result, StructuredDiffItem, TextDiffLine, TextDiffOptions, Warning,
};
use roxmltree::{Document, Node};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::{
    collections::{BTreeMap, BTreeSet, HashMap},
    fmt::Write,
    hash::Hash,
    io::{Cursor, Read},
};

const REPORT_VERSION: u32 = 1;
const MAX_TEXT_BYTES: usize = 64 << 20;
const MAX_TEXT_LINES: usize = 250_000;
const MAX_JSON_BYTES: usize = 64 << 20;
const MAX_JSON_DEPTH: usize = 128;
const MAX_STRUCTURED_ITEMS: usize = 200_000;
const MAX_ARCHIVE_PART: u64 = 64 << 20;
const MAX_ARCHIVE_MEDIA: u64 = 64 << 20;
const MAX_ARCHIVE_TOTAL: u64 = 512 << 20;
const MAX_XLSX_SHEETS: usize = 256;
const MAX_XLSX_CELLS: usize = 500_000;
const MAX_DOCX_BLOCKS: usize = 100_000;
const MAX_LCS_CELLS: usize = 4_000_000;
const LOOKAHEAD_WINDOW: usize = 64;
const MAX_VALUE_PREVIEW_CHARS: usize = 512;

type Zip<'a> = zip::ZipArchive<Cursor<&'a [u8]>>;

// ---- Regression profiles (C04) ----

/// Reusable comparison settings and explicit ignore rules for regression checks.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct CompareProfile {
    pub version: u32,
    pub kind: Option<String>,
    pub text_options: TextDiffOptions,
    /// JSON Pointer paths or prefixes to ignore (e.g. `"/generatedAt"`).
    pub ignored_json_paths: Vec<String>,
    /// Line or structured patterns to ignore (supports `*`, `?`, `^`, `$` and substring matching).
    pub ignored_regexes: Vec<String>,
    /// Page rectangles in PDF points ignored on every page.
    pub ignored_pdf_areas: Vec<Area>,
    /// Inclusive absolute numeric tolerance for structured numeric comparisons.
    pub numeric_tolerance: Option<f64>,
    /// Visual lightness/colour tolerance (0..=255) for PDF or picture comparisons.
    pub visual_tolerance: Option<u8>,
    /// Positional movement tolerance in points for PDF comparisons.
    pub shift_tolerance: Option<f32>,
}

impl Default for CompareProfile {
    fn default() -> Self {
        Self {
            version: REPORT_VERSION,
            kind: None,
            text_options: TextDiffOptions::default(),
            ignored_json_paths: Vec::new(),
            ignored_regexes: Vec::new(),
            ignored_pdf_areas: Vec::new(),
            numeric_tolerance: None,
            visual_tolerance: None,
            shift_tolerance: None,
        }
    }
}

/// Applies ignore paths, pattern filters and numeric tolerance from a profile to a report, updating counts.
pub fn apply_profile(report: &mut FileDiffReport, profile: &CompareProfile) {
    if !profile.ignored_json_paths.is_empty()
        || !profile.ignored_regexes.is_empty()
        || profile.numeric_tolerance.is_some()
    {
        report.structured.retain(|item| {
            if matches_ignored_path(&item.path, &profile.ignored_json_paths) {
                return false;
            }
            if matches_any_pattern(&item.path, &profile.ignored_regexes)
                || item
                    .left_value
                    .as_deref()
                    .is_some_and(|v| matches_any_pattern(v, &profile.ignored_regexes))
                || item
                    .right_value
                    .as_deref()
                    .is_some_and(|v| matches_any_pattern(v, &profile.ignored_regexes))
            {
                return false;
            }
            if let Some(tol) = profile.numeric_tolerance.filter(|t| t.is_finite() && *t >= 0.0) {
                if within_numeric_tolerance(item, tol) {
                    return false;
                }
            }
            true
        });
    }

    if !profile.ignored_regexes.is_empty() {
        for line in &mut report.text_lines {
            if line.kind != DiffLineKind::Context
                && (matches_any_pattern(&line.left_text, &profile.ignored_regexes)
                    || matches_any_pattern(&line.right_text, &profile.ignored_regexes))
            {
                line.kind = DiffLineKind::Context;
            }
        }
    }

    recount_report(report);
}

fn within_numeric_tolerance(item: &StructuredDiffItem, tol: f64) -> bool {
    if item.kind != DiffLineKind::Changed {
        return false;
    }
    let (Some(l), Some(r)) = (item.left_value.as_deref(), item.right_value.as_deref()) else {
        return false;
    };
    if tol == 0.0 {
        return false;
    }
    // Work in a common decimal unit, so a rounded float cannot mask a difference in an identifier.
    let exact = || -> Option<bool> {
        let a = decimal(l.trim())?;
        let b = decimal(r.trim())?;
        let tolerance = decimal(&tol.to_string())?;
        let unit = a.2.min(b.2).min(tolerance.2);
        let scaled = |(negative, digits, exp): (bool, String, i64)| -> Option<i128> {
            if digits.is_empty() {
                return Some(0);
            }
            let n = digits.parse::<i128>().ok()?;
            let shift = u32::try_from(exp.checked_sub(unit)?).ok()?;
            let value = n.checked_mul(10i128.checked_pow(shift)?)?;
            Some(if negative { -value } else { value })
        };
        Some(scaled(a)?.abs_diff(scaled(b)?) <= scaled(tolerance)? as u128)
    };
    if let Some(within) = exact() {
        return within;
    }
    // For extreme scales apply tolerance only when the difference exceeds rounding uncertainty.
    let (Ok(lv), Ok(rv)) = (l.trim().parse::<f64>(), r.trim().parse::<f64>()) else {
        return false;
    };
    let uncertainty = (lv.abs() + rv.abs()) * f64::EPSILON;
    lv.is_finite() && rv.is_finite() && (lv - rv).abs() + uncertainty < tol
}

fn matches_ignored_path(path: &str, ignored: &[String]) -> bool {
    ignored.iter().any(|prefix| {
        let p = prefix.trim();
        if p.is_empty() {
            return false;
        }
        path == p
            || path
                .strip_prefix(p)
                .is_some_and(|rest| rest.starts_with('/') || rest.starts_with('#'))
    })
}

fn matches_any_pattern(text: &str, patterns: &[String]) -> bool {
    patterns.iter().any(|p| {
        let p = p.trim();
        !p.is_empty() && simple_pattern_match(p, text)
    })
}

/// Bounded matcher supporting `^`, `$`, `.*`, `*` and `?` without backtracking blowups.
fn simple_pattern_match(pattern: &str, text: &str) -> bool {
    let anchored_start = pattern.starts_with('^');
    let anchored_end = pattern.ends_with('$');
    let core = pattern.strip_prefix('^').unwrap_or(pattern);
    let core = core.strip_suffix('$').unwrap_or(core);
    let normalized = core.replace(".*", "*");
    let pat_chars: Vec<char> = normalized.chars().collect();
    let txt_chars: Vec<char> = text.chars().collect();
    if pat_chars.len() > 256 || txt_chars.len() > 16_384 {
        return text.contains(core);
    }
    if anchored_start && anchored_end {
        return wildcard_match(&pat_chars, &txt_chars);
    }
    if anchored_start {
        let mut p = pat_chars;
        p.push('*');
        return wildcard_match(&p, &txt_chars);
    }
    if anchored_end {
        let mut p = Vec::with_capacity(pat_chars.len() + 1);
        p.push('*');
        p.extend(pat_chars);
        return wildcard_match(&p, &txt_chars);
    }
    let mut p = Vec::with_capacity(pat_chars.len() + 2);
    p.push('*');
    p.extend(pat_chars);
    p.push('*');
    wildcard_match(&p, &txt_chars)
}

fn wildcard_match(pat: &[char], txt: &[char]) -> bool {
    let (mut pi, mut ti) = (0usize, 0usize);
    let (mut star_p, mut star_t) = (None, 0usize);
    while ti < txt.len() {
        if pi < pat.len() && (pat[pi] == '?' || pat[pi] == txt[ti]) {
            pi += 1;
            ti += 1;
        } else if pi < pat.len() && pat[pi] == '*' {
            star_p = Some(pi);
            star_t = ti;
            pi += 1;
        } else if let Some(sp) = star_p {
            pi = sp + 1;
            star_t += 1;
            ti = star_t;
        } else {
            return false;
        }
    }
    while pi < pat.len() && pat[pi] == '*' {
        pi += 1;
    }
    pi == pat.len()
}

fn recount_report(report: &mut FileDiffReport) {
    let mut added = 0usize;
    let mut removed = 0usize;
    let mut changed = 0usize;
    for line in &report.text_lines {
        match line.kind {
            DiffLineKind::Context => {}
            DiffLineKind::Added => added += 1,
            DiffLineKind::Removed => removed += 1,
            DiffLineKind::Changed => changed += 1,
        }
    }
    for item in &report.structured {
        match item.kind {
            DiffLineKind::Context => {}
            DiffLineKind::Added => added += 1,
            DiffLineKind::Removed => removed += 1,
            DiffLineKind::Changed => changed += 1,
        }
    }
    report.added = added;
    report.removed = removed;
    report.changed = changed;
    report.equal = added == 0 && removed == 0 && changed == 0;
}

/// Process exit code for regression checks: `0` when equal, `1` when differences exist.
pub fn exit_code(report: &FileDiffReport) -> u8 {
    if report.equal {
        0
    } else {
        1
    }
}

// ---- Generic bounded LCS alignment ----

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum DiffOp {
    Equal(usize, usize),
    Remove(usize),
    Add(usize),
}

/// Computes an alignment between `left` and `right`, falling back to bounded anchor alignment
/// when the exact dynamic-programming table would exceed `MAX_LCS_CELLS`.
fn align_sequences<K: Eq + Hash>(left: &[K], right: &[K]) -> (Vec<DiffOp>, bool) {
    let mut prefix = 0usize;
    let min_len = left.len().min(right.len());
    while prefix < min_len && left[prefix] == right[prefix] {
        prefix += 1;
    }
    let mut suffix = 0usize;
    while prefix + suffix < min_len && left[left.len() - 1 - suffix] == right[right.len() - 1 - suffix] {
        suffix += 1;
    }

    let mut ops = Vec::with_capacity(left.len().max(right.len()));
    for i in 0..prefix {
        ops.push(DiffOp::Equal(i, i));
    }

    let mid_left = &left[prefix..left.len() - suffix];
    let mid_right = &right[prefix..right.len() - suffix];
    let approximated = align_middle(mid_left, mid_right, prefix, prefix, &mut ops);

    let left_tail_start = left.len() - suffix;
    let right_tail_start = right.len() - suffix;
    for k in 0..suffix {
        ops.push(DiffOp::Equal(left_tail_start + k, right_tail_start + k));
    }

    (ops, approximated)
}

fn align_middle<K: Eq + Hash>(
    left: &[K],
    right: &[K],
    left_offset: usize,
    right_offset: usize,
    out: &mut Vec<DiffOp>,
) -> bool {
    if left.is_empty() {
        for j in 0..right.len() {
            out.push(DiffOp::Add(right_offset + j));
        }
        return false;
    }
    if right.is_empty() {
        for i in 0..left.len() {
            out.push(DiffOp::Remove(left_offset + i));
        }
        return false;
    }
    if left.len().saturating_mul(right.len()) <= MAX_LCS_CELLS {
        exact_lcs(left, right, left_offset, right_offset, out);
        return false;
    }
    anchor_align(left, right, left_offset, right_offset, out)
}

fn exact_lcs<K: Eq>(left: &[K], right: &[K], left_offset: usize, right_offset: usize, out: &mut Vec<DiffOp>) {
    let m = left.len();
    let n = right.len();
    let cols = n + 1;
    let mut dp = vec![0u32; (m + 1) * cols];

    for i in (0..m).rev() {
        for j in (0..n).rev() {
            dp[i * cols + j] = if left[i] == right[j] {
                dp[(i + 1) * cols + (j + 1)] + 1
            } else {
                dp[(i + 1) * cols + j].max(dp[i * cols + (j + 1)])
            };
        }
    }

    let (mut i, mut j) = (0usize, 0usize);
    while i < m && j < n {
        if left[i] == right[j] {
            out.push(DiffOp::Equal(left_offset + i, right_offset + j));
            i += 1;
            j += 1;
        } else if dp[(i + 1) * cols + j] >= dp[i * cols + (j + 1)] {
            out.push(DiffOp::Remove(left_offset + i));
            i += 1;
        } else {
            out.push(DiffOp::Add(right_offset + j));
            j += 1;
        }
    }
    while i < m {
        out.push(DiffOp::Remove(left_offset + i));
        i += 1;
    }
    while j < n {
        out.push(DiffOp::Add(right_offset + j));
        j += 1;
    }
}

/// Patience-style unique anchor alignment for large diff regions, with bounded lookahead for gaps.
fn anchor_align<K: Eq + Hash>(
    left: &[K],
    right: &[K],
    left_offset: usize,
    right_offset: usize,
    out: &mut Vec<DiffOp>,
) -> bool {
    let mut left_counts: HashMap<&K, (usize, usize)> = HashMap::new();
    for (i, k) in left.iter().enumerate() {
        let entry = left_counts.entry(k).or_insert((0, i));
        entry.0 += 1;
        entry.1 = i;
    }
    let mut right_counts: HashMap<&K, (usize, usize)> = HashMap::new();
    for (j, k) in right.iter().enumerate() {
        let entry = right_counts.entry(k).or_insert((0, j));
        entry.0 += 1;
        entry.1 = j;
    }

    let mut pairs: Vec<(usize, usize)> = Vec::new();
    for (i, k) in left.iter().enumerate() {
        if left_counts.get(k).is_some_and(|(c, _)| *c == 1) {
            if let Some(&(1, j)) = right_counts.get(k) {
                pairs.push((i, j));
            }
        }
    }

    let anchors = longest_increasing_anchors(&pairs);
    let mut approx = false;
    let (mut li, mut ri) = (0usize, 0usize);

    for (al, ar) in anchors {
        let sl = &left[li..al];
        let sr = &right[ri..ar];
        if sl.len().saturating_mul(sr.len()) <= MAX_LCS_CELLS {
            exact_lcs(sl, sr, left_offset + li, right_offset + ri, out);
        } else {
            window_align(sl, sr, left_offset + li, right_offset + ri, out);
            approx = true;
        }
        out.push(DiffOp::Equal(left_offset + al, right_offset + ar));
        li = al + 1;
        ri = ar + 1;
    }

    let sl = &left[li..];
    let sr = &right[ri..];
    if sl.len().saturating_mul(sr.len()) <= MAX_LCS_CELLS {
        exact_lcs(sl, sr, left_offset + li, right_offset + ri, out);
    } else {
        window_align(sl, sr, left_offset + li, right_offset + ri, out);
        approx = true;
    }
    approx
}

fn longest_increasing_anchors(pairs: &[(usize, usize)]) -> Vec<(usize, usize)> {
    if pairs.is_empty() {
        return Vec::new();
    }
    let mut tails: Vec<usize> = Vec::new();
    let mut prev: Vec<Option<usize>> = vec![None; pairs.len()];

    for (idx, &(_, r)) in pairs.iter().enumerate() {
        let pos = tails.partition_point(|&tail_idx| pairs[tail_idx].1 < r);
        if pos > 0 {
            prev[idx] = Some(tails[pos - 1]);
        }
        if pos == tails.len() {
            tails.push(idx);
        } else {
            tails[pos] = idx;
        }
    }

    let mut result = Vec::with_capacity(tails.len());
    let mut cur = tails.last().copied();
    while let Some(idx) = cur {
        result.push(pairs[idx]);
        cur = prev[idx];
    }
    result.reverse();
    result
}

fn window_align<K: Eq>(left: &[K], right: &[K], left_offset: usize, right_offset: usize, out: &mut Vec<DiffOp>) {
    let (mut i, mut j) = (0usize, 0usize);
    while i < left.len() && j < right.len() {
        if left[i] == right[j] {
            out.push(DiffOp::Equal(left_offset + i, right_offset + j));
            i += 1;
            j += 1;
            continue;
        }
        let mut best: Option<(usize, usize)> = None;
        let max_l = (i + LOOKAHEAD_WINDOW).min(left.len());
        let max_r = (j + LOOKAHEAD_WINDOW).min(right.len());
        for dl in 0..(max_l - i) {
            for dr in 0..(max_r - j) {
                if dl == 0 && dr == 0 {
                    continue;
                }
                if best.is_some_and(|(bl, br)| dl + dr >= bl + br) {
                    continue;
                }
                if left[i + dl] == right[j + dr] {
                    best = Some((dl, dr));
                }
            }
        }
        if let Some((dl, dr)) = best {
            for k in 0..dl {
                out.push(DiffOp::Remove(left_offset + i + k));
            }
            for k in 0..dr {
                out.push(DiffOp::Add(right_offset + j + k));
            }
            i += dl;
            j += dr;
        } else {
            out.push(DiffOp::Remove(left_offset + i));
            out.push(DiffOp::Add(right_offset + j));
            i += 1;
            j += 1;
        }
    }
    while i < left.len() {
        out.push(DiffOp::Remove(left_offset + i));
        i += 1;
    }
    while j < right.len() {
        out.push(DiffOp::Add(right_offset + j));
        j += 1;
    }
}

// ---- 1. Text diff (C01) ----

struct RawLine<'a> {
    text: &'a str,
    ending: &'static str,
}

/// Compares two plain-text files with encoding detection, line-ending detection and line alignment.
pub fn diff_text(
    left: &[u8],
    right: &[u8],
    left_name: &str,
    right_name: &str,
    options: &TextDiffOptions,
) -> Result<FileDiffReport> {
    if left.len() > MAX_TEXT_BYTES || right.len() > MAX_TEXT_BYTES {
        return Err(FfError::invalid("the text file is too large to compare"));
    }
    let (left_str, left_enc) = decode_text(left, options.left_encoding.as_deref())?;
    let (right_str, right_enc) = decode_text(right, options.right_encoding.as_deref())?;

    let left_raw = split_raw_lines(&left_str);
    let right_raw = split_raw_lines(&right_str);
    if left_raw.len() > MAX_TEXT_LINES || right_raw.len() > MAX_TEXT_LINES {
        return Err(FfError::invalid("the text file has too many lines to compare"));
    }

    let left_eol = detect_line_ending(&left_raw);
    let right_eol = detect_line_ending(&right_raw);

    let left_keys: Vec<String> = left_raw.iter().map(|l| normalize_line(l, options)).collect();
    let right_keys: Vec<String> = right_raw.iter().map(|l| normalize_line(l, options)).collect();

    let (ops, approximated) = align_sequences(&left_keys, &right_keys);
    let text_lines = ops_to_text_lines(&ops, &left_raw, &right_raw);

    let mut warnings = Vec::new();
    if approximated {
        warnings.push(Warning::new(
            "diff-approximated",
            "large difference region was aligned with anchor matching",
        ));
    }

    let mut report = FileDiffReport {
        version: REPORT_VERSION,
        kind: "text".into(),
        equal: true,
        left_name: left_name.into(),
        right_name: right_name.into(),
        left_encoding: Some(left_enc),
        right_encoding: Some(right_enc),
        left_line_ending: Some(left_eol),
        right_line_ending: Some(right_eol),
        text_lines,
        structured: Vec::new(),
        added: 0,
        removed: 0,
        changed: 0,
        warnings,
    };
    recount_report(&mut report);
    Ok(report)
}

fn decode_text(bytes: &[u8], explicit: Option<&str>) -> Result<(String, String)> {
    if let Some(enc) = explicit.map(str::trim).filter(|s| !s.is_empty()) {
        return match enc.to_ascii_lowercase().as_str() {
            "utf-8" | "utf8" => {
                let body = bytes.strip_prefix(&[0xEF, 0xBB, 0xBF]).unwrap_or(bytes);
                let s = std::str::from_utf8(body).map_err(|_| FfError::damaged("the text file is not valid UTF-8"))?;
                Ok((s.to_owned(), "UTF-8".into()))
            }
            "utf-8-bom" | "utf8-bom" => {
                let body = bytes.strip_prefix(&[0xEF, 0xBB, 0xBF]).unwrap_or(bytes);
                let s = std::str::from_utf8(body).map_err(|_| FfError::damaged("the text file is not valid UTF-8"))?;
                Ok((s.to_owned(), "UTF-8-BOM".into()))
            }
            "utf-16le" | "utf-16-le" | "utf16le" => {
                let body = bytes.strip_prefix(&[0xFF, 0xFE]).unwrap_or(bytes);
                Ok((decode_utf16(body, false)?, "UTF-16LE".into()))
            }
            "utf-16be" | "utf-16-be" | "utf16be" => {
                let body = bytes.strip_prefix(&[0xFE, 0xFF]).unwrap_or(bytes);
                Ok((decode_utf16(body, true)?, "UTF-16BE".into()))
            }
            "utf-16" | "utf16" => {
                if let Some(body) = bytes.strip_prefix(&[0xFE, 0xFF]) {
                    Ok((decode_utf16(body, true)?, "UTF-16BE".into()))
                } else {
                    let body = bytes.strip_prefix(&[0xFF, 0xFE]).unwrap_or(bytes);
                    Ok((decode_utf16(body, false)?, "UTF-16LE".into()))
                }
            }
            "latin-1" | "latin1" | "iso-8859-1" => {
                let s: String = bytes.iter().map(|&b| b as char).collect();
                Ok((s, "Latin-1".into()))
            }
            "ascii" | "us-ascii" => {
                if bytes.iter().any(|&b| b >= 0x80) {
                    return Err(FfError::damaged("the text file contains non-ASCII bytes"));
                }
                let s = std::str::from_utf8(bytes).map_err(|_| FfError::damaged("the text file is not valid ASCII"))?;
                Ok((s.to_owned(), "ASCII".into()))
            }
            _ => Err(FfError::unsupported(format!("text encoding “{enc}”"))),
        };
    }

    if let Some(body) = bytes.strip_prefix(&[0xEF, 0xBB, 0xBF]) {
        if let Ok(s) = std::str::from_utf8(body) {
            return Ok((s.to_owned(), "UTF-8-BOM".into()));
        }
    }
    if let Some(body) = bytes.strip_prefix(&[0xFF, 0xFE]) {
        if body.len().is_multiple_of(2) {
            if let Ok(s) = decode_utf16(body, false) {
                return Ok((s, "UTF-16LE".into()));
            }
        }
    }
    if let Some(body) = bytes.strip_prefix(&[0xFE, 0xFF]) {
        if body.len().is_multiple_of(2) {
            if let Ok(s) = decode_utf16(body, true) {
                return Ok((s, "UTF-16BE".into()));
            }
        }
    }
    if bytes.len() >= 4 && bytes.len().is_multiple_of(2) && bytes.contains(&0) {
        let pairs = bytes.len() / 2;
        let even_zero = bytes.iter().step_by(2).filter(|&&b| b == 0).count();
        let odd_zero = bytes.iter().skip(1).step_by(2).filter(|&&b| b == 0).count();
        if odd_zero * 3 >= pairs && even_zero == 0 {
            if let Ok(s) = decode_utf16(bytes, false) {
                return Ok((s, "UTF-16LE".into()));
            }
        } else if even_zero * 3 >= pairs && odd_zero == 0 {
            if let Ok(s) = decode_utf16(bytes, true) {
                return Ok((s, "UTF-16BE".into()));
            }
        }
    }
    if let Ok(s) = std::str::from_utf8(bytes) {
        return Ok((s.to_owned(), "UTF-8".into()));
    }
    let s: String = bytes.iter().map(|&b| b as char).collect();
    Ok((s, "Latin-1".into()))
}

fn decode_utf16(bytes: &[u8], big_endian: bool) -> Result<String> {
    if !bytes.len().is_multiple_of(2) {
        return Err(FfError::damaged("UTF-16 text has an odd number of bytes"));
    }
    let units = bytes.as_chunks::<2>().0.iter().map(|c| {
        if big_endian {
            u16::from_be_bytes(*c)
        } else {
            u16::from_le_bytes(*c)
        }
    });
    char::decode_utf16(units)
        .collect::<std::result::Result<String, _>>()
        .map_err(|_| FfError::damaged("UTF-16 text contains an invalid surrogate pair"))
}

fn split_raw_lines(s: &str) -> Vec<RawLine<'_>> {
    let bytes = s.as_bytes();
    let mut lines = Vec::new();
    let mut start = 0usize;
    let mut i = 0usize;
    while i < bytes.len() {
        match bytes[i] {
            b'\r' => {
                if bytes.get(i + 1) == Some(&b'\n') {
                    lines.push(RawLine {
                        text: &s[start..i],
                        ending: "\r\n",
                    });
                    i += 2;
                } else {
                    lines.push(RawLine {
                        text: &s[start..i],
                        ending: "\r",
                    });
                    i += 1;
                }
                start = i;
            }
            b'\n' => {
                lines.push(RawLine {
                    text: &s[start..i],
                    ending: "\n",
                });
                i += 1;
                start = i;
            }
            _ => i += 1,
        }
    }
    if start < bytes.len() {
        lines.push(RawLine {
            text: &s[start..],
            ending: "",
        });
    }
    lines
}

fn detect_line_ending(lines: &[RawLine<'_>]) -> String {
    let (mut crlf, mut lf, mut cr) = (0usize, 0usize, 0usize);
    for l in lines {
        match l.ending {
            "\r\n" => crlf += 1,
            "\n" => lf += 1,
            "\r" => cr += 1,
            _ => {}
        }
    }
    match (crlf > 0, lf > 0, cr > 0) {
        (false, false, false) => "None".into(),
        (true, false, false) => "CRLF".into(),
        (false, true, false) => "LF".into(),
        (false, false, true) => "CR".into(),
        _ => "Mixed".into(),
    }
}

fn normalize_line(line: &RawLine<'_>, options: &TextDiffOptions) -> String {
    let mut key = if options.ignore_whitespace {
        line.text.split_whitespace().collect::<Vec<_>>().join(" ")
    } else {
        line.text.to_owned()
    };
    if options.ignore_case {
        key = key.to_lowercase();
    }
    if !options.ignore_line_endings {
        key.push_str(line.ending);
    }
    key
}

fn ops_to_text_lines(ops: &[DiffOp], left: &[RawLine<'_>], right: &[RawLine<'_>]) -> Vec<TextDiffLine> {
    let mut out = Vec::with_capacity(ops.len());
    let mut idx = 0usize;
    while idx < ops.len() {
        match ops[idx] {
            DiffOp::Equal(li, ri) => {
                out.push(TextDiffLine {
                    kind: DiffLineKind::Context,
                    left_line: Some(li + 1),
                    right_line: Some(ri + 1),
                    left_text: left[li].text.to_owned(),
                    right_text: right[ri].text.to_owned(),
                });
                idx += 1;
            }
            DiffOp::Remove(_) | DiffOp::Add(_) => {
                let mut removes = Vec::new();
                let mut adds = Vec::new();
                while idx < ops.len() {
                    match ops[idx] {
                        DiffOp::Remove(li) => {
                            removes.push(li);
                            idx += 1;
                        }
                        DiffOp::Add(ri) => {
                            adds.push(ri);
                            idx += 1;
                        }
                        DiffOp::Equal(_, _) => break,
                    }
                }
                let paired = removes.len().min(adds.len());
                for k in 0..paired {
                    let li = removes[k];
                    let ri = adds[k];
                    out.push(TextDiffLine {
                        kind: DiffLineKind::Changed,
                        left_line: Some(li + 1),
                        right_line: Some(ri + 1),
                        left_text: left[li].text.to_owned(),
                        right_text: right[ri].text.to_owned(),
                    });
                }
                for &li in &removes[paired..] {
                    out.push(TextDiffLine {
                        kind: DiffLineKind::Removed,
                        left_line: Some(li + 1),
                        right_line: None,
                        left_text: left[li].text.to_owned(),
                        right_text: String::new(),
                    });
                }
                for &ri in &adds[paired..] {
                    out.push(TextDiffLine {
                        kind: DiffLineKind::Added,
                        left_line: None,
                        right_line: Some(ri + 1),
                        left_text: String::new(),
                        right_text: right[ri].text.to_owned(),
                    });
                }
            }
        }
    }
    out
}

// ---- 2. Semantic JSON diff (C01) ----

/// Compares two JSON documents semantically: object keys are order-independent, arrays are order-sensitive.
pub fn diff_json(left: &[u8], right: &[u8], left_name: &str, right_name: &str) -> Result<FileDiffReport> {
    if left.len() > MAX_JSON_BYTES || right.len() > MAX_JSON_BYTES {
        return Err(FfError::invalid("the JSON file is too large to compare"));
    }
    let left_body = left.strip_prefix(&[0xEF, 0xBB, 0xBF]).unwrap_or(left);
    let right_body = right.strip_prefix(&[0xEF, 0xBB, 0xBF]).unwrap_or(right);

    let left_val = unique_json(
        std::str::from_utf8(left_body).map_err(|_| FfError::damaged("the left JSON file is not UTF-8"))?,
        true,
    )?;
    let right_val = unique_json(
        std::str::from_utf8(right_body).map_err(|_| FfError::damaged("the right JSON file is not UTF-8"))?,
        true,
    )?;

    let mut items = Vec::new();
    let mut truncated = false;
    compare_json_values(&left_val, &right_val, "", 0, &mut items, &mut truncated)?;

    let mut warnings = Vec::new();
    if truncated {
        warnings.push(Warning::new(
            "diff-truncated",
            "comparison stopped after reaching the maximum number of differences",
        ));
    }

    let mut report = FileDiffReport {
        version: REPORT_VERSION,
        kind: "json".into(),
        equal: true,
        left_name: left_name.into(),
        right_name: right_name.into(),
        left_encoding: Some(if left.starts_with(&[0xEF, 0xBB, 0xBF]) {
            "UTF-8-BOM".into()
        } else {
            "UTF-8".into()
        }),
        right_encoding: Some(if right.starts_with(&[0xEF, 0xBB, 0xBF]) {
            "UTF-8-BOM".into()
        } else {
            "UTF-8".into()
        }),
        left_line_ending: None,
        right_line_ending: None,
        text_lines: Vec::new(),
        structured: items,
        added: 0,
        removed: 0,
        changed: 0,
        warnings,
    };
    recount_report(&mut report);
    Ok(report)
}

fn escape_json_pointer(token: &str) -> String {
    token.replace('~', "~0").replace('/', "~1")
}

fn json_path_or_root(path: &str) -> String {
    if path.is_empty() {
        "/".into()
    } else {
        path.into()
    }
}

fn compact_json_preview(val: &Value) -> String {
    let raw = match val {
        Value::String(s) => serde_json::to_string(s).unwrap_or_default(),
        Value::Null => "null".into(),
        Value::Bool(b) => b.to_string(),
        Value::Number(n) => (*n).to_owned(),
        Value::Array(_, raw) | Value::Object(_, raw) => layout_json(raw, 0),
    };
    truncate_chars(&raw, MAX_VALUE_PREVIEW_CHARS)
}

fn truncate_chars(s: &str, max: usize) -> String {
    if s.chars().count() <= max {
        return s.to_owned();
    }
    let mut out: String = s.chars().take(max.saturating_sub(3)).collect();
    out.push_str("...");
    out
}

/// Sign, significant digits and decimal exponent, without allocating padding for large exponents.
fn decimal(raw: &str) -> Option<(bool, String, i64)> {
    let (part, power) = match raw.split_once(['e', 'E']) {
        Some((part, exp)) => (part, exp.parse::<i64>().ok()?),
        None => (raw, 0),
    };
    let unsigned = part.strip_prefix(['+', '-']).unwrap_or(part);
    if unsigned.matches('.').count() > 1 {
        return None;
    }
    let digits = unsigned.replace('.', "");
    if digits.is_empty() || !digits.bytes().all(|d| d.is_ascii_digit()) {
        return None;
    }
    let digits = digits.trim_start_matches('0');
    if digits.is_empty() {
        return Some((false, String::new(), 0));
    }
    let significant = digits.trim_end_matches('0');
    let places = part.split_once('.').map_or(0, |(_, f)| f.len());
    let shift = (digits.len() - significant.len()) as i64 - places as i64;
    Some((raw.starts_with('-'), significant.into(), power.checked_add(shift)?))
}

/// Compare the exact decimal digits, including scientific notation, without rounding identifiers.
fn numbers_equal(a: &str, b: &str) -> bool {
    if a == b {
        return true;
    }
    matches!((decimal(a),decimal(b)), (Some(x),Some(y)) if x == y)
}

fn compare_json_values(
    left: &Value,
    right: &Value,
    path: &str,
    depth: usize,
    out: &mut Vec<StructuredDiffItem>,
    truncated: &mut bool,
) -> Result<()> {
    if depth > MAX_JSON_DEPTH {
        return Err(FfError::invalid("the JSON file is nested too deeply to compare"));
    }
    if out.len() >= MAX_STRUCTURED_ITEMS {
        *truncated = true;
        return Ok(());
    }

    match (left, right) {
        (Value::Null, Value::Null) => Ok(()),
        (Value::Bool(a), Value::Bool(b)) if a == b => Ok(()),
        (Value::String(a), Value::String(b)) if a == b => Ok(()),
        (Value::Number(a), Value::Number(b)) if numbers_equal(a, b) => Ok(()),
        (Value::Object(lmap, _), Value::Object(rmap, _)) => {
            let mut keys: BTreeSet<&str> = BTreeSet::new();
            for k in lmap.keys() {
                keys.insert(k.as_str());
            }
            for k in rmap.keys() {
                keys.insert(k.as_str());
            }
            for key in keys {
                if out.len() >= MAX_STRUCTURED_ITEMS {
                    *truncated = true;
                    return Ok(());
                }
                let child_path = format!("{path}/{}", escape_json_pointer(key));
                match (lmap.get(key), rmap.get(key)) {
                    (Some(lv), Some(rv)) => {
                        compare_json_values(lv, rv, &child_path, depth + 1, out, truncated)?;
                    }
                    (Some(lv), None) => out.push(StructuredDiffItem {
                        path: child_path,
                        kind: DiffLineKind::Removed,
                        left_value: Some(compact_json_preview(lv)),
                        right_value: None,
                        detail: "property removed".into(),
                    }),
                    (None, Some(rv)) => out.push(StructuredDiffItem {
                        path: child_path,
                        kind: DiffLineKind::Added,
                        left_value: None,
                        right_value: Some(compact_json_preview(rv)),
                        detail: "property added".into(),
                    }),
                    (None, None) => {}
                }
            }
            Ok(())
        }
        (Value::Array(larr, _), Value::Array(rarr, _)) => {
            let max_len = larr.len().max(rarr.len());
            for i in 0..max_len {
                if out.len() >= MAX_STRUCTURED_ITEMS {
                    *truncated = true;
                    return Ok(());
                }
                let child_path = format!("{path}/{i}");
                match (larr.get(i), rarr.get(i)) {
                    (Some(lv), Some(rv)) => {
                        compare_json_values(lv, rv, &child_path, depth + 1, out, truncated)?;
                    }
                    (Some(lv), None) => out.push(StructuredDiffItem {
                        path: child_path,
                        kind: DiffLineKind::Removed,
                        left_value: Some(compact_json_preview(lv)),
                        right_value: None,
                        detail: "array item removed".into(),
                    }),
                    (None, Some(rv)) => out.push(StructuredDiffItem {
                        path: child_path,
                        kind: DiffLineKind::Added,
                        left_value: None,
                        right_value: Some(compact_json_preview(rv)),
                        detail: "array item added".into(),
                    }),
                    (None, None) => {}
                }
            }
            Ok(())
        }
        (l, r) => {
            let detail = if std::mem::discriminant(l) != std::mem::discriminant(r) {
                "type changed"
            } else {
                "value changed"
            };
            out.push(StructuredDiffItem {
                path: json_path_or_root(path),
                kind: DiffLineKind::Changed,
                left_value: Some(compact_json_preview(l)),
                right_value: Some(compact_json_preview(r)),
                detail: detail.into(),
            });
            Ok(())
        }
    }
}

// ---- Shared ZIP & XML helpers ----

fn check_zip_budget(z: &mut Zip<'_>, label: &str) -> Result<()> {
    let mut total = 0u64;
    for i in 0..z.len() {
        let f = z
            .by_index(i)
            .map_err(|_| FfError::damaged(format!("the {label} package is damaged")))?;
        total = total.saturating_add(f.size());
        if total > MAX_ARCHIVE_TOTAL {
            return Err(FfError::MemoryBudget {
                needed_mib: total >> 20,
                budget_mib: MAX_ARCHIVE_TOTAL >> 20,
            });
        }
    }
    Ok(())
}

fn read_zip_text(z: &mut Zip<'_>, name: &str, label: &str) -> Result<Option<String>> {
    let Ok(f) = z.by_name(name) else {
        return Ok(None);
    };
    if f.size() > MAX_ARCHIVE_PART {
        return Err(FfError::invalid(format!("this {label} is too large to compare")));
    }
    let mut buf = String::new();
    // Bounded read protects against headers that under-report uncompressed size.
    f.take(MAX_ARCHIVE_PART + 1)
        .read_to_string(&mut buf)
        .map_err(|_| FfError::damaged(format!("the {label} package is damaged")))?;
    if buf.len() as u64 > MAX_ARCHIVE_PART {
        return Err(FfError::invalid(format!("this {label} is too large to compare")));
    }
    Ok(Some(buf))
}

fn read_zip_bytes(z: &mut Zip<'_>, name: &str, limit: u64, label: &str) -> Result<Option<Vec<u8>>> {
    let Ok(f) = z.by_name(name) else {
        return Ok(None);
    };
    if f.size() > limit {
        return Err(FfError::invalid(format!(
            "an embedded part in this {label} is too large"
        )));
    }
    let mut buf = Vec::new();
    f.take(limit + 1)
        .read_to_end(&mut buf)
        .map_err(|_| FfError::damaged(format!("the {label} package is damaged")))?;
    if buf.len() as u64 > limit {
        return Err(FfError::invalid(format!(
            "an embedded part in this {label} is too large"
        )));
    }
    Ok(Some(buf))
}

/// Resolves an OOXML relationship target relative to `base_dir` (e.g. `"xl"` or `"word"`).
fn resolve_ooxml_target(base_dir: &str, target: &str) -> Option<String> {
    let raw = target.replace('\\', "/");
    let combined = if let Some(abs) = raw.strip_prefix('/') {
        abs.to_owned()
    } else if base_dir.is_empty() {
        raw
    } else {
        format!("{base_dir}/{raw}")
    };
    let mut parts: Vec<&str> = Vec::new();
    for seg in combined.split('/') {
        match seg {
            "" | "." => {}
            ".." => {
                parts.pop()?;
            }
            s => parts.push(s),
        }
    }
    (!parts.is_empty()).then(|| parts.join("/"))
}

fn xml_attr<'a>(node: Node<'a, '_>, name: &str) -> Option<&'a str> {
    node.attributes().find(|a| a.name() == name).map(|a| a.value())
}

fn xml_descendants<'a>(node: Node<'a, 'a>, local_name: &'static str) -> impl Iterator<Item = Node<'a, 'a>> {
    node.descendants().filter(move |n| n.tag_name().name() == local_name)
}

fn sha256_hex(bytes: &[u8]) -> String {
    let mut h = Sha256::new();
    h.update(bytes);
    let digest = h.finalize();
    digest.iter().map(|b| format!("{b:02x}")).collect()
}

// ---- 3. Spreadsheet (XLSX) cell & formula diff (C01) ----

#[derive(Debug, Clone, PartialEq, Eq)]
struct XlsxCell {
    numeric: bool,
    coord: String,
    value: String,
    formula: Option<String>,
}

struct XlsxSheetData {
    name: String,
    cells: BTreeMap<(u32, u32), XlsxCell>,
}

struct XlsxWorkbook {
    sheet_order: Vec<String>,
    sheets: BTreeMap<String, XlsxSheetData>,
}

/// Compares every sheet, cell cached value and cell formula between two XLSX workbooks.
pub fn diff_xlsx(left: &[u8], right: &[u8], left_name: &str, right_name: &str) -> Result<FileDiffReport> {
    let left_wb = parse_xlsx(left)?;
    let right_wb = parse_xlsx(right)?;

    let mut structured = Vec::new();
    let mut truncated = false;

    let left_names: BTreeSet<&str> = left_wb.sheet_order.iter().map(String::as_str).collect();
    let right_names: BTreeSet<&str> = right_wb.sheet_order.iter().map(String::as_str).collect();

    for name in &left_wb.sheet_order {
        if !right_names.contains(name.as_str()) {
            push_item(
                &mut structured,
                &mut truncated,
                StructuredDiffItem {
                    path: format!("sheet:{name}"),
                    kind: DiffLineKind::Removed,
                    left_value: Some(name.clone()),
                    right_value: None,
                    detail: "sheet removed".into(),
                },
            );
        }
    }
    for name in &right_wb.sheet_order {
        if !left_names.contains(name.as_str()) {
            push_item(
                &mut structured,
                &mut truncated,
                StructuredDiffItem {
                    path: format!("sheet:{name}"),
                    kind: DiffLineKind::Added,
                    left_value: None,
                    right_value: Some(name.clone()),
                    detail: "sheet added".into(),
                },
            );
        }
    }

    let common_left: Vec<&str> = left_wb
        .sheet_order
        .iter()
        .map(String::as_str)
        .filter(|n| right_names.contains(*n))
        .collect();
    let common_right: Vec<&str> = right_wb
        .sheet_order
        .iter()
        .map(String::as_str)
        .filter(|n| left_names.contains(*n))
        .collect();
    if common_left != common_right {
        push_item(
            &mut structured,
            &mut truncated,
            StructuredDiffItem {
                path: "workbook/sheets".into(),
                kind: DiffLineKind::Changed,
                left_value: Some(common_left.join(", ")),
                right_value: Some(common_right.join(", ")),
                detail: "sheet order changed".into(),
            },
        );
    }

    for sheet_name in common_left {
        if truncated {
            break;
        }
        let (Some(ls), Some(rs)) = (left_wb.sheets.get(sheet_name), right_wb.sheets.get(sheet_name)) else {
            continue;
        };
        let mut coords: BTreeSet<(u32, u32)> = BTreeSet::new();
        for &k in ls.cells.keys() {
            coords.insert(k);
        }
        for &k in rs.cells.keys() {
            coords.insert(k);
        }
        for key in coords {
            if truncated {
                break;
            }
            match (ls.cells.get(&key), rs.cells.get(&key)) {
                (Some(lc), None) => {
                    let detail = if lc.formula.is_some() {
                        "cell with formula removed"
                    } else {
                        "cell removed"
                    };
                    push_item(
                        &mut structured,
                        &mut truncated,
                        StructuredDiffItem {
                            path: format!("{}!{}", ls.name, lc.coord),
                            kind: DiffLineKind::Removed,
                            left_value: Some(format_xlsx_cell_summary(lc)),
                            right_value: None,
                            detail: detail.into(),
                        },
                    );
                }
                (None, Some(rc)) => {
                    let detail = if rc.formula.is_some() {
                        "cell with formula added"
                    } else {
                        "cell added"
                    };
                    push_item(
                        &mut structured,
                        &mut truncated,
                        StructuredDiffItem {
                            path: format!("{}!{}", rs.name, rc.coord),
                            kind: DiffLineKind::Added,
                            left_value: None,
                            right_value: Some(format_xlsx_cell_summary(rc)),
                            detail: detail.into(),
                        },
                    );
                }
                (Some(lc), Some(rc)) => {
                    let value_diff =
                        lc.value != rc.value && !(lc.numeric && rc.numeric && numbers_equal(&lc.value, &rc.value));
                    let formula_diff = lc.formula != rc.formula;
                    if value_diff {
                        push_item(
                            &mut structured,
                            &mut truncated,
                            StructuredDiffItem {
                                path: format!("{}!{}", ls.name, lc.coord),
                                kind: DiffLineKind::Changed,
                                left_value: Some(lc.value.clone()),
                                right_value: Some(rc.value.clone()),
                                detail: "cell value changed".into(),
                            },
                        );
                    }
                    if formula_diff {
                        let detail = match (&lc.formula, &rc.formula, value_diff) {
                            (Some(_), Some(_), false) => "formula changed (cached value unchanged)",
                            (Some(_), Some(_), true) => "formula changed",
                            (Some(_), None, false) => "formula replaced with literal value (cached value unchanged)",
                            (Some(_), None, true) => "formula removed",
                            (None, Some(_), false) => "literal value replaced with formula (cached value unchanged)",
                            (None, Some(_), true) => "formula added",
                            (None, None, _) => "formula changed",
                        };
                        push_item(
                            &mut structured,
                            &mut truncated,
                            StructuredDiffItem {
                                path: format!("{}!{}#formula", ls.name, lc.coord),
                                kind: DiffLineKind::Changed,
                                left_value: lc.formula.as_ref().map(|f| format!("={f}")),
                                right_value: rc.formula.as_ref().map(|f| format!("={f}")),
                                detail: detail.into(),
                            },
                        );
                    }
                }
                (None, None) => {}
            }
        }
    }

    let mut warnings = Vec::new();
    if truncated {
        warnings.push(Warning::new(
            "diff-truncated",
            "comparison stopped after reaching the maximum number of differences",
        ));
    }

    let mut report = FileDiffReport {
        version: REPORT_VERSION,
        kind: "xlsx".into(),
        equal: true,
        left_name: left_name.into(),
        right_name: right_name.into(),
        left_encoding: None,
        right_encoding: None,
        left_line_ending: None,
        right_line_ending: None,
        text_lines: Vec::new(),
        structured,
        added: 0,
        removed: 0,
        changed: 0,
        warnings,
    };
    recount_report(&mut report);
    Ok(report)
}

fn format_xlsx_cell_summary(cell: &XlsxCell) -> String {
    match &cell.formula {
        Some(f) if cell.value.is_empty() => format!("={f}"),
        Some(f) => format!("{} (={f})", cell.value),
        None => cell.value.clone(),
    }
}

fn push_item(out: &mut Vec<StructuredDiffItem>, truncated: &mut bool, item: StructuredDiffItem) {
    if out.len() >= MAX_STRUCTURED_ITEMS {
        *truncated = true;
    } else {
        out.push(item);
    }
}

fn parse_xlsx(bytes: &[u8]) -> Result<XlsxWorkbook> {
    let bad = || FfError::damaged("the workbook is damaged");
    let mut z = zip::ZipArchive::new(Cursor::new(bytes)).map_err(|_| bad())?;
    check_zip_budget(&mut z, "workbook")?;

    let book_xml = read_zip_text(&mut z, "xl/workbook.xml", "workbook")?
        .ok_or_else(|| FfError::unsupported("this file is not an XLSX workbook"))?;
    let book_doc = Document::parse(&book_xml).map_err(|_| bad())?;

    let rels_xml = read_zip_text(&mut z, "xl/_rels/workbook.xml.rels", "workbook")?.ok_or_else(bad)?;
    let rels_doc = Document::parse(&rels_xml).map_err(|_| bad())?;

    let mut targets: HashMap<String, String> = HashMap::new();
    for rel in xml_descendants(rels_doc.root(), "Relationship") {
        if let (Some(id), Some(target)) = (xml_attr(rel, "Id"), xml_attr(rel, "Target")) {
            if let Some(resolved) = resolve_ooxml_target("xl", target) {
                targets.insert(id.to_owned(), resolved);
            }
        }
    }

    let shared_strings = match read_zip_text(&mut z, "xl/sharedStrings.xml", "workbook")? {
        Some(xml) => {
            let doc = Document::parse(&xml).map_err(|_| bad())?;
            xml_descendants(doc.root(), "si").map(xlsx_rich_text).collect()
        }
        None => Vec::new(),
    };

    let mut sheet_refs: Vec<(String, String)> = Vec::new();
    for s in xml_descendants(book_doc.root(), "sheet") {
        let Some(name) = xml_attr(s, "name") else { continue };
        let Some(id) = xml_attr(s, "id") else { continue };
        let Some(path) = targets.get(id) else { continue };
        sheet_refs.push((name.to_owned(), path.clone()));
        if sheet_refs.len() > MAX_XLSX_SHEETS {
            return Err(FfError::invalid("this workbook has too many sheets to compare"));
        }
    }

    let mut sheet_order = Vec::with_capacity(sheet_refs.len());
    let mut sheets = BTreeMap::new();
    let mut total_cells = 0usize;

    for (name, path) in sheet_refs {
        let xml = read_zip_text(&mut z, &path, "workbook")?.ok_or_else(bad)?;
        let doc = Document::parse(&xml).map_err(|_| bad())?;
        let cells = parse_xlsx_sheet(&doc, &shared_strings, &mut total_cells)?;
        sheet_order.push(name.clone());
        sheets.insert(name.clone(), XlsxSheetData { name, cells });
    }

    Ok(XlsxWorkbook { sheet_order, sheets })
}

fn parse_xlsx_sheet(
    doc: &Document<'_>,
    shared_strings: &[String],
    total_cells: &mut usize,
) -> Result<BTreeMap<(u32, u32), XlsxCell>> {
    let bad = || FfError::damaged("the workbook is damaged");
    let mut cells = BTreeMap::new();
    let mut shared_formulas: HashMap<String, String> = HashMap::new();
    let mut fallback_row = 0u32;

    for row in xml_descendants(doc.root(), "row") {
        fallback_row = xml_attr(row, "r")
            .and_then(|r| r.parse::<u32>().ok())
            .filter(|&r| r >= 1)
            .unwrap_or_else(|| fallback_row.saturating_add(1));

        let mut fallback_col = 0u32;
        for c in row.children().filter(|n| n.tag_name().name() == "c") {
            let (row_idx, col_idx, coord) = match xml_attr(c, "r").and_then(parse_cell_coord) {
                Some((r, col, norm)) => {
                    fallback_col = col.saturating_add(1);
                    (r, col, norm)
                }
                None => {
                    let col = fallback_col;
                    fallback_col = fallback_col.saturating_add(1);
                    let norm = format!("{}{}", ooxml::column(col as usize), fallback_row);
                    (fallback_row, col, norm)
                }
            };

            let formula = extract_xlsx_formula(c, &mut shared_formulas);
            let raw_v = c
                .children()
                .find(|v| v.tag_name().name() == "v")
                .and_then(|v| v.text())
                .unwrap_or("");

            let kind = xml_attr(c, "t").unwrap_or("n");
            let value = match kind {
                "s" => {
                    let idx: usize = raw_v.trim().parse().map_err(|_| bad())?;
                    shared_strings.get(idx).ok_or_else(bad)?.clone()
                }
                "inlineStr" => xlsx_rich_text(c),
                "str" | "e" => raw_v.to_owned(),
                "b" => {
                    if raw_v.trim() == "1" {
                        "true".into()
                    } else {
                        "false".into()
                    }
                }
                _ => {
                    if raw_v.trim().is_empty() {
                        String::new()
                    } else {
                        raw_v.trim().to_owned()
                    }
                }
            };

            if value.is_empty() && formula.is_none() {
                continue;
            }
            *total_cells += 1;
            if *total_cells > MAX_XLSX_CELLS {
                return Err(FfError::invalid("this workbook has too many cells to compare"));
            }
            cells.insert(
                (row_idx, col_idx),
                XlsxCell {
                    coord,
                    value,
                    formula,
                    numeric: kind == "n",
                },
            );
        }
    }

    Ok(cells)
}

fn extract_xlsx_formula(cell: Node<'_, '_>, shared_formulas: &mut HashMap<String, String>) -> Option<String> {
    let f = cell.children().find(|n| n.tag_name().name() == "f")?;
    let raw = f.text().unwrap_or("").trim();
    let text = raw.strip_prefix('=').unwrap_or(raw).trim();
    let f_type = xml_attr(f, "t").unwrap_or("");
    if f_type == "shared" {
        if let Some(si) = xml_attr(f, "si") {
            if !text.is_empty() {
                shared_formulas.insert(si.to_owned(), text.to_owned());
                return Some(text.to_owned());
            }
            if let Some(master) = shared_formulas.get(si) {
                return Some(format!("[shared:{si}] {master}"));
            }
            return Some(format!("[shared:{si}]"));
        }
    }
    if text.is_empty() {
        None
    } else {
        Some(text.to_owned())
    }
}

fn xlsx_rich_text(node: Node<'_, '_>) -> String {
    node.descendants()
        .filter(|t| t.tag_name().name() == "t" && !t.ancestors().any(|a| a.tag_name().name() == "rPh"))
        .filter_map(|t| t.text())
        .collect()
}

fn parse_cell_coord(r: &str) -> Option<(u32, u32, String)> {
    let trimmed = r.trim();
    let split = trimmed.find(|c: char| c.is_ascii_digit())?;
    let (letters, digits) = trimmed.split_at(split);
    if letters.is_empty() || letters.len() > 3 || !letters.bytes().all(|b| b.is_ascii_alphabetic()) {
        return None;
    }
    let row: u32 = digits.parse().ok().filter(|&n| (1..=1_048_576).contains(&n))?;
    let mut col = 0u32;
    for b in letters.bytes() {
        col = col
            .checked_mul(26)?
            .checked_add((b.to_ascii_uppercase() - b'A') as u32 + 1)?;
    }
    let col = col.checked_sub(1).filter(|&c| c < 16_384)?;
    Some((row, col, format!("{}{row}", letters.to_ascii_uppercase())))
}

// ---- 4. DOCX comparison (C02) ----

#[derive(Debug, Clone, PartialEq, Eq, Default)]
struct RunStyle {
    bold: bool,
    italic: bool,
    underline: String,
    font: String,
    size: String,
    color: String,
    style: String,
}

impl RunStyle {
    fn summary(&self) -> String {
        let mut parts = Vec::new();
        if !self.style.is_empty() {
            parts.push(format!("rStyle={}", self.style));
        }
        if !self.font.is_empty() {
            parts.push(format!("font={}", self.font));
        }
        if !self.size.is_empty() {
            parts.push(format!("sz={}", self.size));
        }
        if self.bold {
            parts.push("bold".into());
        }
        if self.italic {
            parts.push("italic".into());
        }
        if !self.underline.is_empty() {
            parts.push(format!("u={}", self.underline));
        }
        if !self.color.is_empty() {
            parts.push(format!("color={}", self.color));
        }
        if parts.is_empty() {
            "plain".into()
        } else {
            parts.join(",")
        }
    }
}

struct DocxParagraph {
    text: String,
    format_sig: String,
}

struct DocxTable {
    rows: Vec<Vec<String>>,
    fingerprint: String,
}

struct DocxImage {
    target: String,
    sha256: Option<String>,
    bytes_len: usize,
}

#[derive(Default)]
struct DocxUnsupported {
    complex_drawings: usize,
    equations: usize,
    tracked_changes: usize,
    ole_objects: usize,
    alternate_content: usize,
    missing_images: usize,
}

struct DocxContent {
    paragraphs: Vec<DocxParagraph>,
    tables: Vec<DocxTable>,
    images: Vec<DocxImage>,
    unsupported: DocxUnsupported,
}

/// Compares two DOCX files on paragraphs (LCS-aligned), formatting, tables, embedded image bytes (SHA-256)
/// and warns about unsupported Word layout constructs.
pub fn diff_docx(left: &[u8], right: &[u8], left_name: &str, right_name: &str) -> Result<FileDiffReport> {
    let left_doc = parse_docx(left)?;
    let right_doc = parse_docx(right)?;

    let mut structured = Vec::new();
    let mut truncated = false;
    let mut warnings = Vec::new();

    collect_docx_warnings(&left_doc.unsupported, &right_doc.unsupported, &mut warnings);

    // 1. Align paragraphs by text using LCS so an insertion does not mark later paragraphs as changed.
    let left_texts: Vec<&str> = left_doc.paragraphs.iter().map(|p| p.text.as_str()).collect();
    let right_texts: Vec<&str> = right_doc.paragraphs.iter().map(|p| p.text.as_str()).collect();
    let (para_ops, approx_para) = align_sequences(&left_texts, &right_texts);
    if approx_para {
        warnings.push(Warning::new(
            "diff-approximated",
            "large paragraph difference region was aligned with anchor matching",
        ));
    }
    compare_docx_paragraphs(
        &para_ops,
        &left_doc.paragraphs,
        &right_doc.paragraphs,
        &mut structured,
        &mut truncated,
    );

    // 2. Align tables by fingerprint using LCS, then align rows inside paired tables.
    let left_tbl_keys: Vec<&str> = left_doc.tables.iter().map(|t| t.fingerprint.as_str()).collect();
    let right_tbl_keys: Vec<&str> = right_doc.tables.iter().map(|t| t.fingerprint.as_str()).collect();
    let (tbl_ops, _) = align_sequences(&left_tbl_keys, &right_tbl_keys);
    compare_docx_tables(
        &tbl_ops,
        &left_doc.tables,
        &right_doc.tables,
        &mut structured,
        &mut truncated,
    );

    // 3. Align embedded images by SHA-256 content digest.
    let left_img_keys: Vec<String> = left_doc.images.iter().map(image_identity_key).collect();
    let right_img_keys: Vec<String> = right_doc.images.iter().map(image_identity_key).collect();
    let (img_ops, _) = align_sequences(&left_img_keys, &right_img_keys);
    compare_docx_images(
        &img_ops,
        &left_doc.images,
        &right_doc.images,
        &mut structured,
        &mut truncated,
    );

    if truncated {
        warnings.push(Warning::new(
            "diff-truncated",
            "comparison stopped after reaching the maximum number of differences",
        ));
    }

    let mut report = FileDiffReport {
        version: REPORT_VERSION,
        kind: "docx".into(),
        equal: true,
        left_name: left_name.into(),
        right_name: right_name.into(),
        left_encoding: None,
        right_encoding: None,
        left_line_ending: None,
        right_line_ending: None,
        text_lines: Vec::new(),
        structured,
        added: 0,
        removed: 0,
        changed: 0,
        warnings,
    };
    recount_report(&mut report);
    Ok(report)
}

fn image_identity_key(img: &DocxImage) -> String {
    match &img.sha256 {
        Some(h) => format!("sha256:{h}"),
        None => format!("missing:{}", img.target),
    }
}

fn format_image_label(img: &DocxImage) -> String {
    match &img.sha256 {
        Some(h) => {
            let short = &h[..h.len().min(16)];
            format!("{} ({} bytes, sha256:{short})", img.target, img.bytes_len)
        }
        None => format!("{} (unresolved image bytes)", img.target),
    }
}

fn compare_docx_paragraphs(
    ops: &[DiffOp],
    left: &[DocxParagraph],
    right: &[DocxParagraph],
    out: &mut Vec<StructuredDiffItem>,
    truncated: &mut bool,
) {
    let mut idx = 0usize;
    while idx < ops.len() && !*truncated {
        match ops[idx] {
            DiffOp::Equal(li, ri) => {
                if left[li].format_sig != right[ri].format_sig {
                    let path = if li == ri {
                        format!("paragraph/{}", ri + 1)
                    } else {
                        format!("paragraph/{}->{}", li + 1, ri + 1)
                    };
                    push_item(
                        out,
                        truncated,
                        StructuredDiffItem {
                            path,
                            kind: DiffLineKind::Changed,
                            left_value: Some(left[li].format_sig.clone()),
                            right_value: Some(right[ri].format_sig.clone()),
                            detail: "formatting changed".into(),
                        },
                    );
                }
                idx += 1;
            }
            DiffOp::Remove(_) | DiffOp::Add(_) => {
                let mut removes = Vec::new();
                let mut adds = Vec::new();
                while idx < ops.len() {
                    match ops[idx] {
                        DiffOp::Remove(li) => {
                            removes.push(li);
                            idx += 1;
                        }
                        DiffOp::Add(ri) => {
                            adds.push(ri);
                            idx += 1;
                        }
                        DiffOp::Equal(_, _) => break,
                    }
                }
                let paired = removes.len().min(adds.len());
                for k in 0..paired {
                    let li = removes[k];
                    let ri = adds[k];
                    let detail = if left[li].format_sig != right[ri].format_sig {
                        "paragraph text and formatting changed"
                    } else {
                        "paragraph text changed"
                    };
                    push_item(
                        out,
                        truncated,
                        StructuredDiffItem {
                            path: format!("paragraph/{}", ri + 1),
                            kind: DiffLineKind::Changed,
                            left_value: Some(truncate_chars(&left[li].text, MAX_VALUE_PREVIEW_CHARS)),
                            right_value: Some(truncate_chars(&right[ri].text, MAX_VALUE_PREVIEW_CHARS)),
                            detail: detail.into(),
                        },
                    );
                }
                for &li in &removes[paired..] {
                    push_item(
                        out,
                        truncated,
                        StructuredDiffItem {
                            path: format!("paragraph/{}", li + 1),
                            kind: DiffLineKind::Removed,
                            left_value: Some(truncate_chars(&left[li].text, MAX_VALUE_PREVIEW_CHARS)),
                            right_value: None,
                            detail: "paragraph removed".into(),
                        },
                    );
                }
                for &ri in &adds[paired..] {
                    push_item(
                        out,
                        truncated,
                        StructuredDiffItem {
                            path: format!("paragraph/{}", ri + 1),
                            kind: DiffLineKind::Added,
                            left_value: None,
                            right_value: Some(truncate_chars(&right[ri].text, MAX_VALUE_PREVIEW_CHARS)),
                            detail: "paragraph added".into(),
                        },
                    );
                }
            }
        }
    }
}

fn compare_docx_tables(
    ops: &[DiffOp],
    left: &[DocxTable],
    right: &[DocxTable],
    out: &mut Vec<StructuredDiffItem>,
    truncated: &mut bool,
) {
    let mut idx = 0usize;
    while idx < ops.len() && !*truncated {
        match ops[idx] {
            DiffOp::Equal(_, _) => idx += 1,
            DiffOp::Remove(_) | DiffOp::Add(_) => {
                let mut removes = Vec::new();
                let mut adds = Vec::new();
                while idx < ops.len() {
                    match ops[idx] {
                        DiffOp::Remove(li) => {
                            removes.push(li);
                            idx += 1;
                        }
                        DiffOp::Add(ri) => {
                            adds.push(ri);
                            idx += 1;
                        }
                        DiffOp::Equal(_, _) => break,
                    }
                }
                let paired = removes.len().min(adds.len());
                for k in 0..paired {
                    diff_single_docx_table(adds[k] + 1, &left[removes[k]], &right[adds[k]], out, truncated);
                }
                for &li in &removes[paired..] {
                    push_item(
                        out,
                        truncated,
                        StructuredDiffItem {
                            path: format!("table/{}", li + 1),
                            kind: DiffLineKind::Removed,
                            left_value: Some(format!("{} rows", left[li].rows.len())),
                            right_value: None,
                            detail: "table removed".into(),
                        },
                    );
                }
                for &ri in &adds[paired..] {
                    push_item(
                        out,
                        truncated,
                        StructuredDiffItem {
                            path: format!("table/{}", ri + 1),
                            kind: DiffLineKind::Added,
                            left_value: None,
                            right_value: Some(format!("{} rows", right[ri].rows.len())),
                            detail: "table added".into(),
                        },
                    );
                }
            }
        }
    }
}

fn diff_single_docx_table(
    table_num: usize,
    left: &DocxTable,
    right: &DocxTable,
    out: &mut Vec<StructuredDiffItem>,
    truncated: &mut bool,
) {
    let left_keys: Vec<String> = left.rows.iter().map(|r| r.join("\u{1F}")).collect();
    let right_keys: Vec<String> = right.rows.iter().map(|r| r.join("\u{1F}")).collect();
    let (row_ops, _) = align_sequences(&left_keys, &right_keys);

    let mut idx = 0usize;
    while idx < row_ops.len() && !*truncated {
        match row_ops[idx] {
            DiffOp::Equal(_, _) => idx += 1,
            DiffOp::Remove(_) | DiffOp::Add(_) => {
                let mut removes = Vec::new();
                let mut adds = Vec::new();
                while idx < row_ops.len() {
                    match row_ops[idx] {
                        DiffOp::Remove(li) => {
                            removes.push(li);
                            idx += 1;
                        }
                        DiffOp::Add(ri) => {
                            adds.push(ri);
                            idx += 1;
                        }
                        DiffOp::Equal(_, _) => break,
                    }
                }
                let paired = removes.len().min(adds.len());
                for k in 0..paired {
                    let lr = &left.rows[removes[k]];
                    let rr = &right.rows[adds[k]];
                    let max_cols = lr.len().max(rr.len());
                    for c in 0..max_cols {
                        match (lr.get(c), rr.get(c)) {
                            (Some(lv), Some(rv)) if lv != rv => push_item(
                                out,
                                truncated,
                                StructuredDiffItem {
                                    path: format!("table/{table_num}/row/{}/cell/{}", adds[k] + 1, c + 1),
                                    kind: DiffLineKind::Changed,
                                    left_value: Some(truncate_chars(lv, MAX_VALUE_PREVIEW_CHARS)),
                                    right_value: Some(truncate_chars(rv, MAX_VALUE_PREVIEW_CHARS)),
                                    detail: "table cell text changed".into(),
                                },
                            ),
                            (Some(lv), None) => push_item(
                                out,
                                truncated,
                                StructuredDiffItem {
                                    path: format!("table/{table_num}/row/{}/cell/{}", removes[k] + 1, c + 1),
                                    kind: DiffLineKind::Removed,
                                    left_value: Some(truncate_chars(lv, MAX_VALUE_PREVIEW_CHARS)),
                                    right_value: None,
                                    detail: "table cell removed".into(),
                                },
                            ),
                            (None, Some(rv)) => push_item(
                                out,
                                truncated,
                                StructuredDiffItem {
                                    path: format!("table/{table_num}/row/{}/cell/{}", adds[k] + 1, c + 1),
                                    kind: DiffLineKind::Added,
                                    left_value: None,
                                    right_value: Some(truncate_chars(rv, MAX_VALUE_PREVIEW_CHARS)),
                                    detail: "table cell added".into(),
                                },
                            ),
                            _ => {}
                        }
                    }
                }
                for &li in &removes[paired..] {
                    push_item(
                        out,
                        truncated,
                        StructuredDiffItem {
                            path: format!("table/{table_num}/row/{}", li + 1),
                            kind: DiffLineKind::Removed,
                            left_value: Some(truncate_chars(&left.rows[li].join(" | "), MAX_VALUE_PREVIEW_CHARS)),
                            right_value: None,
                            detail: "table row removed".into(),
                        },
                    );
                }
                for &ri in &adds[paired..] {
                    push_item(
                        out,
                        truncated,
                        StructuredDiffItem {
                            path: format!("table/{table_num}/row/{}", ri + 1),
                            kind: DiffLineKind::Added,
                            left_value: None,
                            right_value: Some(truncate_chars(&right.rows[ri].join(" | "), MAX_VALUE_PREVIEW_CHARS)),
                            detail: "table row added".into(),
                        },
                    );
                }
            }
        }
    }
}

fn compare_docx_images(
    ops: &[DiffOp],
    left: &[DocxImage],
    right: &[DocxImage],
    out: &mut Vec<StructuredDiffItem>,
    truncated: &mut bool,
) {
    let mut idx = 0usize;
    while idx < ops.len() && !*truncated {
        match ops[idx] {
            DiffOp::Equal(_, _) => idx += 1,
            DiffOp::Remove(_) | DiffOp::Add(_) => {
                let mut removes = Vec::new();
                let mut adds = Vec::new();
                while idx < ops.len() {
                    match ops[idx] {
                        DiffOp::Remove(li) => {
                            removes.push(li);
                            idx += 1;
                        }
                        DiffOp::Add(ri) => {
                            adds.push(ri);
                            idx += 1;
                        }
                        DiffOp::Equal(_, _) => break,
                    }
                }
                let paired = removes.len().min(adds.len());
                for k in 0..paired {
                    push_item(
                        out,
                        truncated,
                        StructuredDiffItem {
                            path: format!("image/{}", adds[k] + 1),
                            kind: DiffLineKind::Changed,
                            left_value: Some(format_image_label(&left[removes[k]])),
                            right_value: Some(format_image_label(&right[adds[k]])),
                            detail: "embedded image bytes changed".into(),
                        },
                    );
                }
                for &li in &removes[paired..] {
                    push_item(
                        out,
                        truncated,
                        StructuredDiffItem {
                            path: format!("image/{}", li + 1),
                            kind: DiffLineKind::Removed,
                            left_value: Some(format_image_label(&left[li])),
                            right_value: None,
                            detail: "embedded image removed".into(),
                        },
                    );
                }
                for &ri in &adds[paired..] {
                    push_item(
                        out,
                        truncated,
                        StructuredDiffItem {
                            path: format!("image/{}", ri + 1),
                            kind: DiffLineKind::Added,
                            left_value: None,
                            right_value: Some(format_image_label(&right[ri])),
                            detail: "embedded image added".into(),
                        },
                    );
                }
            }
        }
    }
}

fn collect_docx_warnings(left: &DocxUnsupported, right: &DocxUnsupported, out: &mut Vec<Warning>) {
    let items: [(&str, &str, usize, usize); 6] = [
        (
            "docx-complex-drawing",
            "complex drawings, shapes, SmartArt or charts were not compared visually",
            left.complex_drawings,
            right.complex_drawings,
        ),
        (
            "docx-equations",
            "Office Math equations (m:oMath) were not compared structurally",
            left.equations,
            right.equations,
        ),
        (
            "docx-tracked-changes",
            "tracked changes (w:ins/w:del) were found; deleted runs are excluded from paragraph text",
            left.tracked_changes,
            right.tracked_changes,
        ),
        (
            "docx-ole-objects",
            "embedded OLE objects (w:object) were not compared",
            left.ole_objects,
            right.ole_objects,
        ),
        (
            "docx-alternate-content",
            "markup compatibility blocks (mc:AlternateContent) were found; fallback branches were skipped",
            left.alternate_content,
            right.alternate_content,
        ),
        (
            "docx-unresolved-images",
            "linked or missing embedded images could not be hashed offline",
            left.missing_images,
            right.missing_images,
        ),
    ];
    for (code, message, l_count, r_count) in items {
        if l_count > 0 || r_count > 0 {
            out.push(Warning::new(
                code,
                format!("{message} (left: {l_count}, right: {r_count})"),
            ));
        }
    }
}

fn parse_docx(bytes: &[u8]) -> Result<DocxContent> {
    let bad = || FfError::damaged("the Word document is damaged");
    let mut z = zip::ZipArchive::new(Cursor::new(bytes)).map_err(|_| bad())?;
    check_zip_budget(&mut z, "Word document")?;

    let doc_xml = read_zip_text(&mut z, "word/document.xml", "Word document")?
        .ok_or_else(|| FfError::unsupported("this file is not a DOCX document"))?;
    let doc = Document::parse(&doc_xml).map_err(|_| bad())?;

    let mut rels: HashMap<String, (String, bool)> = HashMap::new();
    if let Some(rels_xml) = read_zip_text(&mut z, "word/_rels/document.xml.rels", "Word document")? {
        let rels_doc = Document::parse(&rels_xml).map_err(|_| bad())?;
        for rel in xml_descendants(rels_doc.root(), "Relationship") {
            if let (Some(id), Some(target)) = (xml_attr(rel, "Id"), xml_attr(rel, "Target")) {
                let external = xml_attr(rel, "TargetMode").is_some_and(|m| m.eq_ignore_ascii_case("external"));
                rels.insert(id.to_owned(), (target.to_owned(), external));
            }
        }
    }

    let mut unsupported = scan_docx_unsupported(&doc);
    let mut paragraphs = Vec::new();
    let mut tables = Vec::new();
    let mut images = Vec::new();
    let mut block_count = 0usize;

    let body = doc
        .root()
        .descendants()
        .find(|n| n.tag_name().name() == "body")
        .ok_or_else(bad)?;

    for child in body.children().filter(|n| n.is_element()) {
        block_count += 1;
        if block_count > MAX_DOCX_BLOCKS {
            return Err(FfError::invalid("this Word document has too many blocks to compare"));
        }
        match child.tag_name().name() {
            "p" => {
                let para = extract_docx_paragraph(child);
                if !para.text.is_empty() {
                    paragraphs.push(para);
                }
            }
            "tbl" => {
                tables.push(extract_docx_table(child));
            }
            _ => {}
        }
    }

    // Collect embedded image references in reading order across paragraphs and tables.
    let mut digest_cache: HashMap<String, Option<(String, usize)>> = HashMap::new();
    for node in body.descendants() {
        if in_fallback_or_del(node) {
            continue;
        }
        let rel_id = match node.tag_name().name() {
            "blip" => xml_attr(node, "embed").or_else(|| xml_attr(node, "link")),
            "imagedata" => xml_attr(node, "id"),
            _ => None,
        };
        let Some(rel_id) = rel_id else { continue };
        let Some((raw_target, external)) = rels.get(rel_id) else {
            unsupported.missing_images += 1;
            images.push(DocxImage {
                target: rel_id.to_owned(),
                sha256: None,
                bytes_len: 0,
            });
            continue;
        };
        if *external {
            unsupported.missing_images += 1;
            images.push(DocxImage {
                target: raw_target.clone(),
                sha256: None,
                bytes_len: 0,
            });
            continue;
        }
        let Some(zip_path) = resolve_ooxml_target("word", raw_target) else {
            unsupported.missing_images += 1;
            images.push(DocxImage {
                target: raw_target.clone(),
                sha256: None,
                bytes_len: 0,
            });
            continue;
        };
        let cached = if let Some(entry) = digest_cache.get(&zip_path) {
            entry.clone()
        } else {
            let entry = read_zip_bytes(&mut z, &zip_path, MAX_ARCHIVE_MEDIA, "Word document")?
                .map(|data| (sha256_hex(&data), data.len()));
            digest_cache.insert(zip_path.clone(), entry.clone());
            entry
        };
        match cached {
            Some((hash, len)) => images.push(DocxImage {
                target: raw_target.clone(),
                sha256: Some(hash),
                bytes_len: len,
            }),
            None => {
                unsupported.missing_images += 1;
                images.push(DocxImage {
                    target: raw_target.clone(),
                    sha256: None,
                    bytes_len: 0,
                });
            }
        }
    }

    Ok(DocxContent {
        paragraphs,
        tables,
        images,
        unsupported,
    })
}

fn scan_docx_unsupported(doc: &Document<'_>) -> DocxUnsupported {
    let mut info = DocxUnsupported::default();
    for node in doc.root().descendants().filter(|n| n.is_element()) {
        match node.tag_name().name() {
            "drawing" => {
                let has_blip = node.descendants().any(|d| d.tag_name().name() == "blip");
                let has_complex = node
                    .descendants()
                    .any(|d| matches!(d.tag_name().name(), "wsp" | "wgp" | "relIds" | "chart" | "txbxContent"));
                if has_complex || !has_blip {
                    info.complex_drawings += 1;
                }
            }
            "oMathPara" => info.equations += 1,
            "oMath" => {
                if !node.ancestors().any(|a| a.tag_name().name() == "oMathPara") {
                    info.equations += 1;
                }
            }
            "ins" | "del" => info.tracked_changes += 1,
            "object" => info.ole_objects += 1,
            "AlternateContent" => info.alternate_content += 1,
            _ => {}
        }
    }
    info
}

fn in_fallback_or_del(node: Node<'_, '_>) -> bool {
    node.ancestors()
        .any(|a| matches!(a.tag_name().name(), "Fallback" | "del" | "oMath" | "oMathPara"))
}

fn extract_docx_paragraph(p: Node<'_, '_>) -> DocxParagraph {
    let mut p_style = String::new();
    let mut p_align = String::new();
    if let Some(ppr) = p.children().find(|n| n.tag_name().name() == "pPr") {
        if let Some(st) = ppr.children().find(|n| n.tag_name().name() == "pStyle") {
            if let Some(v) = xml_attr(st, "val") {
                p_style = v.to_owned();
            }
        }
        if let Some(jc) = ppr.children().find(|n| n.tag_name().name() == "jc") {
            if let Some(v) = xml_attr(jc, "val") {
                p_align = v.to_owned();
            }
        }
    }

    let mut text = String::new();
    let mut merged_runs: Vec<RunStyle> = Vec::new();
    for node in p.descendants().filter(|n| n.tag_name().name() == "r") {
        if in_fallback_or_del(node) {
            continue;
        }
        // Avoid double-reading nested runs inside text boxes within drawings.
        if node.ancestors().any(|a| a != p && a.tag_name().name() == "p") {
            continue;
        }
        let mut run_text = String::new();
        for child in node.children() {
            match child.tag_name().name() {
                "t" => {
                    if let Some(t) = child.text() {
                        run_text.push_str(t);
                    }
                }
                "tab" => run_text.push('\t'),
                "br" | "cr" => run_text.push('\n'),
                _ => {}
            }
        }
        if run_text.is_empty() {
            continue;
        }
        text.push_str(&run_text);
        let style = extract_run_style(node);
        // Merge adjacent runs with identical formatting so revision-split runs do not create noise.
        if merged_runs.last() != Some(&style) {
            merged_runs.push(style);
        }
    }

    let mut sig_parts = Vec::new();
    if !p_style.is_empty() {
        sig_parts.push(format!("pStyle={p_style}"));
    }
    if !p_align.is_empty() {
        sig_parts.push(format!("align={p_align}"));
    }
    let runs_sig: Vec<String> = merged_runs.iter().map(RunStyle::summary).collect();
    sig_parts.push(format!("runs=[{}]", runs_sig.join("; ")));

    DocxParagraph {
        text,
        format_sig: sig_parts.join(" | "),
    }
}

fn extract_run_style(run: Node<'_, '_>) -> RunStyle {
    let mut style = RunStyle::default();
    let Some(rpr) = run.children().find(|n| n.tag_name().name() == "rPr") else {
        return style;
    };
    for prop in rpr.children().filter(|n| n.is_element()) {
        match prop.tag_name().name() {
            "b" => {
                style.bold = !matches!(xml_attr(prop, "val"), Some("0" | "false"));
            }
            "i" => {
                style.italic = !matches!(xml_attr(prop, "val"), Some("0" | "false"));
            }
            "u" => {
                let v = xml_attr(prop, "val").unwrap_or("single");
                if !v.eq_ignore_ascii_case("none") {
                    style.underline = v.to_owned();
                }
            }
            "rFonts" => {
                if let Some(f) = xml_attr(prop, "ascii")
                    .or_else(|| xml_attr(prop, "hAnsi"))
                    .or_else(|| xml_attr(prop, "cs"))
                    .or_else(|| xml_attr(prop, "eastAsia"))
                {
                    style.font = f.to_owned();
                }
            }
            "sz" => {
                if let Some(v) = xml_attr(prop, "val") {
                    style.size = v.to_owned();
                }
            }
            "color" => {
                if let Some(v) = xml_attr(prop, "val").filter(|v| !v.eq_ignore_ascii_case("auto")) {
                    style.color = v.to_ascii_uppercase();
                }
            }
            "rStyle" => {
                if let Some(v) = xml_attr(prop, "val") {
                    style.style = v.to_owned();
                }
            }
            _ => {}
        }
    }
    style
}

fn extract_docx_table(tbl: Node<'_, '_>) -> DocxTable {
    let mut rows = Vec::new();
    for tr in tbl.children().filter(|n| n.tag_name().name() == "tr") {
        let mut cells = Vec::new();
        for tc in tr.children().filter(|n| n.tag_name().name() == "tc") {
            let cell_text: Vec<String> = tc
                .children()
                .filter(|n| n.tag_name().name() == "p")
                .map(|p| extract_docx_paragraph(p).text)
                .filter(|t| !t.is_empty())
                .collect();
            cells.push(cell_text.join("\n"));
        }
        rows.push(cells);
    }
    let fingerprint = rows.iter().map(|r| r.join("\u{1F}")).collect::<Vec<_>>().join("\u{1E}");
    DocxTable { rows, fingerprint }
}

// ---- 5. Neutral Markdown & HTML reports (C04) ----

fn md_table_cell(s: &str) -> String {
    s.replace('\\', "\\\\")
        .replace('|', "\\|")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace("\r\n", " ")
        .replace(['\n', '\r'], " ")
}

fn diff_kind_label(kind: DiffLineKind) -> &'static str {
    match kind {
        DiffLineKind::Context => "unchanged",
        DiffLineKind::Added => "added",
        DiffLineKind::Removed => "removed",
        DiffLineKind::Changed => "changed",
    }
}

/// Renders a neutral Markdown summary of a comparison report with no tool or author branding.
pub fn render_markdown_report(report: &FileDiffReport) -> String {
    let mut out = String::new();
    out.push_str("# Comparison Report\n\n");
    let _ = writeln!(
        out,
        "- **Status**: {}",
        if report.equal { "Equal" } else { "Different" }
    );
    let _ = writeln!(out, "- **Kind**: {}", report.kind);
    let _ = writeln!(out, "- **Left**: {}", md_table_cell(&report.left_name));
    let _ = writeln!(out, "- **Right**: {}", md_table_cell(&report.right_name));
    if report.left_encoding.is_some() || report.right_encoding.is_some() {
        let _ = writeln!(
            out,
            "- **Encoding**: {} vs {}",
            report.left_encoding.as_deref().unwrap_or("-"),
            report.right_encoding.as_deref().unwrap_or("-")
        );
    }
    if report.left_line_ending.is_some() || report.right_line_ending.is_some() {
        let _ = writeln!(
            out,
            "- **Line endings**: {} vs {}",
            report.left_line_ending.as_deref().unwrap_or("-"),
            report.right_line_ending.as_deref().unwrap_or("-")
        );
    }
    let _ = writeln!(
        out,
        "- **Summary**: {} added, {} removed, {} changed",
        report.added, report.removed, report.changed
    );

    if !report.warnings.is_empty() {
        out.push_str("\n## Warnings\n\n");
        for w in &report.warnings {
            let _ = writeln!(out, "- `{}`: {}", w.code, w.detail);
        }
    }

    if !report.structured.is_empty() {
        out.push_str("\n## Structured Differences\n\n");
        out.push_str("| Path | Change | Left | Right | Detail |\n");
        out.push_str("| --- | --- | --- | --- | --- |\n");
        for item in &report.structured {
            let _ = writeln!(
                out,
                "| {} | {} | {} | {} | {} |",
                md_table_cell(&item.path),
                diff_kind_label(item.kind),
                md_table_cell(item.left_value.as_deref().unwrap_or("")),
                md_table_cell(item.right_value.as_deref().unwrap_or("")),
                md_table_cell(&item.detail),
            );
        }
    }

    if !report.text_lines.is_empty() {
        let max_ticks = report
            .text_lines
            .iter()
            .flat_map(|l| [&l.left_text, &l.right_text])
            .map(|s| max_backtick_run(s))
            .max()
            .unwrap_or(0);
        let fence = "`".repeat(max_ticks.max(2) + 1);
        out.push_str("\n## Text Differences\n\n");
        let _ = writeln!(out, "{fence}diff");
        for line in &report.text_lines {
            match line.kind {
                DiffLineKind::Context => {
                    let _ = writeln!(out, " {}", line.left_text);
                }
                DiffLineKind::Removed => {
                    let _ = writeln!(out, "-{}", line.left_text);
                }
                DiffLineKind::Added => {
                    let _ = writeln!(out, "+{}", line.right_text);
                }
                DiffLineKind::Changed => {
                    let _ = writeln!(out, "-{}", line.left_text);
                    let _ = writeln!(out, "+{}", line.right_text);
                }
            }
        }
        let _ = writeln!(out, "{fence}");
    }

    out
}

fn max_backtick_run(s: &str) -> usize {
    let (mut best, mut cur) = (0usize, 0usize);
    for b in s.bytes() {
        if b == b'`' {
            cur += 1;
            best = best.max(cur);
        } else {
            cur = 0;
        }
    }
    best
}

fn html_esc(s: &str) -> String {
    esc(s).replace('\'', "&#39;")
}

/// Renders a self-contained, inert HTML comparison report with no scripts and no tool or author branding.
pub fn render_html_report(report: &FileDiffReport) -> String {
    let mut out = String::new();
    out.push_str("<!DOCTYPE html>\n<html lang=\"en\">\n<head>\n<meta charset=\"utf-8\">\n");
    out.push_str("<title>Comparison Report</title>\n<style>\n");
    out.push_str("body{font-family:system-ui,-apple-system,sans-serif;line-height:1.45;max-width:72rem;margin:1.5rem auto;padding:0 1rem;color:#1b1f23;background:#fff}\n");
    out.push_str("h1,h2{margin-top:1.5rem;margin-bottom:.5rem}\n");
    out.push_str("table{width:100%;border-collapse:collapse;margin:.75rem 0;font-size:.9rem}\n");
    out.push_str("th,td{border:1px solid #d0d7de;padding:.35rem .5rem;text-align:left;vertical-align:top}\n");
    out.push_str("th{background:#f6f8fa}\n");
    out.push_str("td.num{width:3.5rem;text-align:right;color:#57606a;font-family:ui-monospace,monospace}\n");
    out.push_str("td.code{font-family:ui-monospace,monospace;white-space:pre-wrap;word-break:break-word}\n");
    out.push_str("tr.added{background:#dafbe1}tr.removed{background:#ffebe9}tr.changed{background:#fff8c5}\n");
    out.push_str(
        ".badge{display:inline-block;padding:.15rem .5rem;border-radius:999px;font-weight:600;font-size:.85rem}\n",
    );
    out.push_str(".badge-eq{background:#dafbe1;color:#116329}.badge-diff{background:#ffebe9;color:#82071e}\n");
    out.push_str("@media(prefers-color-scheme:dark){body{background:#0d1117;color:#c9d1d9}th{background:#161b22}th,td{border-color:#30363d}td.num{color:#8b949e}tr.added{background:#12261e}tr.removed{background:#2d1517}tr.changed{background:#2b220d}.badge-eq{background:#12261e;color:#7ee787}.badge-diff{background:#2d1517;color:#ffa198}}\n");
    out.push_str("</style>\n</head>\n<body>\n");
    out.push_str("<h1>Comparison Report</h1>\n");

    let (badge_cls, badge_txt) = if report.equal {
        ("badge-eq", "Equal")
    } else {
        ("badge-diff", "Different")
    };
    let _ = writeln!(out, "<p><span class=\"badge {badge_cls}\">{badge_txt}</span></p>");

    out.push_str("<table>\n<tbody>\n");
    let _ = writeln!(
        out,
        "<tr><th scope=\"row\">Kind</th><td>{}</td></tr>",
        html_esc(&report.kind)
    );
    let _ = writeln!(
        out,
        "<tr><th scope=\"row\">Left</th><td>{}</td></tr>",
        html_esc(&report.left_name)
    );
    let _ = writeln!(
        out,
        "<tr><th scope=\"row\">Right</th><td>{}</td></tr>",
        html_esc(&report.right_name)
    );
    if report.left_encoding.is_some() || report.right_encoding.is_some() {
        let _ = writeln!(
            out,
            "<tr><th scope=\"row\">Encoding</th><td>{} vs {}</td></tr>",
            html_esc(report.left_encoding.as_deref().unwrap_or("-")),
            html_esc(report.right_encoding.as_deref().unwrap_or("-"))
        );
    }
    if report.left_line_ending.is_some() || report.right_line_ending.is_some() {
        let _ = writeln!(
            out,
            "<tr><th scope=\"row\">Line endings</th><td>{} vs {}</td></tr>",
            html_esc(report.left_line_ending.as_deref().unwrap_or("-")),
            html_esc(report.right_line_ending.as_deref().unwrap_or("-"))
        );
    }
    let _ = writeln!(
        out,
        "<tr><th scope=\"row\">Summary</th><td>{} added, {} removed, {} changed</td></tr>",
        report.added, report.removed, report.changed
    );
    out.push_str("</tbody>\n</table>\n");

    if !report.warnings.is_empty() {
        out.push_str("<h2>Warnings</h2>\n<ul>\n");
        for w in &report.warnings {
            let _ = writeln!(
                out,
                "<li><code>{}</code>: {}</li>",
                html_esc(&w.code),
                html_esc(&w.detail)
            );
        }
        out.push_str("</ul>\n");
    }

    if !report.structured.is_empty() {
        out.push_str("<h2>Structured Differences</h2>\n<table>\n<thead>\n");
        out.push_str("<tr><th scope=\"col\">Path</th><th scope=\"col\">Change</th><th scope=\"col\">Left</th><th scope=\"col\">Right</th><th scope=\"col\">Detail</th></tr>\n");
        out.push_str("</thead>\n<tbody>\n");
        for item in &report.structured {
            let row_cls = diff_kind_label(item.kind);
            let _ = writeln!(
                out,
                "<tr class=\"{row_cls}\"><td class=\"code\">{}</td><td>{row_cls}</td><td class=\"code\">{}</td><td class=\"code\">{}</td><td>{}</td></tr>",
                html_esc(&item.path),
                html_esc(item.left_value.as_deref().unwrap_or("")),
                html_esc(item.right_value.as_deref().unwrap_or("")),
                html_esc(&item.detail),
            );
        }
        out.push_str("</tbody>\n</table>\n");
    }

    if !report.text_lines.is_empty() {
        out.push_str("<h2>Text Differences</h2>\n<table>\n<thead>\n");
        out.push_str("<tr><th scope=\"col\">L#</th><th scope=\"col\">Left</th><th scope=\"col\">R#</th><th scope=\"col\">Right</th></tr>\n");
        out.push_str("</thead>\n<tbody>\n");
        for line in &report.text_lines {
            let row_cls = diff_kind_label(line.kind);
            let lno = line.left_line.map_or_else(String::new, |n| n.to_string());
            let rno = line.right_line.map_or_else(String::new, |n| n.to_string());
            let _ = writeln!(
                out,
                "<tr class=\"{row_cls}\"><td class=\"num\">{lno}</td><td class=\"code\">{}</td><td class=\"num\">{rno}</td><td class=\"code\">{}</td></tr>",
                html_esc(&line.left_text),
                html_esc(&line.right_text),
            );
        }
        out.push_str("</tbody>\n</table>\n");
    }

    out.push_str("</body>\n</html>\n");
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ooxml::package;

    fn make_xlsx(sheets: &[(&str, &str)]) -> Vec<u8> {
        let ns = "xmlns=\"http://schemas.openxmlformats.org/spreadsheetml/2006/main\"";
        let rel_ns = "http://schemas.openxmlformats.org/officeDocument/2006/relationships";
        let mut sheet_tags = String::new();
        let mut rel_tags = String::new();
        let mut parts: Vec<(String, Vec<u8>)> = Vec::new();

        for (idx, (name, sheet_data)) in sheets.iter().enumerate() {
            let n = idx + 1;
            let _ = write!(
                sheet_tags,
                "<sheet name=\"{}\" sheetId=\"{n}\" r:id=\"rId{n}\"/>",
                esc(name)
            );
            let _ = write!(
                rel_tags,
                "<Relationship Id=\"rId{n}\" Type=\"{rel_ns}/worksheet\" Target=\"worksheets/sheet{n}.xml\"/>"
            );
            let xml = format!(
                "<?xml version=\"1.0\" encoding=\"UTF-8\"?><worksheet {ns}><sheetData>{sheet_data}</sheetData></worksheet>"
            );
            parts.push((format!("xl/worksheets/sheet{n}.xml"), xml.into_bytes()));
        }

        let wb = format!(
            "<?xml version=\"1.0\" encoding=\"UTF-8\"?><workbook {ns} xmlns:r=\"{rel_ns}\"><sheets>{sheet_tags}</sheets></workbook>"
        );
        let rels = format!(
            "<?xml version=\"1.0\" encoding=\"UTF-8\"?><Relationships xmlns=\"http://schemas.openxmlformats.org/package/2006/relationships\">{rel_tags}</Relationships>"
        );
        parts.push(("xl/workbook.xml".into(), wb.into_bytes()));
        parts.push(("xl/_rels/workbook.xml.rels".into(), rels.into_bytes()));
        package(&parts).unwrap()
    }

    fn make_docx(body_xml: &str, rels: &[(&str, &str)], media: &[(&str, &[u8])]) -> Vec<u8> {
        let w = "http://schemas.openxmlformats.org/wordprocessingml/2006/main";
        let r = "http://schemas.openxmlformats.org/officeDocument/2006/relationships";
        let m = "http://schemas.openxmlformats.org/officeDocument/2006/math";
        let mc = "http://schemas.openxmlformats.org/markup-compatibility/2006";
        let a = "http://schemas.openxmlformats.org/drawingml/2006/main";
        let doc_xml = format!(
            "<?xml version=\"1.0\" encoding=\"UTF-8\"?><w:document xmlns:w=\"{w}\" xmlns:r=\"{r}\" xmlns:m=\"{m}\" xmlns:mc=\"{mc}\" xmlns:a=\"{a}\"><w:body>{body_xml}</w:body></w:document>"
        );
        let mut rel_tags = String::new();
        for (id, target) in rels {
            let _ = write!(
                rel_tags,
                "<Relationship Id=\"{id}\" Type=\"{r}/image\" Target=\"{target}\"/>"
            );
        }
        let rels_xml = format!(
            "<?xml version=\"1.0\" encoding=\"UTF-8\"?><Relationships xmlns=\"http://schemas.openxmlformats.org/package/2006/relationships\">{rel_tags}</Relationships>"
        );
        let mut parts = vec![
            ("word/document.xml".into(), doc_xml.into_bytes()),
            ("word/_rels/document.xml.rels".into(), rels_xml.into_bytes()),
        ];
        for (path, data) in media {
            parts.push(((*path).into(), data.to_vec()));
        }
        package(&parts).unwrap()
    }

    #[test]
    fn exact_json_ids_and_repeated_fields_never_silently_match() {
        let compare = |a: &str, b: &str| diff_json(a.as_bytes(), b.as_bytes(), "a.json", "b.json");
        let a = "1234567890123456789012345";
        let b = "1234567890123456789012346";
        let report = compare(a, b).unwrap();
        assert!(!report.equal);
        assert_eq!(report.structured[0].left_value.as_deref(), Some(a));
        assert_eq!(report.structured[0].right_value.as_deref(), Some(b));
        assert!(!compare("1.000000000000000001", "1").unwrap().equal);
        assert!(compare("12.00e-1", "1.2").unwrap().equal);
        assert!(compare("-0.00", "0").unwrap().equal);
        assert!(!compare("1", r#""1""#).unwrap().equal);
        assert!(compare(r#"{"x":0,"\u0078":1}"#, r#"{"x":1}"#).is_err());
    }

    #[test]
    fn reordered_json_keys_compare_equal_and_reordered_arrays_differ() {
        let left = br#"{"user":{"name":"Ada","role":"admin"},"items":[1,2,3]}"#;
        let right_reordered_keys = br#"{"items":[1,2,3],"user":{"role":"admin","name":"Ada"}}"#;
        let equal_report = diff_json(left, right_reordered_keys, "left.json", "right.json").unwrap();
        assert!(equal_report.equal);
        assert_eq!(exit_code(&equal_report), 0);
        assert!(equal_report.structured.is_empty());

        let right_reordered_array = br#"{"user":{"name":"Ada","role":"admin"},"items":[1,3,2]}"#;
        let diff_report = diff_json(left, right_reordered_array, "left.json", "right.json").unwrap();
        assert!(!diff_report.equal);
        assert_eq!(exit_code(&diff_report), 1);
        assert_eq!(diff_report.changed, 2);
        assert_eq!(diff_report.structured[0].path, "/items/1");
        assert_eq!(diff_report.structured[1].path, "/items/2");
    }

    #[test]
    fn text_diff_respects_line_endings_and_whitespace_options() {
        let crlf = b"alpha\r\nbeta  gamma\r\n";
        let lf = b"alpha\nbeta gamma\n";

        let strict = diff_text(crlf, lf, "a.txt", "b.txt", &TextDiffOptions::default()).unwrap();
        assert!(!strict.equal);
        assert_eq!(strict.left_line_ending.as_deref(), Some("CRLF"));
        assert_eq!(strict.right_line_ending.as_deref(), Some("LF"));

        let ignore_eol = diff_text(
            crlf,
            lf,
            "a.txt",
            "b.txt",
            &TextDiffOptions {
                ignore_line_endings: true,
                ..Default::default()
            },
        )
        .unwrap();
        assert!(!ignore_eol.equal);
        assert_eq!(ignore_eol.changed, 1);

        let ignore_both = diff_text(
            crlf,
            lf,
            "a.txt",
            "b.txt",
            &TextDiffOptions {
                ignore_line_endings: true,
                ignore_whitespace: true,
                ..Default::default()
            },
        )
        .unwrap();
        assert!(ignore_both.equal);
        assert_eq!(exit_code(&ignore_both), 0);
    }

    #[test]
    fn text_diff_detects_utf16_and_latin1_encodings() {
        let mut utf16le = vec![0xFF, 0xFE];
        for unit in "hello\n".encode_utf16() {
            utf16le.extend_from_slice(&unit.to_le_bytes());
        }
        let utf8 = b"hello\n";
        let rep = diff_text(&utf16le, utf8, "u16.txt", "u8.txt", &TextDiffOptions::default()).unwrap();
        assert!(rep.equal);
        assert_eq!(rep.left_encoding.as_deref(), Some("UTF-16LE"));
        assert_eq!(rep.right_encoding.as_deref(), Some("UTF-8"));

        let latin1 = b"caf\xe9\n";
        let utf8_cafe = "café\n".as_bytes();
        let rep2 = diff_text(latin1, utf8_cafe, "l1.txt", "u8.txt", &TextDiffOptions::default()).unwrap();
        assert!(rep2.equal);
        assert_eq!(rep2.left_encoding.as_deref(), Some("Latin-1"));
    }

    #[test]
    fn profile_tolerance_and_workbook_comparison_do_not_round_away_differences() {
        let mut report = diff_json(b"1234567890123456789012345", b"1234567890123456789012346", "a", "b").unwrap();
        apply_profile(
            &mut report,
            &CompareProfile {
                numeric_tolerance: Some(0.01),
                ..Default::default()
            },
        );
        assert!(!report.equal);
        let mut edge = diff_json(b"1.01", b"1", "a", "b").unwrap();
        apply_profile(
            &mut edge,
            &CompareProfile {
                numeric_tolerance: Some(0.01),
                ..Default::default()
            },
        );
        assert!(edge.equal);
        let sheet = |a, b| {
            make_xlsx(&[(
                "Data",
                &format!(r#"<row r="1"><c r="A1"><v>{a}</v></c><c r="B1"><v>{b}</v></c></row>"#),
            )])
        };
        let a = sheet("1.000000000000000001", "12");
        let b = sheet("1.000000000000000002", "1.20e1");
        let comparison = diff_xlsx(&a, &b, "a", "b").unwrap();
        assert_eq!(comparison.changed, 1);
        assert_eq!(comparison.structured[0].path, "Data!A1");
    }

    #[test]
    fn xlsx_detects_formula_change_when_cached_values_match() {
        let left = make_xlsx(&[(
            "Budget",
            "<row r=\"1\"><c r=\"A1\"><v>4</v></c><c r=\"A2\"><v>6</v></c><c r=\"C1\"><f>A1+A2</f><v>10</v></c></row>",
        )]);
        let right = make_xlsx(&[(
            "Budget",
            "<row r=\"1\"><c r=\"A1\"><v>4</v></c><c r=\"A2\"><v>6</v></c><c r=\"C1\"><f>SUM(A1:A2)</f><v>10</v></c></row>",
        )]);

        let rep = diff_xlsx(&left, &right, "old.xlsx", "new.xlsx").unwrap();
        assert!(!rep.equal);
        assert_eq!(rep.changed, 1);
        assert_eq!(rep.structured.len(), 1);
        assert_eq!(rep.structured[0].path, "Budget!C1#formula");
        assert_eq!(rep.structured[0].left_value.as_deref(), Some("=A1+A2"));
        assert_eq!(rep.structured[0].right_value.as_deref(), Some("=SUM(A1:A2)"));
        assert!(rep.structured[0].detail.contains("cached value unchanged"));

        // Replacing a formula with a literal holding the same cached value is also detected.
        let literal = make_xlsx(&[(
            "Budget",
            "<row r=\"1\"><c r=\"A1\"><v>4</v></c><c r=\"A2\"><v>6</v></c><c r=\"C1\"><v>10</v></c></row>",
        )]);
        let rep_lit = diff_xlsx(&left, &literal, "old.xlsx", "lit.xlsx").unwrap();
        assert!(!rep_lit.equal);
        assert_eq!(rep_lit.changed, 1);
        assert_eq!(rep_lit.structured[0].path, "Budget!C1#formula");
        assert_eq!(rep_lit.structured[0].left_value.as_deref(), Some("=A1+A2"));
        assert_eq!(rep_lit.structured[0].right_value, None);
    }

    #[test]
    fn docx_inserting_one_paragraph_keeps_later_paragraphs_unchanged_and_flags_format_and_warnings() {
        let left = make_docx(
            concat!(
                "<w:p><w:r><w:t>First paragraph.</w:t></w:r></w:p>",
                "<w:p><w:r><w:t>Second paragraph.</w:t></w:r></w:p>",
                "<w:p><w:r><w:t>Third paragraph.</w:t></w:r></w:p>"
            ),
            &[("rId1", "media/pic1.png")],
            &[("word/media/pic1.png", b"PNG-A")],
        );
        let right = make_docx(
            concat!(
                "<w:p><w:r><w:t>First paragraph.</w:t></w:r></w:p>",
                "<w:p><w:r><w:t>Inserted paragraph.</w:t></w:r></w:p>",
                "<w:p><w:r><w:rPr><w:b/></w:rPr><w:t>Second paragraph.</w:t></w:r></w:p>",
                "<w:p><w:r><w:t>Third paragraph.</w:t></w:r></w:p>",
                "<m:oMath><m:r><m:t>x+1</m:t></m:r></m:oMath>"
            ),
            &[("rId1", "media/pic1.png")],
            &[("word/media/pic1.png", b"PNG-A")],
        );

        let rep = diff_docx(&left, &right, "left.docx", "right.docx").unwrap();
        assert!(!rep.equal);
        assert_eq!(rep.added, 1);
        assert_eq!(rep.removed, 0);
        assert_eq!(rep.changed, 1);
        assert!(rep
            .structured
            .iter()
            .any(|i| i.kind == DiffLineKind::Added && i.right_value.as_deref() == Some("Inserted paragraph.")));
        assert!(rep
            .structured
            .iter()
            .any(|i| i.kind == DiffLineKind::Changed && i.detail == "formatting changed"));
        assert!(!rep.structured.iter().any(|i| {
            i.left_value.as_deref() == Some("Third paragraph.") || i.right_value.as_deref() == Some("Third paragraph.")
        }));
        assert!(rep.warnings.iter().any(|w| w.code == "docx-equations"));
    }

    #[test]
    fn docx_compares_embedded_image_bytes_by_sha256() {
        let body = "<w:p><w:r><w:drawing><a:blip r:embed=\"rId1\"/></w:drawing></w:r></w:p>";
        let left = make_docx(
            body,
            &[("rId1", "media/img1.png")],
            &[("word/media/img1.png", b"IMG-1")],
        );
        let right_same = make_docx(
            "<w:p><w:r><w:drawing><a:blip r:embed=\"rId9\"/></w:drawing></w:r></w:p>",
            &[("rId9", "media/renamed.png")],
            &[("word/media/renamed.png", b"IMG-1")],
        );
        let right_diff = make_docx(
            body,
            &[("rId1", "media/img1.png")],
            &[("word/media/img1.png", b"IMG-2")],
        );

        let same_rep = diff_docx(&left, &right_same, "a.docx", "b.docx").unwrap();
        assert!(same_rep.equal);

        let diff_rep = diff_docx(&left, &right_diff, "a.docx", "b.docx").unwrap();
        assert!(!diff_rep.equal);
        assert_eq!(diff_rep.changed, 1);
        assert_eq!(diff_rep.structured[0].detail, "embedded image bytes changed");
    }

    #[test]
    fn reports_are_inert_and_free_of_branding() {
        let left = br#"{"a":1,"meta":"<script>alert(1)</script>"}"#;
        let right = br#"{"a":2,"meta":"safe"}"#;
        let rep = diff_json(left, right, "left.json", "right.json").unwrap();

        let md = render_markdown_report(&rep);
        let html = render_html_report(&rep);

        for forbidden in ["QuireHut", "quirehut", "<script", "javascript:", "onclick="] {
            assert!(!md.contains(forbidden), "markdown contained {forbidden}");
            assert!(!html.contains(forbidden), "html contained {forbidden}");
        }
        assert!(md.contains("/a"));
        assert!(html.contains("&lt;script&gt;"));
    }

    #[test]
    fn compare_profile_serializes_and_filters_ignored_paths() {
        let profile = CompareProfile {
            kind: Some("json".into()),
            ignored_json_paths: vec!["/timestamp".into()],
            numeric_tolerance: Some(0.01),
            ..Default::default()
        };
        let encoded = serde_json::to_string(&profile).unwrap();
        let decoded: CompareProfile = serde_json::from_str(&encoded).unwrap();
        assert_eq!(profile, decoded);

        let left = br#"{"timestamp":"2026-01-01","total":10.00}"#;
        let right = br#"{"timestamp":"2026-02-02","total":10.005}"#;
        let mut rep = diff_json(left, right, "l.json", "r.json").unwrap();
        assert!(!rep.equal);
        apply_profile(&mut rep, &profile);
        assert!(rep.equal);
        assert_eq!(exit_code(&rep), 0);
    }
}
