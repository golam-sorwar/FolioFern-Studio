//! Exact fixed-point reconciliation engine and manual resolution workflow for Data Studio.
use ff_core::{
    ColumnMapping, CurrencyTotal, DataRow, DataTable, FfError, FieldDiff, MatchStatus, ReconcileEntry,
    ReconcileOptions, ReconcileReport, ReconcileSummary, Result, RowLocation, Warning,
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

/// An amount as a person wrote it: `2,300.00`, `$250`, `250 EUR` or `(40.00)`.
struct Amount {
    value: Decimal,
    /// The ISO code, or a sign that several currencies use.
    currency: Option<&'static str>,
    /// Something besides a plain number had to be understood.
    interpreted: bool,
}

/// Signs, each with its code where it means only one currency.
const CURRENCY_SIGNS: [(char, &str); 9] = [
    ('$', "$"),
    ('€', "EUR"),
    ('£', "£"),
    ('¥', "¥"),
    ('₹', "INR"),
    ('৳', "BDT"),
    ('₩', "KRW"),
    ('₽', "RUB"),
    ('₺', "TRY"),
];

/// ISO 4217. Only capitals count, so that a word such as `all` is not taken for money.
const ISO_CODES: &str = "AED AFN ALL AMD ANG AOA ARS AUD AWG AZN BAM BBD BDT BGN BHD BIF BMD BND BOB BRL BSD BTN BWP \
    BYN BZD CAD CDF CHF CLP CNY COP CRC CUP CVE CZK DJF DKK DOP DZD EGP ERN ETB EUR FJD FKP GBP GEL GHS GIP GMD GNF \
    GTQ GYD HKD HNL HTG HUF IDR ILS INR IQD IRR ISK JMD JOD JPY KES KGS KHR KMF KPW KRW KWD KYD KZT LAK LBP LKR LRD \
    LSL LYD MAD MDL MGA MKD MMK MNT MOP MRU MUR MVR MWK MXN MYR MZN NAD NGN NIO NOK NPR NZD OMR PAB PEN PGK PHP PKR \
    PLN PYG QAR RON RSD RUB RWF SAR SBD SCR SDG SEK SGD SHP SLE SOS SRD SSP STN SVC SYP SZL THB TJS TMT TND TOP TRY \
    TTD TWD TZS UAH UGX USD UYU UZS VED VES VND VUV WST XAF XCD XCG XOF XPF YER ZAR ZMW ZWG";

fn iso_code(text: &str) -> Option<&'static str> {
    ISO_CODES.split_whitespace().find(|&code| code == text)
}

/// Takes a code or a sign off either end.
fn split_currency(text: &str) -> Option<(&'static str, &str)> {
    let leading = text.get(..3).and_then(iso_code).map(|code| (code, &text[3..]));
    let trailing = || {
        let at = text.len().checked_sub(3)?;
        Some((iso_code(text.get(at..)?)?, &text[..at]))
    };
    let sign = || {
        CURRENCY_SIGNS.into_iter().find_map(|(sign, name)| {
            let rest = text.strip_prefix(sign).or_else(|| text.strip_suffix(sign))?;
            Some((name, rest))
        })
    };
    leading.or_else(trailing).or_else(sign)
}

/// The currency named by the cell of a currency column.
fn named_currency(cell: &str) -> Option<&'static str> {
    let cell = cell.trim();
    let sign = || {
        CURRENCY_SIGNS
            .into_iter()
            .find(|(sign, _)| cell.chars().eq([*sign]))
            .map(|(_, name)| name)
    };
    iso_code(&cell.to_ascii_uppercase()).or_else(sign)
}

