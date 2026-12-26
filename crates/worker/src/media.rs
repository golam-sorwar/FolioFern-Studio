//! Streaming local media operations. The broker owns the output directory and the
//! worker's process group, so cancellation also stops cooperating CLI engines.
mod captions;
mod cut;
mod draw;
mod key;
pub mod look;
mod mend;
mod settings;
mod source;
mod streams;

use ff_core::{
    protocol::{Input, Produced, Work},
    FfError, OutputFacts, Result, Warning,
};
use serde_json::Value;
use settings::{container, parse, title, Container, Settings};
use source::Source;
use std::{
    fs,
    io::{BufRead, BufReader, Read},
    path::{Path, PathBuf},
    process::{Command, Stdio},
    sync::OnceLock,
};
use streams::{Choice, Deal, Kind};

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
        .find_map(|d| pair(d, "quirehut-"))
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
    if name == "ffmpeg" {
        c.args(["-filter_threads", "2", "-filter_complex_threads", "2"]);
    }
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
    static KNOWN: OnceLock<Vec<String>> = OnceLock::new();
    let known = KNOWN.get_or_init(|| {
        let Ok(data) = engine("ffmpeg").and_then(|mut c| Ok(c.arg("-codecs").output()?)) else {
            return vec![];
        };
        String::from_utf8_lossy(&data.stdout)
            .lines()
            .filter_map(|line| {
                let mut words = line.split_whitespace();
                words.next().filter(|kind| kind.starts_with('D'))?;
                Some(words.next()?.to_owned())
            })
            .collect()
    });
    known.iter().any(|k| k == codec)
}

// Exclude playlist and script demuxers as well as network protocols. Even a
// disguised playlist must not open other files or trigger a network request.
fn local_input(cmd: &mut Command, path: &Path) -> Result<()> {
    if !path.is_file() {
        return Err(FfError::invalid("select a regular media file"));
    }
    // Decoder options apply only to the next input. Repeat for every clip in a join.
    cmd.args([
        "-protocol_whitelist",
        "file",
        "-format_whitelist",
        FORMATS,
        "-threads",
        "2",
        "-i",
    ])
    .arg(std::path::absolute(path)?);
    Ok(())
}
const FORMATS: &str =
    "mov,mp4,m4a,3gp,3g2,mj2,matroska,webm,avi,mpeg,mpegts,mpegvideo,m4v,flv,gif,mp3,wav,flac,aac,ogg,aiff,asf,ac3,opus";

/// A file this process wrote itself, such as a list of pictures or chapters. Nothing a person opened gets here.
fn own_input(cmd: &mut Command, path: &Path, format: &str) {
    cmd.args(["-protocol_whitelist", "file", "-f", format]);
    if format == "concat" {
        cmd.args(["-safe", "0", "-auto_convert", "0"]);
    }
    cmd.args(["-threads", "2", "-i"]).arg(path);
}

/// Turns HDR into the colours of ordinary screens. The engine reads the original colours from the video itself.
const STANDARD: &str =
    "scale=out_primaries=bt709:out_transfer=bt709:out_color_matrix=bt709:out_range=tv:intent=perceptual,format=yuv420p";

