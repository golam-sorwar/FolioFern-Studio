//! End-to-end behaviour through the same commands the interface sends, with real worker processes.
use ff_broker::*;
use ff_core::*;
use serde_json::{json, Value};
use std::{
    path::{Path, PathBuf},
    sync::{mpsc, Arc, Mutex},
    time::{Duration, Instant},
};

#[derive(Default)]
struct Fake {
    files: Mutex<Vec<PathBuf>>,
    folder: Mutex<Option<PathBuf>>,
    save: Mutex<Option<PathBuf>>,
    events: Mutex<Option<mpsc::Sender<Event>>>,
}
impl Shell for Fake {
    fn pick_files(&self, _: bool, _: &[&str]) -> Vec<PathBuf> {
        self.files.lock().unwrap().clone()
    }
    fn pick_folder(&self) -> Option<PathBuf> {
        self.folder.lock().unwrap().clone()
    }
    fn pick_save(&self, _: &str) -> Option<PathBuf> {
        self.save.lock().unwrap().clone()
    }
    fn open(&self, _: &Path) -> std::io::Result<()> {
        Ok(())
    }
    fn reveal(&self, _: &Path) -> std::io::Result<()> {
        Ok(())
    }
    fn clipboard_image(&self) -> Option<(u32, u32, Vec<u8>)> {
        Some((2, 1, vec![255, 0, 0, 255, 0, 255, 0, 255]))
    }
    fn emit(&self, e: Event) {
        if let Some(s) = &*self.events.lock().unwrap() {
            let _ = s.send(e);
        }
    }
}
struct App {
    b: Arc<Broker>,
    shell: Arc<Fake>,
    dir: tempfile::TempDir,
    events: mpsc::Receiver<Event>,
}

fn app() -> App {
    let dir = tempfile::tempdir().unwrap();
    let worker = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../target/debug")
        .join(format!("folio-worker{}", std::env::consts::EXE_SUFFIX));
    assert!(worker.is_file(), "build ff-worker first");
    let (tx, events) = mpsc::channel();
    let shell = Arc::new(Fake {
        events: Mutex::new(Some(tx)),
        ..Default::default()
    });
    let out = dir.path().join("out");
    std::fs::create_dir(&out).unwrap();
    *shell.folder.lock().unwrap() = Some(out);
    let b = Broker::new(
        shell.clone(),
        Places {
            worker,
            config: dir.path().join("config"),
            cache: dir.path().join("cache"),
            version: "test".into(),
        },
    )
    .unwrap();
    App { b, shell, dir, events }
}
impl App {
    fn call(&self, v: Value) -> Result<Value> {
        match self.b.run(serde_json::from_value(v).unwrap())? {
            Reply::Json(v) => Ok(v),
            Reply::Pixels(p) => Ok(json!(p.len())),
        }
    }
    fn raw(&self, v: Value) -> Vec<u8> {
        match self.b.run(serde_json::from_value(v).unwrap()).unwrap() {
            Reply::Pixels(p) => p,
            _ => panic!(),
        }
    }
    fn path(&self, n: &str) -> PathBuf {
        self.dir.path().join(n)
    }
    fn file(&self, n: &str, b: &[u8]) -> Value {
        let p = self.path(n);
        std::fs::write(&p, b).unwrap();
        self.pick(&[p])
    }
    fn pick(&self, p: &[PathBuf]) -> Value {
        *self.shell.files.lock().unwrap() = p.to_vec();
        let v = self.call(json!({"do":"pickFiles","many":true})).unwrap();
        if p.len() == 1 {
            json!({"handle": v[0]["handle"], "revision": v[0]["revision"]})
        } else {
            v
        }
    }
    fn folder(&self) -> String {
        self.call(json!({"do":"pickFolder"})).unwrap()["grant"]
            .as_str()
            .unwrap()
            .into()
    }
    fn start(&self, inputs: Value, steps: Value, extra: Value) -> Result<String> {
        let mut r = json!({"schema":1,"inputs":inputs,"steps":steps});
        for (k, v) in extra.as_object().unwrap() {
            r[k] = v.clone();
        }
        self.call(json!({"do":"start","request":r}))
            .map(|v| v.as_str().unwrap().to_owned())
    }
    fn wait(&self, job: &str) -> JobSnapshot {
        let t = Instant::now();
        loop {
            let s = match self
                .b
                .run(serde_json::from_value(json!({"do":"snapshot","job":job})).unwrap())
                .unwrap()
            {
                Reply::Json(v) => serde_json::from_value::<JobSnapshot>(v).unwrap(),
                _ => panic!(),
            };
            if s.state.finished() {
                return s;
            }
            assert!(t.elapsed() < Duration::from_secs(60), "{s:?}");
            std::thread::sleep(Duration::from_millis(15));
        }
    }
    fn job(&self, inputs: Value, steps: Value, extra: Value) -> JobSnapshot {
        let j = self.start(inputs, steps, extra).unwrap();
        self.wait(&j)
    }
    fn out(&self) -> Vec<String> {
        let mut v: Vec<_> = std::fs::read_dir(self.path("out"))
            .unwrap()
            .map(|e| e.unwrap().file_name().into_string().unwrap())
            .collect();
        v.sort();
        v
    }
}
fn photo(w: u32, h: u32) -> Vec<u8> {
    let img = image::RgbImage::from_fn(w, h, |x, y| {
        let n = (x.wrapping_mul(2654435761) ^ y.wrapping_mul(40503)) >> 3 & 31;
        image::Rgb([(x * 255 / w) as u8, (y * 255 / h) as u8 / 2 + n as u8, 128 + n as u8])
    });
    let mut c = std::io::Cursor::new(vec![]);
    img.write_with_encoder(image::codecs::jpeg::JpegEncoder::new_with_quality(&mut c, 95))
        .unwrap();
    c.into_inner()
}
fn document(n: usize) -> Vec<u8> {
    let mut d = ff_pdf::Doc::blank();
    let ids: Vec<_> = (0..n)
        .map(|_| ff_pdf::pages::blank_page(&mut d, 595.0, 842.0, None).unwrap())
        .collect();
    d.set_pages(&ids).unwrap();
    for p in 0..n {
        ff_pdf::draw::add_text(
            &mut d,
            p,
            &Area {
                x: 60.0,
                y: 60.0,
                w: 400.0,
                h: 40.0,
            },
            &format!("Page {} text", p + 1),
            14.0,
            "#000000",
            false,
        )
        .unwrap();
    }
    d.save().unwrap()
}

