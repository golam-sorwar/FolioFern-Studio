#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]
//! The desktop window. Everything it can do goes through the broker's typed commands.
mod capture;
mod preview;
mod shell;
mod tray;
mod updates;
use ff_broker::{Broker, Command, Places, Reply};
use ff_core::FfError;
use shell::Desktop;
use std::{
    path::PathBuf,
    sync::{Arc, Mutex},
    time::{Duration, Instant},
};
#[cfg(target_os = "linux")]
use tauri::webview::{PermissionKind, PermissionResponse};
use tauri::{ipc, Emitter, Manager, State, WebviewWindow, WindowEvent};

type App<'a> = State<'a, Arc<Broker>>;
/// Files handed over by the system before the interface was listening; `None` once it is.
struct Waiting(Mutex<Option<Vec<PathBuf>>>);
struct Leaving(Mutex<Option<Instant>>);

impl Waiting {
    fn take(&self) -> Vec<PathBuf> {
        self.0
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .take()
            .unwrap_or_default()
    }
}

async fn run(b: Arc<Broker>, command: serde_json::Value) -> Result<Reply, FfError> {
    let c: Command = serde_json::from_value(command).map_err(|_| FfError::invalid("command"))?;
    tauri::async_runtime::spawn_blocking(move || b.run(c))
        .await
        .map_err(|_| FfError::WorkerCrashed)?
}
#[tauri::command]
async fn call(
    app: App<'_>,
    updates: State<'_, updates::Updates>,
    command: serde_json::Value,
) -> Result<serde_json::Value, FfError> {
    if updates.installing.load(std::sync::atomic::Ordering::Acquire) {
        return Err(FfError::invalid("installing update"));
    }
    match run(app.inner().clone(), command).await? {
        Reply::Json(v) => Ok(v),
        Reply::Pixels(_) => Err(FfError::invalid("command")),
    }
}
/// One step of receiving a screen picture or recording. The bytes are the body and the step is a header.
#[tauri::command]
async fn take(app: App<'_>, request: ipc::Request<'_>) -> Result<serde_json::Value, FfError> {
    let invalid = || FfError::invalid("command");
    let ask = request.headers().get("x-take").and_then(|v| v.to_str().ok());
    let ask = ask.ok_or_else(invalid)?.to_owned();
    let bytes = match request.body() {
        ipc::InvokeBody::Raw(b) => b.clone(),
        // Where the web view cannot send bytes, it sends a list of numbers.
        ipc::InvokeBody::Json(v) => serde_json::from_value(v.clone()).map_err(|_| invalid())?,
    };
    let b = app.inner().clone();
    tauri::async_runtime::spawn_blocking(move || b.take(&ask, &bytes))
        .await
        .map_err(|_| FfError::WorkerCrashed)?
}
/// WebKitGTK refuses every request that the application does not answer. Only what recording needs is
/// allowed, and the system still asks the person what to share.
#[cfg(target_os = "linux")]
fn may_record(kind: PermissionKind) -> PermissionResponse {
    match kind {
        PermissionKind::DisplayCapture | PermissionKind::Microphone => PermissionResponse::Allow,
        _ => PermissionResponse::Default,
    }
}
#[tauri::command]
async fn pixels(app: App<'_>, command: serde_json::Value) -> Result<ipc::Response, FfError> {
    match run(app.inner().clone(), command).await? {
        Reply::Pixels(p) => Ok(ipc::Response::new(p)),
        Reply::Json(_) => Err(FfError::invalid("command")),
    }
}
/// The interface is drawn and listening.
#[tauri::command]
async fn ready(app: App<'_>, waiting: State<'_, Waiting>, window: WebviewWindow) -> Result<(), FfError> {
    let _ = window.show();
    let files = waiting.take();
    let b = app.inner().clone();
    tauri::async_runtime::spawn_blocking(move || b.opened(files))
        .await
        .map_err(|_| FfError::WorkerCrashed)
}
/// The person agreed to close, or nothing was unsaved.
#[tauri::command]
fn leave(app: tauri::AppHandle) {
    app.exit(0);
}
/// The interface is asking the person first. Answers whether work could go on without the window.
#[tauri::command]
fn stay(app: tauri::AppHandle, leaving: State<'_, Leaving>) -> bool {
    *leaving.0.lock().unwrap_or_else(|e| e.into_inner()) = None;
    tray::show(&app);
    tray::here(&app)
}
/// Work goes on without the window, which the symbol beside the clock brings back.
#[tauri::command]
fn hide(app: tauri::AppHandle, window: WebviewWindow) {
    if tray::here(&app) {
        let _ = window.hide();
    }
}
#[tauri::command]
fn print(window: WebviewWindow) -> Result<(), FfError> {
    window.print().map_err(|_| FfError::invalid("printing"))
}

