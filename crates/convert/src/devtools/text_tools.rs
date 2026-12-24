//! Offline developer text utilities: Base64, Data URI, RFC 3986 URL encoding, HTML entities,
//! Unicode inspection, character encoding conversion, line endings, case transforms, sorting,
//! deduplication, and string escaping.

use base64::engine::general_purpose::{STANDARD, URL_SAFE, URL_SAFE_NO_PAD};
use base64::Engine as _;
use encoding_rs::{UTF_16BE, UTF_16LE, UTF_8, WINDOWS_1252};
use ff_core::{FfError, Result, Warning};
use serde::{Deserialize, Serialize};
use std::cmp::Ordering;
use std::collections::HashSet;
use unicode_script::UnicodeScript;
use unicode_segmentation::UnicodeSegmentation;

const MAX_TEXT_BYTES: usize = 32 * 1024 * 1024;
const MAX_INSPECT_SCALARS: usize = 100_000;

fn check_len(len: usize) -> Result<()> {
    if len > MAX_TEXT_BYTES {
        return Err(FfError::invalid(format!(
            "input exceeds the {} MiB limit",
            MAX_TEXT_BYTES / (1024 * 1024)
        )));
    }
    Ok(())
}

// ============================================================================
// Base64 (text and raw binary)
// ============================================================================

pub fn base64_encode_bytes(bytes: &[u8], url_safe: bool) -> String {
    if url_safe {
        URL_SAFE.encode(bytes)
    } else {
        STANDARD.encode(bytes)
    }
}

pub fn base64_encode_text(text: &str, url_safe: bool) -> String {
    base64_encode_bytes(text.as_bytes(), url_safe)
}

pub fn base64_decode_bytes(input: &str, url_safe: bool) -> Result<Vec<u8>> {
    check_len(input.len())?;
    let compact: String = input.chars().filter(|c| !matches!(c, '\r' | '\n')).collect();
    let trimmed = compact.trim();
    if url_safe {
        if trimmed.contains('=') {
            URL_SAFE
                .decode(trimmed)
                .map_err(|e| FfError::invalid(format!("invalid URL-safe Base64: {e}")))
        } else {
            URL_SAFE_NO_PAD
                .decode(trimmed)
                .map_err(|e| FfError::invalid(format!("invalid URL-safe Base64: {e}")))
        }
    } else {
        STANDARD
            .decode(trimmed)
            .map_err(|e| FfError::invalid(format!("invalid Base64: {e}")))
    }
}

pub fn base64_decode_text(input: &str, url_safe: bool) -> Result<String> {
    let bytes = base64_decode_bytes(input, url_safe)?;
    String::from_utf8(bytes).map_err(|e| FfError::invalid(format!("decoded Base64 bytes are not valid UTF-8: {e}")))
}

// ============================================================================
// Data URI build and parse (RFC 2397)
// ============================================================================

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DataUri {
    pub mime: String,
    pub is_base64: bool,
    pub data: Vec<u8>,
}

pub fn build_data_uri(mime: &str, data: &[u8], base64: bool) -> Result<String> {
    check_len(data.len())?;
    let clean_mime = mime.trim();
    if clean_mime.is_empty() || !clean_mime.contains('/') || clean_mime.contains(',') || clean_mime.contains('\n') {
        return Err(FfError::invalid("invalid MIME type for Data URI"));
    }
    if base64 {
        Ok(format!("data:{clean_mime};base64,{}", STANDARD.encode(data)))
    } else {
        Ok(format!("data:{clean_mime},{}", percent_encode_bytes(data)))
    }
}

pub fn parse_data_uri(uri: &str) -> Result<DataUri> {
    check_len(uri.len())?;
    let trimmed = uri.trim();
    let Some(rest) = trimmed.strip_prefix("data:") else {
        return Err(FfError::invalid("Data URI must start with 'data:'"));
    };
    let Some((meta, payload)) = rest.split_once(',') else {
        return Err(FfError::invalid("Data URI is missing the ',' separator"));
    };

    let mut is_base64 = false;
    let mut parts: Vec<&str> = Vec::new();
    for part in meta.split(';') {
        if part.eq_ignore_ascii_case("base64") {
            is_base64 = true;
        } else if !part.is_empty() {
            parts.push(part);
        }
    }

    let mime = if parts.is_empty() {
        "text/plain;charset=US-ASCII".to_string()
    } else {
        parts.join(";")
    };

    let data = if is_base64 {
        base64_decode_bytes(payload, false)?
    } else {
        percent_decode_bytes(payload)?
    };

    Ok(DataUri { mime, is_base64, data })
}

