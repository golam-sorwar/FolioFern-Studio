//! Only the native shell can reach GitHub. The webview never supplies a URL, key, path or package.
use ff_broker::Broker;
use serde::Serialize;
use std::{
    fs::File,
    io::{Read, Seek, Write},
    sync::{
        atomic::{AtomicBool, Ordering},
        Arc, Mutex,
    },
    time::{Duration, Instant},
};
use tauri::utils::{config::BundleType, platform::bundle_type};
use tauri::{
    menu::{Menu, MenuItem, HELP_SUBMENU_ID},
    AppHandle, Emitter, Manager, State,
};
use tauri_plugin_updater::{Error, Update, UpdaterExt};
use tokio::sync::oneshot;

#[derive(Default)]
pub struct Updates {
    package: tokio::sync::Mutex<Option<Package>>,
    cancel: Mutex<Option<oneshot::Sender<()>>>,
    pub installing: AtomicBool,
}
struct Package {
    release: Update,
    file: Option<File>,
}
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Offer {
    version: String,
    notes: String,
    can_install: bool,
}
type Result<T> = std::result::Result<T, &'static str>;

fn allowed(version: &str, url: &tauri::Url) -> bool {
    let file = match (std::env::consts::OS, std::env::consts::ARCH) {
        ("macos", "aarch64") => "macos-apple-silicon.app.tar.gz",
        ("macos", "x86_64") => "macos-intel.app.tar.gz",
        ("windows", "x86_64") => "windows-x64-setup.exe",
        ("linux", "x86_64") if matches!(bundle_type(), Some(BundleType::Deb)) => "linux-x64.deb",
        ("linux", "x86_64") => "linux-x64.AppImage",
        _ => return false,
    };
    url.as_str() == format!("https://github.com/golam-sorwar/QuireHut/releases/download/v{version}/QuireHut-{file}")
}
fn supported() -> bool {
    if cfg!(debug_assertions) {
        return false;
    }
    match bundle_type() {
        // macOS also reports App when the executable is an unbundled Cargo build.
        Some(BundleType::App) => std::env::current_exe().is_ok_and(|exe| {
            exe.ends_with("Contents/MacOS/QuireHut")
                && exe
                    .ancestors()
                    .nth(3)
                    .and_then(|p| p.extension())
                    .is_some_and(|ext| ext == "app")
        }),
        Some(BundleType::AppImage) => std::env::var_os("APPIMAGE").is_some(),
        Some(BundleType::Nsis | BundleType::Deb) => true,
        _ => false,
    }
}
fn failure(e: Error) -> &'static str {
    match e {
        Error::Minisign(_)
        | Error::Base64(_)
        | Error::SignatureUtf8(_)
        | Error::MissingSignedVersion
        | Error::SignedVersionMismatch { .. } => "signature",
        Error::TargetNotFound(_) | Error::TargetsNotFound(_) => "unsupported",
        Error::ReleaseNotFound => "unavailable",
        _ => "network",
    }
}

#[tauri::command]
pub async fn check_update(app: AppHandle, state: State<'_, Updates>) -> Result<Option<Offer>> {
    let mut slot = state.package.try_lock().map_err(|_| "busy")?;
    let updater = app
        .updater_builder()
        .timeout(Duration::from_secs(25))
        .build()
        .map_err(failure)?;
    let Some(mut release) = updater.check().await.map_err(failure)? else {
        *slot = None;
        return Ok(None);
    };
    if !allowed(&release.version, &release.download_url) {
        return Err("unsupported");
    }
    release.timeout = Some(Duration::from_secs(1800));
    let offer = Offer {
        version: release.version.clone(),
        notes: release
            .body
            .as_deref()
            .unwrap_or_default()
            .chars()
            .take(20000)
            .collect(),
        can_install: supported(),
    };
    *slot = Some(Package { release, file: None });
    Ok(Some(offer))
}

#[tauri::command]
pub fn cancel_update(state: State<'_, Updates>) {
    if let Some(tx) = state.cancel.lock().unwrap_or_else(|e| e.into_inner()).take() {
        let _ = tx.send(());
    }
}

/// Whether the temporary folder, where the package is staged and unpacked, can take this much.
fn fits(bytes: u64) -> bool {
    Broker::room(&std::env::temp_dir(), bytes).is_ok()
}

