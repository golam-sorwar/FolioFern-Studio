//! Comments, comparing, finding the way, page boxes, printing and reading structure.
//! Results are read back with Poppler and qpdf as well.
use ff_core::*;
use ff_pdf::{annot, compare, draw, facts, forms, impose, outline, pages, render, split, Doc, Pdfium};
use lopdf::{Dictionary, Object};
use std::process::Command;

fn area(x: f32, y: f32, w: f32, h: f32) -> Area {
    Area { x, y, w, h }
}
fn write_on(d: &mut Doc, page: usize, y: f32, s: &str, size: f64) {
    draw::add_text(d, page, &area(60.0, y, 480.0, 100.0), s, size, "#000000", false).unwrap();
}
fn sample(n: usize) -> Doc {
    let mut d = Doc::blank();
    let ids: Vec<_> = (0..n)
        .map(|_| pages::blank_page(&mut d, 595.0, 842.0, None).unwrap())
        .collect();
    d.set_pages(&ids).unwrap();
    for i in 0..n {
        write_on(&mut d, i, 60.0, &format!("Chapter {}", i + 1), 24.0);
        write_on(
            &mut d,
            i,
            140.0,
            "The meeting is in Room 12 on Friday for all residents.",
            12.0,
        );
    }
    fresh(d)
}
fn fresh(mut d: Doc) -> Doc {
    Doc::open(&d.save().unwrap(), None).unwrap()
}
fn view(d: &mut Doc) -> render::View {
    Pdfium::get().unwrap().open(d.save().unwrap(), None).unwrap()
}
fn tool(program: &str, args: &[&str], d: &mut Doc) -> String {
    let t = tempfile::tempdir().unwrap();
    let f = t.path().join("a.pdf");
    std::fs::write(&f, d.save().unwrap()).unwrap();
    let q = Command::new("qpdf").arg("--check").arg(&f).output().expect("qpdf");
    assert!(q.status.success(), "{}", String::from_utf8_lossy(&q.stderr));
    let mut c = Command::new(program);
    c.args(args).arg(&f);
    if program == "pdftotext" {
        c.arg("-");
    }
    let o = c.output().unwrap();
    assert!(o.status.success());
    String::from_utf8_lossy(&o.stdout).into_owned()
}
fn words(d: &mut Doc, page: usize) -> String {
    let n = (page + 1).to_string();
    tool("pdftotext", &["-layout", "-f", &n, "-l", &n], d)
}

#[test]
fn print_can_hide_form_values() {
    let mut d = sample(1);
    let a = area(60.0, 200.0, 220.0, 30.0);
    forms::add_field(&mut d, 0, &a, FieldKind::Text, "Name", &[], false, "").unwrap();
    forms::fill(
        &mut d,
        &[FieldValue {
            name: "Name".into(),
            value: "Ada Lovelace".into(),
        }],
    )
    .unwrap();
    let src = d.save().unwrap();
    let mut shown = Doc::open(&src, None).unwrap();
    impose::print(&mut shown, &PrintSetup::default()).unwrap();
    let text = |d: &mut Doc| {
        view(d)
            .text(0)
            .unwrap()
            .words()
            .into_iter()
            .map(|w| w.text)
            .collect::<Vec<_>>()
            .join(" ")
    };
    assert!(text(&mut shown).contains("Ada Lovelace"));
    let mut hidden = Doc::open(&src, None).unwrap();
    let setup = PrintSetup {
        forms: false,
        ..Default::default()
    };
    impose::print(&mut hidden, &setup).unwrap();
    assert!(!text(&mut hidden).contains("Ada Lovelace"));
}

