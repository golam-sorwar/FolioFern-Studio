//! Only the native shell can reach GitHub. The webview never supplies a URL, key, path or package.
use ff_broker::Broker;
use serde::Serialize;
use std::{
    fs::File,
    io::Write,
    sync::{
        atomic::{AtomicBool, Ordering},
        Arc, Mutex,
    },
    time::{Duration, Instant},
};
use tauri::utils::{config::BundleType, platform::bundle_type};
use tauri::{
    menu::{Menu, MenuItem, PredefinedMenuItem, Submenu, HELP_SUBMENU_ID},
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
    let download = async {
        let mut client = reqwest::Client::builder()
            .https_only(!cfg!(test))
            .user_agent("QuireHut updater")
            .timeout(release.timeout.unwrap_or(Duration::from_secs(1800)));
        if release.no_proxy {
            client = client.no_proxy();
        }
        let mut response = client
            .build()
            .map_err(|_| "network")?
            .get(release.download_url.clone())
            .headers(release.headers.clone())
            .header(reqwest::header::ACCEPT, "application/octet-stream")
            .send()
            .await
            .map_err(|_| "network")?
            .error_for_status()
            .map_err(|_| "network")?;
        let total = response.content_length();
        if total.is_some_and(|size| !fits(size)) {
            return Err("space");
        }
        let mut file = tempfile::tempfile().map_err(|_| "storage")?;
        let mut received = 0u64;
        let mut last = Instant::now();
        while let Some(chunk) = response.chunk().await.map_err(|_| "network")? {
            let n = chunk.len() as u64;
            if total.is_none() && !fits(n) {
                return Err("space");
            }
            file.write_all(&chunk).map_err(storage_error)?;
            received += n;
            if received == n || last.elapsed() >= Duration::from_millis(100) || Some(received) == total {
                report(received, total);
                last = Instant::now();
            }
            tokio::task::yield_now().await;
        }
        if received == 0 || total.is_some_and(|n| n != received) {
            return Err("network");
        }
        file.sync_all().map_err(storage_error)?;
        // Tauri checks the signed version as well as the package before it becomes installable.
        release.verify(&package_bytes(&file)?).map_err(failure)?;
        Ok(file)
    };
    tokio::select! {
        biased;
        _ = cancel => Err("cancelled"),
        result = download => result,
    }
}

fn package_bytes(file: &File) -> Result<memmap2::Mmap> {
    // SAFETY: this is our anonymous temporary file. No writes or resizing occur after download.
    // The package lock excludes concurrent installation or replacement while the mapping is used.
    unsafe { memmap2::Mmap::map(file) }.map_err(|_| "storage")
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

fn storage_error(e: std::io::Error) -> &'static str {
    if e.kind() == std::io::ErrorKind::StorageFull {
        "space"
    } else {
        "storage"
    }
}

#[cfg(target_os = "macos")]
fn check_bundle_space(bytes: &[u8], destination: &std::path::Path) -> Result<()> {
    // The updater extracts on the application's volume. The gzip footer alone
    // wraps at 4 GiB, so count the unpacked entries in the verified archive.
    let mut archive = tar::Archive::new(flate2::read::GzDecoder::new(bytes));
    let mut needed = 0u64;
    let mut executable = false;
    for entry in archive.entries().map_err(|_| "install")? {
        let entry = entry.map_err(|_| "install")?;
        needed = needed
            .checked_add(entry.size())
            .and_then(|n| n.checked_add(4096))
            .ok_or("space")?;
        let path = entry.path().map_err(|_| "install")?;
        if path.iter().skip(1).collect::<std::path::PathBuf>() == std::path::Path::new("Contents/MacOS/QuireHut") {
            executable = entry.header().entry_type().is_file()
                && entry.size() > 0
                && entry.header().mode().is_ok_and(|m| m & 0o111 != 0);
        }
    }
    if !executable {
        return Err("install");
    }
    Broker::room(destination, needed).map_err(|_| "space")
}

