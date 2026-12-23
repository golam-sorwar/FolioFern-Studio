//! Exact fixed-point reconciliation engine and manual resolution workflow for Data Studio.
use ff_core::{
    ColumnMapping, CurrencyTotal, DataRow, DataTable, DecisionAction, FfError, FieldDiff, ManualDecision, MatchStatus,
    ReconcileEntry, ReconcileOptions, ReconcileReport, ReconcileSummary, Result, RowLocation, Warning,
};
use std::collections::{BTreeMap, HashMap};
use std::fmt;

const DECIMAL_SCALE: i128 = 1_000_000;
const DECIMAL_PLACES: usize = 6;

/// Exact fixed-point decimal scaled by `10^6` (up to 6 fractional digits, no float drift).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Default)]
pub struct Decimal(pub i128);

impl Decimal {
    pub const ZERO: Self = Self(0);

    /// Parses a strict decimal string (optional sign, digits, optional `.` and up to 6 fractional digits).
    pub fn parse(input: &str) -> Option<Self> {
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
        let (whole_str, frac_str) = match rest.split_once('.') {
            Some((w, f)) => (w, f),
            None => (rest, ""),
        };
        if whole_str.is_empty() && frac_str.is_empty() {
            return None;
        }
        if !whole_str.bytes().all(|b| b.is_ascii_digit()) || !frac_str.bytes().all(|b| b.is_ascii_digit()) {
            return None;
        }

        let mut whole: i128 = 0;
        for b in whole_str.bytes() {
            whole = whole.checked_mul(10)?.checked_add(i128::from(b - b'0'))?;
        }
        let mut frac: i128 = 0;
        for (i, b) in frac_str.bytes().enumerate() {
            let d = b - b'0';
            if i < DECIMAL_PLACES {
                frac = frac * 10 + i128::from(d);
            } else if d != 0 {
                // Reject non-zero digits beyond 10^-6 rather than silently truncating precision.
                return None;
            }
        }
        let missing = DECIMAL_PLACES.saturating_sub(frac_str.len());
        for _ in 0..missing {
            frac *= 10;
        }

        let scaled = whole.checked_mul(DECIMAL_SCALE)?.checked_add(frac)?;
        let signed = if neg { scaled.checked_neg()? } else { scaled };
        Some(Self(signed))
    }

    pub fn checked_add(self, rhs: Self) -> Option<Self> {
        self.0.checked_add(rhs.0).map(Self)
    }

    pub fn checked_sub(self, rhs: Self) -> Option<Self> {
        self.0.checked_sub(rhs.0).map(Self)
    }

    pub fn abs_diff(self, rhs: Self) -> Option<Self> {
        let hi = self.0.max(rhs.0);
        let lo = self.0.min(rhs.0);
        hi.checked_sub(lo).map(Self)
    }

    /// Formats with at least `min_frac` decimal places (up to 6, trimming trailing zeros beyond `min_frac`).
    pub fn format_fixed(self, min_frac: usize) -> String {
        let sign = if self.0 < 0 { "-" } else { "" };
        let abs = self.0.unsigned_abs();
        let scale = DECIMAL_SCALE as u128;
        let whole = abs / scale;
        let frac = abs % scale;
        let frac_full = format!("{frac:06}");
        let min_len = min_frac.min(DECIMAL_PLACES);
        let mut end = DECIMAL_PLACES;
        while end > min_len && frac_full.as_bytes()[end - 1] == b'0' {
            end -= 1;
        }
        if end == 0 {
            format!("{sign}{whole}")
        } else {
            format!("{sign}{whole}.{}", &frac_full[..end])
        }
    }
}

impl fmt::Display for Decimal {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.format_fixed(2))
    }
}

