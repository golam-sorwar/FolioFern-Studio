//! Rewriting and arranging what is already on a page. The files in `made` come from four different producers.
use ff_core::*;
use ff_pdf::{inspect, object, reflow, Doc, Pdfium};
use image::RgbaImage;
use lopdf::{Dictionary, Object, Stream};

const MADE: [(&str, &[u8]); 4] = [
    ("writer", include_bytes!("made/writer.pdf")),
    ("browser", include_bytes!("made/browser.pdf")),
    ("typeset", include_bytes!("made/typeset.pdf")),
    ("report", include_bytes!("made/report.pdf")),
];
/// The result must not depend on the fonts of the computer, nor on which test runs first.
fn only_bundled_fonts() {
    static ONCE: std::sync::Once = std::sync::Once::new();
    ONCE.call_once(|| std::env::set_var("FF_NO_SYSTEM_FONTS", "1"));
}
fn made(n: &str) -> Doc {
    only_bundled_fonts();
    Doc::open(MADE.iter().find(|m| m.0 == n).unwrap().1, None).unwrap()
}
fn block(d: &Doc, find: &str) -> TextBlock {
    let c = inspect::page_content(d, 0).unwrap();
    c.blocks
        .into_iter()
        .find(|b| b.text.contains(find))
        .unwrap_or_else(|| panic!("no “{find}”"))
}
struct Ask<'a> {
    styles: &'a [TextStyle],
    align: Option<TextAlign>,
    leading: Option<f32>,
    area: Option<Area>,
    substitute: bool,
    push: bool,
    fit: ff_core::TextFit,
}
const PLAIN: Ask = Ask {
    styles: &[],
    align: None,
    leading: None,
    area: None,
    substitute: false,
    push: true,
    fit: ff_core::TextFit::Wrap,
};
fn write(d: &mut Doc, b: &TextBlock, text: &str, a: &Ask) -> Result<()> {
    reflow::edit_text(
        d,
        &reflow::Request {
            page: 0,
            block: b.index,
            linked: &[],
            old: &b.text,
            text,
            styles: a.styles,
            align: a.align,
            leading: a.leading,
            area: a.area,
            substitute: a.substitute,
            push: a.push,
            fit: a.fit,
            next: None,
        },
    )
    .map(|_| ())
}
fn swap(d: &mut Doc, find: &str, with: &str, a: &Ask) -> TextBlock {
    let b = block(d, find);
    write(d, &b, &b.text.replace(find, with), a).unwrap();
    // What was written must survive saving and reading again.
    *d = Doc::open(&d.save().unwrap(), None).unwrap();
    block(d, with)
}
fn picture(d: &mut Doc) -> RgbaImage {
    Pdfium::get()
        .unwrap()
        .open(d.save().unwrap(), None)
        .unwrap()
        .render(0, 72.0)
        .unwrap()
}
fn plain(d: &mut Doc) -> String {
    let t = Pdfium::get()
        .unwrap()
        .open(d.save().unwrap(), None)
        .unwrap()
        .text(0)
        .unwrap()
        .plain();
    t.split_whitespace().collect::<Vec<_>>().join(" ")
}
/// Rows of pixels, from the top, that are exactly the same in both pictures.
fn same_rows(a: &RgbaImage, b: &RgbaImage, from: u32, to: u32) -> bool {
    a.dimensions() == b.dimensions()
        && (from..to).all(|y| (0..a.width()).all(|x| a.get_pixel(x, y) == b.get_pixel(x, y)))
}
fn fonts(d: &Doc) -> Vec<String> {
    let mut v: Vec<String> = inspect::page_content(d, 0)
        .unwrap()
        .blocks
        .into_iter()
        .flat_map(|b| b.spans.into_iter().map(|s| s.font))
        .collect();
    v.sort();
    v.dedup();
    v
}
fn style(from: usize, to: usize) -> TextStyle {
    TextStyle {
        from,
        to,
        ..Default::default()
    }
}
fn thing(kind: ObjectKind, index: usize, area: Area) -> ObjectRef {
    ObjectRef { kind, index, area }
}

#[test]
fn paragraphs_are_recognised() {
    for (n, lines) in [("writer", 4), ("browser", 4), ("typeset", 8), ("report", 4)] {
        let b = block(&made(n), "The efficient officer");
        assert_eq!((b.lines, b.blocked.as_str()), (lines, ""), "{n}");
        assert!(b.text.contains("office will offer first coffee"), "{n}: {}", b.text);
        if n != "report" {
            assert_eq!(b.align, TextAlign::Justify, "{n}");
        }
        assert_eq!(b.spans.last().unwrap().to, b.text.encode_utf16().count());
    }
    let d = made("browser");
    let c = inspect::page_content(&d, 0).unwrap();
    // Cells of a table stay apart.
    for cell in ["North ridge", "214", "River path", "98", "Needs repair"] {
        assert!(c.blocks.iter().any(|b| b.text == cell), "{cell}");
    }
    let b = block(&d, "Room 12");
    let look = |w: &str| {
        let at = b.text.find(w).unwrap();
        b.spans.iter().find(|s| s.from <= at && at < s.to).unwrap().clone()
    };
    assert!(look("Room 12").bold && look("twenty-five").italic && !look("officer").bold);
    assert!(look("confirmation").underline && look("confirmation").colour == "#0000ee");
}

