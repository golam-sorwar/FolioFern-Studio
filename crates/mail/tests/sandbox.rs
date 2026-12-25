//! Real loopback SMTP capture, REST API, validation, simulations and persistence tests.
use base64::{engine::general_purpose::STANDARD, Engine as _};
use ff_mail::*;
use std::io::{BufRead, BufReader, Read, Write};
use std::net::{TcpListener, TcpStream};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

fn free_port() -> u16 {
    TcpListener::bind("127.0.0.1:0").unwrap().local_addr().unwrap().port()
}

fn read_reply(r: &mut BufReader<TcpStream>) -> (u16, String) {
    let mut last = (0u16, String::new());
    loop {
        let mut line = String::new();
        // A simulated drop closes the socket. That is the end of the reply, not a failed test.
        let n = match r.read_line(&mut line) {
            Ok(n) => n,
            Err(_) => break,
        };
        if n == 0 {
            break;
        }
        let line = line.trim_end_matches(['\r', '\n']);
        let code: u16 = line[..3].parse().unwrap_or(0);
        last = (code, line.to_string());
        if line.len() < 4 || &line[3..4] != "-" {
            break;
        }
    }
    last
}

fn start_service() -> (tempfile::TempDir, Arc<MailService>, MailProject, Vec<MailEvent>) {
    let dir = tempfile::tempdir().unwrap();
    let events = Arc::new(Mutex::new(Vec::new()));
    let ev = events.clone();
    let service = MailService::new(dir.path(), Arc::new(move |e| ev.lock().unwrap().push(e))).unwrap();
    let mut project = service.project("default").unwrap();
    project.smtp_port = free_port();
    project.api_port = free_port();
    service.update_project(project.clone()).unwrap();
    let status = service.start_project("default").unwrap();
    assert!(status.smtp_running && status.api_running, "{status:?}");
    let list = events.lock().unwrap().clone();
    (dir, service, project, list)
}

fn smtp_send(project: &MailProject, from: &str, to: &[&str], raw: &str, auth: bool) -> Vec<(u16, String)> {
    let stream = TcpStream::connect(("127.0.0.1", project.smtp_port)).unwrap();
    stream.set_read_timeout(Some(Duration::from_secs(10))).unwrap();
    let mut w = stream.try_clone().unwrap();
    let mut r = BufReader::new(stream);
    let mut out = vec![read_reply(&mut r)];
    // Stop when the server has already closed. A connection-interruption rule does that on purpose.
    // Body lines have no reply of their own; the server answers only after the final dot.
    fn write_line(w: &mut TcpStream, line: &str) -> bool {
        w.write_all(line.as_bytes()).is_ok() && w.write_all(b"\r\n").is_ok() && w.flush().is_ok()
    }
    fn exchange(w: &mut TcpStream, r: &mut BufReader<TcpStream>, out: &mut Vec<(u16, String)>, line: &str) -> bool {
        if !write_line(w, line) {
            return false;
        }
        out.push(read_reply(r));
        true
    }
    if !exchange(&mut w, &mut r, &mut out, "EHLO test.local") {
        return out;
    }
    if auth {
        let payload = STANDARD.encode(format!("\0{}\0{}", project.smtp_user, project.smtp_password));
        if !exchange(&mut w, &mut r, &mut out, &format!("AUTH PLAIN {payload}")) {
            return out;
        }
    }
    if !exchange(&mut w, &mut r, &mut out, &format!("MAIL FROM:<{from}>")) {
        return out;
    }
    for addr in to {
        if !exchange(&mut w, &mut r, &mut out, &format!("RCPT TO:<{addr}>")) {
            return out;
        }
    }
    if !exchange(&mut w, &mut r, &mut out, "DATA") {
        return out;
    }
    for line in raw.replace("\r\n", "\n").split('\n') {
        let dotted = if line.starts_with('.') {
            format!(".{line}")
        } else {
            line.to_string()
        };
        if !write_line(&mut w, &dotted) {
            return out;
        }
    }
    if !exchange(&mut w, &mut r, &mut out, ".") || !exchange(&mut w, &mut r, &mut out, "QUIT") {
        return out;
    }
    out
}

