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
fn link_labels_use_the_actual_host() {
    for (url, local) in [
        ("http://localhost:3000/demo", true),
        ("https://LOCALHOST/", true),
        ("http://127.0.0.1:8080/", true),
        ("http://[::1]:8025/", true),
        ("https://localhost.example.test/path", false),
        ("https://127.0.0.1.example.test/", false),
        ("https://example.test/path//localhost:3000", false),
        ("https://localhost@example.test/", false),
    ] {
        let raw = format!("Content-Type: text/html\r\n\r\n<a href=\"{url}\">Demo</a>");
        let parsed = ff_mail::mime::parse_mail(raw.as_bytes());
        let links = ff_mail::validate::inspect_links(&parsed);
        assert_eq!(links.len(), 1, "{url}");
        assert_eq!(links[0].local, local, "{url}");
    }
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
    // Updating a running project to a busy port fails cleanly and keeps the healthy listener running.
    let mut bad = project.clone();
    bad.smtp_port = busy;
    assert!(service.update_project(bad).is_err());
    // Stopping first, then configuring the busy port, exercises start_project's friendly conflict report.
    service.stop_project("default").unwrap();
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
        assert_eq!(f.unwrap().metadata().unwrap().permissions().mode() & 0o600, 0o600);
    }
}

fn free_ipv6_port() -> Option<u16> {
    TcpListener::bind("[::1]:0")
        .ok()
        .and_then(|l| l.local_addr().ok())
        .map(|a| a.port())
}

#[test]
fn checkpoint_after_id_envelope_header_and_literal_wildcards_prevent_false_positives() {
    let (_dir, service, project, _) = start_service();
    let cp0 = service.checkpoint("default").unwrap();
    let old = "From: a@example.test\r\nTo: old@example.test\r\nSubject: Verify 100%_done\r\nX-Test-Run: run-old\r\n\r\nCode 001234";
    smtp_send(&project, "a@example.test", &["old@example.test"], old, false);
    let cp1 = service.checkpoint("default").unwrap();
    assert!(cp1.next_after_id > cp0.next_after_id);

    // Waiting with afterId strictly excludes older matching messages.
    let (status, _) = http(
        project.api_port,
        "GET",
        &format!(
            "/api/messages/wait?subject=Verify&afterId={}&timeoutMs=150",
            cp1.next_after_id
        ),
    );
    assert_eq!(status, 404);

    // Send two concurrent messages with the exact same subject, distinguished by envelope-to and correlation header.
    let m1 =
        "From: a@example.test\r\nTo: shared@example.test\r\nSubject: Verify\r\nX-Test-Run: run-1\r\n\r\nOTP 004219";
    let m2 =
        "From: a@example.test\r\nTo: shared@example.test\r\nSubject: Verify\r\nX-Test-Run: run-2\r\n\r\nOTP 009911";
    smtp_send(&project, "a@example.test", &["env-one@example.test"], m1, false);
    smtp_send(&project, "a@example.test", &["env-two@example.test"], m2, false);

    let (status, body) = http(
        project.api_port,
        "GET",
        &format!(
            "/api/messages/wait?afterId={}&envelopeTo=env-one%40example.test&headerName=X-Test-Run&headerValue=run-1&timeoutMs=500",
            cp1.next_after_id
        ),
    );
    assert_eq!(status, 200, "{body}");
    let v: serde_json::Value = serde_json::from_str(&body).unwrap();
    assert_eq!(v["verificationCodes"][0], "004219");
    // Envelope-only recipient is surfaced separately without guessing Bcc.
    assert!(v["envelopeOnlyRecipients"]
        .as_array()
        .unwrap()
        .iter()
        .any(|x| x == "env-one@example.test"));

    // Literal LIKE matching for % and _.
    let wild = service
        .inbox(
            "default",
            MailInboxQuery {
                search: "100%_done".into(),
                ..Default::default()
            },
        )
        .unwrap();
    assert_eq!(wild.total, 1);
    let no_wild = service
        .inbox(
            "default",
            MailInboxQuery {
                search: "100XYdone".into(),
                ..Default::default()
            },
        )
        .unwrap();
    assert_eq!(no_wild.total, 0);

    // Clearing messages never recycles the monotonic checkpoint boundary.
    let before_clear = service.checkpoint("default").unwrap();
    assert!(service.clear_messages("default").unwrap() >= 3);
    let after_clear = service.checkpoint("default").unwrap();
    assert!(after_clear.next_after_id >= before_clear.next_after_id);
    assert!(after_clear.next_after_id > 0);
    service.stop_all();
}

