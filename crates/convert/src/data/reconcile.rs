//! Exact fixed-point reconciliation engine and manual resolution workflow for Data Studio.
use super::dates::{parse_date, parse_date_days, parse_date_to_iso, unresolved_date};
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
pub(super) const CURRENCY_SIGNS: [(char, &str); 9] = [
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

pub(super) fn iso_code(text: &str) -> Option<&'static str> {
    if text.len() != 3 || !text.bytes().all(|b| b.is_ascii_uppercase()) {
        return None;
    }
    ISO_CODES.split_whitespace().find(|&code| code == text)
}

/// Takes a code or a sign off either end.
fn split_currency(text: &str) -> Option<(&'static str, &str)> {
    let plain_edge = |b: u8| b.is_ascii_digit() || matches!(b, b'.' | b',' | b'+' | b'-' | b'(' | b')');
    if text.as_bytes().first().is_some_and(|&b| plain_edge(b)) && text.as_bytes().last().is_some_and(|&b| plain_edge(b))
    {
        return None;
    }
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
    let cleaned;
    let plain = if grouped {
        let (whole, fraction) = rest.split_once('.').map_or((rest, None), |(w, f)| (w, Some(f)));
        let mut groups = whole.split(',');
        let first = groups.next()?;
        let others: Vec<&str> = groups.collect();
        let sound = (1..=3).contains(&first.len()) && !first.starts_with('0') && others.iter().all(|g| g.len() == 3);
        if !sound || fraction.map_or(others.len() < 2, |f| f.contains(',')) {
            return None;
        }
        cleaned = rest.replace(',', "");
        cleaned.as_str()
    } else {
        rest
    };
    let value = Decimal::parse(plain)?;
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
    let mut notes = Vec::new();
    for (side, table, column) in [("left", left, columns.0), ("right", right, columns.1)] {
        let (mut dotted, mut three_places) = (false, true);
        for row in &table.rows {
            let written = row.cells.get(column).map_or("", |c| c.trim());
            if written.is_empty() {
                continue;
            }
            if let Some((_, places)) = written.split_once('.') {
                dotted = true;
                three_places &= !written.contains(',') && places.bytes().take_while(u8::is_ascii_digit).count() == 3;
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
        if dotted && three_places {
            notes.push(Warning::new("possible_thousands_separator",format!("All dotted amounts in the {side} table have three decimal places. Check the totals. A dot was read as a decimal mark, not a thousands separator.")));
        }
    }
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

/// Warns when amounts mix currencies, mix labeled and unlabeled rows, or use signs that could
/// mean more than one currency.
fn currency_notes(
    left: &DataTable,
    right: &DataTable,
    columns: (usize, usize),
    options: &ReconcileOptions,
) -> Vec<Warning> {
    let mut written: std::collections::BTreeSet<&'static str> = std::collections::BTreeSet::new();
    let mut unlabeled = 0usize;
    for (table, column) in [(left, columns.0), (right, columns.1)] {
        for row in &table.rows {
            let text = row.cells.get(column).map_or("", |c| c.trim());
            if text.is_empty() {
                continue;
            }
            if let Some(read) = read_amount(text) {
                match read.currency {
                    Some(c) => {
                        written.insert(c);
                    }
                    None => unlabeled += 1,
                }
            }
        }
    }
    if written.is_empty() {
        return Vec::new();
    }
    let mut notes = Vec::new();
    let ambiguous_signs: Vec<&str> = written.iter().copied().filter(|c| iso_code(c).is_none()).collect();
    let default_code = options.default_currency.as_deref().and_then(named_currency);
    let has_currency_col = options.mappings.iter().any(|m| m.is_currency);
    if written.len() > 1 {
        let list: Vec<&str> = written.iter().copied().collect();
        notes.push(Warning::new(
            "mixed_currencies",
            format!(
                "Amounts use more than one currency ({}). Totals are kept separate by currency.",
                list.join(", ")
            ),
        ));
    }
    if !ambiguous_signs.is_empty() && (written.len() > 1 || default_code.is_some()) {
        notes.push(Warning::new(
            "ambiguous_currency",
            format!(
                "Currency sign {} does not say which currency it means, so it is kept separate instead of being assumed to match a currency code.",
                ambiguous_signs.join(", ")
            ),
        ));
    }
    if unlabeled > 0
        && default_code.is_none()
        && !has_currency_col
        && (written.len() > 1 || !options.require_matching_currency)
    {
        let what = if unlabeled == 1 { "amount has" } else { "amounts have" };
        notes.push(Warning::new(
            "unlabeled_currencies",
            format!(
                "{unlabeled} {what} no currency written beside the number. Turn on require matching currency or map a currency column to prevent matching against labeled amounts."
            ),
        ));
    }
    notes
}

/// Says which date cells could not be read under their table's chosen convention.
fn date_notes(left: &DataTable, right: &DataTable, columns: &[(&ColumnMapping, usize, usize)]) -> Vec<Warning> {
    let mut unread = 0usize;
    let mut places = Vec::new();
    for (side, table, is_left) in [("left", left, true), ("right", right, false)] {
        for &(mapping, left_col, right_col) in columns {
            if !mapping.is_date {
                continue;
            }
            let column = if is_left { left_col } else { right_col };
            for row in &table.rows {
                let written = row.cells.get(column).map_or("", |c| c.trim());
                if written.is_empty() || parse_date(written, &table.date_convention).is_some() {
                    continue;
                }
                unread += 1;
                if places.len() < 5 {
                    places.push(format!("{side} row {}: {}", row.source_row, short_date_text(written)));
                }
            }
        }
    }
    if unread == 0 {
        return Vec::new();
    }
    let what = if unread == 1 {
        "date value is"
    } else {
        "date values are"
    };
    vec![Warning::new(
        "unreadable_dates",
        format!(
            "{unread} {what} ambiguous or not valid under the chosen date convention ({}). Choose day-first or month-first for each table. Unread dates need review. Text labels are compared as written.",
            places.join(", ")
        ),
    )]
}

fn short_date_text(text: &str) -> String {
    if text.chars().count() <= 24 {
        return text.to_owned();
    }
    let mut cut: String = text.chars().take(21).collect();
    cut.push_str("...");
    cut
}

/// Reconciles two imported tables according to explicit column mappings and normalization rules.
pub fn reconcile(left: &DataTable, right: &DataTable, options: &ReconcileOptions) -> Result<ReconcileReport> {
    compare_tables(left, right, options, None)
}

fn large_report() -> FfError {
    FfError::invalid("the comparison exceeds the 64 MiB message limit. Remove unneeded columns or split the tables")
}

/// Check the actual encoded size without allocating a second copy of the message.
pub fn check_message(report: &impl serde::Serialize, limit: usize) -> Result<()> {
    struct Budget(usize);
    impl std::io::Write for Budget {
        fn write(&mut self, bytes: &[u8]) -> std::io::Result<usize> {
            self.0 = self.0.checked_sub(bytes.len()).ok_or(std::io::ErrorKind::InvalidData)?;
            Ok(bytes.len())
        }
        fn flush(&mut self) -> std::io::Result<()> {
            Ok(())
        }
    }
    serde_json::to_writer(Budget(limit), report).map_err(|_| large_report())
}

/// The worker sends each comparison in one message. In-process exports have no such restriction.
pub fn compare_for_worker(
    left: &DataTable,
    right: &DataTable,
    options: &ReconcileOptions,
    limit: usize,
) -> Result<ReconcileReport> {
    let report = compare_tables(left, right, options, Some(limit))?;
    check_message(&report, limit)?;
    Ok(report)
}

fn compare_tables(
    left: &DataTable,
    right: &DataTable,
    options: &ReconcileOptions,
    limit: Option<usize>,
) -> Result<ReconcileReport> {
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
    let mut groups: HashMap<Vec<String>, usize> = HashMap::new();
    let mut group_order: Vec<usize> = Vec::new();
    let mut group_rows: Vec<(Vec<usize>, Vec<usize>)> = Vec::new();
    let mut warnings: Vec<Warning> = Vec::new();
    for (side, table, left_side) in [("left", left, true), ("right", right, false)] {
        let mut used = vec![false; table.headers.len()];
        for &(_, li, ri) in &mapped_cols {
            used[if left_side { li } else { ri }] = true;
        }
        let omitted: Vec<_> = table
            .headers
            .iter()
            .zip(used)
            .filter_map(|(name, used)| (!used).then_some(name.as_str()))
            .collect();
        if !omitted.is_empty() {
            warnings.push(Warning::new(
                "uncompared_columns",
                format!("Not compared in the {side} table: {}.", omitted.join(", ")),
            ));
        }
    }
    let invalid = |row: &DataRow, table: &DataTable, left_side: bool| -> Option<String> {
        for &(m, li, ri) in &mapped_cols {
            let idx = if left_side { li } else { ri };
            let text = row.cells.get(idx).map_or("", String::as_str);
            if m.is_key && m.is_date && unresolved_date(text, &table.date_convention) {
                return Some("Date key needs review. Choose the date order or correct the date.".into());
            }
            if row.doubtful.contains(&idx) && table.source_kind == ff_core::DataSourceKind::Xlsx {
                let reason = if row.formulas.get(idx).is_some_and(Option::is_some) && text.is_empty() {
                    "Formula has no stored result"
                } else if text.trim_start_matches(['-', '+']).len() > 15
                    && text.trim_start_matches(['-', '+']).bytes().all(|b| b.is_ascii_digit())
                {
                    "Excel keeps 15 significant digits. Check this number against the original"
                } else {
                    "Spreadsheet cell needs review"
                };
                return Some(format!("{}: {reason}", table.headers[idx]));
            }
        }
        None
    };

    // Classify left rows: blank keys become Invalid immediately and are never paired.
    for (row_index, row) in left.rows.iter().enumerate() {
        let (norm_keys, missing) = extract_keys(row, &key_mappings, true, options, &left.date_convention);
        if let Some(reason) = invalid(row, left, true).or_else(|| missing.then(|| "Missing key value".into())) {
            let vals = row_to_map(&left.headers, row);
            let currency = extract_row_currency(&vals, currency_col.map(|(m, _, _)| m.left.as_str()), options);
            let left_amount = amount_col
                .and_then(|(_, li, _)| row.cells.get(li))
                .and_then(|s| amount(s))
                .map(|d| d.format_fixed(2));
            entries.push(ReconcileEntry {
                id: String::new(),
                status: MatchStatus::Invalid,
                key_values: raw_key_values(row, &key_mappings, true),
                left_rows: vec![row_location("left", row_index, row, &left.sheet_name)],
                right_rows: Vec::new(),
                left_values: vec![vals],
                right_values: Vec::new(),
                diffs: Vec::new(),
                reason,
                currency,
                left_amount,
                right_amount: None,
                decision: None,
            });
            continue;
        }
        let id = find_or_insert_group(&mut groups, &mut group_order, &mut group_rows, norm_keys);
        group_rows[id].0.push(row_index);
    }

    // Classify right rows: blank keys become Invalid immediately and are never paired.
    for (row_index, row) in right.rows.iter().enumerate() {
        let (norm_keys, missing) = extract_keys(row, &key_mappings, false, options, &right.date_convention);
        if let Some(reason) = invalid(row, right, false).or_else(|| missing.then(|| "Missing key value".into())) {
            let vals = row_to_map(&right.headers, row);
            let currency = extract_row_currency(&vals, currency_col.map(|(m, _, _)| m.right.as_str()), options);
            let right_amount = amount_col
                .and_then(|(_, _, ri)| row.cells.get(ri))
                .and_then(|s| amount(s))
                .map(|d| d.format_fixed(2));
            entries.push(ReconcileEntry {
                id: String::new(),
                status: MatchStatus::Invalid,
                key_values: raw_key_values(row, &key_mappings, false),
                left_rows: Vec::new(),
                right_rows: vec![row_location("right", row_index, row, &right.sheet_name)],
                left_values: Vec::new(),
                right_values: vec![vals],
                diffs: Vec::new(),
                reason,
                currency,
                left_amount: None,
                right_amount,
                decision: None,
            });
            continue;
        }
        let id = find_or_insert_group(&mut groups, &mut group_order, &mut group_rows, norm_keys);
        group_rows[id].1.push(row_index);
    }
    drop(groups);

    // Even before calculating differences, every key group needs an entry and every
    // input row needs a location and a complete map. Count only unavoidable bytes.
    if let Some(limit) = limit {
        let mut bytes = (group_rows.len() + entries.len()).saturating_mul(200);
        for table in [left, right] {
            let headings: usize = table.headers.iter().map(|h| h.len() + 6).sum();
            for row in &table.rows {
                bytes = bytes.saturating_add(55 + headings);
                for cell in row.cells.iter().take(table.headers.len()) {
                    bytes = bytes.saturating_add(cell.len());
                }
                if bytes > limit {
                    return Err(large_report());
                }
            }
        }
    }

    // Reconcile grouped non-blank keys: duplicate keys are ALWAYS grouped into Ambiguous before value comparison.
    let mut keyed_entries: Vec<ReconcileEntry> = Vec::with_capacity(group_order.len());
    for id in group_order {
        let (l_indices, r_indices) = std::mem::take(&mut group_rows[id]);
        if l_indices.len() > 1 || r_indices.len() > 1 {
            let mut l_locs = Vec::with_capacity(l_indices.len());
            let mut l_vals = Vec::with_capacity(l_indices.len());
            for &li in &l_indices {
                let row = &left.rows[li];
                l_locs.push(row_location("left", li, row, &left.sheet_name));
                l_vals.push(row_to_map(&left.headers, row));
            }

            let mut r_locs = Vec::with_capacity(r_indices.len());
            let mut r_vals = Vec::with_capacity(r_indices.len());
            for &ri in &r_indices {
                let row = &right.rows[ri];
                r_locs.push(row_location("right", ri, row, &right.sheet_name));
                r_vals.push(row_to_map(&right.headers, row));
            }

            let l_curr_col = currency_col.map(|(m, _, _)| m.left.as_str());
            let r_curr_col = currency_col.map(|(m, _, _)| m.right.as_str());
            let (left_amount, right_amount, group_cur, side_mixed) = if let Some((amt_map, _, _)) = amount_col {
                let (l_amt, l_cur) = summarize_side_amounts(&l_vals, &amt_map.left, l_curr_col, options);
                let (r_amt, r_cur) = summarize_side_amounts(&r_vals, &amt_map.right, r_curr_col, options);
                let combined = l_cur.combine(r_cur, options.require_matching_currency);
                let side_mixed = l_cur == GroupCurrency::Mixed || r_cur == GroupCurrency::Mixed;
                (l_amt, r_amt, combined, side_mixed)
            } else {
                let cur = consistent_row_currency(&l_vals, l_curr_col, &r_vals, r_curr_col, options);
                (None, None, cur, false)
            };
            let currency = if group_cur == GroupCurrency::Empty {
                consistent_row_currency(&l_vals, l_curr_col, &r_vals, r_curr_col, options)
                    .single()
                    .map(str::to_owned)
            } else {
                group_cur.single().map(str::to_owned)
            };
            let reason = if side_mixed {
                format!(
                    "Duplicate key ({} left, {} right); mixed currencies, no single group sum",
                    l_indices.len(),
                    r_indices.len()
                )
            } else if group_cur == GroupCurrency::Mixed {
                format!(
                    "Duplicate key ({} left, {} right); mixed currencies",
                    l_indices.len(),
                    r_indices.len()
                )
            } else {
                format!("Duplicate key ({} left, {} right)", l_indices.len(), r_indices.len())
            };
            let display_keys = l_indices
                .first()
                .map(|&li| raw_key_values(&left.rows[li], &key_mappings, true))
                .or_else(|| {
                    r_indices
                        .first()
                        .map(|&ri| raw_key_values(&right.rows[ri], &key_mappings, false))
                })
                .unwrap_or_default();

            keyed_entries.push(ReconcileEntry {
                id: String::new(),
                status: MatchStatus::Ambiguous,
                key_values: display_keys,
                left_rows: l_locs,
                right_rows: r_locs,
                left_values: l_vals,
                right_values: r_vals,
                diffs: Vec::new(),
                reason,
                currency,
                left_amount,
                right_amount,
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
    if keyed_entries
        .iter()
        .any(|e| e.status == MatchStatus::Invalid && e.reason == "Missing key value")
    {
        warnings.push(Warning::new(
            "missing_keys",
            "Rows with blank key values were marked invalid and not paired.",
        ));
    }

    if let Some(e) = keyed_entries
        .iter()
        .find(|e| e.status == MatchStatus::Invalid && e.reason != "Missing key value")
    {
        warnings.push(Warning::new(
            "unverified_cells",
            format!("Some rows could not be paired. {}", e.reason),
        ));
    }
    if mapped_cols.iter().any(|(m, _, _)| m.is_date) {
        warnings.extend(date_notes(left, right, &mapped_cols));
    }
    if let Some((_, li, ri)) = amount_col {
        warnings.extend(amount_notes(left, right, (li, ri)));
        warnings.extend(currency_notes(left, right, (li, ri), options));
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

fn find_or_insert_group(
    groups: &mut HashMap<Vec<String>, usize>,
    order: &mut Vec<usize>,
    rows: &mut Vec<(Vec<usize>, Vec<usize>)>,
    norm_keys: Vec<String>,
) -> usize {
    if let Some(&id) = groups.get(&norm_keys) {
        return id;
    }
    let id = rows.len();
    groups.insert(norm_keys, id);
    order.push(id);
    rows.push((Vec::new(), Vec::new()));
    id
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

fn rows_at<'a>(table: &'a DataTable, locations: &[RowLocation]) -> Result<Vec<&'a DataRow>> {
    locations
        .iter()
        .map(|l| {
            table
                .rows
                .get(l.row_index)
                .ok_or_else(|| FfError::invalid("a compared row is missing"))
        })
        .collect()
}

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
        let ours = rows_at(left, &entry.left_rows)?;
        let theirs = rows_at(right, &entry.right_rows)?;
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
                    let diffs = compare_pair_rows(row, theirs[j], &ctx);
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
            if budget == 0 {
                break;
            }
            for (j, other) in theirs.iter().enumerate() {
                if budget == 0 {
                    break;
                }
                if !free[j] {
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
                        (j, compare_pair_rows(ours[i], theirs[j], &ctx))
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
    let amount_mapping = report.options.mappings.iter().find(|m| m.is_amount).cloned();
    let currency_mapping = report.options.mappings.iter().find(|m| m.is_currency).cloned();
    if let Some(mapping) = amount_mapping {
        let l_curr = currency_mapping.as_ref().map(|m| m.left.as_str());
        let r_curr = currency_mapping.as_ref().map(|m| m.right.as_str());
        let options = &report.options;
        for entry in &mut report.entries {
            let (left_amt, left_cur) = summarize_side_amounts(&entry.left_values, &mapping.left, l_curr, options);
            let (right_amt, right_cur) = summarize_side_amounts(&entry.right_values, &mapping.right, r_curr, options);
            // A pair taken out of a repeated key comes without a currency when its group had several.
            let unsettled = entry.status == MatchStatus::Ambiguous || entry.currency.is_none();
            let currency = unsettled.then(|| {
                let combined = left_cur.combine(right_cur, options.require_matching_currency);
                if combined == GroupCurrency::Empty {
                    consistent_row_currency(&entry.left_values, l_curr, &entry.right_values, r_curr, options)
                        .single()
                        .map(str::to_owned)
                } else {
                    combined.single().map(str::to_owned)
                }
            });
            entry.left_amount = left_amt;
            entry.right_amount = right_amt;
            if let Some(curr) = currency {
                entry.currency = curr;
            }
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

/// Currency agreement across rows in a side or duplicate-key group, so conflicting currencies
/// are never summed together.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum GroupCurrency<'a> {
    Empty,
    Unlabeled,
    Single(&'a str),
    SingleWithUnlabeled(&'a str),
    Mixed,
}

impl<'a> GroupCurrency<'a> {
    fn push(self, eff: Option<&'a str>, require_matching: bool) -> Self {
        match (self, eff) {
            (Self::Mixed, _) => Self::Mixed,
            (Self::Empty, None) => Self::Unlabeled,
            (Self::Empty, Some(c)) => Self::Single(c),
            (Self::Unlabeled, None) => Self::Unlabeled,
            (Self::Unlabeled, Some(c)) => {
                if require_matching {
                    Self::Mixed
                } else {
                    Self::SingleWithUnlabeled(c)
                }
            }
            (Self::Single(a), Some(b)) if a == b => Self::Single(a),
            (Self::Single(_), Some(_)) => Self::Mixed,
            (Self::Single(a), None) => {
                if require_matching {
                    Self::Mixed
                } else {
                    Self::SingleWithUnlabeled(a)
                }
            }
            (Self::SingleWithUnlabeled(a), None) => Self::SingleWithUnlabeled(a),
            (Self::SingleWithUnlabeled(a), Some(b)) if a == b => Self::SingleWithUnlabeled(a),
            (Self::SingleWithUnlabeled(_), Some(_)) => Self::Mixed,
        }
    }

    fn combine(self, other: Self, require_matching: bool) -> Self {
        match (self, other) {
            (Self::Empty, x) | (x, Self::Empty) => x,
            (Self::Mixed, _) | (_, Self::Mixed) => Self::Mixed,
            (Self::Unlabeled, Self::Unlabeled) => Self::Unlabeled,
            (Self::Single(a), Self::Single(b)) if a == b => Self::Single(a),
            (Self::Single(a), Self::Unlabeled) | (Self::Unlabeled, Self::Single(a)) => {
                if require_matching {
                    Self::Mixed
                } else {
                    Self::SingleWithUnlabeled(a)
                }
            }
            (Self::SingleWithUnlabeled(a), Self::Unlabeled) | (Self::Unlabeled, Self::SingleWithUnlabeled(a)) => {
                Self::SingleWithUnlabeled(a)
            }
            (Self::SingleWithUnlabeled(a), Self::Single(b))
            | (Self::Single(b), Self::SingleWithUnlabeled(a))
            | (Self::SingleWithUnlabeled(a), Self::SingleWithUnlabeled(b))
                if a == b =>
            {
                Self::SingleWithUnlabeled(a)
            }
            _ => Self::Mixed,
        }
    }

    fn single(self) -> Option<&'a str> {
        match self {
            Self::Single(c) => Some(c),
            _ => None,
        }
    }
}

fn summarize_side_amounts<'a>(
    rows: &'a [BTreeMap<String, String>],
    amount_col: &str,
    currency_col: Option<&str>,
    options: &'a ReconcileOptions,
) -> (Option<String>, GroupCurrency<'a>) {
    let mut sum = Decimal::ZERO;
    let mut any = false;
    let mut overflow = false;
    let mut group_cur = GroupCurrency::Empty;
    for row in rows {
        if let Some(read) = row.get(amount_col).and_then(|s| read_amount(s)) {
            let eff = read.currency.or_else(|| row_currency(row, currency_col, options));
            group_cur = group_cur.push(eff, options.require_matching_currency);
            if group_cur != GroupCurrency::Mixed && !overflow {
                if let Some(next) = sum.checked_add(read.value) {
                    sum = next;
                    any = true;
                } else {
                    overflow = true;
                }
            }
        }
    }
    let total = if any && !overflow && group_cur != GroupCurrency::Mixed {
        Some(sum.format_fixed(2))
    } else {
        None
    };
    (total, group_cur)
}

fn consistent_row_currency<'a>(
    left_vals: &'a [BTreeMap<String, String>],
    left_col: Option<&str>,
    right_vals: &'a [BTreeMap<String, String>],
    right_col: Option<&str>,
    options: &'a ReconcileOptions,
) -> GroupCurrency<'a> {
    let mut cur = GroupCurrency::Empty;
    for row in left_vals {
        if let Some(c) = row_currency(row, left_col, options) {
            cur = cur.push(Some(c), options.require_matching_currency);
        }
    }
    for row in right_vals {
        if let Some(c) = row_currency(row, right_col, options) {
            cur = cur.push(Some(c), options.require_matching_currency);
        }
    }
    cur
}

fn currency_name<'a>(currency: Option<&'static str>, named: Option<&'a str>, separate: bool) -> &'a str {
    match currency {
        // A code is what the row itself says, so it comes before the column or the default.
        Some(code) if iso_code(code).is_some() && separate => code,
        // A sign that means more than one currency (such as $) must not be folded into a named
        // currency code like EUR.
        Some(sign) if iso_code(sign).is_none() => {
            if separate {
                sign
            } else {
                "UNSPECIFIED"
            }
        }
        _ => named.unwrap_or("UNSPECIFIED"),
    }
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
    let several = written.len() > 1;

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
            let mut add = |currency: &str, left: bool, d: Decimal| -> Result<()> {
                let acc = if let Some(acc) = by_currency.get_mut(currency) {
                    acc
                } else {
                    by_currency.entry(currency.to_owned()).or_default()
                };
                if left {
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
                } else {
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
                Ok(())
            };
            for vals in &entry.left_values {
                if let Some(read) = vals.get(&amt_map.left).and_then(|s| read_amount(s)) {
                    let named = row_currency(vals, currency_mapping.map(|m| m.left.as_str()), options);
                    let separate = several || all_written || named.is_some() || options.require_matching_currency;
                    let curr = currency_name(read.currency, named, separate);
                    add(curr, true, read.value)?;
                }
            }
            for vals in &entry.right_values {
                if let Some(read) = vals.get(&amt_map.right).and_then(|s| read_amount(s)) {
                    let named = row_currency(vals, currency_mapping.map(|m| m.right.as_str()), options);
                    let separate = several || all_written || named.is_some() || options.require_matching_currency;
                    let curr = currency_name(read.currency, named, separate);
                    add(curr, false, read.value)?;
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
        // Match header_index_map: if an un-normalized table repeats a header, keep the first column.
        map.entry(h.clone()).or_insert(val);
    }
    map
}

fn normalize_currency_label(raw: &str) -> Option<&str> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return None;
    }
    // Canonicalize recognized ISO codes and signs so summary buckets match pair comparisons.
    Some(named_currency(trimmed).unwrap_or(trimmed))
}

fn row_currency<'a>(
    vals: &'a BTreeMap<String, String>,
    currency_col: Option<&str>,
    options: &'a ReconcileOptions,
) -> Option<&'a str> {
    if let Some(col) = currency_col {
        if let Some(label) = vals.get(col).map(String::as_str).and_then(normalize_currency_label) {
            return Some(label);
        }
    }
    options.default_currency.as_deref().and_then(normalize_currency_label)
}

fn extract_row_currency(
    vals: &BTreeMap<String, String>,
    currency_col: Option<&str>,
    options: &ReconcileOptions,
) -> Option<String> {
    row_currency(vals, currency_col, options).map(str::to_owned)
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
    date_convention: &str,
) -> (Vec<String>, bool) {
    let mut norm_keys = Vec::with_capacity(key_mappings.len());
    let mut missing = false;
    for &(m, li, ri) in key_mappings {
        let idx = if is_left { li } else { ri };
        let raw = row.cells.get(idx).map(String::as_str).unwrap_or("");
        let norm = if m.is_date {
            // A date key is the calendar day it names, so the same text under two conventions
            // cannot join two different days and two spellings of one day do join.
            parse_date_to_iso(raw, date_convention).unwrap_or_else(|| normalize_text(raw, options))
        } else if m.is_phone && options.normalize_phone {
            normalize_phone(raw, options.default_country_code.as_deref())
        } else {
            normalize_text(raw, options)
        };
        if norm.is_empty() {
            missing = true;
        }
        norm_keys.push(norm);
    }
    (norm_keys, missing)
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
        Some((_, li, ri)) => text_eq(
            left_row.cells.get(li).map(String::as_str).unwrap_or(""),
            right_row.cells.get(ri).map(String::as_str).unwrap_or(""),
            options,
        ),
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
            let default_currency = options.default_currency.as_deref().and_then(named_currency);
            let left_fallback = column.and_then(|c| c.0).or(default_currency);
            let right_fallback = column.and_then(|c| c.1).or(default_currency);
            match (read(l_str), read(r_str)) {
                (Some(l), Some(r)) => {
                    let (ld, rd) = (l.value, r.value);
                    // USD 250 and EUR 250 are different sums of money. A currency column or the
                    // default currency speaks for a side that has no currency beside its amount.
                    let left_eff = l.currency.or(left_fallback);
                    let right_eff = r.currency.or(right_fallback);
                    let pair = (l.currency.or(r.currency.and(left_fallback)))
                        .zip(r.currency.or(l.currency.and(right_fallback)));
                    let differing = pair.filter(|(a, b)| a != b);
                    let one_sided_currency =
                        options.require_matching_currency && (left_eff.is_some() != right_eff.is_some());
                    if ld == rd && differing.is_none() && !one_sided_currency {
                        continue;
                    }
                    let within_tol = differing.is_none()
                        && !one_sided_currency
                        && (!options.require_matching_currency || currency_matches)
                        && amount_tolerance
                            .zip(ld.abs_diff(rd))
                            .is_some_and(|(tol, diff)| diff <= tol);
                    if within_tol {
                        continue;
                    }
                    let delta = rd
                        .checked_sub(ld)
                        .filter(|_| differing.is_none() && !one_sided_currency);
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
                    } else if one_sided_currency {
                        match (left_eff, right_eff) {
                            (Some(c), None) => format!("Left says {c}, right does not say which currency"),
                            (None, Some(c)) => format!("Right says {c}, left does not say which currency"),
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
                    if !text_eq(l_raw, r_raw, options) {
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
            let l_str = if options.trim { l_raw.trim() } else { l_raw };
            let r_str = if options.trim { r_raw.trim() } else { r_raw };
            match (
                parse_date_days(l_str, ctx.left_date_conv),
                parse_date_days(r_str, ctx.right_date_conv),
            ) {
                (Some(ld), Some(rd)) => {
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
                }
                (None, None) => {
                    let unresolved =
                        unresolved_date(l_raw, ctx.left_date_conv) || unresolved_date(r_raw, ctx.right_date_conv);
                    if unresolved || !text_eq(l_raw, r_raw, options) {
                        diffs.push(FieldDiff {
                            left_column: m.left.clone(),
                            right_column: m.right.clone(),
                            left_value: l_raw.to_owned(),
                            right_value: r_raw.to_owned(),
                            reason: if unresolved {
                                "Date order or value needs review".into()
                            } else {
                                "Date differs".into()
                            },
                            delta: None,
                        });
                    }
                }
                _ => {
                    diffs.push(FieldDiff {
                        left_column: m.left.clone(),
                        right_column: m.right.clone(),
                        left_value: l_raw.to_owned(),
                        right_value: r_raw.to_owned(),
                        reason: "Date differs".into(),
                        delta: None,
                    });
                }
            }
            continue;
        }

        if m.is_phone {
            let differs = if options.normalize_phone {
                normalize_phone(l_raw, options.default_country_code.as_deref())
                    != normalize_phone(r_raw, options.default_country_code.as_deref())
            } else {
                !text_eq(l_raw, r_raw, options)
            };
            if differs {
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

        if !text_eq(l_raw, r_raw, options) {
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

fn text_eq(a: &str, b: &str, options: &ReconcileOptions) -> bool {
    let a = if options.trim { a.trim() } else { a };
    let b = if options.trim { b.trim() } else { b };
    if a == b {
        return true;
    }
    options.ignore_case && a.to_lowercase() == b.to_lowercase()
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
    fn dotted_thousands_are_not_silently_reported_as_decimals() {
        let csv = "id,amount\na,1.234\nb,2.500\n";
        let report = compare(csv, csv);
        assert!(warned(&report, "possible_thousands_separator")
            .unwrap()
            .contains("left"));
        assert_eq!(report.summary.currency_totals[0].left_total, "3.734");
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

    #[test]
    fn explicit_currency_does_not_match_bare_amount_under_a_different_default_currency() {
        let mut options = base_options();
        options.default_currency = Some("EUR".into());
        let report = reconcile(
            &import_csv("id,amount\na,USD 250\nb,€250\nc,250\n", "left.csv"),
            &import_csv("id,amount\na,250\nb,250\nc,USD 250\n", "right.csv"),
            &options,
        )
        .unwrap();
        let entry = |key: &str| report.entries.iter().find(|e| e.key_values[0] == key).unwrap();

        assert_eq!(entry("a").status, MatchStatus::Changed);
        assert_eq!(entry("a").diffs.len(), 1);
        assert_eq!(entry("a").diffs[0].reason, "Currencies differ");
        assert_eq!(entry("a").diffs[0].delta, None);

        assert_eq!(entry("b").status, MatchStatus::Matched);
        assert!(entry("b").diffs.is_empty());

        assert_eq!(entry("c").status, MatchStatus::Changed);
        assert_eq!(entry("c").diffs.len(), 1);
        assert_eq!(entry("c").diffs[0].reason, "Currencies differ");
        assert_eq!(entry("c").diffs[0].delta, None);

        assert_eq!(
            buckets(&report),
            [("EUR", "500.00", "500.00"), ("USD", "250.00", "250.00")]
        );
    }

    #[test]
    fn mixed_inline_currency_signs_codes_and_unlabeled_amounts_are_not_silently_folded() {
        let left = import_csv("id,amount\n1,$100.00\n2,€100.00\n3,100.00\n", "left.csv");
        let right = import_csv("id,amount\n1,€100.00\n2,100.00\n3,$100.00\n", "right.csv");

        // 1. Default options: $ vs EUR is Changed, totals stay in separate buckets, and warnings
        // explain mixed, ambiguous, and unlabeled currencies.
        let default_opts = ReconcileOptions {
            default_currency: None,
            ..base_options()
        };
        let default_report = reconcile(&left, &right, &default_opts).unwrap();
        fn entry<'a>(r: &'a ReconcileReport, key: &str) -> &'a ReconcileEntry {
            r.entries.iter().find(|e| e.key_values[0] == key).unwrap()
        }

        assert_eq!(entry(&default_report, "1").status, MatchStatus::Changed);
        assert_eq!(
            entry(&default_report, "1").diffs[0].reason,
            "$ does not say which currency, so it is not taken as EUR"
        );
        assert_eq!(entry(&default_report, "1").diffs[0].delta, None);
        assert_eq!(
            buckets(&default_report),
            [
                ("$", "100.00", "100.00"),
                ("EUR", "100.00", "100.00"),
                ("UNSPECIFIED", "100.00", "100.00"),
            ]
        );
        assert!(warned(&default_report, "mixed_currencies").is_some());
        assert!(warned(&default_report, "ambiguous_currency").is_some());
        assert!(warned(&default_report, "unlabeled_currencies").is_some());

        // 2. require_matching_currency: inline currency vs unlabeled amount must NOT match.
        let strict_opts = ReconcileOptions {
            default_currency: None,
            require_matching_currency: true,
            ..base_options()
        };
        let strict_report = reconcile(&left, &right, &strict_opts).unwrap();
        assert_eq!(strict_report.summary.matched, 0);
        assert_eq!(strict_report.summary.changed, 3);
        assert_eq!(
            entry(&strict_report, "1").diffs[0].reason,
            "$ does not say which currency, so it is not taken as EUR"
        );
        assert_eq!(
            entry(&strict_report, "2").diffs[0].reason,
            "Left says EUR, right does not say which currency"
        );
        assert_eq!(entry(&strict_report, "2").diffs[0].delta, None);
        assert_eq!(
            entry(&strict_report, "3").diffs[0].reason,
            "Right says $, left does not say which currency"
        );
        assert_eq!(entry(&strict_report, "3").diffs[0].delta, None);
        assert_eq!(
            buckets(&strict_report),
            [
                ("$", "100.00", "100.00"),
                ("EUR", "100.00", "100.00"),
                ("UNSPECIFIED", "100.00", "100.00"),
            ]
        );
        for tot in &strict_report.summary.currency_totals {
            assert_eq!(tot.difference, "0.00");
            assert_eq!(tot.matched_total, "0.00");
            assert_eq!(tot.changed_left_total, "100.00");
            assert_eq!(tot.changed_right_total, "100.00");
        }
        assert!(warned(&strict_report, "mixed_currencies").is_some());
        assert!(warned(&strict_report, "ambiguous_currency").is_some());
        assert!(warned(&strict_report, "unlabeled_currencies").is_some());

        // 3. Explicit default_currency: Some("EUR"): $ must stay in its own "$" bucket and must
        // NEVER be folded into EUR.
        let eur_opts = ReconcileOptions {
            default_currency: Some("EUR".into()),
            ..base_options()
        };
        let eur_report = reconcile(&left, &right, &eur_opts).unwrap();
        assert_eq!(eur_report.summary.matched, 1);
        assert_eq!(eur_report.summary.changed, 2);
        assert_eq!(entry(&eur_report, "1").status, MatchStatus::Changed);
        assert_eq!(entry(&eur_report, "2").status, MatchStatus::Matched);
        assert_eq!(entry(&eur_report, "3").status, MatchStatus::Changed);
        assert_eq!(
            entry(&eur_report, "1").diffs[0].reason,
            "$ does not say which currency, so it is not taken as EUR"
        );
        assert_eq!(
            entry(&eur_report, "3").diffs[0].reason,
            "$ does not say which currency, so it is not taken as EUR"
        );
        assert_eq!(eur_report.summary.currency_totals.len(), 2);
        let dollar = &eur_report.summary.currency_totals[0];
        assert_eq!(dollar.currency, "$");
        assert_eq!(dollar.left_total, "100.00");
        assert_eq!(dollar.right_total, "100.00");
        assert_eq!(dollar.difference, "0.00");
        assert_eq!(dollar.matched_total, "0.00");
        assert_eq!(dollar.changed_left_total, "100.00");
        assert_eq!(dollar.changed_right_total, "100.00");
        let eur = &eur_report.summary.currency_totals[1];
        assert_eq!(eur.currency, "EUR");
        assert_eq!(eur.left_total, "200.00");
        assert_eq!(eur.right_total, "200.00");
        assert_eq!(eur.difference, "0.00");
        assert_eq!(eur.matched_total, "100.00");
        assert_eq!(eur.changed_left_total, "100.00");
        assert_eq!(eur.changed_right_total, "100.00");
        assert!(warned(&eur_report, "mixed_currencies").is_some());
        assert!(warned(&eur_report, "ambiguous_currency").is_some());

        // Exports reflect the exact same buckets and warnings.
        let json = crate::data::export::export_json(&eur_report).unwrap();
        let parsed: serde_json::Value = serde_json::from_str(&json).unwrap();
        assert_eq!(parsed["totals"].as_array().unwrap().len(), 2);
        assert_eq!(parsed["totals"][0]["currency"], "$");
        assert_eq!(parsed["totals"][0]["leftTotal"], "100.00");
        assert_eq!(parsed["totals"][1]["currency"], "EUR");
        assert_eq!(parsed["totals"][1]["leftTotal"], "200.00");
        let csv = crate::data::export::export_csv_exceptions(&strict_report);
        assert_eq!(csv.lines().count(), 4); // header + 3 changed rows
    }

    fn with_date_convention(mut table: DataTable, convention: &str) -> DataTable {
        table.date_convention = convention.to_owned();
        table
    }

    fn date_options(key: bool) -> ReconcileOptions {
        let mut mappings = Vec::new();
        if !key {
            mappings.push(ColumnMapping {
                left: "id".into(),
                right: "id".into(),
                is_key: true,
                is_amount: false,
                is_date: false,
                is_currency: false,
                is_phone: false,
            });
        }
        mappings.push(ColumnMapping {
            left: "day".into(),
            right: "day".into(),
            is_key: key,
            is_amount: false,
            is_date: true,
            is_currency: false,
            is_phone: false,
        });
        ReconcileOptions {
            version: 1,
            mappings,
            ..Default::default()
        }
    }

    #[test]
    fn dates_are_compared_as_calendar_days_using_each_sides_convention() {
        let left = with_date_convention(import_csv("id,day\n1,01/02/2025\n2,01/02/2025\n", "left.csv"), "dmy");
        let right = with_date_convention(import_csv("id,day\n1,01/02/2025\n2,2025-02-01\n", "right.csv"), "mdy");
        let mut options = date_options(false);
        // Row 1 is written the same way but is 1 February on the left and 2 January on the right.
        // Row 2 is written differently and is the same calendar day.
        let report = reconcile(&left, &right, &options).unwrap();
        assert_eq!(report.summary.matched, 1);
        assert_eq!(report.summary.changed, 1);
        assert_eq!(report.summary.left_only, 0);
        assert_eq!(report.summary.right_only, 0);
        let one = report.entries.iter().find(|e| e.key_values[0] == "1").unwrap();
        assert_eq!(one.status, MatchStatus::Changed);
        assert_eq!(one.diffs[0].delta.as_deref(), Some("-30d"));
        let two = report.entries.iter().find(|e| e.key_values[0] == "2").unwrap();
        assert_eq!(two.status, MatchStatus::Matched);

        // An ISO date has one meaning even when a side uses another day/month order.
        let right_dmy = with_date_convention(import_csv("id,day\n1,2025-02-01\n2,2025-02-01\n", "r.csv"), "dmy");
        options = date_options(false);
        let report = reconcile(&left, &right_dmy, &options).unwrap();
        assert_eq!(report.summary.matched, 2);
        assert_eq!(report.summary.changed, 0);
    }

    #[test]
    fn date_keys_match_only_the_same_calendar_day() {
        let left = with_date_convention(import_csv("day\n01/02/2025\n", "left.csv"), "dmy");
        let right = with_date_convention(import_csv("day\n01/02/2025\n", "right.csv"), "mdy");
        let options = date_options(true);
        let report = reconcile(&left, &right, &options).unwrap();
        assert_eq!(report.summary.matched, 0);
        assert_eq!(report.summary.left_only, 1);
        assert_eq!(report.summary.right_only, 1);

        let same_day = with_date_convention(import_csv("day\n2025-02-01\n", "right.csv"), "ymd");
        let report = reconcile(&left, &same_day, &options).unwrap();
        assert_eq!(report.summary.matched, 1);
        assert_eq!(report.entries[0].key_values, vec!["01/02/2025"]);
    }

    #[test]
    fn an_explicit_ymd_convention_does_not_silently_read_a_day_first_date() {
        let left = with_date_convention(import_csv("id,day\n1,14/03/2025\n", "left.csv"), "ymd");
        let right = with_date_convention(import_csv("id,day\n1,2025-03-14\n", "right.csv"), "ymd");
        let report = reconcile(&left, &right, &date_options(false)).unwrap();
        assert_eq!(report.summary.matched, 0);
        assert_eq!(report.summary.changed, 1);
        assert_eq!(report.entries[0].diffs[0].reason, "Date differs");
    }

    #[test]
    fn opposite_date_conventions_make_the_same_slash_date_two_days_in_both_orders() {
        // 03/04/2026 is 3 April under day-first and 4 March under month-first.
        let left = with_date_convention(import_csv("id,day\n1,03/04/2026\n", "left.csv"), "dmy");
        let right = with_date_convention(import_csv("id,day\n1,03/04/2026\n", "right.csv"), "mdy");
        let options = date_options(false);
        let report = reconcile(&left, &right, &options).unwrap();
        assert_eq!(report.summary.matched, 0);
        assert_eq!(report.summary.changed, 1);
        assert_eq!(report.entries[0].status, MatchStatus::Changed);
        assert_eq!(report.entries[0].diffs[0].reason, "Date differs");
        assert_eq!(report.entries[0].diffs[0].delta.as_deref(), Some("-30d"));
        assert!(warned(&report, "unreadable_dates").is_none());

        let reversed = reconcile(&right, &left, &options).unwrap();
        assert_eq!(reversed.summary.matched, 0);
        assert_eq!(reversed.summary.changed, 1);
        assert_eq!(reversed.entries[0].diffs[0].delta.as_deref(), Some("30d"));
    }

    #[test]
    fn iso_dates_equal_the_same_day_first_date_in_both_input_orders() {
        let day_first = with_date_convention(import_csv("id,day\n1,25/04/2026\n", "slash.csv"), "dmy");
        let iso = with_date_convention(import_csv("id,day\n1,2026-04-25\n", "iso.csv"), "dmy");
        let options = date_options(false);
        for (left, right) in [(&day_first, &iso), (&iso, &day_first)] {
            let report = reconcile(left, right, &options).unwrap();
            assert_eq!(report.summary.matched, 1);
            assert_eq!(report.summary.changed, 0);
            assert!(report.entries[0].diffs.is_empty());
            assert!(warned(&report, "unreadable_dates").is_none());
        }

        // The same equivalence holds when the date itself is the row key.
        let day_first_key = with_date_convention(import_csv("day\n25/04/2026\n", "slash.csv"), "dmy");
        let iso_key = with_date_convention(import_csv("day\n2026-04-25\n", "iso.csv"), "dmy");
        let key_options = date_options(true);
        for (left, right) in [(&day_first_key, &iso_key), (&iso_key, &day_first_key)] {
            let report = reconcile(left, right, &key_options).unwrap();
            assert_eq!(report.summary.matched, 1);
            assert_eq!(report.summary.left_only, 0);
            assert_eq!(report.summary.right_only, 0);
        }
    }

    #[test]
    fn ambiguous_or_strict_invalid_dates_are_reported_and_not_guessed() {
        // Identical ambiguous text does not establish that the two calendar days agree.
        let auto_left = with_date_convention(import_csv("id,day\n1,03/04/2026\n", "left.csv"), "auto");
        let auto_right = with_date_convention(import_csv("id,day\n1,03/04/2026\n", "right.csv"), "auto");
        let auto_same = reconcile(&auto_left, &auto_right, &date_options(false)).unwrap();
        assert_eq!(auto_same.entries[0].status, MatchStatus::Changed);
        assert_eq!(auto_same.entries[0].diffs[0].reason, "Date order or value needs review");
        let labels = import_csv("id,day\n1,pending\n", "labels.csv");
        assert_eq!(
            reconcile(&labels, &labels, &date_options(false))
                .unwrap()
                .summary
                .matched,
            1
        );
        let auto_note = warned(&auto_same, "unreadable_dates").expect("ambiguous auto dates are reported");
        assert!(auto_note.contains("03/04/2026"), "{auto_note}");
        assert!(auto_note.contains("left row 2"), "{auto_note}");

        // An ambiguous auto date does not join an ISO date that could be one of its two days.
        let auto_iso = with_date_convention(import_csv("id,day\n1,2026-04-03\n", "right.csv"), "dmy");
        let auto_vs_iso = reconcile(&auto_left, &auto_iso, &date_options(false)).unwrap();
        assert_eq!(auto_vs_iso.summary.changed, 1);
        assert_eq!(auto_vs_iso.entries[0].diffs[0].reason, "Date differs");
        assert_eq!(auto_vs_iso.entries[0].diffs[0].delta, None);
        assert!(warned(&auto_vs_iso, "unreadable_dates").is_some());

        // A strict ymd convention refuses a day-first slash date and says so.
        let ymd_left = with_date_convention(import_csv("id,day\n1,25/04/2026\n", "left.csv"), "ymd");
        let ymd_right = with_date_convention(import_csv("id,day\n1,2026-04-25\n", "right.csv"), "ymd");
        let ymd = reconcile(&ymd_left, &ymd_right, &date_options(false)).unwrap();
        assert_eq!(ymd.summary.changed, 1);
        let ymd_note = warned(&ymd, "unreadable_dates").expect("wrong-order slash date is reported");
        assert!(ymd_note.contains("25/04/2026"), "{ymd_note}");

        // An impossible day-first calendar date is not read as a date.
        let invalid = with_date_convention(import_csv("id,day\n1,31/02/2026\n", "left.csv"), "dmy");
        let march = with_date_convention(import_csv("id,day\n1,2026-03-03\n", "right.csv"), "dmy");
        let invalid_report = reconcile(&invalid, &march, &date_options(false)).unwrap();
        assert_eq!(invalid_report.summary.changed, 1);
        let invalid_note = warned(&invalid_report, "unreadable_dates").expect("invalid date is reported");
        assert!(invalid_note.contains("31/02/2026"), "{invalid_note}");

        // Date keys that fail to parse are reported too, never silently assigned a day.
        let key_left = with_date_convention(import_csv("day\n03/04/2026\n", "left.csv"), "auto");
        let key_right = with_date_convention(import_csv("day\n03/04/2026\n", "right.csv"), "auto");
        let key_report = reconcile(&key_left, &key_right, &date_options(true)).unwrap();
        assert_eq!(key_report.summary.matched, 0);
        assert_eq!(
            (
                key_report.summary.invalid_left_rows,
                key_report.summary.invalid_right_rows
            ),
            (1, 1)
        );
        assert!(warned(&key_report, "unreadable_dates").is_some());
    }

    #[test]
    fn date_conventions_flow_from_import_metadata_through_transform_and_reconcile() {
        let imported = |csv: &str, convention: &str| {
            import_bytes(
                csv.as_bytes(),
                "days.csv",
                &DataImportOptions {
                    has_header: true,
                    date_convention: Some(convention.into()),
                    ..Default::default()
                },
            )
            .unwrap()
        };
        let left = imported("id,day\n1,25/04/2026\n2,03/04/2026\n", "dmy");
        assert_eq!(left.date_convention, "dmy");
        assert_eq!(left.columns[1].inferred, ff_core::DataCellType::Date);
        assert_eq!(left.rows[0].cells[1], "25/04/2026");
        assert_eq!(left.rows[1].cells[1], "03/04/2026");

        let right = imported("id,day\n1,2026-04-25\n2,2026-04-03\n", "ymd");
        assert_eq!(right.date_convention, "ymd");
        assert_eq!(right.columns[1].inferred, ff_core::DataCellType::Date);

        // Import metadata preserves each side's convention and both input orders reconcile.
        let direct = reconcile(&left, &right, &date_options(false)).unwrap();
        assert_eq!(direct.summary.matched, 2);
        assert_eq!(direct.summary.changed, 0);
        let swapped = reconcile(&right, &left, &date_options(false)).unwrap();
        assert_eq!(swapped.summary.matched, 2);
        assert_eq!(swapped.summary.changed, 0);

        // Normalizing the day-first table to ISO keeps its metadata and joins the ISO table.
        let normalized = crate::data::transform::apply_transform(
            &left,
            &ff_core::TransformStep::NormalizeDate {
                column: "day".into(),
                input_convention: "dmy".into(),
            },
            None,
        )
        .unwrap();
        assert_eq!(normalized.date_convention, "ymd");
        assert_eq!(normalized.rows[0].cells[1], "2026-04-25");
        assert_eq!(normalized.rows[1].cells[1], "2026-04-03");
        assert_eq!(normalized.columns[1].inferred, ff_core::DataCellType::Date);
        let after = reconcile(&normalized, &right, &date_options(false)).unwrap();
        assert_eq!(after.summary.matched, 2);
        assert_eq!(after.summary.changed, 0);
    }

    #[test]
    fn ambiguous_comma_amounts_are_not_read_as_decimal_points() {
        let report = compare(
            "id,amount\na,\"13,734\"\nb,\"13,734.00\"\nc,\"1,234.00\"\nd,\"13,734,123.45\"\n",
            "id,amount\na,13.734\nb,13734\nc,1234\nd,13734123.45\n",
        );
        let entry = |key: &str| report.entries.iter().find(|e| e.key_values[0] == key).unwrap();
        assert_eq!(entry("a").status, MatchStatus::Changed);
        assert_eq!(entry("a").left_amount, None);
        assert_eq!(entry("a").right_amount.as_deref(), Some("13.734"));
        assert_eq!(entry("b").status, MatchStatus::Matched);
        assert_eq!(entry("c").status, MatchStatus::Matched);
        assert_eq!(entry("d").status, MatchStatus::Matched);
        let total = &report.summary.currency_totals[0];
        assert_eq!(total.left_total, "13749091.45");
        assert_eq!(total.right_total, "13749105.184");
        assert_eq!(total.difference, "13.734");
        let said = warned(&report, "unreadable_amounts").unwrap();
        assert!(said.contains("left row 2"), "{said}");
    }

    #[test]
    fn large_identifiers_and_high_precision_amounts_stay_exact() {
        let report = compare(
            "id,amount\n12345678901234567890,12345678901234567890.123456\n12345678901234567891,0.000001\n",
            "id,amount\n12345678901234567890,12345678901234567890.123456\n12345678901234567891,0.000002\n",
        );
        let matched = report
            .entries
            .iter()
            .find(|e| e.key_values[0] == "12345678901234567890")
            .unwrap();
        assert_eq!(matched.status, MatchStatus::Matched);
        let changed = report
            .entries
            .iter()
            .find(|e| e.key_values[0] == "12345678901234567891")
            .unwrap();
        assert_eq!(changed.diffs[0].delta.as_deref(), Some("0.000001"));
        let total = &report.summary.currency_totals[0];
        assert_eq!(total.left_total, "12345678901234567890.123457");
        assert_eq!(total.right_total, "12345678901234567890.123458");
        assert_eq!(total.difference, "0.000001");
    }

    fn generated_comparison_table(rows: usize, right: bool) -> DataTable {
        let headers = vec!["id".to_owned(), "amount".to_owned()];
        let mut data = Vec::with_capacity(rows * 9 / 10);
        for i in 0..rows {
            let bucket = i % 100;
            let included = if right {
                !(10..20).contains(&bucket)
            } else {
                !(20..30).contains(&bucket)
            };
            if !included {
                continue;
            }
            let amount = if right && bucket < 10 { "1.01" } else { "1.00" };
            data.push(DataRow {
                source_row: i + 2,
                cells: vec![format!("{i:020}"), amount.to_owned()],
                formulas: Vec::new(),
                doubtful: Vec::new(),
            });
        }
        let columns = crate::data::transform::infer_columns(&headers, &data, "ymd");
        DataTable {
            source_name: if right { "right.csv" } else { "left.csv" }.into(),
            source_kind: ff_core::DataSourceKind::Csv,
            sheet_name: None,
            available_sheets: Vec::new(),
            delimiter: Some(','),
            encoding: "utf-8".into(),
            date_convention: "ymd".into(),
            headers,
            columns,
            rows: data,
            warnings: Vec::new(),
        }
    }

    fn check_generated_comparison(rows: usize) {
        let left = generated_comparison_table(rows, false);
        let right = generated_comparison_table(rows, true);
        let report = reconcile(&left, &right, &base_options()).unwrap();
        drop(left);
        drop(right);
        let matched = rows * 7 / 10;
        let changed = rows / 10;
        let each_only = rows / 10;
        assert_eq!(report.summary.left_total_rows, rows * 9 / 10);
        assert_eq!(report.summary.right_total_rows, rows * 9 / 10);
        assert_eq!(report.summary.left_accounted_rows, rows * 9 / 10);
        assert_eq!(report.summary.right_accounted_rows, rows * 9 / 10);
        assert_eq!(report.summary.matched, matched);
        assert_eq!(report.summary.changed, changed);
        assert_eq!(report.summary.left_only, each_only);
        assert_eq!(report.summary.right_only, each_only);
        assert_eq!(report.summary.ambiguous_groups, 0);
        assert_eq!(report.summary.invalid_left_rows, 0);
        assert_eq!(report.summary.invalid_right_rows, 0);
        assert_eq!(report.entries.len(), rows);
        assert_eq!(report.entries[0].key_values, vec![format!("{:020}", 0)]);
        // Every entry's status and amounts follow the known bucket pattern.
        assert_eq!(report.entries.first().unwrap().key_values[0], format!("{:020}", 0));
        assert_eq!(
            report.entries.last().unwrap().key_values[0],
            format!("{:020}", rows - 71)
        );
        assert_eq!(report.entries.last().unwrap().status, MatchStatus::RightOnly);
        for entry in &report.entries {
            let key: usize = entry.key_values[0].parse().unwrap();
            let bucket = key % 100;
            let expected = if bucket < 10 {
                MatchStatus::Changed
            } else if bucket < 20 {
                MatchStatus::LeftOnly
            } else if bucket < 30 {
                MatchStatus::RightOnly
            } else {
                MatchStatus::Matched
            };
            assert_eq!(entry.status, expected, "row {key}");
            assert_eq!(entry.currency.as_deref(), Some("USD"), "row {key}");
            match expected {
                MatchStatus::Changed => {
                    assert_eq!(entry.left_amount.as_deref(), Some("1.00"), "row {key}");
                    assert_eq!(entry.right_amount.as_deref(), Some("1.01"), "row {key}");
                    assert_eq!(entry.diffs.len(), 1, "row {key}");
                    assert_eq!(entry.diffs[0].delta.as_deref(), Some("0.01"), "row {key}");
                }
                MatchStatus::LeftOnly => {
                    assert_eq!(entry.left_amount.as_deref(), Some("1.00"), "row {key}");
                    assert_eq!(entry.right_amount, None, "row {key}");
                }
                MatchStatus::RightOnly => {
                    assert_eq!(entry.left_amount, None, "row {key}");
                    assert_eq!(entry.right_amount.as_deref(), Some("1.00"), "row {key}");
                }
                MatchStatus::Matched => {
                    assert_eq!(entry.left_amount.as_deref(), Some("1.00"), "row {key}");
                    assert_eq!(entry.right_amount.as_deref(), Some("1.00"), "row {key}");
                    assert!(entry.diffs.is_empty(), "row {key}");
                }
                _ => unreachable!(),
            }
        }
        let total = &report.summary.currency_totals[0];
        let left_cents = (rows * 9 / 10) * 100;
        let right_cents = matched * 100 + changed * 101 + each_only * 100;
        let money = |cents: usize| format!("{}.{:02}", cents / 100, cents % 100);
        assert_eq!(total.currency, "USD");
        assert_eq!(total.left_total, money(left_cents));
        assert_eq!(total.right_total, money(right_cents));
        assert_eq!(total.difference, money(right_cents - left_cents));

        // The exported exceptions carry the same known statuses and amounts, one row per entry.
        let csv = crate::data::export::export_csv_exceptions(&report);
        let exported = import_bytes(
            csv.as_bytes(),
            "exceptions.csv",
            &DataImportOptions {
                has_header: true,
                ..Default::default()
            },
        )
        .unwrap();
        assert_eq!(exported.rows.len(), rows * 3 / 10);
        assert_eq!(exported.headers[1], "Status");
        for row in &exported.rows {
            let status = row.cells[1].as_str();
            let key: usize = row.cells[2].parse().unwrap();
            let bucket = key % 100;
            let (want, left_amount, right_amount) = if bucket < 10 {
                ("changed", "1.00", "1.01")
            } else if bucket < 20 {
                ("left-only", "1.00", "")
            } else {
                ("right-only", "", "1.00")
            };
            assert_eq!(status, want, "row {key}");
            assert_eq!(row.cells[6], left_amount, "row {key}");
            assert_eq!(row.cells[7], right_amount, "row {key}");
            if want == "changed" {
                assert!(row.cells[9].contains("delta 0.01"), "row {key}: {}", row.cells[9]);
            }
        }
        drop(exported);
        // The JSON export keeps every entry and the same totals without building another huge tree.
        let json = crate::data::export::export_json(&report).unwrap();
        if rows <= 1_000 {
            let value: serde_json::Value = serde_json::from_str(&json).unwrap();
            assert_eq!(value["summary"]["matched"].as_u64(), Some(matched as u64));
            assert_eq!(value["entries"].as_array().unwrap().len(), rows);
            assert_eq!(
                value["totals"][0]["leftTotal"].as_str(),
                Some(money(left_cents).as_str())
            );
            assert_eq!(
                value["totals"][0]["rightTotal"].as_str(),
                Some(money(right_cents).as_str())
            );
            assert_eq!(
                value["totals"][0]["difference"].as_str(),
                Some(money(right_cents - left_cents).as_str())
            );
            assert_eq!(value["warnings"].as_array().unwrap().len(), 0);
        } else {
            assert!(json.contains("\"leftSource\": \"left.csv\""));
            assert_eq!(json.matches("\"id\": \"entry-").count(), rows);
            assert_eq!(json.matches("\"status\": \"matched\"").count(), matched);
            assert_eq!(json.matches("\"status\": \"changed\"").count(), changed);
            assert_eq!(json.matches("\"status\": \"left-only\"").count(), each_only);
            assert_eq!(json.matches("\"status\": \"right-only\"").count(), each_only);
            assert!(json.contains(&format!("\"leftTotal\": \"{}\"", money(left_cents))));
            assert!(json.contains(&format!("\"rightTotal\": \"{}\"", money(right_cents))));
            assert!(json.contains(&format!("\"difference\": \"{}\"", money(right_cents - left_cents))));
            assert!(json.contains("\"warnings\": []"));
        }
    }

    #[test]
    fn oversized_reports_fail_before_sending_and_small_reports_retain_all_values() {
        let l = generated_comparison_table(1000, false);
        let r = generated_comparison_table(1000, true);
        let opts = base_options();
        let report = reconcile(&l, &r, &opts).unwrap();
        let bytes = serde_json::to_vec(&report).unwrap().len();
        for limit in [100, bytes - 1] {
            let err = compare_for_worker(&l, &r, &opts, limit).unwrap_err();
            assert!(format!("{err:?}").contains("64 MiB"));
        }
        assert_eq!(compare_for_worker(&l, &r, &opts, bytes).unwrap(), report);
    }

    #[test]
    fn one_thousand_row_comparison_matches_known_answers() {
        check_generated_comparison(1_000);
    }

    #[test]
    fn one_hundred_thousand_row_comparison_matches_known_answers() {
        check_generated_comparison(100_000);
    }

    fn generated_date_table(rows: usize, convention: &str, day_first: bool) -> DataTable {
        let headers = vec!["id".to_owned(), "day".to_owned()];
        let mut data = Vec::with_capacity(rows);
        for i in 0..rows {
            let day = match (day_first, i % 4) {
                (true, 0) => "25/04/2026",
                (false, 0) => "2026-04-25",
                (true, 1 | 2) => "03/04/2026",
                (false, 1) => "03/04/2026",
                (false, 2) => "2026-04-03",
                (true, _) => "31/02/2026",
                (false, _) => "2026-03-03",
            };
            data.push(DataRow {
                source_row: i + 2,
                cells: vec![format!("{i:06}"), day.to_owned()],
                formulas: Vec::new(),
                doubtful: Vec::new(),
            });
        }
        let columns = headers
            .iter()
            .enumerate()
            .map(|(index, name)| ff_core::DataColumnMeta {
                index,
                name: name.clone(),
                inferred: if index == 1 {
                    ff_core::DataCellType::Date
                } else {
                    ff_core::DataCellType::Text
                },
                empty_count: 0,
                has_leading_zeros: index == 0,
                has_long_digits: false,
            })
            .collect();
        DataTable {
            source_name: if day_first { "dmy.csv" } else { "mdy.csv" }.into(),
            source_kind: ff_core::DataSourceKind::Csv,
            sheet_name: None,
            available_sheets: Vec::new(),
            delimiter: Some(','),
            encoding: "utf-8".into(),
            date_convention: convention.into(),
            headers,
            columns,
            rows: data,
            warnings: Vec::new(),
        }
    }

    fn check_generated_date_comparison(rows: usize) {
        let dmy = generated_date_table(rows, "dmy", true);
        let mdy = generated_date_table(rows, "mdy", false);
        // Both input orders: day-first left / month-first right, then the reverse.
        for (left, right, reverse) in [(&dmy, &mdy, false), (&mdy, &dmy, true)] {
            let report = reconcile(left, right, &date_options(false)).unwrap();
            assert_eq!(report.summary.left_total_rows, rows);
            assert_eq!(report.summary.right_total_rows, rows);
            assert_eq!(report.summary.matched, rows / 2);
            assert_eq!(report.summary.changed, rows / 2);
            assert_eq!(report.summary.left_only, 0);
            assert_eq!(report.summary.right_only, 0);
            assert_eq!(report.entries.len(), rows);
            let note = warned(&report, "unreadable_dates").expect("invalid dates are reported");
            assert!(note.starts_with(&format!("{} ", rows / 4)), "{note}");
            assert!(note.contains("31/02/2026"), "{note}");

            for (i, entry) in report.entries.iter().enumerate() {
                assert_eq!(entry.key_values, vec![format!("{i:06}")], "row {i}");
                match i % 4 {
                    0 | 2 => {
                        assert_eq!(entry.status, MatchStatus::Matched, "row {i}");
                        assert!(entry.diffs.is_empty(), "row {i}");
                    }
                    1 => {
                        assert_eq!(entry.status, MatchStatus::Changed, "row {i}");
                        assert_eq!(entry.diffs[0].reason, "Date differs", "row {i}");
                        let delta = if reverse { "30d" } else { "-30d" };
                        assert_eq!(entry.diffs[0].delta.as_deref(), Some(delta), "row {i}");
                    }
                    _ => {
                        assert_eq!(entry.status, MatchStatus::Changed, "row {i}");
                        assert_eq!(entry.diffs[0].reason, "Date differs", "row {i}");
                        assert_eq!(entry.diffs[0].delta, None, "row {i}");
                    }
                }
            }
            drop(report);
        }
    }

    #[test]
    fn one_thousand_row_date_comparison_matches_calendar_semantics_in_both_orders() {
        check_generated_date_comparison(1_000);
    }

    #[test]
    fn one_hundred_thousand_row_date_comparison_matches_calendar_semantics_in_both_orders() {
        check_generated_date_comparison(100_000);
    }

    #[test]
    fn single_tagged_currency_vs_unlabeled_stays_separate_when_matching_is_required() {
        let strict = ReconcileOptions {
            default_currency: None,
            require_matching_currency: true,
            ..base_options()
        };
        for (left, right, label, reason) in [
            (
                "id,amount\na,USD 250\n",
                "id,amount\na,250\n",
                "USD",
                "Left says USD, right does not say which currency",
            ),
            (
                "id,amount\na,250\n",
                "id,amount\na,USD 250\n",
                "USD",
                "Right says USD, left does not say which currency",
            ),
            (
                "id,amount\na,$100\n",
                "id,amount\na,100\n",
                "$",
                "Left says $, right does not say which currency",
            ),
            (
                "id,amount\na,100\n",
                "id,amount\na,$100\n",
                "$",
                "Right says $, left does not say which currency",
            ),
        ] {
            let report = reconcile(&import_csv(left, "l.csv"), &import_csv(right, "r.csv"), &strict).unwrap();
            assert_eq!(report.summary.matched, 0, "{left} vs {right}");
            assert_eq!(report.summary.changed, 1, "{left} vs {right}");
            assert_eq!(report.entries[0].diffs[0].reason, reason);
            assert_eq!(report.entries[0].diffs[0].delta, None);
            assert_eq!(
                report.summary.currency_totals.len(),
                2,
                "{:?}",
                report.summary.currency_totals
            );
            let tagged = report
                .summary
                .currency_totals
                .iter()
                .find(|t| t.currency == label)
                .unwrap();
            let unspec = report
                .summary
                .currency_totals
                .iter()
                .find(|t| t.currency == "UNSPECIFIED")
                .unwrap();
            assert_ne!(tagged.difference, "0.00");
            assert_ne!(unspec.difference, "0.00");
        }
    }

    #[test]
    fn duplicate_key_groups_never_sum_across_conflicting_currencies() {
        let base_no_default = ReconcileOptions {
            default_currency: None,
            ..base_options()
        };

        // 1. Conflicting ISO currencies inside one duplicate-key group (USD + EUR on left, USD on right).
        let mut mixed_iso = reconcile(
            &import_csv("id,amount\nK1,USD 100.00\nK1,EUR 50.00\n", "l.csv"),
            &import_csv("id,amount\nK1,USD 100.00\n", "r.csv"),
            &base_no_default,
        )
        .unwrap();
        let k1 = &mixed_iso.entries[0];
        assert_eq!(k1.status, MatchStatus::Ambiguous);
        assert_eq!(k1.left_amount, None);
        assert_eq!(k1.right_amount.as_deref(), Some("100.00"));
        assert_eq!(k1.currency, None);
        assert!(k1.reason.contains("Duplicate key (2 left, 1 right)"), "{}", k1.reason);
        assert!(k1.reason.contains("mixed currencies"), "{}", k1.reason);
        assert_eq!(
            buckets(&mixed_iso),
            [("EUR", "50.00", "0.00"), ("USD", "100.00", "100.00")]
        );
        // Settling an unresolved mixed group preserves None instead of summing across currencies.
        settle(&mut mixed_iso).unwrap();
        assert_eq!(mixed_iso.entries[0].left_amount, None);
        assert_eq!(mixed_iso.entries[0].right_amount.as_deref(), Some("100.00"));
        assert_eq!(mixed_iso.entries[0].currency, None);
        assert_eq!(
            buckets(&mixed_iso),
            [("EUR", "50.00", "0.00"), ("USD", "100.00", "100.00")]
        );

        // A pair that a review takes out of the group says its own currency again.
        let entry = &mut mixed_iso.entries[0];
        entry.status = MatchStatus::Matched;
        entry.left_values.truncate(1);
        entry.left_rows.truncate(1);
        settle(&mut mixed_iso).unwrap();
        assert_eq!(mixed_iso.entries[0].currency.as_deref(), Some("USD"));

        // 2. Ambiguous sign "$" mixed with ISO code "USD" inside one duplicate-key group.
        let sign_mix = reconcile(
            &import_csv("id,amount\nK2,USD 100.00\nK2,$50.00\n", "l.csv"),
            &import_csv("id,amount\nK2,USD 150.00\n", "r.csv"),
            &base_no_default,
        )
        .unwrap();
        assert_eq!(sign_mix.entries[0].status, MatchStatus::Ambiguous);
        assert_eq!(sign_mix.entries[0].left_amount, None);
        assert_eq!(sign_mix.entries[0].right_amount.as_deref(), Some("150.00"));
        assert_eq!(sign_mix.entries[0].currency, None);
        assert!(sign_mix.entries[0].reason.contains("mixed currencies"));
        assert_eq!(
            buckets(&sign_mix),
            [("$", "50.00", "0.00"), ("USD", "100.00", "150.00")]
        );

        // 3. Tagged currency + unlabeled amount when matching currency is required.
        let strict = ReconcileOptions {
            default_currency: None,
            require_matching_currency: true,
            ..base_options()
        };
        let strict_mix = reconcile(
            &import_csv("id,amount\nK3,USD 100.00\nK3,50.00\n", "l.csv"),
            &import_csv("id,amount\nK3,USD 150.00\n", "r.csv"),
            &strict,
        )
        .unwrap();
        assert_eq!(strict_mix.entries[0].status, MatchStatus::Ambiguous);
        assert_eq!(strict_mix.entries[0].left_amount, None);
        assert_eq!(strict_mix.entries[0].right_amount.as_deref(), Some("150.00"));
        assert_eq!(strict_mix.entries[0].currency, None);
        assert_eq!(
            buckets(&strict_mix),
            [("UNSPECIFIED", "50.00", "0.00"), ("USD", "100.00", "150.00")]
        );

        // 4. Consistent single-currency duplicate-key group still reports the group sum and currency.
        let same_cur = reconcile(
            &import_csv("id,amount\nK4,USD 100.00\nK4,USD 50.00\n", "l.csv"),
            &import_csv("id,amount\nK4,USD 150.00\n", "r.csv"),
            &base_no_default,
        )
        .unwrap();
        assert_eq!(same_cur.entries[0].status, MatchStatus::Ambiguous);
        assert_eq!(same_cur.entries[0].left_amount.as_deref(), Some("150.00"));
        assert_eq!(same_cur.entries[0].right_amount.as_deref(), Some("150.00"));
        assert_eq!(same_cur.entries[0].currency.as_deref(), Some("USD"));
        assert_eq!(same_cur.entries[0].reason, "Duplicate key (2 left, 1 right)");
        assert_eq!(buckets(&same_cur), [("USD", "150.00", "150.00")]);
    }

    #[test]
    fn lowercase_default_and_column_currencies_share_normalized_iso_buckets() {
        // 1. Lowercase default_currency ("usd") merges with inline "USD" in one "USD" bucket.
        let default_usd = ReconcileOptions {
            default_currency: Some("usd".into()),
            ..base_options()
        };
        let report = reconcile(
            &import_csv("id,amount\na,USD 100.00\n", "l.csv"),
            &import_csv("id,amount\na,100.00\n", "r.csv"),
            &default_usd,
        )
        .unwrap();
        assert_eq!(report.summary.matched, 1);
        assert_eq!(report.summary.changed, 0);
        assert_eq!(report.entries[0].currency.as_deref(), Some("USD"));
        assert_eq!(report.summary.currency_totals.len(), 1);
        let usd = &report.summary.currency_totals[0];
        assert_eq!(usd.currency, "USD");
        assert_eq!(usd.left_total, "100.00");
        assert_eq!(usd.right_total, "100.00");
        assert_eq!(usd.difference, "0.00");
        assert_eq!(usd.matched_total, "100.00");

        // 2. Lowercase currency column ("eur") merges with inline "EUR"/"€" and uppercase "EUR".
        let mut with_col = ReconcileOptions {
            default_currency: None,
            ignore_case: true,
            ..base_options()
        };
        with_col.mappings.push(ColumnMapping {
            left: "currency".into(),
            right: "currency".into(),
            is_key: false,
            is_amount: false,
            is_date: false,
            is_currency: true,
            is_phone: false,
        });
        let col_report = reconcile(
            &import_csv("id,amount,currency\na,EUR 75.50,eur\nb,€24.50,eur\n", "l.csv"),
            &import_csv("id,amount,currency\na,75.50,eur\nb,24.50,EUR\n", "r.csv"),
            &with_col,
        )
        .unwrap();
        assert_eq!(col_report.summary.matched, 2);
        assert_eq!(col_report.summary.changed, 0);
        assert_eq!(col_report.summary.currency_totals.len(), 1);
        let eur = &col_report.summary.currency_totals[0];
        assert_eq!(eur.currency, "EUR");
        assert_eq!(eur.left_total, "100.00");
        assert_eq!(eur.right_total, "100.00");
        assert_eq!(eur.difference, "0.00");
        assert_eq!(eur.matched_total, "100.00");
    }

    #[test]
    fn amounts_and_currency_codes_are_read_as_the_review_screen_reads_them() {
        // The page works totals out again during a review and is tested against the same file.
        let shared: serde_json::Value = serde_json::from_str(include_str!(
            "../../../../apps/desktop/tests/fixtures/data-amounts.json"
        ))
        .unwrap();
        let codes: Vec<&str> = shared["codes"]
            .as_array()
            .unwrap()
            .iter()
            .filter_map(|c| c.as_str())
            .collect();
        assert_eq!(codes, ISO_CODES.split_whitespace().collect::<Vec<_>>());
        for case in shared["amounts"].as_array().unwrap() {
            let read = read_amount(case["text"].as_str().unwrap());
            assert_eq!(
                read.as_ref().map(|a| a.value.format_fixed(2)).as_deref(),
                case["value"].as_str(),
                "{case}"
            );
            assert_eq!(read.and_then(|a| a.currency), case["currency"].as_str(), "{case}");
        }
    }
}
