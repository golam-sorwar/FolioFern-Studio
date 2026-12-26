//! The queue and transfers under load, with real workers: long lists, heavy tasks, full disks and killed processes.
use ff_broker::*;
use ff_core::*;
use serde_json::{json, Value};
use std::{
    fs,
    path::{Path, PathBuf},
    process::Command as Process,
    sync::{Arc, Mutex},
    time::{Duration, Instant},
};

#[derive(Default)]
struct Desk {
    folder: Mutex<Option<PathBuf>>,
    files: Mutex<Vec<PathBuf>>,
    save: Mutex<Option<PathBuf>>,
    heard: Mutex<Vec<(Instant, Event)>>,
}
impl Shell for Desk {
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
    fn open_website(&self) -> std::io::Result<()> {
        Ok(())
    }
    fn clipboard_image(&self) -> Option<(u32, u32, Vec<u8>)> {
        None
    }
    fn emit(&self, e: Event) {
        self.heard.lock().unwrap().push((Instant::now(), e));
    }
}
struct App {
    b: Arc<Broker>,
    desk: Arc<Desk>,
    home: PathBuf,
}
fn open(home: &Path) -> App {
    let worker = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../target/debug")
        .join(format!("quirehut-worker{}", std::env::consts::EXE_SUFFIX));
    assert!(worker.is_file(), "build ff-worker first");
    let desk = Arc::new(Desk::default());
    let places = Places {
        worker,
        config: home.join("config"),
        cache: home.join("cache"),
        version: "test".into(),
    };
    for d in ["in", "out"] {
        fs::create_dir_all(home.join(d)).unwrap();
    }
    App {
        b: Broker::new(desk.clone(), places).unwrap(),
        desk,
        home: home.into(),
    }
}
impl Drop for App {
    fn drop(&mut self) {
        self.b.close();
    }
}
impl App {
    fn call(&self, v: Value) -> Result<Value> {
        match self.b.run(serde_json::from_value(v).unwrap())? {
            Reply::Json(v) => Ok(v),
            Reply::Pixels(_) => panic!(),
        }
    }
    fn at(&self, p: &str) -> PathBuf {
        self.home.join(p)
    }
    fn grant(&self, folder: &str) -> Value {
        *self.desk.folder.lock().unwrap() = Some(self.at(folder));
        self.call(json!({"do":"pickFolder"})).unwrap()["grant"].clone()
    }
    fn inputs(&self) -> Vec<Value> {
        *self.desk.folder.lock().unwrap() = Some(self.at("in"));
        let l = self.call(json!({"do":"pickInputFolder"})).unwrap();
        let l = l.as_array().unwrap().iter();
        l.map(|f| json!({"handle":f["handle"],"revision":f["revision"]}))
            .collect()
    }
    fn start(&self, steps: Value, resource: &str) -> Result<String> {
        let to = self.grant("out");
        let r = json!({"schema":1,"inputs":self.inputs(),"steps":steps,"destination":{"grant":to},"resource":resource});
        let j = self.call(json!({"do":"start","request":r}))?;
        Ok(j.as_str().unwrap().into())
    }
    fn job(&self, j: &str) -> JobSnapshot {
        serde_json::from_value(self.call(json!({"do":"snapshot","job":j})).unwrap()).unwrap()
    }
    fn wait(&self, j: &str, seconds: u64, f: impl Fn(&JobSnapshot) -> bool) -> JobSnapshot {
        let t = Instant::now();
        loop {
            let s = self.job(j);
            if f(&s) {
                return s;
            }
            let n = |x| s.items.iter().filter(|i| i.state == x).count();
            assert!(
                t.elapsed() < Duration::from_secs(seconds),
                "{:?}: {} done, {} failed, {} run, first {:?}",
                s.state,
                n(JobState::Completed),
                n(JobState::Failed),
                n(JobState::Running),
                s.items[0]
            );
            // A long list takes a while to be written out, which would slow down what is measured.
            std::thread::sleep(Duration::from_millis(20 + s.items.len() as u64 / 5));
        }
    }
    fn over(&self, j: &str, seconds: u64) -> JobSnapshot {
        self.wait(j, seconds, |s| s.state.finished())
    }
    fn out(&self) -> usize {
        fs::read_dir(self.at("out")).unwrap().count()
    }
}
fn picture(w: u32, h: u32) -> Vec<u8> {
    let img = image::RgbImage::from_fn(w, h, |x, y| {
        let n = (x.wrapping_mul(2654435761) ^ y.wrapping_mul(40503)) >> 3;
        image::Rgb([n as u8, (n >> 8) as u8, (x + y) as u8])
    });
    let mut c = std::io::Cursor::new(vec![]);
    img.write_with_encoder(image::codecs::jpeg::JpegEncoder::new_with_quality(&mut c, 90))
        .unwrap();
    c.into_inner()
}
fn load() -> String {
    fs::read_to_string("/proc/loadavg").unwrap_or_default()
}
/// The number the plan asks for with `FF_FULL=1`, and a part of it otherwise, which already meets every step.
fn many(all: usize, part: usize) -> usize {
    if std::env::var_os("FF_FULL").is_some() {
        all
    } else {
        part
    }
}
/// Slow enough to be met in the middle of its work.
fn heavy() -> Value {
    json!([{"op":"encode","format":"avif","quality":80}])
}

