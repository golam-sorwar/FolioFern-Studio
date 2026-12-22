//! SVG rasterisation and user text overlays. External references are never followed.
use crate::{decode::check_budget, geometry, Picture};
use ff_core::{FfError, Operation, Result, ShapeKind, Warning};
use image::{DynamicImage, RgbaImage};
use resvg::{tiny_skia, usvg};
use std::sync::{Arc, OnceLock};

fn fonts() -> Arc<usvg::fontdb::Database> {
    static DB: OnceLock<Arc<usvg::fontdb::Database>> = OnceLock::new();
    DB.get_or_init(|| {
        let mut d = usvg::fontdb::Database::new();
        d.load_system_fonts();
        Arc::new(d)
    })
    .clone()
}
fn parse(src: &str) -> std::result::Result<usvg::Tree, usvg::Error> {
    let o = usvg::Options {
        resources_dir: None,
        font_family: "sans-serif".into(),
        ..Default::default()
    };
    let font = usvg::FontdbResolver::new(fonts);
    let mut r = usvg::Resolvers {
        font: &font,
        ..Default::default()
    };
    // Block file and network references; embedded data URLs still work.
    r.image_href.resolve_string = Box::new(|_, _, _| None);
    usvg::Tree::from_str(src, &o, &r)
}
fn raster(tree: &usvg::Tree, w: u32, h: u32) -> Result<RgbaImage> {
    check_budget(w, h, 4, 3)?;
    let mut pm = tiny_skia::Pixmap::new(w, h).ok_or_else(|| FfError::invalid("the drawing has no size"))?;
    let s = tree.size();
    resvg::render(
        tree,
        tiny_skia::Transform::from_scale(w as f32 / s.width(), h as f32 / s.height()),
        &mut pm.as_mut(),
    );
    let px = pm
        .pixels()
        .iter()
        .flat_map(|p| {
            let c = p.demultiply();
            [c.red(), c.green(), c.blue(), c.alpha()]
        })
        .collect();
    RgbaImage::from_raw(w, h, px).ok_or_else(|| FfError::invalid("the drawing has no size"))
}

pub fn render_svg(b: &[u8], at_least: Option<u32>, warn: &mut Vec<Warning>) -> Result<DynamicImage> {
    let src = std::str::from_utf8(b).map_err(|_| FfError::damaged("SVG is not UTF-8"))?;
    if src.contains("<script") {
        warn.push(Warning::new("scripts-ignored", "scripts in the drawing were not run"));
    }
    if src.contains("href=\"http") || src.contains("href=\"file:") {
        warn.push(Warning::new("external-blocked", "linked files were not loaded"));
    }
    let tree = parse(src).map_err(|e| FfError::damaged(e.to_string()))?;
    let s = tree.size();
    let k = at_least.map_or(1.0, |n| (n as f32 / s.width().min(s.height())).max(1.0));
    Ok(DynamicImage::ImageRgba8(raster(
        &tree,
        (s.width() * k).round().max(1.0) as u32,
        (s.height() * k).round().max(1.0) as u32,
    )?))
}

fn escape(s: &str) -> String {
    s.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
}

