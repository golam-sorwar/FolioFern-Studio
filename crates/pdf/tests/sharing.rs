//! Cleaning before sharing and redaction, with synthetic secrets in every place a document can hold one.
//! The results are read again by qpdf and Poppler, which know nothing about how they were made.
use ff_core::*;
use ff_pdf::{
    annot, clean,
    doc::{name, rect, text},
    draw, forms, pages, redact, Doc, Pdfium,
};
use image::GenericImageView;
use lopdf::{Dictionary, Object, ObjectId, Stream};
use std::{path::Path, process::Command};

const BOX: Area = Area {
    x: 60.0,
    y: 90.0,
    w: 200.0,
    h: 60.0,
};
const PLACES: [&str; 24] = [
    "SHARED-01",
    "MASK-02",
    "ALTERNATE-03",
    "LAYER-04",
    "MEMBER-05",
    "ATTACHED-06",
    "PINNED-07",
    "INFO-08",
    "XMP-09",
    "EXIF-10",
    "EARLIER-11",
    "BEHIND-12",
    "SCRIPT-13",
    "ANSWER-14",
    "THUMB-15",
    "PRIVATE-16",
    "ACTUAL-17",
    "OUTLINE-18",
    "NOTE-19",
    "OUTSIDE-20",
    "UNUSED-21",
    "LABEL-22",
    "COVERED-23",
    "LINK-24",
];

fn dict<const N: usize>(e: [(&str, Object); N]) -> Dictionary {
    Dictionary::from_iter(e)
}
fn run(dir: &Path, program: &str, args: &[&str]) -> Vec<u8> {
    let o = Command::new(program)
        .args(args)
        .current_dir(dir)
        .output()
        .expect(program);
    assert!(o.status.success(), "{program}: {}", String::from_utf8_lossy(&o.stderr));
    o.stdout
}
/// Everything qpdf can decode and everything Poppler can read, besides the bytes as they are.
fn decoded(b: &[u8]) -> Vec<Vec<u8>> {
    let t = tempfile::tempdir().unwrap();
    std::fs::write(t.path().join("a.pdf"), b).unwrap();
    run(t.path(), "qpdf", &["--check", "a.pdf"]);
    run(
        t.path(),
        "qpdf",
        &[
            "--qdf",
            "--object-streams=disable",
            "--decode-level=all",
            "a.pdf",
            "b.pdf",
        ],
    );
    vec![
        b.to_vec(),
        std::fs::read(t.path().join("b.pdf")).unwrap(),
        run(t.path(), "pdftotext", &["-layout", "a.pdf", "-"]),
        run(t.path(), "pdfinfo", &["-meta", "a.pdf"]),
        run(t.path(), "pdfinfo", &["-js", "a.pdf"]),
    ]
}
fn holds(all: &[Vec<u8>], s: &str) -> bool {
    let wide: Vec<u8> = s.encode_utf16().flat_map(u16::to_be_bytes).collect();
    let hex = |b: &[u8]| b.iter().map(|b| format!("{b:02x}")).collect::<String>().into_bytes();
    let forms = [s.as_bytes().to_vec(), wide.clone(), hex(s.as_bytes()), hex(&wide)];
    all.iter().any(|b| {
        let low = b.to_ascii_lowercase();
        forms.iter().any(|f| {
            let f = f.to_ascii_lowercase();
            low.windows(f.len()).any(|w| w == f)
        })
    })
}
fn show(s: &str, x: f64, y: f64) -> String {
    format!("BT /F0 14 Tf 1 0 0 1 {x} {y} Tm ({s}) Tj ET\n")
}
/// A picture whose details name a place and a person.
fn photo() -> Vec<u8> {
    let mut c = std::io::Cursor::new(vec![]);
    image::RgbImage::from_fn(40, 30, |x, y| image::Rgb([x as u8 * 6, y as u8 * 8, 90]))
        .write_to(&mut c, image::ImageFormat::Jpeg)
        .unwrap();
    let b = c.into_inner();
    let note = b"Exif\0\0EXIF-10 GPS";
    let mut out = b[..2].to_vec();
    out.extend([0xFF, 0xE1, 0, note.len() as u8 + 2]);
    out.extend(note);
    out.extend(&b[2..]);
    out
}

