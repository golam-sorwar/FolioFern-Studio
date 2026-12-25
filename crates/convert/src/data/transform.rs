//! Reversible cleaning, normalization, join, append and paged slicing transforms for Data Studio.
use super::dates::{parse_date, parse_date_to_iso};
use ff_core::{
    DataCellType, DataColumnMeta, DataRow, DataTable, FfError, FilterCondition, FilterOp, JoinKind, Result,
    TransformStep, Warning,
};
use regex::{NoExpand, RegexBuilder};
use serde::{Deserialize, Serialize};
use std::cmp::Ordering;
use std::collections::{HashMap, HashSet};

const MAX_COLUMNS: usize = 2_000;
const MAX_ROWS: usize = 1_000_000;
const MAX_CELLS: usize = 5_000_000;
const MAX_CELL_BYTES: usize = 10 << 20;
const MAX_REGEX_BYTES: usize = 1 << 20;
const MAX_PREVIEW_SAMPLES: usize = 25;

/// Summary of the effect a single transform step would have before committing it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TransformPreview {
    pub step_name: String,
    pub affected_rows: usize,
    pub rows_before: usize,
    pub rows_after: usize,
    pub sample_changes: Vec<(usize, String, String)>,
}

/// Reversible step stack that preserves exact snapshots so any step (including joins) can be undone.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct TransformHistory {
    pub initial: DataTable,
    pub steps: Vec<TransformStep>,
    pub snapshots: Vec<DataTable>,
}

impl TransformHistory {
    pub fn new(initial: DataTable) -> Self {
        Self {
            initial,
            steps: Vec::new(),
            snapshots: Vec::new(),
        }
    }

    /// Returns the active table state after all applied steps.
    pub fn current(&self) -> &DataTable {
        self.snapshots.last().unwrap_or(&self.initial)
    }

    /// Applies one transform step, recording its exact post-step snapshot for full undo.
    pub fn apply_step(&mut self, step: TransformStep, right: Option<&DataTable>) -> Result<&DataTable> {
        let next = apply_transform(self.current(), &step, right)?;
        self.steps.push(step);
        self.snapshots.push(next);
        Ok(self.current())
    }

    /// Undoes the most recent step, restoring exact headers, row order, cells and metadata.
    pub fn undo(&mut self) -> Option<TransformStep> {
        let step = self.steps.pop()?;
        self.snapshots.pop();
        Some(step)
    }

    pub fn can_undo(&self) -> bool {
        !self.steps.is_empty()
    }

    pub fn reset(&mut self) {
        self.steps.clear();
        self.snapshots.clear();
    }
}

/// Returns a bounded page slice of rows and the total row count for virtualized table rendering.
pub fn page_rows(table: &DataTable, offset: usize, limit: usize) -> (&[DataRow], usize) {
    let total = table.rows.len();
    let start = offset.min(total);
    let end = start.saturating_add(limit).min(total);
    (&table.rows[start..end], total)
}

/// A copy of the table metadata with no rows, so transforms clone only the rows they keep.
fn table_without_rows(table: &DataTable) -> DataTable {
    DataTable {
        source_name: table.source_name.clone(),
        source_kind: table.source_kind,
        sheet_name: table.sheet_name.clone(),
        available_sheets: table.available_sheets.clone(),
        delimiter: table.delimiter,
        encoding: table.encoding.clone(),
        date_convention: table.date_convention.clone(),
        headers: table.headers.clone(),
        columns: Vec::new(),
        rows: Vec::new(),
        warnings: table.warnings.clone(),
    }
}

/// Finds all duplicate row-index groups matching on `columns` (or all columns if `columns` is empty).
/// Only groups containing two or more rows are returned, in deterministic first-seen order.
pub fn find_duplicate_groups(table: &DataTable, columns: &[String]) -> Result<Vec<Vec<usize>>> {
    let col_indices = resolve_key_columns(table, columns)?;
    // Each key is stored once, with the first row that introduced it.
    let mut groups: HashMap<Vec<String>, (usize, Vec<usize>)> = HashMap::with_capacity(table.rows.len());

    for (row_idx, row) in table.rows.iter().enumerate() {
        let key = extract_row_key(row, &col_indices);
        match groups.entry(key) {
            std::collections::hash_map::Entry::Occupied(mut slot) => slot.get_mut().1.push(row_idx),
            std::collections::hash_map::Entry::Vacant(slot) => {
                slot.insert((row_idx, vec![row_idx]));
            }
        }
    }

    let mut found: Vec<(usize, Vec<usize>)> = groups.into_values().filter(|(_, indices)| indices.len() > 1).collect();
    found.sort_unstable_by_key(|(first, _)| *first);
    Ok(found.into_iter().map(|(_, indices)| indices).collect())
}

/// Previews the impact of a transform step without modifying the input table.
pub fn preview_step(table: &DataTable, step: &TransformStep, right: Option<&DataTable>) -> Result<TransformPreview> {
    let after = apply_transform(table, step, right)?;
    let rows_before = table.rows.len();
    let rows_after = after.rows.len();
    let step_name = step_label(step).to_owned();
    let mut affected_rows = 0usize;
    let mut sample_changes: Vec<(usize, String, String)> = Vec::new();

    match step {
        TransformStep::Sort { column, .. } => {
            let col_idx = find_column_index(&table.headers, column).unwrap_or(0);
            for (before_row, after_row) in table.rows.iter().zip(after.rows.iter()) {
                if before_row.source_row != after_row.source_row || before_row.cells != after_row.cells {
                    affected_rows += 1;
                    if sample_changes.len() < MAX_PREVIEW_SAMPLES {
                        let before_val = before_row.cells.get(col_idx).cloned().unwrap_or_default();
                        let after_val = after_row.cells.get(col_idx).cloned().unwrap_or_default();
                        sample_changes.push((after_row.source_row, before_val, after_val));
                    }
                }
            }
        }
        TransformStep::Filter { .. } | TransformStep::RemoveDuplicates { .. } => {
            let mut kept_counts: HashMap<(usize, &[String]), usize> = HashMap::with_capacity(after.rows.len());
            for r in &after.rows {
                *kept_counts.entry((r.source_row, r.cells.as_slice())).or_insert(0) += 1;
            }
            for row in &table.rows {
                let key = (row.source_row, row.cells.as_slice());
                match kept_counts.get_mut(&key) {
                    Some(count) if *count > 0 => *count -= 1,
                    _ => {
                        affected_rows += 1;
                        if sample_changes.len() < MAX_PREVIEW_SAMPLES {
                            sample_changes.push((row.source_row, summarize_row(row), "<removed>".to_owned()));
                        }
                    }
                }
            }
        }
        TransformStep::FindReplace { column, .. } => {
            let target_col = column.as_deref().and_then(|c| find_column_index(&table.headers, c));
            for (before_row, after_row) in table.rows.iter().zip(after.rows.iter()) {
                if before_row.cells != after_row.cells {
                    affected_rows += 1;
                    if sample_changes.len() < MAX_PREVIEW_SAMPLES {
                        let (before_s, after_s) = match target_col {
                            Some(ci) => (
                                before_row.cells.get(ci).cloned().unwrap_or_default(),
                                after_row.cells.get(ci).cloned().unwrap_or_default(),
                            ),
                            None => first_changed_pair(&before_row.cells, &after_row.cells),
                        };
                        sample_changes.push((before_row.source_row, before_s, after_s));
                    }
                }
            }
        }
        TransformStep::NormalizeDate { column, .. } | TransformStep::NormalizePhone { column, .. } => {
            let col_idx = find_column_index(&table.headers, column).unwrap_or(0);
            for (before_row, after_row) in table.rows.iter().zip(after.rows.iter()) {
                let before_val = before_row.cells.get(col_idx).map(String::as_str).unwrap_or("");
                let after_val = after_row.cells.get(col_idx).map(String::as_str).unwrap_or("");
                if before_val != after_val || before_row.doubtful != after_row.doubtful {
                    affected_rows += 1;
                    if sample_changes.len() < MAX_PREVIEW_SAMPLES {
                        sample_changes.push((before_row.source_row, before_val.to_owned(), after_val.to_owned()));
                    }
                }
            }
        }
        TransformStep::SplitColumn { column, into, .. } => {
            let src_idx = find_column_index(&table.headers, column).unwrap_or(0);
            let out_indices: Vec<usize> = into
                .iter()
                .filter_map(|name| find_column_index(&after.headers, name))
                .collect();
            for (before_row, after_row) in table.rows.iter().zip(after.rows.iter()) {
                let src_val = before_row.cells.get(src_idx).map(String::as_str).unwrap_or("");
                let produced: Vec<&str> = out_indices
                    .iter()
                    .map(|&ci| after_row.cells.get(ci).map(String::as_str).unwrap_or(""))
                    .collect();
                if !src_val.is_empty() || produced.iter().any(|s| !s.is_empty()) {
                    affected_rows += 1;
                    if sample_changes.len() < MAX_PREVIEW_SAMPLES {
                        sample_changes.push((before_row.source_row, src_val.to_owned(), produced.join(" | ")));
                    }
                }
            }
        }
        TransformStep::MergeColumns { columns, into, .. } => {
            let src_indices: Vec<usize> = columns
                .iter()
                .filter_map(|name| find_column_index(&table.headers, name))
                .collect();
            let dst_idx = find_column_index(&after.headers, into);
            for (before_row, after_row) in table.rows.iter().zip(after.rows.iter()) {
                let dst_val = dst_idx
                    .and_then(|ci| after_row.cells.get(ci))
                    .map(String::as_str)
                    .unwrap_or("");
                let src_summary: Vec<&str> = src_indices
                    .iter()
                    .map(|&ci| before_row.cells.get(ci).map(String::as_str).unwrap_or(""))
                    .collect();
                if !dst_val.is_empty() || src_summary.iter().any(|s| !s.is_empty()) {
                    affected_rows += 1;
                    if sample_changes.len() < MAX_PREVIEW_SAMPLES {
                        sample_changes.push((before_row.source_row, src_summary.join(" | "), dst_val.to_owned()));
                    }
                }
            }
        }
        TransformStep::Join { left_key, .. } => {
            let key_idx = find_column_index(&table.headers, left_key).unwrap_or(0);
            affected_rows = rows_after.max(rows_before);
            for row in after.rows.iter().take(MAX_PREVIEW_SAMPLES) {
                let key_val = row.cells.get(key_idx).cloned().unwrap_or_default();
                sample_changes.push((row.source_row, key_val, summarize_row(row)));
            }
        }
        TransformStep::Append => {
            affected_rows = rows_after.saturating_sub(rows_before);
            for row in after.rows.iter().skip(rows_before).take(MAX_PREVIEW_SAMPLES) {
                sample_changes.push((row.source_row, "<appended>".to_owned(), summarize_row(row)));
            }
        }
    }

    Ok(TransformPreview {
        step_name,
        affected_rows,
        rows_before,
        rows_after,
        sample_changes,
    })
}

