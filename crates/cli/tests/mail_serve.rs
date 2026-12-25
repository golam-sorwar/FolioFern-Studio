//! Smoke tests for `quirehut-cli mail serve` and race-free checkpoint automation.
use std::io::{BufRead, BufReader, Write};
use std::net::TcpStream;
use std::process::{Command, Stdio};
use std::time::Duration;

#[test]
fn headless_mail_serve_reports_ephemeral_ports_and_supports_checkpoint_wait() {
    let bin = env!("CARGO_BIN_EXE_quirehut-cli");
    let mut child = Command::new(bin)
        .args([
            "mail",
            "serve",
            "--temp",
            "--smtp-port",
            "0",
            "--api-port",
            "0",
            "--json",
        ])
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("spawn quirehut-cli mail serve");

    let mut stdout = BufReader::new(child.stdout.take().unwrap());
    let mut line = String::new();
    stdout.read_line(&mut line).expect("read readiness line");
    let ready: serde_json::Value = serde_json::from_str(&line).expect("valid readiness JSON");
    assert_eq!(ready["ready"], true, "{ready}");
    let smtp_port = ready["smtpPort"].as_u64().unwrap() as u16;
    let api_url = ready["apiAddress"].as_str().unwrap().to_string();
    assert!(smtp_port > 0);

    // Get initial checkpoint via CLI.
    let cp_out = Command::new(bin)
        .args(["mail", "--api", &api_url, "checkpoint"])
        .output()
        .expect("checkpoint");
    assert!(cp_out.status.success(), "{cp_out:?}");
    let after_id = String::from_utf8_lossy(&cp_out.stdout).trim().to_string();

    // Send a synthetic SMTP message with a correlation header.
    let mut s = TcpStream::connect(("127.0.0.1", smtp_port)).unwrap();
    s.set_read_timeout(Some(Duration::from_secs(5))).unwrap();
    let mut r = BufReader::new(s.try_clone().unwrap());
    let mut buf = String::new();
    r.read_line(&mut buf).unwrap();
    s.write_all(
        b"EHLO smoke.test\r\nMAIL FROM:<ci@example.test>\r\nRCPT TO:<runner@example.test>\r\nDATA\r\n\
From: ci@example.test\r\nTo: runner@example.test\r\nSubject: Smoke Run\r\nX-Test-Run: cli-1\r\n\r\n\
Your code is 007412\r\n.\r\nQUIT\r\n",
    )
    .unwrap();
    s.flush().unwrap();
    std::thread::sleep(Duration::from_millis(120));

    // Wait strictly after checkpoint using correlation header.
    let wait_out = Command::new(bin)
        .args([
            "mail",
            "--api",
            &api_url,
            "wait",
            "--after-id",
            &after_id,
            "--envelope-to",
            "runner@example.test",
            "--header",
            "X-Test-Run:cli-1",
            "--timeout-ms",
            "2000",
            "--json",
        ])
        .output()
        .expect("wait");
    assert!(wait_out.status.success(), "{wait_out:?}");
    let waited: serde_json::Value = serde_json::from_slice(&wait_out.stdout).unwrap();
    assert_eq!(waited["verificationCodes"][0], "007412");

    let _ = child.kill();
    let _ = child.wait();
}

