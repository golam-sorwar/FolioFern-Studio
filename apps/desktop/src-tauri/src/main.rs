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
    let files = waiting
        .0
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .take()
        .unwrap_or_default();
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

fn hand_over(app: &tauri::AppHandle, files: Vec<PathBuf>) {
    if files.is_empty() {
        return;
    }
    if let Some(w) = app.try_state::<Waiting>() {
        if let Some(list) = w.0.lock().unwrap_or_else(|e| e.into_inner()).as_mut() {
            list.extend(files);
            return;
        }
    }
    if let Some(b) = app.try_state::<Arc<Broker>>() {
        let b = b.inner().clone();
        tauri::async_runtime::spawn_blocking(move || b.opened(files));
    }
}
fn arguments(list: impl Iterator<Item = String>, folder: PathBuf) -> Vec<PathBuf> {
    list.skip(1)
        .filter(|a| !a.starts_with('-'))
        .map(|a| folder.join(a))
        .filter(|p| p.is_file())
        .collect()
}

fn main() {
    // Without a graphics device the web view would emulate one, which costs about 170 MiB and is slower.
    #[cfg(target_os = "linux")]
    if !std::path::Path::new("/dev/dri").exists() && std::env::var_os("WEBKIT_DISABLE_DMABUF_RENDERER").is_none() {
        std::env::set_var("WEBKIT_DISABLE_DMABUF_RENDERER", "1");
    }
    let builder = tauri::Builder::default();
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
        .manage(updates::Updates::default())
        .manage(capture::CaptureSession::default())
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
            app.manage(Waiting(Mutex::new(Some(arguments(
                std::env::args(),
                std::env::current_dir().unwrap_or_default(),
            )))));
            app.manage(Leaving(Mutex::new(None)));
            tray::start(app.handle());
            Ok(())
        })
        .on_window_event(|w, e| match e {
            WindowEvent::DragDrop(tauri::DragDropEvent::Drop { paths, .. }) => hand_over(w.app_handle(), paths.clone()),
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
            hand_over(app, urls.into_iter().filter_map(|u| u.to_file_path().ok()).collect())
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