/// Reconciles two imported tables according to explicit column mappings and normalization rules.
pub fn reconcile(left: &DataTable, right: &DataTable, options: &ReconcileOptions) -> Result<ReconcileReport> {
    if options.mappings.is_empty() {
        return Err(FfError::invalid("at least one column mapping is required"));
    }
    if !options.mappings.iter().any(|m| m.is_key) {
        return Err(FfError::invalid("at least one key column mapping is required"));
    }

    let left_idx = header_index_map(&left.headers);
    let right_idx = header_index_map(&right.headers);

    let mut mapped_cols: Vec<(&ColumnMapping, usize, usize)> = Vec::with_capacity(options.mappings.len());
    for m in &options.mappings {
        let &li = left_idx
            .get(m.left.as_str())
            .ok_or_else(|| FfError::invalid(format!("left table is missing required column \"{}\"", m.left)))?;
        let &ri = right_idx
            .get(m.right.as_str())
            .ok_or_else(|| FfError::invalid(format!("right table is missing required column \"{}\"", m.right)))?;
        mapped_cols.push((m, li, ri));
    }

    let amount_tolerance = match options.amount_tolerance.as_deref() {
        Some(raw) if !raw.trim().is_empty() => {
            let parsed = Decimal::parse(raw)
                .filter(|d| d.0 >= 0)
                .ok_or_else(|| FfError::invalid(format!("invalid amount tolerance \"{raw}\"")))?;
            Some(parsed)
        }
        _ => None,
    };

    let key_mappings: Vec<(&ColumnMapping, usize, usize)> =
        mapped_cols.iter().copied().filter(|(m, _, _)| m.is_key).collect();
    let value_mappings: Vec<(&ColumnMapping, usize, usize)> =
        mapped_cols.iter().copied().filter(|(m, _, _)| !m.is_key).collect();
    let amount_col = mapped_cols.iter().copied().find(|(m, _, _)| m.is_amount);
    let currency_col = mapped_cols.iter().copied().find(|(m, _, _)| m.is_currency);

    let mut entries: Vec<ReconcileEntry> = Vec::new();
    let mut key_order: Vec<Vec<String>> = Vec::new();
    let mut groups: HashMap<Vec<String>, (Vec<usize>, Vec<usize>)> = HashMap::new();
    let mut warnings: Vec<Warning> = Vec::new();

    // Classify left rows: blank keys become Invalid immediately and are never paired.
    for (row_index, row) in left.rows.iter().enumerate() {
        let (norm_keys, raw_keys, missing) = extract_keys(row, &key_mappings, true, options);
        if missing {
            let vals = row_to_map(&left.headers, row);
            let currency = extract_row_currency(&vals, currency_col.map(|(m, _, _)| m.left.as_str()), options);
            let left_amount = amount_col
                .and_then(|(_, li, _)| row.cells.get(li))
                .and_then(|s| Decimal::parse(s))
                .map(|d| d.format_fixed(2));
            entries.push(ReconcileEntry {
                id: String::new(),
                status: MatchStatus::Invalid,
                key_values: raw_keys,
                left_rows: vec![row_location("left", row_index, row, &left.sheet_name)],
                right_rows: Vec::new(),
                left_values: vec![vals],
                right_values: Vec::new(),
                diffs: Vec::new(),
                reason: "Missing key value".into(),
                currency,
                left_amount,
                right_amount: None,
                decision: None,
            });
            continue;
        }
        let slot = groups.entry(norm_keys.clone()).or_insert_with(|| {
            key_order.push(norm_keys);
            (Vec::new(), Vec::new())
        });
        slot.0.push(row_index);
    }

    // Classify right rows: blank keys become Invalid immediately and are never paired.
    for (row_index, row) in right.rows.iter().enumerate() {
        let (norm_keys, raw_keys, missing) = extract_keys(row, &key_mappings, false, options);
        if missing {
            let vals = row_to_map(&right.headers, row);
            let currency = extract_row_currency(&vals, currency_col.map(|(m, _, _)| m.right.as_str()), options);
            let right_amount = amount_col
                .and_then(|(_, _, ri)| row.cells.get(ri))
                .and_then(|s| Decimal::parse(s))
                .map(|d| d.format_fixed(2));
            entries.push(ReconcileEntry {
                id: String::new(),
                status: MatchStatus::Invalid,
                key_values: raw_keys,
                left_rows: Vec::new(),
                right_rows: vec![row_location("right", row_index, row, &right.sheet_name)],
                left_values: Vec::new(),
                right_values: vec![vals],
                diffs: Vec::new(),
                reason: "Missing key value".into(),
                currency,
                left_amount: None,
                right_amount,
                decision: None,
            });
            continue;
        }
        let slot = groups.entry(norm_keys.clone()).or_insert_with(|| {
            key_order.push(norm_keys);
            (Vec::new(), Vec::new())
        });
        slot.1.push(row_index);
    }

    // Reconcile grouped non-blank keys: duplicate keys are ALWAYS grouped into Ambiguous before value comparison.
    let mut keyed_entries: Vec<ReconcileEntry> = Vec::with_capacity(key_order.len());
    for key in key_order {
        let Some((l_indices, r_indices)) = groups.remove(&key) else {
            continue;
        };
        if l_indices.len() > 1 || r_indices.len() > 1 {
            let mut l_locs = Vec::with_capacity(l_indices.len());
            let mut l_vals = Vec::with_capacity(l_indices.len());
            let mut l_sum = Decimal::ZERO;
            let mut l_has_amt = false;
            for &li in &l_indices {
                let row = &left.rows[li];
                l_locs.push(row_location("left", li, row, &left.sheet_name));
                l_vals.push(row_to_map(&left.headers, row));
                if let Some((_, col_idx, _)) = amount_col {
                    if let Some(d) = row.cells.get(col_idx).and_then(|s| Decimal::parse(s)) {
                        if let Some(next) = l_sum.checked_add(d) {
                            l_sum = next;
                            l_has_amt = true;
                        }
                    }
                }
            }

            let mut r_locs = Vec::with_capacity(r_indices.len());
            let mut r_vals = Vec::with_capacity(r_indices.len());
            let mut r_sum = Decimal::ZERO;
            let mut r_has_amt = false;
            for &ri in &r_indices {
                let row = &right.rows[ri];
                r_locs.push(row_location("right", ri, row, &right.sheet_name));
                r_vals.push(row_to_map(&right.headers, row));
                if let Some((_, _, col_idx)) = amount_col {
                    if let Some(d) = row.cells.get(col_idx).and_then(|s| Decimal::parse(s)) {
                        if let Some(next) = r_sum.checked_add(d) {
                            r_sum = next;
                            r_has_amt = true;
                        }
                    }
                }
            }

            let currency = l_vals
                .first()
                .and_then(|v| extract_row_currency(v, currency_col.map(|(m, _, _)| m.left.as_str()), options))
                .or_else(|| {
                    r_vals
                        .first()
                        .and_then(|v| extract_row_currency(v, currency_col.map(|(m, _, _)| m.right.as_str()), options))
                });
            let display_keys = l_indices
                .first()
                .map(|&li| raw_key_values(&left.rows[li], &key_mappings, true))
                .or_else(|| {
                    r_indices
                        .first()
                        .map(|&ri| raw_key_values(&right.rows[ri], &key_mappings, false))
                })
                .unwrap_or(key);

            keyed_entries.push(ReconcileEntry {
                id: String::new(),
                status: MatchStatus::Ambiguous,
                key_values: display_keys,
                left_rows: l_locs,
                right_rows: r_locs,
                left_values: l_vals,
                right_values: r_vals,
                diffs: Vec::new(),
                reason: format!("Duplicate key ({} left, {} right)", l_indices.len(), r_indices.len()),
                currency,
                left_amount: l_has_amt.then(|| l_sum.format_fixed(2)),
                right_amount: r_has_amt.then(|| r_sum.format_fixed(2)),
                decision: None,
            });
            continue;
        }

        match (l_indices.first().copied(), r_indices.first().copied()) {
            (Some(li), None) => {
                let row = &left.rows[li];
                let vals = row_to_map(&left.headers, row);
                let currency = extract_row_currency(&vals, currency_col.map(|(m, _, _)| m.left.as_str()), options);
                let left_amount = amount_col
                    .and_then(|(_, col_idx, _)| row.cells.get(col_idx))
                    .and_then(|s| Decimal::parse(s))
                    .map(|d| d.format_fixed(2));
                keyed_entries.push(ReconcileEntry {
                    id: String::new(),
                    status: MatchStatus::LeftOnly,
                    key_values: raw_key_values(row, &key_mappings, true),
                    left_rows: vec![row_location("left", li, row, &left.sheet_name)],
                    right_rows: Vec::new(),
                    left_values: vec![vals],
                    right_values: Vec::new(),
                    diffs: Vec::new(),
                    reason: "Present only on left".into(),
                    currency,
                    left_amount,
                    right_amount: None,
                    decision: None,
                });
            }
            (None, Some(ri)) => {
                let row = &right.rows[ri];
                let vals = row_to_map(&right.headers, row);
                let currency = extract_row_currency(&vals, currency_col.map(|(m, _, _)| m.right.as_str()), options);
                let right_amount = amount_col
                    .and_then(|(_, _, col_idx)| row.cells.get(col_idx))
                    .and_then(|s| Decimal::parse(s))
                    .map(|d| d.format_fixed(2));
                keyed_entries.push(ReconcileEntry {
                    id: String::new(),
                    status: MatchStatus::RightOnly,
                    key_values: raw_key_values(row, &key_mappings, false),
                    left_rows: Vec::new(),
                    right_rows: vec![row_location("right", ri, row, &right.sheet_name)],
                    left_values: Vec::new(),
                    right_values: vec![vals],
                    diffs: Vec::new(),
                    reason: "Present only on right".into(),
                    currency,
                    left_amount: None,
                    right_amount,
                    decision: None,
                });
            }
            (Some(li), Some(ri)) => {
                let l_row = &left.rows[li];
                let r_row = &right.rows[ri];
                let l_vals = row_to_map(&left.headers, l_row);
                let r_vals = row_to_map(&right.headers, r_row);
                let ctx = CompareCtx {
                    value_mappings: &value_mappings,
                    currency_col,
                    left_date_conv: &left.date_convention,
                    right_date_conv: &right.date_convention,
                    options,
                    amount_tolerance,
                };
                let diffs = compare_pair_rows(l_row, r_row, &ctx);
                let (status, reason) = if diffs.is_empty() {
                    (MatchStatus::Matched, "Matched".into())
                } else {
                    (MatchStatus::Changed, format!("{} field(s) differ", diffs.len()))
                };
                let currency = extract_row_currency(&l_vals, currency_col.map(|(m, _, _)| m.left.as_str()), options)
                    .or_else(|| extract_row_currency(&r_vals, currency_col.map(|(m, _, _)| m.right.as_str()), options));
                let left_amount = amount_col
                    .and_then(|(_, col_idx, _)| l_row.cells.get(col_idx))
                    .and_then(|s| Decimal::parse(s))
                    .map(|d| d.format_fixed(2));
                let right_amount = amount_col
                    .and_then(|(_, _, col_idx)| r_row.cells.get(col_idx))
                    .and_then(|s| Decimal::parse(s))
                    .map(|d| d.format_fixed(2));

                keyed_entries.push(ReconcileEntry {
                    id: String::new(),
                    status,
                    key_values: raw_key_values(l_row, &key_mappings, true),
                    left_rows: vec![row_location("left", li, l_row, &left.sheet_name)],
                    right_rows: vec![row_location("right", ri, r_row, &right.sheet_name)],
                    left_values: vec![l_vals],
                    right_values: vec![r_vals],
                    diffs,
                    reason,
                    currency,
                    left_amount,
                    right_amount,
                    decision: None,
                });
            }
            (None, None) => {}
        }
    }

    // Place valid keyed entries first in deterministic source order, followed by invalid blank-key rows.
    keyed_entries.append(&mut entries);
    for (idx, entry) in keyed_entries.iter_mut().enumerate() {
        entry.id = format!("entry-{:06}", idx + 1);
    }

    if keyed_entries.iter().any(|e| e.status == MatchStatus::Ambiguous) {
        warnings.push(Warning::new(
            "ambiguous_keys",
            "Duplicate keys were grouped as ambiguous and require manual review.",
        ));
    }
    if keyed_entries.iter().any(|e| e.status == MatchStatus::Invalid) {
        warnings.push(Warning::new(
            "missing_keys",
            "Rows with blank key values were marked invalid and not paired.",
        ));
    }

    let summary = compute_summary(left.rows.len(), right.rows.len(), &keyed_entries, options)?;
    let version = if options.version == 0 { 1 } else { options.version };

    Ok(ReconcileReport {
        version,
        left_source: left.source_name.clone(),
        right_source: right.source_name.clone(),
        options: options.clone(),
        summary,
        entries: keyed_entries,
        warnings,
    })
}

