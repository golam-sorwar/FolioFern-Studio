//! Safe folder comparison with loop protection, hard-link detection and content verification.
//!
//! Traversal never follows symbolic links, bounds depth and entry counts, and records
//! unreadable paths without aborting the rest of the comparison.
use ff_core::{FfError, Result};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::{
    collections::{BTreeMap, BTreeSet, HashMap, HashSet},
    fs::{self, File, OpenOptions},
    io::{self, Read},
    path::{Path, PathBuf},
    time::{SystemTime, UNIX_EPOCH},
};

const DEFAULT_MAX_DEPTH: usize = 100;
const HARD_MAX_DEPTH: usize = 256;
const DEFAULT_MAX_ENTRIES: usize = 1_000_000;
const HARD_MAX_ENTRIES: usize = 1_000_000;
const MAX_WARNINGS: usize = 1_000;
const HASH_BUF_SIZE: usize = 1 << 18;

/// Which root a path belongs to.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Side {
    Left,
    Right,
}

impl Side {
    fn label(self) -> &'static str {
        match self {
            Self::Left => "left",
            Self::Right => "right",
        }
    }
}

/// A file path relative to one of the two compared roots.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SidePath {
    pub side: Side,
    pub relative_path: String,
}

/// Controls how two folders are walked and compared.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct FolderCompareOptions {
    /// Hash equal-size files with streaming SHA-256 instead of relying on size and mtime alone.
    pub compare_content: bool,
    /// Verify same-size probable duplicates with SHA-256 before marking `content_verified`.
    pub verify_duplicates: bool,
    /// Glob (`*`, `?`) or substring patterns matched against relative paths and file names.
    pub exclude: Vec<String>,
    /// Whether entries starting with `.` are included in the comparison.
    pub include_hidden: bool,
    /// Maximum folder nesting depth to traverse (capped internally).
    pub max_depth: usize,
    /// Maximum regular files collected per side (capped internally).
    pub max_entries: usize,
}

impl Default for FolderCompareOptions {
    fn default() -> Self {
        Self {
            compare_content: false,
            verify_duplicates: false,
            exclude: Vec::new(),
            include_hidden: true,
            max_depth: DEFAULT_MAX_DEPTH,
            max_entries: DEFAULT_MAX_ENTRIES,
        }
    }
}

/// Classification of one relative path across the left and right trees.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum FolderDiffStatus {
    Identical,
    Changed,
    LeftOnly,
    RightOnly,
    ProbableDuplicate,
}

/// Comparison result for one relative path.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FolderDiffEntry {
    pub relative_path: String,
    pub status: FolderDiffStatus,
    pub left_size: Option<u64>,
    pub right_size: Option<u64>,
    pub left_modified_secs: Option<i64>,
    pub left_modified_nanos: Option<u32>,
    pub right_modified_secs: Option<i64>,
    pub right_modified_nanos: Option<u32>,
    pub left_sha256: Option<String>,
    pub right_sha256: Option<String>,
    pub content_compared: bool,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub duplicate_counterparts: Vec<String>,
}

/// Group of files sharing the same size and, when verified, the same SHA-256 digest.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DuplicateGroup {
    pub size: u64,
    pub sha256: Option<String>,
    /// True only when every file in `paths` was read and matched by SHA-256.
    pub content_verified: bool,
    /// Deletion may only be suggested after `content_verified` is true.
    pub deletion_suggested: bool,
    pub paths: Vec<SidePath>,
}

/// A file or subfolder that could not be read during comparison.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct InaccessiblePath {
    pub side: Side,
    pub relative_path: String,
    pub reason: String,
}

/// A symbolic link that was intentionally skipped during traversal.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SkippedSymlink {
    pub side: Side,
    pub relative_path: String,
    pub reason: String,
}

/// Two or more paths (or a file with `nlink > 1`) sharing one physical file.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct HardLinkGroup {
    pub file_id: (u64, u64),
    pub link_count: u64,
    pub paths: Vec<SidePath>,
}

/// High-level counts from a folder comparison.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FolderCompareSummary {
    pub identical: usize,
    pub changed: usize,
    pub left_only: usize,
    pub right_only: usize,
    pub probable_duplicate: usize,
    pub left_files: usize,
    pub right_files: usize,
    pub left_bytes: u64,
    pub right_bytes: u64,
    pub excluded_count: usize,
    pub skipped_symlinks: usize,
    pub inaccessible_count: usize,
    pub hard_link_groups: usize,
}

/// Complete report produced by [`compare_folders`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FolderCompareReport {
    pub entries: Vec<FolderDiffEntry>,
    pub probable_duplicates: Vec<DuplicateGroup>,
    pub inaccessible: Vec<InaccessiblePath>,
    pub hard_links: Vec<HardLinkGroup>,
    pub skipped_symlinks: Vec<SkippedSymlink>,
    pub warnings: Vec<String>,
    pub summary: FolderCompareSummary,
}

#[derive(Debug, Clone)]
struct ScannedFile {
    abs_path: PathBuf,
    size: u64,
    modified_secs: Option<i64>,
    modified_nanos: Option<u32>,
    file_id: Option<(u64, u64)>,
    link_count: u64,
}

