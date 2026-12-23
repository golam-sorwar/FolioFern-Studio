//! Documents that are hard to make smaller: scans with ranges, inks, profiles, masks and shared parts. Every result
//! is read by programs that share no code with the one that wrote it.
use ff_core::*;
use ff_pdf::{
    bitonal, compress,
    doc::{name, Doc},
    draw, forms, images, outline, pages, walk, weigh, Pdfium,
};
use image::{GrayImage, Luma, Rgb, RgbImage};
use lopdf::{Dictionary, Object, ObjectId, Stream};
use std::process::Command;

fn area(x: f32, y: f32, w: f32, h: f32) -> Area {
    Area { x, y, w, h }
}
fn dict<const N: usize>(items: [(&str, Object); N]) -> Dictionary {
    Dictionary::from_iter(items)
}
fn run(program: &str, args: &[&str], pdf: &[u8]) -> String {
    String::from_utf8_lossy(&raw(program, args, pdf)).into_owned()
}
fn raw(program: &str, args: &[&str], pdf: &[u8]) -> Vec<u8> {
    let t = tempfile::tempdir().unwrap();
    std::fs::write(t.path().join("a.pdf"), pdf).unwrap();
    let o = Command::new(program)
        .args(args)
        .current_dir(t.path())
        .output()
        .unwrap_or_else(|e| panic!("{program}: {e}"));
    assert!(
        o.status.success(),
        "{program}: {}{}",
        String::from_utf8_lossy(&o.stdout),
        String::from_utf8_lossy(&o.stderr)
    );
    o.stdout
}
fn sound(pdf: &[u8]) {
    run("qpdf", &["--check", "a.pdf"], pdf);
}
fn shrink(src: &[u8], preset: Preset, max: Option<u64>) -> Result<(Vec<u8>, Vec<Warning>)> {
    compress::compress(src, preset, max, None, None, &|| false)
}
fn has(w: &[Warning], code: &str) -> bool {
    w.iter().any(|w| w.code == code)
}
fn grain(x: u32, y: u32, bits: u32) -> u8 {
    ((x.wrapping_mul(7919) ^ y.wrapping_mul(104_729)).wrapping_mul(2_654_435_761) >> (32 - bits)) as u8
}
/// A page for each picture, which fills the given box.
fn placed(d: &mut Doc, list: &[(ObjectId, [f64; 4])]) {
    let ids: Vec<_> = list
        .iter()
        .map(|_| pages::blank_page(d, 595.0, 842.0, None).unwrap())
        .collect();
    d.set_pages(&ids).unwrap();
    for (page, (id, r)) in ids.iter().zip(list) {
        let key = d.add_resource(*page, "XObject", "Im", (*id).into()).unwrap();
        let c = format!("q {} 0 0 {} {} {} cm /{key} Do Q", r[2], r[3], r[0], r[1]);
        d.set_page_content(*page, c.into_bytes()).unwrap();
    }
}
const FULL: [f64; 4] = [0.0, 0.0, 595.0, 842.0];
fn picture(w: u32, h: u32, bits: i64, space: Object, data: Vec<u8>) -> Stream {
    let mut s = Stream::new(
        dict([
            ("Type", name("XObject")),
            ("Subtype", name("Image")),
            ("Width", (w as i64).into()),
            ("Height", (h as i64).into()),
            ("BitsPerComponent", bits.into()),
            ("ColorSpace", space),
        ]),
        data,
    );
    s.compress().unwrap();
    s
}
/// Mean difference of the drawn pages, in steps of 255.
fn apart(a: &[u8], b: &[u8], dpi: f32) -> f64 {
    let lib = Pdfium::get().unwrap();
    let (a, b) = (lib.open(a.to_vec(), None).unwrap(), lib.open(b.to_vec(), None).unwrap());
    assert_eq!(a.pages, b.pages);
    (0..a.pages)
        .map(|p| {
            let (l, r) = (a.render(p, dpi).unwrap(), b.render(p, dpi).unwrap());
            let sum: u64 = l
                .as_raw()
                .iter()
                .zip(r.as_raw())
                .map(|(a, b)| a.abs_diff(*b) as u64)
                .sum();
            sum as f64 / l.as_raw().len() as f64
        })
        .fold(0.0, f64::max)
}
fn image_of(b: &[u8]) -> Stream {
    let d = Doc::open(b, None).unwrap();
    let s =
        d.d.objects
            .values()
            .filter_map(|o| o.as_stream().ok())
            .filter(|s| s.dict.get(b"Subtype").is_ok_and(|n| n == &name("Image")))
            .max_by_key(|s| s.content.len());
    s.expect("a picture").clone()
}
fn size(s: &Stream) -> (i64, i64) {
    let g = |k: &[u8]| s.dict.get(k).unwrap().as_i64().unwrap();
    (g(b"Width"), g(b"Height"))
}

