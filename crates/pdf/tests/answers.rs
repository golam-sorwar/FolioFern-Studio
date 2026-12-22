//! Forms that calculate and check without scripts, and what signatures cover, allow and lead to.
//! External checkers: Poppler, qpdf and OpenSSL.
use ff_core::*;
use ff_pdf::{
    annot, changes, check,
    doc::{name, text},
    draw,
    fields::{self, Change},
    forms, pages,
    sign::{self, Extra, Identity, Note},
    trust, Doc, Pdfium,
};
use lopdf::{Dictionary, Object};
use std::{path::Path, process::Command, time::SystemTime};

fn area(x: f32, y: f32, w: f32, h: f32) -> Area {
    Area { x, y, w, h }
}
fn run(dir: &Path, program: &str, args: &[&str]) -> Vec<u8> {
    let o = Command::new(program)
        .args(args)
        .current_dir(dir)
        .output()
        .expect(program);
    let t = String::from_utf8_lossy(&o.stderr).into_owned();
    assert!(o.status.success(), "{program} {args:?}: {t}");
    o.stdout
}
fn blank(n: usize) -> Doc {
    let mut d = Doc::blank();
    let ids: Vec<_> = (0..n)
        .map(|_| pages::blank_page(&mut d, 400.0, 600.0, None).unwrap())
        .collect();
    d.set_pages(&ids).unwrap();
    d
}
fn field(kind: FieldKind, name: &str, area: Area) -> NewField {
    NewField {
        kind,
        name: name.into(),
        area,
        ..Default::default()
    }
}
fn answer(name: &str, value: &str) -> FieldValue {
    FieldValue {
        name: name.into(),
        value: value.into(),
    }
}
fn value(d: &Doc, n: &str) -> String {
    forms::fields(d).into_iter().find(|f| f.name == n).unwrap().value
}
fn js(s: &str) -> Object {
    Object::Dictionary(Dictionary::from_iter([("S", name("JavaScript")), ("JS", text(s))]))
}
/// Dark dots in a place, as PDFium and as Poppler draw them, and the words Poppler reads.
fn seen(b: &[u8], page: usize, a: &Area) -> (usize, usize, String) {
    let t = tempfile::tempdir().unwrap();
    std::fs::write(t.path().join("a.pdf"), b).unwrap();
    run(t.path(), "qpdf", &["--check", "a.pdf"]);
    run(t.path(), "pdftocairo", &["-png", "-r", "144", "a.pdf", "p"]);
    let dots = |img: &image::RgbaImage| {
        let r = |v: f32| (v * 2.0) as u32;
        // Inside the frame, so only what was filled in counts.
        (r(a.y) + 4..r(a.bottom()) - 4)
            .flat_map(|y| (r(a.x) + 4..r(a.right()) - 4).map(move |x| (x, y)))
            .filter(|(x, y)| img.get_pixel(*x, *y).0[..3].iter().all(|c| *c < 110))
            .count()
    };
    let mine = Pdfium::get()
        .unwrap()
        .open(b.to_vec(), None)
        .unwrap()
        .render(page, 144.0)
        .unwrap();
    let theirs = image::open(t.path().join(format!("p-{}.png", page + 1)))
        .unwrap()
        .to_rgba8();
    let words = String::from_utf8(run(t.path(), "pdftotext", &["-layout", "a.pdf", "-"])).unwrap();
    (dots(&mine), dots(&theirs), words)
}

