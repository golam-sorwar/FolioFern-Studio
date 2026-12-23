//! Edits compared as pictures, drawn by PDFium and by Poppler: only what was meant to change may change.
use ff_core::*;
use ff_pdf::{inspect, reflow, Doc, Pdfium};
use image::{GrayImage, RgbaImage};
use std::process::Command;

const MADE: [(&str, &[u8]); 4] = [
    ("writer", include_bytes!("made/writer.pdf")),
    ("browser", include_bytes!("made/browser.pdf")),
    ("typeset", include_bytes!("made/typeset.pdf")),
    ("report", include_bytes!("made/report.pdf")),
];
const DPI: f32 = 144.0;

fn open(b: &[u8]) -> Doc {
    static ONCE: std::sync::Once = std::sync::Once::new();
    ONCE.call_once(|| std::env::set_var("FF_NO_SYSTEM_FONTS", "1"));
    Doc::open(b, None).unwrap()
}
fn request<'a>(b: &'a TextBlock, text: &'a str) -> reflow::Request<'a> {
    reflow::Request {
        page: 0,
        block: b.index,
        linked: &[],
        old: &b.text,
        text,
        styles: &[],
        align: None,
        leading: None,
        area: None,
        substitute: false,
        push: false,
        fit: TextFit::Wrap,
        next: None,
    }
}
fn blocks(d: &Doc) -> Vec<TextBlock> {
    inspect::page_content(d, 0).unwrap().blocks
}
fn pdfium(b: &[u8]) -> RgbaImage {
    Pdfium::get()
        .unwrap()
        .open(b.to_vec(), None)
        .unwrap()
        .render(0, DPI)
        .unwrap()
}
/// The first page as Poppler draws it, or None where it is not installed.
fn poppler(b: &[u8], name: &str) -> Option<GrayImage> {
    let dir = tempfile::tempdir().unwrap();
    let (f, out) = (dir.path().join(format!("{name}.pdf")), dir.path().join("p"));
    std::fs::write(&f, b).unwrap();
    let ran = Command::new("pdftoppm")
        .args(["-r", "144", "-f", "1", "-l", "1", "-singlefile", "-png"])
        .arg(&f)
        .arg(&out)
        .status()
        .ok()?;
    assert!(ran.success());
    Some(image::open(out.with_extension("png")).unwrap().to_luma8())
}
fn words(b: &[u8]) -> Option<String> {
    let dir = tempfile::tempdir().unwrap();
    let f = dir.path().join("t.pdf");
    std::fs::write(&f, b).unwrap();
    let out = Command::new("pdftotext")
        .args(["-enc", "UTF-8", "-l", "1", "-raw"])
        .arg(&f)
        .arg("-")
        .output()
        .ok()?;
    Some(
        String::from_utf8_lossy(&out.stdout)
            .split_whitespace()
            .collect::<Vec<_>>()
            .join(" "),
    )
}
/// Pixels outside an area, given in points, that differ visibly.
fn outside(a: &GrayImage, b: &GrayImage, area: Area) -> usize {
    assert_eq!(a.dimensions(), b.dimensions());
    let k = DPI / 72.0;
    let (l, t, r, u) = (area.x * k, area.y * k, (area.x + area.w) * k, (area.y + area.h) * k);
    a.enumerate_pixels()
        .filter(|(x, y, p)| {
            let (x, y) = (*x as f32, *y as f32);
            let within = x >= l - 3.0 && x <= r + 3.0 && y >= t - 3.0 && y <= u + 3.0;
            !within && p.0[0].abs_diff(b.get_pixel(x as u32, y as u32).0[0]) > 40
        })
        .count()
}
fn grey(i: &RgbaImage) -> GrayImage {
    image::DynamicImage::ImageRgba8(i.clone()).to_luma8()
}

