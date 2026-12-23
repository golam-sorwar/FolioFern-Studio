//! Offline HAR 1.2 inspector and unverified local JWT decoder.
//!
//! No requests are replayed, no remote keys are fetched, and no tokens are stored.
//! Sensitive headers, query secrets, URL credentials, and request/response bodies are
//! redacted by default, and sanitized HAR exports enforce redaction unconditionally.

use base64::{engine::general_purpose, Engine as _};
use ff_core::{FfError, Result};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::BTreeMap;

/// Upper bound on accepted HAR file size (100 MiB).
const MAX_HAR_BYTES: usize = 100 * 1024 * 1024;
/// Upper bound on HAR entries processed from a single archive.
const MAX_HAR_ENTRIES: usize = 50_000;
/// Maximum characters kept in a body preview when `include_bodies` is enabled.
const MAX_BODY_PREVIEW_CHARS: usize = 4_096;
/// Maximum bytes accepted for a single JWT string.
const MAX_JWT_BYTES: usize = 64 * 1024;
/// Placeholder written for redacted values.
const REDACTED_VALUE: &str = "[REDACTED]";
/// Mandatory base warning attached to every decoded JWT.
const UNVERIFIED_JWT_WARNING: &str = "Unverified: signature was not checked. Do not trust these claims.";

/// Filtering and redaction options for [`inspect_har`].
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct HarFilter {
    pub method: Option<String>,
    pub status_min: Option<u16>,
    pub status_max: Option<u16>,
    pub search: Option<String>,
    pub include_bodies: bool,
    pub reveal_secrets: bool,
}

/// One HTTP header from a HAR request or response.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct HarHeader {
    pub name: String,
    pub value: String,
    pub redacted: bool,
}

/// One query string parameter from a HAR request.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct HarQueryParam {
    pub name: String,
    pub value: String,
    pub redacted: bool,
}

/// Individual phase timings (in milliseconds) for a HAR entry.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct HarTimings {
    pub blocked: Option<f64>,
    pub dns: Option<f64>,
    pub connect: Option<f64>,
    pub ssl: Option<f64>,
    pub send: Option<f64>,
    pub wait: Option<f64>,
    pub receive: Option<f64>,
    pub total: f64,
}

/// Aggregate timing statistics across matched HAR entries.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
pub struct TimingStats {
    pub count: usize,
    pub total_ms: f64,
    pub min_ms: f64,
    pub median_ms: f64,
    pub max_ms: f64,
    pub p95_ms: f64,
}

/// Timing summary across total duration and all seven HAR 1.2 timing phases.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
pub struct HarTimingsSummary {
    pub total: TimingStats,
    pub blocked: TimingStats,
    pub dns: TimingStats,
    pub connect: TimingStats,
    pub ssl: TimingStats,
    pub send: TimingStats,
    pub wait: TimingStats,
    pub receive: TimingStats,
}

/// Summarized and (by default) redacted view of a single HAR entry.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct HarEntrySummary {
    pub index: usize,
    pub started_date_time: Option<String>,
    pub method: String,
    pub url: String,
    pub status: u16,
    pub status_text: String,
    pub mime_type: Option<String>,
    pub request_headers: Vec<HarHeader>,
    pub response_headers: Vec<HarHeader>,
    pub query_params: Vec<HarQueryParam>,
    pub request_body: Option<String>,
    pub response_body: Option<String>,
    pub request_body_size: i64,
    pub response_body_size: i64,
    pub timings: HarTimings,
}

/// Complete inspection report returned by [`inspect_har`].
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct HarReport {
    pub version: Option<String>,
    pub total_entries: usize,
    pub matched_entries: usize,
    pub status_breakdown: BTreeMap<String, usize>,
    pub status_codes: BTreeMap<u16, usize>,
    pub timings_summary: HarTimingsSummary,
    pub entries: Vec<HarEntrySummary>,
    pub secrets_redacted: usize,
    pub bodies_omitted: usize,
    pub reveal_secrets: bool,
    pub include_bodies: bool,
}