// ============================================================================
// RFC 3986 URL component encode / decode
// ============================================================================

fn is_rfc3986_unreserved(b: u8) -> bool {
    b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.' | b'~')
}

fn percent_encode_bytes(bytes: &[u8]) -> String {
    const HEX: &[u8; 16] = b"0123456789ABCDEF";
    let mut out = String::with_capacity(bytes.len());
    for &b in bytes {
        if is_rfc3986_unreserved(b) {
            out.push(b as char);
        } else {
            out.push('%');
            out.push(HEX[(b >> 4) as usize] as char);
            out.push(HEX[(b & 0x0F) as usize] as char);
        }
    }
    out
}

fn hex_nibble(b: u8) -> Option<u8> {
    match b {
        b'0'..=b'9' => Some(b - b'0'),
        b'a'..=b'f' => Some(b - b'a' + 10),
        b'A'..=b'F' => Some(b - b'A' + 10),
        _ => None,
    }
}

fn percent_decode_bytes(input: &str) -> Result<Vec<u8>> {
    check_len(input.len())?;
    let bytes = input.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0usize;
    while i < bytes.len() {
        if bytes[i] == b'%' {
            let Some(&hi) = bytes.get(i + 1) else {
                return Err(FfError::invalid(format!(
                    "truncated percent-encoding at byte offset {i}"
                )));
            };
            let Some(&lo) = bytes.get(i + 2) else {
                return Err(FfError::invalid(format!(
                    "truncated percent-encoding at byte offset {i}"
                )));
            };
            let (Some(h), Some(l)) = (hex_nibble(hi), hex_nibble(lo)) else {
                return Err(FfError::invalid(format!(
                    "invalid hex digits in percent-encoding at byte offset {i}"
                )));
            };
            out.push((h << 4) | l);
            i += 3;
        } else {
            out.push(bytes[i]);
            i += 1;
        }
    }
    Ok(out)
}

pub fn url_encode_component(input: &str) -> String {
    percent_encode_bytes(input.as_bytes())
}

pub fn url_decode_component(input: &str) -> Result<String> {
    let bytes = percent_decode_bytes(input)?;
    String::from_utf8(bytes).map_err(|e| FfError::invalid(format!("decoded URL bytes are not valid UTF-8: {e}")))
}

// ============================================================================
// HTML entity encode / decode
// ============================================================================

pub fn html_encode(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    for ch in input.chars() {
        match ch {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&#39;"),
            '\u{00A0}' => out.push_str("&nbsp;"),
            _ => out.push(ch),
        }
    }
    out
}

pub fn html_decode(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    let bytes = input.as_bytes();
    let mut i = 0usize;
    while i < bytes.len() {
        if bytes[i] == b'&' {
            if let Some(semi_rel) = input.get(i + 1..).and_then(|s| s.find(';')) {
                if semi_rel > 0 && semi_rel <= 32 {
                    if let Some(entity) = input.get(i + 1..i + 1 + semi_rel) {
                        if let Some(decoded) = decode_html_entity(entity) {
                            out.push(decoded);
                            i += semi_rel + 2;
                            continue;
                        }
                    }
                }
            }
        }
        if let Some(ch) = input.get(i..).and_then(|s| s.chars().next()) {
            out.push(ch);
            i += ch.len_utf8();
        } else {
            break;
        }
    }
    out
}

fn decode_html_entity(entity: &str) -> Option<char> {
    if let Some(num_str) = entity.strip_prefix('#') {
        let code = if let Some(hex) = num_str.strip_prefix('x').or_else(|| num_str.strip_prefix('X')) {
            if hex.is_empty() || hex.len() > 8 {
                return None;
            }
            u32::from_str_radix(hex, 16).ok()?
        } else {
            if num_str.is_empty() || num_str.len() > 10 {
                return None;
            }
            num_str.parse::<u32>().ok()?
        };
        return char::from_u32(code);
    }
    match entity {
        "amp" => Some('&'),
        "lt" => Some('<'),
        "gt" => Some('>'),
        "quot" => Some('"'),
        "apos" => Some('\''),
        "nbsp" => Some('\u{00A0}'),
        "copy" => Some('\u{00A9}'),
        "reg" => Some('\u{00AE}'),
        "trade" => Some('\u{2122}'),
        "ndash" => Some('\u{2013}'),
        "mdash" => Some('\u{2014}'),
        "hellip" => Some('\u{2026}'),
        "laquo" => Some('\u{00AB}'),
        "raquo" => Some('\u{00BB}'),
        "euro" => Some('\u{20AC}'),
        "pound" => Some('\u{00A3}'),
        "yen" => Some('\u{00A5}'),
        _ => None,
    }
}