#[test]
fn rewriting_keeps_fonts_and_the_rest_of_the_page() {
    for (n, _) in MADE {
        let mut d = made(n);
        let (was, faces, words) = (picture(&mut d), fonts(&d), plain(&mut d));
        let top = block(&d, "The efficient officer").area.y as u32;
        // Every new character already exists in the document's own font.
        let b = swap(&mut d, "at the front desk", "at the other office desk", &PLAIN);
        assert_eq!(fonts(&d), faces, "{n}: no other font may appear");
        assert!(d.warnings.is_empty(), "{n}");
        let now = picture(&mut d);
        assert!(same_rows(&was, &now, 0, top - 2), "{n}: what stands above changed");
        let end = (b.area.y + b.area.h) as u32 + 3;
        assert!(
            same_rows(&was, &now, end, was.height()),
            "{n}: what stands below changed"
        );
        assert_eq!(
            plain(&mut d),
            words.replacen("at the front desk", "at the other office desk", 1),
            "{n}"
        );
    }
}

#[test]
fn an_edit_and_its_reverse_give_the_same_page() {
    for (n, _) in MADE {
        let mut d = made(n);
        let words = |d: &mut Doc| {
            Pdfium::get()
                .unwrap()
                .open(d.save().unwrap(), None)
                .unwrap()
                .text(0)
                .unwrap()
                .words()
        };
        let was = words(&mut d);
        swap(&mut d, "arrives before nine", "arrives before ten", &PLAIN);
        assert!(words(&mut d) != was, "{n}");
        swap(&mut d, "arrives before ten", "arrives before nine", &PLAIN);
        let now = words(&mut d);
        assert_eq!(was.len(), now.len(), "{n}");
        // Producers round positions in their own ways, so a hair's breadth is allowed.
        for (a, b) in was.iter().zip(&now) {
            let off = (a.area.x - b.area.x).abs().max((a.area.y - b.area.y).abs());
            assert!(a.text == b.text && off < 0.4, "{n}: {a:?} {b:?}");
        }
    }
}

#[test]
fn a_longer_paragraph_moves_what_follows() {
    for (n, next) in [
        ("writer", "Second paragraph"),
        ("browser", "Second paragraph"),
        ("typeset", "First point"),
    ] {
        let mut d = made(n);
        let (a, z) = (block(&d, "The efficient officer"), block(&d, next));
        let longer = "in the evening. The office will also be open on the first two days of the week that comes after";
        let at = a.text.find("in the evening").unwrap();
        let text = format!("{}{longer}{}", &a.text[..at], &a.text[at + "in the evening".len()..]);
        write(&mut d, &a, &text, &PLAIN).unwrap();
        let (a2, z2) = (block(&d, "The efficient officer"), block(&d, next));
        let grown = (a2.lines - a.lines) as f32 * a.leading;
        assert!(grown > 0.0, "{n}");
        assert!(
            (z2.area.y - z.area.y - grown).abs() < 0.2,
            "{n}: {} {}",
            z2.area.y - z.area.y,
            grown
        );
        // Without that wish nothing else moves, and the overlap is reported.
        let mut d = made(n);
        write(&mut d, &a, &text, &Ask { push: false, ..PLAIN }).unwrap();
        assert!((block(&d, next).area.y - z.area.y).abs() < 0.01, "{n}");
        assert!(d.warnings.iter().any(|w| w.code == "text-overflow"), "{n}");
    }
}

#[test]
fn drawn_list_markers_move_with_their_items() {
    let mut d = made("browser");
    let marks = |d: &Doc| -> Vec<f32> {
        let c = inspect::page_content(d, 0).unwrap();
        let x = c
            .blocks
            .iter()
            .find(|b| b.text.starts_with("Second point"))
            .unwrap()
            .area
            .x;
        c.shapes
            .iter()
            .filter(|s| s.area.w < 6.0 && s.area.h < 6.0 && s.area.x < x)
            .map(|s| s.area.y)
            .collect()
    };
    let (was, item) = (marks(&d), block(&d, "Third point").area.y);
    assert_eq!(was.len(), 3);
    let b = block(&d, "First point");
    write(&mut d, &b, &format!("{} and that the list continues with one more remark at the end that needs another line in the list so that the points below it are moved down", b.text), &PLAIN).unwrap();
    let by = block(&d, "Third point").area.y - item;
    assert!(by > 5.0);
    let now = marks(&d);
    assert!((now[0] - was[0]).abs() < 0.01, "the first marker stays");
    assert!(
        was[1..].iter().zip(&now[1..]).all(|(a, b)| (b - a - by).abs() < 0.05),
        "{was:?} {now:?} {by}"
    );
}

#[test]
fn looks_change_only_where_asked() {
    let mut d = made("browser");
    let b = block(&d, "Second paragraph");
    let at = b.text.find("rainfall").unwrap();
    let styles = [
        TextStyle {
            bold: Some(true),
            colour: Some("#c02020".into()),
            ..style(at, at + 8)
        },
        TextStyle {
            size: Some(16.0),
            underline: Some(true),
            ..style(0, 6)
        },
    ];
    write(
        &mut d,
        &b,
        &b.text,
        &Ask {
            styles: &styles,
            ..PLAIN
        },
    )
    .unwrap();
    let n = block(&d, "Second paragraph");
    assert_eq!(n.text, b.text);
    let of = |i: usize| n.spans.iter().find(|s| s.from <= i && i < s.to).unwrap();
    assert!(of(at).bold && of(at).colour == "#c02020" && of(at).to - of(at).from == 8);
    // The bold face comes from the document itself, where the heading uses it.
    assert!(of(at).font.contains("LiberationSerif-Bold"), "{}", of(at).font);
    assert!((of(0).size - 16.0).abs() < 0.05 && of(0).underline);
    assert!(!of(at + 9).bold && !of(at + 9).underline);
}

