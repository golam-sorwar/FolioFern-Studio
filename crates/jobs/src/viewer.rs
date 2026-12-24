//! Client of the viewing worker. Sessions live in the broker, so a crashed or idle worker is
//! replaced and its documents reopened without the user losing an edit.
use crate::process::{start, stop, Program, Worker};
use ff_core::{
    protocol::{receive, send, Answer, Ask, Edit, Input},
    FfError, Result,
};
use std::{
    collections::HashSet,
    io::{BufReader, BufWriter},
    path::PathBuf,
    process::{ChildStdin, ChildStdout},
    sync::{
        atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering::SeqCst},
        Mutex,
    },
    time::{Duration, Instant},
};

/// Everything needed to reopen a document as the user last saw it.
#[derive(Debug, Clone)]
pub struct Doc {
    pub id: String,
    pub input: Input,
    pub edits: Vec<Edit>,
    pub at: usize,
}

struct Live {
    _w: Worker,
    input: BufWriter<ChildStdin>,
    output: BufReader<ChildStdout>,
    open: HashSet<String>,
}
pub struct Viewer {
    exe: Program,
    scratch: PathBuf,
    live: Mutex<Option<Live>>,
    pid: AtomicU32,
    /// When the present request is overdue, in milliseconds since `begun`; 0 while idle.
    due: AtomicU64,
    /// The worker was ended because its request was overdue.
    late: AtomicBool,
    /// The worker was ended because nobody waits for the answer any more.
    unwanted: AtomicBool,
    used: Mutex<Instant>,
    begun: Instant,
}

/// Drawing or reading a page may not take longer than this.
const HANG: u64 = 120_000;
/// Requests that go through whole documents may legitimately take minutes.
const LONG: u64 = 30 * 60_000;
/// Data tools and file comparisons read whole files, so they may take as long as the other long requests.
pub fn reads_whole_files(kind: &str) -> bool {
    matches!(
        kind,
        "data.import" | "data.reconcile" | "data.transform" | "data.export" | "compare.files"
    )
}
fn limit(a: &Ask) -> u64 {
    match a {
        Ask::RunTool { kind, .. } if reads_whole_files(kind) => LONG,
        Ask::Open { .. }
        | Ask::Edit { .. }
        | Ask::Goto { .. }
        | Ask::Save { .. }
        | Ask::Compare { .. }
        | Ask::ComparePictures { .. }
        | Ask::Taken { .. }
        | Ask::Details { .. }
        | Ask::SplitPlan { .. }
        | Ask::Weigh { .. }
        | Ask::Check { .. }
        | Ask::Tables { .. }
        | Ask::Verify { .. }
        | Ask::AddModels { .. }
        | Ask::CheckModels
        | Ask::AddComponents { .. }
        | Ask::CheckComponents
        | Ask::Recognise { .. }
        | Ask::GuessLanguage { .. }
        | Ask::Search { .. } => LONG,
        _ => HANG,
    }
}

impl Viewer {
    pub fn new(exe: impl Into<Program>, scratch: PathBuf) -> Self {
        Self {
            exe: exe.into(),
            scratch,
            live: Mutex::new(None),
            pid: AtomicU32::new(0),
            due: AtomicU64::new(0),
            late: AtomicBool::new(false),
            unwanted: AtomicBool::new(false),
            used: Mutex::new(Instant::now()),
            begun: Instant::now(),
        }
    }
    pub fn running(&self) -> bool {
        self.pid.load(SeqCst) != 0
    }

