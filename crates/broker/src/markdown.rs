//! Markdown documents that are being written: their files, what was changed since, and the pictures beside them.
//!
//! The worker reads and changes the text. What is kept here is enough to open it again as it was: a private copy
//! of the bytes and the steps since. The interface gets names and addresses as they stand in the document, never
//! a path, and pictures only from places a person allowed.
use crate::{
    command::{Event, Reply},
    history::Visit,
    recovery::Draft,
    store::{missing, to_json, Allowed, Broker, FileRef},
};
use ff_core::{
    protocol::{Answer, Ask, Input},
    recipe::Conflict,
    *,
};
use ff_export::{names, publish, Identity};
use serde::{Deserialize, Serialize};
use std::{
    fs,
    hash::{Hash, Hasher},
    path::{Component, Path, PathBuf},
    sync::{Arc, Mutex, MutexGuard, Weak},
    time::Duration,
};
use ts_rs::TS;

/// Text in the list of steps. Beyond this the present text becomes the new beginning.
const LOG: usize = 24 << 20;
const PAPERS: usize = 200;
/// Longest source of one drawing. Larger data belongs into a file beside the document.
const DRAWN: usize = 2 << 20;
const EVERY: Duration = Duration::from_secs(2);
/// Files that a folder list shows, and folders that are looked through for them.
const LISTED: usize = 5000;
pub const KINDS: [&str; 5] = ["md", "markdown", "mdown", "mkd", "txt"];
const PICTURES: [&str; 11] = [
    "png", "jpg", "jpeg", "gif", "webp", "bmp", "tif", "tiff", "avif", "heic", "ico",
];

#[derive(Debug, Clone, Deserialize, TS)]
#[serde(
    tag = "act",
    rename_all = "camelCase",
    rename_all_fields = "camelCase",
    deny_unknown_fields
)]
#[ts(export, optional_fields)]
pub enum MarkdownAsk {
    Open {
        handle: String,
    },
    /// A document without a file.
    New {
        name: String,
        text: String,
    },
    Wish {
        session: String,
        wish: MdWish,
    },
    /// Confirms what was read when the encoding is a guess.
    Agree {
        session: String,
        utf8: bool,
    },
    /// Writes to the file it came from. Without `over` it stops when that was changed outside.
    Save {
        session: String,
        #[serde(default)]
        over: bool,
    },
    /// Writes to an exact file grant. A copy leaves the document with its own file.
    SaveAs {
        session: String,
        grant: String,
        #[serde(default)]
        copy: bool,
    },
    /// Addresses that would have to change for a document in the folder of a file grant.
    Moved {
        session: String,
        grant: String,
    },
    /// Compares with the file as it is now.
    Outside {
        session: String,
    },
    /// Takes the file as it is now as the state to continue from, after its changes were taken over or refused.
    Seen {
        session: String,
    },
    Reload {
        session: String,
    },
    /// Goes on with a file that was renamed in its folder.
    Follow {
        session: String,
    },
    Close {
        session: String,
    },
    /// Asks for a folder whose pictures may be shown. Tells whether one was chosen.
    AllowFolder {
        session: String,
    },
    /// What is known about files the document speaks of.
    Files {
        session: String,
        addresses: Vec<String>,
    },
    Picture {
        session: String,
        address: String,
        max: u32,
    },
    Formula {
        formula: MdFormula,
    },
    /// Draws a fence. Files it names are used when their place was allowed.
    Drawing {
        session: String,
        fence: MdFence,
        /// Fences that are still in the document, once that is known.
        #[serde(default)]
        keep: Option<Vec<u32>>,
    },
    /// Writes one drawing to an exact file grant. Nothing is written when its source has a mistake.
    SaveDrawing {
        session: String,
        fence: MdFence,
        kind: MdDrawingKind,
        grant: String,
    },
    /// Working examples of drawings.
    Templates,
    /// Asks for a file and gives its address as the document would write it.
    Choose {
        session: String,
        #[serde(default)]
        picture: bool,
    },
    /// Another Markdown file this one links to. Nothing unless its place was allowed.
    Beside {
        session: String,
        address: String,
    },
    /// Copies an opened picture into a folder `assets` beside the document. Gives its address.
    Keep {
        session: String,
        handle: String,
        name: String,
    },
    /// The present state and the allowed files it uses, as inputs for a job.
    Print {
        session: String,
    },
    /// Makes the present state into a PDF or another document that waits to be looked at and saved. The first
    /// step names the format; files it refers to are the ones the document may use, then `extras`.
    Stage {
        session: String,
        steps: Vec<Operation>,
        /// Further files, such as a style file.
        #[serde(default)]
        #[ts(as = "Option<_>")]
        extras: Vec<JobInput>,
        #[serde(default)]
        #[ts(as = "Option<_>")]
        resource: Resource,
    },
    /// Whether a staged result still belongs to the present text, files, fonts and settings.
    IsStaged {
        session: String,
        job: String,
    },
    /// Saves exactly the staged results. Refused when anything they were made from has changed since.
    SaveStage {
        session: String,
        job: String,
        grant: String,
        conflict: Conflict,
    },
    /// The formats with what each of them loses, and the settings every template starts with.
    Publishing,
    /// Markdown files in a chosen folder.
    Folder {
        grant: String,
    },
}
#[derive(Debug, Clone, Serialize, TS)]
#[ts(export)]
pub struct MarkdownOpened {
    pub session: String,
    pub name: String,
    /// Name of the folder that holds the file. Nothing for a document without one.
    pub folder: Option<String>,
    /// Everything is in its file.
    pub saved: bool,
    pub frame: MdFrame,
    pub text: String,
}
#[derive(Debug, Clone, Serialize, TS)]
#[ts(export)]
pub struct MarkdownReply {
    pub answer: MdAnswer,
    pub saved: bool,
}
#[derive(Debug, Clone, Serialize, TS)]
#[serde(tag = "state", rename_all = "camelCase")]
#[ts(export)]
pub enum MarkdownSaved {
    Saved {
        name: String,
        folder: String,
    },
    /// The file was changed by another program. Nothing was written.
    Conflict,
    /// There is no file yet, or it is gone.
    Place,
}
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub enum MarkdownFile {
    Ready,
    /// It lies outside of what a person allowed, so nothing is told about it.
    Ask,
    Missing,
    Remote,
}
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub enum MarkdownChange {
    Changed,
    Gone,
    /// It has another name in the same folder now.
    Renamed,
}
#[derive(Debug, Clone, Serialize, TS)]
#[ts(export)]
pub struct MarkdownDrawing {
    /// Nothing when this version doesn't draw the language.
    pub drawing: Option<MdDrawing>,
    /// Files its source names that could not be used, and why.
    pub lacks: Vec<(String, MarkdownFile)>,
}
#[derive(Debug, Clone, Serialize, TS)]
#[ts(export)]
pub struct MarkdownPrint {
    pub input: JobInput,
    pub extras: Vec<JobInput>,
}

