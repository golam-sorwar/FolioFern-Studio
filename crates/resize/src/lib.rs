//! Resampling on its own: it takes minutes to compile and depends on nothing that changes often.
use fast_image_resize as fir;
use image::DynamicImage;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kernel {
    Lanczos,
    Bicubic,
    Nearest,
}

/// Antialiased, premultiplied-alpha scaling of a region (x, y, width, height). Colour depth is kept.
pub fn resize(
    img: &DynamicImage,
    from: (u32, u32, u32, u32),
    w: u32,
    h: u32,
    k: Kernel,
) -> Result<DynamicImage, String> {
    let alg = match k {
        Kernel::Lanczos => fir::ResizeAlg::Convolution(fir::FilterType::Lanczos3),
        Kernel::Bicubic => fir::ResizeAlg::Convolution(fir::FilterType::CatmullRom),
        Kernel::Nearest => fir::ResizeAlg::Nearest,
    };
    let opts = fir::ResizeOptions::new().resize_alg(alg).use_alpha(true).crop(
        from.0 as f64,
        from.1 as f64,
        from.2 as f64,
        from.3 as f64,
    );
    let mut out = if matches!(img, DynamicImage::ImageRgba16(_)) {
        DynamicImage::new_rgba16(w, h)
    } else {
        DynamicImage::new_rgba8(w, h)
    };
    fir::Resizer::new()
        .resize(img, &mut out, &opts)
        .map_err(|e| e.to_string())?;
    Ok(out)
}
