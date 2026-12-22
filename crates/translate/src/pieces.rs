//! Cuts text into the word pieces of a vocabulary file, and puts pieces together again.
//! Reads the published format of SentencePiece vocabularies with single-piece scores.
use crate::Error;
use std::collections::HashMap;

const SPACE: char = '\u{2581}';

pub struct Pieces {
    names: Vec<Name>,
    ids: HashMap<Box<str>, (u32, f32)>,
    longest: usize,
    bytes: Vec<u32>,
    unknown: (u32, f32),
    pub end: u32,
    rules: Rules,
}
enum Name {
    Text(Box<str>),
    Byte(u8),
    Nothing,
}

/// Fields of one message: number, and either a value or the bytes of a part.
fn fields(b: &[u8]) -> impl Iterator<Item = Option<(u32, u64, &[u8])>> {
    let mut at = 0;
    std::iter::from_fn(move || {
        if at >= b.len() {
            return None;
        }
        let r = (|| {
            let key = varint(b, &mut at)?;
            let field = u32::try_from(key >> 3).ok()?;
            let mut take = |n: usize| {
                let s = b.get(at..at.checked_add(n)?)?;
                at += n;
                Some(s)
            };
            match key & 7 {
                0 => Some((field, varint(b, &mut at)?, &b[..0])),
                1 => take(8).map(|s| (field, 0, s)),
                2 => {
                    let n = usize::try_from(varint(b, &mut at)?).ok()?;
                    let s = b.get(at..at.checked_add(n)?)?;
                    at += n;
                    Some((field, 0, s))
                }
                5 => take(4).map(|s| (field, 0, s)),
                _ => None,
            }
        })();
        if r.is_none() {
            at = b.len();
        }
        Some(r)
    })
}
fn varint(b: &[u8], at: &mut usize) -> Option<u64> {
    let mut v = 0u64;
    for i in 0..10 {
        let x = *b.get(*at)?;
        *at += 1;
        v |= ((x & 127) as u64) << (7 * i);
        if x < 128 {
            return Some(v);
        }
    }
    None
}

impl Pieces {
    pub fn read(b: &[u8]) -> Result<Self, Error> {
        let bad = || Error("this is not a vocabulary");
        let mut p = Self {
            names: vec![],
            ids: HashMap::new(),
            longest: 0,
            bytes: vec![u32::MAX; 256],
            unknown: (u32::MAX, 0.0),
            end: u32::MAX,
            rules: Rules::default(),
        };
        let mut lowest = 0f32;
        for f in fields(b) {
            let (field, _, part) = f.ok_or_else(bad)?;
            match field {
                1 => {
                    let (mut text, mut score, mut kind) = ("", 0f32, 1);
                    for f in fields(part) {
                        match f.ok_or_else(bad)? {
                            (1, _, t) => text = std::str::from_utf8(t).map_err(|_| bad())?,
                            (2, _, s) => score = f32::from_le_bytes(s.try_into().map_err(|_| bad())?),
                            (3, k, _) => kind = k,
                            _ => {}
                        }
                    }
                    let id = p.names.len() as u32;
                    if id >= 1 << 20 || !score.is_finite() {
                        return Err(bad());
                    }
                    p.names.push(match kind {
                        1 => {
                            lowest = lowest.min(score);
                            p.longest = p.longest.max(text.chars().count());
                            p.ids.insert(text.into(), (id, score));
                            Name::Text(text.into())
                        }
                        6 => {
                            let x = text
                                .strip_prefix("<0x")
                                .and_then(|t| u8::from_str_radix(t.get(..2)?, 16).ok());
                            let x = x.ok_or_else(bad)?;
                            p.bytes[x as usize] = id;
                            Name::Byte(x)
                        }
                        2 => {
                            p.unknown.0 = id;
                            Name::Nothing
                        }
                        3 if text == "</s>" => {
                            p.end = id;
                            Name::Nothing
                        }
                        // Marks for special uses never come from the text of a document.
                        _ => Name::Nothing,
                    });
                }
                2 => {
                    for f in fields(part) {
                        // Only the kind with single-piece scores is used by the published models.
                        if matches!(f.ok_or_else(bad)?, (3, k, _) if k != 1) {
                            return Err(Error("this kind of vocabulary is not supported"));
                        }
                    }
                }
                3 => {
                    for f in fields(part) {
                        match f.ok_or_else(bad)? {
                            (2, _, m) => p.rules = Rules::read(m).ok_or_else(bad)?,
                            (3..=5, 0, _) => return Err(Error("this kind of vocabulary is not supported")),
                            _ => {}
                        }
                    }
                }
                _ => {}
            }
        }
        if p.ids.is_empty() || p.end == u32::MAX || p.unknown.0 == u32::MAX {
            return Err(bad());
        }
        p.unknown.1 = lowest - 10.0;
        Ok(p)
    }
    pub fn count(&self) -> usize {
        self.names.len()
    }

