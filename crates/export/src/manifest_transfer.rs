//! Offline device transfer manifests, source-change review, destination conflict handling, and
//! resumable verified receive sessions.
//!
//! Nothing here follows symbolic links or touches the network. Every copied file is written to a
//! hidden temporary file, read back to verify its SHA-256 digest, renamed atomically into place,
//! and recorded in the session state file so an interrupted transfer resumes without duplicating
//! already verified items.
use crate::{
    fold,
    names::numbered,
    publish::{place, staged_name, Identity, Outcome, Staged},
    transfer::{check_copy, verify_saved, Root},
};
use ff_core::{recipe::Conflict, FfError, Result};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::{
    collections::{BTreeMap, BTreeSet},
    ffi::OsStr,
    fs::{self, File, OpenOptions},
    io::{self, Read, Seek, Write},
    path::{Component, Path, PathBuf},
    time::{SystemTime, UNIX_EPOCH},
};

pub const MANIFEST_VERSION: u32 = 1;
pub const SESSION_STATE_VERSION: u32 = 2;

const MAX_DEPTH: usize = 100;
const MAX_FILES: usize = 1_000_000;
const MAX_STATE_BYTES: u64 = 64 * 1024 * 1024;
const HASH_BUF_SIZE: usize = 1 << 18;
const MAX_KEEP_BOTH_ATTEMPTS: usize = 100_000;

/// One file recorded in a transfer manifest.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TransferManifestEntry {
    pub relative_path: String,
    pub bytes: u64,
    pub sha256: String,
    pub modified_secs: Option<i64>,
    pub modified_nanos: Option<u32>,
}

/// Complete offline send manifest describing a set of files and their verified digests.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TransferManifest {
    pub version: u32,
    pub session_id: String,
    pub total_files: usize,
    pub total_bytes: u64,
    pub entries: Vec<TransferManifestEntry>,
}

/// How the receiver handles a file that already exists at the destination path.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum ReceiveConflictPolicy {
    Review,
    Skip,
    KeepBoth,
    Replace,
}

/// Outcome or planned state of one manifest entry during receive planning or execution.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum ReceiveItemState {
    Pending,
    VerifiedCopied,
    AlreadyVerified,
    InputChangedReview,
    DestinationConflict,
    ChecksumMismatch,
    Failed,
}

/// Persistent progress for one receive session: where each file was saved in each destination
/// folder. It only says where to look. A copy counts again after it has been read back.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ReceiveSessionState {
    pub version: u32,
    pub session_id: String,
    /// Destination folder, then manifest path, then the path the copy was saved under.
    #[serde(default)]
    pub destinations: BTreeMap<String, BTreeMap<String, String>>,
}

/// Planned action for one file in a receive dry-run review.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ReceivePlanItem {
    pub relative_path: String,
    pub bytes: u64,
    pub expected_sha256: String,
    pub state: ReceiveItemState,
    pub destination_path: Option<String>,
    pub detail: Option<String>,
}

/// Summary returned by [`review_receive_plan`] before any file is copied.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ReceivePlan {
    pub session_id: String,
    pub policy: ReceiveConflictPolicy,
    pub total_files: usize,
    pub total_bytes: u64,
    pub pending_files: usize,
    pub already_verified_files: usize,
    pub review_required_files: usize,
    pub conflict_files: usize,
    /// Only files the user can explicitly agree to replace, bound to the reviewed bytes.
    #[serde(default)]
    pub replacements: BTreeMap<String, String>,
    pub items: Vec<ReceivePlanItem>,
}

/// Result for one file after [`execute_receive_session`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ReceiveItemReport {
    pub relative_path: String,
    pub bytes: u64,
    pub expected_sha256: String,
    pub verified_sha256: Option<String>,
    pub state: ReceiveItemState,
    pub saved_relative_path: Option<String>,
    pub detail: Option<String>,
}

/// Summary returned by [`execute_receive_session`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ReceiveReport {
    pub session_id: String,
    pub cancelled: bool,
    pub copied_files: usize,
    pub already_verified_files: usize,
    pub skipped_files: usize,
    pub review_required_files: usize,
    pub conflict_files: usize,
    pub failed_files: usize,
    pub copied_bytes: u64,
    pub items: Vec<ReceiveItemReport>,
}

/// Builds an offline transfer manifest for `root` (or a `selected` subset inside `root`).
///
/// Relative paths are normalized with `/` separators. Path traversal, paths outside `root`, and
/// symbolic links are rejected.
pub fn build_send_manifest(root: &Path, selected: Option<&[PathBuf]>) -> Result<TransferManifest> {
    let canonical_root = canonical_dir(root)?;
    let mut collected = BTreeMap::<String, PathBuf>::new();

    match selected {
        None => {
            walk_directory(&canonical_root, &PathBuf::new(), 0, &mut collected)?;
        }
        Some(paths) => {
            for sel in paths {
                let rel = normalize_selected_path(root, &canonical_root, sel)?;
                let full = resolve_existing_no_symlink(&canonical_root, &rel)?;
                let meta = fs::symlink_metadata(&full)?;
                if meta.file_type().is_symlink() {
                    return Err(FfError::invalid(
                        "symbolic links are not allowed in a transfer manifest",
                    ));
                }
                if meta.is_dir() {
                    let depth = rel.components().count();
                    if depth > MAX_DEPTH {
                        return Err(FfError::invalid("folder nesting exceeds the transfer depth limit"));
                    }
                    walk_directory(&canonical_root, &rel, depth, &mut collected)?;
                } else if meta.is_file() {
                    let key = normalized_rel_string(&rel)?;
                    if collected.len() >= MAX_FILES && !collected.contains_key(&key) {
                        return Err(FfError::invalid("transfer manifest exceeds the maximum file limit"));
                    }
                    collected.insert(key, rel);
                } else {
                    return Err(FfError::invalid(
                        "only regular files can be added to a transfer manifest",
                    ));
                }
            }
        }
    }

    let mut entries = Vec::with_capacity(collected.len());
    let mut total_bytes = 0u64;

    for (relative_path, rel) in collected {
        let mut file = open_file_no_symlink(&canonical_root, &rel)?;
        let meta = file.metadata()?;
        if !meta.is_file() {
            return Err(FfError::invalid(
                "only regular files can be added to a transfer manifest",
            ));
        }
        let expected_len = meta.len();
        let (digest, bytes) = hash_file(&mut file, Some(expected_len), None)?;
        if bytes != expected_len {
            return Err(FfError::InputChanged);
        }
        let (modified_secs, modified_nanos) = system_time_parts(meta.modified().ok());
        total_bytes = total_bytes
            .checked_add(bytes)
            .ok_or_else(|| FfError::invalid("total transfer size overflows"))?;
        entries.push(TransferManifestEntry {
            relative_path,
            bytes,
            sha256: hex(&digest),
            modified_secs,
            modified_nanos,
        });
    }

    let manifest = TransferManifest {
        version: MANIFEST_VERSION,
        session_id: format!("{:032x}", rand::random::<u128>()),
        total_files: entries.len(),
        total_bytes,
        entries,
    };
    validate_manifest(&manifest)?;
    Ok(manifest)
}

