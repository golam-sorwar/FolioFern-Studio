//! Copies between folders: every failure here is a real one, on real files.
use ff_core::{recipe::Conflict, FfError, FileState, LeftOutWhy, Result};
use ff_export::transfer::*;
use std::{
    collections::HashSet,
    fs,
    path::{Path, PathBuf},
    time::{Duration, SystemTime},
};

struct Place(tempfile::TempDir);
impl Place {
    fn new() -> Self {
        let t = tempfile::tempdir().unwrap();
        fs::create_dir(t.path().join("card")).unwrap();
        fs::create_dir(t.path().join("disk")).unwrap();
        Self(t)
    }
    fn at(&self, p: &str) -> PathBuf {
        self.0.path().join(p)
    }
    fn put(&self, p: &str, b: impl AsRef<[u8]>) {
        let p = self.at(p);
        fs::create_dir_all(p.parent().unwrap()).unwrap();
        fs::write(p, b).unwrap();
    }
    fn list(&self) -> Listing {
        list_folder(&Root::new(&self.at("card")).unwrap(), false).unwrap()
    }
    fn go(&self, e: &Entry, conflict: Conflict, remove: bool) -> Result<Done> {
        self.go_with(e, conflict, remove, &mut |_, _| Ok(()))
    }
    fn go_with(
        &self,
        e: &Entry,
        conflict: Conflict,
        remove: bool,
        tick: &mut dyn FnMut(Step, u64) -> Result<()>,
    ) -> Result<Done> {
        let to = Root::new(&self.at("disk")).unwrap();
        let plan = Plan {
            to: &to,
            conflict,
            remove,
            written: &HashSet::new(),
        };
        copy(e, &plan, &mut |_| {}, tick)
    }
    /// Every file below the destination, also hidden ones.
    fn there(&self) -> Vec<String> {
        fn walk(d: &Path, base: &Path, out: &mut Vec<String>) {
            for e in fs::read_dir(d).unwrap().flatten() {
                if e.file_type().unwrap().is_dir() {
                    walk(&e.path(), base, out);
                } else {
                    out.push(shown(e.path().strip_prefix(base).unwrap()));
                }
            }
        }
        let (d, mut v) = (self.at("disk"), vec![]);
        walk(&d, &d, &mut v);
        v.sort();
        v
    }
}

#[test]
fn a_folder_arrives_whole_with_its_times_and_the_originals_stay() {
    let p = Place::new();
    p.put("card/a.txt", "one");
    p.put("card/trip/b.txt", vec![7u8; 3 << 20]);
    p.put("card/empty.txt", "");
    p.put("card/.hidden", "x");
    let old = SystemTime::UNIX_EPOCH + Duration::from_secs(1_500_000_000);
    // Windows changes the time only of a file that may be written.
    let a = fs::OpenOptions::new().write(true).open(p.at("card/a.txt")).unwrap();
    a.set_modified(old).unwrap();
    drop(a);
    let l = p.list();
    assert_eq!(
        l.entries.iter().map(Entry::shown).collect::<Vec<_>>(),
        ["a.txt", "empty.txt", "trip/b.txt"]
    );
    assert_eq!((l.left_out_count, l.left_out[0].why), (1, LeftOutWhy::Hidden));
    let (mut wrote, mut read) = (0, 0);
    for e in &l.entries {
        let d = p
            .go_with(e, Conflict::Number, false, &mut |s, n| {
                match s {
                    Step::Copy => wrote += n,
                    _ => read += n,
                }
                Ok(())
            })
            .unwrap();
        assert_eq!(d.state, FileState::Copied);
    }
    assert_eq!((wrote, read), (3 + (3 << 20), 3 + (3 << 20)), "every byte is read back");
    assert_eq!(p.there(), ["card/a.txt", "card/empty.txt", "card/trip/b.txt"]);
    assert_eq!(fs::read(p.at("disk/card/trip/b.txt")).unwrap(), vec![7u8; 3 << 20]);
    let m = fs::metadata(p.at("disk/card/a.txt")).unwrap();
    assert_eq!(m.modified().unwrap(), old);
    assert_eq!(fs::read(p.at("card/a.txt")).unwrap(), b"one");
}

