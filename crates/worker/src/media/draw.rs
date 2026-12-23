//! Pictures laid over a video, and pictures taken out of one.
use super::{execute, ffmpeg, local_input, Progress, Settings, Source};
use ff_core::{protocol::Produced, FfError, OutputFacts, Result};
use ff_imaging::{decode, geometry, overlay};
use image::{
    codecs::png::{CompressionType, FilterType, PngEncoder},
    imageops, DynamicImage, ImageEncoder, RgbaImage,
};
use std::{fs, path::Path};

/// Pictures for the engine only, so writing them fast matters more than their size.
pub fn png(p: &DynamicImage) -> Result<Vec<u8>> {
    let p = p.to_rgba8();
    let mut out = Vec::new();
    PngEncoder::new_with_quality(&mut out, CompressionType::Fast, FilterType::Adaptive)
        .write_image(&p, p.width(), p.height(), image::ExtendedColorType::Rgba8)
        .map_err(|_| FfError::invalid("a picture could not be prepared"))?;
    Ok(out)
}

/// A picture somebody chose, upright and with ordinary colours.
pub fn opened(path: &Path) -> Result<DynamicImage> {
    if path.metadata()?.len() > 256 << 20 {
        return Err(FfError::invalid("choose a smaller picture"));
    }
    let mut p = decode::decode(&fs::read(path)?, None)?;
    geometry::orient(&mut p)?;
    p.frames
        .into_iter()
        .next()
        .map(|f| f.image)
        .ok_or_else(|| FfError::damaged("the picture is empty"))
}

/// A picture that fills the frame, cropped in the middle.
pub fn covering(p: &DynamicImage, w: u32, h: u32) -> DynamicImage {
    p.resize_to_fill(w, h, imageops::FilterType::Lanczos3)
}

pub fn plain(colour: &str, w: u32, h: u32) -> Result<DynamicImage> {
    let c = geometry::colour(if colour.is_empty() { "#000000" } else { colour })?;
    let c = image::Rgba([c[0], c[1], c[2], 255]);
    Ok(DynamicImage::ImageRgba8(RgbaImage::from_pixel(w, h, c)))
}

