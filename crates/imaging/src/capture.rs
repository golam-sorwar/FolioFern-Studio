//! Pure pixel helpers for capture concealment, scrolling seam stitching, colour sampling, and pixel measurement.

use ff_core::{Area, FfError, Result, Warning};
use image::{Rgba, RgbaImage};
use serde::{Deserialize, Serialize};

const MAX_STITCH_FRAMES: usize = 256;
const MAX_STITCH_HEIGHT: u32 = 65_536;
const MAX_STITCH_PIXELS: u64 = 120_000_000;
const SEAM_CONFIDENCE_THRESHOLD: f32 = 0.90;
const SEAM_REJECT_THRESHOLD: f32 = 0.50;
const FLAT_VARIANCE_THRESHOLD: f32 = 1.5;

/// Destructively overwrites every pixel inside `regions` with an opaque solid fill.
///
/// Always returns a brand-new flat `RgbaImage` with alpha forced to 255 inside
/// every removed region so no original pixel data, alpha ghosts, or layers remain.
pub fn permanent_remove(img: &RgbaImage, regions: &[Area], fill: [u8; 4]) -> RgbaImage {
    let (w, h) = img.dimensions();
    let mut out = RgbaImage::from_raw(w, h, img.as_raw().to_vec()).unwrap_or_else(|| RgbaImage::new(w, h));
    if w == 0 || h == 0 {
        return out;
    }

    let solid = Rgba([fill[0], fill[1], fill[2], 255]);
    let wf = w as f32;
    let hf = h as f32;

    for region in regions {
        if !region.x.is_finite()
            || !region.y.is_finite()
            || !region.w.is_finite()
            || !region.h.is_finite()
            || region.w <= 0.0
            || region.h <= 0.0
        {
            continue;
        }

        let x0 = region.x.floor().clamp(0.0, wf) as u32;
        let y0 = region.y.floor().clamp(0.0, hf) as u32;
        let x1 = region.right().ceil().clamp(0.0, wf) as u32;
        let y1 = region.bottom().ceil().clamp(0.0, hf) as u32;

        if x1 <= x0 || y1 <= y0 {
            continue;
        }

        for y in y0..y1 {
            for x in x0..x1 {
                out.put_pixel(x, y, solid);
            }
        }
    }

    out
}

/// Encodes `img` into a clean PNG containing only critical image chunks (`IHDR`, `IDAT`, `IEND`).
///
/// Guarantees zero text chunks (`tEXt`, `iTXt`, `zTXt`), zero EXIF (`eXIf`), and zero thumbnails.
pub fn encode_clean_png(img: &RgbaImage) -> Result<Vec<u8>> {
    let (w, h) = img.dimensions();
    if w == 0 || h == 0 {
        return Err(FfError::invalid("cannot encode an empty image"));
    }

    let mut out = Vec::new();
    {
        let mut encoder = png::Encoder::new(&mut out, w, h);
        encoder.set_color(png::ColorType::Rgba);
        encoder.set_depth(png::BitDepth::Eight);
        let mut writer = encoder
            .write_header()
            .map_err(|e| FfError::damaged(format!("png header: {e}")))?;
        writer
            .write_image_data(img.as_raw())
            .map_err(|e| FfError::damaged(format!("png data: {e}")))?;
        writer
            .finish()
            .map_err(|e| FfError::damaged(format!("png finish: {e}")))?;
    }
    Ok(out)
}

/// Metadata describing one seam between consecutive scrolling capture frames.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct StitchSeam {
    pub frame_index: usize,
    pub overlap_rows: u32,
    pub confidence: f32,
    pub uncertain: bool,
}

/// Result of stitching consecutive scrolling capture frames.
#[derive(Debug, Clone)]
pub struct StitchResult {
    pub image: RgbaImage,
    pub seams: Vec<StitchSeam>,
    pub warnings: Vec<Warning>,
}

