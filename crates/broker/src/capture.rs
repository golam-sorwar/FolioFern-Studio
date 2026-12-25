//! Screen pictures and recordings that the window or native capture made. They arrive in pieces or
//! independently playable segments, keep a versioned per-take manifest for crash recovery, assemble
//! multi-segment takes via the offline media pipeline before preview/save/copy, and are saved like
//! every other result. The window never sees where they are kept.
use crate::{store::missing, Broker, Visit};
use ff_core::{recipe::Conflict, FfError, Result};
use ff_export::{publish, Outcome};
use serde::{Deserialize, Serialize};
use std::{
    fs::{self, OpenOptions},
    io::{Read, Write},
    path::{Path, PathBuf},
    process::Command as ProcessCommand,
    time::{SystemTime, UNIX_EPOCH},
};

/// Largest piece taken at once, so that neither side holds much of a recording.
const PIECE: usize = 8 << 20;
const PICTURE: u64 = 256 << 20;
/// Soft segment boundary for recoverable multi-segment recordings.
const SEGMENT_LIMIT: u64 = 512 << 20;
/// Upper bound when free disk space cannot be queried. Actual limit is bounded by free space minus SPARE.
const FALLBACK_RECORDING_LIMIT: u64 = 128 << 30;
/// Disk space that a recording never uses up.
const SPARE: u64 = 200 << 20;

