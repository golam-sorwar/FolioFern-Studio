//! Office documents to PDF, through an isolated local LibreOffice or the reader built in here.
use crate::{builtin, engines, sheets};
use ff_core::{FfError, OfficeOptions, OfficeParts, Result, Warning};
use ff_pdf::{font, Doc};
use std::{io::Read, time::Duration};

/// Identifies supported documents by content; the extension only separates formats sharing a container.
pub fn sniff(b: &[u8], name: &str) -> Option<&'static str> {
    let ext = name.rsplit('.').next().unwrap_or("").to_ascii_lowercase();
    if b.starts_with(b"{\\rtf") {
        return Some("rtf");
    }
    if b.starts_with(&[0xD0, 0xCF, 0x11, 0xE0]) {
        return ["doc", "xls", "ppt"].into_iter().find(|e| *e == ext);
    }
    if b.starts_with(b"PK\x03\x04") {
        let mut z = zip::ZipArchive::new(std::io::Cursor::new(b)).ok()?;
        let has = |z: &zip::ZipArchive<std::io::Cursor<&[u8]>>, n: &str| z.index_for_name(n).is_some();
        if has(&z, "word/document.xml") {
            return Some("docx");
        }
        if has(&z, "xl/workbook.xml") {
            return Some("xlsx");
        }
        if has(&z, "ppt/presentation.xml") {
            return Some("pptx");
        }
        let mut m = String::new();
        z.by_name("mimetype").ok()?.take(200).read_to_string(&mut m).ok()?;
        return match m.trim() {
            "application/vnd.oasis.opendocument.text" => Some("odt"),
            "application/vnd.oasis.opendocument.spreadsheet" => Some("ods"),
            "application/vnd.oasis.opendocument.presentation" => Some("odp"),
            _ => None,
        };
    }
    let markdown = matches!(ext.as_str(), "md" | "markdown" | "mdown");
    if markdown && (b.starts_with(&[0xFF, 0xFE]) || b.starts_with(&[0xFE, 0xFF]) || !b.contains(&0)) {
        // It has rules of its own for text that is not in UTF-8.
        return Some("md");
    }
    let t = std::str::from_utf8(b).ok()?;
    if t.contains('\0') {
        return None;
    }
    match ext.as_str() {
        "html" | "htm" => Some("html"),
        "txt" | "text" => Some("txt"),
        "csv" => Some("csv"),
        "css" => Some("css"),
        _ => None,
    }
}

/// Refuses archives that would expand far beyond a sensible document.
fn check_archive(b: &[u8]) -> Result<bool> {
    if !b.starts_with(b"PK") {
        return Ok(false);
    }
    let mut z = zip::ZipArchive::new(std::io::Cursor::new(b))
        .map_err(|_| FfError::damaged("the document package is damaged"))?;
    let (mut total, mut macros) = (0u64, false);
    for i in 0..z.len() {
        let f = z
            .by_index(i)
            .map_err(|_| FfError::damaged("the document package is damaged"))?;
        total = total.saturating_add(f.size());
        let name = f
            .name()
            .map_err(|_| FfError::damaged("the document package is damaged"))?;
        macros |= name.ends_with("vbaProject.bin") || name.starts_with("Basic/");
        if total > 2 << 30 {
            return Err(FfError::MemoryBudget {
                needed_mib: total >> 20,
                budget_mib: 2048,
            });
        }
    }
    Ok(macros)
}