/// Evaluates normalized similarity (`0.0..=1.0`) and visual variance over a candidate vertical overlap.
fn evaluate_overlap(prev: &RgbaImage, next: &RgbaImage, overlap: u32, max_rows: u32, max_cols: u32) -> (f32, f32) {
    let width = prev.width();
    let prev_h = prev.height();
    let start_y = prev_h.saturating_sub(overlap);

    let row_step = if max_rows == 0 { 1 } else { (overlap / max_rows).max(1) };
    let col_step = if max_cols == 0 { 1 } else { (width / max_cols).max(1) };

    let prev_raw = prev.as_raw();
    let next_raw = next.as_raw();
    let row_bytes = width as usize * 4;

    let mut sad: u64 = 0;
    let mut samples: u64 = 0;
    let mut luma_sum: f64 = 0.0;
    let mut luma_sq_sum: f64 = 0.0;

    let mut dy = 0u32;
    while dy < overlap {
        let p_off = (start_y + dy) as usize * row_bytes;
        let n_off = dy as usize * row_bytes;
        let mut x = 0u32;
        while x < width {
            let px = x as usize * 4;
            let pi = p_off + px;
            let ni = n_off + px;
            if pi + 3 < prev_raw.len() && ni + 3 < next_raw.len() {
                let pr = prev_raw[pi];
                let pg = prev_raw[pi + 1];
                let pb = prev_raw[pi + 2];
                let pa = prev_raw[pi + 3];
                let nr = next_raw[ni];
                let ng = next_raw[ni + 1];
                let nb = next_raw[ni + 2];
                let na = next_raw[ni + 3];

                sad +=
                    pr.abs_diff(nr) as u64 + pg.abs_diff(ng) as u64 + pb.abs_diff(nb) as u64 + pa.abs_diff(na) as u64;

                let luma = 0.299 * pr as f64 + 0.587 * pg as f64 + 0.114 * pb as f64;
                luma_sum += luma;
                luma_sq_sum += luma * luma;
                samples += 1;
            }
            x = x.saturating_add(col_step);
        }
        dy = dy.saturating_add(row_step);
    }

    if samples == 0 {
        return (0.0, 0.0);
    }

    let mad = sad as f64 / (samples as f64 * 4.0);
    let similarity = (1.0 - mad / 255.0).clamp(0.0, 1.0) as f32;
    let mean = luma_sum / samples as f64;
    let variance = (luma_sq_sum / samples as f64 - mean * mean).max(0.0).sqrt() as f32;

    (similarity, variance)
}