/// What the made-up invoice says, line by line.
fn invoice_lines() -> Vec<String> {
    let mut l = vec![
        "INVOICE 2026-0417".to_owned(),
        "Harbour Supplies, 14 Quay Street, Millport".to_owned(),
    ];
    l.extend((0..38).map(|n| {
        let price = 1250 + n * 337;
        format!(
            "Item {:05}   Rope, grade {}   {} x {}.{:02}",
            10_000 + n * 1913,
            n % 7 + 1,
            n % 9 + 1,
            price / 100,
            price % 100
        )
    }));
    l.push("Total due within 30 days: 4 316.55".to_owned());
    l
}
/// An A4 colour scan at 300 DPI of about 1.4 MB, with recognised text behind it, a form field, links and a bookmark.
fn invoice(decode: bool) -> Vec<u8> {
    let lines = invoice_lines();
    let mut d = Doc::blank();
    let id = pages::blank_page(&mut d, 595.0, 842.0, None).unwrap();
    d.set_pages(&[id]).unwrap();
    for (i, l) in lines.iter().enumerate() {
        let at = area(50.0, 40.0 + i as f32 * 18.0, 500.0, 16.0);
        draw::add_text(&mut d, 0, &at, l, 9.0, "#1c1c28", false).unwrap();
    }
    let page = Pdfium::get().unwrap().open(d.save().unwrap(), None).unwrap();
    let mut img = image::DynamicImage::ImageRgba8(page.render(0, 300.0).unwrap()).to_rgb8();
    for (x, y, p) in img.enumerate_pixels_mut() {
        // Paper that is not quite white and the grain of a sensor.
        let n = grain(x, y, 4) as i16 - 8;
        for (c, tint) in p.0.iter_mut().zip([4i16, 7, 14]) {
            *c = (*c as i16 - tint + n).clamp(0, 255) as u8;
        }
    }
    let jpeg = (60..=97u8)
        .rev()
        .map(|q| {
            let mut b = vec![];
            image::codecs::jpeg::JpegEncoder::new_with_quality(&mut b, q)
                .encode_image(&img)
                .unwrap();
            b
        })
        .find(|b| b.len() <= 1_400_000)
        .unwrap();
    let mut d = Doc::blank();
    let mut s = Stream::new(
        dict([
            ("Type", name("XObject")),
            ("Subtype", name("Image")),
            ("Width", (img.width() as i64).into()),
            ("Height", (img.height() as i64).into()),
            ("BitsPerComponent", 8.into()),
            ("ColorSpace", name("DeviceRGB")),
            ("Filter", name("DCTDecode")),
        ]),
        jpeg,
    )
    .with_compression(false);
    if decode {
        s.dict
            .set("Decode", Object::Array([0, 1, 0, 1, 0, 1].map(Object::from).to_vec()));
    }
    let x = d.d.add_object(s);
    placed(&mut d, &[(x, FULL)]);
    let page = d.page(0).unwrap();
    let font = dict([
        ("Type", name("Font")),
        ("Subtype", name("Type1")),
        ("BaseFont", name("Helvetica")),
    ]);
    let key = d.add_resource(page, "Font", "Fh", font.into()).unwrap();
    let mut c = String::from_utf8(d.page_content(page).unwrap()).unwrap();
    for (i, l) in lines.iter().enumerate() {
        let y = 842.0 - 40.0 - i as f64 * 18.0 - 11.0;
        c += &format!("BT 3 Tr /{key} 9 Tf 50 {y} Td ({l}) Tj ET\n");
    }
    d.set_page_content(page, c.into_bytes()).unwrap();
    let at = area(380.0, 760.0, 160.0, 24.0);
    forms::add_field(
        &mut d,
        0,
        &at,
        FieldKind::Text,
        "Approved by",
        &[],
        false,
        "Approved by",
    )
    .unwrap();
    outline::add_link(
        &mut d,
        0,
        &area(50.0, 56.0, 200.0, 14.0),
        Some("https://example.org/pay"),
        None,
    )
    .unwrap();
    let mark: OutlineItem = bookmark("Invoice 2026-0417");
    outline::write(&mut d, &[mark]).unwrap();
    d.save().unwrap()
}
fn bookmark(title: &str) -> OutlineItem {
    OutlineItem {
        title: title.into(),
        page: Some(0),
        ..Default::default()
    }
}
/// Numbers that an independent reader recognises in the drawn page.
fn recognised(b: &[u8]) -> Vec<String> {
    let t = tempfile::tempdir().unwrap();
    let v = Pdfium::get().unwrap().open(b.to_vec(), None).unwrap();
    v.render(0, 300.0).unwrap().save(t.path().join("a.png")).unwrap();
    let o = Command::new("tesseract")
        .args(["a.png", "-", "--psm", "6", "--dpi", "300", "-l", "eng"])
        .env("OMP_THREAD_LIMIT", "1")
        .current_dir(t.path())
        .output()
        .expect("tesseract");
    String::from_utf8_lossy(&o.stdout)
        .split_whitespace()
        .map(str::to_owned)
        .collect()
}

