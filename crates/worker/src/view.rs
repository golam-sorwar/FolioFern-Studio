//! The long-lived worker behind the viewer: open documents, tiles, search and reversible edits.
use crate::pipeline::{self, Context};
use ff_convert::{
    components,
    markdown::{
        desk::{self, Desk},
        figure, templates,
    },
    models, ocr,
};
use ff_core::protocol::{Answer, Ask, Edit, Input};
use ff_core::*;
use ff_imaging::{decode, geometry, metadata, scan, Picture};
use ff_pdf::{annot, facts, inspect, outline, pages, reflow, render::View, Doc, Pdfium};
use image::DynamicImage;
use std::{collections::HashMap, sync::Arc};

/// All matches travel to the page in one message, which has to stay below 64 MiB.
const MOST_HITS: usize = 100_000;
/// Earlier states kept ready for instant undo; older ones are rebuilt from the original.
const SNAPSHOTS: usize = 6;
const SNAPSHOT_BYTES: usize = 192 << 20;

struct PdfDoc {
    input: Input,
    source: Arc<Vec<u8>>,
    edits: Vec<Edit>,
    at: usize,
    states: Vec<(usize, Arc<Vec<u8>>, Vec<Warning>)>,
    /// Problems found in the file itself.
    found: Vec<Warning>,
    view: View,
    model: Option<Doc>,
    draft: Option<Draft>,
    /// The document as it was opened, for comparing.
    before: Option<View>,
}
/// The page with a paragraph that is still being typed, and the following one when the text goes on there.
struct Draft {
    pages: Vec<usize>,
    base: Doc,
    view: Option<View>,
}
struct ImageDoc {
    source: Vec<u8>,
    info: ImageInfo,
    proxy: Option<(Picture, f32, (u32, u32))>,
    /// The page the reduced picture shows.
    page: u32,
    /// What belongs to the subject, found once for the page.
    guess: Option<image::GrayImage>,
    /// Pictures laid over this one.
    tops: Vec<(std::path::PathBuf, Vec<u8>)>,
    full: Option<DynamicImage>,
}
enum Open {
    Pdf(Box<PdfDoc>),
    Image(Box<ImageDoc>),
}

#[derive(Default)]
pub struct Viewer {
    docs: HashMap<String, Open>,
    desks: HashMap<String, Desk>,
    /// Drawings of documents. They live in another worker than the documents, which so stay quick to write in.
    shelves: HashMap<String, figure::Shelf>,
}

fn pixels(i: DynamicImage, full: (u32, u32), warnings: Vec<Warning>) -> (Answer, Vec<u8>) {
    let i = i.into_rgba8();
    (
        Answer::Pixels {
            width: i.width(),
            height: i.height(),
            full,
            warnings,
        },
        i.into_raw(),
    )
}
/// A picture that is at most so large.
fn small(b: Vec<u8>, max: u32) -> Result<(Answer, Vec<u8>)> {
    let mut d = ImageDoc {
        info: decode::inspect(&b, "")?,
        source: b,
        proxy: None,
        page: 0,
        guess: None,
        tops: vec![],
        full: None,
    };
    let (i, full, w) = d.preview(&[], max.clamp(16, 4096), &[])?;
    Ok(pixels(i, full, w))
}
fn quiet(_: &str, _: u32, _: Option<u32>) {}

pub fn inspect(i: &Input) -> Result<Inspection> {
    if i.name
        .rsplit_once('.')
        .is_some_and(|(_, ext)| MEDIA_EXTENSIONS.contains(&ext.to_ascii_lowercase().as_str()))
    {
        return Ok(Inspection::Media {
            details: crate::media::look::probe(&i.path)?,
        });
    }
    let b = pipeline::read(i)?;
    if pipeline::is_pdf(&b) {
        let pw = (!i.password.0.is_empty()).then_some(i.password.0.as_str());
        return Ok(Inspection::Pdf(inspect::info(&Doc::open(&b, pw)?)?));
    }
    if decode::sniff(&b).is_some() {
        return Ok(Inspection::Image(decode::inspect(&b, &i.name)?));
    }
    document(&b, &i.name, ff_convert::engines::office().is_some())
}

/// A document that can't be converted here is said to be so when it is chosen, not only when work starts.
fn document(b: &[u8], name: &str, other_program: bool) -> Result<Inspection> {
    let f = ff_convert::office::sniff(b, name).ok_or_else(|| FfError::unsupported("this file type"))?;
    if !other_program {
        ff_convert::office::readable_alone(f)?;
    }
    Ok(Inspection::Document {
        format: f.into(),
        parts: ff_convert::office::parts(b, f),
    })
}

