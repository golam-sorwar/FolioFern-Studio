//! Batches that go straight into a folder, noted so that a crash doesn't lose track of the rest.
//!
//! Requests that hold a password, and files that were private copies, are never written down.
use ff_core::{protocol::Input, recipe::Conflict, *};
use ff_export::Identity;
use ff_jobs::{Item, Notes, Target};
use serde::{Deserialize, Serialize};
use std::{collections::HashSet, path::PathBuf};
use ts_rs::TS;

/// A batch that an unexpected end of the application interrupted.
#[derive(Debug, Clone, PartialEq, Serialize, TS)]
#[ts(export)]
pub struct Unfinished {
    pub id: String,
    /// Name of its first file, and of the folder for the results.
    pub name: String,
    pub folder: String,
    pub files: usize,
    pub done: usize,
}

#[derive(Serialize, Deserialize)]
struct Kept {
    name: String,
    inputs: Vec<Input>,
    guards: Vec<(PathBuf, Identity)>,
    steps: Vec<Operation>,
    pattern: String,
    to: PathBuf,
    conflict: Conflict,
    number: usize,
}
fn keep(i: usize, x: &Item) -> Option<Kept> {
    let Target::Folder(to, conflict) = &x.target else {
        return None;
    };
    let secret = x.steps.iter().any(Operation::holds_secret) || x.inputs.iter().any(|i| !i.password.0.is_empty());
    (!secret && x.private.is_empty()).then(|| Kept {
        name: x.name.clone(),
        inputs: x.inputs.clone(),
        guards: x.guards.clone(),
        steps: x.steps.clone(),
        pattern: x.pattern.clone(),
        to: to.clone(),
        conflict: *conflict,
        number: x.number.unwrap_or(i + 1),
    })
}

/// Notes a batch, when all of it may be written down.
pub fn begin(notes: &Notes, id: &str, items: &[Item]) {
    let all: Option<Vec<Kept>> = items.iter().enumerate().map(|(i, x)| keep(i, x)).collect();
    if let Some(all) = all {
        if notes.begin(id, &all).is_err() {
            notes.end(id);
        }
    }
}
/// Hears of every change in the queue.
pub fn heard(notes: &Notes, e: &JobEvent) {
    if e.state.finished() {
        notes.end(&e.job);
    } else if matches!(e.item.state, JobState::Completed | JobState::Cancelled) {
        notes.add(&e.job, &e.index);
    }
}

pub fn list(notes: &Notes) -> Vec<Unfinished> {
    let one = |id: String| {
        let (all, over) = notes.read::<Vec<Kept>, usize>(&id).ok()?;
        let first = all.first()?;
        Some(Unfinished {
            name: first.name.clone(),
            folder: first
                .to
                .file_name()
                .map_or_else(|| "Folder".into(), |n| n.to_string_lossy().into_owned()),
            files: all.len(),
            done: over.into_iter().collect::<HashSet<_>>().len(),
            id,
        })
    };
    notes.left().into_iter().filter_map(one).collect()
}
/// The files that were not over, as they would have been worked on.
pub fn rest(notes: &Notes, id: &str) -> Result<Vec<Item>> {
    let (all, over) = notes.read::<Vec<Kept>, usize>(id)?;
    let over: HashSet<usize> = over.into_iter().collect();
    let left = all.into_iter().enumerate().filter(|(i, _)| !over.contains(i));
    Ok(left
        .map(|(_, k)| Item {
            name: k.name,
            inputs: k.inputs,
            guards: k
                .guards
                .into_iter()
                .map(|(p, old)| {
                    // A drive may have another number after a new start; length and time still have to agree.
                    let now = Identity::of(&p).ok().filter(|n| n.looks_like(&old));
                    (p, now.unwrap_or(old))
                })
                .collect(),
            steps: k.steps,
            pattern: k.pattern,
            target: Target::Folder(k.to, k.conflict),
            private: vec![],
            number: Some(k.number),
        })
        .collect())
}