/// Applies one transform step cleanly to `table`, returning a new `DataTable` with updated column metadata.
pub fn apply_transform(table: &DataTable, step: &TransformStep, right: Option<&DataTable>) -> Result<DataTable> {
    match step {
        TransformStep::Sort {
            column,
            descending,
            numeric,
        } => apply_sort(table, column, *descending, *numeric),
        TransformStep::Filter { conditions, match_all } => apply_filter(table, conditions, *match_all),
        TransformStep::RemoveDuplicates { columns, keep_last } => apply_remove_duplicates(table, columns, *keep_last),
        TransformStep::SplitColumn {
            column,
            delimiter,
            into,
        } => apply_split_column(table, column, delimiter, into),
        TransformStep::MergeColumns {
            columns,
            separator,
            into,
        } => apply_merge_columns(table, columns, separator, into),
        TransformStep::FindReplace {
            column,
            find,
            replace,
            case_sensitive,
            regex,
        } => apply_find_replace(table, column.as_deref(), find, replace, *case_sensitive, *regex),
        TransformStep::NormalizeDate {
            column,
            input_convention,
        } => apply_normalize_date(table, column, input_convention),
        TransformStep::NormalizePhone {
            column,
            default_country_code,
        } => apply_normalize_phone(table, column, default_country_code),
        TransformStep::Join {
            left_key,
            right_key,
            kind,
            prefix,
        } => {
            let right_table = right.ok_or_else(|| FfError::invalid("join requires a second table"))?;
            apply_join(table, right_table, left_key, right_key, *kind, prefix)
        }
        TransformStep::Append => {
            let right_table = right.ok_or_else(|| FfError::invalid("append requires a second table"))?;
            apply_append(table, right_table)
        }
    }
}

fn step_label(step: &TransformStep) -> &'static str {
    match step {
        TransformStep::Sort { .. } => "Sort",
        TransformStep::Filter { .. } => "Filter",
        TransformStep::RemoveDuplicates { .. } => "Remove duplicates",
        TransformStep::SplitColumn { .. } => "Split column",
        TransformStep::MergeColumns { .. } => "Merge columns",
        TransformStep::FindReplace { .. } => "Find & replace",
        TransformStep::NormalizeDate { .. } => "Normalize date",
        TransformStep::NormalizePhone { .. } => "Normalize phone",
        TransformStep::Join { .. } => "Join",
        TransformStep::Append => "Append",
    }
}

// ---- Individual transform implementations ----

fn apply_sort(table: &DataTable, column: &str, descending: bool, numeric: bool) -> Result<DataTable> {
    let col_idx = require_column(&table.headers, column)?;
    let mut out = table_without_rows(table);

    if numeric {
        // Pre-parse keys once to guarantee a strict total order and fast O(N log N) sorting.
        let mut keyed: Vec<(Option<ParsedDecimal>, &str, usize)> = table
            .rows
            .iter()
            .enumerate()
            .map(|(idx, row)| {
                let raw = row.cells.get(col_idx).map(String::as_str).unwrap_or("");
                let trimmed = raw.trim();
                (ParsedDecimal::parse(trimmed), trimmed, idx)
            })
            .collect();

        keyed.sort_by(|(na, sa, _), (nb, sb, _)| {
            let ord = match (na, nb) {
                (Some(a), Some(b)) => a.cmp(b),
                (Some(_), None) => return Ordering::Less,
                (None, Some(_)) => return Ordering::Greater,
                (None, None) => match (sa.is_empty(), sb.is_empty()) {
                    (true, true) => return Ordering::Equal,
                    (true, false) => return Ordering::Greater,
                    (false, true) => return Ordering::Less,
                    (false, false) => sa.cmp(sb),
                },
            };
            if descending {
                ord.reverse()
            } else {
                ord
            }
        });

        out.rows = keyed.into_iter().map(|(_, _, idx)| table.rows[idx].clone()).collect();
    } else {
        out.rows = table.rows.clone();
        out.rows.sort_by(|a, b| {
            let sa = a.cells.get(col_idx).map(String::as_str).unwrap_or("");
            let sb = b.cells.get(col_idx).map(String::as_str).unwrap_or("");
            match (sa.is_empty(), sb.is_empty()) {
                (true, true) => Ordering::Equal,
                (true, false) => Ordering::Greater,
                (false, true) => Ordering::Less,
                (false, false) => {
                    let ord = sa.cmp(sb);
                    if descending {
                        ord.reverse()
                    } else {
                        ord
                    }
                }
            }
        });
    }

    out.columns = infer_columns(&out.headers, &out.rows, &out.date_convention);
    Ok(out)
}

fn apply_filter(table: &DataTable, conditions: &[FilterCondition], match_all: bool) -> Result<DataTable> {
    let mut resolved = Vec::with_capacity(conditions.len());
    for cond in conditions {
        let col_idx = require_column(&table.headers, &cond.column)?;
        let numeric_target = ParsedDecimal::parse(cond.value.trim());
        resolved.push((col_idx, cond, numeric_target));
    }

    if resolved.is_empty() {
        return Ok(table.clone());
    }
    let mut out = table_without_rows(table);
    out.rows = table
        .rows
        .iter()
        .filter(|row| {
            if match_all {
                resolved
                    .iter()
                    .all(|(ci, cond, num)| eval_condition(row, *ci, cond, num.as_ref()))
            } else {
                resolved
                    .iter()
                    .any(|(ci, cond, num)| eval_condition(row, *ci, cond, num.as_ref()))
            }
        })
        .cloned()
        .collect();

    out.columns = infer_columns(&out.headers, &out.rows, &out.date_convention);
    Ok(out)
}

fn eval_condition(row: &DataRow, col_idx: usize, cond: &FilterCondition, num_target: Option<&ParsedDecimal>) -> bool {
    let cell = row.cells.get(col_idx).map(String::as_str).unwrap_or("");
    match cond.op {
        FilterOp::Equals => cell == cond.value,
        FilterOp::NotEquals => cell != cond.value,
        FilterOp::Contains => cell.contains(cond.value.as_str()),
        FilterOp::StartsWith => cell.starts_with(cond.value.as_str()),
        FilterOp::EndsWith => cell.ends_with(cond.value.as_str()),
        FilterOp::GreaterThan => compare_ordered_filter(cell, &cond.value, num_target) == Some(Ordering::Greater),
        FilterOp::LessThan => compare_ordered_filter(cell, &cond.value, num_target) == Some(Ordering::Less),
        FilterOp::Empty => cell.trim().is_empty(),
        FilterOp::NotEmpty => !cell.trim().is_empty(),
    }
}

