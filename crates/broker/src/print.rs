//! Hands finished PDFs to the printing system, which keeps letters and lines as they are, and asks it what a printer
//! can do. Only printers that the system already knows are named; nothing here looks for others.
use crate::command::{Printer, Sides};
use ff_core::{FfError, Result};
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};
#[cfg(unix)]
use std::{
    collections::HashMap,
    io::Read,
    process::{Command, Stdio},
    sync::{Mutex, OnceLock},
    time::{Duration, Instant},
};
use ts_rs::TS;

/// How long the printing system may take to answer.
#[cfg(unix)]
const LONGEST: Duration = Duration::from_secs(15);

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, TS)]
#[serde(rename_all = "lowercase")]
#[ts(export)]
// Windows says nothing about its printers yet.
#[cfg_attr(not(unix), allow(dead_code))]
pub enum PrinterState {
    Ready,
    Printing,
    Stopped,
    #[default]
    Unknown,
}
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "lowercase")]
#[ts(export)]
pub enum PrintQuality {
    Draft,
    #[default]
    Normal,
    High,
}

/// Paper a printer takes. Sizes are in points.
#[derive(Debug, Clone, Default, PartialEq, Serialize, TS)]
#[ts(export, optional_fields)]
pub struct PrinterPaper {
    /// The printing system's own word for it.
    pub id: String,
    pub name: String,
    pub width: f32,
    pub height: f32,
    /// What the printer leaves white: left, bottom, right, top. Missing when the system doesn't tell.
    pub margins: Option<[f32; 4]>,
    /// The printer names it as paper without a white edge.
    pub borderless: bool,
}
#[derive(Debug, Clone, Default, PartialEq, Serialize, TS)]
#[ts(export)]
pub struct PrinterTray {
    pub id: String,
    pub name: String,
}
/// What became of a document this program sent to the printing system.
#[derive(Debug, Clone, Default, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PrintReceipt {
    /// The name the printing system gave the request; empty when it did not say.
    pub job: String,
    /// The printing system took the request.
    pub accepted: bool,
    /// The printer takes new documents now.
    pub accepting: bool,
    /// Queued, printing, completed, cancelled, aborted, held, failed or unknown.
    pub state: String,
}
#[cfg_attr(not(unix), allow(dead_code))]
impl PrintReceipt {
    /// The printing system is done with the request, whatever the outcome.
    pub fn is_final(&self) -> bool {
        matches!(self.state.as_str(), "completed" | "cancelled" | "aborted" | "failed")
    }
    /// Sending the same document again needs a person's check first.
    pub fn needs_confirmation(&self) -> bool {
        !self.accepted
            || matches!(
                self.state.as_str(),
                "cancelled" | "aborted" | "failed" | "held" | "unknown"
            )
    }
}
/// One queued request from the printing system, with its name and state line.
#[cfg(unix)]
fn job_line<'a>(text: &'a str, job: &str) -> Option<&'a str> {
    text.lines().find(|l| l.split_whitespace().next() == Some(job))
}
fn is_false(v: &bool) -> bool {
    !*v
}
/// What the system says about a printer. Empty lists mean that it doesn't say.
#[derive(Debug, Clone, Default, PartialEq, Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export, optional_fields)]
pub struct PrinterDetails {
    pub state: PrinterState,
    /// Whether new documents are taken.
    pub accepts: bool,
    /// What the printer reports, such as missing paper, in the words of the system.
    pub notes: Vec<String>,
    pub papers: Vec<PrinterPaper>,
    pub trays: Vec<PrinterTray>,
    /// The paper and tray used without a choice; empty when unknown.
    pub paper: String,
    pub tray: String,
    pub two_sided: Option<bool>,
    pub colour: Option<bool>,
    /// The last request sent to this printer, when this run has sent one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(skip)]
    #[cfg_attr(not(unix), allow(dead_code))]
    pub last: Option<PrintReceipt>,
    /// The last request needs a person's check before sending it again.
    #[serde(default, skip_serializing_if = "is_false")]
    #[ts(skip)]
    #[cfg_attr(not(unix), allow(dead_code))]
    pub needs_attention: bool,
}
/// Choices for one print. Everything left out is up to the printer.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize, TS)]
#[serde(default, deny_unknown_fields)]
#[ts(export, optional_fields)]
pub struct PrintOptions {
    pub paper: Option<String>,
    pub tray: Option<String>,
    #[ts(as = "Option<_>")]
    pub grey: bool,
    #[ts(as = "Option<_>")]
    pub quality: PrintQuality,
    /// Collates copies into whole documents when more than one is printed.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(skip)]
    pub collate: Option<bool>,
    /// Cancels the last request sent to this printer instead of printing a file.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(skip)]
    pub cancel: Option<bool>,
}

