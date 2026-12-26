//! Continuing a paragraph on the next page, where a person chose to.
use ff_core::*;
use ff_pdf::{doc::name, inspect, pages, reflow, Doc, Pdfium};
use image::RgbaImage;
use lopdf::{Dictionary, Object};

const LONG: &str =
    "The harbour committee met on the third of May to look at the new lamps and at the money that is left for them.";
/// Lines in the middle of an A4 page; `space` colours them through a named colour space.
fn page(d: &mut Doc, lines: &[(f64, &str)], space: Option<lopdf::ObjectId>) -> lopdf::ObjectId {
    let p = pages::blank_page(d, 595.0, 842.0, None).unwrap();
    let mut font = Dictionary::new();
    for (k, v) in [
        ("Type", "Font"),
        ("Subtype", "Type1"),
        ("BaseFont", "Helvetica"),
        ("Encoding", "WinAnsiEncoding"),
    ] {
        font.set(k, name(v));
    }
    let font = d.d.add_object(font);
    let f = d.add_resource(p, "Font", "Fb", font.into()).unwrap();
    let ink = match space {
        Some(s) => format!(
            "/{} cs 0.6 0.1 0.1 sc",
            d.add_resource(p, "ColorSpace", "Ink", s.into()).unwrap()
        ),
        None => "0 g".into(),
    };
    let text: String = lines
        .iter()
        .map(|(y, t)| format!("BT {ink} /{f} 12 Tf 72 {y} Td ({t}) Tj ET\n"))
        .collect();
    d.set_page_content(p, text.into_bytes()).unwrap();
    p
}
/// The result must not depend on the fonts of the computer, nor on which test runs first.
fn only_bundled_fonts() {
    static ONCE: std::sync::Once = std::sync::Once::new();
    ONCE.call_once(|| std::env::set_var("FF_NO_SYSTEM_FONTS", "1"));
}
fn document(second: &[(f64, &str)], coloured: bool) -> Doc {
    only_bundled_fonts();
    let mut d = Doc::blank();
    let rgb = d.d.add_object(Object::Array(vec![name("CalRGB"), {
        let mut c = Dictionary::new();
        c.set("WhitePoint", Object::Array(vec![0.9505.into(), 1.into(), 1.089.into()]));
        c.into()
    }]));
    let first = page(
        &mut d,
        &[
            (740.0, "Minutes"),
            (
                90.0,
                "The harbour committee met on the third of May to look at the new lamps and at",
            ),
            (76.0, "the money that is left for them."),
            (40.0, "1"),
        ],
        coloured.then_some(rgb),
    );
    let next = page(&mut d, second, None);
    let last = page(&mut d, &[(700.0, "Nothing here changes.")], None);
    d.set_pages(&[first, next, last]).unwrap();
    Doc::open(&d.save().unwrap(), None).unwrap()
}
const FOLLOWING: &[(f64, &str)] = &[
    (
        760.0,
        "are to be paid from the fund for storms, which was hardly needed at all in the last",
    ),
    (746.0, "winter."),
    (712.0, "The next meeting is in June."),
    (40.0, "2"),
];
fn blocks(d: &Doc, p: usize) -> Vec<TextBlock> {
    inspect::page_content(d, p).unwrap().blocks
}
fn block(d: &Doc, p: usize, find: &str) -> TextBlock {
    let v = blocks(d, p);
    let seen: Vec<String> = v.iter().map(|b| b.text.clone()).collect();
    v.into_iter()
        .find(|b| b.text.contains(find))
        .unwrap_or_else(|| panic!("no “{find}” in {seen:?}"))
}
fn target(d: &Doc, find: &str, join: bool) -> NextPage {
    let b = block(d, 1, find);
    NextPage {
        block: Some(b.index),
        old: b.text,
        join,
    }
}
fn write(d: &mut Doc, b: &TextBlock, text: &str, styles: &[TextStyle], next: Option<&NextPage>) -> Result<TextDraft> {
    reflow::edit_text(
        d,
        &reflow::Request {
            page: 0,
            block: b.index,
            linked: &[],
            old: &b.text,
            text,
            styles,
            align: None,
            leading: None,
            area: None,
            substitute: false,
            push: true,
            fit: TextFit::Wrap,
            next,
        },
    )
}
fn picture(b: &[u8], p: usize) -> RgbaImage {
    Pdfium::get()
        .unwrap()
        .open(b.to_vec(), None)
        .unwrap()
        .render(p, 72.0)
        .unwrap()
}
fn same_rows(a: &RgbaImage, b: &RgbaImage, from: u32, to: u32) -> bool {
    (from..to).all(|y| (0..a.width()).all(|x| a.get_pixel(x, y) == b.get_pixel(x, y)))
}
/// What a document holds and shows, however its objects are numbered.
fn whole(d: &mut Doc) -> (usize, Vec<Vec<u8>>, Vec<RgbaImage>) {
    let b = d.save().unwrap();
    let d = Doc::open(&b, None).unwrap();
    let ids = d.page_ids();
    let streams = ids.iter().map(|p| d.page_content(*p).unwrap()).collect();
    let seen = (0..ids.len()).map(|p| picture(&b, p)).collect();
    (d.d.objects.len(), streams, seen)
}
/// The words of a page as Poppler reads them.
fn read(b: &[u8], p: usize) -> String {
    let dir = tempfile::tempdir().unwrap();
    let f = dir.path().join("a.pdf");
    std::fs::write(&f, b).unwrap();
    let n = (p + 1).to_string();
    let o = std::process::Command::new("pdftotext")
        .args(["-f", &n, "-l", &n, f.to_str().unwrap(), "-"])
        .output()
        .unwrap();
    String::from_utf8_lossy(&o.stdout)
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
}
fn longer() -> String {
    format!("{LONG} Every lamp was tried for a week before anybody was asked to sign. The lamps with the longest life cost more at first but need nobody on a ladder in January. All of them")
}

