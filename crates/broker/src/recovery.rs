//! Changes that were not saved yet, kept as the list of edits so a crash loses nothing.
//!
//! The document itself is never copied. Anything that holds a password, and any change to a
//! protected document, stays out of these files.
use crate::settings::{read_up_to, write};
use ff_core::{
    protocol::{Edit, Input},
    *,
};
use ff_export::Identity;
use serde::{Deserialize, Serialize};
use std::{
    fs,
    path::{Path, PathBuf},
    time::{SystemTime, UNIX_EPOCH},
};
use ts_rs::TS;

const LIMIT: u64 = 256 << 20;

#[derive(Serialize, Deserialize)]
pub struct Kept {
    pub path: PathBuf,
    pub name: String,
    pub revision: String,
    pub edits: Vec<Edit>,
    /// Seconds since 1970.
    pub when: u64,
}
/// A document whose changes were kept after the application ended unexpectedly.
#[derive(Debug, Clone, Serialize, Deserialize, TS)]
#[ts(export)]
#[serde(rename_all = "camelCase")]
pub struct Unsaved {
    pub id: String,
    pub name: String,
    pub changes: usize,
    /// Milliseconds since 1970.
    #[ts(type = "number")]
    pub when: u64,
}

pub struct Recovery {
    root: PathBuf,
    run: String,
}
fn plain(n: &str) -> bool {
    !n.is_empty() && n.len() <= 64 && n.bytes().all(|c| c.is_ascii_alphanumeric())
}
impl Recovery {
    /// `run` names this run; it is also the name of its working folder in `work`.
    pub fn new(cache: &Path, run: &str) -> Self {
        Self {
            root: cache.join("unsaved"),
            run: run.into(),
        }
    }
    pub fn root(&self) -> &Path {
        &self.root
    }
    fn own(&self) -> PathBuf {
        self.root.join(&self.run)
    }
    fn file(&self, s: &str) -> PathBuf {
        self.own().join(format!("{s}.json"))
    }