#[test]
fn an_invoice_scan_fits_into_half_a_megabyte_with_or_without_a_range() {
    let (plain, ranged) = (invoice(false), invoice(true));
    for (what, src) in [("plain", &plain), ("with a range", &ranged)] {
        assert!((1_300_000..1_500_000).contains(&src.len()), "{}", src.len());
        let (out, w) = shrink(src, Preset::Screen, Some(500_000)).unwrap();
        println!("{what}: {} to {} bytes, {w:?}", src.len(), out.len());
        assert!(out.len() <= 500_000, "{what}: {}", out.len());
        // Most of the allowance is used, or nothing more could be gained.
        assert!(out.len() > 300_000, "{what}: {}", out.len());
        sound(&out);
        // Searchable text, read by Poppler and by PDFium.
        let text = |b: &[u8]| run("pdftotext", &["-layout", "a.pdf", "-"], b);
        assert_eq!(text(src), text(&out));
        assert!(text(&out).contains("Total due within 30 days: 4 316.55"));
        let lib = Pdfium::get().unwrap();
        let plain = |b: &[u8]| lib.open(b.to_vec(), None).unwrap().text(0).unwrap().plain();
        assert_eq!(plain(src), plain(&out));
        // Form, link and bookmark, read by qpdf.
        let all = run("qpdf", &["--json", "a.pdf"], &out);
        for part in ["Approved by", "https://example.org/pay", "Invoice 2026-0417", "/Widget"] {
            assert!(all.contains(part), "{what}: {part} is gone");
        }
        // Every number of the paper can still be read.
        let seen = recognised(&out);
        let numbers: Vec<String> = (0..38).map(|n| (10_000 + n * 1913).to_string()).collect();
        let kept = numbers.iter().filter(|n| seen.contains(n)).count();
        println!("{what}: {kept} of {} item numbers recognised", numbers.len());
        assert!(kept * 100 >= numbers.len() * 95, "{what}: {kept} of {}", numbers.len());
    }
    let (a, b) = (
        shrink(&plain, Preset::Screen, Some(500_000)).unwrap().0,
        shrink(&ranged, Preset::Screen, Some(500_000)).unwrap().0,
    );
    assert_eq!(size(&image_of(&a)), size(&image_of(&b)));
    assert!(
        image_of(&a).content == image_of(&b).content,
        "the same scan gave two results"
    );
}

/// Letters drawn as hard black and white at the given resolution, without any grain.
fn sheet(dpi: f32) -> GrayImage {
    let mut d = Doc::blank();
    let id = pages::blank_page(&mut d, 595.0, 842.0, None).unwrap();
    d.set_pages(&[id]).unwrap();
    for row in 0..44 {
        let line: String = (0..14).map(|c| format!("{:05} ", row * 7919 + c * 6841)).collect();
        let at = area(50.0, 40.0 + row as f32 * 17.0, 500.0, 14.0);
        draw::add_text(&mut d, 0, &at, &line, 8.0, "#000000", false).unwrap();
    }
    let v = Pdfium::get().unwrap().open(d.save().unwrap(), None).unwrap();
    let mut g = image::DynamicImage::ImageRgba8(v.render(0, dpi).unwrap()).to_luma8();
    g.iter_mut().for_each(|v| *v = if *v < 140 { 0 } else { 255 });
    g
}

#[test]
fn black_and_white_scans_get_the_packing_made_for_them() {
    let g = sheet(300.0);
    let bits = bitonal::Bits::from_grey(&g);
    let bw = |invert: bool, stencil: bool| {
        let mut d = Doc::blank();
        let data = if invert {
            bits.data.iter().map(|b| !b).collect()
        } else {
            bits.data.clone()
        };
        let mut s = picture(bits.w, bits.h, 1, name("DeviceGray"), data);
        if invert {
            s.dict.set("Decode", Object::Array(vec![1.into(), 0.into()]));
        }
        if stencil {
            s.dict.remove(b"ColorSpace");
            s.dict.set("ImageMask", Object::Boolean(true));
        }
        let id = d.d.add_object(s);
        placed(&mut d, &[(id, FULL)]);
        d.save().unwrap()
    };
    for (invert, stencil) in [(false, false), (true, false), (false, true)] {
        let src = bw(invert, stencil);
        let (out, w) = shrink(&src, Preset::Lossless, None).unwrap();
        println!("black and white: {} to {}", src.len(), out.len());
        assert!(out.len() * 10 < src.len() * 8, "{} {}", src.len(), out.len());
        assert!(!has(&w, "picture-quality"));
        assert_eq!(apart(&src, &out, 300.0), 0.0, "a point changed");
        sound(&out);
        assert_eq!(images::filter(&Doc::blank(), &image_of(&out)), "CCITTFaxDecode");
        // Another reader draws the same page.
        let mean = |b: &[u8]| raw("pdftoppm", &["-r", "100", "-gray", "a.pdf"], b);
        assert!(mean(&src) == mean(&out), "Poppler sees something else");
        // This program can still read the picture afterwards.
        if !stencil {
            let d = Doc::open(&out, None).unwrap();
            let read = images::pixels(&d, &image_of(&out)).unwrap().unwrap().to_luma8();
            assert!(read == g);
        }
    }
}

