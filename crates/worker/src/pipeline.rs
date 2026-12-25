//! Runs a list of operations over real files. Used unchanged by the editor, quick tools, batch and command line.
use ff_convert::{
    components, digest, formdata, layout, markdown, markup, merge, ocr, office, ooxml, scene, slides, tables, text,
    translate, word, xfdf,
};
use ff_core::protocol::{Input, Produced, Work};
use ff_core::{pages::parse_set, *};
use ff_imaging::{decode, solve, Frame, Picture};
use ff_pdf::{
    annot, archive, clean, compare, compress, draw, edit, facts, fields, forms, images, impose, inspect, object,
    outline, pages, protect, redact, reflow, salvage, sign, split, Doc, Pdfium,
};
use std::path::Path;

/// Files above this size are refused rather than read into memory.
const FILE_LIMIT: u64 = 2 << 30;

pub struct Context<'a> {
    /// Size of the file right after a compression step, for limits that later steps must keep.
    pub packed: std::cell::Cell<u64>,
    pub inputs: &'a [Input],
    pub out: Option<&'a Path>,
    pub progress: &'a (dyn Fn(&str, u32, Option<u32>) + Sync),
    pub made: Vec<Produced>,
    /// Facts about the source that belong with every result, such as pages that could not be read.
    pub notes: Vec<Warning>,
    /// The request is a single step, so it may work on the file exactly as supplied.
    pub only: bool,
    /// Terms that no finished PDF may hold, because an earlier step removed them.
    pub forbidden: Vec<String>,
    /// What the last step promises to have removed.
    pub cleaned: Vec<CleanPart>,
}

pub fn read(i: &Input) -> Result<Vec<u8>> {
    let n = std::fs::metadata(&i.path)?.len();
    if n > FILE_LIMIT {
        return Err(FfError::MemoryBudget {
            needed_mib: n >> 20,
            budget_mib: FILE_LIMIT >> 20,
        });
    }
    if n == 0 {
        return Err(FfError::damaged("the file is empty"));
    }
    Ok(std::fs::read(&i.path)?)
}
pub fn open_pdf(i: &Input) -> Result<Doc> {
    Doc::open(&read(i)?, i.key())
}
pub fn is_pdf(b: &[u8]) -> bool {
    b[..b.len().min(1024)].windows(5).any(|w| w == b"%PDF-")
}
fn png(img: &image::RgbaImage) -> Result<Vec<u8>> {
    let mut c = std::io::Cursor::new(vec![]);
    img.write_to(&mut c, image::ImageFormat::Png)
        .map_err(|_| FfError::damaged("picture"))?;
    Ok(c.into_inner())
}

enum Value {
    Image(Box<Picture>, Vec<u8>),
    Pdf(Box<Doc>),
    Document(Vec<u8>, String),
    Nothing,
}

impl Context<'_> {
    fn input(&self, i: usize) -> Result<&Input> {
        self.inputs
            .get(i)
            .ok_or_else(|| FfError::invalid("a file this step needs is missing"))
    }
    fn say(&self, phase: &str, done: usize, total: Option<usize>) {
        (self.progress)(phase, done as u32, total.map(|t| t as u32));
    }
    fn emit(&mut self, part: &str, ext: &str, page: Option<usize>, bytes: &[u8], mut facts: OutputFacts) -> Result<()> {
        let dir = self
            .out
            .ok_or_else(|| FfError::invalid("this step creates files and cannot run in the editor"))?;
        let file = dir.join(format!("{:06}", self.made.len()));
        std::fs::write(&file, bytes)?;
        facts.bytes = bytes.len() as u64;
        for n in &self.notes {
            if !facts.warnings.contains(n) {
                facts.warnings.push(n.clone());
            }
        }
        self.made.push(Produced {
            file,
            part: part.into(),
            ext: ext.into(),
            page,
            facts,
        });
        Ok(())
    }
    /// Writes a finished PDF after reading it back with the other engine.
    fn emit_pdf(
        &mut self,
        part: &str,
        bytes: &[u8],
        count: usize,
        pw: Option<&str>,
        mut warnings: Vec<Warning>,
    ) -> Result<()> {
        self.say("verifying", 0, None);
        let v = Pdfium::get()?
            .open(bytes.to_vec(), pw)
            .map_err(|_| FfError::verify("the new document could not be reopened"))?;
        if v.pages != count {
            return Err(FfError::verify("the page count changed unexpectedly"));
        }
        if !self.forbidden.is_empty() && redact::contains(&Doc::open(bytes, pw)?, bytes, &self.forbidden) {
            return Err(FfError::verify("a redacted term was found in the saved file"));
        }
        if !self.cleaned.is_empty() {
            let left = clean::find(bytes, pw)?;
            if let Some(f) = left.iter().find(|f| f.removable && self.cleaned.contains(&f.part)) {
                return Err(FfError::verify(format!("something was not removed: {}", f.part.name())));
            }
            if !left.is_empty() {
                let l: Vec<_> = left.iter().map(|f| f.part.name()).collect();
                warnings.push(Warning::new("still-inside", l.join(", ")));
            }
        }
        self.emit(
            part,
            "pdf",
            None,
            bytes,
            OutputFacts {
                pages: Some(count as u32),
                warnings,
                ..Default::default()
            },
        )
    }
}

pub fn run(work: &Work, progress: &(dyn Fn(&str, u32, Option<u32>) + Sync)) -> Result<Vec<Produced>> {
    if let [Operation::Media { format, settings }] = work.steps.as_slice() {
        return crate::media::run(work, format, settings, progress);
    }
    let (made, mut packed) = once(work, progress)?;
    // A password adds bytes after a size limit was met, so the finished file is measured again.
    let limit = work
        .steps
        .iter()
        .position(|s| matches!(s, Operation::CompressPdf { max_bytes: Some(_), .. }));
    let (Some(at), [one]) = (limit, &made[..]) else {
        return Ok(made);
    };
    let Operation::CompressPdf {
        max_bytes: Some(max), ..
    } = work.steps[at]
    else {
        return Ok(made);
    };
    // Results of another kind, such as pictures of the pages, were never meant to meet it.
    if one.ext != "pdf" || one.facts.bytes <= max {
        return Ok(made);
    }
    let too_large = |n| FfError::SizeUnreachable {
        max_bytes: max,
        smallest_bytes: n,
        width: 0,
        height: 0,
        quality: None,
        dpi: None,
    };
    // Signing again and again only to save bytes would be wrong.
    if work.steps[at..].iter().any(|s| matches!(s, Operation::SignPdf { .. })) {
        return Err(too_large(one.facts.bytes));
    }
    let mut steps = work.steps.clone();
    let mut size = one.facts.bytes;
    let mut room = max;
    for _ in 0..3 {
        // What the steps after it added last time, and a little for how much that varies.
        room = max
            .saturating_sub(size.saturating_sub(packed) + 64)
            .min(room.saturating_sub(64));
        if let Operation::CompressPdf { max_bytes, .. } = &mut steps[at] {
            *max_bytes = Some(room.max(1));
        }
        let tighter = Work {
            inputs: work.inputs.clone(),
            steps: steps.clone(),
            out: work.out.clone(),
        };
        let (made, now) = once(&tighter, progress).map_err(|e| match e {
            FfError::SizeUnreachable {
                smallest_bytes,
                width,
                height,
                quality,
                dpi,
                ..
            } => FfError::SizeUnreachable {
                max_bytes: max,
                // What the later steps add belongs to the closest result too.
                smallest_bytes: smallest_bytes + (max - room),
                width,
                height,
                quality,
                dpi,
            },
            e => e,
        })?;
        packed = now;
        size = made.first().map_or(0, |m| m.facts.bytes);
        if size <= max {
            return Ok(made);
        }
    }
    Err(too_large(size))
}

/// The results, and how large the file was right after it was compressed.
fn once(work: &Work, progress: &(dyn Fn(&str, u32, Option<u32>) + Sync)) -> Result<(Vec<Produced>, u64)> {
    let mut c = Context {
        inputs: &work.inputs,
        out: Some(&work.out),
        progress,
        made: vec![],
        notes: vec![],
        packed: Default::default(),
        only: work.steps.len() == 1,
        forbidden: work
            .steps
            .iter()
            .filter_map(|s| match s {
                Operation::Redact { must_not_contain, .. } => Some(must_not_contain.clone()),
                _ => None,
            })
            .flatten()
            .collect(),
        cleaned: match work.steps.last() {
            Some(Operation::Sanitise { parts }) => parts.clone().unwrap_or_else(|| clean::USUAL.to_vec()),
            _ => vec![],
        },
    };
    let builds = matches!(
        work.steps.first(),
        Some(Operation::Assemble { .. } | Operation::Interleave { .. } | Operation::BlankDocument { .. })
    );
    let mut v = if builds {
        Value::Nothing
    } else {
        c.say("reading", 0, None);
        let i = c.input(0)?;
        let b = read(i)?;
        let repair = matches!(work.steps.first(), Some(Operation::RepairPdf { .. }));
        if is_pdf(&b) || repair {
            Value::Pdf(Box::new(if repair {
                let (d, direct) = mend(&b, i.key())?;
                if matches!(work.steps.first(), Some(Operation::RepairPdf { report: true })) {
                    let list = facts::recovery(&b, direct, &d);
                    let s = format!("# Recovery report\n\n- {}\n", list.join("\n- "));
                    c.emit("recovery report", "md", None, s.as_bytes(), OutputFacts::default())?;
                }
                d
            } else {
                Doc::open(&b, i.key())?
            }))
        } else if decode::sniff(&b).is_some() {
            // Vector pictures are drawn at the size that will be needed.
            let need = work
                .steps
                .iter()
                .filter_map(|s| match s {
                    Operation::Resize {
                        width,
                        height,
                        longest,
                        shortest,
                        ..
                    } => [*width, *height, *longest, *shortest].into_iter().flatten().max(),
                    _ => None,
                })
                .max();
            Value::Image(Box::new(decode::decode(&b, need)?), b)
        } else {
            Value::Document(b, i.name.clone())
        }
    };
    let total = work.steps.len();
    for (n, op) in work.steps.iter().enumerate() {
        c.say(&op.name(), n, Some(total));
        v = step(&mut c, v, op)?;
    }
    match v {
        Value::Image(p, b) => {
            // Without an explicit format, keep the original one, or PNG where it cannot be written.
            let format = match p.source_format.as_str() {
                "jpeg" => ImageFormat::Jpeg,
                "webp" => ImageFormat::Webp,
                "tiff" => ImageFormat::Tiff,
                "bmp" => ImageFormat::Bmp,
                "gif" => ImageFormat::Gif,
                _ => ImageFormat::Png,
            };
            let lossless = matches!(format, ImageFormat::Webp) || !p.touched && format == ImageFormat::Jpeg;
            let op = Operation::Encode {
                format,
                quality: Some(92),
                lossless,
                max_bytes: None,
                min_quality: None,
                allow_resize: false,
                min_width: None,
                background: None,
                progressive: true,
                full_chroma: false,
            };
            encode(&mut c, *p, &b, &op, "", None)?;
        }
        Value::Pdf(mut d) => {
            let n = d.page_ids().len();
            let b = d.save()?;
            let w = std::mem::take(&mut d.warnings);
            drop(d);
            c.emit_pdf("", &b, n, None, w)?;
        }
        Value::Document(..) => return Err(FfError::unsupported("this file type")),
        Value::Nothing => {}
    }
    if c.made.is_empty() {
        return Err(FfError::verify("nothing was produced"));
    }
    Ok((c.made, c.packed.get()))
}

