//! One queue for the whole application. Each item runs in its own process and is published only
//! after the worker verified it.
use crate::{
    id, memory,
    process::{hold, start, stop, Program},
    profile::{bounds, uses_card, Bounds, Computer},
};
use ff_core::{
    protocol::{receive, send, Input, Produced, Report, Work},
    recipe::Conflict,
    *,
};
use ff_export::{disk, expand, is_one_of, names, publish, publish_noted, Identity, Outcome, Tokens};
use std::{
    collections::{HashMap, VecDeque},
    path::{Path, PathBuf},
    sync::{Arc, Condvar, Mutex, MutexGuard},
    time::{Duration, Instant},
};

/// Free space for temporary files below which nothing is begun, so there is room to finish what runs.
const SPARE: u64 = 32 << 20;
/// How long the queue relies on what it knows about the battery and the memory.
const LOOK: Duration = Duration::from_secs(5);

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
    /// Its number in names, when it isn't its place in this task.
    pub number: Option<usize>,
}

/// A finished file: a private draft until saved.
#[derive(Debug, Clone)]
pub struct Output {
    pub path: PathBuf,
    pub name: String,
    pub saved: bool,
    /// A skipped destination was never published by this job and has no saved identity.
    saved_identity: Option<Identity>,
    /// Never takes the place of an existing file: it removed content, protection or a signature.
    pub apart: bool,
    pub guards: Vec<(PathBuf, Identity)>,
    pub facts: OutputFacts,
}

impl Output {
    /// Carry the identity from publication into the next job, even if the name changes hands.
    pub fn input_identity(&self) -> Result<Identity> {
        if !self.saved {
            return Identity::of(&self.path);
        }
        let expected = self.saved_identity.as_ref().ok_or(FfError::InputChanged)?;
        expected.check(&self.path)?;
        Ok(expected.clone())
    }
}

