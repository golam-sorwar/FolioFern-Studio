//! Reads which characters the codes of a font stand for from its embedded program, for fonts that do not say it themselves.
use crate::doc::{name, num, Doc};
use lopdf::{Dictionary, Object};
use rustybuzz::ttf_parser::{cff, cmap, Face, GlyphId};
use std::collections::HashMap;

/// The part of a font that describes its glyphs: itself, or the descendant of a composite font.
pub fn holder<'a>(doc: &'a Doc, font: &'a Dictionary, wide: bool) -> Option<&'a Dictionary> {
    if !wide {
        return Some(font);
    }
    let a = doc.key(font, "DescendantFonts")?.as_array().ok()?;
    doc.get(a.first()?).as_dict().ok()
}
/// Characters for glyph names such as `eacute` or `uni00E9`.
pub(crate) fn named(doc: &Doc, names: &[(u32, String)]) -> HashMap<u32, char> {
    let mut out = HashMap::new();
    let mut listed = vec![];
    for (code, n) in names {
        let n = n.split('.').next().unwrap_or(n);
        let hex = n
            .strip_prefix("uni")
            .filter(|h| h.len() == 4)
            .or_else(|| n.strip_prefix('u').filter(|h| (4..=6).contains(&h.len())))
            .and_then(|h| u32::from_str_radix(h, 16).ok())
            .and_then(char::from_u32);
        match hex {
            Some(c) => drop(out.insert(*code, c)),
            None if !n.is_empty() => listed.push((*code, n)),
            None => {}
        }
    }
    for part in listed.chunks(200) {
        let mut diff = vec![Object::Integer(1)];
        diff.extend(part.iter().map(|(_, n)| name(n)));
        let probe = Dictionary::from_iter([
            ("Type", name("Font")),
            ("Subtype", name("Type1")),
            (
                "Encoding",
                Dictionary::from_iter([("Type", name("Encoding")), ("Differences", Object::Array(diff))]).into(),
            ),
        ]);
        let Ok(e) = probe.get_font_encoding(&doc.d) else {
            continue;
        };
        // A name nobody knows leaves the letter of the plain encoding, so a second place tells them apart.
        for (i, (code, n)) in part.iter().enumerate() {
            let c = e.bytes_to_string(&[i as u8 + 1]).ok().and_then(|s| {
                let mut it = s.chars();
                it.next().filter(|c| it.next().is_none() && *c != '\u{FFFD}')
            });
            if let Some(c) = c.filter(|c| !c.is_control() && (n.len() > 1 || n.starts_with(*c))) {
                out.insert(*code, c);
            }
        }
    }
    out
}
/// Character for each glyph, from the character table and then from the glyph names.
fn by_glyph(doc: &Doc, f: &Face) -> HashMap<u32, char> {
    let mut m: HashMap<u32, char> = HashMap::new();
    let private = |c: char| ('\u{E000}'..='\u{F8FF}').contains(&c);
    for t in f.tables().cmap.iter().flat_map(|c| c.subtables) {
        if !t.is_unicode() {
            continue;
        }
        let mut see = |u: u32| {
            let (Some(c), Some(g)) = (char::from_u32(u), t.glyph_index(u)) else {
                return;
            };
            if g.0 != 0 && !private(c) && !c.is_control() {
                let e = m.entry(g.0 as u32).or_insert(c);
                *e = (*e).min(c);
            }
        };
        // Tables with long ranges may claim billions of characters.
        match t.format {
            cmap::Format::SegmentedCoverage(_) | cmap::Format::ManyToOneRangeMappings(_) => {
                (0x20..0x3_3480).chain(0xE_0000..0xE_0200).for_each(see)
            }
            _ => t.codepoints(&mut see),
        }
    }
    let names: Vec<_> = (1..f.number_of_glyphs())
        .filter(|g| !m.contains_key(&(*g as u32)))
        .filter_map(|g| Some((g as u32, f.glyph_name(GlyphId(g))?.to_owned())))
        .collect();
    for (g, c) in named(doc, &names) {
        m.entry(g).or_insert(c);
    }
    m
}
/// `dup 65 /A put` lines of a Type 1 program.
fn built_in(b: &[u8]) -> Vec<(u32, String)> {
    let end = b.windows(5).position(|w| w == b"eexec").unwrap_or(b.len()).min(1 << 20);
    let head = String::from_utf8_lossy(&b[..end]);
    let Some(at) = head.find("/Encoding") else {
        return vec![];
    };
    let mut out = vec![];
    let mut it = head[at..].split_whitespace().peekable();
    while let Some(w) = it.next() {
        if w == "def" || w == "readonly" && !out.is_empty() {
            break;
        }
        if w != "dup" {
            continue;
        }
        let (Some(c), Some(n)) = (it.next(), it.next()) else {
            break;
        };
        // The number and the name may be written without a space.
        let (c, n) = match c.split_once('/') {
            Some((c, n)) => (c, n.to_owned()),
            None => (c, n.trim_start_matches('/').to_owned()),
        };
        if let Ok(c) = c.parse::<u32>() {
            if c < 256 && n != ".notdef" {
                out.push((c, n));
            }
        }
    }
    out
}