#[test]
fn an_existing_file_is_only_replaced_when_that_was_chosen() {
    let p = Place::new();
    p.put("card/a.txt", "new");
    p.put("disk/card/a.txt", "old!");
    let e = &p.list().entries[0];
    assert_eq!(p.go(e, Conflict::Skip, false).unwrap().state, FileState::Skipped);
    assert_eq!(p.go(e, Conflict::Ask, false), Err(FfError::DestinationExists));
    let d = p.go(e, Conflict::Number, false).unwrap();
    assert_eq!(d.saved.unwrap(), Path::new("card").join("a (2).txt"));
    assert_eq!(fs::read(p.at("disk/card/a.txt")).unwrap(), b"old!");
    p.go(e, Conflict::Replace, false).unwrap();
    assert_eq!(fs::read(p.at("disk/card/a.txt")).unwrap(), b"new");
    // The same bytes are recognised instead of being copied again.
    let d = p.go(e, Conflict::Number, false).unwrap();
    assert_eq!(d.state, FileState::Present);
    assert_eq!(p.there(), ["card/a (2).txt", "card/a.txt"]);
}

#[test]
fn replacing_spares_what_the_same_transfer_wrote() {
    let p = Place::new();
    p.put("card/a.txt", "one");
    let e = &p.list().entries[0];
    let key = p.go(e, Conflict::Number, false).unwrap().key.unwrap();
    // Two originals can want one name where the destination ignores letter case.
    p.put("card/a.txt", "two two");
    let e = &p.list().entries[0];
    let to = Root::new(&p.at("disk")).unwrap();
    let plan = Plan {
        to: &to,
        conflict: Conflict::Replace,
        remove: false,
        written: &HashSet::from([key]),
    };
    copy(e, &plan, &mut |_| {}, &mut |_, _| Ok(())).unwrap();
    assert_eq!(p.there(), ["card/a (2).txt", "card/a.txt"]);
}

#[test]
fn a_file_changed_while_it_is_copied_is_not_accepted() {
    let p = Place::new();
    p.put("card/log.txt", vec![1u8; 4 << 20]);
    let e = &p.list().entries[0];
    for grow in [true, false] {
        // Two changes within one tick of the system's clock have the same time.
        std::thread::sleep(std::time::Duration::from_millis(50));
        let e = Entry {
            identity: ff_export::Identity::of(&p.at("card/log.txt")).unwrap(),
            ..e.clone()
        };
        let mut once = true;
        let r = p.go_with(&e, Conflict::Number, true, &mut |_, _| {
            if std::mem::take(&mut once) {
                let mut f = fs::OpenOptions::new()
                    .write(true)
                    .append(grow)
                    .open(p.at("card/log.txt"))
                    .unwrap();
                std::io::Write::write_all(&mut f, b"changed").unwrap();
            }
            Ok(())
        });
        assert_eq!(r, Err(FfError::InputChanged), "grow: {grow}");
        assert!(p.at("card/log.txt").exists() && p.there().is_empty());
    }
}

#[test]
fn moving_removes_only_what_was_proven_and_did_not_change() {
    let p = Place::new();
    p.put("card/a.txt", vec![1u8; 100]);
    p.put("card/b.txt", vec![2u8; 100]);
    let l = p.list();
    assert_eq!(
        p.go(&l.entries[0], Conflict::Number, true).unwrap().state,
        FileState::Moved
    );
    assert!(!p.at("card/a.txt").exists());
    assert_eq!(fs::read(p.at("disk/card/a.txt")).unwrap(), [1u8; 100]);
    // Changed between the comparison and the removal: the copy stays, and so does the original.
    let d = p
        .go_with(&l.entries[1], Conflict::Number, true, &mut |s, _| {
            if s == Step::Again {
                fs::write(p.at("card/b.txt"), [3u8; 100]).unwrap();
            }
            Ok(())
        })
        .unwrap();
    assert_eq!((d.state, d.note), (FileState::Kept, Some(FfError::InputChanged)));
    assert_eq!(fs::read(p.at("card/b.txt")).unwrap(), [3u8; 100]);
    // A copy that was there before is no reason to remove an original.
    p.put("card/c.txt", "same");
    p.put("disk/card/c.txt", "same");
    let l = p.list();
    let c = l.entries.iter().find(|e| e.shown() == "c.txt").unwrap();
    assert_eq!(p.go(c, Conflict::Number, true).unwrap().state, FileState::Present);
    assert!(p.at("card/c.txt").exists());
}