/// Inspects a manifest against `source_root`, `dest_root`, and an optional persisted session state.
///
/// Source files whose size or SHA-256 changed after manifest creation are flagged as
/// [`ReceiveItemState::InputChangedReview`] instead of being scheduled for transfer.
pub fn review_receive_plan(
    manifest: &TransferManifest,
    source_root: &Path,
    dest_root: &Path,
    state: Option<&ReceiveSessionState>,
    policy: ReceiveConflictPolicy,
) -> Result<ReceivePlan> {
    validate_manifest(manifest)?;
    let canonical_source = canonical_dir(source_root)?;
    let canonical_dest = match fs::symlink_metadata(dest_root) {
        Ok(m) if m.file_type().is_symlink() => {
            return Err(FfError::invalid("destination root cannot be a symbolic link"));
        }
        Ok(m) if m.is_dir() => Some(fs::canonicalize(dest_root)?),
        Ok(_) => return Err(FfError::invalid("destination path is not a folder")),
        Err(e) if e.kind() == io::ErrorKind::NotFound => None,
        Err(e) => return Err(e.into()),
    };

    if let Some(s) = state {
        validate_session_state(s, manifest)?;
    }

    let mut items = Vec::with_capacity(manifest.entries.len());
    let mut replacements = BTreeMap::new();
    let mut pending_files = 0usize;
    let mut already_verified_files = 0usize;
    let mut review_required_files = 0usize;
    let mut conflict_files = 0usize;

    for entry in &manifest.entries {
        let rel = validate_relative_path(&entry.relative_path)?;
        let expected_sha = entry.sha256.to_ascii_lowercase();

        if let Some(saved) = canonical_dest
            .as_deref()
            .and_then(|dest| verified_copy(state, dest, entry, None))
        {
            already_verified_files += 1;
            items.push(ReceivePlanItem {
                relative_path: entry.relative_path.clone(),
                bytes: entry.bytes,
                expected_sha256: expected_sha,
                state: ReceiveItemState::AlreadyVerified,
                destination_path: Some(saved),
                detail: Some("the file here was read and matches".into()),
            });
            continue;
        }

        match verify_source_entry(&canonical_source, &rel, entry.bytes, &expected_sha, None) {
            SourceCheck::Matches => {}
            SourceCheck::Changed(reason) => {
                review_required_files += 1;
                items.push(ReceivePlanItem {
                    relative_path: entry.relative_path.clone(),
                    bytes: entry.bytes,
                    expected_sha256: expected_sha,
                    state: ReceiveItemState::InputChangedReview,
                    destination_path: None,
                    detail: Some(reason),
                });
                continue;
            }
            SourceCheck::Cancelled => {
                return Err(FfError::Cancelled);
            }
            SourceCheck::Failed(reason) => {
                items.push(ReceivePlanItem {
                    relative_path: entry.relative_path.clone(),
                    bytes: entry.bytes,
                    expected_sha256: expected_sha,
                    state: ReceiveItemState::Failed,
                    destination_path: None,
                    detail: Some(reason),
                });
                continue;
            }
        }

        let dest_probe = match &canonical_dest {
            Some(dest) => probe_destination(dest, &rel),
            None => DestProbe::Free,
        };

        match dest_probe {
            DestProbe::Free => {
                pending_files += 1;
                items.push(ReceivePlanItem {
                    relative_path: entry.relative_path.clone(),
                    bytes: entry.bytes,
                    expected_sha256: expected_sha,
                    state: ReceiveItemState::Pending,
                    destination_path: Some(entry.relative_path.clone()),
                    detail: None,
                });
            }
            DestProbe::ExistingFile => match policy {
                ReceiveConflictPolicy::Review => {
                    conflict_files += 1;
                    items.push(ReceivePlanItem {
                        relative_path: entry.relative_path.clone(),
                        bytes: entry.bytes,
                        expected_sha256: expected_sha,
                        state: ReceiveItemState::DestinationConflict,
                        destination_path: Some(entry.relative_path.clone()),
                        detail: Some("destination file already exists; review required".into()),
                    });
                }
                ReceiveConflictPolicy::Skip => {
                    conflict_files += 1;
                    items.push(ReceivePlanItem {
                        relative_path: entry.relative_path.clone(),
                        bytes: entry.bytes,
                        expected_sha256: expected_sha,
                        state: ReceiveItemState::DestinationConflict,
                        destination_path: Some(entry.relative_path.clone()),
                        detail: Some("destination file already exists; will be skipped".into()),
                    });
                }
                ReceiveConflictPolicy::KeepBoth => {
                    let planned = canonical_dest
                        .as_deref()
                        .and_then(|d| next_numbered_relative(d, &rel).ok());
                    pending_files += 1;
                    items.push(ReceivePlanItem {
                        relative_path: entry.relative_path.clone(),
                        bytes: entry.bytes,
                        expected_sha256: expected_sha,
                        state: ReceiveItemState::Pending,
                        destination_path: planned,
                        detail: Some("destination file exists; will keep both copies".into()),
                    });
                }
                ReceiveConflictPolicy::Replace => {
                    let dest = canonical_dest.as_deref().ok_or(FfError::InputChanged)?;
                    let mark = replacement_mark(&canonical_source, dest, &manifest.session_id, entry, None)?;
                    replacements.insert(entry.relative_path.clone(), mark);
                    pending_files += 1;
                    items.push(ReceivePlanItem {
                        relative_path: entry.relative_path.clone(),
                        bytes: entry.bytes,
                        expected_sha256: expected_sha,
                        state: ReceiveItemState::Pending,
                        destination_path: Some(entry.relative_path.clone()),
                        detail: Some("destination file exists; will be replaced".into()),
                    });
                }
            },
            DestProbe::ExistingNonFile(reason) => {
                conflict_files += 1;
                items.push(ReceivePlanItem {
                    relative_path: entry.relative_path.clone(),
                    bytes: entry.bytes,
                    expected_sha256: expected_sha,
                    state: ReceiveItemState::DestinationConflict,
                    destination_path: Some(entry.relative_path.clone()),
                    detail: Some(reason),
                });
            }
            DestProbe::Blocked(reason) => {
                items.push(ReceivePlanItem {
                    relative_path: entry.relative_path.clone(),
                    bytes: entry.bytes,
                    expected_sha256: expected_sha,
                    state: ReceiveItemState::Failed,
                    destination_path: None,
                    detail: Some(reason),
                });
            }
        }
    }

    Ok(ReceivePlan {
        session_id: manifest.session_id.clone(),
        policy,
        total_files: manifest.total_files,
        total_bytes: manifest.total_bytes,
        pending_files,
        already_verified_files,
        review_required_files,
        conflict_files,
        replacements,
        items,
    })
}

// The file may have changed without changing length or modification time. Re-read its bytes
// at commit and bind the review to both folders without exposing either path to the page.
fn replacement_mark(
    source: &Path,
    dest: &Path,
    session: &str,
    entry: &TransferManifestEntry,
    cancel: Option<&dyn Fn() -> bool>,
) -> Result<String> {
    let rel = validate_relative_path(&entry.relative_path)?;
    let mut file = open_file_no_symlink(dest, &rel)?;
    let identity = Identity::of_file(&file)?;
    let (digest, len) = hash_file(&mut file, Some(identity.len), cancel)?;
    if len != identity.len {
        return Err(FfError::InputChanged);
    }
    check_copy(&Root::new(dest)?, &rel, &identity)?;
    let mut hash = Sha256::new();
    for dir in [source, dest] {
        hash.update(dir.as_os_str().as_encoded_bytes());
        hash.update([0]);
    }
    hash.update(serde_json::to_vec(&(session, entry, identity)).map_err(|_| FfError::InputChanged)?);
    hash.update(digest);
    Ok(hex(&hash.finalize().into()))
}

/// A progress file may live inside either folder, but must never stand in for a transferred file.
pub fn check_session_path(manifest: &TransferManifest, source: &Path, dest: &Path, path: &Path) -> Result<()> {
    let state = resolved(path);
    for root in [source, dest] {
        let Ok(rel) = state.strip_prefix(resolved(root)) else {
            continue;
        };
        // Removable volumes may ignore case or Unicode form even when the host normally distinguishes them.
        // Reserve progress names independently of either before a file exists.
        let folded = fold::rel_key(&crate::transfer::shown(rel));
        if rel.as_os_str().is_empty()
            || manifest.entries.iter().any(|entry| {
                let item = fold::rel_key(&entry.relative_path);
                folded == item || folded.starts_with(&format!("{item}/")) || item.starts_with(&format!("{folded}/"))
            })
        {
            return Err(FfError::invalid(
                "the progress file conflicts with a transfer file. Choose a different state path",
            ));
        }
    }
    Ok(())
}

/// Executes a resumable, verified receive session from `source_root` into `dest_root`.
///
/// Each file is verified against the manifest before copying, written to a hidden temporary file,
/// read back to confirm its SHA-256 digest, renamed atomically into place, and persisted to
/// `state_path` immediately so an interrupted run can resume without duplicating completed items.
pub fn execute_receive_session(
    manifest: &TransferManifest,
    source_root: &Path,
    dest_root: &Path,
    state_path: &Path,
    policy: ReceiveConflictPolicy,
    cancel: &dyn Fn() -> bool,
) -> Result<ReceiveReport> {
    execute_reviewed_session(manifest, source_root, dest_root, state_path, policy, None, cancel)
}

