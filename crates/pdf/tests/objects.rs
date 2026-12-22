//! Placing, cropping and finding: the page is drawn before and after, and nothing else may change.
use ff_core::*;
use ff_pdf::{edit, inspect, object, Doc, Pdfium};
use image::RgbaImage;
use lopdf::{Dictionary, Object, Stream};

/// A page of 300 × 400 points with a two-coloured picture, a gradient and whatever the content paints.
fn page(content: &str) -> Doc {
    let mut d = Doc::blank();
    let dict = |v: Vec<(&str, Object)>| Dictionary::from_iter(v);
    let name = |n: &str| Object::Name(n.as_bytes().to_vec());
    let nums = |v: &[f32]| Object::Array(v.iter().map(|x| Object::Real(*x as f64)).collect());
    // Left half red, right half blue.
    let pixels: Vec<u8> = (0..20 * 20)
        .flat_map(|i| if i % 20 < 10 { [220, 0, 0] } else { [0, 0, 220] })
        .collect();
    let im = d.d.add_object(Stream::new(
        dict(vec![
            ("Type", name("XObject")),
            ("Subtype", name("Image")),
            ("Width", 20.into()),
            ("Height", 20.into()),
            ("ColorSpace", name("DeviceRGB")),
            ("BitsPerComponent", 8.into()),
        ]),
        pixels,
    ));
    let font = dict(vec![
        ("Type", name("Font")),
        ("Subtype", name("Type1")),
        ("BaseFont", name("Helvetica")),
    ]);
    let shade = dict(vec![
        ("ShadingType", 2.into()),
        ("ColorSpace", name("DeviceRGB")),
        ("Coords", nums(&[0.0, 0.0, 300.0, 0.0])),
        (
            "Function",
            dict(vec![
                ("FunctionType", 2.into()),
                ("Domain", nums(&[0.0, 1.0])),
                ("C0", nums(&[0.0, 1.0, 0.0])),
                ("C1", nums(&[0.0, 0.4, 0.0])),
                ("N", 1.into()),
            ])
            .into(),
        ),
    ]);
    let res = dict(vec![
        ("XObject", dict(vec![("Im", im.into())]).into()),
        ("Font", dict(vec![("F1", font.into())]).into()),
        ("Shading", dict(vec![("Sh", shade.into())]).into()),
    ]);
    let c =
        d.d.add_object(Stream::new(Dictionary::new(), content.as_bytes().to_vec()));
    let root = d.root_id().unwrap();
    let pages =
        d.d.get_object(root)
            .unwrap()
            .as_dict()
            .unwrap()
            .get(b"Pages")
            .unwrap()
            .as_reference()
            .unwrap();
    let p = d.d.add_object(dict(vec![
        ("Type", name("Page")),
        ("Parent", pages.into()),
        ("MediaBox", nums(&[0.0, 0.0, 300.0, 400.0])),
        ("Resources", res.into()),
        ("Contents", c.into()),
    ]));
    let t = d.d.get_object_mut(pages).unwrap().as_dict_mut().unwrap();
    t.set("Kids", Object::Array(vec![p.into()]));
    t.set("Count", 1);
    Doc::open(&d.save().unwrap(), None).unwrap()
}
fn seen(d: &mut Doc) -> RgbaImage {
    let v = Pdfium::get().unwrap().open(d.save().unwrap(), None).unwrap();
    v.render(0, 72.0).unwrap()
}
fn dot(d: &mut Doc, x: u32, y: u32) -> [u8; 3] {
    let p = seen(d).get_pixel(x, y).0;
    [p[0], p[1], p[2]]
}
const RED: [u8; 3] = [220, 0, 0];
const BLUE: [u8; 3] = [0, 0, 220];
const WHITE: [u8; 3] = [255; 3];
fn content(d: &Doc) -> PageContent {
    inspect::page_content(d, 0).unwrap()
}
fn all(d: &Doc) -> Vec<ObjectRef> {
    let c = content(d);
    let r = |kind, index, area| ObjectRef { kind, index, area };
    c.blocks
        .iter()
        .map(|b| r(ObjectKind::Text, b.index, b.area))
        .chain(c.images.iter().map(|i| r(ObjectKind::Picture, i.index, i.area)))
        .chain(c.shapes.iter().map(|s| r(ObjectKind::Shape, s.index, s.area)))
        .collect()
}
fn pictures(d: &Doc) -> Vec<ObjectRef> {
    all(d).into_iter().filter(|r| r.kind == ObjectKind::Picture).collect()
}
fn area(x: f32, y: f32, w: f32, h: f32) -> Area {
    Area { x, y, w, h }
}
fn near(a: Area, b: Area) -> bool {
    [a.x - b.x, a.y - b.y, a.w - b.w, a.h - b.h]
        .iter()
        .all(|v| v.abs() < 0.1)
}
fn crop(d: &mut Doc, i: usize, area: Option<Area>, round: bool) -> Result<()> {
    let r = pictures(d)[i].clone();
    object::change(
        d,
        0,
        &[r],
        &object::Change {
            crop: Some(&Crop { area, round }),
            ..Default::default()
        },
    )
}