// ============================================================================
// Unicode inspector
// ============================================================================

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct UnicodeCharInfo {
    pub character: String,
    pub codepoint: String,
    pub codepoint_num: u32,
    pub utf8_hex: Vec<String>,
    pub utf16_units: Vec<String>,
    pub script: String,
    pub category: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct UnicodeInspection {
    pub scalar_count: usize,
    pub grapheme_count: usize,
    pub utf8_bytes: usize,
    pub utf16_units: usize,
    pub characters: Vec<UnicodeCharInfo>,
}

pub fn inspect_unicode(input: &str) -> Result<UnicodeInspection> {
    check_len(input.len())?;
    let scalar_count = input.chars().count();
    if scalar_count > MAX_INSPECT_SCALARS {
        return Err(FfError::invalid(format!(
            "Unicode inspection is limited to {MAX_INSPECT_SCALARS} characters"
        )));
    }
    let grapheme_count = input.graphemes(true).count();
    let utf8_bytes = input.len();
    let mut utf16_total = 0usize;
    let mut characters = Vec::with_capacity(scalar_count);

    for ch in input.chars() {
        let mut utf8_buf = [0u8; 4];
        let utf8_slice = ch.encode_utf8(&mut utf8_buf).as_bytes();
        let utf8_hex = utf8_slice.iter().map(|b| format!("{b:02X}")).collect();

        let mut utf16_buf = [0u16; 2];
        let utf16_slice = ch.encode_utf16(&mut utf16_buf);
        utf16_total += utf16_slice.len();
        let utf16_units = utf16_slice.iter().map(|u| format!("{u:04X}")).collect();

        let code = ch as u32;
        let codepoint = if code <= 0xFFFF {
            format!("U+{code:04X}")
        } else {
            format!("U+{code:X}")
        };
        let script = ch.script().full_name().to_string();
        let category = classify_char(ch).to_string();

        characters.push(UnicodeCharInfo {
            character: ch.to_string(),
            codepoint,
            codepoint_num: code,
            utf8_hex,
            utf16_units,
            script,
            category,
        });
    }

    Ok(UnicodeInspection {
        scalar_count,
        grapheme_count,
        utf8_bytes,
        utf16_units: utf16_total,
        characters,
    })
}

fn classify_char(ch: char) -> &'static str {
    if ch.is_control() {
        "Control"
    } else if ch.is_alphabetic() {
        "Letter"
    } else if ch.is_numeric() {
        "Number"
    } else if ch.is_whitespace() {
        "Separator"
    } else if ch.is_ascii_punctuation() {
        "Punctuation"
    } else {
        "Symbol/Mark"
    }
}

