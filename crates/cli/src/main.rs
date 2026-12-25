//! Command line access to the same operations as the application.
//!
//! Exit codes: 0 everything succeeded, 1 at least one file failed, 2 the request was not valid.
mod copy;
mod local;
mod mail;
use clap::{Args, Parser, Subcommand};
use ff_core::{
    protocol::{Answer, Ask, Input},
    ready::{self, Needs, Source},
    recipe::{validate_pattern, validate_steps, Conflict, Recipe},
    *,
};
use ff_export::{files::collect, is_one_of, names::forecast, publish, Identity, Outcome};
use ff_jobs::{Item, Program, Queue, Target, Viewer};
use serde_json::json;
use std::{
    io::{Read, Write},
    path::{Path, PathBuf},
    process::ExitCode,
    sync::mpsc,
};

#[derive(Parser)]
#[command(
    name = "quirehut-cli",
    version,
    about = "Work offline with documents, pictures, media, tables, files and developer tools."
)]
struct Cli {
    #[command(subcommand)]
    command: Cmd,
}

#[derive(Args)]
struct Common {
    /// Input files or folders
    #[arg(required = true)]
    files: Vec<PathBuf>,
    /// Also take files from folders inside the given folders
    #[arg(long)]
    recursive: bool,
    /// Pack all results into one ZIP file with this name in the results folder
    #[arg(long)]
    zip: Option<String>,
    /// Folder for the results
    #[arg(short, long)]
    out: PathBuf,
    /// Output name, such as "{stem}-small.{ext}". Parts: stem, ext, n, page, width, height, part
    #[arg(long)]
    name: Option<String>,
    /// When a file exists: number, skip, ask (report an error) or replace
    #[arg(long, default_value = "number")]
    conflict: String,
    /// auto, eco, balanced or performance
    #[arg(long, default_value = "balanced")]
    speed: String,
    /// Check everything and list the results without making them
    #[arg(long)]
    dry_run: bool,
    /// Print one JSON document instead of text
    #[arg(long)]
    json: bool,
    /// Ask for a password to open the inputs
    #[arg(long)]
    password: bool,
    /// Save resumable job state to this JSON file without secrets or document content
    #[arg(long)]
    state: Option<PathBuf>,
    /// Retry only failed or interrupted items from a previously saved state file
    #[arg(long)]
    retry_failed: Option<PathBuf>,
}
#[derive(Subcommand)]
enum Cmd {
    /// Inspect a local HAR file as JSON with secrets and bodies masked
    Har { file: PathBuf },
    /// Show facts about files
    Inspect {
        #[arg(required = true)]
        files: Vec<PathBuf>,
        #[arg(long)]
        json: bool,
    },
    /// Resize images; one dimension keeps the proportions
    Resize {
        #[arg(long)]
        width: Option<u32>,
        #[arg(long)]
        height: Option<u32>,
        #[arg(long)]
        longest: Option<u32>,
        /** fit, cover, pad or stretch */
        #[arg(long, default_value = "fit")]
        mode: String,
        #[command(flatten)]
        c: Common,
    },
    /// Compress images or PDFs, optionally below a size such as 200KB
    Compress {
        /// The largest size accepted, such as 200KB or 2MiB
        #[arg(long, conflicts_with = "under")]
        max: Option<String>,
        /// Like --max, but the file must be smaller than this
        #[arg(long)]
        under: Option<String>,
        #[arg(long)]
        lossless: bool,
        /// For PDFs: high, print, screen, email, scan or smallest
        #[arg(long, default_value = "screen")]
        profile: String,
        /// For PDFs: resolution of pictures; with a size, the lowest accepted
        #[arg(long)]
        dpi: Option<f32>,
        /// Quality of pictures from 1 to 100; with a size, the lowest accepted
        #[arg(long)]
        quality: Option<u8>,
        #[command(flatten)]
        c: Common,
    },
    /// Convert images to jpeg, png, webp, avif, tiff, bmp, gif or ico, or documents to pdf
    Convert {
        #[arg(long)]
        to: String,
        #[arg(long)]
        quality: Option<u8>,
        #[command(flatten)]
        c: Common,
    },
    /// Make PDFs and other documents from Markdown files
    Markdown {
        /// Pictures, lists of sources and a style file (.css) for the files; nothing else is read
        #[arg(long = "with", value_name = "FILE")]
        beside: Vec<PathBuf>,
        /// pdf, docx, html, html-files, markdown, svg, png or jpeg
        #[arg(long, default_value = "pdf")]
        to: String,
        /// readme, report, technical, academic or minimal; the other options change its settings
        #[arg(long, default_value = "readme")]
        template: String,
        /// a4, letter, legal, a3, a5 or width x height in millimetres
        #[arg(long, default_value = "a4")]
        paper: String,
        #[arg(long)]
        landscape: bool,
        /// In millimetres
        #[arg(long, default_value_t = 20.0)]
        margin: f32,
        /// Size of the text in points
        #[arg(long)]
        size: Option<f32>,
        /// Name of a font on this computer
        #[arg(long)]
        font: Option<String>,
        /// Put a table of contents first
        #[arg(long)]
        contents: bool,
        /// A first page with title, author and date from the front matter
        #[arg(long)]
        cover: bool,
        /// Left, middle and right part divided by |, with {page}, {pages}, {title}, {author}, {date}, {section}
        #[arg(long)]
        header: Option<String>,
        /// The same below the text
        #[arg(long)]
        footer: Option<String>,
        /// Colours of code: colour, contrast, grey or plain
        #[arg(long, value_name = "THEME")]
        code: Option<String>,
        /// What happens to tables that are too wide: auto, shrink, turn or divide
        #[arg(long, value_name = "WAY")]
        wide: Option<String>,
        /// Number the lines of code
        #[arg(long)]
        line_numbers: bool,
        /// Standard signs only: no notes, formulas, alerts, highlights or front matter
        #[arg(long)]
        plain: bool,
        #[command(flatten)]
        c: Common,
    },
    /// Join PDFs and images into one PDF
    Merge {
        #[command(flatten)]
        c: Common,
    },
    /// Password-protect PDFs; the password is asked for
    Protect {
        #[command(flatten)]
        c: Common,
    },
    /// Sign PDFs with a certificate file; its password is asked for
    Sign {
        /// PKCS #12 file (.p12 or .pfx)
        #[arg(long)]
        certificate: PathBuf,
        #[arg(long, default_value = "")]
        reason: String,
        #[command(flatten)]
        c: Common,
    },
    /// Recognise the text of scans: searchable PDFs, or text in another format
    Recognise {
        /// Model identifiers in order of importance, such as eng,ben; see the languages command
        #[arg(short, long, value_delimiter = ',', default_value = "eng")]
        languages: Vec<String>,
        /// pdf, text, hocr, tsv, json, markdown, html or docx
        #[arg(long, default_value = "pdf")]
        to: String,
        /// Which files to use: any, fast, accurate or own
        #[arg(long, default_value = "any")]
        profile: String,
        /// Take each page as it lies instead of finding out which way up it is
        #[arg(long)]
        as_it_is: bool,
        /// Find out which way up each page is, which is done anyway
        #[arg(long, hide = true, conflicts_with = "as_it_is")]
        detect: bool,
        /// Read pages again that already have recognised text
        #[arg(long)]
        again: bool,
        #[command(flatten)]
        c: Common,
    },
    /// List, add, check or remove recognition languages
    Languages {
        #[command(subcommand)]
        action: Option<LanguageCmd>,
        /// Only those with this in a name, tag or identifier
        #[arg(long)]
        search: Option<String>,
        /// Only those on this computer
        #[arg(long)]
        installed: bool,
        #[arg(long, global = true)]
        json: bool,
    },
    /// Translate the text of PDFs, text and Markdown files with models on this computer
    Translate {
        /// Language of the document, such as en, de or bn; see the components command
        #[arg(long)]
        from: String,
        #[arg(long)]
        to: String,
        /// text, markdown, bilingual (a web page) or bilingual-docx
        #[arg(long = "as", default_value = "markdown")]
        format: String,
        #[command(flatten)]
        c: Common,
    },
    /// Find the passages of PDFs that share the most with a question, with their pages.
    /// Always writes Markdown (.md); --name sets the base name and .md is appended if omitted.
    Ask {
        #[arg(long)]
        question: String,
        /// Most passages for each document
        #[arg(long, default_value_t = 5)]
        count: usize,
        #[command(flatten)]
        c: Common,
    },
    /// Enlarge pictures 2 or 4 times, or clean them at their own size, with a model that invents detail
    Enlarge {
        /// 1, 2 or 4
        #[arg(long, default_value_t = 2)]
        scale: u8,
        /// Keep more of the grain
        #[arg(long)]
        gentle: bool,
        #[command(flatten)]
        c: Common,
    },
    /// List, add, check or remove models for translation and pictures
    Components {
        #[command(subcommand)]
        action: Option<ComponentCmd>,
        /// Only those with this in the name or identifier
        #[arg(long)]
        search: Option<String>,
        /// Only those on this computer
        #[arg(long)]
        installed: bool,
        #[arg(long, global = true)]
        json: bool,
    },
    /// Copy files to another folder or drive and compare every copy with its original
    Copy(copy::CopyArgs),
    /// Run a recipe file
    Run {
        #[arg(long)]
        recipe: PathBuf,
        #[command(flatten)]
        c: Common,
    },
    /// Meet written requirements and check every result against them
    Prepare {
        /// JSON file with the requirements, or a preset exported from the application
        #[arg(long)]
        needs: PathBuf,
        #[command(flatten)]
        c: Common,
    },
    /// Run operations given as a JSON list; use - to read them from standard input
    Do {
        #[arg(long)]
        steps: String,
        #[arg(long)]
        combine: bool,
        #[command(flatten)]
        c: Common,
    },
    /// Compare two spreadsheets or datasets using exact or configured rules
    Data {
        /// Left dataset (CSV, TSV, XLSX)
        left: PathBuf,
        /// Right dataset (CSV, TSV, XLSX)
        right: PathBuf,
        /// JSON reconciliation profile or options file
        #[arg(long)]
        profile: Option<PathBuf>,
        /// Key column name(s), comma-separated (when no --profile is given)
        #[arg(long, value_delimiter = ',')]
        key: Vec<String>,
        /// Amount column name (when no --profile is given)
        #[arg(long)]
        amount: Option<String>,
        /// Date column names, including any date keys (without --profile)
        #[arg(long, value_delimiter = ',', conflicts_with = "profile")]
        date: Vec<String>,
        /// Date order in the left table. ISO dates always keep their meaning
        #[arg(long, value_parser = ["dmy", "mdy", "ymd", "auto"], ignore_case = true)]
        left_dates: Option<String>,
        /// Date order in the right table. ISO dates always keep their meaning
        #[arg(long, value_parser = ["dmy", "mdy", "ymd", "auto"], ignore_case = true)]
        right_dates: Option<String>,
        /// Column holding currency codes (without --profile)
        #[arg(long, conflicts_with = "profile")]
        currency_column: Option<String>,
        /// Explicit inclusive decimal amount tolerance (e.g. 0.01)
        #[arg(long)]
        tolerance: Option<String>,
        /// Default currency label (e.g. EUR)
        #[arg(long)]
        currency: Option<String>,
        /// Export multi-sheet exceptions workbook (.xlsx)
        #[arg(long)]
        xlsx: Option<PathBuf>,
        /// Export CSV exceptions file (.csv)
        #[arg(long)]
        csv: Option<PathBuf>,
        /// When an exported file exists: ask (report an error) or replace
        #[arg(long, default_value = "ask")]
        conflict: String,
        /// Print machine-readable JSON report to stdout
        #[arg(long)]
        json: bool,
    },
    /// Compare two text, JSON, XLSX, DOCX or PDF files (exit 0=equal, 1=different, 2=error)
    Compare {
        left: PathBuf,
        right: PathBuf,
        /// Optional comparison profile JSON (tolerances, ignored paths/areas)
        #[arg(long)]
        profile: Option<PathBuf>,
        /// Optional report output path (.json, .md, or .html)
        #[arg(long)]
        report: Option<PathBuf>,
        /// Ignore whitespace changes in text files
        #[arg(long)]
        ignore_whitespace: bool,
        /// Ignore CRLF vs LF differences in text files
        #[arg(long)]
        ignore_line_endings: bool,
        /// When a report file exists: ask (report an error) or replace
        #[arg(long, default_value = "ask")]
        conflict: String,
        /// Print machine-readable JSON report to stdout
        #[arg(long)]
        json: bool,
    },
    /// Batch rename files safely with preview, swap/cycle handling and undo manifests
    Rename {
        /// Files to rename (not required when using --undo)
        files: Vec<PathBuf>,
        /// JSON file containing rename rules
        #[arg(long)]
        rules: Option<PathBuf>,
        /// Apply the rename (default is preview only)
        #[arg(long)]
        apply: bool,
        /// Path to write the undo manifest when applying
        #[arg(long)]
        manifest: Option<PathBuf>,
        /// Undo a previous rename using its manifest JSON
        #[arg(long)]
        undo: Option<PathBuf>,
        /// When an undo manifest exists: ask (report an error) or replace
        #[arg(long, default_value = "ask")]
        conflict: String,
        /// Print machine-readable JSON to stdout
        #[arg(long)]
        json: bool,
    },
    /// Compare two folders by name, size and, when asked, content
    Folders {
        left: PathBuf,
        right: PathBuf,
        /// Hash files that share a size
        #[arg(long)]
        content: bool,
        #[arg(long)]
        json: bool,
    },
    /// Preview or apply a reviewed folder sync. Nothing is deleted unless both delete flags are set
    Sync {
        left: PathBuf,
        right: PathBuf,
        /// one-way or two-way
        #[arg(long, default_value = "one-way")]
        direction: String,
        /// Copy after the preview
        #[arg(long)]
        apply: bool,
        #[arg(long)]
        allow_deletes: bool,
        #[arg(long)]
        confirm_deletes: bool,
        /// Maximum number of deletions approved for this sync
        #[arg(long)]
        max_deletes: Option<usize>,
        #[arg(long)]
        json: bool,
    },
    /// List, extract or create a ZIP, TAR or TAR.GZ archive. 7z is reported as unsupported
    Archive {
        #[command(subcommand)]
        action: ArchiveCmd,
    },
    /// Build or receive an offline transfer manifest
    Manifest {
        #[command(subcommand)]
        action: ManifestCmd,
    },
    /// Inspect and manage the QuireHut Email Sandbox
    Mail(mail::MailArgs),
}

