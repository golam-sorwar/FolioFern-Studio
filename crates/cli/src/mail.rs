//! Commands for the QuireHut Email Sandbox HTTP API.
use clap::{Args, Subcommand};
use ff_core::{FfError, Result};
use serde_json::Value;
use std::{
    io::{BufRead, BufReader, Read, Write},
    net::{SocketAddr, TcpStream, ToSocketAddrs},
    path::PathBuf,
    time::Duration,
};

const DEFAULT_API: &str = "http://127.0.0.1:8025";
const DEFAULT_TIMEOUT: Duration = Duration::from_secs(60);
const CONNECT_TIMEOUT: Duration = Duration::from_secs(5);
const MAX_BODY: usize = 512 << 20;

#[derive(Args)]
pub struct MailArgs {
    /// Base URL of the QuireHut Email Sandbox API
    #[arg(long, default_value = DEFAULT_API)]
    api: String,
    #[command(subcommand)]
    action: MailCmd,
}

#[derive(Subcommand)]
enum MailCmd {
    /// List messages
    List {
        /// Only messages with this text
        #[arg(long)]
        search: Option<String>,
        /// Only unread messages
        #[arg(long)]
        unread: bool,
        /// Only starred messages
        #[arg(long)]
        starred: bool,
        /// Only messages with attachments
        #[arg(long)]
        attachments: bool,
        /// Only messages with this tag
        #[arg(long)]
        tag: Option<String>,
        /// Most messages to return
        #[arg(long)]
        limit: Option<u64>,
        #[arg(long)]
        json: bool,
    },
    /// Search messages by text
    Search {
        text: String,
        #[arg(long)]
        json: bool,
    },
    /// Show one message
    Show {
        id: String,
        #[arg(long)]
        json: bool,
    },
    /// Print the raw source of one message
    Raw { id: String },
    /// List the attachments of one message
    Attachments { id: String },
    /// Download one attachment
    Attachment {
        id: String,
        index: u32,
        /// Save to this file instead of standard output
        #[arg(long)]
        out: Option<PathBuf>,
    },
    /// Wait for a message that matches
    Wait {
        #[arg(long)]
        subject: Option<String>,
        #[arg(long)]
        to: Option<String>,
        #[arg(long)]
        from: Option<String>,
        #[arg(long)]
        contains: Option<String>,
        /// How long to wait, in milliseconds
        #[arg(long)]
        timeout_ms: Option<u64>,
        #[arg(long)]
        json: bool,
    },
    /// Show verification codes found in a message
    Codes {
        id: String,
        #[arg(long)]
        json: bool,
    },
    /// Delete one message
    Delete { id: String },
    /// Delete all messages
    Clear {
        /// Confirm that every message should be deleted
        #[arg(long)]
        yes: bool,
    },
    /// List recent delivery attempts
    Attempts {
        /// Most attempts to return
        #[arg(long)]
        limit: Option<u64>,
        #[arg(long)]
        json: bool,
    },
    /// Show sandbox statistics
    Stats {
        #[arg(long)]
        json: bool,
    },
    /// List simulations
    #[command(alias = "scenarios")]
    Simulations {
        #[arg(long)]
        json: bool,
    },
    /// Disable all simulations
    DisableSimulations,
}

enum Fail {
    Usage(FfError),
    Remote(String),
}

impl From<FfError> for Fail {
    fn from(error: FfError) -> Self {
        Fail::Usage(error)
    }
}

impl From<std::io::Error> for Fail {
    fn from(error: std::io::Error) -> Self {
        Fail::Usage(error.into())
    }
}

type MailResult<T> = std::result::Result<T, Fail>;

pub fn run(args: MailArgs) -> Result<bool> {
    match run_inner(args) {
        Ok(()) => Ok(true),
        Err(Fail::Usage(error)) => Err(error),
        Err(Fail::Remote(message)) => {
            eprintln!("Error: {message}");
            Ok(false)
        }
    }
}

struct Client {
    base: String,
    authority: String,
    socket_authority: String,
    prefix: String,
}

struct Response {
    status: u16,
    reason: String,
    body: Vec<u8>,
}

