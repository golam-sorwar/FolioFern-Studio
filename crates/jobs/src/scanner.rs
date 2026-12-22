//! Client of the worker that talks to scanners. Each request gets a process of its own.
use crate::process::{start, stop, Program};
use ff_core::{
    protocol::{receive, send},
    FfError, Result, ScanAnswer, ScanAsk,
};
use std::{
    io::BufReader,
    path::Path,
    sync::atomic::{AtomicU32, Ordering::SeqCst},
};

#[derive(Default)]
pub struct Scanning {
    /// The worker that is busy; 0 while there is none.
    pid: AtomicU32,
}
impl Scanning {
    /// Runs one request. Pages arrive one by one; the last answer is returned.
    pub fn ask(
        &self,
        exe: &Program,
        scratch: &Path,
        ask: &ScanAsk,
        mut page: impl FnMut(ScanAnswer),
    ) -> Result<ScanAnswer> {
        let mut w = start(exe, "scan", scratch)?;
        // Kept until the end, because the worker stops when it is closed.
        let mut input = w.child.stdin.take().ok_or(FfError::WorkerCrashed)?;
        let mut output = BufReader::new(w.child.stdout.take().ok_or(FfError::WorkerCrashed)?);
        let long = matches!(ask, ScanAsk::Scan(_));
        if long && self.pid.compare_exchange(0, w.child.id(), SeqCst, SeqCst).is_err() {
            return Err(FfError::invalid("a scan is already running"));
        }
        let r = send(&mut input, ask, &[]).map_err(FfError::from).and_then(|_| loop {
            match receive::<ScanAnswer>(&mut output) {
                Ok((a @ ScanAnswer::Page(_), _)) => page(a),
                Ok((a, _)) => return Ok(a),
                Err(_) => return Err(FfError::WorkerCrashed),
            }
        });
        if long && self.pid.swap(0, SeqCst) == 0 {
            return Err(FfError::Cancelled);
        }
        r
    }
    pub fn cancel(&self) {
        let p = self.pid.swap(0, SeqCst);
        if p != 0 {
            stop(p);
        }
    }
}
