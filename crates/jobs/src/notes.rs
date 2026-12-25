//! Private notes about work in progress, so an unexpected end doesn't lose the rest of it.
//!
//! Each run of the application writes into a folder of its own. A note is one JSON file, and a list beside it
//! that only grows: one short line for each file that is over.
use ff_core::{FfError, Result};
use serde::{de::DeserializeOwned, Serialize};
use std::{
    fs::{self, OpenOptions},
    io::{BufRead, BufReader, Read, Write},
    path::{Path, PathBuf},
};

const LIMIT: u64 = 512 << 20;

/// Whether the run that a working folder belongs to still goes on: then it holds the lock in there.
///
/// The folder alone says nothing. One of a killed run stays when it can't be removed, as on Windows for as long
/// as a process that run had started keeps a file open.
pub fn goes_on(work: &Path) -> bool {
    fs::File::open(work.join("lock")).is_ok_and(|f| f.try_lock().is_err())
}

#[derive(Debug, Clone)]
pub struct Notes {
    root: PathBuf,
    /// Working folders of runs.
    work: PathBuf,
    run: String,
}
fn plain(n: &str) -> bool {
    !n.is_empty() && n.len() <= 64 && n.bytes().all(|c| c.is_ascii_alphanumeric())
}
fn private(p: &Path, append: bool) -> std::io::Result<fs::File> {
    let mut o = OpenOptions::new();
    o.create(true).append(append).write(true).truncate(!append);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        o.mode(0o600);
    }
    o.open(p)
}
impl Notes {
    pub fn new(root: PathBuf, work: PathBuf, run: &str) -> Self {
        Self {
            root,
            work,
            run: run.into(),
        }
    }
    fn own(&self, id: &str, ending: &str) -> PathBuf {
        self.root.join(&self.run).join(format!("{id}.{ending}"))
    }
    pub fn begin(&self, id: &str, what: &impl Serialize) -> Result<()> {
        let dir = self.root.join(&self.run);
        fs::create_dir_all(&dir)?;
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            for d in [&self.root, &dir] {
                fs::set_permissions(d, fs::Permissions::from_mode(0o700))?;
            }
        }
        let b = serde_json::to_vec(what).map_err(|_| FfError::invalid("note"))?;
        // Under another name until it is whole, so half a note is never read.
        let part = self.own(id, "part");
        let mut f = private(&part, false)?;
        f.write_all(&b)?;
        f.sync_all()?;
        fs::rename(part, self.own(id, "json"))?;
        Ok(())
    }
    /// Save all completed rows before replacing another run's recovery note.
    pub(crate) fn checkpoint(&self, id: &str, rows: impl Iterator<Item = impl Serialize>) -> Result<()> {
        let mut file = private(&self.own(id, "log"), false)?;
        for row in rows {
            serde_json::to_writer(&mut file, &row).map_err(|_| FfError::invalid("could not save transfer progress"))?;
            file.write_all(b"\n")?;
        }
        file.sync_all()?;
        Ok(())
    }

    /// Adds a line. Without a note there is nothing to add to.
    pub fn add(&self, id: &str, line: &impl Serialize) {
        if !self.own(id, "json").exists() {
            return;
        }
        // Work goes on when a line can't be written; that file is then only looked at again.
        let _ = serde_json::to_vec(line).map(|mut b| {
            b.push(b'\n');
            private(&self.own(id, "log"), true).and_then(|mut f| f.write_all(&b))
        });
    }
    pub fn end(&self, id: &str) {
        self.remove(&self.root.join(&self.run), id);
    }
    /// Everything this run has noted, when it ends in the usual way.
    pub fn end_all(&self) {
        let _ = fs::remove_dir_all(self.root.join(&self.run));
        let _ = fs::remove_dir(&self.root);
    }
    fn remove(&self, dir: &Path, id: &str) {
        for e in ["json", "log", "part"] {
            let _ = fs::remove_file(dir.join(format!("{id}.{e}")));
        }
        // These only succeed once the folders are empty.
        let _ = fs::remove_dir(dir);
        let _ = fs::remove_dir(&self.root);
    }

    /// Notes that runs which are over have left behind, as `run/id`.
    pub fn left(&self) -> Vec<String> {
        let mut out = vec![];
        for run in fs::read_dir(&self.root).into_iter().flatten().flatten() {
            let name = run.file_name().to_string_lossy().into_owned();
            if !plain(&name) || name == self.run || goes_on(&self.work.join(&name)) {
                continue;
            }
            for f in fs::read_dir(run.path()).into_iter().flatten().flatten() {
                let file = f.file_name().to_string_lossy().into_owned();
                if let Some(id) = file.strip_suffix(".json").filter(|i| plain(i)) {
                    out.push(format!("{name}/{id}"));
                }
            }
        }
        out.sort();
        out
    }
    fn place<'a>(&self, id: &'a str) -> Result<(PathBuf, &'a str)> {
        id.split_once('/')
            .filter(|(r, i)| plain(r) && plain(i) && *r != self.run)
            .map(|(r, i)| (self.root.join(r), i))
            .ok_or_else(|| FfError::invalid("interrupted work"))
    }
    /// A note and its lines. A line that was cut off by the end is left out.
    pub fn read<T: DeserializeOwned, L: DeserializeOwned>(&self, id: &str) -> Result<(T, Vec<L>)> {
        let gone = || FfError::invalid("this work is no longer known");
        let (dir, i) = self.place(id)?;
        let p = dir.join(format!("{i}.json"));
        if fs::metadata(&p).map_err(|_| gone())?.len() > LIMIT {
            return Err(gone());
        }
        let note = serde_json::from_slice(&fs::read(p)?).map_err(|_| gone())?;
        let lines = fs::File::open(dir.join(format!("{i}.log"))).map_or(vec![], |f| {
            BufReader::new(f.take(LIMIT))
                .split(b'\n')
                .map_while(std::result::Result::ok)
                .filter_map(|l| serde_json::from_slice(&l).ok())
                .collect()
        });
        Ok((note, lines))
    }
    pub fn forget(&self, id: &str) -> Result<()> {
        let (dir, i) = self.place(id)?;
        self.remove(&dir, i);
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn notes_outlive_a_crash_and_stay_inside_their_folder() {
        let t = tempfile::tempdir().unwrap();
        let notes = |run: &str| Notes::new(t.path().join("n"), t.path().join("work"), run);
        let (a, b) = (notes("run1"), notes("run2"));
        a.add("x", &1);
        a.begin("x", &["one", "two"]).unwrap();
        a.add("x", &1);
        a.add("x", &2);
        // The end came in the middle of a line.
        private(&a.own("x", "log"), true).unwrap().write_all(b"{\"cu").unwrap();
        fs::create_dir_all(t.path().join("work/run1")).unwrap();
        let lock = fs::File::create(t.path().join("work/run1/lock")).unwrap();
        lock.try_lock().unwrap();
        assert!(b.left().is_empty(), "that run still works");
        // The folder of a killed run can't always be removed, and it must not hide what is left.
        lock.unlock().unwrap();
        assert_eq!(b.left(), ["run1/x"]);
        fs::remove_dir_all(t.path().join("work/run1")).unwrap();
        assert_eq!(b.left(), ["run1/x"]);
        let (n, l): (Vec<String>, Vec<u32>) = b.read("run1/x").unwrap();
        assert_eq!((n.len(), l), (2, vec![1, 2]));
        assert!(b.forget("../run1/x").is_err() && b.read::<u8, u8>("run1/../x").is_err());
        b.forget("run1/x").unwrap();
        assert!(!t.path().join("n").exists());
    }
}