#[test]
fn every_kind_of_field_shows_in_two_readers_before_and_after_flattening() {
    let mut d = blank(1);
    let places = [
        (FieldKind::Text, "town", area(40.0, 40.0, 200.0, 20.0), "Porto"),
        (
            FieldKind::Multiline,
            "notes",
            area(40.0, 80.0, 200.0, 60.0),
            "First line\nSecond line",
        ),
        (FieldKind::Date, "day", area(40.0, 160.0, 120.0, 20.0), "2026-03-09"),
        (FieldKind::Dropdown, "size", area(40.0, 200.0, 120.0, 20.0), "Large"),
        (FieldKind::List, "colour", area(40.0, 240.0, 120.0, 50.0), "Blue"),
        (FieldKind::Radio, "meal", area(40.0, 310.0, 20.0, 60.0), "Fish"),
        (FieldKind::Checkbox, "news", area(40.0, 390.0, 14.0, 14.0), "Yes"),
    ];
    for (k, n, a, _) in &places {
        let options = match k {
            FieldKind::Dropdown => vec!["Small".into(), "Large".into()],
            FieldKind::List => vec!["Red".into(), "Blue".into()],
            FieldKind::Radio => vec!["Meat".into(), "Fish".into(), "Neither".into()],
            _ => vec![],
        };
        let rule = (*k == FieldKind::Date).then(|| FieldRule {
            date: Some("d mmmm yyyy".into()),
            ..Default::default()
        });
        fields::add(
            &mut d,
            &NewField {
                options,
                rule,
                tooltip: format!("Your {n}"),
                ..field(*k, n, *a)
            },
        )
        .unwrap();
    }
    fields::add(
        &mut d,
        &field(FieldKind::Signature, "sign", area(40.0, 420.0, 160.0, 40.0)),
    )
    .unwrap();
    let empty = d.save().unwrap();
    let answers: Vec<_> = places.iter().map(|p| answer(p.1, p.3)).collect();
    forms::fill(&mut d, &answers).unwrap();
    assert_eq!(value(&d, "day"), "9 March 2026");
    assert_eq!(value(&d, "meal"), "Fish");
    let full = d.save().unwrap();
    let mut flat = Doc::open(&full, None).unwrap();
    annot::flatten(&mut flat, false, true).unwrap();
    let flat = flat.save().unwrap();
    for (_, n, a, _) in &places {
        let (before, now, locked) = (seen(&empty, 0, a), seen(&full, 0, a), seen(&flat, 0, a));
        assert!(
            now.0 > before.0 && now.1 > before.1,
            "{n}: {:?} {:?}",
            (before.0, before.1),
            (now.0, now.1)
        );
        assert!(locked.0 > before.0 && locked.1 > before.1, "{n} after flattening");
        for w in ["Porto", "Second line", "9 March 2026", "Large", "Blue"] {
            assert!(now.2.contains(w) && locked.2.contains(w), "{w}: {}", locked.2);
        }
    }
    assert!(forms::fields(&Doc::open(&flat, None).unwrap())
        .iter()
        .all(|f| f.name == "sign"));
    // A second answer takes the place of the first.
    forms::fill(&mut d, &[answer("meal", "Meat")]).unwrap();
    assert_eq!(value(&d, "meal"), "Meat");
    assert!(forms::fill(&mut d, &[answer("meal", "Soup")]).is_err());
}

#[test]
fn long_answers_shrink_and_what_cannot_fit_is_named() {
    let mut d = blank(1);
    let a = area(40.0, 40.0, 120.0, 40.0);
    fields::add(&mut d, &field(FieldKind::Multiline, "notes", a)).unwrap();
    let long = "A long answer that needs more room than its field has at the usual size, and Donaudampfschifffahrtsgesellschaft";
    forms::fill(&mut d, &[answer("notes", long)]).unwrap();
    assert!(
        !d.warnings.iter().any(|w| w.code == "field-overflow"),
        "{:?}",
        d.warnings
    );
    let b = d.save().unwrap();
    let words = seen(&b, 0, &a).2.split_whitespace().collect::<String>();
    assert!(words.contains(&long.split_whitespace().collect::<String>()), "{words}");
    // Nothing is drawn past the edge, not even a word longer than a line.
    let v = Pdfium::get().unwrap().open(b, None).unwrap().text(0).unwrap();
    let edge = v
        .chars
        .iter()
        .filter(|c| !c.0.is_whitespace())
        .map(|c| c.1.right())
        .fold(0.0, f32::max);
    assert!(edge <= a.right() + 0.5, "{edge}");
    forms::fill(&mut d, &[answer("notes", &long.repeat(20))]).unwrap();
    assert!(d
        .warnings
        .iter()
        .any(|w| w.code == "field-overflow" && w.detail == "notes"));
}

