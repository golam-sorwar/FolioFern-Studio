//! Folder comparison, reviewed sync, archives and offline transfer manifests.
use ff_core::{FfError, Result};
use ff_export::{
    archive::{self, ArchiveFormat, CreateOptions, ExtractOptions},
    folder_diff::{compare_folders, FolderCompareOptions},
    manifest_transfer::{self, ReceiveConflictPolicy, ReceiveItemState},
    sync::{execute_sync, plan_sync, SyncConflictPolicy, SyncDirection, SyncExecutionReport, SyncOptions},
};
use serde_json::json;
use std::{fs, path::PathBuf};

fn print_json(as_json: bool, value: &serde_json::Value, plain: &str) {
    if as_json {
        println!("{value}");
    } else {
        println!("{plain}");
    }
}

fn asked_password(ask: bool) -> Result<Option<String>> {
    if !ask {
        return Ok(None);
    }
    let secret = super::prompt_secret("Archive password: ")?;
    let text = secret.0;
    Ok(if text.is_empty() { None } else { Some(text) })
}

fn archive_format(name: &str) -> Result<ArchiveFormat> {
    match name {
        "zip" => Ok(ArchiveFormat::Zip),
        "tar" => Ok(ArchiveFormat::Tar),
        "tar-gz" | "tgz" => Ok(ArchiveFormat::TarGz),
        "7z" | "seven-z" => Err(FfError::unsupported(
            "7z is not supported on this computer yet. Extract it with another program",
        )),
        _ => Err(FfError::unsupported("this archive format")),
    }
}

pub fn folders(left: PathBuf, right: PathBuf, content: bool, as_json: bool) -> Result<bool> {
    let report = compare_folders(
        &left,
        &right,
        &FolderCompareOptions {
            compare_content: content,
            verify_duplicates: content,
            ..FolderCompareOptions::default()
        },
    )?;
    let s = &report.summary;
    let same = s.changed == 0
        && s.left_only == 0
        && s.right_only == 0
        && s.probable_duplicate == 0
        && s.inaccessible_count == 0
        && s.skipped_symlinks == 0;
    let value = json!({
        "version": 1,
        "equal": same,
        "summary": s,
        "inaccessible": report.inaccessible,
    });
    print_json(
        as_json,
        &value,
        &format!(
            "identical {}, changed {}, only on the left {}, only on the right {}, unreadable {}",
            s.identical, s.changed, s.left_only, s.right_only, s.inaccessible_count
        ),
    );
    Ok(same)
}

pub fn sync_folders(
    left: PathBuf,
    right: PathBuf,
    direction: &str,
    apply: bool,
    allow_deletes: bool,
    (confirm_deletes, max_deletes): (bool, Option<usize>),
    as_json: bool,
) -> Result<bool> {
    let direction = match direction {
        "one-way" | "oneWay" => SyncDirection::OneWayUpdate,
        "two-way" | "twoWay" => SyncDirection::TwoWayReviewed,
        _ => return Err(FfError::invalid("direction is one-way or two-way")),
    };
    let plan = plan_sync(
        &left,
        &right,
        &SyncOptions {
            direction,
            conflict_policy: if apply {
                SyncConflictPolicy::KeepBoth
            } else {
                SyncConflictPolicy::Preview
            },
            allow_deletes,
            confirm_deletes,
            ..SyncOptions::default()
        },
    )?;
    let deletion_blocked = plan.items.iter().any(|i| i.reason.starts_with("deletion blocked"));
    let over_limit = max_deletes.map_or(plan.large_delete, |max| plan.delete_count > max);
    if apply && over_limit {
        let note = format!(
            "Review the source and use --max-deletes {} to approve this many deletions.",
            plan.delete_count
        );
        print_json(
            as_json,
            &json!({"deletionBlocked":true,"warnings":plan.warnings,"message":note,"deleted":0}),
            &format!("{} {note}", plan.warnings.join(" ")),
        );
        return Ok(false);
    }
    if !apply {
        let value = json!({
            "version": 1,
            "preview": true,
            "planId": plan.plan_id,
            "copies": plan.copy_count,
            "conflicts": plan.conflict_count,
            "deletes": plan.delete_count,
            "pendingDeletes": plan.pending_delete_count,
            "skipped": plan.skipped_count,
            "warnings": plan.warnings,
        });
        print_json(
            as_json,
            &value,
            &format!(
                "preview: {} to copy, {} conflicts, {} deletes",
                plan.copy_count, plan.conflict_count, plan.delete_count
            ),
        );
        if !as_json {
            for warning in &plan.warnings {
                println!("warning: {warning}");
            }
        }
        return Ok(plan.conflict_count == 0 && plan.pending_delete_count == 0 && !deletion_blocked);
    }
    let report = execute_sync(&plan, None, &|| false)?;
    let ok = sync_apply_ok(&report, deletion_blocked);
    let value = json!({
        "version": 1,
        "copied": report.copied_count,
        "failed": report.failed_count,
        "conflicts": report.conflict_count,
        "skipped": report.skipped_count,
        "deletionBlocked": deletion_blocked,
        "deleted": report.deleted_count,
        "warnings": plan.warnings,
        "omitted": plan.items.iter().filter(|i| matches!(i.action, ff_export::sync::SyncActionKind::Skip | ff_export::sync::SyncActionKind::Conflict)).collect::<Vec<_>>(),
    });
    print_json(
        as_json,
        &value,
        &format!("copied {}, failed {}", report.copied_count, report.failed_count),
    );
    if !as_json {
        println!(
            "deleted {}, skipped {}, conflicts {}",
            report.deleted_count, report.skipped_count, report.conflict_count
        );
        for w in &plan.warnings {
            println!("warning: {w}");
        }
        for item in &report.items {
            if let Some(detail) = &item.detail {
                println!("{}: {detail}", item.relative_path);
            }
        }
    }
    Ok(ok)
}