/// A file with the name it has in the document.
pub(crate) type Named = (PathBuf, String);
/// One open document.
pub(crate) struct Paper {
    name: String,
    path: Option<PathBuf>,
    /// The file as it was read or written last, and a mark of its bytes.
    known: Option<(Identity, u64)>,
    /// A change outside that was reported already.
    told: Option<Option<Identity>>,
    /// A mark of the changed file that was compared, so that only what a person looked at is given up.
    compared: Option<u64>,
    /// Private copies: the bytes the steps begin with, and those of the file as last read or written.
    base: PathBuf,
    last: PathBuf,
    agreed: Option<bool>,
    log: Vec<MdStep>,
    weight: usize,
    /// Names of the states that undo leads through, for telling whether the present one is in the file.
    done: Vec<u64>,
    undone: Vec<u64>,
    next: u64,
    saved: u64,
    /// The draft on disk holds the steps up to now.
    kept: bool,
    folders: Vec<PathBuf>,
    files: Vec<PathBuf>,
}
impl Paper {
    fn state(&self) -> u64 {
        self.done.last().copied().unwrap_or(0)
    }
    fn is_saved(&self) -> bool {
        self.state() == self.saved
    }
    pub(crate) fn print_name(&self) -> String {
        format!("{}.md", names::stem(&self.name))
    }
    fn dir(&self) -> Option<&Path> {
        self.path.as_deref().and_then(Path::parent)
    }
    /// Notes a step that was made. Letters that follow each other become one entry.
    fn note(&mut self, s: &MdStep) {
        match s {
            MdStep::Change { change, joined, .. } => {
                self.next += 1;
                if *joined && self.undone.is_empty() {
                    self.done.pop();
                }
                self.done.push(self.next);
                self.undone.clear();
                self.weight += change.edits.iter().map(|e| e.text.len() + 32).sum::<usize>();
                if *joined && self.log.last_mut().is_some_and(|l| typed_on(l, change)) {
                    return;
                }
            }
            MdStep::Undo => self.undone.extend(self.done.pop()),
            MdStep::Redo => self.done.extend(self.undone.pop()),
        }
        self.log.push(s.clone());
    }
}
/// Adds letters to the end of what was typed before.
fn typed_on(last: &mut MdStep, change: &MdChange) -> bool {
    let MdStep::Change { change: old, .. } = last else {
        return false;
    };
    let ([a], [b]) = (&mut old.edits[..], &change.edits[..]) else {
        return false;
    };
    let end = a.range.start as usize + a.text.len();
    let fits = b.range.is_empty() && b.range.start as usize == end;
    if fits {
        a.text += &b.text;
        old.selection = change.selection;
    }
    fits
}