#[test]
fn sums_and_checks_work_as_data_and_scripts_never_run() {
    let mut d = blank(1);
    let number = |least| {
        Some(FieldRule {
            decimals: Some(2),
            least,
            ..Default::default()
        })
    };
    let sum = |from: &[&str]| {
        Some(FieldRule {
            reckon: Some(Reckon::Sum),
            from: from.iter().map(|s| s.to_string()).collect(),
            decimals: Some(2),
            ..Default::default()
        })
    };
    let at = |i: usize| area(40.0, 40.0 + 30.0 * i as f32, 120.0, 20.0);
    let mut list: Vec<NewField> = [
        ("total", sum(&["part", "tax"])),
        ("part", sum(&["a", "b"])),
        ("a", number(Some(0.0))),
        ("b", number(None)),
        ("tax", number(None)),
    ]
    .into_iter()
    .enumerate()
    .map(|(i, (n, rule))| NewField {
        rule,
        ..field(FieldKind::Text, n, at(i))
    })
    .collect();
    list.push(NewField {
        rule: Some(FieldRule {
            longest: Some(3),
            ..Default::default()
        }),
        ..field(FieldKind::Text, "code", at(6))
    });
    // The total comes first on the page and before the fields it needs.
    fields::add_all(&mut d, &list).unwrap();
    forms::fill(
        &mut d,
        &[answer("a", "1,000.10"), answer("b", "0.2"), answer("tax", "-5")],
    )
    .unwrap();
    assert_eq!(
        (value(&d, "part"), value(&d, "total")),
        ("1000.30".into(), "995.30".into())
    );
    let b = d.save().unwrap();
    assert!(seen(&b, 0, &at(0)).2.contains("995.30"));
    for (n, v) in [("a", "-1"), ("a", "many"), ("code", "1234")] {
        assert!(forms::fill(&mut d, &[answer(n, v)]).is_err(), "{n} = {v}");
    }
    // A circle is refused, and so is taking away a field that others need.
    let looped = Change {
        rule: sum(&["total"]).as_ref().map(|r| &*Box::leak(Box::new(r.clone()))),
        ..Default::default()
    };
    assert!(fields::change(&mut d, "a", &looped).is_err());
    assert!(fields::delete(&mut d, "a").is_err());
    fields::change(
        &mut d,
        "a",
        &Change {
            rename: Some("first"),
            tooltip: Some("Price before tax"),
            required: Some(true),
            ..Default::default()
        },
    )
    .unwrap();
    let f = forms::fields(&d);
    let part = f.iter().find(|f| f.name == "part").unwrap();
    assert_eq!(part.rule.as_ref().unwrap().from, ["first", "b"]);
    assert!(!part.script);
    let first = f.iter().find(|f| f.name == "first").unwrap();
    assert!(first.required && first.label == "Price before tax");

    // Someone's own script stays, is reported, and leaves the value alone.
    let id =
        d.d.objects
            .iter()
            .find(|(_, o)| o.as_dict().is_ok_and(|x| x.get(b"T").is_ok_and(|t| *t == text("tax"))))
            .map(|(i, _)| *i)
            .unwrap();
    d.dict_mut(id)
        .unwrap()
        .set("AA", Dictionary::from_iter([("C", js("event.value = 42;"))]));
    d.warnings.clear();
    forms::fill(&mut d, &[answer("b", "1")]).unwrap();
    assert_eq!(value(&d, "tax"), "-5.00");
    assert!(d.warnings.iter().any(|w| w.code == "calculations-not-run"));
    assert!(forms::fields(&d).iter().any(|f| f.name == "tax" && f.script));
}

#[test]
fn the_tab_key_follows_the_chosen_order() {
    let mut d = blank(1);
    for (i, n) in ["one", "two", "three"].iter().enumerate() {
        fields::add(
            &mut d,
            &field(FieldKind::Text, n, area(40.0, 40.0 + 40.0 * i as f32, 100.0, 20.0)),
        )
        .unwrap();
    }
    fields::arrange(&mut d, &["three".into(), "one".into()]).unwrap();
    let d = Doc::open(&d.save().unwrap(), None).unwrap();
    let names: Vec<String> = forms::fields(&d).into_iter().map(|f| f.name).collect();
    assert_eq!(names, ["three", "one", "two"]);
    let p = d.dict(d.page(0).unwrap()).unwrap();
    assert_eq!(p.get(b"Tabs").unwrap().as_name().unwrap(), b"W");
    let order: Vec<Object> = d
        .key(p, "Annots")
        .unwrap()
        .as_array()
        .unwrap()
        .iter()
        .map(|a| d.dict(a.as_reference().unwrap()).unwrap().get(b"T").unwrap().clone())
        .collect();
    assert_eq!(order, [text("three"), text("one"), text("two")]);
}

