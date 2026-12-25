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
    PageKind, PageNote, Result,
};
use lopdf::Object;

/// What every page is made of. Pages that can't be read count as empty.
pub fn pages(doc: &Doc) -> Vec<PageNote> {
    let one = |id| -> Option<PageNote> {
        let c = walk::walk(doc, id).ok()?;
        let kind = crate::inspect::kind(&c, &doc.geo(id).ok()?);
        let glyphs = || {
            c.shows
                .iter()
                .flat_map(|s| s.glyphs.iter().map(move |g| (g, s)))
                .filter(|(g, _)| !g.text.trim().is_empty())
        };
        let letters = glyphs().count();
        let side = |p: &walk::Picture| {
            let m = p.matrix.0;
            (m[0].hypot(m[1]), m[2].hypot(m[3]))
        };
        let dpi = c
            .pictures
            .iter()
            .filter(|p| p.width > 16 && p.height > 16)
            .map(|p| {
                let (w, h) = side(p);
                (p.width as f64 * 72.0 / w.max(1e-6)).min(p.height as f64 * 72.0 / h.max(1e-6))
            })
            .fold(f64::MAX, f64::min);
        Some(PageNote {
            kind,
            letters,
            unknown: glyphs().filter(|(g, _)| g.text.contains('\u{FFFD}')).count(),
            boxes: glyphs()
                .filter(|(g, s)| g.code == 0 && s.font.is_wide() && s.mode != 3)
                .count(),
            dpi: (dpi < f64::MAX).then_some(dpi as f32),
        })
    };
    doc.page_ids()
        .into_iter()
        .map(|id| one(id).unwrap_or_default())
        .collect()
}

/// Below this many pixels per inch a printed picture looks soft.
const SOFT: f64 = 150.0;

pub fn check(source: &[u8], password: Option<&str>) -> Result<DocumentCheck> {
    check_with(source, password, &[])
}
/// The same, following signers to certificates the person chose to trust.
pub fn check_with(source: &[u8], password: Option<&str>, trusted: &[x509_cert::Certificate]) -> Result<DocumentCheck> {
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
    let notes = pages(&doc);
    let (mut no_text, mut soft, mut lowest, mut clear) = (vec![], vec![], f64::MAX, vec![]);
    let (mut unknown, mut boxes) = (vec![], vec![]);
    for (i, id) in doc.page_ids().into_iter().enumerate() {
        let n = &notes[i];
        if n.kind == PageKind::Scan {
            no_text.push(i);
        }
        if let Some(low) = n.dpi.map(f64::from).filter(|d| *d < SOFT) {
            soft.push(i);
            lowest = lowest.min(low);
        }
        if n.unknown > 0 {
            unknown.push(i);
        }
        if n.boxes > 0 {
            boxes.push(i);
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
    if !boxes.is_empty() {
        let n: usize = notes.iter().map(|p| p.boxes).sum();
        add(Printing, Problem, "empty-boxes", n.to_string(), boxes);
    }
    if !unknown.is_empty() {
        let n: usize = notes.iter().map(|p| p.unknown).sum();
        add(Reading, Problem, "unknown-letters", n.to_string(), unknown);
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
    let text_issues = crate::clean::text_issues(&doc);
    let suspicious: Vec<_> = text_issues.iter().filter(|i| i.suspicious).collect();
    if !suspicious.is_empty() {
        let mut kinds: Vec<&str> = Vec::new();
        for issue in &suspicious {
            if !kinds.contains(&issue.kind) {
                kinds.push(issue.kind);
            }
        }
        let mut pages: Vec<usize> = suspicious.iter().map(|i| i.page).collect();
        pages.sort_unstable();
        pages.dedup();
        add(Privacy, Warning, "hidden-text", kinds.join(", "), pages);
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
    let commented: Vec<usize> = (0..count)
        .filter(|i| crate::annot::list(&doc, *i).is_ok_and(|a| !a.is_empty()))
        .collect();
    if !commented.is_empty() {
        add(Privacy, Warning, "comments", String::new(), commented);
    }
    // Each saved update leaves the previous version readable.
    let earlier = crate::clean::earlier(source);
    if earlier > 0 {
        add(Privacy, Warning, "earlier-versions", earlier.to_string(), vec![]);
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
        pages: notes,
        findings: v,
        signatures: if password.is_some() {
            vec![]
        } else {
            sign::verify_with(source, trusted)
        },
    })
}
