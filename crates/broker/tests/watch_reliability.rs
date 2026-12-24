//! End-to-end reliability tests for Q01 (recover lost watched-folder submissions),
//! Q02 (check folder results with real source inspection, needs verification, reconnect & loop detection),
//! and Q03 (recipe export/import with versioned parameters).
use ff_broker::*;
use ff_core::*;
use serde_json::{json, Value};
use std::{
    path::{Path, PathBuf},
    sync::{Arc, Mutex},
    time::{Duration, Instant},
};

#[derive(Default)]
struct Fake {
    files: Mutex<Vec<PathBuf>>,
    folder: Mutex<Option<PathBuf>>,
    save: Mutex<Option<PathBuf>>,
}
impl Shell for Fake {
    fn pick_files(&self, _: bool, _: &[&str]) -> Vec<PathBuf> {
        self.files.lock().unwrap().clone()
    }
    fn pick_folder(&self) -> Option<PathBuf> {
        self.folder.lock().unwrap().clone()
    }
    fn pick_save(&self, _: &str) -> Option<PathBuf> {
        self.save.lock().unwrap().clone()
    }
    fn open(&self, _: &Path) -> std::io::Result<()> {
        Ok(())
    }
    fn reveal(&self, _: &Path) -> std::io::Result<()> {
        Ok(())
    }
    fn open_website(&self) -> std::io::Result<()> {
        Ok(())
    }
    fn clipboard_image(&self) -> Option<(u32, u32, Vec<u8>)> {
        None
    }
    fn emit(&self, _: Event) {}
}

fn photo(w: u32, h: u32) -> Vec<u8> {
    let img = image::RgbImage::from_fn(w, h, |x, y| {
        let n = (x.wrapping_mul(2654435761) ^ y.wrapping_mul(40503)) >> 3 & 63;
        image::Rgb([
            ((x * 255 / w) as u8).wrapping_add(n as u8),
            ((y * 255 / h) as u8).wrapping_add(n as u8),
            128u8.wrapping_add(n as u8),
        ])
    });
    let mut c = std::io::Cursor::new(vec![]);
    img.write_with_encoder(image::codecs::jpeg::JpegEncoder::new_with_quality(&mut c, 95))
        .unwrap();
    c.into_inner()
}

fn setup() -> (Arc<Broker>, Arc<Fake>, tempfile::TempDir) {
    let dir = tempfile::tempdir().unwrap();
    let shell = Arc::new(Fake::default());
    let worker = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../target/debug")
        .join(format!("quirehut-worker{}", std::env::consts::EXE_SUFFIX));
    assert!(worker.is_file(), "build ff-worker first");
    let b = Broker::new(
        shell.clone(),
        Places {
            worker,
            config: dir.path().join("config"),
            cache: dir.path().join("cache"),
            version: "test".into(),
        },
    )
    .unwrap();
    (b, shell, dir)
}

fn call(b: &Broker, v: Value) -> Result<Value> {
    match b.run(serde_json::from_value(v).unwrap())? {
        Reply::Json(v) => Ok(v),
        Reply::Pixels(p) => Ok(json!(p.len())),
    }
}

fn grant_folder(b: &Broker, shell: &Fake, path: &Path) -> String {
    *shell.folder.lock().unwrap() = Some(path.to_path_buf());
    call(b, json!({"do": "pickFolder"})).unwrap()["grant"]
        .as_str()
        .unwrap()
        .into()
}

fn wait_for_watch_state(
    b: &Broker,
    file_name: &str,
    now: Instant,
    predicate: impl Fn(&WatchFileStatus) -> bool,
) -> WatchFileStatus {
    let start = Instant::now();
    loop {
        b.poll_watches_at(now);
        let list: Vec<WatchFileStatus> =
            serde_json::from_value(call(b, json!({"do": "watchStatuses"})).unwrap()).unwrap();
        if let Some(st) = list.into_iter().find(|s| s.file_name == file_name) {
            if predicate(&st) {
                return st;
            }
        }
        assert!(
            start.elapsed() < Duration::from_secs(30),
            "timed out waiting for watch status on {file_name}"
        );
        std::thread::sleep(Duration::from_millis(30));
    }
}