pub(crate) type Papers = Mutex<std::collections::HashMap<String, Arc<Mutex<Paper>>>>;
fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}
fn mark(b: &[u8]) -> u64 {
    let mut h = std::hash::DefaultHasher::new();
    b.hash(&mut h);
    h.finish()
}
fn named(p: Option<&Path>) -> String {
    p.and_then(Path::file_name)
        .map_or_else(String::new, |n| n.to_string_lossy().into_owned())
}
/// Reads a file that stayed the same while it was read.
fn read(p: &Path) -> Result<(Identity, Vec<u8>)> {
    let i = Identity::of(p)?;
    if i.len > 32 << 20 {
        return Err(FfError::invalid("documents up to 32 MB can be written here"));
    }
    let b = fs::read(p)?;
    i.check(p)?;
    Ok((i, b))
}
/// `%20` and the like as letters.
fn unquoted(a: &str) -> String {
    let b = a.as_bytes();
    let (mut out, mut i) = (Vec::with_capacity(b.len()), 0);
    while i < b.len() {
        let code = (b[i] == b'%')
            .then(|| a.get(i + 1..i + 3).and_then(|h| u8::from_str_radix(h, 16).ok()))
            .flatten();
        out.push(code.unwrap_or(b[i]));
        i += if code.is_some() { 3 } else { 1 };
    }
    String::from_utf8(out).unwrap_or_else(|_| a.to_owned())
}
fn quoted(name: &str) -> String {
    name.chars()
        .map(|c| match c {
            '%' => "%25".into(),
            '#' => "%23".into(),
            '?' => "%3F".into(),
            c if c.is_control() => format!("%{:02X}", c as u32),
            c => c.to_string(),
        })
        .collect()
}
/// The way from a folder to a file as an address, when there is one.
fn way(from: &Path, to: &Path) -> Option<String> {
    let (a, b): (Vec<_>, Vec<_>) = (from.components().collect(), to.components().collect());
    let same = a.iter().zip(&b).take_while(|(x, y)| x == y).count();
    if same == 0 {
        return None;
    }
    let mut parts = vec!["..".to_owned(); a.len() - same];
    parts.extend(b[same..].iter().map(|c| quoted(&c.as_os_str().to_string_lossy())));
    Some(parts.join("/"))
}
/// Where an address leads, without looking whether anything is there.
fn target(dir: &Path, address: &str) -> Option<PathBuf> {
    let a = address.split(['#', '?']).next().unwrap_or("");
    let a = unquoted(a);
    let p = Path::new(&a);
    let plain = |c: Component| matches!(c, Component::Normal(_) | Component::CurDir | Component::ParentDir);
    (!a.is_empty() && !a.contains('\0') && p.components().all(plain)).then(|| dir.join(p))
}
fn remote(address: &str) -> bool {
    address.starts_with("//")
        || address
            .split_once(':')
            .is_some_and(|(s, _)| s.len() > 1 && !s.contains(['/', '.']))
}

impl Broker {
    fn paper(&self, s: &str) -> Result<Arc<Mutex<Paper>>> {
        lock(&self.papers).get(s).cloned().ok_or_else(|| missing("document"))
    }
    pub(crate) fn papers_unsaved(&self) -> usize {
        let all: Vec<_> = lock(&self.papers).values().cloned().collect();
        all.iter().filter(|p| !lock(p).is_saved()).count()
    }
    fn private(&self, bytes: &[u8]) -> Result<PathBuf> {
        let p = self.scratch.join(ff_jobs::id());
        fs::write(&p, bytes)?;
        Ok(p)
    }

    fn told(&self, id: &str, p: &Paper, ask: MdAsk) -> Result<(Option<MdAnswer>, Vec<MdStep>)> {
        Ok(match self.tell(id, p, ask)? {
            MdTold::Answer(a, steps) => (Some(*a), steps),
            _ => (None, vec![]),
        })
    }
    /// Asks the worker, which gets the document first when it is a new one.
    fn tell(&self, id: &str, p: &Paper, ask: MdAsk) -> Result<MdTold> {
        let go = |request| {
            let ask = Ask::Markdown { id: id.into(), request };
            match self.writer.ask(None, ask)?.0 {
                Answer::Markdown(t) => Ok(t),
                _ => Err(FfError::WorkerCrashed),
            }
        };
        for _ in 0..2 {
            match go(ask.clone())? {
                MdTold::Unknown => {
                    go(MdAsk::Open {
                        path: p.base.clone(),
                        steps: p.log.clone(),
                        agreed: p.agreed,
                    })?;
                }
                t => return Ok(t),
            }
        }
        Err(FfError::WorkerCrashed)
    }
    fn answer(&self, id: &str, p: &Paper, ask: MdAsk) -> Result<MdAnswer> {
        self.told(id, p, ask)?.0.ok_or(FfError::WorkerCrashed)
    }
    fn frame(&self, id: &str, p: &Paper) -> Result<MarkdownOpened> {
        let wish = |w| self.answer(id, p, MdAsk::Wish(w));
        match (wish(MdWish::Frame)?, wish(MdWish::Text)?) {
            (MdAnswer::Frame(frame), MdAnswer::Text(text)) => Ok(MarkdownOpened {
                session: id.into(),
                name: p.name.clone(),
                folder: p.path.as_deref().map(|p| named(p.parent())),
                saved: p.is_saved(),
                frame: *frame,
                text,
            }),
            _ => Err(FfError::WorkerCrashed),
        }
    }
    fn blank(&self, name: String, bytes: &[u8]) -> Result<Paper> {
        let base = self.private(bytes)?;
        Ok(Paper {
            name,
            path: None,
            known: None,
            told: None,
            compared: None,
            last: base.clone(),
            base,
            agreed: None,
            log: vec![],
            weight: 0,
            done: vec![],
            undone: vec![],
            next: 0,
            saved: 0,
            kept: false,
            folders: vec![],
            files: vec![],
        })
    }
    /// Shows a document for the first time and remembers it.
    fn enter(&self, p: Paper) -> Result<MarkdownOpened> {
        if lock(&self.papers).len() >= PAPERS {
            return Err(FfError::invalid("close some documents first"));
        }
        let id = ff_jobs::id();
        let r = self
            .told(&id, &p, MdAsk::Wish(MdWish::Assets))
            .and_then(|_| self.frame(&id, &p));
        match r {
            Ok(o) => {
                lock(&self.papers).insert(id, Arc::new(Mutex::new(p)));
                Ok(o)
            }
            Err(e) => {
                self.leave(&id, &p);
                Err(e)
            }
        }
    }
    fn leave(&self, id: &str, p: &Paper) {
        self.stages.leave(id);
        self.recovery.drop(id);
        for f in [&p.base, &p.last] {
            let _ = fs::remove_file(f);
        }
        for w in [&self.writer, &self.thumbs] {
            if w.running() {
                let request = MdAsk::Close;
                let _ = w.ask(None, Ask::Markdown { id: id.into(), request });
            }
        }
    }
    /// Asks for one drawing. The files it wants are only known once its source was read.
    fn draw(
        &self,
        id: &str,
        fence: MdFence,
        keep: Option<Vec<u32>>,
        to: Option<(PathBuf, MdDrawingKind)>,
    ) -> Result<(MdTold, Vec<(String, MarkdownFile)>)> {
        if fence.source.len() > DRAWN || fence.info.len() > 10_000 || fence.language.len() > 100 {
            return Err(FfError::invalid("this source is too long to be drawn"));
        }
        let p = self.paper(id)?;
        let go = |files| {
            let request = MdAsk::Drawing {
                fence: fence.clone(),
                files,
                keep: keep.clone(),
                to: to.clone(),
            };
            match self.thumbs.ask(None, Ask::Markdown { id: id.into(), request })?.0 {
                Answer::Markdown(t) => Ok(t),
                _ => Err(FfError::WorkerCrashed),
            }
        };
        let names = match go(None)? {
            MdTold::Files(names) => names,
            t => return Ok((t, vec![])),
        };
        let (mut files, mut lacks) = (vec![], vec![]);
        for n in names {
            match Self::allowed_file(&lock(&p), &n) {
                Ok(f) if f.is_file() => files.push((n, f)),
                Ok(_) => lacks.push((n, MarkdownFile::Missing)),
                Err(why) => lacks.push((n, why)),
            }
        }
        Ok((go(Some(files))?, lacks))
    }
    fn load(&self, p: &mut Paper, path: PathBuf) -> Result<()> {
        // A link would be replaced by a file when saving.
        let link = path.symlink_metadata().is_ok_and(|m| m.is_symlink());
        let path = if link { fs::canonicalize(&path)? } else { path };
        let (i, b) = read(&path)?;
        let new = self.private(&b)?;
        for old in [&p.base, &p.last] {
            let _ = fs::remove_file(old);
        }
        (p.base, p.last) = (new.clone(), new);
        p.known = Some((i, mark(&b)));
        p.name = named(Some(&path));
        p.path = Some(path);
        p.told = None;
        p.agreed = None;
        (p.weight, p.saved) = (0, 0);
        p.log.clear();
        p.done.clear();
        p.undone.clear();
        Ok(())
    }