/// The dot is the decimal mark. A comma is read between thousands only where it cannot be a
/// decimal mark: with a dot after it, or more than once. `2,300` and `12,50` are not guessed.
fn read_amount(input: &str) -> Option<Amount> {
    let mut rest = input.trim();
    let (mut currency, mut sign, mut bracketed) = (None, None, false);
    loop {
        if let Some(after) = rest.strip_prefix(['-', '+']) {
            if sign.is_some() {
                return None;
            }
            sign = rest.chars().next();
            rest = after;
        } else if let Some((found, after)) = split_currency(rest).filter(|_| currency.is_none()) {
            currency = Some(found);
            rest = after;
        } else if let Some(inside) = rest
            .strip_prefix('(')
            .and_then(|r| r.strip_suffix(')'))
            .filter(|_| !bracketed)
        {
            bracketed = true;
            rest = inside;
        } else {
            break;
        }
        rest = rest.trim();
    }
    if bracketed && sign.is_some() {
        return None;
    }
    let grouped = rest.contains(',');
    let plain = if grouped {
        let (whole, fraction) = rest.split_once('.').map_or((rest, None), |(w, f)| (w, Some(f)));
        let mut groups = whole.split(',');
        let first = groups.next()?;
        let others: Vec<&str> = groups.collect();
        let sound = (1..=3).contains(&first.len()) && !first.starts_with('0') && others.iter().all(|g| g.len() == 3);
        if !sound || fraction.map_or(others.len() < 2, |f| f.contains(',')) {
            return None;
        }
        rest.replace(',', "")
    } else {
        rest.to_owned()
    };
    let value = Decimal::parse(&plain)?;
    let value = if sign == Some('-') || bracketed {
        Decimal(value.0.checked_neg()?)
    } else {
        value
    };
    Some(Amount {
        value,
        currency,
        interpreted: grouped || currency.is_some() || bracketed,
    })
}

fn amount(text: &str) -> Option<Decimal> {
    read_amount(text).map(|a| a.value)
}

/// Says how amounts were read, and which were not read at all.
fn amount_notes(left: &DataTable, right: &DataTable, columns: (usize, usize)) -> Vec<Warning> {
    let (mut unread, mut places, mut example) = (0usize, Vec::new(), None);
    for (side, table, column) in [("left", left, columns.0), ("right", right, columns.1)] {
        for row in &table.rows {
            let written = row.cells.get(column).map_or("", |c| c.trim());
            if written.is_empty() {
                continue;
            }
            match read_amount(written) {
                Some(read) if read.interpreted && example.is_none() => example = Some(written),
                Some(_) => {}
                None => {
                    unread += 1;
                    if places.len() < 5 {
                        places.push(format!("{side} row {}", row.source_row));
                    }
                }
            }
        }
    }
    let mut notes = Vec::new();
    if let Some(example) = example {
        notes.push(Warning::new(
            "assumed_number_format",
            format!(
                "Amounts such as {example} were read with a dot for decimals, commas between thousands \
                 and brackets as minus."
            ),
        ));
    }
    if unread > 0 {
        let what = if unread == 1 { "amount is" } else { "amounts are" };
        notes.push(Warning::new(
            "unreadable_amounts",
            format!(
                "{unread} {what} not in the totals ({}). A dot is read as the decimal mark, and a number \
                 such as 2,300 or 12,50 could mean two things, so it is not guessed.",
                places.join(", ")
            ),
        ));
    }
    notes
}