/// Applies a manual resolution decision to an entry, returning its previous state for undo.
pub fn apply_decision(report: &mut ReconcileReport, decision: ManualDecision) -> Result<ReconcileEntry> {
    let pos = report
        .entries
        .iter()
        .position(|e| e.id == decision.entry_id)
        .ok_or_else(|| FfError::invalid(format!("no entry with id \"{}\"", decision.entry_id)))?;
    let previous = report.entries[pos].clone();

    match &decision.action {
        DecisionAction::AcceptLeft => {
            let entry = &mut report.entries[pos];
            entry.status = MatchStatus::Matched;
            entry.reason = "Resolved: accepted left".into();
            entry.decision = Some(decision);
        }
        DecisionAction::AcceptRight => {
            let entry = &mut report.entries[pos];
            entry.status = MatchStatus::Matched;
            entry.reason = "Resolved: accepted right".into();
            entry.decision = Some(decision);
        }
        DecisionAction::MarkMatched => {
            let entry = &mut report.entries[pos];
            entry.status = MatchStatus::Matched;
            entry.reason = "Resolved: marked matched".into();
            entry.decision = Some(decision);
        }
        DecisionAction::Ignore => {
            let entry = &mut report.entries[pos];
            entry.status = MatchStatus::Matched;
            entry.reason = "Resolved: ignored".into();
            entry.decision = Some(decision);
        }
        DecisionAction::PairRows {
            left_source_row,
            right_source_row,
        } => {
            let l_pos = previous
                .left_rows
                .iter()
                .position(|r| r.source_row == *left_source_row)
                .ok_or_else(|| {
                    FfError::invalid(format!(
                        "left source row {left_source_row} is not part of entry \"{}\"",
                        previous.id
                    ))
                })?;
            let r_pos = previous
                .right_rows
                .iter()
                .position(|r| r.source_row == *right_source_row)
                .ok_or_else(|| {
                    FfError::invalid(format!(
                        "right source row {right_source_row} is not part of entry \"{}\"",
                        previous.id
                    ))
                })?;

            let paired_left_loc = previous.left_rows[l_pos].clone();
            let paired_right_loc = previous.right_rows[r_pos].clone();
            let paired_left_vals = previous.left_values.get(l_pos).cloned().unwrap_or_default();
            let paired_right_vals = previous.right_values.get(r_pos).cloned().unwrap_or_default();

            let amount_mapping = report.options.mappings.iter().find(|m| m.is_amount);
            let currency_mapping = report.options.mappings.iter().find(|m| m.is_currency);

            let paired_left_amt = amount_mapping
                .and_then(|m| paired_left_vals.get(&m.left))
                .and_then(|s| Decimal::parse(s))
                .map(|d| d.format_fixed(2));
            let paired_right_amt = amount_mapping
                .and_then(|m| paired_right_vals.get(&m.right))
                .and_then(|s| Decimal::parse(s))
                .map(|d| d.format_fixed(2));
            let paired_currency = extract_row_currency(
                &paired_left_vals,
                currency_mapping.map(|m| m.left.as_str()),
                &report.options,
            )
            .or_else(|| {
                extract_row_currency(
                    &paired_right_vals,
                    currency_mapping.map(|m| m.right.as_str()),
                    &report.options,
                )
            });

            let mut rem_left_rows = Vec::new();
            let mut rem_left_vals = Vec::new();
            for (i, loc) in previous.left_rows.iter().enumerate() {
                if i != l_pos {
                    rem_left_rows.push(loc.clone());
                    if let Some(v) = previous.left_values.get(i) {
                        rem_left_vals.push(v.clone());
                    }
                }
            }
            let mut rem_right_rows = Vec::new();
            let mut rem_right_vals = Vec::new();
            for (i, loc) in previous.right_rows.iter().enumerate() {
                if i != r_pos {
                    rem_right_rows.push(loc.clone());
                    if let Some(v) = previous.right_values.get(i) {
                        rem_right_vals.push(v.clone());
                    }
                }
            }

            let entry = &mut report.entries[pos];
            entry.status = MatchStatus::Matched;
            entry.left_rows = vec![paired_left_loc];
            entry.right_rows = vec![paired_right_loc];
            entry.left_values = vec![paired_left_vals];
            entry.right_values = vec![paired_right_vals];
            entry.diffs = Vec::new();
            entry.currency = paired_currency;
            entry.left_amount = paired_left_amt;
            entry.right_amount = paired_right_amt;
            entry.reason = format!("Resolved: paired left row {left_source_row} with right row {right_source_row}");
            entry.decision = Some(decision);

            // Preserve any unpaired rows from the ambiguous group as explicit remainder entries.
            if !rem_left_rows.is_empty() || !rem_right_rows.is_empty() {
                let rem_entry = build_remainder_entry(
                    &previous,
                    rem_left_rows,
                    rem_right_rows,
                    rem_left_vals,
                    rem_right_vals,
                    &report.options,
                );
                report.entries.insert(pos + 1, rem_entry);
            }
        }
    }

    report.summary = compute_summary(
        report.summary.left_total_rows,
        report.summary.right_total_rows,
        &report.entries,
        &report.options,
    )?;
    Ok(previous)
}