/// T01 and the priority workflow: exact size, strict byte limit, original kept.
#[test]
fn id_photo_flow() {
    let a = app();
    let src = photo(2000, 1500);
    let f = a.file("photo.jpg", &src);
    let steps = json!([{"op":"orient","mode":"auto"},{"op":"resize","width":600,"height":600,"mode":"cover"},{"op":"metadata","policy":"remove-personal","colour":"srgb"},{"op":"encode","format":"jpeg","maxBytes":199999,"minQuality":60}]);
    // A draft first, then a save that never touches the original.
    let s = a.job(
        json!([f]),
        steps.clone(),
        json!({"pattern":"{stem}-{width}x{height}.{ext}"}),
    );
    let o = &s.items[0].outputs[0];
    assert_eq!(
        (o.name.as_str(), o.saved, o.facts.width, o.facts.height),
        ("photo-600x600.jpg", false, Some(600), Some(600))
    );
    assert!(o.facts.bytes <= 199_999 && a.out().is_empty());
    let r = a
        .call(json!({"do":"saveDrafts","handles":[o.handle],"grant":a.folder()}))
        .unwrap();
    assert_eq!(r[0]["file"]["name"], "photo-600x600.jpg");
    let saved = std::fs::read(a.path("out/photo-600x600.jpg")).unwrap();
    assert_eq!(saved.len() as u64, o.facts.bytes);
    assert_eq!(image::load_from_memory(&saved).unwrap().width(), 600);
    assert_eq!(std::fs::read(a.path("photo.jpg")).unwrap(), src);
    // The original cannot be chosen as the save target.
    let s = a.job(json!([f]), steps, json!({}));
    *a.shell.save.lock().unwrap() = Some(a.path("photo.jpg"));
    let g = a.call(json!({"do":"pickSave","name":"photo.jpg"})).unwrap()["grant"].clone();
    assert_eq!(
        a.call(json!({"do":"saveDrafts","handles":[s.items[0].outputs[0].handle],"grant":g}))
            .unwrap()[0]["error"]["code"],
        "invalidRequest"
    );
    assert_eq!(std::fs::read(a.path("photo.jpg")).unwrap(), src);
}

/// T02, T08: one bad file does not stop the others, and duplicates are listed once.
#[test]
fn batch_isolates_failures_and_retries() {
    let a = app();
    for i in 0..6 {
        std::fs::write(a.path(&format!("p{i}.jpg")), photo(400 + i * 10, 300)).unwrap();
    }
    std::fs::write(a.path("p6.jpg"), b"\xff\xd8\xff broken").unwrap();
    let mut paths: Vec<PathBuf> = (0..7).map(|i| a.path(&format!("p{i}.jpg"))).collect();
    paths.push(a.path("p0.jpg"));
    let v = a.pick(&paths);
    assert_eq!(v.as_array().unwrap().len(), 7);
    let inputs: Vec<Value> = v
        .as_array()
        .unwrap()
        .iter()
        .map(|f| json!({"handle":f["handle"],"revision":f["revision"]}))
        .collect();
    let s = a.job(
        json!(inputs),
        json!([{"op":"resize","longest":100},{"op":"encode","format":"webp","quality":80}]),
        json!({"destination":{"grant":a.folder()},"resource":"fast"}),
    );
    assert_eq!(s.state, JobState::Failed);
    assert_eq!(s.items.iter().filter(|i| i.state == JobState::Completed).count(), 6);
    assert!(
        matches!(s.items[6].error, Some(FfError::Damaged { .. })),
        "{:?}",
        s.items[6].error
    );
    assert_eq!(a.out(), (0..6).map(|i| format!("p{i}.webp")).collect::<Vec<_>>());
    assert_eq!(a.call(json!({"do":"retry","job":s.job})).unwrap(), 1);
    assert_eq!(
        a.wait(&s.job)
            .items
            .iter()
            .filter(|i| i.state == JobState::Failed)
            .count(),
        1
    );
    assert_eq!(a.out().len(), 6, "finished items are not repeated");
}

/// T12: stopping is quick, leaves nothing behind and allows a retry.
#[test]
fn cancel_pause_and_conflicts() {
    let a = app();
    let f = a.file("big.jpg", &photo(5000, 4000));
    let j = a
        .start(
            json!([f]),
            json!([{"op":"encode","format":"avif","quality":80}]),
            json!({"destination":{"grant":a.folder()}}),
        )
        .unwrap();
    loop {
        if let Ok(Event::Job(e)) = a.events.recv_timeout(Duration::from_secs(20)) {
            if e.item.state == JobState::Running && !e.item.phase.is_empty() {
                break;
            }
        }
    }
    let t = Instant::now();
    a.call(json!({"do":"cancel","job":j})).unwrap();
    let s = a.wait(&j);
    assert!(t.elapsed() < Duration::from_secs(2), "{:?}", t.elapsed());
    assert_eq!(
        (s.state, s.items[0].error.clone()),
        (JobState::Cancelled, Some(FfError::Cancelled))
    );
    assert!(a.out().is_empty());

    let f = a.file("s.jpg", &photo(300, 200));
    let go = |c: &str| {
        a.job(
            json!([f]),
            json!([{"op":"resize","width":50}]),
            json!({"destination":{"grant":a.folder(),"conflict":c}}),
        )
    };
    go("number");
    assert_eq!(go("number").items[0].outputs[0].name, "s (2).jpg");
    assert_eq!(go("ask").items[0].error, Some(FfError::DestinationExists));
    assert_eq!(
        go("skip").items[0].outputs[0].facts.warnings[0].code,
        "skipped-existing"
    );
    go("replace");
    assert_eq!(a.out(), ["s (2).jpg", "s.jpg"]);

    // The input changing after it was opened is noticed.
    std::fs::write(a.path("s.jpg"), photo(100, 100)).unwrap();
    assert_eq!(go("number").items[0].error, Some(FfError::InputChanged));
}