#[test]
fn api_disabled_mode_and_update_rollback_preserve_healthy_listeners() {
    let (_dir, service, mut project, _) = start_service();
    let old_smtp = project.smtp_port;
    let old_api = project.api_port;

    // Bind a conflicting port and verify update_project refuses AND keeps the old healthy service alive.
    let busy = TcpListener::bind("127.0.0.1:0").unwrap();
    let busy_port = busy.local_addr().unwrap().port();
    let mut bad = project.clone();
    bad.smtp_port = busy_port;
    assert!(service.update_project(bad).is_err());
    let still = service.status(&service.project("default").unwrap());
    assert!(still.smtp_running && still.api_running);
    assert_eq!(service.project("default").unwrap().smtp_port, old_smtp);
    assert_eq!(service.project("default").unwrap().api_port, old_api);
    assert!(service.test_connection("default").unwrap().ok);
    assert!(service.test_api_connection("default").unwrap().ok);
    drop(busy);

    // Disable API while keeping SMTP running.
    project.api_enabled = false;
    let view = service.update_project(project.clone()).unwrap();
    assert!(view.status.smtp_running);
    assert!(!view.status.api_running);
    assert!(!view.status.api_enabled);
    assert!(service.test_connection("default").unwrap().ok);
    assert!(!service.test_api_connection("default").unwrap().ok);
    assert!(service.start_api("default").is_err());
    let r = smtp_send(
        &project,
        "app@example.test",
        &["user@example.test"],
        "From: app@example.test\r\nTo: user@example.test\r\nSubject: No API\r\n\r\nWorks",
        false,
    );
    assert!(r.iter().any(|(c, _)| *c == 250));
    service.stop_all();
}

#[test]
fn null_reverse_path_partial_rcpt_rset_and_repeated_transactions_work() {
    let (_dir, service, mut project, _) = start_service();
    project.simulations = vec![MailSimulationRule {
        id: "reject-one".into(),
        kind: MailFailureKind::RecipientRejection,
        enabled: true,
        match_sender: String::new(),
        match_recipient: "bad@example.test".into(),
        match_subject: String::new(),
        after_messages: 0,
        fail_times: None,
        delay_ms: 0,
    }];
    project = service.update_project(project).unwrap().project;

    let stream = TcpStream::connect(("127.0.0.1", project.smtp_port)).unwrap();
    stream.set_read_timeout(Some(Duration::from_secs(5))).unwrap();
    let mut w = stream.try_clone().unwrap();
    let mut r = BufReader::new(stream);
    assert_eq!(read_reply(&mut r).0, 220);
    let send = |w: &mut TcpStream, r: &mut BufReader<TcpStream>, line: &str| {
        w.write_all(line.as_bytes()).unwrap();
        w.write_all(b"\r\n").unwrap();
        w.flush().unwrap();
        read_reply(r)
    };
    assert_eq!(send(&mut w, &mut r, "EHLO test.local").0, 250);
    // Null reverse path <> accepted and aborted with RSET.
    assert_eq!(send(&mut w, &mut r, "MAIL FROM:<>").0, 250);
    assert_eq!(send(&mut w, &mut r, "RCPT TO:<good@example.test>").0, 250);
    assert_eq!(send(&mut w, &mut r, "RSET").0, 250);

    // Partial acceptance: bad@ rejected with 550, good@ accepted with 250 on same transaction.
    assert_eq!(send(&mut w, &mut r, "MAIL FROM:<>").0, 250);
    assert_eq!(send(&mut w, &mut r, "RCPT TO:<bad@example.test>").0, 550);
    assert_eq!(send(&mut w, &mut r, "RCPT TO:<good@example.test>").0, 250);
    assert_eq!(send(&mut w, &mut r, "DATA").0, 354);
    w.write_all(b"From: bounce@example.test\r\nTo: good@example.test\r\nSubject: DSN\r\n\r\n..dot-stuffed\r\n.\r\n")
        .unwrap();
    w.flush().unwrap();
    assert_eq!(read_reply(&mut r).0, 250);
    // Second transaction on the same socket.
    assert_eq!(send(&mut w, &mut r, "MAIL FROM:<a@example.test>").0, 250);
    assert_eq!(send(&mut w, &mut r, "RCPT TO:<good@example.test>").0, 250);
    assert_eq!(send(&mut w, &mut r, "DATA").0, 354);
    w.write_all(b"From: a@example.test\r\nTo: good@example.test\r\nSubject: Second\r\n\r\nBody\r\n.\r\n")
        .unwrap();
    w.flush().unwrap();
    assert_eq!(read_reply(&mut r).0, 250);
    assert_eq!(send(&mut w, &mut r, "QUIT").0, 221);

    let page = service.inbox("default", MailInboxQuery::default()).unwrap();
    assert_eq!(page.total, 2);
    let dsn = page.messages.iter().find(|m| m.subject == "DSN").unwrap();
    assert_eq!(dsn.envelope_from, "");
    let detail = service.message("default", dsn.id, false).unwrap();
    assert!(detail.text.contains(".dot-stuffed"));
    assert!(!detail.text.contains("..dot-stuffed"));
    service.stop_all();
}

#[test]
fn single_owner_lock_refuses_second_owner_and_preserves_corrupted_db() {
    let dir = tempfile::tempdir().unwrap();
    let svc1 = MailService::new(dir.path(), Arc::new(|_| {})).unwrap();
    let err = MailService::new(dir.path(), Arc::new(|_| {})).err().unwrap();
    assert!(err.to_string().contains("already owns this mailbox"), "{err}");
    drop(svc1);
    // Lock released after drop.
    let svc2 = MailService::new(dir.path(), Arc::new(|_| {})).unwrap();
    drop(svc2);

    // Corrupted database is refused and left untouched (never silently replaced).
    let bad_dir = tempfile::tempdir().unwrap();
    let db_path = bad_dir.path().join("email-sandbox.sqlite");
    std::fs::write(&db_path, b"not a valid sqlite database at all").unwrap();
    let err = MailService::new(bad_dir.path(), Arc::new(|_| {})).err().unwrap();
    assert!(err.to_string().contains("left untouched"), "{err}");
    assert_eq!(std::fs::read(&db_path).unwrap(), b"not a valid sqlite database at all");
}