/// Parses and inspects a HAR 1.2 archive locally without network activity.
/// Sensitive headers, URL query secrets, URL credentials, and bodies are redacted by default.
pub fn inspect_har(bytes: &[u8], filter: &HarFilter) -> Result<HarReport> {
    if bytes.len() > MAX_HAR_BYTES {
        let needed_mib = (bytes.len() as u64).div_ceil(1024 * 1024);
        return Err(FfError::MemoryBudget {
            needed_mib,
            budget_mib: 100,
        });
    }

    let root: Value = serde_json::from_slice(bytes).map_err(|_| FfError::damaged("invalid HAR JSON"))?;
    let log = root
        .get("log")
        .and_then(Value::as_object)
        .ok_or_else(|| FfError::damaged("missing HAR log object"))?;
    let raw_entries = log
        .get("entries")
        .and_then(Value::as_array)
        .ok_or_else(|| FfError::damaged("missing HAR entries array"))?;

    if raw_entries.len() > MAX_HAR_ENTRIES {
        return Err(FfError::invalid(format!(
            "HAR contains {} entries; maximum supported is {MAX_HAR_ENTRIES}",
            raw_entries.len()
        )));
    }

    let version = log.get("version").and_then(Value::as_str).map(ToOwned::to_owned);
    let method_filter = filter
        .method
        .as_deref()
        .map(str::trim)
        .filter(|m| !m.is_empty())
        .map(str::to_ascii_uppercase);
    let search_filter = filter
        .search
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_lowercase);

    let mut entries = Vec::new();
    let mut status_breakdown: BTreeMap<String, usize> = BTreeMap::new();
    let mut status_codes: BTreeMap<u16, usize> = BTreeMap::new();
    let mut secrets_redacted: usize = 0;
    let mut bodies_omitted: usize = 0;

    let mut total_vals = Vec::new();
    let mut blocked_vals = Vec::new();
    let mut dns_vals = Vec::new();
    let mut connect_vals = Vec::new();
    let mut ssl_vals = Vec::new();
    let mut send_vals = Vec::new();
    let mut wait_vals = Vec::new();
    let mut receive_vals = Vec::new();

    for (index, raw) in raw_entries.iter().enumerate() {
        let Some(obj) = raw.as_object() else {
            continue;
        };
        let req = obj.get("request").and_then(Value::as_object);
        let resp = obj.get("response").and_then(Value::as_object);

        let method = req
            .and_then(|r| r.get("method"))
            .and_then(Value::as_str)
            .unwrap_or("UNKNOWN")
            .to_ascii_uppercase();

        let status_u64 = resp.and_then(|r| r.get("status")).and_then(Value::as_u64).unwrap_or(0);
        let status = u16::try_from(status_u64).unwrap_or(0);

        if method_filter.as_deref().is_some_and(|want| want != method) {
            continue;
        }
        if filter.status_min.is_some_and(|min| status < min) {
            continue;
        }
        if filter.status_max.is_some_and(|max| status > max) {
            continue;
        }

        let raw_url = req.and_then(|r| r.get("url")).and_then(Value::as_str).unwrap_or("");
        let (url, url_redactions) = if filter.reveal_secrets {
            (raw_url.to_owned(), 0)
        } else {
            sanitize_url(raw_url)
        };

        let (request_headers, req_hdr_redactions) = parse_headers(
            req.and_then(|r| r.get("headers")).and_then(Value::as_array),
            filter.reveal_secrets,
        );
        let (response_headers, resp_hdr_redactions) = parse_headers(
            resp.and_then(|r| r.get("headers")).and_then(Value::as_array),
            filter.reveal_secrets,
        );
        let (query_params, qp_redactions) = parse_query_params(
            req.and_then(|r| r.get("queryString")).and_then(Value::as_array),
            raw_url,
            filter.reveal_secrets,
        );

        let status_text = resp
            .and_then(|r| r.get("statusText"))
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_owned();
        let mime_type = resp
            .and_then(|r| r.get("content"))
            .and_then(Value::as_object)
            .and_then(|c| c.get("mimeType"))
            .and_then(Value::as_str)
            .map(ToOwned::to_owned);

        // Apply search against sanitized fields only so search cannot probe redacted secrets.
        if let Some(ref needle) = search_filter {
            let matched = url.to_lowercase().contains(needle)
                || method.to_lowercase().contains(needle)
                || status_text.to_lowercase().contains(needle)
                || mime_type.as_deref().is_some_and(|m| m.to_lowercase().contains(needle))
                || request_headers
                    .iter()
                    .any(|h| h.name.to_lowercase().contains(needle) || h.value.to_lowercase().contains(needle))
                || response_headers
                    .iter()
                    .any(|h| h.name.to_lowercase().contains(needle) || h.value.to_lowercase().contains(needle));
            if !matched {
                continue;
            }
        }

        secrets_redacted = secrets_redacted
            .saturating_add(url_redactions)
            .saturating_add(req_hdr_redactions)
            .saturating_add(resp_hdr_redactions)
            .saturating_add(qp_redactions);

        let raw_req_body = extract_request_body(req);
        let raw_resp_body = resp
            .and_then(|r| r.get("content"))
            .and_then(Value::as_object)
            .and_then(|c| c.get("text"))
            .and_then(Value::as_str)
            .filter(|s| !s.is_empty())
            .map(ToOwned::to_owned);

        let (request_body, omitted_req) = select_body(raw_req_body, filter.include_bodies, filter.reveal_secrets);
        let (response_body, omitted_resp) = select_body(raw_resp_body, filter.include_bodies, filter.reveal_secrets);
        bodies_omitted = bodies_omitted
            .saturating_add(usize::from(omitted_req))
            .saturating_add(usize::from(omitted_resp));

        let request_body_size = req
            .and_then(|r| r.get("bodySize"))
            .and_then(Value::as_i64)
            .unwrap_or(-1);
        let response_body_size = resp
            .and_then(|r| r.get("bodySize"))
            .and_then(Value::as_i64)
            .unwrap_or(-1);

        let timings = parse_timings(obj);
        total_vals.push(timings.total);
        if let Some(v) = timings.blocked {
            blocked_vals.push(v);
        }
        if let Some(v) = timings.dns {
            dns_vals.push(v);
        }
        if let Some(v) = timings.connect {
            connect_vals.push(v);
        }
        if let Some(v) = timings.ssl {
            ssl_vals.push(v);
        }
        if let Some(v) = timings.send {
            send_vals.push(v);
        }
        if let Some(v) = timings.wait {
            wait_vals.push(v);
        }
        if let Some(v) = timings.receive {
            receive_vals.push(v);
        }

        *status_breakdown.entry(status_bucket(status).to_owned()).or_insert(0) += 1;
        *status_codes.entry(status).or_insert(0) += 1;

        let started_date_time = obj
            .get("startedDateTime")
            .and_then(Value::as_str)
            .map(ToOwned::to_owned);

        entries.push(HarEntrySummary {
            index,
            started_date_time,
            method,
            url,
            status,
            status_text,
            mime_type,
            request_headers,
            response_headers,
            query_params,
            request_body,
            response_body,
            request_body_size,
            response_body_size,
            timings,
        });
    }

    let matched_entries = entries.len();
    let timings_summary = HarTimingsSummary {
        total: compute_timing_stats(&mut total_vals),
        blocked: compute_timing_stats(&mut blocked_vals),
        dns: compute_timing_stats(&mut dns_vals),
        connect: compute_timing_stats(&mut connect_vals),
        ssl: compute_timing_stats(&mut ssl_vals),
        send: compute_timing_stats(&mut send_vals),
        wait: compute_timing_stats(&mut wait_vals),
        receive: compute_timing_stats(&mut receive_vals),
    };

    Ok(HarReport {
        version,
        total_entries: raw_entries.len(),
        matched_entries,
        status_breakdown,
        status_codes,
        timings_summary,
        entries,
        secrets_redacted,
        bodies_omitted,
        reveal_secrets: filter.reveal_secrets,
        include_bodies: filter.include_bodies,
    })
}