fn unreadable(source: &Source) -> FfError {
    FfError::invalid(format!(
        "this video is stored as {}, which can only be copied here. Choose Original as the quality",
        title(source.codec())
    ))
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

/// Bytes a container adds of its own: an entry for every packet, and for TS the head of every small block.
fn overhead(mux: &str, bytes: u64, seconds: f64, fps: f64, tracks: u64) -> u64 {
    let packets = seconds * (if fps > 0. { fps.min(60.) } else { 30. } + tracks as f64 * 47.);
    let each = match mux {
        "mpegts" => 100.,
        "flv" => 15.,
        "avi" => 24.,
        "matroska" | "webm" => 8.,
        _ => 12.,
    };
    let blocks = if mux == "mpegts" { bytes as f64 * 4. / 188. } else { 0. };
    // The reserve in `video_budget` covers small tables; only what goes beyond it is taken off.
    ((packets * each + blocks - bytes as f64 * 0.02).max(0.) as u64).min(bytes / 2)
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
        "prores" => vec![on("prores_ks", false)],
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

fn attempts(s: &Settings, codec: &str, target: &Container, names: &[String]) -> Result<Attempts> {
    let codec = if s.copies() { "copy" } else { codec };
    let mut list = candidates(codec, s.hardware, names)?;
    let stand_in = list.len();
    let open = matches!(s.codec.as_str(), "" | "auto");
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

/// The encoder that is tried first for a codec, if there is one.
fn picture_encoder(s: &Settings, codec: &str, target: &Container) -> Option<&'static str> {
    static NAMES: OnceLock<Vec<String>> = OnceLock::new();
    let open = Settings {
        codec: if codec == "hevc" {
            "hevc".into()
        } else {
            s.codec.clone()
        },
        ..s.clone()
    };
    let found = attempts(&open, codec, target, NAMES.get_or_init(encoders)).ok()?;
    found.list.first().map(|e| e.name)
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

/// VideoToolbox's quality scale can spend more bits after downscaling. Reserve
/// room for sound and the container, and keep preset rates below the input rate.
fn apple_rate(s: &Settings, area: f64, fps: f64, hevc: bool, source: f64, sound: f64) -> Option<u32> {
    if s.explicit_quality || source <= 0. {
        return None;
    }
    let (factor, share) = match s.preset.as_str() {
        "high" => (1.7, 0.90),
        "balanced" => (1.55, 0.72),
        "small" | "maximum" | "messaging" | "email" | "web" => (1., 0.45),
        _ => return None,
    };
    let available = source - sound;
    // At very low rates the hardware's bitrate floor can itself exceed the
    // source. Keep constant quality on static slides and tiny thumbnails.
    if available < 100. {
        return None;
    }
    let estimated = rate_for(s.quality.unwrap_or(23), area, fps, hevc, 0.);
    Some((estimated as f64 * factor).min(available * share).max(1.) as u32)
}

fn shape(s: &Settings) -> Option<(f64, f64)> {
    match s.crop.as_str() {
        "portrait" => Some((9., 16.)),
        "landscape" => Some((16., 9.)),
        "square" => Some((1., 1.)),
        _ => None,
    }
}

/// The whole picture on a canvas of another shape. Its short side stays as long as that of the picture.
fn canvas((a, b): (f64, f64), w: f64, h: f64) -> (f64, f64) {
    let unit = w.min(h) / a.min(b);
    (a * unit, b * unit)
}

/// The size of the picture after turning, cropping and fitting it.
fn frame(s: &Settings, width: f64, height: f64) -> (f64, f64) {
    let (mut w, mut h) = match s.rotation.as_str() {
        "right" | "left" => (height, width),
        _ => (width, height),
    };
    if let Some((a, b)) = shape(s) {
        (w, h) = if matches!(s.fit.as_str(), "blur" | "bars") {
            canvas((a, b), w, h)
        } else {
            (w.min(h * a / b), h.min(w * b / a))
        };
    }
    match s.height.map(f64::from).filter(|&max| max < h) {
        Some(max) => (w * max / h, max),
        None => (w, h),
    }
}

fn even(v: f64) -> u32 {
    ((v / 2.).round() as u32 * 2).max(2)
}

fn execute(cmd: Command, phase: &str, seconds: f64, progress: &Progress<'_>) -> Result<bool> {
    follow(cmd, phase, seconds, progress).map(|r| r.0)
}

/// Also gives what the engine says about the file, which measuring needs.
fn capture(mut cmd: Command, phase: &str, seconds: f64, progress: &Progress<'_>) -> Result<(bool, String)> {
    cmd.args(["-v", "info"]).stderr(Stdio::piped());
    follow(cmd, phase, seconds, progress)
}

fn follow(mut cmd: Command, phase: &str, seconds: f64, progress: &Progress<'_>) -> Result<(bool, String)> {
    progress(phase, 0, None);
    let mut child = cmd.stdout(Stdio::piped()).spawn()?;
    let output = child.stdout.take().ok_or(FfError::WorkerCrashed)?;
    let said = child.stderr.take().map(|e| {
        std::thread::spawn(move || {
            let mut b = Vec::new();
            let _ = e.take(8 << 20).read_to_end(&mut b);
            String::from_utf8_lossy(&b).into_owned()
        })
    });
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
    let fine = child.wait()?.success();
    Ok((fine, said.and_then(|t| t.join().ok()).unwrap_or_default()))
}

fn ffmpeg() -> Result<Command> {
    let mut cmd = engine("ffmpeg")?;
    cmd.args(["-nostdin", "-nostats", "-xerror", "-progress", "pipe:1"]);
    Ok(cmd)
}

/// Maps tracks as they are. A sound that the container can't hold is converted on the way.
fn map_copies(cmd: &mut Command, target: &Container, list: &[Choice]) {
    map_from(cmd, target, list, 0);
}

/// The same with everything but the picture read from another input of the same file.
fn map_from(cmd: &mut Command, target: &Container, list: &[Choice], rest: usize) {
    for (n, c) in list.iter().filter(|c| c.deal != Deal::Lose).enumerate() {
        let input = if c.track.kind == Kind::Video { 0 } else { rest };
        cmd.arg("-map").arg(format!("{input}:{}", c.track.index));
        track_options(cmd, target, n, c);
    }
}

/// How one mapped track is written when the picture is copied.
fn track_options(cmd: &mut Command, target: &Container, n: usize, c: &Choice) {
    name_language(cmd, target, &n.to_string(), &c.track.language);
    cmd.arg(format!("-c:{n}"))
        .arg(if c.deal == Deal::Copy { "copy" } else { &c.to });
    if c.deal == Deal::Convert && c.track.kind == Kind::Audio && !target.audio.starts_with("pcm") {
        cmd.arg(format!("-b:{n}")).arg("192k");
    }
    if c.track.kind == Kind::Cover {
        cmd.arg(format!("-disposition:{n}")).arg("attached_pic");
    }
    // Apple's players show HEVC only under this name.
    if c.track.codec == "hevc" && matches!(target.mux, "mp4" | "mov") {
        cmd.arg(format!("-tag:{n}")).arg("hvc1");
    }
}

/// QuickTime knows a language by one name only, and forgets a track that uses the other.
fn name_language(cmd: &mut Command, target: &Container, track: &str, language: &str) {
    const NAMES: [(&str, &str); 20] = [
        ("deu", "ger"),
        ("nld", "dut"),
        ("ell", "gre"),
        ("isl", "ice"),
        ("zho", "chi"),
        ("sqi", "alb"),
        ("fas", "per"),
        ("hye", "arm"),
        ("kat", "geo"),
        ("mkd", "mac"),
        ("bod", "tib"),
        ("mya", "bur"),
        ("msa", "may"),
        ("cym", "wel"),
        ("eus", "baq"),
        ("fre", "fra"),
        ("cze", "ces"),
        ("rum", "ron"),
        ("slo", "slk"),
        ("swe", "sve"),
    ];
    if let Some((_, name)) = NAMES.iter().find(|(l, _)| target.mux == "mov" && *l == language) {
        cmd.arg(format!("-metadata:s:{track}")).arg(format!("language={name}"));
    }
}

fn finish(cmd: &mut Command, target: &Container, to: &Path) {
    if matches!(target.mux, "mp4" | "mov" | "ipod") {
        cmd.args(["-movflags", "+faststart"]);
    }
    if target.mux == "mp3" {
        cmd.args(["-id3v2_version", "3"]);
    }
    cmd.args(["-fflags", "+bitexact", "-n", "-f", target.mux]).arg(to);
}

/// A further file the engine reads: one a person chose, or one made here of a known kind.
struct Feed {
    options: Vec<String>,
    path: PathBuf,
    own: Option<&'static str>,
}

/// Several clips that follow each other.
struct Join {
    /// The clips, and the filters that make one picture and one sound of them.
    feeds: Vec<Feed>,
    graph: String,
}

struct Plan<'a> {
    source: &'a Source,
    file: &'a Path,
    settings: &'a Settings,
    target: &'a Container,
    choices: &'a [Choice],
    kept: cut::Kept,
    speed: f64,
    seconds: f64,
    /// The tracks of the result.
    sounds: usize,
    texts: usize,
    rate: Option<u32>,
    /// The highest picture, if there is a limit.
    height: Option<u32>,
    audio_rate: u32,
    join: Option<Join>,
    feeds: Vec<Feed>,
    /// Which of the feeds these are.
    layers: Vec<(usize, &'static str)>,
    backdrop: Option<usize>,
    sound: Option<usize>,
    captions: Vec<(usize, String)>,
    chapters: Option<usize>,
    cover: Option<usize>,
    key: String,
    forgiving: bool,
    /// What the first look at the loudness found, for each track.
    loudness: Vec<Option<String>>,
    progress: &'a Progress<'a>,
}

impl Plan<'_> {
    fn standard(&self) -> bool {
        self.source.hdr && self.settings.hdr == "standard"
    }
    fn deep(&self) -> bool {
        self.source.hdr && !self.standard() && self.target.mux != "gif"
    }

    /// Everything that happens to the picture, from the pad of the source to one called `v`.
    fn picture(&self, encoder: &str) -> String {
        let s = self.settings;
        let g = String::from(if self.join.is_some() { "[jv]" } else { "[0:V:0]" });
        let mut steps = self.kept.video();
        if self.standard() {
            steps.push(STANDARD.into());
        }
        if !self.key.is_empty() {
            // Pictures with oblong pixels are made square first, so a new background fits.
            steps.push("scale=trunc(iw*sar/2)*2:trunc(ih/2)*2,setsar=1".into());
            let cut = format!(
                "chromakey={}:{}:{},despill=type={}:mix=0.5:expand=0",
                self.key,
                s.key_strength.unwrap_or(0.12),
                s.key_softness.unwrap_or(0.06),
                key::spill(&self.key)
            );
            if let Some(n) = self.backdrop {
                let (w, h) = (even(self.source.width as f64), even(self.source.height as f64));
                let moving = self.feeds[n - self.first_feed()].own.is_none();
                let end = if moving { ":shortest=1" } else { "" };
                steps.push(format!(
                    "split[k0][k1];[k1]{cut}[k2];[{n}:v:0]scale={w}:{h}:force_original_aspect_ratio=increase,crop={w}:{h},setsar=1[k3];[k0][k3]overlay=0:0{end}[k4];[k4][k2]overlay=0:0"
                ));
            } else {
                steps.push(cut);
            }
        }
        match s.rotation.as_str() {
            "right" => steps.push("transpose=clock".to_string()),
            "left" => steps.push("transpose=cclock".to_string()),
            "half" => steps.push("hflip,vflip".to_string()),
            _ => {}
        }
        if s.flip_horizontal {
            steps.push("hflip".into());
        }
        if s.flip_vertical {
            steps.push("vflip".into());
        }
        if let Some((a, b)) = shape(s) {
            let turned = matches!(s.rotation.as_str(), "right" | "left");
            let (w, h) = (self.source.width as f64, self.source.height as f64);
            let (w, h) = canvas((a, b), if turned { h } else { w }, if turned { w } else { h });
            let (w, h) = (even(w), even(h));
            let inside = format!("scale={w}:{h}:force_original_aspect_ratio=decrease:force_divisible_by=2,setsar=1");
            match s.fit.as_str() {
                // The blur is made small and enlarged, which looks the same and takes a fraction of the time.
                "blur" => steps.push(format!(
                    "scale=trunc(iw*sar/2)*2:ih,setsar=1,split[f0][f1];[f0]scale={}:{}:force_original_aspect_ratio=increase,crop={}:{},gblur=sigma=8,scale={w}:{h},setsar=1[f2];[f1]{inside}[f3];[f2][f3]overlay=(W-w)/2:(H-h)/2",
                    even(w as f64 / 8.), even(h as f64 / 8.), even(w as f64 / 8.), even(h as f64 / 8.)
                )),
                "bars" => steps.push(format!(
                    "scale=trunc(iw*sar/2)*2:ih,setsar=1,{inside},pad={w}:{h}:(ow-iw)/2:(oh-ih)/2"
                )),
                // Centre crop in display space, accounting for non-square sample pixels.
                _ => steps.push(format!(
                    r"crop=trunc(min(iw\,ih*({a}/{b})/sar)/2)*2:trunc(min(ih\,iw*sar/({a}/{b}))/2)*2"
                )),
            }
        }
        if let Some(speed) = s.speed {
            steps.push(format!("settb=AVTB,setpts=PTS/{speed}"));
            if s.fps.is_none() && self.source.fps > 0. && steady(encoder) {
                steps.push(format!("fps={}", (self.source.fps * speed).min(120.)));
            }
        }
        if let Some(height) = self.height {
            // Preserve aspect ratio, never upscale, and stay compatible with 4:2:0.
            steps.push(format!("scale=-2:trunc(min(ih\\,{height})/2)*2"));
        } else if encoder != "gif" {
            // Animated GIFs and phone captures can have odd dimensions. Extend
            // by at most one pixel for 4:2:0 encoders instead of cropping.
            steps.push("pad=ceil(iw/2)*2:ceil(ih/2)*2".into());
        }
        if let Some(fps) = s.fps {
            steps.push(format!("fps={fps}"));
        }
        for (i, (n, at)) in self.layers.iter().enumerate() {
            steps.push(format!("null[l{i}];[l{i}][{n}:v:0]overlay={at}"));
        }
        if encoder == "gif" {
            steps.push("split[a][b];[a]palettegen=stats_mode=single[p];[b][p]paletteuse=new=1".into());
        }
        if steps.is_empty() {
            steps.push("null".into());
        }
        g + &steps.join(",") + "[v]"
    }

    /// Whether the picture depends on nothing but the source, so it can be made again for comparing.
    fn alone(&self) -> bool {
        self.layers.is_empty() && self.join.is_none()
    }

    /// The number of the first file that isn't a clip.
    fn first_feed(&self) -> usize {
        self.join.as_ref().map_or(1, |j| j.feeds.len())
    }

    /// Whether the picture can be copied unchanged while only sound is processed.
    fn copying_picture(&self) -> bool {
        !self.settings.copies()
            && self
                .choices
                .iter()
                .any(|c| c.track.kind == Kind::Video && c.deal == Deal::Copy)
    }

    fn converted(&self) -> impl Iterator<Item = &Choice> {
        self.choices
            .iter()
            .filter(|c| c.track.kind == Kind::Audio && c.deal == Deal::Convert)
    }

    /// The sound of one track of the result, from the source to a pad called `a0`, `a1` and so on.
    fn track(&self, n: usize, measure: bool) -> String {
        let s = self.settings;
        let own = self.converted().nth(n);
        let from = match own {
            Some(_) if self.join.is_some() => "[ja]".into(),
            Some(c) => format!("[0:{}]", c.track.index),
            None => String::new(),
        };
        let mut steps = Vec::new();
        if self.forgiving {
            steps.push("aresample=async=1000:first_pts=0".into());
        }
        steps.extend(self.kept.audio(n));
        if let Some(speed) = s.speed {
            // The filter keeps the pitch from 0.5 to 2. Every stage may move a sound by some milliseconds,
            // so a second one is only added beyond that.
            // It keeps the first moment in place and brings later ones up to 21 ms of the source forward.
            // Half of that as a delay leaves the sound equally close to the picture everywhere.
            let late = format!("adelay=delays={}:all=1", (10. / speed).round());
            steps.push(if (0.5..=2.).contains(&speed) {
                format!("atempo={speed},{late}")
            } else {
                let stage = speed.sqrt();
                format!("atempo={stage},atempo={stage},{late}")
            });
        }
        let mut g = from;
        let added = self
            .sound
            .filter(|_| if s.sound == "add" { own.is_none() } else { n == 0 });
        if let Some(feed) = added {
            let volume = |v: Option<f64>| format!("volume={}", v.unwrap_or(1.));
            let late = (s.sound_start * 1000.) as u64;
            let music = format!(
                "[{feed}:a:0]{},adelay=delays={late}:all=1,apad,atrim=end={:.6}",
                volume(s.sound_volume),
                self.seconds
            );
            if own.is_some() {
                steps.push(volume(s.original_volume));
                g += &steps.join(",");
                g += &format!("[o{n}];{music}[m{n}];[o{n}][m{n}]amix=inputs=2:duration=first:normalize=0,alimiter=limit=0.95:level=0");
            } else {
                g += &music;
            }
            steps.clear();
            steps.push(String::new());
        }
        match s.channel_mode.as_str() {
            "left" => steps.push("pan=mono|c0=c0".into()),
            "right" => steps.push("pan=mono|c0=c1".into()),
            "swap" => steps.push("pan=stereo|c0=c1|c1=c0".into()),
            "mono" => steps.push("aformat=channel_layouts=mono".into()),
            _ => {}
        }
        if s.denoise {
            steps.push("afftdn".into());
        }
        if s.fade_in > 0. {
            steps.push(format!("afade=t=in:d={}", s.fade_in));
        }
        if s.fade_out > 0. && s.preview.is_none() {
            let d = s.fade_out.min(self.seconds);
            steps.push(format!("afade=t=out:st={:.6}:d={d:.6}", self.seconds - d));
        }
        if s.normalize {
            let aim = format!("loudnorm=I={}:TP=-1.5", s.loudness.unwrap_or(-16.));
            if measure {
                // Told to change nothing, the filter reports the exact loudness of what passes through.
                // Without this it measures on its way, which is off by up to 1 LU for sound that swells.
                steps.push(
                    "loudnorm=I=-16:TP=0:LRA=50:measured_I=-16:measured_TP=-90:measured_LRA=1:measured_thresh=-69:linear=true:print_format=json".into(),
                );
            } else if let Some(found) = self.loudness.get(n).and_then(Option::as_ref) {
                steps.push(format!("{aim}:{found}"));
            }
        }
        if steps.is_empty() {
            steps.push("anull".into());
        }
        g + &steps.join(",") + &format!("[a{n}]")
    }

    /// Listens to the whole sound once, so the second pass can raise or lower it as one and keep its dynamics.
    fn listen(&self, n: usize) -> Result<Option<String>> {
        let mut cmd = ffmpeg()?;
        self.feed(&mut cmd)?;
        cmd.arg("-filter_complex").arg(self.graph(None, &[self.track(n, true)]));
        cmd.args(["-map", &format!("[a{n}]"), "-f", "null", "-"]);
        let (fine, said) = capture(cmd, "listening", self.seconds, self.progress)?;
        let damage = || FfError::damaged("the loudness could not be measured");
        if !fine {
            return Err(damage());
        }
        let from = said.rfind('{').ok_or_else(damage)?;
        let to = said.rfind('}').filter(|t| *t > from).ok_or_else(damage)?;
        let found: Value = serde_json::from_str(&said[from..=to]).map_err(|_| damage())?;
        let number = |key: &str| {
            found[key]
                .as_str()
                .and_then(|v| v.parse::<f64>().ok())
                .filter(|v| v.is_finite())
        };
        let all = ["output_i", "output_tp", "output_lra", "output_thresh"].map(number);
        // Silence has no loudness, and stays silence.
        let [Some(i), Some(peak), Some(range), Some(floor)] = all else {
            return Ok(None);
        };
        if i < -69. {
            return Ok(None);
        }
        Ok(Some(format!(
            "LRA={:.1}:measured_I={i}:measured_TP={peak}:measured_LRA={range}:measured_thresh={floor}:linear=true",
            (range + 1.).clamp(11., 50.)
        )))
    }

    fn graph(&self, picture: Option<String>, tracks: &[String]) -> String {
        let join = self.join.as_ref().map(|j| j.graph.clone());
        join.into_iter()
            .chain(picture)
            .chain(tracks.iter().cloned())
            .collect::<Vec<_>>()
            .join(";")
    }

    /// All files the engine reads, in the order the filters count them.
    fn feed(&self, cmd: &mut Command) -> Result<()> {
        let add = |cmd: &mut Command, f: &Feed| {
            cmd.args(&f.options);
            match f.own {
                Some(kind) => own_input(cmd, &f.path, kind),
                None => local_input(cmd, &f.path)?,
            }
            Ok::<_, FfError>(())
        };
        if let Some(j) = &self.join {
            for f in &j.feeds {
                add(cmd, f)?;
            }
        } else {
            let (from, to) = (self.kept.start(), self.kept.end());
            if from > 0. {
                cmd.arg("-ss").arg(format!("{from:.6}"));
            }
            // Trim in source time before changing playback speed.
            if to > from && (to < self.source.duration || self.kept.0.len() > 1) {
                cmd.arg("-t").arg(format!("{:.6}", to - from));
            }
            if self.source.alpha && !self.settings.copies() && !self.copying_picture() && self.source.codec() == "vp9" {
                cmd.args(["-c:v", "libvpx-vp9"]);
            }
            if self.forgiving {
                cmd.args(mend::PATIENCE);
            }
            local_input(cmd, &self.source.path)?;
        }
        for f in &self.feeds {
            add(cmd, f)?;
        }
        Ok(())
    }

    fn video_options(&self, cmd: &mut Command, choice: Encoder) {
        let encoder = choice.name;
        let s = self.settings;
        let drawn = !matches!(encoder, "gif" | "mpeg2video" | "mpeg4") && self.target.mux != "avi";
        let retimed = s.speed.is_some() && !steady(encoder);
        if s.fps.is_none() && drawn && (self.source.variable || self.kept.0.len() > 1 || retimed) {
            // Every picture keeps its own moment instead of moving to the nearest even step.
            cmd.args(["-fps_mode:v", "vfr", "-enc_time_base:v", "1:60000"]);
        }
        cmd.args(["-c:v", encoder, "-threads:v", "2"]);
        if encoder == "gif" {
            return;
        }
        let clear = s.backdrop == "clear" && !self.key.is_empty();
        // Players on phones and televisions only show the first way of storing colours.
        cmd.args([
            "-pix_fmt",
            match (clear, encoder) {
                (true, "prores_ks") => "yuva444p10le",
                (true, _) => "yuva420p",
                _ if self.deep() => "yuv420p10le",
                _ => "yuv420p",
            },
        ]);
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
            "prores_ks" => {
                cmd.args(["-profile:v", "4444", "-alpha_bits", "16"]);
                return;
            }
            _ if steady(encoder) => {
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
            if clear {
                // Hidden frames would lose their transparency.
                cmd.args(["-auto-alt-ref", "0"]);
            }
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
                let (w, h) = frame(s, self.source.width as f64, self.source.height as f64);
                if let Some(rate) = apple_rate(
                    s,
                    w * h,
                    s.fps.unwrap_or(self.source.fps),
                    e.starts_with("hevc"),
                    self.source.kbps(),
                    self.audio_rate as f64 * self.sounds as f64,
                ) {
                    cmd.arg("-b:v").arg(format!("{rate}k"));
                } else {
                    cmd.arg("-q:v").arg((100 - crf).to_string());
                }
            }
            e if steady(e) => {
                let (w, h) = frame(s, self.source.width as f64, self.source.height as f64);
                let fps = s.fps.unwrap_or(self.source.fps);
                let rate = rate_for(crf, w * h, fps, e.starts_with("hevc"), self.source.kbps());
                cmd.arg("-b:v").arg(format!("{rate}k"));
            }
            _ => {
                cmd.arg("-crf").arg(crf.to_string());
            }
        }
    }

    fn audio_options(&self, cmd: &mut Command) {
        let s = self.settings;
        let deep = match s.bits {
            Some(b) => b == 24,
            None => self.converted().next().is_some_and(|c| c.track.bits >= 24),
        };
        let kbps = self.audio_rate;
        let variable = s.rate_mode == "variable" && s.max_bytes.is_none();
        let codec = match self.target.audio {
            "pcm_s16le" if deep => "pcm_s24le",
            "pcm_s16be" if deep => "pcm_s24be",
            c => c,
        };
        cmd.args(["-c:a", codec]);
        match codec {
            "flac" if deep => {
                cmd.args(["-sample_fmt:a", "s32", "-bits_per_raw_sample:a", "24"]);
            }
            "flac" => {
                cmd.args(["-sample_fmt:a", "s16"]);
            }
            "pcm_s16le" | "pcm_s16be" | "pcm_s24le" | "pcm_s24be" => {}
            // The quality whose usual bitrate comes closest.
            "libmp3lame" if variable => {
                let usual = [245, 225, 190, 175, 165, 130, 115, 100, 85, 65];
                let q = (0..10u32)
                    .min_by_key(|&q| kbps.abs_diff(usual[q as usize]))
                    .unwrap_or(4);
                cmd.arg("-q:a").arg(q.to_string());
            }
            "libvorbis" if variable => {
                cmd.arg("-q:a").arg((kbps as f64 / 32.).clamp(0., 10.).to_string());
            }
            _ => {
                cmd.arg("-b:a").arg(format!("{kbps}k"));
                if codec == "libopus" && s.rate_mode == "constant" {
                    cmd.args(["-vbr", "off"]);
                }
            }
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
        let mut cmd = if self.forgiving { mend::patient()? } else { ffmpeg()? };
        cmd.current_dir(
            self.file
                .parent()
                .ok_or_else(|| FfError::invalid("missing output folder"))?,
        );
        self.feed(&mut cmd)?;
        if s.strip_metadata {
            cmd.args(["-map_metadata", "-1", "-map_metadata:s", "-1"]);
        } else if self.join.is_some() {
            cmd.args(["-map_metadata", "0"]);
        }
        match self.chapters {
            Some(n) => cmd.arg("-map_chapters").arg(n.to_string()),
            None if s.strip_metadata || self.join.is_some() || self.kept.0.len() > 1 || s.speed.is_some() => {
                cmd.args(["-map_chapters", "-1"])
            }
            None => &mut cmd,
        };
        for (key, value) in [("title", &s.title), ("artist", &s.artist), ("album", &s.album)] {
            if !value.trim().is_empty() {
                cmd.arg("-metadata").arg(format!("{key}={value}"));
            }
        }
        // Adding a new track does not change any already present.
        let keep_text = s.captions == "add" && !s.retimed();
        if s.copies() {
            if self.captions.is_empty() {
                map_copies(&mut cmd, self.target, self.choices);
            } else {
                let mut n = 0;
                for c in self
                    .choices
                    .iter()
                    .filter(|c| c.deal != Deal::Lose && (keep_text || c.track.kind != Kind::Text))
                {
                    cmd.arg("-map").arg(format!("0:{}", c.track.index));
                    track_options(&mut cmd, self.target, n, c);
                    n += 1;
                }
                for (feed, language) in &self.captions {
                    let codec = match self.target.mux {
                        "mp4" | "mov" => "mov_text",
                        "webm" => "webvtt",
                        _ => "subrip",
                    };
                    cmd.arg("-map")
                        .arg(format!("{feed}:s:0"))
                        .arg(format!("-c:{n}"))
                        .arg(codec);
                    if !language.is_empty() {
                        cmd.arg(format!("-metadata:s:{n}")).arg(format!("language={language}"));
                        name_language(&mut cmd, self.target, &n.to_string(), language);
                    }
                    n += 1;
                }
            }
            finish(&mut cmd, self.target, self.file);
            return execute(cmd, "encoding", self.seconds, self.progress);
        }
        let film = !self.target.video.is_empty();
        let first = pass == Some(1);
        let copy_picture = self.copying_picture();
        let tracks: Vec<String> = if first {
            vec![]
        } else {
            (0..self.sounds).map(|n| self.track(n, false)).collect()
        };
        let graph = self.graph((film && !copy_picture).then(|| self.picture(encoder.name)), &tracks);
        if !graph.is_empty() {
            cmd.arg("-filter_complex").arg(graph);
        }
        if film {
            if copy_picture {
                let copied = self
                    .choices
                    .iter()
                    .find(|c| c.track.kind == Kind::Video && c.deal == Deal::Copy);
                let index = copied.map_or(0, |c| c.track.index);
                cmd.arg("-map").arg(format!("0:{index}"));
                cmd.args(["-c:v", "copy"]);
                // Apple's players show HEVC only under this name.
                if copied.is_some_and(|c| c.track.codec == "hevc") && matches!(self.target.mux, "mp4" | "mov") {
                    cmd.args(["-tag:v", "hvc1"]);
                }
                if !s.strip_metadata && self.join.is_none() {
                    cmd.args(["-map_metadata:s:v:0", "0:s:V:0"]);
                }
            } else {
                cmd.args(["-map", "[v]"]);
                if !s.strip_metadata && self.join.is_none() {
                    cmd.args(["-map_metadata:s:v:0", "0:s:V:0"]);
                }
                self.video_options(&mut cmd, encoder);
            }
        }
        if let Some(n) = pass {
            cmd.arg("-pass").arg(n.to_string()).args(["-passlogfile", "media-pass"]);
            if first {
                cmd.args(["-an", "-sn", "-f", "null", "-"]);
                return execute(cmd, "firstPass", self.seconds, self.progress);
            }
        }
        for n in 0..self.sounds {
            cmd.arg("-map").arg(format!("[a{n}]"));
            if let Some(c) = self
                .converted()
                .nth(n)
                .filter(|_| !s.strip_metadata && self.join.is_none())
            {
                cmd.arg(format!("-map_metadata:s:a:{n}"))
                    .arg(format!("0:s:{}", c.track.index));
                name_language(&mut cmd, self.target, &format!("a:{n}"), &c.track.language);
            }
        }
        if self.sounds > 0 {
            self.audio_options(&mut cmd);
        }
        let mut n = 0;
        for c in self
            .choices
            .iter()
            .filter(|c| c.track.kind == Kind::Text && c.deal != Deal::Lose)
        {
            if self.captions.is_empty() || keep_text {
                cmd.arg("-map").arg(format!("0:{}", c.track.index));
                let codec = if c.deal == Deal::Copy { "copy" } else { &c.to };
                cmd.arg(format!("-c:s:{n}")).arg(codec);
                name_language(&mut cmd, self.target, &format!("s:{n}"), &c.track.language);
                n += 1;
            }
        }
        for (feed, language) in &self.captions {
            let codec = match self.target.mux {
                "mp4" | "mov" => "mov_text",
                "webm" => "webvtt",
                _ => "subrip",
            };
            cmd.arg("-map")
                .arg(format!("{feed}:s:0"))
                .arg(format!("-c:s:{n}"))
                .arg(codec);
            if !language.is_empty() {
                cmd.arg(format!("-metadata:s:s:{n}"))
                    .arg(format!("language={language}"));
                name_language(&mut cmd, self.target, &format!("s:{n}"), language);
            }
            n += 1;
        }
        if !film {
            let old = self
                .choices
                .iter()
                .find(|c| c.track.kind == Kind::Cover && c.deal == Deal::Copy);
            let from = self
                .cover
                .map(|n| format!("{n}:v:0"))
                .or(old.map(|c| format!("0:{}", c.track.index)));
            if let Some(from) = from {
                cmd.args(["-map", &from, "-c:v", "copy", "-disposition:v:0", "attached_pic"]);
                cmd.args(["-metadata:s:v:0", "comment=Cover (front)"]);
            }
        }
        finish(&mut cmd, self.target, self.file);
        execute(cmd, "encoding", self.seconds, self.progress)
    }

    fn verify(&self) -> Result<Source> {
        let slack = 0.5_f64.max(self.seconds * 0.01);
        let seconds = if self.forgiving { 0. } else { self.seconds };
        verify(
            self.file,
            self.target,
            (self.sounds, self.texts),
            (seconds, slack),
            self.progress,
        )
    }
}

fn made_height(plan: &Plan<'_>) -> u32 {
    let s = Settings {
        height: plan.height,
        ..plan.settings.clone()
    };
    frame(&s, plan.source.width as f64, plan.source.height as f64).1 as u32
}

/// Encoders that plan their bits by the frame rate, and lose their way without a steady one.
fn steady(encoder: &str) -> bool {
    encoder == "libopenh264" || encoder.ends_with("_videotoolbox") || encoder.ends_with("_mf")
}

/// Opens a result again, compares it with what was asked for, and plays it from start to end.
fn verify(
    file: &Path,
    target: &Container,
    (sounds, texts): (usize, usize),
    (seconds, slack): (f64, f64),
    progress: &Progress<'_>,
) -> Result<Source> {
    progress("verifying", 0, None);
    let made = Source::read(file).map_err(|_| FfError::verify("could not reopen the encoded media"))?;
    let film = !target.video.is_empty();
    if made.count(Kind::Audio) != sounds
        || made.count(Kind::Text) != texts
        || (film && made.width == 0)
        || (seconds > 0. && (seconds - made.duration).abs() > slack)
    {
        return Err(FfError::verify("output duration or track count changed unexpectedly"));
    }
    // Decode the entire result into a null sink, including all audio tracks. A picture that
    // can't be decoded is at least read from start to end.
    let mut cmd = ffmpeg()?;
    local_input(&mut cmd, file)?;
    cmd.args(["-map", "0:V?", "-map", "0:a?"]);
    if film && !readable(made.codec()) {
        cmd.args(["-c:v", "copy"]);
    }
    cmd.args(["-enc_time_base", "demux", "-f", "null", "-"]);
    if !execute(cmd, "verifying", made.duration, progress)? {
        return Err(FfError::verify("the encoded media failed the playback check"));
    }
    Ok(made)
}

/// One result of one request.
struct Order<'a> {
    source: &'a Source,
    join: Option<Join>,
    extra: Option<&'a Input>,
    settings: Settings,
    /// Which numbers the person gave, since a size limit may only change the others.
    fixed_height: bool,
    fixed_sound: bool,
    target: &'a Container,
    /// Reads past damage instead of stopping at it.
    forgiving: bool,
    out: &'a Path,
    number: usize,
    part: String,
}

/// Never materialise the input or output in the worker's address space. The
/// queue supplies a private staging directory, including for two-pass logs.
pub fn run(work: &Work, format: &str, settings: &Value, progress: &Progress<'_>) -> Result<Vec<Produced>> {
    let value = settings;
    let s = parse(value)?;
    let Some(input) = work.inputs.first() else {
        return Err(FfError::invalid("add a file"));
    };
    if work.out.join("000000").try_exists()? {
        return Err(FfError::DestinationExists);
    }
    progress("probing", 0, None);
    if s.task == "repair" {
        return mend::repair(input, format, &work.out, progress).map(|p| vec![p]);
    }
    let source = Source::read(&input.path)?;
    let wants = s.picture || !s.sound.is_empty() || s.backdrop == "file" || {
        matches!(s.captions.as_str(), "burn" | "add") && s.caption_track.is_none()
    };
    let extra = work.inputs.get(1).filter(|_| wants);
    if wants && extra.is_none() {
        return Err(FfError::invalid("choose the second file as well"));
    }
    match s.task.as_str() {
        "stills" | "sheet" => return draw::stills(&source, &s, format, &work.out, progress),
        "captions" => return extract(&source, &s, format, &work.out).map(|p| vec![p]),
        "proxy" => return mend::proxy(&source, &s, &work.out, progress).map(|p| vec![p]),
        "merge" => {}
        _ if work.inputs.len() > 1 + wants as usize => {
            return Err(FfError::invalid("use one source per conversion"));
        }
        _ => {}
    }
    let target = container(format)?;
    let order = |source, settings: Settings, number, part| Order {
        source,
        join: None,
        extra,
        fixed_height: given(value, "height"),
        fixed_sound: given(value, "audioKbps"),
        forgiving: false,
        settings,
        target: &target,
        out: &work.out,
        number,
        part,
    };
    match s.task.as_str() {
        "split" => split(&source, &s, &target, &work.out, progress, |s, n, part| {
            make(order(&source, s, n, part), progress)
        }),
        "merge" => {
            let (whole, join) = merge(work, source, &s, &target, progress)?;
            match join {
                None => Ok(vec![produced(
                    &work.out.join("000000"),
                    &target,
                    String::new(),
                    vec![],
                    &whole,
                )?]),
                join => {
                    let o = order(&whole, s, 0, String::new());
                    make(Order { join, ..o }, progress).map(|p| vec![p])
                }
            }
        }
        _ => make(order(&source, s, 0, String::new()), progress).map(|p| vec![p]),
    }
}

fn given(settings: &Value, key: &str) -> bool {
    settings.get(key).is_some_and(|v| !v.is_null())
}

fn produced(file: &Path, target: &Container, part: String, warnings: Vec<Warning>, made: &Source) -> Result<Produced> {
    let film = !target.video.is_empty();
    Ok(Produced {
        file: file.to_path_buf(),
        ext: target.ext.into(),
        part,
        page: None,
        facts: OutputFacts {
            width: film.then_some(made.width as u32),
            height: film.then_some(made.height as u32),
            bytes: file.metadata()?.len(),
            warnings,
            ..Default::default()
        },
    })
}

/// Says what can't be done before any work begins.
fn check(source: &Source, s: &Settings, target: &Container, list: &[Choice]) -> Result<()> {
    let film = !target.video.is_empty();
    let gif = target.mux == "gif";
    if gif && (s.max_bytes.is_some() || s.bitrate_kbps.is_some() || !matches!(s.codec.as_str(), "" | "auto")) {
        return Err(FfError::invalid(
            "choose a frame rate and height for animated GIF output",
        ));
    }
    if matches!(target.ext, "flac" | "wav" | "aiff") && (s.max_bytes.is_some() || s.bitrate_kbps.is_some()) {
        return Err(FfError::invalid(
            "choose a lossy audio format to set a bitrate or target",
        ));
    }
    if film && source.count(Kind::Video) == 0 {
        return Err(FfError::invalid("choose a source with a video track"));
    }
    if film && (source.width == 0 || source.height == 0) {
        return Err(FfError::invalid("could not read the video dimensions"));
    }
    if film && s.copies() && !list.iter().any(|c| c.track.kind == Kind::Video && c.deal == Deal::Copy) {
        return Err(FfError::invalid(format!(
            "{} can’t hold {} video as it is. Choose MKV, or another quality",
            target.ext.to_uppercase(),
            title(source.codec())
        )));
    }
    let copy_picture = film && !s.copies() && list.iter().any(|c| c.track.kind == Kind::Video && c.deal == Deal::Copy);
    if film && !s.copies() && !copy_picture && !readable(source.codec()) {
        return Err(unreadable(source));
    }
    if film && source.hdr && !s.copies() && !copy_picture && s.hdr != "standard" && !gif {
        if s.draws() || shape(s).is_some_and(|_| s.fit == "blur") {
            return Err(FfError::invalid("choose standard colours to draw on an HDR video"));
        }
        if !matches!(s.codec.as_str(), "" | "auto" | "av1") || !matches!(target.mux, "mp4" | "matroska" | "webm") {
            return Err(FfError::invalid(
                "HDR is kept as AV1 in MP4, MKV or WebM. Choose one of them, or standard colours",
            ));
        }
    }
    if s.backdrop == "clear" && !s.key.is_empty() && !matches!(target.mux, "webm" | "mov") {
        return Err(FfError::invalid("choose WebM or MOV to keep transparency"));
    }
    if !film
        && s.sound.is_empty()
        && (s.mute || !list.iter().any(|c| c.track.kind == Kind::Audio && c.deal != Deal::Lose))
    {
        return Err(FfError::invalid("choose a source with sound and turn off Mute"));
    }
    if s.picture && !film && !matches!(target.mux, "mp3" | "ipod" | "flac") {
        return Err(FfError::invalid("a cover can be stored in MP3, M4A and FLAC"));
    }
    if s.caption_shift != 0.
        && s.captions.is_empty()
        && !list
            .iter()
            .any(|c| c.track.kind == Kind::Text && c.deal != Deal::Lose && streams::worded(&c.track.codec))
    {
        return Err(FfError::invalid(
            "choose a video and output format with a text subtitle track to move",
        ));
    }
    if s.captions == "add" && !matches!(target.mux, "mp4" | "mov" | "matroska" | "webm") {
        return Err(FfError::invalid("choose MP4, MOV, MKV or WebM to add subtitles"));
    }
    Ok(())
}

fn make(order: Order<'_>, progress: &Progress<'_>) -> Result<Produced> {
    let Order {
        source,
        join,
        extra,
        settings: mut s,
        fixed_height,
        fixed_sound,
        forgiving,
        target,
        out,
        number,
        part,
    } = order;
    let film = !target.video.is_empty();
    streams::prefer_copy(source, &mut s, target);
    let list = streams::choices(source, &s, target);
    check(source, &s, target, &list)?;
    let speed = s.speed.unwrap_or(1.);
    let mut kept = cut::Kept::new(&s, source.duration)?;
    let mut seconds = kept.seconds() / speed;
    let mut warnings: Vec<Warning> = Vec::new();
    let mut lost = |code: &str, why: &[&str]| {
        if list
            .iter()
            .any(|c| c.deal == Deal::Lose && c.track.kind != Kind::Other && why.contains(&c.why))
        {
            warnings.push(Warning::new(code, ""));
        }
    };
    lost("first-audio-track", &["one-sound"]);
    if film && target.mux != "gif" {
        lost("tracks-left-out", &["cannot-hold", "one-picture", "picture-text"]);
    }
    let kept_sounds = list
        .iter()
        .filter(|c| c.track.kind == Kind::Audio && c.deal != Deal::Lose)
        .count();
    let added = !s.sound.is_empty() && target.mux != "gif";
    let sounds = match s.sound.as_str() {
        _ if !added => kept_sounds,
        "add" => kept_sounds + 1,
        _ => kept_sounds.max(1),
    };

    // A size limit is shared out before anything else shrinks the clip to a sample.
    let mut audio_rate = if film {
        s.audio_kbps
    } else {
        s.bitrate_kbps.or(s.audio_kbps)
    }
    .unwrap_or(128);
    let mut rate = s.bitrate_kbps.filter(|_| film);
    if let Some(limit) = s.max_bytes {
        let packets = s.fps.unwrap_or(source.fps * speed) * film as u8 as f64;
        let room = limit - overhead(target.mux, limit, seconds, packets, sounds as u64);
        let total = video_budget(room, seconds, 0, 0)?;
        if film {
            if sounds > 0 && !fixed_sound {
                audio_rate = audio_rate.min((total / 4 / sounds as u32).max(32));
            }
            let kbps = video_budget(room, seconds, sounds as u64, audio_rate)?;
            if !fixed_height && kbps <= 6000 {
                let height = match kbps {
                    0..=250 => 360,
                    251..=650 => 480,
                    651..=1600 => 720,
                    _ => 1080,
                };
                s.height = Some(s.height.unwrap_or(height).min(height));
            }
            // Room that a short clip doesn't need stays empty instead of filling the file to its limit.
            let sized = frame(&s, source.width as f64, source.height as f64);
            let fps = s.fps.unwrap_or(source.fps * speed);
            let fine = rate_for(
                s.quality.unwrap_or(23).saturating_sub(5),
                sized.0 * sized.1,
                fps,
                false,
                0.,
            );
            rate = Some(kbps.min(fine));
        } else {
            audio_rate = total;
        }
    }
    if let Some(length) = s.preview {
        kept = kept.sample(s.preview_at.unwrap_or(s.start), length * speed);
        seconds = kept.seconds() / speed;
    }

    let file = out.join(format!("{number:06}"));
    let mut plan = Plan {
        source,
        file: &file,
        target,
        choices: &list,
        kept,
        speed,
        seconds,
        sounds,
        texts: list
            .iter()
            .filter(|c| c.track.kind == Kind::Text && c.deal != Deal::Lose)
            .count(),
        rate,
        height: s.height,
        audio_rate,
        join,
        feeds: vec![],
        layers: vec![],
        backdrop: None,
        sound: None,
        captions: vec![],
        chapters: None,
        cover: None,
        key: String::new(),
        forgiving,
        loudness: vec![],
        settings: &s,
        progress,
    };
    if !s.copies() {
        plan.prepare(extra, out, &mut warnings)?;
    } else if s.captions == "add" || s.caption_shift != 0. {
        plan.prepare_captions(extra, out, &mut warnings)?;
    }
    let mut smallest = u64::MAX;
    let planned = plan.rate;
    let codec = streams::picture_codec(source, &s, target);
    let copy_picture = !s.copies() && film && list.iter().any(|c| c.track.kind == Kind::Video && c.deal == Deal::Copy);
    let Attempts {
        list: encoders,
        stand_in,
    } = if copy_picture {
        Attempts {
            list: vec![Encoder {
                name: "copy",
                card: false,
            }],
            stand_in: 1,
        }
    } else {
        attempts(&s, codec, target, &encoders())?
    };
    for (index, &encoder) in encoders.iter().enumerate() {
        // A limit that was too small stays the answer; another codec is only for a missing encoder.
        if index >= stand_in && smallest != u64::MAX {
            break;
        }
        // The other encoders plan in one go, and the size is measured again below.
        let two_pass = plan.rate.is_some() && matches!(encoder.name, "libx264" | "libvpx" | "libvpx-vp9");
        for _ in 0..5 {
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
            if let Some(limit) = s.max_bytes.filter(|&n| bytes > n && s.preview.is_none()) {
                let stuck = film && !fixed_height && plan.alone() && bytes as f64 > smallest as f64 * 0.95;
                smallest = smallest.min(bytes);
                fs::remove_file(&file)?;
                if stuck {
                    // The encoder is at its coarsest, so only a smaller picture helps.
                    let now = made_height(&plan);
                    if now > 120 {
                        plan.height = Some((now * 3 / 4).max(120));
                        plan.rate = planned;
                        continue;
                    }
                }
                let adjust = |b: u32| (b as f64 * (limit as f64 / bytes as f64) * 0.93) as u32;
                if let Some(current) = plan.rate {
                    plan.rate = Some(adjust(current).max(1));
                } else {
                    plan.audio_rate = adjust(plan.audio_rate).max(1);
                }
                continue;
            }
            let made = plan.verify()?;
            if s.backdrop == "clear" && !plan.key.is_empty() {
                key::verify(&plan, &made, out)?;
            }
            if !copy_picture && index >= stand_in {
                warnings.push(Warning::new("av1-instead", ""));
            } else if s.hardware && !encoder.card && encoders[0].card {
                warnings.push(Warning::new("card-not-used", ""));
            }
            if film && source.alpha && !s.copies() && plan.key.is_empty() {
                warnings.push(Warning::new("alpha-flattened", ""));
            }
            return produced(&file, target, part, warnings, &made);
        }
    }
    if let Some(max_bytes) = s.max_bytes.filter(|_| smallest != u64::MAX) {
        return Err(FfError::SizeUnreachable {
            max_bytes,
            smallest_bytes: smallest,
            width: source.width as u32,
            height: source.height as u32,
            quality: None,
            dpi: None,
        });
    }
    Err(FfError::invalid(
        "the file couldn’t be written. Choose Automatic as the codec, or another format",
    ))
}

impl Plan<'_> {
    /// Makes or opens the further files the engine reads, and measures the loudness.
    fn prepare(&mut self, extra: Option<&Input>, out: &Path, warnings: &mut Vec<Warning>) -> Result<()> {
        let s = self.settings;
        let film = !self.target.video.is_empty();
        let add = |plan: &mut Self, options: &[&str], path: PathBuf, own| {
            plan.feeds.push(Feed {
                options: options.iter().map(|o| o.to_string()).collect(),
                path,
                own,
            });
            plan.first_feed() + plan.feeds.len() - 1
        };
        let need = || extra.ok_or_else(|| FfError::invalid("choose the second file as well"));
        let (w, h) = (self.source.width as f64, self.source.height as f64);
        if film && !s.key.is_empty() {
            self.key = key::colour(self.source, s, out)?;
            if s.backdrop == "file" {
                let input = need()?;
                let moving = Source::read(&input.path)
                    .ok()
                    .filter(|v| v.width > 0 && v.fps > 0. && v.duration > 0.);
                let n = if let Some(v) = moving {
                    if !readable(v.codec()) {
                        return Err(unreadable(&v));
                    }
                    add(self, &["-stream_loop", "-1"], input.path.clone(), None)
                } else {
                    let file = out.join("backdrop.png");
                    let p = draw::covering(&draw::opened(&input.path)?, even(w), even(h));
                    fs::write(&file, draw::png(&p)?)?;
                    add(self, &[], file, Some("png_pipe"))
                };
                self.backdrop = Some(n);
            } else if s.backdrop != "clear" {
                let file = out.join("backdrop.png");
                fs::write(&file, draw::png(&draw::plain(&s.backdrop_colour, even(w), even(h))?)?)?;
                self.backdrop = Some(add(self, &[], file, Some("png_pipe")));
            }
        }
        let (fw, fh) = frame(s, w, h);
        let size = (even(fw), even(fh));
        if film && (s.picture || !s.text.trim().is_empty()) {
            let top = if s.picture { Some(need()?.path.as_path()) } else { None };
            let file = out.join("mark.png");
            fs::write(&file, draw::png(&draw::mark(s, top, size.0, size.1)?)?)?;
            let n = add(self, &[], file, Some("png_pipe"));
            self.layers.push((n, "(W-w)/2:(H-h)/2"));
        }
        if s.picture && !film {
            let p = draw::opened(&need()?.path)?;
            let p = if p.width().max(p.height()) > 1400 {
                p.resize(1400, 1400, image::imageops::FilterType::Lanczos3)
            } else {
                p
            };
            let file = out.join("cover.jpg");
            image::codecs::jpeg::JpegEncoder::new_with_quality(fs::File::create(&file)?, 90)
                .encode_image(&p.to_rgb8())
                .map_err(|_| FfError::invalid("the cover could not be prepared"))?;
            self.cover = Some(add(self, &[], file, Some("jpeg_pipe")));
        }
        let gif = self.target.mux == "gif";
        if !s.sound.is_empty() && !gif {
            let input = need()?;
            if Source::read(&input.path)?.count(Kind::Audio) == 0 {
                return Err(FfError::invalid("choose a second file with sound"));
            }
            let again: &[&str] = if s.sound_loop { &["-stream_loop", "-1"] } else { &[] };
            self.sound = Some(add(self, again, input.path.clone(), None));
        }

        self.prepare_captions(extra, out, warnings)?;
        let edited = s.retimed() || s.preview.is_some() || s.start > 0. || s.duration.is_some() || self.join.is_some();
        if edited && !s.strip_metadata && !self.source.chapters.is_empty() {
            let list = cut::chapters(self.source, &self.kept, self.speed);
            let file = out.join("chapters.txt");
            cut::write_chapters(&list, &file)?;
            self.chapters = Some(add(self, &[], file, Some("ffmetadata")));
        }
        if s.normalize && !gif {
            for n in 0..self.sounds {
                let found = self.listen(n)?;
                self.loudness.push(found);
            }
        }
        Ok(())
    }

    fn prepare_captions(&mut self, extra: Option<&Input>, out: &Path, warnings: &mut Vec<Warning>) -> Result<()> {
        let s = self.settings;
        let film = !self.target.video.is_empty();
        let add = |plan: &mut Self, options: &[&str], path: PathBuf, own| {
            plan.feeds.push(Feed {
                options: options.iter().map(|o| o.to_string()).collect(),
                path,
                own,
            });
            plan.first_feed() + plan.feeds.len() - 1
        };
        let need = || extra.ok_or_else(|| FfError::invalid("choose the second file as well"));
        let (fw, fh) = frame(s, self.source.width as f64, self.source.height as f64);
        let size = (even(fw), even(fh));
        let (kept, speed) = (self.kept.clone(), self.speed);
        let place = |a: f64, b: f64| kept.place(a, b, speed);
        if film && matches!(s.captions.as_str(), "burn" | "add") {
            let cues = match s.caption_track {
                Some(n) => captions::of_track(self.source, n, out)?,
                None => {
                    let input = need()?;
                    captions::of_file(&input.path, &input.name, out)?
                }
            };
            let cues = captions::moved(&cues, s.caption_shift, place);
            if cues.is_empty() && s.preview.is_none() {
                return Err(FfError::invalid("no subtitle falls into this video at these times"));
            }
            if s.captions == "burn" {
                let list = captions::drawn(&cues, size, self.seconds, out, self.progress)?;
                let n = add(self, &[], list, Some("concat"));
                self.layers.push((n, "0:H-h"));
            } else {
                let file = out.join("added.srt");
                fs::write(&file, captions::write(&cues))?;
                let n = add(self, &[], file, Some("srt"));
                self.captions.push((n, String::new()));
                self.texts += 1;
            }
        }
        // Subtitles that were already there follow removed parts, a new speed and their own shift.
        let shifted = s.caption_shift != 0. && s.captions.is_empty();
        let old: Vec<_> = self
            .choices
            .iter()
            .filter(|c| c.track.kind == Kind::Text && c.deal != Deal::Lose)
            .collect();
        if !old.is_empty() && (s.retimed() || shifted) {
            let mut again = vec![];
            for c in old {
                if !streams::worded(&c.track.codec) {
                    self.texts -= 1;
                    warnings.push(Warning::new("tracks-left-out", ""));
                    continue;
                }
                let cues = captions::of_track(self.source, c.track.nth, out)?;
                let shift = if shifted { s.caption_shift } else { 0. };
                let cues = captions::moved(&cues, shift, place);
                if cues.is_empty() {
                    self.texts -= 1;
                    continue;
                }
                let file = out.join(format!("moved-{}.srt", c.track.nth));
                fs::write(&file, captions::write(&cues))?;
                again.push((add(self, &[], file, Some("srt")), c.track.language.clone()));
            }
            if shifted && again.is_empty() {
                return Err(FfError::invalid("no subtitle falls into this video at these times"));
            }
            again.append(&mut self.captions);
            self.captions = again;
        }
        Ok(())
    }
}

