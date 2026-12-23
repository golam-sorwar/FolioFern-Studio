//! Fonts a person adds. In a program of its own, because workers learn about the folder once.
use ff_broker::*;
use serde_json::{json, Value};
use std::{
    path::{Path, PathBuf},
    sync::{Arc, Mutex},
};

#[derive(Default)]
struct Chosen(Mutex<Vec<PathBuf>>);
impl Shell for Chosen {
    fn pick_files(&self, _: bool, _: &[&str]) -> Vec<PathBuf> {
        self.0.lock().unwrap().clone()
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
    fn emit(&self, _: Event) {}
}

#[test]
fn an_added_font_is_checked_kept_and_offered() {
    let dir = tempfile::tempdir().unwrap();
    let worker = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../target/debug")
        .join(format!("quirehut-worker{}", std::env::consts::EXE_SUFFIX));
    let shell = Arc::new(Chosen::default());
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
    let call = |v: Value| match b.run(serde_json::from_value(v).unwrap()) {
        Ok(Reply::Json(v)) => Ok(v),
        Ok(_) => panic!(),
        Err(e) => Err(e),
    };
    let has = |v: &Value, n: &str| v.as_array().unwrap().iter().any(|x| x == n);
    let wide = |s: &str| s.encode_utf16().flat_map(u16::to_be_bytes).collect::<Vec<u8>>();
    // A name that no computer has.
    let mut font = include_bytes!("../../../assets/fonts/NotoSansBengali-Regular.ttf").to_vec();
    let (from, to) = (wide("Noto Sans"), wide("Made Here"));
    for i in 0..font.len() - from.len() {
        if font[i..i + from.len()] == from {
            font[i..i + from.len()].copy_from_slice(&to);
        }
    }
    let name = "Made Here Bengali";
    let file = dir.path().join("mine.ttf");
    std::fs::write(&file, &font).unwrap();
    assert!(!has(&call(json!({"do":"fonts"})).unwrap(), name));
    assert_eq!(call(json!({"do":"addFont"})).unwrap(), Value::Null, "nothing chosen");
    *shell.0.lock().unwrap() = vec![file.clone()];
    assert!(has(&call(json!({"do":"addFont"})).unwrap(), name));
    assert!(has(&call(json!({"do":"fonts"})).unwrap(), name));
    assert_eq!(call(json!({"do":"addedFonts"})).unwrap(), json!(["mine.ttf"]));
    assert_eq!(std::fs::read(&file).unwrap(), font, "the original stays");

    let bad = dir.path().join("bad.ttf");
    std::fs::write(&bad, b"not a font").unwrap();
    *shell.0.lock().unwrap() = vec![bad];
    assert!(call(json!({"do":"addFont"})).is_err());
    assert_eq!(call(json!({"do":"addedFonts"})).unwrap(), json!(["mine.ttf"]));

    assert!(call(json!({"do":"removeFont","name":"../settings.json"})).is_err());
    call(json!({"do":"removeFont","name":"mine.ttf"})).unwrap();
    assert!(!has(&call(json!({"do":"fonts"})).unwrap(), name));
}
