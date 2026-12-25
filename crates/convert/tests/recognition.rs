//! Recognition of scans, checked with two readers: PDFium and, where installed, pdftotext.
use ff_convert::{
    engines, markup, models,
    ocr::{self, Options, Tally},
};
use ff_core::{Area, FfError, OcrChoice, OcrMode, OcrPage, OcrProfile, OcrWord, Tier};
use ff_pdf::{doc::add_named, draw, images, pages, Doc, Pdfium};
use std::path::{Path, PathBuf};

const WORDS: &str = "The quick brown fox jumps over the lazy dog near the river bank\n\nInvoice number 48213 is due";

fn english() -> Options {
    Options {
        languages: vec!["eng".into()],
        ..Default::default()
    }
}
fn has(id: &str) -> bool {
    models::installed(None).iter().any(|f| f.model.id == id)
}
fn picture(text: &str) -> image::DynamicImage {
    let (b, _) = markup::to_pdf(text, false, 595.0, 842.0, 56.0).unwrap();
    let v = Pdfium::get().unwrap().open(b, None).unwrap();
    image::DynamicImage::ImageRgba8(v.render(0, 200.0).unwrap())
}
/// A page that is nothing but a picture.
fn scan(img: &image::DynamicImage) -> Doc {
    let mut d = Doc::blank();
    let mut c = std::io::Cursor::new(vec![]);
    img.write_to(&mut c, image::ImageFormat::Png).unwrap();
    let p = images::image_page(&mut d, c.get_ref(), Some([595.0, 842.0]), 0.0).unwrap();
    d.set_pages(&[p]).unwrap();
    d
}
fn recognise(d: &mut Doc, o: &Options, mode: OcrMode) -> Tally {
    let b = d.save().unwrap();
    ocr::searchable(d, &b, o, mode, &[], &[], &|_, _| {}).unwrap()
}
fn text(b: &[u8]) -> String {
    let v = Pdfium::get().unwrap().open(b.to_vec(), None).unwrap();
    v.text(0).unwrap().plain()
}
fn second(b: &[u8]) -> Option<String> {
    let t = tempfile::tempdir().unwrap();
    let f = t.path().join("a.pdf");
    std::fs::write(&f, b).unwrap();
    let o = std::process::Command::new("pdftotext")
        .args(["-enc", "UTF-8"])
        .arg(&f)
        .arg("-")
        .output()
        .ok()?;
    Some(
        String::from_utf8(o.stdout)
            .unwrap()
            .replace(['\u{202A}', '\u{202B}', '\u{202C}'], ""),
    )
}
fn typed(d: &mut Doc, at: Area, t: &str) {
    draw::add_text(d, 0, &at, t, 12.0, "#000000", false).unwrap();
}
fn hidden(d: &mut Doc, t: &str, at: (f32, f32)) {
    let mut c = draw::Canvas {
        ops: "3 Tr\n".into(),
        ..Default::default()
    };
    let font = lopdf::Dictionary::from_iter([
        ("Type", ff_pdf::doc::name("Font")),
        ("Subtype", ff_pdf::doc::name("Type1")),
        ("BaseFont", ff_pdf::doc::name("Helvetica")),
    ]);
    let n = add_named(&mut c.fonts, "F", lopdf::Object::Dictionary(font));
    c.ops += &format!("BT /{n} 12 Tf {} {} Td ({t}) Tj ET", at.0, 842.0 - at.1);
    let id = d.page_ids()[0];
    c.place(d, id, false).unwrap();
}

