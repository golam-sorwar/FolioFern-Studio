//! A document as one web page that loads nothing, as a page beside its files, as Markdown with its files, and
//! its drawings alone.
use super::{
    figure,
    pages::Facts,
    parse,
    print::{Job, Target, Writer},
    registry::{Drawing, Registry},
    Document,
};
use crate::{
    builtin::ink::Ink,
    markup::Beside,
    text::{esc, rtl},
};
use ff_core::{
    FfError, MarkdownOptions, MdBlockKind as Block, MdCommand, MdFamily, MdLinkForm, MdPlace, MdRange, OffsetUnit,
    Result, Warning,
};
use std::{collections::HashMap, fmt::Write};

/// The largest page. Browsers open more, but slowly.
const HEAVIEST: usize = 512 << 20;
/// Files of a bundle: their names, with folders, and their bytes. The first one is the document.
pub type Files = Vec<(String, Vec<u8>)>;

const SCREEN: &str = "body{max-width:46em;margin:0 auto;padding:2em 1.2em;overflow-wrap:break-word;background:#fff}
img,svg{max-width:100%;height:auto} pre{white-space:pre-wrap;overflow-wrap:anywhere} .wide{overflow-x:auto}
.toc p{margin-bottom:.25em} p svg{vertical-align:middle} .cover{padding:3em 0} input{margin:0 .3em 0 0}
.notes{font-size:.85em;border-top:.6pt solid #d0d7de;margin-top:2em;padding-top:.6em}
summary{cursor:pointer;font-weight:bold} thead{display:table-header-group}
@media print{body{max-width:none;padding:0} pre,figure,tr{break-inside:avoid} h1,h2,h3,h4{break-after:avoid}}\n";

impl Writer<'_> {
    /// A drawing inside of the page, as lines that need no font.
    pub(super) fn web_drawing(&mut self, d: Drawing) -> String {
        self.figures += 1;
        match figure::svg_named(&d, self.ink, format!("g{}-", self.figures)) {
            Ok(s) => {
                let s = s.trim_end();
                if d.drop > 0.0 {
                    let style = format!("<svg style=\"vertical-align:-{:.2}pt\" ", d.drop);
                    s.replacen("<svg ", &style, 1)
                } else {
                    s.to_owned()
                }
            }
            Err(e) => {
                self.failed.get_or_insert(e);
                String::new()
            }
        }
    }
}

fn page(doc: &Document, options: &MarkdownOptions, beside: &mut Beside, loose: bool) -> Result<(String, Vec<Warning>)> {
    let mut ink = Ink::new();
    let registry = Registry::standard();
    let job = Job {
        doc,
        paper: [595.28, 841.89, 56.0],
        options: &MarkdownOptions {
            design: ff_core::MdDesign {
                // The margins of paper mean nothing here.
                margins: None,
                ..options.design.clone()
            },
            ..options.clone()
        },
        registry: &registry,
    };
    let mut wr = job.writer(Target::Web, &mut ink, beside)?;
    wr.whole();
    if let Some(e) = wr.failed {
        return Err(e);
    }
    if wr.out.trim().is_empty() {
        return Err(FfError::invalid("the document is empty"));
    }
    let warnings = wr.warnings();
    let Facts {
        title,
        author,
        language,
        ..
    } = wr.facts;
    let mut head = String::new();
    // Even if something harmful came through, a browser would not run or load it.
    let from = if loose { "'self' file: data:" } else { "data:" };
    let _ = write!(
        head,
        "<meta charset=\"utf-8\">\n<meta name=\"viewport\" content=\"width=device-width,initial-scale=1\">\n<meta http-equiv=\"Content-Security-Policy\" content=\"default-src 'none';style-src 'unsafe-inline';img-src {from}\">\n<title>{}</title>\n",
        esc(&title)
    );
    if !author.trim().is_empty() {
        let _ = writeln!(head, "<meta name=\"author\" content=\"{}\">", esc(&author));
    }
    let lang = if language.is_empty() {
        String::new()
    } else {
        format!(" lang=\"{language}\"")
    };
    let words: String = doc.headings().into_iter().take(5).map(|h| h.3).collect();
    let dir = if rtl(&words) { " dir=\"rtl\"" } else { "" };
    let mut out = format!(
        "<!DOCTYPE html>\n<html{lang}{dir}>\n<head>\n{head}<style>\n{}{SCREEN}</style>\n</head>\n<body>\n{}\n",
        wr.css, wr.out
    );
    if !wr.notes.is_empty() {
        let _ = writeln!(out, "<section class=\"notes\"><ol>{}</ol></section>", wr.notes.concat());
    }
    out += "</body>\n</html>\n";
    if out.len() > HEAVIEST {
        return Err(FfError::invalid("the web page would be larger than 512 MB"));
    }
    Ok((out, warnings))
}