/// Restores a previously modified entry (removing any remainder entries spawned by `PairRows`)
/// and recomputes summary totals so undo recovers identical counts.
pub fn restore_entry(report: &mut ReconcileReport, previous: ReconcileEntry) -> Result<()> {
    let pos = report
        .entries
        .iter()
        .position(|e| e.id == previous.id)
        .ok_or_else(|| FfError::invalid(format!("no entry with id \"{}\"", previous.id)))?;
    let rem_prefix = format!("{}-rem-", previous.id);
    report.entries[pos] = previous;
    report.entries.retain(|e| !e.id.starts_with(&rem_prefix));
    report.summary = compute_summary(
        report.summary.left_total_rows,
        report.summary.right_total_rows,
        &report.entries,
        &report.options,
    )?;
    Ok(())
}

fn build_remainder_entry(
    previous: &ReconcileEntry,
    left_rows: Vec<RowLocation>,
    right_rows: Vec<RowLocation>,
    left_values: Vec<BTreeMap<String, String>>,
    right_values: Vec<BTreeMap<String, String>>,
    options: &ReconcileOptions,
) -> ReconcileEntry {
    let amount_mapping = options.mappings.iter().find(|m| m.is_amount);
    let currency_mapping = options.mappings.iter().find(|m| m.is_currency);

    let left_amount = sum_map_amounts(&left_values, amount_mapping.map(|m| m.left.as_str()));
    let right_amount = sum_map_amounts(&right_values, amount_mapping.map(|m| m.right.as_str()));
    let currency = left_values
        .first()
        .and_then(|v| extract_row_currency(v, currency_mapping.map(|m| m.left.as_str()), options))
        .or_else(|| {
            right_values
                .first()
                .and_then(|v| extract_row_currency(v, currency_mapping.map(|m| m.right.as_str()), options))
        });

    let (status, reason, suffix) = match (left_rows.len(), right_rows.len()) {
        (1, 0) => (MatchStatus::LeftOnly, "Unpaired remainder on left".into(), "left"),
        (0, 1) => (MatchStatus::RightOnly, "Unpaired remainder on right".into(), "right"),
        (l, r) => (
            MatchStatus::Ambiguous,
            format!("Remaining duplicate key ({l} left, {r} right)"),
            "amb",
        ),
    };

    ReconcileEntry {
        id: format!("{}-rem-{suffix}", previous.id),
        status,
        key_values: previous.key_values.clone(),
        left_rows,
        right_rows,
        left_values,
        right_values,
        diffs: Vec::new(),
        reason,
        currency,
        left_amount,
        right_amount,
        decision: None,
    }
}

fn sum_map_amounts(rows: &[BTreeMap<String, String>], col: Option<&str>) -> Option<String> {
    let col_name = col?;
    let mut sum = Decimal::ZERO;
    let mut any = false;
    for row in rows {
        if let Some(d) = row.get(col_name).and_then(|s| Decimal::parse(s)) {
            if let Some(next) = sum.checked_add(d) {
                sum = next;
                any = true;
            }
        }
    }
    any.then(|| sum.format_fixed(2))
}

#[derive(Default)]
struct CurrencyAcc {
    left_total: Decimal,
    right_total: Decimal,
    matched_total: Decimal,
    changed_left_total: Decimal,
    changed_right_total: Decimal,
}

