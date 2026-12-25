//! Shared secret detection for developer tools that mask HAR captures and `.env` values.

use regex::Regex;
use serde::de::{DeserializeSeed, Deserializer, MapAccess, SeqAccess, Visitor};
use std::sync::LazyLock;

/// Placeholder written for redacted values.
pub(crate) const REDACTED_VALUE: &str = "[REDACTED]";

static PROSE_SECRET_RE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(
        r#"(?i)\b((?:(?:api|access|private|secret|master|signing|encryption|client|auth|session|refresh|reset|verification|recovery|bearer)\s+)?(?:password|passwd|passcode|passphrase|secret|token|apikey|key|credential|cookie|session|otp|totp|mfa|ticket|pin|jwt))\b(\s+(?:is|was)\s+|\s*[:=]\s*)("[^"]*"|'[^']*'|[^\s&;,<>()"']+)"#,
    )
    .expect("valid prose secret pattern")
});

static ISO_TIMESTAMP_RE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"^\d{4}-\d{2}-\d{2}[Tt ]\d{2}:\d{2}(?::\d{2}(?:[.,]\d{1,9})?)?(?:[Zz]|[+-]\d{2}:?\d{2})?$")
        .expect("valid ISO timestamp pattern")
});

static ISO_DATE_HOUR_RE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"^\d{4}-\d{2}-\d{2}[Tt ]\d{2}$").expect("valid ISO date-hour prefix pattern"));

fn is_iso_timestamp(value: &str) -> bool {
    ISO_TIMESTAMP_RE.is_match(value.trim())
}

fn is_iso_date_hour_prefix(value: &str) -> bool {
    ISO_DATE_HOUR_RE.is_match(value.trim())
}

fn unwrap_bracketed_timestamp(value: &str) -> &str {
    let trimmed = value.trim();
    trimmed
        .strip_prefix('[')
        .and_then(|rest| rest.strip_suffix(']'))
        .unwrap_or(trimmed)
}

fn is_plain_timestamp_assignment(raw: &str) -> bool {
    let Some((key, value)) = raw.trim().split_once(['=', ':']) else {
        return false;
    };
    !key.is_empty() && is_iso_timestamp(value) && plain_key(key) && !key_sensitive(key) && !name_looks_like_secret(key)
}

pub(crate) fn prose_secret_re() -> &'static Regex {
    &PROSE_SECRET_RE
}

/// Common status adjectives that follow "password is ..." in non-secret messages.
pub(crate) fn prose_value_is_benign(raw: &str, is_verb: bool) -> bool {
    let trimmed = raw.trim().trim_matches(['"', '\'']).trim_end_matches(['.', '!', '?']);
    if trimmed.is_empty() || trimmed == REDACTED_VALUE {
        return true;
    }
    if !is_verb {
        return false;
    }
    let lower = trimmed.to_ascii_lowercase();
    matches!(
        lower.as_str(),
        "required"
            | "invalid"
            | "expired"
            | "missing"
            | "empty"
            | "incorrect"
            | "wrong"
            | "valid"
            | "set"
            | "unset"
            | "masked"
            | "redacted"
            | "hidden"
            | "changed"
            | "updated"
            | "reset"
            | "not"
            | "too"
            | "none"
            | "null"
            | "true"
            | "false"
            | "ok"
            | "enabled"
            | "disabled"
            | "accepted"
            | "rejected"
            | "denied"
            | "granted"
            | "verified"
            | "unverified"
            | "checked"
            | "unchecked"
            | "unknown"
    )
}

fn percent_decode_lossy(input: &str) -> String {
    let bytes = input.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%' && i + 2 < bytes.len() {
            if let (Some(hi), Some(lo)) = (hex_val(bytes[i + 1]), hex_val(bytes[i + 2])) {
                out.push((hi << 4) | lo);
                i += 3;
                continue;
            }
        }
        out.push(bytes[i]);
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

fn hex_val(b: u8) -> Option<u8> {
    match b {
        b'0'..=b'9' => Some(b - b'0'),
        b'a'..=b'f' => Some(b - b'a' + 10),
        b'A'..=b'F' => Some(b - b'A' + 10),
        _ => None,
    }
}