fn encode(c: &mut Context, p: Picture, original: &[u8], op: &Operation, part: &str, page: Option<usize>) -> Result<()> {
    let e = solve::encode(p, original, op, &|| false)?;
    c.emit(part, e.ext, page, &e.bytes, e.facts)
}

/// Rebuilds a damaged file: first from its surviving objects, then through the rendering engine, then from
/// whatever pages are left of it. Also tells whether the first way worked.
fn mend(b: &[u8], pw: Option<&str>) -> Result<(Doc, bool)> {
    let direct = Doc::open(b, pw).and_then(|d| {
        if d.page_ids().is_empty() {
            Err(FfError::damaged("no pages were found"))
        } else {
            Ok(d)
        }
    });
    let other = |b: &[u8]| -> Result<Doc> { Doc::open(&Pdfium::get()?.open(b.to_vec(), pw)?.save_copy()?, None) };
    let whole = direct.is_ok();
    let mut left = String::new();
    let mut d = match direct {
        Ok(d) => d,
        Err(FfError::PasswordRequired) => return Err(FfError::PasswordRequired),
        Err(FfError::WrongPassword) => return Err(FfError::WrongPassword),
        Err(_) => match other(b).ok().filter(|d| !d.page_ids().is_empty()) {
            Some(d) => d,
            None => {
                let s = salvage::salvage(b)?;
                left = ". The file was cut off, so bookmarks, form fields and links may be missing and the order of pages may differ".into();
                let many = |n: usize| if n == 1 { "1 page".into() } else { format!("{n} pages") };
                if s.lost > 0 {
                    left += &format!(". Left out because their content is gone: {}", many(s.lost));
                }
                if s.incomplete > 0 {
                    left += &format!(". Missing a font or picture: {}", many(s.incomplete));
                }
                if s.unsized_pages > 0 {
                    left += &format!(". Set to A4 because the size was lost: {}", many(s.unsized_pages));
                }
                s.doc
            }
        },
    };
    let n = d.page_ids().len();
    // A page whose content is gone stays, but blank.
    let blank = d
        .page_ids()
        .iter()
        .filter(|id| {
            let page = d.dict(**id).ok();
            page.and_then(|p| p.get(b"Contents").ok())
                .is_some_and(|c| d.get(c).as_stream().is_err() && d.get(c).as_array().is_err())
        })
        .count();
    if blank > 0 {
        left += &format!(". Blank because their content is gone: {blank}");
    }
    // The pages put together from a cut file have been counted already.
    let partly = if whole { salvage::incomplete(&d) } else { 0 };
    if partly > 0 {
        left += &format!(". Missing a part, such as a font or a picture: {partly}");
    }
    let recovered = if n == 1 {
        "1 page was recovered".into()
    } else {
        format!("{n} pages were recovered")
    };
    d.warn(
        "repaired",
        format!("{recovered}; compare with any other copy you have{left}"),
    );
    Ok((d, whole))
}

/// A picture to lay over another one. Both are brought to the same colours first.
pub fn overlay_picture(b: &[u8], under: &mut Picture) -> Result<image::DynamicImage> {
    let mut top = decode::decode(b, Some(1024))?;
    ff_imaging::geometry::orient(&mut top)?;
    ff_imaging::metadata::to_srgb(&mut top)?;
    ff_imaging::metadata::to_srgb(under)?;
    Ok(top.frames.swap_remove(0).image)
}

fn step(c: &mut Context, v: Value, op: &Operation) -> Result<Value> {
    match v {
        Value::Image(mut p, b) => match op {
            Operation::Encode { .. } => {
                encode(c, *p, &b, op, "", None)?;
                Ok(Value::Nothing)
            }
            Operation::PickPage { page } => {
                let n = decode::sniff(&b).map_or("", |s| s.label());
                *p = decode::decode_page(&b, *page)?;
                p.source_format = n.into();
                Ok(Value::Image(p, b))
            }
            Operation::PictureOverlay { input, .. } => {
                let top = overlay_picture(&read(c.input(*input)?)?, &mut p)?;
                ff_imaging::overlay::picture(&mut p, &top, op)?;
                Ok(Value::Image(p, b))
            }
            Operation::RemoveBackground { .. } => {
                crate::cutout::remove(&mut p, op, None)?;
                Ok(Value::Image(p, b))
            }
            Operation::TidyPage {
                upright: true,
                level,
                edges,
                holes,
            } => {
                ff_imaging::apply(&mut p, &Operation::Orient { mode: OrientMode::Auto })?;
                match ocr::direction(p.image()) {
                    Some(t) => ff_imaging::geometry::rotate(&mut p, t as f32, None)?,
                    None => p.warn("direction-unknown", "too few clear letters"),
                }
                let rest = Operation::TidyPage {
                    upright: false,
                    level: *level,
                    edges: *edges,
                    holes: *holes,
                };
                ff_imaging::apply(&mut p, &rest)?;
                Ok(Value::Image(p, b))
            }
            Operation::Restore { scale, gentle } => {
                let progress = c.progress;
                crate::restore::restore(&mut p, *scale, *gentle, &|n, t| {
                    progress("restoring", n as u32, Some(t as u32))
                })?;
                Ok(Value::Image(p, b))
            }
            Operation::Translate { .. } => Err(FfError::invalid(
                "recognise the text of this picture first, then translate the result",
            )),
            // A searchable copy of a picture is a PDF with the picture on its page.
            Operation::Ocr { .. } => {
                let d = picture_document(&p, &b)?;
                step(c, Value::Pdf(Box::new(d)), op)
            }
            Operation::OcrData {
                languages,
                format,
                profile,
                detect,
            } => {
                ff_imaging::apply(&mut p, &Operation::Orient { mode: OrientMode::Auto })?;
                let o = ocr::Options::new(languages, *profile, *detect);
                let mut frames = std::mem::take(&mut p.frames);
                // Only this format keeps pages; others hold the steps of an animation.
                if p.source_format != "tiff" {
                    frames.truncate(1);
                }
                let dpi = ocr::image_dpi(p.ppi);
                recognised_text(c, &o, *format, frames.len(), &mut |i| {
                    Ok((frames[i].image.clone(), dpi))
                })?;
                Ok(Value::Nothing)
            }
            Operation::Metadata {
                policy: MetadataPolicy::KeepDate,
                colour,
            } => {
                crate::ready::keep_date(&mut p);
                let op = Operation::Metadata {
                    policy: MetadataPolicy::Preserve,
                    colour: *colour,
                };
                ff_imaging::apply(&mut p, &op)?;
                Ok(Value::Image(p, b))
            }
            Operation::CropToRatio { .. } => {
                ff_imaging::geometry::orient(&mut p)?;
                let op = crate::ready::exact(op, p.size())?;
                ff_imaging::apply(&mut p, &op)?;
                Ok(Value::Image(p, b))
            }
            _ => {
                ff_imaging::apply(&mut p, op)?;
                Ok(Value::Image(p, b))
            }
        },
        Value::Document(b, name) => {
            let kind = office::sniff(&b, &name).ok_or_else(|| FfError::unsupported("this file type"))?;
            if let Operation::Translate { .. } = op {
                if !matches!(kind, "md" | "txt") {
                    return Err(FfError::invalid(
                        "convert this file to PDF first, then translate the PDF",
                    ));
                }
                let s = String::from_utf8_lossy(&b);
                let page = translate::plain_blocks(s.trim_start_matches('\u{FEFF}'), kind == "md");
                translated(c, &[page], &ff_convert_stem(&name), false, op, vec![])?;
                return Ok(Value::Nothing);
            }
            if let Operation::PublishMarkdown { .. } = op {
                if kind != "md" {
                    return Err(FfError::invalid("only Markdown files can be converted like this"));
                }
                publish(c, &b, &ff_convert_stem(&name), op)?;
                return Ok(Value::Nothing);
            }
            let (pdf, warnings) = match op {
                Operation::MarkupToPdf {
                    width,
                    height,
                    margin,
                    files,
                    markdown,
                } if kind == "md" => {
                    let paper = [*width as f64, *height as f64, *margin as f64];
                    markup::markdown_to_pdf(&b, paper, markdown, &mut beside(c, files)?)?
                }
                Operation::MarkupToPdf {
                    width, height, margin, ..
                } if matches!(kind, "txt" | "csv" | "css") => {
                    let s = String::from_utf8_lossy(&b);
                    markup::to_pdf(
                        s.trim_start_matches('\u{FEFF}'),
                        false,
                        *width as f64,
                        *height as f64,
                        *margin as f64,
                    )?
                }
                Operation::MarkupToPdf {
                    width,
                    height,
                    margin,
                    files,
                    ..
                } if kind == "html" => {
                    let paper = [*width as f64, *height as f64, *margin as f64];
                    markup::html_to_pdf(&b, Some(paper), beside(c, files)?)?
                }
                Operation::OfficeToPdf { .. } if kind == "html" => markup::html_to_pdf(&b, None, Default::default())?,
                Operation::OfficeToPdf { office } if !matches!(kind, "md" | "txt" | "css") => {
                    office::to_pdf(&b, kind, office)?
                }
                Operation::MarkupToPdf { .. } => office::to_pdf(&b, kind, &Default::default())?,
                Operation::OfficeToPdf { .. } if kind == "md" => {
                    let paper = [595.28, 841.89, 56.0];
                    markup::markdown_to_pdf(&b, paper, &Default::default(), &mut Default::default())?
                }
                Operation::OfficeToPdf { .. } => {
                    markup::to_pdf(&String::from_utf8_lossy(&b), false, 595.28, 841.89, 56.0)?
                }
                _ => return Err(FfError::invalid("convert this file to PDF first")),
            };
            let mut d = Doc::open(&pdf, None)?;
            d.warnings = warnings;
            Ok(Value::Pdf(Box::new(d)))
        }
        Value::Nothing => build(c, op).map(|d| Value::Pdf(Box::new(d))),
        Value::Pdf(d) => pdf_step(c, d, op),
    }
}

