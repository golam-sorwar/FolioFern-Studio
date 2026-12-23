//! Results of Markdown documents that wait to be looked at and saved.
//!
//! A person sees a finished file and decides about exactly that one. So the result is made once, shown from the
//! same bytes, and saved from them too. It is tied to everything it was made from: the text as it was, the files
//! it uses, the fonts, the settings and the version of the application. When one of them has changed, nothing is
//! saved and a new result has to be made.
use crate::{
    command::Saved,
    markdown::{Named, Paper},
    store::{missing, Allowed, Broker, FileRef},
};
use ff_core::{recipe::Conflict, *};
use ff_export::Identity;
use serde::Serialize;
use std::{
    collections::HashMap,
    fs,
    hash::{Hash, Hasher},
    io::Read,
    path::Path,
    sync::{Mutex, MutexGuard},
};
use ts_rs::TS;

/// Results kept for one document. Older ones have to be made again.
const KEPT: usize = 6;

#[derive(Debug, Clone, Serialize, TS)]
#[ts(export)]
pub struct MarkdownStage {
    /// The job whose results are drafts until they are saved.
    pub job: String,
}
#[derive(Debug, Clone, Serialize, TS)]
#[ts(export)]
pub struct MarkdownStaged {
    /// Something changed since the result was made, so nothing was saved.
    pub stale: bool,
    pub files: Vec<Saved>,
}
#[derive(Debug, Clone, Serialize, TS)]
#[ts(export)]
pub struct MarkdownFormat {
    pub format: MdFormat,
    /// Codes of warnings that are true for every document in this format.
    pub losses: Vec<String>,
}
#[derive(Debug, Clone, Serialize, TS)]
#[ts(export)]
pub struct Publishing {
    pub formats: Vec<MarkdownFormat>,
    /// The settings that every template starts with.
    pub templates: Vec<MarkdownOptions>,
}
impl Publishing {
    pub fn known() -> Self {
        let format = |f: MdFormat| MarkdownFormat {
            format: f,
            losses: f.losses().iter().map(|l| (*l).to_owned()).collect(),
        };
        Self {
            formats: MdFormat::ALL.map(format).into(),
            templates: MdTemplate::ALL.map(MarkdownOptions::template).into(),
        }
    }
}

struct Stage {
    session: String,
    job: String,
    steps: Vec<Operation>,
    extras: Vec<FileRef>,
    /// Of everything the result was made from.
    key: u64,
    /// Bytes of the results that somebody looked at.
    seen: HashMap<String, u64>,
}
#[derive(Default)]
pub(crate) struct Stages(Mutex<Vec<Stage>>);
impl Stages {
    fn lock(&self) -> MutexGuard<'_, Vec<Stage>> {
        self.0.lock().unwrap_or_else(std::sync::PoisonError::into_inner)
    }
    pub(crate) fn leave(&self, session: &str) {
        self.lock().retain(|s| s.session != session);
    }
}

/// The places in the open document that a result is made of, when it isn't all of it.
fn part_of(steps: &[Operation]) -> Option<[u32; 2]> {
    match steps.first()? {
        Operation::MarkupToPdf { markdown, .. } | Operation::PublishMarkdown { markdown, .. } => markdown.part,
        _ => None,
    }
}
fn read_into(h: &mut impl Hasher, path: &Path) -> Result<()> {
    let mut f = fs::File::open(path)?;
    let mut b = vec![0; 1 << 16];
    loop {
        let n = f.read(&mut b)?;
        if n == 0 {
            return Ok(());
        }
        h.write(&b[..n]);
    }
}
fn bytes_of(path: &Path) -> Result<u64> {
    let mut h = std::hash::DefaultHasher::new();
    read_into(&mut h, path)?;
    Ok(h.finish())
}

