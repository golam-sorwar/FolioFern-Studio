//! T12: the command line shares the application's operations, limits and exit codes.
use std::{
    path::Path,
    process::{Command, Output, Stdio},
};

fn run(dir: &Path, args: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_foliofern"))
        .args(args)
        .current_dir(dir)
        .stdin(Stdio::null())
        .output()
        .unwrap()
}
fn json(o: &Output) -> serde_json::Value {
    serde_json::from_slice(&o.stdout).unwrap_or_else(|e| panic!("{e}: {}", String::from_utf8_lossy(&o.stderr)))
}
fn folder() -> tempfile::TempDir {
    let t = tempfile::tempdir().unwrap();
    let img = image::RgbImage::from_fn(900, 600, |x, y| {
        image::Rgb([(x / 4) as u8, (y / 3) as u8, (x * y % 97) as u8])
    });
    img.save(t.path().join("photo.jpg")).unwrap();
    img.save(t.path().join("chart.png")).unwrap();
    std::fs::write(t.path().join("broken.jpg"), b"\xff\xd8\xff\xe0 not a picture").unwrap();
    t
}

#[test]
fn resize_reports_json_and_keeps_the_original() {
    let t = folder();
    let before = std::fs::read(t.path().join("photo.jpg")).unwrap();
    let o = run(
        t.path(),
        &["resize", "--width", "300", "photo.jpg", "-o", "out", "--json"],
    );
    assert_eq!(o.status.code(), Some(0));
    assert_eq!(json(&o)["items"][0]["outputs"][0]["name"], "photo-300x200.jpg");
    assert_eq!(
        image::image_dimensions(t.path().join("out/photo-300x200.jpg")).unwrap(),
        (300, 200)
    );
    assert_eq!(std::fs::read(t.path().join("photo.jpg")).unwrap(), before);
}

#[test]
fn a_failed_file_does_not_stop_the_rest() {
    let t = folder();
    let o = run(
        t.path(),
        &[
            "compress",
            "--max",
            "30KB",
            "photo.jpg",
            "broken.jpg",
            "-o",
            "out",
            "--json",
        ],
    );
    assert_eq!(o.status.code(), Some(1));
    let r = json(&o);
    assert_eq!(r["items"][0]["state"], "completed");
    assert_eq!(r["items"][1]["state"], "failed");
    assert!(
        std::fs::metadata(t.path().join("out/photo-compressed.jpg"))
            .unwrap()
            .len()
            <= 30_000
    );
}

#[test]
fn a_document_meets_a_limit_or_says_what_was_closest() {
    let t = folder();
    let ok = |args: &[&str]| assert_eq!(run(t.path(), args).status.code(), Some(0), "{args:?}");
    ok(&["merge", "chart.png", "-o", "in", "--name", "chart.pdf"]);
    let size = |f: &str| std::fs::metadata(t.path().join(f)).unwrap().len();
    ok(&["compress", "--under", "40KB", "in/chart.pdf", "-o", "under"]);
    let n = size("under/chart-compressed.pdf");
    assert!(n < 40_000 && n > 36_000, "{n}");
    let o = run(
        t.path(),
        &[
            "compress",
            "--max",
            "20KB",
            "--dpi",
            "96",
            "--quality",
            "75",
            "in/chart.pdf",
            "-o",
            "kept",
            "--json",
        ],
    );
    let e = &json(&o)["items"][0]["error"];
    assert_eq!(
        (o.status.code(), &e["code"]),
        (Some(1), &serde_json::json!("sizeUnreachable"))
    );
    assert_eq!(
        (&e["dpi"], &e["quality"]),
        (&serde_json::json!(96), &serde_json::json!(75))
    );
    assert!(e["smallestBytes"].as_u64().unwrap() > 20_000);
    let both = ["compress", "--max", "1KB", "--under", "1KB", "in/chart.pdf", "-o", "x"];
    assert_eq!(run(t.path(), &both).status.code(), Some(2));
}

#[test]
fn dry_runs_write_nothing_and_bad_requests_exit_with_2() {
    let t = folder();
    let o = run(
        t.path(),
        &[
            "convert",
            "--to",
            "webp",
            "photo.jpg",
            "-o",
            "out",
            "--dry-run",
            "--json",
        ],
    );
    assert_eq!((o.status.code(), json(&o)["dryRun"].as_bool()), (Some(0), Some(true)));
    assert!(!t.path().join("out").exists());
    for bad in [
        vec!["convert", "--to", "nonsense", "photo.jpg", "-o", "out"],
        vec!["resize", "--width", "10", "missing.jpg", "-o", "out"],
        vec![
            "resize",
            "--width",
            "10",
            "photo.jpg",
            "-o",
            "out",
            "--name",
            "../{stem}.{ext}",
        ],
        vec![
            "do",
            "--steps",
            r#"[{"op":"protect","user":"open sesame","owner":"","allow":{}}]"#,
            "photo.jpg",
            "-o",
            "out",
        ],
    ] {
        assert_eq!(run(t.path(), &bad).status.code(), Some(2), "{bad:?}");
    }
    // A password prompt needs a terminal and never falls back to something weaker.
    assert_eq!(
        run(t.path(), &["protect", "photo.jpg", "-o", "out"]).status.code(),
        Some(2)
    );
}

#[test]
fn recipes_merge_and_conflicts() {
    let t = folder();
    let recipe = r#"{"version":1,"input":"image","steps":[{"op":"resize","longest":120},{"op":"encode","format":"png"}],"output":{"name":"{stem}-small.{ext}","conflict":"number"}}"#;
    std::fs::write(t.path().join("small.json"), recipe).unwrap();
    for _ in 0..2 {
        assert_eq!(
            run(t.path(), &["run", "--recipe", "small.json", "photo.jpg", "-o", "out"])
                .status
                .code(),
            Some(0)
        );
    }
    assert!(t.path().join("out/photo-small.png").is_file() && t.path().join("out/photo-small (2).png").is_file());
    let o = run(t.path(), &["merge", "photo.jpg", "chart.png", "-o", "out", "--json"]);
    assert_eq!(json(&o)["items"][0]["outputs"][0]["facts"]["pages"], 2);
    let i = run(t.path(), &["inspect", "out/photo-merged.pdf", "--json"]);
    assert_eq!(json(&i)["files"][0]["info"]["pages"].as_array().unwrap().len(), 2);
}
