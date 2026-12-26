//! Writing Markdown documents through the same commands the interface sends, with real worker processes.
use ff_broker::*;
use ff_core::*;
use serde_json::{json, Value};
use std::{
    fs,
    path::{Path, PathBuf},
    sync::{mpsc, Arc, Mutex},
    time::Duration,
};

#[derive(Default)]
struct Fake {
    picks: Mutex<Vec<PathBuf>>,
    events: Mutex<Option<mpsc::Sender<Event>>>,
}
impl Fake {
    fn next(&self) -> Option<PathBuf> {
        self.picks.lock().unwrap().pop()
    }
}
impl Shell for Fake {
    fn pick_files(&self, _: bool, _: &[&str]) -> Vec<PathBuf> {
        self.next().into_iter().collect()
    }
    fn pick_folder(&self) -> Option<PathBuf> {
        self.next()
    }
    fn pick_save(&self, _: &str) -> Option<PathBuf> {
        self.next()
    }
    fn open(&self, _: &Path) -> std::io::Result<()> {
        Ok(())
    }
    fn reveal(&self, _: &Path) -> std::io::Result<()> {
        Ok(())
    }
    fn open_website(&self) -> std::io::Result<()> {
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
    dir: Arc<tempfile::TempDir>,
    events: mpsc::Receiver<Event>,
}
fn app_in(dir: Arc<tempfile::TempDir>) -> App {
    let worker = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../target/debug")
        .join(format!("quirehut-worker{}", std::env::consts::EXE_SUFFIX));
    assert!(worker.is_file(), "build ff-worker first");
    let (tx, events) = mpsc::channel();
    let shell = Arc::new(Fake {
        events: Mutex::new(Some(tx)),
        ..Default::default()
    });
    let places = Places {
        worker,
        config: dir.path().join("config"),
        cache: dir.path().join("cache"),
        version: "test".into(),
    };
    let b = Broker::new(shell.clone(), places).unwrap();
    App { b, shell, dir, events }
}
fn app() -> App {
    app_in(Arc::new(tempfile::tempdir().unwrap()))
}
impl App {
    fn call(&self, v: Value) -> Result<Value> {
        match self.b.run(serde_json::from_value(v).unwrap())? {
            Reply::Json(v) => Ok(v),
            Reply::Pixels(p) => Ok(json!(p.len())),
        }
    }
    fn ask(&self, act: &str, mut v: Value) -> Result<Value> {
        v["act"] = json!(act);
        self.call(json!({"do":"markdown","ask":v}))
    }
    fn path(&self, n: &str) -> PathBuf {
        self.dir.path().join(n)
    }
    fn pick(&self, p: &Path) {
        self.shell.picks.lock().unwrap().push(p.to_path_buf());
    }
    fn open(&self, n: &str, b: &[u8]) -> Result<Value> {
        let p = self.path(n);
        fs::create_dir_all(p.parent().unwrap()).unwrap();
        fs::write(&p, b).unwrap();
        self.pick(&p);
        let f = self.call(json!({"do":"pickFiles"})).unwrap();
        self.ask("open", json!({"handle": f[0]["handle"]}))
    }
    fn write(&self, s: &str, at: [usize; 2], text: &str, joined: bool) -> Value {
        let change =
            json!({"edits":[{"range":{"start":at[0],"end":at[1]},"text":text}],"selection":{"start":0,"end":0}});
        let step = json!({"step":"change","change":change,"before":{"start":0,"end":0},"joined":joined});
        self.steps(s, json!([step])).unwrap()
    }
    fn steps(&self, s: &str, steps: Value) -> Result<Value> {
        self.ask("wish", json!({"session":s,"wish":{"ask":"steps","steps":steps}}))
    }
    fn text(&self, s: &str) -> String {
        let r = self.ask("wish", json!({"session":s,"wish":{"ask":"text"}})).unwrap();
        r["answer"]["data"].as_str().unwrap().into()
    }
    fn save(&self, s: &str) -> Value {
        self.ask("save", json!({"session":s})).unwrap()["state"].clone()
    }
    fn grant(&self, n: &str) -> Value {
        self.pick(&self.path(n));
        self.call(json!({"do":"pickSave","name":"x.md"})).unwrap()["grant"].clone()
    }
    /// Runs a job over what is printed, until it ends.
    /// The result of the first step for the present state of a document.
    fn stage(&self, session: &str, steps: Value) -> (String, Value) {
        let r = self.ask("stage", json!({"session":session,"steps":steps})).unwrap();
        let job = r["job"].as_str().unwrap().to_owned();
        let done = self.wait(&job);
        assert_eq!(done["state"], json!(JobState::Completed), "{done}");
        (job, done["items"][0]["outputs"].clone())
    }
    fn wait(&self, job: &str) -> Value {
        loop {
            let j = self.call(json!({"do":"snapshot","job":job})).unwrap();
            if serde_json::from_value::<JobState>(j["state"].clone())
                .unwrap()
                .finished()
            {
                return j;
            }
            std::thread::sleep(Duration::from_millis(30));
        }
    }
    fn change(&self) -> MarkdownChange {
        loop {
            if let Event::Markdown { change, .. } = self.events.recv_timeout(Duration::from_secs(20)).unwrap() {
                return change;
            }
        }
    }
}
fn id(o: &Value) -> String {
    o["session"].as_str().unwrap().into()
}

#[test]
fn a_document_that_was_not_touched_is_saved_byte_for_byte() {
    let a = app();
    let files: [&[u8]; 4] = [
        b"\xEF\xBB\xBF# One\r\ntwo\nthree\r",
        b"  \n\ttabs \n\n\n| a|b |\n|-|-|\n",
        b"\xFF\xFEa\x00\n\x00",
        b"",
    ];
    for (i, b) in files.iter().enumerate() {
        let n = format!("{i}.md");
        let s = id(&a.open(&n, b).unwrap());
        assert_eq!(a.save(&s), "saved");
        assert_eq!(fs::read(a.path(&n)).unwrap(), *b);
    }
}

#[test]
fn changes_are_undone_saved_and_known_as_saved() {
    let a = app();
    let o = a.open("a.md", "# Ä\r\n\r\nword\r\n".as_bytes()).unwrap();
    let s = id(&o);
    assert_eq!((&o["saved"], &o["name"]), (&json!(true), &json!("a.md")));
    assert!(
        !o.to_string().contains(a.dir.path().to_str().unwrap()),
        "the page never sees a path"
    );
    assert_eq!(a.write(&s, [7, 7], "x", false)["saved"], false);
    a.write(&s, [8, 8], "y", true);
    assert_eq!(a.b.unsaved(), 1);
    assert_eq!(a.save(&s), "saved");
    assert_eq!(fs::read_to_string(a.path("a.md")).unwrap(), "# Ä\r\n\r\nxyword\r\n");
    assert_eq!(a.b.unsaved(), 0);
    // Letters typed in a row go back together, and the state in the file is known again after redo.
    let r = a.steps(&s, json!([{"step":"undo"}])).unwrap();
    assert_eq!(r["saved"], false);
    assert_eq!(a.text(&s), "# Ä\r\n\r\nword\r\n");
    assert!(a.steps(&s, json!([{"step":"undo"}])).is_err());
    assert_eq!(a.steps(&s, json!([{"step":"redo"}])).unwrap()["saved"], true);
}

#[test]
fn a_worker_that_ended_gets_the_document_again_as_it_was() {
    let a = app();
    let s = id(&a.open("a.md", b"one\n").unwrap());
    a.write(&s, [3, 3], " two", false);
    a.write(&s, [7, 7], " three", false);
    a.steps(&s, json!([{"step":"undo"}])).unwrap();
    a.call(json!({"do":"releaseMemory"})).unwrap();
    assert_eq!(a.text(&s), "one two\n");
    a.steps(&s, json!([{"step":"redo"}])).unwrap();
    assert_eq!(a.text(&s), "one two three\n");
}

#[test]
fn a_crash_loses_nothing_that_was_typed() {
    let a = app();
    let dir = a.dir.clone();
    let s = id(&a.open("a.md", "ä\n".as_bytes()).unwrap());
    a.write(&s, [1, 1], "b", false);
    a.write(&s, [2, 2], "c", true);
    a.write(&s, [0, 0], "# ", false);
    let new = a.ask("new", json!({"name":"Letter.md","text":"Dear"})).unwrap();
    a.write(&id(&new), [4, 4], " you", false);
    let clean = id(&a.open("clean.md", b"x").unwrap());
    a.write(&clean, [0, 1], "y", false);
    assert_eq!(a.save(&clean), "saved");
    // Everything stays as after a crash: nothing is closed, and the lock of the run is gone.
    let unsaved = dir.path().join("cache/unsaved");
    let copy = dir.path().join("copy");
    let run = fs::read_dir(&unsaved).unwrap().next().unwrap().unwrap().path();
    fs::create_dir(&copy).unwrap();
    for f in fs::read_dir(&run).unwrap().flatten() {
        fs::copy(f.path(), copy.join(f.file_name())).unwrap();
    }
    a.b.close();
    drop(a);
    fs::create_dir_all(&unsaved).unwrap();
    fs::rename(&copy, unsaved.join("crashed")).unwrap();
    let b = app_in(dir);
    let list = b.call(json!({"do":"unsaved"})).unwrap();
    let names: Vec<&str> = list
        .as_array()
        .unwrap()
        .iter()
        .map(|u| u["name"].as_str().unwrap())
        .collect();
    assert_eq!(names.len(), 2, "{names:?}");
    for u in list.as_array().unwrap() {
        let o = b.call(json!({"do":"recover","id":u["id"]})).unwrap()["markdown"].clone();
        assert_eq!(o["saved"], false);
        let s = id(&o);
        if o["name"] == "Letter.md" {
            assert_eq!(o["text"], "Dear you");
            assert_eq!(b.save(&s), "place");
            continue;
        }
        assert_eq!(o["text"], "# äbc\n");
        b.steps(&s, json!([{"step":"undo"}, {"step":"undo"}])).unwrap();
        assert_eq!(b.text(&s), "ä\n", "undo still leads back to the file");
        b.steps(&s, json!([{"step":"redo"}])).unwrap();
        assert_eq!(b.save(&s), "saved");
        assert_eq!(fs::read_to_string(b.path("a.md")).unwrap(), "äbc\n");
    }
}

#[test]
fn a_recovered_draft_stays_offered_until_its_new_note_is_written() {
    let dir = Arc::new(tempfile::tempdir().unwrap());
    let a = app_in(dir.clone());
    let s = id(&a.open("a.md", b"one\n").unwrap());
    a.write(&s, [0, 3], "mine", false);
    let unsaved = dir.path().join("cache/unsaved");
    let copy = dir.path().join("copy");
    let run = fs::read_dir(&unsaved).unwrap().next().unwrap().unwrap().path();
    fs::create_dir(&copy).unwrap();
    for f in fs::read_dir(&run).unwrap().flatten() {
        fs::copy(f.path(), copy.join(f.file_name())).unwrap();
    }
    a.b.close();
    drop(a);
    fs::create_dir_all(&unsaved).unwrap();
    fs::rename(&copy, unsaved.join("crashed")).unwrap();
    let b = app_in(dir.clone());

    // A file stands where this run would keep its notes, so none can be written.
    let run = fs::read_dir(dir.path().join("cache/work"))
        .unwrap()
        .flatten()
        .find(|e| e.path().is_dir())
        .unwrap();
    fs::write(unsaved.join(run.file_name()), b"").unwrap();
    let l = b.call(json!({"do":"unsaved"})).unwrap();
    let o = b.call(json!({"do":"recover","id":l[0]["id"]})).unwrap()["markdown"].clone();
    assert_eq!(o["text"], "mine\n", "the work is open all the same");
    assert_eq!(b.call(json!({"do":"unsaved"})).unwrap()[0]["id"], l[0]["id"]);
}

#[test]
fn a_change_that_nobody_compared_is_not_given_up() {
    let a = app();
    let s = id(&a.open("a.md", b"one\n").unwrap());
    a.write(&s, [0, 3], "mine", false);
    fs::write(a.path("a.md"), b"two\n").unwrap();
    assert!(a.ask("seen", json!({"session":s})).is_err());
    a.ask("outside", json!({"session":s})).unwrap();
    fs::write(a.path("a.md"), b"three\n").unwrap();
    assert!(a.ask("seen", json!({"session":s})).is_err());
    assert_eq!(a.save(&s), "conflict");
    assert_eq!(fs::read(a.path("a.md")).unwrap(), b"three\n");
    a.ask("outside", json!({"session":s})).unwrap();
    a.ask("seen", json!({"session":s})).unwrap();
    assert_eq!(a.save(&s), "saved");
}

#[test]
fn changes_from_outside_are_noticed_and_never_written_over() {
    let a = app();
    let s = id(&a.open("a.md", b"one\n\ntwo\n\nthree\n").unwrap());
    a.write(&s, [0, 3], "ONE", false);
    fs::write(a.path("a.md"), b"one\n\ntwo\n\nTHREE!\n").unwrap();
    assert_eq!(a.change(), MarkdownChange::Changed);
    assert_eq!(a.save(&s), "conflict");
    assert_eq!(fs::read(a.path("a.md")).unwrap(), b"one\n\ntwo\n\nTHREE!\n");
    let c = a.ask("outside", json!({"session":s})).unwrap();
    let merge = json!([{"step":"change","change":c["merge"],"before":{"start":0,"end":0},"joined":false}]);
    a.steps(&s, merge).unwrap();
    a.ask("seen", json!({"session":s})).unwrap();
    assert_eq!(a.save(&s), "saved");
    assert_eq!(fs::read(a.path("a.md")).unwrap(), b"ONE\n\ntwo\n\nTHREE!\n");
    // A reload gives up the own state, and a file of another name is followed.
    fs::write(a.path("a.md"), b"new\n").unwrap();
    assert_eq!(a.change(), MarkdownChange::Changed);
    let o = a.ask("reload", json!({"session":s})).unwrap();
    assert_eq!((&o["text"], &o["saved"]), (&json!("new\n"), &json!(true)));
    fs::rename(a.path("a.md"), a.path("b.md")).unwrap();
    assert_eq!(a.change(), MarkdownChange::Renamed);
    assert_eq!(a.save(&s), "place");
    assert_eq!(a.ask("follow", json!({"session":s})).unwrap(), "b.md");
    fs::remove_file(a.path("b.md")).unwrap();
    assert_eq!(a.change(), MarkdownChange::Gone);
    assert_eq!(a.save(&s), "place");
    assert_eq!(
        a.ask("save", json!({"session":s,"over":true})).unwrap()["state"],
        "saved"
    );
    assert_eq!(fs::read(a.path("b.md")).unwrap(), b"new\n");
}

#[test]
fn pictures_are_shown_only_from_allowed_places() {
    let a = app();
    let png = image::RgbaImage::from_pixel(3, 2, image::Rgba([1, 2, 3, 255]));
    for d in ["doc/pics", "other"] {
        fs::create_dir_all(a.path(d)).unwrap();
        png.save(a.path(d).join("a b.png")).unwrap();
    }
    #[cfg(unix)]
    std::os::unix::fs::symlink(a.path("other/a b.png"), a.path("doc/pics/link.png")).unwrap();
    let text = "![x](pics/a%20b.png) ![y](<../other/a b.png>) ![z](pics/none.png) ![w](https://a.org/b.png)\n";
    let s = id(&a.open("doc/a.md", text.as_bytes()).unwrap());
    let list = json!([
        "pics/a%20b.png",
        "../other/a b.png",
        "pics/none.png",
        "https://a.org/b.png",
        "pics/link.png",
        "/etc/hostname"
    ]);
    let files = || a.ask("files", json!({"session":s,"addresses":list})).unwrap();
    assert_eq!(files(), json!(["ask", "ask", "ask", "remote", "ask", "ask"]));
    let picture = |p: &str| a.ask("picture", json!({"session":s,"address":p,"max":64}));
    assert!(picture("pics/a%20b.png").is_err());
    assert_eq!(a.ask("allowFolder", json!({"session":s})).unwrap(), false);
    a.pick(&a.path("doc"));
    assert_eq!(a.ask("allowFolder", json!({"session":s})).unwrap(), true);
    let link = if cfg!(unix) { "ask" } else { "missing" };
    assert_eq!(files(), json!(["ready", "ask", "missing", "remote", link, "ask"]));
    assert!(picture("pics/a%20b.png").is_ok() && picture("../other/a b.png").is_err());
    assert!(
        picture("data:image/png;base64,iVBORw0KGgo=").is_err(),
        "a damaged picture is an error, not a crash"
    );
    // Relinking allows that file alone.
    a.pick(&a.path("other/a b.png"));
    assert_eq!(
        a.ask("choose", json!({"session":s,"picture":true})).unwrap(),
        "../other/a b.png"
    );
    assert_eq!(files()[1], "ready");
    let (_, out) = a.stage(
        &s,
        json!([{"op":"markup-to-pdf","width":595.0,"height":842.0,"margin":56.0}]),
    );
    let said = out[0]["facts"]["warnings"].to_string();
    assert!(
        said.contains("none.png") && !said.contains("a b.png") && !said.contains("a%20b.png"),
        "{said}"
    );
}

#[test]
fn drawings_use_only_allowed_files_and_a_wrong_one_is_never_written() {
    let a = app();
    fs::create_dir_all(a.path("doc/data")).unwrap();
    fs::write(a.path("doc/data/sales.csv"), "month,sum\nMay,3\nJune,5\n").unwrap();
    let chart = r#"{"data":{"url":"data/sales.csv"},"mark":"bar","encoding":{"x":{"field":"month","type":"nominal"},"y":{"field":"sum","type":"quantitative"}}}"#;
    let text = format!("```vega-lite\n{chart}\n```\n");
    let s = id(&a.open("doc/a.md", text.as_bytes()).unwrap());
    let fence = |language: &str, source: &str| json!({"block":1,"language":language,"info":"","source":source,"width":480.0,"height":700.0,"size":11.0});
    let draw = |f: Value| a.ask("drawing", json!({"session":s,"fence":f,"keep":[1]})).unwrap();
    let r = draw(fence("vega-lite", chart));
    assert_eq!(r["lacks"], json!([["data/sales.csv", "ask"]]));
    assert!(r["drawing"]["trouble"]["message"]
        .as_str()
        .unwrap()
        .contains("not chosen"));
    a.pick(&a.path("doc"));
    a.ask("allowFolder", json!({"session":s})).unwrap();
    let r = draw(fence("vega-lite", chart));
    assert_eq!((&r["lacks"], &r["drawing"]["trouble"]), (&json!([]), &Value::Null));
    assert_eq!(r["drawing"]["table"][2][0], "June");

    // The last drawing without a mistake stays, marked as old, and only for as long as its fence is there.
    let r = draw(fence("vega-lite", "{"));
    assert_eq!(r["drawing"]["stale"], true);
    a.ask("drawing", json!({"session":s,"fence":fence("d2", "a -> b"),"keep":[]}))
        .unwrap();
    let gone = a.ask(
        "drawing",
        json!({"session":s,"fence":fence("mermaid", "pie\n\"A\" : 1"),"keep":[]}),
    );
    assert_eq!(gone.unwrap()["drawing"]["stale"], false);
    assert_eq!(draw(fence("d2", "a -> b"))["drawing"], Value::Null);

    let save = |source: &str, kind: &str, to: &str| {
        let ask = json!({"session":s,"fence":fence("vega-lite", source),"kind":kind,"grant":a.grant(to)});
        a.ask("saveDrawing", ask)
    };
    fs::write(a.path("old.svg"), "before").unwrap();
    assert!(save("{", "svg", "old.svg").is_err());
    assert_eq!(
        fs::read(a.path("old.svg")).unwrap(),
        b"before",
        "a mistake writes nothing"
    );
    for (kind, start) in [("svg", &b"<svg"[..]), ("png", b"\x89PNG"), ("pdf", b"%PDF")] {
        let to = format!("one.{kind}");
        assert_eq!(save(chart, kind, &to).unwrap(), json!(to));
        assert!(fs::read(a.path(&to)).unwrap().starts_with(start), "{kind}");
    }
    assert!(!a.ask("templates", json!({})).unwrap().as_array().unwrap().is_empty());

    // The same file goes along when the document is printed.
    let (_, out) = a.stage(
        &s,
        json!([{"op":"markup-to-pdf","width":595.0,"height":842.0,"margin":56.0}]),
    );
    assert!(!out.to_string().contains("md-drawing"), "{out}");
}
#[test]
fn a_linked_document_opens_only_from_an_allowed_place() {
    let a = app();
    fs::create_dir_all(a.path("doc")).unwrap();
    fs::write(a.path("doc/b c.md"), "# B").unwrap();
    fs::write(a.path("doc/run.sh"), "").unwrap();
    fs::write(a.path("else.md"), "").unwrap();
    let s = id(&a.open("doc/a.md", b"[b](b%20c.md)").unwrap());
    let beside = |p: &str| a.ask("beside", json!({"session":s,"address":p})).unwrap();
    assert!(beside("b%20c.md").is_null());
    a.pick(&a.path("doc"));
    a.ask("allowFolder", json!({"session":s})).unwrap();
    assert_eq!(beside("b%20c.md")["name"], "b c.md");
    for no in ["run.sh", "../else.md", "https://a.org/b.md", ".", "none.md"] {
        assert!(beside(no).is_null(), "{no}");
    }
}
#[test]
fn a_screenshot_goes_beside_the_document_and_takes_no_other_files_place() {
    let a = app();
    let s = id(&a.open("doc/a.md", b"x\n").unwrap());
    let keep = || {
        let f = a.call(json!({"do":"pasteImage"})).unwrap();
        a.ask("keep", json!({"session":s,"handle":f[0]["handle"],"name":"Shot #1/x"}))
    };
    let (one, two) = (keep().unwrap(), keep().unwrap());
    assert_ne!(one, two);
    let states = a.ask("files", json!({"session":s,"addresses":[one, two]})).unwrap();
    assert_eq!(states, json!(["ready", "ready"]));
    assert_eq!(fs::read_dir(a.path("doc/assets")).unwrap().count(), 2);
    let new = id(&a.ask("new", json!({"name":"n.md","text":""})).unwrap());
    let f = a.call(json!({"do":"pasteImage"})).unwrap();
    let r = a.ask("keep", json!({"session":new,"handle":f[0]["handle"],"name":"a"}));
    assert!(r.is_err(), "a document without a file has no place beside it");
}

#[test]
fn a_copy_elsewhere_tells_which_addresses_change() {
    let a = app();
    let s = id(&a
        .open("doc/a.md", b"![x](pics/a.png) ![y](https://a.org/y.png)\n")
        .unwrap());
    fs::create_dir_all(a.path("doc/sub")).unwrap();
    let g = a.grant("doc/sub/b.md");
    let m = a.ask("moved", json!({"session":s,"grant":g})).unwrap();
    assert_eq!(m, json!([["pics/a.png", "../pics/a.png"]]));
    a.ask("saveAs", json!({"session":s,"grant":g,"copy":true})).unwrap();
    assert!(a.path("doc/sub/b.md").is_file());
    a.write(&s, [0, 0], "1", false);
    assert_eq!(a.save(&s), "saved", "a copy leaves the document with its own file");
    assert!(fs::read_to_string(a.path("doc/a.md")).unwrap().starts_with("1!"));
    a.ask("saveAs", json!({"session":s,"grant":a.grant("c.md")})).unwrap();
    a.write(&s, [0, 0], "2", false);
    a.save(&s);
    assert!(fs::read_to_string(a.path("c.md")).unwrap().starts_with("21!"));
}

#[test]
fn a_guessed_encoding_waits_for_a_person() {
    let a = app();
    let s = id(&a.open("a.md", b"caf\xE9\n").unwrap());
    let c = json!([{"step":"change","change":{"edits":[{"range":{"start":0,"end":0},"text":"x"}],"selection":{"start":0,"end":0}},"before":{"start":0,"end":0},"joined":false}]);
    assert!(a.steps(&s, c.clone()).is_err());
    a.ask("agree", json!({"session":s,"utf8":false})).unwrap();
    a.steps(&s, c).unwrap();
    a.call(json!({"do":"releaseMemory"})).unwrap();
    assert_eq!(a.save(&s), "saved");
    assert_eq!(fs::read(a.path("a.md")).unwrap(), b"xcaf\xE9\n");
}

#[test]
fn a_folder_lists_its_documents_and_nothing_else() {
    let a = app();
    for f in ["d/b.md", "d/in/a.markdown", "d/.git/x.md", "d/c.png", "d/a.md"] {
        fs::create_dir_all(a.path(f).parent().unwrap()).unwrap();
        fs::write(a.path(f), b"x").unwrap();
    }
    a.pick(&a.path("d"));
    let g = a.call(json!({"do":"pickFolder"})).unwrap()["grant"].clone();
    let l = a.ask("folder", json!({"grant":g})).unwrap();
    let names: Vec<_> = l
        .as_array()
        .unwrap()
        .iter()
        .map(|f| f["name"].as_str().unwrap())
        .collect();
    assert_eq!(names, ["a.md", "b.md", "in/a.markdown"]);
    assert!(a.ask("open", json!({"handle":l[0]["handle"]})).is_ok());
}
#[test]
fn pictures_with_signs_in_their_names_reach_the_pages() {
    let a = app();
    let names = ["c#d.png", "q?.png", "100%.png", "a b.png", "a(b).png"];
    // Windows allows no question mark in a name.
    let names = names.iter().filter(|n| !cfg!(windows) || !n.contains('?'));
    fs::create_dir_all(a.path("doc/p")).unwrap();
    let mut text = String::new();
    for n in names {
        image::RgbImage::from_pixel(20, 10, image::Rgb([9, 9, 200]))
            .save(a.path("doc/p").join(n))
            .unwrap();
        let there = n
            .replace('%', "%25")
            .replace('#', "%23")
            .replace('?', "%3F")
            .replace('(', "\\(")
            .replace(')', "\\)");
        text += &format!("![m](<p/{there}>) ");
    }
    text += "![m](p/a\\(b\\).png)";
    let s = id(&a.open("doc/a.md", text.as_bytes()).unwrap());
    a.pick(&a.path("doc"));
    a.ask("allowFolder", json!({"session":s})).unwrap();
    for step in [
        json!({"op":"markup-to-pdf","width":595.0,"height":842.0,"margin":56.0}),
        json!({"op":"publish-markdown","format":"html","width":595.0,"height":842.0,"margin":56.0}),
    ] {
        let (_, out) = a.stage(&s, json!([step]));
        let told = out[0]["facts"]["warnings"].to_string();
        assert!(!told.contains("files-not-chosen"), "{told}");
    }
    // In another folder every address leads back to its picture.
    fs::create_dir(a.path("other")).unwrap();
    let list = a
        .ask("moved", json!({"session":s,"grant":a.grant("other/a.md")}))
        .unwrap();
    let wish = json!({"ask":"command","at":{"start":0,"end":0},"command":{"do":"addresses","list":list}});
    let r = a.ask("wish", json!({"session":s,"wish":wish})).unwrap();
    let step = json!({"step":"change","change":r["answer"]["data"],"before":{"start":0,"end":0},"joined":false});
    a.steps(&s, json!([step])).unwrap();
    let moved = a.text(&s);
    assert_eq!(
        moved.matches("../doc/p/").count(),
        text.matches("p/").count(),
        "{moved}"
    );
}
#[test]
fn what_was_shown_is_saved_and_nothing_that_is_out_of_date() {
    let a = app();
    fs::create_dir(a.path("doc")).unwrap();
    let picture = |c: u8| {
        let mut b = std::io::Cursor::new(vec![]);
        image::RgbImage::from_pixel(20, 10, image::Rgb([c, 9, 9]))
            .write_to(&mut b, image::ImageFormat::Png)
            .unwrap();
        b.into_inner()
    };
    fs::write(a.path("doc/mark.png"), picture(200)).unwrap();
    let s = id(&a.open("doc/a.md", b"# Title\n\n![m](mark.png)\n").unwrap());
    a.pick(&a.path("doc"));
    a.ask("allowFolder", json!({"session":s})).unwrap();
    let pdf = json!([{"op":"markup-to-pdf","width":595.0,"height":842.0,"margin":56.0}]);
    let stage = |steps: &Value| a.stage(&s, steps.clone());
    let save = |job: &str, to: &str| {
        let ask = json!({"session":s,"job":job,"grant":a.grant(to),"conflict":"number"});
        a.ask("saveStage", ask).unwrap()
    };
    // The file that is opened to be looked at has the bytes that are saved.
    let (job, out) = stage(&pdf);
    let shown = a.call(json!({"do":"useOutput","handle":out[0]["handle"]})).unwrap();
    assert_eq!(out[0]["name"], "a.pdf");
    let r = save(&job, "one.pdf");
    assert_eq!(
        (&r["stale"], &r["files"][0]["error"]),
        (&json!(false), &Value::Null),
        "{r}"
    );
    let bytes = fs::read(a.path("one.pdf")).unwrap();
    assert!(bytes.starts_with(b"%PDF") && shown["bytes"] == json!(bytes.len()));

    // A letter more, and the old pages can't be saved any more. Taken back, they can.
    let (job, _) = stage(&pdf);
    a.write(&s, [0, 0], "x", false);
    assert_eq!(save(&job, "two.pdf")["stale"], true);
    assert!(!a.path("two.pdf").exists());
    a.steps(&s, json!([{"step":"undo"}])).unwrap();
    assert_eq!(a.ask("isStaged", json!({"session":s,"job":job})).unwrap(), true);
    // The same for a picture that somebody else changed, or that is gone.
    fs::write(a.path("doc/mark.png"), picture(20)).unwrap();
    assert_eq!(save(&job, "two.pdf")["stale"], true);
    let (job, _) = stage(&pdf);
    fs::remove_file(a.path("doc/mark.png")).unwrap();
    assert_eq!(save(&job, "two.pdf")["stale"], true);
    assert!(!a.path("two.pdf").exists());
    fs::write(a.path("doc/mark.png"), picture(20)).unwrap();

    // Other formats take the same way, and the names of files stay.
    for (format, ending) in [("docx", "docx"), ("html", "html"), ("markdown", "zip")] {
        let steps = json!([{"op":"publish-markdown","format":format,"width":595.0,"height":842.0,"margin":56.0}]);
        let (job, out) = stage(&steps);
        assert_eq!(out[0]["name"], format!("a.{ending}"));
        assert!(!out[0]["facts"]["warnings"].as_array().unwrap().is_empty());
        let to = format!("all.{ending}");
        assert_eq!(save(&job, &to)["stale"], false);
        let b = fs::read(a.path(&to)).unwrap();
        if format == "markdown" {
            assert!(b.windows(15).any(|w| w == b"assets/mark.png"));
        }
    }
    assert_eq!(fs::read(a.path("doc/a.md")).unwrap(), b"# Title\n\n![m](mark.png)\n");
    let known = a.ask("publishing", json!({})).unwrap();
    assert_eq!(known["templates"].as_array().unwrap().len(), 5);
    assert!(known["formats"]
        .as_array()
        .unwrap()
        .iter()
        .all(|f| f["losses"] != json!([])));
    // Only the formats of a document can begin a stage.
    assert!(a
        .ask("stage", json!({"session":s,"steps":[{"op":"pdf-to-text"}]}))
        .is_err());
}

#[test]
fn a_selection_becomes_a_picture_and_an_old_one_is_not_saved() {
    let a = app();
    let text = "# 𝄞 Title\r\n\r\nOne ![m](mark.png) here.\r\n\r\nTwo.\r\n";
    fs::create_dir(a.path("doc")).unwrap();
    image::RgbImage::from_pixel(30, 30, image::Rgb([200, 0, 0]))
        .save(a.path("doc/mark.png"))
        .unwrap();
    let s = id(&a.open("doc/a.md", text.as_bytes()).unwrap());
    a.pick(&a.path("doc"));
    a.ask("allowFolder", json!({"session":s})).unwrap();
    let units = |w: &str| text[..text.find(w).unwrap()].encode_utf16().count();
    // The second paragraph alone. The address of the picture is another one in the file that is printed.
    let part = json!([units("One"), units("here.") + 5]);
    let steps = json!([
        {"op":"markup-to-pdf","width":595.0,"height":842.0,"margin":12.0,"markdown":{"part":part}},
        {"op":"render-pages","pages":"all","dpi":72.0,"format":"png"}
    ]);
    let (job, out) = a.stage(&s, steps);
    assert_eq!(out.as_array().unwrap().len(), 1, "{out}");
    let ask = json!({"session":s,"job":job,"grant":a.grant("part.png"),"conflict":"number"});
    assert_eq!(a.ask("saveStage", ask).unwrap()["stale"], false);
    let made = image::open(a.path("part.png")).unwrap().to_rgb8();
    assert!(made.width() < 200 && made.height() < 80, "{:?}", made.dimensions());
    assert!(
        made.pixels().any(|p| p.0[0] > 180 && p.0[1] < 30),
        "the picture is in it"
    );
    a.write(&s, [0, 0], "x", false);
    assert_eq!(a.ask("isStaged", json!({"session":s,"job":job})).unwrap(), false);
}

/// Everything other programs can read in a finished file: its bytes, the parts of an archive with their names, and
/// what is packed inside a PDF.
fn readable(name: &str, b: &[u8]) -> Vec<Vec<u8>> {
    let mut all = vec![b.to_vec()];
    if b.starts_with(b"PK") {
        let mut z = zip::ZipArchive::new(std::io::Cursor::new(b)).unwrap();
        for i in 0..z.len() {
            let mut f = z.by_index(i).unwrap();
            let mut part = f.name().unwrap().as_bytes().to_vec();
            part.push(b'\n');
            std::io::Read::read_to_end(&mut f, &mut part).unwrap();
            all.push(part);
        }
    }
    if name.ends_with(".pdf") {
        let t = tempfile::tempdir().unwrap();
        fs::write(t.path().join("a.pdf"), b).unwrap();
        for (program, args) in [
            (
                "qpdf",
                &["--qdf", "--object-streams=disable", "--decode-level=all", "a.pdf", "-"][..],
            ),
            ("pdftotext", &["a.pdf", "-"]),
            ("pdfinfo", &["a.pdf"]),
            ("pdfinfo", &["-meta", "a.pdf"]),
        ] {
            let o = std::process::Command::new(program)
                .args(args)
                .current_dir(t.path())
                .output()
                .unwrap_or_else(|e| panic!("{program}: {e}"));
            assert!(o.status.success(), "{program}: {}", String::from_utf8_lossy(&o.stderr));
            all.push(o.stdout);
        }
    }
    all
}
/// Whether words are in there, in one of the ways in which files write them.
fn holds(all: &[Vec<u8>], words: &str) -> bool {
    let hex = |b: &[u8]| b.iter().map(|b| format!("{b:02x}")).collect::<String>().into_bytes();
    let words = words.to_lowercase();
    let big: Vec<u8> = words.encode_utf16().flat_map(u16::to_be_bytes).collect();
    let little: Vec<u8> = words.encode_utf16().flat_map(u16::to_le_bytes).collect();
    let forms = [words.as_bytes().to_vec(), hex(words.as_bytes()), hex(&big), big, little];
    all.iter().any(|b| {
        let low = b.to_ascii_lowercase();
        forms.iter().any(|f| low.windows(f.len()).any(|w| w == f))
    })
}
fn mark(at: &Path) {
    fs::create_dir_all(at.parent().unwrap()).unwrap();
    image::RgbImage::from_pixel(20, 10, image::Rgb([9, 9, 200]))
        .save(at)
        .unwrap();
}
/// Every format a document can leave in.
fn formats() -> Vec<(&'static str, Value)> {
    let step = |f: &str| json!({"op":"publish-markdown","format":f,"width":595.0,"height":842.0,"margin":56.0});
    let mut all = vec![(
        "pdf",
        json!({"op":"markup-to-pdf","width":595.0,"height":842.0,"margin":56.0}),
    )];
    all.extend(["docx", "html", "html-files", "markdown", "svg"].map(|f| (f, step(f))));
    all
}

/// Whoever gets a published document learns nothing about the computer it was written on.
#[test]
fn published_documents_do_not_name_the_folders_of_this_computer() {
    let a = app();
    let home = a.path("private-desk-7");
    mark(&home.join("doc/pictures/mark.png"));
    mark(&home.join("shared/other.png"));
    fs::write(home.join("doc/sales.csv"), "month,sum\nMay,3\nJune,5\n").unwrap();
    fs::write(home.join("doc/notes.txt"), "Bring a rope.").unwrap();
    let chart = r#"{"data":{"url":"sales.csv"},"mark":"bar","encoding":{"x":{"field":"month","type":"nominal"},"y":{"field":"sum","type":"quantitative"}}}"#;
    let text = format!("---\ntitle: Harbour plan\nauthor: Ada Example\n---\n\n# Harbour plan\n\n![Quay](pictures/mark.png)\n\n![Shed](../shared/other.png)\n\n<img src=\"pictures/mark.png\">\n\n[Notes](notes.txt)\n\n```vega-lite\n{chart}\n```\n");
    // A file that is linked and drawn is gathered twice under one name.
    let twice = format!("{text}\n[Figures](sales.csv)\n");
    // Addresses as a person pastes them from this computer. A copy of the Markdown keeps the words of its author.
    let whole = home.to_string_lossy().replace('\\', "/");
    let pasted = format!("{text}\n![Mast](<{whole}/doc/pictures/mark.png>)\n\n![](<file:///{whole}/doc/gone.png>)\n\n[Map](<file://{whole}/map.pdf>) and [Log](<{whole}/log.txt>)\n\n<img src=\"{whole}/doc/pictures/mark.png\">\n<a href=\"file://{whole}/a.html\">Page</a>\n");
    // The folder with the application's temporary files is inside of this one.
    let temporary = a.dir.path().file_name().unwrap().to_string_lossy().into_owned();
    let private = ["private-desk-7", temporary.as_str()];
    for (kind, text) in [("own", &text), ("twice", &twice), ("pasted", &pasted)] {
        let name = format!("private-desk-7/doc/{kind}.md");
        let s = id(&a.open(&name, text.as_bytes()).unwrap());
        a.pick(&home);
        a.ask("allowFolder", json!({"session":s})).unwrap();
        for (format, step) in formats() {
            if (kind, format) == ("pasted", "markdown") {
                continue;
            }
            let (job, out) = a.stage(&s, json!([step]));
            assert!(!out.as_array().unwrap().is_empty(), "{format}");
            if kind != "pasted" {
                let told = out[0]["facts"]["warnings"].to_string();
                assert!(
                    !told.contains("files-not-chosen") && !told.contains("md-drawing"),
                    "{kind} {format}: {told}"
                );
            }
            let to = format!("{kind}-{format}-{}", out[0]["name"].as_str().unwrap());
            let r = a
                .ask(
                    "saveStage",
                    json!({"session":s,"job":job,"grant":a.grant(&to),"conflict":"number"}),
                )
                .unwrap();
            assert_eq!(
                (&r["stale"], &r["files"][0]["error"]),
                (&json!(false), &Value::Null),
                "{r}"
            );
            let all = readable(&to, &fs::read(a.path(&to)).unwrap());
            // The search finds what is there, so that finding nothing means something.
            let known = if format == "svg" { "<svg" } else { "Harbour plan" };
            assert!(holds(&all, known), "{to}: {known} is missing");
            for p in private {
                assert!(!holds(&all, p), "{to} names {p}");
            }
        }
    }
}

/// The same for files chosen one by one, where a picture of the same name lies in a folder far away.
#[test]
fn chosen_files_do_not_take_the_names_of_far_folders_along() {
    let a = app();
    mark(&a.path("desk/doc/pictures/mark.png"));
    mark(&a.path("private-desk-7/ada/mark.png"));
    fs::write(
        a.path("desk/doc/a.md"),
        "# Harbour plan\n\n![Quay](pictures/mark.png)\n",
    )
    .unwrap();
    let pick = |n: &str| {
        a.pick(&a.path(n));
        let f = a.call(json!({"do":"pickFiles"})).unwrap();
        json!({"handle":f[0]["handle"],"revision":f[0]["revision"]})
    };
    for (format, mut step) in formats() {
        if format == "svg" {
            continue;
        }
        step["files"] = json!([1, 2]);
        fs::create_dir_all(a.path(format)).unwrap();
        a.pick(&a.path(format));
        let to = a.call(json!({"do":"pickFolder"})).unwrap()["grant"].clone();
        let request = json!({
            "schema": 1,
            "inputs": [pick("desk/doc/a.md")],
            "extras": [pick("private-desk-7/ada/mark.png"), pick("desk/doc/pictures/mark.png")],
            "steps": [step],
            "destination": {"grant": to},
        });
        let job = a.call(json!({"do":"start","request":request})).unwrap();
        let done = a.wait(job.as_str().unwrap());
        assert_eq!(done["state"], json!(JobState::Completed), "{format}: {done}");
        let name = done["items"][0]["outputs"][0]["name"].as_str().unwrap().to_owned();
        let all = readable(&name, &fs::read(a.path(format).join(&name)).unwrap());
        assert!(holds(&all, "Harbour plan"), "{format}");
        assert!(!holds(&all, "private-desk-7"), "{format} names a folder far away");
        if format == "markdown" {
            assert!(holds(&all, "assets/"), "the picture goes along");
        }
    }
}