impl PdfDoc {
    fn open(input: Input, bytes: Vec<u8>, edits: Vec<Edit>, at: usize) -> Result<Self> {
        let mut d = pipeline_open(&input, &bytes)?;
        let found = std::mem::take(&mut d.warnings);
        // An encrypted file is decrypted once here; PDFium then renders the plain working copy.
        let source = Arc::new(if d.was_encrypted || d.recovered || d.repacked {
            d.save()?
        } else {
            bytes
        });
        let view = Pdfium::get()?.open(source.to_vec(), None)?;
        let mut p = Self {
            input,
            source,
            edits,
            at: 0,
            states: vec![],
            found,
            view,
            model: None,
            draft: None,
            before: None,
        };
        if at > 0 {
            p.goto(at)?;
        }
        Ok(p)
    }
    fn current(&self) -> Arc<Vec<u8>> {
        if self.at == 0 {
            self.source.clone()
        } else {
            self.states
                .iter()
                .find(|s| s.0 == self.at)
                .map_or(self.source.clone(), |s| s.1.clone())
        }
    }
    /// Read from the present state, so that a list never shows something already changed.
    fn details(&self, what: DetailKind) -> Result<PdfDetails> {
        let mut out = PdfDetails::default();
        let bytes = self.current();
        let doc = if self.at == 0 {
            pipeline_open(&self.input, &bytes)?
        } else {
            Doc::open(&bytes, None)?
        };
        match what {
            DetailKind::Comments => out.comments = annot::list_all(&doc)?,
            DetailKind::Fonts => out.fonts = facts::fonts(&doc),
            DetailKind::Destinations => out.destinations = outline::named_places(&doc),
            DetailKind::Layers => out.layers = facts::layers(&doc),
            DetailKind::Boxes => out.boxes = pages::boxes(&doc),
            DetailKind::Tags => out.tags = facts::tags(&doc),
            DetailKind::Blank => out.blank = pages::empty_pages(&self.view, 0.02)?,
        }
        Ok(out)
    }
    fn model(&mut self) -> Result<&Doc> {
        if self.model.is_none() {
            let mut d = if self.at == 0 {
                pipeline_open(&self.input, &pipeline::read(&self.input)?)?
            } else {
                Doc::open(&self.current(), None)?
            };
            d.warnings.clear();
            self.model = Some(d);
        }
        self.model.as_ref().ok_or(FfError::WorkerCrashed)
    }
    fn warnings(&self) -> Vec<Warning> {
        self.states
            .iter()
            .find(|s| s.0 == self.at)
            .map_or_else(|| self.found.clone(), |s| s.2.clone())
    }
    fn goto(&mut self, at: usize) -> Result<()> {
        if at > self.edits.len() {
            return Err(FfError::invalid("there is nothing to redo"));
        }
        // Start from the closest earlier state still held.
        let start = self.states.iter().filter(|s| s.0 <= at).map(|s| s.0).max().unwrap_or(0);
        let mut bytes = if start == 0 {
            self.source.clone()
        } else {
            self.states
                .iter()
                .find(|s| s.0 == start)
                .map(|s| s.1.clone())
                .unwrap_or(self.source.clone())
        };
        for n in start..at {
            let e = &self.edits[n];
            let mut d = if n == 0 {
                pipeline_open(&self.input, &pipeline::read(&self.input)?)?
            } else {
                Doc::open(&bytes, None)?
            };
            d.warnings.clear();
            let mut inputs = vec![self.input.clone()];
            inputs.extend(e.extras.clone());
            let mut d = pipeline::edit_doc(
                &Context {
                    inputs: &inputs,
                    out: None,
                    progress: &quiet,
                    made: vec![],
                    notes: vec![],
                    packed: Default::default(),
                    only: false,
                    forbidden: vec![],
                    cleaned: vec![],
                },
                d,
                &e.op,
            )?;
            bytes = Arc::new(d.save()?);
            self.states.retain(|s| s.0 != n + 1);
            self.states
                .push((n + 1, bytes.clone(), std::mem::take(&mut d.warnings)));
            while self.states.len() > 1
                && (self.states.len() > SNAPSHOTS
                    || self.states.iter().map(|s| s.1.len()).sum::<usize>() > SNAPSHOT_BYTES)
            {
                self.states.remove(0);
            }
        }
        let view = Pdfium::get()?
            .open(bytes.to_vec(), None)
            .map_err(|_| FfError::verify("the edited document could not be reopened"))?;
        (self.view, self.at, self.model, self.draft) = (view, at, None, None);
        Ok(())
    }
    /// Lays out a paragraph on a copy of its page alone, so the time does not depend on the document.
    fn type_in(&mut self, op: &Operation) -> Result<TextDraft> {
        let mut q = reflow::Request::of(op).ok_or_else(|| FfError::invalid("not a text change"))?;
        let pages = if q.next.is_some() {
            vec![q.page, q.page + 1]
        } else {
            vec![q.page]
        };
        if self.draft.as_ref().is_none_or(|d| d.pages != pages) {
            let base = self.model()?.some(&pages)?;
            self.draft = Some(Draft {
                pages,
                base,
                view: None,
            });
        }
        let draft = self.draft.as_mut().ok_or(FfError::WorkerCrashed)?;
        if !draft.base.may_edit {
            return Err(FfError::PermissionDenied);
        }
        let mut d = draft.base.copy();
        // The caller learns which fonts were replaced and asks before it saves.
        (q.page, q.substitute) = (0, true);
        let mut t = reflow::edit_text(&mut d, &q)?;
        t.warnings = std::mem::take(&mut d.warnings);
        if let Some(c) = &mut t.carried {
            c.page = draft.pages[1];
        }
        draft.view = Some(Pdfium::get()?.open(d.save_quickly()?, None)?);
        Ok(t)
    }
}
fn pipeline_open(i: &Input, b: &[u8]) -> Result<Doc> {
    Doc::open(b, (!i.password.0.is_empty()).then_some(i.password.0.as_str()))
}