/// The desktop supplies its reviewed files even when the list is empty. A direct command
/// with an explicit replacement policy can instead approve the current destination at launch.
pub fn execute_reviewed_session(
    manifest: &TransferManifest,
    source_root: &Path,
    dest_root: &Path,
    state_path: &Path,
    policy: ReceiveConflictPolicy,
    replacements: Option<&BTreeMap<String, String>>,
    cancel: &dyn Fn() -> bool,
) -> Result<ReceiveReport> {
    validate_manifest(manifest)?;
    let canonical_source = canonical_dir(source_root)?;
    check_session_path(manifest, &canonical_source, dest_root, state_path)?;
    let mut checkpoint = checkpoint_identity(state_path)?;
    let earlier = load_session_state(state_path)?;
    if checkpoint.is_some() != earlier.is_some() {
        return Err(FfError::InputChanged);
    }

    match fs::symlink_metadata(dest_root) {
        Ok(m) if m.file_type().is_symlink() => {
            return Err(FfError::invalid("destination root cannot be a symbolic link"));
        }
        Ok(m) if !m.is_dir() => return Err(FfError::invalid("destination path is not a folder")),
        Ok(_) => {}
        Err(e) if e.kind() == io::ErrorKind::NotFound => {
            // A folder that held copies and is gone may be on a drive that is away. Making it
            // again would fill the disk underneath instead.
            let gone = destination_key(&resolved(dest_root));
            if replacements.is_some() || earlier.as_ref().is_some_and(|s| s.destinations.contains_key(&gone)) {
                return Err(FfError::invalid(
                    "the folder that files were copied to is not there. Connect its drive, or choose another folder",
                ));
            }
            fs::create_dir_all(dest_root)?;
        }
        Err(e) => return Err(e.into()),
    }
    let canonical_dest = fs::canonicalize(dest_root)?;
    if canonical_dest == canonical_source {
        return Err(FfError::invalid("destination folder cannot be the source folder"));
    }

    let destination = Root::new(&canonical_dest)?;
    let mut state = match earlier {
        Some(existing) => {
            validate_session_state(&existing, manifest)?;
            ReceiveSessionState {
                version: SESSION_STATE_VERSION,
                ..existing
            }
        }
        None => ReceiveSessionState {
            version: SESSION_STATE_VERSION,
            session_id: manifest.session_id.clone(),
            destinations: BTreeMap::new(),
        },
    };

    // Reserve the name before numbering copies so that a generated name cannot take it.
    if checkpoint.is_none()
        && policy == ReceiveConflictPolicy::KeepBoth
        && resolved(state_path).starts_with(&canonical_dest)
        && !cancel()
    {
        checkpoint = Some(write_checkpoint(state_path, &state, None)?);
    }

    let mut report = ReceiveReport {
        session_id: manifest.session_id.clone(),
        cancelled: false,
        copied_files: 0,
        already_verified_files: 0,
        skipped_files: 0,
        review_required_files: 0,
        conflict_files: 0,
        failed_files: 0,
        copied_bytes: 0,
        items: Vec::with_capacity(manifest.entries.len()),
    };

    for (idx, entry) in manifest.entries.iter().enumerate() {
        let expected_sha = entry.sha256.to_ascii_lowercase();

        if cancel() {
            report.cancelled = true;
            for remaining in &manifest.entries[idx..] {
                report.items.push(ReceiveItemReport {
                    relative_path: remaining.relative_path.clone(),
                    bytes: remaining.bytes,
                    expected_sha256: remaining.sha256.to_ascii_lowercase(),
                    verified_sha256: None,
                    state: ReceiveItemState::Pending,
                    saved_relative_path: None,
                    detail: Some("cancelled before transfer".into()),
                });
            }
            break;
        }

        if let Some(saved) = verified_copy(Some(&state), &canonical_dest, entry, Some(cancel)) {
            report.already_verified_files += 1;
            report.items.push(ReceiveItemReport {
                relative_path: entry.relative_path.clone(),
                bytes: entry.bytes,
                expected_sha256: expected_sha.clone(),
                verified_sha256: Some(expected_sha),
                state: ReceiveItemState::AlreadyVerified,
                saved_relative_path: Some(saved),
                detail: Some("the file here was read and matches".into()),
            });
            continue;
        }

        let rel = validate_relative_path(&entry.relative_path)?;
        let mut src = match open_and_verify_source(&canonical_source, &rel, entry.bytes, &expected_sha, cancel) {
            OpenSourceResult::Verified(file) => file,
            OpenSourceResult::Changed(reason) => {
                report.review_required_files += 1;
                report.items.push(ReceiveItemReport {
                    relative_path: entry.relative_path.clone(),
                    bytes: entry.bytes,
                    expected_sha256: expected_sha,
                    verified_sha256: None,
                    state: ReceiveItemState::InputChangedReview,
                    saved_relative_path: None,
                    detail: Some(reason),
                });
                continue;
            }
            OpenSourceResult::Cancelled => {
                report.cancelled = true;
                for remaining in &manifest.entries[idx..] {
                    report.items.push(ReceiveItemReport {
                        relative_path: remaining.relative_path.clone(),
                        bytes: remaining.bytes,
                        expected_sha256: remaining.sha256.to_ascii_lowercase(),
                        verified_sha256: None,
                        state: ReceiveItemState::Pending,
                        saved_relative_path: None,
                        detail: Some("cancelled during source verification".into()),
                    });
                }
                break;
            }
            OpenSourceResult::Failed(reason) => {
                report.failed_files += 1;
                report.items.push(ReceiveItemReport {
                    relative_path: entry.relative_path.clone(),
                    bytes: entry.bytes,
                    expected_sha256: expected_sha,
                    verified_sha256: None,
                    state: ReceiveItemState::Failed,
                    saved_relative_path: None,
                    detail: Some(reason),
                });
                continue;
            }
        };

        let probe = probe_destination(&canonical_dest, &rel);
        let place_conflict = match probe {
            DestProbe::Free => match policy {
                ReceiveConflictPolicy::Review | ReceiveConflictPolicy::Replace => Conflict::Ask,
                ReceiveConflictPolicy::Skip => Conflict::Skip,
                ReceiveConflictPolicy::KeepBoth => Conflict::Number,
            },
            DestProbe::ExistingFile => match policy {
                ReceiveConflictPolicy::Review => {
                    report.conflict_files += 1;
                    report.items.push(ReceiveItemReport {
                        relative_path: entry.relative_path.clone(),
                        bytes: entry.bytes,
                        expected_sha256: expected_sha,
                        verified_sha256: None,
                        state: ReceiveItemState::DestinationConflict,
                        saved_relative_path: None,
                        detail: Some("destination file already exists; review required".into()),
                    });
                    continue;
                }
                ReceiveConflictPolicy::Skip => {
                    report.skipped_files += 1;
                    report.conflict_files += 1;
                    report.items.push(ReceiveItemReport {
                        relative_path: entry.relative_path.clone(),
                        bytes: entry.bytes,
                        expected_sha256: expected_sha,
                        verified_sha256: None,
                        state: ReceiveItemState::DestinationConflict,
                        saved_relative_path: None,
                        detail: Some("destination file already exists; skipped".into()),
                    });
                    continue;
                }
                ReceiveConflictPolicy::KeepBoth => Conflict::Number,
                ReceiveConflictPolicy::Replace => Conflict::Replace,
            },
            DestProbe::ExistingNonFile(reason) => {
                report.conflict_files += 1;
                report.items.push(ReceiveItemReport {
                    relative_path: entry.relative_path.clone(),
                    bytes: entry.bytes,
                    expected_sha256: expected_sha,
                    verified_sha256: None,
                    state: ReceiveItemState::DestinationConflict,
                    saved_relative_path: None,
                    detail: Some(reason),
                });
                continue;
            }
            DestProbe::Blocked(reason) => {
                report.failed_files += 1;
                report.items.push(ReceiveItemReport {
                    relative_path: entry.relative_path.clone(),
                    bytes: entry.bytes,
                    expected_sha256: expected_sha,
                    verified_sha256: None,
                    state: ReceiveItemState::Failed,
                    saved_relative_path: None,
                    detail: Some(reason),
                });
                continue;
            }
        };

        let rel_parent = rel.parent().unwrap_or_else(|| Path::new(""));
        let dest_dir = match ensure_dir_no_symlink(&canonical_dest, rel_parent) {
            Ok(dir) => dir,
            Err(e) => {
                report.failed_files += 1;
                report.items.push(ReceiveItemReport {
                    relative_path: entry.relative_path.clone(),
                    bytes: entry.bytes,
                    expected_sha256: expected_sha,
                    verified_sha256: None,
                    state: ReceiveItemState::Failed,
                    saved_relative_path: None,
                    detail: Some(e.to_string()),
                });
                continue;
            }
        };

        let Some(file_name) = rel.file_name().and_then(OsStr::to_str) else {
            report.failed_files += 1;
            report.items.push(ReceiveItemReport {
                relative_path: entry.relative_path.clone(),
                bytes: entry.bytes,
                expected_sha256: expected_sha,
                verified_sha256: None,
                state: ReceiveItemState::Failed,
                saved_relative_path: None,
                detail: Some("file name is not valid UTF-8".into()),
            });
            continue;
        };

        destination.check()?;
        let previous = (place_conflict == Conflict::Replace)
            .then(|| Identity::of(&dest_dir.join(file_name)))
            .transpose()?;
        let staged = Staged(dest_dir.join(staged_name()));
        let commit = || {
            destination.check()?;
            if checkpoint_identity(state_path)? != checkpoint {
                return Err(FfError::InputChanged);
            }
            if let Some(identity) = &previous {
                if checkpoint.as_ref().is_some_and(|c| c.same_file(identity)) {
                    return Err(FfError::DestinationExists);
                }
                if let Some(approved) = replacements {
                    let mark = approved.get(&entry.relative_path).ok_or(FfError::DestinationExists)?;
                    let current = replacement_mark(
                        &canonical_source,
                        &canonical_dest,
                        &manifest.session_id,
                        entry,
                        Some(cancel),
                    )
                    .map_err(|_| FfError::DestinationExists)?;
                    if &current != mark {
                        return Err(FfError::DestinationExists);
                    }
                }
                check_copy(&destination, &rel, identity).map_err(|_| FfError::DestinationExists)?;
            }
            place(&staged.0, &dest_dir, file_name, place_conflict)
        };
        match copy_and_verify_staged(&mut src, &staged.0, entry.bytes, &expected_sha, cancel) {
            StagedCopyResult::Verified(verified_sha) => match commit() {
                Ok(Outcome::Saved(saved_path)) => {
                    let saved_rel = saved_path
                        .strip_prefix(&canonical_dest)
                        .ok()
                        .and_then(|p| normalized_rel_string(p).ok());
                    if let Some(saved) = &saved_rel {
                        state
                            .destinations
                            .entry(destination_key(&canonical_dest))
                            .or_default()
                            .insert(entry.relative_path.clone(), saved.clone());
                    }
                    checkpoint = Some(write_checkpoint(state_path, &state, checkpoint.as_ref())?);
                    report.copied_files += 1;
                    report.copied_bytes = report.copied_bytes.saturating_add(entry.bytes);
                    report.items.push(ReceiveItemReport {
                        relative_path: entry.relative_path.clone(),
                        bytes: entry.bytes,
                        expected_sha256: expected_sha,
                        verified_sha256: Some(verified_sha),
                        state: ReceiveItemState::VerifiedCopied,
                        saved_relative_path: saved_rel,
                        detail: None,
                    });
                }
                Ok(Outcome::Skipped) => {
                    report.skipped_files += 1;
                    report.conflict_files += 1;
                    report.items.push(ReceiveItemReport {
                        relative_path: entry.relative_path.clone(),
                        bytes: entry.bytes,
                        expected_sha256: expected_sha,
                        verified_sha256: None,
                        state: ReceiveItemState::DestinationConflict,
                        saved_relative_path: None,
                        detail: Some("destination file appeared before commit; skipped".into()),
                    });
                }
                Err(FfError::DestinationExists) => {
                    report.conflict_files += 1;
                    report.items.push(ReceiveItemReport {
                        relative_path: entry.relative_path.clone(),
                        bytes: entry.bytes,
                        expected_sha256: expected_sha,
                        verified_sha256: None,
                        state: ReceiveItemState::DestinationConflict,
                        saved_relative_path: None,
                        detail: Some("destination file appeared or changed before commit; review required".into()),
                    });
                }
                Err(e) => {
                    report.failed_files += 1;
                    report.items.push(ReceiveItemReport {
                        relative_path: entry.relative_path.clone(),
                        bytes: entry.bytes,
                        expected_sha256: expected_sha,
                        verified_sha256: None,
                        state: ReceiveItemState::Failed,
                        saved_relative_path: None,
                        detail: Some(e.to_string()),
                    });
                }
            },
            StagedCopyResult::InputChanged(reason) => {
                report.review_required_files += 1;
                report.items.push(ReceiveItemReport {
                    relative_path: entry.relative_path.clone(),
                    bytes: entry.bytes,
                    expected_sha256: expected_sha,
                    verified_sha256: None,
                    state: ReceiveItemState::InputChangedReview,
                    saved_relative_path: None,
                    detail: Some(reason),
                });
            }
            StagedCopyResult::ChecksumMismatch(reason) => {
                report.failed_files += 1;
                report.items.push(ReceiveItemReport {
                    relative_path: entry.relative_path.clone(),
                    bytes: entry.bytes,
                    expected_sha256: expected_sha,
                    verified_sha256: None,
                    state: ReceiveItemState::ChecksumMismatch,
                    saved_relative_path: None,
                    detail: Some(reason),
                });
            }
            StagedCopyResult::Cancelled => {
                drop(staged);
                report.cancelled = true;
                for remaining in &manifest.entries[idx..] {
                    report.items.push(ReceiveItemReport {
                        relative_path: remaining.relative_path.clone(),
                        bytes: remaining.bytes,
                        expected_sha256: remaining.sha256.to_ascii_lowercase(),
                        verified_sha256: None,
                        state: ReceiveItemState::Pending,
                        saved_relative_path: None,
                        detail: Some("cancelled during transfer".into()),
                    });
                }
                break;
            }
            StagedCopyResult::Failed(reason) => {
                report.failed_files += 1;
                report.items.push(ReceiveItemReport {
                    relative_path: entry.relative_path.clone(),
                    bytes: entry.bytes,
                    expected_sha256: expected_sha,
                    verified_sha256: None,
                    state: ReceiveItemState::Failed,
                    saved_relative_path: None,
                    detail: Some(reason),
                });
            }
        }
    }

    Ok(report)
}

