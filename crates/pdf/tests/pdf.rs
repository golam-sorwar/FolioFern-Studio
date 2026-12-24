//! T03-T07 and T09 for documents. External checkers: qpdf and Poppler.
use ff_core::*;
use ff_pdf::{
    annot, compare, compress,
    doc::{name, rect},
    draw, edit, forms, images, impose, inspect, outline, pages, protect, redact, render, split, Doc, Pdfium,
};
use lopdf::{Dictionary, Object, ObjectId};
use std::process::Command;

fn area(x: f32, y: f32, w: f32, h: f32) -> Area {
    Area { x, y, w, h }
}
fn sample(pages: usize) -> Doc {
    let mut d = Doc::blank();
    let ids: Vec<ObjectId> = (0..pages)
        .map(|_| pages::blank_page(&mut d, 595.0, 842.0, None).unwrap())
        .collect();
    d.set_pages(&ids).unwrap();
    for i in 0..pages {
        draw::add_text(
            &mut d,
            i,
            &area(60.0, 60.0, 460.0, 200.0),
            &format!("Sheet {} of the sample letter", i + 1),
            18.0,
            "#000000",
            false,
        )
        .unwrap();
        draw::add_text(
            &mut d,
            i,
            &area(60.0, 120.0, 460.0, 200.0),
            "Dear Resident, your meeting is in Room 12 on Friday.",
            12.0,
            "#224488",
            false,
        )
        .unwrap();
    }
    Doc::open(&d.save().unwrap(), None).unwrap()
}
fn view(b: &[u8]) -> render::View {
    Pdfium::get().unwrap().open(b.to_vec(), None).unwrap()
}
fn text(b: &[u8], p: usize) -> String {
    view(b).text(p).unwrap().plain()
}
/// qpdf validates structure; Poppler independently extracts text.
fn external(b: &[u8], password: &str) -> String {
    let t = tempfile::tempdir().unwrap();
    let f = t.path().join("a.pdf");
    std::fs::write(&f, b).unwrap();
    let q = Command::new("qpdf")
        .arg(format!("--password={password}"))
        .arg("--check")
        .arg(&f)
        .output()
        .expect("qpdf");
    assert!(
        q.status.success(),
        "qpdf: {}{}",
        String::from_utf8_lossy(&q.stdout),
        String::from_utf8_lossy(&q.stderr)
    );
    let p = Command::new("pdftotext")
        .args(["-enc", "UTF-8", "-upw", password, "-layout"])
        .arg(&f)
        .arg("-")
        .output()
        .expect("pdftotext");
    assert!(p.status.success());
    String::from_utf8_lossy(&p.stdout).into_owned()
}
fn neutral(b: &[u8]) {
    let d = Doc::open(b, None).unwrap();
    let t: Vec<String> = [
        "QuireHut",
        "quirehut",
        "FolioFern",
        "foliofern",
        "Sorwar",
        "lopdf",
        "PDFium",
    ]
    .map(String::from)
    .to_vec();
    assert!(!redact::contains(&d, b, &t), "branding found");
    assert!(d.info().is_none_or(|i| !i.has(b"Producer") && !i.has(b"Creator")));
}
/// Two pages painting one shared form, as in T05.
fn shared_form() -> Vec<u8> {
    let mut d = Doc::blank();
    let font = d.d.add_object(Dictionary::from_iter([
        ("Type", name("Font")),
        ("Subtype", name("Type1")),
        ("BaseFont", name("Helvetica")),
        ("Encoding", name("WinAnsiEncoding")),
    ]));
    let res = Dictionary::from_iter([("Font", Object::Dictionary(Dictionary::from_iter([("F1", font.into())])))]);
    let form = d.add_stream(
        Dictionary::from_iter([
            ("Type", name("XObject")),
            ("Subtype", name("Form")),
            ("BBox", rect([0.0, 0.0, 400.0, 100.0])),
            ("Resources", Object::Dictionary(res)),
        ]),
        b"BT /F1 16 Tf 20 40 Td (Room 12) Tj ( is on the left) Tj 0 -20 Td [(Bring )-20(your ticket)] TJ ET".to_vec(),
    );
    let xo = Dictionary::from_iter([(
        "XObject",
        Object::Dictionary(Dictionary::from_iter([("X1", form.into())])),
    )]);
    let c = d.add_stream(Dictionary::new(), b"q 1 0 0 1 50 600 cm /X1 Do Q".to_vec());
    let ids: Vec<ObjectId> = (0..2)
        .map(|_| {
            d.d.add_object(Dictionary::from_iter([
                ("Type", name("Page")),
                ("MediaBox", rect([0.0, 0.0, 500.0, 800.0])),
                ("Resources", Object::Dictionary(xo.clone())),
                ("Contents", c.into()),
            ]))
        })
        .collect();
    d.set_pages(&ids).unwrap();
    d.save().unwrap()
}
fn find_run(d: &Doc, page: usize, needle: &str) -> TextRun {
    inspect::page_content(d, page)
        .unwrap()
        .runs
        .into_iter()
        .find(|r| r.text.contains(needle))
        .unwrap_or_else(|| panic!("{needle}"))
}
fn diff_outside(a: &[u8], b: &[u8], p: usize, keep: Area) -> usize {
    let (x, y) = (view(a).render(p, 72.0).unwrap(), view(b).render(p, 72.0).unwrap());
    x.enumerate_pixels()
        .filter(|(i, j, q)| {
            let (i, j) = (*i as f32, *j as f32);
            !(i >= keep.x && i <= keep.right() && j >= keep.y && j <= keep.bottom())
                && q.0 != y.get_pixel(i as u32, j as u32).0
        })
        .count()
}