fn compare_ordered_filter(cell: &str, target: &str, num_target: Option<&ParsedDecimal>) -> Option<Ordering> {
    let trimmed = cell.trim();
    if trimmed.is_empty() {
        return None;
    }
    if let (Some(a), Some(b)) = (ParsedDecimal::parse(trimmed), num_target) {
        return Some(a.cmp(b));
    }
    Some(cell.cmp(target))
}

fn apply_remove_duplicates(table: &DataTable, columns: &[String], keep_last: bool) -> Result<DataTable> {
    let col_indices = resolve_key_columns(table, columns)?;
    let mut out = table_without_rows(table);

    if keep_last {
        let mut last_seen: HashMap<Vec<String>, usize> = HashMap::with_capacity(table.rows.len());
        for (idx, row) in table.rows.iter().enumerate() {
            last_seen.insert(extract_row_key(row, &col_indices), idx);
        }
        let mut kept = Vec::with_capacity(last_seen.len());
        for (idx, row) in table.rows.iter().enumerate() {
            let key = extract_row_key(row, &col_indices);
            if last_seen.get(&key).copied() == Some(idx) {
                kept.push(row.clone());
            }
        }
        out.rows = kept;
    } else {
        let mut seen: HashSet<Vec<String>> = HashSet::with_capacity(table.rows.len());
        let mut kept = Vec::with_capacity(table.rows.len());
        for row in &table.rows {
            if seen.insert(extract_row_key(row, &col_indices)) {
                kept.push(row.clone());
            }
        }
        out.rows = kept;
    }

    out.columns = infer_columns(&out.headers, &out.rows, &out.date_convention);
    Ok(out)
}

fn apply_split_column(table: &DataTable, column: &str, delimiter: &str, into: &[String]) -> Result<DataTable> {
    let src_idx = require_column(&table.headers, column)?;
    if delimiter.is_empty() {
        return Err(FfError::invalid("split delimiter cannot be empty"));
    }
    if into.is_empty() {
        return Err(FfError::invalid("at least one target column name is required"));
    }

    let mut out = table.clone();
    let mut target_indices = Vec::with_capacity(into.len());
    let mut seen_targets: HashSet<&str> = HashSet::new();
    for raw_name in into {
        let name = raw_name.trim();
        if name.is_empty() {
            return Err(FfError::invalid("target column name cannot be empty"));
        }
        if !seen_targets.insert(name) {
            return Err(FfError::invalid(format!("duplicate target column name \"{name}\"")));
        }
        if let Some(existing) = find_column_index(&out.headers, name) {
            target_indices.push(existing);
        } else {
            out.headers.push(name.to_owned());
            target_indices.push(out.headers.len() - 1);
        }
    }

    let new_width = out.headers.len();
    check_table_bounds(out.rows.len(), new_width)?;

    for row in &mut out.rows {
        if row.cells.len() < new_width {
            row.cells.resize(new_width, String::new());
        }
        if !row.formulas.is_empty() && row.formulas.len() < new_width {
            row.formulas.resize(new_width, None);
        }
        let source_val = row.cells.get(src_idx).cloned().unwrap_or_default();
        let mut parts = source_val.splitn(target_indices.len(), delimiter);
        for &dst in &target_indices {
            let piece = parts.next().unwrap_or("");
            if piece.len() > MAX_CELL_BYTES {
                return Err(FfError::invalid("a cell exceeds the safe size limit"));
            }
            row.cells[dst] = piece.to_owned();
        }
    }

    out.columns = infer_columns(&out.headers, &out.rows, &out.date_convention);
    Ok(out)
}

fn apply_merge_columns(table: &DataTable, columns: &[String], separator: &str, into: &str) -> Result<DataTable> {
    if columns.is_empty() {
        return Err(FfError::invalid("at least one source column is required for merge"));
    }
    let dst_name = into.trim();
    if dst_name.is_empty() {
        return Err(FfError::invalid("target column name cannot be empty"));
    }

    let mut src_indices = Vec::with_capacity(columns.len());
    for col in columns {
        src_indices.push(require_column(&table.headers, col)?);
    }

    let mut out = table.clone();
    let dst_idx = if let Some(existing) = find_column_index(&out.headers, dst_name) {
        existing
    } else {
        out.headers.push(dst_name.to_owned());
        out.headers.len() - 1
    };

    let new_width = out.headers.len();
    check_table_bounds(out.rows.len(), new_width)?;

    for row in &mut out.rows {
        if row.cells.len() < new_width {
            row.cells.resize(new_width, String::new());
        }
        if !row.formulas.is_empty() && row.formulas.len() < new_width {
            row.formulas.resize(new_width, None);
        }
        let merged = src_indices
            .iter()
            .map(|&ci| row.cells.get(ci).map(String::as_str).unwrap_or(""))
            .collect::<Vec<_>>()
            .join(separator);
        if merged.len() > MAX_CELL_BYTES {
            return Err(FfError::invalid("merged cell exceeds the safe size limit"));
        }
        row.cells[dst_idx] = merged;
    }

    out.columns = infer_columns(&out.headers, &out.rows, &out.date_convention);
    Ok(out)
}

fn apply_find_replace(
    table: &DataTable,
    column: Option<&str>,
    find: &str,
    replace: &str,
    case_sensitive: bool,
    use_regex: bool,
) -> Result<DataTable> {
    if find.is_empty() {
        return Err(FfError::invalid("search text cannot be empty"));
    }
    let target_col = match column {
        Some(col) => Some(require_column(&table.headers, col)?),
        None => None,
    };

    let compiled = if use_regex {
        let re = RegexBuilder::new(find)
            .case_insensitive(!case_sensitive)
            .size_limit(MAX_REGEX_BYTES)
            .dfa_size_limit(MAX_REGEX_BYTES)
            .build()
            .map_err(|e| FfError::invalid(format!("invalid regular expression: {e}")))?;
        Some((re, true))
    } else if !case_sensitive {
        let re = RegexBuilder::new(&regex::escape(find))
            .case_insensitive(true)
            .size_limit(MAX_REGEX_BYTES)
            .dfa_size_limit(MAX_REGEX_BYTES)
            .build()
            .map_err(|e| FfError::invalid(format!("search pattern exceeds safe limits: {e}")))?;
        Some((re, false))
    } else {
        None
    };

    let mut out = table.clone();
    for row in &mut out.rows {
        let range = match target_col {
            Some(ci) => ci..ci.saturating_add(1).min(row.cells.len()),
            None => 0..row.cells.len(),
        };
        for ci in range {
            let replaced = match &compiled {
                Some((re, true)) => re.replace_all(&row.cells[ci], replace).into_owned(),
                Some((re, false)) => re.replace_all(&row.cells[ci], NoExpand(replace)).into_owned(),
                None => row.cells[ci].replace(find, replace),
            };
            if replaced.len() > MAX_CELL_BYTES {
                return Err(FfError::invalid("replacement result exceeds the safe cell size limit"));
            }
            row.cells[ci] = replaced;
        }
    }

    out.columns = infer_columns(&out.headers, &out.rows, &out.date_convention);
    Ok(out)
}

fn apply_normalize_date(table: &DataTable, column: &str, input_convention: &str) -> Result<DataTable> {
    let col_idx = require_column(&table.headers, column)?;
    let conv = input_convention.trim().to_ascii_lowercase();
    if !matches!(conv.as_str(), "" | "auto" | "iso" | "ymd" | "dmy" | "mdy") {
        return Err(FfError::invalid(format!(
            "unsupported date convention \"{input_convention}\""
        )));
    }

    let mut out = table.clone();
    let mut unparseable_count = 0usize;

    for row in &mut out.rows {
        let raw = row.cells.get(col_idx).map(String::as_str).unwrap_or("");
        let trimmed = raw.trim();
        if trimmed.is_empty() {
            continue;
        }
        match parse_date_to_iso(trimmed, &conv) {
            Some(iso) => {
                if let Some(slot) = row.cells.get_mut(col_idx) {
                    *slot = iso;
                }
            }
            None => {
                unparseable_count += 1;
                if !row.doubtful.contains(&col_idx) {
                    row.doubtful.push(col_idx);
                    row.doubtful.sort_unstable();
                }
            }
        }
    }

    if unparseable_count > 0 {
        out.warnings.push(Warning::new(
            "date_normalize_unparseable",
            format!("{unparseable_count} cell(s) in \"{column}\" could not be parsed as dates."),
        ));
    }
    out.date_convention = "ymd".to_owned();
    out.columns = infer_columns(&out.headers, &out.rows, &out.date_convention);
    Ok(out)
}

