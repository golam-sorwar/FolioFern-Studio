//! Copies files as they are and proves every copy: written under a hidden name, read back from the drive,
//! compared, and only then given its real name.
//!
//! Nothing here follows a link, and an original is removed only after a copy made here was proven.
#[cfg(windows)]
use crate::publish::file_index;
use crate::{
    disk,
    names::numbered,
    publish::{place, staged_name, Identity, Outcome, Staged},
};
use ff_core::{recipe::Conflict, FfError, FileState, LeftOut, LeftOutWhy, Result};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::{
    collections::HashSet,
    fs::{self, File, OpenOptions},
    io::{self, Read, Seek, Write},
    path::{Component, Path, PathBuf},
};

/// Folders inside each other, and files of one transfer. They end a walk through a damaged file system.
const DEPTH: usize = 100;
const MOST: usize = 1_000_000;
/// What is left out is counted, and this many are named.
const NAMED: usize = 1000;
const PIECE: usize = 1 << 20;

/// A folder as it was found, so another drive in its place is noticed.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Root {
    pub path: PathBuf,
    key: (u64, u64),
}
impl Root {
    pub fn new(p: &Path) -> Result<Self> {
        let path = fs::canonicalize(p)?;
        let key = folder_key(&path)?;
        Ok(Self { path, key })
    }
    /// The same folder is still there. An empty folder that a drive leaves behind is another one.
    pub fn check(&self) -> Result<()> {
        if folder_key(&self.path).is_ok_and(|k| k == self.key) {
            Ok(())
        } else {
            Err(gone())
        }
    }
    /// Accepts the folder under its present number, after its drive was connected again.
    pub fn renew(&mut self) -> Result<()> {
        let current = folder_key(&self.path).map_err(|_| gone())?;
        // A remount may change the device number. A new folder at the same path
        // is not the selected one, even when it contains a file of the same name.
        if current.1 != self.key.1 || (cfg!(windows) && current.0 != self.key.0) {
            return Err(gone());
        }
        self.key = current;
        Ok(())
    }
    pub fn name(&self) -> String {
        self.path
            .file_name()
            .map_or_else(|| "Drive".into(), |n| n.to_string_lossy().into_owned())
    }
}
fn gone() -> FfError {
    FfError::Io {
        detail: "the folder or its drive is no longer there".into(),
    }
}
fn folder_key(p: &Path) -> io::Result<(u64, u64)> {
    let m = fs::symlink_metadata(p)?;
    if !m.is_dir() {
        return Err(io::ErrorKind::NotADirectory.into());
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        Ok((m.dev(), m.ino()))
    }
    #[cfg(windows)]
    {
        use std::os::windows::fs::{MetadataExt, OpenOptionsExt};
        const BACKUP: u32 = 0x0200_0000;
        let f = OpenOptions::new().read(true).custom_flags(BACKUP).open(p)?;
        // Some network drives have no numbers. The time it was made is all that is left there, and two folders
        // made at once share it.
        let number = file_index(&f).filter(|n| n.1 != 0);
        Ok(number.unwrap_or((0, m.creation_time())))
    }
}

/// One file to copy.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Entry {
    pub root: PathBuf,
    /// Place inside `root`.
    pub rel: PathBuf,
    /// Place inside the destination.
    pub to: PathBuf,
    pub identity: Identity,
}
impl Entry {
    /// The place inside the chosen folder, the same on every system.
    pub fn shown(&self) -> String {
        shown(&self.rel)
    }
}
pub fn shown(p: &Path) -> String {
    let parts: Vec<_> = p.components().map(|c| c.as_os_str().to_string_lossy()).collect();
    parts.join("/")
}

#[derive(Debug, Default)]
pub struct Listing {
    pub entries: Vec<Entry>,
    pub left_out: Vec<LeftOut>,
    pub left_out_count: usize,
}
impl Listing {
    fn leave(&mut self, p: &Path, why: LeftOutWhy) {
        self.left_out_count += 1;
        if self.left_out.len() < NAMED {
            self.left_out.push(LeftOut { name: shown(p), why });
        }
    }
    fn add(&mut self, e: Entry) -> Result<()> {
        if self.entries.len() >= MOST {
            return Err(FfError::invalid(format!(
                "one transfer takes up to {MOST} files; choose a folder inside this one"
            )));
        }
        self.entries.push(e);
        Ok(())
    }
}

