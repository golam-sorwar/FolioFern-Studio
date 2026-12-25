//! Calendar date parsing shared by Data Studio comparison and normalization.
//! A convention names the order of day and month; an explicit convention is never overridden.

fn parse_digits(text: &str) -> Option<u64> {
    if text.is_empty() || !text.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    text.parse::<u64>().ok()
}

fn is_leap_year(year: i64) -> bool {
    (year % 4 == 0 && year % 100 != 0) || (year % 400 == 0)
}

pub(crate) fn is_valid_calendar_date(year: i64, month: u32, day: u32) -> bool {
    if !(1..=9999).contains(&year) || !(1..=12).contains(&month) || day == 0 {
        return false;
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
        _ => return false,
    };
    day <= max_day
}

/// Reads the calendar day of a date cell, respecting the date convention of its table.
pub(crate) fn parse_date(raw: &str, convention: &str) -> Option<(i64, u32, u32)> {
    let raw = raw.trim();
    let date_part = raw.split([' ', 'T']).next()?;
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

    let (year, month, day) = if p1.len() == 4 {
        let year = parse_digits(p1)? as i64;
        let month = parse_digits(p2)?.try_into().ok()?;
        let day = parse_digits(p3)?.try_into().ok()?;
        (year, month, day)
    } else if p3.len() == 4 {
        let a = u32::try_from(parse_digits(p1)?).ok()?;
        let b = u32::try_from(parse_digits(p2)?).ok()?;
        let year = parse_digits(p3)? as i64;
        let conv = convention.trim();
        if conv.eq_ignore_ascii_case("dmy") {
            (year, b, a)
        } else if conv.eq_ignore_ascii_case("mdy") {
            (year, a, b)
        } else if conv.eq_ignore_ascii_case("ymd") || conv.eq_ignore_ascii_case("iso") {
            return None;
        } else if conv.is_empty() || conv.eq_ignore_ascii_case("auto") || conv == "1900" || conv == "1904" {
            if a > 12 {
                (year, b, a)
            } else if b > 12 || a == b {
                (year, a, b)
            } else {
                return None;
            }
        } else {
            return None;
        }
    } else {
        return None;
    };

    is_valid_calendar_date(year, month, day).then_some((year, month, day))
}

/// Text labels such as "pending" keep text equality. A calendar-like value needs an actual day.
pub(crate) fn unresolved_date(raw: &str, convention: &str) -> bool {
    let candidate = raw.trim().split([' ', 'T']).next().unwrap_or("");
    candidate.as_bytes().first().is_some_and(u8::is_ascii_digit)
        && candidate.matches(['-', '/', '.']).count() >= 2
        && parse_date(raw, convention).is_none()
}

pub(crate) fn parse_date_to_iso(raw: &str, convention: &str) -> Option<String> {
    let (year, month, day) = parse_date(raw, convention)?;
    Some(format!("{year:04}-{month:02}-{day:02}"))
}

pub(crate) fn parse_date_days(raw: &str, convention: &str) -> Option<i64> {
    let (year, month, day) = parse_date(raw, convention)?;
    days_from_civil(year, month, day)
}

fn days_from_civil(year: i64, month: u32, day: u32) -> Option<i64> {
    if !is_valid_calendar_date(year, month, day) {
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

    #[test]
    fn conventions_decide_ambiguous_dates_and_reject_the_wrong_order() {
        assert_eq!(parse_date_to_iso("01/02/2025", "dmy").as_deref(), Some("2025-02-01"));
        assert_eq!(parse_date_to_iso("01/02/2025", "mdy").as_deref(), Some("2025-01-02"));
        assert_eq!(parse_date_to_iso("01/02/2025", "ymd"), None);
        assert_eq!(parse_date_to_iso("14/03/2025", "ymd"), None);
        assert_eq!(parse_date_to_iso("2025-02-01", "dmy").as_deref(), Some("2025-02-01"));
        assert_eq!(parse_date_to_iso("31/02/2025", "dmy"), None);
        assert_eq!(parse_date_to_iso("4294967297/02/2025", "dmy"), None);
        assert_eq!(parse_date_to_iso("29/02/2024", "dmy").as_deref(), Some("2024-02-29"));
        assert_eq!(parse_date_to_iso("29/02/2025", "dmy"), None);
    }

    #[test]
    fn opposite_conventions_put_the_same_slash_date_30_days_apart() {
        assert_eq!(parse_date_to_iso("03/04/2026", "dmy").as_deref(), Some("2026-04-03"));
        assert_eq!(parse_date_to_iso("03/04/2026", "mdy").as_deref(), Some("2026-03-04"));
        assert_eq!(
            parse_date_days("03/04/2026", "dmy"),
            parse_date_days("2026-04-03", "dmy")
        );
        assert_eq!(
            parse_date_days("03/04/2026", "mdy"),
            parse_date_days("2026-03-04", "mdy")
        );
        assert_eq!(
            parse_date_days("03/04/2026", "dmy").unwrap() - parse_date_days("03/04/2026", "mdy").unwrap(),
            30
        );
    }

    #[test]
    fn iso_dates_name_one_calendar_day_under_every_convention() {
        for convention in ["dmy", "mdy", "ymd", "iso", "auto", "", "1900", "1904"] {
            assert_eq!(
                parse_date_to_iso("2026-04-25", convention).as_deref(),
                Some("2026-04-25"),
                "convention {convention}"
            );
        }
        assert_eq!(parse_date_to_iso("25/04/2026", "dmy").as_deref(), Some("2026-04-25"));
        assert_eq!(
            parse_date_days("25/04/2026", "dmy"),
            parse_date_days("2026-04-25", "dmy")
        );
        assert_eq!(parse_date_to_iso("25/04/2026", "mdy"), None);
    }

    #[test]
    fn ambiguous_or_invalid_dates_are_never_guessed() {
        // Both day and month fit 1..=12, so auto and ymd refuse instead of choosing an order.
        for convention in ["auto", "", "ymd", "iso"] {
            assert_eq!(
                parse_date_to_iso("03/04/2026", convention),
                None,
                "convention {convention}"
            );
        }
        // Auto reads a slash date only when one field cannot be a month.
        assert_eq!(parse_date_to_iso("25/04/2026", "auto").as_deref(), Some("2026-04-25"));
        assert_eq!(parse_date_to_iso("04/25/2026", "auto").as_deref(), Some("2026-04-25"));
        assert_eq!(parse_date_to_iso("2026/04/25", "ymd").as_deref(), Some("2026-04-25"));
        // Strict day-first also refuses impossible calendar dates, including non-leap 29 February.
        for raw in ["31/02/2026", "29/02/2026", "31/04/2026", "00/04/2026", "03/13/2026"] {
            assert_eq!(parse_date_to_iso(raw, "dmy"), None, "{raw}");
        }
        assert_eq!(parse_date_to_iso("29/02/2028", "dmy").as_deref(), Some("2028-02-29"));
        assert_eq!(parse_date_to_iso("04/25/2026", "mdy").as_deref(), Some("2026-04-25"));
        assert_eq!(parse_date_to_iso("25/04/2026", "mdy"), None);
    }
}
