//! Streaming local media operations. The broker owns the output directory and the
//! worker's process group, so cancellation also stops cooperating CLI engines.
use ff_core::{
    protocol::{Produced, Work},
    FfError, OutputFacts, Result, Warning,
};
use serde::Deserialize;
use serde_json::{json, Value};
use std::{
    fs,
    io::{BufRead, BufReader},
    path::{Path, PathBuf},
    process::{Command, Stdio},
};

type Progress<'a> = dyn Fn(&str, u32, Option<u32>) + Sync + 'a;

/// The two programs, always from the same build. Installers put them beside the application, see
/// scripts/ffmpeg.mjs. A copy the computer already has only stands in when they are missing, and
/// nothing is ever looked up through the search path or in the folder of the opened file.
fn programs() -> Option<[PathBuf; 2]> {
    let end = std::env::consts::EXE_SUFFIX;
    let pair = |dir: &Path, start: &str| {
        let found = ["ffmpeg", "ffprobe"].map(|n| dir.join(format!("{start}{n}{end}")));
        found.iter().all(|f| f.is_file()).then_some(found)
    };
    let own = std::env::current_exe().ok()?;
    let mut bundled = vec![own.parent()?.to_path_buf()];
    // Development checkouts only; release builds look beside the executable.
    if cfg!(debug_assertions) {
        bundled.push(Path::new(env!("CARGO_MANIFEST_DIR")).join("../../vendor/ffmpeg"));
    }
    let system = [
        "/usr/bin",
        "/opt/homebrew/bin",
        "/usr/local/bin",
        r"C:\Program Files\FFmpeg\bin",
    ];
    bundled
        .iter()
        .find_map(|d| pair(d, "folio-"))
        .or_else(|| system.iter().find_map(|d| pair(Path::new(d), "")))
}

pub fn available() -> bool {
    programs().is_some()
}

fn engine(name: &str) -> Result<Command> {
    let [ffmpeg, ffprobe] = programs().ok_or(FfError::PackMissing { pack: "media".into() })?;
    let mut c = Command::new(if name == "ffprobe" { ffprobe } else { ffmpeg });
    c.env_clear()
        .env("LANG", "C.UTF-8")
        .stdin(Stdio::null())
        .stderr(Stdio::null())
        .args(["-hide_banner", "-v", "error"]);
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        c.env("SystemRoot", std::env::var_os("SystemRoot").unwrap_or_default())
            .creation_flags(0x0800_0000);
    }
    Ok(c)
}

pub fn encoders() -> Vec<String> {
    let Ok(data) = engine("ffmpeg").and_then(|mut c| Ok(c.arg("-encoders").output()?)) else {
        return vec![];
    };
    String::from_utf8_lossy(&data.stdout)
        .lines()
        .filter_map(|line| {
            let mut words = line.split_whitespace();
            let kind = words.next()?;
            let name = words.next()?;
            (kind.starts_with(['V', 'A']) && name != "=").then(|| name.to_owned())
        })
        .collect()
}

/// Whether the engine can decode a codec. One it can't is still copied from file to file.
fn readable(codec: &str) -> bool {
    let Ok(data) = engine("ffmpeg").and_then(|mut c| Ok(c.arg("-codecs").output()?)) else {
        return false;
    };
    String::from_utf8_lossy(&data.stdout).lines().any(|line| {
        let mut words = line.split_whitespace();
        words.next().is_some_and(|kind| kind.starts_with('D')) && words.next() == Some(codec)
    })
}

// Exclude playlist and script demuxers as well as network protocols. Even a
// disguised playlist must not open other files or trigger a network request.
fn local_input(cmd: &mut Command, path: &Path) -> Result<()> {
    if !path.is_file() {
        return Err(FfError::invalid("select a regular media file"));
    }
    cmd.args(["-protocol_whitelist", "file", "-format_whitelist",
        "mov,mp4,m4a,3gp,3g2,mj2,matroska,webm,avi,mpeg,mpegts,mpegvideo,m4v,flv,gif,mp3,wav,flac,aac,ogg,aiff,asf,ac3,opus",
        "-i"]).arg(std::path::absolute(path)?);
    Ok(())
}

pub fn probe(path: &Path) -> Result<Value> {
    let mut cmd = engine("ffprobe")?;
    cmd.args(["-of", "json", "-show_entries",
        "stream=codec_type,codec_name,width,height,avg_frame_rate,color_transfer,duration:stream_disposition=attached_pic:stream_side_data=rotation:format=duration"]);
    local_input(&mut cmd, path)?;
    let output = cmd.output()?;
    let damage = || FfError::damaged("FFprobe could not inspect the local media");
    if !output.status.success() {
        return Err(damage());
    }
    let report: Value = serde_json::from_slice(&output.stdout).map_err(|_| damage())?;
    let streams = report["streams"].as_array().ok_or_else(damage)?;
    let video = streams
        .iter()
        .find(|s| s["codec_type"] == "video" && s["disposition"]["attached_pic"] != 1);
    let primary = video
        .or_else(|| streams.iter().find(|s| s["codec_type"] == "audio"))
        .ok_or_else(damage)?;
    let count = |kind: &str| streams.iter().filter(|s| s["codec_type"] == kind).count();
    let seconds = |v: &Value| v.as_str()?.parse::<f64>().ok().filter(|s| s.is_finite() && *s > 0.);
    let duration = seconds(&report["format"]["duration"])
        .or_else(|| seconds(&primary["duration"]))
        .unwrap_or_default();
    let mut width = primary["width"].as_u64().unwrap_or_default();
    let mut height = primary["height"].as_u64().unwrap_or_default();
    let rotation = primary["side_data_list"]
        .as_array()
        .and_then(|v| v.iter().find_map(|s| s["rotation"].as_i64()))
        .unwrap_or_default();
    if rotation % 180 != 0 {
        std::mem::swap(&mut width, &mut height);
    }
    let fps = primary["avg_frame_rate"]
        .as_str()
        .and_then(|rate| {
            let (num, den) = rate.split_once('/')?;
            Some(num.parse::<f64>().ok()? / den.parse::<f64>().ok()?)
        })
        .filter(|v| v.is_finite())
        .unwrap_or_default();
    Ok(json!({
        "duration":duration,"width":width,"height":height,"codec":primary["codec_name"],
        "audioTracks":count("audio"),"subtitleTracks":count("subtitle"),
        "bytes":path.metadata()?.len(),"fps":fps,
        "hdr":matches!(primary["color_transfer"].as_str(),Some("smpte2084"|"arib-std-b67"))
    }))
}

