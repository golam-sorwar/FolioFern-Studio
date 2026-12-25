//! Strict text conversion and seekable log sections. Only complete records cross the bridge.
use ff_convert::devtools::text_tools::{decode_with_encoding, encode_with_encoding, TextEncoding as Enc};
use ff_core::{FfError, Result};
use serde_json::{json, Value};
use std::{
    fs::File,
    io::{Read, Seek, SeekFrom},
    path::Path,
};

const TYPES: [(&str, Enc, &[u8]); 5] = [
    ("utf-8", Enc::Utf8, b"\xef\xbb\xbf"),
    ("utf-16le", Enc::Utf16Le, b"\xff\xfe"),
    ("utf-16be", Enc::Utf16Be, b"\xfe\xff"),
    ("windows-1252", Enc::Windows1252, b""),
    ("iso-8859-1", Enc::Iso88591, b""),
];
const PAGE: usize = 256 * 1024;
const MAX_RECORD: usize = 1 << 20;
const LINES: usize = 2000;

fn encoding(params: &Value, header: &[u8]) -> Result<(&'static str, Enc, usize)> {
    let requested = params["encoding"].as_str().unwrap_or("auto");
    let found = TYPES
        .iter()
        .find(|(_, _, mark)| !mark.is_empty() && header.starts_with(mark));
    let selected = if requested == "auto" {
        found.unwrap_or(&TYPES[0])
    } else {
        TYPES
            .iter()
            .find(|(name, _, _)| *name == requested)
            .ok_or_else(|| FfError::invalid("Choose a supported encoding."))?
    };
    if found.is_some_and(|m| m.1 != selected.1) {
        return Err(FfError::invalid(
            "The file marker and encoding disagree. Choose Auto and reopen.",
        ));
    }
    Ok((selected.0, selected.1, found.map_or(0, |m| m.2.len())))
}
fn decode(data: &[u8], enc: Enc) -> Result<String> {
    let (text, warnings) = decode_with_encoding(data, enc)?;
    if !warnings.is_empty() || text.contains('\0') {
        return Err(FfError::invalid(
            "Cannot read this text without loss. Choose its file encoding and reopen.",
        ));
    }
    Ok(text)
}
pub fn open(path: &Path, params: &Value) -> Result<Value> {
    let mut raw = Vec::new();
    File::open(path)?.take((2 << 20) + 1).read_to_end(&mut raw)?;
    if raw.len() > 2 << 20 {
        return Err(FfError::invalid(
            "Open up to 2 MiB of text. Use Log Filter for larger logs.",
        ));
    }
    let (name, enc, skip) = encoding(params, &raw)?;
    let text = decode(&raw[skip..], enc)?;
    if text.len() > 2 << 20 {
        return Err(FfError::invalid("Decoded text exceeds 2 MiB. Open a smaller excerpt."));
    }
    Ok(json!({"text":text,"encoding":name,"bom":skip>0}))
}

pub fn save(path: &Path, text: &str, params: &Value) -> Result<Value> {
    let (_, enc, _) = encoding(params, &[])?;
    let (bytes, warnings) = encode_with_encoding(text, enc)?;
    if !warnings.is_empty() || decode_with_encoding(&bytes, enc)?.0 != text {
        return Err(FfError::invalid(
            "Some characters cannot be saved in this encoding. Choose UTF-8.",
        ));
    }
    let mut data = Vec::new();
    if params["bom"].as_bool() == Some(true) {
        let mark = TYPES
            .iter()
            .find(|t| t.1 == enc && !t.2.is_empty())
            .ok_or_else(|| FfError::invalid("Only Unicode files support a byte order mark."))?;
        data.extend_from_slice(mark.2);
    }
    data.extend_from_slice(&bytes);
    if data.len() > 8 << 20 {
        return Err(FfError::invalid("The encoded file exceeds 8 MiB."));
    }
    std::fs::write(path, &data)?;
    if std::fs::read(path)? != data {
        return Err(FfError::damaged("The saved text could not be verified."));
    }
    Ok(json!({"bytes":data.len()}))
}