/// The programs and printer descriptions of the system's printing service.
pub struct Printing {
    programs: PathBuf,
    descriptions: PathBuf,
}
impl Printing {
    pub fn system() -> Self {
        // Tests put made-up programs here. A finished build never looks at it.
        #[cfg(debug_assertions)]
        if let Some(d) = std::env::var_os("FF_PRINTING").map(PathBuf::from) {
            return Self {
                descriptions: d.join("ppd"),
                programs: d,
            };
        }
        Self {
            programs: "/usr/bin".into(),
            descriptions: "/etc/cups/ppd".into(),
        }
    }
}

#[cfg(unix)]
impl Printing {
    /// Every program starts with a plain environment, so that its answers can be read.
    fn run(&self, program: &str, args: &[&std::ffi::OsStr]) -> Option<(bool, String)> {
        let mut child = Command::new(self.programs.join(program))
            .args(args)
            .env("LC_ALL", "C")
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
            .ok()?;
        let mut out = child.stdout.take()?;
        // Read beside the wait, because a long answer would otherwise fill the pipe and never end.
        let said = std::thread::spawn(move || {
            let mut b = vec![];
            let _ = out.by_ref().take(4 << 20).read_to_end(&mut b);
            b
        });
        let end = Instant::now() + LONGEST;
        let ok = loop {
            match child.try_wait() {
                Ok(Some(s)) => break s.success(),
                Ok(None) if Instant::now() < end => std::thread::sleep(Duration::from_millis(10)),
                _ => {
                    let _ = child.kill();
                    let _ = child.wait();
                    return None;
                }
            }
        };
        Some((ok, String::from_utf8_lossy(&said.join().ok()?).into_owned()))
    }
    fn ask(&self, program: &str, args: &[&str]) -> String {
        let args: Vec<&std::ffi::OsStr> = args.iter().map(AsRef::as_ref).collect();
        self.run(program, &args)
            .filter(|r| r.0)
            .map(|r| r.1)
            .unwrap_or_default()
    }