#[test]
fn replies_and_decisions_follow_their_comment() {
    let mut d = sample(2);
    let note = [area(100.0, 100.0, 80.0, 14.0)];
    annot::add(
        &mut d,
        1,
        AnnotKind::Highlight,
        &note,
        &[],
        "#ffd84d",
        "Is this right?",
        "Ada",
    )
    .unwrap();
    annot::add(&mut d, 1, AnnotKind::Note, &note, &[], "#ffd84d", "Another", "Ada").unwrap();
    annot::reply(&mut d, 1, 0, "Yes, checked", "Ben").unwrap();
    annot::reply(&mut d, 1, 2, "Thank you", "Ada").unwrap();
    annot::set_status(&mut d, 1, 0, ReviewStatus::Rejected, "Ben").unwrap();
    annot::set_status(&mut d, 1, 0, ReviewStatus::Accepted, "Cleo").unwrap();
    let mut d = fresh(d);
    let all = annot::list_all(&d).unwrap();
    assert_eq!(all.len(), 4, "decisions are not comments of their own");
    assert_eq!(
        (all[0].status, all[0].status_by.as_str()),
        (ReviewStatus::Accepted, "Cleo")
    );
    assert_eq!((all[2].reply_to, all[3].reply_to), (Some(0), Some(2)));
    assert_eq!(all[0].colour, "#ffd84d");
    assert!(all[0].modified.as_ref().unwrap().ends_with("UTC"));
    // Answers are not painted.
    let before = view(&mut d).render(1, 72.0).unwrap();
    // Changing the words of a comment keeps its answers.
    annot::edit(&mut d, 1, 0, "Is this correct?").unwrap();
    assert_eq!(annot::list(&d, 1).unwrap()[2].reply_to, Some(0));
    annot::delete(&mut d, 1, Some(0)).unwrap();
    let left = annot::list_all(&d).unwrap();
    assert_eq!(
        left.iter().map(|a| a.contents.as_str()).collect::<Vec<_>>(),
        ["Another"]
    );
    assert_ne!(
        before,
        view(&mut d).render(1, 72.0).unwrap(),
        "only the highlight was visible"
    );
    assert!(annot::reply(&mut d, 1, 9, "x", "y").is_err());
}

#[test]
fn comments_travel_to_another_copy_once() {
    let mut d = sample(2);
    let p = |x: f32, y: f32| Point { x, y };
    annot::add(
        &mut d,
        0,
        AnnotKind::Highlight,
        &[area(60.0, 142.0, 80.0, 14.0), area(60.0, 160.0, 80.0, 14.0)],
        &[],
        "#ffd84d",
        "two lines",
        "Ada",
    )
    .unwrap();
    let ink = [p(100.0, 300.0), p(150.0, 330.0), p(200.0, 300.0), p(250.0, 330.0)];
    annot::add_drawn(&mut d, 1, AnnotKind::Ink, &[], &ink, &[2], "#d02020", "", "Ada").unwrap();
    annot::add(
        &mut d,
        1,
        AnnotKind::FreeText,
        &[area(60.0, 400.0, 200.0, 40.0)],
        &[],
        "#182822",
        "In the margin",
        "Ada",
    )
    .unwrap();
    annot::reply(&mut d, 0, 0, "seen", "Ben").unwrap();
    annot::set_status(&mut d, 0, 0, ReviewStatus::Completed, "Ben").unwrap();
    let sent = annot::remarks(&d);
    assert_eq!(sent.len(), 5);
    let mut to = sample(2);
    let r = annot::restore(&mut to, &sent).unwrap();
    assert_eq!((r.added, r.known, r.skipped), (5, 0, 0));
    let plain = |d: &Doc| -> Vec<(usize, String, String, Option<usize>, ReviewStatus)> {
        annot::list_all(d)
            .unwrap()
            .into_iter()
            .map(|a| (a.page, a.kind, a.contents, a.reply_to, a.status))
            .collect()
    };
    assert_eq!(plain(&d), plain(&to));
    assert_eq!(annot::remarks(&to)[3].strokes.len(), 2, "the pen was lifted once");
    assert_eq!(
        view(&mut d).render(1, 72.0).unwrap(),
        view(&mut to).render(1, 72.0).unwrap()
    );
    let again = annot::restore(&mut to, &sent).unwrap();
    assert_eq!((again.added, again.known), (0, 5));
    // Shapes of other programs are drawn, and nonsense is left out.
    let odd = |kind: &str, page: usize, points: Vec<f64>| annot::Remark {
        page,
        name: format!("{kind}{page}"),
        kind: kind.into(),
        rect: [100.0, 100.0, 200.0, 180.0],
        colour: "#0000ff".into(),
        points,
        width: 3.0,
        ..Default::default()
    };
    let list = [
        odd("Square", 0, vec![]),
        odd("Line", 0, vec![100.0, 100.0, 200.0, 180.0]),
        odd("Polygon", 0, vec![f64::MAX, 1.0, 2.0, 3.0]),
        odd("Movie", 0, vec![]),
        odd("Circle", 9, vec![]),
    ];
    let r = annot::restore(&mut to, &list).unwrap();
    assert_eq!((r.added, r.skipped), (2, 3));
    tool("pdftotext", &[], &mut to);
}

