//! Automatic observations about reading, printing and privacy. They support a person's review and
//! never amount to a certificate of accessibility or print readiness.
use crate::{
    archive,
    doc::{num, read_text, Doc},
    forms, inspect, outline, sign, walk,
};
use ff_core::{
    CheckArea::{self, *},
    DocumentCheck, Finding,
    Level::{self, *},
    Result,
};
use lopdf::Object;

/// Below this many pixels per inch a printed picture looks soft.
const SOFT: f64 = 150.0;

pub fn check(source: &[u8], password: Option<&str>) -> Result<DocumentCheck> {
    let doc = Doc::open(source, password)?;
    let info = inspect::info(&doc)?;
    let mut v = vec![];
    let mut add = |area: CheckArea, level: Level, code: &str, detail: String, pages: Vec<usize>| {
        v.push(Finding {
            area,
            level,
            code: code.into(),
            detail,
            pages,
        })
    };

    // One pass over the pages for everything that depends on their content.
    let (mut no_text, mut soft, mut lowest, mut clear) = (vec![], vec![], f64::MAX, vec![]);
    for (i, id) in doc.page_ids().into_iter().enumerate() {
        let Ok(c) = walk::walk(&doc, id) else { continue };
        if !c.pictures.is_empty()
            && !c
                .shows
                .iter()
                .any(|s| s.glyphs.iter().any(|g| !g.text.trim().is_empty()))
        {
            no_text.push(i);
        }
        let low = c
            .pictures
            .iter()
            .filter(|p| p.width > 16 && p.height > 16)
            .map(|p| {
                let m = p.matrix.0;
                let (w, h) = (m[0].hypot(m[1]) / 72.0, m[2].hypot(m[3]) / 72.0);
                (p.width as f64 / w.max(1e-6)).min(p.height as f64 / h.max(1e-6))
            })
            .fold(f64::MAX, f64::min);
        if low < SOFT {
            soft.push(i);
            lowest = lowest.min(low);
        }
        let res = doc.resources(id);
        let see_through = doc.sub(&res, "ExtGState").is_some_and(|g| {
            g.iter().any(|(_, s)| {
                doc.get(s).as_dict().is_ok_and(|s| {
                    ["ca", "CA"]
                        .iter()
                        .any(|k| doc.key(s, k).and_then(num).is_some_and(|a| a < 0.999))
                        || s.get(b"SMask").is_ok_and(|m| !matches!(doc.get(m), Object::Name(_)))
                })
            })
        });
        if see_through {
            clear.push(i);
        }
    }

    let count = info.pages.len();
    if info.tagged {
        add(Reading, Good, "tagged", String::new(), vec![]);
    } else {
        add(Reading, Problem, "not-tagged", String::new(), vec![]);
    }
    if info.title.is_none() {
        add(Reading, Warning, "no-title", String::new(), vec![]);
    } else {
        add(Reading, Good, "titled", String::new(), vec![]);
    }
    match &info.language {
        None => add(Reading, Warning, "no-language", String::new(), vec![]),
        Some(l) => add(Reading, Good, "language", l.clone(), vec![]),
    }
    if !no_text.is_empty() {
        add(Reading, Problem, "pictures-of-text", String::new(), no_text);
    }
    let (figures, silent) = doc
        .d
        .objects
        .values()
        .filter_map(|o| o.as_dict().ok())
        .filter(|d| {
            doc.key(d, "S")
                .is_some_and(|s| s.as_name().is_ok_and(|n| n == b"Figure"))
                && d.has(b"P")
        })
        .fold((0, 0), |a, d| {
            (
                a.0 + 1,
                a.1 + usize::from(
                    doc.key(d, "Alt")
                        .and_then(read_text)
                        .is_none_or(|t| t.trim().is_empty()),
                ),
            )
        });
    if silent > 0 {
        add(
            Reading,
            Problem,
            "no-alternative-text",
            format!("{silent} of {figures}"),
            vec![],
        );
    } else if figures > 0 {
        add(Reading, Good, "alternative-text", figures.to_string(), vec![]);
    }
    let fields = forms::fields(&doc);
    let mute = doc
        .d
        .objects
        .values()
        .filter_map(|o| o.as_dict().ok())
        .filter(|d| {
            d.has(b"FT")
                && d.has(b"T")
                && !d.has(b"TU")
                && !d.get(b"FT").is_ok_and(|t| t.as_name().is_ok_and(|n| n == b"Sig"))
        })
        .count();
    if mute > 0 {
        add(Reading, Warning, "fields-without-description", mute.to_string(), {
            let mut p: Vec<usize> = fields.iter().filter_map(|f| f.page).collect();
            p.sort_unstable();
            p.dedup();
            p
        });
    }
    if count > 20 && outline::read(&doc).is_empty() {
        add(Reading, Warning, "no-bookmarks", count.to_string(), vec![]);
    }
    add(Reading, Info, "needs-a-person", String::new(), vec![]);

    let missing = archive::missing_fonts(&doc);
    if missing.is_empty() {
        add(Printing, Good, "fonts-included", String::new(), vec![]);
    } else {
        let mut n: Vec<String> = missing.into_iter().map(|m| m.1).collect();
        n.sort();
        n.dedup();
        add(Printing, Problem, "fonts-missing", n.join(", "), vec![]);
    }
    if !soft.is_empty() {
        add(Printing, Warning, "soft-pictures", format!("{lowest:.0}"), soft);
    }
    if archive::uses_cmyk(&doc) {
        add(Printing, Info, "print-colour", String::new(), vec![]);
    } else {
        add(Printing, Info, "screen-colour", String::new(), vec![]);
    }
    let size = |i: usize| {
        let (w, h) = (info.pages[i].width.round(), info.pages[i].height.round());
        if w < h {
            (w as i32, h as i32)
        } else {
            (h as i32, w as i32)
        }
    };
    let odd: Vec<usize> = (1..count)
        .filter(|i| {
            let (a, b) = (size(*i), size(0));
            (a.0 - b.0).abs() > 2 || (a.1 - b.1).abs() > 2
        })
        .collect();
    if !odd.is_empty() {
        add(Printing, Warning, "mixed-sizes", String::new(), odd);
    }
    if !clear.is_empty() {
        add(Printing, Info, "transparency", String::new(), clear);
    }

    let mut named: Vec<&str> = vec![];
    if info.author.is_some() {
        named.push("author");
    }
    if let Some(i) = doc.info() {
        for (k, l) in [
            ("Creator", "creating program"),
            ("Producer", "producing program"),
            ("CreationDate", "creation time"),
        ] {
            if i.has(k.as_bytes()) {
                named.push(l);
            }
        }
    }
    if !named.is_empty() {
        add(Privacy, Warning, "descriptive-data", named.join(", "), vec![]);
    }
    if info.scripts > 0 {
        add(Privacy, Problem, "scripts", info.scripts.to_string(), vec![]);
    }
    if !info.attachments.is_empty() {
        add(Privacy, Warning, "attachments", info.attachments.join(", "), vec![]);
    }
    if !info.layers.is_empty() {
        add(Privacy, Warning, "layers", info.layers.join(", "), vec![]);
    }
    let notes: Vec<usize> = (0..count)
        .filter(|i| crate::annot::list(&doc, *i).is_ok_and(|a| !a.is_empty()))
        .collect();
    if !notes.is_empty() {
        add(Privacy, Warning, "comments", String::new(), notes);
    }
    // Each saved update leaves the previous version readable. Linearised files hold two markers from the start.
    let ends = source.windows(5).filter(|w| *w == b"%%EOF").count();
    let linear = source[..source.len().min(2048)]
        .windows(11)
        .any(|w| w == b"/Linearized");
    if ends > 1 + usize::from(linear) {
        add(
            Privacy,
            Warning,
            "earlier-versions",
            (ends - 1 - usize::from(linear)).to_string(),
            vec![],
        );
    }
    if !v.iter().any(|f| f.area == Privacy) {
        v.push(Finding {
            area: Privacy,
            level: Good,
            code: "nothing-hidden".into(),
            detail: String::new(),
            pages: vec![],
        });
    }
    v.sort_by_key(|f| std::cmp::Reverse(f.level));
    Ok(DocumentCheck {
        findings: v,
        signatures: if password.is_some() {
            vec![]
        } else {
            sign::verify(source)
        },
    })
}
