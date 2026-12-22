//! System dialogs, file opening and the clipboard.
use ff_broker::{Event, Shell};
use std::path::{Path, PathBuf};
use tauri::{AppHandle, Emitter, Manager};
use tauri_plugin_dialog::{DialogExt, FileDialogBuilder, FilePath};
use tauri_plugin_opener::OpenerExt;

pub struct Desktop(pub AppHandle);
impl Desktop {
    fn dialog(&self) -> FileDialogBuilder<tauri::Wry> {
        let d = self.0.dialog().file();
        match self.0.get_webview_window("main") {
            Some(w) => d.set_parent(&w),
            None => d,
        }
    }
}
fn path(p: FilePath) -> Option<PathBuf> {
    p.into_path().ok()
}
impl Shell for Desktop {
    fn pick_files(&self, many: bool, extensions: &[&str]) -> Vec<PathBuf> {
        let mut d = self.dialog();
        if !extensions.is_empty() {
            d = d.add_filter("Supported files", extensions);
        }
        if many {
            d.blocking_pick_files()
                .unwrap_or_default()
                .into_iter()
                .filter_map(path)
                .collect()
        } else {
            d.blocking_pick_file().and_then(path).into_iter().collect()
        }
    }
    fn pick_folder(&self) -> Option<PathBuf> {
        self.dialog().blocking_pick_folder().and_then(path)
    }
    fn pick_save(&self, name: &str) -> Option<PathBuf> {
        self.dialog().set_file_name(name).blocking_save_file().and_then(path)
    }
    fn open(&self, p: &Path) -> std::io::Result<()> {
        self.0
            .opener()
            .open_path(p.to_string_lossy(), None::<&str>)
            .map_err(std::io::Error::other)
    }
    fn reveal(&self, p: &Path) -> std::io::Result<()> {
        self.0.opener().reveal_item_in_dir(p).map_err(std::io::Error::other)
    }
    fn open_website(&self) -> std::io::Result<()> {
        self.0
            .opener()
            .open_url(ff_broker::WEBSITE, None::<&str>)
            .map_err(std::io::Error::other)
    }
    fn clipboard_image(&self) -> Option<(u32, u32, Vec<u8>)> {
        let i = arboard::Clipboard::new().ok()?.get_image().ok()?;
        Some((
            i.width.try_into().ok()?,
            i.height.try_into().ok()?,
            i.bytes.into_owned(),
        ))
    }
    fn emit(&self, event: Event) {
        let _ = self.0.emit("app", event);
    }
}
