//! Background service lifecycle and high-level operations for the Email Sandbox.
use crate::mime::parse_mail;
use crate::store::{now_ms, NewAttempt, Store};
use crate::*;
use ff_core::{FfError, Result};
use sha2::{Digest, Sha256};
use std::collections::HashMap;
use std::net::{IpAddr, SocketAddr, TcpListener, ToSocketAddrs};
use std::path::Path;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::thread::JoinHandle;
use std::time::Duration;

#[derive(Debug, Clone)]
pub struct MailEvent {
    pub project_id: String,
    pub kind: String,
}

pub type MailCallback = Arc<dyn Fn(MailEvent) + Send + Sync>;

struct Runtime {
    stop: Arc<AtomicBool>,
    smtp: JoinHandle<()>,
    api: JoinHandle<()>,
}

pub struct MailService {
    store: Mutex<Store>,
    callback: MailCallback,
    runtimes: Mutex<HashMap<String, Runtime>>,
    statuses: Mutex<HashMap<String, MailServiceStatus>>,
    counter: AtomicU64,
}

fn random_value(seed: &str) -> String {
    let mut h = Sha256::new();
    h.update(seed.as_bytes());
    h.update(format!("{}-{}", now_ms(), std::process::id()).as_bytes());
    h.finalize().iter().take(8).map(|b| format!("{b:02x}")).collect()
}

fn ensure_credentials(project: &mut MailProject) -> bool {
    let mut changed = false;
    if project.smtp_user.trim().is_empty() {
        let suffix: String = random_value(&format!("{}-user", project.id)).chars().take(6).collect();
        project.smtp_user = format!("dev-{suffix}");
        changed = true;
    }
    if project.smtp_password.is_empty() {
        project.smtp_password = random_value(&format!("{}-password", project.id));
        changed = true;
    }
    changed
}

fn bind_loopback(host: &str, port: u16) -> std::io::Result<TcpListener> {
    if !is_loopback_host(host) {
        return Err(std::io::Error::new(
            std::io::ErrorKind::InvalidInput,
            "only loopback hosts (127.0.0.1, ::1, or localhost) are allowed",
        ));
    }
    let trimmed = host.trim();
    let bare = trimmed
        .strip_prefix('[')
        .and_then(|s| s.strip_suffix(']'))
        .unwrap_or(trimmed);
    if bare.eq_ignore_ascii_case("localhost") {
        let mut last_err = None;
        if let Ok(addrs) = ("localhost", port).to_socket_addrs() {
            for addr in addrs.filter(|a| a.ip().is_loopback()) {
                match TcpListener::bind(addr) {
                    Ok(listener) => return Ok(listener),
                    Err(e) => last_err = Some(e),
                }
            }
        }
        return match last_err {
            Some(e) => Err(e),
            None => TcpListener::bind(SocketAddr::from(([127, 0, 0, 1], port))),
        };
    }
    let ip: IpAddr = bare.parse().map_err(|_| {
        std::io::Error::new(
            std::io::ErrorKind::InvalidInput,
            "only loopback hosts (127.0.0.1, ::1, or localhost) are allowed",
        )
    })?;
    if !ip.is_loopback() {
        return Err(std::io::Error::new(
            std::io::ErrorKind::InvalidInput,
            "only loopback hosts (127.0.0.1, ::1, or localhost) are allowed",
        ));
    }
    TcpListener::bind((ip, port))
}

fn friendly_bind_error(host: &str, port: u16, e: &std::io::Error, what: &str) -> (String, Vec<String>) {
    let msg = format!("Could not listen on {host}:{port} for {what}: {e}");
    let mut suggestions = vec![];
    if e.kind() == std::io::ErrorKind::AddrInUse {
        suggestions.push(format!(
            "Port {port} is already in use. Stop the other program or choose another port in Connection settings."
        ));
        suggestions.push("Check that another Email Sandbox project is not using the same port.".into());
    } else if e.kind() == std::io::ErrorKind::PermissionDenied {
        suggestions.push("Ports below 1024 need extra permissions. Choose a port above 1024.".into());
    } else {
        suggestions.push("Use 127.0.0.1 as the host for local capture.".into());
    }
    (msg, suggestions)
}