/// Exports a HAR report as sanitized JSON, unconditionally redacting sensitive headers,
/// query secrets, URL credentials, and all request/response bodies.
pub fn export_sanitized_har_json(report: &HarReport) -> Result<String> {
    let mut safe = report.clone();
    safe.reveal_secrets = false;
    safe.include_bodies = false;

    for entry in &mut safe.entries {
        let (clean_url, url_hits) = sanitize_url(&entry.url);
        entry.url = clean_url;
        safe.secrets_redacted = safe.secrets_redacted.saturating_add(url_hits);

        for hdr in &mut entry.request_headers {
            if is_sensitive_header(&hdr.name) && !hdr.redacted {
                hdr.value = REDACTED_VALUE.to_owned();
                hdr.redacted = true;
                safe.secrets_redacted = safe.secrets_redacted.saturating_add(1);
            }
        }
        for hdr in &mut entry.response_headers {
            if is_sensitive_header(&hdr.name) && !hdr.redacted {
                hdr.value = REDACTED_VALUE.to_owned();
                hdr.redacted = true;
                safe.secrets_redacted = safe.secrets_redacted.saturating_add(1);
            }
        }
        for qp in &mut entry.query_params {
            if is_sensitive_query_param(&qp.name) && !qp.redacted {
                qp.value = REDACTED_VALUE.to_owned();
                qp.redacted = true;
                safe.secrets_redacted = safe.secrets_redacted.saturating_add(1);
            }
        }
        if entry.request_body.take().is_some() {
            safe.bodies_omitted = safe.bodies_omitted.saturating_add(1);
        }
        if entry.response_body.take().is_some() {
            safe.bodies_omitted = safe.bodies_omitted.saturating_add(1);
        }
    }

    serde_json::to_string_pretty(&safe).map_err(|_| FfError::invalid("could not serialize HAR report"))
}