// ============================================================================
// Character encoding conversion (UTF-8, UTF-16LE, UTF-16BE, Windows-1252, ISO-8859-1)
// ============================================================================

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum TextEncoding {
    Utf8,
    Utf16Le,
    Utf16Be,
    Windows1252,
    Iso88591,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct EncodingConversionResult {
    pub text: String,
    pub bytes: Vec<u8>,
    pub warnings: Vec<Warning>,
}

pub fn decode_with_encoding(bytes: &[u8], encoding: TextEncoding) -> Result<(String, Vec<Warning>)> {
    check_len(bytes.len())?;
    let mut warnings = Vec::new();
    match encoding {
        TextEncoding::Utf8 => {
            let (cow, had_errors) = UTF_8.decode_without_bom_handling(bytes);
            if had_errors {
                let count = cow.chars().filter(|&c| c == '\u{FFFD}').count();
                warnings.push(Warning::new(
                    "encoding-replacement",
                    format!("invalid UTF-8 byte sequence replaced with U+FFFD ({count} replacement character(s))"),
                ));
            }
            Ok((cow.into_owned(), warnings))
        }
        TextEncoding::Utf16Le => {
            if !bytes.len().is_multiple_of(2) {
                warnings.push(Warning::new(
                    "encoding-odd-utf16",
                    "UTF-16LE input has an odd number of bytes; trailing byte was replaced",
                ));
            }
            let (cow, had_errors) = UTF_16LE.decode_without_bom_handling(bytes);
            if had_errors {
                let count = cow.chars().filter(|&c| c == '\u{FFFD}').count();
                warnings.push(Warning::new(
                    "encoding-replacement",
                    format!("invalid UTF-16LE sequence replaced with U+FFFD ({count} replacement character(s))"),
                ));
            }
            Ok((cow.into_owned(), warnings))
        }
        TextEncoding::Utf16Be => {
            if !bytes.len().is_multiple_of(2) {
                warnings.push(Warning::new(
                    "encoding-odd-utf16",
                    "UTF-16BE input has an odd number of bytes; trailing byte was replaced",
                ));
            }
            let (cow, had_errors) = UTF_16BE.decode_without_bom_handling(bytes);
            if had_errors {
                let count = cow.chars().filter(|&c| c == '\u{FFFD}').count();
                warnings.push(Warning::new(
                    "encoding-replacement",
                    format!("invalid UTF-16BE sequence replaced with U+FFFD ({count} replacement character(s))"),
                ));
            }
            Ok((cow.into_owned(), warnings))
        }
        TextEncoding::Windows1252 => {
            let (cow, had_errors) = WINDOWS_1252.decode_without_bom_handling(bytes);
            if had_errors {
                warnings.push(Warning::new(
                    "encoding-replacement",
                    "Windows-1252 input contained invalid bytes that were replaced",
                ));
            }
            Ok((cow.into_owned(), warnings))
        }
        TextEncoding::Iso88591 => {
            // ISO-8859-1 maps every byte 0x00..=0xFF directly to U+0000..=U+00FF.
            let text: String = bytes.iter().map(|&b| char::from(b)).collect();
            Ok((text, warnings))
        }
    }
}

pub fn encode_with_encoding(text: &str, encoding: TextEncoding) -> Result<(Vec<u8>, Vec<Warning>)> {
    check_len(text.len())?;
    let mut warnings = Vec::new();
    match encoding {
        TextEncoding::Utf8 => Ok((text.as_bytes().to_vec(), warnings)),
        TextEncoding::Utf16Le => {
            let mut out = Vec::with_capacity(text.len() * 2);
            for unit in text.encode_utf16() {
                out.extend_from_slice(&unit.to_le_bytes());
            }
            Ok((out, warnings))
        }
        TextEncoding::Utf16Be => {
            let mut out = Vec::with_capacity(text.len() * 2);
            for unit in text.encode_utf16() {
                out.extend_from_slice(&unit.to_be_bytes());
            }
            Ok((out, warnings))
        }
        TextEncoding::Windows1252 => {
            let (cow, _, had_unmappable) = WINDOWS_1252.encode(text);
            if had_unmappable {
                warnings.push(Warning::new(
                    "encoding-replacement",
                    "some characters cannot be represented in Windows-1252 and were replaced",
                ));
            }
            Ok((cow.into_owned(), warnings))
        }
        TextEncoding::Iso88591 => {
            let mut out = Vec::with_capacity(text.len());
            let mut replaced = 0usize;
            for ch in text.chars() {
                let code = ch as u32;
                if code <= 0xFF {
                    out.push(code as u8);
                } else {
                    out.push(b'?');
                    replaced += 1;
                }
            }
            if replaced > 0 {
                warnings.push(Warning::new(
                    "encoding-replacement",
                    format!("{replaced} character(s) cannot be represented in ISO-8859-1 and were replaced with '?'"),
                ));
            }
            Ok((out, warnings))
        }
    }
}

pub fn convert_encoding(bytes: &[u8], from: TextEncoding, to: TextEncoding) -> Result<EncodingConversionResult> {
    let (text, mut warnings) = decode_with_encoding(bytes, from)?;
    let (encoded, enc_warnings) = encode_with_encoding(&text, to)?;
    warnings.extend(enc_warnings);
    Ok(EncodingConversionResult {
        text,
        bytes: encoded,
        warnings,
    })
}

// ============================================================================
// Line endings, case transforms, line sort, deduplicate, string escaping
// ============================================================================

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum LineEnding {
    Lf,
    Crlf,
    Cr,
    Mixed,
    None,
}

pub fn detect_line_ending(input: &str) -> LineEnding {
    let bytes = input.as_bytes();
    let (mut lf, mut crlf, mut cr) = (0usize, 0usize, 0usize);
    let mut i = 0usize;
    while i < bytes.len() {
        match bytes[i] {
            b'\r' => {
                if bytes.get(i + 1) == Some(&b'\n') {
                    crlf += 1;
                    i += 2;
                    continue;
                }
                cr += 1;
            }
            b'\n' => lf += 1,
            _ => {}
        }
        i += 1;
    }
    let kinds = usize::from(lf > 0) + usize::from(crlf > 0) + usize::from(cr > 0);
    match kinds {
        0 => LineEnding::None,
        1 => {
            if crlf > 0 {
                LineEnding::Crlf
            } else if lf > 0 {
                LineEnding::Lf
            } else {
                LineEnding::Cr
            }
        }
        _ => LineEnding::Mixed,
    }
}

pub fn convert_line_ending(input: &str, target: LineEnding) -> Result<String> {
    check_len(input.len())?;
    let sep = match target {
        LineEnding::Lf => "\n",
        LineEnding::Crlf => "\r\n",
        LineEnding::Cr => "\r",
        LineEnding::Mixed | LineEnding::None => {
            return Err(FfError::invalid("target line ending must be lf, crlf, or cr"));
        }
    };
    let mut out = String::with_capacity(input.len());
    let mut chars = input.chars().peekable();
    while let Some(ch) = chars.next() {
        if ch == '\r' {
            if chars.peek() == Some(&'\n') {
                chars.next();
            }
            out.push_str(sep);
        } else if ch == '\n' {
            out.push_str(sep);
        } else {
            out.push(ch);
        }
    }
    Ok(out)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum CaseStyle {
    Lower,
    Upper,
    Title,
    Camel,
    Snake,
    Kebab,
    Pascal,
}

fn split_words_unicode(input: &str) -> Vec<String> {
    let mut words = Vec::new();
    let mut cur = String::new();
    let chars: Vec<char> = input.chars().collect();
    for (i, &ch) in chars.iter().enumerate() {
        if !ch.is_alphanumeric() {
            if !cur.is_empty() {
                words.push(std::mem::take(&mut cur));
            }
            continue;
        }
        if !cur.is_empty() && ch.is_uppercase() {
            let prev = chars[i - 1];
            let next_lower = chars.get(i + 1).is_some_and(|n| n.is_lowercase());
            if prev.is_lowercase() || prev.is_numeric() || (prev.is_uppercase() && next_lower) {
                words.push(std::mem::take(&mut cur));
            }
        }
        cur.push(ch);
    }
    if !cur.is_empty() {
        words.push(cur);
    }
    words
}

fn capitalize_word(word: &str) -> String {
    let mut out = String::with_capacity(word.len());
    let mut chars = word.chars();
    if let Some(first) = chars.next() {
        for u in first.to_uppercase() {
            out.push(u);
        }
        for rest in chars {
            for l in rest.to_lowercase() {
                out.push(l);
            }
        }
    }
    out
}

pub fn transform_case(input: &str, style: CaseStyle) -> String {
    match style {
        CaseStyle::Lower => input.to_lowercase(),
        CaseStyle::Upper => input.to_uppercase(),
        CaseStyle::Title => {
            let mut out = String::with_capacity(input.len());
            let mut at_word_start = true;
            for ch in input.chars() {
                if ch.is_alphanumeric() {
                    if at_word_start {
                        for u in ch.to_uppercase() {
                            out.push(u);
                        }
                        at_word_start = false;
                    } else {
                        for l in ch.to_lowercase() {
                            out.push(l);
                        }
                    }
                } else {
                    out.push(ch);
                    at_word_start = true;
                }
            }
            out
        }
        CaseStyle::Snake => split_words_unicode(input)
            .into_iter()
            .map(|w| w.to_lowercase())
            .collect::<Vec<_>>()
            .join("_"),
        CaseStyle::Kebab => split_words_unicode(input)
            .into_iter()
            .map(|w| w.to_lowercase())
            .collect::<Vec<_>>()
            .join("-"),
        CaseStyle::Pascal => split_words_unicode(input)
            .into_iter()
            .map(|w| capitalize_word(&w))
            .collect::<String>(),
        CaseStyle::Camel => {
            let words = split_words_unicode(input);
            let mut out = String::new();
            for (i, w) in words.into_iter().enumerate() {
                if i == 0 {
                    out.push_str(&w.to_lowercase());
                } else {
                    out.push_str(&capitalize_word(&w));
                }
            }
            out
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum SortOrder {
    LexicographicAsc,
    LexicographicDesc,
    NaturalAsc,
    NaturalDesc,
}

fn natural_cmp(a: &str, b: &str) -> Ordering {
    let mut ai = a.char_indices().peekable();
    let mut bi = b.char_indices().peekable();
    loop {
        match (ai.peek().copied(), bi.peek().copied()) {
            (None, None) => return Ordering::Equal,
            (None, Some(_)) => return Ordering::Less,
            (Some(_), None) => return Ordering::Greater,
            (Some((a_start, ac)), Some((b_start, bc))) if ac.is_ascii_digit() && bc.is_ascii_digit() => {
                let mut a_end = a_start;
                while let Some(&(idx, c)) = ai.peek() {
                    if c.is_ascii_digit() {
                        a_end = idx + c.len_utf8();
                        ai.next();
                    } else {
                        break;
                    }
                }
                let mut b_end = b_start;
                while let Some(&(idx, c)) = bi.peek() {
                    if c.is_ascii_digit() {
                        b_end = idx + c.len_utf8();
                        bi.next();
                    } else {
                        break;
                    }
                }
                let da = a.get(a_start..a_end).unwrap_or("");
                let db = b.get(b_start..b_end).unwrap_or("");
                // Compare arbitrarily long digit runs without integer overflow.
                let sa = da.trim_start_matches('0');
                let sb = db.trim_start_matches('0');
                let cmp = sa
                    .len()
                    .cmp(&sb.len())
                    .then_with(|| sa.cmp(sb))
                    .then_with(|| da.len().cmp(&db.len()));
                if cmp != Ordering::Equal {
                    return cmp;
                }
            }
            (Some((_, ac)), Some((_, bc))) => {
                ai.next();
                bi.next();
                let cmp = ac.cmp(&bc);
                if cmp != Ordering::Equal {
                    return cmp;
                }
            }
        }
    }
}

pub fn sort_lines(input: &str, order: SortOrder, case_sensitive: bool) -> String {
    let mut lines: Vec<&str> = input.lines().collect();
    lines.sort_by(|&a, &b| {
        let ord = if case_sensitive {
            match order {
                SortOrder::LexicographicAsc | SortOrder::LexicographicDesc => a.cmp(b),
                SortOrder::NaturalAsc | SortOrder::NaturalDesc => natural_cmp(a, b),
            }
        } else {
            let la = a.to_lowercase();
            let lb = b.to_lowercase();
            match order {
                SortOrder::LexicographicAsc | SortOrder::LexicographicDesc => la.cmp(&lb).then_with(|| a.cmp(b)),
                SortOrder::NaturalAsc | SortOrder::NaturalDesc => natural_cmp(&la, &lb).then_with(|| a.cmp(b)),
            }
        };
        match order {
            SortOrder::LexicographicAsc | SortOrder::NaturalAsc => ord,
            SortOrder::LexicographicDesc | SortOrder::NaturalDesc => ord.reverse(),
        }
    });
    lines.join("\n")
}

pub fn deduplicate_lines(input: &str, case_sensitive: bool) -> String {
    let mut seen: HashSet<String> = HashSet::new();
    let mut kept: Vec<&str> = Vec::new();
    for line in input.lines() {
        let key = if case_sensitive {
            line.to_string()
        } else {
            line.to_lowercase()
        };
        if seen.insert(key) {
            kept.push(line);
        }
    }
    kept.join("\n")
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum EscapeMode {
    Json,
    C,
    Regex,
    Shell,
}

pub fn escape_string(input: &str, mode: EscapeMode) -> String {
    match mode {
        EscapeMode::Json => {
            let mut out = String::with_capacity(input.len());
            for ch in input.chars() {
                match ch {
                    '"' => out.push_str("\\\""),
                    '\\' => out.push_str("\\\\"),
                    '\u{0008}' => out.push_str("\\b"),
                    '\u{000C}' => out.push_str("\\f"),
                    '\n' => out.push_str("\\n"),
                    '\r' => out.push_str("\\r"),
                    '\t' => out.push_str("\\t"),
                    c if (c as u32) < 0x20 => out.push_str(&format!("\\u{:04x}", c as u32)),
                    c => out.push(c),
                }
            }
            out
        }
        EscapeMode::C => {
            let mut out = String::with_capacity(input.len());
            for ch in input.chars() {
                match ch {
                    '\\' => out.push_str("\\\\"),
                    '"' => out.push_str("\\\""),
                    '\'' => out.push_str("\\'"),
                    '\n' => out.push_str("\\n"),
                    '\r' => out.push_str("\\r"),
                    '\t' => out.push_str("\\t"),
                    '\0' => out.push_str("\\0"),
                    '\u{0007}' => out.push_str("\\a"),
                    '\u{0008}' => out.push_str("\\b"),
                    '\u{000C}' => out.push_str("\\f"),
                    '\u{000B}' => out.push_str("\\v"),
                    c if (c as u32) < 0x20 || c as u32 == 0x7F => out.push_str(&format!("\\x{:02x}", c as u32)),
                    c => out.push(c),
                }
            }
            out
        }
        EscapeMode::Regex => regex::escape(input),
        EscapeMode::Shell => {
            if input.is_empty() {
                return "''".into();
            }
            if input
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-' | b'.' | b'/' | b':' | b'@'))
            {
                return input.to_string();
            }
            let mut out = String::with_capacity(input.len() + 2);
            out.push('\'');
            for ch in input.chars() {
                if ch == '\'' {
                    out.push_str("'\\''");
                } else {
                    out.push(ch);
                }
            }
            out.push('\'');
            out
        }
    }
}

pub fn unescape_string(input: &str, mode: EscapeMode) -> Result<String> {
    check_len(input.len())?;
    match mode {
        EscapeMode::Json => {
            let wrapped = format!("\"{input}\"");
            serde_json::from_str::<String>(&wrapped)
                .map_err(|e| FfError::invalid(format!("invalid JSON escape sequence: {e}")))
        }
        EscapeMode::C => unescape_c(input),
        EscapeMode::Regex => unescape_regex(input),
        EscapeMode::Shell => unescape_shell(input),
    }
}

fn unescape_c(input: &str) -> Result<String> {
    let mut out = String::with_capacity(input.len());
    let mut chars = input.chars().peekable();
    while let Some(ch) = chars.next() {
        if ch != '\\' {
            out.push(ch);
            continue;
        }
        let Some(esc) = chars.next() else {
            return Err(FfError::invalid("trailing backslash in C string"));
        };
        match esc {
            '\\' => out.push('\\'),
            '"' => out.push('"'),
            '\'' => out.push('\''),
            'n' => out.push('\n'),
            'r' => out.push('\r'),
            't' => out.push('\t'),
            'a' => out.push('\u{0007}'),
            'b' => out.push('\u{0008}'),
            'f' => out.push('\u{000C}'),
            'v' => out.push('\u{000B}'),
            '0' => out.push('\0'),
            'x' => {
                let mut hex = String::new();
                for _ in 0..2 {
                    if let Some(&c) = chars.peek() {
                        if c.is_ascii_hexdigit() {
                            hex.push(c);
                            chars.next();
                        }
                    }
                }
                if hex.is_empty() {
                    return Err(FfError::invalid("expected hex digits after \\x"));
                }
                let val =
                    u8::from_str_radix(&hex, 16).map_err(|_| FfError::invalid("invalid hex escape in C string"))?;
                out.push(char::from(val));
            }
            _ => return Err(FfError::invalid(format!("unknown C escape sequence '\\{esc}'"))),
        }
    }
    Ok(out)
}

fn unescape_regex(input: &str) -> Result<String> {
    let mut out = String::with_capacity(input.len());
    let mut chars = input.chars();
    while let Some(ch) = chars.next() {
        if ch == '\\' {
            let Some(next) = chars.next() else {
                return Err(FfError::invalid("trailing backslash in escaped regex string"));
            };
            out.push(next);
        } else {
            out.push(ch);
        }
    }
    Ok(out)
}

fn unescape_shell(input: &str) -> Result<String> {
    let mut out = String::with_capacity(input.len());
    let mut chars = input.chars();
    let mut in_single = false;
    let mut in_double = false;
    while let Some(ch) = chars.next() {
        if in_single {
            if ch == '\'' {
                in_single = false;
            } else {
                out.push(ch);
            }
        } else if in_double {
            if ch == '"' {
                in_double = false;
            } else if ch == '\\' {
                let Some(next) = chars.next() else {
                    return Err(FfError::invalid("trailing backslash inside double-quoted shell string"));
                };
                if matches!(next, '$' | '`' | '"' | '\\' | '\n') {
                    out.push(next);
                } else {
                    out.push('\\');
                    out.push(next);
                }
            } else {
                out.push(ch);
            }
        } else {
            match ch {
                '\'' => in_single = true,
                '"' => in_double = true,
                '\\' => {
                    let Some(next) = chars.next() else {
                        return Err(FfError::invalid("trailing backslash in shell string"));
                    };
                    out.push(next);
                }
                _ => out.push(ch),
            }
        }
    }
    if in_single || in_double {
        return Err(FfError::invalid("unterminated quote in shell string"));
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn base64_roundtrips_unicode_and_binary_and_rejects_invalid() {
        let unicode = "Café বাংলা 🚀";
        let enc = base64_encode_text(unicode, false);
        assert_eq!(base64_decode_text(&enc, false).unwrap(), unicode);

        let bin = [0x00u8, 0xff, 0x80, 0x7f];
        let enc_bin = base64_encode_bytes(&bin, true);
        assert_eq!(base64_decode_bytes(&enc_bin, true).unwrap(), bin);

        assert!(base64_decode_bytes("not@valid!base64", false).is_err());
        assert!(base64_decode_text(&base64_encode_bytes(&bin, false), false).is_err());
    }

    #[test]
    fn data_uri_and_url_and_html_roundtrip_and_validate() {
        let bin = [0x00u8, 0xff, 0x80, 0x7f];
        let uri = build_data_uri("application/octet-stream", &bin, true).unwrap();
        let parsed = parse_data_uri(&uri).unwrap();
        assert_eq!(parsed.mime, "application/octet-stream");
        assert!(parsed.is_base64);
        assert_eq!(parsed.data, bin);

        let text_uri = build_data_uri("text/plain", "hello বাংলা!".as_bytes(), false).unwrap();
        let parsed_text = parse_data_uri(&text_uri).unwrap();
        assert!(!parsed_text.is_base64);
        assert_eq!(parsed_text.data, "hello বাংলা!".as_bytes());
        assert!(parse_data_uri("http://example.com").is_err());

        let sample = "café & বাংলা / 100% 🚀";
        let encoded = url_encode_component(sample);
        assert_eq!(url_decode_component(&encoded).unwrap(), sample);
        assert!(url_decode_component("bad%2").is_err());
        assert!(url_decode_component("bad%ZZ").is_err());

        let html = "<a title=\"O'Reilly\">&nbsp;বাংলা</a>";
        let henc = html_encode(html);
        assert!(henc.contains("&lt;a"));
        assert_eq!(html_decode(&henc), html);
        assert_eq!(html_decode("&#65;&#x1F600;&apos;&nbsp;"), "A😀'\u{00A0}");
    }

    #[test]
    fn unicode_inspector_reports_scripts_codepoints_and_graphemes() {
        // Family emoji uses ZWJ sequences: multiple scalar values, 1 grapheme cluster.
        let sample = "éঅ👨‍👩‍👧";
        let info = inspect_unicode(sample).unwrap();
        assert_eq!(info.grapheme_count, 3);
        assert!(info.scalar_count > info.grapheme_count);
        assert_eq!(info.characters[0].codepoint, "U+00E9");
        assert_eq!(info.characters[0].script, "Latin");
        assert_eq!(info.characters[1].codepoint, "U+0985");
        assert_eq!(info.characters[1].script, "Bengali");
        assert_eq!(info.characters[1].utf8_hex, vec!["E0", "A6", "85"]);
        assert_eq!(info.characters[2].utf16_units.len(), 2);
    }

    #[test]
    fn encoding_conversion_roundtrips_and_warns_on_replacements() {
        let utf16 = encode_with_encoding("Café 🚀", TextEncoding::Utf16Le).unwrap();
        assert!(utf16.1.is_empty());
        let back = decode_with_encoding(&utf16.0, TextEncoding::Utf16Le).unwrap();
        assert_eq!(back.0, "Café 🚀");
        assert!(back.1.is_empty());

        let bad_utf8 = decode_with_encoding(&[0x61, 0xFF, 0x62], TextEncoding::Utf8).unwrap();
        assert!(bad_utf8.0.contains('\u{FFFD}'));
        assert!(bad_utf8.1.iter().any(|w| w.code == "encoding-replacement"));

        let lossy = convert_encoding("hello বাংলা".as_bytes(), TextEncoding::Utf8, TextEncoding::Iso88591).unwrap();
        assert!(lossy.warnings.iter().any(|w| w.code == "encoding-replacement"));
    }

    #[test]
    fn line_endings_case_sort_dedup_and_escaping() {
        assert_eq!(detect_line_ending("a\r\nb\r\n"), LineEnding::Crlf);
        assert_eq!(detect_line_ending("a\nb\r\nc"), LineEnding::Mixed);
        assert_eq!(convert_line_ending("a\r\nb\rc", LineEnding::Lf).unwrap(), "a\nb\nc");

        assert_eq!(transform_case("HTTPServer_url", CaseStyle::Snake), "http_server_url");
        assert_eq!(transform_case("hello_world-now", CaseStyle::Camel), "helloWorldNow");
        assert_eq!(transform_case("hello_world", CaseStyle::Pascal), "HelloWorld");
        assert_eq!(transform_case("hello world", CaseStyle::Kebab), "hello-world");
        assert_eq!(transform_case("hello world", CaseStyle::Title), "Hello World");

        assert_eq!(
            sort_lines("item10\nitem2\nitem1", SortOrder::NaturalAsc, true),
            "item1\nitem2\nitem10"
        );
        assert_eq!(deduplicate_lines("b\na\nb\nA", true), "b\na\nA");
        assert_eq!(deduplicate_lines("b\na\nb\nA", false), "b\na");

        for mode in [EscapeMode::Json, EscapeMode::C, EscapeMode::Regex, EscapeMode::Shell] {
            let s = "hello \"world\" 'it's' (a+b) \\ path";
            let esc = escape_string(s, mode);
            assert_eq!(unescape_string(&esc, mode).unwrap(), s);
        }
    }
}
