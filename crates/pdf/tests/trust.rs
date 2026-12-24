//! Signatures, archive copies and document checks. External checkers: OpenSSL, Poppler and qpdf.
use ff_core::*;
use ff_pdf::{
    archive, check,
    doc::name,
    draw, pages,
    sign::{self, Identity, Note},
    Doc,
};
use lopdf::{Dictionary, Object};
use std::{path::Path, process::Command, time::SystemTime};

fn area(x: f32, y: f32, w: f32, h: f32) -> Area {
    Area { x, y, w, h }
}
fn sample(rotate: i64) -> Doc {
    let mut d = Doc::blank();
    let ids: Vec<_> = (0..2)
        .map(|_| pages::blank_page(&mut d, 400.0, 600.0, None).unwrap())
        .collect();
    d.set_pages(&ids).unwrap();
    draw::add_text(
        &mut d,
        0,
        &area(40.0, 40.0, 300.0, 60.0),
        "Agreement for the garden",
        16.0,
        "#000000",
        false,
    )
    .unwrap();
    d.dict_mut(ids[1]).unwrap().set("Rotate", rotate);
    d
}
fn run(dir: &Path, program: &str, args: &[&str]) -> String {
    let o = Command::new(program)
        .args(args)
        .current_dir(dir)
        .output()
        .unwrap_or_else(|e| panic!("{program}: {e}"));
    let t = String::from_utf8_lossy(&o.stdout).into_owned() + &String::from_utf8_lossy(&o.stderr);
    assert!(o.status.success(), "{program} {args:?}: {t}");
    t
}
/// Throwaway keys are made for each run and never stored in the repository.
fn identity(dir: &Path, key: &[&str]) -> Vec<u8> {
    let mut a = vec!["req", "-x509", "-newkey"];
    a.extend(key);
    a.extend([
        "-nodes",
        "-keyout",
        "k.pem",
        "-out",
        "c.pem",
        "-days",
        "30",
        "-subj",
        "/C=IE/O=Example Garden/CN=Ada Example",
    ]);
    run(dir, "openssl", &a);
    run(
        dir,
        "openssl",
        &[
            "pkcs12",
            "-export",
            "-inkey",
            "k.pem",
            "-in",
            "c.pem",
            "-out",
            "id.p12",
            "-passout",
            "pass:synthetic",
        ],
    );
    std::fs::read(dir.join("id.p12")).unwrap()
}
fn note(place: Option<(usize, Area)>) -> Note<'static> {
    Note {
        reason: "I agree",
        location: "Dublin",
        place,
        when: SystemTime::now(),
    }
}

#[test]
fn signatures_hold_and_changes_show() {
    for (kind, key) in [
        ("rsa", vec!["rsa:2048"]),
        ("p256", vec!["ec", "-pkeyopt", "ec_paramgen_curve:prime256v1"]),
        ("p384", vec!["ec", "-pkeyopt", "ec_paramgen_curve:secp384r1"]),
    ] {
        let t = tempfile::tempdir().unwrap();
        let p12 = identity(t.path(), &key);
        assert!(matches!(Identity::open(&p12, "wrong"), Err(FfError::WrongPassword)));
        assert!(matches!(
            Identity::open(b"not a certificate", ""),
            Err(FfError::UnsupportedFormat { .. })
        ));
        let who = Identity::open(&p12, "synthetic").unwrap();
        // One classic table and one compressed index.
        let mut plain = vec![];
        sample(90).d.save_to(&mut plain).unwrap();
        for (style, src) in [("table", plain), ("stream", sample(90).save().unwrap())] {
            let one = sign::sign(&src, &who, &note(None)).unwrap();
            assert!(one.starts_with(&src), "{kind} {style}: existing bytes changed");
            let two = sign::sign(&one, &who, &note(Some((1, area(40.0, 40.0, 200.0, 70.0))))).unwrap();
            assert!(two.starts_with(&one));
            let v = sign::verify(&two);
            assert_eq!(v.len(), 2, "{kind} {style}");
            assert!(
                v.iter().all(|s| s.integrity == Integrity::Intact
                    && s.signer == "Ada Example"
                    && s.self_signed
                    && s.in_date
                    && s.reason == "I agree"),
                "{v:?}"
            );
            assert_eq!(v.iter().map(|s| s.later_changes).collect::<Vec<_>>(), [true, false]);

            let f = t.path().join("signed.pdf");
            std::fs::write(&f, &two).unwrap();
            // The Poppler package for Windows comes without this program. Linux and macOS check the same files.
            if !cfg!(windows) {
                let p = Command::new("pdfsig").args(["-nocert"]).arg(&f).output().unwrap();
                let r = String::from_utf8_lossy(&p.stdout);
                assert_eq!(r.matches("Signature is Valid.").count(), 2, "{kind} {style}: {r}");
            }
            run(t.path(), "qpdf", &["--check", "signed.pdf"]);

            // A single changed byte in signed content is noticed, wherever it falls.
            let mut bad = two.clone();
            let i = bad.windows(5).position(|w| w == b"/Type").unwrap();
            bad[i + 1] ^= 1;
            assert!(sign::verify(&bad).iter().all(|s| s.integrity != Integrity::Intact));
            // Bytes added inside the reserved gap are noticed too.
            let mut wrapped = two.clone();
            let e = wrapped.windows(4).rposition(|w| w == b"00>>").unwrap();
            wrapped[e] = b'1';
            assert_ne!(
                sign::verify(&wrapped).last().map(|s| s.integrity),
                Some(Integrity::Intact),
                "padding"
            );
            // Additions after signing do not break it but are reported.
            let mut more = two.clone();
            more.extend(b"\n% extra\n");
            assert!(sign::verify(&more).iter().all(|s| s.later_changes));
        }
    }
}

