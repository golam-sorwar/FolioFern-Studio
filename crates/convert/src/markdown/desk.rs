//! An open document as the page works with it: contents in parts, so that a long document never travels as
//! a whole, and after a change only what looks different.
use super::{
    code,
    edit::{compose_units, difference, over, Applied, History},
    harmless,
    source::Offsets,
    Document,
};
use crate::builtin::{
    html::unbase64,
    ink::{Ink, Op, Page},
};
use ff_core::{
    FfError, MdBlockKind as Block, MdChange, MdCommand, MdCompared, MdEdit, MdExtensions, MdFrame, MdHeading,
    MdInlineKind as Kind, MdPart, MdPatch, MdPiece, MdRange, MdState, MdStep, MdTree, Result,
};
use std::{collections::HashMap, ops::Range};

/// The largest document that is opened for writing.
pub const LARGEST: usize = 32 << 20;
/// Lists and tables with more parts than this are shown in stretches of as many.
const LONG: usize = 100;
/// New parts that are sent along with a change.
const ALONG: usize = 40;
/// Code beyond this is not coloured.
const COLOURED: usize = 400_000;
const STEPS: usize = 10_000;

/// Where a part stands, in bytes and in the units of the page.
#[derive(Debug, Clone, Copy, PartialEq)]
struct Place {
    /// Its outermost block in the tree.
    at: usize,
    id: u32,
    from: u32,
    count: u32,
    bytes: [usize; 2],
    units: [usize; 2],
}
impl Place {
    fn part(&self) -> MdPart {
        [
            self.id,
            self.from,
            self.count,
            self.units[0] as u32,
            self.units[1] as u32,
        ]
    }
}
fn units(s: &str) -> usize {
    if s.is_ascii() {
        s.len()
    } else {
        s.chars().map(char::len_utf16).sum()
    }
}

