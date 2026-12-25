//! Copies between folders and drives, one after another, with pauses, progress and a note that outlives a crash.
use crate::{id, Notes};
use ff_core::{recipe::Conflict, *};
use ff_export::{
    report,
    transfer::{self, copy_reviewed, Entry, Listing, Root, Step},
    Identity,
};
use serde::{Deserialize, Serialize};
use std::{
    collections::{HashMap, HashSet, VecDeque},
    path::{Path, PathBuf},
    sync::{Arc, Condvar, Mutex, MutexGuard},
    time::{Duration, Instant},
};

/// What the listener hears at most this often while bytes move.
const EVERY: Duration = Duration::from_millis(200);
/// Speed is the average of this time.
const LATELY: Duration = Duration::from_secs(5);
/// Failures to read or write in a row after which the drive is thought to be the cause.
const IN_A_ROW: usize = 3;

/// Where files come from, as the person chose them.
#[derive(Debug, Clone)]
pub enum From {
    Folder(PathBuf),
    Files(Vec<PathBuf>),
}
/// A transfer that was listed and can begin.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Prepared {
    replacements: HashMap<usize, transfer::Replacement>,
    from: Option<Root>,
    to: Root,
    list: Vec<Entry>,
    left_out: Vec<LeftOut>,
    left_out_count: usize,
    remove: bool,
    conflict: Conflict,
}

#[derive(Serialize, Deserialize)]
struct Note {
    from: Option<Root>,
    to: Root,
    entries: Vec<Entry>,
    conflict: Conflict,
    remove: bool,
}
/// One step of the work on a file.
#[derive(Serialize, Deserialize)]
#[serde(tag = "s", rename_all = "lowercase")]
enum Line {
    Begun {
        i: usize,
        hidden: PathBuf,
    },
    Over {
        i: usize,
        state: FileState,
        #[serde(default)]
        saved: Option<PathBuf>,
        #[serde(default)]
        digest: Option<String>,
    },
}

