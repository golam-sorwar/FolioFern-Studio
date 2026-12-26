//! What is in a media file: its tracks, times and chapters.
use super::{engine, local_input, readable};
use ff_core::{FfError, Result};
use serde_json::{json, Value};
use std::path::{Path, PathBuf};

const MOST_TRACKS: usize = 64;
const MOST_CHAPTERS: usize = 500;

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Kind {
    Video,
    Audio,
    Text,
    /// A cover stored as a track of its own.
    Cover,
    Other,
}

#[derive(Debug, Clone)]
pub struct Track {
    pub kind: Kind,
    /// Its place in the file, and among the tracks of its kind.
    pub index: usize,
    pub nth: usize,
    pub codec: String,
    pub language: String,
    pub channels: u32,
    pub rate: u32,
    pub bits: u32,
    /// What must agree before two files can be joined without encoding.
    pub shape: String,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Chapter {
    pub start: f64,
    pub end: f64,
    pub title: String,
}

#[derive(Debug, Clone)]
pub struct Source {
    pub path: PathBuf,
    pub bytes: u64,
    pub duration: f64,
    pub width: u64,
    pub height: u64,
    pub fps: f64,
    /// Pictures don't follow each other in even steps.
    pub variable: bool,
    pub hdr: bool,
    pub alpha: bool,
    /// The file says how long it is instead of leaving it to an estimate.
    pub exact: bool,
    pub tracks: Vec<Track>,
    pub chapters: Vec<Chapter>,
}

fn rate(v: &Value) -> f64 {
    v.as_str()
        .and_then(|rate| {
            let (num, den) = rate.split_once('/')?;
            Some(num.parse::<f64>().ok()? / den.parse::<f64>().ok()?)
        })
        .filter(|v| v.is_finite())
        .unwrap_or_default()
}

impl Source {
    pub fn read(path: &Path) -> Result<Self> {
        let mut cmd = engine("ffprobe")?;
        cmd.args(["-of", "json", "-show_data_hash", "sha256", "-show_entries",
            "stream=index,codec_type,codec_name,profile,pix_fmt,width,height,sample_aspect_ratio,avg_frame_rate,r_frame_rate,color_transfer,duration,channels,sample_rate,bits_per_raw_sample,bits_per_sample,time_base,extradata_hash:stream_disposition=attached_pic:stream_tags=language,alpha_mode:stream_side_data=rotation:format=duration,format_name:chapter=start_time,end_time:chapter_tags=title"]);
        local_input(&mut cmd, path)?;
        let output = cmd.output()?;
        let damage = || FfError::damaged("FFprobe could not inspect the local media");
        if !output.status.success() {
            return Err(damage());
        }
        let mut report: Value = serde_json::from_slice(&output.stdout).map_err(|_| damage())?;
        // Matroska may omit the transfer function that the decoder sees on the pictures.
        // Probe only high-depth video without a known transfer, before choosing a codec.
        if let Some(video) = report["streams"].as_array_mut().and_then(|streams| {
            streams
                .iter_mut()
                .find(|s| s["codec_type"] == "video" && s["disposition"]["attached_pic"] != 1)
        }) {
            let format = video["pix_fmt"].as_str().unwrap_or_default();
            if matches!(video["color_transfer"].as_str(), None | Some("unknown"))
                && ["10", "12", "14", "16"].iter().any(|depth| format.contains(depth))
            {
                let mut probe = engine("ffprobe")?;
                probe.args([
                    "-select_streams",
                    "V:0",
                    "-read_intervals",
                    "%+#12",
                    "-show_entries",
                    "frame=color_transfer",
                    "-of",
                    "csv=p=0",
                ]);
                local_input(&mut probe, path)?;
                let frames = probe.output()?;
                if let Some(transfer) = String::from_utf8_lossy(&frames.stdout)
                    .lines()
                    .filter_map(|line| line.split(',').next())
                    .find(|t| matches!(*t, "smpte2084" | "arib-std-b67"))
                {
                    video["color_transfer"] = Value::from(transfer);
                }
            }
        }
        let mut source = Self::from_report(path, &report).ok_or_else(damage)?;
        if !source.variable && source.fps > 0. && source.width > 0 {
            source.variable = source.uneven()?;
        }
        Ok(source)
    }