type Archive<'a> = zip::ZipArchive<std::io::Cursor<&'a [u8]>>;
/// A part of a package as text. Larger ones than any real document has are cut off.
pub(crate) fn part(z: &mut Archive, name: &str) -> Option<String> {
    let mut v = vec![];
    z.by_name(name).ok()?.take(64 << 20).read_to_end(&mut v).ok()?;
    Some(String::from_utf8_lossy(&v).into_owned())
}
pub(crate) fn attribute<'a>(tag: &'a str, name: &str) -> Option<&'a str> {
    let mut from = 0;
    loop {
        let i = from + tag[from..].find(name)?;
        let rest = tag[i + name.len()..].trim_start();
        let own = tag[..i].ends_with(|c: char| c.is_whitespace() || c == '"' || c == '\'');
        if let Some(v) = rest.strip_prefix('=').filter(|_| own) {
            let v = v.trim_start();
            let q = v.chars().next().filter(|c| matches!(c, '"' | '\''))?;
            return v[1..].split(q).next();
        }
        from = i + name.len();
    }
}
/// The opening tags with a name, without their brackets.
pub(crate) fn tags<'a>(xml: &'a str, name: &'a str) -> impl Iterator<Item = &'a str> {
    xml.split('<').skip(1).filter_map(move |t| {
        let t = t.strip_prefix(name)?;
        t.starts_with(|c: char| c.is_whitespace() || c == '/' || c == '>')
            .then(|| t.split('>').next().unwrap_or("").trim_end_matches('/'))
    })
}
pub(crate) fn unescape(s: &str) -> String {
    s.replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&quot;", "\"")
        .replace("&apos;", "'")
        .replace("&amp;", "&")
}

/// What is inside a file, for choosing before it is converted.
pub fn parts(b: &[u8], kind: &str) -> OfficeParts {
    let mut p = OfficeParts::default();
    let Ok(mut z) = zip::ZipArchive::new(std::io::Cursor::new(b)) else {
        return p;
    };
    let mut fonts: Vec<String> = vec![];
    let mut add = |f: Option<&str>| {
        let f = f.map(unescape).unwrap_or_default();
        let f = f.trim_matches(['\'', '"', ' ']).to_owned();
        if !f.is_empty() && !f.starts_with('+') && !fonts.contains(&f) {
            fonts.push(f);
        }
    };
    match kind {
        "xlsx" => {
            p.sheets = sheets::list(&part(&mut z, "xl/workbook.xml").unwrap_or_default());
            let s = part(&mut z, "xl/styles.xml").unwrap_or_default();
            let used = s.split("</fonts>").next().unwrap_or("");
            tags(used, "name").for_each(|t| add(attribute(t, "val")));
        }
        "docx" => {
            for n in ["word/document.xml", "word/styles.xml"] {
                let s = part(&mut z, n).unwrap_or_default();
                tags(&s, "w:rFonts").for_each(|t| add(attribute(t, "w:ascii")));
            }
        }
        "pptx" => {
            let names: Vec<String> = z.file_names().filter_map(|n| n.ok()).map(|n| n.to_string()).collect();
            let slide = |n: &str, dir: &str| n.starts_with(dir) && n.ends_with(".xml");
            for n in &names {
                if slide(n, "ppt/slides/slide") {
                    let s = part(&mut z, n).unwrap_or_default();
                    p.slides += 1;
                    let hidden = tags(&s, "p:sld").next().and_then(|t| attribute(t, "show"));
                    p.hidden_slides += matches!(hidden, Some("0" | "false")) as usize;
                    tags(&s, "a:latin").for_each(|t| add(attribute(t, "typeface")));
                } else if slide(n, "ppt/notesSlides/notesSlide") {
                    p.notes += 1;
                } else if slide(n, "ppt/theme/theme1") {
                    let s = part(&mut z, n).unwrap_or_default();
                    tags(&s, "a:latin").for_each(|t| add(attribute(t, "typeface")));
                }
            }
        }
        "odt" | "ods" | "odp" => {
            let s = part(&mut z, "content.xml").unwrap_or_default();
            tags(&s, "style:font-face").for_each(|t| add(attribute(t, "svg:font-family")));
            if kind == "ods" {
                p.sheets = tags(&s, "table:table")
                    .filter_map(|t| attribute(t, "table:name"))
                    .map(|n| (unescape(n), false))
                    .collect();
            }
            if kind == "odp" {
                p.slides = tags(&s, "draw:page").count();
            }
        }
        _ => {}
    }
    p.missing_fonts = missing(fonts);
    p
}
/// Fonts that are not on this computer, each with the one shown instead.
pub(crate) fn missing(fonts: Vec<String>) -> Vec<String> {
    let have: std::collections::HashSet<String> = font::families().iter().map(|f| f.to_lowercase()).collect();
    fonts
        .into_iter()
        .filter(|f| !have.contains(&f.to_lowercase()))
        .map(|f| match font::twin(&f, false, false, "a") {
            Some(t) => {
                let mut fonts = font::Fonts::default();
                let i = fonts.install(t);
                format!("{f} (shown as {})", crate::word::font(&fonts.name(i)))
            }
            None => f,
        })
        .take(40)
        .collect()
}

