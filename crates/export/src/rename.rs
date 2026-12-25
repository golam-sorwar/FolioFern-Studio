//! Transactional batch file renaming with preview validation, two-phase staging and safe undo.
//!
//! Before the first file moves, each folder gets a small record of what is about to happen. A
//! finished or cleanly undone rename removes it. A rename that was killed leaves it, and [`recover`]
//! puts the files back under their old names; the record's own name says whether any may have its new
//! one yet. Nothing here ever writes over a file.
use crate::{fold, names::numbered, publish::Identity};
use ff_core::{FfError, RenameCase, RenamePreviewItem, RenameRule, RenameUndoEntry, RenameUndoManifest, Result};
use regex::{NoExpand, Regex, RegexBuilder};
use serde::{Deserialize, Serialize};
use std::{
    collections::{BTreeMap, BTreeSet, HashMap, HashSet},
    fmt::Write as _,
    fs,
    io::{self, Read, Write as _},
    path::{Path, PathBuf},
    time::{SystemTime, UNIX_EPOCH},
};

const MANIFEST_VERSION: u32 = 1;
const MAX_REGEX_BYTES: usize = 1 << 20;
const MAX_FILENAME_BYTES: usize = 255;
const MAX_FULL_PATH_CHARS: usize = 240;
const MAX_NUMBER_PAD: usize = 16;
const MAX_SAFE_UNIX_DAYS: i64 = 3_652_425;
const TEMPORARY_PREFIX: &str = ".quirehut-rename-";
const RECORD_PREFIX: &str = "quirehut-unfinished-rename-";
const RECORD_VERSION: u32 = 2;
const PLACING_END: &str = "-placing.json";
const MAX_RECORD_BYTES: u64 = 64 << 20;
const MAX_PROBLEMS_SHOWN: usize = 5;

