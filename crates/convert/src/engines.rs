//! Locates and runs optional local engines at fixed locations, never through the search path.
use ff_core::{FfError, Result};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

fn beside(names: &[&str]) -> Vec<PathBuf> {
    let Some(dir) = std::env::current_exe()
        .ok()
        .and_then(|e| e.parent().map(Path::to_path_buf))
    else {
        return vec![];
    };
    ["engines", "../Resources/engines", "../lib/FolioFern Studio/engines"]
        .iter()
        .flat_map(|d| names.iter().map(|n| dir.join(d).join(n)).collect::<Vec<_>>())
        .collect()
}
fn pick(own: &[&str], system: &[&str]) -> Option<PathBuf> {
    beside(own)
        .into_iter()
        .chain(system.iter().map(PathBuf::from))
        .find(|p| p.is_file())
}

pub fn office() -> Option<PathBuf> {
    pick(
        &[
            "libreoffice/program/soffice",
            "LibreOffice.app/Contents/MacOS/soffice",
            "libreoffice/program/soffice.exe",
        ],
        &[
            "/usr/bin/soffice",
            "/Applications/LibreOffice.app/Contents/MacOS/soffice",
            r"C:\Program Files\LibreOffice\program\soffice.exe",
        ],
    )
}
pub fn tesseract() -> Option<PathBuf> {
    pick(
        &["tesseract/tesseract", "tesseract/tesseract.exe"],
        &[
            "/usr/bin/tesseract",
            "/opt/homebrew/bin/tesseract",
            "/usr/local/bin/tesseract",
            r"C:\Program Files\Tesseract-OCR\tesseract.exe",
        ],
    )
}
pub fn ocr_languages() -> Vec<String> {
    let Some(t) = tesseract() else { return vec![] };
    let Ok(o) = Command::new(t).arg("--list-langs").stdin(Stdio::null()).output() else {
        return vec![];
    };
    let all = [o.stdout, o.stderr].concat();
    String::from_utf8_lossy(&all)
        .lines()
        .skip(1)
        .map(str::trim)
        .filter(|l| !l.is_empty() && *l != "osd" && !l.contains(' '))
        .map(str::to_owned)
        .collect()
}

/// The independent PDF/A validator, where one is installed.
pub fn verapdf() -> Option<PathBuf> {
    pick(
        &["verapdf/verapdf", "verapdf/verapdf.bat"],
        &[
            "/opt/verapdf/verapdf",
            "/Applications/verapdf/verapdf",
            r"C:\Program Files\veraPDF\verapdf.bat",
        ],
    )
}
/// Checks a file against PDF/A-2b. `None` when no validator is installed.
pub fn archive_valid(pdf: &[u8]) -> Result<Option<bool>> {
    let Some(v) = verapdf() else { return Ok(None) };
    let t = tempfile::Builder::new().prefix("ar").tempdir()?;
    let f = t.path().join("a.pdf");
    std::fs::write(&f, pdf)?;
    let r = run(
        &v,
        &[
            "--flavour".as_ref(),
            "2b".as_ref(),
            "--format".as_ref(),
            "text".as_ref(),
            f.as_os_str(),
        ],
        t.path(),
        Duration::from_secs(300),
    );
    // The validator also signals a failed document through its exit code, so its report decides.
    let report = r.or_else(|e| std::fs::read(t.path().join("helper.out")).map_err(|_| e))?;
    match String::from_utf8_lossy(&report).lines().find_map(|l| {
        l.split_whitespace()
            .next()
            .filter(|w| matches!(*w, "PASS" | "FAIL"))
            .map(|w| w == "PASS")
    }) {
        Some(p) => Ok(Some(p)),
        None => Err(FfError::verify("the archive validator did not answer")),
    }
}
/// A local model shipped beside the application.
pub fn model(file: &str) -> Option<PathBuf> {
    let mut v = beside(&[file]);
    if cfg!(debug_assertions) {
        v.push(
            Path::new(env!("CARGO_MANIFEST_DIR"))
                .join("../../vendor/models")
                .join(file),
        );
    }
    v.into_iter().find(|p| p.is_file())
}

/// Runs a helper with a clean environment, a time limit and no inherited input.
pub fn run(program: &Path, args: &[&std::ffi::OsStr], scratch: &Path, limit: Duration) -> Result<Vec<u8>> {
    let fail = |d: &str| FfError::damaged(d.to_owned());
    let out = std::fs::File::create(scratch.join("helper.out"))?;
    let mut c = Command::new(program);
    c.args(args)
        .env_clear()
        .current_dir(scratch)
        .stdin(Stdio::null())
        .stdout(out)
        .stderr(Stdio::null());
    // A dead proxy keeps helpers that honour it off the network.
    c.env("HOME", scratch)
        .env("TMPDIR", scratch)
        .env("LANG", "C.UTF-8")
        .env("http_proxy", "http://127.0.0.1:9")
        .env("https_proxy", "http://127.0.0.1:9")
        .env("OMP_THREAD_LIMIT", "2");
    #[cfg(windows)]
    for k in ["SystemRoot", "TEMP", "TMP", "USERPROFILE", "APPDATA", "LOCALAPPDATA"] {
        c.env(k, std::env::var_os(k).unwrap_or_default());
    }
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        c.creation_flags(0x0800_0000);
    }
    let mut child = c.spawn()?;
    let end = Instant::now() + limit;
    let status = loop {
        if let Some(s) = child.try_wait()? {
            break s;
        }
        if Instant::now() > end {
            let _ = child.kill();
            let _ = child.wait();
            return Err(fail("the converter took too long"));
        }
        std::thread::sleep(Duration::from_millis(30));
    };
    if !status.success() {
        return Err(fail("the converter could not read this file"));
    }
    Ok(std::fs::read(scratch.join("helper.out"))?)
}
