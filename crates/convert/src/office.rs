//! Office documents to PDF through an isolated local LibreOffice.
use crate::engines;
use ff_core::{FfError, Result, Warning};
use ff_pdf::Doc;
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
    let t = std::str::from_utf8(b).ok()?;
    if t.contains('\0') {
        return None;
    }
    match ext.as_str() {
        "html" | "htm" => Some("html"),
        "md" | "markdown" => Some("md"),
        "txt" | "text" => Some("txt"),
        "csv" => Some("csv"),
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

pub fn to_pdf(b: &[u8], kind: &str) -> Result<(Vec<u8>, Vec<Warning>)> {
    let exe = engines::office().ok_or(FfError::PackMissing { pack: "office".into() })?;
    let mut warnings = vec![];
    if check_archive(b)? {
        warnings.push(Warning::new("macros-ignored", "macros in the document were not run"));
    }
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
        "pdf".as_ref(),
        "--outdir".as_ref(),
        t.path().as_os_str(),
        input.as_os_str(),
    ];
    engines::run(&exe, &args, t.path(), Duration::from_secs(240))?;
    let out = std::fs::read(t.path().join("source.pdf"))
        .map_err(|_| FfError::damaged("the converter produced no document"))?;
    let mut d = Doc::open(&out, None)?;
    if d.page_ids().is_empty() {
        return Err(FfError::damaged("the converter produced no pages"));
    }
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
