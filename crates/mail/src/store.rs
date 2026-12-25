//! SQLite persistence for projects, captured messages, attachments and SMTP attempts.
use crate::mime::{split_headers, ParsedMail};
use crate::validate::{
    activation_links, envelope_only_recipients, extract_codes, inspect_links, reset_links, validate_mail,
};
use crate::*;
use base64::{engine::general_purpose::STANDARD, Engine as _};
use ff_core::{FfError, Result};
use rusqlite::{params, params_from_iter, Connection, OptionalExtension, Row};
use std::fs::{self, File};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

pub const MAX_INLINE_IMAGE_BYTES: usize = 2 << 20;
pub const MAX_TOTAL_INLINE_BYTES: usize = 10 << 20;
pub const MAX_INLINE_IMAGES: usize = 50;
pub const MAX_IMAGE_PREVIEW_BYTES: usize = 8 << 20;
pub const MAX_TEXT_PREVIEW_BYTES: usize = 512 << 10;
pub const MAX_PDF_PREVIEW_BYTES: usize = 20 << 20;
pub const SCHEMA_VERSION: i64 = 1;

/// Escape SQLite LIKE wildcards so searches match `%`, `_` and `\` literally.
pub(crate) fn escape_like(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    for ch in input.chars() {
        match ch {
            '\\' | '%' | '_' => {
                out.push('\\');
                out.push(ch);
            }
            _ => out.push(ch),
        }
    }
    out
}

/// Detect the real content type of bytes using magic signatures instead of trusting MIME headers.
/// Active markup (HTML, SVG, XML) is never promoted to a renderable image type.
pub fn sniff_mime(bytes: &[u8], declared: &str) -> &'static str {
    if bytes.len() >= 8 && bytes.starts_with(b"\x89PNG\r\n\x1a\n") {
        return "image/png";
    }
    if bytes.len() >= 3 && bytes[0] == 0xFF && bytes[1] == 0xD8 && bytes[2] == 0xFF {
        return "image/jpeg";
    }
    if bytes.len() >= 6 && (bytes.starts_with(b"GIF87a") || bytes.starts_with(b"GIF89a")) {
        return "image/gif";
    }
    if bytes.len() >= 12 && bytes.starts_with(b"RIFF") && &bytes[8..12] == b"WEBP" {
        return "image/webp";
    }
    if bytes.len() >= 2 && bytes.starts_with(b"BM") {
        return "image/bmp";
    }
    if bytes.len() >= 5 && bytes.starts_with(b"%PDF-") {
        return "application/pdf";
    }
    let decl = declared.trim().to_ascii_lowercase();
    let sample = &bytes[..bytes.len().min(4096)];
    let looks_text = !sample.contains(&0) && std::str::from_utf8(sample).is_ok();
    if looks_text {
        let trimmed = sample.trim_ascii_start();
        let lower_head = String::from_utf8_lossy(&trimmed[..trimmed.len().min(128)]).to_ascii_lowercase();
        if decl.contains("svg") || lower_head.starts_with("<svg") || lower_head.contains("<svg ") {
            return "image/svg+xml";
        }
        if decl.contains("html")
            || lower_head.starts_with("<!doctype html")
            || lower_head.starts_with("<html")
            || lower_head.starts_with("<script")
        {
            return "text/html";
        }
        if decl == "application/json" || decl.ends_with("+json") {
            return "application/json";
        }
        if decl == "text/csv" {
            return "text/csv";
        }
        if decl.starts_with("text/") || decl == "message/rfc822" || decl.is_empty() {
            return "text/plain";
        }
    }
    "application/octet-stream"
}

pub fn png_data_url(bytes: &[u8]) -> String {
    format!("data:image/png;base64,{}", STANDARD.encode(bytes))
}

fn is_safe_raster(mime: &str) -> bool {
    matches!(
        mime,
        "image/png" | "image/jpeg" | "image/gif" | "image/webp" | "image/bmp"
    )
}

pub const MAX_IMAGE_DIM: u32 = 10_000;
pub const MAX_IMAGE_PIXELS: u64 = 40_000_000;

fn dims_within_budget(w: u32, h: u32) -> bool {
    w > 0
        && h > 0
        && w <= MAX_IMAGE_DIM
        && h <= MAX_IMAGE_DIM
        && (w as u64).saturating_mul(h as u64) <= MAX_IMAGE_PIXELS
}

/// Extract raw header width and height from PNG, GIF, JPEG, BMP, or WebP without decoding pixel buffers.
pub fn raw_image_dimensions(bytes: &[u8], mime: &str) -> Option<(u32, u32)> {
    match mime {
        "image/png" if bytes.len() >= 24 => {
            let w = u32::from_be_bytes([bytes[16], bytes[17], bytes[18], bytes[19]]);
            let h = u32::from_be_bytes([bytes[20], bytes[21], bytes[22], bytes[23]]);
            (w > 0 && h > 0).then_some((w, h))
        }
        "image/gif" if bytes.len() >= 10 => {
            let w = u16::from_le_bytes([bytes[6], bytes[7]]) as u32;
            let h = u16::from_le_bytes([bytes[8], bytes[9]]) as u32;
            (w > 0 && h > 0).then_some((w, h))
        }
        "image/bmp" if bytes.len() >= 26 => {
            let w = i32::from_le_bytes([bytes[18], bytes[19], bytes[20], bytes[21]]).unsigned_abs();
            let h = i32::from_le_bytes([bytes[22], bytes[23], bytes[24], bytes[25]]).unsigned_abs();
            (w > 0 && h > 0).then_some((w, h))
        }
        "image/webp" if bytes.len() >= 30 && bytes.starts_with(b"RIFF") && &bytes[8..12] == b"WEBP" => {
            let chunk = &bytes[12..16];
            if chunk == b"VP8X" && bytes.len() >= 30 {
                let w = 1 + u32::from_le_bytes([bytes[24], bytes[25], bytes[26], 0]);
                let h = 1 + u32::from_le_bytes([bytes[27], bytes[28], bytes[29], 0]);
                (w > 0 && h > 0).then_some((w, h))
            } else if chunk == b"VP8L" && bytes.len() >= 25 && bytes[20] == 0x2F {
                let bits = u32::from_le_bytes([bytes[21], bytes[22], bytes[23], bytes[24]]);
                let w = 1 + (bits & 0x3FFF);
                let h = 1 + ((bits >> 14) & 0x3FFF);
                (w > 0 && h > 0).then_some((w, h))
            } else if chunk == b"VP8 " && bytes.len() >= 30 && bytes[23..26] == [0x9D, 0x01, 0x2A] {
                let w = u16::from_le_bytes([bytes[26], bytes[27]]) as u32 & 0x3FFF;
                let h = u16::from_le_bytes([bytes[28], bytes[29]]) as u32 & 0x3FFF;
                (w > 0 && h > 0).then_some((w, h))
            } else {
                None
            }
        }
        "image/jpeg" => {
            let mut i = 2usize;
            while i + 9 < bytes.len() {
                if bytes[i] != 0xFF {
                    i += 1;
                    continue;
                }
                let marker = bytes[i + 1];
                if marker == 0xD8 || marker == 0xD9 || marker == 0x01 || (0xD0..=0xD7).contains(&marker) {
                    i += 2;
                    continue;
                }
                if i + 4 > bytes.len() {
                    break;
                }
                let len = u16::from_be_bytes([bytes[i + 2], bytes[i + 3]]) as usize;
                if matches!(marker, 0xC0..=0xC3 | 0xC5..=0xC7 | 0xC9..=0xCB | 0xCD..=0xCF) && i + 9 <= bytes.len() {
                    let h = u16::from_be_bytes([bytes[i + 5], bytes[i + 6]]) as u32;
                    let w = u16::from_be_bytes([bytes[i + 7], bytes[i + 8]]) as u32;
                    return (w > 0 && h > 0).then_some((w, h));
                }
                if len < 2 {
                    break;
                }
                i += 2 + len;
            }
            None
        }
        _ => None,
    }
}