#[test]
fn a_paragraph_goes_on_in_the_first_paragraph_of_the_next_page() {
    let mut d = document(FOLLOWING, false);
    let before = d.save().unwrap();
    let b = block(&d, 0, "harbour");
    let next = target(&d, "are to be paid", true);
    let t = write(&mut d, &b, &longer(), &[], Some(&next)).unwrap();
    let sent = t.carried.unwrap();
    assert!(sent.page == 1 && sent.lines >= 1 && t.over == sent.lines, "{sent:?}");
    // The caret has a place for every letter that stayed, and for none that left.
    assert!(t.lines.last().unwrap().to < longer().len());
    let after = d.save().unwrap();
    let (one, two) = (read(&after, 0), read(&after, 1));
    let whole = format!("{one} {two}");
    assert!(
        one.starts_with("Minutes The harbour committee") && one.ends_with('1'),
        "{one}"
    );
    assert!(
        !one.contains("All of them") && two.contains("All of them are to be paid from the fund"),
        "{two}"
    );
    assert!(whole.replace(" 1 ", " ").contains(&longer()), "{whole}");
    assert!(two.ends_with("The next meeting is in June. 2"), "{two}");
    // The heading, the page number and the last page stay as they were.
    assert!(same_rows(&picture(&before, 0), &picture(&after, 0), 0, 700));
    assert!(same_rows(&picture(&before, 0), &picture(&after, 0), 785, 842));
    assert!(same_rows(&picture(&before, 1), &picture(&after, 1), 785, 842));
    assert_eq!(picture(&before, 2), picture(&after, 2));
}

