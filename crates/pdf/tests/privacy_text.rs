//! Synthetic checks for text that is invisible, tiny, white, clipped, covered or a legitimate OCR layer.
use ff_core::{Area, CheckArea, CleanPart};
use ff_pdf::{
    check, clean,
    doc::{name, Doc},
    draw, facts,
    layer::{Layer, Run},
    pages, Pdfium,
};
use lopdf::{Dictionary, Object};

fn dict<const N: usize>(pairs: [(&str, Object); N]) -> Dictionary {
    Dictionary::from_iter(pairs)
}

fn font() -> Object {
    Object::Dictionary(dict([
        ("Type", name("Font")),
        ("Subtype", name("Type1")),
        ("BaseFont", name("Helvetica")),
        ("Encoding", name("WinAnsiEncoding")),
    ]))
}

fn with_content(content: &str, states: Dictionary) -> Vec<u8> {
    let mut d = Doc::blank();
    let id = pages::blank_page(&mut d, 400.0, 600.0, None).unwrap();
    d.set_pages(&[id]).unwrap();
    let mut res = dict([("Font", Object::Dictionary(dict([("F0", font())])))]);
    if !states.is_empty() {
        res.set("ExtGState", Object::Dictionary(states));
    }
    let stream = d.add_stream(Dictionary::new(), content.as_bytes().to_vec());
    let page = d.dict_mut(id).unwrap();
    page.set("Contents", stream);
    page.set("Resources", Object::Dictionary(res));
    d.save().unwrap()
}

fn suspicious_document() -> Vec<u8> {
    let content = "\
BT 0 0 0 rg /F0 14 Tf 1 0 0 1 60 520 Tm (VISIBLE-OK) Tj ET
BT 1 1 1 rg /F0 14 Tf 1 0 0 1 60 480 Tm (WHITE-SECRET) Tj ET
BT 0 0 0 rg /F0 0.1 Tf 1 0 0 1 60 440 Tm (TINY-SECRET) Tj ET
q 3 Tr BT 0 0 0 rg /F0 14 Tf 1 0 0 1 60 400 Tm (INVISIBLE-SECRET) Tj ET Q
q 0 0 10 10 re W n BT 0 Tr 0 0 0 rg /F0 14 Tf 1 0 0 1 60 360 Tm (CLIPPED-SECRET) Tj ET Q
/GS0 gs BT 0 Tr 0 0 0 rg /F0 14 Tf 1 0 0 1 60 320 Tm (ALPHA-SECRET) Tj ET /GS1 gs
0 0 0 rg 40 260 200 30 re f
BT 1 1 1 rg /F0 14 Tf 1 0 0 1 60 267 Tm (VISIBLE-WHITE) Tj ET
BT 0 0 0 rg /F0 14 Tf 1 0 0 1 60 230 Tm (COVERED-SECRET) Tj ET
0 g 55 222 150 24 re f
0 0 0 rg 40 160 200 30 re f
BT 0 Tr 0 0 0 rg /F0 14 Tf 1 0 0 1 60 167 Tm (SAME-COLOUR-SECRET) Tj ET
";
    let states = dict([
        ("GS0", Object::Dictionary(dict([("ca", 0.into()), ("CA", 0.into())]))),
        ("GS1", Object::Dictionary(dict([("ca", 1.into()), ("CA", 1.into())]))),
    ]);
    with_content(content, states)
}

fn text(b: &[u8]) -> String {
    Pdfium::get()
        .unwrap()
        .open(b.to_vec(), None)
        .unwrap()
        .text(0)
        .unwrap()
        .plain()
}

#[test]
fn white_tiny_clipped_and_invisible_text_are_found_and_checked() {
    let src = suspicious_document();
    let found = clean::find(&src, None).unwrap();
    let hidden = found
        .iter()
        .find(|i| i.part == CleanPart::HiddenText)
        .expect("hidden text found");
    assert!(hidden.count >= 6, "{hidden:?}");
    for label in [
        "white text",
        "tiny text",
        "clipped text",
        "invisible text",
        "transparent text",
    ] {
        assert!(hidden.examples.iter().any(|e| e == label), "{label}: {hidden:?}");
    }
    assert!(found.iter().any(|i| i.part == CleanPart::Covered), "{found:?}");

    let report = check::check(&src, None).unwrap();
    let finding = report
        .findings
        .iter()
        .find(|f| f.code == "hidden-text")
        .expect("hidden text finding");
    assert_eq!(finding.area, CheckArea::Privacy);
    assert!(finding.pages.contains(&0));
    assert!(!report.findings.iter().any(|f| f.code == "nothing-hidden"));
    let doc = Doc::open(&src, None).unwrap();
    assert!(facts::issues(&doc)
        .iter()
        .any(|(kind, detail, page)| *kind == "Hidden text" && detail.contains("white text") && *page == Some(0)));
}