#[test]
fn alignment_width_and_spacing() {
    let mut d = made("browser");
    let b = block(&d, "Second paragraph");
    let area = Area { w: 300.0, ..b.area };
    let ask = Ask {
        align: Some(TextAlign::Centre),
        leading: Some(20.0),
        area: Some(area),
        ..PLAIN
    };
    write(&mut d, &b, &b.text, &ask).unwrap();
    let n = block(&d, "Second paragraph");
    assert_eq!(n.align, TextAlign::Centre);
    assert!(
        n.area.w <= 300.5 && n.lines > b.lines && (n.leading - 20.0).abs() < 0.1,
        "{n:?}"
    );
}

#[test]
fn missing_characters_are_never_dropped() {
    // This very font comes with the application, so nothing is replaced and nothing has to be approved.
    let mut d = made("browser");
    let b = block(&d, "Second paragraph");
    write(&mut d, &b, &b.text.replace("rainfall", "ŽÆ§ rainfall"), &PLAIN).unwrap();
    let n = block(&d, "Second paragraph");
    assert!(n.text.contains("ŽÆ§ rainfall") && n.spans.iter().all(|s| s.font.contains("LiberationSerif")));

    // This one does not.
    let mut d = made("typeset");
    let b = block(&d, "Second point");
    let text = b.text.replacen("Second point", "ŽÆ§ Second point", 1);
    let was = d.save().unwrap();
    assert!(matches!(
        write(&mut d, &b, &text, &PLAIN),
        Err(FfError::UnsupportedFont { .. })
    ));
    assert_eq!(d.save().unwrap(), was, "a refused edit leaves the document as it was");
    write(
        &mut d,
        &b,
        &text,
        &Ask {
            substitute: true,
            ..PLAIN
        },
    )
    .unwrap();
    assert!(plain(&mut d).contains("ŽÆ§"));
    // Not in any included font: refused rather than shown as empty boxes.
    let b = block(&d, "ŽÆ§");
    let t = b.text.replace("ŽÆ§", "\u{13000}");
    assert!(write(
        &mut d,
        &b,
        &t,
        &Ask {
            substitute: true,
            ..PLAIN
        }
    )
    .is_err());
}

#[test]
fn links_follow_their_words() {
    let mut d = made("browser");
    let link = |d: &Doc| {
        inspect::page_content(d, 0)
            .unwrap()
            .annotations
            .into_iter()
            .find(|a| a.kind.to_lowercase() == "link")
    };
    let words = |d: &mut Doc| {
        let v = Pdfium::get()
            .unwrap()
            .open(d.save().unwrap(), None)
            .unwrap()
            .text(0)
            .unwrap();
        v.find("confirmation letter", true, false)[0].0[0]
    };
    let near = |a: Area, b: Area| (a.x - b.x).abs() < 3.0 && (a.y - b.y).abs() < 4.0 && (a.w - b.w).abs() < 4.0;
    let Some(l) = link(&d) else {
        // Comments of this kind may not be listed; the rectangles are then read directly.
        let rects = |d: &Doc| -> Vec<Vec<f64>> {
            d.d.objects
                .values()
                .filter_map(|o| o.as_dict().ok())
                .filter(|o| o.get(b"Subtype").and_then(|s| s.as_name()).is_ok_and(|s| s == b"Link"))
                .map(|o| d.numbers(o.get(b"Rect").unwrap()))
                .collect()
        };
        let was = rects(&d);
        swap(&mut d, "a printed copy", "a copy", &PLAIN);
        let now = rects(&d);
        assert!(!was.is_empty() && was.len() == now.len() && was != now);
        let w = words(&mut d);
        assert!(
            now.iter()
                .any(|r| (r[0] as f32 - w.x).abs() < 3.0 && ((r[2] - r[0]) as f32 - w.w).abs() < 4.0),
            "{now:?} {w:?}"
        );
        return;
    };
    assert!(near(l.area, words(&mut d)));
    swap(&mut d, "a printed copy", "a copy", &PLAIN);
    assert!(near(link(&d).unwrap().area, words(&mut d)));
}

/// A page with this content, an own font resource and an optional group.
fn hand(content: &str, rotate: i64, group: Option<&str>) -> Doc {
    only_bundled_fonts();
    let mut d = Doc::blank();
    let p = ff_pdf::pages::blank_page(&mut d, 400.0, 400.0, None).unwrap();
    d.set_pages(&[p]).unwrap();
    let f = d.d.add_object(Dictionary::from_iter([
        ("Type", Object::Name("Font".into())),
        ("Subtype", Object::Name("Type1".into())),
        ("BaseFont", Object::Name("Helvetica".into())),
        ("Encoding", Object::Name("WinAnsiEncoding".into())),
    ]));
    let mut res = Dictionary::from_iter([(
        "Font",
        Object::Dictionary(Dictionary::from_iter([("F1", Object::Reference(f))])),
    )]);
    if let Some(g) = group {
        let s = Dictionary::from_iter([
            ("Type", Object::Name("XObject".into())),
            ("Subtype", Object::Name("Form".into())),
            ("BBox", Object::Array(vec![0.into(), 0.into(), 200.into(), 100.into()])),
            ("Resources", Object::Dictionary(res.clone())),
        ]);
        let x = d.d.add_object(Stream::new(s, g.as_bytes().to_vec()));
        res.set("XObject", Dictionary::from_iter([("G1", Object::Reference(x))]));
    }
    let s =
        d.d.add_object(Stream::new(Dictionary::new(), content.as_bytes().to_vec()));
    let page = d.d.get_object_mut(p).unwrap().as_dict_mut().unwrap();
    page.set("Contents", s);
    page.set("Resources", res);
    page.set("Rotate", rotate);
    Doc::open(&d.save().unwrap(), None).unwrap()
}