/// Reads a persisted [`ReceiveSessionState`] from disk, returning `Ok(None)` when absent.
pub fn load_session_state(path: &Path) -> Result<Option<ReceiveSessionState>> {
    match fs::symlink_metadata(path) {
        Ok(m) if m.file_type().is_symlink() => {
            return Err(FfError::invalid("session state path cannot be a symbolic link"));
        }
        Ok(m) if !m.is_file() => {
            return Err(FfError::invalid("session state path is not a regular file"));
        }
        Ok(m) if m.len() > MAX_STATE_BYTES => {
            return Err(FfError::invalid("session state file exceeds the safe size limit"));
        }
        Ok(_) => {}
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(None),
        Err(e) => return Err(e.into()),
    }
    let bytes = fs::read(path)?;
    let state: ReceiveSessionState =
        serde_json::from_slice(&bytes).map_err(|e| FfError::damaged(format!("session state: {e}")))?;
    Ok(Some(state))
}

/// Persists [`ReceiveSessionState`] atomically via a sibling temporary file and rename.
pub fn save_session_state(path: &Path, state: &ReceiveSessionState) -> Result<()> {
    let previous = checkpoint_identity(path)?;
    if let Some(existing) = load_session_state(path)? {
        if existing.session_id != state.session_id {
            return Err(FfError::DestinationExists);
        }
    }
    write_checkpoint(path, state, previous.as_ref()).map(|_| ())
}

fn checkpoint_identity(path: &Path) -> Result<Option<Identity>> {
    match fs::symlink_metadata(path) {
        Ok(m) if m.is_file() => Ok(Some(Identity::of(path)?)),
        Ok(_) => Err(FfError::invalid("the progress file must be a regular file")),
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(None),
        Err(e) => Err(e.into()),
    }
}

/// Publish a new list without replacing an earlier list or one of its own inputs.
pub fn save_new_manifest(path: &Path, manifest: &TransferManifest) -> Result<()> {
    validate_manifest(manifest)?;
    write_json(path, manifest, None).map(|_| ())
}

fn write_checkpoint(path: &Path, state: &ReceiveSessionState, previous: Option<&Identity>) -> Result<Identity> {
    write_json(path, state, previous)
}

fn write_json(path: &Path, value: &impl Serialize, previous: Option<&Identity>) -> Result<Identity> {
    let parent = match path.parent() {
        Some(p) if !p.as_os_str().is_empty() => p,
        _ => Path::new("."),
    };
    fs::create_dir_all(parent)?;
    let staged = Staged(parent.join(staged_name()));
    let mut out = OpenOptions::new().write(true).create_new(true).open(&staged.0)?;
    {
        let mut writer = io::BufWriter::new(&mut out);
        serde_json::to_writer_pretty(&mut writer, value)
            .map_err(|e| FfError::invalid(format!("transfer file: {e}")))?;
        writer.flush()?;
    }
    out.sync_all()?;
    drop(out);
    let saved = Identity::of(&staged.0)?;
    if let Some(expected) = previous {
        if checkpoint_identity(path)?.as_ref() != Some(expected) {
            return Err(FfError::InputChanged);
        }
        fs::rename(&staged.0, path)?;
        sync_dir(parent);
    } else if let Some(name) = path.file_name().and_then(OsStr::to_str) {
        place(&staged.0, parent, name, Conflict::Ask)?;
    } else {
        fs::hard_link(&staged.0, path)?;
        sync_dir(parent);
    }
    Ok(saved)
}

fn canonical_dir(path: &Path) -> Result<PathBuf> {
    let meta = fs::metadata(path)?;
    if !meta.is_dir() {
        return Err(FfError::invalid("transfer root must be an existing folder"));
    }
    Ok(fs::canonicalize(path)?)
}

fn walk_directory(
    canonical_root: &Path,
    rel_dir: &Path,
    depth: usize,
    out: &mut BTreeMap<String, PathBuf>,
) -> Result<()> {
    if depth > MAX_DEPTH {
        return Err(FfError::invalid("folder nesting exceeds the transfer depth limit"));
    }
    let dir_path = if rel_dir.as_os_str().is_empty() {
        canonical_root.to_path_buf()
    } else {
        canonical_root.join(rel_dir)
    };
    let mut children = Vec::new();
    for entry in fs::read_dir(&dir_path)? {
        children.push(entry?);
    }
    children.sort_by_key(|e| e.file_name());

    for entry in children {
        let name = entry.file_name();
        let child_rel = if rel_dir.as_os_str().is_empty() {
            PathBuf::from(&name)
        } else {
            rel_dir.join(&name)
        };
        let kind = entry.file_type()?;
        if kind.is_symlink() {
            return Err(FfError::invalid(
                "symbolic links are not allowed in a transfer manifest",
            ));
        }
        if kind.is_dir() {
            walk_directory(canonical_root, &child_rel, depth + 1, out)?;
        } else if kind.is_file() {
            let key = normalized_rel_string(&child_rel)?;
            if out.len() >= MAX_FILES && !out.contains_key(&key) {
                return Err(FfError::invalid("transfer manifest exceeds the maximum file limit"));
            }
            out.insert(key, child_rel);
        }
    }
    Ok(())
}

fn normalize_selected_path(root: &Path, canonical_root: &Path, selected: &Path) -> Result<PathBuf> {
    if selected.components().any(|c| matches!(c, Component::ParentDir)) {
        return Err(FfError::invalid(
            "selected path cannot traverse above the transfer root",
        ));
    }
    let stripped = if selected.is_absolute() {
        selected
            .strip_prefix(canonical_root)
            .or_else(|_| selected.strip_prefix(root))
            .map_err(|_| FfError::invalid("selected path is outside the transfer root"))?
    } else {
        selected
    };
    let mut clean = PathBuf::new();
    for comp in stripped.components() {
        match comp {
            Component::Normal(part) => {
                let s = part
                    .to_str()
                    .ok_or_else(|| FfError::invalid("selected path contains non-UTF-8 characters"))?;
                if s.contains('\\') || s.contains('\0') {
                    return Err(FfError::invalid("selected path contains invalid characters"));
                }
                clean.push(part);
            }
            Component::CurDir => {}
            _ => return Err(FfError::invalid("selected path escapes the transfer root")),
        }
    }
    if clean.as_os_str().is_empty() {
        return Err(FfError::invalid("selected path cannot be empty"));
    }
    if clean.components().count() > MAX_DEPTH {
        return Err(FfError::invalid("selected path exceeds the transfer depth limit"));
    }
    Ok(clean)
}

fn normalized_rel_string(rel: &Path) -> Result<String> {
    let mut parts = Vec::new();
    for comp in rel.components() {
        match comp {
            Component::Normal(part) => {
                let s = part
                    .to_str()
                    .ok_or_else(|| FfError::invalid("path contains non-UTF-8 characters"))?;
                if s.is_empty() || s == "." || s == ".." || s.contains('/') || s.contains('\\') || s.contains('\0') {
                    return Err(FfError::invalid("path contains unsafe segments"));
                }
                parts.push(s);
            }
            _ => {
                return Err(FfError::invalid(
                    "relative path must contain plain folder and file names",
                ))
            }
        }
    }
    if parts.is_empty() {
        return Err(FfError::invalid("relative path cannot be empty"));
    }
    if parts.len() > MAX_DEPTH {
        return Err(FfError::invalid("relative path exceeds the transfer depth limit"));
    }
    Ok(parts.join("/"))
}

fn validate_relative_path(rel: &str) -> Result<PathBuf> {
    if rel.is_empty() || rel.starts_with('/') || rel.ends_with('/') || rel.contains('\\') || rel.contains('\0') {
        return Err(FfError::invalid("manifest contains an invalid relative path"));
    }
    let mut out = PathBuf::new();
    let mut depth = 0usize;
    for segment in rel.split('/') {
        if segment.is_empty() || segment == "." || segment == ".." {
            return Err(FfError::invalid("manifest contains path traversal or empty segments"));
        }
        let mut comps = Path::new(segment).components();
        match (comps.next(), comps.next()) {
            (Some(Component::Normal(n)), None) if n == OsStr::new(segment) => {}
            _ => return Err(FfError::invalid("manifest contains an unsafe path segment")),
        }
        depth += 1;
        if depth > MAX_DEPTH {
            return Err(FfError::invalid("manifest path exceeds the transfer depth limit"));
        }
        out.push(segment);
    }
    Ok(out)
}

