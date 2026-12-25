//! Editing of video and sound, checked with another FFmpeg on the computer. Every file is made here.
use ff_core::{
    protocol::{Input, Produced, Work},
    FfError, MediaAsk, Operation, Result,
};
use ff_worker::{
    media::{self, look},
    pipeline,
};
use serde_json::{json, Value};
use std::{
    fs,
    path::{Path, PathBuf},
    process::Command,
};

struct Bench {
    dir: tempfile::TempDir,
    n: std::cell::Cell<usize>,
}

fn system_dir() -> Option<&'static Path> {
    ["/usr/bin", "/opt/homebrew/bin", "/usr/local/bin"]
        .into_iter()
        .map(Path::new)
        .find(|dir| ["ffmpeg", "ffprobe"].iter().all(|n| dir.join(n).is_file()))
}

/// Needs our engine and a second FFmpeg that looks at the results, as on Ubuntu.
fn bench() -> Option<Bench> {
    let ours = media::available();
    assert!(
        ours || std::env::var_os("FF_NEEDS_MEDIA").is_none(),
        "run node scripts/ffmpeg.mjs"
    );
    let independent = system_dir().is_some();
    assert!(
        independent || std::env::var_os("FF_NEEDS_MEDIA").is_none(),
        "install system ffmpeg and ffprobe for independent verification"
    );
    if !ours || !independent {
        eprintln!("SKIP media: requires QuireHut media engine and system ffmpeg/ffprobe");
        return None;
    }
    Some(Bench {
        dir: tempfile::tempdir().unwrap(),
        n: Default::default(),
    })
}

fn independent(program: &str) -> Command {
    let mut cmd = Command::new(system_dir().unwrap().join(program));
    // Parallel test cases would otherwise each use the entire machine.
    if program == "ffmpeg" {
        cmd.args([
            "-nostdin",
            "-threads",
            "2",
            "-filter_threads",
            "2",
            "-filter_complex_threads",
            "2",
        ]);
    }
    cmd
}

fn system(program: &str, args: &[&str]) -> Vec<u8> {
    let out = independent(program).args(args).output().unwrap();
    let said = String::from_utf8_lossy(&out.stderr);
    assert!(
        out.status.success(),
        "{program} {args:?} returned {}: {said}",
        out.status
    );
    out.stdout
}

fn show(file: &Path) -> Value {
    let args = [
        "-v",
        "error",
        "-of",
        "json",
        "-show_streams",
        "-show_format",
        "-show_chapters",
    ];
    serde_json::from_slice(&system("ffprobe", &[&args[..], &[file.to_str().unwrap()]].concat())).unwrap()
}
fn of_kind<'a>(v: &'a Value, kind: &str) -> Vec<&'a Value> {
    let all = v["streams"].as_array().unwrap();
    all.iter().filter(|s| s["codec_type"] == kind).collect()
}
fn seconds(v: &Value) -> f64 {
    v["format"]["duration"].as_str().unwrap().parse().unwrap()
}

impl Bench {
    fn path(&self, name: &str) -> PathBuf {
        self.dir.path().join(name)
    }
    /// Makes a source with the other FFmpeg. Names in braces stand for files of this folder.
    fn make(&self, name: &str, args: &str) -> PathBuf {
        self.make_with(independent("ffmpeg"), name, args)
    }

    fn make_with(&self, mut c: Command, name: &str, args: &str) -> PathBuf {
        let to = self.path(name);
        c.current_dir(self.dir.path()).args(["-v", "error", "-y"]);
        for a in args.split(" | ") {
            c.arg(a);
        }
        let out = c.args(["-threads", "2"]).arg(&to).output().unwrap();
        assert!(out.status.success(), "{name}: {}", String::from_utf8_lossy(&out.stderr));
        to
    }
    /// A white picture and a tone at the start of every second, and in between a moving pattern and silence.
    fn beat(&self, name: &str, seconds: u32, more: &str) -> PathBuf {
        let sound = "aevalsrc=if(lt(mod(t\\,1)\\,0.06)\\,0.5*sin(2*PI*1000*t)\\,0):s=48000";
        self.make(
            name,
            &format!(
                "-f | lavfi | -i | testsrc2=s=320x180:r=30:d={seconds},eq=brightness=-0.4,drawbox=color=white:t=fill:enable='lt(mod(t\\,1)\\,0.09)' | -f | lavfi | -i | {sound}:d={seconds} | -c:v | libx264 | -g | 15 | -pix_fmt | yuv420p | -c:a | aac | {more}"
            ),
        )
    }
    fn go(&self, files: &[&Path], format: &str, settings: Value) -> Result<Vec<Produced>> {
        self.n.set(self.n.get() + 1);
        let out = self.path(&format!("out-{}", self.n.get()));
        fs::create_dir(&out).unwrap();
        let before: Vec<_> = files.iter().map(|f| fs::read(f).unwrap()).collect();
        let work = Work {
            inputs: files
                .iter()
                .map(|f| Input {
                    path: f.to_path_buf(),
                    name: f.file_name().unwrap().to_string_lossy().into(),
                    ..Default::default()
                })
                .collect(),
            steps: vec![Operation::Media {
                format: format.into(),
                settings,
            }],
            out,
        };
        let made = pipeline::run(&work, &|_, _, _| {});
        for (f, b) in files.iter().zip(before) {
            assert_eq!(fs::read(f).unwrap(), b, "an original changed");
        }
        made
    }
    fn one(&self, files: &[&Path], format: &str, settings: Value) -> Produced {
        let said = settings.to_string();
        let mut made = self
            .go(files, format, settings)
            .unwrap_or_else(|e| panic!("{format} {said}: {e:?}"));
        assert_eq!(made.len(), 1);
        let p = made.remove(0);
        if !matches!(format, "png" | "jpg" | "srt" | "vtt" | "gif") {
            system(
                "ffmpeg",
                &[
                    "-v",
                    "error",
                    "-xerror",
                    "-i",
                    p.file.to_str().unwrap(),
                    "-map",
                    "0:v?",
                    "-map",
                    "0:a?",
                    "-enc_time_base",
                    "demux",
                    "-f",
                    "null",
                    "-",
                ],
            );
        }
        p
    }
}

/// The times at which something begins, from its strength over time.
fn onsets(levels: impl Iterator<Item = (f64, f64)>, least: f64, apart: f64) -> Vec<f64> {
    let (mut out, mut last) = (vec![], f64::MIN);
    for (t, v) in levels {
        if v >= least {
            if t - last > apart {
                out.push(t);
            }
            last = t;
        }
    }
    out
}

fn times(file: &Path) -> Vec<f64> {
    let f = file.to_str().unwrap();
    let args = [
        "-v",
        "error",
        "-select_streams",
        "V:0",
        "-show_entries",
        "frame=pts_time",
        "-of",
        "csv=p=0",
        f,
    ];
    let said = String::from_utf8(system("ffprobe", &args)).unwrap();
    said.lines()
        .filter_map(|l| l.trim_end_matches(',').parse().ok())
        .collect()
}

fn flashes(file: &Path) -> Vec<f64> {
    let f = file.to_str().unwrap();
    let args = [
        "-v",
        "error",
        "-i",
        f,
        "-map",
        "0:V:0",
        "-fps_mode",
        "passthrough",
        "-vf",
        "scale=8:8:flags=area,format=gray",
        "-f",
        "rawvideo",
        "-",
    ];
    let raw = system("ffmpeg", &args);
    let light = raw.chunks(64).map(|c| c.iter().map(|&v| v as f64).sum::<f64>() / 64.);
    onsets(times(file).into_iter().zip(light), 200., 0.2)
}