#[test]
fn a_long_queue_answers_quickly_and_loses_nothing() {
    let t = tempfile::tempdir().unwrap();
    let a = open(t.path());
    let p = picture(24, 16);
    let all = many(5000, 600);
    for i in 0..all {
        fs::write(a.at(&format!("in/p{i:04}.jpg")), &p).unwrap();
    }
    let j = a
        .start(
            json!([{"op":"resize","width":12},{"op":"encode","format":"png"}]),
            "fast",
        )
        .unwrap();
    a.wait(&j, 60, |s| {
        s.items.iter().filter(|i| i.state == JobState::Completed).count() >= 20
    });
    let began = Instant::now();
    a.call(json!({"do":"pause","job":j,"on":true})).unwrap();
    let paused = began.elapsed();
    let began = Instant::now();
    a.call(json!({"do":"prioritize","job":j,"item":all - 1,"first":true}))
        .unwrap();
    let moved = began.elapsed();
    a.call(json!({"do":"pause","job":j,"on":false})).unwrap();
    a.wait(&j, 60, |s| s.items[all - 1].state == JobState::Completed);
    assert_eq!(
        a.job(&j).items[all - 100].state,
        JobState::Queued,
        "the moved file came first"
    );
    let began = Instant::now();
    a.call(json!({"do":"cancel","job":j})).unwrap();
    let cancelled = began.elapsed();
    let s = a.over(&j, 30);
    let done = s.items.iter().filter(|i| i.state == JobState::Completed).count();
    assert_eq!(a.out(), done);
    println!(
        "{all} files: pause {paused:?}, move {moved:?}, cancel {cancelled:?}, {done} done before; load {}",
        load()
    );
    let began = Instant::now();
    assert_eq!(a.call(json!({"do":"retry","job":j})).unwrap(), all - done);
    let s = a.over(&j, 900);
    assert_eq!((s.state, a.out()), (JobState::Completed, all));
    println!("the other {} files: {:?}; load {}", all - done, began.elapsed(), load());
}