// A signed package can still have been cut short before signing. Type 2
// places SquashFS after the section table or the last section, whichever
// ends later. Padding after the filesystem is optional.
#[cfg(any(target_os = "linux", all(test, unix)))]
fn appimage_payload(data: &[u8]) -> Option<&[u8]> {
    fn offset(bytes: &[u8], at: usize) -> Option<usize> {
        let n = u64::from_le_bytes(bytes.get(at..at + 8)?.try_into().ok()?);
        usize::try_from(n).ok()
    }
    let table = offset(data, 40)?;
    let stride = u16::from_le_bytes(data.get(58..60)?.try_into().ok()?);
    let count = u16::from_le_bytes(data.get(60..62)?.try_into().ok()?);
    if table < 64 || stride != 64 || count == 0 {
        return None;
    }
    let end = table.checked_add(usize::from(count) * 64)?;
    let last = data.get(end - 64..end)?;
    let section_end = offset(last, 24)?.checked_add(offset(last, 32)?)?;
    let fs = data.get(end.max(section_end)..)?;
    if fs.len() < 96 || !fs.starts_with(b"hsqs") || fs[28..30] != [4, 0] {
        return None;
    }
    let used = offset(fs, 40)?;
    if !(96..used).contains(&offset(fs, 64)?) || !(96..used).contains(&offset(fs, 72)?) {
        return None;
    }
    fs.get(..used)
}