async fn fetch(
    release: &Update,
    cancel: oneshot::Receiver<()>,
    mut report: impl FnMut(u64, Option<u64>),
    fits: impl Fn(u64) -> bool,
) -> Result<File> {
    let mut received = 0u64;
    let mut last = Instant::now();
    let over = AtomicBool::new(false);
    let (full, too_big) = oneshot::channel();
    let mut full = Some(full);
    let on_chunk = |n: usize, total: Option<u64>| {
        // The server says how big the package is with the first part of it.
        if received == 0 && total.is_some_and(|t| !fits(t)) {
            over.store(true, Ordering::Release);
            if let Some(full) = full.take() {
                let _ = full.send(());
            }
        }
        received += n as u64;
        if received == n as u64 || last.elapsed() >= Duration::from_millis(100) || Some(received) == total {
            report(received, total);
            last = Instant::now();
        }
    };
    let download = release.download(on_chunk, || {});
    let result = tokio::select! {
        biased;
        _ = cancel => return Err("cancelled"),
        Ok(()) = too_big => return Err("space"),
        result = download => result,
    };
    // The download may have ended in the same step, so this is looked at first.
    if over.load(Ordering::Acquire) {
        return Err("space");
    }
    let data = result.map_err(failure)?;
    // Asked again: the size may not have been announced, or the drive may have filled meanwhile.
    if !fits(data.len() as u64) {
        return Err("space");
    }
    // Tauri has verified both the payload and its signed version. Keep it out of RAM while the user works.
    let mut file = tempfile::tempfile().map_err(|_| "storage")?;
    file.write_all(&data).map_err(|_| "storage")?;
    Ok(file)
}

#[tauri::command]
pub async fn download_update(app: AppHandle, state: State<'_, Updates>) -> Result<()> {
    let mut slot = state.package.try_lock().map_err(|_| "busy")?;
    let package = slot.as_mut().ok_or("expired")?;
    let (tx, rx) = oneshot::channel();
    *state.cancel.lock().unwrap_or_else(|e| e.into_inner()) = Some(tx);
    let result = fetch(
        &package.release,
        rx,
        |done, total| {
            let _ = app.emit("update-progress", (done, total));
        },
        fits,
    )
    .await;
    state.cancel.lock().unwrap_or_else(|e| e.into_inner()).take();
    package.file = Some(result?);
    Ok(())
}

#[tauri::command]
pub async fn install_update(app: AppHandle, state: State<'_, Updates>, broker: State<'_, Arc<Broker>>) -> Result<()> {
    if !supported() {
        return Err("development");
    }
    let mut slot = state.package.try_lock().map_err(|_| "busy")?;
    let package = slot.as_mut().ok_or("expired")?;
    if broker.unsaved() != 0 || broker.busy() != 0 || broker.work().files != 0 {
        return Err("work");
    }
    let mut file = package
        .file
        .as_ref()
        .ok_or("expired")?
        .try_clone()
        .map_err(|_| "storage")?;
    let release = package.release.clone();
    let b = broker.inner().clone();
    state.installing.store(true, Ordering::Release);
    let result = tauri::async_runtime::spawn_blocking(move || {
        // Installing unpacks a second copy in the temporary folder.
        if !file.metadata().is_ok_and(|m| fits(m.len())) {
            return Err("space");
        }
        let mut bytes = Vec::new();
        file.rewind()
            .and_then(|_| file.read_to_end(&mut bytes))
            .map_err(|_| "storage")?;
        if b.unsaved() != 0 || b.busy() != 0 || b.work().files != 0 {
            return Err("work");
        }
        // install verifies the bytes again, then uses the platform's updater and rollback path.
        release.install(bytes).map_err(|e| match failure(e) {
            "signature" => "signature",
            _ => "install",
        })
    })
    .await
    .unwrap_or(Err("install"));
    if result.is_err() {
        if !matches!(result, Err("work" | "space")) {
            package.file = None;
        }
        state.installing.store(false, Ordering::Release);
    }
    result?;
    app.request_restart();
    Ok(())
}

