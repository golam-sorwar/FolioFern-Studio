//! Folder rules: polls enabled folders and runs a recipe on files that have finished arriving.
//! Submission and completion are tracked separately so transient failures back off and retry
//! without losing unchanged files, and permanent failures remain visible until retried.
use crate::{
    settings::{read, write},
    store::Broker,
    WatchRule,
};
use ff_core::{
    ready::{Needs, Standing},
    FfError, JobState, Result, Warning, WatchFileState, WatchFileStatus,
};
use ff_export::{files, Identity};
use serde::{Deserialize, Serialize};
use std::{
    collections::{HashMap, HashSet},
    path::{Path, PathBuf},
    sync::{Arc, Weak},
    time::{Duration, Instant},
};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Stored {
    pub id: String,
    pub name: String,
    pub recipe: String,
    pub enabled: bool,
    #[serde(default)]
    pub recursive: bool,
    pub source: PathBuf,
    pub target: PathBuf,
}
impl Stored {
    pub fn show(&self) -> WatchRule {
        let n = |p: &PathBuf| {
            p.file_name()
                .map_or_else(|| "Folder".into(), |n| n.to_string_lossy().into_owned())
        };
        WatchRule {
            id: self.id.clone(),
            name: self.name.clone(),
            recipe: self.recipe.clone(),
            enabled: self.enabled,
            recursive: self.recursive,
            source: n(&self.source),
            target: n(&self.target),
        }
    }
}

const EVERY: Duration = Duration::from_secs(4);
const MAX_BACKOFF_ATTEMPTS: u32 = 5;

fn backoff_delay(attempts: u32) -> Duration {
    // 2s, 4s, 8s, 16s, 32s capped at 60s.
    let secs = (1u64 << attempts.min(5)).clamp(2, 60);
    Duration::from_secs(secs)
}

pub(crate) fn is_temporary(err: &FfError) -> bool {
    matches!(
        err,
        FfError::Io { .. }
            | FfError::DiskFull
            | FfError::LowSpace { .. }
            | FfError::WorkerCrashed
            | FfError::InputChanged
    )
}

/// Checks whether writing into `target` could feed back into `source`.
pub(crate) fn output_loops(source: &Path, target: &Path, recursive: bool) -> Result<bool> {
    let rs = std::fs::canonicalize(source)?;
    let rt = std::fs::canonicalize(target)?;
    Ok(rt == rs || rt.starts_with(&rs) || (recursive && rs.starts_with(&rt)))
}

#[derive(Debug, Clone)]
enum FileStage {
    Watching,
    Submitted {
        job_id: String,
        running: bool,
        needs: Option<Needs>,
        attempts: u32,
    },
    BackingOff {
        attempts: u32,
        next_retry: Instant,
        error: String,
        job_id: Option<String>,
    },
    Failed {
        attempts: u32,
        error: String,
        job_id: Option<String>,
        warnings: Vec<Warning>,
    },
    Done {
        job_id: Option<String>,
        warnings: Vec<Warning>,
    },
}

#[derive(Debug, Clone)]
struct Entry {
    identity: Identity,
    stage: FileStage,
}

#[derive(Default)]
pub(crate) struct Tracker {
    /// Rules whose initial folder baseline has been captured.
    initialized: HashSet<String>,
    /// Per rule -> per path state.
    entries: HashMap<String, HashMap<PathBuf, Entry>>,
    /// Rule-level errors (e.g. output loop detected after symlink change).
    rule_errors: HashMap<String, String>,
}

