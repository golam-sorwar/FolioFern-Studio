//! Locates and runs optional local engines at fixed locations, never through the search path.
use ff_core::{FfError, Result};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

fn beside(names: &[&str]) -> Vec<PathBuf> {
    let Some(dir) = std::env::current_exe().ok().and_then(|e| e.parent().map(Path::to_path_buf)) else { return vec![] };
    ["engines", "../Resources/engines", "../lib/foliofern-studio"].iter().flat_map(|d| names.iter().map(|n| dir.join(d).join(n)).collect::<Vec<_>>()).collect()
}
fn pick(own: &[&str], system: &[&str]) -> Option<PathBuf> { beside(own).into_iter().chain(system.iter().map(PathBuf::from)).find(|p| p.is_file()) }

pub fn office() -> Option<PathBuf> {
    pick(&["libreoffice/program/soffice", "LibreOffice.app/Contents/MacOS/soffice", "libreoffice/program/soffice.exe"],
        &["/usr/bin/soffice", "/Applications/LibreOffice.app/Contents/MacOS/soffice", r"C:\Program Files\LibreOffice\program\soffice.exe"])
}
pub fn tesseract() -> Option<PathBuf> {
    pick(&["tesseract/tesseract", "tesseract/tesseract.exe"], &["/usr/bin/tesseract", "/opt/homebrew/bin/tesseract", "/usr/local/bin/tesseract", r"C:\Program Files\Tesseract-OCR\tesseract.exe"])
}
pub fn ocr_languages() -> Vec<String> {
    let Some(t) = tesseract() else { return vec![] };
    let Ok(o) = Command::new(t).arg("--list-langs").stdin(Stdio::null()).output() else { return vec![] };
    let all = [o.stdout, o.stderr].concat();
    String::from_utf8_lossy(&all).lines().skip(1).map(str::trim).filter(|l| !l.is_empty() && *l != "osd" && !l.contains(' ')).map(str::to_owned).collect()
}

/// Runs a helper with a clean environment, a time limit and no inherited input.
pub fn run(program: &Path, args: &[&std::ffi::OsStr], scratch: &Path, limit: Duration) -> Result<Vec<u8>> {
    let fail = |d: &str| FfError::damaged(d.to_owned());
    let out = std::fs::File::create(scratch.join("helper.out"))?;
    let mut c = Command::new(program);
    c.args(args).env_clear().current_dir(scratch).stdin(Stdio::null()).stdout(out).stderr(Stdio::null());
    // A dead proxy keeps helpers that honour it off the network.
    c.env("HOME", scratch).env("TMPDIR", scratch).env("LANG", "C.UTF-8").env("http_proxy", "http://127.0.0.1:9").env("https_proxy", "http://127.0.0.1:9").env("OMP_THREAD_LIMIT", "2");
    #[cfg(windows)]
    for k in ["SystemRoot", "TEMP", "TMP", "USERPROFILE", "APPDATA", "LOCALAPPDATA"] { c.env(k, std::env::var_os(k).unwrap_or_default()); }
    #[cfg(windows)]
    { use std::os::windows::process::CommandExt; c.creation_flags(0x0800_0000); }
    let mut child = c.spawn()?;
    let end = Instant::now() + limit;
    let status = loop {
        if let Some(s) = child.try_wait()? { break s; }
        if Instant::now() > end { let _ = child.kill(); let _ = child.wait(); return Err(fail("the converter took too long")); }
        std::thread::sleep(Duration::from_millis(30));
    };
    if !status.success() { return Err(fail("the converter could not read this file")); }
    Ok(std::fs::read(scratch.join("helper.out"))?)
}