/// Two pages of 400 × 600 with a secret in every place, and an earlier version below them.
fn planted() -> Vec<u8> {
    let mut d = Doc::blank();
    let ids: Vec<ObjectId> = (0..2)
        .map(|_| pages::blank_page(&mut d, 400.0, 600.0, None).unwrap())
        .collect();
    d.set_pages(&ids).unwrap();
    let font = Object::Dictionary(dict([
        ("Type", name("Font")),
        ("Subtype", name("Type1")),
        ("BaseFont", name("Helvetica")),
        ("Encoding", name("WinAnsiEncoding")),
    ]));
    let fonts = || Object::Dictionary(dict([("F0", font.clone())]));
    let form = |d: &mut Doc, body: String, more: Dictionary| {
        let mut r = dict([("Font", fonts())]);
        r.extend(&more);
        d.add_stream(
            dict([
                ("Type", name("XObject")),
                ("Subtype", name("Form")),
                ("BBox", rect([0.0, 0.0, 400.0, 600.0])),
                ("Resources", Object::Dictionary(r)),
            ]),
            body.into_bytes(),
        )
    };
    let x = |e: &[(&str, ObjectId)]| {
        dict([(
            "XObject",
            Object::Dictionary(Dictionary::from_iter(e.iter().map(|(k, v)| (*k, Object::from(*v))))),
        )])
    };
    // The same words, two forms deep, used by both pages.
    let inner = form(&mut d, show("SHARED-01", 70.0, 480.0), Dictionary::new());
    let outer = form(&mut d, "/In Do".into(), x(&[("In", inner)]));
    let unused = form(&mut d, show("UNUSED-21", 70.0, 300.0), Dictionary::new());

    let grey = |d: &mut Doc, s: &str| {
        let mut b = s.as_bytes().to_vec();
        b.resize(100, 255);
        d.add_stream(
            dict([
                ("Type", name("XObject")),
                ("Subtype", name("Image")),
                ("Width", 10.into()),
                ("Height", 10.into()),
                ("ColorSpace", name("DeviceGray")),
                ("BitsPerComponent", 8.into()),
            ]),
            b,
        )
    };
    let (mask, other) = (grey(&mut d, "MASK-02"), grey(&mut d, "ALTERNATE-03"));
    // Stored as another program would, with its details.
    let raw = dict([
        ("Type", name("XObject")),
        ("Subtype", name("Image")),
        ("Width", 40.into()),
        ("Height", 30.into()),
        ("ColorSpace", name("DeviceRGB")),
        ("BitsPerComponent", 8.into()),
        ("Filter", name("DCTDecode")),
    ]);
    let picture = d.d.add_object(Stream::new(raw, photo()).with_compression(false));
    if let Ok(Object::Stream(s)) = d.d.get_object_mut(picture) {
        s.dict.set("SMask", mask);
        s.dict.set(
            "Alternates",
            Object::Array(vec![Object::Dictionary(dict([("Image", other.into())]))]),
        );
        let meta = Stream::new(dict([("Type", name("Metadata"))]), b"<x>PRIVATE-16</x>".to_vec());
        let meta = d.d.add_object(meta);
        d.d.get_object_mut(picture)
            .unwrap()
            .as_stream_mut()
            .unwrap()
            .dict
            .set("Metadata", meta);
    }
    let layer = d.d.add_object(dict([("Type", name("OCG")), ("Name", text("Draft"))]));
    let member = d.d.add_object(dict([
        ("Type", name("OCMD")),
        ("OCGs", Object::Array(vec![layer.into()])),
        ("P", name("AllOn")),
    ]));
    for (i, p) in ids.iter().enumerate() {
        let mut body = String::from("/Out Do\n");
        body += &show("Dear reader, this stays.", 60.0, 380.0);
        if i == 0 {
            body += "/OC /Off BDC\n";
            body += &show("LAYER-04", 60.0, 340.0);
            body += "EMC\n/OC /Both BDC\n";
            body += &show("MEMBER-05", 60.0, 320.0);
            body += "EMC\nq 3 Tr\n";
            body += &show("BEHIND-12", 60.0, 300.0);
            body += "Q\n";
            body += &show("OUTSIDE-20", 60.0, 700.0);
            body += &show("COVERED-23", 60.0, 240.0);
            body += "0 g 55 232 150 24 re f\n";
            body += "/Span <</ActualText (ACTUAL-17)>> BDC\n";
            body += &show("Regards", 60.0, 200.0);
            body += "EMC\nq 80 0 0 60 60 100 cm /Pic Do Q\n";
        }
        let s = d.add_stream(Dictionary::new(), body.into_bytes());
        let mut r = x(&[("Out", outer), ("Pic", picture), ("Never", unused)]);
        r.set("Font", fonts());
        r.set("Properties", dict([("Off", layer.into()), ("Both", member.into())]));
        let page = d.dict_mut(*p).unwrap();
        page.set("Contents", s);
        page.set("Resources", r);
    }
    let thumb = grey(&mut d, "THUMB-15");
    let file = d.add_stream(dict([("Type", name("EmbeddedFile"))]), b"ATTACHED-06".to_vec());
    let pinned = d.add_stream(dict([("Type", name("EmbeddedFile"))]), b"PINNED-07".to_vec());
    let spec = |f: ObjectId| {
        Object::Dictionary(dict([
            ("Type", name("Filespec")),
            ("F", text("list.txt")),
            ("EF", Object::Dictionary(dict([("F", f.into())]))),
        ]))
    };
    let pin = d.d.add_object(dict([
        ("Type", name("Annot")),
        ("Subtype", name("FileAttachment")),
        ("Rect", rect([300.0, 500.0, 320.0, 520.0])),
        ("FS", spec(pinned)),
    ]));
    annot::attach(&mut d, ids[0], pin).unwrap();
    let link = d.d.add_object(dict([
        ("Type", name("Annot")),
        ("Subtype", name("Link")),
        ("Rect", rect([60.0, 375.0, 200.0, 395.0])),
        (
            "A",
            Object::Dictionary(dict([
                ("S", name("URI")),
                ("URI", text("https://example.com/?id=LINK-24")),
            ])),
        ),
    ]));
    annot::attach(&mut d, ids[0], link).unwrap();
    annot::add(
        &mut d,
        0,
        AnnotKind::Note,
        &[Area {
            x: 300.0,
            y: 300.0,
            w: 20.0,
            h: 20.0,
        }],
        &[],
        "#ffcc00",
        "NOTE-19",
        "Reviewer",
    )
    .unwrap();
    d.dict_mut(ids[0]).unwrap().set("Thumb", thumb);
    d.dict_mut(ids[0]).unwrap().set(
        "PieceInfo",
        dict([("Tool", Object::Dictionary(dict([("Private", text("PRIVATE-16"))])))]),
    );
    forms::add_field(
        &mut d,
        1,
        &Area {
            x: 60.0,
            y: 400.0,
            w: 200.0,
            h: 20.0,
        },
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
            value: "ANSWER-14".into(),
        }],
    )
    .unwrap();
    let mark = d.d.add_object(dict([
        ("Title", text("OUTLINE-18")),
        ("Dest", Object::Array(vec![ids[0].into(), name("Fit")])),
    ]));
    let marks = d.d.add_object(dict([
        ("Type", name("Outlines")),
        ("First", mark.into()),
        ("Last", mark.into()),
        ("Count", 1.into()),
    ]));
    let up = d.d.get_dictionary_mut(mark).unwrap();
    up.set("Parent", marks);
    let xmp = d.d.add_object(Stream::new(
        dict([("Type", name("Metadata")), ("Subtype", name("XML"))]),
        b"<x:xmpmeta xmlns:x='adobe:ns:meta/'>XMP-09</x:xmpmeta>".to_vec(),
    ));
    let root = d.root_id().unwrap();
    let c = d.dict_mut(root).unwrap();
    c.set("Outlines", marks);
    c.set("Metadata", xmp);
    c.set(
        "OCProperties",
        dict([
            ("OCGs", Object::Array(vec![layer.into()])),
            (
                "D",
                Object::Dictionary(dict([("OFF", Object::Array(vec![layer.into()]))])),
            ),
        ]),
    );
    c.set(
        "Names",
        dict([(
            "EmbeddedFiles",
            Object::Dictionary(dict([("Names", Object::Array(vec![text("list.txt"), spec(file)]))])),
        )]),
    );
    c.set(
        "OpenAction",
        dict([("S", name("JavaScript")), ("JS", text("app.alert('SCRIPT-13')"))]),
    );
    c.set(
        "PageLabels",
        dict([(
            "Nums",
            Object::Array(vec![0.into(), Object::Dictionary(dict([("P", text("LABEL-22"))]))]),
        )]),
    );
    let info = d.d.add_object(dict([("Author", text("INFO-08"))]));
    d.d.trailer.set("Info", info);
    let mut b = d.save().unwrap();

    // The first version showed other words in place of the thumbnail. A later one replaced them.
    let old = lopdf::Document::load_mem(&b).unwrap();
    let id = old.max_id + 1;
    let start = b.len();
    let prev = b.windows(9).rposition(|w| w == b"startxref").unwrap();
    let prev: usize = String::from_utf8_lossy(&b[prev + 9..])
        .split_whitespace()
        .next()
        .unwrap()
        .parse()
        .unwrap();
    for text in ["EARLIER-11", "nothing"] {
        let at = b.len();
        let from = if at == start {
            prev
        } else {
            let p = b.windows(9).rposition(|w| w == b"startxref").unwrap();
            String::from_utf8_lossy(&b[p + 9..])
                .split_whitespace()
                .next()
                .unwrap()
                .parse()
                .unwrap()
        };
        b.extend(format!("{id} 0 obj\n({text})\nendobj\n").bytes());
        let x = b.len();
        let root = old.trailer.get(b"Root").unwrap().as_reference().unwrap();
        let info = old.trailer.get(b"Info").unwrap().as_reference().unwrap();
        b.extend(
            format!(
                "xref\n{id} 1\n{at:010} 00000 n \ntrailer\n<< /Size {} /Root {} {} R /Info {} {} R /Prev {from} >>\nstartxref\n{x}\n%%EOF\n",
                id + 1, root.0, root.1, info.0, info.1
            )
            .bytes(),
        );
    }
    b
}
fn picture(b: &[u8], page: usize) -> image::RgbaImage {
    Pdfium::get()
        .unwrap()
        .open(b.to_vec(), None)
        .unwrap()
        .render(page, 100.0)
        .unwrap()
}

