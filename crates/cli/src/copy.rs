//! `quirehut-cli copy`: copies between folders and drives, with every copy read back.
use clap::Args;
use ff_core::*;
use ff_export::{publish, transfer, Outcome};
use ff_jobs::{
    transfer::{prepare, From},
    Transfers,
};
use serde_json::json;
use std::{
    path::{Path, PathBuf},
    sync::mpsc,
};

#[derive(Args)]
pub struct CopyArgs {
    /// One folder, or one or more files
    #[arg(required = true)]
    from: Vec<PathBuf>,
    /// Folder that receives the copies. A copied folder gets its own place inside
    #[arg(long)]
    to: PathBuf,
    /// Remove each original after its copy was read back and the original was read once more. An original with
    /// tags or other details that can't be copied stays
    #[arg(long = "move")]
    remove: bool,
    /// When a file exists: number, skip, ask (report an error) or replace
    #[arg(long, default_value = "number")]
    conflict: String,
    /// Take hidden files along
    #[arg(long)]
    hidden: bool,
    /// Save a list of what happened to each file. The ending decides: .csv, .json or .md
    #[arg(long)]
    report: Option<PathBuf>,
    /// Look and count without copying
    #[arg(long)]
    dry_run: bool,
    /// Print one JSON document instead of text
    #[arg(long)]
    json: bool,
}

fn save(list: &str, to: &Path, conflict: recipe::Conflict) -> Result<()> {
    let name = to
        .file_name()
        .ok_or_else(|| FfError::invalid("name a file for the report"))?;
    let dir = to
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or(Path::new("."));
    let part = super::scratch()?;
    let file = part.0.join("list");
    std::fs::write(&file, list)?;
    let policy = if conflict == recipe::Conflict::Replace {
        recipe::Conflict::Replace
    } else {
        recipe::Conflict::Ask
    };
    match publish(&file, dir, &name.to_string_lossy(), policy, &[])? {
        Outcome::Saved(_) => Ok(()),
        Outcome::Skipped => Err(FfError::DestinationExists),
    }
}

fn refuse_report_alias(report: &Path, from: &[PathBuf]) -> Result<()> {
    for source in from {
        if super::paths_alias(report, source) {
            return Err(FfError::invalid("choose a separate file for the report"));
        }
        if source.is_dir() && super::path_inside_dir(report, source) {
            return Err(FfError::invalid("choose a report outside the folder being copied"));
        }
    }
    Ok(())
}

fn refuse_report_destination_alias(report: &Path, from: &From, to: &Path, hidden: bool) -> Result<()> {
    let to_root = transfer::Root::new(to)?;
    let listing = match from {
        From::Folder(folder) => {
            let root = transfer::Root::new(folder)?;
            transfer::list_folder(&root, hidden)?
        }
        From::Files(files) => transfer::list_files(files)?,
    };
    for entry in &listing.entries {
        let planned = to_root.path.join(&entry.to);
        if super::paths_alias(report, &planned) {
            return Err(FfError::invalid("choose a report path separate from the copied files"));
        }
    }
    Ok(())
}

pub fn copy(a: CopyArgs) -> Result<bool> {
    let conflict = super::parse(&a.conflict, "conflict rule")?;
    let format = match &a.report {
        None => ListFormat::Json,
        Some(p) => {
            let end = p.extension().and_then(|e| e.to_str()).unwrap_or_default();
            refuse_report_alias(p, &a.from)?;
            // Before any copying: a list that can't be saved afterwards would be a bad surprise.
            if p.symlink_metadata().is_ok() && conflict != recipe::Conflict::Replace {
                return Err(FfError::DestinationExists);
            }
            super::parse(&end.to_lowercase(), "kind of report")?
        }
    };
    let from = match a.from.as_slice() {
        [one] if one.is_dir() => From::Folder(one.clone()),
        many if many.iter().any(|p| p.is_dir()) => return Err(FfError::invalid("give one folder, or files")),
        many => From::Files(many.to_vec()),
    };
    let (ready, plan) = prepare(&from, &a.to, conflict, a.remove, a.hidden)?;
    if let Some(p) = &a.report {
        refuse_report_destination_alias(p, &from, &a.to, a.hidden)?;
    }
    if a.dry_run {
        if a.json {
            println!("{}", json!({ "plan": plan }));
        } else {
            println!("{} files, {} bytes", plan.files, plan.bytes);
            println!(
                "{} there already by name and size, {} names taken",
                plan.present, plan.taken
            );
            for l in &plan.left_out {
                println!("left out: {}", l.name);
            }
        }
        return Ok(true);
    }
    let (tx, rx) = mpsc::channel();
    let t = Transfers::new(
        None,
        Box::new(move |s| {
            let _ = tx.send(s);
        }),
    );
    let id = t.start(ready)?;
    let end = loop {
        // The channel only closes with the transfers themselves.
        let s = rx.recv().map_err(|_| FfError::WorkerCrashed)?;
        if s.state.finished() || s.state == TransferState::Halted {
            break s;
        }
    };
    let list = t.report(&id, format)?;
    if let Some(p) = &a.report {
        save(&list, p, conflict)?;
    }
    if a.json {
        let files: serde_json::Value = serde_json::from_str(&t.report(&id, ListFormat::Json)?)
            .map_err(|_| FfError::invalid("the list could not be written"))?;
        println!("{}", json!({ "result": end, "list": files }));
    } else {
        for r in t.rows(&id, 0, 1000, true)? {
            let why = r.error.map_or_else(String::new, |e| format!(": {e}"));
            println!("{}: {:?}{why}", r.name, r.state);
        }
        if let Some(e) = &end.why {
            println!("Stopped: {e}");
        }
        println!(
            "{} of {} files copied and compared, {} failed, {} skipped, {} left out",
            end.done - end.failed - end.skipped,
            end.files,
            end.failed,
            end.skipped,
            end.left_out
        );
    }
    Ok(end.state == TransferState::Completed)
}
