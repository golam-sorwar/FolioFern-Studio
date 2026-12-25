//! Loopback REST API for the Email Sandbox, used by automated tests and the CLI.
use crate::service::MailService;
use crate::store::now_ms;
use crate::*;
use ff_core::FfError;
use serde_json::{json, Value};
use std::collections::HashMap;
use std::io::{BufRead, BufReader, Read, Write};
use std::net::{TcpListener, TcpStream};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::Duration;

pub fn serve(listener: TcpListener, service: Arc<MailService>, project: MailProject, stop: Arc<AtomicBool>) {
    if listener.set_nonblocking(true).is_err() {
        return;
    }
    let connections = Arc::new(());
    while !stop.load(Ordering::Relaxed) {
        match listener.accept() {
            Ok((stream, peer)) => {
                if !peer.ip().is_loopback() || Arc::strong_count(&connections) > 128 {
                    continue;
                }
                let slot = connections.clone();
                let svc = service.clone();
                let proj = project.clone();
                let flag = stop.clone();
                std::thread::spawn(move || {
                    let _ = serve_request(stream, svc, proj, flag);
                    drop(slot);
                });
            }
            Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => {
                std::thread::sleep(Duration::from_millis(50));
            }
            Err(_) => std::thread::sleep(Duration::from_millis(100)),
        }
    }
}

fn percent_decode(s: &str) -> String {
    let bytes = s.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%' && i + 2 < bytes.len() {
            let hi = (bytes[i + 1] as char).to_digit(16);
            let lo = (bytes[i + 2] as char).to_digit(16);
            if let (Some(h), Some(l)) = (hi, lo) {
                out.push(((h << 4) | l) as u8);
                i += 3;
                continue;
            }
        }
        out.push(if bytes[i] == b'+' { b' ' } else { bytes[i] });
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

fn parse_query(q: &str) -> HashMap<String, String> {
    let mut out = HashMap::new();
    for pair in q.split('&') {
        if pair.is_empty() {
            continue;
        }
        let (k, v) = pair.split_once('=').unwrap_or((pair, ""));
        out.insert(percent_decode(k), percent_decode(v));
    }
    out
}

fn bool_param(q: &HashMap<String, String>, key: &str) -> bool {
    q.get(key)
        .is_some_and(|v| v == "1" || v.eq_ignore_ascii_case("true") || v == "yes")
}

fn parse_header_filter(q: &HashMap<String, String>) -> (String, String) {
    if let Some(name) = q.get("headerName").filter(|v| !v.trim().is_empty()) {
        return (
            name.trim().to_string(),
            q.get("headerValue").cloned().unwrap_or_default(),
        );
    }
    if let Some(pair) = q.get("header").filter(|v| !v.trim().is_empty()) {
        if let Some((k, v)) = pair.split_once(':') {
            return (k.trim().to_string(), v.trim().to_string());
        }
        return (pair.trim().to_string(), String::new());
    }
    (String::new(), String::new())
}

fn query_to_inbox(q: &HashMap<String, String>) -> MailInboxQuery {
    let (header_name, header_value) = parse_header_filter(q);
    MailInboxQuery {
        folder: q.get("folder").cloned().unwrap_or_default(),
        search: q.get("search").or_else(|| q.get("q")).cloned().unwrap_or_default(),
        tag: q.get("tag").cloned().unwrap_or_default(),
        unread_only: bool_param(q, "unread") || bool_param(q, "unreadOnly"),
        starred_only: bool_param(q, "starred") || bool_param(q, "starredOnly"),
        has_attachments: bool_param(q, "hasAttachments") || bool_param(q, "attachments"),
        duplicates_only: bool_param(q, "duplicates") || bool_param(q, "duplicatesOnly"),
        from: q.get("from").cloned().unwrap_or_default(),
        subject: q.get("subject").cloned().unwrap_or_default(),
        after_id: q
            .get("afterId")
            .or_else(|| q.get("after_id"))
            .and_then(|v| v.parse().ok()),
        envelope_to: q
            .get("envelopeTo")
            .or_else(|| q.get("envelope_to"))
            .cloned()
            .unwrap_or_default(),
        header_name,
        header_value,
        limit: q.get("limit").and_then(|v| v.parse().ok()).unwrap_or(200),
        offset: q.get("offset").and_then(|v| v.parse().ok()).unwrap_or(0),
    }
}