fn beeps(file: &Path) -> Vec<f64> {
    let f = file.to_str().unwrap();
    let args = [
        "-v",
        "error",
        "-i",
        f,
        "-map",
        "0:a:0",
        "-af",
        "aresample=async=1:first_pts=0",
        "-ac",
        "1",
        "-ar",
        "48000",
        "-f",
        "s16le",
        "-",
    ];
    let raw = system("ffmpeg", &args);
    let level = raw.chunks(2).enumerate().map(|(i, b)| {
        (
            i as f64 / 48000.,
            i16::from_le_bytes([b[0], b[1]]).unsigned_abs() as f64,
        )
    });
    onsets(level, 4000., 0.2)
}

/// How far the sound is from its picture at the beginning, in the middle and at the end, in milliseconds.
fn apart(file: &Path, count: usize) -> [f64; 3] {
    let (seen, heard) = (flashes(file), beeps(file));
    assert_eq!((seen.len(), heard.len()), (count, count), "{seen:?} {heard:?}");
    let of = |i: usize| (heard[i] - seen[i]) * 1000.;
    let all = [of(0), of(count / 2), of(count - 1)];
    eprintln!("sound after picture: {all:.1?} ms");
    all
}
fn together(file: &Path, count: usize) {
    let all = apart(file, count);
    assert!(all.iter().all(|v| v.abs() < 40.), "{all:?}");
}

#[test]
fn removed_parts_leave_picture_and_sound_together() {
    let Some(b) = bench() else { return };
    let source = b.beat("beat.mp4", 20, "-ac | 2");
    // Parts that begin and end between pictures.
    let cuts = json!([[3.51, 6.26], [9.4, 9.913], [15.333, 17.7]]);
    let left = 20. - 2.75 - 0.513 - 2.367;
    for (ext, more) in [
        ("mp4", json!({})),
        ("webm", json!({})),
        ("mkv", json!({"codec":"av1"})),
        ("mp4", json!({"speed":1.5})),
    ] {
        let mut s = json!({"cuts": cuts, "preset": "small"});
        s.as_object_mut().unwrap().extend(more.as_object().unwrap().clone());
        let made = b.one(&[&source], ext, s.clone());
        let speed = s["speed"].as_f64().unwrap_or(1.);
        let now = seconds(&show(&made.file));
        assert!((now - left / speed).abs() < 0.08, "{ext} {s}: {now}");
        // 20 beats, less those at 4, 5, 6, 16 and 17 seconds.
        together(&made.file, 15);
    }
    for speed in [0.5, 2.5] {
        let made = b.one(&[&source], "mp4", json!({"speed": speed, "preset": "small"}));
        together(&made.file, 20);
    }
    let trimmed = b.one(&[&source], "mp4", json!({"start": 2.4, "duration": 10.}));
    together(&trimmed.file, 10);
}

#[test]
fn uneven_frame_times_are_kept() {
    let Some(b) = bench() else { return };
    let source = b.make(
        "uneven.mkv",
        "-f | lavfi | -i | testsrc2=s=320x180:r=60:d=6 | -vf | select='if(lt(t,2),not(mod(n,2)),if(lt(t,4),not(mod(n,5)),1))' | -fps_mode | vfr | -c:v | libx264 | -pix_fmt | yuv420p",
    );
    let old = times(&source);
    let details = look::probe(&source).unwrap();
    assert_eq!(details["variable"], true, "{details}");
    for codec in ["h264", "av1", "vp9"] {
        let made = b.one(&[&source], "mp4", json!({"codec": codec, "preset": "small"}));
        let new = times(&made.file);
        assert_eq!(new.len(), old.len(), "{codec}");
        let worst = old
            .iter()
            .zip(&new)
            .map(|(a, b)| (a - old[0] - (b - new[0])).abs())
            .fold(0., f64::max);
        eprintln!("{codec}: {} pictures, furthest {:.2} ms", new.len(), worst * 1000.);
        assert!(worst < 0.0015, "{codec}: {worst}");
    }
    // An even rate is made only when somebody asks for one.
    let even = b.one(&[&source], "mp4", json!({"fps": 25., "preset": "small"}));
    let gaps: Vec<f64> = times(&even.file).windows(2).map(|w| w[1] - w[0]).collect();
    assert!(gaps.iter().all(|g| (g - 0.04).abs() < 0.001));
}

#[test]
fn hdr_stays_hdr_unless_ordinary_colours_are_chosen() {
    let Some(b) = bench() else { return };
    let source = b.make(
        "hdr.mkv",
        "-f | lavfi | -i | testsrc2=s=320x180:r=25:d=2,format=yuv420p10le | -c:v | libx264 | -profile:v | high10 | -x264-params | colorprim=bt2020:transfer=smpte2084:colormatrix=bt2020nc | -color_primaries | bt2020 | -color_trc | smpte2084 | -colorspace | bt2020nc",
    );
    let colours = |file: &Path| {
        let v = show(file);
        let s = of_kind(&v, "video")[0].clone();
        ["codec_name", "pix_fmt", "color_transfer", "color_primaries"].map(|k| s[k].as_str().unwrap_or("").to_owned())
    };
    // Some system FFmpeg builds drop the transfer and primaries unless x264 writes them directly.
    assert_eq!(colours(&source), ["h264", "yuv420p10le", "smpte2084", "bt2020"]);
    let kept = b.one(&[&source], "mp4", json!({}));
    assert_eq!(colours(&kept.file), ["av1", "yuv420p10le", "smpte2084", "bt2020"]);
    let plain = b.one(&[&source], "mp4", json!({"hdr": "standard"}));
    assert_eq!(colours(&plain.file), ["h264", "yuv420p", "bt709", "bt709"]);
    let copy = b.one(&[&source], "mov", json!({"preset": "original"}));
    assert_eq!(colours(&copy.file)[2], "smpte2084");
    for s in [json!({"codec": "h264"}), json!({"text": "Mark"})] {
        assert!(matches!(
            b.go(&[&source], "mp4", s),
            Err(FfError::InvalidRequest { .. })
        ));
    }
}

#[test]
fn a_file_is_divided_without_losing_or_repeating_anything() {
    let Some(b) = bench() else { return };
    let source = b.beat("beat.mp4", 12, "-ac | 1");
    let count = |f: &Path| times(f).len();
    let whole = count(&source);
    let parts = |s: Value| {
        let mut all = json!({"task": "split", "preset": "original"});
        all.as_object_mut().unwrap().extend(s.as_object().unwrap().clone());
        b.go(&[&source], "mp4", all).unwrap()
    };
    // Copied parts start at a key frame, here every half second.
    let made = parts(json!({"by": "duration", "every": 3.8}));
    assert_eq!(
        made.iter().map(|p| p.part.as_str()).collect::<Vec<_>>(),
        ["01", "02", "03", "04"]
    );
    assert_eq!(made.iter().map(|p| count(&p.file)).sum::<usize>(), whole);
    // Divided between two beats, because a block of sound at an edge may belong to both sides.
    let made = parts(json!({"by": "times", "times": [3.3, 6.4, 9.4]}));
    for (p, beats) in made.iter().zip([4, 3, 3, 2]) {
        together(&p.file, beats);
    }
    let made = parts(json!({"by": "count", "count": 2, "preset": "small"}));
    assert_eq!(made.iter().map(|p| count(&p.file)).sum::<usize>(), whole);
    for p in &made {
        assert!((seconds(&show(&p.file)) - 6.).abs() < 0.05);
        together(&p.file, 6);
    }
    let limit = source.metadata().unwrap().len() / 3;
    let made = parts(json!({"by": "size", "partBytes": limit}));
    assert!(made.len() >= 3 && made.iter().all(|p| p.facts.bytes <= limit));
    assert_eq!(made.iter().map(|p| count(&p.file)).sum::<usize>(), whole);
    let refused = b.go(
        &[&source],
        "mp4",
        json!({"task":"split","preset":"original","by":"chapters"}),
    );
    assert!(matches!(refused, Err(FfError::InvalidRequest { .. })));
}

