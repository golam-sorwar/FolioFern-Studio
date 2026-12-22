//! Command line access to the same operations as the application.
//!
//! Exit codes: 0 everything succeeded, 1 at least one file failed, 2 the request was not valid.
use clap::{Args, Parser, Subcommand};
use ff_core::{
    protocol::{Answer, Ask, Input},
    recipe::{validate_pattern, validate_steps, Conflict, Recipe},
    *,
};
use ff_export::Identity;
use ff_jobs::{Item, Queue, Target, Viewer};
use serde_json::json;
use std::{io::Read, path::PathBuf, process::ExitCode, sync::mpsc};

#[derive(Parser)]
#[command(
    name = "foliofern",
    version,
    about = "Convert, resize, compress and organise images and PDFs. Works offline."
)]
struct Cli {
    #[command(subcommand)]
    command: Cmd,
}

#[derive(Args)]
struct Common {
    /// Input files
    #[arg(required = true)]
    files: Vec<PathBuf>,
    /// Folder for the results
    #[arg(short, long)]
    out: PathBuf,
    /// Output name: {stem} {ext} {n} {page} {width} {height} {part}
    #[arg(long)]
    name: Option<String>,
    /// When a file exists: number, skip, ask (report an error) or replace
    #[arg(long, default_value = "number")]
    conflict: String,
    /// eco, balanced or fast
    #[arg(long, default_value = "balanced")]
    speed: String,
    /// Check everything and list the work without doing it
    #[arg(long)]
    dry_run: bool,
    /// Print one JSON document instead of text
    #[arg(long)]
    json: bool,
    /// Ask for a password to open the inputs
    #[arg(long)]
    password: bool,
}
#[derive(Subcommand)]
enum Cmd {
    /// Show facts about files
    Inspect {
        #[arg(required = true)]
        files: Vec<PathBuf>,
        #[arg(long)]
        json: bool,
    },
    /// Resize images; one dimension keeps the proportions
    Resize {
        #[arg(long)]
        width: Option<u32>,
        #[arg(long)]
        height: Option<u32>,
        #[arg(long)]
        longest: Option<u32>,
        /** fit, cover, pad or stretch */
        #[arg(long, default_value = "fit")]
        mode: String,
        #[command(flatten)]
        c: Common,
    },
    /// Compress images or PDFs, optionally below a size such as 200KB
    Compress {
        /// The largest size accepted, such as 200KB or 2MiB
        #[arg(long, conflicts_with = "under")]
        max: Option<String>,
        /// Like --max, but the file must be smaller than this
        #[arg(long)]
        under: Option<String>,
        #[arg(long)]
        lossless: bool,
        /// For PDFs: high, print, screen, email, scan or smallest
        #[arg(long, default_value = "screen")]
        profile: String,
        /// For PDFs: resolution of pictures; with a size, the lowest accepted
        #[arg(long)]
        dpi: Option<f32>,
        /// Quality of pictures from 1 to 100; with a size, the lowest accepted
        #[arg(long)]
        quality: Option<u8>,
        #[command(flatten)]
        c: Common,
    },
    /// Convert images to jpeg, png, webp, avif, tiff, bmp, gif or ico, or documents to pdf
    Convert {
        #[arg(long)]
        to: String,
        #[arg(long)]
        quality: Option<u8>,
        #[command(flatten)]
        c: Common,
    },
    /// Join PDFs and images into one PDF
    Merge {
        #[command(flatten)]
        c: Common,
    },
    /// Password-protect PDFs; the password is asked for
    Protect {
        #[command(flatten)]
        c: Common,
    },
    /// Sign PDFs with a certificate file; its password is asked for
    Sign {
        /// PKCS #12 file (.p12 or .pfx)
        #[arg(long)]
        certificate: PathBuf,
        #[arg(long, default_value = "")]
        reason: String,
        #[command(flatten)]
        c: Common,
    },
    /// Run a recipe file
    Run {
        #[arg(long)]
        recipe: PathBuf,
        #[command(flatten)]
        c: Common,
    },
    /// Run operations given as a JSON list; use - to read them from standard input
    Do {
        #[arg(long)]
        steps: String,
        #[arg(long)]
        combine: bool,
        #[command(flatten)]
        c: Common,
    },
}

