//! Page selection strings. Numbers are one-based physical positions.
use crate::{FfError, Result};

/// Parses `1,3-5,8,last`, `all`, `selected`, `odd`, `even`, `reverse`.
/// Returns zero-based indexes in the written order, duplicates retained.
pub fn parse_sequence(spec: &str, count: usize, selected: &[usize]) -> Result<Vec<usize>> {
    let bad = |m: String| FfError::invalid(m);
    let number = |s: &str| -> Result<usize> {
        let s = s.trim();
        let n = if s.eq_ignore_ascii_case("last") {
            count
        } else {
            if s.is_empty() || !s.bytes().all(|b| b.is_ascii_digit()) {
                return Err(bad(format!("“{s}” is not a page number")));
            }
            s.parse().map_err(|_| bad(format!("“{s}” is not a page number")))?
        };
        if n == 0 {
            return Err(bad("page numbers start at 1".into()));
        }
        if n > count {
            return Err(bad(format!("page {n} does not exist; the document has {count}")));
        }
        Ok(n - 1)
    };
    let mut out = Vec::new();
    for part in spec.split(',') {
        let part = part.trim();
        match part.to_ascii_lowercase().as_str() {
            "" => return Err(bad("the page list has an empty entry".into())),
            "all" => out.extend(0..count),
            "odd" => out.extend((0..count).step_by(2)),
            "even" => out.extend((1..count).step_by(2)),
            "reverse" => out.extend((0..count).rev()),
            "selected" => {
                if let Some(p) = selected.iter().find(|&&p| p >= count) {
                    return Err(bad(format!("page {} does not exist", p + 1)));
                }
                out.extend_from_slice(selected)
            }
            _ => match part.split_once('-') {
                Some((a, b)) => {
                    let (a, b) = (number(a)?, number(b)?);
                    if a <= b {
                        out.extend(a..=b)
                    } else {
                        out.extend((b..=a).rev())
                    }
                }
                None => out.push(number(part)?),
            },
        }
    }
    Ok(out)
}

/// As [`parse_sequence`], but as a sorted set.
pub fn parse_set(spec: &str, count: usize) -> Result<Vec<usize>> {
    let mut v = parse_sequence(spec, count, &[])?;
    v.sort_unstable();
    v.dedup();
    Ok(v)
}

pub fn roman(mut n: u32, upper: bool) -> String {
    const T: [(u32, &str); 13] = [
        (1000, "m"),
        (900, "cm"),
        (500, "d"),
        (400, "cd"),
        (100, "c"),
        (90, "xc"),
        (50, "l"),
        (40, "xl"),
        (10, "x"),
        (9, "ix"),
        (5, "v"),
        (4, "iv"),
        (1, "i"),
    ];
    let mut s = String::new();
    for (v, r) in T {
        while n >= v {
            s.push_str(r);
            n -= v;
        }
    }
    if upper {
        s.to_uppercase()
    } else {
        s
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn sequences() {
        assert_eq!(parse_sequence("1,3-5,8,last", 9, &[]).unwrap(), [0, 2, 3, 4, 7, 8]);
        assert_eq!(parse_sequence("reverse", 3, &[]).unwrap(), [2, 1, 0]);
        assert_eq!(parse_sequence("5-3", 9, &[]).unwrap(), [4, 3, 2]);
        assert_eq!(parse_sequence("odd", 5, &[]).unwrap(), [0, 2, 4]);
        assert_eq!(parse_sequence("even", 5, &[]).unwrap(), [1, 3]);
        assert_eq!(parse_sequence("1,1", 5, &[]).unwrap(), [0, 0]);
        assert_eq!(parse_sequence("selected", 5, &[3, 1]).unwrap(), [3, 1]);
        assert_eq!(parse_set("3,1,3,1-2", 5).unwrap(), [0, 1, 2]);
    }
    #[test]
    fn rejects() {
        for s in ["0", "10", "1-", "-3", "a", "1,,2", "", "1-2-3", "+1", "1.5", "0-2"] {
            assert!(parse_sequence(s, 9, &[]).is_err(), "{s}");
        }
        assert!(parse_sequence("selected", 2, &[7]).is_err());
    }
    #[test]
    fn numerals() {
        assert_eq!(roman(1994, true), "MCMXCIV");
        assert_eq!(roman(4, false), "iv");
    }
}