#[test]
fn chapters_follow_removed_parts_and_divide_a_file() {
    let Some(b) = bench() else { return };
    fs::write(b.path("marks.txt"), ";FFMETADATA1\ntitle=Talk\n[CHAPTER]\nTIMEBASE=1/1000\nSTART=0\nEND=4000\ntitle=Start; here\n[CHAPTER]\nTIMEBASE=1/1000\nSTART=4000\nEND=7000\ntitle=Middle\n[CHAPTER]\nTIMEBASE=1/1000\nSTART=7000\nEND=10000\ntitle=End\n").unwrap();
    let source = b.make(
        "talk.m4a",
        "-f | lavfi | -i | sine=440:d=10 | -i | marks.txt | -map | 0 | -map_metadata | 1 | -c:a | aac",
    );
    let chapters = |p: &Path| -> Vec<(f64, f64, String)> {
        let n = |v: &Value| v.as_str().unwrap().parse().unwrap();
        show(p)["chapters"]
            .as_array()
            .unwrap()
            .iter()
            .map(|c| {
                (
                    n(&c["start_time"]),
                    n(&c["end_time"]),
                    c["tags"]["title"].as_str().unwrap().to_owned(),
                )
            })
            .collect()
    };
    let kept = b.one(&[&source], "m4a", json!({}));
    assert_eq!(chapters(&kept.file).len(), 3);
    let cut = b.one(&[&source], "m4a", json!({"cuts": [[2, 3], [4, 7]]}));
    let found = chapters(&cut.file);
    assert_eq!(found.len(), 2, "{found:?}");
    assert_eq!(found[0].2, "Start; here");
    assert!((found[0].1 - 3.).abs() < 0.01 && (found[1].0 - 3.).abs() < 0.01 && (found[1].1 - 6.).abs() < 0.01);
    let parts = b
        .go(&[&source], "mp3", json!({"task": "split", "by": "chapters"}))
        .unwrap();
    let names: Vec<_> = parts.iter().map(|p| p.part.as_str()).collect();
    assert_eq!(names, ["01 Start; here", "02 Middle", "03 End"]);
    let lengths: Vec<f64> = parts.iter().map(|p| seconds(&show(&p.file))).collect();
    assert!(
        (lengths.iter().sum::<f64>() - 10.).abs() < 0.2 && (lengths[0] - 4.).abs() < 0.08,
        "{lengths:?}"
    );
}

#[test]
fn sound_is_divided_at_silence() {
    let Some(b) = bench() else { return };
    let source = b.make(
        "words.wav",
        "-f | lavfi | -i | aevalsrc='if(lt(mod(t,4),2.5),0.3*sin(2*PI*300*t),0.0005*sin(9000*t))':s=44100:d=11.5",
    );
    let parts = b
        .go(
            &[&source],
            "flac",
            json!({"task": "split", "by": "silence", "silenceSeconds": 1.}),
        )
        .unwrap();
    let lengths: Vec<f64> = parts.iter().map(|p| seconds(&show(&p.file))).collect();
    // The pauses are at 2.5 to 4 and 6.5 to 8 seconds, and each is divided in its middle.
    assert_eq!(lengths.len(), 3, "{lengths:?}");
    assert!(
        (lengths[0] - 3.25).abs() < 0.05 && (lengths[1] - 4.).abs() < 0.05,
        "{lengths:?}"
    );
    let strict = json!({"task": "split", "by": "silence", "silenceDb": -80.});
    assert!(b.go(&[&source], "flac", strict).is_err());
}

fn samples(file: &Path) -> Vec<i16> {
    let raw = system(
        "ffmpeg",
        &[
            "-v",
            "error",
            "-i",
            file.to_str().unwrap(),
            "-ac",
            "1",
            "-f",
            "s16le",
            "-",
        ],
    );
    raw.chunks(2).map(|b| i16::from_le_bytes([b[0], b[1]])).collect()
}

#[test]
fn joined_music_has_no_gap() {
    let Some(b) = bench() else { return };
    let whole = b.make("whole.wav", "-f | lavfi | -i | sine=441:r=44100:d=6");
    for (ext, codec) in [
        ("flac", "flac"),
        ("mp3", "libmp3lame"),
        ("m4a", "aac"),
        ("ogg", "libvorbis"),
    ] {
        let [one, two] = [("a", "-t | 2.5"), ("b", "-ss | 2.5")].map(|(n, part)| {
            let name = format!("{n}.{ext}");
            let args = format!("-i | whole.wav | {part} | -c:a | {codec} | -b:a | 192k");
            // Homebrew's standard build decodes Vorbis but lacks its encoder.
            // Only make this fixture with the pinned encoder. The system reader
            // still identifies the input and decodes the complete joined result.
            if ext == "ogg" {
                let encoder = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../vendor/ffmpeg/quirehut-ffmpeg");
                if encoder.is_file() {
                    let path = b.make_with(Command::new(encoder), &name, &args);
                    assert_eq!(of_kind(&show(&path), "audio")[0]["codec_name"], "vorbis");
                    return path;
                }
            }
            b.make(&name, &args)
        });
        let made = b.one(&[&one, &two], "flac", json!({"task": "merge"}));
        let (old, new) = (samples(&whole), samples(&made.file));
        // The engine takes away what these formats add at both ends, up to a few samples of the last block.
        assert!(
            old.len().abs_diff(new.len()) < 1200,
            "{ext}: {} and {}",
            old.len(),
            new.len()
        );
        let seam = 2 * 44100 + 22050;
        let around = &new[seam - 2000..seam + 2000];
        // A 441 Hz tone at 44100 Hz passes its peak every 50 samples; a gap would be a longer quiet stretch.
        let quiet = around
            .windows(60)
            .map(|w| w.iter().map(|v| v.unsigned_abs()).max().unwrap())
            .min()
            .unwrap();
        let loud = old.iter().map(|v| v.unsigned_abs()).max().unwrap();
        eprintln!(
            "{ext}: {} samples of {}, quietest {quiet} of {loud}",
            new.len(),
            old.len()
        );
        assert!(quiet as f64 > loud as f64 * 0.8, "{ext}: {quiet} of {loud}");
    }
}

#[test]
fn different_clips_become_one_film() {
    let Some(b) = bench() else { return };
    let one = b.beat("one.mp4", 5, "-ac | 2");
    let two = b.make(
        "two.webm",
        "-f | lavfi | -i | testsrc2=s=180x320:r=24:d=2,eq=brightness=-0.4 | -c:v | libvpx",
    );
    let three = b.beat("three.mkv", 4, "-ac | 1 | -ar | 32000");
    let made = b.one(&[&one, &two, &three], "mp4", json!({"task": "merge", "preset": "high"}));
    let v = show(&made.file);
    assert!((seconds(&v) - 11.).abs() < 0.1, "{}", seconds(&v));
    assert_eq!((made.facts.width, made.facts.height), (Some(320), Some(180)));
    assert_eq!(v["chapters"].as_array().unwrap().len(), 3);
    assert_eq!(v["chapters"][1]["tags"]["title"], "two");
    // The silent clip in the middle must not pull the sound of the next one forward.
    together(&made.file, 9);
    // Clips made the same way are joined as they are.
    let again = b.beat("again.mp4", 3, "-ac | 2");
    let made = b.one(&[&one, &again], "mp4", json!({"task": "merge", "preset": "original"}));
    assert_eq!(times(&made.file).len(), 8 * 30);
    together(&made.file, 8);
    let refused = b.go(&[&one, &three], "mp4", json!({"task": "merge", "preset": "original"}));
    assert!(matches!(refused, Err(FfError::InvalidRequest { .. })));
}