/// Every file of a folder. At the destination they stand in a folder of the same name.
pub fn list_folder(root: &Root, hidden: bool) -> Result<Listing> {
    let mut out = Listing::default();
    let base = &root.path;
    let into = root.path.file_name().map(PathBuf::from).unwrap_or_default();
    fs::read_dir(&root.path)?;
    let mut todo = vec![(PathBuf::new(), 0)];
    while let Some((rel, depth)) = todo.pop() {
        let Ok(list) = fs::read_dir(root.path.join(&rel)) else {
            out.leave(&rel, LeftOutWhy::Unreadable);
            continue;
        };
        for e in list {
            let Ok(e) = e else {
                out.leave(&rel, LeftOutWhy::Unreadable);
                continue;
            };
            let p = rel.join(e.file_name());
            if !hidden && e.file_name().to_string_lossy().starts_with('.') {
                out.leave(&p, LeftOutWhy::Hidden);
                continue;
            }
            // Says what the entry is, not what a link leads to.
            let Ok(kind) = e.file_type() else {
                out.leave(&p, LeftOutWhy::Unreadable);
                continue;
            };
            if kind.is_symlink() {
                out.leave(&p, LeftOutWhy::Link);
            } else if kind.is_dir() {
                if depth >= DEPTH {
                    out.leave(&p, LeftOutWhy::TooDeep);
                } else {
                    todo.push((p, depth + 1));
                }
            } else if !kind.is_file() {
                out.leave(&p, LeftOutWhy::Special);
            } else {
                match Identity::of(&root.path.join(&p)) {
                    Ok(identity) => out.add(Entry {
                        root: base.clone(),
                        to: into.join(&p),
                        rel: p,
                        identity,
                    })?,
                    Err(_) => out.leave(&p, LeftOutWhy::Unreadable),
                }
            }
        }
    }
    out.entries
        .sort_by_cached_key(|e| e.rel.to_string_lossy().to_lowercase());
    Ok(out)
}

/// Files chosen one by one. They go straight into the destination.
pub fn list_files(files: &[PathBuf]) -> Result<Listing> {
    let mut out = Listing::default();
    let mut seen = HashSet::new();
    for f in files {
        let (Some(dir), Some(name)) = (f.parent(), f.file_name()) else {
            continue;
        };
        let rel = PathBuf::from(name);
        let kind = fs::symlink_metadata(f).map(|m| m.file_type());
        match (kind, fs::canonicalize(dir), Identity::of(f)) {
            (Ok(k), ..) if k.is_symlink() => out.leave(&rel, LeftOutWhy::Link),
            (Ok(k), ..) if !k.is_file() => out.leave(&rel, LeftOutWhy::Special),
            (Ok(_), Ok(dir), Ok(identity)) => {
                if seen.insert(dir.join(name)) {
                    out.add(Entry {
                        root: dir,
                        to: rel.clone(),
                        rel,
                        identity,
                    })?;
                }
            }
            _ => out.leave(&rel, LeftOutWhy::Unreadable),
        }
    }
    Ok(out)
}

/// A destination inside the source would copy its own copies, and one that holds it would meet the originals.
pub fn check_places(from: &Root, to: &Root) -> Result<()> {
    if to.path.starts_with(&from.path) {
        return Err(FfError::invalid(
            "choose a destination outside the folder that is copied",
        ));
    }
    if from.path.starts_with(&to.path) {
        return Err(FfError::invalid(
            "choose a destination outside the folder that holds it",
        ));
    }
    let same = from.path.parent() == Some(to.path.as_path())
        || folder_key(&to.path.join(from.path.file_name().unwrap_or_default())).is_ok_and(|k| k == from.key);
    if same {
        return Err(FfError::invalid(
            "the folder is already in this place; choose another destination",
        ));
    }
    Ok(())
}