enum CompiledRule<'a> {
    Prefix(&'a str),
    Suffix(&'a str),
    Number {
        start: usize,
        pad: usize,
        separator: &'a str,
        at_start: bool,
    },
    ReplaceLiteral {
        find: &'a str,
        replace: &'a str,
    },
    ReplaceRegex {
        regex: Regex,
        replace: &'a str,
        expand_captures: bool,
    },
    Case(RenameCase),
    Pattern(&'a str),
    DatePrefix(&'a str),
    Mapping(&'a BTreeMap<String, String>),
}

#[derive(Debug, Clone, Copy)]
struct DateParts {
    year: i64,
    month: u32,
    day: u32,
    hour: u32,
    minute: u32,
    second: u32,
}

struct InputEntry {
    path: PathBuf,
    parent: PathBuf,
    dir_key: PathBuf,
    original_name: String,
    proposed_name: String,
    changed: bool,
    case_only: bool,
    source_id: Option<Identity>,
    error: Option<String>,
}

/// Computes a validated preview for renaming `paths` according to `rules` without touching disk.
pub fn preview(paths: &[PathBuf], rules: &[RenameRule]) -> Result<Vec<RenamePreviewItem>> {
    let compiled = compile_rules(rules)?;
    let mut entries = Vec::with_capacity(paths.len());

    for (idx, path) in paths.iter().enumerate() {
        let (parent, original_name) = extract_parent_and_name(path)?;
        let dir_key = canonical_dir(&parent);
        let (meta_size, meta_mtime) = read_preview_metadata(path);
        let proposed_name = apply_rules(&original_name, idx, meta_size, meta_mtime, &compiled);
        let changed = proposed_name != original_name;
        let case_only = changed && fold::key(&original_name) == fold::key(&proposed_name);
        let error = validate_proposed_name(&parent, &proposed_name);
        let source_id = Identity::of(path).ok();

        entries.push(InputEntry {
            path: path.clone(),
            parent,
            dir_key,
            original_name,
            proposed_name,
            changed,
            case_only,
            source_id,
            error,
        });
    }

    // Detect internal collisions (case-insensitive within the same folder).
    let mut target_groups: HashMap<(PathBuf, String), Vec<usize>> = HashMap::new();
    for (idx, entry) in entries.iter().enumerate() {
        if entry.error.is_none() {
            let key = (entry.dir_key.clone(), fold::key(&entry.proposed_name));
            target_groups.entry(key).or_default().push(idx);
        }
    }
    for group in target_groups.values() {
        if group.len() > 1 {
            for &idx in group {
                if entries[idx].error.is_none() {
                    entries[idx].error = Some("collides with another target name in this batch".into());
                }
            }
        }
    }

    // Build source lookup tables for cycle and external collision checks.
    let mut all_source_keys: HashMap<(PathBuf, String), Vec<usize>> = HashMap::new();
    let mut moving_sources: Vec<(PathBuf, Option<Identity>)> = Vec::new();
    for (idx, entry) in entries.iter().enumerate() {
        let key = (entry.dir_key.clone(), fold::key(&entry.original_name));
        all_source_keys.entry(key).or_default().push(idx);
        if entry.changed {
            moving_sources.push((entry.path.clone(), entry.source_id.clone()));
        }
    }

    let mut out = Vec::with_capacity(entries.len());
    for (idx, mut entry) in entries.into_iter().enumerate() {
        let target_key = (entry.dir_key.clone(), fold::key(&entry.proposed_name));
        let cycle = entry.changed
            && all_source_keys
                .get(&target_key)
                .is_some_and(|owners| owners.iter().any(|&owner| owner != idx));

        if entry.error.is_none() && entry.changed {
            let target_path = entry.parent.join(&entry.proposed_name);
            if target_path.symlink_metadata().is_ok() && !is_moving_source(&target_path, &moving_sources) {
                entry.error = Some("a file with this name already exists".into());
            }
        }

        out.push(RenamePreviewItem {
            original_name: entry.original_name,
            proposed_name: entry.proposed_name,
            changed: entry.changed,
            case_only: entry.case_only,
            cycle,
            error: entry.error,
        });
    }

    Ok(out)
}

/// Parses a two-column CSV or TSV rename mapping (`old,new`), skipping a recognised header row.
pub fn parse_mapping_csv(csv: &str) -> Result<BTreeMap<String, String>> {
    let text = csv.strip_prefix('\u{FEFF}').unwrap_or(csv);
    let lines: Vec<&str> = if text.contains('\n') {
        text.split('\n')
            .map(|l| l.strip_suffix('\r').unwrap_or(l))
            .filter(|l| !l.trim().is_empty())
            .collect()
    } else {
        text.split('\r').filter(|l| !l.trim().is_empty()).collect()
    };

    if lines.is_empty() {
        return Ok(BTreeMap::new());
    }

    let delim = detect_delimiter(lines[0])?;
    let mut map = BTreeMap::new();

    for (row_idx, line) in lines.iter().enumerate() {
        let cols = parse_delimited_line(line, delim)?;
        if cols.len() < 2 {
            return Err(FfError::invalid("mapping row must contain two columns"));
        }
        if cols.len() > 2 && cols[2..].iter().any(|c| !c.is_empty()) {
            return Err(FfError::invalid("mapping row must contain only two columns"));
        }

        let old = &cols[0];
        let new = &cols[1];

        if row_idx == 0 && is_mapping_header(old, new) {
            continue;
        }
        if old.is_empty() {
            return Err(FfError::invalid("mapping source name cannot be empty"));
        }
        if let Some(existing) = map.get(old) {
            if existing != new {
                return Err(FfError::invalid("duplicate source name in mapping"));
            }
        } else {
            map.insert(old.clone(), new.clone());
        }
    }

    Ok(map)
}

/// Applies `rules` to `paths` using two-phase staging with automatic rollback on failure.
pub fn apply(paths: &[PathBuf], rules: &[RenameRule]) -> Result<RenameUndoManifest> {
    recover_first(paths.iter().map(PathBuf::as_path))?;
    let items = preview(paths, rules)?;
    if let Some(err) = items.iter().find_map(|item| item.error.as_deref()) {
        return Err(FfError::invalid(err));
    }

    let mut ops: Vec<(PathBuf, PathBuf)> = Vec::new();
    let mut moving_sources: Vec<(PathBuf, Option<Identity>)> = Vec::new();

    for (src, item) in paths.iter().zip(items.iter()) {
        if !item.changed {
            continue;
        }
        let (parent, _) = extract_parent_and_name(src)?;
        let dst = parent.join(&item.proposed_name);

        if src.to_str().is_none() || dst.to_str().is_none() {
            return Err(FfError::invalid("file path is not valid UTF-8"));
        }
        let _ = read_file_stamp(src)?;
        let id = Identity::of(src)?;
        moving_sources.push((src.clone(), Some(id)));
        ops.push((src.clone(), dst));
    }

    let batch_id = format!("{:032x}", rand::random::<u128>());
    if ops.is_empty() {
        return Ok(RenameUndoManifest {
            version: MANIFEST_VERSION,
            batch_id,
            entries: Vec::new(),
        });
    }

    // Re-verify no unrelated file appeared at any destination before touching disk.
    for (_, dst) in &ops {
        if dst.symlink_metadata().is_ok() && !is_moving_source(dst, &moving_sources) {
            return Err(FfError::DestinationExists);
        }
    }

    execute_two_phase(&ops)?;

    let mut entries = Vec::with_capacity(ops.len());
    for (from, to) in &ops {
        let (expected_len, expected_mtime_secs, expected_mtime_nanos) = read_file_stamp(to)?;
        entries.push(RenameUndoEntry {
            from: from.to_string_lossy().into_owned(),
            to: to.to_string_lossy().into_owned(),
            expected_len,
            expected_mtime_secs,
            expected_mtime_nanos,
        });
    }

    Ok(RenameUndoManifest {
        version: MANIFEST_VERSION,
        batch_id,
        entries,
    })
}

/// Reverts a batch rename after verifying every file still exists untouched and no destination is occupied.
pub fn undo(manifest: &RenameUndoManifest) -> Result<usize> {
    if manifest.entries.is_empty() {
        return Ok(0);
    }
    recover_first(manifest.entries.iter().map(|e| Path::new(&e.to)))?;

    let mut ops: Vec<(PathBuf, PathBuf)> = Vec::with_capacity(manifest.entries.len());
    let mut moving_sources: Vec<(PathBuf, Option<Identity>)> = Vec::with_capacity(manifest.entries.len());
    let mut seen_from: HashSet<(PathBuf, String)> = HashSet::with_capacity(manifest.entries.len());
    let mut seen_to: HashSet<(PathBuf, String)> = HashSet::with_capacity(manifest.entries.len());

    // Validate every entry before touching any file on disk.
    for entry in &manifest.entries {
        let from_path = PathBuf::from(&entry.from);
        let to_path = PathBuf::from(&entry.to);

        let (from_parent, from_name) = extract_parent_and_name(&from_path)?;
        let (to_parent, to_name) = extract_parent_and_name(&to_path)?;
        let from_dir = canonical_dir(&from_parent);
        let to_dir = canonical_dir(&to_parent);
        if from_dir != to_dir {
            return Err(FfError::invalid("undo entry must stay within the same folder"));
        }

        if !seen_to.insert((to_dir.clone(), fold::key(&to_name)))
            || !seen_from.insert((from_dir, fold::key(&from_name)))
        {
            return Err(FfError::invalid("undo manifest contains colliding paths"));
        }

        let (len, mtime_secs, mtime_nanos) = read_file_stamp(&to_path).map_err(|_| FfError::InputChanged)?;
        if len != entry.expected_len
            || mtime_secs != entry.expected_mtime_secs
            || mtime_nanos != entry.expected_mtime_nanos
        {
            return Err(FfError::InputChanged);
        }

        let id = Identity::of(&to_path).map_err(|_| FfError::InputChanged)?;
        moving_sources.push((to_path.clone(), Some(id)));
        ops.push((to_path, from_path));
    }

    for (_, restore_dst) in &ops {
        if restore_dst.symlink_metadata().is_ok() && !is_moving_source(restore_dst, &moving_sources) {
            return Err(FfError::DestinationExists);
        }
    }

    execute_two_phase(&ops)?;
    Ok(ops.len())
}

fn compile_rules(rules: &[RenameRule]) -> Result<Vec<CompiledRule<'_>>> {
    let mut out = Vec::with_capacity(rules.len());
    for rule in rules {
        match rule {
            RenameRule::Prefix { text } => out.push(CompiledRule::Prefix(text)),
            RenameRule::Suffix { text } => out.push(CompiledRule::Suffix(text)),
            RenameRule::Number {
                start,
                pad,
                separator,
                at_start,
            } => out.push(CompiledRule::Number {
                start: *start,
                pad: (*pad).min(MAX_NUMBER_PAD),
                separator,
                at_start: *at_start,
            }),
            RenameRule::Replace {
                find,
                replace,
                case_sensitive,
                regex,
            } => {
                if find.is_empty() {
                    continue;
                }
                if *regex {
                    let re = RegexBuilder::new(find)
                        .case_insensitive(!case_sensitive)
                        .size_limit(MAX_REGEX_BYTES)
                        .dfa_size_limit(MAX_REGEX_BYTES)
                        .build()
                        .map_err(|e| FfError::invalid(format!("invalid regular expression: {e}")))?;
                    out.push(CompiledRule::ReplaceRegex {
                        regex: re,
                        replace,
                        expand_captures: true,
                    });
                } else if *case_sensitive {
                    out.push(CompiledRule::ReplaceLiteral { find, replace });
                } else {
                    let escaped = regex::escape(find);
                    let re = RegexBuilder::new(&escaped)
                        .case_insensitive(true)
                        .size_limit(MAX_REGEX_BYTES)
                        .dfa_size_limit(MAX_REGEX_BYTES)
                        .build()
                        .map_err(|e| FfError::invalid(format!("invalid search pattern: {e}")))?;
                    out.push(CompiledRule::ReplaceRegex {
                        regex: re,
                        replace,
                        expand_captures: false,
                    });
                }
            }
            RenameRule::Case { mode } => out.push(CompiledRule::Case(*mode)),
            RenameRule::Pattern { template } => out.push(CompiledRule::Pattern(template)),
            RenameRule::DatePrefix { format } => out.push(CompiledRule::DatePrefix(format)),
            RenameRule::Mapping { pairs } => out.push(CompiledRule::Mapping(pairs)),
        }
    }
    Ok(out)
}

fn apply_rules(
    original_name: &str,
    idx: usize,
    file_size: u64,
    mtime: Option<SystemTime>,
    rules: &[CompiledRule<'_>],
) -> String {
    let (mut stem, mut ext) = split_name(original_name);

    for rule in rules {
        match rule {
            CompiledRule::Prefix(text) => {
                stem = format!("{text}{stem}");
            }
            CompiledRule::Suffix(text) => {
                stem.push_str(text);
            }
            CompiledRule::Number {
                start,
                pad,
                separator,
                at_start,
            } => {
                let n = start.saturating_add(idx);
                let num_str = if *pad > 0 {
                    format!("{n:0width$}", width = *pad)
                } else {
                    n.to_string()
                };
                if *at_start {
                    stem = format!("{num_str}{separator}{stem}");
                } else {
                    stem = format!("{stem}{separator}{num_str}");
                }
            }
            CompiledRule::ReplaceLiteral { find, replace } => {
                stem = stem.replace(*find, replace);
            }
            CompiledRule::ReplaceRegex {
                regex,
                replace,
                expand_captures,
            } => {
                if *expand_captures {
                    stem = regex.replace_all(&stem, *replace).into_owned();
                } else {
                    stem = regex.replace_all(&stem, NoExpand(replace)).into_owned();
                }
            }
            CompiledRule::Case(mode) => {
                stem = transform_case(&stem, *mode);
            }
            CompiledRule::Pattern(template) => {
                let date = mtime
                    .map(|t| format_date("YYYY-MM-DD", system_time_to_date(t)))
                    .unwrap_or_else(|| "undated".into());
                let mut rendered = expand_pattern(template, &stem, &ext, idx.saturating_add(1), &date, file_size);
                if !template.is_empty() && !template.contains("{ext}") && !template.contains('.') && !ext.is_empty() {
                    rendered.push('.');
                    rendered.push_str(&ext);
                }
                let (next_stem, next_ext) = split_name(&rendered);
                stem = next_stem;
                ext = next_ext;
            }
            CompiledRule::DatePrefix(fmt) => {
                let prefix = mtime
                    .map(|t| format_date(fmt, system_time_to_date(t)))
                    .unwrap_or_else(|| "undated".into());
                if prefix.ends_with(['_', '-', ' ']) {
                    stem = format!("{prefix}{stem}");
                } else {
                    stem = format!("{prefix}_{stem}");
                }
            }
            CompiledRule::Mapping(pairs) => {
                let full = join_name(&stem, &ext);
                if let Some(mapped) = pairs.get(&full) {
                    let (next_stem, next_ext) = split_name(mapped);
                    stem = next_stem;
                    ext = next_ext;
                } else if let Some(mapped) = pairs.get(&stem) {
                    stem = mapped.clone();
                }
            }
        }
    }

    join_name(&stem, &ext)
}

fn split_name(name: &str) -> (String, String) {
    match name.rsplit_once('.') {
        Some((s, e)) if !s.is_empty() && !e.is_empty() => (s.to_owned(), e.to_owned()),
        _ => (name.to_owned(), String::new()),
    }
}

fn join_name(stem: &str, ext: &str) -> String {
    if ext.is_empty() {
        stem.to_owned()
    } else {
        format!("{stem}.{ext}")
    }
}

fn transform_case(stem: &str, mode: RenameCase) -> String {
    match mode {
        RenameCase::Lower => stem.to_lowercase(),
        RenameCase::Upper => stem.to_uppercase(),
        RenameCase::Title => {
            let mut out = String::with_capacity(stem.len());
            let mut start_of_word = true;
            for ch in stem.chars() {
                if !ch.is_alphanumeric() {
                    out.push(ch);
                    start_of_word = true;
                } else if start_of_word {
                    out.extend(ch.to_uppercase());
                    start_of_word = false;
                } else {
                    out.extend(ch.to_lowercase());
                }
            }
            out
        }
        RenameCase::Slug => {
            let mut out = String::with_capacity(stem.len());
            let mut pending_dash = false;
            for ch in stem.chars() {
                if ch.is_alphanumeric() {
                    if pending_dash && !out.is_empty() {
                        out.push('-');
                    }
                    pending_dash = false;
                    out.extend(ch.to_lowercase());
                } else {
                    pending_dash = true;
                }
            }
            out
        }
    }
}

fn expand_pattern(template: &str, stem: &str, ext: &str, n: usize, date: &str, size: u64) -> String {
    let mut out = String::with_capacity(template.len() + stem.len() + ext.len());
    let mut rest = template;
    while !rest.is_empty() {
        if let Some(after) = rest.strip_prefix(".{ext}") {
            if !ext.is_empty() {
                out.push('.');
                out.push_str(ext);
            }
            rest = after;
        } else if let Some(after) = rest.strip_prefix("{stem}") {
            out.push_str(stem);
            rest = after;
        } else if let Some(after) = rest.strip_prefix("{ext}") {
            out.push_str(ext);
            rest = after;
        } else if let Some(after) = rest.strip_prefix("{n}") {
            let _ = write!(out, "{n}");
            rest = after;
        } else if let Some(after) = rest.strip_prefix("{date}") {
            out.push_str(date);
            rest = after;
        } else if let Some(after) = rest.strip_prefix("{size}") {
            let _ = write!(out, "{size}");
            rest = after;
        } else if let Some(ch) = rest.chars().next() {
            out.push(ch);
            rest = &rest[ch.len_utf8()..];
        } else {
            break;
        }
    }
    out
}

fn validate_proposed_name(parent: &Path, name: &str) -> Option<String> {
    if name.is_empty() {
        return Some("file name is empty".into());
    }
    if name == "." || name == ".." {
        return Some("file name cannot be '.' or '..'".into());
    }
    if name.contains('/') || name.contains('\\') {
        return Some("file name cannot contain path separators".into());
    }
    if name
        .chars()
        .any(|c| c == '\0' || c.is_control() || matches!(c, '\u{202A}'..='\u{202E}' | '\u{2066}'..='\u{2069}'))
    {
        return Some("file name contains control characters".into());
    }
    if name.chars().any(|c| "<>:\"|?*".contains(c)) {
        return Some("file name contains a reserved character".into());
    }
    if name.ends_with([' ', '.']) {
        return Some("file name cannot end with a space or dot".into());
    }
    if is_windows_reserved_device(name) {
        return Some("file name uses a reserved device name".into());
    }
    if name.len() > MAX_FILENAME_BYTES {
        return Some("file name exceeds 255 bytes".into());
    }
    let full = parent.join(name);
    if full.to_string_lossy().chars().count() > MAX_FULL_PATH_CHARS {
        return Some("full path exceeds 240 characters".into());
    }
    None
}

fn is_windows_reserved_device(name: &str) -> bool {
    let base = name.split('.').next().unwrap_or("").trim_end();
    let upper = base.to_ascii_uppercase();
    matches!(
        upper.as_str(),
        "CON"
            | "PRN"
            | "AUX"
            | "NUL"
            | "COM1"
            | "COM2"
            | "COM3"
            | "COM4"
            | "COM5"
            | "COM6"
            | "COM7"
            | "COM8"
            | "COM9"
            | "LPT1"
            | "LPT2"
            | "LPT3"
            | "LPT4"
            | "LPT5"
            | "LPT6"
            | "LPT7"
            | "LPT8"
            | "LPT9"
    )
}

fn extract_parent_and_name(path: &Path) -> Result<(PathBuf, String)> {
    let name_os = path
        .file_name()
        .ok_or_else(|| FfError::invalid("input path has no file name"))?;
    let name = name_os
        .to_str()
        .ok_or_else(|| FfError::invalid("file name is not valid UTF-8"))?
        .to_owned();
    let parent = match path.parent() {
        Some(p) if !p.as_os_str().is_empty() => p.to_path_buf(),
        Some(_) => PathBuf::from("."),
        None => return Err(FfError::invalid("input path has no parent folder")),
    };
    Ok((parent, name))
}

fn canonical_dir(dir: &Path) -> PathBuf {
    fs::canonicalize(dir).unwrap_or_else(|_| dir.to_path_buf())
}

fn read_preview_metadata(path: &Path) -> (u64, Option<SystemTime>) {
    match fs::metadata(path) {
        Ok(m) => (m.len(), m.modified().ok()),
        Err(_) => (0, None),
    }
}

fn read_file_stamp(path: &Path) -> Result<(u64, Option<i64>, Option<u32>)> {
    let meta = fs::symlink_metadata(path)?;
    if !meta.is_file() {
        return Err(FfError::unsupported("not a regular file"));
    }
    let (secs, nanos) = match meta.modified() {
        Ok(t) => {
            let (s, n) = system_time_to_parts(t);
            (Some(s), Some(n))
        }
        Err(_) => (None, None),
    };
    Ok((meta.len(), secs, nanos))
}

fn system_time_to_parts(t: SystemTime) -> (i64, u32) {
    match t.duration_since(UNIX_EPOCH) {
        Ok(d) => (i64::try_from(d.as_secs()).unwrap_or(i64::MAX), d.subsec_nanos()),
        Err(e) => {
            let d = e.duration();
            let secs = i64::try_from(d.as_secs()).unwrap_or(i64::MAX);
            let nanos = d.subsec_nanos();
            if nanos == 0 {
                (secs.saturating_neg(), 0)
            } else {
                (secs.saturating_add(1).saturating_neg(), 1_000_000_000 - nanos)
            }
        }
    }
}

fn system_time_to_date(t: SystemTime) -> DateParts {
    let (secs, _) = system_time_to_parts(t);
    let days = secs.div_euclid(86_400).clamp(-MAX_SAFE_UNIX_DAYS, MAX_SAFE_UNIX_DAYS);
    let secs_of_day = secs.rem_euclid(86_400) as u32;
    let hour = secs_of_day / 3600;
    let minute = (secs_of_day % 3600) / 60;
    let second = secs_of_day % 60;

    // Civil date from Unix day count (proleptic Gregorian, UTC).
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = (z - era * 146_097) as u64;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let y = (yoe as i64) + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = y + i64::from(m <= 2);

    DateParts {
        year,
        month: m as u32,
        day: d as u32,
        hour,
        minute,
        second,
    }
}

fn format_date(fmt: &str, dt: DateParts) -> String {
    let fmt = fmt.trim();
    let fmt = if fmt.is_empty() { "YYYY-MM-DD" } else { fmt };
    match fmt {
        "YYYY-MM-DD" | "%Y-%m-%d" => {
            return format!("{:04}-{:02}-{:02}", dt.year, dt.month, dt.day);
        }
        "YYYYMMDD" | "%Y%m%d" => {
            return format!("{:04}{:02}{:02}", dt.year, dt.month, dt.day);
        }
        "YYYY-MM-DD_HHMMSS" | "%Y-%m-%d_%H%M%S" => {
            return format!(
                "{:04}-{:02}-{:02}_{:02}{:02}{:02}",
                dt.year, dt.month, dt.day, dt.hour, dt.minute, dt.second
            );
        }
        "YYYY-MM-DD_HH-MM-SS" | "%Y-%m-%d_%H-%M-%S" => {
            return format!(
                "{:04}-{:02}-{:02}_{:02}-{:02}-{:02}",
                dt.year, dt.month, dt.day, dt.hour, dt.minute, dt.second
            );
        }
        _ => {}
    }

    let mut out = String::with_capacity(fmt.len() + 8);
    let mut rest = fmt;
    let mut seen_hour = false;
    while !rest.is_empty() {
        if let Some(after) = rest.strip_prefix("YYYY").or_else(|| rest.strip_prefix("%Y")) {
            let _ = write!(out, "{:04}", dt.year);
            rest = after;
        } else if let Some(after) = rest.strip_prefix("DD").or_else(|| rest.strip_prefix("%d")) {
            let _ = write!(out, "{:02}", dt.day);
            rest = after;
        } else if let Some(after) = rest.strip_prefix("HH").or_else(|| rest.strip_prefix("%H")) {
            let _ = write!(out, "{:02}", dt.hour);
            seen_hour = true;
            rest = after;
        } else if let Some(after) = rest.strip_prefix("SS").or_else(|| rest.strip_prefix("%S")) {
            let _ = write!(out, "{:02}", dt.second);
            rest = after;
        } else if let Some(after) = rest.strip_prefix("%m") {
            let _ = write!(out, "{:02}", dt.month);
            rest = after;
        } else if let Some(after) = rest.strip_prefix("%M").or_else(|| rest.strip_prefix("mm")) {
            let _ = write!(out, "{:02}", dt.minute);
            rest = after;
        } else if let Some(after) = rest.strip_prefix("MM") {
            let val = if seen_hour { dt.minute } else { dt.month };
            let _ = write!(out, "{val:02}");
            rest = after;
        } else if let Some(ch) = rest.chars().next() {
            out.push(ch);
            rest = &rest[ch.len_utf8()..];
        } else {
            break;
        }
    }
    out
}

fn is_moving_source(target: &Path, moving_sources: &[(PathBuf, Option<Identity>)]) -> bool {
    if moving_sources.iter().any(|(src, _)| src == target) {
        return true;
    }
    let Ok(target_id) = Identity::of(target) else {
        return false;
    };
    // A path that is genuinely the same directory entry under another case or Unicode form
    // may move with its source. A separate hard link under another name must stay an external collision.
    let folder = |path: &Path| match path.parent() {
        Some(parent) if !parent.as_os_str().is_empty() => parent.to_path_buf(),
        _ => PathBuf::from("."),
    };
    moving_sources.iter().any(|(src, src_id)| {
        let same_name_form = canonical_dir(&folder(src)) == canonical_dir(&folder(target))
            && src
                .file_name()
                .zip(target.file_name())
                .is_some_and(|(a, b)| fold::key(&a.to_string_lossy()) == fold::key(&b.to_string_lossy()));
        same_name_form && src_id.as_ref().is_some_and(|id| id.same_file(&target_id))
    })
}

fn detect_delimiter(first_line: &str) -> Result<char> {
    let mut in_quotes = false;
    let mut tabs = 0usize;
    let mut commas = 0usize;
    let mut chars = first_line.chars().peekable();
    while let Some(ch) = chars.next() {
        match ch {
            '"' => {
                if in_quotes && chars.peek() == Some(&'"') {
                    chars.next();
                } else {
                    in_quotes = !in_quotes;
                }
            }
            '\t' if !in_quotes => tabs += 1,
            ',' if !in_quotes => commas += 1,
            _ => {}
        }
    }
    if tabs == 0 && commas == 0 {
        return Err(FfError::invalid("mapping must use commas or tabs to separate columns"));
    }
    Ok(if tabs > commas { '\t' } else { ',' })
}

fn parse_delimited_line(line: &str, delim: char) -> Result<Vec<String>> {
    let mut cols = Vec::new();
    let mut chars = line.chars().peekable();

    loop {
        if delim != '\t' {
            while chars.peek() == Some(&' ') {
                chars.next();
            }
        }
        if chars.peek() == Some(&'"') {
            chars.next();
            let mut field = String::new();
            let mut closed = false;
            while let Some(ch) = chars.next() {
                if ch == '"' {
                    if chars.peek() == Some(&'"') {
                        chars.next();
                        field.push('"');
                    } else {
                        closed = true;
                        break;
                    }
                } else {
                    field.push(ch);
                }
            }
            if !closed {
                return Err(FfError::invalid("unclosed quote in mapping"));
            }
            while chars.peek() == Some(&' ') {
                chars.next();
            }
            cols.push(field);
            match chars.next() {
                Some(c) if c == delim => continue,
                None => break,
                Some(_) => return Err(FfError::invalid("unexpected character after quoted field")),
            }
        } else {
            let mut field = String::new();
            let mut more = false;
            for ch in chars.by_ref() {
                if ch == delim {
                    more = true;
                    break;
                }
                field.push(ch);
            }
            cols.push(field.trim().to_owned());
            if !more {
                break;
            }
        }
    }

    Ok(cols)
}

fn is_mapping_header(old: &str, new: &str) -> bool {
    let a = old.trim().to_ascii_lowercase();
    let b = new.trim().to_ascii_lowercase();
    matches!(
        (a.as_str(), b.as_str()),
        ("old", "new")
            | ("from", "to")
            | ("original", "renamed")
            | ("original", "new")
            | ("source", "target")
            | ("source", "destination")
            | ("current", "new")
            | ("before", "after")
            | ("old_name", "new_name")
            | ("old name", "new name")
            | ("original_name", "proposed_name")
            | ("original name", "new name")
            | ("filename", "new_filename")
    )
}

fn execute_two_phase(ops: &[(PathBuf, PathBuf)]) -> Result<()> {
    execute_with(ops, step)
}

/// One move made by a rename or by putting it back. Tests stop the program at any of them.
fn step(from: &Path, to: &Path) -> io::Result<()> {
    #[cfg(test)]
    tests::count_step();
    rename_no_replace(from, to)
}

/// `commit` moves a staged file to its new name. It is a parameter so that tests can stop there.
fn execute_with(ops: &[(PathBuf, PathBuf)], mut commit: impl FnMut(&Path, &Path) -> io::Result<()>) -> Result<()> {
    let staged: Vec<PathBuf> = ops
        .iter()
        .enumerate()
        .map(|(idx, (src, _))| {
            let token = rand::random::<u64>();
            folder_of(src).join(format!("{TEMPORARY_PREFIX}{token:016x}-{idx}.tmp"))
        })
        .collect();
    let mut records = write_records(ops, &staged)?;

    // Phase 1 moves every changing file to its hidden sibling name. Phase 2 gives it the new one.
    let moved = ops
        .iter()
        .zip(&staged)
        .try_for_each(|((src, _), tmp)| step(src, tmp))
        // Noted before the first new name, so that putting back never has to guess from the files.
        .and_then(|()| records.iter_mut().try_for_each(|r| r.set_placing(true)))
        .and_then(|()| ops.iter().zip(&staged).try_for_each(|((_, dst), tmp)| commit(tmp, dst)));

    if let Err(e) = moved {
        let mut left = Vec::new();
        for record in records {
            left.extend(record.put_back().left);
        }
        let why = map_rename_error(e);
        return Err(if left.is_empty() {
            why
        } else {
            FfError::invalid(format!("the rename stopped ({why}). {}", listed(&left)))
        });
    }

    for record in records {
        record.remove();
    }
    let folders: BTreeSet<PathBuf> = ops.iter().map(|(_, dst)| folder_of(dst)).collect();
    for folder in folders {
        sync_dir(&folder);
    }
    Ok(())
}

fn folder_of(path: &Path) -> PathBuf {
    match path.parent() {
        Some(p) if !p.as_os_str().is_empty() => p.to_path_buf(),
        _ => PathBuf::from("."),
    }
}

fn name_of(path: &Path) -> Result<String> {
    path.file_name()
        .and_then(|n| n.to_str())
        .map(str::to_owned)
        .ok_or_else(|| FfError::invalid("file name is not valid UTF-8"))
}

/// What one rename in one folder set out to do. Names only, so the folder may be moved.
#[derive(Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct Record {
    version: u32,
    files: Vec<Noted>,
}

#[derive(Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct Noted {
    original: String,
    temporary: String,
    renamed: String,
    bytes: u64,
    modified_secs: Option<i64>,
    modified_nanos: Option<u32>,
}

impl Noted {
    /// Whether the file at `path` is the one this entry was about.
    fn is_at(&self, path: &Path) -> bool {
        read_file_stamp(path).is_ok_and(|stamp| stamp == (self.bytes, self.modified_secs, self.modified_nanos))
    }
}

/// A record on disk, locked for as long as someone is working through it.
struct OpenRecord {
    path: PathBuf,
    record: Record,
    _held: fs::File,
}

/// What putting an interrupted rename back did.
#[derive(Debug, Default, PartialEq, Eq)]
pub struct Restored {
    /// Files that have their old names again.
    pub restored: usize,
    /// One sentence for each file that could not get its old name back, saying where it is.
    pub left: Vec<String>,
}

impl Restored {
    fn add(&mut self, other: Self) {
        self.restored += other.restored;
        self.left.extend(other.left);
    }
}

/// Joins sentences for a message, without letting a large batch fill the screen.
fn listed(left: &[String]) -> String {
    let mut text = left
        .iter()
        .take(MAX_PROBLEMS_SHOWN)
        .cloned()
        .collect::<Vec<_>>()
        .join(". ");
    if left.len() > MAX_PROBLEMS_SHOWN {
        let _ = write!(text, ". And {} more", left.len() - MAX_PROBLEMS_SHOWN);
    }
    text
}

fn write_records(ops: &[(PathBuf, PathBuf)], staged: &[PathBuf]) -> Result<Vec<OpenRecord>> {
    let mut folders = BTreeMap::<PathBuf, Vec<Noted>>::new();
    for ((src, dst), tmp) in ops.iter().zip(staged) {
        let (bytes, modified_secs, modified_nanos) = read_file_stamp(src)?;
        folders.entry(folder_of(src)).or_default().push(Noted {
            original: name_of(src)?,
            temporary: name_of(tmp)?,
            renamed: name_of(dst)?,
            bytes,
            modified_secs,
            modified_nanos,
        });
    }
    let mut records = Vec::with_capacity(folders.len());
    for (folder, files) in folders {
        let record = Record {
            version: RECORD_VERSION,
            files,
        };
        match write_record(&folder, record) {
            Ok(open) => records.push(open),
            Err(e) => {
                // Nothing has moved yet.
                for open in records {
                    open.remove();
                }
                return Err(e);
            }
        }
    }
    Ok(records)
}

/// Writes a record under a hidden name and renames it once it is whole and on the disk.
fn write_record(folder: &Path, record: Record) -> Result<OpenRecord> {
    let payload = serde_json::to_vec_pretty(&record).map_err(|_| FfError::invalid("rename record"))?;
    let token = rand::random::<u64>();
    let part = folder.join(format!(".{RECORD_PREFIX}{token:016x}.part"));
    let path = folder.join(format!("{RECORD_PREFIX}{token:016x}.json"));
    let written = (|| -> io::Result<fs::File> {
        let mut file = fs::OpenOptions::new().write(true).create_new(true).open(&part)?;
        // Some network drives have no locks; the record is as useful there.
        let _ = file.try_lock();
        file.write_all(&payload)?;
        file.sync_all()?;
        step(&part, &path)?;
        Ok(file)
    })();
    match written {
        Ok(held) => {
            sync_dir(folder);
            Ok(OpenRecord {
                path,
                record,
                _held: held,
            })
        }
        Err(e) => {
            let _ = fs::remove_file(&part);
            Err(e.into())
        }
    }
}

/// Opens a file and takes its lock. `None` while a running rename holds it.
fn hold(path: &Path) -> io::Result<Option<fs::File>> {
    let file = fs::File::open(path)?;
    match file.try_lock() {
        Err(fs::TryLockError::WouldBlock) => Ok(None),
        _ => Ok(Some(file)),
    }
}

fn plain(name: &str) -> bool {
    !matches!(name, "" | "." | "..") && !name.contains(['/', '\\', '\0'])
}

fn read_record(path: &Path) -> Result<Option<OpenRecord>> {
    let damaged = || FfError::damaged("this is not a record of an unfinished rename");
    let meta = fs::symlink_metadata(path)?;
    if !meta.is_file() || meta.len() > MAX_RECORD_BYTES {
        return Err(damaged());
    }
    let Some(held) = hold(path)? else {
        return Ok(None);
    };
    let mut text = Vec::new();
    (&held).take(MAX_RECORD_BYTES).read_to_end(&mut text)?;
    let record: Record = serde_json::from_slice(&text).map_err(|_| damaged())?;
    let sound = record.version == RECORD_VERSION
        && record.files.iter().all(|f| {
            [&f.original, &f.temporary, &f.renamed].iter().all(|n| plain(n))
                && f.temporary.starts_with(TEMPORARY_PREFIX)
        });
    if !sound {
        return Err(damaged());
    }
    Ok(Some(OpenRecord {
        path: path.to_path_buf(),
        record,
        _held: held,
    }))
}

impl OpenRecord {
    fn remove(self) {
        let _ = fs::remove_file(&self.path);
    }

    /// Whether files may be at their new names. Until this is noted, and again once it is taken
    /// back, a file that is not at its temporary name has its old one.
    fn placing(&self) -> bool {
        self.path
            .file_name()
            .and_then(|n| n.to_str())
            .is_some_and(|n| n.ends_with(PLACING_END))
    }

    /// Notes the stage in the record's name, which changes in one step and keeps the lock.
    fn set_placing(&mut self, placing: bool) -> io::Result<()> {
        let Some(name) = self.path.file_name().and_then(|n| n.to_str()) else {
            return Err(io::ErrorKind::InvalidInput.into());
        };
        let end = if placing { PLACING_END } else { ".json" };
        let base = name.strip_suffix(PLACING_END).or_else(|| name.strip_suffix(".json"));
        let to = self.path.with_file_name(format!("{}{end}", base.unwrap_or(name)));
        let folder = folder_of(&self.path);
        // The moves before this note must reach the disk before it does, and it before those after.
        sync_dir(&folder);
        step(&self.path, &to)?;
        self.path = to;
        sync_dir(&folder);
        Ok(())
    }

    /// Gives every file its old name again. The record stays only while a file is still hidden.
    ///
    /// Which file is which follows from the names that exist and the noted stage, never from size
    /// or date: files of a batch can share both.
    fn put_back(mut self) -> Restored {
        #[derive(Clone, Copy, PartialEq)]
        enum At {
            Temporary,
            Original,
            Renamed,
            Elsewhere,
        }
        let folder = folder_of(&self.path);
        // Names are compared as they are listed: a drive that ignores case would answer to both.
        let listing = fs::read_dir(&folder).and_then(|all| all.collect::<io::Result<Vec<_>>>());
        let Ok(listing) = listing else {
            // The record stays: without the list, nothing is known about where the files are.
            return Restored {
                restored: 0,
                left: vec!["the folder could not be read, so no name was put back".into()],
            };
        };
        let names: HashSet<String> = listing
            .into_iter()
            .filter_map(|e| e.file_name().into_string().ok())
            .collect();
        let there = |name: &str| names.contains(name);
        let placing = self.placing();
        let mut at: Vec<At> = self
            .record
            .files
            .iter()
            .map(|f| {
                if there(&f.temporary) {
                    At::Temporary
                } else if placing {
                    // The stamp only guards against a file that was changed after the rename stopped.
                    if there(&f.renamed) && f.is_at(&folder.join(&f.renamed)) {
                        At::Renamed
                    } else {
                        At::Elsewhere
                    }
                } else if there(&f.original) {
                    At::Original
                } else {
                    At::Elsewhere
                }
            })
            .collect();
        let mut done = Restored::default();
        let mut hidden = false;

        // Committed files return to their temporary slots first, so swapped or cycled names are free.
        for (f, at) in self.record.files.iter().zip(&mut at) {
            match *at {
                At::Renamed => {
                    if step(&folder.join(&f.renamed), &folder.join(&f.temporary)).is_ok() {
                        *at = At::Temporary;
                    } else {
                        done.left
                            .push(format!("{} keeps its new name, {}", f.original, f.renamed));
                    }
                }
                At::Elsewhere => done.left.push(if there(&f.renamed) {
                    format!("{} changed meanwhile and keeps its name", f.renamed)
                } else {
                    format!("{} is no longer in the folder", f.original)
                }),
                At::Temporary | At::Original => {}
            }
        }
        // Old names are given back only under a record that says no file is at a new one.
        if placing && self.set_placing(false).is_err() {
            done.left
                .push("the files are kept under temporary names until this folder can be changed".into());
            return done;
        }
        for (f, at) in self.record.files.iter().zip(&at) {
            if *at != At::Temporary {
                continue;
            }
            let temporary = folder.join(&f.temporary);
            let original = folder.join(&f.original);
            match step(&temporary, &original) {
                Ok(()) => done.restored += 1,
                Err(_) => {
                    // A newer file has the old name. Keep both, and keep this one in sight.
                    let beside = original
                        .symlink_metadata()
                        .is_ok()
                        .then(|| {
                            (2..1000)
                                .map(|n| numbered(&f.original, n))
                                .find(|name| step(&temporary, &folder.join(name)).is_ok())
                        })
                        .flatten();
                    done.left.push(match beside {
                        Some(name) => format!("{} is taken, so your file is now {name}", f.original),
                        None => {
                            hidden = true;
                            format!("{} could not be put back and is now {}", f.original, f.temporary)
                        }
                    });
                }
            }
        }
        sync_dir(&folder);
        if !hidden {
            self.remove();
        }
        done
    }
}

fn is_record_name(name: &str) -> bool {
    name.starts_with(RECORD_PREFIX) && name.ends_with(".json")
}

/// Whether a path names the record that an unfinished rename leaves.
pub fn is_record(path: &Path) -> bool {
    path.file_name().and_then(|n| n.to_str()).is_some_and(is_record_name)
}

/// Whether a folder holds the record of a rename that has not finished.
pub fn unfinished(folder: &Path) -> bool {
    fs::read_dir(folder)
        .into_iter()
        .flatten()
        .flatten()
        .any(|e| is_record(&e.path()))
}

/// Puts back what interrupted renames left in `folder`. A rename that is still running is left alone.
pub fn recover(folder: &Path) -> Result<Restored> {
    let mut all = Restored::default();
    let listing = match fs::read_dir(folder) {
        Ok(listing) => listing,
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(all),
        Err(e) => return Err(e.into()),
    };
    for entry in listing {
        let entry = entry?;
        let Ok(name) = entry.file_name().into_string() else {
            continue;
        };
        if is_record_name(&name) {
            match read_record(&entry.path()) {
                Ok(Some(open)) => all.add(open.put_back()),
                Ok(None) => {}
                Err(_) => all.left.push(format!("{name} can't be read")),
            }
        } else if name.starts_with(&format!(".{RECORD_PREFIX}")) && matches!(hold(&entry.path()), Ok(Some(_))) {
            // A record that was never finished, so no file had moved.
            let _ = fs::remove_file(entry.path());
        }
    }
    Ok(all)
}

/// Puts back what one record describes, as named on the command line.
pub fn restore(record: &Path) -> Result<Restored> {
    let open = read_record(record)?.ok_or_else(|| FfError::invalid("that rename is still running"))?;
    Ok(open.put_back())
}

/// Undoes an interrupted rename before new work starts in its folder, and stops if it did: the
/// names the person chose from may no longer be the ones there.
fn recover_first<'a>(paths: impl Iterator<Item = &'a Path>) -> Result<()> {
    let mut all = Restored::default();
    for folder in paths.map(folder_of).collect::<BTreeSet<_>>() {
        all.add(recover(&folder)?);
    }
    if all.restored == 0 && all.left.is_empty() {
        return Ok(());
    }
    let mut text = String::from(match (all.restored, all.left.is_empty()) {
        (0, _) => "an interrupted rename in this folder needs attention before files are renamed again",
        (_, true) => "an interrupted rename in this folder has been undone. Check the names, then choose the files again",
        (_, false) => {
            "an interrupted rename in this folder has been undone only in part. Check the names, then choose the files again"
        }
    });
    if !all.left.is_empty() {
        let _ = write!(text, ". {}", listed(&all.left));
    }
    Err(FfError::invalid(text))
}

fn map_rename_error(e: std::io::Error) -> FfError {
    if e.kind() == std::io::ErrorKind::AlreadyExists {
        FfError::DestinationExists
    } else {
        e.into()
    }
}

fn sync_dir(_dir: &Path) {
    #[cfg(unix)]
    if let Ok(d) = fs::File::open(_dir) {
        let _ = d.sync_all();
    }
}

#[cfg(any(target_os = "linux", target_os = "macos"))]
fn rename_no_replace(from: &Path, to: &Path) -> std::io::Result<()> {
    use std::{ffi::CString, os::unix::ffi::OsStrExt};
    let to_c = |p: &Path| {
        CString::new(p.as_os_str().as_bytes()).map_err(|_| std::io::Error::from(std::io::ErrorKind::InvalidInput))
    };
    let (a, b) = (to_c(from)?, to_c(to)?);
    // SAFETY: both paths are valid NUL-terminated strings that outlive the call.
    #[cfg(target_os = "linux")]
    let r = unsafe {
        libc::syscall(
            libc::SYS_renameat2,
            libc::AT_FDCWD,
            a.as_ptr(),
            libc::AT_FDCWD,
            b.as_ptr(),
            libc::RENAME_NOREPLACE,
        )
    } as i32;
    #[cfg(target_os = "macos")]
    let r = unsafe { libc::renamex_np(a.as_ptr(), b.as_ptr(), libc::RENAME_EXCL) };
    if r == 0 {
        return Ok(());
    }
    let e = std::io::Error::last_os_error();
    if matches!(e.raw_os_error(), Some(libc::EINVAL | libc::ENOSYS | libc::ENOTSUP)) {
        return link_no_replace(from, to);
    }
    Err(e)
}

#[cfg(all(unix, not(any(target_os = "linux", target_os = "macos"))))]
fn rename_no_replace(from: &Path, to: &Path) -> std::io::Result<()> {
    link_no_replace(from, to)
}

#[cfg(unix)]
fn link_no_replace(from: &Path, to: &Path) -> std::io::Result<()> {
    use std::fs::OpenOptions;
    match fs::hard_link(from, to) {
        Ok(()) => fs::remove_file(from),
        Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => Err(e),
        Err(_) => {
            OpenOptions::new().write(true).create_new(true).open(to)?;
            fs::rename(from, to).inspect_err(|_| {
                let _ = fs::remove_file(to);
            })
        }
    }
}

#[cfg(windows)]
fn rename_no_replace(from: &Path, to: &Path) -> std::io::Result<()> {
    use std::os::windows::ffi::OsStrExt;
    let wide = |p: &Path| p.as_os_str().encode_wide().chain([0]).collect::<Vec<u16>>();
    let (a, b) = (wide(from), wide(to));
    // SAFETY: both buffers are NUL-terminated and outlive the call. Without REPLACE_EXISTING an existing target fails.
    if unsafe {
        windows_sys::Win32::Storage::FileSystem::MoveFileExW(
            a.as_ptr(),
            b.as_ptr(),
            windows_sys::Win32::Storage::FileSystem::MOVEFILE_WRITE_THROUGH,
        )
    } != 0
    {
        Ok(())
    } else {
        Err(std::io::Error::last_os_error())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn dir_names(dir: &Path) -> Vec<String> {
        let mut names: Vec<String> = fs::read_dir(dir)
            .unwrap()
            .map(|e| e.unwrap().file_name().into_string().unwrap())
            .collect();
        names.sort();
        names
    }

    #[test]
    fn swapping_two_files_preserves_contents_and_undo_restores_originals() {
        let dir = tempfile::tempdir().unwrap();
        let a = dir.path().join("a.txt");
        let b = dir.path().join("b.txt");
        fs::write(&a, b"alpha").unwrap();
        fs::write(&b, b"beta").unwrap();

        let mut pairs = BTreeMap::new();
        pairs.insert("a.txt".into(), "b.txt".into());
        pairs.insert("b.txt".into(), "a.txt".into());
        let rules = [RenameRule::Mapping { pairs }];
        let paths = [a.clone(), b.clone()];

        let items = preview(&paths, &rules).unwrap();
        assert_eq!(items.len(), 2);
        assert!(items.iter().all(|i| i.changed && i.cycle && i.error.is_none()));

        let manifest = apply(&paths, &rules).unwrap();
        assert_eq!(manifest.entries.len(), 2);
        assert_eq!(fs::read(&a).unwrap(), b"beta");
        assert_eq!(fs::read(&b).unwrap(), b"alpha");
        assert_eq!(dir_names(dir.path()), ["a.txt", "b.txt"]);

        let restored = undo(&manifest).unwrap();
        assert_eq!(restored, 2);
        assert_eq!(fs::read(&a).unwrap(), b"alpha");
        assert_eq!(fs::read(&b).unwrap(), b"beta");
        assert_eq!(dir_names(dir.path()), ["a.txt", "b.txt"]);
    }

    #[test]
    fn case_only_rename_works_even_on_case_insensitive_filesystems() {
        let dir = tempfile::tempdir().unwrap();
        let src = dir.path().join("Report.txt");
        fs::write(&src, b"quarterly numbers").unwrap();

        let rules = [RenameRule::Case {
            mode: RenameCase::Lower,
        }];
        let paths = [src];

        let items = preview(&paths, &rules).unwrap();
        assert_eq!(items.len(), 1);
        assert_eq!(items[0].original_name, "Report.txt");
        assert_eq!(items[0].proposed_name, "report.txt");
        assert!(items[0].changed);
        assert!(items[0].case_only);
        assert!(items[0].error.is_none());

        let manifest = apply(&paths, &rules).unwrap();
        assert_eq!(dir_names(dir.path()), ["report.txt"]);
        assert_eq!(fs::read(dir.path().join("report.txt")).unwrap(), b"quarterly numbers");

        let restored = undo(&manifest).unwrap();
        assert_eq!(restored, 1);
        assert_eq!(dir_names(dir.path()), ["Report.txt"]);
        assert_eq!(fs::read(dir.path().join("Report.txt")).unwrap(), b"quarterly numbers");
    }

    #[test]
    fn external_collision_is_rejected_without_touching_any_file() {
        let dir = tempfile::tempdir().unwrap();
        let a = dir.path().join("a.txt");
        let existing = dir.path().join("pre_a.txt");
        fs::write(&a, b"source").unwrap();
        fs::write(&existing, b"keep me").unwrap();

        let rules = [RenameRule::Prefix { text: "pre_".into() }];
        let paths = [a.clone()];

        let items = preview(&paths, &rules).unwrap();
        assert_eq!(items.len(), 1);
        assert!(items[0].error.is_some());

        assert!(apply(&paths, &rules).is_err());
        assert_eq!(fs::read(&a).unwrap(), b"source");
        assert_eq!(fs::read(&existing).unwrap(), b"keep me");
        assert_eq!(dir_names(dir.path()), ["a.txt", "pre_a.txt"]);
    }

    #[test]
    fn illegal_and_reserved_names_are_flagged_in_preview_and_rejected_by_apply() {
        let dir = tempfile::tempdir().unwrap();
        let a = dir.path().join("a.txt");
        let b = dir.path().join("b.txt");
        let c = dir.path().join("c.txt");
        fs::write(&a, b"1").unwrap();
        fs::write(&b, b"2").unwrap();
        fs::write(&c, b"3").unwrap();

        let mut pairs = BTreeMap::new();
        pairs.insert("a.txt".into(), "CON.txt".into());
        pairs.insert("b.txt".into(), "bad/name.txt".into());
        pairs.insert("c.txt".into(), "trailing.".into());
        let rules = [RenameRule::Mapping { pairs }];
        let paths = [a.clone(), b.clone(), c.clone()];

        let items = preview(&paths, &rules).unwrap();
        assert_eq!(items.len(), 3);
        assert!(items[0].error.is_some(), "CON.txt must be rejected");
        assert!(items[1].error.is_some(), "bad/name.txt must be rejected");
        assert!(items[2].error.is_some(), "trailing dot must be rejected");

        assert!(apply(&paths, &rules).is_err());
        assert_eq!(dir_names(dir.path()), ["a.txt", "b.txt", "c.txt"]);
    }

    #[test]
    fn undo_refuses_when_a_renamed_file_was_modified_afterwards() {
        let dir = tempfile::tempdir().unwrap();
        let a = dir.path().join("first.txt");
        let b = dir.path().join("second.txt");
        fs::write(&a, b"one").unwrap();
        fs::write(&b, b"two").unwrap();

        let rules = [RenameRule::Prefix { text: "done_".into() }];
        let manifest = apply(&[a.clone(), b.clone()], &rules).unwrap();

        let renamed_b = dir.path().join("done_second.txt");
        fs::write(&renamed_b, b"edited by user afterwards").unwrap();

        let err = undo(&manifest).unwrap_err();
        assert_eq!(err, FfError::InputChanged);
        assert_eq!(fs::read(&renamed_b).unwrap(), b"edited by user afterwards");
        assert_eq!(dir_names(dir.path()), ["done_first.txt", "done_second.txt"]);
    }

    #[test]
    fn csv_mapping_parses_headers_and_renames_cleanly() {
        let dir = tempfile::tempdir().unwrap();
        let a = dir.path().join("IMG_001.jpg");
        let b = dir.path().join("IMG_002.jpg");
        fs::write(&a, b"jpg1").unwrap();
        fs::write(&b, b"jpg2").unwrap();

        let csv = "old,new\nIMG_001.jpg,sunset.jpg\nIMG_002,mountains\n";
        let pairs = parse_mapping_csv(csv).unwrap();
        assert_eq!(pairs.len(), 2);

        let rules = [RenameRule::Mapping { pairs }];
        let manifest = apply(&[a, b], &rules).unwrap();
        assert_eq!(dir_names(dir.path()), ["mountains.jpg", "sunset.jpg"]);
        assert_eq!(fs::read(dir.path().join("sunset.jpg")).unwrap(), b"jpg1");
        assert_eq!(fs::read(dir.path().join("mountains.jpg")).unwrap(), b"jpg2");

        assert_eq!(undo(&manifest).unwrap(), 2);
        assert_eq!(dir_names(dir.path()), ["IMG_001.jpg", "IMG_002.jpg"]);
    }

    #[test]
    fn rules_support_numbering_regex_case_pattern_and_date_prefix() {
        let dir = tempfile::tempdir().unwrap();
        let a = dir.path().join("Draft Report 01.pdf");
        let b = dir.path().join("Draft Report 02.pdf");
        fs::write(&a, b"pdf-one").unwrap();
        fs::write(&b, b"pdf-two-longer").unwrap();

        let rules = [
            RenameRule::Replace {
                find: r"draft\s+".into(),
                replace: String::new(),
                case_sensitive: false,
                regex: true,
            },
            RenameRule::Case { mode: RenameCase::Slug },
            RenameRule::Number {
                start: 1,
                pad: 3,
                separator: "_".into(),
                at_start: true,
            },
            RenameRule::Suffix { text: "_final".into() },
        ];
        let items = preview(&[a.clone(), b.clone()], &rules).unwrap();
        assert_eq!(items[0].proposed_name, "001_report-01_final.pdf");
        assert_eq!(items[1].proposed_name, "002_report-02_final.pdf");
        assert!(items.iter().all(|i| i.error.is_none()));

        let pattern_items = preview(
            std::slice::from_ref(&a),
            &[RenameRule::Pattern {
                template: "{n}_{stem}_{size}.{ext}".into(),
            }],
        )
        .unwrap();
        assert_eq!(pattern_items[0].proposed_name, "1_Draft Report 01_7.pdf");

        let date_items = preview(
            &[a],
            &[RenameRule::DatePrefix {
                format: "YYYYMMDD".into(),
            }],
        )
        .unwrap();
        assert!(date_items[0].error.is_none());
        assert!(date_items[0].proposed_name.ends_with("_Draft Report 01.pdf"));
        assert_eq!(date_items[0].proposed_name.split('_').next().unwrap().len(), 8);
    }

    #[test]
    fn internal_case_insensitive_collision_flags_both_items() {
        let dir = tempfile::tempdir().unwrap();
        let a = dir.path().join("first.txt");
        let b = dir.path().join("second.txt");
        fs::write(&a, b"1").unwrap();
        fs::write(&b, b"2").unwrap();

        let mut pairs = BTreeMap::new();
        pairs.insert("first.txt".into(), "Same.txt".into());
        pairs.insert("second.txt".into(), "same.txt".into());
        let rules = [RenameRule::Mapping { pairs }];
        let items = preview(&[a, b], &rules).unwrap();
        assert!(items[0].error.is_some());
        assert!(items[1].error.is_some());
    }

    #[test]
    fn three_way_cycle_renames_and_undoes_cleanly() {
        let dir = tempfile::tempdir().unwrap();
        let a = dir.path().join("a.txt");
        let b = dir.path().join("b.txt");
        let c = dir.path().join("c.txt");
        fs::write(&a, b"A").unwrap();
        fs::write(&b, b"B").unwrap();
        fs::write(&c, b"C").unwrap();

        let pairs = parse_mapping_csv("from\tto\na.txt\tb.txt\nb.txt\tc.txt\nc.txt\ta.txt\n").unwrap();
        let rules = [RenameRule::Mapping { pairs }];
        let paths = [a.clone(), b.clone(), c.clone()];

        let items = preview(&paths, &rules).unwrap();
        assert!(items.iter().all(|i| i.cycle && i.error.is_none()));

        let manifest = apply(&paths, &rules).unwrap();
        assert_eq!(fs::read(&a).unwrap(), b"C");
        assert_eq!(fs::read(&b).unwrap(), b"A");
        assert_eq!(fs::read(&c).unwrap(), b"B");

        assert_eq!(undo(&manifest).unwrap(), 3);
        assert_eq!(fs::read(&a).unwrap(), b"A");
        assert_eq!(fs::read(&b).unwrap(), b"B");
        assert_eq!(fs::read(&c).unwrap(), b"C");
    }

    #[test]
    fn undo_refuses_when_original_slot_is_occupied_by_an_unrelated_file() {
        let dir = tempfile::tempdir().unwrap();
        let a = dir.path().join("orig.txt");
        fs::write(&a, b"old data").unwrap();

        let manifest = apply(
            std::slice::from_ref(&a),
            &[RenameRule::Prefix { text: "moved_".into() }],
        )
        .unwrap();
        fs::write(&a, b"unrelated newcomer").unwrap();

        let err = undo(&manifest).unwrap_err();
        assert_eq!(err, FfError::DestinationExists);
        assert_eq!(fs::read(&a).unwrap(), b"unrelated newcomer");
        assert_eq!(fs::read(dir.path().join("moved_orig.txt")).unwrap(), b"old data");
    }

    #[test]
    fn invalid_regex_returns_error_without_panicking() {
        let dir = tempfile::tempdir().unwrap();
        let a = dir.path().join("sample.txt");
        fs::write(&a, b"x").unwrap();

        let rules = [RenameRule::Replace {
            find: "[unclosed".into(),
            replace: "ok".into(),
            case_sensitive: true,
            regex: true,
        }];
        assert!(matches!(preview(&[a], &rules), Err(FfError::InvalidRequest { .. })));
    }

    fn prefixed(dir: &Path, names: &[&str]) -> Vec<(PathBuf, PathBuf)> {
        names
            .iter()
            .map(|n| (dir.join(n), dir.join(format!("n_{n}"))))
            .collect()
    }

    fn put(dir: &Path, name: &str, text: &str) {
        fs::write(dir.join(name), text).unwrap();
    }

    fn read(dir: &Path, name: &str) -> String {
        fs::read_to_string(dir.join(name)).unwrap()
    }

    thread_local! {
        /// How many moves this thread may still make before it is stopped.
        static STEPS: std::cell::Cell<Option<usize>> = const { std::cell::Cell::new(None) };
    }

    pub(super) fn count_step() {
        STEPS.with(|left| match left.get() {
            Some(0) => {
                left.set(None);
                panic!("stopped here on purpose");
            }
            Some(n) => left.set(Some(n - 1)),
            None => {}
        });
    }

    /// Runs `work`, stopping it where its move number `moves + 1` would be made. `true` if it got that far.
    fn stopped_after(moves: usize, work: impl FnOnce()) -> bool {
        STEPS.with(|left| left.set(Some(moves)));
        let stopped = std::panic::catch_unwind(std::panic::AssertUnwindSafe(work)).is_err();
        STEPS.with(|left| left.set(None));
        stopped
    }

    /// Four files that nothing but their contents tells apart, renamed in a circle and one onwards.
    fn alike(d: &Path) -> Vec<(PathBuf, PathBuf)> {
        let when = std::time::SystemTime::UNIX_EPOCH + std::time::Duration::from_secs(1_700_000_000);
        for name in ["a", "b", "c", "d"] {
            put(d, &format!("{name}.txt"), name);
            let file = fs::OpenOptions::new().write(true).open(d.join(format!("{name}.txt")));
            file.unwrap().set_modified(when).unwrap();
        }
        [("a", "b"), ("b", "c"), ("c", "a"), ("d", "e")]
            .iter()
            .map(|(from, to)| (d.join(format!("{from}.txt")), d.join(format!("{to}.txt"))))
            .collect()
    }

    fn assert_as_before(d: &Path, when: &str) {
        assert_eq!(dir_names(d), ["a.txt", "b.txt", "c.txt", "d.txt"], "{when}");
        for name in ["a", "b", "c", "d"] {
            assert_eq!(read(d, &format!("{name}.txt")), name, "{when}");
        }
    }

    #[test]
    fn files_of_one_size_and_date_get_their_own_names_back_wherever_the_rename_stops() {
        for moves in 0.. {
            let dir = tempfile::tempdir().unwrap();
            let d = dir.path();
            let ops = alike(d);
            if !stopped_after(moves, || execute_two_phase(&ops).unwrap()) {
                assert!(moves >= 10, "the rename was never stopped");
                break;
            }
            let done = recover(d).unwrap();
            assert_eq!(done.left, Vec::<String>::new(), "stopped after {moves} moves");
            assert_as_before(d, &format!("stopped after {moves} moves"));
        }
    }

    #[test]
    fn putting_names_back_can_itself_be_stopped_and_done_again() {
        for moves in 0..12 {
            for again in 0.. {
                let dir = tempfile::tempdir().unwrap();
                let d = dir.path();
                let ops = alike(d);
                if !stopped_after(moves, || execute_two_phase(&ops).unwrap()) {
                    return;
                }
                let stopped = stopped_after(again, || {
                    recover(d).unwrap();
                });
                let done = recover(d).unwrap();
                let when = format!("stopped after {moves} moves, then after {again}");
                assert_eq!(done.left, Vec::<String>::new(), "{when}");
                assert_as_before(d, &when);
                if !stopped {
                    break;
                }
            }
        }
    }

    /// Stops at the second new name, after `meanwhile` has had its way with the folder.
    fn stop_at_second(ops: &[(PathBuf, PathBuf)], meanwhile: impl Fn()) -> Result<()> {
        let mut n = 0;
        execute_with(ops, |from, to| {
            n += 1;
            if n == 2 {
                meanwhile();
                return Err(io::ErrorKind::PermissionDenied.into());
            }
            rename_no_replace(from, to)
        })
    }

    #[test]
    fn a_rename_that_stops_puts_every_name_back() {
        let dir = tempfile::tempdir().unwrap();
        let d = dir.path();
        put(d, "a.txt", "A");
        put(d, "b.txt", "B");
        let err = stop_at_second(&prefixed(d, &["a.txt", "b.txt"]), || {}).unwrap_err();
        assert!(matches!(err, FfError::Io { .. }), "{err:?}");
        assert_eq!(dir_names(d), ["a.txt", "b.txt"]);
        assert_eq!((read(d, "a.txt"), read(d, "b.txt")), ("A".into(), "B".into()));
    }

    #[test]
    fn putting_names_back_never_writes_over_a_file_that_appeared_meanwhile() {
        let dir = tempfile::tempdir().unwrap();
        let d = dir.path();
        put(d, "a.txt", "old A");
        put(d, "b.txt", "old B");
        let err = stop_at_second(&prefixed(d, &["a.txt", "b.txt"]), || {
            put(d, "a.txt", "newer A");
            fs::create_dir(d.join("b.txt")).unwrap();
        })
        .unwrap_err();
        let FfError::InvalidRequest { detail } = err else {
            panic!("{err:?}");
        };
        assert!(
            detail.contains("a.txt is taken, so your file is now a (2).txt"),
            "{detail}"
        );
        assert!(
            detail.contains("b.txt is taken, so your file is now b (2).txt"),
            "{detail}"
        );
        assert_eq!(dir_names(d), ["a (2).txt", "a.txt", "b (2).txt", "b.txt"]);
        assert_eq!(read(d, "a.txt"), "newer A");
        assert_eq!(
            (read(d, "a (2).txt"), read(d, "b (2).txt")),
            ("old A".into(), "old B".into())
        );
    }

    /// Ends a rename the way a killed process would: nothing after this point runs.
    fn killed_at(n: usize, ops: &[(PathBuf, PathBuf)]) {
        let mut seen = 0;
        let ran = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            execute_with(ops, |from, to| {
                seen += 1;
                assert!(seen != n, "stopped here on purpose");
                rename_no_replace(from, to)
            })
        }));
        assert!(ran.is_err());
    }

    #[test]
    fn a_killed_rename_is_put_back_from_its_record() {
        // Killed before the first new name, and after one of two.
        for stop in [1, 2] {
            let dir = tempfile::tempdir().unwrap();
            let d = dir.path();
            put(d, "a.txt", "A");
            put(d, "b.txt", "BB");
            killed_at(stop, &prefixed(d, &["a.txt", "b.txt"]));
            assert!(unfinished(d));
            let done = recover(d).unwrap();
            assert_eq!((done.restored, done.left.len()), (2, 0), "{done:?}");
            assert_eq!(dir_names(d), ["a.txt", "b.txt"]);
            assert_eq!((read(d, "a.txt"), read(d, "b.txt")), ("A".into(), "BB".into()));
        }
    }

    #[test]
    fn a_killed_swap_is_put_back_and_the_record_can_be_named() {
        let dir = tempfile::tempdir().unwrap();
        let d = dir.path();
        put(d, "a.txt", "A");
        put(d, "b.txt", "BB");
        killed_at(
            2,
            &[(d.join("a.txt"), d.join("b.txt")), (d.join("b.txt"), d.join("a.txt"))],
        );
        let record = fs::read_dir(d)
            .unwrap()
            .map(|e| e.unwrap().path())
            .find(|p| is_record(p))
            .unwrap();
        assert_eq!(restore(&record).unwrap().restored, 2);
        assert_eq!(dir_names(d), ["a.txt", "b.txt"]);
        assert_eq!((read(d, "a.txt"), read(d, "b.txt")), ("A".into(), "BB".into()));
    }

    #[test]
    fn the_next_rename_in_the_folder_first_undoes_a_killed_one() {
        let dir = tempfile::tempdir().unwrap();
        let d = dir.path();
        put(d, "a.txt", "A");
        put(d, "b.txt", "BB");
        put(d, "c.txt", "C");
        killed_at(1, &prefixed(d, &["a.txt", "b.txt"]));
        let rules = [RenameRule::Prefix { text: "x_".into() }];
        let err = apply(&[d.join("c.txt")], &rules).unwrap_err();
        assert!(matches!(err, FfError::InvalidRequest { .. }), "{err:?}");
        assert_eq!(dir_names(d), ["a.txt", "b.txt", "c.txt"]);
        apply(&[d.join("c.txt")], &rules).unwrap();
        assert_eq!(dir_names(d), ["a.txt", "b.txt", "x_c.txt"]);
    }

    #[test]
    fn a_rename_still_at_work_is_left_alone() {
        let dir = tempfile::tempdir().unwrap();
        let d = dir.path();
        put(d, "a.txt", "A");
        let mut seen = false;
        execute_with(&prefixed(d, &["a.txt"]), |from, to| {
            seen = true;
            assert_eq!(recover(d).unwrap(), Restored::default());
            rename_no_replace(from, to)
        })
        .unwrap();
        assert!(seen);
        assert_eq!(dir_names(d), ["n_a.txt"]);
    }

    /// Nothing moves unless the record of it could be written first.
    #[cfg(unix)]
    #[test]
    fn a_folder_that_takes_no_record_is_left_as_it_is() {
        use std::os::unix::fs::PermissionsExt;
        let dir = tempfile::tempdir().unwrap();
        let d = dir.path().join("locked");
        fs::create_dir(&d).unwrap();
        put(&d, "a.txt", "A");
        fs::set_permissions(&d, fs::Permissions::from_mode(0o500)).unwrap();
        if fs::File::create(d.join("probe")).is_ok() {
            eprintln!("not run: this account may write anywhere");
            return;
        }
        let out = execute_two_phase(&prefixed(&d, &["a.txt"]));
        fs::set_permissions(&d, fs::Permissions::from_mode(0o700)).unwrap();
        assert!(out.is_err());
        assert_eq!(dir_names(&d), ["a.txt"]);
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn a_full_disk_stops_a_rename_before_any_file_moves() {
        let dir = tempfile::tempdir().unwrap();
        let d = dir.path();
        let at = std::ffi::CString::new(d.to_str().unwrap()).unwrap();
        let kind = c"tmpfs".as_ptr();
        // SAFETY: all strings end with a zero byte and live until the call returns.
        let mounted = unsafe { libc::mount(kind, at.as_ptr(), kind, 0, c"size=64k".as_ptr().cast()) } == 0;
        if !mounted {
            eprintln!("not run: making a drive needs an administrator");
            return;
        }
        put(d, "a.txt", "A");
        let filled = fs::write(d.join("fill"), vec![0u8; 1 << 20]);
        let out = execute_two_phase(&prefixed(d, &["a.txt"]));
        let names = dir_names(d);
        // SAFETY: the path ends with a zero byte.
        unsafe { libc::umount(at.as_ptr()) };
        assert!(filled.is_err());
        assert!(out.is_err(), "{out:?}");
        assert_eq!(names, ["a.txt", "fill"]);
    }

    #[test]
    fn a_hard_link_under_another_name_is_an_external_collision() {
        let dir = tempfile::tempdir().unwrap();
        let d = dir.path();
        let a = d.join("a.txt");
        let alias = d.join("alias.txt");
        fs::write(&a, b"original").unwrap();
        fs::hard_link(&a, &alias).unwrap();
        let mut pairs = BTreeMap::new();
        pairs.insert("a.txt".into(), "alias.txt".into());
        let rules = [RenameRule::Mapping { pairs }];
        let items = preview(std::slice::from_ref(&a), &rules).unwrap();
        assert!(items[0].error.is_some(), "a separate hard link is still a name in use");
        assert!(apply(std::slice::from_ref(&a), &rules).is_err());
        assert_eq!(fs::read(&a).unwrap(), b"original");
        assert_eq!(fs::read(&alias).unwrap(), b"original");
        assert_eq!(dir_names(d), ["a.txt", "alias.txt"]);
    }

    #[test]
    fn unicode_normalisation_collisions_are_flagged_in_preview() {
        let dir = tempfile::tempdir().unwrap();
        let d = dir.path();
        let a = d.join("first.txt");
        let b = d.join("second.txt");
        fs::write(&a, b"1").unwrap();
        fs::write(&b, b"2").unwrap();
        let mut pairs = BTreeMap::new();
        pairs.insert("first.txt".into(), "caf\u{e9}.txt".into());
        pairs.insert("second.txt".into(), "cafe\u{301}.txt".into());
        let rules = [RenameRule::Mapping { pairs }];
        let items = preview(&[a.clone(), b.clone()], &rules).unwrap();
        assert!(items.iter().all(|item| item.error.is_some()));
        assert!(apply(&[a, b], &rules).is_err());
        assert_eq!(dir_names(d), ["first.txt", "second.txt"]);
    }
}
