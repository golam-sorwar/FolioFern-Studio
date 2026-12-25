//! Defects found in review. Each test failed before its fix.
use ff_core::*;
use ff_pdf::{
    annot, archive, compress,
    doc::{name, rect, text},
    draw, edit, fields, forms, images, impose, outline, pages, redact, render, salvage, split, Doc, Pdfium,
};
use lopdf::{Dictionary, Object, ObjectId, Stream};

fn area(x: f32, y: f32, w: f32, h: f32) -> Area {
    Area { x, y, w, h }
}
fn dict<const N: usize>(e: [(&str, Object); N]) -> Dictionary {
    Dictionary::from_iter(e)
}
fn blank(n: usize) -> Doc {
    let mut d = Doc::blank();
    let ids: Vec<ObjectId> = (0..n)
        .map(|_| pages::blank_page(&mut d, 300.0, 400.0, None).unwrap())
        .collect();
    d.set_pages(&ids).unwrap();
    d
}
fn view(b: &[u8]) -> render::View {
    Pdfium::get().unwrap().open(b.to_vec(), None).unwrap()
}
/// Share of dark pixels in a page area.
fn ink(b: &[u8], page: usize, a: Area) -> f64 {
    let i = view(b).render(page, 72.0).unwrap();
    let c = image::imageops::crop_imm(&i, a.x as u32, a.y as u32, a.w as u32, a.h as u32).to_image();
    pages::coverage(&c)
}
fn attach(d: &mut Doc, a: Dictionary) -> ObjectId {
    let id = d.d.add_object(a);
    let p = d.page(0).unwrap();
    annot::attach(d, p, id).unwrap();
    id
}
fn set_form(d: &mut Doc, fields: &[ObjectId], more: Dictionary) {
    let mut f = more;
    f.set("Fields", Object::Array(fields.iter().map(|i| (*i).into()).collect()));
    let root = d.root_id().unwrap();
    d.dict_mut(root).unwrap().set("AcroForm", f);
}
fn field(name_: &str, value: &str, y: f64) -> Dictionary {
    dict([
        ("Type", name("Annot")),
        ("Subtype", name("Widget")),
        ("FT", name("Tx")),
        ("T", text(name_)),
        ("V", text(value)),
        ("F", 4.into()),
        ("Rect", rect([40.0, y, 200.0, y + 24.0])),
        ("DA", Object::string_literal("/Helv 14 Tf 0 g")),
    ])
}

#[test]
fn field_values_are_drawn_and_survive_redaction() {
    let mut d = blank(1);
    forms::add_field(
        &mut d,
        0,
        &area(40.0, 100.0, 200.0, 30.0),
        FieldKind::Text,
        "n",
        &[],
        false,
        "",
    )
    .unwrap();
    let value = FieldValue {
        name: "n".into(),
        value: "Margaret Example".into(),
    };
    forms::fill(&mut d, &[value]).unwrap();
    let b = d.save().unwrap();
    let inside = area(44.0, 104.0, 150.0, 22.0);
    assert!(ink(&b, 0, inside) > 0.03, "the viewer shows the value");
    let marks = [RedactMark {
        page: 0,
        area: area(10.0, 300.0, 50.0, 20.0),
    }];
    let (r, _) = redact::redact(&b, &marks, 150.0, "#000000", &[]).unwrap();
    assert!(ink(&r, 0, inside) > 0.03, "an unrelated redaction keeps it");
}

#[test]
fn values_without_appearances_are_drawn_before_the_flag_goes() {
    let mut d = blank(1);
    let a = attach(&mut d, field("a", "", 300.0));
    let b = attach(&mut d, field("b", "Kept", 200.0));
    set_form(&mut d, &[a, b], dict([("NeedAppearances", true.into())]));
    let v = FieldValue {
        name: "a".into(),
        value: "New".into(),
    };
    forms::fill(&mut d, &[v]).unwrap();
    assert!(d.dict(b).unwrap().has(b"AP"));
    let out = d.save().unwrap();
    assert!(ink(&out, 0, area(40.0, 176.0, 100.0, 24.0)) > 0.02);
}

#[test]
fn filled_text_follows_colour_alignment_and_background() {
    let mut d = blank(1);
    let mut f = field("a", "", 300.0);
    f.set("DA", Object::string_literal("/Helv 14 Tf 1 0 0 rg"));
    f.set("Q", 2);
    f.set(
        "MK",
        dict([("BG", Object::Array(vec![0.8.into(), 0.9.into(), 1.into()]))]),
    );
    let a = attach(&mut d, f);
    set_form(&mut d, &[a], Dictionary::new());
    let v = FieldValue {
        name: "a".into(),
        value: "Hi".into(),
    };
    forms::fill(&mut d, &[v]).unwrap();
    let i = view(&d.save().unwrap()).render(0, 72.0).unwrap();
    let red =
        |x0: u32, x1: u32| (x0..x1).any(|x| (76..100).any(|y| i.get_pixel(x, y)[0] > 200 && i.get_pixel(x, y)[1] < 90));
    assert!(red(170, 200) && !red(40, 150), "red text sits on the right");
    assert!(i.get_pixel(60, 88)[0] < 215, "the background is kept");
}

#[test]
fn a_radio_button_may_be_called_no() {
    let mut d = blank(1);
    let mut kids = vec![];
    for (n, x) in [("Yes", 40.0), ("No", 80.0)] {
        let look = d.add_stream(
            dict([("Subtype", name("Form")), ("BBox", rect([0.0, 0.0, 10.0, 10.0]))]),
            b"0 0 10 10 re f".to_vec(),
        );
        kids.push(attach(
            &mut d,
            dict([
                ("Subtype", name("Widget")),
                ("Rect", rect([x, 300.0, x + 10.0, 310.0])),
                ("AS", name("Off")),
                ("AP", dict([("N", dict([(n, look.into())]).into())]).into()),
            ]),
        ));
    }
    let group = d.d.add_object(dict([
        ("FT", name("Btn")),
        ("Ff", (1i64 << 15).into()),
        ("T", text("r")),
        ("Kids", Object::Array(kids.iter().map(|i| (*i).into()).collect())),
    ]));
    set_form(&mut d, &[group], Dictionary::new());
    let v = FieldValue {
        name: "r".into(),
        value: "No".into(),
    };
    forms::fill(&mut d, &[v]).unwrap();
    let on = |i: ObjectId| d.dict(i).unwrap().get(b"AS").unwrap().as_name().unwrap().to_vec();
    assert_eq!((on(kids[0]), on(kids[1])), (b"Off".to_vec(), b"No".to_vec()));
}