struct Row {
    state: FileState,
    saved: Option<PathBuf>,
    digest: Option<String>,
    error: Option<FfError>,
}
impl Row {
    fn new() -> Self {
        Self {
            state: FileState::Waiting,
            saved: None,
            digest: None,
            error: None,
        }
    }
}
/// Bytes and the time they took, to tell the speed and the time left.
#[derive(Default)]
struct Meter {
    /// Written and read back so far, with the seconds spent on each.
    wrote: (u64, f64),
    read: (u64, f64),
    recent: VecDeque<(Instant, u64)>,
    last: Option<Instant>,
}
impl Meter {
    fn rest(&mut self) {
        (self.last, self.recent) = (None, VecDeque::new());
    }
    fn add(&mut self, step: Step, n: u64) {
        let now = Instant::now();
        let spent = self.last.map_or(0.0, |l| (now - l).as_secs_f64());
        self.last = Some(now);
        let to = if step == Step::Copy {
            &mut self.wrote
        } else {
            &mut self.read
        };
        (to.0, to.1) = (to.0 + n, to.1 + spent);
        if step == Step::Copy {
            self.recent.push_back((now, n));
        }
        while self.recent.front().is_some_and(|r| now - r.0 > LATELY) {
            self.recent.pop_front();
        }
    }
    fn speed(&self) -> Option<u64> {
        let (first, last) = (self.recent.front()?, self.recent.back()?);
        let t = (last.0 - first.0).as_secs_f64();
        // The bytes of the first piece came before the time that is measured.
        (t >= 0.5).then(|| (self.recent.iter().skip(1).map(|r| r.1).sum::<u64>() as f64 / t) as u64)
    }
    /// Seconds for the bytes that still have to be written and read back. Only told after both were seen.
    fn left(&self, copy: u64, check: u64) -> Option<u32> {
        let ((w, wt), (r, rt)) = (self.wrote, self.read);
        if wt + rt < 3.0 || w == 0 || r == 0 {
            return None;
        }
        Some((copy as f64 * wt / w as f64 + check as f64 * rt / r as f64).ceil() as u32)
    }
}
struct Run {
    replacements: HashMap<usize, transfer::Replacement>,
    from: Option<Root>,
    from_name: String,
    to: Root,
    entries: Arc<Vec<Entry>>,
    rows: Vec<Row>,
    left_out: Vec<LeftOut>,
    left_out_count: usize,
    conflict: Conflict,
    remove: bool,
    bytes: u64,
    state: TransferState,
    why: Option<FfError>,
    paused: bool,
    cancelled: bool,
    current: Option<usize>,
    /// Bytes of files that are over, and of the present file written and read back.
    over: u64,
    now: (u64, u64),
    done: usize,
    failed: usize,
    skipped: usize,
    meter: Meter,
    written: HashSet<(u64, u64)>,
    /// Partial copies on a drive that went away before they could be removed.
    partial: Vec<PathBuf>,
    told: Option<Instant>,
}
impl Run {
    fn status(&self, id: &str) -> TransferStatus {
        let rest = self.bytes.saturating_sub(self.over);
        let moving = self.state == TransferState::Running;
        TransferStatus {
            id: id.into(),
            from: self.from_name.clone(),
            to: self.to.name(),
            remove: self.remove,
            state: self.state,
            why: self.why.clone(),
            files: self.entries.len(),
            bytes: self.bytes,
            done: self.done,
            failed: self.failed,
            skipped: self.skipped,
            copied_bytes: self.over + self.now.0,
            left_out: self.left_out_count,
            current: self.current.map(|i| self.entries[i].shown()),
            speed: self.meter.speed().filter(|_| moving),
            left: self
                .meter
                .left(rest.saturating_sub(self.now.0), rest.saturating_sub(self.now.1))
                .filter(|_| moving),
        }
    }
    fn row(&self, i: usize) -> TransferRow {
        let (e, r) = (&self.entries[i], &self.rows[i]);
        TransferRow {
            name: e.shown(),
            bytes: e.identity.len,
            state: r.state,
            saved: r
                .saved
                .as_ref()
                .filter(|s| **s != e.to)
                .and_then(|s| s.file_name())
                .map(|n| n.to_string_lossy().into_owned()),
            digest: r.digest.clone(),
            error: r.error.clone(),
        }
    }
    fn end_row(&mut self, i: usize, row: Row) {
        self.done += 1;
        self.failed += (row.state == FileState::Failed) as usize;
        self.skipped += (row.state == FileState::Skipped) as usize;
        self.over += self.entries[i].identity.len;
        self.rows[i] = row;
        (self.current, self.now) = (None, (0, 0));
    }
    /// Puts files back that may be tried again.
    fn again(&mut self, i: usize) {
        if self.rows[i].state.finished() {
            self.done -= 1;
            self.failed -= (self.rows[i].state == FileState::Failed) as usize;
            self.skipped -= (self.rows[i].state == FileState::Skipped) as usize;
            self.over -= self.entries[i].identity.len;
        }
        self.rows[i] = Row::new();
        (self.current, self.now) = (None, (0, 0));
    }
}
#[derive(Default)]
struct State {
    runs: HashMap<String, Run>,
    /// The transfer whose turn it is. Drives are quicker with one at a time.
    turn: Option<String>,
    /// Transfers with a thread, in the order they began.
    waiting: VecDeque<String>,
    closed: bool,
}
impl State {
    /// Takes the turn when it is free and nobody who isn't paused waits longer.
    fn take_turn(&mut self, id: &str) -> bool {
        if self.turn.as_deref() == Some(id) {
            return true;
        }
        let first = self
            .waiting
            .iter()
            .find(|w| self.runs.get(*w).is_some_and(|r| !r.paused));
        if self.turn.is_none() && first.is_some_and(|f| f == id) {
            self.turn = Some(id.into());
            return true;
        }
        false
    }
    fn give_turn(&mut self, id: &str) {
        if self.turn.as_deref() == Some(id) {
            self.turn = None;
        }
    }
}
type Listener = Box<dyn Fn(TransferStatus) + Send + Sync>;
struct Inner {
    state: Mutex<State>,
    wake: Condvar,
    listen: Listener,
    /// `None` when nothing may be written down, as somebody can choose.
    notes: Mutex<Option<Notes>>,
}
#[derive(Clone)]
pub struct Transfers(Arc<Inner>);