#[test]
fn cleaning_removes_hidden_text_without_touching_visible_words() {
    let src = suspicious_document();
    let mut d = Doc::open(&src, None).unwrap();
    clean::clean(&mut d, &[CleanPart::HiddenText]).unwrap();
    let b = d.save().unwrap();
    let left = clean::find(&b, None).unwrap();
    assert!(!left.iter().any(|i| i.part == CleanPart::HiddenText), "{left:?}");
    let seen = text(&b);
    for secret in [
        "WHITE-SECRET",
        "TINY-SECRET",
        "INVISIBLE-SECRET",
        "CLIPPED-SECRET",
        "ALPHA-SECRET",
        "SAME-COLOUR-SECRET",
    ] {
        assert!(!seen.contains(secret), "{secret} survived in {seen}");
    }
    assert!(seen.contains("VISIBLE-OK") && seen.contains("VISIBLE-WHITE"), "{seen}");
    assert!(
        seen.contains("COVERED-SECRET"),
        "covered text still needs redaction: {seen}"
    );
}

#[test]
fn cleaning_does_not_claim_nothing_hidden_when_other_parts_remain() {
    let src = suspicious_document();
    let mut d = Doc::open(&src, None).unwrap();
    clean::clean(&mut d, &clean::USUAL).unwrap();
    let warning = d.warnings.iter().find(|w| w.code == "sanitised").expect("warning");
    assert_ne!(warning.detail, "nothing hidden was found");
    assert!(warning.detail.contains("chosen parts"));
}

#[test]
fn an_ocr_layer_over_a_picture_is_recognised_not_treated_as_hidden_information() {
    let mut d = Doc::blank();
    let id = pages::blank_page(&mut d, 400.0, 600.0, None).unwrap();
    d.set_pages(&[id]).unwrap();
    let mut png = std::io::Cursor::new(vec![]);
    image::RgbaImage::from_pixel(100, 100, image::Rgba([240, 240, 240, 255]))
        .write_to(&mut png, image::ImageFormat::Png)
        .unwrap();
    draw::add_image(
        &mut d,
        0,
        &Area {
            x: 0.0,
            y: 0.0,
            w: 400.0,
            h: 600.0,
        },
        png.get_ref(),
        1.0,
    )
    .unwrap();
    let mut layer = Layer::default();
    let runs = [Run {
        text: "OCR-WORD".into(),
        area: Area {
            x: 60.0,
            y: 300.0,
            w: 100.0,
            h: 14.0,
        },
        rtl: false,
        turn: 0,
        space: false,
    }];
    assert!(layer.add(&mut d, id, &runs).unwrap().iter().all(|ok| *ok));
    layer.finish(&mut d).unwrap();
    let b = d.save().unwrap();

    let found = clean::find(&b, None).unwrap();
    let hidden = found
        .iter()
        .find(|i| i.part == CleanPart::HiddenText)
        .expect("recognition layer");
    assert!(
        hidden.examples.iter().any(|e| e == "recognised text over a picture"),
        "{hidden:?}"
    );
    let report = check::check(&b, None).unwrap();
    assert!(
        !report.findings.iter().any(|f| f.code == "hidden-text"),
        "{:?}",
        report.findings
    );
    assert!(
        report.findings.iter().any(|f| f.code == "nothing-hidden"),
        "{:?}",
        report.findings
    );
    let doc = Doc::open(&b, None).unwrap();
    assert!(!facts::issues(&doc).iter().any(|(kind, _, _)| *kind == "Hidden text"));
}

