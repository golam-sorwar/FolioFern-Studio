//! Messages between the broker and its workers. Everything travels over standard input and
//! output, so file names and passwords never appear on a command line.
use crate::{
    AddedModel, Components, FfError, Inspection, InstalledModel, LanguageGuess, Languages, OcrPage, OcrProfile,
    Operation, OutputFacts, PageContent, PageDifference, Replacement, SearchHit, Secret, TextDraft, Tier, Warning,
};
use serde::{Deserialize, Serialize};
use std::{
    io::{Read, Write},
    path::PathBuf,
};

#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
pub struct Input {
    pub path: PathBuf,
    pub name: String,
    #[serde(default)]
    pub password: Secret,
}
impl Input {
    /// The password, when one was given.
    pub fn key(&self) -> Option<&str> {
        (!self.password.0.is_empty()).then_some(self.password.0.as_str())
    }
}

/// One unit of heavy work, run by a process of its own.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Work {
    pub inputs: Vec<Input>,
    pub steps: Vec<Operation>,
    pub out: PathBuf,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Produced {
    pub file: PathBuf,
    pub part: String,
    pub ext: String,
    pub page: Option<usize>,
    pub facts: OutputFacts,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Report {
    Progress {
        phase: String,
        done: u32,
        total: Option<u32>,
    },
    Done(Vec<Produced>),
    Failed(FfError),
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Edit {
    pub op: Operation,
    pub extras: Vec<Input>,
}

/// Requests to the long-lived viewing worker.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "ask", rename_all = "camelCase")]
pub enum Ask {
    Capabilities,
    /// Facts about a file, without keeping it open.
    Inspect {
        input: Input,
    },
    Thumb {
        input: Input,
        max: u32,
    },
    /// Opens a document and replays the first `at` edits.
    Open {
        id: String,
        input: Input,
        edits: Vec<Edit>,
        at: usize,
    },
    Close {
        id: String,
    },
    Edit {
        id: String,
        edit: Edit,
    },
    Goto {
        id: String,
        at: usize,
    },
    Page {
        id: String,
        page: usize,
    },
    Tile {
        id: String,
        page: usize,
        scale: f32,
        x: u32,
        y: u32,
        w: u32,
        h: u32,
        /// Shows the page with the paragraph being typed.
        #[serde(default)]
        draft: bool,
        /// Shows the page as it was when the document was opened.
        #[serde(default)]
        before: bool,
    },
    /// Writes a page as a picture that recognition can read.
    Picture {
        id: String,
        page: usize,
        to: PathBuf,
    },
    /// Describes several paragraphs as one text.
    Linked {
        id: String,
        page: usize,
        blocks: Vec<usize>,
    },
    /// Lays out a paragraph that is still being typed, on a copy of its page. None forgets the copy.
    Draft {
        id: String,
        op: Option<Operation>,
    },
    Search {
        id: String,
        text: String,
        case: bool,
        whole: bool,
    },
    /// Tries a find and replace on a copy and tells what would happen to each match.
    Replacements {
        id: String,
        op: Operation,
    },
    /// Renders image steps on a reduced copy.
    Preview {
        id: String,
        steps: Vec<Operation>,
        max: u32,
        /// Further files the steps refer to.
        #[serde(default)]
        extras: Vec<Input>,
    },
    /// When a photo was taken; no name when unknown.
    Taken {
        input: Input,
    },
    /// Corners of a photographed sheet, if one is recognised.
    FindPage {
        id: String,
    },
    /// Outlines of the separate things on a scan, such as photos on the glass.
    FindThings {
        input: Input,
    },
    /// Names of the fonts that text can be set in.
    Fonts,
    /// Names in a font file, if it can be used.
    FontFile {
        input: Input,
    },
    Compare {
        left: Input,
        right: Input,
        #[serde(default)]
        options: crate::CompareOptions,
    },
    /// Measures what a saved picture lost.
    ComparePictures {
        left: Input,
        right: Input,
    },
    /// The first frame of a picture for the clipboard, upright and in ordinary colours.
    Copied {
        input: Input,
    },
    /// Facts that are only read when somebody asks.
    Details {
        id: String,
        what: crate::DetailKind,
    },
    /// The files splitting would make.
    SplitPlan {
        input: Input,
        rule: crate::SplitBy,
    },
    /// Where the bytes of a PDF are, and what these settings would change.
    Weigh {
        input: Input,
        with: crate::SizeAsk,
    },
    Check {
        input: Input,
        /// Folder with the certificates the person chose to trust.
        #[serde(default)]
        trusted: Option<PathBuf>,
    },
    /// Finds what a file holds besides what its pages show.
    Hidden {
        input: Input,
    },
    /// Finds text that may need to be redacted.
    Sensitive {
        input: Input,
        kinds: Vec<crate::SensitiveKind>,
        terms: Vec<String>,
    },
    /// Places on a page that look made for filling in.
    SuggestFields {
        id: String,
        page: usize,
    },
    /// Compares a data file with a form and tells what filling it would do.
    PreviewData {
        form: Input,
        data: Input,
        map: Vec<crate::ColumnUse>,
        name_by: Option<String>,
        sheet: Option<String>,
    },
    /// Names in a certificate file.
    Certificate {
        input: Input,
    },
    /// Tables as they would be written.
    Tables {
        input: Input,
        options: crate::TableOptions,
    },
    /// Compares a finished file with what was asked for.
    Verify {
        input: Input,
        needs: crate::ready::Needs,
        /// Quality it was saved with, which can't be read from the file.
        quality: Option<u8>,
    },
    /// Facts, pictures and loudness of a video or sound file.
    Media {
        input: Input,
        look: crate::MediaAsk,
    },
    /// The known recognition models and those on this computer.
    Languages,
    /// Checks, tries and keeps model files, or the model files of folders.
    AddModels {
        paths: Vec<PathBuf>,
    },
    RemoveModel {
        id: String,
        tier: Tier,
    },
    CheckModels,
    /// Models for translation and pictures: the known ones and those on this computer.
    Components,
    /// Checks and keeps the files of components, or those in folders.
    AddComponents {
        paths: Vec<PathBuf>,
    },
    RemoveComponent {
        id: String,
    },
    /// Compares every component with its published digests and lets it work once.
    CheckComponents,
    /// Words of one page or picture, for review.
    Recognise {
        input: Input,
        page: usize,
        languages: Vec<String>,
        profile: OcrProfile,
        detect: bool,
        turn: Option<u16>,
    },
    GuessLanguage {
        input: Input,
        page: usize,
        /// Languages to try first.
        prefer: Vec<String>,
    },
    /// A Markdown document that is being written.
    Markdown {
        id: String,
        request: crate::MdAsk,
    },
    /// Runs a sandboxed document, data, comparison, template, asset or developer tool.
    RunTool {
        kind: String,
        #[serde(default)]
        inputs: Vec<Input>,
        #[serde(default)]
        params: serde_json::Value,
        #[serde(default)]
        out: Option<PathBuf>,
    },
    /// Writes the current state to a private file.
    Save {
        id: String,
        to: PathBuf,
    },
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Answer {
    Done,
    Capabilities(crate::Capabilities),
    Info {
        info: Inspection,
        warnings: Vec<Warning>,
    },
    Page(PageContent),
    /// Dots per inch of the picture that was written.
    Resolution(f32),
    Block(crate::TextBlock),
    Draft(TextDraft),
    Replacements(Vec<Replacement>),
    Media(serde_json::Value),
    Hits(Vec<SearchHit>),
    Corners(Option<Vec<crate::Point>>),
    Outlines(Vec<Vec<crate::Point>>),
    Names(Vec<String>),
    Differences(Vec<PageDifference>),
    PictureDifference(crate::PictureDifference),
    Details(Box<crate::PdfDetails>),
    Parts(Vec<crate::SplitPart>),
    Weighed(Box<crate::SizeReport>),
    Checked(crate::DocumentCheck),
    Tables(Vec<crate::FoundTable>),
    Hidden(Vec<crate::HiddenItem>),
    Sensitive(Vec<crate::SensitiveHit>),
    Suggested(Vec<crate::NewField>),
    Data(crate::DataPreview),
    Verdicts(Vec<crate::ready::Verdict>),
    Languages(Languages),
    Components(Components),
    Added(Vec<AddedModel>),
    Models(Vec<InstalledModel>),
    Recognised(OcrPage),
    Guess(LanguageGuess),
    Markdown(crate::MdTold),
    Tool(serde_json::Value),
    /// RGBA pixels follow. `full` is the true result size for previews.
    Pixels {
        width: u32,
        height: u32,
        full: (u32, u32),
        warnings: Vec<Warning>,
    },
    Failed(FfError),
}

const LIMIT: u32 = 1 << 30;
pub const JSON_LIMIT: u32 = 64 << 20;

pub fn send(w: &mut impl Write, json: &impl Serialize, data: &[u8]) -> std::io::Result<()> {
    let j = serde_json::to_vec(json)?;
    w.write_all(&(j.len() as u32).to_le_bytes())?;
    w.write_all(&(data.len() as u32).to_le_bytes())?;
    w.write_all(&j)?;
    w.write_all(data)?;
    w.flush()
}
pub fn receive<T: serde::de::DeserializeOwned>(r: &mut impl Read) -> std::io::Result<(T, Vec<u8>)> {
    let mut n = [0u8; 8];
    r.read_exact(&mut n)?;
    let (j, d) = (
        u32::from_le_bytes([n[0], n[1], n[2], n[3]]),
        u32::from_le_bytes([n[4], n[5], n[6], n[7]]),
    );
    if j > JSON_LIMIT || d > LIMIT {
        return Err(std::io::ErrorKind::InvalidData.into());
    }
    // Grow with the data that actually arrives rather than trusting the announced length.
    let mut take = |n: u32| -> std::io::Result<Vec<u8>> {
        let mut v = vec![];
        r.by_ref().take(n as u64).read_to_end(&mut v)?;
        if v.len() == n as usize {
            Ok(v)
        } else {
            Err(std::io::ErrorKind::UnexpectedEof.into())
        }
    };
    let json = take(j)?;
    let data = take(d)?;
    Ok((serde_json::from_slice(&json)?, data))
}