#[test]
fn a_typed_page_number_does_not_hide_the_scan_below_it() {
    let mut d = scan(&picture(WORDS));
    typed(
        &mut d,
        Area {
            x: 290.0,
            y: 800.0,
            w: 40.0,
            h: 20.0,
        },
        "17",
    );
    let before = d.save().unwrap();
    let t = recognise(&mut d, &english(), OcrMode::Missing);
    let b = d.save().unwrap();
    for s in [Some(text(&b)), second(&b)].into_iter().flatten() {
        assert!(s.contains("48213") && s.contains("river"), "{s}");
        assert_eq!(s.matches("17").count(), 1, "the number is not added again: {s}");
    }
    assert!(t.embedded >= 17 && t.recognised == t.embedded + t.duplicate, "{t:?}");
    let look = |b: &[u8]| {
        let v = Pdfium::get().unwrap().open(b.to_vec(), None).unwrap();
        v.render(0, 60.0).unwrap()
    };
    assert_eq!(look(&before), look(&b), "the page looks the same");
}

/// A web page of one sheet as a picture with 300 dots per inch.
fn drawn(html: &str) -> image::GrayImage {
    let (b, _) = markup::html_to_pdf(html.as_bytes(), Some([595.0, 842.0, 50.0]), Default::default()).unwrap();
    let v = Pdfium::get().unwrap().open(b, None).unwrap();
    image::DynamicImage::ImageRgba8(v.render(0, 300.0).unwrap()).to_luma8()
}

#[test]
fn a_full_scan_with_a_typed_footer_gives_every_word_exactly_once() {
    let first = ["Miriam", "Tomas", "Aiko", "Farid", "Greta", "Leon", "Nadia", "Oscar"];
    let last = ["Okafor", "Lindqvist", "Tanaka", "Haddad", "Vogel", "Marchetti"];
    // 44 lines of 12 words.
    let lines: Vec<String> = (0..44usize)
        .map(|i| {
            format!(
                "{} {} paid {}.{:02} euros for order {} on {} March 2026",
                first[i % 8],
                last[i % 6],
                214 + 37 * i,
                (i * 29 + 7) % 100,
                48_213 + 101 * i,
                i % 28 + 1
            )
        })
        .collect();
    let want: Vec<&str> = lines.iter().flat_map(|l| l.split(' ')).collect();
    assert_eq!(want.len(), 528);
    let body = lines.join("<br>");
    let img = drawn(&format!(
        "<body style='font-family:Liberation Serif;font-size:11pt;line-height:1.2'>{body}</body>"
    ));
    let mut d = scan(&img.into());
    let foot = Area {
        x: 240.0,
        y: 805.0,
        w: 150.0,
        h: 20.0,
    };
    typed(&mut d, foot, "Riverside Archive");
    let t = recognise(&mut d, &english(), OcrMode::Missing);
    assert_eq!((t.embedded, t.duplicate, t.omitted.len()), (528, 2, 0), "{t:?}");
    let b = d.save().unwrap();
    for s in [Some(text(&b)), second(&b)].into_iter().flatten() {
        let mut found: Vec<&str> = s.split_whitespace().collect();
        let mut all = want.clone();
        all.extend(["Riverside", "Archive"]);
        found.sort_unstable();
        all.sort_unstable();
        assert_eq!(found, all);
    }
}