    /// Printers of the system's printing service. Empty where there is none that takes a PDF.
    pub fn printers(&self) -> Vec<Printer> {
        // "system default destination: Name"
        let usual = self
            .ask("lpstat", &["-d"])
            .rsplit_once(": ")
            .map(|p| p.1.trim().to_owned())
            .unwrap_or_default();
        self.ask("lpstat", &["-e"])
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
    fn known(&self, printer: &str) -> Result<()> {
        if self.printers().iter().any(|p| p.name == printer) {
            Ok(())
        } else {
            Err(FfError::invalid("this printer is no longer there"))
        }
    }
    fn description(&self, printer: &str) -> String {
        // Names of printers hold no slash, but this one becomes part of a path.
        if printer.contains(['/', '\\']) || printer.starts_with('.') {
            return String::new();
        }
        // Often only administrators may read it. Then its facts are missing, which the answer shows.
        let mut text = vec![];
        let _ = std::fs::File::open(self.descriptions.join(format!("{printer}.ppd")))
            .and_then(|f| f.take(8 << 20).read_to_end(&mut text));
        String::from_utf8_lossy(&text).into_owned()
    }
    fn key(&self, printer: &str) -> String {
        format!("{}|{printer}", self.programs.display())
    }
    fn remembered(&self, printer: &str) -> Option<PrintReceipt> {
        recent().lock().ok().and_then(|m| m.get(&self.key(printer)).cloned())
    }
    fn remember(&self, printer: &str, receipt: &PrintReceipt) {
        if let Ok(mut map) = recent().lock() {
            map.insert(self.key(printer), receipt.clone());
        }
    }
    fn refresh(&self, printer: &str, mut receipt: PrintReceipt, pstate: PrinterState, accepts: bool) -> PrintReceipt {
        receipt.accepting = accepts;
        if !receipt.is_final() && !receipt.job.is_empty() {
            let active = self.ask("lpstat", &["-W", "not-completed", "-o", printer]);
            let completed = self.ask("lpstat", &["-W", "completed", "-o", printer]);
            receipt.state = job_state(&active, &completed, &receipt.job, pstate);
        }
        receipt
    }
    pub fn details(&self, printer: &str) -> Result<PrinterDetails> {
        self.known(printer)?;
        let mut d = choices(
            &self.ask("lpoptions", &["-p", printer, "-l"]),
            &self.description(printer),
        );
        (d.state, d.notes) = state(&self.ask("lpstat", &["-l", "-p", printer]));
        d.accepts = !self.ask("lpstat", &["-a", printer]).contains("not accepting");
        if self.remembered(printer).is_some() {
            if let Ok(last) = self.refresh_last(printer) {
                d.needs_attention = last.needs_confirmation();
                d.last = Some(last);
            }
        }
        Ok(d)
    }
    /// Reads the printing system again for the last request sent to this printer.
    pub fn refresh_last(&self, printer: &str) -> Result<PrintReceipt> {
        self.known(printer)?;
        let receipt = self
            .remembered(printer)
            .ok_or_else(|| FfError::invalid("nothing was sent to this printer yet"))?;
        let (pstate, _) = state(&self.ask("lpstat", &["-l", "-p", printer]));
        let accepts = !self.ask("lpstat", &["-a", printer]).contains("not accepting");
        let updated = self.refresh(printer, receipt, pstate, accepts);
        self.remember(printer, &updated);
        Ok(updated)
    }
    /// Cancels the last request sent to this printer, when the printing system allows it.
    pub fn cancel_last(&self, printer: &str) -> Result<PrintReceipt> {
        self.known(printer)?;
        let mut receipt = self
            .remembered(printer)
            .ok_or_else(|| FfError::invalid("nothing was sent to this printer yet"))?;
        if !named(&receipt.job) {
            return Err(FfError::invalid("the printing system did not name the last document"));
        }
        if receipt.is_final() {
            return Err(FfError::invalid("the last document is no longer waiting"));
        }
        match self.run("cancel", &[receipt.job.as_ref()]) {
            Some((true, _)) => {
                receipt.state = "cancelled".into();
                self.remember(printer, &receipt);
                Ok(receipt)
            }
            _ => Err(FfError::invalid("the printing system did not cancel the document")),
        }
    }

    pub fn send(&self, file: &Path, printer: &str, copies: u32, sides: Sides, o: &PrintOptions) -> Result<()> {
        self.submit(file, printer, copies, sides, o).map(|_| ())
    }

    /// Sends a finished file and records what the printing system accepted and what became of it.
    pub fn submit(
        &self,
        file: &Path,
        printer: &str,
        copies: u32,
        sides: Sides,
        o: &PrintOptions,
    ) -> Result<PrintReceipt> {
        if !(1..=999).contains(&copies) {
            return Err(FfError::invalid("choose 1 to 999 copies"));
        }
        self.known(printer)?;
        if o.cancel == Some(true) {
            return self.cancel_last(printer);
        }
        let mut set = vec![
            match sides {
                Sides::One => "sides=one-sided",
                Sides::LongEdge => "sides=two-sided-long-edge",
                Sides::ShortEdge => "sides=two-sided-short-edge",
            }
            .to_owned(),
            // The sheets already have their final size, so the printer must not fit them again.
            "print-scaling=none".to_owned(),
        ];
        match o.quality {
            PrintQuality::Draft => set.push("print-quality=3".into()),
            PrintQuality::Normal => {}
            PrintQuality::High => set.push("print-quality=5".into()),
        }
        if o.grey {
            set.push("print-color-mode=monochrome".into());
        }
        if copies > 1 {
            if let Some(collate) = o.collate {
                set.push(format!("collate={collate}"));
            }
        }
        if o.paper.is_some() || o.tray.is_some() {
            let d = self.details(printer)?;
            // Only words that the printer itself named are passed on.
            if let Some(p) = &o.paper {
                if !d.papers.iter().any(|x| x.id == *p) {
                    return Err(FfError::invalid("this printer doesn’t offer the chosen paper"));
                }
                set.push(format!("PageSize={p}"));
            }
            if let Some(t) = &o.tray {
                if !d.trays.iter().any(|x| x.id == *t) {
                    return Err(FfError::invalid("this printer doesn’t offer the chosen tray"));
                }
                set.push(format!("InputSlot={t}"));
            }
        }
        let copies = copies.to_string();
        let first = ["-d", printer, "-n", &copies, "-t", "Document"];
        let mut args: Vec<&std::ffi::OsStr> = first.into_iter().map(AsRef::as_ref).collect();
        for s in &set {
            args.extend::<[&std::ffi::OsStr; 2]>(["-o".as_ref(), s.as_ref()]);
        }
        args.extend::<[&std::ffi::OsStr; 3]>(["-s".as_ref(), "--".as_ref(), file.as_os_str()]);
        let Some((true, said)) = self.run("lp", &args) else {
            return Err(FfError::invalid("the printer did not take the document"));
        };
        let job = job_from_lp(&said);
        let accepting = !self.ask("lpstat", &["-a", printer]).contains("not accepting");
        let (printer_state, _) = state(&self.ask("lpstat", &["-l", "-p", printer]));
        let active = self.ask("lpstat", &["-W", "not-completed", "-o", printer]);
        let completed = self.ask("lpstat", &["-W", "completed", "-o", printer]);
        let receipt = PrintReceipt {
            state: job_state(&active, &completed, &job, printer_state),
            job,
            accepted: true,
            accepting,
        };
        self.remember(printer, &receipt);
        Ok(receipt)
    }
}
#[cfg(not(unix))]
impl Printing {
    pub fn printers(&self) -> Vec<Printer> {
        let _ = (&self.programs, &self.descriptions);
        vec![]
    }
    pub fn details(&self, _: &str) -> Result<PrinterDetails> {
        Err(FfError::unsupported("printing without the system dialog"))
    }
    pub fn send(&self, _: &Path, _: &str, _: u32, _: Sides, _: &PrintOptions) -> Result<()> {
        Err(FfError::unsupported("printing without the system dialog"))
    }
    pub fn submit(&self, _: &Path, _: &str, _: u32, _: Sides, _: &PrintOptions) -> Result<PrintReceipt> {
        Err(FfError::unsupported("printing without the system dialog"))
    }
    pub fn refresh_last(&self, _: &str) -> Result<PrintReceipt> {
        Err(FfError::unsupported("printing without the system dialog"))
    }
    pub fn cancel_last(&self, _: &str) -> Result<PrintReceipt> {
        Err(FfError::unsupported("printing without the system dialog"))
    }
}

#[cfg(unix)]
fn recent() -> &'static Mutex<HashMap<String, PrintReceipt>> {
    static RECENT: OnceLock<Mutex<HashMap<String, PrintReceipt>>> = OnceLock::new();
    RECENT.get_or_init(|| Mutex::new(HashMap::new()))
}