/// Reconciles two imported tables according to explicit column mappings and normalization rules.
pub fn reconcile(left: &DataTable, right: &DataTable, options: &ReconcileOptions) -> Result<ReconcileReport> {
    if options.mappings.is_empty() {
        return Err(FfError::invalid("at least one column mapping is required"));
    }
    if !options.mappings.iter().any(|m| m.is_key) {
        return Err(FfError::invalid("at least one key column mapping is required"));
    }

    let mapped_cols = mapped_columns(left, right, options)?;
    let amount_tolerance = tolerance(options)?;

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
                .and_then(|s| amount(s))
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
                .and_then(|s| amount(s))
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
                    if let Some(d) = row.cells.get(col_idx).and_then(|s| amount(s)) {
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
                    if let Some(d) = row.cells.get(col_idx).and_then(|s| amount(s)) {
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
                    .and_then(|s| amount(s))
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
                    .and_then(|s| amount(s))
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
                    .and_then(|s| amount(s))
                    .map(|d| d.format_fixed(2));
                let right_amount = amount_col
                    .and_then(|(_, _, col_idx)| r_row.cells.get(col_idx))
                    .and_then(|s| amount(s))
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

    if let Some((_, li, ri)) = amount_col {
        warnings.extend(amount_notes(left, right, (li, ri)));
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

type Mapped<'a> = (&'a ColumnMapping, usize, usize);

fn mapped_columns<'a>(left: &DataTable, right: &DataTable, options: &'a ReconcileOptions) -> Result<Vec<Mapped<'a>>> {
    let left_idx = header_index_map(&left.headers);
    let right_idx = header_index_map(&right.headers);
    let missing =
        |side: &str, name: &str| FfError::invalid(format!("{side} table is missing required column \"{name}\""));
    options
        .mappings
        .iter()
        .map(|m| {
            let &li = left_idx.get(m.left.as_str()).ok_or_else(|| missing("left", &m.left))?;
            let &ri = right_idx
                .get(m.right.as_str())
                .ok_or_else(|| missing("right", &m.right))?;
            Ok((m, li, ri))
        })
        .collect()
}

fn tolerance(options: &ReconcileOptions) -> Result<Option<Decimal>> {
    match options.amount_tolerance.as_deref() {
        Some(raw) if !raw.trim().is_empty() => Decimal::parse(raw)
            .filter(|d| d.0 >= 0)
            .map(Some)
            .ok_or_else(|| FfError::invalid(format!("invalid amount tolerance \"{raw}\""))),
        _ => Ok(None),
    }
}

/// Two rows of one repeated key that belong together, by their places in the entry.
pub struct RowPair {
    pub left: usize,
    pub right: usize,
    pub diffs: Vec<FieldDiff>,
}

/// Rows compared one against another for all repeated keys together, before the rest are
/// paired in the order they come.
const PAIRING_LIMIT: usize = 2_000_000;

/// For every ambiguous entry, by its place in the report: which rows would be paired if a person
/// accepts the group. Equal rows go together first; the others follow in order, with what differs.
pub fn pair_repeated_keys(
    left: &DataTable,
    right: &DataTable,
    report: &ReconcileReport,
) -> Result<Vec<(usize, Vec<RowPair>)>> {
    let options = &report.options;
    let columns = mapped_columns(left, right, options)?;
    let values: Vec<Mapped<'_>> = columns.iter().copied().filter(|(m, _, _)| !m.is_key).collect();
    let ctx = CompareCtx {
        value_mappings: &values,
        currency_col: columns.iter().copied().find(|(m, _, _)| m.is_currency),
        left_date_conv: &left.date_convention,
        right_date_conv: &right.date_convention,
        options,
        amount_tolerance: tolerance(options)?,
    };
    let cell = |row: &DataRow, column: usize| row.cells.get(column).cloned().unwrap_or_default();
    let mut budget = PAIRING_LIMIT;
    let mut groups = Vec::new();
    for (at, entry) in report.entries.iter().enumerate() {
        if entry.status != MatchStatus::Ambiguous {
            continue;
        }
        let rows = |locations: &[RowLocation], table: &'_ DataTable| -> Result<Vec<DataRow>> {
            locations
                .iter()
                .map(|l| {
                    let row = table.rows.get(l.row_index).cloned();
                    row.ok_or_else(|| FfError::invalid("a compared row is missing"))
                })
                .collect()
        };
        let ours = rows(&entry.left_rows, left)?;
        let theirs = rows(&entry.right_rows, right)?;
        let mut partner: Vec<Option<(usize, Vec<FieldDiff>)>> = ours.iter().map(|_| None).collect();
        let mut free = vec![true; theirs.len()];

        // Rows written the same way are found without comparing each with each.
        let mut same: HashMap<Vec<String>, std::collections::VecDeque<usize>> = HashMap::new();
        for (j, row) in theirs.iter().enumerate() {
            let written = values.iter().map(|&(_, _, ri)| cell(row, ri)).collect();
            same.entry(written).or_default().push_back(j);
        }
        for (i, row) in ours.iter().enumerate() {
            let written: Vec<String> = values.iter().map(|&(_, li, _)| cell(row, li)).collect();
            if let Some(queue) = same.get_mut(&written) {
                if let Some(&j) = queue.front() {
                    let diffs = compare_pair_rows(row, &theirs[j], &ctx);
                    if diffs.is_empty() {
                        queue.pop_front();
                        free[j] = false;
                        partner[i] = Some((j, diffs));
                    }
                }
            }
        }
        // Then rows that the rules call equal although they are written differently.
        for (i, row) in ours.iter().enumerate() {
            if partner[i].is_some() {
                continue;
            }
            for (j, other) in theirs.iter().enumerate() {
                if !free[j] || budget == 0 {
                    continue;
                }
                budget -= 1;
                if compare_pair_rows(row, other, &ctx).is_empty() {
                    free[j] = false;
                    partner[i] = Some((j, Vec::new()));
                    break;
                }
            }
        }
        let mut rest = (0..theirs.len()).filter(|&j| free[j]);
        let pairs = partner
            .into_iter()
            .enumerate()
            .filter_map(|(i, found)| {
                let (j, diffs) = match found {
                    Some(found) => found,
                    None => {
                        let j = rest.next()?;
                        (j, compare_pair_rows(&ours[i], &theirs[j], &ctx))
                    }
                };
                Some(RowPair {
                    left: i,
                    right: j,
                    diffs,
                })
            })
            .collect();
        groups.push((at, pairs));
    }
    Ok(groups)
}