/// Markdown as another document, with everything that is lost told before anybody saves it.
fn publish(c: &mut Context, b: &[u8], stem: &str, op: &Operation) -> Result<()> {
    let Operation::PublishMarkdown {
        format,
        width,
        height,
        margin,
        files,
        markdown: settings,
    } = op
    else {
        return Err(FfError::invalid("this step needs a Markdown file"));
    };
    let paper = [*width as f64, *height as f64, *margin as f64];
    let d = markup::read_markdown(b, settings)?;
    let mut beside = beside(c, files)?;
    let (made, mut told) = match format {
        MdFormat::Docx => {
            let (b, w) = markdown::word::to_docx(
                &d,
                paper,
                settings,
                &mut beside,
                &markdown::registry::Registry::standard(),
            )?;
            (vec![(b, "docx")], w)
        }
        MdFormat::Html => {
            let (b, w) = markdown::web::to_html(&d, settings, &mut beside)?;
            (vec![(b, "html")], w)
        }
        MdFormat::HtmlFiles => {
            let (f, w) = markdown::web::to_html_files(&d, stem, settings, &mut beside)?;
            (vec![(ooxml::package(&f)?, "zip")], w)
        }
        MdFormat::Markdown => {
            let (mut f, mut w) = markdown::web::to_bundle(&d, stem, &beside)?;
            if f.len() == 1 {
                (vec![(f.remove(0).1, "md")], w)
            } else {
                w.extend(f.iter().map(|(name, _)| Warning::new("bundle-entry", name.clone())));
                (vec![(ooxml::package(&f)?, "zip")], w)
            }
        }
        MdFormat::Svg => {
            let room = [paper[0] - 2.0 * paper[2], paper[1] - 2.0 * paper[2]];
            let (all, w) = markdown::web::drawings(&d, settings.size, room, &beside)?;
            (all.into_iter().map(|s| (s, "svg")).collect(), w)
        }
    };
    told.extend(format.losses().iter().map(|l| Warning::new(l, "")));
    let many = made.len() > 1;
    for (i, (b, ext)) in made.iter().enumerate() {
        let part = if many {
            format!("drawing-{}", i + 1)
        } else {
            String::new()
        };
        let facts = OutputFacts {
            warnings: told.clone(),
            ..Default::default()
        };
        c.emit(&part, ext, None, b, facts)?;
    }
    Ok(())
}
/// Files a person chose to go with a page or a document.
fn beside(c: &Context, files: &[usize]) -> Result<markup::Beside> {
    let mut all = markup::Beside::default();
    for i in files {
        let f = c.input(*i)?;
        all.files.push((f.name.clone(), read(f)?));
    }
    // Where names are the same, the folders tell the files apart, as in the addresses of the document.
    let own = c.input(0)?.path.parent().map(Path::to_owned).unwrap_or_default();
    let low = |n: &String| n.to_lowercase();
    let names: Vec<String> = all.files.iter().map(|f| low(&f.0)).collect();
    for (k, i) in files.iter().enumerate() {
        if names.iter().filter(|n| **n == names[k]).count() > 1 {
            if let Some(w) = way(&own, &c.input(*i)?.path) {
                all.files[k].0 = w;
            }
        }
    }
    Ok(all)
}
/// The way from a folder to a file, when there is one.
fn way(from: &Path, to: &Path) -> Option<String> {
    let (a, b): (Vec<_>, Vec<_>) = (from.components().collect(), to.components().collect());
    let same = a.iter().zip(&b).take_while(|(x, y)| x == y).count();
    let mut parts = vec!["..".to_owned(); a.len() - same];
    parts.extend(b[same..].iter().map(|c| c.as_os_str().to_string_lossy().into_owned()));
    (same > 0).then(|| parts.join("/"))
}
/// How pictures become pages.
#[derive(Default)]
struct Paper {
    size: Option<[f32; 2]>,
    margin: f32,
    straighten: bool,
    look: ScanLook,
}

fn picture_page(into: &mut Doc, b: &[u8], paper: &Paper) -> Result<lopdf::ObjectId> {
    if !paper.straighten && paper.look == ScanLook::Keep {
        return images::image_page(into, b, paper.size, paper.margin);
    }
    let mut p = decode::decode(b, None)?;
    if paper.straighten {
        ff_imaging::apply(&mut p, &Operation::StraightenPage { corners: None })?;
    }
    ff_imaging::apply(&mut p, &Operation::CleanPage { look: paper.look })?;
    for w in &p.warnings {
        into.warn(&w.code, w.detail.clone());
    }
    let two = paper.look == ScanLook::BlackWhite;
    let e = solve::encode(
        p,
        &[],
        &Operation::Encode {
            format: if two { ImageFormat::Png } else { ImageFormat::Jpeg },
            quality: Some(88),
            lossless: false,
            max_bytes: None,
            min_quality: None,
            allow_resize: false,
            min_width: None,
            background: None,
            progressive: false,
            full_chroma: false,
        },
        &|| false,
    )?;
    images::image_page(into, &e.bytes, paper.size, paper.margin)
}

/// A PDF showing a picture, with one page for each page of a scan.
fn picture_document(p: &Picture, b: &[u8]) -> Result<Doc> {
    let mut d = Doc::blank();
    let mut ids = vec![];
    let scan = p.source_format == "tiff" && p.frames.len() > 1;
    // The file's own bytes keep it as it is, unless an earlier step changed the picture.
    if !scan && !p.touched && !b.trim_ascii_start().starts_with(b"<") {
        ids.push(images::image_page(&mut d, b, None, 0.0)?);
    } else {
        let ppi = p.ppi.filter(|v| (30.0..=2400.0).contains(v)).unwrap_or(96.0);
        for frame in p.frames.iter().take(if scan { p.frames.len() } else { 1 }) {
            let mut png = std::io::Cursor::new(vec![]);
            let shown = &frame.image;
            shown
                .write_to(&mut png, image::ImageFormat::Png)
                .map_err(|_| FfError::damaged("the picture could not be written"))?;
            let paper = [shown.width() as f32, shown.height() as f32].map(|v| v * 72.0 / ppi);
            ids.push(images::image_page(&mut d, &png.into_inner(), Some(paper), 0.0)?);
        }
    }
    d.set_pages(&ids)?;
    Ok(d)
}

/// Bookmarks with the pages they moved to; those that lost their page go.
fn follow(v: Vec<OutlineItem>, to: &dyn Fn(usize) -> Option<usize>) -> Vec<OutlineItem> {
    v.into_iter()
        .filter_map(|i| {
            let page = i.page.and_then(to);
            let children = follow(i.children, to);
            (page.is_some() || i.url.is_some() || !children.is_empty()).then_some(OutlineItem { page, children, ..i })
        })
        .collect()
}

/// Appends one input, converting pictures to pages. Returns its new page ids.
fn append(into: &mut Doc, i: &Input, paper: &Paper) -> Result<(Vec<lopdf::ObjectId>, Vec<OutlineItem>)> {
    let mut b = read(i)?;
    if !is_pdf(&b) {
        // Each page of a fax or scanner file is read by pointing the header at its directory.
        let starts = match decode::sniff(&b) {
            Some(s) if s.label() == "tiff" => ff_imaging::metadata::tiff_offsets(&b),
            _ => vec![],
        };
        if starts.len() < 2 {
            return Ok((vec![picture_page(into, &b, paper)?], vec![]));
        }
        let mut ids = vec![];
        for at in starts {
            let at = if b.starts_with(b"II") {
                at.to_le_bytes()
            } else {
                at.to_be_bytes()
            };
            b[4..8].copy_from_slice(&at);
            ids.push(picture_page(into, &b, paper)?);
        }
        into.warnings.retain(|w| w.code != "first-page-only");
        return Ok((ids, vec![]));
    }
    let mut d = Doc::open(&b, i.key())?;
    inspect::strip_signatures(&mut d)?;
    let o = outline::read(&d);
    Ok((into.absorb(d)?, o))
}