fn multipart_raw(subject: &str) -> String {
    let pdf = STANDARD.encode(b"%PDF-1.4\nsynthetic test\n");
    let png = STANDARD.encode([137u8, 80, 78, 71, 13, 10, 26, 10]);
    format!(
        "From: SEDA College <noreply@seda.test>\r\n\
To: Valentina <valentina@example.test>, second@example.test\r\n\
Cc: cc@example.test\r\n\
Reply-To: support@seda.test\r\n\
Subject: {subject}\r\n\
Message-ID: <msg-123@seda.test>\r\n\
Date: Tue, 08 Dec 2026 15:58:26 +0000\r\n\
MIME-Version: 1.0\r\n\
Content-Type: multipart/mixed; boundary=\"mix\"\r\n\
\r\n\
--mix\r\n\
Content-Type: multipart/alternative; boundary=\"alt\"\r\n\
\r\n\
--alt\r\n\
Content-Type: text/plain; charset=utf-8\r\n\
Content-Transfer-Encoding: 8bit\r\n\
\r\n\
Payment Approved. Your verification code is 482913.\r\n\
Reset password: https://app.seda.test/reset?token=abc123\r\n\
\r\n\
--alt\r\n\
Content-Type: text/html; charset=utf-8\r\n\
Content-Transfer-Encoding: 8bit\r\n\
\r\n\
<html lang=\"en\"><body><h1>Payment Approved</h1><p>শুভেচ্ছা and مرحبا</p><img src=\"cid:logo@test\" alt=\"Logo\"><a href=\"https://app.seda.test/verify?token=xyz\">Verify account</a></body></html>\r\n\
\r\n\
--alt--\r\n\
--mix\r\n\
Content-Type: application/pdf; name=\"receipt.pdf\"\r\n\
Content-Disposition: attachment; filename=\"receipt.pdf\"\r\n\
Content-Transfer-Encoding: base64\r\n\
\r\n\
{pdf}\r\n\
--mix\r\n\
Content-Type: image/png; name=\"logo.png\"\r\n\
Content-Disposition: inline; filename=\"logo.png\"\r\n\
Content-ID: <logo@test>\r\n\
Content-Transfer-Encoding: base64\r\n\
\r\n\
{png}\r\n\
--mix--\r\n"
    )
}

#[test]
fn captures_real_messages_parses_mime_and_records_events_without_delivery() {
    let (dir, service, project, _) = start_service();
    let raw = multipart_raw("Payment Approved — নিশ্চিত");
    let replies = smtp_send(
        &project,
        "noreply@seda.test",
        &["valentina@example.test", "second@example.test"],
        &raw,
        false,
    );
    assert_eq!(replies.first().map(|r| r.0), Some(220));
    assert!(
        replies.iter().any(|(c, s)| *c == 250 && s.contains("captured")),
        "{replies:?}"
    );
    let page = service.inbox("default", MailInboxQuery::default()).unwrap();
    assert_eq!(page.total, 1);
    let msg = &page.messages[0];
    assert!(msg.subject.contains("নিশ্চিত"), "{}", msg.subject);
    assert_eq!(msg.from_address, "noreply@seda.test");
    assert_eq!(msg.to, vec!["valentina@example.test", "second@example.test"]);
    assert_eq!(msg.cc, vec!["cc@example.test"]);
    assert_eq!(msg.reply_to, vec!["support@seda.test"]);
    assert!(msg.has_attachments);
    assert_eq!(msg.attachment_count, 2);
    assert!(!msg.read);
    let detail = service.message("default", msg.id, true).unwrap();
    assert!(detail.text.contains("482913"));
    assert!(detail.html.contains("শুভেচ্ছা") && detail.html.contains("مرحبا"));
    assert_eq!(detail.attachments.len(), 2);
    assert!(detail
        .attachments
        .iter()
        .any(|a| a.filename == "receipt.pdf" && a.size > 10));
    assert!(detail
        .attachments
        .iter()
        .any(|a| a.inline && a.content_id == "logo@test" && a.data_url.is_some()));
    assert!(detail.verification_codes.contains(&"482913".to_string()));
    assert!(detail.reset_links.iter().any(|l| l.contains("reset?token=abc123")));
    assert!(detail.activation_links.iter().any(|l| l.contains("verify?token=xyz")));
    assert!(detail.validation.iter().all(|v| v.code != "missing-plain-text"));
    assert!(detail.headers.iter().any(|h| h.name.eq_ignore_ascii_case("Message-ID")));
    let attempts = service.attempts("default", 10).unwrap();
    assert_eq!(attempts.len(), 1);
    assert_eq!(attempts[0].outcome, "accepted");
    // A second identical message is recognised as a duplicate.
    smtp_send(&project, "noreply@seda.test", &["valentina@example.test"], &raw, false);
    let page = service.inbox("default", MailInboxQuery::default()).unwrap();
    assert_eq!(page.total, 2);
    assert!(page.messages.iter().any(|m| m.duplicate_of.is_some()));
    assert_eq!(page.messages.iter().filter(|m| m.duplicate_of.is_some()).count(), 1);
    // Export mbox contains both raw messages.
    let mbox = service.export_mbox("default").unwrap();
    assert!(mbox.windows(9).any(|w| w == b"seda.test"));
    service.stop_all();
    drop(dir);
}