#[test]
fn edit_changes_one_page_of_a_shared_object() {
    let src = shared_form();
    let mut d = Doc::open(&src, None).unwrap();
    let r = find_run(&d, 0, "Room 12");
    assert_eq!(r.text, "Room 12 is on the left");
    assert!(r.blocked.is_empty());
    edit::replace_run(&mut d, 0, r.index, &r.text, "Room 25 is on the left", false, false).unwrap();
    let out = d.save().unwrap();
    assert!(text(&out, 0).contains("Room 25 is on the left") && !text(&out, 0).contains("12"));
    assert!(text(&out, 1).contains("Room 12"));
    let t = external(&out, "");
    assert_eq!(
        (t.matches("Room 25").count(), t.matches("Room 12").count()),
        (1, 1),
        "{t}"
    );
    assert_eq!(
        diff_outside(&src, &out, 0, r.area),
        0,
        "nothing outside the edited line moves"
    );
    assert_eq!(diff_outside(&src, &out, 1, area(0.0, 0.0, 0.0, 0.0)), 0);
    // Stale selections are refused.
    assert!(edit::replace_run(&mut d, 0, r.index, "Room 12 is on the left", "x", false, false).is_err());
    neutral(&out);
}

#[test]
fn subset_fonts_refuse_then_substitute() {
    let src = sample(1).save().unwrap();
    let mut d = Doc::open(&src, None).unwrap();
    let r = find_run(&d, 0, "Room 12");
    let new = r.text.replace("Friday", "Wednesday");
    assert!(matches!(
        edit::replace_run(
            &mut d,
            0,
            r.index,
            &r.text,
            &new.replace("Room 12", "Quay 7"),
            false,
            false
        ),
        Err(FfError::UnsupportedFont { .. })
    ));
    let want = r.text.replace("Room 12", "Quay 78");
    edit::replace_run(&mut d, 0, r.index, &r.text, &want, true, false).unwrap();
    assert!(d.warnings.iter().any(|w| w.code == "font-substituted"));
    let out = d.save().unwrap();
    assert!(text(&out, 0).contains("is in Quay 78 on Friday."), "{}", text(&out, 0));
    assert!(external(&out, "").contains("Quay 78"));
    // Bangla through substitution, shaped with conjuncts.
    let mut d = Doc::open(&src, None).unwrap();
    edit::replace_run(
        &mut d,
        0,
        r.index,
        &r.text,
        &r.text.replace("Resident", "প্রিয় বাসিন্দা"),
        true,
        false,
    )
    .unwrap();
    let out = d.save().unwrap();
    let t = text(&out, 0);
    assert!(t.contains('ব') && t.contains("Dear") && t.contains("Friday"), "{t}");
}

#[test]
fn overflow_is_reported_or_condensed() {
    let mut d = sample(1);
    let r = find_run(&d, 0, "Room 12");
    let long = r.text.replace(
        "Friday",
        "Friday or on another day after the resident meeting in our main room is done",
    );
    edit::replace_run(&mut d, 0, r.index, &r.text, &long, true, false).unwrap();
    assert!(d.warnings.iter().any(|w| w.code == "text-overflow"));
    let mut d = Doc::open(&shared_form(), None).unwrap();
    let r = find_run(&d, 0, "Room 12");
    edit::replace_run(&mut d, 0, r.index, &r.text, "Room 1234 is on the left", false, true).unwrap();
    let after = find_run(&d, 0, "1234");
    assert!((after.area.w - r.area.w).abs() < 0.6, "{} {}", after.area.w, r.area.w);
}

