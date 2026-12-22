//! Subject separation with a small local network (U²-Net, portable variant).
use ff_core::{FfError, Result};
use ff_imaging::Picture;
use image::{imageops::FilterType, DynamicImage, GrayImage};
use tract_onnx::prelude::*;

const SIDE: usize = 320;

pub fn open(file: &std::path::Path) -> Result<std::sync::Arc<TypedRunnableModel>> {
    tract_onnx::onnx()
        .model_for_path(file)
        .and_then(|m| m.with_input_fact(0, f32::fact([1, 3, SIDE, SIDE]).into()))
        .and_then(|m| m.into_optimized())
        .and_then(|m| m.into_runnable())
        .map_err(failed)
}
fn failed(_: TractError) -> FfError {
    FfError::damaged("the background model could not run")
}

/// How strongly each pixel belongs to the main subject.
fn mask(img: &DynamicImage) -> Result<GrayImage> {
    let files = ff_convert::components::files(ff_convert::components::root().as_deref(), "background")?;
    let net = open(&files[0])?;
    let small = img
        .resize_exact(SIDE as u32, SIDE as u32, FilterType::Lanczos3)
        .to_rgb8();
    let top = small.iter().copied().max().unwrap_or(255).max(1) as f32;
    let (mean, spread) = ([0.485, 0.456, 0.406], [0.229, 0.224, 0.225]);
    let input = tract_ndarray::Array4::from_shape_fn((1, 3, SIDE, SIDE), |(_, c, y, x)| {
        (small.get_pixel(x as u32, y as u32)[c] as f32 / top - mean[c]) / spread[c]
    });
    let out = net.run(tvec!(Tensor::from(input).into())).map_err(failed)?;
    let v = out[0].to_plain_array_view::<f32>().map_err(failed)?;
    let (lo, hi) = v.iter().fold((f32::MAX, f32::MIN), |a, x| (a.0.min(*x), a.1.max(*x)));
    if !hi.is_finite() || hi - lo <= 0.2 {
        return Err(FfError::invalid("no clear subject was found in this picture"));
    }
    let m = GrayImage::from_raw(
        SIDE as u32,
        SIDE as u32,
        v.iter().map(|x| ((x - lo) / (hi - lo) * 255.0) as u8).collect(),
    )
    .ok_or_else(|| FfError::damaged("mask"))?;
    Ok(image::imageops::resize(
        &m,
        img.width(),
        img.height(),
        FilterType::CatmullRom,
    ))
}

pub fn remove(p: &mut Picture, background: Option<&str>) -> Result<()> {
    if p.frames.len() != 1 {
        return Err(FfError::invalid("choose a picture without animation"));
    }
    ff_imaging::apply(
        p,
        &ff_core::Operation::Orient {
            mode: ff_core::OrientMode::Auto,
        },
    )?;
    let fill = background.map(ff_imaging::geometry::colour).transpose()?;
    let f = &mut p.frames[0];
    let m = mask(&f.image)?;
    let mut img = f.image.to_rgba8();
    for (px, k) in img.pixels_mut().zip(m.pixels()) {
        // A gentle curve settles nearly solid and nearly empty areas without hardening the edge.
        let t = ((k[0] as f32 / 255.0 - 0.08) / 0.84).clamp(0.0, 1.0);
        let a = px[3] as f32 * t * t * (3.0 - 2.0 * t);
        match fill {
            None => px[3] = a.round() as u8,
            Some(c) => {
                let a = a / 255.0;
                for i in 0..3 {
                    px[i] = (px[i] as f32 * a + c[i] as f32 * (1.0 - a)).round() as u8;
                }
                px[3] = 255;
            }
        }
    }
    f.image = DynamicImage::ImageRgba8(img);
    p.touched = true;
    p.warnings.push(ff_core::Warning::new(
        "check-edges",
        "look closely at hair, glass and fine edges",
    ));
    Ok(())
}
