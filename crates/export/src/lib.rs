//! Output naming and transactional publishing. Nothing here ever writes to an input in place.
pub mod disk;
pub mod files;
pub mod names;
pub mod pack;
pub mod publish;
pub mod report;
pub mod transfer;
pub use names::{expand, sanitise, Tokens};
pub use publish::{is_one_of, publish, Identity, Outcome};
