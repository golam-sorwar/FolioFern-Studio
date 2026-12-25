//! Small, bounded MIME reader for captured test emails.
use base64::{engine::general_purpose::STANDARD, Engine as _};
use regex::Regex;
use sha2::{Digest, Sha256};
use std::collections::HashMap;

pub const MAX_PARTS: usize = 200;
pub const MAX_DEPTH: usize = 12;
pub const MAX_HEADER_BYTES: usize = 1 << 20;

#[derive(Debug, Clone, Default)]
pub struct ParsedAttachment {
    pub filename: String,
    pub content_type: String,
    pub content_id: String,
    pub inline: bool,
    pub data: Vec<u8>,
}

#[derive(Debug, Clone, Default)]
pub struct ExtractedLink {
    pub url: String,
    pub text: String,
    pub kind: String,
    pub context: String,
}

#[derive(Debug, Clone, Default)]
pub struct ParsedMail {
    pub headers: Vec<(String, String)>,
    pub from_name: String,
    pub from_address: String,
    pub to: Vec<String>,
    pub cc: Vec<String>,
    pub bcc: Vec<String>,
    pub reply_to: Vec<String>,
    pub subject: String,
    pub text: String,
    pub html: String,
    pub attachments: Vec<ParsedAttachment>,
    pub message_id: String,
    pub in_reply_to: String,
    pub references: Vec<String>,
    pub encoding: String,
    pub preview: String,
    pub fingerprint: String,
    pub links: Vec<ExtractedLink>,
    pub has_plain: bool,
    pub has_html: bool,
    pub parse_warnings: Vec<String>,
}

fn lower(s: &str) -> String {
    s.trim().to_ascii_lowercase()
}

fn header<'a>(headers: &'a [(String, String)], name: &str) -> Option<&'a str> {
    headers
        .iter()
        .find(|(k, _)| k.eq_ignore_ascii_case(name))
        .map(|(_, v)| v.as_str())
}

fn headers_all<'a>(headers: &'a [(String, String)], name: &str) -> Vec<&'a str> {
    headers
        .iter()
        .filter(|(k, _)| k.eq_ignore_ascii_case(name))
        .map(|(_, v)| v.as_str())
        .collect()
}

pub fn split_headers(raw: &[u8]) -> (Vec<(String, String)>, &[u8]) {
    let limit = raw.len().min(MAX_HEADER_BYTES);
    let window = &raw[..limit];
    let mut at = None;
    for i in 0..window.len() {
        if i + 3 < window.len() && &window[i..i + 4] == b"\r\n\r\n" {
            at = Some((i, i + 4));
            break;
        }
        if i + 1 < window.len() && &window[i..i + 2] == b"\n\n" {
            at = Some((i, i + 2));
            break;
        }
    }
    let (head, body) = match at {
        Some((end, body)) => (&raw[..end], &raw[body..]),
        None => (raw, &raw[raw.len()..]),
    };
    let text = String::from_utf8_lossy(head);
    let mut headers: Vec<(String, String)> = vec![];
    for line in text.replace("\r\n", "\n").split('\n') {
        if line.is_empty() {
            continue;
        }
        if line.starts_with(' ') || line.starts_with('\t') {
            if let Some(last) = headers.last_mut() {
                last.1.push(' ');
                last.1.push_str(line.trim());
            }
            continue;
        }
        if let Some((name, value)) = line.split_once(':') {
            if headers.len() < 500 {
                headers.push((name.trim().to_string(), value.trim().to_string()));
            }
        }
    }
    (headers, body)
}

fn push_warning(state: &mut ParsedMail, msg: &str) {
    if state.parse_warnings.len() < 20 && !state.parse_warnings.iter().any(|w| w == msg) {
        state.parse_warnings.push(msg.to_string());
    }
}

fn percent_decode_bytes(input: &str) -> Vec<u8> {
    let bytes = input.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%' && i + 2 < bytes.len() {
            if let (Some(h), Some(l)) = ((bytes[i + 1] as char).to_digit(16), (bytes[i + 2] as char).to_digit(16)) {
                out.push(((h << 4) | l) as u8);
                i += 3;
                continue;
            }
        }
        out.push(bytes[i]);
        i += 1;
    }
    out
}