fn compute_summary(
    left_total_rows: usize,
    right_total_rows: usize,
    entries: &[ReconcileEntry],
    options: &ReconcileOptions,
) -> Result<ReconcileSummary> {
    let mut summary = ReconcileSummary {
        left_total_rows,
        right_total_rows,
        ..Default::default()
    };

    let amount_mapping = options.mappings.iter().find(|m| m.is_amount);
    let currency_mapping = options.mappings.iter().find(|m| m.is_currency);
    let mut by_currency: BTreeMap<String, CurrencyAcc> = BTreeMap::new();

    for entry in entries {
        summary.left_accounted_rows += entry.left_rows.len();
        summary.right_accounted_rows += entry.right_rows.len();

        match entry.status {
            MatchStatus::Matched => summary.matched += 1,
            MatchStatus::Changed => summary.changed += 1,
            MatchStatus::LeftOnly => summary.left_only += 1,
            MatchStatus::RightOnly => summary.right_only += 1,
            MatchStatus::Ambiguous => {
                summary.ambiguous_groups += 1;
                summary.ambiguous_left_rows += entry.left_rows.len();
                summary.ambiguous_right_rows += entry.right_rows.len();
            }
            MatchStatus::Invalid => {
                summary.invalid_left_rows += entry.left_rows.len();
                summary.invalid_right_rows += entry.right_rows.len();
            }
        }

        if let Some(amt_map) = amount_mapping {
            for vals in &entry.left_values {
                if let Some(d) = vals.get(&amt_map.left).and_then(|s| Decimal::parse(s)) {
                    let curr = extract_row_currency(vals, currency_mapping.map(|m| m.left.as_str()), options)
                        .unwrap_or_else(|| "UNSPECIFIED".into());
                    let acc = by_currency.entry(curr).or_default();
                    acc.left_total = acc
                        .left_total
                        .checked_add(d)
                        .ok_or_else(|| FfError::invalid("amount total overflowed safe precision"))?;
                    if entry.status == MatchStatus::Matched {
                        acc.matched_total = acc
                            .matched_total
                            .checked_add(d)
                            .ok_or_else(|| FfError::invalid("amount total overflowed safe precision"))?;
                    } else if entry.status == MatchStatus::Changed {
                        acc.changed_left_total = acc
                            .changed_left_total
                            .checked_add(d)
                            .ok_or_else(|| FfError::invalid("amount total overflowed safe precision"))?;
                    }
                }
            }
            for vals in &entry.right_values {
                if let Some(d) = vals.get(&amt_map.right).and_then(|s| Decimal::parse(s)) {
                    let curr = extract_row_currency(vals, currency_mapping.map(|m| m.right.as_str()), options)
                        .unwrap_or_else(|| "UNSPECIFIED".into());
                    let acc = by_currency.entry(curr).or_default();
                    acc.right_total = acc
                        .right_total
                        .checked_add(d)
                        .ok_or_else(|| FfError::invalid("amount total overflowed safe precision"))?;
                    if entry.status == MatchStatus::Matched && entry.left_values.is_empty() {
                        acc.matched_total = acc
                            .matched_total
                            .checked_add(d)
                            .ok_or_else(|| FfError::invalid("amount total overflowed safe precision"))?;
                    } else if entry.status == MatchStatus::Changed {
                        acc.changed_right_total = acc
                            .changed_right_total
                            .checked_add(d)
                            .ok_or_else(|| FfError::invalid("amount total overflowed safe precision"))?;
                    }
                }
            }
        }
    }

    summary.currency_totals = by_currency
        .into_iter()
        .map(|(currency, acc)| {
            let diff = acc
                .right_total
                .checked_sub(acc.left_total)
                .ok_or_else(|| FfError::invalid("amount difference overflowed safe precision"))?;
            Ok(CurrencyTotal {
                currency,
                left_total: acc.left_total.format_fixed(2),
                right_total: acc.right_total.format_fixed(2),
                difference: diff.format_fixed(2),
                matched_total: acc.matched_total.format_fixed(2),
                changed_left_total: acc.changed_left_total.format_fixed(2),
                changed_right_total: acc.changed_right_total.format_fixed(2),
            })
        })
        .collect::<Result<Vec<_>>>()?;

    Ok(summary)
}

// ---- Field comparison and normalization helpers ----

fn header_index_map(headers: &[String]) -> HashMap<&str, usize> {
    let mut map = HashMap::with_capacity(headers.len());
    for (idx, name) in headers.iter().enumerate() {
        map.entry(name.as_str()).or_insert(idx);
    }
    map
}

fn row_location(side: &str, row_index: usize, row: &DataRow, sheet: &Option<String>) -> RowLocation {
    RowLocation {
        side: side.to_owned(),
        row_index,
        source_row: row.source_row,
        sheet: sheet.clone(),
    }
}

fn row_to_map(headers: &[String], row: &DataRow) -> BTreeMap<String, String> {
    let mut map = BTreeMap::new();
    for (i, h) in headers.iter().enumerate() {
        let val = row.cells.get(i).cloned().unwrap_or_default();
        map.insert(h.clone(), val);
    }
    map
}

fn extract_row_currency(
    vals: &BTreeMap<String, String>,
    currency_col: Option<&str>,
    options: &ReconcileOptions,
) -> Option<String> {
    if let Some(col) = currency_col {
        if let Some(raw) = vals.get(col) {
            let trimmed = raw.trim();
            if !trimmed.is_empty() {
                return Some(trimmed.to_owned());
            }
        }
    }
    options
        .default_currency
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_owned)
}

fn raw_key_values(row: &DataRow, key_mappings: &[(&ColumnMapping, usize, usize)], is_left: bool) -> Vec<String> {
    key_mappings
        .iter()
        .map(|(_, li, ri)| {
            let idx = if is_left { *li } else { *ri };
            row.cells.get(idx).cloned().unwrap_or_default()
        })
        .collect()
}

