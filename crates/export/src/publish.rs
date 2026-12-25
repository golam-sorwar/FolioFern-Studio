//! Private staging, verification and atomic, collision-safe commit.
use crate::names::numbered;
use ff_core::{recipe::Conflict, FfError, Result};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::{
    fs::{self, File, OpenOptions},
    io::{Read, Write},
    path::{Path, PathBuf},
    time::SystemTime,
};

/// Detects a file that was edited or swapped after the user opened it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Identity {
    pub len: u64,
    modified: Option<SystemTime>,
    unique: (u64, u64),
}
impl Identity {
    pub fn of(p: &Path) -> Result<Self> {
        let m = fs::metadata(p)?;
        #[cfg(windows)]
        let unique = File::open(p).ok().and_then(|f| file_index(&f)).unwrap_or((0, 0));
        #[cfg(unix)]
        let unique = numbers(&m);
        Self::with(m, unique)
    }
    /// Of a file that is open already, whatever its name leads to by now.
    pub fn of_file(f: &File) -> Result<Self> {
        let m = f.metadata()?;
        #[cfg(windows)]
        let unique = file_index(f).unwrap_or((0, 0));
        #[cfg(unix)]
        let unique = numbers(&m);
        Self::with(m, unique)
    }
    fn with(m: fs::Metadata, unique: (u64, u64)) -> Result<Self> {
        if !m.is_file() {
            return Err(FfError::unsupported("not a regular file"));
        }
        Ok(Self {
            len: m.len(),
            modified: m.modified().ok(),
            unique,
        })
    }
    pub fn check(&self, p: &Path) -> Result<()> {
        if Self::of(p).ok().as_ref() == Some(self) {
            Ok(())
        } else {
            Err(FfError::InputChanged)
        }
    }
    /// The same length and time of the last change. Numbers of files differ after a drive was connected again.
    pub fn looks_like(&self, o: &Self) -> bool {
        self.len == o.len && self.modified.is_some() && self.modified == o.modified
    }
    pub fn modified(&self) -> Option<SystemTime> {
        self.modified
    }
    /// Whether both describe one physical file, including through links.
    pub fn file_key(&self) -> Option<(u64, u64)> {
        (self.unique != (0, 0)).then_some(self.unique)
    }
    pub fn same_file(&self, o: &Self) -> bool {
        self.unique != (0, 0) && self.unique == o.unique
    }
}

#[cfg(unix)]
fn numbers(m: &fs::Metadata) -> (u64, u64) {
    use std::os::unix::fs::MetadataExt;
    (m.dev(), m.ino())
}
/// Volume and file number, which stay the same whatever name or letter case leads to the file.
#[cfg(windows)]
pub(crate) fn file_index(f: &File) -> Option<(u64, u64)> {
    use std::os::windows::io::AsRawHandle;
    use windows_sys::Win32::Storage::FileSystem::{GetFileInformationByHandle, BY_HANDLE_FILE_INFORMATION};
    // SAFETY: the handle is open for the whole call and the structure is plain data filled by it.
    unsafe {
        let mut i: BY_HANDLE_FILE_INFORMATION = std::mem::zeroed();
        if GetFileInformationByHandle(f.as_raw_handle(), &mut i) == 0 {
            return None;
        }
        Some((
            // Never (0, 0), which stands for unknown.
            i.dwVolumeSerialNumber as u64 | 1 << 32,
            (i.nFileIndexHigh as u64) << 32 | i.nFileIndexLow as u64,
        ))
    }
}

