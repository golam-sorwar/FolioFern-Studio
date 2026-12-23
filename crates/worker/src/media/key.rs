//! Replacing the colour behind a person or an object.
use super::{draw, execute, ffmpeg, local_input, Plan, Settings, Source};
use ff_core::{FfError, Result};
use ff_imaging::geometry;
use std::path::Path;

/// The colour to remove, as the engine writes it. "auto" looks at the edges of a picture near the beginning.
pub fn colour(source: &Source, s: &Settings, out: &Path) -> Result<String> {
    if s.key != "auto" {
        let c = geometry::colour(&s.key)?;
        return Ok(format!("0x{:02X}{:02X}{:02X}", c[0], c[1], c[2]));
    }
    let file = out.join("edge.png");
    let at = s.start + (source.duration - s.start).max(0.) * 0.1;
    if !draw::frame_at(source, at, Some(160), false, &file)? {
        return Err(FfError::damaged("a picture could not be read from the video"));
    }
    let p = image::open(&file)
        .map_err(|_| FfError::damaged("a picture could not be read from the video"))?
        .to_rgb8();
    let (w, h) = p.dimensions();
    // The upper half of both sides and the top, where a person rarely stands.
    let edge = p
        .enumerate_pixels()
        .filter(|(x, y, _)| *y < h / 12 || (*y < h / 2 && (*x < w / 12 || *x >= w - w / 12)))
        .map(|(_, _, p)| p.0);
    let mut all: [Vec<u8>; 3] = Default::default();
    for p in edge {
        for (list, v) in all.iter_mut().zip(p) {
            list.push(v);
        }
    }
    let [r, g, b] = all.map(|mut v| {
        v.sort_unstable();
        v.get(v.len() / 2).copied().unwrap_or_default()
    });
    let spread = r.max(g).max(b) - r.min(g).min(b);
    if spread < 40 {
        return Err(FfError::invalid(
            "no strong colour was found behind the subject. Choose the colour yourself",
        ));
    }
    Ok(format!("0x{r:02X}{g:02X}{b:02X}"))
}

/// Which colour shines onto the edges of the subject.
pub fn spill(key: &str) -> &'static str {
    let v = u32::from_str_radix(key.trim_start_matches("0x"), 16).unwrap_or_default();
    if (v & 255) > (v >> 8 & 255) {
        "blue"
    } else {
        "green"
    }
}

/// How much of the picture is solid at some moments, from 0 to 1.
fn solid(source: &Path, at: f64, graph: &str, alpha: bool, out: &Path) -> Result<(f64, bool)> {
    let file = out.join("alpha.png");
    let _ = std::fs::remove_file(&file);
    let mut cmd = ffmpeg()?;
    cmd.arg("-ss").arg(format!("{at:.6}"));
    if alpha {
        cmd.args(["-c:v", "libvpx-vp9"]);
    }
    local_input(&mut cmd, source)?;
    cmd.arg("-filter_complex")
        .arg(format!("[0:V:0]{graph}alphaextract,format=gray[v]"));
    cmd.args([
        "-map",
        "[v]",
        "-frames:v",
        "1",
        "-c:v",
        "png",
        "-f",
        "image2",
        "-update",
        "1",
    ]);
    cmd.arg(&file);
    let failed = || FfError::verify("the transparency could not be read back");
    if !execute(cmd, "verifying", 0., &|_, _, _| {})? {
        return Err(failed());
    }
    let p = image::open(&file).map_err(|_| failed())?.to_luma8();
    let sum: u64 = p.pixels().map(|p| p[0] as u64).sum();
    let mixed = p.pixels().any(|p| p[0] < 40) && p.pixels().any(|p| p[0] > 215);
    Ok((sum as f64 / (255 * p.len().max(1)) as f64, mixed))
}

/// Reads the transparency of a finished file at three moments and compares it with what was cut out.
pub fn verify(plan: &Plan<'_>, made: &Source, out: &Path) -> Result<()> {
    let webm = made.codec() == "vp9";
    for part in [0.1, 0.5, 0.9] {
        let (now, mixed) = solid(&made.path, made.duration * part, "", webm, out)?;
        if !mixed {
            return Err(FfError::invalid(
                "nothing was cut out, or everything was. Change the colour or its strength",
            ));
        }
        // With parts removed or a new speed the same moment is elsewhere, so only the first check applies.
        if plan.settings.retimed() || !plan.alone() {
            continue;
        }
        let at = plan.kept.start() + made.duration * part;
        let graph = plan.picture("").replacen("[0:V:0]", "", 1).replace("[v]", ",");
        let (wanted, _) = solid(&plan.source.path, at, &graph, false, out)?;
        if (now - wanted).abs() > 0.03 {
            return Err(FfError::verify("the transparency changed while it was saved"));
        }
    }
    Ok(())
}