#[test]
fn line_operators_keep_later_lines_in_place() {
    // The quote operators also move to the next line, and the second one sets spacing for what follows.
    let mut d = hand(
        "BT /F1 12 Tf 14 TL 50 300 Td (First line of three) Tj (Second line of three) ' 1 0.5 (Third line of three) \" 0 -40 Td (Far below) Tj ET 50 100 80 20 re f",
        0,
        None,
    );
    let c = inspect::page_content(&d, 0).unwrap();
    assert_eq!(c.blocks.len(), 2);
    let was = picture(&mut d);
    swap(&mut d, "First line", "Changed line", &PLAIN);
    let now = picture(&mut d);
    assert_eq!(
        plain(&mut d),
        "Changed line of three Second line of three Third line of three Far below"
    );
    assert!(same_rows(&was, &now, 106, 400), "later lines moved");
}

#[test]
fn turned_pages_and_turned_text() {
    for turn in [0, 90, 180, 270] {
        let mut d = hand(
            "BT /F1 12 Tf 50 300 Td (A line on a turned page) Tj ET BT 0 1 -1 0 200 60 Tm (Upright label) Tj ET",
            turn,
            None,
        );
        // Font and size carry over between text sections.
        swap(&mut d, "Upright label", "Upright title", &PLAIN);
        let b = swap(&mut d, "a turned", "this turned", &PLAIN);
        assert!(plain(&mut d).contains("A line on this turned page"), "{turn}");
        assert!(
            (b.angle.rem_euclid(360.0) - turn as f32).abs() < 0.5,
            "{turn}: {}",
            b.angle
        );
        // Moving follows the direction seen on screen.
        let r = thing(ObjectKind::Text, b.index, b.area);
        let to = Area {
            x: b.area.x + 20.0,
            y: b.area.y + 30.0,
            ..b.area
        };
        object::change(
            &mut d,
            0,
            &[r],
            &object::Change {
                to: Some(to),
                ..Default::default()
            },
        )
        .unwrap();
        let n = block(&d, "this turned");
        assert!((n.area.x - to.x).abs() < 0.1 && (n.area.y - to.y).abs() < 0.1, "{turn}");
    }
}

/// What an independent program makes of a document.
fn outside(program: &str, args: &[&str], pdf: &[u8]) -> String {
    let t = tempfile::tempdir().unwrap();
    std::fs::write(t.path().join("a.pdf"), pdf).unwrap();
    let o = std::process::Command::new(program)
        .args(args)
        .current_dir(t.path())
        .output()
        .unwrap_or_else(|e| panic!("{program}: {e}"));
    assert!(o.status.success(), "{program}: {}", String::from_utf8_lossy(&o.stderr));
    String::from_utf8(o.stdout).unwrap()
}
const EAST: [&str; 5] = [
    "請求書 Invoice 2048",
    "数量 Quantity 12",
    "合計 Total 4300 円",
    "한국어 확인 OK",
    "发票 Ref 77",
];
/// A turned page whose lines read upright on screen, in one embedded font for all its scripts. No font for
/// Chinese, Japanese or Korean comes with the application, so letters of another font stand in for their shapes.
/// The two-byte codes and the map to characters are those of a real subset, which knows only its own characters.
fn eastern(turn: i64) -> Doc {
    let _ = made("writer");
    let entries = Dictionary::from_iter::<Vec<(&str, Object)>>;
    let name = |n: &str| Object::Name(n.into());
    let mut signs: Vec<char> = EAST.concat().chars().chain("税込0123456789".chars()).collect();
    signs.sort_unstable();
    signs.dedup();
    let wide: Vec<char> = signs.iter().copied().filter(|c| !c.is_ascii()).collect();
    let code = |c: char| match wide.iter().position(|w| *w == c) {
        Some(i) => 200 + i as u32,
        // The order of the letters in this font.
        None => c as u32 - 29,
    };
    let mut d = Doc::blank();
    let p = ff_pdf::pages::blank_page(&mut d, 400.0, 400.0, None).unwrap();
    d.set_pages(&[p]).unwrap();
    let program = include_bytes!("../../../assets/fonts/LiberationSans-Regular.ttf").to_vec();
    let length = program.len() as i64;
    let file =
        d.d.add_object(Stream::new(entries(vec![("Length1", length.into())]), program));
    let about = d.d.add_object(entries(vec![
        ("Type", name("FontDescriptor")),
        ("FontName", name("ABCDEF+MadeUpEastern")),
        ("Flags", 4.into()),
        (
            "FontBBox",
            vec![(-200).into(), (-300).into(), 1200.into(), 1000.into()].into(),
        ),
        ("ItalicAngle", 0.into()),
        ("Ascent", 905.into()),
        ("Descent", (-212).into()),
        ("CapHeight", 700.into()),
        ("StemV", 80.into()),
        ("FontFile2", file.into()),
    ]));
    let system = entries(vec![
        ("Registry", Object::string_literal("Adobe")),
        ("Ordering", Object::string_literal("Identity")),
        ("Supplement", 0.into()),
    ]);
    let inner = d.d.add_object(entries(vec![
        ("Type", name("Font")),
        ("Subtype", name("CIDFontType2")),
        ("BaseFont", name("ABCDEF+MadeUpEastern")),
        ("CIDSystemInfo", system.into()),
        ("FontDescriptor", about.into()),
        ("DW", 1000.into()),
        ("W", vec![3.into(), 97.into(), 550.into()].into()),
        ("CIDToGIDMap", name("Identity")),
    ]));
    let mut map = format!(
        "begincmap\n1 begincodespacerange\n<0000> <FFFF>\nendcodespacerange\n{} beginbfchar\n",
        signs.len()
    );
    for c in &signs {
        map += &format!("<{:04X}> <{:04X}>\n", code(*c), *c as u32);
    }
    map += "endbfchar\nendcmap\n";
    let map = d.d.add_object(Stream::new(Dictionary::new(), map.into_bytes()));
    let font = d.d.add_object(entries(vec![
        ("Type", name("Font")),
        ("Subtype", name("Type0")),
        ("BaseFont", name("ABCDEF+MadeUpEastern")),
        ("Encoding", name("Identity-H")),
        ("DescendantFonts", vec![inner.into()].into()),
        ("ToUnicode", map.into()),
    ]));
    let mut content = String::new();
    for (i, line) in EAST.iter().enumerate() {
        let (x, y) = (60.0, 60.0 + 60.0 * i as f32);
        let place = match turn {
            90 => format!("0 1 -1 0 {y} {x}"),
            270 => format!("0 -1 1 0 {} {}", 400.0 - y, 400.0 - x),
            _ => format!("1 0 0 1 {x} {}", 400.0 - y),
        };
        let hex: String = line.chars().map(|c| format!("{:04X}", code(c))).collect();
        content += &format!("BT /E1 14 Tf {place} Tm <{hex}> Tj ET\n");
    }
    let content = d.d.add_object(Stream::new(Dictionary::new(), content.into_bytes()));
    let page = d.d.get_object_mut(p).unwrap().as_dict_mut().unwrap();
    page.set("Contents", content);
    page.set(
        "Resources",
        entries(vec![("Font", entries(vec![("E1", font.into())]).into())]),
    );
    page.set("Rotate", turn);
    Doc::open(&d.save().unwrap(), None).unwrap()
}

