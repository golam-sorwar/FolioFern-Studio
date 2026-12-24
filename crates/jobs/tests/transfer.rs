//! Whole transfers: pausing, stopping, drives that go away, and an application that is killed.
use ff_core::{recipe::Conflict, FfError, FileState, ListFormat, TransferState, TransferStatus};
use ff_jobs::{
    transfer::{prepare, From},
    Notes, Transfers,
};
use std::{
    fs,
    path::{Path, PathBuf},
    sync::{Arc, Mutex},
    time::{Duration, Instant},
};

type Heard = Arc<Mutex<Vec<(Instant, TransferStatus)>>>;
struct Place {
    dir: tempfile::TempDir,
    heard: Heard,
    t: Transfers,
}
fn notes(at: &Path, run: &str) -> Notes {
    Notes::new(at.join("notes"), at.join("work"), run)
}
impl Place {
    fn new(files: usize, size: usize) -> Self {
        let dir = tempfile::tempdir().unwrap();
        for d in ["card/in", "disk"] {
            fs::create_dir_all(dir.path().join(d)).unwrap();
        }
        for i in 0..files {
            fs::write(dir.path().join(format!("card/in/{i:03}.bin")), vec![i as u8; size]).unwrap();
        }
        let heard = Heard::default();
        let h = heard.clone();
        let t = Transfers::new(
            Some(notes(dir.path(), "run1")),
            Box::new(move |s| h.lock().unwrap().push((Instant::now(), s))),
        );
        Self { dir, heard, t }
    }
    fn at(&self, p: &str) -> PathBuf {
        self.dir.path().join(p)
    }
    fn start(&self, conflict: Conflict, remove: bool) -> String {
        let from = From::Folder(self.at("card"));
        let (p, _) = prepare(&from, &self.at("disk"), conflict, remove, false).unwrap();
        self.t.start(p).unwrap()
    }
    fn wait(&self, id: &str, what: &str, f: impl Fn(&TransferStatus) -> bool) -> TransferStatus {
        let t = Instant::now();
        loop {
            let s = self.t.status(id).unwrap();
            if f(&s) {
                return s;
            }
            assert!(t.elapsed() < Duration::from_secs(60), "{what}: {s:?}");
            std::thread::sleep(Duration::from_millis(2));
        }
    }
    fn over(&self, id: &str) -> TransferStatus {
        self.wait(id, "ends", |s| s.state.finished() || s.state == TransferState::Halted)
    }
    fn copies(&self) -> usize {
        fs::read_dir(self.at("disk/card/in")).map_or(0, |d| d.count())
    }
}

#[test]
fn pausing_stops_inside_a_file_and_goes_on_with_the_next_byte() {
    let p = Place::new(1, 64 << 20);
    let id = p.start(Conflict::Number, false);
    p.wait(&id, "begins", |s| s.copied_bytes > 1 << 20);
    p.t.pause(&id, true).unwrap();
    std::thread::sleep(Duration::from_millis(150));
    let held = p.t.status(&id).unwrap();
    assert_eq!((held.state, held.speed, held.left), (TransferState::Paused, None, None));
    std::thread::sleep(Duration::from_millis(150));
    assert_eq!(
        p.t.status(&id).unwrap().copied_bytes,
        held.copied_bytes,
        "nothing moves"
    );
    assert_eq!((p.t.active(), p.t.paused()), (1, Some(true)));
    // Another transfer doesn't wait for a paused one.
    fs::create_dir(p.at("other")).unwrap();
    let (q, _) = prepare(
        &From::Files(vec![p.at("card/in/000.bin")]),
        &p.at("other"),
        Conflict::Number,
        false,
        false,
    )
    .unwrap();
    let b = p.t.start(q).unwrap();
    assert_eq!(p.over(&b).state, TransferState::Completed);
    p.t.pause(&id, false).unwrap();
    let s = p.over(&id);
    assert_eq!((s.state, s.copied_bytes), (TransferState::Completed, 64 << 20));
    assert_eq!(fs::read(p.at("disk/card/in/000.bin")).unwrap(), vec![0u8; 64 << 20]);
    assert!(!p.at("notes").exists(), "nothing is kept about finished work");
}