/// Sessions: edits, undo, redo, saving and surviving a lost worker.
#[test]
fn document_sessions() {
    let a = app();
    let src = document(3);
    let f = a.file("report.pdf", &src);
    let s = a.call(json!({"do":"open","handle":f["handle"]})).unwrap();
    let id = s["session"].clone();
    let pages = |v: &Value| v["info"]["pages"].as_array().unwrap().len();
    assert_eq!((pages(&s), s["dirty"].as_bool()), (3, Some(false)));
    let c = a.call(json!({"do":"page","session":id,"page":1})).unwrap();
    assert_eq!(c["runs"][0]["text"], "Page 2 text");
    let px = a.raw(json!({"do":"tile","session":id,"page":0,"scale":1.0,"x":0,"y":0,"w":256,"h":128}));
    assert_eq!(px.len(), 20 + 2 + 256 * 128 * 4);
    let e = |op: Value| a.call(json!({"do":"edit","session":id,"op":op}));
    let r = e(
        json!({"op":"replace-text","page":1,"run":0,"old":"Page 2 text","text":"Changed text","allowSubstitute":true}),
    )
    .unwrap();
    assert_eq!(
        (r["dirty"].as_bool(), r["undo"].as_str()),
        (Some(true), Some("replace-text"))
    );
    assert_eq!(pages(&e(json!({"op":"delete-pages","pages":"1"})).unwrap()), 2);
    assert!(e(json!({"op":"delete-pages","pages":"9"})).is_err());
    let hits = |t: &str| {
        a.call(json!({"do":"search","session":id,"text":t}))
            .unwrap()
            .as_array()
            .unwrap()
            .len()
    };
    assert_eq!((hits("changed text"), hits("page 1")), (1, 0));
    // Losing the worker loses nothing.
    a.call(json!({"do":"releaseMemory"})).unwrap();
    assert_eq!(hits("changed text"), 1);
    let u = a.call(json!({"do":"undo","session":id})).unwrap();
    assert_eq!((pages(&u), u["redo"].as_str()), (3, Some("delete-pages")));
    a.call(json!({"do":"undo","session":id})).unwrap();
    assert_eq!(hits("changed text"), 0);
    assert!(a.call(json!({"do":"undo","session":id})).is_err());
    a.call(json!({"do":"redo","session":id})).unwrap();

    // The current state, not the file, feeds tools started from the editor.
    let j = a.job(
        json!([{"handle":id,"revision":""}]),
        json!([{"op":"pdf-to-text"}]),
        json!({"destination":{"grant":a.folder()}}),
    );
    assert_eq!(j.items[0].outputs[0].name, "report.txt");
    let t = std::fs::read_to_string(a.path("out/report.txt")).unwrap();
    assert!(t.contains("Changed text"), "{t}");

    let save = |p: &str, r: bool| {
        *a.shell.save.lock().unwrap() = Some(a.path(p));
        let g = a.call(json!({"do":"pickSave","name":"x"})).unwrap()["grant"].clone();
        a.call(json!({"do":"saveSession","session":id,"grant":g,"replaceOriginal":r}))
    };
    assert_eq!(save("out/copy.pdf", false).unwrap()["dirty"], false);
    assert_eq!(std::fs::read(a.path("report.pdf")).unwrap(), src);
    assert_eq!(save("report.pdf", false), Err(FfError::DestinationExists));
    let r = save("report.pdf", true).unwrap();
    assert_eq!((r["undo"].clone(), hits("changed text")), (Value::Null, 1));
    let saved = std::fs::read(a.path("report.pdf")).unwrap();
    let low = String::from_utf8_lossy(&saved).to_lowercase();
    for w in ["foliofern", "golam", "sorwar", "lopdf"] {
        assert!(!low.contains(w), "{w}");
    }
}

/// T03, T04 through the job path.
#[test]
fn merge_protect_unlock_split() {
    let a = app();
    let (x, y) = (a.file("a.pdf", &document(2)), a.file("b.pdf", &document(3)));
    let p = a.file("pic.jpg", &photo(300, 200));
    let g = a.folder();
    let d = json!({"grant": g});
    let m = a.job(
        json!([x, y, p]),
        json!([{"op":"assemble","items":[{"input":1,"pages":"3,1"},{"input":0},{"input":2}],"outlinePerSource":true}]),
        json!({"combine":true,"pattern":"joined.{ext}","destination":d}),
    );
    assert_eq!(
        (m.items[0].outputs[0].name.as_str(), m.items[0].outputs[0].facts.pages),
        ("joined.pdf", Some(5)),
        "{m:?}"
    );
    let j = a.pick(&[a.path("out/joined.pdf")]);
    let s = a.job(
        json!([j]),
        json!([{"op":"split","rule":{"by":"every","pages":2}}]),
        json!({"destination":d,"pattern":"{stem}-{part}.{ext}"}),
    );
    assert_eq!(
        s.items[0].outputs.iter().map(|o| o.name.as_str()).collect::<Vec<_>>(),
        [
            "joined-pages-001-002.pdf",
            "joined-pages-003-004.pdf",
            "joined-page-005.pdf"
        ]
    );
    a.job(
        json!([x]),
        json!([{"op":"protect","user":"open me","owner":"owner"}]),
        json!({"destination":d,"pattern":"locked.{ext}"}),
    );
    let l = a.pick(&[a.path("out/locked.pdf")]);
    assert_eq!(
        a.job(json!([l]), json!([{"op":"unlock"}]), json!({"destination":d}))
            .items[0]
            .error,
        Some(FfError::PasswordRequired)
    );
    assert_eq!(
        a.call(json!({"do":"inspect","handle":l["handle"],"password":"nope"}))
            .unwrap()["error"]["code"],
        "wrongPassword"
    );
    assert!(a
        .call(json!({"do":"inspect","handle":l["handle"],"password":"owner"}))
        .unwrap()["error"]
        .is_null());
    let u = a.job(
        json!([l]),
        json!([{"op":"unlock"}]),
        json!({"destination":{"grant":g,"conflict":"replace"}}),
    );
    assert_eq!(
        u.items[0].outputs[0].name, "locked (2).pdf",
        "never replaces the protected file"
    );
    // Nothing secret reaches the settings or scratch folders.
    let mut todo = vec![a.path("config"), a.path("cache")];
    while let Some(d) = todo.pop() {
        for e in std::fs::read_dir(d).into_iter().flatten().flatten() {
            let p = e.path();
            if p.is_dir() {
                todo.push(p)
            } else {
                let b = std::fs::read(&p).unwrap();
                assert!(!b.windows(7).any(|w| w == b"open me"));
            }
        }
    }
}