/// Draws user text; x, y and size are fractions of the image so batches scale consistently.
pub fn text(pic: &mut Picture, op: &Operation) -> Result<()> {
    let Operation::TextOverlay {
        text,
        x,
        y,
        size,
        colour,
        opacity,
        angle,
        tile,
        bold,
    } = op
    else {
        unreachable!()
    };
    let c = geometry::colour(colour)?;
    if text.trim().is_empty() {
        return Err(FfError::invalid("enter some text"));
    }
    let (w, h) = pic.size();
    let px = size * h as f32;
    if !(1.0..=20_000.0).contains(&px) {
        return Err(FfError::invalid("the text size is out of range"));
    }
    let lines: Vec<&str> = text.lines().collect();
    let block = |cx: f32, cy: f32| {
        let top = cy - (lines.len() as f32 - 1.0) * px * 0.6 + px * 0.35;
        let spans: String = lines
            .iter()
            .enumerate()
            .map(|(i, l)| {
                format!(
                    r#"<tspan x="{cx}" y="{}">{}</tspan>"#,
                    top + i as f32 * px * 1.2,
                    escape(l)
                )
            })
            .collect();
        format!(
            r#"<text transform="rotate({angle} {cx} {cy})" text-anchor="middle" font-size="{px}" font-family="Liberation Sans, Noto Sans Bengali, Arial, sans-serif" font-weight="{}" fill="rgb({},{},{})" fill-opacity="{}">{spans}</text>"#,
            if *bold { 700 } else { 400 },
            c[0],
            c[1],
            c[2],
            opacity.clamp(0.0, 1.0)
        )
    };
    let body = if *tile {
        let step_x = (text.lines().map(|l| l.chars().count()).max().unwrap_or(1) as f32 * px * 0.7 + px * 2.0).max(8.0);
        let step_y = (px * (lines.len() as f32 * 1.2 + 2.5)).max(8.0);
        let mut s = String::new();
        for r in 0..=(h as f32 / step_y) as u32 {
            for q in 0..=(w as f32 / step_x) as u32 + 1 {
                s += &block(
                    q as f32 * step_x + if r % 2 == 1 { step_x / 2.0 } else { 0.0 },
                    (r as f32 + 0.5) * step_y,
                );
                if s.len() > 4 << 20 {
                    return Err(FfError::invalid("the tiled text is too small"));
                }
            }
        }
        s
    } else {
        block(x * w as f32, y * h as f32)
    };
    let layer = drawn(&body, w, h)?;
    if layer.pixels().all(|p| p[3] == 0) && *opacity > 0.02 {
        return Err(FfError::UnsupportedFont {
            font: "system".into(),
            detail: "no installed font can draw this text".into(),
        });
    }
    lay(pic, layer)
}