#[test]
fn shaded_small_and_turned_print_on_one_page_is_read() {
    let mut img = drawn(
        "<body style='font-family:Liberation Sans;font-size:10pt'>
<p>The report about the river begins here and has an ordinary first line.</p>
<div style='background:#999999;padding:9pt'><p>Shaded box names Miriam Okafor and the amount of 1284.50 euros for the order 48213 in March</p><p>Another shaded line gives the number 88210 of the same archive</p></div>
<div style='background:#202020;color:#ffffff;padding:9pt'><p>Inverted banner asks for the contact office</p></div>
<p>Words between the boxes stay where they are.</p>
<p style='font-size:4.5pt'>Small print holds the reference QX 4471 and closes the page</p></body>",
    );
    // Notes run up the left edge and down the right edge.
    for (t, turn, x) in [
        ("Margin note about shelf 7731", 270, 60),
        ("Second note about drawer 5529", 90, 2330),
    ] {
        let n = drawn(&format!(
            "<body style='font-family:Liberation Sans;font-size:10pt'><p>{t}</p></body>"
        ));
        // Font metrics vary by platform. Centre the complete note in the same 800 by 90 strip.
        let (left, top, right, bottom) = n
            .enumerate_pixels()
            .filter(|(_, _, p)| p[0] < 180)
            .fold((n.width(), n.height(), 0, 0), |(l, t, r, b), (x, y, _)| {
                (l.min(x), t.min(y), r.max(x), b.max(y))
            });
        assert!(right > left && bottom > top && right - left < 780 && bottom - top < 80);
        let y = (top + bottom) / 2 - 45;
        let n = image::imageops::crop_imm(&n, left - 8, y, 800, 90).to_image();
        let n = if turn == 90 {
            image::imageops::rotate90(&n)
        } else {
            image::imageops::rotate270(&n)
        };
        image::imageops::replace(&mut img, &n, x, 1800);
    }
    let mut d = scan(&img.into());
    recognise(&mut d, &english(), OcrMode::Missing);
    let b = d.save().unwrap();
    let s = text(&b);
    for w in [
        "ordinary", "Okafor", "1284.50", "48213", "88210", "Inverted", "contact", "between", "4471", "closes", "shelf",
        "7731", "drawer", "5529",
    ] {
        assert_eq!(s.matches(w).count(), 1, "{w}: {s}");
    }
    let v = Pdfium::get().unwrap().open(b, None).unwrap();
    let t = v.text(0).unwrap();
    for (w, left) in [("shelf", true), ("drawer", false)] {
        // The letters stand above each other at the edge where they are seen.
        let a = &t.find(w, true, false)[0].0;
        let down = a.iter().map(|a| a.bottom()).fold(0.0, f32::max) - a.iter().map(|a| a.y).fold(f32::MAX, f32::min);
        assert!((a[0].x < 60.0) == left && down > 15.0, "{w}: {a:?}");
    }
}

#[test]
fn a_shadow_across_the_page_hides_no_words() {
    let mut img = picture(&[WORDS, WORDS, WORDS].join("\n\n")).to_luma8();
    let (w, h) = img.dimensions();
    for (x, y, p) in img.enumerate_pixels_mut() {
        let along = (x as f32 / w as f32 * 0.8 + y as f32 / h as f32 * 0.2 - 0.3).clamp(0.0, 0.5) * 2.0;
        p[0] = (f32::from(p[0]) * (1.0 - 0.6 * along)) as u8;
    }
    let r = ocr::read(&img.into(), &english(), None, 200.0).unwrap();
    let s = ocr::plain(&r);
    assert_eq!(s.matches("near the river bank").count(), 3, "{s}");
    assert_eq!(s.matches("quick brown fox").count(), 3, "{s}");
}

#[test]
fn a_small_scan_on_a_typed_page_is_read_and_the_typed_text_stays() {
    let mut d = Doc::open(
        &markup::to_pdf("Typed heading that stays as it is", false, 595.0, 842.0, 56.0)
            .unwrap()
            .0,
        None,
    )
    .unwrap();
    let mut c = std::io::Cursor::new(vec![]);
    picture(WORDS)
        .crop_imm(100, 100, 1450, 300)
        .write_to(&mut c, image::ImageFormat::Png)
        .unwrap();
    let at = Area {
        x: 40.0,
        y: 400.0,
        w: 500.0,
        h: 110.0,
    };
    draw::add_image(&mut d, 0, &at, c.get_ref(), 1.0).unwrap();
    let t = recognise(&mut d, &english(), OcrMode::Missing);
    let s = text(&d.save().unwrap());
    assert_eq!(
        (s.matches("heading").count(), s.matches("48213").count()),
        (1, 1),
        "{s}"
    );
    assert_eq!(t.duplicate, 0, "only the picture was read");
}