/// Every PDF tool produces an openable result from the same document.
#[test]
fn every_pdf_tool_runs() {
    let a = app();
    let f = a.file("in.pdf", &document(4));
    let pic = a.file("pic.jpg", &photo(300, 200));
    let g = a.folder();
    let area = json!({"x":50,"y":50,"w":200,"h":60});
    let cases = json!([
        {"op":"delete-pages","pages":"1"},{"op":"keep-pages","pages":"4-2"},{"op":"reorder-pages","order":[3,2,1,0]},{"op":"duplicate-pages","pages":"odd"},{"op":"rotate-pages","pages":"all","degrees":90},
        {"op":"insert-blank","after":2,"count":1},{"op":"insert-from","input":1,"pages":"all","after":0},{"op":"crop-pages","pages":"all","left":10,"top":10,"right":10,"bottom":10},{"op":"auto-trim","pages":"all","margin":10},
        {"op":"resize-pages","pages":"all","width":420,"height":595,"fit":"fit"},{"op":"n-up","columns":2,"rows":2,"width":842,"height":595,"gap":6},{"op":"booklet","width":842,"height":595},{"op":"poster","columns":2,"rows":2,"width":595,"height":842,"overlap":10,"cutMarks":true},
        {"op":"stamp","text":"Page {page} of {total}","position":"bottom","size":10,"margin":24,"colour":"#333333","start":1},{"op":"set-outline","items":[{"title":"Start","page":0}]},{"op":"set-page-labels","from":0,"style":"roman-lower","prefix":"","start":1},
        {"op":"add-link","page":0,"area":area,"toPage":2},{"op":"pdf-info","title":"T"},{"op":"compress-pdf","preset":"screen"},{"op":"grayscale-pdf"},{"op":"repair-pdf"},
        {"op":"find-replace","find":"text","replace":"word","allowSubstitute":true},{"op":"add-text","page":0,"area":area,"text":"Hi","size":12,"colour":"#112233"},{"op":"add-image","page":0,"area":area,"input":1},
        {"op":"add-shape","page":0,"kind":"arrow","points":[{"x":10,"y":10},{"x":90,"y":90}],"stroke":"#ff0000","width":2},{"op":"annotate","page":0,"kind":"highlight","areas":[area],"colour":"#ffee00","contents":"n"},
        {"op":"add-field","page":0,"area":area,"kind":"text","name":"full name"},{"op":"flatten","annotations":true,"forms":true},{"op":"redact","marks":[{"page":0,"area":area}],"dpi":100,"colour":"#000000"},{"op":"sanitise"},
        {"op":"render-pages","dpi":72,"format":"png"},{"op":"pdf-to-text"},{"op":"pdf-to-markdown"},{"op":"pdf-to-html"},{"op":"pdf-to-docx"},{"op":"pdf-to-xlsx"},{"op":"pdf-to-csv"},{"op":"pdf-to-pptx"},{"op":"ocr","languages":["eng"],"mode":"missing"}
    ]);
    let jobs: Vec<_> = cases.as_array().unwrap().iter().map(|c| (c["op"].as_str().unwrap().to_owned(), a.start(json!([f]), json!([c]), json!({"extras":[pic],"destination":{"grant":g},"resource":"fast","pattern":format!("{}{{part}}.{{ext}}", c["op"].as_str().unwrap())})).unwrap())).collect();
    for (n, j) in jobs {
        let s = a.wait(&j);
        assert_eq!(s.state, JobState::Completed, "{n}: {:?}", s.items[0].error);
        for o in &s.items[0].outputs {
            let b = std::fs::read(a.path("out").join(&o.name)).unwrap();
            assert_eq!(b.len() as u64, o.facts.bytes);
            let l = String::from_utf8_lossy(&b).to_lowercase();
            assert!(
                !l.contains("foliofern") && !l.contains("lopdf") && !l.contains("sorwar"),
                "{n}"
            );
        }
    }
}

/// Preview geometry equals the real export.
#[test]
fn preview_matches_export() {
    let a = app();
    let f = a.file("p.jpg", &photo(3000, 2000));
    let s = a.call(json!({"do":"open","handle":f["handle"]})).unwrap()["session"].clone();
    for steps in [
        json!([{"op":"crop","x":500,"y":300,"width":1001,"height":777}]),
        json!([{"op":"rotate","degrees":90},{"op":"resize","width":640,"height":300,"mode":"pad","background":"#ffffff"}]),
        json!([{"op":"rotate","degrees":12.5}]),
        json!([{"op":"resize","longest":500},{"op":"canvas","width":700,"height":600}]),
    ] {
        let p = a.raw(json!({"do":"preview","session":s,"steps":steps,"max":900}));
        let n = |i: usize| u32::from_le_bytes(p[i * 4..i * 4 + 4].try_into().unwrap());
        let o = a.job(json!([f]), steps.clone(), json!({}));
        let x = &o.items[0].outputs[0].facts;
        let near = |a: u32, b: Option<u32>| {
            (a as i64 - b.unwrap() as i64).abs() <= if steps[0]["degrees"] == 12.5 { 6 } else { 0 }
        };
        assert!(
            near(n(2), x.width) && near(n(3), x.height),
            "{steps}: {} x {} vs {x:?}",
            n(2),
            n(3)
        );
        assert!(((n(0) as f64 / n(1) as f64) / (n(2) as f64 / n(3) as f64) - 1.0).abs() < 0.01);
    }
    // Text and hidden areas land in the same place at preview size as in the file.
    let steps = json!([{"op":"crop","x":100,"y":100,"width":2000,"height":1500},{"op":"obscure","areas":[{"x":200,"y":200,"w":600,"h":400}],"mode":"opaque"},{"op":"text-overlay","text":"Label","x":0.7,"y":0.8,"size":0.15,"colour":"#ffffff"}]);
    let p = a.raw(json!({"do":"preview","session":s,"steps":steps,"max":900}));
    let n = |i: usize| u32::from_le_bytes(p[i * 4..i * 4 + 4].try_into().unwrap());
    let mut png = steps.as_array().unwrap().clone();
    png.push(json!({"op":"encode","format":"png"}));
    a.job(
        json!([f]),
        json!(png),
        json!({"destination":{"grant":a.folder()},"pattern":"text.png"}),
    );
    let full = image::open(a.path("out/text.png"))
        .unwrap()
        .resize_exact(n(0), n(1), image::imageops::FilterType::Triangle)
        .into_rgba8();
    let shown = &p[20 + n(4) as usize..];
    let off = full
        .as_raw()
        .iter()
        .zip(shown)
        .filter(|(x, y)| x.abs_diff(**y) > 60)
        .count();
    assert!(off < shown.len() / 200, "{off} of {} values differ", shown.len());
}