/// Reads the request name from `lp` such as `request id is Front_Desk-42 (1 file(s))`.
#[cfg(unix)]
fn job_from_lp(out: &str) -> String {
    out.lines()
        .find_map(|l| {
            let rest = l.trim().strip_prefix("request id is ")?;
            let job = rest.split_whitespace().next()?.trim_end_matches([';', ',']);
            named(job).then(|| job.to_owned())
        })
        .unwrap_or_default()
}

/// Which of queued, printing, completed, cancelled, aborted, held or unknown fits a request.
#[cfg(unix)]
fn job_state(active: &str, completed: &str, job: &str, printer_state: PrinterState) -> String {
    if job.is_empty() {
        return "unknown".into();
    }
    if let Some(line) = job_line(active, job) {
        let low = line.to_lowercase();
        if low.contains(" held") || low.contains("paused") {
            "held".into()
        } else if printer_state == PrinterState::Printing {
            "printing".into()
        } else {
            "queued".into()
        }
    } else if let Some(line) = job_line(completed, job) {
        let low = line.to_lowercase();
        if low.contains("cancel") {
            "cancelled".into()
        } else if low.contains("abort") {
            "aborted".into()
        } else {
            "completed".into()
        }
    } else {
        "unknown".into()
    }
}

/// A name that can't be mistaken for an option.
#[cfg(unix)]
fn named(n: &str) -> bool {
    !n.is_empty() && !n.starts_with('-') && !n.contains(|c: char| c.is_whitespace() || c.is_control())
}

/// Reads "printer Name is idle.  enabled since …" with the lines of details below it.
#[cfg(unix)]
fn state(t: &str) -> (PrinterState, Vec<String>) {
    let first = t.lines().next().unwrap_or("");
    let s = if first.contains(" disabled") {
        PrinterState::Stopped
    } else if first.contains("now printing") {
        PrinterState::Printing
    } else if first.contains(" is idle") {
        PrinterState::Ready
    } else {
        PrinterState::Unknown
    };
    let mut notes = vec![];
    for (n, l) in t.lines().enumerate().skip(1) {
        let l = l.trim();
        // The first line below holds the reason in plain words, when there is one.
        if n == 1 && !l.is_empty() && !l.contains(':') && l != "reason unknown" {
            notes.push(l.to_owned());
        } else if let Some(a) = l.strip_prefix("Alerts:") {
            notes.extend(
                a.split([',', ' '])
                    .map(|a| a.trim().trim_end_matches("-warning").trim_end_matches("-error"))
                    .map(|a| a.trim_end_matches("-report"))
                    .filter(|a| !a.is_empty() && *a != "none" && *a != "paused")
                    .map(|a| a.replace('-', " ")),
            );
        }
    }
    notes.truncate(8);
    (s, notes)
}

