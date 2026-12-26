//! T08 geometry, T09 compression and T03 attribution for images.
use ff_core::*;
use ff_imaging::{apply, decode, decode::decode, metadata, solve, Encoded};
use image::{DynamicImage, Rgb, RgbImage, Rgba, RgbaImage};
use std::io::Cursor;

fn photo(w: u32, h: u32) -> RgbImage {
    RgbImage::from_fn(w, h, |x, y| {
        let n = ((x.wrapping_mul(7919) ^ y.wrapping_mul(104729)) % 23) as u8;
        Rgb([
            (x * 200 / w) as u8 + n,
            (y * 200 / h) as u8 + n,
            ((x + y) * 180 / (w + h)) as u8 + n,
        ])
    })
}
fn noise(w: u32, h: u32) -> RgbImage {
    let mut s = 0x2545F491u32;
    RgbImage::from_fn(w, h, |_, _| {
        let mut n = || {
            s ^= s << 13;
            s ^= s >> 17;
            s ^= s << 5;
            s as u8
        };
        Rgb([n(), n(), n()])
    })
}
fn save(img: impl Into<DynamicImage>, f: image::ImageFormat) -> Vec<u8> {
    let mut c = Cursor::new(vec![]);
    img.into().write_to(&mut c, f).unwrap();
    c.into_inner()
}
#[test]
fn an_icon_with_an_opaque_rgb_png_opens_without_changing_colours() {
    let original = photo(32, 32);
    let png = save(original.clone(), image::ImageFormat::Png);
    let mut icon = vec![0, 0, 1, 0, 1, 0, 32, 32, 0, 0, 1, 0, 24, 0];
    icon.extend_from_slice(&(png.len() as u32).to_le_bytes());
    icon.extend_from_slice(&22u32.to_le_bytes());
    icon.extend_from_slice(&png);
    let picture = decode(&icon, None).unwrap();
    assert_eq!(
        picture.frames[0].image.to_rgba8(),
        DynamicImage::from(original).to_rgba8()
    );
    icon[6] = 16;
    assert!(decode(&icon, None).is_err());
    icon[6] = 32;
    icon[14..18].copy_from_slice(&8u32.to_le_bytes());
    assert!(decode(&icon, None).is_err());
}

#[test]
fn a_mismatched_icon_entry_cannot_substitute_another_picture() {
    let original = photo(32, 32);
    let first = save(original.clone(), image::ImageFormat::Png);
    let second = save(noise(32, 32), image::ImageFormat::Png);
    let mut icon = vec![0, 0, 1, 0, 2, 0];
    let mut offset = 38u32;
    for (side, png) in [(64, &first), (32, &second)] {
        icon.extend_from_slice(&[side, side, 0, 0, 1, 0, 24, 0]);
        icon.extend_from_slice(&(png.len() as u32).to_le_bytes());
        icon.extend_from_slice(&offset.to_le_bytes());
        offset += png.len() as u32;
    }
    icon.extend_from_slice(&first);
    icon.extend_from_slice(&second);
    assert!(decode(&icon, None).is_err());
    // Two entries claiming the same size are ambiguous too.
    icon[6..8].fill(32);
    assert!(decode(&icon, None).is_err());
}

fn with_exif(jpg: Vec<u8>, orientation: u16) -> Vec<u8> {
    use exif::{experimental::Writer, Field, In, Rational, Tag, Value};
    use img_parts::ImageEXIF;
    let f = [
        Field {
            tag: Tag::Orientation,
            ifd_num: In::PRIMARY,
            value: Value::Short(vec![orientation]),
        },
        Field {
            tag: Tag::Make,
            ifd_num: In::PRIMARY,
            value: Value::Ascii(vec![b"SynthCam".to_vec()]),
        },
        Field {
            tag: Tag::Artist,
            ifd_num: In::PRIMARY,
            value: Value::Ascii(vec![b"Test Author".to_vec()]),
        },
        Field {
            tag: Tag::GPSLatitude,
            ifd_num: In::PRIMARY,
            value: Value::Rational(vec![
                Rational { num: 53, denom: 1 },
                Rational { num: 20, denom: 1 },
                Rational { num: 0, denom: 1 },
            ]),
        },
    ];
    let mut w = Writer::new();
    f.iter().for_each(|x| w.push_field(x));
    let mut c = Cursor::new(vec![]);
    w.write(&mut c, false).unwrap();
    let mut j = img_parts::jpeg::Jpeg::from_bytes(jpg.into()).unwrap();
    j.set_exif(Some(c.into_inner().into()));
    j.encoder().bytes().to_vec()
}
fn steps(json: &str) -> Vec<Operation> {
    serde_json::from_str(json).unwrap()
}
fn run(src: &[u8], json: &str) -> Result<Encoded> {
    let ops = steps(json);
    let mut p = decode(src, None)?;
    let (enc, rest) = ops.split_last().unwrap();
    for o in rest {
        apply(&mut p, o)?;
    }
    solve::encode(p, src, enc, &|| false)
}
fn size(e: &Encoded) -> (u32, u32) {
    let p = decode(&e.bytes, None).unwrap();
    p.size()
}
const NO_BRAND: [&str; 4] = ["quirehut", "quire hut", "sorwar", "img_parts"];
fn unbranded(b: &[u8]) {
    let t = String::from_utf8_lossy(b).to_lowercase();
    for n in NO_BRAND {
        assert!(!t.contains(n), "{n}");
    }
}

