//! Client of the viewing worker. Sessions live in the broker, so a crashed or idle worker is
//! replaced and its documents reopened without the user losing an edit.
use crate::process::{start, stop, Worker};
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
        atomic::{AtomicU32, AtomicU64, Ordering::SeqCst},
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
    exe: PathBuf,
    scratch: PathBuf,
    live: Mutex<Option<Live>>,
    pid: AtomicU32,
    busy: AtomicU64,
    used: Mutex<Instant>,
    begun: Instant,
}

const IDLE: Duration = Duration::from_secs(300);
/// No interactive request may take longer than this.
const HANG: u64 = 120_000;

impl Viewer {
    pub fn new(exe: PathBuf, scratch: PathBuf) -> Self {
        Self {
            exe,
            scratch,
            live: Mutex::new(None),
            pid: AtomicU32::new(0),
            busy: AtomicU64::new(0),
            used: Mutex::new(Instant::now()),
            begun: Instant::now(),
        }
    }
    pub fn running(&self) -> bool {
        self.pid.load(SeqCst) != 0
    }

    /// Sends one request. `doc` is reopened first if the current worker does not hold it.
    pub fn ask(&self, doc: Option<&Doc>, ask: Ask) -> Result<(Answer, Vec<u8>)> {
        let mut live = self.live.lock().unwrap_or_else(|e| e.into_inner());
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
                    last = FfError::WorkerCrashed;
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
            self.busy.store(self.begun.elapsed().as_millis() as u64 + 1, SeqCst);
            let r = send(&mut l.input, a, &[]).and_then(|_| receive::<Answer>(&mut l.output));
            self.busy.store(0, SeqCst);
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
    /// Called periodically: ends a stuck request and stops an idle worker.
    pub fn tend(&self) {
        let b = self.busy.load(SeqCst);
        if b != 0 && self.begun.elapsed().as_millis() as u64 > b + HANG {
            stop(self.pid.load(SeqCst));
        }
        if self.running() && b == 0 && self.used.lock().is_ok_and(|u| u.elapsed() > IDLE) {
            self.release();
        }
    }
}