impl Client {
    fn new(api: &str) -> MailResult<Self> {
        let input = api.trim();
        let rest = input.strip_prefix("http://").ok_or_else(|| {
            Fail::Usage(FfError::invalid(
                "--api must be a plain HTTP address such as http://127.0.0.1:8025",
            ))
        })?;
        let rest = rest.trim_end_matches('/');
        if rest.is_empty() {
            return Err(Fail::Usage(FfError::invalid(
                "--api needs a host such as http://127.0.0.1:8025",
            )));
        }
        let (authority, prefix) = match rest.find('/') {
            Some(i) => (&rest[..i], &rest[i..]),
            None => (rest, ""),
        };
        if authority.is_empty() || authority.chars().any(char::is_whitespace) {
            return Err(Fail::Usage(FfError::invalid(
                "--api needs a host such as http://127.0.0.1:8025",
            )));
        }
        let socket_authority = if authority.starts_with('[') {
            match authority.rfind(']') {
                Some(end) if end + 1 == authority.len() => format!("{authority}:80"),
                Some(_) => authority.to_string(),
                None => {
                    return Err(Fail::Usage(FfError::invalid("--api has an incomplete IPv6 address")));
                }
            }
        } else if authority.contains(':') {
            authority.to_string()
        } else {
            format!("{authority}:80")
        };
        if prefix.chars().any(|c| c.is_control() || c.is_whitespace()) {
            return Err(Fail::Usage(FfError::invalid("Invalid local API path")));
        }
        let socket_authority = if let Some((_, port)) = socket_authority
            .rsplit_once(':')
            .filter(|(h, _)| h.eq_ignore_ascii_case("localhost"))
        {
            format!("127.0.0.1:{port}")
        } else {
            socket_authority
        };
        if !socket_authority
            .parse::<SocketAddr>()
            .is_ok_and(|addr| addr.ip().is_loopback())
        {
            return Err(Fail::Usage(FfError::invalid(
                "The mail API must use a loopback address",
            )));
        }
        Ok(Self {
            base: format!("http://{rest}"),
            authority: authority.to_string(),
            socket_authority,
            prefix: prefix.to_string(),
        })
    }

    fn unreachable(&self, error: Option<&std::io::Error>) -> Fail {
        let detail = match error {
            Some(e) => format!(" ({e})"),
            None => String::new(),
        };
        Fail::Remote(format!(
            "QuireHut Email Sandbox is not reachable at {}{detail}. Start it in Developer Tools → Email Sandbox.",
            self.base
        ))
    }

    fn request(&self, method: &str, path: &str, body: Option<&[u8]>, read_timeout: Duration) -> MailResult<Response> {
        let addrs: Vec<SocketAddr> = self
            .socket_authority
            .to_socket_addrs()
            .map_err(|e| self.unreachable(Some(&e)))?
            .collect();
        if addrs.is_empty() {
            return Err(self.unreachable(None));
        }
        let mut connected = None;
        let mut last_error = None;
        for addr in addrs {
            match TcpStream::connect_timeout(&addr, CONNECT_TIMEOUT) {
                Ok(stream) => {
                    connected = Some(stream);
                    break;
                }
                Err(e) => last_error = Some(e),
            }
        }
        let mut stream = match connected {
            Some(stream) => stream,
            None => return Err(self.unreachable(last_error.as_ref())),
        };
        stream
            .set_read_timeout(Some(read_timeout))
            .map_err(|e| self.unreachable(Some(&e)))?;
        stream
            .set_write_timeout(Some(Duration::from_secs(15)))
            .map_err(|e| self.unreachable(Some(&e)))?;
        let _ = stream.set_nodelay(true);

        let mut head = format!(
            "{method} {}{path} HTTP/1.1\r\nHost: {}\r\nConnection: close\r\nAccept: */*\r\nUser-Agent: quirehut-cli\r\n",
            self.prefix, self.authority
        );
        match body {
            Some(bytes) => {
                head.push_str("Content-Type: application/json\r\nContent-Length: ");
                head.push_str(&bytes.len().to_string());
                head.push_str("\r\n");
            }
            None if method == "POST" || method == "PUT" || method == "DELETE" => {
                head.push_str("Content-Length: 0\r\n");
            }
            None => {}
        }
        head.push_str("\r\n");
        stream
            .write_all(head.as_bytes())
            .map_err(|e| self.unreachable(Some(&e)))?;
        if let Some(bytes) = body {
            stream.write_all(bytes).map_err(|e| self.unreachable(Some(&e)))?;
        }
        stream.flush().map_err(|e| self.unreachable(Some(&e)))?;

        let mut reader = BufReader::new(stream);
        read_response(&mut reader).map_err(|e| self.unreachable(Some(&e)))
    }