fn build(c: &mut Context, op: &Operation) -> Result<Doc> {
    let mut d = Doc::blank();
    match op {
        Operation::BlankDocument {
            width,
            height,
            pages: n,
            grid,
        } => {
            pages::check_count(*n)?;
            let ids = (0..*n)
                .map(|_| pages::blank_page(&mut d, *width as f64, *height as f64, grid.map(|g| g as f64)))
                .collect::<Result<Vec<_>>>()?;
            d.set_pages(&ids)?;
        }
        Operation::Assemble {
            items,
            outline_per_source,
            pad_to_even,
            image_page,
            image_margin,
            straighten,
            look,
        } => {
            let paper = Paper {
                size: *image_page,
                margin: *image_margin,
                straighten: *straighten,
                look: *look,
            };
            if items.is_empty() {
                return Err(FfError::invalid("add at least one file"));
            }
            let mut order: Vec<lopdf::ObjectId> = vec![];
            let mut marks = vec![];
            let mut taken = std::collections::HashSet::new();
            for (n, it) in items.iter().enumerate() {
                c.say("merging", n, Some(items.len()));
                let i = c.input(it.input)?;
                let (ids, old) = append(&mut d, i, &paper)?;
                let pick = ff_core::pages::parse_sequence(&it.pages, ids.len(), &[])?;
                let first = order.len();
                for &p in &pick {
                    let id = if taken.insert(ids[p]) {
                        ids[p]
                    } else {
                        d.clone_page(ids[p])?
                    };
                    if it.rotate != 0 {
                        if it.rotate % 90 != 0 {
                            return Err(FfError::invalid("pages turn in steps of 90 degrees"));
                        }
                        let r = (d.geo(id)?.rotation + it.rotate).rem_euclid(360);
                        d.dict_mut(id)?.set("Rotate", r as i64);
                    }
                    order.push(id);
                }
                let kept = follow(old, &|p| pick.iter().position(|q| *q == p).map(|p| p + first));
                if *outline_per_source {
                    let t = ff_convert_stem(&i.name);
                    marks.push(OutlineItem {
                        title: t,
                        page: Some(first),
                        children: kept,
                        ..Default::default()
                    });
                } else {
                    marks.extend(kept);
                }
                if *pad_to_even && order.len() % 2 == 1 {
                    let (w, h) = d.geo(order[order.len() - 1])?.size();
                    order.push(pages::blank_page(&mut d, w, h, None)?);
                }
            }
            d.set_pages(&order)?;
            forms::drop_orphans(&mut d)?;
            outline::prune_targets(&mut d)?;
            if !marks.is_empty() {
                outline::write(&mut d, &marks)?;
            }
        }
        Operation::Interleave {
            group,
            reverse_others,
            pad_missing,
            reverse_first,
        } => {
            if *group == 0 || c.inputs.len() < 2 {
                return Err(FfError::invalid(
                    "choose at least two files and a group of one or more pages",
                ));
            }
            let mut queues = vec![];
            let mut marks = vec![];
            for (n, i) in c.inputs.iter().enumerate() {
                let (mut ids, old) = append(&mut d, i, &Paper::default())?;
                marks.push((old, ids.clone()));
                if n > 0 && *reverse_others || n == 0 && *reverse_first {
                    ids.reverse();
                }
                queues.push(std::collections::VecDeque::from(ids));
            }
            let longest = queues.iter().map(|q| q.len()).max().unwrap_or(0);
            if queues.iter().any(|q| q.len() != longest) {
                d.warn("uneven-inputs", "the files have different page counts");
            }
            let mut order = vec![];
            while queues.iter().any(|q| !q.is_empty()) {
                for q in &mut queues {
                    for _ in 0..*group {
                        match q.pop_front() {
                            Some(p) => order.push(p),
                            None if *pad_missing && !order.is_empty() => {
                                let (w, h) = d.geo(order[order.len() - 1])?.size();
                                order.push(pages::blank_page(&mut d, w, h, None)?);
                            }
                            None => {}
                        }
                    }
                }
            }
            d.set_pages(&order)?;
            let at: std::collections::HashMap<_, _> = order.iter().enumerate().map(|(i, p)| (*p, i)).collect();
            let marks: Vec<_> = marks
                .into_iter()
                .flat_map(|(old, ids)| follow(old, &|p| at.get(ids.get(p)?).copied()))
                .collect();
            if !marks.is_empty() {
                outline::write(&mut d, &marks)?;
            }
        }
        _ => return Err(FfError::invalid(format!("{} needs an open document", op.name()))),
    }
    Ok(d)
}
fn ocr_ext(f: OcrFormat) -> &'static str {
    match f {
        OcrFormat::Text => "txt",
        OcrFormat::Hocr => "hocr",
        OcrFormat::Tsv => "tsv",
        OcrFormat::Json => "json",
        OcrFormat::Markdown => "md",
        OcrFormat::Html => "html",
        OcrFormat::Docx => "docx",
    }
}
type PageAt<'a> = &'a mut dyn FnMut(usize) -> Result<(image::DynamicImage, f32)>;
/// Recognises every page and writes one file for each page, or one for all where the format can hold them.
fn recognised_text(c: &mut Context, o: &ocr::Options, format: OcrFormat, pages: usize, at: PageAt) -> Result<()> {
    let wide = pages.to_string().len().max(3);
    let ext = ocr_ext(format);
    let mut read = vec![];
    let mut found = false;
    for i in 0..pages {
        c.say("recognising", i, Some(pages));
        let (img, dpi) = at(i)?;
        if matches!(format, OcrFormat::Text | OcrFormat::Hocr | OcrFormat::Tsv) {
            let mut r = ocr::report_at_dpi(&img, o, format, dpi)?;
            let blank = format == OcrFormat::Text && r.iter().all(|b| b.is_ascii_whitespace());
            found |= !blank;
            if blank {
                if i + 1 == pages && !found {
                    return Err(FfError::invalid("no text was found"));
                }
                // An empty page among others still gets its file, so the numbers stay complete.
                r = b"\n".to_vec();
            }
            let part = if pages == 1 {
                String::new()
            } else {
                format!("page-{:0wide$}", i + 1)
            };
            c.emit(&part, ext, (pages > 1).then_some(i + 1), &r, OutputFacts::default())?;
        } else {
            let mut p = ocr::read(&img, o, None, dpi)?;
            p.page = i;
            read.push(p);
        }
    }
    if read.is_empty() {
        return Ok(());
    }
    let mut w = vec![];
    let bytes = if format == OcrFormat::Json {
        serde_json::to_vec_pretty(&serde_json::json!({ "version": 1, "unit": "point", "pages": read }))
            .map_err(|_| FfError::verify("the words could not be written"))?
    } else {
        w.push(Warning::new(
            "layout-approximated",
            "text stays editable; fonts, columns and spacing may differ from the original",
        ));
        let mut l: Vec<_> = read.iter().map(layout::recognised).collect();
        layout::rank(&mut l);
        match format {
            OcrFormat::Markdown => text::markdown(&l).into_bytes(),
            OcrFormat::Html => text::html(&l, &ff_convert_stem(&c.inputs[0].name)).into_bytes(),
            _ => word::flowing(&l, &mut |i| png(&at(i)?.0.to_rgba8()))?.bytes,
        }
    };
    let facts = OutputFacts {
        warnings: w,
        ..Default::default()
    };
    c.emit("", ext, None, &bytes, facts)
}
fn ff_convert_stem(n: &str) -> String {
    n.rsplit_once('.').map_or(n, |x| x.0).to_owned()
}

fn unprotect(d: &mut Doc) {
    d.warn(
        "protection-removed",
        "the new copy opens without a password; protect it again if needed",
    );
    d.was_encrypted = false;
}