pub(crate) fn drawn(body: &str, w: u32, h: u32) -> Result<RgbaImage> {
    let svg = format!(r#"<svg xmlns="http://www.w3.org/2000/svg" width="{w}" height="{h}">{body}</svg>"#);
    raster(&parse(&svg).map_err(|e| FfError::invalid(e.to_string()))?, w, h)
}

/// Draws a shape between points given as fractions; the line width is a fraction of the shorter side.
pub fn shape(pic: &mut Picture, op: &Operation) -> Result<()> {
    let Operation::ShapeOverlay {
        kind,
        points,
        colour,
        width,
        fill,
        opacity,
    } = op
    else {
        unreachable!()
    };
    let (w, h) = pic.size();
    if points.len() < 2 || points.len() > 20_000 || points.iter().any(|p| !p.x.is_finite() || !p.y.is_finite()) {
        return Err(FfError::invalid("a shape needs at least two points"));
    }
    if !(0.0..=0.5).contains(width) {
        return Err(FfError::invalid("the line width is out of range"));
    }
    let hex = |c: &str| geometry::colour(c).map(|c| format!("rgb({},{},{})", c[0], c[1], c[2]));
    let line = (width * w.min(h) as f32).max(1.0);
    let p: Vec<(f32, f32)> = points.iter().map(|p| (p.x * w as f32, p.y * h as f32)).collect();
    let ((x0, y0), (x1, y1)) = (p[0], p[p.len() - 1]);
    let (l, t, bw, bh) = (x0.min(x1), y0.min(y1), (x1 - x0).abs(), (y1 - y0).abs());
    let body = match kind {
        ShapeKind::Rectangle => format!(r#"<rect x="{l}" y="{t}" width="{bw}" height="{bh}"/>"#),
        ShapeKind::Ellipse => format!(
            r#"<ellipse cx="{}" cy="{}" rx="{}" ry="{}"/>"#,
            l + bw / 2.0,
            t + bh / 2.0,
            bw / 2.0,
            bh / 2.0
        ),
        _ => {
            let mut d: String = p
                .iter()
                .enumerate()
                .map(|(i, p)| format!("{}{} {}", if i == 0 { "M" } else { "L" }, p.0, p.1))
                .collect();
            if *kind == ShapeKind::Arrow {
                let (ax, ay) = p[p.len() - 2];
                let a = (y1 - ay).atan2(x1 - ax);
                let n = line * 4.5;
                for s in [-0.5f32, 0.5] {
                    d += &format!("M{x1} {y1}L{} {}", x1 - n * (a + s).cos(), y1 - n * (a + s).sin());
                }
            }
            format!(r#"<path d="{d}"/>"#)
        }
    };
    let filled = match (fill, kind) {
        (Some(c), ShapeKind::Rectangle | ShapeKind::Ellipse) => hex(c)?,
        _ => "none".into(),
    };
    let body = format!(
        r#"<g opacity="{}" fill="{filled}" stroke="{}" stroke-width="{line}" stroke-linecap="round" stroke-linejoin="round">{body}</g>"#,
        opacity.clamp(0.0, 1.0),
        hex(colour)?
    );
    let layer = drawn(&body, w, h)?;
    lay(pic, layer)
}

/// Lays another picture over this one, or fills the area behind it. Every measure is a fraction of this picture.
pub fn picture(pic: &mut Picture, top: &DynamicImage, op: &Operation) -> Result<()> {
    let Operation::PictureOverlay {
        x,
        y,
        width,
        opacity,
        angle,
        tile,
        behind,
        ..
    } = op
    else {
        return Err(FfError::invalid("not a picture overlay"));
    };
    let (w, h) = pic.size();
    if *behind {
        // The backdrop covers everything, trimmed evenly.
        let cover = Operation::Resize {
            width: Some(w),
            height: Some(h),
            percent: None,
            longest: None,
            shortest: None,
            mode: ff_core::ResizeMode::Cover,
            anchor: ff_core::Anchor::Centre,
            focus: None,
            never_upscale: false,
            auto_swap: false,
            background: None,
            filter: ff_core::Filter::Lanczos,
        };
        let p = geometry::plan(top.width(), top.height(), &cover)?;
        let back = geometry::scale(top, p.src, w, h, ff_core::Filter::Lanczos)?;
        return pic.map(|i| {
            let mut o = matched(&back, i);
            geometry::over(&mut o, i, 0, 0);
            Ok(o)
        });
    }
    let fine = [x, y, angle].iter().all(|v| v.is_finite() && v.abs() <= 360.0);
    if !fine || !(0.005..=4.0).contains(width) || !(0.0..=1.0).contains(opacity) {
        return Err(FfError::invalid("the picture is placed outside its range"));
    }
    let lw = ((width * w as f32).round() as u32).max(1);
    let lh = ((lw as f64 * top.height() as f64 / top.width() as f64).round() as u32).max(1);
    let mut mark = Picture {
        frames: vec![crate::Frame {
            image: geometry::scale(top, (0, 0, top.width(), top.height()), lw, lh, ff_core::Filter::Lanczos)?,
            delay_ms: 0,
        }],
        ..crate::empty("png")
    };
    geometry::rotate(&mut mark, *angle, None)?;
    let mut mark = mark.frames.swap_remove(0).image.into_rgba8();
    mark.pixels_mut()
        .for_each(|p| p[3] = (p[3] as f32 * opacity).round() as u8);
    let (mw, mh) = mark.dimensions();
    let mut places = vec![];
    if *tile {
        let (sx, sy) = ((mw as f32 * 1.6).max(4.0), (mh as f32 * 1.6).max(4.0));
        let (columns, rows) = ((w as f32 / sx) as usize + 2, (h as f32 / sy) as usize + 1);
        if columns * rows > 40_000 {
            return Err(FfError::invalid("the repeated picture is too small"));
        }
        for r in 0..rows {
            for c in 0..columns {
                let shift = if r % 2 == 1 { 0.5 } else { 0.0 };
                places.push((
                    ((c as f32 - shift) * sx + (sx - mw as f32) / 2.0).round() as i64,
                    (r as f32 * sy + (sy - mh as f32) / 2.0).round() as i64,
                ));
            }
        }
    } else {
        places.push((
            (x * w as f32 - mw as f32 / 2.0).round() as i64,
            (y * h as f32 - mh as f32 / 2.0).round() as i64,
        ));
    }
    let mark = DynamicImage::ImageRgba8(mark);
    pic.map(|i| {
        let mut o = i.clone();
        let m = matched(&mark, &o);
        for (x, y) in &places {
            geometry::over(&mut o, &m, *x, *y);
        }
        Ok(o)
    })
}

/// A copy with as many bits as `like`, which blending needs.
fn matched(i: &DynamicImage, like: &DynamicImage) -> DynamicImage {
    if matches!(like, DynamicImage::ImageRgba16(_)) {
        DynamicImage::ImageRgba16(i.to_rgba16())
    } else {
        DynamicImage::ImageRgba8(i.to_rgba8())
    }
}

fn lay(pic: &mut Picture, layer: RgbaImage) -> Result<()> {
    let layer = DynamicImage::ImageRgba8(layer);
    pic.map(|i| {
        let mut o = i.clone();
        geometry::over(&mut o, &matched(&layer, i), 0, 0);
        Ok(o)
    })
}
