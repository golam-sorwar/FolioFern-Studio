//! Every processing command as constrained data. The editor, quick tools, batch
//! jobs and the command line all submit these same values.
use crate::{
    BoxKind, CommentFormat, CompareOptions, OcrPage, OcrProfile, OfficeOptions, PageLook, PrintSetup, RebuiltLine,
    ReportFormat, ReviewStatus, TableOptions,
};
use serde::{Deserialize, Serialize};
use ts_rs::TS;

fn five() -> usize {
    5
}
fn yes() -> bool {
    true
}
fn all() -> String {
    "all".into()
}
fn half() -> f32 {
    0.5
}
fn one() -> f32 {
    1.0
}

/// The place on the following page for the end of a paragraph, chosen by a person.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct NextPage {
    /// A paragraph of that page, or nothing where the page has no text.
    pub block: Option<usize>,
    /// Its text, so that a change in between is noticed.
    pub old: String,
    /// The lines become the beginning of that paragraph instead of standing above it.
    pub join: bool,
}

/// Password text. Debug output is masked, and recipes reject operations holding one.
#[derive(Clone, PartialEq, Default, Serialize, Deserialize, TS)]
#[ts(export, type = "string")]
pub struct Secret(pub String);
impl std::fmt::Debug for Secret {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("***")
    }
}

macro_rules! choice {
    ($name:ident { $first:ident $(, $rest:ident)* $(,)? }) => {
        #[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize, TS)]
        #[serde(rename_all = "kebab-case")]
        #[ts(export)]
        pub enum $name { #[default] $first $(, $rest)* }
    };
}

choice!(OrientMode { Auto, Ignore });
choice!(ResizeMode {
    Fit,
    Cover,
    Pad,
    Stretch
});
choice!(Anchor {
    Centre,
    TopLeft,
    Top,
    TopRight,
    Left,
    Right,
    BottomLeft,
    Bottom,
    BottomRight
});
choice!(Filter {
    Lanczos,
    Bicubic,
    Nearest
});
choice!(Axis { Horizontal, Vertical });
choice!(MetadataPolicy {
    Preserve,
    RemovePersonal,
    Strip,
    KeepDate
});
choice!(ColourPolicy { Keep, Srgb });
choice!(ObscureMode { Opaque, Blur, Pixelate });
choice!(PageFit { Fit, Fill, Centre });
choice!(NumberStyle {
    Arabic,
    RomanLower,
    RomanUpper
});
choice!(Preset {
    Print,
    Screen,
    Smallest,
    Reconstruct,
    Lossless,
    High,
    Email,
    Scan,
});
choice!(RebuildFont { Sans, Serif, Mono });
choice!(OcrMode { Missing, Replace });
choice!(OcrFormat {
    Text,
    Hocr,
    Tsv,
    Json,
    Markdown,
    Html,
    Docx
});
// Bilingual results show original and translation side by side, as a web page or a Word document.
choice!(TranslationFormat {
    Text,
    Markdown,
    Bilingual,
    BilingualDocx
});
choice!(AnnotKind {
    Highlight,
    Underline,
    Squiggly,
    StrikeOut,
    Note,
    FreeText,
    Ink
});
choice!(TextAlign {
    Left,
    Centre,
    Right,
    Justify
});
choice!(ObjectKind { Text, Picture, Shape });
choice!(Order { Front, Back });
/// A change of look for part of a text. Offsets count UTF-16 units of the new text.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase", default)]
#[ts(export, optional_fields)]
pub struct TextStyle {
    pub from: usize,
    pub to: usize,
    pub font: Option<String>,
    pub size: Option<f32>,
    pub colour: Option<String>,
    pub bold: Option<bool>,
    pub italic: Option<bool>,
    pub underline: Option<bool>,
    pub strike: Option<bool>,
    /// Extra distance between letters, in points.
    pub spacing: Option<f32>,
    /// Extra distance between words, in points.
    pub words: Option<f32>,
    /// Width of the letters in percent of their natural width.
    pub stretch: Option<f32>,
    pub script: Option<Script>,
    /// For new text: a position in the old text whose look it takes.
    pub like: Option<usize>,
}
choice!(Script {
    Normal,
    Raised,
    Lowered
});
// What to do with text that has become too long for its place.
choice!(TextFit {
    Wrap,
    Hyphenate,
    Extend,
    Tighten,
    Shrink
});
/// Something on a page. The area is where it was when it was chosen, which guards against stale choices.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct ObjectRef {
    pub kind: ObjectKind,
    pub index: usize,
    pub area: Area,
}
/// Limits a picture to a part of itself. Without an area the whole picture shows again.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct Crop {
    pub area: Option<Area>,
    /// Cuts to the largest ellipse in the area.
    #[serde(default)]
    pub round: bool,
}
choice!(FieldKind {
    Text,
    Multiline,
    Checkbox,
    Dropdown,
    Radio,
    List,
    Date,
    Signature
});
choice!(Reckon {
    Sum,
    Product,
    Average,
    Least,
    Greatest
});
/// What a field works out or accepts. It is data that is computed here, never a script that is run.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase", default, deny_unknown_fields)]
#[ts(export, optional_fields)]
pub struct FieldRule {
    /// Works the value out from the fields in `from`.
    pub reckon: Option<Reckon>,
    #[ts(as = "Option<_>")]
    pub from: Vec<String>,
    /// Digits after the point. The value has to be a number.
    pub decimals: Option<u8>,
    pub least: Option<f64>,
    pub most: Option<f64>,
    /// The value has to be a date written this way, such as `yyyy-mm-dd`.
    pub date: Option<String>,
    /// Most characters it holds.
    pub longest: Option<u32>,
}
/// A field to add to a page.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase", default, deny_unknown_fields)]
#[ts(export, optional_fields)]
pub struct NewField {
    pub page: usize,
    pub area: Area,
    pub kind: FieldKind,
    pub name: String,
    #[ts(as = "Option<_>")]
    pub options: Vec<String>,
    #[ts(as = "Option<_>")]
    pub required: bool,
    #[ts(as = "Option<_>")]
    pub tooltip: String,
    pub rule: Option<FieldRule>,
}
/// Which column of a data file fills which field.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct ColumnUse {
    pub column: String,
    pub field: String,
}
// Things a document carries besides what its pages show.
choice!(CleanPart {
    Details,
    PictureDetails,
    Attachments,
    Comments,
    Forms,
    Scripts,
    Links,
    Thumbnails,
    HiddenLayers,
    HiddenText,
    OutsidePage,
    Signatures,
    EarlierVersions,
    Covered,
});
impl CleanPart {
    /// The word used in recipes, such as `picture-details`.
    pub fn name(self) -> String {
        serde_json::to_value(self)
            .ok()
            .and_then(|v| v.as_str().map(str::to_owned))
            .unwrap_or_default()
    }
}
// Kinds of text that often should not be shared.
choice!(SensitiveKind {
    Term,
    Email,
    Phone,
    Card,
    BankAccount,
    Identity,
    Date,
    Web
});
choice!(ScanLook {
    Keep,
    Colour,
    Grey,
    BlackWhite
});
choice!(FormDataFormat { Json, Xfdf, Csv });
choice!(ShapeKind {
    Rectangle,
    Ellipse,
    Line,
    Arrow,
    Polyline
});

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "lowercase")]
#[ts(export)]
pub enum ImageFormat {
    Jpeg,
    Png,
    Webp,
    Avif,
    Tiff,
    Bmp,
    Gif,
    Ico,
}