struct Slot {
    item: Item,
    view: JobItem,
    /// 0 until a worker has begun.
    pid: u32,
    /// A turn was given to it, and what it began isn't over yet.
    taken: bool,
    cancelled: bool,
    clock: Clock,
}
/// Time spent on a file, without the pauses.
#[derive(Default)]
struct Clock {
    spent: Duration,
    since: Option<Instant>,
    /// The present step: its name, when it was first heard of, and how far it was then.
    step: (String, f32, u32),
}
impl Clock {
    fn seconds(&self) -> f32 {
        (self.spent + self.since.map_or(Duration::ZERO, |s| s.elapsed())).as_secs_f32()
    }
    fn run(&mut self, on: bool) {
        if !on {
            self.spent += self.since.take().map_or(Duration::ZERO, |s| s.elapsed());
        } else if self.since.is_none() {
            self.since = Some(Instant::now());
        }
    }
}
/// Speed of a step and the time it still needs, once enough of it was seen to tell.
fn estimate(seconds: f32, made: u32, total: u32, done: u32) -> (Option<f32>, Option<u32>) {
    let enough = seconds >= 2.0 && made >= 3 && made as f32 / total as f32 >= 0.03;
    if !enough || done > total {
        return (None, None);
    }
    let rate = made as f32 / seconds;
    (Some(rate), Some(((total - done) as f32 / rate).ceil() as u32))
}
struct Job {
    slots: Vec<Slot>,
    /// How many files are in each state, so a long list isn't counted again after every step.
    counts: [usize; 8],
    paused: bool,
    state: JobState,
    /// Names in the results folder already used by an item of this job.
    claimed: HashMap<String, usize>,
}
#[derive(Default)]
struct State {
    jobs: HashMap<String, Job>,
    order: VecDeque<(String, usize)>,
    /// Files whose held worker may go on as soon as there is a turn for it.
    thaw: VecDeque<(String, usize)>,
    running: usize,
    resource: Resource,
    computer: Option<(Instant, Computer)>,
    /// Memory that begun tasks are expected to take together, in MiB, also while they are held.
    held: u64,
    /// Bytes of the files that are worked on. Their results need about as much room at most.
    disk: u64,
    cards: usize,
    sequence: u64,
    outputs: HashMap<String, Output>,
    closed: bool,
}
impl Slot {
    fn need(&self) -> Need {
        Need {
            memory: memory::need(&self.item.steps, self.view.input_bytes),
            disk: self.view.input_bytes,
            cards: uses_card(&self.item.steps) as usize,
        }
    }
}
#[derive(Default, Clone, Copy)]
struct Need {
    memory: u64,
    disk: u64,
    cards: usize,
}
impl Job {
    /// Changes one file and keeps the counts true.
    fn change(&mut self, i: usize, f: impl FnOnce(&mut Slot)) {
        let Some(x) = self.slots.get_mut(i) else { return };
        let before = x.view.state;
        f(x);
        self.counts[before as usize] -= 1;
        self.counts[x.view.state as usize] += 1;
    }
    fn count(&self, s: JobState) -> usize {
        self.counts[s as usize]
    }
    fn settle(&mut self) {
        let (done, failed) = (self.count(JobState::Completed), self.count(JobState::Failed));
        let over = done + failed + self.count(JobState::Cancelled) == self.slots.len();
        self.state = if done == self.slots.len() {
            JobState::Completed
        } else if over && failed > 0 {
            JobState::Failed
        } else if over {
            JobState::Cancelled
        } else if self.paused {
            JobState::Paused
        } else {
            JobState::Running
        };
    }
}
impl State {
    fn need(&self, k: usize) -> Need {
        let (job, i) = &self.order[k];
        self.jobs.get(job).map_or(Need::default(), |j| j.slots[*i].need())
    }
    fn bounds(&mut self) -> Bounds {
        if self.computer.is_none_or(|(t, _)| t.elapsed() > LOOK) {
            self.computer = Some((Instant::now(), Computer::now()));
        }
        match &self.computer {
            Some((_, c)) => bounds(self.resource, c, self.held),
            None => Bounds {
                tasks: 1,
                memory: 0,
                cards: 1,
            },
        }
    }
    fn take(&mut self, n: Need) {
        self.held += n.memory;
        self.disk += n.disk;
        self.cards += n.cards;
    }
    fn give(&mut self, n: Need) {
        self.held -= n.memory;
        self.disk -= n.disk;
        self.cards -= n.cards;
    }
    /// Holds a running worker where it is, which frees its turn but not its memory.
    fn freeze(&mut self, job: &str, i: usize) -> bool {
        let Some(j) = self.jobs.get_mut(job) else { return false };
        let x = &j.slots[i];
        let working = matches!(x.view.state, JobState::Running | JobState::Verifying);
        if !working || x.view.held || x.cancelled || !hold(x.pid, true) {
            return false;
        }
        j.change(i, |x| {
            x.clock.run(false);
            x.view.held = true;
            x.view.state = JobState::Paused;
        });
        self.running -= 1;
        true
    }
    /// The next held worker that may go on.
    fn next_held(&mut self) -> Option<(String, usize)> {
        while let Some((job, i)) = self.thaw.pop_front() {
            let Some(j) = self.jobs.get_mut(&job) else { continue };
            if j.paused || !j.slots[i].view.held || !hold(j.slots[i].pid, false) {
                continue;
            }
            j.change(i, |x| {
                x.clock.run(true);
                x.view.held = false;
                x.view.state = JobState::Running;
            });
            self.running += 1;
            return Some((job, i));
        }
        None
    }
    /// Where the next file stands that may begin now.
    fn next_new(&mut self, b: Bounds, scratch: &Path) -> Option<usize> {
        let k = self
            .order
            .iter()
            .position(|(j, _)| self.jobs.get(j).is_some_and(|j| !j.paused))?;
        // It waits its turn rather than being overtaken; one alone may always run.
        let n = self.need(k);
        let fits = self.held + n.memory <= b.memory
            && self.cards + n.cards <= b.cards
            && disk::free(scratch).is_none_or(|f| f == 0 || self.disk + n.disk <= f);
        (self.running == 0 || fits).then_some(k)
    }
}
type Listener = Box<dyn Fn(JobEvent) + Send + Sync>;
type Saved = Box<dyn Fn(&[PathBuf]) + Send + Sync>;
type Placing = Box<dyn Fn(usize, &Path, &str, &str) + Send + Sync>;
struct Inner {
    state: Mutex<State>,
    wake: Condvar,
    exe: Program,
    /// Folder for the work of files that begin from now on.
    scratch: Mutex<PathBuf>,
    listen: Listener,
    saved: std::sync::OnceLock<Saved>,
    placing: std::sync::OnceLock<Placing>,
}
#[derive(Clone)]
pub struct Queue(Arc<Inner>);