    fn get_json(&self, path: &str) -> MailResult<Value> {
        let response = self.request("GET", path, None, DEFAULT_TIMEOUT)?;
        json_response(response)
    }
}

fn read_response(reader: &mut BufReader<TcpStream>) -> std::io::Result<Response> {
    let mut status_line = String::new();
    if reader.read_line(&mut status_line)? == 0 {
        return Err(std::io::Error::new(
            std::io::ErrorKind::UnexpectedEof,
            "the server closed the connection",
        ));
    }
    let mut parts = status_line.trim_end_matches(['\r', '\n']).splitn(3, ' ');
    let version = parts.next().unwrap_or_default();
    if !version.starts_with("HTTP/") {
        return Err(std::io::Error::new(
            std::io::ErrorKind::InvalidData,
            "the server did not send an HTTP response",
        ));
    }
    let status: u16 = parts
        .next()
        .and_then(|s| s.parse().ok())
        .ok_or_else(|| std::io::Error::new(std::io::ErrorKind::InvalidData, "invalid HTTP status"))?;
    let reason = parts.next().unwrap_or_default().to_string();

    let mut content_length: Option<usize> = None;
    let mut chunked = false;
    loop {
        let mut line = String::new();
        if reader.read_line(&mut line)? == 0 || line == "\r\n" || line == "\n" {
            break;
        }
        if let Some((name, value)) = line.split_once(':') {
            let name = name.trim().to_ascii_lowercase();
            let value = value.trim();
            if name == "content-length" {
                content_length = value.parse().ok();
            } else if name == "transfer-encoding" && value.to_ascii_lowercase().contains("chunked") {
                chunked = true;
            }
        }
    }

    let body = if chunked {
        let mut out = Vec::new();
        loop {
            let mut line = String::new();
            if reader.read_line(&mut line)? == 0 {
                return Err(std::io::Error::new(
                    std::io::ErrorKind::UnexpectedEof,
                    "the response ended inside a chunk",
                ));
            }
            let size_text = line.trim().split(';').next().unwrap_or_default().trim();
            let size = usize::from_str_radix(size_text, 16)
                .map_err(|_| std::io::Error::new(std::io::ErrorKind::InvalidData, "invalid chunk size"))?;
            if size == 0 {
                loop {
                    let mut trailer = String::new();
                    if reader.read_line(&mut trailer)? == 0 || trailer == "\r\n" || trailer == "\n" {
                        break;
                    }
                }
                break;
            }
            if out.len().saturating_add(size) > MAX_BODY {
                return Err(std::io::Error::new(
                    std::io::ErrorKind::InvalidData,
                    "the response is too large",
                ));
            }
            let start = out.len();
            out.resize(start + size, 0);
            reader.read_exact(&mut out[start..])?;
            let mut end = String::new();
            reader.read_line(&mut end)?;
        }
        out
    } else if let Some(length) = content_length {
        if length > MAX_BODY {
            return Err(std::io::Error::new(
                std::io::ErrorKind::InvalidData,
                "the response is too large",
            ));
        }
        let mut out = vec![0u8; length];
        reader.read_exact(&mut out)?;
        out
    } else {
        let mut out = Vec::new();
        reader.by_ref().take(MAX_BODY as u64 + 1).read_to_end(&mut out)?;
        if out.len() > MAX_BODY {
            return Err(std::io::Error::new(
                std::io::ErrorKind::InvalidData,
                "the response is too large",
            ));
        }
        out
    };

    Ok(Response { status, reason, body })
}

