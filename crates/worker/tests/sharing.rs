//! Whole jobs for forms, redaction and cleaning, run as the application runs them.
use ff_convert::{markup, ooxml};
use ff_core::{
    protocol::{Input, Produced, Work},
    *,
};
use ff_pdf::{fields, forms, pages, Doc, Pdfium};
use ff_worker::pipeline;
use std::path::Path;

fn input(dir: &Path, name: &str, b: &[u8]) -> Input {
    let path = dir.join(name);
    std::fs::write(&path, b).unwrap();
    Input {
        path,
        name: name.into(),
        password: Secret::default(),
    }
}
fn job(dir: &Path, inputs: Vec<Input>, steps: Vec<Operation>) -> Result<Vec<Produced>> {
    let out = dir.join("out");
    std::fs::create_dir_all(&out).unwrap();
    pipeline::run(&Work { inputs, steps, out }, &|_, _, _| {})
}
fn words(b: &[u8]) -> String {
    let v = Pdfium::get().unwrap().open(b.to_vec(), None).unwrap();
    v.text(0).unwrap().plain()
}
fn codes(p: &Produced) -> Vec<&str> {
    p.facts.warnings.iter().map(|w| w.code.as_str()).collect()
}
fn redact(b: &[u8], what: &str, forbidden: &[&str]) -> Operation {
    let v = Pdfium::get().unwrap().open(b.to_vec(), None).unwrap();
    Operation::Redact {
        marks: v
            .text(0)
            .unwrap()
            .find(what, true, false)
            .into_iter()
            .flat_map(|h| h.0)
            .map(|area| RedactMark { page: 0, area })
            .collect(),
        dpi: 200.0,
        colour: "#000000".into(),
        must_not_contain: forbidden.iter().map(|s| s.to_string()).collect(),
        repeat: vec![],
        whole_pages: String::new(),
        searchable: vec!["eng".into()],
    }
}

#[test]
fn a_searchable_redacted_copy_holds_only_what_can_still_be_read() {
    let t = tempfile::tempdir().unwrap();
    let text = "The garden meeting is on Friday morning\n\nMember number 48213 belongs to Ada Example";
    let (b, _) = markup::to_pdf(text, false, 595.0, 842.0, 56.0).unwrap();
    let step = redact(&b, "48213", &["48213"]);
    let made = job(t.path(), vec![input(t.path(), "a.pdf", &b)], vec![step]).unwrap();
    let got = words(&std::fs::read(&made[0].file).unwrap());
    assert!(got.contains("garden") && got.contains("Example"), "{got}");
    assert!(!got.contains("48213"), "{got}");
    assert!(!codes(&made[0]).contains(&"text-became-pixels"));
    // A second place with the same words was not marked. It can be read in the picture, so there is no copy.
    let text = "Member number 48213 belongs to Ada Example\n\nPlease quote number 48213 when you write";
    let (b, _) = markup::to_pdf(text, false, 595.0, 842.0, 56.0).unwrap();
    let mut step = redact(&b, "48213", &["48213"]);
    if let Operation::Redact { marks, .. } = &mut step {
        marks.truncate(1);
    }
    let r = job(t.path(), vec![input(t.path(), "b.pdf", &b)], vec![step]);
    assert!(matches!(r, Err(FfError::VerificationFailed { .. })), "{r:?}");
}

#[test]
fn cleaning_names_what_stays_inside() {
    let t = tempfile::tempdir().unwrap();
    let mut d = Doc::blank();
    let p = pages::blank_page(&mut d, 300.0, 300.0, None).unwrap();
    d.set_pages(&[p]).unwrap();
    let f = NewField {
        area: Area {
            x: 20.0,
            y: 20.0,
            w: 100.0,
            h: 20.0,
        },
        name: "town".into(),
        ..Default::default()
    };
    fields::add(&mut d, &f).unwrap();
    let b = d.save().unwrap();
    let made = |parts| {
        let r = job(
            t.path(),
            vec![input(t.path(), "a.pdf", &b)],
            vec![Operation::Sanitise { parts }],
        );
        r.unwrap().remove(0)
    };
    let usual = made(None);
    let left = usual.facts.warnings.iter().find(|w| w.code == "still-inside").unwrap();
    assert_eq!(left.detail, "forms");
    assert!(!codes(&made(Some(vec![CleanPart::Forms]))).contains(&"still-inside"));
}