fn pdf_step(c: &mut Context, mut d: Box<Doc>, op: &Operation) -> Result<Value> {
    use Operation::*;
    if d.was_encrypted && matches!(op, Split { .. } | ArchivePdf { .. }) {
        unprotect(&mut d);
    }
    c.notes = d.warnings.clone();
    match op {
        // Save the exact measured candidate. Serialising it again can invalidate the size limit.
        CompressPdf {
            preset,
            max_bytes,
            dpi,
            quality,
        } if c.only => {
            let count = d.page_ids().len();
            // A signed file goes in as it is, because one that already fits keeps its signature.
            let original = if d.was_encrypted || d.recovered {
                inspect::strip_signatures(&mut d)?;
                if d.was_encrypted {
                    unprotect(&mut d);
                }
                d.save()?
            } else {
                read(c.input(0)?)?
            };
            let mut warnings = std::mem::take(&mut d.warnings);
            drop(d);
            let (b, w) = compress::compress(&original, *preset, *max_bytes, *dpi, *quality, &|| false)?;
            warnings.extend(w);
            c.emit_pdf("", &b, count, None, warnings)?;
        }
        Split { rule } => {
            inspect::strip_signatures(&mut d)?;
            let made = split::split(&mut d, rule)?;
            let n = made.len();
            for (i, (label, b, count)) in made.into_iter().enumerate() {
                c.say("splitting", i, Some(n));
                let part = if n == 1 && matches!(rule, SplitBy::Spreads { .. }) {
                    String::new()
                } else {
                    label
                };
                c.emit_pdf(&part, &b, count, None, d.warnings.clone())?;
            }
        }
        Protect { user, owner, allow } => {
            inspect::strip_signatures(&mut d)?;
            let n = d.page_ids().len();
            let b = protect::protect(&mut d, &user.0, &owner.0, *allow)?;
            let pw = if user.0.is_empty() { None } else { Some(user.0.as_str()) };
            c.emit_pdf("", &b, n, pw, d.warnings.clone())?;
        }
        RenderPages {
            pages: spec,
            dpi,
            format,
            quality,
        } => {
            if !dpi.is_finite() || *dpi < 18.0 {
                return Err(FfError::invalid("choose a resolution of 18 DPI or more"));
            }
            let b = d.save()?;
            drop(d);
            let v = Pdfium::get()?.open(b, None)?;
            let list = parse_set(spec, v.pages)?;
            let wide = v.pages.to_string().len().max(3);
            for (i, &p) in list.iter().enumerate() {
                c.say("rendering", i, Some(list.len()));
                let img = v.render(p, *dpi)?;
                let pic = Picture {
                    frames: vec![Frame {
                        image: image::DynamicImage::ImageRgba8(img),
                        delay_ms: 0,
                    }],
                    hdr: None,
                    icc: None,
                    exif: None,
                    ppi: Some(*dpi),
                    source_format: String::new(),
                    orientation: 1,
                    plays: 0,
                    touched: true,
                    policy: MetadataPolicy::Preserve,
                    warnings: vec![],
                };
                let e = Encode {
                    format: *format,
                    quality: *quality,
                    lossless: quality.is_none() && *format == ImageFormat::Webp,
                    max_bytes: None,
                    min_quality: None,
                    allow_resize: false,
                    min_width: None,
                    background: None,
                    progressive: true,
                    full_chroma: true,
                };
                encode(c, pic, &[], &e, &format!("page-{:0wide$}", p + 1), Some(p + 1))?;
            }
        }
        SignPdf {
            certificate,
            password: pw,
            reason,
            location,
            page,
            area,
            field,
            certify,
        } => {
            // Working from the supplied bytes keeps earlier signatures valid.
            let b = if c.only && !d.was_encrypted {
                read(c.input(0)?)?
            } else {
                // The file is written anew, which would leave earlier signatures present but broken.
                inspect::strip_signatures(&mut d)?;
                if d.was_encrypted {
                    unprotect(&mut d);
                }
                d.save()?
            };
            let count = d.page_ids().len();
            let who = sign::Identity::open(&read(c.input(*certificate)?)?, &pw.0)?;
            let place = area.map(|a| (page.unwrap_or(0), a));
            let out = sign::sign_with(
                &b,
                &who,
                &sign::Note {
                    reason,
                    location,
                    place,
                    when: std::time::SystemTime::now(),
                },
                &sign::Extra {
                    field: field.as_deref(),
                    certify: *certify,
                },
            )?;
            c.emit_pdf("", &out, count, None, d.warnings.clone())?;
        }
        CompressPdf {
            preset,
            max_bytes,
            dpi,
            quality,
        } if c.only && !d.was_encrypted => {
            // Working from the supplied bytes lets a file that is already small enough stay exactly as it is.
            let given = read(c.input(0)?)?;
            let count = d.page_ids().len();
            let (b, found) = compress::compress(&given, *preset, *max_bytes, *dpi, *quality, &|| false)?;
            let mut warnings = d.warnings.clone();
            warnings.extend(found.into_iter().filter(|w| !d.warnings.contains(w)));
            c.emit_pdf("", &b, count, None, warnings)?;
        }
        ArchivePdf { allow_substitute } => {
            inspect::strip_signatures(&mut d)?;
            let n = d.page_ids().len();
            archive::convert(&mut d, *allow_substitute)?;
            let b = d.save()?;
            let mut w = d.warnings.clone();
            c.say("validating", 0, None);
            let faults = archive::faults(&b)?;
            if !faults.is_empty() {
                return Err(FfError::verify(format!(
                    "the archive copy did not meet PDF/A-2b: {}",
                    faults.join(", ")
                )));
            }
            match ff_convert::engines::archive_valid(&b)? {
                Some(true) => w.push(Warning::new(
                    "archive-validated",
                    "an independent check confirmed PDF/A-2b",
                )),
                Some(false) => return Err(FfError::verify("the archive copy did not meet PDF/A-2b")),
                None => w.push(Warning::new(
                    "archive-checked",
                    "the main rules of PDF/A-2b were checked",
                )),
            }
            c.emit_pdf("", &b, n, None, w)?;
        }
        OcrData {
            languages,
            format,
            profile,
            detect,
        } => {
            let v = Pdfium::get()?.open(d.save()?, None)?;
            let o = ocr::Options::new(languages, *profile, *detect);
            recognised_text(c, &o, *format, v.pages, &mut |i| {
                let dpi = ocr::dpi(v.size(i)?);
                Ok((image::DynamicImage::ImageRgba8(v.render(i, dpi)?), dpi))
            })?;
        }
        ExtractImages {} => {
            let (all, skipped) = images::extract(&d)?;
            if all.is_empty() {
                return Err(FfError::invalid(if skipped > 0 {
                    "the pictures in this document use a fax or print encoding that can’t be extracted; convert its pages to pictures instead"
                } else {
                    "this document contains no pictures"
                }));
            }
            if skipped > 0 {
                c.notes.push(Warning::new(
                    "pictures-skipped",
                    format!("{skipped} with a fax or print encoding could not be extracted"),
                ));
            }
            for (label, ext, b) in all {
                c.emit(&label, ext, None, &b, OutputFacts::default())?;
            }
        }
        FormData { format } => {
            let values: Vec<_> = forms::exported(&d).into_iter().filter(|v| !v.0.is_empty()).collect();
            if values.is_empty() {
                return Err(FfError::invalid("this document has no form fields"));
            }
            let (s, ext) = formdata::write(&values, *format)?;
            c.emit("", ext, None, s.as_bytes(), OutputFacts::default())?;
        }
        FillFromData {
            input,
            name_by,
            flatten,
            map,
            sheet,
        } => {
            let t = formdata::table(&read(c.input(*input)?)?, sheet.as_deref())?;
            let p = merge::plan(t, &forms::exported_fields(&d), map, name_by.as_deref())?;
            fill_copies(c, *d, p, *flatten)?;
        }
        PdfToText {}
        | PdfToMarkdown { .. }
        | PdfToHtml { .. }
        | PdfToDocx { .. }
        | PdfToXlsx { .. }
        | PdfToCsv { .. }
        | PdfToPptx { .. }
        | Translate { .. }
        | FindPassages { .. }
        | KeySentences { .. } => convert(c, &mut d, op)?,
        ExportComments { format } => {
            let title = || ff_convert_stem(&c.inputs[0].name);
            if *format == CommentFormat::Xfdf {
                let all = annot::remarks(&d);
                let (s, left) = xfdf::write(&all);
                if left == all.len() {
                    return Err(FfError::invalid("this document has no comments to export"));
                }
                if left > 0 {
                    c.notes
                        .push(Warning::new("comments-skipped", format!("{left} of {}", all.len())));
                }
                c.emit("comments", "xfdf", None, s.as_bytes(), OutputFacts::default())?;
                return Ok(Value::Nothing);
            }
            let all = annot::list_all(&d)?;
            if all.is_empty() {
                return Err(FfError::invalid("this document has no comments to export"));
            }
            match format {
                CommentFormat::Csv => {
                    let s = format!("\u{FEFF}{}", xfdf::csv(&all));
                    c.emit("comments", "csv", None, s.as_bytes(), OutputFacts::default())?;
                }
                CommentFormat::Markdown => {
                    let s = xfdf::markdown(&all, &title());
                    c.emit("comments", "md", None, s.as_bytes(), OutputFacts::default())?;
                }
                _ => {
                    let (b, w) = markup::to_pdf(&xfdf::markdown(&all, &title()), true, 595.28, 841.89, 56.0)?;
                    let n = Doc::open(&b, None)?.page_ids().len();
                    c.emit_pdf("comments", &b, n, None, w)?;
                }
            }
        }
        CompareReport { input, format, options } => {
            let other = open_pdf(c.input(*input)?)?;
            c.say("comparing", 0, None);
            let mut right = other;
            let all = compare::compare(d.save()?, right.save()?, options)?;
            match format {
                ReportFormat::Csv => {
                    let mut rows = vec![["Page before", "Page after", "Change", "Was", "Is now"]
                        .map(String::from)
                        .to_vec()];
                    rows.extend(compare::rows(&all).into_iter().map(|r| r.to_vec()));
                    let s = format!("\u{FEFF}{}", text::csv(&rows));
                    c.emit("differences", "csv", None, s.as_bytes(), OutputFacts::default())?;
                }
                ReportFormat::Pdf => {
                    let mut r = compare::report(*d, right, &all)?;
                    let n = r.page_ids().len();
                    let b = r.save()?;
                    c.emit_pdf("differences", &b, n, None, r.warnings)?;
                }
            }
        }
        AccessReport {} => {
            let mut rows = vec![["Kind", "Page", "What to look at"].map(String::from).to_vec()];
            rows.extend(facts::issues(&d).into_iter().map(|(k, t, p)| {
                let page = p.map(|p| (p + 1).to_string()).unwrap_or_default();
                vec![k.to_owned(), page, t]
            }));
            if rows.len() == 1 {
                rows.push(vec![
                    "None".into(),
                    String::new(),
                    "Nothing was found by these checks. A person still has to listen to the document.".into(),
                ]);
            }
            let s = format!("\u{FEFF}{}", text::csv(&rows));
            c.emit("reading aloud", "csv", None, s.as_bytes(), OutputFacts::default())?;
        }
        _ => {
            let d = edit_doc(c, *d, op)?;
            return Ok(Value::Pdf(Box::new(d)));
        }
    }
    Ok(Value::Nothing)
}

/// One finished form per record. Any record that does not fit stops the job, naming its row.
fn fill_copies(c: &mut Context, mut d: Doc, p: merge::Plan, flat: bool) -> Result<()> {
    let merge::Plan { copies, preview: p } = p;
    if p.columns.iter().all(|c| c.field.is_none()) {
        return Err(FfError::invalid(
            "no heading in the data file matches a field name; save the form’s data as CSV to get the right headings",
        ));
    }
    let extra: Vec<&str> = p
        .columns
        .iter()
        .filter(|c| c.field.is_none())
        .map(|c| c.name.as_str())
        .collect();
    let rows = |v: &[usize]| {
        let mut s: Vec<String> = v.iter().take(20).map(usize::to_string).collect();
        if v.len() > 20 {
            s.push(format!("{} more", v.len() - 20));
        }
        s.join(", ")
    };
    for (code, detail) in [
        ("columns-unused", extra.join(", ")),
        ("rows-same-name", rows(&p.same_name)),
        ("rows-without-name", rows(&p.no_name)),
        ("rows-repeated", rows(&p.same_row)),
        ("rows-incomplete", rows(&p.missing)),
    ] {
        if !detail.is_empty() {
            c.notes.push(Warning::new(code, detail));
        }
    }
    inspect::strip_signatures(&mut d)?;
    if d.was_encrypted {
        unprotect(&mut d);
    }
    // Every row is tried first, so a bad one near the end doesn't cost the time for all before it.
    let total = copies.len();
    let tried = forms::try_out(&d, copies.iter().map(|r| r.values.as_slice()));
    if let Some((n, why)) = tried.into_iter().enumerate().find_map(|(n, w)| Some((n, w?))) {
        return Err(FfError::invalid(if total > 1 {
            format!("record {}: {why}", n + 1)
        } else {
            why
        }));
    }
    let notes = d.warnings.clone();
    let count = d.page_ids().len();
    let base = d.save()?;
    drop(d);
    for (n, r) in copies.into_iter().enumerate() {
        c.say("filling", n, Some(total));
        let mut d = Doc::open(&base, None)?;
        forms::fill(&mut d, &r.values)?;
        if flat {
            annot::flatten(&mut d, false, true)?;
        }
        let mut w = notes.clone();
        w.append(&mut d.warnings);
        let b = d.save()?;
        c.emit_pdf(&r.part, &b, count, None, w)?;
    }
    Ok(())
}
/// What filling a form from a data file would do.
pub fn preview_data(
    form: &Input,
    data: &Input,
    map: &[ColumnUse],
    name_by: Option<&str>,
    sheet: Option<&str>,
) -> Result<DataPreview> {
    let d = open_pdf(form)?;
    let t = formdata::table(&read(data)?, sheet)?;
    let mut p = merge::plan(t, &forms::exported_fields(&d), map, name_by)?;
    let tried = forms::try_out(&d, p.copies.iter().map(|r| r.values.as_slice()));
    p.preview.refused = tried
        .into_iter()
        .enumerate()
        .filter_map(|(n, w)| Some((n + 1, w?)))
        .take(200)
        .collect();
    Ok(p.preview)
}