impl Tracker {
    pub(crate) fn statuses(&self) -> Vec<WatchFileStatus> {
        let mut out = Vec::new();
        for (rule_id, msg) in &self.rule_errors {
            out.push(WatchFileStatus {
                rule_id: rule_id.clone(),
                file_name: String::new(),
                state: WatchFileState::Failed,
                job_id: None,
                attempts: 0,
                temporary: false,
                error: Some(msg.clone()),
                warnings: vec![],
            });
        }
        for (rule_id, map) in &self.entries {
            for (path, entry) in map {
                let file_name = path
                    .file_name()
                    .map_or_else(|| "File".into(), |n| n.to_string_lossy().into_owned());
                let (state, job_id, attempts, temporary, error, warnings) = match &entry.stage {
                    FileStage::Watching => (WatchFileState::Watching, None, 0, false, None, vec![]),
                    FileStage::Submitted {
                        job_id,
                        running,
                        attempts,
                        ..
                    } => (
                        if *running {
                            WatchFileState::Running
                        } else {
                            WatchFileState::Queued
                        },
                        Some(job_id.clone()),
                        *attempts,
                        false,
                        None,
                        vec![],
                    ),
                    FileStage::BackingOff {
                        attempts,
                        error,
                        job_id,
                        ..
                    } => (
                        WatchFileState::BackingOff,
                        job_id.clone(),
                        *attempts,
                        true,
                        Some(error.clone()),
                        vec![],
                    ),
                    FileStage::Failed {
                        attempts,
                        error,
                        job_id,
                        warnings,
                    } => (
                        WatchFileState::Failed,
                        job_id.clone(),
                        *attempts,
                        false,
                        Some(error.clone()),
                        warnings.clone(),
                    ),
                    FileStage::Done { job_id, warnings } => {
                        (WatchFileState::Done, job_id.clone(), 0, false, None, warnings.clone())
                    }
                };
                out.push(WatchFileStatus {
                    rule_id: rule_id.clone(),
                    file_name,
                    state,
                    job_id,
                    attempts,
                    temporary,
                    error,
                    warnings,
                });
            }
        }
        out.sort_by(|a, b| a.rule_id.cmp(&b.rule_id).then(a.file_name.cmp(&b.file_name)));
        out
    }

    pub(crate) fn retry(&mut self, rule_id: &str, file_name: &str) -> Result<()> {
        let map = self
            .entries
            .get_mut(rule_id)
            .ok_or_else(|| FfError::invalid("the folder rule is not active"))?;
        let target = map
            .iter_mut()
            .find(|(p, _)| p.file_name().is_some_and(|n| n.to_string_lossy() == file_name))
            .ok_or_else(|| FfError::invalid("the file is no longer in the watched folder"))?;
        match target.1.stage {
            FileStage::Failed { .. } | FileStage::BackingOff { .. } => {
                // Next poll will submit immediately once identity still matches.
                target.1.stage = FileStage::Watching;
                Ok(())
            }
            FileStage::Submitted { .. } => Err(FfError::invalid("this file is already queued or running")),
            _ => Ok(()),
        }
    }
}

impl Broker {
    fn watch_file(&self) -> PathBuf {
        self.config().join("folders.json")
    }
    pub(crate) fn watches(&self) -> Vec<Stored> {
        read(&self.watch_file()).unwrap_or_default()
    }
    pub(crate) fn save_watch(&self, r: WatchRule) -> Result<()> {
        let mut all = self.watches();
        if r.name.trim().is_empty() || r.name.len() > 80 {
            return Err(FfError::invalid("give the rule a name"));
        }
        self.recipe(&r.recipe)?;
        if let Some(old) = all.iter_mut().find(|w| w.id == r.id) {
            if r.recursive && output_loops(&old.source, &old.target, true).unwrap_or(false) {
                return Err(FfError::invalid(
                    "the watched folder and results folder overlap; choose separate folders",
                ));
            }
            (old.name, old.recipe, old.enabled, old.recursive) = (r.name, r.recipe, r.enabled, r.recursive);
        } else {
            let (source, target) = (self.folder(&r.source)?, self.folder(&r.target)?);
            if output_loops(&source, &target, r.recursive)? {
                return Err(FfError::invalid("choose a results folder outside the watched folder"));
            }
            all.push(Stored {
                id: ff_jobs::id(),
                name: r.name,
                recipe: r.recipe,
                enabled: r.enabled,
                recursive: r.recursive,
                source,
                target,
            });
        }
        write(&self.watch_file(), &all)
    }
    pub(crate) fn delete_watch(&self, id: &str) -> Result<()> {
        let mut all = self.watches();
        all.retain(|w| w.id != id);
        let mut tracker = self.watch_state.lock().unwrap_or_else(|e| e.into_inner());
        tracker.initialized.remove(id);
        tracker.entries.remove(id);
        tracker.rule_errors.remove(id);
        write(&self.watch_file(), &all)
    }
    pub(crate) fn watch_statuses(&self) -> Vec<WatchFileStatus> {
        self.watch_state.lock().unwrap_or_else(|e| e.into_inner()).statuses()
    }
    pub(crate) fn retry_watch(&self, rule_id: &str, file_name: &str) -> Result<()> {
        self.watch_state
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .retry(rule_id, file_name)
    }

