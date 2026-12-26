//! Values exchanged between the interface, the broker and the workers.
use crate::{
    recipe::Conflict, Area, FfError, FieldKind, FieldRule, ImageFormat, Kind, MetadataPolicy, Operation, OutlineItem,
};
use serde::{Deserialize, Serialize};
use ts_rs::TS;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct ImageInfo {
    pub format: String,
    /// Dimensions as displayed, after EXIF orientation.
    pub width: u32,
    pub height: u32,
    pub orientation: u8,
    pub ppi: Option<f32>,
    pub channels: u8,
    pub bit_depth: u8,
    pub alpha: bool,
    pub frames: u32,
    pub profile: Option<String>,
    pub metadata: Vec<String>,
    pub has_gps: bool,
    pub extension_mismatch: bool,
    /// Width and height of every page, for files with several.
    #[serde(default)]
    pub page_sizes: Vec<[u32; 2]>,
    /// When the photo was taken, as `2024-05-31T18:04:59`.
    #[serde(default)]
    #[ts(optional)]
    pub taken: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct PageInfo {
    pub width: f32,
    pub height: f32,
    pub rotation: i32,
    pub label: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase", default)]
#[ts(export)]
pub struct PdfInfo {
    pub pages: Vec<PageInfo>,
    pub version: String,
    pub title: Option<String>,
    pub author: Option<String>,
    pub subject: Option<String>,
    pub keywords: Option<String>,
    pub language: Option<String>,
    pub encrypted: bool,
    pub may_edit: bool,
    pub signed: bool,
    pub tagged: bool,
    pub form_fields: usize,
    pub xfa: bool,
    pub scripts: usize,
    pub attachments: Vec<String>,
    pub layers: Vec<String>,
    pub fonts: Vec<String>,
    pub outline: Vec<OutlineItem>,
}

/// One run of text as painted by a single operator, with its visual box.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct TextRun {
    pub index: usize,
    pub text: String,
    pub area: Area,
    pub font: String,
    pub size: f32,
    /// Empty when the run can be rewritten; otherwise the reason it cannot.
    pub blocked: String,
    pub hidden: bool,
}

/// A paragraph, heading or single line that is edited as a whole.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct TextBlock {
    pub index: usize,
    pub text: String,
    pub area: Area,
    pub lines: usize,
    pub align: crate::ops::TextAlign,
    /// Distance between baselines, in points.
    pub leading: f32,
    /// First-line indent, in points. Negative for a hanging indent.
    pub indent: f32,
    /// Degrees, clockwise as displayed.
    pub angle: f32,
    /// Consecutive parts that look the same, covering the whole text.
    pub spans: Vec<TextSpan>,
    /// Empty when the block can be rewritten; otherwise the reason it cannot.
    pub blocked: String,
    pub fonts: Vec<FontUse>,
    /// Further paragraphs this text flows on into, when several are edited as one.
    pub linked: Vec<usize>,
}
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct FontUse {
    pub name: String,
    pub embedded: bool,
    /// Only some of the characters came with the document.
    pub subset: bool,
}
/// Offsets count UTF-16 units, as the interface does.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct TextSpan {
    pub from: usize,
    pub to: usize,
    pub font: String,
    pub size: f32,
    /// `#rrggbb`, or empty when the colour has no exact screen value.
    pub colour: String,
    pub bold: bool,
    pub italic: bool,
    pub underline: bool,
    pub strike: bool,
    /// Extra distance between letters, in points.
    pub spacing: f32,
    /// Extra distance between words, in points.
    pub words: f32,
    /// Width of the letters in percent of their natural width.
    pub stretch: f32,
    pub script: crate::ops::Script,
}
/// Where a line of an edited paragraph stands, for the caret and the selection.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct TextLine {
    /// First and last position in the text, in UTF-16 units. The end includes the space or break after the line.
    pub from: usize,
    pub to: usize,
    /// Start of the baseline on the page as displayed.
    pub x: f32,
    pub y: f32,
    pub up: f32,
    pub down: f32,
    /// Start and end of each unit, as distances along the baseline. The end comes first for right-to-left text.
    pub chars: Vec<[f32; 2]>,
}
/// Characters the document's own font cannot show, and the font used to show them for now.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct MissingFont {
    pub font: String,
    pub text: String,
    pub used: String,
    /// Other fonts that hold the characters, closest first.
    pub offers: Vec<String>,
}
/// A paragraph while it is being typed, exactly as it would be saved.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct TextDraft {
    pub lines: Vec<TextLine>,
    /// Degrees, clockwise as displayed.
    pub angle: f32,
    pub area: Area,
    /// The part of the page that may look different from before the change.
    pub changed: Area,
    pub warnings: Vec<Warning>,
    /// Set while a replacement font waits for approval.
    pub missing: Vec<MissingFont>,
    /// Lines at the end that have no room above the lower edge of the text on this page.
    pub over: usize,
    pub carried: Option<Carried>,
}
/// What went to the following page.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct Carried {
    pub page: usize,
    pub lines: usize,
    /// The part of that page that may look different.
    pub changed: Area,
}
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct ShapeObject {
    pub index: usize,
    pub area: Area,
    pub fill: Option<String>,
    pub stroke: Option<String>,
    pub width: f32,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct Word {
    pub text: String,
    pub area: Area,
    pub line: u32,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct ImageObject {
    pub index: usize,
    pub area: Area,
    pub width: u32,
    pub height: u32,
    pub shared: bool,
    /// Only a part of it shows, and the whole can be shown again.
    pub cropped: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct AnnotationInfo {
    pub page: usize,
    pub index: usize,
    pub kind: String,
    pub area: Area,
    pub contents: String,
    pub author: String,
    /// The comment on the same page that this one answers.
    pub reply_to: Option<usize>,
    /// The last decision about it.
    pub status: crate::ReviewStatus,
    /// Who decided.
    pub status_by: String,
    /// As `2026-01-31 09:30 UTC`.
    pub modified: Option<String>,
    /// `#rrggbb`, or empty.
    pub colour: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct FormField {
    pub name: String,
    pub label: String,
    pub kind: Option<FieldKind>,
    pub type_name: String,
    pub value: String,
    pub options: Vec<String>,
    pub page: Option<usize>,
    pub area: Area,
    pub required: bool,
    pub read_only: bool,
    /// What it works out or accepts, as far as it is known.
    pub rule: Option<FieldRule>,
    /// It holds a script that was not understood. It is never run.
    pub script: bool,
}

/// What a page is made of, which decides what can be done with its words.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "kebab-case")]
#[ts(export)]
pub enum PageKind {
    #[default]
    Text,
    Empty,
    /// A picture of a page, without words.
    Scan,
    /// A picture of a page with recognised words behind it.
    ScanWithWords,
    /// Letters drawn as shapes, without words.
    Outlines,
    /// Pictures and shapes only.
    Graphics,
}
/// One place where find and replace would change text.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct Replacement {
    pub page: usize,
    pub areas: Vec<Area>,
    /// Text around the match, then the match itself.
    pub before: String,
    pub found: String,
    pub after: String,
    pub outcome: Outcome,
    /// More about an outcome other than `replaced`.
    pub detail: String,
}
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "kebab-case")]
#[ts(export)]
pub enum Outcome {
    Replaced,
    /// Replaced, but the longer text now runs into something else.
    Overlaps,
    /// Replaced with a similar font for some characters.
    SimilarFont,
    LeftOut,
    MissingFont,
    Blocked,
}
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase", default)]
#[ts(export)]
pub struct PageContent {
    pub kind: PageKind,
    pub runs: Vec<TextRun>,
    pub blocks: Vec<TextBlock>,
    pub shapes: Vec<ShapeObject>,
    pub words: Vec<Word>,
    pub images: Vec<ImageObject>,
    pub annotations: Vec<AnnotationInfo>,
    pub fields: Vec<FormField>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct SearchHit {
    pub page: usize,
    pub areas: Vec<Area>,
    pub context: String,
}

/// How a picture differs from another of the same size. Colour counts from 0 to 255 where it can be seen;
/// transparency is measured apart, because an average over the whole picture hides a damaged edge.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct PictureDifference {
    /// Every number of every pixel is the same, and so are colours, frames and times.
    pub identical: bool,
    /// Share of the pixels that differ at all, from 0 to 1.
    pub changed: f32,
    pub mean: f32,
    pub most: f32,
    /// Difference of the transparency where either picture is partly transparent. None without such pixels.
    pub edge_mean: Option<f32>,
    pub edge_most: Option<f32>,
    /// Frames before and after.
    pub frames: [u32; 2],
    /// Largest difference of the time at which a frame appears or ends, in milliseconds.
    pub timing: u32,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct PageDifference {
    pub left: Option<usize>,
    pub right: Option<usize>,
    pub regions: Vec<Area>,
    pub added: Vec<String>,
    pub removed: Vec<String>,
    /// The same words, joined into changes with their places.
    pub changes: Vec<crate::TextChange>,
    /// Changed areas that hold no changed words, such as pictures and lines.
    pub graphics: Vec<Area>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[serde(tag = "type", rename_all = "camelCase")]
#[ts(export)]
pub enum Inspection {
    Image(ImageInfo),
    Pdf(PdfInfo),
    Document {
        format: String,
        #[serde(default)]
        #[ts(as = "Option<_>")]
        parts: crate::OfficeParts,
    },
    Media {
        #[ts(
            type = "{duration:number,width:number,height:number,codec:string,videoTracks:number,audioTracks:number,subtitleTracks:number,bytes:number,hdr:boolean,fps:number,variable:boolean,alpha:boolean,chapters:number,readable:boolean}"
        )]
        details: serde_json::Value,
    },
}

impl Inspection {
    pub fn kind(&self) -> Kind {
        match self {
            Self::Image(_) => Kind::Image,
            Self::Pdf(_) => Kind::Pdf,
            Self::Media { .. } => Kind::Media,
            Self::Document { .. } => Kind::Document,
        }
    }
}

/// An opened input. The interface never receives the full path.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct OpenedFile {
    pub handle: String,
    pub revision: String,
    pub name: String,
    pub bytes: u64,
    pub info: Option<Inspection>,
    pub error: Option<FfError>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub enum JobState {
    Queued,
    Running,
    Paused,
    Verifying,
    Committing,
    Completed,
    Failed,
    Cancelled,
}
impl JobState {
    pub fn finished(self) -> bool {
        matches!(self, Self::Completed | Self::Failed | Self::Cancelled)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize, TS)]
#[serde(rename_all = "lowercase")]
#[ts(export)]
pub enum Resource {
    /// Decides before every task from the power supply, the processor and the memory that is free.
    #[serde(alias = "automatic")]
    Auto,
    Eco,
    #[default]
    Balanced,
    #[serde(alias = "performance")]
    Fast,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct JobInput {
    pub handle: String,
    pub revision: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct Destination {
    /// A folder or exact-file grant issued by the save dialog.
    pub grant: String,
    #[serde(default)]
    pub conflict: Conflict,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export, optional_fields)]
pub struct JobRequest {
    pub schema: u32,
    pub inputs: Vec<JobInput>,
    /// Files every item needs besides its own input, such as a watermark picture.
    #[serde(default)]
    #[ts(as = "Option<_>")]
    pub extras: Vec<JobInput>,
    pub steps: Vec<Operation>,
    /// Name pattern such as `{stem}-{width}x{height}.{ext}`.
    #[serde(default)]
    #[ts(as = "Option<_>")]
    pub pattern: String,
    /// Without one, results stay as private drafts until they are saved.
    pub destination: Option<Destination>,
    #[serde(default)]
    #[ts(as = "Option<_>")]
    pub resource: Resource,
    /// Treat all inputs as one item (merge) instead of one item per input.
    #[serde(default)]
    #[ts(as = "Option<_>")]
    pub combine: bool,
    /// Names for the results without their ending, one for each input, in place of the names of the files.
    #[serde(default)]
    #[ts(as = "Option<_>")]
    pub names: Vec<String>,
    /// Files that need other steps than the rest, or are left out.
    #[serde(default)]
    #[ts(as = "Option<_>")]
    pub exceptions: Vec<crate::ready::Exception>,
}

#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase", default)]
#[ts(export)]
pub struct OutputFacts {
    pub bytes: u64,
    pub width: Option<u32>,
    pub height: Option<u32>,
    pub pages: Option<u32>,
    pub quality: Option<u8>,
    /// The original bytes were already the best valid result.
    pub unchanged: bool,
    /// When the photo was taken, for file names.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub taken: Option<String>,
    pub warnings: Vec<Warning>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct Warning {
    pub code: String,
    pub detail: String,
}
impl Warning {
    pub fn new(code: &str, detail: impl Into<String>) -> Self {
        Self {
            code: code.into(),
            detail: detail.into(),
        }
    }
}

/// A committed file. `handle` allows Open and Reveal without exposing a path.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct OutputFile {
    pub handle: String,
    pub name: String,
    pub saved: bool,
    pub facts: OutputFacts,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct JobItem {
    pub name: String,
    pub input_bytes: u64,
    pub state: JobState,
    pub phase: String,
    pub done: u32,
    pub total: Option<u32>,
    pub outputs: Vec<OutputFile>,
    pub error: Option<FfError>,
    /// Work on this file has begun and its process is held, so it goes on where it stopped.
    /// Files that are paused without this have not begun.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    #[ts(as = "Option<bool>", optional)]
    pub held: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub pace: Option<Pace>,
}

/// How long a file has taken, and what that says about the rest of its present step.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct Pace {
    /// Time spent on it so far, without pauses.
    pub seconds: f32,
    /// Steps in a second. Missing until enough was seen to tell.
    pub rate: Option<f32>,
    /// Seconds until the present step ends, at that rate.
    pub left: Option<u32>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct JobEvent {
    pub job: String,
    #[ts(type = "number")]
    pub sequence: u64,
    pub index: usize,
    pub item: JobItem,
    pub state: JobState,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct JobSnapshot {
    pub job: String,
    pub state: JobState,
    pub items: Vec<JobItem>,
}

/// What the interface knows about an open document.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct Session {
    pub session: String,
    pub name: String,
    pub bytes: u64,
    pub info: Inspection,
    /// Increases with every edit, undo and redo; views use it to drop stale tiles.
    pub version: u32,
    pub undo: Option<String>,
    pub redo: Option<String>,
    pub dirty: bool,
    /// Every page still stands where it was when the document was opened.
    pub same_pages: bool,
    pub warnings: Vec<Warning>,
}

/// Optional parts present on this machine.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase", default)]
#[ts(export)]
pub struct Capabilities {
    pub pdf: bool,
    pub office: bool,
    pub ocr_languages: Vec<String>,
    pub heic: bool,
    /// The local subject separation model, and an independent PDF/A validator.
    pub background: bool,
    pub archive_check: bool,
    /// Identifiers of the components that are ready, such as `en-de` and `restore`.
    #[serde(default)]
    pub components: Vec<String>,
    pub encoders: Vec<ImageFormat>,
    pub version: String,
    pub platform: String,
}

pub const DEFAULT_POLICY: MetadataPolicy = MetadataPolicy::Preserve;

/// Result of checking one certificate signature.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub enum Integrity {
    /// The signed bytes are exactly those the signer saw.
    Intact,
    Broken,
    /// The signature uses a method this application cannot check.
    Unsupported,
}
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct SignatureInfo {
    pub signer: String,
    pub issuer: String,
    pub self_signed: bool,
    /// Claimed by the signer's computer, as `2026-01-31 09:30 UTC`.
    pub signed_at: Option<String>,
    pub valid_until: Option<String>,
    pub in_date: bool,
    pub reason: String,
    pub integrity: Integrity,
    /// Content was added to the file after this signature.
    pub later_changes: bool,
    /// Which saved version of the file it covers, counted from 1, and how many there are.
    pub version: usize,
    pub versions: usize,
    /// Bytes under this signature.
    pub covered: u64,
    /// What was added afterwards. None when that could not be worked out.
    pub additions: Option<Vec<Addition>>,
    /// The author certified the document: 1 allows no change, 2 filling in and signing, 3 comments too.
    pub certified: Option<u8>,
    /// Whether later changes stay within that. None without a certification or when it is not known.
    pub allowed: Option<bool>,
    pub trust: ChainTrust,
    /// Names from the signer up to the last certificate that was found.
    pub chain: Vec<String>,
    pub revoked: Revocation,
    pub stamp: Option<TimeStamp>,
    /// The whole signature is a time stamp for the document, not a person's.
    pub is_stamp: bool,
}

/// Something added to a document after it was signed.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize, TS)]
#[serde(rename_all = "kebab-case")]
#[ts(export)]
pub enum Addition {
    /// Certificates and revocation lists that help to check signatures.
    Evidence,
    TimeStamp,
    Signature,
    Answers,
    Comments,
    /// Pages, text, scripts or anything else.
    Content,
}
/// Whether a certificate leads to one that the person chose to trust on this computer.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "kebab-case")]
#[ts(export)]
pub enum ChainTrust {
    /// Certificates between the signer and a trusted one are missing, or nothing was chosen to be trusted.
    #[default]
    Unknown,
    Trusted,
    /// The chain is complete and ends at a certificate nobody chose to trust.
    NotTrusted,
    /// A certificate in the chain is not valid for this: expired, badly signed or not allowed to issue others.
    Invalid,
}
/// What lists stored inside the document say. Nothing is ever fetched.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "kebab-case")]
#[ts(export)]
pub enum Revocation {
    #[default]
    Unknown,
    NotListed,
    /// A list was found, but it doesn't cover the time that matters.
    Outdated,
    Revoked,
}
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct TimeStamp {
    /// Stated by the time stamp, not by this computer.
    pub time: String,
    pub authority: String,
    pub integrity: Integrity,
    pub trust: ChainTrust,
}

/// Something in a file that its pages don't show, or don't show clearly.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct HiddenItem {
    pub part: crate::CleanPart,
    pub count: usize,
    /// A few names or kinds, for recognising it.
    pub examples: Vec<String>,
    pub pages: Vec<usize>,
    /// Cleaning can remove it. Otherwise it needs another tool.
    pub removable: bool,
}

/// Text that may need to be removed, for review.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct SensitiveHit {
    pub kind: crate::SensitiveKind,
    pub text: String,
    pub page: usize,
    pub areas: Vec<Area>,
    pub context: String,
}