#[test]
fn an_ocr_font_with_no_picture_is_not_called_hidden_information() {
    let mut d = Doc::blank();
    let id = pages::blank_page(&mut d, 400.0, 600.0, None).unwrap();
    d.set_pages(&[id]).unwrap();
    let mut layer = Layer::default();
    let runs = [Run {
        text: "RECOGNISED-WORDS".into(),
        area: Area {
            x: 60.0,
            y: 80.0,
            w: 150.0,
            h: 14.0,
        },
        rtl: false,
        turn: 0,
        space: false,
    }];
    assert!(layer.add(&mut d, id, &runs).unwrap().iter().all(|ok| *ok));
    layer.finish(&mut d).unwrap();
    let b = d.save().unwrap();
    let report = check::check(&b, None).unwrap();
    assert!(
        !report.findings.iter().any(|f| f.code == "hidden-text"),
        "{:?}",
        report.findings
    );
    let doc = Doc::open(&b, None).unwrap();
    assert!(!facts::issues(&doc).iter().any(|(kind, _, _)| *kind == "Hidden text"));
}

#[test]
fn white_text_over_light_picture_is_detected_while_white_text_over_dark_picture_is_kept() {
    let make_pdf = |rgba: [u8; 4], word: &str| -> Vec<u8> {
        let mut d = Doc::blank();
        let id = pages::blank_page(&mut d, 400.0, 600.0, None).unwrap();
        d.set_pages(&[id]).unwrap();
        let mut png = std::io::Cursor::new(vec![]);
        image::RgbaImage::from_pixel(220, 60, image::Rgba(rgba))
            .write_to(&mut png, image::ImageFormat::Png)
            .unwrap();
        draw::add_image(
            &mut d,
            0,
            &Area {
                x: 40.0,
                y: 290.0,
                w: 220.0,
                h: 60.0,
            },
            png.get_ref(),
            1.0,
        )
        .unwrap();
        let mut existing = d.page_content(id).unwrap();
        let text_ops = format!("\nBT 1 1 1 rg /F0 14 Tf 1 0 0 1 60 275 Tm ({word}) Tj ET\n");
        existing.extend_from_slice(text_ops.as_bytes());
        d.set_page_content(id, existing).unwrap();
        let mut res = d.resources(id);
        let mut fonts = d.sub(&res, "Font").cloned().unwrap_or_default();
        fonts.set("F0", font());
        res.set("Font", Object::Dictionary(fonts));
        d.dict_mut(id).unwrap().set("Resources", Object::Dictionary(res));
        d.save().unwrap()
    };

    let light_pdf = make_pdf([252, 252, 252, 255], "WHITE-ON-LIGHT");
    let found_light = clean::find(&light_pdf, None).unwrap();
    let hidden_light = found_light
        .iter()
        .find(|i| i.part == CleanPart::HiddenText)
        .expect("white text over light picture should be flagged");
    assert!(
        hidden_light.examples.iter().any(|e| e == "white text"),
        "{hidden_light:?}"
    );

    let dark_pdf = make_pdf([20, 20, 20, 255], "WHITE-ON-DARK");
    let found_dark = clean::find(&dark_pdf, None).unwrap();
    assert!(
        !found_dark.iter().any(|i| i.part == CleanPart::HiddenText),
        "white text over dark picture should not be flagged as hidden: {found_dark:?}"
    );
}

#[test]
fn faint_print_and_words_under_a_thick_stroke_are_reported_without_erasing_visible_ink() {
    for content in [
        ".93 g BT /F0 18 Tf 50 300 Td (MARKER) Tj ET",
        ".23 g 40 280 150 50 re f .25 g BT /F0 18 Tf 50 300 Td (MARKER) Tj ET",
        "BT /F0 18 Tf 50 300 Td (MARKER) Tj ET 0 G 32 w 40 305 m 170 305 l S",
    ] {
        let bytes = with_content(content, Dictionary::new());
        let found = clean::find(&bytes, None).unwrap();
        assert!(
            found.iter().any(|i| i.part == CleanPart::Covered),
            "{content}: {found:?}"
        );
        let mut d = Doc::open(&bytes, None).unwrap();
        clean::clean(&mut d, &[CleanPart::HiddenText]).unwrap();
        let after = d.save().unwrap();
        assert!(text(&after).contains("MARKER"));
        assert!(clean::find(&after, None)
            .unwrap()
            .iter()
            .any(|i| i.part == CleanPart::Covered));
    }
}