#[derive(Subcommand)]
enum ArchiveCmd {
    /// List entries. A password is asked for only when --password is set
    List {
        archive: PathBuf,
        #[arg(long)]
        password: bool,
        #[arg(long)]
        json: bool,
    },
    /// Extract into a folder
    Extract {
        archive: PathBuf,
        #[arg(short, long)]
        out: PathBuf,
        /// Entry names to extract. Omit to extract every safe entry
        selected: Vec<String>,
        #[arg(long)]
        password: bool,
        #[arg(long)]
        json: bool,
    },
    /// Pack files from one folder
    Create {
        #[arg(required = true)]
        files: Vec<PathBuf>,
        #[arg(short, long)]
        out: PathBuf,
        /// zip, tar or tar-gz
        #[arg(long, default_value = "zip")]
        format: String,
        /// When the archive exists: ask (report an error), number or replace
        #[arg(long, default_value = "ask")]
        conflict: String,
        #[arg(long)]
        password: bool,
        #[arg(long)]
        json: bool,
    },
}

#[derive(Subcommand)]
enum ManifestCmd {
    /// Write a manifest of files and their checksums
    Build {
        folder: PathBuf,
        #[arg(short, long)]
        out: Option<PathBuf>,
        #[arg(long)]
        json: bool,
    },
    /// Review or copy files named in a manifest
    Receive {
        manifest: PathBuf,
        source: PathBuf,
        destination: PathBuf,
        /// Where verified progress is stored so a second run skips finished files
        #[arg(long)]
        state: PathBuf,
        /// review, skip, keep-both or replace
        #[arg(long, default_value = "review")]
        policy: String,
        #[arg(long)]
        apply: bool,
        #[arg(long)]
        json: bool,
    },
}

#[derive(Subcommand)]
enum ComponentCmd {
    /// Add model files, or folders that hold them, such as one made by scripts/models.mjs
    Add {
        #[arg(required = true)]
        files: Vec<PathBuf>,
    },
    /// Remove a component that was added here
    Remove { id: String },
    /// Compare every component with its published digests and try it
    Check,
}

#[derive(Subcommand)]
enum LanguageCmd {
    /// Add .traineddata files, or folders that hold them
    Add {
        #[arg(required = true)]
        files: Vec<PathBuf>,
    },
    /// Remove a language that was added here
    Remove {
        id: String,
        /// fast, accurate, standard or own
        #[arg(long)]
        kind: String,
    },
    /// Compare every model with its published digest and try it
    Check,
}

fn parse<T: serde::de::DeserializeOwned>(v: &str, what: &str) -> Result<T> {
    serde_json::from_value(json!(v)).map_err(|_| FfError::invalid(format!("unknown {what}: {v}")))
}
fn bytes(s: &str, under: bool) -> Result<u64> {
    let i = s.find(|c: char| !(c.is_ascii_digit() || c == '.')).unwrap_or(s.len());
    let n: f64 = s[..i]
        .parse()
        .map_err(|_| FfError::invalid("write a size such as 200KB"))?;
    let unit = match s[i..].trim().to_ascii_uppercase().as_str() {
        "" | "B" => "B",
        "KB" | "K" => "KB",
        "MB" | "M" => "MB",
        "KIB" => "KiB",
        "MIB" => "MiB",
        "GB" | "G" => "GB",
        "GIB" => "GiB",
        _ => return Err(FfError::invalid("use B, KB, MB, GB, KiB, MiB or GiB")),
    };
    units::byte_limit(n, unit, under).ok_or_else(|| FfError::invalid("the size is out of range"))
}
fn is_pdf(p: &PathBuf) -> bool {
    std::fs::File::open(p).is_ok_and(|f| {
        let mut b = vec![];
        f.take(1024).read_to_end(&mut b).is_ok() && b.windows(5).any(|w| w == b"%PDF-")
    })
}
/// Enough to plan with: whether the file brings pages of its own.
fn source(p: &PathBuf) -> Source {
    Source {
        pages: is_pdf(p) as u32,
        ..Default::default()
    }
}
pub(crate) fn prompt_secret(prompt: &str) -> Result<Secret> {
    secret(prompt)
}
fn secret(prompt: &str) -> Result<Secret> {
    use std::io::IsTerminal;
    // A console can exist even when the caller supplied a closed or redirected stdin.
    if !std::io::stdin().is_terminal() {
        return Err(FfError::invalid("a password prompt needs a terminal"));
    }
    rpassword::prompt_password(prompt)
        .map(Secret)
        .map_err(|_| FfError::invalid("a password prompt needs a terminal"))
}

/// The commands need more room on the stack than the 1 MB that Windows gives to the first thread of a program.
fn main() -> ExitCode {
    match std::thread::Builder::new().stack_size(16 << 20).spawn(start) {
        // A panic has printed its message already. This is the code Rust ends with after one.
        Ok(work) => work.join().unwrap_or(ExitCode::from(101)),
        Err(e) => {
            eprintln!("Error: {e}");
            ExitCode::from(2)
        }
    }
}

fn start() -> ExitCode {
    match run(Cli::parse().command) {
        Ok(true) => ExitCode::SUCCESS,
        Ok(false) => ExitCode::from(1),
        Err(e) => {
            eprintln!("Error: {e}");
            ExitCode::from(2)
        }
    }
}

/// A private folder. The lock is held while it is in use, so folders left by an interrupted run can be told apart.
struct Scratch(PathBuf, #[allow(dead_code)] std::fs::File);
impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}
fn valid_id(id: &str) -> bool {
    id.len() == 32 && id.bytes().all(|b| b.is_ascii_hexdigit())
}

// A progress list may be edited outside this program. Only a separate receipt in the
// locked work folder can identify a temporary file as ours after an interruption.
fn remember_stage(work: &Path, staged: &Path) -> Result<()> {
    let identity = Identity::of(staged)?;
    let Some(key) = identity.file_key() else { return Ok(()) };
    let receipt = work.join(format!("stage-{}", ff_jobs::id()));
    let mut file = std::fs::File::create_new(receipt)?;
    serde_json::to_writer(&mut file, &(staged, key)).map_err(|_| FfError::invalid("cannot record a temporary copy"))?;
    file.sync_all()?;
    Ok(())
}

