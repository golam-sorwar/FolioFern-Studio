//! The hidden text of scans, read back by two independent readers.
use ff_core::Area;
use ff_pdf::{
    layer::{Layer, Run},
    pages, walk, Doc, Pdfium,
};

fn run(text: &str, x: f32, y: f32, w: f32, rtl: bool) -> Run {
    Run {
        text: text.into(),
        area: Area { x, y, w, h: 14.0 },
        rtl,
        turn: 0,
        space: true,
    }
}
fn made(runs: &[Run], prepare: impl Fn(&mut Doc)) -> Vec<u8> {
    let mut d = Doc::blank();
    let id = pages::blank_page(&mut d, 595.0, 842.0, None).unwrap();
    d.set_pages(&[id]).unwrap();
    prepare(&mut d);
    let mut l = Layer::default();
    assert!(l.add(&mut d, id, runs).unwrap().iter().all(|b| *b));
    l.finish(&mut d).unwrap();
    d.save().unwrap()
}
fn pdfium(b: &[u8]) -> ff_pdf::render::PageText {
    Pdfium::get().unwrap().open(b.to_vec(), None).unwrap().text(0).unwrap()
}
/// The second reader, where it is installed.
fn poppler(b: &[u8]) -> Option<String> {
    let t = tempfile::tempdir().unwrap();
    let f = t.path().join("a.pdf");
    std::fs::write(&f, b).unwrap();
    let o = std::process::Command::new("pdftotext")
        .args(["-enc", "UTF-8"])
        .arg(&f)
        .arg("-")
        .output()
        .ok()?;
    // Marks of direction are not part of the text.
    let s = String::from_utf8(o.stdout).unwrap();
    Some(s.replace(['\u{202A}', '\u{202B}', '\u{202C}'], ""))
}

#[test]
fn every_script_is_searchable_without_a_font_that_covers_it() {
    // One line each: words in reading order, and whether the line runs from right to left.
    let lines: [(&[&str], bool); 9] = [
        (&["Rechnung", "für", "Zürich"], false),
        (&["বাংলাদেশের", "প্রধানমন্ত্রী", "ঢাকায়"], false),
        (&["क्षेत्र", "हिन्दी", "विद्यार्थी"], false),
        (&["مرحبا", "بالعالم", "العربي"], true),
        (&["שלום", "עולם", "עברית"], true),
        (&["中文識別", "文本", "测试"], false),
        (&["ภาษาไทย", "ทดสอบ"], false),
        (&["𐍈𐌿𐍂𐌲", "𠀋𠮷"], false),
        (&["Größe", "e\u{301}tude"], false),
    ];
    let mut runs = vec![];
    for (i, (words, rtl)) in lines.iter().enumerate() {
        for (k, w) in words.iter().enumerate() {
            let at = if *rtl {
                400.0 - 95.0 * k as f32
            } else {
                60.0 + 95.0 * k as f32
            };
            runs.push(run(w, at, 60.0 + 40.0 * i as f32, 90.0, *rtl));
        }
    }
    let b = made(&runs, |_| {});
    let t = pdfium(&b);
    let (plain, second) = (t.plain(), poppler(&b));
    for (words, _) in lines {
        let want = words.join(" ");
        assert!(plain.contains(&want), "first reader: {want}\n{plain}");
        if let Some(s) = &second {
            assert!(s.contains(&want), "second reader: {want}\n{s}");
        }
    }
    // A word is found where it is seen.
    for r in &runs {
        let hits = t.find(&r.text, true, false);
        let a = hits.first().unwrap_or_else(|| panic!("{} is not found", r.text)).0[0];
        assert!(
            (a.x - r.area.x).abs() < 1.5 && (a.y - r.area.y).abs() < 1.5 && (a.w - r.area.w).abs() < 3.0,
            "{}: {a:?} {:?}",
            r.text,
            r.area
        );
    }
}

#[test]
fn turned_and_cropped_pages_keep_their_words_in_place() {
    for turn in [90, 180, 270] {
        let runs = [
            run("প্রথম", 60.0, 80.0, 70.0, false),
            run("العربية", 60.0, 120.0, 70.0, true),
        ];
        let b = made(&runs, |d| {
            pages::rotate(d, &[0], turn).unwrap();
            let id = d.page_ids()[0];
            d.dict_mut(id)
                .unwrap()
                .set("CropBox", ff_pdf::doc::rect([30.0, 40.0, 560.0, 800.0]));
        });
        let t = pdfium(&b);
        for r in &runs {
            let a = t.find(&r.text, true, false)[0].0[0];
            assert!(
                (a.x - 60.0).abs() < 1.5 && (a.y - r.area.y).abs() < 1.5,
                "{turn}: {a:?}"
            );
            assert!(poppler(&b).is_none_or(|s| s.contains(&r.text)), "{turn}: {}", r.text);
        }
    }
}

#[test]
fn text_that_reads_downwards_or_upside_down_is_found_where_it_stands() {
    for turn in [90, 180, 270] {
        let (w, h) = if turn == 180 { (120.0, 14.0) } else { (14.0, 120.0) };
        let area = Area {
            x: 200.0,
            y: 300.0,
            w,
            h,
        };
        let r = Run {
            text: "縦書きの文章".into(),
            area,
            rtl: false,
            turn,
            space: true,
        };
        let b = made(&[r], |_| {});
        let t = pdfium(&b);
        let first = t.chars.iter().find(|c| c.0 == '縦').unwrap().1;
        let last = t.chars.iter().find(|c| c.0 == '章').unwrap().1;
        assert!(
            t.plain().replace(['\n', ' '], "").contains("縦書きの文章"),
            "{turn}: {}",
            t.plain()
        );
        match turn {
            90 => assert!(first.y < last.y && (first.y - 300.0).abs() < 2.0),
            180 => assert!(first.x > last.x && (first.right() - 320.0).abs() < 2.0),
            _ => assert!(first.y > last.y && (first.bottom() - 420.0).abs() < 2.0),
        }
        assert!(poppler(&b).is_none_or(|s| s.contains("縦書きの文章")), "{turn}");
    }
}

#[test]
fn hidden_text_is_invisible_and_reads_back_through_the_editor() {
    let b = made(&[run("ক্ষমতা", 60.0, 80.0, 70.0, false)], |_| {});
    let v = Pdfium::get().unwrap().open(b.clone(), None).unwrap();
    assert!(v.render(0, 72.0).unwrap().pixels().all(|p| p.0 == [255; 4]));
    let d = Doc::open(&b, None).unwrap();
    let c = walk::walk(&d, d.page_ids()[0]).unwrap();
    let t: String = c
        .shows
        .iter()
        .flat_map(|s| &s.glyphs)
        .map(|g| g.text.as_str())
        .collect();
    assert_eq!((t.trim(), c.shows[0].mode), ("ক্ষমতা", 3));
}

#[test]
fn words_that_cannot_be_written_are_reported() {
    let mut d = Doc::blank();
    let id = pages::blank_page(&mut d, 595.0, 842.0, None).unwrap();
    d.set_pages(&[id]).unwrap();
    let mut l = Layer::default();
    let ok = l
        .add(
            &mut d,
            id,
            &[
                run("ok", 60.0, 80.0, 70.0, false),
                run("\u{1}", 60.0, 80.0, 70.0, false),
                run("flat", 60.0, 80.0, 0.0, false),
            ],
        )
        .unwrap();
    assert_eq!(ok, [true, false, false]);
}
