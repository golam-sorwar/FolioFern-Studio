//! Text in a scan becomes real text: the letters leave the picture, and everything else stays.
use ff_core::*;
use ff_pdf::{
    images,
    rebuild::{rebuild, Rebuild},
    walk, Doc, Pdfium,
};
use image::{DynamicImage, RgbaImage};
use lopdf::{Dictionary, Object, Stream};
use std::process::Command;

const DPI: f32 = 200.0;
const LINES: [&str; 3] = [
    "The bridge over the river Alder was closed",
    "for repairs in March and opened again after",
    "eleven weeks. Traffic used the ferry instead.",
];
const TOP: f32 = 100.0;
const STEP: f32 = 18.0;

fn typed(serif: bool, bold: bool) -> Vec<u8> {
    let font = match (serif, bold) {
        (true, false) => "Times-Roman",
        (true, true) => "Times-Bold",
        (_, false) => "Helvetica",
        _ => "Helvetica-Bold",
    };
    let mut c = format!("0.1 0.1 0.35 rg BT /F 12 Tf 18 TL 60 {} Td\n", 400.0 - TOP);
    LINES.iter().for_each(|l| c += &format!("({l}) Tj T*\n"));
    c += "ET 0.6 0.1 0.1 rg BT /F 12 Tf 60 150 Td (This line stays in the picture) Tj ET\n";
    let mut d = Doc::open(&page(), None).unwrap();
    let id = d.page(0).unwrap();
    let f = Dictionary::from_iter([
        ("Type", Object::Name(b"Font".to_vec())),
        ("Subtype", Object::Name(b"Type1".to_vec())),
        ("BaseFont", Object::Name(font.into())),
    ]);
    d.add_resource(id, "Font", "F", Object::Dictionary(f)).unwrap();
    let name = String::from_utf8(
        d.sub(&d.resources(id), "Font")
            .unwrap()
            .iter()
            .next()
            .unwrap()
            .0
            .clone(),
    )
    .unwrap();
    d.set_page_content(id, c.replace("/F ", &format!("/{name} ")).into_bytes())
        .unwrap();
    d.save().unwrap()
}
fn page() -> Vec<u8> {
    let mut d = lopdf::Document::with_version("1.7");
    let pages = d.new_object_id();
    let kid = d.add_object(Dictionary::from_iter([
        ("Type", Object::Name(b"Page".to_vec())),
        ("Parent", pages.into()),
        ("MediaBox", vec![0.into(), 0.into(), 360.into(), 400.into()].into()),
    ]));
    d.objects.insert(
        pages,
        Dictionary::from_iter([
            ("Type", Object::Name(b"Pages".to_vec())),
            ("Kids", vec![kid.into()].into()),
            ("Count", 1.into()),
        ])
        .into(),
    );
    let root = d.add_object(Dictionary::from_iter([
        ("Type", Object::Name(b"Catalog".to_vec())),
        ("Pages", pages.into()),
    ]));
    d.trailer.set("Root", root);
    let mut b = vec![];
    d.save_to(&mut b).unwrap();
    b
}
fn shown(b: &[u8], page: usize) -> RgbaImage {
    Pdfium::get()
        .unwrap()
        .open(b.to_vec(), None)
        .unwrap()
        .render(page, DPI)
        .unwrap()
}
fn text(b: &[u8]) -> String {
    let v = Pdfium::get().unwrap().open(b.to_vec(), None).unwrap();
    v.text(0).unwrap().plain()
}
fn poppler(b: &[u8]) -> Option<String> {
    let t = tempfile::tempdir().unwrap();
    let f = t.path().join("a.pdf");
    std::fs::write(&f, b).unwrap();
    let o = Command::new("pdftotext")
        .args(["-enc", "UTF-8"])
        .arg(&f)
        .arg("-")
        .output()
        .ok()?;
    Some(String::from_utf8_lossy(&o.stdout).into_owned())
}
/// Two pages that share one picture of the page.
fn scan(img: &RgbaImage, how: &str) -> Vec<u8> {
    let mut d = Doc::open(&page(), None).unwrap();
    let id = d.page(0).unwrap();
    let (w, h) = img.dimensions();
    let pic = match how {
        "jpeg" => images::add_pixels(&mut d, &DynamicImage::ImageRgba8(img.clone()), Some(85)).unwrap(),
        "grey" => images::add_pixels(
            &mut d,
            &DynamicImage::ImageLuma8(DynamicImage::ImageRgba8(img.clone()).to_luma8()),
            None,
        )
        .unwrap(),
        _ => {
            // Black dots of a fax, painted through a stencil.
            let g = DynamicImage::ImageRgba8(img.clone()).to_luma8();
            let row = (w as usize).div_ceil(8);
            let mut v = vec![0u8; row * h as usize];
            for (x, y, p) in g.enumerate_pixels() {
                if p[0] >= 150 {
                    v[y as usize * row + x as usize / 8] |= 0x80 >> (x % 8);
                }
            }
            let dict = Dictionary::from_iter([
                ("Type", Object::Name(b"XObject".to_vec())),
                ("Subtype", Object::Name(b"Image".to_vec())),
                ("Width", (w as i64).into()),
                ("Height", (h as i64).into()),
                ("BitsPerComponent", 1.into()),
                ("ImageMask", true.into()),
            ]);
            d.d.add_object(Stream::new(dict, v))
        }
    };
    let n = d.add_resource(id, "XObject", "Im", pic.into()).unwrap();
    d.set_page_content(id, format!("q 360 0 0 400 0 0 cm 0 g /{n} Do Q").into_bytes())
        .unwrap();
    let two = d.clone_page(id).unwrap();
    d.set_pages(&[id, two]).unwrap();
    d.save().unwrap()
}
/// Boxes as recognition gives them: tight around the ink of each line.
fn boxes(img: &RgbaImage) -> Vec<Area> {
    let k = 72.0 / DPI;
    let paper = |x: u32, y: u32| img.get_pixel(x, y)[0] as i32;
    (0..LINES.len())
        .map(|i| {
            let base = TOP + STEP * i as f32;
            let (top, low) = (((base - 11.0) / k) as u32, ((base + 4.0) / k) as u32);
            let mut b = [u32::MAX, u32::MAX, 0, 0];
            for y in top..low {
                for x in (50.0 / k) as u32..(350.0 / k) as u32 {
                    if paper(x, y) < paper(x, 20) - 60 {
                        b = [b[0].min(x), b[1].min(y), b[2].max(x + 1), b[3].max(y + 1)];
                    }
                }
            }
            Area {
                x: b[0] as f32 * k,
                y: b[1] as f32 * k,
                w: (b[2] - b[0]) as f32 * k,
                h: (b[3] - b[1]) as f32 * k,
            }
        })
        .collect()
}
fn lines(at: &[Area]) -> Vec<RebuiltLine> {
    let l = LINES.iter().zip(at).map(|(t, a)| RebuiltLine {
        text: t.to_string(),
        area: *a,
        recognised: true,
    });
    l.collect()
}
/// Greatest and mean difference outside the changed lines.
fn outside(a: &RgbaImage, b: &RgbaImage, at: &[Area]) -> (u8, f64) {
    let k = 72.0 / DPI;
    let (mut most, mut sum, mut n) = (0u8, 0f64, 0f64);
    for (x, y, p) in a.enumerate_pixels() {
        let (u, v) = (x as f32 * k, y as f32 * k);
        if at
            .iter()
            .any(|r| u > r.x - 5.0 && u < r.right() + 5.0 && v > r.y - 5.0 && v < r.bottom() + 5.0)
        {
            continue;
        }
        let d = (0..3).map(|c| p[c].abs_diff(b.get_pixel(x, y)[c])).max().unwrap();
        most = most.max(d);
        sum += d as f64;
        n += 1.0;
    }
    (most, sum / n)
}

