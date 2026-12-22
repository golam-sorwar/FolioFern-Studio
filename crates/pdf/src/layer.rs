//! Invisible, searchable text over a scan. The font has no outlines, only widths and an exact
//! character map, so every script can be written without a font that covers it.
use crate::{
    doc::{name, Doc},
    draw::Canvas,
    geom::Matrix,
};
use ff_core::{Area, Result};
use lopdf::{Dictionary, Object, ObjectId};
use std::{collections::HashMap, fmt::Write};
use unicode_segmentation::UnicodeSegmentation;

/// Width of every character, in thousandths of the size.
const WIDTH: f64 = 500.0;
/// Part of a line's height that lies below its baseline.
const BELOW: f64 = 0.2;
/// Characters one font can number.
const CODES: usize = 0xFFF0;

/// Text to place over the picture of the same text.
#[derive(Debug, Clone, PartialEq)]
pub struct Run {
    pub text: String,
    /// In display points.
    pub area: Area,
    /// Reads from right to left. The text itself stays in the order it is read.
    pub rtl: bool,
    /// Direction of reading, clockwise from left to right: 0, 90, 180 or 270 degrees.
    pub turn: u16,
    /// A word break follows.
    pub space: bool,
}

/// Collects the characters of all pages, which share their fonts.
#[derive(Default)]
pub struct Layer {
    codes: HashMap<String, usize>,
    text: Vec<String>,
    fonts: Vec<ObjectId>,
}

impl Layer {
    fn code(&mut self, doc: &mut Doc, cluster: &str) -> (ObjectId, usize) {
        let n = match self.codes.get(cluster) {
            Some(n) => *n,
            None => {
                self.text.push(cluster.to_owned());
                self.codes.insert(cluster.to_owned(), self.text.len() - 1);
                self.text.len() - 1
            }
        };
        while self.fonts.len() <= n / CODES {
            self.fonts.push(doc.d.new_object_id());
        }
        (self.fonts[n / CODES], n % CODES + 1)
    }

    /// Writes runs onto a page and says for each whether it could be written.
    pub fn add(&mut self, doc: &mut Doc, page: ObjectId, runs: &[Run]) -> Result<Vec<bool>> {
        let high = doc.geo(page)?.size().1;
        let mut c = Canvas {
            ops: "3 Tr BT\n".into(),
            ..Default::default()
        };
        let mut done = Vec::with_capacity(runs.len());
        for r in runs {
            let ok = self.run(doc, &mut c, r, high);
            done.push(ok);
        }
        c.ops += "ET\n";
        if done.contains(&true) {
            c.place(doc, page, false)?;
        }
        Ok(done)
    }

    fn run(&mut self, doc: &mut Doc, c: &mut Canvas, r: &Run, high: f64) -> bool {
        let a = &r.area;
        let clusters = clusters(&r.text);
        let upright = r.turn.is_multiple_of(180);
        let (long, thick) = if upright { (a.w, a.h) } else { (a.h, a.w) };
        let (long, thick) = (long as f64, thick as f64);
        if clusters.is_empty() || !(long > 0.0 && thick > 0.0 && long.is_finite() && thick.is_finite()) {
            return false;
        }
        let (x0, x1) = (a.x as f64, a.right() as f64);
        let (y0, y1) = (high - a.bottom() as f64, high - a.y as f64);
        // Direction of reading, the direction letters point up, and the corner where the text starts.
        let (mut u, v, mut o) = match r.turn {
            90 => ((0.0, -1.0), (1.0, 0.0), (x0, y1)),
            180 => ((-1.0, 0.0), (0.0, -1.0), (x1, y1)),
            270 => ((0.0, 1.0), (-1.0, 0.0), (x1, y0)),
            _ => ((1.0, 0.0), (0.0, 1.0), (x0, y0)),
        };
        if r.rtl {
            // Mirrored, so characters keep their logical order while each one sits where it is seen.
            o = (o.0 + u.0 * long, o.1 + u.1 * long);
            u = (-u.0, -u.1);
        }
        let sx = long / (clusters.len() as f64 * WIDTH / 1000.0 * thick);
        let m = Matrix([
            u.0 * sx,
            u.1 * sx,
            v.0,
            v.1,
            o.0 + v.0 * thick * BELOW,
            o.1 + v.1 * thick * BELOW,
        ]);
        let _ = write!(c.ops, "{} Tm", m.ops());
        let mut last = None;
        for g in clusters.into_iter().chain(r.space.then(|| " ".to_owned())) {
            let (font, code) = self.code(doc, &g);
            if last != Some(font) {
                if last.is_some() {
                    c.ops += "> Tj";
                }
                let key = format!("Tx{}", self.fonts.iter().position(|f| *f == font).unwrap_or(0));
                c.fonts.set(key.as_str(), font);
                let _ = write!(c.ops, " /{key} {thick:.3} Tf <");
                last = Some(font);
            }
            let _ = write!(c.ops, "{code:04X}");
        }
        c.ops += "> Tj\n";
        true
    }

    /// Writes the fonts that [`Layer::add`] referred to.
    pub fn finish(self, doc: &mut Doc) -> Result<()> {
        for (id, text) in self.fonts.iter().zip(self.text.chunks(CODES)) {
            write_font(doc, *id, text);
        }
        Ok(())
    }
}

