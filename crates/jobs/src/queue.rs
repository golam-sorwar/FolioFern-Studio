//! One queue for the whole application. Each item runs in its own process and is published only
//! after the worker verified it.
use crate::{
    id, memory,
    process::{start, stop, Program},
};
use ff_core::{
    protocol::{receive, send, Input, Produced, Report, Work},
    recipe::Conflict,
    *,
};
use ff_export::{expand, is_one_of, names, publish, Identity, Outcome, Tokens};
use std::{
    collections::{HashMap, VecDeque},
    path::{Path, PathBuf},
    sync::{Arc, Condvar, Mutex, MutexGuard},
};

#[derive(Debug, Clone)]
pub enum Target {
    Draft,
    Folder(PathBuf, Conflict),
    File(PathBuf),
}
#[derive(Debug, Clone)]
pub struct Item {
    pub name: String,
    pub inputs: Vec<Input>,
    pub guards: Vec<(PathBuf, Identity)>,
    pub steps: Vec<Operation>,
    pub pattern: String,
    pub target: Target,
    /// Private copies made for this item, removed with the job.
    pub private: Vec<PathBuf>,
}

/// A finished file: a private draft until saved.
#[derive(Debug, Clone)]
pub struct Output {
    pub path: PathBuf,
    pub name: String,
    pub saved: bool,
    /// Never takes the place of an existing file: it removed content, protection or a signature.
    pub apart: bool,
    pub guards: Vec<(PathBuf, Identity)>,
    pub facts: OutputFacts,
}

struct Slot {
    item: Item,
    view: JobItem,
    pid: u32,
    cancelled: bool,
}
struct Job {
    slots: Vec<Slot>,
    paused: bool,
    state: JobState,
    /// Names in the results folder already used by an item of this job.
    claimed: HashMap<String, usize>,
}
#[derive(Default)]
struct State {
    jobs: HashMap<String, Job>,
    order: VecDeque<(String, usize)>,
    running: usize,
    limit: usize,
    /// Memory that running tasks are expected to take, and may take together, in MiB.
    held: u64,
    budget: u64,
    sequence: u64,
    outputs: HashMap<String, Output>,
    closed: bool,
}
impl Slot {
    fn need(&self) -> u64 {
        memory::need(&self.item.steps, self.view.input_bytes)
    }
}
impl State {
    fn need(&self, k: usize) -> u64 {
        let (job, i) = &self.order[k];
        self.jobs.get(job).map_or(0, |j| j.slots[*i].need())
    }
}
type Listener = Box<dyn Fn(JobEvent) + Send + Sync>;
type Saved = Box<dyn Fn(&[PathBuf]) + Send + Sync>;
struct Inner {
    state: Mutex<State>,
    wake: Condvar,
    exe: Program,
    scratch: PathBuf,
    listen: Listener,
    saved: std::sync::OnceLock<Saved>,
}
#[derive(Clone)]
pub struct Queue(Arc<Inner>);

pub fn permits(r: Resource) -> usize {
    let cores = std::thread::available_parallelism().map_or(2, |n| n.get());
    match r {
        Resource::Eco => 1,
        Resource::Balanced => 2.min(cores),
        Resource::Fast => (cores / 2).clamp(2, 6),
    }
}

impl Queue {
    pub fn new(exe: impl Into<Program>, scratch: PathBuf, listen: Listener) -> Self {
        let q = Self(Arc::new(Inner {
            state: Mutex::new(State {
                limit: permits(Resource::Balanced),
                budget: memory::budget(Resource::Balanced, memory::total()),
                ..Default::default()
            }),
            wake: Condvar::new(),
            exe: exe.into(),
            scratch,
            listen,
            saved: Default::default(),
        }));
        let i = q.0.clone();
        std::thread::spawn(move || i.dispatch());
        q
    }
    /// Called once with the places of files that have just been saved.
    pub fn on_saved(&self, f: impl Fn(&[PathBuf]) + Send + Sync + 'static) {
        let _ = self.0.saved.set(Box::new(f));
    }
    pub fn set_limit(&self, r: Resource) {
        let mut s = self.0.lock();
        (s.limit, s.budget) = (permits(r), memory::budget(r, memory::total()));
        drop(s);
        self.0.wake.notify_all();
    }

