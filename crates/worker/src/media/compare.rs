//! Video comparison (C03): compares dimensions, duration, streams, encoding and
//! timestamp-aligned sampled frames, labelling sampled versus exhaustive coverage explicitly.
use super::{engine, local_input, source::Source};
use ff_core::{FfError, Result, Warning};
use serde::{Deserialize, Serialize};
use std::{path::Path, process::Stdio};

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct VideoMetaSummary {
    pub width: u32,
    pub height: u32,
    pub duration_secs: f64,
    pub fps: f64,
    pub video_codec: String,
    pub audio_streams: usize,
    pub video_streams: usize,
    pub subtitle_streams: usize,
    pub hdr: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FrameSampleDiff {
    pub timestamp_secs: f64,
    pub changed_percent: f32,
    pub max_channel_diff: u8,
    pub equal: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct VideoCompareReport {
    pub version: u32,
    pub equal: bool,
    /// Explicitly `"sampled"` or `"exhaustive"` — never misreports sampled checks as exhaustive.
    pub coverage: String,
    pub sampled_frames: usize,
    pub estimated_total_frames: u64,
    pub left: VideoMetaSummary,
    pub right: VideoMetaSummary,
    pub metadata_diffs: Vec<String>,
    pub frame_diffs: Vec<FrameSampleDiff>,
    pub warnings: Vec<Warning>,
}

fn summarize(s: &Source) -> VideoMetaSummary {
    use super::streams::Kind;
    VideoMetaSummary {
        width: s.width,
        height: s.height,
        duration_secs: s.duration,
        fps: s.fps,
        video_codec: s.codec().to_owned(),
        audio_streams: s.count(Kind::Audio),
        video_streams: s.count(Kind::Video),
        subtitle_streams: s.count(Kind::Subtitle),
        hdr: s.hdr,
    }
}

fn extract_frame_rgba(path: &Path, timestamp_secs: f64, width: u32, height: u32) -> Result<image::RgbaImage> {
    let mut cmd = engine("ffmpeg")?;
    cmd.args(["-nostdin", "-ss", &format!("{:.3}", timestamp_secs.max(0.0))]);
    local_input(&mut cmd, path)?;
    cmd.args([
        "-frames:v",
        "1",
        "-vf",
        &format!("scale={width}:{height}:flags=bilinear"),
        "-f",
        "image2pipe",
        "-vcodec",
        "png",
        "pipe:1",
    ])
    .stdout(Stdio::piped());
    let out = cmd.output()?;
    if !out.status.success() || out.stdout.is_empty() {
        return Err(FfError::damaged("could not decode video frame at timestamp"));
    }
    let img = image::load_from_memory(&out.stdout)
        .map_err(|_| FfError::damaged("decoded video frame was invalid"))?;
    Ok(img.to_rgba8())
}

pub fn compare_videos(
    left_path: &Path,
    right_path: &Path,
    sample_count: usize,
    channel_tolerance: u8,
) -> Result<VideoCompareReport> {
    let ls = Source::read(left_path)?;
    let rs = Source::read(right_path)?;
    let left = summarize(&ls);
    let right = summarize(&rs);

    let mut metadata_diffs = Vec::new();
    if (left.width, left.height) != (right.width, right.height) {
        metadata_diffs.push(format!(
            "dimensions differ: {}x{} vs {}x{}",
            left.width, left.height, right.width, right.height
        ));
    }
    if (left.duration_secs - right.duration_secs).abs() > 0.05 {
        metadata_diffs.push(format!(
            "duration differs: {:.2}s vs {:.2}s",
            left.duration_secs, right.duration_secs
        ));
    }
    if left.video_codec != right.video_codec {
        metadata_diffs.push(format!(
            "video encoding differs: {} vs {}",
            left.video_codec, right.video_codec
        ));
    }
    if (left.video_streams, left.audio_streams, left.subtitle_streams)
        != (right.video_streams, right.audio_streams, right.subtitle_streams)
    {
        metadata_diffs.push(format!(
            "streams differ: {}v/{}a/{}s vs {}v/{}a/{}s",
            left.video_streams,
            left.audio_streams,
            left.subtitle_streams,
            right.video_streams,
            right.audio_streams,
            right.subtitle_streams
        ));
    }
    if left.hdr != right.hdr {
        metadata_diffs.push(format!("HDR differs: {} vs {}", left.hdr, right.hdr));
    }

    let max_dur = left.duration_secs.max(right.duration_secs).max(0.0);
    let min_dur = left.duration_secs.min(right.duration_secs).max(0.0);
    let est_frames = (max_dur * left.fps.max(right.fps).max(1.0)).round() as u64;
    let count = sample_count.clamp(1, 60);
    let mut warnings = Vec::new();
    let mut frame_diffs = Vec::new();

    if left.width > 0 && right.width > 0 && min_dur > 0.0 {
        let cmp_w = left.width.min(right.width).clamp(16, 320);
        let cmp_h = left.height.min(right.height).clamp(16, 240);
        for i in 0..count {
            let frac = if count == 1 {
                0.0
            } else {
                (i as f64) / ((count - 1) as f64)
            };
            let ts = (frac * (min_dur - 0.04).max(0.0)).max(0.0);
            if let (Ok(lf), Ok(rf)) = (
                extract_frame_rgba(left_path, ts, cmp_w, cmp_h),
                extract_frame_rgba(right_path, ts, cmp_w, cmp_h),
            ) {
                let mut changed = 0u64;
                let mut max_d = 0u8;
                let total = (cmp_w as u64 * cmp_h as u64).max(1);
                for (a, b) in lf.pixels().zip(rf.pixels()) {
                    let d = a[0]
                        .abs_diff(b[0])
                        .max(a[1].abs_diff(b[1]))
                        .max(a[2].abs_diff(b[2]))
                        .max(a[3].abs_diff(b[3]));
                    if d > max_d {
                        max_d = d;
                    }
                    if d > channel_tolerance {
                        changed += 1;
                    }
                }
                let pct = (changed as f32 * 100.0) / (total as f32);
                frame_diffs.push(FrameSampleDiff {
                    timestamp_secs: (ts * 1000.0).round() / 1000.0,
                    changed_percent: (pct * 100.0).round() / 100.0,
                    max_channel_diff: max_d,
                    equal: changed == 0,
                });
            }
        }
    } else {
        warnings.push(Warning::new(
            "no-video-frames",
            "frame comparison was skipped because at least one clip has no decodable video stream",
        ));
    }

    let coverage = if (frame_diffs.len() as u64) >= est_frames && est_frames > 0 && (left.duration_secs - right.duration_secs).abs() <= 0.05 {
        "exhaustive".to_owned()
    } else {
        warnings.push(Warning::new(
            "sampled-coverage",
            format!(
                "compared {} timestamp-aligned sample frames out of ~{} total frames",
                frame_diffs.len(),
                est_frames
            ),
        ));
        "sampled".to_owned()
    };

    let equal = metadata_diffs.is_empty() && frame_diffs.iter().all(|f| f.equal);
    Ok(VideoCompareReport {
        version: 1,
        equal,
        coverage,
        sampled_frames: frame_diffs.len(),
        estimated_total_frames: est_frames,
        left,
        right,
        metadata_diffs,
        frame_diffs,
        warnings,
    })
}