#[test]
fn sanitising_reaches_nested_actions_and_hidden_fields() {
    let js = |s: &str| dict([("S", name("JavaScript")), ("JS", Object::string_literal(s))]);
    let mut d = blank(1);
    let mut hidden = field("h", "HIDDENVALUE", 300.0);
    hidden.set("F", 2);
    let shown = attach(&mut d, field("s", "SHOWNVALUE", 200.0));
    let h = attach(&mut d, hidden);
    set_form(&mut d, &[h, shown], Dictionary::new());
    let link = |a: Dictionary| {
        dict([
            ("Subtype", name("Link")),
            ("Rect", rect([10.0, 10.0, 50.0, 30.0])),
            ("A", a.into()),
        ])
    };
    let mut chain = dict([
        ("S", name("URI")),
        ("URI", Object::string_literal("https://example.com/")),
    ]);
    chain.set("Next", Object::Array(vec![js("NEXTJS").into()]));
    attach(&mut d, link(chain));
    // An annotation written directly in the page's list.
    let p = d.page(0).unwrap();
    let mut list = d.dict(p).unwrap().get(b"Annots").unwrap().as_array().unwrap().clone();
    list.push(link(js("DIRECTJS")).into());
    d.dict_mut(p).unwrap().set("Annots", Object::Array(list));
    redact::sanitise(&mut d).unwrap();
    let b = d.save().unwrap();
    let d = Doc::open(&b, None).unwrap();
    let has = |t: &str| redact::contains(&d, &b, &[t.to_owned()]);
    for t in ["HIDDENVALUE", "NEXTJS", "DIRECTJS", "JavaScript"] {
        assert!(!has(t), "{t} is gone");
    }
    assert!(has("SHOWNVALUE") && has("https://example.com/"));
}

#[test]
fn archiving_never_reveals_hidden_marks() {
    let mut d = blank(1);
    draw::add_text(
        &mut d,
        0,
        &area(20.0, 20.0, 200.0, 30.0),
        "Report",
        14.0,
        "#000000",
        false,
    )
    .unwrap();
    let look = d.add_stream(
        dict([("Subtype", name("Form")), ("BBox", rect([0.0, 0.0, 50.0, 50.0]))]),
        b"1 0 0 rg 0 0 50 50 re f".to_vec(),
    );
    attach(
        &mut d,
        dict([
            ("Subtype", name("Square")),
            ("Rect", rect([100.0, 100.0, 150.0, 150.0])),
            ("F", 2.into()),
            ("AP", dict([("N", look.into())]).into()),
        ]),
    );
    archive::convert(&mut d, true).unwrap();
    assert!(d
        .warnings
        .iter()
        .any(|w| w.code == "archive-removed" && w.detail.contains("hidden")));
    assert_eq!(ink(&d.save().unwrap(), 0, area(100.0, 250.0, 50.0, 50.0)), 0.0);
}

#[test]
fn fonts_inside_resource_lists_are_checked_before_archiving() {
    let mut d = blank(1);
    let p = d.page(0).unwrap();
    let font = dict([
        ("Type", name("Font")),
        ("Subtype", name("Type1")),
        ("BaseFont", name("Helvetica")),
    ]);
    d.dict_mut(p)
        .unwrap()
        .set("Resources", dict([("Font", dict([("F1", font.into())]).into())]));
    d.set_page_content(p, b"BT /F1 20 Tf 40 300 Td (Hello) Tj ET".to_vec())
        .unwrap();
    let copy = d.save().unwrap();
    assert!(matches!(
        archive::convert(&mut Doc::open(&copy, None).unwrap(), false),
        Err(FfError::UnsupportedFont { .. })
    ));
    let mut d = Doc::open(&copy, None).unwrap();
    archive::convert(&mut d, true).unwrap();
    assert!(archive::missing_fonts(&d).is_empty());
    assert!(ink(&d.save().unwrap(), 0, area(40.0, 80.0, 60.0, 24.0)) > 0.02);
}

/// A half black, half light one-channel JPEG in the given colour space.
fn scan(space: Object, extra: Option<(&str, Object)>) -> Doc {
    let img = image::GrayImage::from_fn(800, 800, |x, y| {
        image::Luma([if x < 400 { 250 } else { 20 + (y % 7) as u8 }])
    });
    let mut c = std::io::Cursor::new(vec![]);
    img.write_with_encoder(image::codecs::jpeg::JpegEncoder::new_with_quality(&mut c, 95))
        .unwrap();
    let mut d = blank(1);
    let mut i = dict([
        ("Type", name("XObject")),
        ("Subtype", name("Image")),
        ("Width", 800.into()),
        ("Height", 800.into()),
        ("BitsPerComponent", 8.into()),
        ("Filter", name("DCTDecode")),
        ("ColorSpace", space),
    ]);
    if let Some((k, v)) = extra {
        i.set(k, v);
    }
    let x = d.d.add_object(Stream::new(i, c.into_inner()).with_compression(false));
    let p = d.page(0).unwrap();
    d.dict_mut(p)
        .unwrap()
        .set("Resources", dict([("XObject", dict([("Im0", x.into())]).into())]));
    d.set_page_content(p, b"q 200 0 0 200 50 100 cm /Im0 Do Q".to_vec())
        .unwrap();
    d
}

