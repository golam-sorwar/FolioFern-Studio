//! T12: the command line shares the application's operations, limits and exit codes.
use std::{
    path::Path,
    process::{Command, Output, Stdio},
};

fn run(dir: &Path, args: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_quirehut-cli"))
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
            let mut child = Command::new(env!("CARGO_BIN_EXE_quirehut-cli"))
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

#[test]
fn folders_requirements_and_archives_work_without_the_window() {
    let t = folder();
    let at = |p: &str| t.path().join(p);
    std::fs::create_dir_all(at("photos/more")).unwrap();
    std::fs::rename(at("photo.jpg"), at("photos/photo.jpg")).unwrap();
    std::fs::rename(at("chart.png"), at("photos/more/chart.png")).unwrap();
    std::fs::write(
        at("needs.json"),
        r##"{"format":"jpeg","width":300,"height":300,"maxBytes":40000,"background":"#ffffff"}"##,
    )
    .unwrap();
    let base = [
        "prepare",
        "--needs",
        "needs.json",
        "photos",
        "--recursive",
        "--name",
        "p-{n}.{ext}",
        "--json",
    ];
    let with = |more: &[&str]| run(t.path(), &[&base[..], more].concat());

    let plan = with(&["-o", "photos/done", "--dry-run"]);
    let names: Vec<_> = json(&plan)["items"]
        .as_array()
        .unwrap()
        .iter()
        .map(|i| i["name"].clone())
        .collect();
    assert_eq!(names, ["p-1.jpg", "p-2.jpg"]);
    assert!(!at("photos/done").exists());

    let o = with(&["-o", "photos/done"]);
    assert_eq!(o.status.code(), Some(0), "{}", String::from_utf8_lossy(&o.stderr));
    let checks = json(&o)["items"][0]["outputs"][0]["checks"].clone();
    assert!(
        checks.as_array().unwrap().len() > 5 && !checks.to_string().contains("failed"),
        "{checks}"
    );
    // The results folder lies inside the input folder and is left out the next time.
    let again = json(&with(&["-o", "photos/done", "--dry-run"]));
    assert_eq!(again["items"].as_array().unwrap().len(), 2);
    assert_eq!(again["items"][0]["exists"], true);

    let o = with(&["-o", "packed", "--zip", "photos"]);
    assert_eq!(o.status.code(), Some(0));
    let b = std::fs::read(at("packed/photos.zip")).unwrap();
    assert!(b.starts_with(b"PK") && b.windows(7).any(|w| w == b"p-2.jpg"));
    assert_eq!(std::fs::read_dir(at("packed")).unwrap().count(), 1);

    std::fs::write(at("needs.json"), r#"{"format":"png","minQuality":80}"#).unwrap();
    let o = with(&["-o", "never"]);
    assert_eq!(o.status.code(), Some(2));
    assert!(String::from_utf8_lossy(&o.stderr).contains("full quality") && !at("never").exists());
}

#[test]
fn languages_are_listed_and_missing_ones_are_named() {
    let t = folder();
    let o = run(t.path(), &["languages", "--search", "bangla", "--json"]);
    assert_eq!(o.status.code(), Some(0));
    let v = json(&o);
    assert_eq!(v["languages"]["models"][0]["id"], "ben");
    assert_eq!(v["languages"]["models"].as_array().unwrap().len(), 1);
    assert_eq!(v["sources"].as_array().unwrap().len(), 3);
    let o = run(
        t.path(),
        &["recognise", "chart.png", "-l", "eng,cym", "--to", "text", "-o", "out"],
    );
    // Some computers have every language, and then none can be missing.
    let welsh = json(&run(t.path(), &["languages", "--search", "welsh", "--json"]));
    if welsh["languages"]["installed"].as_array().unwrap().is_empty() {
        assert_eq!(o.status.code(), Some(1));
        assert!(String::from_utf8_lossy(&o.stderr).contains("ocr-cym"));
    } else {
        // The picture is a pattern without words. Only noise can be taken for some, which differs between builds.
        let said = String::from_utf8_lossy(&o.stderr);
        assert!(!said.contains("ocr-cym"), "{said}");
        assert!(
            o.status.code() == Some(0) || said.contains("no text was found"),
            "{said}"
        );
    }
    let o = run(t.path(), &["recognise", "chart.png", "-l", "../eng", "-o", "out"]);
    assert_eq!(o.status.code(), Some(2), "{}", String::from_utf8_lossy(&o.stderr));
}

#[test]
fn markdown_files_become_pdfs_with_the_pictures_that_were_given() {
    let t = folder();
    let d = t.path();
    std::fs::write(d.join("One.MD"), "# One\n\n![Chart](pictures/chart.png)\n").unwrap();
    std::fs::write(d.join("two.mdown"), "# Two\n\n![Chart](secret.png)\n").unwrap();
    let args = "markdown One.MD two.mdown --with chart.png --paper a5 --contents --size 12 -o out --json";
    let o = run(d, &args.split(' ').collect::<Vec<_>>());
    assert_eq!(o.status.code(), Some(0), "{}", String::from_utf8_lossy(&o.stderr));
    let j = json(&o);
    assert_eq!(j["items"][0]["outputs"][0]["name"], "One.pdf");
    assert_eq!(j["items"][1]["outputs"][0]["name"], "two.pdf");
    let notes = |i: usize| j["items"][i]["outputs"][0]["facts"]["warnings"].to_string();
    assert!(!notes(0).contains("files-not-chosen"), "{}", notes(0));
    assert!(notes(1).contains("secret.png"), "{}", notes(1));
    assert!(std::fs::read(d.join("out/One.pdf")).unwrap().starts_with(b"%PDF"));
    let bad = run(d, &["markdown", "One.MD", "--paper", "round", "-o", "out"]);
    assert_eq!(bad.status.code(), Some(2));
}

#[test]
fn copying_compares_every_file_and_moves_only_when_asked() {
    let t = folder();
    let at = |p: &str| t.path().join(p);
    std::fs::create_dir_all(at("card/day one")).unwrap();
    std::fs::create_dir(at("disk")).unwrap();
    std::fs::rename(at("photo.jpg"), at("card/day one/photo.jpg")).unwrap();
    std::fs::rename(at("chart.png"), at("card/chart.png")).unwrap();
    let o = run(t.path(), &["copy", "card", "--to", "disk", "--dry-run", "--json"]);
    assert_eq!(
        (o.status.code(), json(&o)["plan"]["files"].as_u64()),
        (Some(0), Some(2))
    );
    assert!(!at("disk/card").exists());
    let o = run(
        t.path(),
        &["copy", "card", "--to", "disk", "--report", "list.csv", "--json"],
    );
    assert_eq!(o.status.code(), Some(0), "{}", String::from_utf8_lossy(&o.stderr));
    assert_eq!(json(&o)["result"]["done"], 2);
    let same =
        |p: &str| std::fs::read(at(&format!("disk/card/{p}"))).ok() == std::fs::read(at(&format!("card/{p}"))).ok();
    assert!(same("chart.png") && same("day one/photo.jpg"));
    let list = std::fs::read_to_string(at("list.csv")).unwrap();
    assert!(list.contains("day one/photo.jpg") && !list.contains(t.path().to_str().unwrap()));
    // An old list isn't written over, and that is said before anything is copied.
    let o = run(t.path(), &["copy", "card", "--to", "disk", "--report", "list.csv"]);
    assert_eq!(o.status.code(), Some(2));
    let o = run(t.path(), &["copy", "card/chart.png", "--to", "disk", "--move"]);
    assert_eq!(o.status.code(), Some(0));
    assert!(at("disk/chart.png").exists() && !at("card/chart.png").exists());
    let o = run(t.path(), &["copy", "card", "broken.jpg", "--to", "disk"]);
    assert_eq!(o.status.code(), Some(2));
}
#[test]
fn markdown_files_become_other_documents_and_the_losses_are_said_first() {
    let t = folder();
    let d = t.path();
    let src = "---\ntitle: One\n---\n# One\n\n![c](pictures/chart.png)\n\n```mermaid\nflowchart LR\n A --> B\n```\n\n## Two\n\ntext\n";
    std::fs::write(d.join("One.md"), src).unwrap();
    std::fs::write(d.join("own.css"), "h1{color:#aa0000;position:fixed}").unwrap();
    for (to, ending, start) in [
        ("docx", "docx", &b"PK"[..]),
        ("html", "html", b"<!DOCTYPE html>"),
        ("html-files", "zip", b"PK"),
        ("markdown", "zip", b"PK"),
        ("svg", "svg", b"<svg"),
        ("png", "png", b"\x89PNG"),
        ("jpeg", "jpg", b"\xff\xd8"),
    ] {
        let args = format!("markdown One.md --with chart.png --to {to} -o {to}");
        let o = run(d, &args.split(' ').collect::<Vec<_>>());
        let said = String::from_utf8_lossy(&o.stderr).into_owned();
        assert_eq!(o.status.code(), Some(0), "{to}: {said}");
        let made: Vec<_> = std::fs::read_dir(d.join(to)).unwrap().flatten().collect();
        assert_eq!(made.len(), 1, "{to}");
        assert!(made[0].file_name().to_string_lossy().ends_with(ending), "{:?}", made[0]);
        assert!(std::fs::read(made[0].path()).unwrap().starts_with(start), "{to}");
        assert_eq!(
            said.starts_with("note: "),
            !matches!(to, "png" | "jpeg"),
            "{to}: {said}"
        );
    }
    let args = "markdown One.md --with chart.png --with own.css --template report -o report --json";
    let o = run(d, &args.split(' ').collect::<Vec<_>>());
    let facts = json(&o)["items"][0]["outputs"][0]["facts"].clone();
    assert_eq!(facts["pages"], 3, "a cover, the contents and the text: {facts}");
    assert!(facts.to_string().contains("own.css, line 1"), "{facts}");
    let bad = run(d, &["markdown", "One.md", "--to", "doc", "-o", "out"]);
    assert_ne!(bad.status.code(), Some(0));
    // Files of the same name in two folders are told apart, and a file without `--with` is named.
    for n in ["x", "y"] {
        std::fs::create_dir(d.join(n)).unwrap();
    }
    std::fs::copy(d.join("chart.png"), d.join("x/pic.png")).unwrap();
    std::fs::copy(d.join("photo.jpg"), d.join("y/pic.png")).unwrap();
    std::fs::write(d.join("Same.md"), "![a](x/pic.png) ![b](y/pic.png)\n").unwrap();
    let args = "markdown Same.md --with x/pic.png --with y/pic.png --to markdown -o same --json";
    let o = run(d, &args.split(' ').collect::<Vec<_>>());
    let told = json(&o)["items"][0]["outputs"][0]["facts"]["warnings"].to_string();
    assert!(!told.contains("files-not-chosen"), "{told}");
    let b = std::fs::read(d.join("same/Same.zip")).unwrap();
    let has = |n: &[u8]| b.windows(n.len()).any(|w| w == n);
    assert!(has(b"assets/x_pic.png") && has(b"assets/y_pic.png"));
    let bad = run(
        d,
        &["markdown", "One.md", "--with", "chart.png", "photo.jpg", "-o", "out"],
    );
    assert!(String::from_utf8_lossy(&bad.stderr).contains("photo.jpg is no Markdown file"));
    assert_eq!(std::fs::read_to_string(d.join("One.md")).unwrap(), src);
}

/// Windows gives the first thread 1 MB, so the command must not depend on it. A quarter of that shows it everywhere.
#[cfg(target_os = "linux")]
#[test]
fn the_command_needs_little_room_on_the_first_stack() {
    let output = Command::new("sh")
        .args([
            "-c",
            "ulimit -s 256; exec \"$0\" --version",
            env!("CARGO_BIN_EXE_quirehut-cli"),
        ])
        .output()
        .unwrap();
    assert!(output.status.success(), "{output:?}");
}

#[test]
fn the_command_reports_its_installed_name() {
    let output = Command::new(env!("CARGO_BIN_EXE_quirehut-cli"))
        .arg("--version")
        .output()
        .unwrap();
    assert!(output.status.success());
    assert_eq!(
        String::from_utf8(output.stdout).unwrap().trim(),
        concat!("quirehut-cli ", env!("CARGO_PKG_VERSION"))
    );
}

#[test]
fn q03_cli_runs_versioned_recipe_and_retries_only_failed_items() {
    let t = folder();
    let d = t.path();
    let recipe = serde_json::json!({
        "version": 1,
        "input": "image",
        "steps": [
            {"op": "resize", "width": 200, "height": 200, "mode": "fit"},
            {"op": "encode", "format": "jpeg", "quality": 80}
        ],
        "output": {"name": "{stem}-out.{ext}", "conflict": "number"},
        "params": {"profileVersion": 1, "preset": "web-thumb"}
    });
    std::fs::write(d.join("recipe.json"), serde_json::to_vec_pretty(&recipe).unwrap()).unwrap();

    // Dry run emits versioned JSON with params and creates no files.
    let dry = run(
        d,
        &[
            "run",
            "--recipe",
            "recipe.json",
            "photo.jpg",
            "broken.jpg",
            "-o",
            "out",
            "--dry-run",
            "--json",
        ],
    );
    assert_eq!(dry.status.code(), Some(0));
    let dry_json = json(&dry);
    assert_eq!(dry_json["version"], 1);
    assert_eq!(dry_json["dryRun"], true);
    assert_eq!(dry_json["params"]["preset"], "web-thumb");
    assert!(!d.join("out").exists());

    // Real run: photo.jpg succeeds, broken.jpg fails with stable errorCode.
    let first = run(
        d,
        &[
            "run",
            "--recipe",
            "recipe.json",
            "photo.jpg",
            "broken.jpg",
            "-o",
            "out",
            "--state",
            "job-state.json",
            "--json",
        ],
    );
    assert_eq!(first.status.code(), Some(1));
    let r1 = json(&first);
    assert_eq!(r1["version"], 1);
    assert_eq!(r1["summary"]["completed"], 1);
    assert_eq!(r1["summary"]["failed"], 1);
    assert_eq!(r1["items"][0]["state"], "completed");
    assert_eq!(r1["items"][1]["state"], "failed");
    assert!(r1["items"][1]["errorCode"].as_str().is_some_and(|c| !c.is_empty()));

    // Verify state file exists and contains no raw binary content or secrets.
    let state_text = std::fs::read_to_string(d.join("job-state.json")).unwrap();
    assert!(!state_text.contains("password") && state_text.contains("broken.jpg"));
    let first_mtime = std::fs::metadata(d.join("out/photo-out.jpg"))
        .unwrap()
        .modified()
        .unwrap();

    // Fix broken.jpg and retry only failed items after restart.
    std::fs::copy(d.join("photo.jpg"), d.join("broken.jpg")).unwrap();
    let retry = run(
        d,
        &[
            "run",
            "--recipe",
            "recipe.json",
            "photo.jpg",
            "broken.jpg",
            "-o",
            "out",
            "--retry-failed",
            "job-state.json",
            "--json",
        ],
    );
    assert_eq!(retry.status.code(), Some(0));
    let r2 = json(&retry);
    assert_eq!(r2["items"].as_array().unwrap().len(), 1, "only failed item must rerun");
    assert_eq!(r2["items"][0]["input"], "broken.jpg");
    assert_eq!(r2["items"][0]["state"], "completed");
    assert!(d.join("out/broken-out.jpg").is_file());
    assert_eq!(
        std::fs::metadata(d.join("out/photo-out.jpg"))
            .unwrap()
            .modified()
            .unwrap(),
        first_mtime,
        "already completed output must not be rewritten"
    );
}

#[test]
fn d02_d04_v02_cli_reconciles_mandatory_fixture_exports_xlsx_and_checks_tolerance() {
    let t = tempfile::tempdir().unwrap();
    let d = t.path();
    let left_csv = "ID,Amount\n001,10.00\n002,20.00\n003,30.00\n004,40.00\n004,41.00\n,99.00\n";
    let right_csv = "ID,Amount\n001,10.00\n002,20.01\n005,50.00\n004,40.00\n";
    std::fs::write(d.join("left.csv"), left_csv).unwrap();
    std::fs::write(d.join("right.csv"), right_csv).unwrap();

    // Exact mode: exit code 1 (differences found), pure JSON stdout, exports multi-sheet XLSX & CSV.
    let exact = run(
        d,
        &[
            "data",
            "left.csv",
            "right.csv",
            "--key",
            "ID",
            "--amount",
            "Amount",
            "--currency",
            "EUR",
            "--xlsx",
            "exceptions.xlsx",
            "--csv",
            "exceptions.csv",
            "--json",
        ],
    );
    assert_eq!(
        exact.status.code(),
        Some(1),
        "{}",
        String::from_utf8_lossy(&exact.stderr)
    );
    let r = json(&exact);
    assert_eq!(r["summary"]["matched"], 1);
    assert_eq!(r["summary"]["changed"], 1);
    assert_eq!(r["summary"]["leftOnly"], 1);
    assert_eq!(r["summary"]["rightOnly"], 1);
    assert_eq!(r["summary"]["ambiguousGroups"], 1);
    assert_eq!(r["summary"]["ambiguousLeftRows"], 2);
    assert_eq!(r["summary"]["ambiguousRightRows"], 1);
    assert_eq!(r["summary"]["invalidLeftRows"], 1);
    assert_eq!(r["summary"]["leftAccountedRows"], 6);
    assert_eq!(r["summary"]["rightAccountedRows"], 4);
    assert!(d.join("exceptions.xlsx").is_file());
    assert!(d.join("exceptions.csv").is_file());

    // Inclusive EUR 0.01 tolerance moves ONLY 002 to matched; 004 remains ambiguous!
    let tol = run(
        d,
        &[
            "data",
            "left.csv",
            "right.csv",
            "--key",
            "ID",
            "--amount",
            "Amount",
            "--currency",
            "EUR",
            "--tolerance",
            "0.01",
            "--json",
        ],
    );
    assert_eq!(tol.status.code(), Some(1));
    let r2 = json(&tol);
    assert_eq!(r2["summary"]["matched"], 2);
    assert_eq!(r2["summary"]["changed"], 0);
    assert_eq!(r2["summary"]["ambiguousGroups"], 1);
}

#[test]
fn c01_c04_f01_cli_compare_and_rename_exit_codes_and_undo() {
    let t = tempfile::tempdir().unwrap();
    let d = t.path();
    std::fs::write(d.join("a.json"), r#"{"b": 2, "a": 1, "list": [1, 2]}"#).unwrap();
    std::fs::write(d.join("b.json"), r#"{"a": 1, "b": 2, "list": [1, 2]}"#).unwrap();
    std::fs::write(d.join("c.json"), r#"{"a": 1, "b": 2, "list": [2, 1]}"#).unwrap();

    // Reordered JSON keys compare equal -> exit 0.
    let eq = run(d, &["compare", "a.json", "b.json", "--json"]);
    assert_eq!(eq.status.code(), Some(0));
    assert_eq!(json(&eq)["equal"], true);

    // Reordered JSON arrays differ -> exit 1 + Markdown report generated.
    let diff = run(d, &["compare", "a.json", "c.json", "--report", "diff.md", "--json"]);
    assert_eq!(diff.status.code(), Some(1));
    assert_eq!(json(&diff)["equal"], false);
    assert!(std::fs::read_to_string(d.join("diff.md")).unwrap().contains("/list"));

    // F01 CLI batch rename: swap x.txt <-> y.txt, then undo.
    std::fs::write(d.join("x.txt"), b"from-x").unwrap();
    std::fs::write(d.join("y.txt"), b"from-y").unwrap();
    std::fs::write(
        d.join("rules.json"),
        r#"[{"kind":"mapping","pairs":{"x.txt":"y.txt","y.txt":"x.txt"}}]"#,
    )
    .unwrap();
    let applied = run(
        d,
        &[
            "rename",
            "x.txt",
            "y.txt",
            "--rules",
            "rules.json",
            "--apply",
            "--manifest",
            "undo.json",
            "--json",
        ],
    );
    assert_eq!(applied.status.code(), Some(0));
    assert_eq!(std::fs::read(d.join("x.txt")).unwrap(), b"from-y");
    assert_eq!(std::fs::read(d.join("y.txt")).unwrap(), b"from-x");

    let undone = run(d, &["rename", "--undo", "undo.json", "--json"]);
    assert_eq!(undone.status.code(), Some(0));
    assert_eq!(std::fs::read(d.join("x.txt")).unwrap(), b"from-x");
    assert_eq!(std::fs::read(d.join("y.txt")).unwrap(), b"from-y");
}

#[test]
fn f02_f04_x01_cli_compares_folders_packs_a_zip_and_resumes_a_manifest() {
    let t = tempfile::tempdir().unwrap();
    let d = t.path();
    std::fs::create_dir_all(d.join("left")).unwrap();
    std::fs::create_dir_all(d.join("right")).unwrap();
    std::fs::write(d.join("left/a.txt"), b"aaaa").unwrap();
    std::fs::write(d.join("right/a.txt"), b"bbbb").unwrap();
    let cmp = run(d, &["folders", "left", "right", "--content", "--json"]);
    assert_eq!(cmp.status.code(), Some(1), "{}", String::from_utf8_lossy(&cmp.stderr));
    assert_eq!(json(&cmp)["summary"]["changed"], 1);

    std::fs::write(d.join("note.txt"), "বাংলা").unwrap();
    let made = run(d, &["archive", "create", "note.txt", "-o", "notes.zip", "--json"]);
    assert_eq!(made.status.code(), Some(0), "{}", String::from_utf8_lossy(&made.stderr));
    let listed = run(d, &["archive", "list", "notes.zip", "--json"]);
    assert_eq!(
        listed.status.code(),
        Some(0),
        "{}",
        String::from_utf8_lossy(&listed.stderr)
    );
    assert!(json(&listed)["entries"].as_u64().unwrap() >= 1);
    let seven = run(
        d,
        &["archive", "create", "note.txt", "-o", "notes.7z", "--format", "7z"],
    );
    assert_eq!(seven.status.code(), Some(2));
    assert!(!d.join("notes.7z").exists());

    std::fs::create_dir_all(d.join("send")).unwrap();
    std::fs::write(d.join("send/note.txt"), b"hello").unwrap();
    let manifest = run(d, &["manifest", "build", "send", "-o", "manifest.json", "--json"]);
    assert_eq!(
        manifest.status.code(),
        Some(0),
        "{}",
        String::from_utf8_lossy(&manifest.stderr)
    );
    std::fs::create_dir_all(d.join("dest")).unwrap();
    let receive = || {
        run(
            d,
            &[
                "manifest",
                "receive",
                "manifest.json",
                "send",
                "dest",
                "--state",
                "state.json",
                "--apply",
                "--policy",
                "review",
                "--json",
            ],
        )
    };
    let first = receive();
    assert_eq!(
        first.status.code(),
        Some(0),
        "{}",
        String::from_utf8_lossy(&first.stderr)
    );
    assert_eq!(std::fs::read(d.join("dest/note.txt")).unwrap(), b"hello");
    let second = receive();
    assert_eq!(
        second.status.code(),
        Some(0),
        "{}",
        String::from_utf8_lossy(&second.stderr)
    );
    assert_eq!(json(&second)["already"], 1);
    assert_eq!(json(&second)["copied"], 0);
}

#[test]
fn a_receive_says_what_did_not_arrive_and_its_preview_reads_the_saved_progress() {
    let t = tempfile::tempdir().unwrap();
    let d = t.path();
    std::fs::create_dir_all(d.join("send")).unwrap();
    std::fs::create_dir_all(d.join("dest")).unwrap();
    std::fs::create_dir_all(d.join("taken")).unwrap();
    std::fs::write(d.join("send/note.txt"), b"hello").unwrap();
    std::fs::write(d.join("taken/note.txt"), b"other").unwrap();
    let made = run(d, &["manifest", "build", "send", "-o", "manifest.json"]);
    assert_eq!(made.status.code(), Some(0), "{}", String::from_utf8_lossy(&made.stderr));
    let receive = |dest: &str, more: &[&str]| {
        let mut args = vec![
            "manifest",
            "receive",
            "manifest.json",
            "send",
            dest,
            "--state",
            "state.json",
            "--json",
        ];
        args.extend_from_slice(more);
        run(d, &args)
    };
    for policy in ["review", "skip"] {
        let out = receive("taken", &["--apply", "--policy", policy]);
        assert_eq!(out.status.code(), Some(1), "{}", String::from_utf8_lossy(&out.stdout));
        let said = json(&out);
        assert_eq!(
            (&said["copied"], &said["conflicts"], &said["failed"]),
            (&0.into(), &1.into(), &0.into())
        );
        assert_eq!(said["skipped"], u64::from(policy == "skip"));
    }
    assert_eq!(std::fs::read(d.join("taken/note.txt")).unwrap(), b"other");

    assert_eq!(receive("dest", &["--apply"]).status.code(), Some(0));
    let seen = receive("dest", &[]);
    assert_eq!(seen.status.code(), Some(0), "{}", String::from_utf8_lossy(&seen.stdout));
    assert_eq!(
        (&json(&seen)["pending"], &json(&seen)["already"]),
        (&0.into(), &1.into())
    );
}

/// Scans often lie on their side. Without being asked, the words are still read.
#[test]
fn a_page_that_lies_on_its_side_is_read_without_being_asked() {
    let t = folder();
    let script = r#"
import sys
from PIL import Image, ImageDraw, ImageFont
page = Image.new('L', (1654, 2339), 245); d = ImageDraw.Draw(page)
font = ImageFont.load_default(44)
lines = ['Delivery receipt', 'Received from the harbour supplies', 'Twelve boxes of paper and four of envelopes',
    'Checked and signed at the front desk', 'Please keep this for your records', 'Every parcel was counted twice']
for i, line in enumerate(lines * 3):
    d.text((160, 200 + i * 90), line, 20, font)
page.rotate(90, expand=True).save(sys.argv[1], dpi=(200, 200))
"#;
    let made = Command::new("python3")
        .args(["-I", "-c", script])
        .arg(t.path().join("side.png"))
        .output()
        .unwrap();
    assert!(made.status.success(), "{}", String::from_utf8_lossy(&made.stderr));
    let read = |more: &[&str], folder: &str| {
        let mut args = vec!["recognise", "side.png", "--to", "text", "-o", folder];
        args.extend(more);
        let o = run(t.path(), &args);
        assert_eq!(o.status.code(), Some(0), "{}", String::from_utf8_lossy(&o.stderr));
        std::fs::read_to_string(t.path().join(folder).join("side.txt")).unwrap()
    };
    let found = read(&[], "found");
    assert!(found.contains("Checked and signed at the front desk"), "{found}");
    let lying = read(&["--as-it-is"], "lying");
    assert!(!lying.contains("Checked and signed"), "{lying}");
}

/// A download that stopped half way leaves no list of objects, but the pages it got that far are still whole.
#[test]
fn a_file_cut_off_before_its_list_can_be_repaired() {
    let t = tempfile::tempdir().unwrap();
    let text = "BT /F 12 Tf 20 100 Td (Kept words) Tj ET";
    let mut b = b"%PDF-1.7\n".to_vec();
    for (n, body) in [
        (3, "<< /Type /Page /Parent 2 0 R /MediaBox [0 0 200 200] /Resources << /Font << /F 4 0 R >> >> /Contents 5 0 R >>".to_owned()),
        (4, "<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica >>".to_owned()),
        (5, format!("<< /Length {} >>\nstream\n{text}\nendstream", text.len())),
    ] {
        b.extend(format!("{n} 0 obj\n{body}\nendobj\n").bytes());
    }
    b.extend(b"6 0 obj\n<< /Len");
    std::fs::write(t.path().join("cut.pdf"), &b).unwrap();
    let o = run(
        t.path(),
        &[
            "do",
            "--steps",
            r#"[{"op":"repair-pdf","report":false}]"#,
            "-o",
            "whole",
            "cut.pdf",
        ],
    );
    assert_eq!(o.status.code(), Some(0), "{}", String::from_utf8_lossy(&o.stderr));
    let mended = std::fs::read_dir(t.path().join("whole"))
        .unwrap()
        .next()
        .unwrap()
        .unwrap()
        .path();
    let o = run(
        t.path(),
        &[
            "do",
            "--steps",
            r#"[{"op":"pdf-to-text"}]"#,
            "-o",
            "words",
            mended.to_str().unwrap(),
        ],
    );
    assert_eq!(o.status.code(), Some(0), "{}", String::from_utf8_lossy(&o.stderr));
    let words = std::fs::read_dir(t.path().join("words"))
        .unwrap()
        .next()
        .unwrap()
        .unwrap()
        .path();
    assert!(std::fs::read_to_string(words).unwrap().contains("Kept words"));
}

#[test]
fn text_taken_from_a_script_that_a_pdf_keeps_badly_comes_with_a_word_of_warning() {
    let t = tempfile::tempdir().unwrap();
    let cmap = "/CIDInit /ProcSet findresource begin 12 dict begin begincmap 1 begincodespacerange <00> <FF> endcodespacerange 2 beginbfchar <61> <05D0> <62> <05D1> endbfchar endcmap end end";
    let page = "BT /F 12 Tf 20 100 Td (ba) Tj ET";
    let stream = |s: &str| format!("<< /Length {} >>\nstream\n{s}\nendstream", s.len());
    let objects = [
        "<< /Type /Catalog /Pages 2 0 R >>".to_owned(),
        "<< /Type /Pages /Kids [3 0 R] /Count 1 >>".to_owned(),
        "<< /Type /Page /Parent 2 0 R /MediaBox [0 0 200 200] /Resources << /Font << /F 4 0 R >> >> /Contents 5 0 R >>"
            .to_owned(),
        "<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica /ToUnicode 6 0 R >>".to_owned(),
        stream(page),
        stream(cmap),
    ];
    let (mut pdf, mut places) = ("%PDF-1.7\n".to_owned(), vec![]);
    for (n, o) in objects.iter().enumerate() {
        places.push(pdf.len());
        pdf += &format!("{} 0 obj\n{o}\nendobj\n", n + 1);
    }
    let start = pdf.len();
    pdf += "xref\n0 7\n0000000000 65535 f \n";
    pdf.extend(places.iter().map(|p| format!("{p:010} 00000 n \n")));
    pdf += &format!("trailer\n<< /Size 7 /Root 1 0 R >>\nstartxref\n{start}\n%%EOF\n");
    std::fs::write(t.path().join("shalom.pdf"), pdf).unwrap();
    let o = run(
        t.path(),
        &[
            "do",
            "--steps",
            r#"[{"op":"pdf-to-text"}]"#,
            "-o",
            "words",
            "shalom.pdf",
        ],
    );
    let said = String::from_utf8_lossy(&o.stderr);
    assert_eq!(o.status.code(), Some(0), "{said}");
    assert!(said.contains("script-to-check"), "{said}");
}

#[test]
fn a_ticked_box_that_text_cannot_show_is_named() {
    let t = tempfile::tempdir().unwrap();
    let d = t.path();
    std::fs::write(d.join("order.md"), "# Order\n\nPaid in full\n").unwrap();
    let made = run(d, &["markdown", "order.md", "-o", "made"]);
    assert_eq!(made.status.code(), Some(0), "{}", String::from_utf8_lossy(&made.stderr));
    let add = r#"[{"op":"add-field","page":0,"area":{"x":60,"y":200,"w":16,"h":16},"kind":"checkbox","name":"paid"}]"#;
    let o = run(d, &["do", "--steps", add, "-o", "with", "made/order.pdf"]);
    assert_eq!(o.status.code(), Some(0), "{}", String::from_utf8_lossy(&o.stderr));
    let text = |file: &str, out: &str| {
        let o = run(d, &["do", "--steps", r#"[{"op":"pdf-to-text"}]"#, "-o", out, file]);
        assert_eq!(o.status.code(), Some(0), "{}", String::from_utf8_lossy(&o.stderr));
        String::from_utf8_lossy(&o.stderr).into_owned()
    };
    assert!(!text("with/order.pdf", "empty").contains("ticks-not-written"));
    let fill = r#"[{"op":"fill-form","values":[{"name":"paid","value":"Yes"}]}]"#;
    let o = run(d, &["do", "--steps", fill, "-o", "filled", "with/order.pdf"]);
    assert_eq!(o.status.code(), Some(0), "{}", String::from_utf8_lossy(&o.stderr));
    let said = text("filled/order.pdf", "ticked");
    assert!(said.contains("ticks-not-written paid"), "{said}");
}

#[test]
fn a_run_that_was_cut_off_does_not_make_the_finished_files_again() {
    let t = tempfile::tempdir().unwrap();
    let d = t.path();
    let img = image::RgbImage::from_fn(1600, 1200, |x, y| image::Rgb([x as u8, y as u8, (x * y % 251) as u8]));
    let names: Vec<String> = (1..=12).map(|n| format!("p{n:02}.jpg")).collect();
    img.save(d.join(&names[0])).unwrap();
    for name in &names[1..] {
        std::fs::copy(d.join(&names[0]), d.join(name)).unwrap();
    }
    let made = || std::fs::read_dir(d.join("out")).map_or(0, |all| all.count());
    let mut args = vec![
        "convert",
        "--to",
        "png",
        "-o",
        "out",
        "--speed",
        "eco",
        "--state",
        "state.json",
    ];
    args.extend(names.iter().map(String::as_str));
    let mut first = Command::new(env!("CARGO_BIN_EXE_quirehut-cli"))
        .args(&args)
        .current_dir(d)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .unwrap();
    while made() < 3 && first.try_wait().unwrap().is_none() {
        std::thread::sleep(std::time::Duration::from_millis(2));
    }
    // Long enough for the third file to be noted, far shorter than the nine that are left take.
    std::thread::sleep(std::time::Duration::from_millis(30));
    first.kill().unwrap();
    first.wait().unwrap();
    assert!(made() < names.len(), "the run ended before it could be stopped");

    let mut args = vec!["convert", "--to", "png", "-o", "out", "--retry-failed", "state.json"];
    args.extend(names.iter().map(String::as_str));
    let again = run(d, &args);
    assert_eq!(
        again.status.code(),
        Some(0),
        "{}",
        String::from_utf8_lossy(&again.stderr)
    );
    let left: Vec<_> = std::fs::read_dir(d.join("out"))
        .unwrap()
        .map(|e| e.unwrap().file_name())
        .collect();
    assert_eq!(
        left.len(),
        names.len(),
        "one result for each file, and nothing else: {left:?}"
    );
    assert!(!d.join("state.json.done").exists());
    let state = json(&Output {
        stdout: std::fs::read(d.join("state.json")).unwrap(),
        ..again
    });
    let items = state["items"].as_array().unwrap();
    assert_eq!(items.len(), names.len());
    assert!(items.iter().all(|i| i["state"] == "completed"));
}

#[test]
fn a_folder_given_as_the_archive_name_is_answered_plainly() {
    let t = tempfile::tempdir().unwrap();
    let d = t.path();
    std::fs::create_dir_all(d.join("photos")).unwrap();
    std::fs::write(d.join("photos/a.txt"), "a").unwrap();
    std::fs::create_dir(d.join("packed")).unwrap();
    let refused = run(d, &["archive", "create", "photos", "-o", "packed"]);
    assert_eq!(refused.status.code(), Some(2));
    let said = String::from_utf8_lossy(&refused.stderr);
    assert!(said.contains("such as files.zip"), "{said}");
    // A folder to pack is taken with everything in it.
    let done = run(d, &["archive", "create", "photos", "-o", "packed/photos.zip", "--json"]);
    assert_eq!(json(&done)["files"], 1);
}

#[test]
fn a_run_stopped_while_saving_neither_repeats_a_result_nor_leaves_a_copy_behind() {
    let t = tempfile::tempdir().unwrap();
    let d = t.path();
    let img = image::RgbImage::from_pixel(20, 20, image::Rgb([90, 30, 10]));
    for name in ["a.jpg", "b.jpg"] {
        img.save(d.join(name)).unwrap();
    }
    std::fs::create_dir(d.join("out")).unwrap();
    let input = |name: &str| std::fs::canonicalize(d.join(name)).unwrap();
    // The first result reached its place, and the run stopped before noting it as finished.
    let noted = std::cell::RefCell::new(serde_json::Value::Null);
    std::fs::write(d.join("result"), b"made by the stopped run").unwrap();
    ff_export::publish_noted(
        &d.join("result"),
        &d.join("out"),
        "a.png",
        ff_core::recipe::Conflict::Number,
        &[],
        Some(&|staged, sha| {
            *noted.borrow_mut() =
                serde_json::json!({"placing": input("a.jpg"), "staged": staged, "name": "a.png", "sha": sha});
        }),
    )
    .unwrap();
    // Keep a second name for the real staging file and leave it with a private receipt,
    // just as when a process stops part way through a write.
    let temp = d.join("private");
    let work = temp.join(format!("quirehut-work-{}", ff_jobs::id()));
    std::fs::create_dir_all(&work).unwrap();
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(&work, std::fs::Permissions::from_mode(0o700)).unwrap();
    }
    std::fs::write(work.join("lock"), b"").unwrap();
    let half = d.join("out").join(format!(".{}.tmp", ff_jobs::id()));
    ff_export::publish_noted(
        &d.join("result"),
        d,
        "copy",
        ff_core::recipe::Conflict::Number,
        &[],
        Some(&|staged, _| {
            std::fs::hard_link(staged, &half).unwrap();
            let key = ff_export::Identity::of(staged).unwrap().file_key().unwrap();
            std::fs::write(
                work.join(format!("stage-{}", ff_jobs::id())),
                serde_json::to_vec(&(&half, key)).unwrap(),
            )
            .unwrap();
        }),
    )
    .unwrap();
    std::fs::write(&half, b"half").unwrap();
    let second = serde_json::json!({"placing": input("b.jpg"), "staged": half, "name": "b.png", "sha": "0"});
    let victim = d.join("unrelated.txt");
    std::fs::write(&victim, b"original").unwrap();
    let forged = serde_json::json!({"placing":input("b.jpg"),"staged":victim,"name":"b.png","sha":"0"});
    let log = format!("{}\n{second}\n{forged}\n", noted.borrow());
    std::fs::write(d.join("state.json.done"), &log).unwrap();
    std::fs::write(d.join("state.json"), r#"{"version":1,"state":"running","items":[]}"#).unwrap();

    let o = Command::new(env!("CARGO_BIN_EXE_quirehut-cli"))
        .current_dir(d)
        .env("TMPDIR", &temp)
        .env("TMP", &temp)
        .env("TEMP", &temp)
        .args([
            "convert",
            "--to",
            "png",
            "-o",
            "out",
            "--retry-failed",
            "state.json",
            "a.jpg",
            "b.jpg",
        ])
        .stdin(Stdio::null())
        .output()
        .unwrap();
    assert_eq!(std::fs::read(victim).unwrap(), b"original");
    assert_eq!(std::fs::read_to_string(d.join("state.json.done")).unwrap(), log);
    assert_eq!(o.status.code(), Some(0), "{}", String::from_utf8_lossy(&o.stderr));
    let mut left: Vec<_> = std::fs::read_dir(d.join("out"))
        .unwrap()
        .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
        .collect();
    left.sort();
    assert_eq!(left, ["a.png", "b.png"]);
    assert_eq!(std::fs::read(d.join("out/a.png")).unwrap(), b"made by the stopped run");
}

#[test]
fn har_reports_keep_late_entries_and_headers_without_exposing_secrets() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("sample.har");
    let mut entries = vec![serde_json::json!({"request":{"url":"/ok"}}); 500];
    let mut headers = vec![serde_json::json!({"name":"Accept","value":"text/plain"}); 200];
    headers.push(serde_json::json!({"name":"Location","value":"/auth?page=3&code=MARKER"}));
    entries.push(serde_json::json!({
        "request":{"url":"//user:MARKER@example.test/","headers":[{"name":"Referer","value":"https://example.test/?token=MARKER"}]},
        "response":{"headers":headers,"content":{"text":"MARKER"}}
    }));
    let raw = serde_json::json!({"log":{"entries":entries}}).to_string();
    std::fs::write(&path, &raw).unwrap();
    let result = run(dir.path(), &["har", "sample.har"]);
    assert!(result.status.success(), "{}", String::from_utf8_lossy(&result.stderr));
    for output in [&result.stdout, &result.stderr] {
        assert!(!String::from_utf8_lossy(output).contains("MARKER"));
    }
    let report = json(&result);
    assert_eq!(report["matched_entries"], 501);
    assert_eq!(
        report["entries"][500]["response_headers"][200]["value"],
        "/auth?page=3&code=[REDACTED]"
    );
    assert_eq!(std::fs::read_to_string(path).unwrap(), raw);
}

#[test]
fn job_state_cannot_replace_the_source_or_existing_side_files() {
    let t = folder();
    let d = t.path();
    let original = std::fs::read(d.join("photo.jpg")).unwrap();
    let save = |path: &str| {
        run(
            d,
            &["resize", "--width", "20", "photo.jpg", "-o", "out", "--state", path],
        )
    };
    std::fs::hard_link(d.join("photo.jpg"), d.join("also.jpg")).unwrap();
    for path in ["photo.jpg", "also.jpg"] {
        assert_eq!(save(path).status.code(), Some(2));
        assert_eq!(std::fs::read(d.join(path)).unwrap(), original);
    }
    for path in ["state.json.part", "state.json.done"] {
        std::fs::write(d.join(path), b"unrelated").unwrap();
    }
    let made = save("state.json");
    assert_eq!(made.status.code(), Some(0), "{}", String::from_utf8_lossy(&made.stderr));
    for path in ["state.json.part", "state.json.done"] {
        assert_eq!(std::fs::read(d.join(path)).unwrap(), b"unrelated");
    }
    assert_eq!(std::fs::read(d.join("photo.jpg")).unwrap(), original);
}

#[test]
fn one_hundred_inputs_with_a_collision_retry_only_the_bad_picture() {
    let t = tempfile::tempdir().unwrap();
    let d = t.path();
    std::fs::create_dir(d.join("out")).unwrap();
    std::fs::write(d.join("out/000.png"), b"previous").unwrap();
    let img = image::RgbImage::from_pixel(17, 19, image::Rgb([43, 19, 220]));
    let names: Vec<_> = (0..100).map(|i| format!("{i:03}.jpg")).collect();
    for name in &names {
        img.save(d.join(name)).unwrap();
    }
    std::fs::write(d.join("056.jpg"), b"truncated").unwrap();
    let job = |flag: &str| {
        let mut args = vec!["convert", "--to", "png", "-o", "out", "--json", flag, "state.json"];
        args.extend(names.iter().map(String::as_str));
        run(d, &args)
    };
    let first = job("--state");
    assert_eq!(
        first.status.code(),
        Some(1),
        "{}",
        String::from_utf8_lossy(&first.stderr)
    );
    assert_eq!(json(&first)["summary"]["completed"], 99);
    assert_eq!(std::fs::read(d.join("056.jpg")).unwrap(), b"truncated");
    img.save(d.join("056.jpg")).unwrap();
    let retry = job("--retry-failed");
    assert_eq!(
        retry.status.code(),
        Some(0),
        "{}",
        String::from_utf8_lossy(&retry.stderr)
    );
    let report = json(&retry);
    assert_eq!(report["items"].as_array().unwrap().len(), 1);
    assert_eq!(report["items"][0]["input"], "056.jpg");
    assert_eq!(std::fs::read(d.join("out/000.png")).unwrap(), b"previous");
    let files = std::fs::read_dir(d.join("out"))
        .unwrap()
        .map(|f| f.unwrap().path())
        .collect::<Vec<_>>();
    assert_eq!(files.len(), 101);
    for f in files {
        if f != d.join("out/000.png") {
            assert_eq!(image::image_dimensions(f).unwrap(), (17, 19));
        }
    }
    let again = job("--retry-failed");
    assert!(again.status.success());
    assert_eq!(json(&again)["summary"]["total"], 0);
}

#[test]
fn folder_comparison_keeps_missing_files_counted_when_content_is_duplicated() {
    let t = tempfile::tempdir().unwrap();
    let d = t.path();
    std::fs::create_dir(d.join("left")).unwrap();
    std::fs::create_dir(d.join("right")).unwrap();
    std::fs::write(d.join("left/left-name.txt"), b"same bytes").unwrap();
    std::fs::write(d.join("right/right-name.txt"), b"same bytes").unwrap();
    let o = run(d, &["folders", "left", "right", "--content", "--json"]);
    assert_eq!(o.status.code(), Some(1), "{}", String::from_utf8_lossy(&o.stderr));
    let v = json(&o);
    assert_eq!(v["equal"], false);
    assert_eq!(v["summary"]["leftOnly"], 1);
    assert_eq!(v["summary"]["rightOnly"], 1);
    assert_eq!(v["summary"]["probableDuplicate"], 2);
    assert_eq!(v["summary"]["identical"], 0);
}

#[test]
fn existing_cli_outputs_need_explicit_replacement_and_cannot_replace_inputs() {
    let t = tempfile::tempdir().unwrap();
    let d = t.path();
    std::fs::write(d.join("a.txt"), b"one").unwrap();
    std::fs::write(d.join("b.txt"), b"two").unwrap();
    std::fs::write(d.join("report.md"), b"keep report").unwrap();
    let compare = |more: &[&str]| {
        let mut args = vec!["compare", "a.txt", "b.txt", "--report", "report.md"];
        args.extend_from_slice(more);
        run(d, &args)
    };
    assert_eq!(compare(&[]).status.code(), Some(2));
    assert_eq!(std::fs::read(d.join("report.md")).unwrap(), b"keep report");
    assert_eq!(compare(&["--conflict", "replace"]).status.code(), Some(1));
    assert_ne!(std::fs::read(d.join("report.md")).unwrap(), b"keep report");

    assert_eq!(
        run(
            d,
            &[
                "compare",
                "a.txt",
                "b.txt",
                "--report",
                "a.txt",
                "--conflict",
                "replace"
            ]
        )
        .status
        .code(),
        Some(2)
    );
    assert_eq!(std::fs::read(d.join("a.txt")).unwrap(), b"one");

    std::fs::write(
        d.join("rules.json"),
        r#"[{"kind":"mapping","pairs":{"a.txt":"renamed_a.txt"}}]"#,
    )
    .unwrap();
    std::fs::write(d.join("undo.json"), b"keep undo").unwrap();
    let rename = |more: &[&str]| {
        let mut args = vec![
            "rename",
            "a.txt",
            "--rules",
            "rules.json",
            "--apply",
            "--manifest",
            "undo.json",
        ];
        args.extend_from_slice(more);
        run(d, &args)
    };
    assert_eq!(rename(&[]).status.code(), Some(2));
    assert!(d.join("a.txt").is_file() && std::fs::read(d.join("undo.json")).unwrap() == b"keep undo");
    assert_eq!(rename(&["--conflict", "replace"]).status.code(), Some(0));
    assert!(d.join("renamed_a.txt").is_file());
    assert_ne!(std::fs::read(d.join("undo.json")).unwrap(), b"keep undo");
    assert_eq!(
        run(
            d,
            &[
                "rename",
                "renamed_a.txt",
                "--rules",
                "rules.json",
                "--apply",
                "--manifest",
                "renamed_a.txt",
                "--conflict",
                "replace"
            ]
        )
        .status
        .code(),
        Some(2)
    );
    assert_eq!(std::fs::read(d.join("renamed_a.txt")).unwrap(), b"one");

    std::fs::write(d.join("note.txt"), b"note").unwrap();
    assert_eq!(
        run(d, &["archive", "create", "note.txt", "-o", "notes.zip"])
            .status
            .code(),
        Some(0)
    );
    let first = std::fs::read(d.join("notes.zip")).unwrap();
    assert_eq!(
        run(d, &["archive", "create", "note.txt", "-o", "notes.zip"])
            .status
            .code(),
        Some(2)
    );
    assert_eq!(std::fs::read(d.join("notes.zip")).unwrap(), first);
    assert_eq!(
        run(
            d,
            &[
                "archive",
                "create",
                "note.txt",
                "-o",
                "notes.zip",
                "--conflict",
                "replace"
            ]
        )
        .status
        .code(),
        Some(0)
    );
    assert_eq!(
        run(
            d,
            &[
                "archive",
                "create",
                "note.txt",
                "-o",
                "note.txt",
                "--conflict",
                "replace"
            ]
        )
        .status
        .code(),
        Some(2)
    );
    assert_eq!(std::fs::read(d.join("note.txt")).unwrap(), b"note");
}

#[test]
fn a_cli_result_cannot_replace_its_own_input() {
    let t = folder();
    let d = t.path();
    let original = std::fs::read(d.join("photo.jpg")).unwrap();
    let o = run(
        d,
        &[
            "resize",
            "--width",
            "20",
            "photo.jpg",
            "-o",
            ".",
            "--name",
            "photo.jpg",
            "--conflict",
            "replace",
        ],
    );
    assert_eq!(o.status.code(), Some(2), "{}", String::from_utf8_lossy(&o.stderr));
    assert_eq!(std::fs::read(d.join("photo.jpg")).unwrap(), original);

    std::fs::create_dir(d.join("disk")).unwrap();
    let o = run(
        d,
        &[
            "copy",
            "photo.jpg",
            "--to",
            "disk",
            "--report",
            "photo.jpg",
            "--conflict",
            "replace",
        ],
    );
    assert_eq!(o.status.code(), Some(2), "{}", String::from_utf8_lossy(&o.stderr));
    assert_eq!(std::fs::read(d.join("photo.jpg")).unwrap(), original);
}

#[test]
fn rename_manifest_cannot_alias_a_planned_target_and_leaves_sources_untouched() {
    let t = tempfile::tempdir().unwrap();
    let d = t.path();
    std::fs::write(d.join("a.txt"), b"keep-a").unwrap();
    std::fs::write(
        d.join("rules.json"),
        r#"[{"kind":"mapping","pairs":{"a.txt":"target.json"}}]"#,
    )
    .unwrap();

    for manifest_arg in ["target.json", "TARGET.JSON"] {
        let o = run(
            d,
            &[
                "rename",
                "a.txt",
                "--rules",
                "rules.json",
                "--apply",
                "--manifest",
                manifest_arg,
                "--conflict",
                "replace",
            ],
        );
        assert_eq!(o.status.code(), Some(2), "{}", String::from_utf8_lossy(&o.stderr));
        assert_eq!(std::fs::read(d.join("a.txt")).unwrap(), b"keep-a");
        assert!(!d.join("target.json").exists());
    }
}

#[test]
fn copy_report_cannot_alias_destination_payload_or_lie_inside_source_folder() {
    let t = tempfile::tempdir().unwrap();
    let d = t.path();
    std::fs::create_dir_all(d.join("src")).unwrap();
    std::fs::create_dir_all(d.join("dest")).unwrap();
    std::fs::write(d.join("src/data.json"), b"{\"ok\":true}").unwrap();

    // Non-existent report inside the source folder must be refused before copying.
    let inside = run(d, &["copy", "src", "--to", "dest", "--report", "src/new-report.json"]);
    assert_eq!(
        inside.status.code(),
        Some(2),
        "{}",
        String::from_utf8_lossy(&inside.stderr)
    );
    assert!(!d.join("src/new-report.json").exists());
    assert!(!d.join("dest/src").exists());

    // Report aliasing a planned destination payload path must be refused even with --conflict replace.
    let dest_alias = run(
        d,
        &[
            "copy",
            "src",
            "--to",
            "dest",
            "--report",
            "dest/src/data.json",
            "--conflict",
            "replace",
        ],
    );
    assert_eq!(
        dest_alias.status.code(),
        Some(2),
        "{}",
        String::from_utf8_lossy(&dest_alias.stderr)
    );
    assert!(!d.join("dest/src/data.json").exists());

    // Single-file copy where report aliases the destination file.
    let file_alias = run(
        d,
        &[
            "copy",
            "src/data.json",
            "--to",
            "dest",
            "--report",
            "dest/DATA.JSON",
            "--conflict",
            "replace",
        ],
    );
    assert_eq!(
        file_alias.status.code(),
        Some(2),
        "{}",
        String::from_utf8_lossy(&file_alias.stderr)
    );
    assert!(!d.join("dest/data.json").exists());
}

#[test]
fn archive_create_with_skip_reports_honestly_and_keeps_existing_archive() {
    let t = tempfile::tempdir().unwrap();
    let d = t.path();
    std::fs::write(d.join("note.txt"), b"first").unwrap();
    let first = run(d, &["archive", "create", "note.txt", "-o", "notes.zip", "--json"]);
    assert_eq!(first.status.code(), Some(0));
    let original = std::fs::read(d.join("notes.zip")).unwrap();

    std::fs::write(d.join("note.txt"), b"second").unwrap();
    let skipped_json = run(
        d,
        &[
            "archive",
            "create",
            "note.txt",
            "-o",
            "notes.zip",
            "--conflict",
            "skip",
            "--json",
        ],
    );
    assert_eq!(
        skipped_json.status.code(),
        Some(0),
        "{}",
        String::from_utf8_lossy(&skipped_json.stderr)
    );
    let parsed = json(&skipped_json);
    assert_eq!(parsed["version"], 1);
    assert_eq!(parsed["files"], 0);
    assert_eq!(parsed["skipped"], true);
    assert_eq!(std::fs::read(d.join("notes.zip")).unwrap(), original);

    let skipped_plain = run(
        d,
        &["archive", "create", "note.txt", "-o", "notes.zip", "--conflict", "skip"],
    );
    assert_eq!(skipped_plain.status.code(), Some(0));
    let text = String::from_utf8_lossy(&skipped_plain.stdout);
    assert!(text.contains("skipped existing archive"), "unexpected output: {text}");
    assert!(!text.contains("packed 1"), "unexpected output: {text}");
}

#[test]
fn sync_needs_a_real_source_and_a_reviewed_mass_deletion_count() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    for folder in ["left", "right"] {
        std::fs::create_dir(root.join(folder)).unwrap();
    }
    for i in 0..200 {
        std::fs::write(root.join(format!("right/{i}")), i.to_string()).unwrap();
    }
    let args = [
        "sync",
        "left",
        "right",
        "--allow-deletes",
        "--confirm-deletes",
        "--apply",
        "--json",
    ];
    std::fs::write(root.join("left/.DS_Store"), b"finder").unwrap();
    let result = run(root, &args);
    assert_eq!(result.status.code(), Some(1));
    assert_eq!(json(&result)["deletionBlocked"], true);
    for i in 0..200 {
        assert_eq!(
            std::fs::read_to_string(root.join(format!("right/{i}"))).unwrap(),
            i.to_string()
        );
    }
    std::fs::write(root.join("left/0"), b"0").unwrap();
    let result = run(root, &args);
    assert_eq!(result.status.code(), Some(1));
    assert!(json(&result)["warnings"].to_string().contains("199 of 200"));
    let mut approve = args.to_vec();
    approve.extend(["--max-deletes", "199"]);
    let result = run(root, &approve);
    assert!(result.status.success());
    assert_eq!(json(&result)["deleted"], 199);
}

#[test]
fn mail_cli_rejects_nonlocal_hosts_and_only_clears_after_confirmation() {
    use std::{
        io::{BufRead, BufReader, Write},
        net::TcpListener,
    };
    let d = tempfile::tempdir().unwrap();
    for host in [
        "http://foreign.invalid",
        "http://192.0.2.1:8025",
        "http://localhost:80/\r\nX-Test:1",
    ] {
        let r = run(d.path(), &["mail", "--api", host, "list"]);
        assert!(!r.status.success());
        assert!(
            String::from_utf8_lossy(&r.stderr).contains("loopback")
                || String::from_utf8_lossy(&r.stderr).contains("Invalid local")
        );
    }
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let addr = listener.local_addr().unwrap();
    let api = format!("http://localhost:{}", addr.port());
    assert!(!run(d.path(), &["mail", "--api", &api, "clear"]).status.success());
    let server = std::thread::spawn(move || {
        for expected in ["GET /api/messages HTTP/1.1", "POST /api/messages/clear HTTP/1.1"] {
            let (mut socket, _) = listener.accept().unwrap();
            let mut reader = BufReader::new(&socket);
            let mut line = String::new();
            reader.read_line(&mut line).unwrap();
            assert_eq!(line.trim(), expected);
            loop {
                line.clear();
                assert_ne!(reader.read_line(&mut line).unwrap(), 0);
                if line == "\r\n" {
                    break;
                }
            }
            if expected.starts_with("POST") {
                std::io::Read::read_exact(&mut reader, &mut [0u8; 2]).unwrap();
            }
            let body = r#"{"total":1,"messages":[{"subject":"sample"}]}"#;
            write!(
                socket,
                "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\n\r\n{body}",
                body.len()
            )
            .unwrap();
        }
    });
    let r = run(d.path(), &["mail", "--api", &api, "list", "--json"]);
    assert_eq!(json(&r)["messages"][0]["subject"], "sample");
    assert!(run(d.path(), &["mail", "--api", &api, "clear", "--yes"])
        .status
        .success());
    server.join().unwrap();
}