impl ImageDoc {
    fn full(&mut self) -> Result<&DynamicImage> {
        if self.full.is_none() {
            let mut p = decode::decode(&self.source, None)?;
            geometry::orient(&mut p)?;
            metadata::to_srgb(&mut p)?;
            self.full = Some(DynamicImage::ImageRgba8(p.frames.swap_remove(0).image.into_rgba8()));
        }
        self.full.as_ref().ok_or(FfError::WorkerCrashed)
    }
    /// Shows steps on a reduced picture, scaling every pixel measure so the result matches the export.
    fn preview(
        &mut self,
        steps: &[Operation],
        max: u32,
        extras: &[Input],
    ) -> Result<(DynamicImage, (u32, u32), Vec<Warning>)> {
        let max = max.clamp(64, 4096);
        let page = match steps.first() {
            Some(Operation::PickPage { page }) => *page,
            _ => 0,
        };
        if page != self.page {
            (self.page, self.proxy, self.guess) = (page, None, None);
        }
        if self
            .proxy
            .as_ref()
            .is_none_or(|p| p.0.size().0.max(p.0.size().1) < max && p.1 < 1.0)
        {
            let mut p = match page {
                0 => decode::decode(&self.source, Some(self.info.width.max(self.info.height)))?,
                n => decode::decode_page(&self.source, n)?,
            };
            p.frames.truncate(1);
            geometry::orient(&mut p)?;
            let (w, h) = p.size();
            let k = (max as f32 / w.max(h) as f32).min(1.0);
            if k < 1.0 {
                p.map(|i| geometry::scale(i, (0, 0, w, h), px(w, k), px(h, k), Filter::Lanczos))?;
            }
            self.proxy = Some((p, k, (w, h)));
        }
        let Some((p, k, size)) = &self.proxy else {
            return Err(FfError::WorkerCrashed);
        };
        let (mut p, mut k, mut full) = (p.clone(), *k, *size);
        let mut moved = false;
        for s in steps {
            let mut s = crate::ready::exact(s, full)?;
            match &mut s {
                Operation::Encode { .. }
                | Operation::Orient { .. }
                | Operation::Density { .. }
                | Operation::PickPage { .. } => continue,
                Operation::PictureOverlay { input, .. } => {
                    let i = input
                        .checked_sub(1)
                        .and_then(|i| extras.get(i))
                        .ok_or_else(|| FfError::invalid("a file this step needs is missing"))?;
                    if self.tops.iter().all(|t| t.0 != i.path) {
                        self.tops.truncate(3);
                        self.tops.insert(0, (i.path.clone(), pipeline::read(i)?));
                    }
                    let b = self.tops.iter().find(|t| t.0 == i.path).map_or(&[][..], |t| &t.1);
                    let top = pipeline::overlay_picture(b, &mut p)?;
                    ff_imaging::overlay::picture(&mut p, &top, &s)?;
                    continue;
                }
                Operation::RemoveBackground { wall, .. } => {
                    if self.guess.is_none() && !moved && wall.is_none() {
                        self.guess = Some(crate::cutout::guess(p.image())?);
                    }
                    let known = self.guess.as_ref().filter(|_| !moved);
                    crate::cutout::remove(&mut p, &s, known)?;
                    continue;
                }
                Operation::Crop { x, y, width, height } => {
                    if *width == 0
                        || *height == 0
                        || x.checked_add(*width).is_none_or(|v| v > full.0)
                        || y.checked_add(*height).is_none_or(|v| v > full.1)
                    {
                        return Err(FfError::invalid("the crop lies outside the picture"));
                    }
                    full = (*width, *height);
                    let (pw, ph) = p.size();
                    (*x, *y) = (
                        ((*x as f32 * k) as u32).min(pw - 1),
                        ((*y as f32 * k) as u32).min(ph - 1),
                    );
                    (*width, *height) = (px(*width, k).min(pw - *x), px(*height, k).min(ph - *y));
                }
                Operation::Resize { .. } => {
                    // The export's own plan is carried out on the reduced picture, so both agree.
                    let mut plan = geometry::plan(full.0, full.1, &s)?;
                    let Operation::Resize { filter, background, .. } = &s else {
                        continue;
                    };
                    let (pw, ph) = p.size();
                    let (x, y) = (px(plan.src.0 + 1, k).min(pw) - 1, px(plan.src.1 + 1, k).min(ph) - 1);
                    plan.src = (x, y, px(plan.src.2, k).min(pw - x), px(plan.src.3, k).min(ph - y));
                    full = plan.canvas;
                    k = (max as f32 / full.0.max(full.1) as f32).min(1.0);
                    let canvas = (px(full.0, k), px(full.1, k));
                    plan.scaled = (px(plan.scaled.0, k).min(canvas.0), px(plan.scaled.1, k).min(canvas.1));
                    let shift = |v: u32, room: u32| ((v as f32 * k).round() as u32).min(room);
                    plan.offset = (
                        shift(plan.offset.0, canvas.0 - plan.scaled.0),
                        shift(plan.offset.1, canvas.1 - plan.scaled.1),
                    );
                    plan.canvas = canvas;
                    geometry::carry_out(&mut p, &plan, *filter, background.as_deref())?;
                    continue;
                }
                Operation::Canvas { width, height, .. } => {
                    full = (*width, *height);
                    (*width, *height) = (px(*width, k), px(*height, k));
                }
                Operation::StraightenPage { corners } => {
                    let q = match corners {
                        Some(c) => scan::check(c)?,
                        None => match scan::find(p.image()) {
                            Some(q) => q,
                            None => continue,
                        },
                    };
                    full = scan::size(full.0, full.1, &q);
                    *corners = Some(q.to_vec());
                }
                Operation::Obscure { areas, .. } => areas
                    .iter_mut()
                    .for_each(|a| (a.x, a.y, a.w, a.h) = (a.x * k, a.y * k, a.w * k, a.h * k)),
                Operation::Adjust { settings } => {
                    settings.blur *= k;
                }
                _ => {}
            }
            let before = p.size();
            ff_imaging::apply(&mut p, &s)?;
            moved = true;
            if matches!(s, Operation::Rotate { .. }) {
                let now = p.size();
                full = if now == (before.1, before.0) {
                    (full.1, full.0)
                } else {
                    ((now.0 as f32 / k).round() as u32, (now.1 as f32 / k).round() as u32)
                };
            }
        }
        metadata::to_srgb(&mut p)?;
        let w = std::mem::take(&mut p.warnings);
        Ok((p.frames.swap_remove(0).image, full, w))
    }
}
fn px(v: u32, k: f32) -> u32 {
    ((v as f32 * k).round() as u32).max(1)
}