    /// Sends one request. `doc` is reopened first if the current worker does not hold it.
    pub fn ask(&self, doc: Option<&Doc>, ask: Ask) -> Result<(Answer, Vec<u8>)> {
        self.turn(doc, || true, ask)
    }
    /// Sends one request, unless it is no longer wanted when its turn comes.
    pub fn ask_if(&self, wanted: impl FnOnce() -> bool, ask: Ask) -> Result<(Answer, Vec<u8>)> {
        self.turn(None, wanted, ask)
    }
    fn turn(&self, doc: Option<&Doc>, wanted: impl FnOnce() -> bool, ask: Ask) -> Result<(Answer, Vec<u8>)> {
        let mut live = self.live.lock().unwrap_or_else(|e| e.into_inner());
        if !wanted() {
            return Err(FfError::Cancelled);
        }
        let mut last = FfError::WorkerCrashed;
        for _ in 0..2 {
            match self.attempt(&mut live, doc, &ask) {
                Ok((Answer::Failed(e), _)) => return Err(e),
                Ok(a) => {
                    if let Ok(mut u) = self.used.lock() {
                        *u = Instant::now();
                    }
                    return Ok(a);
                }
                Err(Some(e)) => return Err(e),
                Err(None) => {
                    *live = None;
                    self.pid.store(0, SeqCst);
                    if self.unwanted.swap(false, SeqCst) {
                        return Err(FfError::Cancelled);
                    }
                    last = FfError::WorkerCrashed;
                    // Asking again would only take as long again.
                    if self.late.swap(false, SeqCst) {
                        last = FfError::invalid(format!(
                            "this took longer than {} minutes and was stopped",
                            limit(&ask) / 60_000
                        ));
                        break;
                    }
                }
            }
        }
        Err(last)
    }

    fn attempt(
        &self,
        live: &mut Option<Live>,
        doc: Option<&Doc>,
        ask: &Ask,
    ) -> std::result::Result<(Answer, Vec<u8>), Option<FfError>> {
        if live.is_none() {
            let mut w = start(&self.exe, "view", &self.scratch).map_err(|_| Some(FfError::WorkerCrashed))?;
            let (Some(i), Some(o)) = (w.child.stdin.take(), w.child.stdout.take()) else {
                return Err(None);
            };
            self.pid.store(w.child.id(), SeqCst);
            *live = Some(Live {
                _w: w,
                input: BufWriter::new(i),
                output: BufReader::new(o),
                open: HashSet::new(),
            });
        }
        let Some(l) = live.as_mut() else { return Err(None) };
        let mut go = |a: &Ask| -> std::result::Result<(Answer, Vec<u8>), Option<FfError>> {
            self.due
                .store(self.begun.elapsed().as_millis() as u64 + limit(a), SeqCst);
            let r = send(&mut l.input, a, &[]).and_then(|_| receive::<Answer>(&mut l.output));
            self.due.store(0, SeqCst);
            r.map_err(|_| None)
        };
        if let Some(d) = doc {
            if !l.open.contains(&d.id) {
                let r = go(&Ask::Open {
                    id: d.id.clone(),
                    input: d.input.clone(),
                    edits: d.edits.clone(),
                    at: d.at,
                })?;
                if let Answer::Failed(e) = r.0 {
                    return Err(Some(e));
                }
                l.open.insert(d.id.clone());
                if matches!(ask, Ask::Open { .. }) {
                    return Ok(r);
                }
            }
        }
        if let Ask::Close { id } = ask {
            l.open.remove(id);
        }
        go(ask)
    }
    /// Stops the worker to free its memory. Documents reopen on the next request.
    pub fn release(&self) {
        if let Ok(mut l) = self.live.try_lock() {
            *l = None;
            self.pid.store(0, SeqCst);
        }
    }
    /// Gives up the present request, if there is one.
    pub fn cancel(&self) {
        let pid = self.pid.load(SeqCst);
        if self.due.load(SeqCst) != 0 && pid != 0 {
            self.unwanted.store(true, SeqCst);
            stop(pid);
        }
    }
    /// Stops the worker even while it is busy, for use when the application ends.
    pub fn end(&self) {
        let pid = self.pid.load(SeqCst);
        if self.due.load(SeqCst) != 0 && pid != 0 {
            self.late.store(true, SeqCst);
            stop(pid);
        }
        self.release();
    }
    /// Called periodically: ends a stuck request and stops a worker that had nothing to do for `idle`.
    pub fn tend(&self, idle: Duration) {
        let due = self.due.load(SeqCst);
        let pid = self.pid.load(SeqCst);
        if due != 0 && pid != 0 && self.begun.elapsed().as_millis() as u64 > due {
            self.late.store(true, SeqCst);
            stop(pid);
        }
        if self.running() && due == 0 && self.used.lock().is_ok_and(|u| u.elapsed() > idle) {
            self.release();
        }
    }
}