fn clear_stages(work: &Path) {
    let Ok(files) = std::fs::read_dir(work) else { return };
    for receipt in files.flatten() {
        if !receipt
            .file_name()
            .to_string_lossy()
            .strip_prefix("stage-")
            .is_some_and(valid_id)
            || !receipt.file_type().is_ok_and(|t| t.is_file())
        {
            continue;
        }
        let Ok(file) = std::fs::File::open(receipt.path()) else {
            continue;
        };
        let Ok((staged, key)) = serde_json::from_reader::<_, (PathBuf, (u64, u64))>(file.take(65536)) else {
            continue;
        };
        if staged
            .file_name()
            .and_then(|n| n.to_str())
            .and_then(|n| n.strip_prefix('.'))
            .and_then(|n| n.strip_suffix(".tmp"))
            .is_some_and(valid_id)
            && staged.symlink_metadata().is_ok_and(|m| m.is_file())
            && Identity::of(&staged).is_ok_and(|i| i.file_key() == Some(key))
        {
            let _ = std::fs::remove_file(staged);
        }
    }
}

fn scratch() -> Result<Scratch> {
    const NAME: &str = "quirehut-work-";
    let temp = std::env::temp_dir();
    let d = temp.join(format!("{NAME}{}", ff_jobs::id()));
    std::fs::create_dir(&d)?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(&d, std::fs::Permissions::from_mode(0o700))?;
    }
    for e in std::fs::read_dir(&temp)?.flatten() {
        let p = e.path();
        if !e.file_name().to_string_lossy().strip_prefix(NAME).is_some_and(valid_id)
            || !e.file_type().is_ok_and(|t| t.is_dir())
        {
            continue;
        }
        #[cfg(unix)]
        {
            use std::os::unix::fs::MetadataExt;
            let own = std::fs::metadata(&d)?.uid();
            if !e.metadata().is_ok_and(|m| m.uid() == own && m.mode() & 0o077 == 0) {
                continue;
            }
        }
        let Ok(lock) = std::fs::File::open(p.join("lock")) else {
            continue;
        };
        if lock.try_lock().is_ok() {
            clear_stages(&p);
            let _ = std::fs::remove_dir_all(p);
        }
    }
    // Locked before it gets its final name, so another run never sees it unlocked.
    let made = d.join("lock.new");
    let lock = std::fs::File::create(&made)?;
    lock.try_lock()
        .map_err(|_| FfError::invalid("the private folder could not be locked"))?;
    std::fs::rename(made, d.join("lock"))?;
    Ok(Scratch(d, lock))
}
fn worker() -> Result<Program> {
    Ok(Program {
        exe: std::env::current_exe()?.with_file_name(format!("quirehut-worker{}", std::env::consts::EXE_SUFFIX)),
        languages: shared("languages"),
        components: shared("components"),
    })
}
/// A folder the application keeps added models in, so both use the same ones.
fn shared(what: &str) -> Option<PathBuf> {
    let var = |k: &str| std::env::var_os(k).filter(|v| !v.is_empty()).map(PathBuf::from);
    let config = if cfg!(windows) {
        var("APPDATA")
    } else if cfg!(target_os = "macos") {
        var("HOME").map(|h| h.join("Library/Application Support"))
    } else {
        var("XDG_CONFIG_HOME").or_else(|| var("HOME").map(|h| h.join(".config")))
    };
    config.map(|c| c.join("studio.foliofern.desktop").join(what))
}

/// Puts the files of folders in the place of the folders, without earlier results.
fn expand_folders(c: &mut Common) -> Result<()> {
    let mut all = vec![];
    for f in std::mem::take(&mut c.files) {
        if f.is_dir() {
            all.extend(collect(&f, c.recursive, Some(&c.out))?);
        } else {
            all.push(f);
        }
    }
    if all.is_empty() {
        return Err(FfError::invalid("the folders hold no files that can be used"));
    }
    c.files = all;
    Ok(())
}