fn apply_normalize_phone(table: &DataTable, column: &str, default_country_code: &str) -> Result<DataTable> {
    let col_idx = require_column(&table.headers, column)?;
    let cc_digits: String = default_country_code.chars().filter(char::is_ascii_digit).collect();

    let mut out = table.clone();
    let mut invalid_count = 0usize;

    for row in &mut out.rows {
        let raw = row.cells.get(col_idx).map(String::as_str).unwrap_or("");
        let trimmed = raw.trim();
        if trimmed.is_empty() {
            continue;
        }
        match normalize_phone_value(trimmed, &cc_digits) {
            Some(norm) => {
                if let Some(slot) = row.cells.get_mut(col_idx) {
                    *slot = norm;
                }
            }
            None => {
                invalid_count += 1;
                if !row.doubtful.contains(&col_idx) {
                    row.doubtful.push(col_idx);
                    row.doubtful.sort_unstable();
                }
            }
        }
    }

    if invalid_count > 0 {
        out.warnings.push(Warning::new(
            "phone_normalize_invalid",
            format!("{invalid_count} cell(s) in \"{column}\" did not contain a valid phone number."),
        ));
    }
    out.columns = infer_columns(&out.headers, &out.rows, &out.date_convention);
    Ok(out)
}

fn apply_join(
    left: &DataTable,
    right: &DataTable,
    left_key: &str,
    right_key: &str,
    kind: JoinKind,
    prefix: &str,
) -> Result<DataTable> {
    let left_key_idx = require_column(&left.headers, left_key)?;
    let right_key_idx = require_column(&right.headers, right_key)?;

    let left_width = left.headers.len();
    let right_width = right.headers.len();
    let out_width = left_width.saturating_add(right_width);
    if out_width > MAX_COLUMNS {
        return Err(FfError::invalid("joined table has too many columns"));
    }

    let mut out_headers = left.headers.clone();
    let mut used_names: HashSet<String> = left.headers.iter().cloned().collect();
    let collision_prefix = if prefix.is_empty() { "right_" } else { prefix };

    for rh in &right.headers {
        let final_name = if used_names.contains(rh) {
            let base = format!("{collision_prefix}{rh}");
            if !used_names.contains(&base) {
                base
            } else {
                let mut suffix = 2usize;
                loop {
                    let candidate = format!("{base}_{suffix}");
                    if !used_names.contains(&candidate) {
                        break candidate;
                    }
                    suffix += 1;
                }
            }
        } else {
            rh.clone()
        };
        used_names.insert(final_name.clone());
        out_headers.push(final_name);
    }

    let mut right_index: HashMap<&str, Vec<usize>> = HashMap::with_capacity(right.rows.len());
    for (ri, r_row) in right.rows.iter().enumerate() {
        let key = r_row.cells.get(right_key_idx).map(String::as_str).unwrap_or("");
        right_index.entry(key).or_default().push(ri);
    }

    let mut matched_right = vec![false; right.rows.len()];
    let mut out_rows: Vec<DataRow> = Vec::new();
    let mut total_cells = 0usize;

    for l_row in &left.rows {
        let key = l_row.cells.get(left_key_idx).map(String::as_str).unwrap_or("");
        if let Some(matches) = right_index.get(key) {
            for &ri in matches {
                matched_right[ri] = true;
                let r_row = &right.rows[ri];
                total_cells = total_cells.saturating_add(out_width);
                if out_rows.len() >= MAX_ROWS || total_cells > MAX_CELLS {
                    return Err(FfError::invalid(
                        "joined table exceeds safe row or cell limits; filter rows before joining",
                    ));
                }
                out_rows.push(combine_joined_rows(l_row, Some(r_row), left_width, right_width));
            }
        } else if matches!(kind, JoinKind::Left | JoinKind::Full) {
            total_cells = total_cells.saturating_add(out_width);
            if out_rows.len() >= MAX_ROWS || total_cells > MAX_CELLS {
                return Err(FfError::invalid(
                    "joined table exceeds safe row or cell limits; filter rows before joining",
                ));
            }
            out_rows.push(combine_joined_rows(l_row, None, left_width, right_width));
        }
    }

    if kind == JoinKind::Full {
        for (ri, r_row) in right.rows.iter().enumerate() {
            if !matched_right[ri] {
                total_cells = total_cells.saturating_add(out_width);
                if out_rows.len() >= MAX_ROWS || total_cells > MAX_CELLS {
                    return Err(FfError::invalid(
                        "joined table exceeds safe row or cell limits; filter rows before joining",
                    ));
                }
                out_rows.push(right_only_joined_row(r_row, left_width, right_width));
            }
        }
    }

    let columns = infer_columns(&out_headers, &out_rows, &left.date_convention);
    Ok(DataTable {
        source_name: left.source_name.clone(),
        source_kind: left.source_kind,
        sheet_name: left.sheet_name.clone(),
        available_sheets: left.available_sheets.clone(),
        delimiter: left.delimiter,
        encoding: left.encoding.clone(),
        date_convention: left.date_convention.clone(),
        headers: out_headers,
        columns,
        rows: out_rows,
        warnings: left.warnings.clone(),
    })
}

fn combine_joined_rows(l_row: &DataRow, r_row: Option<&DataRow>, left_width: usize, right_width: usize) -> DataRow {
    let out_width = left_width + right_width;
    let mut cells = Vec::with_capacity(out_width);
    for ci in 0..left_width {
        cells.push(l_row.cells.get(ci).cloned().unwrap_or_default());
    }
    match r_row {
        Some(rr) => {
            for ci in 0..right_width {
                cells.push(rr.cells.get(ci).cloned().unwrap_or_default());
            }
        }
        None => cells.resize(out_width, String::new()),
    }

    let mut doubtful = l_row.doubtful.clone();
    if let Some(rr) = r_row {
        for &d in &rr.doubtful {
            doubtful.push(left_width + d);
        }
    }
    doubtful.sort_unstable();
    doubtful.dedup();

    let has_formulas = !l_row.formulas.is_empty() || r_row.is_some_and(|rr| !rr.formulas.is_empty());
    let formulas = if has_formulas {
        let mut f = Vec::with_capacity(out_width);
        for ci in 0..left_width {
            f.push(l_row.formulas.get(ci).cloned().flatten());
        }
        for ci in 0..right_width {
            f.push(r_row.and_then(|rr| rr.formulas.get(ci).cloned().flatten()));
        }
        f
    } else {
        Vec::new()
    };

    DataRow {
        source_row: l_row.source_row,
        cells,
        formulas,
        doubtful,
    }
}

fn right_only_joined_row(r_row: &DataRow, left_width: usize, right_width: usize) -> DataRow {
    let mut cells = Vec::with_capacity(left_width + right_width);
    cells.resize(left_width, String::new());
    for ci in 0..right_width {
        cells.push(r_row.cells.get(ci).cloned().unwrap_or_default());
    }
    let mut doubtful: Vec<usize> = r_row.doubtful.iter().map(|&d| left_width + d).collect();
    doubtful.sort_unstable();
    doubtful.dedup();

    let formulas = if !r_row.formulas.is_empty() {
        let mut f = vec![None; left_width];
        for ci in 0..right_width {
            f.push(r_row.formulas.get(ci).cloned().flatten());
        }
        f
    } else {
        Vec::new()
    };

    DataRow {
        source_row: r_row.source_row,
        cells,
        formulas,
        doubtful,
    }
}

