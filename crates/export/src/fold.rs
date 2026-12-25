//! A portable comparison key for file names: case-folded and canonically decomposed so
//! names that a case-insensitive or normalising file system treats as one do not collide.
mod data;

fn push_canonical(c: char, out: &mut String) {
    // Hangul syllables decompose algorithmically; all other canonical decompositions are in data.
    let code = c as u32;
    if (0xAC00..=0xD7A3).contains(&code) {
        let s = code - 0xAC00;
        let l = 0x1100 + s / 588;
        let v = 0x1161 + (s % 588) / 28;
        let t = 0x11A7 + s % 28;
        if let Some(ch) = char::from_u32(l) {
            out.push(ch);
        }
        if let Some(ch) = char::from_u32(v) {
            out.push(ch);
        }
        if t != 0x11A7 {
            if let Some(ch) = char::from_u32(t) {
                out.push(ch);
            }
        }
    } else if let Some(decomposed) = data::decompose(c) {
        out.push_str(decomposed);
    } else {
        out.push(c);
    }
}

fn fold_special(c: char) -> Option<&'static str> {
    Some(match c {
        'ß' | 'ẞ' => "ss",
        'ς' => "σ",
        'İ' => "i",
        'ſ' => "s",
        'ﬀ' => "ff",
        'ﬁ' => "fi",
        'ﬂ' => "fl",
        'ﬃ' => "ffi",
        'ﬄ' => "ffl",
        'ﬅ' | 'ﬆ' => "st",
        'µ' => "μ",
        _ => return None,
    })
}

/// Case-insensitive, canonically decomposed key for one file name.
pub(crate) fn key(name: &str) -> String {
    let mut decomposed = String::with_capacity(name.len());
    for c in name.chars() {
        if let Some(folded) = fold_special(c) {
            decomposed.push_str(folded);
        } else {
            push_canonical(c, &mut decomposed);
        }
    }
    let mut out = String::with_capacity(decomposed.len());
    for c in decomposed.chars() {
        if let Some(folded) = fold_special(c) {
            out.push_str(folded);
        } else {
            out.extend(c.to_lowercase());
        }
    }
    out
}

/// Portable key for a relative path with `/` separators.
pub(crate) fn rel_key(rel: &str) -> String {
    rel.split('/').map(key).collect::<Vec<_>>().join("/")
}

/// Portable key for one path component.
pub(crate) fn component_key(name: &std::ffi::OsStr) -> String {
    key(&name.to_string_lossy())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn case_and_unicode_forms_share_one_key() {
        assert_eq!(key("Report.TXT"), key("report.txt"));
        assert_eq!(key("café.txt"), key("cafe\u{301}.txt"));
        assert_eq!(rel_key("A/café.txt"), rel_key("a/cafe\u{301}.TXT"));
        assert_eq!(
            key("한글.txt"),
            key("\u{1112}\u{1161}\u{11ab}\u{1100}\u{1173}\u{11af}.txt")
        );
    }

    #[test]
    fn full_case_folding_and_ligatures_share_one_key() {
        assert_eq!(key("ss.txt"), key("ß.txt"));
        assert_eq!(key("ss.txt"), key("ẞ.txt"));
        assert_eq!(key("Σ.txt"), key("ς.txt"));
        assert_eq!(key("i.txt"), key("İ.txt"));
        assert_eq!(key("s.txt"), key("ſ.txt"));
        assert_eq!(key("fi.txt"), key("ﬁ.txt"));
        assert_eq!(key("fl.txt"), key("ﬂ.txt"));
        assert_eq!(key("ff.txt"), key("ﬀ.txt"));
        assert_eq!(key("ffi.txt"), key("ﬃ.txt"));
        assert_eq!(key("ffl.txt"), key("ﬄ.txt"));
    }
}