#[test]
fn validation_flags_localhost_links_templates_sensitive_data_and_large_mail() {
    let (_dir, service, project, _) = start_service();
    let raw = "From: bad\r\nTo: test@example.test\r\nSubject: Hello {{name}}\r\nContent-Type: text/html; charset=utf-8\r\n\r\n\
<html><body><div><p>undefined api_key=sk_live_abcdefgh12345678 <a href=\"http://localhost:3000/reset\">Reset</a><a href=\"javascript:alert(1)\">Bad</a><img src=\"cid:missing\"></body></html>";
    let r = smtp_send(&project, "not-an-email", &["test@example.test"], raw, false);
    assert!(r.iter().any(|(c, _)| *c == 250));
    let page = service.inbox("default", MailInboxQuery::default()).unwrap();
    let detail = service.message("default", page.messages[0].id, false).unwrap();
    let codes: Vec<&str> = detail.validation.iter().map(|v| v.code.as_str()).collect();
    for need in [
        "missing-plain-text",
        "invalid-sender",
        "broken-html",
        "missing-embedded-resource",
        "invalid-link",
        "localhost-link",
        "unresolved-template",
        "missing-dynamic-value",
        "sensitive-information",
    ] {
        assert!(codes.contains(&need), "missing {need} in {codes:?}");
    }
    assert!(!format!("{:?}", detail.validation).contains("sk_live_abcdefgh12345678"));
    service.stop_all();
}

#[test]
fn generated_credentials_work_when_authentication_is_optional() {
    let (_dir, service, project, _) = start_service();
    assert!(!project.auth_required);
    assert!(!project.smtp_user.is_empty());
    assert!(!project.smtp_password.is_empty());
    let raw = "From: app@example.test\r\nTo: user@example.test\r\nSubject: Auth optional\r\n\r\nHello";
    let r = smtp_send(&project, "app@example.test", &["user@example.test"], raw, true);
    assert!(r.iter().any(|(c, s)| *c == 250 && s.contains("captured")), "{r:?}");
    // Clearing credentials on an optional-auth project restores generated values.
    let mut cleared = service.project("default").unwrap();
    cleared.smtp_password.clear();
    let updated = service.update_project(cleared).unwrap().project;
    assert!(!updated.smtp_password.is_empty());
    service.stop_all();
}