#[derive(Debug, Clone, PartialEq)]
pub enum Outcome {
    Saved(PathBuf),
    Skipped,
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

/// The result of this name, or of a numbered form of it, that holds exactly these bytes.
pub fn find_saved(dir: &Path, name: &str, sha: &str) -> Option<PathBuf> {
    (1..100_000)
        .map(|k| {
            if k == 1 {
                dir.join(name)
            } else {
                dir.join(numbered(name, k))
            }
        })
        .take_while(|p| p.symlink_metadata().is_ok())
        .find(|p| {
            File::open(p)
                .ok()
                .and_then(|f| digest(f).ok())
                .is_some_and(|d| hex(&d.0) == sha)
        })
}

fn digest(mut f: File) -> Result<([u8; 32], u64)> {
    let (mut h, mut n, mut buf) = (Sha256::new(), 0, vec![0u8; 1 << 18]);
    loop {
        let k = f.read(&mut buf)?;
        if k == 0 {
            return Ok((h.finalize().into(), n));
        }
        h.update(&buf[..k]);
        n += k as u64;
    }
}

/// Owned temporary file, removed unless it was renamed into place.
pub(crate) struct Staged(pub(crate) PathBuf);
impl Drop for Staged {
    fn drop(&mut self) {
        let _ = fs::remove_file(&self.0);
    }
}

/// Hidden, and like no name a person would choose, so a file left by a crash can be recognised.
pub(crate) fn staged_name() -> String {
    format!(".{:032x}.tmp", rand::random::<u128>())
}

/// Copies a finished result next to its destination, verifies it, then moves it into place.
/// `sources` are the inputs of the job; they are only ever replaced when `Replace` was chosen and they are unchanged.
pub fn publish(
    result: &Path,
    dir: &Path,
    name: &str,
    conflict: Conflict,
    sources: &[(PathBuf, Identity)],
) -> Result<Outcome> {
    publish_noted(result, dir, name, conflict, sources, None)
}

/// Is told where a result's temporary copy goes and what it holds, before anything is written.
pub type Note<'a> = &'a dyn Fn(&Path, &str);

/// The same as `publish`, for a run that keeps a record: a run stopped while saving can then tell
/// a result that was saved from one that was not.
pub fn publish_noted(
    result: &Path,
    dir: &Path,
    name: &str,
    conflict: Conflict,
    sources: &[(PathBuf, Identity)],
    note: Option<Note>,
) -> Result<Outcome> {
    let want = dir.join(name);
    if want.parent() != Some(dir) || name.is_empty() {
        return Err(FfError::invalid("the output name must be a plain file name"));
    }
    if conflict == Conflict::Skip && want.symlink_metadata().is_ok() {
        return Ok(Outcome::Skipped);
    }
    if conflict == Conflict::Ask && want.symlink_metadata().is_ok() {
        return Err(FfError::DestinationExists);
    }
    let temp = dir.join(staged_name());
    let mut out = OpenOptions::new().write(true).create_new(true).open(&temp)?;
    // Only the file we just created belongs to this save. Recovery can now note its identity.
    let staged = Staged(temp);
    if let Some(note) = note {
        note(&staged.0, &hex(&digest(File::open(result)?)?.0));
    }
    let mut input = File::open(result)?;
    let (mut h, mut n, mut buf) = (Sha256::new(), 0u64, vec![0u8; 1 << 18]);
    loop {
        let k = input.read(&mut buf)?;
        if k == 0 {
            break;
        }
        out.write_all(&buf[..k])?;
        h.update(&buf[..k]);
        n += k as u64;
    }
    if n == 0 {
        return Err(FfError::verify("the result is empty"));
    }
    out.sync_all()?;
    drop(out);
    let expect: [u8; 32] = h.finalize().into();
    if digest(File::open(&staged.0)?)? != (expect, n) {
        return Err(FfError::verify("the saved bytes differ from the result"));
    }
    for (p, id) in sources {
        id.check(p)?;
    }

    if conflict == Conflict::Replace {
        if let Ok(m) = want.symlink_metadata() {
            let _ = fs::set_permissions(&staged.0, m.permissions());
        }
    }
    place(&staged.0, dir, name, conflict)
}

/// Gives a finished file its name. Only `Replace` ever takes the place of another file.
pub(crate) fn place(staged: &Path, dir: &Path, name: &str, conflict: Conflict) -> Result<Outcome> {
    let want = dir.join(name);
    if conflict == Conflict::Replace {
        if want.symlink_metadata().is_ok_and(|m| !m.is_file()) {
            return Err(FfError::invalid("only a regular file can be replaced"));
        }
        fs::rename(staged, &want)?;
        sync_dir(dir);
        return Ok(Outcome::Saved(want));
    }
    for k in 1..100_000 {
        let target = if k == 1 {
            want.clone()
        } else {
            dir.join(numbered(name, k))
        };
        match move_new(staged, &target) {
            Ok(()) => {
                sync_dir(dir);
                return Ok(Outcome::Saved(target));
            }
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => match conflict {
                Conflict::Skip => return Ok(Outcome::Skipped),
                Conflict::Ask => return Err(FfError::DestinationExists),
                _ => {}
            },
            Err(e) => return Err(e.into()),
        }
    }
    Err(FfError::DestinationExists)
}

/// Whether a path leads to one of these files, by any name.
pub fn is_one_of(p: &Path, files: &[(PathBuf, Identity)]) -> bool {
    files.iter().any(|f| f.0 == p) || Identity::of(p).is_ok_and(|i| files.iter().any(|f| f.1.same_file(&i)))
}

fn sync_dir(_dir: &Path) {
    #[cfg(unix)]
    if let Ok(d) = File::open(_dir) {
        let _ = d.sync_all();
    }
}

/// Atomic rename that never overwrites.
#[cfg(unix)]
fn move_new(from: &Path, to: &Path) -> std::io::Result<()> {
    use std::{ffi::CString, os::unix::ffi::OsStrExt};
    let c = |p: &Path| {
        CString::new(p.as_os_str().as_bytes()).map_err(|_| std::io::Error::from(std::io::ErrorKind::InvalidInput))
    };
    let (a, b) = (c(from)?, c(to)?);
    // SAFETY: both paths are valid NUL-terminated strings that outlive the call.
    #[cfg(target_os = "linux")]
    let r = unsafe {
        libc::syscall(
            libc::SYS_renameat2,
            libc::AT_FDCWD,
            a.as_ptr(),
            libc::AT_FDCWD,
            b.as_ptr(),
            libc::RENAME_NOREPLACE,
        )
    } as i32;
    #[cfg(target_os = "macos")]
    let r = unsafe { libc::renamex_np(a.as_ptr(), b.as_ptr(), libc::RENAME_EXCL) };
    #[cfg(not(any(target_os = "linux", target_os = "macos")))]
    let r = {
        let _ = (a, b);
        return link_new(from, to);
    };
    if r == 0 {
        return Ok(());
    }
    let e = std::io::Error::last_os_error();
    // Some network and removable file systems lack exclusive rename.
    if matches!(e.raw_os_error(), Some(libc::EINVAL | libc::ENOSYS | libc::ENOTSUP)) {
        return link_new(from, to);
    }
    Err(e)
}
#[cfg(unix)]
fn link_new(from: &Path, to: &Path) -> std::io::Result<()> {
    match fs::hard_link(from, to) {
        Ok(()) => fs::remove_file(from),
        Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => Err(e),
        // Last resort without links: reserve the name exclusively, then rename over our own empty file.
        Err(_) => {
            OpenOptions::new().write(true).create_new(true).open(to)?;
            fs::rename(from, to).inspect_err(|_| {
                let _ = fs::remove_file(to);
            })
        }
    }
}
#[cfg(windows)]
fn move_new(from: &Path, to: &Path) -> std::io::Result<()> {
    use std::os::windows::ffi::OsStrExt;
    let w = |p: &Path| p.as_os_str().encode_wide().chain([0]).collect::<Vec<u16>>();
    let (a, b) = (w(from), w(to));
    // SAFETY: both buffers are NUL-terminated and outlive the call. Without REPLACE_EXISTING an existing target fails.
    if unsafe {
        windows_sys::Win32::Storage::FileSystem::MoveFileExW(
            a.as_ptr(),
            b.as_ptr(),
            windows_sys::Win32::Storage::FileSystem::MOVEFILE_WRITE_THROUGH,
        )
    } != 0
    {
        Ok(())
    } else {
        Err(std::io::Error::last_os_error())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn names(d: &Path) -> Vec<String> {
        let mut v: Vec<_> = fs::read_dir(d)
            .unwrap()
            .map(|e| e.unwrap().file_name().into_string().unwrap())
            .collect();
        v.sort();
        v
    }

    #[test]
    fn collisions_replacement_and_cleanup() {
        let t = tempfile::tempdir().unwrap();
        let (src, dir) = (t.path().join("r"), t.path().join("out"));
        fs::create_dir(&dir).unwrap();
        fs::write(&src, b"new").unwrap();
        fs::write(dir.join("a.pdf"), b"old").unwrap();
        let go = |c| publish(&src, &dir, "a.pdf", c, &[]);
        assert_eq!(go(Conflict::Skip).unwrap(), Outcome::Skipped);
        assert_eq!(go(Conflict::Ask), Err(FfError::DestinationExists));
        assert_eq!(go(Conflict::Number).unwrap(), Outcome::Saved(dir.join("a (2).pdf")));
        assert_eq!(fs::read(dir.join("a.pdf")).unwrap(), b"old");
        go(Conflict::Replace).unwrap();
        assert_eq!(fs::read(dir.join("a.pdf")).unwrap(), b"new");
        assert_eq!(names(&dir), ["a (2).pdf", "a.pdf"], "no staging files remain");
        assert!(publish(&src, &dir, "../x", Conflict::Number, &[]).is_err());
    }
    #[test]
    fn a_changed_input_stops_the_save() {
        let t = tempfile::tempdir().unwrap();
        let (src, input) = (t.path().join("r"), t.path().join("in"));
        fs::write(&src, b"new").unwrap();
        fs::write(&input, b"one").unwrap();
        let id = Identity::of(&input).unwrap();
        fs::write(&input, b"changed").unwrap();
        assert_eq!(
            publish(&src, t.path(), "o", Conflict::Number, &[(input, id)]),
            Err(FfError::InputChanged)
        );
        assert_eq!(names(t.path()), ["in", "r"]);
    }
    #[test]
    fn simultaneous_saves_never_overwrite() {
        let t = tempfile::tempdir().unwrap();
        let d = t.path();
        std::thread::scope(|s| {
            for i in 0..12 {
                s.spawn(move || {
                    let r = d.join(format!("r{i}"));
                    fs::write(&r, [i as u8 + 1]).unwrap();
                    publish(&r, d, "x.bin", Conflict::Number, &[]).unwrap();
                });
            }
        });
        let mut all: Vec<u8> = names(d)
            .iter()
            .filter(|n| n.starts_with('x'))
            .map(|n| fs::read(d.join(n)).unwrap()[0])
            .collect();
        all.sort();
        assert_eq!(all, (1..=12).collect::<Vec<u8>>());
    }
}