/// Whether a segment can be published. Unverified is not a success.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Verdict {
    Playable,
    Unusable,
    Unverified,
}
const MANIFEST_SCHEMA: u32 = 2;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Made {
    Png,
    Webm,
    Mp4,
}
impl Made {
    const ALL: [Self; 3] = [Self::Png, Self::Webm, Self::Mp4];
    fn name(self) -> &'static str {
        match self {
            Self::Png => "Screen picture.png",
            Self::Webm => "Screen recording.webm",
            Self::Mp4 => "Screen recording.mp4",
        }
    }
    fn ext(self) -> &'static str {
        match self {
            Self::Png => "png",
            Self::Webm => "webm",
            Self::Mp4 => "mp4",
        }
    }
    fn kind(self) -> &'static str {
        match self {
            Self::Png => "screenshot",
            Self::Webm | Self::Mp4 => "recording",
        }
    }
    fn segment_name(self, index: u32) -> String {
        if index == 0 {
            self.name().to_owned()
        } else {
            format!("segment-{index:04}.{}", self.ext())
        }
    }
    fn assembled_name(self) -> String {
        format!("assembled.{}", self.ext())
    }
    fn most(self, free: Option<u64>) -> u64 {
        match self {
            Self::Png => PICTURE,
            Self::Webm | Self::Mp4 => match free {
                Some(avail) => avail.saturating_sub(SPARE),
                None => FALLBACK_RECORDING_LIMIT,
            },
        }
    }
    /// Whether these are the first bytes of such a file.
    fn begins(self, b: &[u8]) -> bool {
        match self {
            Self::Png => b.starts_with(b"\x89PNG\r\n\x1a\n"),
            Self::Webm => b.starts_with(&[0x1a, 0x45, 0xdf, 0xa3]),
            Self::Mp4 => b.get(4..8) == Some(b"ftyp"),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct SegmentRecord {
    index: u32,
    filename: String,
    bytes: u64,
    complete: bool,
    created_at: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct TakeManifest {
    #[serde(default = "default_schema")]
    schema: u32,
    take: String,
    made: Made,
    status: String,
    #[serde(default)]
    run_id: String,
    created_at: u64,
    bytes: u64,
    segments: u32,
    #[serde(default)]
    segment_records: Vec<SegmentRecord>,
    #[serde(default)]
    duration_ms: u64,
    #[serde(default)]
    width: u32,
    #[serde(default)]
    height: u32,
    #[serde(default)]
    label: String,
    #[serde(default)]
    bookmarks: Vec<u64>,
    #[serde(default)]
    lost_segments: Vec<u32>,
    #[serde(default)]
    saved_name: Option<String>,
}

fn default_schema() -> u32 {
    MANIFEST_SCHEMA
}

#[derive(Deserialize)]
#[serde(tag = "step", rename_all = "lowercase", deny_unknown_fields)]
enum Step {
    Start {
        made: Made,
        #[serde(default)]
        label: Option<String>,
    },
    /// The bytes come beside the request. `at` is how much arrived before them in this segment.
    Piece {
        take: String,
        at: u64,
        #[serde(default)]
        segment: Option<u32>,
    },
    /// Seals the current segment and opens the next independently playable segment.
    Segment {
        take: String,
    },
    /// Updates descriptive metadata (dimensions, duration, bookmarks, label) for the recent-captures tray.
    Meta {
        take: String,
        #[serde(default)]
        duration_ms: Option<u64>,
        #[serde(default)]
        width: Option<u32>,
        #[serde(default)]
        height: Option<u32>,
        #[serde(default)]
        label: Option<String>,
        #[serde(default)]
        bookmarks: Option<Vec<u64>>,
    },
    Keep {
        take: String,
    },
    Save {
        take: String,
        #[serde(default)]
        name: Option<String>,
    },
    /// Copies the take's pixels (for PNG) or assembled file (for recordings or when `file` is true) to the clipboard.
    Copy {
        take: String,
        #[serde(default)]
        file: bool,
    },
    /// Lists recent and recoverable takes stored on this computer.
    List {},
    /// Opens a previously interrupted take for inspection, saving or repair.
    Recover {
        take: String,
    },
    /// Reports scratch volume free space and current take counts.
    Status {},
    Drop {
        take: String,
        /// Set only by the owner that is discarding this take. A live recording refuses a drop without it.
        #[serde(default)]
        release: bool,
    },
}

fn now_secs() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

fn write_manifest(folder: &Path, manifest: &TakeManifest) -> Result<()> {
    crate::settings::write(&folder.join("take.json"), manifest)
}

fn read_manifest(folder: &Path) -> Option<TakeManifest> {
    let bytes = fs::read(folder.join("take.json")).ok()?;
    let m: TakeManifest = serde_json::from_slice(&bytes).ok()?;
    // Reject malicious manifests with path traversal in segment names.
    for seg in &m.segment_records {
        if seg.filename != m.made.segment_name(seg.index) {
            return None;
        }
    }
    Some(m)
}

fn segment_paths(folder: &Path, made: Made, manifest: Option<&TakeManifest>) -> Vec<(u32, PathBuf)> {
    let mut out = Vec::new();
    let count = manifest.map(|m| m.segments.max(1)).unwrap_or(1);
    let upper = count.clamp(1, 10_000);
    for idx in 0..upper {
        let p = folder.join(made.segment_name(idx));
        if p.is_file() {
            out.push((idx, p));
        }
    }
    // Also pick up any extra sequential segments beyond manifest count if a crash occurred mid-rollover.
    for idx in upper..10_000u32 {
        let p = folder.join(made.segment_name(idx));
        if p.is_file() {
            out.push((idx, p));
        } else {
            break;
        }
    }
    out
}

fn total_take_bytes(folder: &Path, made: Made, manifest: Option<&TakeManifest>) -> u64 {
    segment_paths(folder, made, manifest)
        .into_iter()
        .filter_map(|(_, p)| fs::metadata(p).ok().map(|m| m.len()))
        .sum()
}

fn find_media_tool(worker: &Path, name: &str) -> Option<PathBuf> {
    let exe = format!("{name}{}", std::env::consts::EXE_SUFFIX);
    let mut candidates = Vec::new();
    if let Some(dir) = worker.parent() {
        candidates.push(dir.join(&exe));
        candidates.push(dir.join("engines").join(&exe));
        if let Some(root) = dir.parent().and_then(|p| p.parent()) {
            candidates.push(root.join("vendor").join("ffmpeg").join(&exe));
        }
    }
    candidates.push(
        Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../vendor/ffmpeg")
            .join(&exe),
    );
    candidates.into_iter().find(|p| p.is_file())
}

impl Broker {
    /// Native capture needs a private staging directory covered by startup cleanup.
    pub fn capture_staging(&self) -> PathBuf {
        self.queue.scratch()
    }

    fn capture_root(&self) -> PathBuf {
        if self.keeps_unsaved() {
            self.cache_dir().join("captures")
        } else {
            self.capture_staging().join("captures")
        }
    }

    fn capture_roots(&self) -> impl Iterator<Item = PathBuf> {
        std::iter::once(self.cache_dir().join("captures"))
            .chain(self.scratches().into_iter().map(|p| p.join("captures")))
    }

    fn prepare_captures(&self) -> Result<PathBuf> {
        let root = self.capture_root();
        if let Err(e) = fs::create_dir(&root) {
            if e.kind() != std::io::ErrorKind::AlreadyExists || !fs::symlink_metadata(&root)?.is_dir() {
                return Err(e.into());
            }
        }
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            fs::set_permissions(&root, fs::Permissions::from_mode(0o700))?;
            if fs::metadata(&root)?.permissions().mode() & 0o077 != 0 {
                return Err(FfError::invalid("this drive cannot keep recordings private"));
            }
        }
        Ok(root)
    }

    fn capture_run(&self) -> String {
        self.scratch
            .file_name()
            .unwrap_or_default()
            .to_string_lossy()
            .into_owned()
    }

    fn active_capture(&self, m: &TakeManifest) -> bool {
        m.status == "recording"
            && (m.run_id == self.capture_run()
                || (m.run_id.len() == 32
                    && m.run_id.bytes().all(|b| b.is_ascii_hexdigit())
                    && ff_jobs::notes::goes_on(&self.cache_dir().join("work").join(&m.run_id))))
    }

    fn take_folder(&self, take: &str) -> Result<PathBuf> {
        if take.len() != 32 || !take.bytes().all(|b| b.is_ascii_hexdigit()) {
            return Err(missing("recording"));
        }
        for root in self.capture_roots().chain(std::iter::once(self.scratch.clone())) {
            let folder = root.join(format!("take-{take}"));
            if fs::symlink_metadata(&root).is_ok_and(|m| m.is_dir())
                && fs::symlink_metadata(&folder).is_ok_and(|m| m.is_dir())
            {
                if read_manifest(&folder).is_some_and(|m| m.run_id != self.capture_run() && self.active_capture(&m)) {
                    return Err(FfError::invalid("this recording is active in another window"));
                }
                return Ok(folder);
            }
        }
        Err(missing("recording"))
    }

    fn taken_file(&self, take: &str) -> Result<(PathBuf, Made, PathBuf)> {
        let folder = self.take_folder(take)?;
        if let Some(manifest) = read_manifest(&folder) {
            if !manifest.take.is_empty() && manifest.take != take {
                return Err(FfError::invalid("recording"));
            }
            // Segment 0 may be missing. Later segments are still this take.
            return Ok((folder.join(manifest.made.segment_name(0)), manifest.made, folder));
        }
        let (path, made) = Made::ALL
            .into_iter()
            .map(|m| (folder.join(m.name()), m))
            .find(|(p, _)| p.is_file())
            .ok_or_else(|| missing("recording"))?;
        Ok((path, made, folder))
    }

    /// Marks a take that could not be published, without deleting its segments.
    fn note_unpublished(&self, folder: &Path) {
        let Some(mut manifest) = read_manifest(folder) else {
            return;
        };
        if manifest.status != "recording" && manifest.status != "unsaved" {
            return;
        }
        let found = segment_paths(folder, manifest.made, Some(&manifest));
        if found.is_empty() {
            manifest.status = "incomplete".into();
            let _ = write_manifest(folder, &manifest);
            return;
        }
        let upper = manifest
            .segments
            .max(found.iter().map(|(i, _)| i + 1).max().unwrap_or(1));
        let mut playable = 0u32;
        let mut unverified = 0u32;
        let mut lost = Vec::new();
        for idx in 0..upper {
            let path = folder.join(manifest.made.segment_name(idx));
            if !path.is_file() {
                lost.push(idx);
                continue;
            }
            match self.verdict(&path, manifest.made) {
                Verdict::Playable => playable += 1,
                Verdict::Unverified => unverified += 1,
                Verdict::Unusable => lost.push(idx),
            }
        }
        manifest.lost_segments = lost;
        manifest.status = if playable == 0 && unverified > 0 {
            "recoverable".into()
        } else if playable == 0 {
            "incomplete".into()
        } else if manifest.lost_segments.is_empty() && unverified == 0 {
            "recoverable".into()
        } else {
            "partial".into()
        };
        let _ = write_manifest(folder, &manifest);
    }

    fn live_take(&self, folder: &Path) -> bool {
        read_manifest(folder).is_some_and(|m| self.active_capture(&m))
    }

    /// Validates a single segment file: container magic, and a readable PNG header for pictures.
    fn whole(&self, path: &Path, made: Made) -> Result<()> {
        let mut head = [0; 8];
        fs::File::open(path)?
            .read_exact(&mut head)
            .map_err(|_| FfError::damaged("nothing usable was recorded"))?;
        if !made.begins(&head) {
            return Err(FfError::damaged("nothing usable was recorded"));
        }
        if made == Made::Png && image::image_dimensions(path).is_err() {
            return Err(FfError::damaged("nothing usable was recorded"));
        }
        Ok(())
    }

    /// What a segment file is, for publishing. Missing tools are unverified, never a success.
    fn verdict(&self, path: &Path, made: Made) -> Verdict {
        if self.whole(path, made).is_err() {
            return Verdict::Unusable;
        }
        if made == Made::Png {
            return if image::open(path).is_ok() {
                Verdict::Playable
            } else {
                Verdict::Unusable
            };
        }
        // A header, or a few dozen bytes after it, is not a recording.
        if fs::metadata(path).map(|m| m.len()).unwrap_or(0) < 128 {
            return Verdict::Unusable;
        }
        let Some(ffprobe) = find_media_tool(self.worker_path(), "quirehut-ffprobe") else {
            return Verdict::Unverified;
        };
        let Some(ffmpeg) = find_media_tool(self.worker_path(), "quirehut-ffmpeg") else {
            return Verdict::Unverified;
        };
        let streams = ProcessCommand::new(&ffprobe)
            .args([
                "-v",
                "error",
                "-select_streams",
                "v",
                "-show_entries",
                "stream=codec_name,codec_type",
                "-of",
                "csv=p=0",
            ])
            .arg(path)
            .output();
        let Ok(listed) = streams else {
            return Verdict::Unverified;
        };
        if !listed.status.success() {
            return Verdict::Unusable;
        }
        let text = String::from_utf8_lossy(&listed.stdout);
        let video = text.lines().any(|line| {
            let mut parts = line.split(',');
            let codec = parts.next().unwrap_or("").trim();
            let kind = parts.next().unwrap_or("").trim();
            !codec.is_empty() && kind == "video"
        });
        if !video {
            return Verdict::Unusable;
        }
        // A duration by itself is not enough: decode one real frame.
        let decoded = ProcessCommand::new(&ffmpeg)
            .args(["-v", "error", "-i"])
            .arg(path)
            .args(["-frames:v", "1", "-f", "null", "-"])
            .output();
        match decoded {
            Ok(out) if out.status.success() => Verdict::Playable,
            Ok(_) => Verdict::Unusable,
            Err(_) => Verdict::Unverified,
        }
    }

    /// Returns the playable/publishable output path for a take, assembling multi-segment recordings
    /// via the bundled offline ffmpeg concat demuxer so preview, Save, Copy and Recover all see
    /// the complete recording rather than only segment 0.
    fn resolve_output(&self, folder: &Path, made: Made) -> Result<(PathBuf, Vec<u32>)> {
        let manifest = read_manifest(folder);
        let expected_count = manifest.as_ref().map(|m| m.segments.max(1)).unwrap_or(1);
        let found = segment_paths(folder, made, manifest.as_ref());
        if found.is_empty() {
            return Err(missing("recording"));
        }

        // Later files past the manifest count still belong to the take (a crash during rollover).
        let discovered = segment_paths(folder, made, manifest.as_ref());
        let upper = expected_count.max(discovered.iter().map(|(i, _)| i + 1).max().unwrap_or(0));
        let mut valid_paths = Vec::new();
        let mut lost = Vec::new();
        let mut unverified = false;
        for idx in 0..upper {
            let p = folder.join(made.segment_name(idx));
            if !p.is_file() {
                lost.push(idx);
                continue;
            }
            match self.verdict(&p, made) {
                Verdict::Playable => valid_paths.push(p),
                Verdict::Unverified => unverified = true,
                Verdict::Unusable => lost.push(idx),
            }
        }
        if unverified && valid_paths.is_empty() {
            return Err(FfError::invalid("the recording could not be verified"));
        }
        if valid_paths.is_empty() {
            return Err(FfError::damaged("nothing usable was recorded"));
        }
        if valid_paths.len() == 1 {
            return Ok((valid_paths[0].clone(), lost));
        }

        // Multiple valid segments: assemble into `assembled.<ext>` atomically using bundled ffmpeg.
        let assembled = folder.join(made.assembled_name());
        let needed: u64 = valid_paths
            .iter()
            .filter_map(|p| fs::metadata(p).ok().map(|m| m.len()))
            .sum();
        if ff_export::disk::free(folder).is_some_and(|free| free < needed + SPARE) {
            return Err(FfError::DiskFull);
        }

        let Some(ffmpeg) = find_media_tool(self.worker_path(), "quirehut-ffmpeg") else {
            return Err(FfError::invalid("media assembler unavailable"));
        };

        let list_path = folder.join("concat.txt");
        let mut list_content = String::new();
        for p in &valid_paths {
            let escaped = p.to_string_lossy().replace('\'', "'\\''");
            list_content.push_str(&format!("file '{escaped}'\n"));
        }
        fs::write(&list_path, list_content)?;

        let tmp_out = folder.join(format!("assembled.tmp.{}", made.ext()));
        let _ = fs::remove_file(&tmp_out);
        let mut cmd = ProcessCommand::new(&ffmpeg);
        cmd.args(["-y", "-v", "error", "-f", "concat", "-safe", "0", "-i"])
            .arg(&list_path)
            .args(["-c", "copy"]);
        if made == Made::Mp4 {
            cmd.args(["-movflags", "+faststart"]);
        }
        cmd.arg(&tmp_out);

        let status = cmd.status();
        let _ = fs::remove_file(&list_path);
        match status {
            Ok(s) if s.success() && tmp_out.is_file() && self.verdict(&tmp_out, made) == Verdict::Playable => {
                fs::rename(&tmp_out, &assembled)?;
                Ok((assembled, lost))
            }
            _ => {
                let _ = fs::remove_file(&tmp_out);
                Err(FfError::damaged("recording segments could not be assembled"))
            }
        }
    }

    /// Imports an already-written native capture file (such as a macOS screenshot) into a managed take
    /// without exposing any filesystem path to the interface.
    pub fn import_capture(&self, source: &Path, made_kind: &str, label: Option<String>) -> Result<serde_json::Value> {
        let made = match made_kind {
            "png" => Made::Png,
            "mp4" => Made::Mp4,
            "webm" => Made::Webm,
            _ => return Err(FfError::invalid("capture kind")),
        };
        self.whole(source, made)?;
        let take = ff_jobs::id();
        let root = self.prepare_captures()?;
        let folder = root.join(format!("take-{take}"));
        fs::create_dir(&folder)?;
        let dst = folder.join(made.name());
        fs::copy(source, &dst)?;
        let bytes = fs::metadata(&dst)?.len();
        let (width, height) = if made == Made::Png {
            image::image_dimensions(&dst).unwrap_or((0, 0))
        } else {
            (0, 0)
        };
        let now = now_secs();
        let manifest = TakeManifest {
            schema: MANIFEST_SCHEMA,
            take: take.clone(),
            made,
            status: "unsaved".into(),
            run_id: self.capture_run(),
            created_at: now,
            bytes,
            segments: 1,
            segment_records: vec![SegmentRecord {
                index: 0,
                filename: made.segment_name(0),
                bytes,
                complete: true,
                created_at: now,
            }],
            duration_ms: 0,
            width,
            height,
            label: label.unwrap_or_default(),
            bookmarks: Vec::new(),
            lost_segments: Vec::new(),
            saved_name: None,
        };
        write_manifest(&folder, &manifest)?;
        let file = self.add(vec![dst]).pop();
        Ok(serde_json::json!({
            "take": take,
            "file": file,
            "width": width,
            "height": height,
            "bytes": bytes,
        }))
    }

    /// One step of receiving something the window made. `ask` is JSON; `bytes` belong to a piece.
    pub fn take(&self, ask: &str, bytes: &[u8]) -> Result<serde_json::Value> {
        let step: Step = serde_json::from_str(ask).map_err(|_| FfError::invalid("request"))?;
        match step {
            Step::Start { made, label } => {
                let take = ff_jobs::id();
                let root = self.prepare_captures()?;
                let folder = root.join(format!("take-{take}"));
                fs::create_dir(&folder)?;
                fs::File::create_new(folder.join(made.name()))?;
                let free = ff_export::disk::free(&root);
                let now = now_secs();
                let manifest = TakeManifest {
                    schema: MANIFEST_SCHEMA,
                    take: take.clone(),
                    made,
                    status: "recording".into(),
                    run_id: self.capture_run(),
                    created_at: now,
                    bytes: 0,
                    segments: 1,
                    segment_records: vec![SegmentRecord {
                        index: 0,
                        filename: made.segment_name(0),
                        bytes: 0,
                        complete: false,
                        created_at: now,
                    }],
                    duration_ms: 0,
                    width: 0,
                    height: 0,
                    label: label.unwrap_or_default(),
                    bookmarks: Vec::new(),
                    lost_segments: Vec::new(),
                    saved_name: None,
                };
                write_manifest(&folder, &manifest)?;
                Ok(serde_json::json!({
                    "take": take,
                    "most": made.most(free),
                    "free": free,
                    "segmentLimit": SEGMENT_LIMIT,
                }))
            }
            Step::Segment { take } => {
                let (_first, made, folder) = self.taken_file(&take)?;
                if made == Made::Png {
                    return Err(FfError::invalid("pictures cannot be segmented"));
                }
                let now = now_secs();
                let mut manifest = read_manifest(&folder).unwrap_or(TakeManifest {
                    schema: MANIFEST_SCHEMA,
                    take: take.clone(),
                    made,
                    status: "recording".into(),
                    run_id: self.capture_run(),
                    created_at: now,
                    bytes: total_take_bytes(&folder, made, None),
                    segments: segment_paths(&folder, made, None).len() as u32,
                    segment_records: Vec::new(),
                    duration_ms: 0,
                    width: 0,
                    height: 0,
                    label: String::new(),
                    bookmarks: Vec::new(),
                    lost_segments: Vec::new(),
                    saved_name: None,
                });
                if let Some(last) = manifest.segment_records.last_mut() {
                    last.complete = true;
                }
                let next_index = manifest.segments;
                let seg_name = made.segment_name(next_index);
                let seg_path = folder.join(&seg_name);
                fs::File::create_new(&seg_path)?;
                manifest.segments = next_index + 1;
                manifest.segment_records.push(SegmentRecord {
                    index: next_index,
                    filename: seg_name,
                    bytes: 0,
                    complete: false,
                    created_at: now,
                });
                manifest.bytes = total_take_bytes(&folder, made, Some(&manifest));
                write_manifest(&folder, &manifest)?;
                Ok(serde_json::json!({
                    "segment": next_index,
                    "segments": manifest.segments,
                    "bytes": manifest.bytes,
                }))
            }
            Step::Piece { take, at, segment } => {
                let (first, made, folder) = self.taken_file(&take)?;
                let seg_idx = segment.unwrap_or(0);
                let path = if seg_idx == 0 {
                    first
                } else {
                    folder.join(made.segment_name(seg_idx))
                };
                if !path.is_file() {
                    return Err(missing("recording"));
                }
                let mut file = OpenOptions::new().append(true).open(&path)?;
                let have = file.metadata()?.len();
                if at != have {
                    return Err(FfError::invalid("a piece arrived out of order"));
                }
                let all = have + bytes.len() as u64;
                if bytes.len() > PIECE {
                    return Err(FfError::invalid("the size limit was reached"));
                }
                if made == Made::Png && all > PICTURE {
                    return Err(FfError::invalid("the size limit was reached"));
                }
                if ff_export::disk::free(&folder).is_some_and(|free| free < bytes.len() as u64 + SPARE) {
                    return Err(FfError::DiskFull);
                }
                if let Err(e) = file.write_all(bytes) {
                    // What was complete before stays usable.
                    let _ = file.set_len(have);
                    return Err(e.into());
                }
                if let Some(mut manifest) = read_manifest(&folder) {
                    if let Some(rec) = manifest.segment_records.iter_mut().find(|r| r.index == seg_idx) {
                        rec.bytes = all;
                    }
                    manifest.bytes = total_take_bytes(&folder, made, Some(&manifest));
                    write_manifest(&folder, &manifest)?;
                }
                Ok(all.into())
            }
            Step::Meta {
                take,
                duration_ms,
                width,
                height,
                label,
                bookmarks,
            } => {
                let (_path, _made, folder) = self.taken_file(&take)?;
                if let Some(mut manifest) = read_manifest(&folder) {
                    if let Some(d) = duration_ms {
                        manifest.duration_ms = d;
                    }
                    if let Some(w) = width {
                        manifest.width = w;
                    }
                    if let Some(h) = height {
                        manifest.height = h;
                    }
                    if let Some(l) = label {
                        manifest.label = l;
                    }
                    if let Some(b) = bookmarks {
                        manifest.bookmarks = b;
                    }
                    write_manifest(&folder, &manifest)?;
                }
                Ok(serde_json::Value::Null)
            }
            Step::Keep { take } => {
                let (_first, made, folder) = self.taken_file(&take)?;
                let (output, lost) = match self.resolve_output(&folder, made) {
                    Ok(found) => found,
                    Err(e) => {
                        self.note_unpublished(&folder);
                        return Err(e);
                    }
                };
                if let Some(mut manifest) = read_manifest(&folder) {
                    for rec in &mut manifest.segment_records {
                        rec.complete = !lost.contains(&rec.index);
                    }
                    manifest.lost_segments = lost.clone();
                    manifest.status = if lost.is_empty() {
                        "unsaved".into()
                    } else {
                        "partial".into()
                    };
                    manifest.bytes = fs::metadata(&output)
                        .map(|m| m.len())
                        .unwrap_or_else(|_| total_take_bytes(&folder, made, Some(&manifest)));
                    if made == Made::Png && (manifest.width == 0 || manifest.height == 0) {
                        if let Ok((w, h)) = image::image_dimensions(&output) {
                            manifest.width = w;
                            manifest.height = h;
                        }
                    }
                    write_manifest(&folder, &manifest)?;
                }
                serde_json::to_value(self.add(vec![output]).pop()).map_err(|_| FfError::invalid("reply"))
            }
            Step::Save { take, name } => {
                let (_first, made, folder) = self.taken_file(&take)?;
                let (output, lost) = match self.resolve_output(&folder, made) {
                    Ok(found) => found,
                    Err(e) => {
                        self.note_unpublished(&folder);
                        return Err(e);
                    }
                };
                let default_name = name
                    .as_deref()
                    .filter(|s| !s.trim().is_empty())
                    .unwrap_or_else(|| made.name());
                let Some(to) = self.shell.pick_save(default_name) else {
                    return Ok(serde_json::Value::Null);
                };
                let dst_folder = to.parent().ok_or_else(|| missing("destination"))?;
                let dst_name = to.file_name().ok_or_else(|| missing("destination"))?.to_string_lossy();
                let needed = fs::metadata(&output).map(|m| m.len()).unwrap_or(0);
                ff_export::disk::room(dst_folder, needed, true)?;
                // The dialog has asked before anything is replaced.
                let Outcome::Saved(saved) = publish(&output, dst_folder, &dst_name, Conflict::Replace, &[])? else {
                    return Err(FfError::DestinationExists);
                };
                if let Some(mut manifest) = read_manifest(&folder) {
                    manifest.lost_segments = lost.clone();
                    // A partial copy is labelled as partial. The original segments stay for another try.
                    manifest.status = if lost.is_empty() {
                        "saved".into()
                    } else {
                        "partial".into()
                    };
                    manifest.saved_name = Some(dst_name.to_string());
                    let _ = write_manifest(&folder, &manifest);
                }
                self.history.add(std::slice::from_ref(&saved), Visit::Saved);
                serde_json::to_value(self.add(vec![saved]).pop()).map_err(|_| FfError::invalid("reply"))
            }
            Step::Copy { take, file } => {
                let (_first, made, folder) = self.taken_file(&take)?;
                let (output, _lost) = match self.resolve_output(&folder, made) {
                    Ok(found) => found,
                    Err(e) => {
                        self.note_unpublished(&folder);
                        return Err(e);
                    }
                };
                if !file && made == Made::Png {
                    let img = image::open(&output)
                        .map_err(|_| FfError::damaged("picture"))?
                        .to_rgba8();
                    let (w, h) = img.dimensions();
                    self.shell.copy_picture(w, h, img.into_raw())?;
                } else {
                    self.shell.copy_file(&output)?;
                }
                Ok(serde_json::json!({ "copied": true }))
            }
            Step::List {} => {
                let mut items = Vec::new();
                for root in self.capture_roots() {
                    if !fs::symlink_metadata(&root).is_ok_and(|m| m.is_dir()) {
                        continue;
                    }
                    let Ok(entries) = fs::read_dir(&root) else {
                        continue;
                    };
                    for entry in entries.flatten() {
                        if !entry.file_type().is_ok_and(|t| t.is_dir()) {
                            continue;
                        }
                        let folder = entry.path();
                        let Some(name) = folder.file_name().and_then(|s| s.to_str()) else {
                            continue;
                        };
                        let Some(take_id) = name.strip_prefix("take-") else {
                            continue;
                        };
                        if let Some(mut manifest) = read_manifest(&folder) {
                            let is_active = self.active_capture(&manifest);
                            if !is_active {
                                let found = segment_paths(&folder, manifest.made, Some(&manifest));
                                let mut playable = 0usize;
                                let mut unverified = 0usize;
                                for (_, path) in &found {
                                    match self.verdict(path, manifest.made) {
                                        Verdict::Playable => playable += 1,
                                        Verdict::Unverified => unverified += 1,
                                        Verdict::Unusable => {}
                                    }
                                }
                                // The response tells the truth. A listing does not rewrite the manifest.
                                if manifest.status == "recording" {
                                    manifest.status = if playable == 0 && unverified > 0 {
                                        "recoverable".into()
                                    } else if playable == 0 {
                                        "incomplete".into()
                                    } else if (playable as u32) < manifest.segments {
                                        "partial".into()
                                    } else {
                                        "recoverable".into()
                                    };
                                } else if playable == 0 && unverified == 0 && manifest.status != "saved" {
                                    manifest.status = "incomplete".into();
                                }
                            }
                            items.push(serde_json::json!({
                                "take": take_id,
                                "kind": manifest.made.kind(),
                                "made": manifest.made,
                                "status": manifest.status,
                                "active": is_active,
                                "createdAt": manifest.created_at,
                                "bytes": manifest.bytes,
                                "segments": manifest.segments,
                                "durationMs": manifest.duration_ms,
                                "width": manifest.width,
                                "height": manifest.height,
                                "label": manifest.label,
                                "bookmarks": manifest.bookmarks,
                                "lostSegments": manifest.lost_segments,
                                "savedName": manifest.saved_name,
                            }));
                        }
                    }
                }
                items.sort_by(|a, b| {
                    let ta = a["createdAt"].as_u64().unwrap_or(0);
                    let tb = b["createdAt"].as_u64().unwrap_or(0);
                    tb.cmp(&ta)
                });
                Ok(serde_json::Value::Array(items))
            }
            Step::Recover { take } => {
                let (_first, made, folder) = self.taken_file(&take)?;
                if self.live_take(&folder) {
                    return Err(FfError::invalid("this recording is still in progress"));
                }
                let (output, lost) = match self.resolve_output(&folder, made) {
                    Ok(found) => found,
                    Err(e) => {
                        self.note_unpublished(&folder);
                        return Err(e);
                    }
                };
                let mut manifest = read_manifest(&folder);
                if let Some(ref mut m) = manifest {
                    m.lost_segments = lost.clone();
                    if m.status == "recording" {
                        m.status = if lost.is_empty() {
                            "recoverable".into()
                        } else {
                            "partial".into()
                        };
                        let _ = write_manifest(&folder, m);
                    }
                }
                let file = self.add(vec![output]).pop();
                Ok(serde_json::json!({
                    "take": take,
                    "file": file,
                    "lostSegments": lost,
                    "manifest": manifest,
                }))
            }
            Step::Status {} => {
                let root = self.capture_root();

                let free = ff_export::disk::free(&root);
                let mut total = 0usize;
                let mut unsaved = 0usize;
                for root in self.capture_roots() {
                    if !fs::symlink_metadata(&root).is_ok_and(|m| m.is_dir()) {
                        continue;
                    }
                    let Ok(entries) = fs::read_dir(&root) else {
                        continue;
                    };
                    for entry in entries.flatten() {
                        if !entry.file_type().is_ok_and(|t| t.is_dir()) {
                            continue;
                        }
                        if let Some(m) = read_manifest(&entry.path()) {
                            total += 1;
                            if m.status != "saved" {
                                unsaved += 1;
                            }
                        }
                    }
                }
                Ok(serde_json::json!({
                    "freeBytes": free,
                    "spareBytes": SPARE,
                    "segmentLimit": SEGMENT_LIMIT,
                    "takesCount": total,
                    "unsavedCount": unsaved,
                }))
            }
            Step::Drop { take, release } => {
                let folder = self.take_folder(&take)?;
                if self.live_take(&folder) && !release {
                    return Err(FfError::invalid("this recording is still in progress"));
                }
                if folder.exists() {
                    fs::remove_dir_all(folder)?;
                }
                Ok(serde_json::Value::Null)
            }
        }
    }
}
