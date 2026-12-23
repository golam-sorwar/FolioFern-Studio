//! Subject separation with a small local network (U²-Net, portable variant).
use ff_core::{FfError, Operation, Result};
use ff_imaging::{backdrop, geometry, mask, Picture};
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

/// How strongly each part belongs to the main subject, as a small picture.
pub fn guess(img: &DynamicImage) -> Result<GrayImage> {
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
    GrayImage::from_raw(
        SIDE as u32,
        SIDE as u32,
        v.iter().map(|x| ((x - lo) / (hi - lo) * 255.0) as u8).collect(),
    )
    .ok_or_else(|| FfError::damaged("mask"))
}

/// `known` is a guess made before for the same picture, which takes most of the time.
pub fn remove(p: &mut Picture, op: &Operation, known: Option<&GrayImage>) -> Result<()> {
    let Operation::RemoveBackground {
        background,
        strokes,
        edge,
        backdrop,
        wall,
    } = op
    else {
        return Err(FfError::invalid("this step separates no subject"));
    };
    if p.frames.len() != 1 && wall.is_none() {
        return Err(FfError::invalid(
            "choose a picture without animation, or one with a wall of one colour behind the subject",
        ));
    }
    geometry::orient(p)?;
    let fill = background.as_deref().map(geometry::colour).transpose()?;
    // One colour for all frames, or the edge would flicker.
    let screen = wall
        .as_ref()
        .map(|w| {
            let c = match &w.colour {
                Some(c) => geometry::colour(c).map(|[r, g, b, _]| [r, g, b])?,
                None => backdrop::wall(p.image())?,
            };
            Ok::<_, FfError>((c, w))
        })
        .transpose()?;
    p.map(|img| {
        let made;
        let m = match (screen, known) {
            (Some((c, w)), _) => {
                let mut m = backdrop::key(img, c, w)?;
                mask::adjust(&mut m, edge, strokes)?;
                m
            }
            (_, Some(g)) => mask::settle(img, g, edge, strokes)?,
            _ => {
                made = guess(img)?;
                mask::settle(img, &made, edge, strokes)?
            }
        };
        let behind = backdrop.as_ref().map(|b| backdrop::draw(img, &m, b)).transpose()?;
        let light = screen.map(|(c, w)| (c, w.spill));
        if edge.clean || light.is_some() {
            mask::lay(&backdrop::purify(img, &m, light)?, &m, fill, behind.as_ref())
        } else {
            mask::lay(img, &m, fill, behind.as_ref())
        }
    })?;
    p.warn("check-edges", "look closely at hair, glass and fine edges");
    Ok(())
}