#[test]
fn compressing_never_reinterprets_inks_or_colour_keys() {
    let function = dict([
        ("FunctionType", 2.into()),
        ("Domain", Object::Array(vec![0.into(), 1.into()])),
        ("C0", Object::Array(vec![1.into()])),
        ("C1", Object::Array(vec![0.into()])),
        ("N", 1.into()),
    ]);
    let ink_space = Object::Array(vec![
        name("Separation"),
        name("Black"),
        name("DeviceGray"),
        function.into(),
    ]);
    let key = Object::Array(vec![245.into(), 255.into()]);
    for mut d in [scan(ink_space, None), scan(name("DeviceGray"), Some(("Mask", key)))] {
        let src = d.save().unwrap();
        let (out, _) = compress::compress(&src, Preset::Smallest, None, None, None, &|| false).unwrap();
        for x in [60.0, 170.0] {
            let a = area(x, 110.0, 60.0, 180.0);
            assert!((ink(&src, 0, a) - ink(&out, 0, a)).abs() < 0.1, "at {x}");
        }
    }
}

#[test]
fn resizing_keeps_cropped_content_out_of_sight() {
    let mut d = blank(1);
    draw::add_text(
        &mut d,
        0,
        &area(20.0, 60.0, 250.0, 40.0),
        "CONFIDENTIAL",
        30.0,
        "#000000",
        true,
    )
    .unwrap();
    pages::crop(&mut d, &[0], 0.0, 100.0, 0.0, 0.0).unwrap();
    pages::resize(&mut d, &[0], 300.0, 400.0, PageFit::Fit).unwrap();
    assert_eq!(ink(&d.save().unwrap(), 0, area(0.0, 0.0, 300.0, 400.0)), 0.0);
}

#[test]
fn a_deleted_picture_leaves_the_file() {
    let mut d = blank(1);
    let mut c = std::io::Cursor::new(vec![]);
    image::RgbImage::from_pixel(80, 80, image::Rgb([200, 10, 10]))
        .write_to(&mut c, image::ImageFormat::Png)
        .unwrap();
    draw::add_image(&mut d, 0, &area(20.0, 20.0, 80.0, 80.0), c.get_ref(), 1.0).unwrap();
    let mut d = Doc::open(&d.save().unwrap(), None).unwrap();
    edit::delete_image(&mut d, 0, 0).unwrap();
    let hidden = d.warnings.iter().any(|w| w.code == "picture-remains");
    let left = images::extract(&Doc::open(&d.save().unwrap(), None).unwrap())
        .unwrap()
        .0;
    assert!(left.is_empty() || hidden, "{} left without a word", left.len());
}

#[test]
fn odd_numbers_and_empty_ranges_are_handled() {
    let mut d = blank(1);
    let r = split::split(
        &mut d,
        &SplitBy::Ranges {
            ranges: vec!["even".into()],
        },
    );
    assert!(matches!(r, Err(FfError::InvalidRequest { .. })));
    let root = d.root_id().unwrap();
    let labels = |st: i64, s: &str| {
        dict([(
            "Nums",
            Object::Array(vec![0.into(), dict([("S", name(s)), ("St", st.into())]).into()]),
        )])
    };
    for (st, s) in [(0, "a"), (4_000_000_000, "R"), (-3, "A")] {
        d.dict_mut(root).unwrap().set("PageLabels", labels(st, s));
        let l = outline::labels(&d, 1);
        assert!(l.iter().flatten().all(|l| l.len() < 200));
    }
}

/// The newest packing for streams, which the page renderer does not know.
#[test]
fn brotli_streams_are_unpacked_on_opening() {
    use lopdf::{Dictionary, Object, Stream};
    let name = |n: &str| Object::Name(n.as_bytes().to_vec());
    let mut d = Doc::blank();
    let p = ff_pdf::pages::blank_page(&mut d, 300.0, 150.0, None).unwrap();
    d.set_pages(&[p]).unwrap();
    let font = Dictionary::from_iter([
        ("Type", name("Font")),
        ("Subtype", name("Type1")),
        ("BaseFont", name("Helvetica")),
    ]);
    let packed = vec![
        139, 20, 128, 66, 84, 32, 47, 70, 49, 32, 52, 48, 32, 84, 102, 32, 51, 48, 32, 54, 48, 32, 84, 100, 32, 40, 78,
        101, 119, 108, 121, 32, 112, 97, 99, 107, 101, 100, 41, 32, 84, 106, 32, 69, 84, 3,
    ];
    let c = d.d.add_object(Stream::new(
        Dictionary::from_iter([("Filter", name("BrotliDecode"))]),
        packed,
    ));
    let page = d.d.get_object_mut(p).unwrap().as_dict_mut().unwrap();
    page.set("Contents", c);
    let fonts = Dictionary::from_iter([("F1", Object::Dictionary(font))]);
    page.set(
        "Resources",
        Dictionary::from_iter([("Font", Object::Dictionary(fonts))]),
    );
    let mut raw = vec![];
    d.d.save_to(&mut raw).unwrap();
    assert!(String::from_utf8_lossy(&raw).contains("BrotliDecode"));
    let mut d = Doc::open(&raw, None).unwrap();
    assert!(d.repacked);
    let plain = d.save().unwrap();
    assert!(!String::from_utf8_lossy(&plain).contains("BrotliDecode"));
    let page = Pdfium::get()
        .unwrap()
        .open(plain, None)
        .unwrap()
        .render(0, 72.0)
        .unwrap();
    assert!(page.pixels().any(|p| p.0[0] < 100), "the text shows");
}

