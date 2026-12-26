//! Compression of documents: limits, the lowest quality a person accepts, and what must stay exact.
use ff_core::*;
use ff_pdf::{compress, draw, images, pages, Doc, Pdfium};
use image::{Rgb, RgbImage};

fn area(x: f32, y: f32, w: f32, h: f32) -> Area {
    Area { x, y, w, h }
}
fn file(img: &image::DynamicImage, f: image::ImageFormat) -> Vec<u8> {
    let mut c = std::io::Cursor::new(vec![]);
    img.write_to(&mut c, f).unwrap();
    c.into_inner()
}
/// Smooth shapes with grain, which behaves like a photograph.
fn photo(w: u32, h: u32, seed: u32) -> image::DynamicImage {
    RgbImage::from_fn(w, h, |x, y| {
        let g = (x.wrapping_mul(7919).wrapping_add(seed) ^ y.wrapping_mul(104_729)).wrapping_mul(2_654_435_761) >> 28;
        let s = |k: f32| ((x as f32 / k + seed as f32).sin() * (y as f32 / k).cos() * 90.0 + 120.0) as u8;
        Rgb([s(37.0) + g as u8, s(61.0) + g as u8, s(23.0) + g as u8])
    })
    .into()
}
/// A page per list, each picture filling the given box.
fn document(list: &[Vec<(Area, Vec<u8>)>]) -> Vec<u8> {
    let mut d = Doc::blank();
    let ids: Vec<_> = list
        .iter()
        .map(|_| pages::blank_page(&mut d, 595.0, 842.0, None).unwrap())
        .collect();
    d.set_pages(&ids).unwrap();
    for (p, items) in list.iter().enumerate() {
        let line = format!("Page {} of the walking guide", p + 1);
        draw::add_text(&mut d, p, &area(40.0, 20.0, 400.0, 40.0), &line, 14.0, "#000000", false).unwrap();
        for (a, b) in items {
            draw::add_image(&mut d, p, a, b, 1.0).unwrap();
        }
    }
    d.save().unwrap()
}
fn shrink(
    src: &[u8],
    preset: Preset,
    max: Option<u64>,
    dpi: Option<f32>,
    q: Option<u8>,
) -> Result<(Vec<u8>, Vec<Warning>)> {
    compress::compress(src, preset, max, dpi, q, &|| false)
}
fn scenery() -> Vec<u8> {
    let b = file(&photo(1650, 1650, 3), image::ImageFormat::Png);
    document(&[vec![(area(60.0, 100.0, 396.0, 396.0), b)]])
}

/// A limit between two fixed steps is used up, not answered with the next smaller step.
#[test]
fn a_limit_between_two_steps_is_used_up() {
    let src = scenery();
    let step = |q| {
        shrink(&src, Preset::Screen, None, Some(150.0), Some(q))
            .unwrap()
            .0
            .len() as u64
    };
    let (low, high) = (step(60), step(75));
    let max = (low + high) / 2;
    let out = shrink(&src, Preset::Screen, Some(max), None, None).unwrap().0.len() as u64;
    assert!(out <= max, "{out} > {max}");
    assert!(out > low && out as f64 > max as f64 * 0.95, "{low} < {out} <= {max}");
}

/// The lowest quality and resolution a person accepts win over the size limit.
#[test]
fn a_limit_never_goes_below_the_accepted_quality() {
    let src = scenery();
    let floor = shrink(&src, Preset::Screen, None, Some(200.0), Some(80))
        .unwrap()
        .0
        .len() as u64;
    match shrink(&src, Preset::Screen, Some(floor / 2), Some(200.0), Some(80)) {
        Err(FfError::SizeUnreachable {
            smallest_bytes,
            max_bytes,
            ..
        }) => {
            assert_eq!(max_bytes, floor / 2);
            assert!(smallest_bytes.abs_diff(floor) < 200, "{smallest_bytes} {floor}");
        }
        r => panic!("went below the accepted quality: {:?}", r.map(|r| r.0.len())),
    }
}

