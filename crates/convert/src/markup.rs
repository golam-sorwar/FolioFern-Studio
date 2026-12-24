//! Plain text laid out directly; Markdown goes to its own engine, and HTML is cleaned and laid out as a web page.
use crate::{
    markdown::{parse::file_name, print, registry::Registry, Document},
    office::{attribute, unescape},
};
use ff_core::{FfError, MarkdownOptions, MdExtensions, Result, Warning};
use ff_pdf::{
    bidi,
    draw::{self, Canvas},
    font::{Fonts, Style},
    geom::Matrix,
    pages, Doc,
};

/// Reads a Markdown file with the signs the options allow.
pub fn read_markdown(src: &[u8], options: &MarkdownOptions) -> Result<Document> {
    let signs = if options.extended {
        MdExtensions::default()
    } else {
        MdExtensions::none()
    };
    Document::open(src, signs)
}
/// A Markdown file with the files that go with it.
pub fn markdown_to_pdf(
    src: &[u8],
    paper: [f64; 3],
    options: &MarkdownOptions,
    beside: &mut Beside,
) -> Result<(Vec<u8>, Vec<Warning>)> {
    print::to_pdf(
        &read_markdown(src, options)?,
        paper,
        options,
        beside,
        &Registry::standard(),
    )
}

pub fn to_pdf(src: &str, markdown: bool, w: f64, h: f64, margin: f64) -> Result<(Vec<u8>, Vec<Warning>)> {
    if w - 2.0 * margin < 72.0 || h - 2.0 * margin < 72.0 {
        return Err(FfError::invalid("the margins leave no room for text"));
    }
    if markdown {
        // Text the application wrote itself, with the names of people in it, uses standard signs only.
        let d = Document::open(src.as_bytes(), MdExtensions::none())?;
        return print::to_pdf(
            &d,
            [w, h, margin],
            &MarkdownOptions::default(),
            &mut Beside::default(),
            &Registry::standard(),
        );
    }
    let lines = src.replace("\r\n", "\n").replace('\t', "    ");
    if lines.trim().is_empty() {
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
    let (style, size) = (Style::default(), 11.0);
    f.installed_too = true;
    for l in lines.split('\n') {
        let rtl = bidi::reads_from_right([l].into_iter());
        let wrapped = draw::wrap(&mut f, l, style, size, w - 2.0 * margin)?;
        f.from_right = Some(rtl);
        for t in wrapped {
            if y - size * 1.35 < margin {
                flush(&mut d, &mut c, &mut ids)?;
                y = h - margin;
            }
            y -= size * 1.35;
            if !t.trim().is_empty() {
                // Lines from the right stand against the right margin.
                let room = if rtl {
                    w - 2.0 * margin - f.width(&t, style)? * size
                } else {
                    0.0
                };
                let at = Matrix::translate(margin + room, y + size * 0.3);
                c.line(&mut d, &mut f, &t, style, size, "0.1 0.1 0.1", at)?;
            }
        }
        f.from_right = None;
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
    /// Names of those that are no readable pictures.
    pub broken: Vec<String>,
    /// How many were used.
    pub used: usize,
}
impl Beside {
    /// The files with this name, whatever folder is named with them.
    fn named<'a>(&'a self, name: &'a str) -> impl Iterator<Item = usize> + 'a {
        let tail = |f: &str| f.rsplit('/').next().unwrap_or(f).eq_ignore_ascii_case(name);
        let all = self.files.iter().enumerate();
        all.filter(move |(_, f)| tail(&f.0)).map(|(i, _)| i)
    }
    /// Whether several different files have this name, so that a folder has to tell them apart.
    pub(crate) fn unsure(&self, name: &str) -> bool {
        let mut all = self.named(name).map(|i| &self.files[i].1);
        let first = all.next();
        all.any(|b| Some(b) != first)
    }
    /// The file an address means. Folders matter where several files have the same name, and nothing is loaded.
    pub(crate) fn position(&self, address: &str) -> Option<usize> {
        let name = file_name(address);
        let first = self.named(&name).next()?;
        if !self.unsure(&name) {
            return Some(first);
        }
        let whole = crate::markdown::parse::file_way(address);
        let all: Vec<usize> = self.named(&name).collect();
        let exact = all.iter().find(|i| self.files[**i].0 == whole);
        let close = || all.iter().find(|i| self.files[**i].0.eq_ignore_ascii_case(&whole));
        exact.or_else(close).copied()
    }
    fn find(&mut self, address: &str) -> Option<&(String, Vec<u8>)> {
        let i = self.position(address);
        if i.is_some() {
            self.used += 1;
            return i.map(|i| &self.files[i]);
        }
        let name = file_name(address);
        // The folder is what is missing where the name alone fits several.
        let told = if self.unsure(&name) { address.into() } else { name };
        if !told.is_empty() && !self.missing.contains(&told) {
            self.missing.push(told);
        }
        None
    }
    /// What has to be told about the files.
    pub(crate) fn warnings(&self, most: usize) -> Vec<Warning> {
        let list = [
            ("files-not-chosen", &self.missing),
            ("pictures-unreadable", &self.broken),
        ];
        let told = list.into_iter().filter(|l| !l.1.is_empty());
        told.map(|(code, l)| {
            let more = l.len().saturating_sub(most);
            let more = if more > 0 {
                format!(", {more} more")
            } else {
                String::new()
            };
            Warning::new(code, l[..l.len().min(most)].join(", ") + &more)
        })
        .collect()
    }
    /// A chosen picture as part of the page. Formats that could load something themselves are drawn first.
    pub(crate) fn picture(&mut self, address: &str) -> Option<String> {
        let (name, b) = self.find(address)?;
        let (name, made) = (name.clone(), Self::shown(b));
        if made.is_none() && !self.broken.contains(&name) {
            self.broken.push(name);
        }
        made
    }
    fn shown(b: &[u8]) -> Option<String> {
        let kind = match b {
            [0x89, b'P', b'N', b'G', ..] => "png",
            [0xFF, 0xD8, ..] => "jpeg",
            [b'G', b'I', b'F', ..] => "gif",
            _ => "",
        };
        let p = ff_imaging::decode::decode(b, None).ok()?;
        Some(if kind.is_empty() {
            format!(
                "data:image/png;base64,{}",
                crate::text::base64(&crate::scene::png(p.image()).ok()?)
            )
        } else {
            // Who took it, where and with what is nobody's business who reads the document.
            let bare = ff_imaging::metadata::bare(b).ok()?;
            format!("data:image/{kind};base64,{}", crate::text::base64(&bare))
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
    let told = beside.warnings(12);
    if !told.is_empty() {
        w.extend(told);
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