/// The words of the changed line are new, and everything else on the turned page is as it was.
#[test]
fn a_line_of_mixed_scripts_changes_alone_on_a_turned_page() {
    for turn in [0, 90, 270] {
        let mut d = eastern(turn);
        let read = |b: &[u8]| {
            let t = outside("pdftotext", &["-enc", "UTF-8", "-layout", "a.pdf", "-"], b);
            t.replace('\u{c}', "")
                .lines()
                .map(|l| l.split_whitespace().collect::<Vec<_>>().join(" "))
                .filter(|l| !l.is_empty())
                .collect::<Vec<_>>()
        };
        let src = d.save().unwrap();
        assert_eq!(read(&src), EAST, "{turn}: the page before the change");
        let was = picture(&mut d);
        let font = fonts(&d);

        let b = swap(&mut d, "数量 Quantity 12", "税込 Quantity 15", &PLAIN);
        assert_eq!((b.lines, b.angle.rem_euclid(360.0)), (1, 0.0), "{turn}");
        assert_eq!(fonts(&d), font, "{turn}: the embedded font stays");
        let out = d.save().unwrap();
        let mut want = EAST;
        want[1] = "税込 Quantity 15";
        assert_eq!(read(&out), want, "{turn}");
        assert_eq!(plain(&mut d), want.join(" "), "{turn}");
        let about = outside("pdfinfo", &["a.pdf"], &out);
        let kept = about.lines().find_map(|l| l.strip_prefix("Page rot:"));
        assert_eq!(kept.map(str::trim), Some(turn.to_string().as_str()), "{about}");
        outside("qpdf", &["--check", "a.pdf"], &out);
        // Only the strip with the changed line looks different.
        let now = picture(&mut d);
        assert!(
            same_rows(&was, &now, 0, 100) && same_rows(&was, &now, 130, 400),
            "{turn}"
        );
        assert!(!same_rows(&was, &now, 100, 130), "{turn}");

        // A character the subset does not hold is named, and nothing is changed. No other font has it either.
        let b = block(&d, "合計");
        let text = b.text.replace("合計", "総計");
        for substitute in [false, true] {
            let r = write(&mut d, &b, &text, &Ask { substitute, ..PLAIN });
            match r {
                Err(FfError::UnsupportedFont { detail, .. }) => assert!(detail.contains('総'), "{turn}: {detail}"),
                r => panic!("{turn}: {r:?}"),
            }
            assert_eq!(
                d.save().unwrap(),
                out,
                "{turn}: a refused change leaves the document as it was"
            );
        }
    }
}

#[test]
fn groups_used_twice_change_once() {
    let mut d = hand(
        "q 1 0 0 1 20 280 cm /G1 Do Q q 1 0 0 1 20 80 cm /G1 Do Q",
        0,
        Some("BT /F1 12 Tf 10 40 Td (Shared stamp) Tj ET 10 10 60 12 re f"),
    );
    let b = block(&d, "Shared stamp");
    write(&mut d, &b, "Shared paper", &PLAIN).unwrap();
    let t = plain(&mut d);
    assert!(
        t.matches("Shared paper").count() == 1 && t.matches("Shared stamp").count() == 1,
        "{t}"
    );
}

#[test]
fn clipped_text_is_shown_whole() {
    // Writers often cut each line to its own box; a longer line must not be cut off.
    let mut d = hand(
        "q 50 295 60 16 re W n BT /F1 12 Tf 50 300 Td (Short text) Tj ET Q",
        0,
        None,
    );
    let ink = |i: &RgbaImage| (120..300).any(|x| (85..105).any(|y| i.get_pixel(x, y).0[0] < 100));
    assert!(!ink(&picture(&mut d)));
    swap(&mut d, "Short text", "Short text that is now much longer", &PLAIN);
    assert!(ink(&picture(&mut d)), "the new words are hidden");
}