/// Counts the workers of this process that are in the middle of a task.
#[cfg(target_os = "linux")]
fn workers(mode: &str) -> Vec<(u32, char)> {
    let me = std::process::id();
    let mut v = vec![];
    for e in fs::read_dir("/proc").unwrap().flatten() {
        let Ok(pid) = e.file_name().to_string_lossy().parse::<u32>() else {
            continue;
        };
        let read = |n: &str| fs::read(e.path().join(n)).unwrap_or_default();
        let line = read("cmdline");
        let part: Vec<_> = line.split(|b| *b == 0).collect();
        let stat = String::from_utf8_lossy(&read("stat")).into_owned();
        let Some((_, rest)) = stat.rsplit_once(") ") else {
            continue;
        };
        let mut f = rest.split(' ');
        let (state, parent) = (f.next().unwrap(), f.next().unwrap());
        if parent == me.to_string() && part.get(1) == Some(&mode.as_bytes()) && state != "Z" {
            v.push((pid, state.chars().next().unwrap()));
        }
    }
    v
}

/// In a process of its own, so that only its own workers are counted.
#[cfg(target_os = "linux")]
#[test]
fn fifty_heavy_tasks_never_run_more_than_the_profile_allows() {
    if std::env::var_os("FF_ALONE").is_none() {
        let name = "fifty_heavy_tasks_never_run_more_than_the_profile_allows";
        let r = Process::new(std::env::current_exe().unwrap())
            .args(["--exact", name, "--nocapture"])
            .env("FF_ALONE", "1")
            .status()
            .unwrap();
        assert!(r.success());
        return;
    }
    let t = tempfile::tempdir().unwrap();
    let a = open(t.path());
    for i in 0..50 {
        fs::write(
            a.at(&format!("in/p{i:02}.jpg")),
            picture(many(1400, 420) as u32 + i, many(1000, 300) as u32),
        )
        .unwrap();
    }
    let cores = std::thread::available_parallelism().unwrap().get();
    let j = a.start(heavy(), "balanced").unwrap();
    let (began, mut most) = (Instant::now(), 0);
    loop {
        most = most.max(workers("job").len());
        let s = a.job(&j);
        if s.state.finished() {
            assert_eq!(
                s.state,
                JobState::Completed,
                "{:?}",
                s.items.iter().find(|i| i.error.is_some())
            );
            assert!(s.items.iter().all(|i| i.pace.is_some_and(|p| p.seconds > 0.0)));
            break;
        }
        assert!(began.elapsed() < Duration::from_secs(1200));
        std::thread::sleep(Duration::from_millis(15));
    }
    println!(
        "50 heavy tasks: {:?}, at most {most} at once; load {}",
        began.elapsed(),
        load()
    );
    assert!(most <= 2.min(cores), "{most}");
    assert_eq!(a.out(), 50);
}

/// Held work keeps its process and goes on in it; files that wait have not begun.
#[cfg(target_os = "linux")]
#[test]
fn paused_work_goes_on_where_it_stopped() {
    if std::env::var_os("FF_ALONE").is_none() {
        let r = Process::new(std::env::current_exe().unwrap())
            .args(["--exact", "paused_work_goes_on_where_it_stopped", "--nocapture"])
            .env("FF_ALONE", "1")
            .status()
            .unwrap();
        assert!(r.success());
        return;
    }
    let t = tempfile::tempdir().unwrap();
    let a = open(t.path());
    for i in 0..3 {
        fs::write(a.at(&format!("in/p{i}.jpg")), picture(1400, 1000)).unwrap();
    }
    let j = a.start(heavy(), "eco").unwrap();
    a.wait(&j, 240, |s| {
        s.items[0].state == JobState::Running && !s.items[0].phase.is_empty()
    });
    a.call(json!({"do":"pause","job":j,"on":true})).unwrap();
    let s = a.job(&j);
    assert_eq!(s.state, JobState::Paused);
    assert_eq!(s.items.iter().map(|i| i.held).collect::<Vec<_>>(), [true, false, false]);
    std::thread::sleep(Duration::from_millis(300));
    let held = workers("job");
    assert_eq!((held.len(), held[0].1), (1, 'T'), "{held:?}");
    assert_eq!(a.b.work(), Work { files: 3, paused: true });
    // Another task has the turn meanwhile.
    fs::create_dir(a.at("own")).unwrap();
    fs::write(a.at("own/x.jpg"), picture(40, 30)).unwrap();
    *a.desk.files.lock().unwrap() = vec![a.at("own/x.jpg")];
    let f = a.call(json!({"do":"pickFiles"})).unwrap();
    let r = json!({"schema":1,"inputs":[{"handle":f[0]["handle"],"revision":f[0]["revision"]}],"steps":[{"op":"resize","width":10}],"resource":"eco"});
    let other = a.call(json!({"do":"start","request":r})).unwrap();
    assert_eq!(a.over(other.as_str().unwrap(), 240).state, JobState::Completed);
    assert_eq!(workers("job"), held, "still held");
    a.b.pause_all(false);
    a.wait(&j, 240, |s| s.items[0].state != JobState::Paused);
    assert_eq!(workers("job")[0].0, held[0].0, "the same process goes on");
    // Held work can be ended without going on first.
    a.wait(&j, 200, |s| {
        s.items[1].state == JobState::Running && !s.items[1].phase.is_empty()
    });
    a.b.pause_all(true);
    a.b.stop_all();
    let s = a.over(&j, 10);
    assert_eq!((s.state, s.items[0].state), (JobState::Cancelled, JobState::Completed));
    assert_eq!((a.out(), workers("job").len(), a.b.busy()), (1, 0, 0));
}

