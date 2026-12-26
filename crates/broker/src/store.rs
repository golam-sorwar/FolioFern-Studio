//! State behind the interface and the handling of every command.
use crate::{
    command::{Command, Compared, ComparedSide, Event, Grant, RecipeList, Reply, Saved, ScratchPlace},
    history::{self, History, Visit},
    markdown::{self, Papers},
    recovery::{self, Recovery, Review, Side},
    settings::{self, read, write, Settings},
    unfinished, watch, Places, Shell,
};
use ff_core::{
    protocol::{Answer, Ask, Edit, Input},
    recipe::{validate_pattern, validate_steps, Conflict, Recipe},
    *,
};
use ff_export::{files, is_one_of, publish, Identity, Outcome};
use ff_jobs::{
    id, profile,
    transfer::{self, From as Origin},
    viewer::{reads_whole_files, Doc},
    Item, Notes, Program, Queue, Scanning, Target, Transfers, Viewer,
};
use serde_json::{json, Value};
use std::{
    collections::{HashMap, HashSet},
    fs,
    path::{Path, PathBuf},
    sync::{
        atomic::{AtomicU32, Ordering::Relaxed},
        Arc, Mutex, MutexGuard,
    },
    time::Duration,
};

#[derive(Clone)]
pub(crate) struct FileRef {
    pub(crate) path: PathBuf,
    pub(crate) name: String,
    pub(crate) identity: Identity,
    pub(crate) password: Secret,
    /// A private copy made for one request.
    pub(crate) copy: bool,
    /// The folder it was found in, when a whole folder was chosen.
    pub(crate) from: Option<PathBuf>,
}
struct Sess {
    file: FileRef,
    edits: Vec<Edit>,
    at: usize,
    saved_at: usize,
    version: u32,
    /// Being written to disk; changes wait until that is over.
    saving: bool,
}
#[derive(Clone)]
pub(crate) enum Allowed {
    Folder(PathBuf),
    File(PathBuf),
    /// Files to copy as they are.
    Files(Vec<PathBuf>),
}

/// What goes on besides the window, for controls that work without it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Work {
    /// Files that wait or are worked on or copied.
    pub files: usize,
    pub paused: bool,
}

#[derive(Default)]
pub(crate) struct State {
    replacement: Option<(String, TransferRequest, transfer::Prepared)>,
    pub(crate) files: HashMap<String, FileRef>,
    sessions: HashMap<String, Sess>,
    grants: HashMap<String, Allowed>,
    settings: Settings,
}

pub struct Broker {
    pub(crate) shell: Arc<dyn Shell>,
    places: Places,
    pub(crate) scratch: PathBuf,
    pub(crate) history: Arc<History>,
    pub(crate) recovery: Recovery,
    _lock: fs::File,
    state: Mutex<State>,
    pub(crate) queue: Queue,
    transfers: Transfers,
    /// Notes about transfers and batches, for the start after a crash.
    copies: Notes,
    batches: Notes,
    /// Working folders in a place the person chose, with their locks. The last one is in use.
    chosen: Mutex<Vec<(PathBuf, fs::File)>>,
    viewer: Viewer,
    pub(crate) thumbs: Viewer,
    pub(crate) papers: Papers,
    /// Results of Markdown documents that wait to be saved.
    pub(crate) stages: crate::publish::Stages,
    /// Holds the Markdown documents, so that typing never waits for anything else.
    pub(crate) writer: Viewer,
    /// Goes through whole documents, so that pictures never wait for it.
    checks: Viewer,
    /// Comparisons and data tools, which may take minutes, so that nothing else waits for them.
    compares: Viewer,
    // A cancelled sheet must not interrupt a document preview or comparison.
    sheets: Viewer,
    sheet_job: Mutex<Option<(String, bool)>>,
    /// The file being checked, then those whose check was given up before it began.
    checking: Mutex<(String, HashSet<String>)>,
    /// Recognition takes long, so it never holds up the other two.
    reader: Viewer,
    scanning: Scanning,
    /// Pages scanned since the start, for their names.
    scanned: AtomicU32,
    /// What a rename cut off by a crash got back at this start, until the window has been told.
    restored: Mutex<ff_export::rename::Restored>,
    pub(crate) watch_state: Mutex<watch::Tracker>,
    /// The mailbox of the Email Sandbox, once it could be opened. See [`Self::mail`].
    mail: Mutex<Option<Arc<ff_mail::MailService>>>,
    program: Program,
}

pub(crate) fn revision(i: &Identity) -> String {
    use std::hash::{Hash, Hasher};
    let mut h = std::hash::DefaultHasher::new();
    format!("{i:?}").hash(&mut h);
    format!("{:016x}", h.finish())
}
pub(crate) fn to_json(v: impl serde::Serialize) -> Result<Reply> {
    serde_json::to_value(v)
        .map(Reply::Json)
        .map_err(|_| FfError::invalid("reply"))
}
fn save_mail_bytes(shell: &Arc<dyn Shell>, scratch: &Path, name: &str, bytes: &[u8]) -> Result<bool> {
    let safe: String = ff_export::sanitise(name).chars().take(180).collect();
    let Some(to) = shell.pick_save(&safe) else {
        return Ok(false);
    };
    let dir = to.parent().ok_or_else(|| FfError::invalid("choose a folder"))?;
    let file_name = to
        .file_name()
        .and_then(|n| n.to_str())
        .ok_or_else(|| FfError::invalid("choose a file name"))?;
    let staged = scratch.join(id());
    fs::write(&staged, bytes)?;
    let published = ff_export::publish(&staged, dir, file_name, Conflict::Replace, &[]);
    let _ = fs::remove_file(&staged);
    published?;
    Ok(true)
}

/// A result never takes the place of a file it was made from through a plain save.
fn keep_original(to: &Path, guards: &[(PathBuf, Identity)]) -> Result<()> {
    if is_one_of(to, guards) {
        Err(FfError::invalid("choose another name so the original file is kept"))
    } else {
        Ok(())
    }
}
fn busy() -> FfError {
    FfError::invalid("wait until the document is saved")
}
pub(crate) fn missing(what: &str) -> FfError {
    FfError::invalid(format!("the {what} is no longer available"))
}

/// Holds the working folders in a place that somebody chose.
const CHOSEN: &str = "QuireHut temporary files";
/// Removes the folders that crashed runs have left, as far as nothing keeps them. Those in use are locked.
fn sweep(root: &Path) {
    for e in fs::read_dir(root).into_iter().flatten().flatten() {
        let name = e.file_name().to_string_lossy().into_owned();
        let own = name.len() == 32 && name.bytes().all(|b| b.is_ascii_hexdigit());
        if own && e.file_type().is_ok_and(|t| t.is_dir()) && !ff_jobs::notes::goes_on(&e.path()) {
            let _ = fs::remove_dir_all(e.path());
        }
    }
}
/// Folders with a rename under way, so that one cut off by a crash is put back at the next start.
const RENAMING: &str = "renaming.json";
/// The record beside the files is what restores them; this list only says where to look.
fn recover_renames(config: &Path) -> ff_export::rename::Restored {
    let note = config.join(RENAMING);
    let mut all = ff_export::rename::Restored::default();
    let Some(mut folders) = read::<Vec<PathBuf>>(&note) else {
        return all;
    };
    for folder in &folders {
        match ff_export::rename::recover(folder) {
            Ok(done) => {
                all.restored += done.restored;
                all.left.extend(done.left);
            }
            // Looked at again next time.
            Err(_) => all
                .left
                .push("a folder with an unfinished rename could not be read".into()),
        }
    }
    // A folder that isn't there may be on a drive that is away.
    folders.retain(|f| !f.is_dir() || ff_export::rename::unfinished(f));
    let _ = write(&note, &folders);
    all
}
/// Private working folder.
fn workspace(root: &Path) -> Result<(PathBuf, fs::File)> {
    fs::create_dir_all(root)?;
    if !fs::symlink_metadata(root)?.is_dir() {
        return Err(FfError::invalid("choose another folder; a link stands in the way here"));
    }
    sweep(root);
    let dir = root.join(id());
    fs::create_dir(&dir)?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        // Some drives accept this and still let everybody read.
        let kept = fs::set_permissions(&dir, fs::Permissions::from_mode(0o700))
            .and_then(|()| fs::metadata(&dir))
            .is_ok_and(|m| m.permissions().mode() & 0o077 == 0);
        if !kept {
            let _ = fs::remove_dir(&dir);
            return Err(FfError::invalid(
                "this drive can’t keep temporary files private; choose a folder on another one",
            ));
        }
    }
    let f = fs::File::create(dir.join("lock"))?;
    f.try_lock().map_err(|_| FfError::Io {
        detail: "working folder".into(),
    })?;
    Ok((dir, f))
}

impl Broker {
    /// The mailbox, opened when it is first needed. It is tried again each time, so that it comes back as soon as the
    /// program that held it has closed.
    fn mail(&self) -> Result<Arc<ff_mail::MailService>> {
        let mut held = self.mail.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(mail) = &*held {
            return Ok(mail.clone());
        }
        let out = self.shell.clone();
        let mail = ff_mail::MailService::new(
            &self.places.config.join("mail"),
            Arc::new(move |e: ff_mail::MailEvent| {
                out.emit(Event::Mail {
                    project: e.project_id,
                    kind: e.kind,
                });
            }),
        )?;
        mail.start_auto();
        *held = Some(mail.clone());
        Ok(mail)
    }

