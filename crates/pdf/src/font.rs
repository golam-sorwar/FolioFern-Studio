//! Bundled, openly licensed faces: shaping, subsetting and embedding.
use crate::doc::{name, Doc};
use ff_core::{FfError, Result};
use lopdf::{Dictionary, Object, ObjectId};
use rustybuzz::{ttf_parser, UnicodeBuffer};
use std::collections::HashMap;

macro_rules! face {
    ($f:literal) => {
        include_bytes!(concat!("../../../assets/fonts/", $f, ".ttf"))
    };
}
static FACES: [(&str, &[u8]); 11] = [
    ("LiberationSans", face!("LiberationSans-Regular")),
    ("LiberationSans-Bold", face!("LiberationSans-Bold")),
    ("LiberationSans-Italic", face!("LiberationSans-Italic")),
    ("LiberationSans-BoldItalic", face!("LiberationSans-BoldItalic")),
    ("LiberationSerif", face!("LiberationSerif-Regular")),
    ("LiberationSerif-Bold", face!("LiberationSerif-Bold")),
    ("LiberationSerif-Italic", face!("LiberationSerif-Italic")),
    ("LiberationSerif-BoldItalic", face!("LiberationSerif-BoldItalic")),
    ("LiberationMono", face!("LiberationMono-Regular")),
    ("NotoSansBengali-Regular", face!("NotoSansBengali-Regular")),
    ("NotoSansBengali-Bold", face!("NotoSansBengali-Bold")),
];

#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct Style {
    pub serif: bool,
    pub mono: bool,
    pub bold: bool,
    pub italic: bool,
}
impl Style {
    pub fn bold(b: bool) -> Self {
        Self {
            bold: b,
            ..Default::default()
        }
    }
    /// Closest bundled style for a document font name.
    pub fn like(font: &str) -> Self {
        let n = font.to_ascii_lowercase();
        let has = |k: &[&str]| k.iter().any(|k| n.contains(k));
        Self {
            mono: has(&["mono", "courier", "consol"]),
            bold: has(&["bold", "black", "heavy", "semibd"]),
            italic: has(&["italic", "oblique"]),
            serif: has(&[
                "serif", "times", "roman", "georgia", "garamond", "cambria", "book", "palatino", "minion",
            ]) && !has(&["sans"]),
        }
    }
    fn face(self) -> usize {
        if self.mono {
            return 8;
        }
        (if self.serif { 4 } else { 0 }) + self.bold as usize + 2 * self.italic as usize
    }
}

#[derive(Debug, Clone)]
pub struct Glyph {
    pub face: usize,
    pub cid: u16,
    /** 1/1000 em */
    pub advance: f64,
    pub dx: f64,
    pub dy: f64,
    pub text: String,
}

#[derive(Default)]
struct Used {
    map: subsetter::GlyphRemapper,
    widths: Vec<(u16, f64)>,
    unicode: Vec<(u16, String)>,
    id: Option<ObjectId>,
}

/// Collects the glyphs used in one export and writes minimal font programs at the end.
#[derive(Default)]
pub struct Fonts {
    used: HashMap<usize, Used>,
}

impl Fonts {
    pub fn shape(&mut self, text: &str, style: Style) -> Result<Vec<Glyph>> {
        let mut out = Vec::new();
        for (face, part) in itemise(text, style)? {
            let f = rustybuzz::Face::from_slice(FACES[face].1, 0).ok_or_else(|| FfError::damaged("bundled font"))?;
            let k = 1000.0 / f.units_per_em() as f64;
            let mut b = UnicodeBuffer::new();
            b.push_str(&part);
            let s = rustybuzz::shape(&f, &[], b);
            let u = self.used.entry(face).or_default();
            let infos = s.glyph_infos();
            for (i, (g, p)) in infos.iter().zip(s.glyph_positions()).enumerate() {
                // The first glyph of a cluster carries the whole cluster's text.
                let from = g.cluster as usize;
                let first = i == 0 || infos[i - 1].cluster != g.cluster;
                let to = infos[i..]
                    .iter()
                    .map(|n| n.cluster as usize)
                    .find(|c| *c > from)
                    .unwrap_or(part.len());
                let t = if first {
                    part[from..to].to_owned()
                } else {
                    String::new()
                };
                let adv = f.glyph_hor_advance(ttf_parser::GlyphId(g.glyph_id as u16)).unwrap_or(0) as f64 * k;
                let cid = u.map.remap(g.glyph_id as u16);
                if u.widths.iter().all(|w| w.0 != cid) {
                    u.widths.push((cid, adv));
                }
                match u.unicode.iter().find(|x| x.0 == cid) {
                    None => u.unicode.push((cid, t.clone())),
                    Some(x) if x.1.is_empty() && !t.is_empty() => {
                        let c = x.0;
                        u.unicode.retain(|y| y.0 != c);
                        u.unicode.push((c, t.clone()));
                    }
                    _ => {}
                }
                out.push(Glyph {
                    face,
                    cid,
                    advance: p.x_advance as f64 * k,
                    dx: p.x_offset as f64 * k,
                    dy: p.y_offset as f64 * k,
                    text: t,
                });
            }
        }
        Ok(out)
    }
    /// Width in units of the font size.
    pub fn width(&mut self, text: &str, style: Style) -> Result<f64> {
        Ok(self.shape(text, style)?.iter().map(|g| g.advance).sum::<f64>() / 1000.0)
    }