#[test]
fn a_scanned_paragraph_becomes_text_that_can_be_edited() {
    for (how, serif, bold) in [
        ("grey", true, false),
        ("jpeg", false, false),
        ("fax", true, false),
        ("grey", false, true),
        ("fax", false, false),
        ("jpeg", true, true),
    ] {
        let mut img = shown(&typed(serif, bold), 0);
        if how == "jpeg" {
            // The shadow of a phone.
            let w = img.width() as f32;
            for (x, _, p) in img.enumerate_pixels_mut() {
                (0..3).for_each(|c| p[c] = (p[c] as f32 * (1.0 - 0.35 * x as f32 / w)) as u8);
            }
        }
        let at = boxes(&img);
        let before = scan(&img, how);
        assert_eq!(text(&before).trim(), "", "{how}: only a picture");
        let mut d = Doc::open(&before, None).unwrap();
        let q = Rebuild {
            clear: &at,
            paragraphs: &[lines(&at)],
            font: None,
            bold: None,
        };
        rebuild(&mut d, 0, &q).unwrap();
        let after = d.save().unwrap();
        if let Ok(f) = std::env::var("FF_SHOTS") {
            shown(&after, 0).save(format!("{f}/rebuild-{how}.png")).unwrap();
        }

        for t in [Some(text(&after)), poppler(&after)].into_iter().flatten() {
            let t = t.split_whitespace().collect::<Vec<_>>().join(" ");
            assert_eq!(t, LINES.join(" "), "{how}");
        }
        // It is one paragraph for the editor, in letters like those of the scan.
        let d = Doc::open(&after, None).unwrap();
        let c = walk::walk(&d, d.page(0).unwrap()).unwrap();
        let b = ff_pdf::inspect::page_content(&d, 0).unwrap().blocks;
        assert_eq!(b.len(), 1, "{how}: {b:?}");
        assert!(b[0].blocked.is_empty());
        let font = &b[0].fonts[0].name;
        assert_eq!(
            (font.contains("Serif"), font.contains("Bold")),
            (serif, bold),
            "{how}: {font}"
        );
        assert!((c.shows[0].size - 12.0).abs() < 0.6, "{how}: {}", c.shows[0].size);

        // The rest of the page, and the other page with the same picture, stay as they were.
        let (a, b) = (shown(&before, 0), shown(&after, 0));
        let (most, mean) = outside(&a, &b, &at);
        assert!(
            if how == "jpeg" {
                most < 40 && mean < 0.6
            } else {
                most == 0
            },
            "{how}: {most} {mean}"
        );
        assert!(shown(&before, 1) == shown(&after, 1), "{how}: the other page changed");

        // New letters stand where the old ones stood: most ink overlaps.
        let dark = |i: &RgbaImage, x: u32, y: u32| (i.get_pixel(x, y)[1] as i32) < i.get_pixel(x, 20)[1] as i32 - 60;
        let (mut same, mut old) = (0, 0);
        for r in &at {
            let k = DPI / 72.0;
            for y in (r.y * k) as u32..(r.bottom() * k) as u32 {
                for x in (r.x * k) as u32..(r.right() * k) as u32 {
                    if dark(&a, x, y) {
                        old += 1;
                        let near = (x - 1..=x + 1).any(|u| (y - 1..=y + 1).any(|v| dark(&b, u, v)));
                        same += near as u32;
                    }
                }
            }
        }
        assert!(same as f32 > old as f32 * 0.8, "{how}: {same} of {old}");
    }
}

