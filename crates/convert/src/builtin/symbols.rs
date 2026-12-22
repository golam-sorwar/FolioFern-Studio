//! Letters of symbol fonts as the characters they show.

const GREEK: &str = "ΑΒΧΔΕΦΓΗΙϑΚΛΜΝΟΠΘΡΣΤΥςΩΞΨΖ";
const GREEK_SMALL: &str = "αβχδεφγηιϕκλμνοπθρστυϖωξψζ";
const SYMBOL: [(u8, char); 58] = [
    (0x22, '∀'),
    (0x24, '∃'),
    (0x27, '∋'),
    (0x2A, '∗'),
    (0x2D, '−'),
    (0x40, '≅'),
    (0x5C, '∴'),
    (0x5E, '⊥'),
    (0x7E, '∼'),
    (0xA0, '€'),
    (0xA2, '′'),
    (0xA3, '≤'),
    (0xA4, '⁄'),
    (0xA5, '∞'),
    (0xA6, 'ƒ'),
    (0xA7, '♣'),
    (0xA8, '♦'),
    (0xA9, '♥'),
    (0xAA, '♠'),
    (0xAB, '↔'),
    (0xAC, '←'),
    (0xAD, '↑'),
    (0xAE, '→'),
    (0xAF, '↓'),
    (0xB0, '°'),
    (0xB1, '±'),
    (0xB2, '″'),
    (0xB3, '≥'),
    (0xB4, '×'),
    (0xB6, '∂'),
    (0xB7, '•'),
    (0xB8, '÷'),
    (0xB9, '≠'),
    (0xBA, '≡'),
    (0xBB, '≈'),
    (0xBC, '…'),
    (0xC5, '⊕'),
    (0xC6, '∅'),
    (0xC7, '∩'),
    (0xC8, '∪'),
    (0xCC, '⊂'),
    (0xCD, '⊆'),
    (0xCE, '∈'),
    (0xCF, '∉'),
    (0xD0, '∠'),
    (0xD1, '∇'),
    (0xD2, '®'),
    (0xD3, '©'),
    (0xD4, '™'),
    (0xD5, '∏'),
    (0xD6, '√'),
    (0xD7, '⋅'),
    (0xD9, '∧'),
    (0xDA, '∨'),
    (0xDB, '⇔'),
    (0xDE, '⇒'),
    (0xE5, '∑'),
    (0xF2, '∫'),
];
const WINGDINGS: [(u8, char); 47] = [
    (0x22, '✂'),
    (0x28, '☎'),
    (0x2A, '✉'),
    (0x46, '☞'),
    (0x4A, '☺'),
    (0x4C, '☹'),
    (0x52, '☼'),
    (0x6C, '●'),
    (0x6D, '❍'),
    (0x6E, '■'),
    (0x6F, '□'),
    (0x70, '□'),
    (0x71, '❑'),
    (0x72, '❒'),
    (0x73, '◆'),
    (0x74, '◆'),
    (0x75, '◆'),
    (0x76, '❖'),
    (0x77, '◆'),
    (0x78, '☒'),
    (0x9E, '·'),
    (0x9F, '•'),
    (0xA0, '▪'),
    (0xA1, '○'),
    (0xA2, '○'),
    (0xA3, '○'),
    (0xA4, '◉'),
    (0xA7, '▪'),
    (0xA8, '□'),
    (0xAA, '✦'),
    (0xAB, '★'),
    (0xD8, '➢'),
    (0xDC, '➲'),
    (0xDF, '←'),
    (0xE0, '→'),
    (0xE1, '↑'),
    (0xE2, '↓'),
    (0xE7, '←'),
    (0xE8, '➔'),
    (0xE9, '↑'),
    (0xEA, '↓'),
    (0xF0, '⇨'),
    (0xF3, '⇔'),
    (0xFB, '✗'),
    (0xFC, '✓'),
    (0xFD, '☒'),
    (0xFE, '☑'),
];

/// Whether a font draws symbols instead of letters.
pub fn is_symbolic(font: &str) -> bool {
    let f = font.to_ascii_lowercase();
    f == "symbol" || f.starts_with("wingdings") || f == "webdings"
}
/// The sign of a list, whose font may be an ordinary one.
pub fn sign(font: &str, text: &str) -> String {
    let own = |c: char| matches!(c as u32, 0xF020..=0xF0FF);
    if is_symbolic(font) {
        plain(font, text)
    } else {
        text.chars().map(|c| if own(c) { '•' } else { c }).collect()
    }
}
/// Text set in a symbol font, as ordinary characters.
pub fn plain(font: &str, text: &str) -> String {
    let f = font.to_ascii_lowercase();
    let one = |c: char| {
        let code = match c as u32 {
            v @ 0xF020..=0xF0FF => v - 0xF000,
            v @ 0x20..=0xFF => v,
            _ => return c,
        } as u8;
        let of = |t: &[(u8, char)]| t.iter().find(|p| p.0 == code).map(|p| p.1);
        let known = match f.as_str() {
            "symbol" => match code {
                b'A'..=b'Z' => GREEK.chars().nth((code - b'A') as usize),
                b'a'..=b'z' => GREEK_SMALL.chars().nth((code - b'a') as usize),
                _ => of(&SYMBOL),
            },
            "wingdings" => of(&WINGDINGS),
            "wingdings 2" => match code {
                0x4F | 0x50 => Some(if code == 0x50 { '✓' } else { '✗' }),
                0x52 => Some('☑'),
                0x54 => Some('☒'),
                0x97 | 0x98 => Some('●'),
                0xA2 | 0xA3 => Some(if code == 0xA2 { '■' } else { '□' }),
                _ => None,
            },
            "wingdings 3" => match code {
                0x7D | 0x75 => Some('▶'),
                0x84 => Some('◀'),
                0x70 => Some('▲'),
                0x71 => Some('▼'),
                _ => None,
            },
            _ => None,
        };
        // Other codes of a picture font have no meaning elsewhere, but a mark must stay visible.
        known.unwrap_or(if code == 0x20 {
            ' '
        } else if f == "symbol" && code < 0x80 {
            code as char
        } else {
            '•'
        })
    };
    text.chars().map(one).collect()
}

#[cfg(test)]
mod tests {
    #[test]
    fn bullets_and_greek_letters_become_characters() {
        assert_eq!(super::plain("Symbol", "\u{F0B7}ab"), "•αβ");
        assert_eq!(super::plain("Wingdings", "\u{F0A7}\u{FC}"), "▪✓");
    }
}