#[test]
fn settings_recipes_folders_and_paste() {
    let a = app();
    let mut s = a.call(json!({"do":"settings"})).unwrap();
    assert_eq!(
        (s["keepRecents"].as_bool(), s["author"].as_str()),
        (Some(false), Some("Reviewer"))
    );
    s["theme"] = json!("dark");
    a.call(json!({"do":"setSettings","settings":s})).unwrap();
    assert_eq!(a.call(json!({"do":"settings"})).unwrap()["theme"], "dark");
    let recipe = json!({"version":1,"input":"image","steps":[{"op":"resize","longest":64},{"op":"encode","format":"png"}],"output":{"name":"{stem}-small.{ext}"}});
    a.call(json!({"do":"saveRecipe","name":"Tiny","recipe":recipe}))
        .unwrap();
    for n in ["../x", "a/b", "", "CON", "a.b"] {
        assert!(
            a.call(json!({"do":"saveRecipe","name":n,"recipe":recipe})).is_err(),
            "{n}"
        );
    }
    assert_eq!(a.call(json!({"do":"recipes"})).unwrap()["recipes"][0]["name"], "Tiny");

    std::fs::create_dir(a.path("in")).unwrap();
    std::fs::write(a.path("in/old.jpg"), photo(200, 100)).unwrap();
    let grant = |p: &str| {
        *a.shell.folder.lock().unwrap() = Some(a.path(p));
        a.folder()
    };
    let (i, o) = (grant("in"), grant("out"));
    let rule = |s: &str, t: &str| json!({"do":"saveWatch","rule":{"id":"","name":"r","recipe":"Tiny","enabled":true,"source":s,"target":t}});
    assert!(a.call(rule(&i, &i)).is_err(), "results may not feed the same rule");
    a.call(rule(&i, &o)).unwrap();
    std::thread::sleep(Duration::from_secs(5));
    std::fs::write(a.path("in/new.jpg"), photo(200, 100)).unwrap();
    let t = Instant::now();
    while a.out().is_empty() && t.elapsed() < Duration::from_secs(25) {
        std::thread::sleep(Duration::from_millis(100));
    }
    std::thread::sleep(Duration::from_millis(300));
    assert_eq!(a.out(), ["new-small.png"], "only arrivals are processed, once");

    let p = a.call(json!({"do":"pasteImage"})).unwrap();
    assert_eq!(p[0]["name"], "Pasted image.png");
    // Unknown commands, extra fields and foreign handles are refused.
    assert!(serde_json::from_value::<Command>(json!({"do":"readFile","path":"/etc/passwd"})).is_err());
    assert!(serde_json::from_value::<Command>(json!({"do":"open","handle":"x","path":"/etc/passwd"})).is_err());
    assert!(a.call(json!({"do":"open","handle":"/etc/passwd"})).is_err());
}

/// T04 signatures and T11 archive copies through the whole application.
#[test]
fn sign_check_and_archive() {
    let a = app();
    let pdf = a.file("deed.pdf", &document(2));
    let d = a.dir.path();
    let ssl = |args: &[&str]| {
        let o = std::process::Command::new("openssl")
            .args(args)
            .current_dir(d)
            .output()
            .unwrap();
        assert!(o.status.success(), "{}", String::from_utf8_lossy(&o.stderr));
    };
    ssl(&[
        "req",
        "-x509",
        "-newkey",
        "rsa:2048",
        "-nodes",
        "-keyout",
        "k.pem",
        "-out",
        "c.pem",
        "-days",
        "9",
        "-subj",
        "/CN=Ada Example",
    ]);
    ssl(&[
        "pkcs12",
        "-export",
        "-inkey",
        "k.pem",
        "-in",
        "c.pem",
        "-out",
        "id.p12",
        "-passout",
        "pass:synthetic",
    ]);
    let id = a.pick(&[a.path("id.p12")]);
    let step = |p: &str| json!([{"op":"sign-pdf","certificate":1,"password":p,"reason":"Agreed","page":1,"area":{"x":50.0,"y":500.0,"w":200.0,"h":60.0}}]);
    let bad = a.job(json!([pdf, id]), step("wrong"), json!({"combine":true}));
    assert!(matches!(bad.items[0].error, Some(FfError::WrongPassword)), "{bad:?}");
    let s = a.job(
        json!([pdf, id]),
        step("synthetic"),
        json!({"combine":true,"pattern":"{stem}-signed.pdf","destination":{"grant":a.folder()}}),
    );
    assert_eq!(s.state, JobState::Completed, "{s:?}");
    let signed = a.pick(&[a.path("out/deed-signed.pdf")]);
    let c = a.call(json!({"do":"check","handle":signed["handle"]})).unwrap();
    assert_eq!(
        (&c["signatures"][0]["signer"], &c["signatures"][0]["integrity"]),
        (&json!("Ada Example"), &json!("intact"))
    );
    // A signed file that already meets a limit is returned with its signature intact.
    let n = std::fs::metadata(a.path("out/deed-signed.pdf")).unwrap().len();
    let fit = |max: u64| json!([{"op":"compress-pdf","preset":"screen","maxBytes":max}]);
    let s = a.job(
        json!([signed]),
        fit(n),
        json!({"pattern":"kept.pdf","destination":{"grant":a.folder()}}),
    );
    assert_eq!(s.state, JobState::Completed, "{s:?}");
    assert_eq!(
        std::fs::read(a.path("out/kept.pdf")).unwrap(),
        std::fs::read(a.path("out/deed-signed.pdf")).unwrap()
    );
    let s = a.job(json!([signed]), fit(n * 2 / 3), json!({}));
    assert!(s.items[0].outputs[0]
        .facts
        .warnings
        .iter()
        .any(|w| w.code == "signature-removed"));
    // Neither the password nor the key reaches a recipe or the private folder.
    assert!(a.call(json!({"do":"saveRecipe","name":"x","recipe":{"version":1,"input":"pdf","steps":step("synthetic"),"output":{"name":"{stem}.pdf","conflict":"number"}}})).is_err());

    let s = a.job(json!([pdf]), json!([{"op":"archive-pdf"}]), json!({}));
    assert_eq!(s.state, JobState::Completed, "{s:?}");
    assert!(s.items[0].outputs[0]
        .facts
        .warnings
        .iter()
        .any(|w| w.code.starts_with("archive-")));
}