#[test]
fn find_and_replace_counts() {
    let mut d = sample(3);
    let r = edit::find_replace(
        &mut d,
        &[0, 1, 2],
        &edit::Replace {
            find: "room 12",
            new: "Room 21",
            case: false,
            whole: true,
            substitute: false,
            ..Default::default()
        },
    )
    .unwrap();
    assert_eq!((r.done, r.skipped), (3, 0));
    let b = d.save().unwrap();
    assert_eq!(external(&b, "").matches("Room 21").count(), 3);
    assert!(
        edit::find_replace(
            &mut d,
            &[0],
            &edit::Replace {
                find: "oom",
                new: "x",
                case: true,
                whole: true,
                substitute: false,
                ..Default::default()
            }
        )
        .is_err(),
        "whole word"
    );
    let v = view(&b);
    assert_eq!(v.text(1).unwrap().find("ROOM 21", false, false).len(), 1);
}

#[test]
fn office_pdf_edits() {
    // A real producer's output: kerned fragments, subset fonts, ligatures.
    let t = tempfile::tempdir().unwrap();
    std::fs::write(t.path().join("a.html"), "<html><body style='font-family:Liberation Serif'><h1>Office notice</h1><p style='text-align:justify'>The efficient officer will meet you in Room 12 at the front desk, and the office will offer first coffee to everyone who arrives before nine. Please bring 25 forms.</p><table border=1><tr><td>Left cell</td><td>Right cell</td></tr></table></body></html>").unwrap();
    let at = t.path().to_string_lossy().replace('\\', "/");
    let ok = Command::new("soffice")
        .arg(format!(
            "-env:UserInstallation=file://{}{at}/p",
            if cfg!(windows) { "/" } else { "" }
        ))
        .args(["--headless", "--convert-to", "pdf:writer_web_pdf_Export", "--outdir"])
        .arg(t.path())
        .arg(t.path().join("a.html"))
        .output()
        .unwrap();
    assert!(ok.status.success());
    let src = std::fs::read(t.path().join("a.pdf")).unwrap();
    let mut d = Doc::open(&src, None).unwrap();
    let r = find_run(&d, 0, "Room 12");
    edit::replace_run(
        &mut d,
        0,
        r.index,
        &r.text,
        &r.text.replace("Room 12", "Room 25"),
        false,
        false,
    )
    .unwrap();
    let out = d.save().unwrap();
    assert!(text(&out, 0).contains("Room 25") && external(&out, "").contains("Room 25"));
    assert!(
        diff_outside(
            &src,
            &out,
            0,
            area(r.area.x - 2.0, r.area.y - 2.0, r.area.w + 4.0, r.area.h + 4.0)
        ) == 0
    );
    assert!(text(&out, 0).contains("efficient officer"));
}

#[test]
fn page_operations_keep_geometry_links_and_counts() {
    let mut d = sample(6);
    outline::write(
        &mut d,
        &[
            OutlineItem {
                title: "One".into(),
                page: Some(0),
                children: vec![],
                ..Default::default()
            },
            OutlineItem {
                title: "Five".into(),
                page: Some(4),
                children: vec![OutlineItem {
                    title: "Two".into(),
                    page: Some(1),
                    children: vec![],
                    ..Default::default()
                }],
                ..Default::default()
            },
        ],
    )
    .unwrap();
    outline::add_link(&mut d, 0, &area(60.0, 60.0, 100.0, 20.0), None, Some(4)).unwrap();
    outline::add_link(&mut d, 0, &area(60.0, 90.0, 100.0, 20.0), None, Some(1)).unwrap();
    assert!(outline::add_link(&mut d, 0, &area(1.0, 1.0, 9.0, 9.0), Some("javascript:x"), None).is_err());
    pages::arrange(&mut d, &[4, 0, 2, 0]).unwrap();
    let b = d.save().unwrap();
    let d = Doc::open(&b, None).unwrap();
    assert_eq!(d.page_ids().len(), 4);
    let o = outline::read(&d);
    assert_eq!((o[0].page, o[1].page, o.len()), (Some(1), Some(0), 2), "{o:?}");
    assert!(o[1].children.is_empty(), "the bookmark to a removed page is gone");
    let t = external(&b, "");
    assert!(
        t.find("Sheet 5").unwrap() < t.find("Sheet 1").unwrap()
            && !t.contains("Sheet 2")
            && t.matches("Sheet 1").count() == 2
    );
    // Removed text is not left behind anywhere in the file.
    assert!(!redact::contains(&d, &b, &["Sheet 6".into()]));
    assert!(pages::arrange(&mut Doc::open(&b, None).unwrap(), &[]).is_err());

    for rot in [0, 90, 180, 270] {
        let mut d = sample(1);
        pages::rotate(&mut d, &[0], rot).unwrap();
        let g = d.geo(d.page(0).unwrap()).unwrap().size();
        draw::add_text(
            &mut d,
            0,
            &area(100.0, 300.0, 300.0, 40.0),
            "Upright marker",
            20.0,
            "#ff0000",
            false,
        )
        .unwrap();
        annot::add(
            &mut d,
            0,
            AnnotKind::Highlight,
            &[area(100.0, 300.0, 140.0, 24.0)],
            &[],
            "#ffee00",
            "",
            "Reviewer",
        )
        .unwrap();
        let b = d.save().unwrap();
        let v = view(&b);
        assert!((v.size(0).unwrap().0 as f64 - g.0).abs() < 0.1);
        let w = v.text(0).unwrap().words();
        let m = w.iter().find(|w| w.text == "marker").unwrap();
        assert!(
            m.area.y > 295.0 && m.area.y < 330.0 && m.area.x > 165.0 && m.area.w > m.area.h,
            "{rot}: {:?}",
            m.area
        );
        let run = find_run(&Doc::open(&b, None).unwrap(), 0, "Upright");
        assert!(
            (run.area.y - m.area.y).abs() < 6.0 && run.area.x > 99.0 && run.area.x < 103.0,
            "{rot}: {:?}",
            run.area
        );
        let img = v.render(0, 72.0).unwrap();
        assert_eq!(
            img.get_pixel(235, 304).0,
            [255, 238, 0, 255],
            "highlight lands where asked at {rot}"
        );
        // Resizing moves annotations with their content.
        let mut d = Doc::open(&b, None).unwrap();
        pages::resize(&mut d, &[0], g.0 / 2.0, g.1 / 2.0, PageFit::Fit).unwrap();
        let b = d.save().unwrap();
        assert_eq!(
            view(&b).render(0, 72.0).unwrap().get_pixel(117, 152).0,
            [255, 238, 0, 255],
            "{rot}"
        );
    }
}

