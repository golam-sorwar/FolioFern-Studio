//! Local validation, link inspection and developer helpers for captured emails.
use crate::mime::{ParsedAttachment, ParsedMail};
use crate::{MailLink, MailValidation};
use regex::Regex;
use std::collections::HashSet;

fn warning(code: &str, severity: &str, title: &str, next: &str) -> MailValidation {
    MailValidation {
        code: code.into(),
        severity: severity.into(),
        title: title.into(),
        next: next.into(),
    }
}

fn extract_host(url: &str) -> Option<String> {
    let trimmed = url.trim();
    let rest = trimmed
        .strip_prefix("https://")
        .or_else(|| trimmed.strip_prefix("http://"))
        .or_else(|| trimmed.strip_prefix("HTTPS://"))
        .or_else(|| trimmed.strip_prefix("HTTP://"))?;
    let authority = rest.split(['/', '?', '#']).next().unwrap_or("");
    let host_port = authority.rsplit('@').next().unwrap_or(authority);
    let host = if let Some(after) = host_port.strip_prefix('[') {
        after.split(']').next().unwrap_or("").to_string()
    } else {
        host_port.split(':').next().unwrap_or("").to_string()
    };
    let lower = host.trim().to_ascii_lowercase();
    (!lower.is_empty()).then_some(lower)
}

fn link_text_mismatch(text: &str, url: &str) -> bool {
    let Some(real_host) = extract_host(url) else {
        return false;
    };
    let trimmed = text.trim();
    if let Some(shown_host) = extract_host(trimmed) {
        return shown_host != real_host;
    }
    let re = Regex::new(r"(?i)^(?:www\.)?([a-z0-9-]+(?:\.[a-z0-9-]+)+)(?:[/?#].*)?$").ok();
    if let Some(cap) = re.and_then(|r| r.captures(trimmed)) {
        if let Some(m) = cap.get(1) {
            let shown = m.as_str().to_ascii_lowercase();
            let norm_real = real_host.strip_prefix("www.").unwrap_or(&real_host);
            let norm_shown = shown.strip_prefix("www.").unwrap_or(&shown);
            return norm_shown != norm_real;
        }
    }
    false
}

/// Recipients present in the SMTP envelope but absent from visible To/Cc/Bcc headers.
/// Never guesses or labels these as Bcc automatically.
pub fn envelope_only_recipients(envelope_to: &[String], to: &[String], cc: &[String], bcc: &[String]) -> Vec<String> {
    let visible: HashSet<String> = to
        .iter()
        .chain(cc.iter())
        .chain(bcc.iter())
        .map(|s| s.trim().to_ascii_lowercase())
        .collect();
    let mut out = Vec::new();
    for addr in envelope_to {
        let key = addr.trim().to_ascii_lowercase();
        if !key.is_empty() && !visible.contains(&key) && !out.iter().any(|x: &String| x.eq_ignore_ascii_case(addr)) {
            out.push(addr.clone());
        }
    }
    out
}

pub fn inspect_links(parsed: &ParsedMail) -> Vec<MailLink> {
    parsed
        .links
        .iter()
        .take(500)
        .map(|link| {
            let url = link.url.trim().to_string();
            let lower = url.to_ascii_lowercase();
            let secure = lower.starts_with("https://");
            let local = extract_host(&lower).is_some_and(|host| crate::is_loopback_host(&host) || host == "0.0.0.0");
            let valid = lower.starts_with("http://")
                || lower.starts_with("https://")
                || lower.starts_with("mailto:")
                || lower.starts_with("tel:")
                || lower.starts_with("cid:")
                || lower.starts_with("data:image/")
                || lower.starts_with('#');
            let mismatched = valid && link.kind == "link" && link_text_mismatch(&link.text, &url);
            let note = if !valid {
                if lower.starts_with("javascript:") || lower.starts_with("vbscript:") {
                    "Active or unsafe link".into()
                } else {
                    "Relative or malformed address".into()
                }
            } else if mismatched {
                "Link text does not match destination".into()
            } else if local {
                "Points to this computer".into()
            } else if lower.starts_with("http://") {
                "Not encrypted (HTTP)".into()
            } else if lower.starts_with("cid:") {
                "Embedded email resource".into()
            } else {
                "OK (not fetched)".into()
            };
            MailLink {
                url,
                text: link.text.clone(),
                kind: link.kind.clone(),
                context: link.context.clone(),
                secure,
                local,
                valid,
                note,
            }
        })
        .collect()
}