#[test]
fn test_connection_sample_email_auth_and_failure_simulations_work() {
    let (_dir, service, mut project, _) = start_service();
    let test = service.test_connection("default").unwrap();
    assert!(test.ok, "{test:?}");
    let sample = service.send_sample("default", "dev@example.test".into()).unwrap();
    assert!(sample.accepted, "{sample:?}");
    let page = service.inbox("default", MailInboxQuery::default()).unwrap();
    assert_eq!(page.total, 1);
    assert!(page.messages[0].subject.contains("sample"));

    // Authentication required.
    project.auth_required = true;
    project.smtp_user = "dev".into();
    project.smtp_password = "secret".into();
    project.simulations = vec![MailSimulationRule {
        id: "retry".into(),
        kind: MailFailureKind::RetryThenSuccess,
        enabled: true,
        match_sender: "retry@example.test".into(),
        match_recipient: String::new(),
        match_subject: String::new(),
        after_messages: 0,
        fail_times: Some(1),
        delay_ms: 0,
    }];
    let view = service.update_project(project.clone()).unwrap();
    project = view.project;
    let status = view.status;
    assert!(status.smtp_running);
    // No auth fails.
    let raw = "From: retry@example.test\r\nTo: app@example.test\r\nSubject: Retry\r\n\r\nHello";
    let no_auth = smtp_send(&project, "retry@example.test", &["app@example.test"], raw, false);
    assert!(no_auth.iter().any(|(c, _)| *c == 530), "{no_auth:?}");
    let first = smtp_send(&project, "retry@example.test", &["app@example.test"], raw, true);
    assert!(first.iter().any(|(c, s)| *c == 451 && s.contains("451")), "{first:?}");
    let second = smtp_send(&project, "retry@example.test", &["app@example.test"], raw, true);
    assert!(
        second.iter().any(|(c, s)| *c == 250 && s.contains("captured")),
        "{second:?}"
    );
    // Disable all simulations.
    let view = service.disable_simulations("default").unwrap();
    assert!(view.project.simulations.iter().all(|r| !r.enabled));
    let attempts = service.attempts("default", 50).unwrap();
    assert!(attempts.iter().any(|a| a.outcome == "rejected" && a.code == 530));
    assert!(attempts.iter().any(|a| a.outcome == "rejected" && a.code == 451));
    assert!(attempts.iter().any(|a| a.outcome == "accepted"));
    service.stop_all();
}

#[test]
fn temporary_connection_interruption_and_slow_rules_are_observable() {
    let (_dir, service, mut project, _) = start_service();
    project.simulations = vec![
        MailSimulationRule {
            id: "slow".into(),
            kind: MailFailureKind::SlowResponse,
            enabled: true,
            match_sender: "slow@example.test".into(),
            match_recipient: String::new(),
            match_subject: String::new(),
            after_messages: 0,
            fail_times: None,
            delay_ms: 120,
        },
        MailSimulationRule {
            id: "drop".into(),
            kind: MailFailureKind::ConnectionInterruption,
            enabled: true,
            match_sender: "drop@example.test".into(),
            match_recipient: String::new(),
            match_subject: String::new(),
            after_messages: 0,
            fail_times: Some(1),
            delay_ms: 0,
        },
    ];
    project = service.update_project(project).unwrap().project;
    let raw = "From: slow@example.test\r\nTo: app@example.test\r\nSubject: Slow\r\n\r\nHi";
    let started = Instant::now();
    let replies = smtp_send(&project, "slow@example.test", &["app@example.test"], raw, false);
    assert!(started.elapsed() >= Duration::from_millis(100));
    assert!(replies.iter().any(|(c, _)| *c == 250));
    let drop_raw = "From: drop@example.test\r\nTo: app@example.test\r\nSubject: Drop\r\n\r\nHi";
    let _ = smtp_send(&project, "drop@example.test", &["app@example.test"], drop_raw, false);
    assert!(service
        .attempts("default", 20)
        .unwrap()
        .iter()
        .any(|a| a.outcome == "disconnected"));
    service.stop_all();
}

#[test]
fn data_and_settings_persist_across_restart_and_max_messages_cleans_up() {
    let dir = tempfile::tempdir().unwrap();
    let events = Arc::new(Mutex::new(vec![]));
    let ev = events.clone();
    let service = MailService::new(dir.path(), Arc::new(move |e| ev.lock().unwrap().push(e))).unwrap();
    let mut project = service.project("default").unwrap();
    project.smtp_port = free_port();
    project.api_port = free_port();
    project.max_messages = 1;
    service.update_project(project.clone()).unwrap();
    service.start_project("default").unwrap();
    for n in 0..2 {
        let raw = format!("From: a@example.test\r\nTo: b@example.test\r\nSubject: Mail {n}\r\n\r\nHello {n}");
        let r = smtp_send(&project, "a@example.test", &["b@example.test"], &raw, false);
        assert!(r.iter().any(|(c, _)| *c == 250));
    }
    let page = service.inbox("default", MailInboxQuery::default()).unwrap();
    assert_eq!(page.total, 1);
    assert_eq!(page.messages[0].subject, "Mail 1");
    service.stop_all();
    drop(service);
    let service2 = MailService::new(dir.path(), Arc::new(|_| {})).unwrap();
    let ws = service2.workspace().unwrap();
    assert_eq!(ws.projects.len(), 1);
    assert_eq!(ws.projects[0].stats.total_messages, 1);
    assert_eq!(ws.projects[0].project.max_messages, 1);
}