    /// Some files name one rate for pictures that come at another. The times of the first pictures
    /// and of some from the middle tell, without reading the rest.
    fn uneven(&self) -> Result<bool> {
        let mut cmd = engine("ffprobe")?;
        cmd.args([
            "-select_streams",
            "V:0",
            "-show_entries",
            "packet=pts_time",
            "-of",
            "csv=p=0",
        ]);
        let middle = self.duration / 2.;
        cmd.arg("-read_intervals").arg(if middle > 10. {
            format!("%+#120,{middle:.3}%+#120")
        } else {
            "%+#600".into()
        });
        local_input(&mut cmd, &self.path)?;
        let said = cmd.output()?.stdout;
        let mut times: Vec<f64> = String::from_utf8_lossy(&said)
            .lines()
            .filter_map(|l| l.trim_end_matches(',').parse().ok())
            .collect();
        times.sort_by(f64::total_cmp);
        let step = 1. / self.fps;
        // Pictures are stored out of order, so a gap at the end of what was read means nothing.
        let last = times.len().saturating_sub(16);
        let odd = times[..last]
            .windows(2)
            .map(|w| w[1] - w[0])
            .filter(|g| (g - step).abs() > (step * 0.1).max(0.002) && *g < 2.)
            .count();
        // A single one is a dropped picture or the step to the middle.
        Ok(odd > 2)
    }

    fn from_report(path: &Path, report: &Value) -> Option<Self> {
        let streams = report["streams"].as_array()?;
        let text = |v: &Value| v.as_str().unwrap_or_default().to_owned();
        let number = |v: &Value| v.as_u64().or_else(|| v.as_str()?.parse().ok()).unwrap_or_default();
        let seconds = |v: &Value| v.as_str()?.parse::<f64>().ok().filter(|s| s.is_finite() && *s > 0.);
        let mut seen = [0; 5];
        let tracks: Vec<Track> = streams
            .iter()
            .take(MOST_TRACKS)
            .enumerate()
            .map(|(i, s)| {
                let kind = match s["codec_type"].as_str().unwrap_or_default() {
                    "video" if s["disposition"]["attached_pic"] == 1 => Kind::Cover,
                    "video" => Kind::Video,
                    "audio" => Kind::Audio,
                    "subtitle" => Kind::Text,
                    _ => Kind::Other,
                };
                let nth = seen[kind as usize];
                seen[kind as usize] += 1;
                Track {
                    kind,
                    index: s["index"].as_u64().map_or(i, |n| n as usize),
                    nth,
                    codec: text(&s["codec_name"]),
                    language: text(&s["tags"]["language"]),
                    channels: number(&s["channels"]) as u32,
                    rate: number(&s["sample_rate"]) as u32,
                    bits: number(&s["bits_per_raw_sample"]).max(number(&s["bits_per_sample"])) as u32,
                    shape: [
                        "codec_name",
                        "profile",
                        "pix_fmt",
                        "width",
                        "height",
                        "sample_aspect_ratio",
                        "color_transfer",
                        "channels",
                        "sample_rate",
                        "extradata_hash",
                    ]
                    .map(|k| s[k].to_string())
                    .join(" ")
                        + &s["side_data_list"].to_string(),
                }
            })
            .collect();
        // A file that holds nothing but a cover is not a video.
        let first = tracks
            .iter()
            .position(|t| t.kind == Kind::Video)
            .or_else(|| tracks.iter().position(|t| t.kind == Kind::Audio))?;
        let main = &streams[first];
        let (mut width, mut height) = (number(&main["width"]), number(&main["height"]));
        let turned = main["side_data_list"]
            .as_array()
            .and_then(|v| v.iter().find_map(|s| s["rotation"].as_i64()))
            .unwrap_or_default();
        if turned % 180 != 0 {
            std::mem::swap(&mut width, &mut height);
        }
        let (fps, steps) = (rate(&main["avg_frame_rate"]), rate(&main["r_frame_rate"]));
        let chapters = report["chapters"]
            .as_array()
            .into_iter()
            .flatten()
            .take(MOST_CHAPTERS)
            .filter_map(|c| {
                Some(Chapter {
                    start: c["start_time"].as_str()?.parse().ok()?,
                    end: c["end_time"].as_str()?.parse().ok()?,
                    title: text(&c["tags"]["title"]),
                })
            })
            .filter(|c| c.end > c.start && c.end.is_finite())
            .collect();
        Some(Self {
            path: path.to_path_buf(),
            bytes: path.metadata().ok()?.len(),
            duration: seconds(&report["format"]["duration"])
                .or_else(|| seconds(&main["duration"]))
                .unwrap_or_default(),
            width,
            height,
            fps,
            variable: tracks[first].kind == Kind::Video && fps > 0. && ((steps - fps) / fps).abs() > 0.005,
            hdr: matches!(main["color_transfer"].as_str(), Some("smpte2084" | "arib-std-b67")),
            alpha: main["tags"]["alpha_mode"] == "1"
                || main["pix_fmt"].as_str().is_some_and(|p| {
                    p.starts_with("yuva") || p.contains("rgba") || p.contains("argb") || p.contains("bgra")
                }),
            exact: report["format"]["format_name"]
                .as_str()
                .is_some_and(|f| f.contains("mov")),
            tracks,
            chapters,
        })
    }

