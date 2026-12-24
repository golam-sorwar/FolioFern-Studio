//! Screen pictures and recordings, from the pieces the window sends to the file that is saved.
use ff_broker::*;
use image::{ImageFormat, Rgba, RgbaImage};
use serde_json::{json, Value};
use std::{
    io::Cursor,
    path::{Path, PathBuf},
    sync::{Arc, Mutex},
    time::{Duration, Instant},
};

#[derive(Default)]
struct Desk {
    files: Mutex<Vec<PathBuf>>,
    save: Mutex<Option<PathBuf>>,
    asked: Mutex<Vec<String>>,
}
impl Shell for Desk {
    fn pick_files(&self, _: bool, _: &[&str]) -> Vec<PathBuf> {
        self.files.lock().unwrap().clone()
    }
    fn pick_folder(&self) -> Option<PathBuf> {
        None
    }
    fn pick_save(&self, name: &str) -> Option<PathBuf> {
        self.asked.lock().unwrap().push(name.into());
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
struct App {
    b: Arc<Broker>,
    shell: Arc<Desk>,
    dir: tempfile::TempDir,
}
impl App {
    fn new() -> Self {
        let dir = tempfile::tempdir().unwrap();
        let shell = Arc::new(Desk::default());
        let worker = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../target/debug")
            .join(format!("quirehut-worker{}", std::env::consts::EXE_SUFFIX));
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
        Self { b, shell, dir }
    }
    fn call(&self, v: Value) -> Value {
        match self.b.run(serde_json::from_value(v.clone()).unwrap()) {
            Ok(Reply::Json(v)) => v,
            Ok(Reply::Pixels(_)) => panic!("pixels"),
            Err(e) => panic!("{v}: {e:?}"),
        }
    }
    fn take(&self, ask: Value, bytes: &[u8]) -> Result<Value, ff_core::FfError> {
        self.b.take(&ask.to_string(), bytes)
    }
    fn start(&self, made: &str) -> String {
        self.take(json!({"step":"start","made":made}), &[]).unwrap()["take"]
            .as_str()
            .unwrap()
            .to_owned()
    }
    fn piece(&self, take: &str, at: usize, bytes: &[u8]) -> Result<Value, ff_core::FfError> {
        self.take(json!({"step":"piece","take":take,"at":at}), bytes)
    }
    fn choose(&self, name: &str) -> PathBuf {
        let to = self.dir.path().join(name);
        *self.shell.save.lock().unwrap() = Some(to.clone());
        to
    }
    fn run(&self, f: &Value, steps: Value) -> Value {
        let job = self.call(json!({"do":"start","request":{"schema":1,
            "inputs":[{"handle":f["handle"],"revision":f["revision"]}],"steps":steps,"pattern":"{stem}-edited.{ext}"}}));
        let t = Instant::now();
        loop {
            let s = self.call(json!({"do":"snapshot","job":job}));
            if ["completed", "failed", "cancelled"].contains(&s["state"].as_str().unwrap()) {
                assert_eq!(s["state"], "completed", "{s}");
                return s["items"][0]["outputs"][0].clone();
            }
            assert!(t.elapsed() < Duration::from_secs(180));
            std::thread::sleep(Duration::from_millis(30));
        }
    }
}
const WEBM: &[u8] = &[0x1a, 0x45, 0xdf, 0xa3, 1, 2, 3, 4, 5, 6];

#[test]
fn pieces_are_joined_in_their_order_and_saved_where_the_person_chooses() {
    let a = App::new();
    let take = a.start("webm");
    a.piece(&take, 0, &WEBM[..6]).unwrap();
    assert!(a.piece(&take, 0, &WEBM[6..]).is_err(), "a repeated place is refused");
    assert_eq!(a.piece(&take, 6, &WEBM[6..]).unwrap(), 10);

    // Closing the dialog saves nothing and keeps the recording.
    assert_eq!(a.take(json!({"step":"save","take":take}), &[]).unwrap(), Value::Null);
    let to = a.choose("talk.webm");
    let saved = a.take(json!({"step":"save","take":take}), &[]).unwrap();
    assert_eq!(saved["name"], "talk.webm");
    assert_eq!(std::fs::read(&to).unwrap(), WEBM);
    assert_eq!(
        *a.shell.asked.lock().unwrap(),
        ["Screen recording.webm", "Screen recording.webm"]
    );
    // The saved file can be shown in its folder like any other.
    a.call(json!({"do":"revealFile","handle":saved["handle"]}));
}

#[test]
fn only_a_whole_file_of_the_announced_kind_is_kept_or_saved() {
    let a = App::new();
    let to = a.choose("shot.png");
    let empty = a.start("png");
    let other = a.start("png");
    a.piece(&other, 0, b"#!/bin/sh\necho no\n").unwrap();
    for take in [empty, other] {
        for step in ["keep", "save"] {
            assert!(a.take(json!({"step":step,"take":take}), &[]).is_err(), "{step}");
        }
    }
    assert!(!to.exists() && a.shell.asked.lock().unwrap().is_empty());
    assert!(a.take(json!({"step":"start","made":"exe"}), &[]).is_err());
}

#[test]
fn a_piece_that_is_too_large_is_refused_and_a_dropped_take_is_gone() {
    let a = App::new();
    let take = a.start("webm");
    assert!(a.piece(&take, 0, &vec![0; (8 << 20) + 1]).is_err());
    a.piece(&take, 0, WEBM).unwrap();
    a.take(json!({"step":"drop","take":take}), &[]).unwrap();
    assert!(a.piece(&take, WEBM.len(), WEBM).is_err());
    for made_up in ["..", "../../config", "0123"] {
        assert!(a.take(json!({"step":"drop","take":made_up}), &[]).is_err());
    }
}

#[test]
fn a_covered_part_of_a_screen_picture_is_not_in_the_saved_file() {
    let a = App::new();
    // Every pixel differs from its neighbours, so a copy of any of them would show.
    let shot = RgbaImage::from_fn(120, 90, |x, y| Rgba([(x * 2) as u8, (y * 2) as u8, 200, 255]));
    let mut png = Cursor::new(Vec::new());
    shot.write_to(&mut png, ImageFormat::Png).unwrap();
    let take = a.start("png");
    a.piece(&take, 0, png.get_ref()).unwrap();
    let file = a.take(json!({"step":"keep","take":take}), &[]).unwrap();
    assert_eq!(file["name"], "Screen picture.png");

    let output = a.run(
        &file,
        json!([{"op":"orient","mode":"auto"},
            {"op":"obscure","areas":[{"x":20,"y":30,"w":50,"h":25}],"mode":"opaque"},
            {"op":"metadata","policy":"remove-personal"},
            {"op":"encode","format":"png"}]),
    );
    let to = a.choose("covered.png");
    let g = a.call(json!({"do":"pickSave","name":"covered.png"}));
    let r = a.call(json!({"do":"saveDrafts","handles":[output["handle"]],"grant":g["grant"],"conflict":"number"}));
    assert!(r[0]["error"].is_null(), "{r}");

    let saved = image::open(&to).unwrap().to_rgba8();
    assert_eq!(saved.dimensions(), (120, 90));
    for (x, y, p) in saved.enumerate_pixels() {
        if (20..70).contains(&x) && (30..55).contains(&y) {
            assert_eq!(p.0, [0, 0, 0, 255], "covered at {x},{y}");
        } else {
            assert_eq!(p, shot.get_pixel(x, y), "kept at {x},{y}");
        }
    }
}