#[test]
fn compression_respects_decode_arrays_and_target_controls() {
    // Inversion is applied to samples once, identity is a no-op. Both must be eligible.
    for values in [[1, 0], [0, 1]] {
        let decode = Object::Array(values.into_iter().map(Object::from).collect());
        let mut d = scan(name("DeviceGray"), Some(("Decode", decode)));
        let src = d.save().unwrap();
        // With a limit these values are the lowest accepted, so it is left out here to have them used as given.
        let (out, _) = compress::compress(&src, Preset::Screen, None, Some(72.0), Some(45), &|| false).unwrap();
        let doc = Doc::open(&out, None).unwrap();
        let image = doc
            .d
            .objects
            .values()
            .find_map(|v| v.as_stream().ok().filter(|s| s.dict.has(b"Width")))
            .unwrap();
        assert!(image.dict.get(b"Width").unwrap().as_i64().unwrap() <= 200);
        assert!(!image.dict.has(b"Decode"));
        for x in [60.0, 170.0] {
            let a = area(x, 110.0, 60.0, 180.0);
            assert!((ink(&src, 0, a) - ink(&out, 0, a)).abs() < 0.1);
        }
    }
}

#[test]
fn compression_scales_packed_gray_and_rejects_malformed_samples() {
    let d = Doc::blank();
    let mut image = Stream::new(
        dict([
            ("Width", 3.into()),
            ("Height", 1.into()),
            ("BitsPerComponent", 2.into()),
            ("ColorSpace", name("DeviceGray")),
            ("Decode", Object::Array(vec![1.into(), 0.into()])),
        ]),
        vec![0b00_01_11_00],
    );
    let gray = images::pixels(&d, &image).unwrap().unwrap().to_luma8();
    assert_eq!(gray.as_raw(), &[255, 170, 0]);
    image.dict.set("BitsPerComponent", 3);
    image.dict.set("Width", 4);
    image.content = vec![0xff; 2];
    assert!(images::pixels(&d, &image).unwrap().is_none());
    image.dict.set("BitsPerComponent", 2);
    image.dict.set("Decode", Object::Array(vec![1.into()]));
    assert!(images::pixels(&d, &image).unwrap().is_none());
}

fn image_sheet(space: &str, bits: i64, filter: Option<&str>, width: u32, height: u32, data: Vec<u8>) -> Vec<u8> {
    let mut d = blank(1);
    let mut image = dict([
        ("Type", name("XObject")),
        ("Subtype", name("Image")),
        ("ColorSpace", name(space)),
        ("Width", width.into()),
        ("Height", height.into()),
        ("BitsPerComponent", bits.into()),
    ]);
    if let Some(f) = filter {
        image.set("Filter", name(f));
    }
    let id = d.d.add_object(Stream::new(image, data).with_compression(false));
    let page = d.page(0).unwrap();
    let key = d.add_resource(page, "XObject", "S", id.into()).unwrap();
    d.set_page_content(page, format!("q 128 0 0 128 0 0 cm /{key} Do Q").into_bytes())
        .unwrap();
    d.save().unwrap()
}

#[test]
fn compression_opaque_jpx_and_device_cmyk_reopen_in_pdfium() {
    // Synthetic lossless JP2, RGB(x*2, y*2, x*y % 251), 128 x 128.
    let jpx = include_bytes!("made/gradient.jp2");
    let cmyk: Vec<u8> = (0..128)
        .flat_map(|y| (0..128).flat_map(move |x| [(x * 2) as u8, (y * 2) as u8, 0, 20]))
        .collect();
    for src in [
        image_sheet("DeviceRGB", 8, Some("JPXDecode"), 128, 128, jpx.to_vec()),
        image_sheet("DeviceCMYK", 8, None, 128, 128, cmyk),
    ] {
        let (out, w) = compress::compress(&src, Preset::Screen, None, None, None, &|| false).unwrap();
        assert!(out.len() < src.len());
        assert!(w.iter().any(|w| w.code == "converted-rgb"));
        let before = view(&src).render(0, 72.).unwrap();
        let after = view(&out).render(0, 72.).unwrap();
        let mut delta = 0u64;
        for y in 272..400 {
            for x in 0..128 {
                for (a, b) in before[(x, y)].0.iter().zip(after[(x, y)].0) {
                    delta += a.abs_diff(b) as u64;
                }
            }
        }
        assert!(delta < 128 * 128 * 3 * 30, "colour drift {delta}");
    }
}

#[test]
fn compression_bitonal_odd_rows_are_lossless() {
    let data: Vec<u8> = (0u32..127 * 128)
        .map(|v| if (v * v) % 61 < 30 { 255 } else { 0 })
        .collect();
    let src = image_sheet("DeviceGray", 8, None, 127, 128, data);
    let (out, _) = compress::compress(&src, Preset::Lossless, None, None, None, &|| false).unwrap();
    assert!(out.len() < src.len());
    let doc = Doc::open(&out, None).unwrap();
    assert!(doc.d.objects.values().any(|v| v.as_stream().is_ok_and(|s| s
        .dict
        .get(b"BitsPerComponent")
        .and_then(Object::as_i64)
        .ok()
        == Some(1))));
    assert_eq!(
        view(&src).render(0, 72.).unwrap().as_raw(),
        view(&out).render(0, 72.).unwrap().as_raw()
    );
}

#[test]
fn compression_reconstruct_only_by_explicit_request() {
    let mut doc = blank(1);
    draw::add_text(
        &mut doc,
        0,
        &area(30., 65., 230., 40.),
        "Searchable text",
        16.,
        "#000000",
        false,
    )
    .unwrap();
    let src = doc.save().unwrap();
    assert!(matches!(
        compress::compress(&src, Preset::Smallest, Some(12), None, None, &|| false),
        Err(FfError::SizeUnreachable { .. })
    ));
    let (out, warnings) = compress::compress(&src, Preset::Reconstruct, None, Some(120.), Some(80), &|| false).unwrap();
    assert!(warnings.iter().any(|w| w.code == "reconstructed"));
    assert!(view(&out).text(0).unwrap().plain().trim().is_empty());
    assert!(ink(&out, 0, area(30., 65., 230., 40.)) > 0.005);
    assert!(matches!(
        compress::compress(&src, Preset::Reconstruct, None, None, None, &|| true),
        Err(FfError::Cancelled)
    ));
}