pub struct Desk {
    doc: Document,
    history: History,
    places: Vec<Place>,
    version: u32,
    length: usize,
}
impl Desk {
    /// Opens a file and makes the steps again that were made before, counted in bytes.
    pub fn open(bytes: &[u8], steps: &[MdStep], agreed: Option<bool>) -> Result<Self> {
        if bytes.len() > LARGEST {
            return Err(FfError::invalid("documents up to 32 MB can be written here"));
        }
        let mut doc = Document::open(bytes, MdExtensions::default())?;
        if let Some(utf8) = agreed {
            doc.agree(utf8);
        }
        let mut d = Self {
            history: History::default(),
            places: vec![],
            version: 1,
            length: units(doc.text()),
            doc,
        };
        for s in steps {
            match s {
                MdStep::Change { change, before, joined } => {
                    d.history.step(&mut d.doc, change, *before, *joined)?;
                }
                MdStep::Undo => drop(d.history.undo(&mut d.doc)?),
                MdStep::Redo => drop(d.history.redo(&mut d.doc)?),
            }
        }
        d.length = units(d.doc.text());
        let tree = d.doc.tree();
        d.places = places(d.doc.text(), tree, 0..tree.blocks.len(), [0, 0]);
        Ok(d)
    }
    pub fn doc(&self) -> &Document {
        &self.doc
    }
    pub fn text(&self) -> &str {
        self.doc.text()
    }
    pub fn agree(&mut self, utf8: bool) {
        self.doc.agree(utf8);
    }
    pub fn state(&self) -> MdState {
        let ((undo, redo), (words, letters)) = (self.history.can(), self.doc.counts());
        let s = self.doc.source();
        MdState {
            version: self.version,
            length: self.length as u32,
            undo,
            redo,
            words,
            letters,
            encoding: s.encoding(),
            guessed: s.guessed(),
            line_end: s.line_end().into(),
        }
    }
    pub fn frame(&self) -> MdFrame {
        MdFrame {
            state: self.state(),
            parts: self.places.iter().map(Place::part).collect(),
            headings: self.headings(),
            diagnostics: self.diagnostics(),
            meta: self.meta(),
        }
    }
    /// A place in the units of the page. Only the text of one part is counted.
    fn unit(&self, byte: usize) -> usize {
        let i = self.places.partition_point(|p| p.bytes[0] <= byte);
        let (b, u) = i.checked_sub(1).map_or((0, 0), |i| {
            let p = &self.places[i];
            if p.bytes[1] <= byte {
                (p.bytes[1], p.units[1])
            } else {
                (p.bytes[0], p.units[0])
            }
        });
        u + self.text().get(b..byte).map_or(0, units)
    }
    fn byte(&self, unit: usize) -> usize {
        let i = self.places.partition_point(|p| p.units[0] <= unit);
        let (b, u) = i.checked_sub(1).map_or((0, 0), |i| {
            let p = &self.places[i];
            if p.units[1] <= unit {
                (p.bytes[1], p.units[1])
            } else {
                (p.bytes[0], p.units[0])
            }
        });
        let mut left = unit.saturating_sub(u);
        for (i, c) in self.text()[b..].char_indices() {
            // Half of a pair belongs to the letter it starts.
            if left < c.len_utf16() {
                return b + i;
            }
            left -= c.len_utf16();
        }
        self.text().len()
    }
    fn range(&self, r: MdRange) -> MdRange {
        MdRange::new(self.unit(r.start as usize), self.unit(r.end as usize))
    }
    fn bytes(&self, r: MdRange) -> MdRange {
        MdRange::new(self.byte(r.start as usize), self.byte(r.end as usize))
    }
    fn headings(&self) -> Vec<MdHeading> {
        let list = self.doc.headings().into_iter();
        list.map(|(i, level, anchor, words)| {
            let b = &self.doc.tree().blocks[i];
            MdHeading {
                id: b.id,
                level,
                anchor: anchor.into(),
                words: words.chars().take(300).collect(),
                start: self.unit(b.range.start as usize) as u32,
            }
        })
        .collect()
    }
    fn diagnostics(&self) -> Vec<ff_core::MdDiagnostic> {
        let mut all = self.doc.tree().diagnostics.clone();
        all.iter_mut().for_each(|d| d.range = self.range(d.range));
        all
    }
    fn meta(&self) -> Vec<ff_core::MdMeta> {
        let mut all = self.doc.tree().meta.clone();
        for m in &mut all {
            (m.range, m.value) = (self.range(m.range), self.range(m.value));
        }
        all
    }

    pub fn assets(&self) -> Vec<ff_core::MdAsset> {
        let mut all = self.doc.tree().assets.clone();
        all.iter_mut().for_each(|a| a.range = self.range(a.range));
        all
    }
    /// The text or a part of it with other addresses, and the files that charts and maps in it name. Nothing
    /// changes here.
    pub fn printed(&self, list: Vec<(String, String)>, part: Option<[u32; 2]>) -> Result<(String, Vec<String>)> {
        let own = part.map(|p| self.doc.part(p)).transpose()?;
        let doc = own.as_ref().unwrap_or(&self.doc);
        let mut files = vec![];
        for (i, b) in doc.tree().blocks.iter().enumerate() {
            if let Block::Extension { language, .. } = &b.kind {
                for f in super::figure::files(language, &doc.code(i)) {
                    if !files.contains(&f) {
                        files.push(f);
                    }
                }
            }
        }
        let c = doc.command(MdRange::default(), &MdCommand::Addresses { list })?;
        Ok((super::edit::preview(doc.text(), &c)?, files))
    }
    /// How a text from outside differs, when both were made from `base`.
    pub fn compare(&self, theirs: &[u8], base: &[u8]) -> Result<MdCompared> {
        let read = |b: &[u8]| Ok::<_, FfError>(super::source::Source::open(b)?.text().to_owned());
        let (theirs, base) = (read(theirs)?, read(base)?);
        let all = |edits| MdChange {
            edits,
            selection: MdRange::default(),
        };
        let own = difference(&base, self.text());
        let merge = over(&all(difference(&base, &theirs)), &own);
        Ok(MdCompared {
            change: self.told(all(difference(self.text(), &theirs)))?,
            merge: merge.map(|m| self.told(m)).transpose()?,
        })
    }

