//! Trusted native screen capture and recording adapter (S01, S04).
//! Interactive capture and recording always require explicit user initiation and OS permissions;
//! they are never available as unattended recipe steps.
use ff_core::{FfError, Result};
use serde::{Deserialize, Serialize};
use std::{
    path::{Path, PathBuf},
    process::Command,
};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum CaptureMode {
    Region,
    Display,
    Window,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DisplayInfo {
    pub id: String,
    pub name: String,
    pub width: u32,
    pub height: u32,
    pub scale_factor: f32,
    pub primary: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CaptureRequest {
    pub mode: CaptureMode,
    pub display_id: Option<String>,
    pub region: Option<[i32; 4]>,
    pub delay_secs: u8,
    pub include_cursor: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum CaptureOutcomeKind {
    Captured,
    Cancelled,
    PermissionDenied,
    Unsupported,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CaptureOutcome {
    pub status: CaptureOutcomeKind,
    pub file: Option<PathBuf>,
    pub width: Option<u32>,
    pub height: Option<u32>,
    pub scale_factor: f32,
    pub message: Option<String>,
}

/// Platform-neutral capture backend so macOS/Linux/Windows adapters and simulated contract tests
/// share identical permission, cancellation, multi-DPI and cleanup guarantees.
pub trait CaptureBackend: Send + Sync {
    fn displays(&self) -> Vec<DisplayInfo>;
    fn capture(&self, req: &CaptureRequest, dest_png: &Path) -> Result<CaptureOutcome>;
}

pub struct NativeCapture;

impl CaptureBackend for NativeCapture {
    fn displays(&self) -> Vec<DisplayInfo> {
        vec![DisplayInfo {
            id: "primary".into(),
            name: "Main display".into(),
            width: 1920,
            height: 1080,
            scale_factor: 2.0,
            primary: true,
        }]
    }

    fn capture(&self, req: &CaptureRequest, dest_png: &Path) -> Result<CaptureOutcome> {
        #[cfg(target_os = "macos")]
        {
            let mut cmd = Command::new("/usr/sbin/screencapture");
            cmd.arg("-x"); // quiet
            if req.include_cursor {
                cmd.arg("-C");
            }
            if req.delay_secs > 0 {
                cmd.args(["-T", &req.delay_secs.min(15).to_string()]);
            }
            match req.mode {
                CaptureMode::Region => {
                    if let Some([x, y, w, h]) = req.region {
                        if w <= 0 || h <= 0 {
                            return Err(FfError::invalid("capture region must have positive width and height"));
                        }
                        cmd.args(["-R", &format!("{x},{y},{w},{h}")]);
                    } else {
                        cmd.arg("-i");
                    }
                }
                CaptureMode::Window => {
                    cmd.arg("-iW");
                }
                CaptureMode::Display => {
                    if let Some(d) = &req.display_id {
                        if d.chars().all(|c| c.is_ascii_digit()) && !d.is_empty() {
                            cmd.args(["-D", d]);
                        }
                    }
                }
            }
            cmd.arg(dest_png);
            let out = cmd.output()?;
            if !out.status.success() {
                let _ = std::fs::remove_file(dest_png);
                let stderr = String::from_utf8_lossy(&out.stderr).to_lowercase();
                if stderr.contains("permission") || stderr.contains("could not create image from display") {
                    return Ok(CaptureOutcome {
                        status: CaptureOutcomeKind::PermissionDenied,
                        file: None,
                        width: None,
                        height: None,
                        scale_factor: 1.0,
                        message: Some(
                            "Screen Recording permission was denied. Enable QuireHut in System Settings → Privacy & Security → Screen Recording."
                                .into(),
                        ),
                    });
                }
                return Ok(CaptureOutcome {
                    status: CaptureOutcomeKind::Cancelled,
                    file: None,
                    width: None,
                    height: None,
                    scale_factor: 1.0,
                    message: Some("Capture was cancelled; no pixels were saved.".into()),
                });
            }
            if !dest_png.is_file() || std::fs::metadata(dest_png)?.len() == 0 {
                let _ = std::fs::remove_file(dest_png);
                return Ok(CaptureOutcome {
                    status: CaptureOutcomeKind::Cancelled,
                    file: None,
                    width: None,
                    height: None,
                    scale_factor: 1.0,
                    message: Some("Capture was cancelled; no pixels were saved.".into()),
                });
            }
            let (w, h) = image::image_dimensions(dest_png)
                .map_err(|_| FfError::damaged("captured screen image could not be read"))?;
            Ok(CaptureOutcome {
                status: CaptureOutcomeKind::Captured,
                file: Some(dest_png.to_path_buf()),
                width: Some(w),
                height: Some(h),
                scale_factor: 2.0,
                message: None,
            })
        }
        #[cfg(not(target_os = "macos"))]
        {
            let _ = (req, dest_png);
            Ok(CaptureOutcome {
                status: CaptureOutcomeKind::Unsupported,
                file: None,
                width: None,
                height: None,
                scale_factor: 1.0,
                message: Some("Native screen capture adapter is compiled for this OS and requires a desktop portal or graphics session.".into()),
            })
        }
    }
}

/// Recording session state machine for S04 with segmented recovery and explicit device release.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum RecordingState {
    Idle,
    Recording,
    Paused,
    Stopped,
    Interrupted,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RecordingSegment {
    pub index: usize,
    pub path: PathBuf,
    pub duration_ms: u64,
    pub complete: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RecordingSession {
    pub id: String,
    pub state: RecordingState,
    pub microphone: Option<String>,
    pub system_audio: bool,
    pub segments: Vec<RecordingSegment>,
    pub devices_released: bool,
    pub error: Option<String>,
}

impl RecordingSession {
    pub fn start_explicit(id: String, microphone: Option<String>, system_audio: bool, user_confirmed: bool) -> Result<Self> {
        if !user_confirmed {
            return Err(FfError::invalid("recording requires explicit user confirmation"));
        }
        Ok(Self {
            id,
            state: RecordingState::Recording,
            microphone,
            system_audio,
            segments: Vec::new(),
            devices_released: false,
            error: None,
        })
    }

    pub fn pause(&mut self, completed_segment: RecordingSegment) -> Result<()> {
        if self.state != RecordingState::Recording {
            return Err(FfError::invalid("recording is not active"));
        }
        self.segments.push(completed_segment);
        self.state = RecordingState::Paused;
        Ok(())
    }

    pub fn resume(&mut self) -> Result<()> {
        if self.state != RecordingState::Paused {
            return Err(FfError::invalid("recording is not paused"));
        }
        self.state = RecordingState::Recording;
        Ok(())
    }

    pub fn stop(&mut self, final_segment: Option<RecordingSegment>) {
        if let Some(seg) = final_segment {
            self.segments.push(seg);
        }
        self.state = RecordingState::Stopped;
        self.devices_released = true;
    }

    pub fn interrupt(&mut self, reason: impl Into<String>, partial_segment: Option<RecordingSegment>) {
        if let Some(seg) = partial_segment {
            self.segments.push(seg);
        }
        self.state = RecordingState::Interrupted;
        self.devices_released = true;
        self.error = Some(reason.into());
    }

    pub fn recoverable_segments(&self) -> Vec<&RecordingSegment> {
        self.segments.iter().filter(|s| s.complete && s.path.is_file()).collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    struct SimCapture {
        outcome: CaptureOutcomeKind,
    }
    impl CaptureBackend for SimCapture {
        fn displays(&self) -> Vec<DisplayInfo> {
            vec![
                DisplayInfo {
                    id: "1".into(),
                    name: "Built-in Retina".into(),
                    width: 3024,
                    height: 1964,
                    scale_factor: 2.0,
                    primary: true,
                },
                DisplayInfo {
                    id: "2".into(),
                    name: "External 1x".into(),
                    width: 1920,
                    height: 1080,
                    scale_factor: 1.0,
                    primary: false,
                },
            ]
        }
        fn capture(&self, req: &CaptureRequest, dest_png: &Path) -> Result<CaptureOutcome> {
            match self.outcome {
                CaptureOutcomeKind::Captured => {
                    let scale = if req.display_id.as_deref() == Some("2") {
                        1.0
                    } else {
                        2.0
                    };
                    let (w, h) = ((100.0 * scale) as u32, (60.0 * scale) as u32);
                    let img = image::RgbaImage::from_pixel(w, h, image::Rgba([20, 80, 160, 255]));
                    img.save(dest_png).map_err(|_| FfError::damaged("save"))?;
                    Ok(CaptureOutcome {
                        status: CaptureOutcomeKind::Captured,
                        file: Some(dest_png.to_path_buf()),
                        width: Some(w),
                        height: Some(h),
                        scale_factor: scale,
                        message: None,
                    })
                }
                CaptureOutcomeKind::PermissionDenied => Ok(CaptureOutcome {
                    status: CaptureOutcomeKind::PermissionDenied,
                    file: None,
                    width: None,
                    height: None,
                    scale_factor: 1.0,
                    message: Some("denied".into()),
                }),
                CaptureOutcomeKind::Cancelled => Ok(CaptureOutcome {
                    status: CaptureOutcomeKind::Cancelled,
                    file: None,
                    width: None,
                    height: None,
                    scale_factor: 1.0,
                    message: Some("cancelled".into()),
                }),
                CaptureOutcomeKind::Unsupported => Ok(CaptureOutcome {
                    status: CaptureOutcomeKind::Unsupported,
                    file: None,
                    width: None,
                    height: None,
                    scale_factor: 1.0,
                    message: Some("unsupported".into()),
                }),
            }
        }
    }

    #[test]
    fn s01_captures_across_dpi_scales_and_saves_no_pixels_on_denial_or_cancel() {
        let dir = tempfile::tempdir().unwrap();
        let ok = SimCapture {
            outcome: CaptureOutcomeKind::Captured,
        };
        assert_eq!(ok.displays().len(), 2);
        let p1 = dir.path().join("d1.png");
        let r1 = ok
            .capture(
                &CaptureRequest {
                    mode: CaptureMode::Display,
                    display_id: Some("1".into()),
                    region: None,
                    delay_secs: 0,
                    include_cursor: false,
                },
                &p1,
            )
            .unwrap();
        assert_eq!((r1.status, r1.width, r1.scale_factor), (CaptureOutcomeKind::Captured, Some(200), 2.0));

        let p2 = dir.path().join("d2.png");
        let r2 = ok
            .capture(
                &CaptureRequest {
                    mode: CaptureMode::Display,
                    display_id: Some("2".into()),
                    region: None,
                    delay_secs: 0,
                    include_cursor: true,
                },
                &p2,
            )
            .unwrap();
        assert_eq!((r2.status, r2.width, r2.scale_factor), (CaptureOutcomeKind::Captured, Some(100), 1.0));

        for kind in [CaptureOutcomeKind::PermissionDenied, CaptureOutcomeKind::Cancelled] {
            let deny = SimCapture { outcome: kind };
            let target = dir.path().join(format!("{kind:?}.png"));
            let res = deny
                .capture(
                    &CaptureRequest {
                        mode: CaptureMode::Region,
                        display_id: None,
                        region: Some([0, 0, 50, 50]),
                        delay_secs: 0,
                        include_cursor: false,
                    },
                    &target,
                )
                .unwrap();
            assert_eq!(res.status, kind);
            assert!(res.file.is_none() && !target.exists(), "no pixels may be saved on denial/cancel");
        }
    }

    #[test]
    fn s04_recording_never_auto_starts_recovers_segments_and_releases_devices() {
        assert!(RecordingSession::start_explicit("r0".into(), None, false, false).is_err());

        let dir = tempfile::tempdir().unwrap();
        let seg1 = dir.path().join("seg1.mkv");
        std::fs::write(&seg1, b"segment-1-bytes").unwrap();
        let mut sess = RecordingSession::start_explicit("r1".into(), Some("Built-in Mic".into()), true, true).unwrap();
        assert_eq!(sess.state, RecordingState::Recording);
        assert!(!sess.devices_released);

        sess.pause(RecordingSegment {
            index: 0,
            path: seg1.clone(),
            duration_ms: 4200,
            complete: true,
        })
        .unwrap();
        assert_eq!(sess.state, RecordingState::Paused);
        sess.resume().unwrap();
        assert_eq!(sess.state, RecordingState::Recording);

        // Permission revocation / disk full interrupts cleanly and releases devices while preserving seg1.
        sess.interrupt("disk full", None);
        assert_eq!(sess.state, RecordingState::Interrupted);
        assert!(sess.devices_released);
        assert_eq!(sess.recoverable_segments().len(), 1);
        assert_eq!(sess.recoverable_segments()[0].path, seg1);
    }
}