    /// Runs one watch cycle immediately. Used by the background loop and deterministic tests.
    pub fn poll_watches_once(&self) {
        self.poll_watches_at(Instant::now());
    }

    /// Runs one watch cycle at a caller-supplied timestamp so backoff behaviour can be tested deterministically.
    pub fn poll_watches_at(&self, now: Instant) {
        let rules = self.watches();
        let active_ids: HashSet<&str> = rules.iter().filter(|r| r.enabled).map(|r| r.id.as_str()).collect();
        {
            let mut tracker = self.watch_state.lock().unwrap_or_else(|e| e.into_inner());
            tracker.initialized.retain(|k| active_ids.contains(k.as_str()));
            tracker.entries.retain(|k, _| active_ids.contains(k.as_str()));
            tracker.rule_errors.retain(|k, _| active_ids.contains(k.as_str()));
        }

        for r in rules.iter().filter(|r| r.enabled) {
            // 1. Check active submissions first so completed jobs update even if source temporarily flickers.
            let active_jobs: Vec<(PathBuf, String, Option<Needs>, u32)> = {
                let tracker = self.watch_state.lock().unwrap_or_else(|e| e.into_inner());
                tracker
                    .entries
                    .get(&r.id)
                    .map(|m| {
                        m.iter()
                            .filter_map(|(p, e)| match &e.stage {
                                FileStage::Submitted {
                                    job_id,
                                    needs,
                                    attempts,
                                    ..
                                } => Some((p.clone(), job_id.clone(), needs.clone(), *attempts)),
                                _ => None,
                            })
                            .collect()
                    })
                    .unwrap_or_default()
            };
            for (path, job_id, needs, attempts) in active_jobs {
                let Ok(snap) = self.queue.snapshot(&job_id) else {
                    continue;
                };
                let next_stage = match snap.state {
                    JobState::Queued => Some(FileStage::Submitted {
                        job_id: job_id.clone(),
                        running: false,
                        needs: needs.clone(),
                        attempts,
                    }),
                    JobState::Running | JobState::Paused | JobState::Verifying | JobState::Committing => {
                        Some(FileStage::Submitted {
                            job_id: job_id.clone(),
                            running: true,
                            needs: needs.clone(),
                            attempts,
                        })
                    }
                    JobState::Completed => {
                        let warnings: Vec<Warning> = snap
                            .items
                            .iter()
                            .flat_map(|i| i.outputs.iter().flat_map(|o| o.facts.warnings.clone()))
                            .collect();
                        if let Some(n) = &needs {
                            match self.verify_watch_job(&job_id, n) {
                                Ok(verdicts) => {
                                    let failed: Vec<String> = verdicts
                                        .iter()
                                        .filter(|v| v.state == Standing::Failed)
                                        .map(|v| format!("{}: wanted {}, found {}", v.check, v.wanted, v.found))
                                        .collect();
                                    if failed.is_empty() {
                                        Some(FileStage::Done {
                                            job_id: Some(job_id.clone()),
                                            warnings,
                                        })
                                    } else {
                                        Some(FileStage::Failed {
                                            attempts: attempts + 1,
                                            error: failed.join("; "),
                                            job_id: Some(job_id.clone()),
                                            warnings,
                                        })
                                    }
                                }
                                Err(e) => Some(if is_temporary(&e) && attempts + 1 < MAX_BACKOFF_ATTEMPTS {
                                    FileStage::BackingOff {
                                        attempts: attempts + 1,
                                        next_retry: now + backoff_delay(attempts + 1),
                                        error: e.to_string(),
                                        job_id: Some(job_id.clone()),
                                    }
                                } else {
                                    FileStage::Failed {
                                        attempts: attempts + 1,
                                        error: e.to_string(),
                                        job_id: Some(job_id.clone()),
                                        warnings,
                                    }
                                }),
                            }
                        } else {
                            Some(FileStage::Done {
                                job_id: Some(job_id.clone()),
                                warnings,
                            })
                        }
                    }
                    JobState::Failed | JobState::Cancelled => {
                        let err = snap
                            .items
                            .iter()
                            .find_map(|i| i.error.clone())
                            .unwrap_or(FfError::Cancelled);
                        let next_attempts = attempts + 1;
                        if is_temporary(&err) && next_attempts < MAX_BACKOFF_ATTEMPTS {
                            Some(FileStage::BackingOff {
                                attempts: next_attempts,
                                next_retry: now + backoff_delay(next_attempts),
                                error: err.to_string(),
                                job_id: Some(job_id.clone()),
                            })
                        } else {
                            Some(FileStage::Failed {
                                attempts: next_attempts,
                                error: err.to_string(),
                                job_id: Some(job_id.clone()),
                                warnings: vec![],
                            })
                        }
                    }
                };
                if let Some(stage) = next_stage {
                    let mut tracker = self.watch_state.lock().unwrap_or_else(|e| e.into_inner());
                    if let Some(entry) = tracker.entries.get_mut(&r.id).and_then(|m| m.get_mut(&path)) {
                        entry.stage = stage;
                    }
                }
            }

            // 2. Detect output loops on every cycle (catches symlink changes after saving).
            match output_loops(&r.source, &r.target, r.recursive) {
                Ok(true) => {
                    let mut tracker = self.watch_state.lock().unwrap_or_else(|e| e.into_inner());
                    tracker.rule_errors.insert(
                        r.id.clone(),
                        "output folder overlaps watched folder; rule paused to prevent loop".into(),
                    );
                    continue;
                }
                Ok(false) => {
                    let mut tracker = self.watch_state.lock().unwrap_or_else(|e| e.into_inner());
                    tracker.rule_errors.remove(&r.id);
                }
                Err(_) => {
                    // Source or target temporarily disconnected (e.g. removable drive): preserve baseline!
                    continue;
                }
            }

            // 3. Collect files. A disconnected drive is not an empty folder: keep all known entries.
            let Ok(list) = files::collect(&r.source, r.recursive, None) else {
                continue;
            };
            let current: Vec<(PathBuf, Identity)> = list
                .into_iter()
                .filter_map(|p| Identity::of(&p).ok().map(|i| (p, i)))
                .collect();

            // 4. First poll captures initial folder baseline without processing pre-existing files.
            let to_submit: Vec<(PathBuf, Identity, u32)> = {
                let mut tracker = self.watch_state.lock().unwrap_or_else(|e| e.into_inner());
                if !tracker.initialized.contains(&r.id) {
                    tracker.initialized.insert(r.id.clone());
                    let map = current
                        .into_iter()
                        .map(|(p, identity)| {
                            (
                                p,
                                Entry {
                                    identity,
                                    stage: FileStage::Done {
                                        job_id: None,
                                        warnings: vec![],
                                    },
                                },
                            )
                        })
                        .collect();
                    tracker.entries.insert(r.id.clone(), map);
                    continue;
                }
                let known = tracker.entries.entry(r.id.clone()).or_default();
                let current_paths: HashSet<&PathBuf> = current.iter().map(|(p, _)| p).collect();
                // Keep active submissions even if the source briefly disappears, remove vanished idle files.
                known.retain(|p, e| current_paths.contains(p) || matches!(e.stage, FileStage::Submitted { .. }));

                let mut ready = Vec::new();
                for (p, i) in current {
                    match known.get_mut(&p) {
                        Some(entry) => {
                            let same = entry.identity == i || entry.identity.looks_like(&i);
                            if !same {
                                // Never reprocess while queued or running; wait until active job ends.
                                if !matches!(entry.stage, FileStage::Submitted { .. }) {
                                    entry.identity = i;
                                    entry.stage = FileStage::Watching;
                                }
                            } else {
                                // Update stored identity (e.g. after removable drive remount with new dev id).
                                entry.identity = i.clone();
                                match &entry.stage {
                                    FileStage::Watching => {
                                        ready.push((p, i, 0));
                                    }
                                    FileStage::BackingOff {
                                        attempts, next_retry, ..
                                    } if now >= *next_retry => {
                                        ready.push((p, i, *attempts));
                                    }
                                    // Submitted, Done, Failed, or BackingOff not yet due: leave untouched.
                                    _ => {}
                                }
                            }
                        }
                        None => {
                            // New arrival: wait for two identical looks to avoid half-written files.
                            known.insert(
                                p,
                                Entry {
                                    identity: i,
                                    stage: FileStage::Watching,
                                },
                            );
                        }
                    }
                }
                ready
            };

            // 5. Submit outside tracker lock so broker/worker calls never deadlock.
            for (p, _id, attempts) in to_submit {
                let stage = match self.run_recipe_with_needs(&r.recipe, &p, &r.target) {
                    Ok((job_id, needs)) => FileStage::Submitted {
                        job_id,
                        running: false,
                        needs,
                        attempts,
                    },
                    Err(err) => {
                        let next_attempts = attempts + 1;
                        if is_temporary(&err) && next_attempts < MAX_BACKOFF_ATTEMPTS {
                            FileStage::BackingOff {
                                attempts: next_attempts,
                                next_retry: now + backoff_delay(next_attempts),
                                error: err.to_string(),
                                job_id: None,
                            }
                        } else {
                            FileStage::Failed {
                                attempts: next_attempts,
                                error: err.to_string(),
                                job_id: None,
                                warnings: vec![],
                            }
                        }
                    }
                };
                let mut tracker = self.watch_state.lock().unwrap_or_else(|e| e.into_inner());
                if let Some(entry) = tracker.entries.get_mut(&r.id).and_then(|m| m.get_mut(&p)) {
                    entry.stage = stage;
                }
            }
        }
    }
}