#[test]
fn each_thing_gets_its_own_place() {
    let mut d = page(
        "0 1 0 rg 20 300 40 20 re f 1 0 1 rg 90 250 40 40 re f q 60 0 0 60 200 100 cm /Im Do Q BT /F1 14 Tf 30 50 Td (Fern label) Tj ET 0 g 5 5 3 3 re f",
    );
    let r = all(&d);
    assert_eq!(r.len(), 5);
    let quiet = r.iter().find(|r| r.area.w < 4.0).unwrap().clone();
    let r: Vec<ObjectRef> = r.into_iter().filter(|r| r.area.w > 4.0).collect();
    let to: Vec<Area> = r.iter().map(|o| Area { x: 120.0, ..o.area }).collect();
    object::place(&mut d, 0, &r, &to).unwrap();
    let mut d = Doc::open(&d.save().unwrap(), None).unwrap();
    let now = all(&d);
    for t in to.iter().chain([&quiet.area]) {
        assert!(now.iter().any(|n| near(n.area, *t)), "{t:?} in {now:?}");
    }
    assert_eq!(dot(&mut d, 130, 270), RED);
    assert_eq!(dot(&mut d, 125, 90), [0, 255, 0]);
    // Order and number of things on the page are what they were.
    assert_eq!(now.len(), 5);
    assert!(object::place(&mut d, 0, &now[..2], &to[..1]).is_err());
    assert!(object::place(&mut d, 0, &[now[0].clone(), now[0].clone()], &to[..2]).is_err());
}

#[test]
fn pictures_are_cropped_moved_and_shown_whole_again() {
    let src = "1 1 0 rg 0 0 300 400 re f q 100 0 0 100 50 200 cm /Im Do Q 0 0 0 rg 200 20 30 30 re f";
    let yellow = [255, 255, 0];
    let mut d = page(src);
    let whole = seen(&mut d);
    // The picture stands at 50…150 across and 100…200 down.
    crop(&mut d, 0, Some(area(80.0, 120.0, 40.0, 50.0)), false).unwrap();
    assert!(d.warnings.iter().any(|w| w.code == "crop-hides"));
    let mut d = Doc::open(&d.save().unwrap(), None).unwrap();
    assert!(
        near(pictures(&d)[0].area, area(80.0, 120.0, 40.0, 50.0)),
        "{:?}",
        pictures(&d)
    );
    assert_eq!(
        [dot(&mut d, 60, 150), dot(&mut d, 90, 150), dot(&mut d, 110, 150)],
        [yellow, RED, BLUE]
    );

    // It moves as one, and stays below what was painted after it.
    let r = pictures(&d);
    let to = area(180.0, 330.0, 40.0, 50.0);
    object::place(&mut d, 0, &r, &[to]).unwrap();
    let mut d = Doc::open(&d.save().unwrap(), None).unwrap();
    assert!(near(pictures(&d)[0].area, to), "{:?}", pictures(&d));
    assert_eq!([dot(&mut d, 185, 340), dot(&mut d, 215, 340)], [RED, BLUE]);
    assert_eq!(dot(&mut d, 210, 360), [0, 0, 0], "the black box stays on top");
    assert_eq!([dot(&mut d, 172, 340), dot(&mut d, 90, 150)], [yellow, yellow]);

    // To the front it covers the box, still cropped.
    let r = pictures(&d);
    let front = object::Change {
        order: Some(Order::Front),
        ..Default::default()
    };
    object::change(&mut d, 0, &r, &front).unwrap();
    assert_eq!([dot(&mut d, 210, 360), dot(&mut d, 172, 340)], [BLUE, yellow]);

    // Showing it whole and moving it back gives the first page again.
    crop(&mut d, 0, None, false).unwrap();
    let r = pictures(&d);
    assert!(near(r[0].area, area(150.0, 310.0, 100.0, 100.0)), "{r:?}");
    object::place(&mut d, 0, &r, &[area(50.0, 100.0, 100.0, 100.0)]).unwrap();
    let r = pictures(&d);
    object::change(
        &mut d,
        0,
        &r,
        &object::Change {
            order: Some(Order::Front),
            ..Default::default()
        },
    )
    .unwrap();
    assert!(seen(&mut d) == whole);
    assert!(crop(&mut d, 0, None, false).is_err(), "there is nothing left to undo");
    assert!(crop(&mut d, 0, Some(area(0.0, 0.0, 10.0, 10.0)), false).is_err());
}

#[test]
fn an_ellipse_masks_a_picture_and_goes_with_it() {
    let mut d = page("q 100 0 0 100 50 200 cm /Im Do Q");
    crop(&mut d, 0, Some(area(50.0, 100.0, 100.0, 100.0)), true).unwrap();
    assert_eq!([dot(&mut d, 55, 105), dot(&mut d, 95, 150)], [WHITE, RED]);
    let r = pictures(&d);
    object::change(
        &mut d,
        0,
        &r,
        &object::Change {
            to: Some(area(150.0, 250.0, 50.0, 50.0)),
            copy: true,
            ..Default::default()
        },
    )
    .unwrap();
    assert_eq!(pictures(&d).len(), 2);
    assert_eq!(
        [dot(&mut d, 152, 252), dot(&mut d, 170, 275), dot(&mut d, 95, 150)],
        [WHITE, RED, RED]
    );
    let last = pictures(&d)[1].clone();
    object::delete_refs(&mut d, 0, &[last]).unwrap();
    assert_eq!([dot(&mut d, 170, 275), dot(&mut d, 95, 150)], [WHITE, RED]);
}