/// The commonest edit of all: one letter in the middle of a paragraph becomes another one of the same document.
#[test]
fn one_letter_changes_and_nothing_else_does() {
    for (name, src) in MADE {
        let (was, was2) = (pdfium(src), poppler(src, name));
        let all = blocks(&open(src));
        // Justified lines differ in their spacing, which is not a change of look.
        let fonts = |t: &TextBlock| {
            let mut v: Vec<_> = t
                .spans
                .iter()
                .map(|s| (s.font.clone(), s.size, s.colour.clone()))
                .collect();
            v.dedup();
            v
        };
        let mut tried = 0;
        for b in all
            .iter()
            .filter(|b| b.blocked.is_empty() && b.text.contains(['e', 'a']))
        {
            let mut d = open(src);
            let (from, to) = if b.text.contains('e') { ("e", "a") } else { ("a", "e") };
            let text = b.text.replacen(from, to, 1);
            let Ok(draft) = reflow::edit_text(&mut d, &request(b, &text)) else {
                // A small subset may lack the letter; then the edit is refused instead of changing the font.
                assert_eq!(blocks(&open(src))[b.index].text, b.text);
                continue;
            };
            tried += 1;
            assert!(
                draft.missing.is_empty() && draft.warnings.is_empty(),
                "{name}: {draft:?}"
            );
            let made = d.save().unwrap();
            let again = blocks(&open(&made));
            assert_eq!(again.len(), all.len(), "{name}");
            assert_eq!(again[b.index].text, text);
            assert_eq!(fonts(&again[b.index]), fonts(b), "{name}: the look stays");
            for (x, y) in all.iter().zip(&again).filter(|(x, _)| x.index != b.index) {
                assert_eq!(x.text, y.text);
            }
            assert_eq!(
                outside(&grey(&was), &grey(&pdfium(&made)), draft.changed),
                0,
                "{name} b{}",
                b.index
            );
            if let Some(was2) = &was2 {
                assert_eq!(
                    outside(was2, &poppler(&made, name).unwrap(), draft.changed),
                    0,
                    "{name} b{}",
                    b.index
                );
                let said = words(&made).unwrap();
                assert!(
                    text.split_whitespace().all(|w| w.contains('-') || said.contains(w)),
                    "{name}: {text}\n{said}"
                );
            }
        }
        assert!(tried > 2, "{name}: {tried}");
    }
}

/// Opening a paragraph and leaving it again must not write a single different byte.
#[test]
fn an_unchanged_paragraph_changes_no_byte() {
    for (name, src) in MADE {
        let before = open(src).save().unwrap();
        for b in blocks(&open(src)).iter().filter(|b| b.blocked.is_empty()) {
            let mut d = open(src);
            reflow::edit_text(&mut d, &request(b, &b.text)).unwrap();
            assert!(d.save().unwrap() == before, "{name} b{}", b.index);
        }
    }
}

/// Repeated edits, saves and reopenings end at the page they started from.
#[test]
fn ten_rounds_there_and_back_keep_the_page() {
    for (name, src) in MADE {
        let was = grey(&pdfium(src));
        let b = blocks(&open(src))
            .into_iter()
            .filter(|b| b.blocked.is_empty() && b.text.contains(' '))
            .max_by_key(|b| b.text.len())
            .unwrap();
        // In the last line, so that no word has to move to another one.
        let at = b.text.char_indices().rfind(|c| c.1.is_alphabetic()).unwrap().0;
        let mut more = b.text.clone();
        more.insert(at, b.text[at..].chars().next().unwrap());
        let mut bytes = src.to_vec();
        let (mut size, mut first) = (0, 0);
        for round in 0..10 {
            for text in [&more, &b.text] {
                let mut d = open(&bytes);
                let now = blocks(&d).into_iter().find(|x| x.index == b.index).unwrap();
                reflow::edit_text(&mut d, &request(&now, text)).unwrap();
                bytes = d.save().unwrap();
            }
            if round == 0 {
                size = bytes.len();
                first = outside(&was, &grey(&pdfium(&bytes)), Area::default());
            }
        }
        assert!(
            bytes.len() < size + size / 20 + 2000,
            "{name}: {size} grew to {}",
            bytes.len()
        );
        // Rounding may shift a letter by a hundredth of a point once, but never further.
        assert!(first < 8, "{name}: {first}");
        assert_eq!(outside(&was, &grey(&pdfium(&bytes)), Area::default()), first, "{name}");
    }
}