struct WalkOutcome {
    files: BTreeMap<String, ScannedFile>,
    inaccessible: Vec<InaccessiblePath>,
    skipped_symlinks: Vec<SkippedSymlink>,
    warnings: Vec<String>,
    excluded_count: usize,
}

/// Compares two folder trees safely without following symbolic links or aborting on unreadable subfolders.
pub fn compare_folders(
    left_root: &Path,
    right_root: &Path,
    options: &FolderCompareOptions,
) -> Result<FolderCompareReport> {
    validate_root(left_root, Side::Left)?;
    validate_root(right_root, Side::Right)?;

    let left_walk = walk_tree(left_root, Side::Left, options)?;
    let right_walk = walk_tree(right_root, Side::Right, options)?;

    let mut inaccessible = left_walk.inaccessible;
    inaccessible.extend(right_walk.inaccessible);

    let mut skipped_symlinks = left_walk.skipped_symlinks;
    skipped_symlinks.extend(right_walk.skipped_symlinks);

    let mut warnings = left_walk.warnings;
    for w in right_walk.warnings {
        push_warning(&mut warnings, w);
    }

    let hard_links = collect_hard_links(&left_walk.files, &right_walk.files);

    let mut all_paths: BTreeSet<String> = left_walk.files.keys().cloned().collect();
    all_paths.extend(right_walk.files.keys().cloned());

    let mut ctx = CompareContext {
        hash_cache: HashMap::new(),
        inaccessible,
        warnings,
    };
    let mut entries = Vec::with_capacity(all_paths.len());

    for rel in all_paths {
        let left = left_walk.files.get(&rel);
        let right = right_walk.files.get(&rel);

        let entry = match (left, right) {
            (Some(l), Some(r)) => compare_pair(&rel, l, r, options.compare_content, &mut ctx),
            (Some(l), None) => FolderDiffEntry {
                relative_path: rel,
                status: FolderDiffStatus::LeftOnly,
                left_size: Some(l.size),
                right_size: None,
                left_modified_secs: l.modified_secs,
                left_modified_nanos: l.modified_nanos,
                right_modified_secs: None,
                right_modified_nanos: None,
                left_sha256: None,
                right_sha256: None,
                content_compared: false,
                duplicate_counterparts: Vec::new(),
            },
            (None, Some(r)) => FolderDiffEntry {
                relative_path: rel,
                status: FolderDiffStatus::RightOnly,
                left_size: None,
                right_size: Some(r.size),
                left_modified_secs: None,
                left_modified_nanos: None,
                right_modified_secs: r.modified_secs,
                right_modified_nanos: r.modified_nanos,
                left_sha256: None,
                right_sha256: None,
                content_compared: false,
                duplicate_counterparts: Vec::new(),
            },
            (None, None) => continue,
        };
        entries.push(entry);
    }

    let probable_duplicates =
        detect_duplicates(&left_walk.files, &right_walk.files, options.verify_duplicates, &mut ctx);

    let mut inaccessible = ctx.inaccessible;
    let warnings = ctx.warnings;

    annotate_probable_duplicates(&mut entries, &probable_duplicates);

    inaccessible.sort_by(|a, b| a.side.cmp(&b.side).then_with(|| a.relative_path.cmp(&b.relative_path)));
    skipped_symlinks.sort_by(|a, b| a.side.cmp(&b.side).then_with(|| a.relative_path.cmp(&b.relative_path)));

    let mut summary = FolderCompareSummary {
        left_files: left_walk.files.len(),
        right_files: right_walk.files.len(),
        left_bytes: left_walk.files.values().fold(0u64, |acc, f| acc.saturating_add(f.size)),
        right_bytes: right_walk
            .files
            .values()
            .fold(0u64, |acc, f| acc.saturating_add(f.size)),
        excluded_count: left_walk.excluded_count + right_walk.excluded_count,
        skipped_symlinks: skipped_symlinks.len(),
        inaccessible_count: inaccessible.len(),
        hard_link_groups: hard_links.len(),
        ..Default::default()
    };
    for e in &entries {
        match e.status {
            FolderDiffStatus::Identical => summary.identical += 1,
            FolderDiffStatus::Changed => summary.changed += 1,
            FolderDiffStatus::ProbableDuplicate => summary.probable_duplicate += 1,
            FolderDiffStatus::LeftOnly | FolderDiffStatus::RightOnly => {}
        }
        // A missing file stays missing even when its content matches a file on the other side.
        if e.left_size.is_some() && e.right_size.is_none() {
            summary.left_only += 1;
        }
        if e.right_size.is_some() && e.left_size.is_none() {
            summary.right_only += 1;
        }
    }

    Ok(FolderCompareReport {
        entries,
        probable_duplicates,
        inaccessible,
        hard_links,
        skipped_symlinks,
        warnings,
        summary,
    })
}