fn decode_rfc2231_value(raw: &str) -> String {
    let v = raw.trim().trim_matches('"');
    if let Some((cs, rest)) = v.split_once('\'') {
        if let Some((_lang, encoded)) = rest.split_once('\'') {
            let bytes = percent_decode_bytes(encoded);
            return decode_bytes(&bytes, Some(cs));
        }
    }
    String::from_utf8_lossy(&percent_decode_bytes(v)).into_owned()
}

fn param(header: &str, key: &str) -> Option<String> {
    let lower_key = key.to_ascii_lowercase();
    let ext_key = format!("{lower_key}*");
    let mut parts = header.split(';').map(str::trim);
    let _main = parts.next()?;
    let mut plain = None;
    let mut ext = None;
    for p in parts {
        if let Some((k, v)) = p.split_once('=') {
            let lk = lower(k);
            let v = v.trim();
            if lk == ext_key {
                ext = Some(decode_rfc2231_value(v));
            } else if lk == lower_key {
                let v = if v.len() >= 2
                    && ((v.starts_with('"') && v.ends_with('"')) || (v.starts_with('<') && v.ends_with('>')))
                {
                    &v[1..v.len() - 1]
                } else {
                    v
                };
                plain = Some(v.to_string());
            }
        }
    }
    ext.or(plain)
}

fn content_type(headers: &[(String, String)]) -> String {
    header(headers, "Content-Type")
        .map(|v| v.split(';').next().unwrap_or("text/plain").trim().to_ascii_lowercase())
        .filter(|v| !v.is_empty())
        .unwrap_or_else(|| "text/plain".into())
}

fn charset(headers: &[(String, String)]) -> Option<String> {
    header(headers, "Content-Type").and_then(|v| param(v, "charset"))
}

fn decode_bytes(bytes: &[u8], charset: Option<&str>) -> String {
    let cs = charset.unwrap_or("utf-8").to_ascii_lowercase();
    if cs.contains("latin") || cs.contains("iso-8859-1") || cs.contains("windows-1252") || cs.contains("cp1252") {
        return bytes.iter().map(|b| *b as char).collect();
    }
    String::from_utf8_lossy(bytes).into_owned()
}

fn decode_base64_checked(input: &str) -> (Vec<u8>, bool) {
    let clean: String = input.chars().filter(|c| !c.is_whitespace()).collect();
    if clean.is_empty() {
        return (Vec::new(), false);
    }
    let mut s = clean;
    while !s.len().is_multiple_of(4) {
        s.push('=');
    }
    match STANDARD.decode(s.as_bytes()) {
        Ok(bytes) => (bytes, false),
        Err(_) => (Vec::new(), true),
    }
}

fn decode_base64(input: &str) -> Vec<u8> {
    decode_base64_checked(input).0
}

fn decode_quoted_printable(input: &str) -> Vec<u8> {
    let bytes = input.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'=' {
            if i + 2 < bytes.len() && bytes[i + 1] == b'\r' && bytes[i + 2] == b'\n' {
                i += 3;
                continue;
            }
            if i + 1 < bytes.len() && bytes[i + 1] == b'\n' {
                i += 2;
                continue;
            }
            if i + 2 < bytes.len() {
                let hi = (bytes[i + 1] as char).to_digit(16);
                let lo = (bytes[i + 2] as char).to_digit(16);
                if let (Some(h), Some(l)) = (hi, lo) {
                    out.push(((h << 4) | l) as u8);
                    i += 3;
                    continue;
                }
            }
        }
        out.push(bytes[i]);
        i += 1;
    }
    out
}

fn decode_transfer_checked(headers: &[(String, String)], body: &[u8]) -> (Vec<u8>, bool) {
    let enc = lower(header(headers, "Content-Transfer-Encoding").unwrap_or(""));
    if enc.contains("base64") {
        decode_base64_checked(&String::from_utf8_lossy(body))
    } else if enc.contains("quoted-printable") {
        (decode_quoted_printable(&String::from_utf8_lossy(body)), false)
    } else {
        (body.to_vec(), false)
    }
}