#[test]
fn lines_with_their_own_look_stand_above_a_chosen_paragraph() {
    let mut d = document(FOLLOWING, true);
    let before = d.save().unwrap();
    let was = whole(&mut d);
    let b = block(&d, 0, "harbour");
    let text = longer();
    let at = text.find("nobody on a ladder").unwrap();
    let style = TextStyle {
        from: at,
        to: text.len(),
        underline: Some(true),
        ..Default::default()
    };
    // The other paragraph is black, so the red words can’t become part of it.
    let next = target(&d, "are to be paid", true);
    let e = write(&mut d, &b, &text, &[], Some(&next)).unwrap_err();
    assert!(
        matches!(&e, FfError::UnsupportedEdit { detail } if detail.contains("look different")),
        "{e:?}"
    );
    assert!(whole(&mut d) == was, "a refused change left something behind");
    let y = |d: &Doc, f: &str| block(d, 1, f).area.y;
    let gap = y(&d, "The next") - y(&d, "are to be");
    let next = target(&d, "are to be paid", false);
    let t = write(&mut d, &b, &text, &[style], Some(&next)).unwrap();
    let after = d.save().unwrap();
    let d = Doc::open(&after, None).unwrap();
    let sent = block(&d, 1, "All of them");
    assert_eq!(sent.lines, t.carried.unwrap().lines);
    let old = block(&Doc::open(&before, None).unwrap(), 0, "harbour");
    assert_eq!(sent.spans[0].colour, old.spans[0].colour);
    assert!(sent.spans.iter().any(|s| s.underline), "{:?}", sent.spans);
    // What follows keeps its distances and stands below.
    assert!(y(&d, "are to be") > sent.area.y + sent.area.h - 4.0);
    assert!((y(&d, "The next") - y(&d, "are to be") - gap).abs() < 0.1);
    let red = |i: &RgbaImage| i.pixels().filter(|p| p[0] > 120 && p[1] < 90 && p[2] < 90).count();
    assert!(red(&picture(&before, 1)) == 0 && red(&picture(&after, 1)) > 100);
    assert_eq!(picture(&before, 2), picture(&after, 2));
}

#[test]
fn an_empty_page_takes_the_lines_where_text_begins() {
    let mut d = document(&[], false);
    let b = block(&d, 0, "harbour");
    let next = NextPage {
        block: None,
        old: String::new(),
        join: false,
    };
    let t = write(&mut d, &b, &longer(), &[], Some(&next)).unwrap();
    let d = Doc::open(&d.save().unwrap(), None).unwrap();
    let v = blocks(&d, 1);
    assert!(v.len() == 1 && v[0].lines == t.carried.unwrap().lines, "{v:?}");
    assert!((v[0].area.y - block(&d, 0, "Minutes").area.y).abs() < 4.0);
}

#[test]
fn text_that_can_not_go_on_changes_neither_page() {
    let full: Vec<(f64, String)> = (0..54)
        .map(|i| (780.0 - 14.0 * i as f64, format!("Line {i} fills this page.")))
        .collect();
    let full: Vec<(f64, &str)> = full.iter().map(|l| (l.0, l.1.as_str())).collect();
    for join in [true, false] {
        let mut d = document(&full, false);
        let before = whole(&mut d);
        let b = block(&d, 0, "harbour");
        let next = target(&d, "Line 0", join);
        let e = write(&mut d, &b, &longer(), &[], Some(&next)).unwrap_err();
        assert!(
            matches!(&e, FfError::UnsupportedEdit { detail } if detail.contains("no room")),
            "{e:?}"
        );
        assert!(whole(&mut d) == before);
    }
    // A paragraph with another one below it, a changed neighbour, and the last page.
    let mut d = document(FOLLOWING, false);
    let next = target(&d, "are to be paid", true);
    let b = block(&d, 0, "harbour");
    let changed = NextPage {
        old: "Something else".into(),
        ..next.clone()
    };
    assert!(write(&mut d, &b, &longer(), &[], Some(&changed)).is_err());
    let mut two = Doc::blank();
    let p = page(
        &mut two,
        &[
            (200.0, "A first paragraph that others follow."),
            (180.0, "- one"),
            (160.0, "- two"),
        ],
        None,
    );
    let q = page(&mut two, FOLLOWING, None);
    two.set_pages(&[p, q]).unwrap();
    let b = block(&two, 0, "A first");
    let next = target(&two, "are to be paid", true);
    let e = write(&mut two, &b, &longer(), &[], Some(&next)).unwrap_err();
    assert!(
        matches!(&e, FfError::UnsupportedEdit { detail } if detail.contains("follows")),
        "{e:?}"
    );
}