fn parse<T: serde::de::DeserializeOwned>(v: &str, what: &str) -> Result<T> {
    serde_json::from_value(json!(v)).map_err(|_| FfError::invalid(format!("unknown {what}: {v}")))
}
fn bytes(s: &str, under: bool) -> Result<u64> {
    let i = s.find(|c: char| !(c.is_ascii_digit() || c == '.')).unwrap_or(s.len());
    let n: f64 = s[..i]
        .parse()
        .map_err(|_| FfError::invalid("write a size such as 200KB"))?;
    let unit = match s[i..].trim().to_ascii_uppercase().as_str() {
        "" | "B" => "B",
        "KB" | "K" => "KB",
        "MB" | "M" => "MB",
        "KIB" => "KiB",
        "MIB" => "MiB",
        "GB" | "G" => "GB",
        "GIB" => "GiB",
        _ => return Err(FfError::invalid("use B, KB, MB, GB, KiB, MiB or GiB")),
    };
    units::byte_limit(n, unit, under).ok_or_else(|| FfError::invalid("the size is out of range"))
}
fn is_pdf(p: &PathBuf) -> bool {
    std::fs::File::open(p).is_ok_and(|f| {
        let mut b = vec![];
        f.take(1024).read_to_end(&mut b).is_ok() && b.windows(5).any(|w| w == b"%PDF-")
    })
}
fn secret(prompt: &str) -> Result<Secret> {
    rpassword::prompt_password(prompt)
        .map(Secret)
        .map_err(|_| FfError::invalid("a password prompt needs a terminal"))
}

fn main() -> ExitCode {
    match run(Cli::parse().command) {
        Ok(true) => ExitCode::SUCCESS,
        Ok(false) => ExitCode::from(1),
        Err(e) => {
            eprintln!("Error: {e}");
            ExitCode::from(2)
        }
    }
}

/// A private folder. The lock is held while it is in use, so folders left by an interrupted run can be told apart.
struct Scratch(PathBuf, #[allow(dead_code)] std::fs::File);
impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}
fn scratch() -> Result<Scratch> {
    const NAME: &str = "foliofern-work-";
    let temp = std::env::temp_dir();
    for e in std::fs::read_dir(&temp)?.flatten() {
        let p = e.path();
        if e.file_name().to_string_lossy().starts_with(NAME)
            && std::fs::File::open(p.join("lock")).is_ok_and(|f| f.try_lock().is_ok())
        {
            let _ = std::fs::remove_dir_all(p);
        }
    }
    let d = temp.join(format!("{NAME}{}", ff_jobs::id()));
    std::fs::create_dir(&d)?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(&d, std::fs::Permissions::from_mode(0o700))?;
    }
    // Locked before it gets its final name, so another run never sees it unlocked.
    let made = d.join("lock.new");
    let lock = std::fs::File::create(&made)?;
    lock.try_lock()
        .map_err(|_| FfError::invalid("the private folder could not be locked"))?;
    std::fs::rename(made, d.join("lock"))?;
    Ok(Scratch(d, lock))
}
fn worker() -> Result<PathBuf> {
    Ok(std::env::current_exe()?.with_file_name(format!("folio-worker{}", std::env::consts::EXE_SUFFIX)))
}