fn run(mut cmd: Cmd) -> Result<bool> {
    if let Cmd::Resize { c, .. }
    | Cmd::Compress { c, .. }
    | Cmd::Convert { c, .. }
    | Cmd::Markdown { c, .. }
    | Cmd::Merge { c }
    | Cmd::Protect { c }
    | Cmd::Sign { c, .. }
    | Cmd::Translate { c, .. }
    | Cmd::Ask { c, .. }
    | Cmd::Enlarge { c, .. }
    | Cmd::Run { c, .. }
    | Cmd::Prepare { c, .. }
    | Cmd::Do { c, .. } = &mut cmd
    {
        expand_folders(c)?;
    }
    let mut needs = None;
    let mut recipe_params = std::collections::BTreeMap::<String, serde_json::Value>::new();
    let encode = |format, quality, lossless, max_bytes| Operation::Encode {
        format,
        quality,
        lossless,
        max_bytes,
        min_quality: None,
        allow_resize: false,
        min_width: None,
        background: None,
        progressive: true,
        full_chroma: false,
    };
    let mut beside = vec![];
    let (c, steps, combine, pattern): (Common, Vec<Vec<Operation>>, bool, String) = match cmd {
        Cmd::Har { file } => {
            let s = scratch()?;
            let viewer = Viewer::new(worker()?, s.0.clone());
            let Answer::Tool(report) = viewer
                .ask(
                    None,
                    Ask::RunTool {
                        kind: "devtools.har".into(),
                        inputs: vec![canonical_input(&file)?],
                        params: json!({}),
                        out: None,
                    },
                )?
                .0
            else {
                return Err(FfError::WorkerCrashed);
            };
            writeln!(std::io::stdout().lock(), "{report}")?;
            return Ok(true);
        }
        Cmd::Inspect { files, json } => return inspect(files, json),
        Cmd::Copy(a) => return copy::copy(a),
        Cmd::Mail(a) => return mail::run(a),
        Cmd::Data {
            left,
            right,
            profile,
            key,
            amount,
            date,
            left_dates,
            right_dates,
            currency_column,
            tolerance,
            currency,
            xlsx,
            csv,
            conflict,
            json,
        } => {
            let conflict: Conflict = parse(&conflict, "conflict rule")?;
            return data_reconcile(ReconcileArgs {
                left,
                right,
                profile,
                keys: key,
                amount,
                date,
                left_dates,
                right_dates,
                currency_column,
                tolerance,
                currency,
                xlsx_out: xlsx,
                csv_out: csv,
                conflict,
                as_json: json,
            });
        }
        Cmd::Compare {
            left,
            right,
            profile,
            report,
            ignore_whitespace,
            ignore_line_endings,
            conflict,
            json,
        } => {
            let conflict: Conflict = parse(&conflict, "conflict rule")?;
            return compare_files(CompareArgs {
                left,
                right,
                profile_path: profile,
                report_path: report,
                ignore_whitespace,
                ignore_line_endings,
                conflict,
                as_json: json,
            });
        }
        Cmd::Rename {
            files,
            rules,
            apply,
            manifest,
            undo,
            conflict,
            json,
        } => {
            let conflict: Conflict = parse(&conflict, "conflict rule")?;
            return batch_rename(files, rules, apply, manifest, undo, conflict, json);
        }
        Cmd::Folders {
            left,
            right,
            content,
            json,
        } => return local::folders(left, right, content, json),
        Cmd::Sync {
            left,
            right,
            direction,
            apply,
            allow_deletes,
            confirm_deletes,
            max_deletes,
            json,
        } => {
            return local::sync_folders(
                left,
                right,
                &direction,
                apply,
                allow_deletes,
                (confirm_deletes, max_deletes),
                json,
            )
        }
        Cmd::Archive { action } => match action {
            ArchiveCmd::List {
                archive,
                password,
                json,
            } => return local::archive_list(archive, password, json),
            ArchiveCmd::Extract {
                archive,
                out,
                selected,
                password,
                json,
            } => return local::archive_extract(archive, out, selected, password, json),
            ArchiveCmd::Create {
                files,
                out,
                format,
                conflict,
                password,
                json,
            } => return local::archive_create(files, out, &format, password, &conflict, json),
        },
        Cmd::Manifest { action } => match action {
            ManifestCmd::Build { folder, out, json } => return local::manifest_build(folder, out, json),
            ManifestCmd::Receive {
                manifest,
                source,
                destination,
                state,
                policy,
                apply,
                json,
            } => return local::manifest_receive(manifest, source, destination, state, &policy, apply, json),
        },
        Cmd::Languages {
            action,
            search,
            installed,
            json,
        } => return languages(action, search.unwrap_or_default(), installed, json),
        Cmd::Components {
            action,
            search,
            installed,
            json,
        } => return components(action, search.unwrap_or_default(), installed, json),
        Cmd::Translate { from, to, format, c } => {
            let name = format!("{{stem}}-{to}.{{ext}}");
            let op = Operation::Translate {
                from,
                to,
                format: parse(&format, "format")?,
            };
            (c, vec![vec![op]], false, name)
        }
        Cmd::Ask { question, count, c } => {
            let op = Operation::FindPassages { question, count };
            (c, vec![vec![op]], false, "{stem}-passages.{ext}".into())
        }
        Cmd::Enlarge { scale, gentle, c } => {
            let op = Operation::Restore { scale, gentle };
            (c, vec![vec![op]], false, "{stem}-{width}x{height}.{ext}".into())
        }
        Cmd::Recognise {
            languages,
            to,
            profile,
            as_it_is,
            detect: _,
            again,
            c,
        } => {
            let detect = !as_it_is;
            if let Some(l) = languages.iter().find(|l| !languages::valid_id(l)) {
                return Err(FfError::invalid(format!("{l} is not a recognition language")));
            }
            let profile = parse(&profile, "profile")?;
            if to == "pdf" {
                let op = Operation::Ocr {
                    languages,
                    mode: if again { OcrMode::Replace } else { OcrMode::Missing },
                    profile,
                    detect,
                    pages: vec![],
                    reviewed: vec![],
                };
                (c, vec![vec![op]], false, "{stem}-searchable.{ext}".into())
            } else {
                let op = Operation::OcrData {
                    languages,
                    format: parse(&to, "format")?,
                    profile,
                    detect,
                };
                (c, vec![vec![op]], false, "{stem}.{ext}".into())
            }
        }
        Cmd::Resize {
            width,
            height,
            longest,
            mode,
            c,
        } => {
            let op = Operation::Resize {
                width,
                height,
                percent: None,
                longest,
                shortest: None,
                mode: parse(&mode, "mode")?,
                anchor: Anchor::Centre,
                focus: None,
                background: None,
                filter: Filter::Lanczos,
                never_upscale: false,
                auto_swap: false,
            };
            (c, vec![vec![op]], false, "{stem}-{width}x{height}.{ext}".into())
        }
        Cmd::Compress {
            max,
            under,
            lossless,
            profile,
            dpi,
            quality,
            c,
        } => {
            let max = match (&max, &under) {
                (Some(m), _) => Some(bytes(m, false)?),
                (_, Some(u)) => Some(bytes(u, true)?),
                _ => None,
            };
            let profile: Preset = if lossless {
                Preset::Lossless
            } else {
                parse(&profile, "profile")?
            };
            let per = c
                .files
                .iter()
                .map(|f| {
                    if is_pdf(f) {
                        vec![Operation::CompressPdf {
                            preset: profile,
                            max_bytes: max,
                            dpi,
                            quality,
                        }]
                    } else {
                        let format = match f
                            .extension()
                            .map(|e| e.to_string_lossy().to_ascii_lowercase())
                            .as_deref()
                        {
                            Some("png") => ImageFormat::Png,
                            Some("webp") => ImageFormat::Webp,
                            Some("avif") => ImageFormat::Avif,
                            _ => ImageFormat::Jpeg,
                        };
                        let mut e = encode(
                            format,
                            (max.is_none() && !lossless).then_some(quality.unwrap_or(80)),
                            lossless || format == ImageFormat::Png,
                            max,
                        );
                        if let (Operation::Encode { min_quality, .. }, Some(_)) = (&mut e, max) {
                            *min_quality = quality;
                        }
                        vec![e]
                    }
                })
                .collect();
            (c, per, false, "{stem}-compressed.{ext}".into())
        }
        Cmd::Convert { to, quality, c } => {
            let s = if to == "pdf" {
                None
            } else {
                Some(vec![encode(
                    parse(if to == "jpg" { "jpeg" } else { &to }, "format")?,
                    quality,
                    false,
                    None,
                )])
            };
            let per = c
                .files
                .iter()
                .map(|f| match &s {
                    Some(s) if is_pdf(f) => {
                        let Operation::Encode { format, .. } = s[0] else {
                            unreachable!()
                        };
                        vec![Operation::RenderPages {
                            pages: "all".into(),
                            dpi: 200.0,
                            format,
                            quality,
                        }]
                    }
                    Some(s) => s.clone(),
                    None => {
                        let e = f
                            .extension()
                            .map(|e| e.to_string_lossy().to_ascii_lowercase())
                            .unwrap_or_default();
                        if [
                            "jpg", "jpeg", "png", "webp", "tif", "tiff", "heic", "bmp", "gif", "avif", "svg",
                        ]
                        .contains(&e.as_str())
                        {
                            vec![Operation::Assemble {
                                items: vec![AssembleItem {
                                    input: 0,
                                    pages: "all".into(),
                                    rotate: 0,
                                }],
                                outline_per_source: false,
                                pad_to_even: false,
                                image_page: None,
                                image_margin: 0.0,
                                straighten: false,
                                look: Default::default(),
                            }]
                        } else {
                            vec![Operation::OfficeToPdf {
                                office: Default::default(),
                            }]
                        }
                    }
                })
                .collect();
            (c, per, false, "{stem}.{ext}".into())
        }
        Cmd::Markdown {
            beside: files,
            paper,
            landscape,
            margin,
            to,
            template,
            size,
            font,
            contents,
            cover,
            header,
            footer,
            code,
            wide,
            line_numbers,
            plain,
            c,
        } => {
            fn named<T: serde::de::DeserializeOwned>(what: &str, v: &str) -> Result<T> {
                serde_json::from_value(v.into()).map_err(|_| FfError::invalid(format!("unknown {what}: {v}")))
            }
            let ext = |f: &PathBuf| f.extension().map(|e| e.to_string_lossy().to_lowercase());
            let fits =
                |f: &&PathBuf| ext(f).is_none_or(|e| ["md", "markdown", "mdown", "mkd", "txt"].contains(&e.as_str()));
            if let Some(f) = c.files.iter().find(|f| !fits(f)) {
                let n = f.display();
                return Err(FfError::invalid(format!(
                    "{n} is no Markdown file; each other file needs its own --with"
                )));
            }
            let mut markdown = MarkdownOptions::template(named("template", &template)?);
            markdown.extended = !plain;
            markdown.contents |= contents;
            markdown.line_numbers |= line_numbers;
            markdown.size = size.unwrap_or(markdown.size);
            let d = &mut markdown.design;
            d.cover |= cover;
            d.font = font.unwrap_or_default();
            d.header = header.unwrap_or(std::mem::take(&mut d.header));
            d.footer = footer.unwrap_or(std::mem::take(&mut d.footer));
            if let Some(c) = code {
                d.code = named("colours", &c)?;
            }
            if let Some(w) = wide {
                d.wide = named("way for wide tables", &w)?;
            }
            let mm = |v: f32| v * 72.0 / 25.4;
            let (w, h) = match paper.to_ascii_lowercase().as_str() {
                "a4" => (595.28, 841.89),
                "letter" => (612.0, 792.0),
                "legal" => (612.0, 1008.0),
                "a3" => (841.89, 1190.55),
                "a5" => (419.53, 595.28),
                other => other
                    .split_once('x')
                    .and_then(|(w, h)| Some((mm(w.trim().parse().ok()?), mm(h.trim().parse().ok()?))))
                    .ok_or_else(|| FfError::invalid(format!("unknown paper size: {other}")))?,
            };
            let (width, height) = if landscape { (h, w) } else { (w, h) };
            let margin = mm(margin);
            let own: Vec<usize> = (1..=files.len()).collect();
            let picture = match to.as_str() {
                "png" => Some(ImageFormat::Png),
                "jpeg" | "jpg" => Some(ImageFormat::Jpeg),
                _ => None,
            };
            let steps = if to == "pdf" || picture.is_some() {
                let pdf = Operation::MarkupToPdf {
                    width,
                    height,
                    margin,
                    files: own,
                    markdown,
                };
                let pages = picture.map(|format| Operation::RenderPages {
                    pages: "all".into(),
                    dpi: 200.0,
                    format,
                    quality: None,
                });
                [pdf].into_iter().chain(pages).collect()
            } else {
                let format: MdFormat = named("format", &to)?;
                if !c.json {
                    // Known before anything is made, so it is said before.
                    for l in format.losses() {
                        eprintln!("note: {l}");
                    }
                }
                vec![Operation::PublishMarkdown {
                    format,
                    width,
                    height,
                    margin,
                    files: own,
                    markdown,
                }]
            };
            beside = files;
            (c, vec![steps], false, "{stem}.{ext}".into())
        }
        Cmd::Merge { c } => {
            let items = (0..c.files.len())
                .map(|input| AssembleItem {
                    input,
                    pages: "all".into(),
                    rotate: 0,
                })
                .collect();
            (
                c,
                vec![vec![Operation::Assemble {
                    items,
                    outline_per_source: true,
                    pad_to_even: false,
                    image_page: None,
                    image_margin: 0.0,
                    straighten: false,
                    look: Default::default(),
                }]],
                true,
                "{stem}-merged.{ext}".into(),
            )
        }
        Cmd::Protect { c } => {
            let user = secret("New password: ")?;
            if user.0.is_empty() || secret("Repeat password: ")? != user {
                return Err(FfError::invalid("the passwords are empty or do not match"));
            }
            (
                c,
                vec![vec![Operation::Protect {
                    user,
                    owner: Secret::default(),
                    allow: Permissions::default(),
                }]],
                false,
                "{stem}-protected.{ext}".into(),
            )
        }
        Cmd::Sign {
            certificate: file,
            reason,
            c,
        } => {
            beside.push(file);
            let password = if c.dry_run {
                Secret::default()
            } else {
                secret("Certificate password: ")?
            };
            let op = Operation::SignPdf {
                certificate: 1,
                password,
                reason,
                location: String::new(),
                page: None,
                area: None,
                field: None,
                certify: None,
            };
            (c, vec![vec![op]], false, "{stem}-signed.{ext}".into())
        }
        Cmd::Run { recipe, c } => {
            let r = Recipe::parse(&std::fs::read_to_string(recipe)?)?;
            let sources: Vec<_> = c.files.iter().map(source).collect();
            let p = r.plan(&sources)?;
            needs = r.needs;
            recipe_params = r.params;
            (c, vec![p.steps], p.combine, r.output.name)
        }
        Cmd::Prepare { needs: file, c } => {
            let text = std::fs::read_to_string(file)?;
            let (n, name) = match Recipe::parse(&text) {
                Ok(Recipe {
                    needs: Some(n), output, ..
                }) => (n, output.name),
                _ => (
                    serde_json::from_str::<Needs>(&text).map_err(|e| FfError::invalid(e.to_string()))?,
                    "{stem}.{ext}".into(),
                ),
            };
            let sources: Vec<_> = c.files.iter().map(source).collect();
            let p = n.agreed(&sources)?;
            for x in &p.clashes {
                eprintln!("note: {}", x.message);
            }
            needs = Some(n);
            (c, vec![p.steps], p.combine, name)
        }
        Cmd::Do { steps, combine, c } => {
            let s = if steps == "-" {
                let mut s = String::new();
                std::io::stdin().read_to_string(&mut s)?;
                s
            } else {
                steps
            };
            let ops: Vec<Operation> = serde_json::from_str(&s).map_err(|e| FfError::invalid(e.to_string()))?;
            if ops.iter().any(Operation::holds_secret) {
                return Err(FfError::invalid(
                    "use the protect or sign command, which asks for the password",
                ));
            }
            (c, vec![ops], combine, "{stem}.{ext}".into())
        }
    };
    let pattern = c.name.clone().unwrap_or(pattern);
    validate_pattern(&pattern)?;
    let (conflict, speed): (Conflict, Resource) = (parse(&c.conflict, "conflict rule")?, parse(&c.speed, "speed")?);
    for s in &steps {
        let k = s
            .first()
            .ok_or_else(|| FfError::invalid("there is nothing to do"))?
            .kinds()
            .0;
        validate_steps(k, s)?;
    }
    let password = if c.password {
        secret("Password: ")?
    } else {
        Secret::default()
    };
    let identify = |f: &PathBuf| -> Result<(Input, (PathBuf, Identity))> {
        let p = std::fs::canonicalize(f).map_err(|_| FfError::invalid(format!("{} cannot be read", f.display())))?;
        Ok((
            Input {
                name: p.file_name().unwrap_or_default().to_string_lossy().into_owned(),
                path: p.clone(),
                password: password.clone(),
            },
            (p.clone(), Identity::of(&p)?),
        ))
    };
    let own = c.files.iter().map(identify).collect::<Result<Vec<_>>>()?;
    let beside = beside.iter().map(identify).collect::<Result<Vec<_>>>()?;
    let all_guards: Vec<(PathBuf, Identity)> = own.iter().chain(&beside).map(|(_, g)| g.clone()).collect();
    let keep = c.state.as_ref().or(c.retry_failed.as_ref());
    let mut previous_completed = std::collections::HashSet::new();
    let mut previous_state = None;
    if let Some(path) = keep {
        if let Ok(identity) = Identity::of(path) {
            if own
                .iter()
                .chain(&beside)
                .any(|(_, (input, id))| path == input || identity.same_file(id))
            {
                return Err(FfError::invalid("choose a separate file for the job state"));
            }
            if c.retry_failed.as_ref() != Some(path) {
                return Err(FfError::invalid("choose a new state file or use --retry-failed"));
            }
            previous_state = Some(identity);
        }
    }
    if !c.dry_run {
        std::fs::create_dir_all(&c.out)?;
    }
    let out = if c.dry_run {
        c.out.clone()
    } else {
        std::fs::canonicalize(&c.out)?
    };
    if let Some(state_path) = &c.retry_failed {
        let saved = read_state(state_path)?;
        let items = saved["items"]
            .as_array()
            .ok_or_else(|| FfError::invalid("missing items in job state"))?;
        let inputs: std::collections::HashSet<_> = own.iter().map(|(input, _)| input.path.clone()).collect();
        for item in items {
            if item["state"] == "completed" {
                if let Some(p) = item["path"].as_str().map(PathBuf::from).filter(|p| inputs.contains(p)) {
                    previous_completed.insert(p);
                }
            }
        }
        if saved["state"] == "running" {
            let journal = saved["journal"].as_str().filter(|id| valid_id(id));
            previous_completed.extend(finished_in(&done_list(state_path, journal), &out, &inputs)?);
        }
    }
    let make = |v: Vec<(Input, (PathBuf, Identity))>, s: &Vec<Operation>| {
        let (inputs, guards): (Vec<_>, Vec<_>) = v.into_iter().unzip();
        Item {
            name: inputs[0].name.clone(),
            inputs,
            guards,
            steps: s.clone(),
            pattern: pattern.clone(),
            target: if c.zip.is_some() {
                Target::Draft
            } else {
                Target::Folder(out.clone(), conflict)
            },
            private: vec![],
            number: None,
        }
    };
    let items: Vec<Item> = if combine {
        let made = own
            .first()
            .is_some_and(|(input, _)| previous_completed.contains(&input.path));
        if made {
            vec![]
        } else {
            vec![make(own, &steps[0])]
        }
    } else {
        own.into_iter()
            .enumerate()
            .filter(|(_, (inp, _))| !previous_completed.contains(&inp.path))
            .map(|(i, f)| {
                let inputs = std::iter::once(f).chain(beside.iter().cloned()).collect();
                make(inputs, steps.get(i).unwrap_or(&steps[0]))
            })
            .collect()
    };
    if c.dry_run {
        let mut plan = vec![];
        for (n, i) in items.iter().enumerate() {
            let e = forecast(&i.pattern, &i.name, n + 1, &i.steps, None)?;
            let taken = e.exact && c.zip.is_none() && out.join(&e.name).exists();
            plan.push(json!({"input": i.inputs.iter().map(|x| &x.name).collect::<Vec<_>>(), "steps": i.steps.iter().map(Operation::name).collect::<Vec<_>>(), "name": e.name, "exact": e.exact, "several": e.several, "exists": taken}));
        }
        if c.json {
            println!(
                "{}",
                json!({"version": 1, "dryRun": true, "params": recipe_params, "items": plan})
            );
        } else {
            for p in plan {
                println!("{p}");
            }
        }
        return Ok(true);
    }
    if items.is_empty() {
        if c.json {
            println!(
                "{}",
                json!({"version": 1, "state": "completed", "params": recipe_params, "summary": {"total": 0, "completed": 0, "failed": 0}, "items": []})
            );
        }
        return Ok(true);
    }
    for (idx, item) in items.iter().enumerate() {
        if let Target::Folder(folder, Conflict::Replace) = &item.target {
            let expected = forecast(&item.pattern, &item.name, idx + 1, &item.steps, None)?;
            if expected.exact {
                let destination = folder.join(&expected.name);
                if item.guards.iter().any(|(path, id)| {
                    path == &destination
                        || Identity::of(&destination)
                            .ok()
                            .is_some_and(|current| id.same_file(&current))
                }) {
                    return Err(FfError::invalid("choose another name so the original file is kept"));
                }
            }
        }
    }
    let item_paths: Vec<String> = items
        .iter()
        .map(|i| {
            i.inputs
                .first()
                .map_or_else(String::new, |x| x.path.to_string_lossy().into_owned())
        })
        .collect();
    // Write initial interrupted/queued state before running so a crash can resume failed/pending items.
    let s = scratch()?;
    let journal = ff_jobs::id();
    let done = keep
        .filter(|_| c.zip.is_none())
        .map(|p| Journal::new(done_list(p, Some(&journal))))
        .transpose()?;
    if let Some(state_path) = keep {
        let queued = items.iter().zip(&item_paths).map(|(i, path)| {
            json!({
                "input": i.name,
                "path": path,
                "state": "queued",
                "errorCode": serde_json::Value::Null,
                "warnings": []
            })
        });
        let initial = json!({
            "version": 1,
            "state": "running",
            "journal":journal,
            "params": recipe_params,
            "items": previous_completed.iter().map(|p| finished_before(p)).chain(queued).collect::<Vec<_>>()
        });
        previous_state = Some(save_state(state_path, &initial, &s.0, previous_state.as_ref())?);
    }
    let (tx, rx) = mpsc::channel();
    let q = Queue::new(
        worker()?,
        s.0.clone(),
        Box::new(move |e| {
            let _ = tx.send(e);
        }),
    );
    q.set_limit(speed);
    if let Some(list) = done.clone() {
        let paths = item_paths.clone();
        let work = s.0.clone();
        q.on_placing(move |i, staged, name, sha| {
            if let Err(e) = remember_stage(&work, staged) {
                eprintln!("note: temporary copy could not be recorded: {e}");
            }
            let line = json!({"placing": paths.get(i), "staged": staged, "name": name, "sha": sha});
            if let Err(x) = note_line(&list, &line) {
                eprintln!("note: progress could not be saved: {x}");
            }
        });
    }
    let job = q.submit(items)?;
    for e in rx {
        if let (Some(list), Some(path), JobState::Completed) = (&done, item_paths.get(e.index), e.item.state) {
            if let Err(x) = note_line(list, &serde_json::Value::from(path.as_str())) {
                eprintln!("note: progress could not be saved: {x}");
            }
        }
        if !c.json && e.item.state.finished() {
            match &e.item.error {
                Some(x) => eprintln!("{}: {x}", e.item.name),
                None => {
                    for o in &e.item.outputs {
                        println!("{} -> {} ({} bytes)", e.item.name, o.name, o.facts.bytes);
                        for w in &o.facts.warnings {
                            eprintln!("  note: {} {}", w.code, w.detail);
                        }
                    }
                }
            }
        }
        if e.state.finished() && q.snapshot(&job)?.items.iter().all(|i| i.state.finished()) {
            break;
        }
    }
    let r = q.snapshot(&job)?;
    let made = || r.items.iter().flat_map(|i| &i.outputs);
    let mut verdicts = std::collections::HashMap::new();
    if let Some(n) = &needs {
        let v = Viewer::new(worker()?, s.0.clone());
        for o in made() {
            let Some(f) = q.output(&o.handle) else { continue };
            let input = Input {
                path: f.path,
                name: f.name,
                password: Secret::default(),
            };
            let ask = Ask::Verify {
                input,
                needs: n.clone(),
                quality: o.facts.quality,
            };
            if let (Answer::Verdicts(list), _) = v.ask(None, ask)? {
                if !c.json {
                    for x in &list {
                        println!("  {}: {:?}, wanted {}, found {}", x.check, x.state, x.wanted, x.found);
                    }
                }
                verdicts.insert(o.handle.clone(), list);
            }
        }
    }
    let met = verdicts.values().flatten().all(|v| v.state != ready::Standing::Failed);
    if let Some(name) = c.zip.as_ref().filter(|_| made().next().is_some()) {
        let parts: Vec<_> = made()
            .filter_map(|o| q.output(&o.handle))
            .map(|o| (o.path, o.name))
            .collect();
        let tmp = s.0.join("results.zip");
        ff_export::pack::pack(&parts, &tmp)?;
        let name = ff_export::sanitise(name.trim_end_matches(".zip")) + ".zip";
        if conflict == Conflict::Replace && is_one_of(&out.join(&name), &all_guards) {
            let _ = std::fs::remove_file(&tmp);
            return Err(FfError::invalid("choose another name so the original file is kept"));
        }
        if let Outcome::Saved(p) = publish(&tmp, &out, &name, conflict, &all_guards)? {
            if !c.json {
                println!("{}", p.file_name().unwrap_or_default().to_string_lossy());
            }
        }
    }
    let completed_count = r.items.iter().filter(|i| i.state == JobState::Completed).count();
    let failed_count = r.items.len() - completed_count;
    let json_items: Vec<serde_json::Value> = r
        .items
        .iter()
        .enumerate()
        .map(|(idx, i)| {
            let item_warnings: Vec<&Warning> = i.outputs.iter().flat_map(|o| &o.facts.warnings).collect();
            json!({
                "input": i.name,
                "path": item_paths.get(idx).cloned().unwrap_or_default(),
                "state": i.state,
                "error": i.error,
                "errorCode": i.error.as_ref().map(FfError::code),
                "warnings": item_warnings,
                "outputs": i.outputs.iter().map(|o| json!({
                    "name": o.name,
                    "facts": o.facts,
                    "checks": verdicts.get(&o.handle)
                })).collect::<Vec<_>>()
            })
        })
        .collect();
    if let Some(state_path) = c.state.as_ref().or(c.retry_failed.as_ref()) {
        // Persist resumable state without credentials or raw document content.
        let mut state_items: Vec<serde_json::Value> = previous_completed.iter().map(|p| finished_before(p)).collect();
        for (idx, i) in r.items.iter().enumerate() {
            let item_warnings: Vec<&Warning> = i.outputs.iter().flat_map(|o| &o.facts.warnings).collect();
            state_items.push(json!({
                "input": i.name,
                "path": item_paths.get(idx).cloned().unwrap_or_default(),
                "state": i.state,
                "errorCode": i.error.as_ref().map(FfError::code),
                "warnings": item_warnings
            }));
        }
        let saved = json!({
            "version": 1,
            "state": r.state,
            "params": recipe_params,
            "items": state_items
        });
        save_state(state_path, &saved, &s.0, previous_state.as_ref())?;
        if let Some(log) = done {
            log.remove_own();
        }
    }
    if c.json {
        println!(
            "{}",
            json!({
                "version": 1,
                "state": r.state,
                "params": recipe_params,
                "summary": {
                    "total": r.items.len(),
                    "completed": completed_count,
                    "failed": failed_count
                },
                "items": json_items
            })
        );
    }
    q.close();
    Ok(r.state == JobState::Completed && met)
}