/// What everything in the queue does together.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Overview {
    /// Files that wait or are worked on.
    pub files: usize,
    /// Every task with such files is paused.
    pub paused: bool,
}

impl Queue {
    pub fn new(exe: impl Into<Program>, scratch: PathBuf, listen: Listener) -> Self {
        let q = Self(Arc::new(Inner {
            state: Mutex::default(),
            wake: Condvar::new(),
            exe: exe.into(),
            scratch: Mutex::new(scratch),
            listen,
            saved: Default::default(),
            placing: Default::default(),
        }));
        let i = q.0.clone();
        std::thread::spawn(move || i.dispatch());
        q
    }
    /// Called once with the places of files that have just been saved.
    pub fn on_saved(&self, f: impl Fn(&[PathBuf]) + Send + Sync + 'static) {
        let _ = self.0.saved.set(Box::new(f));
    }
    /// Called before a file's only result is written into a folder, with the number of the file, the
    /// temporary copy, the name asked for and the checksum of the result.
    pub fn on_placing(&self, f: impl Fn(usize, &Path, &str, &str) + Send + Sync + 'static) {
        let _ = self.0.placing.set(Box::new(f));
    }
    pub fn set_limit(&self, r: Resource) {
        self.0.lock().resource = r;
        self.0.wake.notify_all();
    }
    /// Another folder for temporary files. What has begun stays where it is.
    pub fn set_scratch(&self, dir: PathBuf) {
        *self.0.scratch.lock().unwrap_or_else(|e| e.into_inner()) = dir;
    }

    pub fn scratch(&self) -> PathBuf {
        self.0.scratch()
    }