#[test]
fn custom_project_ephemeral_ports_timeout_json_overrides_and_no_clobber_work() {
    let bin = env!("CARGO_BIN_EXE_quirehut-cli");
    // F1: custom project with both ports = 0 must choose distinct usable loopback ports.
    let mut custom = Command::new(bin)
        .args([
            "mail",
            "serve",
            "--temp",
            "--project",
            "custom-proj",
            "--smtp-port",
            "0",
            "--api-port",
            "0",
            "--json",
        ])
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("spawn custom-proj");
    let mut c_out = BufReader::new(custom.stdout.take().unwrap());
    let mut line = String::new();
    c_out.read_line(&mut line).expect("read custom ready");
    let ready: serde_json::Value = serde_json::from_str(&line).expect("valid ready JSON");
    assert_eq!(ready["project"], "custom-proj");
    let smtp_port = ready["smtpPort"].as_u64().unwrap() as u16;
    let api_port = ready["apiPort"].as_u64().unwrap() as u16;
    assert!(smtp_port > 0 && api_port > 0 && smtp_port != api_port);
    let api_url = ready["apiAddress"].as_str().unwrap().to_string();

    // F2: wait timeout in --json mode exits non-zero (1) and prints valid JSON.
    let timeout_out = Command::new(bin)
        .args([
            "mail",
            "--api",
            &api_url,
            "wait",
            "--subject",
            "no-match",
            "--timeout-ms",
            "150",
            "--json",
        ])
        .output()
        .expect("wait timeout");
    assert_eq!(timeout_out.status.code(), Some(1), "{timeout_out:?}");
    let tj: serde_json::Value = serde_json::from_slice(&timeout_out.stdout).expect("valid timeout JSON");
    assert_eq!(tj["matched"], false);
    assert_eq!(tj["timeout"], true);

    // Send a message with a known attachment for F5.
    let mut s = TcpStream::connect(("127.0.0.1", smtp_port)).unwrap();
    s.set_read_timeout(Some(Duration::from_secs(5))).unwrap();
    let mut r = BufReader::new(s.try_clone().unwrap());
    let mut buf = String::new();
    r.read_line(&mut buf).unwrap();
    s.write_all(
        b"EHLO f5.test\r\nMAIL FROM:<a@example.test>\r\nRCPT TO:<b@example.test>\r\nDATA\r\n\
From: a@example.test\r\nTo: b@example.test\r\nSubject: Attach\r\nMIME-Version: 1.0\r\n\
Content-Type: multipart/mixed; boundary=\"b\"\r\n\r\n\
--b\r\nContent-Type: text/plain; name=\"hello.txt\"\r\nContent-Disposition: attachment; filename=\"hello.txt\"\r\n\r\n\
NEW-BYTES\r\n--b--\r\n.\r\nQUIT\r\n",
    )
    .unwrap();
    s.flush().unwrap();
    std::thread::sleep(Duration::from_millis(120));

    // F5: refuse overwrite by default, allow with --replace, write cleanly to new file.
    let tmp = tempfile::tempdir().unwrap();
    let sentinel = tmp.path().join("existing.txt");
    std::fs::write(&sentinel, b"ORIGINAL-SENTINEL").unwrap();
    let refuse = Command::new(bin)
        .args([
            "mail",
            "--api",
            &api_url,
            "attachment",
            "1",
            "0",
            "--out",
            sentinel.to_str().unwrap(),
        ])
        .output()
        .expect("attachment refuse");
    assert!(!refuse.status.success(), "{refuse:?}");
    assert_eq!(std::fs::read(&sentinel).unwrap(), b"ORIGINAL-SENTINEL");

    let replace = Command::new(bin)
        .args([
            "mail",
            "--api",
            &api_url,
            "attachment",
            "1",
            "0",
            "--out",
            sentinel.to_str().unwrap(),
            "--replace",
        ])
        .output()
        .expect("attachment replace");
    assert!(replace.status.success(), "{replace:?}");
    assert!(String::from_utf8_lossy(&std::fs::read(&sentinel).unwrap()).contains("NEW-BYTES"));

    let _ = custom.kill();
    let _ = custom.wait();

    // F3: --no-api and host/auth overrides on persistent dir never mutate stored SQLite settings.
    let persist = tempfile::tempdir().unwrap();
    let mut first = Command::new(bin)
        .args([
            "mail",
            "serve",
            "--config-dir",
            persist.path().to_str().unwrap(),
            "--smtp-port",
            "0",
            "--api-port",
            "0",
            "--no-api",
            "--json",
        ])
        .env("QH_TEST_PW", "transient-secret")
        .args(["--auth-user", "temp-user", "--auth-password-env", "QH_TEST_PW"])
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("spawn override run");
    let mut f_out = BufReader::new(first.stdout.take().unwrap());
    let mut fline = String::new();
    f_out.read_line(&mut fline).expect("read override ready");
    let fready: serde_json::Value = serde_json::from_str(&fline).expect("override ready JSON");
    assert_eq!(fready["apiEnabled"], false);
    assert_eq!(fready["apiRunning"], false);
    let _ = first.kill();
    let _ = first.wait();

    let mut check = Command::new(bin)
        .args([
            "mail",
            "serve",
            "--config-dir",
            persist.path().to_str().unwrap(),
            "--smtp-port",
            "0",
            "--api-port",
            "0",
            "--json",
        ])
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("spawn second run");
    let mut ch_out = BufReader::new(check.stdout.take().unwrap());
    let mut chline = String::new();
    ch_out.read_line(&mut chline).expect("read second ready");
    let chready: serde_json::Value = serde_json::from_str(&chline).expect("second ready JSON");
    assert_eq!(chready["apiEnabled"], true, "transient --no-api must not persist");
    assert_eq!(chready["apiRunning"], true);
    let _ = check.kill();
    let _ = check.wait();
}

