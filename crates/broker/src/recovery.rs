//! Changes that were not saved yet, kept as the list of edits so a crash loses nothing.
//!
//! The document itself is never copied. Anything that holds a password, and any change to a
//! protected document, stays out of these files.
use crate::settings::{read_up_to, write, write_with};
use ff_core::{
    protocol::{Edit, Input},
    *,
};
use ff_export::Identity;
use serde::{Deserialize, Serialize};
use std::{
    fs,
    io::{self, BufRead, BufReader, BufWriter, Read, Write},
    path::{Path, PathBuf},
    time::{SystemTime, UNIX_EPOCH},
};
use ts_rs::TS;

const LIMIT: u64 = 256 << 20;

/// A checkpoint that the reader cannot reopen must never replace a usable one.
fn write_review(path: &Path, value: &impl Serialize, limit: u64) -> Result<()> {
    struct Bounded<'a> {
        file: &'a mut fs::File,
        left: u64,
    }
    impl Write for Bounded<'_> {
        fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
            if buf.len() as u64 > self.left {
                return Err(io::Error::other("too much data for a recovery copy"));
            }
            let n = self.file.write(buf)?;
            self.left -= n as u64;
            Ok(n)
        }
        fn flush(&mut self) -> io::Result<()> {
            self.file.flush()
        }
    }
    write_with(path, |file| {
        let mut out = BufWriter::new(Bounded { file, left: limit });
        serde_json::to_writer(&mut out, value).map_err(io::Error::from)?;
        Ok(out.flush()?)
    })
}