fn run(cmd: Cmd) -> Result<bool> {
    let encode = |format, quality, lossless, max_bytes| Operation::Encode {
        format,
        quality,
        lossless,
        max_bytes,
        min_quality: None,
        allow_resize: false,
        min_width: None,
        background: None,
        progressive: true,
        full_chroma: false,
    };
    let mut certificate = None;
    let (c, steps, combine, pattern): (Common, Vec<Vec<Operation>>, bool, String) = match cmd {
        Cmd::Inspect { files, json } => return inspect(files, json),
        Cmd::Resize {
            width,
            height,
            longest,
            mode,
            c,
        } => {
            let op = Operation::Resize {
                width,
                height,
                percent: None,
                longest,
                shortest: None,
                mode: parse(&mode, "mode")?,
                anchor: Anchor::Centre,
                focus: None,
                background: None,
                filter: Filter::Lanczos,
                never_upscale: false,
                auto_swap: false,
            };
            (c, vec![vec![op]], false, "{stem}-{width}x{height}.{ext}".into())
        }
        Cmd::Compress {
            max,
            under,
            lossless,
            profile,
            dpi,
            quality,
            c,
        } => {
            let max = match (&max, &under) {
                (Some(m), _) => Some(bytes(m, false)?),
                (_, Some(u)) => Some(bytes(u, true)?),
                _ => None,
            };
            let profile: Preset = if lossless {
                Preset::Lossless
            } else {
                parse(&profile, "profile")?
            };
            let per = c
                .files
                .iter()
                .map(|f| {
                    if is_pdf(f) {
                        vec![Operation::CompressPdf {
                            preset: profile,
                            max_bytes: max,
                            dpi,
                            quality,
                        }]
                    } else {
                        let format = match f
                            .extension()
                            .map(|e| e.to_string_lossy().to_ascii_lowercase())
                            .as_deref()
                        {
                            Some("png") => ImageFormat::Png,
                            Some("webp") => ImageFormat::Webp,
                            Some("avif") => ImageFormat::Avif,
                            _ => ImageFormat::Jpeg,
                        };
                        let mut e = encode(
                            format,
                            (max.is_none() && !lossless).then_some(quality.unwrap_or(80)),
                            lossless || format == ImageFormat::Png,
                            max,
                        );
                        if let (Operation::Encode { min_quality, .. }, Some(_)) = (&mut e, max) {
                            *min_quality = quality;
                        }
                        vec![e]
                    }
                })
                .collect();
            (c, per, false, "{stem}-compressed.{ext}".into())
        }
        Cmd::Convert { to, quality, c } => {
            let s = if to == "pdf" {
                None
            } else {
                Some(vec![encode(
                    parse(if to == "jpg" { "jpeg" } else { &to }, "format")?,
                    quality,
                    false,
                    None,
                )])
            };
            let per = c
                .files
                .iter()
                .map(|f| match &s {
                    Some(s) if is_pdf(f) => {
                        let Operation::Encode { format, .. } = s[0] else {
                            unreachable!()
                        };
                        vec![Operation::RenderPages {
                            pages: "all".into(),
                            dpi: 200.0,
                            format,
                            quality,
                        }]
                    }
                    Some(s) => s.clone(),
                    None => {
                        let e = f
                            .extension()
                            .map(|e| e.to_string_lossy().to_ascii_lowercase())
                            .unwrap_or_default();
                        if [
                            "jpg", "jpeg", "png", "webp", "tif", "tiff", "heic", "bmp", "gif", "avif", "svg",
                        ]
                        .contains(&e.as_str())
                        {
                            vec![Operation::Assemble {
                                items: vec![AssembleItem {
                                    input: 0,
                                    pages: "all".into(),
                                    rotate: 0,
                                }],
                                outline_per_source: false,
                                pad_to_even: false,
                                image_page: None,
                                image_margin: 0.0,
                                straighten: false,
                                look: Default::default(),
                            }]
                        } else {
                            vec![Operation::OfficeToPdf {}]
                        }
                    }
                })
                .collect();
            (c, per, false, "{stem}.{ext}".into())
        }
        Cmd::Merge { c } => {
            let items = (0..c.files.len())
                .map(|input| AssembleItem {
                    input,
                    pages: "all".into(),
                    rotate: 0,
                })
                .collect();
            (
                c,
                vec![vec![Operation::Assemble {
                    items,
                    outline_per_source: true,
                    pad_to_even: false,
                    image_page: None,
                    image_margin: 0.0,
                    straighten: false,
                    look: Default::default(),
                }]],
                true,
                "{stem}-merged.{ext}".into(),
            )
        }
        Cmd::Protect { c } => {
            let user = secret("New password: ")?;
            if user.0.is_empty() || secret("Repeat password: ")? != user {
                return Err(FfError::invalid("the passwords are empty or do not match"));
            }
            (
                c,
                vec![vec![Operation::Protect {
                    user,
                    owner: Secret::default(),
                    allow: Permissions::default(),
                }]],
                false,
                "{stem}-protected.{ext}".into(),
            )
        }
        Cmd::Sign {
            certificate: file,
            reason,
            c,
        } => {
            certificate = Some(file);
            let password = if c.dry_run {
                Secret::default()
            } else {
                secret("Certificate password: ")?
            };
            let op = Operation::SignPdf {
                certificate: 1,
                password,
                reason,
                location: String::new(),
                page: None,
                area: None,
            };
            (c, vec![vec![op]], false, "{stem}-signed.{ext}".into())
        }
        Cmd::Run { recipe, c } => {
            let r = Recipe::parse(&std::fs::read_to_string(recipe)?)?;
            (c, vec![r.steps], false, r.output.name)
        }
        Cmd::Do { steps, combine, c } => {
            let s = if steps == "-" {
                let mut s = String::new();
                std::io::stdin().read_to_string(&mut s)?;
                s
            } else {
                steps
            };
            let ops: Vec<Operation> = serde_json::from_str(&s).map_err(|e| FfError::invalid(e.to_string()))?;
            if ops.iter().any(Operation::holds_secret) {
                return Err(FfError::invalid(
                    "use the protect or sign command, which asks for the password",
                ));
            }
            (c, vec![ops], combine, "{stem}.{ext}".into())
        }
    };
    let pattern = c.name.clone().unwrap_or(pattern);
    validate_pattern(&pattern)?;
    let (conflict, speed): (Conflict, Resource) = (parse(&c.conflict, "conflict rule")?, parse(&c.speed, "speed")?);
    for s in &steps {
        let k = s
            .first()
            .ok_or_else(|| FfError::invalid("there is nothing to do"))?
            .kinds()
            .0;
        validate_steps(k, s)?;
    }
    let password = if c.password {
        secret("Password: ")?
    } else {
        Secret::default()
    };
    if !c.dry_run {
        std::fs::create_dir_all(&c.out)?;
    }
    let out = if c.dry_run {
        c.out.clone()
    } else {
        std::fs::canonicalize(&c.out)?
    };
    let identify = |f: &PathBuf| -> Result<(Input, (PathBuf, Identity))> {
        let p = std::fs::canonicalize(f).map_err(|_| FfError::invalid(format!("{} cannot be read", f.display())))?;
        Ok((
            Input {
                name: p.file_name().unwrap_or_default().to_string_lossy().into_owned(),
                path: p.clone(),
                password: password.clone(),
            },
            (p.clone(), Identity::of(&p)?),
        ))
    };
    let own = c.files.iter().map(identify).collect::<Result<Vec<_>>>()?;
    let certificate = certificate.as_ref().map(identify).transpose()?;
    let make = |v: Vec<(Input, (PathBuf, Identity))>, s: &Vec<Operation>| {
        let (inputs, guards): (Vec<_>, Vec<_>) = v.into_iter().unzip();
        Item {
            name: inputs[0].name.clone(),
            inputs,
            guards,
            steps: s.clone(),
            pattern: pattern.clone(),
            target: Target::Folder(out.clone(), conflict),
            private: vec![],
        }
    };
    let items: Vec<Item> = if combine {
        vec![make(own, &steps[0])]
    } else {
        own.into_iter()
            .enumerate()
            .map(|(i, f)| {
                let inputs = [Some(f), certificate.clone()].into_iter().flatten().collect();
                make(inputs, steps.get(i).unwrap_or(&steps[0]))
            })
            .collect()
    };
    if c.dry_run {
        let plan: Vec<_> = items.iter().map(|i| json!({"input": i.inputs.iter().map(|x| &x.name).collect::<Vec<_>>(), "steps": i.steps.iter().map(Operation::name).collect::<Vec<_>>(), "name": i.pattern})).collect();
        if c.json {
            println!("{}", json!({"dryRun": true, "items": plan}));
        } else {
            for p in plan {
                println!("{p}");
            }
        }
        return Ok(true);
    }
    let s = scratch()?;
    let (tx, rx) = mpsc::channel();
    let q = Queue::new(
        worker()?,
        s.0.clone(),
        Box::new(move |e| {
            let _ = tx.send(e);
        }),
    );
    q.set_limit(speed);
    let job = q.submit(items)?;
    for e in rx {
        if !c.json && e.item.state.finished() {
            match &e.item.error {
                Some(x) => eprintln!("{}: {x}", e.item.name),
                None => {
                    for o in &e.item.outputs {
                        println!("{} -> {} ({} bytes)", e.item.name, o.name, o.facts.bytes);
                        for w in &o.facts.warnings {
                            eprintln!("  note: {} {}", w.code, w.detail);
                        }
                    }
                }
            }
        }
        if e.state.finished() && q.snapshot(&job)?.items.iter().all(|i| i.state.finished()) {
            break;
        }
    }
    let r = q.snapshot(&job)?;
    if c.json {
        println!(
            "{}",
            json!({"items": r.items.iter().map(|i| json!({"input": i.name, "state": i.state, "error": i.error, "outputs": i.outputs.iter().map(|o| json!({"name": o.name, "facts": o.facts})).collect::<Vec<_>>()})).collect::<Vec<_>>()})
        );
    }
    q.close();
    Ok(r.state == JobState::Completed)
}

fn inspect(files: Vec<PathBuf>, as_json: bool) -> Result<bool> {
    let s = scratch()?;
    let v = Viewer::new(worker()?, s.0.clone());
    let (mut all, mut good) = (vec![], true);
    for f in files {
        let name = f.file_name().unwrap_or_default().to_string_lossy().into_owned();
        let r = std::fs::canonicalize(&f).map_err(FfError::from).and_then(|p| {
            v.ask(
                None,
                Ask::Inspect {
                    input: Input {
                        path: p,
                        name: name.clone(),
                        password: Default::default(),
                    },
                },
            )
        });
        all.push(match r {
            Ok((Answer::Info { info, .. }, _)) => json!({"name": name, "info": info}),
            Ok(_) => json!({"name": name}),
            Err(e) => {
                good = false;
                json!({"name": name, "error": e})
            }
        });
    }
    if as_json {
        println!("{}", json!({"files": all}));
    } else {
        for a in all {
            println!("{}", serde_json::to_string_pretty(&a).unwrap_or_default());
        }
    }
    Ok(good)
}
