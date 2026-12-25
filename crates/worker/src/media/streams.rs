//! Which tracks are copied, converted or left behind. The page shows the same list before anything runs.
use super::settings::{title, Container, Settings};
pub use super::source::Kind;
use super::source::{Source, Track};
use serde_json::{json, Value};

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Deal {
    Copy,
    Convert,
    Lose,
}

#[derive(Debug, Clone)]
pub struct Choice {
    pub track: Track,
    pub deal: Deal,
    /// The codec it becomes, by the name the engine uses for it.
    pub to: String,
    /// Why it is left behind.
    pub why: &'static str,
}

/// What each container holds, so that other tracks are converted instead of failing in the middle.
fn holds(mux: &str, kind: Kind, codec: &str) -> bool {
    let video: &[&str] = match mux {
        "mp4" => &["h264", "hevc", "av1", "vp9", "mpeg4", "mpeg2video", "mpeg1video"],
        "mov" => &[
            "h264",
            "hevc",
            "prores",
            "mpeg4",
            "mjpeg",
            "dnxhd",
            "dvvideo",
            "qtrle",
            "png",
            "mpeg2video",
            "h263",
        ],
        "matroska" => return true,
        "webm" => &["vp8", "vp9", "av1"],
        "mpegts" => &["h264", "hevc", "mpeg2video", "mpeg1video", "mpeg4"],
        "flv" => &["h264", "flv1", "vp6f", "vp6a"],
        "avi" => &[
            "mpeg4",
            "msmpeg4v3",
            "msmpeg4v2",
            "mjpeg",
            "h264",
            "ffv1",
            "huffyuv",
            "dvvideo",
        ],
        "mpeg" => &["mpeg1video", "mpeg2video"],
        _ => &[],
    };
    let audio: &[&str] = match mux {
        "mp4" => &["aac", "mp3", "ac3", "eac3", "opus", "flac", "alac", "mp2"],
        "ipod" => &["aac", "alac"],
        "mov" => &[
            "aac",
            "mp3",
            "alac",
            "ac3",
            "eac3",
            "pcm_s16le",
            "pcm_s16be",
            "pcm_s24le",
            "pcm_s24be",
        ],
        "webm" => &["opus", "vorbis"],
        "mpegts" => &["aac", "mp3", "mp2", "ac3", "eac3", "dts"],
        "flv" => &["aac", "mp3"],
        "avi" => &["mp3", "ac3", "mp2", "pcm_s16le"],
        "mpeg" => &["mp2", "mp3", "ac3"],
        "mp3" => &["mp3"],
        "adts" => &["aac"],
        "flac" => &["flac"],
        "ogg" => &["vorbis", "opus", "flac"],
        "opus" => &["opus"],
        "wav" => &["pcm_s16le", "pcm_s24le", "pcm_f32le"],
        "aiff" => &["pcm_s16be", "pcm_s24be"],
        _ => &[],
    };
    match kind {
        Kind::Video => video.contains(&codec),
        Kind::Audio => audio.contains(&codec),
        Kind::Cover => matches!(mux, "mp3" | "ipod" | "flac" | "mp4" | "matroska") && matches!(codec, "mjpeg" | "png"),
        _ => false,
    }
}

/// Subtitles made of letters. The others are pictures and can't become text.
pub fn worded(codec: &str) -> bool {
    matches!(codec, "subrip" | "ass" | "ssa" | "webvtt" | "mov_text" | "text")
}

/// Plan and export must agree when a subtitle change needs no picture encoder.
/// Keep the requested encoder as a fallback for an incompatible container.
pub fn prefer_copy(source: &Source, s: &mut Settings, target: &Container) {
    if s.captions_only && !target.video.is_empty() && holds(target.mux, Kind::Video, source.codec()) {
        s.codec = "copy".into();
    }
}