#[test]
fn archive_copies_are_complete() {
    let mut d = sample(0);
    let id = d.page(0).unwrap();
    let f = d.d.add_object(Dictionary::from_iter([
        ("Type", name("Font")),
        ("Subtype", name("Type1")),
        ("BaseFont", name("Helvetica-Bold")),
        ("Encoding", name("WinAnsiEncoding")),
    ]));
    let n = d.add_resource(id, "Font", "F", f.into()).unwrap();
    d.draw(
        id,
        &format!("BT /{n} 14 Tf 40 300 Td (Caf\\351 opening hours) Tj ET"),
        false,
    )
    .unwrap();
    let root = d.root_id().unwrap();
    d.dict_mut(root).unwrap().set(
        "OpenAction",
        Dictionary::from_iter([
            ("S", name("JavaScript")),
            ("JS", Object::string_literal("app.alert(1)")),
        ]),
    );
    d.info_mut()
        .unwrap()
        .set("Title", Object::string_literal("Hours & <prices>"));
    let src = d.save().unwrap();
    let mut a = Doc::open(&src, None).unwrap();
    assert!(
        matches!(archive::convert(&mut a, false), Err(FfError::UnsupportedFont { .. })),
        "a missing font must be reported first"
    );
    let mut a = Doc::open(&src, None).unwrap();
    archive::convert(&mut a, true).unwrap();
    let out = a.save().unwrap();
    assert!(
        a.warnings.iter().any(|w| w.code == "archive-removed")
            && a.warnings.iter().any(|w| w.code == "font-substituted")
    );
    assert_eq!(archive::faults(&out).unwrap(), Vec::<String>::new());
    let plain = archive::faults(&src).unwrap();
    for f in ["colour profile", "description of the format", "fonts", "actions"] {
        assert!(plain.iter().any(|p| p == f), "{f}: {plain:?}");
    }
    // A copy that was changed afterwards no longer passes.
    let mut spoilt = Doc::open(&out, None).unwrap();
    let root = spoilt.root_id().unwrap();
    spoilt.dict_mut(root).unwrap().remove(b"OutputIntents");
    assert_eq!(archive::faults(&spoilt.save().unwrap()).unwrap(), ["colour profile"]);
    let back = Doc::open(&out, None).unwrap();
    assert!(archive::missing_fonts(&back).is_empty() && !back.catalog().unwrap().has(b"OpenAction"));
    let v = ff_pdf::Pdfium::get().unwrap().open(out, None).unwrap();
    assert!(v.text(0).unwrap().plain().contains("Café opening hours"));
    // Uncalibrated print colour is refused rather than guessed.
    let mut c = sample(0);
    let p = c.page(0).unwrap();
    c.draw(p, "0.1 0.9 0 0 k 10 10 50 50 re f", false).unwrap();
    assert!(archive::uses_cmyk(&c) && archive::convert(&mut c, true).is_err());
}

#[test]
fn checks_report_what_is_there() {
    let mut d = sample(0);
    d.info_mut().unwrap().set("Author", Object::string_literal("Ada"));
    let c = check::check(&d.save().unwrap(), None).unwrap();
    let has = |k: &str| c.findings.iter().any(|f| f.code == k);
    assert!(
        has("not-tagged")
            && has("no-title")
            && has("no-language")
            && has("fonts-included")
            && has("descriptive-data")
            && has("needs-a-person")
    );
    assert!(!has("scripts") && !has("fonts-missing") && !has("earlier-versions") && c.signatures.is_empty());
    assert!(c.findings.is_sorted_by_key(|f| std::cmp::Reverse(f.level)));
}

#[test]
fn a_standard_font_with_its_own_list_of_signs_is_archived_as_it_reads() {
    // As some form libraries write it: exceptions to the standard encoding, which has other quotation marks.
    let mut d = Doc::blank();
    let id = pages::blank_page(&mut d, 400.0, 600.0, None).unwrap();
    d.set_pages(&[id]).unwrap();
    let list: Vec<Object> = vec![
        24.into(),
        name("breve"),
        127.into(),
        name(".notdef"),
        128.into(),
        name("bullet"),
    ];
    let f = Object::Dictionary(Dictionary::from_iter([
        ("Type", name("Font")),
        ("Subtype", name("Type1")),
        ("BaseFont", name("Helvetica")),
        (
            "Encoding",
            Dictionary::from_iter([("Type", name("Encoding")), ("Differences", Object::Array(list))]).into(),
        ),
    ]));
    let n = d.add_resource(id, "Font", "F", f).unwrap();
    d.draw(
        id,
        &format!("BT /{n} 14 Tf 40 300 Td (\\200 the club's \\140open day') Tj ET"),
        false,
    )
    .unwrap();
    let src = d.save().unwrap();
    let read = |b: &[u8]| {
        let v = ff_pdf::Pdfium::get().unwrap().open(b.to_vec(), None).unwrap();
        v.text(0).unwrap().plain()
    };

    let mut a = Doc::open(&src, None).unwrap();
    archive::convert(&mut a, true).unwrap();
    let out = a.save().unwrap();
    assert_eq!(archive::faults(&out).unwrap(), Vec::<String>::new());
    assert!(
        read(&out).contains("• the club\u{2019}s \u{2018}open day\u{2019}"),
        "{}",
        read(&out)
    );
}