    /// What a command would write, with places as the page counts them.
    pub fn command(&self, at: MdRange, c: &MdCommand) -> Result<MdChange> {
        let change = self.doc.command(self.bytes(at), c)?;
        self.told(change)
    }
    /// A change counted in bytes, as the page counts it.
    pub(super) fn told(&self, mut c: MdChange) -> Result<MdChange> {
        // The selection stands in the new text, whose stretches between the edits are those of the old one.
        let place = |at: u32| {
            let (mut by, mut own) = (0i64, 0i64);
            for e in &c.edits {
                let start = e.range.start as i64 + by;
                if (at as i64) < start {
                    break;
                }
                let inside = (at as i64 - start) as usize;
                if inside <= e.text.len() {
                    let part = e.text.get(..inside).unwrap_or(&e.text);
                    return (self.unit(e.range.start as usize) as i64 + own + units(part) as i64) as usize;
                }
                by += e.text.len() as i64 - (e.range.end - e.range.start) as i64;
                own += units(&e.text) as i64 - units(&self.text()[e.range.at()]) as i64;
            }
            (self.unit((at as i64 - by).max(0) as usize) as i64 + own).max(0) as usize
        };
        c.selection = MdRange::new(place(c.selection.start), place(c.selection.end));
        c.edits.iter_mut().for_each(|e| e.range = self.range(e.range));
        Ok(c)
    }