/// Stitches vertically scrolled frames together, cropping overlapping seams so no rows duplicate.
pub fn stitch_scroll_frames(frames: &[RgbaImage], min_overlap: u32, max_overlap: u32) -> Result<StitchResult> {
    if frames.is_empty() {
        return Err(FfError::invalid("stitching requires at least one frame"));
    }
    if frames.len() > MAX_STITCH_FRAMES {
        return Err(FfError::invalid(format!(
            "scrolling capture supports at most {MAX_STITCH_FRAMES} frames"
        )));
    }

    let width = frames[0].width();
    if width == 0 || frames[0].height() == 0 {
        return Err(FfError::invalid("scrolling frames must be non-empty"));
    }
    for frame in frames.iter().skip(1) {
        if frame.width() != width || frame.height() == 0 {
            return Err(FfError::invalid(
                "all scrolling frames must have the same non-zero width and non-zero height",
            ));
        }
    }

    if frames.len() == 1 {
        return Ok(StitchResult {
            image: frames[0].clone(),
            seams: Vec::new(),
            warnings: Vec::new(),
        });
    }

    let mut seams = Vec::with_capacity(frames.len().saturating_sub(1));
    let mut warnings = Vec::new();
    let mut total_height: u32 = frames[0].height();

    for (pair_idx, pair) in frames.windows(2).enumerate() {
        let idx = pair_idx + 1;
        let prev = &pair[0];
        let next = &pair[1];
        let lo = min_overlap.max(1);
        let hi = max_overlap.min(prev.height()).min(next.height());

        if hi < lo {
            let seam = StitchSeam {
                frame_index: idx,
                overlap_rows: 0,
                confidence: 0.0,
                uncertain: true,
            };
            warnings.push(Warning::new(
                "scroll-seam-uncertain",
                format!("frame {idx} is too short for the requested overlap range"),
            ));
            total_height = total_height
                .checked_add(next.height())
                .ok_or_else(|| FfError::invalid("stitched image height overflow"))?;
            seams.push(seam);
            continue;
        }

        // Fast subsampled scan over every candidate overlap row count.
        let mut candidates: Vec<(u32, f32)> = Vec::with_capacity((hi - lo + 1) as usize);
        for ov in lo..=hi {
            let (sim, variance) = evaluate_overlap(prev, next, ov, 48, 64);
            let flat_penalty = if variance < FLAT_VARIANCE_THRESHOLD { 0.15 } else { 0.0 };
            // Slight tie-breaker favours deeper genuine overlap over accidental tiny matching strips.
            let rank = sim - flat_penalty + 0.0001 * (ov as f32 / hi as f32);
            candidates.push((ov, rank));
        }

        candidates.sort_by(|a, b| b.1.total_cmp(&a.1));
        candidates.truncate(8);

        // Exact full-pixel refinement on the top coarse candidates.
        let mut best_ov = lo;
        let mut best_sim = 0.0f32;
        let mut best_var = 0.0f32;
        let mut best_rank = f32::NEG_INFINITY;

        for (ov, _) in candidates {
            let (sim, variance) = evaluate_overlap(prev, next, ov, 0, 0);
            let flat_penalty = if variance < FLAT_VARIANCE_THRESHOLD { 0.15 } else { 0.0 };
            let rank = sim - flat_penalty + 0.0001 * (ov as f32 / hi as f32);
            if rank > best_rank {
                best_rank = rank;
                best_ov = ov;
                best_sim = sim;
                best_var = variance;
            }
        }

        let featureless = best_var < FLAT_VARIANCE_THRESHOLD;
        let (overlap_rows, confidence, uncertain) = if best_sim < SEAM_REJECT_THRESHOLD {
            (0, best_sim, true)
        } else if best_sim < SEAM_CONFIDENCE_THRESHOLD || featureless {
            let conf = if featureless {
                (best_sim * 0.6).min(0.6)
            } else {
                best_sim
            };
            (best_ov, conf, true)
        } else {
            (best_ov, best_sim, false)
        };

        if uncertain {
            warnings.push(Warning::new(
                "scroll-seam-uncertain",
                format!(
                    "seam before frame {idx} has low confidence ({:.0}%)",
                    confidence * 100.0
                ),
            ));
        }

        let added = next.height().saturating_sub(overlap_rows);
        total_height = total_height
            .checked_add(added)
            .ok_or_else(|| FfError::invalid("stitched image height overflow"))?;
        if total_height > MAX_STITCH_HEIGHT || width as u64 * total_height as u64 > MAX_STITCH_PIXELS {
            return Err(FfError::invalid(
                "stitched image exceeds the safe size limit for scrolling capture",
            ));
        }

        seams.push(StitchSeam {
            frame_index: idx,
            overlap_rows,
            confidence,
            uncertain,
        });
    }

    let row_bytes = width as usize * 4;
    let total_bytes = (total_height as usize)
        .checked_mul(row_bytes)
        .ok_or_else(|| FfError::invalid("stitched image buffer size overflow"))?;
    let mut stitched = vec![0u8; total_bytes];

    // Copy frame 0 verbatim.
    let f0_bytes = frames[0].as_raw();
    stitched[..f0_bytes.len()].copy_from_slice(f0_bytes);
    let mut dst_row = frames[0].height() as usize;

    // Append only the non-overlapping rows of each subsequent frame.
    for (frame, seam) in frames.iter().skip(1).zip(seams.iter()) {
        let skip = seam.overlap_rows as usize;
        let keep = (frame.height() as usize).saturating_sub(skip);
        if keep == 0 {
            continue;
        }
        let src_start = skip * row_bytes;
        let src_end = src_start + keep * row_bytes;
        let dst_start = dst_row * row_bytes;
        let dst_end = dst_start + keep * row_bytes;
        stitched[dst_start..dst_end].copy_from_slice(&frame.as_raw()[src_start..src_end]);
        dst_row += keep;
    }

    let image = RgbaImage::from_raw(width, total_height, stitched)
        .ok_or_else(|| FfError::damaged("failed to construct stitched image buffer"))?;

    Ok(StitchResult { image, seams, warnings })
}

/// Colour value sampled at a pixel, formatted for HEX, RGB, and HSL display.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SampledColour {
    pub r: u8,
    pub g: u8,
    pub b: u8,
    pub a: u8,
    pub hex: String,
    pub rgb: String,
    pub hsl: String,
}

