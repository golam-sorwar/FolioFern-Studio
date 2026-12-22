//! Plain text, Markdown, HTML and CSV from a page layout.
use crate::layout::{Block, PageLayout, Span};

pub fn esc(s: &str) -> String {
    s.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
}
/// Words of a person as one safe line of Markdown.
pub fn plain_line(s: &str) -> String {
    md(&s.split_whitespace().collect::<Vec<_>>().join(" "))
}
pub(crate) fn md(s: &str) -> String {
    let mut o = String::with_capacity(s.len());
    for c in s.chars() {
        if matches!(c, '\\' | '`' | '*' | '_' | '[' | ']' | '<' | '>' | '|') {
            o.push('\\');
        }
        o.push(c);
    }
    if o.starts_with(['#', '+', '-']) {
        o.insert(0, '\\');
    }
    o
}
fn styled(spans: &[Span], f: impl Fn(&str) -> String, b: (&str, &str), i: (&str, &str)) -> String {
    spans
        .iter()
        .map(|s| {
            let t = f(s.text.trim());
            if t.is_empty() {
                return s.text.clone();
            }
            let (pre, post) = (
                if s.text.starts_with(' ') { " " } else { "" },
                if s.text.ends_with(' ') { " " } else { "" },
            );
            let t = if s.italic { format!("{}{t}{}", i.0, i.1) } else { t };
            let t = if s.bold { format!("{}{t}{}", b.0, b.1) } else { t };
            format!("{pre}{t}{post}")
        })
        .collect()
}

/// Whether the first letter with a direction runs from right to left.
pub fn rtl(s: &str) -> bool {
    s.chars()
        .find(|c| c.is_alphabetic())
        .is_some_and(|c| matches!(c, '\u{590}'..='\u{8FF}' | '\u{FB1D}'..='\u{FDFF}' | '\u{FE70}'..='\u{FEFC}'))
}
pub fn plain(p: &[PageLayout]) -> String {
    p.iter()
        .map(|p| p.blocks.iter().map(Block::text).collect::<Vec<_>>().join("\n\n"))
        .collect::<Vec<_>>()
        .join("\n\n\u{c}")
        + "\n"
}

pub fn markdown(p: &[PageLayout]) -> String {
    let mut o = String::new();
    let mut n = 0;
    for b in p.iter().flat_map(|p| &p.blocks) {
        n = if matches!(b, Block::Item { ordered: true, .. }) {
            n + 1
        } else {
            0
        };
        o += &match b {
            Block::Heading { level, text, .. } => format!("{} {}\n\n", "#".repeat(*level as usize), md(text)),
            Block::Paragraph { spans, .. } => styled(spans, md, ("**", "**"), ("*", "*")) + "\n\n",
            Block::Item { ordered, text, .. } => {
                if *ordered {
                    format!("{n}. {}\n", md(text))
                } else {
                    format!("- {}\n", md(text))
                }
            }
            Block::Table { rows, .. } => {
                let line =
                    |r: &Vec<String>| format!("| {} |\n", r.iter().map(|c| md(c)).collect::<Vec<_>>().join(" | "));
                let mut t = line(&rows[0]) + &format!("|{}\n", " --- |".repeat(rows[0].len()));
                rows[1..].iter().for_each(|r| t += &line(r));
                t + "\n"
            }
        };
        if !matches!(b, Block::Item { .. }) {
            continue;
        }
    }
    o
}

pub fn html(p: &[PageLayout], title: &str) -> String {
    let mut o = format!("<!DOCTYPE html>\n<html>\n<head>\n<meta charset=\"utf-8\">\n<title>{}</title>\n<style>body{{max-width:46rem;margin:2rem auto;padding:0 1rem;font:1rem/1.5 serif}}table{{border-collapse:collapse}}td,th{{border:1px solid #999;padding:.25rem .5rem;text-align:left}}</style>\n</head>\n<body>\n", esc(title));
    for (i, page) in p.iter().enumerate() {
        o += &format!("<section id=\"page-{}\">\n", i + 1);
        let mut open: Option<&str> = None;
        for b in &page.blocks {
            let want = match b {
                Block::Item { ordered: true, .. } => Some("ol"),
                Block::Item { .. } => Some("ul"),
                _ => None,
            };
            if want != open {
                if let Some(t) = open {
                    o += &format!("</{t}>\n");
                }
                if let Some(t) = want {
                    o += &format!("<{t}>\n");
                }
                open = want;
            }
            o += &match b {
                Block::Heading { level, text, .. } => format!("<h{level}>{}</h{level}>\n", esc(text)),
                Block::Paragraph { spans, .. } => format!(
                    "<p>{}</p>\n",
                    styled(spans, esc, ("<strong>", "</strong>"), ("<em>", "</em>"))
                ),
                Block::Item { text, .. } => format!("<li>{}</li>\n", esc(text)),
                Block::Table { rows, .. } => format!(
                    "<table>\n{}</table>\n",
                    rows.iter()
                        .map(|r| format!(
                            "<tr>{}</tr>\n",
                            r.iter().map(|c| format!("<td>{}</td>", esc(c))).collect::<String>()
                        ))
                        .collect::<String>()
                ),
            };
        }
        if let Some(t) = open {
            o += &format!("</{t}>\n");
        }
        o += "</section>\n";
    }
    o + "</body>\n</html>\n"
}

/// Tables of the document; pages without one contribute their text lines.
pub fn tables(p: &[PageLayout]) -> Vec<(usize, Vec<Vec<String>>)> {
    let t: Vec<_> = p
        .iter()
        .enumerate()
        .flat_map(|(i, p)| {
            p.blocks.iter().filter_map(move |b| match b {
                Block::Table { rows, .. } => Some((i, rows.clone())),
                _ => None,
            })
        })
        .collect();
    if !t.is_empty() {
        return t;
    }
    p.iter()
        .enumerate()
        .filter(|(_, p)| !p.blocks.is_empty())
        .map(|(i, p)| (i, p.blocks.iter().map(|b| vec![b.text()]).collect()))
        .collect()
}

/// Fields that a spreadsheet would run as a formula are prefixed; ordinary negative numbers are not.
pub fn csv(rows: &[Vec<String>]) -> String {
    rows.iter()
        .map(|r| {
            r.iter()
                .map(|c| {
                    let number = c
                        .trim_start_matches(['-', '+'])
                        .chars()
                        .all(|c| c.is_ascii_digit() || matches!(c, '.' | ',' | ' ' | '%'));
                    let c = if c.starts_with(['=', '@', '\t', '\r']) || c.starts_with(['+', '-']) && !number {
                        format!("'{c}")
                    } else {
                        c.clone()
                    };
                    if c.contains([',', '"', '\n', '\r']) {
                        format!("\"{}\"", c.replace('"', "\"\""))
                    } else {
                        c
                    }
                })
                .collect::<Vec<_>>()
                .join(",")
                + "\r\n"
        })
        .collect()
}