impl ImageFormat {
    pub fn ext(self) -> &'static str {
        match self {
            Self::Jpeg => "jpg",
            Self::Png => "png",
            Self::Webp => "webp",
            Self::Avif => "avif",
            Self::Tiff => "tiff",
            Self::Bmp => "bmp",
            Self::Gif => "gif",
            Self::Ico => "ico",
        }
    }
    pub fn has_alpha(self) -> bool {
        !matches!(self, Self::Jpeg | Self::Bmp)
    }
    pub fn has_quality(self) -> bool {
        matches!(self, Self::Jpeg | Self::Webp | Self::Avif)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct Point {
    pub x: f32,
    pub y: f32,
}

/// Page rectangle in points measured from the top-left of the page as displayed.
/// For images the same shape holds pixels.
#[derive(Debug, Clone, Default, Copy, PartialEq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct Area {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
}

impl Area {
    pub fn right(&self) -> f32 {
        self.x + self.w
    }
    pub fn bottom(&self) -> f32 {
        self.y + self.h
    }
    pub fn intersects(&self, o: &Area) -> bool {
        self.x < o.right() && o.x < self.right() && self.y < o.bottom() && o.y < self.bottom()
    }
}

#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase", default, deny_unknown_fields)]
#[ts(export, optional_fields)]
pub struct Adjust {
    /// Stops, -3..3
    #[ts(as = "Option<_>")]
    pub exposure: f32,
    /// The rest are -100..100, or 0..100 where negative has no meaning.
    #[ts(as = "Option<_>")]
    pub brightness: f32,
    #[ts(as = "Option<_>")]
    pub contrast: f32,
    #[ts(as = "Option<_>")]
    pub saturation: f32,
    #[ts(as = "Option<_>")]
    pub vibrance: f32,
    #[ts(as = "Option<_>")]
    pub temperature: f32,
    #[ts(as = "Option<_>")]
    pub tint: f32,
    /// Input levels 0..255 and midtone gamma
    #[ts(as = "Option<_>")]
    pub black: f32,
    pub white: Option<f32>,
    pub gamma: Option<f32>,
    #[ts(as = "Option<_>")]
    pub grayscale: bool,
    #[ts(as = "Option<_>")]
    pub blur: f32,
    #[ts(as = "Option<_>")]
    pub sharpen: f32,
    #[ts(as = "Option<_>")]
    pub denoise: f32,
    /// Tone curves through points from 0 to 1, darkest first. Empty leaves the tones alone.
    #[ts(as = "Option<_>")]
    pub curve: Vec<Point>,
    #[ts(as = "Option<_>")]
    pub curve_red: Vec<Point>,
    #[ts(as = "Option<_>")]
    pub curve_green: Vec<Point>,
    #[ts(as = "Option<_>")]
    pub curve_blue: Vec<Point>,
}

/// One stroke of the brush that corrects what belongs to the subject.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
#[ts(export)]
pub struct MaskStroke {
    /// Brings back what was removed; otherwise removes more.
    pub keep: bool,
    /// Fraction of the shorter side.
    pub width: f32,
    /// Fractions of the picture.
    pub points: Vec<Point>,
}

/// How the edge of a separated subject is settled.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase", default, deny_unknown_fields)]
#[ts(export, optional_fields)]
pub struct MaskEdge {
    /// 0 for a hard edge, 100 for a soft one.
    #[ts(as = "Option<_>")]
    pub soft: f32,
    /// -100..100, where more than 0 keeps more around the subject.
    #[ts(as = "Option<_>")]
    pub grow: f32,
    /// Lets the edge follow fine detail of the picture, such as hair.
    #[ts(as = "Option<_>")]
    pub fine: bool,
    /// Takes the old background out of soft edges, so that hair brings no bright rim along.
    #[ts(as = "Option<_>")]
    pub clean: bool,
}
impl Default for MaskEdge {
    fn default() -> Self {
        Self {
            soft: 50.0,
            grow: 0.0,
            fine: false,
            clean: false,
        }
    }
}

