//! The complete interface surface. Every request is one of these typed values.
use crate::{print::PrintOptions, MarkdownAsk, MarkdownChange, SavedRecipe, Settings, WatchRule};
use ff_core::{
    ready::{Needs, Source},
    recipe::{Conflict, Recipe},
    *,
};
use ff_mail::{MailInboxQuery, MailProject};

fn default_true() -> bool {
    true
}
use serde::{Deserialize, Serialize};
use ts_rs::TS;

#[derive(Debug, Clone, Deserialize, TS)]
#[serde(
    tag = "do",
    rename_all = "camelCase",
    rename_all_fields = "camelCase",
    deny_unknown_fields
)]
#[ts(export, optional_fields)]
pub enum Command {
    Capabilities,
    PickFiles {
        #[serde(default)]
        many: bool,
        #[serde(default)]
        kinds: Vec<Kind>,
        /// Every file can be chosen, for work that treats files as they are, like renaming and packing.
        #[serde(default)]
        any: Option<bool>,
    },
    PickInputFolder {
        #[serde(default)]
        recursive: bool,
    },
    PickFolder,
    PickSave {
        name: String,
    },
    PasteImage,
    Inspect {
        handle: String,
        password: Option<Secret>,
    },
    Forget {
        handles: Vec<String>,
    },
    Thumb {
        handle: String,
        max: u32,
    },