#[test]
fn unusual_boxes_and_user_unit() {
    let mut d = sample(1);
    let p = d.page(0).unwrap();
    d.dict_mut(p)
        .unwrap()
        .set("MediaBox", rect([-100.0, -50.0, 595.0, 842.0]));
    d.dict_mut(p).unwrap().set("UserUnit", 2);
    let b = d.save().unwrap();
    let d = Doc::open(&b, None).unwrap();
    let i = inspect::info(&d).unwrap();
    assert_eq!((i.pages[0].width, i.pages[0].height), (1390.0, 1784.0));
    let r = find_run(&d, 0, "Sheet 1");
    assert!((r.area.x - 320.0).abs() < 4.0, "{:?}", r.area);
    let mut d = Doc::open(&b, None).unwrap();
    pages::crop(&mut d, &[0], 200.0, 0.0, 0.0, 100.0).unwrap();
    let g = d.geo(d.page(0).unwrap()).unwrap();
    assert_eq!(g.size(), (1190.0, 1684.0));
    assert!((find_run(&d, 0, "Sheet 1").area.x - 120.0).abs() < 4.0);
}

#[test]
fn merge_keeps_forms_bookmarks_and_text() {
    let part = |n: &str| {
        let mut d = sample(2);
        forms::add_field(
            &mut d,
            0,
            &area(60.0, 400.0, 200.0, 24.0),
            FieldKind::Text,
            "name",
            &[],
            false,
            "",
        )
        .unwrap();
        forms::fill(
            &mut d,
            &[FieldValue {
                name: "name".into(),
                value: n.into(),
            }],
        )
        .unwrap();
        outline::write(
            &mut d,
            &[OutlineItem {
                title: n.into(),
                page: Some(1),
                children: vec![],
                ..Default::default()
            }],
        )
        .unwrap();
        d
    };
    let mut a = part("Alpha");
    let mut ids = a.page_ids();
    ids.extend(a.absorb(part("Beta")).unwrap());
    a.set_pages(&ids).unwrap();
    let b = a.save().unwrap();
    let d = Doc::open(&b, None).unwrap();
    let f = forms::fields(&d);
    assert_eq!(
        f.iter()
            .map(|f| (f.name.as_str(), f.value.as_str(), f.page))
            .collect::<Vec<_>>(),
        [("name", "Alpha", Some(0)), ("name_2", "Beta", Some(2))]
    );
    assert!(d.warnings.is_empty());
    external(&b, "");
    // Dropping the pages drops their fields.
    let mut d = d;
    pages::arrange(&mut d, &[2, 3]).unwrap();
    assert_eq!(forms::fields(&d).len(), 1);
}