    pub fn submit(&self, items: Vec<Item>) -> Result<String> {
        self.submit_as(id(), items)
    }
    /// The same under an identifier that was made before, so somebody can listen for it.
    pub fn submit_as(&self, job: String, items: Vec<Item>) -> Result<String> {
        if items.is_empty() {
            return Err(FfError::invalid("add at least one file"));
        }
        let mut s = self.0.lock();
        s.order.extend((0..items.len()).map(|i| (job.clone(), i)));
        let slots: Vec<Slot> = items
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
                    held: false,
                    pace: None,
                },
                item,
                pid: 0,
                taken: false,
                cancelled: false,
                clock: Clock::default(),
            })
            .collect();
        let mut counts = [0; 8];
        counts[JobState::Queued as usize] = slots.len();
        s.jobs.insert(
            job.clone(),
            Job {
                slots,
                counts,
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
        let (mut changed, mut stopping) = (vec![], vec![]);
        for i in 0..j.slots.len() {
            let x = &j.slots[i];
            if x.view.state.finished() || only.is_some_and(|o| o != i) {
                continue;
            }
            let pid = x.pid;
            // The committing step is a few milliseconds and must not be torn.
            match x.view.state {
                JobState::Queued | JobState::Paused if !x.taken => {
                    changed.push(i);
                    j.change(i, |x| {
                        x.cancelled = true;
                        x.view.state = JobState::Cancelled;
                        x.view.error = Some(FfError::Cancelled);
                    });
                }
                JobState::Queued | JobState::Paused | JobState::Running | JobState::Verifying => {
                    stopping.push(i);
                    j.change(i, |x| {
                        x.cancelled = true;
                        x.view.phase = "stopping".into();
                        x.view.total = None;
                    });
                    stop(pid);
                }
                _ => j.change(i, |x| x.cancelled = true),
            }
        }
        s.order.retain(|(j, i)| j != job || changed.binary_search(i).is_err());
        drop(s);
        // Said at once; the worker may need a moment longer to go.
        for i in stopping.into_iter().chain(changed) {
            self.0.announce(job, i);
        }
        Ok(())
    }
    /// Moves what waits of a task, or one file of it, to the front or the end of the queue, or before another task.
    /// Files keep their order among themselves, and what is paused stays paused.
    pub fn prioritize(&self, job: &str, item: Option<usize>, first: bool, before: Option<&str>) -> Result<()> {
        let mut s = self.0.lock();
        for j in [Some(job), before].into_iter().flatten() {
            if !s.jobs.contains_key(j) {
                return Err(FfError::invalid("the task no longer exists"));
            }
        }
        let (moved, mut rest): (Vec<_>, Vec<_>) = std::mem::take(&mut s.order)
            .into_iter()
            .partition(|(j, i)| j == job && item.is_none_or(|o| o == *i));
        let at = match before {
            Some(b) => rest.iter().position(|(j, _)| j == b).unwrap_or(rest.len()),
            None if first => 0,
            None => rest.len(),
        };
        rest.splice(at..at, moved);
        s.order = rest.into();
        drop(s);
        self.0.wake.notify_all();
        Ok(())
    }
    /// Tasks with files that wait, in the order in which they come.
    pub fn order(&self) -> Vec<String> {
        let s = self.0.lock();
        let mut out: Vec<String> = vec![];
        let mut seen = std::collections::HashSet::new();
        for (j, _) in &s.order {
            if seen.insert(j) {
                out.push(j.clone());
            }
        }
        out
    }
    /// Pausing holds files that wait, and work that has begun where the system can hold it. Elsewhere that work
    /// is finished first. Held work goes on where it stopped, as long as the application stays open.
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
        let (mut changed, mut begun) = (vec![], vec![]);
        for i in 0..j.slots.len() {
            let v = &j.slots[i].view;
            if v.state == from && !v.held {
                j.change(i, |x| x.view.state = to);
                changed.push(i);
            } else if v.held || !v.state.finished() {
                begun.push(i);
            }
        }
        j.settle();
        if on {
            begun.retain(|i| s.freeze(job, *i));
            changed.extend(begun);
        } else {
            begun.retain(|i| s.jobs[job].slots[*i].view.held && !s.thaw.contains(&(job.to_owned(), *i)));
            s.thaw.extend(begun.into_iter().map(|i| (job.to_owned(), i)));
        }
        drop(s);
        self.0.wake.notify_all();
        for i in changed {
            self.0.announce(job, i);
        }
        Ok(())
    }
    pub fn overview(&self) -> Overview {
        let s = self.0.lock();
        let open = || s.jobs.values().filter(|j| !j.state.finished());
        let left = |j: &Job| {
            j.slots.len() - j.count(JobState::Completed) - j.count(JobState::Failed) - j.count(JobState::Cancelled)
        };
        Overview {
            files: open().map(left).sum(),
            paused: open().next().is_some() && open().all(|j| j.paused),
        }
    }
    fn unfinished(&self) -> Vec<String> {
        let s = self.0.lock();
        let open = s.jobs.iter().filter(|(_, j)| !j.state.finished());
        open.map(|(id, _)| id.clone()).collect()
    }
    /// Pauses every task, or lets every task go on.
    pub fn pause_all(&self, on: bool) {
        for j in self.unfinished() {
            let _ = self.pause(&j, on);
        }
    }
    pub fn cancel_all(&self) {
        for j in self.unfinished() {
            let _ = self.cancel(&j, None);
        }
    }
    /// Runs failed and cancelled items again, optionally with another rule for existing files.
    pub fn retry(&self, job: &str, conflict: Option<Conflict>) -> Result<usize> {
        let mut s = self.0.lock();
        let j = s
            .jobs
            .get_mut(job)
            .ok_or_else(|| FfError::invalid("the task no longer exists"))?;
        let mut again = vec![];
        let to = if j.paused { JobState::Paused } else { JobState::Queued };
        for i in 0..j.slots.len() {
            if !matches!(j.slots[i].view.state, JobState::Failed | JobState::Cancelled) {
                continue;
            }
            j.change(i, |x| {
                if let (Some(c), Target::Folder(_, old)) = (conflict, &mut x.item.target) {
                    *old = c;
                }
                (x.cancelled, x.view.state, x.view.error, x.view.done) = (false, to, None, 0);
                x.view.phase.clear();
                (x.view.total, x.view.held, x.view.pace) = (None, false, None);
                x.view.outputs.clear();
                x.clock = Clock::default();
            });
            again.push(i);
        }
        if again.is_empty() {
            return Ok(0);
        }
        j.settle();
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
        let identity = Identity::of(&path).ok();
        self.0.tell(std::slice::from_ref(&path));
        let mut s = self.0.lock();
        let o = s.outputs.get_mut(handle)?;
        if !o.saved {
            let _ = std::fs::remove_file(&o.path);
        }
        o.name = path.file_name()?.to_string_lossy().into_owned();
        (o.path, o.saved) = (path, true);
        o.saved_identity = identity;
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
        let begun = |j: &Job| {
            let over = [JobState::Completed, JobState::Failed, JobState::Cancelled].map(|s| j.count(s));
            j.slots.len() - over.iter().sum::<usize>()
        };
        // Files that a worker hasn't let go of yet still count.
        s.jobs.values().map(begun).sum::<usize>().max(s.running)
    }
    pub fn close(&self) {
        let mut s = self.0.lock();
        s.closed = true;
        s.order.clear();
        let pids: Vec<u32> = s
            .jobs
            .values()
            .flat_map(|j| &j.slots)
            .filter(|x| x.view.held || matches!(x.view.state, JobState::Running | JobState::Verifying))
            .map(|x| x.pid)
            .collect();
        drop(s);
        pids.into_iter().for_each(stop);
        self.0.wake.notify_all();
        // Moving a finished file into place takes moments; leaving now would strand a partial copy.
        let end = Instant::now() + Duration::from_secs(5);
        while Instant::now() < end {
            let committing = self.0.lock().jobs.values().any(|j| j.count(JobState::Committing) > 0);
            if !committing {
                break;
            }
            std::thread::sleep(Duration::from_millis(10));
        }
    }
}