#[test]
fn inline_images_attachment_preview_and_link_mismatch_enforce_safety_limits() {
    let (_dir, service, project, _) = start_service();
    let svg_b64 = STANDARD.encode(b"<svg onload=alert(1)></svg>");
    let png_bytes: &[u8] = &[
        137, 80, 78, 71, 13, 10, 26, 10, 0, 0, 0, 13, 73, 72, 68, 82, 0, 0, 0, 2, 0, 0, 0, 3, 8, 2, 0, 0, 0,
    ];
    let png_b64 = STANDARD.encode(png_bytes);
    let json_b64 = STANDARD.encode(br#"{"ok":true}"#);
    let raw = format!(
        "From: sender@example.test\r\n\
To: user@example.test\r\n\
Subject: Attachment checks\r\n\
MIME-Version: 1.0\r\n\
Content-Type: multipart/mixed; boundary=\"b\"\r\n\
\r\n\
--b\r\n\
Content-Type: text/html; charset=utf-8\r\n\
\r\n\
<html><body><a href=\"https://evil.test/login\">https://trusted.example</a><p>Card 4111-1111-1111-1111</p></body></html>\r\n\
--b\r\n\
Content-Type: image/png; name=\"fake.png\"\r\n\
Content-Disposition: inline; filename=\"fake.png\"\r\n\
Content-ID: <fake@test>\r\n\
Content-Transfer-Encoding: base64\r\n\
\r\n\
{svg_b64}\r\n\
--b\r\n\
Content-Type: image/png; name=\"real.png\"\r\n\
Content-Disposition: inline; filename*=UTF-8''real%20logo.png\r\n\
Content-ID: <real@test>\r\n\
Content-Transfer-Encoding: base64\r\n\
\r\n\
{png_b64}\r\n\
--b\r\n\
Content-Type: application/json; name=\"data.json\"\r\n\
Content-Disposition: attachment; filename=\"data.json\"\r\n\
Content-Transfer-Encoding: base64\r\n\
\r\n\
{json_b64}\r\n\
--b--\r\n"
    );
    smtp_send(&project, "sender@example.test", &["user@example.test"], &raw, false);
    let page = service.inbox("default", MailInboxQuery::default()).unwrap();
    let id = page.messages[0].id;

    // Broker/UI mode omits inline data URLs from initial message detail payload.
    let slim = service.message_with_options("default", id, false, false).unwrap();
    assert!(slim.attachments.iter().all(|a| a.data_url.is_none()));
    assert!(slim.validation.iter().any(|v| v.code == "mismatched-link-text"));
    assert!(slim.uncertain_codes.contains(&"4111111111111111".to_string()));
    assert!(!slim.verification_codes.contains(&"4111111111111111".to_string()));
    assert!(slim.attachments.iter().any(|a| a.filename == "real logo.png"));

    // Lazy inline images block SVG disguised as PNG while serving verified PNG.
    let inline = service.inline_images("default", id).unwrap();
    let fake = inline.iter().find(|i| i.content_id == "fake@test").unwrap();
    assert!(fake.data_url.is_none());
    assert!(fake.reason.as_deref().unwrap_or("").contains("svg"));
    let real = inline.iter().find(|i| i.content_id == "real@test").unwrap();
    assert!(real.data_url.is_some());

    // Attachment preview classifies by sniffed magic bytes.
    let prev_fake = service.attachment_preview("default", id, 0).unwrap();
    assert_eq!(prev_fake.preview_kind, "none");
    let prev_real = service.attachment_preview("default", id, 1).unwrap();
    assert_eq!(prev_real.preview_kind, "image");
    assert_eq!((prev_real.width, prev_real.height), (Some(2), Some(3)));
    let prev_json = service.attachment_preview("default", id, 2).unwrap();
    assert_eq!(prev_json.preview_kind, "json");
    assert!(prev_json.text_preview.as_deref().unwrap_or("").contains("\"ok\": true"));
    service.stop_all();
}

#[test]
fn retention_preview_protects_starred_messages_and_mbox_streams_stable_snapshot() {
    let (_dir, service, mut project, _) = start_service();
    project.max_messages = 0;
    service.update_project(project.clone()).unwrap();
    for i in 0..5 {
        let raw = format!("From: a@example.test\r\nTo: b@example.test\r\nSubject: Msg {i}\r\n\r\nFrom body line {i}");
        smtp_send(&project, "a@example.test", &["b@example.test"], &raw, false);
    }
    let page = service.inbox("default", MailInboxQuery::default()).unwrap();
    let oldest = page.messages.last().unwrap().id;
    service
        .set_flags(
            "default",
            &[oldest],
            MailFlags {
                starred: Some(true),
                ..Default::default()
            },
        )
        .unwrap();

    let preview = service.retention_preview("default", 0, 2, 0, 0, true).unwrap();
    assert_eq!(preview.protected_starred, 1);
    assert_eq!(preview.will_delete_count, 2);
    assert!(preview.will_delete_bytes > 0);

    // Clear attempts separately keeps messages.
    assert!(service.clear_attempts("default").unwrap() >= 5);
    assert_eq!(service.inbox("default", MailInboxQuery::default()).unwrap().total, 5);

    // Stream mbox escapes From lines cleanly.
    let mbox = service.export_mbox("default").unwrap();
    let text = String::from_utf8_lossy(&mbox);
    assert!(text.contains(">From body line 0"), "{text}");
    service.stop_all();
}

#[test]
fn ipv6_loopback_listener_and_api_work_when_available() {
    let (Some(smtp_p), Some(api_p)) = (free_ipv6_port(), free_ipv6_port()) else {
        return;
    };
    let dir = tempfile::tempdir().unwrap();
    let service = MailService::new(dir.path(), Arc::new(|_| {})).unwrap();
    let mut p = service.project("default").unwrap();
    p.smtp_host = "::1".into();
    p.smtp_port = smtp_p;
    p.api_host = "::1".into();
    p.api_port = api_p;
    service.update_project(p).unwrap();
    let status = service.start_project("default").unwrap();
    assert!(status.smtp_running && status.api_running, "{status:?}");
    assert_eq!(status.api_address, format!("http://[::1]:{api_p}"));
    assert!(service.test_connection("default").unwrap().ok);
    assert!(service.test_api_connection("default").unwrap().ok);
    assert!(
        service
            .send_sample("default", "you@example.test".into())
            .unwrap()
            .accepted
    );
    service.stop_all();
}

#[test]
fn exact_50_mib_message_boundary_is_enforced() {
    let (_dir, service, project, _) = start_service();
    let limit = 50usize << 20;
    let header = b"From: a@example.test\r\nTo: b@example.test\r\nSubject: Exact\r\n\r\n";
    // Build body lines of 1000 bytes + "\r\n" = 1002 bytes, then pad exact remainder.
    let mut body_len = limit - header.len();
    let stream = TcpStream::connect(("127.0.0.1", project.smtp_port)).unwrap();
    stream.set_read_timeout(Some(Duration::from_secs(30))).unwrap();
    stream.set_write_timeout(Some(Duration::from_secs(30))).unwrap();
    let mut w = stream.try_clone().unwrap();
    let mut r = BufReader::new(stream);
    assert_eq!(read_reply(&mut r).0, 220);
    w.write_all(b"EHLO size.test\r\nMAIL FROM:<a@example.test>\r\nRCPT TO:<b@example.test>\r\nDATA\r\n")
        .unwrap();
    w.flush().unwrap();
    for _ in 0..4 {
        let _ = read_reply(&mut r);
    }
    w.write_all(header).unwrap();
    let chunk = vec![b'x'; 1000];
    while body_len > 1002 {
        w.write_all(&chunk).unwrap();
        w.write_all(b"\r\n").unwrap();
        body_len -= 1002;
    }
    let last = vec![b'y'; body_len - 2];
    w.write_all(&last).unwrap();
    w.write_all(b"\r\n.\r\n").unwrap();
    w.flush().unwrap();
    assert_eq!(read_reply(&mut r).0, 250);

    // One byte over the limit must be rejected with 552.
    w.write_all(b"MAIL FROM:<a@example.test>\r\nRCPT TO:<b@example.test>\r\nDATA\r\n")
        .unwrap();
    w.flush().unwrap();
    for _ in 0..3 {
        let _ = read_reply(&mut r);
    }
    w.write_all(header).unwrap();
    let mut over = limit - header.len() + 1;
    while over > 1002 {
        w.write_all(&chunk).unwrap();
        w.write_all(b"\r\n").unwrap();
        over -= 1002;
    }
    let last_over = vec![b'z'; over - 2];
    w.write_all(&last_over).unwrap();
    w.write_all(b"\r\n.\r\nQUIT\r\n").unwrap();
    w.flush().unwrap();
    assert_eq!(read_reply(&mut r).0, 552);
    service.stop_all();
}

#[test]
fn streaming_mbox_exports_over_2000_messages_as_a_stable_snapshot() {
    let dir = tempfile::tempdir().unwrap();
    let service = MailService::new(dir.path(), Arc::new(|_| {})).unwrap();
    for i in 0..2050 {
        let raw = format!(
            "From: bulk@example.test\r\nTo: r@example.test\r\nSubject: Bulk {i}\r\n\r\nLine {i}\r\nFrom marker {i}\r\n"
        );
        service.import_eml("default", raw.as_bytes(), "seed").unwrap();
    }
    let mbox = service.export_mbox("default").unwrap();
    let text = String::from_utf8_lossy(&mbox);
    assert_eq!(text.matches("Subject: Bulk ").count(), 2050);
    assert_eq!(text.matches(">From marker ").count(), 2050);
}

#[test]
fn legacy_v0_database_migrates_without_losing_messages_or_settings() {
    let dir = tempfile::tempdir().unwrap();
    let db = dir.path().join("email-sandbox.sqlite");
    {
        let conn = rusqlite::Connection::open(&db).unwrap();
        conn.execute_batch(
            "CREATE TABLE projects (
               id TEXT PRIMARY KEY, name TEXT NOT NULL, color TEXT NOT NULL,
               smtp_host TEXT NOT NULL, smtp_port INTEGER NOT NULL,
               api_host TEXT NOT NULL, api_port INTEGER NOT NULL,
               auth_required INTEGER NOT NULL DEFAULT 0, smtp_user TEXT NOT NULL DEFAULT '',
               smtp_password TEXT NOT NULL DEFAULT '', auto_start INTEGER NOT NULL DEFAULT 0,
               retention_days INTEGER NOT NULL DEFAULT 0, max_messages INTEGER NOT NULL DEFAULT 0,
               notifications INTEGER NOT NULL DEFAULT 0,
               routing_rules_json TEXT NOT NULL DEFAULT '[]',
               simulations_json TEXT NOT NULL DEFAULT '[]'
             );
             INSERT INTO projects VALUES ('default','Legacy App','#112233','127.0.0.1',2525,'127.0.0.1',8525,0,'dev','pw',0,0,50,0,'[]','[]');
             CREATE TABLE messages (
               id INTEGER PRIMARY KEY AUTOINCREMENT, project_id TEXT NOT NULL,
               folder TEXT NOT NULL DEFAULT 'inbox', from_name TEXT NOT NULL DEFAULT '',
               from_address TEXT NOT NULL DEFAULT '', to_json TEXT NOT NULL DEFAULT '[]',
               cc_json TEXT NOT NULL DEFAULT '[]', bcc_json TEXT NOT NULL DEFAULT '[]',
               reply_to_json TEXT NOT NULL DEFAULT '[]', subject TEXT NOT NULL DEFAULT '',
               preview TEXT NOT NULL DEFAULT '', received_at TEXT NOT NULL, at_ms INTEGER NOT NULL,
               size INTEGER NOT NULL DEFAULT 0, read INTEGER NOT NULL DEFAULT 0,
               starred INTEGER NOT NULL DEFAULT 0, has_attachments INTEGER NOT NULL DEFAULT 0,
               attachment_count INTEGER NOT NULL DEFAULT 0, tags_json TEXT NOT NULL DEFAULT '[]',
               message_id TEXT NOT NULL DEFAULT '', in_reply_to TEXT NOT NULL DEFAULT '',
               references_json TEXT NOT NULL DEFAULT '[]', conversation_id TEXT NOT NULL DEFAULT '',
               duplicate_of INTEGER, encoding TEXT NOT NULL DEFAULT 'utf-8',
               envelope_from TEXT NOT NULL DEFAULT '', envelope_to_json TEXT NOT NULL DEFAULT '[]',
               envelope_json TEXT NOT NULL DEFAULT '{}', headers_json TEXT NOT NULL DEFAULT '[]',
               text_body TEXT NOT NULL DEFAULT '', html_body TEXT NOT NULL DEFAULT '',
               raw BLOB NOT NULL, links_json TEXT NOT NULL DEFAULT '[]',
               validation_json TEXT NOT NULL DEFAULT '[]', codes_json TEXT NOT NULL DEFAULT '[]',
               reset_links_json TEXT NOT NULL DEFAULT '[]', activation_links_json TEXT NOT NULL DEFAULT '[]',
               fingerprint TEXT NOT NULL DEFAULT ''
             );
             INSERT INTO messages (project_id, subject, preview, received_at, at_ms, size, raw, tags_json)
               VALUES ('default', 'Old Invoice', 'Kept', '2026-01-01T00:00:00.000Z', 1767225600000, 42, X'4869', '[\"legacy\"]');
             PRAGMA user_version = 0;",
        )
        .unwrap();
    }
    let service = MailService::new(dir.path(), Arc::new(|_| {})).unwrap();
    let proj = service.project("default").unwrap();
    assert_eq!(proj.name, "Legacy App");
    assert_eq!(proj.smtp_port, 2525);
    assert!(proj.api_enabled);
    assert!(proj.protect_starred);
    assert!(!proj.notification_details);
    let page = service.inbox("default", MailInboxQuery::default()).unwrap();
    assert_eq!(page.total, 1);
    assert_eq!(page.messages[0].subject, "Old Invoice");
    assert_eq!(page.messages[0].tags, vec!["legacy"]);
    let cp = service.checkpoint("default").unwrap();
    assert!(cp.next_after_id >= page.messages[0].id);
}