#[test]
fn things_move_resize_stack_and_copy() {
    let page = "1 0 0 rg 50 300 100 50 re f 0 0 1 RG 4 w 200 300 100 50 re S 0 g BT /F1 12 Tf 60 320 Td (On top) Tj ET";
    let fresh = || hand(page, 0, None);
    let shapes = |d: &Doc| inspect::page_content(d, 0).unwrap().shapes;
    let refs = |d: &Doc, i: usize| vec![thing(ObjectKind::Shape, i, shapes(d)[i].area)];
    let dot = |d: &mut Doc, x: u32, y: u32| picture(d).get_pixel(x, y).0;

    let mut d = fresh();
    assert_eq!(shapes(&d).len(), 2);
    let r = refs(&d, 0);
    let to = Area {
        x: 60.0,
        y: 200.0,
        w: 200.0,
        h: 50.0,
    };
    object::change(
        &mut d,
        0,
        &r,
        &object::Change {
            to: Some(to),
            ..Default::default()
        },
    )
    .unwrap();
    assert_eq!(dot(&mut d, 250, 240), [255, 0, 0, 255]);
    assert_eq!(dot(&mut d, 55, 60), [255, 255, 255, 255]);
    let s = shapes(&d);
    assert!(
        (s[0].area.x - 60.0).abs() < 0.1 && (s[0].area.w - 200.0).abs() < 0.1,
        "{s:?}"
    );
    assert!(
        object::change(&mut d, 0, &r, &Default::default()).is_err(),
        "an old position is refused"
    );

    // Stacking: the red box covers the words, then goes back under them.
    let words = |d: &mut Doc| (60..100).any(|x| (70..82).any(|y| picture(d).get_pixel(x, y).0[0] < 90));
    let mut d = fresh();
    assert!(words(&mut d));
    let front = object::Change {
        order: Some(Order::Front),
        ..Default::default()
    };
    let r = refs(&d, 0);
    object::change(&mut d, 0, &r, &front).unwrap();
    assert!(!words(&mut d));
    let last = shapes(&d).len() - 1;
    let r = refs(&d, last);
    object::change(
        &mut d,
        0,
        &r,
        &object::Change {
            order: Some(Order::Back),
            ..Default::default()
        },
    )
    .unwrap();
    assert!(words(&mut d));

    // A copy leaves the original alone; looks change on their own.
    let mut d = fresh();
    let r = refs(&d, 0);
    let to = Area { y: 250.0, ..r[0].area };
    object::change(
        &mut d,
        0,
        &r,
        &object::Change {
            to: Some(to),
            copy: true,
            ..Default::default()
        },
    )
    .unwrap();
    assert_eq!(
        (dot(&mut d, 55, 60), dot(&mut d, 55, 260)),
        ([255, 0, 0, 255], [255, 0, 0, 255])
    );
    let r = refs(&d, 0);
    let look = object::Change {
        fill: Some("#00ff00"),
        opacity: Some(0.5),
        ..Default::default()
    };
    object::change(&mut d, 0, &r, &look).unwrap();
    let p = dot(&mut d, 55, 60);
    assert!(p[1] == 255 && (120..136).contains(&p[0]), "{p:?}");
    // What came after keeps its own colour.
    assert_eq!(dot(&mut d, 55, 260), [255, 0, 0, 255]);

    let mut d = fresh();
    let c = inspect::page_content(&d, 0).unwrap();
    let r = vec![
        thing(ObjectKind::Shape, 0, c.shapes[0].area),
        thing(ObjectKind::Text, c.blocks[0].index, c.blocks[0].area),
    ];
    object::delete_refs(&mut d, 0, &r).unwrap();
    assert!(plain(&mut d).is_empty() && shapes(&d).len() == 1);
}

#[test]
fn replacing_reaches_across_lines() {
    for (n, _) in MADE {
        let mut d = made(n);
        let was = plain(&mut d);
        // The phrase is broken over two lines in some of these files.
        let r = ff_pdf::edit::find_replace(
            &mut d,
            &[0],
            &ff_pdf::edit::Replace {
                find: "offer first coffee",
                new: "offer coffee",
                case: true,
                whole: false,
                substitute: true,
                ..Default::default()
            },
        )
        .unwrap();
        assert_eq!(r.done, was.matches("offer first coffee").count() as u32 as usize, "{n}");
        assert!(r.done > 0 && r.skipped == 0, "{n}");
        assert_eq!(plain(&mut d), was.replace("offer first coffee", "offer coffee"), "{n}");
    }
}

/// Long words are split where the language allows it, and joined again when the lines change.
#[test]
fn long_words_are_split_on_request() {
    let mut d = made("browser");
    let b = block(&d, "Second paragraph");
    let narrow = Area {
        w: b.area.w * 0.45,
        ..b.area
    };
    let text = b
        .text
        .replace("rainfall", "meteorological international documentation considerations");
    let ask = Ask {
        area: Some(narrow),
        fit: TextFit::Hyphenate,
        ..PLAIN
    };
    write(&mut d, &b, &text, &ask).unwrap();
    let split = block(&d, "Second paragraph");
    let hyphens = split.text.matches('-').count();
    assert!(
        hyphens > 0 && split.text.replace('-', "") == text.replace('-', ""),
        "{}",
        split.text
    );
    let whole = {
        let mut d = made("browser");
        write(
            &mut d,
            &b,
            &text,
            &Ask {
                fit: TextFit::Wrap,
                ..ask
            },
        )
        .unwrap();
        block(&d, "Second paragraph")
    };
    assert_eq!(whole.text, text);
    assert!(split.lines <= whole.lines);
    assert!(split.area.w <= narrow.w + 0.5);
    // Wider again: the hyphens go with the splits they were made for.
    let wide = Ask {
        area: Some(Area {
            w: b.area.w,
            ..split.area
        }),
        ..ask
    };
    write(&mut d, &split, &split.text, &wide).unwrap();
    let again = block(&d, "Second paragraph");
    assert_eq!(again.text.replace('-', ""), text.replace('-', ""));
    assert!(again.text.matches('-').count() < hyphens, "{}", again.text);
}

