//! What each format keeps of depth, colours, HDR, transparency and time, and what is said about the rest.
//! The files in `made` come from other encoders. `phone.heic` is an invented photo with the marks of a phone.
use ff_core::Operation;
use ff_imaging::{apply, compare, decode, decode::decode, hdr, heic, solve, Encoded, Frame, Picture};
use image::{DynamicImage, ImageBuffer, Rgba, RgbaImage};

fn made(f: &str) -> Vec<u8> {
    std::fs::read(format!("{}/tests/made/{f}", env!("CARGO_MANIFEST_DIR"))).unwrap()
}
fn encode(p: Picture, src: &[u8], json: &str) -> Encoded {
    let op: Operation = serde_json::from_str(json).unwrap();
    solve::encode(p, src, &op, &|| false).unwrap()
}
fn run(src: &[u8], json: &str) -> Encoded {
    encode(decode(src, None).unwrap(), src, json)
}
fn told(e: &Encoded) -> Vec<&str> {
    e.facts.warnings.iter().map(|w| w.code.as_str()).collect()
}
fn again(e: &Encoded) -> Picture {
    decode(&e.bytes, None).unwrap()
}
/// A drawing with soft edges, moving to the right.
fn moving(delays: &[u32]) -> Picture {
    let mut p = decode(&png(&RgbaImage::new(1, 1).into()), None).unwrap();
    p.frames = delays
        .iter()
        .enumerate()
        .map(|(n, d)| Frame {
            image: DynamicImage::ImageRgba8(RgbaImage::from_fn(64, 48, |x, y| {
                let r = ((x as f32 - 20.0 - 10.0 * n as f32).powi(2) + (y as f32 - 24.0).powi(2)).sqrt();
                let a = ((15.0 - r) / 4.0 + 0.5).clamp(0.0, 1.0);
                Rgba([200, 40, 60, (a * 255.0) as u8])
            })),
            delay_ms: *d,
        })
        .collect();
    (p.plays, p.touched) = (3, true);
    p
}
fn png(i: &DynamicImage) -> Vec<u8> {
    let mut c = std::io::Cursor::new(vec![]);
    i.write_to(&mut c, image::ImageFormat::Png).unwrap();
    c.into_inner()
}