/// Reads options such as `PageSize/Media Size: *A4 Letter`, with names, sizes and margins from the description.
#[cfg(unix)]
fn choices(options: &str, description: &str) -> PrinterDetails {
    // `*Key choice/Name: "value"`
    let told = |key: &str| -> Vec<(String, String, String)> {
        description
            .lines()
            .filter_map(|l| {
                let (head, value) = l
                    .strip_prefix('*')?
                    .strip_prefix(key)?
                    .strip_prefix(' ')?
                    .split_once(':')?;
                let (id, name) = head.split_once('/').unwrap_or((head, ""));
                let value = value.trim().trim_matches('"').to_owned();
                Some((id.trim().to_owned(), name.trim().to_owned(), value))
            })
            .take(2000)
            .collect()
    };
    let numbers = |v: &str| -> Vec<f32> { v.split_whitespace().filter_map(|n| n.parse().ok()).collect() };
    let mut d = PrinterDetails::default();
    for l in options.lines() {
        let Some((head, list)) = l.split_once(':') else {
            continue;
        };
        let key = head.split('/').next().unwrap_or("").trim();
        let usual = list.split_whitespace().find_map(|c| c.strip_prefix('*')).unwrap_or("");
        let all: Vec<&str> = list
            .split_whitespace()
            .map(|c| c.trim_start_matches('*'))
            .filter(|c| named(c) && !c.starts_with("Custom."))
            .take(500)
            .collect();
        match key {
            "PageSize" => {
                let (names, sizes, areas) = (told("PageSize"), told("PaperDimension"), told("ImageableArea"));
                let find = |v: &[(String, String, String)], id: &str| v.iter().find(|x| x.0 == id).cloned();
                d.paper = usual.to_owned();
                d.papers = all
                    .iter()
                    .filter_map(|id| {
                        let size = find(&sizes, id).map(|s| numbers(&s.2)).filter(|s| s.len() == 2);
                        let [w, h] = size.map(|s| [s[0], s[1]]).or_else(|| paper_size(id))?;
                        let margins = find(&areas, id)
                            .map(|a| numbers(&a.2))
                            .filter(|a| a.len() == 4)
                            .map(|a| [a[0], a[1], w - a[2], h - a[3]].map(|m| m.max(0.0)));
                        let low = id.to_lowercase();
                        Some(PrinterPaper {
                            id: (*id).to_owned(),
                            name: find(&names, id).map(|n| n.1).unwrap_or_default(),
                            width: w,
                            height: h,
                            // A size with nothing left white is borderless, whatever it is called.
                            borderless: low.contains("borderless")
                                || low.contains("fullbleed")
                                || low.ends_with(".fb")
                                || margins.is_some_and(|m| m.iter().all(|m| *m < 0.5)),
                            margins,
                        })
                    })
                    .collect();
            }
            "InputSlot" | "MediaSource" => {
                let names = told(key);
                d.tray = usual.to_owned();
                d.trays = all
                    .iter()
                    .map(|id| PrinterTray {
                        id: (*id).to_owned(),
                        name: names
                            .iter()
                            .find(|n| n.0 == *id)
                            .map(|n| n.1.clone())
                            .unwrap_or_default(),
                    })
                    .collect();
            }
            "Duplex" | "JCLDuplex" | "EFDuplex" | "KD03Duplex" => {
                d.two_sided = Some(all.iter().any(|c| !matches!(*c, "None" | "Off" | "False" | "Simplex")));
            }
            "ColorModel" | "ColorMode" | "OutputMode" if d.colour.is_none() => {
                let grey = |c: &&&str| {
                    let c = c.to_lowercase();
                    ["gray", "grey", "black", "mono", "bw", "kgray"]
                        .iter()
                        .any(|w| c.contains(w))
                };
                let known = |c: &&&str| {
                    let c = c.to_lowercase();
                    ["rgb", "cmy", "color", "colour"].iter().any(|w| c.contains(w)) && !c.contains("mono")
                };
                d.colour = if all.iter().any(|c| known(&c) && !grey(&c)) {
                    Some(true)
                } else {
                    all.iter().any(|c| grey(&c)).then_some(false)
                };
            }
            _ => {}
        }
    }
    if d.colour.is_none() {
        d.colour = description
            .lines()
            .find_map(|l| l.strip_prefix("*ColorDevice:"))
            .map(|v| v.trim() == "True");
    }
    d
}