#[test]
fn recognising_again_never_doubles_the_layer() {
    let mut d = scan(&picture(WORDS));
    typed(
        &mut d,
        Area {
            x: 290.0,
            y: 800.0,
            w: 40.0,
            h: 20.0,
        },
        "17",
    );
    // Hidden text that has nothing to do with the scan, in the margin of a wider page.
    let first = recognise(&mut d, &english(), OcrMode::Missing);
    for mode in [OcrMode::Missing, OcrMode::Replace, OcrMode::Replace, OcrMode::Missing] {
        let t = recognise(&mut d, &english(), mode);
        assert_eq!(t.pages, usize::from(mode == OcrMode::Replace));
        let b = d.save().unwrap();
        for s in [Some(text(&b)), second(&b)].into_iter().flatten() {
            assert_eq!(
                (s.matches("48213").count(), s.matches("river").count()),
                (1, 1),
                "{mode:?}: {s}"
            );
        }
    }
    assert!(first.omitted.is_empty());
}

#[test]
fn hidden_text_away_from_the_scan_is_kept_when_it_is_read_again() {
    let mut d = Doc::blank();
    let id = pages::blank_page(&mut d, 595.0, 842.0, None).unwrap();
    d.set_pages(&[id]).unwrap();
    let mut c = std::io::Cursor::new(vec![]);
    picture(WORDS)
        .crop_imm(100, 100, 1450, 300)
        .write_to(&mut c, image::ImageFormat::Png)
        .unwrap();
    let at = Area {
        x: 40.0,
        y: 400.0,
        w: 500.0,
        h: 110.0,
    };
    draw::add_image(&mut d, 0, &at, c.get_ref(), 1.0).unwrap();
    typed(
        &mut d,
        Area {
            x: 40.0,
            y: 30.0,
            w: 200.0,
            h: 20.0,
        },
        "Real title",
    );
    hidden(&mut d, "accessible-note", (40.0, 700.0));
    hidden(&mut d, "outdated-layer", (60.0, 450.0));
    recognise(&mut d, &english(), OcrMode::Replace);
    let s = text(&d.save().unwrap());
    assert!(
        s.contains("accessible-note") && s.contains("48213") && !s.contains("outdated"),
        "{s}"
    );
}

#[test]
fn an_empty_result_leaves_the_earlier_layer_alone() {
    let mut d = scan(&image::DynamicImage::ImageLuma8(image::GrayImage::from_pixel(
        800,
        1100,
        image::Luma([255]),
    )));
    hidden(&mut d, "carefully typed", (100.0, 100.0));
    let t = recognise(&mut d, &english(), OcrMode::Replace);
    assert_eq!(t.recognised, 0);
    assert!(text(&d.save().unwrap()).contains("carefully typed"));
}

fn word(text: &str, x: f32, y: f32, w: f32) -> OcrWord {
    OcrWord {
        text: text.into(),
        area: Area { x, y, w, h: 16.0 },
        confidence: 90.0,
        line: y as u32,
        block: 1,
        space: true,
        turn: None,
    }
}
fn reviewed(words: Vec<OcrWord>) -> (Doc, Tally) {
    let mut d = scan(&picture(WORDS));
    let b = d.save().unwrap();
    let p = OcrPage {
        words,
        ..Default::default()
    };
    let t = ocr::searchable(&mut d, &b, &Options::default(), OcrMode::Missing, &[], &[p], &|_, _| {}).unwrap();
    (d, t)
}

