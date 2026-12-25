//! Folder comparison, reviewed sync, archives and offline transfer manifests.
//!
//! The page sends grants. Replies name files inside those folders and never include a place on disk.
use crate::{
    command::Reply,
    store::{to_json, Broker},
};
use ff_core::{FfError, Result, Secret};
use ff_export::{
    archive::{self, ArchiveFormat, CreateOptions, ExtractOptions},
    folder_diff::{compare_folders, FolderCompareOptions},
    manifest_transfer::{self, ReceiveConflictPolicy, TransferManifest},
    sync::{execute_sync, plan_sync, SyncOptions, SyncPlan},
};
use serde_json::Value;
use std::{fs, path::PathBuf};

fn read_options<T: serde::de::DeserializeOwned + Default>(raw: &Value) -> Result<T> {
    if raw.is_null() {
        return Ok(T::default());
    }
    serde_json::from_value(raw.clone()).map_err(|e| FfError::invalid(format!("options: {e}")))
}

fn password(secret: Option<Secret>) -> Option<String> {
    secret.and_then(|s| {
        let text = s.0;
        if text.is_empty() {
            None
        } else {
            Some(text)
        }
    })
}

fn plan_id_ok(id: &str) -> bool {
    id.len() == 64 && id.bytes().all(|b| b.is_ascii_hexdigit())
}

fn session_id_ok(id: &str) -> bool {
    (8..=64).contains(&id.len()) && id.bytes().all(|b| b.is_ascii_hexdigit())
}

fn archive_format(name: &str) -> Result<ArchiveFormat> {
    match name {
        "zip" => Ok(ArchiveFormat::Zip),
        "tar" => Ok(ArchiveFormat::Tar),
        "tar-gz" | "tgz" => Ok(ArchiveFormat::TarGz),
        "7z" | "seven-z" => Err(FfError::unsupported(
            "7z is not supported on this computer yet. Extract it with another program",
        )),
        "gz" | "gzip" | "gzip-single-stream" => {
            Err(FfError::unsupported("a gzip file holds one stream, not a set of files"))
        }
        _ => Err(FfError::unsupported("this archive format")),
    }
}

fn conflict_policy(name: &str) -> Result<ReceiveConflictPolicy> {
    match name {
        "" | "review" => Ok(ReceiveConflictPolicy::Review),
        "skip" => Ok(ReceiveConflictPolicy::Skip),
        "keepBoth" | "keep-both" => Ok(ReceiveConflictPolicy::KeepBoth),
        "replace" => Ok(ReceiveConflictPolicy::Replace),
        _ => Err(FfError::invalid("choose review, skip, keep both, or replace")),
    }
}

fn manifest_from(raw: &Value) -> Result<TransferManifest> {
    serde_json::from_value(raw.clone()).map_err(|e| FfError::invalid(format!("transfer manifest: {e}")))
}

impl Broker {
    pub(crate) fn compare_folders(&self, left: &str, right: &str, options: &Value) -> Result<Reply> {
        let opts = read_options::<FolderCompareOptions>(options)?;
        to_json(compare_folders(&self.folder(left)?, &self.folder(right)?, &opts)?)
    }

    pub(crate) fn plan_sync(&self, left: &str, right: &str, options: &Value) -> Result<Reply> {
        let opts = read_options::<SyncOptions>(options)?;
        let plan = plan_sync(&self.folder(left)?, &self.folder(right)?, &opts)?;
        if !plan_id_ok(&plan.plan_id) {
            return Err(FfError::invalid("the sync plan could not be stored"));
        }
        // A preview is a new decision. What an earlier run finished under the same name is not proof
        // for this one, as files may have changed since without changing size.
        let _ = fs::remove_file(self.scratch.join(format!("sync-ckpt-{}.json", plan.plan_id)));
        let path = self.scratch.join(format!("sync-plan-{}.json", plan.plan_id));
        fs::write(
            &path,
            serde_json::to_vec(&plan).map_err(|_| FfError::invalid("sync plan"))?,
        )?;
        let mut shown = serde_json::to_value(&plan).map_err(|_| FfError::invalid("sync plan"))?;
        if let Some(obj) = shown.as_object_mut() {
            obj.remove("leftRoot");
            obj.remove("rightRoot");
            obj.remove("sourceChecks");
        }
        Ok(Reply::Json(shown))
    }

    pub(crate) fn apply_sync(&self, plan_id: &str) -> Result<Reply> {
        if !plan_id_ok(plan_id) {
            return Err(FfError::invalid("preview the folders again before syncing"));
        }
        let path = self.scratch.join(format!("sync-plan-{plan_id}.json"));
        let raw = fs::read(&path).map_err(|_| FfError::invalid("preview the folders again before syncing"))?;
        let plan: SyncPlan = serde_json::from_slice(&raw).map_err(|_| FfError::invalid("the sync plan is damaged"))?;
        if plan.plan_id != plan_id {
            return Err(FfError::invalid("preview the folders again before syncing"));
        }
        let checkpoint = self.scratch.join(format!("sync-ckpt-{plan_id}.json"));
        to_json(execute_sync(&plan, Some(&checkpoint), &|| false)?)
    }

    pub(crate) fn list_archive(&self, handle: &str, secret: Option<Secret>) -> Result<Reply> {
        let file = self.file(handle)?;
        to_json(archive::list_archive(&file.path, password(secret).as_deref())?)
    }