#[derive(Serialize, Deserialize)]
pub struct Kept {
    pub path: PathBuf,
    pub name: String,
    pub revision: String,
    pub edits: Vec<Edit>,
    /// Seconds since 1970.
    pub when: u64,
}
/// The first line of the notes on a Markdown document. The steps since its private copy follow, one a line.
#[derive(Serialize, Deserialize)]
pub struct Draft {
    pub path: Option<PathBuf>,
    pub name: String,
    /// A mark of the file as it was read or written last.
    pub known: Option<u64>,
    pub agreed: Option<bool>,
    pub folders: Vec<PathBuf>,
    pub files: Vec<PathBuf>,
    /// Seconds since 1970.
    pub when: u64,
}
/// One side of a comparison under review: the file it was read from, or the name under which the
/// table itself is kept when no file holds it.
#[derive(Serialize, Deserialize)]
pub enum Side {
    Empty,
    File {
        path: PathBuf,
        name: String,
        revision: String,
        options: DataImportOptions,
    },
    Table(String),
}
/// A table may already have a preview while the next changes are still queued.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TransformDraft {
    pub steps: Vec<TransformStep>,
    pub applied: Vec<TransformStep>,
    pub saved: bool,
}
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Transforms {
    pub left: TransformDraft,
    pub right: TransformDraft,
}
impl Transforms {
    fn changes(&self) -> usize {
        [&self.left, &self.right]
            .into_iter()
            .filter(|t| !t.saved)
            .map(|t| t.steps.len())
            .sum()
    }
}
/// The decisions on a comparison that were not saved, and what to compare again to apply them.
#[derive(Serialize, Deserialize)]
pub struct Review {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub transforms: Option<Transforms>,
    pub name: String,
    pub left: Side,
    pub right: Side,
    pub options: ReconcileOptions,
    pub decisions: Vec<ManualDecision>,
    /// The page's mark of the result the decisions were made on.
    pub check: String,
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

/// Only parts made by the current attempt may be rolled back if a later side or the review fails.
#[derive(Default)]
pub(crate) struct ReviewParts(Vec<(PathBuf, Identity)>);

impl Drop for ReviewParts {
    fn drop(&mut self) {
        for (path, expected) in &self.0 {
            if expected.check(path).is_ok() {
                let _ = fs::remove_file(path);
            }
        }
    }
}

pub struct Recovery {
    root: PathBuf,
    run: String,
}
fn now() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_secs())
}
fn line(v: &impl Serialize) -> Result<Vec<u8>> {
    let mut l = serde_json::to_vec(v).map_err(|_| FfError::invalid("unsaved document"))?;
    l.push(b'\n');
    Ok(l)
}
pub(crate) fn plain(n: &str) -> bool {
    !n.is_empty() && n.len() <= 64 && n.bytes().all(|c| c.is_ascii_alphanumeric())
}
fn media_name(name: &str) -> bool {
    matches!(name, "Screen recording.mp4" | "Screen recording.webm")
        || name
            .strip_prefix("Scanned page ")
            .and_then(|n| n.strip_suffix(".png"))
            .is_some_and(|n| !n.is_empty() && n.bytes().all(|b| b.is_ascii_digit()))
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

    /// Makes the folder of this run, for its owner alone.
    fn ready(&self) -> Result<()> {
        fs::create_dir_all(self.own())?;
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            for d in [&self.root, &self.own()] {
                fs::set_permissions(d, fs::Permissions::from_mode(0o700))?;
            }
        }
        Ok(())
    }

    // Raw pages and recordings have no original outside the working folder.
    // The second name survives removal of the dead process's workspace without
    // duplicating a potentially large stream. Only broker-generated names are used.
    pub(crate) fn keep_media(&self, key: &str, path: &Path) -> Result<()> {
        self.ready()?;
        let name = path
            .file_name()
            .and_then(|n| n.to_str())
            .ok_or_else(|| FfError::invalid("recovery name"))?;
        if !plain(key) || !media_name(name) {
            return Err(FfError::invalid("recovery name"));
        }
        let dest = self.own().join(format!("{key}-{name}"));
        fs::hard_link(path, dest)?;
        Ok(())
    }

    pub(crate) fn media(&self, id: &str) -> Option<PathBuf> {
        let (dir, key) = self.split(id).ok()?;
        if !fs::symlink_metadata(&dir).ok()?.is_dir() {
            return None;
        }
        let prefix = format!("{key}-");
        fs::read_dir(dir).ok()?.flatten().find_map(|f| {
            let name = f.file_name().into_string().ok()?;
            (media_name(name.strip_prefix(&prefix)?) && f.file_type().ok()?.is_file() && f.metadata().ok()?.len() > 0)
                .then(|| f.path())
        })
    }

    pub(crate) fn clear_inactive(&self, work: &Path) -> Result<()> {
        self.end();
        if !self.root.try_exists()? {
            return Ok(());
        }
        for entry in fs::read_dir(&self.root)? {
            let entry = entry?;
            let name = entry.file_name().to_string_lossy().into_owned();
            if plain(&name) && entry.file_type()?.is_dir() && !ff_jobs::notes::goes_on(&work.join(&name)) {
                fs::remove_dir_all(entry.path())?;
            }
        }
        let _ = fs::remove_dir(&self.root);
        Ok(())
    }

    /// Notes a Markdown document: a copy of the bytes the steps begin with, and the steps.
    pub fn keep_draft(&self, s: &str, mut d: Draft, base: &Path, steps: &[MdStep]) -> Result<()> {
        self.ready()?;
        d.when = now();
        fs::copy(base, self.own().join(format!("{s}-base")))?;
        let mut out = line(&d)?;
        for x in steps {
            out.extend(line(x)?);
        }
        // Read only once it is whole.
        let part = self.own().join(format!("{s}-part"));
        fs::write(&part, out)?;
        Ok(fs::rename(part, self.own().join(format!("{s}-log")))?)
    }
    /// Adds steps, so that a long document is not written again for every letter.
    pub fn add_steps(&self, s: &str, steps: &[MdStep]) -> Result<()> {
        let mut out = vec![];
        for x in steps {
            out.extend(line(x)?);
        }
        let mut f = fs::OpenOptions::new()
            .append(true)
            .open(self.own().join(format!("{s}-log")))?;
        Ok(f.write_all(&out)?)
    }
    pub fn has_draft(&self, id: &str) -> bool {
        self.split(id)
            .is_ok_and(|(dir, s)| dir.join(format!("{s}-log")).is_file())
    }
    /// The notes on a document, its copy, and the steps. A last line that was cut off is left out.
    pub fn draft(&self, id: &str) -> Result<(Draft, PathBuf, Vec<MdStep>)> {
        let gone = || FfError::invalid("the document is no longer available");
        let (dir, s) = self.split(id)?;
        let log = dir.join(format!("{s}-log"));
        if fs::metadata(&log)?.len() > LIMIT {
            return Err(gone());
        }
        let all = fs::read(log)?;
        let mut lines = all.split(|b| *b == b'\n');
        let d = lines
            .next()
            .and_then(|l| serde_json::from_slice(l).ok())
            .ok_or_else(gone)?;
        let steps = lines.map_while(|l| serde_json::from_slice(l).ok()).collect();
        Ok((d, dir.join(format!("{s}-base")), steps))
    }
    fn draft_shown(file: &Path, id: String) -> Option<Unsaved> {
        let mut f = BufReader::new(fs::File::open(file).ok()?);
        let mut first = String::new();
        (&mut f).take(1 << 20).read_line(&mut first).ok()?;
        let d: Draft = serde_json::from_str(&first).ok()?;
        Some(Unsaved {
            id,
            name: d.name,
            changes: f.split(b'\n').count(),
            when: d.when * 1000,
        })
    }

    /// A copy of a file that would not outlive a crash, or a table that no file holds.
    pub(crate) fn keep_part(
        &self,
        s: &str,
        pending: &mut ReviewParts,
        put: impl FnOnce(&Path) -> Result<()>,
    ) -> Result<PathBuf> {
        self.ready()?;
        let n = ff_jobs::id();
        // Under another name until it is whole, so that a full disk leaves no half of it.
        let (part, to) = (
            self.own().join(format!("{s}-part-{n}")),
            self.own().join(format!("{s}-{n}")),
        );
        let identity = put(&part)
            .and_then(|()| {
                let f = fs::OpenOptions::new().write(true).open(&part)?;
                f.sync_all()?;
                let identity = Identity::of_file(&f)?;
                drop(f);
                fs::rename(&part, &to)?;
                Ok(identity)
            })
            .inspect_err(|_| {
                let _ = fs::remove_file(&part);
            })?;
        pending.0.push((to.clone(), identity));
        Ok(to)
    }
    pub(crate) fn keep_table(&self, s: &str, pending: &mut ReviewParts, table: &DataTable) -> Result<PathBuf> {
        self.keep_part(s, pending, |p| write_review(p, table, LIMIT))
    }
    /// Notes a review. The notes before stay until these are on the disk, and only then do the parts
    /// that nothing refers to any more go.
    pub(crate) fn keep_review(&self, s: &str, r: &mut Review, mut pending: ReviewParts) -> Result<()> {
        self.ready()?;
        r.when = now();
        #[cfg(unix)]
        if !pending.0.is_empty() {
            fs::File::open(self.own())?.sync_all()?;
        }
        write_review(&self.own().join(format!("{s}.review")), r, LIMIT)?;
        // Once the rename succeeds, even a subsequent sync failure must leave the new rows intact.
        pending.0.clear();
        self.settle(s)?;
        let used: Vec<PathBuf> = [&r.left, &r.right]
            .iter()
            .filter_map(|side| match side {
                Side::Empty => None,
                Side::File { path, .. } => Some(path.clone()),
                Side::Table(name) => Some(self.own().join(name)),
            })
            .collect();
        for e in fs::read_dir(self.own())?.flatten() {
            if e.file_name().to_string_lossy().starts_with(&format!("{s}-")) && !used.contains(&e.path()) {
                let _ = fs::remove_file(e.path());
            }
        }
        Ok(())
    }
    /// The notes of this run on a review.
    pub fn own_review(&self, s: &str) -> Option<Review> {
        read_up_to(&self.own().join(format!("{s}.review")), LIMIT)
    }
    pub fn has_review(&self, id: &str) -> bool {
        self.split(id)
            .is_ok_and(|(dir, s)| dir.join(format!("{s}.review")).is_file())
    }
    /// A review that an earlier run left, and the folder its parts are in.
    pub fn review(&self, id: &str) -> Result<(Review, PathBuf)> {
        let (dir, s) = self.split(id)?;
        let r = read_up_to(&dir.join(format!("{s}.review")), LIMIT)
            .ok_or_else(|| FfError::invalid("the comparison is no longer available"))?;
        Ok((r, dir))
    }
    /// A table that was kept for a review.
    pub fn table(dir: &Path, name: &str) -> Result<DataTable> {
        Some(name)
            .filter(|n| n.split('-').all(plain))
            .and_then(|n| read_up_to(&dir.join(n), LIMIT))
            .ok_or_else(|| FfError::invalid("the comparison is no longer available"))
    }

    /// Keeps the edits up to the first one that may not be written down.
    pub fn keep(&self, s: &str, input: &Input, revision: String, edits: &[Edit], scratch: &Path) -> Result<()> {
        let secret = |e: &Edit| e.op.holds_secret() || e.extras.iter().any(|i| !i.password.0.is_empty());
        let n = edits.iter().position(secret).unwrap_or(edits.len());
        if n == 0 || !input.password.0.is_empty() {
            self.drop(s);
            return Ok(());
        }
        self.ready()?;
        // A picture that was pasted lives in the working folder, which a crash takes along.
        let safe = |i: &Input| -> Result<Input> {
            if !i.path.starts_with(scratch) {
                return Ok(i.clone());
            }
            let name = i.path.file_name().unwrap_or_default().to_string_lossy().into_owned();
            let to = self.own().join(format!("{s}-{name}"));
            if !to.exists() {
                // Under another name until it is whole, so that a full disk leaves no half a
                // picture that a later note would rely on.
                let part = self.own().join(format!("{s}-part-{name}"));
                if let Err(e) = fs::copy(&i.path, &part).and_then(|_| fs::rename(&part, &to)) {
                    let _ = fs::remove_file(&part);
                    return Err(e.into());
                }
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
            when: now(),
        };
        write(&self.file(s), &kept)
    }
    /// Makes sure that what is kept for `s` is on the disk, so that an older copy may go.
    pub fn settle(&self, s: &str) -> Result<()> {
        let entries = match fs::read_dir(self.own()) {
            Ok(entries) => entries,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(()),
            Err(e) => return Err(e.into()),
        };
        for e in entries {
            let e = e?;
            let name = e.file_name().to_string_lossy().into_owned();
            if name.starts_with(&format!("{s}.")) || name.starts_with(&format!("{s}-")) {
                // Windows only flushes a file that is open for writing.
                fs::OpenOptions::new().write(true).open(e.path())?.sync_all()?;
            }
        }
        #[cfg(unix)]
        fs::File::open(self.own())?.sync_all()?;
        Ok(())
    }
    pub fn drop(&self, s: &str) {
        Self::remove(&self.own(), s);
    }
    fn remove(dir: &Path, s: &str) {
        let _ = fs::remove_file(dir.join(format!("{s}.json")));
        let _ = fs::remove_file(dir.join(format!("{s}.review")));
        for e in fs::read_dir(dir).into_iter().flatten().flatten() {
            if e.file_name().to_string_lossy().starts_with(&format!("{s}-")) {
                let _ = fs::remove_file(e.path());
            }
        }
        // Only succeeds once the folders are empty.
        let _ = fs::remove_dir(dir);
        let _ = dir.parent().map(fs::remove_dir);
    }
    /// What runs that are over have left behind. A run that still works holds the lock of its folder in `work`.
    pub fn list(&self, work: &Path) -> Vec<Unsaved> {
        let mut out = vec![];
        for run in fs::read_dir(&self.root).into_iter().flatten().flatten() {
            let name = run.file_name().to_string_lossy().into_owned();
            if !plain(&name) || name == self.run || ff_jobs::notes::goes_on(&work.join(&name)) {
                continue;
            }
            for f in fs::read_dir(run.path()).into_iter().flatten().flatten() {
                let file = f.file_name().to_string_lossy().into_owned();
                if let Some((key, title)) = file.split_once('-').filter(|(k, n)| plain(k) && media_name(n)) {
                    if let Ok(meta) = fs::symlink_metadata(f.path()) {
                        if meta.is_file() && meta.len() > 0 {
                            out.push(Unsaved {
                                id: format!("{name}/{key}"),
                                name: title.to_owned(),
                                changes: 0,
                                when: meta
                                    .modified()
                                    .ok()
                                    .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
                                    .map_or(0, |t| t.as_millis() as u64),
                            });
                        }
                    }
                    continue;
                }
                if let Some(s) = file.strip_suffix("-log").filter(|s| plain(s)) {
                    out.extend(Self::draft_shown(&f.path(), format!("{name}/{s}")));
                    continue;
                }
                if let Some(s) = file.strip_suffix(".review").filter(|s| plain(s)) {
                    if let Some(r) = read_up_to::<Review>(&f.path(), LIMIT) {
                        out.push(Unsaved {
                            id: format!("{name}/{s}"),
                            name: if r.decisions.is_empty() && !r.check.is_empty() {
                                format!("{} (no decisions)", r.name)
                            } else {
                                r.name
                            },
                            changes: r.decisions.len() + r.transforms.as_ref().map_or(0, Transforms::changes),
                            when: r.when * 1000,
                        });
                    }
                    continue;
                }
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
    fn a_failed_second_side_removes_only_the_new_parts() {
        let d = tempfile::tempdir().unwrap();
        let recovery = Recovery::new(d.path(), "current");
        recovery.ready().unwrap();
        let old = recovery.own().join("draft-old");
        let checkpoint = recovery.own().join("draft.review");
        fs::write(&old, b"previous rows").unwrap();
        fs::write(&checkpoint, b"previous review").unwrap();
        let attempt = || -> Result<()> {
            let mut pending = ReviewParts::default();
            recovery.keep_part("draft", &mut pending, |p| Ok(fs::write(p, b"new rows")?))?;
            recovery.keep_part("draft", &mut pending, |p| write_review(p, &"too large", 1))?;
            Ok(())
        };
        for _ in 0..2 {
            assert!(attempt().is_err());
            assert_eq!(fs::read(&old).unwrap(), b"previous rows");
            assert_eq!(fs::read(&checkpoint).unwrap(), b"previous review");
            assert_eq!(fs::read_dir(recovery.own()).unwrap().count(), 2);
        }
    }

    #[test]
    fn oversized_review_does_not_replace_the_last_readable_checkpoint() {
        let d = tempfile::tempdir().unwrap();
        let path = d.path().join("steps.review");
        let prior = serde_json::json!({"steps":["sort","append"]});
        let limit = serde_json::to_vec(&prior).unwrap().len() as u64;
        write_review(&path, &prior, limit).unwrap();
        for next in [
            serde_json::json!({"steps":["sort","append!"]}),
            serde_json::json!("x".repeat(32_768)),
        ] {
            assert!(write_review(&path, &next, limit).is_err());
            assert_eq!(read_up_to(&path, limit), Some(prior.clone()));
            assert_eq!(fs::read_dir(d.path()).unwrap().count(), 1);
        }
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            assert_eq!(fs::metadata(&path).unwrap().permissions().mode() & 0o077, 0);
        }
    }

    /// A full disk must leave no half a picture behind for the next note to rely on.
    #[cfg(target_os = "linux")]
    #[test]
    fn a_picture_that_did_not_fit_is_copied_whole_the_next_time() {
        use std::process::Command;
        let d = tempfile::tempdir().unwrap();
        let drive = d.path().join("cache");
        let work = d.path().join("work");
        fs::create_dir_all(&drive).unwrap();
        fs::create_dir_all(&work).unwrap();
        let mounted = Command::new("mount")
            .args(["-t", "tmpfs", "-o", "size=256k", "tmpfs"])
            .arg(&drive)
            .status()
            .is_ok_and(|s| s.success());
        if !mounted {
            eprintln!("not run: making a drive needs an administrator");
            return;
        }
        let picture = work.join("pasted");
        fs::write(&picture, vec![7; 200 << 10]).unwrap();
        fs::write(drive.join("fill"), vec![0; 128 << 10]).unwrap();
        let r = Recovery::new(&drive, "run1");
        let input = Input {
            path: picture,
            name: "pasted.png".into(),
            ..Default::default()
        };
        let turn = Edit {
            op: serde_json::from_value(serde_json::json!({"op":"rotate-pages","pages":"1","degrees":90})).unwrap(),
            extras: vec![],
        };
        let keep = || r.keep("s1", &input, "x".into(), std::slice::from_ref(&turn), &work);
        let full = keep();
        fs::remove_file(drive.join("fill")).unwrap();
        let roomy = keep().and_then(|()| r.settle("s1"));
        let copied = fs::metadata(r.own().join("s1-pasted")).map(|m| m.len()).ok();
        let _ = Command::new("umount").arg(&drive).status();
        assert!(full.is_err(), "{full:?}");
        roomy.unwrap();
        assert_eq!(copied, Some(200 << 10));
    }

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
        let held = fs::File::create(work.join("run1/lock")).unwrap();
        held.try_lock().unwrap();
        assert!(next.list(&work).is_empty());
        held.unlock().unwrap();
        assert_eq!(next.list(&work).len(), 1, "a folder that stayed hides nothing");
        assert!(next.get("../run1/s1").is_err() && next.forget("run1/../x").is_err());
        i.password = Secret("open".into());
        r.keep("s1", &i, "x".into(), &[turn()], &work).unwrap();
        assert!(!r.root.join("run1").exists());
    }
}

#[test]
fn raw_media_survives_workspace_cleanup_until_discard_or_opt_out() {
    let dir = tempfile::tempdir().unwrap();
    let work = dir.path().join("work");
    fs::create_dir(&work).unwrap();
    let before = Recovery::new(dir.path(), "before");
    for (id, name) in [("scan", "Scanned page 001.png"), ("take", "Screen recording.webm")] {
        let file = work.join(name);
        fs::write(&file, b"first").unwrap();
        before.keep_media(id, &file).unwrap();
        fs::OpenOptions::new()
            .append(true)
            .open(&file)
            .unwrap()
            .write_all(b"last")
            .unwrap();
        fs::remove_file(file).unwrap();
    }
    let next = Recovery::new(dir.path(), "next");
    assert_eq!(next.list(&work).len(), 2);
    for id in ["before/scan", "before/take"] {
        assert_eq!(fs::read(next.media(id).unwrap()).unwrap(), b"firstlast");
    }
    next.forget("before/take").unwrap();
    assert_eq!(next.list(&work).len(), 1);
    next.clear_inactive(&work).unwrap();
    assert!(!next.root().exists());
}
