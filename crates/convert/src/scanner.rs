//! Scanning through the software a system already has. SANE's own command line program does the work,
//! so a faulty driver can end only that program.
use crate::engines;
use ff_core::{FfError, Result, ScanOrder, ScannedFile, Scanner, ScannerAbilities, Scanners};
use std::{
    io::{BufRead, BufReader},
    path::{Path, PathBuf},
    process::{Command, Stdio},
    time::Duration,
};

/// Scanning is offered where SANE exists. Windows and other systems have no adapter yet.
pub const POSSIBLE: bool = cfg!(any(target_os = "linux", target_os = "macos"));
/// Drivers that look for devices on a network, which this application never uses.
const NETWORK: [&str; 6] = ["net", "airscan", "escl", "dell1600n_net", "kodakaio", "magicolor"];
const LONGEST: Duration = Duration::from_secs(60);

pub struct Sane {
    pub exe: PathBuf,
    /// Settings of the drivers, normally `/etc/sane.d`.
    pub config: PathBuf,
}
impl Sane {
    pub fn find() -> Option<Self> {
        if !POSSIBLE {
            return None;
        }
        let config = std::env::var_os("SANE_CONFIG_DIR").map(PathBuf::from).or_else(|| {
            ["/etc/sane.d", "/opt/homebrew/etc/sane.d", "/usr/local/etc/sane.d"]
                .iter()
                .map(PathBuf::from)
                .find(|p| p.is_dir())
        })?;
        Some(Self {
            exe: engines::scanimage()?,
            config,
        })
    }

    /// The same settings with every driver that would search a network left out.
    fn local(&self, scratch: &Path) -> Result<PathBuf> {
        let to = scratch.join("sane");
        if to.is_dir() {
            return Ok(to);
        }
        std::fs::create_dir(&to)?;
        let used = |t: String| -> String {
            t.lines()
                .filter(|l| !NETWORK.contains(&l.split('#').next().unwrap_or("").trim()))
                .map(|l| format!("{l}\n"))
                .collect()
        };
        for f in std::fs::read_dir(&self.config)?.flatten() {
            let (name, path) = (f.file_name(), f.path());
            if name == "dll.conf" {
                std::fs::write(to.join(name), used(std::fs::read_to_string(path)?))?;
            } else if name == "dll.d" {
                std::fs::create_dir(to.join("dll.d"))?;
                for g in std::fs::read_dir(path)?.flatten() {
                    let t = std::fs::read_to_string(g.path()).unwrap_or_default();
                    std::fs::write(to.join("dll.d").join(g.file_name()), used(t))?;
                }
            } else if path.is_file() {
                std::fs::copy(path, to.join(name))?;
            }
        }
        Ok(to)
    }
    fn command(&self, scratch: &Path) -> Result<Command> {
        let mut c = Command::new(&self.exe);
        c.env_clear()
            .env("SANE_CONFIG_DIR", self.local(scratch)?)
            .env("HOME", scratch)
            .env("LANG", "C.UTF-8")
            .current_dir(scratch)
            .stdin(Stdio::null());
        Ok(c)
    }
    fn ask(&self, scratch: &Path, args: &[&str]) -> Result<String> {
        let out = scratch.join("scanner.out");
        let mut child = self
            .command(scratch)?
            .args(args)
            .stdout(std::fs::File::create(&out)?)
            .stderr(Stdio::null())
            .spawn()?;
        let end = std::time::Instant::now() + LONGEST;
        while child.try_wait()?.is_none() {
            if std::time::Instant::now() > end {
                let _ = child.kill();
                let _ = child.wait();
                return Err(FfError::invalid("the scanner does not answer"));
            }
            std::thread::sleep(Duration::from_millis(40));
        }
        Ok(String::from_utf8_lossy(&std::fs::read(out)?).into_owned())
    }

    pub fn list(&self, scratch: &Path) -> Result<Vec<Scanner>> {
        // Letters that no device name holds keep the parts apart.
        let t = self.ask(scratch, &["-f", "%d\u{1}%v %m\u{1}%t%n"])?;
        Ok(t.lines()
            .filter_map(|l| {
                let p: Vec<&str> = l.split('\u{1}').collect();
                let [id, name, _] = p.as_slice() else { return None };
                let camera = id.starts_with("v4l:");
                (!camera).then(|| Scanner {
                    id: (*id).to_owned(),
                    name: name.split_whitespace().collect::<Vec<_>>().join(" "),
                })
            })
            .collect())
    }

    pub fn abilities(&self, scratch: &Path, device: &str) -> Result<ScannerAbilities> {
        // SANE may load a backend named explicitly even when it is disabled in dll.conf.
        if !self.list(scratch)?.iter().any(|d| d.id == device) {
            return Err(FfError::invalid("the scanner is busy or was disconnected"));
        }
        let t = self.ask(scratch, &["--device-name", device, "--all-options"])?;
        if !t.contains("--") {
            return Err(FfError::invalid("the scanner is busy or was disconnected"));
        }
        Ok(abilities(&t))
    }