/// What is happening to a file, for progress. An error stops the work.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Step {
    /// Bytes read from the original, and written unless the copy exists.
    Copy,
    /// Bytes read back from the destination.
    Check,
    /// The original is read once more before it goes.
    Again,
}
type Tick<'a> = &'a mut dyn FnMut(Step, u64) -> Result<()>;

#[derive(Debug, Clone, PartialEq)]
pub struct Done {
    pub state: FileState,
    /// Place inside the destination, when the copy is there.
    pub saved: Option<PathBuf>,
    pub digest: Option<String>,
    /// Why the original had to stay.
    pub note: Option<FfError>,
    /// Number of the file that was written.
    pub key: Option<(u64, u64)>,
}

/// How one file is to be copied.
pub struct Plan<'a> {
    pub to: &'a Root,
    pub conflict: Conflict,
    /// Removes the original after both sides were compared.
    pub remove: bool,
    /// Files this transfer wrote, which `Replace` never touches.
    pub written: &'a HashSet<(u64, u64)>,
}

/// Only valid during the reviewed run. Recovery must obtain new approval.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Replacement {
    identity: Identity,
    digest: String,
}

pub fn replacement(root: &Root, rel: &Path) -> Result<Replacement> {
    root.check()?;
    let (_, mut file) = open_inside(&root.path, rel)?;
    let identity = Identity::of_file(&file)?;
    let (digest, size) = hash(&mut file, identity.len, &mut |_| Ok(()))?;
    if size != identity.len {
        return Err(FfError::InputChanged);
    }
    check_copy(root, rel, &identity)?;
    Ok(Replacement {
        identity,
        digest: hex(&digest),
    })
}

/// Copies one file. `begun` hears the hidden name before anything is written under it.
pub fn copy(e: &Entry, plan: &Plan, begun: &mut dyn FnMut(&Path), tick: Tick) -> Result<Done> {
    copy_inner(e, plan, None, begun, tick)
}

/// A file not present at review time can never be replaced.
pub fn copy_reviewed(
    e: &Entry,
    plan: &Plan,
    approved: Option<&Replacement>,
    begun: &mut dyn FnMut(&Path),
    tick: Tick,
) -> Result<Done> {
    let checked = Plan {
        conflict: if plan.conflict == Conflict::Replace && approved.is_none() {
            Conflict::Ask
        } else {
            plan.conflict
        },
        ..*plan
    };
    copy_inner(e, &checked, approved, begun, tick)
}