    Open {
        handle: String,
    },
    Close {
        session: String,
    },
    /// Documents with changes that an unexpected end has left unsaved.
    Unsaved,
    /// Opens such a document again, with its changes.
    Recover {
        id: String,
    },
    ForgetUnsaved {
        id: String,
    },
    /// Notes the decisions on a comparison that were not saved, so they survive if the application
    /// ends unexpectedly. No decisions takes the notes away. Answers `false` when `from`, which says
    /// what was compared, is needed first.
    KeepReview {
        review: String,
        decisions: Vec<ManualDecision>,
        #[serde(default)]
        #[ts(optional, type = "Record<string, unknown>")]
        from: Option<Box<Compared>>,
    },
    Edit {
        session: String,
        op: Operation,
        #[serde(default)]
        extras: Vec<String>,
    },
    Undo {
        session: String,
    },
    Redo {
        session: String,
    },
    Page {
        session: String,
        page: usize,
    },
    Tile {
        session: String,
        page: usize,
        scale: f32,
        x: u32,
        y: u32,
        w: u32,
        h: u32,
        /// Shows the page with the paragraph being typed.
        #[serde(default)]
        #[ts(as = "Option<_>")]
        draft: bool,
        /// Shows the page as it was when the document was opened.
        #[serde(default)]
        #[ts(as = "Option<_>")]
        before: bool,
    },
    /// Reads the words of a scanned page as it looks now, after every edit.
    ReadScan {
        session: String,
        page: usize,
        languages: Vec<String>,
    },
    /// Describes several paragraphs as one text that flows from each to the next.
    Linked {
        session: String,
        page: usize,
        blocks: Vec<usize>,
    },
    /// Lays out a paragraph that is still being typed. Without a change the typing has ended.
    Draft {
        session: String,
        op: Option<Operation>,
    },
    Search {
        session: String,
        text: String,
        #[serde(default)]
        match_case: bool,
        #[serde(default)]
        whole_word: bool,
    },
    /// Tells what a find and replace would do to each match, without changing anything.
    Replacements {
        session: String,
        op: Operation,
    },
    Preview {
        session: String,
        steps: Vec<Operation>,
        max: u32,
        /// Further files the steps refer to.
        #[serde(default)]
        extras: Vec<String>,
    },
    FindPage {
        session: String,
    },
    Fonts,
    /// Asks for a font file and keeps a copy for this application only. Gives the names in it, or nothing.
    AddFont,
    /// File names of the fonts that were added.
    AddedFonts,
    RemoveFont {
        name: String,
    },
    Compare {
        left: String,
        right: String,
        #[serde(default)]
        #[ts(as = "Option<_>")]
        options: CompareOptions,
    },
    /// What a saved picture lost against another of the same size, measured in the pixels of both.
    ComparePictures {
        left: String,
        right: String,
    },
    /// Comments, fonts, layers and other facts about an open document.
    Details {
        session: String,
        what: DetailKind,
    },
    /// The files splitting would make, before anything is written.
    SplitPlan {
        handle: String,
        rule: SplitBy,
    },
    /// Outlines of the separate things on a scan, clockwise from the top left, as fractions of the picture.
    FindThings {
        handle: String,
    },
    /// Where the bytes of a PDF are, and what these settings would change.
    Weigh {
        handle: String,
        with: SizeAsk,
    },
    /// Printers that take a finished PDF as it is. None where only the system dialog can print.
    Printers,
    /// Sends a finished PDF to a printer without turning it into pictures.
    PrintFile {
        handle: String,
        printer: String,
        copies: u32,
        #[serde(default)]
        #[ts(as = "Option<_>")]
        sides: Sides,
        #[serde(default)]
        #[ts(as = "Option<_>")]
        options: PrintOptions,
    },
    /// What the system knows about one printer.
    PrinterDetails {
        printer: String,
    },
    /// Observations and signatures of a file or open session.
    Check {
        handle: String,
    },
    /// What a request would do to a video or sound file, small pictures of it, or how loud it is where.
    LookAtMedia {
        handle: String,
        ask: MediaAsk,
    },
    /// What a file or a result holds besides what its pages show.
    Hidden {
        handle: String,
    },
    /// Text that may need to be redacted: known kinds, words, and patterns with `#` for a digit.
    Sensitive {
        handle: String,
        kinds: Vec<SensitiveKind>,
        #[serde(default)]
        terms: Vec<String>,
    },
    /// Places on a page that look made for filling in.
    SuggestFields {
        session: String,
        page: usize,
    },
    /// What filling a form from a data file would do. Nothing is made.
    PreviewData {
        form: String,
        data: String,
        #[serde(default)]
        map: Vec<ColumnUse>,
        name_by: Option<String>,
        sheet: Option<String>,
    },
    /// Asks for a certificate file and trusts what it holds. Gives the names in it, or nothing.
    AddTrusted,
    /// File names of the certificates that were added.
    Trusted,
    RemoveTrusted {
        name: String,
    },
    /// Gives up a check that is running or waiting.
    CancelCheck {
        handle: String,
    },
    /// Names the results of a request would get. Nothing is read or written.
    Forecast {
        request: JobRequest,
    },
    /// Names of results that already exist in a folder.
    Taken {
        handles: Vec<String>,
        grant: String,
    },
    /// Steps that meet requirements, and what stands in the way. Reads no files.
    PlanNeeds {
        needs: Needs,
        #[serde(default)]
        #[ts(as = "Option<_>")]
        sources: Vec<Source>,
    },
    /// Compares a result, saved or not, with what was asked for.
    Verify {
        handle: String,
        needs: Needs,
    },
    /// Known recognition models, and which of them are on this computer.
    Languages,
    /// Asks for model files, or for a folder that holds them, and keeps a copy of each that works.
    AddLanguages {
        #[serde(default)]
        folder: bool,
    },
    RemoveLanguage {
        id: String,
        tier: Tier,
    },
    /// Compares every model with its published digest and tries it.
    CheckLanguages,
    /// Known models for translation and pictures, and which of them are on this computer.
    Components,
    /// Asks for the files of components, or for a folder that holds them, and keeps those that are known.
    AddComponents {
        #[serde(default)]
        folder: bool,
    },
    RemoveComponent {
        id: String,
    },
    /// Compares every component with its published digests and tries it.
    CheckComponents,
    /// Words of one page, for review.
    /// Finds the tables that an export would write, or reads those that were marked.
    Tables {
        handle: String,
        #[serde(default)]
        options: TableOptions,
    },
    Scanners,
    ScannerAbilities {
        device: String,
    },
    /// Scans until the paper ends. Each page arrives as an event.
    Scan {
        order: ScanOrder,
    },
    CancelScan,
    Recognise {
        handle: String,
        page: usize,
        languages: Vec<String>,
        #[serde(default)]
        profile: OcrProfile,
        #[serde(default)]
        detect: bool,
        turn: Option<u16>,
    },
    /// Installed languages that read a sample of the page best.
    GuessLanguage {
        handle: String,
        page: usize,
        prefer: Vec<String>,
    },
    /// Whether the file a document was opened from changed, moved or vanished on disk.
    SourceState {
        session: String,
    },
    /// Writes the edited document to an exact file grant.
    SaveSession {
        session: String,
        grant: String,
        #[serde(default)]
        replace_original: bool,
    },