    /// Writes down what is not saved, so that a crash loses nothing. Adds only what is new.
    fn keep_draft(&self, id: &str, p: &mut Paper, new: &[MdStep]) {
        if p.is_saved() || !self.keeps_unsaved() {
            if p.kept {
                self.recovery.drop(id);
                p.kept = false;
            }
            return;
        }
        // Writing goes on when the note cannot be made, for example on a full disk.
        p.kept = if p.kept {
            self.recovery.add_steps(id, new).is_ok()
        } else {
            let d = Draft {
                path: p.path.clone(),
                name: p.name.clone(),
                known: p.known.as_ref().map(|k| k.1),
                agreed: p.agreed,
                folders: p.folders.clone(),
                files: p.files.clone(),
                when: 0,
            };
            self.recovery.keep_draft(id, d, &p.base, &p.log).is_ok()
        };
    }
    pub(crate) fn recover_draft(&self, id: &str) -> Result<Reply> {
        let (d, base, steps) = self.recovery.draft(id)?;
        let mut p = self.blank(d.name, &fs::read(base)?)?;
        // The file may be gone or changed; then saving asks as usual.
        p.known = d.path.as_deref().and_then(|f| {
            let (i, b) = read(f).ok()?;
            Some((i, mark(&b))).filter(|k| Some(k.1) == d.known)
        });
        if let (Some((i, _)), Some(f)) = (&p.known, &d.path) {
            let b = fs::read(f)?;
            i.check(f)?;
            p.last = self.private(&b)?;
        }
        (p.path, p.agreed, p.folders, p.files) = (d.path, d.agreed, d.folders, d.files);
        steps.iter().for_each(|s| p.note(s));
        p.saved = u64::MAX;
        let o = self.enter(p)?;
        let own = self.paper(&o.session)?;
        self.keep_draft(&o.session, &mut lock(&own), &[]);
        self.recovery.forget(id)?;
        to_json(serde_json::json!({ "markdown": o }))
    }

    /// The present bytes as a private file.
    fn written(&self, id: &str, p: &Paper) -> Result<PathBuf> {
        let to = self.scratch.join(ff_jobs::id());
        self.told(id, p, MdAsk::Save(to.clone()))?;
        Ok(to)
    }
    fn put(from: &Path, to: &Path, guards: &[(PathBuf, Identity)]) -> Result<()> {
        let (dir, name) = (to.parent().unwrap_or(Path::new(".")), named(Some(to)));
        if fs::metadata(from)?.len() > 0 {
            return publish(from, dir, &name, Conflict::Replace, guards).map(|_| ());
        }
        // An empty document is a document too, which a result of a job is not.
        for (p, i) in guards {
            i.check(p)?;
        }
        if to.symlink_metadata().is_ok_and(|m| !m.is_file()) {
            return Err(FfError::invalid("only a regular file can be replaced"));
        }
        Ok(fs::write(to, b"")?)
    }
    fn save(&self, id: &str, p: &mut Paper, to: PathBuf, copy: bool, guard: bool) -> Result<MarkdownSaved> {
        let from = self.written(id, p)?;
        let same = |_: &&(Identity, u64)| guard && p.path.as_ref() == Some(&to);
        let guards: Vec<_> = p.known.iter().filter(same).map(|k| (to.clone(), k.0.clone())).collect();
        if let Err(e) = Self::put(&from, &to, &guards) {
            let _ = fs::remove_file(&from);
            return match e {
                FfError::InputChanged => Ok(MarkdownSaved::Conflict),
                e => Err(e),
            };
        }
        self.history.add(std::slice::from_ref(&to), Visit::Saved);
        let r = MarkdownSaved::Saved {
            name: named(Some(&to)),
            folder: named(to.parent()),
        };
        if copy {
            let _ = fs::remove_file(&from);
            return Ok(r);
        }
        p.known = Some((Identity::of(&to)?, mark(&fs::read(&from)?)));
        if p.last != p.base {
            let _ = fs::remove_file(&p.last);
        }
        p.last = from;
        p.name = named(Some(&to));
        p.path = Some(to);
        p.told = None;
        p.saved = p.state();
        self.keep_draft(id, p, &[]);
        Ok(r)
    }

