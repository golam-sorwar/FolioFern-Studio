//! Pictures with one bit for each point: black-and-white scans, faxes and stencils.
use crate::{
    doc::{num, Doc},
    images,
};
use fax::{decoder, encoder::Encoder, Color, VecWriter};
use image::GrayImage;
use lopdf::{Dictionary, Object, Stream};

/// The fax encoding counts in 16 bits and adds two positions of a line.
const WIDEST: u32 = 32_000;
const TALLEST: u32 = 65_000;

/// Rows of packed samples, each starting on a whole byte. The bits are as stored, whatever they mean.
#[derive(Clone, PartialEq)]
pub struct Bits {
    pub w: u32,
    pub h: u32,
    pub data: Vec<u8>,
}
fn stride(w: u32) -> usize {
    (w as usize).div_ceil(8)
}

impl Bits {
    fn get(&self, x: u32, y: u32) -> bool {
        self.data[y as usize * stride(self.w) + x as usize / 8] >> (7 - x % 8) & 1 == 1
    }
    /// Clears what pads the last byte of a row, so that equal pictures have equal bytes.
    fn trim(mut self) -> Self {
        let spare = stride(self.w) * 8 - self.w as usize;
        if spare > 0 {
            for row in self.data.chunks_mut(stride(self.w)) {
                if let Some(b) = row.last_mut() {
                    *b &= 0xFFu8 << spare;
                }
            }
        }
        self
    }
    pub fn from_grey(g: &GrayImage) -> Self {
        let (w, h) = g.dimensions();
        let mut data = vec![0u8; stride(w) * h as usize];
        for (y, row) in g.as_raw().chunks_exact(w.max(1) as usize).enumerate() {
            for (x, v) in row.iter().enumerate() {
                data[y * stride(w) + x / 8] |= (v >> 7) << (7 - x % 8);
            }
        }
        Self { w, h, data }
    }
    pub fn grey(&self) -> GrayImage {
        GrayImage::from_fn(self.w, self.h, |x, y| {
            image::Luma([if self.get(x, y) { 255 } else { 0 }])
        })
    }
}

/// Settings of a stream that holds exactly one fax encoding, as far as this program can read it.
fn settings(doc: &Doc, s: &Stream) -> Option<(u32, bool)> {
    let p = doc.key(&s.dict, "DecodeParms").or_else(|| doc.key(&s.dict, "DP"))?;
    let p = match p {
        Object::Array(a) if a.len() == 1 => doc.get(&a[0]),
        p => p,
    }
    .as_dict()
    .ok()?;
    let yes = |k: &str| matches!(doc.key(p, k), Some(Object::Boolean(true)));
    if doc.key(p, "K").and_then(num)? >= 0.0 || yes("EncodedByteAlign") || yes("EndOfLine") {
        return None;
    }
    let w = doc.key(p, "Columns").and_then(num).unwrap_or(1728.0);
    ((1.0..=WIDEST as f64).contains(&w)).then_some((w as u32, yes("BlackIs1")))
}
pub fn is_fax(filter: &str) -> bool {
    matches!(filter, "CCITTFaxDecode" | "CCF")
}

/// Samples of a stream in fax group 4, the usual packing of black-and-white scans.
pub fn decode_fax(doc: &Doc, s: &Stream, w: u32, h: u32) -> Option<Vec<u8>> {
    let (columns, black_is_one) = settings(doc, s)?;
    if columns != w || h == 0 || h > TALLEST {
        return None;
    }
    let row = stride(w);
    let size = row.checked_mul(h as usize).filter(|n| *n <= crate::doc::STREAM_LIMIT)?;
    let mut data = Vec::with_capacity(size);
    decoder::decode_g4(s.content.iter().copied(), w as u16, Some(h as u16), |line| {
        let at = data.len();
        // White first; every second stretch is black.
        data.resize(at + row, if black_is_one { 0 } else { 0xFF });
        for run in line.chunks(2) {
            let to = run.get(1).map_or(w, |t| *t as u32).min(w);
            for x in run[0] as u32..to {
                data[at + x as usize / 8] ^= 0x80 >> (x % 8);
            }
        }
    })?;
    (data.len() == size).then(|| Bits { w, h, data }.trim().data)
}

