//! Cut-outs against drawings whose true colours and transparency are known.
use ff_core::{Backdrop, MaskEdge, Operation, Screen};
use ff_imaging::{backdrop, compare, decode::decode, mask, solve};
use image::{DynamicImage, GrayImage, ImageBuffer, Luma, Rgba, RgbaImage};

const SIDE: u32 = 240;
/// A round head with hairs of half a pixel and more around it, from 0 to 1.
fn share(x: u32, y: u32) -> f32 {
    let (dx, dy) = (x as f32 - 120.0, y as f32 - 120.0);
    let r = (dx * dx + dy * dy).sqrt();
    let body = (60.0 - r + 0.5).clamp(0.0, 1.0);
    let hair = ((dy.atan2(dx) * 40.0).cos() * 0.5 + 0.5).powi(3) * ((95.0 - r) / 35.0).clamp(0.0, 1.0);
    body.max(hair * 0.8)
}
const HAIR: [f32; 3] = [70.0, 45.0, 30.0];
fn scene(back: [f32; 3], light: f32) -> (DynamicImage, GrayImage) {
    let i = RgbaImage::from_fn(SIDE, SIDE, |x, y| {
        let a = share(x, y);
        // A wall is never lit evenly.
        let k = 1.0 - light * x as f32 / SIDE as f32;
        let v = [0, 1, 2].map(|c| (HAIR[c] * a + back[c] * k * (1.0 - a)).round() as u8);
        Rgba([v[0], v[1], v[2], 255])
    });
    let m = GrayImage::from_fn(SIDE, SIDE, |x, y| Luma([(share(x, y) * 255.0).round() as u8]));
    (i.into(), m)
}
/// Mean and largest difference from the subject laid over `under` as it would be with perfect data.
fn error(got: &DynamicImage, under: [f32; 3]) -> (f32, f32) {
    let (mut sum, mut n, mut most) = (0.0, 0, 0f32);
    for (x, y, p) in got.to_rgba8().enumerate_pixels() {
        let a = share(x, y);
        if !(0.02..0.98).contains(&a) {
            continue;
        }
        for c in 0..3 {
            let d = (p[c] as f32 - (HAIR[c] * a + under[c] * (1.0 - a))).abs();
            (sum, n, most) = (sum + d, n + 1, most.max(d));
        }
    }
    (sum / n as f32, most)
}
const DARK: [f32; 3] = [20.0, 30.0, 60.0];
const OVER: Option<[u8; 4]> = Some([20, 30, 60, 255]);

#[test]
fn hair_brings_no_bright_rim_along() {
    let (img, m) = scene([235.0, 235.0, 225.0], 0.1);
    let plain = error(&mask::lay(&img, &m, OVER, None).unwrap(), DARK);
    let clean = backdrop::purify(&img, &m, None).unwrap();
    let clean = error(&mask::lay(&clean, &m, OVER, None).unwrap(), DARK);
    println!("rim without {plain:?}, with {clean:?}");
    assert!(plain.0 > 12.0, "{plain:?}");
    assert!(clean.0 < 2.0 && clean.0 * 6.0 < plain.0, "{plain:?} {clean:?}");
}

