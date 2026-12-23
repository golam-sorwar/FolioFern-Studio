//! Takes letters that a document never uses out of its embedded fonts.
//!
//! Glyph numbers stay as they are, so page content is not touched. Fonts that a form may still type with, and fonts
//! whose use cannot be told for certain, are left alone. The caller compares the pages before and after.
use crate::{
    doc::{name, num, Doc},
    program, walk,
};
use lopdf::{Dictionary, Object, ObjectId, Stream};
use rustybuzz::ttf_parser::{cff, Face, GlyphId};
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};

type Codes = BTreeSet<u32>;

fn font_refs(doc: &Doc, res: Option<&Dictionary>) -> Vec<(Vec<u8>, Option<ObjectId>)> {
    res.and_then(|r| doc.sub(r, "Font"))
        .map(|f| f.iter().map(|(k, o)| (k.clone(), o.as_reference().ok())).collect())
        .unwrap_or_default()
}

/// Codes painted with each font, or nothing when a stream can't be followed.
fn usage(doc: &Doc) -> Option<HashMap<ObjectId, Codes>> {
    let mut used: HashMap<ObjectId, Codes> = HashMap::new();
    let mut reached: HashSet<ObjectId> = HashSet::new();
    let mut todo: Vec<(Dictionary, Vec<u8>)> = vec![];
    for p in doc.page_ids() {
        reached.insert(p);
        todo.push((doc.resources(p), doc.page_content(p).ok()?));
    }
    while let Some((res, data)) = todo.pop() {
        let fonts: HashMap<_, _> = font_refs(doc, Some(&res)).into_iter().collect();
        for (_, o) in doc.sub(&res, "XObject").into_iter().flat_map(|x| x.iter()) {
            let id = o.as_reference().ok()?;
            let Object::Stream(s) = doc.get(o) else { continue };
            if doc.key(&s.dict, "Subtype").and_then(|n| n.as_name().ok()) != Some(b"Form") || !reached.insert(id) {
                continue;
            }
            // Without resources of its own, a form borrows those of the page.
            let own = doc.sub(&s.dict, "Resources").cloned().unwrap_or_else(|| res.clone());
            todo.push((own, doc.stream_data(s).ok()?));
        }
        let mut now: Option<ObjectId> = None;
        let mut kept = vec![];
        for o in walk::decode(&data).ok()? {
            match o.operator.as_str() {
                "q" => kept.push(now),
                "Q" => now = kept.pop().flatten(),
                "Tf" => {
                    let n = o.operands.first()?.as_name().ok()?;
                    now = Some((*fonts.get(n)?)?);
                    used.entry(now?).or_default();
                }
                "Tj" | "TJ" | "'" | "\"" => {
                    let font = now?;
                    let wide =
                        doc.key(doc.dict(font).ok()?, "Subtype").and_then(|n| n.as_name().ok()) == Some(b"Type0");
                    let codes = used.entry(font).or_default();
                    let mut see = |b: &[u8]| {
                        if wide {
                            codes.extend(b.chunks(2).map(|c| c.iter().fold(0u32, |a, b| a << 8 | *b as u32)));
                        } else {
                            codes.extend(b.iter().map(|b| *b as u32));
                        }
                    };
                    match o.operands.last()? {
                        Object::String(b, _) => see(b),
                        Object::Array(a) => a.iter().for_each(|o| {
                            if let Object::String(b, _) = o {
                                see(b);
                            }
                        }),
                        _ => return None,
                    }
                }
                _ => {}
            }
        }
    }
    // Comments, form fields, patterns and drawn letters may use a font in ways that are not followed here.
    let mut elsewhere: HashSet<ObjectId> = HashSet::new();
    for (id, o) in &doc.d.objects {
        let d = match o {
            Object::Dictionary(d) => d,
            Object::Stream(s) => &s.dict,
            _ => continue,
        };
        if !reached.contains(id) {
            elsewhere.extend(font_refs(doc, doc.sub(d, "Resources")).into_iter().filter_map(|f| f.1));
        }
        if let Some(a) = doc.sub(d, "AcroForm") {
            elsewhere.extend(font_refs(doc, doc.sub(a, "DR")).into_iter().filter_map(|f| f.1));
        }
        let state = |d: &Dictionary| {
            let a = d.get(b"Font").ok()?.as_array().ok()?;
            a.first()?.as_reference().ok()
        };
        elsewhere.extend(state(d));
        let states = doc.sub(d, "Resources").and_then(|r| doc.sub(r, "ExtGState"));
        elsewhere.extend(
            states
                .into_iter()
                .flat_map(|g| g.iter())
                .filter_map(|(_, g)| state(doc.get(g).as_dict().ok()?)),
        );
    }
    if let Some(form) = crate::forms::form(doc) {
        elsewhere.extend(font_refs(doc, doc.sub(form, "DR")).into_iter().filter_map(|f| f.1));
    }
    used.retain(|f, _| !elsewhere.contains(f));
    Some(used)
}