    /// The most likely pieces of a text, without the mark for its end.
    pub fn encode(&self, text: &str) -> Vec<u32> {
        let text = self.rules.apply(text);
        let c: Vec<(usize, char)> = text.char_indices().collect();
        let at = |i: usize| c.get(i).map_or(text.len(), |x| x.0);
        // Best score to reach each letter, with the piece that ends there and where it starts.
        let mut best = vec![(f32::NEG_INFINITY, 0u32, 0usize); c.len() + 1];
        best[0].0 = 0.0;
        for i in 0..c.len() {
            let here = best[i].0;
            let mut single = false;
            for n in 1..=self.longest.min(c.len() - i) {
                if let Some((id, score)) = self.ids.get(&text[at(i)..at(i + n)]) {
                    single |= n == 1;
                    if here + score > best[i + n].0 {
                        best[i + n] = (here + score, *id, i);
                    }
                }
            }
            if !single && here + self.unknown.1 > best[i + 1].0 {
                best[i + 1] = (here + self.unknown.1, self.unknown.0, i);
            }
        }
        let (mut out, mut i) = (vec![], c.len());
        while i > 0 {
            let (_, id, from) = best[i];
            if id == self.unknown.0 {
                for b in text[at(from)..at(i)].bytes().rev() {
                    let x = self.bytes[b as usize];
                    out.push(if x == u32::MAX { id } else { x });
                }
            } else {
                out.push(id);
            }
            i = from;
        }
        out.reverse();
        out
    }

    pub fn decode(&self, ids: &[u32]) -> String {
        let mut b = vec![];
        for i in ids {
            match self.names.get(*i as usize) {
                Some(Name::Text(t)) => b.extend_from_slice(t.as_bytes()),
                Some(Name::Byte(x)) => b.push(*x),
                _ => {}
            }
        }
        String::from_utf8_lossy(&b).replace(SPACE, " ").trim().to_owned()
    }
}