/// Lets files be made in a folder, or not.
#[cfg(unix)]
fn writable(folder: &Path, yes: bool) {
    use std::os::unix::fs::PermissionsExt;
    let mode = if yes { 0o700 } else { 0o500 };
    std::fs::set_permissions(folder, std::fs::Permissions::from_mode(mode)).unwrap();
}
/// The read-only mark of a folder means nothing on Windows, so everyone is refused by the access rules.
#[cfg(windows)]
fn writable(folder: &Path, yes: bool) {
    let rule: &[&str] = if yes {
        &["/remove:d", "*S-1-1-0"]
    } else {
        &["/deny", "*S-1-1-0:(WD,AD)"]
    };
    let done = std::process::Command::new("icacls")
        .arg(folder)
        .args(rule)
        .output()
        .unwrap();
    assert!(done.status.success(), "{done:?}");
}

/// Q01: Force the first submission to fail, restore access, and observe exactly one output
/// from the unchanged input.
#[test]
fn q01_recovers_failed_watched_submission_with_single_output() {
    let (b, shell, dir) = setup();
    let src = dir.path().join("in");
    let out = dir.path().join("out");
    std::fs::create_dir_all(&src).unwrap();
    std::fs::create_dir_all(&out).unwrap();

    // Save a simple resize recipe.
    call(
        &b,
        json!({
            "do": "saveRecipe",
            "name": "Small",
            "recipe": {
                "version": 1,
                "input": "image",
                "steps": [
                    {"op": "resize", "width": 200, "height": 200, "mode": "fit"},
                    {"op": "encode", "format": "jpeg", "quality": 80}
                ],
                "output": {"name": "{stem}-small.{ext}", "conflict": "number"}
            }
        }),
    )
    .unwrap();

    let sg = grant_folder(&b, &shell, &src);
    let tg = grant_folder(&b, &shell, &out);
    call(
        &b,
        json!({
            "do": "saveWatch",
            "rule": {"id": "", "name": "Inbox", "recipe": "Small", "enabled": true, "recursive": false, "source": sg, "target": tg}
        }),
    )
    .unwrap();

    // Initial baseline poll (empty folder).
    let t0 = Instant::now();
    b.poll_watches_at(t0);

    // Drop a new unchanged file into the watched folder.
    let img_path = src.join("arrival.jpg");
    std::fs::write(&img_path, photo(400, 300)).unwrap();

    // Temporarily make output folder read-only so the first job fails to publish with a temporary IO error.
    writable(&out, false);

    // Look 1: Watching. Look 2: submits job.
    b.poll_watches_at(t0 + Duration::from_secs(1));
    b.poll_watches_at(t0 + Duration::from_secs(2));

    // Wait for the job to fail and transition into BackingOff (with job_id retained!).
    let failed = wait_for_watch_state(&b, "arrival.jpg", t0 + Duration::from_secs(3), |s| {
        matches!(s.state, WatchFileState::BackingOff | WatchFileState::Failed)
    });
    assert!(failed.job_id.is_some(), "job ID must be retained: {failed:?}");
    assert!(failed.error.is_some(), "error must be exposed: {failed:?}");
    assert_eq!(
        failed.state,
        WatchFileState::BackingOff,
        "temporary IO failure must back off"
    );

    // Restore write access to output folder WITHOUT modifying the input file!
    writable(&out, true);

    // Advance past backoff window and poll: unchanged file is re-submitted and succeeds!
    let done = wait_for_watch_state(&b, "arrival.jpg", t0 + Duration::from_secs(30), |s| {
        s.state == WatchFileState::Done
    });
    assert!(done.job_id.is_some());

    // Poll several more times to prove no duplicate is produced.
    b.poll_watches_at(t0 + Duration::from_secs(40));
    b.poll_watches_at(t0 + Duration::from_secs(50));

    let outputs: Vec<String> = std::fs::read_dir(&out)
        .unwrap()
        .map(|e| e.unwrap().file_name().into_string().unwrap())
        .collect();
    assert_eq!(outputs, vec!["arrival-small.jpg"], "expected exactly one output");
    b.close();
}

