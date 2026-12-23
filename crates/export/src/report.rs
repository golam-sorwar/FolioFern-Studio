//! Lists what a transfer did. It names files by their place inside the chosen folder, never the folder's own
//! place, the computer or the person.
use ff_core::{FileState, LeftOut, LeftOutWhy, ListFormat, TransferRow};
use serde_json::json;

fn state(s: FileState) -> &'static str {
    match s {
        FileState::Waiting => "not copied",
        FileState::Copying | FileState::Checking => "not finished",
        FileState::Copied => "copied and compared",
        FileState::Moved => "moved and compared",
        FileState::Kept => "copied and compared, original kept",
        FileState::Present => "already there with the same content",
        FileState::Skipped => "skipped, name taken",
        FileState::Failed => "failed",
    }
}
fn why(w: LeftOutWhy) -> &'static str {
    match w {
        LeftOutWhy::Link => "left out, a link",
        LeftOutWhy::Special => "left out, not a regular file",
        LeftOutWhy::Unreadable => "left out, can't be read",
        LeftOutWhy::TooDeep => "left out, too many folders inside each other",
        LeftOutWhy::Hidden => "left out, hidden",
    }
}
/// One line of any format.
struct Line<'a> {
    name: &'a str,
    saved: &'a str,
    bytes: Option<u64>,
    state: &'static str,
    digest: &'a str,
    reason: String,
}

/// Spreadsheets run a cell that begins like a formula, so such a name gets a mark in front.
fn cell(s: &str) -> String {
    let risky = s.starts_with(['=', '+', '-', '@', '\t', '\r']);
    let s = if risky { format!("'{s}") } else { s.to_owned() };
    if s.contains(['"', ',', ';', '\n', '\r', '\'']) {
        format!("\"{}\"", s.replace('"', "\"\""))
    } else {
        s
    }
}
fn markdown(s: &str) -> String {
    let mut o = String::with_capacity(s.len());
    for c in s.chars() {
        match c {
            '\\' | '|' | '`' | '*' | '_' | '[' | ']' | '<' | '>' | '#' | '!' | '~' | '&' => o.extend(['\\', c]),
            c if c.is_control() => o.push(' '),
            c => o.push(c),
        }
    }
    o
}

pub fn write(format: ListFormat, rows: &[TransferRow], left_out: &[LeftOut], unnamed: usize) -> String {
    let lines: Vec<Line> = rows
        .iter()
        .map(|r| Line {
            name: &r.name,
            saved: r.saved.as_deref().unwrap_or(""),
            bytes: Some(r.bytes),
            state: state(r.state),
            digest: r.digest.as_deref().unwrap_or(""),
            reason: r.error.as_ref().map(ToString::to_string).unwrap_or_default(),
        })
        .chain(left_out.iter().map(|l| Line {
            name: &l.name,
            saved: "",
            bytes: None,
            state: why(l.why),
            digest: "",
            reason: String::new(),
        }))
        .collect();
    let size = |b: Option<u64>| b.map(|b| b.to_string()).unwrap_or_default();
    match format {
        ListFormat::Csv => {
            let mut o = String::from("File,Saved as,Bytes,Result,SHA-256,Reason\r\n");
            for l in &lines {
                let c = [l.name, l.saved, &size(l.bytes), l.state, l.digest, &l.reason].map(cell);
                o += &c.join(",");
                o += "\r\n";
            }
            if unnamed > 0 {
                o += &format!(",,,{unnamed} more left out,,\r\n");
            }
            o
        }
        ListFormat::Json => {
            let files: Vec<_> = lines
                .iter()
                .map(|l| {
                    let mut v = json!({"file": l.name, "result": l.state});
                    for (k, x) in [("savedAs", l.saved), ("sha256", l.digest), ("reason", &l.reason)] {
                        if !x.is_empty() {
                            v[k] = json!(x);
                        }
                    }
                    if let Some(b) = l.bytes {
                        v["bytes"] = json!(b);
                    }
                    v
                })
                .collect();
            let v = json!({"files": files, "moreLeftOut": unnamed});
            format!("{}\n", serde_json::to_string_pretty(&v).unwrap_or_default())
        }
        ListFormat::Markdown => {
            let count = |s: &[FileState]| rows.iter().filter(|r| s.contains(&r.state)).count();
            let done = [FileState::Copied, FileState::Moved, FileState::Kept, FileState::Present];
            let mut o = format!(
                "# Copied files\n\n{} of {} files are at the destination and were compared byte for byte. {} failed, {} were skipped.\n\n| File | Saved as | Bytes | Result | SHA-256 | Reason |\n| --- | --- | ---: | --- | --- | --- |\n",
                count(&done),
                rows.len(),
                count(&[FileState::Failed]),
                count(&[FileState::Skipped]),
            );
            for l in &lines {
                let (name, saved, reason) = (markdown(l.name), markdown(l.saved), markdown(&l.reason));
                o += &format!(
                    "| {name} | {saved} | {} | {} | {} | {reason} |\n",
                    size(l.bytes),
                    l.state,
                    l.digest
                );
            }
            if unnamed > 0 {
                o += &format!("\n{unnamed} more were left out.\n");
            }
            o
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn names_cannot_become_formulas_or_break_the_table() {
        let row = |name: &str| TransferRow {
            name: name.into(),
            bytes: 3,
            state: FileState::Copied,
            saved: None,
            digest: Some("ab".into()),
            error: None,
        };
        let rows = [row("=1+1.txt"), row("a|b\n.txt"), row("say \"hi\", now.txt")];
        let gone = [LeftOut {
            name: "to".into(),
            why: LeftOutWhy::Link,
        }];
        let csv = write(ListFormat::Csv, &rows, &gone, 2);
        assert!(csv.contains("\"'=1+1.txt\",,3,") && csv.contains("\"say \"\"hi\"\", now.txt\""));
        assert!(csv.contains("to,,,\"left out, a link\",,") && csv.contains("2 more left out"));
        let md = write(ListFormat::Markdown, &rows, &gone, 0);
        assert!(md.contains("a\\|b .txt") && md.contains("3 of 3 files"));
        let v: serde_json::Value = serde_json::from_str(&write(ListFormat::Json, &rows, &gone, 0)).unwrap();
        assert_eq!(
            (v["files"].as_array().unwrap().len(), &v["files"][0]["sha256"]),
            (4, &json!("ab"))
        );
    }
}