#[test]
fn places_to_fill_in_are_suggested_with_names() {
    let mut d = blank(1);
    for (t, x, y) in [
        ("Full name: ____________________", 40.0, 60.0),
        ("Date of birth", 40.0, 100.0),
        ("I agree", 62.0, 140.0),
        ("Remarks", 40.0, 180.0),
        ("Signature", 40.0, 330.0),
        ("Just a sentence. With full stops...", 40.0, 400.0),
    ] {
        draw::add_text(&mut d, 0, &area(x, y, 340.0, 20.0), t, 11.0, "#000000", false).unwrap();
    }
    let p = d.page(0).unwrap();
    // A box beside a label, a small box before one, a tall box below one, and a line above one.
    d.draw(
        p,
        "0 G 1 w 130 484 120 18 re S 42 448 11 11 re S 40 300 300 100 re S 40 278 m 220 278 l S",
        false,
    )
    .unwrap();
    let got = fields::suggest(&d, 0).unwrap();
    let short: Vec<(&str, FieldKind)> = got.iter().map(|f| (f.name.as_str(), f.kind)).collect();
    assert_eq!(
        short,
        [
            ("full-name", FieldKind::Text),
            ("date-of-birth", FieldKind::Date),
            ("i-agree", FieldKind::Checkbox),
            ("remarks", FieldKind::Multiline),
            ("signature", FieldKind::Signature),
        ],
        "{got:?}"
    );
    fields::add_all(&mut d, &got).unwrap();
    assert!(
        fields::suggest(&d, 0).unwrap().is_empty(),
        "places with a field are not suggested again"
    );
}

// ---- signatures ----