#[test]
fn startup_timeout_and_offline_loopback_checks_return_json_errors() {
    let bin = env!("CARGO_BIN_EXE_quirehut-cli");
    // Invalid startup timeout values fail with valid JSON and non-zero exit.
    for bad in ["0", "300001"] {
        let out = Command::new(bin)
            .args([
                "mail",
                "serve",
                "--temp",
                "--smtp-port",
                "0",
                "--api-port",
                "0",
                "--startup-timeout-ms",
                bad,
                "--json",
            ])
            .output()
            .expect("invalid timeout run");
        assert!(!out.status.success(), "{bad}: {out:?}");
        let j: serde_json::Value = serde_json::from_slice(&out.stdout).expect("valid JSON error");
        assert_eq!(j["ready"], false);
        assert!(j["error"].as_str().is_some_and(|s| s.contains("startup-timeout-ms")));
    }

    // Non-loopback host overrides are rejected before binding.
    let bad_host = Command::new(bin)
        .args([
            "mail",
            "serve",
            "--temp",
            "--smtp-host",
            "0.0.0.0",
            "--smtp-port",
            "0",
            "--no-api",
            "--json",
        ])
        .output()
        .expect("bad host run");
    assert!(!bad_host.status.success());
    let hj: serde_json::Value = serde_json::from_slice(&bad_host.stdout).expect("valid JSON error");
    assert_eq!(hj["ready"], false);

    // Occupied port returns clean JSON failure without hanging or leaking.
    let occupied = std::net::TcpListener::bind(("127.0.0.1", 0)).unwrap();
    let port = occupied.local_addr().unwrap().port();
    let conflict = Command::new(bin)
        .args([
            "mail",
            "serve",
            "--temp",
            "--smtp-port",
            &port.to_string(),
            "--no-api",
            "--startup-timeout-ms",
            "5000",
            "--json",
        ])
        .output()
        .expect("occupied port run");
    assert!(!conflict.status.success());
    let cj: serde_json::Value = serde_json::from_slice(&conflict.stdout).expect("valid JSON error");
    assert_eq!(cj["ready"], false);
    drop(occupied);

    // Valid startup timeout with disabled API starts and stops gracefully (reusing its port immediately on Unix).
    #[cfg(unix)]
    {
        let mut child = Command::new(bin)
            .args([
                "mail",
                "serve",
                "--temp",
                "--smtp-port",
                "0",
                "--no-api",
                "--startup-timeout-ms",
                "5000",
                "--json",
            ])
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .expect("spawn graceful test");
        let mut out = BufReader::new(child.stdout.take().unwrap());
        let mut line = String::new();
        out.read_line(&mut line).expect("ready line");
        let ready: serde_json::Value = serde_json::from_str(&line).expect("ready JSON");
        let smtp_port = ready["smtpPort"].as_u64().unwrap() as u16;
        assert_eq!(ready["apiRunning"], false);
        let status = Command::new("kill")
            .args(["-TERM", &child.id().to_string()])
            .status()
            .unwrap();
        assert!(status.success());
        let exited = child.wait().unwrap();
        assert!(exited.success(), "expected graceful SIGTERM exit, got {exited}");
        // Immediate bind verifies the port was released during graceful shutdown.
        let rebound = std::net::TcpListener::bind(("127.0.0.1", smtp_port)).expect("smtp port released");
        drop(rebound);
    }
}