/// Columns that hold one text: words move from each to the next, and back.
#[test]
fn linked_columns_share_their_text() {
    only_bundled_fonts();
    let src: &[u8] = include_bytes!("made/columns.pdf");
    let mut d = Doc::open(src, None).unwrap();
    let all = inspect::page_content(&d, 0).unwrap().blocks;
    let which: Vec<usize> = all.iter().filter(|b| b.lines > 1).map(|b| b.index).collect();
    assert_eq!(which.len(), 3, "{all:#?}");
    let one = inspect::linked(&d, 0, &which).unwrap();
    assert!(one.text.starts_with("The valley") && one.text.ends_with("at the office.") && !one.text.contains('\n'));
    let edit = |d: &mut Doc, b: &TextBlock, text: &str| {
        reflow::edit_text(
            d,
            &reflow::Request {
                page: 0,
                block: b.index,
                linked: &b.linked,
                old: &b.text,
                text,
                styles: &[],
                align: None,
                leading: None,
                area: None,
                substitute: false,
                push: false,
                fit: ff_core::TextFit::Wrap,
                next: None,
            },
        )
        .unwrap()
    };
    let longer = one
        .text
        .replace("Teams counted", "In every one of them the teams carefully counted");
    let t = edit(&mut d, &one, &longer);
    assert!(t.missing.is_empty(), "{t:?}");
    let made = d.save().unwrap();
    let d = Doc::open(&made, None).unwrap();
    let now = inspect::page_content(&d, 0).unwrap().blocks;
    assert_eq!(now.len(), all.len());
    for k in &which {
        // The columns stay where they are; the first ones keep their number of lines.
        assert!((now[*k].area.x - all[*k].area.x).abs() < 0.1 && (now[*k].area.y - all[*k].area.y).abs() < 0.1);
        if *k != which[2] {
            assert_eq!(now[*k].lines, all[*k].lines);
        }
    }
    let again = inspect::linked(&d, 0, &which).unwrap();
    assert_eq!(again.text, longer);
    // The way back gives the very same places.
    let mut d = d;
    edit(&mut d, &again, &one.text);
    let back = inspect::page_content(&Doc::open(&d.save().unwrap(), None).unwrap(), 0).unwrap();
    for (a, b) in all.iter().zip(&back.blocks) {
        assert_eq!(a.text, b.text);
        assert!(
            (a.area.x - b.area.x).abs() < 0.1 && (a.area.w - b.area.w).abs() < 0.3,
            "{a:?} {b:?}"
        );
    }
}

/// A page with Arabic and Hebrew, whose own tags say what many of its letters stand for.
fn right_to_left() -> Doc {
    let _ = made("writer");
    Doc::open(include_bytes!("made/arabic.pdf"), None).unwrap()
}

#[test]
fn brackets_in_right_to_left_text_stay_the_right_way_round() {
    let count = |t: &str| (t.matches('(').count(), t.matches(')').count());
    for (find, with) in [
        // A word from the left between brackets, among letters from the right.
        ("לספטמבר (2024)", "לספטמבר (note)"),
        // A word from the left after a bracketed number.
        ("(2024) וכלל", "(2024) harbour וכלל"),
        ("בין מרץ לספטמבר (2024)", "בין מרץ in (2024)"),
        ("(2024) וכלל", "(2024) (note) new וכלל"),
    ] {
        let mut d = right_to_left();
        let old = block(&d, find);
        let text = old.text.replace(find, with);
        write(
            &mut d,
            &old,
            &text,
            &Ask {
                substitute: true,
                ..PLAIN
            },
        )
        .unwrap();
        let saved = d.save().unwrap();
        let d = Doc::open(&saved, None).unwrap();
        assert_eq!(block(&d, with).text, text, "{with}");
        let seen = Pdfium::get()
            .unwrap()
            .open(saved, None)
            .unwrap()
            .text(0)
            .unwrap()
            .plain();
        // No other paragraph of the page has brackets.
        assert_eq!(count(&seen), count(&text), "{with}: {seen}");
    }
}

#[test]
fn lines_that_stay_keep_what_their_tags_say() {
    let mut d = right_to_left();
    let tags = |d: &Doc| {
        let page = d.page(0).unwrap();
        String::from_utf8_lossy(&d.page_content(page).unwrap())
            .matches("ActualText")
            .count()
    };
    let all = tags(&d);
    swap(
        &mut d,
        "עשר",
        "חמישה",
        &Ask {
            substitute: true,
            ..PLAIN
        },
    );
    assert_eq!(tags(&d), all, "no tagged word was on the changed lines");
}

#[test]
fn letters_painted_one_by_one_are_shaped_together_in_a_new_style() {
    let width = |content: &str| {
        let mut d = hand(content, 0, None);
        let b = block(&d, "AVAVAV");
        let bold = TextStyle {
            bold: Some(true),
            ..style(0, 6)
        };
        let styles = [bold];
        write(
            &mut d,
            &b,
            &b.text,
            &Ask {
                styles: &styles,
                substitute: true,
                ..PLAIN
            },
        )
        .unwrap();
        block(&d, "AVAVAV").area.w
    };
    let whole = width("BT /F1 24 Tf 40 300 Td (AVAVAV) Tj ET");
    let single = width("BT /F1 24 Tf 40 300 Td (A) Tj (V) Tj (A) Tj (V) Tj (A) Tj (V) Tj ET");
    assert!((whole - single).abs() < 0.2, "{whole} and {single}");
}