/// Where finished files are listed one by one, so that a run cut off midway does not make them again.
fn done_list(state: &Path, id: Option<&str>) -> PathBuf {
    let mut name = state.as_os_str().to_owned();
    name.push(".done");
    if let Some(id) = id {
        name.push(".");
        name.push(id);
    }
    PathBuf::from(name)
}

#[derive(Clone)]
struct Journal {
    path: PathBuf,
    file: std::sync::Arc<std::sync::Mutex<std::fs::File>>,
}
impl Journal {
    fn new(path: PathBuf) -> Result<Self> {
        if let Some(dir) = path.parent() {
            std::fs::create_dir_all(dir)?;
        }
        let file = std::fs::File::create_new(&path)?;
        Ok(Self {
            path,
            file: std::sync::Arc::new(std::sync::Mutex::new(file)),
        })
    }
    fn remove_own(&self) {
        let Ok(file) = self.file.lock() else { return };
        if Identity::of_file(&file).is_ok_and(|id| id.file_key().is_some() && id.check(&self.path).is_ok()) {
            let _ = std::fs::remove_file(&self.path);
        }
    }
}
fn note_line(list: &Journal, value: &serde_json::Value) -> std::io::Result<()> {
    let mut file = list
        .file
        .lock()
        .map_err(|_| std::io::Error::other("job state is busy"))?;
    writeln!(file, "{value}")?;
    file.sync_data()
}

