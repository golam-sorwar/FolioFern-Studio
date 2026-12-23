//! Choices and findings of conversions, and of scanning from a device.
use crate::{Area, FfError};
use serde::{Deserialize, Serialize};
use ts_rs::TS;

/// How closely a Word document or web page follows the printed page.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize, TS)]
#[serde(rename_all = "kebab-case")]
#[ts(export)]
pub enum PageLook {
    /// Paragraphs, lists and tables that are easy to go on writing in.
    #[default]
    Flow,
    /// Every line where it was printed, over a picture of everything that is not text.
    Exact,
}

/// What separates the decimals of printed numbers.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize, TS)]
#[serde(rename_all = "kebab-case")]
#[ts(export)]
pub enum DecimalMark {
    /// Decided by numbers in the document that can be read in one way only.
    #[default]
    Auto,
    Point,
    Comma,
}

/// Order of day, month and year in dates written with digits.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize, TS)]
#[serde(rename_all = "kebab-case")]
#[ts(export)]
pub enum DateOrder {
    #[default]
    Auto,
    DayFirst,
    MonthFirst,
    YearFirst,
}

/// A table marked by hand.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
#[ts(export, optional_fields)]
pub struct TableArea {
    /// Counted from 0.
    pub page: usize,
    pub area: Area,
    /// Where one column ends and the next begins, from the left edge of the page, without the outer
    /// edges. Empty to find them.
    #[serde(default)]
    #[ts(as = "Option<_>")]
    pub columns: Vec<f32>,
    /// The same for rows, from the top. Empty for one row per line of text, or per ruled row.
    #[serde(default)]
    #[ts(as = "Option<_>")]
    pub rows: Vec<f32>,
    /// Whether it goes on with the table in the area before it. Nothing to find out from its columns.
    #[serde(default)]
    pub follows: Option<bool>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase", default, deny_unknown_fields)]
#[ts(export, optional_fields = nullable)]
pub struct TableOptions {
    /// Empty for every table that is found.
    #[ts(as = "Option<_>")]
    pub areas: Vec<TableArea>,
    /// Joins a table with its continuation on the next page, without repeating the heading.
    #[ts(as = "Option<_>")]
    pub join: bool,
    /// Writes numbers and dates as values. Codes always stay text.
    #[ts(as = "Option<_>")]
    pub values: bool,
    #[ts(as = "Option<_>")]
    pub decimal: DecimalMark,
    #[ts(as = "Option<_>")]
    pub dates: DateOrder,
    /// Adds a sheet that lists what should be compared with the page.
    #[ts(as = "Option<_>")]
    pub review: bool,
}
impl Default for TableOptions {
    fn default() -> Self {
        Self {
            areas: vec![],
            join: true,
            values: true,
            decimal: Default::default(),
            dates: Default::default(),
            review: true,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize, TS)]
#[serde(rename_all = "kebab-case")]
#[ts(export)]
pub enum CellKind {
    #[default]
    Text,
    Number,
    Percent,
    Currency,
    Date,
}

/// One cell as it will be written. Cells hidden by a merged one are left out.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct TableCell {
    pub row: usize,
    pub column: usize,
    /// Rows and columns it covers.
    pub down: usize,
    pub across: usize,
    /// As printed.
    pub text: String,
    pub kind: CellKind,
    /// The number written for a value, for example 1250.5 or the day number of a date.
    pub value: Option<String>,
    /// Number format of a value.
    pub format: String,
    /// Why this cell should be compared with the page. Empty when nothing is uncertain.
    pub doubt: String,
}

#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct FoundTable {
    pub name: String,
    /// Where it stands, with its column and row edges. More than one when joined over pages.
    pub parts: Vec<TableArea>,
    pub rows: usize,
    pub columns: usize,
    pub cells: Vec<TableCell>,
    /// Printed totals that differ from the numbers above them, and other remarks.
    pub notes: Vec<String>,
}

/// Choices for Office files. What a kind of file does not have is ignored.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase", default, deny_unknown_fields)]
#[ts(export, optional_fields = nullable)]
pub struct OfficeOptions {
    /// Names or numbers of the sheets to print, separated by commas. Empty for all visible ones.
    #[ts(as = "Option<_>")]
    pub sheets: String,
    /// Cells to print, for example A1:F40. Empty for what the file says.
    #[ts(as = "Option<_>")]
    pub range: String,
    /// Makes every column fit on the width of one page.
    #[ts(as = "Option<_>")]
    pub fit_width: bool,
    /// Rows at the top that are repeated on every page.
    #[ts(as = "Option<_>")]
    pub heading_rows: u32,
    /// None for what the file says.
    pub landscape: Option<bool>,
    /// Adds a page with the speaker's notes after the slides.
    #[ts(as = "Option<_>")]
    pub notes: bool,
    /// Prints hidden slides too.
    #[ts(as = "Option<_>")]
    pub hidden_slides: bool,
}

/// What is inside an Office file, read without converting it.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase", default)]
#[ts(export)]
pub struct OfficeParts {
    /// Names of the sheets, and whether each is hidden.
    pub sheets: Vec<(String, bool)>,
    pub slides: usize,
    pub hidden_slides: usize,
    /// Slides with speaker's notes.
    pub notes: usize,
    /// Fonts the file asks for that this computer does not have.
    pub missing_fonts: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct Scanner {
    pub id: String,
    pub name: String,
}

/// Whether this computer can scan, and with what.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct Scanners {
    /// Scanning is built for this system.
    pub possible: bool,
    /// The scanning software of the system is installed.
    pub installed: bool,
    pub devices: Vec<Scanner>,
}

/// What one scanner offers. Empty lists mean that it has no such setting.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct ScannerAbilities {
    pub sources: Vec<String>,
    pub modes: Vec<String>,
    /// In dots per inch, rising.
    pub resolutions: Vec<u32>,
    /// Largest sheet, in points. Zero when the device does not say.
    pub width: f32,
    pub height: f32,
}

#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize, TS)]
#[ts(export, optional_fields)]
pub struct ScanOrder {
    pub device: String,
    pub source: Option<String>,
    pub mode: Option<String>,
    pub resolution: Option<u32>,
    /// Paper in points.
    pub paper: Option<[f32; 2]>,
    /// Takes every sheet in the feeder instead of one.
    pub feeder: bool,
}

/// One page a scanner delivered.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ScannedFile {
    pub file: std::path::PathBuf,
    /// Hardly any ink was found.
    pub blank: bool,
}

/// Requests to the worker that talks to scanners.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum ScanAsk {
    List,
    Abilities(String),
    Scan(ScanOrder),
}
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum ScanAnswer {
    List(Scanners),
    Abilities(ScannerAbilities),
    /// A page is complete; more may follow.
    Page(ScannedFile),
    /// The end, with the reason when it came too early.
    Done(Option<FfError>),
}
