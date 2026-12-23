//! What the page is told about a diagram, chart or map of a Markdown document.
use serde::{Deserialize, Serialize};
use ts_rs::TS;

/// Something wrong or left out. Line and column count from 0 inside the source of the drawing.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct MdDrawingNote {
    pub line: u32,
    pub column: u32,
    pub message: String,
}
/// Words that appear when somebody points at a part. Sizes are in points.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct MdDrawingSpot {
    pub x: f64,
    pub y: f64,
    pub w: f64,
    pub h: f64,
    pub words: String,
}
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct MdDrawing {
    /// Empty when nothing could be drawn yet. It holds outlines only: no address, no script and no font.
    pub svg: String,
    /// In points.
    pub w: f64,
    pub h: f64,
    /// What it shows, for people who cannot see it.
    pub alt: String,
    pub notes: Vec<MdDrawingNote>,
    /// Its numbers, headings first.
    pub table: Vec<Vec<String>>,
    pub spots: Vec<MdDrawingSpot>,
    /// `svg` belongs to an earlier source, because the present one has a mistake.
    pub stale: bool,
    pub trouble: Option<MdDrawingNote>,
}
/// A fence to draw alone, with the room it gets on a page.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[serde(deny_unknown_fields)]
#[ts(export)]
pub struct MdFence {
    /// The same for as long as somebody writes in this fence.
    pub block: u32,
    pub language: String,
    pub info: String,
    pub source: String,
    /// In points, like the size of ordinary text.
    pub width: f64,
    pub height: f64,
    pub size: f64,
}
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub enum MdDrawingKind {
    Svg,
    Png,
    Pdf,
}
/// A working example that can be put into a document.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct MdDrawingTemplate {
    /// `Diagrams`, `Software`, `Plans`, `Charts` or `Maps`.
    pub group: String,
    pub name: String,
    /// Stands behind the three marks that open the fence.
    pub language: String,
    pub source: String,
}