/// How letters are made alike before they are looked up: a tree of byte sequences and what replaces them.
#[derive(Default)]
struct Rules {
    tree: Vec<u32>,
    texts: Vec<u8>,
}
impl Rules {
    fn read(b: &[u8]) -> Option<Self> {
        if b.is_empty() {
            return Some(Self::default());
        }
        let n = u32::from_le_bytes(b.get(..4)?.try_into().ok()?) as usize;
        let t = b.get(4..4usize.checked_add(n)?)?;
        Some(Self {
            tree: t
                .as_chunks::<4>()
                .0
                .iter()
                .map(|c| u32::from_le_bytes([c[0], c[1], c[2], c[3]]))
                .collect(),
            texts: b[4 + n..].to_vec(),
        })
    }
    /// The longest rule at the start of a text: how many bytes it covers and what stands for them.
    fn first(&self, s: &str) -> Option<(usize, &str)> {
        let offset = |u: u32| ((u >> 10) << ((u & (1 << 9)) >> 6)) as usize;
        let mut at = offset(*self.tree.first()?);
        let mut found = None;
        for (i, b) in s.bytes().enumerate() {
            at ^= b as usize;
            let Some(u) = self.tree.get(at) else { break };
            if u & (1 << 31 | 0xFF) != b as u32 {
                break;
            }
            at ^= offset(*u);
            if u >> 8 & 1 == 1 {
                if let Some(v) = self.tree.get(at) {
                    found = Some((i + 1, (v & 0x7FFF_FFFF) as usize));
                }
            }
        }
        let (n, from) = found?;
        let t = self.texts.get(from..)?;
        let t = &t[..t.iter().position(|b| *b == 0)?];
        s.is_char_boundary(n).then_some((n, std::str::from_utf8(t).ok()?))
    }
    fn apply(&self, s: &str) -> String {
        let mut o = String::with_capacity(s.len() + 8);
        let mut rest = s;
        while let Some(c) = rest.chars().next() {
            let (n, t) = self.first(rest).unwrap_or((c.len_utf8(), &rest[..c.len_utf8()]));
            for c in t.chars() {
                // Each word starts with a visible space, and several spaces are one.
                if c != ' ' {
                    if o.is_empty() {
                        o.push(SPACE);
                    }
                    o.push(c);
                } else if !o.is_empty() && !o.ends_with(SPACE) {
                    o.push(SPACE);
                }
            }
            rest = &rest[n..];
        }
        while o.ends_with(SPACE) {
            o.pop();
        }
        o
    }
}

#[cfg(test)]
pub mod tests {
    use super::*;
    fn part(field: u8, b: &[u8]) -> Vec<u8> {
        assert!(b.len() < 128);
        [&[field << 3 | 2, b.len() as u8], b].concat()
    }
    /// A tiny vocabulary: the end, the unknown mark, 256 bytes and the given pieces.
    pub fn vocabulary(words: &[(&str, f32)]) -> Vec<u8> {
        let one = |t: &str, s: f32, k: u8| {
            part(
                1,
                &[
                    part(1, t.as_bytes()),
                    [&[2 << 3 | 5][..], &s.to_le_bytes()].concat(),
                    vec![3 << 3, k],
                ]
                .concat(),
            )
        };
        let mut b = [one("</s>", 0.0, 3), one("<unk>", 0.0, 2)].concat();
        (0..=255).for_each(|i| b.extend(one(&format!("<0x{i:02X}>"), 0.0, 6)));
        words.iter().for_each(|(w, s)| b.extend(one(w, *s, 1)));
        b
    }
    #[test]
    fn the_most_likely_pieces_win_and_unknown_letters_survive() {
        let p = Pieces::read(&vocabulary(&[
            ("▁the", -2.0),
            ("▁", -3.0),
            ("t", -4.0),
            ("h", -4.0),
            ("e", -4.0),
            ("▁them", -9.0),
            ("m", -3.0),
        ]))
        .unwrap();
        let names = |s: &str| p.encode(s).iter().map(|i| p.decode(&[*i])).collect::<Vec<_>>();
        assert_eq!(names("  the   them "), ["the", "the", "m"]);
        for s in ["the 7 ü them", "সে the", "🙂"] {
            assert_eq!(p.decode(&p.encode(s)), s, "nothing is lost");
        }
        assert!(p.encode("   ").is_empty());
    }
    #[test]
    fn damaged_vocabularies_are_refused() {
        let good = vocabulary(&[("▁a", -1.0)]);
        assert!(Pieces::read(&good).is_ok());
        for cut in [1, good.len() / 2, good.len() - 1] {
            assert!(Pieces::read(&good[..cut]).is_err());
        }
        assert!(Pieces::read(b"").is_err() && Pieces::read(&[0xFF; 64]).is_err());
    }
}
