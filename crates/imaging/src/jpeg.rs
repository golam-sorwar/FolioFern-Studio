//! JPEG paths the general decoder does not cover: CMYK and coefficient-preserving optimisation.
use ff_core::{FfError, Result};
use image::DynamicImage;

/// Number of components in the first frame header.
pub fn components(b: &[u8]) -> Option<u8> {
    if !b.starts_with(&[0xFF, 0xD8]) {
        return None;
    }
    let mut i = 2;
    while i + 9 < b.len() {
        if b[i] != 0xFF {
            return None;
        }
        let m = b[i + 1];
        if m == 0xFF {
            i += 1;
            continue;
        }
        if (0xC0..=0xCF).contains(&m) && ![0xC4, 0xC8, 0xCC].contains(&m) {
            return Some(b[i + 9]);
        }
        i += 2 + u16::from_be_bytes([b[i + 2], b[i + 3]]) as usize;
    }
    None
}

/// The 1 to 100 quality that best explains the brightness table, for judging whether saving again is worth it.
pub fn quality(b: &[u8]) -> Option<u8> {
    // The mean of the common example table at quality 50.
    const HALF: f64 = 57.625;
    let mut i = 2;
    while i + 4 < b.len() && b[i] == 0xFF {
        let n = u16::from_be_bytes([b[i + 2], b[i + 3]]) as usize;
        match b[i + 1] {
            0xDB if b[i + 4] & 15 == 0 => {
                let mean = if b[i + 4] >> 4 == 0 {
                    b.get(i + 5..i + 69)?.iter().map(|v| *v as f64).sum::<f64>()
                } else {
                    b.get(i + 5..i + 133)?
                        .as_chunks::<2>()
                        .0
                        .iter()
                        .map(|c| u16::from_be_bytes([c[0], c[1]]) as f64)
                        .sum::<f64>()
                } / 64.0;
                let k = mean / HALF * 100.0;
                let q = if k <= 100.0 { (200.0 - k) / 2.0 } else { 5000.0 / k };
                return Some(q.round().clamp(1.0, 100.0) as u8);
            }
            0xDA => return None,
            _ => i += 2 + n,
        }
    }
    None
}

fn guard<T>(what: &str, f: impl FnOnce() -> std::io::Result<T> + std::panic::UnwindSafe) -> Result<T> {
    // libjpeg reports fatal errors by unwinding.
    std::panic::catch_unwind(f)
        .map_err(|_| FfError::damaged(what))?
        .map_err(|_| FfError::damaged(what))
}

pub fn decode_cmyk(b: &[u8]) -> Result<(DynamicImage, bool)> {
    use img_parts::ImageICC;
    let icc = img_parts::jpeg::Jpeg::from_bytes(b.to_vec().into())
        .ok()
        .and_then(|j| j.icc_profile());
    let (w, h, mut px) = guard("CMYK JPEG", || {
        let d = mozjpeg::Decompress::new_mem(b)?;
        let mut s = d.to_colorspace(mozjpeg::ColorSpace::JCS_CMYK)?;
        let px: Vec<[u8; 4]> = s.read_scanlines()?;
        let r = (s.width() as u32, s.height() as u32, px);
        s.finish()?;
        Ok(r)
    })?;
    // Adobe writers store inverted ink values; the APP14 marker identifies them.
    let inverted = b.windows(5).take(1 << 20).any(|w| w == b"Adobe");
    if inverted {
        px.iter_mut().flatten().for_each(|v| *v = 255 - *v);
    }
    ink_to_colour(px.as_flattened(), w, h, icc.as_deref())
}

/// Turns amounts of ink, 255 being full, into colours. Tells whether a profile guided it.
pub fn ink_to_colour(px: &[u8], w: u32, h: u32, icc: Option<&[u8]>) -> Result<(DynamicImage, bool)> {
    let mut out = vec![0u8; px.len()];
    let done = icc
        .and_then(|p| {
            use moxcms::{ColorProfile, Layout, TransformOptions};
            let src = ColorProfile::new_from_slice(p).ok()?;
            let t = src
                .create_transform_8bit(
                    Layout::Rgba,
                    &ColorProfile::new_srgb(),
                    Layout::Rgba,
                    TransformOptions::default(),
                )
                .ok()?;
            t.transform(px, &mut out).ok()
        })
        .is_some();
    if !done {
        for (o, p) in out.as_chunks_mut::<4>().0.iter_mut().zip(px.as_chunks::<4>().0.iter()) {
            let k = 255 - p[3] as u32;
            for c in 0..3 {
                o[c] = ((255 - p[c] as u32) * k / 255) as u8;
            }
        }
    }
    out.as_chunks_mut::<4>().0.iter_mut().for_each(|p| p[3] = 255);
    let img = image::RgbaImage::from_raw(w, h, out).ok_or_else(|| FfError::damaged("CMYK picture"))?;
    Ok((DynamicImage::ImageRgba8(img), done))
}

/// Re-encodes the entropy-coded data only; every DCT coefficient is carried over unchanged.
pub fn optimise(b: &[u8]) -> Result<Vec<u8>> {
    use mozjpeg_sys::*;
    use std::{mem, ptr};
    guard("JPEG structure", || unsafe {
        // The error handler unwinds; both structs are leaked in that case, inside a short-lived worker.
        extern "C-unwind" fn fail(_: &mut jpeg_common_struct) {
            std::panic::resume_unwind(Box::new(()))
        }
        extern "C-unwind" fn quiet(_: &mut jpeg_common_struct, _: std::os::raw::c_int) {}
        let mut err: jpeg_error_mgr = mem::zeroed();
        jpeg_std_error(&mut err);
        err.error_exit = Some(fail);
        err.emit_message = Some(quiet);
        let mut src: jpeg_decompress_struct = mem::zeroed();
        let mut dst: jpeg_compress_struct = mem::zeroed();
        src.common.err = &mut err;
        dst.common.err = &mut err;
        jpeg_create_decompress(&mut src);
        jpeg_create_compress(&mut dst);
        jpeg_mem_src(&mut src, b.as_ptr(), b.len() as _);
        jpeg_read_header(&mut src, 1);
        let coef = jpeg_read_coefficients(&mut src);
        jpeg_copy_critical_parameters(&src, &mut dst);
        dst.optimize_coding = 1;
        jpeg_simple_progression(&mut dst);
        let (mut buf, mut len) = (ptr::null_mut::<u8>(), 0);
        jpeg_mem_dest(&mut dst, &mut buf, &mut len);
        jpeg_write_coefficients(&mut dst, coef);
        jpeg_finish_compress(&mut dst);
        jpeg_destroy_compress(&mut dst);
        jpeg_finish_decompress(&mut src);
        jpeg_destroy_decompress(&mut src);
        let out = std::slice::from_raw_parts(buf, len as usize).to_vec();
        libc_free(buf.cast());
        Ok(out)
    })
}
extern "C" {
    #[link_name = "free"]
    fn libc_free(p: *mut std::ffi::c_void);
}