/// Translates blocks of text and writes the result with everything that needs a look.
fn translated(
    c: &mut Context,
    pages: &[layout::PageLayout],
    title: &str,
    paged: bool,
    op: &Operation,
    mut warnings: Vec<Warning>,
) -> Result<()> {
    let Operation::Translate { from, to, format } = op else {
        return Err(FfError::invalid("not a translation"));
    };
    let plan = translate::Plan::new(components::root().as_deref(), from, to)?;
    let progress = c.progress;
    let t = plan.run(pages, title, paged, *format, &|n, all| {
        progress("translating", n as u32, Some(all as u32))
    })?;
    warnings.extend(t.warnings);
    let facts = OutputFacts {
        pages: paged.then_some(pages.len() as u32),
        warnings,
        ..Default::default()
    };
    c.emit("", t.ext, None, &t.bytes, facts)
}

fn convert(c: &mut Context, d: &mut Doc, op: &Operation) -> Result<()> {
    use ff_core::PageLook;
    // A missing component is named before a long document is read.
    if let Operation::Translate { from, to, .. } = op {
        translate::Plan::new(components::root().as_deref(), from, to)?;
    }
    let title = inspect::info(d)?
        .title
        .unwrap_or_else(|| ff_convert_stem(&c.inputs[0].name));
    let bytes = d.save()?;
    let mut book = scene::Book::open(&bytes)?;
    drop(bytes);
    let n = book.len();
    let exact = matches!(
        op,
        Operation::PdfToDocx { look: PageLook::Exact } | Operation::PdfToHtml { look: PageLook::Exact }
    );
    // Slides keep the labels of drawings as text, because the drawing itself is in the background.
    let want = match op {
        Operation::PdfToDocx { .. } | Operation::PdfToHtml { .. } if !exact => scene::Want::ALL,
        Operation::PdfToMarkdown { pictures: true } | Operation::PdfToPptx { background: false } => scene::Want::ALL,
        Operation::PdfToPptx { .. } => scene::Want::PICTURES,
        _ => scene::Want::TEXT,
    };
    let mut l = Vec::with_capacity(n);
    for i in 0..n {
        c.say("reading-text", i, Some(n));
        l.push(layout::arrange(book.scene(i, want)?));
    }
    layout::rank(&mut l);
    let empty: Vec<String> = l
        .iter()
        .enumerate()
        .filter(|(_, p)| p.segs.is_empty())
        .map(|(i, _)| (i + 1).to_string())
        .collect();
    let mut w = vec![];
    if !empty.is_empty() {
        w.push(Warning::new(
            "pages-without-text",
            format!(
                "page {} has no text; run text recognition first if it is a scan",
                empty.join(", ")
            ),
        ));
    }
    if l.iter().flat_map(|p| &p.segs).any(|s| text::hard_to_read_back(&s.text)) {
        w.push(Warning::new(
            "script-to-check",
            "Arabic, Hebrew, Indic and South-East Asian text can't always be read back exactly from a PDF",
        ));
    }
    let pictured = exact || matches!(op, Operation::PdfToPptx { background: true });
    let mut ticked: Vec<String> = ff_pdf::forms::fields(d)
        .into_iter()
        .filter(|f| matches!(f.type_name.as_str(), "checkbox" | "radio") && !matches!(f.value.as_str(), "" | "Off"))
        .map(|f| f.name)
        .collect();
    ticked.dedup();
    if !pictured && !ticked.is_empty() {
        w.push(Warning::new("ticks-not-written", ticked.join(", ")));
    }
    let facts = |w: Vec<Warning>| OutputFacts {
        pages: Some(n as u32),
        warnings: w,
        ..Default::default()
    };
    if empty.len() == n
        && !matches!(
            op,
            Operation::PdfToDocx { .. } | Operation::PdfToPptx { .. } | Operation::PdfToHtml { look: PageLook::Exact }
        )
    {
        return Err(FfError::invalid(
            "this document has no text layer; run text recognition first",
        ));
    }
    let list = |v: Vec<usize>| v.iter().map(|i| (i + 1).to_string()).collect::<Vec<_>>().join(", ");
    let approx = |w: &mut Vec<Warning>| {
        w.push(Warning::new(
            "layout-approximated",
            "text stays editable; fonts, columns and spacing may differ from the original",
        ));
        let drawn = |p: &layout::PageLayout| {
            p.blocks
                .iter()
                .filter(|b| matches!(b, layout::Block::Picture { figure: true, .. }))
                .count()
        };
        let v: Vec<String> = l
            .iter()
            .enumerate()
            .filter(|p| drawn(p.1) > 0)
            .map(|(i, p)| format!("page {} ({})", i + 1, drawn(p)))
            .collect();
        if !v.is_empty() {
            w.push(Warning::new("drawings-flattened", v.join(", ")));
        }
        let v: Vec<usize> = (0..n).filter(|i| l[*i].skipped > 0).collect();
        if !v.is_empty() {
            w.push(Warning::new("decoration-left-out", list(v)));
        }
    };
    match op {
        Operation::Translate { .. } => translated(c, &l, &title, true, op, w),
        Operation::FindPassages { question, count } => {
            let a = digest::passages(&l, question, *count)?;
            if !a.absent.is_empty() {
                w.push(Warning::new("words-absent", a.absent.join(", ")));
            }
            let head = text::plain_line(question);
            c.emit("", "md", None, format!("# {head}\n\n{}", a.text).as_bytes(), facts(w))
        }
        Operation::KeySentences { count, by_part } => {
            let (text, compared, all) = if *by_part {
                digest::key_sentences_by_part(&l, *count)?
            } else {
                digest::key_sentences(&l, *count)?
            };
            if compared < all {
                w.push(Warning::new(
                    "sentences-sampled",
                    format!("{compared} of {all} sentences were compared, spread evenly over the document"),
                ));
            }
            c.emit(
                "",
                "md",
                None,
                format!("# {}\n\n{text}", title.trim()).as_bytes(),
                facts(w),
            )
        }
        Operation::PdfToText {} => c.emit("", "txt", None, text::plain(&l).as_bytes(), facts(w)),
        Operation::PdfToMarkdown { pictures } => {
            if *pictures {
                approx(&mut w);
            } else {
                w.push(Warning::new(
                    "layout-approximated",
                    "text stays editable; fonts, columns and spacing may differ from the original",
                ));
                let v: Vec<usize> = (0..n).filter(|i| book.has_pictures(*i) && !l[*i].scanned).collect();
                if !v.is_empty() {
                    w.push(Warning::new("pictures-left-out", list(v)));
                }
            }
            c.emit("", "md", None, text::markdown(&l).as_bytes(), facts(w))
        }
        Operation::PdfToDocx { .. } | Operation::PdfToHtml { .. } if exact => {
            let html = matches!(op, Operation::PdfToHtml { .. });
            let (mut pages, mut flat) = (vec![], vec![]);
            for (i, p) in l.iter().enumerate() {
                c.say("drawing", i, Some(n));
                let back = book.backdrop(i, &Default::default())?;
                let seen = book.flattened(i)?;
                if p.scanned {
                    flat.push(format!("page {}: everything, because it is a scan", i + 1));
                } else if back.is_some() {
                    flat.extend(seen.map(|s| format!("page {}: {s}", i + 1)));
                }
                pages.push(word::Fixed {
                    width: p.width,
                    height: p.height,
                    backdrop: back.map(|b| png(&b)).transpose()?,
                    // The words of a scan are in its picture; a web page can hold them unseen, a Word page can't.
                    lines: p
                        .segs
                        .iter()
                        .filter(|s| s.turn == 0 && (html || !s.hidden))
                        .cloned()
                        .collect(),
                });
            }
            if !flat.is_empty() {
                w.push(Warning::new("look-flattened", flat.join("; ")));
            }
            w.push(Warning::new(
                "look-kept",
                "every line stands on its own, so text does not flow",
            ));
            if html {
                c.emit("", "html", None, text::visual(&pages, &title).as_bytes(), facts(w))
            } else {
                c.emit("", "docx", None, &word::fixed(&pages)?, facts(w))
            }
        }
        Operation::PdfToHtml { .. } => {
            approx(&mut w);
            c.emit("", "html", None, text::html(&l, &title).as_bytes(), facts(w))
        }
        Operation::PdfToDocx { .. } => {
            approx(&mut w);
            let r = word::flowing(&l, &mut |i| png(&book.picture(i)?))?;
            c.emit("", "docx", None, &r.bytes, facts(w))
        }
        Operation::PdfToPptx { background } => {
            let (mut made, mut kept) = (vec![], vec![]);
            for (i, p) in l.iter().enumerate() {
                c.say("drawing", i, Some(n));
                let (own, tables) = slides::shapes(p);
                let scan = p.scanned || p.segs.is_empty();
                let mut without: std::collections::HashSet<usize> = Default::default();
                let mut pictures = vec![];
                for (k, b) in p.blocks.iter().enumerate() {
                    if let layout::Block::Picture { picture, .. } = b {
                        if !*background || !scan && picture.at.is_some() {
                            pictures.push(k);
                            without.extend(picture.at);
                        }
                    }
                }
                let backdrop = if *background {
                    if !scan {
                        without.extend(own.iter().chain(&tables).map(|k| p.shapes[*k].at));
                    }
                    book.backdrop(i, &without)?
                } else {
                    None
                };
                if backdrop.is_some() {
                    kept.push(i);
                }
                made.push(slides::Slide {
                    page: p,
                    backdrop: backdrop.map(|b| png(&b)).transpose()?,
                    text: !(scan && *background),
                    pictures,
                    shapes: if scan && *background { vec![] } else { own },
                });
            }
            let scans: Vec<usize> = (0..n).filter(|i| *background && l[*i].scanned).collect();
            if !scans.is_empty() {
                w.push(Warning::new("scan-is-picture", list(scans)));
            }
            if !kept.is_empty() {
                w.push(Warning::new("background-kept", list(kept)));
            }
            if l.iter().any(|p| (p.width, p.height) != (l[0].width, l[0].height)) {
                w.push(Warning::new(
                    "slide-sizes",
                    "pages of other sizes were fitted onto the same slide",
                ));
            }
            w.push(Warning::new(
                "layout-approximated",
                "text stays editable; fonts, columns and spacing may differ from the original",
            ));
            c.emit("", "pptx", None, &slides::pptx(&made)?, facts(w))
        }
        Operation::PdfToXlsx { tables: o } | Operation::PdfToCsv { tables: o } => {
            let mut t = tables::collect(&l, o);
            if t.is_empty() {
                if !o.areas.is_empty() {
                    return Err(FfError::invalid("there is no text in the marked areas"));
                }
                w.push(Warning::new(
                    "no-tables",
                    "no tables were found; each line of text became one row. Use Choose tables in a PDF to mark a table if the rows should be columns",
                ));
                t = tables::plain(&l);
            }
            let doubts = t.iter().flat_map(|t| &t.cells).filter(|c| !c.doubt.is_empty()).count();
            if doubts > 0 {
                w.push(Warning::new("cells-to-check", doubts.to_string()));
            }
            for (t, n) in t.iter().flat_map(|t| t.notes.iter().map(move |n| (t, n))) {
                w.push(Warning::new("table-note", format!("{}: {n}", t.name)));
            }
            if matches!(op, Operation::PdfToXlsx { .. }) {
                return c.emit("", "xlsx", None, &ooxml::xlsx(&t, o.review)?, facts(w));
            }
            let n = t.len();
            for (i, t) in t.iter().enumerate() {
                let page = t.parts.first().map_or(i, |p| p.page);
                c.emit(
                    &if n == 1 {
                        String::new()
                    } else {
                        format!("page-{:03}-table-{:02}", page + 1, i + 1)
                    },
                    "csv",
                    Some(page + 1),
                    format!("\u{FEFF}{}", text::csv(&tables::rows(t))).as_bytes(),
                    facts(w.clone()),
                )?;
            }
            Ok(())
        }
        _ => Err(FfError::invalid("this conversion")),
    }
}

