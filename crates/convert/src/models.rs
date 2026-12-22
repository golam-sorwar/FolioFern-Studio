//! Recognition models on this computer: finding, checking, adding and removing them.
//!
//! Models a person adds live in the application's own folder, one folder for each kind of file.
//! What the system installed is used where it is and never changed.
use crate::engines;
use ff_core::{
    languages::{self, find, valid_id},
    AddedModel, FfError, InstalledModel, Languages, OcrProfile, Result, Tier,
};
use sha2::{Digest, Sha256};
use std::{
    fs,
    io::{Read, Write},
    path::{Path, PathBuf},
    time::Duration,
};

const EXT: &str = "traineddata";
/// Far above any published file; protects the disk from a wrong choice.
const BIGGEST: u64 = 1 << 30;
/// Files looked at when a folder is added.
const MOST: usize = 2000;

#[derive(Debug, Clone)]
pub struct Found {
    pub model: InstalledModel,
    pub path: PathBuf,
}

/// The application's own folder, given by the process that started this one.
pub fn root() -> Option<PathBuf> {
    std::env::var_os("FF_LANGUAGES")
        .filter(|v| !v.is_empty())
        .map(PathBuf::from)
}

struct Facts {
    version: String,
    neural: bool,
    older: bool,
}
/// Reads the table at the start of a model without trusting it.
fn facts(path: &Path) -> Result<Facts> {
    let bad = || FfError::damaged("this is not a recognition model");
    let mut f = fs::File::open(path)?;
    let size = f.metadata()?.len();
    let mut n = [0; 4];
    f.read_exact(&mut n).map_err(|_| bad())?;
    let (little, big) = (u32::from_le_bytes(n), u32::from_be_bytes(n));
    let (count, swap) = if (1..=64).contains(&little) {
        (little, false)
    } else {
        (big, true)
    };
    if !(1..=64).contains(&count) {
        return Err(bad());
    }
    let mut t = vec![0; count as usize * 8];
    f.read_exact(&mut t).map_err(|_| bad())?;
    let at: Vec<i64> = t
        .chunks_exact(8)
        .map(|c| {
            let b: [u8; 8] = c.try_into().unwrap_or_default();
            if swap {
                i64::from_be_bytes(b)
            } else {
                i64::from_le_bytes(b)
            }
        })
        .collect();
    let first = 4 + t.len() as i64;
    let mut used: Vec<i64> = at.iter().copied().filter(|o| *o >= 0).collect();
    if used.is_empty() || !used.is_sorted() || used[0] < first || used[used.len() - 1] as u64 > size {
        return Err(bad());
    }
    used.push(size as i64);
    let part = |i: usize| -> Option<(i64, i64)> {
        let s = *at.get(i).filter(|o| **o >= 0)?;
        Some((s, used.iter().copied().find(|o| *o > s).unwrap_or(s)))
    };
    let has = |i: usize| part(i).is_some_and(|p| p.1 > p.0);
    let version = match part(23) {
        Some((s, e)) if e - s < 4096 => {
            use std::io::{Seek, SeekFrom};
            let mut b = vec![0; (e - s) as usize];
            f.seek(SeekFrom::Start(s as u64))?;
            f.read_exact(&mut b).map_err(|_| bad())?;
            let v = String::from_utf8_lossy(&b).into_owned();
            v.split(':').next().unwrap_or("").trim().chars().take(40).collect()
        }
        _ => String::new(),
    };
    let (neural, older) = (has(17), has(3) && has(4) && has(5));
    if !neural && !older {
        return Err(bad());
    }
    Ok(Facts { version, neural, older })
}

fn describe(id: String, path: PathBuf, tier: Option<Tier>, ours: bool) -> Option<Found> {
    let bytes = fs::metadata(&path).ok().filter(|m| m.is_file())?.len();
    let tier = tier.unwrap_or_else(|| {
        find(&id)
            .and_then(|m| m.files.iter().find(|f| f.bytes == bytes))
            .map_or(Tier::Own, |f| f.tier)
    });
    let (f, problem) = match facts(&path) {
        Ok(f) => (f, String::new()),
        Err(_) => (
            Facts {
                version: String::new(),
                neural: false,
                older: false,
            },
            "damaged".to_owned(),
        ),
    };
    Some(Found {
        model: InstalledModel {
            id,
            tier,
            ours,
            bytes,
            version: f.version,
            neural: f.neural,
            older: f.older,
            problem,
        },
        path,
    })
}
/// Models directly in a folder and in its folder of writing systems.
fn listed(dir: &Path) -> Vec<(String, PathBuf)> {
    let mut v = vec![];
    for (d, prefix) in [(dir.to_path_buf(), ""), (dir.join("script"), "script/")] {
        for e in fs::read_dir(d).into_iter().flatten().flatten() {
            let p = e.path();
            if p.extension().is_none_or(|x| x != EXT) {
                continue;
            }
            let id = format!("{prefix}{}", p.file_stem().unwrap_or_default().to_string_lossy());
            if valid_id(&id) {
                v.push((id, p));
            }
        }
    }
    v.sort();
    v
}