    /// Keeps the edits up to the first one that may not be written down.
    pub fn keep(&self, s: &str, input: &Input, revision: String, edits: &[Edit], scratch: &Path) -> Result<()> {
        let secret = |e: &Edit| e.op.holds_secret() || e.extras.iter().any(|i| !i.password.0.is_empty());
        let n = edits.iter().position(secret).unwrap_or(edits.len());
        if n == 0 || !input.password.0.is_empty() {
            self.drop(s);
            return Ok(());
        }
        fs::create_dir_all(self.own())?;
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            for d in [&self.root, &self.own()] {
                fs::set_permissions(d, fs::Permissions::from_mode(0o700))?;
            }
        }
        // A picture that was pasted lives in the working folder, which a crash takes along.
        let safe = |i: &Input| -> Result<Input> {
            if !i.path.starts_with(scratch) {
                return Ok(i.clone());
            }
            let name = i.path.file_name().unwrap_or_default().to_string_lossy().into_owned();
            let to = self.own().join(format!("{s}-{name}"));
            if !to.exists() {
                fs::copy(&i.path, &to)?;
            }
            Ok(Input { path: to, ..i.clone() })
        };
        let own = safe(input)?.path;
        let revision = if own == input.path {
            revision
        } else {
            crate::store::revision(&Identity::of(&own)?)
        };
        let kept = Kept {
            path: own,
            name: input.name.clone(),
            revision,
            edits: edits[..n]
                .iter()
                .map(|e| {
                    Ok(Edit {
                        op: e.op.clone(),
                        extras: e.extras.iter().map(safe).collect::<Result<_>>()?,
                    })
                })
                .collect::<Result<_>>()?,
            when: SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_secs()),
        };
        write(&self.file(s), &kept)
    }
    pub fn drop(&self, s: &str) {
        Self::remove(&self.own(), s);
    }
    fn remove(dir: &Path, s: &str) {
        let _ = fs::remove_file(dir.join(format!("{s}.json")));
        for e in fs::read_dir(dir).into_iter().flatten().flatten() {
            if e.file_name().to_string_lossy().starts_with(&format!("{s}-")) {
                let _ = fs::remove_file(e.path());
            }
        }
        // Only succeeds once the folders are empty.
        let _ = fs::remove_dir(dir);
        let _ = dir.parent().map(fs::remove_dir);
    }
    /// What runs that are over have left behind. A run that still works keeps its folder in `work`.
    pub fn list(&self, work: &Path) -> Vec<Unsaved> {
        let mut out = vec![];
        for run in fs::read_dir(&self.root).into_iter().flatten().flatten() {
            let name = run.file_name().to_string_lossy().into_owned();
            if !plain(&name) || name == self.run || work.join(&name).exists() {
                continue;
            }
            for f in fs::read_dir(run.path()).into_iter().flatten().flatten() {
                let file = f.file_name().to_string_lossy().into_owned();
                let Some(s) = file.strip_suffix(".json").filter(|s| plain(s)) else {
                    continue;
                };
                if let Some(k) = read_up_to::<Kept>(&f.path(), LIMIT) {
                    out.push(Unsaved {
                        id: format!("{name}/{s}"),
                        name: k.name,
                        changes: k.edits.len(),
                        when: k.when * 1000,
                    });
                }
            }
        }
        out.sort_by_key(|u| std::cmp::Reverse(u.when));
        out
    }
    fn split<'a>(&self, id: &'a str) -> Result<(PathBuf, &'a str)> {
        id.split_once('/')
            .filter(|(r, s)| plain(r) && plain(s) && *r != self.run)
            .map(|(r, s)| (self.root.join(r), s))
            .ok_or_else(|| FfError::invalid("unsaved document"))
    }
    pub fn get(&self, id: &str) -> Result<Kept> {
        let (dir, s) = self.split(id)?;
        read_up_to(&dir.join(format!("{s}.json")), LIMIT)
            .ok_or_else(|| FfError::invalid("the document is no longer available"))
    }
    pub fn forget(&self, id: &str) -> Result<()> {
        let (dir, s) = self.split(id)?;
        Self::remove(&dir, s);
        Ok(())
    }
    /// Everything of this run, when it ends in the usual way.
    pub fn end(&self) {
        let _ = fs::remove_dir_all(self.own());
        let _ = fs::remove_dir(&self.root);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn passwords_and_protected_documents_stay_out() {
        let d = tempfile::tempdir().unwrap();
        let r = Recovery::new(d.path(), "run1");
        let edit = |op: serde_json::Value| Edit {
            op: serde_json::from_value(op).unwrap(),
            extras: vec![],
        };
        let turn = || edit(serde_json::json!({"op":"rotate-pages","pages":"1","degrees":90}));
        let lock = edit(serde_json::json!({"op":"protect","user":"secret-word","owner":""}));
        let mut i = Input {
            path: "/a/b.pdf".into(),
            name: "b.pdf".into(),
            ..Default::default()
        };
        let work = d.path().join("work");
        r.keep("s1", &i, "x".into(), &[turn(), lock, turn()], &work).unwrap();
        assert!(!fs::read_to_string(r.file("s1")).unwrap().contains("secret-word"));
        let next = Recovery::new(d.path(), "run2");
        let l = next.list(&work);
        assert_eq!((l.len(), l[0].changes, l[0].name.as_str()), (1, 1, "b.pdf"));
        assert_eq!(next.get(&l[0].id).unwrap().path, i.path);
        // Another run that still works is left alone, and names cannot lead elsewhere.
        fs::create_dir_all(work.join("run1")).unwrap();
        assert!(next.list(&work).is_empty());
        assert!(next.get("../run1/s1").is_err() && next.forget("run1/../x").is_err());
        i.password = Secret("open".into());
        r.keep("s1", &i, "x".into(), &[turn()], &work).unwrap();
        assert!(!r.root.join("run1").exists());
    }
}