/// An evenly lit wall of a strong colour behind the subject, which is told by its colour alone.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase", default, deny_unknown_fields)]
#[ts(export, optional_fields)]
pub struct Screen {
    /// Colour of the wall. Without one it is taken from the rim of the picture.
    pub colour: Option<String>,
    /// 0..100, how far a colour may be from that of the wall and still count as wall.
    #[ts(as = "Option<_>")]
    pub reach: f32,
    /// 0..100, how much light of the wall is taken off the subject.
    #[ts(as = "Option<_>")]
    pub spill: f32,
}
impl Default for Screen {
    fn default() -> Self {
        Self {
            colour: None,
            reach: 35.0,
            spill: 100.0,
        }
    }
}

/// Something drawn behind a separated subject.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[serde(tag = "kind", rename_all = "camelCase", deny_unknown_fields)]
#[ts(export)]
pub enum Backdrop {
    /// Two colours that run into each other. 0 degrees goes from left to right, 90 from top to bottom.
    Gradient { from: String, to: String, angle: f32 },
    /// The old background out of focus, 1..100.
    Blur { amount: f32 },
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct AssembleItem {
    pub input: usize,
    #[serde(default = "all")]
    pub pages: String,
    #[serde(default)]
    pub rotate: i32,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[serde(tag = "by", rename_all = "kebab-case", rename_all_fields = "camelCase")]
#[ts(export)]
pub enum SplitBy {
    Ranges {
        ranges: Vec<String>,
    },
    Every {
        pages: usize,
    },
    Bookmarks {
        depth: usize,
    },
    Size {
        max_bytes: u64,
    },
    BlankPages {
        drop_blank: bool,
        /// Share of a page that may carry marks and still count as empty.
        #[serde(default)]
        #[ts(optional)]
        ink: Option<f32>,
        /// Empty pages that do not separate anything, counted from zero.
        #[serde(default)]
        #[ts(as = "Option<_>", optional)]
        keep: Vec<usize>,
    },
    TextChange {
        area: Area,
    },
    Spreads {
        gutter: f32,
        right_to_left: bool,
    },
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct OutlineItem {
    pub title: String,
    /// Zero-based page, or none when the target is missing.
    pub page: Option<usize>,
    #[serde(default)]
    pub children: Vec<OutlineItem>,
    /// Distance from the top of the page as displayed, in points.
    #[serde(default)]
    #[ts(optional)]
    pub top: Option<f32>,
    /// A web address instead of a page.
    #[serde(default)]
    #[ts(optional)]
    pub url: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct FieldValue {
    pub name: String,
    pub value: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct RedactMark {
    pub page: usize,
    pub area: Area,
}

/// The same place on several pages.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct RepeatMark {
    pub area: Area,
    pub pages: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase", default)]
#[ts(export)]
pub struct Permissions {
    pub print: bool,
    pub copy: bool,
    pub edit: bool,
}
impl Default for Permissions {
    fn default() -> Self {
        Self {
            print: true,
            copy: true,
            edit: true,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[serde(
    tag = "op",
    rename_all = "kebab-case",
    rename_all_fields = "camelCase",
    deny_unknown_fields
)]
#[ts(export, optional_fields)]
pub enum Operation {
    Media {
        format: String,
        #[serde(default)]
        #[ts(type = "Record<string, unknown>")]
        settings: serde_json::Value,
    },
    // ---- images ----
    Orient {
        mode: OrientMode,
    },
    Crop {
        x: u32,
        y: u32,
        width: u32,
        height: u32,
    },
    /// The largest part with this shape, whatever the size of the picture.
    CropToRatio {
        width: f32,
        height: f32,
        #[serde(default)]
        #[ts(as = "Option<_>")]
        anchor: Anchor,
    },
    Resize {
        width: Option<u32>,
        height: Option<u32>,
        percent: Option<f32>,
        /// Longest or shortest edge in pixels; an alternative to width/height.
        longest: Option<u32>,
        shortest: Option<u32>,
        #[serde(default)]
        #[ts(as = "Option<_>")]
        mode: ResizeMode,
        #[serde(default)]
        #[ts(as = "Option<_>")]
        anchor: Anchor,
        /// Focal point as 0..1 fractions; overrides the anchor for cover.
        focus: Option<Point>,
        background: Option<String>,
        #[serde(default)]
        #[ts(as = "Option<_>")]
        filter: Filter,
        #[serde(default)]
        #[ts(as = "Option<_>")]
        never_upscale: bool,
        #[serde(default)]
        #[ts(as = "Option<_>")]
        auto_swap: bool,
    },
    Canvas {
        width: u32,
        height: u32,
        #[serde(default)]
        #[ts(as = "Option<_>")]
        anchor: Anchor,
        background: Option<String>,
    },
    Rotate {
        degrees: f32,
        background: Option<String>,
    },
    Flip {
        axis: Axis,
    },
    Adjust {
        settings: Adjust,
    },
    Obscure {
        areas: Vec<Area>,
        mode: ObscureMode,
        colour: Option<String>,
    },
    TextOverlay {
        text: String,
        x: f32,
        y: f32,
        size: f32,
        colour: String,
        #[serde(default = "one")]
        #[ts(as = "Option<_>")]
        opacity: f32,
        #[serde(default)]
        #[ts(as = "Option<_>")]
        angle: f32,
        #[serde(default)]
        #[ts(as = "Option<_>")]
        tile: bool,
        #[serde(default)]
        #[ts(as = "Option<_>")]
        bold: bool,
    },
    /// Points and line width are fractions, so a drawing keeps its place at any size.
    ShapeOverlay {
        kind: ShapeKind,
        points: Vec<Point>,
        colour: String,
        width: f32,
        fill: Option<String>,
        #[serde(default = "one")]
        #[ts(as = "Option<_>")]
        opacity: f32,
    },
    /// Straightens a photographed sheet. Corners are fractions, clockwise from the top left; none finds them.
    StraightenPage {
        corners: Option<Vec<Point>>,
    },
    /// Evens out the light on a photographed or scanned page.
    CleanPage {
        look: ScanLook,
    },
    /// Puts a scanned page in order. Whatever is not certain stays as it is.
    TidyPage {
        /// Turns a page that lies sideways or upside down, by its letters.
        #[serde(default)]
        #[ts(as = "Option<_>")]
        upright: bool,
        /// Levels lines of text that run slightly uphill or downhill.
        #[serde(default)]
        #[ts(as = "Option<_>")]
        level: bool,
        /// Paints dark strips along the edges in the colour of the paper.
        #[serde(default)]
        #[ts(as = "Option<_>")]
        edges: bool,
        /// Paints a row of punch holes in the colour of the paper.
        #[serde(default)]
        #[ts(as = "Option<_>")]
        holes: bool,
    },
    Density {
        ppi: f32,
    },
    /// Separates the main subject with a local model. `background` fills what is removed.
    RemoveBackground {
        background: Option<String>,
        #[serde(default)]
        #[ts(as = "Option<_>")]
        strokes: Vec<MaskStroke>,
        #[serde(default)]
        #[ts(as = "Option<_>")]
        edge: MaskEdge,
        /// Goes behind the subject instead of a colour.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[ts(optional)]
        backdrop: Option<Backdrop>,
        /// Tells the subject from a wall of one colour instead of using the model. Works on animations too.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[ts(optional)]
        wall: Option<Screen>,
    },
    /// Lays another picture over this one, or behind it. Position and width are fractions of this picture.
    PictureOverlay {
        /// Which of the files of this job to use; the first one is the picture itself.
        input: usize,
        #[serde(default = "half")]
        #[ts(as = "Option<_>")]
        x: f32,
        #[serde(default = "half")]
        #[ts(as = "Option<_>")]
        y: f32,
        #[serde(default = "half")]
        #[ts(as = "Option<_>")]
        width: f32,
        #[serde(default = "one")]
        #[ts(as = "Option<_>")]
        opacity: f32,
        #[serde(default)]
        #[ts(as = "Option<_>")]
        angle: f32,
        #[serde(default)]
        #[ts(as = "Option<_>")]
        tile: bool,
        /// Fills the whole area behind transparent parts instead.
        #[serde(default)]
        #[ts(as = "Option<_>")]
        behind: bool,
    },
    /// Works on another page of a file with several, counted from 0. Must come first.
    PickPage {
        page: u32,
    },
    /// Enlarges 2 or 4 times, or only cleans at 1, with a local model that invents fine detail.
    Restore {
        scale: u8,
        /// Keeps more of the grain that is there.
        #[serde(default)]
        #[ts(as = "Option<_>")]
        gentle: bool,
    },
    Metadata {
        policy: MetadataPolicy,
        #[serde(default)]
        #[ts(as = "Option<_>")]
        colour: ColourPolicy,
    },
    Encode {
        format: ImageFormat,
        /// Codec-specific 1..100. Ignored when `lossless` or `maxBytes` applies.
        quality: Option<u8>,
        #[serde(default)]
        #[ts(as = "Option<_>")]
        lossless: bool,
        max_bytes: Option<u64>,
        min_quality: Option<u8>,
        #[serde(default)]
        #[ts(as = "Option<_>")]
        allow_resize: bool,
        min_width: Option<u32>,
        background: Option<String>,
        #[serde(default = "yes")]
        #[ts(as = "Option<_>")]
        progressive: bool,
        #[serde(default)]
        #[ts(as = "Option<_>")]
        full_chroma: bool,
    },

    // ---- PDF structure ----
    Assemble {
        items: Vec<AssembleItem>,
        #[serde(default)]
        #[ts(as = "Option<_>")]
        outline_per_source: bool,
        #[serde(default)]
        #[ts(as = "Option<_>")]
        pad_to_even: bool,
        /// Page size in points for image inputs; none keeps the image's print size.
        image_page: Option<[f32; 2]>,
        #[serde(default)]
        #[ts(as = "Option<_>")]
        image_margin: f32,
        /// Finds and straightens the sheet in photographs of pages.
        #[serde(default)]
        #[ts(as = "Option<_>")]
        straighten: bool,
        #[serde(default)]
        #[ts(as = "Option<_>")]
        look: ScanLook,
    },
    Interleave {
        group: usize,
        #[serde(default)]
        #[ts(as = "Option<_>")]
        reverse_others: bool,
        #[serde(default)]
        #[ts(as = "Option<_>")]
        pad_missing: bool,
        /// The first file was scanned from the last page to the first.
        #[serde(default)]
        #[ts(as = "Option<_>")]
        reverse_first: bool,
    },
    BlankDocument {
        width: f32,
        height: f32,
        pages: usize,
        grid: Option<f32>,
    },
    DeletePages {
        pages: String,
    },
    KeepPages {
        pages: String,
    },
    /// Every page exactly once, in the new order.
    ReorderPages {
        order: Vec<usize>,
    },
    DuplicatePages {
        pages: String,
    },
    RotatePages {
        pages: String,
        degrees: i32,
    },
    InsertBlank {
        after: usize,
        count: usize,
        width: Option<f32>,
        height: Option<f32>,
    },
    InsertFrom {
        input: usize,
        pages: String,
        after: usize,
    },
    CropPages {
        pages: String,
        left: f32,
        top: f32,
        right: f32,
        bottom: f32,
    },
    AutoTrim {
        pages: String,
        margin: f32,
    },
    ResizePages {
        pages: String,
        width: f32,
        height: f32,
        fit: PageFit,
    },
    /// Sets one of the boxes of a page, measured from the edges of the page as displayed.
    SetPageBox {
        pages: String,
        kind: BoxKind,
        left: f32,
        top: f32,
        right: f32,
        bottom: f32,
    },
    /// Shows the whole sheet again and forgets crop, trim, bleed and art boxes.
    ResetPageBoxes {
        pages: String,
    },
    FlipPages {
        pages: String,
        axis: Axis,
    },
    /// Changes page and content in proportion, or only the content when the paper stays.
    ScalePages {
        pages: String,
        percent: f32,
        #[serde(default)]
        #[ts(as = "Option<_>")]
        keep_paper: bool,
    },
    /// Adds white space around pages. With `alternate`, left and right swap on even pages.
    AddMargins {
        pages: String,
        left: f32,
        top: f32,
        right: f32,
        bottom: f32,
        #[serde(default)]
        #[ts(as = "Option<_>")]
        alternate: bool,
        /// Makes the content smaller instead of the paper larger.
        #[serde(default)]
        #[ts(as = "Option<_>")]
        keep_paper: bool,
    },
    /// Lays pages out for a printer. Text and drawings stay as they are.
    PrintSheets {
        #[serde(default)]
        #[ts(as = "Option<_>")]
        setup: PrintSetup,
    },
    Split {
        rule: SplitBy,
    },
    NUp {
        columns: u32,
        rows: u32,
        width: f32,
        height: f32,
        gap: f32,
    },
    Booklet {
        width: f32,
        height: f32,
        #[serde(default)]
        #[ts(as = "Option<_>")]
        right_to_left: bool,
    },
    Poster {
        columns: u32,
        rows: u32,
        width: f32,
        height: f32,
        overlap: f32,
        cut_marks: bool,
    },
    /// `{page}`, `{total}`, `{bates}` are replaced in the text.
    Stamp {
        #[serde(default = "all")]
        #[ts(as = "Option<_>")]
        pages: String,
        text: String,
        position: Anchor,
        size: f32,
        margin: f32,
        colour: String,
        #[serde(default = "one")]
        #[ts(as = "Option<_>")]
        opacity: f32,
        #[serde(default)]
        #[ts(as = "Option<_>")]
        angle: f32,
        #[serde(default)]
        #[ts(as = "Option<_>")]
        tile: bool,
        #[serde(default)]
        #[ts(as = "Option<_>")]
        start: i64,
        #[serde(default)]
        #[ts(as = "Option<_>")]
        style: NumberStyle,
        #[serde(default)]
        #[ts(as = "Option<_>")]
        digits: usize,
        /// Carries the numbers on from one file of a batch to the next.
        #[serde(default)]
        #[ts(as = "Option<_>")]
        across: bool,
    },
    /// Puts a picture on pages. `width` is a share of the page width.
    StampImage {
        input: usize,
        #[serde(default = "all")]
        #[ts(as = "Option<_>")]
        pages: String,
        position: Anchor,
        width: f32,
        margin: f32,
        #[serde(default = "one")]
        #[ts(as = "Option<_>")]
        opacity: f32,
        #[serde(default)]
        #[ts(as = "Option<_>")]
        angle: f32,
        #[serde(default)]
        #[ts(as = "Option<_>")]
        tile: bool,
        /// Under the content of the page instead of on top.
        #[serde(default)]
        #[ts(as = "Option<_>")]
        behind: bool,
    },
    SetOutline {
        items: Vec<OutlineItem>,
    },
    /// Names a place on a page, or forgets the name when there is no page.
    SetDestination {
        name: String,
        page: Option<usize>,
        top: Option<f32>,
    },
    /// Which layers show when the document is opened.
    SetLayers {
        visible: Vec<usize>,
    },
    /// Adds pages that list the bookmarks, each linked to its place.
    AddContents {
        title: String,
        depth: usize,
        /// Pages before the list.
        after: usize,
    },
    /// Adds a reading structure made from the layout of an untagged document.
    AddTags {},
    /// Corrects one element of the reading structure.
    FixTag {
        tag: usize,
        /// What it is now, which guards against stale choices.
        was: String,
        role: Option<String>,
        alt: Option<String>,
    },
    SetPageLabels {
        from: usize,
        style: NumberStyle,
        prefix: String,
        start: u32,
    },
    AddLink {
        page: usize,
        area: Area,
        url: Option<String>,
        to_page: Option<usize>,
    },
    PdfInfo {
        title: Option<String>,
        author: Option<String>,
        subject: Option<String>,
        keywords: Option<String>,
        language: Option<String>,
    },
    /// With `maxBytes`, `dpi` and `quality` are the lowest accepted; without it they are used as given.
    CompressPdf {
        preset: Preset,
        max_bytes: Option<u64>,
        dpi: Option<f32>,
        quality: Option<u8>,
    },
    GrayscalePdf {},
    RepairPdf {
        /// Also writes down what was found and saved.
        #[serde(default)]
        #[ts(as = "Option<_>")]
        report: bool,
    },
    Protect {
        user: Secret,
        owner: Secret,
        #[serde(default)]
        #[ts(as = "Option<_>")]
        allow: Permissions,
    },
    Unlock {},
    /// Adds a certificate signature. `certificate` is the input holding a PKCS #12 file.
    SignPdf {
        certificate: usize,
        password: Secret,
        #[serde(default)]
        #[ts(as = "Option<_>")]
        reason: String,
        #[serde(default)]
        #[ts(as = "Option<_>")]
        location: String,
        /// Where the visible note goes; none keeps the signature invisible.
        page: Option<usize>,
        area: Option<Area>,
        /// An empty signature field to use. Its place comes before the one above.
        field: Option<String>,
        /// Certifies the document: 1 allows no change, 2 filling in and signing, 3 comments too.
        certify: Option<u8>,
    },
    /// PDF/A-2b for long-term storage.
    ArchivePdf {
        /// Embed metric-compatible faces for standard fonts missing from the file.
        #[serde(default)]
        #[ts(as = "Option<_>")]
        allow_substitute: bool,
    },

    // ---- PDF editing ----
    ReplaceText {
        page: usize,
        run: usize,
        old: String,
        text: String,
        /// Use an embedded substitute when the original font lacks a character.
        #[serde(default)]
        #[ts(as = "Option<_>")]
        allow_substitute: bool,
        /// Horizontally condense a longer replacement to the original width.
        #[serde(default)]
        #[ts(as = "Option<_>")]
        fit_width: bool,
    },
    /// Rewrites a whole paragraph and lays it out again. Lines that need no change are left untouched.
    EditText {
        page: usize,
        block: usize,
        /// Further paragraphs that hold the same text, which flows from one to the next.
        #[serde(default)]
        #[ts(as = "Option<_>")]
        linked: Vec<usize>,
        old: String,
        text: String,
        #[serde(default)]
        #[ts(as = "Option<_>")]
        styles: Vec<TextStyle>,
        align: Option<TextAlign>,
        /// Distance between baselines in points.
        leading: Option<f32>,
        /// A new left edge, top and width for the paragraph.
        area: Option<Area>,
        /// Use a similar font when neither the document nor the computer has the right one.
        #[serde(default)]
        #[ts(as = "Option<_>")]
        allow_substitute: bool,
        /// Move what follows in the same column when the paragraph grows.
        #[serde(default)]
        #[ts(as = "Option<_>")]
        push: bool,
        #[serde(default)]
        #[ts(as = "Option<_>")]
        fit: TextFit,
        /// Where the lines go that have no room at the end of the page. Without it they stay, whatever they cover.
        #[serde(default)]
        next: Option<NextPage>,
    },
    /// Moves, resizes, turns or restyles things on a page, together.
    ChangeObjects {
        page: usize,
        items: Vec<ObjectRef>,
        /// New box for everything together, before turning.
        to: Option<Area>,
        /// Degrees clockwise around the middle.
        #[serde(default)]
        #[ts(as = "Option<_>")]
        angle: f32,
        #[serde(default)]
        #[ts(as = "Option<_>")]
        flip_h: bool,
        #[serde(default)]
        #[ts(as = "Option<_>")]
        flip_v: bool,
        opacity: Option<f32>,
        fill: Option<String>,
        stroke: Option<String>,
        width: Option<f32>,
        order: Option<Order>,
        crop: Option<Crop>,
        /// Keep the originals and change a copy.
        #[serde(default)]
        #[ts(as = "Option<_>")]
        copy: bool,
    },
    /// Gives each thing on a page a box of its own, as aligning and distributing do.
    PlaceObjects {
        page: usize,
        items: Vec<ObjectRef>,
        /// One box per thing, in the same order.
        to: Vec<Area>,
    },
    DeleteObjects {
        page: usize,
        items: Vec<ObjectRef>,
    },
    FindReplace {
        find: String,
        replace: String,
        #[serde(default = "all")]
        #[ts(as = "Option<_>")]
        pages: String,
        #[serde(default)]
        #[ts(as = "Option<_>")]
        match_case: bool,
        #[serde(default)]
        #[ts(as = "Option<_>")]
        whole_word: bool,
        #[serde(default)]
        #[ts(as = "Option<_>")]
        allow_substitute: bool,
        /// Move what follows in the same column when a paragraph grows.
        #[serde(default)]
        #[ts(as = "Option<_>")]
        push: bool,
        #[serde(default)]
        #[ts(as = "Option<_>")]
        fit: TextFit,
        /// Matches to leave alone, counted from 0 in reading order.
        #[serde(default)]
        #[ts(as = "Option<_>")]
        skip: Vec<usize>,
        /// Matches seen when `skip` was chosen. The change is refused when there are now more or fewer.
        expect: Option<usize>,
    },
    /// Turns recognised lines of a scan into text that can be edited. The letters leave the picture itself.
    RebuildText {
        page: usize,
        clear: Vec<Area>,
        paragraphs: Vec<Vec<RebuiltLine>>,
        /// Chosen by its likeness to the scan when not given.
        #[serde(default)]
        font: Option<RebuildFont>,
        /// Taken from the thickness of the strokes when not given.
        #[serde(default)]
        bold: Option<bool>,
    },
    AddText {
        page: usize,
        area: Area,
        text: String,
        size: f32,
        colour: String,
        #[serde(default)]
        #[ts(as = "Option<_>")]
        bold: bool,
    },
    AddImage {
        page: usize,
        area: Area,
        input: usize,
        #[serde(default = "one")]
        #[ts(as = "Option<_>")]
        opacity: f32,
    },
    AddShape {
        page: usize,
        kind: ShapeKind,
        points: Vec<Point>,
        stroke: String,
        width: f32,
        /// Indexes where the pen was lifted, for drawings such as signatures.
        #[serde(default)]
        #[ts(as = "Option<_>")]
        breaks: Vec<usize>,
        fill: Option<String>,
        #[serde(default = "one")]
        #[ts(as = "Option<_>")]
        opacity: f32,
    },
    ReplaceImage {
        page: usize,
        object: usize,
        input: usize,
        every_occurrence: bool,
    },
    DeleteImage {
        page: usize,
        object: usize,
    },
    Annotate {
        page: usize,
        kind: AnnotKind,
        areas: Vec<Area>,
        #[serde(default)]
        points: Vec<Point>,
        /// Indexes where the pen was lifted.
        #[serde(default)]
        #[ts(as = "Option<_>")]
        breaks: Vec<usize>,
        colour: String,
        contents: String,
        #[serde(default)]
        #[ts(as = "Option<_>")]
        author: String,
    },
    EditAnnotation {
        page: usize,
        index: usize,
        contents: String,
    },
    DeleteAnnotation {
        page: usize,
        index: Option<usize>,
    },
    ReplyAnnotation {
        page: usize,
        index: usize,
        contents: String,
        #[serde(default)]
        #[ts(as = "Option<_>")]
        author: String,
    },
    SetAnnotationStatus {
        page: usize,
        index: usize,
        status: ReviewStatus,
        #[serde(default)]
        #[ts(as = "Option<_>")]
        author: String,
    },
    /// Adds the comments of an XFDF file. Comments that are already there are left alone.
    ImportComments {
        input: usize,
    },
    Flatten {
        annotations: bool,
        forms: bool,
    },
    FillForm {
        values: Vec<FieldValue>,
    },
    AddField {
        page: usize,
        area: Area,
        kind: FieldKind,
        name: String,
        #[serde(default)]
        options: Vec<String>,
        #[serde(default)]
        required: bool,
        #[serde(default)]
        tooltip: String,
    },
    /// Adds several fields as one change.
    AddFields {
        fields: Vec<NewField>,
    },
    /// Changes how a field is described and what it accepts. What is left out stays as it is.
    ChangeField {
        name: String,
        rename: Option<String>,
        tooltip: Option<String>,
        required: Option<bool>,
        read_only: Option<bool>,
        rule: Option<FieldRule>,
    },
    DeleteField {
        name: String,
    },
    /// The order in which the Tab key goes through the fields of each page. Fields left out follow.
    OrderFields {
        names: Vec<String>,
    },
    /// Rebuilds the document from cleaned pixels only.
    Redact {
        #[serde(default)]
        marks: Vec<RedactMark>,
        dpi: f32,
        colour: String,
        /// Text that must not survive anywhere in the result.
        #[serde(default)]
        #[ts(as = "Option<_>")]
        must_not_contain: Vec<String>,
        /// Areas removed at the same place of several pages.
        #[serde(default)]
        #[ts(as = "Option<_>")]
        repeat: Vec<RepeatMark>,
        /// Pages removed completely. They stay as blank sheets in the fill colour.
        #[serde(default)]
        #[ts(as = "Option<_>")]
        whole_pages: String,
        /// Recognises the text of the cleaned pictures in these languages, so the copy can be searched.
        #[serde(default)]
        #[ts(as = "Option<_>")]
        searchable: Vec<String>,
    },
    /// Removes what the pages don't show. Without a list: everything but answers, links and hidden page content.
    Sanitise {
        parts: Option<Vec<CleanPart>>,
    },

    // ---- conversion ----
    Ocr {
        /// In order of importance.
        languages: Vec<String>,
        mode: OcrMode,
        #[serde(default)]
        #[ts(as = "Option<_>")]
        profile: OcrProfile,
        /// Finds out which way up each page is, and its writing system.
        #[serde(default)]
        #[ts(as = "Option<_>")]
        detect: bool,
        /// Pages that differ from the rest.
        #[serde(default)]
        #[ts(as = "Option<_>")]
        pages: Vec<OcrChoice>,
        /// Pages whose words somebody has read and corrected. They are written as they are.
        #[serde(default)]
        #[ts(as = "Option<_>")]
        reviewed: Vec<OcrPage>,
    },
    /// Recognised words of pictures or pages, as plain text or with positions.
    OcrData {
        languages: Vec<String>,
        format: OcrFormat,
        #[serde(default)]
        #[ts(as = "Option<_>")]
        profile: OcrProfile,
        #[serde(default)]
        #[ts(as = "Option<_>")]
        detect: bool,
    },
    /// Saves what is filled in.
    FormData {
        format: FormDataFormat,
    },
    /// Fills one copy per record of an XLSX, CSV, JSON or XFDF file. `name_by` names each copy after one of its
    /// values, or after several with `{column}` in a longer name.
    FillFromData {
        input: usize,
        name_by: Option<String>,
        #[serde(default)]
        #[ts(as = "Option<_>")]
        flatten: bool,
        /// Which column fills which field. Columns not listed fill the field with the same name.
        #[serde(default)]
        #[ts(as = "Option<_>")]
        map: Vec<ColumnUse>,
        /// Sheet of a workbook; the first one with data when left out.
        sheet: Option<String>,
    },
    /// Comments with their replies and decisions, as a list or for another program.
    ExportComments {
        format: CommentFormat,
    },
    /// Lists or shows how a later version of a document differs.
    CompareReport {
        input: usize,
        format: ReportFormat,
        #[serde(default)]
        #[ts(as = "Option<_>")]
        options: CompareOptions,
    },
    /// Observations about reading aloud and moving around, as a list.
    AccessReport {},
    /// The sentences most typical of the whole text, quoted with their page numbers.
    KeySentences {
        count: usize,
        /// This many for every part of the document, under the headings of the parts.
        #[serde(default)]
        #[ts(as = "Option<_>")]
        by_part: bool,
    },
    /// Passages that share the most with a question, quoted with their page numbers.
    FindPassages {
        question: String,
        #[serde(default = "five")]
        #[ts(as = "Option<_>")]
        count: usize,
    },
    /// Translates the text of a document with local models. Languages are codes such as `en` and `zh_hant`.
    Translate {
        from: String,
        to: String,
        format: TranslationFormat,
    },
    RenderPages {
        #[serde(default = "all")]
        #[ts(as = "Option<_>")]
        pages: String,
        dpi: f32,
        format: ImageFormat,
        quality: Option<u8>,
    },
    ExtractImages {},
    PdfToText {},
    PdfToMarkdown {
        /// Stores pictures inside the text.
        #[serde(default)]
        #[ts(as = "Option<_>")]
        pictures: bool,
    },
    PdfToHtml {
        #[serde(default)]
        #[ts(as = "Option<_>")]
        look: PageLook,
    },
    PdfToDocx {
        #[serde(default)]
        #[ts(as = "Option<_>")]
        look: PageLook,
    },
    PdfToXlsx {
        #[serde(default)]
        #[ts(as = "Option<_>")]
        tables: TableOptions,
    },
    PdfToCsv {
        #[serde(default)]
        #[ts(as = "Option<_>")]
        tables: TableOptions,
    },
    PdfToPptx {
        /// Puts what cannot be edited behind the slide as a picture of its own.
        #[serde(default = "yes")]
        #[ts(as = "Option<_>")]
        background: bool,
    },
    OfficeToPdf {
        #[serde(default)]
        #[ts(as = "Option<_>")]
        office: OfficeOptions,
    },
    MarkupToPdf {
        width: f32,
        height: f32,
        margin: f32,
        /// Chosen files that a saved web page may use. Nothing else is loaded.
        #[serde(default)]
        #[ts(as = "Option<_>")]
        files: Vec<usize>,
        /// For Markdown files alone.
        #[serde(default)]
        #[ts(as = "Option<_>")]
        markdown: crate::MarkdownOptions,
    },
    /// Markdown as another document, with the same settings as for a PDF.
    PublishMarkdown {
        format: crate::MdFormat,
        width: f32,
        height: f32,
        margin: f32,
        #[serde(default)]
        #[ts(as = "Option<_>")]
        files: Vec<usize>,
        #[serde(default)]
        #[ts(as = "Option<_>")]
        markdown: crate::MarkdownOptions,
    },
}

/// What the page asks about a video or sound file before anything is made.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[serde(tag = "look", rename_all = "camelCase", deny_unknown_fields)]
#[ts(export)]
pub enum MediaAsk {
    /// What a request would copy, convert or leave out.
    Plan {
        format: String,
        #[ts(type = "Record<string, unknown>")]
        settings: serde_json::Value,
    },
    /// Small pictures along a stretch. An end of 0 stands for the end of the file.
    Film { count: u32, start: f64, end: f64 },
    /// How loud the sound is along the file.
    Wave { points: u32 },
}

/// How some pages are recognised, when they differ from the rest.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize, TS)]
#[ts(export, optional_fields)]
pub struct OcrChoice {
    pub pages: String,
    /// Empty for the languages of the document.
    #[serde(default)]
    pub languages: Vec<String>,
    /// Clockwise degrees that bring the page upright, when that was not detected correctly.
    #[serde(default)]
    pub turn: Option<u16>,
}

/// What a step consumes or produces, used to validate recipes before running.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub enum Kind {
    Image,
    Pdf,
    Document,
    Media,
    File,
}

impl Operation {
    /// Results that must always be a new file, so an earlier version is never lost or silently exposed.
    pub fn sensitive(&self) -> bool {
        matches!(
            self,
            Self::Media { .. }
                | Self::CompressPdf {
                    preset: Preset::Reconstruct,
                    ..
                }
                | Self::Redact { .. }
                | Self::Sanitise { .. }
                | Self::Protect { .. }
                | Self::Unlock {}
                | Self::SignPdf { .. }
                | Self::RepairPdf { .. }
        )
    }

    /// Whether pages may stand elsewhere, or have another size, afterwards.
    pub fn moves_pages(&self) -> bool {
        matches!(
            self,
            Self::Assemble { .. }
                | Self::Interleave { .. }
                | Self::DeletePages { .. }
                | Self::KeepPages { .. }
                | Self::ReorderPages { .. }
                | Self::DuplicatePages { .. }
                | Self::RotatePages { .. }
                | Self::InsertBlank { .. }
                | Self::InsertFrom { .. }
                | Self::CropPages { .. }
                | Self::AutoTrim { .. }
                | Self::ResizePages { .. }
                | Self::NUp { .. }
                | Self::Booklet { .. }
                | Self::Poster { .. }
                | Self::SetPageBox { .. }
                | Self::ResetPageBoxes { .. }
                | Self::FlipPages { .. }
                | Self::ScalePages { .. }
                | Self::AddMargins { .. }
                | Self::AddContents { .. }
                | Self::PrintSheets { .. }
        )
    }

    pub fn name(&self) -> String {
        serde_json::to_value(self)
            .ok()
            .and_then(|v| v["op"].as_str().map(str::to_owned))
            .unwrap_or_default()
    }
    /// (accepted input, produced output)
    pub fn kinds(&self) -> (Kind, Kind) {
        use Operation::*;
        match self {
            Orient { .. }
            | Crop { .. }
            | CropToRatio { .. }
            | Resize { .. }
            | Canvas { .. }
            | Rotate { .. }
            | Flip { .. }
            | Adjust { .. }
            | Obscure { .. }
            | TextOverlay { .. }
            | ShapeOverlay { .. }
            | StraightenPage { .. }
            | CleanPage { .. }
            | TidyPage { .. }
            | Density { .. }
            | RemoveBackground { .. }
            | PictureOverlay { .. }
            | PickPage { .. }
            | Restore { .. }
            | Metadata { .. }
            | Encode { .. } => (Kind::Image, Kind::Image),
            RenderPages { .. }
            | ExtractImages {}
            | PdfToText {}
            | PdfToMarkdown { .. }
            | PdfToHtml { .. }
            | PdfToDocx { .. }
            | PdfToXlsx { .. }
            | PdfToCsv { .. }
            | PdfToPptx { .. }
            | FormData { .. }
            | ExportComments { .. }
            | CompareReport { .. }
            | AccessReport {}
            | FindPassages { .. }
            | KeySentences { .. } => (Kind::Pdf, Kind::File),
            Media { .. } => (Kind::Media, Kind::File),
            OcrData { .. } | Translate { .. } => (Kind::File, Kind::File),
            OfficeToPdf { .. } | MarkupToPdf { .. } => (Kind::Document, Kind::Pdf),
            PublishMarkdown { .. } => (Kind::Document, Kind::File),
            _ => (Kind::Pdf, Kind::Pdf),
        }
    }
    /// Steps nothing may follow, because later changes would undo their guarantee.
    pub fn is_terminal(&self) -> bool {
        use Operation::*;
        matches!(
            self,
            Encode { .. } | Protect { .. } | Split { .. } | SignPdf { .. } | ArchivePdf { .. } | FillFromData { .. }
        ) || self.kinds().1 == Kind::File
    }
    pub fn holds_secret(&self) -> bool {
        matches!(self, Self::Protect { .. } | Self::SignPdf { .. })
    }
    /// Whether the step may load a document the author restricted against editing.
    pub fn needs_edit_permission(&self) -> bool {
        !matches!(self.kinds(), (Kind::Image, _))
            && !matches!(
                self,
                Self::RenderPages { .. } | Self::OcrData { .. } | Self::Translate { .. } | Self::FindPassages { .. }
            )
    }
}