#[test]
fn redaction_leaves_no_secret_in_any_place() {
    let src = planted();
    let before = decoded(&src);
    for s in PLACES {
        assert!(holds(&before, s), "the test document holds {s}");
    }
    let marks = redact::marks(
        &src,
        &[RedactMark {
            page: 0,
            area: Area {
                x: 50.0,
                y: 335.0,
                w: 170.0,
                h: 40.0,
            },
        }],
        &[RepeatMark {
            area: BOX,
            pages: "all".into(),
        }],
        "",
    )
    .unwrap();
    assert_eq!(marks.len(), 3);
    let terms: Vec<String> = PLACES.map(String::from).to_vec();
    // The form answer would still be legible as pixels even when the text layer is gone.
    assert!(matches!(
        redact::redact(&src, &marks, 100.0, "#000000", &["ANSWER-14".into()]),
        Err(FfError::VerificationFailed { .. })
    ));
    let mut marks = marks;
    marks.push(RedactMark {
        page: 1,
        area: Area {
            x: 60.0,
            y: 400.0,
            w: 200.0,
            h: 20.0,
        },
    });
    // The accessible description of "Regards" is also in the forbidden list.
    marks.push(RedactMark {
        page: 0,
        area: Area {
            x: 55.0,
            y: 380.0,
            w: 125.0,
            h: 28.0,
        },
    });
    let (out, _) = redact::redact(&src, &marks, 100.0, "#000000", &terms).unwrap();
    let after = decoded(&out);
    for s in PLACES {
        assert!(!holds(&after, s), "{s} survived");
    }
    assert!(clean::find(&out, None).unwrap().is_empty());
    // Poppler sees solid boxes at the marked places and the rest of the page as before.
    let t = tempfile::tempdir().unwrap();
    std::fs::write(t.path().join("a.pdf"), &out).unwrap();
    run(t.path(), "pdftocairo", &["-png", "-r", "72", "a.pdf", "p"]);
    for m in &marks {
        let img = image::open(t.path().join(format!("p-{}.png", m.page + 1))).unwrap();
        for y in m.area.y as u32 + 2..m.area.bottom() as u32 - 2 {
            for x in m.area.x as u32 + 2..m.area.right() as u32 - 2 {
                assert!(img.get_pixel(x, y).0[0] < 24, "page {} at {x},{y}", m.page + 1);
            }
        }
    }
    let (a, b) = (picture(&src, 1), picture(&out, 1));
    assert_eq!(a.view(0, 250, 400, 60).to_image(), b.view(0, 250, 400, 60).to_image());
}

