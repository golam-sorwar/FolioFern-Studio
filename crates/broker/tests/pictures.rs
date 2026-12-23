//! A picture from the chosen file to the saved one, through the commands the page sends and the real worker.
use ff_broker::*;
use serde_json::{json, Value};
use std::{
    path::{Path, PathBuf},
    sync::{Arc, Mutex},
    time::{Duration, Instant},
};

#[derive(Default)]
struct Desk {
    files: Mutex<Vec<PathBuf>>,
    save: Mutex<Option<PathBuf>>,
    picture: Mutex<Option<(u32, u32, Vec<u8>)>>,
    file: Mutex<Option<PathBuf>>,
}
impl Shell for Desk {
    fn pick_files(&self, _: bool, _: &[&str]) -> Vec<PathBuf> {
        self.files.lock().unwrap().clone()
    }
    fn pick_folder(&self) -> Option<PathBuf> {
        None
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
    fn copy_picture(&self, w: u32, h: u32, px: Vec<u8>) -> std::io::Result<()> {
        *self.picture.lock().unwrap() = Some((w, h, px));
        Ok(())
    }
    fn copy_file(&self, p: &Path) -> std::io::Result<()> {
        *self.file.lock().unwrap() = Some(p.into());
        Ok(())
    }
    fn emit(&self, _: Event) {}
}
struct App {
    b: Arc<Broker>,
    shell: Arc<Desk>,
    dir: tempfile::TempDir,
}
impl App {
    fn new() -> Self {
        let dir = tempfile::tempdir().unwrap();
        let shell = Arc::new(Desk::default());
        let worker = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../target/debug")
            .join(format!("quirehut-worker{}", std::env::consts::EXE_SUFFIX));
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
        Self { b, shell, dir }
    }
    fn call(&self, v: Value) -> Value {
        match self.b.run(serde_json::from_value(v.clone()).unwrap()) {
            Ok(Reply::Json(v)) => v,
            Ok(Reply::Pixels(_)) => panic!("pixels"),
            Err(e) => panic!("{v}: {e:?}"),
        }
    }
    fn open(&self, p: &Path) -> Value {
        *self.shell.files.lock().unwrap() = vec![p.into()];
        self.call(json!({"do":"pickFiles","many":false,"kinds":["image"]}))[0].clone()
    }
    /// The only result of one file.
    fn run(&self, f: &Value, steps: Value) -> Value {
        let job = self.call(json!({"do":"start","request":{"schema":1,
            "inputs":[{"handle":f["handle"],"revision":f["revision"]}],"steps":steps,"pattern":"{stem}-new.{ext}"}}));
        let t = Instant::now();
        loop {
            let s = self.call(json!({"do":"snapshot","job":job}));
            if ["completed", "failed", "cancelled"].contains(&s["state"].as_str().unwrap()) {
                assert_eq!(s["state"], "completed", "{s}");
                return s["items"][0]["outputs"][0].clone();
            }
            assert!(t.elapsed() < Duration::from_secs(180));
            std::thread::sleep(Duration::from_millis(30));
        }
    }
    fn save(&self, output: &Value, name: &str) -> PathBuf {
        let to = self.dir.path().join(name);
        *self.shell.save.lock().unwrap() = Some(to.clone());
        let g = self.call(json!({"do":"pickSave","name":name}));
        let r =
            self.call(json!({"do":"saveDrafts","handles":[output["handle"]],"grant":g["grant"],"conflict":"number"}));
        assert!(r[0]["error"].is_null(), "{r}");
        to
    }
}
fn made(name: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../imaging/tests/made")
        .join(name)
}
/// A round subject before a green wall, moving to the right.
fn before_a_wall(to: &Path) {
    let mut e = image::codecs::gif::GifEncoder::new(std::fs::File::create(to).unwrap());
    for n in 0..3u32 {
        let i = image::RgbaImage::from_fn(120, 80, |x, y| {
            let r = ((x as f32 - 35.0 - 20.0 * n as f32).powi(2) + (y as f32 - 40.0).powi(2)).sqrt();
            image::Rgba(if r < 20.0 {
                [200, 60, 50, 255]
            } else {
                [40, 180, 70, 255]
            })
        });
        let d = image::Delay::from_numer_denom_ms(100 + 50 * n, 1);
        e.encode_frame(image::Frame::from_parts(i, 0, 0, d)).unwrap();
    }
}

#[test]
fn a_phone_photo_becomes_an_upload_and_its_copy_is_the_same_file() {
    let a = App::new();
    if a.call(json!({"do":"capabilities"}))["heic"] != true {
        return;
    }
    let from = a.dir.path().join("IMG_0001.HEIC");
    std::fs::copy(made("phone.heic"), &from).unwrap();
    let original = std::fs::read(&from).unwrap();
    let f = a.open(&from);
    let o = a.run(
        &f,
        json!([{"op":"orient","mode":"auto"},
            {"op":"resize","width":600,"height":600,"mode":"pad","background":"#ffffff"},
            {"op":"metadata","policy":"remove-personal"},
            {"op":"encode","format":"jpeg","maxBytes":199_999,"background":"#ffffff"}]),
    );
    a.call(json!({"do":"copyOutput","handle":o["handle"],"file":false}));
    let (w, h, px) = a.shell.picture.lock().unwrap().take().unwrap();
    assert_eq!((w, h, px.len()), (600, 600, 600 * 600 * 4));
    assert!(px[..3].iter().all(|v| *v >= 253), "white at the edge");
    a.call(json!({"do":"copyOutput","handle":o["handle"],"file":true}));
    let copy = a.shell.file.lock().unwrap().take().unwrap();
    assert_eq!(copy.file_name().unwrap(), "IMG_0001-new.jpg");

    let to = a.save(&o, "upload.jpg");
    let b = std::fs::read(&to).unwrap();
    assert!(b.len() < 200_000 && b.starts_with(&[0xFF, 0xD8]));
    assert_eq!(std::fs::read(&copy).unwrap(), b, "the copy outlives its draft");
    assert_eq!(image::image_dimensions(&to).unwrap(), (600, 600));
    assert!(!b.windows(4).any(|w| w == b"Exif"));
    assert_eq!(std::fs::read(&from).unwrap(), original, "the original stays");
    if let Ok(place) = std::env::var("FF_KEEP") {
        std::fs::copy(&to, Path::new(&place).join("upload.jpg")).unwrap();
    }
    a.b.close();
}

#[test]
fn a_moving_subject_leaves_its_wall_and_the_difference_is_measured() {
    let a = App::new();
    let from = a.dir.path().join("wall.gif");
    before_a_wall(&from);
    let f = a.open(&from);
    let cut = |format: &str| {
        a.run(
            &f,
            json!([{"op":"remove-background","background":null,"wall":{}},
                {"op":"encode","format":format,"quality":60}]),
        )
    };
    let (png, webp) = (cut("png"), cut("webp"));
    let p = a.save(&png, "cut.png");
    let d = image::codecs::png::PngDecoder::new(std::io::BufReader::new(std::fs::File::open(&p).unwrap())).unwrap();
    let frames = image::AnimationDecoder::into_frames(d.apng().unwrap())
        .collect_frames()
        .unwrap();
    assert_eq!(frames.len(), 3);
    for (n, f) in frames.iter().enumerate() {
        assert_eq!(f.delay().numer_denom_ms(), (100 + 50 * n as u32, 1));
        let i = f.buffer();
        assert_eq!(i.get_pixel(35 + 20 * n as u32, 40).0, [200, 60, 50, 255]);
        assert_eq!(i.get_pixel(3, 3)[3], 0);
    }
    let use_ = |o: &Value| a.call(json!({"do":"useOutput","handle":o["handle"],"keep":true}))["handle"].clone();
    let (l, r) = (use_(&png), use_(&webp));
    let d = a.call(json!({"do":"comparePictures","left":l,"right":r}));
    assert_eq!(
        (&d["frames"], &d["timing"], &d["identical"]),
        (&json!([3, 3]), &json!(0), &json!(false))
    );
    assert!(
        d["changed"].as_f64().unwrap() > 0.0 && d["mean"].as_f64().unwrap() < 5.0,
        "{d}"
    );
    assert_eq!(
        a.call(json!({"do":"comparePictures","left":l,"right":l}))["identical"],
        true
    );
    if let Ok(place) = std::env::var("FF_KEEP") {
        std::fs::copy(&p, Path::new(&place).join("cut.png")).unwrap();
        let w = a.save(&webp, "cut.webp");
        std::fs::copy(&w, Path::new(&place).join("cut.webp")).unwrap();
        std::fs::copy(&from, Path::new(&place).join("wall.gif")).unwrap();
    }
    a.b.close();
}
