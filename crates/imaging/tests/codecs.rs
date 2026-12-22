//! HEIC and AVIF. The files in `made` come from another encoder, so reading them is a check from outside.
use ff_core::FfError;
use ff_imaging::{decode::decode, heic, Picture};
use image::Rgba;

fn made(f: &str) -> Vec<u8> {
    std::fs::read(format!("{}/tests/made/{f}", env!("CARGO_MANIFEST_DIR"))).unwrap()
}
/// What was drawn: red, green, blue and a gradient, one in each quarter.
fn drawn(x: u32, y: u32, w: u32, h: u32) -> [u8; 3] {
    match (x < w / 2, y < h / 2) {
        (true, true) => [220, 30, 40],
        (false, true) => [30, 180, 60],
        (true, false) => [40, 60, 210],
        _ => [(x * 255 / w) as u8, (y * 255 / h) as u8, 128],
    }
}
/// Average difference from the drawing.
fn off(p: &Picture, w: u32, h: u32) -> f64 {
    assert_eq!(p.size(), (w, h));
    let i = p.frames[0].image.to_rgba8();
    let sum: u64 = i
        .enumerate_pixels()
        .flat_map(|(x, y, p)| {
            let d = drawn(x, y, w, h);
            (0..3).map(move |c| p[c].abs_diff(d[c]) as u64)
        })
        .sum();
    sum as f64 / (w * h * 3) as f64
}

#[test]
fn avif_pictures_of_every_layout_look_as_drawn() {
    for (f, limit) in [
        ("lossless.avif", 0.0),
        ("half.avif", 4.0),
        ("full-ten.avif", 1.5),
        ("deep-limited.avif", 3.0),
    ] {
        let p = decode(&made(f), None).unwrap();
        let d = off(&p, 96, 64);
        assert!(d <= limit, "{f} is off by {d}");
        assert!(p.warnings.is_empty() && p.source_format == "avif", "{f}");
        // More than eight bits are kept.
        let deep = p.frames[0].image.color().bytes_per_pixel() == 8;
        assert_eq!(deep, f.contains("ten") || f.contains("deep"), "{f}");
    }
    let g = decode(&made("grey.avif"), None).unwrap();
    let i = g.frames[0].image.to_rgba8();
    let l = |c: [u32; 3]| ((c[0] * 299 + c[1] * 587 + c[2] * 114) / 1000) as u8;
    for (x, y) in [(20, 15), (70, 15), (20, 50)] {
        let p = i.get_pixel(x, y);
        assert!(p[0] == p[1] && p[1] == p[2]);
        assert!(p[0].abs_diff(l(drawn(x, y, 96, 64).map(u32::from))) < 4);
    }
}

#[test]
fn avif_tiles_turns_and_transparency_are_put_together() {
    let p = decode(&made("grid.avif"), None).unwrap();
    assert_eq!(p.size(), (256, 128));
    let i = p.frames[0].image.to_rgba8();
    for (x, y) in [(60, 30), (190, 30), (60, 100), (127, 63), (129, 63)] {
        let d = drawn(x, y, 256, 128);
        assert!((0..3).all(|c| i.get_pixel(x, y)[c].abs_diff(d[c]) < 12), "{x},{y}");
    }

    // A quarter turn to the left, then top and bottom swapped.
    let p = decode(&made("turned.avif"), None).unwrap();
    assert_eq!((p.size(), p.orientation), ((64, 96), 1));
    let i = p.frames[0].image.to_rgba8();
    let at = |x, y, c: [u8; 3]| {
        let p = i.get_pixel(x, y);
        assert!((0..3).all(|k| p[k].abs_diff(c[k]) < 8), "{x},{y} is {p:?}");
    };
    at(16, 24, [220, 30, 40]);
    at(48, 24, [40, 60, 210]);
    at(16, 72, [30, 180, 60]);

    for f in ["alpha.avif", "prem.avif"] {
        let p = decode(&made(f), None).unwrap();
        let i = p.frames[0].image.to_rgba8();
        assert!(i.get_pixel(20, 0)[3] < 12 && i.get_pixel(20, 63)[3] > 243, "{f}");
        let Rgba([r, g, b, a]) = *i.get_pixel(20, 28);
        assert!(
            (100..=128).contains(&a) && r.abs_diff(220) < 12 && g.abs_diff(30) < 12 && b.abs_diff(40) < 12,
            "{f} {r} {g} {b} {a}"
        );
    }
}

#[test]
fn damaged_containers_are_refused_without_a_crash() {
    for f in ["half.avif", "grid.avif", "alpha.avif", "turned.avif"] {
        let good = made(f);
        for cut in (0..good.len()).step_by(7) {
            let _ = decode(&good[..cut], None);
        }
        let mut s = 0x2545_F491u32;
        for _ in 0..300 {
            let mut b = good.clone();
            for _ in 0..3 {
                s ^= s << 13;
                s ^= s >> 17;
                s ^= s << 5;
                let n = b.len();
                b[12 + s as usize % (n - 12)] ^= (s >> 24) as u8;
            }
            let _ = decode(&b, None);
        }
    }
}

#[test]
fn heic_pictures_open_when_this_computer_can() {
    // Every Mac comes with the codec.
    assert!(heic::ready() || !cfg!(any(target_os = "macos", feature = "heif")));
    if !heic::ready() {
        let e = decode(&made("plain.heic"), None).err();
        assert!(
            matches!(e, Some(FfError::PackMissing { ref pack }) if pack == "heif"),
            "{e:?}"
        );
        return;
    }
    let p = decode(&made("plain.heic"), None).unwrap();
    let d = off(&p, 96, 64);
    assert!(d < 4.0, "{d}");
    let p = decode(&made("alpha.heic"), None).unwrap();
    let i = p.frames[0].image.to_rgba8();
    assert!(i.get_pixel(20, 0)[3] < 12 && i.get_pixel(20, 63)[3] > 243);
    let Rgba([r, g, b, a]) = *i.get_pixel(20, 28);
    assert!((100..=128).contains(&a) && r.abs_diff(220) < 14 && g.abs_diff(30) < 14 && b.abs_diff(40) < 14);
    // A damaged picture is the file's fault, not a missing codec.
    let mut bad = made("plain.heic");
    let n = bad.len() - 200;
    bad.truncate(n);
    assert!(!matches!(decode(&bad, None), Err(FfError::PackMissing { .. })));
}

/// Our own encoder and a phone-sized picture: a decoder that only copes with tiny files would pass above.
#[test]
fn a_large_avif_we_saved_opens_again() {
    let img = image::RgbImage::from_fn(1600, 1200, |x, y| {
        image::Rgb([(x / 7) as u8, (y / 5) as u8, ((x + y) / 11) as u8])
    });
    let mut c = std::io::Cursor::new(vec![]);
    img.write_to(&mut c, image::ImageFormat::Png).unwrap();
    let step = serde_json::from_str(r#"{"op":"encode","format":"avif","quality":80}"#).unwrap();
    let e = ff_imaging::solve::encode(decode(c.get_ref(), None).unwrap(), c.get_ref(), &step, &|| false).unwrap();
    let p = decode(&e.bytes, None).unwrap();
    assert_eq!(p.size(), (1600, 1200));
    let b = p.frames[0].image.to_rgb8();
    let sum: u64 = img
        .as_raw()
        .iter()
        .zip(b.as_raw())
        .map(|(a, b)| a.abs_diff(*b) as u64)
        .sum();
    assert!((sum as f64 / img.as_raw().len() as f64) < 2.0);
}