/// A file of three pages as many programs write one: the pages first, the list of them and the catalogue last.
fn written_with_the_list_last() -> Vec<u8> {
    let page = |n: usize| {
        format!("<</Type/Page/Parent 2 0 R/MediaBox[0 0 300 400]/Resources<</Font<</F 3 0 R>>>>/Contents {n} 0 R>>")
    };
    let line = |n: usize| {
        let s = format!("BT /F 14 Tf 30 340 Td (Page number {n}) Tj ET");
        format!("<</Length {}>>stream\n{s}\nendstream", s.len())
    };
    let objects = [
        (3, "<</Type/Font/Subtype/Type1/BaseFont/Helvetica>>".to_owned()),
        (4, line(1)),
        (5, page(4)),
        (6, line(2)),
        (7, page(6)),
        (8, line(3)),
        (9, page(8)),
        (2, "<</Type/Pages/Count 3/Kids[5 0 R 7 0 R 9 0 R]>>".to_owned()),
        (1, "<</Type/Catalog/Pages 2 0 R>>".to_owned()),
    ];
    let mut pdf = "%PDF-1.7\n".to_owned();
    for (n, o) in objects {
        pdf += &format!("{n} 0 obj\n{o}\nendobj\n");
    }
    pdf.into_bytes()
}

#[test]
fn a_file_that_was_cut_off_gives_back_the_pages_that_are_whole() {
    let all = written_with_the_list_last();
    let at = |word: &str| all.windows(word.len()).position(|w| w == word.as_bytes()).unwrap();
    // Cut inside the third page's words: the list of pages and the catalogue are gone with it.
    let cut = &all[..at("Page number 3")];
    assert!(Doc::open(cut, None).is_err());
    let mut s = salvage::salvage(cut).unwrap();
    assert_eq!((s.lost, s.incomplete, s.unsized_pages), (0, 0, 0));
    let out = s.doc.save().unwrap();
    assert_eq!(Doc::open(&out, None).unwrap().page_ids().len(), 2);
    let v = view(&out);
    for i in 0..2 {
        let words: Vec<_> = v.text(i).unwrap().words().into_iter().map(|w| w.text).collect();
        assert_eq!(words.join(" "), format!("Page number {}", i + 1));
    }
    // A page that is there without what it shows is counted, not handed back blank.
    let start = at("8 0 obj");
    let end = start + all[start..].windows(6).position(|w| w == b"endobj").unwrap() + 6;
    let holed = [&all[..start], &all[end..at("2 0 obj")]].concat();
    let s = salvage::salvage(&holed).unwrap();
    assert_eq!((s.doc.page_ids().len(), s.lost), (2, 1));
    // With nothing whole left there is nothing to give back, and that is said.
    let e = salvage::salvage(&all[..at("Page number 1")]).err().unwrap();
    assert!(e.to_string().contains("nothing could be recovered"), "{e}");
}

fn as_letters(b: &[u8]) -> Vec<u8> {
    let mut out = vec![];
    for chunk in b.chunks(4) {
        let mut four = [0u8; 4];
        four[..chunk.len()].copy_from_slice(chunk);
        let mut n = u32::from_be_bytes(four);
        let mut five = [0u8; 5];
        for c in five.iter_mut().rev() {
            *c = b'!' + (n % 85) as u8;
            n /= 85;
        }
        out.extend_from_slice(&five[..chunk.len() + 1]);
    }
    out.extend_from_slice(b"~>");
    out
}

#[test]
fn a_photo_written_out_as_letters_can_still_be_made_smaller() {
    let photo = image::RgbImage::from_fn(1600, 1200, |x, y| {
        image::Rgb([(x / 7) as u8, (y / 5) as u8, ((x * y) % 97) as u8])
    });
    let mut jpeg = std::io::Cursor::new(vec![]);
    photo.write_to(&mut jpeg, image::ImageFormat::Jpeg).unwrap();
    let mut d = blank(1);
    let filters = Object::Array(vec![name("ASCII85Decode"), name("DCTDecode")]);
    let stream = Stream::new(
        dict([
            ("Type", name("XObject")),
            ("Subtype", name("Image")),
            ("Width", 1600.into()),
            ("Height", 1200.into()),
            ("ColorSpace", name("DeviceRGB")),
            ("BitsPerComponent", 8.into()),
            ("Filter", filters),
        ]),
        as_letters(jpeg.get_ref()),
    )
    .with_compression(false);
    let image = d.d.add_object(stream);
    let p = d.page_ids()[0];
    let pictures = dict([("Im0", image.into())]);
    d.dict_mut(p)
        .unwrap()
        .set("Resources", dict([("XObject", pictures.into())]));
    d.set_page_content(p, b"q 200 0 0 150 50 100 cm /Im0 Do Q".to_vec())
        .unwrap();
    let src = d.save().unwrap();
    let max = src.len() as u64 / 5;
    let (out, _) = compress::compress(&src, Preset::Screen, Some(max), None, None, &|| false).unwrap();
    assert!(out.len() as u64 <= max);
    let a = area(60.0, 160.0, 180.0, 120.0);
    assert!((ink(&src, 0, a) - ink(&out, 0, a)).abs() < 0.1);
}

#[test]
fn flattening_keeps_a_comment_it_has_no_way_to_draw() {
    let mut d = blank(1);
    let p = d.page_ids()[0];
    // Some programs write a comment's words and leave the drawing to whoever shows it.
    let note = d.d.add_object(dict([
        ("Type", name("Annot")),
        ("Subtype", name("FreeText")),
        ("Rect", rect([60.0, 300.0, 260.0, 330.0])),
        ("Contents", text("Please check the total")),
        ("DA", Object::string_literal("/Helv 14 Tf 0 g")),
    ]));
    annot::attach(&mut d, p, note).unwrap();
    annot::flatten(&mut d, true, true).unwrap();
    let d = Doc::open(&d.save().unwrap(), None).unwrap();
    let left = annot::list(&d, 0).unwrap();
    assert_eq!(left.len(), 1);
    assert_eq!(left[0].contents, "Please check the total");
}

