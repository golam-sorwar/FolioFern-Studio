//! Changes of the source: what a command writes, making a change, and taking it back.
//!
//! A command writes signs around words or at the start of lines and touches nothing else. A change with
//! several parts is made, taken back and repeated as one.
use super::{source::Offsets, Document};
use ff_core::{
    FfError, MdBlockKind as Block, MdChange, MdCommand, MdEdit, MdInlineKind as Kind, MdMetaFormat, MdRange, MdTree,
    OffsetUnit, Result,
};
use std::collections::HashMap;

const EDITS: usize = 200_000;

/// The text after some edits, and the edits that lead back.
fn made(text: &str, edits: &[MdEdit]) -> Result<(String, Vec<MdEdit>)> {
    if edits.len() > EDITS {
        return Err(FfError::invalid("this change has too many parts"));
    }
    let mut out = String::with_capacity(text.len() + 64);
    let mut back = vec![];
    let mut at = 0;
    for e in edits {
        let r = e.range.at();
        if r.start < at || r.end < r.start || r.end > text.len() {
            return Err(FfError::invalid(
                "the parts of a change overlap or lie outside of the text",
            ));
        }
        if !text.is_char_boundary(r.start) || !text.is_char_boundary(r.end) {
            return Err(FfError::invalid("a change may not divide a letter"));
        }
        out += &text[at..r.start];
        let from = out.len();
        out += &e.text;
        back.push(MdEdit {
            range: MdRange::new(from, out.len()),
            text: text[r.clone()].to_owned(),
        });
        at = r.end;
    }
    out += &text[at..];
    Ok((out, back))
}
/// Where a place is after some edits. One inside an edit moves to its start or end.
fn moved(at: u32, edits: &[MdEdit], after: bool) -> u32 {
    let mut by = 0i64;
    for e in edits {
        let (s, z, n) = (e.range.start, e.range.end, e.text.len() as i64);
        if at > z || at == z && (s < z || after) {
            by += n - (z - s) as i64;
        } else if at > s {
            return (s as i64 + by + if after { n } else { 0 }) as u32;
        } else {
            break;
        }
    }
    (at as i64 + by) as u32
}

/// What a change did to a document.
#[derive(Debug, Clone, PartialEq)]
pub struct Applied {
    /// Takes the change back.
    pub back: MdChange,
    /// Identifiers of the blocks that are new or have another text or kind. Only these are drawn again.
    pub touched: Vec<u32>,
}

impl Document {
    /// Makes a change whose places are bytes. Everything outside of its ranges keeps its bytes.
    pub fn apply(&mut self, c: &MdChange) -> Result<Applied> {
        let (text, back) = made(self.text(), &c.edits)?;
        let old_text = self.text().to_owned();
        self.source.put(text)?;
        let mut tree = super::parse::tree(self.source.text(), &self.extensions);
        let touched = keep_names(
            &self.tree,
            &mut tree,
            &c.edits,
            &old_text,
            self.source.text(),
            &mut self.last,
        );
        self.tree = tree;
        Ok(Applied {
            back: MdChange {
                edits: back,
                selection: MdRange::default(),
            },
            touched,
        })
    }
    /// What a command writes for a selection, both counted in bytes. No edits when it has nothing to do.
    pub fn command(&self, at: MdRange, c: &MdCommand) -> Result<MdChange> {
        let o = Offsets::new(self.text());
        let at = MdRange::new(o.whole(at.start as usize), o.whole(at.end as usize));
        let edits = match c {
            MdCommand::Strong => self.wrapped(at, "**", |k| *k == Kind::Strong),
            MdCommand::Emphasis => self.wrapped(at, "*", |k| *k == Kind::Emphasis),
            MdCommand::Strike => self.wrapped(at, "~~", |k| *k == Kind::Strike),
            MdCommand::Highlight => self.wrapped(at, "==", |k| *k == Kind::Highlight),
            MdCommand::Code => self.code_marks(at),
            MdCommand::Link { to } => return self.linked(at, to),
            MdCommand::Heading { level } => self.heading(at, *level, &o)?,
            MdCommand::Bullets => self.listed(at, &o, "- ", false),
            MdCommand::Numbers => self.listed(at, &o, "1. ", true),
            MdCommand::Tasks => self.listed(at, &o, "- [ ] ", false),
            MdCommand::Quote => self.quoted(at, &o),
            MdCommand::ToggleTask => self.ticked(at),
            MdCommand::Meta { key, value } => self.meta(key, value)?,
        };
        let empty = at.is_empty();
        let mut selection = MdRange {
            start: moved(at.start, &edits, true),
            end: moved(at.end, &edits, empty),
        };
        // Between two signs that were put around nothing.
        if let [a, b] = &edits[..] {
            if empty && a.range == b.range && a.range.is_empty() {
                let p = a.range.start + a.text.len() as u32;
                selection = MdRange { start: p, end: p };
            }
        }
        selection.end = selection.end.max(selection.start);
        Ok(MdChange { edits, selection })
    }
    /// The same with places in another unit, for the page.
    pub fn command_in(&self, unit: OffsetUnit, at: MdRange, c: &MdCommand) -> Result<MdChange> {
        let o = Offsets::new(self.text());
        let r = MdRange::new(o.to_byte(at.start as usize, unit), o.to_byte(at.end as usize, unit));
        let mut change = self.command(r, c)?;
        let (text, _) = made(self.text(), &change.edits)?;
        let after = Offsets::new(&text);
        let turn =
            |o: &Offsets, r: MdRange| MdRange::new(o.of_byte(r.start as usize, unit), o.of_byte(r.end as usize, unit));
        change.selection = turn(&after, change.selection);
        change.edits.iter_mut().for_each(|e| e.range = turn(&o, e.range));
        Ok(change)
    }