/// Every model on this computer, those added here first.
pub fn installed(root: Option<&Path>) -> Vec<Found> {
    let own = Tier::ALL.into_iter().flat_map(|t| {
        root.map(|r| listed(&r.join(t.folder())))
            .unwrap_or_default()
            .into_iter()
            .filter_map(move |(id, p)| describe(id, p, Some(t), true))
    });
    let mut system: Vec<_> = engines::tessdata().iter().flat_map(|d| listed(d)).collect();
    // The installer's own files come first; a stable order keeps them there.
    system.sort_by(|a, b| a.0.cmp(&b.0));
    system.dedup_by(|a, b| a.0 == b.0);
    let system = system.into_iter().filter_map(|(id, p)| describe(id, p, None, false));
    own.chain(system).collect()
}
pub fn languages(root: Option<&Path>) -> Languages {
    let installed: Vec<_> = installed(root).into_iter().map(|f| f.model).collect();
    let mut models = languages::catalogue().to_vec();
    for i in &installed {
        if !models.iter().any(|m| m.id == i.id) {
            models.push(languages::unlisted(&i.id));
        }
    }
    Languages {
        engine: engines::tesseract_version().unwrap_or_default(),
        licence: languages::LICENCE.into(),
        models,
        installed,
    }
}
/// Identifiers that can be chosen now.
pub fn ready(root: Option<&Path>) -> Vec<String> {
    let mut v: Vec<String> = vec![];
    if engines::tesseract().is_none() {
        return v;
    }
    for f in installed(root) {
        let helper = find(&f.model.id).is_some_and(|m| m.kind == ff_core::ModelKind::Helper);
        if f.model.problem.is_empty() && !helper && !v.contains(&f.model.id) {
            v.push(f.model.id);
        }
    }
    v
}

/// Models chosen for one run, in a folder that holds nothing else.
pub struct Chosen {
    pub ids: Vec<String>,
    pub dir: PathBuf,
    /// The engine that all of them support, as its command line numbers it.
    pub engine: &'static str,
}
/// Finds the files for the chosen languages. A missing one is an error, never a silent substitute.
pub fn choose(root: Option<&Path>, ids: &[String], profile: OcrProfile, scratch: &Path) -> Result<Chosen> {
    if ids.is_empty() {
        return Err(FfError::invalid("choose at least one language"));
    }
    let mut unique: Vec<String> = vec![];
    for id in ids {
        if !valid_id(id) {
            return Err(FfError::invalid("that is not a recognition language"));
        }
        if !unique.contains(id) {
            unique.push(id.clone());
        }
    }
    let have = installed(root);
    let pick = |id: &str| {
        profile.tiers().iter().find_map(|t| {
            have.iter()
                .find(|f| f.model.id == id && f.model.tier == *t && f.model.problem.is_empty())
        })
    };
    let mut files = vec![];
    for id in &unique {
        files.push(pick(id).ok_or_else(|| FfError::PackMissing {
            pack: match profile {
                OcrProfile::Any => format!("ocr-{id}"),
                p => format!("ocr-{id} ({})", p.tiers()[0].folder()),
            },
        })?);
    }
    let engine = if files.iter().all(|f| f.model.neural) {
        "1"
    } else if files.iter().all(|f| f.model.older) {
        "0"
    } else {
        return Err(FfError::invalid(
            "these languages need different recognition engines; choose them separately",
        ));
    };
    let dir = scratch.join("models");
    for f in &files {
        link(&f.path, &dir.join(format!("{}.{EXT}", f.model.id)))?;
    }
    // Some models ask for a companion in another alphabet.
    for (id, other) in [
        ("aze", "aze_cyrl"),
        ("aze_cyrl", "aze"),
        ("uzb", "uzb_cyrl"),
        ("uzb_cyrl", "uzb"),
    ] {
        if unique.iter().any(|u| u == id) && !unique.iter().any(|u| u == other) {
            if let Some(f) = pick(other) {
                link(&f.path, &dir.join(format!("{other}.{EXT}")))?;
            }
        }
    }
    Ok(Chosen {
        ids: unique,
        dir,
        engine,
    })
}
/// A model that only helps, such as the one for page direction.
pub fn helper(root: Option<&Path>, id: &str, scratch: &Path) -> Option<PathBuf> {
    let f = installed(root)
        .into_iter()
        .find(|f| f.model.id == id && f.model.problem.is_empty())?;
    let dir = scratch.join("models");
    link(&f.path, &dir.join(format!("{id}.{EXT}"))).ok()?;
    Some(dir)
}
fn link(from: &Path, to: &Path) -> Result<()> {
    if let Some(d) = to.parent() {
        fs::create_dir_all(d)?;
    }
    #[cfg(unix)]
    std::os::unix::fs::symlink(from, to)?;
    #[cfg(not(unix))]
    if fs::hard_link(from, to).is_err() {
        fs::copy(from, to)?;
    }
    Ok(())
}