fn extract_keys(
    row: &DataRow,
    key_mappings: &[(&ColumnMapping, usize, usize)],
    is_left: bool,
    options: &ReconcileOptions,
) -> (Vec<String>, Vec<String>, bool) {
    let mut norm_keys = Vec::with_capacity(key_mappings.len());
    let mut raw_keys = Vec::with_capacity(key_mappings.len());
    let mut missing = false;
    for &(m, li, ri) in key_mappings {
        let idx = if is_left { li } else { ri };
        let raw = row.cells.get(idx).map(String::as_str).unwrap_or("");
        raw_keys.push(raw.to_owned());
        let norm = if m.is_phone && options.normalize_phone {
            normalize_phone(raw, options.default_country_code.as_deref())
        } else {
            normalize_text(raw, options)
        };
        if norm.is_empty() {
            missing = true;
        }
        norm_keys.push(norm);
    }
    (norm_keys, raw_keys, missing)
}

struct CompareCtx<'a> {
    value_mappings: &'a [(&'a ColumnMapping, usize, usize)],
    currency_col: Option<(&'a ColumnMapping, usize, usize)>,
    left_date_conv: &'a str,
    right_date_conv: &'a str,
    options: &'a ReconcileOptions,
    amount_tolerance: Option<Decimal>,
}

fn compare_pair_rows(left_row: &DataRow, right_row: &DataRow, ctx: &CompareCtx<'_>) -> Vec<FieldDiff> {
    let options = ctx.options;
    let amount_tolerance = ctx.amount_tolerance;
    let mut diffs = Vec::new();
    let currency_matches = match ctx.currency_col {
        Some((_, li, ri)) => {
            let l_cur = normalize_text(left_row.cells.get(li).map(String::as_str).unwrap_or(""), options);
            let r_cur = normalize_text(right_row.cells.get(ri).map(String::as_str).unwrap_or(""), options);
            l_cur == r_cur
        }
        None => true,
    };

    for &(m, li, ri) in ctx.value_mappings {
        let l_raw = left_row.cells.get(li).map(String::as_str).unwrap_or("");
        let r_raw = right_row.cells.get(ri).map(String::as_str).unwrap_or("");

        if m.is_amount {
            let l_str = if options.trim { l_raw.trim() } else { l_raw };
            let r_str = if options.trim { r_raw.trim() } else { r_raw };
            if l_str.is_empty() && r_str.is_empty() {
                continue;
            }
            match (
                parse_exact_or_trimmed_decimal(l_str, options.trim),
                parse_exact_or_trimmed_decimal(r_str, options.trim),
            ) {
                (Some(ld), Some(rd)) => {
                    if ld == rd {
                        continue;
                    }
                    let within_tol = (!options.require_matching_currency || currency_matches)
                        && amount_tolerance
                            .zip(ld.abs_diff(rd))
                            .is_some_and(|(tol, diff)| diff <= tol);
                    if within_tol {
                        continue;
                    }
                    let delta = rd.checked_sub(ld).map(|d| d.format_fixed(2));
                    let reason = if options.require_matching_currency && !currency_matches {
                        "Amount differs across mismatched currencies"
                    } else if amount_tolerance.is_some() {
                        "Amount exceeds tolerance"
                    } else {
                        "Amount differs"
                    };
                    diffs.push(FieldDiff {
                        left_column: m.left.clone(),
                        right_column: m.right.clone(),
                        left_value: l_raw.to_owned(),
                        right_value: r_raw.to_owned(),
                        reason: reason.into(),
                        delta,
                    });
                }
                _ => {
                    if normalize_text(l_raw, options) != normalize_text(r_raw, options) {
                        diffs.push(FieldDiff {
                            left_column: m.left.clone(),
                            right_column: m.right.clone(),
                            left_value: l_raw.to_owned(),
                            right_value: r_raw.to_owned(),
                            reason: "Amount differs".into(),
                            delta: None,
                        });
                    }
                }
            }
            continue;
        }

        if m.is_date {
            if normalize_text(l_raw, options) == normalize_text(r_raw, options) {
                continue;
            }
            let l_str = if options.trim { l_raw.trim() } else { l_raw };
            let r_str = if options.trim { r_raw.trim() } else { r_raw };
            if let (Some(ld), Some(rd)) = (
                parse_date_days(l_str, ctx.left_date_conv),
                parse_date_days(r_str, ctx.right_date_conv),
            ) {
                let diff_days = rd - ld;
                let abs_days = diff_days.unsigned_abs();
                if abs_days == 0 {
                    continue;
                }
                if options.date_window_days.is_some_and(|w| abs_days <= u64::from(w)) {
                    continue;
                }
                diffs.push(FieldDiff {
                    left_column: m.left.clone(),
                    right_column: m.right.clone(),
                    left_value: l_raw.to_owned(),
                    right_value: r_raw.to_owned(),
                    reason: if options.date_window_days.is_some() {
                        "Date outside window".into()
                    } else {
                        "Date differs".into()
                    },
                    delta: Some(format!("{diff_days}d")),
                });
            } else {
                diffs.push(FieldDiff {
                    left_column: m.left.clone(),
                    right_column: m.right.clone(),
                    left_value: l_raw.to_owned(),
                    right_value: r_raw.to_owned(),
                    reason: "Date differs".into(),
                    delta: None,
                });
            }
            continue;
        }

        if m.is_phone {
            let (l_norm, r_norm) = if options.normalize_phone {
                (
                    normalize_phone(l_raw, options.default_country_code.as_deref()),
                    normalize_phone(r_raw, options.default_country_code.as_deref()),
                )
            } else {
                (normalize_text(l_raw, options), normalize_text(r_raw, options))
            };
            if l_norm != r_norm {
                diffs.push(FieldDiff {
                    left_column: m.left.clone(),
                    right_column: m.right.clone(),
                    left_value: l_raw.to_owned(),
                    right_value: r_raw.to_owned(),
                    reason: "Phone differs".into(),
                    delta: None,
                });
            }
            continue;
        }

        if normalize_text(l_raw, options) != normalize_text(r_raw, options) {
            diffs.push(FieldDiff {
                left_column: m.left.clone(),
                right_column: m.right.clone(),
                left_value: l_raw.to_owned(),
                right_value: r_raw.to_owned(),
                reason: if m.is_currency {
                    "Currency differs".into()
                } else {
                    "Value differs".into()
                },
                delta: None,
            });
        }
    }

    diffs
}

fn parse_exact_or_trimmed_decimal(s: &str, trim: bool) -> Option<Decimal> {
    if !trim && s != s.trim() {
        return None;
    }
    Decimal::parse(s)
}