/// Works the amounts and totals out again from the rows, for a report that a person has reviewed.
pub fn settle(report: &mut ReconcileReport) -> Result<()> {
    let mapping = report.options.mappings.iter().find(|m| m.is_amount).cloned();
    if let Some(mapping) = mapping {
        for entry in &mut report.entries {
            entry.left_amount = sum_map_amounts(&entry.left_values, Some(&mapping.left));
            entry.right_amount = sum_map_amounts(&entry.right_values, Some(&mapping.right));
        }
    }
    report.summary = compute_summary(
        report.summary.left_total_rows,
        report.summary.right_total_rows,
        &report.entries,
        &report.options,
    )?;
    Ok(())
}

fn sum_map_amounts(rows: &[BTreeMap<String, String>], col: Option<&str>) -> Option<String> {
    let col_name = col?;
    let mut sum = Decimal::ZERO;
    let mut any = false;
    for row in rows {
        if let Some(d) = row.get(col_name).and_then(|s| amount(s)) {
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

    // Which currencies are written beside the amounts, and whether every amount has one.
    let mut written = std::collections::HashSet::new();
    let mut all_written = true;
    if let Some(m) = amount_mapping {
        let left = entries
            .iter()
            .flat_map(|e| &e.left_values)
            .filter_map(|v| v.get(&m.left));
        let right = entries
            .iter()
            .flat_map(|e| &e.right_values)
            .filter_map(|v| v.get(&m.right));
        for amount in left.chain(right).filter_map(|s| read_amount(s)) {
            match amount.currency {
                Some(currency) => {
                    written.insert(currency);
                }
                None => all_written = false,
            }
        }
    }
    let total_of = |text: &str, named: Option<String>| {
        let several = written.len() > 1;
        match read_amount(text).and_then(|a| a.currency) {
            // A code is what the row itself says, so it comes before the column or the default.
            Some(code) if iso_code(code).is_some() && (several || all_written || named.is_some()) => code.to_owned(),
            Some(sign) if iso_code(sign).is_none() => {
                named.unwrap_or_else(|| if several { sign } else { "UNSPECIFIED" }.to_owned())
            }
            _ => named.unwrap_or_else(|| "UNSPECIFIED".to_owned()),
        }
    };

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
                if let Some((written, d)) = vals.get(&amt_map.left).and_then(|s| Some((s, amount(s)?))) {
                    let named = extract_row_currency(vals, currency_mapping.map(|m| m.left.as_str()), options);
                    let curr = total_of(written, named);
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
                if let Some((written, d)) = vals.get(&amt_map.right).and_then(|s| Some((s, amount(s)?))) {
                    let named = extract_row_currency(vals, currency_mapping.map(|m| m.right.as_str()), options);
                    let curr = total_of(written, named);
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
            let read = |s: &str| read_amount(s).filter(|_| options.trim || s == s.trim());
            let column = ctx.currency_col.map(|(_, li, ri)| {
                let cell = |row: &DataRow, i: usize| row.cells.get(i).and_then(|c| named_currency(c));
                (cell(left_row, li), cell(right_row, ri))
            });
            match (read(l_str), read(r_str)) {
                (Some(l), Some(r)) => {
                    let (ld, rd) = (l.value, r.value);
                    // USD 250 and EUR 250 are different sums of money. A currency column speaks for
                    // the side that has no currency beside its amount.
                    let pair = (l.currency.or(r.currency.and(column.and_then(|c| c.0))))
                        .zip(r.currency.or(l.currency.and(column.and_then(|c| c.1))));
                    let differing = pair.filter(|(a, b)| a != b);
                    if ld == rd && differing.is_none() {
                        continue;
                    }
                    let within_tol = differing.is_none()
                        && (!options.require_matching_currency || currency_matches)
                        && amount_tolerance
                            .zip(ld.abs_diff(rd))
                            .is_some_and(|(tol, diff)| diff <= tol);
                    if within_tol {
                        continue;
                    }
                    let delta = rd.checked_sub(ld).filter(|_| differing.is_none());
                    let delta = delta.map(|d| d.format_fixed(2));
                    let reason = if let Some((a, b)) = differing {
                        match (iso_code(a), iso_code(b)) {
                            (None, Some(code)) => {
                                format!("{a} does not say which currency, so it is not taken as {code}")
                            }
                            (Some(code), None) => {
                                format!("{b} does not say which currency, so it is not taken as {code}")
                            }
                            _ => "Currencies differ".into(),
                        }
                    } else if options.require_matching_currency && !currency_matches {
                        "Amount differs across mismatched currencies".into()
                    } else if amount_tolerance.is_some() {
                        "Amount exceeds tolerance".into()
                    } else {
                        "Amount differs".into()
                    };
                    diffs.push(FieldDiff {
                        left_column: m.left.clone(),
                        right_column: m.right.clone(),
                        left_value: l_raw.to_owned(),
                        right_value: r_raw.to_owned(),
                        reason,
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

    fn compare(left: &str, right: &str) -> ReconcileReport {
        reconcile(
            &import_csv(left, "left.csv"),
            &import_csv(right, "right.csv"),
            &ReconcileOptions {
                default_currency: None,
                ..base_options()
            },
        )
        .unwrap()
    }

    fn warned<'a>(report: &'a ReconcileReport, code: &str) -> Option<&'a str> {
        let found = report.warnings.iter().find(|w| w.code == code)?;
        Some(found.detail.as_str())
    }

    #[test]
    fn columns_that_share_a_name_are_numbered_and_each_one_is_compared() {
        let left = import_csv("id,amount,amount\n001,10,99\n", "left.csv");
        assert_eq!(left.headers, ["id", "amount", "amount (2)"]);
        let right = import_csv("id,amount,amount\n001,10,10\n", "right.csv");
        let mut options = base_options();
        let third = ColumnMapping {
            left: "amount (2)".into(),
            right: "amount (2)".into(),
            ..options.mappings[1].clone()
        };
        options.mappings.push(third);
        let report = reconcile(&left, &right, &options).unwrap();
        assert_eq!(report.summary.changed, 1);
        assert_eq!(report.entries[0].left_values[0]["amount"], "10");
        assert_eq!(report.entries[0].left_values[0]["amount (2)"], "99");

        let pasted = crate::data::import_clipboard_cells("a\ta\ta (2)\n1\t2\t3\n").unwrap();
        assert_eq!(pasted.headers, ["a", "a (3)", "a (2)"]);
        assert!(pasted.warnings.iter().any(|w| w.code == "duplicate_headers"));
    }

    #[test]
    fn amounts_with_separators_signs_and_brackets_are_read_and_the_reading_is_said() {
        let report = compare(
            "id,amount\na,\"2,300.00\"\nb,$250\nc,(40.00)\nd,\"1,234,567\"\n",
            "id,amount\na,2300\nb,250.00\nc,-40\nd,1234567\n",
        );
        assert_eq!(report.summary.matched, 4);
        let total = &report.summary.currency_totals[0];
        assert_eq!(total.left_total, "1237077.00");
        assert_eq!(total.right_total, "1237077.00");
        assert!(warned(&report, "assumed_number_format").unwrap().contains("2,300.00"));
        assert!(warned(&report, "unreadable_amounts").is_none());

        let plain = compare("id,amount\na,10.50\n", "id,amount\na,10.50\n");
        assert!(warned(&plain, "assumed_number_format").is_none());
    }

    #[test]
    fn an_amount_that_could_mean_two_numbers_is_left_out_and_named() {
        let report = compare(
            "id,amount\na,\"2,300\"\nb,\"12,50\"\nc,\"2.300,00\"\nd,5\n",
            "id,amount\na,2300\nb,12.50\nc,2300\nd,5\n",
        );
        assert_eq!(report.summary.matched, 1);
        assert_eq!(report.summary.changed, 3);
        assert_eq!(report.summary.currency_totals[0].left_total, "5.00");
        let said = warned(&report, "unreadable_amounts").unwrap();
        assert!(said.starts_with("3 amounts"), "{said}");
        assert!(said.contains("left row 2"), "{said}");
    }

    #[test]
    fn amounts_in_different_currency_signs_are_not_equal_or_added_together() {
        let report = compare("id,amount\na,$250\n", "id,amount\na,€250\n");
        assert_eq!(report.summary.changed, 1);
        let by: Vec<&str> = report
            .summary
            .currency_totals
            .iter()
            .map(|t| t.currency.as_str())
            .collect();
        assert_eq!(by, ["$", "EUR"]);
    }

    fn buckets(report: &ReconcileReport) -> Vec<(&str, &str, &str)> {
        report
            .summary
            .currency_totals
            .iter()
            .map(|t| (t.currency.as_str(), t.left_total.as_str(), t.right_total.as_str()))
            .collect()
    }

    #[test]
    fn amounts_written_with_a_currency_code_are_read() {
        let report = compare(
            "id,amount\na,USD 250\nb,250 USD\nc,-USD 40\nd,USD1500\ne,\"(USD 2,000.50)\"\nf,(40) USD\n",
            "id,amount\na,250\nb,USD 250\nc,-40\nd,1500 USD\ne,-2000.50\nf,USD -40\n",
        );
        assert_eq!(report.summary.matched, 6, "{:?}", report.entries);
        assert!(warned(&report, "unreadable_amounts").is_none());
        // One currency is written and some amounts have none, so the two sides stay in one total.
        assert_eq!(buckets(&report), [("UNSPECIFIED", "-80.50", "-80.50")]);

        let all = compare("id,amount\na,USD 1\nb,USD 2\n", "id,amount\na,1 USD\nb,USD 2\n");
        assert_eq!(buckets(&all), [("USD", "3.00", "3.00")]);

        // Small letters and words that are not currency codes are not read as money.
        let not = compare("id,amount\na,usd 5\nb,PCS 5\n", "id,amount\na,5\nb,5\n");
        assert_eq!(not.summary.changed, 2);
        assert!(warned(&not, "unreadable_amounts").unwrap().starts_with("2 amounts"));
    }

    #[test]
    fn amounts_in_different_currency_codes_are_not_equal_or_added_together() {
        let report = compare(
            "id,amount\na,USD 250\nb,250 EUR\nc,$250\nd,GBP 7\n",
            "id,amount\na,EUR 250\nb,€250\nc,USD 250\nd,7\n",
        );
        let status = |key: &str| report.entries.iter().find(|e| e.key_values[0] == key).unwrap();
        assert_eq!(status("a").diffs[0].reason, "Currencies differ");
        assert_eq!(status("a").diffs[0].delta, None);
        assert_eq!(status("b").status, MatchStatus::Matched);
        assert_eq!(
            status("c").diffs[0].reason,
            "$ does not say which currency, so it is not taken as USD"
        );
        assert_eq!(status("d").status, MatchStatus::Matched);
        assert_eq!(
            buckets(&report),
            [
                ("$", "250.00", "0.00"),
                ("EUR", "250.00", "500.00"),
                ("GBP", "7.00", "0.00"),
                ("UNSPECIFIED", "0.00", "7.00"),
                ("USD", "250.00", "250.00"),
            ]
        );

        let mut tolerant = base_options();
        tolerant.default_currency = None;
        tolerant.amount_tolerance = Some("1".into());
        let close = reconcile(
            &import_csv("id,amount\na,USD 10\n", "left.csv"),
            &import_csv("id,amount\na,EUR 10.01\n", "right.csv"),
            &tolerant,
        )
        .unwrap();
        assert_eq!(close.summary.changed, 1);

        // A code beside the amount is held against the other side's currency column.
        let mut with_column = base_options();
        with_column.default_currency = None;
        with_column.mappings.push(ColumnMapping {
            left: "currency".into(),
            right: "currency".into(),
            is_amount: false,
            is_currency: true,
            ..with_column.mappings[1].clone()
        });
        let column = reconcile(
            &import_csv("id,amount,currency\na,USD 250,\n", "left.csv"),
            &import_csv("id,amount,currency\na,250,EUR\n", "right.csv"),
            &with_column,
        )
        .unwrap();
        assert!(column.entries[0].diffs.iter().any(|d| d.left_column == "amount"));
    }
}