#[test]
fn cancelling_is_heard_at_once_and_keeps_what_was_copied() {
    let p = Place::new(20, 8 << 20);
    let id = p.start(Conflict::Number, true);
    p.wait(&id, "some are done", |s| s.done >= 2 && s.done < 10);
    let t = Instant::now();
    p.t.cancel(&id).unwrap();
    let heard = p
        .heard
        .lock()
        .unwrap()
        .iter()
        .rev()
        .find(|h| h.1.state == TransferState::Stopping)
        .unwrap()
        .0;
    assert!(heard - t < Duration::from_millis(150), "{:?}", heard - t);
    let s = p.over(&id);
    assert_eq!(s.state, TransferState::Cancelled);
    assert_eq!(p.copies(), s.done, "whole files only");
    let left = fs::read_dir(p.at("card/in")).unwrap().count();
    assert_eq!(left + s.done, 20, "every file is in one of the two places");
    p.t.retry(&id, None).unwrap();
    assert_eq!(p.over(&id).state, TransferState::Completed);
    assert_eq!((p.copies(), fs::read_dir(p.at("card/in")).unwrap().count()), (20, 0));
}

#[test]
fn one_bad_file_does_not_stop_the_others_and_the_report_names_no_place() {
    let p = Place::new(5, 1000);
    fs::create_dir_all(p.at("disk/card/in/002.bin")).unwrap();
    let from = From::Folder(p.at("card"));
    let (q, plan) = prepare(&from, &p.at("disk"), Conflict::Replace, false, false).unwrap();
    assert_eq!((plan.files, plan.bytes, plan.taken, plan.present), (5, 5000, 1, 0));
    // Changed after it was listed.
    fs::write(p.at("card/in/003.bin"), "other").unwrap();
    let id = p.t.start(q).unwrap();
    let s = p.over(&id);
    assert_eq!((s.state, s.done, s.failed), (TransferState::Failed, 5, 2));
    let bad = p.t.rows(&id, 0, 10, true).unwrap();
    assert_eq!(
        bad.iter().map(|r| r.name.as_str()).collect::<Vec<_>>(),
        ["in/002.bin", "in/003.bin"]
    );
    assert_eq!(bad[1].error, Some(FfError::InputChanged));
    let good = p.t.rows(&id, 0, 1, false).unwrap().remove(0);
    assert_eq!((good.state, good.digest.unwrap().len()), (FileState::Copied, 64));
    let here = p.dir.path().to_string_lossy().into_owned();
    for f in [ListFormat::Csv, ListFormat::Json, ListFormat::Markdown] {
        let r = p.t.report(&id, f).unwrap();
        assert!(r.contains("in/") && !r.contains(&here) && !r.contains("tmp"), "{r}");
    }
    p.t.forget(&id);
    assert!(p.t.status(&id).is_err() && p.t.list().is_empty());
}

#[test]
fn nothing_is_begun_that_cannot_fit_or_would_meet_itself() {
    let p = Place::new(1, 10);
    // A sparse file claims more than any disk here has.
    let big = fs::File::create(p.at("card/big.bin")).unwrap();
    if big.set_len(1 << 43).is_ok() {
        let from = From::Folder(p.at("card"));
        let (q, plan) = prepare(&from, &p.at("disk"), Conflict::Number, false, false).unwrap();
        assert!(plan.needed > plan.free.unwrap());
        assert!(matches!(p.t.start(q), Err(FfError::LowSpace { scratch: false, .. })));
    }
    let inside = prepare(
        &From::Folder(p.at("card")),
        &p.at("card/in"),
        Conflict::Number,
        false,
        false,
    );
    assert!(inside.is_err());
    assert_eq!(fs::read_dir(p.at("disk")).unwrap().count(), 0);
}