    Start {
        request: JobRequest,
    },
    Snapshot {
        job: String,
    },
    Cancel {
        job: String,
        item: Option<usize>,
    },
    /// Moves what waits of a task, or one file of it, to the front, the end, or before another task.
    Prioritize {
        job: String,
        first: bool,
        item: Option<usize>,
        before: Option<String>,
    },
    /// Tasks with files that wait, in the order in which they come.
    QueueOrder,
    /// Batches that an unexpected end has left unfinished.
    Unfinished,
    /// Runs the files of such a batch that were not over. Gives the new task.
    Resume {
        id: String,
    },
    ForgetUnfinished {
        id: String,
    },
    /// Asks for files to copy as they are, of any kind, or for a folder.
    PickTransfer {
        #[serde(default)]
        folder: bool,
    },
    /// What a transfer would do. Nothing is written.
    PlanTransfer {
        request: TransferRequest,
    },
    StartTransfer {
        request: TransferRequest,
    },
    Transfers,
    TransferRows {
        id: String,
        from: usize,
        count: usize,
        /// Only files that failed, were skipped or kept their original.
        #[serde(default)]
        #[ts(as = "Option<_>")]
        only: bool,
    },
    PauseTransfer {
        id: String,
        on: bool,
    },
    CancelTransfer {
        id: String,
    },
    /// Goes on after a drive is back or has space, and tries failed files again.
    RetryTransfer {
        id: String,
        conflict: Option<Conflict>,
    },
    ForgetTransfer {
        id: String,
    },
    /// Asks where to save a list of what happened to each file.
    SaveTransferReport {
        id: String,
        format: ListFormat,
    },
    /// Transfers that the end of the application interrupted.
    InterruptedTransfers,
    ResumeTransfer {
        id: String,
    },
    ForgetInterrupted {
        id: String,
    },
    /// Where temporary files of the queue go, and how much is free there.
    Scratch,
    /// Asks for a folder for temporary files, or goes back to the usual one.
    ChooseScratch {
        #[serde(default)]
        #[ts(as = "Option<_>")]
        usual: bool,
    },
    Pause {
        job: String,
        on: bool,
    },
    Retry {
        job: String,
        conflict: Option<Conflict>,
    },
    ForgetJob {
        job: String,
    },
    /// Saves drafts into a folder grant, or a single draft to an exact file grant.
    SaveDrafts {
        handles: Vec<String>,
        grant: String,
        #[serde(default)]
        conflict: Conflict,
    },
    /// Packs drafts into one new archive at an exact file grant.
    ZipDrafts {
        handles: Vec<String>,
        grant: String,
    },
    OpenOutput {
        handle: String,
    },
    RevealOutput {
        handle: String,
    },
    /// Puts a result on the clipboard, saved or not: as a picture, or as the file itself.
    CopyOutput {
        handle: String,
        file: bool,
    },
    /// Opens the author's website in the default browser. There is deliberately no address to pass.
    OpenWebsite,
    /// Makes a result available as an input, for comparison or further work.
    UseOutput {
        handle: String,
        /// Keep an unsaved result readable after its job is forgotten.
        #[serde(default)]
        #[ts(optional)]
        keep: Option<bool>,
    },