/// Document-to-document steps, shared with the interactive editor.
pub fn edit_doc(c: &Context, mut d: Doc, op: &Operation) -> Result<Doc> {
    use Operation::*;
    inspect::strip_signatures(&mut d)?;
    if d.was_encrypted {
        unprotect(&mut d);
    }
    let count = d.page_ids().len();
    let set = |s: &str| parse_set(s, count);
    let every = 0..count;
    match op {
        DeletePages { pages: s } => {
            let drop = set(s)?;
            let keep: Vec<usize> = every.filter(|i| !drop.contains(i)).collect();
            if keep.is_empty() {
                return Err(FfError::invalid("at least one page must remain"));
            }
            pages::arrange(&mut d, &keep)?;
        }
        KeepPages { pages: s } => pages::arrange(&mut d, &ff_core::pages::parse_sequence(s, count, &[])?)?,
        ReorderPages { order } => {
            let mut o = order.clone();
            o.sort_unstable();
            if o != every.collect::<Vec<_>>() {
                return Err(FfError::invalid("the new order must contain every page once"));
            }
            pages::arrange(&mut d, order)?;
        }
        DuplicatePages { pages: s } => {
            let p = set(s)?;
            pages::arrange(
                &mut d,
                &every
                    .flat_map(|i| if p.contains(&i) { vec![i, i] } else { vec![i] })
                    .collect::<Vec<_>>(),
            )?;
        }
        RotatePages { pages: s, degrees } => pages::rotate(&mut d, &set(s)?, *degrees)?,
        InsertBlank {
            after,
            count,
            width,
            height,
        } => pages::insert_blank(&mut d, *after, *count, *width, *height)?,
        InsertFrom { input, pages: s, after } => {
            let (ids, old) = append(&mut d, c.input(*input)?, &Paper::default())?;
            let pick = ff_core::pages::parse_sequence(s, ids.len(), &[])?;
            let mut added = follow(old, &|p| pick.iter().position(|q| *q == p).map(|p| p + after));
            let mut used = std::collections::HashSet::new();
            let new = pick
                .into_iter()
                .map(|p| {
                    if used.insert(p) {
                        Ok(ids[p])
                    } else {
                        d.clone_page(ids[p])
                    }
                })
                .collect::<Result<Vec<_>>>()?;
            pages::insert(&mut d, *after, new)?;
            forms::drop_orphans(&mut d)?;
            outline::prune_targets(&mut d)?;
            if !added.is_empty() {
                // They stand where their pages stand among the others.
                let mut marks = outline::read(&d);
                let k = marks
                    .iter()
                    .position(|m| m.page.is_some_and(|p| p >= *after))
                    .unwrap_or(marks.len());
                marks.splice(k..k, added.drain(..));
                outline::write(&mut d, &marks)?;
            }
        }
        CropPages {
            pages: s,
            left,
            top,
            right,
            bottom,
        } => pages::crop(
            &mut d,
            &set(s)?,
            *left as f64,
            *top as f64,
            *right as f64,
            *bottom as f64,
        )?,
        AutoTrim { pages: s, margin } => {
            if !(0.0..=720.0).contains(margin) {
                return Err(FfError::invalid("the margin is out of range"));
            }
            let list = set(s)?;
            let v = Pdfium::get()?.open(d.save()?, None)?;
            let mut blank = vec![];
            for (n, &p) in list.iter().enumerate() {
                c.say("measuring", n, Some(list.len()));
                match pages::ink_margins(&v.render(p, 72.0)?, 72.0) {
                    Some(m) => {
                        let k = m.map(|x| (x - *margin as f64).max(0.0));
                        pages::crop(&mut d, &[p], k[0], k[1], k[2], k[3])?;
                    }
                    None => blank.push((p + 1).to_string()),
                }
            }
            if !blank.is_empty() {
                d.warn(
                    "blank-pages-kept",
                    format!("page {} is empty and was not trimmed", blank.join(", ")),
                );
            }
        }
        ResizePages {
            pages: s,
            width,
            height,
            fit,
        } => pages::resize(&mut d, &set(s)?, *width as f64, *height as f64, *fit)?,
        NUp {
            columns,
            rows,
            width,
            height,
            gap,
        } => impose::n_up(&mut d, *columns, *rows, *width as f64, *height as f64, *gap as f64)?,
        Booklet {
            width,
            height,
            right_to_left,
        } => impose::booklet(&mut d, *width as f64, *height as f64, *right_to_left)?,
        Poster {
            columns,
            rows,
            width,
            height,
            overlap,
            cut_marks,
        } => impose::poster(
            &mut d,
            *columns,
            *rows,
            *width as f64,
            *height as f64,
            *overlap as f64,
            *cut_marks,
        )?,
        Stamp {
            pages: s,
            text,
            position,
            size,
            margin,
            colour,
            opacity,
            angle,
            tile,
            start,
            style,
            digits,
            across: _,
        } => {
            let s = set(s)?;
            draw::stamp(
                &mut d,
                &s,
                &draw::Stamp {
                    text,
                    position: *position,
                    size: *size as f64,
                    margin: *margin as f64,
                    colour,
                    opacity: *opacity,
                    angle: *angle as f64,
                    tile: *tile,
                    start: *start,
                    style: *style,
                    digits: *digits,
                },
            )?;
        }
        StampImage {
            input,
            pages: s,
            position,
            width,
            margin,
            opacity,
            angle,
            tile,
            behind,
        } => {
            let b = read(c.input(*input)?)?;
            draw::stamp_image(
                &mut d,
                &set(s)?,
                &draw::Mark {
                    picture: &b,
                    position: *position,
                    width: *width as f64,
                    margin: *margin as f64,
                    opacity: *opacity,
                    angle: *angle as f64,
                    tile: *tile,
                    behind: *behind,
                },
            )?;
        }
        SetPageBox {
            pages: s,
            kind,
            left,
            top,
            right,
            bottom,
        } => pages::set_box(
            &mut d,
            &set(s)?,
            *kind,
            [*left as f64, *top as f64, *right as f64, *bottom as f64],
        )?,
        ResetPageBoxes { pages: s } => pages::reset_boxes(&mut d, &set(s)?)?,
        FlipPages { pages: s, axis } => pages::flip(&mut d, &set(s)?, *axis)?,
        ScalePages {
            pages: s,
            percent,
            keep_paper,
        } => pages::scale(&mut d, &set(s)?, *percent as f64, *keep_paper)?,
        AddMargins {
            pages: s,
            left,
            top,
            right,
            bottom,
            alternate,
            keep_paper,
        } => pages::margins(
            &mut d,
            &set(s)?,
            [*left as f64, *top as f64, *right as f64, *bottom as f64],
            *alternate,
            *keep_paper,
        )?,
        PrintSheets { setup } => impose::print(&mut d, setup)?,
        SetDestination { name, page, top } => outline::set_place(&mut d, name, *page, *top)?,
        SetLayers { visible } => facts::set_layers(&mut d, visible)?,
        AddContents { title, depth, after } => {
            outline::add_contents(&mut d, title, *depth, *after)?;
        }
        AddTags {} => facts::add_tags(&mut d)?,
        FixTag { tag, was, role, alt } => facts::fix_tag(&mut d, *tag, was, role.as_deref(), alt.as_deref())?,
        ReplyAnnotation {
            page,
            index,
            contents,
            author,
        } => annot::reply(&mut d, *page, *index, contents, author)?,
        SetAnnotationStatus {
            page,
            index,
            status,
            author,
        } => annot::set_status(&mut d, *page, *index, *status, author)?,
        ImportComments { input } => {
            let (list, unknown) = xfdf::read(&read(c.input(*input)?)?)?;
            let r = annot::restore(&mut d, &list)?;
            let left = unknown + r.skipped;
            if r.added == 0 {
                return Err(FfError::invalid(if r.known > 0 {
                    "all these comments are already in the document"
                } else {
                    "none of these comments fit this document"
                }));
            }
            if left > 0 {
                d.warn("comments-skipped", format!("{left} of {}", left + r.added + r.known));
            }
            if r.known > 0 {
                d.warn("comments-known", r.known.to_string());
            }
        }
        SetOutline { items } => outline::write(&mut d, items)?,
        SetPageLabels {
            from,
            style,
            prefix,
            start,
        } => outline::set_labels(&mut d, *from, *style, prefix, *start)?,
        AddLink {
            page,
            area,
            url,
            to_page,
        } => outline::add_link(&mut d, *page, area, url.as_deref(), *to_page)?,
        PdfInfo {
            title,
            author,
            subject,
            keywords,
            language,
        } => inspect::set_info(
            &mut d,
            [
                ("Title", title.as_deref()),
                ("Author", author.as_deref()),
                ("Subject", subject.as_deref()),
                ("Keywords", keywords.as_deref()),
            ],
            language.as_deref(),
        )?,
        CompressPdf {
            preset,
            max_bytes,
            dpi,
            quality,
        } => {
            let (b, w) = compress::compress(&d.save()?, *preset, *max_bytes, *dpi, *quality, &|| false)?;
            let mut warnings = d.warnings;
            warnings.extend(w);
            c.packed.set(b.len() as u64);
            d = Doc::open(&b, None)?;
            d.warnings = warnings;
        }
        GrayscalePdf {} => compress::grayscale(&mut d)?,
        RepairPdf { .. } | Unlock {} => {}
        ReplaceText {
            page,
            run,
            old,
            text,
            allow_substitute,
            fit_width,
        } => edit::replace_run(&mut d, *page, *run, old, text, *allow_substitute, *fit_width)?,
        EditText { .. } => {
            let q = reflow::Request::of(op).ok_or_else(|| FfError::invalid("not a text change"))?;
            reflow::edit_text(&mut d, &q)?;
        }
        ChangeObjects {
            page,
            items,
            to,
            angle,
            flip_h,
            flip_v,
            opacity,
            fill,
            stroke,
            width,
            order,
            crop,
            copy,
        } => object::change(
            &mut d,
            *page,
            items,
            &object::Change {
                to: *to,
                angle: *angle as f64,
                flip: (*flip_h, *flip_v),
                opacity: *opacity,
                fill: fill.as_deref(),
                stroke: stroke.as_deref(),
                width: width.map(f64::from),
                order: *order,
                crop: crop.as_ref(),
                copy: *copy,
            },
        )?,
        PlaceObjects { page, items, to } => object::place(&mut d, *page, items, to)?,
        DeleteObjects { page, items } => object::delete_refs(&mut d, *page, items)?,
        FindReplace { .. } => {
            let r = find_replace(&mut d, op)?;
            if r.done == 0 && r.skipped > 0 {
                return Err(FfError::edit(format!(
                    "{} matches could not be changed safely",
                    r.skipped
                )));
            }
        }
        RebuildText {
            page,
            clear,
            paragraphs,
            font,
            bold,
        } => ff_pdf::rebuild::rebuild(
            &mut d,
            *page,
            &ff_pdf::rebuild::Rebuild {
                clear,
                paragraphs,
                font: *font,
                bold: *bold,
            },
        )?,
        AddText {
            page,
            area,
            text,
            size,
            colour,
            bold,
        } => draw::add_text(&mut d, *page, area, text, *size as f64, colour, *bold)?,
        AddImage {
            page,
            area,
            input,
            opacity,
        } => {
            let b = read(c.input(*input)?)?;
            draw::add_image(&mut d, *page, area, &b, *opacity)?
        }
        AddShape {
            page,
            kind,
            points,
            breaks,
            stroke,
            width,
            fill,
            opacity,
        } => draw::add_shape(
            &mut d,
            *page,
            *kind,
            points,
            breaks,
            stroke,
            *width as f64,
            fill.as_deref(),
            *opacity,
        )?,
        ReplaceImage {
            page,
            object,
            input,
            every_occurrence,
        } => {
            let b = read(c.input(*input)?)?;
            edit::replace_image(&mut d, *page, *object, &b, *every_occurrence)?
        }
        DeleteImage { page, object } => edit::delete_image(&mut d, *page, *object)?,
        Annotate {
            page,
            kind,
            areas,
            points,
            breaks,
            colour,
            contents,
            author,
        } => {
            let who = if author.is_empty() { "Reviewer" } else { author };
            annot::add_drawn(&mut d, *page, *kind, areas, points, breaks, colour, contents, who)?;
        }
        EditAnnotation { page, index, contents } => annot::edit(&mut d, *page, *index, contents)?,
        DeleteAnnotation { page, index } => annot::delete(&mut d, *page, *index)?,
        Flatten { annotations, forms } => annot::flatten(&mut d, *annotations, *forms)?,
        FillForm { values } => forms::fill(&mut d, values)?,
        AddField {
            page,
            area,
            kind,
            name,
            options,
            required,
            tooltip,
        } => forms::add_field(&mut d, *page, area, *kind, name, options, *required, tooltip)?,
        AddFields { fields: list } => fields::add_all(&mut d, list)?,
        ChangeField {
            name,
            rename,
            tooltip,
            required,
            read_only,
            rule,
        } => fields::change(
            &mut d,
            name,
            &fields::Change {
                rename: rename.as_deref(),
                tooltip: tooltip.as_deref(),
                required: *required,
                read_only: *read_only,
                rule: rule.as_ref(),
            },
        )?,
        DeleteField { name } => fields::delete(&mut d, name)?,
        OrderFields { names } => fields::arrange(&mut d, names)?,
        Redact {
            marks,
            dpi,
            colour,
            must_not_contain,
            repeat,
            whole_pages,
            searchable,
        } => {
            let w = std::mem::take(&mut d.warnings);
            let b = d.save()?;
            let marks = redact::marks(&b, marks, repeat, whole_pages)?;
            let (b, _) = redact::redact(&b, &marks, *dpi, colour, must_not_contain)?;
            d = Doc::open(&b, None)?;
            d.warnings = w;
            if searchable.is_empty() {
                d.warn(
                    "text-became-pixels",
                    "the redacted copy is made of page pictures; run text recognition to search it",
                );
            } else {
                recognise_cleaned(c, &mut d, &b, &marks, searchable)?;
                redact::verify_words(&d.copy().save()?, &marks, must_not_contain)?;
            }
        }
        Sanitise { parts } => match parts {
            None => redact::sanitise(&mut d)?,
            Some(p) => clean::clean(&mut d, p)?,
        },
        Ocr {
            languages,
            mode,
            profile,
            detect,
            pages,
            reviewed,
        } => {
            let b = d.save()?;
            let say = |n: usize, t: usize| c.say("recognising", n, Some(t));
            let o = ocr::Options::new(languages, *profile, *detect);
            ocr::searchable(&mut d, &b, &o, *mode, pages, reviewed, &say)?;
        }
        _ => {
            return Err(FfError::invalid(format!(
                "{} cannot be applied to an open document",
                op.name()
            )))
        }
    }
    Ok(d)
}