fn copy_inner(
    e: &Entry,
    plan: &Plan,
    approved: Option<&Replacement>,
    begun: &mut dyn FnMut(&Path),
    tick: Tick,
) -> Result<Done> {
    plan.to.check()?;
    let (parent, mut src) = open_inside(&e.root, &e.rel)?;
    if Identity::of_file(&src)? != e.identity {
        return Err(FfError::InputChanged);
    }
    let name =
        e.to.file_name()
            .and_then(|n| n.to_str())
            .ok_or_else(|| FfError::invalid("the name of this file can’t be read"))?;
    let inside = e.to.parent().unwrap_or(Path::new(""));
    let dir = enter(&plan.to.path, inside, true)?;
    let mut conflict = plan.conflict;
    let mut replace = None;
    if let Ok(m) = dir.join(name).symlink_metadata() {
        if m.is_file() {
            let there = Identity::of(&dir.join(name))?;
            if there.same_file(&e.identity) {
                return Err(FfError::invalid("this file is already in the destination"));
            }
            if there.len == e.identity.len {
                let (own, _) = hash(&mut src, there.len, &mut |n| tick(Step::Copy, n))?;
                let (_, mut old) = open_inside(&plan.to.path, &inside.join(name))?;
                let (other, _) = hash(&mut old, there.len, &mut |n| tick(Step::Check, n))?;
                if own == other {
                    if !still(&parent, e)? || Identity::of_file(&src)? != e.identity {
                        return Err(FfError::InputChanged);
                    }
                    check_copy(plan.to, &inside.join(name), &there)?;
                    // Its original stays even when moving, since the copy was not made here.
                    return Ok(Done {
                        state: FileState::Present,
                        saved: Some(inside.join(name)),
                        digest: Some(hex(&own)),
                        note: None,
                        key: None,
                    });
                }
                src.rewind()?;
            }
            if conflict == Conflict::Replace && there.file_key().is_none_or(|k| plan.written.contains(&k)) {
                conflict = Conflict::Number;
            } else if conflict == Conflict::Replace {
                replace = Some(there);
            }
        }
        match conflict {
            Conflict::Skip => return Ok(skipped()),
            Conflict::Ask => return Err(FfError::DestinationExists),
            Conflict::Replace if !m.is_file() => {
                return Err(FfError::invalid("only a regular file can be replaced"));
            }
            _ => {}
        }
    }
    let len = e.identity.len;
    disk::room(&dir, len, false)?;

    let hidden = staged_name();
    begun(&inside.join(&hidden));
    let staged = Staged(dir.join(&hidden));
    let mut out = OpenOptions::new().write(true).create_new(true).open(&staged.0)?;
    let (mut h, mut n, mut buf) = (Sha256::new(), 0u64, vec![0u8; PIECE]);
    loop {
        let k = src.read(&mut buf)?;
        if k == 0 {
            break;
        }
        n += k as u64;
        // A file that somebody still writes to would never end.
        if n > len {
            return Err(FfError::InputChanged);
        }
        out.write_all(&buf[..k])?;
        h.update(&buf[..k]);
        tick(Step::Copy, k as u64)?;
    }
    let own: [u8; 32] = h.finalize().into();
    if n != len || Identity::of_file(&src)? != e.identity || !still(&parent, e)? {
        return Err(FfError::InputChanged);
    }
    keep_looks(&src, &out, &e.identity);
    out.sync_all()?;
    forget_cached(&out);
    drop(out);

    let mut back = open_plain(&staged.0)?;
    let staged_identity = Identity::of_file(&back)?;
    let (copy, m) = hash(&mut back, len, &mut |n| tick(Step::Check, n))?;
    if copy != own || m != len {
        return Err(FfError::verify(
            "the copy read back from the drive differs from the original",
        ));
    }
    let key = staged_identity.file_key();
    drop(back);
    // The folders may have been changed for links while the file was written.
    plan.to.check()?;
    enter(&plan.to.path, inside, false)?;
    staged_identity.check(&staged.0)?;
    if let Some(previous) = replace {
        if let Some(review) = approved {
            if previous != review.identity
                || verify_saved(plan.to, &e.to, &review.digest, &mut |_| tick(Step::Check, 0))? != previous
            {
                return Err(FfError::InputChanged);
            }
        }
        check_copy(plan.to, &inside.join(name), &previous)?;
    } else if conflict == Conflict::Replace {
        // There was no destination to replace when this file started.
        conflict = Conflict::Ask;
    }
    let to = match place(&staged.0, &dir, name, conflict)? {
        Outcome::Saved(p) => p,
        Outcome::Skipped => return Ok(skipped()),
    };
    let landed = Identity::of(&to)?;
    if landed.len != len || key.is_some() && landed.file_key() != key {
        return Err(FfError::verify("the copy did not get its name"));
    }
    let saved = inside.join(to.file_name().unwrap_or_default());
    let mut done = Done {
        state: FileState::Copied,
        saved: Some(saved.clone()),
        digest: Some(hex(&own)),
        note: None,
        key,
    };
    if plan.remove {
        // An earlier attempt may have made these folders and ended before they were on the drive.
        let safe = inside.ancestors().try_for_each(|a| sync_folder(&plan.to.path.join(a)));
        let check = || check_copy(plan.to, &saved, &landed);
        match safe.and_then(|()| remove(&parent, e, &own, &landed, tick, check)) {
            Ok(()) => done.state = FileState::Moved,
            Err(x) => {
                check()?;
                (done.state, done.note) = (FileState::Kept, Some(x));
            }
        }
    }
    Ok(done)
}
fn skipped() -> Done {
    Done {
        state: FileState::Skipped,
        saved: None,
        digest: None,
        note: None,
        key: None,
    }
}

