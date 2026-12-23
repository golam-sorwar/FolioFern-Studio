//! A selected part of a document as a document of its own.
//!
//! What isn't selected becomes empty lines, so that every place that is left keeps its line. Front matter, notes
//! and addresses of links stay, because the part may need them.
use super::{source::Offsets, Document};
use ff_core::{MdBlockKind as Block, MdInlineKind as Inline, MdRange, OffsetUnit, Result};

const ENDS: [char; 2] = ['\r', '\n'];

impl Document {
    /// The part between two places, counted in UTF-16 units as the page does.
    pub fn part(&self, [from, to]: [u32; 2]) -> Result<Self> {
        let text = self.text();
        let o = Offsets::new(text);
        let place = |n: u32| o.to_byte(n as usize, OffsetUnit::Utf16);
        let (from, to) = self.rounded(place(from.min(to)), place(from.max(to)));
        let mut kept: Vec<MdRange> = vec![];
        for b in &self.tree.blocks {
            if matches!(b.kind, Block::FrontMatter { .. } | Block::Footnote { .. }) {
                kept.push(b.range);
            }
        }
        kept.extend(self.tree.definitions.iter().map(|d| d.range));
        kept.sort_by_key(|r| r.start);
        let mut out = String::with_capacity(text.len());
        let mut at = 0;
        let blank = |out: &mut String, s: &str| out.extend(s.chars().filter(|c| ENDS.contains(c)));
        for r in kept {
            let (a, z) = (r.start as usize, r.end as usize);
            // What was selected with its surroundings is there already.
            if a < at || a < to && z > from {
                continue;
            }
            if a >= to && at < to {
                self.lift(&mut out, at, from, to);
                at = to;
            }
            blank(&mut out, &text[at..a]);
            out += &text[a..z];
            at = z;
        }
        if at < to {
            self.lift(&mut out, at, from, to);
            at = to;
        }
        blank(&mut out, &text[at..]);
        Self::open(out.as_bytes(), self.extensions.clone())
    }
    /// Writes the selected text without the indentation of its first line, which would mean something else alone.
    fn lift(&self, out: &mut String, at: usize, from: usize, to: usize) {
        let text = self.text();
        let from = from.max(at);
        out.extend(text[at..from].chars().filter(|c| ENDS.contains(c)));
        let room = |l: &str| l.len() - l.trim_start_matches([' ', '\t']).len();
        let part = &text[from..to];
        let first = room(part);
        for l in part.split_inclusive(ENDS) {
            *out += &l[room(l).min(first)..];
        }
    }
    /// Reaches out so that nothing is cut that has no meaning in pieces: code, tables, formulas and marked words.
    /// More than one line is taken with whole lines, because their beginnings say what they are.
    fn rounded(&self, mut from: usize, mut to: usize) -> (usize, usize) {
        let text = self.text();
        // Room around the words says nothing.
        let inner = &text[from..to];
        from += inner.len() - inner.trim_start().len();
        to = from.max(from + inner.trim().len());
        if from == to {
            return (from, to);
        }
        let cut = |r: MdRange, from: usize, to: usize| {
            let (a, z) = (r.start as usize, r.end as usize);
            a < to && z > from && (a < from || z > to)
        };
        // Each step reaches the ends of one more part, and parts lie inside each other only a few levels deep.
        loop {
            let old = (from, to);
            if text[from..to].contains(ENDS) {
                from = text[..from].rfind(ENDS).map_or(0, |i| i + 1);
                to = text[to..].find(ENDS).map_or(text.len(), |i| to + i);
            }
            for b in &self.tree.blocks {
                let whole = matches!(
                    b.kind,
                    Block::Code { .. }
                        | Block::Extension { .. }
                        | Block::Maths { .. }
                        | Block::Table { .. }
                        | Block::Html
                );
                if whole && cut(b.range, from, to) {
                    (from, to) = (from.min(b.range.start as usize), to.max(b.range.end as usize));
                }
                for n in &b.inlines {
                    if !matches!(n.kind, Inline::Text | Inline::SoftBreak | Inline::HardBreak) && cut(n.range, from, to)
                    {
                        (from, to) = (from.min(n.range.start as usize), to.max(n.range.end as usize));
                    }
                }
            }
            if old == (from, to) {
                return (from, to.min(text.len()));
            }
        }
    }
}
