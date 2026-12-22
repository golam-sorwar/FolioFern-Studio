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
    assert!(!t.path().join("out").exists());
}

#[test]
fn password_commands_fail_promptly_without_a_terminal() {
    use std::time::{Duration, Instant};
    let t = folder();
    for input in [Stdio::null, Stdio::piped] {
        for args in [
            &["protect", "photo.jpg", "-o", "out"][..],
            &["sign", "--certificate", "key.p12", "photo.jpg", "-o", "out"],
            &["resize", "--password", "--width", "100", "photo.jpg", "-o", "out"],
        ] {
            // Exercise both null input and an open pipe without letting a prompt hang CI.
            let mut child = Command::new(env!("CARGO_BIN_EXE_foliofern"))
                .args(args)
                .current_dir(t.path())
                .stdin(input())
                .stdout(Stdio::piped())
                .stderr(Stdio::piped())
                .spawn()
                .unwrap();
            let start = Instant::now();
            while child.try_wait().unwrap().is_none() {
                if start.elapsed() > Duration::from_secs(10) {
                    let _ = child.kill();
                    let _ = child.wait();
                    panic!("{} waited for a terminal", args[0]);
                }
                std::thread::sleep(Duration::from_millis(20));
            }
            let output = child.wait_with_output().unwrap();
            assert_eq!(output.status.code(), Some(2));
            let error = String::from_utf8_lossy(&output.stderr);
            assert!(error.contains("needs a terminal"), "{error}");
            assert!(!t.path().join("out").exists());
        }
    }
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