fn note(place: Option<(usize, Area)>) -> Note<'static> {
    Note {
        reason: "",
        location: "",
        place,
        when: SystemTime::now(),
    }
}
/// A made-up authority, a person it vouches for, a time service and a list of withdrawn certificates.
fn authority(dir: &Path) -> Identity {
    std::fs::write(
        dir.join("x.cnf"),
        "[req]\ndistinguished_name=dn\n[dn]\n[v3_ca]\nbasicConstraints=critical,CA:TRUE\nkeyUsage=critical,keyCertSign,cRLSign\n\
         [v3_user]\nbasicConstraints=CA:FALSE\nkeyUsage=critical,digitalSignature\n\
         [v3_time]\nbasicConstraints=CA:FALSE\nextendedKeyUsage=critical,timeStamping\n\
         [ca]\ndefault_ca=own\n[own]\ndatabase=index.txt\ndefault_md=sha256\ndefault_crl_days=20\ncrlnumber=number\n\
         [tsa]\ndefault_tsa=clock\n[clock]\nserial=serial\ncrypto_device=builtin\nsigner_cert=time.pem\ncerts=root.pem\n\
         signer_key=time.key\nsigner_digest=sha256\ndefault_policy=1.2.3.4.1\ndigests=sha256\nordering=no\ntsa_name=no\ness_cert_id_chain=no\n",
    )
    .unwrap();
    std::fs::write(dir.join("index.txt"), "").unwrap();
    std::fs::write(dir.join("number"), "01\n").unwrap();
    std::fs::write(dir.join("serial"), "01\n").unwrap();
    let new = |file: &str, subject: &str| {
        run(
            dir,
            "openssl",
            &[
                "req",
                "-config",
                "x.cnf",
                "-new",
                "-newkey",
                "rsa:2048",
                "-nodes",
                "-keyout",
                &format!("{file}.key"),
                "-out",
                &format!("{file}.csr"),
                "-subj",
                subject,
            ],
        );
    };
    new("root", "/CN=Synthetic Root");
    run(
        dir,
        "openssl",
        &[
            "x509",
            "-req",
            "-in",
            "root.csr",
            "-signkey",
            "root.key",
            "-days",
            "30",
            "-extfile",
            "x.cnf",
            "-extensions",
            "v3_ca",
            "-out",
            "root.pem",
        ],
    );
    for (file, subject, ext) in [
        ("user", "/CN=Ada Example", "v3_user"),
        ("time", "/CN=Synthetic Clock", "v3_time"),
    ] {
        new(file, subject);
        run(
            dir,
            "openssl",
            &[
                "x509",
                "-req",
                "-in",
                &format!("{file}.csr"),
                "-CA",
                "root.pem",
                "-CAkey",
                "root.key",
                "-CAcreateserial",
                "-days",
                "20",
                "-extfile",
                "x.cnf",
                "-extensions",
                ext,
                "-out",
                &format!("{file}.pem"),
            ],
        );
    }
    run(
        dir,
        "openssl",
        &[
            "pkcs12",
            "-export",
            "-inkey",
            "user.key",
            "-in",
            "user.pem",
            "-out",
            "user.p12",
            "-passout",
            "pass:synthetic",
        ],
    );
    Identity::open(&std::fs::read(dir.join("user.p12")).unwrap(), "synthetic").unwrap()
}
fn list(dir: &Path) -> Vec<u8> {
    run(
        dir,
        "openssl",
        &[
            "ca", "-config", "x.cnf", "-gencrl", "-keyfile", "root.key", "-cert", "root.pem", "-out", "crl.pem",
        ],
    );
    run(
        dir,
        "openssl",
        &["crl", "-in", "crl.pem", "-outform", "DER", "-out", "crl.der"],
    );
    std::fs::read(dir.join("crl.der")).unwrap()
}
/// Adds objects behind a file without touching what is there, as another program would.
fn later(b: &[u8], change: impl FnOnce(&mut lopdf::Document)) -> Vec<u8> {
    let old = lopdf::Document::load_mem(b).unwrap();
    let mut new = old.clone();
    change(&mut new);
    let from = b.windows(9).rposition(|w| w == b"startxref").unwrap();
    let from: usize = String::from_utf8_lossy(&b[from + 9..])
        .split_whitespace()
        .next()
        .unwrap()
        .parse()
        .unwrap();
    let (mut out, mut table) = (b.to_vec(), String::from("xref\n"));
    for (id, o) in &new.objects {
        if old.objects.get(id) == Some(o) {
            continue;
        }
        table += &format!("{} 1\n{:010} {:05} n \n", id.0, out.len(), id.1);
        // One object at a time through the library's own writer.
        let mut one = lopdf::Document::with_version("1.7");
        one.objects.insert(*id, o.clone());
        let mut w = vec![];
        one.save_to(&mut w).unwrap();
        let start = w.windows(4).position(|x| x == b" obj").unwrap();
        let start = w[..start].iter().rposition(|c| *c == b'\n').unwrap() + 1;
        let end = w.windows(6).position(|x| x == b"endobj").unwrap() + 6;
        out.extend(&w[start..end]);
        out.push(b'\n');
    }
    let root = old.trailer.get(b"Root").unwrap().as_reference().unwrap();
    let at = out.len();
    out.extend(
        format!(
            "{table}trailer\n<< /Size {} /Root {} {} R /Prev {from} >>\nstartxref\n{at}\n%%EOF\n",
            new.max_id + 1,
            root.0,
            root.1
        )
        .bytes(),
    );
    out
}
fn form_doc() -> Vec<u8> {
    let mut d = blank(1);
    fields::add(&mut d, &field(FieldKind::Text, "town", area(40.0, 40.0, 200.0, 20.0))).unwrap();
    fields::add(
        &mut d,
        &field(FieldKind::Signature, "sign", area(40.0, 100.0, 200.0, 60.0)),
    )
    .unwrap();
    d.save().unwrap()
}