/// Characters for the codes of a font, as far as its embedded program names them.
pub fn letters(doc: &Doc, font: &Dictionary, wide: bool) -> HashMap<u32, char> {
    read(doc, font, wide).unwrap_or_default()
}
fn read(doc: &Doc, font: &Dictionary, wide: bool) -> Option<HashMap<u32, char>> {
    let holder = holder(doc, font, wide)?;
    let desc = doc.sub(holder, "FontDescriptor")?;
    let program = |k: &str| {
        let s = doc.key(desc, k)?.as_stream().ok()?;
        doc.stream_data(s).ok()
    };
    if let Some(b) = program("FontFile").filter(|_| !wide) {
        return Some(named(doc, &built_in(&b)));
    }
    let b = program("FontFile2").or_else(|| program("FontFile3"))?;
    let Ok(f) = Face::parse(&b, 0) else {
        let t = cff::Table::parse(&b)?;
        let names: Vec<_> = if wide {
            (1..t.number_of_glyphs())
                .filter_map(|g| Some((g as u32, t.glyph_name(GlyphId(g))?.to_owned())))
                .collect()
        } else {
            (0..=255u8)
                .filter_map(|c| Some((c as u32, t.glyph_name(t.glyph_index(c)?)?.to_owned())))
                .filter(|n| n.1 != ".notdef")
                .collect()
        };
        return Some(named(doc, &names));
    };
    let glyphs = by_glyph(doc, &f);
    if !wide {
        let t = f.tables().cmap?;
        return Some(
            (0..=255u32)
                .filter_map(|c| {
                    let g = t
                        .subtables
                        .into_iter()
                        .filter(|t| !t.is_unicode() || t.encoding_id == 0)
                        .find_map(|t| [0xF000 + c, c].iter().find_map(|u| t.glyph_index(*u)))?;
                    Some((c, *glyphs.get(&(g.0 as u32))?))
                })
                .collect(),
        );
    }
    match doc.key(holder, "CIDToGIDMap") {
        Some(o) if o.as_stream().is_ok() => {
            let m = doc.stream_data(o.as_stream().ok()?).ok()?;
            let mut out = HashMap::new();
            for (c, g) in m.as_chunks::<2>().0.iter().enumerate() {
                if let Some(ch) = glyphs.get(&(u16::from_be_bytes([g[0], g[1]]) as u32)) {
                    out.insert(c as u32, *ch);
                }
            }
            Some(out)
        }
        _ => Some(glyphs),
    }
}

/// Glyph names of a font whose characters are small drawings, by code, limited to drawings that exist.
pub fn drawings(doc: &Doc, font: &Dictionary) -> Option<Vec<u32>> {
    let procs = doc.sub(font, "CharProcs")?;
    let diff = doc.key(doc.sub(font, "Encoding")?, "Differences")?.as_array().ok()?;
    let (mut c, mut out) = (0u32, vec![]);
    for o in diff {
        match doc.get(o) {
            Object::Name(n) => {
                if procs.has(n) {
                    out.push(c);
                }
                c += 1;
            }
            o => c = num(o)? as u32,
        }
    }
    Some(out)
}