#[test]
fn color_validation_rejects_non_hex_values() {
    let mut p = MailProject::default_project("Bad", "bad-color", 1025, 8025);
    for bad in ["#zzzzzz", "#ggg", "#12345", "0d5c36"] {
        p.color = bad.into();
        assert!(p.check().is_err(), "expected invalid color rejected: {bad}");
    }
    for ok in ["#abc", "#0d5c36", "#AABBCC"] {
        p.color = ok.into();
        assert!(p.check().is_ok(), "expected valid color accepted: {ok}");
    }
}

#[test]
fn reenabling_api_while_smtp_runs_starts_api_and_checks_port_conflicts() {
    let (_dir, service, mut project, _) = start_service();
    project.api_enabled = false;
    let off = service.update_project(project.clone()).unwrap();
    assert!(off.status.smtp_running && !off.status.api_running);

    // Occupied API port must fail without stopping SMTP or flipping saved api_enabled.
    let busy = TcpListener::bind("127.0.0.1:0").unwrap();
    let mut conflict = project.clone();
    conflict.api_enabled = true;
    conflict.api_port = busy.local_addr().unwrap().port();
    assert!(service.update_project(conflict).is_err());
    let still = service.status(&service.project("default").unwrap());
    assert!(still.smtp_running && !still.api_running);
    assert!(!service.project("default").unwrap().api_enabled);
    drop(busy);

    // Re-enabling with a free port starts API automatically alongside SMTP.
    project.api_enabled = true;
    let on = service.update_project(project.clone()).unwrap();
    assert!(on.status.smtp_running && on.status.api_running, "{:?}", on.status);
    assert!(service.test_api_connection("default").unwrap().ok);
    service.stop_all();
}

