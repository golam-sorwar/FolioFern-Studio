//! What can be saved of a damaged file, and light copies for players that can't show the original.
use super::{
    draw, engine, execute, local_input, make, map_copies, produced, readable,
    settings::{container, Settings},
    streams::{choices, Deal, Kind},
    verify, Order, Progress, Source,
};
use ff_core::{
    protocol::{Input, Produced},
    FfError, OutputFacts, Result, Warning,
};
use std::{fs, path::Path, process::Command};

/// The engine without its usual rule to stop at the first error, and with holes in the times filled.
pub fn patient() -> Result<Command> {
    let mut cmd = engine("ffmpeg")?;
    cmd.args([
        "-nostdin",
        "-nostats",
        "-progress",
        "pipe:1",
        "-threads",
        "2",
        "-filter_threads",
        "2",
    ]);
    Ok(cmd)
}
pub const PATIENCE: [&str; 4] = ["-err_detect", "ignore_err", "-fflags", "+genpts+discardcorrupt"];

pub fn repair(input: &Input, format: &str, out: &Path, progress: &Progress<'_>) -> Result<Produced> {
    let target = container(format)?;
    let source = Source::read(&input.path)
        .map_err(|_| FfError::damaged("the part of the file that describes its tracks is missing"))?;
    let film = !target.video.is_empty();
    if film && source.width == 0 {
        return Err(FfError::invalid("choose a sound format; this file has no picture"));
    }
    let copy = Settings {
        codec: "copy".into(),
        ..Default::default()
    };
    let list = choices(&source, &copy, &target);
    let count = |k: Kind| {
        list.iter()
            .filter(|c| c.track.kind == k && c.deal != Deal::Lose)
            .count()
    };
    let file = out.join("000000");
    let notes = |how: &str, made: &Source| {
        vec![Warning::new(
            how,
            if source.duration - made.duration > 1. {
                format!("{:.0} of {:.0} seconds", made.duration, source.duration)
            } else {
                format!("all {:.0} seconds", made.duration)
            },
        )]
    };
    // Whatever is whole is copied, which loses nothing.
    if !film || list.iter().any(|c| c.track.kind == Kind::Video && c.deal == Deal::Copy) {
        let mut cmd = patient()?;
        cmd.args(PATIENCE);
        local_input(&mut cmd, &source.path)?;
        map_copies(&mut cmd, &target, &list);
        super::finish(&mut cmd, &target, &file);
        if execute(cmd, "repairing", source.duration, progress)? {
            let found = verify(
                &file,
                &target,
                (count(Kind::Audio), count(Kind::Text)),
                (0., 0.),
                progress,
            );
            if let Ok(made) = found.and_then(|m| solid(&file, m)) {
                return produced(&file, &target, String::new(), notes("media-repaired", &made), &made);
            }
        }
        let _ = fs::remove_file(&file);
    }
    if film && !readable(source.codec()) {
        return Err(super::unreadable(&source));
    }
    let settings = Settings {
        captions: "drop".into(),
        quality: Some(18),
        audio_kbps: Some(192),
        ..Default::default()
    };
    let made = make(
        Order {
            source: &source,
            join: None,
            extra: None,
            settings,
            fixed_height: true,
            fixed_sound: true,
            forgiving: true,
            target: &target,
            out,
            number: 0,
            part: String::new(),
        },
        progress,
    )?;
    let facts = Source::read(&made.file)?;
    produced(&file, &target, String::new(), notes("media-rebuilt", &facts), &facts)
}

/// A copy can pass the player and still have a hole in its pictures, so their number is compared with the length.
fn solid(file: &Path, made: Source) -> Result<Source> {
    if made.width == 0 || made.fps <= 0. || made.duration <= 0. {
        return Ok(made);
    }
    let mut cmd = engine("ffprobe")?;
    cmd.args([
        "-count_packets",
        "-select_streams",
        "V:0",
        "-show_entries",
        "stream=nb_read_packets,duration",
        "-of",
        "csv=p=0",
    ]);
    local_input(&mut cmd, file)?;
    let said = String::from_utf8_lossy(&cmd.output()?.stdout).into_owned();
    let packets = said
        .trim()
        .split(',')
        .filter_map(|v| v.parse::<f64>().ok())
        .next_back()
        .unwrap_or_default();
    if packets < made.duration * made.fps * 0.9 {
        return Err(FfError::verify("pictures are missing"));
    }
    Ok(made)
}