#[test]
fn a_workbook_fills_one_form_per_row_and_problems_are_named() {
    let t = tempfile::tempdir().unwrap();
    let mut d = Doc::blank();
    let p = pages::blank_page(&mut d, 300.0, 300.0, None).unwrap();
    d.set_pages(&[p]).unwrap();
    let field = |y, name: &str, required, rule| NewField {
        area: Area {
            x: 20.0,
            y,
            w: 200.0,
            h: 20.0,
        },
        name: name.into(),
        required,
        rule,
        ..Default::default()
    };
    let list = [
        field(20.0, "full-name", true, None),
        field(60.0, "town", false, None),
        field(
            100.0,
            "score",
            false,
            Some(FieldRule {
                decimals: Some(0),
                most: Some(10.0),
                ..Default::default()
            }),
        ),
    ];
    fields::add_all(&mut d, &list).unwrap();
    let form = input(t.path(), "form.pdf", &d.save().unwrap());
    let table = |rows: &[[&str; 4]]| {
        let cells = rows.iter().enumerate().flat_map(|(r, line)| {
            line.iter().enumerate().map(move |(c, text)| ff_core::TableCell {
                row: r,
                column: c,
                down: 1,
                across: 1,
                text: (*text).to_owned(),
                ..Default::default()
            })
        });
        let people = ff_core::FoundTable {
            name: "People".into(),
            rows: rows.len(),
            columns: 4,
            cells: cells.collect(),
            ..Default::default()
        };
        ooxml::xlsx(&[people], false).unwrap()
    };
    let head = ["Full name", "Lives in", "Score", "Notes"];
    let good = table(&[
        head,
        ["Ana Ñandú", "Porto", "7", "x"],
        ["Bo", "Oslo", "8", ""],
        ["Bo", "Rome", "", ""],
        ["", "Bonn", "9", ""],
    ]);
    let data = input(t.path(), "people.xlsx", &good);
    let map = vec![ColumnUse {
        column: "Lives in".into(),
        field: "town".into(),
    }];
    let p = pipeline::preview_data(&form, &data, &map, Some("Full name"), None).unwrap();
    let to: Vec<_> = p.columns.iter().map(|c| c.field.as_deref()).collect();
    assert_eq!(to, [Some("full-name"), Some("town"), Some("score"), None]);
    assert_eq!(
        (p.rows, p.same_name.as_slice(), p.no_name.as_slice()),
        (4, &[3][..], &[4][..])
    );
    assert_eq!((p.missing.as_slice(), p.refused.len()), (&[4][..], 0));

    let fill = |name_by: &str| Operation::FillFromData {
        input: 1,
        name_by: Some(name_by.into()),
        flatten: false,
        map: map.clone(),
        sheet: None,
    };
    let made = job(t.path(), vec![form.clone(), data.clone()], vec![fill("Full name")]).unwrap();
    let parts: Vec<_> = made.iter().map(|m| m.part.as_str()).collect();
    assert_eq!(parts, ["Ana Ñandú", "Bo", "Bo 003", "004"]);
    assert_eq!(parts, p.names, "the preview tells the names that are used");
    let d = Doc::open(&std::fs::read(&made[2].file).unwrap(), None).unwrap();
    let town = forms::fields(&d).into_iter().find(|f| f.name == "town").unwrap();
    assert_eq!(town.value, "Rome");
    for c in [
        "columns-unused",
        "rows-same-name",
        "rows-without-name",
        "rows-incomplete",
    ] {
        assert!(codes(&made[0]).contains(&c), "{c}");
    }
    let made = job(
        t.path(),
        vec![form.clone(), data],
        vec![fill("{Full name} of {Lives in}")],
    )
    .unwrap();
    assert_eq!(
        (made[0].part.as_str(), made[2].part.as_str()),
        ("Ana Ñandú of Porto", "Bo of Rome")
    );

    // A value that doesn't fit stops everything before the first copy, and says where it is.
    let bad = input(
        t.path(),
        "bad.xlsx",
        &table(&[head, ["A", "B", "3", ""], ["C", "D", "11", ""]]),
    );
    let p = pipeline::preview_data(&form, &bad, &map, None, None).unwrap();
    assert_eq!(p.refused[0].0, 2);
    let e = job(t.path(), vec![form, bad], vec![fill("Full name")]).unwrap_err();
    assert!(
        e.to_string().contains("record 2") && e.to_string().contains("10 or less"),
        "{e}"
    );
}

#[test]
fn a_picture_of_a_page_becomes_a_searchable_document() {
    let dir = tempfile::tempdir().unwrap();
    let (page, _) = markup::to_pdf("Members of the garden", false, 400.0, 300.0, 56.0).unwrap();
    let v = Pdfium::get().unwrap().open(page, None).unwrap();
    let mut png = std::io::Cursor::new(vec![]);
    let shot = v.render(0, 200.0).unwrap();
    shot.write_to(&mut png, image::ImageFormat::Png).unwrap();

    let step = Operation::Ocr {
        languages: vec!["eng".into()],
        mode: OcrMode::Missing,
        profile: Default::default(),
        detect: false,
        pages: vec![],
        reviewed: vec![],
    };
    let picture = input(dir.path(), "picture.png", &png.into_inner());
    let made = job(dir.path(), vec![picture], vec![step]).unwrap();
    assert_eq!(made[0].ext, "pdf");
    let found = words(&std::fs::read(&made[0].file).unwrap());
    assert!(found.contains("Members of the garden"), "{found}");
}
