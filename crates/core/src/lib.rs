//! Shared contracts: operations, page selections, units, errors and recipes.
pub mod error;
pub mod model;
pub mod ops;
pub mod pages;
pub mod protocol;
pub mod recipe;
pub mod units;

pub use error::{FfError, Result};
pub use model::*;
pub use ops::*;

/// Formats worth probing with the optional local media engines.
pub const MEDIA_EXTENSIONS: &[&str] = &[
    "mp4", "mov", "mkv", "avi", "webm", "m4v", "mpeg", "mpg", "ts", "flv", "mp3", "wav", "flac", "aac", "m4a", "ogg",
    "opus", "m2ts", "mka", "ogv", "wma", "wmv",
];