#[test]
fn added_hebrew_is_painted_from_its_first_letter_at_the_right() {
    let mut d = blank(1);
    draw::add_text(
        &mut d,
        0,
        &area(40.0, 40.0, 220.0, 40.0),
        "\u{5D0}\u{5D1} 12 \u{5D2}\u{5D3}",
        20.0,
        "#000000",
        false,
    )
    .unwrap();
    let out = d.save().unwrap();
    let d = Doc::open(&out, None).unwrap();
    let content = ff_pdf::walk::walk(&d, d.page_ids()[0]).unwrap();
    let mut painted: Vec<(f64, String)> = ff_pdf::walk::lines(&content)
        .into_iter()
        .flat_map(|l| l.glyphs)
        .map(|g| (g.x, g.text))
        .collect();
    painted.sort_by(|a, b| a.0.total_cmp(&b.0));
    let seen: String = painted.into_iter().map(|p| p.1).collect();
    // The number between the words keeps its own direction.
    assert_eq!(seen, "\u{5D3}\u{5D2} 12 \u{5D1}\u{5D0}");
}

#[test]
fn a_part_that_is_gone_is_never_taken_over_by_another() {
    let mut d = blank(3);
    // As in a file that was cut off: the pages are there, what some of them show is not.
    let missing = d.d.max_id;
    for (i, p) in d.page_ids().into_iter().enumerate() {
        let gone: ObjectId = (missing + 1 + i as u32, 0);
        d.dict_mut(p).unwrap().set("Contents", gone);
    }
    let mut cut = vec![];
    d.d.save_to(&mut cut).unwrap();

    let mut d = Doc::open(&cut, None).unwrap();
    d.draw(d.page(0).unwrap(), "0 0 10 10 re f", false).unwrap();
    let d = Doc::open(&d.save().unwrap(), None).unwrap();
    for p in &d.page_ids()[1..] {
        let shown = d.dict(*p).unwrap().get(b"Contents").map(|c| d.get(c));
        assert!(!matches!(shown, Ok(Object::Stream(_))), "{shown:?}");
    }
}

#[test]
fn a_page_that_lost_a_font_is_counted_as_incomplete() {
    let mut d = blank(2);
    let gone: ObjectId = (d.d.max_id + 9, 0);
    let page = d.page(0).unwrap();
    let fonts = dict([("F1", gone.into())]);
    let res = dict([("Font", fonts.into())]);
    d.dict_mut(page).unwrap().set("Resources", res);
    let mut cut = vec![];
    d.d.save_to(&mut cut).unwrap();

    assert_eq!(salvage::incomplete(&Doc::open(&cut, None).unwrap()), 1);
}

#[test]
fn comments_without_a_drawing_reach_the_sheets_they_are_printed_on() {
    let mut d = blank(2);
    for i in 0..2 {
        let page = d.page(i).unwrap();
        // A note and a highlight as some programs write them, with nothing to paint them by.
        let note = d.d.add_object(dict([
            ("Type", name("Annot")),
            ("Subtype", name("Text")),
            ("Rect", rect([200.0, 300.0, 220.0, 320.0])),
            ("Contents", Object::string_literal("Check this")),
        ]));
        let mark = d.d.add_object(dict([
            ("Type", name("Annot")),
            ("Subtype", name("Highlight")),
            ("Rect", rect([40.0, 300.0, 140.0, 320.0])),
            ("C", Object::Array(vec![0.into(), 1.into(), 0.into()])),
        ]));
        d.dict_mut(page)
            .unwrap()
            .set("Annots", Object::Array(vec![note.into(), mark.into()]));
    }
    let src = d.save().unwrap();

    let mut n = Doc::open(&src, None).unwrap();
    impose::n_up(&mut n, 2, 1, 600.0, 400.0, 0.0).unwrap();
    assert!(
        n.warnings.iter().all(|w| w.code != "comments-without-appearance"),
        "{:?}",
        n.warnings
    );
    // The pages fit their halves as they are: green where the highlight was, a sign where the note was.
    let shot = view(&n.save().unwrap()).render(0, 72.0).unwrap();
    for half in [0, 300] {
        let p = shot.get_pixel(half + 90, 90).0;
        assert!(p[0] < 100 && p[1] > 200 && p[2] < 100, "{p:?}");
        let n = shot.get_pixel(half + 203, 82).0;
        assert!(n[0] > 200 && n[2] < 100, "{n:?}");
    }
}

