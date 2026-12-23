//! Visual image-pair comparison producing a difference heatmap PNG and tight changed bounding boxes.
use ff_core::{FfError, Result};
use image::{
    codecs::png::{CompressionType, FilterType, PngEncoder},
    ExtendedColorType, ImageEncoder, Rgba, RgbaImage,
};
use serde::{Deserialize, Serialize};

/// Safe upper bound on the union comparison canvas (64 MP -> 256 MiB RGBA heatmap).
const MAX_CANVAS_PIXELS: u64 = 64_000_000;
/// Cap on reported bounding boxes so pathological noise patterns cannot exhaust memory.
const MAX_REGIONS: usize = 256;
/// Highlight colour for pixels present in only one image when dimensions differ.
const OUT_OF_BOUNDS_COLOR: [u8; 4] = [255, 24, 64, 255];
/// Neutral dark backdrop for empty union corners outside both images.
const EMPTY_CORNER_COLOR: [u8; 4] = [24, 24, 24, 255];

/// Axis-aligned bounding box around a clustered region of changed pixels.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DiffBounds {
    pub x: u32,
    pub y: u32,
    pub width: u32,
    pub height: u32,
    pub changed_pixels: u64,
}

/// Complete visual comparison summary for a pair of RGBA images.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct VisualDiffReport {
    pub equal: bool,
    pub left_size: [u32; 2],
    pub right_size: [u32; 2],
    pub size_mismatch: bool,
    pub changed_pixels: u64,
    pub total_pixels: u64,
    pub changed_percent: f32,
    pub max_channel_diff: u8,
    pub regions: Vec<DiffBounds>,
    pub heatmap_png: Vec<u8>,
}

#[derive(Clone, Copy)]
struct GridCell {
    min_x: u32,
    min_y: u32,
    max_x: u32,
    max_y: u32,
    changed_pixels: u64,
}

impl GridCell {
    const EMPTY: Self = Self {
        min_x: u32::MAX,
        min_y: u32::MAX,
        max_x: 0,
        max_y: 0,
        changed_pixels: 0,
    };

    fn record(&mut self, x: u32, y: u32) {
        if self.changed_pixels == 0 {
            self.min_x = x;
            self.max_x = x;
            self.min_y = y;
            self.max_y = y;
        } else {
            self.min_x = self.min_x.min(x);
            self.max_x = self.max_x.max(x);
            self.min_y = self.min_y.min(y);
            self.max_y = self.max_y.max(y);
        }
        self.changed_pixels += 1;
    }
}

