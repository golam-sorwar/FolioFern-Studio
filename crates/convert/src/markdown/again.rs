//! Reads only the part of a document that a change can have an effect on.
//!
//! Blocks at the outermost level start on their own: from the start of one, the text reads the same whatever
//! stands before it. So reading starts a few blocks before a change and stops where a block starts that was
//! there before and lies behind the change. Definitions and notes from elsewhere are given to that part.
//! Whenever something could reach further than that, nothing is done and the whole document is read.
use super::parse;
use ff_core::{MdBlock, MdBlockKind as Block, MdEdit, MdExtensions, MdInlineKind as Kind, MdRange, MdTree};
use std::collections::HashSet;

/// Unchanged blocks that are read again before and behind a change. A line can turn the paragraph before it
/// into a heading or a term, and a term joins the list before it.
const MARGIN: usize = 3;

fn lines(s: &str) -> u32 {
    let b = s.as_bytes();
    let end = |i: usize| b[i] == b'\n' || b[i] == b'\r' && b.get(i + 1) != Some(&b'\n');
    (0..b.len()).filter(|i| end(*i)).count() as u32
}
/// A label as it is compared. Room after the sign of a note does not count.
fn plain(label: &str) -> String {
    let words = label.split_whitespace().collect::<Vec<_>>().join(" ").to_lowercase();
    match words.strip_prefix("^ ") {
        Some(w) => format!("^{w}"),
        None => words,
    }
}
/// What stands in square brackets, which may name something defined elsewhere, and what a colon follows,
/// which may be defined here.
fn named(s: &str) -> [HashSet<String>; 2] {
    let mut out = [HashSet::new(), HashSet::new()];
    let mut open = vec![];
    for (i, c) in s.bytes().enumerate() {
        match c {
            b'[' => {
                open.push(i + 1);
                // More would only make this slow; nothing sensible is nested as deep.
                if open.len() > 64 {
                    open.remove(0);
                }
            }
            b']' => {
                if let Some(from) = open.pop().filter(|f| i - f <= 1000) {
                    let own = s.as_bytes().get(i + 1) == Some(&b':');
                    out[own as usize].insert(plain(&s[from..i]));
                }
            }
            _ => {}
        }
    }
    out
}
fn footnotes(blocks: &[MdBlock]) -> impl Iterator<Item = &str> {
    blocks.iter().filter_map(|b| match &b.kind {
        Block::Footnote { label, .. } => Some(label.as_str()),
        _ => None,
    })
}

/// A part that was read again: which blocks it replaces, and the new ones with places in the new text.
pub(super) struct Part {
    old: std::ops::Range<usize>,
    new: MdTree,
    /// Where it stands in the new text.
    range: MdRange,
    /// How far everything behind it moves.
    by: i64,
    lines: i64,
}