/// Longest stretch of a light copy. The page asks for the next one when it is needed.
pub const LONGEST: f64 = 300.;

/// A small copy in a format every web view plays. It is only shown, never saved.
pub fn proxy(source: &Source, s: &Settings, out: &Path, progress: &Progress<'_>) -> Result<Produced> {
    let film = source.width > 0;
    if film && !readable(source.codec()) {
        return Err(super::unreadable(source));
    }
    let length = s
        .duration
        .unwrap_or(LONGEST)
        .min(LONGEST)
        .min((source.duration - s.start).max(0.1));
    let file = out.join("000000");
    let mut cmd = patient()?;
    if s.start > 0. {
        cmd.arg("-ss").arg(s.start.to_string());
    }
    cmd.arg("-t").arg(length.to_string());
    local_input(&mut cmd, &source.path)?;
    if film {
        let colours = if source.hdr {
            format!("{},", super::STANDARD)
        } else {
            String::new()
        };
        cmd.args(["-map", "0:V:0", "-vf"]).arg(format!(
            "scale=-2:trunc(min(ih\\,480)/2)*2:flags=fast_bilinear,{colours}fps={}",
            if source.fps > 0. { source.fps.min(30.) } else { 30. }
        ));
        cmd.args([
            "-c:v",
            "libvpx",
            "-pix_fmt",
            "yuv420p",
            "-deadline",
            "realtime",
            "-cpu-used",
            "8",
        ]);
        cmd.args(["-b:v", "1200k", "-g", "60", "-threads:v", "2"]);
    }
    cmd.args([
        "-map", "0:a:0?", "-c:a", "libopus", "-b:a", "96k", "-ac", "2", "-sn", "-dn",
    ]);
    cmd.args(["-map_metadata", "-1", "-map_chapters", "-1", "-n", "-f", "webm"])
        .arg(&file);
    if !execute(cmd, "preview", length, progress)? {
        return Err(FfError::damaged("a preview could not be made"));
    }
    let made = Source::read(&file)?;
    Ok(Produced {
        ext: "webm".into(),
        part: String::new(),
        page: None,
        facts: OutputFacts {
            width: film.then_some(made.width as u32),
            height: film.then_some(made.height as u32),
            bytes: file.metadata()?.len(),
            ..Default::default()
        },
        file,
    })
}

/// Small pictures along the timeline, as data the page can show directly.
pub fn film(source: &Source, count: u32, from: f64, to: f64) -> Result<Vec<String>> {
    let dir = Scratch::new()?;
    let count = count.clamp(1, 24);
    let mut out = Vec::new();
    for i in 0..count {
        let at = from + (to - from) * (i as f64 + 0.5) / count as f64;
        let file = dir.0.join("film.png");
        // Key frames alone are quick; short clips may have only one, so the exact picture is taken there.
        let quick = (to - from) / count as f64 > 6.;
        let ready = draw::frame_at(source, at, Some(160), quick, &file)?
            || draw::frame_at(source, (at - 1.).max(0.), Some(160), false, &file)?;
        let mut jpeg = Vec::new();
        if ready {
            let p = image::open(&file).map_err(|_| FfError::damaged("a picture could not be read"))?;
            image::codecs::jpeg::JpegEncoder::new_with_quality(&mut jpeg, 70)
                .encode_image(&p.to_rgb8())
                .map_err(|_| FfError::invalid("a picture could not be prepared"))?;
        }
        out.push(if ready {
            format!("data:image/jpeg;base64,{}", ff_convert::text::base64(&jpeg))
        } else {
            String::new()
        });
    }
    Ok(out)
}

/// A folder that disappears with the pictures in it.
struct Scratch(std::path::PathBuf);
impl Scratch {
    fn new() -> Result<Self> {
        use std::sync::atomic::{AtomicU32, Ordering};
        static NEXT: AtomicU32 = AtomicU32::new(0);
        let name = format!("film-{}-{}", std::process::id(), NEXT.fetch_add(1, Ordering::Relaxed));
        let dir = std::env::temp_dir().join(name);
        fs::create_dir(&dir)?;
        Ok(Self(dir))
    }
}
impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}