fn unknown() -> FfError {
    FfError::invalid("the transfer no longer exists")
}

/// Lists what would be copied and what stands in the way. Nothing is written.
pub fn prepare(
    from: &From,
    to: &Path,
    conflict: Conflict,
    remove: bool,
    hidden: bool,
) -> Result<(Prepared, TransferPlan)> {
    let to = Root::new(to)?;
    let (root, list) = match from {
        From::Folder(f) => {
            let root = Root::new(f)?;
            transfer::check_places(&root, &to)?;
            let list = transfer::list_folder(&root, hidden)?;
            (Some(root), list)
        }
        From::Files(f) => (None, transfer::list_files(f)?),
    };
    let Listing {
        entries,
        left_out,
        left_out_count,
    } = list;
    let mut plan = TransferPlan {
        files: entries.len(),
        left_out: left_out.clone(),
        left_out_count,
        free: ff_export::disk::free(&to.path),
        ..Default::default()
    };
    let mut replacements = HashMap::new();
    for (i, e) in entries.iter().enumerate() {
        plan.bytes += e.identity.len;
        let existing = std::fs::symlink_metadata(to.path.join(&e.to));
        if let Ok(m) = &existing {
            plan.conflicts.push(transfer::shown(&e.to));
            if conflict == Conflict::Replace && m.is_file() {
                replacements.insert(i, transfer::replacement(&to, &e.to)?);
            }
        }
        match existing {
            Ok(m) if m.is_file() && m.len() == e.identity.len => plan.present += 1,
            Ok(_) => {
                plan.taken += 1;
                plan.needed += if conflict == Conflict::Skip { 0 } else { e.identity.len };
            }
            Err(_) => plan.needed += e.identity.len,
        }
    }
    let p = Prepared {
        replacements,
        from: root,
        to,
        list: entries,
        left_out,
        left_out_count,
        remove,
        conflict,
    };
    Ok((p, plan))
}

impl Transfers {
    pub fn new(notes: Option<Notes>, listen: Listener) -> Self {
        Self(Arc::new(Inner {
            state: Mutex::default(),
            wake: Condvar::new(),
            listen,
            notes: Mutex::new(notes),
        }))
    }
    /// Whether what is copied may be noted from now on.
    pub fn keep_notes(&self, notes: Option<Notes>) {
        if notes.is_none() {
            let ids: Vec<String> = self.0.lock().runs.keys().cloned().collect();
            ids.iter().for_each(|i| self.0.end_note(i));
        }
        *self.0.notes.lock().unwrap_or_else(|e| e.into_inner()) = notes;
    }

    pub fn start(&self, p: Prepared) -> Result<String> {
        if p.list.is_empty() {
            return Err(FfError::invalid("there are no files to copy here"));
        }
        let needed: u64 = p
            .list
            .iter()
            .filter(|e| std::fs::symlink_metadata(p.to.path.join(&e.to)).is_err())
            .map(|e| e.identity.len)
            .sum();
        ff_export::disk::room(&p.to.path, needed, false)?;
        let rows = p.list.iter().map(|_| Row::new()).collect();
        self.begin(p, rows, None)
    }
    fn begin(&self, p: Prepared, rows: Vec<Row>, recovery: Option<&Notes>) -> Result<String> {
        let id = id();
        let note = Note {
            from: p.from.clone(),
            to: p.to.clone(),
            entries: p.list,
            conflict: p.conflict,
            remove: p.remove,
        };
        if let Some(n) = recovery {
            // Do not discard the old checkpoint until the replacement and its progress are durable.
            let lines = rows
                .iter()
                .enumerate()
                .filter(|(_, row)| row.state.finished())
                .map(|(i, row)| Line::Over {
                    i,
                    state: row.state,
                    saved: row.saved.clone(),
                    digest: row.digest.clone(),
                });
            if let Err(e) = n.begin(&id, &note).and_then(|()| n.checkpoint(&id, lines)) {
                n.end(&id);
                return Err(e);
            }
        } else if let Some(n) = self.0.notes() {
            // A copy is just as safe without the note, for example when a name can't be written down.
            if n.begin(&id, &note).is_err() {
                n.end(&id);
            }
        }
        let mut run = Run {
            replacements: p.replacements,
            from_name: p.from.as_ref().map_or_else(|| "Chosen files".into(), Root::name),
            from: p.from,
            to: p.to,
            bytes: note.entries.iter().map(|e| e.identity.len).sum(),
            entries: Arc::new(note.entries),
            rows: vec![],
            left_out: p.left_out,
            left_out_count: p.left_out_count,
            conflict: p.conflict,
            remove: p.remove,
            state: TransferState::Waiting,
            why: None,
            paused: false,
            cancelled: false,
            current: None,
            over: 0,
            now: (0, 0),
            done: 0,
            failed: 0,
            skipped: 0,
            meter: Meter::default(),
            written: HashSet::new(),
            partial: vec![],
            told: None,
        };
        run.rows = run.entries.iter().map(|_| Row::new()).collect();
        for (i, row) in rows.into_iter().enumerate() {
            if row.state.finished() {
                run.end_row(i, row);
            }
        }
        self.0.lock().runs.insert(id.clone(), run);
        self.0.clone().spawn(&id);
        Ok(id)
    }

