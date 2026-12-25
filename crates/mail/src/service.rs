//! Background service lifecycle and high-level operations for the Email Sandbox.
use crate::mime::parse_mail;
use crate::store::{now_ms, NewAttempt, Store};
use crate::*;
use ff_core::{FfError, Result};
use sha2::{Digest, Sha256};
use std::collections::HashMap;
use std::net::{IpAddr, SocketAddr, TcpListener};
use std::path::Path;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::thread::JoinHandle;

#[derive(Debug, Clone)]
pub struct MailEvent {
    pub project_id: String,
    pub kind: String,
}

pub type MailCallback = Arc<dyn Fn(MailEvent) + Send + Sync>;

struct ListenerHandle {
    stop: Arc<AtomicBool>,
    join: JoinHandle<()>,
    port: u16,
}

#[derive(Default)]
struct Runtime {
    smtp: Option<ListenerHandle>,
    api: Option<ListenerHandle>,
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

pub(crate) fn loopback_addr(host: &str, port: u16) -> std::io::Result<SocketAddr> {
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
        // Match the local API client. Trying another address on a port conflict
        // could send credentials to a different application. IPv6 uses ::1.
        return Ok(SocketAddr::from(([127, 0, 0, 1], port)));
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
    Ok(SocketAddr::new(ip, port))
}

fn bind_loopback(host: &str, port: u16) -> std::io::Result<TcpListener> {
    TcpListener::bind(loopback_addr(host, port)?)
}

fn friendly_bind_error(host: &str, port: u16, e: &std::io::Error, what: &str) -> (String, Vec<String>) {
    let msg = format!("Could not listen on {} for {what}: {e}", format_host_port(host, port));
    let mut suggestions = vec![];
    if e.kind() == std::io::ErrorKind::AddrInUse {
        suggestions.push(format!(
            "Port {port} is already in use. Stop the other program or choose another port in Connection setup."
        ));
        suggestions.push("Check that another Email Sandbox project is not using the same port.".into());
    } else if e.kind() == std::io::ErrorKind::PermissionDenied {
        suggestions.push("Ports below 1024 need extra permissions. Choose a port above 1024.".into());
    } else {
        suggestions.push("Use 127.0.0.1 as the host for local capture.".into());
    }
    (msg, suggestions)
}

fn precheck_bind(host: &str, port: u16, what: &str) -> Result<()> {
    bind_loopback(host, port).map(|_| ()).map_err(|e| {
        let (msg, _) = friendly_bind_error(host, port, &e, what);
        FfError::invalid(msg)
    })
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

    pub fn ensure_project(&self, project: &MailProject) -> Result<MailProject> {
        let store = self.store();
        if let Some(existing) = store.project(&project.id)? {
            return Ok(existing);
        }
        let mut created = project.clone();
        ensure_credentials(&mut created);
        store.save_project(&created)?;
        Ok(created)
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
        let previous = self.project(&project.id)?;
        {
            let store = self.store();
            let others = store.projects()?;
            for other in &others {
                if other.id != project.id {
                    if other.smtp_host.eq_ignore_ascii_case(&project.smtp_host) && other.smtp_port == project.smtp_port
                    {
                        return Err(FfError::invalid(format!(
                            "{} already uses SMTP port {}. Choose another port.",
                            other.name, project.smtp_port
                        )));
                    }
                    if project.api_enabled
                        && other.api_enabled
                        && other.api_host.eq_ignore_ascii_case(&project.api_host)
                        && other.api_port == project.api_port
                    {
                        return Err(FfError::invalid(format!(
                            "{} already uses API port {}. Choose another port.",
                            other.name, project.api_port
                        )));
                    }
                }
            }
        }
        let (smtp_was_running, api_was_running) = {
            let runtimes = self.runtimes.lock().unwrap_or_else(|e| e.into_inner());
            runtimes
                .get(&project.id)
                .map(|r| (r.smtp.is_some(), r.api.is_some()))
                .unwrap_or((false, false))
        };
        let smtp_endpoint_changed =
            !previous.smtp_host.eq_ignore_ascii_case(&project.smtp_host) || previous.smtp_port != project.smtp_port;
        let api_endpoint_changed =
            !previous.api_host.eq_ignore_ascii_case(&project.api_host) || previous.api_port != project.api_port;
        let start_api_now = project.api_enabled && (api_was_running || (smtp_was_running && !previous.api_enabled));
        let api_needs_bind_check = project.api_enabled
            && ((api_was_running && api_endpoint_changed) || (smtp_was_running && !previous.api_enabled));
        // Pre-bind changed endpoints before stopping the last healthy listener so a conflict preserves it.
        if smtp_was_running && smtp_endpoint_changed {
            precheck_bind(&project.smtp_host, project.smtp_port, "SMTP capture")?;
        }
        if api_needs_bind_check {
            precheck_bind(&project.api_host, project.api_port, "local API")?;
        }
        {
            let store = self.store();
            store.save_project(&project)?;
            store.cleanup(&project)?;
        }
        if smtp_was_running {
            let _ = self.stop_smtp(&project.id);
            let _ = self.start_smtp(&project.id);
        }
        if start_api_now {
            let _ = self.stop_api(&project.id);
            let _ = self.start_api(&project.id);
        } else if api_was_running && !project.api_enabled {
            let _ = self.stop_api(&project.id);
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

    fn refresh_status(
        &self,
        project: &MailProject,
        smtp_error: Option<String>,
        api_error: Option<String>,
        suggestions: Vec<String>,
    ) -> MailServiceStatus {
        let mut status = MailServiceStatus::stopped(project);
        status.api_enabled = project.api_enabled;
        let runtimes = self.runtimes.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(rt) = runtimes.get(&project.id) {
            if let Some(s) = &rt.smtp {
                status.smtp_running = true;
                status.smtp_port_bound = Some(s.port);
                status.smtp_address = format_host_port(&project.smtp_host, s.port);
            }
            if let Some(a) = &rt.api {
                status.api_running = true;
                status.api_port_bound = Some(a.port);
                status.api_address = format_api_url(&project.api_host, a.port);
            }
        }
        drop(runtimes);
        status.smtp_error = smtp_error;
        status.api_error = api_error;
        status.suggestions = suggestions;
        self.statuses
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .insert(project.id.clone(), status.clone());
        status
    }

    fn start_smtp_on_port(self: &Arc<Self>, id: &str, port: u16) -> Result<MailServiceStatus> {
        let project = self.project(id)?;
        if !is_loopback_host(&project.smtp_host) {
            return Err(FfError::invalid(
                "only loopback hosts (127.0.0.1, ::1, or localhost) are allowed",
            ));
        }
        if self
            .runtimes
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .get(id)
            .is_some_and(|r| r.smtp.is_some())
        {
            return Ok(self.status(&project));
        }
        let prev = self.status(&project);
        match bind_loopback(&project.smtp_host, port) {
            Ok(listener) => {
                let bound_port = listener.local_addr().map(|a| a.port()).unwrap_or(port);
                let stop = Arc::new(AtomicBool::new(false));
                let svc = self.clone();
                let p = project.clone();
                let flag = stop.clone();
                let join = std::thread::spawn(move || smtp::serve(listener, svc, p, flag));
                self.runtimes
                    .lock()
                    .unwrap_or_else(|e| e.into_inner())
                    .entry(id.to_string())
                    .or_default()
                    .smtp = Some(ListenerHandle {
                    stop,
                    join,
                    port: bound_port,
                });
                let sugs = if prev.api_error.is_some() {
                    prev.suggestions
                } else {
                    vec![]
                };
                let status = self.refresh_status(&project, None, prev.api_error, sugs);
                self.emit(id, "status");
                Ok(status)
            }
            Err(e) => {
                let (msg, mut sug) = friendly_bind_error(&project.smtp_host, port, &e, "SMTP capture");
                if prev.api_error.is_some() {
                    sug.extend(prev.suggestions);
                }
                let status = self.refresh_status(&project, Some(msg), prev.api_error, sug);
                self.emit(id, "status");
                Ok(status)
            }
        }
    }

    fn start_api_on_port(self: &Arc<Self>, id: &str, port: u16) -> Result<MailServiceStatus> {
        let project = self.project(id)?;
        if !project.api_enabled {
            return Ok(self.status(&project));
        }
        if !is_loopback_host(&project.api_host) {
            return Err(FfError::invalid(
                "only loopback hosts (127.0.0.1, ::1, or localhost) are allowed",
            ));
        }
        if self
            .runtimes
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .get(id)
            .is_some_and(|r| r.api.is_some())
        {
            return Ok(self.status(&project));
        }
        let prev = self.status(&project);
        match bind_loopback(&project.api_host, port) {
            Ok(listener) => {
                let bound_port = listener.local_addr().map(|a| a.port()).unwrap_or(port);
                let stop = Arc::new(AtomicBool::new(false));
                let svc = self.clone();
                let p = project.clone();
                let flag = stop.clone();
                let join = std::thread::spawn(move || api::serve(listener, svc, p, flag));
                self.runtimes
                    .lock()
                    .unwrap_or_else(|e| e.into_inner())
                    .entry(id.to_string())
                    .or_default()
                    .api = Some(ListenerHandle {
                    stop,
                    join,
                    port: bound_port,
                });
                let sugs = if prev.smtp_error.is_some() {
                    prev.suggestions
                } else {
                    vec![]
                };
                let status = self.refresh_status(&project, prev.smtp_error, None, sugs);
                self.emit(id, "status");
                Ok(status)
            }
            Err(e) => {
                let (msg, mut sug) = friendly_bind_error(&project.api_host, port, &e, "local API");
                if prev.smtp_error.is_some() {
                    sug.extend(prev.suggestions);
                }
                let status = self.refresh_status(&project, prev.smtp_error, Some(msg), sug);
                self.emit(id, "status");
                Ok(status)
            }
        }
    }

    pub fn start_smtp(self: &Arc<Self>, id: &str) -> Result<MailServiceStatus> {
        let project = self.project(id)?;
        let _ = self.store().cleanup(&project);
        self.start_smtp_on_port(id, project.smtp_port)
    }

    pub fn start_api(self: &Arc<Self>, id: &str) -> Result<MailServiceStatus> {
        let project = self.project(id)?;
        if !project.api_enabled {
            return Err(FfError::invalid(
                "The local API is disabled for this project. Enable it in Connection setup first.",
            ));
        }
        self.start_api_on_port(id, project.api_port)
    }

    pub fn stop_smtp(&self, id: &str) -> Result<MailServiceStatus> {
        let project = self.project(id)?;
        let handle = {
            let mut runtimes = self.runtimes.lock().unwrap_or_else(|e| e.into_inner());
            let taken = runtimes.get_mut(id).and_then(|r| r.smtp.take());
            if runtimes.get(id).is_some_and(|r| r.smtp.is_none() && r.api.is_none()) {
                runtimes.remove(id);
            }
            taken
        };
        if let Some(h) = handle {
            h.stop.store(true, Ordering::Relaxed);
            let _ = h.join.join();
        }
        let prev = self.status(&project);
        let sugs = if prev.api_error.is_some() {
            prev.suggestions
        } else {
            vec![]
        };
        let status = self.refresh_status(&project, None, prev.api_error, sugs);
        self.emit(id, "status");
        Ok(status)
    }

    pub fn stop_api(&self, id: &str) -> Result<MailServiceStatus> {
        let project = self.project(id)?;
        let handle = {
            let mut runtimes = self.runtimes.lock().unwrap_or_else(|e| e.into_inner());
            let taken = runtimes.get_mut(id).and_then(|r| r.api.take());
            if runtimes.get(id).is_some_and(|r| r.smtp.is_none() && r.api.is_none()) {
                runtimes.remove(id);
            }
            taken
        };
        if let Some(h) = handle {
            h.stop.store(true, Ordering::Relaxed);
            let _ = h.join.join();
        }
        let prev = self.status(&project);
        let sugs = if prev.smtp_error.is_some() {
            prev.suggestions
        } else {
            vec![]
        };
        let status = self.refresh_status(&project, prev.smtp_error, None, sugs);
        self.emit(id, "status");
        Ok(status)
    }

    pub fn start_project(self: &Arc<Self>, id: &str) -> Result<MailServiceStatus> {
        let project = self.project(id)?;
        if !is_loopback_host(&project.smtp_host) || (project.api_enabled && !is_loopback_host(&project.api_host)) {
            return Err(FfError::invalid(
                "only loopback hosts (127.0.0.1, ::1, or localhost) are allowed",
            ));
        }
        let _ = self.store().cleanup(&project);
        let _ = self.start_smtp_on_port(id, project.smtp_port)?;
        if project.api_enabled {
            self.start_api_on_port(id, project.api_port)
        } else {
            let prev = self.status(&project);
            Ok(self.refresh_status(&project, prev.smtp_error, None, prev.suggestions))
        }
    }

    /// Start listeners for headless CLI mode with process-only overrides (never mutates stored settings).
    pub fn start_headless_with_overrides(
        self: &Arc<Self>,
        project_override: MailProject,
        smtp_port: u16,
        api_enabled: bool,
        api_port: u16,
    ) -> Result<MailServiceStatus> {
        let id = project_override.id.clone();
        let stored = self.project(&id)?;
        let _ = self.store().cleanup(&stored);
        if !is_loopback_host(&project_override.smtp_host)
            || (api_enabled && !is_loopback_host(&project_override.api_host))
        {
            return Err(FfError::invalid(
                "only loopback hosts (127.0.0.1, ::1, or localhost) are allowed",
            ));
        }
        let prev = self.status(&project_override);
        let status = match bind_loopback(&project_override.smtp_host, smtp_port) {
            Ok(listener) => {
                let bound_port = listener.local_addr().map(|a| a.port()).unwrap_or(smtp_port);
                let stop = Arc::new(AtomicBool::new(false));
                let svc = self.clone();
                let p = project_override.clone();
                let flag = stop.clone();
                let join = std::thread::spawn(move || smtp::serve(listener, svc, p, flag));
                self.runtimes
                    .lock()
                    .unwrap_or_else(|e| e.into_inner())
                    .entry(id.clone())
                    .or_default()
                    .smtp = Some(ListenerHandle {
                    stop,
                    join,
                    port: bound_port,
                });
                let sugs = if prev.api_error.is_some() {
                    prev.suggestions
                } else {
                    vec![]
                };
                let status = self.refresh_status(&project_override, None, prev.api_error, sugs);
                self.emit(&id, "status");
                status
            }
            Err(e) => {
                let (msg, mut sug) = friendly_bind_error(&project_override.smtp_host, smtp_port, &e, "SMTP capture");
                if prev.api_error.is_some() {
                    sug.extend(prev.suggestions);
                }
                let status = self.refresh_status(&project_override, Some(msg), prev.api_error, sug);
                self.emit(&id, "status");
                status
            }
        };
        if !status.smtp_running || !api_enabled {
            return Ok(status);
        }
        let prev = status;
        match bind_loopback(&project_override.api_host, api_port) {
            Ok(listener) => {
                let bound_port = listener.local_addr().map(|a| a.port()).unwrap_or(api_port);
                let stop = Arc::new(AtomicBool::new(false));
                let svc = self.clone();
                let p = project_override.clone();
                let flag = stop.clone();
                let join = std::thread::spawn(move || api::serve(listener, svc, p, flag));
                self.runtimes
                    .lock()
                    .unwrap_or_else(|e| e.into_inner())
                    .entry(id.clone())
                    .or_default()
                    .api = Some(ListenerHandle {
                    stop,
                    join,
                    port: bound_port,
                });
                let sugs = if prev.smtp_error.is_some() {
                    prev.suggestions
                } else {
                    vec![]
                };
                let status = self.refresh_status(&project_override, prev.smtp_error, None, sugs);
                self.emit(&id, "status");
                Ok(status)
            }
            Err(e) => {
                let (msg, mut sug) = friendly_bind_error(&project_override.api_host, api_port, &e, "local API");
                if prev.smtp_error.is_some() {
                    sug.extend(prev.suggestions);
                }
                let status = self.refresh_status(&project_override, prev.smtp_error, Some(msg), sug);
                self.emit(&id, "status");
                Ok(status)
            }
        }
    }

    /// Start listeners for headless CLI mode, permitting port 0 for OS-assigned ephemeral loopback ports.
    pub fn start_headless(
        self: &Arc<Self>,
        id: &str,
        smtp_port: u16,
        api_enabled: bool,
        api_port: u16,
    ) -> Result<MailServiceStatus> {
        let mut project = self.project(id)?;
        project.api_enabled = api_enabled;
        self.start_headless_with_overrides(project, smtp_port, api_enabled, api_port)
    }

    pub fn stop_project(&self, id: &str) -> Result<MailServiceStatus> {
        let project = self.project(id)?;
        let runtime = self.runtimes.lock().unwrap_or_else(|e| e.into_inner()).remove(id);
        if let Some(runtime) = runtime {
            if let Some(s) = &runtime.smtp {
                s.stop.store(true, Ordering::Relaxed);
            }
            if let Some(a) = &runtime.api {
                a.stop.store(true, Ordering::Relaxed);
            }
            if let Some(s) = runtime.smtp {
                let _ = s.join.join();
            }
            if let Some(a) = runtime.api {
                let _ = a.join.join();
            }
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

    pub fn test_api_connection(&self, id: &str) -> Result<MailTestResult> {
        let project = self.project(id)?;
        let status = self.status(&project);
        if !project.api_enabled {
            return Ok(MailTestResult {
                ok: false,
                message: "The local API is disabled for this project.".into(),
                steps: vec!["Enable the local API in Connection setup to test it.".into()],
            });
        }
        if !status.api_running {
            return Ok(MailTestResult {
                ok: false,
                message: "The local API is stopped. Start the API listener first.".into(),
                steps: vec!["API listener is not running".into()],
            });
        }
        api::test_connection(&project, status.api_port_bound)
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
        let mut p = project;
        if let Some(port) = status.smtp_port_bound {
            p.smtp_port = port;
        }
        smtp::test_connection(&p)
    }

    pub fn send_sample(&self, id: &str, to: String) -> Result<MailSendResult> {
        let project = self.project(id)?;
        let status = self.status(&project);
        if !status.smtp_running {
            return Ok(MailSendResult {
                accepted: false,
                message: "The SMTP capture service is stopped. Start this project first.".into(),
                simulation_affected: false,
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
                simulation_affected: false,
            });
        }
        let mut p = project;
        if let Some(port) = status.smtp_port_bound {
            p.smtp_port = port;
        }
        smtp::send_sample(&p, &to)
    }

    pub fn checkpoint(&self, project_id: &str) -> Result<MailCheckpoint> {
        self.project(project_id)?;
        self.store().checkpoint(project_id)
    }

    pub fn clear_attempts(&self, project_id: &str) -> Result<u32> {
        self.project(project_id)?;
        let n = self.store().clear_attempts(project_id)?;
        self.emit(project_id, "attempt");
        Ok(n)
    }

    pub fn retention_preview(
        &self,
        project_id: &str,
        retention_days: u32,
        max_messages: u32,
        max_bytes: u64,
        max_attempts: u32,
        protect_starred: bool,
    ) -> Result<MailRetentionPreview> {
        self.project(project_id)?;
        self.store().retention_preview(
            project_id,
            retention_days,
            max_messages,
            max_bytes,
            max_attempts,
            protect_starred,
        )
    }

    pub fn inbox(&self, project_id: &str, query: MailInboxQuery) -> Result<MailInboxPage> {
        let project = self.project(project_id)?;
        let _ = self.store().cleanup(&project);
        self.store().list_messages(project_id, &query)
    }

    pub fn message(&self, project_id: &str, id: i64, mark_read: bool) -> Result<MailMessageDetail> {
        self.message_with_options(project_id, id, mark_read, true)
    }

    pub fn message_with_options(
        &self,
        project_id: &str,
        id: i64,
        mark_read: bool,
        include_inline_data: bool,
    ) -> Result<MailMessageDetail> {
        self.project(project_id)?;
        let detail = self
            .store()
            .message_with_options(project_id, id, mark_read, include_inline_data)?;
        if mark_read {
            self.emit(project_id, "flags");
        }
        Ok(detail)
    }

    pub fn inline_images(&self, project_id: &str, id: i64) -> Result<Vec<MailInlineImage>> {
        self.project(project_id)?;
        self.store().inline_images(project_id, id)
    }

    pub fn attachment_preview(&self, project_id: &str, id: i64, index: u32) -> Result<MailAttachmentPreview> {
        self.project(project_id)?;
        self.store().attachment_preview(project_id, id, index)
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
        self.project(project_id)?;
        let mut out = Vec::new();
        self.store().export_mbox_to_writer(project_id, &mut out)?;
        Ok(out)
    }

    pub fn export_mbox_to_path(&self, project_id: &str, path: &Path) -> Result<u32> {
        self.project(project_id)?;
        let file = std::fs::File::create(path)?;
        let mut writer = std::io::BufWriter::new(file);
        self.store().export_mbox_to_writer(project_id, &mut writer)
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
