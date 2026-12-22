//! Comments as XFDF, and as lists for people.
use crate::text;
use ff_core::{AnnotationInfo, FfError, Result, ReviewStatus};
use ff_pdf::annot::Remark;
use std::fmt::Write;

const LIMIT: usize = 64 << 20;
const MOST: usize = 50_000;
/// Longest comment and most points in one drawing that are taken over.
const WORDS: usize = 100_000;
const POINTS: usize = 200_000;

const KINDS: [(&str, &str); 12] = [
    ("text", "Text"),
    ("freetext", "FreeText"),
    ("highlight", "Highlight"),
    ("underline", "Underline"),
    ("squiggly", "Squiggly"),
    ("strikeout", "StrikeOut"),
    ("ink", "Ink"),
    ("square", "Square"),
    ("circle", "Circle"),
    ("line", "Line"),
    ("polyline", "PolyLine"),
    ("polygon", "Polygon"),
];

fn xml(s: &str) -> String {
    text::esc(
        &s.chars()
            .filter(|c| !c.is_control() || matches!(c, '\n' | '\t'))
            .collect::<String>(),
    )
    .replace('"', "&quot;")
    .replace('\n', "&#10;")
}
fn list(v: &[f64], sep: &str) -> String {
    v.iter().map(|n| format!("{n:.2}")).collect::<Vec<_>>().join(sep)
}
fn pairs(v: &[f64]) -> String {
    v.as_chunks::<2>()
        .0
        .iter()
        .map(|p| list(p, ","))
        .collect::<Vec<_>>()
        .join(";")
}
pub fn status(s: ReviewStatus) -> &'static str {
    match s {
        ReviewStatus::None => "None",
        ReviewStatus::Accepted => "Accepted",
        ReviewStatus::Rejected => "Rejected",
        ReviewStatus::Cancelled => "Cancelled",
        ReviewStatus::Completed => "Completed",
    }
}

/// Returns the file and how many comments have no form in it.
pub fn write(all: &[Remark]) -> (String, usize) {
    let mut out = String::from(
        "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<xfdf xmlns=\"http://ns.adobe.com/xfdf/\" xml:space=\"preserve\">\n<annots>\n",
    );
    let mut left = 0;
    for r in all {
        let Some((tag, _)) = KINDS.iter().find(|k| k.1 == r.kind) else {
            left += 1;
            continue;
        };
        let _ = write!(
            out,
            "<{tag} page=\"{}\" rect=\"{}\" name=\"{}\"",
            r.page,
            list(&r.rect, ","),
            xml(&r.name)
        );
        let mut put = |k: &str, v: &str| {
            if !v.is_empty() {
                let _ = write!(out, " {k}=\"{}\"", xml(v));
            }
        };
        put("title", &r.author);
        put("date", &r.date);
        put("color", &r.colour);
        put("interior-color", &r.fill);
        if let Some(a) = &r.answers {
            put("inreplyto", a);
            put("replyType", "reply");
        }
        if let Some(s) = r.state {
            put("statemodel", "Review");
            put("state", status(s));
        }
        if !matches!(r.kind.as_str(), "Text" | "FreeText") {
            put("width", &format!("{:.2}", r.width));
        }
        match r.kind.as_str() {
            "Line" if r.points.len() == 4 => {
                put("start", &list(&r.points[..2], ","));
                put("end", &list(&r.points[2..], ","));
            }
            "Highlight" | "Underline" | "Squiggly" | "StrikeOut" => put("coords", &list(&r.points, ",")),
            _ => {}
        }
        out += ">";
        if !r.contents.is_empty() {
            let _ = write!(out, "<contents>{}</contents>", xml(&r.contents));
        }
        if matches!(r.kind.as_str(), "PolyLine" | "Polygon") {
            let _ = write!(out, "<vertices>{}</vertices>", pairs(&r.points));
        }
        if !r.strokes.is_empty() {
            out += "<inklist>";
            for s in &r.strokes {
                let _ = write!(out, "<gesture>{}</gesture>", pairs(s));
            }
            out += "</inklist>";
        }
        let _ = writeln!(out, "</{tag}>");
    }
    out += "</annots>\n</xfdf>\n";
    (out, left)
}

fn numbers(s: &str) -> Option<Vec<f64>> {
    let v: Vec<f64> = s
        .split([',', ';', ' ', '\n', '\t', '\r'])
        .filter(|p| !p.is_empty())
        .take(POINTS + 1)
        .map(|p| p.parse::<f64>().ok().filter(|v| v.is_finite()))
        .collect::<Option<_>>()?;
    (v.len() <= POINTS).then_some(v)
}