    pub fn list(&self) -> Vec<TransferStatus> {
        let s = self.0.lock();
        s.runs.iter().map(|(id, r)| r.status(id)).collect()
    }
    pub fn status(&self, id: &str) -> Result<TransferStatus> {
        self.0.lock().runs.get(id).map(|r| r.status(id)).ok_or_else(unknown)
    }
    /// Part of the list of files; `only` picks those that need attention.
    pub fn rows(&self, id: &str, from: usize, count: usize, only: bool) -> Result<Vec<TransferRow>> {
        let s = self.0.lock();
        let r = s.runs.get(id).ok_or_else(unknown)?;
        let wanted = |i: &usize| {
            !only
                || matches!(
                    r.rows[*i].state,
                    FileState::Failed | FileState::Skipped | FileState::Kept
                )
        };
        let picked = (0..r.rows.len()).filter(wanted).skip(from).take(count.min(1000));
        Ok(picked.map(|i| r.row(i)).collect())
    }
    /// Pauses inside a file too. It goes on with the next byte while the application stays open.
    pub fn pause(&self, id: &str, on: bool) -> Result<()> {
        let mut s = self.0.lock();
        let r = s.runs.get_mut(id).ok_or_else(unknown)?;
        if !matches!(
            r.state,
            TransferState::Waiting | TransferState::Running | TransferState::Paused
        ) {
            return Ok(());
        }
        r.paused = on;
        r.state = if on {
            TransferState::Paused
        } else {
            TransferState::Waiting
        };
        drop(s);
        self.0.wake.notify_all();
        self.0.tell(id);
        Ok(())
    }
    /// Files that are copied stay. The one that is being written is thrown away.
    pub fn cancel(&self, id: &str) -> Result<()> {
        let mut s = self.0.lock();
        let r = s.runs.get_mut(id).ok_or_else(unknown)?;
        if r.state.finished() {
            return Ok(());
        }
        r.cancelled = true;
        r.state = if r.state == TransferState::Halted {
            TransferState::Cancelled
        } else {
            TransferState::Stopping
        };
        if r.state.finished() {
            self.0.end_note(id);
        }
        drop(s);
        self.0.wake.notify_all();
        self.0.tell(id);
        Ok(())
    }
    /// Goes on after a drive was connected again or space was made, and tries failed files once more.
    pub fn retry(&self, id: &str, conflict: Option<Conflict>) -> Result<()> {
        let mut s = self.0.lock();
        let r = s.runs.get_mut(id).ok_or_else(unknown)?;
        if !matches!(
            r.state,
            TransferState::Halted | TransferState::Failed | TransferState::Cancelled
        ) {
            return Ok(());
        }
        let last = r.rows.iter().filter_map(|x| x.saved.as_ref().zip(Some(x))).next_back();
        let last = last.map(|(p, _)| p.clone());
        renew(&mut r.from, &mut r.to, last.as_deref())?;
        for h in std::mem::take(&mut r.partial) {
            transfer::clear_staged(&r.to, &h);
        }
        r.replacements.clear();
        r.conflict = match conflict.unwrap_or(r.conflict) {
            Conflict::Replace => Conflict::Ask,
            policy => policy,
        };
        let mut entries = (*r.entries).clone();
        for (i, e) in entries.iter_mut().enumerate() {
            let state = r.rows[i].state;
            if state == FileState::Failed || state == FileState::Skipped && conflict.is_some() || !state.finished() {
                r.again(i);
                recognise(e);
            }
        }
        r.entries = Arc::new(entries);
        (r.cancelled, r.paused, r.why, r.state) = (false, false, None, TransferState::Waiting);
        r.meter = Meter::default();
        drop(s);
        self.0.clone().spawn(id);
        self.0.tell(id);
        Ok(())
    }
    pub fn forget(&self, id: &str) {
        let mut s = self.0.lock();
        let over = |r: &Run| r.state.finished() || r.state == TransferState::Halted;
        if s.runs.get(id).is_some_and(over) {
            s.runs.remove(id);
            drop(s);
            self.0.end_note(id);
        }
    }
    pub fn report(&self, id: &str, format: ListFormat) -> Result<String> {
        let s = self.0.lock();
        let r = s.runs.get(id).ok_or_else(unknown)?;
        let rows: Vec<_> = (0..r.rows.len()).map(|i| r.row(i)).collect();
        let (left, unnamed) = (r.left_out.clone(), r.left_out_count - r.left_out.len());
        drop(s);
        Ok(report::write(format, &rows, &left, unnamed))
    }
    /// Files that still have to be copied, in all transfers that go on.
    pub fn active(&self) -> usize {
        let s = self.0.lock();
        let open = |r: &&Run| !r.state.finished() && r.state != TransferState::Halted;
        s.runs.values().filter(open).map(|r| r.entries.len() - r.done).sum()
    }
    /// Whether everything that could go on is paused. `None` when there is nothing.
    pub fn paused(&self) -> Option<bool> {
        let s = self.0.lock();
        let mut open = s
            .runs
            .values()
            .filter(|r| !r.state.finished() && r.state != TransferState::Halted)
            .peekable();
        open.peek()?;
        Some(open.all(|r| r.paused))
    }
    fn ids(&self) -> Vec<String> {
        self.0.lock().runs.keys().cloned().collect()
    }
    pub fn pause_all(&self, on: bool) {
        for i in self.ids() {
            let _ = self.pause(&i, on);
        }
    }
    pub fn cancel_all(&self) {
        for i in self.ids() {
            if self.status(&i).is_ok_and(|s| s.state != TransferState::Halted) {
                let _ = self.cancel(&i);
            }
        }
    }

