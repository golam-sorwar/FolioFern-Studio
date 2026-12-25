//! There are no quotas. Limits that remain protect the computer or belong to a file format, and
//! docs/limits-reference.md lists them. These tests keep both statements true.
use ff_broker::*;
use ff_core::*;
use serde_json::{json, Value};
use std::{
    path::{Path, PathBuf},
    sync::Arc,
    time::{Duration, Instant},
};

struct Folder(PathBuf);
impl Shell for Folder {
    fn pick_files(&self, _: bool, _: &[&str]) -> Vec<PathBuf> {
        vec![]
    }
    fn pick_folder(&self) -> Option<PathBuf> {
        Some(self.0.clone())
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
fn app(folder: &Path, home: &Path) -> Arc<Broker> {
    let worker = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../target/debug")
        .join(format!("quirehut-worker{}", std::env::consts::EXE_SUFFIX));
    Broker::new(
        Arc::new(Folder(folder.into())),
        Places {
            worker,
            config: home.join("config"),
            cache: home.join("cache"),
            version: "test".into(),
        },
    )
    .unwrap()
}
fn call(b: &Broker, v: Value) -> Result<Value> {
    match b.run(serde_json::from_value(v).unwrap())? {
        Reply::Json(v) => Ok(v),
        Reply::Pixels(_) => panic!(),
    }
}

#[test]
fn a_folder_and_a_batch_may_hold_any_number_of_files() {
    let (files, home) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    let many = 25_000;
    for i in 0..many {
        std::fs::write(files.path().join(format!("note{i}.txt")), b"x").unwrap();
    }
    let b = app(files.path(), home.path());
    let list = call(&b, json!({"do":"pickInputFolder","recursive":true})).unwrap();
    let list = list.as_array().unwrap();
    assert_eq!(list.len(), many, "no file is left out without a word");
    let inputs: Vec<_> = list
        .iter()
        .map(|f| json!({"handle":f["handle"],"revision":f["revision"]}))
        .collect();
    let job = call(
        &b,
        json!({"do":"start","request":{"schema":1,"inputs":inputs,"steps":[{"op":"office-to-pdf"}]}}),
    )
    .unwrap();
    let s = call(&b, json!({"do":"snapshot","job":job})).unwrap();
    assert_eq!(s["items"].as_array().unwrap().len(), many);
    call(&b, json!({"do":"cancel","job":job})).unwrap();
    b.close();
}

#[test]
fn documents_may_have_more_pages_columns_and_sheets_than_before() {
    let (files, home) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    let b = app(files.path(), home.path());
    let run = |steps: Value| -> Value {
        let j = call(
            &b,
            json!({"do":"start","request":{"schema":1,"inputs":[],"steps":steps}}),
        )
        .unwrap();
        let t = Instant::now();
        loop {
            let s = call(&b, json!({"do":"snapshot","job":j})).unwrap();
            if ["completed", "failed", "cancelled"].contains(&s["state"].as_str().unwrap()) {
                return s["items"][0].clone();
            }
            assert!(t.elapsed() < Duration::from_secs(120));
            std::thread::sleep(Duration::from_millis(50));
        }
    };
    let blank = |pages: usize| json!({"op":"blank-document","width":300,"height":300,"pages":pages});
    let pages = |v: &Value| v["outputs"][0]["facts"]["pages"].as_u64();
    assert_eq!(pages(&run(json!([blank(2500)]))), Some(2500), "2000 was the limit");
    let dense = json!([blank(150), {"op":"n-up","columns":12,"rows":12,"width":600,"height":600,"gap":2}]);
    assert_eq!(pages(&run(dense)), Some(2), "10 columns were the limit");
    let wide =
        json!([blank(1), {"op":"poster","columns":25,"rows":1,"width":200,"height":200,"overlap":10,"cutMarks":true}]);
    assert_eq!(pages(&run(wide)), Some(25), "20 sheets were the limit");
    // What remains says how much is needed and how much there is.
    let slip = run(json!([blank(50_000_000)]));
    assert_eq!(slip["error"]["code"], "memoryBudget", "{slip}");
    assert!(slip["error"]["neededMib"].as_u64() > slip["error"]["budgetMib"].as_u64());
    b.close();
}

/// Every row of the table names a file and the exact text that sets the limit.
#[test]
fn the_list_of_limits_matches_the_code() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let doc = std::fs::read_to_string(root.join("docs/limits-reference.md")).unwrap();
    let mut rows = 0;
    let doc = doc.replace("\\|", "|");
    for l in doc.lines().filter(|l| l.starts_with("| ") && l.contains("`crates/")) {
        let mut code = l.split('`').skip(1).step_by(2);
        let (file, text) = (code.next().unwrap(), code.next().unwrap());
        let source = std::fs::read_to_string(root.join(file)).unwrap_or_else(|_| panic!("{file} is gone"));
        assert!(
            source.contains(text),
            "{file} no longer contains “{text}”; update docs/limits-reference.md"
        );
        assert!(
            [
                "user setting",
                "format limit",
                "safety measure",
                "concurrency",
                "display"
            ]
            .iter()
            .any(|c| l.contains(c)),
            "{l}"
        );
        rows += 1;
    }
    assert!(rows > 30, "{rows}");
}