/// Returns `(high_confidence_codes, uncertain_codes)`. Leading zeros are always preserved.
pub fn extract_codes(parsed: &ParsedMail) -> (Vec<String>, Vec<String>) {
    let mut sure: Vec<String> = vec![];
    let mut uncertain: Vec<String> = vec![];
    let hay = format!("{}\n{}", parsed.subject, parsed.text);
    let re =
        Regex::new(r"(?i)\b(?:otp|code|verification|verify|passcode|pin|one[- ]time)\b[^\d]{0,30}(\d{4,8})\b").ok();
    if let Some(re) = re {
        for cap in re.captures_iter(&hay) {
            if let Some(m) = cap.get(1) {
                let v = m.as_str().to_string();
                if !sure.contains(&v) && sure.len() < 10 {
                    sure.push(v);
                }
            }
        }
    }
    let card = Regex::new(r"\b(\d{4}[- ]?\d{4}[- ]?\d{4}[- ]?\d{4})\b").ok();
    if let Some(re) = card {
        for cap in re.captures_iter(&hay) {
            if let Some(m) = cap.get(0) {
                let digits: String = m.as_str().chars().filter(|c| c.is_ascii_digit()).collect();
                if !sure.contains(&digits) && !uncertain.contains(&digits) && uncertain.len() < 10 {
                    uncertain.push(digits);
                }
            }
        }
    }
    (sure, uncertain)
}

pub fn verification_codes(parsed: &ParsedMail) -> Vec<String> {
    extract_codes(parsed).0
}

pub fn reset_links(links: &[MailLink]) -> Vec<String> {
    links
        .iter()
        .filter(|l| {
            l.kind != "image" && {
                let lower = l.url.to_ascii_lowercase();
                lower.starts_with("http")
                    && (lower.contains("reset")
                        || lower.contains("recover")
                        || lower.contains("set-password")
                        || lower.contains("password"))
            }
        })
        .map(|l| l.url.clone())
        .take(20)
        .collect()
}

pub fn activation_links(links: &[MailLink]) -> Vec<String> {
    links
        .iter()
        .filter(|l| {
            l.kind != "image" && {
                let lower = l.url.to_ascii_lowercase();
                lower.starts_with("http")
                    && (lower.contains("verify")
                        || lower.contains("activate")
                        || lower.contains("confirm")
                        || lower.contains("validate")
                        || lower.contains("invite")
                        || lower.contains("signup"))
            }
        })
        .map(|l| l.url.clone())
        .take(20)
        .collect()
}

fn broken_html(html: &str) -> Option<String> {
    let lower = html.to_ascii_lowercase();
    let tags = ["div", "table", "tr", "td", "html", "body", "span"];
    for tag in tags {
        let open = format!("<{tag}");
        let close = format!("</{tag}");
        let opens = lower.matches(&open).count();
        let closes = lower.matches(&close).count();
        if opens != closes {
            return Some(format!("<{tag}> appears {opens} time(s) and </{tag}> {closes} time(s)"));
        }
    }
    None
}

fn contains_sensitive(raw: &str) -> Vec<&'static str> {
    let mut found = vec![];
    let patterns = [
        (r"(?i)\b(?:password|passwd|pwd)\s*[:=]\s*\S{3,}", "password"),
        (
            r"(?i)\b(?:api[_-]?key|secret[_-]?key|access[_-]?token|bearer)\s*[:=]?\s*[A-Za-z0-9._-]{12,}",
            "token or API key",
        ),
        (r"(?i)-----BEGIN [A-Z ]*PRIVATE KEY-----", "private key"),
        (r"\bsk_(?:live|test)_[A-Za-z0-9]{8,}", "API key"),
    ];
    for (pat, label) in patterns {
        if let Ok(re) = Regex::new(pat) {
            if re.is_match(raw) {
                found.push(label);
            }
        }
    }
    found
}