fn read_state(path: &Path) -> Result<serde_json::Value> {
    if !path
        .symlink_metadata()
        .is_ok_and(|m| m.is_file() && m.len() <= 64 << 20)
    {
        return Err(FfError::invalid("choose a readable job state file up to 64 MiB"));
    }
    let saved: serde_json::Value =
        serde_json::from_reader(std::io::BufReader::new(std::fs::File::open(path)?.take(64 << 20)))
            .map_err(|e| FfError::invalid(format!("state file: {e}")))?;
    if saved["version"] != 1 || !saved["state"].is_string() {
        return Err(FfError::invalid("unsupported job state"));
    }
    Ok(saved)
}

// Read only. Neither paths nor names in a progress list give permission to change files.
fn finished_in(
    list: &Path,
    out: &Path,
    inputs: &std::collections::HashSet<PathBuf>,
) -> Result<std::collections::HashSet<PathBuf>> {
    use std::io::BufRead;
    let mut done = std::collections::HashSet::new();
    match list.symlink_metadata() {
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(done),
        Ok(m) if m.is_file() && m.len() <= 64 << 20 => {}
        _ => return Err(FfError::invalid("the progress list cannot be read safely")),
    }
    let mut begun = vec![];
    for line in std::io::BufReader::new(std::fs::File::open(list)?.take(64 << 20)).lines() {
        match serde_json::from_str::<serde_json::Value>(&line?) {
            Ok(serde_json::Value::String(p)) if inputs.contains(Path::new(&p)) => {
                done.insert(PathBuf::from(p));
            }
            Ok(v) if v.is_object() => begun.push(v),
            _ => {}
        }
    }
    for v in begun {
        let text = |key: &str| v.get(key).and_then(|x| x.as_str());
        let (Some(input), Some(staged), Some(name), Some(sha)) =
            (text("placing"), text("staged"), text("name"), text("sha"))
        else {
            continue;
        };
        let input = Path::new(input);
        let staged = Path::new(staged);
        if inputs.contains(input)
            && !done.contains(input)
            && staged.parent().and_then(|p| p.canonicalize().ok()).as_deref() == Some(out)
            && staged
                .symlink_metadata()
                .is_err_and(|e| e.kind() == std::io::ErrorKind::NotFound)
            && Path::new(name).file_name() == Some(std::ffi::OsStr::new(name))
            && sha.len() == 64
            && sha.bytes().all(|b| b.is_ascii_hexdigit())
            && ff_export::find_saved(out, name, sha).is_some()
        {
            done.insert(input.to_owned());
        }
    }
    Ok(done)
}

fn finished_before(input: &Path) -> serde_json::Value {
    json!({
        "input": input.file_name().unwrap_or_default().to_string_lossy(),
        "path": input.to_string_lossy(),
        "state": "completed",
        "errorCode": serde_json::Value::Null,
        "warnings": []
    })
}

/// Replaces the state file in one step, so that a run cut off while saving leaves the earlier one.
fn save_state(path: &Path, state: &serde_json::Value, scratch: &Path, previous: Option<&Identity>) -> Result<Identity> {
    let dir = path
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or_else(|| Path::new("."));
    let name = path
        .file_name()
        .and_then(|n| n.to_str())
        .ok_or_else(|| FfError::invalid("choose a state file name"))?;
    std::fs::create_dir_all(dir)?;
    let temp = scratch.join(ff_jobs::id());
    let file = std::fs::File::create_new(&temp)?;
    let mut buffer = std::io::BufWriter::new(file);
    serde_json::to_writer(&mut buffer, state).map_err(|_| FfError::invalid("could not write job state"))?;
    buffer.flush()?;
    drop(buffer);
    let guards = previous.map(|id| (path.to_path_buf(), id.clone()));
    let policy = if previous.is_some() {
        Conflict::Replace
    } else {
        Conflict::Ask
    };
    publish(&temp, dir, name, policy, guards.as_slice())?;
    Identity::of(path)
}

fn components(action: Option<ComponentCmd>, search: String, only: bool, as_json: bool) -> Result<bool> {
    let s = scratch()?;
    let v = Viewer::new(worker()?, s.0.clone());
    let put = |x: serde_json::Value| println!("{}", serde_json::to_string_pretty(&x).unwrap_or_default());
    let ask = |a| match v.ask(None, a)?.0 {
        Answer::Components(c) => Ok(c),
        _ => Err(FfError::WorkerCrashed),
    };
    match action {
        None => {
            let mut c = ask(Ask::Components)?;
            let search = search.to_lowercase();
            let has = |id: &str| c.installed.iter().any(|i| i.id == id);
            let keep: Vec<_> = c
                .known
                .iter()
                .filter(|k| (!only || has(&k.id)) && format!("{} {}", k.id, k.name).to_lowercase().contains(&search))
                .cloned()
                .collect();
            c.known = keep;
            c.installed.retain(|i| c.known.iter().any(|k| k.id == i.id));
            if as_json {
                put(json!({"version": 1, "components": c}));
                return Ok(true);
            }
            for k in &c.known {
                let state = match c.installed.iter().find(|i| i.id == k.id) {
                    None => "not installed",
                    Some(i) if i.problem.is_empty() => "installed",
                    Some(i) => &i.problem,
                };
                let size: u64 = k.files.iter().map(|f| f.bytes).sum();
                println!(
                    "{:16} {:36} {:5} MB  {:13} {state}",
                    k.id,
                    k.name,
                    size.div_ceil(1_000_000),
                    k.licence
                );
            }
            Ok(true)
        }
        Some(ComponentCmd::Add { files }) => {
            let paths = files
                .iter()
                .map(|f| {
                    std::fs::canonicalize(f).map_err(|_| FfError::invalid(format!("{} cannot be read", f.display())))
                })
                .collect::<Result<Vec<_>>>()?;
            let Answer::Added(a) = v.ask(None, Ask::AddComponents { paths })?.0 else {
                return Err(FfError::WorkerCrashed);
            };
            let good = a.iter().all(|x| x.error.is_none());
            if as_json {
                put(json!({ "files": a }));
            } else {
                for x in a {
                    match (&x.error, &x.id) {
                        (None, Some(id)) => println!("{} -> {id}", x.file),
                        (e, _) => eprintln!("{}: {}", x.file, e.as_ref().map_or_else(String::new, |e| e.to_string())),
                    }
                }
            }
            Ok(good)
        }
        Some(ComponentCmd::Remove { id }) => {
            v.ask(None, Ask::RemoveComponent { id })?;
            Ok(true)
        }
        Some(ComponentCmd::Check) => {
            let c = ask(Ask::CheckComponents)?;
            if as_json {
                put(json!({ "installed": c.installed }));
            } else {
                for i in &c.installed {
                    println!(
                        "{:16} {}",
                        i.id,
                        if i.problem.is_empty() { "works" } else { &i.problem }
                    );
                }
            }
            Ok(c.installed.iter().all(|i| i.problem.is_empty()))
        }
    }
}

/// Writes one line to a writer, returning `Ok(false)` when a downstream pipe closes.
fn write_line_to(out: &mut impl Write, line: &str) -> std::io::Result<bool> {
    match writeln!(out, "{line}") {
        Ok(()) => Ok(true),
        Err(e) if e.kind() == std::io::ErrorKind::BrokenPipe => Ok(false),
        Err(e) => Err(e),
    }
}

fn write_stdout_line(line: &str) -> std::io::Result<bool> {
    write_line_to(&mut std::io::stdout().lock(), line)
}

