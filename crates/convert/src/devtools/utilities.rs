//! Offline developer utilities: bounded regex testing, UUID v4/v7 generation,
//! Unix timestamp / ISO 8601 / timezone & DST conversion, 5-field cron schedule preview,
//! and streaming checksum generation & verification with concurrent-change detection.

use crc32fast::Hasher as Crc32Hasher;
use ff_core::{FfError, Result, Warning};
use md5::Md5;
use regex::RegexBuilder;
use serde::{Deserialize, Serialize};
use sha1::Sha1;
use sha2::{Digest, Sha256, Sha512};
use std::fs::File;
use std::io::Read;
use std::path::Path;
use std::time::SystemTime;
use time::{Date, Month, OffsetDateTime, Time, UtcOffset};
use uuid::Uuid;

const REGEX_SIZE_LIMIT: usize = 1024 * 1024;
const REGEX_DFA_SIZE_LIMIT: usize = 1024 * 1024;
const MAX_REGEX_INPUT_BYTES: usize = 16 * 1024 * 1024;
const MAX_REGEX_MATCHES: usize = 10_000;
const MAX_UUID_COUNT: usize = 1_000;
const MAX_CRON_RUNS: usize = 100;
const CHECKSUM_CHUNK_BYTES: usize = 64 * 1024;

