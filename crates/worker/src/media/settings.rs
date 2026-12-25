//! What a media request may ask for. Recipes store these settings, so old names keep their meaning.
use ff_core::{FfError, Result};
use serde::Deserialize;
use serde_json::{json, Value};

#[derive(Debug, Default, Clone, Deserialize)]
#[serde(default, rename_all = "camelCase", deny_unknown_fields)]
pub struct Settings {
    /// Empty for converting; see `media::run` for the others.
    pub task: String,
    pub codec: String,
    pub preset: String,
    pub max_bytes: Option<u64>,
    pub bitrate_kbps: Option<u32>,
    pub audio_kbps: Option<u32>,
    pub quality: Option<u8>,
    pub height: Option<u32>,
    pub fps: Option<f64>,
    pub hardware: bool,
    pub mute: bool,
    pub start: f64,
    pub duration: Option<f64>,
    pub strip_metadata: bool,
    pub rotation: String,
    pub flip_horizontal: bool,
    pub flip_vertical: bool,
    pub crop: String,
    /// What happens to a picture of another shape: "crop", "blur" or "bars".
    pub fit: String,
    /// "keep" stores HDR as 10-bit AV1, "standard" converts it for ordinary screens.
    pub hdr: String,
    pub speed: Option<f64>,
    pub title: String,
    pub artist: String,
    pub album: String,
    pub normalize: bool,
    /// Loudness that `normalize` aims for, in LUFS.
    pub loudness: Option<f64>,
    pub denoise: bool,
    pub sample_rate: Option<u32>,
    pub channels: Option<u8>,
    /// "left", "right", "swap" or "mono".
    pub channel_mode: String,
    pub fade_in: f64,
    pub fade_out: f64,
    /// "constant" or "variable".
    pub rate_mode: String,
    pub bits: Option<u8>,
    /// Seconds of the result to make as a sample, and where in the source it starts.
    pub preview: Option<f64>,
    pub preview_at: Option<f64>,
    /// Parts to leave out, as pairs of seconds in the source.
    pub cuts: Vec<[f64; 2]>,

    /// How to divide: "duration", "count", "size", "chapters", "silence" or "times".
    pub by: String,
    pub every: Option<f64>,
    pub count: Option<u32>,
    pub part_bytes: Option<u64>,
    pub times: Vec<f64>,
    pub silence_db: Option<f64>,
    pub silence_seconds: Option<f64>,
    pub columns: Option<u32>,

    /// The second file is a picture for the corner, or an album cover for a sound file.
    pub picture: bool,
    pub text: String,
    pub text_colour: String,
    pub size: Option<f32>,
    pub opacity: Option<f32>,
    pub position: String,

    /// What the sound of the second file does: "mix", "replace" or "add".
    pub sound: String,
    pub sound_volume: Option<f64>,
    pub original_volume: Option<f64>,
    pub sound_start: f64,
    pub sound_loop: bool,

    /// "burn", "add", "drop" or "extract".
    pub captions: String,
    /// Which subtitle track, counted from 0. Without one, the second file holds them.
    pub caption_track: Option<usize>,
    pub caption_shift: f64,

    /// Colour behind the subject, or "auto".
    pub key: String,
    pub key_strength: Option<f64>,
    pub key_softness: Option<f64>,
    /// "colour", "file" or "clear".
    pub backdrop: String,
    pub backdrop_colour: String,
    /// The request only changes sound and can copy the picture stream as it is.
    #[serde(skip)]
    pub audio_only: bool,
    /// Only text tracks change. Preserve compatible video and audio packets.
    #[serde(skip)]
    pub captions_only: bool,
    /// A recipe's explicit quality takes precedence over preset rate estimates.
    #[serde(skip)]
    pub explicit_quality: bool,
}

impl Settings {
    /// Whether times in the result differ from times in the source by more than a shift.
    pub fn retimed(&self) -> bool {
        self.speed.is_some() || !self.cuts.is_empty()
    }
    /// Whether the picture has to be drawn on.
    pub fn draws(&self) -> bool {
        !self.text.trim().is_empty()
            || (self.picture && self.task != "audio")
            || self.captions == "burn"
            || !self.key.is_empty()
    }
    pub fn copies(&self) -> bool {
        self.codec == "copy"
    }
}

const MOST: usize = 200;

