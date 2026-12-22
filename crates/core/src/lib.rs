//! Shared contracts: operations, page selections, units, errors and recipes.
pub mod error;
pub mod model;
pub mod ops;
pub mod pages;
pub mod protocol;
pub mod ready;
pub mod recipe;
pub mod units;

pub use error::{FfError, Result};
pub use model::*;
pub use ops::*;
