//! The trusted side of the application: file access, sessions, jobs and settings.
//! The interface sends `Command`s holding opaque handles and never sees a path.
mod capture;
mod command;
mod history;
mod local;
mod markdown;
mod print;
mod publish;
mod recovery;
mod settings;
mod store;
mod unfinished;
mod watch;

pub use command::{Command, Compared, ComparedSide, Event, Reply, Saved, ScratchPlace};
pub use ff_export::files::natural;
pub use history::{HistoryItem, Visit};
pub use markdown::{MarkdownAsk, MarkdownChange, MarkdownFile, MarkdownOpened, MarkdownReply, MarkdownSaved};
pub use publish::{MarkdownFormat, MarkdownStage, MarkdownStaged, Publishing};
pub use recovery::Unsaved;
pub use settings::{SavedRecipe, Settings, WatchRule};
pub use store::{Broker, Work};
pub use unfinished::Unfinished;

use std::path::{Path, PathBuf};

/// The only address the application can open, and only when the person activates the credit in the sidebar.
pub const WEBSITE: &str = "https://golamsorwar.com/";

/// What the surrounding application provides: native dialogs and the desktop.
pub trait Shell: Send + Sync {
    fn pick_files(&self, many: bool, extensions: &[&str]) -> Vec<PathBuf>;
    fn pick_folder(&self) -> Option<PathBuf>;
    /// The dialog itself confirms overwriting an existing file.
    fn pick_save(&self, name: &str) -> Option<PathBuf>;
    fn open(&self, path: &Path) -> std::io::Result<()>;
    fn reveal(&self, path: &Path) -> std::io::Result<()>;
    /// Opens [`WEBSITE`] in the default browser. It takes no address, so no other one can be asked for.
    fn open_website(&self) -> std::io::Result<()>;
    /// RGBA pixels of a picture on the clipboard.
    fn clipboard_image(&self) -> Option<(u32, u32, Vec<u8>)>;
    /// Puts RGBA pixels on the clipboard.
    fn copy_picture(&self, _width: u32, _height: u32, _pixels: Vec<u8>) -> std::io::Result<()> {
        Err(std::io::ErrorKind::Unsupported.into())
    }
    /// Puts a file on the clipboard, as copying it in a folder does.
    fn copy_file(&self, _path: &Path) -> std::io::Result<()> {
        Err(std::io::ErrorKind::Unsupported.into())
    }
    fn emit(&self, event: Event);
}

/// Fixed locations chosen by the application, not by the interface.
pub struct Places {
    pub worker: PathBuf,
    pub config: PathBuf,
    pub cache: PathBuf,
    pub version: String,
}
mod preview;
pub use preview::Preview;
