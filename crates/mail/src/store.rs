//! SQLite persistence for projects, captured messages, attachments and SMTP attempts.
use crate::mime::{split_headers, ParsedMail};
use crate::validate::{activation_links, inspect_links, reset_links, validate_mail, verification_codes};
use crate::*;
use base64::{engine::general_purpose::STANDARD, Engine as _};
use ff_core::{FfError, Result};
use rusqlite::{params, params_from_iter, Connection, OptionalExtension, Row};
use std::fs;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

pub fn now_ms() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_millis() as i64
}

pub fn iso_ms(ms: i64) -> String {
    let secs = ms.div_euclid(1000);
    let millis = ms.rem_euclid(1000);
    let days = secs.div_euclid(86_400);
    let sod = secs.rem_euclid(86_400);
    let (h, mi, s) = (sod / 3600, (sod % 3600) / 60, sod % 60);
    let z = days + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let y = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = mp + if mp < 10 { 3 } else { -9 };
    let y = y + if m <= 2 { 1 } else { 0 };
    format!("{y:04}-{m:02}-{d:02}T{h:02}:{mi:02}:{s:02}.{millis:03}Z")
}

fn db_err(e: rusqlite::Error) -> FfError {
    FfError::damaged(format!("email sandbox database: {e}"))
}

const SUMMARY_COLS: &str = "id, project_id, folder, from_name, from_address, to_json, cc_json, bcc_json, reply_to_json, subject, preview, received_at, at_ms, size, read, starred, has_attachments, attachment_count, tags_json, message_id, in_reply_to, conversation_id, duplicate_of, encoding, envelope_from, envelope_to_json, validation_json";

fn json_vec(s: String) -> Vec<String> {
    serde_json::from_str(&s).unwrap_or_default()
}

fn row_message(row: &Row<'_>) -> rusqlite::Result<MailMessage> {
    let validation: Vec<MailValidation> = serde_json::from_str(&row.get::<_, String>(26)?).unwrap_or_default();
    Ok(MailMessage {
        id: row.get(0)?,
        project_id: row.get(1)?,
        folder: row.get(2)?,
        from_name: row.get(3)?,
        from_address: row.get(4)?,
        to: json_vec(row.get(5)?),
        cc: json_vec(row.get(6)?),
        bcc: json_vec(row.get(7)?),
        reply_to: json_vec(row.get(8)?),
        subject: row.get(9)?,
        preview: row.get(10)?,
        received_at: row.get(11)?,
        at_ms: row.get(12)?,
        size: row.get::<_, i64>(13)? as u64,
        read: row.get::<_, i64>(14)? != 0,
        starred: row.get::<_, i64>(15)? != 0,
        has_attachments: row.get::<_, i64>(16)? != 0,
        attachment_count: row.get::<_, i64>(17)? as u32,
        tags: json_vec(row.get(18)?),
        message_id: row.get(19)?,
        in_reply_to: row.get(20)?,
        conversation_id: row.get(21)?,
        duplicate_of: row.get(22)?,
        encoding: row.get(23)?,
        envelope_from: row.get(24)?,
        envelope_to: json_vec(row.get(25)?),
        validation_count: validation.iter().filter(|v| v.severity != "info").count() as u32,
    })
}

fn row_attempt(row: &Row<'_>) -> rusqlite::Result<MailAttempt> {
    Ok(MailAttempt {
        id: row.get(0)?,
        project_id: row.get(1)?,
        at: row.get(2)?,
        at_ms: row.get(3)?,
        envelope_from: row.get(4)?,
        recipients: json_vec(row.get(5)?),
        subject: row.get(6)?,
        outcome: row.get(7)?,
        code: row.get::<_, i64>(8)? as u16,
        reason: row.get(9)?,
        rule_id: row.get(10)?,
        message_id: row.get(11)?,
        size: row.get::<_, i64>(12)? as u64,
    })
}

const ATTEMPT_COLS: &str = "id, project_id, at, at_ms, envelope_from, recipients_json, subject, outcome, code, reason, rule_id, message_id, size";

#[derive(Debug, Clone, Copy)]
pub(crate) struct NewAttempt<'a> {
    pub from: &'a str,
    pub to: &'a [String],
    pub subject: &'a str,
    pub outcome: &'a str,
    pub code: u16,
    pub reason: &'a str,
    pub rule_id: Option<&'a str>,
    pub message_id: Option<i64>,
    pub size: u64,
}

pub struct Store {
    pub conn: Connection,
    path: PathBuf,
}

