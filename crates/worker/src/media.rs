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

// Resolve a matched pair from a known directory. Never run a PATH/CWD candidate
// supplied by the file being opened. No FFmpeg binaries are linked or redistributed.
fn location() -> Option<PathBuf> {
    let own = std::env::current_exe().ok()?;
    let dir = own.parent()?;
    let mut dirs = vec![
        dir.join("engines/ffmpeg"),
        dir.join("../Resources/engines/ffmpeg"),
        dir.join("../lib/FolioFern Studio/engines/ffmpeg"),
    ];
    #[cfg(unix)]
    dirs.extend(["/usr/bin", "/opt/homebrew/bin", "/usr/local/bin"].map(PathBuf::from));
    #[cfg(windows)]
    dirs.push(PathBuf::from(r"C:\Program Files\FFmpeg\bin"));
    dirs.into_iter()
        .find(|p| ["ffmpeg", "ffprobe"].iter().all(|n| p.join(exe(n)).is_file()))
}

fn exe(name: &str) -> String {
    format!("{name}{}", std::env::consts::EXE_SUFFIX)
}

pub fn available() -> bool {
    location().is_some()
}

fn engine(name: &str) -> Result<Command> {
    let dir = location().ok_or_else(|| FfError::PackMissing {
        pack: "FFmpeg and FFprobe".into(),
    })?;
    let mut c = Command::new(dir.join(exe(name)));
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

/// A hardware encoder in -encoders can still lack a driver or a usable device.
/// Try the actual encode, then retry with a software encoder on failure.
fn candidates(s: &Settings, target: &Container) -> Result<Vec<&'static str>> {
    if s.codec == "copy" {
        return Ok(vec!["copy"]);
    }
    if target.video.is_empty() {
        return Ok(vec![""]);
    }
    let codec = if matches!(s.codec.as_str(), "" | "auto") {
        target.video
    } else {
        &s.codec
    };
    let (hw, sw): (&[&'static str], &'static str) = match codec {
        "h264" => (
            &["h264_videotoolbox", "h264_nvenc", "h264_qsv", "h264_amf", "h264_vaapi"],
            "libx264",
        ),
        "hevc" => (
            &["hevc_videotoolbox", "hevc_nvenc", "hevc_qsv", "hevc_amf", "hevc_vaapi"],
            "libx265",
        ),
        "av1" => (&["av1_nvenc", "av1_qsv", "av1_amf", "av1_vaapi"], "libaom-av1"),
        "vp8" => (&[], "libvpx"),
        "vp9" => (&["vp9_qsv", "vp9_vaapi"], "libvpx-vp9"),
        "gif" => (&[], "gif"),
        "mpeg4" => (&[], "mpeg4"),
        "mpeg2video" => (&[], "mpeg2video"),
        _ => return Err(FfError::unsupported("selected video codec")),
    };
    let names = encoders();
    let mut list = Vec::new();
    if s.hardware {
        list.extend(hw.iter().copied().filter(|n| names.iter().any(|e| e == n)));
    }
    if names.iter().any(|e| e == sw) {
        list.push(sw);
    }
    if list.is_empty() {
        return Err(FfError::unsupported(
            "this FFmpeg installation lacks the requested encoder",
        ));
    }
    Ok(list)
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
    progress: &'a Progress<'a>,
}

impl Plan<'_> {
    fn video_options(&self, cmd: &mut Command, encoder: &str) {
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
            if s.fps.is_none() && !matches!(encoder, "gif" | "mpeg2video" | "mpeg4") {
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
        if encoder.ends_with("_vaapi") {
            filters.push("format=nv12,hwupload".into());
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
        if matches!(encoder, "libx264" | "libx265") {
            cmd.args(["-pix_fmt", "yuv420p", "-preset", "medium"]);
            if encoder == "libx265" {
                cmd.args(["-x265-params", "pools=2:frame-threads=2"]);
            }
        }
        if encoder == "libaom-av1" {
            cmd.args(["-cpu-used", "6", "-row-mt", "1"]);
        }
        if encoder.starts_with("libvpx") {
            cmd.args(["-deadline", "good", "-cpu-used", "3"]);
        }
        if let Some(rate) = self.rate {
            cmd.arg("-b:v").arg(format!("{rate}k"));
            return;
        }
        let crf = s.quality.unwrap_or(23);
        match encoder {
            "mpeg2video" | "mpeg4" => {
                cmd.arg("-q:v").arg((2 + crf / 4).to_string());
            }
            "libvpx" | "libvpx-vp9" | "libaom-av1" => {
                cmd.args(["-b:v", if encoder == "libvpx" { "2M" } else { "0" }, "-crf"])
                    .arg(crf.to_string());
            }
            e if e.ends_with("_nvenc") => {
                cmd.args(["-rc", "vbr", "-b:v", "0", "-cq"]).arg(crf.to_string());
            }
            e if e.ends_with("_amf") => {
                cmd.args(["-rc", "cqp", "-qp_i"])
                    .arg(crf.to_string())
                    .arg("-qp_p")
                    .arg(crf.to_string());
            }
            e if e.ends_with("_videotoolbox") => {
                cmd.arg("-q:v").arg((100 - crf).to_string());
            }
            e if e.ends_with("_vaapi") || e.ends_with("_qsv") => {
                cmd.arg("-global_quality").arg(crf.to_string());
            }
            _ => {
                cmd.arg("-crf").arg(crf.to_string());
            }
        }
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

    fn encode(&self, encoder: &str, pass: Option<u8>) -> Result<bool> {
        let s = self.settings;
        let mut cmd = ffmpeg()?;
        cmd.current_dir(
            self.file
                .parent()
                .ok_or_else(|| FfError::invalid("missing output folder"))?,
        );
        if encoder.ends_with("_vaapi") {
            cmd.args(["-vaapi_device", "/dev/dri/renderD128"]);
        }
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
        // Decode the entire result into a null sink, including all audio tracks.
        let mut cmd = ffmpeg()?;
        local_input(&mut cmd, self.file)?;
        cmd.args(["-map", "0:V?", "-map", "0:a?", "-f", "null", "-"]);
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
        return Err(FfError::unsupported(
            "select Original to preserve HDR video without tone mapping",
        ));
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
        return Err(FfError::unsupported(
            "speed changes would desynchronise embedded subtitles",
        ));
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
        progress,
    };
    let mut warnings = Vec::new();
    if audio_only && original_tracks > 1 {
        warnings.push(Warning::new("first-audio-track", "Extracted the first audio track."));
    }
    let mut smallest = u64::MAX;
    let encoders = candidates(&s, &target)?;
    for (index, encoder) in encoders.iter().enumerate() {
        let two_pass = rate.is_some() && matches!(*encoder, "libx264" | "libvpx" | "libvpx-vp9");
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
            if index > 0 {
                warnings.push(Warning::new(
                    "encoder-fallback",
                    format!("Encoded with {encoder} after another encoder failed."),
                ));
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
    Err(FfError::unsupported(
        "FFmpeg could not encode these tracks. Check the codec, container, available disk space and engine pack",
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

    #[test]
    fn transcode_extract_and_reopen() {
        if !available() || !encoders().iter().any(|e| e == "libx264") {
            return; // Optional local engine.
        }
        let tmp = tempfile::tempdir().unwrap();
        let source = tmp.path().join("input with spaces.mkv");
        let status = engine("ffmpeg")
            .unwrap()
            .args([
                "-f",
                "lavfi",
                "-i",
                "testsrc2=s=320x240:r=24:d=4",
                "-f",
                "lavfi",
                "-i",
                "sine=d=4",
                "-c:v",
                "libx264",
                "-threads",
                "2",
                "-c:a",
                "pcm_s16le",
                "-map",
                "0:v",
                "-map",
                "1:a",
                "-map",
                "1:a",
            ])
            .arg(&source)
            .status()
            .unwrap();
        assert!(status.success());
        let original = fs::read(&source).unwrap();
        let playlist = tmp.path().join("playlist.mp4");
        fs::write(&playlist, b"ffconcat version 1.0\nfile 'input with spaces.mkv'\n").unwrap();
        assert!(probe(&playlist).is_err());
        let work = Work {
            out: tmp.path().to_path_buf(),
            inputs: vec![Input {
                path: source.clone(),
                ..Default::default()
            }],
            steps: vec![],
        };
        let convert = |ext, settings: Value| {
            let item = run(&work, ext, &settings, &|_, _, _| {}).unwrap().remove(0);
            let result = probe(&item.file).unwrap();
            assert_eq!(result["bytes"], item.facts.bytes);
            fs::remove_file(item.file).unwrap();
            result
        };
        let video = convert("mp4", json!({"height":120, "maxBytes":120000}));
        assert_eq!(video["height"], 120);
        assert_eq!(video["audioTracks"], 2);
        assert!(video["bytes"].as_u64().unwrap() <= 120000);
        let audio = convert("flac", json!({"start":0.5,"duration":2,"sampleRate":16000}));
        assert_eq!(audio["codec"], "flac");
        assert!((audio["duration"].as_f64().unwrap() - 2.).abs() < 0.02);
        let edited = convert(
            "mp4",
            json!({"start":0.5,"duration":2,"speed":2,"rotation":"right","flipHorizontal":true,"crop":"portrait"}),
        );
        assert_eq!(edited["height"], 320);
        assert_eq!(edited["width"], 180);
        assert_eq!(edited["audioTracks"], 2);
        assert!((edited["duration"].as_f64().unwrap() - 1.).abs() < 0.12);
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

    /// Run with `cargo test -p ff-worker media::tests::format_matrix -- --ignored --nocapture`.
    #[test]
    #[ignore = "requires a full local FFmpeg installation with optional encoders"]
    fn format_matrix() {
        let tmp = tempfile::tempdir().unwrap();
        let source = tmp.path().join("input.mov");
        assert!(engine("ffmpeg")
            .unwrap()
            .args([
                "-f",
                "lavfi",
                "-i",
                "testsrc2=s=160x96:r=24:d=1",
                "-f",
                "lavfi",
                "-i",
                "sine=d=1",
                "-c:v",
                "libx264",
                "-threads:v",
                "1",
                "-c:a",
                "aac"
            ])
            .arg(&source)
            .status()
            .unwrap()
            .success());
        let work = Work {
            out: tmp.path().to_path_buf(),
            inputs: vec![Input {
                path: source.clone(),
                ..Default::default()
            }],
            steps: vec![],
        };
        let original = fs::read(&source).unwrap();
        let tests = [
            "mp4", "m4v", "mov", "avi", "mkv", "mpeg", "ts", "flv", "webm", "gif", "flac", "mp3", "ogg", "wav", "opus",
            "aac", "m4a",
        ]
        .into_iter()
        .map(|ext| (ext, json!({})))
        .chain([
            ("mp4", json!({"hardware":true})),
            ("webm", json!({"codec":"vp8"})),
            ("mp4", json!({"codec":"hevc"})),
            ("mkv", json!({"codec":"av1"})),
            ("mp4", json!({"start":0.2,"duration":0.5,"height":48,"fps":15.0})),
            (
                "m4a",
                json!({"normalize":true,"denoise":true,"sampleRate":16000,"channels":1}),
            ),
        ]);
        for (ext, settings) in tests {
            let start = std::time::Instant::now();
            let item = run(&work, ext, &settings, &|_, _, _| {})
                .unwrap_or_else(|e| panic!("{ext} {settings}: {e}"))
                .remove(0);
            let inspected = probe(&item.file).unwrap();
            assert_eq!(inspected["bytes"], item.facts.bytes);
            if let Some(codec) = settings.get("codec") {
                assert_eq!(inspected["codec"], *codec);
            }
            if settings.get("fps").is_some() {
                assert_eq!(inspected["fps"], 15.0);
                assert_eq!(inspected["height"], 48);
                assert_eq!(inspected["width"], 80);
            }
            eprintln!("{ext} {settings} in {:?}: {inspected}", start.elapsed());
            fs::remove_file(item.file).unwrap();
        }
        assert_eq!(fs::read(source).unwrap(), original);
    }
}