fn own_components() -> Result<std::path::PathBuf> {
    components::root().ok_or_else(|| FfError::invalid("there is no folder for components"))
}
fn own_models() -> Result<std::path::PathBuf> {
    models::root().ok_or_else(|| FfError::invalid("there is no folder for languages"))
}
/// A page or picture at the resolution recognition needs.
fn picture_of(input: &Input, page: usize) -> Result<(DynamicImage, f32)> {
    let b = pipeline::read(input)?;
    if pipeline::is_pdf(&b) {
        let pw = (!input.password.0.is_empty()).then_some(input.password.0.as_str());
        let v = Pdfium::get()?.open(b, pw)?;
        let dpi = ocr::dpi(v.size(page)?);
        return Ok((DynamicImage::ImageRgba8(v.render(page, dpi)?), dpi));
    }
    let mut p = decode::decode(&b, None)?;
    ff_imaging::apply(&mut p, &Operation::Orient { mode: OrientMode::Auto })?;
    if page >= p.frames.len() {
        return Err(FfError::invalid("that page does not exist"));
    }
    Ok((p.frames.swap_remove(page).image, ocr::image_dpi(p.ppi)))
}

impl Viewer {
    fn pdf(&mut self, id: &str) -> Result<&mut PdfDoc> {
        match self.docs.get_mut(id) {
            Some(Open::Pdf(p)) => Ok(p),
            Some(_) => Err(FfError::invalid("this is not a PDF")),
            None => Err(FfError::invalid("the document is not open")),
        }
    }
    fn state(p: &mut PdfDoc) -> Result<Answer> {
        let info = Inspection::Pdf(inspect::info(p.model()?)?);
        Ok(Answer::Info {
            info,
            warnings: p.warnings(),
        })
    }