#[test]
fn split_rules() {
    let mut d = sample(7);
    outline::write(
        &mut d,
        &[
            OutlineItem {
                title: "Intro".into(),
                page: Some(0),
                children: vec![],
                ..Default::default()
            },
            OutlineItem {
                title: "Body".into(),
                page: Some(3),
                children: vec![],
                ..Default::default()
            },
        ],
    )
    .unwrap();
    let src = d.save().unwrap();
    let go = |r: SplitBy| {
        split::split(&mut Doc::open(&src, None).unwrap(), &r)
            .map(|v| v.into_iter().map(|p| (p.0, p.2, p.1)).collect::<Vec<_>>())
    };
    let v = go(SplitBy::Every { pages: 3 }).unwrap();
    assert_eq!(
        v.iter().map(|p| (p.0.as_str(), p.1)).collect::<Vec<_>>(),
        [("pages-001-003", 3), ("pages-004-006", 3), ("page-007", 1)]
    );
    assert!(text(&v[1].2, 0).contains("Sheet 4"));
    let v = go(SplitBy::Bookmarks { depth: 1 }).unwrap();
    assert_eq!(v.iter().map(|p| p.1).collect::<Vec<_>>(), [3, 4]);
    let v = go(SplitBy::Ranges {
        ranges: vec!["1-2".into(), "7,1".into()],
    })
    .unwrap();
    assert!(text(&v[1].2, 0).contains("Sheet 7"));
    let one = v[0].2.len() as u64;
    let v = go(SplitBy::Size { max_bytes: one + 200 }).unwrap();
    assert!(v.iter().all(|p| p.2.len() as u64 <= one + 200) && v.iter().map(|p| p.1).sum::<usize>() == 7);
    assert!(matches!(
        go(SplitBy::Size { max_bytes: 100 }),
        Err(FfError::SizeUnreachable { .. })
    ));
    let v = go(SplitBy::TextChange {
        area: area(55.0, 55.0, 90.0, 30.0),
    })
    .unwrap();
    assert_eq!(v.len(), 7);
}

#[test]
fn imposition_and_stamps() {
    let mut d = sample(5);
    let s = draw::Stamp {
        text: "Page {page} of {total}",
        position: Anchor::Bottom,
        size: 10.0,
        margin: 20.0,
        colour: "#000000",
        opacity: 1.0,
        angle: 0.0,
        tile: false,
        start: 1,
        style: NumberStyle::Arabic,
        digits: 0,
    };
    draw::stamp(&mut d, &[0, 1, 2, 3, 4], &s).unwrap();
    let b = d.save().unwrap();
    assert!(text(&b, 4).contains("Page 5 of 5"));
    // Digits fill up a Bates number and leave the page number as it is said.
    let mut bates = sample(2);
    let both = draw::Stamp {
        text: "Page {page} as {bates}",
        digits: 6,
        ..s
    };
    draw::stamp(&mut bates, &[0, 1], &both).unwrap();
    assert!(text(&bates.save().unwrap(), 1).contains("Page 2 as 000002"));
    let mut x = Doc::open(&b, None).unwrap();
    impose::n_up(&mut x, 2, 1, 842.0, 595.0, 10.0).unwrap();
    let o = x.save().unwrap();
    assert_eq!(view(&o).pages, 3);
    assert!(text(&o, 0).contains("Sheet 1") && text(&o, 0).contains("Sheet 2"));
    let mut x = Doc::open(&b, None).unwrap();
    impose::booklet(&mut x, 842.0, 595.0, false).unwrap();
    assert!(x.warnings.iter().any(|w| w.code == "blank-pages-added"));
    let o = x.save().unwrap();
    assert_eq!(view(&o).pages, 4);
    assert!(text(&o, 1).contains("Sheet 2"));
    let mut x = Doc::open(&b, None).unwrap();
    pages::arrange(&mut x, &[0]).unwrap();
    impose::poster(&mut x, 2, 2, 595.0, 842.0, 20.0, true).unwrap();
    let o = x.save().unwrap();
    assert_eq!(view(&o).pages, 4);
    external(&o, "");
}

#[test]
fn protection_round_trip() {
    let mut d = sample(2);
    let allow = Permissions {
        print: true,
        copy: false,
        edit: false,
    };
    let b = protect::protect(&mut d, "open-me", "boss", allow).unwrap();
    assert!(matches!(Doc::open(&b, None), Err(FfError::PasswordRequired)));
    assert!(matches!(Doc::open(&b, Some("nope")), Err(FfError::WrongPassword)));
    let user = Doc::open(&b, Some("open-me")).unwrap();
    assert!(user.was_encrypted && !user.may_edit);
    assert!(Doc::open(&b, Some("boss")).unwrap().may_edit);
    assert!(external(&b, "open-me").contains("Sheet 1"));
    let raw = String::from_utf8_lossy(&b);
    assert!(raw.contains("AESV3") && !raw.contains("Room 12"));
    let mut open = Doc::open(&b, Some("boss")).unwrap();
    let plain = open.save().unwrap();
    assert!(text(&plain, 0).contains("Sheet 1"));
    assert!(protect::protect(&mut sample(1), "same", "same", allow).is_err());
}