#[cfg(target_os = "linux")]
fn mount(at: &Path, size: &str) -> bool {
    let c = |s: &str| std::ffi::CString::new(s).unwrap();
    let (path, kind, how) = (c(at.to_str().unwrap()), c("tmpfs"), c(size));
    // SAFETY: all strings end with a zero byte and live until the call returns.
    let ok = unsafe { libc::mount(kind.as_ptr(), path.as_ptr(), kind.as_ptr(), 0, how.as_ptr().cast()) } == 0;
    if !ok {
        eprintln!("not run: making a drive needs an administrator");
    }
    ok
}
#[cfg(target_os = "linux")]
fn unmount(at: &Path) {
    let path = std::ffi::CString::new(at.to_str().unwrap()).unwrap();
    // SAFETY: the path ends with a zero byte.
    unsafe { libc::umount2(path.as_ptr(), libc::MNT_DETACH) };
}
#[cfg(target_os = "linux")]
#[test]
fn a_transfer_waits_for_its_drive_and_never_fills_the_folder_left_behind() {
    let p = Place::new(12, 4 << 20);
    // The drive is a folder of its own, so the same one can be connected again with what is on it.
    fs::create_dir(p.at("stick")).unwrap();
    let bind = |on: bool| {
        if !on {
            return unmount(&p.at("disk"));
        }
        let c = |q: PathBuf| std::ffi::CString::new(q.to_str().unwrap()).unwrap();
        let (a, b) = (c(p.at("stick")), c(p.at("disk")));
        // SAFETY: as above.
        let r = unsafe {
            libc::mount(
                a.as_ptr(),
                b.as_ptr(),
                std::ptr::null(),
                libc::MS_BIND,
                std::ptr::null(),
            )
        };
        assert_eq!(r, 0);
    };
    if !mount(&p.at("stick"), "size=64m") {
        return;
    }
    bind(true);
    let id = p.start(Conflict::Number, true);
    p.wait(&id, "some are done", |s| s.done >= 2);
    bind(false);
    let s = p.over(&id);
    assert_eq!(s.state, TransferState::Halted, "{s:?}");
    assert!(s.done < 12 && s.failed == 0);
    assert_eq!(
        fs::read_dir(p.at("disk")).unwrap().count(),
        0,
        "the system disk stays clean"
    );
    let left = fs::read_dir(p.at("card/in")).unwrap().count();
    assert_eq!(left, 12 - s.done, "only proven files were removed");
    let e = p.t.retry(&id, None).unwrap_err();
    assert!(e.to_string().contains("isn’t connected"), "{e}");
    bind(true);
    p.t.retry(&id, None).unwrap();
    let s = p.over(&id);
    assert_eq!((s.state, s.done, p.copies()), (TransferState::Completed, 12, 12));
    assert_eq!(fs::read_dir(p.at("card/in")).unwrap().count(), 0);
    bind(false);
    unmount(&p.at("stick"));
}

#[cfg(target_os = "linux")]
#[test]
fn a_full_drive_halts_the_rest_and_goes_on_after_space_is_made() {
    let p = Place::new(6, 4 << 20);
    if !mount(&p.at("disk"), "size=40m") {
        return;
    }
    let from = From::Folder(p.at("card"));
    let (q, _) = prepare(&from, &p.at("disk"), Conflict::Number, false, false).unwrap();
    // Somebody else fills the drive after the check.
    let id = p.t.start(q).unwrap();
    p.t.pause(&id, true).unwrap();
    let _ = fs::write(p.at("disk/other"), vec![1u8; 40 << 20]);
    p.t.pause(&id, false).unwrap();
    let s = p.over(&id);
    assert_eq!(s.state, TransferState::Halted, "{s:?}");
    assert!(
        matches!(s.why, Some(FfError::DiskFull | FfError::LowSpace { .. })),
        "{s:?}"
    );
    assert_eq!(p.copies(), s.done);
    fs::remove_file(p.at("disk/other")).unwrap();
    p.t.retry(&id, None).unwrap();
    assert_eq!((p.over(&id).state, p.copies()), (TransferState::Completed, 6));
    unmount(&p.at("disk"));
}