/// Samples a single pixel and formats its HEX, RGB, and HSL strings.
pub fn sample_colour(img: &RgbaImage, x: u32, y: u32) -> Result<SampledColour> {
    if x >= img.width() || y >= img.height() {
        return Err(FfError::invalid("colour sample point lies outside the image"));
    }

    let [r, g, b, a] = img.get_pixel(x, y).0;
    let hex = if a == 255 {
        format!("#{r:02X}{g:02X}{b:02X}")
    } else {
        format!("#{r:02X}{g:02X}{b:02X}{a:02X}")
    };

    let rgb = if a == 255 {
        format!("rgb({r}, {g}, {b})")
    } else {
        format!("rgba({r}, {g}, {b}, {:.2})", a as f32 / 255.0)
    };

    let rf = r as f32 / 255.0;
    let gf = g as f32 / 255.0;
    let bf = b as f32 / 255.0;
    let max = rf.max(gf).max(bf);
    let min = rf.min(gf).min(bf);
    let delta = max - min;
    let l = (max + min) * 0.5;
    let s = if delta == 0.0 {
        0.0
    } else {
        delta / (1.0 - (2.0 * l - 1.0).abs())
    };
    let h = if delta == 0.0 {
        0.0
    } else if (max - rf).abs() < f32::EPSILON {
        60.0 * ((gf - bf) / delta).rem_euclid(6.0)
    } else if (max - gf).abs() < f32::EPSILON {
        60.0 * (((bf - rf) / delta) + 2.0)
    } else {
        60.0 * (((rf - gf) / delta) + 4.0)
    };

    let h_deg = (h.round() as i32).rem_euclid(360) as u32;
    let s_pct = (s * 100.0).round().clamp(0.0, 100.0) as u32;
    let l_pct = (l * 100.0).round().clamp(0.0, 100.0) as u32;

    let hsl = if a == 255 {
        format!("hsl({h_deg}, {s_pct}%, {l_pct}%)")
    } else {
        format!("hsla({h_deg}, {s_pct}%, {l_pct}%, {:.2})", a as f32 / 255.0)
    };

    Ok(SampledColour {
        r,
        g,
        b,
        a,
        hex,
        rgb,
        hsl,
    })
}

/// Distance and angle measurement between two points across physical pixels and logical DIPs.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RulerMeasurement {
    pub dx: f32,
    pub dy: f32,
    pub physical_px: f32,
    pub logical_dip: f32,
    pub scale_factor: f32,
    pub angle_deg: f32,
}