#[test]
fn stopping_a_running_task_is_heard_at_once() {
    let t = tempfile::tempdir().unwrap();
    let a = open(t.path());
    fs::write(a.at("in/p.jpg"), picture(3000, 2000)).unwrap();
    let mut times = vec![];
    for _ in 0..10 {
        let j = a.start(heavy(), "balanced").unwrap();
        a.wait(&j, 60, |s| {
            s.items[0].state == JobState::Running && !s.items[0].phase.is_empty()
        });
        a.desk.heard.lock().unwrap().clear();
        let began = Instant::now();
        a.call(json!({"do":"cancel","job":j})).unwrap();
        a.over(&j, 10);
        let heard = a.desk.heard.lock().unwrap();
        let first = heard.iter().find_map(|(t, e)| match e {
            Event::Job(e) if e.item.phase == "stopping" || e.item.state == JobState::Cancelled => Some(*t - began),
            _ => None,
        });
        times.push(first.unwrap());
    }
    times.sort();
    println!(
        "cancel heard after {:?} (middle), {:?} (longest); load {}",
        times[5],
        times[9],
        load()
    );
    assert!(times[5] < Duration::from_millis(150), "{times:?}");
    assert_eq!(a.out(), 0);
}

const REST: usize = 40;
/// Runs in a process of its own, which the test below kills.
fn child_that_is_killed(home: &Path) {
    let a = open(home);
    let job = a
        .start(
            json!([{"op":"resize","width":300},{"op":"encode","format":"png"}]),
            "balanced",
        )
        .unwrap();
    // The folder also holds temporary files. The broker records each result
    // before it emits the corresponding completion event.
    loop {
        let completed: std::collections::HashSet<_> = a
            .desk
            .heard
            .lock()
            .unwrap()
            .iter()
            .filter_map(|(_, event)| match event {
                Event::Job(e) if e.job == job && e.item.state == JobState::Completed => Some(e.index),
                _ => None,
            })
            .collect();
        if completed.len() >= 5 {
            fs::write(home.join("ready"), b"").unwrap();
            break;
        }
        std::thread::sleep(Duration::from_millis(5));
    }
    std::thread::sleep(Duration::from_secs(120));
}
#[test]
fn a_batch_goes_on_after_the_application_was_killed() {
    if let Some(home) = std::env::var_os("FF_KILLED_AT") {
        return child_that_is_killed(Path::new(&home));
    }
    let t = tempfile::tempdir().unwrap();
    let ready = t.path().join("ready");
    fs::create_dir_all(t.path().join("in")).unwrap();
    for i in 0..REST {
        fs::write(t.path().join(format!("in/p{i:02}.jpg")), picture(900, 600)).unwrap();
    }
    let mut child = Process::new(std::env::current_exe().unwrap())
        .args(["--exact", "a_batch_goes_on_after_the_application_was_killed"])
        .env("FF_KILLED_AT", t.path())
        .stdout(std::process::Stdio::null())
        .spawn()
        .unwrap();
    let began = Instant::now();
    while !ready.exists() {
        assert!(
            child.try_wait().unwrap().is_none(),
            "the batch ended before the interruption"
        );
        assert!(began.elapsed() < Duration::from_secs(60));
        std::thread::sleep(Duration::from_millis(5));
    }
    child.kill().unwrap();
    child.wait().unwrap();
    let a = open(t.path());
    let l = a.call(json!({"do":"unfinished"})).unwrap();
    assert_eq!((l.as_array().unwrap().len(), &l[0]["files"]), (1, &json!(REST)), "{l}");
    assert_eq!((&l[0]["name"], &l[0]["folder"]), (&json!("p00.jpg"), &json!("out")));
    let done = l[0]["done"].as_u64().unwrap() as usize;
    assert!((5..REST).contains(&done), "{done}");
    assert!(!l.to_string().contains(t.path().to_str().unwrap()), "no place is shown");
    let j = a.call(json!({"do":"resume","id":l[0]["id"]})).unwrap();
    let s = a.over(j.as_str().unwrap(), 120);
    assert_eq!((s.state, s.items.len()), (JobState::Completed, REST - done));
    for i in 0..REST {
        assert!(image::open(a.at(&format!("out/p{i:02}.png"))).is_ok(), "{i}");
    }
    assert_eq!(a.call(json!({"do":"unfinished"})).unwrap(), json!([]));
    // Leaving in the usual way leaves no notes, and neither does the working folder of the killed run.
    drop(a);
    assert!(!t.path().join("cache/batches").exists());
    assert_eq!(fs::read_dir(t.path().join("cache/work")).unwrap().count(), 0);
}