#[test]
fn forms_round_trip() {
    let mut d = sample(1);
    let opts: Vec<String> = vec!["Dublin".into(), "Porto".into()];
    forms::add_field(
        &mut d,
        0,
        &area(60.0, 300.0, 200.0, 24.0),
        FieldKind::Text,
        "full_name",
        &[],
        true,
        "Your name",
    )
    .unwrap();
    forms::add_field(
        &mut d,
        0,
        &area(60.0, 340.0, 200.0, 80.0),
        FieldKind::Multiline,
        "notes",
        &[],
        false,
        "",
    )
    .unwrap();
    forms::add_field(
        &mut d,
        0,
        &area(60.0, 430.0, 16.0, 16.0),
        FieldKind::Checkbox,
        "agree",
        &[],
        false,
        "",
    )
    .unwrap();
    forms::add_field(
        &mut d,
        0,
        &area(60.0, 460.0, 120.0, 22.0),
        FieldKind::Dropdown,
        "city",
        &opts,
        false,
        "",
    )
    .unwrap();
    assert!(forms::add_field(
        &mut d,
        0,
        &area(1.0, 1.0, 50.0, 20.0),
        FieldKind::Text,
        "agree",
        &[],
        false,
        ""
    )
    .is_err());
    let v = |n: &str, x: &str| FieldValue {
        name: n.into(),
        value: x.into(),
    };
    forms::fill(
        &mut d,
        &[
            v("full_name", "José Ñandú রহিম"),
            v(
                "notes",
                "First line\nSecond line that wraps across the available width of this box",
            ),
            v("agree", "true"),
            v("city", "Porto"),
        ],
    )
    .unwrap();
    assert!(forms::fill(&mut d, &[v("city", "Atlantis")]).is_err());
    let b = d.save().unwrap();
    let d2 = Doc::open(&b, None).unwrap();
    let f = forms::fields(&d2);
    assert_eq!(
        f.iter().map(|f| f.value.as_str()).collect::<Vec<_>>(),
        [
            "José Ñandú রহিম",
            "First line\nSecond line that wraps across the available width of this box",
            "Yes",
            "Porto"
        ]
    );
    assert!(f[0].required && f[0].label == "Your name");
    let t = external(&b, "");
    assert!(
        t.contains("Porto") && t.contains("José"),
        "another viewer shows the values: {t}"
    );
    let mut d2 = d2;
    annot::flatten(&mut d2, true, true).unwrap();
    let b2 = d2.save().unwrap();
    assert!(forms::fields(&Doc::open(&b2, None).unwrap()).is_empty());
    assert!(text(&b2, 0).contains("Porto") && text(&b2, 0).contains("Second line"));
}

#[test]
fn review_marks() {
    let mut d = sample(1);
    for (k, c) in [
        (AnnotKind::Highlight, "#ffee00"),
        (AnnotKind::Underline, "#ff0000"),
        (AnnotKind::Squiggly, "#ff0000"),
        (AnnotKind::StrikeOut, "#ff0000"),
        (AnnotKind::Note, "#ffcc00"),
        (AnnotKind::FreeText, "#0000ff"),
    ] {
        annot::add(
            &mut d,
            0,
            k,
            &[area(60.0, 200.0, 120.0, 20.0)],
            &[],
            c,
            "Check this",
            "Reviewer",
        )
        .unwrap();
    }
    annot::add(
        &mut d,
        0,
        AnnotKind::Ink,
        &[],
        &[Point { x: 100.0, y: 500.0 }, Point { x: 200.0, y: 550.0 }],
        "#000000",
        "",
        "Reviewer",
    )
    .unwrap();
    annot::edit(&mut d, 0, 0, "Changed").unwrap();
    annot::delete(&mut d, 0, Some(1)).unwrap();
    let b = d.save().unwrap();
    external(&b, "");
    let d = Doc::open(&b, None).unwrap();
    let l = annot::list(&d, 0).unwrap();
    assert_eq!(
        (l.len(), l[0].contents.as_str(), l[0].author.as_str()),
        (6, "Changed", "Reviewer")
    );
    neutral(&b);
}