#[derive(Default, Deserialize)]
#[serde(default, rename_all = "camelCase", deny_unknown_fields)]
struct Settings {
    codec: String,
    preset: String,
    max_bytes: Option<u64>,
    bitrate_kbps: Option<u32>,
    audio_kbps: Option<u32>,
    quality: Option<u8>,
    height: Option<u32>,
    fps: Option<f64>,
    hardware: bool,
    mute: bool,
    start: f64,
    duration: Option<f64>,
    strip_metadata: bool,
    rotation: String,
    flip_horizontal: bool,
    flip_vertical: bool,
    crop: String,
    speed: Option<f64>,
    title: String,
    artist: String,
    album: String,
    normalize: bool,
    denoise: bool,
    sample_rate: Option<u32>,
    channels: Option<u8>,
}

fn parse(settings: &Value) -> Result<Settings> {
    let mut s: Settings = serde_json::from_value(if settings.is_null() {
        json!({})
    } else {
        settings.clone()
    })
    .map_err(|_| FfError::invalid("check media settings and numeric values"))?;
    if !matches!(s.rotation.as_str(), "" | "none" | "right" | "left" | "half")
        || !matches!(s.crop.as_str(), "" | "none" | "portrait" | "square" | "landscape")
        || s.speed.is_some_and(|x| !(0.25..=4.).contains(&x))
        || [&s.title, &s.artist, &s.album].iter().any(|tag| tag.contains('\0'))
    {
        return Err(FfError::invalid("check rotation, crop, speed and metadata"));
    }
    if s.speed == Some(1.) {
        s.speed = None;
    }
    if !matches!(
        s.codec.as_str(),
        "" | "auto" | "copy" | "h264" | "hevc" | "av1" | "vp8" | "vp9"
    ) || s.start < 0.
        || s.duration.is_some_and(|v| v <= 0.)
        || s.height.is_some_and(|v| v < 2)
        || s.fps.is_some_and(|v| v <= 0.)
        || s.quality.is_some_and(|v| v > 51)
        || s.sample_rate == Some(0)
        || s.channels == Some(0)
        || s.audio_kbps == Some(0)
        || s.bitrate_kbps == Some(0)
        || s.max_bytes == Some(0)
        || [s.max_bytes.is_some(), s.bitrate_kbps.is_some(), s.quality.is_some()]
            .into_iter()
            .filter(|enabled| *enabled)
            .count()
            > 1
    {
        return Err(FfError::invalid("check codec, bitrate, quality, target and trim range"));
    }
    if s.preset == "original" || s.codec == "copy" {
        if s.start > 0.
            || s.speed.is_some()
            || s.flip_horizontal
            || s.flip_vertical
            || !matches!(s.rotation.as_str(), "" | "none")
            || !matches!(s.crop.as_str(), "" | "none")
            || s.duration.is_some()
            || s.fps.is_some()
            || s.height.is_some()
            || s.quality.is_some()
            || s.max_bytes.is_some()
            || s.bitrate_kbps.is_some()
            || s.normalize
            || s.denoise
            || s.sample_rate.is_some()
            || s.channels.is_some()
            || s.audio_kbps.is_some()
            || !matches!(s.codec.as_str(), "" | "auto" | "copy")
        {
            return Err(FfError::invalid(
                "choose an encoding preset to trim, resize or compress",
            ));
        }
        s.codec = "copy".into();
        return Ok(s);
    }
    let (crf, height, audio) = match s.preset.as_str() {
        "high" => (18, None, 192),
        "" | "balanced" | "custom" => (23, None, 128),
        "small" => (28, Some(720), 96),
        "maximum" => (34, Some(480), 64),
        "email" => (32, Some(480), 64),
        "messaging" => (30, Some(720), 80),
        "web" => (24, Some(1080), 128),
        _ => return Err(FfError::invalid("unknown media preset")),
    };
    s.quality.get_or_insert(crf);
    s.height = s.height.or(height);
    s.audio_kbps.get_or_insert(audio);
    Ok(s)
}

struct Container {
    mux: &'static str,
    video: &'static str,
    audio: &'static str,
}
fn container(ext: &str) -> Result<Container> {
    let (mux, video, audio) = match ext {
        "mp4" | "m4v" => ("mp4", "h264", "aac"),
        "mov" => ("mov", "h264", "aac"),
        "mkv" => ("matroska", "h264", "aac"),
        "avi" => ("avi", "mpeg4", "libmp3lame"),
        "webm" => ("webm", "vp9", "libopus"),
        "mpeg" => ("mpeg", "mpeg2video", "mp2"),
        "ts" => ("mpegts", "h264", "aac"),
        "flv" => ("flv", "h264", "aac"),
        "gif" => ("gif", "gif", ""),
        "mp3" => ("mp3", "", "libmp3lame"),
        "wav" => ("wav", "", "pcm_s16le"),
        "flac" => ("flac", "", "flac"),
        "aac" => ("adts", "", "aac"),
        "m4a" => ("ipod", "", "aac"),
        "ogg" => ("ogg", "", "libvorbis"),
        "opus" => ("opus", "", "libopus"),
        _ => return Err(FfError::unsupported("media output format")),
    };
    Ok(Container { mux, video, audio })
}

fn video_budget(bytes: u64, seconds: f64, tracks: u64, audio: u32) -> Result<u32> {
    if seconds <= 0. {
        return Err(FfError::invalid("a size target requires a known duration"));
    }
    let kbps = (bytes as f64 * 8. * 0.96 / seconds / 1000.) as u32;
    let rate = kbps.saturating_sub(audio.saturating_mul(tracks as u32));
    if rate == 0 {
        return Err(FfError::invalid(
            "reduce the audio bitrate, trim the clip or raise the target",
        ));
    }
    Ok(rate)
}

#[derive(Clone, Copy, Debug, PartialEq)]
struct Encoder {
    name: &'static str,
    /// Ask Windows for the encoder of the graphics card instead of its own.
    card: bool,
}

/// The encoders for a codec, in the order they are tried. A listed encoder can still lack a driver
/// or a system component, so only the actual encode shows whether it works. The encoders of macOS
/// and Windows come first; the list never moves on to another codec.
fn candidates(codec: &str, card: bool, names: &[String]) -> Result<Vec<Encoder>> {
    let on = |name, card| Encoder { name, card };
    let all = match codec {
        "copy" | "" => return Ok(vec![on(if codec == "copy" { "copy" } else { "" }, false)]),
        "h264" => {
            let mut v = vec![
                on("h264_videotoolbox", false),
                on("h264_mf", false),
                on("libx264", false),
                on("libopenh264", false),
            ];
            if card {
                v.insert(0, on("h264_mf", true));
            }
            v
        }
        // Windows has no HEVC encoder of its own; the graphics card or an extension brings one.
        "hevc" => vec![
            on("hevc_videotoolbox", false),
            on("hevc_mf", true),
            on("hevc_mf", false),
            on("libx265", false),
        ],
        "av1" => vec![on("libsvtav1", false), on("libaom-av1", false)],
        "vp8" => vec![on("libvpx", false)],
        "vp9" => vec![on("libvpx-vp9", false)],
        "gif" => vec![on("gif", false)],
        "mpeg4" => vec![on("mpeg4", false)],
        "mpeg2video" => vec![on("mpeg2video", false)],
        _ => return Err(FfError::unsupported("selected video codec")),
    };
    Ok(all.into_iter().filter(|e| names.iter().any(|n| n == e.name)).collect())
}