#[test]
fn words_of_any_script_count_as_added_only_when_a_reader_finds_them() {
    let all = ["প্রধানমন্ত্রী", "العربية", "中文识别", "हिन्दी", "Ελληνικά", "ไทย"];
    let mut words: Vec<_> = all
        .iter()
        .enumerate()
        .map(|(i, w)| word(w, 60.0, 200.0 + 30.0 * i as f32, 90.0))
        .collect();
    let (mut d, t) = reviewed(words.clone());
    assert_eq!((t.recognised, t.embedded, t.omitted.len()), (6, 6, 0));
    let b = d.save().unwrap();
    for s in [Some(text(&b)), second(&b)].into_iter().flatten() {
        for w in all {
            assert!(s.contains(w), "{w}: {s}");
        }
    }
    // A word without a place on the page cannot be written, and that is said.
    words[0].area.w = 0.0;
    let (d, t) = reviewed(words);
    assert_eq!((t.recognised, t.embedded), (6, 5));
    assert_eq!(t.omitted.get("Bengali"), Some(&1), "{:?}", t.omitted);
    let said = d.warnings.iter().find(|w| w.code == "ocr-omitted").unwrap();
    assert!(said.detail.contains("Bengali"), "{}", said.detail);
}

#[test]
fn corrected_words_replace_what_the_engine_read() {
    let mut d = scan(&picture(WORDS));
    recognise(&mut d, &english(), OcrMode::Missing);
    let b = d.save().unwrap();
    let p = OcrPage {
        words: vec![word("Corrected", 60.0, 60.0, 80.0)],
        ..Default::default()
    };
    ocr::searchable(&mut d, &b, &english(), OcrMode::Missing, &[], &[p], &|_, _| {}).unwrap();
    let s = text(&d.save().unwrap());
    assert_eq!(s.trim(), "Corrected");
}

#[test]
fn sideways_scans_are_read_and_their_words_stay_where_they_are_seen() {
    if !has("osd") {
        return;
    }
    let long = format!("{WORDS}\n\n").repeat(6);
    let upright = picture(&long);
    for (turn, img) in [
        (90, upright.rotate270()),
        (180, upright.rotate180()),
        (270, upright.rotate90()),
    ] {
        let mut d = Doc::blank();
        let mut c = std::io::Cursor::new(vec![]);
        img.write_to(&mut c, image::ImageFormat::Png).unwrap();
        let size = if turn == 180 { [595.0, 842.0] } else { [842.0, 595.0] };
        let p = images::image_page(&mut d, c.get_ref(), Some(size), 0.0).unwrap();
        d.set_pages(&[p]).unwrap();
        let o = Options {
            detect: true,
            ..english()
        };
        // Turned back by hand must give the same as turned back by detection.
        let b = d.save().unwrap();
        let mut by_hand = Doc::open(&b, None).unwrap();
        recognise(&mut d, &o, OcrMode::Missing);
        let choice = OcrChoice {
            pages: "1".into(),
            languages: vec![],
            turn: Some(turn),
        };
        ocr::searchable(
            &mut by_hand,
            &b,
            &english(),
            OcrMode::Missing,
            &[choice],
            &[],
            &|_, _| {},
        )
        .unwrap();
        for d in [&mut d, &mut by_hand] {
            let b = d.save().unwrap();
            let v = Pdfium::get().unwrap().open(b.clone(), None).unwrap();
            let t = v.text(0).unwrap();
            let s = t.plain();
            assert!(s.matches("48213").count() >= 5, "{turn}: {s}");
            // The first line is at the edge where the top of the text is.
            let a = t.find("quick", true, false)[0].0[0];
            match turn {
                90 => assert!(a.x < 100.0 && a.y > 400.0, "{a:?}"),
                180 => assert!(a.y > 740.0 && a.x > 400.0, "{a:?}"),
                _ => assert!(a.x > 740.0 && a.y < 200.0, "{a:?}"),
            }
        }
    }
}

#[test]
fn the_direction_of_a_page_is_only_told_when_its_letters_say_so() {
    if !has("osd") {
        return;
    }
    let page = picture(&format!("{WORDS}\n\n").repeat(6));
    assert_eq!(ocr::direction(&page), Some(0));
    assert_eq!(ocr::direction(&page.rotate90()), Some(270));
    assert_eq!(ocr::direction(&page.rotate180()), Some(180));
    assert_eq!(ocr::direction(&image::DynamicImage::new_luma8(1200, 1600)), None);
}

