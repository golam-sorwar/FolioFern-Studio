//! Text and Markdown laid out directly; HTML is cleaned and handed to the office engine.
use crate::office::{attribute, unescape};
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

/// Files that were chosen to go with a saved web page.
#[derive(Default)]
pub struct Beside {
    pub files: Vec<(String, Vec<u8>)>,
    /// Names the page asked for in vain.
    pub missing: Vec<String>,
    /// How many were used.
    pub used: usize,
}
impl Beside {
    /// Finds a file by the last part of its address. Folders and hosts are ignored, and nothing is loaded.
    fn find(&mut self, address: &str) -> Option<&(String, Vec<u8>)> {
        let a = address.trim().split(['?', '#']).next().unwrap_or("");
        let last = a.rsplit(['/', '\\']).next().unwrap_or("");
        let mut name = vec![];
        let mut b = last.bytes();
        while let Some(c) = b.next() {
            let two = (c == b'%').then(|| b.clone().take(2).collect::<Vec<u8>>());
            let code = two.and_then(|t| u8::from_str_radix(std::str::from_utf8(&t).ok()?, 16).ok());
            match code {
                Some(v) => {
                    b.nth(1);
                    name.push(v);
                }
                None => name.push(c),
            }
        }
        let name = String::from_utf8_lossy(&name).into_owned();
        let i = self.files.iter().position(|f| f.0.eq_ignore_ascii_case(&name));
        if i.is_some() {
            self.used += 1;
        } else if !name.is_empty() && !self.missing.contains(&name) {
            self.missing.push(name);
        }
        i.map(|i| &self.files[i])
    }
    /// A chosen picture as part of the page. Formats that could load something themselves are drawn first.
    fn picture(&mut self, address: &str) -> Option<String> {
        let b = &self.find(address)?.1;
        let kind = match b.as_slice() {
            [0x89, b'P', b'N', b'G', ..] => "png",
            [0xFF, 0xD8, ..] => "jpeg",
            [b'G', b'I', b'F', ..] => "gif",
            _ => "",
        };
        Some(if kind.is_empty() {
            let p = ff_imaging::decode::decode(b, None).ok()?;
            format!(
                "data:image/png;base64,{}",
                crate::text::base64(&crate::scene::png(p.image()).ok()?)
            )
        } else {
            format!("data:image/{kind};base64,{}", crate::text::base64(b))
        })
    }
}