const FILES: usize = 60;
/// Runs in a process of its own, which the test below kills.
fn child_that_is_killed(at: PathBuf) {
    let t = Transfers::new(Some(notes(&at, "run1")), Box::new(|_| {}));
    let (p, _) = prepare(
        &From::Folder(at.join("card")),
        &at.join("disk"),
        Conflict::Number,
        true,
        false,
    )
    .unwrap();
    t.start(p).unwrap();
    std::thread::sleep(Duration::from_secs(120));
}
#[test]
fn work_goes_on_after_the_application_was_killed() {
    if let Some(at) = std::env::var_os("FF_KILLED_AT") {
        return child_that_is_killed(at.into());
    }
    for kill_after in [3, 11] {
        let p = Place::new(FILES, 3 << 20);
        let mut child = std::process::Command::new(std::env::current_exe().unwrap())
            .args(["--exact", "work_goes_on_after_the_application_was_killed"])
            .env("FF_KILLED_AT", p.dir.path())
            .stdout(std::process::Stdio::null())
            .spawn()
            .unwrap();
        let t = Instant::now();
        while p.copies() < kill_after {
            assert!(t.elapsed() < Duration::from_secs(60));
            std::thread::sleep(Duration::from_millis(1));
        }
        child.kill().unwrap();
        child.wait().unwrap();
        // Every file is whole in at least one place.
        let base = p.dir.path().to_path_buf();
        let whole = |d: &str, i: usize| {
            fs::read(base.join(format!("{d}/{i:03}.bin"))).is_ok_and(|b| b == vec![i as u8; 3 << 20])
        };
        for i in 0..FILES {
            assert!(whole("card/in", i) || whole("disk/card/in", i), "{i}");
        }
        let next = Place {
            t: Transfers::new(Some(notes(p.dir.path(), "run2")), Box::new(|_| {})),
            heard: Heard::default(),
            dir: p.dir,
        };
        let l = next.t.interrupted();
        assert_eq!((l.len(), l[0].files, l[0].from.as_str()), (1, FILES, "card"));
        assert!(l[0].done > 0 && l[0].done < FILES);
        let id = next.t.resume(&l[0].id).unwrap();
        assert_eq!(next.over(&id).state, TransferState::Completed);
        assert!((0..FILES).all(|i| whole("disk/card/in", i)));
        assert_eq!(next.copies(), FILES, "no second copies and no partial files");
        // One original may stay: its copy was there, but nothing proved who made it.
        assert!(fs::read_dir(next.at("card/in")).unwrap().count() <= 1);
        assert!(next.t.interrupted().is_empty() && !next.at("notes").exists());
    }
}

#[test]
fn retry_rechecks_copies_after_an_interrupted_hundred_file_batch() {
    let p = Place::new(100, 1024);
    fs::create_dir_all(p.at("disk/card/in/099.bin")).unwrap();
    let id = p.start(Conflict::Ask, false);
    assert_eq!(p.over(&id).failed, 1);
    fs::remove_dir(p.at("disk/card/in/099.bin")).unwrap();
    fs::remove_file(p.at("disk/card/in/002.bin")).unwrap();
    fs::write(p.at("disk/card/in/003.bin"), vec![123; 1024]).unwrap();
    p.t.retry(&id, None).unwrap();
    let result = p.over(&id);
    assert_eq!(result.state, TransferState::Failed);
    assert_eq!(result.failed, 1);
    assert_eq!(fs::read(p.at("disk/card/in/003.bin")).unwrap(), vec![123; 1024]);
    fs::remove_file(p.at("disk/card/in/003.bin")).unwrap();
    p.t.retry(&id, None).unwrap();
    assert_eq!(p.over(&id).state, TransferState::Completed);
    for i in 0..100 {
        let path = format!("card/in/{i:03}.bin");
        assert_eq!(fs::read(p.at(&path)).unwrap(), vec![i as u8; 1024]);
        assert_eq!(fs::read(p.at(&format!("disk/{path}"))).unwrap(), vec![i as u8; 1024]);
    }
    assert_eq!(p.copies(), 100);
}