/// The name must still lead to this exact verified file, without going through a link.
pub(crate) fn check_copy(root: &Root, rel: &Path, expected: &Identity) -> Result<()> {
    root.check()?;
    let (_, current) = open_inside(&root.path, rel)?;
    if Identity::of_file(&current)? != *expected {
        return Err(FfError::InputChanged);
    }
    Ok(())
}

/// Re-read a completed copy before trusting a recovery note or a previous attempt.
pub fn verify_saved(
    root: &Root,
    rel: &Path,
    expected: &str,
    tick: &mut dyn FnMut(u64) -> Result<()>,
) -> Result<Identity> {
    root.check()?;
    let (_, mut file) = open_inside(&root.path, rel)?;
    let before = Identity::of_file(&file)?;
    let (digest, size) = hash(&mut file, before.len, tick)?;
    if size != before.len || hex(&digest) != expected {
        return Err(FfError::verify("the saved copy has changed"));
    }
    check_copy(root, rel, &before)?;
    Ok(before)
}

/// Deletes an original whose copy was proven, after reading it once more.
fn remove(
    parent: &File,
    e: &Entry,
    own: &[u8; 32],
    copy: &Identity,
    tick: Tick,
    check: impl FnOnce() -> Result<()>,
) -> Result<()> {
    let (_, mut src) = open_inside(&e.root, &e.rel)?;
    // Without numbers of files, the copy could be the original under another name.
    if e.identity.file_key().is_none() || copy.file_key().is_none() || copy.same_file(&e.identity) {
        return Err(FfError::invalid(
            "this drive doesn’t tell files apart, so the original stays",
        ));
    }
    if Identity::of_file(&src)? != e.identity {
        return Err(FfError::InputChanged);
    }
    nothing_beside(&src, e)?;
    let (now, _) = hash(&mut src, e.identity.len, &mut |n| tick(Step::Again, n))?;
    nothing_beside(&src, e)?;
    if now != *own || Identity::of_file(&src)? != e.identity || !still(parent, e)? {
        return Err(FfError::InputChanged);
    }
    drop(src);
    check()?;
    unlink(parent, e)?;
    Ok(())
}

