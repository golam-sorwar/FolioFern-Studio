//! Print settings of a workbook, changed in a copy before it is converted.
use crate::{
    office::{attribute, tags, unescape},
    ooxml::{package, x},
};
use ff_core::{FfError, OfficeOptions, Result};
use std::io::Read;

pub fn wanted(o: &OfficeOptions) -> bool {
    !o.sheets.trim().is_empty()
        || !o.range.trim().is_empty()
        || o.fit_width
        || o.heading_rows > 0
        || o.landscape.is_some()
}
/// Names of the sheets, and whether each is hidden.
pub fn list(workbook: &str) -> Vec<(String, bool)> {
    tags(workbook, "sheet")
        .filter_map(|t| {
            let hidden = matches!(attribute(t, "state"), Some("hidden" | "veryHidden"));
            Some((unescape(attribute(t, "name")?), hidden))
        })
        .collect()
}
/// A range such as A1:F40 with fixed references.
fn range(t: &str) -> Result<String> {
    let bad = || FfError::invalid("write the cells to print as in A1:F40");
    let cell = |s: &str| -> Option<(u32, u32, String)> {
        let s = s.trim().replace('$', "").to_ascii_uppercase();
        let n = s.find(|c: char| c.is_ascii_digit())?;
        let (c, r) = s.split_at(n);
        let row: u32 = r.parse().ok().filter(|r| (1..=1_048_576).contains(r))?;
        let col = c.bytes().try_fold(0u32, |a, b| {
            b.is_ascii_uppercase().then(|| a * 26 + (b - b'A') as u32 + 1)
        })?;
        ((1..=3).contains(&c.len()) && col <= 16_384).then(|| (col, row, format!("${c}${row}")))
    };
    let (a, b) = t.split_once(':').ok_or_else(bad)?;
    let (a, b) = (cell(a).ok_or_else(bad)?, cell(b).ok_or_else(bad)?);
    if a.0 > b.0 || a.1 > b.1 {
        return Err(bad());
    }
    Ok(format!("{}:{}", a.2, b.2))
}
/// Numbers and names of sheets, in any order.
fn chosen(text: &str, all: &[(String, bool)]) -> Result<Vec<usize>> {
    if text.trim().is_empty() {
        return Ok((0..all.len()).filter(|i| !all[*i].1).collect());
    }
    // A name may hold a comma itself.
    if let Some(i) = all.iter().position(|s| s.0 == text.trim()) {
        return Ok(vec![i]);
    }
    let mut v = vec![];
    for t in text.split(',').map(str::trim).filter(|t| !t.is_empty()) {
        let i = all.iter().position(|s| s.0.to_lowercase() == t.to_lowercase());
        let n = || {
            t.parse::<usize>()
                .ok()
                .filter(|n| (1..=all.len()).contains(n))
                .map(|n| n - 1)
        };
        v.push(i.or_else(n).ok_or_else(|| {
            let names: Vec<&str> = all.iter().map(|s| s.0.as_str()).collect();
            FfError::invalid(format!("there is no sheet “{t}”; the file has {}", names.join(", ")))
        })?);
    }
    Ok(v)
}
/// Replaces or adds attributes of a tag.
fn with(tag: &str, set: &[(&str, String)]) -> String {
    let mut t = tag.to_owned();
    for (k, v) in set {
        if let Some(old) = attribute(&t, k) {
            let at = old.as_ptr() as usize - t.as_ptr() as usize;
            t.replace_range(at..at + old.len(), v);
        } else {
            let end = t.trim_end_matches('/').trim_end().len();
            t.insert_str(end, &format!(" {k}=\"{v}\""));
        }
    }
    t
}
/// Changes every tag with a name.
fn each(xml: &str, name: &str, f: &mut dyn FnMut(usize, &str) -> String) -> String {
    let (mut out, mut rest, mut n) = (String::with_capacity(xml.len() + 200), xml, 0);
    let open = format!("<{name}");
    while let Some(i) = rest.find(&open) {
        let after = &rest[i + open.len()..];
        if !after.starts_with(|c: char| c.is_whitespace() || c == '/' || c == '>') {
            out += &rest[..i + open.len()];
            rest = after;
            continue;
        }
        let end = i + rest[i..].find('>').unwrap_or(rest.len() - i - 1);
        out += &rest[..i];
        out += &f(n, &rest[i..end]);
        rest = &rest[end..];
        n += 1;
    }
    out + rest
}