fn diff(a: &mut Doc, b: &mut Doc, o: &CompareOptions) -> Vec<PageDifference> {
    compare::compare(a.save().unwrap(), b.save().unwrap(), o).unwrap()
}
#[test]
fn small_shifts_are_no_difference_but_numbers_and_dates_are() {
    let make = |dx: f32, room: &str, day: &str| {
        let mut d = Doc::blank();
        let id = pages::blank_page(&mut d, 595.0, 842.0, None).unwrap();
        d.set_pages(&[id]).unwrap();
        for (i, s) in [
            format!("The meeting is in room {room} of the building."),
            format!("It begins on {day} at noon and ends early."),
            "Bring a chair and something to write with.".into(),
        ]
        .iter()
        .enumerate()
        {
            let a = area(60.0 + dx, 60.0 + dx + i as f32 * 40.0, 480.0, 30.0);
            draw::add_text(&mut d, 0, &a, s, 12.0, "#000000", false).unwrap();
        }
        d
    };
    let (mut a, mut moved) = (make(0.0, "12", "3 March 2025"), make(0.3, "12", "3 March 2025"));
    let o = CompareOptions::default();
    let d = diff(&mut a, &mut moved, &o);
    assert!(!compare::differs(&d[0]), "{:?}", d[0].regions);
    let strict = CompareOptions {
        shift: 0.0,
        tolerance: 0,
        ..o.clone()
    };
    assert!(!diff(&mut a, &mut moved, &strict)[0].regions.is_empty());

    let mut b = make(0.0, "14", "4 April 2025");
    let d = diff(&mut a, &mut b, &o);
    let c = &d[0].changes;
    assert_eq!(
        c.iter()
            .map(|c| (c.kind, c.before.as_str(), c.after.as_str()))
            .collect::<Vec<_>>(),
        [
            (ChangeKind::Number, "12", "14"),
            (ChangeKind::Date, "3 March", "4 April")
        ]
    );
    assert!(c[0].left[0].y > 55.0 && c[0].left[0].y < 80.0);
    assert!(d[0].graphics.is_empty());
    // A zone that is left out hides the change inside it, and nothing else.
    let skip = CompareOptions {
        ignore: vec![area(0.0, 55.0, 595.0, 25.0)],
        ..o.clone()
    };
    let d = diff(&mut a, &mut b, &skip);
    assert_eq!(d[0].changes.len(), 1);
    assert_eq!(d[0].regions.iter().filter(|r| r.y < 70.0).count(), 0);

    draw::add_shape(
        &mut b,
        0,
        ShapeKind::Rectangle,
        &[Point { x: 300.0, y: 500.0 }, Point { x: 360.0, y: 560.0 }],
        &[],
        "#ff0000",
        2.0,
        None,
        1.0,
    )
    .unwrap();
    let d = diff(&mut a, &mut b, &o);
    assert_eq!(d[0].graphics.len(), 1, "a drawing without words is told apart");
    let rows = compare::rows(&d);
    assert_eq!(
        rows.iter().map(|r| r[2].as_str()).collect::<Vec<_>>(),
        ["Number", "Date", "Appearance"]
    );
}
#[test]
fn pages_without_words_are_matched_by_their_look() {
    let make = |which: &[usize]| {
        let mut d = Doc::blank();
        let ids: Vec<_> = which
            .iter()
            .map(|_| pages::blank_page(&mut d, 400.0, 400.0, None).unwrap())
            .collect();
        d.set_pages(&ids).unwrap();
        for (i, w) in which.iter().enumerate() {
            let x = 40.0 + *w as f32 * 70.0;
            draw::add_shape(
                &mut d,
                i,
                ShapeKind::Rectangle,
                &[Point { x, y: 40.0 }, Point { x: x + 60.0, y: 360.0 }],
                &[],
                "#000000",
                2.0,
                Some("#303030"),
                1.0,
            )
            .unwrap();
        }
        d
    };
    let d = diff(&mut make(&[0, 1, 2]), &mut make(&[0, 3, 1, 2]), &Default::default());
    assert_eq!(
        d.iter().map(|d| (d.left, d.right)).collect::<Vec<_>>(),
        [
            (Some(0), Some(0)),
            (None, Some(1)),
            (Some(1), Some(2)),
            (Some(2), Some(3))
        ]
    );
    assert!(d.iter().filter(|d| d.left.is_some()).all(|d| !compare::differs(d)));
}
#[test]
fn the_comparison_report_keeps_letters() {
    let (mut a, mut b) = (sample(2), sample(3));
    write_on(&mut b, 0, 300.0, "An added sentence stands here", 12.0);
    let d = diff(&mut a, &mut b, &Default::default());
    let mut r = compare::report(a, b, &d).unwrap();
    assert_eq!(r.page_ids().len(), 3, "one list and two changed pages");
    let list = words(&mut r, 0);
    assert!(
        list.contains("2 of 3 pages differ") && list.contains("An added sentence") && list.contains("Page added"),
        "{list}"
    );
    let sheet = words(&mut r, 1);
    assert!(
        sheet.contains("Before: page 1") && sheet.contains("Chapter 1"),
        "{sheet}"
    );
    assert_eq!(tool("pdfimages", &["-list"], &mut r).lines().count(), 2, "no pictures");
}