#[test]
fn replacing_a_word_keeps_the_other_accessible_spans() {
    for search in [false, true] {
        let mut d = hand("BT /F1 14 Tf 40 310 Td /Span <</MCID 1 /ActualText (Old)>> BDC (Old) Tj EMC 0 -120 Td /Span <</MCID 2 /ActualText (office)>> BDC (ofice) Tj EMC ET", 0, None);
        if search {
            let r = ff_pdf::edit::find_replace(
                &mut d,
                &[0],
                &ff_pdf::edit::Replace {
                    find: "Old",
                    new: "New",
                    case: true,
                    ..Default::default()
                },
            )
            .unwrap();
            assert_eq!(r.done, 1);
        } else {
            ff_pdf::edit::replace_run(&mut d, 0, 0, "Old", "New", false, false).unwrap();
        }
        let bytes = d.save().unwrap();
        let d = Doc::open(&bytes, None).unwrap();
        let data = d.page_content(d.page(0).unwrap()).unwrap();
        let text = String::from_utf8_lossy(&data);
        assert_eq!(text.matches("ActualText").count(), 1, "{text}");
        assert!(text.contains("office") && text.matches("MCID").count() == 2, "{text}");
        assert!(Pdfium::get()
            .unwrap()
            .open(bytes, None)
            .unwrap()
            .text(0)
            .unwrap()
            .plain()
            .contains("New"));
    }
}

#[test]
fn deleting_or_rebuilding_a_tagged_object_preserves_other_descriptions() {
    use ff_pdf::rebuild::{rebuild, Rebuild};
    for mode in ["text", "shape", "rebuild"] {
        let paint = if mode == "rebuild" { 3 } else { 0 };
        let source = format!(
            "/Figure <</MCID 3 /ActualText (block)>> BDC 42 310 5 10 re f EMC
             BT /F1 14 Tf 40 310 Td {paint} Tr /Span <</MCID 1 /ActualText (Old)>> BDC
             (Old) Tj EMC 0 Tr 0 -120 Td /Span <</MCID 2 /ActualText (office)>> BDC (ofice) Tj EMC ET"
        );
        let mut d = hand(&source, 0, None);
        match mode {
            "text" => object::delete(&mut d, 0, &[object::Item::Text(0)]).unwrap(),
            "shape" => object::delete(&mut d, 0, &[object::Item::Shape(0)]).unwrap(),
            _ => rebuild(
                &mut d,
                0,
                &Rebuild {
                    clear: &[Area {
                        x: 38.,
                        y: 77.,
                        w: 35.,
                        h: 17.,
                    }],
                    paragraphs: &[],
                    font: None,
                    bold: None,
                },
            )
            .unwrap(),
        }
        let bytes = d.save().unwrap();
        let d = Doc::open(&bytes, None).unwrap();
        let data = d.page_content(d.page(0).unwrap()).unwrap();
        let text = String::from_utf8_lossy(&data);
        assert!(
            text.contains("office") && text.matches("MCID").count() == 3,
            "{mode}: {text}"
        );
        assert_eq!(text.contains("block"), mode == "text", "{mode}: {text}");
        assert_eq!(text.contains("Old"), mode == "shape", "{mode}: {text}");
        Pdfium::get().unwrap().open(bytes, None).unwrap().text(0).unwrap();
    }
}

#[test]
fn moving_a_mixed_direction_block_never_loses_a_bracket() {
    for (dx, dy, angle, tagged) in [
        (7., -10., 10., false),
        (19., -9., 10., false),
        (7., -10., 0., false),
        (0., 18., 5., false),
        (7., -10., 10., true),
    ] {
        let mut d = right_to_left();
        let page = d.page(0).unwrap();
        if tagged {
            // Moving a word across a structure boundary must still be refused.
            let mut ops = ff_pdf::walk::decode(&d.page_content(page).unwrap()).unwrap();
            let tag = ops
                .iter_mut()
                .filter(|o| o.operator == "BDC")
                .filter_map(|o| o.operands.get_mut(1)?.as_dict_mut().ok())
                .find(|t| t.get(b"ActualText").and_then(Object::as_str).is_ok_and(|s| s == b")"))
                .unwrap();
            tag.set("MCID", 1);
            d.set_page_content(page, ff_pdf::walk::encode(ops).unwrap()).unwrap();
        }
        let b = block(&d, "(2024)");
        let before = d.page_content(page).unwrap();
        let original = plain(&mut right_to_left());
        let r = object::change(
            &mut d,
            0,
            &[ObjectRef {
                kind: ObjectKind::Text,
                index: b.index,
                area: b.area,
            }],
            &object::Change {
                to: Some(Area {
                    x: b.area.x + dx,
                    y: b.area.y + dy,
                    w: b.area.w * 0.9,
                    h: b.area.h * 0.9,
                }),
                angle,
                ..Default::default()
            },
        );
        if tagged {
            let e = r.unwrap_err();
            assert!(format!("{e:?}").contains("bracket"), "{e:?}");
            assert_eq!(d.page_content(page).unwrap(), before);
            continue;
        }
        r.unwrap();
        let seen = plain(&mut d);
        let moved = block(&d, "(2024)");
        assert_eq!(moved.text, b.text);
        assert!((moved.angle as f64 - angle).abs() < 0.001);
        let count = |bytes: &[u8]| {
            bytes
                .windows(b"/ActualText".len())
                .filter(|w| *w == b"/ActualText")
                .count()
        };
        assert_eq!(count(&before), count(&d.page_content(page).unwrap()));
        if angle == 10. {
            assert_eq!(
                seen.split_whitespace().collect::<Vec<_>>(),
                original.split_whitespace().collect::<Vec<_>>()
            );
        }
        assert_eq!(
            (seen.matches('(').count(), seen.matches(')').count()),
            (1, 1),
            "{dx}, {dy}, {angle}: {seen}"
        );
    }
}