impl Inner {
    fn lock(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(|e| e.into_inner())
    }

    fn scratch(&self) -> PathBuf {
        self.scratch.lock().unwrap_or_else(|e| e.into_inner()).clone()
    }

    fn dispatch(self: Arc<Self>) {
        let mut s = self.lock();
        loop {
            if s.closed {
                return;
            }
            // Memory and power are only looked at when something could begin.
            let b = (!s.thaw.is_empty() || !s.order.is_empty()).then(|| s.bounds());
            if let Some(b) = b.filter(|b| s.running < b.tasks) {
                if let Some((job, i)) = s.next_held() {
                    drop(s);
                    self.announce(&job, i);
                    s = self.lock();
                    continue;
                }
                let dir = self.scratch();
                if let Some((job, i)) = s.next_new(b, &dir).and_then(|k| s.order.remove(k)) {
                    let need = s.jobs.get_mut(&job).map_or(Need::default(), |j| {
                        (j.slots[i].taken, j.slots[i].pid) = (true, 0);
                        j.slots[i].need()
                    });
                    s.running += 1;
                    s.take(need);
                    drop(s);
                    let me = self.clone();
                    std::thread::spawn(move || me.run(&job, i, need, &dir));
                    s = self.lock();
                    continue;
                }
            }
            // Memory and disk space that others give back tell nobody, so waiting work looks again by itself.
            let wait = b.is_some() && s.jobs.values().any(|j| !j.paused && !j.state.finished());
            s = if wait {
                self.wake.wait_timeout(s, LOOK).unwrap_or_else(|e| e.into_inner()).0
            } else {
                self.wake.wait(s).unwrap_or_else(|e| e.into_inner())
            };
        }
    }
    fn run(&self, job: &str, i: usize, need: Need, scratch: &Path) {
        let r = self.item(job, i, scratch);
        let mut s = self.lock();
        let mut held = false;
        if let Some(j) = s.jobs.get_mut(job) {
            j.change(i, |x| {
                x.clock.run(false);
                x.taken = false;
                held = std::mem::take(&mut x.view.held);
                x.view.pace = Some(Pace {
                    seconds: x.clock.seconds(),
                    rate: None,
                    left: None,
                });
                match r {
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
                }
            });
        }
        // The turn of held work was given back when it was held.
        s.running -= !held as usize;
        s.give(need);
        drop(s);
        self.wake.notify_all();
        self.announce(job, i);
    }