#[cfg(any(target_os = "linux", all(test, unix)))]
fn replace_appimage(program: &std::path::Path, bytes: &[u8], ready: impl FnOnce() -> Result<()>) -> Result<()> {
    use std::{
        fs,
        io::{Read, Seek},
        os::unix::fs::{MetadataExt, PermissionsExt},
    };
    // The published Linux asset is a raw type 2 AppImage. A signature on a
    // different package format does not make it an executable replacement.
    let image = |data: &[u8]| {
        data.len() >= 64 && data.starts_with(b"\x7fELF\x02\x01") && &data[8..11] == b"AI\x02" && data[18..20] == [62, 0]
    };
    if !image(bytes) || appimage_payload(bytes).is_none() {
        return Err("install");
    }
    let parent = program.parent().ok_or("install")?;
    let directory = File::open(parent).map_err(|_| "install")?;
    let current = fs::symlink_metadata(program).map_err(|_| "install")?;
    if !current.is_file() || current.mode() & 0o111 == 0 {
        return Err("install");
    }
    let mut header = [0; 64];
    File::open(program)
        .and_then(|mut file| file.read_exact(&mut header))
        .map_err(|_| "install")?;
    if !image(&header) {
        return Err("install");
    }
    Broker::room(parent, bytes.len() as u64).map_err(|_| "space")?;
    // A kill at any point up to persist leaves the old name and bytes intact.
    let mut staged = tempfile::NamedTempFile::new_in(parent).map_err(storage_error)?;
    let file = staged.as_file_mut();
    file.write_all(bytes).map_err(storage_error)?;
    file.rewind().map_err(storage_error)?;
    let mut buffer = [0; 65536];
    for part in bytes.chunks(buffer.len()) {
        file.read_exact(&mut buffer[..part.len()]).map_err(storage_error)?;
        if buffer[..part.len()] != *part {
            return Err("storage");
        }
    }
    file.set_permissions(fs::Permissions::from_mode(current.mode() & 0o755))
        .map_err(storage_error)?;
    file.sync_all().map_err(storage_error)?;
    directory.sync_all().map_err(storage_error)?;
    let checked = file.metadata().map_err(storage_error)?;
    ready()?;
    let identity = |m: &fs::Metadata| (m.dev(), m.ino(), m.len(), m.ctime(), m.ctime_nsec());
    let now = fs::symlink_metadata(program).map_err(|_| "install")?;
    let disk = fs::symlink_metadata(staged.path()).map_err(|_| "install")?;
    if identity(&now) != identity(&current) || identity(&disk) != identity(&checked) || disk.len() != bytes.len() as u64
    {
        return Err("install");
    }
    staged.persist(program).map_err(|e| storage_error(e.error))?;
    directory.sync_all().map_err(|_| "durability")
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
    let file = package
        .file
        .as_ref()
        .ok_or("expired")?
        .try_clone()
        .map_err(|_| "storage")?;
    let release = package.release.clone();
    let b = broker.inner().clone();
    #[cfg(target_os = "linux")]
    let image = app.env().appimage.map(std::path::PathBuf::from);
    state.installing.store(true, Ordering::Release);
    let result = tauri::async_runtime::spawn_blocking(move || {
        let bytes = package_bytes(&file)?;
        let ready = || {
            if b.unsaved() != 0 || b.busy() != 0 || b.work().files != 0 {
                Err("work")
            } else {
                Ok(())
            }
        };
        #[cfg(target_os = "linux")]
        if matches!(bundle_type(), Some(BundleType::AppImage)) {
            release.verify(&bytes).map_err(failure)?;
            return replace_appimage(image.as_deref().ok_or("install")?, &bytes, ready);
        }
        #[cfg(target_os = "macos")]
        {
            release.verify(&bytes).map_err(failure)?;
            let exe = std::env::current_exe().map_err(|_| "install")?;
            check_bundle_space(&bytes, exe.ancestors().nth(3).ok_or("install")?)?;
        }
        #[cfg(not(target_os = "macos"))]
        {
            let exe = std::env::current_exe().map_err(|_| "install")?;
            let size = bytes.len() as u64;
            if !fits(size) || Broker::room(exe.parent().ok_or("install")?, size).is_err() {
                return Err("space");
            }
        }
        ready()?;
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
    let capture_menu = Submenu::with_items(
        app,
        "Capture",
        true,
        &[
            &MenuItem::with_id(app, "capture:take-screenshot", "Take Screenshot", true, None::<&str>)?,
            &MenuItem::with_id(app, "capture:capture-area", "Capture Area…", true, None::<&str>)?,
            &PredefinedMenuItem::separator(app)?,
            &MenuItem::with_id(app, "capture:start-recording", "Start Recording", true, None::<&str>)?,
            &MenuItem::with_id(
                app,
                "capture:toggle-pause",
                "Pause / Resume Recording",
                true,
                None::<&str>,
            )?,
            &MenuItem::with_id(app, "capture:stop", "Stop Recording", true, None::<&str>)?,
            &PredefinedMenuItem::separator(app)?,
            &MenuItem::with_id(app, "capture:show-main", "Show Capture Window", true, None::<&str>)?,
        ],
    )?;
    menu.append(&capture_menu)?;
    Ok(menu)
}
pub fn menu_event(app: &AppHandle, event: tauri::menu::MenuEvent) {
    if let Some(action) = event.id.as_ref().strip_prefix("capture:") {
        if action == "show-main" {
            if let Some(w) = app.get_webview_window("main") {
                let _ = w.show();
                let _ = w.unminimize();
                let _ = w.set_focus();
            }
        } else {
            let phase = app
                .try_state::<crate::capture::CaptureSession>()
                .map(|s| s.0.lock().unwrap_or_else(|e| e.into_inner()).phase.clone())
                .unwrap_or_default();
            if let Some(resolved) = crate::capture::resolve_toggle_action(&phase, action) {
                if let Some(w) = app.get_webview_window("main") {
                    let _ = w.emit("capture-action", resolved.to_owned());
                }
            }
        }
        return;
    }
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
    use std::io::Read;
    #[cfg(any(target_os = "macos", all(target_os = "linux", target_arch = "x86_64")))]
    use std::io::Seek;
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
            for (body, size) in [
                (manifest.clone(), manifest.len()),
                (vec![0; 1024], 1 << 30),
                (vec![0; 1024], 0),
            ] {
                let (mut client, _) = listener.accept().unwrap();
                let mut buf = [0; 4096];
                assert!(client.read(&mut buf).unwrap() > 0);
                let length = if size == 0 {
                    String::new()
                } else {
                    format!("Content-Length: {size}\r\n")
                };
                write!(client, "HTTP/1.1 200 OK\r\nConnection: close\r\n{length}\r\n").unwrap();
                let _ = client.write_all(&body);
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
            // No Content-Length: refuse the first chunk before writing when there is no room.
            let (_tx, rx) = oneshot::channel();
            let out = fetch(&release, rx, |_, _| panic!("should not write"), |_| false).await;
            assert_eq!(out.unwrap_err(), "space");
        });
        thread.join().unwrap();
    }

    #[cfg(unix)]
    #[test]
    fn a_stop_before_appimage_replacement_leaves_the_old_executable_in_place() {
        use std::{fs, os::unix::fs::PermissionsExt};
        let tmp = tempfile::tempdir().unwrap();
        let program = tmp.path().join("app.AppImage");
        let mut old = [0u8; 64];
        old[..6].copy_from_slice(b"\x7fELF\x02\x01");
        old[8..11].copy_from_slice(b"AI\x02");
        old[18] = 62;
        fs::write(&program, old).unwrap();
        fs::set_permissions(&program, fs::Permissions::from_mode(0o750)).unwrap();
        let mut new = old.to_vec();
        new.resize(288, 0);
        new[40] = 64;
        new[58] = 64;
        new[60] = 2;
        new[192..196].copy_from_slice(b"hsqs");
        new[192 + 28] = 4;
        new[192 + 40..192 + 48].copy_from_slice(&((1u64 << 20) - 192).to_le_bytes());
        new[192 + 64] = 96;
        new[192 + 72] = 120;
        new.resize(1 << 20, 7);
        for size in [64, 191, 192, 287, new.len() - 1] {
            assert_eq!(replace_appimage(&program, &new[..size], || Ok(())), Err("install"));
            assert_eq!(fs::read(&program).unwrap(), old);
        }
        let mut overflow = new.clone();
        overflow[40..48].fill(255);
        assert_eq!(replace_appimage(&program, &overflow, || Ok(())), Err("install"));
        assert_eq!(fs::read(&program).unwrap(), old);
        let stopped = replace_appimage(&program, &new, || {
            assert_eq!(fs::read(&program).unwrap(), old);
            Err("work")
        });
        assert_eq!(stopped, Err("work"));
        assert_eq!(fs::read(&program).unwrap(), old);
        assert_eq!(fs::read_dir(tmp.path()).unwrap().count(), 1);
        assert_eq!(
            replace_appimage(&program, b"not an executable", || Ok(())),
            Err("install")
        );
        assert_eq!(fs::read(&program).unwrap(), old);
        let changed = replace_appimage(&program, &new, || {
            let other = tmp.path().join("replacement");
            fs::write(&other, b"another program").unwrap();
            fs::rename(&other, &program).unwrap();
            Ok(())
        });
        assert_eq!(changed, Err("install"));
        assert_eq!(fs::read(&program).unwrap(), b"another program");
        fs::write(&program, old).unwrap();
        fs::set_permissions(&program, fs::Permissions::from_mode(0o750)).unwrap();
        replace_appimage(&program, &new, || Ok(())).unwrap();
        assert_eq!(fs::read(&program).unwrap(), new);
        assert_eq!(fs::metadata(program).unwrap().permissions().mode() & 0o777, 0o750);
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
            check_bundle_space(&bytes, path).unwrap();
            assert_eq!(check_bundle_space(b"bad archive", path), Err("install"));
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
        let original = fs::read(&program).unwrap();
        let untouched = || fs::read(&program).unwrap() == original;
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

            let mut truncated = release.clone();
            truncated.signature = fs::read_to_string(path.join("short.bin.sig")).unwrap();
            let short = fs::read(path.join("short.bin")).unwrap();
            truncated.verify(&short).unwrap();
            assert_eq!(replace_appimage(&program, &short, || Ok(())), Err("install"));
            assert!(untouched());

            release.verify(&bytes).unwrap();
            replace_appimage(&program, &bytes, || Ok(())).unwrap();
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
