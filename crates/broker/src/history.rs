//! Files that were opened and saved, as a private list on this computer. It holds places and times, never contents.
use crate::settings::{read, write};
use ff_core::OpenedFile;
use serde::{Deserialize, Serialize};
use std::{
    fs,
    path::{Path, PathBuf},
    sync::{
        atomic::{AtomicBool, Ordering},
        Mutex,
    },
    time::{SystemTime, UNIX_EPOCH},
};
use ts_rs::TS;

const MOST: usize = 200;
/// Kinds of files that another program may be asked to show.
pub const CONTENT: [&str; 49] = [
    "pdf", "jpg", "jpeg", "png", "webp", "avif", "heic", "heif", "tif", "tiff", "bmp", "gif", "ico", "docx", "xlsx",
    "pptx", "odt", "ods", "odp", "rtf", "csv", "txt", "md", "json", "xfdf", "zip", "mp4", "m4v", "mov", "mkv", "avi",
    "webm", "mpg", "mpeg", "ts", "flv", "mp3", "wav", "flac", "aac", "m4a", "ogg", "opus", "aiff", "html", "p7s",
    "log", "srt", "vtt",
];

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "lowercase")]
#[ts(export)]
pub enum Visit {
    Opened,
    Saved,
}
#[derive(Debug, Clone, Serialize, Deserialize)]
struct Entry {
    id: String,
    path: PathBuf,
    /// Seconds since 1970; 0 when unknown.
    at: u64,
    what: Visit,
}
/// A line of the history as the interface shows it. The full path stays behind.
#[derive(Debug, Clone, Serialize, TS)]
#[ts(export)]
pub struct HistoryItem {
    pub id: String,
    pub name: String,
    /// Name of the folder that holds the file.
    pub folder: String,
    #[ts(type = "number")]
    pub at: u64,
    pub what: Visit,
    /// Missing when the file was moved, renamed or deleted.
    pub file: Option<OpenedFile>,
}

pub struct History {
    config: PathBuf,
    scratch: PathBuf,
    on: AtomicBool,
    turn: Mutex<()>,
}
impl History {
    pub fn new(config: &Path, scratch: &Path, on: bool) -> Self {
        let h = Self {
            config: config.into(),
            scratch: scratch.into(),
            on: AtomicBool::new(on),
            turn: Mutex::default(),
        };
        if !on {
            h.clear();
        }
        h
    }
    fn file(&self) -> PathBuf {
        self.config.join("history.json")
    }
    /// The list of earlier versions held places only.
    fn former(&self) -> PathBuf {
        self.config.join("recents.json")
    }
    fn load(&self) -> Vec<Entry> {
        read(&self.file()).unwrap_or_else(|| {
            let old: Vec<PathBuf> = read(&self.former()).unwrap_or_default();
            old.into_iter()
                .map(|path| Entry {
                    id: ff_jobs::id(),
                    path,
                    at: 0,
                    what: Visit::Opened,
                })
                .collect()
        })
    }
    fn store(&self, v: &[Entry]) {
        // A list that can't be written must not stop anybody's work.
        if write(&self.file(), &v).is_ok() {
            let _ = fs::remove_file(self.former());
        }
    }
    pub fn add(&self, paths: &[PathBuf], what: Visit) {
        let _turn = self.turn.lock().unwrap_or_else(|e| e.into_inner());
        if !self.on.load(Ordering::Relaxed) {
            return;
        }
        let at = SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_secs());
        let new: Vec<Entry> = paths
            .iter()
            .filter(|p| !p.starts_with(&self.scratch))
            .map(|p| Entry {
                id: ff_jobs::id(),
                path: p.clone(),
                at,
                what,
            })
            .collect();
        if new.is_empty() {
            return;
        }
        let mut v = self.load();
        v.retain(|e| !new.iter().any(|n| n.path == e.path));
        v.splice(0..0, new);
        v.truncate(MOST);
        self.store(&v);
    }
    /// Entries from the newest, each with what the caller makes of its place.
    pub fn list(&self, open: impl Fn(PathBuf) -> Option<OpenedFile>) -> Vec<HistoryItem> {
        let v = {
            let _turn = self.turn.lock().unwrap_or_else(|e| e.into_inner());
            if !self.on.load(Ordering::Relaxed) {
                return vec![];
            }
            let v = self.load();
            // Names of entries must last until the next call.
            if !self.file().exists() && !v.is_empty() {
                self.store(&v);
            }
            v
        };
        let name = |p: Option<&Path>| {
            p.and_then(Path::file_name)
                .map_or_else(String::new, |n| n.to_string_lossy().into_owned())
        };
        v.into_iter()
            .map(|e| HistoryItem {
                id: e.id,
                name: name(Some(&e.path)),
                folder: name(e.path.parent()),
                at: e.at,
                what: e.what,
                file: if e.path.is_file() { open(e.path) } else { None },
            })
            .collect()
    }
    pub fn forget(&self, id: &str) {
        let _turn = self.turn.lock().unwrap_or_else(|e| e.into_inner());
        let mut v = self.load();
        v.retain(|e| e.id != id);
        self.store(&v);
    }
    pub fn clear(&self) {
        let _turn = self.turn.lock().unwrap_or_else(|e| e.into_inner());
        let _ = fs::remove_file(self.file());
        let _ = fs::remove_file(self.former());
    }
    pub fn keep(&self, on: bool) {
        self.on.store(on, Ordering::Relaxed);
        if !on {
            self.clear();
        }
    }
}