    /// Makes steps whose places count as the page does. Gives what changed, what was taken back, and the
    /// steps counted in bytes.
    pub fn steps(&mut self, steps: Vec<MdStep>) -> Result<(MdPatch, Option<MdChange>, Vec<MdStep>)> {
        if steps.len() > STEPS {
            return Err(FfError::invalid("this change has too many parts"));
        }
        let (was, said) = (self.headings_mark(), self.messages_mark());
        let mut region = Region::default();
        let (mut made, mut told, mut redraw, mut headings) = (vec![], None, vec![], false);
        let length = self.length as i64;
        let mut steps = steps.into_iter().peekable();
        while let Some(s) = steps.next() {
            let applied = match s {
                MdStep::Change { change, before, joined } => {
                    let mut now = change;
                    // Letters typed quickly arrive together and are read once.
                    while let Some(MdStep::Change {
                        change: next,
                        joined: true,
                        ..
                    }) = steps.peek()
                    {
                        self.fits(&next.edits, usize::MAX)?;
                        self.fits(&now.edits, self.length)?;
                        let get = |r: Range<usize>| {
                            let (a, z) = (self.byte(r.start), self.byte(r.end));
                            self.text()[a..z.max(a)].encode_utf16().collect()
                        };
                        now = MdChange {
                            edits: compose_units(get, &now.edits, &next.edits),
                            selection: next.selection,
                        };
                        steps.next();
                    }
                    self.fits(&now.edits, self.length)?;
                    // Selections are only given back to the page, so they stay in its units.
                    now.edits.iter_mut().for_each(|e| e.range = self.bytes(e.range));
                    let a = self.history.step(&mut self.doc, &now, before, joined)?;
                    let change = now;
                    made.push(MdStep::Change { change, before, joined });
                    told = None;
                    a
                }
                back => {
                    let undo = back == MdStep::Undo;
                    let Some(edits) = self.history.next(undo).map(|c| c.edits.clone()) else {
                        return Err(FfError::invalid(if undo {
                            "there is nothing to undo"
                        } else {
                            "there is nothing to redo"
                        }));
                    };
                    let edits = edits.into_iter().map(|e| MdEdit {
                        range: self.range(e.range),
                        text: e.text,
                    });
                    let edits: Vec<MdEdit> = edits.collect();
                    let r = if undo {
                        self.history.undo(&mut self.doc)?
                    } else {
                        self.history.redo(&mut self.doc)?
                    };
                    let Some((change, a)) = r else {
                        return Err(FfError::invalid("there is nothing to undo"));
                    };
                    told = Some(MdChange { edits, ..change });
                    made.push(back);
                    a
                }
            };
            redraw.extend_from_slice(&applied.touched);
            headings |= applied.whole;
            self.take_in(&applied, &mut region);
        }
        self.version += 1;
        let tree = self.doc.tree();
        let new = region.from..region.new_end;
        let inside: std::collections::HashSet<u32> = self.places[new.clone()].iter().map(|p| p.id).collect();
        let touched: std::collections::HashSet<u32> = redraw.into_iter().collect();
        let mut redraw = vec![];
        for p in &self.places {
            let whole = p.at..tree.blocks[p.at].next as usize;
            if !touched.is_empty()
                && !inside.contains(&p.id)
                && redraw.last() != Some(&p.id)
                && tree.blocks[whole].iter().any(|b| touched.contains(&b.id))
            {
                redraw.push(p.id);
            }
        }
        let now = self.headings_mark();
        let patch = MdPatch {
            state: self.state(),
            from: region.from as u32,
            gone: (region.old_end - region.from) as u32,
            parts: self.places[new.clone()].iter().map(Place::part).collect(),
            by: (self.length as i64 - length) as i32,
            pieces: self.look(new.start, new.len().min(ALONG)),
            redraw,
            headings: (headings || was != now).then(|| self.headings()),
            diagnostics: (said != self.messages_mark()).then(|| self.diagnostics()),
            meta: self.meta(),
        };
        Ok((patch, told, made))
    }
    fn messages_mark(&self) -> u64 {
        use std::hash::{Hash, Hasher};
        let mut h = std::hash::DefaultHasher::new();
        for d in &self.doc.tree().diagnostics {
            (&d.code, &d.detail, d.range.end - d.range.start).hash(&mut h);
        }
        h.finish()
    }
    /// Tells whether the list of headings is still the same, without their places.
    fn headings_mark(&self) -> u64 {
        use std::hash::{Hash, Hasher};
        let mut h = std::hash::DefaultHasher::new();
        for b in &self.doc.tree().blocks {
            if let Block::Heading { level, anchor, .. } = &b.kind {
                (b.id, level, anchor).hash(&mut h);
                b.inlines.iter().for_each(|n| n.text.hash(&mut h));
            }
        }
        h.finish()
    }
    fn fits(&self, edits: &[MdEdit], length: usize) -> Result<()> {
        let mut last = 0;
        for e in edits {
            if e.range.start < last || e.range.end < e.range.start || e.range.end as usize > length {
                return Err(FfError::invalid(
                    "the parts of a change overlap or lie outside of the text",
                ));
            }
            last = e.range.end;
        }
        Ok(())
    }
    /// Renews the places of what was read again and moves those behind it.
    fn take_in(&mut self, a: &Applied, region: &mut Region) {
        let from = self.places.partition_point(|p| p.at < a.read.start);
        let to = self.places.partition_point(|p| p.at < a.read.start + a.gone);
        let (text, tree) = (self.doc.text(), self.doc.tree());
        let start = from.checked_sub(1).map_or([0, 0], |i| {
            let p = &self.places[i];
            [p.bytes[1], p.units[1]]
        });
        let new = places(text, tree, a.read.clone(), start);
        let count = new.len();
        let (mut bytes, mut length) = (0i64, 0i64);
        for e in &a.back.edits {
            bytes += (e.range.end - e.range.start) as i64 - e.text.len() as i64;
            length += units(&text[e.range.at()]) as i64 - units(&e.text) as i64;
        }
        let on = |v: &mut usize, by: i64| *v = (*v as i64 + by) as usize;
        for p in &mut self.places[to..] {
            on(&mut p.at, a.read.len() as i64 - a.gone as i64);
            p.bytes.iter_mut().for_each(|v| on(v, bytes));
            p.units.iter_mut().for_each(|v| on(v, length));
        }
        on(&mut self.length, length);
        self.places.splice(from..to, new);
        region.add(from, to - from, count);
    }
    /// Contents of some parts.
    pub fn look(&self, from: usize, count: usize) -> Vec<MdPiece> {
        let end = from.saturating_add(count).min(self.places.len());
        let mut names = None;
        self.places[from.min(end)..end]
            .iter()
            .map(|p| self.piece(p, &mut names))
            .collect()
    }
    fn piece(&self, p: &Place, names: &mut Option<HashMap<String, String>>) -> MdPiece {
        let tree = self.doc.tree();
        let top = &tree.blocks[p.at];
        let mut list = vec![p.at];
        if p.count == 0 {
            list.extend(p.at + 1..top.next as usize);
        } else {
            let some = tree.children(Some(p.at)).skip(p.from as usize).take(p.count as usize);
            list.extend(some.flat_map(|c| c..tree.blocks[c].next as usize));
        }
        // Everything but the outermost block stands in one row, so places move by the same amount.
        let by = list.get(1).map_or(0, |f| f - 1);
        let slice = self.text().get(p.bytes[0]..p.bytes[1]).unwrap_or("");
        let counts = (!slice.is_ascii()).then(|| Offsets::new(slice));
        let place = |v: &mut u32| {
            let v0 = (*v as usize).clamp(p.bytes[0], p.bytes[1]) - p.bytes[0];
            let u = counts.as_ref().map_or(v0, |c| c.utf16(v0));
            *v = (p.units[0] + u) as u32;
        };
        let mut out = MdPiece {
            part: p.part(),
            ..Default::default()
        };
        for (k, i) in list.iter().enumerate() {
            let mut b = tree.blocks[*i].clone();
            b.parent = (k > 0).then(|| b.parent.map_or(0, |q| (q as usize).saturating_sub(by) as u32));
            if k > 0 && tree.blocks[*i].parent == Some(p.at as u32) {
                b.parent = Some(0);
            }
            b.next = if k == 0 { list.len() } else { b.next as usize - by } as u32;
            let k = k as u32;
            for n in &mut b.inlines {
                match &mut n.kind {
                    Kind::Image { asset, .. } => {
                        if let Some(a) = tree.assets.get(*asset as usize) {
                            *asset = out.assets.len() as u32;
                            out.assets.push(a.clone());
                        }
                    }
                    Kind::Reference { to } => {
                        let names = names.get_or_insert_with(|| self.doc.names());
                        if let Some(w) = names.get(to) {
                            out.names.push((to.clone(), w.clone()));
                        }
                    }
                    _ => {}
                }
            }
            match &b.kind {
                Block::Html => {
                    let own: String = b.inlines.iter().map(|n| n.text.as_str()).collect();
                    // The page shows pictures itself, after somebody allowed them.
                    let html = harmless(&own, &mut |a| Some(super::safe::quoted(&crate::text::esc(a)))).0;
                    out.html.push((k, html));
                }
                Block::Code { language, .. } if !language.is_empty() => {
                    let own = self.doc.code(*i);
                    if own.len() <= COLOURED {
                        out.hues.push((k, hues(language, &own)));
                    }
                }
                _ => {}
            }
            out.blocks.push(b);
        }
        let mut t = MdTree {
            blocks: std::mem::take(&mut out.blocks),
            assets: std::mem::take(&mut out.assets),
            ..Default::default()
        };
        t.each_offset(place);
        (out.blocks, out.assets) = (t.blocks, t.assets);
        out
    }
}