/// What to try for these settings. Only when the person left the codec open may a video that would
/// be H.264 become AV1, which needs nobody's permission; `stand_in` says from which entry on.
struct Attempts {
    list: Vec<Encoder>,
    stand_in: usize,
}

fn attempts(s: &Settings, target: &Container, names: &[String]) -> Result<Attempts> {
    let open = matches!(s.codec.as_str(), "" | "auto");
    let codec = if open || target.video.is_empty() {
        target.video
    } else {
        &s.codec
    };
    let codec = if s.codec == "copy" { "copy" } else { codec };
    let mut list = candidates(codec, s.hardware, names)?;
    let stand_in = list.len();
    if open && codec == "h264" && matches!(target.mux, "mp4" | "matroska") {
        list.extend(candidates("av1", false, names)?);
    }
    if list.is_empty() {
        let others: Vec<_> = ["h264", "hevc", "av1", "vp9"]
            .into_iter()
            .filter(|c| candidates(c, false, names).is_ok_and(|l| !l.is_empty()))
            .map(title)
            .collect();
        return Err(FfError::invalid(format!(
            "this computer can’t write {} video. It can write {}",
            title(codec),
            others.join(", ")
        )));
    }
    Ok(Attempts { list, stand_in })
}

/// How a codec is called on the screen.
fn title(codec: &str) -> String {
    match codec {
        "h264" => "H.264".into(),
        c => c.to_uppercase(),
    }
}

/// The quality scale people know is the one of H.264, from 0 to 51. AV1 and VP9 count to 63.
fn to_63(quality: u8) -> u8 {
    (quality as u32 * 5 / 4 + 4).min(63) as u8
}

/// The bitrate that comes close to a quality, for encoders that only understand bitrates.
/// `area` is in pixels, and `source` is the bitrate of the whole original in kb/s.
fn rate_for(quality: u8, area: f64, fps: f64, hevc: bool, source: f64) -> u32 {
    let fps = if fps > 0. { fps.min(60.) } else { 30. };
    let bits = if hevc { 0.05 } else { 0.08 } * 2f64.powf((23. - quality as f64) / 6.);
    let wanted = area * fps * bits / 1000.;
    // More than this only makes the file larger than the original without looking better.
    let useful = if source > 0. { source * 1.5 } else { f64::MAX };
    wanted.min(useful).max(100.) as u32
}

/// The size of the picture after turning, cropping and fitting it.
fn frame(s: &Settings, width: f64, height: f64) -> (f64, f64) {
    let (mut w, mut h) = match s.rotation.as_str() {
        "right" | "left" => (height, width),
        _ => (width, height),
    };
    let ratio = match s.crop.as_str() {
        "portrait" => Some(9. / 16.),
        "landscape" => Some(16. / 9.),
        "square" => Some(1.),
        _ => None,
    };
    if let Some(r) = ratio {
        (w, h) = (w.min(h * r), h.min(w / r));
    }
    match s.height.map(f64::from).filter(|&max| max < h) {
        Some(max) => (w * max / h, max),
        None => (w, h),
    }
}

fn execute(mut cmd: Command, phase: &str, seconds: f64, progress: &Progress<'_>) -> Result<bool> {
    progress(phase, 0, None);
    let mut child = cmd.stdout(Stdio::piped()).spawn()?;
    let output = child.stdout.take().ok_or(FfError::WorkerCrashed)?;
    for line in BufReader::new(output).lines() {
        let Ok(line) = line else {
            let _ = child.kill();
            let _ = child.wait();
            return Err(FfError::WorkerCrashed);
        };
        if let Some(us) = line.strip_prefix("out_time_us=").and_then(|v| v.parse::<u64>().ok()) {
            if seconds > 0. {
                let fraction = (us as f64 / (seconds * 1_000_000.)).clamp(0., 1.);
                progress(phase, (fraction * 1000.) as u32, Some(1000));
            } else {
                progress(phase, (us / 1_000_000) as u32, None);
            }
        }
    }
    Ok(child.wait()?.success())
}

fn ffmpeg() -> Result<Command> {
    let mut cmd = engine("ffmpeg")?;
    cmd.args([
        "-nostdin",
        "-nostats",
        "-xerror",
        "-progress",
        "pipe:1",
        "-threads",
        "2",
        "-filter_threads",
        "2",
    ]);
    Ok(cmd)
}

struct Plan<'a> {
    source: &'a Path,
    file: &'a Path,
    settings: &'a Settings,
    target: &'a Container,
    seconds: f64,
    tracks: u64,
    subtitles: u64,
    rate: Option<u32>,
    audio_rate: u32,
    /// Width, height, frames and kilobits per second of the original.
    original: [f64; 4],
    progress: &'a Progress<'a>,
}