#[test]
fn a_very_fine_black_and_white_scan_loses_points_but_not_its_figures() {
    let g = sheet(600.0);
    let bits = bitonal::Bits::from_grey(&g);
    let mut d = Doc::blank();
    let id =
        d.d.add_object(picture(bits.w, bits.h, 1, name("DeviceGray"), bits.data));
    placed(&mut d, &[(id, FULL)]);
    let src = d.save().unwrap();
    let (exact, _) = shrink(&src, Preset::High, None).unwrap();
    assert_eq!(size(&image_of(&exact)), (g.width() as i64, g.height() as i64));
    let (out, w) = shrink(&src, Preset::Screen, None).unwrap();
    println!(
        "600 DPI: {} exact {} fewer points {}",
        src.len(),
        exact.len(),
        out.len()
    );
    let s = image_of(&out);
    assert_eq!(size(&s).0, 2479, "300 DPI");
    assert_eq!(s.dict.get(b"BitsPerComponent").unwrap().as_i64().unwrap(), 1);
    assert!(out.len() < exact.len() && has(&w, "picture-quality"));
    let figures = |b: &[u8]| {
        let v = recognised(b);
        v.into_iter()
            .filter(|s| s.len() == 5 && s.bytes().all(|b| b.is_ascii_digit()))
            .collect::<std::collections::HashSet<_>>()
    };
    let (a, b) = (figures(&src), figures(&out));
    assert!(
        a.len() > 100 && a.intersection(&b).count() * 100 >= a.len() * 95,
        "{} {}",
        a.len(),
        a.intersection(&b).count()
    );
}

fn photo(w: u32, h: u32) -> RgbImage {
    RgbImage::from_fn(w, h, |x, y| {
        let s = |k: f32| ((x as f32 / k).sin() * (y as f32 / k).cos() * 90.0 + 120.0) as u8;
        let g = grain(x, y, 4);
        Rgb([s(97.0) + g, s(61.0) + g, s(143.0) + g])
    })
}
/// A minimal profile is not enough for a renderer, so spaces with a known alternative are described instead.
fn lab() -> Object {
    Object::Array(vec![
        name("Lab"),
        dict([
            ("WhitePoint", Object::Array(vec![0.9505.into(), 1.into(), 1.089.into()])),
            (
                "Range",
                Object::Array(vec![(-100).into(), 100.into(), (-100).into(), 100.into()]),
            ),
        ])
        .into(),
    ])
}

#[test]
fn pictures_in_many_colour_spaces_shrink_and_look_the_same() {
    let (w, h) = (1200u32, 900u32);
    let rgb = photo(w, h);
    let predicted = |s: &mut Stream, colours: i64| {
        // Rows with a predictor, as most programs write them.
        let row = w as usize * colours as usize;
        let plain = s.decompressed_content().unwrap();
        let mut data = vec![];
        for r in plain.chunks(row) {
            data.push(0);
            data.extend(r);
        }
        s.dict.remove(b"Filter");
        s.set_content(data);
        s.compress().unwrap();
        s.dict.set(
            "DecodeParms",
            dict([
                ("Predictor", 15.into()),
                ("Colors", colours.into()),
                ("Columns", (w as i64).into()),
            ]),
        );
    };
    let ink: Vec<u8> = rgb
        .pixels()
        .flat_map(|p| [255 - p[0], 255 - p[1], 255 - p[2], 0])
        .collect();
    let mut cmyk = picture(w, h, 8, name("DeviceCMYK"), ink.clone());
    predicted(&mut cmyk, 4);
    let mut turned = picture(w, h, 8, name("DeviceCMYK"), ink.iter().map(|v| 255 - v).collect());
    turned.dict.set(
        "Decode",
        Object::Array([1, 0, 1, 0, 1, 0, 1, 0].map(Object::from).to_vec()),
    );
    let deep = picture(
        w,
        h,
        16,
        name("DeviceRGB"),
        rgb.as_raw().iter().flat_map(|v| [*v, *v]).collect(),
    );
    let lab = picture(w, h, 8, lab(), rgb.as_raw().clone());
    // A palette whose colours are inks; the grain keeps it from being a drawing.
    let palette: Vec<u8> = (0..=255u8).flat_map(|v| [v, v / 2, 255 - v, 0]).collect();
    let indexed = picture(
        w,
        h,
        8,
        Object::Array(vec![
            name("Indexed"),
            name("DeviceCMYK"),
            255.into(),
            Object::String(palette, lopdf::StringFormat::Hexadecimal),
        ]),
        rgb.pixels().map(|p| p[0]).collect(),
    );
    for (what, s, inks) in [
        ("inks with a predictor", cmyk, true),
        ("inks the other way round", turned, true),
        ("16 bits", deep, false),
        ("Lab", lab, false),
        ("palette of inks", indexed, true),
    ] {
        let mut d = Doc::blank();
        let id = d.d.add_object(s);
        placed(&mut d, &[(id, [60.0, 100.0, 288.0, 216.0])]);
        let src = d.save().unwrap();
        let (out, w) = shrink(&src, Preset::Screen, None).unwrap();
        println!(
            "{what}: {} to {} bytes, {:.2} apart",
            src.len(),
            out.len(),
            apart(&src, &out, 72.0)
        );
        assert!(out.len() * 4 < src.len(), "{what}: {} {}", src.len(), out.len());
        assert!(apart(&src, &out, 72.0) < 1.5, "{what}: {}", apart(&src, &out, 72.0));
        assert!(has(&w, "converted-rgb"), "{what}: {w:?}");
        assert_eq!(size(&image_of(&out)).0, 600, "{what}: 150 DPI");
        sound(&out);
        // For printing, inks stay inks.
        let (print, w) = shrink(&src, Preset::Print, Some(src.len() as u64)).unwrap();
        assert!(!has(&w, "converted-rgb"), "{what}: {w:?}");
        let (print, w2) = if inks {
            shrink(&src, Preset::Print, None).unwrap()
        } else {
            (print, w)
        };
        assert!(!inks || !has(&w2, "converted-rgb"));
        assert!(
            !inks
                || image_of(&print)
                    .dict
                    .get(b"ColorSpace")
                    .is_ok_and(|c| c != &name("DeviceRGB"))
        );
    }
}