pub fn menu(app: &AppHandle) -> tauri::Result<Menu<tauri::Wry>> {
    let menu = Menu::default(app)?;
    if let Some(item) = menu.get(HELP_SUBMENU_ID) {
        if let Some(help) = item.as_submenu() {
            help.append(&MenuItem::with_id(
                app,
                "updates",
                "Update Settings…",
                true,
                Some("CmdOrCtrl+Alt+U"),
            )?)?;
            help.append(&MenuItem::with_id(
                app,
                "check-updates",
                "Check for Updates…",
                true,
                Some("CmdOrCtrl+Shift+U"),
            )?)?;
        }
    }
    Ok(menu)
}
pub fn menu_event(app: &AppHandle, event: tauri::menu::MenuEvent) {
    if matches!(event.id.as_ref(), "updates" | "check-updates")
        && !app.state::<Updates>().installing.load(Ordering::Acquire)
    {
        crate::tray::show(app);
        let _ = app.emit("open-updates", event.id.as_ref() == "check-updates");
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn only_a_versioned_github_asset_is_allowed() {
        for url in [
            "https://example.org/update",
            "https://github.com/golam-sorwar/QuireHut/releases/download/v1.0.0/QuireHut-macos-apple-silicon.app.tar.gz",
            "http://localhost:3000/update",
        ] {
            assert!(!allowed("2.0.0", &url.parse().unwrap()));
        }
        let config: serde_json::Value = serde_json::from_str(include_str!("../tauri.conf.json")).unwrap();
        let config: tauri_plugin_updater::Config =
            serde_json::from_value(config["plugins"]["updater"].clone()).unwrap();
        assert!(config.require_signed_version && !config.allow_downgrades);
        assert_eq!(
            config.endpoints[0].as_str(),
            "https://github.com/golam-sorwar/QuireHut/releases/latest/download/latest.json"
        );
    }

    #[test]
    fn a_package_that_cannot_fit_is_not_downloaded() {
        use std::net::TcpListener;
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let base = format!("http://{}", listener.local_addr().unwrap());
        let manifest = serde_json::json!({"version": "9.9.9", "url": format!("{base}/package"), "signature": "unused"})
            .to_string()
            .into_bytes();
        let thread = std::thread::spawn(move || {
            // The package is announced as large and only begun, so a download that goes on would fail otherwise.
            for (body, size) in [(manifest.clone(), manifest.len()), (vec![0; 1024], 1 << 30)] {
                let (mut client, _) = listener.accept().unwrap();
                let mut buf = [0; 4096];
                assert!(client.read(&mut buf).unwrap() > 0);
                write!(
                    client,
                    "HTTP/1.1 200 OK\r\nConnection: close\r\nContent-Length: {size}\r\n\r\n"
                )
                .unwrap();
                client.write_all(&body).unwrap();
            }
        });
        let mut ctx = tauri::test::mock_context(tauri::test::noop_assets());
        ctx.package_info_mut().version = "0.0.1".parse().unwrap();
        ctx.config_mut().plugins.0.insert(
            "updater".into(),
            serde_json::json!({
                "pubkey": "unused",
                "endpoints": [format!("{base}/latest.json")],
                "dangerousInsecureTransportProtocol": true
            }),
        );
        let app = tauri::test::mock_builder()
            .plugin(tauri_plugin_updater::Builder::new().build())
            .build(ctx)
            .unwrap();
        let updater = app
            .updater_builder()
            .no_proxy()
            .timeout(Duration::from_secs(5))
            .build()
            .unwrap();
        tauri::async_runtime::block_on(async {
            let release = updater.check().await.unwrap().unwrap();
            let (_tx, rx) = oneshot::channel();
            let out = fetch(&release, rx, |_, _| {}, |bytes| bytes < 1 << 20).await;
            assert_eq!(out.unwrap_err(), "space");
        });
        thread.join().unwrap();
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn local_release_is_checked_downloaded_verified_and_installed_in_a_disposable_app() {
        use std::{fs, net::TcpListener, process::Command};
        let tmp = tempfile::tempdir().unwrap();
        let path = tmp.path();
        let fixture = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../tests/update-fixture.mjs");
        assert!(Command::new("node")
            .arg(fixture)
            .current_dir(path)
            .status()
            .unwrap()
            .success());
        let exe = path.join("installed/QuireHut.app/Contents/MacOS/QuireHut");
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let base = format!("http://{}", listener.local_addr().unwrap());
        let manifest = fs::read(path.join("latest.json")).unwrap();
        let archive = fs::read(path.join("update.tar.gz")).unwrap();
        let size = archive.len();
        let thread = std::thread::spawn(move || {
            for body in [manifest, archive] {
                let (mut client, _) = listener.accept().unwrap();
                let mut buf = [0; 4096];
                assert!(client.read(&mut buf).unwrap() > 0);
                write!(
                    client,
                    "HTTP/1.1 200 OK\r\nConnection: close\r\nContent-Length: {}\r\n\r\n",
                    body.len()
                )
                .unwrap();
                client.write_all(&body).unwrap();
            }
        });
        let mut ctx = tauri::test::mock_context(tauri::test::noop_assets());
        ctx.package_info_mut().version = "0.0.1".parse().unwrap();
        ctx.config_mut().plugins.0.insert("updater".into(), serde_json::json!({
          "pubkey":fs::read_to_string(path.join("test.pub")).unwrap(),
          "endpoints":[format!("{base}/latest.json")],"requireSignedVersion":true,"dangerousInsecureTransportProtocol":true
        }));
        let app = tauri::test::mock_builder()
            .plugin(tauri_plugin_updater::Builder::new().build())
            .build(ctx)
            .unwrap();
        let updater = app
            .updater_builder()
            .executable_path(&exe)
            .no_proxy()
            .timeout(Duration::from_secs(5))
            .build()
            .unwrap();
        tauri::async_runtime::block_on(async {
            let mut release = updater.check().await.unwrap().unwrap();
            assert!(allowed(&release.version, &release.download_url));
            assert!(release.body.as_ref().is_some_and(|s| !s.is_empty()));
            let mut same = release.raw_json.clone();
            same["version"] = "0.0.1".into();
            assert!(updater.restore_update(same).unwrap().is_none());
            release.download_url = format!("{base}/package").parse().unwrap();
            let (tx, rx) = oneshot::channel();
            tx.send(()).unwrap();
            assert_eq!(fetch(&release, rx, |_, _| {}, fits).await.unwrap_err(), "cancelled");
            let (_tx, rx) = oneshot::channel();
            let mut progress = 0;
            let mut file = fetch(
                &release,
                rx,
                |n, total| {
                    progress = n;
                    assert_eq!(total, Some(size as u64));
                },
                fits,
            )
            .await
            .unwrap();
            assert_eq!(progress, size as u64);
            let mut bytes = Vec::new();
            file.rewind().unwrap();
            file.read_to_end(&mut bytes).unwrap();
            let mut lied = release.clone();
            lied.version = "99.0.0".into();
            assert!(lied.install(&bytes).is_err());
            assert!(release.install(b"tampered").is_err());
            assert!(fs::read_to_string(&exe).unwrap().contains("installed"));
            release.install(bytes).unwrap();
            assert_eq!(Command::new(&exe).output().unwrap().stdout, b"new\n");
        });
        thread.join().unwrap();
    }

    #[cfg(all(target_os = "linux", target_arch = "x86_64"))]
    #[test]
    fn an_interrupted_or_failed_update_leaves_the_program_as_it_was() {
        use std::{fs, net::TcpListener, os::unix::fs::PermissionsExt, process::Command};
        let tmp = tempfile::tempdir().unwrap();
        let path = tmp.path();
        let fixture = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../tests/update-fixture.mjs");
        assert!(Command::new("node")
            .arg(fixture)
            .arg("linux")
            .current_dir(path)
            .status()
            .unwrap()
            .success());
        let program = path.join("installed/QuireHut.AppImage");
        let untouched = || fs::read(&program).unwrap() == b"old program";
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let base = format!("http://{}", listener.local_addr().unwrap());
        let manifest = fs::read(path.join("latest.json")).unwrap();
        let package = fs::read(path.join("update.bin")).unwrap();
        let size = package.len();
        let mut altered = package.clone();
        altered[size / 2] ^= 1;
        let half = package[..size / 2].to_vec();
        let thread = std::thread::spawn(move || {
            // Each answer: the announced size, what is sent, and whether the line is then held open.
            for (announced, body, hold) in [
                (manifest.len(), manifest, false),
                (size, half.clone(), false),
                (size, half, true),
                (size, altered, false),
                (size, package, false),
            ] {
                let (mut client, _) = listener.accept().unwrap();
                let mut buf = [0; 4096];
                assert!(client.read(&mut buf).unwrap() > 0);
                write!(
                    client,
                    "HTTP/1.1 200 OK\r\nConnection: close\r\nContent-Length: {announced}\r\n\r\n"
                )
                .unwrap();
                // A stopped download closes its end while this is still being written.
                let _ = client.write_all(&body);
                if hold {
                    let _ = client.read(&mut buf);
                }
            }
        });
        let updater = |installed: &str| {
            let mut ctx = tauri::test::mock_context(tauri::test::noop_assets());
            ctx.package_info_mut().version = installed.parse().unwrap();
            ctx.config_mut().plugins.0.insert(
                "updater".into(),
                serde_json::json!({
                    "pubkey": fs::read_to_string(path.join("test.pub")).unwrap(),
                    "endpoints": [format!("{base}/latest.json")],
                    "requireSignedVersion": true,
                    "dangerousInsecureTransportProtocol": true
                }),
            );
            let app = tauri::test::mock_builder()
                .plugin(tauri_plugin_updater::Builder::new().build())
                .build(ctx)
                .unwrap();
            let updater = app
                .updater_builder()
                .executable_path(&program)
                .no_proxy()
                .timeout(Duration::from_secs(20))
                .build()
                .unwrap();
            (app, updater)
        };
        tauri::async_runtime::block_on(async {
            let (_app, old) = updater("0.0.1");
            let mut release = old.check().await.unwrap().unwrap();
            assert!(allowed(&release.version, &release.download_url));
            release.download_url = format!("{base}/package").parse().unwrap();

            // The line breaks, the person stops it, the bytes are not the signed ones.
            let (_tx, rx) = oneshot::channel();
            assert_eq!(fetch(&release, rx, |_, _| {}, fits).await.unwrap_err(), "network");
            let (tx, rx) = oneshot::channel();
            let mut stop = Some(tx);
            let part = |_, _| {
                if let Some(stop) = stop.take() {
                    let _ = stop.send(());
                }
            };
            assert_eq!(fetch(&release, rx, part, fits).await.unwrap_err(), "cancelled");
            let (_tx, rx) = oneshot::channel();
            assert_eq!(fetch(&release, rx, |_, _| {}, fits).await.unwrap_err(), "signature");
            assert!(untouched());

            let (_tx, rx) = oneshot::channel();
            let mut file = fetch(&release, rx, |_, _| {}, fits).await.unwrap();
            let mut bytes = Vec::new();
            file.rewind().unwrap();
            file.read_to_end(&mut bytes).unwrap();

            let mut other_version = release.clone();
            other_version.version = "99.0.0".into();
            assert!(other_version.install(&bytes).is_err());
            assert!(release.install(b"tampered").is_err());
            // Properly signed, and still nothing that can be installed. The second one fails only after
            // the program was moved aside, so it has to be put back.
            for file in ["notes.txt", "empty.tar.gz"] {
                let mut bad = release.clone();
                bad.signature = fs::read_to_string(path.join(format!("{file}.sig"))).unwrap();
                let failed = bad.install(fs::read(path.join(file)).unwrap()).unwrap_err();
                assert_ne!(failure(failed), "signature", "{file}");
                assert!(untouched(), "{file}");
            }

            release.install(&bytes).unwrap();
            assert_eq!(fs::read(&program).unwrap(), bytes);
            assert_eq!(fs::metadata(&program).unwrap().permissions().mode() & 0o777, 0o755);
            // The version that is now installed is not offered again, and nothing older either.
            let (_app, new) = updater(env!("CARGO_PKG_VERSION"));
            for version in [env!("CARGO_PKG_VERSION"), "0.0.1"] {
                let mut listed = release.raw_json.clone();
                listed["version"] = version.into();
                assert!(new.restore_update(listed).unwrap().is_none(), "{version}");
            }
        });
        thread.join().unwrap();
    }
}