impl Plan<'_> {
    fn video_options(&self, cmd: &mut Command, choice: Encoder) {
        let encoder = choice.name;
        let s = self.settings;
        let mut filters = Vec::new();
        match s.rotation.as_str() {
            "right" => filters.push("transpose=clock".to_string()),
            "left" => filters.push("transpose=cclock".to_string()),
            "half" => filters.push("hflip,vflip".to_string()),
            _ => {}
        }
        if s.flip_horizontal {
            filters.push("hflip".into());
        }
        if s.flip_vertical {
            filters.push("vflip".into());
        }
        // Centre crop in display space, accounting for non-square sample pixels.
        let ratio = match s.crop.as_str() {
            "portrait" => Some("9/16"),
            "landscape" => Some("16/9"),
            "square" => Some("1"),
            _ => None,
        };
        if let Some(r) = ratio {
            filters.push(format!(
                r"crop=trunc(min(iw\,ih*({r})/sar)/2)*2:trunc(min(ih\,iw*sar/({r}))/2)*2"
            ));
        }
        if let Some(speed) = s.speed {
            filters.push(format!("settb=AVTB,setpts=PTS/{speed}"));
            let [_, _, fps, _] = self.original;
            if s.fps.is_none() && fps > 0. && self.steady(encoder) {
                filters.push(format!("fps={}", (fps * speed).min(120.)));
            } else if s.fps.is_none() && !matches!(encoder, "gif" | "mpeg2video" | "mpeg4") {
                cmd.args(["-fps_mode:v", "vfr", "-enc_time_base:v", "1:60000"]);
            }
        }
        if let Some(height) = s.height {
            // Preserve aspect ratio, never upscale, and stay compatible with 4:2:0.
            filters.push(format!("scale=-2:trunc(min(ih\\,{height})/2)*2"));
        }
        if s.height.is_none() && !matches!(encoder, "gif" | "copy") {
            // Animated GIFs and phone captures can have odd dimensions. Extend
            // by at most one pixel for 4:2:0 encoders instead of cropping.
            filters.push("pad=ceil(iw/2)*2:ceil(ih/2)*2".into());
        }
        if let Some(fps) = s.fps {
            filters.push(format!("fps={fps}"));
        }
        if encoder == "gif" {
            filters.push("split[a][b];[a]palettegen=stats_mode=single[p];[b][p]paletteuse=new=1".into());
        }
        if !filters.is_empty() {
            cmd.arg("-vf").arg(filters.join(","));
        }
        cmd.args(["-c:v", encoder, "-threads:v", "2"]);
        if matches!(encoder, "copy" | "gif") {
            return;
        }
        // Players on phones and televisions only show this way of storing colours.
        cmd.args(["-pix_fmt", "yuv420p"]);
        match encoder {
            "libx264" => {
                cmd.args(["-preset", "medium"]);
            }
            "libx265" => {
                cmd.args(["-preset", "medium", "-x265-params", "pools=2:frame-threads=2"]);
            }
            "libsvtav1" => {
                cmd.args(["-preset", "8", "-svtav1-params", "lp=2", "-g", "240"]);
            }
            _ if self.steady(encoder) => {
                // These would otherwise start afresh every twelve frames, or never.
                cmd.args(["-g", "240"]);
            }
            _ => {}
        }
        if encoder.ends_with("_videotoolbox") {
            // Without a free video chip, macOS encodes with the processor.
            cmd.args(["-allow_sw", "1"]);
        }
        if encoder.ends_with("_mf") {
            cmd.args(["-hw_encoding", if choice.card { "1" } else { "0" }]);
        }
        if encoder == "libaom-av1" {
            cmd.args(["-cpu-used", "6", "-row-mt", "1"]);
        }
        if encoder.starts_with("libvpx") {
            cmd.args(["-deadline", "good", "-cpu-used", "3"]);
        }
        if let Some(rate) = self.rate {
            cmd.arg("-b:v").arg(format!("{rate}k"));
            if encoder == "libopenh264" {
                cmd.args(["-rc_mode", "bitrate"]);
            }
            return;
        }
        let crf = s.quality.unwrap_or(23);
        match encoder {
            "mpeg2video" | "mpeg4" => {
                cmd.arg("-q:v").arg((2 + crf / 4).to_string());
            }
            "libvpx" => {
                cmd.args(["-b:v", "2M", "-crf"]).arg(to_63(crf).to_string());
            }
            "libvpx-vp9" | "libaom-av1" => {
                cmd.args(["-b:v", "0", "-crf"]).arg(to_63(crf).to_string());
            }
            "libsvtav1" => {
                cmd.arg("-crf").arg(to_63(crf).to_string());
            }
            "libopenh264" => {
                let q = crf.max(1).to_string();
                cmd.args(["-rc_mode", "quality", "-qmin", q.as_str(), "-qmax", q.as_str()]);
            }
            // Only the video chip of Apple silicon can be told a quality.
            e if e.ends_with("_videotoolbox") && cfg!(target_arch = "aarch64") => {
                cmd.arg("-q:v").arg((100 - crf).to_string());
            }
            e if self.steady(e) => {
                let [width, height, fps, source] = self.original;
                let (w, h) = frame(s, width, height);
                let rate = rate_for(crf, w * h, s.fps.unwrap_or(fps), e.starts_with("hevc"), source);
                cmd.arg("-b:v").arg(format!("{rate}k"));
            }
            _ => {
                cmd.arg("-crf").arg(crf.to_string());
            }
        }
    }

    /// Encoders that plan their bits by the frame rate, and lose their way without a steady one.
    fn steady(&self, encoder: &str) -> bool {
        encoder == "libopenh264" || encoder.ends_with("_videotoolbox") || encoder.ends_with("_mf")
    }

    fn audio_options(&self, cmd: &mut Command) {
        let s = self.settings;
        if self.tracks == 0 {
            cmd.arg("-an");
            return;
        }
        cmd.args(["-map", if self.target.video.is_empty() { "0:a:0" } else { "0:a" }]);
        if s.codec == "copy" {
            cmd.args(["-c:a", "copy"]);
            return;
        }
        cmd.args(["-c:a", self.target.audio]);
        if !matches!(self.target.audio, "flac" | "pcm_s16le") {
            cmd.arg("-b:a").arg(format!("{}k", self.audio_rate));
        }
        let mut filters = Vec::new();
        if let Some(speed) = s.speed {
            // Chain atempo within its pitch-preserving 0.5–2 interval.
            let stage = speed.sqrt();
            filters.push(format!("atempo={stage},atempo={stage}"));
        }
        if s.denoise {
            filters.push("afftdn".into());
        }
        if s.normalize {
            filters.push("loudnorm=I=-16:TP=-1.5:LRA=11".into());
        }
        if !filters.is_empty() {
            cmd.arg("-af").arg(filters.join(","));
        }
        if let Some(rate) = s.sample_rate.or(s.normalize.then_some(48000)) {
            cmd.arg("-ar").arg(rate.to_string());
        }
        if let Some(channels) = s.channels {
            cmd.arg("-ac").arg(channels.to_string());
        }
    }

    fn encode(&self, encoder: Encoder, pass: Option<u8>) -> Result<bool> {
        let s = self.settings;
        let mut cmd = ffmpeg()?;
        cmd.current_dir(
            self.file
                .parent()
                .ok_or_else(|| FfError::invalid("missing output folder"))?,
        );
        if s.start > 0. {
            cmd.arg("-ss").arg(s.start.to_string());
        }
        // Trim in source time before changing playback speed.
        if let Some(t) = s.duration {
            cmd.arg("-t").arg(t.to_string());
        }
        local_input(&mut cmd, self.source)?;
        if s.strip_metadata {
            cmd.args(["-map_metadata", "-1", "-map_metadata:s", "-1", "-map_chapters", "-1"]);
        }
        for (key, value) in [("title", &s.title), ("artist", &s.artist), ("album", &s.album)] {
            if !value.trim().is_empty() {
                cmd.arg("-metadata").arg(format!("{key}={value}"));
            }
        }
        if !self.target.video.is_empty() {
            cmd.args(["-map", "0:V:0"]);
            self.video_options(&mut cmd, encoder);
        }
        if let Some(n) = pass {
            cmd.arg("-pass").arg(n.to_string()).args(["-passlogfile", "media-pass"]);
            if n == 1 {
                cmd.args(["-an", "-sn", "-f", "null", "-"]);
                return execute(cmd, "firstPass", self.seconds, self.progress);
            }
        }
        self.audio_options(&mut cmd);
        if self.subtitles > 0 {
            let sub = match self.target.mux {
                "mp4" | "mov" => "mov_text",
                "webm" => "webvtt",
                _ => "copy",
            };
            cmd.args(["-map", "0:s", "-c:s", sub]);
        }
        if matches!(self.target.mux, "mp4" | "mov" | "ipod") {
            cmd.args(["-movflags", "+faststart"]);
        }
        cmd.args(["-fflags", "+bitexact", "-n", "-f", self.target.mux])
            .arg(self.file);
        execute(cmd, "encoding", self.seconds, self.progress)
    }

    fn verify(&self) -> Result<Value> {
        (self.progress)("verifying", 0, None);
        let facts = probe(self.file).map_err(|_| FfError::verify("could not reopen the encoded media"))?;
        let actual = facts["duration"].as_f64().unwrap_or_default();
        let tolerance = 0.5_f64.max(self.seconds * 0.01);
        if facts["audioTracks"] != self.tracks
            || facts["subtitleTracks"] != self.subtitles
            || (!self.target.video.is_empty() && facts["width"] == 0)
            || (self.seconds > 0. && (self.seconds - actual).abs() > tolerance)
        {
            return Err(FfError::verify("output duration or track count changed unexpectedly"));
        }
        // Decode the entire result into a null sink, including all audio tracks. A picture that
        // can't be decoded is at least read from start to end.
        let mut cmd = ffmpeg()?;
        local_input(&mut cmd, self.file)?;
        cmd.args(["-map", "0:V?", "-map", "0:a?"]);
        if !self.target.video.is_empty() && !readable(facts["codec"].as_str().unwrap_or_default()) {
            cmd.args(["-c:v", "copy"]);
        }
        cmd.args(["-f", "null", "-"]);
        if !execute(cmd, "verifying", actual, self.progress)? {
            return Err(FfError::verify("the encoded media failed the playback check"));
        }
        Ok(facts)
    }
}