    /// Scans and reports each page as soon as it is complete.
    pub fn scan(&self, scratch: &Path, o: &ScanOrder, page: &mut dyn FnMut(ScannedFile) -> Result<()>) -> Result<()> {
        let known = self.abilities(scratch, &o.device)?;
        let mut args: Vec<String> = vec!["--device-name".into(), o.device.clone(), "--format=png".into()];
        // Only values the device named are passed on.
        for (flag, want, list) in [
            ("--source", &o.source, &known.sources),
            ("--mode", &o.mode, &known.modes),
        ] {
            if let Some(v) = want.as_ref().filter(|v| list.contains(v)) {
                args.extend([flag.into(), v.clone()]);
            }
        }
        if let Some(r) = o.resolution.filter(|r| known.resolutions.contains(r)) {
            args.push(format!("--resolution={r}"));
        }
        if let Some([w, h]) = o.paper.filter(|_| known.width > 0.0 && known.height > 0.0) {
            let mm = |v: f32, most: f32| v.min(most) * 25.4 / 72.0;
            args.push(format!("-x{:.2}", mm(w, known.width)));
            args.push(format!("-y{:.2}", mm(h, known.height)));
        }
        args.push(format!("--batch={}", scratch.join("page%05d.png").to_string_lossy()));
        args.push("--batch-print".into());
        if !o.feeder {
            args.push("--batch-count=1".into());
        }
        let errors = scratch.join("scanner.err");
        let mut child = self
            .command(scratch)?
            .args(&args)
            .stdout(Stdio::piped())
            .stderr(std::fs::File::create(&errors)?)
            .spawn()?;
        let mut done = 0;
        let out = child.stdout.take().ok_or(FfError::WorkerCrashed)?;
        for l in BufReader::new(out).lines() {
            let file = PathBuf::from(l?.trim());
            if !file.starts_with(scratch) || !file.is_file() {
                continue;
            }
            let blank = blank(&std::fs::read(&file)?);
            if let Err(e) = page(ScannedFile { file, blank }) {
                let _ = child.kill();
                let _ = child.wait();
                return Err(e);
            }
            done += 1;
        }
        let end = child.wait()?;
        let said = std::fs::read_to_string(&errors).unwrap_or_default().to_lowercase();
        let why = [
            (
                "jam",
                "paper is jammed in the scanner; clear it, then scan the remaining sheets",
            ),
            ("cover is open", "the cover of the scanner is open"),
            ("device busy", "another program is using the scanner"),
            (
                "access",
                "this account may not use the scanner; ask for access to it, or join its user group",
            ),
            ("i/o", "the scanner stopped answering; check its cable and power"),
        ];
        if let Some((_, t)) = why.iter().find(|w| said.contains(w.0)) {
            return Err(FfError::invalid(*t));
        }
        if done == 0 {
            return Err(FfError::invalid(if said.contains("out of documents") {
                "there is no paper in the feeder"
            } else {
                "the scanner delivered no page; check that it is switched on, then try again"
            }));
        }
        // A driver that broke off after some pages must not look like an empty feeder.
        if !end.success() && !said.contains("out of documents") {
            return Err(FfError::invalid(
                "the scan ended early; check the last page, then scan the remaining sheets",
            ));
        }
        Ok(())
    }
}

pub fn scanners(scratch: &Path) -> Result<Scanners> {
    let s = Sane::find();
    Ok(Scanners {
        possible: POSSIBLE,
        installed: s.is_some(),
        devices: s.map(|s| s.list(scratch)).transpose()?.unwrap_or_default(),
    })
}

/// Reads the options a device prints, such as `--mode Color|Gray [Color]`.
fn abilities(t: &str) -> ScannerAbilities {
    let mut a = ScannerAbilities::default();
    let value = |l: &str| -> Option<String> {
        let v = l.trim_start().split_once(' ')?.1;
        // An option that is switched off can't be chosen.
        (!v.contains("[inactive]")).then(|| v.split(" [").next().unwrap_or("").trim().to_owned())
    };
    let words = |v: String| -> Vec<String> {
        v.split('|')
            .map(|s| s.trim().to_owned())
            .filter(|s| !s.is_empty())
            .collect()
    };
    let number = |s: &str| -> Option<f32> {
        let n: String = s.chars().take_while(|c| c.is_ascii_digit() || *c == '.').collect();
        n.parse().ok()
    };
    for l in t.lines() {
        let name = l.trim_start();
        if name.starts_with("--source ") {
            a.sources = value(l).map(words).unwrap_or_default();
        } else if name.starts_with("--mode ") {
            a.modes = value(l).map(words).unwrap_or_default();
        } else if name.starts_with("--resolution ") {
            let v = value(l).unwrap_or_default();
            a.resolutions = match v.split_once("..") {
                Some((low, high)) => {
                    let (low, high) = (number(low).unwrap_or(75.0), number(high).unwrap_or(300.0));
                    [75, 100, 150, 200, 300, 400, 600, 1200]
                        .into_iter()
                        .filter(|r| *r as f32 >= low && *r as f32 <= high)
                        .collect()
                }
                None => v.split('|').filter_map(number).map(|n| n as u32).collect(),
            };
            a.resolutions.sort_unstable();
        } else if name.starts_with("-x ") || name.starts_with("-y ") {
            let most = value(l).and_then(|v| number(v.split_once("..")?.1)).unwrap_or(0.0) * 72.0 / 25.4;
            if name.starts_with("-x") {
                a.width = most
            } else {
                a.height = most
            }
        }
    }
    a
}