/// Whatever damages a copy between writing and reading, the original stays and nothing gets the name.
#[test]
fn a_copy_that_reads_back_differently_is_thrown_away() {
    let p = Place::new();
    p.put("card/a.txt", vec![1u8; 2 << 20]);
    let e = &p.list().entries[0];
    let to = Root::new(&p.at("disk")).unwrap();
    let plan = Plan {
        to: &to,
        conflict: Conflict::Number,
        remove: true,
        written: &HashSet::new(),
    };
    let hidden = std::cell::RefCell::new(PathBuf::new());
    let mut read = 0;
    let r = copy(
        e,
        &plan,
        &mut |h| *hidden.borrow_mut() = p.at("disk").join(h),
        &mut |s, n| {
            if s == Step::Check {
                read += n;
                if read == 1 << 20 {
                    use std::io::{Seek, Write};
                    let mut f = fs::OpenOptions::new().write(true).open(&*hidden.borrow()).unwrap();
                    f.seek(std::io::SeekFrom::Start((2 << 20) - 1)).unwrap();
                    f.write_all(&[9]).unwrap();
                }
            }
            Ok(())
        },
    );
    assert!(matches!(r, Err(FfError::VerificationFailed { .. })), "{r:?}");
    assert!(p.at("card/a.txt").exists() && p.there().is_empty());
}

#[test]
fn stopping_leaves_no_partial_file() {
    let p = Place::new();
    p.put("card/a.txt", vec![1u8; 4 << 20]);
    let mut n = 0;
    let r = p.go_with(&p.list().entries[0], Conflict::Number, true, &mut |_, _| {
        n += 1;
        if n == 2 {
            Err(FfError::Cancelled)
        } else {
            Ok(())
        }
    });
    assert_eq!(r, Err(FfError::Cancelled));
    assert!(p.there().is_empty() && p.at("card/a.txt").exists());
}

#[cfg(unix)]
#[test]
fn links_are_never_followed_on_either_side() {
    use std::os::unix::fs::symlink;
    let p = Place::new();
    p.put("private/secret.txt", "secret");
    p.put("card/in/a.txt", "fine");
    symlink(p.at("private/secret.txt"), p.at("card/link.txt")).unwrap();
    symlink(p.at("private"), p.at("card/folder")).unwrap();
    symlink(p.at("card"), p.at("card/loop")).unwrap();
    let l = p.list();
    assert_eq!((l.entries.len(), l.left_out_count), (1, 3));
    assert!(l.left_out.iter().all(|x| x.why == LeftOutWhy::Link));
    assert!(list_files(&[p.at("card/link.txt")]).unwrap().entries.is_empty());
    // A folder exchanged for a link after the list was made.
    fs::remove_dir_all(p.at("card/in")).unwrap();
    p.put("private/a.txt", "fine");
    symlink(p.at("private"), p.at("card/in")).unwrap();
    assert!(matches!(
        p.go(&l.entries[0], Conflict::Number, true),
        Err(FfError::InvalidRequest { .. })
    ));
    // A link at the destination that leads elsewhere.
    fs::remove_file(p.at("card/in")).unwrap();
    p.put("card/in/a.txt", "fine");
    let l = p.list();
    fs::create_dir(p.at("disk/card")).unwrap();
    symlink(p.at("private"), p.at("disk/card/in")).unwrap();
    assert!(p.go(&l.entries[0], Conflict::Replace, true).is_err());
    assert_eq!(fs::read_dir(p.at("private")).unwrap().count(), 2);
    assert!(p.at("card/in/a.txt").exists());
}