fn languages(action: Option<LanguageCmd>, search: String, only: bool, as_json: bool) -> Result<bool> {
    let s = scratch()?;
    let v = Viewer::new(worker()?, s.0.clone());
    let put = |x: serde_json::Value| write_stdout_line(&serde_json::to_string_pretty(&x).unwrap_or_default());
    match action {
        None => {
            let Answer::Languages(mut l) = v.ask(None, Ask::Languages)?.0 else {
                return Err(FfError::WorkerCrashed);
            };
            let here = |id: &str| l.installed.iter().filter(|i| i.id == id).collect::<Vec<_>>();
            let keep: Vec<_> = l
                .models
                .iter()
                .filter(|m| languages::matches(m, &search) && (!only || !here(&m.id).is_empty()))
                .cloned()
                .collect();
            if as_json {
                l.installed.retain(|i| keep.iter().any(|m| m.id == i.id));
                l.models = keep;
                put(
                    json!({"version": 1, "sources": languages::SOURCES.map(|s| json!({"tier": s.0, "project": s.1, "revision": s.2})), "languages": l}),
                )?;
            } else {
                for m in keep {
                    let on: Vec<_> = here(&m.id)
                        .iter()
                        .map(|i| {
                            let bad = if i.problem.is_empty() { "" } else { " (damaged)" };
                            format!("{}{bad}", i.tier.folder())
                        })
                        .collect();
                    let on = if on.is_empty() {
                        "not installed".into()
                    } else {
                        on.join(", ")
                    };
                    if !write_stdout_line(&format!("{:28} {:36} {:24} {on}", m.id, m.name, m.script))? {
                        return Ok(true);
                    }
                }
            }
            Ok(true)
        }
        Some(LanguageCmd::Add { files }) => {
            let paths = files
                .iter()
                .map(|f| {
                    std::fs::canonicalize(f).map_err(|_| FfError::invalid(format!("{} cannot be read", f.display())))
                })
                .collect::<Result<Vec<_>>>()?;
            let Answer::Added(a) = v.ask(None, Ask::AddModels { paths })?.0 else {
                return Err(FfError::WorkerCrashed);
            };
            let good = a.iter().all(|x| x.error.is_none());
            if as_json {
                put(json!({ "files": a }))?;
            } else {
                for x in a {
                    match (&x.error, &x.id, x.tier) {
                        (None, Some(id), Some(t)) => {
                            if !write_stdout_line(&format!(
                                "{} -> {} ({}, {})",
                                x.file,
                                id,
                                languages::name(id),
                                t.folder()
                            ))? {
                                return Ok(good);
                            }
                        }
                        (e, ..) => eprintln!("{}: {}", x.file, e.as_ref().map_or_else(String::new, |e| e.to_string())),
                    }
                }
            }
            Ok(good)
        }
        Some(LanguageCmd::Remove { id, kind }) => {
            let tier = parse(&kind, "kind")?;
            v.ask(None, Ask::RemoveModel { id, tier })?;
            Ok(true)
        }
        Some(LanguageCmd::Check) => {
            let Answer::Models(m) = v.ask(None, Ask::CheckModels)?.0 else {
                return Err(FfError::WorkerCrashed);
            };
            let good = m.iter().all(|i| i.problem.is_empty());
            if as_json {
                put(json!({ "installed": m }))?;
            } else {
                for i in m {
                    let r = if i.problem.is_empty() { "works" } else { &i.problem };
                    if !write_stdout_line(&format!("{:28} {:10} {r}", i.id, i.tier.folder()))? {
                        return Ok(good);
                    }
                }
            }
            Ok(good)
        }
    }
}

fn inspect(files: Vec<PathBuf>, as_json: bool) -> Result<bool> {
    let s = scratch()?;
    let v = Viewer::new(worker()?, s.0.clone());
    let (mut all, mut good) = (vec![], true);
    for f in files {
        let name = f.file_name().unwrap_or_default().to_string_lossy().into_owned();
        let r = std::fs::canonicalize(&f).map_err(FfError::from).and_then(|p| {
            v.ask(
                None,
                Ask::Inspect {
                    input: Input {
                        path: p,
                        name: name.clone(),
                        password: Default::default(),
                    },
                },
            )
        });
        all.push(match r {
            Ok((Answer::Info { info, .. }, _)) => json!({"name": name, "info": info}),
            Ok(_) => json!({"name": name}),
            Err(e) => {
                good = false;
                json!({"name": name, "error": e})
            }
        });
    }
    if as_json {
        println!("{}", json!({"files": all}));
    } else {
        for a in all {
            println!("{}", serde_json::to_string_pretty(&a).unwrap_or_default());
        }
    }
    Ok(good)
}

fn canonical_input(f: &PathBuf) -> Result<Input> {
    let p = std::fs::canonicalize(f).map_err(|_| FfError::invalid(format!("{} cannot be read", f.display())))?;
    Ok(Input {
        name: p.file_name().unwrap_or_default().to_string_lossy().into_owned(),
        path: p,
        password: Secret::default(),
    })
}

fn lexically_clean(path: &Path) -> PathBuf {
    let mut out = PathBuf::new();
    for c in path.components() {
        match c {
            std::path::Component::CurDir => {}
            std::path::Component::ParentDir => {
                if !out.pop() {
                    out.push(c.as_os_str());
                }
            }
            other => out.push(other.as_os_str()),
        }
    }
    out
}

/// Resolves a path that may not exist yet by canonicalising its nearest existing ancestor
/// and re-attaching the remaining normalised components.
pub(crate) fn resolve_path(path: &Path) -> PathBuf {
    let abs = if path.is_absolute() {
        path.to_path_buf()
    } else {
        std::env::current_dir()
            .map(|cwd| cwd.join(path))
            .unwrap_or_else(|_| path.to_path_buf())
    };
    if let Ok(canon) = std::fs::canonicalize(&abs) {
        return canon;
    }
    let clean = lexically_clean(&abs);
    let mut tail = Vec::new();
    let mut cur = clean.as_path();
    loop {
        if let Ok(canon) = std::fs::canonicalize(cur) {
            let mut out = canon;
            for part in tail.into_iter().rev() {
                out.push(part);
            }
            return out;
        }
        match cur.file_name() {
            Some(name) => {
                tail.push(name.to_os_string());
                match cur.parent() {
                    Some(parent) if parent != cur => cur = parent,
                    _ => break,
                }
            }
            None => break,
        }
    }
    clean
}

pub(crate) fn fold_component(name: &std::ffi::OsStr) -> String {
    let text = name.to_string_lossy();
    let mut out = String::with_capacity(text.len());
    for c in text.chars() {
        match c {
            'ß' | 'ẞ' => out.push_str("ss"),
            'ς' => out.push('σ'),
            'İ' => out.push('i'),
            'ſ' => out.push('s'),
            'ﬀ' => out.push_str("ff"),
            'ﬁ' => out.push_str("fi"),
            'ﬂ' => out.push_str("fl"),
            'ﬃ' => out.push_str("ffi"),
            'ﬄ' => out.push_str("ffl"),
            'ﬅ' | 'ﬆ' => out.push_str("st"),
            'µ' => out.push('μ'),
            _ => out.extend(c.to_lowercase()),
        }
    }
    out
}

pub(crate) fn paths_alias(a: &Path, b: &Path) -> bool {
    if a == b {
        return true;
    }
    if let (Ok(ia), Ok(ib)) = (Identity::of(a), Identity::of(b)) {
        if ia.same_file(&ib) {
            return true;
        }
    }
    let ra = resolve_path(a);
    let rb = resolve_path(b);
    if ra == rb {
        return true;
    }
    let ca: Vec<String> = ra.components().map(|c| fold_component(c.as_os_str())).collect();
    let cb: Vec<String> = rb.components().map(|c| fold_component(c.as_os_str())).collect();
    ca == cb
}

pub(crate) fn path_inside_dir(path: &Path, dir: &Path) -> bool {
    let resolved_path = resolve_path(path);
    let Ok(canon_dir) = std::fs::canonicalize(dir) else {
        return false;
    };
    if resolved_path.starts_with(&canon_dir) {
        return true;
    }
    let pc: Vec<String> = resolved_path
        .components()
        .map(|c| fold_component(c.as_os_str()))
        .collect();
    let dc: Vec<String> = canon_dir.components().map(|c| fold_component(c.as_os_str())).collect();
    pc.len() >= dc.len() && pc[..dc.len()] == dc[..]
}

fn refuse_output_alias(dest: &Path, inputs: &[PathBuf]) -> Result<()> {
    for input in inputs {
        if paths_alias(dest, input) {
            return Err(FfError::invalid(
                "choose another output name so the input files are kept",
            ));
        }
    }
    Ok(())
}

fn stage_publish(tmp: &Path, dest: &Path, conflict: Conflict) -> Result<()> {
    let dir = dest
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or_else(|| std::path::Path::new("."));
    std::fs::create_dir_all(dir)?;
    let name = dest
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .ok_or_else(|| FfError::invalid("invalid output path"))?;
    match publish(tmp, dir, &name, conflict, &[])? {
        Outcome::Saved(_) => Ok(()),
        Outcome::Skipped => Err(FfError::DestinationExists),
    }
}

struct ReconcileArgs {
    left: PathBuf,
    right: PathBuf,
    profile: Option<PathBuf>,
    keys: Vec<String>,
    amount: Option<String>,
    date: Vec<String>,
    left_dates: Option<String>,
    right_dates: Option<String>,
    currency_column: Option<String>,
    tolerance: Option<String>,
    currency: Option<String>,
    xlsx_out: Option<PathBuf>,
    csv_out: Option<PathBuf>,
    conflict: Conflict,
    as_json: bool,
}

fn data_reconcile(args: ReconcileArgs) -> Result<bool> {
    let ReconcileArgs {
        left,
        right,
        profile,
        keys,
        amount,
        date,
        left_dates,
        right_dates,
        currency_column,
        tolerance,
        currency,
        xlsx_out,
        csv_out,
        conflict,
        as_json,
    } = args;
    let s = scratch()?;
    let v = Viewer::new(worker()?, s.0.clone());
    let left_in = canonical_input(&left)?;
    let right_in = canonical_input(&right)?;
    let mut inputs = vec![left_in.path.clone(), right_in.path.clone()];
    if let Some(p) = &profile {
        inputs.push(p.clone());
    }
    for dest in [&xlsx_out, &csv_out].into_iter().flatten() {
        refuse_output_alias(dest, &inputs)?;
    }
    let mut options: ReconcileOptions = if let Some(p) = profile {
        let raw =
            std::fs::read_to_string(&p).map_err(|_| FfError::invalid(format!("{} cannot be read", p.display())))?;
        let val: serde_json::Value =
            serde_json::from_str(&raw).map_err(|e| FfError::invalid(format!("profile JSON: {e}")))?;
        let inner = val.get("options").cloned().unwrap_or(val);
        serde_json::from_value(inner).map_err(|e| FfError::invalid(format!("reconcile profile: {e}")))?
    } else {
        if keys.is_empty() {
            return Err(FfError::invalid("provide --profile or at least one --key column"));
        }
        let mut mappings: Vec<ColumnMapping> = Vec::new();
        for name in keys.iter().chain(&date).chain(&amount).chain(&currency_column) {
            if mappings.iter().any(|m| m.left == *name) {
                continue;
            }
            let is_date = date.contains(name);
            let is_amount = amount.as_ref() == Some(name);
            let is_currency = currency_column.as_ref() == Some(name);
            if [is_date, is_amount, is_currency].into_iter().filter(|v| *v).count() > 1 {
                return Err(FfError::invalid("use separate date, amount and currency columns"));
            }
            mappings.push(ColumnMapping {
                left: name.clone(),
                right: name.clone(),
                is_key: keys.contains(name),
                is_amount,
                is_date,
                is_currency,
                is_phone: false,
            });
        }
        ReconcileOptions {
            version: 1,
            mappings,
            ..Default::default()
        }
    };
    if let Some(tol) = tolerance {
        options.amount_tolerance = Some(tol);
    }
    if let Some(cur) = currency {
        options.default_currency = Some(cur);
    }
    if (left_dates.is_some() || right_dates.is_some()) && !options.mappings.iter().any(|m| m.is_date) {
        return Err(FfError::invalid(
            "name the date column with --date or mark it as a date in the profile",
        ));
    }
    let Answer::Tool(report_val) = v
        .ask(
            None,
            Ask::RunTool {
                kind: "data.reconcile".into(),
                inputs: vec![left_in, right_in],
                params: json!({
                    "options": options,
                    "leftOptions": {"dateConvention": left_dates},
                    "rightOptions": {"dateConvention": right_dates},
                }),
                out: None,
            },
        )?
        .0
    else {
        return Err(FfError::WorkerCrashed);
    };
    for (dest, fmt) in [(xlsx_out, "xlsx"), (csv_out, "csv")] {
        if let Some(path) = dest {
            let tmp = s.0.join(format!("export.{fmt}"));
            let _ = v.ask(
                None,
                Ask::RunTool {
                    kind: "data.export".into(),
                    inputs: vec![],
                    params: json!({ "format": fmt, "report": report_val }),
                    out: Some(tmp.clone()),
                },
            )?;
            stage_publish(&tmp, &path, conflict)?;
        }
    }
    for warning in report_val["warnings"].as_array().into_iter().flatten() {
        if let Some(detail) = warning["detail"].as_str() {
            // Column names and cell values can contain control characters.
            let line: String = detail.chars().map(|c| if c.is_control() { ' ' } else { c }).collect();
            eprintln!("Warning: {line}");
            if warning["code"] == "unreadable_dates" {
                eprintln!("Set --left-dates and --right-dates to dmy, mdy or ymd.");
            }
        }
    }
    let summary = &report_val["summary"];
    let clean = summary["changed"].as_u64() == Some(0)
        && summary["leftOnly"].as_u64() == Some(0)
        && summary["rightOnly"].as_u64() == Some(0)
        && summary["ambiguousGroups"].as_u64() == Some(0)
        && summary["invalidLeftRows"].as_u64() == Some(0)
        && summary["invalidRightRows"].as_u64() == Some(0);
    if as_json {
        println!("{}", serde_json::to_string(&report_val).unwrap_or_default());
    } else {
        println!(
            "matched={} changed={} leftOnly={} rightOnly={} ambiguous={} invalid={}",
            summary["matched"],
            summary["changed"],
            summary["leftOnly"],
            summary["rightOnly"],
            summary["ambiguousGroups"],
            summary["invalidLeftRows"].as_u64().unwrap_or(0) + summary["invalidRightRows"].as_u64().unwrap_or(0),
        );
    }
    Ok(clean)
}