    pub fn natural(&self, g: &Glyph) -> f64 {
        self.used[&g.face]
            .widths
            .iter()
            .find(|w| w.0 == g.cid)
            .map_or(0.0, |w| w.1)
    }

    /// The font object, reserved now and filled in by [`Fonts::finish`].
    pub fn object(&mut self, doc: &mut Doc, face: usize) -> ObjectId {
        *self
            .used
            .entry(face)
            .or_default()
            .id
            .get_or_insert_with(|| doc.d.new_object_id())
    }

    pub fn finish(self, doc: &mut Doc) -> Result<()> {
        for (face, u) in self.used {
            let Some(id) = u.id else { continue };
            let (ps, data) = FACES[face];
            let f = ttf_parser::Face::parse(data, 0).map_err(|_| FfError::damaged("bundled font"))?;
            let k = 1000.0 / f.units_per_em() as f64;
            let sub = subsetter::subset(data, 0, &u.map).map_err(|_| FfError::damaged("font subsetting"))?;
            // Deterministic subset tag derived from the glyph count and face.
            let n = u.widths.len() * 31 + face;
            let tag: String = (0..6)
                .map(|i| (b'A' + ((n / 7usize.pow(i) + i as usize * 5) % 26) as u8) as char)
                .collect();
            let base = format!("{tag}+{ps}");
            let len = sub.len() as i64;
            let file = doc.add_stream(Dictionary::from_iter([("Length1", len.into())]), sub);
            let bb = f.global_bounding_box();
            let r = |v: i16| Object::Integer((v as f64 * k) as i64);
            let desc = doc.d.add_object(Dictionary::from_iter([
                ("Type", name("FontDescriptor")),
                ("FontName", name(&base)),
                ("Flags", (if face == 8 { 5 } else { 4i64 }).into()),
                (
                    "FontBBox",
                    Object::Array(vec![r(bb.x_min), r(bb.y_min), r(bb.x_max), r(bb.y_max)]),
                ),
                ("ItalicAngle", (f.italic_angle() as i64).into()),
                ("Ascent", r(f.ascender())),
                ("Descent", r(f.descender())),
                ("CapHeight", r(f.capital_height().unwrap_or(1400))),
                ("StemV", 80.into()),
                ("FontFile2", file.into()),
            ]));
            let mut w = u.widths.clone();
            w.sort_by_key(|w| w.0);
            let w = w
                .into_iter()
                .flat_map(|(c, a)| [Object::Integer(c as i64), Object::Array(vec![Object::Real(a)])])
                .collect();
            let cid = doc.d.add_object(Dictionary::from_iter([
                ("Type", name("Font")),
                ("Subtype", name("CIDFontType2")),
                ("BaseFont", name(&base)),
                ("CIDToGIDMap", name("Identity")),
                ("DW", 0.into()),
                ("W", Object::Array(w)),
                ("FontDescriptor", desc.into()),
                (
                    "CIDSystemInfo",
                    Object::Dictionary(Dictionary::from_iter([
                        ("Registry", Object::string_literal("Adobe")),
                        ("Ordering", Object::string_literal("Identity")),
                        ("Supplement", 0.into()),
                    ])),
                ),
            ]));
            let mut map = String::from("/CIDInit /ProcSet findresource begin\n12 dict begin\nbegincmap\n/CMapName /Adobe-Identity-UCS def\n/CMapType 2 def\n1 begincodespacerange\n<0000> <FFFF>\nendcodespacerange\n");
            let entries: Vec<_> = u.unicode.iter().filter(|e| !e.1.is_empty()).collect();
            for c in entries.chunks(100) {
                map += &format!("{} beginbfchar\n", c.len());
                for (g, t) in c {
                    map += &format!(
                        "<{g:04X}> <{}>\n",
                        t.encode_utf16().map(|u| format!("{u:04X}")).collect::<String>()
                    );
                }
                map += "endbfchar\n";
            }
            map += "endcmap\nCMapName currentdict /CMap defineresource pop\nend\nend\n";
            let uni = doc.add_stream(Dictionary::new(), map.into_bytes());
            doc.d.objects.insert(
                id,
                Object::Dictionary(Dictionary::from_iter([
                    ("Type", name("Font")),
                    ("Subtype", name("Type0")),
                    ("BaseFont", name(&base)),
                    ("Encoding", name("Identity-H")),
                    ("DescendantFonts", Object::Array(vec![cid.into()])),
                    ("ToUnicode", uni.into()),
                ])),
            );
        }
        Ok(())
    }
}

