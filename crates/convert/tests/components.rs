//! Adding, checking and using local models. Tests with the large ones run where `FF_COMPONENT_TESTS` names
//! a folder made by `node scripts/models.mjs bundle`.
use ff_convert::{components, digest, layout::Block, translate};
use ff_core::{Component, FfError, Result, TranslationFormat};
use std::path::{Path, PathBuf};

fn works(_: &Component, _: &[PathBuf]) -> Result<()> {
    Ok(())
}
fn shipped() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../vendor/models/u2netp.onnx")
}
fn bundle() -> Option<PathBuf> {
    std::env::var_os("FF_COMPONENT_TESTS").map(PathBuf::from)
}

#[test]
fn only_exact_copies_of_known_models_are_kept() {
    let t = tempfile::tempdir().unwrap();
    let (root, from) = (t.path().join("here"), t.path().join("stick"));
    std::fs::create_dir_all(from.join("deep")).unwrap();
    let good = std::fs::read(shipped()).unwrap();
    // The name says nothing: content decides.
    std::fs::write(from.join("deep/anything.dat"), &good).unwrap();
    let mut bad = good.clone();
    bad[1000] ^= 1;
    std::fs::write(from.join("u2netp.onnx"), &bad).unwrap();
    std::fs::write(from.join("other.onnx"), b"no model").unwrap();
    std::fs::write(from.join("readme.txt"), b"ignored").unwrap();
    let a = components::add(&root, std::slice::from_ref(&from), &works).unwrap();
    let mut said: Vec<_> = a
        .iter()
        .map(|a| (a.file.as_str(), a.id.as_deref(), a.error.is_some()))
        .collect();
    said.sort();
    assert_eq!(
        said,
        [
            ("anything.dat", Some("background"), false),
            ("other.onnx", None, true),
            ("u2netp.onnx", None, true)
        ]
    );
    let of = |c: &ff_core::Components| c.installed.iter().find(|i| i.id == "background").cloned().unwrap();
    assert!(of(&components::components(Some(&root))).ours);
    assert_eq!(of(&components::check(Some(&root), &works)).problem, "");
    // Damage that keeps the size is found by checking.
    let kept = components::files(Some(&root), "background").unwrap().remove(0);
    std::fs::write(&kept, &bad).unwrap();
    assert_eq!(of(&components::check(Some(&root), &works)).problem, "changed");
    components::remove(&root, "background").unwrap();
    assert!(!kept.exists() && shipped().exists());
    assert!(components::remove(&root, "background").is_err());
    assert!(components::remove(&root, "../stick").is_err());
    assert_eq!(std::fs::read_dir(&root).unwrap().count(), 0, "nothing is left behind");
}

#[test]
fn a_model_that_cannot_work_is_not_kept() {
    let t = tempfile::tempdir().unwrap();
    let root = t.path().join("here");
    // An empty list of files must not pass for success either.
    assert!(components::add(&root, &[t.path().to_path_buf()], &works).is_err());
    let refuse = |_: &Component, _: &[PathBuf]| Err(FfError::invalid("no"));
    let before = components::ready(Some(&root)).contains(&"background".to_owned());
    let a = components::add(&root, &[shipped()], &refuse).unwrap();
    // Where the application brings the model itself, it was already in use before.
    assert_eq!(a[0].error.is_none(), before);
}

#[test]
fn a_missing_translation_model_is_named() {
    let t = tempfile::tempdir().unwrap();
    let e = |a, b| translate::Plan::new(Some(t.path()), a, b).err().unwrap();
    assert_eq!(
        e("en", "de"),
        FfError::PackMissing {
            pack: "translate-en-de".into()
        }
    );
    assert_eq!(
        e("bn", "de"),
        FfError::PackMissing {
            pack: "translate-bn-en".into()
        }
    );
    assert!(matches!(e("en", "xx"), FfError::InvalidRequest { .. }));
}

#[test]
fn passages_answer_with_quotes_and_pages() {
    let page = |s: &str| translate::plain_blocks(s, true);
    let pages = [
        page("# Lease\n\nThe flat has three rooms and a balcony. The kitchen was renewed last year."),
        page("# End of the contract\n\nThe contract ends on 31 March 2027. Either party may give notice of three months.\n\nThe rent is 940 euro and is due on the first day of each month."),
        page("# House rules\n\nBicycles are kept in the cellar. The laundry closes at nine."),
    ];
    let a = digest::passages(&pages, "When does the contract end?", 2).unwrap();
    assert!(
        a.text.starts_with("> The contract ends on 31 March 2027."),
        "{}",
        a.text
    );
    assert!(a.text.contains("— page 2"));
    assert_eq!(a.absent, ["does", "when"]);
    let a = digest::passages(&pages, "how high is the rent", 1).unwrap();
    assert!(a.text.contains("940 euro") && !a.text.contains("Bicycles"));
    for q in ["zebra xylophone", "?", ""] {
        assert!(digest::passages(&pages, q, 3).is_err(), "{q}");
    }
    let bn = [
        page("চুক্তিটি ৩১ মার্চ ২০২৭ তারিখে শেষ হবে। ভাড়া প্রতি মাসে দিতে হবে।\n\nসাইকেল নিচতলায় রাখা হয়।"),
        page("ধোপাখানা রাত নয়টায় বন্ধ হয়।"),
    ];
    assert!(digest::passages(&bn, "চুক্তি কবে শেষ হবে", 1)
        .unwrap()
        .text
        .contains("মার্চ"));
    let ja = [
        page("自転車は地下に置きます。"),
        page("契約は2027年3月31日に終了します。"),
    ];
    let a = digest::passages(&ja, "契約はいつ終了しますか", 1).unwrap();
    assert!(a.text.contains("契約は2027") && a.text.contains("page 2"));
}