/// The samples of a picture with one bit for each point.
pub fn read(doc: &Doc, s: &Stream) -> Option<Bits> {
    let g = |k: &str| doc.key(&s.dict, k).and_then(num).unwrap_or(0.0) as u32;
    let mask = matches!(doc.key(&s.dict, "ImageMask"), Some(Object::Boolean(true)));
    let (w, h, bits) = (g("Width"), g("Height"), g("BitsPerComponent"));
    let f = images::filter(doc, s);
    if w == 0 || h == 0 || !(bits == 1 || bits == 0 && (mask || is_fax(&f))) {
        return None;
    }
    if !mask && images::components(doc, s) != Some(1) {
        return None;
    }
    let size = stride(w).checked_mul(h as usize)?;
    if size > crate::doc::STREAM_LIMIT {
        return None;
    }
    let data = if is_fax(&f) {
        decode_fax(doc, s, w, h)?
    } else if images::plain_packing(&f) {
        let mut b = s.get_plain_content_with_limit(crate::doc::STREAM_LIMIT).ok()?;
        if b.len() < size {
            return None;
        }
        b.truncate(size);
        b
    } else {
        return None;
    };
    Some(Bits { w, h, data }.trim())
}

/// Fax group 4, checked by reading it back. The rarer value is written as black, which packs better.
fn fax(b: &Bits) -> Option<(Vec<u8>, bool)> {
    if b.w > WIDEST || b.h > TALLEST {
        return None;
    }
    let ones: u64 = b.data.iter().map(|v| v.count_ones() as u64).sum();
    let black_is_one = ones * 2 <= b.w as u64 * b.h as u64;
    let mut e = Encoder::new(VecWriter::new());
    for y in 0..b.h {
        let line = (0..b.w).map(|x| {
            if b.get(x, y) == black_is_one {
                Color::Black
            } else {
                Color::White
            }
        });
        let Ok(()) = e.encode_line(line, b.w as u16);
    }
    let Ok(w) = e.finish();
    Some((w.finish(), black_is_one))
}

/// The smallest stream that holds exactly these samples, keeping everything else the dictionary says.
pub fn pack(doc: &Doc, dict: &Dictionary, b: &Bits) -> Option<Stream> {
    let mut d = dict.clone();
    for k in ["Filter", "DecodeParms", "DP", "Length", "DL"] {
        d.remove(k.as_bytes());
    }
    d.set("Width", b.w as i64);
    d.set("Height", b.h as i64);
    d.set("BitsPerComponent", 1);
    let mut flat = Stream::new(d.clone(), b.data.clone());
    flat.compress().ok()?;
    let Some((data, black_is_one)) = fax(b).filter(|f| f.0.len() + 64 < flat.content.len()) else {
        return Some(flat);
    };
    d.set("Filter", crate::doc::name("CCITTFaxDecode"));
    d.set(
        "DecodeParms",
        Object::Dictionary(Dictionary::from_iter([
            ("K", Object::from(-1)),
            ("Columns", (b.w as i64).into()),
            ("Rows", (b.h as i64).into()),
            ("BlackIs1", Object::Boolean(black_is_one)),
        ])),
    );
    let s = Stream::new(d, data).with_compression(false);
    let same = decode_fax(doc, &s, b.w, b.h).is_some_and(|x| x == b.data);
    Some(if same { s } else { flat })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn packed_bits_come_back_exactly() {
        let doc = Doc::blank();
        for (w, h) in [(1, 1), (7, 3), (8, 8), (65, 40), (2480, 60), (31_999, 3)] {
            for seed in 0..4u32 {
                let b = Bits::from_grey(&GrayImage::from_fn(w, h, |x, y| {
                    let on = match seed {
                        0 => false,
                        1 => true,
                        2 => (x / 13 + y / 5) % 3 == 0,
                        _ => (x.wrapping_mul(2_654_435_761) ^ y.wrapping_mul(40_503)).count_ones() % 2 == 0,
                    };
                    image::Luma([if on { 255 } else { 0 }])
                }));
                let (data, one) = fax(&b).unwrap();
                let d = Dictionary::from_iter([
                    ("Filter", crate::doc::name("CCITTFaxDecode")),
                    (
                        "DecodeParms",
                        Object::Dictionary(Dictionary::from_iter([
                            ("K", Object::from(-1)),
                            ("Columns", (w as i64).into()),
                            ("BlackIs1", Object::Boolean(one)),
                        ])),
                    ),
                ]);
                let s = Stream::new(d, data).with_compression(false);
                assert!(
                    decode_fax(&doc, &s, w, h).is_some_and(|x| x == b.data),
                    "{w} × {h}, {seed}"
                );
                // The wrong size or a cut stream is refused instead of filled in.
                assert!(decode_fax(&doc, &s, w + 1, h).is_none());
                let mut cut = s.clone();
                cut.content.truncate(1);
                assert!(h < 40 || decode_fax(&doc, &cut, w, h).is_none());
            }
        }
    }
}