#[test]
fn loudness_reaches_its_aim() {
    let Some(b) = bench() else { return };
    // Quiet at first and louder later, so one look at the beginning would be wrong.
    let source = b.make(
        "quiet.wav",
        "-f | lavfi | -i | aevalsrc='(0.01+0.004*t)*sin(2*PI*500*t)':s=48000:d=20",
    );
    for aim in [-16., -23.] {
        let made = b.one(&[&source], "flac", json!({"normalize": true, "loudness": aim}));
        let out = independent("ffmpeg")
            .args([
                "-nostats",
                "-i",
                made.file.to_str().unwrap(),
                "-af",
                "ebur128",
                "-f",
                "null",
                "-",
            ])
            .output()
            .unwrap();
        let said = String::from_utf8_lossy(&out.stderr).into_owned();
        assert!(out.status.success(), "ffmpeg returned {}: {said}", out.status);
        let (_, end) = said.rsplit_once("I:").unwrap();
        let now: f64 = end.split_whitespace().next().unwrap().parse().unwrap();
        eprintln!("asked for {aim}, got {now} LUFS");
        assert!((now - aim).abs() < 0.6, "{aim}: {now}");
        // Raised as one: the end stays louder than the beginning by as much as before.
        let v = samples(&made.file);
        let peak = |a: usize| {
            v[a..a + 24000]
                .iter()
                .map(|v| v.unsigned_abs() as f64)
                .fold(0., f64::max)
        };
        let ratio = peak(18 * 48000) / peak(48000);
        assert!((ratio - 0.084 / 0.016).abs() < 0.6, "{ratio}");
    }
    let silence = b.make("none.wav", "-f | lavfi | -i | anullsrc=d=2");
    b.one(&[&silence], "mp3", json!({"normalize": true}));
}

#[test]
fn sound_settings_do_what_they_say() {
    let Some(b) = bench() else { return };
    let source = b.make(
        "both.wav",
        "-f | lavfi | -i | aevalsrc=0.4*sin(2*PI*300*t)|0.1*sin(2*PI*2000*t):s=48000:d=4",
    );
    let level = |v: &[i16]| v.iter().map(|v| v.unsigned_abs()).max().unwrap() as f64 / 32768.;
    let left = samples(&b.one(&[&source], "aiff", json!({"channelMode": "left"})).file);
    let right = samples(&b.one(&[&source], "wav", json!({"channelMode": "right"})).file);
    assert!((level(&left) - 0.4).abs() < 0.01 && (level(&right) - 0.1).abs() < 0.01);
    let faded = samples(
        &b.one(
            &[&source],
            "flac",
            json!({"channelMode": "left", "fadeIn": 1., "fadeOut": 1.}),
        )
        .file,
    );
    let end = faded.len() - 2400;
    assert!(level(&faded[..2400]) < 0.04 && level(&faded[end..]) < 0.04 && level(&faded[90000..100000]) > 0.35);
    let codec = |p: &Produced| {
        of_kind(&show(&p.file), "audio")[0]["codec_name"]
            .as_str()
            .unwrap()
            .to_owned()
    };
    assert_eq!(codec(&b.one(&[&source], "aiff", json!({}))), "pcm_s16be");
    assert_eq!(codec(&b.one(&[&source], "wav", json!({"bits": 24}))), "pcm_s24le");
    // 24 bits stay 24 bits without being asked for.
    let deep = b.make("deep.wav", "-i | both.wav | -c:a | pcm_s24le");
    assert_eq!(codec(&b.one(&[&deep], "aiff", json!({}))), "pcm_s24be");
    let flac = show(&b.one(&[&deep], "flac", json!({})).file);
    assert_eq!(flac["streams"][0]["bits_per_raw_sample"], "24");

    let music = b.make(
        "music.wav",
        "-f | lavfi | -i | aevalsrc='0.4*sin(2*PI*300*t)*lt(mod(t,4),2)':s=44100:d=12",
    );
    let rates = |p: &Path| -> Vec<u64> {
        let args = [
            "-v",
            "error",
            "-show_entries",
            "packet=size",
            "-of",
            "csv=p=0",
            p.to_str().unwrap(),
        ];
        let said = String::from_utf8(system("ffprobe", &args)).unwrap();
        said.lines()
            .filter_map(|l| l.trim_end_matches(',').parse().ok())
            .collect()
    };
    let spread = |v: Vec<u64>| v.iter().max().unwrap() - v.iter().min().unwrap();
    let constant = rates(
        &b.one(&[&music], "mp3", json!({"audioKbps": 160, "rateMode": "constant"}))
            .file,
    );
    let variable = rates(
        &b.one(&[&music], "mp3", json!({"audioKbps": 160, "rateMode": "variable"}))
            .file,
    );
    assert!(spread(constant) <= 1 && spread(variable) > 100);
    let opus = rates(&b.one(&[&music], "opus", json!({"rateMode": "constant"})).file);
    assert!(spread(opus[1..opus.len() - 1].to_vec()) <= 1);
}

#[test]
fn a_cover_is_added_and_kept() {
    let Some(b) = bench() else { return };
    let source = b.make("song.wav", "-f | lavfi | -i | sine=300:d=2");
    let cover = b.make("cover.png", "-f | lavfi | -i | color=red:s=600x600 | -frames:v | 1");
    let covers = |p: &Path| {
        let v = show(p);
        of_kind(&v, "video")
            .iter()
            .filter(|s| s["disposition"]["attached_pic"] == 1)
            .count()
    };
    for ext in ["mp3", "m4a", "flac"] {
        let made = b.one(
            &[&source, &cover],
            ext,
            json!({"picture": true, "title": "Rain", "artist": "Nobody"}),
        );
        assert_eq!(covers(&made.file), 1, "{ext}");
        let tags = show(&made.file)["format"]["tags"].to_string();
        assert!(tags.contains("Rain") && tags.contains("Nobody"), "{ext} {tags}");
        let named = b.path(&format!("covered.{ext}"));
        fs::copy(&made.file, &named).unwrap();
        // Converting again keeps it, and leaving out details removes it.
        assert_eq!(covers(&b.one(&[&named], "mp3", json!({})).file), 1, "{ext}");
        assert_eq!(covers(&b.one(&[&named], "mp3", json!({"stripMetadata": true})).file), 0);
    }
    assert!(b.go(&[&source, &cover], "wav", json!({"picture": true})).is_err());
}

#[test]
fn adding_or_replacing_sound_with_the_original_preset_is_refused() {
    let Some(b) = bench() else { return };
    let silent = b.make(
        "silent.mp4",
        "-f | lavfi | -i | testsrc2=s=160x90:r=25:d=2 | -c:v | libx264",
    );
    let music = b.make("tone.mp3", "-f | lavfi | -i | sine=3000:d=1 | -c:a | libmp3lame");
    for sound in ["replace", "mix", "add"] {
        for format in ["mp4", "mkv"] {
            let err = b
                .go(
                    &[&silent, &music],
                    format,
                    json!({"sound": sound, "preset": "original"}),
                )
                .expect_err("copying cannot add, mix or replace sound");
            assert!(err.to_string().contains("encoding preset"), "{sound} {format}: {err:?}");
        }
    }
}

fn picture_hash(file: &Path) -> String {
    let said = system(
        "ffmpeg",
        &[
            "-v",
            "error",
            "-i",
            file.to_str().unwrap(),
            "-map",
            "0:V:0",
            "-c:v",
            "copy",
            "-f",
            "hash",
            "-hash",
            "sha256",
            "-",
        ],
    );
    String::from_utf8(said).unwrap().trim().to_owned()
}

