//! The trusted side of the application: file access, sessions, jobs and settings.
//! The interface sends `Command`s holding opaque handles and never sees a path.
mod command;
mod files;
mod recovery;
mod settings;
mod store;
mod watch;

pub use command::{Command, Event, Reply, Saved};
pub use files::natural;
pub use recovery::Unsaved;
pub use settings::{SavedRecipe, Settings, WatchRule};
pub use store::Broker;

use std::path::{Path, PathBuf};

/// What the surrounding application provides: native dialogs and the desktop.
pub trait Shell: Send + Sync {
    fn pick_files(&self, many: bool, extensions: &[&str]) -> Vec<PathBuf>;
    fn pick_folder(&self) -> Option<PathBuf>;
    /// The dialog itself confirms overwriting an existing file.
    fn pick_save(&self, name: &str) -> Option<PathBuf>;
    fn open(&self, path: &Path) -> std::io::Result<()>;
    fn reveal(&self, path: &Path) -> std::io::Result<()>;
    /// RGBA pixels of a picture on the clipboard.
    fn clipboard_image(&self) -> Option<(u32, u32, Vec<u8>)>;
    fn emit(&self, event: Event);
}

/// Fixed locations chosen by the application, not by the interface.
pub struct Places {
    pub worker: PathBuf,
    pub config: PathBuf,
    pub cache: PathBuf,
    pub version: String,
}
