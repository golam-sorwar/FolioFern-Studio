//! PDF structure, rendering, editing and verification.
//!
//! Structure and edits use `lopdf`; rendering, text geometry and independent
//! read-back use PDFium. Neither engine is trusted to check its own output.
pub mod annot;
pub mod archive;
pub mod bidi;
pub mod bitonal;
pub mod block;
pub mod changes;
pub mod check;
pub mod clean;
pub mod compare;
pub mod compress;
pub mod doc;
pub mod draw;
pub mod edit;
pub mod facts;
pub mod fields;
pub mod font;
pub mod forms;
pub mod geom;
pub mod images;
pub mod impose;
pub mod inspect;
pub mod layer;
pub mod object;
pub mod outline;
pub mod pages;
pub mod program;
pub mod protect;
pub mod rebuild;
pub mod redact;
pub mod reflow;
pub mod render;
pub mod rule;
pub mod salvage;
pub mod sign;
pub mod split;
pub mod trim;
pub mod trust;
pub mod walk;
pub mod weigh;

pub use doc::Doc;
pub use render::Pdfium;