    /// Where an address leads when a person allowed that place.
    fn allowed_file(p: &Paper, address: &str) -> std::result::Result<PathBuf, MarkdownFile> {
        if remote(address) {
            return Err(MarkdownFile::Remote);
        }
        let at = p.dir().and_then(|d| target(d, address)).ok_or(MarkdownFile::Ask)?;
        let real = fs::canonicalize(&at);
        // The deepest folder that exists tells whether a missing file would lie in an allowed place.
        let place = match &real {
            Ok(r) => Some(r.clone()),
            Err(_) => at.ancestors().skip(1).find_map(|a| fs::canonicalize(a).ok()),
        };
        let place = place.ok_or(MarkdownFile::Ask)?;
        let inside = p.folders.iter().any(|f| place.starts_with(f)) || p.files.contains(&place);
        match real {
            _ if !inside => Err(MarkdownFile::Ask),
            Ok(r) if r.is_file() || r.is_dir() => Ok(r),
            _ => Err(MarkdownFile::Missing),
        }
    }
    pub(crate) fn register(&self, path: PathBuf, name: String, copy: bool) -> Result<JobInput> {
        let handle = ff_jobs::id();
        let f = FileRef {
            identity: Identity::of(&path)?,
            path,
            name,
            password: Secret::default(),
            copy,
            from: None,
        };
        self.lock().files.insert(handle.clone(), f);
        Ok(JobInput {
            handle,
            revision: String::new(),
        })
    }
    /// The present state with plain names for the files it uses, so that two of one name are not mistaken.
    /// Gives the written text, which is private, and the files with these names.
    pub(crate) fn gathered(&self, id: &str, p: &Paper) -> Result<(PathBuf, Vec<Named>)> {
        let MdAnswer::Assets(all) = self.answer(id, p, MdAsk::Wish(MdWish::Assets))? else {
            return Err(FfError::WorkerCrashed);
        };
        let mut list: Vec<(String, String)> = vec![];
        let mut extras: Vec<Named> = vec![];
        for a in all {
            if list.iter().any(|l| l.0 == a.address) || list.len() >= 1000 {
                continue;
            }
            if let Some(f) = Self::allowed_file(p, &a.address).ok().filter(|f| f.is_file()) {
                let known = extras.iter().find(|e| e.0 == f).map(|e| e.1.clone());
                let name = known.unwrap_or_else(|| {
                    let own = named(Some(&f));
                    let taken = |n: &str| extras.iter().any(|e| e.1.to_lowercase() == n.to_lowercase());
                    let mut name = own.clone();
                    let mut i = 2;
                    while taken(&name) {
                        name = format!("{}-{i}.{}", names::stem(&own), names::ext(&own));
                        i += 1;
                    }
                    extras.push((f, name.clone()));
                    name
                });
                list.push((a.address, name));
            }
        }
        let to = self.scratch.join(ff_jobs::id());
        let ask = MdAsk::Print { to: to.clone(), list };
        let MdTold::Files(wanted) = self.tell(id, p, ask)? else {
            return Err(FfError::WorkerCrashed);
        };
        // Drawings find a file by the name in their source.
        for n in wanted.into_iter().take(1000) {
            if let Some(f) = Self::allowed_file(p, &n).ok().filter(|f| f.is_file()) {
                extras.push((f, n));
            }
        }
        Ok((to, extras))
    }
    fn for_print(&self, id: &str, p: &Paper) -> Result<MarkdownPrint> {
        let (to, files) = self.gathered(id, p)?;
        let extras = files.into_iter().map(|(f, n)| self.register(f, n, false));
        let extras = extras.collect::<Result<Vec<_>>>()?;
        Ok(MarkdownPrint {
            input: self.register(to, p.print_name(), true)?,
            extras,
        })
    }