fn marks() -> Vec<OutlineItem> {
    let one = |t: &str, page: usize| OutlineItem {
        title: t.into(),
        page: Some(page),
        ..Default::default()
    };
    vec![
        OutlineItem {
            children: vec![OutlineItem {
                top: Some(130.0),
                ..one("Details", 1)
            }],
            ..one("First", 0)
        },
        one("Third", 2),
        OutlineItem {
            title: "Site".into(),
            url: Some("https://example.com/".into()),
            ..Default::default()
        },
    ]
}
#[test]
fn places_labels_and_bookmarks_survive_page_changes() {
    let mut d = sample(4);
    outline::write(&mut d, &marks()).unwrap();
    outline::set_place(&mut d, "rooms", Some(2), Some(130.0)).unwrap();
    outline::set_place(&mut d, "end", Some(3), None).unwrap();
    outline::set_labels(&mut d, 0, NumberStyle::RomanLower, "", 1).unwrap();
    outline::set_labels(&mut d, 2, NumberStyle::Arabic, "", 1).unwrap();
    let mut d = fresh(d);
    let read = outline::read(&d);
    assert_eq!(read[0].children[0].top.map(f32::round), Some(130.0));
    assert_eq!(read[2].url.as_deref(), Some("https://example.com/"));
    pages::arrange(&mut d, &[2, 0, 1]).unwrap();
    pages::insert_blank(&mut d, 1, 1, None, None).unwrap();
    let mut d = fresh(d);
    let p = outline::named_places(&d);
    assert_eq!(p.len(), 1, "the place on the page that went is gone");
    assert_eq!(
        (p[0].name.as_str(), p[0].page, p[0].top.map(f32::round)),
        ("rooms", Some(0), Some(130.0))
    );
    let l: Vec<_> = outline::labels(&d, 4).into_iter().flatten().collect();
    assert_eq!(l, ["1", "2", "i", "ii"]);
    let m = outline::read(&d);
    assert_eq!(
        (m[0].page, m[0].children[0].page, m[1].page),
        (Some(2), Some(3), Some(0))
    );
    assert_eq!(m[2].url.as_deref(), Some("https://example.com/"));
    // The same name in a second file goes on under another one.
    let mut o = sample(1);
    outline::set_place(&mut o, "rooms", Some(0), None).unwrap();
    let new = d.absorb(o).unwrap();
    pages::insert(&mut d, 4, new).unwrap();
    let mut d = fresh(d);
    let p: Vec<_> = outline::named_places(&d)
        .into_iter()
        .map(|p| (p.name, p.page))
        .collect();
    assert_eq!(p, [("rooms".to_string(), Some(0)), ("rooms_2".into(), Some(4))]);
    outline::set_place(&mut d, "rooms", None, None).unwrap();
    assert!(outline::set_place(&mut d, "rooms", None, None).is_err());
    let dests = tool("pdfinfo", &["-dests"], &mut d);
    assert!(dests.contains("rooms_2") && !dests.contains("\"rooms\""), "{dests}");
}
#[test]
fn page_changes_move_places_and_links() {
    let mut d = sample(2);
    outline::write(&mut d, &marks()[..1]).unwrap();
    outline::set_place(&mut d, "rooms", Some(1), Some(130.0)).unwrap();
    outline::add_link(
        &mut d,
        1,
        &area(60.0, 140.0, 100.0, 20.0),
        Some("https://example.com/"),
        None,
    )
    .unwrap();
    let top = |d: &Doc| outline::named_places(d)[0].top.unwrap().round();
    let link = |d: &Doc| {
        let p = d.dict(d.page(1).unwrap()).unwrap();
        let a = d.key(p, "Annots").unwrap().as_array().unwrap()[0]
            .as_reference()
            .unwrap();
        d.geo(d.page(1).unwrap())
            .unwrap()
            .user_to_area(d.rect_of(d.dict(a).unwrap(), "Rect").unwrap())
    };
    pages::scale(&mut d, &[1], 50.0, false).unwrap();
    assert_eq!(
        (d.geo(d.page(1).unwrap()).unwrap().size().1.round(), top(&d)),
        (421.0, 65.0)
    );
    assert_eq!(outline::read(&d)[0].children[0].top.map(f32::round), Some(65.0));
    let l = link(&d);
    assert_eq!((l.x.round(), l.y.round(), l.w.round()), (30.0, 70.0, 50.0));
    pages::margins(&mut d, &[1], [10.0, 20.0, 40.0, 0.0], true, false).unwrap();
    let l = link(&d);
    assert_eq!(
        (l.x.round(), l.y.round(), top(&d)),
        (70.0, 90.0, 85.0),
        "page 2 has the wide side on the left"
    );
    pages::margins(&mut d, &[0], [72.0; 4], false, true).unwrap();
    assert_eq!(d.geo(d.page(0).unwrap()).unwrap().size(), (595.0, 842.0));
    let before = view(&mut d).render(1, 72.0).unwrap();
    pages::flip(&mut d, &[1], Axis::Horizontal).unwrap();
    let after = view(&mut d).render(1, 72.0).unwrap();
    let back = image::imageops::flip_horizontal(&after);
    let far = before
        .pixels()
        .zip(back.pixels())
        .filter(|(a, b)| a.0[0].abs_diff(b.0[0]) > 90)
        .count();
    assert!(far < 60, "{far} pixels differ from the mirror image");
    tool("pdftotext", &[], &mut d);
}
#[test]
fn page_boxes_are_set_and_forgotten() {
    let mut d = sample(1);
    let id = d.page(0).unwrap();
    d.dict_mut(id).unwrap().set("Rotate", 90);
    pages::set_box(&mut d, &[0], BoxKind::Trim, [10.0, 20.0, 30.0, 40.0]).unwrap();
    pages::set_box(&mut d, &[0], BoxKind::Bleed, [5.0; 4]).unwrap();
    assert!(pages::set_box(&mut d, &[0], BoxKind::Art, [400.0, 0.0, 500.0, 0.0]).is_err());
    assert!(pages::set_box(&mut d, &[0], BoxKind::Crop, [-5.0; 4]).is_err());
    let t = tool("pdfinfo", &["-box"], &mut d);
    // Turned by 90 degrees, the top as displayed is the left side of the sheet.
    let line = t
        .lines()
        .find(|l| l.starts_with("TrimBox"))
        .unwrap()
        .split_whitespace()
        .skip(1)
        .map(|v| v.parse::<f64>().unwrap().round())
        .collect::<Vec<_>>();
    assert_eq!(line, [20.0, 10.0, 555.0, 812.0]);
    pages::set_box(&mut d, &[0], BoxKind::Media, [-10.0; 4]).unwrap();
    assert_eq!(pages::boxes(&d)[0].media, [-10.0, -10.0, 605.0, 852.0]);
    pages::reset_boxes(&mut d, &[0]).unwrap();
    let b = &pages::boxes(&d)[0];
    assert!(b.crop.is_none() && b.trim.is_none() && b.bleed.is_none());
}
#[test]
fn contents_pages_link_to_their_targets() {
    let mut d = sample(4);
    outline::write(&mut d, &marks()).unwrap();
    assert_eq!(outline::add_contents(&mut d, "Contents", 2, 1).unwrap(), 1);
    let mut d = fresh(d);
    let t = words(&mut d, 1);
    let line = |s: &str| {
        t.lines()
            .find(|l| l.contains(s))
            .unwrap_or_default()
            .split_whitespace()
            .last()
            .unwrap_or_default()
            .to_owned()
    };
    assert_eq!(
        (line("First"), line("Details"), line("Third")),
        ("1".into(), "3".into(), "4".into()),
        "{t}"
    );
    assert!(!t.contains("Site"));
    let m = outline::read(&d);
    assert_eq!(
        (m[0].title.as_str(), m[0].page, m[2].page),
        ("Contents", Some(1), Some(3))
    );
    let p = d.dict(d.page(1).unwrap()).unwrap();
    let links = d.key(p, "Annots").unwrap().as_array().unwrap();
    let to: Vec<_> = links
        .iter()
        .map(|l| {
            d.get(d.key(d.get(l).as_dict().unwrap(), "Dest").unwrap())
                .as_array()
                .unwrap()[0]
                .as_reference()
                .unwrap()
        })
        .map(|r| d.page_ids().iter().position(|p| *p == r).unwrap())
        .collect();
    assert_eq!(to, [0, 2, 3]);
    assert!(outline::add_contents(&mut sample(1), "x", 1, 0).is_err());
}

