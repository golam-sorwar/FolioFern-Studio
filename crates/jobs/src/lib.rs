//! Worker processes, the global job queue and the viewing worker's client.
pub mod memory;
pub mod process;
pub mod queue;
pub mod scanner;
pub mod viewer;
pub use process::Program;
pub use queue::{Item, Queue, Target};
pub use scanner::Scanning;
pub use viewer::Viewer;

pub fn id() -> String {
    format!("{:032x}", rand::random::<u128>())
}
