//! Transactional batch file renaming with preview validation, two-phase staging and safe undo.
use crate::publish::Identity;
use ff_core::{FfError, RenameCase, RenamePreviewItem, RenameRule, RenameUndoEntry, RenameUndoManifest, Result};
use regex::{NoExpand, Regex, RegexBuilder};
use std::{
    collections::{BTreeMap, HashMap, HashSet},
    fmt::Write as _,
    fs,
    path::{Path, PathBuf},
    time::{SystemTime, UNIX_EPOCH},
};

const MANIFEST_VERSION: u32 = 1;
const MAX_REGEX_BYTES: usize = 1 << 20;
const MAX_FILENAME_BYTES: usize = 255;
const MAX_FULL_PATH_CHARS: usize = 240;
const MAX_NUMBER_PAD: usize = 16;
const MAX_SAFE_UNIX_DAYS: i64 = 3_652_425;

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
        let case_only = changed
            && (original_name.eq_ignore_ascii_case(&proposed_name)
                || original_name.to_lowercase() == proposed_name.to_lowercase());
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
            let key = (entry.dir_key.clone(), entry.proposed_name.to_lowercase());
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
        let key = (entry.dir_key.clone(), entry.original_name.to_lowercase());
        all_source_keys.entry(key).or_default().push(idx);
        if entry.changed {
            moving_sources.push((entry.path.clone(), entry.source_id.clone()));
        }
    }

    let mut out = Vec::with_capacity(entries.len());
    for (idx, mut entry) in entries.into_iter().enumerate() {
        let target_key = (entry.dir_key.clone(), entry.proposed_name.to_lowercase());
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

        if !seen_to.insert((to_dir.clone(), to_name.to_lowercase()))
            || !seen_from.insert((from_dir, from_name.to_lowercase()))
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
    moving_sources
        .iter()
        .any(|(_, src_id)| src_id.as_ref().is_some_and(|id| id.same_file(&target_id)))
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
    let mut staged: Vec<PathBuf> = Vec::with_capacity(ops.len());

    // Phase 1: move every changing file to a unique hidden sibling name in its own folder.
    for (idx, (src, _)) in ops.iter().enumerate() {
        let parent = match src.parent() {
            Some(p) if !p.as_os_str().is_empty() => p,
            _ => Path::new("."),
        };
        let tmp = stage_to_temp(src, parent, idx).map_err(|e| {
            rollback_staged(ops, &staged);
            map_rename_error(e)
        })?;
        staged.push(tmp);
    }

    // Phase 2: move every staged file into its final destination.
    let mut committed: Vec<usize> = Vec::with_capacity(ops.len());
    for (idx, (_, dst)) in ops.iter().enumerate() {
        if let Err(e) = rename_no_replace(&staged[idx], dst) {
            // Pull already-committed files back to their temporary slots before restoring originals,
            // so swapped or cycled paths cannot block rollback.
            for &done_idx in committed.iter().rev() {
                if let (Some((_, committed_dst)), Some(tmp)) = (ops.get(done_idx), staged.get(done_idx)) {
                    let _ = fs::rename(committed_dst, tmp);
                }
            }
            rollback_staged(ops, &staged);
            return Err(map_rename_error(e));
        }
        committed.push(idx);
    }

    let mut synced_dirs: HashSet<PathBuf> = HashSet::new();
    for (_, dst) in ops {
        if let Some(parent) = dst.parent() {
            let dir = if parent.as_os_str().is_empty() {
                PathBuf::from(".")
            } else {
                parent.to_path_buf()
            };
            if synced_dirs.insert(dir.clone()) {
                sync_dir(&dir);
            }
        }
    }

    Ok(())
}

fn stage_to_temp(src: &Path, parent: &Path, idx: usize) -> std::io::Result<PathBuf> {
    for _ in 0..16 {
        let token = rand::random::<u64>();
        let candidate = parent.join(format!(".quirehut-rename-{token:016x}-{idx}.tmp"));
        match rename_no_replace(src, &candidate) {
            Ok(()) => return Ok(candidate),
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => continue,
            Err(e) => return Err(e),
        }
    }
    Err(std::io::Error::new(
        std::io::ErrorKind::AlreadyExists,
        "could not allocate temporary rename slot",
    ))
}

fn rollback_staged(ops: &[(PathBuf, PathBuf)], staged: &[PathBuf]) {
    for (idx, tmp) in staged.iter().enumerate().rev() {
        if let Some((orig, _)) = ops.get(idx) {
            let _ = fs::rename(tmp, orig);
        }
    }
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
}