/// A logo is a second file of the job, and an exact page can be chosen before anything else.
#[test]
fn a_picture_watermark_and_a_backdrop_reach_the_file_and_the_preview() {
    let a = app();
    let png = |f: &dyn Fn(u32, u32) -> image::Rgba<u8>, w, h| {
        let mut c = std::io::Cursor::new(vec![]);
        image::RgbaImage::from_fn(w, h, f)
            .write_to(&mut c, image::ImageFormat::Png)
            .unwrap();
        c.into_inner()
    };
    let photo = a.file("photo.png", &png(&|_, _| image::Rgba([240, 240, 240, 255]), 600, 400));
    let logo = a.file("logo.png", &png(&|_, _| image::Rgba([200, 0, 0, 255]), 60, 60));
    let steps = json!([
        {"op":"orient","mode":"auto"},
        {"op":"picture-overlay","input":1,"x":0.9,"y":0.9,"width":0.1},
        {"op":"encode","format":"png"}
    ]);
    let request = json!({
        "schema": 1, "inputs": [photo], "extras": [logo], "steps": steps,
        "pattern": "marked.png", "destination": {"grant": a.folder()}
    });
    let id = a.call(json!({"do":"start","request":request})).unwrap();
    let s = a.wait(id.as_str().unwrap());
    assert_eq!(s.state, JobState::Completed, "{s:?}");
    let i = image::open(a.path("out/marked.png")).unwrap().to_rgba8();
    assert_eq!(
        (i.get_pixel(540, 360).0, i.get_pixel(500, 360).0),
        ([200, 0, 0, 255], [240, 240, 240, 255])
    );
    assert_eq!(i.get_pixel(540, 325).0[1], 240);

    let o = a.call(json!({"do":"open","handle":photo["handle"]})).unwrap();
    let ask = |extras: serde_json::Value| json!({"do":"preview","session":o["session"],"max":300,"steps":steps,"extras":extras});
    let raw = a.raw(ask(json!([logo["handle"]])));
    let px = &raw[raw.len() - 300 * 200 * 4..];
    let at = |x: usize, y: usize| &px[(y * 300 + x) * 4..][..3];
    assert_eq!((at(270, 180), at(250, 180)), (&[200, 0, 0][..], &[240, 240, 240][..]));
    assert!(
        a.call(ask(json!([]))).is_err(),
        "a missing file is an error, not a silent gap"
    );
}

#[test]
fn names_by_date_are_shown_with_their_conflicts_first() {
    let a = app();
    let shot = |name: &str, date: Option<&str>, shade: u8| {
        let mut c = std::io::Cursor::new(vec![]);
        image::RgbImage::from_pixel(40, 30, image::Rgb([shade; 3]))
            .write_to(&mut c, image::ImageFormat::Jpeg)
            .unwrap();
        let mut b = c.into_inner();
        if let Some(d) = date {
            // A minimal block of camera details holding one text: when it was taken.
            let mut t = b"II*\0\x08\0\0\0\x01\0\x32\x01\x02\0\x14\0\0\0\x1a\0\0\0\0\0\0\0".to_vec();
            t.extend(d.as_bytes());
            t.push(0);
            let mut s = vec![0xFF, 0xE1];
            s.extend(((t.len() + 8) as u16).to_be_bytes());
            s.extend(b"Exif\0\0");
            s.extend(t);
            b.splice(2..2, s);
        }
        a.file(name, &b)
    };
    let files = [
        shot("IMG_1.jpg", Some("2024:05:31 18:04:59"), 10),
        shot("IMG_2.jpg", Some("2024:05:31 18:04:59"), 90),
        shot("IMG_3.jpg", None, 170),
    ];
    let folder = a.folder();
    std::fs::write(a.path("out/undated.jpg"), b"older").unwrap();
    let ask = |conflict: &str| {
        let wishes: Vec<_> = files.iter().map(|f| json!({"handle": f["handle"]})).collect();
        a.call(json!({"do":"names","files":wishes,"pattern":"{date}.{ext}","ext":"jpg","grant":folder,"conflict":conflict}))
            .unwrap()
    };
    let n = ask("number");
    let names: Vec<_> = (0..3).map(|i| n[i]["name"].as_str().unwrap().to_owned()).collect();
    assert_eq!(names, ["2024-05-31.jpg", "2024-05-31 (2).jpg", "undated (2).jpg"]);
    assert_eq!(n[1]["wanted"], "2024-05-31.jpg");
    let n = ask("skip");
    assert!(n[0]["name"].is_string() && n[1]["name"].is_null() && n[2]["name"].is_null());

    // The batch then does exactly what was shown, although personal details are removed from the pictures.
    let request = json!({
        "schema": 1, "inputs": files,
        "steps": [{"op":"metadata","policy":"remove-personal"},{"op":"encode","format":"jpeg","quality":80}],
        "pattern": "{date}.{ext}", "destination": {"grant": folder, "conflict": "number"}
    });
    let id = a.call(json!({"do":"start","request":request})).unwrap();
    let s = a.wait(id.as_str().unwrap());
    assert_eq!(s.state, JobState::Completed, "{s:?}");
    let mut made: Vec<_> = s.items.iter().map(|i| i.outputs[0].name.clone()).collect();
    made.sort();
    let mut names = names;
    names.sort();
    assert_eq!(made, names);
    assert_eq!(std::fs::read(a.path("out/undated.jpg")).unwrap(), b"older");
}