fn split_words(name: &str) -> Vec<String> {
    let chars: Vec<char> = name.chars().collect();
    let mut out = Vec::new();
    let mut word = String::new();
    for (i, &c) in chars.iter().enumerate() {
        if !c.is_ascii_alphanumeric() {
            if !word.is_empty() {
                out.push(std::mem::take(&mut word).to_ascii_lowercase());
            }
            continue;
        }
        let prev = i.checked_sub(1).and_then(|k| chars.get(k).copied());
        let next = chars.get(i + 1).copied();
        let boundary = !word.is_empty()
            && prev.is_some_and(|p| p.is_ascii_lowercase() || p.is_ascii_digit())
            && c.is_ascii_uppercase()
            || c.is_ascii_uppercase()
                && next.is_some_and(|n| n.is_ascii_lowercase())
                && prev.is_some_and(|p| p.is_ascii_uppercase())
                && word.chars().any(|w| w.is_ascii_uppercase());
        if boundary && !word.is_empty() {
            out.push(std::mem::take(&mut word).to_ascii_lowercase());
        }
        word.push(c);
    }
    if !word.is_empty() {
        out.push(word.to_ascii_lowercase());
    }
    out
}

/// Whether a field name, query key, header name or `.env` key likely holds a secret.
pub(crate) fn key_sensitive(name: &str) -> bool {
    let lower = name.trim().to_ascii_lowercase();
    if lower.is_empty() {
        return false;
    }
    if matches!(lower.as_str(), "author" | "authors" | "authority") {
        return false;
    }
    if matches!(
        lower.as_str(),
        "country_code"
            | "country-code"
            | "countrycode"
            | "api_url"
            | "api-url"
            | "apiurl"
            | "api-version"
            | "api_version"
            | "apiversion"
            | "x-api-version"
            | "x-api-url"
            | "session_lifetime"
            | "session-lifetime"
            | "sessionlifetime"
    ) {
        return false;
    }
    let words = split_words(name);
    const EXACT: &[&str] = &[
        "pw",
        "pgpass",
        "passphrase",
        "pat",
        "seed",
        "mnemonic",
        "license",
        "basic",
        "totp",
        "mfa",
        "tan",
        "ticket",
        "rlkey",
        "pass",
        "passwd",
        "password",
        "pwd",
        "key",
        "keys",
        "secret",
        "secrets",
        "token",
        "tokens",
        "auth",
        "authorization",
        "cookie",
        "cookies",
        "apikey",
        "accesskey",
        "privatekey",
        "secretkey",
        "masterkey",
        "signing",
        "encryption",
        "cert",
        "certificate",
        "dsn",
        "credential",
        "credentials",
        "session",
        "sid",
        "sig",
        "signature",
        "bearer",
        "jwt",
        "csrf",
        "xsrf",
        "nonce",
        "saml",
        "assertion",
        "codeverifier",
        "clientcert",
        "webhook",
        "webhooks",
        "salt",
        "otp",
        "pin",
        "passcode",
        "magic",
        "state",
        "relaystate",
        "code",
        "reset",
        "recovery",
        "activation",
        "verify",
        "verification",
        "invite",
        "invitation",
        "unlock",
        "confirm",
        "confirmation",
        "api",
        "databaseurl",
        "connectionstring",
    ];
    if words.iter().any(|w| EXACT.contains(&w.as_str())) {
        return true;
    }
    if lower.starts_with("author") {
        return false;
    }
    let compact: String = lower.chars().filter(|c| c.is_ascii_alphanumeric()).collect();
    const PARTS: &[&str] = &[
        "token",
        "secret",
        "passw",
        "auth",
        "cookie",
        "apikey",
        "accesskey",
        "privatekey",
        "clientcert",
        "csrf",
        "xsrf",
        "nonce",
        "saml",
        "assertion",
        "codeverifier",
        "credential",
        "session",
        "signature",
        "bearer",
        "jwt",
        "webhook",
        "signing",
        "encryption",
        "cert",
        "databaseurl",
        "connectionstring",
        "passcode",
        "recovery",
        "activation",
        "verification",
        "invitation",
        "relaystate",
    ];
    PARTS.iter().any(|p| compact.contains(p))
}

