//! Plain text, Markdown, HTML and CSV from a page layout.
use crate::{
    layout::{Block, PageLayout, Span},
    scene::Media,
    word::Fixed,
};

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
/// Spans with their marks, for formats that write styles around the words.
fn styled(spans: &[Span], f: impl Fn(&str) -> String, html: bool) -> String {
    let (b, i) = if html {
        (("<strong>", "</strong>"), ("<em>", "</em>"))
    } else {
        (("**", "**"), ("*", "*"))
    };
    spans
        .iter()
        .map(|s| {
            let text = s.text.replace('\t', " ");
            let t = f(text.trim());
            if t.is_empty() {
                return text;
            }
            let (pre, post) = (
                if text.starts_with(' ') { " " } else { "" },
                if text.ends_with(' ') { " " } else { "" },
            );
            let t = if s.italic { format!("{}{t}{}", i.0, i.1) } else { t };
            let t = if s.bold { format!("{}{t}{}", b.0, b.1) } else { t };
            let t = match s.shift {
                1 => format!("<sup>{t}</sup>"),
                -1 => format!("<sub>{t}</sub>"),
                _ => t,
            };
            let t = match &s.link {
                Some(l) if html => format!("<a href=\"{}\">{t}</a>", esc(l)),
                Some(l) => format!("[{t}](<{}>)", l.replace(['<', '>', '\n'], "")),
                None => t,
            };
            format!("{pre}{t}{post}")
        })
        .collect()
}
/// Bytes as text, for pictures kept inside a file.
pub fn base64(d: &[u8]) -> String {
    const ABC: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut o = String::with_capacity(d.len().div_ceil(3) * 4);
    for c in d.chunks(3) {
        let v = c.iter().fold(0u32, |a, b| a << 8 | *b as u32) << (8 * (3 - c.len()));
        for i in 0..4 {
            o.push(if i > c.len() {
                '='
            } else {
                ABC[(v >> (18 - 6 * i)) as usize & 63] as char
            });
        }
    }
    o
}
fn inline(m: &Media) -> String {
    format!("data:image/{};base64,{}", m.ext, base64(&m.data))
}

/// Whether the first letter with a direction runs from right to left.
pub fn rtl(s: &str) -> bool {
    s.chars()
        .find(|c| c.is_alphabetic())
        .is_some_and(|c| matches!(c, '\u{590}'..='\u{8FF}' | '\u{FB1D}'..='\u{FDFF}' | '\u{FE70}'..='\u{FEFC}'))
}
/// Whether there are letters whose order or shape a PDF does not keep reliably: those written from the right,
/// and the scripts of South and South-East Asia, whose letters move and merge when they are drawn.
pub fn hard_to_read_back(s: &str) -> bool {
    s.chars()
        .any(|c| ff_pdf::bidi::is_rtl(c) || matches!(c, '\u{900}'..='\u{109F}' | '\u{1780}'..='\u{17FF}'))
}
pub fn plain(p: &[PageLayout]) -> String {
    p.iter()
        .map(|p| {
            let t: Vec<String> = p
                .blocks
                .iter()
                .map(|b| match b {
                    Block::Item {
                        marker, text, level, ..
                    } => format!("{}{marker} {text}", "    ".repeat(*level as usize)),
                    b => b.text(),
                })
                .filter(|t| !t.is_empty())
                .collect();
            t.join("\n\n")
        })
        .collect::<Vec<_>>()
        .join("\n\n\u{c}")
        + "\n"
}