#[test]
fn spot_colours_and_colour_keys_are_left_alone_and_said_so() {
    let (w, h) = (900u32, 900u32);
    let grey: Vec<u8> = photo(w, h).pixels().map(|p| p[0]).collect();
    let mut d = Doc::blank();
    let tint = d.add_stream(
        dict([
            ("FunctionType", 2.into()),
            ("Domain", Object::Array(vec![0.into(), 1.into()])),
            ("C0", Object::Array(vec![0.into(), 0.into(), 0.into(), 0.into()])),
            ("C1", Object::Array(vec![0.into(), 1.into(), 1.into(), 0.into()])),
            ("N", 1.into()),
        ]),
        vec![],
    );
    let spot = Object::Array(vec![
        name("Separation"),
        name("Harbour Red"),
        name("DeviceCMYK"),
        tint.into(),
    ]);
    let spot = d.d.add_object(picture(w, h, 8, spot, grey.clone()));
    let mut keyed = picture(w, h, 8, name("DeviceGray"), grey);
    keyed.dict.set("Mask", Object::Array(vec![250.into(), 255.into()]));
    let keyed = d.d.add_object(keyed);
    placed(&mut d, &[(spot, [50.0; 4]), (keyed, [50.0; 4])]);
    let src = d.save().unwrap();
    let (out, w) = shrink(&src, Preset::Smallest, None).unwrap();
    assert!(!has(&w, "converted-rgb") && !has(&w, "picture-quality"), "{w:?}");
    assert_eq!(apart(&src, &out, 150.0), 0.0);
    let ask = SizeAsk {
        preset: Preset::Smallest,
        limited: false,
        dpi: None,
        quality: None,
    };
    let r = weigh::weigh(&src, None, &ask).unwrap();
    let why: Vec<_> = r.items.iter().map(|i| i.reason).collect();
    assert!(
        why.contains(&SizeReason::SpotColours) && why.contains(&SizeReason::ColourKey),
        "{why:?}"
    );
}

#[test]
fn soft_masks_shrink_with_their_pictures() {
    let (w, h) = (1500u32, 1500u32);
    let soft = GrayImage::from_fn(w, h, |x, y| {
        let d = (x as f32 - 750.0).hypot(y as f32 - 750.0);
        Luma([((740.0 - d) * 0.6).clamp(0.0, 240.0) as u8 + grain(x, y, 3)])
    });
    let mut d = Doc::blank();
    let mask = d.d.add_object(picture(w, h, 8, name("DeviceGray"), soft.into_raw()));
    let mut s = picture(w, h, 8, name("DeviceRGB"), photo(w, h).into_raw());
    s.dict.set("SMask", mask);
    let id = d.d.add_object(s);
    placed(&mut d, &[(id, [100.0, 100.0, 288.0, 288.0])]);
    let src = d.save().unwrap();
    let (out, _) = shrink(&src, Preset::Screen, None).unwrap();
    let o = Doc::open(&out, None).unwrap();
    let base =
        o.d.objects
            .values()
            .filter_map(|o| o.as_stream().ok())
            .find(|s| s.dict.has(b"SMask"))
            .unwrap();
    let mask = o.key(&base.dict, "SMask").unwrap().as_stream().unwrap();
    assert_eq!((size(base), size(mask)), ((600, 600), (600, 600)));
    println!("soft mask: {} to {}", src.len(), out.len());
    assert!(out.len() * 5 < src.len() && apart(&src, &out, 72.0) < 1.5);
    sound(&out);
}