/// Q02: Compliant file succeeds, impossible byte target reports actual mismatch,
/// and a removable-drive reconnect produces no duplicate.
#[test]
fn q02_verifies_folder_needs_and_handles_reconnect_without_duplicates() {
    let (b, shell, dir) = setup();
    let src = dir.path().join("drive_in");
    let away = dir.path().join("drive_away");
    let out = dir.path().join("drive_out");
    std::fs::create_dir_all(&src).unwrap();
    std::fs::create_dir_all(&out).unwrap();

    // Baseline file already present when rule starts must never be processed.
    std::fs::write(src.join("preexisting.jpg"), photo(300, 300)).unwrap();

    // Recipe with strict saved requirements (max 25 KB JPEG, 200x200).
    let needs_ok = json!({
        "kind": "image",
        "format": "jpeg",
        "width": 200,
        "height": 200,
        "maxBytes": 50000,
        "minQuality": 60
    });
    call(
        &b,
        json!({
            "do": "saveRecipe",
            "name": "PortalOk",
            "recipe": {
                "version": 1,
                "input": "image",
                "steps": [
                    {"op": "resize", "width": 200, "height": 200, "mode": "cover"},
                    {"op": "encode", "format": "jpeg", "maxBytes": 50000, "minQuality": 60}
                ],
                "output": {"name": "{stem}-portal.{ext}", "conflict": "number"},
                "needs": needs_ok
            }
        }),
    )
    .unwrap();

    // Recipe with impossible byte target (1000 bytes for a 600x600 minQuality 95 JPEG).
    let needs_impossible = json!({
        "kind": "image",
        "format": "jpeg",
        "width": 600,
        "height": 600,
        "maxBytes": 1200,
        "minQuality": 95
    });
    call(
        &b,
        json!({
            "do": "saveRecipe",
            "name": "PortalTight",
            "recipe": {
                "version": 1,
                "input": "image",
                "steps": [
                    {"op": "resize", "width": 600, "height": 600, "mode": "cover"},
                    {"op": "encode", "format": "jpeg", "maxBytes": 1200, "minQuality": 95}
                ],
                "output": {"name": "{stem}-tight.{ext}", "conflict": "number"},
                "needs": needs_impossible
            }
        }),
    )
    .unwrap();

    // Rule 1: compliant watch.
    let sg = grant_folder(&b, &shell, &src);
    let tg = grant_folder(&b, &shell, &out);
    call(
        &b,
        json!({
            "do": "saveWatch",
            "rule": {"id": "", "name": "Compliant", "recipe": "PortalOk", "enabled": true, "recursive": false, "source": sg, "target": tg}
        }),
    )
    .unwrap();

    let t0 = Instant::now();
    b.poll_watches_at(t0); // Captures baseline (preexisting.jpg)

    // Add compliant file.
    std::fs::write(src.join("good.jpg"), photo(400, 400)).unwrap();
    b.poll_watches_at(t0 + Duration::from_secs(1));
    b.poll_watches_at(t0 + Duration::from_secs(2));
    let st = wait_for_watch_state(&b, "good.jpg", t0 + Duration::from_secs(3), |s| {
        s.state == WatchFileState::Done
    });
    assert!(st.error.is_none());

    // Simulate drive disconnect (rename src away), poll, then reconnect (rename back).
    std::fs::rename(&src, &away).unwrap();
    b.poll_watches_at(t0 + Duration::from_secs(5));
    std::fs::rename(&away, &src).unwrap();
    b.poll_watches_at(t0 + Duration::from_secs(7));
    b.poll_watches_at(t0 + Duration::from_secs(9));

    let outputs: Vec<String> = std::fs::read_dir(&out)
        .unwrap()
        .map(|e| e.unwrap().file_name().into_string().unwrap())
        .collect();
    assert_eq!(
        outputs,
        vec!["good-portal.jpg"],
        "baseline untouched and reconnect produced no duplicate"
    );

    // Rule 2: impossible byte target reports actual mismatch.
    let src2 = dir.path().join("tight_in");
    let out2 = dir.path().join("tight_out");
    std::fs::create_dir_all(&src2).unwrap();
    std::fs::create_dir_all(&out2).unwrap();
    let sg2 = grant_folder(&b, &shell, &src2);
    let tg2 = grant_folder(&b, &shell, &out2);
    call(
        &b,
        json!({
            "do": "saveWatch",
            "rule": {"id": "", "name": "Tight", "recipe": "PortalTight", "enabled": true, "recursive": false, "source": sg2, "target": tg2}
        }),
    )
    .unwrap();

    b.poll_watches_at(t0 + Duration::from_secs(10));
    std::fs::write(src2.join("noisy.jpg"), photo(600, 600)).unwrap();
    b.poll_watches_at(t0 + Duration::from_secs(11));
    b.poll_watches_at(t0 + Duration::from_secs(12));

    let fail = wait_for_watch_state(&b, "noisy.jpg", t0 + Duration::from_secs(13), |s| {
        s.state == WatchFileState::Failed
    });
    let msg = fail.error.as_deref().unwrap_or("");
    assert!(
        msg.contains("1200") && msg.contains("bytes"),
        "expected actual byte mismatch in error, got: {msg}"
    );
    b.close();
}