    fn drawing(
        &mut self,
        id: String,
        fence: MdFence,
        files: Option<Vec<(String, std::path::PathBuf)>>,
        keep: Option<Vec<u32>>,
        to: Option<(std::path::PathBuf, MdDrawingKind)>,
    ) -> Result<MdTold> {
        if !figure::known(&fence.language) {
            return Ok(MdTold::Drawing(None));
        }
        let files = match files {
            Some(f) => f,
            None => match figure::files(&fence.language, &fence.source) {
                names if names.is_empty() => vec![],
                names => return Ok(MdTold::Files(names)),
            },
        };
        let mut read = vec![];
        for (name, path) in files {
            // Larger ones are refused by every drawing, so they are not read.
            if std::fs::metadata(&path)?.len() <= 64 << 20 {
                read.push((name, std::fs::read(path)?));
            }
        }
        let ask = figure::Ask {
            language: &fence.language,
            info: &fence.info,
            source: &fence.source,
            width: fence.width,
            height: fence.height,
            size: fence.size,
            files: &read,
        };
        if let Some((to, kind)) = to {
            let kind = match kind {
                MdDrawingKind::Svg => figure::Kind::Svg,
                MdDrawingKind::Png => figure::Kind::Png(300.0),
                MdDrawingKind::Pdf => figure::Kind::Pdf,
            };
            let made = figure::export(&ask, kind).map_err(|t| {
                FfError::invalid(format!("line {}, column {}: {}", t.line + 1, t.column + 1, t.message))
            })?;
            std::fs::write(to, made)?;
            return Ok(MdTold::Done);
        }
        let shelf = self.shelves.entry(id).or_default();
        if let Some(k) = keep {
            shelf.keep(&k);
        }
        Ok(MdTold::Drawing(Some(Box::new(shelf.show(fence.block, &ask).into()))))
    }
    fn markdown(&mut self, id: String, ask: MdAsk) -> Result<(Answer, Vec<u8>)> {
        let told = |t| Ok((Answer::Markdown(t), vec![]));
        let answer = |a| told(MdTold::Answer(Box::new(a), vec![]));
        match ask {
            MdAsk::Open { path, steps, agreed } => {
                let d = Desk::open(&std::fs::read(path)?, &steps, agreed)?;
                self.desks.insert(id, d);
                return told(MdTold::Done);
            }
            MdAsk::Close => {
                self.shelves.remove(&id);
                self.desks.remove(&id);
                return told(MdTold::Done);
            }
            MdAsk::Formula(f) => {
                let (pdf, drop) = desk::formula(&f)?;
                let mut i = Pdfium::get()?.open(pdf, None)?.render(0, 72.0)?;
                for p in i.pixels_mut() {
                    let light = p.0[..3].iter().map(|c| *c as u32).sum::<u32>() / 3;
                    p.0 = [f.colour[0], f.colour[1], f.colour[2], 255 - light as u8];
                }
                let full = (i.width(), drop.round() as u32);
                return Ok(pixels(DynamicImage::ImageRgba8(i), full, vec![]));
            }
            MdAsk::Drawing { fence, files, keep, to } => return told(self.drawing(id, fence, files, keep, to)?),
            MdAsk::Templates => return told(MdTold::Templates(templates::all())),
            MdAsk::Embedded { address, max } => return small(desk::embedded(&address)?, max),
            _ => {}
        }
        let Some(d) = self.desks.get_mut(&id) else {
            return told(MdTold::Unknown);
        };
        match ask {
            MdAsk::Agree(utf8) => {
                d.agree(utf8);
                answer(MdAnswer::Frame(Box::new(d.frame())))
            }
            MdAsk::Save(to) => {
                std::fs::write(to, d.doc().source().save()?)?;
                told(MdTold::Done)
            }
            MdAsk::Print { to, list, part } => {
                let (text, files) = d.printed(list, part)?;
                std::fs::write(to, text)?;
                told(MdTold::Files(files))
            }
            MdAsk::Compare { theirs, base } => {
                let c = d.compare(&std::fs::read(theirs)?, &std::fs::read(base)?)?;
                answer(MdAnswer::Compared(Box::new(c)))
            }
            MdAsk::Wish(w) => match w {
                MdWish::Frame => answer(MdAnswer::Frame(Box::new(d.frame()))),
                MdWish::Text => answer(MdAnswer::Text(d.text().to_owned())),
                MdWish::Look { from, count } => {
                    answer(MdAnswer::Pieces(d.look(from as usize, count.min(500) as usize)))
                }
                MdWish::Steps { steps } => {
                    let (patch, change, made) = d.steps(steps)?;
                    told(MdTold::Answer(Box::new(MdAnswer::Patch(Box::new(patch), change)), made))
                }
                MdWish::Command { at, command } => answer(MdAnswer::Change(d.command(at, &command)?)),
                MdWish::Assets => answer(MdAnswer::Assets(d.assets())),
            },
            _ => told(MdTold::Done),
        }
    }

    pub fn answer(&mut self, ask: Ask) -> (Answer, Vec<u8>) {
        self.go(ask).unwrap_or_else(|e| (Answer::Failed(e), vec![]))
    }