/// Files present when a rule starts are left alone; only later arrivals are processed.
pub fn run(b: Weak<Broker>) {
    loop {
        std::thread::sleep(EVERY);
        let Some(b): Option<Arc<Broker>> = b.upgrade() else {
            return;
        };
        b.poll_watches_once();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn rules_saved_before_folders_inside_were_offered_still_load() {
        let r: Stored = serde_json::from_str(
            r#"{"id":"1","name":"Scans","recipe":"Small","enabled":true,"source":"/in","target":"/out"}"#,
        )
        .unwrap();
        assert!(r.enabled && !r.recursive);
    }

    #[test]
    fn output_loop_detection_catches_nested_and_identical_folders() {
        let dir = tempfile::tempdir().unwrap();
        let src = dir.path().join("in");
        let sub = src.join("sub");
        let out = dir.path().join("out");
        std::fs::create_dir_all(&sub).unwrap();
        std::fs::create_dir_all(&out).unwrap();
        assert!(output_loops(&src, &src, false).unwrap());
        assert!(output_loops(&src, &sub, false).unwrap());
        assert!(!output_loops(&sub, &src, false).unwrap());
        assert!(output_loops(&sub, &src, true).unwrap());
        assert!(!output_loops(&src, &out, true).unwrap());
    }
}