// Stop before the next event, keeping indented stack frames beside the preceding line.
// Inspect the low ASCII values in whole code units, never inside a UTF-16 pair.
fn boundary(raw: &[u8], enc: Enc, eof: bool) -> Result<Option<(usize, usize)>> {
    let step = if matches!(enc, Enc::Utf16Le | Enc::Utf16Be) {
        2
    } else {
        1
    };
    let unit = |i: usize| -> u16 {
        if i + step > raw.len() {
            return u16::MAX;
        }
        match enc {
            Enc::Utf16Le => u16::from_le_bytes([raw[i], raw[i + 1]]),
            Enc::Utf16Be => u16::from_be_bytes([raw[i], raw[i + 1]]),
            _ => u16::from(raw[i]),
        }
    };
    let (mut i, mut lines, mut last) = (0, 0, None);
    while i + step <= raw.len() {
        let ch = unit(i);
        i += step;
        if ch != 10 && ch != 13 {
            continue;
        }
        if ch == 13 && unit(i) == 10 {
            i += step;
        }
        lines += 1;
        if !eof && i + 16 * step > raw.len() {
            break;
        }
        let starts = |s: &[u8]| s.iter().enumerate().all(|(k, b)| unit(i + k * step) == u16::from(*b));
        let mut j = i;
        while matches!(unit(j), 9 | 32) {
            j += step;
        }
        let indented = |s: &[u8]| j > i && s.iter().enumerate().all(|(k, b)| unit(j + k * step) == u16::from(*b));
        if starts(b"Caused by:")
            || starts(b"Traceback ")
            || indented(b"at ")
            || indented(b"at\t")
            || indented(b"... ")
            || indented(b"Caused by:")
            || indented(b"Traceback")
            || indented(b"File \"")
        {
            continue;
        }
        if i > MAX_RECORD {
            break;
        }
        if lines >= LINES || i >= PAGE {
            return Ok(Some((i, lines)));
        }
        last = Some((i, lines));
    }
    if raw.len() > MAX_RECORD {
        return last
            .map(Some)
            .ok_or_else(|| FfError::invalid("A log event exceeds 1 MiB. Split this event before opening the log."));
    }
    Ok(eof.then_some((raw.len(), lines)))
}

pub fn page(path: &Path, params: &Value) -> Result<Value> {
    let mut file = File::open(path)?;
    let total = file.metadata()?.len();
    let mut header = [0; 3];
    let len = total.min(3) as usize;
    file.read_exact(&mut header[..len])?;
    let (name, enc, skip) = encoding(params, &header[..len])?;
    let offset = params["offset"].as_u64().unwrap_or_default();
    let start = if offset == 0 { skip as u64 } else { offset };
    if start > total
        || start < skip as u64
        || total > 9_007_199_254_740_991
        || (matches!(enc, Enc::Utf16Le | Enc::Utf16Be) && start % 2 != 0)
    {
        return Err(FfError::invalid("Invalid log position. Reopen this file."));
    }
    file.seek(SeekFrom::Start(start))?;
    let mut raw = Vec::new();
    let mut want = PAGE + 4096;
    let (end, lines) = loop {
        let n = (total - start).min(want as u64) as usize;
        let old = raw.len();
        raw.resize(n, 0);
        file.read_exact(&mut raw[old..])?;
        if let Some(size) = boundary(&raw, enc, start + n as u64 == total)? {
            break size;
        }
        want = (want * 2).min(MAX_RECORD + 4096);
    };
    let text = decode(&raw[..end], enc)?;
    Ok(json!({"text":text,"encoding":name,"total":total,"next":start+end as u64,"lines":lines}))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn encoded_files_round_trip_without_losing_line_endings_or_replacing_characters() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("text");
        for (name, _, mark) in TYPES {
            let text = if name == "windows-1252" {
                "€\r\ncafé\n"
            } else if name == "iso-8859-1" {
                "\u{80}\rcafé"
            } else {
                "বাংলা\r\n📚\n"
            };
            let p = json!({"encoding":name,"bom":!mark.is_empty()});
            save(&file, text, &p).unwrap();
            let raw = std::fs::read(&file).unwrap();
            assert!(raw.starts_with(mark));
            let read = if mark.is_empty() { p } else { json!({"encoding":"auto"}) };
            assert_eq!(open(&file, &read).unwrap()["text"], text);
        }
        let original = std::fs::read(&file).unwrap();
        assert!(save(&file, "📚", &json!({"encoding":"windows-1252"})).is_err());
        assert_eq!(std::fs::read(&file).unwrap(), original);
        assert!(open(&file, &json!({"encoding":"auto"})).is_err());
        std::fs::write(&file, [0xff, 0xfe, 65]).unwrap();
        assert!(open(&file, &json!({"encoding":"auto"})).is_err());
    }
    #[test]
    fn sections_preserve_complete_lines_including_utf16_surrogate_pairs_and_stack_frames() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("log");
        let text = "INFO line\r\n".repeat(LINES - 1) + "ERROR 📚\n  at worker\nINFO next\n";
        for enc in ["utf-8", "utf-16le", "utf-16be"] {
            save(&file, &text, &json!({"encoding":enc,"bom":true})).unwrap();
            let first = page(&file, &json!({})).unwrap();
            let next = page(&file, &json!({"offset":first["next"]})).unwrap();
            assert_eq!(first["lines"], LINES + 1);
            assert_eq!(next["text"], "INFO next\n");
            assert_eq!(
                first["text"].as_str().unwrap().to_owned() + next["text"].as_str().unwrap(),
                text
            );
        }
    }
    #[test]
    fn a_large_file_reads_in_sections_and_rejects_an_oversize_event() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("log");
        std::fs::write(&file, "INFO okay\n".repeat(300_000)).unwrap();
        let first = page(&file, &json!({})).unwrap();
        assert_eq!(first["lines"], LINES);
        assert_eq!(first["total"], 3_000_000);
        assert!(first["next"].as_u64().unwrap() < PAGE as u64);
        std::fs::write(&file, "a".repeat(MAX_RECORD + 1)).unwrap();
        assert!(page(&file, &json!({})).is_err());
    }
}