pub fn archive_list(path: PathBuf, password: bool, as_json: bool) -> Result<bool> {
    let listing = archive::list_archive(&path, asked_password(password)?.as_deref())?;
    let value = json!({
        "version": 1,
        "format": listing.format,
        "entries": listing.entries.len(),
        "encrypted": listing.encrypted,
        "singleStream": listing.single_stream,
    });
    print_json(
        as_json,
        &value,
        &format!(
            "{} entries{}",
            listing.entries.len(),
            if listing.single_stream {
                " (one gzip stream)"
            } else {
                ""
            }
        ),
    );
    Ok(true)
}

pub fn archive_extract(
    path: PathBuf,
    out: PathBuf,
    selected: Vec<String>,
    password: bool,
    as_json: bool,
) -> Result<bool> {
    let mut opts = ExtractOptions::default();
    if !selected.is_empty() {
        opts.selected = Some(selected);
    }
    let report = archive::extract_archive(&path, &out, asked_password(password)?.as_deref(), &opts)?;
    let value = json!({
        "version": 1,
        "files": report.extracted_files,
        "folders": report.extracted_dirs,
    });
    print_json(as_json, &value, &format!("extracted {} files", report.extracted_files));
    Ok(true)
}

pub fn archive_create(
    files: Vec<PathBuf>,
    out: PathBuf,
    format: &str,
    password: bool,
    conflict: &str,
    as_json: bool,
) -> Result<bool> {
    if files.is_empty() {
        return Err(FfError::invalid("choose the files to pack"));
    }
    let conflict: ff_core::recipe::Conflict = super::parse(conflict, "conflict rule")?;
    let base = files
        .first()
        .and_then(|p| p.parent())
        .map(PathBuf::from)
        .ok_or_else(|| FfError::invalid("choose files from one folder"))?;
    if files.iter().any(|p| p.parent() != Some(base.as_path())) {
        return Err(FfError::invalid("choose files from one folder"));
    }
    let n = archive::create_archive(
        &files,
        &base,
        &out,
        &CreateOptions {
            format: archive_format(format)?,
            password: asked_password(password)?,
            include_empty_dirs: true,
            conflict,
        },
    )?;
    let skipped = n == 0 && conflict == ff_core::recipe::Conflict::Skip && out.symlink_metadata().is_ok();
    let value = if skipped {
        json!({"version": 1, "files": 0, "skipped": true})
    } else {
        json!({"version": 1, "files": n})
    };
    let plain = if skipped {
        "skipped existing archive".to_string()
    } else {
        format!("packed {n} files")
    };
    print_json(as_json, &value, &plain);
    Ok(true)
}

