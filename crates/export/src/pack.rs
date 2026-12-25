//! One archive from many results, written as a stream so its size doesn't matter.
use crate::{fold, names::numbered};
use ff_core::{FfError, Result};
use std::{
    collections::HashSet,
    fs::File,
    path::{Path, PathBuf},
};

/// Files that would share a name get a number.
pub fn pack(list: &[(PathBuf, String)], to: &Path) -> Result<()> {
    if list.is_empty() {
        return Err(FfError::invalid("there is nothing to pack"));
    }
    let failed = |e| match e {
        zip::result::ZipError::Io(e) => e.into(),
        _ => FfError::damaged("the archive could not be written"),
    };
    let file = std::fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(to)
        .map_err(|e| {
            if e.kind() == std::io::ErrorKind::AlreadyExists {
                FfError::DestinationExists
            } else {
                FfError::from(e)
            }
        })?;
    let mut z = zip::ZipWriter::new(file);
    // Pictures and PDFs are already compressed; packing them again only costs time.
    let how = zip::write::SimpleFileOptions::default()
        .compression_method(zip::CompressionMethod::Stored)
        .large_file(true);
    let mut used = HashSet::new();
    for (path, wanted) in list {
        let name = (1..)
            .map(|n| if n == 1 { wanted.clone() } else { numbered(wanted, n) })
            .find(|n| used.insert(fold::key(n)))
            .unwrap_or_default();
        z.start_file(name, how).map_err(failed)?;
        std::io::copy(&mut File::open(path)?, &mut z)?;
    }
    z.finish().map_err(failed)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn packing_never_overwrites_an_existing_archive() {
        let t = tempfile::tempdir().unwrap();
        let source = t.path().join("note.txt");
        let out = t.path().join("a.zip");
        std::fs::write(&source, b"note").unwrap();
        pack(&[(source.clone(), "note.txt".into())], &out).unwrap();
        let first = std::fs::read(&out).unwrap();
        assert_eq!(
            pack(&[(source, "note.txt".into())], &out),
            Err(FfError::DestinationExists)
        );
        assert_eq!(std::fs::read(&out).unwrap(), first);
    }
}