fn validate_root(root: &Path, side: Side) -> Result<()> {
    let meta = fs::metadata(root).map_err(|e| FfError::Io {
        detail: format!("{} folder cannot be opened: {}", side.label(), e.kind()),
    })?;
    if !meta.is_dir() {
        return Err(FfError::invalid(format!(
            "{} location must be an existing folder",
            side.label()
        )));
    }
    fs::read_dir(root).map_err(|e| FfError::Io {
        detail: format!("{} folder cannot be read: {}", side.label(), e.kind()),
    })?;
    Ok(())
}

fn walk_tree(root: &Path, side: Side, options: &FolderCompareOptions) -> Result<WalkOutcome> {
    let max_depth = options.max_depth.min(HARD_MAX_DEPTH);
    let max_entries = options.max_entries.clamp(1, HARD_MAX_ENTRIES);

    let mut files = BTreeMap::new();
    let mut inaccessible = Vec::new();
    let mut skipped_symlinks = Vec::new();
    let mut warnings = Vec::new();
    let mut excluded_count = 0usize;

    let mut visited_paths: HashSet<PathBuf> = HashSet::new();
    let mut visited_ids: HashSet<(u64, u64)> = HashSet::new();

    if let Ok(canon) = fs::canonicalize(root) {
        visited_paths.insert(canon);
    }
    if let Some(id) = fs::metadata(root).ok().and_then(|m| dir_id(&m)) {
        visited_ids.insert(id);
    }

    let mut stack: Vec<(PathBuf, usize)> = vec![(PathBuf::new(), 0)];

    while let Some((rel_dir, depth)) = stack.pop() {
        let abs_dir = if rel_dir.as_os_str().is_empty() {
            root.to_path_buf()
        } else {
            root.join(&rel_dir)
        };

        let read_dir = match fs::read_dir(&abs_dir) {
            Ok(rd) => rd,
            Err(e) => {
                let shown = shown_rel(&rel_dir);
                push_warning(
                    &mut warnings,
                    format!("{}: unreadable folder {} ({})", side.label(), shown, e.kind()),
                );
                inaccessible.push(InaccessiblePath {
                    side,
                    relative_path: shown,
                    reason: e.kind().to_string(),
                });
                continue;
            }
        };

        let mut dir_entries = Vec::new();
        for item in read_dir {
            match item {
                Ok(entry) => dir_entries.push(entry),
                Err(e) => {
                    let shown = shown_rel(&rel_dir);
                    inaccessible.push(InaccessiblePath {
                        side,
                        relative_path: shown,
                        reason: e.kind().to_string(),
                    });
                }
            }
        }
        dir_entries.sort_by_key(|e| e.file_name());

        for entry in dir_entries {
            let name_os = entry.file_name();
            let child_rel = rel_dir.join(&name_os);
            let rel_str = shown_rel(&child_rel);
            let Some(name) = name_os.to_str() else {
                push_warning(
                    &mut warnings,
                    format!("{}: skipped path with a name that is not valid UTF-8", side.label()),
                );
                inaccessible.push(InaccessiblePath {
                    side,
                    relative_path: rel_str,
                    reason: "name is not valid UTF-8".into(),
                });
                continue;
            };
            if !options.include_hidden && name.starts_with('.') {
                excluded_count += 1;
                continue;
            }

            if is_excluded(&rel_str, name, &options.exclude) {
                excluded_count += 1;
                continue;
            }

            let child_abs = root.join(&child_rel);
            let meta = match fs::symlink_metadata(&child_abs) {
                Ok(m) => m,
                Err(e) => {
                    push_warning(
                        &mut warnings,
                        format!("{}: unreadable path {} ({})", side.label(), rel_str, e.kind()),
                    );
                    inaccessible.push(InaccessiblePath {
                        side,
                        relative_path: rel_str,
                        reason: e.kind().to_string(),
                    });
                    continue;
                }
            };

            let ft = meta.file_type();
            if ft.is_symlink() {
                push_warning(&mut warnings, format!("{}: skipped symlink {}", side.label(), rel_str));
                skipped_symlinks.push(SkippedSymlink {
                    side,
                    relative_path: rel_str,
                    reason: "symbolic links are not followed".into(),
                });
                continue;
            }

            if ft.is_dir() {
                if depth >= max_depth {
                    push_warning(
                        &mut warnings,
                        format!("{}: folder depth limit reached at {}", side.label(), rel_str),
                    );
                    inaccessible.push(InaccessiblePath {
                        side,
                        relative_path: rel_str,
                        reason: "maximum folder depth exceeded".into(),
                    });
                    continue;
                }

                let canon = match fs::canonicalize(&child_abs) {
                    Ok(c) => c,
                    Err(e) => {
                        inaccessible.push(InaccessiblePath {
                            side,
                            relative_path: rel_str,
                            reason: e.kind().to_string(),
                        });
                        continue;
                    }
                };
                let seen_id = dir_id(&meta).is_some_and(|id| !visited_ids.insert(id));
                let seen_path = !visited_paths.insert(canon);
                if seen_id || seen_path {
                    push_warning(
                        &mut warnings,
                        format!("{}: skipped folder cycle at {}", side.label(), rel_str),
                    );
                    skipped_symlinks.push(SkippedSymlink {
                        side,
                        relative_path: rel_str,
                        reason: "folder cycle detected".into(),
                    });
                    continue;
                }

                stack.push((child_rel, depth + 1));
                continue;
            }

            if !ft.is_file() {
                push_warning(
                    &mut warnings,
                    format!("{}: skipped non-regular file {}", side.label(), rel_str),
                );
                continue;
            }

            if files.len() >= max_entries {
                return Err(FfError::invalid(format!(
                    "folder comparison supports up to {max_entries} files per folder"
                )));
            }

            let (modified_secs, modified_nanos) = system_time_parts(meta.modified().ok());
            let (file_id, link_count) = file_id_and_links(&child_abs, &meta);

            if files.contains_key(&rel_str) {
                push_warning(
                    &mut warnings,
                    format!("{}: two paths share the name {}", side.label(), rel_str),
                );
                inaccessible.push(InaccessiblePath {
                    side,
                    relative_path: rel_str,
                    reason: "more than one path has this name".into(),
                });
                continue;
            }
            files.insert(
                rel_str,
                ScannedFile {
                    abs_path: child_abs,
                    size: meta.len(),
                    modified_secs,
                    modified_nanos,
                    file_id,
                    link_count,
                },
            );
        }
    }

    Ok(WalkOutcome {
        files,
        inaccessible,
        skipped_symlinks,
        warnings,
        excluded_count,
    })
}