    pub(crate) fn extract_archive(
        &self,
        handle: &str,
        destination: &str,
        selected: &[String],
        secret: Option<Secret>,
    ) -> Result<Reply> {
        let file = self.file(handle)?;
        let dest = self.folder(destination)?;
        let mut opts = ExtractOptions::default();
        if !selected.is_empty() {
            opts.selected = Some(selected.to_vec());
        }
        to_json(archive::extract_archive(
            &file.path,
            &dest,
            password(secret).as_deref(),
            &opts,
        )?)
    }

    pub(crate) fn create_archive(
        &self,
        handles: &[String],
        destination: &str,
        format: &str,
        secret: Option<Secret>,
    ) -> Result<Reply> {
        if handles.is_empty() {
            return Err(FfError::invalid("choose the files to pack"));
        }
        let paths: Vec<PathBuf> = handles
            .iter()
            .map(|h| self.file(h).map(|f| f.path))
            .collect::<Result<_>>()?;
        let base = paths
            .first()
            .and_then(|p| p.parent())
            .map(PathBuf::from)
            .ok_or_else(|| FfError::invalid("choose files from one folder"))?;
        if paths.iter().any(|p| p.parent() != Some(base.as_path())) {
            return Err(FfError::invalid("choose files from one folder"));
        }
        let out = match self.allowed(destination)? {
            crate::store::Allowed::File(p) => p,
            _ => return Err(FfError::invalid("choose a file name")),
        };
        let made = archive::create_archive(
            &paths,
            &base,
            &out,
            &CreateOptions {
                format: archive_format(format)?,
                password: password(secret),
                include_empty_dirs: true,
                conflict: ff_core::recipe::Conflict::Replace,
            },
        )?;
        to_json(serde_json::json!({ "files": made }))
    }

    pub(crate) fn archive_support(&self) -> Result<Reply> {
        to_json(archive::format_support())
    }

    pub(crate) fn build_transfer_manifest(&self, folder: &str) -> Result<Reply> {
        to_json(manifest_transfer::build_send_manifest(&self.folder(folder)?, None)?)
    }

    pub(crate) fn save_transfer_manifest(&self, destination: &str, raw: &Value) -> Result<Reply> {
        let manifest = manifest_from(raw)?;
        manifest_transfer::validate_manifest(&manifest)?;
        let out = match self.allowed(destination)? {
            crate::store::Allowed::File(p) => p,
            _ => return Err(FfError::invalid("choose a file name")),
        };
        let bytes = serde_json::to_vec_pretty(&manifest).map_err(|_| FfError::invalid("transfer manifest"))?;
        if bytes.len() > 32 << 20 {
            return Err(FfError::invalid("the manifest is too large to save"));
        }
        let dir = out.parent().ok_or_else(|| FfError::invalid("choose a folder"))?;
        let name = out
            .file_name()
            .and_then(|n| n.to_str())
            .ok_or_else(|| FfError::invalid("choose a file name"))?;
        fs::create_dir_all(dir)?;
        let staged = self.scratch.join(ff_jobs::id());
        let published = fs::write(&staged, &bytes)
            .map_err(FfError::from)
            .and_then(|()| ff_export::publish(&staged, dir, name, ff_core::recipe::Conflict::Replace, &[]));
        let _ = fs::remove_file(&staged);
        published?;
        to_json(serde_json::json!({ "bytes": bytes.len(), "files": manifest.total_files }))
    }

    pub(crate) fn open_transfer_manifest(&self, handle: &str) -> Result<Reply> {
        let manifest = self.load_manifest(Some(handle), &Value::Null)?;
        manifest_transfer::validate_manifest(&manifest)?;
        to_json(manifest)
    }

    fn load_manifest(&self, handle: Option<&str>, inline: &Value) -> Result<TransferManifest> {
        if let Some(h) = handle.filter(|h| !h.is_empty()) {
            let file = self.file(h)?;
            if fs::metadata(&file.path)?.len() > 32 << 20 {
                return Err(FfError::invalid("the manifest is too large"));
            }
            return serde_json::from_slice(&fs::read(&file.path)?)
                .map_err(|_| FfError::invalid("that file is not a saved transfer list"));
        }
        if inline.is_null() {
            return Err(FfError::invalid("choose a transfer manifest"));
        }
        manifest_from(inline)
    }

    pub(crate) fn review_transfer(
        &self,
        source: &str,
        destination: &str,
        handle: Option<&str>,
        inline: &Value,
        policy: &str,
    ) -> Result<Reply> {
        let manifest = self.load_manifest(handle, inline)?;
        let state = if session_id_ok(&manifest.session_id) {
            manifest_transfer::load_session_state(&self.scratch.join(format!("receive-{}.json", manifest.session_id)))?
        } else {
            None
        };
        to_json(manifest_transfer::review_receive_plan(
            &manifest,
            &self.folder(source)?,
            &self.folder(destination)?,
            state.as_ref(),
            conflict_policy(policy)?,
        )?)
    }

    pub(crate) fn receive_transfer(
        &self,
        source: &str,
        destination: &str,
        handle: Option<&str>,
        inline: &Value,
        policy: &str,
        replacements: &Value,
    ) -> Result<Reply> {
        let manifest = self.load_manifest(handle, inline)?;
        if !session_id_ok(&manifest.session_id) {
            return Err(FfError::invalid("the transfer manifest is damaged"));
        }
        let state = self.scratch.join(format!("receive-{}.json", manifest.session_id));
        let approved = read_options(replacements)?;
        to_json(manifest_transfer::execute_reviewed_session(
            &manifest,
            &self.folder(source)?,
            &self.folder(destination)?,
            &state,
            conflict_policy(policy)?,
            Some(&approved),
            &|| false,
        )?)
    }
}