fn parse_headers(raw: Option<&Vec<Value>>, reveal_secrets: bool) -> (Vec<HarHeader>, usize) {
    let mut out = Vec::new();
    let mut redactions = 0usize;
    let Some(items) = raw else {
        return (out, 0);
    };
    for item in items {
        let Some(obj) = item.as_object() else {
            continue;
        };
        let Some(name) = obj.get("name").and_then(Value::as_str) else {
            continue;
        };
        let raw_val = obj.get("value").and_then(Value::as_str).unwrap_or("");
        let sensitive = is_sensitive_header(name);
        if sensitive && !reveal_secrets {
            redactions += 1;
            out.push(HarHeader {
                name: name.to_owned(),
                value: REDACTED_VALUE.to_owned(),
                redacted: true,
            });
        } else {
            out.push(HarHeader {
                name: name.to_owned(),
                value: raw_val.to_owned(),
                redacted: false,
            });
        }
    }
    (out, redactions)
}

fn parse_query_params(raw: Option<&Vec<Value>>, url: &str, reveal_secrets: bool) -> (Vec<HarQueryParam>, usize) {
    let mut out = Vec::new();
    let mut redactions = 0usize;

    if let Some(items) = raw {
        for item in items {
            let Some(obj) = item.as_object() else {
                continue;
            };
            let Some(name) = obj.get("name").and_then(Value::as_str) else {
                continue;
            };
            let raw_val = obj.get("value").and_then(Value::as_str).unwrap_or("");
            if is_sensitive_query_param(name) && !reveal_secrets {
                redactions += 1;
                out.push(HarQueryParam {
                    name: name.to_owned(),
                    value: REDACTED_VALUE.to_owned(),
                    redacted: true,
                });
            } else {
                out.push(HarQueryParam {
                    name: name.to_owned(),
                    value: raw_val.to_owned(),
                    redacted: false,
                });
            }
        }
        return (out, redactions);
    }

    // Fallback: extract query parameters directly from the URL if `queryString` was absent.
    let without_frag = url.split('#').next().unwrap_or(url);
    if let Some((_, query)) = without_frag.split_once('?') {
        for pair in query.split('&') {
            if pair.is_empty() {
                continue;
            }
            let (name, val) = pair.split_once('=').unwrap_or((pair, ""));
            if is_sensitive_query_param(name) && !reveal_secrets {
                redactions += 1;
                out.push(HarQueryParam {
                    name: name.to_owned(),
                    value: REDACTED_VALUE.to_owned(),
                    redacted: true,
                });
            } else {
                out.push(HarQueryParam {
                    name: name.to_owned(),
                    value: val.to_owned(),
                    redacted: false,
                });
            }
        }
    }

    (out, redactions)
}

fn sanitize_url(url: &str) -> (String, usize) {
    let mut redactions = 0usize;

    // Split optional fragment first so query parsing stays clean.
    let (before_frag, frag) = match url.split_once('#') {
        Some((a, b)) => (a, Some(b)),
        None => (url, None),
    };
    let (base_part, query_part) = match before_frag.split_once('?') {
        Some((a, b)) => (a, Some(b)),
        None => (before_frag, None),
    };

    // Redact embedded userinfo credentials in scheme://user:pass@host/path.
    let clean_base = if let Some((scheme, after_scheme)) = base_part.split_once("://") {
        let slash_pos = after_scheme.find('/').unwrap_or(after_scheme.len());
        let authority = &after_scheme[..slash_pos];
        let path = &after_scheme[slash_pos..];
        if let Some((userinfo, host)) = authority.split_once('@') {
            if userinfo != REDACTED_VALUE {
                redactions += 1;
            }
            format!("{scheme}://{REDACTED_VALUE}@{host}{path}")
        } else {
            base_part.to_owned()
        }
    } else {
        base_part.to_owned()
    };

    let mut out = clean_base;
    if let Some(query) = query_part {
        out.push('?');
        for (i, pair) in query.split('&').enumerate() {
            if i > 0 {
                out.push('&');
            }
            if let Some((k, v)) = pair.split_once('=') {
                if is_sensitive_query_param(k) {
                    if v != REDACTED_VALUE {
                        redactions += 1;
                    }
                    out.push_str(k);
                    out.push('=');
                    out.push_str(REDACTED_VALUE);
                } else {
                    out.push_str(pair);
                }
            } else {
                out.push_str(pair);
            }
        }
    }

    if let Some(f) = frag {
        out.push('#');
        // Fragment can carry OAuth tokens like `#access_token=...`.
        let mut rebuilt = String::new();
        let mut any_redacted = false;
        for (i, pair) in f.split('&').enumerate() {
            if i > 0 {
                rebuilt.push('&');
            }
            if let Some((k, v)) = pair.split_once('=') {
                if is_sensitive_query_param(k) {
                    if v != REDACTED_VALUE {
                        redactions += 1;
                    }
                    any_redacted = true;
                    rebuilt.push_str(k);
                    rebuilt.push('=');
                    rebuilt.push_str(REDACTED_VALUE);
                } else {
                    rebuilt.push_str(pair);
                }
            } else {
                rebuilt.push_str(pair);
            }
        }
        if any_redacted {
            out.push_str(&rebuilt);
        } else {
            out.push_str(f);
        }
    }

    (out, redactions)
}