/// The places given for the caret are where the letters stand.
#[test]
fn the_caret_stands_between_the_letters() {
    for (name, src) in MADE {
        for b in blocks(&open(src)).iter().filter(|b| b.blocked.is_empty()) {
            let t = reflow::edit_text(&mut open(src), &request(b, &b.text)).unwrap();
            assert_eq!(t.lines.first().map(|l| l.from), Some(0), "{name}");
            assert_eq!(t.lines.last().unwrap().to, b.text.encode_utf16().count(), "{name}");
            for l in &t.lines {
                assert_eq!(l.chars.len(), l.to - l.from, "{name}");
                assert!(
                    l.chars.windows(2).all(|w| w[1][0] >= w[0][0] - 0.5),
                    "{name}: in reading order"
                );
                let end = l.chars.iter().fold(0.0f32, |a, c| a.max(c[1]));
                assert!(
                    l.x >= b.area.x - 1.0 && l.x + end <= b.area.x + b.area.w + 6.0,
                    "{name}: {l:?} {:?}",
                    b.area
                );
            }
        }
    }
}

/// Fonts often lack the table that names their letters; the embedded program still knows them.
#[test]
fn a_font_without_a_character_map_stays_editable() {
    use lopdf::{Dictionary, Object, Stream};
    use rustybuzz::ttf_parser::Face;
    let ttf = include_bytes!("../../../assets/fonts/LiberationSerif-Italic.ttf");
    let face = Face::parse(ttf, 0).unwrap();
    let hex = |t: &str| {
        t.chars()
            .map(|c| format!("{:04X}", face.glyph_index(c).unwrap().0))
            .collect::<String>()
    };
    let n = |s: &str| Object::Name(s.into());
    let mut d = Doc::blank();
    let p = ff_pdf::pages::blank_page(&mut d, 300.0, 200.0, None).unwrap();
    d.set_pages(&[p]).unwrap();
    let file = d.d.add_object(Stream::new(Dictionary::new(), ttf.to_vec()));
    let desc = d.d.add_object(Dictionary::from_iter([
        ("Type", n("FontDescriptor")),
        ("FontName", n("ABCDEF+Unknown")),
        ("Flags", 4.into()),
        ("FontFile2", file.into()),
    ]));
    let wide = (0..face.number_of_glyphs())
        .map(|g| {
            (face.glyph_hor_advance(rustybuzz::ttf_parser::GlyphId(g)).unwrap_or(0) as f32 * 1000.0 / 2048.0).into()
        })
        .collect::<Vec<Object>>();
    let cid = d.d.add_object(Dictionary::from_iter([
        ("Type", n("Font")),
        ("Subtype", n("CIDFontType2")),
        ("BaseFont", n("ABCDEF+Unknown")),
        (
            "CIDSystemInfo",
            Dictionary::from_iter([("Supplement", Object::Integer(0))]).into(),
        ),
        ("CIDToGIDMap", n("Identity")),
        ("FontDescriptor", desc.into()),
        ("W", Object::Array(vec![0.into(), Object::Array(wide)])),
    ]));
    let font = d.d.add_object(Dictionary::from_iter([
        ("Type", n("Font")),
        ("Subtype", n("Type0")),
        ("BaseFont", n("ABCDEF+Unknown")),
        ("Encoding", n("Identity-H")),
        ("DescendantFonts", Object::Array(vec![cid.into()])),
    ]));
    let text = format!("BT /F1 18 Tf 20 100 Td <{}> Tj ET", hex("Élan in the valley"));
    let s = d.d.add_object(Stream::new(Dictionary::new(), text.into_bytes()));
    let page = d.d.get_object_mut(p).unwrap().as_dict_mut().unwrap();
    page.set("Contents", s);
    let fonts = Dictionary::from_iter([("F1", Object::Reference(font))]);
    page.set(
        "Resources",
        Dictionary::from_iter([("Font", Object::Dictionary(fonts))]),
    );
    let src = d.save().unwrap();
    let b = &blocks(&open(&src))[0];
    assert_eq!((b.text.as_str(), b.blocked.as_str()), ("Élan in the valley", ""));
    // Letters the page never used come from the same embedded font.
    let mut d = open(&src);
    let t = reflow::edit_text(&mut d, &request(b, "Élan über the quay")).unwrap();
    assert!(t.missing.is_empty());
    let made = d.save().unwrap();
    let b = &blocks(&open(&made))[0];
    assert_eq!(b.text, "Élan über the quay");
    assert_eq!(b.spans.len(), 1);
    let drawn = grey(&pdfium(&made));
    assert!(drawn.pixels().filter(|p| p.0[0] < 100).count() > 500);
}