    /// The stretches of each line-holding block that a selection covers, without room at their ends.
    fn stretches(&self, at: MdRange) -> Vec<MdRange> {
        let text = self.text();
        if at.is_empty() {
            return vec![at];
        }
        let mut out = vec![];
        for b in &self.tree.blocks {
            let holds = matches!(
                b.kind,
                Block::Heading { .. }
                    | Block::Paragraph
                    | Block::Cell { .. }
                    | Block::Term
                    | Block::Figure { .. }
                    | Block::Caption { .. }
            );
            if !holds || !b.content.meets(at) {
                continue;
            }
            let (s, e) = (
                at.start.max(b.content.start) as usize,
                at.end.min(b.content.end) as usize,
            );
            let part = &text[s..e];
            let s = s + part.len() - part.trim_start().len();
            let e = s + text[s..e.max(s)].trim_end().len();
            if e > s {
                out.push(MdRange::new(s, e));
            }
        }
        out
    }
    fn wrapped(&self, at: MdRange, sign: &str, is: impl Fn(&Kind) -> bool) -> Vec<MdEdit> {
        let text = self.text();
        let n = sign.len();
        let mut out: Vec<MdEdit> = vec![];
        let drop = |a: usize, b: usize| MdEdit {
            range: MdRange::new(a, b),
            text: String::new(),
        };
        let put = |a: usize| MdEdit {
            range: MdRange::new(a, a),
            text: sign.to_owned(),
        };
        // The smallest formatting of this kind around a stretch.
        let around = |r: MdRange| {
            let all = self.tree.blocks.iter().filter(|b| b.range.holds(r));
            let own = all.flat_map(|b| &b.inlines).filter(|i| is(&i.kind) && i.range.holds(r));
            own.map(|i| i.range).min_by_key(|i| i.end - i.start)
        };
        let parts = self.stretches(at);
        let found: Vec<Option<MdRange>> = parts.iter().map(|r| around(*r)).collect();
        if !parts.is_empty() && found.iter().all(Option::is_some) {
            for f in found.into_iter().flatten() {
                let (s, e) = (f.start as usize, f.end as usize);
                if !out.iter().any(|x| x.range.start as usize == s) {
                    out.extend([drop(s, s + n), drop(e - n, e)]);
                }
            }
        } else {
            for (r, f) in parts.iter().zip(&found) {
                if f.is_some() {
                    continue;
                }
                let (mut s, mut e) = (r.start as usize, r.end as usize);
                // Formatting that is cut by the selection is taken in as a whole.
                for i in self
                    .tree
                    .blocks
                    .iter()
                    .filter(|b| b.range.holds(*r))
                    .flat_map(|b| &b.inlines)
                {
                    let (a, z) = (i.range.start as usize, i.range.end as usize);
                    let solid = !matches!(i.kind, Kind::Text | Kind::SoftBreak | Kind::HardBreak);
                    if solid && a < e && s < z && !(s <= a && z <= e) && !(a <= s && e <= z && inside(i, *r, text)) {
                        (s, e) = (s.min(a), e.max(z));
                    }
                }
                // The same formatting further inside is no longer needed.
                let whole = MdRange::new(s, e);
                let mut edits = vec![put(s)];
                for i in self
                    .tree
                    .blocks
                    .iter()
                    .filter(|b| b.range.holds(*r))
                    .flat_map(|b| &b.inlines)
                {
                    if is(&i.kind) && whole.holds(i.range) {
                        let (a, z) = (i.range.start as usize, i.range.end as usize);
                        edits.extend([drop(a, a + n), drop(z - n, z)]);
                    }
                }
                edits.push(put(e));
                edits.sort_by_key(|e| (e.range.start, e.range.end));
                // A sign that would be put where the same one goes stays.
                for e in edits {
                    match out.last_mut() {
                        Some(l)
                            if l.range.end == e.range.start
                                && l.text.is_empty() != e.text.is_empty()
                                && !l.range.is_empty() | !e.range.is_empty() =>
                        {
                            out.pop();
                        }
                        _ => out.push(e),
                    }
                }
            }
        }
        out.sort_by_key(|e| (e.range.start, e.range.end));
        out
    }
    fn code_marks(&self, at: MdRange) -> Vec<MdEdit> {
        let text = self.text();
        let mut out = vec![];
        for r in self.stretches(at) {
            let own = self
                .tree
                .blocks
                .iter()
                .filter(|b| b.range.holds(r))
                .flat_map(|b| &b.inlines);
            let own = own
                .filter(|i| i.kind == Kind::Code && i.range.holds(r))
                .map(|i| i.range)
                .next();
            if let Some(o) = own {
                let s = &text[o.at()];
                let n = s.len() - s.trim_start_matches('`').len();
                let inner = &s[n..s.len() - n];
                let pad = (inner.starts_with(' ') && inner.ends_with(' ') && !inner.trim().is_empty()) as usize;
                let (a, z, n) = (o.start as usize, o.end as usize, n + pad);
                out.push(MdEdit {
                    range: MdRange::new(a, a + n),
                    text: String::new(),
                });
                out.push(MdEdit {
                    range: MdRange::new(z - n, z),
                    text: String::new(),
                });
                continue;
            }
            let part = &text[r.at()];
            // More marks than any run inside.
            let longest = part.split(|c| c != '`').map(str::len).max().unwrap_or(0);
            let marks = "`".repeat(if longest == 0 { 1 } else { longest + 1 });
            let pad = if part.starts_with('`') || part.ends_with('`') {
                " "
            } else {
                ""
            };
            let put = |a: u32, t: String| MdEdit {
                range: MdRange { start: a, end: a },
                text: t,
            };
            out.push(put(r.start, format!("{marks}{pad}")));
            out.push(put(r.end, format!("{pad}{marks}")));
        }
        out
    }
    fn linked(&self, at: MdRange, to: &str) -> Result<MdChange> {
        if to.contains(['\n', '\r']) || to.len() > 8000 {
            return Err(FfError::invalid("the address of a link stands on one line"));
        }
        let text = self.text();
        let r = self.stretches(at).first().copied().unwrap_or(at);
        let odd = to.contains([' ', '(', ')', '<', '>']) || to.is_empty();
        let to = if odd {
            format!("<{}>", to.replace('<', "%3C").replace('>', "%3E"))
        } else {
            to.to_owned()
        };
        let mut links = self
            .tree
            .blocks
            .iter()
            .filter(|b| b.range.holds(r))
            .flat_map(|b| &b.inlines);
        let own = links.rfind(|i| matches!(i.kind, Kind::Link { .. }) && i.range.holds(r));
        if let Some(i) = own {
            // Only the address of a link that is written out can be replaced.
            let s = &text[i.range.at()];
            let words = s.rfind("](").filter(|_| s.ends_with(')'));
            let Some(p) = words else {
                return Err(FfError::invalid(
                    "this link takes its address from another place in the document",
                ));
            };
            let start = i.range.start as usize + p + 2;
            let old = &text[start..i.range.end as usize - 1];
            let len = match old.strip_prefix('<').and_then(|o| o.find('>')) {
                Some(e) => e + 2,
                None => old.find(char::is_whitespace).unwrap_or(old.len()),
            };
            let edits = vec![MdEdit {
                range: MdRange::new(start, start + len),
                text: to,
            }];
            let selection = MdRange {
                start: moved(at.start, &edits, false),
                end: moved(at.end, &edits, false),
            };
            return Ok(MdChange { edits, selection });
        }
        if r.is_empty() {
            let selection = MdRange {
                start: r.start + 1,
                end: r.start + 1,
            };
            return Ok(MdChange {
                edits: vec![MdEdit {
                    range: r,
                    text: format!("[]({to})"),
                }],
                selection,
            });
        }
        let put = |a: u32, t: String| MdEdit {
            range: MdRange { start: a, end: a },
            text: t,
        };
        Ok(MdChange {
            edits: vec![put(r.start, "[".into()), put(r.end, format!("]({to})"))],
            selection: MdRange {
                start: r.start + 1,
                end: r.end + 1,
            },
        })
    }
    fn heading(&self, at: MdRange, level: u8, o: &Offsets) -> Result<Vec<MdEdit>> {
        if level > 6 {
            return Err(FfError::invalid("a heading has a level from 1 to 6"));
        }
        let text = self.text();
        let want = if level == 0 {
            String::new()
        } else {
            "#".repeat(level as usize) + " "
        };
        let touches = |r: MdRange| r.start <= at.end && at.start <= r.end;
        let mut out = vec![];
        for b in self.tree.blocks.iter().filter(|b| touches(b.range)) {
            match &b.kind {
                Block::Heading {
                    setext: true,
                    level: old,
                    ..
                } => {
                    let (s, e) = (b.content.end as usize, b.range.end as usize);
                    if level == *old {
                        continue;
                    }
                    if (1..=2).contains(&level) {
                        // The line below keeps its length.
                        let line = o.span(o.line(e)).0.max(s);
                        let sign = if level == 1 { "=" } else { "-" };
                        let bar = &text[line..e];
                        let lead = bar.len() - bar.trim_start_matches([' ', '>', '\t']).len();
                        out.push(MdEdit {
                            range: MdRange::new(line + lead, e),
                            text: sign.repeat(e - line - lead),
                        });
                        continue;
                    }
                    if text[b.content.at()].contains(['\n', '\r']) && level > 0 {
                        return Err(FfError::invalid("a heading of this level stands on one line"));
                    }
                    let start = b.range.start as usize;
                    out.push(MdEdit {
                        range: MdRange::new(start, start),
                        text: want.clone(),
                    });
                    out.push(MdEdit {
                        range: MdRange::new(s, e),
                        text: String::new(),
                    });
                }
                Block::Heading { .. } => {
                    let s = b.range.start as usize;
                    let t = &text[b.range.at()];
                    let rest = t.trim_start_matches('#');
                    let mut marks = t.len() - rest.len();
                    if level == 0 {
                        marks += rest.len() - rest.trim_start_matches([' ', '\t']).len();
                        out.push(MdEdit {
                            range: MdRange::new(s, s + marks),
                            text: String::new(),
                        });
                    } else if level as usize != marks {
                        out.push(MdEdit {
                            range: MdRange::new(s, s + marks),
                            text: "#".repeat(level as usize),
                        });
                    }
                }
                Block::Paragraph | Block::Figure { .. } if level > 0 => {
                    let start = b.range.start as usize;
                    out.push(MdEdit {
                        range: MdRange::new(start, start),
                        text: want.clone(),
                    });
                    // Its other lines would fall out of the heading, so they join the first one.
                    if b.inlines.iter().any(|i| i.kind == Kind::HardBreak) {
                        return Err(FfError::invalid(
                            "a heading stands on one line, and this paragraph has line breaks",
                        ));
                    }
                    for l in o.line(start)..o.line(b.content.end as usize) {
                        let (from, to) = o.span(l);
                        let next = o.span(l + 1);
                        let line = &text[next.0..next.1];
                        let lead = line.len() - line.trim_start_matches([' ', '\t', '>']).len();
                        let end = from + text[from..to].trim_end().len();
                        out.push(MdEdit {
                            range: MdRange::new(end, next.0 + lead),
                            text: " ".into(),
                        });
                    }
                }
                _ => {}
            }
        }
        out.retain(|e| !e.range.is_empty() || !e.text.is_empty());
        Ok(out)
    }
    /// Lines a selection touches, without empty ones unless there is no other.
    fn lines(&self, at: MdRange, o: &Offsets) -> Vec<(usize, usize)> {
        let last = o
            .line((at.end as usize).max(at.start as usize + 1) - 1)
            .max(o.line(at.start as usize));
        let all: Vec<_> = (o.line(at.start as usize)..=last).map(|l| o.span(l)).collect();
        let full: Vec<_> = all
            .iter()
            .copied()
            .filter(|l| !self.text()[l.0..l.1].trim().is_empty())
            .collect();
        if full.is_empty() {
            all.into_iter().take(1).collect()
        } else {
            full
        }
    }
    fn listed(&self, at: MdRange, o: &Offsets, sign: &str, numbers: bool) -> Vec<MdEdit> {
        let text = self.text();
        let tasks = sign.contains('[');
        // The sign a line has now: where it starts, how long it is and what it is.
        let read = |(a, b): (usize, usize)| {
            let l = &text[a..b];
            let lead = l.len() - l.trim_start_matches([' ', '\t', '>']).len();
            let s = &l[lead..];
            let digits = s.len() - s.trim_start_matches(|c: char| c.is_ascii_digit()).len();
            let mark = if (1..=9).contains(&digits) && s[digits..].starts_with(['.', ')']) {
                digits + 1
            } else if digits == 0 && s.starts_with(['-', '+', '*']) {
                1
            } else {
                0
            };
            let mut len = if mark > 0 && s[mark..].starts_with([' ', '\t']) {
                mark + 1
            } else {
                0
            };
            let ordered = len > 0 && digits > 0;
            let task = len > 0 && ["[ ] ", "[x] ", "[X] "].iter().any(|t| s[len..].starts_with(t));
            if task {
                len += 4;
            }
            (a + lead, len, ordered, task)
        };
        let lines: Vec<_> = self.lines(at, o).into_iter().map(read).collect();
        let is = |l: &(usize, usize, bool, bool)| l.1 > 0 && l.2 == numbers && l.3 == tasks;
        let off = lines.iter().all(is);
        let mut n = 0;
        let mut out = vec![];
        for l in &lines {
            n += 1;
            let (range, old) = (MdRange::new(l.0, l.0 + l.1), &text[l.0..l.0 + l.1]);
            let new = if off {
                String::new()
            } else if numbers {
                format!("{n}. ")
            } else if is(l) {
                continue;
            } else {
                sign.to_owned()
            };
            if new != old {
                out.push(MdEdit { range, text: new });
            }
        }
        out
    }
    fn quoted(&self, at: MdRange, o: &Offsets) -> Vec<MdEdit> {
        let text = self.text();
        let last = o
            .line((at.end as usize).max(at.start as usize + 1) - 1)
            .max(o.line(at.start as usize));
        let lines: Vec<_> = (o.line(at.start as usize)..=last).map(|l| o.span(l)).collect();
        let sign = |l: &(usize, usize)| {
            let s = &text[l.0..l.1];
            let lead = s.len() - s.trim_start_matches(' ').len();
            let room = s[lead..].strip_prefix('>').map(|r| r.starts_with(' ') as usize);
            (lead < 4)
                .then_some(room?)
                .map(|r| MdRange::new(l.0 + lead, l.0 + lead + 1 + r))
        };
        let signs: Vec<_> = lines.iter().map(sign).collect();
        if signs.iter().all(Option::is_some) {
            let drop = |range| MdEdit {
                range,
                text: String::new(),
            };
            return signs.into_iter().flatten().map(drop).collect();
        }
        let put = |l: &(usize, usize)| MdEdit {
            range: MdRange::new(l.0, l.0),
            text: if l.0 == l.1 { ">".into() } else { "> ".into() },
        };
        lines.iter().map(put).collect()
    }
    fn ticked(&self, at: MdRange) -> Vec<MdEdit> {
        let touches = |r: MdRange| r.start <= at.end && at.start <= r.end;
        let mut found: Vec<(MdRange, bool)> = vec![];
        let blocks = &self.tree.blocks;
        for (i, b) in blocks.iter().enumerate().filter(|b| touches(b.1.range)) {
            let Block::Item {
                task: Some(on),
                tick: Some(t),
                ..
            } = b.kind
            else {
                continue;
            };
            // Its own words, not those of the items inside it.
            let own = blocks[i + 1..b.next as usize]
                .iter()
                .find(|c| matches!(c.kind, Block::List { .. }));
            let r = MdRange {
                start: b.range.start,
                end: own.map_or(b.range.end, |o| o.range.start.saturating_sub(1)),
            };
            if touches(r) {
                found.push((t, on));
            }
        }
        let on = found.iter().any(|f| !f.1);
        let change = |(t, now): (MdRange, bool)| {
            let inner = MdRange {
                start: t.start + 1,
                end: t.end - 1,
            };
            (now != on).then(|| MdEdit {
                range: inner,
                text: if on { "x" } else { " " }.into(),
            })
        };
        found.into_iter().filter_map(change).collect()
    }
    fn meta(&self, key: &str, value: &str) -> Result<Vec<MdEdit>> {
        let fine = !key.is_empty()
            && key.len() < 200
            && key.chars().all(|c| c.is_alphanumeric() || matches!(c, '-' | '_' | '.'));
        if !fine || value.contains(['\n', '\r', '\0']) {
            return Err(FfError::invalid("a name of letters and a value on one line are needed"));
        }
        let end = self.source.line_end();
        let own = self.tree.blocks.first().and_then(|b| match b.kind {
            Block::FrontMatter { format } => Some((format, b.content)),
            _ => None,
        });
        let format = own.map_or(MdMetaFormat::Yaml, |o| o.0);
        let old = self.tree.meta.iter().find(|m| m.key == key);
        let before = old.map(|m| self.text()[m.value.at()].to_owned()).unwrap_or_default();
        // A value that would mean something else stands in quotes, and one that did still does.
        let list = value.starts_with('[') && value.ends_with(']');
        let word = |w: &str| matches!(w, "true" | "false" | "null" | "yes" | "no" | "on" | "off" | "~" | "");
        let number = value.parse::<f64>().is_ok();
        let odd = !list
            && (word(&value.to_ascii_lowercase())
                || value.trim() != value
                || value.contains(": ")
                || value.contains(" #")
                || value.ends_with(':')
                || value.starts_with(|c: char| "&*!|>'\"%@`{}[],#?:-".contains(c)));
        let bare = format == MdMetaFormat::Yaml && !odd && !before.starts_with(['"', '\''])
            || number && !before.starts_with('"')
            || list;
        let written = if bare {
            value.to_owned()
        } else {
            format!("\"{}\"", value.replace('\\', "\\\\").replace('"', "\\\""))
        };
        if let Some(m) = old {
            if !m.simple {
                return Err(FfError::invalid("this entry has several lines; edit it in the source"));
            }
            let pad = if m.value.is_empty() && !self.text()[..m.value.start as usize].ends_with(' ') {
                " "
            } else {
                ""
            };
            return Ok(if before == written {
                vec![]
            } else {
                vec![MdEdit {
                    range: m.value,
                    text: format!("{pad}{written}"),
                }]
            });
        }
        let line = match format {
            MdMetaFormat::Yaml => format!("{key}: {written}{end}"),
            MdMetaFormat::Toml => format!("{key} = {written}{end}"),
        };
        Ok(match own {
            // Entries of a TOML table come last, so a new one goes first there.
            Some((MdMetaFormat::Toml, c)) => vec![MdEdit {
                range: MdRange {
                    start: c.start,
                    end: c.start,
                },
                text: line,
            }],
            Some((_, c)) => vec![MdEdit {
                range: MdRange {
                    start: c.end,
                    end: c.end,
                },
                text: line,
            }],
            None => vec![MdEdit {
                range: MdRange::default(),
                text: format!("---{end}{line}---{end}{end}"),
            }],
        })
    }
}
/// Whether a stretch lies between the marks of a part.
fn inside(i: &ff_core::MdInline, r: MdRange, text: &str) -> bool {
    let s = &text[i.range.at()];
    let n = match i.kind {
        Kind::Emphasis | Kind::Raised | Kind::Lowered => 1,
        Kind::Strong | Kind::Highlight => 2,
        Kind::Strike => s.len() - s.trim_start_matches('~').len(),
        Kind::Link { .. } => {
            let words = s.rfind("](").or_else(|| s.rfind("][")).unwrap_or(0);
            return s.starts_with('[') && r.start > i.range.start && r.end as usize <= i.range.start as usize + words;
        }
        _ => return false,
    } as u32;
    r.start >= i.range.start + n && r.end + n <= i.range.end
}