/// Q03: Recipe with versioned params round-trips via export/import and rejects secrets.
#[test]
fn q03_recipe_params_round_trip_and_reject_secrets() {
    let (b, shell, dir) = setup();
    // Secret parameter key must be rejected.
    let bad = call(
        &b,
        json!({
            "do": "saveRecipe",
            "name": "Bad",
            "recipe": {
                "version": 1,
                "input": "image",
                "steps": [{"op": "orient", "mode": "auto"}],
                "output": {"name": "{stem}.{ext}", "conflict": "number"},
                "params": {"api_token": "leak"}
            }
        }),
    );
    assert!(bad.is_err());

    // Valid versioned parameters round-trip cleanly via export & import.
    call(
        &b,
        json!({
            "do": "saveRecipe",
            "name": "Thumb",
            "recipe": {
                "version": 1,
                "input": "image",
                "steps": [
                    {"op": "resize", "width": 160, "height": 160, "mode": "fit"},
                    {"op": "encode", "format": "jpeg", "quality": 85}
                ],
                "output": {"name": "{stem}-thumb.{ext}", "conflict": "number"},
                "params": {"profileVersion": 1, "preset": "thumbnail", "targetPx": 160}
            }
        }),
    )
    .unwrap();

    let exported = dir.path().join("Thumb.json");
    *shell.save.lock().unwrap() = Some(exported.clone());
    call(&b, json!({"do": "exportRecipe", "name": "Thumb"})).unwrap();
    assert!(exported.is_file());

    *shell.files.lock().unwrap() = vec![exported];
    let imported_name = call(&b, json!({"do": "importRecipe"})).unwrap();
    assert_eq!(imported_name, "Thumb 2");

    let list = call(&b, json!({"do": "recipes"})).unwrap();
    let found = list["recipes"]
        .as_array()
        .unwrap()
        .iter()
        .find(|r| r["name"] == "Thumb 2")
        .unwrap();
    assert_eq!(found["recipe"]["params"]["preset"], "thumbnail");
    assert_eq!(found["recipe"]["params"]["targetPx"], 160);
    b.close();
}
