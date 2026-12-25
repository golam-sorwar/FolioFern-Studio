fn main() {
    // Only these commands exist; the interface receives nothing else from the native side.
    tauri_build::try_build(
        tauri_build::Attributes::new().app_manifest(tauri_build::AppManifest::new().commands(&[
            "call",
            "pixels",
            "take",
            "ready",
            "leave",
            "stay",
            "hide",
            "print",
            "check_update",
            "download_update",
            "cancel_update",
            "install_update",
            "capture_capabilities",
            "capture_monitors",
            "capture_state",
            "capture_sync_state",
            "capture_control",
            "capture_controller",
            "capture_window_visibility",
            "capture_native_shot",
        ])),
    )
    .expect("application manifest");
}