fn normalize_segment(part: &str) -> String {
    part.chars()
        .filter(|c| c.is_ascii_alphanumeric())
        .map(|c| c.to_ascii_lowercase())
        .collect()
}

/// Whether one path segment names a credential, token, webhook or account action.
pub(crate) fn path_segment_sensitive(part: &str) -> bool {
    let norm = normalize_segment(part);
    if norm.is_empty() {
        return false;
    }
    const EXACT: &[&str] = &[
        "token",
        "accesstoken",
        "refreshtoken",
        "resettoken",
        "idtoken",
        "password",
        "passwd",
        "pass",
        "pwd",
        "secret",
        "secrets",
        "bearer",
        "jwt",
        "apikey",
        "accesskey",
        "accesskeyid",
        "privatekey",
        "key",
        "keys",
        "auth",
        "authorization",
        "credential",
        "credentials",
        "session",
        "sid",
        "sig",
        "signature",
        "sign",
        "reset",
        "webhook",
        "webhooks",
        "hook",
        "hooks",
        "verify",
        "verification",
        "confirm",
        "confirmation",
        "activate",
        "activation",
        "login",
        "signin",
        "sso",
        "join",
        "share",
        "invitations",
        "unsubscribe",
        "ticket",
        "mfa",
        "totp",
        "passphrase",
        "invite",
        "invitation",
        "recovery",
        "recover",
        "unlock",
        "magic",
        "otp",
        "pin",
        "passcode",
        "nonce",
        "csrf",
        "xsrf",
        "saml",
        "assertion",
        "codeverifier",
        "clientcert",
        "dsn",
        "salt",
    ];
    if EXACT.contains(&norm.as_str()) {
        return true;
    }
    if matches!(norm.as_str(), "preset" | "presets") || norm.starts_with("author") {
        return false;
    }
    const PARTS: &[&str] = &[
        "token",
        "secret",
        "passw",
        "password",
        "passwd",
        "credential",
        "session",
        "signature",
        "bearer",
        "jwt",
        "apikey",
        "accesskey",
        "privatekey",
        "clientcert",
        "codeverifier",
        "webhook",
        "reset",
        "verify",
        "activation",
        "invite",
        "recovery",
        "unlock",
        "magic",
        "salt",
        "saml",
        "assertion",
        "csrf",
        "xsrf",
        "nonce",
    ];
    PARTS.iter().any(|p| norm.contains(p))
}

/// Whether one piece of a path, field name or key has the shape of a credential.
pub(crate) fn segment_looks_like_secret(part: &str) -> bool {
    let part = part.trim();
    if part.len() < 8 || part.chars().any(char::is_whitespace) {
        return false;
    }
    // ISO-8601 timestamps and their date-hour prefixes pair an uppercase T with digits, not credentials.
    if is_iso_date_hour_prefix(part) || is_iso_timestamp(part) {
        return false;
    }
    if looks_like_jwt(part) || has_known_prefix(part) || value_looks_opaque(part) {
        return true;
    }
    let bytes = part.as_bytes();
    let upper = bytes.iter().any(u8::is_ascii_uppercase);
    let lower = bytes.iter().any(u8::is_ascii_lowercase);
    let digit = bytes.iter().any(u8::is_ascii_digit);
    let separator = bytes.iter().any(|b| matches!(b, b'_' | b'-' | b'.'));
    if part.len() >= 12 && upper && digit {
        return true;
    }
    if part.len() >= 12 && upper && !lower && separator {
        return true;
    }
    if part.len() >= 16 && upper && !lower {
        return true;
    }
    if part.len() >= 16
        && digit
        && (upper || lower)
        && bytes
            .iter()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_'))
    {
        return true;
    }
    false
}

/// Whether a field, header or key name itself carries a credential-like value.
pub(crate) fn name_looks_like_secret(name: &str) -> bool {
    let name = name.trim();
    if name.eq_ignore_ascii_case("Content-Security-Policy") || name.eq_ignore_ascii_case("Access-Control-Allow-Origin")
    {
        return false;
    }
    if name.is_empty() || is_iso_date_hour_prefix(name) || is_iso_timestamp(name) {
        return false;
    }
    if text_has_secret(name) || value_has_credential_shape(name) {
        return true;
    }
    name.split(|c: char| !c.is_ascii_alphanumeric() && !matches!(c, '_' | '-' | '.'))
        .filter(|part| !part.is_empty())
        .any(segment_looks_like_secret)
}