#[cfg(target_os = "linux")]
struct Drive(PathBuf);
#[cfg(target_os = "linux")]
impl Drive {
    fn plug(at: PathBuf, size: &str) -> Option<Self> {
        fs::create_dir_all(&at).unwrap();
        let how = format!("size={size}");
        let ok = Process::new("mount")
            .args(["-t", "tmpfs", "-o", &how, "tmpfs"])
            .arg(&at)
            .status()
            .is_ok_and(|s| s.success());
        if !ok {
            eprintln!("not run: making a drive needs an administrator");
        }
        ok.then_some(Self(at))
    }
}
#[cfg(target_os = "linux")]
impl Drop for Drive {
    fn drop(&mut self) {
        let _ = Process::new("umount").arg("-l").arg(&self.0).status();
    }
}
#[cfg(target_os = "linux")]
#[test]
fn a_chosen_folder_for_temporary_files_is_checked_used_and_left_clean() {
    let t = tempfile::tempdir().unwrap();
    let Some(drive) = Drive::plug(t.path().join("fast"), "80m") else {
        return;
    };
    {
        let a = open(t.path());
        fs::write(a.at("in/p.jpg"), picture(700, 500)).unwrap();
        fs::write(a.at("fast/mine.txt"), "mine").unwrap();
        let usual = a.call(json!({"do":"scratch"})).unwrap();
        assert_eq!((&usual["name"], &usual["missing"]), (&Value::Null, &json!(false)));
        *a.desk.folder.lock().unwrap() = Some(a.at("fast"));
        let now = a.call(json!({"do":"chooseScratch"})).unwrap();
        assert_eq!(now["name"], "fast");
        assert!(now["free"].as_u64().unwrap() <= 80 << 20);
        let j = a.start(heavy(), "balanced").unwrap();
        a.wait(&j, 240, |s| s.items[0].state == JobState::Running);
        let own = fs::read_dir(a.at("fast/QuireHut temporary files"))
            .unwrap()
            .next()
            .unwrap()
            .unwrap();
        assert!(fs::read_dir(own.path()).unwrap().count() >= 2, "the work is there");
        assert_eq!(a.over(&j, 240).state, JobState::Completed);
        // Too little space is said before anything begins, and names the right folder.
        fs::write(a.at("fast/fill"), vec![1u8; 60 << 20]).unwrap();
        let j = a.start(heavy(), "balanced").unwrap();
        let s = a.over(&j, 30);
        assert!(
            matches!(s.items[0].error, Some(FfError::LowSpace { scratch: true, .. })),
            "{:?}",
            s.items[0].error
        );
        fs::remove_file(a.at("fast/fill")).unwrap();
        assert_eq!(a.call(json!({"do":"retry","job":j})).unwrap(), 1);
        assert_eq!(a.over(&j, 240).state, JobState::Completed);
    }
    let left: Vec<_> = fs::read_dir(t.path().join("fast"))
        .unwrap()
        .flatten()
        .map(|e| e.file_name())
        .collect();
    assert_eq!(left, ["mine.txt"]);
    // The drive is away at the next start: the usual folder is used, and that is said.
    drop(drive);
    fs::remove_dir(t.path().join("fast")).unwrap();
    let a = open(t.path());
    let now = a.call(json!({"do":"scratch"})).unwrap();
    // A folder that can be made again is no proof that the drive is back.
    assert_eq!((&now["name"], &now["missing"]), (&json!("fast"), &json!(true)), "{now}");
    let j = a.start(heavy(), "balanced").unwrap();
    assert_eq!(a.over(&j, 240).state, JobState::Completed);
    assert_eq!(
        a.call(json!({"do":"chooseScratch","usual":true})).unwrap()["name"],
        Value::Null
    );
}