fn apply_append(left: &DataTable, right: &DataTable) -> Result<DataTable> {
    let mut out_headers = left.headers.clone();
    let mut right_to_out = Vec::with_capacity(right.headers.len());
    let mut claimed = vec![false; out_headers.len()];

    for rh in &right.headers {
        let matched = out_headers
            .iter()
            .enumerate()
            .find(|(idx, lh)| *lh == rh && !claimed[*idx])
            .map(|(idx, _)| idx);
        match matched {
            Some(idx) => {
                claimed[idx] = true;
                right_to_out.push(idx);
            }
            None => {
                out_headers.push(rh.clone());
                claimed.push(true);
                right_to_out.push(out_headers.len() - 1);
            }
        }
    }

    let out_width = out_headers.len();
    let total_rows = left.rows.len().saturating_add(right.rows.len());
    check_table_bounds(total_rows, out_width)?;

    let mut out_rows = Vec::with_capacity(total_rows);
    for l_row in &left.rows {
        let mut cells = l_row.cells.clone();
        cells.resize(out_width, String::new());
        let mut formulas = l_row.formulas.clone();
        if !formulas.is_empty() && formulas.len() < out_width {
            formulas.resize(out_width, None);
        }
        out_rows.push(DataRow {
            source_row: l_row.source_row,
            cells,
            formulas,
            doubtful: l_row.doubtful.clone(),
        });
    }

    for r_row in &right.rows {
        let mut cells = vec![String::new(); out_width];
        for (ri, &dst) in right_to_out.iter().enumerate() {
            if let Some(val) = r_row.cells.get(ri) {
                cells[dst] = val.clone();
            }
        }
        let formulas = if !r_row.formulas.is_empty() {
            let mut f = vec![None; out_width];
            for (ri, &dst) in right_to_out.iter().enumerate() {
                if let Some(Some(expr)) = r_row.formulas.get(ri) {
                    f[dst] = Some(expr.clone());
                }
            }
            f
        } else {
            Vec::new()
        };
        let mut doubtful: Vec<usize> = r_row
            .doubtful
            .iter()
            .filter_map(|&ri| right_to_out.get(ri).copied())
            .collect();
        doubtful.sort_unstable();
        doubtful.dedup();
        out_rows.push(DataRow {
            source_row: r_row.source_row,
            cells,
            formulas,
            doubtful,
        });
    }

    let columns = infer_columns(&out_headers, &out_rows, &left.date_convention);
    Ok(DataTable {
        source_name: left.source_name.clone(),
        source_kind: left.source_kind,
        sheet_name: left.sheet_name.clone(),
        available_sheets: left.available_sheets.clone(),
        delimiter: left.delimiter,
        encoding: left.encoding.clone(),
        date_convention: left.date_convention.clone(),
        headers: out_headers,
        columns,
        rows: out_rows,
        warnings: left.warnings.clone(),
    })
}

// ---- Parsing, comparison and metadata helpers ----

#[derive(Debug, Clone, PartialEq, Eq)]
struct ParsedDecimal {
    neg: bool,
    int_part: String,
    frac_part: String,
}

impl ParsedDecimal {
    fn parse(input: &str) -> Option<Self> {
        let s = input.trim();
        if s.is_empty() {
            return None;
        }
        let (neg, rest) = if let Some(r) = s.strip_prefix('-') {
            (true, r)
        } else if let Some(r) = s.strip_prefix('+') {
            (false, r)
        } else {
            (false, s)
        };
        if rest.is_empty() {
            return None;
        }
        if rest.contains(',') {
            // A comma is a thousands mark only in a sound grouping, and a single comma
            // without a dot decimal (`13,734`) is left unread because it could be two values.
            let (whole, frac) = match rest.split_once('.') {
                Some((w, f)) => (w, Some(f)),
                None => (rest, None),
            };
            if !whole.contains(',') || frac.is_some_and(|f| f.contains(',')) {
                return None;
            }
            let mut groups = whole.split(',');
            let first = groups.next()?;
            let others: Vec<&str> = groups.collect();
            if others.is_empty()
                || !(1..=3).contains(&first.len())
                || first.starts_with('0')
                || !first.bytes().all(|b| b.is_ascii_digit())
                || !others
                    .iter()
                    .all(|g| g.len() == 3 && g.bytes().all(|b| b.is_ascii_digit()))
                || !frac.is_none_or(|f| f.bytes().all(|b| b.is_ascii_digit()))
            {
                return None;
            }
            if frac.is_none() && others.len() < 2 {
                return None;
            }
            let mut cleaned = whole.replace(',', "");
            if let Some(frac) = frac {
                cleaned.push('.');
                cleaned.push_str(frac);
            }
            return Self::parse_plain(neg, &cleaned);
        }
        Self::parse_plain(neg, rest)
    }

    fn parse_plain(neg: bool, rest: &str) -> Option<Self> {
        let (whole, frac) = match rest.split_once('.') {
            Some((w, f)) => (w, f),
            None => (rest, ""),
        };
        if (whole.is_empty() && frac.is_empty())
            || !whole.bytes().all(|b| b.is_ascii_digit())
            || !frac.bytes().all(|b| b.is_ascii_digit())
        {
            return None;
        }
        let int_trimmed = whole.trim_start_matches('0');
        let int_part = if int_trimmed.is_empty() {
            "0".to_owned()
        } else {
            int_trimmed.to_owned()
        };
        let frac_part = frac.trim_end_matches('0').to_owned();
        let is_zero = int_part == "0" && frac_part.is_empty();
        Some(Self {
            neg: neg && !is_zero,
            int_part,
            frac_part,
        })
    }
}

impl Ord for ParsedDecimal {
    fn cmp(&self, other: &Self) -> Ordering {
        if self.neg != other.neg {
            return other.neg.cmp(&self.neg);
        }
        let mag = self
            .int_part
            .len()
            .cmp(&other.int_part.len())
            .then_with(|| self.int_part.cmp(&other.int_part))
            .then_with(|| self.frac_part.cmp(&other.frac_part));
        if self.neg {
            mag.reverse()
        } else {
            mag
        }
    }
}

impl PartialOrd for ParsedDecimal {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

fn normalize_phone_value(trimmed: &str, cc_digits: &str) -> Option<String> {
    if trimmed.chars().any(char::is_alphabetic) {
        return None;
    }
    let has_plus = trimmed.starts_with('+');
    let digits: String = trimmed.chars().filter(char::is_ascii_digit).collect();
    if digits.is_empty() {
        return None;
    }
    if has_plus {
        return Some(format!("+{digits}"));
    }
    if let Some(rest) = digits.strip_prefix("00") {
        if !rest.is_empty() {
            return Some(format!("+{rest}"));
        }
    }
    if !cc_digits.is_empty() {
        let local = digits.strip_prefix('0').unwrap_or(&digits);
        return Some(format!("+{cc_digits}{local}"));
    }
    Some(digits)
}

fn find_column_index(headers: &[String], name: &str) -> Option<usize> {
    headers.iter().position(|h| h == name)
}

fn require_column(headers: &[String], name: &str) -> Result<usize> {
    find_column_index(headers, name).ok_or_else(|| FfError::invalid(format!("column \"{name}\" was not found")))
}

fn resolve_key_columns(table: &DataTable, columns: &[String]) -> Result<Vec<usize>> {
    if columns.is_empty() {
        return Ok((0..table.headers.len()).collect());
    }
    let mut indices = Vec::with_capacity(columns.len());
    for col in columns {
        indices.push(require_column(&table.headers, col)?);
    }
    Ok(indices)
}

fn extract_row_key(row: &DataRow, col_indices: &[usize]) -> Vec<String> {
    col_indices
        .iter()
        .map(|&ci| row.cells.get(ci).cloned().unwrap_or_default())
        .collect()
}

fn check_table_bounds(rows: usize, cols: usize) -> Result<()> {
    if cols > MAX_COLUMNS {
        return Err(FfError::invalid("resulting table has too many columns"));
    }
    if rows > MAX_ROWS {
        return Err(FfError::invalid("resulting table has too many rows"));
    }
    if rows.saturating_mul(cols) > MAX_CELLS {
        return Err(FfError::invalid("resulting table exceeds the safe cell limit"));
    }
    Ok(())
}

fn summarize_row(row: &DataRow) -> String {
    row.cells
        .iter()
        .take(4)
        .map(String::as_str)
        .collect::<Vec<_>>()
        .join(", ")
}

fn first_changed_pair(before: &[String], after: &[String]) -> (String, String) {
    for (a, b) in before.iter().zip(after.iter()) {
        if a != b {
            return (a.clone(), b.clone());
        }
    }
    (String::new(), String::new())
}

/// Infers column metadata while keeping leading-zero codes and long digit IDs as `Text`.
pub(crate) fn infer_columns(headers: &[String], rows: &[DataRow], date_convention: &str) -> Vec<DataColumnMeta> {
    headers
        .iter()
        .enumerate()
        .map(|(idx, name)| {
            let mut empty_count = 0usize;
            let mut has_leading_zeros = false;
            let mut has_long_digits = false;
            let mut non_empty = 0usize;
            let mut all_bool = true;
            let mut all_int = true;
            let mut all_decimal = true;
            let mut all_date = true;

            for row in rows {
                let raw = row.cells.get(idx).map(String::as_str).unwrap_or("");
                let trimmed = raw.trim();
                if trimmed.is_empty() {
                    empty_count += 1;
                    continue;
                }
                non_empty += 1;

                if is_leading_zero_code(trimmed) {
                    has_leading_zeros = true;
                }
                if is_long_digit_string(trimmed) {
                    has_long_digits = true;
                }
                if all_bool && !matches!(trimmed.to_ascii_lowercase().as_str(), "true" | "false") {
                    all_bool = false;
                }
                let is_int = is_plain_integer(trimmed);
                if all_int && !is_int {
                    all_int = false;
                }
                if all_decimal && !is_int && !is_plain_decimal(trimmed) {
                    all_decimal = false;
                }
                if all_date && parse_date(trimmed, date_convention).is_none() {
                    all_date = false;
                }
            }

            let inferred = if non_empty == 0 {
                DataCellType::Empty
            } else if all_bool {
                DataCellType::Boolean
            } else if all_date {
                DataCellType::Date
            } else if has_leading_zeros || has_long_digits {
                DataCellType::Text
            } else if all_int {
                DataCellType::Number
            } else if all_decimal {
                DataCellType::Decimal
            } else {
                DataCellType::Text
            };

            DataColumnMeta {
                index: idx,
                name: name.clone(),
                inferred,
                empty_count,
                has_leading_zeros,
                has_long_digits,
            }
        })
        .collect()
}

fn is_leading_zero_code(s: &str) -> bool {
    s.len() >= 2 && s.starts_with('0') && s.bytes().all(|b| b.is_ascii_digit())
}

fn is_long_digit_string(s: &str) -> bool {
    let digits = s.strip_prefix('-').unwrap_or(s);
    digits.len() >= 15 && digits.bytes().all(|b| b.is_ascii_digit())
}

fn is_plain_integer(s: &str) -> bool {
    let digits = s.strip_prefix(['-', '+']).unwrap_or(s);
    !digits.is_empty() && digits.bytes().all(|b| b.is_ascii_digit())
}

fn is_plain_decimal(s: &str) -> bool {
    let unsigned = s.strip_prefix(['-', '+']).unwrap_or(s);
    let Some((whole, frac)) = unsigned.split_once('.') else {
        return false;
    };
    (!whole.is_empty() || !frac.is_empty())
        && whole.bytes().all(|b| b.is_ascii_digit())
        && frac.bytes().all(|b| b.is_ascii_digit())
}

#[cfg(test)]
mod tests {
    use super::*;
    use ff_core::DataSourceKind;