struct CompareContext {
    hash_cache: HashMap<SidePath, String>,
    inaccessible: Vec<InaccessiblePath>,
    warnings: Vec<String>,
}

fn compare_pair(
    rel: &str,
    left: &ScannedFile,
    right: &ScannedFile,
    compare_content: bool,
    ctx: &mut CompareContext,
) -> FolderDiffEntry {
    let mut left_sha256 = None;
    let mut right_sha256 = None;
    let mut content_compared = false;

    let status = if left.size != right.size {
        FolderDiffStatus::Changed
    } else if compare_content {
        let l_hash = cached_hash(Side::Left, rel, &left.abs_path, ctx);
        let r_hash = cached_hash(Side::Right, rel, &right.abs_path, ctx);
        match (l_hash, r_hash) {
            (Some(lh), Some(rh)) => {
                content_compared = true;
                let same = lh == rh;
                left_sha256 = Some(lh);
                right_sha256 = Some(rh);
                if same {
                    FolderDiffStatus::Identical
                } else {
                    FolderDiffStatus::Changed
                }
            }
            (lh, rh) => {
                // One side could not be read; never assume equal-size files are identical without reading both.
                left_sha256 = lh;
                right_sha256 = rh;
                FolderDiffStatus::Changed
            }
        }
    } else if left.modified_secs.is_some()
        && left.modified_secs == right.modified_secs
        && left.modified_nanos == right.modified_nanos
    {
        FolderDiffStatus::Identical
    } else {
        FolderDiffStatus::Changed
    };

    FolderDiffEntry {
        relative_path: rel.to_owned(),
        status,
        left_size: Some(left.size),
        right_size: Some(right.size),
        left_modified_secs: left.modified_secs,
        left_modified_nanos: left.modified_nanos,
        right_modified_secs: right.modified_secs,
        right_modified_nanos: right.modified_nanos,
        left_sha256,
        right_sha256,
        content_compared,
        duplicate_counterparts: Vec::new(),
    }
}

fn collect_hard_links(
    left_files: &BTreeMap<String, ScannedFile>,
    right_files: &BTreeMap<String, ScannedFile>,
) -> Vec<HardLinkGroup> {
    let mut by_id: BTreeMap<(u64, u64), (u64, Vec<SidePath>)> = BTreeMap::new();
    let mut record = |side: Side, rel: &str, file: &ScannedFile| {
        if let Some(id) = file.file_id {
            let entry = by_id.entry(id).or_insert_with(|| (file.link_count, Vec::new()));
            entry.0 = entry.0.max(file.link_count);
            entry.1.push(SidePath {
                side,
                relative_path: rel.to_owned(),
            });
        }
    };

    for (rel, file) in left_files {
        record(Side::Left, rel, file);
    }
    for (rel, file) in right_files {
        record(Side::Right, rel, file);
    }

    by_id
        .into_iter()
        .filter_map(|(file_id, (reported_links, mut paths))| {
            let link_count = reported_links.max(paths.len() as u64);
            if paths.len() > 1 || link_count > 1 {
                paths.sort();
                Some(HardLinkGroup {
                    file_id,
                    link_count,
                    paths,
                })
            } else {
                None
            }
        })
        .collect()
}

struct DupCandidate<'a> {
    side: Side,
    relative_path: &'a str,
    file: &'a ScannedFile,
}