#[test]
fn id_photo_flow() {
    let src = with_exif(save(photo(4032, 3024), image::ImageFormat::Jpeg), 1);
    assert!(decode::inspect(&src, "a.jpg").unwrap().has_gps);
    let e = run(
        &src,
        r##"[{"op":"orient","mode":"auto"},{"op":"resize","width":600,"height":600,"mode":"cover"},
        {"op":"metadata","policy":"remove-personal","colour":"srgb"},
        {"op":"encode","format":"jpeg","maxBytes":199999,"minQuality":75}]"##,
    )
    .unwrap();
    assert_eq!(size(&e), (600, 600));
    assert!(e.bytes.len() <= 199_999 && e.facts.quality.unwrap() >= 75);
    let i = decode::inspect(&e.bytes, "a.jpg").unwrap();
    assert!(!i.has_gps && i.metadata.is_empty(), "{:?}", i.metadata);
    unbranded(&e.bytes);
}

#[test]
fn specification_geometry() {
    let plan = |m: &str| {
        ff_imaging::geometry::plan(
            4032,
            3024,
            &steps(&format!(r#"[{{"op":"resize","width":600,"height":600,"mode":"{m}"}}]"#))[0],
        )
        .unwrap()
    };
    assert_eq!(plan("fit").canvas, (600, 450));
    let p = plan("pad");
    assert_eq!((p.scaled, p.canvas, p.offset), ((600, 450), (600, 600), (0, 75)));
    let c = plan("cover");
    assert_eq!((c.src, c.scaled), ((504, 0, 3024, 3024), (600, 600)));
}

#[test]
fn all_orientations_become_upright() {
    let base = RgbImage::from_fn(64, 32, |x, y| match (x < 32, y < 16) {
        (true, true) => Rgb([255, 0, 0]),
        (false, true) => Rgb([0, 255, 0]),
        (true, false) => Rgb([0, 0, 255]),
        _ => Rgb([255, 255, 255]),
    });
    let up = DynamicImage::ImageRgb8(base);
    for o in 1..=8u16 {
        // The stored pixels are the inverse transform of the upright picture.
        let stored = match o {
            1 => up.clone(),
            2 => up.fliph(),
            3 => up.rotate180(),
            4 => up.flipv(),
            5 => up.fliph().rotate270(),
            6 => up.rotate270(),
            7 => up.fliph().rotate90(),
            _ => up.rotate90(),
        };
        let src = with_exif(save(stored, image::ImageFormat::Jpeg), o);
        let i = decode::inspect(&src, "x.jpg").unwrap();
        assert_eq!((i.width, i.height), (64, 32), "orientation {o}");
        let e = run(
            &src,
            r#"[{"op":"orient","mode":"auto"},{"op":"encode","format":"png"}]"#,
        )
        .unwrap();
        let p = decode(&e.bytes, None).unwrap();
        assert_eq!((p.size(), p.orientation), ((64, 32), 1));
        let px = p.image().to_rgb8();
        assert!(
            px.get_pixel(4, 4)[0] > 200 && px.get_pixel(4, 4)[1] < 60,
            "orientation {o}"
        );
        assert!(
            px.get_pixel(60, 4)[1] > 200 && px.get_pixel(60, 4)[0] < 60,
            "orientation {o}"
        );
        assert!(
            px.get_pixel(4, 28)[2] > 200 && px.get_pixel(4, 28)[0] < 60,
            "orientation {o}"
        );
    }
}

#[test]
fn lossless_keeps_every_pixel() {
    for (f, n, ext) in [
        (image::ImageFormat::Jpeg, "jpeg", "jpg"),
        (image::ImageFormat::Png, "png", "png"),
        (image::ImageFormat::WebP, "webp", "webp"),
    ] {
        let src = save(photo(400, 300), f);
        let e = run(&src, &format!(r#"[{{"op":"encode","format":"{n}","lossless":true}}]"#)).unwrap();
        assert_eq!(e.ext, ext);
        assert!(e.bytes.len() <= src.len(), "{n}: {} > {}", e.bytes.len(), src.len());
        assert_eq!(
            decode(&src, None).unwrap().image(),
            decode(&e.bytes, None).unwrap().image(),
            "{n}"
        );
        // A second pass finds nothing smaller and returns the same file.
        let again = run(
            &e.bytes,
            &format!(r#"[{{"op":"encode","format":"{n}","lossless":true}}]"#),
        )
        .unwrap();
        assert!(again.bytes.len() <= e.bytes.len());
    }
    // Colour hidden under transparent pixels survives lossless WebP and PNG.
    let img = RgbaImage::from_fn(32, 32, |x, y| {
        Rgba([x as u8 * 8, y as u8 * 8, 77, if x < 16 { 0 } else { 255 }])
    });
    let src = save(img.clone(), image::ImageFormat::Png);
    for n in ["png", "webp"] {
        let e = run(&src, &format!(r#"[{{"op":"encode","format":"{n}","lossless":true}}]"#)).unwrap();
        assert_eq!(decode(&e.bytes, None).unwrap().image().to_rgba8(), img, "{n}");
    }
}

#[test]
fn lossless_jpeg_removes_gps_but_keeps_rotation() {
    let src = with_exif(save(photo(300, 200), image::ImageFormat::Jpeg), 6);
    let e = run(
        &src,
        r#"[{"op":"metadata","policy":"remove-personal"},{"op":"encode","format":"jpeg","lossless":true}]"#,
    )
    .unwrap();
    let i = decode::inspect(&e.bytes, "x.jpg").unwrap();
    assert_eq!((i.width, i.height, i.orientation, i.has_gps), (200, 300, 6, false));
    assert!(!String::from_utf8_lossy(&e.bytes).contains("SynthCam"));
    let kept = run(&src, r#"[{"op":"encode","format":"jpeg","lossless":true}]"#).unwrap();
    assert!(
        String::from_utf8_lossy(&kept.bytes).contains("Test Author"),
        "source authorship is preserved by default"
    );
}

#[test]
fn byte_limits_are_strict() {
    let src = save(noise(800, 800), image::ImageFormat::Png);
    for (f, max) in [("jpeg", 199_999), ("webp", 260_000)] {
        let e = run(
            &src,
            &format!(r#"[{{"op":"encode","format":"{f}","maxBytes":{max},"minQuality":10}}]"#),
        )
        .unwrap();
        assert!(
            e.bytes.len() <= max && e.bytes.len() > max * 7 / 10,
            "{f} {}",
            e.bytes.len()
        );
        assert_eq!(size(&e), (800, 800));
    }
    match run(
        &src,
        r#"[{"op":"encode","format":"jpeg","maxBytes":20000,"minQuality":75}]"#,
    )
    .err()
    .unwrap()
    {
        FfError::SizeUnreachable {
            max_bytes: 20000,
            smallest_bytes,
            width: 800,
            height: 800,
            quality: Some(75),
            ..
        } => assert!(smallest_bytes > 20000),
        e => panic!("{e:?}"),
    }
    let e = run(
        &src,
        r#"[{"op":"encode","format":"jpeg","maxBytes":20000,"minQuality":75,"allowResize":true}]"#,
    )
    .unwrap();
    assert!(e.bytes.len() <= 20_000 && size(&e).0 < 800);
    assert!(e.facts.warnings.iter().any(|w| w.code == "dimensions-reduced"));
}

#[test]
fn already_small_file_is_returned_unchanged() {
    let src = save(photo(200, 100), image::ImageFormat::Jpeg);
    let e = run(&src, r#"[{"op":"encode","format":"jpeg","maxBytes":500000}]"#).unwrap();
    assert!(e.facts.unchanged && e.bytes == src);
    // A privacy policy must not take that shortcut.
    let tagged = with_exif(src, 1);
    let e = run(
        &tagged,
        r#"[{"op":"metadata","policy":"remove-personal"},{"op":"encode","format":"jpeg","maxBytes":500000}]"#,
    )
    .unwrap();
    assert!(!e.facts.unchanged && !decode::inspect(&e.bytes, "").unwrap().has_gps);
}

/// Saving a JPEG again with loss is pointless when it doesn't get smaller, or when repacking is enough.
#[test]
fn a_lossy_file_is_not_saved_with_loss_twice() {
    let img = photo(600, 400);
    let mut src = vec![];
    image::codecs::jpeg::JpegEncoder::new_with_quality(&mut src, 60)
        .encode_image(&img)
        .unwrap();
    let same = |b: &[u8]| decode(b, None).unwrap().image() == decode(&src, None).unwrap().image();
    let e = run(&src, r#"[{"op":"encode","format":"jpeg","quality":95}]"#).unwrap();
    assert!(e.bytes.len() <= src.len() && same(&e.bytes));
    assert!(e.facts.warnings.iter().any(|w| w.code == "already-small"));
    // Just below the original: the same pixels in fewer bytes.
    let max = src.len() - 1;
    let e = run(
        &src,
        &format!(r#"[{{"op":"encode","format":"jpeg","maxBytes":{max}}}]"#),
    )
    .unwrap();
    assert!(e.bytes.len() <= max && same(&e.bytes) && e.facts.quality.is_none());
    // Far below it, quality has to give way.
    let max = src.len() / 2;
    let e = run(
        &src,
        &format!(r#"[{{"op":"encode","format":"jpeg","maxBytes":{max},"minQuality":5}}]"#),
    )
    .unwrap();
    assert!(e.bytes.len() <= max && !same(&e.bytes) && e.facts.quality.is_some());
    // A new print resolution is a change, so the original isn't good enough.
    let e = run(
        &src,
        r#"[{"op":"density","ppi":300},{"op":"encode","format":"jpeg","maxBytes":9000000}]"#,
    )
    .unwrap();
    assert_eq!(decode(&e.bytes, None).unwrap().ppi, Some(300.0));
}

#[test]
fn alpha_depth_and_density() {
    let img = RgbaImage::from_fn(100, 100, |x, _| Rgba([255, 0, 0, if x < 50 { 0 } else { 255 }]));
    let src = save(img, image::ImageFormat::Png);
    let e = run(
        &src,
        r##"[{"op":"encode","format":"jpeg","background":"#00ff00","quality":95}]"##,
    )
    .unwrap();
    assert!(e.facts.warnings.iter().any(|w| w.code == "alpha-flattened"));
    let p = decode(&e.bytes, None).unwrap().image().to_rgb8();
    assert!(p.get_pixel(5, 50)[1] > 240 && p.get_pixel(95, 50)[0] > 240);
    // No dark fringe where opaque meets transparent.
    let e = run(
        &src,
        r#"[{"op":"resize","width":33,"height":33},{"op":"density","ppi":300},{"op":"encode","format":"png"}]"#,
    )
    .unwrap();
    let r = decode(&e.bytes, None).unwrap();
    assert!((r.ppi.unwrap() - 300.0).abs() < 0.1);
    assert!(r.image().to_rgba8().pixels().filter(|p| p[3] > 0).all(|p| p[0] > 250));

    let deep: image::ImageBuffer<Rgb<u16>, Vec<u16>> =
        image::ImageBuffer::from_fn(64, 64, |x, y| Rgb([(x * 1021) as u16, (y * 1021) as u16, 12345]));
    let src = save(DynamicImage::ImageRgb16(deep), image::ImageFormat::Png);
    let e = run(
        &src,
        r#"[{"op":"flip","axis":"horizontal"},{"op":"encode","format":"png"}]"#,
    )
    .unwrap();
    assert_eq!(decode::inspect(&e.bytes, "").unwrap().bit_depth, 16);
    let e = run(&src, r#"[{"op":"encode","format":"jpeg"}]"#).unwrap();
    assert!(e.facts.warnings.iter().any(|w| w.code == "depth-reduced"));
}

#[test]
fn animation_is_kept_or_reported() {
    let mut src = vec![];
    {
        let mut e = image::codecs::gif::GifEncoder::new(&mut src);
        for i in 0..5u8 {
            e.encode_frame(image::Frame::from_parts(
                RgbaImage::from_pixel(80, 60, Rgba([i * 50, 0, 0, 255])),
                0,
                0,
                image::Delay::from_numer_denom_ms(120, 1),
            ))
            .unwrap();
        }
    }
    assert_eq!(decode::inspect(&src, "a.gif").unwrap().frames, 5);
    for f in ["gif", "png", "webp"] {
        let e = run(
            &src,
            &format!(r#"[{{"op":"resize","width":40}},{{"op":"encode","format":"{f}"}}]"#),
        )
        .unwrap();
        let p = decode(&e.bytes, None).unwrap();
        assert_eq!((p.frames.len(), p.size()), (5, (40, 30)), "{f}");
        assert_eq!(p.frames[1].delay_ms, 120, "{f}");
    }
    let e = run(&src, r#"[{"op":"encode","format":"jpeg"}]"#).unwrap();
    assert!(e.facts.warnings.iter().any(|w| w.code == "first-frame-only"));
}

#[test]
fn hostile_inputs_fail_cleanly() {
    let src = save(photo(100, 80), image::ImageFormat::Jpeg);
    for n in [0, 1, 3, 20, 200, src.len() / 3] {
        let _ = decode(&src[..n], None);
    }
    assert!(matches!(
        decode(b"not an image at all", None),
        Err(FfError::UnsupportedFormat { .. })
    ));
    // A PNG header claiming 60000 x 60000 is refused before allocation.
    let mut png = save(photo(8, 8), image::ImageFormat::Png);
    png[16..20].copy_from_slice(&60_000u32.to_be_bytes());
    png[20..24].copy_from_slice(&60_000u32.to_be_bytes());
    let crc = {
        let mut c = 0xFFFF_FFFFu32;
        for b in &png[12..29] {
            c ^= *b as u32;
            for _ in 0..8 {
                c = if c & 1 != 0 { 0xEDB8_8320 ^ (c >> 1) } else { c >> 1 };
            }
        }
        !c
    };
    png[29..33].copy_from_slice(&crc.to_be_bytes());
    assert!(
        matches!(decode(&png, None), Err(FfError::MemoryBudget { .. })),
        "{:?}",
        decode(&png, None).err()
    );
    let svg = br#"<svg xmlns="http://www.w3.org/2000/svg" xmlns:xlink="http://www.w3.org/1999/xlink" width="50" height="50"><script>x</script><image xlink:href="file:///etc/passwd" width="9" height="9"/><rect width="50" height="50" fill="red"/></svg>"#;
    let p = decode(svg, Some(200)).unwrap();
    assert_eq!(p.size(), (200, 200));
    assert!(
        p.warnings.iter().any(|w| w.code == "scripts-ignored")
            && p.warnings.iter().any(|w| w.code == "external-blocked")
    );
}

#[test]
fn edits_overlay_and_obscure() {
    let src = save(photo(300, 200), image::ImageFormat::Png);
    let e = run(&src, r##"[{"op":"adjust","settings":{"brightness":10,"contrast":20,"sharpen":30,"denoise":20}},{"op":"rotate","degrees":3,"background":"#ffffff"},
        {"op":"text-overlay","text":"Copy","x":0.5,"y":0.5,"size":0.2,"colour":"#ff0000","bold":true},
        {"op":"obscure","areas":[{"x":0,"y":0,"w":50,"h":50}],"mode":"opaque"},{"op":"encode","format":"png"}]"##).unwrap();
    let p = decode(&e.bytes, None).unwrap().image().to_rgb8();
    assert!(p
        .enumerate_pixels()
        .filter(|(x, y, _)| *x < 50 && *y < 50)
        .all(|(_, _, p)| p.0 == [0, 0, 0]));
    assert!(
        p.pixels().filter(|p| p[0] > 230 && p[1] < 40 && p[2] < 40).count() > 100,
        "text is painted"
    );
    let neutral = run(
        &src,
        r#"[{"op":"adjust","settings":{}},{"op":"encode","format":"png"}]"#,
    )
    .unwrap();
    assert_eq!(
        decode(&neutral.bytes, None).unwrap().image(),
        decode(&src, None).unwrap().image()
    );
}

#[test]
fn cancellation_and_cmyk() {
    let src = save(noise(200, 200), image::ImageFormat::Png);
    let p = decode(&src, None).unwrap();
    assert_eq!(
        solve::encode(
            p,
            &src,
            &steps(r#"[{"op":"encode","format":"jpeg","maxBytes":5000}]"#)[0],
            &|| true
        )
        .err(),
        Some(FfError::Cancelled)
    );
    let mut c = mozjpeg::Compress::new(mozjpeg::ColorSpace::JCS_CMYK);
    c.set_size(16, 16);
    c.set_quality(100.0);
    let mut c = c.start_compress(vec![]).unwrap();
    c.write_scanlines(&[0u8, 255, 255, 0].repeat(256)).unwrap();
    let b = c.finish().unwrap();
    let p = decode(&b, None).unwrap();
    assert!(p.warnings.iter().any(|w| w.code == "cmyk-converted"));
    let _ = metadata::list(&b, None);
}

#[cfg(feature = "heif")]
#[test]
fn heic_input() {
    let dir = tempfile::tempdir().unwrap();
    let (png, heic) = (dir.path().join("a.png"), dir.path().join("a.heic"));
    std::fs::write(&png, save(photo(640, 480), image::ImageFormat::Png)).unwrap();
    let ok = std::process::Command::new("heif-enc")
        .arg("-q")
        .arg("90")
        .arg(&png)
        .arg("-o")
        .arg(&heic)
        .output()
        .is_ok_and(|o| o.status.success());
    assert!(ok, "heif-enc is needed for this fixture");
    let b = std::fs::read(&heic).unwrap();
    assert_eq!(decode::inspect(&b, "a.heic").unwrap().format, "heic");
    let e = run(&b, r#"[{"op":"resize","width":320},{"op":"encode","format":"jpeg"}]"#).unwrap();
    assert_eq!(size(&e), (320, 240));
    let a = run(&b, r#"[{"op":"encode","format":"avif","quality":70}]"#).unwrap();
    assert_eq!(size(&a), (640, 480));
}

/// A partial download must never become a half-grey picture.
#[test]
fn incomplete_files_are_refused() {
    let img = DynamicImage::ImageRgb8(image::RgbImage::from_fn(300, 200, |x, y| {
        image::Rgb([x as u8, y as u8, 90])
    }));
    for f in [
        image::ImageFormat::Jpeg,
        image::ImageFormat::Png,
        image::ImageFormat::WebP,
        image::ImageFormat::Gif,
        image::ImageFormat::Tiff,
        image::ImageFormat::Bmp,
    ] {
        let mut b = std::io::Cursor::new(vec![]);
        img.write_to(&mut b, f).unwrap();
        let b = b.into_inner();
        assert!(ff_imaging::decode::decode(&b, None).is_ok(), "{f:?}");
        for part in [b.len() / 3, b.len() * 9 / 10] {
            assert!(
                ff_imaging::decode::decode(&b[..part], None).is_err(),
                "{f:?} accepted {part} of {} bytes",
                b.len()
            );
        }
    }
}

/// Shapes keep their place at any size and leave the rest of the picture alone.
#[test]
fn shapes_scale_with_the_picture() {
    use ff_core::{Point, ShapeKind};
    for (w, h) in [(200u32, 100u32), (2000, 1000)] {
        let mut c = std::io::Cursor::new(vec![]);
        image::RgbImage::from_pixel(w, h, image::Rgb([255; 3]))
            .write_to(&mut c, image::ImageFormat::Png)
            .unwrap();
        let mut p = ff_imaging::decode::decode(c.get_ref(), None).unwrap();
        let op = |kind, fill: Option<&str>, a: (f32, f32), b: (f32, f32)| ff_core::Operation::ShapeOverlay {
            kind,
            points: vec![Point { x: a.0, y: a.1 }, Point { x: b.0, y: b.1 }],
            colour: "#ff0000".into(),
            width: 0.04,
            fill: fill.map(Into::into),
            opacity: 1.0,
        };
        ff_imaging::apply(
            &mut p,
            &op(ShapeKind::Rectangle, Some("#0000ff"), (0.4, 0.8), (0.1, 0.2)),
        )
        .unwrap();
        ff_imaging::apply(&mut p, &op(ShapeKind::Arrow, None, (0.6, 0.5), (0.9, 0.5))).unwrap();
        let i = p.image().to_rgba8();
        let at = |x: f32, y: f32| i.get_pixel((x * w as f32) as u32, (y * h as f32) as u32).0;
        assert_eq!(at(0.25, 0.5), [0, 0, 255, 255]);
        assert_eq!((at(0.1, 0.5), at(0.75, 0.5)), ([255, 0, 0, 255], [255, 0, 0, 255]));
        assert_eq!((at(0.5, 0.5), at(0.95, 0.9)), ([255; 4], [255; 4]));
        assert!(ff_imaging::apply(&mut p, &op(ShapeKind::Line, None, (f32::NAN, 0.0), (1.0, 1.0))).is_err());
    }
}

#[test]
fn size_solver_preserves_requested_density_and_avoids_reencoding_jpeg() {
    let src = with_exif(save(photo(256, 200), image::ImageFormat::Jpeg), 6);
    let unchanged = run(&src, r#"[{"op":"encode","format":"jpeg","maxBytes":500000}]"#).unwrap();
    assert_eq!(unchanged.bytes, src);
    let e = run(
        &src,
        r#"[{"op":"metadata","policy":"remove-personal"},{"op":"encode","format":"jpeg","maxBytes":500000}]"#,
    )
    .unwrap();
    let out = decode(&e.bytes, None).unwrap();
    assert_eq!(out.image(), decode(&src, None).unwrap().image());
    assert_eq!(out.orientation, 6);
    assert!(!decode::inspect(&e.bytes, "").unwrap().has_gps);

    let png = save(photo(128, 128), image::ImageFormat::Png);
    for mode in [r#""maxBytes":500000"#, r#""lossless":true"#] {
        let e = run(
            &png,
            &format!(r#"[{{"op":"density","ppi":300}},{{"op":"encode","format":"png",{mode}}}]"#),
        )
        .unwrap();
        assert!(!e.facts.unchanged);
        assert!((decode(&e.bytes, None).unwrap().ppi.unwrap() - 300.0).abs() < 0.1);
    }
}

#[test]
fn webp_target_prefers_exact_graphics() {
    let pixels = RgbaImage::from_fn(160, 96, |x, y| {
        if (x + y) % 4 == 0 {
            Rgba([35, 44, 99, 0])
        } else {
            Rgba([220, 60, 33, 155])
        }
    });
    let src = save(pixels.clone(), image::ImageFormat::Png);
    let e = run(&src, r#"[{"op":"encode","format":"webp","maxBytes":2000}]"#).unwrap();
    assert!(e.bytes.len() <= 2000);
    assert_eq!(e.facts.quality, None);
    assert_eq!(decode(&e.bytes, None).unwrap().image().to_rgba8(), pixels);
}

#[test]
fn lossless_rejects_silent_depth_and_palette_loss() {
    let deep = image::ImageBuffer::from_pixel(32, 32, Rgb([1200u16, 1100, 1000]));
    let src = save(DynamicImage::ImageRgb16(deep), image::ImageFormat::Png);
    assert!(run(&src, r#"[{"op":"encode","format":"webp","lossless":true}]"#).is_err());
    let src = save(noise(64, 64), image::ImageFormat::Png);
    assert!(run(&src, r#"[{"op":"encode","format":"gif","lossless":true}]"#).is_err());
}

#[test]
fn unequal_and_repeated_frame_delays_survive_conversion() {
    let mut src = vec![];
    let delays = [40, 40, 120, 830, 71000];
    {
        let mut writer = image::codecs::gif::GifEncoder::new(&mut src);
        for (i, delay) in delays.into_iter().enumerate() {
            writer
                .encode_frame(image::Frame::from_parts(
                    RgbaImage::from_pixel(32, 16, Rgba([(i / 2) as u8 * 80, 0, 0, 255])),
                    0,
                    0,
                    image::Delay::from_numer_denom_ms(delay, 1),
                ))
                .unwrap();
        }
    }
    for f in ["webp", "png"] {
        let e = run(&src, &format!(r#"[{{"op":"encode","format":"{f}","lossless":true}}]"#)).unwrap();
        let out = decode(&e.bytes, None).unwrap();
        assert_eq!(
            out.frames.iter().map(|frame| frame.delay_ms).collect::<Vec<_>>(),
            delays,
            "{f}"
        );
    }
}

#[test]
fn inspection_counts_long_gif_without_decoding_pixels() {
    // One 1 × 1 image block repeated many times, with a global colour table.
    let mut gif = b"GIF89a\x01\0\x01\0\x80\0\0\0\0\0\xff\xff\xff".to_vec();
    let frame = b"\x2c\0\0\0\0\x01\0\x01\0\0\x02\x02\x44\x01\0";
    gif.extend_from_slice(&frame.repeat(10_001));
    gif.push(0x3b);
    assert_eq!(decode::inspect(&gif, "frames.gif").unwrap().frames, 10_001);
}

#[test]
fn jpeg_progressive_switch_and_density_are_honoured() {
    let source = save(photo(128, 96), image::ImageFormat::Png);
    for progressive in [true, false] {
        let out = run(
            &source,
            &format!(r#"[{{"op":"density","ppi":300}},{{"op":"encode","format":"jpeg","progressive":{progressive}}}]"#),
        )
        .unwrap();
        let image = img_parts::jpeg::Jpeg::from_bytes(out.bytes.into()).unwrap();
        let marker = if progressive { 0xc2 } else { 0xc0 };
        assert!(image.segments().iter().any(|segment| segment.marker() == marker));
        assert_eq!(decode(&image.encoder().bytes(), None).unwrap().ppi, Some(300.0));
    }
}

#[test]
fn lossless_webp_animation_preserves_sparse_transparent_changes() {
    let mut pic = decode(&save(photo(64, 48), image::ImageFormat::Png), None).unwrap();
    pic.frames[0].delay_ms = 25;
    for (x, y) in [(31, 33), (63, 47), (15, 2)] {
        let mut frame = pic.frames.last().unwrap().clone();
        frame
            .image
            .as_mut_rgba8()
            .unwrap()
            .put_pixel(x, y, Rgba([80, 128, 255, 0]));
        frame.delay_ms += 11;
        pic.frames.push(frame);
    }
    pic.touched = true;
    let op = steps(r#"[{"op":"encode","format":"webp","lossless":true}]"#);
    let result = solve::encode(pic.clone(), &[], &op[0], &|| false).unwrap();
    let output = decode(&result.bytes, None).unwrap();
    assert_eq!(output.frames.len(), pic.frames.len());
    for (a, b) in output.frames.iter().zip(pic.frames) {
        assert_eq!(a.delay_ms, b.delay_ms);
        assert!(a.image == b.image);
    }
}

#[test]
fn a_text_with_a_comment_first_is_no_drawing() {
    let svg = |b: &str| ff_imaging::decode::sniff(b.as_bytes()).is_some();
    for yes in [
        "<svg xmlns='x'/>",
        "\u{FEFF}<!-- made by hand --> <!--two-->\n<svg/>",
        "<?xml version='1.0'?><!-- a --><svg/>",
        "<!DOCTYPE svg><svg/>",
    ] {
        assert!(svg(yes), "{yes}");
    }
    for no in [
        "<!-- toc -->\n# Read me\n\n<svg/>",
        "<!-- <svg/> -->\ntext",
        "<!-- never closed <svg/>",
    ] {
        assert!(!svg(no), "{no}");
    }
}

#[test]
fn a_picture_for_a_document_says_nothing_about_its_maker() {
    let img = DynamicImage::ImageRgb8(image::RgbImage::from_fn(30, 20, |x, y| {
        image::Rgb([x as u8 * 8, y as u8 * 12, 9])
    }));
    let of = |f| {
        let mut b = Cursor::new(vec![]);
        img.write_to(&mut b, f).unwrap();
        b.into_inner()
    };
    let same = |a: &[u8], b: &[u8]| image::load_from_memory(a).unwrap() == image::load_from_memory(b).unwrap();
    let jpg = with_exif(of(image::ImageFormat::Jpeg), 6);
    assert!(decode::inspect(&jpg, "").unwrap().has_gps);
    let out = ff_imaging::metadata::bare(&jpg).unwrap();
    let i = decode::inspect(&out, "").unwrap();
    assert_eq!((i.has_gps, i.orientation), (false, 6));
    // The one thing left is how the camera was held.
    let left = ff_imaging::metadata::raw_exif(&out).unwrap();
    let left = exif::Reader::new().read_raw(left).unwrap();
    assert!(left.fields().all(|f| f.tag == exif::Tag::Orientation));
    assert!(same(&jpg, &out));
    // Words in a PNG stand behind its head, which ends after 33 bytes.
    let mut png = of(image::ImageFormat::Png);
    let note = b"tEXtAuthor\0Maker Name";
    let mut chunk = (note.len() as u32 - 4).to_be_bytes().to_vec();
    chunk.extend(note);
    chunk.extend(crc(note).to_be_bytes());
    png.splice(33..33, chunk);
    let out = ff_imaging::metadata::bare(&png).unwrap();
    assert!(!out.windows(5).any(|w| w == b"Maker") && same(&png, &out));
    let gif = of(image::ImageFormat::Gif);
    let mut told = gif.clone();
    let end = told.len() - 1;
    told.splice(end..end, *b"\x21\xFE\x05Maker\0\x21\xFF\x0BXMP DataXMP\x03abc\0");
    let out = ff_imaging::metadata::bare(&told).unwrap();
    assert!(out.len() <= gif.len() && !out.windows(5).any(|w| w == b"Maker") && same(&gif, &out));
}
fn crc(b: &[u8]) -> u32 {
    !b.iter().fold(!0u32, |c, b| {
        (0..8).fold(
            c ^ *b as u32,
            |c, _| if c & 1 == 1 { 0xEDB8_8320 ^ (c >> 1) } else { c >> 1 },
        )
    })
}