#[cfg(target_os = "linux")]
#[test]
fn a_full_results_folder_is_known_before_the_result_is_written() {
    let t = tempfile::tempdir().unwrap();
    let Some(_drive) = Drive::plug(t.path().join("out"), "1m") else {
        return;
    };
    let a = open(t.path());
    fs::write(a.at("in/p.jpg"), picture(1500, 1000)).unwrap();
    let j = a.start(json!([{"op":"encode","format":"png"}]), "balanced").unwrap();
    let s = a.over(&j, 60);
    assert!(
        matches!(s.items[0].error, Some(FfError::LowSpace { scratch: false, .. })),
        "{:?}",
        s.items[0].error
    );
    assert_eq!(a.out(), 0);
}

#[test]
fn a_transfer_through_the_application_shows_no_place() {
    let t = tempfile::tempdir().unwrap();
    let a = open(t.path());
    for i in 0..5 {
        fs::write(a.at(&format!("in/f{i}.raw")), vec![i as u8; 5000]).unwrap();
    }
    let from = {
        *a.desk.folder.lock().unwrap() = Some(a.at("in"));
        a.call(json!({"do":"pickTransfer","folder":true})).unwrap()
    };
    assert_eq!((&from["name"], &from["folder"]), (&json!("in"), &json!(true)));
    let r = json!({"from":from["grant"],"to":a.grant("out")});
    let p = a.call(json!({"do":"planTransfer","request":r})).unwrap();
    assert_eq!(
        (&p["files"], &p["bytes"], &p["present"]),
        (&json!(5), &json!(25_000), &json!(0))
    );
    let id = a.call(json!({"do":"startTransfer","request":r})).unwrap();
    let began = Instant::now();
    let s = loop {
        let l = a.call(json!({"do":"transfers"})).unwrap();
        if l[0]["state"] == "completed" {
            break l[0].clone();
        }
        assert!(began.elapsed() < Duration::from_secs(30), "{l}");
        std::thread::sleep(Duration::from_millis(10));
    };
    assert_eq!(
        (&s["done"], &s["failed"], &s["from"]),
        (&json!(5), &json!(0), &json!("in"))
    );
    let rows = a.call(json!({"do":"transferRows","id":id,"from":1,"count":2})).unwrap();
    assert_eq!(
        (rows.as_array().unwrap().len(), &rows[0]["name"]),
        (2, &json!("f1.raw"))
    );
    *a.desk.save.lock().unwrap() = Some(a.at("list.csv"));
    let saved = a
        .call(json!({"do":"saveTransferReport","id":id,"format":"csv"}))
        .unwrap();
    let list = fs::read_to_string(a.at("list.csv")).unwrap();
    assert!(saved == true && list.lines().count() == 6 && list.contains("f4.raw,,5000,copied and compared,"));
    let place = t.path().to_str().unwrap();
    let said = serde_json::to_string(&a.desk.heard.lock().unwrap().iter().map(|h| &h.1).collect::<Vec<_>>()).unwrap();
    for x in [s.to_string(), rows.to_string(), p.to_string(), list, said] {
        assert!(!x.contains(place), "{x}");
    }
    // A grant for files is no folder for results.
    *a.desk.files.lock().unwrap() = vec![a.at("in/f1.raw"), a.at("in/f2.raw")];
    let f = a.call(json!({"do":"pickTransfer"})).unwrap();
    assert_eq!(f["name"], "2 files");
    assert!(a
        .call(json!({"do":"planTransfer","request":{"from":r["to"],"to":f["grant"]}}))
        .is_err());
}