fn is_sensitive_header(name: &str) -> bool {
    let lower = name.trim().to_ascii_lowercase();
    if matches!(
        lower.as_str(),
        "authorization"
            | "proxy-authorization"
            | "cookie"
            | "set-cookie"
            | "x-api-key"
            | "api-key"
            | "apikey"
            | "x-auth-token"
            | "x-access-token"
            | "x-csrf-token"
            | "x-xsrf-token"
            | "x-secret-key"
            | "x-session-token"
            | "x-amz-security-token"
            | "private-token"
            | "www-authenticate"
            | "proxy-authenticate"
    ) {
        return true;
    }
    const FRAGMENTS: [&str; 9] = [
        "authorization",
        "cookie",
        "api-key",
        "apikey",
        "token",
        "secret",
        "password",
        "credential",
        "private-key",
    ];
    FRAGMENTS.iter().any(|f| lower.contains(f))
}

fn is_sensitive_query_param(name: &str) -> bool {
    let lower = name.trim().to_ascii_lowercase();
    if matches!(
        lower.as_str(),
        "token"
            | "key"
            | "secret"
            | "password"
            | "passwd"
            | "pwd"
            | "api_key"
            | "apikey"
            | "api-key"
            | "access_token"
            | "refresh_token"
            | "id_token"
            | "sig"
            | "signature"
            | "auth"
            | "authorization"
            | "session"
            | "session_id"
            | "sid"
            | "jwt"
            | "bearer"
            | "client_secret"
            | "private_key"
            | "credential"
            | "x-amz-signature"
            | "x-amz-credential"
            | "x-amz-security-token"
    ) {
        return true;
    }
    const FRAGMENTS: [&str; 7] = [
        "secret",
        "token",
        "password",
        "passwd",
        "api_key",
        "apikey",
        "credential",
    ];
    FRAGMENTS.iter().any(|f| lower.contains(f))
}

fn extract_request_body(req: Option<&serde_json::Map<String, Value>>) -> Option<String> {
    let post = req?.get("postData")?.as_object()?;
    if let Some(text) = post.get("text").and_then(Value::as_str).filter(|s| !s.is_empty()) {
        return Some(text.to_owned());
    }
    if let Some(params) = post.get("params").and_then(Value::as_array).filter(|p| !p.is_empty()) {
        let mut pairs = Vec::with_capacity(params.len());
        for p in params {
            if let Some(obj) = p.as_object() {
                let k = obj.get("name").and_then(Value::as_str).unwrap_or("");
                let v = obj.get("value").and_then(Value::as_str).unwrap_or("");
                pairs.push(format!("{k}={v}"));
            }
        }
        if !pairs.is_empty() {
            return Some(pairs.join("&"));
        }
    }
    None
}

fn select_body(raw: Option<String>, include_bodies: bool, reveal_secrets: bool) -> (Option<String>, bool) {
    let Some(body) = raw else {
        return (None, false);
    };
    if !include_bodies {
        return (None, true);
    }
    let display = if reveal_secrets {
        truncate_chars(&body, MAX_BODY_PREVIEW_CHARS)
    } else {
        // When bodies are shown without revealing secrets, redact JSON secret fields defensively.
        let cleaned = redact_body_secrets(&body);
        truncate_chars(&cleaned, MAX_BODY_PREVIEW_CHARS)
    };
    (Some(display), false)
}

fn redact_body_secrets(body: &str) -> String {
    if let Ok(mut val) = serde_json::from_str::<Value>(body) {
        redact_json_secrets(&mut val);
        return serde_json::to_string(&val).unwrap_or_else(|_| REDACTED_VALUE.to_owned());
    }
    // Redact `key=value` pairs in URL-encoded form bodies.
    if body.contains('=') && !body.contains('<') && !body.contains('\n') {
        let mut out = String::with_capacity(body.len());
        for (i, pair) in body.split('&').enumerate() {
            if i > 0 {
                out.push('&');
            }
            if let Some((k, _)) = pair.split_once('=') {
                if is_sensitive_query_param(k) {
                    out.push_str(k);
                    out.push('=');
                    out.push_str(REDACTED_VALUE);
                } else {
                    out.push_str(pair);
                }
            } else {
                out.push_str(pair);
            }
        }
        return out;
    }
    body.to_owned()
}

fn redact_json_secrets(val: &mut Value) {
    match val {
        Value::Object(map) => {
            for (k, v) in map.iter_mut() {
                if is_sensitive_query_param(k) || is_sensitive_header(k) {
                    *v = Value::String(REDACTED_VALUE.to_owned());
                } else {
                    redact_json_secrets(v);
                }
            }
        }
        Value::Array(items) => {
            for item in items {
                redact_json_secrets(item);
            }
        }
        _ => {}
    }
}