#[test]
fn layers_open_as_chosen() {
    let mut d = sample(1);
    let page = d.page(0).unwrap();
    let mut groups = vec![];
    for (n, y) in [("Plan", 300), ("Notes", 400)] {
        let g = d.d.add_object(Dictionary::from_iter([
            ("Type", Object::Name(b"OCG".to_vec())),
            ("Name", Object::string_literal(n)),
        ]));
        let k = d.add_resource(page, "Properties", "Oc", g.into()).unwrap();
        d.draw(page, &format!("/OC /{k} BDC 1 0 0 rg 100 {y} 80 40 re f EMC"), false)
            .unwrap();
        groups.push(Object::from(g));
    }
    let root = d.root_id().unwrap();
    let props = Dictionary::from_iter([
        ("OCGs", Object::Array(groups)),
        ("D", Object::Dictionary(Dictionary::new())),
    ]);
    d.dict_mut(root).unwrap().set("OCProperties", props);
    assert!(facts::layers(&d).iter().all(|l| l.visible));
    facts::set_layers(&mut d, &[1]).unwrap();
    let mut d = fresh(d);
    assert_eq!(
        facts::layers(&d)
            .iter()
            .map(|l| (l.name.as_str(), l.visible))
            .collect::<Vec<_>>(),
        [("Plan", false), ("Notes", true)]
    );
    let r = view(&mut d).render(0, 72.0).unwrap();
    assert_eq!(
        (r.get_pixel(140, 842 - 320).0[1], r.get_pixel(140, 842 - 420).0[1]),
        (255, 0)
    );
    assert!(facts::set_layers(&mut d, &[7]).is_err() && facts::set_layers(&mut sample(1), &[]).is_err());
}
#[test]
fn fonts_are_listed_with_their_pages() {
    let mut d = sample(3);
    let f = facts::fonts(&d);
    assert!(f.iter().all(|f| f.embedded && f.subset));
    assert_eq!(f[0].pages, [0, 1, 2]);
    let n = tool("pdffonts", &[], &mut d);
    assert!(n.contains(&f[0].name), "{n}");
}

