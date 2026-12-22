//! Very many files, very large files and a disk without room.
use ff_export::pack::pack;
use std::fs;
#[cfg(target_os = "linux")]
use {
    ff_core::{recipe::Conflict, FfError},
    ff_export::publish,
    std::path::Path,
};

#[test]
fn an_archive_holds_more_files_than_the_old_format_allows() {
    let t = tempfile::tempdir().unwrap();
    let f = t.path().join("one");
    fs::write(&f, b"text").unwrap();
    let to = t.path().join("many.zip");
    let list: Vec<_> = (0..66_000).map(|i| (f.clone(), format!("{i}.txt"))).collect();
    pack(&list, &to).unwrap();
    let mut z = zip::ZipArchive::new(fs::File::open(&to).unwrap()).unwrap();
    assert_eq!(z.len(), 66_000);
    assert_eq!(
        std::io::read_to_string(z.by_name("65999.txt").unwrap()).unwrap(),
        "text"
    );
}

/// Writes 9 GB, so it runs only when asked for: `cargo test -p ff-export -- --ignored`.
#[test]
#[ignore]
fn an_archive_holds_files_above_four_gigabytes() {
    let t = tempfile::tempdir().unwrap();
    let f = t.path().join("large");
    let size = (4u64 << 30) + 5;
    fs::File::create(&f).unwrap().set_len(size).unwrap();
    let to = t.path().join("large.zip");
    pack(&[(f.clone(), "a".into()), (f, "b".into())], &to).unwrap();
    let mut z = zip::ZipArchive::new(fs::File::open(&to).unwrap()).unwrap();
    for i in 0..2 {
        assert_eq!(
            std::io::copy(&mut z.by_index(i).unwrap(), &mut std::io::sink()).unwrap(),
            size
        );
    }
}

/// A folder on a disk of 1 MB. `None` where this account may not make one.
#[cfg(target_os = "linux")]
fn small_disk(at: &Path) -> Option<()> {
    let path = std::ffi::CString::new(at.to_str()?).ok()?;
    // SAFETY: all strings end with a zero byte and live until the call returns.
    let r = unsafe {
        libc::mount(
            c"tmpfs".as_ptr(),
            path.as_ptr(),
            c"tmpfs".as_ptr(),
            0,
            c"size=1m".as_ptr().cast(),
        )
    };
    (r == 0).then_some(())
}
#[cfg(target_os = "linux")]
#[test]
fn a_full_disk_is_named_and_leaves_nothing_behind() {
    let t = tempfile::tempdir().unwrap();
    let (disk, f) = (t.path().join("disk"), t.path().join("big"));
    fs::create_dir(&disk).unwrap();
    fs::write(&f, vec![7; 3 << 20]).unwrap();
    if small_disk(&disk).is_none() {
        eprintln!("skipped: making a small disk needs an administrator");
        return;
    }
    fs::write(disk.join("a.pdf"), b"old").unwrap();
    let saved = publish(&f, &disk, "a.pdf", Conflict::Replace, &[]);
    let packed = pack(&[(f.clone(), "a".into())], &disk.join("a.zip"));
    let old = fs::read(disk.join("a.pdf"));
    fs::remove_file(disk.join("a.zip")).unwrap();
    let left = fs::read_dir(&disk).unwrap().count();
    let path = std::ffi::CString::new(disk.to_str().unwrap()).unwrap();
    // SAFETY: the path ends with a zero byte.
    unsafe { libc::umount(path.as_ptr()) };
    assert_eq!((saved, packed), (Err(FfError::DiskFull), Err(FfError::DiskFull)));
    assert_eq!(
        (old.unwrap(), left),
        (b"old".to_vec(), 1),
        "the earlier file stays, and nothing else"
    );
}