    pub(crate) fn markdown(&self, ask: MarkdownAsk) -> Result<Reply> {
        let done = || Ok(Reply::Json(serde_json::Value::Null));
        match ask {
            MarkdownAsk::Open { handle } => {
                let f = self.file(&handle)?;
                f.identity.check(&f.path)?;
                let mut p = self.blank(f.name, b"")?;
                self.load(&mut p, f.path.clone())?;
                let o = self.enter(p)?;
                self.history.add(&[f.path], Visit::Opened);
                to_json(o)
            }
            MarkdownAsk::New { name, text } => {
                if name.is_empty() || name.len() > 200 || text.len() > 32 << 20 {
                    return Err(FfError::invalid("use a shorter name"));
                }
                to_json(self.enter(self.blank(name, text.as_bytes())?)?)
            }
            MarkdownAsk::Formula { formula } => {
                let ask = Ask::Markdown {
                    id: String::new(),
                    request: MdAsk::Formula(formula),
                };
                self.pixels(self.thumbs.ask(None, ask)?)
            }
            MarkdownAsk::Folder { grant } => {
                let dir = self.folder(&grant)?;
                let mut out = vec![];
                for f in listed(&dir) {
                    let name = way(&dir, &f).map(|w| unquoted(&w)).unwrap_or_default();
                    let mut o = self.add(vec![f]);
                    if let Some(mut o) = o.pop() {
                        o.name = name;
                        out.push(o);
                    }
                }
                to_json(out)
            }
            MarkdownAsk::Close { session } => {
                let p = lock(&self.papers).remove(&session);
                if let Some(p) = p {
                    self.leave(&session, &lock(&p));
                }
                done()
            }
            MarkdownAsk::Wish { session, wish } => {
                let p = self.paper(&session)?;
                let mut p = lock(&p);
                let (a, steps) = self.told(&session, &p, MdAsk::Wish(wish))?;
                let mut answer = a.ok_or(FfError::WorkerCrashed)?;
                if !steps.is_empty() {
                    steps.iter().for_each(|s| p.note(s));
                    self.keep_draft(&session, &mut p, &steps);
                    if p.weight > LOG {
                        answer = self.begin_anew(&session, &mut p)?;
                    }
                }
                to_json(MarkdownReply {
                    answer,
                    saved: p.is_saved(),
                })
            }
            MarkdownAsk::Agree { session, utf8 } => {
                let p = self.paper(&session)?;
                let mut p = lock(&p);
                let answer = self.answer(&session, &p, MdAsk::Agree(utf8))?;
                p.agreed = Some(utf8);
                to_json(MarkdownReply {
                    answer,
                    saved: p.is_saved(),
                })
            }
            MarkdownAsk::Save { session, over } => {
                let p = self.paper(&session)?;
                let mut p = lock(&p);
                let Some(to) = p.path.clone().filter(|t| t.is_file() || over) else {
                    return to_json(MarkdownSaved::Place);
                };
                if !over && p.known.is_none() {
                    return to_json(MarkdownSaved::Conflict);
                }
                to_json(self.save(&session, &mut p, to, false, !over)?)
            }
            MarkdownAsk::SaveAs { session, grant, copy } => {
                let Allowed::File(to) = self.allowed(&grant)? else {
                    return Err(FfError::invalid("choose a file name"));
                };
                let p = self.paper(&session)?;
                let r = self.save(&session, &mut lock(&p), to, copy, false)?;
                to_json(r)
            }
            MarkdownAsk::Moved { session, grant } => {
                let Allowed::File(to) = self.allowed(&grant)? else {
                    return Err(FfError::invalid("choose a file name"));
                };
                let p = self.paper(&session)?;
                let p = lock(&p);
                let mut out: Vec<(String, String)> = vec![];
                let real = |d: Option<&Path>| d.and_then(|d| fs::canonicalize(d).ok());
                if let (Some(from), Some(to)) = (real(p.dir()), real(to.parent())) {
                    let MdAnswer::Assets(all) = self.answer(&session, &p, MdAsk::Wish(MdWish::Assets))? else {
                        return Err(FfError::WorkerCrashed);
                    };
                    let local = all.into_iter().filter(|a| a.place == MdPlace::Local);
                    for a in local.filter(|_| from != to) {
                        let new = target(&from, &a.address).and_then(|t| way(&to, &tidy(&t)));
                        let rest = a.address.find(['#', '?']).map_or("", |i| &a.address[i..]);
                        if let Some(new) = new.map(|n| n + rest).filter(|n| *n != a.address) {
                            if !out.iter().any(|o| o.0 == a.address) {
                                out.push((a.address, new));
                            }
                        }
                    }
                }
                to_json(out)
            }
            MarkdownAsk::Outside { session } => {
                let p = self.paper(&session)?;
                let mut p = lock(&p);
                let theirs = read(p.path.as_deref().ok_or_else(|| missing("file"))?)?.1;
                p.compared = Some(mark(&theirs));
                let theirs = self.private(&theirs)?;
                let ask = MdAsk::Compare {
                    theirs: theirs.clone(),
                    base: p.last.clone(),
                };
                let r = self.answer(&session, &p, ask);
                let _ = fs::remove_file(theirs);
                match r? {
                    MdAnswer::Compared(c) => to_json(c),
                    _ => Err(FfError::WorkerCrashed),
                }
            }
            MarkdownAsk::Seen { session } => {
                let p = self.paper(&session)?;
                let mut p = lock(&p);
                let (i, b) = read(p.path.as_deref().ok_or_else(|| missing("file"))?)?;
                if p.compared != Some(mark(&b)) {
                    return Err(FfError::InputChanged);
                }
                p.compared = None;
                let last = self.private(&b)?;
                if p.last != p.base {
                    let _ = fs::remove_file(&p.last);
                }
                p.last = last;
                p.known = Some((i, mark(&b)));
                p.told = None;
                // The file holds something else than any state of this document.
                p.saved = u64::MAX;
                p.kept = false;
                self.keep_draft(&session, &mut p, &[]);
                done()
            }
            MarkdownAsk::Reload { session } => {
                let p = self.paper(&session)?;
                let mut p = lock(&p);
                let path = p.path.clone().ok_or_else(|| missing("file"))?;
                self.load(&mut p, path)?;
                self.keep_draft(&session, &mut p, &[]);
                self.told(&session, &p, MdAsk::Close)?;
                to_json(self.frame(&session, &p)?)
            }
            MarkdownAsk::Follow { session } => {
                let p = self.paper(&session)?;
                let mut p = lock(&p);
                let new = renamed(&p).ok_or_else(|| missing("file"))?;
                p.name = named(Some(&new));
                p.path = Some(new);
                p.told = None;
                to_json(p.name.clone())
            }
            MarkdownAsk::AllowFolder { session } => {
                let p = self.paper(&session)?;
                // The dialog stays open for as long as a person likes.
                let Some(f) = self.shell.pick_folder() else {
                    return to_json(false);
                };
                let f = fs::canonicalize(f)?;
                lock(&p).folders.push(f);
                to_json(true)
            }
            MarkdownAsk::Files { session, addresses } => {
                let p = self.paper(&session)?;
                let p = lock(&p);
                let all = addresses.iter().take(20_000);
                let all = all.map(|a| Self::allowed_file(&p, a).err().unwrap_or(MarkdownFile::Ready));
                to_json(all.collect::<Vec<_>>())
            }
            MarkdownAsk::Picture { session, address, max } => {
                if address.starts_with("data:") {
                    let ask = Ask::Markdown {
                        id: String::new(),
                        request: MdAsk::Embedded { address, max },
                    };
                    return self.pixels(self.thumbs.ask(None, ask)?);
                }
                let f = Self::allowed_file(&lock(&*self.paper(&session)?), &address)
                    .map_err(|_| FfError::invalid("this picture is not available"))?;
                let input = Input {
                    name: named(Some(&f)),
                    path: f,
                    ..Default::default()
                };
                self.pixels(self.thumbs.ask(None, Ask::Thumb { input, max })?)
            }
            MarkdownAsk::Drawing { session, fence, keep } => match self.draw(&session, fence, keep, None)? {
                (MdTold::Drawing(d), lacks) => to_json(MarkdownDrawing {
                    drawing: d.map(|d| *d),
                    lacks,
                }),
                _ => Err(FfError::WorkerCrashed),
            },
            MarkdownAsk::SaveDrawing {
                session,
                fence,
                kind,
                grant,
            } => {
                let Allowed::File(to) = self.allowed(&grant)? else {
                    return Err(FfError::invalid("choose a file name"));
                };
                let from = self.scratch.join(ff_jobs::id());
                let made = self.draw(&session, fence, None, Some((from.clone(), kind)));
                let r = made.and_then(|(t, _)| match t {
                    MdTold::Done => Self::put(&from, &to, &[]),
                    _ => Err(FfError::unsupported("this kind of drawing")),
                });
                let _ = fs::remove_file(&from);
                r?;
                to_json(named(Some(&to)))
            }
            MarkdownAsk::Templates => {
                let ask = Ask::Markdown {
                    id: String::new(),
                    request: MdAsk::Templates,
                };
                match self.thumbs.ask(None, ask)?.0 {
                    Answer::Markdown(MdTold::Templates(t)) => to_json(t),
                    _ => Err(FfError::WorkerCrashed),
                }
            }
            MarkdownAsk::Choose { session, picture } => {
                let p = self.paper(&session)?;
                let Some(dir) = lock(&p).dir().map(Path::to_path_buf) else {
                    return Err(unplaced());
                };
                let kinds: &[&str] = if picture { &PICTURES } else { &[] };
                let Some(f) = self.shell.pick_files(false, kinds).into_iter().next() else {
                    return done();
                };
                let f = fs::canonicalize(f)?;
                let a = way(&fs::canonicalize(dir)?, &f)
                    .ok_or_else(|| FfError::invalid("choose a file on the same drive as the document"))?;
                lock(&p).files.push(f);
                to_json(a)
            }
            MarkdownAsk::Keep { session, handle, name } => {
                let p = self.paper(&session)?;
                let mut p = lock(&p);
                let dir = p.dir().ok_or_else(unplaced)?.join("assets");
                let f = self.file(&handle)?;
                f.identity.check(&f.path)?;
                let ext = names::ext(&f.name).to_ascii_lowercase();
                if !PICTURES.contains(&ext.as_str()) {
                    return Err(FfError::unsupported("this file type"));
                }
                let name = names::sanitise(&format!("{}.{ext}", name.trim()));
                fs::create_dir_all(&dir)?;
                let ff_export::Outcome::Saved(to) = publish(&f.path, &dir, &name, Conflict::Number, &[])? else {
                    return Err(FfError::DestinationExists);
                };
                p.files.push(fs::canonicalize(&to)?);
                to_json(format!("assets/{}", quoted(&named(Some(&to)))))
            }
            MarkdownAsk::Beside { session, address } => {
                let p = self.paper(&session)?;
                let f = Self::allowed_file(&lock(&p), &address).ok();
                let known =
                    |f: &PathBuf| KINDS[..4].contains(&names::ext(&named(Some(f))).to_ascii_lowercase().as_str());
                let f = f.filter(|f| f.is_file() && known(f));
                to_json(f.and_then(|f| self.add(vec![f]).pop()))
            }
            MarkdownAsk::Print { session } => {
                let p = self.paper(&session)?;
                let p = lock(&p);
                to_json(self.for_print(&session, &p)?)
            }
            MarkdownAsk::Stage {
                session,
                steps,
                extras,
                resource,
            } => {
                let p = self.paper(&session)?;
                let p = lock(&p);
                to_json(self.stage(&session, &p, steps, &extras, resource)?)
            }
            MarkdownAsk::IsStaged { session, job } => {
                let p = self.paper(&session)?;
                let p = lock(&p);
                to_json(self.is_staged(&session, &p, &job)?)
            }
            MarkdownAsk::SaveStage {
                session,
                job,
                grant,
                conflict,
            } => {
                let p = self.paper(&session)?;
                let p = lock(&p);
                to_json(self.save_stage(&session, &p, &job, &grant, conflict)?)
            }
            MarkdownAsk::Publishing => to_json(crate::publish::Publishing::known()),
        }
    }
    /// Very much was written. The present text becomes the beginning, and earlier states are given up.
    fn begin_anew(&self, id: &str, p: &mut Paper) -> Result<MdAnswer> {
        let new = self.written(id, p)?;
        let saved = p.is_saved();
        if p.base != p.last {
            let _ = fs::remove_file(&p.base);
        }
        p.base = new;
        p.log.clear();
        p.done.clear();
        p.undone.clear();
        p.weight = 0;
        p.saved = if saved { 0 } else { u64::MAX };
        if p.agreed == Some(true) {
            p.agreed = None;
        }
        p.kept = false;
        self.keep_draft(id, p, &[]);
        self.told(id, p, MdAsk::Close)?;
        self.answer(id, p, MdAsk::Wish(MdWish::Frame))
    }