// ============================================================================
// Bounded linear-time regex tester
// ============================================================================

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct RegexOptions {
    pub case_insensitive: bool,
    pub multi_line: bool,
    pub dot_matches_new_line: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RegexCapture {
    pub index: usize,
    pub name: Option<String>,
    pub text: Option<String>,
    pub byte_start: Option<usize>,
    pub byte_end: Option<usize>,
    pub char_start: Option<usize>,
    pub char_end: Option<usize>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RegexMatch {
    pub text: String,
    pub byte_start: usize,
    pub byte_end: usize,
    pub char_start: usize,
    pub char_end: usize,
    pub captures: Vec<RegexCapture>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RegexTestResult {
    pub matches: Vec<RegexMatch>,
    pub truncated: bool,
    pub replaced: Option<String>,
    pub warnings: Vec<Warning>,
}

/// Test a regular expression in guaranteed linear time with strict 1 MiB compiled/DFA limits.
pub fn test_regex(
    pattern: &str,
    input: &str,
    replacement: Option<&str>,
    options: &RegexOptions,
) -> Result<RegexTestResult> {
    if input.len() > MAX_REGEX_INPUT_BYTES {
        return Err(FfError::invalid("regex test input exceeds the 16 MiB limit"));
    }
    let re = RegexBuilder::new(pattern)
        .size_limit(REGEX_SIZE_LIMIT)
        .dfa_size_limit(REGEX_DFA_SIZE_LIMIT)
        .case_insensitive(options.case_insensitive)
        .multi_line(options.multi_line)
        .dot_matches_new_line(options.dot_matches_new_line)
        .build()
        .map_err(|e| FfError::invalid(format!("invalid or oversized regex pattern: {e}")))?;

    // Precompute UTF-8 byte-index -> char-index lookup in O(n).
    let mut byte_to_char: Vec<(usize, usize)> = Vec::with_capacity(input.chars().count() + 1);
    for (ci, (bi, _)) in input.char_indices().enumerate() {
        byte_to_char.push((bi, ci));
    }
    byte_to_char.push((input.len(), byte_to_char.len()));
    let to_char_idx = |byte_pos: usize| -> usize {
        byte_to_char
            .binary_search_by_key(&byte_pos, |&(b, _)| b)
            .map(|i| byte_to_char[i].1)
            .unwrap_or(0)
    };

    let capture_names: Vec<Option<String>> = re.capture_names().map(|opt| opt.map(ToString::to_string)).collect();

    let mut matches = Vec::new();
    let mut truncated = false;
    let mut warnings = Vec::new();

    for caps in re.captures_iter(input) {
        if matches.len() >= MAX_REGEX_MATCHES {
            truncated = true;
            warnings.push(Warning::new(
                "regex-matches-truncated",
                format!("stopped after {MAX_REGEX_MATCHES} matches"),
            ));
            break;
        }
        let Some(full) = caps.get(0) else {
            continue;
        };
        let mut group_list = Vec::new();
        for idx in 1..caps.len() {
            let name = capture_names.get(idx).cloned().flatten();
            if let Some(m) = caps.get(idx) {
                group_list.push(RegexCapture {
                    index: idx,
                    name,
                    text: Some(m.as_str().to_string()),
                    byte_start: Some(m.start()),
                    byte_end: Some(m.end()),
                    char_start: Some(to_char_idx(m.start())),
                    char_end: Some(to_char_idx(m.end())),
                });
            } else {
                group_list.push(RegexCapture {
                    index: idx,
                    name,
                    text: None,
                    byte_start: None,
                    byte_end: None,
                    char_start: None,
                    char_end: None,
                });
            }
        }
        matches.push(RegexMatch {
            text: full.as_str().to_string(),
            byte_start: full.start(),
            byte_end: full.end(),
            char_start: to_char_idx(full.start()),
            char_end: to_char_idx(full.end()),
            captures: group_list,
        });
    }

    let replaced = replacement.map(|rep| re.replace_all(input, rep).into_owned());
    Ok(RegexTestResult {
        matches,
        truncated,
        replaced,
        warnings,
    })
}

// ============================================================================
// UUID generation (v4 and v7)
// ============================================================================

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum UuidKind {
    V4,
    V7,
}

pub fn generate_uuids(version: UuidKind, count: usize) -> Result<Vec<String>> {
    if count == 0 || count > MAX_UUID_COUNT {
        return Err(FfError::invalid(format!(
            "UUID count must be between 1 and {MAX_UUID_COUNT}"
        )));
    }
    let mut out = Vec::with_capacity(count);
    for _ in 0..count {
        let id = match version {
            UuidKind::V4 => Uuid::new_v4(),
            UuidKind::V7 => Uuid::now_v7(),
        };
        out.push(id.to_string());
    }
    Ok(out)
}

// ============================================================================
// Unix timestamp <-> ISO 8601, offline IANA/fixed offsets, and DST helper
// ============================================================================

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum TimestampUnit {
    Auto,
    Seconds,
    Milliseconds,
    Microseconds,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TimestampConversion {
    pub unix_seconds: i64,
    pub unix_milliseconds: i128,
    pub unix_microseconds: i128,
    pub detected_unit: TimestampUnit,
    pub iso_utc: String,
    pub iso_offset: String,
    pub timezone: String,
    pub offset_seconds: i32,
    pub warnings: Vec<Warning>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "status", rename_all = "kebab-case", rename_all_fields = "camelCase")]
pub enum DstLocalStatus {
    Unambiguous {
        offset_seconds: i32,
    },
    Nonexistent {
        std_offset_seconds: i32,
        dst_offset_seconds: i32,
    },
    Ambiguous {
        earlier_offset_seconds: i32,
        later_offset_seconds: i32,
    },
}

#[derive(Debug, Clone, Copy)]
enum DstRule {
    Fixed(i32),
    /// US/Canada: 2nd Sunday of March 02:00 local -> +1h, 1st Sunday of November 02:00 local -> -1h.
    Us {
        std_secs: i32,
        dst_secs: i32,
    },
    /// EU/UK: last Sunday of March 01:00 UTC -> +1h, last Sunday of October 01:00 UTC -> -1h.
    Eu {
        std_secs: i32,
        dst_secs: i32,
    },
    /// Australia: 1st Sunday of October 02:00 local -> +1h, 1st Sunday of April 03:00 local -> -1h.
    Australia {
        std_secs: i32,
        dst_secs: i32,
    },
}

fn resolve_timezone_rule(tz: &str) -> Result<DstRule> {
    let trimmed = tz.trim();
    if trimmed.is_empty()
        || trimmed.eq_ignore_ascii_case("UTC")
        || trimmed.eq_ignore_ascii_case("GMT")
        || trimmed == "Z"
    {
        return Ok(DstRule::Fixed(0));
    }
    if let Some(secs) = parse_fixed_offset(trimmed) {
        return Ok(DstRule::Fixed(secs));
    }
    let h = 3600;
    let m = 60;
    let rule = match trimmed {
        "Etc/UTC" | "Etc/GMT" => DstRule::Fixed(0),
        "Asia/Dhaka" => DstRule::Fixed(6 * h),
        "Asia/Kolkata" | "Asia/Calcutta" => DstRule::Fixed(5 * h + 30 * m),
        "Asia/Kathmandu" => DstRule::Fixed(5 * h + 45 * m),
        "Asia/Tokyo" => DstRule::Fixed(9 * h),
        "Asia/Seoul" => DstRule::Fixed(9 * h),
        "Asia/Shanghai" | "Asia/Singapore" | "Asia/Hong_Kong" | "Asia/Taipei" => DstRule::Fixed(8 * h),
        "Asia/Bangkok" | "Asia/Jakarta" => DstRule::Fixed(7 * h),
        "Asia/Karachi" => DstRule::Fixed(5 * h),
        "Asia/Dubai" => DstRule::Fixed(4 * h),
        "America/Sao_Paulo" => DstRule::Fixed(-3 * h),
        "Pacific/Honolulu" => DstRule::Fixed(-10 * h),
        "America/New_York" | "America/Toronto" => DstRule::Us {
            std_secs: -5 * h,
            dst_secs: -4 * h,
        },
        "America/Chicago" => DstRule::Us {
            std_secs: -6 * h,
            dst_secs: -5 * h,
        },
        "America/Denver" => DstRule::Us {
            std_secs: -7 * h,
            dst_secs: -6 * h,
        },
        "America/Los_Angeles" | "America/Vancouver" => DstRule::Us {
            std_secs: -8 * h,
            dst_secs: -7 * h,
        },
        "Europe/London" => DstRule::Eu {
            std_secs: 0,
            dst_secs: h,
        },
        "Europe/Berlin" | "Europe/Paris" | "Europe/Amsterdam" | "Europe/Madrid" | "Europe/Rome" | "Europe/Zurich"
        | "Europe/Warsaw" => DstRule::Eu {
            std_secs: h,
            dst_secs: 2 * h,
        },
        "Europe/Athens" | "Europe/Helsinki" => DstRule::Eu {
            std_secs: 2 * h,
            dst_secs: 3 * h,
        },
        "Australia/Sydney" | "Australia/Melbourne" => DstRule::Australia {
            std_secs: 10 * h,
            dst_secs: 11 * h,
        },
        _ => {
            return Err(FfError::invalid(format!(
                "unsupported timezone '{trimmed}'; use UTC, a fixed offset like +05:30, or a supported IANA zone"
            )));
        }
    };
    Ok(rule)
}

fn parse_fixed_offset(s: &str) -> Option<i32> {
    let body = s.strip_prefix("UTC").or_else(|| s.strip_prefix("GMT")).unwrap_or(s);
    let (sign, rest) = if let Some(r) = body.strip_prefix('+') {
        (1i32, r)
    } else if let Some(r) = body.strip_prefix('-') {
        (-1i32, r)
    } else {
        return None;
    };
    let (hh, mm) = if let Some((h, m)) = rest.split_once(':') {
        if h.len() != 2 || m.len() != 2 {
            return None;
        }
        (h.parse::<i32>().ok()?, m.parse::<i32>().ok()?)
    } else if rest.len() == 4 {
        (
            rest.get(0..2)?.parse::<i32>().ok()?,
            rest.get(2..4)?.parse::<i32>().ok()?,
        )
    } else if rest.len() == 2 {
        (rest.parse::<i32>().ok()?, 0)
    } else {
        return None;
    };
    if hh > 23 || mm > 59 {
        return None;
    }
    let total = sign * (hh * 3600 + mm * 60);
    UtcOffset::from_whole_seconds(total).ok()?;
    Some(total)
}

fn days_in_month(year: i32, month: Month) -> u8 {
    match month {
        Month::January | Month::March | Month::May | Month::July | Month::August | Month::October | Month::December => {
            31
        }
        Month::April | Month::June | Month::September | Month::November => 30,
        Month::February => {
            let leap = (year % 4 == 0 && year % 100 != 0) || (year % 400 == 0);
            if leap {
                29
            } else {
                28
            }
        }
    }
}

fn nth_sunday_of_month(year: i32, month: Month, nth: u8) -> Option<Date> {
    let first = Date::from_calendar_date(year, month, 1).ok()?;
    let dow = first.weekday().number_days_from_sunday();
    let offset = (7 - dow) % 7;
    let day = 1 + offset + nth.checked_sub(1)?.checked_mul(7)?;
    Date::from_calendar_date(year, month, day).ok()
}

fn last_sunday_of_month(year: i32, month: Month) -> Option<Date> {
    let last_day = days_in_month(year, month);
    let last = Date::from_calendar_date(year, month, last_day).ok()?;
    let dow = last.weekday().number_days_from_sunday();
    Date::from_calendar_date(year, month, last_day.checked_sub(dow)?).ok()
}

fn date_time_utc_secs(date: Date, hour: u8, minute: u8, second: u8) -> Option<i64> {
    let time = Time::from_hms(hour, minute, second).ok()?;
    Some(OffsetDateTime::new_in_offset(date, time, UtcOffset::UTC).unix_timestamp())
}

/// Return `(std_secs, dst_secs, spring_utc, fall_utc)` for a DST rule in `year`.
fn rule_transitions(rule: DstRule, year: i32) -> Option<(i32, i32, i64, i64)> {
    match rule {
        DstRule::Fixed(_) => None,
        DstRule::Us { std_secs, dst_secs } => {
            let spring_date = nth_sunday_of_month(year, Month::March, 2)?;
            let fall_date = nth_sunday_of_month(year, Month::November, 1)?;
            // 02:00 local standard time -> UTC
            let spring_utc = date_time_utc_secs(spring_date, 2, 0, 0)? - i64::from(std_secs);
            // 02:00 local daylight time -> UTC
            let fall_utc = date_time_utc_secs(fall_date, 2, 0, 0)? - i64::from(dst_secs);
            Some((std_secs, dst_secs, spring_utc, fall_utc))
        }
        DstRule::Eu { std_secs, dst_secs } => {
            let spring_date = last_sunday_of_month(year, Month::March)?;
            let fall_date = last_sunday_of_month(year, Month::October)?;
            let spring_utc = date_time_utc_secs(spring_date, 1, 0, 0)?;
            let fall_utc = date_time_utc_secs(fall_date, 1, 0, 0)?;
            Some((std_secs, dst_secs, spring_utc, fall_utc))
        }
        DstRule::Australia { std_secs, dst_secs } => {
            let spring_date = nth_sunday_of_month(year, Month::October, 1)?;
            let fall_date = nth_sunday_of_month(year, Month::April, 1)?;
            let spring_utc = date_time_utc_secs(spring_date, 2, 0, 0)? - i64::from(std_secs);
            let fall_utc = date_time_utc_secs(fall_date, 3, 0, 0)? - i64::from(dst_secs);
            Some((std_secs, dst_secs, spring_utc, fall_utc))
        }
    }
}

fn is_dst_active_at_utc(rule: DstRule, utc_ts: i64) -> bool {
    let Ok(dt) = OffsetDateTime::from_unix_timestamp(utc_ts) else {
        return false;
    };
    let Some((_, _, spring_utc, fall_utc)) = rule_transitions(rule, dt.year()) else {
        return false;
    };
    if spring_utc < fall_utc {
        utc_ts >= spring_utc && utc_ts < fall_utc
    } else {
        utc_ts < fall_utc || utc_ts >= spring_utc
    }
}

fn offset_for_utc(rule: DstRule, utc_ts: i64) -> i32 {
    match rule {
        DstRule::Fixed(s) => s,
        DstRule::Us { std_secs, dst_secs }
        | DstRule::Eu { std_secs, dst_secs }
        | DstRule::Australia { std_secs, dst_secs } => {
            if is_dst_active_at_utc(rule, utc_ts) {
                dst_secs
            } else {
                std_secs
            }
        }
    }
}

/// Inspect whether a naive wall-clock date/time in `timezone` is unambiguous, falls inside a
/// spring-forward DST gap (nonexistent), or falls inside a fall-back DST overlap (ambiguous).
pub fn check_dst_local_time(
    timezone: &str,
    year: i32,
    month: u8,
    day: u8,
    hour: u8,
    minute: u8,
    second: u8,
) -> Result<(DstLocalStatus, Vec<Warning>)> {
    let rule = resolve_timezone_rule(timezone)?;
    let month_enum = Month::try_from(month).map_err(|_| FfError::invalid("invalid month"))?;
    let date =
        Date::from_calendar_date(year, month_enum, day).map_err(|_| FfError::invalid("invalid calendar date"))?;
    let time = Time::from_hms(hour, minute, second).map_err(|_| FfError::invalid("invalid clock time"))?;
    let local_as_utc = OffsetDateTime::new_in_offset(date, time, UtcOffset::UTC).unix_timestamp();

    let mut warnings = Vec::new();
    let status = match rule {
        DstRule::Fixed(s) => DstLocalStatus::Unambiguous { offset_seconds: s },
        DstRule::Us { std_secs, dst_secs }
        | DstRule::Eu { std_secs, dst_secs }
        | DstRule::Australia { std_secs, dst_secs } => {
            let utc_if_std = local_as_utc - i64::from(std_secs);
            let utc_if_dst = local_as_utc - i64::from(dst_secs);
            let std_valid = !is_dst_active_at_utc(rule, utc_if_std);
            let dst_valid = is_dst_active_at_utc(rule, utc_if_dst);
            match (std_valid, dst_valid) {
                (true, false) => DstLocalStatus::Unambiguous {
                    offset_seconds: std_secs,
                },
                (false, true) => DstLocalStatus::Unambiguous {
                    offset_seconds: dst_secs,
                },
                (true, true) => {
                    warnings.push(Warning::new(
                        "dst-ambiguous-time",
                        format!(
                            "local time {year:04}-{month:02}-{day:02}T{hour:02}:{minute:02}:{second:02} in {timezone} occurs twice during DST fall-back ({} and {})",
                            format_offset(dst_secs),
                            format_offset(std_secs)
                        ),
                    ));
                    DstLocalStatus::Ambiguous {
                        earlier_offset_seconds: dst_secs,
                        later_offset_seconds: std_secs,
                    }
                }
                (false, false) => {
                    warnings.push(Warning::new(
                        "dst-nonexistent-time",
                        format!(
                            "local time {year:04}-{month:02}-{day:02}T{hour:02}:{minute:02}:{second:02} in {timezone} does not exist due to DST spring-forward"
                        ),
                    ));
                    DstLocalStatus::Nonexistent {
                        std_offset_seconds: std_secs,
                        dst_offset_seconds: dst_secs,
                    }
                }
            }
        }
    };
    Ok((status, warnings))
}

fn format_offset(secs: i32) -> String {
    if secs == 0 {
        return "Z".into();
    }
    let sign = if secs < 0 { '-' } else { '+' };
    let abs = secs.unsigned_abs();
    let hh = abs / 3600;
    let mm = (abs % 3600) / 60;
    format!("{sign}{hh:02}:{mm:02}")
}

fn format_iso8601(dt: OffsetDateTime, include_subsec: bool) -> String {
    let y = dt.year();
    let mo = u8::from(dt.month());
    let d = dt.day();
    let h = dt.hour();
    let mi = dt.minute();
    let s = dt.second();
    let nanos = dt.nanosecond();
    let off = format_offset(dt.offset().whole_seconds());
    if include_subsec && nanos != 0 {
        let frac = format!("{nanos:09}");
        let trimmed = frac.trim_end_matches('0');
        format!("{y:04}-{mo:02}-{d:02}T{h:02}:{mi:02}:{s:02}.{trimmed}{off}")
    } else {
        format!("{y:04}-{mo:02}-{d:02}T{h:02}:{mi:02}:{s:02}{off}")
    }
}

/// Convert a Unix timestamp into ISO 8601 UTC and target-timezone strings with unit auto-detection
/// and explicit unit-mistake warnings.
pub fn timestamp_to_iso(value: i64, unit: TimestampUnit, timezone: &str) -> Result<TimestampConversion> {
    let rule = resolve_timezone_rule(timezone)?;
    let abs = value.unsigned_abs();
    let mut warnings = Vec::new();

    let detected_unit = match unit {
        TimestampUnit::Auto => {
            if abs >= 100_000_000_000_000 {
                TimestampUnit::Microseconds
            } else if abs >= 100_000_000_000 {
                TimestampUnit::Milliseconds
            } else {
                TimestampUnit::Seconds
            }
        }
        TimestampUnit::Seconds => {
            if abs >= 100_000_000_000_000 {
                warnings.push(Warning::new(
                    "timestamp-unit-mismatch",
                    "value has 15+ digits and looks like microseconds rather than seconds",
                ));
                if OffsetDateTime::from_unix_timestamp(value).is_err() {
                    TimestampUnit::Microseconds
                } else {
                    TimestampUnit::Seconds
                }
            } else if abs >= 100_000_000_000 {
                warnings.push(Warning::new(
                    "timestamp-unit-mismatch",
                    "value has 12-14 digits and looks like milliseconds rather than seconds",
                ));
                if OffsetDateTime::from_unix_timestamp(value).is_err() {
                    TimestampUnit::Milliseconds
                } else {
                    TimestampUnit::Seconds
                }
            } else {
                TimestampUnit::Seconds
            }
        }
        TimestampUnit::Milliseconds => {
            if abs > 0 && abs < 100_000_000_000 {
                warnings.push(Warning::new(
                    "timestamp-unit-mismatch",
                    "value has fewer than 12 digits and looks like seconds rather than milliseconds",
                ));
            } else if abs >= 100_000_000_000_000 {
                warnings.push(Warning::new(
                    "timestamp-unit-mismatch",
                    "value has 15+ digits and looks like microseconds rather than milliseconds",
                ));
            }
            TimestampUnit::Milliseconds
        }
        TimestampUnit::Microseconds => {
            if abs > 0 && abs < 100_000_000_000_000 {
                warnings.push(Warning::new(
                    "timestamp-unit-mismatch",
                    "value has fewer than 15 digits and looks like seconds or milliseconds rather than microseconds",
                ));
            }
            TimestampUnit::Microseconds
        }
    };

    let nanos: i128 = match detected_unit {
        TimestampUnit::Seconds | TimestampUnit::Auto => i128::from(value) * 1_000_000_000,
        TimestampUnit::Milliseconds => i128::from(value) * 1_000_000,
        TimestampUnit::Microseconds => i128::from(value) * 1_000,
    };

    let utc_dt = OffsetDateTime::from_unix_timestamp_nanos(nanos)
        .map_err(|_| FfError::invalid("timestamp is outside the supported calendar range"))?;
    let offset_seconds = offset_for_utc(rule, utc_dt.unix_timestamp());
    let utc_offset =
        UtcOffset::from_whole_seconds(offset_seconds).map_err(|_| FfError::invalid("timezone offset out of range"))?;
    let local_dt = utc_dt.to_offset(utc_offset);
    let include_subsec = nanos % 1_000_000_000 != 0;

    Ok(TimestampConversion {
        unix_seconds: utc_dt.unix_timestamp(),
        unix_milliseconds: nanos / 1_000_000,
        unix_microseconds: nanos / 1_000,
        detected_unit,
        iso_utc: format_iso8601(utc_dt, include_subsec),
        iso_offset: format_iso8601(local_dt, include_subsec),
        timezone: if timezone.trim().is_empty() {
            "UTC".into()
        } else {
            timezone.trim().to_string()
        },
        offset_seconds,
        warnings,
    })
}

/// Parse an ISO 8601 date/time string into Unix timestamps and normalized ISO representations.
/// When the input has no offset and a DST-observing `default_timezone` is provided, emits explicit
/// DST gap/overlap warnings if the local wall time hits a transition boundary.
pub fn iso_to_timestamp(input: &str, default_timezone: Option<&str>) -> Result<TimestampConversion> {
    let trimmed = input.trim();
    if trimmed.len() < 10 {
        return Err(FfError::invalid("ISO 8601 date/time must start with YYYY-MM-DD"));
    }
    let year: i32 = trimmed
        .get(0..4)
        .and_then(|s| s.parse().ok())
        .ok_or_else(|| FfError::invalid("invalid ISO 8601 year"))?;
    if trimmed.as_bytes().get(4) != Some(&b'-') || trimmed.as_bytes().get(7) != Some(&b'-') {
        return Err(FfError::invalid("expected YYYY-MM-DD in ISO 8601 date"));
    }
    let month: u8 = trimmed
        .get(5..7)
        .and_then(|s| s.parse().ok())
        .ok_or_else(|| FfError::invalid("invalid ISO 8601 month"))?;
    let day: u8 = trimmed
        .get(8..10)
        .and_then(|s| s.parse().ok())
        .ok_or_else(|| FfError::invalid("invalid ISO 8601 day"))?;

    let month_enum = Month::try_from(month).map_err(|_| FfError::invalid("month out of range (1-12)"))?;
    let date =
        Date::from_calendar_date(year, month_enum, day).map_err(|_| FfError::invalid("invalid calendar date"))?;

    let (hour, minute, second, nanos, explicit_offset) = if trimmed.len() == 10 {
        (0u8, 0u8, 0u8, 0u32, None)
    } else {
        let sep = trimmed.as_bytes().get(10).copied();
        if !matches!(sep, Some(b'T' | b't' | b' ')) {
            return Err(FfError::invalid("expected 'T' or space between date and time"));
        }
        let rest = trimmed.get(11..).unwrap_or("");
        parse_iso_time_and_offset(rest)?
    };

    let time = Time::from_hms_nano(hour, minute, second, nanos)
        .map_err(|_| FfError::invalid("invalid ISO 8601 time component"))?;

    let tz_label = default_timezone.unwrap_or("UTC").trim();
    let tz_label = if tz_label.is_empty() { "UTC" } else { tz_label };
    let mut warnings = Vec::new();

    let (offset_seconds, tz_name) = if let Some(off) = explicit_offset {
        (off, format_offset(off))
    } else {
        let (status, dst_warnings) = check_dst_local_time(tz_label, year, month, day, hour, minute, second)?;
        warnings.extend(dst_warnings);
        let chosen = match status {
            DstLocalStatus::Unambiguous { offset_seconds } => offset_seconds,
            DstLocalStatus::Ambiguous {
                earlier_offset_seconds, ..
            } => earlier_offset_seconds,
            DstLocalStatus::Nonexistent { dst_offset_seconds, .. } => dst_offset_seconds,
        };
        (chosen, tz_label.to_string())
    };

    let utc_offset =
        UtcOffset::from_whole_seconds(offset_seconds).map_err(|_| FfError::invalid("timezone offset out of range"))?;
    let local_dt = OffsetDateTime::new_in_offset(date, time, utc_offset);
    let utc_dt = local_dt.to_offset(UtcOffset::UTC);
    let total_nanos = utc_dt.unix_timestamp_nanos();
    let include_subsec = nanos != 0;

    Ok(TimestampConversion {
        unix_seconds: utc_dt.unix_timestamp(),
        unix_milliseconds: total_nanos / 1_000_000,
        unix_microseconds: total_nanos / 1_000,
        detected_unit: TimestampUnit::Seconds,
        iso_utc: format_iso8601(utc_dt, include_subsec),
        iso_offset: format_iso8601(local_dt, include_subsec),
        timezone: tz_name,
        offset_seconds,
        warnings,
    })
}

fn parse_iso_time_and_offset(s: &str) -> Result<(u8, u8, u8, u32, Option<i32>)> {
    if s.len() < 5 {
        return Err(FfError::invalid("incomplete ISO 8601 time"));
    }
    let hour: u8 = s
        .get(0..2)
        .and_then(|x| x.parse().ok())
        .ok_or_else(|| FfError::invalid("invalid ISO 8601 hour"))?;
    if s.as_bytes().get(2) != Some(&b':') {
        return Err(FfError::invalid("expected ':' after hour"));
    }
    let minute: u8 = s
        .get(3..5)
        .and_then(|x| x.parse().ok())
        .ok_or_else(|| FfError::invalid("invalid ISO 8601 minute"))?;
    let mut pos = 5usize;
    let mut second = 0u8;
    let mut nanos = 0u32;

    if s.as_bytes().get(pos) == Some(&b':') {
        pos += 1;
        second = s
            .get(pos..pos + 2)
            .and_then(|x| x.parse().ok())
            .ok_or_else(|| FfError::invalid("invalid ISO 8601 second"))?;
        pos += 2;
        if s.as_bytes().get(pos) == Some(&b'.') {
            pos += 1;
            let frac_start = pos;
            while s.as_bytes().get(pos).is_some_and(u8::is_ascii_digit) {
                pos += 1;
            }
            let frac = s.get(frac_start..pos).unwrap_or("");
            if frac.is_empty() {
                return Err(FfError::invalid("expected fractional digits after '.'"));
            }
            let padded: String = frac.chars().take(9).collect();
            let mut val = padded
                .parse::<u32>()
                .map_err(|_| FfError::invalid("invalid fractional seconds"))?;
            for _ in padded.len()..9 {
                val *= 10;
            }
            nanos = val;
        }
    }

    let tail = s.get(pos..).unwrap_or("").trim();
    let offset = if tail.is_empty() {
        None
    } else if tail == "Z" || tail == "z" {
        Some(0)
    } else if let Some(off) = parse_fixed_offset(tail) {
        Some(off)
    } else {
        return Err(FfError::invalid(format!("invalid ISO 8601 offset '{tail}'")));
    };

    Ok((hour, minute, second, nanos, offset))
}

// ============================================================================
// 5-field Cron parser & next-N-runs preview
// ============================================================================

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CronSchedule {
    minutes: [bool; 60],
    hours: [bool; 24],
    doms: [bool; 32],
    months: [bool; 13],
    dows: [bool; 7],
    dom_wildcard: bool,
    dow_wildcard: bool,
}

pub fn parse_cron(expr: &str) -> Result<CronSchedule> {
    let parts: Vec<&str> = expr.split_whitespace().collect();
    if parts.len() != 5 {
        return Err(FfError::invalid(format!(
            "cron expression must have exactly 5 fields (minute hour dom month dow); got {}",
            parts.len()
        )));
    }

    let mut minutes = [false; 60];
    let mut hours = [false; 24];
    let mut doms = [false; 32];
    let mut months = [false; 13];
    let mut dows = [false; 7];

    parse_cron_field(parts[0], 0, 59, None, &mut minutes)?;
    parse_cron_field(parts[1], 0, 23, None, &mut hours)?;
    let dom_wildcard = parts[2] == "*";
    parse_cron_field(parts[2], 1, 31, None, &mut doms)?;
    parse_cron_field(parts[3], 1, 12, Some(parse_month_alias), &mut months)?;
    let dow_wildcard = parts[4] == "*";
    let mut raw_dows = [false; 8];
    parse_cron_field(parts[4], 0, 7, Some(parse_dow_alias), &mut raw_dows)?;
    dows[..7].copy_from_slice(&raw_dows[..7]);
    if raw_dows[7] {
        dows[0] = true;
    }

    Ok(CronSchedule {
        minutes,
        hours,
        doms,
        months,
        dows,
        dom_wildcard,
        dow_wildcard,
    })
}

fn parse_month_alias(tok: &str) -> Option<usize> {
    match tok.to_ascii_uppercase().as_str() {
        "JAN" => Some(1),
        "FEB" => Some(2),
        "MAR" => Some(3),
        "APR" => Some(4),
        "MAY" => Some(5),
        "JUN" => Some(6),
        "JUL" => Some(7),
        "AUG" => Some(8),
        "SEP" => Some(9),
        "OCT" => Some(10),
        "NOV" => Some(11),
        "DEC" => Some(12),
        _ => None,
    }
}

fn parse_dow_alias(tok: &str) -> Option<usize> {
    match tok.to_ascii_uppercase().as_str() {
        "SUN" => Some(0),
        "MON" => Some(1),
        "TUE" => Some(2),
        "WED" => Some(3),
        "THU" => Some(4),
        "FRI" => Some(5),
        "SAT" => Some(6),
        _ => None,
    }
}

fn parse_cron_atom(tok: &str, min: usize, max: usize, alias: Option<fn(&str) -> Option<usize>>) -> Result<usize> {
    let val = if let Some(a_fn) = alias {
        a_fn(tok).or_else(|| tok.parse::<usize>().ok())
    } else {
        tok.parse::<usize>().ok()
    }
    .ok_or_else(|| FfError::invalid(format!("invalid cron value '{tok}'")))?;
    if val < min || val > max {
        return Err(FfError::invalid(format!(
            "cron value {val} is out of bounds ({min}..={max})"
        )));
    }
    Ok(val)
}

fn parse_cron_field(
    field: &str,
    min: usize,
    max: usize,
    alias: Option<fn(&str) -> Option<usize>>,
    slots: &mut [bool],
) -> Result<()> {
    if field.is_empty() {
        return Err(FfError::invalid("empty cron field"));
    }
    for item in field.split(',') {
        if item.is_empty() {
            return Err(FfError::invalid("empty item in cron list"));
        }
        let (range_part, step) = if let Some((left, step_str)) = item.split_once('/') {
            let s = step_str
                .parse::<usize>()
                .map_err(|_| FfError::invalid(format!("invalid cron step '{step_str}'")))?;
            if s == 0 {
                return Err(FfError::invalid("cron step must be at least 1"));
            }
            (left, s)
        } else {
            (item, 1usize)
        };

        let (start, end) = if range_part == "*" {
            (min, max)
        } else if let Some((a, b)) = range_part.split_once('-') {
            let lo = parse_cron_atom(a, min, max, alias)?;
            let hi = parse_cron_atom(b, min, max, alias)?;
            if lo > hi {
                return Err(FfError::invalid(format!("cron range {lo}-{hi} is reversed")));
            }
            (lo, hi)
        } else {
            let single = parse_cron_atom(range_part, min, max, alias)?;
            if item.contains('/') {
                (single, max)
            } else {
                (single, single)
            }
        };

        let mut v = start;
        while v <= end {
            if let Some(slot) = slots.get_mut(v) {
                *slot = true;
            }
            match v.checked_add(step) {
                Some(next) => v = next,
                None => break,
            }
        }
    }
    if !slots.iter().any(|&b| b) {
        return Err(FfError::invalid(format!("cron field '{field}' matches no values")));
    }
    Ok(())
}

impl CronSchedule {
    fn day_matches(&self, date: Date) -> bool {
        let dom_hit = self.doms.get(date.day() as usize).copied().unwrap_or(false);
        let dow_hit = self
            .dows
            .get(date.weekday().number_days_from_sunday() as usize)
            .copied()
            .unwrap_or(false);
        if !self.dom_wildcard && !self.dow_wildcard {
            dom_hit || dow_hit
        } else {
            dom_hit && dow_hit
        }
    }

    pub fn next_runs(&self, from_unix_seconds: i64, count: usize) -> Result<Vec<String>> {
        if count == 0 || count > MAX_CRON_RUNS {
            return Err(FfError::invalid(format!(
                "cron preview count must be between 1 and {MAX_CRON_RUNS}"
            )));
        }
        // Start strictly after `from_unix_seconds`, rounded up to the next whole minute.
        let start_secs = from_unix_seconds
            .checked_sub(from_unix_seconds.rem_euclid(60))
            .and_then(|s| s.checked_add(60))
            .ok_or_else(|| FfError::invalid("start timestamp out of range"))?;
        let start_dt = OffsetDateTime::from_unix_timestamp(start_secs)
            .map_err(|_| FfError::invalid("start timestamp out of calendar range"))?;

        let mut year = start_dt.year();
        let max_year = year.saturating_add(8);
        let mut month = u8::from(start_dt.month());
        let mut day = start_dt.day();
        let mut hour = start_dt.hour();
        let mut minute = start_dt.minute();

        let mut results = Vec::with_capacity(count);
        while results.len() < count && year <= max_year {
            if !self.months.get(month as usize).copied().unwrap_or(false) {
                month += 1;
                if month > 12 {
                    month = 1;
                    year += 1;
                }
                day = 1;
                hour = 0;
                minute = 0;
                continue;
            }
            let Ok(month_enum) = Month::try_from(month) else {
                break;
            };
            let dim = days_in_month(year, month_enum);
            if day > dim {
                month += 1;
                if month > 12 {
                    month = 1;
                    year += 1;
                }
                day = 1;
                hour = 0;
                minute = 0;
                continue;
            }
            let Ok(date) = Date::from_calendar_date(year, month_enum, day) else {
                day += 1;
                hour = 0;
                minute = 0;
                continue;
            };
            if !self.day_matches(date) {
                day += 1;
                hour = 0;
                minute = 0;
                continue;
            }
            if !self.hours.get(hour as usize).copied().unwrap_or(false) {
                hour += 1;
                if hour >= 24 {
                    hour = 0;
                    day += 1;
                }
                minute = 0;
                continue;
            }
            if !self.minutes.get(minute as usize).copied().unwrap_or(false) {
                minute += 1;
                if minute >= 60 {
                    minute = 0;
                    hour += 1;
                    if hour >= 24 {
                        hour = 0;
                        day += 1;
                    }
                }
                continue;
            }

            results.push(format!("{year:04}-{month:02}-{day:02}T{hour:02}:{minute:02}:00Z"));
            minute += 1;
            if minute >= 60 {
                minute = 0;
                hour += 1;
                if hour >= 24 {
                    hour = 0;
                    day += 1;
                }
            }
        }

        if results.len() < count {
            return Err(FfError::invalid(
                "cron schedule produces no matching dates within the next 8 years",
            ));
        }
        Ok(results)
    }
}

pub fn cron_next_runs(expr: &str, from_unix_seconds: i64, count: usize) -> Result<Vec<String>> {
    let schedule = parse_cron(expr)?;
    schedule.next_runs(from_unix_seconds, count)
}

// ============================================================================
// Streaming checksum generator & verifier with concurrent-change detection
// ============================================================================

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum ChecksumAlgorithm {
    Sha256,
    Sha512,
    Sha1,
    Md5,
    Crc32,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ChecksumVerification {
    pub algorithm: ChecksumAlgorithm,
    pub actual: String,
    pub expected: String,
    pub matched: bool,
}

enum StreamingHasher {
    Sha256(Sha256),
    Sha512(Sha512),
    Sha1(Sha1),
    Md5(Md5),
    Crc32(Crc32Hasher),
}

impl StreamingHasher {
    fn new(algorithm: ChecksumAlgorithm) -> Self {
        match algorithm {
            ChecksumAlgorithm::Sha256 => Self::Sha256(Sha256::new()),
            ChecksumAlgorithm::Sha512 => Self::Sha512(Sha512::new()),
            ChecksumAlgorithm::Sha1 => Self::Sha1(Sha1::new()),
            ChecksumAlgorithm::Md5 => Self::Md5(Md5::new()),
            ChecksumAlgorithm::Crc32 => Self::Crc32(Crc32Hasher::new()),
        }
    }

    fn update(&mut self, data: &[u8]) {
        match self {
            Self::Sha256(h) => h.update(data),
            Self::Sha512(h) => h.update(data),
            Self::Sha1(h) => h.update(data),
            Self::Md5(h) => h.update(data),
            Self::Crc32(h) => h.update(data),
        }
    }

    fn finalize_hex(self) -> String {
        match self {
            Self::Sha256(h) => bytes_to_hex(h.finalize().as_ref()),
            Self::Sha512(h) => bytes_to_hex(h.finalize().as_ref()),
            Self::Sha1(h) => bytes_to_hex(h.finalize().as_ref()),
            Self::Md5(h) => bytes_to_hex(h.finalize().as_ref()),
            Self::Crc32(h) => format!("{:08x}", h.finalize()),
        }
    }
}

fn bytes_to_hex(bytes: &[u8]) -> String {
    const HEX: &[u8; 16] = b"0123456789abcdef";
    let mut out = String::with_capacity(bytes.len() * 2);
    for &b in bytes {
        out.push(HEX[(b >> 4) as usize] as char);
        out.push(HEX[(b & 0x0F) as usize] as char);
    }
    out
}

pub fn checksum_bytes(bytes: &[u8], algorithm: ChecksumAlgorithm) -> String {
    let mut hasher = StreamingHasher::new(algorithm);
    hasher.update(bytes);
    hasher.finalize_hex()
}

pub fn verify_bytes_checksum(bytes: &[u8], algorithm: ChecksumAlgorithm, expected_hex: &str) -> bool {
    let actual = checksum_bytes(bytes, algorithm);
    actual.eq_ignore_ascii_case(expected_hex.trim())
}

fn file_stamp(path: &Path) -> Result<(u64, Option<SystemTime>)> {
    let meta = std::fs::metadata(path)?;
    Ok((meta.len(), meta.modified().ok()))
}

fn checksum_file_with_hook<F>(path: &Path, algorithm: ChecksumAlgorithm, mut on_chunk: F) -> Result<String>
where
    F: FnMut(usize),
{
    let (len_before, mtime_before) = file_stamp(path)?;
    let mut file = File::open(path)?;
    let mut hasher = StreamingHasher::new(algorithm);
    let mut buf = vec![0u8; CHECKSUM_CHUNK_BYTES];
    let mut total_read = 0u64;
    let mut chunk_index = 0usize;

    loop {
        let n = file.read(&mut buf)?;
        if n == 0 {
            break;
        }
        hasher.update(&buf[..n]);
        total_read = total_read.saturating_add(n as u64);
        on_chunk(chunk_index);
        chunk_index += 1;
    }

    let (len_after, mtime_after) = file_stamp(path)?;
    if len_before != len_after || mtime_before != mtime_after || total_read != len_before {
        return Err(FfError::InputChanged);
    }
    Ok(hasher.finalize_hex())
}

/// Stream a file in 64 KiB chunks to compute its checksum, returning `Err(FfError::InputChanged)`
/// if the file's length or modification time changed while reading.
pub fn checksum_file(path: &Path, algorithm: ChecksumAlgorithm) -> Result<String> {
    checksum_file_with_hook(path, algorithm, |_| {})
}

pub fn verify_file_checksum(
    path: &Path,
    algorithm: ChecksumAlgorithm,
    expected_hex: &str,
) -> Result<ChecksumVerification> {
    let actual = checksum_file(path, algorithm)?;
    let expected = expected_hex.trim().to_ascii_lowercase();
    let matched = actual == expected;
    Ok(ChecksumVerification {
        algorithm,
        actual,
        expected,
        matched,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;

    #[test]
    fn regex_tester_returns_spans_captures_replaces_and_rejects_invalid() {
        let res = test_regex(
            r"(?P<word>\p{L}+)-(\d+)",
            "café-42 and item-7",
            Some("[$word:#$2]"),
            &RegexOptions::default(),
        )
        .unwrap();
        assert_eq!(res.matches.len(), 2);
        assert_eq!(res.matches[0].text, "café-42");
        assert_eq!(res.matches[0].char_start, 0);
        assert_eq!(res.matches[0].char_end, 7);
        assert_eq!(res.matches[0].captures[0].name.as_deref(), Some("word"));
        assert_eq!(res.matches[0].captures[0].text.as_deref(), Some("café"));
        assert_eq!(res.matches[0].captures[1].text.as_deref(), Some("42"));
        assert_eq!(res.replaced.as_deref(), Some("[café:#42] and [item:#7]"));

        assert!(test_regex("(unclosed", "abc", None, &RegexOptions::default()).is_err());
        // Huge repetition exceeds the 1 MiB compiled size limit cleanly without panicking.
        assert!(test_regex("a{1000000}", "a", None, &RegexOptions::default()).is_err());
    }

    #[test]
    fn uuid_v4_and_v7_format_and_bounds() {
        let v4s = generate_uuids(UuidKind::V4, 5).unwrap();
        assert_eq!(v4s.len(), 5);
        for id in &v4s {
            assert_eq!(id.len(), 36);
            assert_eq!(id.as_bytes()[14], b'4');
        }
        let v7s = generate_uuids(UuidKind::V7, 3).unwrap();
        assert_eq!(v7s.len(), 3);
        for id in &v7s {
            assert_eq!(id.len(), 36);
            assert_eq!(id.as_bytes()[14], b'7');
        }
        assert!(generate_uuids(UuidKind::V4, 0).is_err());
        assert!(generate_uuids(UuidKind::V4, 1001).is_err());
    }

    #[test]
    fn timestamp_unit_mistake_warning_and_dst_boundaries() {
        // 13-digit ms timestamp passed explicitly as Seconds triggers unit-mismatch warning.
        let ms_as_sec = timestamp_to_iso(1_700_000_000_000, TimestampUnit::Seconds, "UTC").unwrap();
        assert!(ms_as_sec.warnings.iter().any(|w| w.code == "timestamp-unit-mismatch"));
        assert_eq!(ms_as_sec.iso_utc, "2023-11-14T22:13:20Z");

        // Auto-detects seconds vs milliseconds vs microseconds.
        let auto_ms = timestamp_to_iso(1_700_000_000_500, TimestampUnit::Auto, "+06:00").unwrap();
        assert_eq!(auto_ms.detected_unit, TimestampUnit::Milliseconds);
        assert_eq!(auto_ms.iso_utc, "2023-11-14T22:13:20.5Z");
        assert_eq!(auto_ms.iso_offset, "2023-11-15T04:13:20.5+06:00");

        // Spring-forward nonexistent local time in America/New_York (2026-03-08 02:30).
        let (gap_status, gap_warnings) = check_dst_local_time("America/New_York", 2026, 3, 8, 2, 30, 0).unwrap();
        assert!(matches!(gap_status, DstLocalStatus::Nonexistent { .. }));
        assert!(gap_warnings.iter().any(|w| w.code == "dst-nonexistent-time"));

        // Fall-back ambiguous local time in America/New_York (2026-11-01 01:30).
        let (amb_status, amb_warnings) = check_dst_local_time("America/New_York", 2026, 11, 1, 1, 30, 0).unwrap();
        assert!(matches!(
            amb_status,
            DstLocalStatus::Ambiguous {
                earlier_offset_seconds: -14400,
                later_offset_seconds: -18000,
            }
        ));
        assert!(amb_warnings.iter().any(|w| w.code == "dst-ambiguous-time"));

        let parsed = iso_to_timestamp("2026-11-01T01:30:00", Some("America/New_York")).unwrap();
        assert!(parsed.warnings.iter().any(|w| w.code == "dst-ambiguous-time"));
    }

    #[test]
    fn cron_next_5_preview_and_validation() {
        // 2026-01-01T00:00:00Z
        let base = iso_to_timestamp("2026-01-01T00:00:00Z", None).unwrap().unix_seconds;
        let runs = cron_next_runs("*/15 9-10 * * 1-5", base, 5).unwrap();
        assert_eq!(
            runs,
            vec![
                "2026-01-01T09:00:00Z",
                "2026-01-01T09:15:00Z",
                "2026-01-01T09:30:00Z",
                "2026-01-01T09:45:00Z",
                "2026-01-01T10:00:00Z",
            ]
        );
        assert!(parse_cron("60 * * * *").is_err());
        assert!(parse_cron("*/0 * * * *").is_err());
        assert!(parse_cron("0 0 * *").is_err());
        assert!(cron_next_runs("0 0 31 2 *", base, 1).is_err());
    }

    #[test]
    fn checksum_algorithms_and_file_changed_during_hashing_detection() {
        assert_eq!(
            checksum_bytes(b"abc", ChecksumAlgorithm::Sha256),
            "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
        );
        assert_eq!(
            checksum_bytes(b"abc", ChecksumAlgorithm::Sha1),
            "a9993e364706816aba3e25717850c26c9cd0d89d"
        );
        assert_eq!(
            checksum_bytes(b"abc", ChecksumAlgorithm::Md5),
            "900150983cd24fb0d6963f7d28e17f72"
        );
        assert_eq!(checksum_bytes(b"123456789", ChecksumAlgorithm::Crc32), "cbf43926");
        assert!(verify_bytes_checksum(
            b"abc",
            ChecksumAlgorithm::Sha256,
            "BA7816BF8F01CFEA414140DE5DAE2223B00361A396177A9CB410FF61F20015AD"
        ));

        let mut tmp = tempfile::NamedTempFile::new().unwrap();
        tmp.write_all(&vec![b'x'; CHECKSUM_CHUNK_BYTES * 2]).unwrap();
        tmp.flush().unwrap();
        let path = tmp.path().to_path_buf();

        let digest = checksum_file(&path, ChecksumAlgorithm::Sha256).unwrap();
        let ver = verify_file_checksum(&path, ChecksumAlgorithm::Sha256, &digest).unwrap();
        assert!(ver.matched);

        // Mutate the file mid-stream after the first chunk and verify InputChanged is returned.
        let path_for_hook = path.clone();
        let err = checksum_file_with_hook(&path, ChecksumAlgorithm::Sha256, |chunk_idx| {
            if chunk_idx == 0 {
                let mut f = std::fs::OpenOptions::new().append(true).open(&path_for_hook).unwrap();
                f.write_all(b"mutated").unwrap();
                f.flush().unwrap();
            }
        });
        assert_eq!(err, Err(FfError::InputChanged));
    }
}