    fn make_table(name: &str, headers: &[&str], rows: &[&[&str]]) -> DataTable {
        let headers: Vec<String> = headers.iter().map(|h| (*h).to_owned()).collect();
        let data_rows: Vec<DataRow> = rows
            .iter()
            .enumerate()
            .map(|(idx, r)| DataRow {
                source_row: idx + 2,
                cells: r.iter().map(|c| (*c).to_owned()).collect(),
                formulas: Vec::new(),
                doubtful: Vec::new(),
            })
            .collect();
        let columns = infer_columns(&headers, &data_rows, "ymd");
        DataTable {
            source_name: name.to_owned(),
            source_kind: DataSourceKind::Csv,
            sheet_name: None,
            available_sheets: Vec::new(),
            delimiter: Some(','),
            encoding: "utf-8".to_owned(),
            date_convention: "ymd".to_owned(),
            headers,
            columns,
            rows: data_rows,
            warnings: Vec::new(),
        }
    }

    #[test]
    fn undoing_a_join_restores_exact_original_headers_rows_and_order() {
        let left = make_table(
            "orders.csv",
            &["id", "customer", "amount"],
            &[
                &["102", "Bina", "40.00"],
                &["101", "Asha", "12.50"],
                &["103", "Ciro", "99.95"],
            ],
        );
        let right = make_table(
            "payments.csv",
            &["id", "status", "amount"],
            &[&["101", "paid", "12.50"], &["104", "refunded", "5.00"]],
        );
        let original = left.clone();

        let mut history = TransformHistory::new(left);
        let joined = history
            .apply_step(
                TransformStep::Join {
                    left_key: "id".into(),
                    right_key: "id".into(),
                    kind: JoinKind::Full,
                    prefix: "pay_".into(),
                },
                Some(&right),
            )
            .unwrap();

        assert_eq!(
            joined.headers,
            vec!["id", "customer", "amount", "pay_id", "status", "pay_amount"]
        );
        assert_eq!(joined.rows.len(), 4);
        assert_eq!(joined.rows[3].cells, vec!["", "", "", "104", "refunded", "5.00"]);

        let undone = history.undo();
        assert!(undone.is_some());
        assert!(!history.can_undo());
        assert_eq!(history.current().headers, original.headers);
        assert_eq!(history.current().rows, original.rows);
        assert_eq!(history.current(), &original);
    }

    #[test]
    fn stable_sort_supports_numeric_descending_and_preserves_ties() {
        let table = make_table(
            "scores.csv",
            &["name", "score"],
            &[
                &["first_10", "10"],
                &["two", "2"],
                &["second_10", "10.00"],
                &["negative", "-3.5"],
                &["blank", ""],
            ],
        );

        let asc = apply_transform(
            &table,
            &TransformStep::Sort {
                column: "score".into(),
                descending: false,
                numeric: true,
            },
            None,
        )
        .unwrap();
        let names_asc: Vec<&str> = asc.rows.iter().map(|r| r.cells[0].as_str()).collect();
        assert_eq!(names_asc, vec!["negative", "two", "first_10", "second_10", "blank"]);

        let desc = apply_transform(
            &table,
            &TransformStep::Sort {
                column: "score".into(),
                descending: true,
                numeric: true,
            },
            None,
        )
        .unwrap();
        let names_desc: Vec<&str> = desc.rows.iter().map(|r| r.cells[0].as_str()).collect();
        assert_eq!(names_desc, vec!["first_10", "second_10", "two", "negative", "blank"]);
    }

    #[test]
    fn multi_filter_evaluates_all_ops_with_match_all_and_match_any() {
        let table = make_table(
            "items.csv",
            &["code", "label", "qty", "note"],
            &[
                &["INV-01", "Alpha Pro", "15", "urgent"],
                &["INV-02", "Beta", "5", ""],
                &["QUO-03", "Alpha Lite", "25", "review"],
                &["INV-04", "Gamma Pro", "8", "ok"],
            ],
        );

        let all_match = apply_transform(
            &table,
            &TransformStep::Filter {
                conditions: vec![
                    FilterCondition {
                        column: "code".into(),
                        op: FilterOp::StartsWith,
                        value: "INV-".into(),
                    },
                    FilterCondition {
                        column: "label".into(),
                        op: FilterOp::EndsWith,
                        value: "Pro".into(),
                    },
                    FilterCondition {
                        column: "qty".into(),
                        op: FilterOp::GreaterThan,
                        value: "10".into(),
                    },
                    FilterCondition {
                        column: "note".into(),
                        op: FilterOp::NotEmpty,
                        value: String::new(),
                    },
                ],
                match_all: true,
            },
            None,
        )
        .unwrap();
        assert_eq!(all_match.rows.len(), 1);
        assert_eq!(all_match.rows[0].cells[0], "INV-01");

        let any_match = apply_transform(
            &table,
            &TransformStep::Filter {
                conditions: vec![
                    FilterCondition {
                        column: "note".into(),
                        op: FilterOp::Empty,
                        value: String::new(),
                    },
                    FilterCondition {
                        column: "label".into(),
                        op: FilterOp::Contains,
                        value: "Lite".into(),
                    },
                    FilterCondition {
                        column: "qty".into(),
                        op: FilterOp::LessThan,
                        value: "6".into(),
                    },
                ],
                match_all: false,
            },
            None,
        )
        .unwrap();
        let codes: Vec<&str> = any_match.rows.iter().map(|r| r.cells[0].as_str()).collect();
        assert_eq!(codes, vec!["INV-02", "QUO-03"]);

        let eq_neq = apply_transform(
            &table,
            &TransformStep::Filter {
                conditions: vec![
                    FilterCondition {
                        column: "code".into(),
                        op: FilterOp::NotEquals,
                        value: "INV-01".into(),
                    },
                    FilterCondition {
                        column: "qty".into(),
                        op: FilterOp::Equals,
                        value: "8".into(),
                    },
                ],
                match_all: true,
            },
            None,
        )
        .unwrap();
        assert_eq!(eq_neq.rows.len(), 1);
        assert_eq!(eq_neq.rows[0].cells[0], "INV-04");
    }