fn http(port: u16, method: &str, path: &str) -> (u16, String) {
    let mut stream = TcpStream::connect(("127.0.0.1", port)).unwrap();
    stream.set_read_timeout(Some(Duration::from_secs(5))).unwrap();
    write!(
        stream,
        "{method} {path} HTTP/1.1\r\nHost: 127.0.0.1\r\nContent-Length: 0\r\nConnection: close\r\n\r\n"
    )
    .unwrap();
    let mut response = String::new();
    let mut buf = BufReader::new(stream);
    let _ = buf.read_to_string(&mut response);
    let status = response
        .split_whitespace()
        .nth(1)
        .and_then(|v| v.parse().ok())
        .unwrap_or(0);
    let body = response
        .split_once("\r\n\r\n")
        .map(|(_, b)| b)
        .unwrap_or("")
        .to_string();
    (status, body)
}

#[test]
fn plain_text_welcome_newsletter_otp_bulk_and_conversation_grouping_work() {
    let (_dir, service, project, _) = start_service();
    let messages = [
        "From: welcome@example.test\r\nTo: new@example.test\r\nSubject: Welcome aboard\r\n\r\nWelcome! Your account is ready.",
        "From: news@example.test\r\nTo: list@example.test\r\nSubject: Monthly newsletter\r\nContent-Type: text/html; charset=utf-8\r\n\r\n<html lang=\"en\"><body><h1>News</h1><p>Fresh updates.</p></body></html>",
        "From: security@example.test\r\nTo: user@example.test\r\nSubject: Your login code\r\n\r\nUse OTP 739201 to sign in. It expires in 10 minutes.",
        "From: support@example.test\r\nTo: user@example.test\r\nSubject: Re: Welcome aboard\r\nIn-Reply-To: <welcome-1@example.test>\r\n\r\nThanks for joining.",
    ];
    for raw in messages {
        let r = smtp_send(&project, "app@example.test", &["user@example.test"], raw, false);
        assert!(r.iter().any(|(c, _)| *c == 250), "{r:?}");
    }
    for n in 0..20 {
        let raw = format!(
            "From: bulk@example.test\r\nTo: user{n}@example.test\r\nSubject: Bulk message\r\n\r\nBulk body {n}"
        );
        let r = smtp_send(&project, "bulk@example.test", &["user@example.test"], &raw, false);
        assert!(r.iter().any(|(c, _)| *c == 250));
    }
    let page = service.inbox("default", MailInboxQuery::default()).unwrap();
    assert_eq!(page.total, 24);
    assert!(page.conversations < page.total);
    let otp = service
        .inbox(
            "default",
            MailInboxQuery {
                subject: "login code".into(),
                ..Default::default()
            },
        )
        .unwrap();
    assert_eq!(otp.total, 1);
    let detail = service.message("default", otp.messages[0].id, false).unwrap();
    assert!(detail.verification_codes.contains(&"739201".to_string()));
    let plain = service
        .inbox(
            "default",
            MailInboxQuery {
                search: "Welcome! Your account".into(),
                ..Default::default()
            },
        )
        .unwrap();
    assert_eq!(plain.total, 1);
    assert!(!plain.messages[0].has_attachments);
    let stats = service.workspace().unwrap().overview;
    assert_eq!(stats.total_messages, 24);
    assert!(stats.storage_bytes > 0);
    assert!(stats.accepted_attempts >= 24);
}