#[test]
fn a_shared_picture_is_stored_and_counted_once() {
    let mut d = Doc::blank();
    let s = picture(800, 600, 8, name("DeviceRGB"), photo(800, 600).into_raw());
    let one = d.d.add_object(s.clone());
    // The same picture stored a second time, with a mask that is also stored twice.
    let mask = picture(800, 600, 8, name("DeviceGray"), vec![200; 480_000]);
    let twice: Vec<_> = (0..2)
        .map(|_| {
            let m = d.d.add_object(mask.clone());
            let mut s = s.clone();
            s.dict.set("SMask", m);
            d.d.add_object(s)
        })
        .collect();
    let r = [60.0, 100.0, 400.0, 300.0];
    placed(&mut d, &[(one, r), (one, r), (twice[0], r), (twice[1], r)]);
    let src = d.save().unwrap();
    let ask = SizeAsk {
        preset: Preset::Lossless,
        limited: false,
        dpi: None,
        quality: None,
    };
    let report = weigh::weigh(&src, None, &ask).unwrap();
    assert_eq!(report.total, src.len() as u64);
    assert_eq!(report.shares.iter().map(|s| s.bytes).sum::<u64>(), report.total);
    let first = report.items.iter().find(|i| i.shared == 2).expect("the shared one");
    assert_eq!(first.pages, [0, 1]);
    assert!(first.reason == SizeReason::Lossless, "{first:?}");
    assert!(report.repeated > 0);
    let (out, _) = shrink(&src, Preset::Lossless, None).unwrap();
    let after = weigh::weigh(&out, None, &ask).unwrap();
    assert_eq!(after.repeated, 0);
    let big = |r: &SizeReport| {
        r.items
            .iter()
            .filter(|i| i.width == 800 && i.kind != SizeKind::Mask)
            .count()
    };
    assert_eq!((big(&report), big(&after)), (3, 2));
    assert_eq!(apart(&src, &out, 100.0), 0.0);
}

/// Whole fonts, one written with single bytes and one with double bytes.
fn wordy(form: bool) -> Vec<u8> {
    let file = |n: &str| std::fs::read(format!("{}/../../assets/fonts/{n}.ttf", env!("CARGO_MANIFEST_DIR"))).unwrap();
    let mut d = Doc::blank();
    let p = pages::blank_page(&mut d, 595.0, 842.0, None).unwrap();
    d.set_pages(&[p]).unwrap();
    let program = |d: &mut Doc, n: &str, flags: i64| {
        let b = file(n);
        let f = d.add_stream(dict([("Length1", (b.len() as i64).into())]), b);
        let desc = dict([
            ("Type", name("FontDescriptor")),
            ("FontName", name(n)),
            ("Flags", flags.into()),
            (
                "FontBBox",
                Object::Array(vec![(-200).into(), (-300).into(), 1200.into(), 1000.into()]),
            ),
            ("ItalicAngle", 0.into()),
            ("Ascent", 905.into()),
            ("Descent", (-212).into()),
            ("CapHeight", 700.into()),
            ("StemV", 80.into()),
            ("FontFile2", f.into()),
        ]);
        d.d.add_object(desc)
    };
    let sans = program(&mut d, "LiberationSans-Regular", 32);
    let simple = d.d.add_object(dict([
        ("Type", name("Font")),
        ("Subtype", name("TrueType")),
        ("BaseFont", name("LiberationSans-Regular")),
        ("Encoding", name("WinAnsiEncoding")),
        ("FirstChar", 32.into()),
        ("LastChar", 255.into()),
        ("Widths", Object::Array(vec![556.into(); 224])),
        ("FontDescriptor", sans.into()),
    ]));
    let serif = program(&mut d, "LiberationSerif-Italic", 4);
    let b = file("LiberationSerif-Italic");
    let face = rustybuzz_face(&b);
    let glyph = |c: char| face(c);
    let cid = d.d.add_object(dict([
        ("Type", name("Font")),
        ("Subtype", name("CIDFontType2")),
        ("BaseFont", name("LiberationSerif-Italic")),
        (
            "CIDSystemInfo",
            dict([
                ("Registry", Object::string_literal("Adobe")),
                ("Ordering", Object::string_literal("Identity")),
                ("Supplement", 0.into()),
            ])
            .into(),
        ),
        ("FontDescriptor", serif.into()),
        ("DW", 500.into()),
        ("CIDToGIDMap", name("Identity")),
    ]));
    let mut map = String::from("begincmap\n1 begincodespacerange\n<0000> <FFFF>\nendcodespacerange\n");
    let letters: Vec<char> = (' '..='~').chain("éàüßñ".chars()).collect();
    for part in letters.chunks(100) {
        map += &format!("{} beginbfchar\n", part.len());
        for c in part {
            map += &format!("<{:04X}> <{:04X}>\n", glyph(*c), *c as u32);
        }
        map += "endbfchar\n";
    }
    map += "endcmap\n";
    let map = d.add_stream(Dictionary::new(), map.into_bytes());
    let double = d.d.add_object(dict([
        ("Type", name("Font")),
        ("Subtype", name("Type0")),
        ("BaseFont", name("LiberationSerif-Italic")),
        ("Encoding", name("Identity-H")),
        ("DescendantFonts", Object::Array(vec![cid.into()])),
        ("ToUnicode", map.into()),
    ]));
    let f1 = d.add_resource(p, "Font", "Fs", simple.into()).unwrap();
    let f2 = d.add_resource(p, "Font", "Fd", double.into()).unwrap();
    let hex: String = "Déjà vu, señor Müßig"
        .chars()
        .map(|c| format!("{:04X}", glyph(c)))
        .collect();
    let c = format!(
        "BT /{f1} 16 Tf 60 700 Td (Harbour caf\\351 opens at 9.30) Tj ET BT /{f2} 22 Tf 60 640 Td <{hex}> Tj ET"
    );
    d.set_page_content(p, c.into_bytes()).unwrap();
    if form {
        let at = area(60.0, 300.0, 200.0, 24.0);
        forms::add_field(&mut d, 0, &at, FieldKind::Text, "Name", &[], false, "Name").unwrap();
        let root = d.root_id().unwrap();
        let mut a = d.sub(d.catalog().unwrap(), "AcroForm").unwrap().clone();
        let mut dr = d.sub(&a, "DR").cloned().unwrap_or_default();
        let mut fonts = d.sub(&dr, "Font").cloned().unwrap_or_default();
        fonts.set("Own", simple);
        dr.set("Font", fonts);
        a.set("DR", dr);
        d.dict_mut(root).unwrap().set("AcroForm", a);
    }
    d.save().unwrap()
}
/// Glyph numbers of a TrueType file, through a second copy of the reader.
fn rustybuzz_face(b: &[u8]) -> impl Fn(char) -> u32 + '_ {
    let u16_at = move |at: usize| u16::from_be_bytes([b[at], b[at + 1]]) as usize;
    let u32_at = move |at: usize| u32::from_be_bytes(b[at..at + 4].try_into().unwrap()) as usize;
    let cmap = (0..u16_at(4))
        .map(|i| 12 + i * 16)
        .find(|e| &b[*e..*e + 4] == b"cmap")
        .map(|e| u32_at(e + 8))
        .unwrap();
    let table = (0..u16_at(cmap + 2))
        .map(|i| cmap + u32_at(cmap + 4 + i * 8 + 4))
        .find(|t| u16_at(*t) == 4)
        .unwrap();
    move |c| {
        let (c, n) = (c as usize, u16_at(table + 6));
        for s in 0..n / 2 {
            let (end, start) = (u16_at(table + 14 + s * 2), u16_at(table + 16 + n + s * 2));
            if c <= end {
                assert!(c >= start, "no glyph");
                let (delta, at) = (u16_at(table + 16 + 2 * n + s * 2), table + 16 + 3 * n + s * 2);
                let off = u16_at(at);
                return if off == 0 {
                    ((c + delta) % 65536) as u32
                } else {
                    ((u16_at(at + off + (c - start) * 2) + delta) % 65536) as u32
                };
            }
        }
        panic!("no glyph")
    }
}