/// Measures a pixel span, returning physical pixels, logical DIPs, deltas, and angle in degrees.
pub fn measure_ruler(x1: f32, y1: f32, x2: f32, y2: f32, scale_factor: f32) -> RulerMeasurement {
    let sx1 = if x1.is_finite() { x1 } else { 0.0 };
    let sy1 = if y1.is_finite() { y1 } else { 0.0 };
    let sx2 = if x2.is_finite() { x2 } else { 0.0 };
    let sy2 = if y2.is_finite() { y2 } else { 0.0 };
    let scale = if scale_factor.is_finite() && scale_factor > 0.0 {
        scale_factor
    } else {
        1.0
    };

    let dx = sx2 - sx1;
    let dy = sy2 - sy1;
    let physical_px = dx.hypot(dy);
    let logical_dip = physical_px / scale;
    let angle_deg = if dx == 0.0 && dy == 0.0 {
        0.0
    } else {
        dy.atan2(dx).to_degrees()
    };

    RulerMeasurement {
        dx,
        dy,
        physical_px,
        logical_dip,
        scale_factor: scale,
        angle_deg,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn png_chunk_types(bytes: &[u8]) -> Vec<[u8; 4]> {
        assert!(bytes.len() >= 8 && &bytes[..8] == b"\x89PNG\r\n\x1a\n");
        let mut pos = 8;
        let mut types = Vec::new();
        while pos + 12 <= bytes.len() {
            let len = u32::from_be_bytes([bytes[pos], bytes[pos + 1], bytes[pos + 2], bytes[pos + 3]]) as usize;
            let kind = [bytes[pos + 4], bytes[pos + 5], bytes[pos + 6], bytes[pos + 7]];
            types.push(kind);
            pos += 12 + len;
        }
        types
    }

    #[test]
    fn permanent_removal_leaves_zero_original_pixels_and_clean_png_has_no_metadata() {
        let mut src = RgbaImage::new(40, 30);
        for y in 0..30 {
            for x in 0..40 {
                // Distinct sensitive pattern with varied alpha inside the target box.
                src.put_pixel(
                    x,
                    y,
                    Rgba([
                        ((x * 7 + y * 3) % 250) as u8,
                        ((x * 5 + y * 11) % 250) as u8,
                        ((x * 13 + y * 2) % 250) as u8,
                        180,
                    ]),
                );
            }
        }

        let region = Area {
            x: 8.0,
            y: 6.0,
            w: 16.0,
            h: 12.0,
        };
        // Pass semi-transparent fill alpha=40 to verify alpha is forced opaque (255).
        let cleaned = permanent_remove(&src, &[region], [17, 23, 31, 40]);

        for y in 0..30 {
            for x in 0..40 {
                let p = cleaned.get_pixel(x, y).0;
                if (8..24).contains(&x) && (6..18).contains(&y) {
                    assert_eq!(p, [17, 23, 31, 255], "pixel ({x},{y}) must be opaque fill");
                } else {
                    assert_eq!(p, src.get_pixel(x, y).0, "outside pixel ({x},{y}) must be unchanged");
                }
            }
        }

        let encoded = encode_clean_png(&cleaned).expect("encode clean png");
        let chunks = png_chunk_types(&encoded);
        for forbidden in [b"tEXt", b"iTXt", b"zTXt", b"eXIf", b"tIME", b"pHYs"] {
            assert!(
                !chunks.contains(forbidden),
                "clean PNG must not contain metadata chunk {:?}",
                std::str::from_utf8(forbidden)
            );
        }

        let decoded = image::load_from_memory(&encoded).expect("decode clean png").to_rgba8();
        assert_eq!(decoded.dimensions(), (40, 30));
        for y in 6..18 {
            for x in 8..24 {
                assert_eq!(decoded.get_pixel(x, y).0, [17, 23, 31, 255]);
            }
        }
    }

    #[test]
    fn scrolling_stitch_removes_exact_overlap_with_no_doubled_seam_rows() {
        // Synthetic 3-frame scrolling table: total height 220, width 120, unique visual pattern per row.
        let width = 120u32;
        let full_height = 220u32;
        let mut truth = RgbaImage::new(width, full_height);
        for y in 0..full_height {
            let row_band = y / 20;
            let is_border = y % 20 == 0;
            for x in 0..width {
                let is_col_border = x % 40 == 0;
                let px = if is_border || is_col_border {
                    Rgba([45, 55, 65, 255])
                } else {
                    // Encode row index into distinct horizontal stripes so every row is unambiguous.
                    let stripe = if (x + y * 3) % 11 < 4 { 210 } else { 245 };
                    Rgba([
                        ((row_band * 23 + y) % 200 + 30) as u8,
                        stripe,
                        ((x * 2 + y * 5) % 210 + 25) as u8,
                        255,
                    ])
                };
                truth.put_pixel(x, y, px);
            }
        }

        let crop_rows = |start: u32, height: u32| -> RgbaImage {
            let mut f = RgbaImage::new(width, height);
            for y in 0..height {
                for x in 0..width {
                    f.put_pixel(x, y, *truth.get_pixel(x, start + y));
                }
            }
            f
        };

        // Frame 0: 0..100, Frame 1: 70..170 (overlap 30), Frame 2: 120..220 (overlap 50).
        let frames = vec![crop_rows(0, 100), crop_rows(70, 100), crop_rows(120, 100)];
        let result = stitch_scroll_frames(&frames, 10, 80).expect("stitch frames");

        assert_eq!(result.image.dimensions(), (width, full_height));
        assert_eq!(result.seams.len(), 2);
        assert_eq!(result.seams[0].overlap_rows, 30);
        assert!(!result.seams[0].uncertain);
        assert!(result.seams[0].confidence > 0.99);
        assert_eq!(result.seams[1].overlap_rows, 50);
        assert!(!result.seams[1].uncertain);
        assert!(result.seams[1].confidence > 0.99);
        assert!(result.warnings.is_empty());
        assert_eq!(result.image.as_raw(), truth.as_raw());

        // Unrelated frames should flag an uncertain seam with an explicit warning.
        let solid_a = RgbaImage::from_pixel(40, 40, Rgba([20, 20, 20, 255]));
        let solid_b = RgbaImage::from_pixel(40, 40, Rgba([230, 230, 230, 255]));
        let mismatched = stitch_scroll_frames(&[solid_a, solid_b], 5, 25).expect("stitch mismatched");
        assert_eq!(mismatched.seams.len(), 1);
        assert!(mismatched.seams[0].uncertain);
        assert_eq!(mismatched.seams[0].overlap_rows, 0);
        assert!(!mismatched.warnings.is_empty());
    }

    #[test]
    fn colour_sampler_formats_hex_rgb_and_hsl_accurately() {
        let mut img = RgbaImage::new(4, 2);
        img.put_pixel(0, 0, Rgba([255, 0, 0, 255]));
        img.put_pixel(1, 0, Rgba([0, 255, 0, 255]));
        img.put_pixel(2, 0, Rgba([0, 0, 255, 255]));
        img.put_pixel(3, 0, Rgba([13, 92, 54, 255]));
        img.put_pixel(0, 1, Rgba([255, 255, 255, 128]));

        let red = sample_colour(&img, 0, 0).expect("sample red");
        assert_eq!(red.hex, "#FF0000");
        assert_eq!(red.rgb, "rgb(255, 0, 0)");
        assert_eq!(red.hsl, "hsl(0, 100%, 50%)");

        let green = sample_colour(&img, 1, 0).expect("sample green");
        assert_eq!(green.hex, "#00FF00");
        assert_eq!(green.hsl, "hsl(120, 100%, 50%)");

        let blue = sample_colour(&img, 2, 0).expect("sample blue");
        assert_eq!(blue.hex, "#0000FF");
        assert_eq!(blue.hsl, "hsl(240, 100%, 50%)");

        let forest = sample_colour(&img, 3, 0).expect("sample forest");
        assert_eq!(forest.hex, "#0D5C36");
        assert_eq!(forest.rgb, "rgb(13, 92, 54)");
        assert_eq!(forest.hsl, "hsl(151, 75%, 21%)");

        let translucent = sample_colour(&img, 0, 1).expect("sample translucent");
        assert_eq!(translucent.hex, "#FFFFFF80");
        assert_eq!(translucent.rgb, "rgba(255, 255, 255, 0.50)");
        assert_eq!(translucent.hsl, "hsla(0, 0%, 100%, 0.50)");

        assert!(sample_colour(&img, 4, 0).is_err());
    }

    #[test]
    fn ruler_computes_physical_and_logical_distance_across_dpi_scales() {
        let m1 = measure_ruler(10.0, 20.0, 40.0, 60.0, 1.0);
        assert!((m1.dx - 30.0).abs() < 1e-4);
        assert!((m1.dy - 40.0).abs() < 1e-4);
        assert!((m1.physical_px - 50.0).abs() < 1e-4);
        assert!((m1.logical_dip - 50.0).abs() < 1e-4);
        assert!((m1.angle_deg - 53.1301).abs() < 1e-2);

        let m2 = measure_ruler(10.0, 20.0, 40.0, 60.0, 2.0);
        assert!((m2.physical_px - 50.0).abs() < 1e-4);
        assert!((m2.logical_dip - 25.0).abs() < 1e-4);

        let m15 = measure_ruler(0.0, 0.0, 150.0, 0.0, 1.5);
        assert!((m15.physical_px - 150.0).abs() < 1e-4);
        assert!((m15.logical_dip - 100.0).abs() < 1e-4);
        assert!((m15.angle_deg - 0.0).abs() < 1e-4);

        // Invalid scale falls back safely to 1.0 without panicking.
        let safe = measure_ruler(0.0, 0.0, 10.0, 0.0, 0.0);
        assert!((safe.logical_dip - 10.0).abs() < 1e-4);
        assert!((safe.scale_factor - 1.0).abs() < 1e-4);
    }
}