/// Never materialise the input or output in the worker's address space. The
/// queue supplies a private staging directory, including for two-pass logs.
pub fn run(work: &Work, format: &str, settings: &Value, progress: &Progress<'_>) -> Result<Vec<Produced>> {
    let [input] = work.inputs.as_slice() else {
        return Err(FfError::invalid("use one source per conversion"));
    };
    let mut s = parse(settings)?;
    let target = container(format)?;
    let video = !target.video.is_empty();
    let audio_only = !video;
    let copy = s.codec == "copy";
    let gif = format == "gif";
    if gif && (s.max_bytes.is_some() || s.bitrate_kbps.is_some() || !matches!(s.codec.as_str(), "" | "auto")) {
        return Err(FfError::invalid(
            "choose a frame rate and height for animated GIF output",
        ));
    }
    if audio_only && matches!(format, "flac" | "wav") && (s.max_bytes.is_some() || s.bitrate_kbps.is_some()) {
        return Err(FfError::invalid(
            "choose a lossy audio format to set a bitrate or target",
        ));
    }
    progress("probing", 0, None);
    let source = probe(&input.path)?;
    if video && source["width"] == 0 {
        return Err(FfError::invalid("choose a source with a video track"));
    }
    if video && source["hdr"] == true && !copy {
        return Err(FfError::invalid(
            "select Original to preserve HDR video without tone mapping",
        ));
    }
    let codec = source["codec"].as_str().unwrap_or_default();
    if video && !copy && !readable(codec) {
        return Err(FfError::invalid(format!(
            "this video is stored as {}, which can only be copied here. Choose Original as the quality",
            title(codec)
        )));
    }
    let duration = source["duration"].as_f64().unwrap_or_default();
    if duration > 0. && s.start >= duration {
        return Err(FfError::invalid("trim starts after the end of the source"));
    }
    let remaining = (duration - s.start).max(0.);
    let seconds = match s.duration {
        Some(t) if duration > 0. => t.min(remaining),
        Some(t) => t,
        None => remaining,
    } / s.speed.unwrap_or(1.);
    let original_tracks = source["audioTracks"].as_u64().unwrap_or_default();
    let tracks = if s.mute || gif {
        0
    } else if audio_only {
        original_tracks.min(1)
    } else {
        original_tracks
    };
    if audio_only && tracks == 0 {
        return Err(FfError::invalid("choose a source with sound and turn off Mute"));
    }
    let subtitles = if video && !gif {
        source["subtitleTracks"].as_u64().unwrap_or_default()
    } else {
        0
    };
    if subtitles > 0 && s.speed.is_some() {
        return Err(FfError::invalid("speed changes would desynchronise embedded subtitles"));
    }
    let mut audio_rate = if audio_only {
        s.bitrate_kbps.or(s.audio_kbps)
    } else {
        s.audio_kbps
    }
    .unwrap_or(128);
    let mut rate = s.bitrate_kbps;
    if let Some(limit) = s.max_bytes {
        let total = video_budget(limit, seconds, 0, 0)?;
        if video {
            if tracks > 0 && settings.get("audioKbps").is_none() {
                audio_rate = audio_rate.min((total / 4 / tracks as u32).max(32));
            }
            let kbps = video_budget(limit, seconds, tracks, audio_rate)?;
            if settings.get("height").is_none() && kbps <= 6000 {
                let height = match kbps {
                    0..=250 => 360,
                    251..=650 => 480,
                    651..=1600 => 720,
                    _ => 1080,
                };
                s.height = Some(s.height.unwrap_or(height).min(height));
            }
            rate = Some(kbps);
        } else {
            audio_rate = total;
        }
    }
    let file = work.out.join("000000");
    if file.try_exists()? {
        return Err(FfError::DestinationExists);
    }
    let number = |key: &str| source[key].as_f64().unwrap_or_default();
    let mut plan = Plan {
        source: &input.path,
        file: &file,
        settings: &s,
        target: &target,
        seconds,
        tracks,
        subtitles,
        rate,
        audio_rate,
        original: [
            number("width"),
            number("height"),
            number("fps"),
            if duration > 0. {
                number("bytes") * 8. / duration / 1000.
            } else {
                0.
            },
        ],
        progress,
    };
    let mut warnings = Vec::new();
    if audio_only && original_tracks > 1 {
        warnings.push(Warning::new("first-audio-track", ""));
    }
    let mut smallest = u64::MAX;
    let Attempts { list, stand_in } = attempts(&s, &target, &encoders())?;
    for (index, &encoder) in list.iter().enumerate() {
        // A limit that was too small stays the answer; another codec is only for a missing encoder.
        if index >= stand_in && smallest != u64::MAX {
            break;
        }
        // The other encoders plan in one go, and the size is measured again below.
        let two_pass = rate.is_some() && matches!(encoder.name, "libx264" | "libvpx" | "libvpx-vp9");
        for _ in 0..3 {
            if two_pass && !plan.encode(encoder, Some(1))? {
                break;
            }
            if !plan.encode(encoder, two_pass.then_some(2))? {
                if file.exists() {
                    fs::remove_file(&file)?;
                }
                break;
            }
            let bytes = file.metadata()?.len();
            if let Some(limit) = s.max_bytes.filter(|&n| bytes > n) {
                smallest = smallest.min(bytes);
                fs::remove_file(&file)?;
                let adjust = |b: u32| (b as f64 * (limit as f64 / bytes as f64) * 0.93) as u32;
                if let Some(current) = plan.rate {
                    plan.rate = Some(adjust(current).max(1));
                } else {
                    plan.audio_rate = adjust(plan.audio_rate).max(1);
                }
                continue;
            }
            let output = plan.verify()?;
            if index >= stand_in {
                warnings.push(Warning::new("av1-instead", ""));
            } else if encoder.card != s.hardware && encoder.name == "h264_mf" {
                warnings.push(Warning::new("card-not-used", ""));
            }
            return Ok(vec![Produced {
                file: file.clone(),
                ext: format.into(),
                part: String::new(),
                page: None,
                facts: OutputFacts {
                    width: video.then(|| output["width"].as_u64().unwrap_or_default() as u32),
                    height: video.then(|| output["height"].as_u64().unwrap_or_default() as u32),
                    bytes,
                    warnings,
                    ..Default::default()
                },
            }]);
        }
    }
    if let Some(max_bytes) = s.max_bytes.filter(|_| smallest != u64::MAX) {
        return Err(FfError::SizeUnreachable {
            max_bytes,
            smallest_bytes: smallest,
            width: source["width"].as_u64().unwrap_or_default() as u32,
            height: source["height"].as_u64().unwrap_or_default() as u32,
            quality: None,
            dpi: None,
        });
    }
    Err(FfError::invalid(
        "the file couldn’t be written. Choose Automatic as the codec, or another format",
    ))
}