/// Extract width and height only when within the safe preview pixel and dimension budget.
pub fn image_dimensions(bytes: &[u8], mime: &str) -> Option<(u32, u32)> {
    raw_image_dimensions(bytes, mime).filter(|&(w, h)| dims_within_budget(w, h))
}

fn check_image_budget(bytes: &[u8], mime: &str) -> std::result::Result<Option<(u32, u32)>, String> {
    match raw_image_dimensions(bytes, mime) {
        Some((w, h)) if dims_within_budget(w, h) => Ok(Some((w, h))),
        Some((w, h)) => Err(format!(
            "Image dimensions ({w}×{h}) exceed the safe preview limit (max {MAX_IMAGE_DIM} px per side and 40 MP). Use Save as… to inspect it."
        )),
        None => Ok(None),
    }
}

/// Process-lifetime OS lock ensuring a single desktop or CLI owner writes to a persistent mailbox.
pub struct MailboxLock {
    _file: File,
}

impl MailboxLock {
    pub fn acquire(dir: &Path) -> Result<Self> {
        let lock_path = dir.join("email-sandbox.lock");
        #[cfg(unix)]
        let file = {
            use std::os::unix::fs::OpenOptionsExt;
            fs::OpenOptions::new()
                .read(true)
                .write(true)
                .create(true)
                .truncate(false)
                .mode(0o600)
                .open(&lock_path)?
        };
        #[cfg(not(unix))]
        let file = fs::OpenOptions::new()
            .read(true)
            .write(true)
            .create(true)
            .truncate(false)
            .open(&lock_path)?;
        file.try_lock().map_err(|e| {
            let reason = match e {
                std::fs::TryLockError::WouldBlock => {
                    "Another QuireHut window or `quirehut-cli mail serve` process already owns this mailbox. Close the other owner, connect to its local API, or use `--temp` for an isolated mailbox.".to_string()
                }
                std::fs::TryLockError::Error(io) => format!("Could not lock the email sandbox folder: {io}"),
            };
            FfError::invalid(reason)
        })?;
        Ok(Self { _file: file })
    }
}

pub fn now_ms() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_millis() as i64
}

fn civil_from_days(days: i64) -> (i64, u32, u32) {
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
    (y, m as u32, d as u32)
}

fn days_from_civil(year: i64, month: u32, day: u32) -> i64 {
    let y = if month <= 2 { year - 1 } else { year };
    let era = y.div_euclid(400);
    let yoe = (y - era * 400) as u64;
    let m_adj = if month > 2 { month - 3 } else { month + 9 } as u64;
    let doy = (153 * m_adj + 2) / 5 + (day as u64) - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146_097 + doe as i64 - 719_468
}

fn days_in_month(year: i64, month: u32) -> u32 {
    let leap = (year % 4 == 0 && year % 100 != 0) || year % 400 == 0;
    match month {
        1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
        4 | 6 | 9 | 11 => 30,
        2 => {
            if leap {
                29
            } else {
                28
            }
        }
        _ => 0,
    }
}

fn mbox_asctime_from_secs(secs: i64) -> String {
    const WEEKDAYS: [&str; 7] = ["Sun", "Mon", "Tue", "Wed", "Thu", "Fri", "Sat"];
    const MONTHS: [&str; 12] = [
        "Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec",
    ];
    let days = secs.div_euclid(86_400);
    let sod = secs.rem_euclid(86_400);
    let (h, mi, s) = (sod / 3600, (sod % 3600) / 60, sod % 60);
    let (y, m, d) = civil_from_days(days);
    // 1970-01-01 (day 0) was a Thursday (index 4).
    let wday = WEEKDAYS[(days + 4).rem_euclid(7) as usize];
    let mon = MONTHS[(m - 1) as usize];
    format!("{wday} {mon} {d:2} {h:02}:{mi:02}:{s:02} {y:04}")
}

fn parse_iso_utc_secs(s: &str) -> Option<i64> {
    let b = s.trim().as_bytes();
    if b.len() < 20 {
        return None;
    }
    if b[4] != b'-' || b[7] != b'-' || !matches!(b[10], b'T' | b't' | b' ') || b[13] != b':' || b[16] != b':' {
        return None;
    }
    let parse_u32 = |slice: &[u8]| -> Option<u32> {
        let mut val = 0u32;
        for &c in slice {
            if !c.is_ascii_digit() {
                return None;
            }
            val = val.checked_mul(10)?.checked_add((c - b'0') as u32)?;
        }
        Some(val)
    };
    let year = parse_u32(&b[0..4])? as i64;
    let month = parse_u32(&b[5..7])?;
    let day = parse_u32(&b[8..10])?;
    let hour = parse_u32(&b[11..13])? as i64;
    let min = parse_u32(&b[14..16])? as i64;
    let sec = parse_u32(&b[17..19])? as i64;
    if !(1..=12).contains(&month) || !(1..=days_in_month(year, month)).contains(&day) {
        return None;
    }
    if hour > 23 || min > 59 || sec > 59 {
        return None;
    }
    let mut i = 19;
    if i < b.len() && b[i] == b'.' {
        i += 1;
        let frac_start = i;
        while i < b.len() && b[i].is_ascii_digit() {
            i += 1;
        }
        if i == frac_start {
            return None;
        }
    }
    let tz = &b[i..];
    let offset_secs: i64 = if tz == b"Z" || tz == b"z" {
        0
    } else if tz.len() == 6 && matches!(tz[0], b'+' | b'-') && tz[3] == b':' {
        let oh = parse_u32(&tz[1..3])? as i64;
        let om = parse_u32(&tz[4..6])? as i64;
        if oh > 23 || om > 59 {
            return None;
        }
        let mag = oh * 3600 + om * 60;
        if tz[0] == b'+' {
            mag
        } else {
            -mag
        }
    } else {
        return None;
    };
    let days = days_from_civil(year, month, day);
    let local_secs = days.checked_mul(86_400)? + hour * 3600 + min * 60 + sec;
    local_secs.checked_sub(offset_secs)
}