/// Whether a page holds next to no ink. Shadows at its edges don't count.
fn blank(png: &[u8]) -> bool {
    let Ok(p) = ff_imaging::decode::decode(png, None) else {
        return false;
    };
    let g = image::imageops::thumbnail(&p.image().to_luma8(), 400, 560);
    let (w, h) = g.dimensions();
    let mut v: Vec<u8> = g
        .enumerate_pixels()
        .filter(|(x, y, _)| *x > w / 16 && *x < w - w / 16 && *y > h / 16 && *y < h - h / 16)
        .map(|(_, _, p)| p.0[0])
        .collect();
    if v.is_empty() {
        return false;
    }
    v.sort_unstable();
    let paper = v[v.len() / 2] as i32;
    let ink = v.iter().filter(|x| paper - **x as i32 > 40).count();
    paper > 120 && ink * 2000 < v.len()
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn printed_options_become_choices() {
        let a = abilities(
            "Options specific to device `x':\n  Scan Mode:\n    --mode Lineart|Gray|Color [Gray]\n    --source Flatbed|ADF Front|ADF Duplex [Flatbed]\n    --resolution 75|150|300|600dpi [300]\n    --depth 8|16 [inactive]\n  Geometry:\n    -x 0..215.9mm [215.9]\n    -y 0..355.6mm [297]\n",
        );
        assert_eq!(a.modes, ["Lineart", "Gray", "Color"]);
        assert_eq!(a.sources, ["Flatbed", "ADF Front", "ADF Duplex"]);
        assert_eq!(a.resolutions, [75, 150, 300, 600]);
        assert!((a.width - 612.0).abs() < 0.1 && (a.height - 1008.0).abs() < 0.1);
        let a = abilities("    --resolution 1..1200dpi (in steps of 1) [50]\n    --source Flatbed [inactive]\n");
        assert_eq!((a.resolutions.last(), a.sources.len()), (Some(&1200), 0));
    }

    /// A program that answers like SANE's own, delivers two pages and then ends in the given way.
    #[cfg(unix)]
    fn stand_in(dir: &Path, end: &str) -> Sane {
        use std::os::unix::fs::PermissionsExt;
        let (exe, config) = (dir.join("scanimage"), dir.join("settings"));
        std::fs::create_dir(&config).unwrap();
        let page = dir.join("page.png");
        image::GrayImage::from_pixel(60, 80, image::Luma([250]))
            .save(&page)
            .unwrap();
        std::fs::write(
            &exe,
            format!(
                "#!/bin/sh\ncase \"$*\" in\n-f*) printf 'x\\001Simulated\\001scanner\\n'; exit;;\n*--all-options*) echo '    --source ADF [ADF]'; exit;;\nesac\n\
                 for a in \"$@\"; do case \"$a\" in --batch=*) to=${{a#--batch=}};; esac; done\n\
                 for n in 00001 00002; do f=$(echo \"$to\" | sed \"s/%05d/$n/\"); cp '{}' \"$f\"; echo \"$f\"; done\n{end}\n",
                page.display()
            ),
        )
        .unwrap();
        std::fs::set_permissions(&exe, std::fs::Permissions::from_mode(0o755)).unwrap();
        Sane { exe, config }
    }
    #[cfg(unix)]
    #[test]
    fn pages_before_a_jam_are_kept_and_no_early_end_is_silent() {
        for (end, want) in [
            (
                "echo 'scanimage: sane_start: Document feeder jammed' >&2; exit 6",
                "jammed",
            ),
            (
                "echo 'scanimage: sane_read: Invalid argument' >&2; exit 4",
                "ended early",
            ),
            ("kill -9 $$", "ended early"),
            (
                "echo 'scanimage: sane_start: Document feeder out of documents' >&2; exit 7",
                "",
            ),
            ("exit 0", ""),
        ] {
            let d = tempfile::tempdir().unwrap();
            let scratch = d.path().join("work");
            std::fs::create_dir(&scratch).unwrap();
            let order = ScanOrder {
                device: "x".into(),
                source: Some("ADF".into()),
                feeder: true,
                ..Default::default()
            };
            let mut pages = vec![];
            let r = stand_in(d.path(), end).scan(&scratch, &order, &mut |p| {
                pages.push(p);
                Ok(())
            });
            assert_eq!(pages.len(), 2, "{end}");
            match r {
                Ok(()) => assert!(want.is_empty(), "{end} was not reported"),
                Err(e) => assert!(!want.is_empty() && e.to_string().contains(want), "{end}: {e}"),
            }
        }
    }
}
