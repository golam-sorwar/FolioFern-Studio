//! A Markdown document as plain data: where each part stands in the text and what it means.
//!
//! Blocks and inline parts are lists in reading order. `parent` and `next` are places in the same list, and
//! `next` is the first entry after everything inside, so a part can be skipped without recursion.
use serde::{Deserialize, Serialize};
use ts_rs::TS;

/// Part of a text, up to but not including `end`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct MdRange {
    pub start: u32,
    pub end: u32,
}
impl MdRange {
    pub fn new(start: usize, end: usize) -> Self {
        Self {
            start: start as u32,
            end: end.max(start) as u32,
        }
    }
    pub fn at(self) -> std::ops::Range<usize> {
        self.start as usize..self.end as usize
    }
    pub fn is_empty(self) -> bool {
        self.start >= self.end
    }
    pub fn holds(self, o: Self) -> bool {
        self.start <= o.start && o.end <= self.end
    }
    pub fn meets(self, o: Self) -> bool {
        self.start < o.end && o.start < self.end
    }
}

/// What offsets are counted in. The engine counts bytes, the page counts the units of its own strings.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize, TS)]
#[serde(rename_all = "kebab-case")]
#[ts(export)]
pub enum OffsetUnit {
    #[default]
    Utf8,
    Utf16,
}

/// How the bytes of a file were read as text. A file is written back the same way.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize, TS)]
#[serde(rename_all = "kebab-case")]
#[ts(export)]
pub enum MdEncoding {
    #[default]
    Utf8,
    Utf16Le,
    Utf16Be,
    /// One byte for each letter, read as Western European. This is a guess that a person has to confirm.
    Western,
}