/// A column of a data file and where its values go.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct DataColumn {
    pub name: String,
    pub field: Option<String>,
    pub empty: usize,
    pub sample: String,
}
/// What filling a form from a data file would do, before anything is made.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct DataPreview {
    pub rows: usize,
    pub columns: Vec<DataColumn>,
    /// Fields that can be filled.
    pub fields: Vec<String>,
    /// Fields that no column fills.
    pub unfilled: Vec<String>,
    pub sheets: Vec<String>,
    pub sheet: Option<String>,
    /// Names of the first copies.
    pub names: Vec<String>,
    /// Rows, counted from 1, whose name repeats an earlier one or lacks a value.
    pub same_name: Vec<usize>,
    pub no_name: Vec<usize>,
    /// Rows that repeat an earlier row completely.
    pub same_row: Vec<usize>,
    /// Rows without a value for a required field.
    pub missing: Vec<usize>,
    /// Rows with a value its field refuses, and why.
    pub refused: Vec<(usize, String)>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub enum CheckArea {
    Reading,
    Printing,
    Privacy,
}
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub enum Level {
    Good,
    Info,
    Warning,
    Problem,
}
/// What a page is made of.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct PageNote {
    pub kind: PageKind,
    /// Letters that can be selected, and how many of them have no known meaning.
    pub letters: usize,
    pub unknown: usize,
    /// Letters the font has no shape for, which usually show as empty boxes.
    pub boxes: usize,
    /// Lowest resolution of a picture on the page, at its printed size.
    pub dpi: Option<f32>,
}
/// One automatic observation. Pages count from zero; none means the whole document.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct Finding {
    pub area: CheckArea,
    pub level: Level,
    pub code: String,
    pub detail: String,
    pub pages: Vec<usize>,
}
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct DocumentCheck {
    /// What each page is made of.
    pub pages: Vec<PageNote>,
    pub findings: Vec<Finding>,
    pub signatures: Vec<SignatureInfo>,
}