#[test]
fn redaction_removes_every_copy() {
    // T06: secrets in text, a comment, an attachment, metadata, a hidden layer, cropped content and an old revision.
    let mut d = sample(2);
    draw::add_text(
        &mut d,
        0,
        &area(60.0, 500.0, 300.0, 20.0),
        "VISIBLE-111",
        14.0,
        "#000000",
        false,
    )
    .unwrap();
    annot::add(
        &mut d,
        0,
        AnnotKind::Note,
        &[area(300.0, 300.0, 20.0, 20.0)],
        &[],
        "#ffcc00",
        "COMMENT-222",
        "Reviewer",
    )
    .unwrap();
    inspect::set_info(
        &mut d,
        [
            ("Title", Some("META-333")),
            ("Author", None),
            ("Subject", None),
            ("Keywords", None),
        ],
        None,
    )
    .unwrap();
    inspect::write_xmp(&mut d).unwrap();
    let ef = d.add_stream(
        Dictionary::from_iter([("Type", name("EmbeddedFile"))]),
        b"ATTACH-444".to_vec(),
    );
    let fs = d.d.add_object(Dictionary::from_iter([
        ("Type", name("Filespec")),
        ("F", Object::string_literal("a.txt")),
        ("EF", Object::Dictionary(Dictionary::from_iter([("F", ef.into())]))),
    ]));
    let root = d.root_id().unwrap();
    let tree = Dictionary::from_iter([(
        "EmbeddedFiles",
        Object::Dictionary(Dictionary::from_iter([(
            "Names",
            Object::Array(vec![Object::string_literal("a.txt"), fs.into()]),
        )])),
    )]);
    d.dict_mut(root).unwrap().set("Names", tree);
    d.dict_mut(root).unwrap().set(
        "OpenAction",
        Dictionary::from_iter([
            ("S", name("JavaScript")),
            ("JS", Object::string_literal("app.alert('SCRIPT-555')")),
        ]),
    );
    let p2 = d.page(1).unwrap();
    d.draw(p2, "/OC /Hidden BDC BT ET EMC", false).unwrap();
    draw::add_text(
        &mut d,
        1,
        &area(60.0, 700.0, 300.0, 20.0),
        "CROPPED-666",
        14.0,
        "#000000",
        false,
    )
    .unwrap();
    pages::crop(&mut d, &[1], 0.0, 0.0, 0.0, 300.0).unwrap();
    let mut src = d.save().unwrap();
    src.extend(b"\n% OLDREV-777\n");
    let secrets: Vec<String> = [
        "VISIBLE-111",
        "COMMENT-222",
        "META-333",
        "ATTACH-444",
        "SCRIPT-555",
        "CROPPED-666",
        "OLDREV-777",
    ]
    .map(String::from)
    .to_vec();
    let before = Doc::open(&src, None).unwrap();
    for s in &secrets {
        if !s.starts_with("VIS") && !s.starts_with("CROP") {
            assert!(
                redact::contains(&before, &src, std::slice::from_ref(s)),
                "fixture holds {s}"
            );
        }
    }
    let hit = view(&src).text(0).unwrap().find("VISIBLE-111", true, false)[0].0[0];
    let marks = [RedactMark { page: 0, area: hit }];
    let (out, n) = redact::redact(&src, &marks, 150.0, "#000000", &secrets).unwrap();
    assert_eq!(n, 2);
    let after = Doc::open(&out, None).unwrap();
    assert!(!redact::contains(&after, &out, &secrets));
    assert!(external(&out, "").trim().is_empty());
    neutral(&out);
    // A term that is part of the retained structure forces a failure and no output.
    assert!(matches!(
        redact::redact(&src, &marks, 100.0, "#000000", &["MediaBox".into()]),
        Err(FfError::VerificationFailed { .. })
    ));

    let mut s = Doc::open(&src, None).unwrap();
    redact::sanitise(&mut s).unwrap();
    let b = s.save().unwrap();
    let s = Doc::open(&b, None).unwrap();
    assert!(!redact::contains(
        &s,
        &b,
        &secrets[1..5]
            .iter()
            .cloned()
            .chain([secrets[6].clone()])
            .collect::<Vec<_>>()
    ));
    assert!(text(&b, 0).contains("VISIBLE-111"));
    external(&b, "");
}

#[test]
fn compression_and_grey() {
    let img = image::RgbImage::from_fn(1600, 1200, |x, y| {
        image::Rgb([(x / 7) as u8, (y / 5) as u8, ((x * y) % 97) as u8])
    });
    let mut c = std::io::Cursor::new(vec![]);
    img.write_to(&mut c, image::ImageFormat::Png).unwrap();
    let mut d = sample(2);
    for p in 0..2 {
        draw::add_image(&mut d, p, &area(60.0, 300.0, 300.0, 225.0), c.get_ref(), 1.0).unwrap();
    }
    let src = d.save().unwrap();
    let none = || false;
    let (l, _) = compress::compress(&src, Preset::Lossless, None, None, None, &none).unwrap();
    assert!(
        (l.len() as f64) < src.len() as f64 * 0.6,
        "identical pictures are stored once: {} {}",
        l.len(),
        src.len()
    );
    let (s, _) = compress::compress(&src, Preset::Screen, None, None, None, &none).unwrap();
    assert!(s.len() < l.len() / 2);
    assert!(external(&s, "").contains("Room 12"), "text stays text");
    let (t, _) = compress::compress(&src, Preset::Screen, Some(60_000), None, None, &none).unwrap();
    assert!(t.len() <= 60_000);
    assert!(matches!(
        compress::compress(&src, Preset::Screen, Some(900), None, None, &none),
        Err(FfError::SizeUnreachable { .. })
    ));
    let mut g = Doc::open(&src, None).unwrap();
    compress::grayscale(&mut g).unwrap();
    let g = g.save().unwrap();
    assert!(view(&g)
        .render(0, 50.0)
        .unwrap()
        .pixels()
        .all(|p| p[0].abs_diff(p[1]) < 6 && p[1].abs_diff(p[2]) < 6));
    assert!(text(&g, 0).contains("Room 12"));
    assert_eq!(images::extract(&Doc::open(&src, None).unwrap()).unwrap().0.len(), 2);
}