/// One use of a font program.
struct Face1 {
    font: ObjectId,
    holder: ObjectId,
    desc: ObjectId,
    wide: bool,
}

/// Font programs with every font that uses them.
fn programs(doc: &Doc) -> BTreeMap<ObjectId, (&'static str, Option<Vec<Face1>>)> {
    let mut all: BTreeMap<ObjectId, (&'static str, Option<Vec<Face1>>)> = BTreeMap::new();
    for (id, o) in &doc.d.objects {
        let Object::Dictionary(d) = o else { continue };
        let kind = doc.key(d, "Subtype").and_then(|n| n.as_name().ok()).unwrap_or(b"");
        let part = kind.starts_with(b"CIDFontType");
        if !d.has_type(b"Font") || part {
            continue;
        }
        let wide = kind == b"Type0";
        let holder = if wide {
            doc.key(d, "DescendantFonts")
                .and_then(|a| a.as_array().ok()?.first()?.as_reference().ok())
        } else {
            Some(*id)
        };
        let desc = |h: ObjectId| doc.dict(h).ok()?.get(b"FontDescriptor").ok()?.as_reference().ok();
        let found = holder.and_then(|h| Some((h, desc(h)?)));
        let shown = program::holder(doc, d, wide).and_then(|h| doc.sub(h, "FontDescriptor"));
        for k in ["FontFile2", "FontFile3"] {
            let file = shown.and_then(|s| s.get(k.as_bytes()).ok()?.as_reference().ok());
            let Some(file) = file else { continue };
            let e = all.entry(file).or_insert_with(|| (k, Some(vec![])));
            match (found, &mut e.1) {
                (Some((holder, desc)), Some(l)) => l.push(Face1 {
                    font: *id,
                    holder,
                    desc,
                    wide,
                }),
                // Described in a way that can't be changed safely.
                _ => e.1 = None,
            }
        }
    }
    all
}

/// Characters a code of a simple font may stand for, without trusting the table meant for copying text.
fn meanings(doc: &Doc, d: &Dictionary, code: u32) -> Vec<char> {
    let mut plain = d.clone();
    plain.remove(b"ToUnicode");
    let mut out = vec![];
    if let Ok(t) = plain
        .get_font_encoding(&doc.d)
        .and_then(|e| e.bytes_to_string(&[code as u8]))
    {
        out.extend(t.chars());
    }
    for e in ["WinAnsiEncoding", "MacRomanEncoding", "StandardEncoding"] {
        plain.set("Encoding", name(e));
        if let Ok(t) = plain
            .get_font_encoding(&doc.d)
            .and_then(|e| e.bytes_to_string(&[code as u8]))
        {
            out.extend(t.chars());
        }
    }
    out
}
/// Glyph names given to codes by the font's own list of differences.
fn differences(doc: &Doc, d: &Dictionary) -> HashMap<u32, String> {
    let mut out = HashMap::new();
    let list = doc
        .sub(d, "Encoding")
        .and_then(|e| doc.key(e, "Differences"))
        .and_then(|a| a.as_array().ok());
    let mut c = 0u32;
    for o in list.into_iter().flatten() {
        match doc.get(o) {
            Object::Name(n) => {
                out.insert(c, String::from_utf8_lossy(n).into_owned());
                c += 1;
            }
            o => c = num(o).unwrap_or(0.0) as u32,
        }
    }
    out
}

fn true_type_glyphs(doc: &Doc, f: &Face, u: &Face1, codes: &Codes) -> Option<BTreeSet<u16>> {
    let mut keep = BTreeSet::new();
    let d = doc.dict(u.font).ok()?;
    if u.wide {
        if !doc
            .key(d, "Encoding")
            .is_some_and(|e| matches!(e, Object::Name(n) if n == b"Identity-H"))
        {
            return None;
        }
        match doc.key(doc.dict(u.holder).ok()?, "CIDToGIDMap") {
            Some(Object::Stream(s)) => {
                let m = doc.stream_data(s).ok()?;
                for c in codes {
                    let at = *c as usize * 2;
                    keep.insert(m.get(at..at + 2).map_or(0, |g| u16::from_be_bytes([g[0], g[1]])));
                }
            }
            None | Some(Object::Name(_)) => keep.extend(codes.iter().filter_map(|c| u16::try_from(*c).ok())),
            _ => return None,
        }
        return Some(keep);
    }
    let named = differences(doc, d);
    for c in codes {
        let mut asked: Vec<u32> = vec![*c, 0xF000 + c, 0xF100 + c, 0xF200 + c];
        asked.extend(meanings(doc, d, *c).into_iter().map(|c| c as u32));
        for t in f.tables().cmap.iter().flat_map(|c| c.subtables) {
            keep.extend(asked.iter().filter_map(|u| t.glyph_index(*u)).map(|g| g.0));
        }
        keep.extend(named.get(c).and_then(|n| f.glyph_index_by_name(n)).map(|g| g.0));
        keep.extend(u16::try_from(*c).ok());
    }
    Some(keep)
}

fn u16_at(b: &[u8], at: usize) -> Option<usize> {
    Some(u16::from_be_bytes(b.get(at..at + 2)?.try_into().ok()?) as usize)
}
fn u32_at(b: &[u8], at: usize) -> Option<usize> {
    Some(u32::from_be_bytes(b.get(at..at + 4)?.try_into().ok()?) as usize)
}

/// Rewrites a TrueType program with empty outlines for everything but `keep` and the parts those are made of.
fn empty_true_type(b: &[u8], keep: &BTreeSet<u16>) -> Option<Vec<u8>> {
    if b.get(..4)? == b"ttcf" {
        return None;
    }
    let mut tables: Vec<([u8; 4], &[u8])> = vec![];
    for i in 0..u16_at(b, 4)? {
        let e = 12 + i * 16;
        let (at, len) = (u32_at(b, e + 8)?, u32_at(b, e + 12)?);
        tables.push((b.get(e..e + 4)?.try_into().ok()?, b.get(at..at.checked_add(len)?)?));
    }
    let table = |t: &[u8; 4]| tables.iter().find(|x| &x.0 == t).map(|x| x.1);
    let (head, loca, glyf) = (table(b"head")?, table(b"loca")?, table(b"glyf")?);
    let count = u16_at(table(b"maxp")?, 4)?;
    let long = u16_at(head, 50)? == 1;
    let place = |g: usize| {
        if long {
            u32_at(loca, g * 4)
        } else {
            Some(u16_at(loca, g * 2)? * 2)
        }
    };
    let outline = |g: usize| -> Option<&[u8]> { glyf.get(place(g)?..place(g + 1)?) };
    let mut all: BTreeSet<usize> = BTreeSet::from([0]);
    let mut todo: Vec<usize> = keep.iter().map(|g| *g as usize).filter(|g| *g < count).collect();
    todo.push(0);
    while let Some(g) = todo.pop() {
        all.insert(g);
        let o = outline(g)?;
        // A negative number of contours marks a glyph made of others.
        if o.len() < 10 || o[0] & 0x80 == 0 {
            continue;
        }
        let mut at = 10;
        loop {
            let (flags, part) = (u16_at(o, at)?, u16_at(o, at + 2)?);
            if part < count && !all.contains(&part) {
                todo.push(part);
            }
            at += 4 + if flags & 1 != 0 { 4 } else { 2 };
            at += match flags {
                f if f & 0x8 != 0 => 2,
                f if f & 0x40 != 0 => 4,
                f if f & 0x80 != 0 => 8,
                _ => 0,
            };
            if flags & 0x20 == 0 {
                break;
            }
        }
    }
    let (mut new_glyf, mut new_loca) = (vec![], vec![]);
    for g in 0..=count {
        if long {
            new_loca.extend((new_glyf.len() as u32).to_be_bytes());
        } else {
            new_loca.extend(((new_glyf.len() / 2) as u16).to_be_bytes());
        }
        if g < count && all.contains(&g) {
            new_glyf.extend(outline(g)?);
            while new_glyf.len() % 4 != 0 {
                new_glyf.push(0);
            }
        }
    }
    if new_glyf.len() >= glyf.len() || !long && new_glyf.len() / 2 > u16::MAX as usize {
        return None;
    }
    // Hints for single sizes and a signature of the whole file no longer apply. Pages place every letter themselves,
    // so rules for joining and spacing letters are never read.
    tables.retain(|t| {
        !matches!(
            &t.0,
            b"DSIG" | b"hdmx" | b"VDMX" | b"LTSH" | b"PCLT" | b"GPOS" | b"GSUB" | b"GDEF" | b"BASE" | b"JSTF" | b"kern"
        )
    });
    let n = tables.len();
    let power = 1usize << n.ilog2();
    let mut out = b.get(..4)?.to_vec();
    for v in [n, power * 16, n.ilog2() as usize, (n - power) * 16] {
        out.extend((v as u16).to_be_bytes());
    }
    let mut body: Vec<u8> = vec![];
    for (tag, data) in &tables {
        let data = match tag {
            b"glyf" => &new_glyf[..],
            b"loca" => &new_loca[..],
            _ => data,
        };
        let sum = data.chunks(4).fold(0u32, |a, c| {
            let mut w = [0u8; 4];
            w[..c.len()].copy_from_slice(c);
            a.wrapping_add(u32::from_be_bytes(w))
        });
        out.extend(tag);
        out.extend(sum.to_be_bytes());
        out.extend(((12 + n * 16 + body.len()) as u32).to_be_bytes());
        out.extend((data.len() as u32).to_be_bytes());
        body.extend(data);
        while !body.len().is_multiple_of(4) {
            body.push(0);
        }
    }
    out.extend(body);
    Some(out)
}

/// Start of each entry of a CFF index and the end of the last, with the size of an offset.
fn index(b: &[u8], at: usize) -> Option<(Vec<usize>, usize)> {
    let count = u16_at(b, at)?;
    if count == 0 {
        return Some((vec![at + 2], 0));
    }
    let size = *b.get(at + 2)? as usize;
    if !(1..=4).contains(&size) {
        return None;
    }
    let data = at + 3 + (count + 1) * size - 1;
    let starts = (0..=count)
        .map(|i| {
            let o = b.get(at + 3 + i * size..at + 3 + (i + 1) * size)?;
            Some(data + o.iter().fold(0usize, |a, v| a << 8 | *v as usize))
        })
        .collect::<Option<Vec<_>>>()?;
    let fine = starts.windows(2).all(|w| w[0] <= w[1]) && *starts.last()? <= b.len();
    fine.then_some((starts, size))
}
/// Empties the outlines of a CFF program that are not in `keep`. Nothing after them moves, so every offset stays
/// right; the bytes left over are zeros, which pack to nothing.
fn empty_cff(b: &[u8], keep: &BTreeSet<u16>) -> Option<Vec<u8>> {
    let (names, _) = index(b, *b.get(2)? as usize)?;
    let (tops, _) = index(b, *names.last()?)?;
    let top = b.get(*tops.first()?..*tops.get(1)?)?;
    // Operators follow their numbers; 17 names the place of the outlines.
    let (mut i, mut last, mut place) = (0, 0usize, None);
    while i < top.len() {
        match top[i] {
            12 => i += 2,
            17 => {
                place = Some(last);
                break;
            }
            0..=21 => i += 1,
            28 => {
                last = u16_at(top, i + 1)?;
                i += 3;
            }
            29 => {
                last = u32_at(top, i + 1)?;
                i += 5;
            }
            30 => {
                i += 1;
                while top.get(i)? & 0xF != 0xF {
                    i += 1;
                }
                i += 1;
            }
            v @ 32..=246 => {
                last = (v as usize).saturating_sub(139);
                i += 1;
            }
            v @ 247..=250 => {
                last = (v as usize - 247) * 256 + *top.get(i + 1)? as usize + 108;
                i += 2;
            }
            _ => i += 2,
        }
    }
    let at = place?;
    let (starts, size) = index(b, at)?;
    let mut offsets = vec![];
    let mut data = vec![];
    for (g, w) in starts.windows(2).enumerate() {
        offsets.push(data.len() + 1);
        if g == 0 || w[0] == w[1] || keep.contains(&(g as u16)) {
            data.extend(b.get(w[0]..w[1])?);
        } else {
            // Ends the glyph at once.
            data.push(14);
        }
    }
    offsets.push(data.len() + 1);
    let (from, to) = (*starts.first()?, *starts.last()?);
    if data.len() >= to - from {
        return None;
    }
    let mut out = b.to_vec();
    for (i, o) in offsets.iter().enumerate() {
        let p = at + 3 + i * size;
        out[p..p + size].copy_from_slice(&(*o as u32).to_be_bytes()[4 - size..]);
    }
    out[from..to].fill(0);
    out[from..from + data.len()].copy_from_slice(&data);
    Some(out)
}
fn cff_glyphs(doc: &Doc, t: &cff::Table, u: &Face1, codes: &Codes) -> Option<BTreeSet<u16>> {
    let mut keep = BTreeSet::new();
    let d = doc.dict(u.font).ok()?;
    let all = 0..t.number_of_glyphs();
    if u.wide {
        if !matches!(doc.key(d, "Encoding"), Some(Object::Name(n)) if n == b"Identity-H") {
            return None;
        }
        // Readers disagree on programs without a table of their own, so both readings are kept.
        keep.extend(codes.iter().filter_map(|c| u16::try_from(*c).ok()));
        keep.extend(all.filter(|g| t.glyph_cid(GlyphId(*g)).is_some_and(|c| codes.contains(&(c as u32)))));
        return Some(keep);
    }
    let named = differences(doc, d);
    let names: Vec<(u32, String)> = all
        .filter_map(|g| Some((g as u32, t.glyph_name(GlyphId(g))?.to_owned())))
        .collect();
    let letters = program::named(doc, &names);
    let mut chars = HashSet::new();
    for c in codes {
        keep.extend(t.glyph_index(*c as u8).map(|g| g.0));
        keep.extend(named.get(c).and_then(|n| t.glyph_index_by_name(n)).map(|g| g.0));
        chars.extend(meanings(doc, d, *c));
    }
    keep.extend(
        letters
            .iter()
            .filter(|(_, c)| chars.contains(c))
            .map(|(g, _)| *g as u16),
    );
    Some(keep)
}

/// The table that turns one-byte codes back into characters.
fn short_map(said: &[(usize, String)]) -> Vec<u8> {
    let mut map = String::from("/CIDInit /ProcSet findresource begin\n12 dict begin\nbegincmap\n/CMapName /Adobe-Identity-UCS def\n/CMapType 2 def\n1 begincodespacerange\n<00> <FF>\nendcodespacerange\n");
    for part in said.chunks(100) {
        map += &format!("{} beginbfchar\n", part.len());
        for (c, t) in part {
            let to: String = t.encode_utf16().map(|u| format!("{u:04X}")).collect();
            map += &format!("<{c:02X}> <{to}>\n");
        }
        map += "endbfchar\n";
    }
    map += "endcmap\nCMapName currentdict /CMap defineresource pop\nend\nend\n";
    map.into_bytes()
}

/// Marks a font as holding only some letters, and forgets the codes of the others so that nobody types with them.
fn mark(doc: &mut Doc, u: &Face1, codes: &Codes) -> Option<()> {
    let d = doc.dict(u.font).ok()?.clone();
    let font = walk::Font::load(doc, &d);
    let base = String::from_utf8_lossy(doc.key(&d, "BaseFont")?.as_name().ok()?).into_owned();
    let subset = base.split_once('+').is_some_and(|p| p.0.len() == 6);
    let tag: String = {
        let mut n = codes
            .iter()
            .fold(u.font.0 as u64 + 7, |a, c| a.wrapping_mul(1_000_003) ^ *c as u64);
        (0..6)
            .map(|_| {
                let c = (b'A' + (n % 26) as u8) as char;
                n /= 26;
                c
            })
            .collect()
    };
    let new = if subset { base } else { format!("{tag}+{base}") };
    if d.has(b"ToUnicode") {
        let said: Vec<(usize, String)> = codes
            .iter()
            .filter_map(|c| Some((*c as usize, font.meaning(*c)?.to_owned())))
            .collect();
        let map = if u.wide {
            crate::font::unicode_map(said.iter().map(|(c, t)| (*c, t.as_str())))
        } else {
            short_map(&said)
        };
        let id = doc.add_stream(Dictionary::new(), map);
        doc.dict_mut(u.font).ok()?.set("ToUnicode", id);
    }
    if !u.wide {
        let first = doc.key(&d, "FirstChar").and_then(num).unwrap_or(0.0) as u32;
        if let Some(Object::Array(w)) = doc.key(&d, "Widths") {
            let w = w
                .iter()
                .enumerate()
                .map(|(i, v)| {
                    if codes.contains(&(first + i as u32)) {
                        v.clone()
                    } else {
                        0.into()
                    }
                })
                .collect();
            doc.dict_mut(u.font).ok()?.set("Widths", Object::Array(w));
        }
    }
    doc.dict_mut(u.font).ok()?.set("BaseFont", name(&new));
    if u.wide {
        doc.dict_mut(u.holder).ok()?.set("BaseFont", name(&new));
    }
    let desc = doc.dict_mut(u.desc).ok()?;
    desc.set("FontName", name(&new));
    // Lists of the letters inside, which would no longer be true.
    desc.remove(b"CharSet");
    desc.remove(b"CIDSet");
    Some(())
}

/// Removes unused letters. Returns how many fonts became smaller.
pub fn fonts(doc: &mut Doc) -> usize {
    doc.d.prune_objects();
    let Some(used) = usage(doc) else { return 0 };
    let mut done = 0;
    let mut work = vec![];
    for (file, (key, uses)) in programs(doc) {
        let Some(uses) = uses.filter(|u| u.iter().all(|u| used.contains_key(&u.font))) else {
            continue;
        };
        // Composite fonts without a table for copying take the letters from the program, which would then be wrong.
        let silent = |u: &Face1| u.wide && !doc.dict(u.font).is_ok_and(|d| d.has(b"ToUnicode"));
        if uses.iter().any(silent) {
            continue;
        }
        let made = (|| {
            let s = doc.d.get_object(file).ok()?.as_stream().ok()?;
            let b = doc.stream_data(s).ok()?;
            let mut keep = BTreeSet::new();
            let small = if key == "FontFile2" {
                let f = Face::parse(&b, 0).ok()?;
                for u in &uses {
                    keep.extend(true_type_glyphs(doc, &f, u, used.get(&u.font)?)?);
                }
                empty_true_type(&b, &keep)?
            } else {
                if doc.key(&s.dict, "Subtype").and_then(|n| n.as_name().ok()) == Some(b"OpenType") {
                    return None;
                }
                let t = cff::Table::parse(&b)?;
                for u in &uses {
                    keep.extend(cff_glyphs(doc, &t, u, used.get(&u.font)?)?);
                }
                empty_cff(&b, &keep)?
            };
            let mut d = s.dict.clone();
            for k in ["Filter", "DecodeParms", "Length"] {
                d.remove(k.as_bytes());
            }
            if d.has(b"Length1") {
                d.set("Length1", small.len() as i64);
            }
            let mut new = Stream::new(d, small);
            new.compress().ok()?;
            // A font that hardly shrinks keeps its letters for later changes.
            (new.content.len() + 1024 < s.content.len()).then_some(new)
        })();
        if let Some(new) = made {
            work.push((file, uses, new));
        }
    }
    for (file, uses, new) in work {
        let ready = uses
            .iter()
            .all(|u| used.get(&u.font).is_some_and(|c| mark(doc, u, c).is_some()));
        if ready {
            doc.d.objects.insert(file, Object::Stream(new));
            done += 1;
        }
    }
    done
}