/// Embeds a complete face under an existing simple font whose file is missing. The Latin faces share the
/// standard fonts' measurements, so nothing on the page moves.
pub fn embed_standard(doc: &mut Doc, font: ObjectId) -> Result<()> {
    let d = doc.dict(font)?.clone();
    let base = doc
        .key(&d, "BaseFont")
        .and_then(|n| n.as_name().ok())
        .map(|n| String::from_utf8_lossy(n).into_owned())
        .unwrap_or_default();
    let plain = base.to_ascii_lowercase().replace([' ', '-', ','], "");
    let known = ["helvetica", "arial", "times", "courier"]
        .iter()
        .any(|k| plain.starts_with(k))
        && !["narrow", "black", "rounded", "unicode"]
            .iter()
            .any(|k| plain.contains(k));
    let missing = || FfError::UnsupportedFont {
        font: base.clone(),
        detail: "it is not included in the file and no matching font is available".into(),
    };
    if !known {
        return Err(missing());
    }
    let face = Style::like(&base).face();
    let (ps, data) = FACES[face];
    let f = ttf_parser::Face::parse(data, 0).map_err(|_| FfError::damaged("bundled font"))?;
    let k = 1000.0 / f.units_per_em() as f64;
    // Only the plain Latin encodings map to the replacement without guesswork.
    let enc = match doc.key(&d, "Encoding") {
        Some(Object::Name(n)) if n == b"WinAnsiEncoding" || n == b"MacRomanEncoding" => n.clone(),
        None => b"WinAnsiEncoding".to_vec(),
        Some(Object::Dictionary(e)) if !e.has(b"Differences") => doc
            .key(e, "BaseEncoding")
            .and_then(|n| n.as_name().ok())
            .filter(|n| *n != b"MacExpertEncoding")
            .unwrap_or(b"WinAnsiEncoding")
            .to_vec(),
        _ => return Err(missing()),
    };
    let probe = Dictionary::from_iter([
        ("Type", name("Font")),
        ("Subtype", name("TrueType")),
        ("Encoding", Object::Name(enc.clone())),
    ]);
    let table = probe.get_font_encoding(&doc.d).map_err(|_| missing())?;
    let mut widths = vec![];
    for c in 32..=255u8 {
        let g = table
            .bytes_to_string(&[c])
            .ok()
            .and_then(|s| s.chars().next())
            .and_then(|ch| f.glyph_index(ch));
        widths.push(Object::Integer(
            (g.and_then(|g| f.glyph_hor_advance(g)).unwrap_or(0) as f64 * k).round() as i64,
        ));
    }
    let file = doc.add_stream(
        Dictionary::from_iter([("Length1", (data.len() as i64).into())]),
        data.to_vec(),
    );
    let bb = f.global_bounding_box();
    let r = |v: i16| Object::Integer((v as f64 * k) as i64);
    let desc = doc.d.add_object(Dictionary::from_iter([
        ("Type", name("FontDescriptor")),
        ("FontName", name(ps)),
        ("Flags", (if face == 8 { 33 } else { 32i64 }).into()),
        (
            "FontBBox",
            Object::Array(vec![r(bb.x_min), r(bb.y_min), r(bb.x_max), r(bb.y_max)]),
        ),
        ("ItalicAngle", (f.italic_angle() as i64).into()),
        ("Ascent", r(f.ascender())),
        ("Descent", r(f.descender())),
        ("CapHeight", r(f.capital_height().unwrap_or(1400))),
        ("StemV", 80.into()),
        ("FontFile2", file.into()),
    ]));
    let t = doc.dict_mut(font)?;
    for (k, v) in [
        ("Subtype", name("TrueType")),
        ("BaseFont", name(ps)),
        ("Encoding", Object::Name(enc)),
        ("FirstChar", 32.into()),
        ("LastChar", 255.into()),
        ("Widths", Object::Array(widths)),
        ("FontDescriptor", desc.into()),
    ] {
        t.set(k, v);
    }
    doc.warn(
        "font-substituted",
        format!("{base} was missing and {ps} was embedded in its place"),
    );
    Ok(())
}

/// Splits text into runs per face; fails for characters no bundled face covers.
fn itemise(text: &str, style: Style) -> Result<Vec<(usize, String)>> {
    let base = style.face();
    let beng = 9 + style.bold as usize;
    let covers = |f: usize, c: char| {
        ttf_parser::Face::parse(FACES[f].1, 0)
            .ok()
            .and_then(|x| x.glyph_index(c))
            .is_some()
    };
    let mut out: Vec<(usize, String)> = Vec::new();
    for c in text.chars().filter(|c| !c.is_control()) {
        let bengali = matches!(c, '\u{0964}' | '\u{0965}' | '\u{0980}'..='\u{09FF}');
        // Neutral characters continue the current run so conjuncts and spaces shape together.
        let neutral = matches!(c, ' ' | '\u{200C}' | '\u{200D}');
        let f = match (bengali, neutral, out.last()) {
            (true, ..) => beng,
            (_, true, Some(l)) => l.0,
            _ => base,
        };
        if !neutral && !covers(f, c) {
            return Err(FfError::UnsupportedFont {
                font: FACES[f].0.into(),
                detail: format!("no bundled font contains “{c}”"),
            });
        }
        match out.last_mut() {
            Some(l) if l.0 == f => l.1.push(c),
            _ => out.push((f, c.to_string())),
        }
    }
    Ok(out)
}