/// Proves that the engine can load and run a model, on a small picture with marks like letters.
fn try_out(id: &str, path: &Path, f: &Facts) -> Result<()> {
    let Some(exe) = engines::tesseract() else {
        return Err(FfError::PackMissing { pack: "ocr".into() });
    };
    let t = tempfile::Builder::new().prefix("mo").tempdir()?;
    let dir = t.path().join("models");
    link(path, &dir.join(format!("{id}.{EXT}")))?;
    let mut p = image::GrayImage::from_pixel(420, 80, image::Luma([255]));
    for i in 0..28u32 {
        let (x, tall) = (20 + i * 14, if i % 3 == 0 { 34 } else { 24 });
        for (dx, dy) in (0..5).flat_map(|a| (0..tall).map(move |b| (a, b))) {
            if i % 6 != 5 {
                p.put_pixel(x + dx, 56 - dy, image::Luma([0]));
            }
        }
    }
    let pic = engines::page(&p, t.path())?;
    let detects = id == "osd";
    let r = engines::ask(
        &exe,
        &[
            pic.as_os_str(),
            "stdout".as_ref(),
            "--tessdata-dir".as_ref(),
            dir.as_os_str(),
            "-l".as_ref(),
            id.as_ref(),
            "--oem".as_ref(),
            (if f.neural { "1" } else { "0" }).as_ref(),
            "--psm".as_ref(),
            (if detects { "0" } else { "6" }).as_ref(),
        ],
        t.path(),
        Duration::from_secs(120),
    )?;
    // Only remarks about this model count: some ask for companions that need not be here.
    let refused = r.notes.contains(&format!("Failed loading language '{id}'")) || r.notes.contains("Couldn't load any");
    if refused || !r.ok && !(detects && r.notes.contains("Too few characters")) {
        return Err(FfError::invalid("the recognition engine cannot use this model"));
    }
    Ok(())
}

/// Copies a file while computing its size and digest.
pub(crate) fn copy(from: &Path, o: &mut dyn Write) -> Result<(u64, String)> {
    let mut i = fs::File::open(from)?;
    let (mut h, mut n, mut b) = (Sha256::new(), 0, vec![0; 1 << 20]);
    loop {
        let k = i.read(&mut b)?;
        if k == 0 {
            break;
        }
        n += k as u64;
        if n > BIGGEST {
            return Err(FfError::invalid("this file is too large for a recognition model"));
        }
        h.update(&b[..k]);
        o.write_all(&b[..k])?;
    }
    Ok((n, hex(&h.finalize())))
}
fn hex(b: &[u8]) -> String {
    b.iter().map(|x| format!("{x:02x}")).collect()
}
/// Files of the wanted kind at the given places; folders are searched a few levels deep.
pub(crate) fn collect(paths: &[PathBuf], wanted: &dyn Fn(&Path) -> bool) -> Vec<PathBuf> {
    fn go(p: &Path, deep: usize, wanted: &dyn Fn(&Path) -> bool, out: &mut Vec<PathBuf>) {
        if out.len() >= MOST {
            return;
        }
        if p.is_file() {
            if wanted(p) {
                out.push(p.to_path_buf());
            }
        } else if deep < 5 {
            let mut v: Vec<_> = fs::read_dir(p).into_iter().flatten().flatten().collect();
            v.sort_by_key(|e| e.file_name());
            for e in v {
                // Links could lead out of the folder that was chosen.
                if e.file_type().is_ok_and(|t| !t.is_symlink()) {
                    go(&e.path(), deep + 1, wanted, out);
                }
            }
        }
    }
    let mut out = vec![];
    paths.iter().for_each(|p| go(p, 0, wanted, &mut out));
    out
}
/// A folder for copies that are still being checked, inside the folder they will move to.
pub(crate) fn aside(root: &Path) -> Result<tempfile::TempDir> {
    fs::create_dir_all(root)?;
    // Left behind when an earlier attempt was interrupted.
    for e in fs::read_dir(root)?.flatten() {
        if e.file_name().to_string_lossy().starts_with(".new-") {
            let _ = fs::remove_dir_all(e.path());
        }
    }
    Ok(tempfile::Builder::new().prefix(".new-").tempdir_in(root)?)
}