/// Refuses a list that this version can't follow safely: its size, its names and its checksums.
pub fn validate_manifest(manifest: &TransferManifest) -> Result<()> {
    if manifest.version != MANIFEST_VERSION {
        return Err(FfError::invalid("unsupported transfer manifest version"));
    }
    if manifest.session_id.is_empty()
        || manifest.session_id.len() > 128
        || manifest.session_id.chars().any(|c| c.is_control())
    {
        return Err(FfError::invalid("manifest session identifier is invalid"));
    }
    if manifest.entries.len() > MAX_FILES {
        return Err(FfError::invalid("manifest exceeds the maximum file limit"));
    }
    if manifest.total_files != manifest.entries.len() {
        return Err(FfError::invalid("manifest file count does not match its entries"));
    }

    let mut seen = BTreeSet::new();
    let mut portable = BTreeSet::new();
    let mut total_bytes = 0u64;
    for entry in &manifest.entries {
        validate_relative_path(&entry.relative_path)?;
        if !seen.insert(entry.relative_path.as_str()) {
            return Err(FfError::invalid("manifest contains duplicate relative paths"));
        }
        if !portable.insert(fold::rel_key(&entry.relative_path)) {
            return Err(FfError::invalid(
                "manifest contains paths that differ only by letter case or Unicode form",
            ));
        }
        if entry.sha256.len() != 64 || !entry.sha256.bytes().all(|b| b.is_ascii_hexdigit()) {
            return Err(FfError::invalid("manifest contains a malformed SHA-256 digest"));
        }
        total_bytes = total_bytes
            .checked_add(entry.bytes)
            .ok_or_else(|| FfError::invalid("manifest total byte count overflows"))?;
    }
    for key in &portable {
        for (idx, _) in key.match_indices('/') {
            let prefix = &key[..idx];
            if portable.contains(prefix) {
                return Err(FfError::invalid("manifest uses one name as both a file and a folder"));
            }
        }
    }
    if total_bytes != manifest.total_bytes {
        return Err(FfError::invalid("manifest total bytes do not match its entries"));
    }
    Ok(())
}

fn validate_session_state(state: &ReceiveSessionState, manifest: &TransferManifest) -> Result<()> {
    // The first version did not say which folder its files were in, so nothing in it is relied on.
    if !(1..=SESSION_STATE_VERSION).contains(&state.version) {
        return Err(FfError::invalid("unsupported receive session state version"));
    }
    if state.session_id != manifest.session_id {
        return Err(FfError::invalid(
            "receive session state belongs to a different transfer manifest",
        ));
    }
    Ok(())
}

/// The canonical form of a path whose last folders do not exist.
fn resolved(path: &Path) -> PathBuf {
    let whole = std::path::absolute(path).unwrap_or_else(|_| path.to_path_buf());
    for above in whole.ancestors() {
        if let (Ok(real), Ok(rest)) = (fs::canonicalize(above), whole.strip_prefix(above)) {
            return real.join(rest);
        }
    }
    whole
}

fn destination_key(canonical_dest: &Path) -> String {
    canonical_dest.to_string_lossy().into_owned()
}

/// Where the copy of `entry` is in `canonical_dest`, if a file that is there now has the size and
/// checksum the manifest gives: at the name it was saved under, or else at its own. Saved progress
/// only says where to look, so a run without it finds the same copies.
fn verified_copy(
    state: Option<&ReceiveSessionState>,
    canonical_dest: &Path,
    entry: &TransferManifestEntry,
    cancel: Option<&dyn Fn() -> bool>,
) -> Option<String> {
    let noted = state
        .and_then(|s| s.destinations.get(&destination_key(canonical_dest)))
        .and_then(|d| d.get(&entry.relative_path));
    let destination = Root::new(canonical_dest).ok()?;
    let expected = entry.sha256.to_ascii_lowercase();
    noted
        .filter(|name| **name != entry.relative_path)
        .into_iter()
        .chain([&entry.relative_path])
        .find(|name| {
            validate_relative_path(name).is_ok_and(|rel| {
                if !resolve_existing_no_symlink(canonical_dest, &rel)
                    .is_ok_and(|p| fs::symlink_metadata(p).is_ok_and(|m| m.is_file() && m.len() == entry.bytes))
                {
                    return false;
                }
                verify_saved(&destination, &rel, &expected, &mut |_| {
                    if cancel.is_some_and(|stop| stop()) {
                        Err(FfError::Cancelled)
                    } else {
                        Ok(())
                    }
                })
                .is_ok_and(|identity| identity.len == entry.bytes)
            })
        })
        .cloned()
}

fn resolve_existing_no_symlink(canonical_root: &Path, rel: &Path) -> Result<PathBuf> {
    let mut current = canonical_root.to_path_buf();
    for comp in rel.components() {
        let Component::Normal(name) = comp else {
            return Err(FfError::invalid("relative path escapes the transfer root"));
        };
        current.push(name);
        let meta = fs::symlink_metadata(&current)?;
        if meta.file_type().is_symlink() {
            return Err(FfError::invalid(
                "symbolic links are not allowed in a transfer manifest",
            ));
        }
    }
    let resolved = fs::canonicalize(&current)?;
    if !resolved.starts_with(canonical_root) {
        return Err(FfError::invalid("resolved path escapes the transfer root"));
    }
    Ok(current)
}

fn open_file_no_symlink(canonical_root: &Path, rel: &Path) -> Result<File> {
    let path = resolve_existing_no_symlink(canonical_root, rel)?;
    let mut opts = OpenOptions::new();
    opts.read(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        opts.custom_flags(libc::O_NOFOLLOW);
    }
    let file = opts.open(&path)?;
    if !file.metadata()?.is_file() {
        return Err(FfError::invalid("path is not a regular file"));
    }
    Ok(file)
}

fn ensure_dir_no_symlink(canonical_root: &Path, rel_dir: &Path) -> Result<PathBuf> {
    let mut current = canonical_root.to_path_buf();
    for comp in rel_dir.components() {
        let Component::Normal(name) = comp else {
            return Err(FfError::invalid("destination path escapes the destination root"));
        };
        current.push(name);
        match fs::symlink_metadata(&current) {
            Ok(m) if m.file_type().is_symlink() => {
                return Err(FfError::invalid("symbolic link stands in the destination path"));
            }
            Ok(m) if m.is_dir() => {}
            Ok(_) => {
                return Err(FfError::invalid("a file stands where a destination folder is needed"));
            }
            Err(e) if e.kind() == io::ErrorKind::NotFound => {
                fs::create_dir(&current)?;
                sync_dir(current.parent().unwrap_or(canonical_root));
            }
            Err(e) => return Err(e.into()),
        }
    }
    Ok(current)
}

enum DestProbe {
    Free,
    ExistingFile,
    ExistingNonFile(String),
    Blocked(String),
}

fn probe_destination(canonical_dest: &Path, rel: &Path) -> DestProbe {
    let mut current = canonical_dest.to_path_buf();
    let components: Vec<_> = rel.components().collect();
    let Some((last, parents)) = components.split_last() else {
        return DestProbe::Blocked("relative path cannot be empty".into());
    };

    for comp in parents {
        let Component::Normal(name) = comp else {
            return DestProbe::Blocked("destination path escapes the destination root".into());
        };
        current.push(name);
        match fs::symlink_metadata(&current) {
            Ok(m) if m.file_type().is_symlink() => {
                return DestProbe::Blocked("symbolic link stands in the destination path".into());
            }
            Ok(m) if m.is_dir() => {}
            Ok(_) => {
                return DestProbe::Blocked("a file stands where a destination folder is needed".into());
            }
            Err(e) if e.kind() == io::ErrorKind::NotFound => return DestProbe::Free,
            Err(e) => return DestProbe::Blocked(e.kind().to_string()),
        }
    }

    let Component::Normal(file_name) = last else {
        return DestProbe::Blocked("destination file name is invalid".into());
    };
    current.push(file_name);
    match fs::symlink_metadata(&current) {
        Ok(m) if m.file_type().is_symlink() => DestProbe::ExistingNonFile("destination path is a symbolic link".into()),
        Ok(m) if m.is_file() => DestProbe::ExistingFile,
        Ok(_) => DestProbe::ExistingNonFile("destination path is a folder or special file".into()),
        Err(e) if e.kind() == io::ErrorKind::NotFound => DestProbe::Free,
        Err(e) => DestProbe::Blocked(e.kind().to_string()),
    }
}

fn next_numbered_relative(canonical_dest: &Path, rel: &Path) -> Result<String> {
    let parent_rel = rel.parent().unwrap_or_else(|| Path::new(""));
    let file_name = rel
        .file_name()
        .and_then(OsStr::to_str)
        .ok_or_else(|| FfError::invalid("file name is not valid UTF-8"))?;
    let parent_abs = if parent_rel.as_os_str().is_empty() {
        canonical_dest.to_path_buf()
    } else {
        canonical_dest.join(parent_rel)
    };
    let existing: BTreeSet<String> = fs::read_dir(&parent_abs)
        .into_iter()
        .flatten()
        .flatten()
        .map(|entry| fold::component_key(&entry.file_name()))
        .collect();
    for k in 2..MAX_KEEP_BOTH_ATTEMPTS {
        let candidate_name = numbered(file_name, k);
        if !existing.contains(&fold::key(&candidate_name))
            && parent_abs.join(&candidate_name).symlink_metadata().is_err()
        {
            let candidate_rel = if parent_rel.as_os_str().is_empty() {
                PathBuf::from(candidate_name)
            } else {
                parent_rel.join(candidate_name)
            };
            return normalized_rel_string(&candidate_rel);
        }
    }
    Err(FfError::DestinationExists)
}

enum SourceCheck {
    Matches,
    Changed(String),
    Cancelled,
    Failed(String),
}

fn verify_source_entry(
    canonical_source: &Path,
    rel: &Path,
    expected_bytes: u64,
    expected_sha: &str,
    cancel: Option<&dyn Fn() -> bool>,
) -> SourceCheck {
    match open_source_verified(canonical_source, rel, expected_bytes, expected_sha, cancel) {
        OpenSourceResult::Verified(_) => SourceCheck::Matches,
        OpenSourceResult::Changed(reason) => SourceCheck::Changed(reason),
        OpenSourceResult::Cancelled => SourceCheck::Cancelled,
        OpenSourceResult::Failed(reason) => SourceCheck::Failed(reason),
    }
}

enum OpenSourceResult {
    Verified(File),
    Changed(String),
    Cancelled,
    Failed(String),
}