#[test]
fn adding_or_replacing_sound_copies_the_unmodified_picture_stream() {
    let Some(b) = bench() else { return };
    let film = b.make(
        "film.mp4",
        "-f | lavfi | -i | testsrc2=s=160x90:r=25:d=2 | -f | lavfi | -i | sine=300:d=2 | -c:v | libx264 | -c:a | aac",
    );
    let music = b.make("music.mp3", "-f | lavfi | -i | sine=3000:d=1 | -c:a | libmp3lame");
    let original = picture_hash(&film);
    for sound in ["mix", "replace", "add"] {
        let made = b.one(&[&film, &music], "mp4", json!({"sound": sound}));
        assert!(
            !made.facts.warnings.iter().any(|w| w.code == "av1-instead"),
            "{sound} emitted false av1-instead warning: {:?}",
            made.facts.warnings
        );
        assert_eq!(
            picture_hash(&made.file),
            original,
            "{sound} re-encoded the picture instead of copying it"
        );
        let info = show(&made.file);
        assert_eq!(of_kind(&info, "video")[0]["codec_name"], "h264", "{sound}");
    }
    // A container that cannot hold H.264 has to convert the picture; requesting a height does too.
    let webm = b.one(&[&film, &music], "webm", json!({"sound": "replace"})).file;
    assert_eq!(of_kind(&show(&webm), "video")[0]["codec_name"], "vp9");
    assert_ne!(picture_hash(&webm), original);
    let smaller = b
        .one(&[&film, &music], "mp4", json!({"sound": "replace", "height": 64}))
        .file;
    assert_ne!(picture_hash(&smaller), original);
    assert_eq!(of_kind(&show(&smaller), "video")[0]["height"], 64);
}

#[test]
fn a_second_sound_is_mixed_added_or_put_in_place() {
    let Some(b) = bench() else { return };
    let film = b.make(
        "film.mp4",
        "-f | lavfi | -i | testsrc2=s=160x90:r=25:d=6 | -f | lavfi | -i | sine=300:d=6 | -c:v | libx264 | -c:a | aac",
    );
    let silent = b.make("silent.mp4", "-i | film.mp4 | -an | -c:v | copy");
    let music = b.make("music.mp3", "-f | lavfi | -i | sine=3000:d=1.5 | -c:a | libmp3lame");
    let energy = |p: &Path, at: f64, band: u32| -> f64 {
        let filter = format!("bandpass=f={band}:width_type=h:w=100,volumedetect");
        let out = independent("ffmpeg")
            .args([
                "-nostats",
                "-ss",
                &at.to_string(),
                "-t",
                "0.8",
                "-i",
                p.to_str().unwrap(),
                "-map",
                "0:a:0",
                "-af",
                &filter,
                "-f",
                "null",
                "-",
            ])
            .output()
            .unwrap();
        let said = String::from_utf8_lossy(&out.stderr).into_owned();
        assert!(out.status.success(), "ffmpeg returned {}: {said}", out.status);
        let (_, v) = said.split_once("mean_volume: ").unwrap();
        v.split_whitespace().next().unwrap().parse().unwrap()
    };
    let mixed = b
        .one(
            &[&film, &music],
            "mp4",
            json!({"sound": "mix", "soundStart": 2., "preset": "small"}),
        )
        .file;
    assert!(energy(&mixed, 0.5, 3000) < -55. && energy(&mixed, 2.3, 3000) > -40. && energy(&mixed, 4.5, 3000) < -55.);
    assert!(energy(&mixed, 0.5, 300) > -40. && energy(&mixed, 2.3, 300) > -40.);
    let again = json!({"sound": "replace", "soundLoop": true, "preset": "small"});
    let replaced = b.one(&[&film, &music], "mp4", again).file;
    assert!(energy(&replaced, 4.8, 3000) > -40. && energy(&replaced, 4.8, 300) < -45.);
    let replaced_info = show(&replaced);
    assert_eq!(of_kind(&replaced_info, "audio").len(), 1);
    assert_eq!(of_kind(&replaced_info, "video").len(), 1);
    assert!(
        (seconds(&replaced_info) - 6.).abs() < 0.1,
        "{}",
        seconds(&replaced_info)
    );
    let tracks = |p: &Path| of_kind(&show(p), "audio").len();
    assert_eq!(tracks(&b.one(&[&film, &music], "mkv", json!({"sound": "add"})).file), 2);
    let given = b.one(&[&silent, &music], "mp4", json!({"sound": "mix"})).file;
    assert_eq!(tracks(&given), 1);
    assert!((seconds(&show(&given)) - 6.).abs() < 0.1);
}

const WORDS: &str =
    "1\n00:00:01,000 --> 00:00:02,000\nHello there\n\n2\n00:00:04,000 --> 00:00:05,000\n<i>Second</i> line\n\n";

/// The average light of the lower and the upper part of the picture at a time.
fn halves(file: &Path, at: f64) -> (f64, f64) {
    let args = [
        "-v",
        "error",
        "-ss",
        &at.to_string(),
        "-i",
        file.to_str().unwrap(),
        "-frames:v",
        "1",
        "-vf",
        "scale=32:18:flags=area,format=gray",
        "-f",
        "rawvideo",
        "-",
    ];
    let raw = system("ffmpeg", &args);
    let mean = |v: &[u8]| v.iter().map(|&v| v as f64).sum::<f64>() / v.len() as f64;
    (mean(&raw[32 * 12..]), mean(&raw[..32 * 9]))
}

#[test]
fn subtitles_are_taken_out_moved_added_and_burned_in() {
    let Some(b) = bench() else { return };
    fs::write(b.path("words.srt"), WORDS).unwrap();
    let source = b.make(
        "grey.mkv",
        "-f | lavfi | -i | color=0x303030:s=640x360:r=25:d=6 | -i | words.srt | -c:v | libx264 | -c:s | ass | -metadata:s:s:0 | language=eng",
    );
    let text = |p: &Produced| fs::read_to_string(&p.file).unwrap();
    let out = b.one(
        &[&source],
        "srt",
        json!({"task": "captions", "captionTrack": 0, "captionShift": -0.5}),
    );
    assert!(
        text(&out).contains("00:00:00,500 --> 00:00:01,500\nHello there"),
        "{}",
        text(&out)
    );
    let web = b.one(&[&source], "vtt", json!({"task": "captions"}));
    assert!(text(&web).starts_with("WEBVTT\n\n00:00:01.000 --> 00:00:02.000\n"));

    let words = b.path("words.srt");
    let plain = b.make("plain.mp4", "-i | grey.mkv | -map | 0:v | -c:v | copy");
    let burned = b.one(
        &[&plain, &words],
        "mp4",
        json!({"captions": "burn", "captionShift": 0.5, "preset": "high"}),
    );
    assert_eq!(of_kind(&show(&burned.file), "subtitle").len(), 0);
    let empty = halves(&burned.file, 0.7);
    for (at, shown) in [(0.7, false), (1.7, true), (2.8, false), (4.7, true), (5.8, false)] {
        let (low, high) = halves(&burned.file, at);
        assert_eq!(low - empty.0 > 0.7, shown, "{at}: {low} against {}", empty.0);
        assert!((high - empty.1).abs() < 1.);
    }
    let added = b.one(&[&plain, &words], "mp4", json!({"captions": "add"}));
    assert_eq!(of_kind(&show(&added.file), "subtitle")[0]["codec_name"], "mov_text");

    // Copying video with original preset or copy codec keeps the added subtitle and never drops it.
    let plain_hash = picture_hash(&plain);
    assert_eq!(picture_hash(&added.file), plain_hash);
    assert!(b.go(&[&plain], "mp4", json!({"captionShift":0.5})).is_err());
    let shifted = b.one(&[&added.file], "mp4", json!({"captionShift":0.5,"preset":"high"}));
    assert_eq!(picture_hash(&shifted.file), plain_hash);
    let extracted = text(&b.one(&[&shifted.file], "srt", json!({"task":"captions"})));
    assert!(extracted.contains("00:00:01,500 --> 00:00:02,500"), "{extracted}");
    let resized = b.one(&[&plain, &words], "mp4", json!({"captions":"add","height":180}));
    assert_eq!(resized.facts.height, Some(180));
    assert_ne!(picture_hash(&resized.file), plain_hash);
    let kept = b.one(&[&source, &words], "mkv", json!({"captions":"add","preset":"high"}));
    let tracks = show(&kept.file);
    let text_tracks = of_kind(&tracks, "subtitle");
    assert_eq!(text_tracks.len(), 2);
    assert_eq!(text_tracks[0]["codec_name"], "ass");
    assert_eq!(text_tracks[1]["codec_name"], "subrip");
    for settings in [
        json!({"captions": "add", "preset": "original"}),
        json!({"captions": "add", "codec": "copy"}),
    ] {
        let copied = b.one(&[&plain, &words], "mp4", settings.clone());
        assert!(
            !copied.facts.warnings.iter().any(|w| w.code == "av1-instead"),
            "{settings}: {:?}",
            copied.facts.warnings
        );
        assert_eq!(picture_hash(&copied.file), plain_hash, "{settings}");
        let info = show(&copied.file);
        let subs = of_kind(&info, "subtitle");
        assert_eq!(subs.len(), 1, "{settings}");
        assert_eq!(subs[0]["codec_name"], "mov_text", "{settings}");
        let named = b.path("copied-sub.mp4");
        fs::copy(&copied.file, &named).unwrap();
        let extracted = text(&b.one(&[&named], "srt", json!({"task": "captions"})));
        assert!(extracted.contains("Hello there"), "{settings}: {extracted}");
    }

    // A removed part takes its words away and pulls later ones forward.
    let cut = b.one(&[&source], "mkv", json!({"cuts": [[0.5, 3.5]]}));
    let v = show(&cut.file);
    assert_eq!(of_kind(&v, "subtitle")[0]["tags"]["language"], "eng");
    let named = b.path("cut.mkv");
    fs::copy(&cut.file, &named).unwrap();
    let left = text(&b.one(&[&named], "srt", json!({"task": "captions"})));
    assert!(
        left.contains("00:00:01,000 --> 00:00:02,000") && !left.contains("Hello"),
        "{left}"
    );
}