pub fn test_connection(project: &MailProject, port_override: Option<u16>) -> Result<MailTestResult> {
    let port = port_override.unwrap_or(project.api_port);
    let url = format_api_url(&project.api_host, port);
    let addr = match crate::service::loopback_addr(&project.api_host, port) {
        Ok(a) => a,
        Err(e) => {
            return Ok(MailTestResult {
                ok: false,
                message: format!("Invalid local API address {url}: {e}"),
                steps: vec!["Loopback check failed".into()],
            })
        }
    };
    let mut stream = match TcpStream::connect_timeout(&addr, Duration::from_secs(3)) {
        Ok(s) => s,
        Err(e) => {
            return Ok(MailTestResult {
                ok: false,
                message: format!("Could not connect to {url}/api/health: {e}"),
                steps: vec!["Connection refused or timed out".into()],
            })
        }
    };
    let _ = stream.set_read_timeout(Some(Duration::from_secs(4)));
    let _ = stream.set_write_timeout(Some(Duration::from_secs(4)));
    let host_hdr = format_host_port(&project.api_host, port);
    let req = format!("GET /api/health HTTP/1.1\r\nHost: {host_hdr}\r\nConnection: close\r\n\r\n");
    if let Err(e) = stream.write_all(req.as_bytes()).and_then(|_| stream.flush()) {
        return Ok(MailTestResult {
            ok: false,
            message: format!("Failed sending health check to {url}: {e}"),
            steps: vec!["Write failed".into()],
        });
    }
    let mut resp = String::new();
    let _ = stream.take(16 << 10).read_to_string(&mut resp);
    let status = resp
        .split_whitespace()
        .nth(1)
        .and_then(|v| v.parse::<u16>().ok())
        .unwrap_or(0);
    if status == 200 && resp.contains("\"ok\":true") {
        Ok(MailTestResult {
            ok: true,
            message: format!("Local API responded OK at {url}/api/health."),
            steps: vec![format!("GET {url}/api/health -> HTTP 200")],
        })
    } else {
        Ok(MailTestResult {
            ok: false,
            message: format!("Unexpected response from {url}/api/health (HTTP {status})."),
            steps: vec![format!("GET {url}/api/health -> HTTP {status}")],
        })
    }
}

fn reason(code: u16) -> &'static str {
    match code {
        200 => "OK",
        201 => "Created",
        204 => "No Content",
        400 => "Bad Request",
        403 => "Forbidden",
        404 => "Not Found",
        405 => "Method Not Allowed",
        408 => "Request Timeout",
        500 => "Internal Server Error",
        _ => "OK",
    }
}

fn respond(stream: &mut TcpStream, code: u16, kind: &str, body: &[u8], extra: &str) {
    let head = format!(
        "HTTP/1.1 {code} {}\r\nContent-Type: {kind}\r\nContent-Length: {}\r\nConnection: close\r\nCache-Control: no-store\r\nX-Content-Type-Options: nosniff\r\nContent-Security-Policy: default-src 'none'; sandbox\r\n{extra}\r\n",
        reason(code),
        body.len()
    );
    let _ = stream.write_all(head.as_bytes());
    let _ = stream.write_all(body);
    let _ = stream.flush();
}

fn json_reply(stream: &mut TcpStream, code: u16, value: &Value) {
    let body = serde_json::to_vec(value).unwrap_or_else(|_| b"{}".to_vec());
    respond(stream, code, "application/json; charset=utf-8", &body, "");
}

fn error_reply(stream: &mut TcpStream, code: u16, e: &FfError) {
    json_reply(
        stream,
        code,
        &json!({"error": e.to_string(), "code": e.code(), "detail": e}),
    );
}

fn read_http_line(reader: &mut BufReader<TcpStream>, max: usize) -> std::io::Result<Option<String>> {
    let mut buf = Vec::new();
    loop {
        let (count, cut) = {
            let available = reader.fill_buf()?;
            if available.is_empty() {
                return if buf.is_empty() {
                    Ok(None)
                } else {
                    Ok(Some(String::from_utf8_lossy(&buf).into_owned()))
                };
            }
            if let Some(pos) = available.iter().position(|b| *b == b'\n') {
                let take = pos + 1;
                if buf.len() + take > max {
                    return Err(std::io::Error::new(std::io::ErrorKind::InvalidData, "line too long"));
                }
                buf.extend_from_slice(&available[..take]);
                (take, true)
            } else {
                let len = available.len();
                if buf.len() + len > max {
                    return Err(std::io::Error::new(std::io::ErrorKind::InvalidData, "line too long"));
                }
                buf.extend_from_slice(available);
                (len, false)
            }
        };
        reader.consume(count);
        if cut {
            return Ok(Some(String::from_utf8_lossy(&buf).into_owned()));
        }
    }
}