pub fn arrange(b: &[u8], o: &OfficeOptions) -> Result<Vec<u8>> {
    let bad = |_| FfError::damaged("the workbook is damaged");
    let mut z = zip::ZipArchive::new(std::io::Cursor::new(b)).map_err(bad)?;
    let mut parts: Vec<(String, Vec<u8>)> = vec![];
    for i in 0..z.len() {
        let mut f = z.by_index(i).map_err(bad)?;
        if f.is_dir() {
            continue;
        }
        let name = f.name().map_err(bad)?.to_string();
        let mut v = vec![];
        f.read_to_end(&mut v)?;
        parts.push((name, v));
    }
    let text = |parts: &[(String, Vec<u8>)], n: &str| {
        let p = parts.iter().find(|p| p.0 == n);
        p.map(|p| String::from_utf8_lossy(&p.1).into_owned())
            .unwrap_or_default()
    };
    let mut book = text(&parts, "xl/workbook.xml");
    let all = list(&book);
    if all.is_empty() {
        return Err(FfError::unsupported("this kind of workbook; save it as .xlsx first"));
    }
    let on = chosen(&o.sheets, &all)?;
    let area = Some(o.range.trim()).filter(|r| !r.is_empty()).map(range).transpose()?;
    // Sheets that are left out are hidden, because hidden sheets aren't printed.
    let mut ids = vec![];
    book = each(&book, "sheet", &mut |i, t| {
        ids.push(attribute(t, "r:id").unwrap_or("").to_owned());
        with(
            t,
            &[("state", if on.contains(&i) { "visible" } else { "hidden" }.into())],
        )
    });
    let front = on.iter().min().copied().unwrap_or(0).to_string();
    book = each(&book, "workbookView", &mut |_, t| {
        with(t, &[("activeTab", front.clone()), ("firstSheet", front.clone())])
    });
    let mut names = String::new();
    for i in &on {
        let quoted = format!("'{}'", all[*i].0.replace('\'', "''"));
        let mut name = |kind: &str, to: String| {
            // A new setting replaces the one in the file.
            let old = format!("_xlnm.{kind}");
            while let Some(from) = book.match_indices("<definedName ").map(|m| m.0).find(|f| {
                let t = &book[*f..];
                let t = &t[..t.find('>').unwrap_or(t.len())];
                attribute(t, "name") == Some(&old) && attribute(t, "localSheetId") == Some(&i.to_string())
            }) {
                let end = book[from..]
                    .find("</definedName>")
                    .map_or(book.len(), |e| from + e + 14);
                book.replace_range(from..end, "");
            }
            names += &format!(
                "<definedName name=\"{old}\" localSheetId=\"{i}\">{}</definedName>",
                x(&to)
            );
        };
        if let Some(a) = &area {
            name("Print_Area", format!("{quoted}!{a}"));
        }
        if o.heading_rows > 0 {
            name("Print_Titles", format!("{quoted}!$1:${}", o.heading_rows.min(1000)));
        }
    }
    if !names.is_empty() {
        if let Some(i) = book.find("</definedNames>") {
            book.insert_str(i, &names);
        } else {
            let after = ["</externalReferences>", "</functionGroups>", "</sheets>"];
            let at = after.iter().find_map(|t| book.find(t).map(|i| i + t.len()));
            let at = at.ok_or_else(|| FfError::damaged("the workbook is damaged"))?;
            book.insert_str(at, &format!("<definedNames>{names}</definedNames>"));
        }
    }
    let links = text(&parts, "xl/_rels/workbook.xml.rels");
    if o.fit_width || o.landscape.is_some() {
        for i in &on {
            let to = tags(&links, "Relationship").find(|t| attribute(t, "Id") == Some(&ids[*i]));
            let Some(to) = to.and_then(|t| attribute(t, "Target")) else {
                continue;
            };
            let path = to.strip_prefix('/').map_or_else(|| format!("xl/{to}"), str::to_owned);
            let xml = page(&text(&parts, &path), o);
            if let Some(p) = parts.iter_mut().find(|p| p.0 == path) {
                p.1 = xml.into_bytes();
            }
        }
    }
    if let Some(p) = parts.iter_mut().find(|p| p.0 == "xl/workbook.xml") {
        p.1 = book.into_bytes();
    }
    package(&parts)
}
/// Orientation and scale of one sheet.
fn page(xml: &str, o: &OfficeOptions) -> String {
    let mut s = xml.to_owned();
    if o.fit_width {
        const FIT: &str = "<pageSetUpPr fitToPage=\"1\"/>";
        s = each(&s, "pageSetUpPr", &mut |_, t| with(t, &[("fitToPage", "1".into())]));
        if !s.contains("<pageSetUpPr") {
            if let Some(i) = s.find("</sheetPr>") {
                s.insert_str(i, FIT);
            } else if let Some(i) = s.find("<sheetPr") {
                let end = i + s[i..].find("/>").unwrap_or(0);
                s.replace_range(end..end + 2, &format!(">{FIT}</sheetPr>"));
            } else if let Some(i) = s.find("<worksheet") {
                let end = i + s[i..].find('>').unwrap_or(0) + 1;
                s.insert_str(end, &format!("<sheetPr>{FIT}</sheetPr>"));
            }
        }
    }
    let mut set = vec![];
    if let Some(l) = o.landscape {
        set.push(("orientation", if l { "landscape" } else { "portrait" }.to_owned()));
    }
    if o.fit_width {
        set.extend([("fitToWidth", "1".to_owned()), ("fitToHeight", "0".to_owned())]);
    }
    if tags(&s, "pageSetup").next().is_some() {
        return each(&s, "pageSetup", &mut |_, t| with(t, &set));
    }
    let new = with("<pageSetup/", &set) + ">";
    // The format fixes the order of what follows the cells.
    let next = [
        "<headerFooter",
        "<rowBreaks",
        "<colBreaks",
        "<customProperties",
        "<cellWatches",
        "<ignoredErrors",
        "<smartTags",
        "<drawing",
        "<legacyDrawing",
        "<picture",
        "<oleObjects",
        "<controls",
        "<webPublishItems",
        "<tableParts",
        "<extLst",
        "</worksheet>",
    ];
    if let Some(i) = next.iter().filter_map(|t| s.find(t)).min() {
        s.insert_str(i, &new);
    }
    s
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn sheets_and_ranges_are_understood_or_refused() {
        let all = [
            ("Sales".to_string(), false),
            ("Notes, old".into(), true),
            ("2024".into(), false),
        ];
        assert_eq!(chosen("", &all).unwrap(), [0, 2]);
        assert_eq!(chosen("sales, 2", &all).unwrap(), [0, 1]);
        assert_eq!(chosen("Notes, old", &all).unwrap(), [1]);
        assert_eq!(chosen("2024", &all).unwrap(), [2], "a name comes before a number");
        assert!(chosen("Costs", &all).is_err() && chosen("9", &all).is_err());
        assert_eq!(range("a1:F40").unwrap(), "$A$1:$F$40");
        for bad in ["A1", "F4:A1", "A0:B2", "=X:Y", "A1:ZZZZ9"] {
            assert!(range(bad).is_err(), "{bad}");
        }
    }
    #[test]
    fn page_settings_go_where_the_format_expects_them() {
        let o = OfficeOptions {
            fit_width: true,
            landscape: Some(true),
            ..Default::default()
        };
        let s = page(
            "<worksheet a=\"b\"><sheetData/><pageMargins left=\"1\"/><drawing r:id=\"x\"/></worksheet>",
            &o,
        );
        assert_eq!(s, "<worksheet a=\"b\"><sheetPr><pageSetUpPr fitToPage=\"1\"/></sheetPr><sheetData/><pageMargins left=\"1\"/><pageSetup orientation=\"landscape\" fitToWidth=\"1\" fitToHeight=\"0\"/><drawing r:id=\"x\"/></worksheet>");
        let s = page("<worksheet><sheetPr codeName=\"A\"/><sheetData/><pageSetup orientation=\"portrait\" r:id=\"1\"/></worksheet>", &o);
        assert!(
            s.contains("<sheetPr codeName=\"A\"><pageSetUpPr")
                && s.contains("<pageSetup orientation=\"landscape\" r:id=\"1\" fitToWidth"),
            "{s}"
        );
    }
}