/// Arabic and Hebrew: read in the right order, joined shapes from the page itself, and nothing else moves.
#[test]
fn text_that_reads_from_the_right_is_edited_in_place() {
    let src: &[u8] = include_bytes!("made/arabic.pdf");
    let all = blocks(&open(src));
    let find = |t: &str| {
        all.iter()
            .find(|b| b.text.contains(t))
            .unwrap_or_else(|| panic!("{t}: {all:#?}"))
    };
    assert!(find("مسح الوادي السنوي").text.starts_with("مسح"));
    let phone = find("Fern Hill");
    assert_eq!(
        phone.text,
        "اتصل بمكتب Fern Hill على الرقم 555-0100 للحصول على البيانات الكاملة."
    );
    assert_eq!(phone.align, TextAlign::Right);
    assert!(find("הסקר").text.contains("(2024)"));
    find("The word سلام means peace in Arabic.");

    let was = grey(&pdfium(src));
    for (from, to) in [
        ("مسح الوادي السنوي", "مسح السنوي الوادي"),
        ("2024", "2025"),
        ("הסקר השנתי", "השנתי הסקר"),
        ("سلام", "سالم"),
    ] {
        let b = find(from);
        let mut d = open(src);
        let text = b.text.replacen(from, to, 1);
        let t = reflow::edit_text(&mut d, &request(b, &text)).unwrap_or_else(|e| panic!("{to}: {e:?}"));
        assert!(t.missing.is_empty(), "{to}: the page has all these shapes");
        let made = d.save().unwrap();
        assert_eq!(blocks(&open(&made))[b.index].text, text);
        assert_eq!(outside(&was, &grey(&pdfium(&made)), t.changed), 0, "{to}");
        // The caret runs from the right.
        let l = &t.lines[0];
        if b.align == TextAlign::Right {
            assert!(
                l.chars[0][1] < l.chars[0][0] && l.chars[3][0] < l.chars[0][0],
                "{:?}",
                l.chars
            );
        }
        if from == "سلام" {
            // The joined pair is gone from the page now, so it could only come back from a font.
            continue;
        }
        // And back again.
        let mut d = open(&made);
        let now = &blocks(&d)[b.index];
        reflow::edit_text(&mut d, &request(now, &b.text)).unwrap();
        let back = d.save().unwrap();
        let places = |src: &[u8]| {
            let b = &blocks(&open(src))[b.index];
            let t = reflow::edit_text(&mut open(src), &request(b, &b.text)).unwrap();
            t.lines
                .iter()
                .flat_map(|l| l.chars.iter().map(|c| l.x + c[0]).collect::<Vec<_>>())
                .collect::<Vec<f32>>()
        };
        let far = places(src)
            .iter()
            .zip(places(&back))
            .fold(0.0f32, |m, (a, b)| m.max((a - b).abs()));
        assert!(far < 0.05, "{to}: letters come back to their places, not {far} away");
    }
    // A shape the page does not have needs a font that somebody agreed to.
    let b = find("مسح الوادي السنوي");
    let e = reflow::edit_text(&mut open(src), &request(b, "مسح الغابة السنوي")).unwrap_err();
    assert!(matches!(e, FfError::UnsupportedFont { .. }), "{e:?}");
}