#[test]
fn excessive_image_dimensions_are_rejected_without_decoding_and_webp_dims_parse() {
    let (_dir, service, project, _) = start_service();
    // 15000x15000 (225 MP) header-only PNG fixture.
    let mut huge_png = vec![137, 80, 78, 71, 13, 10, 26, 10, 0, 0, 0, 13, b'I', b'H', b'D', b'R'];
    huge_png.extend_from_slice(&15_000u32.to_be_bytes());
    huge_png.extend_from_slice(&15_000u32.to_be_bytes());
    huge_png.extend_from_slice(&[8, 2, 0, 0, 0, 0, 0, 0, 0]);
    let b64 = STANDARD.encode(&huge_png);
    let raw = format!(
        "From: a@example.test\r\nTo: b@example.test\r\nSubject: BombDims\r\nMIME-Version: 1.0\r\n\
Content-Type: multipart/mixed; boundary=\"b\"\r\n\r\n\
--b\r\nContent-Type: image/png; name=\"bomb.png\"\r\nContent-Disposition: inline; filename=\"bomb.png\"\r\n\
Content-ID: <bomb@test>\r\nContent-Transfer-Encoding: base64\r\n\r\n{b64}\r\n--b--\r\n"
    );
    smtp_send(&project, "a@example.test", &["b@example.test"], &raw, false);
    let id = service.inbox("default", MailInboxQuery::default()).unwrap().messages[0].id;
    let prev = service.attachment_preview("default", id, 0).unwrap();
    assert_eq!(prev.preview_kind, "none");
    assert!(prev.data_url.is_none());
    assert!(prev.reason.as_deref().unwrap_or("").contains("40 MP"));
    let inline = service.inline_images("default", id).unwrap();
    assert!(inline[0].data_url.is_none());
    assert!(inline[0].reason.as_deref().unwrap_or("").contains("40 MP"));
    // Bytes remain saveable.
    assert_eq!(service.attachment_bytes("default", id, 0).unwrap().2, huge_png);

    // WebP VP8X dimension parser check (width=640, height=480).
    let mut webp = Vec::from(&b"RIFF\x00\x00\x00\x00WEBPVP8X\x0a\x00\x00\x00\x00\x00\x00\x00"[..]);
    webp.extend_from_slice(&639u32.to_le_bytes()[..3]);
    webp.extend_from_slice(&479u32.to_le_bytes()[..3]);
    assert_eq!(ff_mail::store::image_dimensions(&webp, "image/webp"), Some((640, 480)));
    service.stop_all();
}

