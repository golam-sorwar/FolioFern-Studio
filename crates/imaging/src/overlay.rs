//! SVG rasterisation and user text overlays. External references are never followed.
use crate::{decode::check_budget, geometry, Picture};
use ff_core::{FfError, Operation, Result, Warning};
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
    let svg = format!(r#"<svg xmlns="http://www.w3.org/2000/svg" width="{w}" height="{h}">{body}</svg>"#);
    let tree = parse(&svg).map_err(|e| FfError::invalid(e.to_string()))?;
    let layer = raster(&tree, w, h)?;
    if layer.pixels().all(|p| p[3] == 0) && *opacity > 0.02 {
        return Err(FfError::UnsupportedFont {
            font: "system".into(),
            detail: "no installed font can draw this text".into(),
        });
    }
    let layer = DynamicImage::ImageRgba8(layer);
    pic.map(|i| {
        let mut o = i.clone();
        let l = if matches!(o, DynamicImage::ImageRgba16(_)) {
            DynamicImage::ImageRgba16(layer.to_rgba16())
        } else {
            layer.clone()
        };
        geometry::over(&mut o, &l, 0, 0);
        Ok(o)
    })
}
