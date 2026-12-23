//! Shared contracts: operations, page selections, units, errors and recipes.
pub mod components;
pub mod convert;
pub mod data;
pub mod detail;
pub mod drawing;
pub mod error;
pub mod languages;
pub mod markdown;
pub mod model;
pub mod ops;
pub mod pages;
pub mod protocol;
pub mod publish;
pub mod ready;
pub mod recipe;
pub mod size;
pub mod transfer;
pub mod units;

pub use components::{Component, ComponentFile, ComponentKind, Components, InstalledComponent};
pub use convert::*;
pub use data::*;
pub use detail::*;
pub use drawing::*;
pub use error::{FfError, Result};
pub use languages::{AddedModel, InstalledModel, LanguageModel, Languages, ModelFile, ModelKind, OcrProfile, Tier};
pub use markdown::*;
pub use model::*;
pub use ops::*;
pub use publish::*;
pub use size::*;
pub use transfer::*;

/// Formats worth probing with the optional local media engines.
pub const MEDIA_EXTENSIONS: &[&str] = &[
    "mp4", "mov", "mkv", "avi", "webm", "m4v", "mpeg", "mpg", "ts", "flv", "mp3", "wav", "flac", "aac", "m4a", "ogg",
    "opus", "m2ts", "mts", "mka", "ogv", "wma", "wmv", "aif", "aiff", "3gp", "oga", "ac3",
];
