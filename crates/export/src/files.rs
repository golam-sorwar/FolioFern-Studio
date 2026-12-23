//! Collecting input files from selections and folders.
use std::{
    cmp::Ordering,
    collections::HashSet,
    fs,
    path::{Path, PathBuf},
};

pub const IMAGES: [&str; 15] = [
    "jpg", "jpeg", "png", "webp", "heic", "heif", "avif", "tif", "tiff", "bmp", "gif", "ico", "svg", "jfif", "psd",
];
pub const DOCUMENTS: [&str; 17] = [
    "docx", "doc", "odt", "rtf", "xlsx", "xls", "ods", "csv", "pptx", "ppt", "odp", "html", "htm", "md", "markdown",
    "mdown", "txt",
];

/// Orders `page2` before `page10`.
pub fn natural(a: &str, b: &str) -> Ordering {
    let (mut x, mut y) = (a.chars().peekable(), b.chars().peekable());
    loop {
        match (x.peek().copied(), y.peek().copied()) {
            (None, None) => return a.cmp(b),
            (None, _) => return Ordering::Less,
            (_, None) => return Ordering::Greater,
            (Some(p), Some(q)) if p.is_ascii_digit() && q.is_ascii_digit() => {
                let take = |i: &mut std::iter::Peekable<std::str::Chars>| {
                    let mut s = String::new();
                    while let Some(c) = i.next_if(char::is_ascii_digit) {
                        s.push(c);
                    }
                    s.trim_start_matches('0').to_owned()
                };
                let (m, n) = (take(&mut x), take(&mut y));
                let o = m.len().cmp(&n.len()).then_with(|| m.cmp(&n));
                if o != Ordering::Equal {
                    return o;
                }
            }
            (Some(p), Some(q)) => {
                let o = p.to_lowercase().cmp(q.to_lowercase());
                if o != Ordering::Equal {
                    return o;
                }
                x.next();
                y.next();
            }
        }
    }
}

/// Personal certificates, offered only by the signing tool.
pub const CERTIFICATES: [&str; 2] = ["p12", "pfx"];
/// Answers of forms, comments of reviewers, subtitles, lists of sources, and numbers and shapes for drawings.
pub const DATA: [&str; 13] = [
    "xfdf", "json", "srt", "vtt", "ass", "ssa", "bib", "bibtex", "csv", "tsv", "geojson", "topojson", "css",
];
/// Archives the Files page can open. 7z can be chosen so the refusal names the missing engine.
pub const ARCHIVES: [&str; 6] = ["zip", "tar", "gz", "tgz", "taz", "7z"];

pub fn supported(p: &Path) -> bool {
    let e = p
        .extension()
        .map(|e| e.to_string_lossy().to_ascii_lowercase())
        .unwrap_or_default();
    e == "pdf"
        || IMAGES.contains(&e.as_str())
        || ff_core::MEDIA_EXTENSIONS.contains(&e.as_str())
        || DOCUMENTS.contains(&e.as_str())
}

/// Files in a folder. Each real folder is visited once, so links cannot cause a loop.
/// Fails only when the folder itself can't be read, for example because its drive is gone.
/// `skip` is a folder for results, so work on a folder never picks up what it made before.
pub fn collect(root: &Path, recursive: bool, skip: Option<&Path>) -> std::io::Result<Vec<PathBuf>> {
    fs::read_dir(root)?;
    let skip = skip.and_then(|s| fs::canonicalize(s).ok());
    let (mut out, mut seen, mut todo) = (vec![], HashSet::new(), vec![root.to_path_buf()]);
    while let Some(d) = todo.pop() {
        let Ok(real) = fs::canonicalize(&d) else { continue };
        if d != root && skip.as_ref() == Some(&real) || !seen.insert(real) {
            continue;
        }
        for e in fs::read_dir(&d).into_iter().flatten().flatten() {
            let p = e.path();
            if e.file_name().to_string_lossy().starts_with('.') {
                continue;
            }
            let Ok(m) = fs::metadata(&p) else { continue };
            if m.is_dir() {
                if recursive {
                    todo.push(p);
                }
            } else if m.is_file() && supported(&p) {
                out.push(p);
            }
        }
    }
    out.sort_by(|a, b| natural(&a.to_string_lossy(), &b.to_string_lossy()));
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn folders_are_read_without_earlier_results() {
        let t = tempfile::tempdir().unwrap();
        for p in [
            "a.jpg",
            "sub/b.png",
            "sub/deep/c.pdf",
            "results/a.jpg",
            ".hidden/d.jpg",
            "notes.xyz",
        ] {
            let p = t.path().join(p);
            fs::create_dir_all(p.parent().unwrap()).unwrap();
            fs::write(p, b"x").unwrap();
        }
        let names = |recursive, skip: Option<&str>| -> Vec<String> {
            let skip = skip.map(|s| t.path().join(s));
            collect(t.path(), recursive, skip.as_deref())
                .unwrap()
                .iter()
                .map(|p| p.strip_prefix(t.path()).unwrap().to_string_lossy().replace('\\', "/"))
                .collect()
        };
        assert_eq!(names(false, None), ["a.jpg"]);
        assert_eq!(names(true, Some("results")), ["a.jpg", "sub/b.png", "sub/deep/c.pdf"]);
        assert_eq!(names(true, None).len(), 4);
        // Results next to the originals must not hide the originals.
        assert_eq!(names(true, Some("")).len(), 4);
    }
    #[test]
    fn natural_order() {
        let mut v = ["page10", "Page2", "page1", "a", "page02b"];
        v.sort_by(|a, b| natural(a, b));
        assert_eq!(v, ["a", "page1", "Page2", "page02b", "page10"]);
    }
}