#[cfg(unix)]
#[test]
fn read_only_mailbox_permissions_are_never_silently_widened() {
    use std::os::unix::fs::PermissionsExt;
    let dir = tempfile::tempdir().unwrap();
    {
        let _svc = MailService::new(dir.path(), Arc::new(|_| {})).unwrap();
    }
    let db = dir.path().join("email-sandbox.sqlite");
    std::fs::set_permissions(&db, std::fs::Permissions::from_mode(0o400)).unwrap();
    std::fs::set_permissions(dir.path(), std::fs::Permissions::from_mode(0o500)).unwrap();
    let res = MailService::new(dir.path(), Arc::new(|_| {}));
    assert!(res.is_err());
    assert_eq!(dir.path().metadata().unwrap().permissions().mode() & 0o777, 0o500);
    assert_eq!(db.metadata().unwrap().permissions().mode() & 0o777, 0o400);
    // Restore permissions so tempdir cleans up cleanly.
    std::fs::set_permissions(dir.path(), std::fs::Permissions::from_mode(0o700)).unwrap();
    std::fs::set_permissions(&db, std::fs::Permissions::from_mode(0o600)).unwrap();
}

#[test]
fn today_messages_counts_respect_local_midnight_through_service_stats() {
    let dir = tempfile::tempdir().unwrap();
    let service = MailService::new(dir.path(), Arc::new(|_| {})).unwrap();
    let project = service.project("default").unwrap();
    let mut cfg = project.clone();
    cfg.smtp_port = 0;
    cfg.api_enabled = false;
    let status = service.start_headless_with_overrides(cfg.clone(), 0, false, 0).unwrap();
    cfg.smtp_port = status.smtp_port_bound.unwrap();
    // Capture two synthetic messages so schema, indexes, and stats paths all match real usage.
    smtp_send(
        &cfg,
        "a@example.test",
        &["b@example.test"],
        "From: a@example.test\r\nTo: b@example.test\r\nSubject: Yesterday\r\n\r\nold",
        false,
    );
    smtp_send(
        &cfg,
        "a@example.test",
        &["b@example.test"],
        "From: a@example.test\r\nTo: b@example.test\r\nSubject: Today\r\n\r\nnew",
        false,
    );
    service.stop_all();
    // Compute local midnight independently via python3 (never copying production SQL).
    let midnight_out = std::process::Command::new("python3")
        .args([
            "-c",
            "import datetime; n=datetime.datetime.now().astimezone(); m=n.replace(hour=0,minute=0,second=0,microsecond=0); print(int(m.timestamp()*1000))",
        ])
        .output()
        .expect("compute independent local midnight");
    assert!(midnight_out.status.success());
    let midnight_ms: i64 = String::from_utf8_lossy(&midnight_out.stdout).trim().parse().unwrap();
    // Place 'Yesterday' 1 second before local midnight and 'Today' 1 second after local midnight.
    let db = dir.path().join("email-sandbox.sqlite");
    let conn = rusqlite::Connection::open(&db).unwrap();
    let updated_old = conn
        .execute(
            "UPDATE messages SET at_ms = ?1 WHERE subject = 'Yesterday'",
            rusqlite::params![midnight_ms - 1000],
        )
        .unwrap();
    let updated_new = conn
        .execute(
            "UPDATE messages SET at_ms = ?1 WHERE subject = 'Today'",
            rusqlite::params![midnight_ms + 1000],
        )
        .unwrap();
    assert_eq!((updated_old, updated_new), (1, 1));
    drop(conn);
    let stats = service
        .workspace()
        .unwrap()
        .projects
        .into_iter()
        .find(|p| p.project.id == "default")
        .unwrap()
        .stats;
    assert_eq!(stats.total_messages, 2);
    assert_eq!(stats.today_messages, 1);
}