    #[test]
    fn duplicate_groups_and_removal_honor_keep_first_and_keep_last() {
        let table = make_table(
            "dups.csv",
            &["email", "version"],
            &[
                &["a@example.test", "1"],
                &["b@example.test", "1"],
                &["a@example.test", "2"],
                &["c@example.test", "1"],
                &["a@example.test", "3"],
            ],
        );

        let groups = find_duplicate_groups(&table, &["email".into()]).unwrap();
        assert_eq!(groups, vec![vec![0, 2, 4]]);

        let keep_first = apply_transform(
            &table,
            &TransformStep::RemoveDuplicates {
                columns: vec!["email".into()],
                keep_last: false,
            },
            None,
        )
        .unwrap();
        assert_eq!(
            keep_first
                .rows
                .iter()
                .map(|r| (r.cells[0].as_str(), r.cells[1].as_str()))
                .collect::<Vec<_>>(),
            vec![
                ("a@example.test", "1"),
                ("b@example.test", "1"),
                ("c@example.test", "1")
            ]
        );

        let keep_last = apply_transform(
            &table,
            &TransformStep::RemoveDuplicates {
                columns: vec!["email".into()],
                keep_last: true,
            },
            None,
        )
        .unwrap();
        assert_eq!(
            keep_last
                .rows
                .iter()
                .map(|r| (r.cells[0].as_str(), r.cells[1].as_str()))
                .collect::<Vec<_>>(),
            vec![
                ("b@example.test", "1"),
                ("c@example.test", "1"),
                ("a@example.test", "3")
            ]
        );
    }

    #[test]
    fn split_and_merge_columns_preserve_data_cleanly() {
        let table = make_table(
            "people.csv",
            &["full_name", "city"],
            &[&["Ada Byron Lovelace", "London"], &["Grace", "New York"]],
        );

        let split = apply_transform(
            &table,
            &TransformStep::SplitColumn {
                column: "full_name".into(),
                delimiter: " ".into(),
                into: vec!["first".into(), "rest".into()],
            },
            None,
        )
        .unwrap();
        assert_eq!(split.headers, vec!["full_name", "city", "first", "rest"]);
        assert_eq!(split.rows[0].cells[2], "Ada");
        assert_eq!(split.rows[0].cells[3], "Byron Lovelace");
        assert_eq!(split.rows[1].cells[2], "Grace");
        assert_eq!(split.rows[1].cells[3], "");

        let merged = apply_transform(
            &split,
            &TransformStep::MergeColumns {
                columns: vec!["first".into(), "city".into()],
                separator: " - ".into(),
                into: "badge".into(),
            },
            None,
        )
        .unwrap();
        assert_eq!(merged.headers.last().map(String::as_str), Some("badge"));
        assert_eq!(merged.rows[0].cells[4], "Ada - London");
        assert_eq!(merged.rows[1].cells[4], "Grace - New York");
    }

    #[test]
    fn find_replace_supports_literal_case_insensitive_and_bounded_regex() {
        let table = make_table(
            "notes.csv",
            &["ref", "note"],
            &[
                &["INV-001", "Order inv-001 paid"],
                &["INV-002", "Order INV-002 pending"],
            ],
        );

        let regex_res = apply_transform(
            &table,
            &TransformStep::FindReplace {
                column: Some("note".into()),
                find: r"inv-(\d+)".into(),
                replace: "REF#$1".into(),
                case_sensitive: false,
                regex: true,
            },
            None,
        )
        .unwrap();
        assert_eq!(regex_res.rows[0].cells[0], "INV-001");
        assert_eq!(regex_res.rows[0].cells[1], "Order REF#001 paid");
        assert_eq!(regex_res.rows[1].cells[1], "Order REF#002 pending");

        let all_cols = apply_transform(
            &table,
            &TransformStep::FindReplace {
                column: None,
                find: "inv".into(),
                replace: "$0_DOC".into(),
                case_sensitive: false,
                regex: false,
            },
            None,
        )
        .unwrap();
        assert_eq!(all_cols.rows[0].cells[0], "$0_DOC-001");
        assert_eq!(all_cols.rows[0].cells[1], "Order $0_DOC-001 paid");

        let invalid_regex = apply_transform(
            &table,
            &TransformStep::FindReplace {
                column: None,
                find: "[unclosed".into(),
                replace: "x".into(),
                case_sensitive: true,
                regex: true,
            },
            None,
        );
        assert!(invalid_regex.is_err());
    }

    #[test]
    fn normalize_date_converts_conventions_and_flags_unparseable_cells() {
        let table = make_table(
            "dates.csv",
            &["id", "when"],
            &[
                &["1", "14/03/2025"],
                &["2", "2025-04-01T12:00:00Z"],
                &["3", "31/02/2025"],
                &["4", "not-a-date"],
                &["5", ""],
            ],
        );

        let out = apply_transform(
            &table,
            &TransformStep::NormalizeDate {
                column: "when".into(),
                input_convention: "dmy".into(),
            },
            None,
        )
        .unwrap();

        assert_eq!(out.rows[0].cells[1], "2025-03-14");
        assert!(out.rows[0].doubtful.is_empty());
        assert_eq!(out.rows[1].cells[1], "2025-04-01");
        assert!(out.rows[1].doubtful.is_empty());
        assert_eq!(out.rows[2].cells[1], "31/02/2025");
        assert_eq!(out.rows[2].doubtful, vec![1]);
        assert_eq!(out.rows[3].cells[1], "not-a-date");
        assert_eq!(out.rows[3].doubtful, vec![1]);
        assert_eq!(out.rows[4].cells[1], "");
        assert!(out.rows[4].doubtful.is_empty());
        assert!(out.warnings.iter().any(|w| w.code == "date_normalize_unparseable"));
    }

    #[test]
    fn normalize_date_respects_day_first_cells_and_updates_table_metadata() {
        let mut table = make_table(
            "dates.csv",
            &["id", "when"],
            &[&["1", "25/04/2026"], &["2", "03/04/2026"]],
        );
        table.date_convention = "dmy".into();
        let out = apply_transform(
            &table,
            &TransformStep::NormalizeDate {
                column: "when".into(),
                input_convention: "dmy".into(),
            },
            None,
        )
        .unwrap();
        assert_eq!(out.rows[0].cells[1], "2026-04-25");
        assert_eq!(out.rows[1].cells[1], "2026-04-03");
        assert!(out.rows.iter().all(|r| r.doubtful.is_empty()));
        assert_eq!(out.date_convention, "ymd");
        assert_eq!(out.columns[1].inferred, DataCellType::Date);
        assert!(out.warnings.is_empty());
    }

    #[test]
    fn normalize_date_does_not_guess_ambiguous_or_strict_invalid_dates() {
        let table = make_table(
            "dates.csv",
            &["id", "when"],
            &[&["1", "03/04/2026"], &["2", "25/04/2026"], &["3", "31/02/2026"]],
        );

        let auto = apply_transform(
            &table,
            &TransformStep::NormalizeDate {
                column: "when".into(),
                input_convention: "auto".into(),
            },
            None,
        )
        .unwrap();
        assert_eq!(auto.rows[0].cells[1], "03/04/2026");
        assert_eq!(auto.rows[0].doubtful, vec![1]);
        assert_eq!(auto.rows[1].cells[1], "2026-04-25");
        assert!(auto.rows[1].doubtful.is_empty());
        assert_eq!(auto.rows[2].cells[1], "31/02/2026");
        assert_eq!(auto.rows[2].doubtful, vec![1]);
        let auto_note = auto
            .warnings
            .iter()
            .find(|w| w.code == "date_normalize_unparseable")
            .unwrap();
        assert!(auto_note.detail.starts_with("2 cell(s)"), "{}", auto_note.detail);

        let strict = apply_transform(
            &table,
            &TransformStep::NormalizeDate {
                column: "when".into(),
                input_convention: "ymd".into(),
            },
            None,
        )
        .unwrap();
        assert_eq!(strict.rows[0].cells[1], "03/04/2026");
        assert_eq!(strict.rows[1].cells[1], "25/04/2026");
        assert_eq!(strict.rows[2].cells[1], "31/02/2026");
        assert!(strict.rows.iter().all(|r| r.doubtful == vec![1]));
        let strict_note = strict
            .warnings
            .iter()
            .find(|w| w.code == "date_normalize_unparseable")
            .unwrap();
        assert!(strict_note.detail.starts_with("3 cell(s)"), "{}", strict_note.detail);
    }

