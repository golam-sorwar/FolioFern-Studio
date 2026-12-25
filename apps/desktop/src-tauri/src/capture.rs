//! Native screen capture, monitor discovery, floating recording controller and shared session state.
use ff_broker::Broker;
use ff_core::FfError;
use serde::{Deserialize, Serialize};
use std::sync::{Arc, Mutex};
use tauri::{AppHandle, Emitter, Manager, State, WebviewUrl, WebviewWindow, WebviewWindowBuilder, WindowEvent};

/// Authoritative capture session snapshot shared across the main window, floating controller,
/// native menu bar and system tray.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CaptureSessionState {
    #[serde(default)]
    pub session_id: String,
    pub phase: String,
    pub elapsed_ms: u64,
    pub bytes: u64,
    pub mic_on: bool,
    pub mic_muted: bool,
    pub computer_audio: String,
    pub camera_on: bool,
    pub draw_mode: bool,
    pub source_label: String,
    pub controller_open: bool,
    pub excluded_from_capture: bool,
    #[serde(default)]
    pub protection_applied: bool,
}

#[derive(Default)]
pub struct CaptureSession(pub Mutex<CaptureSessionState>);

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct MonitorInfo {
    pub index: usize,
    pub name: String,
    pub x: i32,
    pub y: i32,
    pub width: u32,
    pub height: u32,
    pub scale_factor: f64,
    pub primary: bool,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct NativeCapabilities {
    pub os: &'static str,
    pub native_screenshot: bool,
    pub native_area_screenshot: bool,
    pub native_window_screenshot: bool,
    pub native_display_screenshot: bool,
    pub native_pointer_option: bool,
    pub native_shadow_option: bool,
    pub floating_controller: bool,
    pub controller_exclusion_guaranteed: bool,
    pub clipboard_image: bool,
    pub clipboard_file: bool,
    pub native_screen_recorder: bool,
    pub system_audio_native: bool,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ShotRect {
    pub x: i32,
    pub y: i32,
    pub w: u32,
    pub h: u32,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct NativeShotRequest {
    pub mode: String,
    #[serde(default)]
    pub display: Option<usize>,
    #[serde(default)]
    pub rect: Option<ShotRect>,
    #[serde(default)]
    pub include_pointer: bool,
    #[serde(default = "yes")]
    pub include_shadow: bool,
    #[serde(default = "yes")]
    pub hide_window: bool,
    #[serde(default)]
    pub delay_seconds: u32,
    #[serde(default)]
    pub label: Option<String>,
}

fn yes() -> bool {
    true
}

/// Reads every decoded choice. Both platforms use this so a request is checked the same way,
/// including where the system screenshot tool is absent.
fn shot_summary(request: &NativeShotRequest) -> Result<String, FfError> {
    let mode = match request.mode.as_str() {
        "area" | "window" | "display" => request.mode.as_str(),
        _ => return Err(FfError::invalid("choose area, window or display")),
    };
    if request.delay_seconds > 10 {
        return Err(FfError::invalid("the delay can be at most 10 seconds"));
    }
    let area = match &request.rect {
        Some(rect) if rect.w == 0 || rect.h == 0 => return Err(FfError::invalid("the selected area is empty")),
        Some(rect) => format!(" {},{} {}×{}", rect.x, rect.y, rect.w, rect.h),
        None => String::new(),
    };
    if mode == "display" && request.display.is_some_and(|index| index > 32) {
        return Err(FfError::invalid("that display is not available"));
    }
    let display = request
        .display
        .map(|index| format!(" display {index}"))
        .unwrap_or_default();
    let pointer = if request.include_pointer {
        "pointer on"
    } else {
        "pointer off"
    };
    let shadow = if request.include_shadow {
        "shadow on"
    } else {
        "shadow off"
    };
    let window = if request.hide_window {
        "hide this window"
    } else {
        "keep this window"
    };
    let name = request.label.as_deref().unwrap_or("screenshot");
    if name.chars().count() > 120 {
        return Err(FfError::invalid("the name is too long"));
    }
    Ok(format!(
        "{name}: {mode}{area}{display}, {pointer}, {shadow}, {window}, delay {}s",
        request.delay_seconds
    ))
}

#[cfg(any(test, not(target_os = "macos")))]
fn unsupported_native_shot(summary: &str) -> FfError {
    FfError::invalid(format!("native screenshot is not available on this system ({summary})"))
}

pub fn allowed_control_action(action: &str) -> bool {
    matches!(
        action,
        "pause"
            | "resume"
            | "toggle-pause"
            | "stop"
            | "discard"
            | "toggle-mic"
            | "toggle-camera"
            | "toggle-draw"
            | "bookmark"
            | "show-main"
            | "hide-controller"
            | "take-screenshot"
            | "capture-area"
            | "start-recording"
    )
}

pub fn resolve_toggle_action(phase: &str, action: &str) -> Option<&'static str> {
    match action {
        "toggle-pause" => match phase {
            "recording" => Some("pause"),
            "paused" => Some("resume"),
            _ => None,
        },
        "pause" if phase == "recording" => Some("pause"),
        "resume" if phase == "paused" => Some("resume"),
        "pause" | "resume" => None,
        "stop" => Some("stop"),
        "discard" => Some("discard"),
        "toggle-mic" => Some("toggle-mic"),
        "toggle-camera" => Some("toggle-camera"),
        "toggle-draw" => Some("toggle-draw"),
        "bookmark" => Some("bookmark"),
        "take-screenshot" => Some("take-screenshot"),
        "capture-area" => Some("capture-area"),
        "start-recording" => Some("start-recording"),
        _ => None,
    }
}

pub fn detect_capabilities() -> NativeCapabilities {
    let has_macos_screencapture =
        cfg!(target_os = "macos") && std::path::Path::new("/usr/sbin/screencapture").is_file();
    NativeCapabilities {
        os: std::env::consts::OS,
        native_screenshot: has_macos_screencapture,
        native_area_screenshot: has_macos_screencapture,
        native_window_screenshot: has_macos_screencapture,
        native_display_screenshot: has_macos_screencapture,
        native_pointer_option: has_macos_screencapture,
        native_shadow_option: has_macos_screencapture,
        floating_controller: true,
        // Never promise exclusion solely from an OS build flag; real visibility depends on the backend and source.
        controller_exclusion_guaranteed: false,
        clipboard_image: true,
        clipboard_file: true,
        native_screen_recorder: false,
        system_audio_native: false,
    }
}

#[tauri::command]
pub fn capture_capabilities() -> NativeCapabilities {
    detect_capabilities()
}

#[tauri::command]
pub fn capture_monitors(window: WebviewWindow) -> Result<Vec<MonitorInfo>, FfError> {
    let primary = window.primary_monitor().ok().flatten();
    let list = window.available_monitors().map_err(|_| FfError::invalid("monitors"))?;
    Ok(list
        .into_iter()
        .enumerate()
        .map(|(i, m)| {
            let pos = m.position();
            let sz = m.size();
            let is_primary = primary
                .as_ref()
                .is_some_and(|p| p.position().x == pos.x && p.position().y == pos.y && p.size() == sz);
            MonitorInfo {
                index: i + 1,
                name: m
                    .name()
                    .map(|s| s.to_string())
                    .unwrap_or_else(|| format!("Display {}", i + 1)),
                x: pos.x,
                y: pos.y,
                width: sz.width,
                height: sz.height,
                scale_factor: m.scale_factor(),
                primary: is_primary,
            }
        })
        .collect())
}

#[tauri::command]
pub fn capture_state(session: State<'_, CaptureSession>) -> CaptureSessionState {
    session.0.lock().unwrap_or_else(|e| e.into_inner()).clone()
}

#[tauri::command]
pub fn capture_sync_state(
    app: AppHandle,
    session: State<'_, CaptureSession>,
    mut state: CaptureSessionState,
) -> Result<(), FfError> {
    let mut guard = session.0.lock().unwrap_or_else(|e| e.into_inner());
    state.controller_open = app.get_webview_window("capture-controller").is_some();
    state.protection_applied = guard.protection_applied && state.controller_open;
    state.excluded_from_capture = false;
    *guard = state.clone();
    drop(guard);
    if let Some(ctrl) = app.get_webview_window("capture-controller") {
        let _ = ctrl.emit("capture-state", &state);
    }
    Ok(())
}

#[tauri::command]
pub fn capture_control(
    app: AppHandle,
    session: State<'_, CaptureSession>,
    action: String,
    session_id: Option<String>,
) -> Result<(), FfError> {
    if !allowed_control_action(&action) {
        return Err(FfError::invalid("capture action"));
    }
    if action == "show-main" {
        if let Some(main) = app.get_webview_window("main") {
            let _ = main.show();
            let _ = main.unminimize();
            let _ = main.set_focus();
        }
        return Ok(());
    }
    if action == "hide-controller" {
        if let Some(ctrl) = app.get_webview_window("capture-controller") {
            let _ = ctrl.close();
        }
        return Ok(());
    }
    let guard = session.0.lock().unwrap_or_else(|e| e.into_inner());
    if let Some(ref sid) = session_id {
        if !sid.is_empty() && !guard.session_id.is_empty() && sid != &guard.session_id {
            return Err(FfError::invalid("stale capture session"));
        }
    }
    let Some(resolved) = resolve_toggle_action(&guard.phase, &action) else {
        return Ok(());
    };
    drop(guard);
    if let Some(main) = app.get_webview_window("main") {
        let _ = main.emit("capture-action", resolved.to_owned());
    }
    Ok(())
}

#[tauri::command]
pub fn capture_controller(app: AppHandle, session: State<'_, CaptureSession>, open: bool) -> Result<bool, FfError> {
    if !open {
        if let Some(ctrl) = app.get_webview_window("capture-controller") {
            let _ = ctrl.close();
        }
        let mut guard = session.0.lock().unwrap_or_else(|e| e.into_inner());
        guard.controller_open = false;
        guard.protection_applied = false;
        return Ok(false);
    }
    if let Some(ctrl) = app.get_webview_window("capture-controller") {
        let _ = ctrl.show();
        return Ok(true);
    }
    let url = WebviewUrl::App("index.html?window=capture-controller".into());
    let win = WebviewWindowBuilder::new(&app, "capture-controller", url)
        .title("QuireHut Recording")
        .inner_size(460.0, 56.0)
        .resizable(false)
        .decorations(false)
        .always_on_top(true)
        .skip_taskbar(true)
        .focused(false)
        .visible(true)
        .build()
        .map_err(|_| FfError::invalid("controller window"))?;
    let protected = win.set_content_protected(true).is_ok();
    let handle = app.clone();
    win.on_window_event(move |event| {
        if let WindowEvent::Destroyed = event {
            if let Some(s) = handle.try_state::<CaptureSession>() {
                let mut guard = s.0.lock().unwrap_or_else(|e| e.into_inner());
                guard.controller_open = false;
                guard.protection_applied = false;
                let active = matches!(guard.phase.as_str(), "recording" | "paused");
                drop(guard);
                // Keep a reachable stop control when the floating bar closes mid-recording.
                if active {
                    if let Some(main) = handle.get_webview_window("main") {
                        let _ = main.show();
                        let _ = main.unminimize();
                    }
                }
            }
        }
    });
    let mut guard = session.0.lock().unwrap_or_else(|e| e.into_inner());
    guard.controller_open = true;
    guard.protection_applied = protected;
    Ok(true)
}

#[tauri::command]
pub fn capture_window_visibility(
    app: AppHandle,
    session: State<'_, CaptureSession>,
    visible: bool,
) -> Result<bool, FfError> {
    if let Some(main) = app.get_webview_window("main") {
        if visible {
            let _ = main.show();
            let _ = main.unminimize();
            let _ = main.set_focus();
            return Ok(true);
        }
        // Only minimize when the floating controller is confirmed open so a stop control stays reachable.
        let guard = session.0.lock().unwrap_or_else(|e| e.into_inner());
        let has_controller = guard.controller_open && app.get_webview_window("capture-controller").is_some();
        drop(guard);
        if !has_controller {
            return Ok(false);
        }
        let _ = main.minimize();
        return Ok(true);
    }
    Ok(false)
}

#[cfg(not(target_os = "macos"))]
#[tauri::command]
pub async fn capture_native_shot(
    _app: AppHandle,
    _broker: State<'_, Arc<Broker>>,
    request: NativeShotRequest,
) -> Result<serde_json::Value, FfError> {
    let summary = shot_summary(&request)?;
    Err(unsupported_native_shot(&summary))
}

#[cfg(target_os = "macos")]
#[tauri::command]
pub async fn capture_native_shot(
    app: AppHandle,
    broker: State<'_, Arc<Broker>>,
    request: NativeShotRequest,
) -> Result<serde_json::Value, FfError> {
    shot_summary(&request)?;
    let was_visible = app
        .get_webview_window("main")
        .and_then(|w| w.is_visible().ok())
        .unwrap_or(true);
    if request.hide_window {
        if let Some(main) = app.get_webview_window("main") {
            let _ = main.hide();
        }
        tokio::time::sleep(std::time::Duration::from_millis(220)).await;
    }
    let b = broker.inner().clone();
    let req = request.clone();
    let result = tauri::async_runtime::spawn_blocking(move || run_macos_screencapture(&b, &req))
        .await
        .map_err(|_| FfError::WorkerCrashed)?;
    if request.hide_window && was_visible {
        if let Some(main) = app.get_webview_window("main") {
            let _ = main.show();
            let _ = main.unminimize();
            let _ = main.set_focus();
        }
    }
    result
}

#[cfg(target_os = "macos")]
fn build_macos_screencapture_args(req: &NativeShotRequest, out_path: &std::path::Path) -> Vec<String> {
    let mut args = vec!["-x".to_owned(), "-t".to_owned(), "png".to_owned()];
    if req.include_pointer {
        args.push("-C".to_owned());
    }
    if !req.include_shadow {
        args.push("-o".to_owned());
    }
    if req.delay_seconds > 0 && req.delay_seconds <= 10 && req.mode == "display" {
        args.push("-T".to_owned());
        args.push(req.delay_seconds.to_string());
    }
    match req.mode.as_str() {
        "area" => {
            if let Some(ref r) = req.rect {
                args.push("-R".to_owned());
                args.push(format!("{},{},{},{}", r.x, r.y, r.w.max(1), r.h.max(1)));
            } else {
                args.push("-i".to_owned());
            }
        }
        "window" => {
            args.push("-i".to_owned());
            args.push("-W".to_owned());
        }
        "display" => {
            if let Some(d) = req.display {
                if d >= 1 {
                    args.push("-D".to_owned());
                    args.push(d.to_string());
                }
            }
        }
        _ => {
            args.push("-i".to_owned());
        }
    }
    args.push(out_path.to_string_lossy().into_owned());
    args
}

#[cfg(target_os = "macos")]
fn run_macos_screencapture(broker: &Broker, req: &NativeShotRequest) -> Result<serde_json::Value, FfError> {
    let staging = tempfile::Builder::new()
        .prefix("shot-")
        .tempdir_in(broker.capture_staging())?;
    let tmp_path = staging.path().join("screen.png");
    let args = build_macos_screencapture_args(req, &tmp_path);
    let status = std::process::Command::new("/usr/sbin/screencapture")
        .args(&args)
        .status()
        .map_err(|_| FfError::invalid("screencapture unavailable"))?;

    if !tmp_path.is_file() || std::fs::metadata(&tmp_path).map(|m| m.len()).unwrap_or(0) == 0 {
        if status.success() || status.code() == Some(1) {
            return Ok(serde_json::Value::Null);
        }
        return Err(FfError::invalid("screen capture failed"));
    }

    broker.import_capture(&tmp_path, "png", req.label.clone())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn controller_only_accepts_minimal_capture_actions() {
        for ok in [
            "pause",
            "resume",
            "stop",
            "discard",
            "toggle-mic",
            "toggle-camera",
            "toggle-draw",
            "bookmark",
            "show-main",
            "hide-controller",
        ] {
            assert!(allowed_control_action(ok), "{ok}");
        }
        for bad in ["delete-file", "exec", "open-url", "", "quit"] {
            assert!(!allowed_control_action(bad), "{bad}");
        }
        assert_eq!(resolve_toggle_action("recording", "toggle-pause"), Some("pause"));
        assert_eq!(resolve_toggle_action("paused", "toggle-pause"), Some("resume"));
        assert_eq!(resolve_toggle_action("idle", "toggle-pause"), None);
        assert_eq!(resolve_toggle_action("paused", "pause"), None);
        assert_eq!(resolve_toggle_action("recording", "resume"), None);
        assert!(!detect_capabilities().controller_exclusion_guaranteed);
    }

    #[test]
    fn a_native_shot_request_names_every_choice_and_rejects_an_empty_area() {
        let request = NativeShotRequest {
            mode: "area".into(),
            display: Some(2),
            rect: Some(ShotRect {
                x: -100,
                y: 20,
                w: 400,
                h: 300,
            }),
            include_pointer: true,
            include_shadow: false,
            hide_window: true,
            delay_seconds: 3,
            label: Some("Desk".into()),
        };
        let summary = shot_summary(&request).unwrap();
        assert!(summary.contains("Desk"));
        assert!(summary.contains("area -100,20 400×300"));
        assert!(summary.contains("display 2"));
        assert!(summary.contains("pointer on"));
        assert!(summary.contains("shadow off"));
        assert!(summary.contains("hide this window"));
        assert!(summary.contains("delay 3s"));
        assert!(unsupported_native_shot(&summary)
            .to_string()
            .contains("not available on this system"));

        let mut empty = request.clone();
        empty.rect = Some(ShotRect { x: 1, y: 2, w: 0, h: 8 });
        assert!(shot_summary(&empty).is_err());
        let mut odd = request.clone();
        odd.mode = "whole".into();
        assert!(shot_summary(&odd).is_err());
    }

    #[test]
    fn fractional_elapsed_ms_is_rejected_and_a_whole_number_is_kept() {
        assert!(serde_json::from_str::<CaptureSessionState>(r#"{"elapsedMs": 1.5}"#).is_err());
        assert!(serde_json::from_str::<CaptureSessionState>(r#"{"elapsedMs": -1}"#).is_err());
        let kept: CaptureSessionState = serde_json::from_str(
            r#"{"sessionId":"s","phase":"recording","elapsedMs":1500,"bytes":12,"micOn":true,"micMuted":false,"computerAudio":"off","cameraOn":false,"drawMode":false,"sourceLabel":"Window","controllerOpen":true,"excludedFromCapture":false}"#,
        )
        .unwrap();
        assert_eq!(kept.elapsed_ms, 1500);
        assert_eq!(kept.phase, "recording");
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn macos_screencapture_args_match_selected_mode_and_options() {
        let out = std::path::Path::new("/tmp/test.png");
        let area = NativeShotRequest {
            mode: "area".into(),
            display: None,
            rect: Some(ShotRect {
                x: -100,
                y: 20,
                w: 400,
                h: 300,
            }),
            include_pointer: true,
            include_shadow: false,
            hide_window: true,
            delay_seconds: 0,
            label: None,
        };
        let args = build_macos_screencapture_args(&area, out);
        assert!(args.contains(&"-C".to_owned()));
        assert!(args.contains(&"-o".to_owned()));
        assert!(args.contains(&"-R".to_owned()));
        assert!(args.contains(&"-100,20,400,300".to_owned()));

        let win = NativeShotRequest {
            mode: "window".into(),
            display: None,
            rect: None,
            include_pointer: false,
            include_shadow: true,
            hide_window: true,
            delay_seconds: 0,
            label: None,
        };
        let wargs = build_macos_screencapture_args(&win, out);
        assert!(wargs.contains(&"-i".to_owned()) && wargs.contains(&"-W".to_owned()));
        assert!(!wargs.contains(&"-C".to_owned()) && !wargs.contains(&"-o".to_owned()));
    }
}