/// Details that a system or a browser adds by itself. Losing them loses nothing a person made.
const OWN_DETAILS: [&str; 16] = [
    "security.selinux",
    "security.ima",
    "security.evm",
    "security.SMACK64",
    "user.xdg.origin.url",
    "user.xdg.referrer.url",
    "user.DOSATTRIB",
    "com.apple.provenance",
    "com.apple.lastuseddate#PS",
    "com.apple.quarantine",
    "com.apple.macl",
    "com.apple.TextEncoding",
    "com.apple.metadata:kMDItemWhereFroms",
    "com.apple.metadata:kMDItemDownloadedDate",
    "::$DATA",
    ":Zone.Identifier:$DATA",
];
/// Whether something beside the contents would be lost with the original, because the copy doesn't have it.
fn lost(name: &str) -> bool {
    // The file system answers these by itself; only access lists are made by people.
    let made_up = name.starts_with("system.") && name != "system.posix_acl_access";
    !name.is_empty() && !made_up && !OWN_DETAILS.contains(&name)
}
/// An original with tags, a second part or other details of its own is no longer only its contents.
fn nothing_beside(src: &File, e: &Entry) -> Result<()> {
    match details(src, e)?.into_iter().find(|n| lost(n)) {
        None => Ok(()),
        Some(n) => {
            let n: String = n.chars().filter(|c| !c.is_control()).take(80).collect();
            Err(FfError::invalid(format!(
                "the original has details that can’t be copied ({n}), so it stays"
            )))
        }
    }
}
/// Names of extended attributes, which on a Mac include tags and the resource fork.
#[cfg(unix)]
fn details(src: &File, _: &Entry) -> Result<Vec<String>> {
    use std::os::fd::AsRawFd;
    let ask = |buf: &mut [u8]| {
        let (at, size) = (buf.as_mut_ptr().cast(), buf.len());
        // SAFETY: the file is open and the buffer is as long as is said. A length of zero only asks for the size.
        #[cfg(not(target_os = "macos"))]
        let n = unsafe { libc::flistxattr(src.as_raw_fd(), at, size) };
        // SAFETY: as above.
        #[cfg(target_os = "macos")]
        let n = unsafe { libc::flistxattr(src.as_raw_fd(), at, size, 0) };
        usize::try_from(n).map_err(|_| io::Error::last_os_error())
    };
    // Few names fit any file; more than this is refused by the systems themselves.
    let mut buf = vec![0u8; 64 << 10];
    match ask(&mut buf) {
        Ok(n) => Ok(buf[..n]
            .split(|b| *b == 0)
            .map(|n| String::from_utf8_lossy(n).into_owned())
            .collect()),
        Err(e) if matches!(e.raw_os_error(), Some(libc::ENOTSUP | libc::ENOSYS)) => Ok(vec![]),
        Err(e) => Err(e.into()),
    }
}
/// Names of the streams of a file on NTFS.
#[cfg(windows)]
fn details(_: &File, e: &Entry) -> Result<Vec<String>> {
    use std::os::windows::ffi::OsStrExt;
    use windows_sys::Win32::{Foundation::INVALID_HANDLE_VALUE, Storage::FileSystem::*};
    const END: i32 = 38;
    const NOT_KNOWN_HERE: [i32; 3] = [1, 50, 87];
    let path: Vec<u16> = e.root.join(&e.rel).as_os_str().encode_wide().chain([0]).collect();
    // SAFETY: the structure is plain numbers, for which zero is a value.
    let mut d: WIN32_FIND_STREAM_DATA = unsafe { std::mem::zeroed() };
    // SAFETY: the path ends with a zero, and the structure is the one this level asks for.
    let h = unsafe { FindFirstStreamW(path.as_ptr(), FindStreamInfoStandard, (&raw mut d).cast(), 0) };
    if h == INVALID_HANDLE_VALUE {
        let e = io::Error::last_os_error();
        let none = e
            .raw_os_error()
            .is_some_and(|c| c == END || NOT_KNOWN_HERE.contains(&c));
        return if none { Ok(vec![]) } else { Err(e.into()) };
    }
    let mut out = vec![];
    let end = loop {
        let n = d
            .cStreamName
            .iter()
            .position(|c| *c == 0)
            .unwrap_or(d.cStreamName.len());
        out.push(String::from_utf16_lossy(&d.cStreamName[..n]));
        // SAFETY: the search is open and the structure is as above.
        if unsafe { FindNextStreamW(h, (&raw mut d).cast()) } == 0 {
            break io::Error::last_os_error();
        }
    };
    // SAFETY: the search is open and is not used again.
    unsafe { FindClose(h) };
    if end.raw_os_error() == Some(END) {
        Ok(out)
    } else {
        Err(end.into())
    }
}

/// Removes what a crash left under a hidden name of this module, and nothing else.
pub fn clear_staged(to: &Root, rel: &Path) {
    let name = rel.file_name().unwrap_or_default().to_string_lossy();
    let own = name
        .strip_prefix('.')
        .and_then(|n| n.strip_suffix(".tmp"))
        .is_some_and(|n| n.len() == 32 && n.bytes().all(|b| b.is_ascii_hexdigit()));
    if let (true, Ok(dir)) = (own, enter(&to.path, rel.parent().unwrap_or(Path::new("")), false)) {
        let p = dir.join(&*name);
        if p.symlink_metadata().is_ok_and(|m| m.is_file()) {
            let _ = fs::remove_file(p);
        }
    }
}

/// A free name for a report or another file in the same folder.
pub fn free_name(dir: &Path, name: &str) -> PathBuf {
    (1..)
        .map(|k| dir.join(if k == 1 { name.to_owned() } else { numbered(name, k) }))
        .find(|p| p.symlink_metadata().is_err())
        .unwrap_or_else(|| dir.join(name))
}