pub fn manifest_build(folder: PathBuf, out: Option<PathBuf>, as_json: bool) -> Result<bool> {
    let manifest = manifest_transfer::build_send_manifest(&folder, None)?;
    if let Some(dest) = out {
        manifest_transfer::save_new_manifest(&dest, &manifest)?;
    }
    let value = json!({
        "version": 1,
        "sessionId": manifest.session_id,
        "files": manifest.total_files,
        "bytes": manifest.total_bytes,
        "manifest": manifest,
    });
    print_json(
        as_json,
        &value,
        &format!("{} files, {} bytes", manifest.total_files, manifest.total_bytes),
    );
    Ok(true)
}

pub fn manifest_receive(
    manifest_path: PathBuf,
    source: PathBuf,
    destination: PathBuf,
    state: PathBuf,
    policy: &str,
    apply: bool,
    as_json: bool,
) -> Result<bool> {
    let policy = match policy {
        "review" => ReceiveConflictPolicy::Review,
        "skip" => ReceiveConflictPolicy::Skip,
        "keep-both" | "keepBoth" => ReceiveConflictPolicy::KeepBoth,
        "replace" => ReceiveConflictPolicy::Replace,
        _ => return Err(FfError::invalid("policy is review, skip, keep-both or replace")),
    };
    let raw = fs::read(&manifest_path).map_err(|_| FfError::invalid("the manifest cannot be read"))?;
    let manifest = serde_json::from_slice(&raw).map_err(|e| FfError::invalid(format!("transfer manifest: {e}")))?;
    if fs::canonicalize(&state).is_ok_and(|path| fs::canonicalize(&manifest_path).is_ok_and(|input| path == input)) {
        return Err(FfError::invalid("choose a progress file separate from the manifest"));
    }
    if !apply {
        manifest_transfer::check_session_path(&manifest, &source, &destination, &state)?;
        let seen = manifest_transfer::load_session_state(&state)?;
        let plan = manifest_transfer::review_receive_plan(&manifest, &source, &destination, seen.as_ref(), policy)?;
        let failed = plan
            .items
            .iter()
            .filter(|i| i.state == ReceiveItemState::Failed)
            .count();
        let ok = plan.review_required_files == 0 && plan.conflict_files == 0 && failed == 0;
        print_json(
            as_json,
            &json!({
                "version": 1,
                "preview": true,
                "pending": plan.pending_files,
                "already": plan.already_verified_files,
                "review": plan.review_required_files,
                "conflicts": plan.conflict_files,
                "failed": failed,
            }),
            &format!(
                "pending {}, already verified {}, need review {}, conflicts {}, failed {failed}",
                plan.pending_files, plan.already_verified_files, plan.review_required_files, plan.conflict_files
            ),
        );
        return Ok(ok);
    }
    let report =
        manifest_transfer::execute_receive_session(&manifest, &source, &destination, &state, policy, &|| false)?;
    // A file left alone because another is in its place has not arrived either.
    let ok = report.failed_files == 0 && report.review_required_files == 0 && report.conflict_files == 0;
    print_json(
        as_json,
        &json!({
            "version": 1,
            "copied": report.copied_files,
            "already": report.already_verified_files,
            "review": report.review_required_files,
            "conflicts": report.conflict_files,
            "skipped": report.skipped_files,
            "failed": report.failed_files,
        }),
        &format!(
            "copied {}, already verified {}, need review {}, conflicts {}, skipped {}, failed {}",
            report.copied_files,
            report.already_verified_files,
            report.review_required_files,
            report.conflict_files,
            report.skipped_files,
            report.failed_files
        ),
    );
    Ok(ok)
}

fn sync_apply_ok(report: &SyncExecutionReport, deletion_blocked: bool) -> bool {
    report.failed_count == 0 && report.conflict_count == 0 && !report.cancelled && !deletion_blocked
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sync_apply_returns_false_when_conflicts_remain() {
        let mut report = SyncExecutionReport {
            plan_id: "test".into(),
            items: vec![],
            copied_count: 0,
            kept_both_count: 0,
            deleted_count: 0,
            resumed_from_checkpoint: 0,
            skipped_count: 0,
            conflict_count: 0,
            failed_count: 0,
            remaining_count: 0,
            bytes_copied: 0,
            cancelled: false,
        };
        assert!(sync_apply_ok(&report, false));
        report.conflict_count = 1;
        assert!(!sync_apply_ok(&report, false));
        report.conflict_count = 0;
        assert!(!sync_apply_ok(&report, true));
    }
}
