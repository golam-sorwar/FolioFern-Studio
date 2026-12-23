//! `quirehut-worker view` serves the viewer; `quirehut-worker job` runs one task and exits, and
//! `quirehut-worker scan` talks to a scanner once.
use ff_convert::scanner;
use ff_core::{protocol::*, FfError, Operation, ScanAnswer, ScanAsk};
use ff_worker::{pipeline, sandbox, view::Viewer};
use std::io::{stdin, stdout, Read, Write};

fn main() {
    // Panic messages can quote document content, so they are not printed.
    std::panic::set_hook(Box::new(|_| {}));
    match std::env::args().nth(1).as_deref() {
        Some("view") => {
            sandbox::enter(true);
            view()
        }
        Some("job") => job(),
        Some("scan") => {
            sandbox::enter_for_devices();
            scan()
        }
        _ => {
            eprintln!("This helper is started by the application.");
            std::process::exit(2)
        }
    }
}

fn guarded<T>(f: impl FnOnce() -> ff_core::Result<T>) -> ff_core::Result<T> {
    std::panic::catch_unwind(std::panic::AssertUnwindSafe(f))
        .unwrap_or_else(|_| Err(FfError::damaged("the file could not be processed safely")))
}

fn view() {
    let (mut v, mut out) = (Viewer::default(), std::io::BufWriter::new(stdout().lock()));
    // Reading on its own thread notices a closed application even while a page is being drawn.
    let (tx, rx) = std::sync::mpsc::sync_channel(1);
    std::thread::spawn(move || {
        let mut input = stdin().lock();
        while let Ok((ask, _)) = receive::<Ask>(&mut input) {
            if tx.send(ask).is_err() {
                return;
            }
        }
        stop_group()
    });
    while let Ok(ask) = rx.recv() {
        let (a, data) = guarded(|| Ok(v.answer(ask))).unwrap_or_else(|e| (Answer::Failed(e), vec![]));
        if send(&mut out, &a, &data).is_err() {
            return;
        }
    }
}

fn scan() {
    let Ok((ask, _)) = receive::<ScanAsk>(&mut stdin().lock()) else {
        return;
    };
    std::thread::spawn(|| {
        let _ = stdin().lock().read(&mut [0u8; 1]);
        stop_group()
    });
    let mut out = stdout();
    let mut say = |a: &ScanAnswer| send(&mut out, a, &[]).map_err(|_| FfError::Cancelled);
    let answer = guarded(|| {
        let here = std::env::current_dir()?;
        Ok(match &ask {
            ScanAsk::List => ScanAnswer::List(scanner::scanners(&here)?),
            ask => {
                let sane = scanner::Sane::find().ok_or(FfError::PackMissing { pack: "scanner".into() })?;
                match ask {
                    ScanAsk::Abilities(d) => ScanAnswer::Abilities(sane.abilities(&here, d)?),
                    ScanAsk::Scan(o) => {
                        sane.scan(&here, o, &mut |p| say(&ScanAnswer::Page(p)))?;
                        ScanAnswer::Done(None)
                    }
                    ScanAsk::List => ScanAnswer::Done(None),
                }
            }
        })
    });
    let _ = say(&answer.unwrap_or_else(|e| ScanAnswer::Done(Some(e))));
}

fn job() {
    let Ok((work, _)) = receive::<Work>(&mut stdin().lock()) else {
        return;
    };
    // External engines reserve far more address space than they use.
    let external = work.steps.iter().any(|s| {
        matches!(
            s,
            Operation::Media { .. }
                | Operation::OfficeToPdf { .. }
                | Operation::MarkupToPdf { .. }
                | Operation::PublishMarkdown { .. }
                | Operation::Ocr { .. }
                | Operation::OcrData { .. }
        )
    });
    sandbox::enter(!external);
    // The parent keeps our input open; when it closes, the parent is gone and so should we be.
    std::thread::spawn(|| {
        let _ = stdin().lock().read(&mut [0u8; 1]);
        stop_group()
    });
    let out = std::sync::Mutex::new(stdout());
    let say = |r: &Report| {
        if let Ok(mut o) = out.lock() {
            if send(&mut *o, r, &[]).is_err() {
                stop_group()
            }
        }
    };
    let last = std::sync::Mutex::new((
        std::time::Instant::now() - std::time::Duration::from_secs(1),
        String::new(),
    ));
    // At most ten updates a second, but never miss a change of phase.
    let progress = |phase: &str, done: u32, total: Option<u32>| {
        let Ok(mut l) = last.lock() else { return };
        if l.1 == phase && l.0.elapsed().as_millis() < 100 {
            return;
        }
        *l = (std::time::Instant::now(), phase.to_owned());
        say(&Report::Progress {
            phase: phase.into(),
            done,
            total,
        });
    };
    let r = guarded(|| pipeline::run(&work, &progress));
    say(&match r {
        Ok(p) => Report::Done(p),
        Err(e) => Report::Failed(e),
    });
    let _ = stdout().flush();
    // An engine that ran out of time can leave a helper of its own behind. The answer is already sent.
    if external {
        stop_group()
    }
}

/// Ends this process together with any engine it started.
fn stop_group() -> ! {
    #[cfg(unix)]
    // SAFETY: signals a process group only when it is the one this process created at start-up.
    unsafe {
        if libc::getpgrp() == libc::getpid() {
            libc::kill(0, libc::SIGKILL);
        }
    }
    std::process::exit(1)
}