    fn go(&mut self, ask: Ask) -> Result<(Answer, Vec<u8>)> {
        let just = |a| Ok((a, vec![]));
        match ask {
            Ask::Tables { input, options } => {
                let b = pipeline::read(&input)?;
                let d = pipeline_open(&input, &b)?.save()?;
                just(Answer::Tables(ff_convert::tables::collect(
                    &ff_convert::layout::pages(&d)?,
                    &options,
                )))
            }
            Ask::Capabilities => just(Answer::Capabilities(Capabilities {
                pdf: Pdfium::available(),
                office: ff_convert::engines::office().is_some(),
                ocr_languages: models::ready(models::root().as_deref()),
                heic: ff_imaging::heic::ready(),
                background: components::ready(components::root().as_deref()).contains(&"background".into()),
                components: components::ready(components::root().as_deref()),
                archive_check: ff_convert::engines::verapdf().is_some(),
                encoders: vec![
                    ImageFormat::Jpeg,
                    ImageFormat::Png,
                    ImageFormat::Webp,
                    ImageFormat::Avif,
                    ImageFormat::Tiff,
                    ImageFormat::Bmp,
                    ImageFormat::Gif,
                    ImageFormat::Ico,
                ],
                ..Default::default()
            })),
            Ask::Inspect { input } => just(Answer::Info {
                info: inspect(&input)?,
                warnings: vec![],
            }),
            Ask::Thumb { input, max } => {
                let max = max.clamp(16, 1024);
                let b = pipeline::read(&input)?;
                if pipeline::is_pdf(&b) {
                    let v =
                        Pdfium::get()?.open(b, (!input.password.0.is_empty()).then_some(input.password.0.as_str()))?;
                    let (w, h) = v.size(0)?;
                    let i = v.render(0, 72.0 * max as f32 / w.max(h))?;
                    return Ok(pixels(DynamicImage::ImageRgba8(i), (w as u32, h as u32), vec![]));
                }
                small(b, max)
            }
            Ask::Open { id, input, edits, at } => {
                let b = pipeline::read(&input)?;
                if pipeline::is_pdf(&b) {
                    let mut p = PdfDoc::open(input, b, edits, at)?;
                    let a = Self::state(&mut p)?;
                    self.docs.insert(id, Open::Pdf(Box::new(p)));
                    just(a)
                } else {
                    let info = decode::inspect(&b, &input.name)?;
                    self.docs.insert(
                        id,
                        Open::Image(Box::new(ImageDoc {
                            source: b,
                            info: info.clone(),
                            proxy: None,
                            page: 0,
                            guess: None,
                            tops: vec![],
                            full: None,
                        })),
                    );
                    just(Answer::Info {
                        info: Inspection::Image(info),
                        warnings: vec![],
                    })
                }
            }
            Ask::Markdown { id, request } => self.markdown(id, request),
            Ask::Close { id } => {
                self.docs.remove(&id);
                just(Answer::Done)
            }
            Ask::Edit { id, edit } => {
                let p = self.pdf(&id)?;
                let (at, redo) = (p.at, p.edits.split_off(p.at));
                let held = p.states.clone();
                p.states.retain(|s| s.0 <= at);
                p.edits.push(edit);
                if let Err(e) = p.goto(at + 1) {
                    // A refused edit leaves everything, including redo, as it was.
                    p.edits.truncate(at);
                    p.edits.extend(redo);
                    p.states = held;
                    return Err(e);
                }
                just(Self::state(p)?)
            }
            Ask::Goto { id, at } => {
                let p = self.pdf(&id)?;
                p.goto(at)?;
                just(Self::state(p)?)
            }
            Ask::Page { id, page } => {
                let p = self.pdf(&id)?;
                let words = p.view.text(page)?.words();
                let mut c = inspect::page_content(p.model()?, page)?;
                c.words = words;
                just(Answer::Page(c))
            }
            Ask::Picture { id, page, to } => {
                let p = self.pdf(&id)?;
                let dpi = ocr::dpi(p.view.size(page)?);
                let img = DynamicImage::ImageRgba8(p.view.render(page, dpi)?).to_rgb8();
                img.save_with_format(&to, image::ImageFormat::Png)
                    .map_err(|_| FfError::damaged("picture"))?;
                just(Answer::Resolution(dpi))
            }
            Ask::Linked { id, page, blocks } => {
                just(Answer::Block(inspect::linked(self.pdf(&id)?.model()?, page, &blocks)?))
            }
            Ask::Tile {
                id,
                page,
                scale,
                x,
                y,
                w,
                h,
                draft,
                before,
            } => {
                if w == 0 || h == 0 || w > 4096 || h > 4096 || !(scale > 0.0 && scale <= 64.0) {
                    return Err(FfError::invalid("the requested view is too large"));
                }
                match self.docs.get_mut(&id) {
                    Some(Open::Pdf(p)) if before && p.at > 0 => {
                        let view = match p.before.take() {
                            Some(v) => v,
                            None => Pdfium::get()?.open(p.source.to_vec(), None)?,
                        };
                        let i = p.before.insert(view).tile(page, scale, x, y, w, h, true)?;
                        Ok(pixels(DynamicImage::ImageRgba8(i), (w, h), vec![]))
                    }
                    Some(Open::Pdf(p)) => {
                        let typed = p.draft.as_ref().filter(|_| draft).and_then(|d| {
                            let at = d.pages.iter().position(|n| *n == page)?;
                            Some((d.view.as_ref()?, at))
                        });
                        let (view, page) = match typed {
                            Some(v) => v,
                            None => (&p.view, page),
                        };
                        let i = view.tile(page, scale, x, y, w, h, true)?;
                        Ok(pixels(DynamicImage::ImageRgba8(i), (w, h), vec![]))
                    }
                    Some(Open::Image(d)) => {
                        let i = d.full()?;
                        let at = |v: u32, max: u32| ((v as f32 / scale).floor() as u32).min(max);
                        let (sx, sy) = (at(x, i.width() - 1), at(y, i.height() - 1));
                        let src = (
                            sx,
                            sy,
                            (at(x + w, i.width())).saturating_sub(sx).max(1),
                            (at(y + h, i.height())).saturating_sub(sy).max(1),
                        );
                        let t = geometry::scale(
                            i,
                            src,
                            w,
                            h,
                            if scale >= 2.0 { Filter::Nearest } else { Filter::Bicubic },
                        )?;
                        Ok(pixels(t, (w, h), vec![]))
                    }
                    None => Err(FfError::invalid("the document is not open")),
                }
            }
            Ask::Draft { id, op } => {
                let p = self.pdf(&id)?;
                match op {
                    Some(op) => just(Answer::Draft(p.type_in(&op)?)),
                    None => {
                        p.draft = None;
                        just(Answer::Done)
                    }
                }
            }
            Ask::Search { id, text, case, whole } => {
                let p = self.pdf(&id)?;
                let mut out = vec![];
                for page in 0..p.view.pages {
                    out.extend(
                        p.view
                            .text(page)?
                            .find(&text, case, whole)
                            .into_iter()
                            .map(|(areas, context)| SearchHit { page, areas, context }),
                    );
                    if out.len() > MOST_HITS {
                        return Err(FfError::invalid(format!(
                            "this occurs more than {MOST_HITS} times; search for a longer text"
                        )));
                    }
                }
                just(Answer::Hits(out))
            }
            Ask::Replacements { id, op } => {
                let mut d = self.pdf(&id)?.model()?.copy();
                just(Answer::Replacements(pipeline::find_replace(&mut d, &op)?.list))
            }
            Ask::Taken { input } => just(Answer::Names(
                metadata::taken_from(&pipeline::read(&input)?).into_iter().collect(),
            )),
            Ask::Preview { id, steps, max, extras } => match self.docs.get_mut(&id) {
                Some(Open::Image(d)) => {
                    let (i, full, w) = d.preview(&steps, max, &extras)?;
                    Ok(pixels(i, full, w))
                }
                _ => Err(FfError::invalid("this is not an image")),
            },
            Ask::FindPage { id } => match self.docs.get_mut(&id) {
                Some(Open::Image(d)) => just(Answer::Corners(ff_imaging::scan::find(d.full()?).map(|c| c.to_vec()))),
                _ => Err(FfError::invalid("this is not an image")),
            },
            Ask::FindThings { input } => {
                let mut p = decode::decode(&pipeline::read(&input)?, None)?;
                geometry::orient(&mut p)?;
                just(Answer::Outlines(
                    scan::things(p.image()).into_iter().map(|c| c.to_vec()).collect(),
                ))
            }
            Ask::Fonts => just(Answer::Names(ff_pdf::font::families())),
            Ask::FontFile { input } => just(Answer::Names(ff_pdf::font::check_file(&pipeline::read(&input)?)?)),
            Ask::Languages => just(Answer::Languages(models::languages(models::root().as_deref()))),
            Ask::AddModels { paths } => just(Answer::Added(models::add(&own_models()?, &paths, &|_, _| {})?)),
            Ask::RemoveModel { id, tier } => {
                models::remove(&own_models()?, &id, tier)?;
                just(Answer::Done)
            }
            Ask::CheckModels => just(Answer::Models(models::check(models::root().as_deref(), &|_, _| {}))),
            Ask::Components => just(Answer::Components(components::components(
                components::root().as_deref(),
            ))),
            Ask::AddComponents { paths } => just(Answer::Added(components::add(
                &own_components()?,
                &paths,
                &crate::restore::attempt,
            )?)),
            Ask::RemoveComponent { id } => {
                components::remove(&own_components()?, &id)?;
                just(Answer::Done)
            }
            Ask::CheckComponents => just(Answer::Components(components::check(
                components::root().as_deref(),
                &crate::restore::attempt,
            ))),
            Ask::Recognise {
                input,
                page,
                languages,
                profile,
                detect,
                turn,
            } => {
                let (img, dpi) = picture_of(&input, page)?;
                let o = ocr::Options::new(&languages, profile, detect);
                let mut r = ocr::read(&img, &o, turn.map(|t| t % 360), dpi)?;
                r.page = page;
                just(Answer::Recognised(r))
            }
            Ask::GuessLanguage { input, page, prefer } => {
                let (img, _) = picture_of(&input, page)?;
                just(Answer::Guess(ocr::guess(&img, &prefer, models::root())?))
            }
            Ask::Compare { left, right, options } => {
                let plain = |i: &Input| -> Result<Vec<u8>> { pipeline::open_pdf(i)?.save() };
                just(Answer::Differences(ff_pdf::compare::compare(
                    plain(&left)?,
                    plain(&right)?,
                    &options,
                )?))
            }
            Ask::ComparePictures { left, right } => {
                let open = |i: &Input| decode::decode(&pipeline::read(i)?, None);
                just(Answer::PictureDifference(ff_imaging::compare::pictures(
                    open(&left)?,
                    open(&right)?,
                )?))
            }
            Ask::Copied { input } => {
                let mut p = decode::decode(&pipeline::read(&input)?, None)?;
                p.frames.truncate(1);
                geometry::orient(&mut p)?;
                ff_imaging::metadata::to_srgb(&mut p)?;
                let i = DynamicImage::ImageRgba8(p.image().to_rgba8());
                let size = (i.width(), i.height());
                Ok(pixels(i, size, vec![]))
            }
            Ask::SplitPlan { input, rule } => {
                let mut d = pipeline::open_pdf(&input)?;
                let b = d.save()?;
                just(Answer::Parts(
                    ff_pdf::split::plan(&d, &b, &rule)?
                        .into_iter()
                        .map(|p| SplitPart {
                            label: p.label,
                            pages: p.pages,
                        })
                        .collect(),
                ))
            }
            Ask::Details { id, what } => {
                let Some(Open::Pdf(p)) = self.docs.get(&id) else {
                    return Err(FfError::invalid("the document is not open"));
                };
                just(Answer::Details(Box::new(p.details(what)?)))
            }
            Ask::Weigh { input, with } => just(Answer::Weighed(Box::new(ff_pdf::weigh::weigh(
                &pipeline::read(&input)?,
                input.key(),
                &with,
            )?))),
            Ask::Check { input, trusted } => {
                let trusted = trusted.map(|d| ff_pdf::trust::folder(&d)).unwrap_or_default();
                let b = pipeline::read(&input)?;
                just(Answer::Checked(ff_pdf::check::check_with(&b, input.key(), &trusted)?))
            }
            Ask::Certificate { input } => just(Answer::Names(ff_pdf::trust::names(&pipeline::read(&input)?)?)),
            Ask::Media { input, look } => just(Answer::Media(crate::media::look::answer(&input, &look)?)),
            Ask::Hidden { input } => just(Answer::Hidden(ff_pdf::clean::find(
                &pipeline::read(&input)?,
                input.key(),
            )?)),
            Ask::Sensitive { input, kinds, terms } => just(Answer::Sensitive(ff_pdf::redact::find(
                &pipeline::read(&input)?,
                input.key(),
                &kinds,
                &terms,
            )?)),
            Ask::SuggestFields { id, page } => just(Answer::Suggested(ff_pdf::fields::suggest(
                self.pdf(&id)?.model()?,
                page,
            )?)),
            Ask::PreviewData {
                form,
                data,
                map,
                name_by,
                sheet,
            } => just(Answer::Data(pipeline::preview_data(
                &form,
                &data,
                &map,
                name_by.as_deref(),
                sheet.as_deref(),
            )?)),
            Ask::Verify { input, needs, quality } => {
                just(Answer::Verdicts(crate::ready::verify(&input, &needs, quality)?))
            }
            Ask::RunTool {
                kind,
                inputs,
                params,
                out,
            } => just(Answer::Tool(crate::tools::run(
                &kind,
                &inputs,
                &params,
                out.as_deref(),
            )?)),
            Ask::Save { id, to } => {
                match self.docs.get_mut(&id) {
                    Some(Open::Pdf(p)) => std::fs::write(
                        &to,
                        if p.at == 0 {
                            pipeline::read(&p.input)?
                        } else {
                            p.current().to_vec()
                        },
                    )?,
                    Some(Open::Image(d)) => std::fs::write(&to, &d.source)?,
                    None => return Err(FfError::invalid("the document is not open")),
                }
                just(Answer::Done)
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_document_that_cannot_be_converted_here_says_so_when_it_is_chosen() {
        let old = [&[0xd0, 0xcf, 0x11, 0xe0, 0xa1, 0xb1, 0x1a, 0xe1][..], &[0; 504]].concat();
        for (name, instead) in [("a.doc", ".docx"), ("a.xls", ".xlsx"), ("a.ppt", ".pptx")] {
            let e = document(&old, name, false).unwrap_err();
            assert!(e.to_string().contains(instead), "{name}: {e}");
            assert!(document(&old, name, true).is_ok(), "{name}");
        }
    }
}