#[test]
fn certification_tells_allowed_changes_from_others() {
    let t = tempfile::tempdir().unwrap();
    let who = authority(t.path());
    let with = |level| {
        let extra = Extra {
            field: Some("sign"),
            certify: Some(level),
        };
        sign::sign_with(&form_doc(), &who, &note(None), &extra).unwrap()
    };
    let b = with(2);
    let s = &sign::verify(&b)[0];
    assert_eq!(
        (s.integrity, s.certified, s.allowed),
        (Integrity::Intact, Some(2), Some(true))
    );
    assert_eq!((s.version, s.later_changes), (s.versions, false));
    // The field that was there is used, and shows the signature at its own place.
    let d = Doc::open(&b, None).unwrap();
    assert_eq!(
        forms::fields(&d).iter().filter(|f| f.type_name == "signature").count(),
        1
    );
    assert!(seen(&b, 0, &area(40.0, 100.0, 200.0, 60.0)).2.contains("Ada Example"));
    std::fs::write(t.path().join("s.pdf"), &b).unwrap();
    // The Poppler package for Windows comes without this program. Linux and macOS check the same file.
    if !cfg!(windows) {
        let said = String::from_utf8(run(t.path(), "pdfsig", &["-nocert", "s.pdf"])).unwrap();
        assert!(said.contains("Signature is Valid"), "{said}");
    }

    let find = |d: &lopdf::Document, n: &str| {
        d.objects
            .iter()
            .find(|(_, o)| o.as_dict().is_ok_and(|x| x.get(b"T").is_ok_and(|v| *v == text(n))))
            .map(|(i, _)| *i)
            .unwrap()
    };
    let answered = |b: &[u8]| {
        later(b, |d| {
            let id = find(d, "town");
            d.get_dictionary_mut(id).unwrap().set("V", text("Porto"));
        })
    };
    let noted = |b: &[u8]| {
        later(b, |d| {
            let page = d.get_pages()[&1];
            let a = d.add_object(Dictionary::from_iter([
                ("Type", name("Annot")),
                ("Subtype", name("Text")),
                ("Contents", text("Please check")),
            ]));
            let list = d.get_dictionary_mut(page).unwrap().get_mut(b"Annots").unwrap();
            list.as_array_mut().unwrap().push(a.into());
        })
    };
    let redrawn = |b: &[u8]| {
        later(b, |d| {
            let page = d.get_pages()[&1];
            let s = d.add_object(lopdf::Stream::new(Dictionary::new(), b"0 0 90 90 re f".to_vec()));
            d.get_dictionary_mut(page).unwrap().set("Contents", s);
        })
    };
    for (level, b, added, allowed) in [
        (1, answered(&with(1)), Addition::Answers, false),
        (2, answered(&with(2)), Addition::Answers, true),
        (2, noted(&with(2)), Addition::Comments, false),
        (3, noted(&with(3)), Addition::Comments, true),
        (3, redrawn(&with(3)), Addition::Content, false),
    ] {
        let s = &sign::verify(&b)[0];
        assert_eq!(s.integrity, Integrity::Intact);
        assert_eq!(s.additions.as_deref(), Some(&[added][..]), "level {level}");
        assert_eq!(
            (s.allowed, s.version, s.versions),
            (Some(allowed), s.versions - 1, s.version + 1)
        );
    }
    // A second signature counts as one, and only the first can certify.
    let twice = sign::sign(&b, &who, &note(Some((0, area(40.0, 300.0, 200.0, 60.0))))).unwrap();
    let all = sign::verify(&twice);
    assert_eq!(all.len(), 2);
    assert_eq!(all[0].additions.as_deref(), Some(&[Addition::Signature][..]));
    assert_eq!(
        (all[0].allowed, all[1].additions.as_deref()),
        (Some(true), Some(&[][..]))
    );
    let certify = Extra {
        certify: Some(1),
        ..Default::default()
    };
    assert!(sign::sign_with(&b, &who, &note(None), &certify).is_err());
    assert!(changes::since(&b, 10, &lopdf::Document::load_mem(&b).unwrap()).is_none());
}