#[test]
fn whole_pages_go_and_doubtful_requests_give_no_file() {
    let src = planted();
    let marks = redact::marks(&src, &[], &[], "2").unwrap();
    let (out, _) = redact::redact(&src, &marks, 72.0, "#ffffff", &[]).unwrap();
    assert!(picture(&out, 1).pixels().all(|p| p.0[..3] == [255; 3]));
    assert!(!picture(&out, 0).pixels().all(|p| p.0[..3] == [255; 3]));
    let far = RepeatMark {
        area: Area {
            x: 900.0,
            y: 10.0,
            w: 5.0,
            h: 5.0,
        },
        pages: "1".into(),
    };
    assert!(redact::marks(&src, &[], &[far], "").is_err());
    assert!(redact::redact(&src, &[], 72.0, "#000000", &[]).is_err());
}

#[test]
fn empty_marks_and_visible_unmarked_copies_withhold_the_file() {
    let src = planted();
    for area in [Area { w: 0.0, ..BOX }, Area { y: 600.0, ..BOX }] {
        let marks = [RedactMark { page: 0, area }];
        assert!(redact::redact(&src, &marks, 72.0, "#000000", &[]).is_err());
    }
    // Both pages show the same word. Removing just one would leave the other readable as an image.
    let marks = [RedactMark { page: 0, area: BOX }];
    assert!(matches!(
        redact::redact(&src, &marks, 72.0, "#000000", &["shared-01".into()]),
        Err(ff_core::FfError::VerificationFailed { .. })
    ));
}