/// The words of a subtitle track, in a file of their own.
fn extract(source: &Source, s: &Settings, format: &str, out: &Path) -> Result<Produced> {
    if source.count(Kind::Text) == 0 {
        return Err(FfError::invalid("this video has no subtitle track"));
    }
    let cues = captions::of_track(source, s.caption_track.unwrap_or(0), out)?;
    let cues = captions::moved(&cues, s.caption_shift, |a, b| vec![(a, b)]);
    if cues.is_empty() {
        return Err(FfError::invalid("this subtitle track is empty"));
    }
    let text = captions::write(&cues);
    let text = match format {
        "srt" => text,
        "vtt" => captions::as_web(&cues),
        _ => return Err(FfError::unsupported("subtitle format")),
    };
    let file = out.join("000000");
    fs::write(&file, &text)?;
    Ok(Produced {
        file,
        ext: format.into(),
        part: String::new(),
        page: None,
        facts: OutputFacts {
            bytes: text.len() as u64,
            ..Default::default()
        },
    })
}

fn split(
    source: &Source,
    s: &Settings,
    target: &Container,
    out: &Path,
    progress: &Progress<'_>,
    make: impl Fn(Settings, usize, String) -> Result<Produced>,
) -> Result<Vec<Produced>> {
    let list = streams::choices(source, s, target);
    check(source, s, target, &list)?;
    let count = |k: Kind| {
        list.iter()
            .filter(|c| c.track.kind == k && c.deal != Deal::Lose)
            .count()
    };
    let snap = s.copies() && !target.video.is_empty();
    let one = |(a, b): (f64, f64), n: usize, name: String| -> Result<Produced> {
        if !s.copies() {
            let mut own = s.clone();
            (own.start, own.duration) = (a, Some(b - a));
            return make(own, n, name);
        }
        let file = out.join(format!("{n:06}"));
        if !cut::copy_part(source, (a, b), target, &list, &file, progress)? {
            return Err(FfError::invalid(
                "the file couldn’t be divided without converting. Choose another quality",
            ));
        }
        let made = verify(
            &file,
            target,
            (count(Kind::Audio), count(Kind::Text)),
            (b - a, 1.5),
            progress,
        )?;
        let notes = if snap {
            vec![Warning::new("cut-at-key-frames", "")]
        } else {
            vec![]
        };
        produced(&file, target, name, notes, &made)
    };
    if s.by != "size" {
        let mut parts = cut::parts(source, s, progress)?;
        if snap {
            cut::snap(source, &mut parts)?;
        }
        return parts
            .into_iter()
            .enumerate()
            .map(|(n, (a, b, name))| one((a, b), n, name))
            .collect();
    }
    let limit = s
        .part_bytes
        .ok_or_else(|| FfError::invalid("enter the largest size of a part"))?;
    let all = cut::Kept::new(s, source.duration)?;
    let (mut at, end) = (all.start(), all.end());
    let mut rate = source.bytes as f64 / source.duration.max(0.001);
    let mut made = Vec::new();
    while end - at > 0.05 {
        if made.len() >= 1000 {
            return Err(FfError::invalid("this would make more than 1,000 files"));
        }
        let mut length = limit as f64 / rate * 0.97;
        let mut smallest = u64::MAX;
        let mut found = None;
        for _ in 0..8 {
            let mut to = (at + length).min(end);
            if snap && to < end {
                to = cut::key_before(source, at + 0.05, to)?;
            }
            let part = one((at, to), made.len(), format!("{:02}", made.len() + 1))?;
            let bytes = part.facts.bytes;
            if bytes <= limit {
                rate = bytes as f64 / (to - at);
                found = Some((part, to));
                break;
            }
            smallest = smallest.min(bytes);
            fs::remove_file(&part.file)?;
            length = (to - at) * limit as f64 / bytes as f64 * 0.95;
        }
        let Some((part, to)) = found else {
            return Err(FfError::SizeUnreachable {
                max_bytes: limit,
                smallest_bytes: smallest,
                width: source.width as u32,
                height: source.height as u32,
                quality: None,
                dpi: None,
            });
        };
        made.push(part);
        at = to;
    }
    if made.len() < 2 {
        return Err(FfError::invalid("the file is already smaller than one part"));
    }
    Ok(made)
}