/// Eight pages of a made-up form with a photograph each, far larger than an upload page takes.
fn portal() -> Vec<u8> {
    let mut d = Doc::blank();
    let ids: Vec<_> = (0..8)
        .map(|_| pages::blank_page(&mut d, 595.0, 842.0, None).unwrap())
        .collect();
    d.set_pages(&ids).unwrap();
    for p in 0..ids.len() {
        for (i, line) in portal_lines(p).iter().enumerate() {
            let at = area(50.0, 40.0 + 24.0 * i as f32, 480.0, 20.0);
            draw::add_text(&mut d, p, &at, line, 11.0, "#000000", false).unwrap();
        }
        let sheet = file(&photo(1200, 1500, p as u32), image::ImageFormat::Jpeg);
        draw::add_image(&mut d, p, &area(50.0, 160.0, 495.0, 585.0), &sheet, 1.0).unwrap();
    }
    d.save().unwrap()
}
fn portal_lines(p: usize) -> [String; 3] {
    let n = p + 1;
    [
        format!("Application {} page {n} of 8", 4000 + n * 17),
        format!("Applicant Ada Example, item {}", n * 31),
        format!("Declared amount {}.50 EUR", 100 * n),
    ]
}
fn outside(program: &str, args: &[&str], pdf: &[u8]) -> String {
    let t = tempfile::tempdir().unwrap();
    std::fs::write(t.path().join("a.pdf"), pdf).unwrap();
    let o = std::process::Command::new(program)
        .args(args)
        .current_dir(t.path())
        .output()
        .unwrap_or_else(|e| panic!("{program}: {e}"));
    assert!(o.status.success(), "{program}: {}", String::from_utf8_lossy(&o.stderr));
    String::from_utf8_lossy(&o.stdout).into_owned()
}

/// Upload pages often take half a megabyte. The document fits, or the size that is possible is named.
#[test]
fn a_long_form_fits_under_an_upload_limit_with_all_its_pages_and_words() {
    const LIMIT: u64 = 500_000;
    let src = portal();
    assert!(src == portal(), "the made-up file is the same every time");
    assert!(src.len() > 1_500_000, "{}", src.len());
    let (out, told) = shrink(&src, Preset::Screen, Some(LIMIT), None, None).unwrap();
    println!("{} to {} bytes, {told:?}", src.len(), out.len());
    assert!(out.len() as u64 <= LIMIT, "{}", out.len());
    assert!(has(&told, "picture-quality"), "{told:?}");

    // Programs that share no code with the one that wrote it read the result.
    outside("qpdf", &["--check", "a.pdf"], &out);
    assert_eq!(outside("qpdf", &["--show-npages", "a.pdf"], &out).trim(), "8");
    let text = outside("pdftotext", &["-layout", "a.pdf", "-"], &out);
    let sheets: Vec<&str> = text.split_terminator('\u{c}').collect();
    assert_eq!(sheets.len(), 8);
    for (p, sheet) in sheets.iter().enumerate() {
        for line in portal_lines(p) {
            assert!(sheet.contains(&line), "page {}: {line} is missing: {sheet}", p + 1);
        }
    }
    let v = Pdfium::get().unwrap().open(out.clone(), None).unwrap();
    assert_eq!((v.pages, pictures(&out).len()), (8, 8));

    // A limit no such file can meet gives no file. The size that is named can be reached.
    let r = shrink(&src, Preset::Screen, Some(5_000), None, None);
    let Err(FfError::SizeUnreachable {
        max_bytes,
        smallest_bytes,
        ..
    }) = r
    else {
        panic!("{:?}", r.map(|r| r.0.len()));
    };
    assert_eq!(max_bytes, 5_000);
    assert!((5_001..=LIMIT).contains(&smallest_bytes), "{smallest_bytes}");
    let (least, _) = shrink(&src, Preset::Screen, Some(smallest_bytes), None, None).unwrap();
    assert!(least.len() as u64 <= smallest_bytes, "{} {smallest_bytes}", least.len());
}