/// Compares two RGBA images pixel by pixel, tolerating up to `channel_tolerance` per channel.
///
/// Images of differing dimensions are aligned at `(0, 0)` over their overlapping region, while
/// pixels present in only one image are flagged as changed with `size_mismatch` set to `true`.
pub fn compare_image_pairs(left: &RgbaImage, right: &RgbaImage, channel_tolerance: u8) -> Result<VisualDiffReport> {
    let (lw, lh) = (left.width(), left.height());
    let (rw, rh) = (right.width(), right.height());
    if lw == 0 || lh == 0 || rw == 0 || rh == 0 {
        return Err(FfError::invalid("images must have non-zero dimensions"));
    }

    let max_w = lw.max(rw);
    let max_h = lh.max(rh);
    let total_pixels = (max_w as u64)
        .checked_mul(max_h as u64)
        .ok_or_else(|| FfError::invalid("comparison canvas dimensions overflow"))?;
    if total_pixels > MAX_CANVAS_PIXELS {
        return Err(FfError::invalid(
            "combined image dimensions exceed the safe visual comparison limit",
        ));
    }

    let left_size = [lw, lh];
    let right_size = [rw, rh];
    let size_mismatch = left_size != right_size;

    let cell_size = choose_cell_size(max_w, max_h);
    let grid_w = max_w.div_ceil(cell_size) as usize;
    let grid_h = max_h.div_ceil(cell_size) as usize;
    let grid_len = grid_w
        .checked_mul(grid_h)
        .ok_or_else(|| FfError::invalid("comparison grid dimensions overflow"))?;
    let mut grid = vec![GridCell::EMPTY; grid_len];

    let mut heatmap = RgbaImage::new(max_w, max_h);
    let mut changed_pixels = 0u64;
    let mut max_channel_diff = 0u8;

    for y in 0..max_h {
        let in_left_y = y < lh;
        let in_right_y = y < rh;
        let cy = (y / cell_size) as usize;
        let row_offset = cy * grid_w;

        for x in 0..max_w {
            let in_left = in_left_y && x < lw;
            let in_right = in_right_y && x < rw;

            match (in_left, in_right) {
                (true, true) => {
                    let lp = left.get_pixel(x, y).0;
                    let rp = right.get_pixel(x, y).0;
                    let diff = lp[0]
                        .abs_diff(rp[0])
                        .max(lp[1].abs_diff(rp[1]))
                        .max(lp[2].abs_diff(rp[2]))
                        .max(lp[3].abs_diff(rp[3]));
                    max_channel_diff = max_channel_diff.max(diff);

                    if diff > channel_tolerance {
                        changed_pixels += 1;
                        if let Some(cell) = grid.get_mut(row_offset + (x / cell_size) as usize) {
                            cell.record(x, y);
                        }
                        heatmap.put_pixel(x, y, Rgba(heat_color(diff)));
                    } else {
                        heatmap.put_pixel(x, y, Rgba(dimmed_gray(lp)));
                    }
                }
                (true, false) | (false, true) => {
                    max_channel_diff = u8::MAX;
                    changed_pixels += 1;
                    if let Some(cell) = grid.get_mut(row_offset + (x / cell_size) as usize) {
                        cell.record(x, y);
                    }
                    heatmap.put_pixel(x, y, Rgba(OUT_OF_BOUNDS_COLOR));
                }
                (false, false) => {
                    heatmap.put_pixel(x, y, Rgba(EMPTY_CORNER_COLOR));
                }
            }
        }
    }

    let regions = extract_regions(&grid, grid_w, grid_h);
    let heatmap_png = encode_heatmap_png(&heatmap)?;
    let changed_percent = ((changed_pixels as f64 / total_pixels as f64) * 100.0) as f32;
    let equal = !size_mismatch && changed_pixels == 0;

    Ok(VisualDiffReport {
        equal,
        left_size,
        right_size,
        size_mismatch,
        changed_pixels,
        total_pixels,
        changed_percent,
        max_channel_diff,
        regions,
        heatmap_png,
    })
}

fn choose_cell_size(width: u32, height: u32) -> u32 {
    let side = width.max(height);
    if side <= 256 {
        4
    } else if side <= 2048 {
        8
    } else {
        16
    }
}

fn dimmed_gray(pixel: [u8; 4]) -> [u8; 4] {
    let luma = (77 * pixel[0] as u32 + 150 * pixel[1] as u32 + 29 * pixel[2] as u32) >> 8;
    let visible = (luma * pixel[3] as u32) / 255;
    let dim = ((visible * 45) / 100) as u8;
    [dim, dim, dim, 255]
}

fn heat_color(diff: u8) -> [u8; 4] {
    let t = (diff as f32 / 255.0).clamp(0.0, 1.0);
    let g = (170.0 * (1.0 - t) + 20.0 * t).round().clamp(0.0, 255.0) as u8;
    let b = (32.0 * (1.0 - t) + 16.0 * t).round().clamp(0.0, 255.0) as u8;
    [255, g, b, 255]
}