pub fn choices(source: &Source, s: &Settings, target: &Container) -> Vec<Choice> {
    let video = !target.video.is_empty();
    let copies = s.copies();
    let gif = target.mux == "gif";
    let picture = picture_codec(source, s, target);
    source
        .tracks
        .iter()
        .map(|t| {
            let fits = holds(target.mux, t.kind, &t.codec);
            let (deal, to, why) = match t.kind {
                Kind::Video if !video => (Deal::Lose, "", "sound-only"),
                Kind::Video if copies && fits => (Deal::Copy, "", ""),
                Kind::Video if copies => (Deal::Lose, "", "cannot-hold"),
                Kind::Video if t.nth > 0 => (Deal::Lose, "", "one-picture"),
                Kind::Video if s.audio_only && fits => (Deal::Copy, "", ""),
                Kind::Video => (Deal::Convert, picture, ""),
                Kind::Audio if gif => (Deal::Lose, "", "cannot-hold"),
                Kind::Audio if s.mute || s.sound == "replace" => (Deal::Lose, "", "asked"),
                Kind::Audio if t.nth > 0 && (!video || target.mux == "flv") => (Deal::Lose, "", "one-sound"),
                Kind::Audio if copies && fits && s.task != "merge" => (Deal::Copy, "", ""),
                Kind::Audio => (Deal::Convert, target.audio, ""),
                Kind::Text if s.captions == "drop" => (Deal::Lose, "", "asked"),
                Kind::Text if s.captions == "burn" && s.caption_track == Some(t.nth) => (Deal::Lose, "", "drawn"),
                Kind::Text => match target.mux {
                    "mp4" | "mov" if worded(&t.codec) => (Deal::Convert, "mov_text", ""),
                    "webm" if worded(&t.codec) => (Deal::Convert, "webvtt", ""),
                    // Pictures of words can't be moved in time without drawing them again.
                    "matroska"
                        if worded(&t.codec)
                            && (s.retimed()
                                || (s.caption_shift != 0. && s.captions.is_empty())
                                || t.codec == "mov_text") =>
                    {
                        (Deal::Convert, "subrip", "")
                    }
                    "matroska" if s.retimed() => (Deal::Lose, "", "picture-text"),
                    "matroska" => (Deal::Copy, "", ""),
                    _ if worded(&t.codec) => (Deal::Lose, "", "cannot-hold"),
                    _ => (Deal::Lose, "", "picture-text"),
                },
                // A cover beside a film is left out; the first picture of the film stands for it.
                Kind::Cover if fits && !video && t.nth == 0 && !s.strip_metadata && !s.picture => (Deal::Copy, "", ""),
                Kind::Cover if s.picture || s.strip_metadata => (Deal::Lose, "", "asked"),
                Kind::Cover => (Deal::Lose, "", "cannot-hold"),
                Kind::Other => (Deal::Lose, "", "extra-data"),
            };
            let to = if deal == Deal::Copy { t.codec.clone() } else { to.into() };
            Choice {
                track: t.clone(),
                deal,
                to,
                why,
            }
        })
        .collect()
}

/// The codec the picture is written as.
pub fn picture_codec<'a>(source: &Source, s: &'a Settings, target: &Container) -> &'a str {
    if target.video.is_empty() {
        ""
    } else if s.backdrop == "clear" && !s.key.is_empty() {
        // The two that keep transparency.
        if target.mux == "mov" {
            "prores"
        } else {
            "vp9"
        }
    } else if !matches!(s.codec.as_str(), "" | "auto") {
        &s.codec
    } else if source.hdr && s.hdr != "standard" && target.mux != "gif" {
        "av1"
    } else {
        target.video
    }
}

pub fn describe(list: &[Choice]) -> Value {
    list.iter()
        .map(|c| {
            json!({
                "kind": match c.track.kind {
                    Kind::Video => "video",
                    Kind::Audio => "audio",
                    Kind::Text => "text",
                    Kind::Cover => "cover",
                    Kind::Other => "other",
                },
                "codec": title(&c.track.codec),
                "language": c.track.language,
                "channels": c.track.channels,
                "deal": match c.deal {
                    Deal::Copy => "copy",
                    Deal::Convert => "convert",
                    Deal::Lose => "lose",
                },
                "to": title(&c.to),
                "why": c.why,
            })
        })
        .collect()
}