struct CompareArgs {
    left: PathBuf,
    right: PathBuf,
    profile_path: Option<PathBuf>,
    report_path: Option<PathBuf>,
    ignore_whitespace: bool,
    ignore_line_endings: bool,
    conflict: Conflict,
    as_json: bool,
}

fn compare_files(args: CompareArgs) -> Result<bool> {
    let CompareArgs {
        left,
        right,
        profile_path,
        report_path,
        ignore_whitespace,
        ignore_line_endings,
        conflict,
        as_json,
    } = args;
    let s = scratch()?;
    let v = Viewer::new(worker()?, s.0.clone());
    let left_in = canonical_input(&left)?;
    let right_in = canonical_input(&right)?;
    if let Some(dest) = &report_path {
        let mut inputs = vec![left_in.path.clone(), right_in.path.clone()];
        if let Some(profile) = &profile_path {
            inputs.push(profile.clone());
        }
        refuse_output_alias(dest, &inputs)?;
    }
    let profile_val: Option<serde_json::Value> = match profile_path {
        Some(p) => {
            let raw =
                std::fs::read_to_string(&p).map_err(|_| FfError::invalid(format!("{} cannot be read", p.display())))?;
            Some(serde_json::from_str(&raw).map_err(|e| FfError::invalid(format!("compare profile: {e}")))?)
        }
        None => None,
    };
    if is_pdf(&left_in.path) && is_pdf(&right_in.path) {
        let mut opts = CompareOptions::default();
        if let Some(pv) = &profile_val {
            if let Some(co) = pv.get("pdfOptions").or_else(|| pv.get("options")) {
                if let Ok(parsed) = serde_json::from_value::<CompareOptions>(co.clone()) {
                    opts = parsed;
                }
            }
        }
        let Answer::Differences(diffs) = v
            .ask(
                None,
                Ask::Compare {
                    left: left_in,
                    right: right_in,
                    options: opts,
                },
            )?
            .0
        else {
            return Err(FfError::WorkerCrashed);
        };
        let equal = diffs.iter().all(|d| {
            d.left.is_some()
                && d.right.is_some()
                && d.regions.is_empty()
                && d.added.is_empty()
                && d.removed.is_empty()
                && d.changes.is_empty()
                && d.graphics.is_empty()
        });
        let out_val = json!({
            "version": 1,
            "kind": "pdf",
            "equal": equal,
            "pages": diffs
        });
        if let Some(rp) = report_path {
            let tmp = s.0.join("pdf-compare.json");
            std::fs::write(&tmp, serde_json::to_vec_pretty(&out_val).unwrap_or_default())?;
            stage_publish(&tmp, &rp, conflict)?;
        }
        if as_json {
            println!("{}", serde_json::to_string(&out_val).unwrap_or_default());
        } else {
            println!("{}", if equal { "equal" } else { "different" });
        }
        return Ok(equal);
    }

    let report_fmt = report_path
        .as_ref()
        .and_then(|p| p.extension().map(|e| e.to_string_lossy().to_ascii_lowercase()));
    let tmp_report = report_path.as_ref().map(|_| s.0.join("compare-report"));
    let Answer::Tool(val) = v
        .ask(
            None,
            Ask::RunTool {
                kind: "compare.files".into(),
                inputs: vec![left_in, right_in],
                params: json!({
                    "options": {
                        "ignoreWhitespace": ignore_whitespace,
                        "ignoreLineEndings": ignore_line_endings
                    },
                    "profile": profile_val,
                    "reportFormat": report_fmt
                }),
                out: tmp_report.clone(),
            },
        )?
        .0
    else {
        return Err(FfError::WorkerCrashed);
    };
    if let (Some(tmp), Some(dest)) = (tmp_report, report_path) {
        stage_publish(&tmp, &dest, conflict)?;
    }
    let equal = val.get("equal").and_then(|v| v.as_bool()).unwrap_or(false);
    if as_json {
        println!("{}", serde_json::to_string(&val).unwrap_or_default());
    } else {
        println!(
            "{} (added={}, removed={}, changed={})",
            if equal { "equal" } else { "different" },
            val["added"],
            val["removed"],
            val["changed"]
        );
    }
    Ok(equal)
}

fn batch_rename(
    files: Vec<PathBuf>,
    rules_path: Option<PathBuf>,
    apply: bool,
    manifest_out: Option<PathBuf>,
    undo_path: Option<PathBuf>,
    conflict: Conflict,
    as_json: bool,
) -> Result<bool> {
    if let Some(mp) = undo_path {
        if ff_export::rename::is_record(&mp) {
            let done = ff_export::rename::restore(&mp)?;
            if as_json {
                println!("{}", json!({"version": 1, "undone": done.restored, "left": done.left}));
            } else {
                println!("Restored {} files", done.restored);
                for line in &done.left {
                    println!("{line}");
                }
            }
            return Ok(done.left.is_empty());
        }
        let raw =
            std::fs::read_to_string(&mp).map_err(|_| FfError::invalid(format!("{} cannot be read", mp.display())))?;
        let manifest: RenameUndoManifest =
            serde_json::from_str(&raw).map_err(|e| FfError::invalid(format!("undo manifest: {e}")))?;
        let restored = ff_export::rename::undo(&manifest)?;
        if as_json {
            println!("{}", json!({"version": 1, "undone": restored}));
        } else {
            println!("Restored {restored} files");
        }
        return Ok(true);
    }
    let rp = rules_path.ok_or_else(|| FfError::invalid("provide --rules or --undo"))?;
    let raw = std::fs::read_to_string(&rp).map_err(|_| FfError::invalid(format!("{} cannot be read", rp.display())))?;
    let rules: Vec<RenameRule> =
        serde_json::from_str(&raw).map_err(|e| FfError::invalid(format!("rename rules: {e}")))?;
    if !apply {
        let items = ff_export::rename::preview(&files, &rules)?;
        let ok = items.iter().all(|i| i.error.is_none());
        if as_json {
            println!("{}", json!({"version": 1, "preview": true, "items": items}));
        } else {
            for i in &items {
                println!(
                    "{} -> {}{}",
                    i.original_name,
                    i.proposed_name,
                    i.error
                        .as_deref()
                        .map_or_else(String::new, |e| format!(" [ERROR: {e}]"))
                );
            }
        }
        return Ok(ok);
    }
    if let Some(dest) = &manifest_out {
        let mut protected = files.clone();
        protected.push(rp.clone());
        let planned = ff_export::rename::preview(&files, &rules)?;
        for (src, item) in files.iter().zip(&planned) {
            let parent = src
                .parent()
                .filter(|p| !p.as_os_str().is_empty())
                .unwrap_or_else(|| Path::new("."));
            protected.push(parent.join(&item.proposed_name));
        }
        refuse_output_alias(dest, &protected)?;
        if dest.symlink_metadata().is_ok() && conflict != Conflict::Replace {
            return Err(FfError::DestinationExists);
        }
    }
    let manifest = ff_export::rename::apply(&files, &rules)?;
    if let Some(dest) = manifest_out {
        let s = scratch()?;
        let tmp = s.0.join("rename-undo.json");
        std::fs::write(&tmp, serde_json::to_vec_pretty(&manifest).unwrap_or_default())?;
        stage_publish(&tmp, &dest, conflict)?;
    }
    if as_json {
        println!("{}", serde_json::to_string(&manifest).unwrap_or_default());
    } else {
        println!("Renamed {} files (batch {})", manifest.entries.len(), manifest.batch_id);
    }
    Ok(true)
}

#[cfg(test)]
mod tests {
    use super::*;

    struct BrokenPipeWriter;

    impl Write for BrokenPipeWriter {
        fn write(&mut self, _buf: &[u8]) -> std::io::Result<usize> {
            Err(std::io::Error::new(std::io::ErrorKind::BrokenPipe, "pipe closed"))
        }

        fn flush(&mut self) -> std::io::Result<()> {
            Ok(())
        }
    }

    #[test]
    fn write_line_to_stops_quietly_on_broken_pipe() {
        let mut w = BrokenPipeWriter;
        assert!(!write_line_to(&mut w, "eng  English  Latin  installed").unwrap());
    }
}