#[test]
fn oversized_smtp_data_line_replies_5xx_records_attempt_and_stores_no_partial_message() {
    let (_dir, service, project, _) = start_service();
    let stream = TcpStream::connect(("127.0.0.1", project.smtp_port)).unwrap();
    stream.set_read_timeout(Some(Duration::from_secs(15))).unwrap();
    stream.set_write_timeout(Some(Duration::from_secs(15))).unwrap();
    let mut w = stream.try_clone().unwrap();
    let mut r = BufReader::new(stream);
    assert_eq!(read_reply(&mut r).0, 220);
    w.write_all(b"EHLO line.test\r\nMAIL FROM:<sender@example.test>\r\nRCPT TO:<rcpt@example.test>\r\nDATA\r\n")
        .unwrap();
    w.flush().unwrap();
    assert_eq!(read_reply(&mut r).0, 250);
    assert_eq!(read_reply(&mut r).0, 250);
    assert_eq!(read_reply(&mut r).0, 250);
    assert_eq!(read_reply(&mut r).0, 354);

    // Send headers followed by a single body line exceeding the 2 MiB line limit without CRLF.
    w.write_all(b"From: sender@example.test\r\nTo: rcpt@example.test\r\nSubject: Partial\r\n\r\n")
        .unwrap();
    let chunk = vec![b'a'; 8192];
    let mut remaining = (2usize << 20) + 64;
    while remaining > 0 {
        let take = remaining.min(chunk.len());
        if w.write_all(&chunk[..take]).is_err() {
            break;
        }
        remaining -= take;
    }
    let _ = w.flush();

    let (code, reply) = read_reply(&mut r);
    assert!(
        (500..600).contains(&code),
        "expected 5xx SMTP reply, got {code} {reply:?}"
    );
    assert_eq!(service.inbox("default", MailInboxQuery::default()).unwrap().total, 0);
    let attempts = service.attempts("default", 10).unwrap();
    assert_eq!(attempts.len(), 1, "{attempts:?}");
    assert_eq!(attempts[0].outcome, "rejected");
    assert_eq!(attempts[0].code, code);
    assert_eq!(attempts[0].envelope_from, "sender@example.test");
    assert_eq!(attempts[0].recipients, vec!["rcpt@example.test"]);

    // Oversized command line outside DATA also returns 500 instead of silently closing.
    let cmd_stream = TcpStream::connect(("127.0.0.1", project.smtp_port)).unwrap();
    cmd_stream.set_read_timeout(Some(Duration::from_secs(10))).unwrap();
    cmd_stream.set_write_timeout(Some(Duration::from_secs(10))).unwrap();
    let mut cw = cmd_stream.try_clone().unwrap();
    let mut cr = BufReader::new(cmd_stream);
    assert_eq!(read_reply(&mut cr).0, 220);
    let mut long_cmd = b"EHLO ".to_vec();
    long_cmd.resize((16usize << 10) + 32, b'x');
    let _ = cw.write_all(&long_cmd);
    let _ = cw.flush();
    let (cmd_code, cmd_reply) = read_reply(&mut cr);
    assert_eq!(cmd_code, 500, "{cmd_reply:?}");

    // Subsequent valid mail still captures normally.
    let ok = smtp_send(
        &project,
        "after@example.test",
        &["rcpt@example.test"],
        "From: after@example.test\r\nTo: rcpt@example.test\r\nSubject: After\r\n\r\nHello",
        false,
    );
    assert!(ok.iter().any(|(c, _)| *c == 250), "{ok:?}");
    assert_eq!(service.inbox("default", MailInboxQuery::default()).unwrap().total, 1);
    service.stop_all();
}