fn http_error(response: &Response) -> String {
    let label = if response.reason.is_empty() {
        format!("HTTP {}", response.status)
    } else {
        format!("HTTP {} {}", response.status, response.reason)
    };
    let detail = if let Ok(value) = serde_json::from_slice::<Value>(&response.body) {
        match &value {
            Value::Object(map) => map
                .get("error")
                .or_else(|| map.get("message"))
                .map(|v| text_of(Some(v)))
                .unwrap_or_default(),
            Value::String(s) => s.clone(),
            _ => String::new(),
        }
    } else {
        String::from_utf8_lossy(&response.body)
            .chars()
            .take(500)
            .collect::<String>()
            .trim()
            .to_string()
    };
    if detail.is_empty() {
        format!("QuireHut Email Sandbox returned {label}")
    } else {
        format!("QuireHut Email Sandbox returned {label}: {detail}")
    }
}

fn ensure_success(response: Response) -> MailResult<Response> {
    if (200..300).contains(&response.status) {
        Ok(response)
    } else {
        Err(Fail::Remote(http_error(&response)))
    }
}

fn json_response(response: Response) -> MailResult<Value> {
    let response = ensure_success(response)?;
    if response.body.is_empty() {
        return Ok(Value::Null);
    }
    serde_json::from_slice(&response.body).map_err(|e| {
        Fail::Remote(format!(
            "QuireHut Email Sandbox returned a response that is not JSON: {e}"
        ))
    })
}

const HEX: &[u8; 16] = b"0123456789ABCDEF";

fn encoded(value: &str) -> String {
    let mut out = String::with_capacity(value.len());
    for byte in value.bytes() {
        match byte {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                out.push(byte as char);
            }
            _ => {
                out.push('%');
                out.push(HEX[(byte >> 4) as usize] as char);
                out.push(HEX[(byte & 0x0f) as usize] as char);
            }
        }
    }
    out
}

fn query(path: &str, params: &[(&str, String)]) -> String {
    if params.is_empty() {
        return path.to_string();
    }
    let mut out = path.to_string();
    out.push('?');
    for (i, (key, value)) in params.iter().enumerate() {
        if i > 0 {
            out.push('&');
        }
        out.push_str(key);
        out.push('=');
        out.push_str(&encoded(value));
    }
    out
}

fn check_id(id: &str) -> MailResult<()> {
    if id.trim().is_empty() {
        return Err(Fail::Usage(FfError::invalid("a message id is required")));
    }
    Ok(())
}

fn text_of(value: Option<&Value>) -> String {
    match value {
        Some(Value::String(s)) => s.clone(),
        Some(Value::Number(n)) => n.to_string(),
        Some(Value::Bool(b)) => b.to_string(),
        Some(Value::Null) | None => String::new(),
        Some(other) => other.to_string(),
    }
}

fn first_text(value: &Value, keys: &[&str]) -> String {
    for key in keys {
        let text = text_of(value.get(*key));
        if !text.is_empty() {
            return text;
        }
    }
    String::new()
}

fn party(value: Option<&Value>) -> String {
    match value {
        Some(Value::String(s)) => s.clone(),
        Some(Value::Object(map)) => {
            let address = map
                .get("address")
                .or_else(|| map.get("email"))
                .map(|v| text_of(Some(v)))
                .unwrap_or_default();
            let name = map.get("name").map(|v| text_of(Some(v))).unwrap_or_default();
            if !name.is_empty() && !address.is_empty() {
                format!("{name} <{address}>")
            } else if !name.is_empty() {
                name
            } else {
                address
            }
        }
        Some(Value::Array(list)) => list
            .iter()
            .map(|v| party(Some(v)))
            .filter(|s| !s.is_empty())
            .collect::<Vec<_>>()
            .join(", "),
        _ => text_of(value),
    }
}