fn open_and_verify_source(
    canonical_source: &Path,
    rel: &Path,
    expected_bytes: u64,
    expected_sha: &str,
    cancel: &dyn Fn() -> bool,
) -> OpenSourceResult {
    open_source_verified(canonical_source, rel, expected_bytes, expected_sha, Some(cancel))
}

fn open_source_verified(
    canonical_source: &Path,
    rel: &Path,
    expected_bytes: u64,
    expected_sha: &str,
    cancel: Option<&dyn Fn() -> bool>,
) -> OpenSourceResult {
    let mut file = match open_file_no_symlink(canonical_source, rel) {
        Ok(f) => f,
        Err(FfError::Io { detail }) if detail == io::ErrorKind::NotFound.to_string() => {
            return OpenSourceResult::Changed("source file is missing after manifest creation".into());
        }
        Err(e) => return OpenSourceResult::Failed(e.to_string()),
    };

    let actual_len = match file.metadata() {
        Ok(m) if m.is_file() => m.len(),
        Ok(_) => return OpenSourceResult::Changed("source entry is no longer a regular file".into()),
        Err(e) => return OpenSourceResult::Failed(e.kind().to_string()),
    };
    if actual_len != expected_bytes {
        return OpenSourceResult::Changed("source file size changed after manifest creation".into());
    }

    let (digest, read_bytes) = match hash_file(&mut file, Some(expected_bytes), cancel) {
        Ok(res) => res,
        Err(FfError::Cancelled) => return OpenSourceResult::Cancelled,
        Err(FfError::InputChanged) => {
            return OpenSourceResult::Changed("source file changed while reading".into());
        }
        Err(e) => return OpenSourceResult::Failed(e.to_string()),
    };

    if read_bytes != expected_bytes || !hex(&digest).eq_ignore_ascii_case(expected_sha) {
        return OpenSourceResult::Changed("source file contents changed after manifest creation".into());
    }
    if let Err(e) = file.rewind() {
        return OpenSourceResult::Failed(e.kind().to_string());
    }
    OpenSourceResult::Verified(file)
}

enum StagedCopyResult {
    Verified(String),
    InputChanged(String),
    ChecksumMismatch(String),
    Cancelled,
    Failed(String),
}

fn copy_and_verify_staged(
    src: &mut File,
    staged_path: &Path,
    expected_bytes: u64,
    expected_sha: &str,
    cancel: &dyn Fn() -> bool,
) -> StagedCopyResult {
    let mut out = match OpenOptions::new().write(true).create_new(true).open(staged_path) {
        Ok(f) => f,
        Err(e) => return StagedCopyResult::Failed(e.kind().to_string()),
    };

    let mut hasher = Sha256::new();
    let mut written = 0u64;
    let mut buf = vec![0u8; HASH_BUF_SIZE];

    loop {
        if written > 0 && cancel() {
            return StagedCopyResult::Cancelled;
        }
        let n = match src.read(&mut buf) {
            Ok(0) => break,
            Ok(k) => k,
            Err(e) => return StagedCopyResult::Failed(e.kind().to_string()),
        };
        written = written.saturating_add(n as u64);
        if written > expected_bytes {
            return StagedCopyResult::InputChanged("source file grew during transfer".into());
        }
        if let Err(e) = out.write_all(&buf[..n]) {
            return StagedCopyResult::Failed(FfError::from(e).to_string());
        }
        hasher.update(&buf[..n]);
    }

    let copy_digest: [u8; 32] = hasher.finalize().into();
    let copy_hex = hex(&copy_digest);
    if written != expected_bytes || !copy_hex.eq_ignore_ascii_case(expected_sha) {
        return StagedCopyResult::InputChanged("source file changed during transfer".into());
    }

    if let Err(e) = out.sync_all() {
        return StagedCopyResult::Failed(FfError::from(e).to_string());
    }
    drop(out);

    let mut readback = match File::open(staged_path) {
        Ok(f) => f,
        Err(e) => return StagedCopyResult::Failed(e.kind().to_string()),
    };
    let (readback_digest, readback_bytes) = match hash_file(&mut readback, Some(expected_bytes), Some(cancel)) {
        Ok(v) => v,
        Err(FfError::Cancelled) => return StagedCopyResult::Cancelled,
        Err(FfError::InputChanged) => {
            return StagedCopyResult::ChecksumMismatch("staged copy size mismatch on read-back".into());
        }
        Err(e) => return StagedCopyResult::Failed(e.to_string()),
    };

    let readback_hex = hex(&readback_digest);
    if readback_bytes != expected_bytes || !readback_hex.eq_ignore_ascii_case(expected_sha) {
        return StagedCopyResult::ChecksumMismatch("read-back SHA-256 of staged copy does not match manifest".into());
    }

    StagedCopyResult::Verified(readback_hex)
}

fn hash_file(file: &mut File, max_bytes: Option<u64>, cancel: Option<&dyn Fn() -> bool>) -> Result<([u8; 32], u64)> {
    let mut hasher = Sha256::new();
    let mut total = 0u64;
    let mut buf = vec![0u8; HASH_BUF_SIZE];
    loop {
        if total > 0 && cancel.is_some_and(|f| f()) {
            return Err(FfError::Cancelled);
        }
        let n = file.read(&mut buf)?;
        if n == 0 {
            return Ok((hasher.finalize().into(), total));
        }
        total = total.saturating_add(n as u64);
        if max_bytes.is_some_and(|limit| total > limit) {
            return Err(FfError::InputChanged);
        }
        hasher.update(&buf[..n]);
    }
}

fn hex(bytes: &[u8; 32]) -> String {
    let mut out = String::with_capacity(64);
    for b in bytes {
        use std::fmt::Write as _;
        let _ = write!(&mut out, "{b:02x}");
    }
    out
}

fn system_time_parts(t: Option<SystemTime>) -> (Option<i64>, Option<u32>) {
    let Some(t) = t else {
        return (None, None);
    };
    match t.duration_since(UNIX_EPOCH) {
        Ok(d) => match i64::try_from(d.as_secs()) {
            Ok(secs) => (Some(secs), Some(d.subsec_nanos())),
            Err(_) => (None, None),
        },
        Err(e) => {
            let d = e.duration();
            let Ok(secs) = i64::try_from(d.as_secs()) else {
                return (None, None);
            };
            if d.subsec_nanos() == 0 {
                (Some(-secs), Some(0))
            } else {
                (Some(-secs - 1), Some(1_000_000_000 - d.subsec_nanos()))
            }
        }
    }
}