fn pictures(b: &[u8]) -> Vec<(u32, u32, image::RgbaImage)> {
    let d = Doc::open(b, None).unwrap();
    let list = images::extract(&d).unwrap().0;
    list.iter()
        .map(|(_, _, b)| {
            let i = image::load_from_memory(b).unwrap().to_rgba8();
            (i.width(), i.height(), i)
        })
        .collect()
}
fn has(w: &[Warning], code: &str) -> bool {
    w.iter().any(|w| w.code == code)
}

#[test]
fn the_limit_is_exact_to_the_byte() {
    let src = scenery();
    let first = shrink(&src, Preset::Screen, Some(60_000), None, None).unwrap().0.len() as u64;
    // "At most" this size may reach it; "under" it must stay below.
    for max in [first, first - 1] {
        let n = shrink(&src, Preset::Screen, Some(max), None, None).unwrap().0.len() as u64;
        assert!(n <= max, "{n} > {max}");
    }
}

#[test]
fn a_small_enough_or_finished_file_is_returned_as_it_was() {
    let src = scenery();
    let (once, w) = shrink(&src, Preset::Smallest, None, None, None).unwrap();
    assert!(has(&w, "picture-quality"), "{w:?}");
    // Compressing the result again must not cost quality a second time.
    let (twice, w) = shrink(&once, Preset::Smallest, None, None, None).unwrap();
    assert!(
        twice == once && has(&w, "already-small"),
        "{} {}",
        twice.len(),
        once.len()
    );
    let (kept, w) = shrink(&once, Preset::Smallest, Some(once.len() as u64), None, None).unwrap();
    assert!(kept.len() <= once.len() && !has(&w, "picture-quality"));
}

#[test]
fn lossless_keeps_samples_and_says_when_it_is_not_enough() {
    let src = scenery();
    let (out, _) = shrink(&src, Preset::Lossless, None, None, None).unwrap();
    assert!(out.len() < src.len());
    assert!(pictures(&src) == pictures(&out), "a sample changed");
    match shrink(&src, Preset::Lossless, Some(20_000), None, None) {
        Err(FfError::SizeUnreachable {
            smallest_bytes,
            quality: None,
            dpi: None,
            ..
        }) => assert_eq!(smallest_bytes, out.len() as u64),
        r => panic!("{:?}", r.map(|r| r.0.len())),
    }
}

/// A scanned sheet with small figures, drawn by the engine at 300 DPI with sensor noise.
fn scan() -> Vec<u8> {
    let mut d = Doc::blank();
    let id = pages::blank_page(&mut d, 595.0, 842.0, None).unwrap();
    d.set_pages(&[id]).unwrap();
    for row in 0..44 {
        let line: String = (0..14).map(|c| format!("{:05} ", row * 7919 + c * 6841)).collect();
        let at = area(50.0, 40.0 + row as f32 * 17.0, 500.0, 14.0);
        draw::add_text(&mut d, 0, &at, &line, 7.0, "#202020", false).unwrap();
    }
    let page = Pdfium::get().unwrap().open(d.save().unwrap(), None).unwrap();
    let mut img = image::DynamicImage::ImageRgba8(page.render(0, 300.0).unwrap()).to_luma8();
    for (x, y, p) in img.enumerate_pixels_mut() {
        let n = (x.wrapping_mul(7919) ^ y.wrapping_mul(104_729)).wrapping_mul(2_654_435_761) >> 28;
        p[0] = p[0].saturating_sub(12).saturating_add(n as u8);
    }
    file(&img.into(), image::ImageFormat::Png)
}