fn display_from(value: &Value) -> String {
    let by = party(value.get("from"));
    if !by.is_empty() {
        return by;
    }
    let name = first_text(value, &["fromName"]);
    let address = first_text(value, &["fromAddress"]);
    if !name.is_empty() && !address.is_empty() {
        format!("{name} <{address}>")
    } else if !address.is_empty() {
        address
    } else {
        name
    }
}

fn message_line(value: &Value) -> String {
    let id = text_of(value.get("id"));
    let subject = match value.get("subject") {
        Some(Value::String(s)) if !s.is_empty() => s.clone(),
        _ => "(no subject)".to_string(),
    };
    let from = display_from(value);
    let date = first_text(value, &["date", "createdAt", "receivedAt", "timestamp"]);
    let unread = value
        .get("unread")
        .and_then(Value::as_bool)
        .or_else(|| value.get("read").and_then(Value::as_bool).map(|read| !read))
        .unwrap_or(false);
    let starred = value.get("starred").and_then(Value::as_bool).unwrap_or(false);
    let attachments = value.get("hasAttachments").and_then(Value::as_bool).unwrap_or_else(|| {
        value
            .get("attachments")
            .and_then(Value::as_array)
            .is_some_and(|list| !list.is_empty())
    });
    let mut marks = Vec::new();
    if unread {
        marks.push("unread");
    }
    if starred {
        marks.push("starred");
    }
    if attachments {
        marks.push("attachments");
    }
    let mut line = String::new();
    if !id.is_empty() {
        line.push_str(&id);
        line.push_str("  ");
    }
    line.push_str(&subject);
    if !from.is_empty() {
        line.push_str("  from ");
        line.push_str(&from);
    }
    if !date.is_empty() {
        line.push_str("  ");
        line.push_str(&date);
    }
    if !marks.is_empty() {
        line.push_str("  [");
        line.push_str(&marks.join(", "));
        line.push(']');
    }
    line
}

fn message_items(value: &Value) -> Option<&Vec<Value>> {
    value
        .as_array()
        .or_else(|| value.get("messages").and_then(Value::as_array))
}

fn print_messages(value: &Value, as_json: bool) {
    if as_json {
        println!("{value}");
        return;
    }
    match message_items(value) {
        Some(items) if items.is_empty() => println!("No messages"),
        Some(items) => {
            for item in items {
                if item.is_object() {
                    println!("{}", message_line(item));
                } else {
                    println!("{item}");
                }
            }
        }
        None => println!("{value}"),
    }
}

fn print_message_detail(value: &Value) {
    if !value.is_object() {
        println!("{value}");
        return;
    }
    let message = value.get("message").filter(|m| m.is_object()).unwrap_or(value);
    let id = text_of(message.get("id"));
    let subject = text_of(message.get("subject"));
    let from = display_from(message);
    let to = party(message.get("to"));
    let date = first_text(message, &["date", "createdAt", "receivedAt", "timestamp"]);
    let unread = message
        .get("unread")
        .and_then(Value::as_bool)
        .or_else(|| message.get("read").and_then(Value::as_bool).map(|read| !read))
        .unwrap_or(false);
    let starred = message.get("starred").and_then(Value::as_bool).unwrap_or(false);
    let attachment_count = value
        .get("attachments")
        .and_then(Value::as_array)
        .map(|list| list.len());

    if !subject.is_empty() {
        println!("Subject: {subject}");
    }
    if !from.is_empty() {
        println!("From: {from}");
    }
    if !to.is_empty() {
        println!("To: {to}");
    }
    if !date.is_empty() {
        println!("Date: {date}");
    }
    if !id.is_empty() {
        println!("ID: {id}");
    }
    println!(
        "Unread: {}  Starred: {}",
        if unread { "yes" } else { "no" },
        if starred { "yes" } else { "no" }
    );
    if let Some(count) = attachment_count {
        println!("Attachments: {count}");
    }
    let body = first_text(value, &["text", "body", "textBody", "plain", "html"]);
    if !body.is_empty() {
        println!();
        println!("{body}");
    }
}