/// Format a message timestamp as an RFC 4155 UTC `asctime` date for the mbox `From ` line.
fn format_mbox_date(received_at: &str, fallback_at_ms: i64) -> String {
    let secs = parse_iso_utc_secs(received_at).unwrap_or_else(|| fallback_at_ms.div_euclid(1000));
    mbox_asctime_from_secs(secs)
}

pub fn iso_ms(ms: i64) -> String {
    let secs = ms.div_euclid(1000);
    let millis = ms.rem_euclid(1000);
    let days = secs.div_euclid(86_400);
    let sod = secs.rem_euclid(86_400);
    let (h, mi, s) = (sod / 3600, (sod % 3600) / 60, sod % 60);
    let (y, m, d) = civil_from_days(days);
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
    _lock: MailboxLock,
}

fn ensure_column(conn: &Connection, table: &str, col: &str, def: &str) -> Result<()> {
    let mut stmt = conn.prepare(&format!("PRAGMA table_info({table})")).map_err(db_err)?;
    let exists = stmt
        .query_map([], |r| r.get::<_, String>(1))
        .map_err(db_err)?
        .any(|r| r.is_ok_and(|name| name == col));
    if !exists {
        conn.execute(&format!("ALTER TABLE {table} ADD COLUMN {col} {def}"), [])
            .map_err(db_err)?;
    }
    Ok(())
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
            let dir_meta = fs::symlink_metadata(dir)?;
            if !dir_meta.is_dir() {
                return Err(FfError::invalid("Choose a private mail folder."));
            }
            // Only remove group/other bits; never add write permissions back to a read-only folder.
            let dir_mode = dir_meta.permissions().mode() & 0o777;
            if dir_mode & 0o077 != 0 {
                fs::set_permissions(dir, fs::Permissions::from_mode(dir_mode & 0o700))?;
            }
            if (dir_mode & 0o300) != 0o300 {
                return Err(FfError::invalid(
                    "Email sandbox storage folder is read-only. Choose a writable private folder or restore permissions.",
                ));
            }
            for suffix in ["", "-shm", "-wal", "-journal"] {
                let file = dir.join(format!("email-sandbox.sqlite{suffix}"));
                match fs::symlink_metadata(&file) {
                    Ok(m) if m.is_file() && m.nlink() == 1 => {
                        let fmode = m.permissions().mode() & 0o777;
                        if fmode & 0o077 != 0 {
                            fs::set_permissions(&file, fs::Permissions::from_mode(fmode & 0o600))?;
                        }
                        if suffix.is_empty() && (fmode & 0o600) != 0o600 {
                            return Err(FfError::invalid(
                                "Email sandbox database is read-only and was left untouched.",
                            ));
                        }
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
        let lock = MailboxLock::acquire(dir)?;
        let existed_non_empty = fs::metadata(&path).is_ok_and(|m| m.len() > 0);
        let conn = Connection::open(&path).map_err(db_err)?;
        conn.busy_timeout(std::time::Duration::from_secs(5)).map_err(db_err)?;
        if existed_non_empty {
            let check: String = conn.query_row("PRAGMA quick_check(1)", [], |r| r.get(0)).map_err(|e| {
                FfError::damaged(format!(
                    "email sandbox database could not be verified (it was left untouched): {e}"
                ))
            })?;
            if !check.eq_ignore_ascii_case("ok") {
                return Err(FfError::damaged(format!(
                    "email sandbox database appears damaged (it was left untouched): {check}"
                )));
            }
        }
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
               api_enabled INTEGER NOT NULL DEFAULT 1,
               auth_required INTEGER NOT NULL DEFAULT 0,
               smtp_user TEXT NOT NULL DEFAULT '',
               smtp_password TEXT NOT NULL DEFAULT '',
               auto_start INTEGER NOT NULL DEFAULT 0,
               retention_days INTEGER NOT NULL DEFAULT 0,
               max_messages INTEGER NOT NULL DEFAULT 0,
               max_bytes INTEGER NOT NULL DEFAULT 0,
               max_attempts INTEGER NOT NULL DEFAULT 0,
               protect_starred INTEGER NOT NULL DEFAULT 1,
               notifications INTEGER NOT NULL DEFAULT 0,
               notification_details INTEGER NOT NULL DEFAULT 0,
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
             CREATE INDEX IF NOT EXISTS idx_messages_project_id ON messages(project_id, id DESC);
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
             CREATE INDEX IF NOT EXISTS idx_attempts_project_at ON attempts(project_id, at_ms DESC);
             CREATE TABLE IF NOT EXISTS meta (
               key TEXT PRIMARY KEY,
               value TEXT NOT NULL
             );",
        )
        .map_err(db_err)?;
        // Versioned transactional migrations preserve existing data on upgrades.
        let version: i64 = conn
            .query_row("PRAGMA user_version", [], |r| r.get(0))
            .map_err(db_err)?;
        if version < SCHEMA_VERSION {
            let tx = conn.unchecked_transaction().map_err(db_err)?;
            ensure_column(&tx, "projects", "api_enabled", "INTEGER NOT NULL DEFAULT 1")?;
            ensure_column(&tx, "projects", "max_bytes", "INTEGER NOT NULL DEFAULT 0")?;
            ensure_column(&tx, "projects", "max_attempts", "INTEGER NOT NULL DEFAULT 0")?;
            ensure_column(&tx, "projects", "protect_starred", "INTEGER NOT NULL DEFAULT 1")?;
            ensure_column(&tx, "projects", "notification_details", "INTEGER NOT NULL DEFAULT 0")?;
            ensure_column(&tx, "messages", "uncertain_codes_json", "TEXT NOT NULL DEFAULT '[]'")?;
            ensure_column(&tx, "messages", "parse_warnings_json", "TEXT NOT NULL DEFAULT '[]'")?;
            // Seed monotonic message boundary from both messages and sqlite_sequence.
            let max_msg: i64 = tx
                .query_row("SELECT COALESCE(MAX(id), 0) FROM messages", [], |r| r.get(0))
                .unwrap_or(0);
            let seq_msg: i64 = tx
                .query_row(
                    "SELECT COALESCE(seq, 0) FROM sqlite_sequence WHERE name = 'messages'",
                    [],
                    |r| r.get(0),
                )
                .unwrap_or(0);
            let high = max_msg.max(seq_msg);
            tx.execute(
                "INSERT INTO meta (key, value) VALUES ('last_message_id', ?1)
                 ON CONFLICT(key) DO UPDATE SET value = MAX(CAST(value AS INTEGER), CAST(excluded.value AS INTEGER))",
                [high.to_string()],
            )
            .map_err(db_err)?;
            tx.execute(&format!("PRAGMA user_version = {SCHEMA_VERSION}"), [])
                .map_err(db_err)?;
            tx.commit().map_err(db_err)?;
        } else {
            // Even on current schema, make sure additive columns exist if an older v1 missed them.
            ensure_column(&conn, "messages", "uncertain_codes_json", "TEXT NOT NULL DEFAULT '[]'")?;
            ensure_column(&conn, "messages", "parse_warnings_json", "TEXT NOT NULL DEFAULT '[]'")?;
        }
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            for suffix in ["", "-shm", "-wal", "-journal"] {
                let file = dir.join(format!("email-sandbox.sqlite{suffix}"));
                if let Ok(m) = fs::symlink_metadata(&file) {
                    if m.is_file() {
                        let _ = fs::set_permissions(&file, fs::Permissions::from_mode(0o600));
                    }
                }
            }
        }
        Ok(Self {
            conn,
            path,
            _lock: lock,
        })
    }

    pub fn path(&self) -> &Path {
        &self.path
    }

    pub fn projects(&self) -> Result<Vec<MailProject>> {
        let mut stmt = self
            .conn
            .prepare(
                "SELECT id, name, color, smtp_host, smtp_port, api_host, api_port, api_enabled, auth_required, smtp_user,
                        smtp_password, auto_start, retention_days, max_messages, max_bytes, max_attempts,
                        protect_starred, notifications, notification_details,
                        routing_rules_json, simulations_json FROM projects ORDER BY name COLLATE NOCASE",
            )
            .map_err(db_err)?;
        let rows = stmt
            .query_map([], |row| {
                let rules: String = row.get(19)?;
                let sims: String = row.get(20)?;
                Ok(MailProject {
                    id: row.get(0)?,
                    name: row.get(1)?,
                    color: row.get(2)?,
                    smtp_host: row.get(3)?,
                    smtp_port: row.get::<_, i64>(4)? as u16,
                    api_host: row.get(5)?,
                    api_port: row.get::<_, i64>(6)? as u16,
                    api_enabled: row.get::<_, i64>(7)? != 0,
                    auth_required: row.get::<_, i64>(8)? != 0,
                    smtp_user: row.get(9)?,
                    smtp_password: row.get(10)?,
                    auto_start: row.get::<_, i64>(11)? != 0,
                    retention_days: row.get::<_, i64>(12)? as u32,
                    max_messages: row.get::<_, i64>(13)? as u32,
                    max_bytes: row.get::<_, i64>(14)?.max(0) as u64,
                    max_attempts: row.get::<_, i64>(15)?.max(0) as u32,
                    protect_starred: row.get::<_, i64>(16)? != 0,
                    notifications: row.get::<_, i64>(17)? != 0,
                    notification_details: row.get::<_, i64>(18)? != 0,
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
                "INSERT INTO projects (id, name, color, smtp_host, smtp_port, api_host, api_port, api_enabled, auth_required,
                    smtp_user, smtp_password, auto_start, retention_days, max_messages, max_bytes, max_attempts,
                    protect_starred, notifications, notification_details, routing_rules_json, simulations_json)
                 VALUES (?1,?2,?3,?4,?5,?6,?7,?8,?9,?10,?11,?12,?13,?14,?15,?16,?17,?18,?19,?20,?21)
                 ON CONFLICT(id) DO UPDATE SET
                    name=excluded.name, color=excluded.color, smtp_host=excluded.smtp_host,
                    smtp_port=excluded.smtp_port, api_host=excluded.api_host, api_port=excluded.api_port,
                    api_enabled=excluded.api_enabled, auth_required=excluded.auth_required,
                    smtp_user=excluded.smtp_user, smtp_password=excluded.smtp_password,
                    auto_start=excluded.auto_start, retention_days=excluded.retention_days,
                    max_messages=excluded.max_messages, max_bytes=excluded.max_bytes,
                    max_attempts=excluded.max_attempts, protect_starred=excluded.protect_starred,
                    notifications=excluded.notifications, notification_details=excluded.notification_details,
                    routing_rules_json=excluded.routing_rules_json, simulations_json=excluded.simulations_json",
                params![
                    p.id,
                    p.name.trim(),
                    p.color,
                    p.smtp_host.trim(),
                    p.smtp_port as i64,
                    p.api_host.trim(),
                    p.api_port as i64,
                    p.api_enabled as i64,
                    p.auth_required as i64,
                    p.smtp_user,
                    p.smtp_password,
                    p.auto_start as i64,
                    p.retention_days as i64,
                    p.max_messages as i64,
                    p.max_bytes as i64,
                    p.max_attempts as i64,
                    p.protect_starred as i64,
                    p.notifications as i64,
                    p.notification_details as i64,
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
        let (codes, uncertain_codes) = extract_codes(parsed);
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
                codes_json, uncertain_codes_json, reset_links_json, activation_links_json, parse_warnings_json, fingerprint)
             VALUES (?1,?2,?3,?4,?5,?6,?7,?8,?9,?10,?11,?12,?13,0,0,?14,?15,?16,?17,?18,?19,?20,?21,?22,?23,?24,?25,?26,?27,?28,?29,?30,?31,?32,?33,?34,?35,?36,?37)",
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
                serde_json::to_string(&uncertain_codes).unwrap_or_else(|_| "[]".into()),
                serde_json::to_string(&resets).unwrap_or_else(|_| "[]".into()),
                serde_json::to_string(&activations).unwrap_or_else(|_| "[]".into()),
                serde_json::to_string(&parsed.parse_warnings).unwrap_or_else(|_| "[]".into()),
                parsed.fingerprint,
            ],
        )
        .map_err(db_err)?;
        let id = tx.last_insert_rowid();
        tx.execute(
            "INSERT INTO meta (key, value) VALUES ('last_message_id', ?1)
             ON CONFLICT(key) DO UPDATE SET value = MAX(CAST(value AS INTEGER), CAST(excluded.value AS INTEGER))",
            [id.to_string()],
        )
        .map_err(db_err)?;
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
        let detail = self.message_with_options(&project.id, id, false, false)?;
        self.cleanup(project)?;
        Ok((detail.message, validation))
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
        let sql = format!(
            "SELECT {SUMMARY_COLS}, raw, headers_json, text_body, html_body, envelope_json, links_json, validation_json,
                    codes_json, uncertain_codes_json, reset_links_json, activation_links_json, parse_warnings_json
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
                let uncertain_codes_json: String = row.get(35)?;
                let reset_json: String = row.get(36)?;
                let activation_json: String = row.get(37)?;
                let parse_warnings_json: String = row.get(38)?;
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
                    uncertain_codes_json,
                    reset_json,
                    activation_json,
                    parse_warnings_json,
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
            uncertain_codes_json,
            reset_json,
            activation_json,
            parse_warnings_json,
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
        let attachments = self.attachments_with_options(project_id, id, include_inline_data)?;
        let envelope: MailEnvelope = serde_json::from_str(&envelope_json).unwrap_or(MailEnvelope {
            helo: String::new(),
            from: message.envelope_from.clone(),
            to: message.envelope_to.clone(),
            remote_addr: String::new(),
            auth_user: String::new(),
            received_at: message.received_at.clone(),
            tls: false,
        });
        let envelope_only = envelope_only_recipients(&envelope.to, &message.to, &message.cc, &message.bcc);
        Ok(MailMessageDetail {
            message,
            text,
            html,
            raw: String::from_utf8_lossy(&raw).into_owned(),
            headers: serde_json::from_str(&headers_json).unwrap_or_default(),
            attachments,
            links: serde_json::from_str(&links_json).unwrap_or_default(),
            envelope,
            envelope_only_recipients: envelope_only,
            validation: serde_json::from_str(&validation_json).unwrap_or_default(),
            verification_codes: serde_json::from_str(&codes_json).unwrap_or_default(),
            uncertain_codes: serde_json::from_str(&uncertain_codes_json).unwrap_or_default(),
            reset_links: serde_json::from_str(&reset_json).unwrap_or_default(),
            activation_links: serde_json::from_str(&activation_json).unwrap_or_default(),
            parse_warnings: serde_json::from_str(&parse_warnings_json).unwrap_or_default(),
        })
    }

    pub fn attachments(&self, project_id: &str, id: i64) -> Result<Vec<MailAttachment>> {
        self.attachments_with_options(project_id, id, true)
    }

    pub fn attachments_with_options(
        &self,
        project_id: &str,
        id: i64,
        include_inline_data: bool,
    ) -> Result<Vec<MailAttachment>> {
        let sql = if include_inline_data {
            "SELECT a.idx, a.filename, a.content_type, a.size, a.content_id, a.inline, a.data
             FROM attachments a JOIN messages m ON m.id = a.message_id
             WHERE m.project_id = ?1 AND a.message_id = ?2 ORDER BY a.idx"
        } else {
            "SELECT a.idx, a.filename, a.content_type, a.size, a.content_id, a.inline, X''
             FROM attachments a JOIN messages m ON m.id = a.message_id
             WHERE m.project_id = ?1 AND a.message_id = ?2 ORDER BY a.idx"
        };
        let mut stmt = self.conn.prepare(sql).map_err(db_err)?;
        let mut total_inline = 0usize;
        let mut count_inline = 0usize;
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
                let data_url = if include_inline_data
                    && inline
                    && count_inline < MAX_INLINE_IMAGES
                    && !data.is_empty()
                    && data.len() <= MAX_INLINE_IMAGE_BYTES
                    && total_inline + data.len() <= MAX_TOTAL_INLINE_BYTES
                {
                    let detected = sniff_mime(&data, &content_type);
                    if is_safe_raster(detected) && check_image_budget(&data, detected).is_ok() {
                        total_inline += data.len();
                        count_inline += 1;
                        Some(format!("data:{detected};base64,{}", STANDARD.encode(&data)))
                    } else {
                        None
                    }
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

    /// Lazily load approved inline raster images with magic-byte sniffing and strict budgets.
    pub fn inline_images(&self, project_id: &str, id: i64) -> Result<Vec<MailInlineImage>> {
        let mut stmt = self
            .conn
            .prepare(
                "SELECT a.idx, a.content_id, a.content_type, a.size, a.inline, a.data
                 FROM attachments a JOIN messages m ON m.id = a.message_id
                 WHERE m.project_id = ?1 AND a.message_id = ?2 AND (a.inline = 1 OR a.content_id != '')
                 ORDER BY a.idx",
            )
            .map_err(db_err)?;
        let mut total_bytes = 0usize;
        let mut count = 0usize;
        let rows = stmt
            .query_map(params![project_id, id], |row| {
                let idx: i64 = row.get(0)?;
                let content_id: String = row.get(1)?;
                let content_type: String = row.get(2)?;
                let size: i64 = row.get(3)?;
                let _inline: i64 = row.get(4)?;
                let data: Vec<u8> = row.get(5)?;
                let detected = sniff_mime(&data, &content_type).to_string();
                let (data_url, reason) = if !is_safe_raster(&detected) {
                    (
                        None,
                        Some(format!(
                            "Blocked non-raster content ({detected}). Save it to inspect safely."
                        )),
                    )
                } else if let Err(msg) = check_image_budget(&data, &detected) {
                    (None, Some(msg))
                } else if count >= MAX_INLINE_IMAGES {
                    (
                        None,
                        Some("Too many embedded images in this message (limit 50).".into()),
                    )
                } else if data.len() > MAX_INLINE_IMAGE_BYTES {
                    (
                        None,
                        Some(format!(
                            "Embedded image exceeds the 2 MiB inline preview limit ({} bytes).",
                            data.len()
                        )),
                    )
                } else if total_bytes + data.len() > MAX_TOTAL_INLINE_BYTES {
                    (
                        None,
                        Some("Total embedded images exceed the 10 MiB preview budget.".into()),
                    )
                } else {
                    total_bytes += data.len();
                    count += 1;
                    (Some(format!("data:{detected};base64,{}", STANDARD.encode(&data))), None)
                };
                Ok(MailInlineImage {
                    index: idx as u32,
                    content_id,
                    content_type,
                    detected_type: detected,
                    size: size.max(0) as u64,
                    data_url,
                    reason,
                })
            })
            .map_err(db_err)?;
        let mut out = Vec::new();
        for r in rows {
            out.push(r.map_err(db_err)?);
        }
        Ok(out)
    }

    /// Return a safe, bounded preview descriptor for a single attachment scoped to project and message.
    pub fn attachment_preview(&self, project_id: &str, id: i64, index: u32) -> Result<MailAttachmentPreview> {
        let (filename, content_type, inline, data): (String, String, bool, Vec<u8>) = self
            .conn
            .query_row(
                "SELECT a.filename, a.content_type, a.inline, a.data
                 FROM attachments a JOIN messages m ON m.id = a.message_id
                 WHERE m.project_id = ?1 AND a.message_id = ?2 AND a.idx = ?3",
                params![project_id, id, index as i64],
                |row| Ok((row.get(0)?, row.get(1)?, row.get::<_, i64>(2)? != 0, row.get(3)?)),
            )
            .optional()
            .map_err(db_err)?
            .ok_or_else(|| FfError::invalid("that attachment is no longer available"))?;
        let detected = sniff_mime(&data, &content_type);
        let size = data.len() as u64;
        if detected == "image/svg+xml" {
            return Ok(MailAttachmentPreview {
                index,
                filename,
                content_type,
                detected_type: detected.into(),
                size,
                inline,
                preview_kind: "none".into(),
                data_url: None,
                text_preview: None,
                width: None,
                height: None,
                truncated: false,
                reason: Some("SVG files can contain active markup and are kept save-only.".into()),
            });
        }
        if detected == "text/html" {
            return Ok(MailAttachmentPreview {
                index,
                filename,
                content_type,
                detected_type: detected.into(),
                size,
                inline,
                preview_kind: "none".into(),
                data_url: None,
                text_preview: None,
                width: None,
                height: None,
                truncated: false,
                reason: Some("HTML attachments are kept save-only instead of rendered.".into()),
            });
        }
        if is_safe_raster(detected) {
            if data.len() > MAX_IMAGE_PREVIEW_BYTES {
                return Ok(MailAttachmentPreview {
                    index,
                    filename,
                    content_type,
                    detected_type: detected.into(),
                    size,
                    inline,
                    preview_kind: "none".into(),
                    data_url: None,
                    text_preview: None,
                    width: None,
                    height: None,
                    truncated: false,
                    reason: Some("Image is larger than the 8 MiB preview limit. Use Save as… to inspect it.".into()),
                });
            }
            let dims = match check_image_budget(&data, detected) {
                Ok(d) => d,
                Err(reason) => {
                    return Ok(MailAttachmentPreview {
                        index,
                        filename,
                        content_type,
                        detected_type: detected.into(),
                        size,
                        inline,
                        preview_kind: "none".into(),
                        data_url: None,
                        text_preview: None,
                        width: None,
                        height: None,
                        truncated: false,
                        reason: Some(reason),
                    });
                }
            };
            return Ok(MailAttachmentPreview {
                index,
                filename,
                content_type,
                detected_type: detected.into(),
                size,
                inline,
                preview_kind: "image".into(),
                data_url: Some(format!("data:{detected};base64,{}", STANDARD.encode(&data))),
                text_preview: None,
                width: dims.map(|d| d.0),
                height: dims.map(|d| d.1),
                truncated: false,
                reason: None,
            });
        }
        if detected == "application/pdf" {
            if data.len() > MAX_PDF_PREVIEW_BYTES {
                return Ok(MailAttachmentPreview {
                    index,
                    filename,
                    content_type,
                    detected_type: detected.into(),
                    size,
                    inline,
                    preview_kind: "none".into(),
                    data_url: None,
                    text_preview: None,
                    width: None,
                    height: None,
                    truncated: false,
                    reason: Some("PDF is larger than the 20 MiB preview limit. Use Save as… to open it.".into()),
                });
            }
            return Ok(MailAttachmentPreview {
                index,
                filename,
                content_type,
                detected_type: detected.into(),
                size,
                inline,
                preview_kind: "pdf".into(),
                data_url: None,
                text_preview: None,
                width: None,
                height: None,
                truncated: false,
                reason: None,
            });
        }
        let lower_name = filename.to_ascii_lowercase();
        let is_json = detected == "application/json" || (detected == "text/plain" && lower_name.ends_with(".json"));
        let is_csv = detected == "text/csv" || (detected == "text/plain" && lower_name.ends_with(".csv"));
        if matches!(detected, "text/plain" | "application/json" | "text/csv") {
            let truncated = data.len() > MAX_TEXT_PREVIEW_BYTES;
            let slice = &data[..data.len().min(MAX_TEXT_PREVIEW_BYTES)];
            let raw_text = String::from_utf8_lossy(slice).into_owned();
            let text_preview = if is_json && !truncated {
                serde_json::from_str::<serde_json::Value>(&raw_text)
                    .ok()
                    .and_then(|v| serde_json::to_string_pretty(&v).ok())
                    .unwrap_or(raw_text)
            } else {
                raw_text
            };
            let kind = if is_json {
                "json"
            } else if is_csv {
                "csv"
            } else {
                "text"
            };
            return Ok(MailAttachmentPreview {
                index,
                filename,
                content_type,
                detected_type: detected.into(),
                size,
                inline,
                preview_kind: kind.into(),
                data_url: None,
                text_preview: Some(text_preview),
                width: None,
                height: None,
                truncated,
                reason: truncated.then(|| "Showing the first 512 KiB. Use Save as… for the complete file.".into()),
            });
        }
        Ok(MailAttachmentPreview {
            index,
            filename,
            content_type,
            detected_type: detected.into(),
            size,
            inline,
            preview_kind: "none".into(),
            data_url: None,
            text_preview: None,
            width: None,
            height: None,
            truncated: false,
            reason: Some("This file type cannot be previewed safely inside the sandbox. Use Save as… instead.".into()),
        })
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

    pub fn checkpoint(&self, project_id: &str) -> Result<MailCheckpoint> {
        let meta_last: i64 = self
            .conn
            .query_row("SELECT value FROM meta WHERE key = 'last_message_id'", [], |r| {
                r.get::<_, String>(0)
            })
            .optional()
            .map_err(db_err)?
            .and_then(|s| s.parse().ok())
            .unwrap_or(0);
        let max_id: i64 = self
            .conn
            .query_row("SELECT COALESCE(MAX(id), 0) FROM messages", [], |r| r.get(0))
            .map_err(db_err)?;
        let last_id = meta_last.max(max_id);
        Ok(MailCheckpoint {
            project_id: project_id.to_string(),
            last_id,
            next_after_id: last_id,
        })
    }

    pub fn list_messages(&self, project_id: &str, q: &MailInboxQuery) -> Result<MailInboxPage> {
        let mut where_parts = vec!["project_id = ?".to_string()];
        let mut values: Vec<rusqlite::types::Value> = vec![project_id.to_string().into()];
        if let Some(after) = q.after_id {
            where_parts.push("id > ?".into());
            values.push(after.into());
        }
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
            where_parts.push("tags_json LIKE ? ESCAPE '\\'".into());
            values.push(format!("%\"{}\"%", escape_like(&q.tag.trim().replace('"', ""))).into());
        }
        if !q.from.trim().is_empty() {
            where_parts.push("lower(from_address || ' ' || from_name) LIKE ? ESCAPE '\\'".into());
            values.push(format!("%{}%", escape_like(&q.from.trim().to_ascii_lowercase())).into());
        }
        if !q.subject.trim().is_empty() {
            where_parts.push("lower(subject) LIKE ? ESCAPE '\\'".into());
            values.push(format!("%{}%", escape_like(&q.subject.trim().to_ascii_lowercase())).into());
        }
        if !q.envelope_to.trim().is_empty() {
            let exact = q.envelope_to.trim().to_ascii_lowercase();
            where_parts.push("EXISTS (SELECT 1 FROM json_each(envelope_to_json) WHERE lower(value) = ?)".into());
            values.push(exact.into());
        }
        if !q.header_name.trim().is_empty() {
            let name = q.header_name.trim().to_ascii_lowercase();
            if q.header_value.trim().is_empty() {
                where_parts.push(
                    "EXISTS (SELECT 1 FROM json_each(headers_json) WHERE lower(json_extract(value, '$.name')) = ?)"
                        .into(),
                );
                values.push(name.into());
            } else {
                where_parts.push(
                    "EXISTS (SELECT 1 FROM json_each(headers_json) WHERE lower(json_extract(value, '$.name')) = ? AND lower(json_extract(value, '$.value')) = ?)"
                        .into(),
                );
                values.push(name.into());
                values.push(q.header_value.trim().to_ascii_lowercase().into());
            }
        }
        if !q.search.trim().is_empty() {
            let needle = format!("%{}%", escape_like(&q.search.trim().to_ascii_lowercase()));
            where_parts.push(
                "(lower(subject) LIKE ? ESCAPE '\\' OR lower(from_address) LIKE ? ESCAPE '\\' OR lower(from_name) LIKE ? ESCAPE '\\' OR lower(to_json) LIKE ? ESCAPE '\\' OR lower(preview) LIKE ? ESCAPE '\\' OR lower(text_body) LIKE ? ESCAPE '\\')"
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

    #[allow(clippy::too_many_arguments)]
    pub fn find_matching_filtered(
        &self,
        project_id: &str,
        contains: &str,
        subject: &str,
        from: &str,
        to: &str,
        after_id: Option<i64>,
        envelope_to: &str,
        header_name: &str,
        header_value: &str,
    ) -> Result<Option<MailMessage>> {
        let mut parts = vec!["project_id = ?".to_string()];
        let mut values: Vec<rusqlite::types::Value> = vec![project_id.to_string().into()];
        if let Some(after) = after_id {
            parts.push("id > ?".into());
            values.push(after.into());
        }
        if !subject.trim().is_empty() {
            parts.push("lower(subject) LIKE ? ESCAPE '\\'".into());
            values.push(format!("%{}%", escape_like(&subject.trim().to_ascii_lowercase())).into());
        }
        if !from.trim().is_empty() {
            parts.push("lower(from_address) LIKE ? ESCAPE '\\'".into());
            values.push(format!("%{}%", escape_like(&from.trim().to_ascii_lowercase())).into());
        }
        if !to.trim().is_empty() {
            parts.push("lower(to_json) LIKE ? ESCAPE '\\'".into());
            values.push(format!("%{}%", escape_like(&to.trim().to_ascii_lowercase())).into());
        }
        if !envelope_to.trim().is_empty() {
            parts.push("EXISTS (SELECT 1 FROM json_each(envelope_to_json) WHERE lower(value) = ?)".into());
            values.push(envelope_to.trim().to_ascii_lowercase().into());
        }
        if !header_name.trim().is_empty() {
            let name = header_name.trim().to_ascii_lowercase();
            if header_value.trim().is_empty() {
                parts.push(
                    "EXISTS (SELECT 1 FROM json_each(headers_json) WHERE lower(json_extract(value, '$.name')) = ?)"
                        .into(),
                );
                values.push(name.into());
            } else {
                parts.push(
                    "EXISTS (SELECT 1 FROM json_each(headers_json) WHERE lower(json_extract(value, '$.name')) = ? AND lower(json_extract(value, '$.value')) = ?)"
                        .into(),
                );
                values.push(name.into());
                values.push(header_value.trim().to_ascii_lowercase().into());
            }
        }
        if !contains.trim().is_empty() {
            let n = format!("%{}%", escape_like(&contains.trim().to_ascii_lowercase()));
            parts.push(
                "(lower(text_body) LIKE ? ESCAPE '\\' OR lower(html_body) LIKE ? ESCAPE '\\' OR lower(preview) LIKE ? ESCAPE '\\')"
                    .into(),
            );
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

    pub fn find_matching(
        &self,
        project_id: &str,
        contains: &str,
        subject: &str,
        from: &str,
        to: &str,
    ) -> Result<Option<MailMessage>> {
        self.find_matching_filtered(project_id, contains, subject, from, to, None, "", "", "")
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

    pub fn clear_attempts(&self, project_id: &str) -> Result<u32> {
        let count = self
            .conn
            .execute("DELETE FROM attempts WHERE project_id = ?1", [project_id])
            .map_err(db_err)?;
        Ok(count as u32)
    }

    /// Stream a stable snapshot of a project's messages into an mbox writer without buffering all bodies in memory.
    pub fn export_mbox_to_writer(&self, project_id: &str, writer: &mut impl Write) -> Result<u32> {
        let snapshot_max_id: i64 = self
            .conn
            .query_row(
                "SELECT COALESCE(MAX(id), 0) FROM messages WHERE project_id = ?1",
                [project_id],
                |r| r.get(0),
            )
            .map_err(db_err)?;
        let mut cursor = 0i64;
        let mut written = 0u32;
        loop {
            let batch: Vec<(i64, String, String, i64, Vec<u8>)> = {
                let mut stmt = self
                    .conn
                    .prepare(
                        "SELECT id, envelope_from, received_at, at_ms, raw FROM messages
                         WHERE project_id = ?1 AND id > ?2 AND id <= ?3
                         ORDER BY id ASC LIMIT 200",
                    )
                    .map_err(db_err)?;
                let rows = stmt
                    .query_map(params![project_id, cursor, snapshot_max_id], |r| {
                        Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?))
                    })
                    .map_err(db_err)?;
                let mut list = Vec::new();
                for r in rows {
                    list.push(r.map_err(db_err)?);
                }
                list
            };
            if batch.is_empty() {
                break;
            }
            for (id, env_from, received_at, at_ms, raw) in batch {
                cursor = id;
                let from_token = if env_from.trim().is_empty() {
                    "MAILER-DAEMON"
                } else {
                    env_from.trim()
                };
                let mbox_date = format_mbox_date(&received_at, at_ms);
                writer.write_all(b"From ")?;
                writer.write_all(from_token.as_bytes())?;
                writer.write_all(b" ")?;
                writer.write_all(mbox_date.as_bytes())?;
                writer.write_all(b"\r\n")?;
                for line in raw.split_inclusive(|b| *b == b'\n') {
                    // RFC 4155 / mboxrd-compatible escaping for lines starting with "From " or ">*From ".
                    let mut p = 0;
                    while p < line.len() && line[p] == b'>' {
                        p += 1;
                    }
                    if line[p..].starts_with(b"From ") {
                        writer.write_all(b">")?;
                    }
                    writer.write_all(line)?;
                }
                if !raw.ends_with(b"\n") {
                    writer.write_all(b"\r\n")?;
                }
                writer.write_all(b"\r\n")?;
                written += 1;
            }
        }
        writer.flush()?;
        Ok(written)
    }

    fn retention_victims(
        &self,
        project_id: &str,
        retention_days: u32,
        max_messages: u32,
        max_bytes: u64,
        protect_starred: bool,
    ) -> Result<(Vec<i64>, u64, u32)> {
        let mut stmt = self
            .conn
            .prepare(
                "SELECT id, at_ms, size, starred FROM messages
                 WHERE project_id = ?1 ORDER BY at_ms DESC, id DESC",
            )
            .map_err(db_err)?;
        let rows: Vec<(i64, i64, u64, bool)> = stmt
            .query_map([project_id], |r| {
                Ok((
                    r.get(0)?,
                    r.get(1)?,
                    r.get::<_, i64>(2)?.max(0) as u64,
                    r.get::<_, i64>(3)? != 0,
                ))
            })
            .map_err(db_err)?
            .collect::<std::result::Result<Vec<_>, _>>()
            .map_err(db_err)?;
        let cutoff = (retention_days > 0).then(|| now_ms() - retention_days as i64 * 86_400_000);
        let mut victims = Vec::new();
        let mut victim_bytes = 0u64;
        let mut protected = 0u32;
        let mut kept_count = 0u32;
        let mut kept_bytes = 0u64;
        for (id, at_ms, size, starred) in rows {
            let over_age = cutoff.is_some_and(|c| at_ms < c);
            let over_count = max_messages > 0 && kept_count >= max_messages;
            let over_bytes = max_bytes > 0 && kept_bytes.saturating_add(size) > max_bytes && kept_count > 0;
            if over_age || over_count || over_bytes {
                if protect_starred && starred {
                    protected += 1;
                    kept_count += 1;
                    kept_bytes = kept_bytes.saturating_add(size);
                } else {
                    victims.push(id);
                    victim_bytes = victim_bytes.saturating_add(size);
                }
            } else {
                kept_count += 1;
                kept_bytes = kept_bytes.saturating_add(size);
            }
        }
        Ok((victims, victim_bytes, protected))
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
        let (victims, victim_bytes, protected) =
            self.retention_victims(project_id, retention_days, max_messages, max_bytes, protect_starred)?;
        let will_trim_attempts = if max_attempts > 0 {
            let count: i64 = self
                .conn
                .query_row(
                    "SELECT COUNT(*) FROM attempts WHERE project_id = ?1",
                    [project_id],
                    |r| r.get(0),
                )
                .map_err(db_err)?;
            (count.max(0) as u32).saturating_sub(max_attempts)
        } else {
            0
        };
        Ok(MailRetentionPreview {
            will_delete_count: victims.len() as u32,
            will_delete_bytes: victim_bytes,
            protected_starred: protected,
            will_trim_attempts,
        })
    }

    pub fn cleanup(&self, project: &MailProject) -> Result<u32> {
        let (victims, _, _) = self.retention_victims(
            &project.id,
            project.retention_days,
            project.max_messages,
            project.max_bytes,
            project.protect_starred,
        )?;
        let mut removed = 0u32;
        if !victims.is_empty() {
            removed = self.delete_messages(&project.id, &victims)?;
        }
        if project.max_attempts > 0 {
            self.conn
                .execute(
                    "DELETE FROM attempts WHERE project_id = ?1 AND id NOT IN (
                        SELECT id FROM attempts WHERE project_id = ?1 ORDER BY at_ms DESC, id DESC LIMIT ?2
                     )",
                    params![project.id, project.max_attempts as i64],
                )
                .map_err(db_err)?;
        }
        Ok(removed)
    }

    pub fn stats(&self, project: &MailProject) -> Result<MailStats> {
        let row = self
            .conn
            .query_row(
                "SELECT COUNT(*),
                    SUM(CASE WHEN at_ms >= CAST(strftime('%s','now','localtime','start of day','utc') AS INTEGER)*1000 THEN 1 ELSE 0 END),
                    SUM(CASE WHEN read = 0 THEN 1 ELSE 0 END),
                    SUM(CASE WHEN duplicate_of IS NOT NULL THEN 1 ELSE 0 END),
                    COALESCE(SUM(size), 0),
                    SUM(CASE WHEN validation_json LIKE '%\"severity\":\"error\"%' THEN 1 ELSE 0 END),
                    MAX(received_at)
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
                        r.get::<_, Option<String>>(6).unwrap_or(None),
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
        let attempt_count = (accepted.max(0) + rejected.max(0)) as u32;
        let active_simulations = project.simulations.iter().filter(|r| r.enabled).count() as u32;
        let simulation_stats = project
            .simulations
            .iter()
            .map(|r| {
                let matched_count = self.attempts_with_rule(&project.id, &r.id).unwrap_or(0);
                let (stage, valid, warning) = match r.kind {
                    MailFailureKind::AuthenticationFailure => (
                        "AUTH".to_string(),
                        r.match_subject.trim().is_empty() && r.match_recipient.trim().is_empty(),
                        (!r.match_subject.trim().is_empty() || !r.match_recipient.trim().is_empty())
                            .then(|| "Subject and recipient are not known during AUTH; clear them.".to_string()),
                    ),
                    MailFailureKind::RecipientRejection if r.match_subject.trim().is_empty() => {
                        ("RCPT".to_string(), true, None)
                    }
                    MailFailureKind::RecipientRejection => (
                        "DATA".to_string(),
                        true,
                        Some(
                            "Matches after DATA because a subject filter is set; RCPT runs before headers arrive."
                                .into(),
                        ),
                    ),
                    MailFailureKind::SlowResponse => ("MAIL/DATA".to_string(), true, None),
                    _ => ("DATA".to_string(), true, None),
                };
                let remaining_failures = match r.kind {
                    MailFailureKind::RetryThenSuccess | MailFailureKind::SelectedMessage => {
                        Some(r.fail_times.unwrap_or(1).saturating_sub(matched_count))
                    }
                    _ => r.fail_times.map(|n| n.saturating_sub(matched_count)),
                };
                MailSimulationStat {
                    id: r.id.clone(),
                    stage,
                    matched_count,
                    remaining_failures,
                    valid,
                    warning,
                }
            })
            .collect();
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
            attempt_count,
            last_captured_at: row.6,
            active_simulations,
            simulation_stats,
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mbox_date_formats_rfc4155_utc_asctime_and_preserves_timestamps() {
        assert_eq!(
            format_mbox_date("2026-01-15T10:20:30.000Z", 0),
            "Thu Jan 15 10:20:30 2026"
        );
        assert_eq!(
            format_mbox_date("2026-01-05T04:05:06.789Z", 0),
            "Mon Jan  5 04:05:06 2026"
        );
        assert_eq!(
            format_mbox_date("2024-02-29T23:59:59.000Z", 0),
            "Thu Feb 29 23:59:59 2024"
        );
        assert_eq!(
            format_mbox_date("2000-02-29T00:00:00.000Z", 0),
            "Tue Feb 29 00:00:00 2000"
        );
        assert_eq!(
            format_mbox_date("1970-01-01T00:00:00.000Z", 0),
            "Thu Jan  1 00:00:00 1970"
        );
        assert_eq!(
            format_mbox_date("2026-12-31T23:59:59.999Z", 0),
            "Thu Dec 31 23:59:59 2026"
        );
        assert_eq!(
            format_mbox_date("2026-01-15T12:20:30+02:00", 0),
            "Thu Jan 15 10:20:30 2026"
        );
        assert_eq!(
            format_mbox_date("not-a-date", 1_768_472_430_000),
            "Thu Jan 15 10:20:30 2026"
        );
        assert_eq!(
            format_mbox_date("2025-02-29T00:00:00.000Z", 1_767_585_906_789),
            "Mon Jan  5 04:05:06 2026"
        );
    }
}