    // ---- after the end of the application ----
    pub fn interrupted(&self) -> Vec<Interrupted> {
        let Some(n) = self.0.notes() else { return vec![] };
        n.left()
            .into_iter()
            .filter_map(|id| {
                let (note, lines): (Note, Vec<Line>) = n.read(&id).ok()?;
                let over: HashSet<usize> = lines
                    .iter()
                    .filter_map(|l| match l {
                        Line::Over { i, .. } => Some(*i),
                        _ => None,
                    })
                    .collect();
                Some(Interrupted {
                    id,
                    from: note.from.as_ref().map_or_else(|| "Chosen files".into(), Root::name),
                    to: note.to.name(),
                    files: note.entries.len(),
                    done: over.len(),
                })
            })
            .collect()
    }
    /// Goes on with files that were not over. One that was being written begins again.
    pub fn resume(&self, id: &str) -> Result<String> {
        let n = self.0.notes().ok_or_else(unknown)?;
        let (note, lines): (Note, Vec<Line>) = n.read(id)?;
        let (mut from, mut to, mut entries) = (note.from, note.to, note.entries);
        let mut rows: Vec<Row> = entries.iter().map(|_| Row::new()).collect();
        let (mut begun, mut last) = (vec![], None);
        for l in lines {
            match l {
                Line::Begun { i, hidden } if i < rows.len() => begun.push(hidden),
                Line::Over {
                    i,
                    state,
                    saved,
                    digest,
                } if i < rows.len() && state.finished() && state != FileState::Failed => {
                    if saved.is_some() {
                        last.clone_from(&saved);
                    }
                    rows[i] = Row {
                        state,
                        saved,
                        digest,
                        error: None,
                    };
                }
                _ => {}
            }
        }
        renew(&mut from, &mut to, last.as_deref())?;
        for h in begun {
            transfer::clear_staged(&to, &h);
        }
        for (e, r) in entries.iter_mut().zip(&rows) {
            if !r.state.finished() {
                recognise(e);
            }
        }
        let started = self.begin(
            Prepared {
                replacements: HashMap::new(),
                from,
                to,
                list: entries,
                left_out: vec![],
                left_out_count: 0,
                remove: note.remove,
                conflict: if note.conflict == Conflict::Replace {
                    Conflict::Ask
                } else {
                    note.conflict
                },
            },
            rows,
            Some(&n),
        )?;
        n.forget(id)?;
        Ok(started)
    }
    pub fn forget_interrupted(&self, id: &str) -> Result<()> {
        let n = self.0.notes().ok_or_else(unknown)?;
        if let Ok((note, lines)) = n.read::<Note, Line>(id) {
            for l in lines {
                if let Line::Begun { hidden, .. } = l {
                    if note.to.check().is_ok() {
                        transfer::clear_staged(&note.to, &hidden);
                    }
                }
            }
        }
        n.forget(id)
    }
    /// Ends the work on files. Transfers that weren't over can go on after the next start.
    pub fn close(&self) {
        self.0.lock().closed = true;
        self.0.wake.notify_all();
        let end = Instant::now() + Duration::from_secs(5);
        let mut s = self.0.lock();
        while !s.waiting.is_empty() && Instant::now() < end {
            s = self
                .0
                .wake
                .wait_timeout(s, Duration::from_millis(50))
                .unwrap_or_else(|e| e.into_inner())
                .0;
        }
        let over: Vec<String> = s
            .runs
            .iter()
            .filter(|(_, r)| r.state.finished())
            .map(|(i, _)| i.clone())
            .collect();
        drop(s);
        over.iter().for_each(|i| self.0.end_note(i));
    }
}

