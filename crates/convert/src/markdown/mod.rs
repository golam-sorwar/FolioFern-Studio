//! Markdown: one reading of a document for the editor, the preview, batches and every export.
//!
//! * `Document::open` keeps the bytes of a file (`source`) and reads them into a tree of blocks with places
//!   in the source (`parse`, types in `ff_core::markdown`). `snapshot` gives the tree to the page in the
//!   units of its strings.
//! * `again` reads only the part of the text that a change can have an effect on.
//! * `edit` turns a command into the smallest change of the source; `Document::apply` makes it, and
//!   `History` takes several parts back as one.
//! * `desk` is an open document as the page works with it: in parts, with a history.
//! * `registry` is where owners of diagrams, charts, maps and formulas add what draws a fence.
//! * `diagrams`, `charts` and `maps` draw their fences on a `board`, which measures words and keeps everything
//!   inside. `figure` gives one drawing alone, as SVG, PNG or PDF.
//! * `maths` lays formulas out, `cite` reads lists of sources and `code` colours code.
//! * `print` writes a document as harmless HTML and lays it out as a PDF with the engine of web pages and Office
//!   files. `look` has the templates and reads style files, `pages` divides a document into sheets with cover,
//!   contents and running lines, and `grid` fits tables.
//! * `web` makes web pages, bundles and single drawings, and `word` a document for word processors, both from
//!   what `print` writes.
//!
//! The tree never replaces the source: whatever is not understood stays in the text and is reported.
mod again;
mod board;
mod charts;
mod cite;
mod code;
pub mod desk;
mod diagrams;
pub mod edit;
pub mod figure;
mod front;
mod grid;
mod inline;
mod look;
mod maps;
mod maths;
mod pages;
pub mod parse;
mod part;
pub mod print;
pub mod registry;
mod safe;
pub mod source;
pub mod templates;
pub mod web;
pub mod word;

use ff_core::{MdBlockKind, MdExtensions, MdTree, OffsetUnit, Result};
use source::{Offsets, Source};

#[derive(Debug, Clone)]
pub struct Document {
    source: Source,
    extensions: MdExtensions,
    /// Places are bytes of `text()`.
    tree: MdTree,
    /// The highest identifier given so far, so none is used twice.
    last: u32,
    /// Words and letters.
    counts: (i64, i64),
}
impl Document {
    pub fn open(bytes: &[u8], extensions: MdExtensions) -> Result<Self> {
        let source = Source::open(bytes)?;
        let tree = parse::tree(source.text(), &extensions);
        let last = tree.blocks.iter().map(|b| b.id).max().unwrap_or(0);
        let counts = edit::count(&tree.blocks);
        Ok(Self {
            source,
            extensions,
            tree,
            last,
            counts,
        })
    }
    pub fn source(&self) -> &Source {
        &self.source
    }
    pub fn text(&self) -> &str {
        self.source.text()
    }
    pub fn tree(&self) -> &MdTree {
        &self.tree
    }
    pub fn extensions(&self) -> &MdExtensions {
        &self.extensions
    }
    /// Words and letters as a reader sees them, without marks.
    pub fn counts(&self) -> (u32, u32) {
        (self.counts.0.max(0) as u32, self.counts.1.max(0) as u32)
    }
    /// The tree with its places counted in another unit.
    pub fn snapshot(&self, unit: OffsetUnit) -> MdTree {
        let mut t = self.tree.clone();
        if unit != OffsetUnit::Utf8 {
            let o = Offsets::new(self.text());
            t.each_offset(|v| *v = o.of_byte(*v as usize, unit) as u32);
            t.unit = unit;
        }
        t
    }
    /// The bytes to save: those of the file unless something was changed.
    pub fn save(&self) -> Result<Vec<u8>> {
        self.source.save()
    }
    /// The lines of a fence or of indented code without the marks of quotes and lists around it.
    pub fn code(&self, block: usize) -> String {
        let b = &self.tree.blocks[block];
        b.inlines.iter().map(|n| n.text.as_str()).collect()
    }
    /// Where a line and column of `code` stand in the source, to point at a mistake in a drawing.
    pub fn code_place(&self, block: usize, line: usize, column: usize) -> usize {
        let b = &self.tree.blocks[block];
        let mut at = 0;
        for n in &b.inlines {
            for (i, l) in n.text.split_inclusive('\n').enumerate() {
                if at == line {
                    let skip: usize = n.text.split_inclusive('\n').take(i).map(str::len).sum();
                    let col: usize = l.chars().take(column).map(char::len_utf8).sum();
                    let place = n.range.start as usize + (skip + col.min(l.trim_end().len()));
                    return Offsets::new(self.text()).whole(place.min(n.range.end as usize));
                }
                at += l.ends_with('\n') as usize;
            }
        }
        b.content.end as usize
    }
    /// A person confirmed what is shown. `utf8` writes the file as UTF-8 from now on.
    pub fn agree(&mut self, utf8: bool) {
        self.source.agree(utf8);
    }
    /// Words for references such as `@fig:name`: what a figure, table, formula or heading is called.
    pub(crate) fn names(&self) -> std::collections::HashMap<String, String> {
        let mut out = std::collections::HashMap::new();
        for b in &self.tree.blocks {
            let (name, id) = match &b.kind {
                MdBlockKind::Figure { number: Some(n) } => (format!("Figure {n}"), &b.attributes.id),
                MdBlockKind::Caption { number: Some(n) } => (format!("Table {n}"), &b.attributes.id),
                MdBlockKind::Maths {
                    number: Some(n),
                    anchor,
                } => (format!("({n})"), anchor),
                MdBlockKind::Heading { .. } if b.attributes.id.is_some() => {
                    (format!("“{}”", parse::words(&b.inlines)), &b.attributes.id)
                }
                _ => continue,
            };
            if let Some(id) = id {
                out.insert(id.clone(), name);
            }
        }
        out
    }
    /// The headings: place in the list of blocks, level, name for links and words.
    pub fn headings(&self) -> Vec<(usize, u8, &str, String)> {
        let list = self.tree.blocks.iter().enumerate();
        list.filter_map(|(i, b)| match &b.kind {
            MdBlockKind::Heading { level, anchor, .. } => Some((i, *level, anchor.as_str(), parse::words(&b.inlines))),
            _ => None,
        })
        .collect()
    }
}

/// Written HTML with known elements and harmless attributes only, and whether something was left out.
/// `picture` gives the picture for an address as a `data:` address, or nothing.
pub fn harmless(html: &str, picture: &mut dyn FnMut(&str) -> Option<String>) -> (String, bool) {
    let mut c = safe::Cleaner::default();
    let floor = c.depth();
    let mut out = c.put(html, floor, picture);
    out += &c.close(floor);
    (out, c.removed)
}