fn decode_transfer(headers: &[(String, String)], body: &[u8]) -> Vec<u8> {
    decode_transfer_checked(headers, body).0
}

fn split_multipart<'a>(body: &'a [u8], boundary: &str) -> Vec<&'a [u8]> {
    let marker = format!("--{boundary}");
    let mb = marker.as_bytes();
    let mut parts = vec![];
    let mut current_start: Option<usize> = None;
    let mut line_start = 0usize;
    let mut i = 0usize;
    while i <= body.len() {
        let line_end = if i == body.len() || body[i] == b'\n' {
            i
        } else {
            i += 1;
            continue;
        };
        let mut end = line_end;
        if end > line_start && body[end - 1] == b'\r' {
            end -= 1;
        }
        let line = &body[line_start..end];
        let trimmed = line.strip_suffix(b" ").unwrap_or(line);
        let is_marker = trimmed.starts_with(mb)
            && (trimmed.len() == mb.len() || trimmed[mb.len()..].starts_with(b"--") || trimmed[mb.len()] == b' ');
        if is_marker {
            if let Some(start) = current_start.take() {
                let mut part_end = line_start;
                if part_end > start && body[part_end - 1] == b'\n' {
                    part_end -= 1;
                }
                if part_end > start && body[part_end - 1] == b'\r' {
                    part_end -= 1;
                }
                if part_end >= start {
                    parts.push(&body[start..part_end]);
                }
            }
            if !trimmed[mb.len()..].starts_with(b"--") {
                current_start = Some((line_end + 1).min(body.len()));
            }
        }
        if i == body.len() {
            break;
        }
        i += 1;
        line_start = i;
    }
    if let Some(start) = current_start {
        if start < body.len() {
            parts.push(&body[start..]);
        }
    }
    parts
}

fn parse_part(headers: &[(String, String)], body: &[u8], depth: usize, state: &mut ParsedMail, parts_seen: &mut usize) {
    if depth > MAX_DEPTH {
        push_warning(
            state,
            "Message nesting exceeded the maximum MIME depth (12); deeper parts were left in the raw source.",
        );
        return;
    }
    if *parts_seen >= MAX_PARTS {
        push_warning(
            state,
            "Message exceeded the maximum MIME part count (200); remaining parts were left in the raw source.",
        );
        return;
    }
    *parts_seen += 1;
    let ctype = content_type(headers);
    if ctype.starts_with("multipart/") {
        if let Some(boundary) = header(headers, "Content-Type").and_then(|v| param(v, "boundary")) {
            let parts = split_multipart(body, &boundary);
            if parts.is_empty() && !body.trim_ascii().is_empty() {
                push_warning(
                    state,
                    "A multipart section had no matching boundary markers; inspect the raw source.",
                );
            }
            for part in parts {
                let (h, b) = split_headers(part);
                parse_part(&h, b, depth + 1, state, parts_seen);
            }
        } else {
            push_warning(
                state,
                "A multipart section is missing its boundary parameter; inspect the raw source.",
            );
        }
        return;
    }
    let (raw_decoded, bad_b64) = decode_transfer_checked(headers, body);
    if bad_b64 {
        push_warning(
            state,
            "A base64-encoded part could not be decoded cleanly; inspect the raw source.",
        );
    }
    let disposition = lower(header(headers, "Content-Disposition").unwrap_or(""));
    let filename = header(headers, "Content-Disposition")
        .and_then(|v| param(v, "filename"))
        .or_else(|| header(headers, "Content-Type").and_then(|v| param(v, "name")))
        .map(|v| decode_mime_words(&v))
        .unwrap_or_default();
    let content_id = header(headers, "Content-ID")
        .map(|v| v.trim().trim_matches(|c| c == '<' || c == '>').trim().to_string())
        .unwrap_or_default();
    let is_rfc822 = ctype == "message/rfc822";
    let is_attachment = is_rfc822
        || disposition.starts_with("attachment")
        || (!filename.is_empty() && !ctype.starts_with("text/plain") && !ctype.starts_with("text/html"))
        || (ctype.starts_with("application/")
            || ctype.starts_with("image/")
            || ctype.starts_with("audio/")
            || ctype.starts_with("video/"));
    let is_inline_image = ctype.starts_with("image/") && (disposition.starts_with("inline") || !content_id.is_empty());
    if is_attachment || is_inline_image {
        if !raw_decoded.is_empty() || !filename.is_empty() || !content_id.is_empty() {
            state.attachments.push(ParsedAttachment {
                filename: if filename.is_empty() {
                    if is_rfc822 {
                        "message.eml".into()
                    } else if content_id.is_empty() {
                        "attachment".into()
                    } else {
                        format!("{content_id}.{}", ctype.split('/').nth(1).unwrap_or("bin"))
                    }
                } else {
                    filename
                },
                content_type: ctype.clone(),
                content_id: content_id.clone(),
                inline: is_inline_image || disposition.starts_with("inline"),
                data: raw_decoded,
            });
        }
        return;
    }
    if ctype.starts_with("text/plain") || ctype.is_empty() {
        let text = decode_bytes(&raw_decoded, charset(headers).as_deref());
        if !state.has_plain || state.text.is_empty() {
            state.has_plain = true;
            state.text = text;
        } else if !text.trim().is_empty() {
            state.text.push_str("\n\n");
            state.text.push_str(&text);
        }
        if state.encoding.is_empty() {
            state.encoding = charset(headers).unwrap_or_else(|| "utf-8".into());
        }
    } else if ctype.starts_with("text/html") {
        let html = decode_bytes(&raw_decoded, charset(headers).as_deref());
        if state.html.is_empty() {
            state.html = html;
        }
        state.has_html = true;
        if state.encoding.is_empty() {
            state.encoding = charset(headers).unwrap_or_else(|| "utf-8".into());
        }
    }
}