#[test]
fn near_blank_pages_can_be_kept_out_of_a_split() {
    let mut d = sample(2);
    pages::insert_blank(&mut d, 1, 2, None, None).unwrap();
    // A speck of dust on the first empty page.
    let p = [Point { x: 200.0, y: 200.0 }, Point { x: 216.0, y: 216.0 }];
    draw::add_shape(
        &mut d,
        1,
        ShapeKind::Rectangle,
        &p,
        &[],
        "#000000",
        1.0,
        Some("#000000"),
        1.0,
    )
    .unwrap();
    let blank = pages::empty_pages(&view(&mut d), 0.002).unwrap();
    assert_eq!(blank.iter().map(|b| b.page).collect::<Vec<_>>(), [1, 2]);
    assert!(blank[0].ink > 0.0 && blank[1].ink == 0.0);
    let b = d.save().unwrap();
    let plan = |ink, keep| {
        let rule = SplitBy::BlankPages {
            drop_blank: true,
            ink,
            keep,
        };
        split::plan(&d, &b, &rule)
            .unwrap()
            .into_iter()
            .map(|p| p.pages)
            .collect::<Vec<_>>()
    };
    assert_eq!(plan(None, vec![]), [vec![0, 1], vec![3]]);
    assert_eq!(plan(Some(0.002), vec![]), [vec![0], vec![3]]);
    assert_eq!(plan(Some(0.002), vec![1]), [vec![0, 1], vec![3]]);
}

#[test]
fn picture_watermarks_are_stored_once() {
    let mut d = sample(3);
    let mut png = std::io::Cursor::new(vec![]);
    image::RgbaImage::from_pixel(40, 20, image::Rgba([200, 0, 0, 255]))
        .write_to(&mut png, image::ImageFormat::Png)
        .unwrap();
    let png = png.into_inner();
    let mark = |tile: bool, position, opacity| draw::Mark {
        picture: &png,
        position,
        width: 0.2,
        margin: 20.0,
        opacity,
        angle: 0.0,
        tile,
        behind: false,
    };
    draw::stamp_image(&mut d, &[0, 2], &mark(false, Anchor::BottomRight, 0.5)).unwrap();
    let r = view(&mut d).render(0, 72.0).unwrap();
    let at = r.get_pixel(595 - 20 - 60, 842 - 20 - 30).0;
    assert!(at[0] > 215 && at[1].abs_diff(127) < 4, "{at:?}");
    assert_eq!(view(&mut d).render(1, 72.0).unwrap().get_pixel(515, 792).0[1], 255);
    draw::stamp_image(&mut d, &[1], &mark(true, Anchor::Centre, 1.0)).unwrap();
    let r = view(&mut d).render(1, 72.0).unwrap();
    let red = r.pixels().filter(|p| p.0[1] < 40 && p.0[0] > 150).count() as f64 / (595.0 * 842.0);
    assert!((0.4..0.9).contains(&red), "{red}");
    let list = tool("pdfimages", &["-list"], &mut d);
    let ids: std::collections::HashSet<_> = list
        .lines()
        .skip(2)
        .map(|l| l.split_whitespace().nth(10).unwrap())
        .collect();
    assert!(ids.len() <= 2, "{list}");
    assert!(words(&mut d, 1).contains("Chapter 2"));
}