/// Reads the part around some edits. Nothing when the whole document has to be read.
pub(super) fn part(t: &MdTree, before: &str, after: &str, edits: &[MdEdit], x: &MdExtensions) -> Option<Part> {
    let (first, last) = (edits.first()?.range.start, edits.last()?.range.end);
    if t.diagnostics.len() >= parse::MESSAGES || t.blocks.len() * 2 > parse::BLOCKS || after.contains(parse::HIDDEN) {
        return None;
    }
    let tops: Vec<usize> = t.children(None).collect();
    let starts = |s: &str| s.starts_with("---") || s.starts_with("+++");
    let front = tops
        .first()
        .is_some_and(|i| matches!(t.blocks[*i].kind, Block::FrontMatter { .. }));
    let from = tops
        .partition_point(|i| t.blocks[*i].range.end < first)
        .saturating_sub(MARGIN);
    // What follows a definition without an empty line between is read as the rest of its paragraph. Of two with
    // one name only the first is listed, so the text between the blocks tells. A block with others inside can end
    // in a definition itself, so there the end of what is inside counts.
    let hangs = |i: usize| {
        let end = i.checked_sub(1).map_or(0, |k| {
            let above = &t.blocks[tops[k]..tops[i]];
            let inside = above[1..].iter().map(|b| b.range.end).max();
            inside.unwrap_or(above[0].range.end) as usize
        });
        let room = before.get(end..t.blocks[tops[i]].range.start as usize).unwrap_or("");
        let words = room.trim_end();
        !words.is_empty() && lines(&room[words.len()..]) < 2
    };
    let from = (0..=from.min(tops.len().checked_sub(1)?))
        .rev()
        .find(|i| !hangs(*i))
        .unwrap_or(0);
    let from = if front { from.max(1) } else { from };
    let front_end = if front { t.blocks[tops[0]].range.end } else { 0 };
    if tops.len() <= from || front && first <= front_end + 1 || from == 0 && (starts(before) || starts(after)) {
        return None;
    }
    // A line far below can end front matter that nothing ended before.
    if !front && x.front_matter && starts(after) && super::front::find(after).is_some() {
        return None;
    }
    let line = |s: &str, at: usize| s[..at].rfind(['\n', '\r']).map_or(0, |i| i + 1);
    let start = if from == 0 {
        0
    } else {
        let at = t.blocks[tops[from]].range.start as usize;
        let l = line(before, at);
        // An edit in the room before the first block of the part.
        if !before[l..at].trim().is_empty() || (first as usize) < at {
            return None;
        }
        l
    };
    let by = after.len() as i64 - before.len() as i64;
    let moved = |v: u32| (v as i64 + by) as usize;
    let behind = tops.partition_point(|i| t.blocks[*i].range.start <= last);
    let mut more = MARGIN;
    loop {
        // Reads up to `end`, and hopes to meet one of the unchanged blocks before it.
        let end = tops.get(behind + more).map(|i| {
            let at = t.blocks[*i].range.start as usize;
            line(before, at)
        });
        let stop = end.map_or(after.len(), |e| moved(e as u32));
        let src = after.get(start..stop)?;
        let names = names(t, before, src, start, last)?;
        let mut new = parse::piece(&(names.clone() + src), x);
        drop_first(&mut new, names.len() as u32, lines(&names));
        let read: Vec<usize> = new.children(None).collect();
        let met = if end.is_none() {
            Some((tops.len(), read.len()))
        } else {
            let known = &tops[behind + 1..behind + more];
            known.iter().enumerate().find_map(|(k, i)| {
                let at = moved(t.blocks[*i].range.start) - start;
                let j = read
                    .binary_search_by_key(&at, |j| new.blocks[*j].range.start as usize)
                    .ok()?;
                let same = new.blocks[read[j]].range.end as i64 + start as i64 - by == t.blocks[*i].range.end as i64;
                same.then_some((behind + 1 + k, j))
            })
        };
        let Some((old_end, new_end)) = met else {
            more *= 4;
            continue;
        };
        let old = tops[from]..tops.get(old_end).copied().unwrap_or(t.blocks.len());
        let cut = read.get(new_end).copied().unwrap_or(new.blocks.len());
        let to = match tops.get(old_end) {
            Some(i) => line(before, t.blocks[*i].range.start as usize),
            None => before.len(),
        };
        let gone = MdRange::new(start, to);
        let range = MdRange::new(start, moved(to as u32));
        let inside = |r: MdRange| (r.start as usize) < range.end as usize - start;
        new.blocks.truncate(cut);
        for b in &mut new.blocks {
            b.next = b.next.min(cut as u32);
        }
        new.diagnostics.retain(|d| inside(d.range));
        if new.diagnostics.len() + t.diagnostics.len() >= parse::MESSAGES {
            return None;
        }
        let used = new.assets.iter().filter(|a| inside(a.range)).count();
        new.assets.truncate(used);
        new.definitions.retain(|d| inside(d.range));
        // Definitions reach the whole document, so another set of them means reading all of it.
        let own = t.definitions.iter().filter(|d| gone.holds(d.range));
        let list = |d: &ff_core::MdDefinition| (d.label.clone(), d.to.clone(), d.title.clone());
        if !own.map(list).eq(new.definitions.iter().map(list))
            || !footnotes(&t.blocks[old.clone()]).eq(footnotes(&new.blocks))
        {
            return None;
        }
        new.each_offset(|v| *v += start as u32);
        let above = lines(&after[..start]);
        new.diagnostics.iter_mut().for_each(|d| d.line += above);
        let count = lines(&after[range.at()]) as i64 - lines(&before[gone.at()]) as i64;
        return Some(Part {
            old,
            new,
            range,
            by,
            lines: count,
        });
    }
}
/// Everything a part names that is defined outside of it, to be read before the part. A line across the page
/// keeps the two apart.
fn names(t: &MdTree, before: &str, src: &str, start: usize, last: u32) -> Option<String> {
    let mut out = String::new();
    let [used, own] = named(src);
    if used.is_empty() && own.is_empty() {
        return Some(out);
    }
    let outside = |r: MdRange| (r.end as usize) <= start || r.start > last;
    for b in t.blocks.iter().filter(|b| outside(b.range)) {
        if let Block::Footnote { label, .. } = &b.kind {
            let name = plain(&format!("^{label}"));
            if used.contains(&name) || own.contains(&name) {
                out += &format!("[^{label}]: x\n\n");
            }
        }
    }
    for d in t.definitions.iter().filter(|d| outside(d.range)) {
        let label = plain(&d.label);
        let raw = before[d.range.at()].trim_end();
        // The first of two counts, and which one that is shows only in the whole document.
        if own.contains(&label) || used.contains(&label) && raw.contains(['\n', '\r']) {
            return None;
        }
        if used.contains(&label) {
            out += raw;
            out.push('\n');
        }
    }
    Some(if out.is_empty() { out } else { out + "\n***\n\n" })
}
/// Takes the blocks before a place away again.
fn drop_first(t: &mut MdTree, length: u32, lines: u32) {
    if length == 0 {
        return;
    }
    let n = t.blocks.iter().take_while(|b| b.range.start < length).count();
    t.blocks.drain(..n);
    for b in &mut t.blocks {
        b.next -= n as u32;
        b.parent = b.parent.map(|p| p - n as u32);
    }
    t.definitions.retain(|d| d.range.start >= length);
    t.diagnostics.retain(|d| d.range.start >= length);
    t.diagnostics.iter_mut().for_each(|d| d.line -= lines);
    t.each_offset(|v| *v = v.saturating_sub(length));
}