/// Clusters occupied coarse cells via iterative 8-connected flood fill while preserving exact
/// pixel-tight bounds tracked per cell.
fn extract_regions(grid: &[GridCell], grid_w: usize, grid_h: usize) -> Vec<DiffBounds> {
    if grid.is_empty() || grid_w == 0 || grid_h == 0 {
        return Vec::new();
    }

    let mut visited = vec![false; grid.len()];
    let mut stack = Vec::new();
    let mut regions = Vec::new();

    for cy in 0..grid_h {
        for cx in 0..grid_w {
            let start = cy * grid_w + cx;
            let Some(start_cell) = grid.get(start) else {
                continue;
            };
            if visited[start] || start_cell.changed_pixels == 0 {
                continue;
            }

            visited[start] = true;
            stack.push((cx, cy));

            let mut min_x = u32::MAX;
            let mut min_y = u32::MAX;
            let mut max_x = 0u32;
            let mut max_y = 0u32;
            let mut count = 0u64;

            while let Some((ux, uy)) = stack.pop() {
                if let Some(cell) = grid.get(uy * grid_w + ux) {
                    min_x = min_x.min(cell.min_x);
                    min_y = min_y.min(cell.min_y);
                    max_x = max_x.max(cell.max_x);
                    max_y = max_y.max(cell.max_y);
                    count = count.saturating_add(cell.changed_pixels);
                }

                let y_lo = uy.saturating_sub(1);
                let y_hi = (uy + 1).min(grid_h - 1);
                let x_lo = ux.saturating_sub(1);
                let x_hi = (ux + 1).min(grid_w - 1);

                for ny in y_lo..=y_hi {
                    let row = ny * grid_w;
                    for nx in x_lo..=x_hi {
                        let idx = row + nx;
                        if !visited[idx] && grid[idx].changed_pixels > 0 {
                            visited[idx] = true;
                            stack.push((nx, ny));
                        }
                    }
                }
            }

            if count > 0 && max_x >= min_x && max_y >= min_y {
                regions.push(DiffBounds {
                    x: min_x,
                    y: min_y,
                    width: max_x - min_x + 1,
                    height: max_y - min_y + 1,
                    changed_pixels: count,
                });
            }
        }
    }

    if regions.len() <= 2048 {
        merge_overlapping_bounds(&mut regions);
    }

    regions.sort_by(|a, b| {
        b.changed_pixels
            .cmp(&a.changed_pixels)
            .then_with(|| a.y.cmp(&b.y))
            .then_with(|| a.x.cmp(&b.x))
    });
    regions.truncate(MAX_REGIONS);
    regions
}

fn bounds_overlap(a: &DiffBounds, b: &DiffBounds) -> bool {
    let ax2 = a.x as u64 + a.width as u64;
    let ay2 = a.y as u64 + a.height as u64;
    let bx2 = b.x as u64 + b.width as u64;
    let by2 = b.y as u64 + b.height as u64;
    (a.x as u64) < bx2 && (b.x as u64) < ax2 && (a.y as u64) < by2 && (b.y as u64) < ay2
}

fn merge_overlapping_bounds(regions: &mut Vec<DiffBounds>) {
    let mut merged = true;
    while merged {
        merged = false;
        let mut i = 0;
        while i < regions.len() {
            let mut j = i + 1;
            while j < regions.len() {
                if bounds_overlap(&regions[i], &regions[j]) {
                    let other = regions.swap_remove(j);
                    let x1 = regions[i].x.min(other.x);
                    let y1 = regions[i].y.min(other.y);
                    let x2 = (regions[i].x as u64 + regions[i].width as u64).max(other.x as u64 + other.width as u64);
                    let y2 = (regions[i].y as u64 + regions[i].height as u64).max(other.y as u64 + other.height as u64);
                    regions[i].x = x1;
                    regions[i].y = y1;
                    regions[i].width = (x2 - x1 as u64) as u32;
                    regions[i].height = (y2 - y1 as u64) as u32;
                    regions[i].changed_pixels = regions[i].changed_pixels.saturating_add(other.changed_pixels);
                    merged = true;
                } else {
                    j += 1;
                }
            }
            i += 1;
        }
    }
}