#[test]
fn a_failed_recovery_checkpoint_leaves_the_previous_note_available() {
    let p = Place::new(2, 1024);
    fs::create_dir_all(p.at("disk/card/in/001.bin")).unwrap();
    let id = p.start(Conflict::Ask, false);
    assert_eq!(p.over(&id).state, TransferState::Failed);
    let next = Transfers::new(Some(notes(p.dir.path(), "run2")), Box::new(|_| {}));
    let before = next.interrupted();
    assert_eq!(before.len(), 1);
    fs::write(p.at("notes/run2"), "cannot create the replacement notes directory").unwrap();
    assert!(next.resume(&before[0].id).is_err());
    assert_eq!(next.interrupted()[0].id, before[0].id);
    assert!(next.list().is_empty());
}

#[test]
fn retry_rejects_a_replaced_destination_even_if_the_last_name_exists() {
    let p = Place::new(2, 1024);
    fs::create_dir_all(p.at("disk/card/in/001.bin")).unwrap();
    let id = p.start(Conflict::Ask, false);
    assert_eq!(p.over(&id).state, TransferState::Failed);
    fs::rename(p.at("disk"), p.at("unplugged")).unwrap();
    fs::create_dir_all(p.at("disk/card/in")).unwrap();
    fs::write(p.at("disk/card/in/000.bin"), vec![17; 1024]).unwrap();
    assert!(p.t.retry(&id, None).is_err());
    assert_eq!(p.copies(), 1);
}

#[test]
fn replacing_never_reuses_approval_for_changed_copies() {
    for restart in [false, true] {
        let p = Place::new(2, 1024);
        fs::create_dir_all(p.at("disk/card/in/001.bin")).unwrap();
        let id = p.start(Conflict::Replace, false);
        assert_eq!(p.over(&id).failed, 1);
        let saved = p.at("disk/card/in/000.bin");
        fs::write(&saved, vec![49; 1024]).unwrap();
        fs::remove_dir(p.at("disk/card/in/001.bin")).unwrap();
        let (next, id) = if restart {
            let t = Transfers::new(Some(notes(p.dir.path(), "run2")), Box::new(|_| {}));
            let id = t.resume(&t.interrupted()[0].id).unwrap();
            (
                Place {
                    t,
                    heard: Heard::default(),
                    dir: p.dir,
                },
                id,
            )
        } else {
            p.t.retry(&id, None).unwrap();
            (p, id)
        };
        let status = next.over(&id);
        assert_eq!(fs::read(&saved).unwrap().first(), Some(&49));
        assert_eq!(status.failed, 1);
        assert_eq!(fs::read(next.at("disk/card/in/001.bin")).unwrap(), vec![1; 1024]);
    }
}

#[test]
fn replacing_is_limited_to_the_files_reviewed_before_start() {
    let p = Place::new(3, 32);
    fs::create_dir_all(p.at("disk/card/in")).unwrap();
    let dest = |i| p.at(&format!("disk/card/in/{i:03}.bin"));
    fs::write(dest(0), b"older").unwrap();
    fs::write(dest(1), b"older").unwrap();
    let (plan, _) = prepare(
        &From::Folder(p.at("card")),
        &p.at("disk"),
        Conflict::Replace,
        false,
        false,
    )
    .unwrap();
    fs::write(dest(1), b"new edit").unwrap();
    fs::write(dest(2), b"new file").unwrap();
    let status = p.over(&p.t.start(plan).unwrap());
    assert_eq!(fs::read(dest(0)).unwrap(), vec![0; 32]);
    assert_eq!(fs::read(dest(1)).unwrap(), b"new edit");
    assert_eq!(fs::read(dest(2)).unwrap(), b"new file");
    assert_eq!(status.failed, 2);
}