#[test]
fn letters_drawn_as_shapes_can_be_rebuilt_and_photographs_are_refused() {
    // Small filled shapes in a row, and a frame around them.
    let mut c = String::from("0 0.4 0 rg ");
    (0..30).for_each(|i| c += &format!("{} 300 4 8 re f ", 60 + i * 6));
    c += "0 0 0 RG 50 290 200 30 re S";
    let mut d = Doc::open(&page(), None).unwrap();
    let id = d.page(0).unwrap();
    d.set_page_content(id, c.into_bytes()).unwrap();
    let area = Area {
        x: 60.0,
        y: 92.0,
        w: 178.0,
        h: 8.0,
    };
    let line = |t: &str| {
        vec![vec![RebuiltLine {
            text: t.into(),
            area,
            recognised: true,
        }]]
    };
    fn q<'a>(area: &'a Area, p: &'a [Vec<RebuiltLine>]) -> Rebuild<'a> {
        Rebuild {
            clear: std::slice::from_ref(area),
            paragraphs: p,
            font: Some(RebuildFont::Mono),
            bold: Some(true),
        }
    }
    rebuild(&mut d, 0, &q(&area, &line("drawn before"))).unwrap();
    let c = walk::walk(&d, id).unwrap();
    assert_eq!(c.shapes.len(), 1, "the frame stays");
    assert!(c.shows[0].font.name.contains("Mono-Bold"));
    assert_eq!(&*c.shows[0].at.fill, "#006600");

    // Writing over a detailed picture can't be told apart from it, and nothing is painted over it.
    let photo = RgbaImage::from_fn(1000, 1111, |x, y| {
        let v = ((x * 37 + y * 91) ^ (x * y / 7)) as u8;
        image::Rgba([v, v.wrapping_mul(3), v.wrapping_add(80), 255])
    });
    let b = scan(&photo, "jpeg");
    let mut d = Doc::open(&b, None).unwrap();
    assert!(matches!(
        rebuild(&mut d, 0, &q(&area, &line("no"))),
        Err(FfError::UnsupportedEdit { .. })
    ));
    // So is a place without any writing.
    let blank = RgbaImage::from_pixel(1000, 1111, image::Rgba([250, 250, 250, 255]));
    let mut d = Doc::open(&scan(&blank, "grey"), None).unwrap();
    assert!(rebuild(&mut d, 0, &q(&area, &line("no"))).is_err());
}

#[test]
fn recognised_words_behind_the_scan_are_not_found_twice() {
    let img = shown(&typed(true, false), 0);
    let at = boxes(&img);
    let mut d = Doc::open(&scan(&img, "grey"), None).unwrap();
    let id = d.page(0).unwrap();
    let mut layer = ff_pdf::layer::Layer::default();
    let run = |t: &str, area: Area| ff_pdf::layer::Run {
        text: t.into(),
        area,
        rtl: false,
        turn: 0,
        space: true,
    };
    let stays = Area {
        x: 60.0,
        y: 240.0,
        w: 150.0,
        h: 12.0,
    };
    let runs = [run("bridge", at[0]), run("repairs", at[1]), run("kept words", stays)];
    layer.add(&mut d, id, &runs).unwrap();
    layer.finish(&mut d).unwrap();
    let q = Rebuild {
        clear: &at,
        paragraphs: &[lines(&at)],
        font: None,
        bold: None,
    };
    rebuild(&mut d, 0, &q).unwrap();
    let b = d.save().unwrap();
    for t in [Some(text(&b)), poppler(&b)].into_iter().flatten() {
        assert_eq!(t.matches("bridge").count(), 1, "{t}");
        assert_eq!(t.matches("repairs").count(), 1, "{t}");
        assert_eq!(t.matches("kept").count(), 1, "{t}");
    }
}