fn encode_heatmap_png(heatmap: &RgbaImage) -> Result<Vec<u8>> {
    let mut out = Vec::new();
    PngEncoder::new_with_quality(&mut out, CompressionType::Fast, FilterType::Adaptive)
        .write_image(
            heatmap.as_raw(),
            heatmap.width(),
            heatmap.height(),
            ExtendedColorType::Rgba8,
        )
        .map_err(|e| FfError::damaged(format!("heatmap encoder: {e}")))?;
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn gradient_image(width: u32, height: u32) -> RgbaImage {
        RgbaImage::from_fn(width, height, |x, y| {
            Rgba([
                ((x * 5) % 256) as u8,
                ((y * 7) % 256) as u8,
                (((x + y) * 3) % 256) as u8,
                255,
            ])
        })
    }

    #[test]
    fn identical_images_report_equal_and_zero_regions() {
        let left = gradient_image(48, 32);
        let right = left.clone();

        let report = compare_image_pairs(&left, &right, 0).unwrap();

        assert!(report.equal);
        assert!(!report.size_mismatch);
        assert_eq!(report.left_size, [48, 32]);
        assert_eq!(report.right_size, [48, 32]);
        assert_eq!(report.changed_pixels, 0);
        assert_eq!(report.total_pixels, 48 * 32);
        assert_eq!(report.changed_percent, 0.0);
        assert_eq!(report.max_channel_diff, 0);
        assert!(report.regions.is_empty());
        assert!(report.heatmap_png.starts_with(b"\x89PNG\r\n\x1a\n"));

        let decoded = image::load_from_memory(&report.heatmap_png).unwrap().to_rgba8();
        assert_eq!(decoded.dimensions(), (48, 32));
        for px in decoded.pixels() {
            assert_eq!(px[0], px[1]);
            assert_eq!(px[1], px[2]);
            assert_eq!(px[3], 255);
        }
    }

    #[test]
    fn changed_logo_is_located_with_tight_bounding_box_and_heatmap_png() {
        let left = RgbaImage::from_pixel(120, 90, Rgba([240, 240, 240, 255]));
        let mut right = left.clone();

        // Draw a two-part logo spanning x in 30..50, y in 20..36 with a 2 px internal gap.
        let mut expected_changed = 0u64;
        for y in 20..36 {
            for x in 30..39 {
                right.put_pixel(x, y, Rgba([20, 70, 220, 255]));
                expected_changed += 1;
            }
            for x in 41..50 {
                right.put_pixel(x, y, Rgba([20, 70, 220, 255]));
                expected_changed += 1;
            }
        }

        let report = compare_image_pairs(&left, &right, 0).unwrap();

        assert!(!report.equal);
        assert!(!report.size_mismatch);
        assert_eq!(report.changed_pixels, expected_changed);
        assert_eq!(report.total_pixels, 120 * 90);
        assert_eq!(report.max_channel_diff, 220);
        assert_eq!(report.regions.len(), 1);
        assert_eq!(
            report.regions[0],
            DiffBounds {
                x: 30,
                y: 20,
                width: 20,
                height: 16,
                changed_pixels: expected_changed,
            }
        );

        let decoded = image::load_from_memory(&report.heatmap_png).unwrap().to_rgba8();
        assert_eq!(decoded.dimensions(), (120, 90));

        let bg = decoded.get_pixel(5, 5).0;
        assert_eq!(bg[0], bg[1]);
        assert_eq!(bg[1], bg[2]);
        assert!(bg[0] < 130);

        let logo_px = decoded.get_pixel(32, 24).0;
        assert_eq!(logo_px[0], 255);
        assert!(logo_px[1] < 80);
        assert!(logo_px[2] < 40);
        assert_eq!(logo_px[3], 255);
    }

    #[test]
    fn different_dimensions_report_size_mismatch_without_panicking() {
        let left = RgbaImage::from_pixel(40, 30, Rgba([100, 120, 140, 255]));
        let right = RgbaImage::from_pixel(52, 24, Rgba([100, 120, 140, 255]));

        let report = compare_image_pairs(&left, &right, 0).unwrap();

        // Overlap is 40x24; left-only strip is 40x6 (240 px); right-only strip is 12x24 (288 px).
        assert!(!report.equal);
        assert!(report.size_mismatch);
        assert_eq!(report.left_size, [40, 30]);
        assert_eq!(report.right_size, [52, 24]);
        assert_eq!(report.total_pixels, 52 * 30);
        assert_eq!(report.changed_pixels, 40 * 6 + 12 * 24);
        assert_eq!(report.max_channel_diff, 255);
        assert!(!report.regions.is_empty());

        let decoded = image::load_from_memory(&report.heatmap_png).unwrap().to_rgba8();
        assert_eq!(decoded.dimensions(), (52, 30));

        let empty = RgbaImage::new(0, 0);
        assert!(compare_image_pairs(&empty, &right, 0).is_err());
    }
}
