//! Offline device transfer manifests, source-change review, destination conflict handling, and
//! resumable verified receive sessions.
//!
//! Nothing here follows symbolic links or touches the network. Every copied file is written to a
//! hidden temporary file, read back to verify its SHA-256 digest, renamed atomically into place,
//! and recorded in the session state file so an interrupted transfer resumes without duplicating
//! already verified items.
use crate::{
    names::numbered,
    publish::{place, staged_name, Outcome, Staged},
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
pub const SESSION_STATE_VERSION: u32 = 1;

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

/// Persistent progress for one receive session, mapping normalized relative paths to verified
/// SHA-256 digests.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ReceiveSessionState {
    pub version: u32,
    pub session_id: String,
    pub completed: BTreeMap<String, String>,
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

    Ok(TransferManifest {
        version: MANIFEST_VERSION,
        session_id: format!("{:032x}", rand::random::<u128>()),
        total_files: entries.len(),
        total_bytes,
        entries,
    })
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
    let mut pending_files = 0usize;
    let mut already_verified_files = 0usize;
    let mut review_required_files = 0usize;
    let mut conflict_files = 0usize;

    for entry in &manifest.entries {
        let rel = validate_relative_path(&entry.relative_path)?;
        let expected_sha = entry.sha256.to_ascii_lowercase();

        if is_completed_in_state(state, &entry.relative_path, &expected_sha) {
            already_verified_files += 1;
            items.push(ReceivePlanItem {
                relative_path: entry.relative_path.clone(),
                bytes: entry.bytes,
                expected_sha256: expected_sha,
                state: ReceiveItemState::AlreadyVerified,
                destination_path: Some(entry.relative_path.clone()),
                detail: Some("already verified in this session".into()),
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
        items,
    })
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
    validate_manifest(manifest)?;
    let canonical_source = canonical_dir(source_root)?;

    match fs::symlink_metadata(dest_root) {
        Ok(m) if m.file_type().is_symlink() => {
            return Err(FfError::invalid("destination root cannot be a symbolic link"));
        }
        Ok(m) if !m.is_dir() => return Err(FfError::invalid("destination path is not a folder")),
        Ok(_) => {}
        Err(e) if e.kind() == io::ErrorKind::NotFound => fs::create_dir_all(dest_root)?,
        Err(e) => return Err(e.into()),
    }
    let canonical_dest = fs::canonicalize(dest_root)?;
    if canonical_dest == canonical_source {
        return Err(FfError::invalid("destination folder cannot be the source folder"));
    }

    let mut state = match load_session_state(state_path)? {
        Some(existing) => {
            validate_session_state(&existing, manifest)?;
            existing
        }
        None => ReceiveSessionState {
            version: SESSION_STATE_VERSION,
            session_id: manifest.session_id.clone(),
            completed: BTreeMap::new(),
        },
    };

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

        if is_completed_in_state(Some(&state), &entry.relative_path, &expected_sha) {
            report.already_verified_files += 1;
            report.items.push(ReceiveItemReport {
                relative_path: entry.relative_path.clone(),
                bytes: entry.bytes,
                expected_sha256: expected_sha.clone(),
                verified_sha256: Some(expected_sha),
                state: ReceiveItemState::AlreadyVerified,
                saved_relative_path: None,
                detail: Some("already verified in this session".into()),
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
                ReceiveConflictPolicy::Review => Conflict::Ask,
                ReceiveConflictPolicy::Skip => Conflict::Skip,
                ReceiveConflictPolicy::KeepBoth => Conflict::Number,
                ReceiveConflictPolicy::Replace => Conflict::Replace,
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

        let staged = Staged(dest_dir.join(staged_name()));
        match copy_and_verify_staged(&mut src, &staged.0, entry.bytes, &expected_sha, cancel) {
            StagedCopyResult::Verified(verified_sha) => match place(&staged.0, &dest_dir, file_name, place_conflict) {
                Ok(Outcome::Saved(saved_path)) => {
                    let saved_rel = saved_path
                        .strip_prefix(&canonical_dest)
                        .ok()
                        .and_then(|p| normalized_rel_string(p).ok());
                    state
                        .completed
                        .insert(entry.relative_path.clone(), verified_sha.clone());
                    save_session_state(state_path, &state)?;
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
                        detail: Some("destination file appeared before commit; review required".into()),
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
    if let Ok(m) = fs::symlink_metadata(path) {
        if m.file_type().is_symlink() {
            return Err(FfError::invalid("session state path cannot be a symbolic link"));
        }
        if !m.is_file() {
            return Err(FfError::invalid("session state path is not a regular file"));
        }
    }
    let parent = match path.parent() {
        Some(p) if !p.as_os_str().is_empty() => p,
        _ => Path::new("."),
    };
    fs::create_dir_all(parent)?;
    let payload = serde_json::to_vec_pretty(state).map_err(|e| FfError::invalid(format!("session state: {e}")))?;
    let staged = Staged(parent.join(staged_name()));
    let mut out = OpenOptions::new().write(true).create_new(true).open(&staged.0)?;
    out.write_all(&payload)?;
    out.sync_all()?;
    drop(out);
    fs::rename(&staged.0, path)?;
    sync_dir(parent);
    Ok(())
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

fn validate_manifest(manifest: &TransferManifest) -> Result<()> {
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
    let mut total_bytes = 0u64;
    for entry in &manifest.entries {
        validate_relative_path(&entry.relative_path)?;
        if !seen.insert(entry.relative_path.as_str()) {
            return Err(FfError::invalid("manifest contains duplicate relative paths"));
        }
        if entry.sha256.len() != 64 || !entry.sha256.bytes().all(|b| b.is_ascii_hexdigit()) {
            return Err(FfError::invalid("manifest contains a malformed SHA-256 digest"));
        }
        total_bytes = total_bytes
            .checked_add(entry.bytes)
            .ok_or_else(|| FfError::invalid("manifest total byte count overflows"))?;
    }
    if total_bytes != manifest.total_bytes {
        return Err(FfError::invalid("manifest total bytes do not match its entries"));
    }
    Ok(())
}

fn validate_session_state(state: &ReceiveSessionState, manifest: &TransferManifest) -> Result<()> {
    if state.version != SESSION_STATE_VERSION {
        return Err(FfError::invalid("unsupported receive session state version"));
    }
    if state.session_id != manifest.session_id {
        return Err(FfError::invalid(
            "receive session state belongs to a different transfer manifest",
        ));
    }
    Ok(())
}

fn is_completed_in_state(state: Option<&ReceiveSessionState>, rel: &str, expected_sha: &str) -> bool {
    state
        .and_then(|s| s.completed.get(rel))
        .is_some_and(|recorded| recorded.eq_ignore_ascii_case(expected_sha))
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
    for k in 2..MAX_KEEP_BOTH_ATTEMPTS {
        let candidate_name = numbered(file_name, k);
        if parent_abs.join(&candidate_name).symlink_metadata().is_err() {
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
        assert_eq!(saved_state.completed.len(), 1);
        assert!(saved_state.completed.contains_key("alpha.txt"));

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
}