/// Adds models to the application's folder. Each file is copied aside, checked and tried first;
/// an earlier copy is replaced only by one that works.
pub fn add(root: &Path, paths: &[PathBuf], progress: &dyn Fn(usize, usize)) -> Result<Vec<AddedModel>> {
    let files = collect(paths, &|p| p.extension().is_some_and(|x| x.eq_ignore_ascii_case(EXT)));
    if files.is_empty() {
        return Err(FfError::invalid("there are no .traineddata files here"));
    }
    let t = aside(root)?;
    Ok(files
        .iter()
        .enumerate()
        .map(|(i, p)| {
            progress(i, files.len());
            let mut a = AddedModel {
                file: p.file_name().unwrap_or_default().to_string_lossy().into_owned(),
                id: None,
                tier: None,
                published: false,
                replaced: false,
                error: None,
            };
            a.error = add_one(root, p, &t.path().join(format!("{i}.{EXT}")), &mut a).err();
            a
        })
        .collect())
}
fn add_one(root: &Path, from: &Path, aside: &Path, a: &mut AddedModel) -> Result<()> {
    let r = (|| {
        let mut o = fs::File::create(aside)?;
        let (bytes, sum) = copy(from, &mut o)?;
        o.sync_all()?;
        drop(o);
        let stem = from.file_stem().unwrap_or_default().to_string_lossy().into_owned();
        let in_scripts = from
            .parent()
            .and_then(Path::file_name)
            .is_some_and(|n| n.eq_ignore_ascii_case("script"));
        let named = if in_scripts { format!("script/{stem}") } else { stem };
        // A published file is recognised by its content, whatever it is called.
        let same: Vec<_> = languages::catalogue()
            .iter()
            .flat_map(|m| m.files.iter().map(move |f| (m, f)))
            .filter(|(_, f)| f.sha256 == sum)
            .collect();
        let (id, tier) = match same.iter().find(|(m, _)| m.id == named).or(same.first()) {
            Some((m, f)) => {
                a.published = true;
                (m.id.clone(), f.tier)
            }
            None => (named, Tier::Own),
        };
        let f = facts(aside)?;
        if !a.published {
            if !valid_id(&id) {
                return Err(FfError::invalid(
                    "rename the file; use letters, digits, - and _ before .traineddata",
                ));
            }
            if find(&id).is_some_and(|m| m.files.iter().any(|f| f.bytes == bytes)) {
                return Err(FfError::damaged(
                    "the copy differs from the published file; copy it again",
                ));
            }
        }
        a.id = Some(id.clone());
        a.tier = Some(tier);
        try_out(&id, aside, &f)?;
        let to = root.join(tier.folder()).join(format!("{id}.{EXT}"));
        if let Some(d) = to.parent() {
            fs::create_dir_all(d)?;
        }
        a.replaced = to.exists();
        fs::rename(aside, &to)?;
        Ok(())
    })();
    let _ = fs::remove_file(aside);
    r
}

/// Deletes a model that was added here. Models of the system are out of reach.
pub fn remove(root: &Path, id: &str, tier: Tier) -> Result<()> {
    if !valid_id(id) {
        return Err(FfError::invalid("that is not a recognition language"));
    }
    fs::remove_file(root.join(tier.folder()).join(format!("{id}.{EXT}"))).map_err(|e| {
        if e.kind() == std::io::ErrorKind::NotFound {
            FfError::invalid("only languages added in this application can be removed")
        } else {
            e.into()
        }
    })
}

/// Compares every model with its published digest and lets the engine load it.
pub fn check(root: Option<&Path>, progress: &dyn Fn(usize, usize)) -> Vec<InstalledModel> {
    let all = installed(root);
    let n = all.len();
    all.into_iter()
        .enumerate()
        .map(|(i, mut f)| {
            progress(i, n);
            let m = &mut f.model;
            let known = find(&m.id).and_then(|c| c.files.iter().find(|x| x.tier == m.tier));
            if m.problem.is_empty()
                && known.is_some_and(|k| copy(&f.path, &mut std::io::sink()).map_or(true, |d| d.1 != k.sha256))
            {
                m.problem = "changed".into();
            }
            if m.problem.is_empty() && facts(&f.path).and_then(|x| try_out(&m.id, &f.path, &x)).is_err() {
                m.problem = "unusable".into();
            }
            f.model
        })
        .collect()
}