#[test]
fn two_languages_on_one_page_are_both_found() {
    if !has("ben") {
        return;
    }
    let src = "The invoice was paid in Dublin yesterday.\n\nবাংলাদেশের রাজধানী ঢাকা একটি বড় শহর।";
    let mut d = scan(&picture(src));
    let o = Options {
        languages: vec!["ben".into(), "eng".into()],
        ..Default::default()
    };
    let t = recognise(&mut d, &o, OcrMode::Missing);
    let b = d.save().unwrap();
    for s in [Some(text(&b)), second(&b)].into_iter().flatten() {
        assert!(s.contains("Dublin") && s.contains("রাজধানী"), "{s}");
    }
    assert_eq!(t.embedded + t.duplicate, t.recognised, "{t:?}");
}

#[test]
fn a_language_that_is_missing_is_named_and_nothing_else_is_used() {
    let img = picture(WORDS);
    for (languages, profile, wanted) in [
        (vec!["eng", "xyz"], OcrProfile::Any, "ocr-xyz"),
        (vec!["eng"], OcrProfile::Own, "ocr-eng (own)"),
    ] {
        let o = Options {
            languages: languages.into_iter().map(String::from).collect(),
            profile,
            ..Default::default()
        };
        match ocr::read(&img, &o, None, 300.0) {
            Err(FfError::PackMissing { pack }) => assert_eq!(pack, wanted),
            r => panic!("{r:?}"),
        }
    }
    let o = Options {
        languages: vec!["../eng".into()],
        ..Default::default()
    };
    assert!(matches!(
        ocr::read(&img, &o, None, 300.0),
        Err(FfError::InvalidRequest { .. })
    ));
}

// ---- adding and removing models ----

fn system(id: &str) -> PathBuf {
    engines::tessdata()[0].join(format!("{id}.traineddata"))
}
fn add(root: &Path, p: &Path) -> ff_core::AddedModel {
    models::add(root, &[p.to_path_buf()], &|_, _| {}).unwrap().remove(0)
}

#[test]
fn models_are_tried_before_they_are_kept_and_can_be_removed() {
    let t = tempfile::tempdir().unwrap();
    // Spaces and letters outside ASCII in every part of the path.
    let (from, root) = (t.path().join("Модели (neu)"), t.path().join("daten für Ü/languages"));
    std::fs::create_dir_all(from.join("script")).unwrap();
    let good = from.join("my-model.traineddata");
    // One byte more than the published file, so it counts as somebody's own.
    let mut b = std::fs::read(system("eng")).unwrap();
    b.push(b'\n');
    std::fs::write(&good, &b).unwrap();
    let a = add(&root, &good);
    assert_eq!(
        (a.error.clone(), a.id.as_deref(), a.tier),
        (None, Some("my-model"), Some(Tier::Own)),
        "{a:?}"
    );
    assert!(!a.published && !a.replaced && add(&root, &good).replaced);
    let o = Options {
        languages: vec!["my-model".into()],
        models: Some(root.clone()),
        ..Default::default()
    };
    let r = ocr::read(&picture(WORDS), &o, None, 200.0).unwrap();
    assert!(ocr::plain(&r).contains("48213"));

    // Damaged files change nothing, not even when they carry the name of a good one.
    let cut = &b[..b.len() / 2];
    let zeros = {
        let mut z = b.clone();
        let n = z.len();
        z[200..n - 100].fill(0);
        z
    };
    for bad in [&b"not a model"[..], &[], cut, &zeros] {
        std::fs::write(&good, bad).unwrap();
        let a = add(&root, &good);
        assert!(a.error.is_some(), "{} bytes", bad.len());
    }
    assert!(ocr::read(&picture(WORDS), &o, None, 200.0).is_ok());
    assert!(std::fs::read_dir(&root)
        .unwrap()
        .flatten()
        .all(|e| !e.file_name().to_string_lossy().starts_with('.')));

    models::remove(&root, "my-model", Tier::Own).unwrap();
    assert!(models::remove(&root, "my-model", Tier::Own).is_err());
    assert!(models::remove(&root, "../../my-model", Tier::Own).is_err());
    assert!(system("eng").exists(), "models of the system are never touched");
}