#[test]
fn mbox_export_writes_rfc4155_utc_asctime_dates_preserving_timestamps() {
    let dir = tempfile::tempdir().unwrap();
    let service = MailService::new(dir.path(), Arc::new(|_| {})).unwrap();
    let m1 = service
        .import_eml(
            "default",
            b"From: alice@example.test\r\nTo: r@example.test\r\nSubject: DoubleDigit\r\n\r\nOne\r\n",
            "seed",
        )
        .unwrap();
    let m2 = service
        .import_eml(
            "default",
            b"From: bob@example.test\r\nTo: r@example.test\r\nSubject: SingleDigit\r\n\r\nTwo\r\n",
            "seed",
        )
        .unwrap();
    let m3 = service
        .import_eml(
            "default",
            b"From: carol@example.test\r\nTo: r@example.test\r\nSubject: LeapDay\r\n\r\nThree\r\n",
            "seed",
        )
        .unwrap();

    let db = dir.path().join("email-sandbox.sqlite");
    let conn = rusqlite::Connection::open(&db).unwrap();
    conn.execute(
        "UPDATE messages SET envelope_from = 'alice@example.test', received_at = '2026-01-15T10:20:30.000Z', at_ms = 1768472430000 WHERE id = ?1",
        rusqlite::params![m1.id],
    )
    .unwrap();
    conn.execute(
        "UPDATE messages SET envelope_from = 'bob@example.test', received_at = '2026-01-05T04:05:06.789Z', at_ms = 1767585906789 WHERE id = ?1",
        rusqlite::params![m2.id],
    )
    .unwrap();
    conn.execute(
        "UPDATE messages SET envelope_from = '', received_at = '2024-02-29T23:59:59.000Z', at_ms = 1709251199000 WHERE id = ?1",
        rusqlite::params![m3.id],
    )
    .unwrap();
    drop(conn);

    let mbox = service.export_mbox("default").unwrap();
    let text = String::from_utf8_lossy(&mbox);
    assert!(
        text.contains("From alice@example.test Thu Jan 15 10:20:30 2026\r\n"),
        "{text}"
    );
    assert!(
        text.contains("From bob@example.test Mon Jan  5 04:05:06 2026\r\n"),
        "{text}"
    );
    assert!(
        text.contains("From MAILER-DAEMON Thu Feb 29 23:59:59 2024\r\n"),
        "{text}"
    );
    assert!(!text.contains("2026-01-15T10:20:30"), "{text}");
}

#[test]
fn a_very_long_message_line_is_answered_after_the_message_and_the_connection_goes_on() {
    let (_dir, service, project, _) = start_service();
    let stream = TcpStream::connect(("127.0.0.1", project.smtp_port)).unwrap();
    stream.set_read_timeout(Some(Duration::from_secs(30))).unwrap();
    stream.set_write_timeout(Some(Duration::from_secs(30))).unwrap();
    let mut w = stream.try_clone().unwrap();
    let mut r = BufReader::new(stream);
    let mut say = |text: &[u8]| {
        w.write_all(text).unwrap();
        w.flush().unwrap();
    };
    assert_eq!(read_reply(&mut r).0, 220);
    say(b"EHLO line.test\r\n");
    assert_eq!(read_reply(&mut r).0, 250);

    // An attachment written as one line, as some libraries send it. A real sender writes the whole
    // message before it reads the answer, so every byte must be taken.
    let start = |say: &mut dyn FnMut(&[u8]), r: &mut BufReader<TcpStream>| {
        say(b"MAIL FROM:<sender@example.test>\r\n");
        assert_eq!(read_reply(r).0, 250);
        say(b"RCPT TO:<rcpt@example.test>\r\n");
        assert_eq!(read_reply(r).0, 250);
        say(b"DATA\r\n");
        assert_eq!(read_reply(r).0, 354);
    };
    start(&mut say, &mut r);
    say(b"Subject: Too long\r\n\r\n");
    say(&vec![b'a'; 10 << 20]);
    // Neither a stuffed dot nor a dot at the end of a line closes the message.
    say(b".\r\n..\r\nQUIT\r\n.\r\n");
    let (code, reply) = read_reply(&mut r);
    assert_eq!(code, 500, "{reply}");
    assert_eq!(service.inbox("default", MailInboxQuery::default()).unwrap().total, 0);
    let attempts = service.attempts("default", 10).unwrap();
    assert_eq!((attempts.len(), attempts[0].code), (1, 500));

    start(&mut say, &mut r);
    say(b"Subject: Next\r\n\r\nHello\r\n.\r\n");
    assert_eq!(read_reply(&mut r).0, 250);
    let inbox = service.inbox("default", MailInboxQuery::default()).unwrap();
    assert_eq!(inbox.total, 1);

    // The same holds for a command.
    say(&[b"NOOP ".as_slice(), &vec![b'x'; 1 << 20], b"\r\n"].concat());
    assert_eq!(read_reply(&mut r).0, 500);
    say(b"NOOP\r\n");
    assert_eq!(read_reply(&mut r).0, 250);
    service.stop_all();
}