/// One file after the other. Files made the same way are joined without encoding when the person asks for that.
fn merge(
    work: &Work,
    first: Source,
    s: &Settings,
    target: &Container,
    progress: &Progress<'_>,
) -> Result<(Source, Option<Join>)> {
    if !(2..=100).contains(&work.inputs.len()) {
        return Err(FfError::invalid("choose between 2 and 100 files to join"));
    }
    if !s.cuts.is_empty() || s.start > 0. || s.duration.is_some() {
        return Err(FfError::invalid("join the files first, then trim the result"));
    }
    let film = !target.video.is_empty();
    let mut clips = vec![first];
    for i in &work.inputs[1..] {
        clips.push(Source::read(&i.path)?);
    }
    for (c, i) in clips.iter().zip(&work.inputs) {
        let fine = c.duration > 0. && if film { c.width > 0 } else { c.count(Kind::Audio) > 0 };
        if !fine {
            return Err(FfError::invalid(format!("“{}” has nothing to join here", i.name)));
        }
        if c.hdr != clips[0].hdr && s.hdr != "standard" {
            return Err(FfError::invalid(
                "choose standard colours to join HDR with other videos",
            ));
        }
    }
    let mut whole = clips[0].clone();
    whole.duration = clips.iter().map(|c| c.duration).sum();
    whole.bytes = clips.iter().map(|c| c.bytes).sum();
    whole.chapters.clear();
    let mut at = 0.;
    for (c, i) in clips.iter().zip(&work.inputs) {
        whole.chapters.push(source::Chapter {
            start: at,
            end: at + c.duration,
            title: i.name.rsplit_once('.').map_or(i.name.clone(), |(n, _)| n.to_owned()),
        });
        at += c.duration;
    }
    if s.copies() {
        let shapes =
            |c: &Source| -> Vec<String> { c.tracks.iter().map(|t| format!("{:?} {}", t.kind, t.shape)).collect() };
        if clips.iter().any(|c| shapes(c) != shapes(&clips[0])) {
            return Err(FfError::invalid(
                "these files differ in size, codec or sound. Choose another quality to join them",
            ));
        }
        let list = streams::choices(&clips[0], s, target);
        check(&clips[0], s, target, &list)?;
        return cut::join_copies(&clips, target, &list, &work.out, progress).map(|m| (m, None));
    }
    for c in &clips {
        if film && !readable(c.codec()) {
            return Err(unreadable(c));
        }
    }
    let sounds = clips.iter().any(|c| c.count(Kind::Audio) > 0);
    // The largest picture decides, so no clip loses detail.
    let big = clips
        .iter()
        .max_by_key(|c| c.width * c.height)
        .map_or((2, 2), |c| (c.width, c.height));
    let (w, h) = (even(big.0 as f64), even(big.1 as f64));
    let rate = clips
        .iter()
        .flat_map(|c| c.of(Kind::Audio).next())
        .map(|t| t.rate)
        .max()
        .unwrap_or(48000);
    let fps = clips.iter().map(|c| c.fps).fold(0., f64::max);
    let same = clips.iter().all(|c| !c.variable && (c.fps - fps).abs() < 0.01);
    let mono = clips
        .iter()
        .flat_map(|c| c.of(Kind::Audio).next())
        .all(|t| t.channels == 1);
    let mut graph = Vec::new();
    let mut pads = String::new();
    for (n, c) in clips.iter().enumerate() {
        let d = c.duration;
        if film {
            let colours = if c.hdr && s.hdr == "standard" {
                format!("{STANDARD},")
            } else {
                String::new()
            };
            graph.push(format!(
                "[{n}:V:0]{colours}scale={w}:{h}:force_original_aspect_ratio=decrease:force_divisible_by=2,pad={w}:{h}:(ow-iw)/2:(oh-ih)/2,setsar=1,format={},settb=AVTB,trim=end={d:.6}[v{n}]",
                if c.hdr && s.hdr != "standard" { "yuv420p10le" } else { "yuv420p" }
            ));
            pads += &format!("[v{n}]");
        }
        if sounds {
            // Clips without sound get silence. Between pieces of music nothing is added or taken away.
            let sides = if mono { "mono" } else { "stereo" };
            let from = match c.of(Kind::Audio).next() {
                Some(t) if film => format!(
                    "[{n}:{}]aresample={rate}:async=1:first_pts=0,apad=whole_dur={d:.6},atrim=end={d:.6}",
                    t.index
                ),
                // AAC fills its last block; only the length written in the file tells where the music ends.
                Some(t) if t.codec == "aac" && c.exact => format!("[{n}:{}]aresample={rate},atrim=end={d:.6}", t.index),
                Some(t) => format!("[{n}:{}]aresample={rate}", t.index),
                None => format!("anullsrc=r={rate}:cl={sides},atrim=end={d:.6}"),
            };
            // The same on both sides, as loud as before.
            let both = c.of(Kind::Audio).next().is_some_and(|t| t.channels == 1) && !mono;
            let both = if both { ",pan=stereo|c0=c0|c1=c0" } else { "" };
            graph.push(format!(
                "{from}{both},aformat=sample_fmts=fltp:channel_layouts={sides}[s{n}]"
            ));
            pads += &format!("[s{n}]");
        }
    }
    let ends = if film { "[jv]" } else { "" }.to_owned() + if sounds { "[ja]" } else { "" };
    graph.push(format!(
        "{pads}concat=n={}:v={}:a={}{ends}",
        clips.len(),
        film as u8,
        sounds as u8
    ));
    (whole.width, whole.height) = (w as u64, h as u64);
    (whole.fps, whole.variable) = (fps, !same);
    whole.hdr = clips[0].hdr && s.hdr != "standard";
    // One sound track in the result, whatever the clips have.
    let track = clips.iter().flat_map(|c| c.of(Kind::Audio).next()).next().cloned();
    whole.tracks.retain(|t| t.kind == Kind::Video && t.nth == 0);
    whole.tracks.extend(track.map(|t| source::Track { nth: 0, ..t }));
    let join = Join {
        feeds: clips
            .iter()
            .map(|c| Feed {
                options: vec![],
                path: c.path.clone(),
                own: None,
            })
            .collect(),
        graph: graph.join(";"),
    };
    Ok((whole, Some(join)))
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    use source::probe;

    #[test]
    fn decoder_threads_are_limited_for_each_input() {
        let file = tempfile::NamedTempFile::new().unwrap();
        let mut cmd = Command::new("ffmpeg");
        local_input(&mut cmd, file.path()).unwrap();
        local_input(&mut cmd, file.path()).unwrap();
        own_input(&mut cmd, file.path(), "concat");
        let args: Vec<_> = cmd.get_args().collect();
        assert_eq!(
            args.windows(3)
                .filter(|a| a[0] == "-threads" && a[1] == "2" && a[2] == "-i")
                .count(),
            3
        );
    }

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
            let target = container(format).unwrap();
            let codec = if codec == "auto" { target.video } else { codec };
            attempts(&s, codec, &target, &names(have)).map(|a| {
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
        let rate = |raw| apple_rate(&parse(&raw).unwrap(), full, 30., false, 4000., 128.);
        let presets = ["high", "balanced", "small"].map(|p| rate(json!({"preset":p})).unwrap());
        assert!(presets[0] < 3872 && presets[0] > presets[1] && presets[1] > presets[2]);
        assert_eq!(rate(json!({"preset":"small","quality":28})), None);
        assert_eq!(rate(json!({"preset":"custom","quality":12})), None);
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

    fn other_programs() -> Option<[PathBuf; 2]> {
        let own = programs()?;
        ["/usr/bin", "/opt/homebrew/bin", "/usr/local/bin"]
            .into_iter()
            .map(|dir| ["ffmpeg", "ffprobe"].map(|n| Path::new(dir).join(n)))
            .find(|pair| pair[1] != own[1] && pair.iter().all(|f| f.is_file()))
    }

    /// Another FFmpeg on the computer reads the result from start to end and names its codec.
    fn read_by_another(file: &Path) -> Option<String> {
        let [ffmpeg, ffprobe] = other_programs()?;
        let read = Command::new(ffmpeg)
            .args(["-v", "error", "-xerror", "-i"])
            .arg(file)
            // Counted in the times of the file: MKV rounds them to milliseconds, not to frames.
            .args(["-enc_time_base", "demux", "-f", "null", "-"])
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
        let Some([other, _]) = other_programs() else { return };
        let made = Command::new(other)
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