#[cfg(unix)]
#[test]
fn an_original_is_never_taken_for_its_own_copy() {
    let p = Place::new();
    p.put("card/a.txt", "only one");
    let to = Root::new(&p.at("card")).unwrap();
    let l = list_files(&[p.at("card/a.txt")]).unwrap();
    for conflict in [Conflict::Number, Conflict::Replace] {
        let plan = Plan {
            to: &to,
            conflict,
            remove: true,
            written: &HashSet::new(),
        };
        assert!(copy(&l.entries[0], &plan, &mut |_| {}, &mut |_, _| Ok(())).is_err());
    }
    // The same through another name of one file.
    fs::create_dir(p.at("disk/card")).unwrap();
    fs::hard_link(p.at("card/a.txt"), p.at("disk/card/a.txt")).unwrap();
    assert!(p.go(&p.list().entries[0], Conflict::Number, true).is_err());
    assert_eq!(fs::read(p.at("card/a.txt")).unwrap(), b"only one");
    let from = Root::new(&p.at("card")).unwrap();
    let parent = Root::new(p.0.path()).unwrap();
    p.put("card/sub/x", "x");
    assert!(check_places(&from, &from).is_err() && check_places(&from, &parent).is_err());
    assert!(check_places(&from, &Root::new(&p.at("card/sub")).unwrap()).is_err());
    assert!(check_places(&from, &Root::new(&p.at("disk")).unwrap()).is_ok());
}

#[test]
fn only_leftovers_of_a_crash_are_cleared() {
    let p = Place::new();
    let own = format!(".{}.tmp", "a1".repeat(16));
    p.put(&format!("disk/card/{own}"), "part");
    p.put("disk/card/.notes.tmp", "keep");
    p.put("private.txt", "keep");
    let to = Root::new(&p.at("disk")).unwrap();
    clear_staged(&to, &Path::new("card").join(&own));
    clear_staged(&to, &Path::new("card").join(".notes.tmp"));
    clear_staged(&to, Path::new("../private.txt"));
    assert_eq!(p.there(), ["card/.notes.tmp"]);
    assert!(p.at("private.txt").exists());
}

/// A drive of 8 MB that can be filled and taken away. `None` where this account may not make one.
#[cfg(target_os = "linux")]
struct Stick(PathBuf);
#[cfg(target_os = "linux")]
impl Stick {
    fn plug(at: &Path) -> Option<Self> {
        let path = std::ffi::CString::new(at.to_str()?).ok()?;
        let kind = c"tmpfs".as_ptr();
        // SAFETY: all strings end with a zero byte and live until the call returns.
        let r = unsafe { libc::mount(kind, path.as_ptr(), kind, 0, c"size=8m".as_ptr().cast()) };
        if r != 0 {
            eprintln!("not run: making a drive needs an administrator");
        }
        (r == 0).then(|| Self(at.into()))
    }
}
#[cfg(target_os = "linux")]
impl Drop for Stick {
    fn drop(&mut self) {
        let path = std::ffi::CString::new(self.0.to_str().unwrap()).unwrap();
        // SAFETY: the path ends with a zero byte.
        unsafe { libc::umount2(path.as_ptr(), libc::MNT_DETACH) };
    }
}
#[cfg(target_os = "linux")]
#[test]
fn a_full_drive_and_a_drive_that_goes_away_leave_the_originals() {
    let p = Place::new();
    p.put("card/big.bin", vec![5u8; 6 << 20]);
    p.put("card/small.bin", vec![6u8; 3 << 20]);
    let l = p.list();
    let Some(stick) = Stick::plug(&p.at("disk")) else {
        return;
    };
    assert_eq!(
        p.go(&l.entries[0], Conflict::Number, false).unwrap().state,
        FileState::Copied
    );
    // Known before anything is written.
    let r = p.go(&l.entries[1], Conflict::Number, true);
    assert!(matches!(r, Err(FfError::LowSpace { .. })), "{r:?}");
    // Full only while it is written, because something else took the space.
    fs::remove_file(p.at("disk/card/big.bin")).unwrap();
    let mut first = true;
    let r = p.go_with(&l.entries[1], Conflict::Number, true, &mut |_, _| {
        if std::mem::take(&mut first) {
            let _ = fs::write(p.at("disk/other"), vec![1u8; 8 << 20]);
        }
        Ok(())
    });
    assert_eq!(r, Err(FfError::DiskFull));
    assert_eq!(p.there(), ["other"], "nothing partial stays");
    fs::remove_file(p.at("disk/other")).unwrap();

    // Taken away before the next file: the empty folder it leaves is not the drive.
    let to = Root::new(&p.at("disk")).unwrap();
    drop(stick);
    let plan = Plan {
        to: &to,
        conflict: Conflict::Number,
        remove: true,
        written: &HashSet::new(),
    };
    let r = copy(&l.entries[1], &plan, &mut |_| {}, &mut |_, _| Ok(()));
    assert!(matches!(r, Err(FfError::Io { .. })), "{r:?}");
    assert!(p.there().is_empty());
    // Taken away while a file is written.
    let _stick = Stick::plug(&p.at("disk")).unwrap();
    let mut first = true;
    let r = p.go_with(&l.entries[1], Conflict::Number, true, &mut |_, _| {
        if std::mem::take(&mut first) {
            drop(Stick(p.at("disk")));
        }
        Ok(())
    });
    assert!(r.is_err(), "{r:?}");
    assert!(p.at("card/small.bin").exists() && p.at("card/big.bin").exists());
    assert_eq!(fs::read_dir(p.at("disk")).unwrap().count(), 0);
}