pub fn markdown(p: &[PageLayout]) -> String {
    let mut o = String::new();
    let mut n = 0;
    let mut list = false;
    for b in p.iter().flat_map(|p| &p.blocks) {
        let item = matches!(b, Block::Item { .. });
        if list && !item {
            o.push('\n');
        }
        list = item;
        o += &match b {
            Block::Heading { level, spans, .. } => {
                let plain: Vec<Span> = spans
                    .iter()
                    .map(|s| Span {
                        bold: false,
                        ..s.clone()
                    })
                    .collect();
                format!("{} {}\n\n", "#".repeat(*level as usize), styled(&plain, md, false))
            }
            Block::Paragraph { spans, .. } => styled(spans, md, false) + "\n\n",
            Block::Item {
                spans,
                level,
                marker,
                ordered,
                ..
            } => {
                let text = styled(spans, md, false);
                let gap = "    ".repeat(*level as usize);
                let digits: String = marker.chars().filter(char::is_ascii_digit).collect();
                match (ordered, digits.is_empty()) {
                    (true, false) => format!("{gap}{digits}. {text}\n"),
                    // Markdown has no lists with letters, so the letter stays in the text.
                    (true, true) => format!("{gap}- {} {text}\n", md(marker)),
                    _ => format!("{gap}- {text}\n"),
                }
            }
            Block::Table { rows, .. } => {
                let line =
                    |r: &Vec<String>| format!("| {} |\n", r.iter().map(|c| md(c)).collect::<Vec<_>>().join(" | "));
                let mut t = line(&rows[0]) + &format!("|{}\n", " --- |".repeat(rows[0].len()));
                rows[1..].iter().for_each(|r| t += &line(r));
                t + "\n"
            }
            Block::Picture { picture, .. } => {
                n += 1;
                format!("![Picture {n}]({})\n\n", inline(&picture.media))
            }
        };
    }
    o
}

const HEAD: &str = "<!DOCTYPE html>\n<html>\n<head>\n<meta charset=\"utf-8\">\n<title>";

/// The meaning of the text: headings, paragraphs, lists, tables and pictures in reading order.
pub fn html(p: &[PageLayout], title: &str) -> String {
    let mut o = format!("{HEAD}{}</title>\n<style>body{{max-width:46rem;margin:2rem auto;padding:0 1rem;font:1rem/1.5 serif}}table{{border-collapse:collapse}}td,th{{border:1px solid #999;padding:.25rem .5rem;text-align:left}}img{{max-width:100%;height:auto}}</style>\n</head>\n<body>\n", esc(title));
    let mut n = 0;
    for (i, page) in p.iter().enumerate() {
        o += &format!("<section id=\"page-{}\">\n", i + 1);
        // Lists that are open, the outermost first.
        let mut open: Vec<&str> = vec![];
        for b in &page.blocks {
            if let Block::Item {
                ordered,
                level,
                spans,
                marker,
                ..
            } = b
            {
                let tag = if *ordered { "ol" } else { "ul" };
                let depth = (*level as usize).min(open.len()) + 1;
                while open.len() > depth || open.len() == depth && open.last() != Some(&tag) {
                    o += &format!("</li>\n</{}>\n", open.pop().unwrap_or("ul"));
                }
                if open.len() == depth {
                    o += "</li>\n";
                } else {
                    let first: String = marker.chars().filter(|c| c.is_ascii_alphanumeric()).collect();
                    let how = match first.parse::<u32>() {
                        Ok(n) if *ordered && n > 1 => format!(" start=\"{n}\""),
                        Err(_) if *ordered => " type=\"a\"".into(),
                        _ => String::new(),
                    };
                    o += &format!("<{tag}{how}>\n");
                    open.push(tag);
                }
                o += &format!("<li>{}", styled(spans, esc, true));
                continue;
            }
            while let Some(t) = open.pop() {
                o += &format!("</li>\n</{t}>\n");
            }
            o += &match b {
                Block::Heading { level, spans, .. } => {
                    let plain: Vec<Span> = spans
                        .iter()
                        .map(|s| Span {
                            bold: false,
                            ..s.clone()
                        })
                        .collect();
                    format!("<h{level}>{}</h{level}>\n", styled(&plain, esc, true))
                }
                Block::Paragraph { spans, .. } => format!("<p>{}</p>\n", styled(spans, esc, true)),
                Block::Table { grid, .. } => {
                    let row = |r: usize| {
                        let cells = grid.cells.iter().filter(|c| c.row == r);
                        let bold = cells.clone().any(|c| c.bold())
                            && cells.clone().all(|c| c.bold() || c.spans.is_empty())
                            && r < 3;
                        cells
                            .map(|c| {
                                let tag = if bold { "th" } else { "td" };
                                let mut how = String::new();
                                if c.across > 1 {
                                    how += &format!(" colspan=\"{}\"", c.across);
                                }
                                if c.down > 1 {
                                    how += &format!(" rowspan=\"{}\"", c.down);
                                }
                                let s: Vec<Span> = c
                                    .spans
                                    .iter()
                                    .map(|s| Span {
                                        bold: s.bold && !bold,
                                        ..s.clone()
                                    })
                                    .collect();
                                format!("<{tag}{how}>{}</{tag}>", styled(&s, esc, true))
                            })
                            .collect::<String>()
                    };
                    let rows: String = (0..grid.rows()).map(|r| format!("<tr>{}</tr>\n", row(r))).collect();
                    format!("<table>\n{rows}</table>\n")
                }
                Block::Picture { picture, .. } => {
                    n += 1;
                    format!(
                        "<p><img src=\"{}\" alt=\"Picture {n}\" width=\"{}\"></p>\n",
                        inline(&picture.media),
                        (picture.area.w * 96.0 / 72.0).round()
                    )
                }
                Block::Item { .. } => String::new(),
            };
        }
        while let Some(t) = open.pop() {
            o += &format!("</li>\n</{t}>\n");
        }
        o += "</section>\n";
    }
    o + "</body>\n</html>\n"
}

