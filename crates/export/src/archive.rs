//! Archive workspace (F04) and protection (F05): ZIP, TAR, TAR.GZ and single-stream GZIP are listed,
//! extracted and created offline. Extraction stages privately and moves into place only when every
//! entry passed, so a hostile archive never leaves partial or misplaced output.
use crate::{
    fold,
    publish::{place, Outcome},
};
use ff_core::{recipe::Conflict, FfError, Result, Warning};
use serde::{Deserialize, Serialize};
use std::{
    collections::HashSet,
    fs,
    io::{Read, Write},
    path::{Component, Path, PathBuf},
};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum ArchiveFormat {
    Zip,
    Tar,
    TarGz,
    GzipSingleStream,
    SevenZ,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FormatCapability {
    pub format: ArchiveFormat,
    pub browse: bool,
    pub extract: bool,
    pub create: bool,
    pub encryption: bool,
    pub preserves_empty_dirs: bool,
    pub single_stream: bool,
    pub note: String,
}

/// What each format can do here. 7z is named as not supported rather than silently failing.
pub fn format_support() -> Vec<FormatCapability> {
    let cap = |format, browse, extract, create, encryption, dirs, single, note: &str| FormatCapability {
        format,
        browse,
        extract,
        create,
        encryption,
        preserves_empty_dirs: dirs,
        single_stream: single,
        note: note.into(),
    };
    vec![
        cap(
            ArchiveFormat::Zip,
            true,
            true,
            true,
            true,
            true,
            false,
            "Encrypted ZIP (AES-256) can be read and written",
        ),
        cap(
            ArchiveFormat::Tar,
            true,
            true,
            true,
            false,
            true,
            false,
            "No compression, no encryption",
        ),
        cap(
            ArchiveFormat::TarGz,
            true,
            true,
            true,
            false,
            true,
            false,
            "TAR compressed with gzip",
        ),
        cap(
            ArchiveFormat::GzipSingleStream,
            true,
            true,
            false,
            false,
            false,
            true,
            "A single compressed file, not an archive of several",
        ),
        cap(
            ArchiveFormat::SevenZ,
            false,
            false,
            false,
            false,
            false,
            false,
            "Not supported yet: no 7z engine is bundled. Extract it with another program",
        ),
    ]
}

pub fn detect_format(path: &Path) -> Result<ArchiveFormat> {
    let mut head = [0u8; 8];
    let n = fs::File::open(path)?.read(&mut head)?;
    let head = &head[..n];
    let name = path
        .file_name()
        .map(|n| n.to_string_lossy().to_lowercase())
        .unwrap_or_default();
    if head.starts_with(b"PK\x03\x04") || head.starts_with(b"PK\x05\x06") {
        return Ok(ArchiveFormat::Zip);
    }
    if head.starts_with(b"7z\xBC\xAF\x27\x1C") {
        return Ok(ArchiveFormat::SevenZ);
    }
    if head.starts_with(&[0x1f, 0x8b]) {
        return Ok(
            if name.ends_with(".tar.gz") || name.ends_with(".tgz") || gz_holds_tar(path) {
                ArchiveFormat::TarGz
            } else {
                ArchiveFormat::GzipSingleStream
            },
        );
    }
    if name.ends_with(".tar") || is_tar(path) {
        return Ok(ArchiveFormat::Tar);
    }
    Err(FfError::unsupported("this archive format"))
}

fn is_tar(path: &Path) -> bool {
    let mut b = [0u8; 512];
    fs::File::open(path)
        .and_then(|mut f| f.read_exact(&mut b))
        .is_ok_and(|()| &b[257..262] == b"ustar")
}
fn gz_holds_tar(path: &Path) -> bool {
    let Ok(f) = fs::File::open(path) else { return false };
    let mut d = flate2::read::GzDecoder::new(f);
    let mut b = [0u8; 512];
    d.read_exact(&mut b).is_ok() && &b[257..262] == b"ustar"
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ArchiveEntry {
    pub path: String,
    pub is_dir: bool,
    pub size: u64,
    pub compressed_size: Option<u64>,
    pub encrypted: bool,
    pub is_link: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ArchiveListing {
    pub format: ArchiveFormat,
    pub single_stream: bool,
    pub encrypted: bool,
    pub entries: Vec<ArchiveEntry>,
    pub total_uncompressed: u64,
    pub warnings: Vec<Warning>,
}

#[derive(Debug, Clone)]
pub struct ExtractOptions {
    pub selected: Option<Vec<String>>,
    pub max_total_bytes: u64,
    pub max_entry_bytes: u64,
    pub max_entries: usize,
    pub max_expansion_ratio: u64,
}
impl Default for ExtractOptions {
    fn default() -> Self {
        Self {
            selected: None,
            max_total_bytes: 16 << 30,
            max_entry_bytes: 8 << 30,
            max_entries: 200_000,
            max_expansion_ratio: 1000,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ExtractReport {
    pub format: ArchiveFormat,
    pub extracted_files: usize,
    pub extracted_dirs: usize,
    pub bytes_written: u64,
    pub warnings: Vec<Warning>,
}

#[derive(Debug, Clone)]
pub struct CreateOptions {
    pub format: ArchiveFormat,
    pub password: Option<String>,
    pub include_empty_dirs: bool,
    pub conflict: Conflict,
}

/// A safe relative path from an entry name, or an error naming the hazard.
fn safe_relative(name: &str) -> Result<PathBuf> {
    let unified = name.replace('\\', "/");
    if unified.is_empty() || unified.contains('\0') || unified.chars().any(|c| c.is_control()) {
        return Err(FfError::invalid("the archive holds an entry with an unusable name"));
    }
    let first = unified.split('/').next().unwrap_or("");
    if unified.starts_with('/') || first.len() == 2 && first.ends_with(':') {
        return Err(FfError::invalid("the archive holds an entry with an absolute path"));
    }
    let mut out = PathBuf::new();
    for c in Path::new(&unified).components() {
        match c {
            Component::Normal(p) => out.push(p),
            Component::CurDir => {}
            _ => {
                return Err(FfError::invalid(
                    "the archive holds an entry that would leave the destination",
                ))
            }
        }
    }
    if out.as_os_str().is_empty() {
        return Err(FfError::invalid("the archive holds an entry with an empty path"));
    }
    Ok(out)
}

fn wrong_password(e: zip::result::ZipError) -> FfError {
    match e {
        zip::result::ZipError::InvalidPassword => FfError::WrongPassword,
        zip::result::ZipError::UnsupportedArchive(m) if m.to_lowercase().contains("password") => {
            FfError::PasswordRequired
        }
        _ => FfError::damaged("the archive is damaged"),
    }
}

pub fn list_archive(path: &Path, password: Option<&str>) -> Result<ArchiveListing> {
    let format = detect_format(path)?;
    let mut entries = vec![];
    let mut encrypted = false;
    match format {
        ArchiveFormat::SevenZ => return Err(FfError::unsupported("7z archives (no 7z engine is bundled)")),
        ArchiveFormat::Zip => {
            let mut z =
                zip::ZipArchive::new(fs::File::open(path)?).map_err(|_| FfError::damaged("the archive is damaged"))?;
            for i in 0..z.len() {
                let f = match password {
                    Some(_) => z.by_index_raw(i),
                    None => z.by_index_raw(i),
                }
                .map_err(|_| FfError::damaged("the archive is damaged"))?;
                encrypted |= f.encrypted();
                entries.push(ArchiveEntry {
                    path: f
                        .name()
                        .map_err(|_| FfError::damaged("an entry name is not valid"))?
                        .into_owned(),
                    is_dir: f.is_dir(),
                    size: f.size(),
                    compressed_size: Some(f.compressed_size()),
                    encrypted: f.encrypted(),
                    is_link: f.unix_mode().is_some_and(|m| m & 0o170000 == 0o120000),
                });
            }
        }
        ArchiveFormat::Tar | ArchiveFormat::TarGz => {
            let f = fs::File::open(path)?;
            let r: Box<dyn Read> = if format == ArchiveFormat::TarGz {
                Box::new(flate2::read::GzDecoder::new(f))
            } else {
                Box::new(f)
            };
            let mut t = tar::Archive::new(r);
            for e in t.entries().map_err(|_| FfError::damaged("the archive is damaged"))? {
                let e = e.map_err(|_| FfError::damaged("the archive is damaged"))?;
                let kind = e.header().entry_type();
                entries.push(ArchiveEntry {
                    path: e
                        .path()
                        .map_err(|_| FfError::damaged("an entry name is not valid"))?
                        .to_string_lossy()
                        .into_owned(),
                    is_dir: kind.is_dir(),
                    size: e.size(),
                    compressed_size: None,
                    encrypted: false,
                    is_link: kind.is_symlink() || kind.is_hard_link(),
                });
            }
        }
        ArchiveFormat::GzipSingleStream => {
            let stem = path
                .file_stem()
                .map_or_else(|| "file".into(), |s| s.to_string_lossy().into_owned());
            let mut d = flate2::read::GzDecoder::new(fs::File::open(path)?);
            let size =
                std::io::copy(&mut d, &mut std::io::sink()).map_err(|_| FfError::damaged("the file is damaged"))?;
            entries.push(ArchiveEntry {
                path: stem,
                is_dir: false,
                size,
                compressed_size: fs::metadata(path).ok().map(|m| m.len()),
                encrypted: false,
                is_link: false,
            });
        }
    }
    let total_uncompressed = entries.iter().map(|e| e.size).sum();
    let mut warnings = vec![];
    if entries.iter().any(|e| e.is_link) {
        warnings.push(Warning::new("links-in-archive", "links are listed but never extracted"));
    }
    let _ = password;
    Ok(ArchiveListing {
        format,
        single_stream: format == ArchiveFormat::GzipSingleStream,
        encrypted,
        entries,
        total_uncompressed,
        warnings,
    })
}

struct Budget<'a> {
    o: &'a ExtractOptions,
    total: u64,
    entries: usize,
    archive_len: u64,
    dest: &'a Path,
}
impl Budget<'_> {
    fn entry(&mut self) -> Result<()> {
        self.entries += 1;
        if self.entries > self.o.max_entries {
            return Err(FfError::invalid("the archive holds too many entries"));
        }
        Ok(())
    }
    /// Copies with limits checked as bytes arrive, never trusting the declared size.
    fn copy(&mut self, from: &mut dyn Read, to: &mut dyn Write) -> Result<u64> {
        let mut buf = [0u8; 64 * 1024];
        let mut mine = 0u64;
        loop {
            let n = from.read(&mut buf).map_err(|e| match e.kind() {
                std::io::ErrorKind::InvalidData => FfError::WrongPassword,
                _ => FfError::damaged("the archive is damaged"),
            })?;
            if n == 0 {
                return Ok(mine);
            }
            mine += n as u64;
            self.total += n as u64;
            if mine > self.o.max_entry_bytes || self.total > self.o.max_total_bytes {
                return Err(FfError::invalid("the archive expands beyond the allowed size"));
            }
            if self.archive_len > 0
                && self.total / self.archive_len.max(1) > self.o.max_expansion_ratio
                && self.total > (64 << 20)
            {
                return Err(FfError::invalid(
                    "the archive expands suspiciously; it looks like a decompression bomb",
                ));
            }
            if self.total.is_multiple_of(64 << 20) || mine == n as u64 {
                if let Some(free) = crate::disk::free(self.dest) {
                    if free < self.total + (16 << 20) {
                        return Err(FfError::LowSpace {
                            needed_mib: self.total >> 20,
                            free_mib: free >> 20,
                            scratch: false,
                        });
                    }
                }
            }
            to.write_all(&buf[..n])?;
        }
    }
}

fn wanted(sel: &Option<Vec<String>>, name: &str) -> bool {
    sel.as_ref().is_none_or(|s| {
        let n = name.replace('\\', "/");
        s.iter().any(|p| {
            let p = p.trim_end_matches('/');
            n == p || n.starts_with(&format!("{p}/"))
        })
    })
}

pub fn extract_archive(
    archive_path: &Path,
    dest_dir: &Path,
    password: Option<&str>,
    options: &ExtractOptions,
) -> Result<ExtractReport> {
    let format = detect_format(archive_path)?;
    if format == ArchiveFormat::SevenZ {
        return Err(FfError::unsupported("7z archives (no 7z engine is bundled)"));
    }
    fs::create_dir_all(dest_dir)?;
    let dest = fs::canonicalize(dest_dir)?;
    let stage = dest.join(format!(".quirehut-extract-{}", crate::names::unique_token()));
    fs::create_dir(&stage)?;
    let archive_len = fs::metadata(archive_path)?.len();
    let mut budget = Budget {
        o: options,
        total: 0,
        entries: 0,
        archive_len,
        dest: &dest,
    };
    let result = stage_entries(format, archive_path, &stage, password, options, &mut budget);
    let report = match result {
        Ok(r) => r,
        Err(e) => {
            let _ = fs::remove_dir_all(&stage);
            return Err(e);
        }
    };
    // Every entry passed. Names already taken are refused instead of replaced, also when the
    // destination file system would treat two names as the same.
    let entry_exists = |path: &Path| -> std::io::Result<bool> {
        match fs::symlink_metadata(path) {
            Ok(_) => Ok(true),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(false),
            Err(e) => Err(e),
        }
    };
    let moved = (|| -> Result<()> {
        let existing: HashSet<String> = fs::read_dir(&dest)?
            .map(|e| e.map(|e| fold::component_key(&e.file_name())))
            .collect::<std::io::Result<_>>()?;
        let mut tops = vec![];
        for e in fs::read_dir(&stage)? {
            let e = e?;
            let name = e.file_name();
            if existing.contains(&fold::component_key(&name)) || entry_exists(&dest.join(&name))? {
                return Err(FfError::DestinationExists);
            }
            tops.push(name);
        }
        let mut done: Vec<PathBuf> = vec![];
        for n in tops {
            let target = dest.join(&n);
            if entry_exists(&target)? {
                for d in done {
                    let _ = fs::remove_dir_all(&d).or_else(|_| fs::remove_file(&d));
                }
                return Err(FfError::DestinationExists);
            }
            if let Err(e) = fs::rename(stage.join(&n), &target) {
                for d in done {
                    let _ = fs::remove_dir_all(&d).or_else(|_| fs::remove_file(&d));
                }
                return Err(e.into());
            }
            done.push(target);
        }
        Ok(())
    })();
    let _ = fs::remove_dir_all(&stage);
    moved?;
    Ok(report)
}

fn stage_entries(
    format: ArchiveFormat,
    path: &Path,
    stage: &Path,
    password: Option<&str>,
    o: &ExtractOptions,
    b: &mut Budget,
) -> Result<ExtractReport> {
    let (mut files, mut dirs) = (0usize, 0usize);
    let mut seen: HashSet<String> = HashSet::new();
    let mut warnings = vec![];
    let mut place = |name: &str, dir: bool, b: &mut Budget| -> Result<Option<PathBuf>> {
        b.entry()?;
        let rel = safe_relative(name)?;
        let rel_text = rel
            .components()
            .map(|c| c.as_os_str().to_string_lossy())
            .collect::<Vec<_>>()
            .join("/");
        if !seen.insert(fold::rel_key(&rel_text)) && !dir {
            return Err(FfError::invalid("the archive holds two entries with the same name"));
        }
        if !wanted(&o.selected, name) {
            return Ok(None);
        }
        let to = stage.join(&rel);
        if dir {
            fs::create_dir_all(&to)?;
        } else if let Some(p) = to.parent() {
            fs::create_dir_all(p)?;
        }
        Ok(Some(to))
    };
    match format {
        ArchiveFormat::Zip => {
            let mut z =
                zip::ZipArchive::new(fs::File::open(path)?).map_err(|_| FfError::damaged("the archive is damaged"))?;
            for i in 0..z.len() {
                let (name, is_dir, link, enc) = {
                    let f = z
                        .by_index_raw(i)
                        .map_err(|_| FfError::damaged("the archive is damaged"))?;
                    (
                        f.name()
                            .map_err(|_| FfError::damaged("an entry name is not valid"))?
                            .into_owned(),
                        f.is_dir(),
                        f.unix_mode().is_some_and(|m| m & 0o170000 == 0o120000),
                        f.encrypted(),
                    )
                };
                if link {
                    return Err(FfError::invalid("the archive holds a link, which is never extracted"));
                }
                let Some(to) = place(&name, is_dir, b)? else { continue };
                if is_dir {
                    dirs += 1;
                    continue;
                }
                let mut f = match (enc, password) {
                    (true, None) => return Err(FfError::PasswordRequired),
                    (true, Some(p)) => z.by_index_decrypt(i, p.as_bytes()).map_err(wrong_password)?,
                    (false, _) => z.by_index(i).map_err(|_| FfError::damaged("the archive is damaged"))?,
                };
                let mut out = fs::File::create(&to)?;
                b.copy(&mut f, &mut out)?;
                files += 1;
            }
        }
        ArchiveFormat::Tar | ArchiveFormat::TarGz => {
            let f = fs::File::open(path)?;
            let r: Box<dyn Read> = if format == ArchiveFormat::TarGz {
                Box::new(flate2::read::GzDecoder::new(f))
            } else {
                Box::new(f)
            };
            let mut t = tar::Archive::new(r);
            for e in t.entries().map_err(|_| FfError::damaged("the archive is damaged"))? {
                let mut e = e.map_err(|_| FfError::damaged("the archive is damaged"))?;
                let kind = e.header().entry_type();
                if kind.is_symlink() || kind.is_hard_link() {
                    return Err(FfError::invalid("the archive holds a link, which is never extracted"));
                }
                if !(kind.is_file() || kind.is_dir()) {
                    warnings.push(Warning::new("entry-skipped", "a special entry was not extracted"));
                    continue;
                }
                let name = e
                    .path()
                    .map_err(|_| FfError::damaged("an entry name is not valid"))?
                    .to_string_lossy()
                    .into_owned();
                let Some(to) = place(&name, kind.is_dir(), b)? else {
                    continue;
                };
                if kind.is_dir() {
                    dirs += 1;
                    continue;
                }
                let mut out = fs::File::create(&to)?;
                b.copy(&mut e, &mut out)?;
                files += 1;
            }
        }
        ArchiveFormat::GzipSingleStream => {
            let stem = path
                .file_stem()
                .map_or_else(|| "file".into(), |s| s.to_string_lossy().into_owned());
            if let Some(to) = place(&stem, false, b)? {
                let mut d = flate2::read::GzDecoder::new(fs::File::open(path)?);
                let mut out = fs::File::create(&to)?;
                b.copy(&mut d, &mut out)?;
                files += 1;
            }
        }
        ArchiveFormat::SevenZ => return Err(FfError::unsupported("7z archives")),
    }
    Ok(ExtractReport {
        format,
        extracted_files: files,
        extracted_dirs: dirs,
        bytes_written: b.total,
        warnings,
    })
}

fn collect(base: &Path, p: &Path, out: &mut Vec<(PathBuf, String, bool)>, empty_dirs: bool) -> Result<()> {
    let m = fs::symlink_metadata(p)?;
    if m.file_type().is_symlink() {
        return Ok(());
    }
    let rel = p
        .strip_prefix(base)
        .map_err(|_| FfError::invalid("a source lies outside the base folder"))?;
    let name = rel
        .components()
        .map(|c| c.as_os_str().to_string_lossy())
        .collect::<Vec<_>>()
        .join("/");
    if m.is_dir() {
        let kids: Vec<_> = fs::read_dir(p)?.collect::<std::io::Result<_>>()?;
        if kids.is_empty() && empty_dirs && !name.is_empty() {
            out.push((p.to_path_buf(), name, true));
        }
        for k in kids {
            collect(base, &k.path(), out, empty_dirs)?;
        }
    } else if m.is_file() {
        out.push((p.to_path_buf(), name, false));
    }
    Ok(())
}

/// Writes a ZIP, TAR or TAR.GZ. The file appears only when complete.
pub fn create_archive(sources: &[PathBuf], base_dir: &Path, out_path: &Path, options: &CreateOptions) -> Result<usize> {
    if out_path.is_dir() {
        return Err(FfError::invalid(
            "give the name of the archive file, such as files.zip; what was given is a folder",
        ));
    }
    let mut items = vec![];
    for s in sources {
        collect(base_dir, s, &mut items, options.include_empty_dirs)?;
    }
    items.sort_by(|a, b| a.1.cmp(&b.1));
    let out_identity = std::fs::symlink_metadata(out_path)
        .ok()
        .filter(|m| m.is_file())
        .and_then(|_| crate::publish::Identity::of(out_path).ok());
    if let Some(out_id) = &out_identity {
        for (source, _, _) in &items {
            if source == out_path
                || crate::publish::Identity::of(source)
                    .ok()
                    .is_some_and(|id| id.same_file(out_id))
            {
                return Err(FfError::invalid(
                    "choose another archive name so the source files are kept",
                ));
            }
        }
    }
    if out_identity.is_some() && options.conflict == Conflict::Ask {
        return Err(FfError::DestinationExists);
    }
    if out_identity.is_some() && options.conflict == Conflict::Skip {
        return Ok(0);
    }
    let dir = out_path
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or(Path::new("."));
    fs::create_dir_all(dir)?;
    let out_name = out_path
        .file_name()
        .and_then(|n| n.to_str())
        .ok_or_else(|| FfError::invalid("name a file for the archive"))?;
    let part = dir.join(format!(".quirehut-archive-{}.tmp", crate::names::unique_token()));
    let r = (|| -> Result<()> {
        let f = fs::File::create(&part)?;
        match options.format {
            ArchiveFormat::Zip => {
                let mut z = zip::ZipWriter::new(f);
                for (p, name, is_dir) in &items {
                    let mut o =
                        zip::write::SimpleFileOptions::default().compression_method(zip::CompressionMethod::Deflated);
                    if let Some(pw) = &options.password {
                        o = o.with_aes_encryption(zip::AesMode::Aes256, pw);
                    }
                    if *is_dir {
                        z.add_directory(format!("{name}/"), o)
                            .map_err(|_| FfError::damaged("archive"))?;
                    } else {
                        z.start_file(name.as_str(), o)
                            .map_err(|_| FfError::damaged("archive"))?;
                        std::io::copy(&mut fs::File::open(p)?, &mut z)?;
                    }
                }
                z.finish().map_err(|_| FfError::damaged("archive"))?;
            }
            ArchiveFormat::Tar | ArchiveFormat::TarGz => {
                if options.password.is_some() {
                    return Err(FfError::invalid("TAR cannot be encrypted; use ZIP"));
                }
                let w: Box<dyn Write> = if options.format == ArchiveFormat::TarGz {
                    Box::new(flate2::write::GzEncoder::new(f, flate2::Compression::default()))
                } else {
                    Box::new(f)
                };
                let mut t = tar::Builder::new(w);
                for (p, name, is_dir) in &items {
                    if *is_dir {
                        t.append_dir(name, p)?;
                    } else {
                        t.append_path_with_name(p, name)?;
                    }
                }
                t.into_inner()?.flush()?;
            }
            _ => return Err(FfError::unsupported("creating this archive format")),
        }
        Ok(())
    })();
    match r {
        Ok(()) => {
            let outcome = place(&part, dir, out_name, options.conflict).inspect_err(|_| {
                let _ = fs::remove_file(&part);
            })?;
            match outcome {
                Outcome::Saved(_) => Ok(items.len()),
                Outcome::Skipped => {
                    let _ = fs::remove_file(&part);
                    if options.conflict == Conflict::Skip {
                        Ok(0)
                    } else {
                        Err(FfError::DestinationExists)
                    }
                }
            }
        }
        Err(e) => {
            let _ = fs::remove_file(&part);
            Err(e)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tree(root: &Path) {
        fs::create_dir_all(root.join("ডাটা/café")).unwrap();
        fs::write(root.join("ডাটা/café/日本語.txt"), b"unicode").unwrap();
        fs::write(root.join("top.txt"), b"top").unwrap();
        fs::create_dir_all(root.join("empty")).unwrap();
    }

    #[test]
    fn f04_round_trip_nested_unicode_and_empty_dirs_for_zip_tar_and_targz() {
        for (fmt, ext) in [
            (ArchiveFormat::Zip, "zip"),
            (ArchiveFormat::Tar, "tar"),
            (ArchiveFormat::TarGz, "tar.gz"),
        ] {
            let t = tempfile::tempdir().unwrap();
            let src = t.path().join("src");
            tree(&src);
            let out = t.path().join(format!("a.{ext}"));
            create_archive(
                std::slice::from_ref(&src),
                t.path(),
                &out,
                &CreateOptions {
                    format: fmt,
                    password: None,
                    include_empty_dirs: true,
                    conflict: Conflict::Ask,
                },
            )
            .unwrap();
            let l = list_archive(&out, None).unwrap();
            assert_eq!((l.format, l.single_stream), (fmt, false));
            assert!(l.entries.iter().any(|e| e.path.contains("日本語.txt")));
            let dest = t.path().join("out");
            let r = extract_archive(&out, &dest, None, &ExtractOptions::default()).unwrap();
            assert_eq!(r.extracted_files, 2);
            assert_eq!(fs::read(dest.join("src/ডাটা/café/日本語.txt")).unwrap(), b"unicode");
            assert!(dest.join("src/empty").is_dir(), "{ext} keeps empty folders");
            // Selective extraction takes only what was chosen.
            let only = t.path().join("only");
            extract_archive(
                &out,
                &only,
                None,
                &ExtractOptions {
                    selected: Some(vec!["src/top.txt".into()]),
                    ..Default::default()
                },
            )
            .unwrap();
            assert!(only.join("src/top.txt").is_file() && !only.join("src/ডাটা").exists());
        }
    }

    #[test]
    fn single_stream_gzip_is_not_an_archive_and_sevenz_is_named_unsupported() {
        let t = tempfile::tempdir().unwrap();
        let gz = t.path().join("note.txt.gz");
        let mut e = flate2::write::GzEncoder::new(fs::File::create(&gz).unwrap(), flate2::Compression::default());
        e.write_all(b"hello").unwrap();
        e.finish().unwrap();
        let l = list_archive(&gz, None).unwrap();
        assert!(l.single_stream && l.entries.len() == 1 && l.entries[0].path == "note.txt");
        let dest = t.path().join("d");
        extract_archive(&gz, &dest, None, &ExtractOptions::default()).unwrap();
        assert_eq!(fs::read(dest.join("note.txt")).unwrap(), b"hello");
        assert!(format_support()
            .iter()
            .any(|c| c.format == ArchiveFormat::SevenZ && !c.extract));
    }

    #[test]
    fn f05_encrypted_zip_rejects_wrong_password_and_never_keeps_partial_output() {
        let t = tempfile::tempdir().unwrap();
        let src = t.path().join("src");
        tree(&src);
        let out = t.path().join("s.zip");
        create_archive(
            &[src],
            t.path(),
            &out,
            &CreateOptions {
                format: ArchiveFormat::Zip,
                password: Some("right".into()),
                include_empty_dirs: false,
                conflict: Conflict::Ask,
            },
        )
        .unwrap();
        let dest = t.path().join("o");
        assert_eq!(
            extract_archive(&out, &dest, None, &ExtractOptions::default()).unwrap_err(),
            FfError::PasswordRequired
        );
        assert_eq!(
            extract_archive(&out, &dest, Some("wrong"), &ExtractOptions::default()).unwrap_err(),
            FfError::WrongPassword
        );
        assert!(fs::read_dir(&dest).unwrap().next().is_none(), "nothing left behind");
        extract_archive(&out, &dest, Some("right"), &ExtractOptions::default()).unwrap();
        assert!(dest.join("src/top.txt").is_file());
    }

    #[test]
    fn f05_blocks_traversal_duplicates_links_and_bombs_leaving_the_destination_clean() {
        let t = tempfile::tempdir().unwrap();
        let build = |name: &str, entries: &[(&str, Vec<u8>)]| {
            let p = t.path().join(name);
            let mut z = zip::ZipWriter::new(fs::File::create(&p).unwrap());
            for (n, b) in entries {
                z.start_file(*n, zip::write::SimpleFileOptions::default()).unwrap();
                z.write_all(b).unwrap();
            }
            z.finish().unwrap();
            p
        };
        let cases = [
            build(
                "slip.zip",
                &[("ok.txt", b"x".to_vec()), ("../escape.txt", b"x".to_vec())],
            ),
            build("abs.zip", &[("/etc/evil.txt", b"x".to_vec())]),
            build("dup.zip", &[("Foo.txt", b"a".to_vec()), ("foo.txt", b"b".to_vec())]),
        ];
        for z in cases {
            let dest = t.path().join("dest");
            assert!(
                extract_archive(&z, &dest, None, &ExtractOptions::default()).is_err(),
                "{z:?}"
            );
            assert!(fs::read_dir(&dest).unwrap().next().is_none(), "{z:?} left output");
            assert!(!t.path().join("escape.txt").exists());
        }
        let bomb = build("bomb.zip", &[("zeros.bin", vec![0u8; 4 << 20])]);
        let dest = t.path().join("bomb-out");
        let tight = ExtractOptions {
            max_total_bytes: 1 << 20,
            ..Default::default()
        };
        assert!(extract_archive(&bomb, &dest, None, &tight).is_err());
        assert!(fs::read_dir(&dest).unwrap().next().is_none());
    }

    #[test]
    fn existing_archives_need_explicit_replacement_and_cannot_replace_a_source() {
        let t = tempfile::tempdir().unwrap();
        let src = t.path().join("doc.txt");
        fs::write(&src, b"original document").unwrap();
        let out = t.path().join("pack.zip");
        let options = |conflict| CreateOptions {
            format: ArchiveFormat::Zip,
            password: None,
            include_empty_dirs: false,
            conflict,
        };
        create_archive(std::slice::from_ref(&src), t.path(), &out, &options(Conflict::Ask)).unwrap();
        let first = fs::read(&out).unwrap();
        fs::write(&src, b"changed document").unwrap();
        assert_eq!(
            create_archive(std::slice::from_ref(&src), t.path(), &out, &options(Conflict::Ask)),
            Err(FfError::DestinationExists)
        );
        assert_eq!(fs::read(&out).unwrap(), first);
        create_archive(std::slice::from_ref(&src), t.path(), &out, &options(Conflict::Replace)).unwrap();

        let before = fs::read(&src).unwrap();
        assert!(create_archive(std::slice::from_ref(&src), t.path(), &src, &options(Conflict::Replace)).is_err());
        assert_eq!(fs::read(&src).unwrap(), before);
    }

    #[test]
    fn extraction_refuses_names_that_fold_together_or_already_exist() {
        let t = tempfile::tempdir().unwrap();
        let build = |name: &str, entries: &[(&str, &[u8])]| {
            let p = t.path().join(name);
            let mut z = zip::ZipWriter::new(fs::File::create(&p).unwrap());
            for (n, b) in entries {
                z.start_file(*n, zip::write::SimpleFileOptions::default()).unwrap();
                z.write_all(b).unwrap();
            }
            z.finish().unwrap();
            p
        };
        let unicode = build("unicode.zip", &[("caf\u{e9}.txt", b"one"), ("cafe\u{301}.txt", b"two")]);
        let dest = t.path().join("unicode-out");
        assert!(extract_archive(&unicode, &dest, None, &ExtractOptions::default()).is_err());
        assert!(fs::read_dir(&dest).unwrap().next().is_none());

        let case = build("case.zip", &[("notes.txt", b"incoming")]);
        let existing = t.path().join("existing");
        fs::create_dir(&existing).unwrap();
        fs::write(existing.join("Notes.txt"), b"keep me").unwrap();
        assert_eq!(
            extract_archive(&case, &existing, None, &ExtractOptions::default()).unwrap_err(),
            FfError::DestinationExists
        );
        assert_eq!(fs::read(existing.join("Notes.txt")).unwrap(), b"keep me");
        assert_eq!(fs::read_dir(&existing).unwrap().count(), 1);

        let eszett = build("eszett.zip", &[("ß.txt", b"incoming")]);
        let apfs_like = t.path().join("apfs-like");
        fs::create_dir(&apfs_like).unwrap();
        fs::write(apfs_like.join("ss.txt"), b"keep original").unwrap();
        assert_eq!(
            extract_archive(&eszett, &apfs_like, None, &ExtractOptions::default()).unwrap_err(),
            FfError::DestinationExists
        );
        assert_eq!(fs::read(apfs_like.join("ss.txt")).unwrap(), b"keep original");
        assert_eq!(fs::read_dir(&apfs_like).unwrap().count(), 1);
    }

    #[test]
    fn creating_archive_with_skip_returns_zero_and_keeps_existing_file() {
        let t = tempfile::tempdir().unwrap();
        let src = t.path().join("doc.txt");
        fs::write(&src, b"original").unwrap();
        let out = t.path().join("pack.zip");
        let opts = |conflict| CreateOptions {
            format: ArchiveFormat::Zip,
            password: None,
            include_empty_dirs: false,
            conflict,
        };
        assert_eq!(
            create_archive(std::slice::from_ref(&src), t.path(), &out, &opts(Conflict::Ask)).unwrap(),
            1
        );
        let original = fs::read(&out).unwrap();
        fs::write(&src, b"changed").unwrap();
        assert_eq!(
            create_archive(std::slice::from_ref(&src), t.path(), &out, &opts(Conflict::Skip)).unwrap(),
            0
        );
        assert_eq!(fs::read(&out).unwrap(), original);
    }
}