fn stays_here(to: &tauri::Url) -> bool {
    match to.host_str() {
        Some("tauri.localhost") => true,
        Some("localhost") => to.scheme() == "tauri" || cfg!(debug_assertions),
        _ => to.scheme() == "about",
    }
}

fn hand_over<R: tauri::Runtime>(app: &tauri::AppHandle<R>, files: Vec<PathBuf>) {
    if files.is_empty() {
        return;
    }
    let waiting = app.state::<Waiting>();
    if let Some(list) = waiting.0.lock().unwrap_or_else(|e| e.into_inner()).as_mut() {
        list.extend(files);
        return;
    }
    // Only ready can drain the queue, and it already holds the broker.
    let b = app.state::<Arc<Broker>>().inner().clone();
    tauri::async_runtime::spawn_blocking(move || b.opened(files));
}
fn local_file(url: tauri::Url) -> Option<PathBuf> {
    if url.scheme() != "file" || url.has_host() {
        return None;
    }
    url.to_file_path().ok()
}

fn arguments(list: impl Iterator<Item = impl AsRef<std::ffi::OsStr>>, folder: PathBuf) -> Vec<PathBuf> {
    list.skip(1)
        .filter_map(|arg| {
            let arg = arg.as_ref();
            if arg.as_encoded_bytes().starts_with(b"-") {
                return None;
            }
            // Decode only file URLs. A percent sign in an ordinary filename is literal.
            if let Some(s) = arg
                .to_str()
                .filter(|s| s.get(..6).is_some_and(|p| p.eq_ignore_ascii_case("file:/")))
            {
                return local_file(tauri::Url::parse(s).ok()?);
            }
            Some(folder.join(arg))
        })
        .filter(|p| p.is_file())
        .collect()
}

// Finder and a second launch can both send files before setup runs.
fn initial_state<R: tauri::Runtime>(builder: tauri::Builder<R>, files: Vec<PathBuf>) -> tauri::Builder<R> {
    builder
        .manage(Waiting(Mutex::new(Some(files))))
        .manage(Leaving(Mutex::new(None)))
        .manage(updates::Updates::default())
        .manage(capture::CaptureSession::default())
}