fn detect_duplicates(
    left_files: &BTreeMap<String, ScannedFile>,
    right_files: &BTreeMap<String, ScannedFile>,
    verify_duplicates: bool,
    ctx: &mut CompareContext,
) -> Vec<DuplicateGroup> {
    let mut by_size: BTreeMap<u64, Vec<DupCandidate<'_>>> = BTreeMap::new();

    for (rel, file) in left_files {
        if file.size > 0 {
            by_size.entry(file.size).or_default().push(DupCandidate {
                side: Side::Left,
                relative_path: rel,
                file,
            });
        }
    }
    for (rel, file) in right_files {
        if file.size > 0 {
            by_size.entry(file.size).or_default().push(DupCandidate {
                side: Side::Right,
                relative_path: rel,
                file,
            });
        }
    }

    let mut groups = Vec::new();
    for (size, candidates) in by_size {
        if !has_meaningful_duplicates(&candidates) {
            continue;
        }

        if verify_duplicates {
            let mut by_hash: BTreeMap<String, Vec<DupCandidate<'_>>> = BTreeMap::new();
            for cand in candidates {
                if let Some(digest) = cached_hash(cand.side, cand.relative_path, &cand.file.abs_path, ctx) {
                    by_hash.entry(digest).or_default().push(cand);
                }
            }
            for (sha256, matched) in by_hash {
                if !has_meaningful_duplicates(&matched) {
                    continue;
                }
                let mut paths: Vec<SidePath> = matched
                    .into_iter()
                    .map(|c| SidePath {
                        side: c.side,
                        relative_path: c.relative_path.to_owned(),
                    })
                    .collect();
                paths.sort();
                groups.push(DuplicateGroup {
                    size,
                    sha256: Some(sha256),
                    content_verified: true,
                    deletion_suggested: true,
                    paths,
                });
            }
        } else {
            let mut paths: Vec<SidePath> = candidates
                .into_iter()
                .map(|c| SidePath {
                    side: c.side,
                    relative_path: c.relative_path.to_owned(),
                })
                .collect();
            paths.sort();
            groups.push(DuplicateGroup {
                size,
                sha256: None,
                content_verified: false,
                // Deletion must never be suggested without SHA-256 content verification.
                deletion_suggested: false,
                paths,
            });
        }
    }

    groups
}

/// Returns true only when candidates span at least two distinct relative paths and at least two physical files.
fn has_meaningful_duplicates(candidates: &[DupCandidate<'_>]) -> bool {
    if candidates.len() < 2 {
        return false;
    }
    let distinct_rel_paths: HashSet<&str> = candidates.iter().map(|c| c.relative_path).collect();
    if distinct_rel_paths.len() < 2 {
        return false;
    }
    let mut seen_ids: HashSet<(u64, u64)> = HashSet::new();
    let mut distinct_physical = 0usize;
    for cand in candidates {
        match cand.file.file_id {
            Some(id) => {
                if seen_ids.insert(id) {
                    distinct_physical += 1;
                }
            }
            None => {
                distinct_physical += 1;
            }
        }
    }
    distinct_physical >= 2
}

fn annotate_probable_duplicates(entries: &mut [FolderDiffEntry], groups: &[DuplicateGroup]) {
    let mut cross_counterparts: HashMap<SidePath, BTreeSet<String>> = HashMap::new();
    for group in groups {
        let lefts: Vec<&str> = group
            .paths
            .iter()
            .filter(|p| p.side == Side::Left)
            .map(|p| p.relative_path.as_str())
            .collect();
        let rights: Vec<&str> = group
            .paths
            .iter()
            .filter(|p| p.side == Side::Right)
            .map(|p| p.relative_path.as_str())
            .collect();
        if lefts.is_empty() || rights.is_empty() {
            continue;
        }
        for l in &lefts {
            let set = cross_counterparts
                .entry(SidePath {
                    side: Side::Left,
                    relative_path: (*l).to_owned(),
                })
                .or_default();
            for r in &rights {
                set.insert((*r).to_owned());
            }
        }
        for r in &rights {
            let set = cross_counterparts
                .entry(SidePath {
                    side: Side::Right,
                    relative_path: (*r).to_owned(),
                })
                .or_default();
            for l in &lefts {
                set.insert((*l).to_owned());
            }
        }
    }

    for entry in entries {
        let side = match entry.status {
            FolderDiffStatus::LeftOnly => Some(Side::Left),
            FolderDiffStatus::RightOnly => Some(Side::Right),
            _ => None,
        };
        if let Some(side) = side {
            let key = SidePath {
                side,
                relative_path: entry.relative_path.clone(),
            };
            if let Some(counterparts) = cross_counterparts.get(&key) {
                entry.status = FolderDiffStatus::ProbableDuplicate;
                entry.duplicate_counterparts = counterparts.iter().cloned().collect();
            }
        }
    }
}

fn cached_hash(side: Side, rel: &str, abs_path: &Path, ctx: &mut CompareContext) -> Option<String> {
    let key = SidePath {
        side,
        relative_path: rel.to_owned(),
    };
    if let Some(existing) = ctx.hash_cache.get(&key) {
        return Some(existing.clone());
    }
    match sha256_regular_file(abs_path) {
        Ok(digest) => {
            ctx.hash_cache.insert(key, digest.clone());
            Some(digest)
        }
        Err(e) => {
            push_warning(
                &mut ctx.warnings,
                format!("{}: could not read {} for hashing ({})", side.label(), rel, e.kind()),
            );
            ctx.inaccessible.push(InaccessiblePath {
                side,
                relative_path: rel.to_owned(),
                reason: e.kind().to_string(),
            });
            None
        }
    }
}

/// Opens a regular file without following symbolic links or blocking on FIFOs.
#[cfg(unix)]
pub(crate) fn open_regular_nofollow(path: &Path) -> io::Result<File> {
    use std::os::unix::fs::OpenOptionsExt;
    let file = OpenOptions::new()
        .read(true)
        .custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK)
        .open(path)?;
    if !file.metadata()?.is_file() {
        return Err(io::Error::new(io::ErrorKind::InvalidInput, "not a regular file"));
    }
    Ok(file)
}