#[test]
fn an_animated_avif_opens_with_every_frame_time_and_soft_edge() {
    let p = decode(&made("moving.avif"), None).unwrap();
    assert_eq!(p.frames.iter().map(|f| f.delay_ms).collect::<Vec<_>>(), [100, 250, 70]);
    // Shown once and repeated twice.
    assert_eq!(p.plays, 3);
    for (n, f) in p.frames.iter().enumerate() {
        let i = f.image.to_rgba8();
        let near = |x, y, want: [u8; 4]| {
            let got = i.get_pixel(x, y).0;
            assert!((0..4).all(|c| got[c].abs_diff(want[c]) < 14), "{n} {x} {y}: {got:?}");
        };
        near(28 + 20 * n as u32, 32, [220, 30 + 80 * n as u8, 40, 255]);
        near(48, 61, [20, 90, 200, 128]);
        assert_eq!(i.get_pixel(2, 2)[3], 0);
    }
    assert_eq!(decode::inspect(&made("moving.avif"), "a.avif").unwrap().frames, 3);
    // Other formats get the same frames and times; one that can't move says so.
    for f in ["png", "webp"] {
        let e = run(
            &made("moving.avif"),
            &format!(r#"{{"op":"encode","format":"{f}","lossless":true}}"#),
        );
        let d = compare::pictures(p.clone(), again(&e)).unwrap();
        assert!(d.identical, "{f} {d:?}");
    }
    let e = run(&made("moving.avif"), r#"{"op":"encode","format":"jpeg","quality":90}"#);
    assert!(told(&e).contains(&"first-frame-only"));
}

#[test]
fn a_damaged_animation_is_refused_without_a_crash() {
    let good = made("moving.avif");
    let at = good.windows(4).position(|w| w == b"moov").unwrap();
    for i in at..(at + 1400).min(good.len()) {
        let mut b = good.clone();
        b[i] ^= 0xFF;
        let _ = decode(&b, None);
    }
    for n in (at..good.len()).step_by(97) {
        let _ = decode(&good[..n], None);
    }
}

#[test]
fn hdr_stays_hdr_where_the_format_can_hold_it() {
    for (file, transfer) in [("pq.avif", 16), ("hlg.avif", 18)] {
        let src = made(file);
        let p = decode(&src, None).unwrap();
        let mark = hdr::of(9, transfer);
        assert!(p.hdr == mark && p.warnings.is_empty(), "{file}");
        for (f, limit) in [("png", 0.0), ("avif", 1.0)] {
            let mut p = p.clone();
            apply(
                &mut p,
                &serde_json::from_str(r#"{"op":"flip","axis":"horizontal"}"#).unwrap(),
            )
            .unwrap();
            let e = encode(
                p.clone(),
                &src,
                &format!(r#"{{"op":"encode","format":"{f}","quality":95}}"#),
            );
            assert!(told(&e).is_empty(), "{file} {f} {:?}", told(&e));
            let q = again(&e);
            assert_eq!(q.hdr, mark, "{file} {f}");
            let d = compare::pictures(p, q).unwrap();
            assert!(d.mean <= limit, "{file} {f} {d:?}");
        }
        // Elsewhere it becomes an ordinary picture, not a grey one, and this is said.
        let e = run(&src, r#"{"op":"encode","format":"jpeg","quality":95}"#);
        assert!(told(&e).contains(&"hdr-tone-mapped"), "{file}");
        let (i, q) = (
            again(&e).frames[0].image.to_rgba8(),
            if transfer == 16 { 0.5807 } else { 0.75 },
        );
        let paper = i.get_pixel((q * 95.0f32).round() as u32, 30)[0];
        assert!((232..=250).contains(&paper), "{file} {paper}");
    }
}

#[test]
fn wide_colours_and_more_than_eight_bits_survive_or_are_reported() {
    let src = made("p3.avif");
    let p = decode(&src, None).unwrap();
    assert!(p.icc.is_some());
    // A colour beyond sRGB, with more steps than eight bits have.
    let mut p = p;
    p.frames.truncate(1);
    p.frames[0].image = DynamicImage::ImageRgba16(ImageBuffer::from_fn(128, 32, |x, y| {
        Rgba([65_535, (x * 40 + y) as u16, 900, 65_535])
    }));
    p.touched = true;
    for (f, warnings) in [
        ("tiff", vec![]),
        ("png", vec![]),
        ("avif", vec!["depth-ten"]),
        ("webp", vec!["depth-reduced"]),
        ("jpeg", vec!["depth-reduced"]),
        ("bmp", vec!["depth-reduced", "colours-converted"]),
    ] {
        let e = encode(
            p.clone(),
            &src,
            &format!(r#"{{"op":"encode","format":"{f}","quality":100}}"#),
        );
        assert_eq!(told(&e), warnings, "{f}");
        let q = again(&e);
        assert_eq!(q.icc.is_some(), f != "bmp", "{f}");
        let deep = q.frames[0].image.color().bytes_per_pixel() == 8;
        assert_eq!(deep, ["tiff", "png", "avif"].contains(&f), "{f}");
        let d = compare::pictures(p.clone(), q).unwrap();
        match f {
            "tiff" | "png" => assert!(d.identical, "{f} {d:?}"),
            "bmp" => {}
            _ => assert!(!d.identical && d.mean < 2.5, "{f} {d:?}"),
        }
    }
}

#[test]
fn time_and_transparent_edges_are_judged_apart_from_colours() {
    let p = moving(&[40, 130, 33]);
    let src = png(p.image());
    for f in ["png", "webp"] {
        let e = encode(
            p.clone(),
            &src,
            &format!(r#"{{"op":"encode","format":"{f}","quality":80}}"#),
        );
        let d = compare::pictures(p.clone(), again(&e)).unwrap();
        assert_eq!((d.frames, d.timing), ([3, 3], 0), "{f}");
        assert!(told(&e).is_empty(), "{f}");
        // Lossy colours never cost the edge anything.
        assert_eq!(d.edge_most, (f == "webp").then_some(0.0), "{f} {d:?}");
        assert_eq!(d.identical, f == "png");
    }
    let e = encode(p.clone(), &src, r#"{"op":"encode","format":"gif"}"#);
    assert_eq!(told(&e), ["edges-hardened", "timing-rounded"]);
    let q = again(&e);
    let d = compare::pictures(p.clone(), q.clone()).unwrap();
    assert!((1..=5).contains(&d.timing) && d.frames == [3, 3], "{d:?}");
    // Half transparent goes to the nearer side, so no edge is off by more than half.
    assert!((120.0..=128.0).contains(&d.edge_most.unwrap()), "{d:?}");
    // A still picture tells a frame apart from a missing one.
    let mut one = p.clone();
    one.frames.truncate(1);
    assert_eq!(compare::pictures(p, one).unwrap().frames, [3, 1]);
}

#[test]
fn a_phone_photo_becomes_an_upload_without_its_place() {
    if !heic::ready() {
        return;
    }
    let src = made("phone.heic");
    let i = decode::inspect(&src, "IMG_0001.HEIC").unwrap();
    assert!(i.has_gps && (i.width, i.height) == (600, 800) && i.profile.as_deref() == Some("Display P3"));
    let mut p = decode(&src, None).unwrap();
    let ops: Vec<Operation> = serde_json::from_str(
        r##"[{"op":"orient","mode":"auto"},
        {"op":"resize","width":600,"height":600,"mode":"pad","background":"#ffffff"},
        {"op":"metadata","policy":"remove-personal","colour":"srgb"}]"##,
    )
    .unwrap();
    ops.iter().for_each(|o| apply(&mut p, o).unwrap());
    let e = encode(
        p,
        &src,
        r##"{"op":"encode","format":"jpeg","maxBytes":199999,"background":"#ffffff"}"##,
    );
    assert!(e.bytes.len() < 200_000 && e.facts.warnings.is_empty(), "{:?}", told(&e));
    let q = again(&e);
    let px = q.frames[0].image.to_rgba8();
    assert_eq!(px.dimensions(), (600, 600));
    // White beside the picture, and the red mark at the top left: it stands upright.
    assert!((0..3).all(|c| px.get_pixel(20, 300)[c] >= 253));
    let mark = px.get_pixel(75 + 37, 37);
    assert!(mark[0] > 240 && mark[1] < 40, "{mark:?}");
    let i = decode::inspect(&e.bytes, "a.jpg").unwrap();
    assert!(!i.has_gps && i.metadata.is_empty() && i.orientation == 1);
}