fn truncate_chars(s: &str, max_chars: usize) -> String {
    let mut iter = s.chars();
    let head: String = iter.by_ref().take(max_chars).collect();
    if iter.next().is_some() {
        format!("{head}…")
    } else {
        head
    }
}

fn parse_timings(entry: &serde_json::Map<String, Value>) -> HarTimings {
    let t = entry.get("timings").and_then(Value::as_object);
    let phase = |name: &str| -> Option<f64> {
        t.and_then(|m| m.get(name))
            .and_then(Value::as_f64)
            .filter(|v| v.is_finite() && *v >= 0.0)
    };
    let blocked = phase("blocked");
    let dns = phase("dns");
    let connect = phase("connect");
    let ssl = phase("ssl");
    let send = phase("send");
    let wait = phase("wait");
    let receive = phase("receive");

    let total = entry
        .get("time")
        .and_then(Value::as_f64)
        .filter(|v| v.is_finite() && *v >= 0.0)
        .unwrap_or_else(|| {
            [blocked, dns, connect, ssl, send, wait, receive]
                .into_iter()
                .flatten()
                .sum()
        });

    HarTimings {
        blocked,
        dns,
        connect,
        ssl,
        send,
        wait,
        receive,
        total,
    }
}

fn compute_timing_stats(values: &mut [f64]) -> TimingStats {
    if values.is_empty() {
        return TimingStats::default();
    }
    values.sort_by(f64::total_cmp);
    let n = values.len();
    let total_ms: f64 = values.iter().copied().sum();
    let min_ms = values[0];
    let max_ms = values[n - 1];
    let median_ms = if n.is_multiple_of(2) {
        (values[n / 2 - 1] + values[n / 2]) / 2.0
    } else {
        values[n / 2]
    };
    let p95_idx = ((0.95 * n as f64).ceil() as usize).saturating_sub(1).min(n - 1);
    let p95_ms = values[p95_idx];

    TimingStats {
        count: n,
        total_ms,
        min_ms,
        median_ms,
        max_ms,
        p95_ms,
    }
}

fn status_bucket(status: u16) -> &'static str {
    match status {
        100..=199 => "1xx",
        200..=299 => "2xx",
        300..=399 => "3xx",
        400..=499 => "4xx",
        500..=599 => "5xx",
        _ => "other",
    }
}

// ---------------------------------------------------------------------------
// Unverified local JWT decoder
// ---------------------------------------------------------------------------

/// Decoded JSON Web Token header and claims. Signature verification is never performed.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct DecodedJwt {
    /// Always `false`; this tool never verifies JWT signatures.
    pub verified: bool,
    pub warning: String,
    pub header: Value,
    pub claims: Value,
    pub signature_present: bool,
    pub algorithm: Option<String>,
    pub expires_at: Option<i64>,
    pub issued_at: Option<i64>,
    pub not_before: Option<i64>,
}

/// Decodes a JWT locally from Base64URL without verifying its signature.
/// Always marks `verified: false` and includes an explicit unverified warning.
pub fn decode_jwt_unverified(token: &str) -> Result<DecodedJwt> {
    let mut trimmed = token.trim();
    if trimmed
        .as_bytes()
        .get(..7)
        .is_some_and(|head| head.eq_ignore_ascii_case(b"bearer "))
    {
        trimmed = trimmed[7..].trim();
    }
    if trimmed.is_empty() {
        return Err(FfError::invalid("JWT input is empty"));
    }
    if trimmed.len() > MAX_JWT_BYTES {
        return Err(FfError::invalid("JWT input exceeds maximum supported length"));
    }

    let mut segments = trimmed.split('.');
    let (Some(header_seg), Some(payload_seg), Some(sig_seg), None) =
        (segments.next(), segments.next(), segments.next(), segments.next())
    else {
        return Err(FfError::invalid(
            "JWT must contain exactly three dot-separated segments",
        ));
    };

    if header_seg.is_empty() || payload_seg.is_empty() {
        return Err(FfError::invalid("JWT header and payload segments must not be empty"));
    }

    let header_bytes = general_purpose::URL_SAFE_NO_PAD_INDIFFERENT
        .decode(header_seg)
        .map_err(|_| FfError::invalid("JWT header is not valid Base64URL"))?;
    let payload_bytes = general_purpose::URL_SAFE_NO_PAD_INDIFFERENT
        .decode(payload_seg)
        .map_err(|_| FfError::invalid("JWT payload is not valid Base64URL"))?;

    let header: Value =
        serde_json::from_slice(&header_bytes).map_err(|_| FfError::invalid("JWT header is not valid JSON"))?;
    if !header.is_object() {
        return Err(FfError::invalid("JWT header must be a JSON object"));
    }

    let claims: Value =
        serde_json::from_slice(&payload_bytes).map_err(|_| FfError::invalid("JWT payload is not valid JSON"))?;
    if !claims.is_object() {
        return Err(FfError::invalid("JWT payload must be a JSON object"));
    }

    let signature_present = !sig_seg.is_empty();
    if signature_present
        && !sig_seg
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_' || b == b'=')
    {
        return Err(FfError::invalid("JWT signature segment contains invalid characters"));
    }

    let algorithm = header.get("alg").and_then(Value::as_str).map(ToOwned::to_owned);
    let expires_at = extract_claim_i64(&claims, "exp");
    let issued_at = extract_claim_i64(&claims, "iat");
    let not_before = extract_claim_i64(&claims, "nbf");

    let warning = if algorithm.as_deref().is_some_and(|a| a.eq_ignore_ascii_case("none")) {
        format!("{UNVERIFIED_JWT_WARNING} Algorithm is 'none' (unsigned token).")
    } else if !signature_present {
        format!("{UNVERIFIED_JWT_WARNING} No signature segment is present.")
    } else {
        UNVERIFIED_JWT_WARNING.to_owned()
    };

    Ok(DecodedJwt {
        verified: false,
        warning,
        header,
        claims,
        signature_present,
        algorithm,
        expires_at,
        issued_at,
        not_before,
    })
}