#[test]
fn words_over_a_removed_place_withhold_the_file() {
    let marks = [RedactMark { page: 0, area: BOX }];
    let (b, _) = redact::redact(&planted(), &marks, 72.0, "#000000", &[]).unwrap();
    let with = |a: Area| {
        let mut d = Doc::open(&b, None).unwrap();
        draw::add_text(&mut d, 0, &a, "Muster", 12.0, "#000000", false).unwrap();
        d.save().unwrap()
    };
    let away = with(Area {
        x: 60.0,
        y: 300.0,
        w: 100.0,
        h: 20.0,
    });
    assert!(redact::verify_words(&away, &marks, &[]).is_ok());
    assert!(redact::verify_words(&away, &marks, &["muster".into()]).is_err());
    assert!(redact::verify_words(&with(BOX), &marks, &[]).is_err());
}

#[test]
fn cleaning_removes_what_was_chosen_and_names_the_rest() {
    let src = planted();
    let found = clean::find(&src, None).unwrap();
    let has = |f: &[HiddenItem], p: CleanPart| f.iter().any(|i| i.part == p);
    use CleanPart::*;
    for p in [
        Details,
        PictureDetails,
        Attachments,
        Comments,
        Forms,
        Scripts,
        Links,
        Thumbnails,
        HiddenLayers,
        HiddenText,
        OutsidePage,
        EarlierVersions,
        Covered,
    ] {
        assert!(has(&found, p), "{p:?} was found: {found:?}");
    }
    let mut d = Doc::open(&src, None).unwrap();
    clean::clean(&mut d, &clean::USUAL).unwrap();
    let b = d.save().unwrap();
    let left = clean::find(&b, None).unwrap();
    for p in clean::USUAL {
        assert!(!has(&left, p), "{p:?} is gone: {left:?}");
    }
    assert!(has(&left, Forms) && has(&left, HiddenLayers) && has(&left, Covered));
    let all = decoded(&b);
    for s in [
        "ATTACHED-06",
        "PINNED-07",
        "INFO-08",
        "XMP-09",
        "EXIF-10",
        "EARLIER-11",
        "SCRIPT-13",
        "THUMB-15",
        "PRIVATE-16",
        "NOTE-19",
        "UNUSED-21",
        "ALTERNATE-03",
    ] {
        assert!(!holds(&all, s), "{s} survived");
    }
    assert!(holds(&all, "ANSWER-14") && holds(&all, "Dear reader"));

    let every = [
        Details,
        PictureDetails,
        Attachments,
        Comments,
        Forms,
        Scripts,
        Links,
        Thumbnails,
        HiddenLayers,
        HiddenText,
        OutsidePage,
        Signatures,
        EarlierVersions,
    ];
    let mut d = Doc::open(&src, None).unwrap();
    clean::clean(&mut d, &every).unwrap();
    let b = d.save().unwrap();
    let left = clean::find(&b, None).unwrap();
    // A box drawn over words hides them only from the eye. That needs redaction, and is said so.
    assert!(left.iter().all(|i| i.part == Covered && !i.removable), "{left:?}");
    assert!(has(&left, Covered));
    let all = decoded(&b);
    for s in ["LAYER-04", "MEMBER-05", "BEHIND-12", "OUTSIDE-20", "LINK-24"] {
        assert!(!holds(&all, s), "{s} survived");
    }
    // An answer that shows on the page is no longer a field, but it is still read there.
    assert!(holds(&all, "SHARED-01") && holds(&all, "Dear reader") && holds(&all, "ANSWER-14"));
    // The pages look the same, apart from the comment, the pin and the field.
    let (a, b) = (picture(&src, 0), picture(&b, 0));
    assert_eq!(a.view(0, 0, 400, 830).to_image(), b.view(0, 0, 400, 830).to_image());
}

