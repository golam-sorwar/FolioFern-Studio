//! Portable file names from a pattern. Names derive only from the source and the result.
use ff_core::{
    recipe::{result_ending, validate_pattern},
    Expected, Operation, ResizeMode, Result,
};

#[derive(Debug, Clone, Default)]
pub struct Tokens {
    pub stem: String,
    pub ext: String,
    pub n: usize,
    pub page: Option<usize>,
    pub width: Option<u32>,
    pub height: Option<u32>,
    pub part: String,
    /// When the photo was taken, as `2024-05-31T18:04:59`.
    pub taken: Option<String>,
}

pub fn stem(name: &str) -> &str {
    match name.rsplit_once('.') {
        Some((s, e)) if !s.is_empty() && e.len() <= 8 => s,
        _ => name,
    }
}
pub fn ext(name: &str) -> &str {
    match name.rsplit_once('.') {
        Some((s, e)) if !s.is_empty() && e.len() <= 8 => e,
        _ => "",
    }
}

pub fn expand(pattern: &str, t: &Tokens) -> Result<String> {
    validate_pattern(pattern)?;
    let mut out = String::new();
    let mut rest = pattern;
    while let Some(i) = rest.find('{') {
        let before = &rest[..i];
        let end = i + rest[i..].find('}').unwrap_or(0);
        let value = match &rest[i + 1..end] {
            "stem" => t.stem.clone(),
            "ext" => t.ext.clone(),
            "n" => t.n.to_string(),
            "part" => t.part.clone(),
            // A made-up date would sort the photo to the wrong place.
            k @ ("date" | "time") => match t.taken.as_deref().and_then(|v| v.split_once('T')) {
                Some((d, _)) if k == "date" => d.to_owned(),
                Some((_, h)) => h.replace(':', "-"),
                None if k == "date" => "undated".into(),
                None => String::new(),
            },
            "page" => t.page.map_or(String::new(), |p| p.to_string()),
            "width" => t.width.map_or(String::new(), |v| v.to_string()),
            _ => t.height.map_or(String::new(), |v| v.to_string()),
        };
        rest = &rest[end + 1..];
        // With nothing to say, a token takes the mark that was to set it off with it: `survey`, not `survey-`.
        let marks = ['-', '_', ' '];
        if value.is_empty() && (rest.is_empty() || rest.starts_with('.') || rest.starts_with(marks)) {
            out += before.strip_suffix(marks).unwrap_or(before);
        } else {
            out += before;
            out += &value;
        }
    }
    out += rest;
    // Parts of a split keep distinct names even when the pattern forgets them.
    if !t.part.is_empty() && !pattern.contains("{part}") && !pattern.contains("{n}") && !pattern.contains("{page}") {
        let (s, e) = (stem(&out).to_owned(), ext(&out).to_owned());
        out = format!("{s}-{}", t.part);
        if !e.is_empty() {
            out += &format!(".{e}");
        }
    }
    if !t.ext.is_empty() && !out.to_lowercase().ends_with(&format!(".{}", t.ext.to_lowercase())) {
        out += &format!(".{}", t.ext);
    }
    Ok(sanitise(&out))
}

/// The name a result will get, as far as it is known before the work. `taken` holds when the photo was taken, or
/// nothing inside when it doesn't say. Nothing at all means that nobody looked.
pub fn forecast(
    pattern: &str,
    name: &str,
    n: usize,
    steps: &[Operation],
    taken: Option<Option<String>>,
) -> Result<Expected> {
    let pattern = if pattern.is_empty() { "{stem}.{ext}" } else { pattern };
    let (ext, several) = result_ending(name, steps);
    let size = steps.iter().rev().find_map(|s| match s {
        Operation::Resize {
            width: Some(w),
            height: Some(h),
            mode,
            never_upscale: false,
            auto_swap: false,
            ..
        } if *mode != ResizeMode::Fit => Some((*w, *h)),
        _ => None,
    });
    let open = |t: &str| pattern.contains(t);
    let exact = !several
        && ext != "…"
        && !open("{page}")
        && !open("{part}")
        && (taken.is_some() || !open("{date}") && !open("{time}"))
        && (size.is_some() || !open("{width}") && !open("{height}"));
    let shown = pattern.replace("{page}", "…").replace("{part}", "…");
    let shown = match taken {
        Some(_) => shown,
        None => shown.replace("{date}", "…").replace("{time}", "…"),
    };
    let shown = match size {
        Some(_) => shown,
        None => shown.replace("{width}", "…").replace("{height}", "…"),
    };
    let t = Tokens {
        stem: stem(name).into(),
        ext,
        n,
        width: size.map(|s| s.0),
        height: size.map(|s| s.1),
        taken: taken.flatten(),
        ..Default::default()
    };
    Ok(Expected {
        name: expand(&shown, &t)?,
        exact,
        several,
        ..Default::default()
    })
}