/// Opens a regular file without following symbolic links.
#[cfg(not(unix))]
pub(crate) fn open_regular_nofollow(path: &Path) -> io::Result<File> {
    let meta = fs::symlink_metadata(path)?;
    if meta.file_type().is_symlink() || !meta.is_file() {
        return Err(io::Error::new(io::ErrorKind::InvalidInput, "not a regular file"));
    }
    let file = OpenOptions::new().read(true).open(path)?;
    if !file.metadata()?.is_file() {
        return Err(io::Error::new(io::ErrorKind::InvalidInput, "not a regular file"));
    }
    Ok(file)
}

/// Streams a regular file and returns its lowercase hex SHA-256 digest.
pub(crate) fn sha256_regular_file(path: &Path) -> io::Result<String> {
    let mut file = open_regular_nofollow(path)?;
    let mut hasher = Sha256::new();
    let mut buf = vec![0u8; HASH_BUF_SIZE];
    loop {
        let n = file.read(&mut buf)?;
        if n == 0 {
            break;
        }
        hasher.update(&buf[..n]);
    }
    let digest: [u8; 32] = hasher.finalize().into();
    Ok(hex_digest(&digest))
}

pub(crate) fn hex_digest(bytes: &[u8; 32]) -> String {
    let mut out = String::with_capacity(64);
    for b in bytes {
        use std::fmt::Write as _;
        let _ = write!(out, "{b:02x}");
    }
    out
}

pub(crate) fn shown_rel(path: &Path) -> String {
    path.components()
        .map(|c| c.as_os_str().to_string_lossy())
        .collect::<Vec<_>>()
        .join("/")
}

fn push_warning(warnings: &mut Vec<String>, message: String) {
    if warnings.len() < MAX_WARNINGS {
        warnings.push(message);
    }
}

fn is_excluded(rel_path: &str, file_name: &str, patterns: &[String]) -> bool {
    patterns.iter().any(|p| pattern_matches(p, rel_path, file_name))
}

fn pattern_matches(raw_pattern: &str, rel_path: &str, file_name: &str) -> bool {
    let pat = raw_pattern.trim();
    if pat.is_empty() {
        return false;
    }
    let normalized = pat.replace('\\', "/");
    if normalized.contains('*') || normalized.contains('?') {
        let pat_chars: Vec<char> = normalized.chars().collect();
        if glob_match(&pat_chars, &rel_path.chars().collect::<Vec<_>>()) {
            return true;
        }
        if !normalized.contains('/') {
            if glob_match(&pat_chars, &file_name.chars().collect::<Vec<_>>()) {
                return true;
            }
            return rel_path
                .split('/')
                .any(|seg| glob_match(&pat_chars, &seg.chars().collect::<Vec<_>>()));
        }
        false
    } else {
        rel_path.contains(&normalized) || file_name == normalized
    }
}

/// Iterative glob matcher supporting `*` and `?` without recursion or backtracking blowup.
fn glob_match(pattern: &[char], text: &[char]) -> bool {
    let (mut p, mut t) = (0usize, 0usize);
    let mut star: Option<usize> = None;
    let mut match_t = 0usize;

    while t < text.len() {
        if p < pattern.len() && (pattern[p] == '?' || pattern[p] == text[t]) {
            p += 1;
            t += 1;
        } else if p < pattern.len() && pattern[p] == '*' {
            star = Some(p);
            match_t = t;
            p += 1;
        } else if let Some(s) = star {
            p = s + 1;
            match_t += 1;
            t = match_t;
        } else {
            return false;
        }
    }
    while p < pattern.len() && pattern[p] == '*' {
        p += 1;
    }
    p == pattern.len()
}

fn system_time_parts(time: Option<SystemTime>) -> (Option<i64>, Option<u32>) {
    let Some(t) = time else {
        return (None, None);
    };
    match t.duration_since(UNIX_EPOCH) {
        Ok(d) => match i64::try_from(d.as_secs()) {
            Ok(secs) => (Some(secs), Some(d.subsec_nanos())),
            Err(_) => (None, None),
        },
        Err(e) => {
            let d = e.duration();
            match i64::try_from(d.as_secs()) {
                Ok(secs) => {
                    let nanos = d.subsec_nanos();
                    if nanos == 0 {
                        (Some(-secs), Some(0))
                    } else {
                        (Some(-secs - 1), Some(1_000_000_000 - nanos))
                    }
                }
                Err(_) => (None, None),
            }
        }
    }
}