/// What a request would make, before anything runs.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct Expected {
    /// Parts that only the work itself can tell are shown as "…".
    pub name: String,
    pub exact: bool,
    /// More than one file may come out.
    pub several: bool,
    /// A file with this name is already in the results folder.
    pub taken: bool,
    /// An earlier file of the same request gets this name too.
    pub repeated: bool,
    /// The file lies in the results folder, so it is probably an earlier result.
    pub inside: bool,
}
/// One recognised word, in display points.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct OcrWord {
    pub text: String,
    pub area: crate::Area,
    /// The engine's own mark from 0 to 100. It is not a probability.
    pub confidence: f32,
    pub line: u32,
    pub block: u32,
    /// A gap follows. Languages written without spaces have none inside a line.
    pub space: bool,
    /// Clockwise degrees that bring this word upright, where it stands differently from its page.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub turn: Option<u16>,
}
/// The words of one page in the order they are read.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize, TS)]
#[serde(default)]
#[ts(export)]
pub struct OcrPage {
    /// Counts from zero.
    pub page: usize,
    pub width: f32,
    pub height: f32,
    /// Clockwise degrees that bring the text upright.
    pub turn: u16,
    /// Writing system that was detected; empty when that was not asked or not certain.
    pub script: String,
    pub languages: Vec<String>,
    /// Lines run from top to bottom.
    pub vertical: bool,
    pub words: Vec<OcrWord>,
}
/// One line of text that takes the place of a line in a scan.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct RebuiltLine {
    pub text: String,
    /// Where the letters stood, in display points.
    pub area: crate::Area,
    /// The text is what stood there, so the place tells its size.
    pub recognised: bool,
}
/// Languages that could suit a page, best first. A suggestion, never a decision.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct LanguageGuess {
    pub turn: u16,
    pub script: String,
    pub ranked: Vec<RankedLanguage>,
}
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct RankedLanguage {
    pub id: String,
    /// Average mark of the words on a sample of the page.
    pub score: f32,
}