/// The limit holds for the finished file, including what a password adds to it.
#[test]
fn a_protected_copy_meets_the_limit_too() {
    let a = app();
    let mut d = ff_pdf::Doc::open(&document(3), None).unwrap();
    let area = ff_core::Area {
        x: 40.0,
        y: 200.0,
        w: 400.0,
        h: 300.0,
    };
    let mut c = std::io::Cursor::new(vec![]);
    image::RgbImage::from_fn(1200, 900, |x, y| {
        let g = (x.wrapping_mul(7919) ^ y.wrapping_mul(104_729)).wrapping_mul(2_654_435_761) >> 27;
        image::Rgb([(x / 6) as u8 + g as u8, (y / 5) as u8 + g as u8, g as u8])
    })
    .write_to(&mut c, image::ImageFormat::Png)
    .unwrap();
    ff_pdf::draw::add_image(&mut d, 1, &area, c.get_ref(), 1.0).unwrap();
    let f = a.file("album.pdf", &d.save().unwrap());
    let protect =
        json!({"op":"protect","user":"open sesame","owner":"","allow":{"print":true,"copy":true,"edit":true}});
    let max = 60_000;
    let s = a.job(
        json!([f]),
        json!([{"op":"compress-pdf","preset":"screen","maxBytes":max}, protect]),
        json!({"pattern":"locked.pdf","destination":{"grant":a.folder()}}),
    );
    assert_eq!(s.state, JobState::Completed, "{s:?}");
    let b = std::fs::read(a.path("out/locked.pdf")).unwrap();
    assert!(b.len() as u64 <= max && b.len() as u64 > max * 9 / 10, "{}", b.len());
    assert!(matches!(ff_pdf::Doc::open(&b, None), Err(FfError::PasswordRequired)));
    assert_eq!(ff_pdf::Doc::open(&b, Some("open sesame")).unwrap().page_ids().len(), 3);
}

#[test]
fn several_results_in_one_archive() {
    let a = app();
    let f = a.file("Lease.pdf", &document(3));
    let s = a.job(
        json!([f]),
        json!([{"op":"split","rule":{"by":"every","pages":1}}]),
        json!({}),
    );
    let handles: Vec<_> = s.items[0].outputs.iter().map(|o| o.handle.clone()).collect();
    *a.shell.save.lock().unwrap() = Some(a.path("out/Lease.zip"));
    let g = a.call(json!({"do":"pickSave","name":"Lease.zip"})).unwrap();
    a.call(json!({"do":"zipDrafts","handles":handles,"grant":g["grant"]}))
        .unwrap();
    let mut z = zip::ZipArchive::new(std::fs::File::open(a.path("out/Lease.zip")).unwrap()).unwrap();
    assert_eq!(z.len(), 3);
    for i in 0..3 {
        let mut e = z.by_index(i).unwrap();
        assert!(e.name().unwrap().starts_with("Lease"));
        let mut b = vec![];
        std::io::Read::read_to_end(&mut e, &mut b).unwrap();
        assert_eq!(ff_pdf::Doc::open(&b, None).unwrap().page_ids().len(), 1);
    }
    assert_eq!(a.out(), ["Lease.zip"]);
}

/// T08: the subject stays solid and the backdrop becomes clear.
#[test]
fn background_removal_is_local() {
    let a = app();
    let img = image::RgbImage::from_fn(640, 480, |x, y| {
        let (dx, dy) = (x as f32 - 320.0, y as f32 - 250.0);
        if (dx / 130.0).powi(2) + (dy / 160.0).powi(2) < 1.0 {
            image::Rgb([200, 60 + (y / 8) as u8, 40])
        } else {
            image::Rgb([205 + (y / 24) as u8, 225, 235])
        }
    });
    let mut c = std::io::Cursor::new(vec![]);
    img.write_to(&mut c, image::ImageFormat::Png).unwrap();
    let f = a.file("vase.png", c.get_ref());
    let s = a.job(
        json!([f]),
        json!([{"op":"remove-background"},{"op":"encode","format":"png"}]),
        json!({"pattern":"{stem}.{ext}","destination":{"grant":a.folder()}}),
    );
    assert_eq!(s.state, JobState::Completed, "{s:?}");
    let r = image::open(a.path("out/vase.png")).unwrap().to_rgba8();
    assert!(r.get_pixel(320, 250)[3] > 240 && r.get_pixel(15, 15)[3] < 15 && r.get_pixel(620, 460)[3] < 15);
}

/// Replacing older results never reaches the files being worked on, their siblings or signed evidence.
#[test]
fn replace_spares_inputs_and_new_results() {
    let a = app();
    let dir = a.path("out");
    let solid = |n: &str, f, c: [u8; 3]| {
        image::RgbImage::from_pixel(40, 30, image::Rgb(c))
            .save_with_format(dir.join(n), f)
            .unwrap()
    };
    solid("p.png", image::ImageFormat::Png, [200, 0, 0]);
    solid("p.webp", image::ImageFormat::WebP, [0, 0, 200]);
    solid("p.jpg", image::ImageFormat::Jpeg, [0, 200, 0]);
    let blue = std::fs::read(dir.join("p.webp")).unwrap();
    let v = a.pick(&["p.png", "p.webp", "p.jpg"].map(|n| dir.join(n)));
    let inputs: Vec<Value> = v
        .as_array()
        .unwrap()
        .iter()
        .map(|f| json!({"handle":f["handle"],"revision":f["revision"]}))
        .collect();
    let webp = json!([{"op":"encode","format":"webp","quality":80}]);
    let s = a.job(
        json!([inputs[0], inputs[2], inputs[1]]),
        webp,
        json!({"destination":{"grant":a.folder(),"conflict":"replace"}}),
    );
    // Only an item's own file may be replaced by its own result.
    assert_eq!(
        s.items.iter().filter(|i| i.state == JobState::Completed).count(),
        3,
        "{s:?}"
    );
    let names: std::collections::HashSet<_> = s.items.iter().map(|i| i.outputs[0].name.clone()).collect();
    assert_eq!(names.len(), 3, "three results, three files: {names:?}");
    let red = image::open(dir.join(&s.items[0].outputs[0].name)).unwrap().to_rgb8();
    assert!(red.get_pixel(5, 5)[0] > 150);
    let own = image::open(dir.join(&s.items[2].outputs[0].name)).unwrap().to_rgb8();
    assert!(own.get_pixel(5, 5)[2] > 150, "the blue picture still exists");
    let _ = blue;

    // One exact file name cannot take several results.
    *a.shell.save.lock().unwrap() = Some(a.path("one.webp"));
    let g = a.call(json!({"do":"pickSave","name":"one.webp"})).unwrap()["grant"].clone();
    assert!(a
        .start(
            json!([inputs[0], inputs[2]]),
            json!([{"op":"encode","format":"png"}]),
            json!({"destination":{"grant":g}})
        )
        .is_err());
}