    #[test]
    fn normalize_phone_strips_formatting_and_applies_country_code() {
        let table = make_table(
            "contacts.csv",
            &["name", "phone"],
            &[
                &["A", "(07700) 900-123"],
                &["B", "+1 (415) 555-0199"],
                &["C", "0049 30 123456"],
                &["D", "call-desk"],
            ],
        );

        let out = apply_transform(
            &table,
            &TransformStep::NormalizePhone {
                column: "phone".into(),
                default_country_code: "+44".into(),
            },
            None,
        )
        .unwrap();

        assert_eq!(out.rows[0].cells[1], "+447700900123");
        assert_eq!(out.rows[1].cells[1], "+14155550199");
        assert_eq!(out.rows[2].cells[1], "+4930123456");
        assert_eq!(out.rows[3].cells[1], "call-desk");
        assert_eq!(out.rows[3].doubtful, vec![1]);
        assert!(out.warnings.iter().any(|w| w.code == "phone_normalize_invalid"));
    }

    #[test]
    fn join_variants_and_append_align_columns_and_preserve_source_rows() {
        let left = make_table("left.csv", &["id", "val"], &[&["1", "L1"], &["2", "L2"]]);
        let right = make_table(
            "right.csv",
            &["id", "val", "extra"],
            &[&["2", "R2", "X"], &["3", "R3", "Y"]],
        );

        let inner = apply_transform(
            &left,
            &TransformStep::Join {
                left_key: "id".into(),
                right_key: "id".into(),
                kind: JoinKind::Inner,
                prefix: "r_".into(),
            },
            Some(&right),
        )
        .unwrap();
        assert_eq!(inner.headers, vec!["id", "val", "r_id", "r_val", "extra"]);
        assert_eq!(inner.rows.len(), 1);
        assert_eq!(inner.rows[0].cells, vec!["2", "L2", "2", "R2", "X"]);

        let left_join = apply_transform(
            &left,
            &TransformStep::Join {
                left_key: "id".into(),
                right_key: "id".into(),
                kind: JoinKind::Left,
                prefix: "r_".into(),
            },
            Some(&right),
        )
        .unwrap();
        assert_eq!(left_join.rows.len(), 2);
        assert_eq!(left_join.rows[0].cells, vec!["1", "L1", "", "", ""]);

        let appended = apply_transform(&left, &TransformStep::Append, Some(&right)).unwrap();
        assert_eq!(appended.headers, vec!["id", "val", "extra"]);
        assert_eq!(appended.rows.len(), 4);
        assert_eq!(appended.rows[0].cells, vec!["1", "L1", ""]);
        assert_eq!(appended.rows[0].source_row, 2);
        assert_eq!(appended.rows[2].cells, vec!["2", "R2", "X"]);
        assert_eq!(appended.rows[2].source_row, 2);
        assert_eq!(appended.rows[3].cells, vec!["3", "R3", "Y"]);
        assert_eq!(appended.rows[3].source_row, 3);
    }

    #[test]
    fn preview_step_reports_affected_rows_and_samples() {
        let table = make_table("p.csv", &["k", "v"], &[&["a", "1"], &["b", "2"], &["a", "3"]]);
        let preview = preview_step(
            &table,
            &TransformStep::RemoveDuplicates {
                columns: vec!["k".into()],
                keep_last: false,
            },
            None,
        )
        .unwrap();
        assert_eq!(preview.step_name, "Remove duplicates");
        assert_eq!(preview.rows_before, 3);
        assert_eq!(preview.rows_after, 2);
        assert_eq!(preview.affected_rows, 1);
        assert_eq!(preview.sample_changes.len(), 1);
        assert_eq!(preview.sample_changes[0].0, 4);
    }

    #[test]
    fn page_rows_slices_fifty_thousand_row_table_safely() {
        let headers = vec!["id".to_owned(), "value".to_owned()];
        let rows: Vec<DataRow> = (0..50_000)
            .map(|i| DataRow {
                source_row: i + 2,
                cells: vec![format!("{i:06}"), format!("{}", i * 3)],
                formulas: Vec::new(),
                doubtful: Vec::new(),
            })
            .collect();
        let table = DataTable {
            source_name: "big.csv".to_owned(),
            source_kind: DataSourceKind::Csv,
            sheet_name: None,
            available_sheets: Vec::new(),
            delimiter: Some(','),
            encoding: "utf-8".to_owned(),
            date_convention: "ymd".to_owned(),
            columns: Vec::new(),
            headers,
            rows,
            warnings: Vec::new(),
        };

        let (first_page, total) = page_rows(&table, 0, 100);
        assert_eq!(total, 50_000);
        assert_eq!(first_page.len(), 100);
        assert_eq!(first_page[0].cells[0], "000000");
        assert_eq!(first_page[99].cells[0], "000099");

        let (tail_page, total_tail) = page_rows(&table, 49_950, 100);
        assert_eq!(total_tail, 50_000);
        assert_eq!(tail_page.len(), 50);
        assert_eq!(tail_page[0].cells[0], "049950");
        assert_eq!(tail_page[49].cells[0], "049999");

        let (past_end, total_end) = page_rows(&table, 100_000, 100);
        assert_eq!(total_end, 50_000);
        assert!(past_end.is_empty());

        let (overflow, _) = page_rows(&table, 49_999, usize::MAX);
        assert_eq!(overflow.len(), 1);
        assert_eq!(overflow[0].source_row, 50_001);
    }

    #[test]
    fn numeric_sort_and_filter_interpret_unambiguous_thousands_and_never_guess_ambiguous_commas() {
        let table = make_table(
            "amounts.csv",
            &["name", "amount"],
            &[
                &["thousands", "1,234.50"],
                &["hundreds", "999.99"],
                &["two_thousand", "2,000.00"],
                &["small", "13.734"],
                &["ambiguous", "13,734"],
            ],
        );
        let sorted = apply_transform(
            &table,
            &TransformStep::Sort {
                column: "amount".into(),
                descending: false,
                numeric: true,
            },
            None,
        )
        .unwrap();
        let names: Vec<&str> = sorted.rows.iter().map(|r| r.cells[0].as_str()).collect();
        // 13,734 could mean 13734 or 13.734, so it is not placed as a number.
        assert_eq!(
            names,
            vec!["small", "hundreds", "thousands", "two_thousand", "ambiguous"]
        );

        let filtered = apply_transform(
            &table,
            &TransformStep::Filter {
                conditions: vec![FilterCondition {
                    column: "amount".into(),
                    op: FilterOp::GreaterThan,
                    value: "1,000.00".into(),
                }],
                match_all: true,
            },
            None,
        )
        .unwrap();
        let filtered_names: Vec<&str> = filtered.rows.iter().map(|r| r.cells[0].as_str()).collect();
        assert!(filtered_names.contains(&"thousands"));
        assert!(filtered_names.contains(&"two_thousand"));
        assert!(!filtered_names.contains(&"hundreds"));
        assert!(!filtered_names.contains(&"small"));

        let above = apply_transform(
            &table,
            &TransformStep::Filter {
                conditions: vec![FilterCondition {
                    column: "amount".into(),
                    op: FilterOp::GreaterThan,
                    value: "13.5".into(),
                }],
                match_all: true,
            },
            None,
        )
        .unwrap();
        let above_names: Vec<&str> = above.rows.iter().map(|r| r.cells[0].as_str()).collect();
        assert!(above_names.contains(&"small"));
        assert!(!above_names.contains(&"ambiguous"));
    }

    #[test]
    fn numeric_operations_preserve_large_precise_decimals() {
        let table = make_table(
            "large.csv",
            &["name", "amount"],
            &[
                &["large", "12345678901234567890.123456"],
                &["slightly_less", "12345678901234567890.123455"],
                &["identifier", "9007199254740993"],
            ],
        );
        let sorted = apply_transform(
            &table,
            &TransformStep::Sort {
                column: "amount".into(),
                descending: false,
                numeric: true,
            },
            None,
        )
        .unwrap();
        let names: Vec<&str> = sorted.rows.iter().map(|r| r.cells[0].as_str()).collect();
        assert_eq!(names, vec!["identifier", "slightly_less", "large"]);

        let filtered = apply_transform(
            &table,
            &TransformStep::Filter {
                conditions: vec![FilterCondition {
                    column: "amount".into(),
                    op: FilterOp::GreaterThan,
                    value: "12345678901234567890.123455".into(),
                }],
                match_all: true,
            },
            None,
        )
        .unwrap();
        let names: Vec<&str> = filtered.rows.iter().map(|r| r.cells[0].as_str()).collect();
        assert_eq!(names, vec!["large"]);
    }
}