#[test]
fn lines_without_room_are_counted_and_stay_until_somebody_chooses() {
    let mut d = document(FOLLOWING, false);
    let b = block(&d, 0, "harbour");
    let t = write(&mut d, &b, LONG, &[], None).unwrap();
    assert!(t.over == 0 && t.carried.is_none());
    let t = write(&mut d, &b, &longer(), &[], None).unwrap();
    assert!(t.over >= 1 && t.carried.is_none());
    assert!(read(&d.save().unwrap(), 0).contains("All of them"));
    // Asking to go on changes nothing on the next page while everything fits.
    let mut d = document(FOLLOWING, false);
    let next = target(&d, "are to be paid", true);
    let second = picture(&d.save().unwrap(), 1);
    let t = write(&mut d, &b, &LONG.replace("May", "June"), &[], Some(&next)).unwrap();
    assert!(t.carried.is_none());
    assert_eq!(picture(&d.save().unwrap(), 1), second);
}

/// Embedded fonts of files from other programs work on the next page as well.
#[test]
fn letters_of_embedded_fonts_arrive_on_the_next_page() {
    only_bundled_fonts();
    let mut tried = vec![];
    for (n, b) in [
        ("writer", &include_bytes!("made/writer.pdf")[..]),
        ("browser", include_bytes!("made/browser.pdf")),
        ("typeset", include_bytes!("made/typeset.pdf")),
        ("report", include_bytes!("made/report.pdf")),
        ("letter", include_bytes!("made/letter.pdf")),
    ] {
        let mut d = Doc::open(b, None).unwrap();
        let mut all = d.page_ids()[..1].to_vec();
        all.extend(d.absorb(Doc::open(b, None).unwrap()).unwrap().into_iter().take(1));
        d.set_pages(&all).unwrap();
        let start = d.save().unwrap();
        let first = blocks(&d, 1).into_iter().find(|b| b.blocked.is_empty()).unwrap();
        let next = NextPage {
            block: Some(first.index),
            old: first.text.clone(),
            join: false,
        };
        for b in blocks(&d, 0).iter().filter(|b| b.blocked.is_empty()) {
            // Words it already has, so that no letter is missing, and just enough of them to need the next page.
            for times in 2..40 {
                let mut d = Doc::open(&start, None).unwrap();
                let text = vec![b.text.as_str(); times].join(" ");
                let Ok(t) = write(&mut d, b, &text, &[], Some(&next)) else {
                    assert!(whole(&mut d) == whole(&mut Doc::open(&start, None).unwrap()), "{n}");
                    break;
                };
                let Some(c) = t.carried else { continue };
                tried.push(n);
                let after = d.save().unwrap();
                let words = |s: &str| s.chars().filter(|c| c.is_alphanumeric()).count();
                let (was, now): (usize, usize) = (
                    (0..2).map(|p| words(&read(&start, p))).sum(),
                    (0..2).map(|p| words(&read(&after, p))).sum(),
                );
                assert_eq!(now - was, words(&text) - words(&b.text), "{n}: {} lines", c.lines);
                if let Ok(to) = std::env::var("FF_KEEP") {
                    std::fs::write(format!("{to}/{n}-{}.pdf", b.index), &after).unwrap();
                }
                break;
            }
        }
    }
    println!("{tried:?}");
    assert!(tried.len() >= 3, "{tried:?}");
}