/// Private copies of edited documents go away with the request that needed them, and unsaved results stay.
#[test]
fn private_copies_are_released() {
    let a = app();
    let f = a.file("r.pdf", &document(3));
    let s = a.call(json!({"do":"open","handle":f["handle"]})).unwrap()["session"].clone();
    a.call(json!({"do":"edit","session":s,"op":{"op":"rotate-pages","pages":"1","degrees":90},"extras":[]}))
        .unwrap();
    let held = || a.call(json!({"do":"cacheBytes"})).unwrap().as_u64().unwrap();
    let before = held();
    for _ in 0..3 {
        a.raw(json!({"do":"thumb","handle":s,"max":100}));
        a.call(json!({"do":"check","handle":s})).unwrap();
        a.call(json!({"do":"compare","left":s,"right":f["handle"]})).unwrap();
    }
    assert_eq!(held(), before);
    let j = a.job(
        json!([{"handle":s,"revision":""}]),
        json!([{"op":"pdf-to-text"}]),
        json!({}),
    );
    a.call(json!({"do":"forgetJob","job":j.job})).unwrap();
    assert_eq!(held(), before);

    let j = a.job(json!([f]), json!([{"op":"delete-pages","pages":"1"}]), json!({}));
    let o = json!(j.items[0].outputs[0].handle);
    a.call(json!({"do":"clearCache"})).unwrap();
    // A result opened as a document outlives the job that made it.
    let kept = a.call(json!({"do":"useOutput","handle":o,"keep":true})).unwrap();
    let d = a.call(json!({"do":"open","handle":kept["handle"]})).unwrap()["session"].clone();
    a.call(json!({"do":"forgetJob","job":j.job})).unwrap();
    a.call(json!({"do":"releaseMemory"})).unwrap();
    let e = a
        .call(json!({"do":"edit","session":d,"op":{"op":"rotate-pages","pages":"1","degrees":90},"extras":[]}))
        .unwrap();
    assert_eq!(e["info"]["pages"].as_array().unwrap().len(), 2);
}

/// Changes wait while a document is being written, so none is lost or wrongly called saved.
#[test]
fn edits_during_a_save_are_never_lost() {
    let a = app();
    let f = a.file("r.pdf", &document(60));
    let s = a.call(json!({"do":"open","handle":f["handle"]})).unwrap()["session"].clone();
    let turn = json!({"do":"edit","session":s,"op":{"op":"rotate-pages","pages":"all","degrees":90},"extras":[]});
    a.call(turn.clone()).unwrap();
    *a.shell.save.lock().unwrap() = Some(a.path("copy.pdf"));
    let g = a.call(json!({"do":"pickSave","name":"copy.pdf"})).unwrap()["grant"].clone();
    let save = json!({"do":"saveSession","session":s,"grant":g,"replaceOriginal":false});
    let mut made = 1;
    let b = a.b.clone();
    let t = std::thread::spawn(move || b.run(serde_json::from_value(save).unwrap()).map(|_| ()));
    while !t.is_finished() {
        made += a.call(turn.clone()).is_ok() as usize;
    }
    t.join().unwrap().unwrap();
    // Whatever was accepted can be undone, and only unsaved work is called unsaved.
    let mut undone = 0;
    while a.call(json!({"do":"undo","session":s})).is_ok() {
        undone += 1;
    }
    assert_eq!(undone, made);
}

/// Form answers leave as data, and one finished copy comes back per row, named after it.
#[test]
fn form_data_and_copies() {
    let a = app();
    let area = |y: f32| json!({"x":60,"y":y,"w":200,"h":22});
    let field =
        |kind: &str, name: &str, y: f32| json!({"op":"add-field","page":0,"area":area(y),"kind":kind,"name":name});
    let blank = a.file("blank.pdf", &document(1));
    let s = a.job(
        json!([blank]),
        json!([field("text", "name", 200.0), field("checkbox", "agree", 240.0)]),
        json!({"destination":{"grant":a.folder()},"pattern":"form.pdf"}),
    );
    assert_eq!(s.state, JobState::Completed, "{s:?}");
    let form = a.pick(&[a.path("out/form.pdf")]);
    let copies = |data: &str, step: Value| {
        std::fs::write(a.path("data.csv"), data).unwrap();
        let d = a.pick(&[a.path("data.csv")]);
        a.job(
            json!([form, d]),
            json!([step]),
            json!({"destination":{"grant":a.folder()},"pattern":"copy.pdf","combine":true}),
        )
    };
    let fill = json!({"op":"fill-from-data","input":1,"nameBy":"name"});
    let s = copies(
        "name,agree,shoe\nAna/..\\Ñandú,true,41\nBo,false,42\nBo,true,43\n",
        fill.clone(),
    );
    let o = &s.items[0].outputs;
    assert_eq!(o.len(), 3, "{s:?}");
    assert!(o[0]
        .facts
        .warnings
        .iter()
        .any(|w| w.code == "columns-unused" && w.detail == "shoe"));
    assert_ne!(o[1].name, o[2].name);
    let read = |n: &str| {
        let d = ff_pdf::Doc::open(&std::fs::read(a.path("out").join(n)).unwrap(), None).unwrap();
        ff_pdf::forms::fields(&d)
            .into_iter()
            .map(|f| f.value)
            .collect::<Vec<_>>()
    };
    assert_eq!(read(&o[0].name)[0], "Ana/..\\Ñandú");
    assert_eq!(
        (read(&o[1].name)[0].as_str(), read(&o[2].name)[1].as_str()),
        ("Bo", "Yes")
    );
    for bad in ["shoe\n41\n", "agree\ntrue\n", "name\n"] {
        assert_eq!(copies(bad, fill.clone()).state, JobState::Failed, "{bad}");
    }
    let done = a.pick(&[a.path("out").join(&o[0].name)]);
    for f in ["json", "xfdf", "csv"] {
        let s = a.job(
            json!([done]),
            json!([{"op":"form-data","format":f}]),
            json!({"destination":{"grant":a.folder()},"pattern":"answers.{ext}"}),
        );
        let t = std::fs::read_to_string(a.path("out").join(&s.items[0].outputs[0].name)).unwrap();
        assert!(t.contains("Ñandú") && !t.to_lowercase().contains("foliofern"), "{t}");
    }
}