/// Puts a part into the tree. Gives where its blocks stand now, and those that stood there before.
pub(super) fn put(t: &mut MdTree, p: Part) -> (std::ops::Range<usize>, Vec<MdBlock>) {
    let Part {
        old,
        mut new,
        range,
        by,
        lines,
    } = p;
    let (start, end) = (range.start, (range.end as i64 - by) as u32);
    let fresh = old.start..old.start + new.blocks.len();
    let shift = new.blocks.len() as i64 - old.len() as i64;
    // Files named in the front matter come first and are never part of this.
    let head = t
        .assets
        .iter()
        .take_while(|a| a.kind == ff_core::MdAssetKind::Sources)
        .count();
    let a = head + t.assets[head..].partition_point(|a| a.range.start < start);
    let z = head + t.assets[head..].partition_point(|a| a.range.start < end);
    let files = new.assets.len() as i64 - (z - a) as i64;
    let on = |v: &mut u32, by: i64| *v = (*v as i64 + by) as u32;
    let both = |r: &mut MdRange| {
        on(&mut r.start, by);
        on(&mut r.end, by);
    };
    let picture = |b: &mut MdBlock, by: i64| {
        for n in &mut b.inlines {
            if let Kind::Image { asset, .. } = &mut n.kind {
                on(asset, by);
            }
        }
    };
    if shift != 0 || by != 0 || files != 0 {
        for b in &mut t.blocks[old.end..] {
            on(&mut b.next, shift);
            if let Some(p) = &mut b.parent {
                on(p, shift);
            }
            both(&mut b.range);
            both(&mut b.content);
            if let Block::Item { sign, tick, .. } = &mut b.kind {
                both(sign);
                tick.iter_mut().for_each(both);
            }
            b.inlines.iter_mut().for_each(|i| both(&mut i.range));
            if files != 0 {
                picture(b, files);
            }
        }
    }
    for b in &mut new.blocks {
        on(&mut b.next, old.start as i64);
        if let Some(p) = &mut b.parent {
            on(p, old.start as i64);
        }
        picture(b, a as i64);
    }
    let gone = t.blocks.splice(old, new.blocks).collect();
    t.assets[z..].iter_mut().for_each(|a| both(&mut a.range));
    t.assets.splice(a..z, new.assets);
    t.diagnostics.retain(|d| {
        let global = parse::SETTLED.contains(&d.code.as_str());
        !global && (d.range.start < start || d.range.start >= end)
    });
    let d = t.diagnostics.partition_point(|d| d.range.start < start);
    for d in &mut t.diagnostics[d..] {
        both(&mut d.range);
        on(&mut d.line, lines);
    }
    t.diagnostics.splice(d..d, new.diagnostics);
    let d = t.definitions.partition_point(|d| d.range.start < start);
    let e = t.definitions.partition_point(|d| d.range.start < end);
    t.definitions[e..].iter_mut().for_each(|d| both(&mut d.range));
    t.definitions.splice(d..e, new.definitions);
    (fresh, gone)
}