/// A transparent sheet of the size of the frame with the mark on it.
pub fn mark(s: &Settings, top: Option<&Path>, w: u32, h: u32) -> Result<DynamicImage> {
    decode::check_budget(w, h, 4, 3)?;
    let mut sheet = RgbaImage::new(w, h);
    let opacity = s.opacity.unwrap_or(0.7);
    let made = if let Some(top) = top {
        let size = s.size.unwrap_or(0.18);
        let wide = ((w as f32 * size) as u32).max(1);
        opened(top)?.resize(wide, h, imageops::FilterType::Lanczos3).to_rgba8()
    } else {
        let c = geometry::colour(if s.text_colour.is_empty() {
            "#ffffff"
        } else {
            &s.text_colour
        })?;
        let px = s.size.unwrap_or(0.06) * h as f32;
        let words = s.text.trim().replace('&', "&amp;").replace('<', "&lt;");
        let (wide, high) = (px * (0.6 * s.text.trim().chars().count() as f32 + 3.), px * 4.);
        let mut spots = vec![(w as f32 / 2., h as f32 / 2.)];
        if s.position == "tile" {
            let (across, down) = ((w as f32 / wide) as u32 + 2, (h as f32 / high) as u32 + 2);
            if across * down > 2000 {
                return Err(FfError::invalid("make the repeated text larger"));
            }
            spots = (0..across * down)
                .map(|i| ((i % across) as f32 * wide, (i / across) as f32 * high + px))
                .collect();
        }
        let turn = if s.position == "tile" { -20 } else { 0 };
        let spots: String = spots
            .iter()
            .map(|(x, y)| format!(r#"<text x="{x}" y="{y}" transform="rotate({turn} {x} {y})">{words}</text>"#))
            .collect();
        let svg = format!(
            r#"<svg xmlns="http://www.w3.org/2000/svg" width="{w}" height="{h}"><g text-anchor="middle" font-size="{px}" font-weight="700" font-family="Liberation Sans, Noto Sans, Noto Sans Bengali, Arial, sans-serif" fill="rgb({},{},{})">{spots}</g></svg>"#,
            c[0], c[1], c[2]
        );
        let all = overlay::render_svg(svg.as_bytes(), None, &mut vec![])?.to_rgba8();
        // Only the letters, so they can stand in a corner.
        let ink = all.enumerate_pixels().filter(|(_, _, p)| p[3] > 0);
        let (x0, y0, x1, y1) = ink.fold((w, h, 0, 0), |b, (x, y, _)| {
            (b.0.min(x), b.1.min(y), b.2.max(x), b.3.max(y))
        });
        if x0 > x1 {
            return Err(FfError::invalid("enter some text"));
        }
        imageops::crop_imm(&all, x0, y0, x1 - x0 + 1, y1 - y0 + 1).to_image()
    };
    let gap = (w.min(h) as f32 * 0.04) as i64;
    let (fw, fh) = (w as i64 - made.width() as i64, h as i64 - made.height() as i64);
    let (x, y) = match s.position.as_str() {
        "top-left" => (gap, gap),
        "top-right" => (fw - gap, gap),
        "bottom-left" => (gap, fh - gap),
        "centre" | "tile" => (fw / 2, fh / 2),
        _ => (fw - gap, fh - gap),
    };
    imageops::overlay(&mut sheet, &made, x, y);
    for p in sheet.pixels_mut() {
        p[3] = (p[3] as f32 * opacity) as u8;
    }
    Ok(DynamicImage::ImageRgba8(sheet))
}

/// The picture shown at a time. Reading starts at the key frame before it, however long the file is.
pub fn frame_at(source: &Source, at: f64, width: Option<u32>, quick: bool, to: &Path) -> Result<bool> {
    let mut cmd = ffmpeg()?;
    if quick {
        cmd.args(["-skip_frame", "nokey"]);
    }
    cmd.arg("-ss").arg(format!("{at:.6}"));
    local_input(&mut cmd, &source.path)?;
    let mut filters = vec!["scale=iw*sar:ih,setsar=1".to_string()];
    if let Some(w) = width {
        filters = vec![format!("scale={w}:-2,setsar=1")];
    }
    if source.hdr {
        filters.push(super::STANDARD.into());
    }
    cmd.args(["-map", "0:V:0", "-frames:v", "1", "-vf", &filters.join(",")]);
    cmd.args(["-c:v", "png", "-f", "image2", "-update", "1", "-y"]).arg(to);
    let _ = fs::remove_file(to);
    Ok(execute(cmd, "pictures", 0., &|_, _, _| {})? && to.is_file())
}

/// The moments to take pictures at.
fn moments(source: &Source, s: &Settings) -> Vec<f64> {
    let from = s.start.min(source.duration);
    let to = s.duration.map_or(source.duration, |d| (from + d).min(source.duration));
    // The last picture starts a little before the end.
    let last = (to - 1. / source.fps.max(1.)).max(from);
    if s.by == "times" && !s.times.is_empty() {
        return s
            .times
            .iter()
            .copied()
            .filter(|t| *t <= source.duration)
            .map(|t| t.min(last))
            .collect();
    }
    if let (Some(every), "duration") = (s.every, s.by.as_str()) {
        return (0..500)
            .map(|i| from + i as f64 * every)
            .take_while(|t| *t <= last)
            .collect();
    }
    let n = s.count.unwrap_or(12).min(500);
    (0..n)
        .map(|i| (from + (i as f64 + 0.5) * (to - from) / n as f64).min(last))
        .collect()
}

fn words(t: f64) -> String {
    let t = t as u64;
    if t >= 3600 {
        format!("{}:{:02}:{:02}", t / 3600, t / 60 % 60, t % 60)
    } else {
        format!("{}:{:02}", t / 60, t % 60)
    }
}

pub fn stills(
    source: &Source,
    s: &Settings,
    format: &str,
    out: &Path,
    progress: &Progress<'_>,
) -> Result<Vec<Produced>> {
    if source.width == 0 || !super::readable(source.codec()) {
        return Err(super::unreadable(source));
    }
    let times = moments(source, s);
    if times.is_empty() {
        return Err(FfError::invalid("choose times inside the video"));
    }
    let sheet = s.task == "sheet";
    let columns = s.columns.unwrap_or(4).min(times.len() as u32);
    let cell = (1920 / columns).clamp(120, 640);
    let part = out.join("still.png");
    let mut cells: Vec<(f64, RgbaImage)> = Vec::new();
    let mut made = Vec::new();
    let save = |n: usize, img: DynamicImage, name: String| -> Result<Produced> {
        let file = out.join(format!("{n:06}"));
        let mut bytes = Vec::new();
        if format == "png" {
            bytes = png(&img)?;
        } else {
            image::codecs::jpeg::JpegEncoder::new_with_quality(&mut bytes, 92)
                .encode_image(&img.to_rgb8())
                .map_err(|_| FfError::invalid("the picture could not be written"))?;
        }
        fs::write(&file, &bytes)?;
        Ok(Produced {
            file,
            ext: format.into(),
            part: name,
            page: None,
            facts: OutputFacts {
                width: Some(img.width()),
                height: Some(img.height()),
                bytes: bytes.len() as u64,
                ..Default::default()
            },
        })
    };
    for (i, &t) in times.iter().enumerate() {
        progress("pictures", i as u32, Some(times.len() as u32));
        let mut found = frame_at(source, t, sheet.then_some(cell), false, &part)?;
        // Close to the end there may be no later picture; the one before it is what a player shows.
        for back in [0.1, 0.5, 2.] {
            if !found {
                found = frame_at(source, (t - back).max(0.), sheet.then_some(cell), false, &part)?;
            }
        }
        if !found {
            return Err(FfError::damaged("a picture could not be read from the video"));
        }
        let img = image::open(&part).map_err(|_| FfError::damaged("a picture could not be read from the video"))?;
        if sheet {
            cells.push((t, img.to_rgba8()));
        } else {
            made.push(save(
                i,
                img,
                format!("{:0w$}", i + 1, w = times.len().to_string().len()),
            )?);
        }
    }
    let _ = fs::remove_file(&part);
    if sheet {
        let gap = 10;
        let (cw, ch) = (cell, cells.iter().map(|c| c.1.height()).max().unwrap_or(1));
        let label = 26;
        let rows = (cells.len() as u32).div_ceil(columns);
        let (w, h) = (gap + columns * (cw + gap), gap + rows * (ch + label + gap));
        decode::check_budget(w, h, 4, 2)?;
        let mut page = RgbaImage::from_pixel(w, h, image::Rgba([255, 255, 255, 255]));
        let mut names = String::new();
        for (i, (t, c)) in cells.iter().enumerate() {
            let (col, row) = (i as u32 % columns, i as u32 / columns);
            let (x, y) = (gap + col * (cw + gap), gap + row * (ch + label + gap));
            imageops::overlay(&mut page, c, x as i64, y as i64);
            names += &format!(r#"<text x="{x}" y="{}">{}</text>"#, y + ch + 19, words(*t));
        }
        let svg = format!(
            r##"<svg xmlns="http://www.w3.org/2000/svg" width="{w}" height="{h}"><g font-size="16" fill="#333" font-family="Liberation Sans, Arial, sans-serif">{names}</g></svg>"##
        );
        let names = overlay::render_svg(svg.as_bytes(), None, &mut vec![])?.to_rgba8();
        imageops::overlay(&mut page, &names, 0, 0);
        made.push(save(0, DynamicImage::ImageRgba8(page), String::new())?);
    }
    Ok(made)
}