fn hex(b: &[u8; 32]) -> String {
    b.iter().map(|b| format!("{b:02x}")).collect()
}
fn hash(f: &mut File, most: u64, tick: &mut dyn FnMut(u64) -> Result<()>) -> Result<([u8; 32], u64)> {
    let (mut h, mut n, mut buf) = (Sha256::new(), 0u64, vec![0u8; PIECE]);
    loop {
        let k = f.read(&mut buf)?;
        if k == 0 {
            return Ok((h.finalize().into(), n));
        }
        n += k as u64;
        if n > most {
            return Err(FfError::InputChanged);
        }
        h.update(&buf[..k]);
        tick(k as u64)?;
    }
}

fn link() -> FfError {
    FfError::invalid("a link stands in the way and links are not followed")
}
fn plain(rel: &Path) -> Result<Vec<&std::ffi::OsStr>> {
    rel.components()
        .map(|c| match c {
            Component::Normal(n) => Ok(n),
            _ => Err(FfError::invalid("a place outside the chosen folder")),
        })
        .collect()
}

/// Has the names in a folder written to the drive. Some file systems can't be asked for that, and say so.
fn sync_folder(_dir: &Path) -> Result<()> {
    #[cfg(unix)]
    if let Err(e) = File::open(_dir)?.sync_all() {
        if !matches!(
            e.raw_os_error(),
            Some(libc::EINVAL | libc::ENOTSUP | libc::ENOSYS | libc::EBADF)
        ) {
            return Err(e.into());
        }
    }
    Ok(())
}

/// A folder inside the destination, made when `make` allows it. Each part must be a real folder.
fn enter(root: &Path, rel: &Path, make: bool) -> Result<PathBuf> {
    let mut p = root.to_path_buf();
    for c in plain(rel)? {
        p.push(c);
        match fs::symlink_metadata(&p) {
            Ok(m) if m.file_type().is_symlink() => return Err(link()),
            Ok(m) if m.is_dir() => {}
            Ok(_) => return Err(FfError::invalid("a file has the name of a folder that is needed")),
            Err(e) if e.kind() == io::ErrorKind::NotFound && make => {
                fs::create_dir(&p)?;
                sync_folder(p.parent().unwrap_or(root))?;
            }
            Err(e) => return Err(e.into()),
        }
    }
    Ok(p)
}

/// Opens a file and the folder it stands in, refusing a link at every step.
#[cfg(unix)]
fn open_inside(root: &Path, rel: &Path) -> Result<(File, File)> {
    use std::os::unix::fs::OpenOptionsExt;
    let mut dir = OpenOptions::new()
        .read(true)
        .custom_flags(libc::O_DIRECTORY | libc::O_NOFOLLOW)
        .open(root)?;
    let parts = plain(rel)?;
    let (name, folders) = parts.split_last().ok_or_else(|| FfError::invalid("file name"))?;
    for f in folders {
        dir = open_at(&dir, f, libc::O_DIRECTORY)?;
    }
    // A pipe that took the place of the file must not hold up the work.
    let file = open_at(&dir, name, libc::O_NONBLOCK)?;
    Ok((dir, file))
}
#[cfg(unix)]
fn open_at(dir: &File, name: &std::ffi::OsStr, flags: i32) -> Result<File> {
    use std::os::{
        fd::{AsRawFd, FromRawFd},
        unix::ffi::OsStrExt,
    };
    let c = std::ffi::CString::new(name.as_bytes()).map_err(|_| FfError::invalid("file name"))?;
    // SAFETY: the folder is open, the name ends with a zero byte, and the new descriptor has one owner.
    let fd = unsafe {
        libc::openat(
            dir.as_raw_fd(),
            c.as_ptr(),
            libc::O_RDONLY | libc::O_NOFOLLOW | libc::O_CLOEXEC | flags,
        )
    };
    if fd < 0 {
        let e = io::Error::last_os_error();
        // A link in place of a folder is reported as something that is no folder.
        let linked = matches!(e.raw_os_error(), Some(libc::ELOOP | libc::EMLINK | libc::ENOTDIR));
        return Err(if linked { link() } else { e.into() });
    }
    // SAFETY: as above.
    Ok(unsafe { File::from_raw_fd(fd) })
}
#[cfg(windows)]
fn open_inside(root: &Path, rel: &Path) -> Result<(File, File)> {
    use std::os::windows::fs::OpenOptionsExt;
    const BACKUP: u32 = 0x0200_0000;
    let parts = plain(rel)?;
    let (name, folders) = parts.split_last().ok_or_else(|| FfError::invalid("file name"))?;
    let mut p = root.to_path_buf();
    for f in folders {
        p.push(f);
        if fs::symlink_metadata(&p)?.file_type().is_symlink() {
            return Err(link());
        }
    }
    let dir = OpenOptions::new().read(true).custom_flags(BACKUP).open(&p)?;
    Ok((dir, open_plain(&p.join(name))?))
}