fn convert(b: &[u8], kind: &str, to: &str) -> Result<Vec<u8>> {
    let exe = engines::office().ok_or(FfError::PackMissing { pack: "office".into() })?;
    let t = tempfile::Builder::new().prefix("cv").tempdir()?;
    let input = t.path().join(format!("source.{kind}"));
    std::fs::write(&input, b)?;
    let profile = t.path().join("profile");
    std::fs::create_dir_all(profile.join("user"))?;
    // Highest macro security, no link updates, no network services.
    let item = |p: &str, n: &str, v: &str| {
        format!("<item oor:path=\"/org.openoffice.Office.{p}\"><prop oor:name=\"{n}\" oor:op=\"fuse\"><value>{v}</value></prop></item>")
    };
    std::fs::write(profile.join("user/registrymodifications.xcu"), format!("<?xml version=\"1.0\" encoding=\"UTF-8\"?><oor:items xmlns:oor=\"http://openoffice.org/2001/registry\" xmlns:xs=\"http://www.w3.org/2001/XMLSchema\" xmlns:xsi=\"http://www.w3.org/2001/XMLSchema-instance\">{}{}{}{}{}</oor:items>",
        item("Common/Security/Scripting", "MacroSecurityLevel", "3"), item("Common/Security/Scripting", "DisableMacrosExecution", "true"), item("Common/Security/Scripting", "BlockUntrustedRefererLinks", "true"), item("Writer/Content/Update", "Link", "0"), item("Calc/Content/Update", "Link", "2")))?;
    let url = format!(
        "-env:UserInstallation=file://{}{}",
        if cfg!(windows) { "/" } else { "" },
        profile.to_string_lossy().replace('\\', "/").replace(' ', "%20")
    );
    let args: Vec<&std::ffi::OsStr> = vec![
        url.as_ref(),
        "--headless".as_ref(),
        "--norestore".as_ref(),
        "--nologo".as_ref(),
        "--convert-to".as_ref(),
        to.as_ref(),
        "--outdir".as_ref(),
        t.path().as_os_str(),
        input.as_os_str(),
    ];
    engines::run(&exe, &args, t.path(), Duration::from_secs(240))?;
    let ext = to.split(':').next().unwrap_or(to);
    std::fs::read(t.path().join(format!("source.{ext}")))
        .map_err(|_| FfError::damaged("the converter produced no document"))
}

