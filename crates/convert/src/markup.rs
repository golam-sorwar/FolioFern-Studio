//! Text and Markdown laid out directly; HTML is cleaned and handed to the office engine.
use ff_core::{FfError, Result, Warning};
use ff_pdf::{
    draw::{self, Canvas},
    font::{Fonts, Style},
    geom::Matrix,
    pages, Doc,
};
use pulldown_cmark::{Event, HeadingLevel, Options, Parser, Tag, TagEnd};

struct Line {
    text: String,
    style: Style,
    size: f64,
    indent: f64,
    before: f64,
    rule: bool,
}

fn parse(src: &str) -> Vec<Line> {
    let mut out: Vec<Line> = vec![];
    let (mut buf, mut style, mut size, mut before) = (String::new(), Style::default(), 11.0, 6.0);
    let mut lists: Vec<Option<u64>> = vec![];
    let mut quote = 0;
    let mut first_cell = true;
    let mut push = |b: &mut String, st: Style, size: f64, indent: f64, before: f64| {
        for (i, l) in b.split('\n').enumerate() {
            if !l.trim().is_empty() || st.mono {
                out.push(Line {
                    text: l.to_owned(),
                    style: st,
                    size,
                    indent,
                    before: if i == 0 { before } else { 0.0 },
                    rule: false,
                });
            }
        }
        b.clear();
    };
    let mut rules = vec![];
    let mut n = 0;
    for e in Parser::new_ext(
        src,
        Options::ENABLE_TABLES | Options::ENABLE_STRIKETHROUGH | Options::ENABLE_TASKLISTS,
    ) {
        let indent = lists.len() as f64 * 18.0 + quote as f64 * 18.0;
        match e {
            Event::Start(Tag::Heading { level, .. }) => {
                style.bold = true;
                size = match level {
                    HeadingLevel::H1 => 22.0,
                    HeadingLevel::H2 => 17.0,
                    HeadingLevel::H3 => 14.0,
                    _ => 12.0,
                };
                before = 14.0;
            }
            Event::End(TagEnd::Heading(_)) => {
                push(&mut buf, style, size, indent, before);
                n += 1;
                style.bold = false;
                size = 11.0;
                before = 6.0;
            }
            Event::Start(Tag::CodeBlock(_)) => {
                style = Style {
                    mono: true,
                    ..Default::default()
                };
            }
            Event::End(TagEnd::CodeBlock) => {
                let t = buf.trim_end().to_owned();
                buf = t;
                push(&mut buf, style, 9.5, indent + 12.0, 6.0);
                style = Style::default();
            }
            Event::Start(Tag::List(s)) => {
                if !buf.trim().is_empty() {
                    push(&mut buf, style, size, indent, 2.0);
                }
                lists.push(s);
            }
            Event::End(TagEnd::List(_)) => {
                lists.pop();
            }
            Event::Start(Tag::Item) => match lists.last_mut() {
                Some(Some(k)) => {
                    buf += &format!("{k}. ");
                    *k += 1;
                }
                _ => buf += "• ",
            },
            Event::End(TagEnd::Item) => {
                if !buf.trim().is_empty() {
                    push(&mut buf, style, size, indent, 2.0)
                }
            }
            Event::Start(Tag::BlockQuote(_)) => quote += 1,
            Event::End(TagEnd::BlockQuote(_)) => quote -= 1,
            Event::End(TagEnd::Paragraph) => push(
                &mut buf,
                style,
                size,
                indent,
                if lists.is_empty() { before } else { 2.0 },
            ),
            Event::Start(Tag::TableRow | Tag::TableHead) => first_cell = true,
            Event::Start(Tag::TableCell) => {
                if !first_cell {
                    buf += "   |   ";
                }
                first_cell = false;
            }
            Event::End(TagEnd::TableRow | TagEnd::TableHead) => push(&mut buf, style, 10.5, indent, 3.0),
            Event::Text(t) | Event::Code(t) => buf += &t,
            Event::SoftBreak => buf.push(' '),
            Event::HardBreak => buf.push('\n'),
            Event::TaskListMarker(d) => buf += if d { "[x] " } else { "[ ] " },
            Event::Rule => rules.push(n),
            _ => {}
        }
    }
    if !buf.trim().is_empty() {
        push(&mut buf, style, size, 0.0, 6.0);
    }
    let _ = rules;
    out
}