/// A glyph font with reordered letters still reads as its description, and editing beside it keeps that description.
#[test]
fn accessible_descriptions_survive_editing_in_other_scripts() {
    use ff_pdf::{inspect, reflow};
    let bengali = "প্রিয়";
    let hindi = "नमस्ते";
    let hex = |t: &str| -> String {
        let mut s = String::from("FEFF");
        for u in t.encode_utf16() {
            s += &format!("{u:04X}");
        }
        s
    };
    let src = format!(
        "BT /F1 14 Tf 40 310 Td /Span <</ActualText <{}>>> BDC (Hello) Tj EMC /Span <</ActualText <{}>>> BDC (World) Tj EMC ( Again) Tj ET",
        hex(bengali),
        hex(hindi)
    );
    // Use a clean synthetic page with the standard font.
    let mut d2 = blank(1);
    let p = d2.page(0).unwrap();
    let font = dict([
        ("Type", name("Font")),
        ("Subtype", name("Type1")),
        ("BaseFont", name("Helvetica")),
        ("Encoding", name("WinAnsiEncoding")),
    ]);
    d2.dict_mut(p)
        .unwrap()
        .set("Resources", dict([("Font", dict([("F1", font.into())]).into())]));
    d2.set_page_content(p, src.into_bytes()).unwrap();
    let bytes = d2.save().unwrap();
    d2 = Doc::open(&bytes, None).unwrap();
    let old = inspect::page_content(&d2, 0)
        .unwrap()
        .blocks
        .into_iter()
        .next()
        .unwrap();
    assert_eq!(old.text, format!("{bengali}{hindi} Again"));
    let new = format!("{bengali}{hindi} Then");
    let r = reflow::edit_text(
        &mut d2,
        &reflow::Request {
            page: 0,
            block: old.index,
            linked: &[],
            old: &old.text,
            text: &new,
            styles: &[],
            align: None,
            leading: None,
            area: Some(Area { w: 360.0, ..old.area }),
            substitute: false,
            push: false,
            fit: TextFit::Wrap,
            next: None,
        },
    );
    r.unwrap();
    let out = d2.save().unwrap();
    let d3 = Doc::open(&out, None).unwrap();
    let after = inspect::page_content(&d3, 0)
        .unwrap()
        .blocks
        .into_iter()
        .next()
        .unwrap();
    assert_eq!(after.text, new);
    let seen = Pdfium::get().unwrap().open(out, None).unwrap().text(0).unwrap().plain();
    assert_eq!(seen.split_whitespace().collect::<Vec<_>>().join(" "), new);
}

/// Bengali conjuncts keep every glyph when another word in the line changes.
#[test]
fn shaping_survives_editing_another_word() {
    use ff_pdf::{inspect, reflow};
    let mut d = blank(1);
    let text = "প্রিয় বাসিন্দা";
    draw::add_text(&mut d, 0, &area(30.0, 50.0, 300.0, 30.0), text, 16.0, "#000000", false).unwrap();
    let src = d.save().unwrap();
    let mut d = Doc::open(&src, None).unwrap();
    let before = inspect::page_content(&d, 0).unwrap().blocks.into_iter().next().unwrap();
    assert_eq!(before.text, text);
    assert!(!before.text.contains('\u{FFFD}'));
    let new = before.text.replace("বাসিন্দা", "বন্ধু");
    reflow::edit_text(
        &mut d,
        &reflow::Request {
            page: 0,
            block: before.index,
            linked: &[],
            old: &before.text,
            text: &new,
            styles: &[],
            align: None,
            leading: None,
            area: None,
            substitute: true,
            push: false,
            fit: TextFit::Wrap,
            next: None,
        },
    )
    .unwrap();
    let out = d.save().unwrap();
    let after = inspect::page_content(&Doc::open(&out, None).unwrap(), 0)
        .unwrap()
        .blocks
        .into_iter()
        .next()
        .unwrap();
    assert_eq!(after.text, new);
    let seen = Pdfium::get().unwrap().open(out, None).unwrap().text(0).unwrap().plain();
    assert_eq!(seen.split_whitespace().collect::<Vec<_>>().join(" "), new);
}

/// Opened fields keep their value and name the missing characters; new fields always have their default font.
#[test]
fn form_fields_keep_their_characters_and_default_font() {
    let mut d = blank(1);
    forms::add_field(
        &mut d,
        0,
        &area(40.0, 100.0, 180.0, 24.0),
        FieldKind::Text,
        "n",
        &[],
        false,
        "",
    )
    .unwrap();
    let r = forms::fill(
        &mut d,
        &[FieldValue {
            name: "n".into(),
            value: "A\u{0001}B".into(),
        }],
    );
    assert!(r.is_err(), "a character with no shape is not dropped silently");
    // A form that already has another font still gets Helvetica for its default appearance.
    let mut d = blank(1);
    let other = dict([
        ("Type", name("Font")),
        ("Subtype", name("Type1")),
        ("BaseFont", name("Times-Roman")),
    ]);
    let dr = dict([("Font", dict([("Other", other.into())]).into())]);
    let cat = d.root_id().unwrap();
    d.dict_mut(cat)
        .unwrap()
        .set("AcroForm", dict([("Fields", Object::Array(vec![])), ("DR", dr.into())]));
    fields::add(
        &mut d,
        &NewField {
            page: 0,
            area: area(40.0, 40.0, 160.0, 24.0),
            kind: FieldKind::Text,
            name: "place".into(),
            ..Default::default()
        },
    )
    .unwrap();
    let form = d.sub(d.catalog().unwrap(), "AcroForm").unwrap();
    let fonts = d.sub(d.sub(form, "DR").unwrap(), "Font").unwrap();
    assert!(fonts.has(b"Helv") && fonts.has(b"Other"));
    // Missing emoji still become a visible replacement with a warning.
    let mut d = blank(1);
    fields::add(
        &mut d,
        &NewField {
            page: 0,
            area: area(40.0, 40.0, 160.0, 24.0),
            kind: FieldKind::Text,
            name: "note".into(),
            ..Default::default()
        },
    )
    .unwrap();
    forms::fill(
        &mut d,
        &[FieldValue {
            name: "note".into(),
            value: "A😀B".into(),
        }],
    )
    .unwrap();
    assert!(d.warnings.iter().any(|w| w.code == "field-glyphs-missing"));
    assert_eq!(
        forms::fields(&d).into_iter().find(|f| f.name == "note").unwrap().value,
        "A😀B"
    );
}