fn decode_mime_words(value: &str) -> String {
    let re = Regex::new(r"=\?([^?]+)\?([bBqQ])\?([^?]*)\?=").ok();
    let Some(re) = re else {
        return value.to_string();
    };
    re.replace_all(value, |caps: &regex::Captures| {
        let cs = caps.get(1).map(|m| m.as_str().to_string());
        let enc = caps.get(2).map(|m| m.as_str().to_ascii_lowercase()).unwrap_or_default();
        let text = caps.get(3).map(|m| m.as_str()).unwrap_or("");
        let bytes = if enc == "b" {
            decode_base64(text)
        } else {
            let q = text.replace('_', " ");
            decode_quoted_printable(&q)
        };
        decode_bytes(&bytes, cs.as_deref())
    })
    .into_owned()
}

fn parse_addresses(value: &str) -> Vec<String> {
    let mut out = vec![];
    let decoded = decode_mime_words(value);
    for raw in decoded.split(',') {
        let raw = raw.trim();
        if raw.is_empty() {
            continue;
        }
        let addr = if let (Some(a), Some(b)) = (raw.rfind('<'), raw.rfind('>')) {
            if b > a + 1 {
                raw[a + 1..b].trim().to_string()
            } else {
                raw.to_string()
            }
        } else {
            raw.to_string()
        };
        let addr = addr.trim().trim_matches('"').to_string();
        if !addr.is_empty() {
            out.push(addr);
        }
    }
    out
}

fn display_name(value: &str) -> String {
    let decoded = decode_mime_words(value);
    if let Some(at) = decoded.rfind('<') {
        decoded[..at].trim().trim_matches('"').trim().to_string()
    } else {
        String::new()
    }
}

