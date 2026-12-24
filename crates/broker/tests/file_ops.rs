//! Folder comparison, sync, archives and offline transfer through the same commands as the page.
use ff_broker::*;
use ff_core::*;
use serde_json::{json, Value};
use std::{
    fs,
    path::{Path, PathBuf},
    sync::{Arc, Mutex},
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

fn setup() -> (Arc<Broker>, Arc<Fake>, tempfile::TempDir) {
    let dir = tempfile::tempdir().unwrap();
    let shell = Arc::new(Fake::default());
    let b = Broker::new(
        shell.clone(),
        Places {
            worker: dir.path().join("missing-worker"),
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
        Reply::Pixels(_) => Err(FfError::invalid("unexpected pixels")),
    }
}

fn grant_folder(b: &Broker, shell: &Fake, path: &Path) -> String {
    *shell.folder.lock().unwrap() = Some(path.to_path_buf());
    call(b, json!({"do": "pickFolder"})).unwrap()["grant"]
        .as_str()
        .unwrap()
        .into()
}

fn open_files(b: &Broker, shell: &Fake, paths: &[PathBuf]) -> Vec<String> {
    *shell.files.lock().unwrap() = paths.to_vec();
    let opened = call(b, json!({"do": "pickFiles", "many": true, "kinds": ["file"]})).unwrap();
    opened
        .as_array()
        .unwrap()
        .iter()
        .map(|v| v["handle"].as_str().unwrap().to_string())
        .collect()
}

#[test]
fn folder_sync_archive_and_transfer_keep_places_off_the_reply() {
    let (b, shell, dir) = setup();
    let left = dir.path().join("left");
    let right = dir.path().join("right");
    fs::create_dir_all(&left).unwrap();
    fs::create_dir_all(&right).unwrap();
    fs::write(left.join("same-size.txt"), b"aaaa").unwrap();
    fs::write(right.join("same-size.txt"), b"bbbb").unwrap();
    fs::write(left.join("only-left.txt"), b"left").unwrap();

    let left_grant = grant_folder(&b, &shell, &left);
    let right_grant = grant_folder(&b, &shell, &right);
    let compared = call(
        &b,
        json!({"do": "compareFolders", "left": left_grant, "right": right_grant, "options": {"compareContent": true}}),
    )
    .unwrap();
    let text = compared.to_string();
    assert!(!text.contains(left.to_string_lossy().as_ref()), "{text}");
    assert_eq!(compared["summary"]["changed"], 1);
    assert_eq!(compared["summary"]["probableDuplicate"], 1);
    assert!(compared["entries"]
        .as_array()
        .unwrap()
        .iter()
        .any(|e| e["relativePath"] == "same-size.txt" && e["status"] == "changed"));

    let plan = call(
        &b,
        json!({
            "do": "planSync",
            "left": left_grant,
            "right": right_grant,
            "options": {"direction": "oneWayUpdate", "conflictPolicy": "preferLeft", "compareContent": true}
        }),
    )
    .unwrap();
    assert!(plan.get("leftRoot").is_none());
    assert!(plan["copyCount"].as_u64().unwrap() >= 1);
    let applied = call(&b, json!({"do": "applySync", "planId": plan["planId"]})).unwrap();
    assert_eq!(applied["failedCount"], 0);
    assert_eq!(fs::read(right.join("only-left.txt")).unwrap(), b"left");
    assert_eq!(fs::read(right.join("same-size.txt")).unwrap(), b"aaaa");

    let packed = dir.path().join("pack");
    fs::create_dir_all(packed.join("nested")).unwrap();
    fs::write(packed.join("nested").join("café.txt"), "বাংলা").unwrap();
    fs::create_dir_all(packed.join("empty")).unwrap();
    let handles = open_files(&b, &shell, &[packed.join("nested").join("café.txt")]);
    let zip = dir.path().join("files.zip");
    *shell.save.lock().unwrap() = Some(zip.clone());
    let saved = call(&b, json!({"do": "pickSave", "name": "files.zip"})).unwrap();
    call(
        &b,
        json!({"do": "createArchive", "handles": handles, "destination": saved["grant"], "format": "zip"}),
    )
    .unwrap();
    let zip_handles = open_files(&b, &shell, std::slice::from_ref(&zip));
    let listing = call(&b, json!({"do": "listArchive", "handle": zip_handles[0]})).unwrap();
    assert!(listing["entries"]
        .as_array()
        .unwrap()
        .iter()
        .any(|e| e["path"].as_str().unwrap().contains("café.txt")));
    let dest = dir.path().join("out");
    fs::create_dir_all(&dest).unwrap();
    let dest_grant = grant_folder(&b, &shell, &dest);
    call(
        &b,
        json!({"do": "extractArchive", "handle": zip_handles[0], "destination": dest_grant, "selected": []}),
    )
    .unwrap();
    assert!(dest.join("café.txt").is_file() || dest.join("nested").join("café.txt").is_file());

    let refused = call(
        &b,
        json!({"do": "createArchive", "handles": handles, "destination": saved["grant"], "format": "7z"}),
    );
    assert!(refused.is_err());

    let send = dir.path().join("send");
    fs::create_dir_all(&send).unwrap();
    fs::write(send.join("note.txt"), b"hello").unwrap();
    let send_grant = grant_folder(&b, &shell, &send);
    let manifest = call(&b, json!({"do": "buildTransferManifest", "folder": send_grant})).unwrap();
    assert!(!manifest.to_string().contains(send.to_string_lossy().as_ref()));
    assert_eq!(manifest["totalFiles"], 1);
    let receive = dir.path().join("receive");
    fs::create_dir_all(&receive).unwrap();
    let receive_grant = grant_folder(&b, &shell, &receive);
    let first = call(
        &b,
        json!({
            "do": "receiveTransfer",
            "source": send_grant,
            "destination": receive_grant,
            "manifest": manifest,
            "policy": "review"
        }),
    )
    .unwrap();
    assert_eq!(first["copiedFiles"], 1);
    assert_eq!(fs::read(receive.join("note.txt")).unwrap(), b"hello");
    let second = call(
        &b,
        json!({
            "do": "receiveTransfer",
            "source": send_grant,
            "destination": receive_grant,
            "manifest": manifest,
            "policy": "review"
        }),
    )
    .unwrap();
    assert_eq!(second["copiedFiles"], 0);
    assert_eq!(second["alreadyVerifiedFiles"], 1);
}

#[test]
fn a_rename_cut_off_by_a_crash_is_put_back_at_the_next_start() {
    let (b, shell, dir) = setup();
    let folder = dir.path().join("photos");
    fs::create_dir_all(&folder).unwrap();
    fs::write(folder.join("a.txt"), "A").unwrap();
    let handles = open_files(&b, &shell, &[folder.join("a.txt")]);
    let rules = json!([{"kind": "prefix", "text": "n_"}]);
    call(&b, json!({"do": "applyRename", "handles": handles, "rules": rules})).unwrap();
    let noted = || fs::read_to_string(dir.path().join("config/renaming.json")).unwrap();
    assert_eq!(
        serde_json::from_str::<Value>(&noted()).unwrap(),
        json!([]),
        "nothing is pending"
    );

    // What a kill leaves: the file under its hidden name, its record, and the folder noted.
    let stamp = fs::metadata(folder.join("n_a.txt")).unwrap().modified().unwrap();
    let since = stamp.duration_since(std::time::UNIX_EPOCH).unwrap();
    let temporary = ".quirehut-rename-0000000000000001-0.tmp";
    fs::rename(folder.join("n_a.txt"), folder.join(temporary)).unwrap();
    let record = json!({"version": 1, "files": [{
        "original": "a.txt", "temporary": temporary, "renamed": "n_a.txt",
        "bytes": 1, "modifiedSecs": since.as_secs(), "modifiedNanos": since.subsec_nanos(),
    }]});
    let record_at = folder.join("quirehut-unfinished-rename-0000000000000001.json");
    fs::write(&record_at, record.to_string()).unwrap();
    fs::write(dir.path().join("config/renaming.json"), json!([folder]).to_string()).unwrap();

    drop(b);
    let _again = Broker::new(
        shell.clone(),
        Places {
            worker: dir.path().join("missing-worker"),
            config: dir.path().join("config"),
            cache: dir.path().join("cache"),
            version: "test".into(),
        },
    )
    .unwrap();
    assert_eq!(fs::read_to_string(folder.join("a.txt")).unwrap(), "A");
    assert!(!record_at.exists() && !folder.join(temporary).exists());
    assert_eq!(serde_json::from_str::<Value>(&noted()).unwrap(), json!([]));
}

#[test]
fn a_new_sync_preview_does_not_take_over_what_an_earlier_run_finished() {
    let (b, shell, dir) = setup();
    let (left, right) = (dir.path().join("from"), dir.path().join("to"));
    fs::create_dir_all(&left).unwrap();
    fs::create_dir_all(&right).unwrap();
    fs::write(left.join("a.txt"), "AAAA").unwrap();
    let (from, to) = (grant_folder(&b, &shell, &left), grant_folder(&b, &shell, &right));
    let sync = || {
        let options = json!({"direction": "oneWayUpdate", "conflictPolicy": "preferLeft"});
        let plan = call(
            &b,
            json!({"do": "planSync", "left": from, "right": to, "options": options}),
        )
        .unwrap();
        call(&b, json!({"do": "applySync", "planId": plan["planId"]})).unwrap()
    };
    assert_eq!(sync()["copiedCount"], 1);
    // Both plans copy four bytes to the same name.
    fs::write(left.join("a.txt"), "BBBB").unwrap();
    assert_eq!(sync()["copiedCount"], 1);
    assert_eq!(fs::read_to_string(right.join("a.txt")).unwrap(), "BBBB");
}