/// A formula as a page of a PDF, and how much of its height stands below the line, in points.
pub fn formula(f: &ff_core::MdFormula) -> Result<(Vec<u8>, f64)> {
    if f.tex.len() > 20_000 || !(4.0..=200.0).contains(&f.size) {
        return Err(FfError::invalid("this formula is too long to be drawn"));
    }
    let mut ink = Ink::new();
    // Black here; what is dark becomes the colour of the text around it.
    let d = super::maths::draw(&mut ink, &f.tex, f.size as f64, f.display, [0; 3])
        .map_err(|t| FfError::invalid(format!("line {}, column {}: {}", t.line + 1, t.column + 1, t.message)))?;
    // Some slanted letters reach over their own width.
    let side = f.size as f64 * 0.15;
    let page = Page {
        w: d.w + 2.0 * side,
        h: d.h,
        ops: vec![Op::moved(side, 0.0, d.ops)],
    };
    Ok((ink.finish(vec![page])?.0.save()?, d.drop))
}
/// The bytes of a picture that is written into the document.
pub fn embedded(address: &str) -> Result<Vec<u8>> {
    address
        .strip_prefix("data:image/")
        .and_then(|a| a.split_once(','))
        .filter(|(kind, _)| kind.ends_with(";base64"))
        .map(|(_, data)| unbase64(data))
        .ok_or_else(|| FfError::damaged("picture"))
}