pub(crate) fn host_is_webhook(host: &str) -> bool {
    let host = host.trim_matches(['[', ']', '.']).to_ascii_lowercase();
    let host = host.split(':').next().unwrap_or(&host);
    host.starts_with("hooks.")
        || host.contains("webhook")
        || host == "maker.ifttt.com"
        || (host.starts_with("hook.") && host.ends_with(".make.com"))
}

fn looks_like_jwt(value: &str) -> bool {
    let mut parts = value.split('.');
    let (Some(header), Some(payload), Some(sig), None) = (parts.next(), parts.next(), parts.next(), parts.next())
    else {
        return false;
    };
    header.len() >= 8
        && header.starts_with("eyJ")
        && !payload.is_empty()
        && [header, payload, sig].iter().all(|part| {
            part.bytes()
                .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_' || b == b'=')
        })
}

pub(crate) fn has_known_prefix(value: &str) -> bool {
    let trimmed = value.trim_matches(|c: char| c.is_ascii_punctuation() && !matches!(c, '_' | '-' | '.' | '/' | '+'));
    const PREFIXES: &[&str] = &[
        "sk_live_",
        "sk_test_",
        "rk_live_",
        "rk_test_",
        "sk-proj-",
        "ghp_",
        "gho_",
        "ghu_",
        "ghs_",
        "ghr_",
        "github_pat_",
        "glpat-",
        "xoxb-",
        "xoxp-",
        "xoxa-",
        "xoxr-",
        "xoxs-",
        "dop_v1_",
        "npm_",
        "pypi-",
        "hf_",
        "EAA",
    ];
    if PREFIXES
        .iter()
        .any(|p| trimmed.split_once(*p).is_some_and(|(_, tail)| tail.len() >= 4))
    {
        return true;
    }
    if (trimmed.starts_with("AKIA") || trimmed.starts_with("ASIA")) && trimmed.len() >= 16 {
        return true;
    }
    if trimmed.starts_with("AIza") && trimmed.len() >= 20 {
        return true;
    }
    if trimmed.starts_with("sk-") && trimmed.len() >= 20 {
        return true;
    }
    if (trimmed.starts_with("ya29.") || trimmed.starts_with("SG.")) && trimmed.len() >= 12 {
        return true;
    }
    trimmed.contains("-----BEGIN ")
}

fn looks_like_auth_scheme(value: &str) -> bool {
    let mut parts = value.split_whitespace();
    let Some(scheme) = parts.next() else {
        return false;
    };
    let scheme = scheme.to_ascii_lowercase();
    let rest = parts.next().unwrap_or_default();
    matches!(
        scheme.as_str(),
        "bearer" | "basic" | "token" | "apikey" | "api-key" | "digest" | "negotiate" | "hmac" | "oauth"
    ) && !rest.is_empty()
}

fn value_looks_opaque(value: &str) -> bool {
    if value.len() < 20
        || value.chars().any(char::is_whitespace)
        || value.contains("://")
        || value.starts_with('/')
        || value.contains(['?', '&'])
        || is_iso_timestamp(unwrap_bracketed_timestamp(value))
    {
        return false;
    }
    let has_upper = value.bytes().any(|b| b.is_ascii_uppercase());
    let has_lower = value.bytes().any(|b| b.is_ascii_lowercase());
    let has_digit = value.bytes().any(|b| b.is_ascii_digit());
    let has_symbol = value.bytes().any(|b| b.is_ascii_punctuation());
    let classes = usize::from(has_upper) + usize::from(has_lower) + usize::from(has_digit) + usize::from(has_symbol);
    let mut counts = [0u32; 256];
    for &b in value.as_bytes() {
        counts[usize::from(b)] += 1;
    }
    let mut entropy = 0.0f64;
    let total = value.len() as f64;
    for c in counts {
        if c > 0 {
            let p = f64::from(c) / total;
            entropy -= p * p.log2();
        }
    }
    let hexish = value.bytes().all(|b| b.is_ascii_hexdigit()) && value.len() >= 32;
    hexish || (classes >= 3 && entropy >= 3.8) || entropy >= 4.5
}