/// Links to files that a page on its own can't take along.
fn attached(doc: &Document) -> Vec<(MdRange, String)> {
    let blocks = &doc.tree().blocks;
    let links = blocks.iter().flat_map(|b| &b.inlines).filter_map(|n| match &n.kind {
        ff_core::MdInlineKind::Link { to, form, .. } if !to.starts_with('#') && *form != MdLinkForm::Wiki => {
            (parse::place(to) == MdPlace::Local).then(|| (n.range, to.clone()))
        }
        _ => None,
    });
    links.collect()
}
fn dropped(doc: &Document, code: &str, warnings: &mut Vec<Warning>) {
    let lines = super::source::Offsets::new(doc.text());
    let all = attached(doc);
    let list: Vec<String> = all
        .iter()
        .take(12)
        .map(|(r, to)| format!("line {}: {to}", lines.position(r.start as usize).0))
        .collect();
    if !list.is_empty() {
        let more = all.len().saturating_sub(list.len());
        let more = if more > 0 {
            format!("; {more} more")
        } else {
            String::new()
        };
        warnings.push(Warning::new(code, list.join("; ") + &more));
    }
}

/// One web page with its pictures and drawings inside. It holds no script and no address that loads anything.
pub fn to_html(doc: &Document, options: &MarkdownOptions, beside: &mut Beside) -> Result<(Vec<u8>, Vec<Warning>)> {
    let (page, mut w) = page(doc, options, beside, false)?;
    dropped(doc, "md-links-dropped", &mut w);
    Ok((page.into_bytes(), w))
}
/// The page beside a folder with its pictures.
pub fn to_html_files(
    doc: &Document,
    name: &str,
    options: &MarkdownOptions,
    beside: &mut Beside,
) -> Result<(Files, Vec<Warning>)> {
    let (page, mut w) = page(doc, options, beside, true)?;
    dropped(doc, "md-links-dropped", &mut w);
    let mut files: Files = vec![(format!("{name}.html"), vec![])];
    let mut known: HashMap<&str, String> = HashMap::new();
    let mut out = String::with_capacity(page.len());
    let mut rest = page.as_str();
    const MARK: &str = " src=\"data:image/";
    while let Some(i) = rest.find(MARK) {
        let from = i + " src=\"".len();
        out += &rest[..from];
        let e = rest[from..].find('"').map_or(rest.len(), |e| from + e);
        let data = &rest[from..e];
        rest = &rest[e..];
        let place = known.get(data).cloned().or_else(|| {
            let (kind, words) = data.split_once(',')?;
            let ext = match kind.strip_prefix("data:image/")?.strip_suffix(";base64")? {
                "png" => "png",
                "jpeg" | "jpg" => "jpg",
                "gif" => "gif",
                _ => return None,
            };
            let place = format!("assets/picture-{}.{ext}", files.len());
            files.push((place.clone(), crate::builtin::html::unbase64(words)));
            known.insert(data, place.clone());
            Some(place)
        });
        out += place.as_deref().unwrap_or(data);
    }
    out += rest;
    files[0].1 = out.into_bytes();
    Ok((files, w))
}

/// Drawing data is named by the grammar, never by labels, comments or ordinary code.
fn drawing_files(doc: &Document) -> Vec<String> {
    let mut names = vec![];
    for (i, block) in doc.tree().blocks.iter().enumerate() {
        let Block::Extension { family, language, .. } = &block.kind else {
            continue;
        };
        if !matches!(family, MdFamily::Chart | MdFamily::Map) {
            continue;
        }
        let Ok(value) = super::charts::json::read(&doc.code(i)) else {
            continue;
        };
        let rows = |v: &serde_json::Value| {
            if v.get("values").is_none() {
                v.get("url").and_then(|u| u.as_str()).map(str::to_owned)
            } else {
                None
            }
        };
        match language.to_ascii_lowercase().as_str() {
            "chart" | "vega-lite" => names.extend(rows(&value["data"])),
            "map" | "geojson" | "topojson" => {
                let standalone = language.eq_ignore_ascii_case("map");
                let settings = if standalone { &value } else { &value["map"] };
                let base = &settings["base"];
                names.extend(base.as_str().or_else(|| base["data"].as_str()).map(str::to_owned));
                if standalone {
                    names.extend(settings["regions"]["data"].as_str().map(str::to_owned));
                }
                names.extend(rows(&settings["regions"]["rows"]));
                names.extend(rows(&settings["points"]["data"]));
            }
            _ => {}
        }
    }
    names
}

/// Where a file goes in a bundle. Folders below the document tell files of one name apart. A way that leads out of
/// its folder would tell a stranger about the computer it comes from, so that only the name of the file is left.
fn place_of(name: &str, taken: &Files) -> String {
    let mut parts: Vec<&str> = name.split(['/', '\\']).collect();
    if parts.contains(&"..") {
        parts.drain(..parts.len() - 1);
    }
    let own = parts.join("_");
    let (stem, ext) = own.rfind('.').map_or((own.as_str(), ""), |i| own.split_at(i));
    let mut to = format!("assets/{own}");
    let mut n = 2;
    while taken.iter().any(|f| f.0.to_lowercase() == to.to_lowercase()) {
        to = format!("assets/{stem}-{n}{ext}");
        n += 1;
    }
    to
}