fn plain_from_html(html: &str) -> String {
    let mut s = html.to_string();
    for (re, rep) in [
        (r"(?is)<(script|style|head|title)\b[^>]*>.*?</\1\s*>", " "),
        (r"(?i)<br\s*/?>", "\n"),
        (r"(?i)</(p|div|tr|li|h[1-6])>", "\n"),
        (r"(?s)<[^>]+>", " "),
    ] {
        if let Ok(r) = Regex::new(re) {
            s = r.replace_all(&s, rep).into_owned();
        }
    }
    let mut out = String::with_capacity(s.len());
    for (i, part) in s.split('&').enumerate() {
        if i > 0 {
            let (name, rest) = match part.find(';') {
                Some(p) => (&part[..p], &part[p + 1..]),
                None => (part, ""),
            };
            let decoded = match name.to_ascii_lowercase().as_str() {
                "amp" => Some('&'),
                "lt" => Some('<'),
                "gt" => Some('>'),
                "quot" => Some('"'),
                "apos" | "#39" => Some('\''),
                "nbsp" => Some(' '),
                _ => None,
            };
            match decoded {
                Some(c) => {
                    out.push(c);
                    out.push_str(rest);
                }
                None => {
                    out.push('&');
                    out.push_str(part);
                }
            }
        } else {
            out.push_str(part);
        }
    }
    let collapse = Regex::new(r"[ \t\f\v]+").ok();
    let lines = Regex::new(r"\n\s*\n+").ok();
    if let Some(r) = collapse {
        out = r.replace_all(&out, " ").into_owned();
    }
    if let Some(r) = lines {
        out = r.replace_all(&out, "\n").into_owned();
    }
    out.trim().to_string()
}