#[test]
fn an_overview_covers_every_part() {
    let part = |n: usize| {
        format!(
            "# Part {n}\n\nThe harvest number{n} depended heavily on careful irrigation planning during spring. \
             Careful irrigation planning during harvest number{n} saved considerable quantities of water. \
             Unrelated remarks about furniture decoration colours appear here once.\n\n"
        )
    };
    let l = translate::plain_blocks(&(1..=4).map(part).collect::<String>(), true);
    let (t, ..) = digest::key_sentences_by_part(&[l], 1).unwrap();
    assert_eq!(t.matches("## Part").count(), 4);
    assert_eq!(t.matches("(page 1)").count(), 4);
}

/// Known pairs in several languages, as the reference engine of these models writes them, and writing systems, numbers and references included.
#[test]
fn real_models_translate_known_sentences() {
    let Some(from) = bundle() else { return };
    let t = tempfile::tempdir().unwrap();
    let added = components::add(t.path(), &[from], &works).unwrap();
    assert!(added.iter().all(|a| a.error.is_none()));
    let ready = components::ready(Some(t.path()));
    let mut tried = 0;
    for (a, b, text, wanted) in [
        (
            "en",
            "de",
            "The contract ends on 31 March 2027.",
            "Der Vertrag endet am 31. März 2027.",
        ),
        (
            "de",
            "en",
            "Der Vertrag endet am 31. März 2027.",
            "The contract expires on March 31, 2027.",
        ),
        (
            "es",
            "en",
            "La biblioteca está abierta de lunes a viernes.",
            "The library is open Monday through Friday.",
        ),
        (
            "ja",
            "en",
            "契約は2027年3月31日に終了します。",
            "The contract ends on March 31, 2027.",
        ),
        (
            "uk",
            "en",
            "Договір закінчується 31 березня 2027 року.",
            "The treaty expires on March 31, 2027.",
        ),
    ] {
        if !ready.contains(&format!("{a}-{b}")) {
            continue;
        }
        let p = translate::Plan::new(Some(t.path()), a, b).unwrap();
        let l = [translate::plain_blocks(text, false)];
        let r = p.run(&l, "t", false, TranslationFormat::Text, &|_, _| {}).unwrap();
        let got = String::from_utf8(r.bytes).unwrap();
        println!("{a}-{b}: {got}");
        assert_eq!(got.trim(), wanted);
        assert!(!r.warnings.iter().any(|w| w.code == "numbers-differ"));
        tried += 1;
    }
    assert!(tried > 0, "the folder holds none of the directions this test knows");
}

/// Everything in a document arrives in the result: headings, items, cells, and text in another language.
#[test]
fn nothing_is_dropped_from_a_document() {
    let Some(from) = bundle() else { return };
    let t = tempfile::tempdir().unwrap();
    components::add(t.path(), &[from.join("en-de")], &works).unwrap();
    let p = translate::Plan::new(Some(t.path()), "en", "de").unwrap();
    let mut l = translate::plain_blocks(
        "# Invoice\n\nThe invoice INV-20458 is due in 14 days. ভাড়া দিতে হবে।\n\n- Pay by bank transfer\n- Write to a.khan@example.org",
        true,
    );
    l.blocks.push(Block::Table {
        rows: vec![vec!["Chair".into(), "4".into()], vec!["Table".into(), "1".into()]],
        area: Default::default(),
        size: 10.0,
        grid: Default::default(),
    });
    // Far longer than anything the network can take at once.
    let long = format!(
        "The report describes {} and nothing else.",
        (1..=60)
            .map(|n| format!("bridge {n} near the river"))
            .collect::<Vec<_>>()
            .join(", ")
    );
    l.blocks.extend(translate::plain_blocks(&long, false).blocks);
    let run = |f| {
        p.run(std::slice::from_ref(&l), "Invoice", true, f, &|n, all| {
            assert!(n <= all)
        })
        .unwrap()
    };
    let r = run(TranslationFormat::Markdown);
    let s = String::from_utf8(r.bytes).unwrap();
    for part in [
        "<a id=\"page-1\"></a>",
        "# Rechnung",
        "INV-20458",
        "14",
        "ভাড়া দিতে হবে।",
        "a.khan@example.org",
        "| Stuhl | 4 |",
    ] {
        assert!(s.contains(part), "{part} is missing in {s}");
    }
    let gone: Vec<usize> = (1..=60).filter(|n| !s.contains(&format!("ücke {n} "))).collect();
    assert!(gone.is_empty(), "a long sentence lost {gone:?}: {s}");
    assert!(r.warnings.iter().any(|w| w.code == "kept-original"));
    let html = String::from_utf8(run(TranslationFormat::Bilingual).bytes).unwrap();
    assert!(html.contains("<section id=\"page-1\">") && html.contains("lang=\"de\""));
    let docx = run(TranslationFormat::BilingualDocx);
    assert_eq!((docx.ext, &docx.bytes[..2]), ("docx", &b"PK"[..]));
}