    fn update(&self, job: &str, i: usize, f: impl FnOnce(&mut Slot)) {
        if let Some(j) = self.lock().jobs.get_mut(job) {
            j.change(i, f);
        }
        self.announce(job, i);
    }
    fn announce(&self, job: &str, i: usize) {
        let mut s = self.lock();
        s.sequence += 1;
        let sequence = s.sequence;
        let Some(j) = s.jobs.get_mut(job) else { return };
        j.settle();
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

    fn item(&self, job: &str, i: usize, scratch: &Path) -> Result<Vec<OutputFile>> {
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
        disk::room(scratch, SPARE, true)?;
        let dir = scratch.join(id());
        std::fs::create_dir(&dir)?;
        let r = self.work(job, i, &item, &dir).and_then(|made| {
            self.update(job, i, |x| {
                x.view.state = JobState::Committing;
                (x.view.total, x.view.pace) = (None, None);
            });
            if let Target::Folder(d, _) = &item.target {
                let size = made
                    .iter()
                    .filter_map(|p| std::fs::metadata(&p.file).ok())
                    .map(|m| m.len());
                disk::room(d, size.sum(), false)?;
            }
            self.finish(job, i, &item, made, scratch)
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
        {
            let mut s = self.lock();
            let j = s.jobs.get_mut(job).ok_or(FfError::Cancelled)?;
            if j.slots[i].cancelled {
                return Err(FfError::Cancelled);
            }
            j.change(i, |x| {
                x.pid = w.child.id();
                x.view.state = JobState::Running;
                x.clock.run(true);
            });
            // Paused while its worker was starting.
            if j.paused {
                s.freeze(job, i);
            }
        }
        self.announce(job, i);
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
                    if x.cancelled {
                        return;
                    }
                    // What a worker said just before it was held still arrives.
                    if !x.view.held {
                        x.view.state = if phase == "verifying" {
                            JobState::Verifying
                        } else {
                            JobState::Running
                        };
                    }
                    let now = x.clock.seconds();
                    if x.clock.step.0 != phase || done < x.clock.step.2 {
                        x.clock.step = (phase.clone(), now, done);
                    }
                    let (_, from, first) = x.clock.step;
                    let (rate, left) = total.map_or((None, None), |t| {
                        estimate(now - from, done.saturating_sub(first), t, done)
                    });
                    x.view.pace = Some(Pace {
                        seconds: now,
                        rate,
                        left,
                    });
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

    fn finish(&self, job: &str, i: usize, item: &Item, made: Vec<Produced>, scratch: &Path) -> Result<Vec<OutputFile>> {
        let many = made.len() > 1;
        let mut out: Vec<OutputFile> = vec![];
        let mut saved: Vec<PathBuf> = vec![];
        for (k, p) in made.into_iter().enumerate() {
            let t = Tokens {
                stem: names::stem(&item.name).to_owned(),
                ext: p.ext.clone(),
                n: if many { k + 1 } else { item.number.unwrap_or(i + 1) },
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
                    let to = scratch.join(id());
                    std::fs::rename(&p.file, &to)?;
                    (to, false)
                }
                Target::Folder(d, c) => match publish_noted(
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
                    self.placing
                        .get()
                        .filter(|_| !many)
                        .map(|f| {
                            let name = name.clone();
                            Box::new(move |staged: &Path, sha: &str| f(i, staged, &name, sha))
                                as Box<dyn Fn(&Path, &str)>
                        })
                        .as_deref(),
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
            let mut saved_identity = None;
            if done {
                name = path
                    .file_name()
                    .map(|n| n.to_string_lossy().into_owned())
                    .unwrap_or(name);
                if !facts.warnings.iter().any(|w| w.code == "skipped-existing") {
                    saved_identity = Identity::of(&path).ok();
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
                    saved_identity,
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
            scratch: Mutex::default(),
            listen: Box::new(|_| {}),
            saved: Default::default(),
            placing: Default::default(),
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
            number: None,
        }
    }

    fn finished_image(q: &Queue, dir: &Path, target: Target) -> String {
        let item = Item { target, ..input() };
        let made = Produced {
            file: dir.join("worker"),
            part: String::new(),
            ext: "png".into(),
            page: None,
            facts: OutputFacts::default(),
        };
        std::fs::write(&made.file, b"masked").unwrap();
        let mut result = q.0.finish("job", 0, &item, vec![made], dir).unwrap();
        result.pop().unwrap().handle
    }

    #[test]
    fn a_skipped_destination_is_never_an_input_from_the_job() {
        let q = queue();
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join("test.png"), b"public").unwrap();
        let handle = finished_image(&q, dir.path(), Target::Folder(dir.path().into(), Conflict::Skip));
        assert!(matches!(
            q.output(&handle).unwrap().input_identity(),
            Err(FfError::InputChanged)
        ));
    }

    #[test]
    fn a_replaced_saved_result_cannot_be_used_as_input() {
        for draft in [true, false] {
            let q = queue();
            let dir = tempfile::tempdir().unwrap();
            let target = if draft {
                Target::Draft
            } else {
                Target::Folder(dir.path().into(), Conflict::Number)
            };
            let handle = &finished_image(&q, dir.path(), target);
            if draft {
                let output = q.output(handle).unwrap();
                output.input_identity().unwrap().check(&output.path).unwrap();
                let path = dir.path().join("saved.png");
                std::fs::copy(&output.path, &path).unwrap();
                q.mark_saved(handle, path).unwrap();
            }
            let saved = q.output(handle).unwrap();
            assert!(saved.saved);
            saved.input_identity().unwrap().check(&saved.path).unwrap();
            std::fs::rename(&saved.path, dir.path().join("old.png")).unwrap();
            std::fs::write(&saved.path, b"public").unwrap();
            assert!(matches!(
                q.output(handle).unwrap().input_identity(),
                Err(FfError::InputChanged)
            ));
        }
    }

    #[test]
    fn priority_preserves_order_and_holds() {
        let q = queue();
        let a = q.submit(vec![input()]).unwrap();
        let b = q.submit(vec![input(), input()]).unwrap();
        q.pause(&b, true).unwrap();
        q.prioritize(&b, None, true, None).unwrap();
        assert_eq!(q.0.lock().order[0], (b.clone(), 0));
        assert_eq!(q.0.lock().order[1], (b.clone(), 1));
        assert_eq!(q.snapshot(&b).unwrap().state, JobState::Paused);
        q.prioritize(&b, None, false, None).unwrap();
        assert_eq!(q.0.lock().order[0], (a.clone(), 0));
        // One file, and a task before another.
        q.prioritize(&b, Some(1), true, None).unwrap();
        assert_eq!(q.0.lock().order[0], (b.clone(), 1));
        assert_eq!(q.order(), [b.clone(), a.clone()]);
        q.prioritize(&b, None, true, Some(&a)).unwrap();
        assert_eq!(q.0.lock().order.back(), Some(&(a.clone(), 0)));
        assert!(q.prioritize(&b, None, true, Some("other")).is_err());
        assert_eq!(
            q.overview(),
            Overview {
                files: 3,
                paused: false
            }
        );
        q.pause_all(true);
        assert!(q.overview().paused);
        q.cancel_all();
        assert_eq!((q.active(), q.order().len()), (0, 0));
    }
    #[test]
    fn time_left_is_only_told_once_enough_was_seen() {
        assert_eq!(estimate(1.0, 50, 100, 50), (None, None), "too early");
        assert_eq!(estimate(60.0, 2, 10, 2), (None, None), "too few steps");
        assert_eq!(estimate(60.0, 20, 1000, 20), (None, None), "too small a part");
        assert_eq!(estimate(10.0, 20, 100, 20), (Some(2.0), Some(40)));
        assert_eq!(estimate(10.0, 100, 100, 100).1, Some(0));
        assert_eq!(estimate(10.0, 5, 0, 5), (None, None));
    }
    #[test]
    fn counts_follow_every_change_in_a_long_list() {
        let q = queue();
        let id = q.submit((0..5000).map(|_| input()).collect()).unwrap();
        q.pause(&id, true).unwrap();
        q.cancel(&id, Some(7)).unwrap();
        q.pause(&id, false).unwrap();
        q.cancel(&id, None).unwrap();
        assert_eq!(q.snapshot(&id).unwrap().state, JobState::Cancelled);
        assert_eq!(q.retry(&id, None).unwrap(), 5000);
        let s = q.0.lock();
        let j = &s.jobs[&id];
        for state in [JobState::Queued, JobState::Paused, JobState::Cancelled] {
            assert_eq!(j.count(state), j.slots.iter().filter(|x| x.view.state == state).count());
        }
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