fn extract_links(html: &str, text: &str) -> Vec<ExtractedLink> {
    let mut out: Vec<ExtractedLink> = vec![];
    let mut seen = HashMap::new();
    let href_re = Regex::new(r#"(?is)<a\b[^>]*\bhref\s*=\s*(?:"([^"]*)"|'([^']*)'|([^\s>]+))[^>]*>(.*?)</a\s*>"#).ok();
    if let Some(re) = href_re {
        for cap in re.captures_iter(html) {
            let url = cap
                .get(1)
                .or_else(|| cap.get(2))
                .or_else(|| cap.get(3))
                .map(|m| m.as_str().trim().to_string())
                .unwrap_or_default();
            let label = cap.get(4).map(|m| plain_from_html(m.as_str())).unwrap_or_default();
            if url.is_empty() {
                continue;
            }
            if *seen.entry(url.clone()).or_insert(0) == 0 {
                seen.insert(url.clone(), 1);
                out.push(ExtractedLink {
                    url,
                    text: label,
                    kind: "link".into(),
                    context: "html".into(),
                });
            }
        }
    }
    let img_re = Regex::new(r#"(?is)<img\b[^>]*\bsrc\s*=\s*(?:"([^"]*)"|'([^']*)'|([^\s>]+))[^>]*>"#).ok();
    if let Some(re) = img_re {
        for cap in re.captures_iter(html) {
            let url = cap
                .get(1)
                .or_else(|| cap.get(2))
                .or_else(|| cap.get(3))
                .map(|m| m.as_str().trim().to_string())
                .unwrap_or_default();
            if url.is_empty() {
                continue;
            }
            if *seen.entry(url.clone()).or_insert(0) == 0 {
                seen.insert(url.clone(), 1);
                out.push(ExtractedLink {
                    url,
                    text: String::new(),
                    kind: "image".into(),
                    context: "html".into(),
                });
            }
        }
    }
    let url_re =
        Regex::new(r#"(?i)\b(?:https?://\[[0-9a-f:.]+\][^\s<>"')\]]*|(?:https?://|mailto:)[^\s<>"')\]]+)"#).ok();
    if let Some(re) = url_re {
        for hay in [text, html] {
            for m in re.find_iter(hay) {
                let url = m.as_str().trim_end_matches(['.', ',', ';']).to_string();
                if *seen.entry(url.clone()).or_insert(0) == 0 {
                    seen.insert(url.clone(), 1);
                    out.push(ExtractedLink {
                        url,
                        text: String::new(),
                        kind: "text".into(),
                        context: if hay == text { "text" } else { "html-text" }.into(),
                    });
                }
            }
        }
    }
    out.truncate(500);
    out
}

pub fn parse_mail(raw: &[u8]) -> ParsedMail {
    let (headers, body) = split_headers(raw);
    let mut mail = ParsedMail {
        headers: headers.clone(),
        ..Default::default()
    };
    if headers.len() >= 500 {
        push_warning(
            &mut mail,
            "Message exceeded the 500-header display limit; extra headers stay in the raw source.",
        );
    }
    if raw.len() > MAX_HEADER_BYTES && body.is_empty() {
        push_warning(
            &mut mail,
            "Message headers exceeded the 1 MiB parser limit; inspect the raw source.",
        );
    }
    if let Some(v) = header(&headers, "From") {
        mail.from_name = display_name(v);
        mail.from_address = parse_addresses(v).into_iter().next().unwrap_or_default();
    }
    mail.to = headers_all(&headers, "To")
        .into_iter()
        .flat_map(parse_addresses)
        .collect();
    mail.cc = headers_all(&headers, "Cc")
        .into_iter()
        .flat_map(parse_addresses)
        .collect();
    mail.bcc = headers_all(&headers, "Bcc")
        .into_iter()
        .flat_map(parse_addresses)
        .collect();
    mail.reply_to = headers_all(&headers, "Reply-To")
        .into_iter()
        .flat_map(parse_addresses)
        .collect();
    mail.subject = decode_mime_words(header(&headers, "Subject").unwrap_or("")).replace(['\r', '\n'], " ");
    mail.message_id = header(&headers, "Message-ID")
        .or_else(|| header(&headers, "Message-Id"))
        .unwrap_or("")
        .trim()
        .trim_matches(|c| c == '<' || c == '>')
        .to_string();
    mail.in_reply_to = header(&headers, "In-Reply-To")
        .unwrap_or("")
        .trim()
        .trim_matches(|c| c == '<' || c == '>')
        .to_string();
    mail.references = header(&headers, "References")
        .unwrap_or("")
        .split_whitespace()
        .map(|v| v.trim_matches(|c| c == '<' || c == '>').to_string())
        .filter(|v| !v.is_empty())
        .collect();
    let mut parts_seen = 0;
    parse_part(&headers, body, 0, &mut mail, &mut parts_seen);
    if mail.text.trim().is_empty() && !mail.html.trim().is_empty() {
        mail.text = plain_from_html(&mail.html);
    }
    if mail.encoding.is_empty() {
        mail.encoding = "utf-8".into();
    }
    if !mail.has_plain && !mail.has_html && !mail.text.is_empty() {
        let mut all = String::new();
        if let Some(v) = header(&headers, "Content-Type") {
            if v.to_ascii_lowercase().contains("text/plain") {
                all = decode_bytes(&decode_transfer(&headers, body), charset(&headers).as_deref());
            }
        }
        if all.is_empty() && !mail.text.is_empty() {
            all = mail.text.clone();
        }
        if !all.is_empty() && mail.text.is_empty() {
            mail.text = all;
        }
    }
    let without_headers: String = if mail.text.trim().is_empty() {
        plain_from_html(&mail.html)
    } else {
        mail.text.clone()
    };
    mail.preview = without_headers
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .chars()
        .take(220)
        .collect();
    mail.links = extract_links(&mail.html, &mail.text);
    let mut h = Sha256::new();
    h.update(mail.subject.as_bytes());
    h.update(b"\n");
    h.update(mail.from_address.as_bytes());
    h.update(b"\n");
    for to in &mail.to {
        h.update(to.as_bytes());
        h.update(b",");
    }
    h.update(b"\n");
    h.update(mail.text.as_bytes());
    h.update(b"\n");
    h.update(mail.html.as_bytes());
    for a in &mail.attachments {
        h.update(a.filename.as_bytes());
        h.update(&a.data);
    }
    mail.fingerprint = format!("{:x}", h.finalize());
    mail
}

pub fn split_header_value(value: &str) -> Vec<String> {
    value
        .split([',', ';'])
        .map(|v| v.trim().to_string())
        .filter(|v| !v.is_empty())
        .collect()
}