/// Reads comments and how many could not be used. Scripts, files and web addresses are never taken over.
pub fn read(b: &[u8]) -> Result<(Vec<Remark>, usize)> {
    if b.len() > LIMIT {
        return Err(FfError::invalid("this comment file is too large"));
    }
    let s = std::str::from_utf8(b)
        .map_err(|_| FfError::damaged("the comment file is not valid UTF-8"))?
        .trim_start_matches('\u{FEFF}');
    let doc = roxmltree::Document::parse(s).map_err(|e| FfError::damaged(e.to_string()))?;
    if doc.root_element().tag_name().name() != "xfdf" {
        return Err(FfError::invalid("this is not a comment file in XFDF form"));
    }
    let (mut out, mut skipped) = (vec![], 0);
    let nodes = doc
        .root_element()
        .children()
        .filter(|n| n.tag_name().name() == "annots")
        .flat_map(|n| n.children())
        .filter(|n| n.is_element());
    for n in nodes {
        match remark(&n) {
            Some(r) if out.len() < MOST => out.push(r),
            _ => skipped += 1,
        }
    }
    if out.is_empty() && skipped == 0 {
        return Err(FfError::invalid("this file contains no comments"));
    }
    Ok((out, skipped))
}
fn remark(n: &roxmltree::Node) -> Option<Remark> {
    let tag = n.tag_name().name();
    let kind = KINDS.iter().find(|k| k.0 == tag)?.1;
    let at = |k: &str| n.attribute(k).unwrap_or_default();
    let short = |k: &str, most: usize| -> String { at(k).chars().filter(|c| !c.is_control()).take(most).collect() };
    let rect = <[f64; 4]>::try_from(numbers(at("rect"))?).ok()?;
    let rect = [
        rect[0].min(rect[2]),
        rect[1].min(rect[3]),
        rect[0].max(rect[2]),
        rect[1].max(rect[3]),
    ];
    let child = |k: &str| n.children().find(|c| c.tag_name().name() == k);
    let said = |c: roxmltree::Node| -> String {
        c.descendants()
            .filter(|t| t.is_text())
            .filter_map(|t| t.text())
            .collect::<String>()
    };
    // Styled words come as nested markup; only the words are kept.
    let words = child("contents")
        .or_else(|| child("contents-richtext"))
        .map(said)
        .unwrap_or_default();
    if words.chars().count() > WORDS {
        return None;
    }
    let mut points = match kind {
        "Line" => {
            let mut a = numbers(at("start"))?;
            a.extend(numbers(at("end"))?);
            (a.len() == 4).then_some(a)?
        }
        "PolyLine" | "Polygon" => numbers(&said(child("vertices")?))?,
        _ => numbers(at("coords"))?,
    };
    if points.len() % 2 == 1 {
        points.pop();
    }
    let mut strokes = vec![];
    if kind == "Ink" {
        for g in child("inklist")?
            .children()
            .filter(|c| c.tag_name().name() == "gesture")
        {
            strokes.push(numbers(&said(g))?);
        }
        if strokes.iter().map(Vec::len).sum::<usize>() > POINTS {
            return None;
        }
    }
    let answers = Some(short("inreplyto", 500)).filter(|a| !a.is_empty());
    let state = match (at("statemodel"), at("state")) {
        (_, "") => None,
        ("Marked", _) => return None,
        (_, "Accepted") => Some(ReviewStatus::Accepted),
        (_, "Rejected") => Some(ReviewStatus::Rejected),
        (_, "Cancelled") => Some(ReviewStatus::Cancelled),
        (_, "Completed") => Some(ReviewStatus::Completed),
        _ => Some(ReviewStatus::None),
    };
    if state.is_some() && answers.is_none() {
        return None;
    }
    Some(Remark {
        page: at("page").trim().parse().ok()?,
        name: short("name", 500),
        kind: kind.into(),
        rect,
        colour: short("color", 7),
        fill: short("interior-color", 7),
        contents: words.replace("\r\n", "\n").replace('\r', "\n"),
        author: short("title", 200),
        date: short("date", 40),
        answers,
        state,
        points,
        strokes,
        width: at("width").parse().ok().filter(|w: &f64| w.is_finite()).unwrap_or(1.0),
    })
}

