//! The text of a file exactly as it was, and the ways to count places in it.
//!
//! Offsets are bytes of `text()`, which starts after a byte order mark. Line ends, trailing spaces and
//! everything else stay in the text as they are. A file that was not changed gives back its own bytes.
use ff_core::{FfError, MdEncoding, OffsetUnit, Result};
use unicode_segmentation::{GraphemeCursor, UnicodeSegmentation};

/// The largest document that is read.
pub const LARGEST: usize = 64 << 20;
/// Distance between places whose count in other units is remembered.
const STEP: usize = 4096;

/// What the bytes that Western European text leaves open stand for. Every byte has a letter of its own, so
/// a file read this way can be written back whatever it was.
const WESTERN: [char; 32] = [
    '€', '\u{81}', '‚', 'ƒ', '„', '…', '†', '‡', 'ˆ', '‰', 'Š', '‹', 'Œ', '\u{8D}', 'Ž', '\u{8F}', '\u{90}', '‘', '’',
    '“', '”', '•', '–', '—', '˜', '™', 'š', '›', 'œ', '\u{9D}', 'ž', 'Ÿ',
];

#[derive(Debug, Clone, PartialEq)]
pub struct Source {
    original: Vec<u8>,
    text: String,
    encoding: MdEncoding,
    mark: bool,
    changed: bool,
    /// Whether a guessed encoding was confirmed.
    agreed: bool,
}
impl Source {
    /// Reads a file. UTF-8 and UTF-16 are certain; anything else is a guess that is reported by `guessed`.
    pub fn open(bytes: &[u8]) -> Result<Self> {
        if bytes.len() > LARGEST {
            return Err(FfError::invalid("the document is larger than 64 MB"));
        }
        let wide = |rest: &[u8], big: bool| {
            let units = rest.as_chunks::<2>().0.iter().map(|c| {
                if big {
                    u16::from_be_bytes(*c)
                } else {
                    u16::from_le_bytes(*c)
                }
            });
            let text = rest
                .len()
                .is_multiple_of(2)
                .then(|| char::decode_utf16(units).collect::<std::result::Result<_, _>>());
            text.and_then(std::result::Result::ok)
                .ok_or_else(|| FfError::damaged("the text is damaged and cannot be read without loss"))
        };
        let (text, encoding, mark) = match bytes {
            [0xEF, 0xBB, 0xBF, rest @ ..] if std::str::from_utf8(rest).is_ok() => {
                (String::from_utf8_lossy(rest).into_owned(), MdEncoding::Utf8, true)
            }
            [0xFF, 0xFE, rest @ ..] => (wide(rest, false)?, MdEncoding::Utf16Le, true),
            [0xFE, 0xFF, rest @ ..] => (wide(rest, true)?, MdEncoding::Utf16Be, true),
            _ => match std::str::from_utf8(bytes) {
                Ok(t) => (t.to_owned(), MdEncoding::Utf8, false),
                Err(_) if bytes.contains(&0) => return Err(FfError::unsupported("this kind of file")),
                Err(_) => {
                    let letter = |b: &u8| match b {
                        0x80..=0x9F => WESTERN[*b as usize - 0x80],
                        b => *b as char,
                    };
                    (bytes.iter().map(letter).collect(), MdEncoding::Western, false)
                }
            },
        };
        if text.len() > LARGEST {
            return Err(FfError::invalid("the document is larger than 64 MB"));
        }
        Ok(Self {
            original: bytes.to_vec(),
            text,
            encoding,
            mark,
            changed: false,
            agreed: false,
        })
    }
    pub fn text(&self) -> &str {
        &self.text
    }
    pub fn encoding(&self) -> MdEncoding {
        self.encoding
    }
    pub fn changed(&self) -> bool {
        self.changed
    }
    /// The encoding is only likely. Changes are refused until a person agrees to it or to UTF-8.
    pub fn guessed(&self) -> bool {
        self.encoding == MdEncoding::Western && !self.agreed
    }
    /// A person confirmed what is shown. `utf8` writes the file as UTF-8 from now on.
    pub fn agree(&mut self, utf8: bool) {
        self.agreed = true;
        if utf8 && self.encoding != MdEncoding::Utf8 {
            (self.encoding, self.mark, self.changed) = (MdEncoding::Utf8, false, true);
        }
    }
    /// The bytes to save. They are the ones that were opened when nothing was changed.
    pub fn save(&self) -> Result<Vec<u8>> {
        if !self.changed {
            return Ok(self.original.clone());
        }
        let wide = |mark: [u8; 2], f: fn(u16) -> [u8; 2]| {
            mark.into_iter()
                .chain(self.text.encode_utf16().flat_map(f))
                .collect::<Vec<u8>>()
        };
        Ok(match self.encoding {
            MdEncoding::Utf8 => {
                let mark: &[u8] = if self.mark { b"\xEF\xBB\xBF" } else { b"" };
                [mark, self.text.as_bytes()].concat()
            }
            MdEncoding::Utf16Le => wide([0xFF, 0xFE], u16::to_le_bytes),
            MdEncoding::Utf16Be => wide([0xFE, 0xFF], u16::to_be_bytes),
            MdEncoding::Western => {
                let byte = |c: char| match WESTERN.iter().position(|w| *w == c) {
                    Some(i) => Ok(0x80 + i as u8),
                    None => u8::try_from(c as u32).map_err(|_| {
                        FfError::invalid(format!("this file cannot hold “{c}” unless it is saved as UTF-8"))
                    }),
                };
                self.text.chars().map(byte).collect::<Result<_>>()?
            }
        })
    }
    /// Line end used most, for lines a command adds.
    pub fn line_end(&self) -> &'static str {
        let crlf = self.text.matches("\r\n").count();
        let all = self.text.matches('\n').count();
        if crlf * 2 > all {
            "\r\n"
        } else if all == 0 && self.text.contains('\r') {
            "\r"
        } else {
            "\n"
        }
    }
    /// Puts other text in its place. The encoding and the byte order mark stay.
    pub fn put(&mut self, text: String) -> Result<()> {
        if self.guessed() {
            return Err(FfError::invalid("confirm the encoding of this file before changing it"));
        }
        if text.len() > LARGEST {
            return Err(FfError::invalid("the document is larger than 64 MB"));
        }
        self.changed |= text != self.text;
        self.text = text;
        Ok(())
    }
}