#[test]
fn a_published_file_is_known_by_its_content_and_kept_with_its_kind() {
    let known = ff_core::languages::find("eng").unwrap();
    let b = std::fs::read(system("eng")).unwrap();
    let Some(f) = known.files.iter().find(|f| f.bytes == b.len() as u64) else {
        return;
    };
    let t = tempfile::tempdir().unwrap();
    let (from, root) = (t.path().join("copy (1).traineddata"), t.path().join("languages"));
    std::fs::write(&from, &b).unwrap();
    let a = add(&root, &from);
    assert!(a.error.is_none() && a.published, "{a:?}");
    assert_eq!((a.id.as_deref(), a.tier), (Some("eng"), Some(f.tier)));
    let kept = root.join(f.tier.folder()).join("eng.traineddata");
    assert!(kept.exists());
    assert!(models::check(Some(&root), &|_, _| {})
        .iter()
        .all(|m| m.problem.is_empty()));

    // The same name with one changed byte is a bad copy, both when adding and when checking.
    let mut c = b.clone();
    let n = c.len() / 2;
    c[n] ^= 1;
    let changed = t.path().join("eng.traineddata");
    std::fs::write(&changed, &c).unwrap();
    assert!(matches!(add(&root, &changed).error, Some(FfError::Damaged { .. })));
    std::fs::write(&kept, &c).unwrap();
    let r = models::check(Some(&root), &|_, _| {});
    assert_eq!(r.iter().find(|m| m.ours).unwrap().problem, "changed");
}

#[test]
fn a_folder_is_added_as_a_whole_and_bad_files_do_not_stop_the_good_ones() {
    let t = tempfile::tempdir().unwrap();
    let (from, root) = (t.path().join("bundle/fast"), t.path().join("languages"));
    std::fs::create_dir_all(from.join("script")).unwrap();
    let mut b = std::fs::read(system("eng")).unwrap();
    b.push(0);
    std::fs::write(from.join("one.traineddata"), &b).unwrap();
    std::fs::write(from.join("script/Two.traineddata"), &b).unwrap();
    std::fs::write(from.join("bad.traineddata"), b"x").unwrap();
    std::fs::write(from.join("readme.txt"), b"x").unwrap();
    let r = models::add(&root, &[t.path().join("bundle")], &|_, _| {}).unwrap();
    let ok: Vec<_> = r
        .iter()
        .filter(|a| a.error.is_none())
        .filter_map(|a| a.id.clone())
        .collect();
    assert_eq!((r.len(), ok), (3, vec!["one".to_owned(), "script/Two".to_owned()]));
    let ready = models::ready(Some(&root));
    assert!(ready.contains(&"script/Two".to_owned()) && !ready.contains(&"osd".to_owned()));
    let l = models::languages(Some(&root));
    assert!(l.models.iter().any(|m| m.id == "one") && !l.engine.is_empty());
    assert!(models::add(&root, &[t.path().join("nothing")], &|_, _| {}).is_err());
}

/// The installer's own English must not hide the languages of the system's engine.
#[test]
fn the_folders_of_the_system_are_found_beside_the_bundled_engine() {
    let near = Path::new("/usr/share/tesseract-ocr/5/tessdata");
    if near.is_dir() {
        assert!(engines::tessdata()
            .iter()
            .any(|d| d.canonicalize().unwrap() == near.canonicalize().unwrap()));
    }
}