#[test]
fn sensitive_text_is_suggested_with_its_place() {
    let mut d = Doc::blank();
    let p = pages::blank_page(&mut d, 400.0, 600.0, None).unwrap();
    d.set_pages(&[p]).unwrap();
    for (i, t) in [
        "Write to ana@example.com or call +49 30 901820.",
        "Card 4111 1111 1111 1111, account DE89 3704 0044 0532 0130 00.",
        "Case AB-20417 of 12 March 2024, 3 pages, total 1.250,00.",
    ]
    .iter()
    .enumerate()
    {
        let a = Area {
            x: 40.0,
            y: 40.0 + 40.0 * i as f32,
            w: 340.0,
            h: 20.0,
        };
        draw::add_text(&mut d, 0, &a, t, 10.0, "#000000", false).unwrap();
    }
    let b = d.save().unwrap();
    use SensitiveKind::*;
    let hits = redact::find(&b, None, &[Email, Phone, Card, BankAccount, Date], &["AB-#####".into()]).unwrap();
    let got: Vec<(SensitiveKind, &str)> = hits.iter().map(|h| (h.kind, h.text.as_str())).collect();
    for want in [
        (Email, "ana@example.com"),
        (Phone, "+49 30 901820"),
        (Card, "4111 1111 1111 1111"),
        (BankAccount, "DE89 3704 0044 0532 0130 00"),
        (Term, "AB-20417"),
        (Date, "12 March 2024"),
    ] {
        assert!(got.contains(&want), "{want:?} in {got:?}");
    }
    assert_eq!(hits.len(), 6, "{got:?}");
    assert!(hits.iter().all(|h| !h.areas.is_empty() && h.areas[0].w > 20.0));
}
