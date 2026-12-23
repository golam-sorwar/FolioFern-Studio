//! Facts about an open PDF that are read only when a person asks for them, and settings for comparing and printing.
use crate::Area;
use serde::{Deserialize, Serialize};
use ts_rs::TS;

macro_rules! choice {
    ($name:ident { $first:ident $(, $rest:ident)* $(,)? }) => {
        #[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize, TS)]
        #[serde(rename_all = "kebab-case")]
        #[ts(export)]
        pub enum $name { #[default] $first $(, $rest)* }
    };
}

// What a reviewer decided about a comment.
choice!(ReviewStatus {
    None,
    Accepted,
    Rejected,
    Cancelled,
    Completed
});
choice!(CommentFormat {
    Csv,
    Markdown,
    Pdf,
    Xfdf
});
choice!(ReportFormat { Pdf, Csv });
choice!(BoxKind {
    Crop,
    Trim,
    Bleed,
    Art,
    Media
});
choice!(PrintLayout {
    Sheets,
    Booklet,
    Poster
});
// Shrink leaves pages that fit at their own size. Fill leaves no white edge and cuts off what is too much.
choice!(PrintScale {
    Fit,
    Fill,
    Shrink,
    Actual,
    Custom
});
choice!(PrintSide { Both, Front, Back });
choice!(ChangeKind { Text, Number, Date });
// Which facts to read.
choice!(DetailKind {
    Comments,
    Fonts,
    Destinations,
    Layers,
    Boxes,
    Tags,
    Blank
});

/// What counts as a difference between two documents.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase", default, deny_unknown_fields)]
#[ts(export, optional_fields)]
pub struct CompareOptions {
    /// Difference in lightness or colour that is overlooked, from 0 to 255.
    #[ts(as = "Option<_>")]
    pub tolerance: u8,
    /// Movement in points that is overlooked.
    #[ts(as = "Option<_>")]
    pub shift: f32,
    /// Strip along every edge that is not compared, in points.
    #[ts(as = "Option<_>")]
    pub margin: f32,
    /// Areas that are not compared on any page, such as a printed date.
    #[ts(as = "Option<_>")]
    pub ignore: Vec<Area>,
}
impl Default for CompareOptions {
    fn default() -> Self {
        Self {
            tolerance: 24,
            shift: 0.75,
            margin: 0.0,
            ignore: vec![],
        }
    }
}

/// Words that were replaced, added or removed in one place.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct TextChange {
    pub kind: ChangeKind,
    pub before: String,
    pub after: String,
    /// Where the words stand on each page.
    pub left: Vec<Area>,
    pub right: Vec<Area>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct FontFact {
    pub name: String,
    /// The font technology, such as TrueType.
    pub kind: String,
    pub embedded: bool,
    /// Only some of the characters came with the document.
    pub subset: bool,
    /// Counted from zero.
    pub pages: Vec<usize>,
}
/// A named place that links and other documents can point to.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct NamedPlace {
    pub name: String,
    pub page: Option<usize>,
    /// Distance from the top of the page as displayed, in points.
    pub top: Option<f32>,
}
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct Layer {
    pub index: usize,
    pub name: String,
    pub visible: bool,
    pub locked: bool,
}
/// The boxes of one page in its own coordinates: left, bottom, right, top.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct PageBoxes {
    pub media: [f32; 4],
    pub crop: Option<[f32; 4]>,
    pub trim: Option<[f32; 4]>,
    pub bleed: Option<[f32; 4]>,
    pub art: Option<[f32; 4]>,
}
/// One element of the reading structure, in reading order.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct TagFact {
    pub index: usize,
    /// The standard role, such as H1, P or Figure.
    pub role: String,
    pub depth: usize,
    pub page: Option<usize>,
    pub text: String,
    pub alt: Option<String>,
}
/// A page with little or nothing on it.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct EmptyPage {
    pub page: usize,
    /// Share of the page that carries marks, from 0 to 1.
    pub ink: f32,
}

/// Only the list that was asked for is filled.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase", default)]
#[ts(export)]
pub struct PdfDetails {
    pub comments: Vec<crate::AnnotationInfo>,
    pub fonts: Vec<FontFact>,
    pub destinations: Vec<NamedPlace>,
    pub layers: Vec<Layer>,
    pub boxes: Vec<PageBoxes>,
    pub tags: Vec<TagFact>,
    pub blank: Vec<EmptyPage>,
}

/// One file that splitting would make. Pages count from zero.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct SplitPart {
    pub label: String,
    pub pages: Vec<usize>,
}

/// How pages are laid out on paper.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase", default, deny_unknown_fields)]
#[ts(export, optional_fields)]
pub struct PrintSetup {
    #[ts(as = "Option<_>")]
    pub pages: String,
    #[ts(as = "Option<_>")]
    pub layout: PrintLayout,
    /// Paper in points. None takes the size of each page.
    pub paper: Option<[f32; 2]>,
    #[ts(as = "Option<_>")]
    pub margin: f32,
    #[ts(as = "Option<_>")]
    pub scale: PrintScale,
    /// For a custom scale.
    #[ts(as = "Option<_>")]
    pub percent: f32,
    /// Pages on each sheet, or sheets for each page of a poster.
    #[ts(as = "Option<_>")]
    pub columns: u32,
    #[ts(as = "Option<_>")]
    pub rows: u32,
    #[ts(as = "Option<_>")]
    pub gap: f32,
    #[ts(as = "Option<_>")]
    pub right_to_left: bool,
    /// Turns the paper to suit each page.
    #[ts(as = "Option<_>")]
    pub turn: bool,
    #[ts(as = "Option<_>")]
    pub comments: bool,
    /// Paint filled form values into the printed pages. Off hides fields from the printout.
    #[ts(as = "Option<_>")]
    pub forms: bool,
    #[ts(as = "Option<_>")]
    pub grey: bool,
    /// One side only, for turning the stack by hand.
    #[ts(as = "Option<_>")]
    pub side: PrintSide,
    #[ts(as = "Option<_>")]
    pub reverse: bool,
    #[ts(as = "Option<_>")]
    pub cut_marks: bool,
}
impl Default for PrintSetup {
    fn default() -> Self {
        Self {
            pages: "all".into(),
            layout: PrintLayout::Sheets,
            paper: None,
            margin: 0.0,
            scale: PrintScale::Shrink,
            percent: 100.0,
            columns: 1,
            rows: 1,
            gap: 0.0,
            right_to_left: false,
            turn: true,
            comments: true,
            forms: true,
            grey: false,
            side: PrintSide::Both,
            reverse: false,
            cut_marks: false,
        }
    }
}
