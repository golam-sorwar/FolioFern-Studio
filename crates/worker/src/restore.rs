//! Enlarging and cleaning pictures with a small local network, in overlapping tiles so that memory stays bounded.
//! The network was trained on photographs and invents plausible detail; it does not recover what was lost.
use ff_core::{FfError, Result, Warning};
use ff_imaging::{
    network::{self, Layer},
    Picture,
};
use image::{imageops::FilterType, DynamicImage, RgbImage, RgbaImage};
use std::sync::{
    atomic::{AtomicUsize, Ordering},
    Mutex,
};
use tract_onnx::prelude::Framework as _;

/// Pixels of the original that one step looks at, and how many of them at each edge only help their neighbours.
const TILE: u32 = 192;
const EDGE: u32 = 16;
/// What the network enlarges by.
const FOUR: usize = 4;
/// The layers of the published network, and how many values it carries for each pixel.
const LAYERS: usize = 34;
const WIDE: i64 = 64;

/// Reads the weights. The file is known by its digest, and the shape of every layer is checked all the same.
pub fn open(file: &std::path::Path) -> Result<Vec<Layer>> {
    let wrong = || FfError::damaged("the picture model could not be read");
    let m = tract_onnx::onnx().proto_model_for_path(file).map_err(|_| wrong())?;
    let parts = m.graph.ok_or_else(wrong)?.initializer;
    let numbers = |name: String, dims: &[i64]| -> Result<Vec<f32>> {
        let t = parts.iter().find(|t| t.name == name && t.dims == dims);
        let raw = &t.ok_or_else(wrong)?.raw_data;
        Ok(raw
            .as_chunks::<4>()
            .0
            .iter()
            .map(|b| f32::from_le_bytes([b[0], b[1], b[2], b[3]]))
            .collect())
    };
    (0..LAYERS)
        .map(|i| {
            let last = i == LAYERS - 1;
            let (from, to) = (if i == 0 { 3 } else { WIDE }, if last { 48 } else { WIDE });
            let weights = numbers(format!("w{i}"), &[to, from, 3, 3])?;
            let bias = numbers(format!("b{i}"), &[to])?;
            let slope = (!last).then(|| numbers(format!("s{i}"), &[to, 1, 1])).transpose()?;
            Layer::new(from as usize, &weights, &bias, slope.as_deref()).ok_or_else(wrong)
        })
        .collect()
}

/// Runs the network on a square that starts at `x`, `y`. Beyond the edge of the picture its last pixels repeat.
/// Gives the square four times as large, as values from 0 to 1 for each colour in turn.
fn square(net: &[Layer], img: &RgbImage, x: i64, y: i64, side: u32) -> Result<Vec<f32>> {
    let n = side as usize;
    let at = |c: usize, py: usize, px: usize| {
        let q = |v: i64, most: u32| v.clamp(0, most as i64 - 1) as u32;
        img.get_pixel(q(x + px as i64, img.width()), q(y + py as i64, img.height()))[c] as f32 / 255.0
    };
    let input: Vec<f32> = (0..n * n * 3).map(|i| at(i % 3, i / 3 / n, i / 3 % n)).collect();
    let v = network::run(net, n, n, &input).filter(|v| v.len() == 48 * n * n);
    let v = v.ok_or_else(|| FfError::damaged("the picture model answered in another shape"))?;
    // The network adds to a plain enlargement: sixteen neighbouring values for every pixel and colour.
    let mut big = vec![0f32; 3 * n * n * FOUR * FOUR];
    for (i, b) in big.iter_mut().enumerate() {
        let (c, rest) = (i / (n * n * 16), i % (n * n * 16));
        let (by, bx) = (rest / (n * FOUR), rest % (n * FOUR));
        let (py, px) = (by / FOUR, bx / FOUR);
        let part = c * 16 + by % FOUR * FOUR + bx % FOUR;
        *b = v[(py * n + px) * 48 + part] + at(c, py, px);
    }
    Ok(big)
}

/// The picture `scale` times as large, where 1 only cleans it.
fn enlarge(
    net: &[Layer],
    img: &RgbImage,
    scale: u32,
    side: u32,
    edge: u32,
    say: &(dyn Fn(usize, usize) + Sync),
) -> Result<RgbImage> {
    let core = side - 2 * edge;
    let (w, h) = img.dimensions();
    let tiles: Vec<(u32, u32)> = (0..h.div_ceil(core))
        .flat_map(|r| (0..w.div_ceil(core)).map(move |c| (c * core, r * core)))
        .collect();
    let out = Mutex::new(RgbImage::new(w * scale, h * scale));
    let (next, done, wrong) = (AtomicUsize::new(0), AtomicUsize::new(0), Mutex::new(None));
    let shrink = FOUR / scale as usize;
    let work = || {
        while let Some((x, y)) = tiles.get(next.fetch_add(1, Ordering::Relaxed)) {
            let big = match square(net, img, *x as i64 - edge as i64, *y as i64 - edge as i64, side) {
                Ok(b) => b,
                Err(e) => {
                    next.store(tiles.len(), Ordering::Relaxed);
                    if let Ok(mut w) = wrong.lock() {
                        *w = Some(e);
                    }
                    return;
                }
            };
            let wide = side as usize * FOUR;
            let first = edge as usize * FOUR;
            if let Ok(mut o) = out.lock() {
                for oy in 0..(h - y).min(core) * scale {
                    for ox in 0..(w - x).min(core) * scale {
                        let mut p = [0u8; 3];
                        for (c, p) in p.iter_mut().enumerate() {
                            let mut sum = 0.0;
                            for dy in 0..shrink {
                                let row = (c * wide + first + oy as usize * shrink + dy) * wide;
                                let from = row + first + ox as usize * shrink;
                                sum += big[from..from + shrink].iter().sum::<f32>();
                            }
                            *p = (sum / (shrink * shrink) as f32 * 255.0).round().clamp(0.0, 255.0) as u8;
                        }
                        o.put_pixel(x * scale + ox, y * scale + oy, image::Rgb(p));
                    }
                }
            }
            say(done.fetch_add(1, Ordering::Relaxed) + 1, tiles.len());
        }
    };
    say(0, tiles.len());
    let threads = std::thread::available_parallelism()
        .map_or(1, |n| n.get())
        .min(4)
        .min(tiles.len());
    std::thread::scope(|s| {
        (1..threads).for_each(|_| {
            s.spawn(work);
        });
        work()
    });
    if let Some(e) = wrong.into_inner().ok().flatten() {
        return Err(e);
    }
    out.into_inner().map_err(|_| FfError::WorkerCrashed)
}

