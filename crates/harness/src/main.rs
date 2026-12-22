//! Usage: ff-harness <dist> <state folder> <port>. Dialog answers are queued through `/shell`.
use ff_broker::{Broker, Event, Places, Reply, Shell};
use serde_json::{json, Value};
use std::{
    collections::VecDeque,
    path::{Path, PathBuf},
    sync::{Arc, Condvar, Mutex},
    time::Duration,
};
use tiny_http::{Header, Response, Server};

#[derive(Default)]
struct Bridge {
    answers: Mutex<VecDeque<Vec<PathBuf>>>,
    events: Mutex<Vec<Value>>,
    wake: Condvar,
    log: Mutex<Vec<String>>,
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
    fn clipboard_image(&self) -> Option<(u32, u32, Vec<u8>)> {
        None
    }
    fn emit(&self, e: Event) {
        self.events.lock().unwrap().push(serde_json::to_value(e).unwrap());
        self.wake.notify_all();
    }
}
/// The desktop window's policy, with this server in place of the native bridge.
const CSP: &str = "default-src 'none'; script-src 'self'; style-src 'self'; img-src 'self' blob: data:; font-src 'self'; connect-src 'self'; base-uri 'none'; form-action 'none'; object-src 'none'";
fn header(k: &str, v: &str) -> Header {
    Header::from_bytes(k, v).unwrap()
}

fn main() {
    let a: Vec<String> = std::env::args().collect();
    let (dist, state) = (PathBuf::from(&a[1]), PathBuf::from(&a[2]));
    let worker = std::env::current_exe()
        .unwrap()
        .with_file_name(format!("folio-worker{}", std::env::consts::EXE_SUFFIX));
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
    let server = Arc::new(Server::http(format!("127.0.0.1:{}", a[3])).unwrap());
    println!("ready");
    let threads: Vec<_> = (0..12)
        .map(|_| {
            let (s, b, shell, dist) = (server.clone(), b.clone(), shell.clone(), dist.clone());
            std::thread::spawn(move || loop {
                let Ok(mut r) = s.recv() else { return };
                let mut body = String::new();
                let _ = r.as_reader().read_to_string(&mut body);
                let url = r.url().split('?').next().unwrap_or("/").to_owned();
                let js = |v: Value, code: u16| {
                    Response::from_data(v.to_string())
                        .with_status_code(code)
                        .with_header(header("Content-Type", "application/json"))
                };
                let _ = match url.as_str() {
                    "/call" => match serde_json::from_str(&body) {
                        Err(e) => r.respond(js(json!({"code":"invalidRequest","detail":e.to_string()}), 400)),
                        Ok(c) => match b.run(c) {
                            Ok(Reply::Json(v)) => r.respond(js(v, 200)),
                            Ok(Reply::Pixels(p)) => r.respond(
                                Response::from_data(p).with_header(header("Content-Type", "application/octet-stream")),
                            ),
                            Err(e) => r.respond(js(serde_json::to_value(e).unwrap(), 400)),
                        },
                    },
                    "/events" => {
                        let from: usize = body.parse().unwrap_or(0);
                        let g = shell.events.lock().unwrap();
                        let (g, _) = shell
                            .wake
                            .wait_timeout_while(g, Duration::from_secs(10), |e| e.len() <= from)
                            .unwrap();
                        let v = json!(g.get(from..).unwrap_or(&[]));
                        drop(g);
                        r.respond(js(v, 200))
                    }
                    "/shell" => {
                        shell
                            .answers
                            .lock()
                            .unwrap()
                            .push_back(serde_json::from_str(&body).unwrap());
                        r.respond(js(Value::Null, 200))
                    }
                    "/drop" => {
                        b.opened(serde_json::from_str(&body).unwrap());
                        r.respond(js(Value::Null, 200))
                    }
                    "/log" => r.respond(js(json!(*shell.log.lock().unwrap()), 200)),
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
                            Ok(d) if !u.contains("..") => r.respond(
                                Response::from_data(d)
                                    .with_header(header("Content-Type", kind))
                                    .with_header(header("Content-Security-Policy", CSP)),
                            ),
                            _ => r.respond(js(Value::Null, 404)),
                        }
                    }
                };
            })
        })
        .collect();
    for t in threads {
        let _ = t.join();
    }
}