/// Accepts both folders again. A drive gets another number when it is connected again, so then the last copy must
/// be there: a folder that a missing drive leaves behind would otherwise fill the wrong disk.
fn renew(from: &mut Option<Root>, to: &mut Root, last: Option<&Path>) -> Result<()> {
    if to.check().is_err() {
        let known = last.is_some_and(|l| std::fs::symlink_metadata(to.path.join(l)).is_ok_and(|m| m.is_file()));
        if !known {
            return Err(FfError::invalid(
                "the destination isn’t connected, or it is another drive; connect it again or start a new transfer",
            ));
        }
        to.renew()?;
    }
    if let Some(f) = from {
        if f.check().is_err() {
            f.renew()?;
        }
    }
    Ok(())
}
/// Files of a drive get other numbers when it is connected again. Length and time still have to be the same.
fn recognise(e: &mut Entry) {
    if let Ok(now) = Identity::of(&e.root.join(&e.rel)) {
        if now.looks_like(&e.identity) {
            e.identity = now;
        }
    }
}

/// How the work on one file ended.
enum After {
    Next,
    /// Every other file would meet the same.
    Halt(FfError),
    Stop,
}
impl Inner {
    fn lock(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(|e| e.into_inner())
    }
    fn notes(&self) -> Option<Notes> {
        self.notes.lock().unwrap_or_else(|e| e.into_inner()).clone()
    }
    fn end_note(&self, id: &str) {
        if let Some(n) = self.notes() {
            n.end(id);
        }
    }
    fn note_over(&self, id: &str, i: usize, r: &Row) {
        if let Some(n) = self.notes() {
            let (state, saved, digest) = (r.state, r.saved.clone(), r.digest.clone());
            n.add(
                id,
                &Line::Over {
                    i,
                    state,
                    saved,
                    digest,
                },
            );
        }
    }
    fn tell(&self, id: &str) {
        let mut s = self.lock();
        let Some(r) = s.runs.get_mut(id) else { return };
        r.told = Some(Instant::now());
        let v = r.status(id);
        drop(s);
        (self.listen)(v);
    }