/// The size a paper's name tells, in points: well-known names, and sizes such as `w288h432`, `4x6` or `100x150mm`.
#[cfg(unix)]
fn paper_size(id: &str) -> Option<[f32; 2]> {
    let base = id.split('.').next().unwrap_or(id);
    let mm = |w: f32, h: f32| Some([w * 72.0 / 25.4, h * 72.0 / 25.4]);
    match base {
        "A3" => return mm(297.0, 420.0),
        "A4" => return mm(210.0, 297.0),
        "A5" => return mm(148.0, 210.0),
        "A6" => return mm(105.0, 148.0),
        "B4" => return mm(257.0, 364.0),
        "B5" => return mm(182.0, 257.0),
        "Letter" => return Some([612.0, 792.0]),
        "Legal" => return Some([612.0, 1008.0]),
        "Tabloid" => return Some([792.0, 1224.0]),
        "Executive" => return Some([522.0, 756.0]),
        _ => {}
    }
    if let Some((w, h)) = base.strip_prefix('w').and_then(|r| r.split_once('h')) {
        return Some([w.parse().ok()?, h.parse().ok()?]);
    }
    let (w, h) = id.split_once('x')?;
    let end = h.find(|c: char| !c.is_ascii_digit() && c != '.').unwrap_or(h.len());
    let (w, n): (f32, f32) = (w.parse().ok()?, h[..end].trim_end_matches('.').parse().ok()?);
    let size = if h[end..].starts_with("mm") {
        mm(w, n)?
    } else {
        [w * 72.0, n * 72.0]
    };
    size.iter().all(|s| (36.0..=14_400.0).contains(s)).then_some(size)
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;
    use std::os::unix::fs::PermissionsExt;

    const OPTIONS: &str = "PageSize/Media Size: Letter *A4 A4.Borderless w288h432 4x6.FB Custom.WIDTHxHEIGHT Odd\n\
        InputSlot/Media Source: *Auto Tray1 Tray2 -x\n\
        Duplex/2-Sided Printing: *None DuplexNoTumble DuplexTumble\n\
        ColorModel/Output Mode: Gray *RGB\n";
    const DESCRIPTION: &str = "*PPD-Adobe: \"4.3\"\n*ColorDevice: True\n\
        *PageSize A4/A4 210 x 297 mm: \"<</PageSize[595 842]>>setpagedevice\"\n\
        *PaperDimension A4/A4: \"595 842\"\n*ImageableArea A4/A4: \"12 14 580 830\"\n\
        *PaperDimension A4.Borderless/A4: \"595 842\"\n*ImageableArea A4.Borderless/A4: \"0 0 595 842\"\n\
        *InputSlot Tray2/Large tray: \"<</MediaPosition 1>>setpagedevice\"\n";

    /// Programs that answer as the printing system does and write down what they were asked.
    fn stand_in(state: &str) -> (tempfile::TempDir, Printing) {
        let d = tempfile::tempdir().unwrap();
        let at = |n: &str| d.path().join(n);
        let say = |n: &str, body: String| {
            std::fs::write(at(n), format!("#!/bin/sh\n{body}")).unwrap();
            std::fs::set_permissions(at(n), std::fs::Permissions::from_mode(0o755)).unwrap();
        };
        std::fs::write(at("options.txt"), OPTIONS).unwrap();
        std::fs::write(at("state.txt"), state).unwrap();
        say(
            "lpstat",
            format!(
                "cd '{}'\ncase \"$1\" in\n-d) echo 'system default destination: Front_Desk';;\n\
                 -e) printf 'Cellar\\nFront_Desk\\n-evil\\ntwo words\\n';;\n\
                 -l) cat state.txt;;\n\
                 -a) echo \"$2 accepting requests since today\";;\n\
                 -W) if [ -f active.txt ]; then case \"$2\" in not-completed) cat active.txt;; completed) cat completed.txt 2>/dev/null;; esac; else cat jobs.txt 2>/dev/null; fi;;\nesac\n",
                d.path().display()
            ),
        );
        say("lpoptions", format!("cat '{}'\n", at("options.txt").display()));
        say(
            "lp",
            format!(
                "printf '%s\\n' \"$@\" > '{}'\necho 'request id is Front_Desk-7 (1 file(s))'\n",
                at("sent.txt").display()
            ),
        );
        say(
            "cancel",
            format!("printf '%s\\n' \"$@\" > '{}'\n", at("canceled.txt").display()),
        );
        std::fs::create_dir(at("ppd")).unwrap();
        std::fs::write(at("ppd/Front_Desk.ppd"), DESCRIPTION).unwrap();
        let p = Printing {
            programs: d.path().into(),
            descriptions: at("ppd"),
        };
        (d, p)
    }

    #[test]
    fn a_printer_tells_its_paper_trays_margins_and_state() {
        let (_d, p) = stand_in("printer Front_Desk is idle.  enabled since today\n\tForm mounted:\n\tAlerts: media-low-warning toner-empty-error\n");
        let all = p.printers();
        assert_eq!(
            all.iter().map(|p| (p.name.as_str(), p.usual)).collect::<Vec<_>>(),
            [("Cellar", false), ("Front_Desk", true)]
        );
        let d = p.details("Front_Desk").unwrap();
        assert_eq!((d.state, d.accepts), (PrinterState::Ready, true));
        assert_eq!(d.notes, ["media low", "toner empty"]);
        assert_eq!((d.two_sided, d.colour), (Some(true), Some(true)));
        assert_eq!((d.paper.as_str(), d.tray.as_str()), ("A4", "Auto"));
        let ids: Vec<_> = d.papers.iter().map(|p| p.id.as_str()).collect();
        assert_eq!(ids, ["Letter", "A4", "A4.Borderless", "w288h432", "4x6.FB"]);
        let a4 = &d.papers[1];
        assert_eq!(
            (a4.name.as_str(), a4.margins),
            ("A4 210 x 297 mm", Some([12.0, 14.0, 15.0, 12.0]))
        );
        assert_eq!(
            d.papers.iter().map(|p| p.borderless).collect::<Vec<_>>(),
            [false, false, true, false, true]
        );
        assert!(d.papers[0].margins.is_none(), "margins are never invented");
        assert_eq!([d.papers[4].width, d.papers[4].height], [288.0, 432.0]);
        assert_eq!(d.trays[2].name, "Large tray");
        assert_eq!(d.trays.len(), 3);
        // Without a readable description the sizes come from the names.
        let d = p.details("Cellar").unwrap();
        assert_eq!((d.papers.len(), d.papers[1].margins), (5, None));
        assert!((d.papers[1].height - 841.89).abs() < 0.01);
        assert!(p.details("Gone").is_err() && p.details("../Front_Desk").is_err());
    }
    #[test]
    fn a_stopped_printer_says_why() {
        let s = |t| state(t);
        let (a, notes) = s("printer P disabled since today -\n\tPaper jam\n\tAlerts: paused\n");
        assert_eq!((a, notes), (PrinterState::Stopped, vec!["Paper jam".to_owned()]));
        assert_eq!(
            s("printer P now printing P-3.  enabled since today\n").0,
            PrinterState::Printing
        );
        assert_eq!(s("").0, PrinterState::Unknown);
    }
    #[test]
    fn only_choices_of_the_printer_are_sent() {
        let (d, p) = stand_in("printer Front_Desk is idle.\n");
        let f = d.path().join("-odd name.pdf");
        std::fs::write(&f, b"%PDF-1.4").unwrap();
        let o = PrintOptions {
            paper: Some("A4".into()),
            tray: Some("Tray2".into()),
            grey: true,
            quality: PrintQuality::Draft,
            collate: Some(true),
            cancel: None,
        };
        p.send(&f, "Front_Desk", 3, Sides::ShortEdge, &o).unwrap();
        let sent = std::fs::read_to_string(d.path().join("sent.txt")).unwrap();
        for want in [
            "sides=two-sided-short-edge",
            "print-scaling=none",
            "PageSize=A4",
            "InputSlot=Tray2",
            "print-color-mode=monochrome",
            "print-quality=3",
            "collate=true",
        ] {
            assert!(sent.contains(&format!("-o\n{want}\n")), "{want} is missing: {sent}");
        }
        assert!(sent.starts_with("-d\nFront_Desk\n-n\n3\n-t\nDocument\n"));
        assert!(sent.ends_with(&format!("--\n{}\n", f.display())));
        std::fs::remove_file(d.path().join("sent.txt")).unwrap();
        for bad in [
            PrintOptions {
                paper: Some("A4 -o raw".into()),
                ..Default::default()
            },
            PrintOptions {
                tray: Some("Tray9".into()),
                ..Default::default()
            },
        ] {
            assert!(p.send(&f, "Front_Desk", 1, Sides::One, &bad).is_err());
        }
        assert!(p.send(&f, "Gone", 1, Sides::One, &PrintOptions::default()).is_err());
        assert!(p
            .send(&f, "Front_Desk", 0, Sides::One, &PrintOptions::default())
            .is_err());
        assert!(!d.path().join("sent.txt").exists(), "nothing went to a printer");
    }
    #[test]
    fn a_sent_document_keeps_its_request_and_state() {
        let (d, p) = stand_in("printer Front_Desk is idle.\n");
        let f = d.path().join("doc.pdf");
        std::fs::write(&f, b"%PDF-1.4").unwrap();
        std::fs::write(d.path().join("jobs.txt"), "Front_Desk-7 alice 1024 today\n").unwrap();
        let o = PrintOptions::default();
        let receipt = p.submit(&f, "Front_Desk", 1, Sides::One, &o).unwrap();
        assert_eq!(
            (
                receipt.job.as_str(),
                receipt.accepted,
                receipt.accepting,
                receipt.state.as_str()
            ),
            ("Front_Desk-7", true, true, "queued")
        );
        let details = p.details("Front_Desk").unwrap();
        assert_eq!(details.last.as_ref(), Some(&receipt));
        assert!(!details.needs_attention);
        assert_eq!(job_from_lp("request id is Front_Desk-9 (1 file(s))"), "Front_Desk-9");
        assert_eq!(job_from_lp("something else"), "");
        assert_eq!(
            job_state("Front_Desk-9 alice\n", "", "Front_Desk-9", PrinterState::Printing),
            "printing"
        );
        assert_eq!(
            job_state("", "Front_Desk-9 alice\n", "Front_Desk-9", PrinterState::Ready),
            "completed"
        );
        assert_eq!(job_state("", "", "Front_Desk-9", PrinterState::Ready), "unknown");
        assert_eq!(job_state("", "", "", PrinterState::Ready), "unknown");
    }
    #[test]
    fn a_sent_document_can_be_followed_and_cancelled() {
        let (d, p) = stand_in("printer Front_Desk is idle.\n");
        let f = d.path().join("doc.pdf");
        std::fs::write(&f, b"%PDF-1.4").unwrap();
        std::fs::write(d.path().join("active.txt"), "Front_Desk-7 alice 1024 today\n").unwrap();
        let o = PrintOptions::default();
        let sent = p.submit(&f, "Front_Desk", 1, Sides::One, &o).unwrap();
        assert_eq!(
            (sent.state.as_str(), sent.is_final(), sent.needs_confirmation()),
            ("queued", false, false)
        );
        // The job finishes in the queue; asking again notices without sending anything new.
        std::fs::write(d.path().join("active.txt"), "").unwrap();
        std::fs::write(d.path().join("completed.txt"), "Front_Desk-7 alice 1024 today\n").unwrap();
        let done = p.refresh_last("Front_Desk").unwrap();
        assert_eq!((done.state.as_str(), done.is_final()), ("completed", true));
        assert_eq!(p.details("Front_Desk").unwrap().last.unwrap().state, "completed");
        assert!(p.cancel_last("Front_Desk").is_err(), "a finished job is not cancelled");
        // A new job can be cancelled explicitly through the normal print path; the cancel
        // program receives only its name, and the last receipt then asks for a check.
        std::fs::write(d.path().join("active.txt"), "Front_Desk-7 alice 1024 today\n").unwrap();
        std::fs::remove_file(d.path().join("completed.txt")).unwrap();
        p.submit(&f, "Front_Desk", 1, Sides::One, &o).unwrap();
        let cancel = PrintOptions {
            cancel: Some(true),
            ..Default::default()
        };
        p.send(&f, "Front_Desk", 1, Sides::One, &cancel).unwrap();
        let cancelled = p.refresh_last("Front_Desk").unwrap();
        assert_eq!(
            (cancelled.state.as_str(), cancelled.needs_confirmation()),
            ("cancelled", true)
        );
        assert_eq!(
            std::fs::read_to_string(d.path().join("canceled.txt")).unwrap(),
            "Front_Desk-7\n"
        );
        assert!(p.details("Front_Desk").unwrap().needs_attention);
        assert_eq!(p.refresh_last("Front_Desk").unwrap().state, "cancelled");
        assert!(
            p.cancel_last("Front_Desk").is_err(),
            "a cancelled job is not cancelled again"
        );
        assert!(p.cancel_last("Gone").is_err());
        let (_d2, fresh) = stand_in("printer Front_Desk is idle.\n");
        assert!(fresh.refresh_last("Front_Desk").is_err());
        assert!(fresh.cancel_last("Front_Desk").is_err());
        // Held by the printer and final abort states are read from lpstat.
        assert_eq!(
            job_state("Front_Desk-9 alice held\n", "", "Front_Desk-9", PrinterState::Ready),
            "held"
        );
        assert_eq!(
            job_state(
                "",
                "Front_Desk-9 alice cancelled\n",
                "Front_Desk-9",
                PrinterState::Ready
            ),
            "cancelled"
        );
        assert_eq!(
            job_state("", "Front_Desk-9 alice aborted\n", "Front_Desk-9", PrinterState::Ready),
            "aborted"
        );
        let held = PrintReceipt {
            job: "Front_Desk-9".into(),
            accepted: true,
            accepting: true,
            state: "held".into(),
        };
        assert!(held.needs_confirmation());
    }
}