/// Pieces that a reader selects as one. Everything that cannot be searched for is left out.
fn clusters(text: &str) -> Vec<String> {
    text.graphemes(true)
        .map(|g| g.chars().filter(|c| !c.is_control()).collect::<String>())
        .filter(|g| !g.trim().is_empty())
        .collect()
}

fn write_font(doc: &mut Doc, id: ObjectId, text: &[String]) {
    let data = empty_font();
    let len = data.len() as i64;
    let file = doc.add_stream(Dictionary::from_iter([("Length1", len.into())]), data);
    let base = "ScanText";
    let desc = doc.d.add_object(Dictionary::from_iter([
        ("Type", name("FontDescriptor")),
        ("FontName", name(base)),
        ("Flags", 4.into()),
        (
            "FontBBox",
            Object::Array(vec![0.into(), (-200).into(), 500.into(), 800.into()]),
        ),
        ("ItalicAngle", 0.into()),
        ("Ascent", 800.into()),
        ("Descent", (-200).into()),
        ("CapHeight", 800.into()),
        ("StemV", 80.into()),
        ("FontFile2", file.into()),
    ]));
    // Every character is drawn with the same empty glyph.
    let map = [0u8, 0].into_iter().chain([0, 1].repeat(text.len())).collect();
    let map = doc.add_stream(Dictionary::new(), map);
    let cid = doc.d.add_object(Dictionary::from_iter([
        ("Type", name("Font")),
        ("Subtype", name("CIDFontType2")),
        ("BaseFont", name(base)),
        ("DW", (WIDTH as i64).into()),
        ("FontDescriptor", desc.into()),
        ("CIDToGIDMap", map.into()),
        (
            "CIDSystemInfo",
            Object::Dictionary(Dictionary::from_iter([
                ("Registry", Object::string_literal("Adobe")),
                ("Ordering", Object::string_literal("Identity")),
                ("Supplement", 0.into()),
            ])),
        ),
    ]));
    let codes = text.iter().enumerate().map(|(i, t)| (i + 1, t.as_str()));
    let uni = doc.add_stream(Dictionary::new(), crate::font::unicode_map(codes));
    doc.d.objects.insert(
        id,
        Object::Dictionary(Dictionary::from_iter([
            ("Type", name("Font")),
            ("Subtype", name("Type0")),
            ("BaseFont", name(base)),
            ("Encoding", name("Identity-H")),
            ("DescendantFonts", Object::Array(vec![cid.into()])),
            ("ToUnicode", uni.into()),
        ])),
    );
}

/// The smallest TrueType file readers accept: no glyph paints anything.
fn empty_font() -> Vec<u8> {
    let w = |v: &[i32]| -> Vec<u8> { v.iter().flat_map(|n| (*n as i16).to_be_bytes()).collect() };
    // Version, revision, checksum, magic, flags, units, dates, box, style, smallest size, direction, formats.
    let mut head = w(&[
        1, 0, 1, 0, 0, 0, 0x5F0F, 0x3CF5, 0, 1000, 0, 0, 0, 0, 0, 0, 0, 0, 0, -200, 500, 800, 0, 3, 2, 0, 0,
    ]);
    let tables = |head: &[u8]| -> Vec<([u8; 4], Vec<u8>)> {
        vec![
            // Two lone points draw nothing, but give the letter a size. Without one, readers skip turned text.
            (
                *b"glyf",
                w(&[2, 0, -200, 500, 800, 0, 1, 0, 0x0101, 0, 500, -200, 1000]),
            ),
            (*b"head", head.to_vec()),
            (
                *b"hhea",
                w(&[1, 0, 800, -200, 0, 500, 0, 0, 500, 1, 0, 0, 0, 0, 0, 0, 0, 2]),
            ),
            (*b"hmtx", w(&[500, 0, 500, 0])),
            (*b"loca", w(&[0, 0, 13])),
            (*b"maxp", w(&[1, 0, 2, 2, 2, 0, 0, 1, 0, 0, 0, 0, 0, 0, 0, 0])),
        ]
    };
    let sum = |b: &[u8]| {
        b.chunks(4).fold(0u32, |s, c| {
            let mut q = [0; 4];
            q[..c.len()].copy_from_slice(c);
            s.wrapping_add(u32::from_be_bytes(q))
        })
    };
    let build = |t: &[([u8; 4], Vec<u8>)]| {
        let mut out = vec![0, 1, 0, 0];
        out.extend(w(&[t.len() as i32, 64, 2, t.len() as i32 * 16 - 64]));
        let mut at = 12 + 16 * t.len();
        for (tag, d) in t {
            out.extend(tag);
            for n in [sum(d), at as u32, d.len() as u32] {
                out.extend(n.to_be_bytes());
            }
            at += d.len().next_multiple_of(4);
        }
        for (_, d) in t {
            out.extend(d);
            out.resize(out.len().next_multiple_of(4), 0);
        }
        out
    };
    let whole = 0xB1B0_AFBAu32.wrapping_sub(sum(&build(&tables(&head))));
    head[8..12].copy_from_slice(&whole.to_be_bytes());
    build(&tables(&head))
}