#[test]
fn a_gradient_can_be_chosen_and_moved() {
    let mut d = page("q 20 300 80 40 re W n /Sh sh Q 0 g 200 20 30 30 re f");
    let r: Vec<ObjectRef> = all(&d)
        .into_iter()
        .filter(|r| near(r.area, area(20.0, 60.0, 80.0, 40.0)))
        .collect();
    assert_eq!(r.len(), 1, "{:?}", all(&d));
    object::place(&mut d, 0, &r, &[area(120.0, 160.0, 80.0, 40.0)]).unwrap();
    assert_eq!(dot(&mut d, 30, 80), WHITE);
    let c = dot(&mut d, 130, 180);
    assert!(c[1] > 200 && c[0] < 20, "{c:?}");
    assert_eq!(dot(&mut d, 210, 370), [0, 0, 0]);
}

#[test]
fn replacing_tells_what_happens_to_every_match() {
    let text =
        "BT /F1 14 Tf 30 300 Td (The fern grows. A fern rests.) Tj 0 -60 Td (No Fern here) Tj 0 -60 Td (ferns) Tj ET";
    let q = |skip: &'static [usize], expect| edit::Replace {
        find: "fern",
        new: "moss",
        skip,
        expect,
        ..Default::default()
    };
    let mut d = page(text);
    let r = edit::find_replace(&mut d, &[0], &q(&[], None)).unwrap();
    assert_eq!((r.done, r.skipped, r.list.len()), (4, 0, 4));
    assert_eq!(
        (
            r.list[1].before.as_str(),
            r.list[1].found.as_str(),
            r.list[1].after.as_str()
        ),
        ("The fern grows. A ", "fern", " rests.")
    );
    let a = r.list[1].areas[0];
    assert!(
        a.x > 130.0 && a.w > 20.0 && a.w < 40.0 && a.y > 80.0 && a.y < 105.0,
        "{a:?}"
    );

    let mut d = page(text);
    let r = edit::find_replace(&mut d, &[0], &q(&[1, 3], Some(4))).unwrap();
    assert_eq!((r.done, r.skipped), (2, 0));
    let b: Vec<String> = content(&d).blocks.into_iter().map(|b| b.text).collect();
    assert_eq!(b, ["The moss grows. A fern rests.", "No moss here", "ferns"]);
    assert_eq!(r.list[3].outcome, Outcome::LeftOut);
    // A list made for another state of the document is refused.
    assert!(edit::find_replace(&mut page(text), &[0], &q(&[], Some(3))).is_err());
    // Macs have a Helvetica with Greek letters, but none has Bangla. Characters the font cannot show are reported and nothing is replaced behind anyone's back.
    let mut d = page(text);
    let before = seen(&mut d);
    let bangla = edit::Replace {
        find: "fern",
        new: "ফার্ন",
        ..Default::default()
    };
    let r = edit::find_replace(&mut d, &[0], &bangla).unwrap();
    assert_eq!((r.done, r.skipped), (0, 4));
    assert!(
        r.list
            .iter()
            .all(|m| m.outcome == Outcome::MissingFont && m.detail.contains("Helvetica")),
        "{:?}",
        r.list
    );
    assert!(seen(&mut d) == before);
}

#[test]
fn pages_say_what_they_are_made_of() {
    let kind = |c: &str| content(&page(c)).kind;
    assert_eq!(kind(""), PageKind::Empty);
    assert_eq!(kind("BT /F1 14 Tf 30 300 Td (Words) Tj ET"), PageKind::Text);
    assert_eq!(kind("q 300 0 0 400 0 0 cm /Im Do Q"), PageKind::Scan);
    assert_eq!(
        kind("q 300 0 0 400 0 0 cm /Im Do Q BT 3 Tr /F1 14 Tf 30 300 Td (Recognised words) Tj ET"),
        PageKind::ScanWithWords
    );
    assert_eq!(kind("q 60 0 0 60 0 0 cm /Im Do Q"), PageKind::Graphics);
    let letters: String = (0..60)
        .map(|i| format!("{} 300 m {} 310 {} 310 {} 300 c f ", i * 4, i * 4, i * 4 + 3, i * 4 + 3))
        .collect();
    assert_eq!(kind(&letters), PageKind::Outlines);
    let c = content(&page("BT /F1 14 Tf 30 300 Td (Words) Tj ET"));
    assert_eq!(
        c.blocks[0].fonts,
        [FontUse {
            name: "Helvetica".into(),
            embedded: false,
            subset: false
        }]
    );
}