#[cfg(test)]
mod tests {
    use super::*;
    use ff_core::protocol::Input;

    #[test]
    fn budgets_allow_for_mux_and_every_track() {
        assert_eq!(video_budget(1_000_000, 10.0, 2, 96).unwrap(), 576);
        assert!(video_budget(100_000, 60., 1, 128).is_err());
    }

    #[test]
    fn rejects_paths_and_incompatible_requests() {
        assert!(container("../out").is_err());
        assert!(parse(&json!({"codec":"-i"})).is_err());
        assert!(parse(&json!({"preset":"original","height":720})).is_err());
        assert!(parse(&json!({"duration":0})).is_err());
        assert!(parse(&json!({"speed":0})).is_err());
        assert!(parse(&json!({"preset":"original","rotation":"right"})).is_err());
        assert!(parse(&json!({"crop":"foo;movie=file"})).is_err());
        assert!(parse(&json!({"start":-2})).is_err());
        assert!(parse(&json!({"maxBytes":200000, "bitrateKbps":100})).is_err());
        assert!(parse(&json!({"quality":25, "bitrateKbps":100})).is_err());
    }

    fn names(list: &[&str]) -> Vec<String> {
        list.iter().map(|n| n.to_string()).collect()
    }

    #[test]
    fn a_chosen_codec_is_never_replaced() {
        let ask = |codec: &str, format: &str, have: &[&str]| {
            let s = parse(&json!({ "codec": codec })).unwrap();
            attempts(&s, &container(format).unwrap(), &names(have)).map(|a| {
                let list: Vec<_> = a.list.iter().map(|e| e.name).collect();
                (list, a.stand_in)
            })
        };
        let linux = ["libopenh264", "libsvtav1", "libvpx-vp9", "mpeg4"];
        // Left open, H.264 comes first and AV1 only stands in for it.
        assert_eq!(
            ask("auto", "mp4", &linux).unwrap(),
            (vec!["libopenh264", "libsvtav1"], 1)
        );
        assert_eq!(ask("auto", "mp4", &linux[1..]).unwrap(), (vec!["libsvtav1"], 0));
        assert_eq!(ask("h264", "mp4", &linux).unwrap(), (vec!["libopenh264"], 1));
        assert_eq!(ask("auto", "ts", &linux).unwrap(), (vec!["libopenh264"], 1));
        let Err(FfError::InvalidRequest { detail }) = ask("hevc", "mp4", &linux) else {
            panic!("HEVC was not refused");
        };
        assert_eq!(
            detail,
            "this computer can’t write HEVC video. It can write H.264, AV1, VP9"
        );
        // The encoders of the system come before our own.
        let windows = ["libopenh264", "h264_mf", "hevc_mf", "libsvtav1"];
        assert_eq!(ask("h264", "mp4", &windows).unwrap().0, ["h264_mf", "libopenh264"]);
        assert_eq!(ask("hevc", "mp4", &windows).unwrap().0, ["hevc_mf", "hevc_mf"]);
        assert_eq!(
            ask("auto", "mov", &["h264_videotoolbox"]).unwrap().0,
            ["h264_videotoolbox"]
        );
    }

    #[test]
    fn a_quality_becomes_a_sensible_bitrate() {
        let full = 1920. * 1080.;
        assert_eq!(rate_for(23, full, 30., false, 0.), 4976);
        assert_eq!(rate_for(29, full, 30., false, 0.), 2488);
        assert!(rate_for(23, full, 30., true, 0.) < 4976);
        // Never far above the original, and never nothing.
        assert_eq!(rate_for(0, full, 30., false, 1000.), 1500);
        assert_eq!(rate_for(51, 64., 1., false, 0.), 100);
        let s = parse(&json!({"rotation":"right","crop":"square","height":540})).unwrap();
        assert_eq!(frame(&s, 1920., 1080.), (540., 540.));
        assert_eq!([0, 23, 51].map(to_63), [4, 32, 63]);
    }

    /// The build servers set FF_NEEDS_MEDIA, so a missing engine can't pass unnoticed there.
    fn ready() -> bool {
        let found = available();
        assert!(
            found || std::env::var_os("FF_NEEDS_MEDIA").is_none(),
            "run node scripts/ffmpeg.mjs"
        );
        found
    }