    MailWorkspace,
    MailNewProject {
        name: String,
        color: Option<String>,
    },
    MailUpdateProject {
        project: MailProject,
    },
    MailDeleteProject {
        project: String,
    },
    MailStartProject {
        project: String,
    },
    MailStopProject {
        project: String,
    },
    MailStartSmtp {
        project: String,
    },
    MailStopSmtp {
        project: String,
    },
    MailStartApi {
        project: String,
    },
    MailStopApi {
        project: String,
    },
    MailTestConnection {
        project: String,
    },
    MailTestApi {
        project: String,
    },
    MailSendSample {
        project: String,
        #[serde(default)]
        to: String,
    },
    MailInbox {
        project: String,
        #[serde(default)]
        query: MailInboxQuery,
    },
    MailMessage {
        project: String,
        id: i64,
        #[serde(default)]
        mark_read: bool,
    },
    MailInlineImages {
        project: String,
        id: i64,
    },
    MailAttachmentPreview {
        project: String,
        id: i64,
        index: u32,
    },
    MailAttachmentPdfPage {
        project: String,
        id: i64,
        index: u32,
        page: u32,
        #[serde(default)]
        max: u32,
    },
    MailCheckpoint {
        project: String,
    },
    MailRetentionPreview {
        project: String,
        retention_days: u32,
        max_messages: u32,
        #[serde(default)]
        max_bytes: u64,
        #[serde(default)]
        max_attempts: u32,
        #[serde(default = "default_true")]
        protect_starred: bool,
    },
    MailSetFlags {
        project: String,
        ids: Vec<i64>,
        #[serde(default)]
        read: Option<bool>,
        #[serde(default)]
        starred: Option<bool>,
        #[serde(default)]
        folder: Option<String>,
        #[serde(default)]
        add_tag: Option<String>,
        #[serde(default)]
        remove_tag: Option<String>,
    },
    MailDeleteMessages {
        project: String,
        ids: Vec<i64>,
    },
    MailClearInbox {
        project: String,
    },
    MailClearAttempts {
        project: String,
    },
    MailAttempts {
        project: String,
        #[serde(default)]
        limit: Option<u32>,
    },
    MailSaveMessage {
        project: String,
        id: i64,
    },
    MailSaveAttachment {
        project: String,
        id: i64,
        index: u32,
    },
    MailImportMessages {
        project: String,
    },
    MailExportMbox {
        project: String,
    },
    MailCompare {
        project: String,
        left: i64,
        right: i64,
    },
    MailDisableSimulations {
        project: String,
    },

    Settings,
    SetSettings {
        settings: Settings,
    },
    Recipes,
    SaveRecipe {
        name: String,
        recipe: Recipe,
    },
    DeleteRecipe {
        name: String,
    },
    ImportRecipe,
    ExportRecipe {
        name: String,
    },
    Watches,
    WatchStatuses,
    RetryWatch {
        rule_id: String,
        file_name: String,
    },
    SaveWatch {
        rule: WatchRule,
    },
    DeleteWatch {
        id: String,
    },
    /// Files that were opened and saved, from the newest.
    History,
    ForgetHistory {
        id: String,
    },
    ClearHistory,
    /// Opens a file of the history with the program the computer uses for it.
    OpenFile {
        handle: String,
    },
    /// Shows an opened file in its folder.
    RevealFile {
        handle: String,
    },
    CacheBytes,
    ClearCache,
    ReleaseMemory,
    /// Work on Markdown documents that are open for writing.
    Markdown {
        ask: MarkdownAsk,
    },
    /// Runs a sandboxed Data Studio, compare, template, asset or developer tool through a worker.
    RunTool {
        kind: String,
        #[serde(default)]
        handles: Vec<String>,
        #[serde(default)]
        #[ts(type = "Record<string, unknown>")]
        params: serde_json::Value,
        #[serde(default)]
        save_grant: Option<String>,
    },
    /// Previews a batch rename without touching disk.
    PreviewRename {
        handles: Vec<String>,
        rules: Vec<RenameRule>,
    },
    /// Applies a validated batch rename and returns an undo manifest.
    ApplyRename {
        handles: Vec<String>,
        rules: Vec<RenameRule>,
    },
    /// Undoes a batch rename after rechecking file identities.
    UndoRename {
        manifest: RenameUndoManifest,
    },
    /// What a rename cut off by a crash got back when this run started. Told once.
    RestoredNames,
    /// Compares two chosen folders. Names in the reply stay inside those folders.
    CompareFolders {
        left: String,
        right: String,
        #[serde(default)]
        #[ts(type = "Record<string, unknown>")]
        options: serde_json::Value,
    },
    /// Plans a folder sync and keeps it until it is applied. The reply has no folder places.
    PlanSync {
        left: String,
        right: String,
        #[serde(default)]
        #[ts(type = "Record<string, unknown>")]
        options: serde_json::Value,
    },
    /// Applies the sync plan from the last preview, resuming files already verified.
    ApplySync {
        plan_id: String,
    },
    /// What each archive format can do on this computer.
    ArchiveSupport,
    /// Lists entries in an archive. A password is used once and not stored.
    ListArchive {
        handle: String,
        #[serde(default)]
        password: Option<Secret>,
    },
    /// Extracts chosen entries into a folder. An empty selection extracts everything safe.
    ExtractArchive {
        handle: String,
        destination: String,
        #[serde(default)]
        selected: Vec<String>,
        #[serde(default)]
        password: Option<Secret>,
    },
    /// Packs files from one folder into a new archive.
    CreateArchive {
        handles: Vec<String>,
        destination: String,
        format: String,
        #[serde(default)]
        password: Option<Secret>,
    },
    /// Builds an offline transfer manifest for a chosen folder.
    BuildTransferManifest {
        folder: String,
    },
    /// Writes a transfer manifest to a chosen file name.
    SaveTransferManifest {
        destination: String,
        #[ts(type = "Record<string, unknown>")]
        manifest: serde_json::Value,
    },
    /// Reads a transfer manifest that was saved earlier.
    OpenTransferManifest {
        handle: String,
    },
    /// Reviews a receive without copying.
    ReviewTransfer {
        source: String,
        destination: String,
        #[serde(default)]
        manifest_handle: Option<String>,
        #[serde(default)]
        #[ts(type = "Record<string, unknown> | null")]
        manifest: serde_json::Value,
        #[serde(default)]
        policy: String,
    },
    /// Copies files named in a manifest, skipping items that were already verified.
    ReceiveTransfer {
        source: String,
        destination: String,
        #[serde(default)]
        manifest_handle: Option<String>,
        #[serde(default)]
        #[ts(type = "Record<string, unknown> | null")]
        manifest: serde_json::Value,
        #[serde(default)]
        policy: String,
        #[serde(default)]
        #[ts(type = "Record<string, string>")]
        replacements: serde_json::Value,
    },
}