#[test]
fn a_mark_stands_where_it_was_put() {
    let Some(b) = bench() else { return };
    let source = b.make(
        "grey.mp4",
        "-f | lavfi | -i | color=0x202020:s=640x360:r=25:d=2 | -c:v | libx264",
    );
    let logo = b.make("logo.png", "-f | lavfi | -i | color=white:s=200x100 | -frames:v | 1");
    let made = b.one(
        &[&source, &logo],
        "mp4",
        json!({"picture": true, "position": "top-left", "size": 0.3, "opacity": 1.}),
    );
    let (low, high) = halves(&made.file, 1.);
    assert!(high > low + 20., "{low} {high}");
    for position in ["bottom-right", "tile", "centre"] {
        let made = b.one(
            &[&source],
            "mp4",
            json!({"text": "Draft & <copy>", "position": position, "height": 180}),
        );
        assert_eq!(made.facts.height, Some(180));
        // Different YUV converters round the same grey to 31 or 32. Calibrate
        // the brightness test to the measured background of this frame.
        let frame = system(
            "ffmpeg",
            &[
                "-v",
                "error",
                "-ss",
                "1",
                "-i",
                made.file.to_str().unwrap(),
                "-frames:v",
                "1",
                "-pix_fmt",
                "gray",
                "-f",
                "rawvideo",
                "-",
            ],
        );
        assert_eq!(frame.len(), 320 * 180);
        let mut sorted = frame.clone();
        let background = *sorted.select_nth_unstable(frame.len() / 2).1;
        assert!(background.abs_diff(32) <= 2, "{position}: background {background}");
        let mut ink = Vec::new();
        for (i, &v) in frame.iter().enumerate() {
            if v > background + 40 {
                ink.push((i % 320, i / 320));
            }
        }
        assert!(ink.len() > 50, "{position}: too little visible ink");
        let (x0, y0, x1, y1) = ink.iter().fold((320, 180, 0, 0), |(l, t, r, b), &(x, y)| {
            (l.min(x), t.min(y), r.max(x), b.max(y))
        });
        let bounds = (x0, y0, x1, y1);
        match position {
            "bottom-right" => assert!(x0 > 160 && y0 > 120 && x1 >= 308 && y1 >= 168, "{bounds:?}"),
            "centre" => assert!(
                (x0 + x1).abs_diff(319) <= 6 && (y0 + y1).abs_diff(179) <= 6,
                "{bounds:?}"
            ),
            "tile" => assert!(x0 < 80 && y0 < 45 && x1 > 240 && y1 > 135, "{bounds:?}"),
            _ => unreachable!(),
        }
        // Keep the original regions and contrast requirements, without
        // downsampling the letters or rounding their brightness a second time.
        let calibrated = |region: &[u8]| {
            let mean = region.iter().map(|&v| f64::from(v)).sum::<f64>() / region.len() as f64;
            mean + 32. - f64::from(background)
        };
        let (low, high) = (calibrated(&frame[320 * 120..]), calibrated(&frame[..320 * 90]));
        assert_eq!(high > 32.5, position != "bottom-right", "{position}: {low} {high}");
        assert!(position != "bottom-right" || low > 33., "{position}: {low} {high}");
    }
}

#[test]
fn a_picture_of_another_shape_is_cropped_or_shown_whole() {
    let Some(b) = bench() else { return };
    let source = b.make(
        "wide.mp4",
        "-f | lavfi | -i | testsrc2=s=640x360:r=25:d=1 | -c:v | libx264",
    );
    let size = |s: Value| {
        let p = b.one(&[&source], "mp4", s);
        (p.facts.width.unwrap(), p.facts.height.unwrap())
    };
    assert_eq!(size(json!({"crop": "portrait"})), (202, 360));
    assert_eq!(size(json!({"crop": "portrait", "fit": "blur"})), (360, 640));
    assert_eq!(size(json!({"crop": "square", "fit": "bars"})), (360, 360));
    assert_eq!(
        size(json!({"crop": "landscape", "fit": "blur", "rotation": "right"})),
        (640, 360)
    );
    assert_eq!(
        size(json!({"crop": "portrait", "fit": "blur", "height": 320, "text": "Hi"})),
        (180, 320)
    );
}

#[test]
fn a_turned_phone_video_stays_upright() {
    let Some(b) = bench() else { return };
    b.make(
        "flat.mp4",
        "-f | lavfi | -i | testsrc2=s=320x180:r=25:d=1 | -c:v | libx264",
    );
    let source = b.make("phone.mp4", "-display_rotation | 90 | -i | flat.mp4 | -c | copy");
    assert_eq!(look::probe(&source).unwrap()["height"], 320);
    let turn = |v: &Value| of_kind(v, "video")[0]["side_data_list"][0]["rotation"].clone();
    let copy = show(&b.one(&[&source], "mov", json!({"preset": "original"})).file);
    assert_eq!(turn(&copy), 90);
    let new = b.one(&[&source], "mp4", json!({}));
    assert_eq!((new.facts.width, new.facts.height), (Some(180), Some(320)));
    assert_eq!(turn(&show(&new.file)), Value::Null);
}