#[cfg(target_os = "linux")]
#[test]
fn moving_keeps_an_original_whose_details_would_be_lost() {
    let p = Place::new();
    for f in ["plain", "tagged", "downloaded"] {
        p.put(&format!("card/day/{f}.txt"), f);
    }
    let c = |s: &str| std::ffi::CString::new(s).unwrap();
    let mark = |file: &str, name: &str| {
        let (path, name) = (c(p.at(file).to_str().unwrap()), c(name));
        // SAFETY: both strings end with a zero byte, and the value is as long as is said.
        unsafe { libc::setxattr(path.as_ptr(), name.as_ptr(), b"holiday".as_ptr().cast(), 7, 0) == 0 }
    };
    assert!(
        mark("card/day/tagged.txt", "user.xdg.tags"),
        "this file system has no extended attributes"
    );
    assert!(mark("card/day/downloaded.txt", "user.xdg.origin.url"));
    for e in &p.list().entries {
        let d = p.go(e, Conflict::Number, true).unwrap();
        let there = e.root.join(&e.rel).exists();
        if e.rel.ends_with("tagged.txt") {
            assert_eq!((d.state, there), (FileState::Kept, true));
            assert!(d.note.unwrap().to_string().contains("user.xdg.tags"));
        } else {
            assert_eq!((d.state, there), (FileState::Moved, false), "{:?}", e.rel);
        }
    }
    assert_eq!(p.there().len(), 3, "the contents are copied either way");
}

#[test]
fn a_move_keeps_the_original_if_the_destination_disappears_during_the_final_read() {
    let p = Place::new();
    p.put("card/a.txt", "original");
    let e = &p.list().entries[0];
    let done = p.go_with(e, Conflict::Number, true, &mut |step, _| {
        if matches!(step, Step::Again) {
            fs::remove_file(p.at("disk/card/a.txt")).unwrap();
        }
        Ok(())
    });
    assert!(p.at("card/a.txt").exists());
    assert_eq!(fs::read(p.at("card/a.txt")).unwrap(), b"original");
    assert!(done.is_err());
}

#[test]
fn a_copy_removed_during_comparison_is_not_reported_as_present() {
    let p = Place::new();
    p.put("card/a.txt", "original");
    p.put("disk/card/a.txt", "original");
    let e = &p.list().entries[0];
    let result = p.go_with(e, Conflict::Number, false, &mut |step, _| {
        if matches!(step, Step::Check) {
            fs::remove_file(p.at("disk/card/a.txt")).unwrap();
        }
        Ok(())
    });
    assert!(result.is_err());
}

#[test]
fn replace_spares_a_file_that_changed_during_the_copy() {
    let p = Place::new();
    p.put("card/a.txt", "original");
    p.put("disk/card/a.txt", "old");
    let e = &p.list().entries[0];
    let result = p.go_with(e, Conflict::Replace, false, &mut |step, _| {
        if matches!(step, Step::Check) {
            p.put("disk/card/a.txt", "fresh work");
        }
        Ok(())
    });
    assert_eq!(fs::read(p.at("disk/card/a.txt")).unwrap(), b"fresh work");
    assert!(result.is_err());
}
