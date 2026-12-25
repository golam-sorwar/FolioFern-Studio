//! Scanning through the commands of the interface, with the simulated devices that come with SANE.
use ff_broker::*;
use ff_core::*;
use serde_json::{json, Value};
use std::{
    path::{Path, PathBuf},
    sync::{mpsc, Mutex},
    time::{Duration, Instant},
};

/// Reports events, and saves to one place without asking.
struct Quiet(Mutex<mpsc::Sender<Event>>, PathBuf);
impl Shell for Quiet {
    fn pick_files(&self, _: bool, _: &[&str]) -> Vec<PathBuf> {
        vec![]
    }
    fn pick_folder(&self) -> Option<PathBuf> {
        None
    }
    fn pick_save(&self, _: &str) -> Option<PathBuf> {
        Some(self.1.clone())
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

/// The settings of the scanners are a folder named in the environment, so only one test may use it at a time.
static ONE: Mutex<()> = Mutex::new(());
struct Desk {
    b: std::sync::Arc<Broker>,
    rx: Mutex<mpsc::Receiver<Event>>,
    dir: tempfile::TempDir,
    _one: std::sync::MutexGuard<'static, ()>,
}
impl Desk {
    /// A simulated scanner beside its cable. Nothing when the software for it is missing.
    fn new() -> Option<Self> {
        if !["/usr/bin", "/opt/homebrew/bin", "/usr/local/bin"]
            .iter()
            .any(|d| Path::new(d).join("scanimage").is_file())
        {
            eprintln!("not run: SANE is not installed");
            return None;
        }
        let one = ONE.lock().unwrap_or_else(|e| e.into_inner());
        let dir = tempfile::tempdir().unwrap();
        std::fs::create_dir(dir.path().join("settings")).unwrap();
        // SAFETY: the lock keeps every other test of this file from reading the environment now.
        unsafe { std::env::set_var("SANE_CONFIG_DIR", dir.path().join("settings")) };
        let (tx, rx) = mpsc::channel();
        let root = Path::new(env!("CARGO_MANIFEST_DIR"));
        let worker = root.join("../../target/debug/quirehut-worker");
        assert!(worker.is_file(), "build ff-worker first");
        // A system-provided temporary folder can sit below a symlink.
        #[cfg(unix)]
        let cache = {
            let real = dir.path().join("real-cache");
            std::fs::create_dir(&real).unwrap();
            let link = dir.path().join("cache");
            std::os::unix::fs::symlink(real, &link).unwrap();
            link
        };
        #[cfg(not(unix))]
        let cache = dir.path().join("cache");
        let b = Broker::new(
            std::sync::Arc::new(Quiet(Mutex::new(tx), dir.path().join("saved.pdf"))),
            Places {
                worker,
                config: dir.path().join("config"),
                cache,
                version: "test".into(),
            },
        )
        .unwrap();
        let d = Self {
            b,
            rx: Mutex::new(rx),
            dir,
            _one: one,
        };
        d.plug(1, "");
        Some(d)
    }
    /// Connects this many scanners, with more lines for their settings.
    fn plug(&self, scanners: u32, more: &str) {
        let at = |n: &str| self.dir.path().join("settings").join(n);
        // The network driver must be dropped before the devices are listed.
        // Some SANE test drivers clamp number_of_devices to at least one.
        let drivers = if scanners == 0 { "net\n" } else { "net\ntest\n" };
        std::fs::write(at("dll.conf"), drivers).unwrap();
        std::fs::write(
            at("test.conf"),
            format!("number_of_devices {scanners}\nmode Gray\ndepth 8\nresolution 75\ntest-picture \"Solid white\"\n{more}\n"),
        )
        .unwrap();
    }
    fn call(&self, v: Value) -> Result<Value> {
        match self.b.run(serde_json::from_value(v).unwrap())? {
            Reply::Json(v) => Ok(v),
            _ => panic!(),
        }
    }
    fn pages(&self) -> Vec<(OpenedFile, bool)> {
        let rx = self.rx.lock().unwrap();
        rx.try_iter()
            .filter_map(|e| match e {
                Event::Scanned { file, blank } => Some((*file, blank)),
                _ => None,
            })
            .collect()
    }
    fn job(&self, request: Value) -> Value {
        let id = self.call(json!({"do": "start", "request": request})).unwrap();
        let end = Instant::now() + Duration::from_secs(120);
        loop {
            let s = self.call(json!({"do": "snapshot", "job": id})).unwrap();
            if !matches!(
                s["state"].as_str(),
                Some("queued" | "running" | "verifying" | "committing")
            ) {
                return s;
            }
            assert!(Instant::now() < end, "{s}");
            std::thread::sleep(Duration::from_millis(50));
        }
    }
}
fn order(source: &str, feeder: bool, dpi: u32) -> Value {
    json!({"do": "scan", "order": {"device": "test:0", "source": source, "mode": "Gray", "resolution": dpi, "paper": [283.46, 425.2], "feeder": feeder}})
}
const FEEDER: &str = "Automatic Document Feeder";

#[test]
fn simulated_scanners_deliver_pages_and_can_be_stopped() {
    let Some(d) = Desk::new() else { return };
    let (call, pages) = (|v: Value| d.call(v), || d.pages());
    let l = call(json!({"do": "scanners"})).unwrap();
    assert_eq!((&l["possible"], &l["installed"]), (&json!(true), &json!(true)));
    let id = l["devices"][0]["id"].as_str().unwrap().to_owned();
    assert_eq!(id, "test:0");
    let a = call(json!({"do": "scannerAbilities", "device": id})).unwrap();
    assert_eq!(a["sources"], json!(["Flatbed", "Automatic Document Feeder"]));
    assert!(a["resolutions"].as_array().unwrap().contains(&json!(300)), "{a}");

    assert_eq!(call(order("Flatbed", false, 100)).unwrap(), json!(1));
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

#[test]
fn a_jam_or_a_pulled_cable_says_so_and_the_scanner_works_again() {
    let Some(d) = Desk::new() else { return };
    let said = |r: Result<Value>| r.unwrap_err().to_string();
    assert_eq!(d.call(order(FEEDER, true, 75)).unwrap(), 10);
    assert_eq!(d.pages().len(), 10);
    d.plug(1, "read-status-code \"SANE_STATUS_JAMMED\"");
    assert!(said(d.call(order(FEEDER, true, 75))).contains("jammed"));
    d.plug(1, "read-status-code \"SANE_STATUS_COVER_OPEN\"");
    assert!(said(d.call(order(FEEDER, true, 75))).contains("cover"));
    d.plug(1, "read-status-code \"SANE_STATUS_IO_ERROR\"");
    assert!(said(d.call(order("Flatbed", false, 75))).contains("cable"));
    // Without its cable the scanner is not in the list, and asking it fails instead of waiting.
    d.plug(0, "");
    assert_eq!(d.call(json!({"do": "scanners"})).unwrap()["devices"], json!([]));
    assert!(said(d.call(order("Flatbed", false, 75))).contains("disconnected"));
    assert!(d.pages().is_empty(), "a page that was not finished is no page");
    d.plug(1, "");
    assert_eq!(d.call(json!({"do": "scanners"})).unwrap()["devices"][0]["id"], "test:0");
    assert_eq!(d.call(order("Flatbed", false, 75)).unwrap(), 1);
    assert_eq!(d.pages().len(), 1);
}

/// Two dark cards of a made-up kind on the glass, 85.6 × 54 mm at 100 dots per inch.
fn glass(path: &Path) {
    let i = image::RgbImage::from_fn(827, 1169, |x, y| {
        let card = |l: u32, t: u32| (l..l + 337).contains(&x) && (t..t + 213).contains(&y);
        image::Rgb(if card(80, 100) {
            [30, 80 + (x % 60) as u8, 120]
        } else if card(420, 600) {
            [140, 50 + (y % 60) as u8, 40]
        } else {
            [248, 248, 246]
        })
    });
    i.save(path).unwrap();
}

#[test]
fn cards_are_cut_out_and_printed_in_their_real_size_on_one_page() {
    let Some(d) = Desk::new() else { return };
    let f = d.dir.path().join("glass.png");
    glass(&f);
    let before = std::fs::read(&f).unwrap();
    let opened = d.b.add(vec![f.clone()]);
    let input = json!({"handle": opened[0].handle, "revision": opened[0].revision});
    let parts = d.call(json!({"do": "findThings", "handle": opened[0].handle})).unwrap();
    assert_eq!(parts.as_array().unwrap().len(), 2, "{parts}");
    let cut = |q: &Value| json!([{"op": "density", "ppi": 100}, {"op": "straighten-page", "corners": q}, {"op": "encode", "format": "png"}]);
    // One job cuts both cards; a name may hold dots and takes the place of the name of the file.
    let s = d.job(
        json!({"schema": 1, "inputs": [input, input], "steps": cut(&parts[0]), "pattern": "{stem}.{ext}",
        "names": ["Front no. 1.25", "Back"], "exceptions": [{"input": 1, "steps": cut(&parts[1])}]}),
    );
    let made: Vec<Value> = s["items"]
        .as_array()
        .unwrap()
        .iter()
        .map(|i| {
            let o = &i["outputs"][0];
            let (w, h) = (
                o["facts"]["width"].as_f64().unwrap(),
                o["facts"]["height"].as_f64().unwrap(),
            );
            assert!((w - 337.0).abs() < 7.0 && (h - 213.0).abs() < 7.0, "{o}");
            d.call(json!({"do": "useOutput", "handle": o["handle"], "keep": true}))
                .unwrap()
        })
        .collect();
    assert_eq!(
        (&made[0]["name"], &made[1]["name"]),
        (&json!("Front no. 1.25.png"), &json!("Back.png"))
    );
    for (paper, size) in [([595.28, 841.89], "595.28 x 841.89"), ([612.0, 792.0], "612 x 792")] {
        let s = d.job(json!({"schema": 1, "combine": true, "pattern": "ID card.pdf",
            "inputs": made.iter().map(|m| json!({"handle": m["handle"], "revision": m["revision"]})).collect::<Vec<_>>(),
            "steps": [
                {"op": "assemble", "items": [{"input": 0, "pages": "all", "rotate": 0}, {"input": 1, "pages": "all", "rotate": 0}]},
                {"op": "print-sheets", "setup": {"paper": paper, "columns": 1, "rows": 2, "scale": "actual", "turn": false, "margin": 36}}]}));
        let o = &s["items"][0]["outputs"][0];
        assert_eq!(o["facts"]["pages"], 1, "{s}");
        let out = d.dir.path().join("saved.pdf");
        let g = d.call(json!({"do": "pickSave", "name": "ID card.pdf"})).unwrap()["grant"].clone();
        d.call(json!({"do": "saveDrafts", "handles": [o["handle"]], "grant": g, "conflict": "replace"}))
            .unwrap();
        let tell = |program: &str, args: &[&str]| {
            let o = std::process::Command::new(program)
                .args(args)
                .arg(&out)
                .output()
                .unwrap();
            String::from_utf8_lossy(&o.stdout).into_owned()
        };
        assert!(tell("pdfinfo", &[]).contains(size), "{}", tell("pdfinfo", &[]));
        // Both pictures keep 100 dots per inch on the page, which is the real size of the card.
        let list = tell("pdfimages", &["-list"]);
        let at: Vec<&str> = list
            .lines()
            .skip(2)
            .filter_map(|l| l.split_whitespace().nth(12))
            .collect();
        assert_eq!(at, ["100", "100"], "{list}");
    }
    assert_eq!(std::fs::read(&f).unwrap(), before);
}