#[test]
fn tracks_are_treated_as_announced() {
    let Some(b) = bench() else { return };
    fs::write(b.path("words.srt"), WORDS).unwrap();
    let source = b.make(
        "mixed.mkv",
        "-f | lavfi | -i | testsrc2=s=160x90:r=25:d=6 | -f | lavfi | -i | sine=300:d=6 | -f | lavfi | -i | sine=600:d=6 | -i | words.srt | -map | 0 | -map | 1 | -map | 2 | -map | 3 | -c:v | libx264 | -c:a:0 | aac | -c:a:1 | libopus | -c:s | srt | -metadata:s:a:0 | language=ben | -metadata:s:a:1 | language=deu",
    );
    let input = Input {
        path: source.clone(),
        name: "mixed.mkv".into(),
        ..Default::default()
    };
    let plan = |format: &str, settings: Value| {
        let ask = MediaAsk::Plan {
            format: format.into(),
            settings,
        };
        look::answer(&input, &ask).unwrap()
    };
    for (ext, settings) in [
        ("mp4", json!({"preset": "original"})),
        ("mov", json!({"preset": "original"})),
        ("mkv", json!({"preset": "original"})),
        ("ts", json!({"preset": "original"})),
        ("flv", json!({"preset": "original"})),
        ("mp4", json!({})),
        ("webm", json!({})),
        ("avi", json!({})),
        ("mpeg", json!({})),
        ("mp3", json!({})),
    ] {
        let told = plan(ext, settings.clone());
        assert_eq!(told["problem"], Value::Null, "{ext}: {told}");
        let made = show(&b.one(&[&source], ext, settings).file);
        let kept = |kind: &str| -> Vec<Value> {
            let all = told["tracks"].as_array().unwrap();
            all.iter()
                .filter(|t| t["kind"] == kind && t["deal"] != "lose")
                .cloned()
                .collect()
        };
        for (kind, name) in [("video", "video"), ("audio", "audio"), ("text", "subtitle")] {
            assert_eq!(kept(kind).len(), of_kind(&made, name).len(), "{ext} {kind}: {told}");
        }
        for (told, made) in kept("video").iter().zip(of_kind(&made, "video")) {
            let same = made["codec_name"] == "h264";
            assert_eq!(told["to"] == "H.264", same, "{ext}: {told}");
        }
        if matches!(ext, "mp4" | "mov" | "mkv" | "webm") {
            let sound = of_kind(&made, "audio");
            assert_eq!(
                sound[1]["tags"]["language"],
                if ext == "mov" { "ger" } else { "deu" },
                "{ext}"
            );
        }
    }
    let told = plan("webm", json!({"preset": "original"}));
    assert!(told["problem"].as_str().unwrap().contains("H.264"), "{told}");
    assert!(b.go(&[&source], "webm", json!({"preset": "original"})).is_err());
    // What the engine can do with HEVC is said beforehand, and is true.
    let told = plan("mp4", json!({"codec": "hevc"}));
    let written = b.go(&[&source], "mp4", json!({"codec": "hevc"})).is_ok();
    assert_eq!(
        (told["problem"].is_null(), told["hevc"]["write"] == true),
        (written, written),
        "{told}"
    );
}

#[test]
fn a_new_background_appears_behind_the_subject() {
    let Some(b) = bench() else { return };
    // A red shape that moves over green, with soft shading in the green.
    let source = b.make(
        "studio.mp4",
        "-f | lavfi | -i | color=0x20C040:s=320x180:r=25:d=3 | -f | lavfi | -i | color=0xC03028:s=80x120:r=25:d=3 | -filter_complex | [0]noise=alls=6:allf=t[g];[g][1]overlay=x=40+40*t:y=60 | -c:v | libx264 | -crf | 14 | -pix_fmt | yuv420p",
    );
    let photo = b.make(
        "photo.png",
        "-f | lavfi | -i | color=0x2040E0:s=400x300 | -frames:v | 1",
    );
    let moving = b.make(
        "moving.mp4",
        "-f | lavfi | -i | color=0xF0F0F0:s=160x90:r=10:d=0.7 | -c:v | libx264",
    );
    let pixel = |p: &Path, x: u32, y: u32, more: &[&str]| -> [u8; 4] {
        let cut = format!("crop=4:4:{x}:{y},scale=1:1:flags=area,format=rgba");
        let f = p.to_str().unwrap();
        let args = [
            &["-v", "error", "-ss", "1.5"],
            more,
            &["-i", f, "-frames:v", "1", "-vf", &cut, "-f", "rawvideo", "-"],
        ]
        .concat();
        system("ffmpeg", &args)[..4].try_into().unwrap()
    };
    let near = |a: [u8; 4], b: [u8; 3], by: u8| a.iter().zip(b).all(|(a, b)| a.abs_diff(b) <= by);
    let subject = [0xC0, 0x30, 0x28];
    for (extra, s, behind) in [
        (
            None,
            json!({"key": "auto", "backdrop": "colour", "backdropColour": "#ffffff"}),
            [255; 3],
        ),
        (
            Some(&photo),
            json!({"key": "#20C040", "backdrop": "file"}),
            [0x20, 0x40, 0xE0],
        ),
        (Some(&moving), json!({"key": "auto", "backdrop": "file"}), [0xF0; 3]),
    ] {
        let files: Vec<&Path> = std::iter::once(source.as_path())
            .chain(extra.map(|e| e.as_path()))
            .collect();
        let made = b.one(&files, "mp4", s);
        let (back, front) = (pixel(&made.file, 10, 10, &[]), pixel(&made.file, 140, 100, &[]));
        assert!(near(back, behind, 14), "{back:?} is not {behind:?}");
        assert!(near(front, subject, 30), "{front:?}");
        assert!((seconds(&show(&made.file)) - 3.).abs() < 0.1);
    }
    for (ext, decoder) in [("webm", &["-c:v", "libvpx-vp9"][..]), ("mov", &[])] {
        let made = b.one(&[&source], ext, json!({"key": "auto", "backdrop": "clear"}));
        let (back, front) = (pixel(&made.file, 10, 10, decoder), pixel(&made.file, 140, 100, decoder));
        assert!(back[3] < 12 && front[3] > 243, "{ext}: {back:?} {front:?}");
    }
    let grey = b.make(
        "grey.mp4",
        "-f | lavfi | -i | color=0x404040:s=320x180:d=1 | -c:v | libx264",
    );
    assert!(b.go(&[&grey], "mp4", json!({"key": "auto"})).is_err());
    assert!(b
        .go(&[&grey], "webm", json!({"key": "#00ff00", "backdrop": "clear"}))
        .is_err());
}

#[test]
fn pictures_are_taken_out() {
    let Some(b) = bench() else { return };
    let source = b.beat("beat.mp4", 6, "-ac | 1");
    let stills = b
        .go(
            &[&source],
            "png",
            json!({"task": "stills", "by": "times", "times": [2.02, 2.5]}),
        )
        .unwrap();
    let light = |p: &Produced| {
        let v = image::load_from_memory(&fs::read(&p.file).unwrap()).unwrap().to_luma8();
        assert_eq!(v.dimensions(), (320, 180));
        v.pixels().map(|p| p[0] as f64).sum::<f64>() / v.len() as f64
    };
    assert!(light(&stills[0]) > 240. && light(&stills[1]) < 160.);
    let every = b
        .go(
            &[&source],
            "jpg",
            json!({"task": "stills", "by": "duration", "every": 1.5}),
        )
        .unwrap();
    assert_eq!(every.len(), 4);
    let sheet = b.one(&[&source], "jpg", json!({"task": "sheet", "count": 9, "columns": 3}));
    assert_eq!(sheet.facts.width, Some(3 * 650 + 10));
    let gif = b.one(
        &[&source],
        "gif",
        json!({"start": 1., "duration": 2., "fps": 10., "height": 90}),
    );
    let v = show(&gif.file);
    assert_eq!(
        (
            v["streams"][0]["codec_name"].as_str(),
            v["streams"][0]["height"].as_u64()
        ),
        (Some("gif"), Some(90))
    );
}