fn normalize_text(s: &str, options: &ReconcileOptions) -> String {
    let base = if options.trim { s.trim() } else { s };
    if options.ignore_case {
        base.to_lowercase()
    } else {
        base.to_owned()
    }
}

fn normalize_phone(raw: &str, default_cc: Option<&str>) -> String {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return String::new();
    }
    let has_plus = trimmed.starts_with('+');
    let digits: String = trimmed.chars().filter(char::is_ascii_digit).collect();
    if digits.is_empty() {
        return String::new();
    }
    if has_plus {
        return format!("+{digits}");
    }
    if let Some(rest) = digits.strip_prefix("00") {
        if !rest.is_empty() {
            return format!("+{rest}");
        }
    }
    if let Some(cc) = default_cc {
        let cc_digits: String = cc.chars().filter(char::is_ascii_digit).collect();
        if !cc_digits.is_empty() {
            let local = digits.strip_prefix('0').unwrap_or(&digits);
            return format!("+{cc_digits}{local}");
        }
    }
    digits
}

fn parse_date_days(raw: &str, convention: &str) -> Option<i64> {
    let date_part = raw.trim().split([' ', 'T']).next()?;
    let sep = if date_part.contains('-') {
        '-'
    } else if date_part.contains('/') {
        '/'
    } else if date_part.contains('.') {
        '.'
    } else {
        return None;
    };
    let mut parts = date_part.split(sep);
    let p1 = parts.next()?;
    let p2 = parts.next()?;
    let p3 = parts.next()?;
    if parts.next().is_some() {
        return None;
    }

    let (y, m, d) = if p1.len() == 4 {
        (
            p1.parse::<i64>().ok()?,
            p2.parse::<u32>().ok()?,
            p3.parse::<u32>().ok()?,
        )
    } else if p3.len() == 4 {
        let a = p1.parse::<u32>().ok()?;
        let b = p2.parse::<u32>().ok()?;
        let year = p3.parse::<i64>().ok()?;
        match convention.to_ascii_lowercase().as_str() {
            "dmy" => (year, b, a),
            "mdy" => (year, a, b),
            _ if a > 12 => (year, b, a),
            _ if b > 12 => (year, a, b),
            _ => return None,
        }
    } else {
        return None;
    };

    days_from_civil(y, m, d)
}

fn is_leap_year(y: i64) -> bool {
    (y % 4 == 0 && y % 100 != 0) || (y % 400 == 0)
}