/// Whether the request asks to change the picture, a size limit or the timing instead of only sound.
fn changes_picture(raw: &Value) -> bool {
    let Some(o) = raw.as_object() else {
        return false;
    };
    let text = |key: &str| o.get(key).and_then(Value::as_str).unwrap_or("");
    let flag = |key: &str| o.get(key).and_then(Value::as_bool).unwrap_or(false);
    let number = |key: &str| o.get(key).and_then(Value::as_f64);
    let given = |key: &str| o.get(key).is_some_and(|v| !v.is_null());
    !matches!(text("task"), "")
        || !matches!(text("codec"), "" | "auto")
        || [
            "maxBytes",
            "bitrateKbps",
            "quality",
            "height",
            "fps",
            "preview",
            "previewAt",
            "duration",
            "speed",
            "partBytes",
        ]
        .into_iter()
        .any(given)
        || number("start").is_some_and(|v| v != 0.)
        || flag("hardware")
        || !matches!(text("rotation"), "" | "none")
        || flag("flipHorizontal")
        || flag("flipVertical")
        || !matches!(text("crop"), "" | "none")
        || text("hdr") == "standard"
        || o.get("cuts").and_then(Value::as_array).is_some_and(|a| !a.is_empty())
        || o.get("times").and_then(Value::as_array).is_some_and(|a| !a.is_empty())
        || !text("text").trim().is_empty()
        || flag("picture")
        || text("captions") == "burn"
        || !text("key").is_empty()
        || matches!(text("preset"), "small" | "maximum" | "email" | "messaging" | "web")
}

/// Whether the request changes sound at all.
fn changes_sound(raw: &Value, s: &Settings) -> bool {
    let Some(o) = raw.as_object() else {
        return false;
    };
    let flag = |key: &str| o.get(key).and_then(Value::as_bool).unwrap_or(false);
    let given = |key: &str| o.get(key).is_some_and(|v| !v.is_null());
    !s.sound.is_empty()
        || s.mute
        || s.normalize
        || s.denoise
        || s.fade_in > 0.
        || s.fade_out > 0.
        || !matches!(s.channel_mode.as_str(), "" | "keep")
        || ["audioKbps", "sampleRate", "channels", "bits", "loudness"]
            .into_iter()
            .any(given)
        || flag("mute")
}