#[test]
fn damaged_files_are_saved_to_a_new_copy() {
    let Some(b) = bench() else { return };
    let whole = b.beat("whole.mkv", 10, "-ac | 1");
    let bytes = fs::read(&whole).unwrap();
    // Cut off in the middle, as after a full disk or an interrupted copy.
    let short = b.path("short.mkv");
    fs::write(&short, &bytes[..bytes.len() * 6 / 10]).unwrap();
    let made = b.one(&[&short], "mp4", json!({"task": "repair"}));
    let left = seconds(&show(&made.file));
    assert!((4. ..8.).contains(&left), "{left}");
    assert_eq!(made.facts.warnings[0].code, "media-repaired");
    together(&made.file, (left - 0.02).ceil() as usize);
    // Broken in several places.
    let mut holes = bytes.clone();
    for at in [3, 5, 8] {
        let at = holes.len() * at / 10;
        holes[at..at + 900].fill(0x5A);
    }
    let broken = b.path("broken.mkv");
    fs::write(&broken, holes).unwrap();
    let made = b.one(&[&broken], "mp4", json!({"task": "repair"}));
    let left = seconds(&show(&made.file));
    eprintln!("{:?}", made.facts.warnings);
    assert!(left > 8., "{left}");
    // The part of an MP4 that describes the tracks can't be made up.
    let film = b.make("film.mp4", "-i | whole.mkv | -c | copy");
    let bytes = fs::read(&film).unwrap();
    let headless = b.path("headless.mp4");
    fs::write(&headless, &bytes[..bytes.len() / 2]).unwrap();
    assert!(matches!(
        b.go(&[&headless], "mp4", json!({"task": "repair"})),
        Err(FfError::Damaged { .. })
    ));
}

#[test]
fn a_sample_and_a_light_copy_are_quick_and_start_where_asked() {
    let Some(b) = bench() else { return };
    let source = b.beat("beat.mp4", 20, "-ac | 2");
    let limit = json!({"maxBytes": 400_000, "preview": 5., "previewAt": 10.});
    let sample = b.one(&[&source], "mp4", limit);
    let v = show(&sample.file);
    assert!((seconds(&v) - 5.).abs() < 0.1, "{}", seconds(&v));
    // A quarter of the film takes about a quarter of the room.
    assert!(
        (40_000..160_000).contains(&sample.facts.bytes),
        "{}",
        sample.facts.bytes
    );
    let all = b.one(&[&source], "mp4", json!({"maxBytes": 400_000}));
    assert!((200_000..=400_000).contains(&all.facts.bytes), "{}", all.facts.bytes);
    let light = b.one(
        &[&source],
        "webm",
        json!({"task": "proxy", "start": 8., "duration": 6.}),
    );
    let v = show(&light.file);
    assert_eq!(of_kind(&v, "video")[0]["codec_name"], "vp8");
    together(&light.file, 6);
    let input = Input {
        path: source,
        name: "beat.mp4".into(),
        ..Default::default()
    };
    let film = look::answer(
        &input,
        &MediaAsk::Film {
            count: 5,
            start: 0.,
            end: 0.,
        },
    );
    let film = film.unwrap();
    assert!(
        film.as_array().unwrap().len() == 5 && film[4].as_str().unwrap().starts_with("data:image/jpeg;base64,/9j/")
    );
    let wave = look::answer(&input, &MediaAsk::Wave { points: 200 }).unwrap();
    let wave: Vec<u64> = serde_json::from_value(wave).unwrap();
    // Ten bars for each second, and a tone in the first of them.
    assert!((0..20).all(|s| wave[s * 10] > 30 && wave[s * 10 + 5] < 5), "{wave:?}");
}

#[test]
fn an_unreadable_audio_track_is_not_presented_as_silence() {
    let Some(b) = bench() else { return };
    let path = b.make(
        "silent.m4a",
        "-f | lavfi | -i | anullsrc=d=2 | -c:a | aac | -movflags | +faststart",
    );
    let input = Input {
        path,
        name: "silent.m4a".into(),
        ..Default::default()
    };
    let ask = MediaAsk::Wave { points: 200 };
    assert_eq!(look::answer(&input, &ask).unwrap(), json!(vec![0; 200]));
    // Keep the advertised duration and track, but lose all except the first byte of sound.
    let bytes = fs::read(&input.path).unwrap();
    let data = bytes.windows(4).position(|part| part == b"mdat").unwrap() + 4;
    fs::write(&input.path, &bytes[..data + 1]).unwrap();
    assert_eq!(seconds(&show(&input.path)), 2.);
    assert!(look::answer(&input, &ask).is_err());
}

#[test]
fn audio_only_copy_strips_metadata_and_tags_hevc_as_hvc1() {
    let Some(b) = bench() else { return };
    let film = b.make(
        "tagged.mp4",
        "-f | lavfi | -i | testsrc2=s=160x90:r=25:d=2 | -f | lavfi | -i | sine=300:d=2 | -c:v | libx264 | -c:a | aac | -metadata | title=SecretTitle | -metadata | artist=SecretArtist",
    );
    let music = b.make("tone.mp3", "-f | lavfi | -i | sine=1000:d=1 | -c:a | libmp3lame");
    let original = picture_hash(&film);
    let stripped = b.one(
        &[&film, &music],
        "mp4",
        json!({"sound": "replace", "stripMetadata": true}),
    );
    assert!(
        !stripped.facts.warnings.iter().any(|w| w.code == "av1-instead"),
        "{:?}",
        stripped.facts.warnings
    );
    assert_eq!(picture_hash(&stripped.file), original);
    let tags = show(&stripped.file)["format"]["tags"].to_string();
    assert!(
        !tags.contains("SecretTitle") && !tags.contains("SecretArtist"),
        "{tags}"
    );

    // When system FFmpeg can encode HEVC, verify stream copy with stripMetadata and hev1 -> hvc1 tag.
    let hevc = b.path("hevc-hev1.mp4");
    let made_hevc = independent("ffmpeg")
        .current_dir(b.dir.path())
        .args([
            "-v",
            "error",
            "-y",
            "-f",
            "lavfi",
            "-i",
            "testsrc2=s=160x96:r=24:d=2",
            "-f",
            "lavfi",
            "-i",
            "sine=440:d=2",
            "-c:v",
            "libx265",
            "-tag:v",
            "hev1",
            "-c:a",
            "aac",
            "-metadata",
            "title=PrivateClip",
        ])
        .arg(&hevc)
        .status();
    if made_hevc.is_ok_and(|s| s.success()) {
        let hevc_hash = picture_hash(&hevc);
        let words = b.path("hevc.srt");
        fs::write(&words, WORDS).unwrap();
        let added = b.one(&[&hevc, &words], "mp4", json!({"captions":"add","preset":"high"}));
        assert_eq!(picture_hash(&added.file), hevc_hash);
        assert_eq!(of_kind(&show(&added.file), "subtitle").len(), 1);
        let shifted = b.one(&[&added.file], "mp4", json!({"captionShift":-0.25,"preset":"balanced"}));
        assert_eq!(picture_hash(&shifted.file), hevc_hash);
        let out = b.one(
            &[&hevc, &music],
            "mp4",
            json!({"sound": "replace", "stripMetadata": true}),
        );
        assert!(
            !out.facts.warnings.iter().any(|w| w.code == "av1-instead"),
            "{:?}",
            out.facts.warnings
        );
        assert_eq!(picture_hash(&out.file), hevc_hash);
        let info = show(&out.file);
        assert_eq!(of_kind(&info, "video")[0]["codec_name"], "hevc");
        assert_eq!(of_kind(&info, "video")[0]["codec_tag_string"], "hvc1");
        assert!(!info["format"]["tags"].to_string().contains("PrivateClip"));
    }
}

#[cfg(all(target_os = "macos", target_arch = "aarch64"))]
#[test]
fn apple_presets_reduce_a_moving_picture_in_order() {
    let Some(b) = bench() else { return };
    let source = b.make(
        "moving.mp4",
        "-f | lavfi | -i | testsrc2=s=1280x720:r=25:d=4 | -c:v | libx264 | -crf | 18",
    );
    let mut previous = source.metadata().unwrap().len();
    for preset in ["high", "balanced", "small"] {
        let made = b.one(&[&source], "mp4", json!({"codec":"h264","preset":preset}));
        let bytes = made.file.metadata().unwrap().len();
        assert!(bytes < previous, "{preset}: {bytes} compared with {previous}");
        previous = bytes;
    }
}