/// Words people use for the kinds of comments.
fn kind(k: &str) -> &str {
    match k {
        "Text" => "Note",
        "FreeText" => "Text box",
        "StrikeOut" => "Strikethrough",
        "Squiggly" => "Wavy underline",
        "Ink" => "Drawing",
        "Square" => "Rectangle",
        "Circle" => "Ellipse",
        k => k,
    }
}
pub fn csv(all: &[AnnotationInfo]) -> String {
    let mut rows: Vec<Vec<String>> = vec![[
        "Number",
        "Page",
        "Kind",
        "Author",
        "Date",
        "Comment",
        "Reply to",
        "Decision",
        "Decided by",
    ]
    .map(String::from)
    .to_vec()];
    for (i, a) in all.iter().enumerate() {
        let to = a
            .reply_to
            .and_then(|t| all.iter().position(|o| o.page == a.page && o.index == t));
        rows.push(vec![
            (i + 1).to_string(),
            (a.page + 1).to_string(),
            if to.is_some() { "Reply" } else { kind(&a.kind) }.into(),
            a.author.clone(),
            a.modified.clone().unwrap_or_default(),
            a.contents.clone(),
            to.map(|t| (t + 1).to_string()).unwrap_or_default(),
            if a.status == ReviewStatus::None {
                ""
            } else {
                status(a.status)
            }
            .into(),
            a.status_by.clone(),
        ]);
    }
    text::csv(&rows)
}
/// Signs that would be read as formatting are taken literally.
pub fn plain(s: &str) -> String {
    let mut out = String::new();
    for c in s.chars() {
        if matches!(c, '\\' | '`' | '*' | '_' | '[' | ']' | '<' | '>' | '#' | '|' | '~') {
            out.push('\\');
        }
        out.push(if c == '\n' || c == '\r' { ' ' } else { c });
    }
    out
}
pub fn markdown(all: &[AnnotationInfo], title: &str) -> String {
    let mut out = format!("# Comments on {}\n", plain(title));
    let mut page = None;
    fn thread(out: &mut String, all: &[AnnotationInfo], a: &AnnotationInfo, depth: usize) {
        let who = if a.author.is_empty() { "No name" } else { &a.author };
        let _ = write!(out, "{}- **{}**", "  ".repeat(depth), plain(who));
        if depth == 0 {
            let _ = write!(out, ", {}", kind(&a.kind).to_lowercase());
        }
        if let Some(m) = &a.modified {
            let _ = write!(out, ", {m}");
        }
        if a.status != ReviewStatus::None {
            let _ = write!(out, ", {}", status(a.status).to_lowercase());
            if !a.status_by.is_empty() {
                let _ = write!(out, " by {}", plain(&a.status_by));
            }
        }
        let words = if a.contents.trim().is_empty() {
            "no text".into()
        } else {
            plain(a.contents.trim())
        };
        let _ = writeln!(out, ": {words}");
        if depth < 12 {
            for r in all.iter().filter(|r| r.page == a.page && r.reply_to == Some(a.index)) {
                thread(out, all, r, depth + 1);
            }
        }
    }
    for a in all.iter().filter(|a| a.reply_to.is_none()) {
        if page != Some(a.page) {
            let _ = write!(out, "\n## Page {}\n\n", a.page + 1);
            page = Some(a.page);
        }
        thread(&mut out, all, a, 0);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn round_trip_keeps_places_and_answers() {
        let r = Remark {
            page: 1,
            name: "a<b".into(),
            kind: "Ink".into(),
            rect: [1.0, 2.0, 30.0, 40.0],
            colour: "#ff0000".into(),
            contents: "two\nlines & \"signs\"".into(),
            author: "Ada".into(),
            date: "D:20260131093000Z".into(),
            strokes: vec![vec![1.0, 2.0, 3.0, 4.0], vec![5.0, 6.0, 7.0, 8.0]],
            width: 2.0,
            ..Default::default()
        };
        let a = Remark {
            page: 1,
            name: "c".into(),
            kind: "Text".into(),
            rect: [1.0, 2.0, 2.0, 3.0],
            answers: Some("a<b".into()),
            state: Some(ReviewStatus::Rejected),
            width: 1.0,
            ..Default::default()
        };
        let (s, left) = write(&[r.clone(), a.clone()]);
        assert_eq!(left, 0);
        assert_eq!(read(s.as_bytes()).unwrap(), (vec![r, a], 0));
    }
    #[test]
    fn hostile_files_are_refused_or_reduced() {
        assert!(read(b"<html/>").is_err());
        assert!(read(b"<!DOCTYPE x [<!ENTITY a \"b\">]><xfdf><annots/></xfdf>").is_err());
        let s = r#"<xfdf><annots>
            <fileattachment page="0" rect="0,0,1,1"/>
            <link page="0" rect="0,0,1,1"><OnActivation><Action><URI Name="http://example.com"/></Action></OnActivation></link>
            <square page="0" rect="0,0,nan,1"/>
            <text page="-1" rect="0,0,1,1"/>
            <highlight page="0" rect="9,9,1,1"><contents-richtext><body><p>kept <b>words</b></p></body></contents-richtext></highlight>
        </annots></xfdf>"#;
        let (v, skipped) = read(s.as_bytes()).unwrap();
        assert_eq!((v.len(), skipped), (1, 4));
        assert_eq!(v[0].contents, "kept words");
        assert_eq!(v[0].rect, [1.0, 1.0, 9.0, 9.0]);
    }
}