/// Gives blocks the identifiers they had. Returns those that are new or have changed.
fn keep_names(old: &MdTree, new: &mut MdTree, edits: &[MdEdit], before: &str, after: &str, last: &mut u32) -> Vec<u32> {
    use std::mem::{discriminant, Discriminant};
    type Old = (u32, u32, usize, bool);
    let mut at: HashMap<(u32, Discriminant<Block>), Vec<Old>> = HashMap::new();
    let mut anywhere: HashMap<u32, Vec<(u32, Discriminant<Block>)>> = HashMap::new();
    for (i, b) in old.blocks.iter().enumerate() {
        let start = moved(b.range.start, edits, false);
        let key = (start, discriminant(&b.kind));
        at.entry(key)
            .or_default()
            .push((b.id, moved(b.range.end, edits, true), i, false));
        anywhere.entry(start).or_default().push(key);
    }
    let mut touched = vec![];
    for b in &mut new.blocks {
        let kind = discriminant(&b.kind);
        // Edits at the very start may have moved it by the signs that were added.
        let mut take = |key: &(u32, Discriminant<Block>)| {
            let list = at.get_mut(key)?;
            let exact = list.iter().position(|o| !o.3 && o.1 == b.range.end);
            let i = exact.or_else(|| list.iter().position(|o| !o.3))?;
            list[i].3 = true;
            Some((list[i].0, list[i].2))
        };
        let found = take(&(b.range.start, kind)).or_else(|| {
            let keys = anywhere.get(&b.range.start)?.clone();
            keys.iter().find_map(&mut take)
        });
        match found {
            Some((id, i)) => {
                b.id = id;
                let o = &old.blocks[i];
                if o.kind != b.kind && !matches!(b.kind, Block::Item { .. })
                    || before.get(o.range.at()) != after.get(b.range.at())
                {
                    touched.push(id);
                }
            }
            None => {
                *last += 1;
                b.id = *last;
                touched.push(b.id);
            }
        }
    }
    touched
}