/// Removes active content and anything that would load another resource.
pub fn clean_html(src: &str) -> (String, bool) {
    clean(src, &mut Beside::default())
}
/// The same, with the chosen files put into the page.
fn clean(src: &str, beside: &mut Beside) -> (String, bool) {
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
            if name == "link" && attribute(tag, "rel").is_some_and(|r| r.eq_ignore_ascii_case("stylesheet")) {
                let css = attribute(tag, "href").and_then(|h| beside.find(&unescape(h)));
                if let Some(css) = css.map(|f| String::from_utf8_lossy(&f.1).replace('<', " ")) {
                    out += &format!("<style>{css}</style>");
                    rest = &rest[end + 1..];
                    continue;
                }
            }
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
        let own =
            attribute(tag, "src").is_some_and(|a| a.get(..11).is_some_and(|a| a.eq_ignore_ascii_case("data:image/")));
        if name == "img" && !own {
            if let Some(d) = attribute(tag, "src").and_then(|a| beside.picture(&unescape(a))) {
                out += &format!("<img src=\"{d}\"");
                for k in ["alt", "width", "height"] {
                    if let Some(v) = attribute(tag, k).filter(|v| !v.contains(['<', '"'])) {
                        out += &format!(" {k}=\"{v}\"");
                    }
                }
                out.push('>');
                rest = &rest[end + 1..];
                continue;
            }
            if attribute(tag, "src").is_some() {
                // Its description stands in for a picture that is not there.
                changed = true;
                out += &attribute(tag, "alt").unwrap_or("").replace(['<', '>'], "");
                rest = &rest[end + 1..];
                continue;
            }
        }
        // Embedded pictures are kept; every other loading or active attribute goes with its tag's attributes.
        if risky && !(name == "img" && own && !low.contains(" on")) {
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
            let end = low[at..].find(')').map(|e| at + e);
            if let Some(end) = end.filter(|_| find == "url(") {
                let name = out[at + find.len()..end].trim_matches([' ', '\'', '"']).to_owned();
                if let Some(d) = beside.picture(&name) {
                    safe += &format!("{}url({d})", &out[from..at]);
                    from = end + 1;
                    continue;
                }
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
/// Text of a saved page. Old pages are not in UTF-8, and then every byte is a letter.
fn decoded(b: &[u8]) -> String {
    match std::str::from_utf8(b) {
        Ok(s) => s.trim_start_matches('\u{FEFF}').to_owned(),
        Err(_) => b
            .iter()
            .map(|c| match c {
                0x91 | 0x92 => '’',
                0x93 => '“',
                0x94 => '”',
                0x96 => '–',
                0x97 => '—',
                0x80 => '€',
                c => *c as char,
            })
            .collect(),
    }
}
/// `paper` is width, height and margin; without it the page keeps the size it asks for.
pub fn html_to_pdf(src: &[u8], paper: Option<[f64; 3]>, beside: Beside) -> Result<(Vec<u8>, Vec<Warning>)> {
    web_page(src, paper, beside, crate::engines::office().is_none())
}
/// The same without another program.
pub fn html_built_in(src: &[u8], paper: Option<[f64; 3]>, beside: Beside) -> Result<(Vec<u8>, Vec<Warning>)> {
    web_page(src, paper, beside, true)
}
fn web_page(src: &[u8], paper: Option<[f64; 3]>, mut beside: Beside, own: bool) -> Result<(Vec<u8>, Vec<Warning>)> {
    let (mut h, changed) = clean(&decoded(src), &mut beside);
    if let Some([w, t, m]) = paper {
        if w - 2.0 * m < 72.0 || t - 2.0 * m < 72.0 {
            return Err(FfError::invalid("the margins leave no room for text"));
        }
        if !own {
            h = format!("<style>@page{{size:{w:.2}pt {t:.2}pt;margin:{m:.2}pt}}</style>{h}");
        }
    }
    let (b, mut w) = if own {
        let (mut d, w) = crate::builtin::page(&h, paper)?;
        (d.save()?, w)
    } else {
        crate::office::to_pdf(h.as_bytes(), "html", &Default::default())?
    };
    let left: Vec<String> = beside.missing.iter().take(12).cloned().collect();
    if !left.is_empty() {
        w.push(Warning::new("files-not-chosen", left.join(", ")));
    } else if changed {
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
    #[test]
    fn only_chosen_files_go_into_a_saved_page() {
        let png = crate::scene::png(&image::DynamicImage::new_rgb8(2, 2)).unwrap();
        let mut b = Beside {
            files: vec![
                ("my photo.png".into(), png),
                (
                    "look.css".into(),
                    b"p{color:red;background:url(img/my%20photo.png)}</style><script>x".to_vec(),
                ),
            ],
            ..Default::default()
        };
        let (h, _) = clean(
            "<link rel=\"stylesheet\" href=\"Page_files/look.css?v=2\"><img alt='A' onerror=x() src=\"https://a.example/i/My%20Photo.png\"><img src=\"../../etc/passwd\">",
            &mut b,
        );
        assert_eq!(h.matches("data:image/png;base64,").count(), 2, "{h}");
        for bad in ["onerror", "a.example", "passwd", "<script", "href"] {
            assert!(!h.contains(bad), "{bad}: {h}");
        }
        assert_eq!((b.missing.as_slice(), b.used), (["passwd".to_string()].as_slice(), 3));
        assert_eq!(decoded(b"caf\xe9"), "café");
    }
}
