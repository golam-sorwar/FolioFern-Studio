//! Loopback SMTP capture server. Captured messages stay in the local SQLite inbox.
use crate::mime::parse_mail;
use crate::service::MailService;
use crate::store::{iso_ms, now_ms};
use crate::*;
use base64::{engine::general_purpose::STANDARD, Engine as _};
use ff_core::{FfError, Result};
use std::io::{BufRead, BufReader, Write};
use std::net::{TcpListener, TcpStream};
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::Arc;
use std::time::Duration;

const MAX_MESSAGE_BYTES: usize = 50 << 20;
const MAX_LINE_BYTES: usize = 16 << 10;
const MAX_DATA_LINE_BYTES: usize = 2 << 20;
const READ_TIMEOUT: Duration = Duration::from_secs(300);
const SKIP_TIMEOUT: Duration = Duration::from_secs(2);

pub fn serve(listener: TcpListener, service: Arc<MailService>, project: MailProject, stop: Arc<AtomicBool>) {
    if listener.set_nonblocking(true).is_err() {
        return;
    }
    let active = Arc::new(AtomicU32::new(0));
    while !stop.load(Ordering::Relaxed) {
        match listener.accept() {
            Ok((stream, peer)) => {
                if active.load(Ordering::Relaxed) >= 128 {
                    let mut s = stream;
                    let _ = s.write_all(b"421 4.7.0 Too many connections\r\n");
                    continue;
                }
                active.fetch_add(1, Ordering::Relaxed);
                let svc = service.clone();
                let proj = project.clone();
                let flag = stop.clone();
                let count = active.clone();
                std::thread::spawn(move || {
                    let _ = handle_client(stream, peer.ip().to_string(), svc, proj, flag);
                    count.fetch_sub(1, Ordering::Relaxed);
                });
            }
            Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => {
                std::thread::sleep(Duration::from_millis(50));
            }
            Err(_) => std::thread::sleep(Duration::from_millis(100)),
        }
    }
}

fn write_line(stream: &mut TcpStream, line: &str) -> std::io::Result<()> {
    stream.write_all(line.as_bytes())?;
    stream.write_all(b"\r\n")?;
    stream.flush()
}

/// Reads on past an over-long line, up to `limit` bytes, so that the answer can still be read.
/// Closing with unread bytes resets the connection, and the sender would never see why.
/// Returns whether the end was found: the end of the line, or in a message the line with one dot.
fn skip_rest(reader: &mut BufReader<TcpStream>, message: bool, limit: usize) -> std::io::Result<bool> {
    let _ = reader.get_ref().set_read_timeout(Some(SKIP_TIMEOUT));
    let (mut skipped, mut line, mut found) = (0usize, Vec::new(), false);
    // The part read so far belongs to a long line, so it cannot be the closing dot.
    let mut long = true;
    while !found && skipped < limit {
        let available = match reader.fill_buf() {
            Ok(available) if !available.is_empty() => available,
            _ => break,
        };
        let end = available.iter().position(|b| *b == b'\n');
        let take = end.map_or(available.len(), |at| at + 1);
        if !long {
            line.extend_from_slice(&available[..take.min(4)]);
            long = line.len() > 3;
        }
        if end.is_some() {
            found = !message || (!long && matches!(line.as_slice(), b".\r\n" | b".\n"));
            line.clear();
            long = false;
        }
        reader.consume(take);
        skipped += take;
    }
    reader.get_ref().set_read_timeout(Some(READ_TIMEOUT))?;
    Ok(found)
}