/// Opens a file, but never through a link in its place.
#[cfg(unix)]
fn open_plain(p: &Path) -> Result<File> {
    use std::os::unix::fs::OpenOptionsExt;
    let f = OpenOptions::new()
        .read(true)
        .custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK)
        .open(p)?;
    // Best effort: what was just written should come from the drive, not from memory.
    #[cfg(target_os = "macos")]
    // SAFETY: the file is open.
    unsafe {
        use std::os::fd::AsRawFd;
        libc::fcntl(f.as_raw_fd(), libc::F_NOCACHE, 1);
    }
    Ok(f)
}
#[cfg(windows)]
fn open_plain(p: &Path) -> Result<File> {
    use std::os::windows::fs::OpenOptionsExt;
    const LINK_ITSELF: u32 = 0x0020_0000;
    let f = OpenOptions::new().read(true).custom_flags(LINK_ITSELF).open(p)?;
    if f.metadata()?.file_type().is_symlink() {
        return Err(link());
    }
    Ok(f)
}

/// The name still leads to the file that was read.
#[cfg(unix)]
fn still(parent: &File, e: &Entry) -> Result<bool> {
    let f = open_at(parent, e.rel.file_name().unwrap_or_default(), libc::O_NONBLOCK);
    Ok(f.and_then(|f| Identity::of_file(&f)).is_ok_and(|i| i == e.identity))
}
#[cfg(windows)]
fn still(_: &File, e: &Entry) -> Result<bool> {
    Ok(e.identity.check(&e.root.join(&e.rel)).is_ok())
}
#[cfg(unix)]
fn unlink(parent: &File, e: &Entry) -> Result<()> {
    use std::os::{fd::AsRawFd, unix::ffi::OsStrExt};
    let name = std::ffi::CString::new(e.rel.file_name().unwrap_or_default().as_bytes())
        .map_err(|_| FfError::invalid("file name"))?;
    // SAFETY: the folder is open and the name ends with a zero byte. Folders are refused by the call.
    if unsafe { libc::unlinkat(parent.as_raw_fd(), name.as_ptr(), 0) } != 0 {
        return Err(io::Error::last_os_error().into());
    }
    let _ = parent.sync_all();
    Ok(())
}
#[cfg(windows)]
fn unlink(_: &File, e: &Entry) -> Result<()> {
    Ok(fs::remove_file(e.root.join(&e.rel))?)
}

/// Time of the last change and, on systems that have them, permissions. A drive may not store either.
fn keep_looks(_from: &File, to: &File, i: &Identity) {
    #[cfg(unix)]
    if let Ok(m) = _from.metadata() {
        use std::os::unix::fs::PermissionsExt;
        // Without the bits that would run it with the rights of its owner.
        let _ = to.set_permissions(fs::Permissions::from_mode(m.permissions().mode() & 0o777));
    }
    if let Some(t) = i.modified() {
        let _ = to.set_times(fs::FileTimes::new().set_modified(t));
    }
}
/// Asks the system to let go of its copy in memory, so reading back reaches the drive.
fn forget_cached(_f: &File) {
    #[cfg(target_os = "linux")]
    // SAFETY: the file is open; the call only gives advice.
    unsafe {
        use std::os::fd::AsRawFd;
        libc::posix_fadvise(_f.as_raw_fd(), 0, 0, libc::POSIX_FADV_DONTNEED);
    }
}