    /// A moving picture with a tone in every sound track, without needing a second program.
    fn clip(dir: &Path, name: &str, (w, h): (usize, usize), seconds: usize, tones: usize) -> PathBuf {
        let mut frames = Vec::new();
        for t in 0..seconds * 24 {
            for i in 0..w * h {
                let (x, y) = (i % w, i / w);
                let ball = (x as i64 - (t * 3 % w) as i64).pow(2) + (y as i64 - h as i64 / 2).pow(2) < 200;
                frames.extend(if ball {
                    [250, 240, 20]
                } else {
                    [(x + t) as u8, (y * 2) as u8, (x ^ y) as u8]
                });
            }
        }
        fs::write(dir.join("frames.raw"), frames).unwrap();
        let tone: Vec<u8> = (0..seconds * 48000)
            .flat_map(|n| (((n as f64 * 440. * std::f64::consts::TAU / 48000.).sin() * 8000.) as i16).to_le_bytes())
            .collect();
        fs::write(dir.join("tone.raw"), tone).unwrap();
        let file = dir.join(name);
        let mut cmd = engine("ffmpeg").unwrap();
        cmd.current_dir(dir)
            .args(["-f", "rawvideo", "-pixel_format", "rgb24", "-framerate", "24"])
            .args(["-video_size", &format!("{w}x{h}"), "-i", "frames.raw"])
            .args(["-f", "s16le", "-ar", "48000", "-i", "tone.raw", "-map", "0:v"]);
        for _ in 0..tones {
            cmd.args(["-map", "1:a"]);
        }
        cmd.args(["-c:v", "mpeg4", "-q:v", "2", "-c:a", "pcm_s16le"]).arg(&file);
        assert!(cmd.status().unwrap().success());
        file
    }

    fn work(dir: &Path, source: &Path) -> Work {
        Work {
            out: dir.to_path_buf(),
            inputs: vec![Input {
                path: source.to_path_buf(),
                ..Default::default()
            }],
            steps: vec![],
        }
    }

    #[test]
    fn transcode_extract_and_reopen() {
        if !ready() {
            return;
        }
        let tmp = tempfile::tempdir().unwrap();
        let source = clip(tmp.path(), "input with spaces.mkv", (320, 240), 4, 2);
        let original = fs::read(&source).unwrap();
        let playlist = tmp.path().join("playlist.mp4");
        fs::write(&playlist, b"ffconcat version 1.0\nfile 'input with spaces.mkv'\n").unwrap();
        assert!(probe(&playlist).is_err());
        let work = work(tmp.path(), &source);
        let convert = |ext, settings: Value| {
            let item = run(&work, ext, &settings, &|_, _, _| {}).unwrap().remove(0);
            let result = probe(&item.file).unwrap();
            assert_eq!(result["bytes"], item.facts.bytes);
            fs::remove_file(item.file).unwrap();
            result
        };
        for codec in ["h264", "av1", "vp9"] {
            let video = convert("mp4", json!({"codec":codec, "height":120, "maxBytes":120000}));
            assert_eq!(video["codec"], codec);
            assert_eq!(video["height"], 120);
            assert_eq!(video["audioTracks"], 2);
            let bytes = video["bytes"].as_u64().unwrap();
            assert!((40000..=120000).contains(&bytes), "{codec} made {bytes} bytes");
        }
        let audio = convert("flac", json!({"start":0.5,"duration":2,"sampleRate":16000}));
        assert_eq!(audio["codec"], "flac");
        assert!((audio["duration"].as_f64().unwrap() - 2.).abs() < 0.02);
        for codec in ["h264", "av1"] {
            let edited = convert(
                "mp4",
                json!({"codec":codec,"start":0.5,"duration":2,"speed":2,"rotation":"right","flipHorizontal":true,"crop":"portrait"}),
            );
            assert_eq!(edited["height"], 320);
            assert_eq!(edited["width"], 180);
            assert_eq!(edited["audioTracks"], 2);
            assert!((edited["duration"].as_f64().unwrap() - 1.).abs() < 0.12);
        }
        let slow = convert("flac", json!({"duration":1,"speed":0.25}));
        assert!((slow["duration"].as_f64().unwrap() - 4.).abs() < 0.15);
        let tagged = run(
            &work,
            "flac",
            &json!({"stripMetadata":true,"title":"Field & notes", "artist":"A", "album":"B"}),
            &|_, _, _| {},
        )
        .unwrap()
        .remove(0);
        let mut check = engine("ffprobe").unwrap();
        check.args(["-of", "json", "-show_entries", "format_tags=title,artist,album"]);
        local_input(&mut check, &tagged.file).unwrap();
        let tags: Value = serde_json::from_slice(&check.output().unwrap().stdout).unwrap();
        assert_eq!(tags["format"]["tags"]["title"], "Field & notes");
        assert_eq!(tags["format"]["tags"]["artist"], "A");
        assert_eq!(tags["format"]["tags"]["album"], "B");
        fs::remove_file(tagged.file).unwrap();
        let muted = convert("mkv", json!({"preset":"original", "mute":true}));
        assert_eq!(muted["audioTracks"], 0);
        assert_eq!(fs::read(source).unwrap(), original);
    }

    #[test]
    fn a_better_quality_makes_a_larger_file() {
        if !ready() {
            return;
        }
        let tmp = tempfile::tempdir().unwrap();
        let source = clip(tmp.path(), "input.mkv", (320, 240), 2, 1);
        let work = work(tmp.path(), &source);
        for codec in ["h264", "vp8", "vp9", "av1"] {
            let sizes = [20, 45].map(|q| {
                let settings = json!({"codec":codec, "quality":q, "mute":true});
                let item = run(&work, "mkv", &settings, &|_, _, _| {}).unwrap().remove(0);
                fs::remove_file(item.file).unwrap();
                item.facts.bytes
            });
            assert!(sizes[0] > sizes[1] * 5 / 4, "{codec}: {sizes:?}");
        }
    }

    /// Another FFmpeg on the computer reads the result from start to end and names its codec.
    fn read_by_another(file: &Path) -> Option<String> {
        let mine = programs()?;
        let [ffmpeg, ffprobe] = ["ffmpeg", "ffprobe"].map(|n| Path::new("/usr/bin").join(n));
        if !ffprobe.is_file() || ffprobe == mine[1] {
            return None;
        }
        let read = Command::new(ffmpeg)
            .args(["-v", "error", "-xerror", "-i"])
            .arg(file)
            // Counted in the times of the file: MKV rounds them to milliseconds, not to frames.
            .args(["-enc_time_base", "-1", "-f", "null", "-"])
            .output()
            .unwrap();
        let said = String::from_utf8_lossy(&read.stderr).into_owned();
        assert!(read.status.success() && said.is_empty(), "{}: {said}", file.display());
        let named = Command::new(ffprobe)
            .args([
                "-v",
                "error",
                "-show_entries",
                "stream=index,codec_name",
                "-of",
                "csv=p=0",
            ])
            .arg(file)
            .output()
            .unwrap();
        // TS files name every track twice, once as part of its programme.
        let tracks: std::collections::BTreeMap<_, _> = String::from_utf8_lossy(&named.stdout)
            .lines()
            .filter_map(|l| l.trim_end_matches(',').split_once(','))
            .map(|(index, codec)| (index.to_owned(), codec.to_owned()))
            .collect();
        Some(tracks.into_values().collect::<Vec<_>>().join(" "))
    }

