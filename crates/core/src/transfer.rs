//! Copying files between folders and drives, described as plain data.
use crate::{recipe::Conflict, FfError};
use serde::{Deserialize, Serialize};
use ts_rs::TS;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct TransferRequest {
    /// Grants of a folder, or of chosen files.
    pub from: String,
    /// Grant of a folder.
    pub to: String,
    #[serde(default)]
    #[ts(as = "Option<_>", optional)]
    pub conflict: Conflict,
    /// Removes each original after its copy was read back and the original was read once more.
    #[serde(default)]
    #[ts(as = "Option<_>", optional)]
    pub remove: bool,
    /// Takes hidden files along.
    #[serde(default)]
    #[ts(as = "Option<_>", optional)]
    pub hidden: bool,
    // Supplied only when starting the reviewed operation.
    #[ts(optional)]
    pub review: Option<String>,
}

/// What a transfer would do. Nothing was written.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct TransferPlan {
    pub files: usize,
    pub bytes: u64,
    /// Files whose name is taken at the destination by a file of another size.
    pub taken: usize,
    /// Files that seem to be there already: the same name and size. Their content is compared before they count.
    pub present: usize,
    /// Links, devices and folders that can't be read. They are left out.
    pub left_out: Vec<LeftOut>,
    pub left_out_count: usize,
    /// Free space at the destination, when the system tells.
    pub free: Option<u64>,
    /// Space the copies need there.
    pub needed: u64,
    // Single-use approval for this replacement review.
    pub review: Option<String>,
    // Relative names, including equal-sized files that may differ.
    pub conflicts: Vec<String>,
}
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct LeftOut {
    /// Place inside the chosen folder.
    pub name: String,
    pub why: LeftOutWhy,
}
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "kebab-case")]
#[ts(export)]
pub enum LeftOutWhy {
    Link,
    /// A device, pipe or socket.
    Special,
    Unreadable,
    TooDeep,
    Hidden,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "kebab-case")]
#[ts(export)]
pub enum TransferState {
    /// Another transfer goes first.
    Waiting,
    Running,
    Paused,
    /// Asked to end. The part that is being written goes first.
    Stopping,
    /// Stopped by something that concerns every file: a drive that is gone or full. It can go on.
    Halted,
    Completed,
    /// Went through every file, and some failed.
    Failed,
    Cancelled,
}
impl TransferState {
    pub fn finished(self) -> bool {
        matches!(self, Self::Completed | Self::Failed | Self::Cancelled)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "kebab-case")]
#[ts(export)]
pub enum FileState {
    Waiting,
    Copying,
    /// Reading the copy back from the destination.
    Checking,
    /// Copied and compared.
    Copied,
    /// Copied and compared, and the original was removed.
    Moved,
    /// The copy is complete, but the original had to stay.
    Kept,
    /// The same bytes were at the destination before.
    Present,
    /// The name was taken and the choice was to skip.
    Skipped,
    Failed,
}
impl FileState {
    pub fn finished(self) -> bool {
        !matches!(self, Self::Waiting | Self::Copying | Self::Checking)
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct TransferRow {
    /// Place inside the chosen folder, with `/` between folders.
    pub name: String,
    pub bytes: u64,
    pub state: FileState,
    /// Name at the destination, when it had to be another one.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub saved: Option<String>,
    /// SHA-256 of the copy as it was read back.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub digest: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub error: Option<FfError>,
}

/// The present state of a transfer without its files.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct TransferStatus {
    pub id: String,
    /// Names of the two folders, never their places.
    pub from: String,
    pub to: String,
    pub remove: bool,
    pub state: TransferState,
    /// Why it stopped, when `state` is halted.
    pub why: Option<FfError>,
    pub files: usize,
    pub bytes: u64,
    /// Files that are over, in any way, and those among them that failed or were skipped.
    pub done: usize,
    pub failed: usize,
    pub skipped: usize,
    pub copied_bytes: u64,
    pub left_out: usize,
    /// The file it works on.
    pub current: Option<String>,
    /// Bytes written in a second lately. Missing until enough was seen to tell.
    pub speed: Option<u64>,
    /// Seconds left, reading back included.
    pub left: Option<u32>,
}

/// A transfer that the end of the application interrupted.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct Interrupted {
    pub id: String,
    pub from: String,
    pub to: String,
    pub files: usize,
    pub done: usize,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "lowercase")]
#[ts(export)]
pub enum ListFormat {
    Csv,
    Json,
    #[serde(alias = "md")]
    Markdown,
}