/// Reads the words of a redacted copy from its cleaned pictures. Nothing of the original takes part.
fn recognise_cleaned(c: &Context, d: &mut Doc, b: &[u8], marks: &[RedactMark], languages: &[String]) -> Result<()> {
    let o = ocr::Options::new(languages, OcrProfile::default(), false);
    let view = Pdfium::get()?.open(b.to_vec(), None)?;
    let mut read = vec![];
    for i in 0..view.pages {
        c.say("recognising", i, Some(view.pages));
        let dpi = ocr::dpi(view.size(i)?);
        let mut p = ocr::read(&image::DynamicImage::ImageRgba8(view.render(i, dpi)?), &o, None, dpi)?;
        p.page = i;
        p.words.retain(|w| redact::may_keep(&w.text, &w.area, i, marks));
        read.push(p);
    }
    ocr::searchable(d, b, &o, OcrMode::Missing, &[], &read, &|_, _| {})?;
    Ok(())
}

/// Runs a find and replace and reports on every match. Also used to try one out.
pub fn find_replace(d: &mut Doc, op: &Operation) -> Result<edit::Replaced> {
    let Operation::FindReplace {
        find,
        replace,
        pages,
        match_case,
        whole_word,
        allow_substitute,
        push,
        fit,
        skip,
        expect,
    } = op
    else {
        return Err(FfError::invalid("not a find and replace"));
    };
    let list = parse_set(pages, d.page_ids().len())?;
    edit::find_replace(
        d,
        &list,
        &edit::Replace {
            find,
            new: replace,
            case: *match_case,
            whole: *whole_word,
            substitute: *allow_substitute,
            push: *push,
            fit: *fit,
            skip,
            expect: *expect,
        },
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn text_left_out_of_a_pdf_table_is_a_visible_warning() {
        let html = "<html><body style='font-family:Liberation Sans'><table border=1 cellpadding=4><tr><td>Code</td><td>Town</td><td>Amount</td></tr><tr><td>001</td><td>Galway</td><td>1,250.50</td></tr><tr><td>002</td><td>Cork</td><td>-75</td></tr></table><p>Beside and below note for review</p></body></html>";
        let (pdf, _) = markup::html_to_pdf(html.as_bytes(), None, Default::default()).unwrap();
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("a.pdf");
        std::fs::write(&path, &pdf).unwrap();
        let out = dir.path().join("out");
        std::fs::create_dir_all(&out).unwrap();
        let work = Work {
            inputs: vec![Input {
                path,
                name: "a.pdf".into(),
                password: Secret::default(),
            }],
            steps: vec![Operation::PdfToXlsx {
                tables: TableOptions::default(),
            }],
            out,
        };
        let made = run(&work, &|_, _, _| {}).unwrap();
        assert_eq!(made.len(), 1);
        assert_eq!(made[0].ext, "xlsx");
        let warning = made[0]
            .facts
            .warnings
            .iter()
            .find(|w| w.code == "table-note")
            .unwrap_or_else(|| panic!("{:?}", made[0].facts.warnings));
        assert!(
            warning.detail.contains("Beside and below note for review") && warning.detail.contains("page 1"),
            "{warning:?}"
        );
    }
}