pub(crate) fn plain_query_value(key: &str, value: &str) -> bool {
    match key {
        "state" => matches!(value.to_ascii_lowercase().as_str(), "open" | "closed" | "pending"),
        "time" => {
            matches!(value.len(), 5 | 8)
                && value
                    .split(':')
                    .all(|v| v.len() == 2 && v.bytes().all(|b| b.is_ascii_digit()))
        }
        "q" | "search" if value.contains("%20") => value.split("%20").all(|word| {
            !word.is_empty()
                && word.bytes().all(|b| b.is_ascii_alphanumeric())
                && !key_sensitive(word)
                && !segment_looks_like_secret(word)
        }),
        _ => false,
    }
}

pub(crate) fn private_segment(segments: &[&str], i: usize) -> bool {
    let part = segments[i];
    let lower = part.to_ascii_lowercase();
    if segment_looks_like_secret(part)
        || (lower.starts_with("bot") && lower.len() > 8 && lower.bytes().any(|b| b.is_ascii_digit()))
    {
        return true;
    }
    if i == 1
        && segments[0] == "docs"
        && matches!(part, "keys" | "webhooks")
        && matches!(segments.get(2), Some(&"intro" | &"overview"))
    {
        return false;
    }
    if part == "sessions"
        && segments
            .get(i + 1)
            .is_some_and(|year| year.len() == 4 && year.bytes().all(|b| b.is_ascii_digit()))
        && segments.get(i + 2) == Some(&"list")
    {
        return false;
    }
    path_segment_sensitive(part) && (i + 1 < segments.len() || part.contains([':', '=']))
}

fn query_value_secret(value: &str) -> bool {
    if value.is_empty() {
        return false;
    }
    if value.contains(['%', '=', ';', '@', '?', '#', ':']) || value.chars().any(char::is_whitespace) {
        return true;
    }
    value_has_credential_shape(value)
}

/// Whether a URL, relative path or host-and-path string may hold credentials or a secret path token.
pub(crate) fn url_has_secret(raw: &str) -> bool {
    let value = raw
        .trim()
        .trim_matches(|c: char| matches!(c, '"' | '\'' | '<' | '>' | '(' | ')' | ','));
    if value.is_empty() {
        return false;
    }
    let (without_scheme, scheme_known) = if let Some((scheme, rest)) = value.split_once("://") {
        let lower = scheme.to_ascii_lowercase();
        let known = matches!(lower.as_str(), "http" | "https" | "ws" | "wss" | "ftp" | "file");
        (rest, known)
    } else if let Some(rest) = value.strip_prefix("//") {
        (rest, true)
    } else if value.starts_with('/') {
        (value.trim_start_matches('/'), true)
    } else {
        (value, true)
    };
    if without_scheme.contains('\\') || value.chars().any(char::is_whitespace) {
        return value.contains('@') || value.contains("://");
    }
    let (before_fragment, fragment) = match without_scheme.split_once('#') {
        Some((a, b)) => (a, Some(b)),
        None => (without_scheme, None),
    };
    let (authority_and_path, query) = match before_fragment.split_once('?') {
        Some((a, b)) => (a, Some(b)),
        None => (before_fragment, None),
    };
    let (authority, path) = if value.starts_with('/') && !value.starts_with("//") {
        ("", authority_and_path)
    } else if value.contains("://") || value.starts_with("//") {
        authority_and_path.split_once('/').unwrap_or((authority_and_path, ""))
    } else if let Some((first, rest)) = authority_and_path.split_once('/') {
        if first.contains('.') || first.eq_ignore_ascii_case("localhost") || first.contains(':') {
            (first, rest)
        } else {
            ("", authority_and_path)
        }
    } else {
        ("", authority_and_path)
    };
    if !scheme_known && !authority.is_empty() {
        // Opaque schemes are not treated as web links; they are suspicious if they carry credentials.
    }
    if authority.contains('@') {
        return true;
    }
    let host = if authority.starts_with('[') {
        authority.split(']').next().map(|h| format!("{h}]")).unwrap_or_default()
    } else {
        authority.split(':').next().unwrap_or("").to_owned()
    };
    if host_is_webhook(&host) {
        return true;
    }
    let check_segments = |p: &str| -> bool {
        let segments: Vec<&str> = p.split('/').filter(|s| !s.is_empty()).collect();
        (0..segments.len()).any(|i| private_segment(&segments, i))
    };
    if check_segments(path) || (path.contains('%') && check_segments(&percent_decode_lossy(path))) {
        return true;
    }
    if let Some(query) = query {
        for pair in query.split('&').filter(|p| !p.is_empty()) {
            if let Some((key, val)) = pair.split_once('=') {
                if name_looks_like_secret(key) {
                    return true;
                }
                if val == REDACTED_VALUE || plain_query_value(key, val) {
                    continue;
                }
                if key_sensitive(key) || !key.bytes().all(|c| c.is_ascii_alphanumeric() || b"._-".contains(&c)) {
                    return true;
                }
                if query_value_secret(val) {
                    return true;
                }
            } else if pair != REDACTED_VALUE
                && (key_sensitive(pair) || name_looks_like_secret(pair) || !plain_key(pair))
            {
                return true;
            }
        }
    }
    if let Some(fragment) = fragment {
        if !fragment.is_empty()
            && fragment != REDACTED_VALUE
            && (fragment.contains('=') || key_sensitive(fragment) || fragment.len() >= 12)
        {
            return true;
        }
    }
    false
}

