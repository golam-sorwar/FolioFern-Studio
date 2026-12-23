use serde::{Deserialize, Serialize};
use thiserror::Error;
use ts_rs::TS;

pub type Result<T> = std::result::Result<T, FfError>;

/// Typed failures. The interface maps each code to a message and a next action,
/// so `detail` must never contain document text, passwords or full paths.
#[derive(Debug, Clone, PartialEq, Error, Serialize, Deserialize, TS)]
#[serde(tag = "code", rename_all = "camelCase", rename_all_fields = "camelCase")]
#[ts(export)]
pub enum FfError {
    #[error("unsupported format: {what}")]
    UnsupportedFormat { what: String },
    #[error("the font {font} cannot encode this text: {detail}")]
    UnsupportedFont { font: String, detail: String },
    #[error("this edit is not supported: {detail}")]
    UnsupportedEdit { detail: String },
    #[error("a password is required")]
    PasswordRequired,
    #[error("the password is not correct")]
    WrongPassword,
    #[error("the document permissions do not allow this change")]
    PermissionDenied,
    #[error("the smallest candidate tested was {smallest_bytes} bytes; the limit is {max_bytes}")]
    SizeUnreachable {
        max_bytes: u64,
        smallest_bytes: u64,
        width: u32,
        height: u32,
        /// How the closest result was made, when pictures were saved with loss.
        #[serde(default)]
        #[ts(optional)]
        quality: Option<u8>,
        #[serde(default)]
        #[ts(optional)]
        dpi: Option<u32>,
    },
    #[error("not enough free disk space")]
    DiskFull,
    /// Known before anything was written. `scratch` tells the folder for temporary files from the destination.
    #[error("this needs {needed_mib} MiB of free disk space and there are {free_mib} MiB")]
    LowSpace {
        needed_mib: u64,
        free_mib: u64,
        scratch: bool,
    },
    #[error("the input changed after it was opened")]
    InputChanged,
    #[error("the destination already exists")]
    DestinationExists,
    #[error("component not installed: {pack}")]
    PackMissing { pack: String },
    #[error("verification failed: {detail}")]
    VerificationFailed { detail: String },
    #[error("cancelled")]
    Cancelled,
    #[error("this needs about {needed_mib} MiB and the safe budget is {budget_mib} MiB")]
    MemoryBudget { needed_mib: u64, budget_mib: u64 },
    #[error("the file is damaged: {detail}")]
    Damaged { detail: String },
    #[error("the document is signed; changing it would invalidate the signature")]
    SignedDocument,
    #[error("invalid request: {detail}")]
    InvalidRequest { detail: String },
    #[error("the processing worker stopped unexpectedly")]
    WorkerCrashed,
    #[error("file error: {detail}")]
    Io { detail: String },
}

impl FfError {
    /// Stable machine-readable error code matching the JSON `code` tag.
    pub fn code(&self) -> &'static str {
        match self {
            Self::UnsupportedFormat { .. } => "unsupportedFormat",
            Self::UnsupportedFont { .. } => "unsupportedFont",
            Self::UnsupportedEdit { .. } => "unsupportedEdit",
            Self::PasswordRequired => "passwordRequired",
            Self::WrongPassword => "wrongPassword",
            Self::PermissionDenied => "permissionDenied",
            Self::SizeUnreachable { .. } => "sizeUnreachable",
            Self::DiskFull => "diskFull",
            Self::LowSpace { .. } => "lowSpace",
            Self::InputChanged => "inputChanged",
            Self::DestinationExists => "destinationExists",
            Self::PackMissing { .. } => "packMissing",
            Self::VerificationFailed { .. } => "verificationFailed",
            Self::Cancelled => "cancelled",
            Self::MemoryBudget { .. } => "memoryBudget",
            Self::Damaged { .. } => "damaged",
            Self::SignedDocument => "signedDocument",
            Self::InvalidRequest { .. } => "invalidRequest",
            Self::WorkerCrashed => "workerCrashed",
            Self::Io { .. } => "io",
        }
    }
    pub fn invalid(d: impl Into<String>) -> Self {
        Self::InvalidRequest { detail: d.into() }
    }
    pub fn damaged(d: impl Into<String>) -> Self {
        Self::Damaged { detail: d.into() }
    }
    pub fn unsupported(d: impl Into<String>) -> Self {
        Self::UnsupportedFormat { what: d.into() }
    }
    pub fn edit(d: impl Into<String>) -> Self {
        Self::UnsupportedEdit { detail: d.into() }
    }
    pub fn verify(d: impl Into<String>) -> Self {
        Self::VerificationFailed { detail: d.into() }
    }
}

impl From<std::io::Error> for FfError {
    fn from(e: std::io::Error) -> Self {
        // ENOSPC and ERROR_DISK_FULL / ERROR_HANDLE_DISK_FULL
        if matches!(e.raw_os_error(), Some(28)) && cfg!(unix)
            || matches!(e.raw_os_error(), Some(112 | 39)) && cfg!(windows)
        {
            return Self::DiskFull;
        }
        Self::Io {
            detail: e.kind().to_string(),
        }
    }
}