fn print_codes(value: &Value, as_json: bool) {
    if as_json {
        println!("{value}");
        return;
    }
    let list = value
        .as_array()
        .or_else(|| value.get("codes").and_then(Value::as_array));
    let Some(list) = list else {
        println!("{value}");
        return;
    };
    if list.is_empty() {
        println!("No codes");
        return;
    }
    for item in list {
        match item {
            Value::String(code) => println!("{code}"),
            Value::Object(_) => {
                let code = first_text(item, &["code", "value", "otp"]);
                if code.is_empty() {
                    println!("{item}");
                } else {
                    println!("{code}");
                }
            }
            _ => println!("{item}"),
        }
    }
}

fn print_attempts(value: &Value, as_json: bool) {
    if as_json {
        println!("{value}");
        return;
    }
    let list = value
        .as_array()
        .or_else(|| value.get("attempts").and_then(Value::as_array));
    match list {
        Some(items) if items.is_empty() => println!("No attempts"),
        Some(items) => {
            for item in items {
                println!("{item}");
            }
        }
        None => println!("{value}"),
    }
}

fn print_stats(value: &Value, as_json: bool) {
    if as_json {
        println!("{value}");
        return;
    }
    if let Value::Object(map) = value {
        for (key, item) in map {
            let shown = match item {
                Value::String(s) => s.clone(),
                other => other.to_string(),
            };
            println!("{key}: {shown}");
        }
    } else {
        println!("{value}");
    }
}

fn print_simulations(value: &Value, as_json: bool) {
    if as_json {
        println!("{value}");
        return;
    }
    let list = value
        .as_array()
        .or_else(|| value.get("simulations").and_then(Value::as_array));
    let Some(list) = list else {
        println!("{value}");
        return;
    };
    if list.is_empty() {
        println!("No simulations");
        return;
    }
    for item in list {
        if item.is_object() {
            let name = first_text(item, &["name", "id", "email", "scenario"]);
            match item.get("enabled").and_then(Value::as_bool) {
                Some(true) if !name.is_empty() => println!("{name}: enabled"),
                Some(false) if !name.is_empty() => println!("{name}: disabled"),
                _ => println!("{item}"),
            }
        } else {
            println!("{item}");
        }
    }
}

fn print_ack(value: &Value, fallback: &str) {
    match value {
        Value::Null => println!("{fallback}"),
        other => println!("{other}"),
    }
}

fn print_wait_result(value: &Value, as_json: bool) {
    if as_json {
        println!("{value}");
        return;
    }
    if value.is_null()
        || value.get("timeout").and_then(Value::as_bool) == Some(true)
        || value.get("matched").and_then(Value::as_bool) == Some(false)
    {
        println!("No matching message before the timeout");
        return;
    }
    let message = value.get("message").filter(|m| m.is_object()).unwrap_or(value);
    if message.is_object() {
        println!("{}", message_line(message));
    } else {
        println!("{value}");
    }
}