pub(crate) fn plain_key(name: &str) -> bool {
    !name.is_empty() && name.bytes().all(|c| c.is_ascii_alphanumeric() || b"._-".contains(&c))
}

/// Whether a whole JSON object or array holds a secret, judged by its names and values one by one.
/// `None` when the text is not one.
fn json_has_secret(text: &str) -> Option<bool> {
    let wrapped = |open: char, close: char| text.starts_with(open) && text.ends_with(close);
    if !wrapped('{', '}') && !wrapped('[', ']') {
        return None;
    }
    // A name written twice would drop its first value, so the names and values are read as they come.
    let mut found = false;
    let mut reader = serde_json::Deserializer::from_str(text);
    JsonSecrets { found: &mut found }.deserialize(&mut reader).ok()?;
    reader.end().ok()?;
    Some(found)
}

struct JsonSecrets<'a> {
    found: &'a mut bool,
}

impl<'de> DeserializeSeed<'de> for JsonSecrets<'_> {
    type Value = ();
    fn deserialize<D: Deserializer<'de>>(self, reader: D) -> Result<(), D::Error> {
        reader.deserialize_any(self)
    }
}

impl<'de> Visitor<'de> for JsonSecrets<'_> {
    type Value = ();
    fn expecting(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        f.write_str("JSON")
    }
    fn visit_unit<E>(self) -> Result<(), E> {
        Ok(())
    }
    fn visit_bool<E>(self, _: bool) -> Result<(), E> {
        Ok(())
    }
    fn visit_i64<E>(self, _: i64) -> Result<(), E> {
        Ok(())
    }
    fn visit_u64<E>(self, _: u64) -> Result<(), E> {
        Ok(())
    }
    fn visit_f64<E>(self, _: f64) -> Result<(), E> {
        Ok(())
    }
    fn visit_str<E>(self, value: &str) -> Result<(), E> {
        *self.found |= value != REDACTED_VALUE && text_has_secret(value);
        Ok(())
    }
    fn visit_seq<A: SeqAccess<'de>>(self, mut items: A) -> Result<(), A::Error> {
        while items
            .next_element_seed(JsonSecrets {
                found: &mut *self.found,
            })?
            .is_some()
        {}
        Ok(())
    }
    fn visit_map<A: MapAccess<'de>>(self, mut entries: A) -> Result<(), A::Error> {
        while let Some(name) = entries.next_key::<String>()? {
            let hidden = name != REDACTED_VALUE && (key_sensitive(&name) || name_looks_like_secret(&name));
            if hidden {
                let value: serde_json::Value = entries.next_value()?;
                *self.found |= value != REDACTED_VALUE;
            } else {
                entries.next_value_seed(JsonSecrets {
                    found: &mut *self.found,
                })?;
            }
        }
        Ok(())
    }
}