    pub fn new(shell: Arc<dyn Shell>, places: Places) -> Result<Arc<Self>> {
        let work = places.cache.join("work");
        let (scratch, lock) = workspace(&work)?;
        let restored = recover_renames(&places.config);
        let settings: Settings = read(&places.config.join("settings.json"))
            .filter(|s: &Settings| s.check().is_ok())
            .unwrap_or_default();
        let out = shell.clone();
        let program = Program {
            exe: places.worker.clone(),
            languages: Some(places.config.join("languages")),
            components: Some(places.config.join("components")),
        };
        let run = scratch.file_name().unwrap_or_default().to_string_lossy().into_owned();
        let notes = |n: &str| Notes::new(places.cache.join(n), work.clone(), &run);
        let (copies, batches) = (notes("transfers"), notes("batches"));
        let noted = batches.clone();
        let queue = Queue::new(
            program.clone(),
            scratch.clone(),
            Box::new(move |e| {
                unfinished::heard(&noted, &e);
                out.emit(Event::Job(e));
            }),
        );
        queue.set_limit(settings.resource);
        // A folder that isn't there, such as on a drive that is away, must not stop the start, nor be made again:
        // that would fill the system disk instead.
        let chosen: Vec<_> = read::<PathBuf>(&places.config.join("scratch.json"))
            .filter(|p| p.is_dir())
            .and_then(|p| workspace(&p.join(CHOSEN)).ok())
            .into_iter()
            .collect();
        if let Some((d, _)) = chosen.last() {
            queue.set_scratch(d.clone());
        }
        let out = shell.clone();
        let transfers = Transfers::new(
            settings.keep_unsaved.then(|| copies.clone()),
            Box::new(move |s| out.emit(Event::Transfer(s))),
        );
        let history = Arc::new(History::new(&places.config, &scratch, settings.keep_recents));
        let saved = history.clone();
        queue.on_saved(move |p| saved.add(p, Visit::Saved));
        let viewer = |s: &Path| Viewer::new(program.clone(), s.to_path_buf());
        let recovery = Recovery::new(&places.cache, &run);
        if !settings.keep_unsaved {
            recovery.clear_inactive(&work)?;
        }
        let b = Arc::new(Self {
            history,
            recovery,
            viewer: viewer(&scratch),
            thumbs: viewer(&scratch),
            papers: Papers::default(),
            stages: Default::default(),
            writer: viewer(&scratch),
            checks: viewer(&scratch),
            compares: viewer(&scratch),
            sheets: viewer(&scratch),
            sheet_job: Mutex::new(None),
            checking: Mutex::default(),
            reader: viewer(&scratch),
            scanning: Scanning::default(),
            scanned: AtomicU32::new(0),
            restored: Mutex::new(restored),
            watch_state: Mutex::default(),
            mail: Mutex::default(),
            program: program.clone(),
            shell,
            scratch,
            _lock: lock,
            state: Mutex::new(State {
                settings,
                ..Default::default()
            }),
            queue,
            transfers,
            copies,
            batches,
            chosen: Mutex::new(chosen),
            places,
        });
        let _ = ff_jobs::process::ADDED_FONTS.set(b.fonts());
        // Another program may hold the mailbox. Only the Email Sandbox needs it, so everything else starts without it.
        let _ = b.mail();
        let w = Arc::downgrade(&b);
        std::thread::spawn(move || watch::run(w));
        let w = Arc::downgrade(&b);
        std::thread::spawn(move || markdown::watch(w));
        let w = Arc::downgrade(&b);
        std::thread::spawn(move || loop {
            std::thread::sleep(Duration::from_secs(5));
            match w.upgrade() {
                Some(b) => {
                    let (idle, empty) = {
                        let state = b.lock();
                        (profile::idle(state.settings.resource), state.sessions.is_empty())
                    };
                    // Keep the viewer warm between quick opens, but give its rendering
                    // caches back to the system once the last document has been closed.
                    b.viewer.tend(if empty { Duration::from_secs(10) } else { idle });
                    for v in [&b.thumbs, &b.writer, &b.checks, &b.compares, &b.sheets, &b.reader] {
                        v.tend(idle);
                    }
                }
                None => return,
            }
        });
        Ok(b)
    }
    /// Runs a rename with its folders noted for as long as their records last.
    fn noting_rename<T>(&self, paths: &[PathBuf], rename: impl FnOnce() -> Result<T>) -> Result<T> {
        let note = self.config().join(RENAMING);
        let mut folders: Vec<PathBuf> = read(&note).unwrap_or_default();
        folders.extend(paths.iter().filter_map(|p| p.parent()).map(Path::to_path_buf));
        folders.sort();
        folders.dedup();
        let _ = write(&note, &folders);
        let out = rename();
        folders.retain(|f| !f.is_dir() || ff_export::rename::unfinished(f));
        let _ = write(&note, &folders);
        out
    }
    pub(crate) fn fonts(&self) -> PathBuf {
        self.places.config.join("fonts")
    }
    /// Workers read the installed fonts once, so new ones need new workers. Documents open again by themselves.
    fn reload_fonts(&self) {
        self.viewer.release();
        self.thumbs.release();
    }
    /// Certificates the person chose to trust. They only count on this computer and for checking signatures.
    fn certificates(&self) -> PathBuf {
        self.places.config.join("trusted")
    }
    fn add_font(&self) -> Result<Option<Vec<String>>> {
        let r = self.add_file(&["ttf", "otf", "ttc", "otc"], &self.fonts(), |input| Ask::FontFile {
            input,
        });
        self.reload_fonts();
        r
    }
    /// Asks for a file, has a worker check it, and keeps a copy in a folder of the settings.
    fn add_file(&self, kinds: &[&str], to: &Path, ask: impl FnOnce(Input) -> Ask) -> Result<Option<Vec<String>>> {
        let Some(from) = self.shell.pick_files(false, kinds).into_iter().next() else {
            return Ok(None);
        };
        let name = from.file_name().unwrap_or_default().to_string_lossy().into_owned();
        // The copy is checked, not the file, which might change in between.
        let staged = self.scratch.join(id());
        fs::copy(&from, &staged)?;
        let r = (|| {
            let input = Input {
                path: staged.clone(),
                name: name.clone(),
                password: Secret::default(),
            };
            let Answer::Names(names) = self.thumbs.ask(None, ask(input))?.0 else {
                return Err(FfError::WorkerCrashed);
            };
            fs::create_dir_all(to)?;
            let part = to.join(format!(".{}", id()));
            let end = fs::copy(&staged, &part).and_then(|_| fs::rename(&part, to.join(ff_export::sanitise(&name))));
            if end.is_err() {
                let _ = fs::remove_file(&part);
            }
            end?;
            Ok(Some(names))
        })();
        let _ = fs::remove_file(&staged);
        r
    }
    pub(crate) fn added_fonts(&self) -> Vec<String> {
        Self::files_in(&self.fonts())
    }
    fn files_in(folder: &Path) -> Vec<String> {
        let mut v: Vec<String> = fs::read_dir(folder)
            .into_iter()
            .flatten()
            .flatten()
            .map(|e| e.file_name().to_string_lossy().into_owned())
            .filter(|n| !n.starts_with('.'))
            .collect();
        v.sort_by_key(|n| n.to_lowercase());
        v
    }
    pub(crate) fn lock(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(|e| e.into_inner())
    }
    pub(crate) fn keeps_unsaved(&self) -> bool {
        self.lock().settings.keep_unsaved
    }
    /// Refuses work that can't fit in a folder, for the parts of the app outside this crate.
    pub fn room(at: &Path, needed: u64) -> Result<()> {
        ff_export::disk::room(at, needed, true)
    }
    pub(crate) fn config(&self) -> &Path {
        &self.places.config
    }
    pub(crate) fn worker_path(&self) -> &Path {
        &self.places.worker
    }
    pub(crate) fn cache_dir(&self) -> &Path {
        &self.places.cache
    }
    pub fn busy(&self) -> usize {
        self.queue.active() + self.transfers.active()
    }
    pub fn work(&self) -> Work {
        let (q, t) = (self.queue.overview(), self.transfers.paused());
        Work {
            files: q.files + self.transfers.active(),
            paused: (q.files > 0 || t.is_some()) && (q.files == 0 || q.paused) && t != Some(false),
        }
    }
    /// Pauses all work of the queue and all transfers, or lets them go on.
    pub fn pause_all(&self, on: bool) {
        self.queue.pause_all(on);
        self.transfers.pause_all(on);
    }
    pub fn stop_all(&self) {
        self.queue.cancel_all();
        self.transfers.cancel_all();
    }
    /// Hands a batch to the queue, with a note for the case that the application ends unexpectedly.
    fn submit(&self, items: Vec<Item>) -> Result<String> {
        let job = id();
        if self.lock().settings.keep_unsaved {
            unfinished::begin(&self.batches, &job, &items);
        }
        let r = self.queue.submit_as(job.clone(), items);
        if r.is_err() {
            self.batches.end(&job);
        }
        r
    }
    fn places(&self) -> MutexGuard<'_, Vec<(PathBuf, fs::File)>> {
        self.chosen.lock().unwrap_or_else(|e| e.into_inner())
    }
    /// Every private working folder of this run.
    pub(crate) fn scratches(&self) -> Vec<PathBuf> {
        let mut v = vec![self.scratch.clone()];
        v.extend(self.places().iter().map(|p| p.0.clone()));
        v
    }
    fn scratch_place(&self) -> ScratchPlace {
        let chosen = read::<PathBuf>(&self.config().join("scratch.json"));
        let used = self.places().last().map(|p| p.0.clone());
        let missing = chosen
            .as_ref()
            .is_some_and(|c| !used.as_ref().is_some_and(|u| u.starts_with(c) && u.is_dir()));
        let at = used.filter(|_| chosen.is_some() && !missing);
        ScratchPlace {
            name: chosen.map(|c| {
                c.file_name()
                    .map_or_else(|| "Drive".into(), |n| n.to_string_lossy().into_owned())
            }),
            free: ff_export::disk::free(at.as_ref().unwrap_or(&self.scratch)),
            missing,
        }
    }
    /// Work that has begun ends where it began. Nothing is moved.
    fn choose_scratch(&self, usual: bool) -> Result<ScratchPlace> {
        let file = self.config().join("scratch.json");
        if usual {
            if file.exists() {
                fs::remove_file(&file)?;
            }
            self.queue.set_scratch(self.scratch.clone());
        } else if let Some(p) = self.shell.pick_folder() {
            let new = workspace(&p.join(CHOSEN))?;
            write(&file, &p)?;
            self.queue.set_scratch(new.0.clone());
            self.places().push(new);
        }
        Ok(self.scratch_place())
    }
    fn prepare(&self, r: &TransferRequest) -> Result<(transfer::Prepared, TransferPlan)> {
        let from = match self.allowed(&r.from)? {
            Allowed::Folder(p) => Origin::Folder(p),
            Allowed::Files(p) => Origin::Files(p),
            Allowed::File(_) => return Err(FfError::invalid("choose files or a folder to copy")),
        };
        transfer::prepare(&from, &self.folder(&r.to)?, r.conflict, r.remove, r.hidden)
    }
    pub fn unsaved(&self) -> usize {
        self.lock().sessions.values().filter(|s| s.at != s.saved_at).count() + self.papers_unsaved()
    }

    /// Registers files the user chose, dropped or passed on start-up.
    pub fn add(&self, paths: Vec<PathBuf>) -> Vec<OpenedFile> {
        self.add_from(paths, None)
    }
    fn add_folder(&self, d: &Path, recursive: bool) -> Vec<OpenedFile> {
        let real = fs::canonicalize(d).ok();
        self.add_from(files::collect(d, recursive, None).unwrap_or_default(), real)
    }
    fn add_from(&self, paths: Vec<PathBuf>, from: Option<PathBuf>) -> Vec<OpenedFile> {
        let mut out: Vec<OpenedFile> = vec![];
        let mut seen = HashSet::new();
        for p in paths {
            if p.is_dir() {
                out.extend(self.add_folder(&p, true));
                continue;
            }
            let name = p
                .file_name()
                .map_or_else(|| "File".into(), |n| n.to_string_lossy().into_owned());
            match Identity::of(&p) {
                Ok(i) => {
                    // The same file selected twice, or through a link, is one input.
                    if i.file_key().is_some_and(|key| !seen.insert(key)) {
                        continue;
                    }
                    let handle = id();
                    out.push(OpenedFile {
                        handle: handle.clone(),
                        revision: revision(&i),
                        name: name.clone(),
                        bytes: i.len,
                        info: None,
                        error: None,
                    });

                    self.lock().files.insert(
                        handle,
                        FileRef {
                            path: p,
                            name,
                            identity: i,
                            password: Secret::default(),
                            copy: false,
                            from: from.clone(),
                        },
                    );
                }
                Err(e) => out.push(OpenedFile {
                    handle: String::new(),
                    revision: String::new(),
                    name,
                    bytes: 0,
                    info: None,
                    error: Some(e),
                }),
            }
        }
        out
    }
    pub fn opened(&self, paths: Vec<PathBuf>) {
        self.send_files(paths, Event::Opened);
    }
    pub fn dropped(&self, paths: Vec<PathBuf>) {
        self.send_files(paths, Event::Dropped);
    }
    fn send_files(&self, paths: Vec<PathBuf>, event: fn(Vec<OpenedFile>) -> Event) {
        let v = self.add(paths);
        if !v.is_empty() {
            self.shell.emit(event(v));
        }
    }

    pub(crate) fn file(&self, h: &str) -> Result<FileRef> {
        self.lock().files.get(h).cloned().ok_or_else(|| missing("file"))
    }
    fn input(f: &FileRef) -> Input {
        Input {
            path: f.path.clone(),
            name: f.name.clone(),
            password: f.password.clone(),
        }
    }
    fn describe(&self, h: &str, f: &FileRef) -> OpenedFile {
        let r = f
            .identity
            .check(&f.path)
            .and_then(|_| self.thumbs.ask(None, Ask::Inspect { input: Self::input(f) }));
        let (info, error) = match r {
            Ok((Answer::Info { info, .. }, _)) => (Some(info), None),
            Ok(_) => (None, Some(FfError::WorkerCrashed)),
            Err(e) => (None, Some(e)),
        };
        OpenedFile {
            handle: h.into(),
            revision: revision(&f.identity),
            name: f.name.clone(),
            bytes: f.identity.len,
            info,
            error,
        }
    }
    fn grant(&self, a: Allowed) -> Grant {
        let name = |p: &PathBuf| {
            p.file_name().map_or_else(
                || p.to_string_lossy().into_owned(),
                |n| n.to_string_lossy().into_owned(),
            )
        };
        let (name, folder) = match &a {
            Allowed::Folder(p) => (name(p), true),
            Allowed::File(p) => (name(p), false),
            Allowed::Files(p) if p.len() == 1 => (name(&p[0]), false),
            Allowed::Files(p) => (format!("{} files", p.len()), false),
        };
        let g = Grant {
            grant: id(),
            name,
            folder,
        };
        self.lock().grants.insert(g.grant.clone(), a);
        g
    }
    pub(crate) fn allowed(&self, g: &str) -> Result<Allowed> {
        self.lock().grants.get(g).cloned().ok_or_else(|| missing("destination"))
    }
    pub(crate) fn folder(&self, g: &str) -> Result<PathBuf> {
        match self.allowed(g)? {
            Allowed::Folder(p) => Ok(p),
            _ => Err(FfError::invalid("choose a folder")),
        }
    }
    pub(crate) fn recipe(&self, name: &str) -> Result<Recipe> {
        let p = settings::recipe_path(self.config(), name)?;
        Recipe::parse(&fs::read_to_string(p).map_err(|_| missing("recipe"))?)
    }
    pub(crate) fn run_recipe_with_needs(
        &self,
        name: &str,
        file: &Path,
        to: &Path,
    ) -> Result<(String, Option<ff_core::ready::Needs>)> {
        let r = self.recipe(name)?;
        if let (Ok(real_file), Ok(real_to)) = (fs::canonicalize(file), fs::canonicalize(to)) {
            if real_file.starts_with(&real_to) {
                return Err(FfError::invalid("input file is inside the results folder"));
            }
        }
        let n = file
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_default();
        let identity = Identity::of(file)?;
        let input = Input {
            path: file.into(),
            name: n.clone(),
            password: Default::default(),
        };
        let sources = if r.needs.is_some() {
            let source = match self.thumbs.ask(None, Ask::Inspect { input: input.clone() })?.0 {
                Answer::Info {
                    info: Inspection::Image(info),
                    ..
                } => ff_core::ready::Source {
                    width: info.width,
                    height: info.height,
                    pages: 0,
                    crop: None,
                    rotate: 0,
                },
                Answer::Info {
                    info: Inspection::Pdf(info),
                    ..
                } => ff_core::ready::Source {
                    width: 0,
                    height: 0,
                    pages: info.pages.len() as u32,
                    crop: None,
                    rotate: 0,
                },
                _ => ff_core::ready::Source::default(),
            };
            vec![source]
        } else {
            vec![]
        };
        let plan = r.plan(&sources)?;
        let job_id = self.submit(vec![Item {
            inputs: vec![input],
            guards: vec![(file.into(), identity)],
            name: n,
            steps: plan.steps,
            pattern: r.output.name,
            target: Target::Folder(to.into(), r.output.conflict),
            private: vec![],
            number: None,
        }])?;
        Ok((job_id, r.needs))
    }

    pub(crate) fn verify_watch_job(
        &self,
        job_id: &str,
        needs: &ff_core::ready::Needs,
    ) -> Result<Vec<ff_core::ready::Verdict>> {
        let snap = self.queue.snapshot(job_id)?;
        let mut all = Vec::new();
        for item in &snap.items {
            for out in &item.outputs {
                let Some(saved) = self.queue.output(&out.handle) else {
                    continue;
                };
                let input = Input {
                    path: saved.path,
                    name: saved.name,
                    password: Secret::default(),
                };
                match self
                    .thumbs
                    .ask(
                        None,
                        Ask::Verify {
                            input,
                            needs: needs.clone(),
                            quality: out.facts.quality,
                        },
                    )?
                    .0
                {
                    Answer::Verdicts(v) => all.extend(v),
                    _ => return Err(FfError::WorkerCrashed),
                }
            }
        }
        Ok(all)
    }

    // ---- sessions ----
    fn doc(&self, s: &str) -> Result<Doc> {
        let st = self.lock();
        let x = st.sessions.get(s).ok_or_else(|| missing("document"))?;
        Ok(Doc {
            id: s.into(),
            input: Self::input(&x.file),
            edits: x.edits.clone(),
            at: x.at,
        })
    }
    fn show(&self, s: &str, a: Answer) -> Result<Reply> {
        let Answer::Info { info, warnings } = a else {
            return Err(FfError::WorkerCrashed);
        };
        let st = self.lock();
        let x = st.sessions.get(s).ok_or_else(|| missing("document"))?;
        to_json(Session {
            session: s.into(),
            name: x.file.name.clone(),
            bytes: x.file.identity.len,
            info,
            version: x.version,
            undo: x.at.checked_sub(1).map(|i| x.edits[i].op.name()),
            redo: x.edits.get(x.at).map(|e| e.op.name()),
            dirty: x.at != x.saved_at,
            same_pages: !x.edits[..x.at].iter().any(|e| e.op.moves_pages()),
            warnings,
        })
    }
    fn open(&self, handle: &str, edits: Vec<Edit>, at: usize) -> Result<(String, Answer)> {
        let f = self.file(handle)?;
        let path = f.path.clone();
        let opened = self.open_file(f, edits, at, 0)?;
        self.history.add(&[path], Visit::Opened);
        Ok(opened)
    }
    fn open_file(&self, f: FileRef, edits: Vec<Edit>, at: usize, saved_at: usize) -> Result<(String, Answer)> {
        f.identity.check(&f.path)?;
        let s = id();
        let input = Self::input(&f);
        let d = Doc {
            id: s.clone(),
            input: input.clone(),
            edits: edits.clone(),
            at,
        };
        let (a, _) = self.viewer.ask(
            Some(&d),
            Ask::Open {
                id: s.clone(),
                input,
                edits: edits.clone(),
                at,
            },
        )?;
        self.lock().sessions.insert(
            s.clone(),
            Sess {
                file: f,
                edits,
                at,
                saved_at,
                version: 1,
                saving: false,
            },
        );
        Ok((s, a))
    }
    /// Opens a file, or a second view of a document as it is now. Tools get the latter from an open document.
    fn open_again(&self, handle: &str) -> Result<(String, Answer)> {
        let now = self
            .lock()
            .sessions
            .get(handle)
            .map(|x| (x.file.clone(), x.edits[..x.at].to_vec()));
        match now {
            Some((f, edits)) => {
                let at = edits.len();
                self.open_file(f, edits, at, at)
            }
            None => self.open(handle, vec![], 0),
        }
    }
    /// The present state, unless it is being saved and so must not change.
    fn editable(&self, s: &str) -> Result<Doc> {
        if self.lock().sessions.get(s).is_some_and(|x| x.saving) {
            return Err(busy());
        }
        self.doc(s)
    }
    /// Notes the unsaved edits of a document, so they survive if the application ends unexpectedly.
    fn keep(&self, s: &str) {
        // Editing goes on when the note cannot be written, for example on a full disk.
        let _ = self.try_keep(s);
    }
    fn try_keep(&self, s: &str) -> Result<()> {
        let it = {
            let st = self.lock();
            st.sessions
                .get(s)
                .filter(|x| st.settings.keep_unsaved && x.at != x.saved_at)
                .map(|x| (x.file.clone(), x.edits[..x.at].to_vec()))
        };
        match it {
            Some((f, edits)) => self
                .recovery
                .keep(s, &Self::input(&f), revision(&f.identity), &edits, &self.scratch),
            None => {
                self.recovery.drop(s);
                Ok(())
            }
        }
    }
    /// Forgets a recovered entry only once the one that takes its place is on the disk. When that
    /// can't be done, the old entry stays and is offered again.
    fn hand_over(&self, session: &str, old: &str) -> Result<()> {
        if self
            .try_keep(session)
            .and_then(|()| self.recovery.settle(session))
            .is_ok()
        {
            self.recovery.forget(old)?;
        }
        Ok(())
    }
    fn recover(&self, id: &str) -> Result<Reply> {
        if let Some(path) = self.recovery.media(id) {
            let name = path
                .file_name()
                .and_then(|s| s.to_str())
                .and_then(|s| s.split_once('-'))
                .ok_or_else(|| missing("media"))?
                .1;
            let dir = self.scratch.join(ff_jobs::id());
            fs::create_dir(&dir)?;
            let target = dir.join(name);
            fs::hard_link(&path, &target)?;
            let file = self
                .add(vec![target.clone()])
                .pop()
                .filter(|f| !f.handle.is_empty())
                .ok_or_else(|| missing("media"))?;
            if self.keeps_unsaved() {
                self.recovery.keep_media(&ff_jobs::id(), &target)?;
            }
            self.recovery.forget(id)?;
            return to_json(json!({"media":file}));
        }
        let mut k = self.recovery.get(id)?;
        let mut file = self.add(vec![k.path.clone()]).pop().ok_or_else(|| missing("file"))?;
        if let Some(e) = file.error {
            return Err(e);
        }
        if file.revision != k.revision {
            return Err(FfError::InputChanged);
        }
        // Pictures that were kept along move to the working folder of this run.
        let here = |p: &mut PathBuf| -> Result<bool> {
            let kept = p.starts_with(self.recovery.root());
            if kept {
                let to = self.scratch.join(ff_jobs::id());
                fs::copy(&*p, &to)?;
                *p = to;
            }
            Ok(kept)
        };
        for i in k.edits.iter_mut().flat_map(|e| &mut e.extras) {
            here(&mut i.path)?;
        }
        if here(&mut k.path)? {
            let mut st = self.lock();
            let f = st.files.get_mut(&file.handle).ok_or_else(|| missing("file"))?;
            (f.identity, f.path) = (Identity::of(&k.path)?, k.path);
            file.revision = revision(&f.identity);
        }
        if let Some(f) = self.lock().files.get_mut(&file.handle) {
            f.name.clone_from(&k.name);
        }
        file.name = k.name;
        let at = k.edits.len();
        let (session, a) = self.open(&file.handle, k.edits, at)?;
        self.hand_over(&session, id)?;
        let Reply::Json(s) = self.show(&session, a)? else {
            return Err(FfError::WorkerCrashed);
        };
        to_json(json!({ "file": file, "session": s }))
    }
    /// Writes down the decisions on a comparison. Answers `false` when what was compared is needed first,
    /// which includes the rows of a side whose file no longer reads as it did.
    fn keep_review(&self, review: &str, decisions: Vec<ManualDecision>, from: Option<&Compared>) -> Result<bool> {
        if !recovery::plain(review) {
            return Err(FfError::invalid("unsaved comparison"));
        }
        // An empty review with its comparison remembers an undone decision.
        // An empty list alone clears the checkpoint after a save or close.
        if (decisions.is_empty() && from.is_none()) || !self.keeps_unsaved() {
            self.recovery.drop(review);
            return Ok(true);
        }
        let Some(from) = from else {
            let Some(mut kept) = self.recovery.own_review(review) else {
                return Ok(false);
            };
            kept.decisions = decisions;
            self.recovery
                .keep_review(review, &mut kept, recovery::ReviewParts::default())?;
            return Ok(true);
        };
        let handles = [&from.left.handle, &from.right.handle];
        let mut used = from.origins.iter().chain(handles.into_iter().flatten());
        if used.any(|h| !self.file(h).is_ok_and(|f| f.password.0.is_empty())) {
            self.recovery.drop(review);
            if from.transforms.is_some() {
                return Err(FfError::invalid(
                    "recovery is unavailable for protected or missing files. Save your steps separately",
                ));
            }
            return Ok(true);
        }
        let empty = |s: &ComparedSide| s.table.is_none() && s.handle.is_none();
        let draft = from.transforms.is_some() && from.check.is_empty() && decisions.is_empty();
        for s in [&from.left, &from.right] {
            if draft && empty(s) {
                continue;
            }
            if s.table.is_none() {
                let f = self.file(s.handle.as_deref().ok_or_else(|| missing("file"))?)?;
                if f.identity.check(&f.path).is_err() {
                    return Ok(false);
                }
            }
        }
        let mut pending = recovery::ReviewParts::default();
        let mut side = |s: &ComparedSide| -> Result<(Side, String)> {
            if draft && empty(s) {
                return Ok((Side::Empty, String::new()));
            }
            let unchanged = s.handle.as_deref().and_then(|h| self.file(h).ok());
            let unchanged = unchanged.filter(|f| f.identity.check(&f.path).is_ok());
            if let (None, Some(table)) = (&unchanged, &s.table) {
                let to = self.recovery.keep_table(review, &mut pending, table)?;
                let name = to.file_name().unwrap_or_default().to_string_lossy().into_owned();
                return Ok((Side::Table(name), table.source_name.clone()));
            }
            let f = unchanged.ok_or_else(|| missing("file"))?;
            let (mut path, mut seen) = (f.path.clone(), revision(&f.identity));
            // What lies in a working folder goes with it, so it is kept along.
            if self.scratches().iter().any(|d| path.starts_with(d)) {
                path = self
                    .recovery
                    .keep_part(review, &mut pending, |p| Ok(fs::copy(&f.path, p).map(|_| ())?))?;
                seen = revision(&Identity::of(&path)?);
            }
            let kept = Side::File {
                path,
                name: f.name.clone(),
                revision: seen,
                options: s.import.clone(),
            };
            Ok((kept, f.name))
        };
        let ((left, a), (right, b)) = (side(&from.left)?, side(&from.right)?);
        let name = if draft {
            let names = [a, b].into_iter().filter(|n| !n.is_empty()).collect::<Vec<_>>();
            if names.is_empty() {
                return Err(missing("table"));
            }
            format!("Table steps for {}", names.join(" and "))
        } else {
            format!("Comparison of {a} and {b}")
        };
        let mut kept = Review {
            name,
            transforms: from.transforms.clone(),
            left,
            right,
            options: from.options.clone(),
            check: from.check.clone(),
            decisions,
            when: 0,
        };
        self.recovery.keep_review(review, &mut kept, pending)?;
        Ok(true)
    }
    /// What was compared and decided. The notes stay until the page has made new ones of its own.
    fn recover_review(&self, id: &str) -> Result<Reply> {
        let (r, dir) = self.recovery.review(id)?;
        let side = |s: Side| -> Result<Value> {
            let (path, name, seen, options) = match s {
                Side::Empty => return Ok(json!({ "empty": true })),
                Side::Table(t) => return Ok(json!({ "table": Recovery::table(&dir, &t)? })),
                Side::File {
                    path,
                    name,
                    revision,
                    options,
                } => (path, name, revision, options),
            };
            let mut file = self.add(vec![path.clone()]).pop().ok_or_else(|| missing("file"))?;
            if let Some(e) = file.error {
                return Err(e);
            }
            if file.revision != seen {
                // The wording for documents would speak of a working copy, which a comparison has none of.
                return Err(FfError::invalid(
                    "a compared file has changed since these decisions were made",
                ));
            }
            let mut st = self.lock();
            let f = st.files.get_mut(&file.handle).ok_or_else(|| missing("file"))?;
            // A copy that was kept along moves to the working folder of this run.
            if path.starts_with(self.recovery.root()) {
                let to = self.scratch.join(ff_jobs::id());
                fs::copy(&path, &to)?;
                (f.identity, f.path) = (Identity::of(&to)?, to);
                file.revision = revision(&f.identity);
            }
            f.name.clone_from(&name);
            file.name = name;
            Ok(json!({ "file": file, "options": options }))
        };
        let (left, right) = (side(r.left)?, side(r.right)?);
        to_json(json!({ "review": {
            "id": id, "left": left, "right": right, "options": r.options, "decisions": r.decisions, "check": r.check,
            "transforms": r.transforms,
        } }))
    }
    fn goto(&self, s: &str, step: isize) -> Result<Reply> {
        let d = self.editable(s)?;
        let at =
            d.at.checked_add_signed(step)
                .filter(|a| *a <= d.edits.len())
                .ok_or_else(|| {
                    FfError::invalid(if step < 0 {
                        "there is nothing to undo"
                    } else {
                        "there is nothing to redo"
                    })
                })?;
        let (a, _) = self.viewer.ask(Some(&d), Ask::Goto { id: s.into(), at })?;
        if let Some(x) = self.lock().sessions.get_mut(s) {
            x.at = at;
            x.version += 1;
        }
        self.keep(s);
        self.show(s, a)
    }
    fn components(&self, ask: Ask) -> Result<Reply> {
        match self.reader.ask(None, ask)?.0 {
            Answer::Components(c) => to_json(c),
            _ => Err(FfError::WorkerCrashed),
        }
    }
    /// Runs a request on one file, then removes the private copy that was made for it.
    fn further(&self, handles: &[String]) -> Result<Vec<Input>> {
        let one = |h: &String| {
            self.source(&JobInput {
                handle: h.clone(),
                revision: String::new(),
            })
            .map(|f| Self::input(&f))
        };
        handles.iter().map(one).collect()
    }
    fn briefly<T>(&self, handle: String, f: impl FnOnce(Input) -> Result<T>) -> Result<T> {
        let i = self.source(&JobInput {
            handle,
            revision: String::new(),
        })?;
        let r = f(Self::input(&i));
        if i.copy {
            let _ = fs::remove_file(&i.path);
        }
        r
    }
    /// One request to a scanner. Pages become open files as they arrive, and stay when the scan ends early.
    fn scan(&self, ask: &ScanAsk) -> Result<ScanAnswer> {
        let (work, keep) = (self.scratch.join(id()), self.scratch.join(id()));
        fs::create_dir(&work)?;
        // getcwd in the worker resolves aliases such as /var -> /private/var on macOS.
        let real = fs::canonicalize(&work)?;
        let mut failure = None;
        let r = self.scanning.ask(&self.program, &real, ask, |p| {
            let ScanAnswer::Page(p) = p else { return };
            let save = || -> Result<()> {
                // A worker can name only a regular file directly inside this request's folder.
                if p.file.parent() != Some(real.as_path()) || !fs::symlink_metadata(&p.file)?.is_file() {
                    return Err(FfError::invalid("the scanner returned an unexpected page"));
                }
                fs::create_dir_all(&keep)?;
                let n = self.scanned.fetch_add(1, Relaxed) + 1;
                let to = keep.join(format!("Scanned page {n:03}.png"));
                fs::rename(&p.file, &to)?;
                if self.keeps_unsaved() {
                    self.recovery.keep_media(&id(), &to)?;
                }
                let file = self
                    .add(vec![to])
                    .pop()
                    .filter(|f| !f.handle.is_empty())
                    .ok_or_else(|| FfError::invalid("could not open the scanned page"))?;
                self.shell.emit(Event::Scanned {
                    file: Box::new(file),
                    blank: p.blank,
                });
                Ok(())
            };
            if failure.is_none() {
                failure = save().err();
                if failure.is_some() {
                    self.scanning.cancel();
                }
            }
        });
        let _ = fs::remove_dir_all(&work);
        if let Some(error) = failure {
            return Err(error);
        }
        match r? {
            ScanAnswer::Done(Some(e)) => Err(e),
            a => Ok(a),
        }
    }
    /// Writes a state of a document to a private file that a job can read.
    fn snapshot(&self, d: &Doc) -> Result<FileRef> {
        let s = d.id.as_str();
        let to = self.scratch.join(id());
        self.viewer.ask(
            Some(d),
            Ask::Save {
                id: s.into(),
                to: to.clone(),
            },
        )?;
        let password = if d.at == 0 {
            d.input.password.clone()
        } else {
            Secret::default()
        };
        Ok(FileRef {
            identity: Identity::of(&to)?,
            path: to,
            name: d.input.name.clone(),
            password,
            copy: true,
            from: None,
        })
    }
    /// Whether the original file of a session is still the one that was opened.
    fn source_state(&self, s: &str) -> Result<Reply> {
        let st = self.lock();
        let own = st
            .sessions
            .get(s)
            .map(|x| x.file.clone())
            .ok_or_else(|| missing("document"))?;
        let missing = !own.path.is_file();
        let changed = missing || own.identity.check(&own.path).is_err();
        to_json(json!({ "changed": changed, "missing": missing }))
    }
    /// A job input is either an opened file or the present state of an open document.
    fn source(&self, i: &JobInput) -> Result<FileRef> {
        let edited = self.lock().sessions.get(&i.handle).map(|s| (s.at > 0, s.file.clone()));
        match edited {
            Some((edited, f)) => {
                f.identity.check(&f.path)?;
                if edited {
                    self.snapshot(&self.doc(&i.handle)?)
                } else {
                    Ok(f)
                }
            }
            None => {
                let f = self.file(&i.handle)?;
                if !i.revision.is_empty() && revision(&f.identity) != i.revision {
                    return Err(FfError::InputChanged);
                }
                Ok(f)
            }
        }
    }

    // ---- jobs ----
    /// Lets the numbers of one file begin where the file before it ended. Returns how many it takes.
    fn carry_on(&self, f: &FileRef, steps: &mut [Operation], used: usize) -> Result<usize> {
        let Some(k) = steps
            .iter()
            .position(|s| matches!(s, Operation::Stamp { across: true, .. }))
        else {
            return Ok(0);
        };
        if steps[..k].iter().any(Operation::moves_pages) {
            return Err(FfError::invalid(
                "number pages across files before steps that add, remove or join pages",
            ));
        }
        let told = self.thumbs.ask(None, Ask::Inspect { input: Self::input(f) })?.0;
        let Answer::Info {
            info: Inspection::Pdf(i),
            ..
        } = told
        else {
            return Err(FfError::invalid(format!("“{}” is not a PDF", f.name)));
        };
        let mut most = 0;
        for s in steps {
            if let Operation::Stamp {
                across: true,
                pages,
                start,
                ..
            } = s
            {
                *start += used as i64;
                most = most.max(ff_core::pages::parse_set(pages, i.pages.len())?.len());
            }
        }
        Ok(most)
    }
    pub(crate) fn start(&self, r: JobRequest) -> Result<String> {
        if r.schema != 1 {
            return Err(FfError::invalid("unsupported request version"));
        }
        if !r.pattern.is_empty() {
            validate_pattern(&r.pattern)?;
        }
        let target = match &r.destination {
            None => Target::Draft,
            Some(d) => match self.allowed(&d.grant)? {
                Allowed::Folder(p) => Target::Folder(p, d.conflict),
                Allowed::File(p) => Target::File(p),
                Allowed::Files(_) => return Err(FfError::invalid("choose a folder")),
            },
        };
        if r.steps.is_empty() {
            return Err(FfError::invalid("there is nothing to do"));
        }
        let extras = r.extras.iter().map(|i| self.source(i)).collect::<Result<Vec<_>>>()?;
        // A name may hold dots, so the ending of the file follows it.
        let named = |n: usize, f: &str| match r.names.get(n).map(|n| n.trim()).filter(|n| !n.is_empty()) {
            Some(own) => format!("{own}.{}", ff_export::names::ext(f)),
            None => f.to_owned(),
        };
        if r.names.iter().any(|n| n.len() > 200) {
            return Err(FfError::invalid("use a shorter name"));
        }
        let item = |n: usize, mut own: Vec<FileRef>| {
            let name = own.first().map_or_else(|| "Untitled.pdf".into(), |f| named(n, &f.name));
            own.extend(extras.iter().cloned());
            Item {
                name,
                inputs: own.iter().map(Self::input).collect(),
                guards: own.iter().map(|f| (f.path.clone(), f.identity.clone())).collect(),
                steps: r.steps.clone(),
                pattern: r.pattern.clone(),
                target: target.clone(),
                private: own.iter().filter(|f| f.copy).map(|f| f.path.clone()).collect(),
                number: None,
            }
        };
        let own = r.inputs.iter().map(|i| self.source(i)).collect::<Result<Vec<_>>>()?;
        let blank = matches!(r.steps[0], Operation::BlankDocument { .. });
        if own.is_empty() && !blank {
            return Err(FfError::invalid("add at least one file"));
        }
        if r.steps[0].kinds().0 != Kind::Pdf {
            validate_steps(r.steps[0].kinds().0, &r.steps)?;
        } else {
            validate_steps(Kind::Pdf, &r.steps)?;
        }
        let mut other = HashMap::new();
        for e in &r.exceptions {
            if r.combine || e.input >= own.len() {
                return Err(FfError::invalid("a file with its own steps is missing"));
            }
            if let Some(s) = e.steps.first() {
                validate_steps(s.kinds().0, &e.steps)?;
            }
            other.insert(e.input, &e.steps);
        }
        let numbered = |s: &Operation| matches!(s, Operation::Stamp { across: true, .. });
        let mut used = 0;
        let items: Vec<Item> = if r.combine || blank {
            vec![item(0, own)]
        } else if r
            .steps
            .iter()
            .chain(other.values().flat_map(|s| s.iter()))
            .any(numbered)
        {
            let mut items = vec![];
            for (n, f) in own.into_iter().enumerate() {
                let mut steps = other.get(&n).map_or_else(|| r.steps.clone(), |s| s.to_vec());
                if steps.is_empty() {
                    continue;
                }
                used += self.carry_on(&f, &mut steps, used)?;
                items.push(Item {
                    steps,
                    ..item(n, vec![f])
                });
            }
            items
        } else {
            own.into_iter()
                .enumerate()
                .filter_map(|(n, f)| match other.get(&n) {
                    Some(s) if s.is_empty() => None,
                    Some(s) => Some(Item {
                        steps: s.to_vec(),
                        ..item(n, vec![f])
                    }),
                    None => Some(item(n, vec![f])),
                })
                .collect()
        };
        if let Target::File(p) = &target {
            if items.len() > 1 {
                return Err(FfError::invalid("choose a folder for several files"));
            }
            for i in &items {
                keep_original(p, &i.guards)?;
            }
        }
        self.queue.set_limit(r.resource);
        self.submit(items)
    }
    fn check(&self, handle: String) -> Result<DocumentCheck> {
        let checking = || self.checking.lock().unwrap_or_else(|e| e.into_inner());
        checking().1.remove(&handle);
        let h = handle.clone();
        self.briefly(handle, |input| {
            let r = self.checks.ask_if(
                || {
                    let mut c = checking();
                    c.0 = h.clone();
                    !c.1.remove(&h)
                },
                Ask::Check {
                    input,
                    trusted: Some(self.certificates()),
                },
            );
            let mut c = checking();
            if c.0 == h {
                c.0.clear();
            }
            drop(c);
            match r?.0 {
                Answer::Checked(r) => Ok(r),
                _ => Err(FfError::WorkerCrashed),
            }
        })
    }
    /// Names the results would get, and what is in their way. Nothing is read or written.
    fn forecast(&self, r: &JobRequest) -> Result<Vec<Expected>> {
        if !r.pattern.is_empty() {
            validate_pattern(&r.pattern)?;
        }
        let first = r
            .steps
            .first()
            .ok_or_else(|| FfError::invalid("there is nothing to do"))?;
        validate_steps(first.kinds().0, &r.steps)?;
        let folder = match &r.destination {
            Some(d) => Some(self.folder(&d.grant)?),
            None => None,
        };
        let real = folder.as_ref().and_then(|f| fs::canonicalize(f).ok());
        let own: HashMap<usize, &Vec<Operation>> = r.exceptions.iter().map(|e| (e.input, &e.steps)).collect();
        let mut used = HashMap::<String, usize>::new();
        let (mut out, mut kept) = (vec![], 0);
        let count = if r.combine {
            r.inputs.len().min(1)
        } else {
            r.inputs.len()
        };
        for (n, i) in r.inputs.iter().take(count).enumerate() {
            let f = self
                .lock()
                .files
                .get(&i.handle)
                .cloned()
                .ok_or_else(|| missing("file"))?;
            let steps = own.get(&n).copied().unwrap_or(&r.steps);
            // A file that is left out keeps its own name and takes no number.
            let left_out = steps.is_empty();
            let mut e = if left_out {
                Expected {
                    name: f.name.clone(),
                    exact: true,
                    ..Default::default()
                }
            } else {
                kept += 1;
                let dated = r.pattern.contains("{date}") || r.pattern.contains("{time}");
                let taken = if dated {
                    // A file that can't be read fails later, on its own.
                    self.briefly(i.handle.clone(), |input| {
                        match self.thumbs.ask(None, Ask::Taken { input })?.0 {
                            Answer::Names(n) => Ok(Some(n.into_iter().next())),
                            _ => Err(FfError::WorkerCrashed),
                        }
                    })
                    .unwrap_or(Some(None))
                } else {
                    None
                };
                ff_export::names::forecast(&r.pattern, &f.name, kept, steps, taken)?
            };
            // A results folder below the chosen one holds earlier results, not new work.
            e.inside = real.as_ref().is_some_and(|d| {
                f.from.as_ref().is_some_and(|s| s != d) && fs::canonicalize(&f.path).is_ok_and(|p| p.starts_with(d))
            });
            if !left_out && e.exact {
                e.taken = folder.as_ref().is_some_and(|d| d.join(&e.name).exists());
                let k = used.entry(e.name.to_lowercase()).or_default();
                *k += 1;
                e.repeated = *k > 1;
            }
            out.push(e);
        }
        Ok(out)
    }
    pub(crate) fn save_draft(&self, h: &str, g: &Allowed, c: Conflict) -> Result<OutputFile> {
        let o = self.queue.output(h).ok_or_else(|| missing("result"))?;
        if !o.path.is_file() {
            return Err(missing("result"));
        }
        let r = match g {
            Allowed::Folder(d) => {
                let c = if c == Conflict::Replace && (o.apart || is_one_of(&d.join(&o.name), &o.guards)) {
                    Conflict::Number
                } else {
                    c
                };
                publish(&o.path, d, &o.name, c, &o.guards)?
            }
            Allowed::File(f) => {
                keep_original(f, &o.guards)?;
                publish(
                    &o.path,
                    f.parent().unwrap_or(Path::new(".")),
                    &f.file_name().unwrap_or_default().to_string_lossy(),
                    Conflict::Replace,
                    &o.guards,
                )?
            }
            Allowed::Files(_) => return Err(FfError::invalid("choose a folder")),
        };
        match r {
            Outcome::Saved(p) if o.saved => {
                self.history.add(&[p], Visit::Saved);
                Ok(OutputFile {
                    handle: h.into(),
                    name: o.name,
                    saved: true,
                    facts: o.facts,
                })
            }
            Outcome::Saved(p) => self.queue.mark_saved(h, p).ok_or_else(|| missing("result")),
            Outcome::Skipped => Err(FfError::DestinationExists),
        }
    }
    /// One archive holding the chosen drafts under their own names.
    fn zip(&self, handles: &[String], g: &str) -> Result<()> {
        let Allowed::File(to) = self.allowed(g)? else {
            return Err(FfError::invalid("choose a file name"));
        };
        let mut list = vec![];
        for h in handles {
            list.push(
                self.queue
                    .output(h)
                    .filter(|o| o.path.is_file())
                    .ok_or_else(|| missing("result"))?,
            );
        }
        let guards: Vec<_> = list.iter().flat_map(|o| o.guards.iter().cloned()).collect();
        keep_original(&to, &guards)?;
        let tmp = self.scratch.join(id());
        let parts: Vec<_> = list.iter().map(|o| (o.path.clone(), o.name.clone())).collect();
        let r = ff_export::pack::pack(&parts, &tmp).and_then(|()| {
            publish(
                &tmp,
                to.parent().unwrap_or(Path::new(".")),
                &to.file_name().unwrap_or_default().to_string_lossy(),
                Conflict::Replace,
                &guards,
            )
        });
        let _ = fs::remove_file(&tmp);
        r.map(|o| {
            if let Outcome::Saved(p) = o {
                self.history.add(&[p], Visit::Saved);
            }
        })
    }
    fn save_session(&self, s: &str, g: &str, replace: bool) -> Result<Reply> {
        {
            let mut st = self.lock();
            let x = st.sessions.get_mut(s).ok_or_else(|| missing("document"))?;
            if std::mem::replace(&mut x.saving, true) {
                return Err(busy());
            }
        }
        let r = self.write_session(s, g, replace);
        if let Some(x) = self.lock().sessions.get_mut(s) {
            x.saving = false;
        }
        r
    }
    fn write_session(&self, s: &str, g: &str, replace: bool) -> Result<Reply> {
        let Allowed::File(to) = self.allowed(g)? else {
            return Err(FfError::invalid("choose a file name"));
        };
        let d = self.doc(s)?;
        let own = self
            .lock()
            .sessions
            .get(s)
            .map(|x| x.file.clone())
            .ok_or_else(|| missing("document"))?;
        let same = Identity::of(&to).is_ok_and(|i| i.same_file(&own.identity)) || to == own.path;
        let (a, _) = self.viewer.ask(Some(&d), Ask::Goto { id: s.into(), at: d.at })?;
        if same {
            if !replace {
                return Err(FfError::DestinationExists);
            }
            if d.edits[..d.at].iter().any(|e| e.op.sensitive()) {
                return Err(FfError::invalid(
                    "redacted or protected versions are always saved as a new file",
                ));
            }
            // A signed original is evidence and is never overwritten.
            if matches!(
                self.thumbs.ask(None, Ask::Inspect { input: d.input.clone() })?.0,
                Answer::Info {
                    info: Inspection::Pdf(PdfInfo { signed: true, .. }),
                    ..
                }
            ) {
                return Err(FfError::SignedDocument);
            }
        }
        // A file changed by another program may still be kept as a working copy under a new name,
        // but its original is never replaced silently.
        let changed = own.identity.check(&own.path).is_err();
        if same && changed {
            return Err(FfError::InputChanged);
        }
        let f = self.snapshot(&d)?;
        let (dir, name) = (
            to.parent().unwrap_or(Path::new(".")).to_path_buf(),
            to.file_name().unwrap_or_default().to_string_lossy().into_owned(),
        );
        let guards: Vec<_> = if same || !changed {
            vec![(own.path.clone(), own.identity.clone())]
        } else {
            vec![]
        };
        let r = publish(&f.path, &dir, &name, Conflict::Replace, &guards);
        let _ = fs::remove_file(&f.path);
        r?;
        let mut a = a;
        if same {
            // The file on disk is the new starting point; earlier states no longer exist.
            let _ = self.viewer.ask(None, Ask::Close { id: s.into() });
            if let Some(x) = self.lock().sessions.get_mut(s) {
                x.file = FileRef {
                    identity: Identity::of(&to)?,
                    path: to.clone(),
                    name: name.clone(),
                    password: f.password,
                    copy: false,
                    from: None,
                };
                x.edits.clear();
                (x.at, x.saved_at) = (0, 0);
                x.version += 1;
            }
            let d = self.doc(s)?;
            a = self
                .viewer
                .ask(
                    Some(&d),
                    Ask::Open {
                        id: s.into(),
                        input: d.input.clone(),
                        edits: vec![],
                        at: 0,
                    },
                )?
                .0;
        } else if let Some(x) = self.lock().sessions.get_mut(s) {
            x.saved_at = x.at;
        }
        self.keep(s);
        self.history.add(&[to], Visit::Saved);
        self.show(s, a)
    }

    pub(crate) fn pixels(&self, r: (Answer, Vec<u8>)) -> Result<Reply> {
        let (
            Answer::Pixels {
                width,
                height,
                full,
                warnings,
            },
            data,
        ) = r
        else {
            return Err(FfError::WorkerCrashed);
        };
        let w = serde_json::to_vec(&warnings).unwrap_or_default();
        let mut out = Vec::with_capacity(data.len() + w.len() + 20);
        for n in [width, height, full.0, full.1, w.len() as u32] {
            out.extend(n.to_le_bytes());
        }
        out.extend(w);
        out.extend(data);
        Ok(Reply::Pixels(out))
    }
    fn cache_bytes(&self) -> u64 {
        fn size(p: &Path) -> u64 {
            fs::read_dir(p)
                .into_iter()
                .flatten()
                .flatten()
                .map(|e| match e.metadata() {
                    Ok(m) if m.is_dir() => size(&e.path()),
                    Ok(m) => m.len(),
                    _ => 0,
                })
                .sum()
        }
        self.scratches().iter().map(|d| size(d)).sum()
    }

    pub fn run(&self, c: Command) -> Result<Reply> {
        let done = || Ok(Reply::Json(Value::Null));
        match c {
            Command::Capabilities => {
                let (a, _) = self.thumbs.ask(None, Ask::Capabilities)?;
                let Answer::Capabilities(mut c) = a else {
                    return Err(FfError::WorkerCrashed);
                };
                c.version = self.places.version.clone();
                c.platform = std::env::consts::OS.into();
                to_json(c)
            }
            Command::PickFiles { many, kinds, any } => {
                let mut e: Vec<&str> = vec![];
                if kinds.is_empty() || kinds.contains(&Kind::Pdf) {
                    e.push("pdf");
                }
                if kinds.is_empty() || kinds.contains(&Kind::Image) {
                    e.extend(files::IMAGES);
                }
                if kinds.is_empty() || kinds.contains(&Kind::Document) {
                    e.extend(files::DOCUMENTS);
                }
                if kinds.is_empty() || kinds.contains(&Kind::Media) {
                    e.extend(ff_core::MEDIA_EXTENSIONS);
                }
                if kinds.contains(&Kind::File) {
                    e.extend(files::CERTIFICATES);
                    e.extend(files::DATA);
                    e.extend(files::ARCHIVES);
                }
                if any == Some(true) {
                    e.clear();
                }
                to_json(self.add(self.shell.pick_files(many, &e)))
            }
            Command::PickInputFolder { recursive } => to_json(
                self.shell
                    .pick_folder()
                    .map_or(vec![], |d| self.add_folder(&d, recursive)),
            ),
            Command::PickFolder => to_json(self.shell.pick_folder().map(|p| self.grant(Allowed::Folder(p)))),
            Command::PickSave { name } => to_json(
                self.shell
                    .pick_save(&ff_export::sanitise(&name))
                    .map(|p| self.grant(Allowed::File(p))),
            ),
            Command::PasteImage => {
                let Some((w, h, px)) = self.shell.clipboard_image() else {
                    return to_json(Vec::<OpenedFile>::new());
                };
                let img = image::RgbaImage::from_raw(w, h, px).ok_or_else(|| FfError::damaged("clipboard picture"))?;
                let dir = self.scratch.join(id());
                fs::create_dir(&dir)?;
                let p = dir.join("Pasted image.png");
                img.save(&p).map_err(|_| FfError::damaged("clipboard picture"))?;
                to_json(self.add(vec![p]))
            }
            Command::Inspect { handle, password } => {
                let mut f = self.file(&handle)?;
                if let Some(p) = password {
                    f.password = p;
                }
                let r = self.describe(&handle, &f);
                if r.error.is_none() {
                    if let Some(x) = self.lock().files.get_mut(&handle) {
                        x.password = f.password;
                    }
                }
                to_json(r)
            }
            Command::Forget { handles } => {
                let mut s = self.lock();
                for h in handles {
                    s.files.remove(&h);
                }
                done()
            }
            Command::Thumb { handle, max } => {
                self.pixels(self.briefly(handle, |input| self.thumbs.ask(None, Ask::Thumb { input, max }))?)
            }

            Command::Open { handle } => {
                let (s, a) = self.open_again(&handle)?;
                self.show(&s, a)
            }
            Command::Unsaved => to_json(self.recovery.list(&self.places.cache.join("work"))),
            Command::Recover { id } if self.recovery.has_draft(&id) => self.recover_draft(&id),
            Command::Recover { id } if self.recovery.has_review(&id) => self.recover_review(&id),
            Command::Recover { id } => self.recover(&id),
            Command::KeepReview {
                review,
                decisions,
                from,
            } => to_json(self.keep_review(&review, decisions, from.as_deref())?),
            Command::Markdown { ask } => self.markdown(ask),
            Command::RunTool {
                kind,
                handles,
                params,
                save_grant,
            } => {
                if kind == "devtools.cancelSheet" {
                    let mut job = self.sheet_job.lock().unwrap_or_else(|e| e.into_inner());
                    if let Some((id, cancelled)) = job.as_mut() {
                        if Some(id.as_str()) == params["job"].as_str() {
                            *cancelled = true;
                            self.sheets.cancel();
                            return Ok(Reply::Json(json!(true)));
                        }
                    }
                    return Ok(Reply::Json(json!(false)));
                }
                let mut refs = Vec::with_capacity(handles.len());
                for h in &handles {
                    refs.push(self.source(&JobInput {
                        handle: h.clone(),
                        revision: String::new(),
                    })?);
                }
                let inputs: Vec<Input> = refs.iter().map(Self::input).collect();
                let guards: Vec<(PathBuf, Identity)> =
                    refs.iter().map(|f| (f.path.clone(), f.identity.clone())).collect();
                let staged = save_grant.as_ref().map(|_| self.scratch.join(id()));
                let log_page = kind == "devtools.logPage";
                if log_page {
                    for (path, identity) in &guards {
                        identity.check(path)?;
                    }
                }
                let sheet = kind == "devtools.sheet";
                let worker = if sheet {
                    let grant = save_grant
                        .as_ref()
                        .ok_or_else(|| FfError::invalid("Choose a PDF destination."))?;
                    let mut job = self.sheet_job.lock().unwrap_or_else(|e| e.into_inner());
                    if job.is_some() {
                        return Err(FfError::invalid("Wait for the current label PDF to finish."));
                    }
                    *job = Some((grant.clone(), false));
                    &self.sheets
                } else if reads_whole_files(&kind) {
                    &self.compares
                } else {
                    &self.thumbs
                };
                let ask = Ask::RunTool {
                    kind,
                    inputs,
                    params,
                    out: staged.clone(),
                };
                let mut result = worker.ask(None, ask);
                if sheet {
                    let job = self.sheet_job.lock().unwrap_or_else(|e| e.into_inner()).take();
                    if matches!(job, Some((_, true))) {
                        result = Err(FfError::Cancelled);
                    }
                }
                if log_page && guards.iter().any(|(path, identity)| identity.check(path).is_err()) {
                    result = Err(FfError::InputChanged);
                }
                for f in &refs {
                    if f.copy {
                        let _ = fs::remove_file(&f.path);
                    }
                }
                let answer = match result {
                    Ok((Answer::Tool(val), _)) => Ok(val),
                    Ok(_) => Err(FfError::WorkerCrashed),
                    Err(e) => Err(e),
                };
                if let (Ok(val), Some(grant), Some(tmp)) = (&answer, &save_grant, &staged) {
                    let pub_res = (|| -> Result<()> {
                        let Allowed::File(to) = self.allowed(grant)? else {
                            return Err(FfError::invalid("choose a file name"));
                        };
                        keep_original(&to, &guards)?;
                        let dir = to.parent().unwrap_or(Path::new("."));
                        let name = to.file_name().unwrap_or_default().to_string_lossy();
                        publish(tmp, dir, &name, Conflict::Replace, &guards)?;
                        self.history.add(&[to], Visit::Saved);
                        Ok(())
                    })();
                    let _ = fs::remove_file(tmp);
                    pub_res?;
                    return Ok(Reply::Json(val.clone()));
                }
                if let Some(tmp) = staged {
                    let _ = fs::remove_file(tmp);
                }
                Ok(Reply::Json(answer?))
            }
            Command::PreviewRename { handles, rules } => {
                let paths: Vec<PathBuf> = handles
                    .iter()
                    .map(|h| self.file(h).map(|f| f.path))
                    .collect::<Result<_>>()?;
                to_json(ff_export::rename::preview(&paths, &rules)?)
            }
            Command::ApplyRename { handles, rules } => {
                let paths: Vec<PathBuf> = handles
                    .iter()
                    .map(|h| self.file(h).map(|f| f.path))
                    .collect::<Result<_>>()?;
                to_json(self.noting_rename(&paths, || ff_export::rename::apply(&paths, &rules))?)
            }
            Command::UndoRename { manifest } => {
                let paths: Vec<PathBuf> = manifest.entries.iter().map(|e| PathBuf::from(&e.to)).collect();
                to_json(self.noting_rename(&paths, || ff_export::rename::undo(&manifest))?)
            }
            Command::RestoredNames => {
                let told = std::mem::take(&mut *self.restored.lock().unwrap_or_else(|e| e.into_inner()));
                to_json(json!({ "restored": told.restored, "left": told.left }))
            }
            Command::OpenTransferManifest { handle } => self.open_transfer_manifest(&handle),
            Command::CompareFolders { left, right, options } => self.compare_folders(&left, &right, &options),
            Command::PlanSync { left, right, options } => self.plan_sync(&left, &right, &options),
            Command::ApplySync { plan_id } => self.apply_sync(&plan_id),
            Command::ArchiveSupport => self.archive_support(),
            Command::ListArchive { handle, password } => self.list_archive(&handle, password),
            Command::ExtractArchive {
                handle,
                destination,
                selected,
                password,
            } => self.extract_archive(&handle, &destination, &selected, password),
            Command::CreateArchive {
                handles,
                destination,
                format,
                password,
            } => self.create_archive(&handles, &destination, &format, password),
            Command::BuildTransferManifest { folder } => self.build_transfer_manifest(&folder),
            Command::SaveTransferManifest { destination, manifest } => {
                self.save_transfer_manifest(&destination, &manifest)
            }
            Command::ReviewTransfer {
                source,
                destination,
                manifest_handle,
                manifest,
                policy,
            } => self.review_transfer(&source, &destination, manifest_handle.as_deref(), &manifest, &policy),
            Command::ReceiveTransfer {
                source,
                destination,
                manifest_handle,
                manifest,
                policy,
                replacements,
            } => self.receive_transfer(
                &source,
                &destination,
                manifest_handle.as_deref(),
                &manifest,
                &policy,
                &replacements,
            ),
            Command::ForgetUnsaved { id } => {
                self.recovery.forget(&id)?;
                done()
            }
            Command::Close { session } => {
                self.recovery.drop(&session);
                if self.lock().sessions.remove(&session).is_some() && self.viewer.running() {
                    let _ = self.viewer.ask(None, Ask::Close { id: session });
                }
                done()
            }
            Command::Edit { session, op, extras } => {
                let d = self.editable(&session)?;
                let extras = self.further(&extras)?;
                let e = Edit { op, extras };
                let (a, _) = self.viewer.ask(
                    Some(&d),
                    Ask::Edit {
                        id: session.clone(),
                        edit: e.clone(),
                    },
                )?;
                if let Some(x) = self.lock().sessions.get_mut(&session) {
                    x.edits.truncate(x.at);
                    // The saved state was undone and replaced, so nothing on disk matches any more.
                    if x.saved_at > x.at {
                        x.saved_at = usize::MAX;
                    }
                    x.edits.push(e);
                    x.at += 1;
                    x.version += 1;
                }
                self.keep(&session);
                self.show(&session, a)
            }
            Command::Undo { session } => self.goto(&session, -1),
            Command::Redo { session } => self.goto(&session, 1),
            Command::Page { session, page } => match self
                .viewer
                .ask(Some(&self.doc(&session)?), Ask::Page { id: session, page })?
                .0
            {
                Answer::Page(p) => to_json(p),
                _ => Err(FfError::WorkerCrashed),
            },
            Command::ReadScan {
                session,
                page,
                languages,
            } => {
                let to = self.scratch.join(format!("{}.png", id()));
                let ask = Ask::Picture {
                    id: session.clone(),
                    page,
                    to: to.clone(),
                };
                let read = (|| {
                    let Answer::Resolution(dpi) = self.viewer.ask(Some(&self.doc(&session)?), ask)?.0 else {
                        return Err(FfError::WorkerCrashed);
                    };
                    let input = Input {
                        path: to.clone(),
                        name: "page.png".into(),
                        password: Secret::default(),
                    };
                    let ask = Ask::Recognise {
                        input,
                        page: 0,
                        languages,
                        profile: self.lock().settings.ocr_profile,
                        detect: false,
                        turn: Some(0),
                    };
                    match self.reader.ask(None, ask)?.0 {
                        Answer::Recognised(p) => Ok((p, dpi)),
                        _ => Err(FfError::WorkerCrashed),
                    }
                })();
                let _ = fs::remove_file(&to);
                let (mut p, dpi) = read?;
                // Pictures count as 300 dots per inch.
                let k = 300.0 / dpi;
                p.page = page;
                p.width *= k;
                p.height *= k;
                for w in &mut p.words {
                    let a = &mut w.area;
                    (a.x, a.y, a.w, a.h) = (a.x * k, a.y * k, a.w * k, a.h * k);
                }
                to_json(p)
            }
            Command::Linked { session, page, blocks } => match self
                .viewer
                .ask(
                    Some(&self.doc(&session)?),
                    Ask::Linked {
                        id: session,
                        page,
                        blocks,
                    },
                )?
                .0
            {
                Answer::Block(b) => to_json(b),
                _ => Err(FfError::WorkerCrashed),
            },
            Command::Tile {
                session,
                page,
                scale,
                x,
                y,
                w,
                h,
                draft,
                before,
            } => {
                let d = self.doc(&session)?;
                self.pixels(self.viewer.ask(
                    Some(&d),
                    Ask::Tile {
                        id: session,
                        page,
                        scale,
                        x,
                        y,
                        w,
                        h,
                        draft,
                        before,
                    },
                )?)
            }
            Command::Draft { session, op } => match self
                .viewer
                .ask(Some(&self.doc(&session)?), Ask::Draft { id: session, op })?
                .0
            {
                Answer::Draft(d) => to_json(d),
                Answer::Done => to_json(()),
                _ => Err(FfError::WorkerCrashed),
            },
            Command::Search {
                session,
                text,
                match_case,
                whole_word,
            } => match self
                .viewer
                .ask(
                    Some(&self.doc(&session)?),
                    Ask::Search {
                        id: session,
                        text,
                        case: match_case,
                        whole: whole_word,
                    },
                )?
                .0
            {
                Answer::Hits(h) => to_json(h),
                _ => Err(FfError::WorkerCrashed),
            },
            Command::Replacements { session, op } => match self
                .viewer
                .ask(Some(&self.doc(&session)?), Ask::Replacements { id: session, op })?
                .0
            {
                Answer::Replacements(r) => to_json(r),
                _ => Err(FfError::WorkerCrashed),
            },
            Command::Preview {
                session,
                steps,
                max,
                extras,
            } => {
                let extras = self.further(&extras)?;
                let d = self.doc(&session)?;
                self.pixels(self.viewer.ask(
                    Some(&d),
                    Ask::Preview {
                        id: session,
                        steps,
                        max,
                        extras,
                    },
                )?)
            }
            Command::FindPage { session } => {
                let d = self.doc(&session)?;
                match self.viewer.ask(Some(&d), Ask::FindPage { id: session })?.0 {
                    Answer::Corners(c) => to_json(c),
                    _ => Err(FfError::WorkerCrashed),
                }
            }
            Command::FindThings { handle } => {
                match self
                    .briefly(handle, |input| self.thumbs.ask(None, Ask::FindThings { input }))?
                    .0
                {
                    Answer::Outlines(o) => to_json(o),
                    _ => Err(FfError::WorkerCrashed),
                }
            }
            Command::Fonts => match self.thumbs.ask(None, Ask::Fonts)?.0 {
                Answer::Names(n) => to_json(n),
                _ => Err(FfError::WorkerCrashed),
            },
            Command::AddFont => to_json(self.add_font()?),
            Command::AddedFonts => to_json(self.added_fonts()),
            Command::RemoveFont { name } => {
                // Only names from the list, so nothing outside the folder can be meant.
                if !self.added_fonts().contains(&name) {
                    return Err(missing("font"));
                }
                fs::remove_file(self.fonts().join(&name))?;
                self.reload_fonts();
                done()
            }
            Command::AddTrusted => to_json(self.add_file(
                &["cer", "crt", "der", "pem"],
                &self.certificates(),
                |input| Ask::Certificate { input },
            )?),
            Command::Trusted => to_json(Self::files_in(&self.certificates())),
            Command::RemoveTrusted { name } => {
                if !Self::files_in(&self.certificates()).contains(&name) {
                    return Err(missing("certificate"));
                }
                fs::remove_file(self.certificates().join(&name))?;
                done()
            }
            Command::LookAtMedia { handle, ask } => {
                // Listening to a long file takes a while, so pictures and plans don't wait behind it.
                let helper = if matches!(ask, MediaAsk::Wave { .. }) {
                    &self.reader
                } else {
                    &self.thumbs
                };
                match self
                    .briefly(handle, |input| helper.ask(None, Ask::Media { input, look: ask }))?
                    .0
                {
                    Answer::Media(v) => Ok(Reply::Json(v)),
                    _ => Err(FfError::WorkerCrashed),
                }
            }
            Command::Hidden { handle } => {
                let ask = |input| self.thumbs.ask(None, Ask::Hidden { input });
                let r = match self.queue.output(&handle) {
                    Some(o) => ask(Input {
                        path: o.path,
                        name: o.name,
                        password: Secret::default(),
                    })?,
                    None => self.briefly(handle, ask)?,
                };
                match r.0 {
                    Answer::Hidden(h) => to_json(h),
                    _ => Err(FfError::WorkerCrashed),
                }
            }
            Command::Sensitive { handle, kinds, terms } => {
                let r = self.briefly(handle, |input| {
                    self.thumbs.ask(None, Ask::Sensitive { input, kinds, terms })
                })?;
                match r.0 {
                    Answer::Sensitive(h) => to_json(h),
                    _ => Err(FfError::WorkerCrashed),
                }
            }
            Command::SuggestFields { session, page } => {
                let d = self.doc(&session)?;
                match self.viewer.ask(Some(&d), Ask::SuggestFields { id: session, page })?.0 {
                    Answer::Suggested(f) => to_json(f),
                    _ => Err(FfError::WorkerCrashed),
                }
            }
            Command::PreviewData {
                form,
                data,
                map,
                name_by,
                sheet,
            } => {
                let r = self.briefly(form, |form| {
                    self.briefly(data, |data| {
                        let ask = Ask::PreviewData {
                            form,
                            data,
                            map,
                            name_by,
                            sheet,
                        };
                        self.thumbs.ask(None, ask)
                    })
                })?;
                match r.0 {
                    Answer::Data(d) => to_json(d),
                    _ => Err(FfError::WorkerCrashed),
                }
            }
            Command::Details { session, what } => match self
                .viewer
                .ask(Some(&self.doc(&session)?), Ask::Details { id: session, what })?
                .0
            {
                Answer::Details(d) => to_json(d),
                _ => Err(FfError::WorkerCrashed),
            },
            Command::SplitPlan { handle, rule } => {
                match self
                    .briefly(handle, |input| self.thumbs.ask(None, Ask::SplitPlan { input, rule }))?
                    .0
                {
                    Answer::Parts(p) => to_json(p),
                    _ => Err(FfError::WorkerCrashed),
                }
            }
            Command::Weigh { handle, with } => {
                match self
                    .briefly(handle, |input| self.thumbs.ask(None, Ask::Weigh { input, with }))?
                    .0
                {
                    Answer::Weighed(r) => to_json(r),
                    _ => Err(FfError::WorkerCrashed),
                }
            }
            Command::Printers => to_json(crate::print::Printing::system().printers()),
            Command::PrintFile {
                handle,
                printer,
                copies,
                sides,
                options,
            } => {
                let system = crate::print::Printing::system();
                self.briefly(handle, |i| system.send(&i.path, &printer, copies, sides, &options))?;
                done()
            }
            Command::PrinterDetails { printer } => to_json(crate::print::Printing::system().details(&printer)?),
            Command::Compare { left, right, options } => {
                let r = self.briefly(left, |left| {
                    self.briefly(right, |right| {
                        self.compares.ask(None, Ask::Compare { left, right, options })
                    })
                })?;
                match r.0 {
                    Answer::Differences(d) => to_json(d),
                    _ => Err(FfError::WorkerCrashed),
                }
            }
            Command::ComparePictures { left, right } => {
                let r = self.briefly(left, |left| {
                    self.briefly(right, |right| {
                        self.compares.ask(None, Ask::ComparePictures { left, right })
                    })
                })?;
                match r.0 {
                    Answer::PictureDifference(d) => to_json(d),
                    _ => Err(FfError::WorkerCrashed),
                }
            }
            Command::Check { handle } => to_json(self.check(handle)?),
            Command::CancelCheck { handle } => {
                let mut c = self.checking.lock().unwrap_or_else(|e| e.into_inner());
                if c.0 == handle {
                    self.checks.cancel();
                } else {
                    c.1.insert(handle);
                }
                done()
            }
            Command::Forecast { request } => to_json(self.forecast(&request)?),
            Command::Taken { handles, grant } => {
                let Allowed::Folder(d) = self.allowed(&grant)? else {
                    return Err(FfError::invalid("choose a folder"));
                };
                let names = handles.iter().filter_map(|h| self.queue.output(h)).map(|o| o.name);
                to_json(names.filter(|n| d.join(n).exists()).collect::<Vec<_>>())
            }
            Command::PlanNeeds { needs, sources } => to_json(needs.plan(&sources)),
            Command::Verify { handle, needs } => {
                let o = self.queue.output(&handle).ok_or_else(|| missing("result"))?;
                let input = Input {
                    path: o.path,
                    name: o.name,
                    password: Secret::default(),
                };
                let quality = o.facts.quality;
                match self.thumbs.ask(None, Ask::Verify { input, needs, quality })?.0 {
                    Answer::Verdicts(v) => to_json(v),
                    _ => Err(FfError::WorkerCrashed),
                }
            }
            Command::Languages => match self.reader.ask(None, Ask::Languages)?.0 {
                Answer::Languages(l) => to_json(l),
                _ => Err(FfError::WorkerCrashed),
            },
            Command::AddLanguages { folder } => {
                let paths = if folder {
                    self.shell.pick_folder().into_iter().collect()
                } else {
                    self.shell.pick_files(true, &["traineddata"])
                };
                if paths.is_empty() {
                    return to_json(Vec::<AddedModel>::new());
                }
                match self.reader.ask(None, Ask::AddModels { paths })?.0 {
                    Answer::Added(a) => to_json(a),
                    _ => Err(FfError::WorkerCrashed),
                }
            }
            Command::RemoveLanguage { id, tier } => {
                self.reader.ask(None, Ask::RemoveModel { id, tier })?;
                done()
            }
            Command::CheckLanguages => match self.reader.ask(None, Ask::CheckModels)?.0 {
                Answer::Models(m) => to_json(m),
                _ => Err(FfError::WorkerCrashed),
            },
            Command::Tables { handle, options } => {
                let ask = |input| Ask::Tables { input, options };
                match self.briefly(handle, |input| self.reader.ask(None, ask(input)))?.0 {
                    Answer::Tables(t) => to_json(t),
                    _ => Err(FfError::WorkerCrashed),
                }
            }
            Command::Scanners => match self.scan(&ScanAsk::List)? {
                ScanAnswer::List(l) => to_json(l),
                _ => Err(FfError::WorkerCrashed),
            },
            Command::ScannerAbilities { device } => match self.scan(&ScanAsk::Abilities(device))? {
                ScanAnswer::Abilities(a) => to_json(a),
                _ => Err(FfError::WorkerCrashed),
            },
            // The number of pages tells the interface how many events to wait for.
            Command::Scan { order } => {
                let before = self.scanned.load(Relaxed);
                match self.scan(&ScanAsk::Scan(order))? {
                    ScanAnswer::Done(None) => to_json(self.scanned.load(Relaxed) - before),
                    _ => Err(FfError::WorkerCrashed),
                }
            }
            Command::CancelScan => {
                self.scanning.cancel();
                done()
            }
            Command::Components => self.components(Ask::Components),
            Command::AddComponents { folder } => {
                let paths = if folder {
                    self.shell.pick_folder().into_iter().collect()
                } else {
                    self.shell.pick_files(true, &["bin", "spm", "onnx"])
                };
                if paths.is_empty() {
                    return to_json(Vec::<AddedModel>::new());
                }
                match self.reader.ask(None, Ask::AddComponents { paths })?.0 {
                    Answer::Added(a) => to_json(a),
                    _ => Err(FfError::WorkerCrashed),
                }
            }
            Command::RemoveComponent { id } => {
                self.reader.ask(None, Ask::RemoveComponent { id })?;
                done()
            }
            Command::CheckComponents => self.components(Ask::CheckComponents),
            Command::Recognise {
                handle,
                page,
                languages,
                profile,
                detect,
                turn,
            } => {
                let ask = |input| Ask::Recognise {
                    input,
                    page,
                    languages,
                    profile,
                    detect,
                    turn,
                };
                match self.briefly(handle, |input| self.reader.ask(None, ask(input)))?.0 {
                    Answer::Recognised(p) => to_json(p),
                    _ => Err(FfError::WorkerCrashed),
                }
            }
            Command::GuessLanguage { handle, page, prefer } => {
                let ask = |input| Ask::GuessLanguage { input, page, prefer };
                match self.briefly(handle, |input| self.reader.ask(None, ask(input)))?.0 {
                    Answer::Guess(g) => to_json(g),
                    _ => Err(FfError::WorkerCrashed),
                }
            }
            Command::SourceState { session } => self.source_state(&session),
            Command::SaveSession {
                session,
                grant,
                replace_original,
            } => self.save_session(&session, &grant, replace_original),

            Command::Start { request } => to_json(self.start(request)?),
            Command::Snapshot { job } => to_json(self.queue.snapshot(&job)?),
            Command::Cancel { job, item } => {
                self.queue.cancel(&job, item)?;
                done()
            }
            Command::Prioritize {
                job,
                first,
                item,
                before,
            } => {
                self.queue.prioritize(&job, item, first, before.as_deref())?;
                done()
            }
            Command::QueueOrder => to_json(self.queue.order()),
            Command::Unfinished => to_json(unfinished::list(&self.batches)),
            Command::Resume { id } => {
                let items = unfinished::rest(&self.batches, &id)?;
                let job = if items.is_empty() {
                    Value::Null
                } else {
                    json!(self.submit(items)?)
                };
                self.batches.forget(&id)?;
                Ok(Reply::Json(job))
            }
            Command::ForgetUnfinished { id } => {
                self.batches.forget(&id)?;
                done()
            }
            Command::PickTransfer { folder } => {
                let a = if folder {
                    self.shell.pick_folder().map(Allowed::Folder)
                } else {
                    Some(self.shell.pick_files(true, &[]))
                        .filter(|f| !f.is_empty())
                        .map(Allowed::Files)
                };
                to_json(a.map(|a| self.grant(a)))
            }
            Command::PlanTransfer { request } => {
                let (prepared, mut plan) = self.prepare(&request)?;
                if request.conflict == Conflict::Replace {
                    let token = id();
                    plan.review = Some(token.clone());
                    self.lock().replacement = Some((token, request, prepared));
                }
                to_json(plan)
            }
            Command::StartTransfer { mut request } => {
                let review = request.review.take();
                let prepared = if request.conflict == Conflict::Replace {
                    let mut state = self.lock();
                    let valid = state
                        .replacement
                        .as_ref()
                        .is_some_and(|(token, original, _)| review.as_ref() == Some(token) && *original == request);
                    if !valid {
                        return Err(FfError::invalid("review the files again before replacing copies"));
                    }
                    let prior = state.replacement.take().ok_or_else(|| missing("transfer review"))?.2;
                    drop(state);
                    let current = self.prepare(&request)?.0;
                    if prior != current {
                        return Err(FfError::invalid(
                            "the files changed. Check the list again before replacing copies",
                        ));
                    }
                    current
                } else {
                    self.prepare(&request)?.0
                };
                to_json(self.transfers.start(prepared)?)
            }
            Command::Transfers => to_json(self.transfers.list()),
            Command::TransferRows { id, from, count, only } => to_json(self.transfers.rows(&id, from, count, only)?),
            Command::PauseTransfer { id, on } => {
                self.transfers.pause(&id, on)?;
                done()
            }
            Command::CancelTransfer { id } => {
                self.transfers.cancel(&id)?;
                done()
            }
            Command::RetryTransfer { id, conflict } => {
                self.transfers.retry(&id, conflict)?;
                done()
            }
            Command::ForgetTransfer { id } => {
                self.transfers.forget(&id);
                done()
            }
            Command::SaveTransferReport { id, format } => {
                let text = self.transfers.report(&id, format)?;
                let ending = match format {
                    ListFormat::Csv => "csv",
                    ListFormat::Json => "json",
                    ListFormat::Markdown => "md",
                };
                let Some(to) = self.shell.pick_save(&format!("Copied files.{ending}")) else {
                    return to_json(false);
                };
                let part = self.scratch.join(ff_jobs::id());
                fs::write(&part, text)?;
                let name = to.file_name().unwrap_or_default().to_string_lossy().into_owned();
                // The dialog asked before it gave the name of a file that exists.
                let r = publish(
                    &part,
                    to.parent().unwrap_or(Path::new(".")),
                    &name,
                    Conflict::Replace,
                    &[],
                );
                let _ = fs::remove_file(&part);
                r?;
                to_json(true)
            }
            Command::InterruptedTransfers => to_json(self.transfers.interrupted()),
            Command::ResumeTransfer { id } => to_json(self.transfers.resume(&id)?),
            Command::ForgetInterrupted { id } => {
                self.transfers.forget_interrupted(&id)?;
                done()
            }
            Command::Scratch => to_json(self.scratch_place()),
            Command::ChooseScratch { usual } => to_json(self.choose_scratch(usual)?),
            Command::Pause { job, on } => {
                self.queue.pause(&job, on)?;
                done()
            }
            Command::Retry { job, conflict } => to_json(self.queue.retry(&job, conflict)?),
            Command::ForgetJob { job } => {
                self.queue.forget(&job);
                done()
            }
            Command::SaveDrafts {
                handles,
                grant,
                conflict,
            } => {
                let g = self.allowed(&grant)?;
                if handles.len() > 1 && matches!(g, Allowed::File(_)) {
                    return Err(FfError::invalid("choose a folder for several files"));
                }
                to_json(
                    handles
                        .into_iter()
                        .map(|h| match self.save_draft(&h, &g, conflict) {
                            Ok(f) => Saved {
                                handle: h,
                                file: Some(f),
                                error: None,
                            },
                            Err(e) => Saved {
                                handle: h,
                                file: None,
                                error: Some(e),
                            },
                        })
                        .collect::<Vec<_>>(),
                )
            }
            Command::ZipDrafts { handles, grant } => {
                self.zip(&handles, &grant)?;
                done()
            }
            Command::OpenOutput { handle } => {
                let o = self
                    .queue
                    .output(&handle)
                    .filter(|o| o.saved && o.path.is_file())
                    .ok_or_else(|| missing("file"))?;
                self.shell.open(&o.path)?;
                done()
            }
            Command::RevealOutput { handle } => {
                let o = self
                    .queue
                    .output(&handle)
                    .filter(|o| o.saved && o.path.is_file())
                    .ok_or_else(|| missing("file"))?;
                self.shell.reveal(&o.path)?;
                done()
            }
            Command::CopyOutput { handle, file } => {
                let o = self
                    .queue
                    .output(&handle)
                    .filter(|o| o.path.is_file())
                    .ok_or_else(|| missing("result"))?;
                if !file {
                    let input = Input {
                        path: o.path,
                        name: o.name,
                        password: Secret::default(),
                    };
                    let (Answer::Pixels { width, height, .. }, px) = self.thumbs.ask(None, Ask::Copied { input })?
                    else {
                        return Err(FfError::WorkerCrashed);
                    };
                    self.shell.copy_picture(width, height, px)?;
                    return done();
                }
                let mut path = o.path;
                if !o.saved {
                    // A draft has a name of its own and goes with its job, so what is copied is a file apart.
                    let dir = self.scratch.join(id());
                    fs::create_dir(&dir)?;
                    let own = dir.join(ff_export::sanitise(&o.name));
                    if fs::hard_link(&path, &own).is_err() {
                        fs::copy(&path, &own)?;
                    }
                    path = own;
                }
                self.shell.copy_file(&path)?;
                done()
            }
            Command::OpenWebsite => {
                self.shell.open_website()?;
                done()
            }
            Command::UseOutput { handle, keep } => {
                let mut o = self
                    .queue
                    .output(&handle)
                    .filter(|o| o.path.is_file())
                    .ok_or_else(|| missing("result"))?;
                if keep == Some(true) && !o.saved {
                    // Saving or forgetting the job removes its draft while a tab may still show it.
                    let own = self.scratch.join(id());
                    if fs::hard_link(&o.path, &own).is_err() {
                        fs::copy(&o.path, &own)?;
                    }
                    o.path = own;
                }
                let identity = o.input_identity()?;
                self.stage_seen(&handle, &o.path);
                let f = FileRef {
                    identity,
                    path: o.path,
                    name: o.name,
                    password: Secret::default(),
                    copy: false,
                    from: None,
                };
                let h = id();
                let r = OpenedFile {
                    handle: h.clone(),
                    revision: revision(&f.identity),
                    name: f.name.clone(),
                    bytes: f.identity.len,
                    info: None,
                    error: None,
                };
                self.lock().files.insert(h, f);
                to_json(r)
            }

            Command::MailWorkspace => to_json(self.mail()?.workspace()?),
            Command::MailNewProject { name, color } => to_json(self.mail()?.new_project(name, color)?),
            Command::MailUpdateProject { project } => to_json(self.mail()?.update_project(project)?),
            Command::MailDeleteProject { project } => {
                self.mail()?.delete_project(&project)?;
                done()
            }
            Command::MailStartProject { project } => to_json(self.mail()?.start_project(&project)?),
            Command::MailStopProject { project } => to_json(self.mail()?.stop_project(&project)?),
            Command::MailStartSmtp { project } => to_json(self.mail()?.start_smtp(&project)?),
            Command::MailStopSmtp { project } => to_json(self.mail()?.stop_smtp(&project)?),
            Command::MailStartApi { project } => to_json(self.mail()?.start_api(&project)?),
            Command::MailStopApi { project } => to_json(self.mail()?.stop_api(&project)?),
            Command::MailTestConnection { project } => to_json(self.mail()?.test_connection(&project)?),
            Command::MailTestApi { project } => to_json(self.mail()?.test_api_connection(&project)?),
            Command::MailSendSample { project, to } => to_json(self.mail()?.send_sample(&project, to)?),
            Command::MailInbox { project, query } => to_json(self.mail()?.inbox(&project, query)?),
            Command::MailMessage { project, id, mark_read } => {
                to_json(self.mail()?.message_with_options(&project, id, mark_read, false)?)
            }
            Command::MailInlineImages { project, id } => to_json(self.mail()?.inline_images(&project, id)?),
            Command::MailAttachmentPreview { project, id, index } => {
                to_json(self.mail()?.attachment_preview(&project, id, index)?)
            }
            Command::MailAttachmentPdfPage {
                project,
                id,
                index,
                page,
                max,
            } => {
                let (_name, _kind, bytes) = self.mail()?.attachment_bytes(&project, id, index)?;
                if bytes.len() > ff_mail::store::MAX_PDF_PREVIEW_BYTES {
                    return Err(FfError::invalid("PDF is larger than the 20 MiB preview limit."));
                }
                if !bytes.starts_with(b"%PDF-") {
                    return Err(FfError::invalid("The attachment does not appear to be a valid PDF."));
                }
                let staged = self.scratch.join(format!("mail-pdf-{}.pdf", self::id()));
                fs::write(&staged, &bytes)?;
                let max_px = if max == 0 { 1200 } else { max.clamp(200, 2000) } as f32;
                let input = Input {
                    path: staged.clone(),
                    name: format!("attachment-{index}.pdf"),
                    password: Secret::default(),
                };
                let result = (|| -> Result<serde_json::Value> {
                    let info_ans = self.thumbs.ask(None, Ask::Inspect { input: input.clone() })?.0;
                    let pdf_info = match info_ans {
                        Answer::Info {
                            info: Inspection::Pdf(pdf),
                            ..
                        } => pdf,
                        _ => return Err(FfError::invalid("Could not read PDF attachment metadata.")),
                    };
                    if pdf_info.encrypted {
                        return Err(FfError::invalid(
                            "Encrypted PDF attachments cannot be previewed. Use Save as… to open it.",
                        ));
                    }
                    let page_count = pdf_info.pages.len();
                    if page_count == 0 {
                        return Err(FfError::invalid("The PDF attachment has no pages."));
                    }
                    let target_page = (page as usize).min(page_count.saturating_sub(1));
                    let pw = pdf_info.pages[target_page].width.max(1.0);
                    let ph = pdf_info.pages[target_page].height.max(1.0);
                    let session_id = format!("mail-pdf-{}", self::id());
                    self.thumbs.ask(
                        None,
                        Ask::Open {
                            id: session_id.clone(),
                            input,
                            edits: vec![],
                            at: 0,
                        },
                    )?;
                    let scale = (max_px / pw.max(ph)).clamp(0.1, 4.0);
                    let w = (pw * scale).round().clamp(1.0, 2400.0) as u32;
                    let h = (ph * scale).round().clamp(1.0, 2400.0) as u32;
                    let rendered = self.thumbs.ask(
                        None,
                        Ask::Tile {
                            id: session_id.clone(),
                            page: target_page,
                            scale,
                            x: 0,
                            y: 0,
                            w,
                            h,
                            draft: false,
                            before: false,
                        },
                    );
                    let _ = self.thumbs.ask(None, Ask::Close { id: session_id });
                    let (ans, raw_pixels) = rendered?;
                    let (rw, rh) = match ans {
                        Answer::Pixels { width, height, .. } => (width, height),
                        _ => return Err(FfError::invalid("Could not render PDF attachment page.")),
                    };
                    let img = image::RgbaImage::from_raw(rw, rh, raw_pixels)
                        .ok_or_else(|| FfError::invalid("Could not encode rendered PDF page."))?;
                    let mut png = Vec::new();
                    let encoder = image::codecs::png::PngEncoder::new(&mut png);
                    image::ImageEncoder::write_image(encoder, img.as_raw(), rw, rh, image::ExtendedColorType::Rgba8)
                        .map_err(|_| FfError::invalid("Could not encode rendered PDF page."))?;
                    let data_url = ff_mail::store::png_data_url(&png);
                    let warning = if pdf_info.scripts > 0 || pdf_info.xfa {
                        Some(
                            "This PDF contains scripts or XFA forms. They are disabled during local preview."
                                .to_string(),
                        )
                    } else {
                        None
                    };
                    Ok(serde_json::json!({
                        "pageCount": page_count,
                        "page": target_page,
                        "width": rw,
                        "height": rh,
                        "dataUrl": data_url,
                        "warning": warning,
                    }))
                })();
                let _ = fs::remove_file(&staged);
                to_json(result?)
            }
            Command::MailCheckpoint { project } => to_json(self.mail()?.checkpoint(&project)?),
            Command::MailRetentionPreview {
                project,
                retention_days,
                max_messages,
                max_bytes,
                max_attempts,
                protect_starred,
            } => to_json(self.mail()?.retention_preview(
                &project,
                retention_days,
                max_messages,
                max_bytes,
                max_attempts,
                protect_starred,
            )?),
            Command::MailSetFlags {
                project,
                ids,
                read,
                starred,
                folder,
                add_tag,
                remove_tag,
            } => {
                self.mail()?.set_flags(
                    &project,
                    &ids,
                    ff_mail::MailFlags {
                        read,
                        starred,
                        folder,
                        add_tag,
                        remove_tag,
                    },
                )?;
                done()
            }
            Command::MailDeleteMessages { project, ids } => to_json(self.mail()?.delete_messages(&project, &ids)?),
            Command::MailClearInbox { project } => to_json(self.mail()?.clear_messages(&project)?),
            Command::MailClearAttempts { project } => to_json(self.mail()?.clear_attempts(&project)?),
            Command::MailAttempts { project, limit } => to_json(self.mail()?.attempts(&project, limit.unwrap_or(100))?),
            Command::MailSaveMessage { project, id } => {
                let bytes = self.mail()?.raw_bytes(&project, id)?;
                to_json(save_mail_bytes(
                    &self.shell,
                    &self.scratch,
                    &format!("message-{id}.eml"),
                    &bytes,
                )?)
            }
            Command::MailSaveAttachment { project, id, index } => {
                let (name, _kind, bytes) = self.mail()?.attachment_bytes(&project, id, index)?;
                to_json(save_mail_bytes(&self.shell, &self.scratch, &name, &bytes)?)
            }
            Command::MailImportMessages { project } => {
                self.mail()?.project(&project)?;
                let files = self.shell.pick_files(true, &["eml"]);
                let mut result = ff_mail::MailImportResult {
                    imported: 0,
                    skipped: 0,
                    failed: 0,
                    details: vec![],
                };
                for path in files {
                    let label = path
                        .file_name()
                        .and_then(|n| n.to_str())
                        .map(|s| s.chars().take(80).collect::<String>())
                        .unwrap_or_else(|| "file".into());
                    let meta = match fs::symlink_metadata(&path) {
                        Ok(m) => m,
                        Err(e) => {
                            result.failed += 1;
                            if result.details.len() < 50 {
                                result
                                    .details
                                    .push(format!("Failed {label}: could not read file ({e})."));
                            }
                            continue;
                        }
                    };
                    if !meta.is_file() {
                        result.skipped += 1;
                        if result.details.len() < 50 {
                            result.details.push(format!("Skipped {label}: not a regular file."));
                        }
                        continue;
                    }
                    if meta.len() > 50 << 20 {
                        result.skipped += 1;
                        if result.details.len() < 50 {
                            result
                                .details
                                .push(format!("Skipped {label}: exceeds the 50 MiB message limit."));
                        }
                        continue;
                    }
                    let bytes = match fs::read(&path) {
                        Ok(b) => b,
                        Err(e) => {
                            result.failed += 1;
                            if result.details.len() < 50 {
                                result
                                    .details
                                    .push(format!("Failed {label}: could not read file ({e})."));
                            }
                            continue;
                        }
                    };
                    match self.mail()?.import_eml(&project, &bytes, "local file") {
                        Ok(_) => result.imported += 1,
                        Err(e) => {
                            result.failed += 1;
                            if result.details.len() < 50 {
                                result.details.push(format!("Failed {label}: {e}."));
                            }
                        }
                    }
                }
                to_json(result)
            }
            Command::MailExportMbox { project } => {
                let p = self.mail()?.project(&project)?;
                let safe: String = ff_export::sanitise(&format!("{}-messages.mbox", p.name))
                    .chars()
                    .take(180)
                    .collect();
                let Some(to) = self.shell.pick_save(&safe) else {
                    return to_json(false);
                };
                let dir = to.parent().ok_or_else(|| FfError::invalid("choose a folder"))?;
                let file_name = to
                    .file_name()
                    .and_then(|n| n.to_str())
                    .ok_or_else(|| FfError::invalid("choose a file name"))?;
                let staged = self.scratch.join(id());
                let export_res = self.mail()?.export_mbox_to_path(&project, &staged);
                if let Err(e) = export_res {
                    let _ = fs::remove_file(&staged);
                    return Err(e);
                }
                let published = ff_export::publish(&staged, dir, file_name, Conflict::Replace, &[]);
                let _ = fs::remove_file(&staged);
                published?;
                to_json(true)
            }
            Command::MailCompare { project, left, right } => {
                to_json(self.mail()?.compare_messages(&project, left, right)?)
            }
            Command::MailDisableSimulations { project } => to_json(self.mail()?.disable_simulations(&project)?),

            Command::Settings => to_json(&self.lock().settings),
            Command::SetSettings { settings } => {
                settings.check()?;
                write(&self.config().join("settings.json"), &settings)?;
                self.queue.set_limit(settings.resource);
                if !settings.keep_unsaved {
                    self.recovery.clear_inactive(&self.places.cache.join("work"))?;
                    self.batches.end_all();
                }
                self.transfers
                    .keep_notes(settings.keep_unsaved.then(|| self.copies.clone()));
                self.history.keep(settings.keep_recents);
                self.lock().settings = settings.clone();
                self.shell.emit(Event::SettingsChanged(settings));
                done()
            }
            Command::Recipes => {
                let (recipes, damaged) = settings::recipes(self.config());
                to_json(RecipeList { recipes, damaged })
            }
            Command::SaveRecipe { name, recipe } => {
                recipe.validate()?;
                write(&settings::recipe_path(self.config(), &name)?, &recipe)?;
                done()
            }
            Command::DeleteRecipe { name } => {
                fs::remove_file(settings::recipe_path(self.config(), &name)?).map_err(|_| missing("recipe"))?;
                done()
            }
            Command::ImportRecipe => {
                let Some(p) = self.shell.pick_files(false, &["json"]).into_iter().next() else {
                    return done();
                };
                if fs::metadata(&p)?.len() > 1 << 20 {
                    return Err(FfError::invalid("the recipe is too large"));
                }
                let r = Recipe::parse(&fs::read_to_string(&p)?)?;
                let base = p.file_stem().unwrap_or_default().to_string_lossy().replace('.', " ");
                let mut name = base.clone();
                for k in 2.. {
                    if !settings::recipe_path(self.config(), &name)?.exists() {
                        break;
                    }
                    name = format!("{base} {k}");
                }
                write(&settings::recipe_path(self.config(), &name)?, &r)?;
                to_json(name)
            }
            Command::ExportRecipe { name } => {
                let r = self.recipe(&name)?;
                if let Some(p) = self.shell.pick_save(&format!("{name}.json")) {
                    write(&p, &r)?;
                }
                done()
            }
            Command::Watches => to_json(self.watches().iter().map(|w| w.show()).collect::<Vec<_>>()),
            Command::WatchStatuses => to_json(self.watch_statuses()),
            Command::RetryWatch { rule_id, file_name } => {
                self.retry_watch(&rule_id, &file_name)?;
                done()
            }
            Command::SaveWatch { rule } => {
                self.save_watch(rule)?;
                done()
            }
            Command::DeleteWatch { id } => {
                self.delete_watch(&id)?;
                done()
            }
            Command::History => to_json(self.history.list(|p| self.add(vec![p]).pop())),
            Command::ForgetHistory { id } => {
                self.history.forget(&id);
                done()
            }
            Command::ClearHistory => {
                self.history.clear();
                done()
            }
            Command::OpenFile { handle } => {
                let f = self.file(&handle)?;
                let kind = f.path.extension().unwrap_or_default().to_string_lossy().to_lowercase();
                // Only kinds that hold content, so nothing that runs can be started from here.
                if f.copy || !f.path.is_file() || !history::CONTENT.contains(&kind.as_str()) {
                    return Err(FfError::unsupported("opening this file from here"));
                }
                self.shell.open(&f.path)?;
                done()
            }
            Command::RevealFile { handle } => {
                let f = self.file(&handle)?;
                if f.copy || !f.path.is_file() {
                    return Err(missing("file"));
                }
                self.shell.reveal(&f.path)?;
                done()
            }
            Command::CacheBytes => to_json(self.cache_bytes()),
            Command::ClearCache => {
                if self.queue.active() > 0 {
                    return Err(FfError::invalid("wait for running tasks to finish"));
                }
                self.viewer.release();
                self.thumbs.release();
                self.writer.release();
                self.checks.release();
                self.compares.release();
                self.sheets.release();
                self.reader.release();
                let drafts = self.queue.drafts();
                let used: Vec<PathBuf> = {
                    let s = self.lock();
                    s.files
                        .values()
                        .map(|f| &f.path)
                        .chain(s.sessions.values().map(|x| &x.file.path))
                        .chain(
                            s.sessions
                                .values()
                                .flat_map(|x| x.edits.iter().flat_map(|e| e.extras.iter().map(|i| &i.path))),
                        )
                        .chain(&drafts)
                        .cloned()
                        .collect()
                };
                let dirs = self.scratches();
                for e in dirs.iter().filter_map(|d| fs::read_dir(d).ok()).flatten().flatten() {
                    let p = e.path();
                    if e.file_name() == "lock" || used.iter().any(|u| u.starts_with(&p)) {
                        continue;
                    }
                    let _ = if p.is_dir() {
                        fs::remove_dir_all(&p)
                    } else {
                        fs::remove_file(&p)
                    };
                }
                to_json(json!(self.cache_bytes()))
            }
            Command::ReleaseMemory => {
                self.viewer.release();
                self.thumbs.release();
                self.writer.release();
                self.checks.release();
                self.compares.release();
                self.sheets.release();
                self.reader.release();
                done()
            }
        }
    }
    /// Ends all work and removes private files.
    pub fn close(&self) {
        if let Some(mail) = &*self.mail.lock().unwrap_or_else(|e| e.into_inner()) {
            mail.stop_all();
        }
        self.transfers.close();
        self.queue.close();
        self.batches.end_all();
        self.viewer.end();
        self.thumbs.end();
        self.writer.end();
        self.recovery.end();
        self.checks.end();
        self.compares.end();
        self.sheets.end();
        self.reader.end();
        for d in self.scratches() {
            let _ = fs::remove_dir_all(&d);
            // What could not be removed at the start is free by now.
            d.parent().iter().for_each(|p| sweep(p));
            // Only goes when nobody else uses the folder that was made for this.
            let _ = d.parent().filter(|p| p.ends_with(CHOSEN)).map(fs::remove_dir);
        }
    }
}

impl Broker {
    pub(crate) fn media_grant(&self, h: &str) -> Option<(PathBuf, String)> {
        let f = self.file(h).ok()?;
        f.identity.check(&f.path).ok()?;
        Some((f.path, f.name))
    }
}