fn read_line_bounded(reader: &mut impl BufRead, max: usize) -> std::io::Result<Option<Vec<u8>>> {
    let mut buf = Vec::new();
    loop {
        let (count, cut) = {
            let available = reader.fill_buf()?;
            if available.is_empty() {
                return if buf.is_empty() { Ok(None) } else { Ok(Some(buf)) };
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
            return Ok(Some(buf));
        }
    }
}

fn read_command(reader: &mut BufReader<TcpStream>) -> std::io::Result<Option<String>> {
    let Some(mut buf) = read_line_bounded(reader, MAX_LINE_BYTES)? else {
        return Ok(None);
    };
    while buf.ends_with(b"\n") || buf.ends_with(b"\r") {
        buf.pop();
    }
    Ok(Some(String::from_utf8_lossy(&buf).into_owned()))
}

fn strip_angle(v: &str) -> String {
    let v = v.trim();
    if v == "<>" {
        return String::new();
    }
    if let (Some(a), Some(b)) = (v.find('<'), v.rfind('>')) {
        if b > a {
            return v[a + 1..b].trim().to_string();
        }
    }
    v.split_whitespace().next().unwrap_or("").to_string()
}

fn match_text(pattern: &str, value: &str) -> bool {
    pattern.trim().is_empty()
        || value
            .to_ascii_lowercase()
            .contains(&pattern.trim().to_ascii_lowercase())
}

fn matches_rule(rule: &MailSimulationRule, sender: &str, recipients: &[String], subject: &str) -> bool {
    if !match_text(&rule.match_sender, sender) {
        return false;
    }
    if !rule.match_recipient.trim().is_empty() && !recipients.iter().any(|r| match_text(&rule.match_recipient, r)) {
        return false;
    }
    if !match_text(&rule.match_subject, subject) {
        return false;
    }
    true
}

fn rule_exhausted(service: &MailService, project: &MailProject, rule: &MailSimulationRule) -> bool {
    let hits = service.attempt_hits(&project.id, &rule.id);
    if rule.after_messages > 0 && service.total_attempts(&project.id) < rule.after_messages {
        return true;
    }
    match rule.kind {
        MailFailureKind::RateLimit => {
            let threshold = rule.after_messages.max(1);
            if service.recent_attempt_count(&project.id, 60) < threshold {
                return true;
            }
            rule.fail_times.is_some_and(|n| hits >= n)
        }
        MailFailureKind::RetryThenSuccess | MailFailureKind::SelectedMessage => hits >= rule.fail_times.unwrap_or(1),
        _ => rule.fail_times.is_some_and(|n| hits >= n),
    }
}

fn slow_rule(
    service: &MailService,
    project: &MailProject,
    sender: &str,
    recipients: &[String],
    subject: &str,
) -> Option<MailSimulationRule> {
    project
        .simulations
        .iter()
        .find(|r| {
            r.enabled
                && r.kind == MailFailureKind::SlowResponse
                && matches_rule(r, sender, recipients, subject)
                && !rule_exhausted(service, project, r)
        })
        .cloned()
}

fn failure_rule(
    service: &MailService,
    project: &MailProject,
    sender: &str,
    recipients: &[String],
    subject: &str,
    stage: Stage,
) -> Option<MailSimulationRule> {
    project
        .simulations
        .iter()
        .find(|r| {
            if !r.enabled {
                return false;
            }
            let kind_ok = match stage {
                Stage::Auth => r.kind == MailFailureKind::AuthenticationFailure,
                Stage::Recipient => r.kind == MailFailureKind::RecipientRejection && r.match_subject.trim().is_empty(),
                Stage::Data => !matches!(
                    r.kind,
                    MailFailureKind::AuthenticationFailure | MailFailureKind::SlowResponse
                ),
            };
            kind_ok && matches_rule(r, sender, recipients, subject) && !rule_exhausted(service, project, r)
        })
        .cloned()
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Stage {
    Auth,
    Recipient,
    Data,
}

fn sleep_delay(flag: &AtomicBool, ms: u32) {
    let mut left = ms.min(60_000);
    while left > 0 && !flag.load(Ordering::Relaxed) {
        let step = left.min(100);
        std::thread::sleep(Duration::from_millis(step as u64));
        left -= step;
    }
}

fn rejection_for(kind: MailFailureKind) -> (u16, &'static str, &'static str) {
    match kind {
        MailFailureKind::TemporaryFailure | MailFailureKind::RetryThenSuccess => {
            (451, "4.3.0", "Temporary failure, please try again")
        }
        MailFailureKind::PermanentRejection => (554, "5.7.1", "Message rejected by simulation"),
        MailFailureKind::RecipientRejection => (550, "5.1.1", "Recipient rejected by simulation"),
        MailFailureKind::AuthenticationFailure => (535, "5.7.8", "Authentication credentials invalid (simulated)"),
        MailFailureKind::MessageSizeRejection => (552, "5.3.4", "Message size exceeds simulated limit"),
        MailFailureKind::RateLimit => (452, "4.7.1", "Too many messages, rate limit reached"),
        MailFailureKind::SelectedMessage => (550, "5.7.1", "Selected message rejected by simulation"),
        MailFailureKind::ConnectionInterruption => (0, "", "Connection interrupted by simulation"),
        MailFailureKind::SlowResponse => (250, "2.0.0", "OK"),
    }
}

struct Session {
    helo: String,
    authed: bool,
    auth_user: String,
    mail_from: Option<String>,
    rcpts: Vec<String>,
}

fn handle_client(
    stream: TcpStream,
    remote_addr: String,
    service: Arc<MailService>,
    project: MailProject,
    stop: Arc<AtomicBool>,
) -> std::io::Result<()> {
    let _ = stream.set_nonblocking(false);
    let _ = stream.set_read_timeout(Some(READ_TIMEOUT));
    let _ = stream.set_write_timeout(Some(Duration::from_secs(30)));
    let mut writer = stream.try_clone()?;
    let mut reader = BufReader::new(stream);
    write_line(&mut writer, "220 QuireHut Email Sandbox ESMTP ready")?;
    let mut sess = Session {
        helo: String::new(),
        authed: false,
        auth_user: String::new(),
        mail_from: None,
        rcpts: vec![],
    };
    loop {
        if stop.load(Ordering::Relaxed) {
            let _ = write_line(&mut writer, "421 4.3.0 Service stopping");
            break;
        }
        let line = match read_command(&mut reader) {
            Ok(Some(l)) => l,
            Ok(None) => break,
            Err(e) if e.kind() == std::io::ErrorKind::InvalidData => {
                let ended = skip_rest(&mut reader, false, MAX_MESSAGE_BYTES)?;
                write_line(&mut writer, "500 5.5.2 Command line too long")?;
                if ended {
                    continue;
                }
                break;
            }
            Err(_) => break,
        };
        let trimmed = line.trim_start();
        if trimmed.is_empty() {
            write_line(&mut writer, "500 5.5.2 Empty command")?;
            continue;
        }
        let mut split = trimmed.splitn(2, char::is_whitespace);
        let cmd = split.next().unwrap_or("").to_ascii_uppercase();
        let arg = split.next().unwrap_or("").trim().to_string();
        match cmd.as_str() {
            "EHLO" => {
                sess.helo = arg.chars().take(120).collect();
                let mut lines = vec![
                    "250-QuireHut Email Sandbox".to_string(),
                    "250-8BITMIME".to_string(),
                    format!("250-SIZE {MAX_MESSAGE_BYTES}"),
                    "250-AUTH PLAIN LOGIN".to_string(),
                    "250 HELP".to_string(),
                ];
                if let Some(last) = lines.pop() {
                    for l in lines {
                        write_line(&mut writer, &l)?;
                    }
                    write_line(&mut writer, &last)?;
                }
            }
            "HELO" => {
                sess.helo = arg.chars().take(120).collect();
                write_line(&mut writer, "250 QuireHut Email Sandbox")?;
            }
            "NOOP" => write_line(&mut writer, "250 2.0.0 OK")?,
            "RSET" => {
                sess.mail_from = None;
                sess.rcpts.clear();
                write_line(&mut writer, "250 2.0.0 Reset")?;
            }
            "HELP" => write_line(
                &mut writer,
                "214 Commands: EHLO HELO AUTH MAIL RCPT DATA RSET NOOP QUIT",
            )?,
            "VRFY" => write_line(&mut writer, "252 2.1.5 Cannot verify, message will be captured")?,
            "STARTTLS" => write_line(&mut writer, "454 4.7.0 TLS is not used on the local loopback sandbox")?,
            "QUIT" => {
                write_line(&mut writer, "221 2.0.0 Bye")?;
                break;
            }
            "AUTH" => {
                if !handle_auth(&mut reader, &mut writer, &service, &project, &mut sess, &arg)? {
                    break;
                }
            }
            "MAIL" => {
                if project.auth_required && !sess.authed {
                    record_reject(
                        &service,
                        &project,
                        "",
                        &[],
                        "",
                        Rejection {
                            outcome: "rejected",
                            code: 530,
                            reason: "Authentication required",
                            rule_id: None,
                        },
                    );
                    write_line(&mut writer, "530 5.7.0 Authentication required")?;
                    continue;
                }
                let upper = arg.to_ascii_uppercase();
                if !upper.starts_with("FROM:") {
                    write_line(&mut writer, "501 5.5.4 Syntax: MAIL FROM:<address>")?;
                    continue;
                }
                let rest = arg[5..].trim();
                let addr = strip_angle(rest.split_whitespace().next().unwrap_or(""));
                sess.mail_from = Some(addr);
                sess.rcpts.clear();
                let sender = sess.mail_from.clone().unwrap_or_default();
                if let Some(rule) = slow_rule(&service, &project, &sender, &[], "") {
                    sleep_delay(&stop, if rule.delay_ms == 0 { 2000 } else { rule.delay_ms });
                }
                write_line(&mut writer, "250 2.1.0 Sender OK")?;
            }
            "RCPT" => {
                if sess.mail_from.is_none() {
                    write_line(&mut writer, "503 5.5.1 MAIL FROM first")?;
                    continue;
                }
                if project.auth_required && !sess.authed {
                    write_line(&mut writer, "530 5.7.0 Authentication required")?;
                    continue;
                }
                let upper = arg.to_ascii_uppercase();
                if !upper.starts_with("TO:") {
                    write_line(&mut writer, "501 5.5.4 Syntax: RCPT TO:<address>")?;
                    continue;
                }
                let rest = arg[3..].trim();
                let addr = strip_angle(rest.split_whitespace().next().unwrap_or(""));
                if addr.is_empty() {
                    write_line(&mut writer, "501 5.1.3 Missing recipient address")?;
                    continue;
                }
                let sender = sess.mail_from.clone().unwrap_or_default();
                let recips = vec![addr.clone()];
                if let Some(rule) = failure_rule(&service, &project, &sender, &recips, "", Stage::Recipient) {
                    let hits = service.attempt_hits(&project.id, &rule.id);
                    if !rule_consumed_for_reject(&rule, hits) {
                        let (code, _enh, text) = rejection_for(rule.kind);
                        let mut tried = sess.rcpts.clone();
                        if !tried.contains(&addr) {
                            tried.push(addr.clone());
                        }
                        record_reject(
                            &service,
                            &project,
                            &sender,
                            &tried,
                            "",
                            Rejection {
                                outcome: "rejected",
                                code,
                                reason: text,
                                rule_id: Some(&rule.id),
                            },
                        );
                        write_line(&mut writer, &format!("{code} {} {text}", _enh))?;
                        continue;
                    }
                }
                if !sess.rcpts.contains(&addr) {
                    sess.rcpts.push(addr);
                }
                write_line(&mut writer, "250 2.1.5 Recipient OK")?;
            }
            "DATA" => {
                if sess.mail_from.is_none() || sess.rcpts.is_empty() {
                    write_line(&mut writer, "503 5.5.1 MAIL FROM and RCPT TO first")?;
                    continue;
                }
                write_line(&mut writer, "354 End data with <CR><LF>.<CR><LF>")?;
                let mut raw: Vec<u8> = Vec::new();
                let mut too_big = false;
                let mut line_too_long = false;
                let mut ended = true;
                loop {
                    let buf = match read_line_bounded(&mut reader, MAX_DATA_LINE_BYTES) {
                        Ok(Some(buf)) => buf,
                        Ok(None) => return Ok(()),
                        Err(e) if e.kind() == std::io::ErrorKind::InvalidData => {
                            line_too_long = true;
                            raw = Vec::new();
                            ended = skip_rest(&mut reader, true, 2 * MAX_MESSAGE_BYTES)?;
                            break;
                        }
                        Err(e) => return Err(e),
                    };
                    let line = if buf.ends_with(b"\r\n") {
                        &buf[..buf.len() - 2]
                    } else if buf.ends_with(b"\n") {
                        &buf[..buf.len() - 1]
                    } else {
                        &buf[..]
                    };
                    if line == b"." {
                        break;
                    }
                    let line = if line.starts_with(b"..") { &line[1..] } else { line };
                    if !too_big {
                        if raw.len() + line.len() + 2 > MAX_MESSAGE_BYTES {
                            too_big = true;
                            raw.clear();
                        } else {
                            raw.extend_from_slice(line);
                            raw.extend_from_slice(b"\r\n");
                        }
                    }
                }
                let sender = sess.mail_from.clone().unwrap_or_default();
                let rcpts = sess.rcpts.clone();
                if line_too_long {
                    record_reject(
                        &service,
                        &project,
                        &sender,
                        &rcpts,
                        "",
                        Rejection {
                            outcome: "rejected",
                            code: 500,
                            reason: "Message line exceeds 2 MB limit",
                            rule_id: None,
                        },
                    );
                    write_line(&mut writer, "500 5.5.2 A line in the message exceeds 2 MB")?;
                    if !ended {
                        break;
                    }
                    sess.mail_from = None;
                    sess.rcpts.clear();
                    continue;
                }
                if too_big {
                    record_reject(
                        &service,
                        &project,
                        &sender,
                        &rcpts,
                        "",
                        Rejection {
                            outcome: "rejected",
                            code: 552,
                            reason: "Message exceeds 50 MB limit",
                            rule_id: None,
                        },
                    );
                    write_line(&mut writer, "552 5.3.4 Message exceeds the 50 MB sandbox limit")?;
                    sess.mail_from = None;
                    sess.rcpts.clear();
                    continue;
                }
                let parsed = parse_mail(&raw);
                let subject = parsed.subject.clone();
                if let Some(rule) = slow_rule(&service, &project, &sender, &rcpts, &subject) {
                    sleep_delay(&stop, if rule.delay_ms == 0 { 2000 } else { rule.delay_ms });
                }
                if let Some(rule) = failure_rule(&service, &project, &sender, &rcpts, &subject, Stage::Data) {
                    let (code, _enh, text) = rejection_for(rule.kind);
                    if rule.kind == MailFailureKind::ConnectionInterruption {
                        record_reject(
                            &service,
                            &project,
                            &sender,
                            &rcpts,
                            &subject,
                            Rejection {
                                outcome: "disconnected",
                                code: 0,
                                reason: text,
                                rule_id: Some(&rule.id),
                            },
                        );
                        return Ok(());
                    }
                    record_reject(
                        &service,
                        &project,
                        &sender,
                        &rcpts,
                        &subject,
                        Rejection {
                            outcome: "rejected",
                            code,
                            reason: text,
                            rule_id: Some(&rule.id),
                        },
                    );
                    let _ = write_line(&mut writer, &format!("{code} {} {text}", _enh));
                    sess.mail_from = None;
                    sess.rcpts.clear();
                    continue;
                }
                let envelope = MailEnvelope {
                    helo: sess.helo.clone(),
                    from: sender.clone(),
                    to: rcpts.clone(),
                    remote_addr: remote_addr.clone(),
                    auth_user: sess.auth_user.clone(),
                    received_at: iso_ms(now_ms()),
                    tls: false,
                };
                match service.capture(&project, &raw, &parsed, &envelope) {
                    Ok(msg) => {
                        write_line(&mut writer, &format!("250 2.0.0 OK captured as message #{}", msg.id))?;
                    }
                    Err(e) => {
                        record_reject(
                            &service,
                            &project,
                            &sender,
                            &rcpts,
                            &subject,
                            Rejection {
                                outcome: "error",
                                code: 451,
                                reason: &e.to_string(),
                                rule_id: None,
                            },
                        );
                        write_line(&mut writer, "451 4.3.0 Could not store the message")?;
                    }
                }
                sess.mail_from = None;
                sess.rcpts.clear();
            }
            _ => write_line(&mut writer, "500 5.5.1 Unknown command")?,
        }
    }
    Ok(())
}

fn rule_consumed_for_reject(rule: &MailSimulationRule, hits: u32) -> bool {
    if rule.kind == MailFailureKind::RateLimit {
        return rule.fail_times.is_some_and(|n| hits >= n);
    }
    match rule.kind {
        MailFailureKind::RetryThenSuccess | MailFailureKind::SelectedMessage => hits >= rule.fail_times.unwrap_or(1),
        _ => rule.fail_times.is_some_and(|n| hits >= n),
    }
}

struct Rejection<'a> {
    outcome: &'a str,
    code: u16,
    reason: &'a str,
    rule_id: Option<&'a str>,
}

fn record_reject(
    service: &MailService,
    project: &MailProject,
    sender: &str,
    recipients: &[String],
    subject: &str,
    rejection: Rejection<'_>,
) {
    service.attempt(
        project,
        crate::store::NewAttempt {
            from: sender,
            to: recipients,
            subject,
            outcome: rejection.outcome,
            code: rejection.code,
            reason: rejection.reason,
            rule_id: rejection.rule_id,
            message_id: None,
            size: 0,
        },
    );
}

fn read_auth_line(reader: &mut BufReader<TcpStream>, writer: &mut TcpStream) -> std::io::Result<Option<String>> {
    match read_command(reader) {
        Ok(line) => Ok(line),
        Err(e) if e.kind() == std::io::ErrorKind::InvalidData => {
            skip_rest(reader, false, MAX_MESSAGE_BYTES)?;
            write_line(writer, "500 5.5.2 Command line too long")?;
            Ok(None)
        }
        Err(e) => Err(e),
    }
}

fn handle_auth(
    reader: &mut BufReader<TcpStream>,
    writer: &mut TcpStream,
    service: &MailService,
    project: &MailProject,
    sess: &mut Session,
    arg: &str,
) -> std::io::Result<bool> {
    let mut parts = arg.split_whitespace();
    let method = parts.next().unwrap_or("").to_ascii_uppercase();
    let decode = |s: &str| -> String {
        let mut v = s.trim().to_string();
        while !v.len().is_multiple_of(4) {
            v.push('=');
        }
        STANDARD
            .decode(v.as_bytes())
            .map(|b| String::from_utf8_lossy(&b).into_owned())
            .unwrap_or_default()
    };
    let (user, pass) = if method == "PLAIN" {
        let payload = if let Some(initial) = parts.next() {
            decode(initial)
        } else {
            write_line(writer, "334 ")?;
            let Some(line) = read_auth_line(reader, writer)? else {
                return Ok(false);
            };
            decode(&line)
        };
        let fields: Vec<&str> = payload.split('\0').collect();
        if fields.len() >= 3 {
            (fields[1].to_string(), fields[2].to_string())
        } else {
            (payload, String::new())
        }
    } else if method == "LOGIN" {
        let user = if let Some(first) = parts.next() {
            decode(first)
        } else {
            write_line(writer, "334 VXNlcm5hbWU6")?;
            let Some(line) = read_auth_line(reader, writer)? else {
                return Ok(false);
            };
            decode(&line)
        };
        write_line(writer, "334 UGFzc3dvcmQ6")?;
        let Some(line) = read_auth_line(reader, writer)? else {
            return Ok(false);
        };
        (user, decode(&line))
    } else {
        write_line(writer, "504 5.5.4 Unsupported authentication method")?;
        return Ok(true);
    };
    if let Some(rule) = failure_rule(service, project, &user, &[], "", Stage::Auth) {
        record_reject(
            service,
            project,
            &user,
            &[],
            "",
            Rejection {
                outcome: "rejected",
                code: 535,
                reason: "Simulated authentication failure",
                rule_id: Some(&rule.id),
            },
        );
        write_line(writer, "535 5.7.8 Authentication credentials invalid (simulated)")?;
        return Ok(true);
    }
    let user_ok = !project.smtp_user.is_empty() && project.smtp_user.eq_ignore_ascii_case(&user);
    let pass_ok = !project.smtp_password.is_empty() && project.smtp_password == pass;
    if user_ok && pass_ok {
        sess.authed = true;
        sess.auth_user = user;
        write_line(writer, "235 2.7.0 Authentication successful")?;
    } else {
        record_reject(
            service,
            project,
            &user,
            &[],
            "",
            Rejection {
                outcome: "rejected",
                code: 535,
                reason: "Authentication credentials invalid",
                rule_id: None,
            },
        );
        write_line(writer, "535 5.7.8 Authentication credentials invalid")?;
    }
    Ok(true)
}

fn connect_to(project: &MailProject) -> std::io::Result<TcpStream> {
    let addr = crate::service::loopback_addr(&project.smtp_host, project.smtp_port)?;
    TcpStream::connect_timeout(&addr, Duration::from_secs(3))
}

fn read_reply(reader: &mut impl BufRead) -> std::io::Result<(u16, String)> {
    let invalid = || std::io::Error::new(std::io::ErrorKind::InvalidData, "Invalid SMTP reply");
    let mut previous = None;
    for _ in 0..100 {
        let bytes = read_line_bounded(reader, MAX_LINE_BYTES)?.ok_or_else(invalid)?;
        let line = std::str::from_utf8(&bytes)
            .map_err(|_| invalid())?
            .strip_suffix('\n')
            .ok_or_else(invalid)?;
        let line = line.strip_suffix('\r').unwrap_or(line);
        let digits = line
            .get(..3)
            .filter(|s| s.bytes().all(|b| b.is_ascii_digit()))
            .ok_or_else(invalid)?;
        let code = digits.parse::<u16>().map_err(|_| invalid())?;
        if previous.is_some_and(|prior| prior != code) {
            return Err(invalid());
        }
        match line.as_bytes().get(3) {
            Some(b'-') => previous = Some(code),
            Some(b' ') => return Ok((code, line[4..].trim().to_owned())),
            None => return Ok((code, String::new())),
            _ => return Err(invalid()),
        }
    }
    Err(invalid())
}

pub fn test_connection(project: &MailProject) -> Result<MailTestResult> {
    let mut steps = vec![];
    let stream = match connect_to(project) {
        Ok(s) => s,
        Err(e) => {
            return Ok(MailTestResult {
                ok: false,
                message: format!(
                    "Could not connect to {}: {e}",
                    format_host_port(&project.smtp_host, project.smtp_port)
                ),
                steps: vec!["Connection refused or timed out".into()],
            })
        }
    };
    let _ = stream.set_read_timeout(Some(Duration::from_secs(4)));
    let _ = stream.set_write_timeout(Some(Duration::from_secs(4)));
    let mut writer = stream.try_clone().map_err(FfError::from)?;
    let mut reader = BufReader::new(stream);
    let (code, text) = read_reply(&mut reader).map_err(FfError::from)?;
    steps.push(format!("Server greeting: {code} {text}"));
    if code != 220 {
        return Ok(MailTestResult {
            ok: false,
            message: format!("Unexpected greeting: {code} {text}"),
            steps,
        });
    }
    writer.write_all(b"EHLO QuireHutTest\r\n").map_err(FfError::from)?;
    writer.flush().map_err(FfError::from)?;
    let (code, text) = read_reply(&mut reader).map_err(FfError::from)?;
    steps.push(format!("EHLO: {code} {text}"));
    if code != 250 {
        return Ok(MailTestResult {
            ok: false,
            message: format!("EHLO failed: {code} {text}"),
            steps,
        });
    }
    if project.auth_required {
        let user = project.smtp_user.as_str();
        let pass = project.smtp_password.as_str();
        let payload = STANDARD.encode(format!("\0{user}\0{pass}"));
        writer
            .write_all(format!("AUTH PLAIN {payload}\r\n").as_bytes())
            .map_err(FfError::from)?;
        writer.flush().map_err(FfError::from)?;
        let (code, text) = read_reply(&mut reader).map_err(FfError::from)?;
        steps.push(format!("AUTH: {code} {text}"));
        if code != 235 {
            return Ok(MailTestResult {
                ok: false,
                message: format!("Authentication failed: {code} {text}"),
                steps,
            });
        }
    }
    writer.write_all(b"QUIT\r\n").map_err(FfError::from)?;
    writer.flush().map_err(FfError::from)?;
    let _ = read_reply(&mut reader);
    Ok(MailTestResult {
        ok: true,
        message: "Connected to the local SMTP capture service.".into(),
        steps,
    })
}

pub fn send_sample(project: &MailProject, to: &str) -> Result<MailSendResult> {
    let active_sims = project.simulations.iter().filter(|r| r.enabled).count();
    let stream = match connect_to(project) {
        Ok(s) => s,
        Err(e) => {
            return Ok(MailSendResult {
                accepted: false,
                message: format!("Could not connect to the SMTP service: {e}"),
                simulation_affected: false,
            })
        }
    };
    let _ = stream.set_read_timeout(Some(Duration::from_secs(15)));
    let _ = stream.set_write_timeout(Some(Duration::from_secs(15)));
    let mut writer = stream.try_clone().map_err(FfError::from)?;
    let mut reader = BufReader::new(stream);
    let (code, text) = read_reply(&mut reader).map_err(FfError::from)?;
    if code != 220 {
        return Ok(MailSendResult {
            accepted: false,
            message: format!("Server greeting was {code} {text}"),
            simulation_affected: false,
        });
    }
    let send = |writer: &mut TcpStream, line: &str| -> Result<()> {
        writer.write_all(line.as_bytes()).map_err(FfError::from)?;
        writer.write_all(b"\r\n").map_err(FfError::from)?;
        writer.flush().map_err(FfError::from)?;
        Ok(())
    };
    send(&mut writer, "EHLO QuireHutSample")?;
    let (code, text) = read_reply(&mut reader)?;
    if code != 250 {
        return Ok(MailSendResult {
            accepted: false,
            message: format!("EHLO failed: {code} {text}"),
            simulation_affected: false,
        });
    }
    if project.auth_required {
        let payload = STANDARD.encode(format!("\0{}\0{}", project.smtp_user, project.smtp_password));
        send(&mut writer, &format!("AUTH PLAIN {payload}"))?;
        let (code, text) = read_reply(&mut reader).map_err(FfError::from)?;
        if code != 235 {
            let sim_hit = text.to_ascii_lowercase().contains("simulated");
            return Ok(MailSendResult {
                accepted: false,
                message: if sim_hit {
                    format!("Authentication was blocked by an active failure simulation: {code} {text}")
                } else {
                    format!("Authentication was rejected: {code} {text}")
                },
                simulation_affected: sim_hit,
            });
        }
    }
    send(&mut writer, "MAIL FROM:<sandbox@example.test>")?;
    let (code, text) = read_reply(&mut reader).map_err(FfError::from)?;
    if code != 250 {
        let sim_hit = text.to_ascii_lowercase().contains("simulation");
        return Ok(MailSendResult {
            accepted: false,
            message: format!("Sender was rejected: {code} {text}"),
            simulation_affected: sim_hit,
        });
    }
    send(&mut writer, &format!("RCPT TO:<{to}>"))?;
    let (code, text) = read_reply(&mut reader).map_err(FfError::from)?;
    if code != 250 {
        let sim_hit = text.to_ascii_lowercase().contains("simulation");
        return Ok(MailSendResult {
            accepted: false,
            message: if sim_hit {
                format!("Sample recipient was blocked by an active failure simulation: {code} {text}")
            } else {
                format!("Recipient was rejected: {code} {text}")
            },
            simulation_affected: sim_hit,
        });
    }
    send(&mut writer, "DATA")?;
    let (code, text) = read_reply(&mut reader).map_err(FfError::from)?;
    if code != 354 {
        return Ok(MailSendResult {
            accepted: false,
            message: format!("DATA was rejected: {code} {text}"),
            simulation_affected: active_sims > 0,
        });
    }
    let raw = sample_raw(to);
    for line in raw.replace("\r\n", "\n").split('\n') {
        let line = if line.starts_with('.') {
            format!(".{line}")
        } else {
            line.to_string()
        };
        send(&mut writer, &line)?;
    }
    send(&mut writer, ".")?;
    let (code, text) = match read_reply(&mut reader) {
        Ok(r) => r,
        Err(_) => {
            return Ok(MailSendResult {
                accepted: false,
                message: if active_sims > 0 {
                    "The connection ended before the sample finished — an active failure simulation may have interrupted it."
                        .into()
                } else {
                    "The connection ended before the sample finished.".into()
                },
                simulation_affected: active_sims > 0,
            });
        }
    };
    let _ = send(&mut writer, "QUIT");
    let _ = read_reply(&mut reader);
    if code == 250 {
        Ok(MailSendResult {
            accepted: true,
            message: if active_sims > 0 {
                format!("Sample email captured: {text} ({active_sims} failure simulation rule(s) are active.)")
            } else {
                format!("Sample email captured: {text}")
            },
            simulation_affected: false,
        })
    } else {
        let sim_hit = text.to_ascii_lowercase().contains("simulation")
            || text.to_ascii_lowercase().contains("try again")
            || text.to_ascii_lowercase().contains("rate limit");
        Ok(MailSendResult {
            accepted: false,
            message: if sim_hit {
                format!("An active failure simulation rejected the sample: {code} {text}")
            } else {
                format!("The SMTP server rejected the sample: {code} {text}")
            },
            simulation_affected: sim_hit,
        })
    }
}

fn sample_raw(to: &str) -> String {
    let now = iso_ms(now_ms());
    let stamp = now_ms();
    format!(
        "From: QuireHut Sandbox <sandbox@example.test>\r\n\
To: {to}\r\n\
Subject: QuireHut sample email\r\n\
Date: {now}\r\n\
Message-ID: <sample-{stamp}@example.test>\r\n\
MIME-Version: 1.0\r\n\
Content-Type: multipart/alternative; boundary=\"quirehut-sample\"\r\n\
\r\n\
--quirehut-sample\r\n\
Content-Type: text/plain; charset=utf-8\r\n\
Content-Transfer-Encoding: 8bit\r\n\
\r\n\
Hello from the QuireHut Email Sandbox.\r\n\
Your verification code is 482913.\r\n\
\r\n\
--quirehut-sample\r\n\
Content-Type: text/html; charset=utf-8\r\n\
Content-Transfer-Encoding: 8bit\r\n\
\r\n\
<!doctype html><html lang=\"en\"><body><h1>QuireHut sample email</h1><p>Hello from the local Email Sandbox.</p><p>Your verification code is <strong>482913</strong>.</p></body></html>\r\n\
--quirehut-sample--\r\n"
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn replies_require_complete_lines_and_consistent_status_codes() {
        let mut data = "250-test\r\n250 Ready ✓\r\n".as_bytes();
        assert_eq!(read_reply(&mut data).unwrap(), (250, "Ready ✓".to_owned()));
        for value in [
            "220✓\r\n".to_string(),
            "220-hello\r\n".to_string(),
            "250-test\r\n220 Ready\r\n".to_string(),
            "250 OK".to_string(),
            "250-more\r\n".repeat(100),
            format!("250 {}\r\n", "x".repeat(MAX_LINE_BYTES)),
        ] {
            assert!(read_reply(&mut value.as_bytes()).is_err());
        }
    }
    #[test]
    fn local_connections_use_the_same_literal_address_as_the_listener() {
        use crate::service::loopback_addr;
        assert_eq!(loopback_addr("LOCALHOST", 2525).unwrap().to_string(), "127.0.0.1:2525");
        assert_eq!(loopback_addr("[::1]", 2525).unwrap().to_string(), "[::1]:2525");
        for bad in ["0.0.0.0", "::", "example.test", "192.0.2.1"] {
            assert!(loopback_addr(bad, 2525).is_err());
        }
    }
}