#[test]
fn visible_white_titles_survive_cleaning_without_a_hidden_text_alarm() {
    for content in [
        "0 G 32 w 40 305 m 170 305 l S 1 g BT /F0 18 Tf 50 300 Td (TITLE) Tj ET",
        "1 g 0 G BT 2 Tr /F0 18 Tf 50 300 Td (TITLE) Tj ET",
    ] {
        let bytes = with_content(content, Dictionary::new());
        let found = clean::find(&bytes, None).unwrap();
        assert!(
            !found
                .iter()
                .any(|i| matches!(i.part, CleanPart::HiddenText | CleanPart::Covered)),
            "{content}: {found:?}"
        );
        let mut d = Doc::open(&bytes, None).unwrap();
        clean::clean(&mut d, &[CleanPart::HiddenText]).unwrap();
        assert!(d
            .warnings
            .iter()
            .any(|w| w.code == "sanitised" && w.detail.contains("nothing in the chosen parts")));
        let after = d.save().unwrap();
        assert!(text(&after).contains("TITLE"));
        let render = |b| Pdfium::get().unwrap().open(b, None).unwrap().render(0, 144.).unwrap();
        assert!(render(bytes) == render(after));
    }
}

#[test]
fn an_extgstate_local_to_a_form_is_checked_and_the_removed_text_is_named() {
    let mut d = Doc::open(&with_content("/Fx Do", Dictionary::new()), None).unwrap();
    let page = d.page(0).unwrap();
    let resources = dict([
        ("Font", Object::Dictionary(dict([("F0", font())]))),
        (
            "ExtGState",
            Object::Dictionary(dict([("Transparent", Object::Dictionary(dict([("ca", 0.into())])))])),
        ),
    ]);
    let form = d.add_stream(
        dict([
            ("Type", name("XObject")),
            ("Subtype", name("Form")),
            ("BBox", Object::Array(vec![0.into(), 0.into(), 400.into(), 600.into()])),
            ("Resources", Object::Dictionary(resources)),
        ]),
        b"/Transparent gs BT /F0 18 Tf 50 300 Td (MARKER) Tj ET".to_vec(),
    );
    let mut res = d.resources(page);
    res.set("XObject", Object::Dictionary(dict([("Fx", form.into())])));
    d.dict_mut(page).unwrap().set("Resources", res);
    let bytes = d.save().unwrap();
    assert!(text(&bytes).contains("MARKER"));
    assert!(clean::find(&bytes, None)
        .unwrap()
        .iter()
        .any(|i| i.part == CleanPart::HiddenText));
    clean::clean(&mut d, &[CleanPart::HiddenText]).unwrap();
    assert!(d
        .warnings
        .iter()
        .any(|w| w.code == "sanitised" && w.detail.contains("hidden text")));
    assert!(!text(&d.save().unwrap()).contains("MARKER"));
}

#[test]
fn a_gradient_can_cover_text_or_support_a_visible_white_title() {
    for (content, covered) in [
        ("BT /F0 18 Tf 50 300 Td (MARKER) Tj ET /Sh sh", true),
        ("/Sh sh 1 g BT /F0 18 Tf 50 300 Td (MARKER) Tj ET", false),
    ] {
        let mut d = Doc::open(&with_content(content, Dictionary::new()), None).unwrap();
        let page = d.page(0).unwrap();
        let function = dict([
            ("FunctionType", 2.into()),
            ("Domain", Object::Array(vec![0.into(), 1.into()])),
            ("C0", Object::Array(vec![0.into(), 0.into(), 0.into()])),
            ("C1", Object::Array(vec![0.into(), 0.into(), 1.into()])),
            ("N", 1.into()),
        ]);
        let shading = dict([
            ("ShadingType", 2.into()),
            ("ColorSpace", name("DeviceRGB")),
            ("Coords", Object::Array(vec![0.into(), 0.into(), 400.into(), 0.into()])),
            ("Function", Object::Dictionary(function)),
            ("Extend", Object::Array(vec![true.into(), true.into()])),
        ]);
        let mut res = d.resources(page);
        res.set(
            "Shading",
            Object::Dictionary(dict([("Sh", Object::Dictionary(shading))])),
        );
        d.dict_mut(page).unwrap().set("Resources", res);
        let before = d.save().unwrap();
        let found = clean::find(&before, None).unwrap();
        assert_eq!(found.iter().any(|i| i.part == CleanPart::Covered), covered);
        assert!(!found.iter().any(|i| i.part == CleanPart::HiddenText));
        clean::clean(&mut d, &[CleanPart::HiddenText]).unwrap();
        let after = d.save().unwrap();
        let render = |b| Pdfium::get().unwrap().open(b, None).unwrap().render(0, 144.).unwrap();
        assert!(render(before) == render(after));
    }
}