#[test]
fn a_green_wall_goes_with_its_light_and_hair_stays() {
    let green = [40.0, 180.0, 70.0];
    let (img, truth) = scene(green, 0.25);
    let wall = backdrop::wall(&img).unwrap();
    assert!(
        (0..3).all(|c| (wall[c] as f32) < green[c] + 2.0 && wall[c] as f32 > green[c] * 0.7),
        "{wall:?}"
    );
    let s = Screen::default();
    let mut m = backdrop::key(&img, wall, &s).unwrap();
    mask::adjust(&mut m, &MaskEdge::default(), &[]).unwrap();
    assert!(m.enumerate_pixels().all(|(x, y, v)| match truth.get_pixel(x, y)[0] {
        0 => v[0] == 0,
        255 => v[0] == 255,
        _ => true,
    }));
    let off = m
        .pixels()
        .zip(truth.pixels())
        .filter(|(_, t)| !matches!(t[0], 0 | 255))
        .fold((0u64, 0u64), |a, (v, t)| (a.0 + v[0].abs_diff(t[0]) as u64, a.1 + 1));
    let clean = backdrop::purify(&img, &m, Some((wall, s.spill))).unwrap();
    let e = error(&mask::lay(&clean, &m, OVER, None).unwrap(), DARK);
    println!("alpha {} of 255, colour {e:?}", off.0 as f32 / off.1 as f32);
    assert!(off.0 / off.1 < 26, "{off:?}");
    assert!(e.0 < 8.0, "{e:?}");
    // No pixel keeps a green cast.
    let out = mask::lay(&clean, &m, None, None).unwrap().to_rgba8();
    let green = |p: &Rgba<u8>| p[1] as i32 - p[0].max(p[2]) as i32;
    let seen = out.enumerate_pixels().filter(|(_, _, p)| p[3] >= 26);
    let worst = seen.max_by_key(|(_, _, p)| green(p)).unwrap();
    println!(
        "greenest {worst:?} true {:?} was {:?}",
        truth.get_pixel(worst.0, worst.1),
        img.to_rgba8().get_pixel(worst.0, worst.1)
    );
    assert!(out
        .pixels()
        .all(|p| p[3] < 26 || p[1] as i32 <= p[0].max(p[2]) as i32 + 12));
}

#[test]
fn colours_of_clothes_and_skin_survive_a_green_wall() {
    let patches = [
        [224, 172, 140],
        [250, 250, 250],
        [10, 10, 10],
        [200, 30, 40],
        [40, 70, 200],
        [230, 200, 40],
        [128, 128, 128],
    ];
    let img: DynamicImage = RgbaImage::from_fn(280, 80, |x, y| {
        let inside = (20..60).contains(&y) && x % 40 >= 8 && x % 40 < 32;
        let [r, g, b] = if inside {
            patches[(x / 40) as usize]
        } else {
            [40, 180, 70]
        };
        Rgba([r, g, b, 255])
    })
    .into();
    let wall = backdrop::wall(&img).unwrap();
    assert_eq!(wall, [40, 180, 70]);
    let m = backdrop::key(&img, wall, &Screen::default()).unwrap();
    let clean = backdrop::purify(&img, &m, Some((wall, 100.0))).unwrap().to_rgba8();
    for (n, want) in patches.iter().enumerate() {
        let (x, y) = (n as u32 * 40 + 20, 40);
        assert_eq!(m.get_pixel(x, y)[0], 255, "{want:?}");
        let got = clean.get_pixel(x, y);
        assert!(
            (0..3).all(|c| got[c].abs_diff(want[c]) <= 24),
            "{want:?} became {got:?}"
        );
    }
    assert_eq!(m.get_pixel(2, 2)[0], 0);
}

#[test]
fn a_picture_without_a_wall_is_refused() {
    let (img, _) = scene([200.0, 200.0, 200.0], 0.0);
    assert!(backdrop::wall(&img).is_err());
    assert!(backdrop::key(&img, [120, 125, 120], &Screen::default()).is_err());
    let far = Screen {
        reach: 140.0,
        ..Default::default()
    };
    assert!(backdrop::key(&img, [0, 200, 0], &far).is_err());
}