    fn spawn(self: Arc<Self>, id: &str) {
        self.lock().waiting.push_back(id.into());
        let id = id.to_owned();
        std::thread::spawn(move || self.go(&id));
    }

    /// Returns once this transfer may work, or says that it has to end.
    fn permission(&self, id: &str) -> Result<()> {
        let mut s = self.lock();
        let mut rested = false;
        loop {
            if s.closed {
                return Err(FfError::Cancelled);
            }
            let Some(r) = s.runs.get_mut(id) else {
                return Err(FfError::Cancelled);
            };
            if r.cancelled {
                return Err(FfError::Cancelled);
            }
            let paused = r.paused;
            if paused {
                s.give_turn(id);
                self.wake.notify_all();
            } else if s.take_turn(id) {
                if let Some(r) = s.runs.get_mut(id) {
                    let change = r.state != TransferState::Running;
                    r.state = TransferState::Running;
                    if rested {
                        r.meter.rest();
                    }
                    drop(s);
                    if change {
                        self.tell(id);
                    }
                }
                return Ok(());
            }
            rested = true;
            // Notified on every change; the time limit only guards against a missed one.
            s = self
                .wake
                .wait_timeout(s, Duration::from_secs(1))
                .unwrap_or_else(|e| e.into_inner())
                .0;
        }
    }

    fn go(&self, id: &str) {
        let count = self.lock().runs.get(id).map_or(0, |r| r.entries.len());
        let mut unlucky: Vec<usize> = vec![];
        let mut end = None;
        for i in 0..count {
            // Saved paths are hints. Recheck even same-length copies, outside the queue lock.
            let previous = {
                let s = self.lock();
                let Some(run) = s.runs.get(id) else { return };
                let row = &run.rows[i];
                if row.state == FileState::Skipped {
                    continue;
                }
                row.saved
                    .clone()
                    .zip(row.digest.clone())
                    .map(|(rel, digest)| (run.to.clone(), rel, digest))
            };
            if let Some((root, rel, digest)) = previous {
                let result = self
                    .permission(id)
                    .and_then(|()| transfer::verify_saved(&root, &rel, &digest, &mut |_| self.permission(id)));
                let mut s = self.lock();
                let Some(run) = s.runs.get_mut(id) else { return };
                match result {
                    Ok(identity) => {
                        run.written.extend(identity.file_key());
                        continue;
                    }
                    Err(FfError::Cancelled) => {
                        end = Some((TransferState::Cancelled, None));
                        break;
                    }
                    Err(_) => run.again(i),
                }
            }
            match self.file(id, i, &mut unlucky) {
                After::Next => {}
                After::Halt(e) => {
                    end = Some((TransferState::Halted, Some(e)));
                    break;
                }
                After::Stop => {
                    end = Some((TransferState::Cancelled, None));
                    break;
                }
            }
        }
        let mut s = self.lock();
        // Together with the new state, because after that somebody may start it again.
        s.waiting.retain(|w| w != id);
        s.give_turn(id);
        self.wake.notify_all();
        // Closing is no cancelling: the note stays, and the rest can be done after the next start.
        let closed = s.closed;
        let Some(r) = s.runs.get_mut(id) else { return };
        if closed && !r.cancelled && end.is_some() {
            return;
        }
        (r.state, r.why) = end.unwrap_or(if r.failed > 0 {
            (TransferState::Failed, None)
        } else {
            (TransferState::Completed, None)
        });
        if r.state == TransferState::Halted && r.cancelled {
            r.state = TransferState::Cancelled;
        }
        let over = matches!(r.state, TransferState::Completed | TransferState::Cancelled);
        if over {
            // Before anybody can see the end, so finished work is never offered as interrupted.
            self.end_note(id);
        }
        drop(s);
        self.tell(id);
    }