#[test]
fn all_major_failure_scenarios_and_port_conflicts_report_clearly() {
    let (_dir, service, mut project, _) = start_service();
    project.simulations = vec![
        MailSimulationRule {
            id: "perm".into(),
            kind: MailFailureKind::PermanentRejection,
            enabled: true,
            match_sender: "perm@example.test".into(),
            fail_times: None,
            ..MailSimulationRule {
                id: String::new(),
                kind: MailFailureKind::TemporaryFailure,
                enabled: false,
                match_sender: String::new(),
                match_recipient: String::new(),
                match_subject: String::new(),
                after_messages: 0,
                fail_times: None,
                delay_ms: 0,
            }
        },
        MailSimulationRule {
            id: "rcpt".into(),
            kind: MailFailureKind::RecipientRejection,
            enabled: true,
            match_recipient: "blocked@example.test".into(),
            ..MailSimulationRule {
                id: String::new(),
                kind: MailFailureKind::TemporaryFailure,
                enabled: false,
                match_sender: String::new(),
                match_recipient: String::new(),
                match_subject: String::new(),
                after_messages: 0,
                fail_times: None,
                delay_ms: 0,
            }
        },
        MailSimulationRule {
            id: "size".into(),
            kind: MailFailureKind::MessageSizeRejection,
            enabled: true,
            match_subject: "Huge".into(),
            ..MailSimulationRule {
                id: String::new(),
                kind: MailFailureKind::TemporaryFailure,
                enabled: false,
                match_sender: String::new(),
                match_recipient: String::new(),
                match_subject: String::new(),
                after_messages: 0,
                fail_times: None,
                delay_ms: 0,
            }
        },
        MailSimulationRule {
            id: "selected".into(),
            kind: MailFailureKind::SelectedMessage,
            enabled: true,
            match_subject: "Selected".into(),
            fail_times: Some(1),
            ..MailSimulationRule {
                id: String::new(),
                kind: MailFailureKind::TemporaryFailure,
                enabled: false,
                match_sender: String::new(),
                match_recipient: String::new(),
                match_subject: String::new(),
                after_messages: 0,
                fail_times: None,
                delay_ms: 0,
            }
        },
    ];
    project = service.update_project(project).unwrap().project;
    let base = "From: {from}\r\nTo: {to}\r\nSubject: {subj}\r\n\r\nBody";
    for (from, to, subj, code) in [
        ("perm@example.test", "ok@example.test", "Perm", 554),
        ("ok@example.test", "blocked@example.test", "Blocked", 550),
        ("ok@example.test", "ok@example.test", "Huge", 552),
        ("ok@example.test", "ok@example.test", "Selected", 550),
    ] {
        let raw = base.replace("{from}", from).replace("{to}", to).replace("{subj}", subj);
        let r = smtp_send(&project, from, &[to], &raw, false);
        assert!(r.iter().any(|(c, _)| *c == code), "{subj}: {r:?}");
    }
    let attempts = service.attempts("default", 20).unwrap();
    for code in [554u16, 550, 552] {
        assert!(attempts.iter().any(|a| a.code == code), "missing code {code}");
    }
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let busy = listener.local_addr().unwrap().port();
    project.simulations.clear();
    project.smtp_port = busy;
    project.api_port = free_port();
    service.update_project(project).unwrap();
    let status = service.start_project("default").unwrap();
    assert!(!status.smtp_running);
    assert!(status.smtp_error.as_deref().unwrap_or("").contains("Could not listen"));
    assert!(!status.suggestions.is_empty());
    drop(listener);
    service.stop_all();
}

#[test]
fn deleting_from_one_project_never_touches_another_projects_message_or_attachments() {
    let (_dir, service, project, _) = start_service();
    let other = service
        .new_project("Mobile App".into(), Some("#123456".into()))
        .unwrap();
    let mut other_project = other.project;
    other_project.smtp_port = free_port();
    other_project.api_port = free_port();
    other_project = service.update_project(other_project).unwrap().project;
    let status = service.start_project(&other_project.id).unwrap();
    assert!(status.smtp_running && status.api_running);
    let raw = multipart_raw("Other project");
    let r = smtp_send(
        &other_project,
        "noreply@seda.test",
        &["other@example.test"],
        &raw,
        false,
    );
    assert!(r.iter().any(|(c, _)| *c == 250));
    let page = service.inbox(&other_project.id, MailInboxQuery::default()).unwrap();
    let foreign_id = page.messages[0].id;
    assert_eq!(service.delete_messages(&project.id, &[foreign_id]).unwrap(), 0);
    let still = service.message(&other_project.id, foreign_id, false).unwrap();
    assert_eq!(still.attachments.len(), 2);
    assert!(service
        .inbox(&project.id, MailInboxQuery::default())
        .unwrap()
        .messages
        .is_empty());
    service.stop_all();
}

