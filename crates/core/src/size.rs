//! What makes a PDF large, and what compressing it can change.
use crate::Preset;
use serde::{Deserialize, Serialize};
use ts_rs::TS;

/// What part of a file takes up space.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize, TS)]
#[serde(rename_all = "kebab-case")]
#[ts(export)]
pub enum SizeKind {
    Photo,
    /// Dark marks on plain paper: scans, forms, small print.
    Scan,
    /// Pictures with one bit for each point.
    BlackWhite,
    /// Logos, codes and diagrams with few exact colours.
    Drawing,
    /// Transparency of pictures.
    Mask,
    Font,
    /// Text, lines and shapes of the pages.
    Content,
    Attachment,
    /// Colour profiles, descriptions, thumbnails and data of other programs.
    Details,
    /// Lists that hold the file together, and what earlier versions left behind.
    Structure,
}

/// Why a part keeps its size with the chosen settings.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "kebab-case")]
#[ts(export)]
pub enum SizeReason {
    /// These settings make it smaller.
    Shrinks,
    /// It already has the resolution and quality these settings ask for.
    AlreadyFine,
    /// Saving it again would not make it smaller.
    AlreadyPacked,
    /// Small print stays readable.
    Readable,
    /// Exact colours and hard edges would blur.
    Sharp,
    /// Black-and-white pictures keep their exact shapes.
    ExactShapes,
    /// Colours made for printing stay inks with this setting.
    PrintColours,
    /// Inks with a name are never converted.
    SpotColours,
    /// Certain exact colours are see-through.
    ColourKey,
    /// This way of storing pictures can't be read.
    Unreadable,
    /// Without loss, pictures keep every point.
    Lossless,
    /// Letters nobody uses are only taken out for a size limit or strong settings.
    WholeFont,
    /// A form may still need its letters.
    FormFont,
    /// Only the letters in use are inside.
    LettersInUse,
    /// Text and lines are already packed without loss.
    Exact,
    /// Part of a comment, a stamp or a pattern, not of a page itself.
    NotOnPage,
    /// Removed with “Clean before sharing”, not by compressing.
    KeptOnPurpose,
}

/// One large part of a file.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct SizeItem {
    pub kind: SizeKind,
    /// Name of a font or attached file.
    pub name: String,
    pub bytes: u64,
    /// Pages that show it, counted from zero, up to a readable number.
    pub pages: Vec<usize>,
    /// How many pages share it. It is counted once.
    pub shared: usize,
    pub width: u32,
    pub height: u32,
    /// Points per inch where it is shown largest.
    pub dpi: Option<u32>,
    pub reason: SizeReason,
    /// Size after compressing it with these settings.
    pub after: Option<u64>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct SizeShare {
    pub kind: SizeKind,
    pub bytes: u64,
    pub count: usize,
}

/// What pages that become pictures would no longer have.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct Losses {
    /// Pages with text that can be selected and searched.
    pub text_pages: usize,
    pub links: usize,
    pub fields: usize,
    pub bookmarks: usize,
    pub comments: usize,
    pub attachments: usize,
    pub layers: usize,
    pub tagged: bool,
    pub signed: bool,
}

/// Where the bytes of a file are.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct SizeReport {
    pub total: u64,
    pub pages: usize,
    /// Largest first. Everything adds up to the size of the file.
    pub shares: Vec<SizeShare>,
    /// The largest parts, largest first.
    pub items: Vec<SizeItem>,
    /// Bytes stored more than once, which compressing removes.
    pub repeated: u64,
    pub losses: Losses,
}

/// The settings a report is made for.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct SizeAsk {
    pub preset: Preset,
    pub limited: bool,
    pub dpi: Option<f32>,
    pub quality: Option<u8>,
}
