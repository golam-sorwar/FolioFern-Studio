//! Optional local models on this computer: finding, adding, checking and removing them.
//!
//! Each file is kept under its digest, so a vocabulary that two directions share is stored once, and a name
//! never says more than the content. Only the files of the catalogue are accepted.
use crate::{
    engines,
    models::{aside, collect, copy},
};
use ff_core::{
    components::{catalogue, find},
    AddedModel, Component, ComponentFile, ComponentKind, Components, FfError, InstalledComponent, Result,
};
use std::{
    fs,
    path::{Path, PathBuf},
};

/// Lets a component do a small piece of work with its files.
pub type Try<'a> = &'a dyn Fn(&Component, &[PathBuf]) -> Result<()>;

/// The application's own folder, given by the process that started this one.
pub fn root() -> Option<PathBuf> {
    std::env::var_os("FF_COMPONENTS")
        .filter(|v| !v.is_empty())
        .map(PathBuf::from)
}
fn kept(root: &Path, f: &ComponentFile) -> Option<PathBuf> {
    let p = root.join(&f.sha256);
    fs::metadata(&p)
        .is_ok_and(|m| m.is_file() && m.len() == f.bytes)
        .then_some(p)
}
/// The files of a component, and whether they were added here.
fn found(root: Option<&Path>, c: &Component) -> (Vec<PathBuf>, bool) {
    let own: Vec<_> = c.files.iter().filter_map(|f| kept(root?, f)).collect();
    if own.len() == c.files.len() {
        return (own, true);
    }
    let shipped: Vec<_> = c.files.iter().filter_map(|f| engines::model(&f.name)).collect();
    if c.kind != ComponentKind::Translate && shipped.len() == c.files.len() {
        return (shipped, false);
    }
    (vec![], true)
}
pub fn installed(root: Option<&Path>) -> Vec<InstalledComponent> {
    catalogue()
        .iter()
        .filter_map(|c| {
            let (files, ours) = found(root, c);
            // Without its model, a vocabulary may simply belong to the opposite direction.
            let half = files.is_empty() && kept(root?, &c.files[0]).is_some();
            (half || !files.is_empty()).then(|| InstalledComponent {
                id: c.id.clone(),
                ours,
                problem: if half { "incomplete".into() } else { String::new() },
            })
        })
        .collect()
}
pub fn components(root: Option<&Path>) -> Components {
    Components {
        known: catalogue().to_vec(),
        installed: installed(root),
    }
}
/// Identifiers that can be used now.
pub fn ready(root: Option<&Path>) -> Vec<String> {
    let all = installed(root).into_iter();
    all.filter(|i| i.problem.is_empty()).map(|i| i.id).collect()
}
/// The files of a component in the order of the catalogue. A missing one is named.
pub fn files(root: Option<&Path>, id: &str) -> Result<Vec<PathBuf>> {
    let c = find(id).ok_or_else(|| FfError::invalid("that component is not known"))?;
    let f = found(root, c).0;
    if f.is_empty() {
        return Err(FfError::PackMissing {
            pack: match c.kind {
                ComponentKind::Translate => format!("translate-{id}"),
                _ => id.into(),
            },
        });
    }
    Ok(f)
}

/// Adds known files to the application's folder. Each is copied aside and compared with its digest first,
/// and a component that cannot do its work here is not kept.
pub fn add(root: &Path, paths: &[PathBuf], attempt: Try) -> Result<Vec<AddedModel>> {
    let known = |n: u64| catalogue().iter().any(|c| c.files.iter().any(|f| f.bytes == n));
    let size = |p: &Path| fs::metadata(p).map_or(0, |m| m.len());
    // Files chosen by name always get an answer; in a folder, everything that cannot belong here is passed over.
    let files = collect(paths, &|p| {
        paths.iter().any(|c| c == p)
            || known(size(p))
            || p.extension()
                .is_some_and(|e| ["bin", "spm", "onnx"].iter().any(|k| e.eq_ignore_ascii_case(k)))
    });
    if files.is_empty() {
        return Err(FfError::invalid("there are no model files here"));
    }
    let before = ready(Some(root));
    let t = aside(root)?;
    let mut done: Vec<AddedModel> = vec![];
    for (i, p) in files.iter().enumerate() {
        let mut a = AddedModel {
            file: p.file_name().unwrap_or_default().to_string_lossy().into_owned(),
            id: None,
            tier: None,
            published: false,
            replaced: false,
            error: None,
        };
        let to = t.path().join(i.to_string());
        let r = (|| {
            if !known(size(p)) {
                return Err(FfError::invalid("this is not one of the known models"));
            }
            let mut o = fs::File::create(&to)?;
            let (_, sum) = copy(p, &mut o)?;
            o.sync_all()?;
            let here = |c: &Component| c.files.iter().any(|f| f.sha256 == sum);
            // A file beside others of its component is shown under that component.
            let near = p
                .parent()
                .and_then(Path::file_name)
                .and_then(|n| find(&n.to_string_lossy()));
            let Some(c) = near
                .filter(|c| here(c))
                .or_else(|| catalogue().iter().find(|c| here(c)))
            else {
                return Err(FfError::damaged(
                    "the copy differs from the published file; copy it again",
                ));
            };
            a.id = Some(c.id.clone());
            a.published = true;
            a.replaced = root.join(&sum).exists();
            fs::rename(&to, root.join(&sum))?;
            Ok(())
        })();
        a.error = r.err();
        let _ = fs::remove_file(&to);
        done.push(a);
    }
    for id in ready(Some(root)).iter().filter(|i| !before.contains(i)) {
        let c = find(id).ok_or(FfError::WorkerCrashed)?;
        if let Err(e) = attempt(c, &files_of(root, c)) {
            remove(root, id)?;
            done.iter_mut()
                .filter(|a| a.id.as_ref() == Some(id))
                .for_each(|a| a.error = Some(e.clone()));
        }
    }
    Ok(done)
}
fn files_of(root: &Path, c: &Component) -> Vec<PathBuf> {
    found(Some(root), c).0
}

/// Deletes a component that was added here, except files that another one still needs.
pub fn remove(root: &Path, id: &str) -> Result<()> {
    let c = find(id).ok_or_else(|| FfError::invalid("that component is not known"))?;
    if kept(root, &c.files[0]).is_none() {
        return Err(FfError::invalid(
            "only components added in this application can be removed",
        ));
    }
    let needed = |f: &ComponentFile| {
        catalogue()
            .iter()
            .any(|o| o.id != c.id && kept(root, &o.files[0]).is_some() && o.files.iter().any(|x| x.sha256 == f.sha256))
    };
    for f in c.files.iter().filter(|f| !needed(f)) {
        match fs::remove_file(root.join(&f.sha256)) {
            Err(e) if e.kind() != std::io::ErrorKind::NotFound => return Err(e.into()),
            _ => {}
        }
    }
    Ok(())
}

/// Compares every component with its published digests and lets it work once.
pub fn check(root: Option<&Path>, attempt: Try) -> Components {
    let mut all = components(root);
    for i in all.installed.iter_mut().filter(|i| i.problem.is_empty()) {
        let Some(c) = find(&i.id) else { continue };
        let files = found(root, c).0;
        let same = files
            .iter()
            .zip(&c.files)
            .all(|(p, f)| copy(p, &mut std::io::sink()).is_ok_and(|(_, sum)| sum == f.sha256));
        if !same {
            i.problem = "changed".into();
        } else if attempt(c, &files).is_err() {
            i.problem = "unusable".into();
        }
    }
    all
}