#[test]
fn unused_letters_leave_fonts_only_for_a_limit_and_never_a_form() {
    let src = wordy(false);
    // Letters stay for later changes until somebody asks for a small file.
    let (kept, w) = shrink(&src, Preset::Screen, None).unwrap();
    assert!(!has(&w, "fonts-trimmed") && kept.len() > 200_000, "{}", kept.len());
    let (out, w) = shrink(&src, Preset::Screen, Some(100_000)).unwrap();
    println!("fonts: {} to {} bytes", src.len(), out.len());
    assert!(
        has(&w, "fonts-trimmed") && !has(&w, "picture-quality") && out.len() <= 100_000,
        "{w:?}"
    );
    assert_eq!(apart(&src, &out, 200.0), 0.0);
    sound(&out);
    let text = run("pdftotext", &["-layout", "a.pdf", "-"], &out);
    assert!(
        text.contains("Harbour café opens at 9.30") && text.contains("Déjà vu, señor Müßig"),
        "{text}"
    );
    let fonts = run("pdffonts", &["a.pdf"], &out);
    assert_eq!(fonts.matches("+Liberation").count(), 2, "{fonts}");
    // Poppler draws the same page.
    let draw = |b: &[u8]| raw("pdftoppm", &["-r", "120", "-gray", "a.pdf"], b);
    assert!(draw(&src) == draw(&out));
    // The font of a form keeps all letters, because an answer may need them.
    let src = wordy(true);
    let (out, _) = shrink(&src, Preset::Smallest, None).unwrap();
    let ask = SizeAsk {
        preset: Preset::Smallest,
        limited: true,
        dpi: None,
        quality: None,
    };
    let r = weigh::weigh(&out, None, &ask).unwrap();
    let whole = r
        .items
        .iter()
        .find(|i| i.name == "LiberationSans-Regular")
        .expect("the form font");
    assert!(
        whole.reason == SizeReason::FormFont && whole.bytes > 100_000,
        "{whole:?}"
    );
    assert!(!r.items.iter().any(|i| i.name.contains("Serif") && i.bytes > 50_000));
}