pub fn validate_mail(
    parsed: &ParsedMail,
    raw_size: u64,
    duplicate_of: Option<i64>,
    attachments: &[ParsedAttachment],
) -> Vec<MailValidation> {
    let mut out = vec![];
    if parsed.subject.trim().is_empty() {
        out.push(warning(
            "missing-subject",
            "warning",
            "Missing subject",
            "Add a subject so the test email is easy to find.",
        ));
    }
    let body_text = parsed.text.trim();
    let body_html = parsed.html.trim();
    if body_text.is_empty() && body_html.is_empty() {
        out.push(warning(
            "empty-body",
            "error",
            "Empty message body",
            "Add plain text or HTML content before sending.",
        ));
    }
    if parsed.has_html && !parsed.has_plain {
        out.push(warning(
            "missing-plain-text",
            "warning",
            "No plain-text alternative",
            "Add a text/plain part beside the HTML part for clients that do not show HTML.",
        ));
    }
    let from = parsed.from_address.trim();
    let simple_addr = Regex::new(r"^[^@\s]+@[^@\s]+\.[^@\s]+$").ok();
    if from.is_empty() || !simple_addr.as_ref().is_some_and(|r| r.is_match(from)) {
        out.push(warning(
            "invalid-sender",
            "error",
            "Missing or invalid sender",
            "Set a valid From address such as no-reply@example.test.",
        ));
    }
    if parsed.to.is_empty() && parsed.cc.is_empty() && parsed.bcc.is_empty() {
        out.push(warning(
            "missing-recipient",
            "error",
            "No recipient found",
            "Add a To, Cc or Bcc recipient.",
        ));
    }
    if let Some(problem) = broken_html(body_html) {
        out.push(warning(
            "broken-html",
            "warning",
            "Possibly broken HTML",
            &format!("{problem}. Check matching opening and closing tags."),
        ));
    }
    let img_tag = Regex::new(r"(?is)<img\b[^>]*>").ok();
    let has_alt = Regex::new(r"(?i)\balt\s*=").ok();
    if let (Some(img), Some(alt)) = (img_tag, has_alt) {
        let missing = img.find_iter(body_html).filter(|m| !alt.is_match(m.as_str())).count();
        if missing > 0 {
            out.push(warning(
                "missing-alt-text",
                "warning",
                &format!("{missing} picture(s) without alt text"),
                "Add alt text to every important picture for screen readers.",
            ));
        }
    }
    let cid_re = Regex::new(r#"(?i)cid:([^"'\s)>]+)"#).ok();
    if let Some(re) = cid_re {
        let ids: HashSet<String> = attachments
            .iter()
            .map(|a| a.content_id.to_ascii_lowercase())
            .filter(|id| !id.is_empty())
            .collect();
        for cap in re.captures_iter(body_html) {
            let id = cap.get(1).map(|m| m.as_str().to_ascii_lowercase()).unwrap_or_default();
            if !id.is_empty() && !ids.contains(&id) {
                out.push(warning(
                    "missing-embedded-resource",
                    "warning",
                    "Missing embedded resource",
                    &format!("The HTML refers to cid:{id}, but no embedded part has that Content-ID."),
                ));
                break;
            }
        }
    }
    if body_html.to_ascii_lowercase().contains("href=\"cid:") {
        out.push(warning(
            "incorrect-attachment-reference",
            "warning",
            "Attachment reference may be wrong",
            "Use an ordinary URL for links; cid: references are for embedded images.",
        ));
    }
    let links = inspect_links(parsed);
    let invalid: Vec<_> = links.iter().filter(|l| !l.valid).collect();
    if !invalid.is_empty() {
        out.push(warning(
            "invalid-link",
            "warning",
            &format!("{} invalid or unsafe link(s)", invalid.len()),
            &format!("Check link addresses such as {}", invalid[0].url),
        ));
    }
    let local: Vec<_> = links.iter().filter(|l| l.local).collect();
    if !local.is_empty() {
        out.push(warning(
            "localhost-link",
            "warning",
            &format!("{} link(s) point to localhost", local.len()),
            &format!("Replace {} with the public address before production.", local[0].url),
        ));
    }
    let mismatched: Vec<_> = links
        .iter()
        .filter(|l| l.note == "Link text does not match destination")
        .collect();
    if !mismatched.is_empty() {
        out.push(warning(
            "mismatched-link-text",
            "warning",
            &format!("{} link(s) show a different address than they open", mismatched.len()),
            &format!("Check the destination behind “{}”.", mismatched[0].text),
        ));
    }
    for pw in &parsed.parse_warnings {
        out.push(warning("mime-parse-limit", "warning", "MIME parsing note", pw));
    }
    let template_re =
        Regex::new(r"\{\{[^{}]{1,120}\}\}|\$\{[^{}]{1,120}\}|<%[^%]{1,120}%>|\{%[^%]{1,120}%\}|#\{[^{}]{1,120}\}").ok();
    if let Some(re) = template_re {
        let hay = format!("{}\n{}\n{}", parsed.subject, parsed.text, parsed.html);
        if let Some(m) = re.find(&hay) {
            out.push(warning(
                "unresolved-template",
                "error",
                "Unresolved template variable",
                &format!(
                    "Found {}. Replace it with a real value or render the template first.",
                    m.as_str()
                ),
            ));
        }
    }
    let placeholder_re = Regex::new(r"(?i)\b(undefined|null|NaN|\[object Object\]|TODO|FIXME)\b").ok();
    if let Some(re) = placeholder_re {
        let hay = format!("{}\n{}", parsed.subject, parsed.text);
        if let Some(m) = re.find(&hay) {
            out.push(warning(
                "missing-dynamic-value",
                "warning",
                "Possible missing dynamic value",
                &format!("Found “{}”. Check template data before sending.", m.as_str()),
            ));
        }
    }
    if let Some(dup) = duplicate_of {
        out.push(warning(
            "duplicate-message",
            "info",
            "Repeated message",
            &format!("The same content was already captured as message #{dup}."),
        ));
    }
    if raw_size > 10 * 1024 * 1024 {
        out.push(warning(
            "large-message",
            "warning",
            &format!("Large message ({:.1} MB)", raw_size as f64 / 1_048_576.0),
            "Large test emails can slow clients and hit real mailbox size limits.",
        ));
    }
    let sensitive = contains_sensitive(&format!("{}\n{}\n{}", parsed.subject, parsed.text, parsed.html));
    if !sensitive.is_empty() {
        out.push(warning(
            "sensitive-information",
            "warning",
            "Potentially sensitive information",
            &format!(
                "The message looks like it contains {}. Treat this captured copy as private.",
                sensitive.join(", ")
            ),
        ));
    }
    if parsed.has_html && !body_html.is_empty() && !body_html.to_ascii_lowercase().contains("lang=") {
        out.push(warning(
            "missing-language",
            "info",
            "HTML has no language",
            "Add lang=\"en\" or the correct language to the html element.",
        ));
    }
    out
}