/// The edits people make most, on one page with mixed styles, accents, a photograph, a table and turned text.
#[test]
fn everyday_corrections_keep_everything_around_them() {
    let src: &[u8] = include_bytes!("made/letter.pdf");
    let all = blocks(&open(src));
    let (was, was2) = (pdfium(src), poppler(src, "letter"));
    for (find, from, to) in [
        ("12 Mill Lane", "12 Mill Lane", "12 Mill Lane, Fern Hill, Galway"),
        ("annual survey", "every team records", "every team also records"),
        ("annual survey", "annual survey", "annual annual survey"),
        ("Zoë", "Zoë Müller", "José Müller"),
        ("Morning", "Morning over the valley", "Morning over the oval valley"),
        ("Draft for", "review board", "board"),
        ("640 mm", "640", "460"),
    ] {
        let b = all
            .iter()
            .find(|b| b.text.contains(find))
            .unwrap_or_else(|| panic!("{find}: {all:#?}"));
        let text = b.text.replace(from, to);
        let mut d = open(src);
        let t = reflow::edit_text(&mut d, &request(b, &text)).unwrap_or_else(|e| panic!("{to}: {e:?}"));
        assert!(t.missing.is_empty() && t.warnings.is_empty(), "{to}: {t:?}");
        let made = d.save().unwrap();
        assert_eq!(
            outside(&grey(&was), &grey(&pdfium(&made)), t.changed),
            0,
            "{to}: PDFium"
        );
        if let Some(w) = &was2 {
            assert_eq!(
                outside(w, &poppler(&made, "after").unwrap(), t.changed),
                0,
                "{to}: Poppler"
            );
        }
        let now = blocks(&open(&made));
        assert_eq!(now.len(), all.len(), "{to}");
        for (o, n) in all.iter().zip(&now) {
            if o.index == b.index {
                assert_eq!(n.text, text);
                // The same runs in the same looks, apart from their length.
                let looks = |b: &TextBlock| {
                    let mut v: Vec<_> = b
                        .spans
                        .iter()
                        .map(|s| (s.font.clone(), s.size, s.colour.clone(), s.bold, s.italic))
                        .collect();
                    v.dedup();
                    v
                };
                assert_eq!(looks(n), looks(o), "{to}");
                assert_eq!((n.align, n.angle.round()), (o.align, o.angle.round()), "{to}");
            } else {
                assert_eq!((&n.text, n.area), (&o.text, o.area), "{to}");
            }
        }
        if find == "12 Mill Lane" {
            assert!(
                t.changed.x + t.changed.w < 173.0,
                "a longer address stays in its box: {:?}",
                t.changed
            );
        }
        if let Some(w) = words(&made) {
            let flat = |s: &str| s.split_whitespace().collect::<Vec<_>>().join(" ");
            assert!(w.contains(&flat(to)), "{to}: not found in “{w}”");
        }
    }
}

/// Two pages that paint the very same stream: changing one must leave the other as it was.
#[test]
fn a_page_that_shares_its_content_is_changed_alone() {
    let mut d = Doc::blank();
    let a = ff_pdf::pages::blank_page(&mut d, 300.0, 200.0, None).unwrap();
    let b = ff_pdf::pages::blank_page(&mut d, 300.0, 200.0, None).unwrap();
    d.set_pages(&[a, b]).unwrap();
    use lopdf::{Dictionary, Object, Stream};
    let name = |n: &str| Object::Name(n.as_bytes().to_vec());
    let font = d.d.add_object(Dictionary::from_iter([
        ("Type", name("Font")),
        ("Subtype", name("Type1")),
        ("BaseFont", name("Helvetica")),
    ]));
    let c = d.d.add_object(Stream::new(
        Dictionary::new(),
        b"BT /F1 14 Tf 30 120 Td (Invoice for March) Tj 0 -40 Td (Second line) Tj ET".to_vec(),
    ));
    let res = d.d.add_object(Dictionary::from_iter([(
        "Font",
        Object::Dictionary(Dictionary::from_iter([("F1", Object::Reference(font))])),
    )]));
    for p in [a, b] {
        let p = d.d.get_object_mut(p).unwrap().as_dict_mut().unwrap();
        p.set("Contents", c);
        p.set("Resources", res);
    }
    let src = d.save().unwrap();
    let page = |b: &[u8], i: usize| {
        let v = Pdfium::get().unwrap().open(b.to_vec(), None).unwrap();
        grey(&v.render(i, DPI).unwrap())
    };
    let mut d = open(&src);
    let b = blocks(&d)[0].clone();
    reflow::edit_text(&mut d, &request(&b, &b.text.replace("March", "April"))).unwrap();
    let made = d.save().unwrap();
    assert!(page(&made, 1) == page(&src, 1), "the second page is untouched");
    assert!(page(&made, 0) != page(&src, 0));
    let text = |i| inspect::page_content(&open(&made), i).unwrap().blocks[0].text.clone();
    assert!(text(0).starts_with("Invoice for April") && text(1).starts_with("Invoice for March"));
}