/// Which signs mean something. Everything that is off stays literal.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase", default)]
#[ts(export)]
pub struct MdExtensions {
    pub footnotes: bool,
    pub definitions: bool,
    pub maths: bool,
    pub highlight: bool,
    /// `^2^` and `~2~`. Without it one `~` strikes text out, as two always do.
    pub raised: bool,
    pub wiki_links: bool,
    /// Web addresses without brackets become links.
    pub bare_links: bool,
    pub alerts: bool,
    pub front_matter: bool,
    pub citations: bool,
    /// `{#name .class}` after headings, figures and equations.
    pub attributes: bool,
}
impl Default for MdExtensions {
    fn default() -> Self {
        Self {
            footnotes: true,
            definitions: true,
            maths: true,
            highlight: true,
            raised: true,
            wiki_links: true,
            bare_links: true,
            alerts: true,
            front_matter: true,
            citations: true,
            attributes: true,
        }
    }
}
impl MdExtensions {
    /// Standard Markdown with tables, struck text and task lists.
    pub fn none() -> Self {
        Self {
            footnotes: false,
            definitions: false,
            maths: false,
            highlight: false,
            raised: false,
            wiki_links: false,
            bare_links: false,
            alerts: false,
            front_matter: false,
            citations: false,
            attributes: false,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize, TS)]
#[serde(rename_all = "kebab-case")]
#[ts(export)]
pub enum MdAlign {
    #[default]
    None,
    Left,
    Centre,
    Right,
}

#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct MdAttributes {
    pub id: Option<String>,
    pub classes: Vec<String>,
    pub pairs: Vec<(String, String)>,
}
impl MdAttributes {
    pub fn get(&self, name: &str) -> Option<&str> {
        self.pairs.iter().find(|p| p.0 == name).map(|p| p.1.as_str())
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[serde(tag = "type", rename_all = "kebab-case", rename_all_fields = "camelCase")]
#[ts(export)]
pub enum MdBlockKind {
    Heading {
        level: u8,
        /// The name links use. No two headings share one.
        anchor: String,
        /// Underlined with `=` or `-` instead of marked with `#`.
        setext: bool,
    },
    Paragraph,
    Quote,
    /// A quote that starts with `[!note]`. `title` is empty when it says nothing but its kind.
    Alert {
        name: String,
        title: String,
        folded: Option<bool>,
    },
    List {
        ordered: bool,
        start: u32,
        /// `-`, `+`, `*`, `.` or `)`.
        sign: char,
        /// No empty lines between its items.
        tight: bool,
    },
    Item {
        /// Whether it is ticked, for an item of a task list.
        task: Option<bool>,
        /// Its bullet or number, without the room after it.
        sign: MdRange,
        /// The `[ ]` or `[x]`.
        tick: Option<MdRange>,
    },
    Code {
        language: String,
        info: String,
        fenced: bool,
        title: Option<String>,
        numbered: bool,
    },
    /// A fence that stands for a drawing. Its lines are kept as they are whether or not it can be drawn.
    Extension {
        family: MdFamily,
        language: String,
        info: String,
    },
    Maths {
        number: Option<u32>,
        anchor: Option<String>,
    },
    Table {
        columns: Vec<MdAlign>,
    },
    Row {
        header: bool,
    },
    Cell {
        column: u32,
    },
    Rule,
    Html,
    Comment,
    FrontMatter {
        format: MdMetaFormat,
    },
    Definitions,
    Term,
    Description,
    Footnote {
        label: String,
        /// Counted by where it is first used. Zero for one that never is.
        number: u32,
    },
    /// A picture alone in its paragraph.
    Figure {
        number: Option<u32>,
    },
    /// `Table: words` right before or after a table.
    Caption {
        number: Option<u32>,
    },
    Contents,
    PageBreak,
    /// Where the list of sources goes.
    Sources,
}

/// What a fence draws. Each has one owner that registers a renderer.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, TS)]
#[serde(rename_all = "kebab-case")]
#[ts(export)]
pub enum MdFamily {
    Diagram,
    Chart,
    Map,
    Maths,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "kebab-case")]
#[ts(export)]
pub enum MdMetaFormat {
    Yaml,
    Toml,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct MdBlock {
    /// Stays the same while the block is edited or moved by changes elsewhere.
    pub id: u32,
    pub kind: MdBlockKind,
    /// With its marks.
    pub range: MdRange,
    /// Without its outer marks.
    pub content: MdRange,
    pub parent: Option<u32>,
    pub next: u32,
    pub attributes: MdAttributes,
    pub inlines: Vec<MdInline>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[serde(tag = "type", rename_all = "kebab-case", rename_all_fields = "camelCase")]
#[ts(export)]
pub enum MdInlineKind {
    Text,
    Code,
    Emphasis,
    Strong,
    Strike,
    Highlight,
    Raised,
    Lowered,
    Link {
        to: String,
        title: String,
        form: MdLinkForm,
    },
    /// The words inside describe the picture. `asset` is a place in the list of assets.
    Image {
        title: String,
        asset: u32,
        form: MdLinkForm,
    },
    Maths {
        display: bool,
    },
    SoftBreak,
    HardBreak,
    Html,
    Note {
        label: String,
        number: u32,
        /// How often the note was used before.
        again: u32,
    },
    /// Sources in brackets, or one named in the sentence.
    Citation {
        items: Vec<MdCitation>,
        narrative: bool,
    },
    /// `@fig:name` and the like.
    Reference {
        to: String,
    },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "kebab-case")]
#[ts(export)]
pub enum MdLinkForm {
    Inline,
    Reference,
    /// `<address>`
    Address,
    /// An address without any marks.
    Bare,
    Wiki,
}

#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct MdCitation {
    pub key: String,
    pub before: String,
    /// Such as `p. 12`.
    pub after: String,
    /// Without the name of the author.
    pub bare: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct MdInline {
    pub kind: MdInlineKind,
    pub range: MdRange,
    /// What is read, for parts that hold no others.
    pub text: String,
    pub parent: Option<u32>,
    pub next: u32,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "kebab-case")]
#[ts(export)]
pub enum MdPlace {
    /// Beside the document or in a folder near it. A person has to choose or allow it.
    Local,
    /// An address on the internet. It is never loaded.
    Remote,
    /// A complete path or a drive. It is never followed.
    Absolute,
    /// Written into the document itself.
    Embedded,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "kebab-case")]
#[ts(export)]
pub enum MdAssetKind {
    Picture,
    Attachment,
    Sources,
}

/// A file the document speaks of. Nothing is opened because of it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct MdAsset {
    pub kind: MdAssetKind,
    pub place: MdPlace,
    /// As written.
    pub address: String,
    /// The name of the file alone, readable.
    pub name: String,
    pub range: MdRange,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "kebab-case")]
