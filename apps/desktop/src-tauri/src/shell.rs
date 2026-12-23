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
fn copy(put: impl FnOnce(&mut arboard::Clipboard) -> Result<(), arboard::Error>) -> std::io::Result<()> {
    let mut c = arboard::Clipboard::new().map_err(std::io::Error::other)?;
    put(&mut c).map_err(std::io::Error::other)?;
    // On Linux other programs ask this one for what was copied, for as long as the clipboard is held.
    #[cfg(target_os = "linux")]
    {
        static HELD: std::sync::Mutex<Option<arboard::Clipboard>> = std::sync::Mutex::new(None);
        *HELD.lock().unwrap_or_else(|e| e.into_inner()) = Some(c);
    }
    Ok(())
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
    fn copy_picture(&self, width: u32, height: u32, pixels: Vec<u8>) -> std::io::Result<()> {
        copy(|c| {
            c.set_image(arboard::ImageData {
                width: width as usize,
                height: height as usize,
                bytes: pixels.into(),
            })
        })
    }
    fn copy_file(&self, path: &Path) -> std::io::Result<()> {
        copy(|c| c.set().file_list(&[path]))
    }
    fn emit(&self, event: Event) {
        let _ = self.0.emit("app", event);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Needs a screen with a clipboard, so it does nothing where there is none.
    #[test]
    fn what_was_copied_can_be_pasted_after_the_command_ended() {
        let px = vec![255, 0, 0, 255, 0, 128, 255, 255];
        let picture = arboard::ImageData {
            width: 2,
            height: 1,
            bytes: px.clone().into(),
        };
        // Held to the end, because a bare X server forgets everything when its last program leaves.
        let Ok(_open) = arboard::Clipboard::new() else {
            return;
        };
        copy(|c| c.set_image(picture)).unwrap();
        let got = arboard::Clipboard::new().unwrap().get_image().unwrap();
        assert_eq!((got.width, got.height, got.bytes.to_vec()), (2, 1, px));
        let file = std::env::temp_dir().join("A result, copied.png");
        std::fs::write(&file, b"x").unwrap();
        copy(|c| c.set().file_list(&[&file])).unwrap();
        let got = arboard::Clipboard::new().unwrap().get().file_list().unwrap();
        // Windows writes one place in several ways.
        let got: Vec<_> = got.iter().map(|p| p.canonicalize().unwrap()).collect();
        assert_eq!(got, [file.canonicalize().unwrap()]);
        std::fs::remove_file(file).unwrap();
    }
}