#[test]
fn comparison_aligns_inserted_pages() {
    let a = sample(3);
    let mut b = sample(3);
    let r = find_run(&b, 1, "Room 12");
    edit::replace_run(
        &mut b,
        1,
        r.index,
        &r.text,
        &r.text.replace("Room 12", "Room 21"),
        false,
        false,
    )
    .unwrap();
    pages::insert_blank(&mut b, 1, 1, None, None).unwrap();
    let (mut a, mut b) = (a, b);
    let d = compare::compare(a.save().unwrap(), b.save().unwrap(), &Default::default()).unwrap();
    assert_eq!(
        d.iter().map(|d| (d.left, d.right)).collect::<Vec<_>>(),
        [
            (Some(0), Some(0)),
            (None, Some(1)),
            (Some(1), Some(2)),
            (Some(2), Some(3))
        ]
    );
    assert!(d[0].regions.is_empty() && d[3].regions.is_empty() && d[2].regions.len() == 1);
    assert_eq!(
        (d[2].removed.as_slice(), d[2].added.as_slice()),
        (&["12".to_string()][..], &["21".to_string()][..])
    );
}

#[test]
fn damaged_and_hostile_files() {
    let src = sample(3).save().unwrap();
    for n in [0, 10, 200, src.len() / 2, src.len() - 30] {
        let _ = Doc::open(&src[..n], None);
        let _ = Pdfium::get().unwrap().open(src[..n].to_vec(), None);
    }
    // A lost cross-reference table is rebuilt.
    let mut cut = src.clone();
    let at = cut.windows(9).rposition(|w| w == b"startxref").unwrap();
    cut[at + 10] = b'9';
    let d = Doc::open(&cut, None);
    assert!(d.is_ok_and(|d| d.page_ids().len() == 3 && d.recovered));
    // A page tree that contains itself terminates.
    let mut d = Doc::blank();
    let root = d.catalog().unwrap().get(b"Pages").unwrap().as_reference().unwrap();
    d.dict_mut(root).unwrap().set("Kids", Object::Array(vec![root.into()]));
    let mut out = vec![];
    d.d.save_to(&mut out).unwrap();
    assert!(Doc::open(&out, None).is_ok_and(|d| d.page_ids().is_empty()));
}

/// A page kept on its own must not carry pictures that only other pages showed.
#[test]
fn removed_pages_leave_no_pictures_behind() {
    let mut d = Doc::blank();
    let ids: Vec<_> = (0..2)
        .map(|_| pages::blank_page(&mut d, 200.0, 200.0, None).unwrap())
        .collect();
    d.set_pages(&ids).unwrap();
    let mut x = lopdf::Dictionary::new();
    for (k, v) in [
        ("Type", name("XObject")),
        ("Subtype", name("Image")),
        ("ColorSpace", name("DeviceGray")),
        ("Width", 30.into()),
        ("Height", 30.into()),
        ("BitsPerComponent", 8.into()),
    ] {
        x.set(k, v);
    }
    let img = d.add_stream(x, (0..900u32).map(|i| ((i * 7919) >> 3) as u8).collect());
    let shared = lopdf::Dictionary::from_iter([(
        "XObject",
        lopdf::Object::Dictionary(lopdf::Dictionary::from_iter([("Im0", lopdf::Object::Reference(img))])),
    )]);
    for i in &ids {
        d.dict_mut(*i).unwrap().set("Resources", shared.clone());
    }
    d.draw(ids[0], "q 50 0 0 50 10 10 cm /Im0 Do Q", false).unwrap();
    let src = d.save().unwrap();
    let pictures = |keep: usize| {
        let mut d = Doc::open(&src, None).unwrap();
        pages::arrange(&mut d, &[keep]).unwrap();
        let b = d.save().unwrap();
        Doc::open(&b, None)
            .unwrap()
            .d
            .objects
            .values()
            .filter(|o| matches!(o, lopdf::Object::Stream(s) if s.dict.has(b"Width")))
            .count()
    };
    assert_eq!((pictures(0), pictures(1)), (1, 0));
}
