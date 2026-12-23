//! Signer review, confirmation, locks, derivatives and the evidence around a signature.
use ff_core::*;
use ff_pdf::{
    compare,
    doc::text,
    fields, pages,
    sign::{self, Extra, FieldChange, Identity, IssueKind, NextAction, Note},
    trust, Doc,
};
use lopdf::{Dictionary, Object};
use std::{path::Path, process::Command, time::SystemTime};

fn area(x: f32, y: f32, w: f32, h: f32) -> Area {
    Area { x, y, w, h }
}
fn sample() -> Doc {
    let mut d = Doc::blank();
    let ids: Vec<_> = (0..2)
        .map(|_| pages::blank_page(&mut d, 400.0, 600.0, None).unwrap())
        .collect();
    d.set_pages(&ids).unwrap();
    ff_pdf::draw::add_text(
        &mut d,
        0,
        &area(40.0, 40.0, 300.0, 60.0),
        "Agreement for the garden",
        16.0,
        "#000000",
        false,
    )
    .unwrap();
    d
}
fn field_doc() -> Vec<u8> {
    let mut d = Doc::blank();
    let p = pages::blank_page(&mut d, 400.0, 600.0, None).unwrap();
    d.set_pages(&[p]).unwrap();
    fields::add(
        &mut d,
        &NewField {
            page: 0,
            area: area(40.0, 100.0, 200.0, 60.0),
            kind: FieldKind::Signature,
            name: "sign".into(),
            ..Default::default()
        },
    )
    .unwrap();
    fields::add(
        &mut d,
        &NewField {
            page: 0,
            area: area(40.0, 40.0, 200.0, 20.0),
            kind: FieldKind::Text,
            name: "town".into(),
            ..Default::default()
        },
    )
    .unwrap();
    d.save().unwrap()
}
fn run(dir: &Path, program: &str, args: &[&str]) {
    let o = Command::new(program)
        .args(args)
        .current_dir(dir)
        .output()
        .unwrap_or_else(|e| panic!("{program}: {e}"));
    let t = String::from_utf8_lossy(&o.stdout).into_owned() + &String::from_utf8_lossy(&o.stderr);
    assert!(o.status.success(), "{program} {args:?}: {t}");
}
/// Throwaway keys are made for each run and never stored in the repository.
fn identity(dir: &Path) -> (Vec<u8>, Vec<u8>) {
    run(
        dir,
        "openssl",
        &[
            "req",
            "-x509",
            "-newkey",
            "rsa:2048",
            "-nodes",
            "-keyout",
            "k.pem",
            "-out",
            "c.pem",
            "-days",
            "30",
            "-subj",
            "/CN=Ada Example",
        ],
    );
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
    (
        std::fs::read(dir.join("id.p12")).unwrap(),
        std::fs::read(dir.join("c.pem")).unwrap(),
    )
}
fn note(place: Option<(usize, Area)>, reason: &str) -> Note<'_> {
    Note {
        reason,
        location: "Dublin",
        place,
        when: SystemTime::now(),
    }
}
fn find_field(bytes: &[u8], name: &str) -> lopdf::ObjectId {
    let d = lopdf::Document::load_mem(bytes).unwrap();
    d.objects
        .iter()
        .find(|(_, o)| {
            o.as_dict()
                .ok()
                .and_then(|x| x.get(b"T").ok())
                .and_then(|v| doc_text(v))
                .is_some_and(|t| t == name)
        })
        .map(|(i, _)| *i)
        .unwrap()
}
fn doc_text(o: &Object) -> Option<String> {
    match o {
        Object::String(b, _) => Some(String::from_utf8_lossy(b).into_owned()),
        _ => None,
    }
}
fn rewrite(bytes: &[u8], change: impl FnOnce(&mut lopdf::Document)) -> Vec<u8> {
    let mut d = lopdf::Document::load_mem(bytes).unwrap();
    change(&mut d);
    let mut out = vec![];
    d.save_to(&mut out).unwrap();
    out
}
/// Adds an object behind a file without touching what is there, as another program would.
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
    if out.last() != Some(&b'\n') {
        out.push(b'\n');
    }
    for (id, o) in &new.objects {
        if old.objects.get(id) == Some(o) {
            continue;
        }
        table += &format!("{} 1\n{:010} {:05} n \n", id.0, out.len(), id.1);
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

#[test]
fn review_and_approval_bind_exact_bytes_and_settings() {
    let t = tempfile::tempdir().unwrap();
    let (p12, pem) = identity(t.path());
    let who = Identity::open(&p12, "synthetic").unwrap();
    let src = sample().save().unwrap();
    let at = area(40.0, 300.0, 200.0, 70.0);
    let review = sign::review(&src, &who, &note(Some((1, at)), "I agree"), &Extra::default()).unwrap();
    assert_eq!(review.signer, "Ada Example");
    assert_eq!((review.bytes, review.pages), (src.len(), 2));
    assert_eq!(review.revision.len(), 64);
    assert_eq!(review.plan.len(), 64);
    assert_eq!(review.planned.page, Some(1));
    assert_eq!(review.planned.area, Some(at));
    assert!(review
        .locations
        .iter()
        .any(|l| l.field == review.planned.field && l.page == Some(1)));
    assert!(review.existing.is_empty() && review.unresolved.is_empty() && review.changed_fields.is_empty());
    assert_eq!(
        review.permitted,
        [
            NextAction::Edit,
            NextAction::FillFields,
            NextAction::Sign,
            NextAction::Comment
        ]
    );
    assert_eq!(review.permitted[2].label(), "Add a signature");

    let mut approval = sign::approve(&review);
    assert!(approval.is_valid());
    assert!(sign::approval_matches(
        &approval,
        &src,
        &who,
        &note(Some((1, at)), "I agree"),
        &Extra::default()
    )
    .unwrap());
    let mut other = src.clone();
    other.extend(b"\n% changed after review\n");
    let err = sign::sign_confirmed(
        &other,
        &who,
        &note(Some((1, at)), "I agree"),
        &Extra::default(),
        &approval,
    )
    .unwrap_err();
    assert!(err.to_string().contains("changed after you reviewed"), "{err}");
    assert!(!sign::approval_matches(&approval, &src, &who, &note(Some((1, at)), "Other"), &Extra::default()).unwrap());
    let err =
        sign::sign_confirmed(&src, &who, &note(Some((1, at)), "Other"), &Extra::default(), &approval).unwrap_err();
    assert!(err.to_string().contains("signature settings changed"), "{err}");

    let signed = sign::sign_confirmed(
        &src,
        &who,
        &note(Some((1, at)), "I agree"),
        &Extra::default(),
        &approval,
    )
    .unwrap();
    assert!(signed.starts_with(&src));
    let verified = sign::verify(&signed);
    assert_eq!(verified.len(), 1);
    assert_eq!(verified[0].integrity, Integrity::Intact);

    approval.invalidate();
    assert!(!approval.is_valid());
    let err = sign::sign_confirmed(
        &src,
        &who,
        &note(Some((1, at)), "I agree"),
        &Extra::default(),
        &approval,
    )
    .unwrap_err();
    assert!(err.to_string().contains("no longer valid"), "{err}");
    let _ = pem;
}

#[test]
fn locked_fields_and_certification_levels_are_respected() {
    let t = tempfile::tempdir().unwrap();
    let (p12, pem) = identity(t.path());
    let who = Identity::open(&p12, "synthetic").unwrap();
    let base = field_doc();
    let sign_field = Extra {
        field: Some("sign"),
        certify: None,
    };
    let sign_id = find_field(&base, "sign");
    let read_only = rewrite(&base, |d| {
        d.get_dictionary_mut(sign_id).unwrap().set("Ff", 1);
    });
    let err = sign::sign_with(&read_only, &who, &note(None, ""), &sign_field).unwrap_err();
    assert!(err.to_string().contains("read-only"), "{err}");
    let widget_read_only = rewrite(&base, |d| {
        d.get_dictionary_mut(sign_id).unwrap().set("F", 68);
    });
    let err = sign::sign_with(&widget_read_only, &who, &note(None, ""), &sign_field).unwrap_err();
    assert!(err.to_string().contains("locked"), "{err}");
    let widget_locked = rewrite(&base, |d| {
        d.get_dictionary_mut(sign_id).unwrap().set("F", 132);
    });
    let err = sign::sign_with(&widget_locked, &who, &note(None, ""), &sign_field).unwrap_err();
    assert!(err.to_string().contains("locked"), "{err}");

    // The field that is there is used once, then refuses another signature.
    let once = sign::sign_with(&base, &who, &note(None, ""), &sign_field).unwrap();
    let err = sign::sign_with(&once, &who, &note(None, ""), &sign_field).unwrap_err();
    assert!(err.to_string().contains("signed already"), "{err}");
    let reviewed = sign::review(
        &once,
        &who,
        &note(Some((0, area(40.0, 300.0, 200.0, 60.0))), ""),
        &Extra::default(),
    )
    .unwrap();
    assert!(reviewed.locations.iter().any(|l| l.field == "sign" && l.signed));
    assert!(!reviewed.locations.iter().any(|l| l.field == "town"));

    // Certification level 1 forbids everything afterwards; level 2 allows filling in and signing.
    let p1 = sign::sign_with(
        &base,
        &who,
        &note(None, ""),
        &Extra {
            field: Some("sign"),
            certify: Some(1),
        },
    )
    .unwrap();
    let err = sign::sign_with(
        &p1,
        &who,
        &note(Some((0, area(40.0, 300.0, 200.0, 60.0))), ""),
        &Extra::default(),
    )
    .unwrap_err();
    assert!(
        err.to_string()
            .contains("certified this document against further changes"),
        "{err}"
    );
    let p2 = sign::sign_with(
        &base,
        &who,
        &note(None, ""),
        &Extra {
            field: Some("sign"),
            certify: Some(2),
        },
    )
    .unwrap();
    let twice = sign::sign_with(
        &p2,
        &who,
        &note(Some((0, area(40.0, 300.0, 200.0, 60.0))), ""),
        &Extra::default(),
    )
    .unwrap();
    assert_eq!(
        sign::verify(&twice)
            .iter()
            .map(|s| (s.integrity, s.certified))
            .collect::<Vec<_>>(),
        [(Integrity::Intact, Some(2)), (Integrity::Intact, None)]
    );
    let review = sign::review(
        &p2,
        &who,
        &note(Some((0, area(40.0, 300.0, 200.0, 60.0))), ""),
        &Extra::default(),
    )
    .unwrap();
    assert_eq!(review.permitted, [NextAction::FillFields, NextAction::Sign]);
    let _ = pem;
}

#[test]
fn changed_fields_and_unresolved_evidence_are_shown_before_signing() {
    let t = tempfile::tempdir().unwrap();
    let (p12, pem) = identity(t.path());
    let who = Identity::open(&p12, "synthetic").unwrap();
    let signed = sign::sign_with(
        &field_doc(),
        &who,
        &note(None, ""),
        &Extra {
            field: Some("sign"),
            certify: None,
        },
    )
    .unwrap();
    let changed = later(&signed, |d| {
        let id = d
            .objects
            .iter()
            .find(|(_, o)| {
                o.as_dict()
                    .ok()
                    .and_then(|x| x.get(b"T").ok())
                    .and_then(doc_text)
                    .is_some_and(|t| t == "town")
            })
            .map(|(i, _)| *i)
            .unwrap();
        d.get_dictionary_mut(id).unwrap().set("V", text("Porto"));
    });
    let review = sign::review(
        &changed,
        &who,
        &note(Some((0, area(40.0, 300.0, 200.0, 60.0))), ""),
        &Extra::default(),
    )
    .unwrap();
    assert_eq!(
        review.changed_fields,
        [FieldChange {
            name: "town".into(),
            before: String::new(),
            after: "Porto".into(),
        }]
    );
    assert_eq!(review.existing.len(), 1);
    assert!(review.existing[0].later_changes);
    assert_eq!(review.existing[0].integrity, Integrity::Intact);
    let kinds: Vec<_> = review.unresolved.iter().map(|i| i.kind).collect();
    assert!(kinds.contains(&IssueKind::Trust), "{kinds:?}");
    assert!(kinds.contains(&IssueKind::Revocation), "{kinds:?}");
    assert!(!kinds.contains(&IssueKind::Integrity), "{kinds:?}");
    let revocation = review
        .unresolved
        .iter()
        .find(|i| i.kind == IssueKind::Revocation)
        .unwrap();
    assert!(revocation.detail.starts_with("unknown"), "{}", revocation.detail);

    // With the signer's certificate chosen as trusted, only the unknown revocation remains.
    let mine = trust::read(&pem).unwrap();
    let trusted = sign::review_with(
        &changed,
        &who,
        &note(Some((0, area(40.0, 300.0, 200.0, 60.0))), ""),
        &Extra::default(),
        &mine,
    )
    .unwrap();
    let kinds: Vec<_> = trusted.unresolved.iter().map(|i| i.kind).collect();
    assert!(!kinds.contains(&IssueKind::Trust), "{kinds:?}");
    assert!(kinds.contains(&IssueKind::Revocation), "{kinds:?}");

    // Time is kept apart from integrity, trust and revocation.
    let late_time = SystemTime::now() + std::time::Duration::from_secs(60 * 86400);
    let late = sign::sign_with(
        &field_doc(),
        &who,
        &Note {
            reason: "",
            location: "",
            place: None,
            when: late_time,
        },
        &Extra {
            field: Some("sign"),
            certify: None,
        },
    )
    .unwrap();
    let late_review = sign::review(&late, &who, &note(None, ""), &Extra::default()).unwrap();
    let kinds: Vec<_> = late_review.unresolved.iter().map(|i| i.kind).collect();
    assert!(kinds.contains(&IssueKind::Time), "{kinds:?}");
    assert!(!kinds.contains(&IssueKind::Integrity), "{kinds:?}");
}

#[test]
fn broken_indexes_are_rewritten_before_signing() {
    let t = tempfile::tempdir().unwrap();
    let (p12, _) = identity(t.path());
    let who = Identity::open(&p12, "synthetic").unwrap();
    let break_xref = |mut bytes: Vec<u8>| {
        let after = bytes.windows(9).rposition(|w| w == b"startxref").unwrap() + 9;
        let start = bytes[after..].iter().position(|c| !c.is_ascii_whitespace()).unwrap() + after;
        let end = bytes[start..].iter().position(|c| c.is_ascii_whitespace()).unwrap() + start;
        bytes[start..end].fill(b'9');
        bytes
    };
    let src = break_xref(sample().save().unwrap());
    let out = sign::sign(&src, &who, &note(None, "")).unwrap();
    let verified = sign::verify(&out);
    assert_eq!(verified.len(), 1);
    assert_eq!(verified[0].integrity, Integrity::Intact);
    // A damaged index with an existing signature is refused rather than rewritten.
    let signed = sign::sign(&sample().save().unwrap(), &who, &note(None, "")).unwrap();
    let bad = break_xref(signed);
    let err = sign::sign(&bad, &who, &note(Some((1, area(40.0, 40.0, 200.0, 60.0))), "")).unwrap_err();
    assert!(err.to_string().contains("damaged"), "{err}");
}

#[test]
fn a_changed_copy_is_an_unsigned_derivative() {
    let t = tempfile::tempdir().unwrap();
    let (p12, _) = identity(t.path());
    let who = Identity::open(&p12, "synthetic").unwrap();
    let plain = sample().save().unwrap();
    let (same, removed) = sign::unsigned_derivative(&plain).unwrap();
    assert!(!removed);
    assert_eq!(same, plain);

    let signed = sign::sign(&sample().save().unwrap(), &who, &note(None, "")).unwrap();
    let (copy, removed) = sign::unsigned_derivative(&signed).unwrap();
    assert!(removed);
    assert_ne!(copy, signed);
    assert!(sign::verify(&copy).is_empty());
    // The derivative can be edited and signed again, but it is not the signed original.
    let again = sign::sign(&copy, &who, &note(Some((1, area(40.0, 300.0, 200.0, 60.0))), "")).unwrap();
    assert_eq!(sign::verify(&again).len(), 1);
    assert_eq!(sign::verify(&again)[0].integrity, Integrity::Intact);
}

#[test]
fn local_report_and_visual_comparison_are_honest() {
    let t = tempfile::tempdir().unwrap();
    let (p12, pem) = identity(t.path());
    let who = Identity::open(&p12, "synthetic").unwrap();
    let mine = trust::read(&pem).unwrap();
    let signed = sign::sign(&sample().save().unwrap(), &who, &note(None, "I agree")).unwrap();
    let handoff = sign::handoff(&signed, &mine);
    assert!(handoff.ready);
    assert_eq!(handoff.bytes, signed);
    assert_eq!(handoff.revision.len(), 64);
    assert_eq!(handoff.signatures.len(), 1);
    assert!(handoff.report.contains("Integrity: intact"));
    assert!(handoff.report.contains("Trust: trusted"));
    assert!(handoff.report.contains("Revocation: unknown"));
    assert!(handoff.report.contains("Covers:"));
    let no_trust = sign::verification_report(&signed, &[]);
    assert!(no_trust.contains("Trust: not trusted"));
    assert!(no_trust.contains("Revocation: unknown"));

    let mut spoilt = signed.clone();
    let i = spoilt.windows(5).skip(100).position(|w| w == b"/Type").unwrap() + 100;
    spoilt[i + 1] ^= 1;
    let broken = sign::handoff(&spoilt, &mine);
    assert!(!broken.ready);
    assert!(broken.signatures.iter().all(|s| s.integrity != Integrity::Intact));
    assert!(broken.report.contains("Integrity: broken") || broken.report.contains("Integrity: unsupported"));

    let two = later(&signed, |d| {
        let page = d.get_pages()[&1];
        let s = d.add_object(lopdf::Stream::new(
            Dictionary::new(),
            b"0.1 0.1 0.1 rg 10 10 100 100 re f".to_vec(),
        ));
        d.get_dictionary_mut(page).unwrap().set("Contents", s);
    });
    let diffs = sign::visual_difference(&two, 0, &CompareOptions::default()).unwrap();
    assert!(diffs.iter().any(compare::differs), "{diffs:?}");
    let err = sign::visual_difference(&two, 5, &CompareOptions::default()).unwrap_err();
    assert!(err.to_string().contains("no signature at that position"), "{err}");
}