/// A visual signature's separate pen lifts stay separate when drawn, flattened and printed.
#[test]
fn a_drawn_signature_keeps_separate_strokes() {
    let pts = vec![
        Point { x: 50.0, y: 50.0 },
        Point { x: 120.0, y: 50.0 },
        Point { x: 50.0, y: 100.0 },
        Point { x: 120.0, y: 100.0 },
    ];
    let check = |b: &[u8]| {
        let img = view(b).render(0, 72.0).unwrap();
        let ink = |y: u32| (50..=120).filter(|x| img.get_pixel(*x, y).0[0] < 128).count();
        assert!(ink(50) > 30 && ink(100) > 30);
        assert_eq!(ink(75), 0, "the strokes were joined");
    };
    let mut d = blank(1);
    draw::add_shape(&mut d, 0, ShapeKind::Polyline, &pts, &[2], "#000000", 2.0, None, 1.0).unwrap();
    check(&d.save().unwrap());
    let mut d = blank(1);
    annot::add_drawn(&mut d, 0, AnnotKind::Ink, &[], &pts, &[2], "#000000", "", "Ada").unwrap();
    assert_eq!(annot::remarks(&d)[0].strokes.len(), 2);
    annot::flatten(&mut d, true, false).unwrap();
    check(&d.save().unwrap());
}

/// A signed document with broken evidence or a certification mark is never signed over.
#[test]
fn damaged_or_locked_signed_documents_are_not_signed_over() {
    use ff_pdf::sign::{self, Extra, Identity, Note};
    use std::time::SystemTime;
    let dir = tempfile::tempdir().unwrap();
    let run = |args: &[&str]| {
        let o = std::process::Command::new("openssl")
            .args(args)
            .current_dir(dir.path())
            .output()
            .unwrap();
        assert!(o.status.success(), "{}", String::from_utf8_lossy(&o.stderr));
    };
    run(&[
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
    ]);
    run(&[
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
    ]);
    let who = Identity::open(&std::fs::read(dir.path().join("id.p12")).unwrap(), "synthetic").unwrap();
    let note = Note {
        reason: "",
        location: "",
        place: None,
        when: SystemTime::now(),
    };
    let mut d = blank(1);
    draw::add_text(
        &mut d,
        0,
        &area(40.0, 60.0, 220.0, 40.0),
        "Signed page",
        14.0,
        "#000000",
        false,
    )
    .unwrap();
    let src = d.save().unwrap();
    let signed = sign::sign_with(
        &src,
        &who,
        &note,
        &Extra {
            certify: Some(1),
            ..Default::default()
        },
    )
    .unwrap();
    let err = sign::sign(&signed, &who, &note).unwrap_err();
    assert!(err.to_string().contains("certified"), "{err}");
    // Damage only the signature value; the document still opens, but its evidence is broken.
    let mut spoilt = signed.clone();
    let at = spoilt.windows(10).position(|w| w == b"/Contents ").unwrap();
    let hex = spoilt[at..].iter().position(|b| *b == b'<').unwrap() + at + 1;
    spoilt[hex + 20] = if spoilt[hex + 20] == b'0' { b'1' } else { b'0' };
    assert!(sign::verify(&spoilt).iter().any(|s| s.integrity == Integrity::Broken));
    let err = sign::sign(&spoilt, &who, &note).unwrap_err();
    assert!(err.to_string().contains("broken signature"), "{err}");
    assert!(sign::review(&spoilt, &who, &note, &Extra::default()).is_err());
    // A certification mark with no signature at all is still a reason to refuse.
    let mut d = blank(1);
    let sig = d.d.add_object(dict([
        ("Type", name("Sig")),
        (
            "Reference",
            Object::Array(vec![dict([
                ("Type", name("SigRef")),
                ("TransformMethod", name("DocMDP")),
                (
                    "TransformParams",
                    dict([("Type", name("TransformParams")), ("P", 1.into()), ("V", name("1.2"))]).into(),
                ),
            ])
            .into()]),
        ),
    ]));
    let root = d.root_id().unwrap();
    d.dict_mut(root).unwrap().set("Perms", dict([("DocMDP", sig.into())]));
    let err = sign::sign(&d.save().unwrap(), &who, &note).unwrap_err();
    assert!(err.to_string().contains("certified"), "{err}");
}

#[test]
fn right_to_left_description_survives_editing() {
    use ff_pdf::{inspect, reflow};
    let hebrew = "שלום";
    let hex = |t: &str| -> String {
        let mut s = String::from("FEFF");
        for u in t.encode_utf16() {
            s += &format!("{u:04X}");
        }
        s
    };
    let src = format!(
        "BT /F1 14 Tf 40 310 Td /Span <</ActualText <{}>>> BDC (abcd) Tj EMC ( Again) Tj ET",
        hex(hebrew)
    );
    let mut d = blank(1);
    let p = d.page(0).unwrap();
    let font = dict([
        ("Type", name("Font")),
        ("Subtype", name("Type1")),
        ("BaseFont", name("Helvetica")),
        ("Encoding", name("WinAnsiEncoding")),
    ]);
    d.dict_mut(p)
        .unwrap()
        .set("Resources", dict([("Font", dict([("F1", font.into())]).into())]));
    d.set_page_content(p, src.into_bytes()).unwrap();
    let bytes = d.save().unwrap();
    let mut d = Doc::open(&bytes, None).unwrap();
    let old = inspect::page_content(&d, 0).unwrap().blocks.into_iter().next().unwrap();
    assert_eq!(old.text, format!("{hebrew} Again"));
    let new = format!("{hebrew} Then");
    reflow::edit_text(
        &mut d,
        &reflow::Request {
            page: 0,
            block: old.index,
            linked: &[],
            old: &old.text,
            text: &new,
            styles: &[],
            align: None,
            leading: None,
            area: None,
            substitute: false,
            push: false,
            fit: TextFit::Wrap,
            next: None,
        },
    )
    .unwrap();
    let out = d.save().unwrap();
    let d2 = Doc::open(&out, None).unwrap();
    let after = inspect::page_content(&d2, 0)
        .unwrap()
        .blocks
        .into_iter()
        .next()
        .unwrap();
    assert_eq!(after.text, new);
    let seen = Pdfium::get().unwrap().open(out, None).unwrap().text(0).unwrap().plain();
    assert_eq!(seen.split_whitespace().collect::<Vec<_>>().join(" "), new);
}