fn extract_claim_i64(claims: &Value, key: &str) -> Option<i64> {
    let val = claims.get(key)?;
    if let Some(i) = val.as_i64() {
        return Some(i);
    }
    val.as_f64().filter(|f| f.is_finite()).map(|f| f as i64)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn synthetic_har() -> String {
        serde_json::json!({
            "log": {
                "version": "1.2",
                "entries": [
                    {
                        "startedDateTime": "2026-12-23T12:00:00.000Z",
                        "time": 120.5,
                        "request": {
                            "method": "POST",
                            "url": "https://api.example.invalid/v1/items?page=2&api_key=SECRET_QUERY_999&sort=asc",
                            "headers": [
                                { "name": "Authorization", "value": "Bearer SECRET_BEARER_XYZ" },
                                { "name": "Cookie", "value": "sid=SECRET_COOKIE_123" },
                                { "name": "X-API-Key", "value": "SECRET_HEADER_KEY_555" },
                                { "name": "Accept", "value": "application/json" }
                            ],
                            "queryString": [
                                { "name": "page", "value": "2" },
                                { "name": "api_key", "value": "SECRET_QUERY_999" },
                                { "name": "sort", "value": "asc" }
                            ],
                            "bodySize": 42,
                            "postData": {
                                "mimeType": "application/json",
                                "text": "{\"secret_payload\":\"SECRET_REQ_BODY_777\"}"
                            }
                        },
                        "response": {
                            "status": 200,
                            "statusText": "OK",
                            "headers": [
                                { "name": "Set-Cookie", "value": "session=SECRET_SET_COOKIE_444; HttpOnly" },
                                { "name": "Content-Type", "value": "application/json" }
                            ],
                            "bodySize": 50,
                            "content": {
                                "mimeType": "application/json",
                                "text": "{\"token\":\"SECRET_RESP_BODY_888\"}"
                            }
                        },
                        "timings": {
                            "blocked": 5.0,
                            "dns": 10.0,
                            "connect": 15.0,
                            "ssl": 12.0,
                            "send": 2.5,
                            "wait": 60.0,
                            "receive": 16.0
                        }
                    },
                    {
                        "startedDateTime": "2026-12-23T12:00:01.000Z",
                        "time": 40.0,
                        "request": {
                            "method": "GET",
                            "url": "https://api.example.invalid/v1/health",
                            "headers": [],
                            "queryString": [],
                            "bodySize": 0
                        },
                        "response": {
                            "status": 503,
                            "statusText": "Service Unavailable",
                            "headers": [],
                            "bodySize": 0,
                            "content": { "mimeType": "text/plain", "text": "" }
                        },
                        "timings": {
                            "blocked": -1,
                            "dns": 4.0,
                            "connect": 6.0,
                            "ssl": -1,
                            "send": 1.0,
                            "wait": 25.0,
                            "receive": 4.0
                        }
                    }
                ]
            }
        })
        .to_string()
    }

    #[test]
    fn har_inspector_redacts_all_secrets_and_bodies_by_default() {
        let har = synthetic_har();
        let report = inspect_har(har.as_bytes(), &HarFilter::default()).unwrap();

        assert_eq!(report.total_entries, 2);
        assert_eq!(report.matched_entries, 2);
        assert_eq!(report.status_breakdown.get("2xx"), Some(&1));
        assert_eq!(report.status_breakdown.get("5xx"), Some(&1));
        assert_eq!(report.bodies_omitted, 2);
        assert!(report.secrets_redacted >= 5);
        assert!((report.timings_summary.total.min_ms - 40.0).abs() < 1e-6);
        assert!((report.timings_summary.total.max_ms - 120.5).abs() < 1e-6);
        assert_eq!(report.timings_summary.blocked.count, 1);

        let exported = export_sanitized_har_json(&report).unwrap();
        for secret in [
            "SECRET_BEARER_XYZ",
            "SECRET_COOKIE_123",
            "SECRET_HEADER_KEY_555",
            "SECRET_QUERY_999",
            "SECRET_SET_COOKIE_444",
            "SECRET_REQ_BODY_777",
            "SECRET_RESP_BODY_888",
        ] {
            assert!(
                !exported.contains(secret),
                "secret leaked in sanitized HAR export: {secret}"
            );
        }
        assert!(exported.contains("[REDACTED]"));
        assert!(exported.contains("page=2"));
        assert!(exported.contains("sort=asc"));
    }

    #[test]
    fn sanitized_export_strips_secrets_even_if_report_was_revealed() {
        let har = synthetic_har();
        let revealed = inspect_har(
            har.as_bytes(),
            &HarFilter {
                include_bodies: true,
                reveal_secrets: true,
                ..HarFilter::default()
            },
        )
        .unwrap();
        assert!(revealed.entries[0].request_body.is_some());

        let exported = export_sanitized_har_json(&revealed).unwrap();
        for secret in [
            "SECRET_BEARER_XYZ",
            "SECRET_COOKIE_123",
            "SECRET_QUERY_999",
            "SECRET_REQ_BODY_777",
            "SECRET_RESP_BODY_888",
        ] {
            assert!(
                !exported.contains(secret),
                "secret leaked from revealed report: {secret}"
            );
        }
    }

    #[test]
    fn jwt_decoder_always_marks_unverified_and_handles_alg_none_and_errors() {
        let header = general_purpose::URL_SAFE_NO_PAD.encode(r#"{"alg":"HS256","typ":"JWT"}"#);
        let payload = general_purpose::URL_SAFE_NO_PAD
            .encode(r#"{"sub":"user-42","role":"viewer","iat":1700000000,"nbf":1700000010,"exp":1700003600}"#);
        let token = format!("Bearer {header}.{payload}.c2lnbmF0dXJl");

        let decoded = decode_jwt_unverified(&token).unwrap();
        assert!(!decoded.verified);
        assert!(decoded.warning.contains("Unverified: signature was not checked"));
        assert!(decoded.signature_present);
        assert_eq!(decoded.algorithm.as_deref(), Some("HS256"));
        assert_eq!(decoded.claims["sub"], "user-42");
        assert_eq!(decoded.issued_at, Some(1_700_000_000));
        assert_eq!(decoded.not_before, Some(1_700_000_010));
        assert_eq!(decoded.expires_at, Some(1_700_003_600));

        // alg: none warning
        let none_header = general_purpose::URL_SAFE_NO_PAD.encode(r#"{"alg":"none","typ":"JWT"}"#);
        let none_token = format!("{none_header}.{payload}.");
        let decoded_none = decode_jwt_unverified(&none_token).unwrap();
        assert!(!decoded_none.verified);
        assert!(!decoded_none.signature_present);
        assert!(decoded_none.warning.contains("none"));

        // Invalid segment count, invalid Base64, invalid JSON, multi-byte UTF-8 input
        assert!(decode_jwt_unverified("only.two").is_err());
        assert!(decode_jwt_unverified("!!!.@@@.sig").is_err());
        assert!(decode_jwt_unverified("ééééééééé.payload.sig").is_err());
        let not_json = general_purpose::URL_SAFE_NO_PAD.encode("not json");
        assert!(decode_jwt_unverified(&format!("{not_json}.{payload}.sig")).is_err());
    }

    #[test]
    fn har_inspector_filters_by_method_status_and_redacts_url_credentials() {
        let har = serde_json::json!({
            "log": {
                "version": "1.2",
                "entries": [{
                    "time": 12.0,
                    "request": {
                        "method": "GET",
                        "url": "https://admin:SECRET_USERINFO@api.example.invalid/data?token=SECRET_TOK#access_token=SECRET_FRAG",
                        "headers": []
                    },
                    "response": { "status": 401, "statusText": "Unauthorized", "headers": [] },
                    "timings": { "wait": 10.0, "receive": 2.0 }
                }]
            }
        })
        .to_string();

        let report = inspect_har(
            har.as_bytes(),
            &HarFilter {
                method: Some("get".to_owned()),
                status_min: Some(400),
                status_max: Some(499),
                ..HarFilter::default()
            },
        )
        .unwrap();
        assert_eq!(report.matched_entries, 1);
        let url = &report.entries[0].url;
        for secret in ["SECRET_USERINFO", "SECRET_TOK", "SECRET_FRAG"] {
            assert!(!url.contains(secret), "leaked {secret} in {url}");
        }
    }
}