#[test]
fn printing_keeps_letters_and_lays_out_sheets() {
    let run = |n: usize, s: PrintSetup| {
        let mut d = sample(n);
        annot::add(
            &mut d,
            0,
            AnnotKind::FreeText,
            &[area(60.0, 400.0, 200.0, 40.0)],
            &[],
            "#d02020",
            "Remark",
            "Ada",
        )
        .unwrap();
        impose::print(&mut d, &s).map(|_| d)
    };
    let size = |d: &Doc| {
        let s = d.geo(d.page_ids()[0]).unwrap().size();
        (s.0.round(), s.1.round())
    };
    let a4 = Some([595.0, 842.0]);
    let base = PrintSetup::default();
    // As it is, without comments, in grey.
    let mut d = run(
        3,
        PrintSetup {
            pages: "3,1".into(),
            comments: false,
            grey: true,
            ..base.clone()
        },
    )
    .unwrap();
    assert_eq!((d.page_ids().len(), size(&d)), (2, (595.0, 842.0)));
    assert!(words(&mut d, 0).contains("Chapter 3") && !words(&mut d, 1).contains("Remark"));
    assert_eq!(
        tool("pdfimages", &["-list"], &mut d).lines().count(),
        2,
        "no pictures were made"
    );
    assert!(tool("pdffonts", &[], &mut d).lines().count() > 2);
    let r = view(&mut d).render(0, 72.0).unwrap();
    assert!(r.pixels().all(|p| p.0[0] == p.0[1] && p.0[1] == p.0[2]));
    // Two on a sheet turn the paper.
    let mut d = run(
        5,
        PrintSetup {
            paper: a4,
            columns: 2,
            margin: 18.0,
            gap: 9.0,
            ..base.clone()
        },
    )
    .unwrap();
    assert_eq!((d.page_ids().len(), size(&d)), (3, (842.0, 595.0)));
    let t = words(&mut d, 0);
    assert!(
        t.lines().any(|l| l.contains("Chapter 1") && l.contains("Chapter 2")),
        "{t}"
    );
    // A booklet of 6 pages has four sides; fronts and backs match by number.
    let b = PrintSetup {
        layout: PrintLayout::Booklet,
        paper: a4,
        margin: 10.0,
        ..base.clone()
    };
    let mut d = run(6, b.clone()).unwrap();
    assert_eq!(d.page_ids().len(), 4);
    assert!(words(&mut d, 1).lines().any(|l| l.contains("Chapter 2")));
    let mut back = run(
        6,
        PrintSetup {
            side: PrintSide::Back,
            reverse: true,
            ..b.clone()
        },
    )
    .unwrap();
    assert_eq!(back.page_ids().len(), 2);
    assert!(words(&mut back, 1).contains("Chapter 2"));
    // Three single sheets: the backs are padded.
    let f = run(
        3,
        PrintSetup {
            side: PrintSide::Back,
            ..base.clone()
        },
    )
    .unwrap();
    assert_eq!(f.page_ids().len(), 2);
    // A poster cuts one page over several sheets.
    let p = PrintSetup {
        layout: PrintLayout::Poster,
        paper: a4,
        columns: 2,
        rows: 2,
        margin: 20.0,
        gap: 10.0,
        cut_marks: true,
        ..base.clone()
    };
    let mut d = run(1, p).unwrap();
    assert_eq!(d.page_ids().len(), 4);
    let r = view(&mut d).render(0, 72.0).unwrap();
    assert!(
        (30..565).all(|x| r.get_pixel(x, 830).0[0] == 255),
        "the margin stays free"
    );
    // Actual size leaves a small page alone, and what does not fit is an error.
    let mut d = run(
        1,
        PrintSetup {
            paper: Some([842.0, 1191.0]),
            scale: PrintScale::Actual,
            ..base.clone()
        },
    )
    .unwrap();
    let w = view(&mut d).text(0).unwrap().words();
    let c = w.iter().find(|w| w.text == "Chapter").unwrap().area;
    assert!((c.x - (60.0 + (842.0 - 595.0) / 2.0)).abs() < 3.0, "{c:?}");
    // Filling a square paper keeps the width and cuts top and bottom off; fitting shows the whole page, smaller.
    let k = 595.0 / 842.0;
    for (scale, want) in [
        (PrintScale::Fill, 60.0),
        (PrintScale::Fit, (595.0 - 595.0 * k) / 2.0 + 60.0 * k),
    ] {
        let square = PrintSetup {
            paper: Some([595.0, 595.0]),
            scale,
            ..base.clone()
        };
        let mut d = run(1, square).unwrap();
        assert_eq!((d.page_ids().len(), size(&d)), (1, (595.0, 595.0)));
        let w = view(&mut d).text(0).unwrap().words();
        let a = w.iter().find(|w| w.text == "The").unwrap().area;
        assert!((a.x - want).abs() < 2.0, "{scale:?}: {a:?}, not {want}");
    }
    for bad in [
        PrintSetup {
            pages: "9".into(),
            ..base.clone()
        },
        PrintSetup {
            margin: 400.0,
            ..base.clone()
        },
        PrintSetup {
            margin: f32::NAN,
            ..base.clone()
        },
        PrintSetup {
            paper: Some([0.0, 5.0]),
            ..base.clone()
        },
        PrintSetup {
            scale: PrintScale::Custom,
            percent: 0.0,
            ..base.clone()
        },
    ] {
        assert!(run(1, bad.clone()).is_err(), "{bad:?}");
    }
}