#[test]
fn a_blurred_background_holds_nothing_of_the_subject() {
    // A dark subject before a bright wall with a line on it.
    let img: DynamicImage = RgbaImage::from_fn(400, 300, |x, y| {
        let v = if (150..250).contains(&x) && y > 80 {
            10
        } else if (40..44).contains(&x) {
            0
        } else {
            220
        };
        Rgba([v, v, v, 255])
    })
    .into();
    let m = GrayImage::from_fn(400, 300, |x, y| {
        Luma([if (150..250).contains(&x) && y > 80 { 255 } else { 0 }])
    });
    let b = backdrop::draw(&img, &m, &Backdrop::Blur { amount: 50.0 }).unwrap();
    let out = mask::lay(&img, &m, None, Some(&b)).unwrap().to_rgba8();
    // Beside the subject the wall keeps its brightness: no dark glow.
    for x in [120, 140, 147, 252, 260, 300] {
        assert!(out.get_pixel(x, 200)[0] >= 214, "{x}: {:?}", out.get_pixel(x, 200));
    }
    assert_eq!(out.get_pixel(200, 200)[0], 10);
    // The line is spread out instead of gone or sharp.
    assert!(
        (120..216).contains(&out.get_pixel(42, 150)[0]),
        "{:?}",
        out.get_pixel(42, 150)
    );
    assert!(backdrop::draw(&img, &m, &Backdrop::Blur { amount: 0.0 }).is_err());
}

#[test]
fn a_gradient_runs_the_chosen_way_and_sixteen_bits_stay() {
    let img: DynamicImage = DynamicImage::ImageRgba16(ImageBuffer::from_pixel(200, 100, Rgba([30_001, 2, 3, 65_535])));
    let m = GrayImage::from_fn(200, 100, |x, _| Luma([if x < 50 { 255 } else { 0 }]));
    let g = |angle| Backdrop::Gradient {
        from: "#000000".into(),
        to: "#ffffff".into(),
        angle,
    };
    let out = mask::lay(&img, &m, None, Some(&backdrop::draw(&img, &m, &g(0.0)).unwrap())).unwrap();
    let DynamicImage::ImageRgba16(o) = &out else {
        panic!("16 bits were lost")
    };
    assert_eq!(o.get_pixel(10, 10).0, [30_001, 2, 3, 65_535]);
    assert!(o.get_pixel(60, 5)[0] < o.get_pixel(190, 5)[0] && o.get_pixel(199, 5)[0] > 64_000);
    assert_eq!(o.get_pixel(100, 5), o.get_pixel(100, 95));
    let down = backdrop::draw(&img, &m, &g(90.0)).unwrap().to_rgba8();
    assert!(down.get_pixel(100, 0)[0] < 3 && down.get_pixel(100, 99)[0] > 252);
}

#[test]
fn a_limit_is_filled_with_the_closer_looking_kind_of_jpg() {
    // Red writing on white suffers most from colours at half size.
    let i = RgbaImage::from_fn(400, 300, |x, y| {
        let on = (x / 3 + y / 5) % 4 == 0 && y % 20 < 12;
        Rgba(if on { [220, 0, 0, 255] } else { [255, 255, 255, 255] })
    });
    let mut src = std::io::Cursor::new(vec![]);
    i.write_to(&mut src, image::ImageFormat::Png).unwrap();
    let src = src.into_inner();
    let p = decode(&src, None).unwrap();
    let run = |json: &str| {
        let op: Operation = serde_json::from_str(json).unwrap();
        solve::encode(p.clone(), &src, &op, &|| false).unwrap()
    };
    let max = run(r#"{"op":"encode","format":"jpeg","quality":80,"fullChroma":true}"#)
        .bytes
        .len();
    let e = run(&format!(r#"{{"op":"encode","format":"jpeg","maxBytes":{max}}}"#));
    assert!(e.bytes.len() <= max);
    let loss = |b: &[u8]| compare::pictures(p.clone(), decode(b, None).unwrap()).unwrap().mean;
    let half = run(r#"{"op":"encode","format":"jpeg","quality":94}"#);
    println!("full {} half at 94 {}", loss(&e.bytes), loss(&half.bytes));
    assert!(loss(&e.bytes) < loss(&half.bytes));
    // With room to spare nothing is held back.
    let e = run(r#"{"op":"encode","format":"jpeg","maxBytes":2000000}"#);
    assert_eq!(e.facts.quality, Some(100));
}