impl Store {
    pub fn open(dir: &Path) -> Result<Self> {
        let path = dir.join("email-sandbox.sqlite");
        #[cfg(not(unix))]
        fs::create_dir_all(dir)?;
        #[cfg(unix)]
        {
            use std::os::unix::fs::{DirBuilderExt, MetadataExt, OpenOptionsExt, PermissionsExt};
            fs::DirBuilder::new().recursive(true).mode(0o700).create(dir)?;
            if !fs::symlink_metadata(dir)?.is_dir() {
                return Err(FfError::invalid("Choose a private mail folder."));
            }
            fs::set_permissions(dir, fs::Permissions::from_mode(0o700))?;
            for suffix in ["", "-shm", "-wal", "-journal"] {
                let file = dir.join(format!("email-sandbox.sqlite{suffix}"));
                match fs::symlink_metadata(&file) {
                    Ok(m) if m.is_file() && m.nlink() == 1 => {
                        fs::set_permissions(file, fs::Permissions::from_mode(0o600))?
                    }
                    Ok(_) => return Err(FfError::invalid("Mail storage must use private regular files.")),
                    Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
                        if suffix.is_empty() {
                            fs::OpenOptions::new()
                                .write(true)
                                .create_new(true)
                                .mode(0o600)
                                .open(file)?;
                        }
                    }
                    Err(e) => return Err(e.into()),
                }
            }
        }
        let conn = Connection::open(&path).map_err(db_err)?;
        conn.busy_timeout(std::time::Duration::from_secs(5)).map_err(db_err)?;
        conn.execute_batch(
            "PRAGMA journal_mode=WAL;
             PRAGMA secure_delete=ON;
             PRAGMA foreign_keys=ON;
             CREATE TABLE IF NOT EXISTS projects (
               id TEXT PRIMARY KEY,
               name TEXT NOT NULL,
               color TEXT NOT NULL,
               smtp_host TEXT NOT NULL,
               smtp_port INTEGER NOT NULL,
               api_host TEXT NOT NULL,
               api_port INTEGER NOT NULL,
               auth_required INTEGER NOT NULL DEFAULT 0,
               smtp_user TEXT NOT NULL DEFAULT '',
               smtp_password TEXT NOT NULL DEFAULT '',
               auto_start INTEGER NOT NULL DEFAULT 0,
               retention_days INTEGER NOT NULL DEFAULT 0,
               max_messages INTEGER NOT NULL DEFAULT 0,
               notifications INTEGER NOT NULL DEFAULT 0,
               routing_rules_json TEXT NOT NULL DEFAULT '[]',
               simulations_json TEXT NOT NULL DEFAULT '[]'
             );
             CREATE TABLE IF NOT EXISTS messages (
               id INTEGER PRIMARY KEY AUTOINCREMENT,
               project_id TEXT NOT NULL,
               folder TEXT NOT NULL DEFAULT 'inbox',
               from_name TEXT NOT NULL DEFAULT '',
               from_address TEXT NOT NULL DEFAULT '',
               to_json TEXT NOT NULL DEFAULT '[]',
               cc_json TEXT NOT NULL DEFAULT '[]',
               bcc_json TEXT NOT NULL DEFAULT '[]',
               reply_to_json TEXT NOT NULL DEFAULT '[]',
               subject TEXT NOT NULL DEFAULT '',
               preview TEXT NOT NULL DEFAULT '',
               received_at TEXT NOT NULL,
               at_ms INTEGER NOT NULL,
               size INTEGER NOT NULL DEFAULT 0,
               read INTEGER NOT NULL DEFAULT 0,
               starred INTEGER NOT NULL DEFAULT 0,
               has_attachments INTEGER NOT NULL DEFAULT 0,
               attachment_count INTEGER NOT NULL DEFAULT 0,
               tags_json TEXT NOT NULL DEFAULT '[]',
               message_id TEXT NOT NULL DEFAULT '',
               in_reply_to TEXT NOT NULL DEFAULT '',
               references_json TEXT NOT NULL DEFAULT '[]',
               conversation_id TEXT NOT NULL DEFAULT '',
               duplicate_of INTEGER,
               encoding TEXT NOT NULL DEFAULT 'utf-8',
               envelope_from TEXT NOT NULL DEFAULT '',
               envelope_to_json TEXT NOT NULL DEFAULT '[]',
               envelope_json TEXT NOT NULL DEFAULT '{}',
               headers_json TEXT NOT NULL DEFAULT '[]',
               text_body TEXT NOT NULL DEFAULT '',
               html_body TEXT NOT NULL DEFAULT '',
               raw BLOB NOT NULL,
               links_json TEXT NOT NULL DEFAULT '[]',
               validation_json TEXT NOT NULL DEFAULT '[]',
               codes_json TEXT NOT NULL DEFAULT '[]',
               reset_links_json TEXT NOT NULL DEFAULT '[]',
               activation_links_json TEXT NOT NULL DEFAULT '[]',
               fingerprint TEXT NOT NULL DEFAULT ''
             );
             CREATE INDEX IF NOT EXISTS idx_messages_project_received ON messages(project_id, received_at DESC, id DESC);
             CREATE INDEX IF NOT EXISTS idx_messages_project_read ON messages(project_id, read);
             CREATE INDEX IF NOT EXISTS idx_messages_fingerprint ON messages(project_id, fingerprint);
             CREATE TABLE IF NOT EXISTS attachments (
               message_id INTEGER NOT NULL,
               idx INTEGER NOT NULL,
               filename TEXT NOT NULL,
               content_type TEXT NOT NULL,
               size INTEGER NOT NULL,
               content_id TEXT NOT NULL DEFAULT '',
               inline INTEGER NOT NULL DEFAULT 0,
               data BLOB NOT NULL,
               PRIMARY KEY (message_id, idx)
             );
             CREATE TABLE IF NOT EXISTS attempts (
               id INTEGER PRIMARY KEY AUTOINCREMENT,
               project_id TEXT NOT NULL,
               at TEXT NOT NULL,
               at_ms INTEGER NOT NULL,
               envelope_from TEXT NOT NULL DEFAULT '',
               recipients_json TEXT NOT NULL DEFAULT '[]',
               subject TEXT NOT NULL DEFAULT '',
               outcome TEXT NOT NULL,
               code INTEGER NOT NULL DEFAULT 0,
               reason TEXT NOT NULL DEFAULT '',
               rule_id TEXT,
               message_id INTEGER,
               size INTEGER NOT NULL DEFAULT 0
             );
             CREATE INDEX IF NOT EXISTS idx_attempts_project_at ON attempts(project_id, at_ms DESC);",
        )
        .map_err(db_err)?;
        Ok(Self { conn, path })
    }

    pub fn path(&self) -> &Path {
        &self.path
    }

    pub fn projects(&self) -> Result<Vec<MailProject>> {
        let mut stmt = self
            .conn
            .prepare(
                "SELECT id, name, color, smtp_host, smtp_port, api_host, api_port, auth_required, smtp_user,
                        smtp_password, auto_start, retention_days, max_messages, notifications,
                        routing_rules_json, simulations_json FROM projects ORDER BY name COLLATE NOCASE",
            )
            .map_err(db_err)?;
        let rows = stmt
            .query_map([], |row| {
                let rules: String = row.get(14)?;
                let sims: String = row.get(15)?;
                Ok(MailProject {
                    id: row.get(0)?,
                    name: row.get(1)?,
                    color: row.get(2)?,
                    smtp_host: row.get(3)?,
                    smtp_port: row.get::<_, i64>(4)? as u16,
                    api_host: row.get(5)?,
                    api_port: row.get::<_, i64>(6)? as u16,
                    auth_required: row.get::<_, i64>(7)? != 0,
                    smtp_user: row.get(8)?,
                    smtp_password: row.get(9)?,
                    auto_start: row.get::<_, i64>(10)? != 0,
                    retention_days: row.get::<_, i64>(11)? as u32,
                    max_messages: row.get::<_, i64>(12)? as u32,
                    notifications: row.get::<_, i64>(13)? != 0,
                    routing_rules: serde_json::from_str(&rules).unwrap_or_default(),
                    simulations: serde_json::from_str(&sims).unwrap_or_default(),
                })
            })
            .map_err(db_err)?;
        let mut out = vec![];
        for r in rows {
            out.push(r.map_err(db_err)?);
        }
        Ok(out)
    }

    pub fn project(&self, id: &str) -> Result<Option<MailProject>> {
        Ok(self.projects()?.into_iter().find(|p| p.id == id))
    }

    pub fn save_project(&self, p: &MailProject) -> Result<()> {
        p.check()?;
        self.conn
            .execute(
                "INSERT INTO projects (id, name, color, smtp_host, smtp_port, api_host, api_port, auth_required,
                    smtp_user, smtp_password, auto_start, retention_days, max_messages, notifications,
                    routing_rules_json, simulations_json)
                 VALUES (?1,?2,?3,?4,?5,?6,?7,?8,?9,?10,?11,?12,?13,?14,?15,?16)
                 ON CONFLICT(id) DO UPDATE SET
                    name=excluded.name, color=excluded.color, smtp_host=excluded.smtp_host,
                    smtp_port=excluded.smtp_port, api_host=excluded.api_host, api_port=excluded.api_port,
                    auth_required=excluded.auth_required, smtp_user=excluded.smtp_user,
                    smtp_password=excluded.smtp_password, auto_start=excluded.auto_start,
                    retention_days=excluded.retention_days, max_messages=excluded.max_messages,
                    notifications=excluded.notifications, routing_rules_json=excluded.routing_rules_json,
                    simulations_json=excluded.simulations_json",
                params![
                    p.id,
                    p.name.trim(),
                    p.color,
                    p.smtp_host.trim(),
                    p.smtp_port as i64,
                    p.api_host.trim(),
                    p.api_port as i64,
                    p.auth_required as i64,
                    p.smtp_user,
                    p.smtp_password,
                    p.auto_start as i64,
                    p.retention_days as i64,
                    p.max_messages as i64,
                    p.notifications as i64,
                    serde_json::to_string(&p.routing_rules).unwrap_or_else(|_| "[]".into()),
                    serde_json::to_string(&p.simulations).unwrap_or_else(|_| "[]".into()),
                ],
            )
            .map_err(db_err)?;
        Ok(())
    }

    pub fn delete_project(&self, id: &str) -> Result<()> {
        let msg_ids: Vec<i64> = {
            let mut stmt = self
                .conn
                .prepare("SELECT id FROM messages WHERE project_id = ?1")
                .map_err(db_err)?;
            let ids: Vec<i64> = stmt
                .query_map([id], |r| r.get(0))
                .map_err(db_err)?
                .filter_map(|r| r.ok())
                .collect();
            ids
        };
        let tx = self.conn.unchecked_transaction().map_err(db_err)?;
        for mid in msg_ids {
            tx.execute("DELETE FROM attachments WHERE message_id = ?1", [mid])
                .map_err(db_err)?;
        }
        tx.execute("DELETE FROM messages WHERE project_id = ?1", [id])
            .map_err(db_err)?;
        tx.execute("DELETE FROM attempts WHERE project_id = ?1", [id])
            .map_err(db_err)?;
        tx.execute("DELETE FROM projects WHERE id = ?1", [id]).map_err(db_err)?;
        tx.commit().map_err(db_err)?;
        Ok(())
    }

    pub fn next_ports(&self) -> (u16, u16) {
        let projects = self.projects().unwrap_or_default();
        let smtp = projects
            .iter()
            .map(|p| p.smtp_port)
            .max()
            .map(|p| p.saturating_add(1))
            .unwrap_or(1025)
            .max(1025);
        let api = projects
            .iter()
            .map(|p| p.api_port)
            .max()
            .map(|p| p.saturating_add(1))
            .unwrap_or(8025)
            .max(8025);
        (smtp, api)
    }

    pub(crate) fn insert_attempt(&self, project_id: &str, attempt: &NewAttempt<'_>) -> Result<i64> {
        let at_ms = now_ms();
        let at = iso_ms(at_ms);
        self.conn
            .execute(
                "INSERT INTO attempts (project_id, at, at_ms, envelope_from, recipients_json, subject, outcome, code, reason, rule_id, message_id, size)
                 VALUES (?1,?2,?3,?4,?5,?6,?7,?8,?9,?10,?11,?12)",
                params![
                    project_id,
                    at,
                    at_ms,
                    attempt.from,
                    serde_json::to_string(attempt.to).unwrap_or_else(|_| "[]".into()),
                    attempt.subject,
                    attempt.outcome,
                    attempt.code as i64,
                    attempt.reason,
                    attempt.rule_id,
                    attempt.message_id,
                    attempt.size as i64,
                ],
            )
            .map_err(db_err)?;
        Ok(self.conn.last_insert_rowid())
    }

    pub fn attempts(&self, project_id: &str, limit: u32) -> Result<Vec<MailAttempt>> {
        let limit = limit.clamp(1, 1000) as i64;
        let mut stmt = self
            .conn
            .prepare(&format!(
                "SELECT {ATTEMPT_COLS} FROM attempts WHERE project_id = ?1 ORDER BY at_ms DESC, id DESC LIMIT ?2"
            ))
            .map_err(db_err)?;
        let rows = stmt
            .query_map(params![project_id, limit], row_attempt)
            .map_err(db_err)?;
        let mut out = vec![];
        for r in rows {
            out.push(r.map_err(db_err)?);
        }
        Ok(out)
    }

    pub fn recent_attempts(&self, limit: u32) -> Result<Vec<MailAttempt>> {
        let limit = limit.clamp(1, 200) as i64;
        let mut stmt = self
            .conn
            .prepare(&format!(
                "SELECT {ATTEMPT_COLS} FROM attempts ORDER BY at_ms DESC, id DESC LIMIT ?1"
            ))
            .map_err(db_err)?;
        let rows = stmt.query_map([limit], row_attempt).map_err(db_err)?;
        let mut out = vec![];
        for r in rows {
            out.push(r.map_err(db_err)?);
        }
        Ok(out)
    }

    pub fn attempts_with_rule(&self, project_id: &str, rule_id: &str) -> Result<u32> {
        let n: i64 = self
            .conn
            .query_row(
                "SELECT COUNT(*) FROM attempts WHERE project_id = ?1 AND rule_id = ?2 AND outcome != 'accepted'",
                params![project_id, rule_id],
                |r| r.get(0),
            )
            .map_err(db_err)?;
        Ok(n.max(0) as u32)
    }

    pub fn attempts_since(&self, project_id: &str, since_ms: i64) -> Result<u32> {
        let n: i64 = self
            .conn
            .query_row(
                "SELECT COUNT(*) FROM attempts WHERE project_id = ?1 AND at_ms >= ?2",
                params![project_id, since_ms],
                |r| r.get(0),
            )
            .map_err(db_err)?;
        Ok(n.max(0) as u32)
    }

    pub fn subject_count(&self, project_id: &str, subject: &str) -> Result<u32> {
        let n: i64 = self
            .conn
            .query_row(
                "SELECT COUNT(*) FROM attempts WHERE project_id = ?1 AND subject = ?2",
                params![project_id, subject],
                |r| r.get(0),
            )
            .map_err(db_err)?;
        Ok(n.max(0) as u32)
    }

    pub fn store_message(
        &self,
        project: &MailProject,
        parsed: &ParsedMail,
        raw: &[u8],
        envelope: &MailEnvelope,
    ) -> Result<(MailMessage, Vec<MailValidation>)> {
        let at_ms = now_ms();
        let received_at = iso_ms(at_ms);
        let existing: Option<i64> = self
            .conn
            .query_row(
                "SELECT id FROM messages WHERE project_id = ?1 AND fingerprint = ?2 ORDER BY id LIMIT 1",
                params![project.id, parsed.fingerprint],
                |r| r.get(0),
            )
            .optional()
            .map_err(db_err)?;
        let validation = validate_mail(parsed, raw.len() as u64, existing, &parsed.attachments);
        let links = inspect_links(parsed);
        let codes = verification_codes(parsed);
        let resets = reset_links(&links);
        let activations = activation_links(&links);
        let mut folder = "inbox".to_string();
        let mut tags: Vec<String> = vec![];
        for rule in &project.routing_rules {
            let rec_match = rule.match_recipient.trim().is_empty()
                || envelope
                    .to
                    .iter()
                    .chain(parsed.to.iter())
                    .chain(parsed.cc.iter())
                    .chain(parsed.bcc.iter())
                    .any(|t| {
                        t.to_ascii_lowercase()
                            .contains(&rule.match_recipient.trim().to_ascii_lowercase())
                    });
            let subj_match = rule.match_subject.trim().is_empty()
                || parsed
                    .subject
                    .to_ascii_lowercase()
                    .contains(&rule.match_subject.trim().to_ascii_lowercase());
            if rec_match && subj_match {
                if !rule.folder.trim().is_empty() {
                    folder = rule.folder.trim().to_string();
                }
                if !rule.tag.trim().is_empty() && !tags.contains(&rule.tag.trim().to_string()) {
                    tags.push(rule.tag.trim().to_string());
                }
            }
        }
        let conversation = if let Some(root) = parsed.references.first() {
            root.clone()
        } else if !parsed.in_reply_to.is_empty() {
            parsed.in_reply_to.clone()
        } else if !parsed.message_id.is_empty() {
            parsed.message_id.clone()
        } else {
            let subject = parsed.subject.to_ascii_lowercase();
            let trimmed = subject.trim_start_matches("re:").trim_start_matches("fwd:").trim();
            format!("subject:{trimmed}")
        };
        let headers_json = serde_json::to_string(
            &parsed
                .headers
                .iter()
                .map(|(n, v)| MailHeader {
                    name: n.clone(),
                    value: v.clone(),
                })
                .collect::<Vec<_>>(),
        )
        .unwrap_or_else(|_| "[]".into());
        let tx = self.conn.unchecked_transaction().map_err(db_err)?;
        tx.execute(
            "INSERT INTO messages (project_id, folder, from_name, from_address, to_json, cc_json, bcc_json, reply_to_json,
                subject, preview, received_at, at_ms, size, read, starred, has_attachments, attachment_count, tags_json,
                message_id, in_reply_to, references_json, conversation_id, duplicate_of, encoding, envelope_from,
                envelope_to_json, envelope_json, headers_json, text_body, html_body, raw, links_json, validation_json,
                codes_json, reset_links_json, activation_links_json, fingerprint)
             VALUES (?1,?2,?3,?4,?5,?6,?7,?8,?9,?10,?11,?12,?13,0,0,?14,?15,?16,?17,?18,?19,?20,?21,?22,?23,?24,?25,?26,?27,?28,?29,?30,?31,?32,?33,?34,?35)",
            params![
                project.id,
                folder,
                parsed.from_name,
                parsed.from_address,
                serde_json::to_string(&parsed.to).unwrap_or_else(|_| "[]".into()),
                serde_json::to_string(&parsed.cc).unwrap_or_else(|_| "[]".into()),
                serde_json::to_string(&parsed.bcc).unwrap_or_else(|_| "[]".into()),
                serde_json::to_string(&parsed.reply_to).unwrap_or_else(|_| "[]".into()),
                parsed.subject,
                parsed.preview,
                received_at,
                at_ms,
                raw.len() as i64,
                (!parsed.attachments.is_empty()) as i64,
                parsed.attachments.len() as i64,
                serde_json::to_string(&tags).unwrap_or_else(|_| "[]".into()),
                parsed.message_id,
                parsed.in_reply_to,
                serde_json::to_string(&parsed.references).unwrap_or_else(|_| "[]".into()),
                conversation,
                existing,
                parsed.encoding,
                envelope.from,
                serde_json::to_string(&envelope.to).unwrap_or_else(|_| "[]".into()),
                serde_json::to_string(envelope).unwrap_or_else(|_| "{}".into()),
                headers_json,
                parsed.text,
                parsed.html,
                raw,
                serde_json::to_string(&links).unwrap_or_else(|_| "[]".into()),
                serde_json::to_string(&validation).unwrap_or_else(|_| "[]".into()),
                serde_json::to_string(&codes).unwrap_or_else(|_| "[]".into()),
                serde_json::to_string(&resets).unwrap_or_else(|_| "[]".into()),
                serde_json::to_string(&activations).unwrap_or_else(|_| "[]".into()),
                parsed.fingerprint,
            ],
        )
        .map_err(db_err)?;
        let id = tx.last_insert_rowid();
        for (index, a) in parsed.attachments.iter().enumerate() {
            tx.execute(
                "INSERT INTO attachments (message_id, idx, filename, content_type, size, content_id, inline, data)
                 VALUES (?1,?2,?3,?4,?5,?6,?7,?8)",
                params![
                    id,
                    index as i64,
                    a.filename,
                    a.content_type,
                    a.data.len() as i64,
                    a.content_id,
                    a.inline as i64,
                    a.data,
                ],
            )
            .map_err(db_err)?;
        }
        tx.commit().map_err(db_err)?;
        let detail = self.message(&project.id, id, false)?;
        self.cleanup(project)?;
        Ok((detail.message, validation))
    }

    pub fn message(&self, project_id: &str, id: i64, mark_read: bool) -> Result<MailMessageDetail> {
        let sql = format!(
            "SELECT {SUMMARY_COLS}, raw, headers_json, text_body, html_body, envelope_json, links_json, validation_json,
                    codes_json, reset_links_json, activation_links_json
             FROM messages WHERE project_id = ?1 AND id = ?2"
        );
        let mut stmt = self.conn.prepare(&sql).map_err(db_err)?;
        let row = stmt
            .query_row(params![project_id, id], |row| {
                let msg = row_message(row)?;
                let raw: Vec<u8> = row.get(27)?;
                let headers_json: String = row.get(28)?;
                let text: String = row.get(29)?;
                let html: String = row.get(30)?;
                let envelope_json: String = row.get(31)?;
                let links_json: String = row.get(32)?;
                let validation_json: String = row.get(33)?;
                let codes_json: String = row.get(34)?;
                let reset_json: String = row.get(35)?;
                let activation_json: String = row.get(36)?;
                Ok((
                    msg,
                    raw,
                    headers_json,
                    text,
                    html,
                    envelope_json,
                    links_json,
                    validation_json,
                    codes_json,
                    reset_json,
                    activation_json,
                ))
            })
            .optional()
            .map_err(db_err)?
            .ok_or_else(|| FfError::invalid("that email is no longer in this inbox"))?;
        let (
            msg,
            raw,
            headers_json,
            text,
            html,
            envelope_json,
            links_json,
            validation_json,
            codes_json,
            reset_json,
            activation_json,
        ) = row;
        if mark_read && !msg.read {
            self.conn
                .execute(
                    "UPDATE messages SET read = 1 WHERE project_id = ?1 AND id = ?2",
                    params![project_id, id],
                )
                .map_err(db_err)?;
        }
        let mut message = msg;
        if mark_read {
            message.read = true;
        }
        let attachments = self.attachments(project_id, id)?;
        let envelope: MailEnvelope = serde_json::from_str(&envelope_json).unwrap_or(MailEnvelope {
            helo: String::new(),
            from: message.envelope_from.clone(),
            to: message.envelope_to.clone(),
            remote_addr: String::new(),
            auth_user: String::new(),
            received_at: message.received_at.clone(),
            tls: false,
        });
        Ok(MailMessageDetail {
            message,
            text,
            html,
            raw: String::from_utf8_lossy(&raw).into_owned(),
            headers: serde_json::from_str(&headers_json).unwrap_or_default(),
            attachments,
            links: serde_json::from_str(&links_json).unwrap_or_default(),
            envelope,
            validation: serde_json::from_str(&validation_json).unwrap_or_default(),
            verification_codes: serde_json::from_str(&codes_json).unwrap_or_default(),
            reset_links: serde_json::from_str(&reset_json).unwrap_or_default(),
            activation_links: serde_json::from_str(&activation_json).unwrap_or_default(),
        })
    }

    pub fn attachments(&self, project_id: &str, id: i64) -> Result<Vec<MailAttachment>> {
        let mut stmt = self
            .conn
            .prepare(
                "SELECT a.idx, a.filename, a.content_type, a.size, a.content_id, a.inline, a.data
                 FROM attachments a JOIN messages m ON m.id = a.message_id
                 WHERE m.project_id = ?1 AND a.message_id = ?2 ORDER BY a.idx",
            )
            .map_err(db_err)?;
        let rows = stmt
            .query_map(params![project_id, id], |row| {
                let idx: i64 = row.get(0)?;
                let filename: String = row.get(1)?;
                let content_type: String = row.get(2)?;
                let size: i64 = row.get(3)?;
                let content_id: String = row.get(4)?;
                let inline_flag: i64 = row.get(5)?;
                let inline = inline_flag != 0;
                let data: Vec<u8> = row.get(6)?;
                let data_url = if inline && content_type.starts_with("image/") && data.len() <= 2 << 20 {
                    Some(format!("data:{content_type};base64,{}", STANDARD.encode(&data)))
                } else {
                    None
                };
                Ok(MailAttachment {
                    index: idx as u32,
                    filename,
                    content_type,
                    size: size.max(0) as u64,
                    content_id,
                    inline,
                    data_url,
                })
            })
            .map_err(db_err)?;
        let mut out = vec![];
        for r in rows {
            out.push(r.map_err(db_err)?);
        }
        Ok(out)
    }

    pub fn raw_bytes(&self, project_id: &str, id: i64) -> Result<Vec<u8>> {
        self.conn
            .query_row(
                "SELECT raw FROM messages WHERE project_id = ?1 AND id = ?2",
                params![project_id, id],
                |r| r.get(0),
            )
            .optional()
            .map_err(db_err)?
            .ok_or_else(|| FfError::invalid("that email is no longer in this inbox"))
    }

    pub fn attachment_bytes(&self, project_id: &str, id: i64, index: u32) -> Result<(String, String, Vec<u8>)> {
        self.conn
            .query_row(
                "SELECT a.filename, a.content_type, a.data FROM attachments a JOIN messages m ON m.id = a.message_id
                 WHERE m.project_id = ?1 AND a.message_id = ?2 AND a.idx = ?3",
                params![project_id, id, index as i64],
                |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
            )
            .optional()
            .map_err(db_err)?
            .ok_or_else(|| FfError::invalid("that attachment is no longer available"))
    }

    pub fn list_messages(&self, project_id: &str, q: &MailInboxQuery) -> Result<MailInboxPage> {
        let mut where_parts = vec!["project_id = ?".to_string()];
        let mut values: Vec<rusqlite::types::Value> = vec![project_id.to_string().into()];
        if !q.folder.is_empty() && q.folder != "all" {
            where_parts.push("folder = ?".into());
            values.push(q.folder.clone().into());
        }
        if q.unread_only {
            where_parts.push("read = 0".into());
        }
        if q.starred_only {
            where_parts.push("starred = 1".into());
        }
        if q.has_attachments {
            where_parts.push("has_attachments = 1".into());
        }
        if q.duplicates_only {
            where_parts.push("duplicate_of IS NOT NULL".into());
        }
        if !q.tag.trim().is_empty() {
            where_parts.push("tags_json LIKE ?".into());
            values.push(format!("%\"{}\"%", q.tag.trim().replace('"', "")).into());
        }
        if !q.from.trim().is_empty() {
            where_parts.push("lower(from_address || ' ' || from_name) LIKE ?".into());
            values.push(format!("%{}%", q.from.trim().to_ascii_lowercase()).into());
        }
        if !q.subject.trim().is_empty() {
            where_parts.push("lower(subject) LIKE ?".into());
            values.push(format!("%{}%", q.subject.trim().to_ascii_lowercase()).into());
        }
        if !q.search.trim().is_empty() {
            let needle = format!("%{}%", q.search.trim().to_ascii_lowercase());
            where_parts.push(
                "(lower(subject) LIKE ? OR lower(from_address) LIKE ? OR lower(from_name) LIKE ? OR lower(to_json) LIKE ? OR lower(preview) LIKE ? OR lower(text_body) LIKE ?)"
                    .into(),
            );
            for _ in 0..6 {
                values.push(needle.clone().into());
            }
        }
        let where_sql = where_parts.join(" AND ");
        let total: i64 = self
            .conn
            .query_row(
                &format!("SELECT COUNT(*) FROM messages WHERE {where_sql}"),
                params_from_iter(values.clone()),
                |r| r.get(0),
            )
            .map_err(db_err)?;
        let limit = if q.limit == 0 { 200 } else { q.limit.min(2000) } as i64;
        let offset = q.offset as i64;
        let mut page_values = values.clone();
        page_values.push(limit.into());
        page_values.push(offset.into());
        let sql = format!(
            "SELECT {SUMMARY_COLS} FROM messages WHERE {where_sql} ORDER BY at_ms DESC, id DESC LIMIT ? OFFSET ?"
        );
        let mut stmt = self.conn.prepare(&sql).map_err(db_err)?;
        let rows = stmt
            .query_map(params_from_iter(page_values), row_message)
            .map_err(db_err)?;
        let mut messages = vec![];
        for r in rows {
            messages.push(r.map_err(db_err)?);
        }
        let mut folder_stmt = self
            .conn
            .prepare("SELECT folder, COUNT(*), SUM(CASE WHEN read = 0 THEN 1 ELSE 0 END) FROM messages WHERE project_id = ?1 GROUP BY folder ORDER BY folder")
            .map_err(db_err)?;
        let folders = folder_stmt
            .query_map([project_id], |r| {
                Ok(MailFolderCount {
                    name: r.get(0)?,
                    count: r.get::<_, i64>(1)?.max(0) as u32,
                    unread: r.get::<_, i64>(2).unwrap_or(0).max(0) as u32,
                })
            })
            .map_err(db_err)?
            .filter_map(|r| r.ok())
            .collect();
        let mut tag_counts: std::collections::BTreeMap<String, u32> = Default::default();
        let mut tag_stmt = self
            .conn
            .prepare("SELECT tags_json FROM messages WHERE project_id = ?1 AND tags_json != '[]'")
            .map_err(db_err)?;
        let tag_rows = tag_stmt
            .query_map([project_id], |r| r.get::<_, String>(0))
            .map_err(db_err)?;
        for tags in tag_rows.flatten() {
            for tag in json_vec(tags) {
                *tag_counts.entry(tag).or_default() += 1;
            }
        }
        let tags = tag_counts
            .into_iter()
            .map(|(name, count)| MailTagCount { name, count })
            .collect();
        let conversations: i64 = self
            .conn
            .query_row(
                "SELECT COUNT(DISTINCT conversation_id) FROM messages WHERE project_id = ?1",
                [project_id],
                |r| r.get(0),
            )
            .map_err(db_err)?;
        Ok(MailInboxPage {
            messages,
            total: total.max(0) as u32,
            folders,
            tags,
            conversations: conversations.max(0) as u32,
        })
    }

    pub fn find_matching(
        &self,
        project_id: &str,
        contains: &str,
        subject: &str,
        from: &str,
        to: &str,
    ) -> Result<Option<MailMessage>> {
        let mut parts = vec!["project_id = ?".to_string()];
        let mut values: Vec<rusqlite::types::Value> = vec![project_id.to_string().into()];
        if !subject.trim().is_empty() {
            parts.push("lower(subject) LIKE ?".into());
            values.push(format!("%{}%", subject.trim().to_ascii_lowercase()).into());
        }
        if !from.trim().is_empty() {
            parts.push("lower(from_address) LIKE ?".into());
            values.push(format!("%{}%", from.trim().to_ascii_lowercase()).into());
        }
        if !to.trim().is_empty() {
            parts.push("lower(to_json) LIKE ?".into());
            values.push(format!("%{}%", to.trim().to_ascii_lowercase()).into());
        }
        if !contains.trim().is_empty() {
            let n = format!("%{}%", contains.trim().to_ascii_lowercase());
            parts.push("(lower(text_body) LIKE ? OR lower(html_body) LIKE ? OR lower(preview) LIKE ?)".into());
            for _ in 0..3 {
                values.push(n.clone().into());
            }
        }
        let sql = format!(
            "SELECT {SUMMARY_COLS} FROM messages WHERE {} ORDER BY at_ms DESC, id DESC LIMIT 1",
            parts.join(" AND ")
        );
        let mut stmt = self.conn.prepare(&sql).map_err(db_err)?;
        let msg = stmt
            .query_row(params_from_iter(values), row_message)
            .optional()
            .map_err(db_err)?;
        Ok(msg)
    }

    pub fn set_flags(&self, project_id: &str, ids: &[i64], flags: &MailFlags) -> Result<()> {
        if ids.is_empty() {
            return Ok(());
        }
        if ids.len() > 5000 {
            return Err(FfError::invalid("too many messages chosen at once"));
        }
        let tx = self.conn.unchecked_transaction().map_err(db_err)?;
        for id in ids {
            if let Some(v) = flags.read {
                tx.execute(
                    "UPDATE messages SET read = ?1 WHERE project_id = ?2 AND id = ?3",
                    params![v as i64, project_id, id],
                )
                .map_err(db_err)?;
            }
            if let Some(v) = flags.starred {
                tx.execute(
                    "UPDATE messages SET starred = ?1 WHERE project_id = ?2 AND id = ?3",
                    params![v as i64, project_id, id],
                )
                .map_err(db_err)?;
            }
            if let Some(v) = &flags.folder {
                if v.trim().is_empty() || v.len() > 80 {
                    return Err(FfError::invalid("choose a folder name up to 80 characters"));
                }
                tx.execute(
                    "UPDATE messages SET folder = ?1 WHERE project_id = ?2 AND id = ?3",
                    params![v.trim(), project_id, id],
                )
                .map_err(db_err)?;
            }
            if flags.add_tag.is_some() || flags.remove_tag.is_some() {
                let tags: String = tx
                    .query_row(
                        "SELECT tags_json FROM messages WHERE project_id = ?1 AND id = ?2",
                        params![project_id, id],
                        |r| r.get(0),
                    )
                    .optional()
                    .map_err(db_err)?
                    .unwrap_or_else(|| "[]".into());
                let mut list = json_vec(tags);
                if let Some(tag) = &flags.add_tag {
                    let tag = tag.trim();
                    if tag.is_empty() || tag.len() > 60 {
                        return Err(FfError::invalid("tag names are up to 60 characters"));
                    }
                    if !list.iter().any(|t| t == tag) {
                        list.push(tag.to_string());
                    }
                }
                if let Some(tag) = &flags.remove_tag {
                    list.retain(|t| t != tag.trim());
                }
                tx.execute(
                    "UPDATE messages SET tags_json = ?1 WHERE project_id = ?2 AND id = ?3",
                    params![
                        serde_json::to_string(&list).unwrap_or_else(|_| "[]".into()),
                        project_id,
                        id
                    ],
                )
                .map_err(db_err)?;
            }
        }
        tx.commit().map_err(db_err)?;
        Ok(())
    }

    pub fn delete_messages(&self, project_id: &str, ids: &[i64]) -> Result<u32> {
        if ids.is_empty() {
            return Ok(0);
        }
        let tx = self.conn.unchecked_transaction().map_err(db_err)?;
        let mut removed = 0u32;
        for id in ids {
            tx.execute(
                "DELETE FROM attachments WHERE message_id IN (SELECT id FROM messages WHERE project_id = ?1 AND id = ?2)",
                params![project_id, id],
            )
            .map_err(db_err)?;
            removed += tx
                .execute(
                    "DELETE FROM messages WHERE project_id = ?1 AND id = ?2",
                    params![project_id, id],
                )
                .map_err(db_err)? as u32;
        }
        tx.commit().map_err(db_err)?;
        Ok(removed)
    }

    pub fn clear_messages(&self, project_id: &str) -> Result<u32> {
        let tx = self.conn.unchecked_transaction().map_err(db_err)?;
        let count: i64 = tx
            .query_row(
                "SELECT COUNT(*) FROM messages WHERE project_id = ?1",
                [project_id],
                |r| r.get(0),
            )
            .map_err(db_err)?;
        tx.execute(
            "DELETE FROM attachments WHERE message_id IN (SELECT id FROM messages WHERE project_id = ?1)",
            [project_id],
        )
        .map_err(db_err)?;
        tx.execute("DELETE FROM messages WHERE project_id = ?1", [project_id])
            .map_err(db_err)?;
        tx.commit().map_err(db_err)?;
        Ok(count.max(0) as u32)
    }

    pub fn cleanup(&self, project: &MailProject) -> Result<u32> {
        let mut removed = 0u32;
        if project.retention_days > 0 {
            let cutoff = now_ms() - project.retention_days as i64 * 86_400_000;
            let tx = self.conn.unchecked_transaction().map_err(db_err)?;
            tx.execute(
                "DELETE FROM attachments WHERE message_id IN (SELECT id FROM messages WHERE project_id = ?1 AND at_ms < ?2)",
                params![project.id, cutoff],
            )
            .map_err(db_err)?;
            removed += tx
                .execute(
                    "DELETE FROM messages WHERE project_id = ?1 AND at_ms < ?2",
                    params![project.id, cutoff],
                )
                .map_err(db_err)? as u32;
            tx.commit().map_err(db_err)?;
        }
        if project.max_messages > 0 {
            let delete_ids: Vec<i64> = {
                let mut stmt = self
                    .conn
                    .prepare(
                        "SELECT id FROM messages WHERE project_id = ?1 ORDER BY at_ms DESC, id DESC LIMIT -1 OFFSET ?2",
                    )
                    .map_err(db_err)?;
                let ids: Vec<i64> = stmt
                    .query_map(params![project.id, project.max_messages as i64], |r| r.get(0))
                    .map_err(db_err)?
                    .filter_map(|r| r.ok())
                    .collect();
                ids
            };
            if !delete_ids.is_empty() {
                removed += self.delete_messages(&project.id, &delete_ids)?;
            }
        }
        Ok(removed)
    }

    pub fn stats(&self, project: &MailProject) -> Result<MailStats> {
        let row = self
            .conn
            .query_row(
                "SELECT COUNT(*),
                    SUM(CASE WHEN at_ms >= CAST(strftime('%s','now','start of day','localtime') AS INTEGER)*1000 THEN 1 ELSE 0 END),
                    SUM(CASE WHEN read = 0 THEN 1 ELSE 0 END),
                    SUM(CASE WHEN duplicate_of IS NOT NULL THEN 1 ELSE 0 END),
                    COALESCE(SUM(size), 0),
                    SUM(CASE WHEN validation_json LIKE '%\"severity\":\"error\"%' THEN 1 ELSE 0 END)
                 FROM messages WHERE project_id = ?1",
                [&project.id],
                |r| {
                    Ok((
                        r.get::<_, i64>(0)?,
                        r.get::<_, i64>(1).unwrap_or(0),
                        r.get::<_, i64>(2).unwrap_or(0),
                        r.get::<_, i64>(3).unwrap_or(0),
                        r.get::<_, i64>(4).unwrap_or(0),
                        r.get::<_, i64>(5).unwrap_or(0),
                    ))
                },
            )
            .map_err(db_err)?;
        let attachment_bytes: i64 = self
            .conn
            .query_row(
                "SELECT COALESCE(SUM(a.size), 0) FROM attachments a JOIN messages m ON m.id = a.message_id WHERE m.project_id = ?1",
                [&project.id],
                |r| r.get(0),
            )
            .map_err(db_err)?;
        let accepted: i64 = self
            .conn
            .query_row(
                "SELECT COUNT(*) FROM attempts WHERE project_id = ?1 AND outcome = 'accepted'",
                [&project.id],
                |r| r.get(0),
            )
            .map_err(db_err)?;
        let rejected: i64 = self
            .conn
            .query_row(
                "SELECT COUNT(*) FROM attempts WHERE project_id = ?1 AND outcome != 'accepted'",
                [&project.id],
                |r| r.get(0),
            )
            .map_err(db_err)?;
        Ok(MailStats {
            total_messages: row.0.max(0) as u32,
            today_messages: row.1.max(0) as u32,
            unread: row.2.max(0) as u32,
            duplicates: row.3.max(0) as u32,
            accepted_attempts: accepted.max(0) as u32,
            rejected_attempts: rejected.max(0) as u32,
            storage_bytes: self.storage_bytes(),
            message_bytes: row.4.max(0) as u64,
            attachment_bytes: attachment_bytes.max(0) as u64,
            processing_errors: row.5.max(0) as u32,
        })
    }

    pub fn storage_bytes(&self) -> u64 {
        let mut total = 0u64;
        for p in [
            self.path.clone(),
            PathBuf::from(format!("{}-wal", self.path.display())),
            PathBuf::from(format!("{}-shm", self.path.display())),
        ] {
            if let Ok(m) = fs::metadata(p) {
                total += m.len();
            }
        }
        total
    }

    pub fn all_attempts_since_stats(&self, project_id: &str) -> Result<(u32, u32, u32)> {
        let r = self
            .conn
            .query_row(
                "SELECT COUNT(*), SUM(CASE WHEN outcome = 'accepted' THEN 1 ELSE 0 END),
                    SUM(CASE WHEN outcome != 'accepted' THEN 1 ELSE 0 END)
                 FROM attempts WHERE project_id = ?1",
                [project_id],
                |r| {
                    Ok((
                        r.get::<_, i64>(0).unwrap_or(0),
                        r.get::<_, i64>(1).unwrap_or(0),
                        r.get::<_, i64>(2).unwrap_or(0),
                    ))
                },
            )
            .map_err(db_err)?;
        Ok((r.0.max(0) as u32, r.1.max(0) as u32, r.2.max(0) as u32))
    }

    pub fn raw_headers(&self, raw: &[u8]) -> Vec<(String, String)> {
        split_headers(raw).0
    }
}
