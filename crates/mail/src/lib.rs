//! Local Email Sandbox: loopback SMTP capture, SQLite history, inspection and REST API.
pub mod api;
pub mod mime;
pub mod service;
pub mod smtp;
pub mod store;
pub mod validate;

pub use service::{MailEvent, MailService};
pub use store::Store;

use ff_core::{FfError, Result};
use serde::{Deserialize, Serialize};
use ts_rs::TS;

fn invalid(s: impl Into<String>) -> FfError {
    FfError::invalid(s)
}

/// Whether `host` is strictly a loopback host (`localhost`, `127.0.0.1`, `::1`, or any loopback IP).
pub fn is_loopback_host(host: &str) -> bool {
    let trimmed = host.trim();
    if trimmed.is_empty() || trimmed.len() > 120 || trimmed.chars().any(char::is_control) {
        return false;
    }
    if trimmed.eq_ignore_ascii_case("localhost") {
        return true;
    }
    let bare = trimmed
        .strip_prefix('[')
        .and_then(|s| s.strip_suffix(']'))
        .unwrap_or(trimmed);
    bare.parse::<std::net::IpAddr>().is_ok_and(|ip| ip.is_loopback())
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct MailRoutingRule {
    pub id: String,
    #[serde(default)]
    pub match_recipient: String,
    #[serde(default)]
    pub match_subject: String,
    #[serde(default)]
    pub tag: String,
    #[serde(default)]
    pub folder: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub enum MailFailureKind {
    TemporaryFailure,
    PermanentRejection,
    RecipientRejection,
    AuthenticationFailure,
    SlowResponse,
    ConnectionInterruption,
    MessageSizeRejection,
    RateLimit,
    SelectedMessage,
    RetryThenSuccess,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export, optional_fields)]
pub struct MailSimulationRule {
    pub id: String,
    pub kind: MailFailureKind,
    #[serde(default)]
    pub enabled: bool,
    #[serde(default)]
    pub match_sender: String,
    #[serde(default)]
    pub match_recipient: String,
    #[serde(default)]
    pub match_subject: String,
    #[serde(default)]
    pub after_messages: u32,
    #[serde(default)]
    pub fail_times: Option<u32>,
    #[serde(default)]
    pub delay_ms: u32,
}

fn default_true() -> bool {
    true
}

/// Format an HTTP base URL for a loopback API host and port, bracketing IPv6 literals.
pub fn format_api_url(host: &str, port: u16) -> String {
    let trimmed = host.trim();
    let bare = trimmed
        .strip_prefix('[')
        .and_then(|s| s.strip_suffix(']'))
        .unwrap_or(trimmed);
    if bare.contains(':') {
        format!("http://[{bare}]:{port}")
    } else {
        format!("http://{bare}:{port}")
    }
}

/// Format a host:port display string, bracketing IPv6 literals.
pub fn format_host_port(host: &str, port: u16) -> String {
    let trimmed = host.trim();
    let bare = trimmed
        .strip_prefix('[')
        .and_then(|s| s.strip_suffix(']'))
        .unwrap_or(trimmed);
    if bare.contains(':') {
        format!("[{bare}]:{port}")
    } else {
        format!("{bare}:{port}")
    }
}

/// Redact likely secrets, tokens, OTP-like secrets, and reset URLs from short log/activity text.
pub fn redact_sensitive(input: &str) -> String {
    use regex::Regex;
    use std::sync::OnceLock;
    static RULES: OnceLock<Vec<(Regex, &'static str)>> = OnceLock::new();
    let rules = RULES.get_or_init(|| {
        vec![
            (
                Regex::new(r"(?i)(https?://[^\s?]+)\?[^\s]*(?:token|code|key|sig|password|secret|otp)=[^\s&]*")
                    .expect("valid regex"),
                "$1?[redacted]",
            ),
            (
                Regex::new(r"(?i)\b((?:password|passwd|pwd|api[_-]?key|secret[_-]?key|access[_-]?token)\s*[:=]\s*)\S+")
                    .expect("valid regex"),
                "$1[redacted]",
            ),
            (
                Regex::new(r"(?i)\b(bearer\s+)[A-Za-z0-9._~+/=-]{8,}").expect("valid regex"),
                "$1[redacted]",
            ),
            (
                Regex::new(r"\bsk_(?:live|test)_[A-Za-z0-9]{8,}").expect("valid regex"),
                "[redacted-key]",
            ),
        ]
    });
    let mut out = input.to_string();
    for (re, rep) in rules {
        out = re.replace_all(&out, *rep).into_owned();
    }
    out
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct MailProject {
    pub id: String,
    pub name: String,
    pub color: String,
    pub smtp_host: String,
    pub smtp_port: u16,
    pub api_host: String,
    pub api_port: u16,
    #[serde(default = "default_true")]
    pub api_enabled: bool,
    pub auth_required: bool,
    pub smtp_user: String,
    pub smtp_password: String,
    pub auto_start: bool,
    // 0 keeps messages until they are deleted.
    pub retention_days: u32,
    // 0 keeps every message.
    pub max_messages: u32,
    // 0 keeps every message regardless of total bytes.
    #[serde(default)]
    pub max_bytes: u64,
    // 0 keeps all attempt history.
    #[serde(default)]
    pub max_attempts: u32,
    // When true, automatic retention skips starred messages.
    #[serde(default = "default_true")]
    pub protect_starred: bool,
    pub notifications: bool,
    // When false (default), notifications hide sender, subject, links and codes.
    #[serde(default)]
    pub notification_details: bool,
    #[serde(default)]
    pub routing_rules: Vec<MailRoutingRule>,
    #[serde(default)]
    pub simulations: Vec<MailSimulationRule>,
}

impl MailProject {
    pub fn default_project(name: &str, id: &str, smtp_port: u16, api_port: u16) -> Self {
        Self {
            id: id.into(),
            name: name.into(),
            color: "#0d5c36".into(),
            smtp_host: "127.0.0.1".into(),
            smtp_port,
            api_host: "127.0.0.1".into(),
            api_port,
            api_enabled: true,
            auth_required: false,
            smtp_user: "dev".into(),
            smtp_password: String::new(),
            auto_start: false,
            retention_days: 0,
            max_messages: 0,
            max_bytes: 0,
            max_attempts: 0,
            protect_starred: true,
            notifications: false,
            notification_details: false,
            routing_rules: vec![],
            simulations: vec![],
        }
    }
    pub fn check(&self) -> Result<()> {
        let name = self.name.trim();
        if name.is_empty() || self.name.len() > 80 || self.name.chars().any(char::is_control) {
            return Err(invalid("enter a project name up to 80 characters"));
        }
        if self.id.is_empty()
            || self.id.len() > 64
            || !self
                .id
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
        {
            return Err(invalid("invalid project id"));
        }
        if !self.color.starts_with('#')
            || (self.color.len() != 4 && self.color.len() != 7)
            || !self.color[1..].bytes().all(|b| b.is_ascii_hexdigit())
        {
            return Err(invalid("choose a six-digit hex colour such as #0d5c36"));
        }
        let short = |s: &str| s.len() <= 120 && !s.chars().any(char::is_control);
        if !is_loopback_host(&self.smtp_host) || (self.api_enabled && !is_loopback_host(&self.api_host)) {
            return Err(invalid(
                "only loopback hosts (127.0.0.1, ::1, or localhost) are allowed",
            ));
        }
        if !self.api_enabled && !self.api_host.trim().is_empty() && !is_loopback_host(&self.api_host) {
            return Err(invalid(
                "only loopback hosts (127.0.0.1, ::1, or localhost) are allowed",
            ));
        }
        if self.smtp_port == 0 {
            return Err(invalid("choose an SMTP port between 1 and 65535"));
        }
        if self.api_enabled && (self.api_port == 0 || self.smtp_port == self.api_port) {
            return Err(invalid("choose different ports above 0 for SMTP and the local API"));
        }
        if self.smtp_user.len() > 120
            || self.smtp_password.len() > 200
            || self.smtp_user.chars().any(char::is_control)
            || self.smtp_password.chars().any(char::is_control)
        {
            return Err(invalid("the SMTP credentials are invalid or too long"));
        }
        if self.auth_required && (self.smtp_user.trim().is_empty() || self.smtp_password.is_empty()) {
            return Err(invalid(
                "enter an SMTP username and password, or turn off authentication",
            ));
        }
        if self.retention_days > 3650
            || self.max_messages > 1_000_000
            || self.max_bytes > (100u64 << 30)
            || self.max_attempts > 1_000_000
        {
            return Err(invalid("choose a smaller retention limit"));
        }
        if self.routing_rules.len() > 100 || self.simulations.len() > 100 {
            return Err(invalid("too many rules"));
        }
        for r in &self.simulations {
            if r.delay_ms > 60_000 || r.after_messages > 1_000_000 || r.fail_times.is_some_and(|n| n > 1_000_000) {
                return Err(invalid("simulation limits are too large"));
            }
            if !short(&r.match_sender) || !short(&r.match_recipient) || !short(&r.match_subject) {
                return Err(invalid("simulation match values are too long"));
            }
        }
        for r in &self.routing_rules {
            if !short(&r.match_recipient) || !short(&r.match_subject) || !short(&r.tag) || !short(&r.folder) {
                return Err(invalid("routing rule values are too long"));
            }
        }
        Ok(())
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct MailServiceStatus {
    pub project_id: String,
    pub smtp_running: bool,
    pub api_running: bool,
    #[serde(default = "default_true")]
    pub api_enabled: bool,
    pub smtp_address: String,
    pub api_address: String,
    #[serde(default)]
    pub smtp_port_bound: Option<u16>,
    #[serde(default)]
    pub api_port_bound: Option<u16>,
    pub smtp_error: Option<String>,
    pub api_error: Option<String>,
    pub suggestions: Vec<String>,
}

impl MailServiceStatus {
    pub fn stopped(project: &MailProject) -> Self {
        Self {
            project_id: project.id.clone(),
            smtp_running: false,
            api_running: false,
            api_enabled: project.api_enabled,
            smtp_address: format_host_port(&project.smtp_host, project.smtp_port),
            api_address: if project.api_enabled {
                format_api_url(&project.api_host, project.api_port)
            } else {
                String::new()
            },
            smtp_port_bound: None,
            api_port_bound: None,
            smtp_error: None,
            api_error: None,
            suggestions: vec![],
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct MailTestResult {
    pub ok: bool,
    pub message: String,
    pub steps: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct MailSendResult {
    pub accepted: bool,
    pub message: String,
    #[serde(default)]
    pub simulation_affected: bool,
}

#[derive(Debug, Clone, Default)]
pub struct MailFlags {
    pub read: Option<bool>,
    pub starred: Option<bool>,
    pub folder: Option<String>,
    pub add_tag: Option<String>,
    pub remove_tag: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct MailMessage {
    pub id: i64,
    pub project_id: String,
    pub folder: String,
    pub from_name: String,
    pub from_address: String,
    pub to: Vec<String>,
    pub cc: Vec<String>,
    pub bcc: Vec<String>,
    pub reply_to: Vec<String>,
    pub subject: String,
    pub preview: String,
    pub received_at: String,
    pub at_ms: i64,
    pub size: u64,
    pub read: bool,
    pub starred: bool,
    pub has_attachments: bool,
    pub attachment_count: u32,
    pub tags: Vec<String>,
    pub message_id: String,
    pub in_reply_to: String,
    pub conversation_id: String,
    pub duplicate_of: Option<i64>,
    pub encoding: String,
    pub envelope_from: String,
    pub envelope_to: Vec<String>,
    pub validation_count: u32,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct MailHeader {
    pub name: String,
    pub value: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export, optional_fields)]
pub struct MailAttachment {
    pub index: u32,
    pub filename: String,
    pub content_type: String,
    pub size: u64,
    pub content_id: String,
    pub inline: bool,
    pub data_url: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct MailLink {
    pub url: String,
    pub text: String,
    pub kind: String,
    pub context: String,
    pub secure: bool,
    pub local: bool,
    pub valid: bool,
    pub note: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct MailEnvelope {
    pub helo: String,
    pub from: String,
    pub to: Vec<String>,
    pub remote_addr: String,
    pub auth_user: String,
    pub received_at: String,
    pub tls: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct MailValidation {
    pub code: String,
    pub severity: String,
    pub title: String,
    pub next: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct MailMessageDetail {
    pub message: MailMessage,
    pub text: String,
    pub html: String,
    pub raw: String,
    pub headers: Vec<MailHeader>,
    pub attachments: Vec<MailAttachment>,
    pub links: Vec<MailLink>,
    pub envelope: MailEnvelope,
    #[serde(default)]
    pub envelope_only_recipients: Vec<String>,
    pub validation: Vec<MailValidation>,
    pub verification_codes: Vec<String>,
    #[serde(default)]
    pub uncertain_codes: Vec<String>,
    pub reset_links: Vec<String>,
    pub activation_links: Vec<String>,
    #[serde(default)]
    pub parse_warnings: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase", default)]
#[ts(export, optional_fields)]
pub struct MailInboxQuery {
    pub folder: String,
    pub search: String,
    pub tag: String,
    pub unread_only: bool,
    pub starred_only: bool,
    pub has_attachments: bool,
    pub duplicates_only: bool,
    pub from: String,
    pub subject: String,
    pub after_id: Option<i64>,
    pub envelope_to: String,
    pub header_name: String,
    pub header_value: String,
    pub limit: u32,
    pub offset: u32,
}

impl Default for MailInboxQuery {
    fn default() -> Self {
        Self {
            folder: String::new(),
            search: String::new(),
            tag: String::new(),
            unread_only: false,
            starred_only: false,
            has_attachments: false,
            duplicates_only: false,
            from: String::new(),
            subject: String::new(),
            after_id: None,
            envelope_to: String::new(),
            header_name: String::new(),
            header_value: String::new(),
            limit: 200,
            offset: 0,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct MailFolderCount {
    pub name: String,
    pub count: u32,
    pub unread: u32,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct MailTagCount {
    pub name: String,
    pub count: u32,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct MailInboxPage {
    pub messages: Vec<MailMessage>,
    pub total: u32,
    pub folders: Vec<MailFolderCount>,
    pub tags: Vec<MailTagCount>,
    pub conversations: u32,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct MailAttempt {
    pub id: i64,
    pub project_id: String,
    pub at: String,
    pub at_ms: i64,
    pub envelope_from: String,
    pub recipients: Vec<String>,
    pub subject: String,
    pub outcome: String,
    pub code: u16,
    pub reason: String,
    pub rule_id: Option<String>,
    pub message_id: Option<i64>,
    pub size: u64,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct MailCheckpoint {
    pub project_id: String,
    pub last_id: i64,
    pub next_after_id: i64,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct MailRetentionPreview {
    pub will_delete_count: u32,
    pub will_delete_bytes: u64,
    pub protected_starred: u32,
    pub will_trim_attempts: u32,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct MailImportResult {
    pub imported: u32,
    pub skipped: u32,
    pub failed: u32,
    pub details: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export, optional_fields)]
pub struct MailSimulationStat {
    pub id: String,
    pub stage: String,
    pub matched_count: u32,
    pub remaining_failures: Option<u32>,
    pub valid: bool,
    pub warning: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export, optional_fields)]
pub struct MailAttachmentPreview {
    pub index: u32,
    pub filename: String,
    pub content_type: String,
    pub detected_type: String,
    pub size: u64,
    pub inline: bool,
    // "image" | "text" | "json" | "csv" | "pdf" | "none"
    pub preview_kind: String,
    pub data_url: Option<String>,
    pub text_preview: Option<String>,
    pub width: Option<u32>,
    pub height: Option<u32>,
    pub truncated: bool,
    pub reason: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export, optional_fields)]
pub struct MailInlineImage {
    pub index: u32,
    pub content_id: String,
    pub content_type: String,
    pub detected_type: String,
    pub size: u64,
    pub data_url: Option<String>,
    pub reason: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct MailStats {
    pub total_messages: u32,
    pub today_messages: u32,
    pub unread: u32,
    pub duplicates: u32,
    pub accepted_attempts: u32,
    pub rejected_attempts: u32,
    pub storage_bytes: u64,
    pub message_bytes: u64,
    pub attachment_bytes: u64,
    pub processing_errors: u32,
    #[serde(default)]
    pub attempt_count: u32,
    #[serde(default)]
    pub last_captured_at: Option<String>,
    #[serde(default)]
    pub active_simulations: u32,
    #[serde(default)]
    pub simulation_stats: Vec<MailSimulationStat>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct MailProjectView {
    pub project: MailProject,
    pub status: MailServiceStatus,
    pub stats: MailStats,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct MailOverview {
    pub total_messages: u32,
    pub today_messages: u32,
    pub active_projects: u32,
    pub accepted_attempts: u32,
    pub rejected_attempts: u32,
    pub duplicates: u32,
    pub storage_bytes: u64,
    pub recent_attempts: Vec<MailAttempt>,
    pub errors: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct MailWorkspace {
    pub projects: Vec<MailProjectView>,
    pub overview: MailOverview,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct MailDifference {
    pub field: String,
    pub left: String,
    pub right: String,
    pub changed: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct MailComparison {
    pub left: i64,
    pub right: i64,
    pub differences: Vec<MailDifference>,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn loopback_hosts_are_accepted_and_non_loopback_hosts_are_rejected() {
        for ok in ["127.0.0.1", "127.0.0.2", "::1", "[::1]", "localhost", "LOCALHOST"] {
            assert!(is_loopback_host(ok), "expected loopback host to be accepted: {ok}");
            let mut p = MailProject::default_project("Test", "test-1", 1025, 8025);
            p.smtp_host = ok.into();
            p.api_host = ok.into();
            assert!(p.check().is_ok(), "project check should accept {ok}");
        }

        for bad in [
            "0.0.0.0",
            "::",
            "[::]",
            "192.168.1.10",
            "10.0.0.5",
            "172.16.0.1",
            "example.com",
            "mail.internal",
            "",
            "   ",
        ] {
            assert!(
                !is_loopback_host(bad),
                "expected non-loopback host to be rejected: {bad}"
            );
            let mut p = MailProject::default_project("Test", "test-1", 1025, 8025);
            p.smtp_host = bad.into();
            assert!(p.check().is_err(), "smtp_host should reject {bad}");

            let mut p2 = MailProject::default_project("Test", "test-1", 1025, 8025);
            p2.api_host = bad.into();
            assert!(p2.check().is_err(), "api_host should reject {bad}");
        }
    }
}