fn run_inner(args: MailArgs) -> MailResult<()> {
    let client = Client::new(&args.api)?;
    match args.action {
        MailCmd::List {
            search,
            unread,
            starred,
            attachments,
            tag,
            limit,
            json,
        } => {
            let mut params: Vec<(&str, String)> = Vec::new();
            if let Some(s) = search {
                params.push(("search", s));
            }
            if unread {
                params.push(("unread", "true".to_string()));
            }
            if starred {
                params.push(("starred", "true".to_string()));
            }
            if attachments {
                params.push(("hasAttachments", "true".to_string()));
            }
            if let Some(t) = tag {
                params.push(("tag", t));
            }
            if let Some(n) = limit {
                params.push(("limit", n.to_string()));
            }
            let path = query("/api/messages", &params);
            let value = client.get_json(&path)?;
            print_messages(&value, json);
        }
        MailCmd::Search { text, json } => {
            let path = query("/api/messages", &[("search", text)]);
            let value = client.get_json(&path)?;
            print_messages(&value, json);
        }
        MailCmd::Show { id, json } => {
            check_id(&id)?;
            let path = format!("/api/messages/{}", encoded(&id));
            let value = client.get_json(&path)?;
            if json {
                println!("{value}");
            } else {
                print_message_detail(&value);
            }
        }
        MailCmd::Raw { id } => {
            check_id(&id)?;
            let path = format!("/api/messages/{}/raw", encoded(&id));
            let response = client.request("GET", &path, None, DEFAULT_TIMEOUT)?;
            let response = ensure_success(response)?;
            let mut out = std::io::stdout().lock();
            out.write_all(&response.body)?;
            out.flush()?;
        }
        MailCmd::Attachments { id } => {
            check_id(&id)?;
            let path = format!("/api/messages/{}/attachments", encoded(&id));
            let value = client.get_json(&path)?;
            println!("{value}");
        }
        MailCmd::Attachment { id, index, out } => {
            check_id(&id)?;
            let path = format!("/api/messages/{}/attachments/{}", encoded(&id), index);
            let response = client.request("GET", &path, None, DEFAULT_TIMEOUT)?;
            let response = ensure_success(response)?;
            if let Some(file) = out {
                std::fs::write(&file, &response.body)?;
                println!("Saved {} bytes to {}", response.body.len(), file.display());
            } else {
                let mut stdout = std::io::stdout().lock();
                stdout.write_all(&response.body)?;
                stdout.flush()?;
            }
        }
        MailCmd::Wait {
            subject,
            to,
            from,
            contains,
            timeout_ms,
            json,
        } => {
            let mut params: Vec<(&str, String)> = Vec::new();
            if let Some(s) = subject {
                params.push(("subject", s));
            }
            if let Some(t) = to {
                params.push(("to", t));
            }
            if let Some(f) = from {
                params.push(("from", f));
            }
            if let Some(c) = contains {
                params.push(("contains", c));
            }
            if let Some(ms) = timeout_ms {
                params.push(("timeoutMs", ms.to_string()));
            }
            let path = query("/api/messages/wait", &params);
            let read_timeout =
                Duration::from_millis(timeout_ms.unwrap_or(30_000).saturating_add(60_000).min(3_600_000));
            let response = client.request("GET", &path, None, read_timeout)?;
            if response.status == 404 && String::from_utf8_lossy(&response.body).contains("timed out") {
                println!("No matching message before the timeout");
                return Ok(());
            }
            let value = json_response(response)?;
            print_wait_result(&value, json);
        }
        MailCmd::Codes { id, json } => {
            check_id(&id)?;
            let path = format!("/api/messages/{}/codes", encoded(&id));
            let value = client.get_json(&path)?;
            print_codes(&value, json);
        }
        MailCmd::Delete { id } => {
            check_id(&id)?;
            let path = format!("/api/messages/{}", encoded(&id));
            let response = client.request("DELETE", &path, None, DEFAULT_TIMEOUT)?;
            let value = json_response(response)?;
            print_ack(&value, &format!("Deleted message {id}"));
        }
        MailCmd::Clear { yes } => {
            if !yes {
                return Err(Fail::Usage(FfError::invalid("deleting all messages needs --yes")));
            }
            let response = client.request("POST", "/api/messages/clear", Some(b"{}"), DEFAULT_TIMEOUT)?;
            let value = json_response(response)?;
            print_ack(&value, "Cleared all messages");
        }
        MailCmd::Attempts { limit, json } => {
            let params: Vec<(&str, String)> = match limit {
                Some(n) => vec![("limit", n.to_string())],
                None => Vec::new(),
            };
            let path = query("/api/attempts", &params);
            let value = client.get_json(&path)?;
            print_attempts(&value, json);
        }
        MailCmd::Stats { json } => {
            let value = client.get_json("/api/stats")?;
            if json {
                println!("{value}");
            } else {
                print_stats(value.get("stats").unwrap_or(&value), false);
            }
        }
        MailCmd::Simulations { json } => {
            let value = client.get_json("/api/simulations")?;
            print_simulations(&value, json);
        }
        MailCmd::DisableSimulations => {
            let response = client.request("POST", "/api/simulations/disable", Some(b"{}"), DEFAULT_TIMEOUT)?;
            let value = json_response(response)?;
            print_ack(&value, "Simulations disabled");
        }
    }
    Ok(())
}