/// Converts with LibreOffice where it is installed, and with the built-in reader everywhere else.
pub fn to_pdf(b: &[u8], kind: &str, o: &OfficeOptions) -> Result<(Vec<u8>, Vec<Warning>)> {
    if engines::office().is_none() {
        return built_in(b, kind, o);
    }
    let mut warnings = vec![];
    if check_archive(b)? {
        warnings.push(Warning::new("macros-ignored", "macros in the document were not run"));
    }
    let mut found = parts(b, kind);
    let mut own;
    let (mut b, mut kind) = (b, kind);
    if matches!(kind, "xlsx" | "xls" | "ods" | "csv") && sheets::wanted(o) {
        if kind != "xlsx" {
            // The page set-up is changed in one format only.
            own = convert(b, kind, "xlsx")?;
            (b, kind) = (&own, "xlsx");
            found.sheets = parts(b, kind).sheets;
        }
        own = sheets::arrange(b, o)?;
        b = &own;
    } else if found.sheets.iter().any(|s| s.1) {
        let n: Vec<&str> = found.sheets.iter().filter(|s| s.1).map(|s| s.0.as_str()).collect();
        warnings.push(Warning::new("sheets-hidden", n.join(", ")));
    }
    let to = if matches!(kind, "pptx" | "ppt" | "odp") && (o.notes || o.hidden_slides) {
        let on = |n: &str, v: bool| format!("\"{n}\":{{\"type\":\"boolean\",\"value\":\"{v}\"}}");
        format!(
            "pdf:impress_pdf_Export:{{{},{}}}",
            on("ExportNotesPages", o.notes),
            on("ExportHiddenSlides", o.hidden_slides)
        )
    } else {
        "pdf".into()
    };
    if found.hidden_slides > 0 && !o.hidden_slides {
        warnings.push(Warning::new("slides-hidden", found.hidden_slides.to_string()));
    }
    if !found.missing_fonts.is_empty() {
        warnings.push(Warning::new("fonts-missing", found.missing_fonts.join(", ")));
    }
    let out = convert(b, kind, &to)?;
    let mut d = Doc::open(&out, None)?;
    if d.page_ids().is_empty() {
        return Err(FfError::damaged("the converter produced no pages"));
    }
    neutralise(&mut d)?;
    Ok((d.save()?, warnings))
}

/// Refuses the kinds that only another program can read.
pub fn readable_alone(kind: &str) -> Result<()> {
    if let "doc" | "xls" | "ppt" = kind {
        return Err(FfError::unsupported(format!(
            "the old .{kind} format; save the file as .{kind}x first"
        )));
    }
    if kind == "odp" {
        return Err(FfError::unsupported(
            "OpenDocument presentations; save the file as .pptx first",
        ));
    }
    Ok(())
}

/// Converts without another program.
pub fn built_in(b: &[u8], kind: &str, o: &OfficeOptions) -> Result<(Vec<u8>, Vec<Warning>)> {
    readable_alone(kind)?;
    if !builtin::reads(kind) {
        return Err(FfError::unsupported("this file type"));
    }
    let mut warnings = vec![];
    if check_archive(b)? {
        warnings.push(Warning::new("macros-ignored", "macros in the document were not run"));
    }
    let found = parts(b, kind);
    let own;
    let mut b = b;
    if kind == "xlsx" && sheets::wanted(o) {
        own = sheets::arrange(b, o)?;
        b = &own;
    } else if found.sheets.iter().any(|s| s.1) {
        let n: Vec<&str> = found.sheets.iter().filter(|s| s.1).map(|s| s.0.as_str()).collect();
        warnings.push(Warning::new("sheets-hidden", n.join(", ")));
    }
    if found.hidden_slides > 0 && !o.hidden_slides {
        warnings.push(Warning::new("slides-hidden", found.hidden_slides.to_string()));
    }
    if !found.missing_fonts.is_empty() {
        warnings.push(Warning::new("fonts-missing", found.missing_fonts.join(", ")));
    }
    let (mut d, more) = builtin::to_pdf(b, kind, o)?;
    warnings.extend(more);
    neutralise(&mut d)?;
    Ok((d.save()?, warnings))
}

/// Drops the converter's identity while keeping the author's own details.
pub fn neutralise(d: &mut Doc) -> Result<()> {
    let i = d.info_mut()?;
    i.remove(b"Producer");
    i.remove(b"Creator");
    i.remove(b"CreationDate");
    if i.is_empty() {
        d.d.trailer.remove(b"Info");
    }
    if d.catalog()?.has(b"Metadata") {
        ff_pdf::inspect::write_xmp(d)?;
    }
    Ok(())
}