#[test]
fn small_figures_of_a_scan_stay_readable() {
    let sheet = scan();
    let src = document(&[vec![(area(0.0, 0.0, 595.0, 842.0), sheet)]]);
    let (out, _) = shrink(&src, Preset::Smallest, None, None, None).unwrap();
    let (w, h, _) = pictures(&out).remove(0);
    assert!(w >= 1230 && h >= 1740, "{w} × {h} is less than 150 DPI");
    let least = out.len() as u64;
    // An independent reader still finds the same figures.
    let figures = |b: &[u8]| {
        let t = tempfile::tempdir().unwrap();
        let v = Pdfium::get().unwrap().open(b.to_vec(), None).unwrap();
        let page = image::DynamicImage::ImageRgba8(v.render(0, 300.0).unwrap()).to_luma8();
        let strip = image::imageops::crop_imm(&page, 180, 150, 1500, 500).to_image();
        strip.save(t.path().join("a.png")).unwrap();
        let o = std::process::Command::new("tesseract")
            .args(["a.png", "-", "--psm", "6", "--dpi", "300", "-l", "eng"])
            .env("OMP_THREAD_LIMIT", "1")
            .current_dir(t.path())
            .output()
            .expect("tesseract");
        String::from_utf8_lossy(&o.stdout)
            .split_whitespace()
            .map(str::to_owned)
            .collect::<std::collections::HashSet<_>>()
    };
    let made = |s: &String| s.len() == 5 && s.bytes().all(|b| b.is_ascii_digit());
    let (a, b) = (figures(&src), figures(&out));
    let (all, kept) = (
        a.iter().filter(|s| made(s)).count(),
        a.intersection(&b).filter(|s| made(s)).count(),
    );
    assert!(all > 50 && kept * 100 >= all * 95, "{kept} of {all}");
    // A limit that would make them unreadable is refused, unless a lower resolution was asked for.
    let r = shrink(&src, Preset::Smallest, Some(least / 3), None, None);
    assert!(
        matches!(
            r,
            Err(FfError::SizeUnreachable {
                dpi: Some(149..=151),
                ..
            })
        ),
        "{:?}",
        r.map(|r| r.0.len())
    );
    let (tiny, w) = shrink(&src, Preset::Smallest, Some(least / 3), Some(50.0), Some(20)).unwrap();
    assert!(tiny.len() as u64 <= least / 3 && has(&w, "small-print"));
}

#[test]
fn logos_and_codes_are_never_blurred() {
    // Bars with hard edges and a round badge with soft, transparent edges.
    let logo = image::RgbaImage::from_fn(900, 600, |x, y| {
        if y < 200 {
            return image::Rgba(if (x * x / 97 + x) % 5 < 2 {
                [0, 0, 0, 255]
            } else {
                [255; 4]
            });
        }
        let d = (x as f32 - 450.0).hypot(y as f32 - 400.0);
        image::Rgba([200, 30, 40, ((190.0 - d) * 32.0).clamp(0.0, 255.0) as u8])
    });
    let logo = file(&logo.into(), image::ImageFormat::Png);
    let big = file(&photo(1200, 900, 5), image::ImageFormat::Png);
    let src = document(&[vec![
        (area(40.0, 60.0, 90.0, 60.0), logo),
        (area(40.0, 200.0, 400.0, 300.0), big),
    ]]);
    let (out, _) = shrink(&src, Preset::Smallest, None, None, None).unwrap();
    assert!(out.len() * 4 < src.len());
    let (a, b) = (pictures(&src), pictures(&out));
    let logo = |l: &[(u32, u32, image::RgbaImage)]| l.iter().find(|p| p.0 * 2 == p.1 * 3).cloned().expect("the logo");
    assert!(logo(&a) == logo(&b), "the logo changed");
}