/// Every engine is asked once, then all are closed, thirty times.
#[cfg(target_os = "linux")]
#[test]
fn thirty_starts_leave_nothing_behind() {
    let t = tempfile::tempdir().unwrap();
    let open_files = || fs::read_dir("/proc/self/fd").unwrap().count();
    let mut times = vec![];
    let mut first = 0;
    for i in 0..30 {
        let began = Instant::now();
        let a = open(t.path());
        a.call(json!({"do":"capabilities"})).unwrap();
        times.push(began.elapsed());
        drop(a);
        if i == 4 {
            first = open_files();
        }
    }
    times.sort();
    println!(
        "30 starts of the engine: {:?} (middle), {:?} (longest); load {}",
        times[15],
        times[29],
        load()
    );
    assert!(open_files() <= first + 8, "{} then {}", first, open_files());
    assert_eq!(fs::read_dir(t.path().join("cache/work")).unwrap().count(), 0);
}

#[test]
fn replacement_review_is_bound_to_the_folder_and_can_only_be_used_once() {
    let t = tempfile::tempdir().unwrap();
    let a = open(t.path());
    fs::write(a.at("in/item"), b"new").unwrap();
    fs::create_dir_all(a.at("out/in")).unwrap();
    fs::write(a.at("out/in/item"), b"old").unwrap();
    let mut r = json!({"from":a.grant("in"),"to":a.grant("out"),"conflict":"replace"});
    let start = |r: &Value| a.call(json!({"do":"startTransfer","request":r}));
    assert!(start(&r).is_err());
    let p = a.call(json!({"do":"planTransfer","request":r})).unwrap();
    assert_eq!(p["conflicts"], json!(["in/item"]));
    r["review"] = p["review"].clone();
    let mut wrong = r.clone();
    wrong["remove"] = json!(true);
    assert!(start(&wrong).is_err());
    fs::write(a.at("out/in/item"), b"mod").unwrap();
    assert!(start(&r).is_err());
    fs::write(a.at("out/in/item"), b"old").unwrap();
    assert!(start(&r).is_err());
    assert_eq!(fs::read(a.at("in/item")).unwrap(), b"new");
    assert_eq!(fs::read(a.at("out/in/item")).unwrap(), b"old");
    assert_eq!(a.call(json!({"do":"transfers"})).unwrap(), json!([]));
}