#[test]
fn a_reading_structure_is_made_and_corrected() {
    let mut d = sample(2);
    draw::add_shape(
        &mut d,
        0,
        ShapeKind::Rectangle,
        &[Point { x: 50.0, y: 300.0 }, Point { x: 400.0, y: 310.0 }],
        &[],
        "#000000",
        1.0,
        None,
        1.0,
    )
    .unwrap();
    let mut png = std::io::Cursor::new(vec![]);
    image::RgbImage::from_pixel(40, 20, image::Rgb([200, 0, 0]))
        .write_to(&mut png, image::ImageFormat::Png)
        .unwrap();
    draw::add_image(&mut d, 1, &area(60.0, 400.0, 200.0, 100.0), &png.into_inner(), 1.0).unwrap();
    let mut d = fresh(d);
    let look = view(&mut d).render(1, 72.0).unwrap();
    let had = tool("pdftotext", &["-layout"], &mut d);
    let before: Vec<_> = facts::issues(&d).into_iter().map(|i| i.0).collect();
    assert!(before.contains(&"Structure") && before.contains(&"Title"), "{before:?}");
    facts::add_tags(&mut d).unwrap();
    let mut d = fresh(d);
    let t = facts::tags(&d);
    assert_eq!(
        t.iter().map(|t| t.role.as_str()).collect::<Vec<_>>(),
        ["Document", "H1", "P", "H1", "P", "Figure"],
        "{t:?}"
    );
    assert_eq!((t[3].text.as_str(), t[3].page), ("Chapter 2", Some(1)));
    assert_eq!(look, view(&mut d).render(1, 72.0).unwrap());
    assert_eq!(had, tool("pdftotext", &["-layout"], &mut d));
    // Poppler reads the same structure.
    let s = tool("pdfinfo", &["-struct-text"], &mut d);
    assert!(
        s.contains("H1") && s.contains("Chapter 2") && s.contains("Figure"),
        "{s}"
    );
    facts::fix_tag(&mut d, 5, "Figure", None, Some("A red box")).unwrap();
    facts::fix_tag(&mut d, 3, "H1", Some("H3"), None).unwrap();
    assert!(facts::fix_tag(&mut d, 3, "H1", Some("H2"), None).is_err(), "stale");
    assert!(facts::fix_tag(&mut d, 3, "H3", Some("Script"), None).is_err());
    let t = facts::tags(&d);
    assert_eq!((t[5].alt.as_deref(), t[3].role.as_str()), (Some("A red box"), "H3"));
    let left: Vec<_> = facts::issues(&d).into_iter().map(|i| i.0).collect();
    assert!(left.contains(&"Heading order") && !left.contains(&"Description") && !left.contains(&"Structure"));
    assert!(facts::add_tags(&mut d).is_err());
}