impl Broker {
    /// What a result depends on. `files` are the ones the document uses, under the names it uses.
    fn stage_key(&self, text: &Path, files: &[Named], steps: &[Operation], extras: &[FileRef]) -> Result<u64> {
        let mut h = std::hash::DefaultHasher::new();
        env!("CARGO_PKG_VERSION").hash(&mut h);
        serde_json::to_string(steps)
            .map_err(|_| FfError::invalid("steps"))?
            .hash(&mut h);
        read_into(&mut h, text)?;
        for (path, name) in files
            .iter()
            .map(|f| (&f.0, &f.1))
            .chain(extras.iter().map(|f| (&f.path, &f.name)))
        {
            name.hash(&mut h);
            read_into(&mut h, path)?;
        }
        for f in self.added_fonts() {
            f.hash(&mut h);
            format!("{:?}", Identity::of(&self.fonts().join(&f)).ok()).hash(&mut h);
        }
        Ok(h.finish())
    }
    pub(crate) fn stage(
        &self,
        session: &str,
        p: &Paper,
        mut steps: Vec<Operation>,
        extras: &[JobInput],
        resource: Resource,
    ) -> Result<MarkdownStage> {
        let own = extras
            .iter()
            .map(|i| self.file(&i.handle))
            .collect::<Result<Vec<_>>>()?;
        let (text, files) = self.gathered(session, p, part_of(&steps))?;
        let made = (|| {
            match steps.first_mut() {
                Some(Operation::MarkupToPdf { files: f, .. } | Operation::PublishMarkdown { files: f, .. }) => {
                    *f = (1..=files.len() + own.len()).collect();
                }
                _ => return Err(FfError::invalid("begin with the format of the document")),
            }
            let key = self.stage_key(&text, &files, &steps, &own)?;
            let input = self.register(text.clone(), p.print_name(), true)?;
            let mut all = vec![];
            for (f, n) in &files {
                all.push(self.register(f.clone(), n.clone(), false)?);
            }
            let mine: Vec<String> = all.iter().chain([&input]).map(|i| i.handle.clone()).collect();
            all.extend(extras.iter().cloned());
            let mut run = steps.clone();
            if let Some(Operation::MarkupToPdf { markdown, .. } | Operation::PublishMarkdown { markdown, .. }) =
                run.first_mut()
            {
                // The file holds that part alone by now, whose places were those of the whole document.
                markdown.part = markdown.part.map(|_| [0, u32::MAX]);
            }
            let job = self.start(JobRequest {
                schema: 1,
                inputs: vec![input],
                extras: all,
                steps: run,
                pattern: String::new(),
                destination: None,
                resource,
                combine: false,
                names: vec![],
                exceptions: vec![],
            });
            // The job knows the files by now.
            let mut s = self.lock();
            mine.iter().for_each(|h| {
                s.files.remove(h);
            });
            Ok((job?, key))
        })();
        let (job, key) = made.inspect_err(|_| {
            let _ = fs::remove_file(&text);
        })?;
        let mut all = self.stages.lock();
        all.push(Stage {
            session: session.into(),
            job: job.clone(),
            steps,
            extras: own,
            key,
            seen: HashMap::new(),
        });
        let over = all.iter().filter(|s| s.session == session).count().saturating_sub(KEPT);
        let mut left = over;
        all.retain(|s| {
            let old = left > 0 && s.session == session;
            left -= old as usize;
            !old
        });
        Ok(MarkdownStage { job })
    }
    /// Remembers what somebody looks at.
    pub(crate) fn stage_seen(&self, handle: &str, path: &Path) {
        let mut all = self.stages.lock();
        for s in all.iter_mut() {
            let known = self.queue.snapshot(&s.job).ok();
            let mut outputs = known.iter().flat_map(|j| &j.items).flat_map(|i| &i.outputs);
            if outputs.any(|o| o.handle == handle) {
                if let Ok(b) = bytes_of(path) {
                    s.seen.insert(handle.into(), b);
                }
            }
        }
    }
    pub(crate) fn is_staged(&self, session: &str, p: &Paper, job: &str) -> Result<bool> {
        let known = {
            let all = self.stages.lock();
            let s = all.iter().find(|s| s.job == job && s.session == session);
            s.map(|s| (s.steps.clone(), s.extras.clone(), s.key))
        };
        let Some((steps, extras, key)) = known else {
            return Ok(false);
        };
        let (text, files) = self.gathered(session, p, part_of(&steps))?;
        let now = self.stage_key(&text, &files, &steps, &extras);
        let _ = fs::remove_file(&text);
        // A file that is gone is a change too.
        Ok(now.is_ok_and(|n| n == key))
    }
    pub(crate) fn save_stage(
        &self,
        session: &str,
        p: &Paper,
        job: &str,
        grant: &str,
        conflict: Conflict,
    ) -> Result<MarkdownStaged> {
        let to = self.allowed(grant)?;
        if !self.is_staged(session, p, job)? {
            return Ok(MarkdownStaged {
                stale: true,
                files: vec![],
            });
        }
        let snapshot = self.queue.snapshot(job)?;
        let outputs: Vec<OutputFile> = snapshot.items.into_iter().flat_map(|i| i.outputs).collect();
        if outputs.is_empty() {
            return Err(missing("result"));
        }
        if outputs.len() > 1 && matches!(to, Allowed::File(_)) {
            return Err(FfError::invalid("choose a folder for several files"));
        }
        let save = |o: OutputFile| {
            let seen = {
                let all = self.stages.lock();
                all.iter()
                    .find(|s| s.job == job)
                    .and_then(|s| s.seen.get(&o.handle).copied())
            };
            let made = self.queue.output(&o.handle).ok_or_else(|| missing("result"))?;
            if seen.is_some_and(|b| bytes_of(&made.path).ok() != Some(b)) {
                return Err(FfError::verify("the result is no longer the one that was shown"));
            }
            self.save_draft(&o.handle, &to, conflict)
        };
        let files = outputs.into_iter().map(|o| {
            let handle = o.handle.clone();
            match save(o) {
                Ok(f) => Saved {
                    handle,
                    file: Some(f),
                    error: None,
                },
                Err(e) => Saved {
                    handle,
                    file: None,
                    error: Some(e),
                },
            }
        });
        Ok(MarkdownStaged {
            stale: false,
            files: files.collect(),
        })
    }
}
