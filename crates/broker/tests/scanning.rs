//! Scanning through the commands of the interface, with the simulated devices that come with SANE.
use ff_broker::*;
use ff_core::*;
use serde_json::{json, Value};
use std::{
    path::{Path, PathBuf},
    sync::{mpsc, Mutex},
    time::{Duration, Instant},
};

struct Quiet(Mutex<mpsc::Sender<Event>>);
impl Shell for Quiet {
    fn pick_files(&self, _: bool, _: &[&str]) -> Vec<PathBuf> {
        vec![]
    }
    fn pick_folder(&self) -> Option<PathBuf> {
        None
    }
    fn pick_save(&self, _: &str) -> Option<PathBuf> {
        None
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
    fn emit(&self, e: Event) {
        let _ = self.0.lock().unwrap().send(e);
    }
}

#[test]
fn simulated_scanners_deliver_pages_and_can_be_stopped() {
    if !Path::new("/usr/bin/scanimage").is_file() {
        eprintln!("not run: SANE is not installed");
        return;
    }
    let dir = tempfile::tempdir().unwrap();
    let sane = dir.path().join("settings");
    std::fs::create_dir(&sane).unwrap();
    // The network driver must be dropped before the devices are listed.
    std::fs::write(sane.join("dll.conf"), "net\ntest\n").unwrap();
    std::fs::write(
        sane.join("test.conf"),
        "number_of_devices 1\nmode Gray\ndepth 8\nresolution 75\ntest-picture \"Solid white\"\n",
    )
    .unwrap();
    // SAFETY: this file holds one test, so nothing else reads the environment now.
    unsafe { std::env::set_var("SANE_CONFIG_DIR", &sane) };
    let (tx, rx) = mpsc::channel();
    let root = Path::new(env!("CARGO_MANIFEST_DIR"));
    let worker = root.join("../../target/debug/folio-worker");
    assert!(worker.is_file(), "build ff-worker first");
    let b = Broker::new(
        std::sync::Arc::new(Quiet(Mutex::new(tx))),
        Places {
            worker,
            config: dir.path().join("config"),
            cache: dir.path().join("cache"),
            version: "test".into(),
        },
    )
    .unwrap();
    let call = |v: Value| match b.run(serde_json::from_value(v).unwrap()) {
        Ok(Reply::Json(v)) => Ok(v),
        Ok(_) => panic!(),
        Err(e) => Err(e),
    };
    let l = call(json!({"do": "scanners"})).unwrap();
    assert_eq!((&l["possible"], &l["installed"]), (&json!(true), &json!(true)));
    let id = l["devices"][0]["id"].as_str().unwrap().to_owned();
    assert_eq!(id, "test:0");
    let a = call(json!({"do": "scannerAbilities", "device": id})).unwrap();
    assert_eq!(a["sources"], json!(["Flatbed", "Automatic Document Feeder"]));
    assert!(a["resolutions"].as_array().unwrap().contains(&json!(300)), "{a}");

    let pages = || -> Vec<(OpenedFile, bool)> {
        rx.try_iter()
            .filter_map(|e| match e {
                Event::Scanned { file, blank } => Some((*file, blank)),
                _ => None,
            })
            .collect()
    };
    let order = |source: &str, feeder: bool, dpi: u32| json!({"do": "scan", "order": {"device": "test:0", "source": source, "mode": "Gray", "resolution": dpi, "paper": [283.46, 425.2], "feeder": feeder}});
    call(order("Flatbed", false, 100)).unwrap();
    let p = pages();
    assert_eq!(p.len(), 1);
    assert!(p[0].1, "a white sheet is reported as empty");
    let i = call(json!({"do": "inspect", "handle": p[0].0.handle})).unwrap();
    let (w, h) = (
        i["info"]["width"].as_u64().unwrap(),
        i["info"]["height"].as_u64().unwrap(),
    );
    assert!((390..=396).contains(&w) && (586..=594).contains(&h), "{i}");

    // The simulated feeder is empty after ten sheets.
    assert_eq!(call(order("Automatic Document Feeder", true, 75)).unwrap(), 10);
    assert_eq!(pages().len(), 10);

    // Stopping keeps what has arrived and leaves the scanner ready for the next scan.
    let t = Instant::now();
    std::thread::scope(|s| {
        let h = s.spawn(|| call(order("Automatic Document Feeder", true, 1200)));
        std::thread::sleep(Duration::from_millis(1500));
        call(json!({"do": "cancelScan"})).unwrap();
        assert!(matches!(h.join().unwrap(), Err(FfError::Cancelled)));
    });
    assert!(t.elapsed() < Duration::from_secs(20) && pages().len() < 10);
    call(order("Flatbed", false, 75)).unwrap();
    assert_eq!(pages().len(), 1);
    assert!(call(json!({"do": "scan", "order": {"device": "test:9", "feeder": false}})).is_err());
}