    /// Tells about files that were changed, renamed or removed by others.
    pub(crate) fn look_outside(&self) {
        let all: Vec<_> = lock(&self.papers).iter().map(|(k, v)| (k.clone(), v.clone())).collect();
        for (session, p) in all {
            // One that is busy has its turn in the next round.
            let Ok(mut p) = p.try_lock() else { continue };
            let (Some(path), Some((known, bytes))) = (p.path.clone(), p.known.clone()) else {
                continue;
            };
            let now = Identity::of(&path).ok();
            if now.as_ref() == Some(&known) {
                p.told = None;
                continue;
            }
            if p.told.as_ref() == Some(&now) {
                continue;
            }
            // A file that is only touched, or copied over itself, is the same document.
            if let Some((i, b)) = now.as_ref().and_then(|_| read(&path).ok()) {
                if mark(&b) == bytes {
                    p.known = Some((i, bytes));
                    continue;
                }
            }
            let change = match &now {
                Some(_) => MarkdownChange::Changed,
                None if renamed(&p).is_some() => MarkdownChange::Renamed,
                None => MarkdownChange::Gone,
            };
            p.told = Some(now);
            self.shell.emit(Event::Markdown { session, change });
        }
    }
}
fn unplaced() -> FfError {
    FfError::invalid("save the document first, so that the file has a place beside it")
}
/// A path without `.` and `..`, by its words alone.
fn tidy(p: &Path) -> PathBuf {
    let mut out = PathBuf::new();
    for c in p.components() {
        match c {
            Component::ParentDir => {
                out.pop();
            }
            Component::CurDir => {}
            c => out.push(c),
        }
    }
    out
}
/// The same file under another name in its folder.
fn renamed(p: &Paper) -> Option<PathBuf> {
    let key = p.known.as_ref()?.0.file_key()?;
    let list = fs::read_dir(p.dir()?).ok()?.flatten().take(10_000);
    list.map(|e| e.path())
        .find(|f| Identity::of(f).ok().and_then(|i| i.file_key()) == Some(key))
}
/// Markdown files of a folder and those inside of it, without following links or hidden folders.
fn listed(dir: &Path) -> Vec<PathBuf> {
    let (mut out, mut open, mut seen) = (vec![], vec![dir.to_path_buf()], 0);
    while let Some(d) = open.pop() {
        for e in fs::read_dir(&d).into_iter().flatten().flatten() {
            seen += 1;
            if out.len() >= LISTED || seen > 200_000 {
                break;
            }
            let name = e.file_name().to_string_lossy().into_owned();
            let Ok(t) = e.file_type() else { continue };
            if name.starts_with('.') || name == "node_modules" {
                continue;
            }
            if t.is_dir() {
                open.push(e.path());
            } else if t.is_file() && KINDS[..4].contains(&names::ext(&name).to_ascii_lowercase().as_str()) {
                out.push(e.path());
            }
        }
    }
    out.sort_by(|a, b| crate::natural(&a.to_string_lossy(), &b.to_string_lossy()));
    out
}
pub(crate) fn watch(b: Weak<Broker>) {
    loop {
        std::thread::sleep(EVERY);
        match b.upgrade() {
            Some(b) => b.look_outside(),
            None => return,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn addresses_and_ways_between_folders_fit_each_other() {
        let d = Path::new("/a/b");
        assert_eq!(way(d, Path::new("/a/b/x y#1.png")).unwrap(), "x y%231.png");
        assert_eq!(way(d, Path::new("/a/c/p.png")).unwrap(), "../c/p.png");
        assert_eq!(target(d, "x%20y%231.png?w=1#top").unwrap(), Path::new("/a/b/x y#1.png"));
        for bad in ["/etc/passwd", "", "#top", "a\0b"] {
            assert!(target(d, bad).is_none(), "{bad}");
        }
        assert!(remote("https://a.org/x.png") && remote("//a.org/x") && !remote("a/b:c.png"));
        assert_eq!(tidy(Path::new("/a/b/../c/./d")), Path::new("/a/c/d"));
    }
}