#[test]
fn trust_needs_a_chosen_certificate_and_evidence_in_the_file() {
    let t = tempfile::tempdir().unwrap();
    let who = authority(t.path());
    let b = sign::sign(&form_doc(), &who, &note(None)).unwrap();
    let none = &sign::verify(&b)[0];
    assert_eq!((none.trust, none.revoked), (ChainTrust::Unknown, Revocation::Unknown));
    assert_eq!(none.stamp, None);

    std::fs::create_dir(t.path().join("trusted")).unwrap();
    std::fs::copy(t.path().join("root.pem"), t.path().join("trusted/root.pem")).unwrap();
    std::fs::write(t.path().join("trusted/other.txt"), "not a certificate").unwrap();
    let mine = trust::folder(&t.path().join("trusted"));
    assert_eq!(mine.len(), 1);
    let s = &sign::verify_with(&b, &mine)[0];
    assert_eq!((s.trust, s.revoked), (ChainTrust::Trusted, Revocation::Unknown));
    assert_eq!(s.chain, ["Ada Example", "Synthetic Root"]);
    let report = check::check_with(&b, None, &mine).unwrap();
    assert_eq!(report.signatures[0].trust, ChainTrust::Trusted);

    // Someone else with the same name is not the same certificate.
    let u = tempfile::tempdir().unwrap();
    authority(u.path());
    let wrong = trust::read(&std::fs::read(u.path().join("root.pem")).unwrap()).unwrap();
    assert_eq!(sign::verify_with(&b, &wrong)[0].trust, ChainTrust::Invalid);

    // Lists come from the document only.
    let evidence = |b: &[u8], crl: Vec<u8>| {
        later(b, |d| {
            let l = d.add_object(lopdf::Stream::new(Dictionary::new(), crl));
            let root = d.trailer.get(b"Root").unwrap().as_reference().unwrap();
            let dss = Dictionary::from_iter([("CRLs", Object::Array(vec![l.into()]))]);
            d.get_dictionary_mut(root).unwrap().set("DSS", dss);
        })
    };
    let s = &sign::verify_with(&evidence(&b, list(t.path())), &mine)[0];
    assert_eq!((s.integrity, s.revoked), (Integrity::Intact, Revocation::NotListed));
    assert_eq!(s.additions.as_deref(), Some(&[Addition::Evidence][..]));
    run(
        t.path(),
        "openssl",
        &[
            "ca", "-config", "x.cnf", "-revoke", "user.pem", "-keyfile", "root.key", "-cert", "root.pem",
        ],
    );
    // The withdrawal has to come before the time of signing.
    std::thread::sleep(std::time::Duration::from_millis(1100));
    let after = sign::sign(&form_doc(), &who, &note(None)).unwrap();
    let s = &sign::verify_with(&evidence(&after, list(t.path())), &mine)[0];
    assert_eq!(s.revoked, Revocation::Revoked);
}

#[test]
fn a_time_stamp_is_checked_on_its_own() {
    let t = tempfile::tempdir().unwrap();
    let who = authority(t.path());
    let mut b = sign::sign(&form_doc(), &who, &note(None)).unwrap();
    // The place of the signature is given to a time stamp made by OpenSSL.
    let (old, new) = (&b"ETSI.CAdES.detached"[..], &b"ETSI.RFC3161       "[..]);
    let at = b.windows(old.len()).position(|w| w == old).unwrap();
    b[at..at + old.len()].copy_from_slice(new);
    let d = lopdf::Document::load_mem(&b).unwrap();
    let range: Vec<usize> = d
        .objects
        .values()
        .filter_map(|o| o.as_dict().ok()?.get(b"ByteRange").ok()?.as_array().ok())
        .next()
        .unwrap()
        .iter()
        .map(|n| n.as_i64().unwrap() as usize)
        .collect();
    let signed = [&b[..range[1]], &b[range[2]..]].concat();
    std::fs::write(t.path().join("signed.bin"), signed).unwrap();
    run(
        t.path(),
        "openssl",
        &[
            "ts",
            "-query",
            "-data",
            "signed.bin",
            "-sha256",
            "-cert",
            "-out",
            "q.tsq",
        ],
    );
    run(
        t.path(),
        "openssl",
        &[
            "ts",
            "-reply",
            "-config",
            "x.cnf",
            "-queryfile",
            "q.tsq",
            "-token_out",
            "-out",
            "token.der",
        ],
    );
    let mut hex: String = std::fs::read(t.path().join("token.der"))
        .unwrap()
        .iter()
        .map(|b| format!("{b:02X}"))
        .collect();
    let room = range[2] - range[1] - 2;
    assert!(hex.len() < room);
    hex.extend(std::iter::repeat_n('0', room - hex.len()));
    b[range[1] + 1..range[2] - 1].copy_from_slice(hex.as_bytes());

    let mine = trust::read(&std::fs::read(t.path().join("root.pem")).unwrap()).unwrap();
    let s = &sign::verify_with(&b, &mine)[0];
    assert!(s.is_stamp);
    let stamp = s.stamp.as_ref().unwrap();
    assert_eq!((s.integrity, stamp.integrity), (Integrity::Intact, Integrity::Intact));
    assert_eq!(
        (stamp.trust, stamp.authority.as_str()),
        (ChainTrust::Trusted, "Synthetic Clock")
    );
    assert_eq!(
        sign::verify(&b)[0].stamp.as_ref().unwrap().trust,
        ChainTrust::NotTrusted
    );
    // The same stamp over other bytes is worth nothing.
    let i = b.windows(7).position(|w| w == b"/Annots").unwrap();
    b[i + 1] = b'a';
    assert_eq!(sign::verify_with(&b, &mine)[0].integrity, Integrity::Broken);
}