    #[test]
    fn every_offered_format_is_written_and_read_by_another_program() {
        if !ready() {
            return;
        }
        let tmp = tempfile::tempdir().unwrap();
        let source = clip(tmp.path(), "input.mkv", (160, 96), 1, 1);
        let work = work(tmp.path(), &source);
        let original = fs::read(&source).unwrap();
        let mut tests = vec![
            ("mp4", json!({}), "h264 aac"),
            ("m4v", json!({}), "h264 aac"),
            ("mov", json!({}), "h264 aac"),
            ("mkv", json!({}), "h264 aac"),
            ("ts", json!({}), "h264 aac"),
            ("flv", json!({}), "h264 aac"),
            ("avi", json!({}), "mpeg4 mp3"),
            ("mpeg", json!({}), "mpeg2video mp2"),
            ("webm", json!({}), "vp9 opus"),
            ("gif", json!({}), "gif"),
            ("mp3", json!({}), "mp3"),
            ("wav", json!({}), "pcm_s16le"),
            ("flac", json!({}), "flac"),
            ("aac", json!({}), "aac"),
            ("m4a", json!({}), "aac"),
            ("ogg", json!({}), "vorbis"),
            ("opus", json!({}), "opus"),
            ("mp4", json!({"hardware":true}), "h264 aac"),
            ("webm", json!({"codec":"vp8"}), "vp8 opus"),
            ("webm", json!({"codec":"av1"}), "av1 opus"),
            ("mkv", json!({"codec":"av1"}), "av1 aac"),
            ("mp4", json!({"codec":"av1"}), "av1 aac"),
            ("mp4", json!({"codec":"vp9"}), "vp9 aac"),
            (
                "mp4",
                json!({"start":0.2,"duration":0.5,"height":48,"fps":15.0}),
                "h264 aac",
            ),
            (
                "m4a",
                json!({"normalize":true,"denoise":true,"sampleRate":16000,"channels":1}),
                "aac",
            ),
        ];
        if cfg!(target_os = "macos") {
            tests.push(("mp4", json!({"codec":"hevc"}), "hevc aac"));
        }
        for (ext, settings, codecs) in tests {
            let start = std::time::Instant::now();
            let item = run(&work, ext, &settings, &|_, _, _| {})
                .unwrap_or_else(|e| panic!("{ext} {settings}: {e:?}"))
                .remove(0);
            let inspected = probe(&item.file).unwrap();
            assert_eq!(inspected["bytes"], item.facts.bytes);
            assert_eq!(
                inspected["codec"],
                codecs.split(' ').next().unwrap(),
                "{ext} {settings}"
            );
            if settings.get("fps").is_some() {
                assert_eq!(inspected["fps"], 15.0);
                assert_eq!(inspected["height"], 48);
                assert_eq!(inspected["width"], 80);
            }
            if let Some(seen) = read_by_another(&item.file) {
                assert_eq!(seen, codecs, "{ext} {settings}");
            }
            eprintln!("{ext} {settings} in {:?}: {inspected}", start.elapsed());
            fs::remove_file(item.file).unwrap();
        }
        assert_eq!(fs::read(source).unwrap(), original);
    }

    /// Needs another program that writes HEVC, such as the FFmpeg of Ubuntu.
    #[test]
    fn a_video_that_cannot_be_decoded_is_copied_and_never_failed_silently() {
        let tmp = tempfile::tempdir().unwrap();
        let source = tmp.path().join("phone.mov");
        let made = Command::new("/usr/bin/ffmpeg")
            .args([
                "-v",
                "quiet",
                "-f",
                "lavfi",
                "-i",
                "testsrc2=s=160x96:r=24:d=1",
                "-f",
                "lavfi",
            ])
            .args(["-i", "sine=d=1", "-c:v", "libx265", "-c:a", "aac", "-tag:v", "hvc1"])
            .arg(&source)
            .status();
        if !ready() || !made.is_ok_and(|s| s.success()) {
            return;
        }
        let work = work(tmp.path(), &source);
        let go = |ext, settings: Value| run(&work, ext, &settings, &|_, _, _| {}).map(|mut v| v.remove(0));
        let copy = go("mp4", json!({"preset":"original"})).unwrap();
        assert_eq!(read_by_another(&copy.file).unwrap(), "hevc aac");
        fs::remove_file(copy.file).unwrap();
        let sound = go("mp3", json!({})).unwrap();
        fs::remove_file(sound.file).unwrap();
        match go("mp4", json!({})) {
            Ok(_) => assert!(readable("hevc")),
            Err(FfError::InvalidRequest { detail }) => {
                assert!(!readable("hevc") && detail.contains("HEVC") && detail.contains("Original"))
            }
            Err(e) => panic!("{e:?}"),
        }
    }

    #[test]
    fn a_wave_file_holds_the_tone_it_was_made_from() {
        if !ready() {
            return;
        }
        let tmp = tempfile::tempdir().unwrap();
        let source = clip(tmp.path(), "input.mkv", (160, 96), 1, 1);
        // Through a format with losses and back, so both directions are looked at.
        let first = run(&work(tmp.path(), &source), "opus", &json!({}), &|_, _, _| {}).unwrap();
        let sound = tmp.path().join("sound.opus");
        fs::rename(&first[0].file, &sound).unwrap();
        let made = run(&work(tmp.path(), &sound), "wav", &json!({}), &|_, _, _| {}).unwrap();
        let Ok(told) = Command::new("python3")
            .args(["-I", "-c", "import sys,wave,array\nw=wave.open(sys.argv[1]); a=array.array('h',w.readframes(w.getnframes()))\nprint(w.getframerate(),w.getsampwidth(),w.getnchannels(),w.getnframes(),sum(1 for x,y in zip(a,a[1:]) if x<0<=y),max(a))"])
            .arg(&made[0].file)
            .output()
        else {
            return;
        };
        let told = String::from_utf8_lossy(&told.stdout).into_owned();
        let v: Vec<i64> = told.split_whitespace().map(|n| n.parse().unwrap()).collect();
        assert_eq!(v[..3], [48000, 2, 1], "{told}");
        assert!((v[3] - 48000).abs() < 1000, "{told}");
        // One rise through zero for every period of 440 Hz, and about as loud as before.
        assert!((v[4] - 440).abs() < 12 && (6500..9500).contains(&v[5]), "{told}");
    }
}