    fn file(&self, id: &str, i: usize, unlucky: &mut Vec<usize>) -> After {
        if self.permission(id).is_err() {
            return After::Stop;
        }
        let (entries, to, conflict, remove, written, approved) = {
            let mut s = self.lock();
            let Some(r) = s.runs.get_mut(id) else {
                return After::Stop;
            };
            r.rows[i].state = FileState::Copying;
            r.current = Some(i);
            r.meter.last = Some(Instant::now());
            let written = std::mem::take(&mut r.written);
            (
                r.entries.clone(),
                r.to.clone(),
                r.conflict,
                r.remove,
                written,
                r.replacements.remove(&i),
            )
        };
        let e = &entries[i];
        let plan = transfer::Plan {
            to: &to,
            conflict,
            remove,
            written: &written,
        };
        let mut last = None;
        let mut begun = |hidden: &Path| {
            last = Some(hidden.to_path_buf());
            if let Some(n) = self.notes() {
                let hidden = hidden.to_path_buf();
                n.add(id, &Line::Begun { i, hidden });
            }
        };
        let r = copy_reviewed(e, &plan, approved.as_ref(), &mut begun, &mut |step, n| {
            self.moved(id, i, step, n);
            self.permission(id)
        });
        let mut s = self.lock();
        let Some(run) = s.runs.get_mut(id) else {
            return After::Stop;
        };
        run.written = written;
        if r.is_err() {
            run.partial.extend(last);
        }
        let row = match r {
            Ok(d) => {
                unlucky.clear();
                run.written.extend(d.key);
                Row {
                    state: d.state,
                    saved: d.saved,
                    digest: d.digest,
                    error: d.note,
                }
            }
            Err(FfError::Cancelled) => {
                run.again(i);
                return After::Stop;
            }
            Err(e) => {
                let gone = run.to.check().is_err() || run.from.as_ref().is_some_and(|f| f.check().is_err());
                if gone || matches!(e, FfError::DiskFull | FfError::LowSpace { .. }) {
                    run.again(i);
                    let gone = FfError::invalid("a folder or its drive is no longer there");
                    return After::Halt(if matches!(e, FfError::Io { .. }) { gone } else { e });
                }
                if doubtful(&e) {
                    unlucky.push(i);
                    if unlucky.len() >= IN_A_ROW {
                        unlucky.iter().for_each(|i| run.again(*i));
                        return After::Halt(e);
                    }
                } else {
                    unlucky.clear();
                }
                Row {
                    state: FileState::Failed,
                    error: Some(e),
                    ..Row::new()
                }
            }
        };
        run.end_row(i, row);
        let last = &run.rows[i];
        let noted = Row {
            state: last.state,
            saved: last.saved.clone(),
            digest: last.digest.clone(),
            error: None,
        };
        let quiet = run.told.is_some_and(|t| t.elapsed() < EVERY);
        drop(s);
        self.note_over(id, i, &noted);
        if !quiet {
            self.tell(id);
        }
        After::Next
    }
    fn moved(&self, id: &str, i: usize, step: Step, n: u64) {
        let mut s = self.lock();
        let Some(r) = s.runs.get_mut(id) else { return };
        r.meter.add(step, n);
        match step {
            Step::Copy => r.now.0 += n,
            Step::Check => {
                r.now.1 += n;
                r.rows[i].state = FileState::Checking;
            }
            Step::Again => {}
        }
        if r.told.is_none_or(|t| t.elapsed() >= EVERY) {
            drop(s);
            self.tell(id);
        }
    }
}
/// A failure that looks like the drive and not like this one file.
fn doubtful(e: &FfError) -> bool {
    match e {
        FfError::Io { detail } => {
            use std::io::ErrorKind::*;
            let own = [
                PermissionDenied,
                NotFound,
                FileTooLarge,
                InvalidFilename,
                InvalidInput,
                AlreadyExists,
            ];
            !own.iter().any(|k| *detail == k.to_string())
        }
        _ => false,
    }
}