/// Makes a name valid on Windows, macOS and Linux without changing readable text.
pub fn sanitise(name: &str) -> String {
    let clean: String = name
        .chars()
        .map(|c| {
            if c.is_control()
                || "<>:\"/\\|?*".contains(c)
                || matches!(c, '\u{202A}'..='\u{202E}' | '\u{2066}'..='\u{2069}')
            {
                '_'
            } else {
                c
            }
        })
        .collect();
    let clean = clean.trim_end_matches(['.', ' ']).trim_start();
    let (mut s, e) = (stem(clean).trim_end().to_owned(), ext(clean).to_owned());
    let device = s.split('.').next().unwrap_or("").to_ascii_uppercase();
    let numbered = |p: &str| {
        device
            .strip_prefix(p)
            .is_some_and(|d| d.len() == 1 && d.chars().all(|c| c.is_ascii_digit()))
    };
    if ["CON", "PRN", "AUX", "NUL"].contains(&device.as_str()) || numbered("COM") || numbered("LPT") {
        s.insert(0, '_');
    }
    while s.len() > 200 {
        s.pop();
    }
    if s.is_empty() || s.chars().all(|c| c == '.') {
        s = "Untitled".into();
    }
    if e.is_empty() {
        s
    } else {
        format!("{s}.{e}")
    }
}

/// A short random token for private working names.
pub fn unique_token() -> String {
    use rand::Rng;
    format!("{:016x}", rand::rng().random::<u64>())
}

/// `name (2).ext`, `name (3).ext`, …
pub fn numbered(name: &str, n: usize) -> String {
    let (s, e) = (stem(name), ext(name));
    if e.is_empty() {
        format!("{s} ({n})")
    } else {
        format!("{s} ({n}).{e}")
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn photos_are_named_by_when_they_were_taken() {
        let mut t = Tokens {
            stem: "IMG_0042".into(),
            ext: "jpg".into(),
            taken: Some("2024-05-31T18:04:59".into()),
            ..Default::default()
        };
        let p = "{date} {time} {stem}.{ext}";
        assert_eq!(expand(p, &t).unwrap(), "2024-05-31 18-04-59 IMG_0042.jpg");
        t.taken = None;
        assert_eq!(expand("{date}-{stem}.{ext}", &t).unwrap(), "undated-IMG_0042.jpg");
    }
    #[test]
    fn a_name_has_no_loose_mark_where_there_was_nothing_to_say() {
        let t = Tokens {
            stem: "survey-".into(),
            ext: "csv".into(),
            ..Default::default()
        };
        assert_eq!(expand("{stem}-{part}.{ext}", &t).unwrap(), "survey-.csv");
        let t = Tokens {
            stem: "survey".into(),
            ..t
        };
        assert_eq!(expand("{stem}-{part}.{ext}", &t).unwrap(), "survey.csv");
        assert_eq!(expand("{stem}_{page}_{n}.{ext}", &t).unwrap(), "survey_0.csv");
        let t = Tokens {
            part: "table-02".into(),
            ..t
        };
        assert_eq!(expand("{stem}-{part}.{ext}", &t).unwrap(), "survey-table-02.csv");
    }
    #[test]
    fn patterns_and_unsafe_names() {
        let t = Tokens {
            stem: "photo".into(),
            ext: "jpg".into(),
            width: Some(600),
            height: Some(600),
            n: 3,
            ..Default::default()
        };
        assert_eq!(
            expand("{stem}-{width}x{height}.{ext}", &t).unwrap(),
            "photo-600x600.jpg"
        );
        assert_eq!(
            expand(
                "{stem}.{ext}",
                &Tokens {
                    part: "pages-001-005".into(),
                    stem: "a".into(),
                    ext: "pdf".into(),
                    ..Default::default()
                }
            )
            .unwrap(),
            "a-pages-001-005.pdf"
        );
        assert_eq!(
            expand(
                "{part}.{ext}",
                &Tokens {
                    part: "pages-001-005".into(),
                    ext: "pdf".into(),
                    ..Default::default()
                }
            )
            .unwrap(),
            "pages-001-005.pdf"
        );
        assert_eq!(expand("report", &t).unwrap(), "report.jpg");
        assert!(expand("../{stem}", &t).is_err() && expand("{user}", &t).is_err());
        for (a, b) in [
            ("CON.pdf", "_CON.pdf"),
            ("com1.txt", "_com1.txt"),
            ("a:b?.pdf", "a_b_.pdf"),
            ("...", "Untitled"),
            ("x. ", "x"),
            ("a\u{202E}fdp.exe", "a_fdp.exe"),
            ("resumé वर्ष.pdf", "resumé वर्ष.pdf"),
        ] {
            assert_eq!(sanitise(a), b);
        }
        assert!(sanitise(&("é".repeat(400) + ".pdf")).len() <= 206);
        assert_eq!(numbered("invoice.pdf", 2), "invoice (2).pdf");
    }
}