/// Whether a complete value looks like a credential, token, webhook or reset link.
pub(crate) fn value_has_credential_shape(raw: &str) -> bool {
    let value = raw.trim();
    if value.is_empty() || is_iso_timestamp(unwrap_bracketed_timestamp(value)) || is_plain_timestamp_assignment(value) {
        return false;
    }
    if let Some(found) = json_has_secret(value) {
        return found;
    }
    if looks_like_auth_scheme(value) || looks_like_jwt(value) || has_known_prefix(value) {
        return true;
    }
    if (value.contains("://") || value.starts_with('/') || value.contains('/')) && url_has_secret(value) {
        return true;
    }
    if value.contains('@') && value.split_whitespace().next().is_some_and(|t| t.contains(':')) {
        return true;
    }
    if value.len() >= 32 && value.bytes().all(|b| b.is_ascii_hexdigit()) {
        return true;
    }
    value_looks_opaque(value)
}

/// Finds an embedded `key=value` / `key: value` assignment that names or contains a secret.
pub(crate) fn text_has_secret(text: &str) -> bool {
    let trimmed = text.trim();
    if trimmed.is_empty() {
        return false;
    }
    if is_iso_timestamp(unwrap_bracketed_timestamp(trimmed)) || is_plain_timestamp_assignment(trimmed) {
        return false;
    }
    if let Some(found) = json_has_secret(trimmed) {
        return found;
    }
    if value_has_credential_shape(trimmed) {
        return true;
    }
    for token in
        text.split(|c: char| c.is_whitespace() || matches!(c, '&' | ',' | ';' | '"' | '\'' | '<' | '>' | '(' | ')'))
    {
        let token = token.trim_end_matches(['.', ':']);
        if token.is_empty()
            || is_iso_timestamp(unwrap_bracketed_timestamp(token))
            || is_plain_timestamp_assignment(token)
        {
            continue;
        }
        if value_has_credential_shape(token) {
            return true;
        }
        if let Some((key, val)) = token.split_once(['=', ':']) {
            if name_looks_like_secret(key) {
                return true;
            }
            if key_sensitive(key) && !val.trim().is_empty() && val.trim() != REDACTED_VALUE {
                return true;
            }
        }
    }
    for caps in PROSE_SECRET_RE.captures_iter(text) {
        let sep = &caps[2];
        let val = &caps[3];
        let is_verb = !sep.contains(':') && !sep.contains('=');
        if !prose_value_is_benign(val, is_verb) {
            return true;
        }
    }
    false
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_paths_and_webhooks_are_recognised() {
        for key in [
            "Authorization",
            "X-Api.Key",
            "accessKeyId",
            "user_pwd",
            "client_assertion",
            "code_verifier",
            "SAMLResponse",
            "webhook_url",
            "RELAY_STATE",
            "dbPassword",
            "client-secret",
        ] {
            assert!(key_sensitive(key), "{key}");
        }
        for key in ["page", "sort", "Accept", "Location", "text", "APP_ENV"] {
            assert!(!key_sensitive(key), "{key}");
        }
        for url in [
            "https://example.test/reset/MARKER",
            "https://example.test/account/verify-email/MARKER",
            "https://hooks.slack.com/services/T000/B000/MARKER",
            "https://discord.com/api/webhooks/123/MARKER",
            "https://example.test/webhook/MARKER",
            "https://example.test/a?next=/reset/MARKER",
            "postgres://user:MARKER@db.example/app",
        ] {
            assert!(url_has_secret(url), "{url}");
        }
        for url in [
            "https://example.test/docs/start?page=2",
            "https://[::1]:443/items?page=7",
            "https://api.example.invalid/v1/health",
            "/api/v1/items?page=2&sort=asc",
            "https://example.test/authors/123",
        ] {
            assert!(!url_has_secret(url), "{url}");
        }
        assert!(url_has_secret("https://example.test/reset:MARKER"));
        // Joined here, so that scanners of the source don't take them for real secrets.
        let user = ["S3cr3tUsersPath06", "4kE7rT2sQ9kU1mO5"].join("_");
        let header = ["X-Custom-S3cr3tHeaderName02", "8gJ3nP6wU5oT7mQ9"].join("_");
        let jwt = ["eyJhbGciOiJIUzI1NiJ9", "eyJzdWIiOiIxIn0", "c2lnbmF0dXJl"].join(".");
        assert!(url_has_secret(&format!("https://example.test/users/{user}/profile")));
        assert!(url_has_secret(&format!("/users/{user}/profile")));
        assert!(name_looks_like_secret(&header));
        assert!(!name_looks_like_secret("Authorization"));
        assert!(!url_has_secret("https://example.test/images/photo-600x600.jpg"));
        assert!(value_has_credential_shape("Bearer abc123"));
        assert!(value_has_credential_shape("sk_live_example_998877"));
        assert!(value_has_credential_shape(&jwt));
        assert!(!value_has_credential_shape("application/json"));
        assert!(!value_has_credential_shape("production"));
        assert!(text_has_secret("token=MARKER"));
        assert!(!text_has_secret("text/plain"));
    }

    #[test]
    fn iso_timestamps_are_not_flagged_as_secrets() {
        for prefix in ["2026-01-15T10", "2026-01-15t10", "2026-01-15T10:20:01Z"] {
            assert!(!segment_looks_like_secret(prefix), "{prefix}");
            assert!(!name_looks_like_secret(prefix), "{prefix}");
        }
        for sample in [
            "2026-01-15T10:20:01Z",
            "2026-01-15T10:20:01.123+05:30",
            "2026-01-15T10:20:01.456789-04:00",
            "2026-09-18T14:37:56.8294135Z",
            "1987-06-25T14:39:08.523467+09:30",
            "[2026-09-18T14:37:56.8294135Z]",
            "2026-01-15 10:20:01Z",
            "timestamp=2026-01-15T10:20:01Z",
            "2026-01-15T10:20:01Z INFO Server started on port 8080",
            r#"{"timestamp":"2026-01-15T10:20:01Z","level":"INFO","message":"ok"}"#,
            "2026-01-15T10:20:01.123+05:30 WARN retry=2",
            "2026-01-15T10:20:01.456789-04:00 ERROR failed",
            "2026-01-15 10:20:01Z INFO started",
        ] {
            assert!(!value_has_credential_shape(sample), "{sample}");
            assert!(!text_has_secret(sample), "{sample}");
        }
        // Secrets adjacent to or prefixed with timestamp-like text must still be caught.
        let prefixed = ["2026-01-15T10", "sk_live_example_9988"].join("_");
        let suffixed = ["2026-01-15T10:20:01Z", "S3cr3tValue09_2mX5"].join("-");
        let opaque = ["2026-01-15T10", "aB3dE6fG9hI2jK5lM8nO1pQ4"].join(":");
        assert!(segment_looks_like_secret(&prefixed));
        assert!(name_looks_like_secret(&prefixed));
        assert!(text_has_secret(&prefixed));
        assert!(text_has_secret(&suffixed));
        assert!(text_has_secret(&opaque));
        assert!(text_has_secret("2026-01-15T10:20:01Z ERROR password=blue_door"));
        assert!(text_has_secret("password=2026-01-15T10:20:01Z"));
        assert!(text_has_secret(
            r#"{"timestamp":"2026-01-15T10:20:01Z","password":"blue door"}"#
        ));
    }
    #[test]
    fn texts_shared_with_the_page_are_judged_the_same_way() {
        let cases: serde_json::Value =
            serde_json::from_str(include_str!("../../../../tests/fixtures/devtools-masking.json")).unwrap();
        for (list, secret) in [("secretTexts", true), ("plainTexts", false)] {
            for text in cases[list].as_array().unwrap() {
                let text = text.as_str().unwrap();
                assert_eq!(text_has_secret(text), secret, "{text}");
            }
        }
        assert!(text_has_secret(r#"{"password":"blue","password":"[REDACTED]"}"#));
    }
}