impl MailService {
    pub fn new(dir: &Path, callback: MailCallback) -> Result<Arc<Self>> {
        let store = Store::open(dir)?;
        if store.projects()?.is_empty() {
            let p = MailProject::default_project("Default Project", "default", 1025, 8025);
            store.save_project(&p)?;
        }
        for mut project in store.projects()? {
            if ensure_credentials(&mut project) {
                store.save_project(&project)?;
            }
            let _ = store.cleanup(&project);
        }
        Ok(Arc::new(Self {
            store: Mutex::new(store),
            callback,
            runtimes: Mutex::new(HashMap::new()),
            statuses: Mutex::new(HashMap::new()),
            counter: AtomicU64::new(1),
        }))
    }

    pub(crate) fn store(&self) -> std::sync::MutexGuard<'_, Store> {
        self.store.lock().unwrap_or_else(|e| e.into_inner())
    }

    fn emit(&self, project: &str, kind: &str) {
        (self.callback)(MailEvent {
            project_id: project.to_string(),
            kind: kind.to_string(),
        });
    }

    pub fn project(&self, id: &str) -> Result<MailProject> {
        self.store()
            .project(id)?
            .ok_or_else(|| FfError::invalid("that email sandbox project no longer exists"))
    }

    pub fn projects(&self) -> Result<Vec<MailProject>> {
        self.store().projects()
    }

    pub fn statuses(&self) -> HashMap<String, MailServiceStatus> {
        self.statuses.lock().unwrap_or_else(|e| e.into_inner()).clone()
    }

    pub fn status(&self, project: &MailProject) -> MailServiceStatus {
        self.statuses()
            .get(&project.id)
            .cloned()
            .unwrap_or_else(|| MailServiceStatus::stopped(project))
    }

    pub fn workspace(&self) -> Result<MailWorkspace> {
        let projects = self.projects()?;
        let statuses = self.statuses();
        let store = self.store();
        let mut views = vec![];
        let mut overview = MailOverview {
            total_messages: 0,
            today_messages: 0,
            active_projects: 0,
            accepted_attempts: 0,
            rejected_attempts: 0,
            duplicates: 0,
            storage_bytes: store.storage_bytes(),
            recent_attempts: store.recent_attempts(30)?,
            errors: vec![],
        };
        for project in projects {
            let status = statuses
                .get(&project.id)
                .cloned()
                .unwrap_or_else(|| MailServiceStatus::stopped(&project));
            let stats = store.stats(&project)?;
            overview.total_messages += stats.total_messages;
            overview.today_messages += stats.today_messages;
            overview.accepted_attempts += stats.accepted_attempts;
            overview.rejected_attempts += stats.rejected_attempts;
            overview.duplicates += stats.duplicates;
            if status.smtp_running {
                overview.active_projects += 1;
            }
            if let Some(e) = &status.smtp_error {
                overview.errors.push(format!("{}: {e}", project.name));
            }
            if let Some(e) = &status.api_error {
                overview.errors.push(format!("{} API: {e}", project.name));
            }
            views.push(MailProjectView { project, status, stats });
        }
        Ok(MailWorkspace {
            projects: views,
            overview,
        })
    }

    pub fn new_project(&self, name: String, color: Option<String>) -> Result<MailProjectView> {
        let name = if name.trim().is_empty() {
            "New Project".into()
        } else {
            name.trim().to_string()
        };
        let store = self.store();
        let (smtp, api) = store.next_ports();
        let n = self.counter.fetch_add(1, Ordering::Relaxed);
        let stamp = now_ms();
        let mut h = Sha256::new();
        h.update(format!("{name}-{stamp}-{n}").as_bytes());
        let id = format!("{:x}", h.finalize())[..10].to_string();
        let mut project = MailProject::default_project(&name, &id, smtp, api);
        project.color = color.filter(|c| c.starts_with('#')).unwrap_or_else(|| "#0d5c36".into());
        ensure_credentials(&mut project);
        store.save_project(&project)?;
        let stats = store.stats(&project)?;
        let status = MailServiceStatus::stopped(&project);
        drop(store);
        self.emit(&project.id, "projects");
        Ok(MailProjectView { project, status, stats })
    }

    pub fn update_project(self: &Arc<Self>, mut project: MailProject) -> Result<MailProjectView> {
        if !project.auth_required {
            ensure_credentials(&mut project);
        }
        project.check()?;
        {
            let store = self.store();
            let others = store.projects()?;
            if !others.iter().any(|p| p.id == project.id) {
                return Err(FfError::invalid("that email sandbox project no longer exists"));
            }
            for other in &others {
                if other.id != project.id {
                    if other.smtp_host.eq_ignore_ascii_case(&project.smtp_host) && other.smtp_port == project.smtp_port
                    {
                        return Err(FfError::invalid(format!(
                            "{} already uses SMTP port {}. Choose another port.",
                            other.name, project.smtp_port
                        )));
                    }
                    if other.api_host.eq_ignore_ascii_case(&project.api_host) && other.api_port == project.api_port {
                        return Err(FfError::invalid(format!(
                            "{} already uses API port {}. Choose another port.",
                            other.name, project.api_port
                        )));
                    }
                }
            }
            store.save_project(&project)?;
            store.cleanup(&project)?;
        }
        let was_running = self
            .runtimes
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .contains_key(&project.id);
        if was_running {
            let _ = self.stop_project(&project.id);
            let _ = self.start_project(&project.id);
        }
        let store = self.store();
        let stats = store.stats(&project)?;
        drop(store);
        let status = self.status(&project);
        self.emit(&project.id, "projects");
        Ok(MailProjectView { project, status, stats })
    }

    pub fn delete_project(&self, id: &str) -> Result<()> {
        let project = self.project(id)?;
        if self.runtimes.lock().unwrap_or_else(|e| e.into_inner()).contains_key(id) {
            self.stop_project(id)?;
        }
        self.store().delete_project(id)?;
        self.statuses.lock().unwrap_or_else(|e| e.into_inner()).remove(id);
        self.emit(&project.id, "projects");
        Ok(())
    }

    pub fn disable_simulations(self: &Arc<Self>, id: &str) -> Result<MailProjectView> {
        let mut project = self.project(id)?;
        for rule in &mut project.simulations {
            rule.enabled = false;
        }
        self.update_project(project)
    }

    pub fn start_project(self: &Arc<Self>, id: &str) -> Result<MailServiceStatus> {
        let project = self.project(id)?;
        if !is_loopback_host(&project.smtp_host) || !is_loopback_host(&project.api_host) {
            return Err(FfError::invalid(
                "only loopback hosts (127.0.0.1, ::1, or localhost) are allowed",
            ));
        }
        let _ = self.store().cleanup(&project);
        if self.runtimes.lock().unwrap_or_else(|e| e.into_inner()).contains_key(id) {
            return Ok(self.status(&project));
        }
        let mut status = MailServiceStatus::stopped(&project);
        let smtp_bind = bind_loopback(&project.smtp_host, project.smtp_port);
        let api_bind = bind_loopback(&project.api_host, project.api_port);
        let mut handles: Vec<(&str, JoinHandle<()>)> = vec![];
        let stop = Arc::new(AtomicBool::new(false));
        match smtp_bind {
            Ok(listener) => {
                status.smtp_running = true;
                let svc = self.clone();
                let p = project.clone();
                let flag = stop.clone();
                handles.push((
                    "smtp",
                    std::thread::spawn(move || {
                        smtp::serve(listener, svc, p, flag);
                    }),
                ));
            }
            Err(e) => {
                let (msg, sug) = friendly_bind_error(&project.smtp_host, project.smtp_port, &e, "SMTP capture");
                status.smtp_error = Some(msg);
                status.suggestions.extend(sug);
            }
        }
        match api_bind {
            Ok(listener) => {
                status.api_running = true;
                let svc = self.clone();
                let p = project.clone();
                let flag = stop.clone();
                handles.push((
                    "api",
                    std::thread::spawn(move || {
                        api::serve(listener, svc, p, flag);
                    }),
                ));
            }
            Err(e) => {
                let (msg, sug) = friendly_bind_error(&project.api_host, project.api_port, &e, "local API");
                status.api_error = Some(msg);
                status.suggestions.extend(sug);
            }
        }
        if status.smtp_running && status.api_running {
            let smtp = handles.remove(0).1;
            let api = handles.remove(0).1;
            self.runtimes
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .insert(id.to_string(), Runtime { stop, smtp, api });
        } else if status.smtp_running || status.api_running {
            // Keep the part that started, so stopping still works, but report the other failure.
            if handles.len() == 1 {
                let only = handles.remove(0).1;
                let other = std::thread::spawn(|| {});
                let (smtp, api) = if status.smtp_running {
                    (only, other)
                } else {
                    (other, only)
                };
                self.runtimes
                    .lock()
                    .unwrap_or_else(|e| e.into_inner())
                    .insert(id.to_string(), Runtime { stop, smtp, api });
            }
        } else {
            stop.store(true, Ordering::Relaxed);
        }
        self.statuses
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .insert(id.to_string(), status.clone());
        self.emit(id, "status");
        Ok(status)
    }

    pub fn stop_project(&self, id: &str) -> Result<MailServiceStatus> {
        let project = self.project(id)?;
        let runtime = self.runtimes.lock().unwrap_or_else(|e| e.into_inner()).remove(id);
        if let Some(runtime) = runtime {
            runtime.stop.store(true, Ordering::Relaxed);
            let host = if project.smtp_host == "0.0.0.0" || project.smtp_host == "::" {
                "127.0.0.1".to_string()
            } else {
                project.smtp_host.clone()
            };
            let _ = std::net::TcpStream::connect_timeout(
                &format!("{host}:{}", project.smtp_port)
                    .parse()
                    .unwrap_or_else(|_| std::net::SocketAddr::from(([127, 0, 0, 1], project.smtp_port))),
                Duration::from_millis(60),
            );
            let _ = runtime.smtp.join();
            let _ = runtime.api.join();
        }
        let status = MailServiceStatus::stopped(&project);
        self.statuses
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .insert(id.to_string(), status.clone());
        self.emit(id, "status");
        Ok(status)
    }

    pub fn start_auto(self: &Arc<Self>) {
        let projects = self.projects().unwrap_or_default();
        for p in projects {
            if p.auto_start {
                let _ = self.start_project(&p.id);
            }
        }
    }

    pub fn stop_all(&self) {
        let ids: Vec<String> = self
            .runtimes
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .keys()
            .cloned()
            .collect();
        for id in ids {
            let _ = self.stop_project(&id);
        }
    }

    pub fn test_connection(&self, id: &str) -> Result<MailTestResult> {
        let project = self.project(id)?;
        let status = self.status(&project);
        if !status.smtp_running {
            return Ok(MailTestResult {
                ok: false,
                message: "The SMTP capture service is stopped. Start this project first.".into(),
                steps: vec!["SMTP listener is not running".into()],
            });
        }
        smtp::test_connection(&project)
    }

    pub fn send_sample(&self, id: &str, to: String) -> Result<MailSendResult> {
        let project = self.project(id)?;
        let status = self.status(&project);
        if !status.smtp_running {
            return Ok(MailSendResult {
                accepted: false,
                message: "The SMTP capture service is stopped. Start this project first.".into(),
            });
        }
        let cleaned: String = to
            .chars()
            .filter(|c| !c.is_control() && *c != '<' && *c != '>')
            .collect();
        let to = if cleaned.trim().is_empty() {
            "you@example.test".to_string()
        } else {
            cleaned.trim().to_string()
        };
        if !to.contains('@') || to.contains(char::is_whitespace) {
            return Ok(MailSendResult {
                accepted: false,
                message: "Enter a valid sample recipient address.".into(),
            });
        }
        smtp::send_sample(&project, &to)
    }

    pub fn inbox(&self, project_id: &str, query: MailInboxQuery) -> Result<MailInboxPage> {
        let project = self.project(project_id)?;
        let _ = self.store().cleanup(&project);
        self.store().list_messages(project_id, &query)
    }

    pub fn message(&self, project_id: &str, id: i64, mark_read: bool) -> Result<MailMessageDetail> {
        self.project(project_id)?;
        let detail = self.store().message(project_id, id, mark_read)?;
        if mark_read {
            self.emit(project_id, "flags");
        }
        Ok(detail)
    }

    pub fn set_flags(&self, project_id: &str, ids: &[i64], flags: MailFlags) -> Result<()> {
        self.project(project_id)?;
        self.store().set_flags(project_id, ids, &flags)?;
        self.emit(project_id, "flags");
        Ok(())
    }

    pub fn delete_messages(&self, project_id: &str, ids: &[i64]) -> Result<u32> {
        self.project(project_id)?;
        let n = self.store().delete_messages(project_id, ids)?;
        self.emit(project_id, "messages");
        Ok(n)
    }

    pub fn clear_messages(&self, project_id: &str) -> Result<u32> {
        self.project(project_id)?;
        let n = self.store().clear_messages(project_id)?;
        self.emit(project_id, "messages");
        Ok(n)
    }

    pub fn attempts(&self, project_id: &str, limit: u32) -> Result<Vec<MailAttempt>> {
        self.project(project_id)?;
        self.store().attempts(project_id, limit)
    }

    pub fn raw_bytes(&self, project_id: &str, id: i64) -> Result<Vec<u8>> {
        self.project(project_id)?;
        self.store().raw_bytes(project_id, id)
    }

    pub fn attachment_bytes(&self, project_id: &str, id: i64, index: u32) -> Result<(String, String, Vec<u8>)> {
        self.project(project_id)?;
        self.store().attachment_bytes(project_id, id, index)
    }

    pub fn export_mbox(&self, project_id: &str) -> Result<Vec<u8>> {
        let project = self.project(project_id)?;
        let mut messages = vec![];
        let mut offset = 0u32;
        loop {
            let page = self.store().list_messages(
                &project.id,
                &MailInboxQuery {
                    limit: 2000,
                    offset,
                    ..Default::default()
                },
            )?;
            let got = page.messages.len();
            messages.extend(page.messages);
            if got < 2000 {
                break;
            }
            offset += 2000;
        }
        let mut out = Vec::new();
        for m in messages {
            let raw = self.store().raw_bytes(&project.id, m.id)?;
            out.extend_from_slice(b"From ");
            out.extend_from_slice(m.envelope_from.as_bytes());
            out.extend_from_slice(b" ");
            out.extend_from_slice(m.received_at.as_bytes());
            out.extend_from_slice(b"\r\n");
            for line in raw.split_inclusive(|b| *b == b'\n') {
                if line.starts_with(b"From ") {
                    out.push(b'>');
                }
                out.extend_from_slice(line);
            }
            if !raw.ends_with(b"\n") {
                out.extend_from_slice(b"\r\n");
            }
            out.extend_from_slice(b"\r\n");
        }
        Ok(out)
    }

    pub fn import_eml(&self, project_id: &str, raw: &[u8], source: &str) -> Result<MailMessage> {
        let project = self.project(project_id)?;
        if raw.len() > 50 << 20 {
            return Err(FfError::invalid("the message is larger than 50 MB"));
        }
        let parsed = parse_mail(raw);
        let envelope = MailEnvelope {
            helo: source.into(),
            from: parsed.from_address.clone(),
            to: parsed.to.clone(),
            remote_addr: source.into(),
            auth_user: source.into(),
            received_at: crate::store::iso_ms(now_ms()),
            tls: false,
        };
        let parsed2 = parsed.clone();
        let (msg, _) = {
            let store = self.store();
            let out = store.store_message(&project, &parsed, raw, &envelope)?;
            let _ = store.insert_attempt(
                &project.id,
                &NewAttempt {
                    from: &envelope.from,
                    to: &envelope.to,
                    subject: &parsed2.subject,
                    outcome: "accepted",
                    code: 250,
                    reason: "Imported message",
                    rule_id: None,
                    message_id: Some(out.0.id),
                    size: raw.len() as u64,
                },
            );
            out
        };
        self.emit(&project.id, "message");
        self.emit(&project.id, "attempt");
        Ok(msg)
    }

    pub fn compare_messages(&self, project_id: &str, left: i64, right: i64) -> Result<MailComparison> {
        let a = self.store().message(project_id, left, false)?;
        let b = self.store().message(project_id, right, false)?;
        let cap = |s: &str| -> String {
            if s.chars().count() > 20_000 {
                format!("{}…", s.chars().take(20_000).collect::<String>())
            } else {
                s.to_string()
            }
        };
        let mut differences = vec![];
        let mut add = |field: &str, l: &str, r: &str| {
            differences.push(MailDifference {
                field: field.into(),
                left: cap(l),
                right: cap(r),
                changed: l != r,
            });
        };
        add("Subject", &a.message.subject, &b.message.subject);
        add("From", &a.message.from_address, &b.message.from_address);
        add("To", &a.message.to.join(", "), &b.message.to.join(", "));
        add("Cc", &a.message.cc.join(", "), &b.message.cc.join(", "));
        add(
            "Reply-To",
            &a.message.reply_to.join(", "),
            &b.message.reply_to.join(", "),
        );
        add("Plain text", &a.text, &b.text);
        add("HTML", &a.html, &b.html);
        add(
            "Attachments",
            &a.attachments
                .iter()
                .map(|x| format!("{} ({})", x.filename, x.size))
                .collect::<Vec<_>>()
                .join(", "),
            &b.attachments
                .iter()
                .map(|x| format!("{} ({})", x.filename, x.size))
                .collect::<Vec<_>>()
                .join(", "),
        );
        Ok(MailComparison {
            left,
            right,
            differences,
        })
    }

    /// Called by the SMTP listener after accepting a message.
    pub(crate) fn capture(
        &self,
        project: &MailProject,
        raw: &[u8],
        parsed: &mime::ParsedMail,
        envelope: &MailEnvelope,
    ) -> Result<MailMessage> {
        let store = self.store();
        let (msg, _) = store.store_message(project, parsed, raw, envelope)?;
        let _ = store.insert_attempt(
            &project.id,
            &NewAttempt {
                from: &envelope.from,
                to: &envelope.to,
                subject: &parsed.subject,
                outcome: "accepted",
                code: 250,
                reason: "Message captured",
                rule_id: None,
                message_id: Some(msg.id),
                size: raw.len() as u64,
            },
        );
        drop(store);
        self.emit(&project.id, "message");
        self.emit(&project.id, "attempt");
        Ok(msg)
    }

    pub(crate) fn attempt(&self, project: &MailProject, attempt: NewAttempt<'_>) {
        let _ = self.store().insert_attempt(&project.id, &attempt);
        self.emit(&project.id, "attempt");
    }

    pub(crate) fn attempt_hits(&self, project: &str, rule: &str) -> u32 {
        self.store().attempts_with_rule(project, rule).unwrap_or(0)
    }

    pub(crate) fn recent_attempt_count(&self, project: &str, seconds: i64) -> u32 {
        self.store()
            .attempts_since(project, now_ms() - seconds * 1000)
            .unwrap_or(0)
    }

    pub(crate) fn total_attempts(&self, project: &str) -> u32 {
        self.store().all_attempts_since_stats(project).map(|x| x.0).unwrap_or(0)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bind_loopback_rejects_non_loopback_hosts_and_accepts_loopback() {
        for bad in ["0.0.0.0", "::", "192.168.1.5", "example.com"] {
            assert!(bind_loopback(bad, 0).is_err(), "should refuse to bind {bad}");
        }
        let listener = bind_loopback("127.0.0.1", 0).expect("127.0.0.1 bind");
        assert!(listener.local_addr().unwrap().ip().is_loopback());
        let local_listener = bind_loopback("localhost", 0).expect("localhost bind");
        assert!(local_listener.local_addr().unwrap().ip().is_loopback());
    }
}