#[test]
fn only_pictures_with_spare_resolution_are_reduced() {
    let fine = file(&photo(1600, 1200, 1), image::ImageFormat::Png);
    let coarse = file(&photo(400, 300, 9), image::ImageFormat::Png);
    let src = document(&[
        vec![(area(40.0, 60.0, 192.0, 144.0), fine)],
        vec![(area(40.0, 60.0, 400.0, 300.0), coarse)],
    ]);
    let (out, _) = shrink(&src, Preset::Screen, None, None, None).unwrap();
    let sizes: Vec<_> = pictures(&out).iter().map(|p| (p.0, p.1)).collect();
    assert_eq!(
        sizes,
        [(400, 300), (400, 300)],
        "150 DPI at 192 × 144 points, and 72 DPI left alone"
    );
}

/// Text is compared on every page, not on a selection of them.
#[test]
fn a_changed_word_on_any_page_is_noticed() {
    let make = |odd: Option<usize>| {
        let mut d = Doc::blank();
        let ids: Vec<_> = (0..130)
            .map(|_| pages::blank_page(&mut d, 300.0, 300.0, None).unwrap())
            .collect();
        d.set_pages(&ids).unwrap();
        for p in 0..130 {
            let t = if Some(p) == odd { "Total 91" } else { "Total 19" };
            draw::add_text(&mut d, p, &area(20.0, 20.0, 200.0, 40.0), t, 12.0, "#000000", false).unwrap();
        }
        d.save().unwrap()
    };
    let src = make(None);
    compress::verify_same(&src, &src).unwrap();
    for p in [1, 61, 129] {
        let e = compress::verify_same(&src, &make(Some(p))).unwrap_err();
        assert!(matches!(e, FfError::VerificationFailed { detail } if detail.contains(&format!("page {} ", p + 1))));
    }
}

#[test]
fn portal_form_fields_and_bookmarks_survive_target_size_compression() {
    use ff_pdf::{fields, outline};
    let mut d = Doc::blank();
    let p0 = pages::blank_page(&mut d, 595.0, 842.0, None).unwrap();
    d.set_pages(&[p0]).unwrap();
    draw::add_text(
        &mut d,
        0,
        &area(40.0, 30.0, 500.0, 30.0),
        "Portal submission reference QH-2026-0042",
        11.0,
        "#000000",
        false,
    )
    .unwrap();
    let pic_png = file(&photo(1600, 1200, 17), image::ImageFormat::Png);
    draw::add_image(&mut d, 0, &area(40.0, 120.0, 480.0, 360.0), &pic_png, 1.0).unwrap();
    fields::add(
        &mut d,
        &NewField {
            page: 0,
            area: area(40.0, 520.0, 220.0, 24.0),
            kind: FieldKind::Text,
            name: "applicant_id".into(),
            ..Default::default()
        },
    )
    .unwrap();
    outline::write(
        &mut d,
        &[OutlineItem {
            title: "Submission Cover".into(),
            page: Some(0),
            top: Some(800.0),
            url: None,
            children: vec![],
        }],
    )
    .unwrap();

    let src = d.save().unwrap();
    assert!(
        src.len() > 600_000,
        "initial portal PDF should exceed 600 KB, got {}",
        src.len()
    );
    let (out, _) = shrink(&src, Preset::Screen, Some(500_000), None, None).unwrap();
    assert!(
        out.len() <= 500_000,
        "compressed portal PDF exceeded 500 KB: {}",
        out.len()
    );

    let opened = Doc::open(&out, None).unwrap();
    let marks = outline::read(&opened);
    assert!(marks.iter().any(|m| m.title == "Submission Cover"), "{marks:?}");
    let form_fields = ff_pdf::forms::fields(&opened);
    assert!(form_fields.iter().any(|f| f.name == "applicant_id"), "{form_fields:?}");
    let plain = Pdfium::get().unwrap().open(out, None).unwrap().text(0).unwrap().plain();
    assert!(plain.contains("QH-2026-0042"), "{plain}");
}