pub fn parse(settings: &Value) -> Result<Settings> {
    let raw = if settings.is_null() {
        json!({})
    } else {
        settings.clone()
    };
    let mut s: Settings =
        serde_json::from_value(raw.clone()).map_err(|_| FfError::invalid("check media settings and numeric values"))?;
    let one = |v: &str, all: &[&str]| v.is_empty() || all.contains(&v);
    if !one(&s.rotation, &["none", "right", "left", "half"])
        || !one(&s.crop, &["none", "portrait", "square", "landscape"])
        || s.speed.is_some_and(|x| !(0.25..=4.).contains(&x))
        || [&s.title, &s.artist, &s.album].iter().any(|tag| tag.contains('\0'))
    {
        return Err(FfError::invalid("check rotation, crop, speed and metadata"));
    }
    if !one(
        &s.task,
        &[
            "cut", "split", "merge", "stills", "sheet", "captions", "repair", "proxy",
        ],
    ) || !one(&s.fit, &["crop", "blur", "bars"])
        || !one(&s.hdr, &["keep", "standard"])
        || !one(&s.channel_mode, &["keep", "left", "right", "swap", "mono"])
        || !one(&s.rate_mode, &["constant", "variable"])
        || !one(&s.by, &["duration", "count", "size", "chapters", "silence", "times"])
        || !one(&s.sound, &["mix", "replace", "add"])
        || !one(&s.captions, &["burn", "add", "drop", "extract"])
        || !one(&s.backdrop, &["colour", "file", "clear"])
        || s.bits.is_some_and(|b| b != 16 && b != 24)
    {
        return Err(FfError::invalid("check the media settings"));
    }
    if s.speed == Some(1.) {
        s.speed = None;
    }
    let within = |v: Option<f64>, a: f64, b: f64| v.is_none_or(|v| (a..=b).contains(&v));
    if !within(s.loudness, -40., -5.)
        || !within(Some(s.fade_in), 0., 600.)
        || !within(Some(s.fade_out), 0., 600.)
        || !within(s.preview, 0.5, 60.)
        || !within(s.preview_at, 0., f64::MAX)
        || !within(s.every, 0.1, f64::MAX)
        || !within(s.silence_db, -90., -10.)
        || !within(s.silence_seconds, 0.05, 60.)
        || !within(s.sound_volume, 0., 4.)
        || !within(s.original_volume, 0., 4.)
        || !within(Some(s.sound_start), 0., f64::MAX)
        || !within(Some(s.caption_shift), -86400., 86400.)
        || !within(s.key_strength, 0.01, 1.)
        || !within(s.key_softness, 0., 1.)
        || !within(s.size.map(f64::from), 0.01, 1.)
        || !within(s.opacity.map(f64::from), 0., 1.)
        || s.count.is_some_and(|n| !(1..=1000).contains(&n))
        || s.columns.is_some_and(|n| !(1..=10).contains(&n))
        || s.part_bytes.is_some_and(|n| n < 10_000)
    {
        return Err(FfError::invalid("a number in the settings is out of range"));
    }
    if s.cuts.len() > MOST || s.times.len() > MOST {
        return Err(FfError::invalid(format!("use at most {MOST} times")));
    }
    if s.cuts.iter().any(|[a, b]| !(*a >= 0. && b > a && b.is_finite()))
        || s.times.iter().any(|t| !(0. ..f64::MAX).contains(t))
    {
        return Err(FfError::invalid("each part needs a start before its end"));
    }
    s.explicit_quality = s.quality.is_some();
    if !changes_picture(&raw) {
        s.audio_only = changes_sound(&raw, &s);
        s.captions_only = !s.audio_only && (s.captions == "add" || s.caption_shift != 0.);
    }
    if !matches!(
        s.codec.as_str(),
        "" | "auto" | "copy" | "h264" | "hevc" | "av1" | "vp8" | "vp9"
    ) || !(0. ..f64::MAX).contains(&s.start)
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
    // Parts and samples may be copied from one key frame to the next; everything else changes the pictures.
    let whole = !matches!(s.task.as_str(), "split" | "merge") && s.preview.is_none();
    if s.preset == "original" || s.codec == "copy" {
        if (whole && (s.start > 0. || s.duration.is_some()))
            || (!whole && (s.captions == "add" || s.caption_shift != 0.))
            || s.retimed()
            || s.draws()
            || s.flip_horizontal
            || s.flip_vertical
            || !matches!(s.rotation.as_str(), "" | "none")
            || !matches!(s.crop.as_str(), "" | "none")
            || s.hdr == "standard"
            || s.fps.is_some()
            || s.height.is_some()
            || s.quality.is_some()
            || s.max_bytes.is_some()
            || s.bitrate_kbps.is_some()
            || s.normalize
            || s.denoise
            || s.fade_in > 0.
            || s.fade_out > 0.
            || !s.sound.is_empty()
            || s.sample_rate.is_some()
            || s.channels.is_some()
            || s.audio_kbps.is_some()
            || !matches!(s.codec.as_str(), "" | "auto" | "copy")
        {
            return Err(FfError::invalid(
                "choose an encoding preset to trim, resize, compress, add, mix or replace sound",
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

pub struct Container {
    pub ext: &'static str,
    pub mux: &'static str,
    pub video: &'static str,
    pub audio: &'static str,
}

pub fn container(ext: &str) -> Result<Container> {
    const ALL: &[[&str; 4]] = &[
        ["mp4", "mp4", "h264", "aac"],
        ["m4v", "mp4", "h264", "aac"],
        ["mov", "mov", "h264", "aac"],
        ["mkv", "matroska", "h264", "aac"],
        ["avi", "avi", "mpeg4", "libmp3lame"],
        ["webm", "webm", "vp9", "libopus"],
        ["mpeg", "mpeg", "mpeg2video", "mp2"],
        ["ts", "mpegts", "h264", "aac"],
        ["flv", "flv", "h264", "aac"],
        ["gif", "gif", "gif", ""],
        ["mp3", "mp3", "", "libmp3lame"],
        ["wav", "wav", "", "pcm_s16le"],
        ["aiff", "aiff", "", "pcm_s16be"],
        ["flac", "flac", "", "flac"],
        ["aac", "adts", "", "aac"],
        ["m4a", "ipod", "", "aac"],
        ["ogg", "ogg", "", "libvorbis"],
        ["opus", "opus", "", "libopus"],
    ];
    let [ext, mux, video, audio] = ALL
        .iter()
        .find(|c| c[0] == ext)
        .ok_or_else(|| FfError::unsupported("media output format"))?;
    Ok(Container { ext, mux, video, audio })
}

/// How a codec is called on the screen.
pub fn title(codec: &str) -> String {
    match codec {
        "h264" => "H.264".into(),
        "mpeg4" => "MPEG-4".into(),
        "mpeg2video" => "MPEG-2".into(),
        "mov_text" | "subrip" | "webvtt" | "ass" | "ssa" | "text" => "text".into(),
        "libmp3lame" => "MP3".into(),
        "libopus" => "Opus".into(),
        "vorbis" | "libvorbis" => "Vorbis".into(),
        c if c.starts_with("pcm_") => "PCM".into(),
        c => c.to_uppercase(),
    }
}