fn main() {
    // Without a graphics device the web view would emulate one, which costs about 170 MiB and is slower.
    #[cfg(target_os = "linux")]
    if !std::path::Path::new("/dev/dri").exists() && std::env::var_os("WEBKIT_DISABLE_DMABUF_RENDERER").is_none() {
        std::env::set_var("WEBKIT_DISABLE_DMABUF_RENDERER", "1");
    }
    let files = arguments(std::env::args_os(), std::env::current_dir().unwrap_or_default());
    let builder = initial_state(tauri::Builder::default(), files);
    #[cfg(target_os = "linux")]
    let builder = builder.on_permission_request(|_, kind| may_record(kind));
    let app = builder
        .register_asynchronous_uri_scheme_protocol("ffmedia", |ctx, req, responder| {
            let broker = ctx.app_handle().state::<Arc<Broker>>().inner().clone();
            tauri::async_runtime::spawn_blocking(move || responder.respond(preview::serve(&broker, req)));
        })
        .plugin(tauri_plugin_single_instance::init(|app, args, folder| {
            tray::show(app);
            hand_over(app, arguments(args.into_iter(), folder.into()));
        }))
        .menu(updates::menu)
        .on_menu_event(updates::menu_event)
        .plugin(tauri_plugin_updater::Builder::new().build())
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_opener::init())
        .plugin(
            // The window shows this application and nothing else, whatever link or script asks for it.
            tauri::plugin::Builder::<_, ()>::new("stay-here")
                .on_navigation(|_, to| stays_here(to))
                .build(),
        )
        .setup(|app| {
            let paths = app.path();
            let worker =
                std::env::current_exe()?.with_file_name(format!("quirehut-worker{}", std::env::consts::EXE_SUFFIX));
            let places = Places {
                worker,
                config: paths.app_config_dir()?,
                cache: paths.app_cache_dir()?,
                version: app.package_info().version.to_string(),
            };
            app.manage(Broker::new(Arc::new(Desktop(app.handle().clone())), places)?);
            tray::start(app.handle());
            Ok(())
        })
        .on_window_event(|w, e| match e {
            WindowEvent::DragDrop(tauri::DragDropEvent::Drop { paths, .. }) => {
                let b = w.state::<Arc<Broker>>().inner().clone();
                let files = paths.clone();
                tauri::async_runtime::spawn_blocking(move || b.dropped(files));
            }
            WindowEvent::CloseRequested { api, .. } => {
                if w.state::<updates::Updates>()
                    .installing
                    .load(std::sync::atomic::Ordering::Acquire)
                {
                    api.prevent_close();
                    return;
                }
                // The interface checks for unsaved work and answers with `leave` or `stay`.
                // If it is stuck and does not answer, asking a second time closes the window.
                let state = w.state::<Leaving>();
                let mut asked = state.0.lock().unwrap_or_else(|e| e.into_inner());
                if asked.is_some_and(|t| t.elapsed() > Duration::from_millis(1500)) {
                    return;
                }
                asked.get_or_insert_with(Instant::now);
                api.prevent_close();
                let _ = w.emit("leave", ());
            }
            _ => {}
        })
        .invoke_handler(tauri::generate_handler![
            call,
            pixels,
            take,
            ready,
            leave,
            stay,
            hide,
            print,
            updates::check_update,
            updates::download_update,
            updates::cancel_update,
            updates::install_update,
            capture::capture_capabilities,
            capture::capture_monitors,
            capture::capture_state,
            capture::capture_sync_state,
            capture::capture_control,
            capture::capture_controller,
            capture::capture_window_visibility,
            capture::capture_native_shot
        ])
        .build(tauri::generate_context!())
        .expect("the application could not start");
    app.run(|app, event| match event {
        #[cfg(target_os = "macos")]
        tauri::RunEvent::Opened { urls } => {
            tray::show(app);
            hand_over(app, urls.into_iter().filter_map(local_file).collect())
        }
        // Keep native Quit from interrupting replacement. Tauri's restart has an explicit exit code.
        tauri::RunEvent::ExitRequested { code: None, api, .. } => {
            if app
                .state::<updates::Updates>()
                .installing
                .load(std::sync::atomic::Ordering::Acquire)
            {
                api.prevent_exit();
            }
        }
        tauri::RunEvent::Exit => app.state::<Arc<Broker>>().close(),
        _ => {}
    });
}

#[cfg(test)]
mod tests {
    #[test]
    fn a_remote_address_never_becomes_a_file_path() {
        for url in [
            "file://server/share/note.md",
            "https://example.org/note.md",
            "custom:///tmp/note.md",
        ] {
            assert!(super::local_file(url.parse().unwrap()).is_none());
        }
    }

    #[test]
    fn a_launcher_can_pass_local_paths_and_file_urls_together() {
        let dir = tempfile::tempdir().unwrap();
        let names = ["notes #1.md", "Résumé 100%.pdf", "image%20one.png"];
        let files = names.map(|name| dir.path().join(name));
        for path in &files {
            std::fs::write(path, []).unwrap();
        }
        let args = [
            "QuireHut".to_owned(),
            files[0].to_str().unwrap().to_owned(),
            tauri::Url::from_file_path(&files[1]).unwrap().into(),
            names[2].to_owned(),
            "--flag".to_owned(),
            ".".to_owned(),
            "https://example.org/remote.pdf".to_owned(),
        ];
        assert_eq!(super::arguments(args.into_iter(), dir.path().into()), files);
    }

