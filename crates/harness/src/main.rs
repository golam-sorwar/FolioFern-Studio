//! Usage: ff-harness <dist> <state folder> <port>. Dialog answers are queued through `/shell`.
use ff_broker::{Broker, Event, Places, Reply, Shell};
use serde_json::{json, Value};
use std::{
    collections::VecDeque,
    io::{BufRead, BufReader, Read, Write},
    net::{TcpListener, TcpStream},
    path::{Path, PathBuf},
    sync::{Arc, Condvar, Mutex},
    time::Duration,
};

#[derive(Default)]
struct Bridge {
    answers: Mutex<VecDeque<Vec<PathBuf>>>,
    events: Mutex<Vec<Value>>,
    wake: Condvar,
    log: Mutex<Vec<String>>,
    /// Width and height of the plain picture on the clipboard.
    clip: Mutex<Option<(u32, u32)>>,
}
impl Bridge {
    fn next(&self) -> Vec<PathBuf> {
        self.answers.lock().unwrap().pop_front().unwrap_or_default()
    }
}
impl Shell for Bridge {
    fn pick_files(&self, _: bool, _: &[&str]) -> Vec<PathBuf> {
        self.next()
    }
    fn pick_folder(&self) -> Option<PathBuf> {
        self.next().into_iter().next()
    }
    fn pick_save(&self, _: &str) -> Option<PathBuf> {
        self.next().into_iter().next()
    }
    fn open(&self, p: &Path) -> std::io::Result<()> {
        self.log.lock().unwrap().push(format!("open {}", p.display()));
        Ok(())
    }
    fn reveal(&self, p: &Path) -> std::io::Result<()> {
        self.log.lock().unwrap().push(format!("reveal {}", p.display()));
        Ok(())
    }
    fn open_website(&self) -> std::io::Result<()> {
        self.log.lock().unwrap().push(format!("visit {}", ff_broker::WEBSITE));
        Ok(())
    }
    fn clipboard_image(&self) -> Option<(u32, u32, Vec<u8>)> {
        let (w, h) = (*self.clip.lock().unwrap())?;
        Some((w, h, [40, 120, 200, 255].repeat((w * h) as usize)))
    }
    fn copy_picture(&self, w: u32, h: u32, px: Vec<u8>) -> std::io::Result<()> {
        let line = format!("picture {w} {h} {:?}", &px[..4]);
        self.log.lock().unwrap().push(line);
        Ok(())
    }
    fn copy_file(&self, p: &Path) -> std::io::Result<()> {
        self.log.lock().unwrap().push(format!("file {}", p.display()));
        Ok(())
    }
    fn emit(&self, e: Event) {
        self.events.lock().unwrap().push(serde_json::to_value(e).unwrap());
        self.wake.notify_all();
    }
}
/// The desktop window's policy, with this server in place of the native bridge.
const CSP: &str = "default-src 'none'; script-src 'self'; style-src 'self' 'unsafe-inline'; img-src 'self' blob: data:; media-src 'self'; font-src 'self'; connect-src 'self'; frame-src 'self'; base-uri 'none'; form-action 'none'; object-src 'none'";
struct Answer(u16, &'static str, Vec<u8>);
fn js(v: Value, code: u16) -> Answer {
    Answer(code, "application/json", v.to_string().into_bytes())
}

fn main() {
    let a: Vec<String> = std::env::args().collect();
    let (dist, state) = (PathBuf::from(&a[1]), PathBuf::from(&a[2]));
    let worker = std::env::current_exe()
        .unwrap()
        .with_file_name(format!("quirehut-worker{}", std::env::consts::EXE_SUFFIX));
    let shell = Arc::new(Bridge::default());
    let b = Broker::new(
        shell.clone(),
        Places {
            worker,
            config: state.join("config"),
            cache: state.join("cache"),
            version: env!("CARGO_PKG_VERSION").into(),
        },
    )
    .unwrap();
    let server = TcpListener::bind(format!("127.0.0.1:{}", a[3])).unwrap();
    println!("ready");
    // One thread and one request per connection: slow calls and event polling never hold up another request.
    for c in server.incoming().flatten() {
        let (b, shell, dist) = (b.clone(), shell.clone(), dist.clone());
        std::thread::spawn(move || serve(c, &b, |url, body| answer(&b, &shell, &dist, url, body)));
    }
}

/// Parts of a video or sound file, as the application hands them to its web view.
fn play(mut c: TcpStream, b: &Broker, handle: &str, range: Option<&str>) -> Option<()> {
    let part = b.preview(handle, range, false)?;
    let (from, to) = part.range?;
    write!(
        c,
        "HTTP/1.1 206 Part\r\nContent-Type: {}\r\nAccept-Ranges: bytes\r\nContent-Range: bytes {from}-{to}/{}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
        part.mime,
        part.size,
        part.data.len()
    )
    .ok()?;
    c.write_all(&part.data).ok()
}

fn serve(mut c: TcpStream, b: &Broker, f: impl Fn(&str, &str) -> Answer) -> Option<()> {
    let mut r = BufReader::new(c.try_clone().ok()?);
    let mut line = String::new();
    r.read_line(&mut line).ok()?;
    let url = line.split_whitespace().nth(1)?.split('?').next()?.to_owned();
    let mut length = 0;
    let mut range = None;
    let mut take = None;
    loop {
        line.clear();
        r.read_line(&mut line).ok()?;
        let Some((k, v)) = line.split_once(':') else { break };
        if k.eq_ignore_ascii_case("content-length") {
            length = v.trim().parse().ok()?;
        } else if k.eq_ignore_ascii_case("range") {
            range = Some(v.trim().to_owned());
        } else if k.eq_ignore_ascii_case("x-take") {
            take = Some(v.trim().to_owned());
        }
    }
    let mut body = vec![0; length];
    r.read_exact(&mut body).ok()?;
    if let Some(handle) = url.strip_prefix("/ffmedia/") {
        return play(c, b, handle, range.as_deref());
    }
    let Answer(code, kind, data) = match take {
        // Pieces are bytes, not text.
        Some(ask) if url == "/take" => match b.take(&ask, &body) {
            Ok(v) => js(v, 200),
            Err(e) => js(serde_json::to_value(e).unwrap(), 400),
        },
        _ => f(&url, &String::from_utf8(body).ok()?),
    };
    write!(
        c,
        "HTTP/1.1 {code} Reply\r\nContent-Type: {kind}\r\nContent-Length: {}\r\nContent-Security-Policy: {CSP}\r\nConnection: close\r\n\r\n",
        data.len()
    )
    .ok()?;
    c.write_all(&data).ok()
}

fn answer(b: &Broker, shell: &Bridge, dist: &Path, url: &str, body: &str) -> Answer {
    match url {
        "/call" => match serde_json::from_str(body) {
            Err(e) => js(json!({"code":"invalidRequest","detail":e.to_string()}), 400),
            Ok(c) => match b.run(c) {
                Ok(Reply::Json(v)) => js(v, 200),
                Ok(Reply::Pixels(p)) => Answer(200, "application/octet-stream", p),
                Err(e) => js(serde_json::to_value(e).unwrap(), 400),
            },
        },
        "/events" => {
            let from: usize = body.parse().unwrap_or(0);
            let g = shell.events.lock().unwrap();
            let (g, _) = shell
                .wake
                .wait_timeout_while(g, Duration::from_secs(10), |e| e.len() <= from)
                .unwrap();
            js(json!(g.get(from..).unwrap_or(&[])), 200)
        }
        "/shell" => {
            shell
                .answers
                .lock()
                .unwrap()
                .push_back(serde_json::from_str(body).unwrap());
            js(Value::Null, 200)
        }
        "/drop" => {
            b.dropped(serde_json::from_str(body).unwrap());
            js(Value::Null, 200)
        }
        "/open" => {
            b.opened(serde_json::from_str(body).unwrap());
            js(Value::Null, 200)
        }
        "/clip" => {
            *shell.clip.lock().unwrap() = serde_json::from_str(body).unwrap();
            js(Value::Null, 200)
        }
        "/log" => js(json!(*shell.log.lock().unwrap()), 200),
        u => {
            let p = dist.join(if u == "/" {
                "index.html"
            } else {
                u.trim_start_matches('/')
            });
            let kind = match p.extension().and_then(|e| e.to_str()) {
                Some("html") => "text/html",
                Some("js") => "text/javascript",
                Some("css") => "text/css",
                Some("svg") => "image/svg+xml",
                _ => "application/octet-stream",
            };
            match std::fs::read(&p) {
                Ok(d) if !u.contains("..") => Answer(200, kind, d),
                _ => js(Value::Null, 404),
            }
        }
    }
}