    pub fn of(&self, kind: Kind) -> impl Iterator<Item = &Track> {
        self.tracks.iter().filter(move |t| t.kind == kind)
    }
    pub fn count(&self, kind: Kind) -> usize {
        self.of(kind).count()
    }
    /// The codec of the picture, or of the sound when there is none.
    pub fn codec(&self) -> &str {
        self.of(Kind::Video)
            .chain(self.of(Kind::Audio))
            .next()
            .map_or("", |t| &t.codec)
    }
    /// Kilobits per second of the whole file.
    pub fn kbps(&self) -> f64 {
        if self.duration > 0. {
            self.bytes as f64 * 8. / self.duration / 1000.
        } else {
            0.
        }
    }
    pub fn details(&self) -> Value {
        json!({
            "duration": self.duration, "width": self.width, "height": self.height, "codec": self.codec(),
            "videoTracks": self.count(Kind::Video), "audioTracks": self.count(Kind::Audio),
            "subtitleTracks": self.count(Kind::Text),
            "bytes": self.bytes, "fps": self.fps, "hdr": self.hdr,
            "variable": self.variable, "alpha": self.alpha, "chapters": self.chapters.len(),
            "readable": readable(self.codec()),
        })
    }
}

pub fn probe(path: &Path) -> Result<Value> {
    Source::read(path).map(|s| s.details())
}

#[test]
fn video_tracks_count_even_without_dimensions_but_cover_art_does_not() {
    let file = tempfile::NamedTempFile::new().unwrap();
    let report = json!({"streams": [
        {"codec_type":"video", "disposition":{"attached_pic":1}, "width":64, "height":64},
        {"codec_type":"audio"},
        {"codec_type":"video", "codec_name":"flv1"}
    ]});
    let source = Source::from_report(file.path(), &report).unwrap();
    assert_eq!(source.width, 0);
    assert_eq!(source.details()["videoTracks"], 1);
    let settings = super::parse(&Value::Null).unwrap();
    let target = super::container("mp4").unwrap();
    let error = super::check(&source, &settings, &target, &[]).unwrap_err();
    assert!(error.to_string().contains("video dimensions"));
}