fn serve_request(
    stream: TcpStream,
    service: Arc<MailService>,
    project: MailProject,
    stop: Arc<AtomicBool>,
) -> std::io::Result<()> {
    let _ = stream.set_nonblocking(false);
    let _ = stream.set_read_timeout(Some(Duration::from_secs(30)));
    let _ = stream.set_write_timeout(Some(Duration::from_secs(30)));
    let mut writer = stream.try_clone()?;
    let mut reader = BufReader::new(stream);
    let Some(line) = read_http_line(&mut reader, 16 << 10)? else {
        return Ok(());
    };
    let mut parts = line.split_whitespace();
    let method = parts.next().unwrap_or("GET").to_ascii_uppercase();
    let target = parts.next().unwrap_or("/").to_string();
    let (path, query_text) = target.split_once('?').unwrap_or((&target, ""));
    let query = parse_query(query_text);
    // Local programs do not send browser metadata. A browser navigation can
    // omit Origin, so check the authority independently before reading any body.
    let port = writer.local_addr()?.port();
    let mut length = None;
    let mut host = false;
    let mut bytes = 0;
    let allowed = loop {
        let Some(line) = read_http_line(&mut reader, 16 << 10)? else {
            break false;
        };
        bytes += line.len();
        if bytes > 64 << 10 {
            break false;
        }
        if line == "\r\n" || line == "\n" {
            break host;
        }
        let Some((name, value)) = line.split_once(':') else {
            break false;
        };
        if name.trim() != name || name.is_empty() {
            break false;
        }
        let value = value.trim();
        match name.to_ascii_lowercase().as_str() {
            "host" => {
                if host {
                    break false;
                }
                let authority = value.to_ascii_lowercase();
                let local = authority.strip_suffix(&format!(":{port}")).unwrap_or(&authority);
                if !matches!(local, "localhost" | "127.0.0.1" | "[::1]")
                    && !local.parse::<std::net::Ipv4Addr>().is_ok_and(|ip| ip.is_loopback())
                {
                    break false;
                }
                host = true;
            }
            "origin" | "transfer-encoding" | "sec-fetch-site" | "sec-fetch-mode" => break false,
            "content-length" => {
                if length.is_some() {
                    break false;
                }
                let Ok(n) = value.parse::<usize>() else {
                    break false;
                };
                length = Some(n);
            }
            _ => {}
        }
    };
    if !allowed {
        json_reply(
            &mut writer,
            403,
            &json!({"error":"Use the loopback address and a local test client."}),
        );
        return Ok(());
    }
    let length = length.unwrap_or_default();
    if length > 32 << 20 {
        json_reply(&mut writer, 400, &json!({"error": "request body too large"}));
        return Ok(());
    }
    let mut body = vec![0u8; length];
    if length > 0 {
        reader.read_exact(&mut body)?;
    }
    if method == "OPTIONS" {
        json_reply(
            &mut writer,
            405,
            &json!({"error": "browser preflight requests are not allowed"}),
        );
        return Ok(());
    }
    let project = match service.project(&project.id) {
        Ok(p) => p,
        Err(e) => {
            error_reply(&mut writer, 404, &e);
            return Ok(());
        }
    };
    let path = path.trim_end_matches('/');
    let segments: Vec<&str> = path.split('/').filter(|s| !s.is_empty()).collect();
    match (method.as_str(), segments.as_slice()) {
        ("GET", ["api", "health"]) => json_reply(
            &mut writer,
            200,
            &json!({"ok": true, "project": project.id, "name": project.name}),
        ),
        ("GET", ["api", "checkpoint"]) => match service.checkpoint(&project.id) {
            Ok(cp) => json_reply(&mut writer, 200, &serde_json::to_value(cp).unwrap_or(json!({}))),
            Err(e) => error_reply(&mut writer, 500, &e),
        },
        ("GET", ["api", "messages"]) => {
            let q = query_to_inbox(&query);
            match service.inbox(&project.id, q) {
                Ok(page) => json_reply(&mut writer, 200, &serde_json::to_value(page).unwrap_or(json!({}))),
                Err(e) => error_reply(&mut writer, 500, &e),
            }
        }
        ("GET", ["api", "messages", "wait"]) => {
            let timeout = query
                .get("timeoutMs")
                .or_else(|| query.get("timeout"))
                .and_then(|v| v.parse::<u64>().ok())
                .unwrap_or(10_000)
                .min(120_000);
            let deadline = now_ms() + timeout as i64;
            let subject = query.get("subject").cloned().unwrap_or_default();
            let from = query.get("from").cloned().unwrap_or_default();
            let to = query.get("to").cloned().unwrap_or_default();
            let contains = query.get("contains").cloned().unwrap_or_default();
            let after_id = query
                .get("afterId")
                .or_else(|| query.get("after_id"))
                .and_then(|v| v.parse::<i64>().ok());
            let envelope_to = query
                .get("envelopeTo")
                .or_else(|| query.get("envelope_to"))
                .cloned()
                .unwrap_or_default();
            let (header_name, header_value) = parse_header_filter(&query);
            loop {
                let found = {
                    let store = service.store();
                    store.find_matching_filtered(
                        &project.id,
                        &contains,
                        &subject,
                        &from,
                        &to,
                        after_id,
                        &envelope_to,
                        &header_name,
                        &header_value,
                    )
                };
                match found {
                    Ok(Some(msg)) => match service.message(&project.id, msg.id, false) {
                        Ok(detail) => {
                            json_reply(&mut writer, 200, &serde_json::to_value(detail).unwrap_or(json!({})));
                            return Ok(());
                        }
                        Err(e) => {
                            error_reply(&mut writer, 500, &e);
                            return Ok(());
                        }
                    },
                    Ok(None) => {}
                    Err(e) => {
                        error_reply(&mut writer, 500, &e);
                        return Ok(());
                    }
                }
                if now_ms() >= deadline || stop.load(Ordering::Relaxed) {
                    json_reply(
                        &mut writer,
                        404,
                        &json!({"error": "timed out waiting for a matching email"}),
                    );
                    return Ok(());
                }
                std::thread::sleep(Duration::from_millis(100));
            }
        }
        ("GET", ["api", "messages", id]) => match id.parse::<i64>() {
            Ok(id) => match service.message(&project.id, id, false) {
                Ok(detail) => json_reply(&mut writer, 200, &serde_json::to_value(detail).unwrap_or(json!({}))),
                Err(e) => error_reply(&mut writer, 404, &e),
            },
            Err(_) => json_reply(&mut writer, 400, &json!({"error": "message id must be a number"})),
        },
        ("GET", ["api", "messages", id, "raw"]) => match id.parse::<i64>() {
            Ok(id) => match service.raw_bytes(&project.id, id) {
                Ok(bytes) => respond(
                    &mut writer,
                    200,
                    "message/rfc822",
                    &bytes,
                    &format!("Content-Disposition: inline; filename=\"message-{id}.eml\"\r\n"),
                ),
                Err(e) => error_reply(&mut writer, 404, &e),
            },
            Err(_) => json_reply(&mut writer, 400, &json!({"error": "message id must be a number"})),
        },
        ("GET", ["api", "messages", id, "attachments"]) => match id.parse::<i64>() {
            Ok(id) => match service.message(&project.id, id, false) {
                Ok(detail) => json_reply(
                    &mut writer,
                    200,
                    &serde_json::to_value(detail.attachments).unwrap_or(json!([])),
                ),
                Err(e) => error_reply(&mut writer, 404, &e),
            },
            Err(_) => json_reply(&mut writer, 400, &json!({"error": "message id must be a number"})),
        },
        ("GET", ["api", "messages", id, "attachments", index]) => match (id.parse::<i64>(), index.parse::<u32>()) {
            (Ok(id), Ok(index)) => match service.attachment_bytes(&project.id, id, index) {
                Ok((name, kind, bytes)) => {
                    let safe = name.replace(['"', '\r', '\n'], "_");
                    respond(
                        &mut writer,
                        200,
                        &kind,
                        &bytes,
                        &format!("Content-Disposition: attachment; filename=\"{safe}\"\r\n"),
                    );
                }
                Err(e) => error_reply(&mut writer, 404, &e),
            },
            _ => json_reply(
                &mut writer,
                400,
                &json!({"error": "message id and attachment index must be numbers"}),
            ),
        },
        ("GET", ["api", "messages", id, "codes"]) => match id.parse::<i64>() {
            Ok(id) => match service.message(&project.id, id, false) {
                Ok(detail) => json_reply(
                    &mut writer,
                    200,
                    &json!({
                        "codes": detail.verification_codes,
                        "verificationCodes": detail.verification_codes,
                        "resetLinks": detail.reset_links,
                        "activationLinks": detail.activation_links,
                        "links": detail.links,
                    }),
                ),
                Err(e) => error_reply(&mut writer, 404, &e),
            },
            Err(_) => json_reply(&mut writer, 400, &json!({"error": "message id must be a number"})),
        },
        ("DELETE", ["api", "messages", id]) => match id.parse::<i64>() {
            Ok(id) => match service.delete_messages(&project.id, &[id]) {
                Ok(n) => json_reply(&mut writer, 200, &json!({"deleted": n})),
                Err(e) => error_reply(&mut writer, 500, &e),
            },
            Err(_) => json_reply(&mut writer, 400, &json!({"error": "message id must be a number"})),
        },
        ("POST", ["api", "messages", "clear"]) => match service.clear_messages(&project.id) {
            Ok(n) => json_reply(&mut writer, 200, &json!({"cleared": n})),
            Err(e) => error_reply(&mut writer, 500, &e),
        },
        ("POST", ["api", "attempts", "clear"]) => match service.clear_attempts(&project.id) {
            Ok(n) => json_reply(&mut writer, 200, &json!({"cleared": n})),
            Err(e) => error_reply(&mut writer, 500, &e),
        },
        ("GET", ["api", "simulations", "stats"]) => match service.workspace() {
            Ok(ws) => match ws.projects.into_iter().find(|v| v.project.id == project.id) {
                Some(view) => json_reply(
                    &mut writer,
                    200,
                    &serde_json::to_value(&view.stats.simulation_stats).unwrap_or(json!([])),
                ),
                None => json_reply(&mut writer, 404, &json!({"error": "project not found"})),
            },
            Err(e) => error_reply(&mut writer, 500, &e),
        },
        ("GET", ["api", "attempts"]) => {
            let limit = query.get("limit").and_then(|v| v.parse().ok()).unwrap_or(100);
            match service.attempts(&project.id, limit) {
                Ok(list) => json_reply(&mut writer, 200, &serde_json::to_value(list).unwrap_or(json!([]))),
                Err(e) => error_reply(&mut writer, 500, &e),
            }
        }
        ("GET", ["api", "stats"]) => match service.workspace() {
            Ok(ws) => match ws.projects.into_iter().find(|v| v.project.id == project.id) {
                Some(mut view) => {
                    // Statistics never need the credentials from connection setup.
                    view.project.smtp_password.clear();
                    json_reply(&mut writer, 200, &serde_json::to_value(view).unwrap_or(json!({})));
                }
                None => json_reply(&mut writer, 404, &json!({"error": "project not found"})),
            },
            Err(e) => error_reply(&mut writer, 500, &e),
        },
        ("GET", ["api", "simulations"]) => json_reply(
            &mut writer,
            200,
            &serde_json::to_value(&project.simulations).unwrap_or(json!([])),
        ),
        ("PUT", ["api", "simulations"]) => match serde_json::from_slice::<Vec<MailSimulationRule>>(&body) {
            Ok(rules) => {
                let mut updated = project.clone();
                updated.simulations = rules;
                match service.update_project(updated) {
                    Ok(view) => json_reply(
                        &mut writer,
                        200,
                        &serde_json::to_value(&view.project.simulations).unwrap_or(json!([])),
                    ),
                    Err(e) => error_reply(&mut writer, 400, &e),
                }
            }
            Err(e) => json_reply(&mut writer, 400, &json!({"error": format!("invalid simulations: {e}")})),
        },
        ("POST", ["api", "simulations", "disable"]) => match service.disable_simulations(&project.id) {
            Ok(view) => json_reply(
                &mut writer,
                200,
                &serde_json::to_value(&view.project.simulations).unwrap_or(json!([])),
            ),
            Err(e) => error_reply(&mut writer, 400, &e),
        },
        _ => json_reply(&mut writer, 404, &json!({"error": "not found"})),
    }
    Ok(())
}