#[cfg(unix)]
fn dir_id(meta: &fs::Metadata) -> Option<(u64, u64)> {
    use std::os::unix::fs::MetadataExt;
    Some((meta.dev(), meta.ino()))
}

#[cfg(not(unix))]
fn dir_id(_meta: &fs::Metadata) -> Option<(u64, u64)> {
    None
}

#[cfg(unix)]
fn file_id_and_links(_path: &Path, meta: &fs::Metadata) -> (Option<(u64, u64)>, u64) {
    use std::os::unix::fs::MetadataExt;
    (Some((meta.dev(), meta.ino())), meta.nlink())
}

#[cfg(windows)]
fn file_id_and_links(path: &Path, _meta: &fs::Metadata) -> (Option<(u64, u64)>, u64) {
    let id = open_regular_nofollow(path)
        .ok()
        .and_then(|f| crate::publish::file_index(&f));
    (id, 1)
}

#[cfg(not(any(unix, windows)))]
fn file_id_and_links(_path: &Path, _meta: &fs::Metadata) -> (Option<(u64, u64)>, u64) {
    (None, 1)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn equal_size_different_files_are_changed_in_content_mode() {
        let left = tempfile::tempdir().unwrap();
        let right = tempfile::tempdir().unwrap();

        let l_diff = left.path().join("same_len.txt");
        let r_diff = right.path().join("same_len.txt");
        fs::write(&l_diff, b"aaaa").unwrap();
        fs::write(&r_diff, b"bbbb").unwrap();

        // Force matching mtime so metadata-only comparison would look identical.
        let mtime = fs::metadata(&l_diff).unwrap().modified().unwrap();
        File::options()
            .write(true)
            .open(&r_diff)
            .unwrap()
            .set_modified(mtime)
            .unwrap();

        fs::write(left.path().join("same.txt"), b"cccc").unwrap();
        fs::write(right.path().join("same.txt"), b"cccc").unwrap();

        let report = compare_folders(
            left.path(),
            right.path(),
            &FolderCompareOptions {
                compare_content: true,
                ..Default::default()
            },
        )
        .unwrap();

        let diff_entry = report
            .entries
            .iter()
            .find(|e| e.relative_path == "same_len.txt")
            .unwrap();
        assert_eq!(diff_entry.status, FolderDiffStatus::Changed);
        assert!(diff_entry.content_compared);
        assert_ne!(diff_entry.left_sha256, diff_entry.right_sha256);

        let same_entry = report.entries.iter().find(|e| e.relative_path == "same.txt").unwrap();
        assert_eq!(same_entry.status, FolderDiffStatus::Identical);
        assert!(same_entry.content_compared);
        assert_eq!(same_entry.left_sha256, same_entry.right_sha256);
    }

    #[cfg(unix)]
    #[test]
    fn symlink_loop_terminates_cleanly_without_hanging() {
        use std::os::unix::fs::symlink;

        let left = tempfile::tempdir().unwrap();
        let right = tempfile::tempdir().unwrap();

        let sub = left.path().join("dir");
        fs::create_dir(&sub).unwrap();
        fs::write(sub.join("real.txt"), b"hello").unwrap();
        symlink(&sub, sub.join("loop")).unwrap();

        let report = compare_folders(left.path(), right.path(), &FolderCompareOptions::default()).unwrap();

        assert!(report.entries.iter().any(|e| e.relative_path == "dir/real.txt"));
        assert!(report
            .skipped_symlinks
            .iter()
            .any(|s| s.side == Side::Left && s.relative_path == "dir/loop"));
        assert!(report.warnings.iter().any(|w| w.contains("dir/loop")));
    }

    #[cfg(unix)]
    #[test]
    fn inaccessible_subfolder_is_reported_without_aborting() {
        use std::os::unix::fs::PermissionsExt;

        // Root ignores chmod 000 on POSIX, so skip the permission-denied assertion only when running as root.
        // SAFETY: `geteuid` has no preconditions and takes no pointers.
        if unsafe { libc::geteuid() } == 0 {
            return;
        }

        struct RestorePerms(PathBuf, u32);
        impl Drop for RestorePerms {
            fn drop(&mut self) {
                let _ = fs::set_permissions(&self.0, fs::Permissions::from_mode(self.1));
            }
        }

        let left = tempfile::tempdir().unwrap();
        let right = tempfile::tempdir().unwrap();

        fs::write(left.path().join("visible.txt"), b"ok").unwrap();
        let locked = left.path().join("locked");
        fs::create_dir(&locked).unwrap();
        fs::write(locked.join("secret.txt"), b"hidden").unwrap();

        let _restore = RestorePerms(locked.clone(), 0o755);
        fs::set_permissions(&locked, fs::Permissions::from_mode(0o000)).unwrap();

        let report = compare_folders(left.path(), right.path(), &FolderCompareOptions::default()).unwrap();

        assert!(report.entries.iter().any(|e| e.relative_path == "visible.txt"));
        assert!(report
            .inaccessible
            .iter()
            .any(|p| p.side == Side::Left && p.relative_path == "locked"));
        assert_eq!(report.summary.inaccessible_count, report.inaccessible.len());
    }

    #[cfg(unix)]
    #[test]
    fn hard_links_are_detected_in_report() {
        let left = tempfile::tempdir().unwrap();
        let right = tempfile::tempdir().unwrap();

        let orig = left.path().join("orig.txt");
        let linked = left.path().join("linked.txt");
        fs::write(&orig, b"shared inode bytes").unwrap();
        fs::hard_link(&orig, &linked).unwrap();

        let report = compare_folders(
            left.path(),
            right.path(),
            &FolderCompareOptions {
                verify_duplicates: true,
                ..Default::default()
            },
        )
        .unwrap();

        assert_eq!(report.hard_links.len(), 1);
        let group = &report.hard_links[0];
        assert!(group.link_count >= 2);
        assert!(group.paths.contains(&SidePath {
            side: Side::Left,
            relative_path: "orig.txt".into(),
        }));
        assert!(group.paths.contains(&SidePath {
            side: Side::Left,
            relative_path: "linked.txt".into(),
        }));
        // Two hard links to one inode do not consume duplicate disk space.
        assert!(report.probable_duplicates.is_empty());
    }

    #[test]
    fn duplicate_verification_requires_content_hash_match() {
        let left = tempfile::tempdir().unwrap();
        let right = tempfile::tempdir().unwrap();

        fs::write(left.path().join("a.txt"), b"aaaa").unwrap();
        fs::write(right.path().join("b.txt"), b"bbbb").unwrap();
        fs::write(right.path().join("c.txt"), b"aaaa").unwrap();

        let unverified = compare_folders(
            left.path(),
            right.path(),
            &FolderCompareOptions {
                verify_duplicates: false,
                ..Default::default()
            },
        )
        .unwrap();
        assert_eq!(unverified.probable_duplicates.len(), 1);
        assert!(!unverified.probable_duplicates[0].content_verified);
        assert!(!unverified.probable_duplicates[0].deletion_suggested);
        assert_eq!(unverified.probable_duplicates[0].paths.len(), 3);

        let verified = compare_folders(
            left.path(),
            right.path(),
            &FolderCompareOptions {
                verify_duplicates: true,
                ..Default::default()
            },
        )
        .unwrap();
        assert_eq!(verified.probable_duplicates.len(), 1);
        let dup = &verified.probable_duplicates[0];
        assert!(dup.content_verified);
        assert!(dup.deletion_suggested);
        assert!(dup.sha256.is_some());
        assert_eq!(
            dup.paths,
            vec![
                SidePath {
                    side: Side::Left,
                    relative_path: "a.txt".into(),
                },
                SidePath {
                    side: Side::Right,
                    relative_path: "c.txt".into(),
                },
            ]
        );
        let b_entry = verified.entries.iter().find(|e| e.relative_path == "b.txt").unwrap();
        assert_eq!(b_entry.status, FolderDiffStatus::RightOnly);
    }

    #[test]
    fn missing_files_are_still_counted_when_their_content_matches_a_duplicate() {
        let left = tempfile::tempdir().unwrap();
        let right = tempfile::tempdir().unwrap();
        fs::write(left.path().join("left-name.txt"), b"same bytes").unwrap();
        fs::write(right.path().join("right-name.txt"), b"same bytes").unwrap();

        let report = compare_folders(
            left.path(),
            right.path(),
            &FolderCompareOptions {
                compare_content: true,
                verify_duplicates: true,
                ..Default::default()
            },
        )
        .unwrap();

        assert_eq!(report.summary.left_files, 1);
        assert_eq!(report.summary.right_files, 1);
        assert_eq!(report.summary.left_only, 1);
        assert_eq!(report.summary.right_only, 1);
        assert_eq!(report.summary.probable_duplicate, 2);
        assert!(report
            .entries
            .iter()
            .all(|e| e.status == FolderDiffStatus::ProbableDuplicate));
    }

    #[test]
    fn exclusion_patterns_filter_files_and_folders() {
        let left = tempfile::tempdir().unwrap();
        let right = tempfile::tempdir().unwrap();

        fs::write(left.path().join("keep.txt"), b"keep").unwrap();
        fs::write(left.path().join("scratch.tmp"), b"drop").unwrap();
        fs::create_dir(left.path().join("cache")).unwrap();
        fs::write(left.path().join("cache/data.bin"), b"drop").unwrap();
        fs::write(left.path().join("draft_notes.md"), b"drop").unwrap();

        let report = compare_folders(
            left.path(),
            right.path(),
            &FolderCompareOptions {
                exclude: vec!["*.tmp".into(), "cache".into(), "draft".into()],
                ..Default::default()
            },
        )
        .unwrap();

        let names: Vec<&str> = report.entries.iter().map(|e| e.relative_path.as_str()).collect();
        assert_eq!(names, vec!["keep.txt"]);
        assert!(report.summary.excluded_count >= 3);
    }
}