    pub fn submit(&self, items: Vec<Item>) -> Result<String> {
        if items.is_empty() {
            return Err(FfError::invalid("add at least one file"));
        }
        let job = id();
        let mut s = self.0.lock();
        s.order.extend((0..items.len()).map(|i| (job.clone(), i)));
        let slots = items
            .into_iter()
            .map(|item| Slot {
                view: JobItem {
                    name: item.name.clone(),
                    input_bytes: item.guards.iter().map(|g| g.1.len).sum(),
                    state: JobState::Queued,
                    phase: String::new(),
                    done: 0,
                    total: None,
                    outputs: vec![],
                    error: None,
                },
                item,
                pid: 0,
                cancelled: false,
            })
            .collect();
        s.jobs.insert(
            job.clone(),
            Job {
                slots,
                paused: false,
                state: JobState::Queued,
                claimed: HashMap::new(),
            },
        );
        drop(s);
        self.0.wake.notify_all();
        Ok(job)
    }
    pub fn snapshot(&self, job: &str) -> Result<JobSnapshot> {
        let s = self.0.lock();
        let j = s
            .jobs
            .get(job)
            .ok_or_else(|| FfError::invalid("the task no longer exists"))?;
        Ok(JobSnapshot {
            job: job.into(),
            state: j.state,
            items: j.slots.iter().map(|s| s.view.clone()).collect(),
        })
    }
    /// Stops one item, or all of them. Queued work ends at once; running work is killed.
    pub fn cancel(&self, job: &str, only: Option<usize>) -> Result<()> {
        let mut s = self.0.lock();
        let j = s
            .jobs
            .get_mut(job)
            .ok_or_else(|| FfError::invalid("the task no longer exists"))?;
        let mut changed = vec![];
        for (i, slot) in j
            .slots
            .iter_mut()
            .enumerate()
            .filter(|(i, _)| only.is_none_or(|o| o == *i))
        {
            if slot.view.state.finished() {
                continue;
            }
            slot.cancelled = true;
            // The committing step is a few milliseconds and must not be torn.
            if matches!(slot.view.state, JobState::Running | JobState::Verifying) {
                stop(slot.pid);
            } else if slot.view.state == JobState::Queued || slot.view.state == JobState::Paused {
                slot.view.state = JobState::Cancelled;
                slot.view.error = Some(FfError::Cancelled);
                changed.push(i);
            }
        }
        s.order.retain(|(j, i)| j != job || changed.binary_search(i).is_err());
        drop(s);
        for i in changed {
            self.0.announce(job, i);
        }
        Ok(())
    }
    /// Move pending items together, preserving their relative order and existing holds.
    pub fn prioritize(&self, job: &str, first: bool) -> Result<()> {
        let mut s = self.0.lock();
        if !s.jobs.contains_key(job) {
            return Err(FfError::invalid("the task no longer exists"));
        }
        s.order.make_contiguous().sort_by_key(|(id, _)| (id == job) != first);
        drop(s);
        self.0.wake.notify_all();
        Ok(())
    }
    /// Pausing lets running items finish and holds the rest.
    pub fn pause(&self, job: &str, on: bool) -> Result<()> {
        let mut s = self.0.lock();
        let j = s
            .jobs
            .get_mut(job)
            .ok_or_else(|| FfError::invalid("the task no longer exists"))?;
        j.paused = on;
        let (from, to) = if on {
            (JobState::Queued, JobState::Paused)
        } else {
            (JobState::Paused, JobState::Queued)
        };
        let mut changed = vec![];
        for (i, x) in j.slots.iter_mut().enumerate() {
            if x.view.state == from {
                x.view.state = to;
                changed.push(i);
            }
        }
        drop(s);
        self.0.wake.notify_all();
        for i in changed {
            self.0.announce(job, i);
        }
        Ok(())
    }
    /// Runs failed and cancelled items again, optionally with another rule for existing files.
    pub fn retry(&self, job: &str, conflict: Option<Conflict>) -> Result<usize> {
        let mut s = self.0.lock();
        let j = s
            .jobs
            .get_mut(job)
            .ok_or_else(|| FfError::invalid("the task no longer exists"))?;
        let mut again = vec![];
        for (i, x) in j.slots.iter_mut().enumerate() {
            if !matches!(x.view.state, JobState::Failed | JobState::Cancelled) {
                continue;
            }
            if let (Some(c), Target::Folder(_, old)) = (conflict, &mut x.item.target) {
                *old = c;
            }
            (x.cancelled, x.view.state, x.view.error, x.view.done) = (
                false,
                if j.paused { JobState::Paused } else { JobState::Queued },
                None,
                0,
            );
            x.view.phase.clear();
            x.view.total = None;
            x.view.outputs.clear();
            again.push(i);
        }
        if again.is_empty() {
            return Ok(0);
        }
        j.state = if j.paused { JobState::Paused } else { JobState::Running };
        s.order.extend(again.iter().map(|i| (job.to_owned(), *i)));
        drop(s);
        self.0.wake.notify_all();
        for &i in &again {
            self.0.announce(job, i);
        }
        Ok(again.len())
    }
    /// Forgets a finished job and deletes its unsaved drafts.
    pub fn forget(&self, job: &str) {
        let mut s = self.0.lock();
        if s.jobs.get(job).is_none_or(|j| !j.state.finished()) {
            return;
        }
        let Some(j) = s.jobs.remove(job) else { return };
        for p in j.slots.iter().flat_map(|x| &x.item.private) {
            let _ = std::fs::remove_file(p);
        }
        for o in j.slots.iter().flat_map(|x| &x.view.outputs) {
            if let Some(o) = s.outputs.remove(&o.handle) {
                if !o.saved {
                    let _ = std::fs::remove_file(o.path);
                }
            }
        }
    }
    pub fn output(&self, handle: &str) -> Option<Output> {
        self.0.lock().outputs.get(handle).cloned()
    }
    /// Results nobody saved yet.
    pub fn drafts(&self) -> Vec<PathBuf> {
        let s = self.0.lock();
        s.outputs
            .values()
            .filter(|o| !o.saved)
            .map(|o| o.path.clone())
            .collect()
    }
    pub fn mark_saved(&self, handle: &str, path: PathBuf) -> Option<OutputFile> {
        self.0.tell(std::slice::from_ref(&path));
        let mut s = self.0.lock();
        let o = s.outputs.get_mut(handle)?;
        if !o.saved {
            let _ = std::fs::remove_file(&o.path);
        }
        o.name = path.file_name()?.to_string_lossy().into_owned();
        (o.path, o.saved) = (path, true);
        let f = OutputFile {
            handle: handle.into(),
            name: o.name.clone(),
            saved: true,
            facts: o.facts.clone(),
        };
        for v in s
            .jobs
            .values_mut()
            .flat_map(|j| &mut j.slots)
            .flat_map(|x| &mut x.view.outputs)
        {
            if v.handle == handle {
                *v = f.clone();
            }
        }
        Some(f)
    }
    pub fn active(&self) -> usize {
        let s = self.0.lock();
        s.running + s.order.len()
    }
    pub fn close(&self) {
        let mut s = self.0.lock();
        s.closed = true;
        s.order.clear();
        let pids: Vec<u32> = s
            .jobs
            .values()
            .flat_map(|j| &j.slots)
            .filter(|x| x.view.state == JobState::Running)
            .map(|x| x.pid)
            .collect();
        drop(s);
        pids.into_iter().for_each(stop);
        self.0.wake.notify_all();
        // Moving a finished file into place takes moments; leaving now would strand a partial copy.
        let end = std::time::Instant::now() + std::time::Duration::from_secs(5);
        while std::time::Instant::now() < end {
            let committing = self
                .0
                .lock()
                .jobs
                .values()
                .any(|j| j.slots.iter().any(|x| x.view.state == JobState::Committing));
            if !committing {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
    }
}

impl Inner {
    fn lock(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(|e| e.into_inner())
    }

    fn dispatch(self: Arc<Self>) {
        loop {
            let mut s = self.lock();
            let next = loop {
                if s.closed {
                    return;
                }
                let ready = if s.running < s.limit {
                    s.order
                        .iter()
                        .position(|(j, _)| s.jobs.get(j).is_some_and(|j| !j.paused))
                } else {
                    None
                };
                // The next task waits its turn rather than being overtaken; one alone may always run.
                let ready = ready.filter(|k| s.running == 0 || s.held + s.need(*k) <= s.budget);
                if let Some(k) = ready {
                    break s.order.remove(k);
                }
                s = self.wake.wait(s).unwrap_or_else(|e| e.into_inner());
            };
            let Some((job, i)) = next else { continue };
            let need = s.jobs.get(&job).map_or(0, |j| j.slots[i].need());
            s.running += 1;
            s.held += need;
            drop(s);
            let me = self.clone();
            std::thread::spawn(move || {
                let r = me.item(&job, i);
                me.update(&job, i, |x| match r {
                    Ok(outputs) => {
                        x.view.state = JobState::Completed;
                        x.view.outputs = outputs;
                    }
                    Err(e) => {
                        let e = if x.cancelled { FfError::Cancelled } else { e };
                        x.view.state = if e == FfError::Cancelled {
                            JobState::Cancelled
                        } else {
                            JobState::Failed
                        };
                        x.view.error = Some(e);
                    }
                });
                let mut s = me.lock();
                s.running -= 1;
                s.held -= need;
                drop(s);
                me.wake.notify_all();
            });
        }
    }

    fn update(&self, job: &str, i: usize, f: impl FnOnce(&mut Slot)) {
        if let Some(x) = self.lock().jobs.get_mut(job).and_then(|j| j.slots.get_mut(i)) {
            f(x);
        }
        self.announce(job, i);
    }
    fn announce(&self, job: &str, i: usize) {
        let mut s = self.lock();
        s.sequence += 1;
        let sequence = s.sequence;
        let Some(j) = s.jobs.get_mut(job) else { return };
        let all = |f: fn(JobState) -> bool| j.slots.iter().all(|x| f(x.view.state));
        j.state = if all(|s| s == JobState::Completed) {
            JobState::Completed
        } else if all(JobState::finished) {
            if j.slots.iter().any(|x| x.view.state == JobState::Failed) {
                JobState::Failed
            } else {
                JobState::Cancelled
            }
        } else if j.paused {
            JobState::Paused
        } else {
            JobState::Running
        };
        let e = JobEvent {
            job: job.into(),
            sequence,
            index: i,
            item: j.slots[i].view.clone(),
            state: j.state,
        };
        drop(s);
        (self.listen)(e);
    }

    fn item(&self, job: &str, i: usize) -> Result<Vec<OutputFile>> {
        let item = {
            let mut s = self.lock();
            let x = s
                .jobs
                .get_mut(job)
                .and_then(|j| j.slots.get_mut(i))
                .ok_or(FfError::Cancelled)?;
            if x.cancelled {
                return Err(FfError::Cancelled);
            }
            x.item.clone()
        };
        for (p, g) in &item.guards {
            g.check(p)?;
        }
        let dir = self.scratch.join(id());
        std::fs::create_dir(&dir)?;
        let r = self.work(job, i, &item, &dir).and_then(|made| {
            self.update(job, i, |x| x.view.state = JobState::Committing);
            self.finish(job, i, &item, made)
        });
        // Drafts are moved out by `finish`; whatever remains here is scratch.
        let _ = std::fs::remove_dir_all(&dir);
        r
    }

    fn work(&self, job: &str, i: usize, item: &Item, dir: &Path) -> Result<Vec<Produced>> {
        let mut w = start(&self.exe, "job", dir).map_err(|_| FfError::WorkerCrashed)?;
        let (Some(mut input), Some(mut output)) = (w.child.stdin.take(), w.child.stdout.take()) else {
            return Err(FfError::WorkerCrashed);
        };
        let mut gone = false;
        self.update(job, i, |x| {
            x.pid = w.child.id();
            x.view.state = JobState::Running;
            gone = x.cancelled;
        });
        if gone {
            return Err(FfError::Cancelled);
        }
        send(
            &mut input,
            &Work {
                inputs: item.inputs.clone(),
                steps: item.steps.clone(),
                out: dir.into(),
            },
            &[],
        )
        .map_err(|_| FfError::WorkerCrashed)?;
        loop {
            match receive::<Report>(&mut output) {
                Ok((Report::Progress { phase, done, total }, _)) => self.update(job, i, |x| {
                    x.view.state = if phase == "verifying" {
                        JobState::Verifying
                    } else {
                        JobState::Running
                    };
                    (x.view.phase, x.view.done, x.view.total) = (phase, done, total);
                }),
                Ok((Report::Done(p), _)) => {
                    return if p.iter().all(|p| p.file.parent() == Some(dir)) {
                        Ok(p)
                    } else {
                        Err(FfError::WorkerCrashed)
                    }
                }
                Ok((Report::Failed(e), _)) => return Err(e),
                Err(_) => return Err(FfError::WorkerCrashed),
            }
        }
    }

    /// Replacing is meant for older results. It never reaches an input of this job or a result it just made.
    fn may_replace(&self, job: &str, i: usize, to: &Path) -> bool {
        let mut s = self.lock();
        let Some(j) = s.jobs.get_mut(job) else { return false };
        // Lower case, because most desktop file systems ignore letter case.
        let owner = *j.claimed.entry(to.to_string_lossy().to_lowercase()).or_insert(i);
        let others: Vec<_> = j
            .slots
            .iter()
            .enumerate()
            .filter(|(k, _)| *k != i)
            .flat_map(|(_, x)| x.item.guards.clone())
            .collect();
        drop(s);
        owner == i && !is_one_of(to, &others)
    }

    fn finish(&self, job: &str, i: usize, item: &Item, made: Vec<Produced>) -> Result<Vec<OutputFile>> {
        let many = made.len() > 1;
        let mut out: Vec<OutputFile> = vec![];
        let mut saved: Vec<PathBuf> = vec![];
        for (k, p) in made.into_iter().enumerate() {
            let t = Tokens {
                stem: names::stem(&item.name).to_owned(),
                ext: p.ext.clone(),
                n: if many { k + 1 } else { i + 1 },
                page: p.page,
                width: p.facts.width,
                height: p.facts.height,
                part: p.part.clone(),
                taken: p.facts.taken.clone(),
            };
            let pattern = if item.pattern.is_empty() {
                "{stem}.{ext}"
            } else {
                &item.pattern
            };
            let mut name = expand(pattern, &t)?;
            let mut facts = p.facts;
            let apart = item.steps.iter().any(Operation::sensitive)
                || facts
                    .warnings
                    .iter()
                    .any(|w| matches!(w.code.as_str(), "signature-removed" | "protection-removed"));
            let (path, done) = match &item.target {
                Target::Draft => {
                    let to = self.scratch.join(id());
                    std::fs::rename(&p.file, &to)?;
                    (to, false)
                }
                Target::Folder(d, c) => match publish(
                    &p.file,
                    d,
                    &name,
                    if *c == Conflict::Replace
                        && (apart || saved.contains(&d.join(&name)) || !self.may_replace(job, i, &d.join(&name)))
                    {
                        Conflict::Number
                    } else {
                        *c
                    },
                    &item.guards,
                ) {
                    Ok(Outcome::Saved(f)) => (f, true),
                    Ok(Outcome::Skipped) => {
                        facts.warnings.push(Warning::new("skipped-existing", name.clone()));
                        (d.join(&name), true)
                    }
                    Err(e) => {
                        self.undo(&saved, &item.target);
                        return Err(e);
                    }
                },
                Target::File(f) if !many => {
                    let (d, n) = (
                        f.parent().unwrap_or(Path::new(".")),
                        f.file_name()
                            .map(|n| n.to_string_lossy().into_owned())
                            .unwrap_or_default(),
                    );
                    publish(&p.file, d, &n, Conflict::Replace, &item.guards)?;
                    (f.clone(), true)
                }
                Target::File(_) => return Err(FfError::invalid("this produces several files; choose a folder")),
            };
            if done {
                name = path
                    .file_name()
                    .map(|n| n.to_string_lossy().into_owned())
                    .unwrap_or(name);
                if !facts.warnings.iter().any(|w| w.code == "skipped-existing") {
                    saved.push(path.clone());
                }
            }
            let handle = id();
            self.lock().outputs.insert(
                handle.clone(),
                Output {
                    path,
                    name: name.clone(),
                    saved: done,
                    apart,
                    guards: item.guards.clone(),
                    facts: facts.clone(),
                },
            );
            out.push(OutputFile {
                handle,
                name,
                saved: done,
                facts,
            });
        }
        self.tell(&saved);
        Ok(out)
    }
    fn tell(&self, saved: &[PathBuf]) {
        if let Some(f) = self.saved.get().filter(|_| !saved.is_empty()) {
            f(saved);
        }
    }
    /// A set of files is all or nothing, except where existing files were deliberately replaced.
    fn undo(&self, saved: &[PathBuf], t: &Target) {
        if !matches!(t, Target::Folder(_, Conflict::Replace)) {
            for p in saved {
                let _ = std::fs::remove_file(p);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    // No dispatch thread, so the exact order and hold/resume transitions are deterministic.
    fn queue() -> Queue {
        Queue(Arc::new(Inner {
            state: Mutex::new(State::default()),
            wake: Condvar::new(),
            exe: PathBuf::new().into(),
            scratch: PathBuf::new(),
            listen: Box::new(|_| {}),
            saved: Default::default(),
        }))
    }
    fn input() -> Item {
        Item {
            name: "test".into(),
            inputs: vec![],
            guards: vec![],
            steps: vec![],
            pattern: String::new(),
            target: Target::Draft,
            private: vec![],
        }
    }

    #[test]
    fn priority_preserves_order_and_holds() {
        let q = queue();
        let a = q.submit(vec![input()]).unwrap();
        let b = q.submit(vec![input(), input()]).unwrap();
        q.pause(&b, true).unwrap();
        q.prioritize(&b, true).unwrap();
        assert_eq!(q.0.lock().order[0], (b.clone(), 0));
        assert_eq!(q.0.lock().order[1], (b.clone(), 1));
        assert_eq!(q.snapshot(&b).unwrap().state, JobState::Paused);
        q.prioritize(&b, false).unwrap();
        assert_eq!(q.0.lock().order[0], (a, 0));
    }
    #[test]
    fn retry_does_not_resume_a_held_batch_or_leave_stale_progress() {
        let q = queue();
        let id = q.submit(vec![input(), input()]).unwrap();
        q.pause(&id, true).unwrap();
        q.cancel(&id, Some(0)).unwrap();
        assert_eq!(q.retry(&id, None).unwrap(), 1);
        let snap = q.snapshot(&id).unwrap();
        assert_eq!(snap.state, JobState::Paused);
        assert!(snap.items.iter().all(|i| i.state == JobState::Paused));
        q.pause(&id, false).unwrap();
        assert!(q
            .snapshot(&id)
            .unwrap()
            .items
            .iter()
            .all(|i| i.state == JobState::Queued));
    }
}