/// What a comparison under review was made from.
#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Compared {
    #[serde(default)]
    pub transforms: Option<crate::recovery::Transforms>,
    pub left: ComparedSide,
    pub right: ComparedSide,
    pub options: ReconcileOptions,
    /// A mark of the result, so that decisions are only applied to the same one again.
    pub check: String,
    /// Files the tables were taken from, so that nothing of a protected one is written down.
    #[serde(default)]
    pub origins: Vec<String>,
}
/// The opened file that a side was read from, or its table when the file no longer says what was compared.
#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ComparedSide {
    pub handle: Option<String>,
    pub import: DataImportOptions,
    pub table: Option<DataTable>,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "kebab-case")]
#[ts(export)]
pub enum Sides {
    #[default]
    One,
    LongEdge,
    ShortEdge,
}
#[derive(Debug, Clone, PartialEq, Serialize, TS)]
#[ts(export)]
pub struct Printer {
    pub name: String,
    pub usual: bool,
}
#[derive(Debug, Clone, PartialEq, Serialize, TS)]
#[ts(export)]
pub struct Saved {
    pub handle: String,
    pub file: Option<OutputFile>,
    pub error: Option<FfError>,
}

/// JSON for most commands; pictures travel as raw bytes with a small header.
pub enum Reply {
    Json(serde_json::Value),
    Pixels(Vec<u8>),
}

#[derive(Debug, Clone, Serialize, TS)]
#[serde(tag = "type", content = "data", rename_all = "camelCase")]
#[ts(export)]
pub enum Event {
    Job(JobEvent),
    Opened(Vec<OpenedFile>),
    Dropped(Vec<OpenedFile>),
    SettingsChanged(Settings),
    Scanned {
        file: Box<OpenedFile>,
        blank: bool,
    },
    /// Another program did something to the file of an open Markdown document.
    Markdown {
        session: String,
        change: MarkdownChange,
    },
    Transfer(TransferStatus),
    /// A local Email Sandbox project changed: `message`, `attempt`, `flags`, `status` or `projects`.
    Mail {
        project: String,
        kind: String,
    },
}

/// The folder for temporary files of the queue. Its name is shown, never its place.
#[derive(Debug, Clone, PartialEq, Serialize, TS)]
#[ts(export)]
pub struct ScratchPlace {
    /// `None` for the usual folder of the application.
    pub name: Option<String>,
    pub free: Option<u64>,
    /// The chosen folder can't be used now, so the usual one is.
    pub missing: bool,
}

/// A folder or file the user chose in a dialog.
#[derive(Debug, Clone, Serialize, TS)]
#[ts(export)]
pub struct Grant {
    pub grant: String,
    pub name: String,
    pub folder: bool,
}

#[derive(Debug, Clone, Serialize, TS)]
#[ts(export)]
pub struct RecipeList {
    pub recipes: Vec<SavedRecipe>,
    /** Files that could not be read. */
    pub damaged: Vec<String>,
}