/// Every line where it was printed, over a picture of the rest of the page.
pub fn visual(p: &[Fixed], title: &str) -> String {
    let mut o = format!("{HEAD}{}</title>\n<style>body{{margin:0;background:#ddd}}.page{{position:relative;margin:12pt auto;background:#fff;overflow:hidden}}.page img{{position:absolute;inset:0;width:100%;height:100%}}.page span{{position:absolute;white-space:pre;line-height:1}}@media print{{body{{background:none}}.page{{margin:0;break-after:page}}}}</style>\n</head>\n<body>\n", esc(title));
    for (i, p) in p.iter().enumerate() {
        o += &format!(
            "<div class=\"page\" id=\"page-{}\" style=\"width:{:.1}pt;height:{:.1}pt\">\n",
            i + 1,
            p.width,
            p.height
        );
        if let Some(b) = &p.backdrop {
            o += &format!("<img src=\"data:image/png;base64,{}\" alt=\"\">\n", base64(b));
        }
        for s in &p.lines {
            let (a, k) = (s.area, s.look.as_ref());
            let family = crate::word::font(&k.font);
            let low = k.font.to_ascii_lowercase();
            let base = if low.contains("cour") || low.contains("mono") {
                "monospace"
            } else if ["times", "serif", "roman", "georgia", "garamond", "cambria"]
                .iter()
                .any(|n| low.contains(n))
                && !low.contains("sans")
            {
                "serif"
            } else {
                "sans-serif"
            };
            let mut css = format!(
                "left:{:.1}pt;top:{:.1}pt;font:{}{}{:.1}pt ",
                a.x,
                a.y + s.size * 0.06,
                if k.italic { "italic " } else { "" },
                if k.bold { "bold " } else { "" },
                s.size
            );
            if !family.is_empty() {
                css += &format!("'{}',", esc(&family).replace('\'', ""));
            }
            css += base;
            if s.hidden {
                // The words of a scan can be found and copied, but the picture shows them.
                css += ";color:transparent";
            } else if k.colour.len() == 7 && k.colour != "#000000" {
                css += &format!(";color:{}", k.colour);
            }
            let text = esc(s.text.trim());
            let text = match &k.link {
                Some(l) => format!("<a href=\"{}\" style=\"color:inherit\">{text}</a>", esc(l)),
                None => text,
            };
            o += &format!("<span style=\"{css}\">{text}</span>\n");
        }
        o += "</div>\n";
    }
    o + "</body>\n</html>\n"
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