pub fn to_pdf(src: &str, markdown: bool, w: f64, h: f64, margin: f64) -> Result<(Vec<u8>, Vec<Warning>)> {
    if w - 2.0 * margin < 72.0 || h - 2.0 * margin < 72.0 {
        return Err(FfError::invalid("the margins leave no room for text"));
    }
    let lines = if markdown {
        parse(src)
    } else {
        src.replace("\r\n", "\n")
            .replace('\t', "    ")
            .split('\n')
            .map(|l| Line {
                text: l.to_owned(),
                style: Style::default(),
                size: 11.0,
                indent: 0.0,
                before: 0.0,
                rule: false,
            })
            .collect()
    };
    if lines.iter().all(|l| l.text.trim().is_empty()) {
        return Err(FfError::invalid("the document is empty"));
    }
    let (mut d, mut f) = (Doc::blank(), Fonts::default());
    let (mut ids, mut c, mut y) = (vec![], Canvas::default(), h - margin);
    let flush = |d: &mut Doc, c: &mut Canvas, ids: &mut Vec<_>| -> Result<()> {
        let p = pages::blank_page(d, w, h, None)?;
        std::mem::take(c).place(d, p, false)?;
        ids.push(p);
        Ok(())
    };
    for l in lines {
        if l.rule {
            continue;
        }
        y -= l.before;
        for t in draw::wrap(&mut f, &l.text, l.style, l.size, w - 2.0 * margin - l.indent)? {
            if y - l.size * 1.35 < margin {
                flush(&mut d, &mut c, &mut ids)?;
                y = h - margin;
            }
            y -= l.size * 1.35;
            if !t.trim().is_empty() {
                c.line(
                    &mut d,
                    &mut f,
                    &t,
                    l.style,
                    l.size,
                    "0.1 0.1 0.1",
                    Matrix::translate(margin + l.indent, y + l.size * 0.3),
                )?;
            }
        }
    }
    flush(&mut d, &mut c, &mut ids)?;
    f.finish(&mut d)?;
    d.set_pages(&ids)?;
    Ok((d.save()?, d.warnings))
}

/// Removes active content and anything that would load another resource.
pub fn clean_html(src: &str) -> (String, bool) {
    let mut out = String::with_capacity(src.len());
    let mut rest = src;
    let mut changed = false;
    const DROP: [&str; 8] = ["script", "iframe", "object", "embed", "applet", "link", "base", "meta"];
    while let Some(i) = rest.find('<') {
        out += &rest[..i];
        rest = &rest[i..];
        let Some(end) = rest.find('>') else { break };
        let tag = &rest[1..end];
        let name: String = tag
            .trim_start_matches('/')
            .chars()
            .take_while(|c| c.is_ascii_alphanumeric())
            .collect::<String>()
            .to_ascii_lowercase();
        if DROP.contains(&name.as_str()) {
            changed |= name != "meta";
            let close = format!("</{name}");
            let has_body = matches!(name.as_str(), "script" | "iframe" | "object" | "applet") && !tag.starts_with('/');
            let lower = rest.to_ascii_lowercase();
            rest = if has_body {
                lower
                    .find(&close)
                    .and_then(|k| rest[k..].find('>').map(|e| &rest[k + e + 1..]))
                    .unwrap_or("")
            } else {
                &rest[end + 1..]
            };
            continue;
        }
        let low = tag.to_ascii_lowercase();
        let risky = [
            " on",
            "javascript:",
            "src=",
            "srcset=",
            "url(",
            "background=",
            "@import",
            "\ton",
            "\non",
            "/on",
        ]
        .iter()
        .any(|k| low.contains(k));
        // Embedded pictures are kept; every other loading or active attribute goes with its tag's attributes.
        if risky && !(name == "img" && low.contains("src=\"data:image/") && !low.contains(" on")) {
            changed = true;
            out += &format!("<{}{name}>", if tag.starts_with('/') { "/" } else { "" });
        } else {
            out += &rest[..=end];
        }
        rest = &rest[end + 1..];
    }
    if !rest.starts_with('<') {
        out += rest;
    }
    // Style sheets may still import or reference files.
    for (find, put) in [("@import", "@blocked"), ("url(", "blocked(")] {
        // Lower-casing ASCII keeps every byte position.
        let low = out.to_ascii_lowercase();
        let (mut safe, mut from) = (String::with_capacity(out.len()), 0);
        for (at, _) in low.match_indices(find) {
            let inside = low[at + find.len()..].trim_start_matches([' ', '\t', '\n', '\'', '"']);
            if find == "url(" && inside.starts_with("data:") {
                continue;
            }
            safe += &out[from..at];
            safe += put;
            from = at + find.len();
            changed = true;
        }
        safe += &out[from..];
        out = safe;
    }
    ("<meta charset=\"utf-8\">".to_owned() + &out, changed)
}
pub fn html_to_pdf(src: &str) -> Result<(Vec<u8>, Vec<Warning>)> {
    let (h, changed) = clean_html(src);
    let (b, mut w) = crate::office::to_pdf(h.as_bytes(), "html")?;
    if changed {
        w.push(Warning::new(
            "active-content-removed",
            "scripts and linked files were not loaded",
        ));
    }
    Ok((b, w))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn html_is_defused() {
        let (h, c) = clean_html("<p onclick=x()>Hi</p><script>steal()</script><img src='http://a/b.png'><img src=\"data:image/png;base64,AA\"><iframe src=x>q</iframe><b>ok</b><style>@import 'x'; a{background:url(http://z)}</style>");
        assert!(c);
        for bad in ["onclick", "steal", "http://a", "iframe", "@import", "url("] {
            assert!(!h.contains(bad), "{bad}: {h}");
        }
        assert!(h.contains("data:image/png") && h.contains("<b>ok</b>"));
    }
}