fn days_from_civil(year: i64, month: u32, day: u32) -> Option<i64> {
    if !(1..=12).contains(&month) || day == 0 {
        return None;
    }
    let max_day = match month {
        1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
        4 | 6 | 9 | 11 => 30,
        2 => {
            if is_leap_year(year) {
                29
            } else {
                28
            }
        }
        _ => return None,
    };
    if day > max_day {
        return None;
    }
    let y = year - i64::from(month <= 2);
    let era = y.div_euclid(400);
    let yoe = y - era * 400;
    let m = i64::from(month);
    let d = i64::from(day);
    let doy = (153 * (m + if m > 2 { -3 } else { 9 }) + 2) / 5 + d - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    Some(era * 146_097 + doe - 719_468)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::data::import::import_bytes;
    use ff_core::DataImportOptions;

    fn import_csv(csv: &str, name: &str) -> DataTable {
        import_bytes(
            csv.as_bytes(),
            name,
            &DataImportOptions {
                has_header: true,
                ..Default::default()
            },
        )
        .unwrap()
    }

    fn base_options() -> ReconcileOptions {
        ReconcileOptions {
            version: 1,
            mappings: vec![
                ColumnMapping {
                    left: "id".into(),
                    right: "id".into(),
                    is_key: true,
                    is_amount: false,
                    is_date: false,
                    is_currency: false,
                    is_phone: false,
                },
                ColumnMapping {
                    left: "amount".into(),
                    right: "amount".into(),
                    is_key: false,
                    is_amount: true,
                    is_date: false,
                    is_currency: false,
                    is_phone: false,
                },
            ],
            default_currency: Some("USD".into()),
            ..Default::default()
        }
    }

    #[test]
    fn d02_mandatory_fixture_exact_tolerance_and_blank_keys() {
        let left_csv = "id,amount\n001,10.00\n002,20.00\n003,30.00\n004,40.00\n004,41.00\n";
        let right_csv = "id,amount\n001,10.00\n002,20.01\n005,50.00\n004,40.00\n";
        let left = import_csv(left_csv, "left.csv");
        let right = import_csv(right_csv, "right.csv");

        // Exact mode.
        let exact = reconcile(&left, &right, &base_options()).unwrap();
        assert_eq!(exact.summary.left_total_rows, 5);
        assert_eq!(exact.summary.right_total_rows, 4);
        assert_eq!(exact.summary.left_accounted_rows, 5);
        assert_eq!(exact.summary.right_accounted_rows, 4);
        assert_eq!(exact.summary.matched, 1);
        assert_eq!(exact.summary.changed, 1);
        assert_eq!(exact.summary.left_only, 1);
        assert_eq!(exact.summary.right_only, 1);
        assert_eq!(exact.summary.ambiguous_groups, 1);
        assert_eq!(exact.summary.ambiguous_left_rows, 2);
        assert_eq!(exact.summary.ambiguous_right_rows, 1);
        assert_eq!(exact.summary.invalid_left_rows, 0);
        assert_eq!(exact.summary.invalid_right_rows, 0);

        let changed = exact.entries.iter().find(|e| e.status == MatchStatus::Changed).unwrap();
        assert_eq!(changed.key_values, vec!["002"]);
        assert_eq!(changed.diffs[0].delta.as_deref(), Some("0.01"));

        let amb = exact
            .entries
            .iter()
            .find(|e| e.status == MatchStatus::Ambiguous)
            .unwrap();
        assert_eq!(amb.key_values, vec!["004"]);
        assert_eq!(amb.left_rows.len(), 2);
        assert_eq!(amb.right_rows.len(), 1);

        assert_eq!(exact.summary.currency_totals.len(), 1);
        let usd = &exact.summary.currency_totals[0];
        assert_eq!(usd.currency, "USD");
        assert_eq!(usd.left_total, "141.00");
        assert_eq!(usd.right_total, "120.01");
        assert_eq!(usd.difference, "-20.99");

        // With inclusive tolerance 0.01: ONLY 002 moves to matched; 004 stays ambiguous.
        let mut tol_opts = base_options();
        tol_opts.amount_tolerance = Some("0.01".into());
        let with_tol = reconcile(&left, &right, &tol_opts).unwrap();
        assert_eq!(with_tol.summary.matched, 2);
        assert_eq!(with_tol.summary.changed, 0);
        assert_eq!(with_tol.summary.left_only, 1);
        assert_eq!(with_tol.summary.right_only, 1);
        assert_eq!(with_tol.summary.ambiguous_groups, 1);
        assert_eq!(with_tol.summary.ambiguous_left_rows, 2);
        assert_eq!(with_tol.summary.ambiguous_right_rows, 1);

        // Blank keys are never paired and are classified as Invalid.
        let left_blank = import_csv("id,amount\n,5.00\n001,10.00\n", "left_blank.csv");
        let right_blank = import_csv("id,amount\n,5.00\n001,10.00\n", "right_blank.csv");
        let blank_report = reconcile(&left_blank, &right_blank, &base_options()).unwrap();
        assert_eq!(blank_report.summary.matched, 1);
        assert_eq!(blank_report.summary.invalid_left_rows, 1);
        assert_eq!(blank_report.summary.invalid_right_rows, 1);
        assert_eq!(blank_report.summary.left_accounted_rows, 2);
        assert_eq!(blank_report.summary.right_accounted_rows, 2);
        assert!(blank_report
            .entries
            .iter()
            .filter(|e| e.status == MatchStatus::Invalid)
            .all(|e| e.reason == "Missing key value"));
    }

    #[test]
    fn d03_resolve_ambiguity_and_undo_recovers_identical_summary_counts() {
        let left = import_csv(
            "id,amount\n001,10.00\n002,20.00\n003,30.00\n004,40.00\n004,41.00\n",
            "left.csv",
        );
        let right = import_csv("id,amount\n001,10.00\n002,20.01\n005,50.00\n004,40.00\n", "right.csv");
        let mut report = reconcile(&left, &right, &base_options()).unwrap();
        let original_summary = report.summary.clone();
        let original_entries = report.entries.clone();

        let amb = report
            .entries
            .iter()
            .find(|e| e.status == MatchStatus::Ambiguous)
            .unwrap()
            .clone();
        let prev = apply_decision(
            &mut report,
            ManualDecision {
                entry_id: amb.id.clone(),
                action: DecisionAction::PairRows {
                    left_source_row: amb.left_rows[0].source_row,
                    right_source_row: amb.right_rows[0].source_row,
                },
                note: "Matched exact 40.00 invoice".into(),
            },
        )
        .unwrap();

        assert_eq!(report.summary.ambiguous_groups, 0);
        assert_eq!(report.summary.matched, 2);
        assert_eq!(report.summary.left_only, 2);
        assert_eq!(report.summary.left_accounted_rows, 5);
        assert_eq!(report.summary.right_accounted_rows, 4);

        restore_entry(&mut report, prev).unwrap();
        assert_eq!(report.summary, original_summary);
        assert_eq!(report.entries, original_entries);
    }

    #[test]
    fn repeat_on_reordered_columns_succeeds_and_missing_header_fails_clearly() {
        let left = import_csv("id,amount\n001,10.00\n002,20.00\n", "left.csv");
        let right_reordered = import_csv("amount,id\n10.00,001\n20.00,002\n", "right.csv");
        let report = reconcile(&left, &right_reordered, &base_options()).unwrap();
        assert_eq!(report.summary.matched, 2);
        assert_eq!(report.summary.changed, 0);

        let right_missing = import_csv("id,total\n001,10.00\n", "right_missing.csv");
        let err = reconcile(&left, &right_missing, &base_options()).unwrap_err();
        let msg = err.to_string();
        assert!(msg.contains("amount"), "expected missing column name in error: {msg}");
    }

    #[test]
    fn explicit_normalization_options_for_dates_phones_case_and_currency() {
        let left = import_csv(
            "id,day,phone,currency,amount\n  abc ,2025-03-01,01711-000111,USD,100.00\n",
            "l.csv",
        );
        let right = import_csv(
            "id,day,phone,currency,amount\nABC,2025-03-03,+8801711000111,USD,100.01\n",
            "r.csv",
        );
        let mappings = vec![
            ColumnMapping {
                left: "id".into(),
                right: "id".into(),
                is_key: true,
                is_amount: false,
                is_date: false,
                is_currency: false,
                is_phone: false,
            },
            ColumnMapping {
                left: "day".into(),
                right: "day".into(),
                is_key: false,
                is_amount: false,
                is_date: true,
                is_currency: false,
                is_phone: false,
            },
            ColumnMapping {
                left: "phone".into(),
                right: "phone".into(),
                is_key: false,
                is_amount: false,
                is_date: false,
                is_currency: false,
                is_phone: true,
            },
            ColumnMapping {
                left: "currency".into(),
                right: "currency".into(),
                is_key: false,
                is_amount: false,
                is_date: false,
                is_currency: true,
                is_phone: false,
            },
            ColumnMapping {
                left: "amount".into(),
                right: "amount".into(),
                is_key: false,
                is_amount: true,
                is_date: false,
                is_currency: false,
                is_phone: false,
            },
        ];

        // Exact mode does not match padded/case-differing keys.
        let strict = reconcile(
            &left,
            &right,
            &ReconcileOptions {
                version: 1,
                mappings: mappings.clone(),
                ..Default::default()
            },
        )
        .unwrap();
        assert_eq!(strict.summary.matched, 0);
        assert_eq!(strict.summary.left_only, 1);
        assert_eq!(strict.summary.right_only, 1);

        // Explicit flags allow trim, case-insensitive keys, 2-day window, phone normalization, and 0.01 tolerance.
        let relaxed = reconcile(
            &left,
            &right,
            &ReconcileOptions {
                version: 1,
                mappings,
                trim: true,
                ignore_case: true,
                normalize_phone: true,
                default_country_code: Some("+880".into()),
                date_window_days: Some(2),
                amount_tolerance: Some("0.01".into()),
                default_currency: None,
                require_matching_currency: true,
            },
        )
        .unwrap();
        assert_eq!(relaxed.summary.matched, 1);
        assert_eq!(relaxed.summary.changed, 0);
    }
}