#[test]
fn rest_api_lists_searches_waits_downloads_and_manages_simulations() {
    let (_dir, service, project, _) = start_service();
    let (status, stats) = http(project.api_port, "GET", "/api/stats");
    assert_eq!(status, 200);
    assert!(!project.smtp_password.is_empty());
    assert!(!stats.contains(&project.smtp_password));
    let raw = multipart_raw("API Verify 112233");
    smtp_send(&project, "noreply@seda.test", &["api@example.test"], &raw, false);
    let mut web = TcpStream::connect(("127.0.0.1", project.api_port)).unwrap();
    write!(
        web,
        "GET /api/messages HTTP/1.1\r\nHost: 127.0.0.1\r\nOrigin: https://untrusted.example\r\nConnection: close\r\n\r\n"
    )
    .unwrap();
    let mut web_reply = String::new();
    let _ = BufReader::new(web).read_to_string(&mut web_reply);
    assert!(web_reply.starts_with("HTTP/1.1 403"), "{web_reply}");
    for headers in [
        "Host: foreign.example",
        "Host: localhost:1",
        "Host: localhost\r\nHost: foreign.example",
        "Host: localhost\r\nOrigin: null",
        "Host: localhost\r\nSec-Fetch-Site: cross-site",
        "X-Test: missing-host",
    ] {
        for request in [
            "GET /api/messages",
            "POST /api/messages/clear",
            "DELETE /api/messages/1",
        ] {
            let mut socket = TcpStream::connect(("127.0.0.1", project.api_port)).unwrap();
            write!(socket, "{request} HTTP/1.1\r\n{headers}\r\n\r\n").unwrap();
            let mut reply = String::new();
            socket.read_to_string(&mut reply).unwrap();
            assert!(
                reply.starts_with("HTTP/1.1 403") && !reply.contains("112233"),
                "{headers}"
            );
        }
    }
    let (status, body) = http(project.api_port, "GET", "/api/messages?search=Verify");
    assert_eq!(status, 200, "{body}");
    let page: serde_json::Value = serde_json::from_str(&body).unwrap();
    assert_eq!(page["total"], 1);
    let id = page["messages"][0]["id"].as_i64().unwrap();
    let (status, body) = http(project.api_port, "GET", &format!("/api/messages/{id}"));
    assert_eq!(status, 200);
    assert!(body.contains("482913"));
    let (status, body) = http(project.api_port, "GET", &format!("/api/messages/{id}/raw"));
    assert_eq!(status, 200);
    assert!(body.contains("recipe") || body.contains("receipt.pdf"));
    let (status, body) = http(project.api_port, "GET", &format!("/api/messages/{id}/attachments/0"));
    assert_eq!(status, 200);
    assert!(body.contains("synthetic test"));
    let (status, body) = http(
        project.api_port,
        "GET",
        "/api/messages/wait?subject=API%20Verify&timeoutMs=2000",
    );
    assert_eq!(status, 200, "{body}");
    let (status, _body) = http(
        project.api_port,
        "GET",
        "/api/messages/wait?subject=missing&timeoutMs=100",
    );
    assert_eq!(status, 404);
    let (status, body) = http(project.api_port, "GET", "/api/messages/missing");
    assert_eq!(status, 400);
    assert!(!body.is_empty());
    let (status, _) = http(project.api_port, "POST", "/api/simulations/disable");
    assert_eq!(status, 200);
    let (status, body) = http(project.api_port, "GET", "/api/messages");
    assert_eq!(status, 200);
    assert!(body.contains("API Verify"));
    let (status, _) = http(project.api_port, "DELETE", &format!("/api/messages/{id}"));
    assert_eq!(status, 200);
    service.stop_all();
}

#[cfg(unix)]
#[test]
fn the_mailbox_and_its_journals_are_private_even_after_upgrade() {
    use std::os::unix::fs::PermissionsExt;
    let dir = tempfile::tempdir().unwrap();
    let db = dir.path().join("email-sandbox.sqlite");
    std::fs::write(&db, b"").unwrap();
    std::fs::set_permissions(&db, std::fs::Permissions::from_mode(0o644)).unwrap();
    let _svc = MailService::new(dir.path(), Arc::new(|_| {})).unwrap();
    assert_eq!(dir.path().metadata().unwrap().permissions().mode() & 0o777, 0o700);
    for f in std::fs::read_dir(dir.path()).unwrap() {
        assert_eq!(f.unwrap().metadata().unwrap().permissions().mode() & 0o777, 0o600);
    }
}