fn sync_dir(_dir: &Path) {
    #[cfg(unix)]
    if let Ok(d) = File::open(_dir) {
        let _ = d.sync_all();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::tempdir;

    #[test]
    fn interrupted_transfer_resumes_without_duplicating_verified_item() {
        let src = tempdir().unwrap();
        let dst = tempdir().unwrap();
        let state_dir = tempdir().unwrap();
        let state_path = state_dir.path().join("receive-state.json");

        fs::write(src.path().join("alpha.txt"), b"first file payload").unwrap();
        fs::create_dir_all(src.path().join("nested")).unwrap();
        fs::write(src.path().join("nested/beta.bin"), b"second file payload").unwrap();
        fs::write(src.path().join("nested/gamma.txt"), b"third file payload").unwrap();

        let manifest = build_send_manifest(src.path(), None).unwrap();
        assert_eq!(manifest.total_files, 3);
        assert_eq!(
            manifest.total_bytes,
            ("first file payload".len() + "second file payload".len() + "third file payload".len()) as u64
        );

        // Cancel after the first file finishes so the session is interrupted mid-transfer.
        let first = execute_receive_session(
            &manifest,
            src.path(),
            dst.path(),
            &state_path,
            ReceiveConflictPolicy::KeepBoth,
            &|| dst.path().join("alpha.txt").exists(),
        )
        .unwrap();

        assert!(first.cancelled);
        assert_eq!(first.copied_files, 1);
        assert_eq!(first.already_verified_files, 0);
        assert_eq!(first.items[0].state, ReceiveItemState::VerifiedCopied);
        assert_eq!(first.items[1].state, ReceiveItemState::Pending);

        let saved_state = load_session_state(&state_path).unwrap().unwrap();
        let here = saved_state.destinations.values().next().unwrap();
        assert_eq!(here.len(), 1);
        assert!(here.contains_key("alpha.txt"));

        // Resume with KeepBoth: already verified alpha.txt must NOT be copied again as alpha (2).txt.
        let resumed = execute_receive_session(
            &manifest,
            src.path(),
            dst.path(),
            &state_path,
            ReceiveConflictPolicy::KeepBoth,
            &|| false,
        )
        .unwrap();

        assert!(!resumed.cancelled);
        assert_eq!(resumed.already_verified_files, 1);
        assert_eq!(resumed.copied_files, 2);
        assert_eq!(resumed.items[0].state, ReceiveItemState::AlreadyVerified);
        assert_eq!(resumed.items[1].state, ReceiveItemState::VerifiedCopied);
        assert_eq!(resumed.items[2].state, ReceiveItemState::VerifiedCopied);

        assert_eq!(fs::read(dst.path().join("alpha.txt")).unwrap(), b"first file payload");
        assert!(!dst.path().join("alpha (2).txt").exists());
        assert_eq!(
            fs::read(dst.path().join("nested/beta.bin")).unwrap(),
            b"second file payload"
        );
        assert_eq!(
            fs::read(dst.path().join("nested/gamma.txt")).unwrap(),
            b"third file payload"
        );
    }

    #[test]
    fn changed_input_after_manifest_triggers_review() {
        let src = tempdir().unwrap();
        let dst = tempdir().unwrap();
        let state_dir = tempdir().unwrap();
        let state_path = state_dir.path().join("receive-state.json");

        fs::write(src.path().join("report.txt"), b"original-content").unwrap();
        fs::write(src.path().join("unchanged.txt"), b"stays-the-same").unwrap();

        let manifest = build_send_manifest(src.path(), None).unwrap();

        // Replace with equal-length altered bytes after manifest creation.
        fs::write(src.path().join("report.txt"), b"tampered-content").unwrap();

        let plan = review_receive_plan(&manifest, src.path(), dst.path(), None, ReceiveConflictPolicy::Review).unwrap();
        assert_eq!(plan.review_required_files, 1);
        assert_eq!(plan.pending_files, 1);
        assert_eq!(
            plan.items
                .iter()
                .find(|i| i.relative_path == "report.txt")
                .unwrap()
                .state,
            ReceiveItemState::InputChangedReview
        );

        let report = execute_receive_session(
            &manifest,
            src.path(),
            dst.path(),
            &state_path,
            ReceiveConflictPolicy::Review,
            &|| false,
        )
        .unwrap();

        assert_eq!(report.review_required_files, 1);
        assert_eq!(report.copied_files, 1);
        assert_eq!(
            report
                .items
                .iter()
                .find(|i| i.relative_path == "report.txt")
                .unwrap()
                .state,
            ReceiveItemState::InputChangedReview
        );
        assert!(!dst.path().join("report.txt").exists());
        assert_eq!(fs::read(dst.path().join("unchanged.txt")).unwrap(), b"stays-the-same");
    }

    #[test]
    fn destination_conflict_respects_review_and_keep_both_policies() {
        let src = tempdir().unwrap();
        let dst = tempdir().unwrap();
        let state_dir = tempdir().unwrap();
        let state_path = state_dir.path().join("receive-state.json");

        fs::write(src.path().join("invoice.pdf"), b"incoming-pdf-bytes").unwrap();
        fs::write(dst.path().join("invoice.pdf"), b"existing-pdf-bytes").unwrap();

        let manifest = build_send_manifest(src.path(), None).unwrap();

        let review_plan =
            review_receive_plan(&manifest, src.path(), dst.path(), None, ReceiveConflictPolicy::Review).unwrap();
        assert_eq!(review_plan.conflict_files, 1);
        assert_eq!(review_plan.items[0].state, ReceiveItemState::DestinationConflict);

        let review_run = execute_receive_session(
            &manifest,
            src.path(),
            dst.path(),
            &state_path,
            ReceiveConflictPolicy::Review,
            &|| false,
        )
        .unwrap();
        assert_eq!(review_run.conflict_files, 1);
        assert_eq!(review_run.copied_files, 0);
        assert_eq!(review_run.items[0].state, ReceiveItemState::DestinationConflict);
        assert_eq!(fs::read(dst.path().join("invoice.pdf")).unwrap(), b"existing-pdf-bytes");
        assert!(!dst.path().join("invoice (2).pdf").exists());

        let keep_both_plan =
            review_receive_plan(&manifest, src.path(), dst.path(), None, ReceiveConflictPolicy::KeepBoth).unwrap();
        assert_eq!(keep_both_plan.pending_files, 1);
        assert_eq!(keep_both_plan.items[0].state, ReceiveItemState::Pending);
        assert_eq!(
            keep_both_plan.items[0].destination_path.as_deref(),
            Some("invoice (2).pdf")
        );

        let keep_both_run = execute_receive_session(
            &manifest,
            src.path(),
            dst.path(),
            &state_path,
            ReceiveConflictPolicy::KeepBoth,
            &|| false,
        )
        .unwrap();
        assert_eq!(keep_both_run.copied_files, 1);
        assert_eq!(keep_both_run.items[0].state, ReceiveItemState::VerifiedCopied);
        assert_eq!(
            keep_both_run.items[0].saved_relative_path.as_deref(),
            Some("invoice (2).pdf")
        );
        assert_eq!(fs::read(dst.path().join("invoice.pdf")).unwrap(), b"existing-pdf-bytes");
        assert_eq!(
            fs::read(dst.path().join("invoice (2).pdf")).unwrap(),
            b"incoming-pdf-bytes"
        );
    }

    #[test]
    fn a_copy_counts_as_verified_only_while_the_file_in_this_folder_still_matches() {
        let src = tempdir().unwrap();
        let first = tempdir().unwrap();
        let other = tempdir().unwrap();
        let state_dir = tempdir().unwrap();
        let state = state_dir.path().join("receive-state.json");
        fs::write(src.path().join("alpha.txt"), b"first file payload").unwrap();
        let manifest = build_send_manifest(src.path(), None).unwrap();
        let receive = |dest: &Path, policy| {
            execute_receive_session(&manifest, src.path(), dest, &state, policy, &|| false).unwrap()
        };
        let preview = |dest: &Path| {
            let seen = load_session_state(&state).unwrap();
            let policy = ReceiveConflictPolicy::Review;
            review_receive_plan(&manifest, src.path(), dest, seen.as_ref(), policy).unwrap()
        };
        assert_eq!(receive(first.path(), ReceiveConflictPolicy::Review).copied_files, 1);
        assert_eq!(preview(first.path()).already_verified_files, 1);

        // Another folder starts from nothing, in the preview and in the copy.
        assert_eq!(preview(other.path()).pending_files, 1);
        let there = receive(other.path(), ReceiveConflictPolicy::Review);
        assert_eq!((there.copied_files, there.already_verified_files), (1, 0));
        assert_eq!(fs::read(other.path().join("alpha.txt")).unwrap(), b"first file payload");

        // What was saved in the first folder is still known there, and read again.
        let again = receive(first.path(), ReceiveConflictPolicy::Review);
        assert_eq!((again.copied_files, again.already_verified_files), (0, 1));

        // Same length, different bytes.
        fs::write(first.path().join("alpha.txt"), b"first file PAYLOAD").unwrap();
        assert_eq!(preview(first.path()).conflict_files, 1);
        let altered = receive(first.path(), ReceiveConflictPolicy::Review);
        assert_eq!((altered.conflict_files, altered.already_verified_files), (1, 0));

        fs::remove_file(first.path().join("alpha.txt")).unwrap();
        assert_eq!(preview(first.path()).pending_files, 1);
        assert_eq!(receive(first.path(), ReceiveConflictPolicy::Review).copied_files, 1);

        // A second copy kept beside another file is found again under its own name.
        fs::write(first.path().join("alpha.txt"), b"somebody else's words").unwrap();
        assert_eq!(receive(first.path(), ReceiveConflictPolicy::KeepBoth).copied_files, 1);
        let kept = receive(first.path(), ReceiveConflictPolicy::KeepBoth);
        assert_eq!(kept.already_verified_files, 1);
        assert_eq!(kept.items[0].saved_relative_path.as_deref(), Some("alpha (2).txt"));
        assert!(!first.path().join("alpha (3).txt").exists());
    }

    #[test]
    fn progress_that_does_not_name_a_folder_verifies_nothing() {
        let src = tempdir().unwrap();
        let empty = tempdir().unwrap();
        let state_dir = tempdir().unwrap();
        let state = state_dir.path().join("receive-state.json");
        fs::write(src.path().join("alpha.txt"), b"first file payload").unwrap();
        let manifest = build_send_manifest(src.path(), None).unwrap();
        let old = serde_json::json!({
            "version": 1,
            "sessionId": manifest.session_id,
            "completed": { "alpha.txt": manifest.entries[0].sha256 },
        });
        fs::write(&state, old.to_string()).unwrap();
        let run = execute_receive_session(
            &manifest,
            src.path(),
            empty.path(),
            &state,
            ReceiveConflictPolicy::Review,
            &|| false,
        )
        .unwrap();
        assert_eq!((run.copied_files, run.already_verified_files), (1, 0));
        assert_eq!(
            load_session_state(&state).unwrap().unwrap().version,
            SESSION_STATE_VERSION
        );
    }

    #[test]
    fn copies_made_before_are_found_without_any_saved_progress() {
        let (t, manifest) = one_file(b"the bytes");
        let (src, dst) = (t.path().join("src"), t.path().join("dst"));
        fs::write(dst.join("alpha.bin"), b"the bytes").unwrap();
        for policy in [ReceiveConflictPolicy::Review, ReceiveConflictPolicy::KeepBoth] {
            let plan = review_receive_plan(&manifest, &src, &dst, None, policy).unwrap();
            assert_eq!(
                (plan.already_verified_files, plan.conflict_files, plan.pending_files),
                (1, 0, 0)
            );
            let run = execute_receive_session(&manifest, &src, &dst, &t.path().join("state.json"), policy, &|| false);
            let run = run.unwrap();
            assert_eq!(
                (run.already_verified_files, run.copied_files, run.conflict_files),
                (1, 0, 0)
            );
        }
        assert_eq!(fs::read_dir(&dst).unwrap().count(), 1);
        // A folder that was received can be checked against its list, as source and destination.
        let checked = review_receive_plan(&manifest, &dst, &dst, None, ReceiveConflictPolicy::Review).unwrap();
        assert_eq!(checked.already_verified_files, 1);
    }

    /// One source file, its manifest, and a place for the saved progress.
    #[test]
    fn writing_a_manifest_never_overwrites_its_inputs_or_an_existing_list() {
        let (t, manifest) = one_file(b"original");
        let input = t.path().join("src/alpha.bin");
        assert_eq!(save_new_manifest(&input, &manifest), Err(FfError::DestinationExists));
        assert_eq!(fs::read(input).unwrap(), b"original");
        let list = t.path().join("list.json");
        save_new_manifest(&list, &manifest).unwrap();
        let decoded: TransferManifest = serde_json::from_slice(&fs::read(&list).unwrap()).unwrap();
        assert_eq!(decoded, manifest);
        assert_eq!(save_new_manifest(&list, &manifest), Err(FfError::DestinationExists));
    }

    #[test]
    fn progress_cannot_overwrite_a_transfer_or_its_numbered_copy() {
        let (t, manifest) = one_file(b"incoming");
        let (src, dst) = (t.path().join("src"), t.path().join("dst"));
        let receive = |path: &Path, policy| execute_receive_session(&manifest, &src, &dst, path, policy, &|| false);
        let target = dst.join("alpha.bin");
        assert!(receive(&target, ReceiveConflictPolicy::Review).is_err());
        assert!(receive(&dst.join("ALPHA.bin"), ReceiveConflictPolicy::Review).is_err());
        assert_eq!(fs::read_dir(&dst).unwrap().count(), 0);
        assert!(!target.exists());
        fs::write(&target, b"old").unwrap();
        let state = dst.join("alpha (2).bin");
        let report = receive(&state, ReceiveConflictPolicy::KeepBoth).unwrap();
        assert_eq!(report.copied_files, 1);
        assert_eq!(fs::read(&target).unwrap(), b"old");
        assert_eq!(fs::read(dst.join("alpha (3).bin")).unwrap(), b"incoming");
        assert_eq!(fs::read(src.join("alpha.bin")).unwrap(), b"incoming");
        assert_eq!(
            receive(&state, ReceiveConflictPolicy::KeepBoth)
                .unwrap()
                .already_verified_files,
            1
        );
    }

    #[test]
    fn a_new_or_changed_file_is_never_replaced_by_transfer_progress() {
        let t = tempdir().unwrap();
        let path = t.path().join("state");
        let state = ReceiveSessionState {
            version: SESSION_STATE_VERSION,
            session_id: "abc".into(),
            destinations: BTreeMap::new(),
        };
        let previous = write_checkpoint(&path, &state, None).unwrap();
        fs::write(&path, b"unexpected").unwrap();
        assert!(write_checkpoint(&path, &state, None).is_err());
        assert!(write_checkpoint(&path, &state, Some(&previous)).is_err());
        assert_eq!(fs::read(&path).unwrap(), b"unexpected");
    }

    fn one_file(bytes: &[u8]) -> (tempfile::TempDir, TransferManifest) {
        let t = tempdir().unwrap();
        fs::create_dir(t.path().join("src")).unwrap();
        fs::create_dir(t.path().join("dst")).unwrap();
        fs::write(t.path().join("src/alpha.bin"), bytes).unwrap();
        let manifest = build_send_manifest(&t.path().join("src"), None).unwrap();
        (t, manifest)
    }

    fn into(
        t: &tempfile::TempDir,
        manifest: &TransferManifest,
        dest: &str,
        cancel: &dyn Fn() -> bool,
    ) -> Result<ReceiveReport> {
        execute_receive_session(
            manifest,
            &t.path().join("src"),
            &t.path().join(dest),
            &t.path().join("state.json"),
            ReceiveConflictPolicy::Review,
            cancel,
        )
    }

    #[test]
    fn stopping_while_a_copy_is_read_again_claims_nothing() {
        let (t, manifest) = one_file(&vec![7; 3 * HASH_BUF_SIZE]);
        assert_eq!(into(&t, &manifest, "dst", &|| false).unwrap().copied_files, 1);
        let calls = std::cell::Cell::new(0);
        let stopped = into(&t, &manifest, "dst", &|| {
            calls.set(calls.get() + 1);
            calls.get() > 1
        })
        .unwrap();
        assert!(stopped.cancelled);
        assert_eq!((stopped.already_verified_files, stopped.copied_files), (0, 0));
        assert_eq!(stopped.items[0].state, ReceiveItemState::Pending);
        assert_eq!(into(&t, &manifest, "dst", &|| false).unwrap().already_verified_files, 1);
    }

    #[test]
    fn a_destination_that_is_gone_or_replaced_is_noticed() {
        let (t, manifest) = one_file(b"payload");
        assert_eq!(into(&t, &manifest, "dst", &|| false).unwrap().copied_files, 1);

        // Gone, as when a drive is taken out: nothing is made in its place.
        fs::rename(t.path().join("dst"), t.path().join("away")).unwrap();
        let err = into(&t, &manifest, "dst", &|| false).unwrap_err();
        assert!(matches!(err, FfError::InvalidRequest { .. }), "{err:?}");
        assert!(!t.path().join("dst").exists());

        // A file now stands where the folder was.
        fs::write(t.path().join("dst"), b"not a folder").unwrap();
        assert!(into(&t, &manifest, "dst", &|| false).is_err());
        fs::remove_file(t.path().join("dst")).unwrap();

        // A link to a folder that does hold the file is not followed.
        #[cfg(unix)]
        {
            std::os::unix::fs::symlink(t.path().join("away"), t.path().join("dst")).unwrap();
            assert!(into(&t, &manifest, "dst", &|| false).is_err());
            fs::remove_file(t.path().join("dst")).unwrap();
        }

        // Another folder under the same name holds nothing until the file is copied there.
        fs::create_dir(t.path().join("dst")).unwrap();
        let run = into(&t, &manifest, "dst", &|| false).unwrap();
        assert_eq!((run.copied_files, run.already_verified_files), (1, 0));

        // A folder never copied to is still made when it does not exist.
        assert_eq!(into(&t, &manifest, "new/place", &|| false).unwrap().copied_files, 1);
    }

    #[cfg(unix)]
    #[test]
    fn a_destination_that_may_not_be_written_reports_the_failure() {
        use std::os::unix::fs::PermissionsExt;
        let (t, manifest) = one_file(b"payload");
        let dst = t.path().join("dst");
        fs::set_permissions(&dst, fs::Permissions::from_mode(0o500)).unwrap();
        if fs::File::create(dst.join("probe")).is_ok() {
            eprintln!("not run: this account may write anywhere");
            return;
        }
        let run = into(&t, &manifest, "dst", &|| false);
        fs::set_permissions(&dst, fs::Permissions::from_mode(0o700)).unwrap();
        let run = run.unwrap();
        assert_eq!((run.failed_files, run.copied_files), (1, 0));
        assert_eq!(fs::read_dir(&dst).unwrap().count(), 0);
        assert_eq!(into(&t, &manifest, "dst", &|| false).unwrap().copied_files, 1);
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn a_full_destination_reports_the_failure_and_the_next_run_copies() {
        let (t, manifest) = one_file(&vec![7; 200 << 10]);
        let dst = t.path().join("dst");
        let at = std::ffi::CString::new(dst.to_str().unwrap()).unwrap();
        let kind = c"tmpfs".as_ptr();
        // SAFETY: all strings end with a zero byte and live until the call returns.
        let mounted = unsafe { libc::mount(kind, at.as_ptr(), kind, 0, c"size=256k".as_ptr().cast()) } == 0;
        if !mounted {
            eprintln!("not run: making a drive needs an administrator");
            return;
        }
        fs::write(dst.join("fill"), vec![0; 128 << 10]).unwrap();
        let full = into(&t, &manifest, "dst", &|| false);
        let left: Vec<_> = fs::read_dir(&dst).unwrap().map(|e| e.unwrap().file_name()).collect();
        fs::remove_file(dst.join("fill")).unwrap();
        let roomy = into(&t, &manifest, "dst", &|| false);
        // SAFETY: the path ends with a zero byte.
        unsafe { libc::umount(at.as_ptr()) };
        let full = full.unwrap();
        assert_eq!((full.failed_files, full.copied_files), (1, 0));
        assert_eq!(left, ["fill"], "nothing partial stays");
        assert_eq!(roomy.unwrap().copied_files, 1);
    }

    #[test]
    fn offline_replace_does_not_overwrite_new_work_during_staging() {
        for existing in [false, true] {
            let (t, manifest) = one_file(b"copy this");
            let dest = t.path().join("dst");
            let target = dest.join("alpha.bin");
            if existing {
                fs::write(&target, b"old").unwrap();
            }
            let run = execute_receive_session(
                &manifest,
                &t.path().join("src"),
                &dest,
                &t.path().join("state.json"),
                ReceiveConflictPolicy::Replace,
                &|| {
                    if fs::read_dir(&dest).unwrap().count() > usize::from(existing) {
                        fs::write(&target, b"new work").unwrap();
                    }
                    false
                },
            )
            .unwrap();
            assert_eq!(fs::read(&target).unwrap(), b"new work");
            assert_eq!((run.copied_files, run.conflict_files), (0, 1));
        }
    }

    #[test]
    fn offline_verification_rejects_a_disappearing_copy() {
        let (t, manifest) = one_file(b"original");
        let target = t.path().join("dst/alpha.bin");
        fs::write(&target, b"original").unwrap();
        let calls = std::cell::Cell::new(0);
        let report = into(&t, &manifest, "dst", &|| {
            calls.set(calls.get() + 1);
            if calls.get() == 2 {
                fs::remove_file(&target).unwrap();
            }
            false
        })
        .unwrap();
        assert_eq!(report.already_verified_files, 0);
        assert_eq!(fs::read(target).unwrap(), b"original");
    }

    fn manual_manifest(paths: &[&str]) -> TransferManifest {
        let entries: Vec<_> = paths
            .iter()
            .map(|path| TransferManifestEntry {
                relative_path: (*path).into(),
                bytes: 1,
                sha256: "ab".repeat(32),
                modified_secs: None,
                modified_nanos: None,
            })
            .collect();
        TransferManifest {
            version: MANIFEST_VERSION,
            session_id: "a".repeat(32),
            total_files: entries.len(),
            total_bytes: entries.len() as u64,
            entries,
        }
    }

    #[test]
    fn manifest_rejects_case_and_unicode_name_collisions() {
        for paths in [
            vec!["Report.txt", "report.txt"],
            vec!["caf\u{e9}.txt", "cafe\u{301}.txt"],
            vec!["folder", "folder/file.txt"],
        ] {
            let manifest = manual_manifest(&paths);
            assert!(validate_manifest(&manifest).is_err(), "{paths:?}");
        }
        assert!(validate_manifest(&manual_manifest(&["Dir/file.txt", "dir/other.txt"])).is_ok());
    }

    #[test]
    fn progress_path_is_reserved_in_its_unicode_form_too() {
        let t = tempdir().unwrap();
        let (src, dst) = (t.path().join("src"), t.path().join("dst"));
        fs::create_dir(&src).unwrap();
        fs::create_dir(&dst).unwrap();
        let manifest = manual_manifest(&["caf\u{e9}.bin"]);
        for name in ["caf\u{e9}.bin", "CAF\u{c9}.BIN", "cafe\u{301}.bin"] {
            assert!(
                check_session_path(&manifest, &src, &dst, &dst.join(name)).is_err(),
                "{name}"
            );
        }
        assert!(check_session_path(&manifest, &src, &dst, &dst.join("other.json")).is_ok());
    }
}