#[ts(export)]
pub enum MdSeverity {
    /// Something will be missing or shown as its source.
    Problem,
    Hint,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct MdDiagnostic {
    pub code: String,
    pub severity: MdSeverity,
    pub detail: String,
    pub range: MdRange,
    /// Counted from 1. The column counts letters as a reader sees them.
    pub line: u32,
    pub column: u32,
}

/// `[label]: address "title"`
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct MdDefinition {
    pub label: String,
    pub to: String,
    pub title: String,
    pub range: MdRange,
}

/// One entry of the front matter. Entries that are more than a word or a list keep their text only.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct MdMeta {
    pub key: String,
    pub values: Vec<String>,
    /// Whether it is one value or one line of values, which a command can replace.
    pub simple: bool,
    /// The whole entry, and the value in it.
    pub range: MdRange,
    pub value: MdRange,
}

#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct MdTree {
    pub unit: OffsetUnit,
    pub blocks: Vec<MdBlock>,
    pub definitions: Vec<MdDefinition>,
    pub assets: Vec<MdAsset>,
    pub meta: Vec<MdMeta>,
    pub diagnostics: Vec<MdDiagnostic>,
}
impl MdTree {
    /// The blocks directly inside one, or the outermost ones.
    pub fn children(&self, parent: Option<usize>) -> Children<'_> {
        let (at, end) = match parent {
            Some(p) => (p + 1, self.blocks.get(p).map_or(0, |b| b.next as usize)),
            None => (0, self.blocks.len()),
        };
        Children { tree: self, at, end }
    }
    /// Gives every offset to `f`, to count in another unit or to move them.
    pub fn each_offset(&mut self, mut f: impl FnMut(&mut u32)) {
        let mut r = |r: &mut MdRange| {
            f(&mut r.start);
            f(&mut r.end);
        };
        for b in &mut self.blocks {
            r(&mut b.range);
            r(&mut b.content);
            if let MdBlockKind::Item { sign, tick, .. } = &mut b.kind {
                r(sign);
                tick.iter_mut().for_each(&mut r);
            }
            b.inlines.iter_mut().for_each(|i| r(&mut i.range));
        }
        self.definitions.iter_mut().for_each(|d| r(&mut d.range));
        self.assets.iter_mut().for_each(|a| r(&mut a.range));
        self.diagnostics.iter_mut().for_each(|d| r(&mut d.range));
        for m in &mut self.meta {
            r(&mut m.range);
            r(&mut m.value);
        }
    }
}
pub struct Children<'a> {
    tree: &'a MdTree,
    at: usize,
    end: usize,
}
impl Iterator for Children<'_> {
    type Item = usize;
    fn next(&mut self) -> Option<usize> {
        let i = self.at;
        if i >= self.end {
            return None;
        }
        self.at = (self.tree.blocks[i].next as usize).max(i + 1);
        Some(i)
    }
}

/// New words for part of a text. An empty range inserts.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct MdEdit {
    pub range: MdRange,
    pub text: String,
}

/// Edits that belong together, in the order of the text and all counted before any of them is made.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct MdChange {
    pub edits: Vec<MdEdit>,
    /// What is selected afterwards, counted in the new text.
    pub selection: MdRange,
}

/// A formatting command. Each is taken back by giving it again.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(tag = "do", rename_all = "kebab-case", rename_all_fields = "camelCase")]
#[ts(export)]
pub enum MdCommand {
    Strong,
    Emphasis,
    Strike,
    Highlight,
    Code,
    Link {
        to: String,
    },
    /// 0 makes a paragraph.
    Heading {
        level: u8,
    },
    Bullets,
    Numbers,
    Tasks,
    Quote,
    /// Ticks or clears every chosen item of a task list.
    ToggleTask,
    /// Puts a value into the front matter, which is made when there is none.
    Meta {
        key: String,
        value: String,
    },
}

/// How Markdown becomes a PDF.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase", default)]
#[ts(export, optional_fields)]
pub struct MarkdownOptions {
    /// Reads common extended signs. Off for standard Markdown with tables.
    #[ts(as = "Option<_>")]
    pub extended: bool,
    /// Puts a linked list of the headings first.
    #[ts(as = "Option<_>")]
    pub contents: bool,
    #[ts(as = "Option<_>")]
    pub line_numbers: bool,
    /// Size of ordinary text in points.
    #[ts(as = "Option<_>")]
    pub size: f32,
}
impl Default for MarkdownOptions {
    fn default() -> Self {
        Self {
            extended: true,
            contents: false,
            line_numbers: false,
            size: 11.0,
        }
    }
}