/// Fonts made by other programs, two-byte and compact ones too, after most of the text was taken away.
#[test]
fn letters_of_removed_text_leave_every_kind_of_font() {
    for n in ["typeset", "writer", "browser", "arabic"] {
        let mut d = Doc::open(
            &std::fs::read(format!("{}/tests/made/{n}.pdf", env!("CARGO_MANIFEST_DIR"))).unwrap(),
            None,
        )
        .unwrap();
        for p in d.page_ids() {
            let mut ops = walk::decode(&d.page_content(p).unwrap()).unwrap();
            let mut k = 0;
            ops.retain(|o| {
                let show = matches!(o.operator.as_str(), "Tj" | "TJ");
                k += usize::from(show);
                !show || k % 8 == 1
            });
            d.set_page_content(p, walk::encode(ops).unwrap()).unwrap();
        }
        let src = d.save().unwrap();
        let (exact, _) = shrink(&src, Preset::Lossless, None).unwrap();
        let (out, w) = shrink(&src, Preset::Smallest, None).unwrap();
        println!("{n}: {} exact, {} without spare letters", exact.len(), out.len());
        assert!(has(&w, "fonts-trimmed") && out.len() < exact.len(), "{n}: {w:?}");
        assert_eq!(apart(&src, &out, 150.0), 0.0, "{n}");
        sound(&out);
        assert_eq!(
            run("pdftotext", &["a.pdf", "-"], &src),
            run("pdftotext", &["a.pdf", "-"], &out),
            "{n}"
        );
        let draw = |b: &[u8]| raw("pdftoppm", &["-r", "100", "-gray", "a.pdf"], b);
        assert!(draw(&src) == draw(&out), "{n}: Poppler sees something else");
        // Nobody is offered letters that are gone.
        let o = Doc::open(&out, None).unwrap();
        let c = walk::walk(&o, o.page(0).unwrap()).unwrap();
        let said: String = c
            .shows
            .iter()
            .flat_map(|s| &s.glyphs)
            .map(|g| g.text.as_str())
            .collect();
        let font = &c.shows.iter().max_by_key(|s| s.glyphs.len()).unwrap().font;
        let offered = ('!'..='~').filter(|l| font.encode(*l).is_some());
        assert!(
            font.subset && offered.clone().all(|l| said.contains(l)),
            "{n}: {:?}",
            offered.collect::<String>()
        );
    }
}

/// Fonts of other programs, among them compact ones, survive or are left alone.
#[test]
fn made_up_documents_look_the_same_after_strong_compression() {
    let folder = format!("{}/tests/made", env!("CARGO_MANIFEST_DIR"));
    for e in std::fs::read_dir(folder).unwrap() {
        let p = e.unwrap().path();
        if p.extension().is_none_or(|e| e != "pdf") {
            continue;
        }
        let src = std::fs::read(&p).unwrap();
        let (out, w) = shrink(&src, Preset::Smallest, None).unwrap();
        println!(
            "{}: {} to {} {:?}",
            p.file_name().unwrap().display(),
            src.len(),
            out.len(),
            w.iter().map(|w| &w.code).collect::<Vec<_>>()
        );
        assert!(apart(&src, &out, 110.0) < 1.0, "{}", p.display());
        sound(&out);
        assert_eq!(
            run("pdftotext", &["a.pdf", "-"], &src),
            run("pdftotext", &["a.pdf", "-"], &out)
        );
    }
}

/// Chosen values are the lowest accepted, also when pages become pictures.
#[test]
fn a_rebuild_never_goes_below_the_accepted_quality() {
    let src = invoice(false);
    let rebuild = |max, dpi, q| compress::compress(&src, Preset::Reconstruct, max, dpi, q, &|| false);
    let floor = rebuild(None, Some(120.0), Some(50)).unwrap().0.len() as u64;
    let (out, w) = rebuild(Some(floor + 40_000), Some(120.0), Some(50)).unwrap();
    assert!(has(&w, "reconstructed") && out.len() as u64 <= floor + 40_000);
    assert!(size(&image_of(&out)).0 >= 991, "{:?}", size(&image_of(&out)));
    match rebuild(Some(floor / 2), Some(120.0), Some(50)) {
        Err(FfError::SizeUnreachable {
            smallest_bytes,
            dpi: Some(120),
            quality: Some(50),
            ..
        }) => {
            assert!(smallest_bytes.abs_diff(floor) < 200, "{smallest_bytes} {floor}")
        }
        r => panic!("{:?}", r.map(|r| r.0.len())),
    }
    let (tiny, _) = rebuild(Some(floor / 2), None, None).unwrap();
    assert!(tiny.len() as u64 <= floor / 2);
}

#[test]
fn a_report_says_what_is_large_and_what_a_rebuild_would_lose() {
    let src = invoice(true);
    let ask = |preset, limited, dpi| SizeAsk {
        preset,
        limited,
        dpi,
        quality: None,
    };
    let r = weigh::weigh(&src, None, &ask(Preset::Screen, false, None)).unwrap();
    assert_eq!(r.shares.iter().map(|s| s.bytes).sum::<u64>(), r.total);
    assert_eq!(r.shares[0].kind, SizeKind::Scan);
    let i = &r.items[0];
    assert_eq!(
        (i.kind, i.dpi, i.reason),
        (SizeKind::Scan, Some(300), SizeReason::Shrinks)
    );
    assert!(i.after.is_some_and(|n| n < i.bytes / 2), "{i:?}");
    let l = &r.losses;
    assert_eq!((l.text_pages, l.links, l.fields, l.bookmarks), (1, 1, 1, 1), "{l:?}");
    // After compressing as far as small print allows, the report names that as the reason.
    let (out, _) = shrink(&src, Preset::Smallest, None).unwrap();
    let after = weigh::weigh(&out, None, &ask(Preset::Smallest, false, None)).unwrap();
    assert_eq!(after.items[0].reason, SizeReason::Readable, "{:?}", after.items[0]);
    let lower = weigh::weigh(&out, None, &ask(Preset::Smallest, false, Some(72.0))).unwrap();
    assert_eq!(lower.items[0].reason, SizeReason::Shrinks);
}
