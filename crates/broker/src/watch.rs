//! Folder rules: polls enabled folders and runs a recipe on files that have finished arriving.
use crate::{
    settings::{read, write},
    store::Broker,
    WatchRule,
};
use ff_core::{FfError, Result};
use ff_export::{files, Identity};
use serde::{Deserialize, Serialize};
use std::{
    collections::HashMap,
    path::PathBuf,
    sync::{Arc, Weak},
    time::Duration,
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
            (old.name, old.recipe, old.enabled, old.recursive) = (r.name, r.recipe, r.enabled, r.recursive);
        } else {
            let (source, target) = (self.folder(&r.source)?, self.folder(&r.target)?);
            let real = |p: &PathBuf| std::fs::canonicalize(p);
            // Writing results into the watched folder would process them again.
            if real(&target)?.starts_with(real(&source)?) {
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
        write(&self.watch_file(), &all)
    }
}

/// Files present when a rule starts are left alone; only later arrivals are processed.
pub fn run(b: Weak<Broker>) {
    let mut seen: HashMap<String, HashMap<PathBuf, (Identity, bool)>> = HashMap::new();
    loop {
        std::thread::sleep(EVERY);
        let Some(b): Option<Arc<Broker>> = b.upgrade() else {
            return;
        };
        let rules = b.watches();
        seen.retain(|k, _| rules.iter().any(|r| r.enabled && r.id == *k));
        for r in rules.iter().filter(|r| r.enabled) {
            // A disconnected drive is not an empty folder; everything already known stays known.
            let Ok(list) = files::collect(&r.source, r.recursive, None) else {
                continue;
            };
            let now: Vec<(PathBuf, Identity)> = list
                .into_iter()
                .filter_map(|p| Identity::of(&p).ok().map(|i| (p, i)))
                .collect();
            let Some(known) = seen.get_mut(&r.id) else {
                seen.insert(r.id.clone(), now.into_iter().map(|(p, i)| (p, (i, true))).collect());
                continue;
            };
            known.retain(|p, _| now.iter().any(|n| n.0 == *p));
            for (p, i) in now {
                match known.get_mut(&p) {
                    Some((old, done)) if *old == i => {
                        if !*done {
                            *done = true;
                            let _ = b.run_recipe(&r.recipe, &p, &r.target);
                        }
                    }
                    // New or still growing: wait for two identical looks.
                    _ => {
                        known.insert(p, (i, false));
                    }
                }
            }
        }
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
}