/// Counts lines and units of a text. Any offset may be asked for; one inside a letter counts as its start.
#[derive(Debug, Clone)]
pub struct Offsets<'a> {
    text: &'a str,
    /// Starts of lines, in bytes.
    lines: Vec<u32>,
    /// Bytes and UTF-16 units before every so many bytes.
    marks: Vec<(u32, u32)>,
}
impl<'a> Offsets<'a> {
    pub fn new(text: &'a str) -> Self {
        let mut lines = vec![0];
        let b = text.as_bytes();
        for (i, c) in b.iter().enumerate() {
            if *c == b'\n' || *c == b'\r' && b.get(i + 1) != Some(&b'\n') {
                lines.push(i as u32 + 1);
            }
        }
        let mut marks = vec![(0, 0)];
        let mut units = 0;
        for (i, c) in text.char_indices() {
            if i >= marks.len() * STEP {
                marks.push((i as u32, units));
            }
            units += c.len_utf16() as u32;
        }
        Self { text, lines, marks }
    }
    /// The start of the letter an offset is in.
    pub fn whole(&self, byte: usize) -> usize {
        let mut b = byte.min(self.text.len());
        while !self.text.is_char_boundary(b) {
            b -= 1;
        }
        b
    }
    pub fn utf16(&self, byte: usize) -> usize {
        let byte = self.whole(byte);
        let m = self.marks[self.marks.partition_point(|m| m.0 as usize <= byte) - 1];
        m.1 as usize + self.text[m.0 as usize..byte].encode_utf16().count()
    }
    pub fn byte(&self, utf16: usize) -> usize {
        let m = self.marks[self.marks.partition_point(|m| m.1 as usize <= utf16) - 1];
        let mut units = m.1 as usize;
        for (i, c) in self.text[m.0 as usize..].char_indices() {
            if units + c.len_utf16() > utf16 {
                return m.0 as usize + i;
            }
            units += c.len_utf16();
        }
        self.text.len()
    }
    pub fn to_byte(&self, at: usize, unit: OffsetUnit) -> usize {
        match unit {
            OffsetUnit::Utf8 => self.whole(at),
            OffsetUnit::Utf16 => self.byte(at),
        }
    }
    pub fn of_byte(&self, at: usize, unit: OffsetUnit) -> usize {
        match unit {
            OffsetUnit::Utf8 => at,
            OffsetUnit::Utf16 => self.utf16(at),
        }
    }
    /// Letters as a reader sees them before a place.
    pub fn graphemes(&self, byte: usize) -> usize {
        self.text[..self.whole(byte)].graphemes(true).count()
    }
    /// The place after so many letters.
    pub fn after_graphemes(&self, count: usize) -> usize {
        self.text
            .grapheme_indices(true)
            .nth(count)
            .map_or(self.text.len(), |g| g.0)
    }
    pub fn next_grapheme(&self, byte: usize) -> usize {
        let at = self.whole(byte);
        GraphemeCursor::new(at, self.text.len(), true)
            .next_boundary(self.text, 0)
            .ok()
            .flatten()
            .unwrap_or(self.text.len())
    }
    pub fn previous_grapheme(&self, byte: usize) -> usize {
        let at = self.whole(byte);
        GraphemeCursor::new(at, self.text.len(), true)
            .prev_boundary(self.text, 0)
            .ok()
            .flatten()
            .unwrap_or(0)
    }
    pub fn lines(&self) -> usize {
        self.lines.len()
    }
    /// The number of a line, counted from 0.
    pub fn line(&self, byte: usize) -> usize {
        self.lines.partition_point(|l| *l as usize <= byte) - 1
    }
    /// Where a line starts, and where it ends without its line end.
    pub fn span(&self, line: usize) -> (usize, usize) {
        let start = self.lines.get(line).map_or(self.text.len(), |l| *l as usize);
        let end = self.lines.get(line + 1).map_or(self.text.len(), |l| *l as usize);
        (
            start,
            start + self.text[start..end].trim_end_matches(['\n', '\r']).len(),
        )
    }
    /// Line and column as people count them, from 1.
    pub fn position(&self, byte: usize) -> (u32, u32) {
        let at = self.whole(byte);
        let line = self.line(at);
        let from = self.lines[line] as usize;
        // A line without an end could make this slow for thousands of messages.
        let column = if at - from > 20_000 {
            self.text[from..at].chars().count()
        } else {
            self.text[from..at].graphemes(true).count()
        };
        (line as u32 + 1, column as u32 + 1)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn places_agree_in_every_unit() {
        let t = "a👩‍👩‍👧é\r\nবাংলা कि\rنص\n漢字";
        let o = Offsets::new(t);
        for (i, _) in t.char_indices().chain([(t.len(), ' ')]) {
            assert_eq!(o.utf16(i), t[..i].encode_utf16().count());
            assert_eq!(o.byte(o.utf16(i)), i);
        }
        // Half of a pair belongs to the letter it starts.
        assert_eq!(o.byte(2), 1);
        assert_eq!(o.lines(), 4);
        assert_eq!(o.next_grapheme(1), t.find('é').unwrap());
        assert_eq!(o.previous_grapheme(t.find('é').unwrap()), 1);
        assert_eq!(o.position(t.find('é').unwrap()), (1, 3));
        assert_eq!(o.position(t.find('字').unwrap()), (4, 2));
        assert_eq!(
            o.after_graphemes(o.graphemes(t.find('漢').unwrap())),
            t.find('漢').unwrap()
        );
        assert_eq!(&t[o.span(0).0..o.span(0).1], "a👩‍👩‍👧é");
        let long = "x𝄞é".repeat(5000);
        let o = Offsets::new(&long);
        for i in (0..long.len()).filter(|i| long.is_char_boundary(*i)).step_by(97) {
            assert_eq!((o.utf16(i), o.byte(o.utf16(i))), (long[..i].encode_utf16().count(), i));
        }
    }
    #[test]
    fn every_encoding_is_written_back_as_it_was() {
        let all: Vec<u8> = (1..=255).collect();
        let s = Source::open(&all).unwrap();
        assert!(s.guessed());
        assert_eq!(s.save().unwrap(), all);
        let mut t = s.clone();
        assert!(t.put("x".into()).is_err(), "a guess is not written without consent");
        t.agree(false);
        t.put(t.text().to_owned() + "é").unwrap();
        assert_eq!(t.save().unwrap(), [&all[..], b"\xE9"].concat());
        t.put("漢".into()).unwrap();
        assert!(t.save().is_err(), "a letter the file cannot hold is not replaced");
        t.agree(true);
        assert_eq!(t.save().unwrap(), "漢".as_bytes());
        for (mark, big) in [([0xFF, 0xFE], false), ([0xFE, 0xFF], true)] {
            let two = |c: u16| if big { c.to_be_bytes() } else { c.to_le_bytes() };
            let b: Vec<u8> = mark
                .into_iter()
                .chain("# é𝄞\r\n".encode_utf16().flat_map(two))
                .collect();
            let mut s = Source::open(&b).unwrap();
            assert_eq!((s.text(), s.save().unwrap()), ("# é𝄞\r\n", b.clone()));
            s.put("# é𝄞\r\nx".into()).unwrap();
            let more: Vec<u8> = b.iter().copied().chain(two('x' as u16)).collect();
            assert_eq!(s.save().unwrap(), more);
        }
        assert!(Source::open(b"\xFF\xFEa").is_err());
        assert!(Source::open(b"\xC3\x00").is_err());
    }
}
