//! Hands finished PDFs to the printing system, which keeps letters and lines as they are.
use crate::command::{Printer, Sides};
use ff_core::{FfError, Result};
use std::path::Path;
#[cfg(unix)]
use std::process::Command;

/// Every program starts with a plain environment, so that its answers can be read.
#[cfg(unix)]
fn run(program: &str, args: &[&std::ffi::OsStr]) -> Option<(bool, String)> {
    let o = Command::new(program)
        .args(args)
        .env("LC_ALL", "C")
        .stdin(std::process::Stdio::null())
        .output()
        .ok()?;
    Some((o.status.success(), String::from_utf8_lossy(&o.stdout).into_owned()))
}

/// Printers of the system's printing service. Empty where there is none that takes a PDF.
#[cfg(unix)]
pub fn printers() -> Vec<Printer> {
    let ask = |a: &str| {
        run("/usr/bin/lpstat", &[a.as_ref()])
            .filter(|r| r.0)
            .map(|r| r.1)
            .unwrap_or_default()
    };
    // "system default destination: Name"
    let usual = ask("-d")
        .rsplit_once(": ")
        .map(|p| p.1.trim().to_owned())
        .unwrap_or_default();
    ask("-e")
        .lines()
        .map(str::trim)
        .filter(|l| named(l))
        .take(500)
        .map(|l| Printer {
            name: l.into(),
            usual: l == usual,
        })
        .collect()
}
#[cfg(not(unix))]
pub fn printers() -> Vec<Printer> {
    vec![]
}
/// A name that can't be mistaken for an option.
#[cfg(unix)]
fn named(n: &str) -> bool {
    !n.is_empty() && !n.starts_with('-') && !n.contains(|c: char| c.is_whitespace() || c.is_control())
}

#[cfg(unix)]
pub fn send(file: &Path, printer: &str, copies: u32, sides: Sides) -> Result<()> {
    if !(1..=999).contains(&copies) {
        return Err(FfError::invalid("choose 1 to 999 copies"));
    }
    if !printers().iter().any(|p| p.name == printer) {
        return Err(FfError::invalid("this printer is no longer there"));
    }
    let copies = copies.to_string();
    let sides = match sides {
        Sides::One => "sides=one-sided",
        Sides::LongEdge => "sides=two-sided-long-edge",
        Sides::ShortEdge => "sides=two-sided-short-edge",
    };
    // The sheets already have their final size, so the printer must not fit them again.
    let args: [&std::ffi::OsStr; 13] = [
        "-d".as_ref(),
        printer.as_ref(),
        "-n".as_ref(),
        copies.as_ref(),
        "-t".as_ref(),
        "Document".as_ref(),
        "-o".as_ref(),
        sides.as_ref(),
        "-o".as_ref(),
        "print-scaling=none".as_ref(),
        "-s".as_ref(),
        "--".as_ref(),
        file.as_os_str(),
    ];
    match run("/usr/bin/lp", &args) {
        Some((true, _)) => Ok(()),
        _ => Err(FfError::invalid("the printer did not take the document")),
    }
}
#[cfg(not(unix))]
pub fn send(_: &Path, _: &str, _: u32, _: Sides) -> Result<()> {
    Err(FfError::unsupported("printing without the system dialog"))
}
