//! Screen pictures and recordings, from the pieces the window sends to the file that is saved.
use ff_broker::*;
use image::{ImageFormat, Rgba, RgbaImage};
use serde_json::{json, Value};
use std::{
    io::Cursor,
    path::{Path, PathBuf},
    sync::{Arc, Mutex},
    time::{Duration, Instant},
};

#[derive(Default)]
struct Desk {
    files: Mutex<Vec<PathBuf>>,
    save: Mutex<Option<PathBuf>>,
    asked: Mutex<Vec<String>>,
    copied_picture: Mutex<Option<(u32, u32, Vec<u8>)>>,
    copied_file: Mutex<Option<PathBuf>>,
}
impl Shell for Desk {
    fn pick_files(&self, _: bool, _: &[&str]) -> Vec<PathBuf> {
        self.files.lock().unwrap().clone()
    }
    fn pick_folder(&self) -> Option<PathBuf> {
        None
    }
    fn pick_save(&self, name: &str) -> Option<PathBuf> {
        self.asked.lock().unwrap().push(name.into());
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
        self.copied_picture.lock().unwrap().clone()
    }
    fn copy_picture(&self, width: u32, height: u32, pixels: Vec<u8>) -> std::io::Result<()> {
        *self.copied_picture.lock().unwrap() = Some((width, height, pixels));
        Ok(())
    }
    fn copy_file(&self, path: &Path) -> std::io::Result<()> {
        *self.copied_file.lock().unwrap() = Some(path.to_path_buf());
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
    fn take(&self, ask: Value, bytes: &[u8]) -> Result<Value, ff_core::FfError> {
        self.b.take(&ask.to_string(), bytes)
    }
    fn start(&self, made: &str) -> String {
        self.take(json!({"step":"start","made":made}), &[]).unwrap()["take"]
            .as_str()
            .unwrap()
            .to_owned()
    }
    fn piece(&self, take: &str, at: usize, bytes: &[u8]) -> Result<Value, ff_core::FfError> {
        self.take(json!({"step":"piece","take":take,"at":at}), bytes)
    }
    fn choose(&self, name: &str) -> PathBuf {
        let to = self.dir.path().join(name);
        *self.shell.save.lock().unwrap() = Some(to.clone());
        to
    }
    fn run(&self, f: &Value, steps: Value) -> Value {
        let job = self.call(json!({"do":"start","request":{"schema":1,
            "inputs":[{"handle":f["handle"],"revision":f["revision"]}],"steps":steps,"pattern":"{stem}-edited.{ext}"}}));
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
}
const WEBM: &[u8] = &[0x1a, 0x45, 0xdf, 0xa3, 1, 2, 3, 4, 5, 6];

#[test]
fn pieces_are_joined_in_their_order_and_a_header_only_recording_is_not_published() {
    let a = App::new();
    let take = a.start("webm");
    a.piece(&take, 0, &WEBM[..6]).unwrap();
    assert!(a.piece(&take, 0, &WEBM[6..]).is_err(), "a repeated place is refused");
    assert_eq!(a.piece(&take, 6, &WEBM[6..]).unwrap(), 10);

    let folder = a.dir.path().join("cache/captures").join(format!("take-{take}"));
    assert_eq!(std::fs::read(folder.join("Screen recording.webm")).unwrap(), WEBM);

    // A header-only container is not a playable recording. Publishing fails and the bytes stay.
    assert!(a.take(json!({"step":"keep","take":take}), &[]).is_err());
    assert!(a.take(json!({"step":"save","take":take}), &[]).is_err());
    assert_eq!(std::fs::read(folder.join("Screen recording.webm")).unwrap(), WEBM);
    assert!(folder.join("take.json").is_file());

    // After publication failed the take is no longer live, so an ordinary discard removes only it.
    a.take(json!({"step":"drop","take":take}), &[]).unwrap();
    assert!(!folder.exists());
}

#[test]
fn only_a_whole_file_of_the_announced_kind_is_kept_or_saved() {
    let a = App::new();
    let to = a.choose("shot.png");
    let empty = a.start("png");
    let other = a.start("png");
    a.piece(&other, 0, b"#!/bin/sh\necho no\n").unwrap();
    for take in [empty, other] {
        for step in ["keep", "save"] {
            assert!(a.take(json!({"step":step,"take":take}), &[]).is_err(), "{step}");
        }
    }
    assert!(!to.exists() && a.shell.asked.lock().unwrap().is_empty());
    assert!(a.take(json!({"step":"start","made":"exe"}), &[]).is_err());
}

#[test]
fn a_piece_that_is_too_large_is_refused_and_a_dropped_take_is_gone() {
    let a = App::new();
    let take = a.start("webm");
    assert!(a.piece(&take, 0, &vec![0; (8 << 20) + 1]).is_err());
    a.piece(&take, 0, WEBM).unwrap();
    assert!(
        a.take(json!({"step":"drop","take":take}), &[]).is_err(),
        "a live recording is not deleted without an explicit release"
    );
    assert!(folder_of(&a, &take).join("Screen recording.webm").is_file());
    a.take(json!({"step":"drop","take":take,"release":true}), &[]).unwrap();
    assert!(a.piece(&take, WEBM.len(), WEBM).is_err());
    for made_up in ["..", "../../config", "0123"] {
        assert!(a.take(json!({"step":"drop","take":made_up}), &[]).is_err());
    }
}

#[test]
fn a_covered_part_of_a_screen_picture_is_not_in_the_saved_file() {
    let a = App::new();
    // Every pixel differs from its neighbours, so a copy of any of them would show.
    let shot = RgbaImage::from_fn(120, 90, |x, y| Rgba([(x * 2) as u8, (y * 2) as u8, 200, 255]));
    let mut png = Cursor::new(Vec::new());
    shot.write_to(&mut png, ImageFormat::Png).unwrap();
    let take = a.start("png");
    a.piece(&take, 0, png.get_ref()).unwrap();
    let file = a.take(json!({"step":"keep","take":take}), &[]).unwrap();
    assert_eq!(file["name"], "Screen picture.png");

    let output = a.run(
        &file,
        json!([{"op":"orient","mode":"auto"},
            {"op":"obscure","areas":[{"x":20,"y":30,"w":50,"h":25}],"mode":"opaque"},
            {"op":"metadata","policy":"remove-personal"},
            {"op":"encode","format":"png"}]),
    );
    let to = a.choose("covered.png");
    let g = a.call(json!({"do":"pickSave","name":"covered.png"}));
    let r = a.call(json!({"do":"saveDrafts","handles":[output["handle"]],"grant":g["grant"],"conflict":"number"}));
    assert!(r[0]["error"].is_null(), "{r}");

    let saved = image::open(&to).unwrap().to_rgba8();
    assert_eq!(saved.dimensions(), (120, 90));
    for (x, y, p) in saved.enumerate_pixels() {
        if (20..70).contains(&x) && (30..55).contains(&y) {
            assert_eq!(p.0, [0, 0, 0, 255], "covered at {x},{y}");
        } else {
            assert_eq!(p, shot.get_pixel(x, y), "kept at {x},{y}");
        }
    }
}

#[test]
fn repeated_captures_stay_independent_and_copy_real_pixels_to_clipboard() {
    let a = App::new();
    let make_png = |r: u8| {
        let img = RgbaImage::from_fn(4, 3, |_, _| Rgba([r, 92, 54, 255]));
        let mut buf = Cursor::new(Vec::new());
        img.write_to(&mut buf, ImageFormat::Png).unwrap();
        buf.into_inner()
    };

    let mut takes = Vec::new();
    for (idx, r) in [10u8, 80, 200].into_iter().enumerate() {
        let t = a.start("png");
        let bytes = make_png(r);
        a.piece(&t, 0, &bytes).unwrap();
        a.take(json!({"step":"keep","take":t}), &[]).unwrap();
        a.take(json!({"step":"meta","take":t,"label":format!("Shot {}", idx + 1)}), &[])
            .unwrap();
        takes.push(t);
    }

    // Copy the second take's pixels to clipboard and verify exact RGBA data.
    a.take(json!({"step":"copy","take":takes[1],"file":false}), &[])
        .unwrap();
    let (w, h, px) = a.shell.copied_picture.lock().unwrap().clone().unwrap();
    assert_eq!((w, h), (4, 3));
    assert_eq!(&px[..4], &[80, 92, 54, 255]);

    // Save the first take with a custom name without affecting the others.
    let to = a.choose("first-shot.png");
    let saved = a
        .take(json!({"step":"save","take":takes[0],"name":"first-shot.png"}), &[])
        .unwrap();
    assert_eq!(saved["name"], "first-shot.png");
    let reopened = image::open(&to).unwrap().to_rgba8();
    assert_eq!(reopened.get_pixel(0, 0).0, [10, 92, 54, 255]);

    // Discard the second take; third remains unsaved and intact.
    a.take(json!({"step":"drop","take":takes[1]}), &[]).unwrap();
    let list = a.take(json!({"step":"list"}), &[]).unwrap();
    let arr = list.as_array().unwrap();
    assert_eq!(arr.len(), 2);
    assert!(arr.iter().any(|x| x["take"] == takes[0] && x["status"] == "saved"));
    assert!(arr.iter().any(|x| x["take"] == takes[2] && x["status"] == "unsaved"));
}

#[test]
fn segmented_recordings_checkpoint_and_recover_without_a_4gib_hard_cap() {
    let a = App::new();
    let started = a
        .take(json!({"step":"start","made":"mp4","label":"Demo"}), &[])
        .unwrap();
    let take = started["take"].as_str().unwrap().to_owned();
    let most = started["most"].as_u64().unwrap();
    assert!(
        most > (4u64 << 30) || ff_export::disk::free(a.dir.path()).is_some_and(|f| f <= (4u64 << 30) + (200 << 20)),
        "recording limit should follow available disk space rather than a fixed 4 GiB ceiling"
    );

    let mp4_head = b"\x00\x00\x00\x18ftypisom\x00\x00\x02\x00";
    a.piece(&take, 0, mp4_head).unwrap();
    let seg1 = a.take(json!({"step":"segment","take":take}), &[]).unwrap();
    assert_eq!(seg1["segment"], 1);
    a.take(
        json!({"step":"piece","take":take,"at":0,"segment":1}),
        b"segment-one-data",
    )
    .unwrap();
    a.take(json!({"step":"meta","take":take,"bookmarks":[1500,4200]}), &[])
        .unwrap();

    // Active recording in the current run stays distinct from abandoned takes.
    let list = a.take(json!({"step":"list"}), &[]).unwrap();
    let entry = list.as_array().unwrap().iter().find(|x| x["take"] == take).unwrap();
    assert_eq!(entry["status"], "recording");
    assert_eq!(entry["active"], true);
    assert_eq!(entry["segments"], 2);
    assert_eq!(entry["bookmarks"], json!([1500, 4200]));

    // A live take is not opened or deleted by a request that is not its owner releasing it.
    assert!(a.take(json!({"step":"recover","take":take}), &[]).is_err());
    assert!(a.take(json!({"step":"drop","take":take}), &[]).is_err());
    let folder = folder_of(&a, &take);
    assert!(folder.join("Screen recording.mp4").is_file());
    assert!(folder.join("segment-0001.mp4").is_file());

    // Publishing the header-only segments fails and leaves every source file in place.
    assert!(a.take(json!({"step":"keep","take":take}), &[]).is_err());
    assert!(folder.join("Screen recording.mp4").is_file());
    assert!(folder.join("segment-0001.mp4").is_file());
    assert!(folder.join("take.json").is_file());

    let status = a.take(json!({"step":"status"}), &[]).unwrap();
    assert_eq!(status["takesCount"], 1);
    assert_eq!(status["unsavedCount"], 1);
}

fn folder_of(a: &App, take: &str) -> PathBuf {
    a.dir.path().join("cache/captures").join(format!("take-{take}"))
}

#[test]
fn real_multi_segment_recording_assembles_all_segments_and_reports_lost_intervals() {
    let ffmpeg = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../vendor/ffmpeg/quirehut-ffmpeg");
    let ffprobe = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../vendor/ffmpeg/quirehut-ffprobe");
    if !ffmpeg.is_file() || !ffprobe.is_file() {
        if std::env::var_os("FF_NEEDS_MEDIA").is_some() {
            panic!("media tools are required but quirehut-ffmpeg or quirehut-ffprobe is missing");
        }
        eprintln!("multi-segment decode test skipped: media tools are not in vendor/ffmpeg");
        return;
    }

    let a = App::new();
    let make_seg = |name: &str, rgb: [u8; 3], hz: f32| -> Vec<u8> {
        let img_path = a.dir.path().join(format!("{name}.png"));
        let wav_path = a.dir.path().join(format!("{name}.wav"));
        let out_path = a.dir.path().join(name);
        let img = RgbaImage::from_fn(160, 90, |_, _| Rgba([rgb[0], rgb[1], rgb[2], 255]));
        img.save(&img_path).unwrap();
        // Write 1 second of 16-bit mono PCM WAV at 48 kHz with a distinct sine frequency.
        let sr = 48_000u32;
        let data_bytes = sr * 2;
        let mut wav = Vec::with_capacity(44 + data_bytes as usize);
        wav.extend_from_slice(b"RIFF");
        wav.extend_from_slice(&(36 + data_bytes).to_le_bytes());
        wav.extend_from_slice(b"WAVEfmt ");
        wav.extend_from_slice(&16u32.to_le_bytes());
        wav.extend_from_slice(&1u16.to_le_bytes());
        wav.extend_from_slice(&1u16.to_le_bytes());
        wav.extend_from_slice(&sr.to_le_bytes());
        wav.extend_from_slice(&(sr * 2).to_le_bytes());
        wav.extend_from_slice(&2u16.to_le_bytes());
        wav.extend_from_slice(&16u16.to_le_bytes());
        wav.extend_from_slice(b"data");
        wav.extend_from_slice(&data_bytes.to_le_bytes());
        for i in 0..sr {
            let s = (2.0 * std::f32::consts::PI * hz * (i as f32) / (sr as f32)).sin();
            wav.extend_from_slice(&((s * 12_000.0) as i16).to_le_bytes());
        }
        std::fs::write(&wav_path, wav).unwrap();

        let st = std::process::Command::new(&ffmpeg)
            .args(["-y", "-v", "error", "-loop", "1", "-framerate", "15", "-i"])
            .arg(&img_path)
            .args(["-i"])
            .arg(&wav_path)
            .args([
                "-t",
                "1",
                "-pix_fmt",
                "yuv420p",
                "-c:v",
                "libvpx",
                "-c:a",
                "libopus",
                "-shortest",
            ])
            .arg(&out_path)
            .status()
            .unwrap();
        assert!(st.success(), "ffmpeg failed generating {name}");
        std::fs::read(&out_path).unwrap()
    };

    let s0 = make_seg("seg0.webm", [220, 20, 20], 440.0);
    let s1 = make_seg("seg1.webm", [20, 200, 40], 660.0);
    let s2 = make_seg("seg2.webm", [30, 80, 220], 880.0);

    let take = a.start("webm");
    a.piece(&take, 0, &s0).unwrap();
    a.take(json!({"step":"segment","take":take}), &[]).unwrap();
    a.take(json!({"step":"piece","take":take,"at":0,"segment":1}), &s1)
        .unwrap();
    a.take(json!({"step":"segment","take":take}), &[]).unwrap();
    a.take(json!({"step":"piece","take":take,"at":0,"segment":2}), &s2)
        .unwrap();
    a.take(json!({"step":"keep","take":take}), &[]).unwrap();

    let out_path = a.choose("assembled-3s.webm");
    let saved = a.take(json!({"step":"save","take":take}), &[]).unwrap();
    assert_eq!(saved["name"], "assembled-3s.webm");

    // Independently probe the assembled output: must be ~3.0s, not truncated to 1.0s.
    let probe = std::process::Command::new(&ffprobe)
        .args([
            "-v",
            "error",
            "-show_entries",
            "format=duration",
            "-of",
            "default=noprint_wrappers=1:nokey=1",
        ])
        .arg(&out_path)
        .output()
        .unwrap();
    assert!(probe.status.success());
    let dur: f64 = String::from_utf8_lossy(&probe.stdout).trim().parse().unwrap();
    assert!(
        (2.7..=3.4).contains(&dur),
        "expected ~3s assembled duration, got {dur}s"
    );

    let sample = |at: &str| -> [u8; 3] {
        let png = a.dir.path().join(format!("sample-{at}.png"));
        let st = std::process::Command::new(&ffmpeg)
            .args(["-y", "-v", "error", "-ss", at, "-i"])
            .arg(&out_path)
            .args(["-frames:v", "1"])
            .arg(&png)
            .status()
            .unwrap();
        assert!(st.success(), "could not decode a frame at {at}");
        let img = image::open(&png).unwrap().to_rgb8();
        img.get_pixel(img.width() / 2, img.height() / 2).0
    };
    let start = sample("0.2");
    assert!(
        start[0] > 140 && start[1] < 100,
        "start frame was not the first segment: {start:?}"
    );
    let middle = sample("1.2");
    assert!(
        middle[1] > 100 && middle[0] < 100,
        "middle frame was not the second segment: {middle:?}"
    );
    let end = sample("2.2");
    assert!(
        end[2] > 100 && end[0] < 120,
        "end frame was not the last segment: {end:?}"
    );

    // Simulate a missing middle segment and verify recovery reports lostSegments: [1].
    let take_dir = folder_of(&a, &take);
    std::fs::remove_file(take_dir.join("segment-0001.webm")).unwrap();
    let rec = a.take(json!({"step":"recover","take":take}), &[]).unwrap();
    assert_eq!(rec["lostSegments"], json!([1]));

    // A missing first segment is still recovered from the later ones.
    let gap = a.start("webm");
    a.piece(&gap, 0, &s0).unwrap();
    a.take(json!({"step":"segment","take":gap}), &[]).unwrap();
    a.take(json!({"step":"piece","take":gap,"at":0,"segment":1}), &s1)
        .unwrap();
    a.take(json!({"step":"segment","take":gap}), &[]).unwrap();
    a.take(json!({"step":"piece","take":gap,"at":0,"segment":2}), &s2)
        .unwrap();
    a.take(json!({"step":"keep","take":gap}), &[]).unwrap();
    let gap_dir = folder_of(&a, &gap);
    std::fs::remove_file(gap_dir.join("Screen recording.webm")).unwrap();
    let opened = a.take(json!({"step":"recover","take":gap}), &[]).unwrap();
    let lost = opened["lostSegments"].as_array().unwrap();
    assert!(lost.iter().any(|v| v.as_u64() == Some(0)), "{opened}");
    assert!(gap_dir.join("segment-0001.webm").is_file());
    assert!(gap_dir.join("segment-0002.webm").is_file());

    // Fake MP4 header (>128 bytes of garbage after ftyp) must fail recovery and keep the bytes.
    let bad = a.start("mp4");
    let mut garbage = b"\x00\x00\x00\x18ftypisom".to_vec();
    garbage.extend(vec![0xAB; 256]);
    a.piece(&bad, 0, &garbage).unwrap();
    assert!(a.take(json!({"step":"keep","take":bad}), &[]).is_err());
    assert!(folder_of(&a, &bad).join("Screen recording.mp4").is_file());
    assert!(a.take(json!({"step":"recover","take":bad}), &[]).is_err());
    assert!(folder_of(&a, &bad).join("Screen recording.mp4").is_file());
}

#[test]
fn opting_out_keeps_new_captures_in_the_working_folder_even_after_switching_back() {
    let a = App::new();
    let mut settings = a.call(json!({"do":"settings"}));
    settings["keepUnsaved"] = false.into();
    a.call(json!({"do":"setSettings","settings":settings}));
    let take = a.start("webm");
    assert!(!folder_of(&a, &take).exists());
    let shot = a.dir.path().join("test.png");
    RgbaImage::new(4, 3).save(&shot).unwrap();
    let photo = a.b.import_capture(&shot, "png", None).unwrap();
    let id = photo["take"].as_str().unwrap();
    assert!(!folder_of(&a, id).exists());
    settings["keepUnsaved"] = true.into();
    a.call(json!({"do":"setSettings","settings":settings}));
    a.piece(&take, 0, b"piece").unwrap();
    assert_eq!(a.take(json!({"step":"status"}), &[]).unwrap()["takesCount"], 2);
    assert_eq!(
        a.take(json!({"step":"list"}), &[]).unwrap().as_array().unwrap().len(),
        2
    );
    a.take(json!({"step":"drop","take":take,"release":true}), &[]).unwrap();
    a.take(json!({"step":"drop","take":id}), &[]).unwrap();
    assert!(shot.is_file());
}

#[test]
fn another_window_cannot_release_an_active_recording() {
    let a = App::new();
    let take = a.start("webm");
    let other = Broker::new(
        a.shell.clone(),
        Places {
            worker: Path::new(env!("CARGO_MANIFEST_DIR"))
                .join("../../target/debug")
                .join(format!("quirehut-worker{}", std::env::consts::EXE_SUFFIX)),
            // Share the active recording in the cache while keeping each mailbox private.
            config: a.dir.path().join("other-config"),
            cache: a.dir.path().join("cache"),
            version: "test".into(),
        },
    )
    .unwrap();
    assert!(other
        .take(&json!({"step":"drop","take":take,"release":true}).to_string(), &[])
        .is_err());
    a.piece(&take, 0, b"still recording").unwrap();
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let folder = folder_of(&a, &take);
        for p in [folder.parent().unwrap(), &folder.join("take.json")] {
            assert_eq!(std::fs::metadata(p).unwrap().permissions().mode() & 0o077, 0);
        }
    }
}