/// Parts that were renewed by several changes, seen as one stretch.
#[derive(Default)]
struct Region {
    any: bool,
    from: usize,
    old_end: usize,
    new_end: usize,
}
impl Region {
    /// `gone` parts from `from` on became `count` others.
    fn add(&mut self, from: usize, gone: usize, count: usize) {
        if !self.any {
            *self = Self {
                any: true,
                from,
                old_end: from + gone,
                new_end: from + count,
            };
            return;
        }
        let end = self.new_end.max(from + gone);
        self.old_end += end - self.new_end;
        self.new_end = end + count - gone;
        self.from = self.from.min(from);
    }
}

/// Parts of some outermost blocks. `start` is a place before them, in bytes and units.
fn places(text: &str, tree: &MdTree, blocks: Range<usize>, start: [usize; 2]) -> Vec<Place> {
    let mut out = vec![];
    let [mut byte, mut unit] = start;
    let mut on = |to: usize| {
        unit += text.get(byte..to).map_or(0, units);
        byte = byte.max(to);
        unit
    };
    let mut at = blocks.start;
    while at < blocks.end {
        let b = &tree.blocks[at];
        let long = matches!(b.kind, Block::List { .. } | Block::Table { .. });
        let inside: Vec<usize> = if long {
            tree.children(Some(at)).collect()
        } else {
            vec![]
        };
        let mut put = |from: usize, count: usize, r: MdRange| {
            let bytes = [r.start as usize, r.end as usize];
            let units = [on(bytes[0]), on(bytes[1])];
            out.push(Place {
                at,
                id: b.id,
                from: from as u32,
                count: count as u32,
                bytes,
                units,
            });
        };
        if inside.len() <= LONG {
            put(0, 0, b.range);
        } else {
            for (k, list) in inside.chunks(LONG).enumerate() {
                let range = |i: &usize| tree.blocks[*i].range;
                let (first, last) = (range(&list[0]), range(&list[list.len() - 1]));
                let start = if k == 0 { b.range.start } else { first.start };
                let whole = MdRange {
                    start,
                    end: last.end.max(start),
                };
                put(k * LONG, list.len(), whole);
            }
        }
        at = b.next as usize;
    }
    out
}
fn hues(language: &str, code: &str) -> Vec<[u32; 2]> {
    let lines: Vec<String> = code.split('\n').map(str::to_owned).collect();
    let mut out: Vec<[u32; 2]> = vec![];
    let mut put = |hue: u32, n: usize| match out.last_mut() {
        Some(l) if l[0] == hue => l[1] += n as u32,
        _ if n > 0 => out.push([hue, n as u32]),
        _ => {}
    };
    for (i, l) in code::paint(language, &lines).iter().enumerate() {
        if i > 0 {
            put(0, 1);
        }
        for (h, t) in l {
            put(*h as u32, units(t));
        }
    }
    out
}
