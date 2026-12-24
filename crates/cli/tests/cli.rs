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