    #[test]
    fn picture_associations_list_their_own_media_types() {
        let config: serde_json::Value = serde_json::from_str(include_str!("../tauri.conf.json")).unwrap();
        let types = config["bundle"]["fileAssociations"].as_array().unwrap();
        for (ext, mime) in [
            ("jpg", "image/jpeg"),
            ("jpeg", "image/jpeg"),
            ("png", "image/png"),
            ("webp", "image/webp"),
            ("tif", "image/tiff"),
            ("tiff", "image/tiff"),
            ("bmp", "image/bmp"),
            ("gif", "image/gif"),
            ("heic", "image/heic"),
            ("heif", "image/heif"),
            ("avif", "image/avif"),
            ("svg", "image/svg+xml"),
        ] {
            let entry = types
                .iter()
                .find(|t| t["ext"].as_array().unwrap().iter().any(|e| e == ext))
                .unwrap();
            assert_eq!(entry["mimeType"], mime, "{ext}");
        }
    }

    #[test]
    fn files_received_before_setup_wait_for_the_window() {
        use super::*;
        use tauri::test::{mock_builder, mock_context, noop_assets};

        let files = ["Argument.pdf", "First note #1.md", "Second.pdf", "Third.png"].map(PathBuf::from);
        let app = initial_state(mock_builder(), files[..1].to_vec())
            .build(mock_context(noop_assets()))
            .unwrap();
        hand_over(app.handle(), files[1..3].to_vec());
        hand_over(app.handle(), vec!["Third.png".into()]);

        let waiting = app.state::<Waiting>();
        assert_eq!(waiting.take(), files);
        assert!(waiting.take().is_empty());
    }

    #[test]
    fn markdown_is_an_alternate_open_with_choice() {
        let config: serde_json::Value = serde_json::from_str(include_str!("../tauri.conf.json")).unwrap();
        let types = config["bundle"]["fileAssociations"].as_array().unwrap();
        let markdown = types.iter().find(|t| t["mimeType"] == "text/markdown").unwrap();
        assert_eq!(markdown["rank"], "Alternate");
        for ext in ["md", "markdown", "mdown"] {
            assert!(markdown["ext"].as_array().unwrap().iter().any(|e| e == ext));
        }
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn only_screen_and_microphone_are_allowed_by_the_window() {
        use tauri::webview::{PermissionKind as Kind, PermissionResponse as Answer};
        for kind in [Kind::DisplayCapture, Kind::Microphone] {
            assert_eq!(super::may_record(kind), Answer::Allow);
        }
        for kind in [
            Kind::Camera,
            Kind::Geolocation,
            Kind::Notifications,
            Kind::ClipboardRead,
        ] {
            assert_eq!(super::may_record(kind), Answer::Default);
        }
    }

    #[test]
    fn the_window_never_leaves_the_application() {
        let at = |s: &str| super::stays_here(&s.parse().unwrap());
        assert!(at("tauri://localhost/index.html") && at("http://tauri.localhost/") && at("https://tauri.localhost/"));
        for s in [
            ff_broker::WEBSITE,
            "file:///etc/passwd",
            "data:text/html,x",
            "http://localhost.example.com/",
        ] {
            assert!(!at(s), "{s}");
        }
    }
}

#[test]
fn the_desktop_executable_matches_the_product_name() {
    let config: serde_json::Value = serde_json::from_str(include_str!("../tauri.conf.json")).unwrap();
    assert_eq!(env!("CARGO_BIN_NAME"), "QuireHut");
    assert_eq!(config["productName"], env!("CARGO_BIN_NAME"));
    assert_eq!(config["mainBinaryName"], env!("CARGO_BIN_NAME"));
    // Settings, history and unsaved work stand in folders of this name. A new name would leave them behind.
    assert_eq!(config["identifier"], "studio.foliofern.desktop");
}