/// Changes that can be taken back and made again, each as a whole.
#[derive(Debug, Clone, Default)]
pub struct History {
    done: Vec<MdChange>,
    undone: Vec<MdChange>,
    size: usize,
}
impl History {
    /// Text that is remembered at most.
    const MOST: usize = 128 << 20;

    pub fn make(&mut self, d: &mut Document, c: &MdChange) -> Result<Applied> {
        let a = d.apply(c)?;
        self.size += weight(&a.back);
        self.done.push(a.back.clone());
        self.undone.clear();
        while self.size > Self::MOST && self.done.len() > 1 {
            self.size = self.size.saturating_sub(weight(&self.done.remove(0)));
        }
        Ok(a)
    }
    pub fn undo(&mut self, d: &mut Document) -> Result<Option<Applied>> {
        let Some(c) = self.done.last() else { return Ok(None) };
        let a = d.apply(c)?;
        self.size = self.size.saturating_sub(weight(c));
        self.done.pop();
        self.undone.push(a.back.clone());
        Ok(Some(a))
    }
    pub fn redo(&mut self, d: &mut Document) -> Result<Option<Applied>> {
        let Some(c) = self.undone.last() else { return Ok(None) };
        let a = d.apply(c)?;
        self.undone.pop();
        self.size += weight(&a.back);
        self.done.push(a.back.clone());
        Ok(Some(a))
    }
}
fn weight(c: &MdChange) -> usize {
    c.edits.iter().map(|e| e.text.len() + 32).sum()
}
/// Several changes, each counted after the one before it, as a single one.
pub fn together(text: &str, steps: &[MdChange]) -> Result<MdChange> {
    let mut now = text.to_owned();
    for s in steps {
        now = made(&now, &s.edits)?.0;
    }
    Ok(MdChange {
        edits: difference(text, &now),
        selection: steps.last().map(|s| s.selection).unwrap_or_default(),
    })
}
/// The stretches of whole lines in which two texts differ, each reduced to the letters that do.
pub fn difference(a: &str, b: &str) -> Vec<MdEdit> {
    let (x, y): (Vec<&str>, Vec<&str>) = (a.split_inclusive('\n').collect(), b.split_inclusive('\n').collect());
    let mut out = vec![];
    let (mut i, mut j, mut at) = (0, 0, 0);
    while i < x.len() || j < y.len() {
        if i < x.len() && j < y.len() && x[i] == y[j] {
            at += x[i].len();
            (i, j) = (i + 1, j + 1);
            continue;
        }
        // The nearest lines that agree again. Empty ones are everywhere, so the next has to agree too.
        let same = |p: usize, q: usize| {
            let words = x.get(p).is_some_and(|l| !l.trim().is_empty());
            x.get(p) == y.get(q) && (words || x.get(p + 1) == y.get(q + 1))
        };
        let near = (1..400).find_map(|d| {
            (0..=d)
                .map(|k| (k, d - k))
                .find(|(p, q)| i + p <= x.len() && j + q <= y.len() && same(i + p, j + q))
        });
        let (p, q) = near.unwrap_or((x.len() - i, y.len() - j));
        let (old, new): (String, String) = (x[i..i + p].concat(), y[j..j + q].concat());
        let head = old
            .char_indices()
            .zip(new.chars())
            .take_while(|(o, n)| o.1 == *n)
            .last()
            .map_or(0, |(o, _)| o.0 + o.1.len_utf8());
        let tail: usize = old[head..]
            .chars()
            .rev()
            .zip(new[head..].chars().rev())
            .take_while(|(o, n)| o == n)
            .map(|(o, _)| o.len_utf8())
            .sum();
        out.push(MdEdit {
            range: MdRange::new(at + head, at + old.len() - tail),
            text: new[head..new.len() - tail].to_owned(),
        });
        at += old.len();
        (i, j) = (i + p, j + q);
    }
    out
}
/// Moves a change over another one that was made to the same text first, such as one from outside.
/// Nothing when both touch the same place, which a person has to decide.
pub fn over(change: &MdChange, first: &[MdEdit]) -> Option<MdChange> {
    let clash = |a: MdRange, b: MdRange| {
        a.meets(b)
            || a.start == b.start
            || a.is_empty() && b.start < a.start && a.start < b.end
            || b.is_empty() && a.start < b.start && b.start < a.end
    };
    let mut c = change.clone();
    for e in &mut c.edits {
        if first.iter().any(|f| clash(e.range, f.range)) {
            return None;
        }
        e.range = MdRange {
            start: moved(e.range.start, first, true),
            end: moved(e.range.end, first, false).max(moved(e.range.start, first, true)),
        };
    }
    c.selection = MdRange::default();
    Some(c)
}
/// Used by tests and by owners of other commands to check a change before it is made.
pub fn preview(text: &str, c: &MdChange) -> Result<String> {
    made(text, &c.edits).map(|m| m.0)
}
