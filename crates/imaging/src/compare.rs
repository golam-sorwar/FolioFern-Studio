//! Measures what a saved picture lost, from the pixels a reader gets back.
use crate::{geometry, metadata, Picture};
use ff_core::{FfError, PictureDifference, Result};
use image::DynamicImage;

/// Compares pictures of the same size, frame by frame. Both are changed to the colours of a screen.
pub fn pictures(mut a: Picture, mut b: Picture) -> Result<PictureDifference> {
    geometry::orient(&mut a)?;
    geometry::orient(&mut b)?;
    if a.size() != b.size() || b.frames.is_empty() {
        return Err(FfError::invalid("the pictures differ in size"));
    }
    let same_colours = |a: &Picture, b: &Picture| {
        let icc = |p: &Picture| p.icc.clone().filter(|i| !metadata::is_srgb(i));
        a.hdr == b.hdr && icc(a) == icc(b)
    };
    let mut d = PictureDifference {
        identical: same_colours(&a, &b) && a.frames.len() == b.frames.len() && same(&a, &b),
        frames: [a.frames.len() as u32, b.frames.len() as u32],
        ..Default::default()
    };
    if a.frames.len() > 1 && b.frames.len() > 1 {
        let ends = |p: &Picture| {
            p.frames
                .iter()
                .scan(0u32, |t, f| {
                    *t = t.saturating_add(f.delay_ms);
                    Some(*t)
                })
                .collect::<Vec<_>>()
        };
        d.timing = ends(&a)
            .iter()
            .zip(&ends(&b))
            .map(|(x, y)| x.abs_diff(*y))
            .max()
            .unwrap_or(0);
        d.identical &= d.timing == 0 && a.plays == b.plays;
    }
    if d.identical {
        return Ok(d);
    }
    metadata::to_srgb(&mut a)?;
    metadata::to_srgb(&mut b)?;
    let (mut n, mut changed, mut sum) = (0u64, 0u64, 0f64);
    let (mut edge, mut edge_sum, mut edge_most) = (0u64, 0f64, 0f32);
    for (x, y) in a.frames.iter().zip(&b.frames) {
        let (x, y) = (wide(&x.image), wide(&y.image));
        for (p, q) in x.pixels().zip(y.pixels()) {
            n += 1;
            let shown = |p: &image::Rgba<u16>, c: usize| p[c] as f32 * p[3] as f32 / 65_535.0 / 257.0;
            let mut worst = 0f32;
            for c in 0..3 {
                let v = (shown(p, c) - shown(q, c)).abs();
                sum += v as f64;
                worst = worst.max(v);
            }
            d.most = d.most.max(worst);
            // Less than half a step of 8 bits is rounding between bit depths.
            changed += (worst >= 0.5 || p[3].abs_diff(q[3]) >= 128) as u64;
            if [p[3], q[3]].iter().any(|v| (1..u16::MAX).contains(v)) || p[3] != q[3] {
                let v = p[3].abs_diff(q[3]) as f32 / 257.0;
                (edge, edge_sum, edge_most) = (edge + 1, edge_sum + v as f64, edge_most.max(v));
            }
        }
    }
    d.changed = (changed as f64 / n.max(1) as f64) as f32;
    d.mean = (sum / (n.max(1) * 3) as f64) as f32;
    if edge > 0 {
        d.edge_mean = Some((edge_sum / edge as f64) as f32);
        d.edge_most = Some(edge_most);
    }
    Ok(d)
}

/// Equal numbers. A picture with 16 bits may be compared with one that has 8.
pub(crate) fn same(a: &Picture, b: &Picture) -> bool {
    a.frames.iter().zip(&b.frames).all(|(x, y)| match (&x.image, &y.image) {
        (DynamicImage::ImageRgba8(p), DynamicImage::ImageRgba8(q)) => p == q,
        (DynamicImage::ImageRgba16(p), DynamicImage::ImageRgba16(q)) => p == q,
        (p, q) => p.to_rgba16() == q.to_rgba16(),
    })
}

fn wide(i: &DynamicImage) -> std::borrow::Cow<'_, image::ImageBuffer<image::Rgba<u16>, Vec<u16>>> {
    match i {
        DynamicImage::ImageRgba16(i) => std::borrow::Cow::Borrowed(i),
        i => std::borrow::Cow::Owned(i.to_rgba16()),
    }
}