/// The document with the files it uses in a folder beside it. Without any its bytes stay as they are.
pub fn to_bundle(doc: &Document, name: &str, beside: &Beside) -> Result<(Files, Vec<Warning>)> {
    let mut files: Files = vec![(format!("{name}.md"), vec![])];
    let (mut list, mut missing): (Vec<(String, String)>, Vec<String>) = (vec![], vec![]);
    let mut places: HashMap<usize, String> = HashMap::new();
    // Drawing sources keep their names. Resolve them before links so a shared file
    // has one location in the archive and both references still lead to it.
    for address in drawing_files(doc) {
        let local = parse::place(&address) == MdPlace::Local
            && !address.contains([':', '\\'])
            && !address.chars().any(char::is_control)
            && address.split('/').all(|part| !matches!(part.trim(), "" | "." | ".."));
        let Some(i) = local
            .then(|| super::charts::data::chosen(&beside.files, &address))
            .flatten()
        else {
            if !missing.contains(&address) {
                missing.push(address);
            }
            continue;
        };
        match places.entry(i) {
            std::collections::hash_map::Entry::Vacant(slot) => {
                slot.insert(address.clone());
                files.push((address, beside.files[i].1.clone()));
            }
            std::collections::hash_map::Entry::Occupied(slot) if slot.get() != &address => {
                missing.push(address);
            }
            _ => {}
        }
    }
    let all = doc.tree().assets.iter().map(|a| (a.address.clone(), a.place));
    let all = all.chain(attached(doc).into_iter().map(|a| (a.1, MdPlace::Local)));
    for (address, place) in all {
        if place == MdPlace::Embedded || list.iter().any(|l| l.0 == address) {
            continue;
        }
        let own = parse::file_name(&address);
        let found = beside.position(&address);
        let Some(i) = found.filter(|_| place == MdPlace::Local) else {
            let told = if place == MdPlace::Local && !beside.unsure(&own) {
                own
            } else {
                address
            };
            if !told.is_empty() && !missing.contains(&told) {
                missing.push(told);
            }
            continue;
        };
        let to = places.entry(i).or_insert_with(|| {
            let to = place_of(&beside.files[i].0, &files);
            files.push((to.clone(), beside.files[i].1.clone()));
            to
        });
        // What follows the name of the file, such as a place inside of it, stays.
        let rest = address.find(['#', '?']).map_or("", |i| &address[i..]);
        let to = ff_core::file_address(to) + rest;
        if to != address {
            list.push((address, to));
        }
    }
    let mut names = std::collections::HashSet::new();
    if files.iter().any(|(path, _)| !names.insert(path.to_lowercase())) {
        return Err(FfError::invalid("two files would have the same name in the bundle"));
    }
    files[0].1 = if list.is_empty() {
        doc.save()?
    } else {
        let whole = MdRange::new(0, doc.text().len());
        let mut d = doc.clone();
        let c = d.command_in(OffsetUnit::Utf8, whole, &MdCommand::Addresses { list })?;
        d.apply(&c)?;
        d.save()?
    };
    let mut w = vec![];
    if !missing.is_empty() {
        let more = missing.len().saturating_sub(12);
        missing.truncate(12);
        let more = if more > 0 {
            format!(", {more} more")
        } else {
            String::new()
        };
        w.push(Warning::new("files-not-chosen", missing.join(", ") + &more));
    }
    Ok((files, w))
}

/// Every drawing as a file, with the number of its place in the document. One with a mistake is named.
pub fn drawings(doc: &Document, size: f32, room: [f64; 2], beside: &Beside) -> Result<(Vec<Vec<u8>>, Vec<Warning>)> {
    let (mut out, mut failed) = (vec![], vec![]);
    let lines = super::source::Offsets::new(doc.text());
    for (i, b) in doc.tree().blocks.iter().enumerate() {
        let Block::Extension { family, language, info } = &b.kind else {
            continue;
        };
        if *family == MdFamily::Maths {
            continue;
        }
        let source = doc.code(i);
        let ask = figure::Ask {
            language,
            info,
            source: &source,
            width: room[0],
            height: room[1],
            size: size as f64,
            files: &beside.files,
        };
        match figure::export(&ask, figure::Kind::Svg) {
            Ok(s) => out.push(s),
            Err(t) => {
                let line = lines.position(doc.code_place(i, t.line, t.column)).0;
                failed.push(format!("line {line}: {}", t.message));
            }
        }
    }
    if out.is_empty() {
        return Err(FfError::invalid(match failed.first() {
            Some(f) => format!("no drawing could be made; {f}"),
            None => "the document has no drawings".into(),
        }));
    }
    let mut w = vec![];
    if !failed.is_empty() {
        failed.truncate(12);
        w.push(Warning::new("md-drawing-failed", failed.join("; ")));
    }
    Ok((out, w))
}