pub fn restore(p: &mut Picture, scale: u8, gentle: bool, say: &(dyn Fn(usize, usize) + Sync)) -> Result<()> {
    if !matches!(scale, 1 | 2 | 4) {
        return Err(FfError::invalid(
            "pictures can be enlarged 2 or 4 times, or cleaned at their own size",
        ));
    }
    if p.frames.len() != 1 {
        return Err(FfError::invalid("choose a picture without animation"));
    }
    let id = if gentle { "restore-gentle" } else { "restore" };
    let files = ff_convert::components::files(ff_convert::components::root().as_deref(), id)?;
    ff_imaging::geometry::orient(p)?;
    let f = &mut p.frames[0];
    let scale = scale as u32;
    let (w, h) = (f.image.width(), f.image.height());
    let size = |v: u32| v.saturating_mul(scale);
    ff_imaging::decode::check_budget(size(w), size(h), 4, 2)?;
    let deep = f.image.color().bits_per_pixel() / f.image.color().channel_count() as u16 > 8;
    let alpha = f.image.color().has_alpha().then(|| {
        let a = f.image.to_rgba8();
        image::GrayImage::from_fn(w, h, |x, y| image::Luma([a.get_pixel(x, y)[3]]))
    });
    let alpha = alpha.filter(|a| a.pixels().any(|p| p[0] < 255));
    let grey = matches!(f.image.color(), image::ColorType::L8 | image::ColorType::L16);
    let big = enlarge(&open(&files[0])?, &f.image.to_rgb8(), scale, TILE, EDGE, say)?;
    f.image = match alpha {
        Some(a) => {
            let a = image::imageops::resize(&a, w * scale, h * scale, FilterType::CatmullRom);
            let mut out = RgbaImage::new(w * scale, h * scale);
            for ((o, c), a) in out.pixels_mut().zip(big.pixels()).zip(a.pixels()) {
                *o = image::Rgba([c[0], c[1], c[2], a[0]]);
            }
            DynamicImage::ImageRgba8(out)
        }
        // A picture without colour must not get any.
        None if grey => DynamicImage::ImageLuma8(DynamicImage::ImageRgb8(big).to_luma8()),
        None => DynamicImage::ImageRgb8(big),
    };
    p.touched = true;
    p.warnings.push(Warning::new(
        "detail-invented",
        "fine detail was made up by a local model; do not use it as evidence or for identity photos",
    ));
    if deep {
        p.warnings.push(Warning::new("depth-reduced", "8 bits for each colour"));
    }
    Ok(())
}

/// Lets a component work once on something tiny.
pub fn attempt(c: &ff_core::Component, files: &[std::path::PathBuf]) -> Result<()> {
    match c.kind {
        ff_core::ComponentKind::Translate => {
            let t = ff_convert::translate::open(files)?;
            match t.translate(&["1".into()], 1, &|_| true) {
                Some(v) if v.len() == 1 => Ok(()),
                _ => Err(FfError::invalid("this translation model does not work here")),
            }
        }
        ff_core::ComponentKind::Restore => square(&open(&files[0])?, &RgbImage::new(32, 32), 0, 0, 32).map(|_| ()),
        ff_core::ComponentKind::Background => crate::cutout::open(&files[0]).map(|_| ()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Needs the component, so it runs where `FF_COMPONENT_TESTS` names a folder made by `scripts/models.mjs`.
    #[test]
    fn tiles_leave_no_seams() {
        let Some(d) = std::env::var_os("FF_COMPONENT_TESTS") else {
            return;
        };
        let file = std::path::Path::new(&d).join("restore/realesr-general-x4v3.onnx");
        let img = RgbImage::from_fn(150, 100, |x, y| {
            let v = ((x * x + y * 7) % 200) as u8;
            image::Rgb([v, (x + y) as u8, 255 - v])
        });
        let once = enlarge(&open(&file).unwrap(), &img, 2, 220, 34, &|_, _| {}).unwrap();
        let count = AtomicUsize::new(0);
        let parts = enlarge(&open(&file).unwrap(), &img, 2, 96, EDGE, &|n, t| {
            count.fetch_max(n, Ordering::Relaxed);
            assert_eq!(t, 6);
        })
        .unwrap();
        assert_eq!((parts.dimensions(), count.into_inner()), ((300, 200), 6));
        let far = once
            .iter()
            .zip(parts.iter())
            .map(|(a, b)| a.abs_diff(*b))
            .max()
            .unwrap();
        // This pattern is far harsher than a picture; photographs and scans stay within 3 of 255.
        assert!(far <= 10, "tiles differ by up to {far}");
    }
}
