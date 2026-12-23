//! What a picture or document has to be like before it is uploaded somewhere, the steps that get it there,
//! and the result of checking a finished file. Nothing here knows or contacts the place it goes to.
use crate::{
    Adjust, Anchor, AssembleItem, ColourPolicy, FfError, Filter, ImageFormat, Kind, MaskEdge, MetadataPolicy, OcrMode,
    Operation, OrientMode, PageFit, Preset, ResizeMode, Result, ScanLook, SplitBy,
};
use serde::{Deserialize, Serialize};
use ts_rs::TS;

macro_rules! choice {
    ($name:ident { $first:ident $(, $rest:ident)* }) => {
        #[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize, TS)]
        #[serde(rename_all = "kebab-case")]
        #[ts(export)]
        pub enum $name { #[default] $first $(, $rest)* }
    };
}
choice!(NeedsColour { Any, Srgb, Grey });
choice!(NeedsMetadata { Remove, KeepDate, Keep });
choice!(NeedsTurn {
    Any,
    Portrait,
    Landscape
});

/// Requirements as somebody else stated them. Empty values are not checked.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase", default, deny_unknown_fields)]
#[ts(export, optional_fields)]
pub struct Needs {
    /// `image` for one picture from each file, `pdf` for one document from all files.
    #[ts(as = "Option<_>")]
    pub kind: Kind,
    #[ts(as = "Option<_>")]
    pub format: ImageFormat,
    pub width: Option<u32>,
    pub height: Option<u32>,
    /// Longest side at most this, in pixels.
    pub longest: Option<u32>,
    /// Width to height, such as 4 to 3, when no exact size is given.
    pub ratio: Option<[f32; 2]>,
    /// How a picture of another shape is fitted.
    #[ts(as = "Option<_>")]
    pub fit: ResizeMode,
    #[ts(as = "Option<_>")]
    pub anchor: Anchor,
    /// Fills transparent and added areas.
    pub background: Option<String>,
    /// Also replaces what is behind the subject.
    #[ts(as = "Option<_>")]
    pub replace_background: bool,
    pub ppi: Option<f32>,
    pub max_bytes: Option<u64>,
    pub min_quality: Option<u8>,
    #[ts(as = "Option<_>")]
    pub colour: NeedsColour,
    #[ts(as = "Option<_>")]
    pub metadata: NeedsMetadata,
    #[ts(as = "Option<_>")]
    pub turn: NeedsTurn,
    /// Page size in points.
    pub paper: Option<[f32; 2]>,
    #[ts(as = "Option<_>")]
    pub margin: f32,
    #[ts(as = "Option<_>")]
    pub straighten: bool,
    #[ts(as = "Option<_>")]
    pub look: ScanLook,
    /// Pictures on pages keep at least this many pixels per inch.
    pub min_dpi: Option<f32>,
    pub min_pages: Option<u32>,
    pub max_pages: Option<u32>,
    /// Recognises text in these languages, so the document can be searched.
    #[ts(as = "Option<_>")]
    pub languages: Vec<String>,
    /// Several files are accepted when one is too large.
    #[ts(as = "Option<_>")]
    pub split: bool,
    /// Statements only a person can judge.
    #[ts(as = "Option<_>")]
    pub review: Vec<String>,
}
impl Default for Needs {
    fn default() -> Self {
        Self {
            kind: Kind::Image,
            format: ImageFormat::Jpeg,
            width: None,
            height: None,
            longest: None,
            ratio: None,
            fit: ResizeMode::Cover,
            anchor: Anchor::Centre,
            background: None,
            replace_background: false,
            ppi: None,
            max_bytes: None,
            min_quality: None,
            colour: NeedsColour::Any,
            metadata: NeedsMetadata::Remove,
            turn: NeedsTurn::Any,
            paper: None,
            margin: 0.0,
            straighten: false,
            look: ScanLook::Keep,
            min_dpi: None,
            min_pages: None,
            max_pages: None,
            languages: vec![],
            split: false,
            review: vec![],
        }
    }
}

/// What is known about a chosen file before any work.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase", default)]
#[ts(export, optional_fields)]
pub struct Source {
    /// Pixels as displayed; 0 when unknown.
    #[ts(as = "Option<_>")]
    pub width: u32,
    #[ts(as = "Option<_>")]
    pub height: u32,
    /// Pages of a document; 0 for a picture.
    #[ts(as = "Option<_>")]
    pub pages: u32,
    /// A part of the picture chosen by hand: left, top, width and height in pixels.
    pub crop: Option<[u32; 4]>,
    /// Quarter turns for pages, in degrees.
    #[ts(as = "Option<_>")]
    pub rotate: i32,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct Clash {
    /// The requirement to change, by its name in `Needs`.
    pub field: String,
    /// The requirements can't be met together. Otherwise this is only worth knowing.
    pub blocks: bool,
    pub message: String,
}

/// Everything a job needs.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct NeedsPlan {
    pub clashes: Vec<Clash>,
    pub steps: Vec<Operation>,
    /// Files with steps of their own, because they were cropped by hand.
    pub exceptions: Vec<Exception>,
    pub combine: bool,
}

/// One file of a batch that is treated differently.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[serde(deny_unknown_fields)]
#[ts(export)]
pub struct Exception {
    pub input: usize,
    /// Without steps the file is left out.
    #[serde(default)]
    #[ts(optional, as = "Option<_>")]
    pub steps: Vec<Operation>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "lowercase")]
#[ts(export)]
pub enum Standing {
    Passed,
    Failed,
    Review,
}
/// One requirement compared with a finished file.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct Verdict {
    pub check: String,
    pub state: Standing,
    pub wanted: String,
    pub found: String,
}

fn label(f: ImageFormat) -> &'static str {
    match f {
        ImageFormat::Jpeg => "JPG",
        ImageFormat::Png => "PNG",
        ImageFormat::Webp => "WebP",
        ImageFormat::Avif => "AVIF",
        ImageFormat::Tiff => "TIFF",
        ImageFormat::Bmp => "BMP",
        ImageFormat::Gif => "GIF",
        ImageFormat::Ico => "ICO",
    }
}
fn grey(hex: &str) -> bool {
    let h = hex.trim_start_matches('#');
    h.len() < 6 || h.is_char_boundary(2) && h.is_char_boundary(4) && h[..2] == h[2..4] && h[2..4] == h[4..6]
}

impl Needs {
    /// Everything that can be known before work starts.
    pub fn clashes(&self, sources: &[Source]) -> Vec<Clash> {
        let mut v: Vec<Clash> = vec![];
        let mut add = |field: &str, blocks: bool, message: String| {
            v.push(Clash {
                field: field.into(),
                blocks,
                message,
            })
        };
        if self.max_bytes.is_some_and(|m| m < 1000) {
            add("maxBytes", true, "No file is smaller than 1 KB. Check the unit.".into());
        }
        if self.kind == Kind::Image {
            let f = self.format;
            let largest = match f {
                ImageFormat::Webp => 16_383,
                ImageFormat::Jpeg => 65_500,
                ImageFormat::Ico => 256,
                ImageFormat::Gif => 65_535,
                _ => u32::MAX,
            };
            for (field, n) in [
                ("width", self.width),
                ("height", self.height),
                ("longest", self.longest),
            ] {
                match n {
                    Some(0) => add(field, true, "Enter 1 pixel or more.".into()),
                    Some(n) if n > largest => add(
                        field,
                        true,
                        format!(
                            "{} holds at most {largest} pixels on a side. Choose another format.",
                            label(f)
                        ),
                    ),
                    _ => {}
                }
            }
            if let (Some(l), Some(m)) = (self.longest, self.width.max(self.height)) {
                if m > l {
                    add(
                        "longest",
                        true,
                        format!("The size asks for {m} pixels, but the longest side may only have {l}."),
                    );
                }
            }
            if let Some([a, b]) = self.ratio {
                if !(a > 0.0 && b > 0.0 && a.is_finite() && b.is_finite()) {
                    add("ratio", true, "Enter two numbers above 0, such as 4 and 3.".into());
                } else if let (Some(w), Some(h)) = (self.width, self.height) {
                    if (w as f32 * b / a - h as f32).abs() > 1.0 {
                        add(
                            "ratio",
                            true,
                            format!("{w} × {h} pixels don't have the shape {a} to {b}. Remove one of them."),
                        );
                    }
                }
            }
            let shape = match (self.width, self.height, self.ratio) {
                (Some(w), Some(h), _) => Some((w as f32, h as f32)),
                (_, _, Some([a, b])) => Some((a, b)),
                _ => None,
            };
            if let Some((w, h)) = shape {
                if self.turn == NeedsTurn::Portrait && w > h || self.turn == NeedsTurn::Landscape && h > w {
                    add(
                        "turn",
                        true,
                        "The size and the orientation contradict each other.".into(),
                    );
                }
            }
            if self.min_quality.is_some() && !f.has_quality() {
                add(
                    "minQuality",
                    true,
                    format!("{} always keeps full quality. Remove the lowest quality.", label(f)),
                );
            }
            if self.min_quality.is_some_and(|q| !(1..=100).contains(&q)) {
                add("minQuality", true, "Quality goes from 1 to 100.".into());
            }
            if let Some(p) = self.ppi {
                if !(1.0..=10_000.0).contains(&p) {
                    add("ppi", true, "Enter 1 to 10000 pixels per inch.".into());
                } else if !matches!(f, ImageFormat::Jpeg | ImageFormat::Png | ImageFormat::Tiff) {
                    add(
                        "ppi",
                        true,
                        format!("{} can't store a print density. Choose JPG, PNG or TIFF.", label(f)),
                    );
                }
            }
            if self.metadata == NeedsMetadata::KeepDate
                && !matches!(f, ImageFormat::Jpeg | ImageFormat::Png | ImageFormat::Webp)
            {
                add(
                    "metadata",
                    true,
                    format!(
                        "{} files are written without a capture date. Choose JPG, PNG or WebP.",
                        label(f)
                    ),
                );
            }
            if self.replace_background && self.background.is_none() && !f.has_alpha() {
                add(
                    "background",
                    true,
                    format!("{} can't be transparent. Choose a background colour.", label(f)),
                );
            }
            if self.colour == NeedsColour::Grey && self.background.as_deref().is_some_and(|b| !grey(b)) {
                add(
                    "background",
                    true,
                    "A coloured background doesn't fit a grey picture.".into(),
                );
            }
            if self.fit == ResizeMode::Pad && self.background.is_none() && !f.has_alpha() {
                add("background", false, "Added borders become white.".into());
            }
            if let (Some(w), Some(h), Some(max)) = (self.width, self.height, self.max_bytes) {
                let px = w as u64 * h as u64;
                // BMP is not compressed, so its size is known exactly.
                if f == ImageFormat::Bmp && (w as u64 * 3).div_ceil(4) * 4 * h as u64 + 54 > max {
                    add(
                        "maxBytes",
                        true,
                        format!("A BMP of {w} × {h} pixels is always larger. Choose JPG."),
                    );
                } else if f.has_quality() && max * 25 < px {
                    add(
                        "maxBytes",
                        false,
                        format!("Very little for {w} × {h} pixels. The result may miss the limit or look poor."),
                    );
                } else if !f.has_quality() && f != ImageFormat::Bmp && max < px {
                    add(
                        "maxBytes",
                        false,
                        format!("Photos as {} seldom become this small. JPG usually does.", label(f)),
                    );
                }
            }
            if let Some((w, h)) = self.width.zip(self.height) {
                let n = sources
                    .iter()
                    .filter(|s| {
                        let (sw, sh) = s.crop.map_or((s.width, s.height), |c| (c[2], c[3]));
                        sw > 0
                            && sh > 0
                            && if self.fit == ResizeMode::Cover {
                                sw < w || sh < h
                            } else {
                                sw < w && sh < h
                            }
                    })
                    .count();
                if n > 0 {
                    add(
                        "width",
                        false,
                        match n {
                            1 if sources.len() == 1 => {
                                "The picture is smaller than this and will be enlarged, which looks softer.".into()
                            }
                            n => format!(
                                "{n} of {} pictures are smaller than this and will be enlarged, which looks softer.",
                                sources.len()
                            ),
                        },
                    );
                }
            }
            if sources.iter().any(|s| s.pages > 0) {
                add(
                    "kind",
                    true,
                    "PDFs can't become pictures here. Remove them, or use PDF to images first.".into(),
                );
            }
        } else {
            if self
                .paper
                .is_some_and(|p| !p.iter().all(|x| (3.0..=14_400.0).contains(x)))
            {
                add("paper", true, "A page can measure 1 mm to 5 m.".into());
            }
            if let Some([a, b]) = self.paper {
                if self.margin < 0.0 || self.margin * 2.0 >= a.min(b) {
                    add("margin", true, "The margins leave no room for the pages.".into());
                }
            }
            if self.min_dpi.is_some_and(|d| !(36.0..=1200.0).contains(&d)) {
                add("minDpi", true, "Enter 36 to 1200 DPI.".into());
            }
            if let (Some(a), Some(b)) = (self.min_pages, self.max_pages) {
                if a > b {
                    add("maxPages", true, "The highest page count is below the lowest.".into());
                }
            }
            let n: u32 = sources.iter().map(|s| s.pages.max(1)).sum();
            if n > 0 && self.max_pages.is_some_and(|m| n > m) {
                add(
                    "maxPages",
                    true,
                    format!("The files have {n} pages. Leave some out, or prepare two documents."),
                );
            }
            if n > 0 && self.min_pages.is_some_and(|m| n < m) {
                add("minPages", true, format!("The files have only {n} pages. Add more."));
            }
            if self.split && self.max_bytes.is_none() {
                add("split", true, "Enter the largest size of each file.".into());
            }
            if let (Some(max), Some(dpi), false) = (self.max_bytes, self.min_dpi, self.split) {
                let [a, b] = self.paper.unwrap_or([595.0, 842.0]);
                let page = (a / 72.0 * dpi) as f64 * (b / 72.0 * dpi) as f64;
                let scans = sources.iter().filter(|s| s.pages == 0).count() as f64;
                let tone = if self.look == ScanLook::BlackWhite { 0.01 } else { 0.035 };
                if scans * page * tone > max as f64 {
                    add("maxBytes", false, format!("{scans} scans at {dpi} DPI may not fit. Black and white, a lower DPI or several files would help."));
                }
            }
            if let Some(d) = self.min_dpi {
                let [a, b] = self.paper.unwrap_or([0.0, 0.0]);
                let need = (a.min(b) - 2.0 * self.margin) / 72.0 * d;
                let low = sources
                    .iter()
                    .filter(|s| s.width > 0 && (s.width.min(s.height) as f32) < need * 0.98)
                    .count();
                if low > 0 {
                    add(
                        "minDpi",
                        false,
                        format!(
                            "{low} of {} pictures have too few pixels for {d} DPI on this paper.",
                            sources.len()
                        ),
                    );
                }
            }
        }
        v.sort_by_key(|c| !c.blocks);
        v
    }

    fn picture_steps(&self, crop: Option<[u32; 4]>) -> Vec<Operation> {
        let mut v = vec![Operation::Orient { mode: OrientMode::Auto }];
        if let Some([x, y, width, height]) = crop {
            v.push(Operation::Crop { x, y, width, height });
        }
        if self.replace_background {
            v.push(Operation::RemoveBackground {
                background: self.background.clone(),
                strokes: vec![],
                edge: MaskEdge::default(),
                backdrop: None,
                wall: None,
            });
        }
        if let (Some([a, b]), None) = (self.ratio, self.width.zip(self.height)) {
            v.push(Operation::CropToRatio {
                width: a,
                height: b,
                anchor: self.anchor,
            });
        }
        let resize = |width, height, longest| Operation::Resize {
            width,
            height,
            percent: None,
            longest,
            shortest: None,
            mode: self.fit,
            anchor: self.anchor,
            focus: None,
            background: self.background.clone(),
            filter: Filter::Lanczos,
            never_upscale: longest.is_some(),
            auto_swap: false,
        };
        if self.width.is_some() || self.height.is_some() {
            v.push(resize(self.width, self.height, None));
        } else if self.longest.is_some() {
            v.push(resize(None, None, self.longest));
        }
        if self.colour == NeedsColour::Grey {
            v.push(Operation::Adjust {
                settings: Adjust {
                    grayscale: true,
                    ..Default::default()
                },
            });
        }
        if let Some(ppi) = self.ppi {
            v.push(Operation::Density { ppi });
        }
        v.push(Operation::Metadata {
            policy: match self.metadata {
                NeedsMetadata::Remove => MetadataPolicy::Strip,
                NeedsMetadata::KeepDate => MetadataPolicy::KeepDate,
                NeedsMetadata::Keep => MetadataPolicy::Preserve,
            },
            colour: if self.colour == NeedsColour::Any {
                ColourPolicy::Keep
            } else {
                ColourPolicy::Srgb
            },
        });
        v.push(Operation::Encode {
            format: self.format,
            quality: (self.max_bytes.is_none() && self.format.has_quality())
                .then_some(self.min_quality.unwrap_or(0).max(90)),
            lossless: !self.format.has_quality(),
            max_bytes: self.max_bytes,
            min_quality: self.min_quality,
            allow_resize: false,
            min_width: None,
            background: self.background.clone(),
            progressive: true,
            full_chroma: false,
        });
        v
    }
    fn document_steps(&self, sources: &[Source]) -> Vec<Operation> {
        let one = [Source::default()];
        let sources = if sources.is_empty() { &one[..] } else { sources };
        let mut v = vec![Operation::Assemble {
            items: sources
                .iter()
                .enumerate()
                .map(|(input, s)| AssembleItem {
                    input,
                    pages: "all".into(),
                    rotate: s.rotate,
                })
                .collect(),
            outline_per_source: false,
            pad_to_even: false,
            image_page: self.paper,
            image_margin: self.margin,
            straighten: self.straighten,
            look: self.look,
        }];
        if let Some([width, height]) = self.paper.filter(|_| sources.iter().any(|s| s.pages > 0)) {
            v.push(Operation::ResizePages {
                pages: "all".into(),
                width,
                height,
                fit: PageFit::Fit,
            });
        }
        if self.colour == NeedsColour::Grey {
            v.push(Operation::GrayscalePdf {});
        }
        // Hidden text goes first, because recognised text is hidden too.
        if self.metadata != NeedsMetadata::Keep {
            v.push(Operation::Sanitise { parts: None });
        }
        if !self.languages.is_empty() {
            v.push(Operation::Ocr {
                languages: self.languages.clone(),
                mode: OcrMode::default(),
                profile: Default::default(),
                detect: false,
                pages: vec![],
                reviewed: vec![],
            });
        }
        let whole = self.max_bytes.filter(|_| !self.split);
        v.push(Operation::CompressPdf {
            preset: if whole.is_some() { Preset::Screen } else { Preset::Print },
            max_bytes: whole,
            dpi: self.min_dpi,
            quality: self.min_quality,
        });
        if let Some(max_bytes) = self.max_bytes.filter(|_| self.split) {
            v.push(Operation::Split {
                rule: SplitBy::Size { max_bytes },
            });
        }
        v
    }
    pub fn plan(&self, sources: &[Source]) -> NeedsPlan {
        let pdf = self.kind == Kind::Pdf;
        NeedsPlan {
            clashes: self.clashes(sources),
            steps: if pdf {
                self.document_steps(sources)
            } else {
                self.picture_steps(None)
            },
            exceptions: sources
                .iter()
                .enumerate()
                .filter(|(_, s)| !pdf && s.crop.is_some())
                .map(|(input, s)| Exception {
                    input,
                    steps: self.picture_steps(s.crop),
                })
                .collect(),
            combine: pdf,
        }
    }
    /// The steps, or the first reason why there can't be any.
    pub fn agreed(&self, sources: &[Source]) -> Result<NeedsPlan> {
        if !matches!(self.kind, Kind::Image | Kind::Pdf) {
            return Err(FfError::invalid("choose pictures or a PDF"));
        }
        let p = self.plan(sources);
        match p.clashes.iter().find(|c| c.blocks) {
            Some(c) => Err(FfError::invalid(c.message.clone())),
            None => Ok(p),
        }
    }
}

/// A largest centred, or otherwise anchored, part with the given shape.
pub fn part(size: (u32, u32), ratio: (f32, f32), anchor: Anchor) -> Result<[u32; 4]> {
    let k = ratio.0 as f64 / ratio.1 as f64;
    if !(k.is_finite() && k > 0.0) {
        return Err(FfError::invalid("the shape needs two numbers above 0"));
    }
    let (w, h) = (size.0 as f64, size.1 as f64);
    let (cw, ch) = if w / h > k { (h * k, h) } else { (w, w / k) };
    let (cw, ch) = (
        (cw.round() as u32).clamp(1, size.0),
        (ch.round() as u32).clamp(1, size.1),
    );
    use Anchor::*;
    let (dx, dy) = (size.0 - cw, size.1 - ch);
    let x = match anchor {
        TopLeft | Left | BottomLeft => 0,
        TopRight | Right | BottomRight => dx,
        _ => dx / 2,
    };
    let y = match anchor {
        TopLeft | Top | TopRight => 0,
        BottomLeft | Bottom | BottomRight => dy,
        _ => dy / 2,
    };
    Ok([x, y, cw, ch])
}

/// "pages 3, 4 and 7", counted from 1 and shortened to ranges.
pub fn name_pages(p: &[usize]) -> String {
    let mut out: Vec<(usize, usize)> = vec![];
    for &i in p {
        match out.last_mut() {
            Some(l) if l.1 + 1 == i => l.1 = i,
            _ => out.push((i, i)),
        }
    }
    let list: Vec<String> = out
        .iter()
        .map(|(a, b)| {
            if a == b {
                format!("{}", a + 1)
            } else {
                format!("{}–{}", a + 1, b + 1)
            }
        })
        .collect();
    format!("{} {}", if p.len() == 1 { "page" } else { "pages" }, list.join(", "))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::recipe::validate_steps;

    fn blocks(n: &Needs, s: &[Source]) -> Vec<String> {
        n.clashes(s).into_iter().filter(|c| c.blocks).map(|c| c.field).collect()
    }
    #[test]
    fn contradictions_are_found_before_any_work() {
        let photo = [Source {
            width: 4000,
            height: 3000,
            ..Default::default()
        }];
        let base = Needs {
            width: Some(600),
            height: Some(600),
            max_bytes: Some(199_999),
            ..Default::default()
        };
        assert_eq!(base.clashes(&photo), []);
        let cases: Vec<(Needs, &str)> = vec![
            (
                Needs {
                    longest: Some(500),
                    ..base.clone()
                },
                "longest",
            ),
            (
                Needs {
                    ratio: Some([4.0, 3.0]),
                    ..base.clone()
                },
                "ratio",
            ),
            (
                Needs {
                    turn: NeedsTurn::Portrait,
                    height: Some(300),
                    ..base.clone()
                },
                "turn",
            ),
            (
                Needs {
                    format: ImageFormat::Png,
                    min_quality: Some(80),
                    ..base.clone()
                },
                "minQuality",
            ),
            (
                Needs {
                    format: ImageFormat::Webp,
                    ppi: Some(300.0),
                    ..base.clone()
                },
                "ppi",
            ),
            (
                Needs {
                    format: ImageFormat::Bmp,
                    ..base.clone()
                },
                "maxBytes",
            ),
            (
                Needs {
                    format: ImageFormat::Webp,
                    width: Some(20_000),
                    ..base.clone()
                },
                "width",
            ),
            (
                Needs {
                    replace_background: true,
                    ..base.clone()
                },
                "background",
            ),
            (
                Needs {
                    colour: NeedsColour::Grey,
                    background: Some("#ff0000".into()),
                    ..base.clone()
                },
                "background",
            ),
            (
                Needs {
                    format: ImageFormat::Bmp,
                    max_bytes: None,
                    metadata: NeedsMetadata::KeepDate,
                    ..base.clone()
                },
                "metadata",
            ),
            (
                Needs {
                    max_bytes: Some(200),
                    ..base.clone()
                },
                "maxBytes",
            ),
        ];
        for (n, field) in cases {
            assert!(
                blocks(&n, &photo).contains(&field.to_owned()),
                "{field}: {:?}",
                n.clashes(&photo)
            );
            assert!(n.agreed(&photo).is_err());
        }
        let small = [Source {
            width: 300,
            height: 300,
            ..Default::default()
        }];
        assert!(blocks(&base, &small).is_empty());
        assert!(base.clashes(&small)[0].message.contains("enlarged"));

        let pdf = Needs {
            kind: Kind::Pdf,
            max_pages: Some(10),
            ..Default::default()
        };
        assert_eq!(blocks(&pdf, &vec![Source::default(); 12]), ["maxPages"]);
        assert_eq!(blocks(&Needs { split: true, ..pdf }, &[Source::default()]), ["split"]);
    }
    #[test]
    fn plans_follow_the_rules_for_steps() {
        let s = vec![
            Source {
                crop: Some([1, 2, 3, 3]),
                ..Default::default()
            },
            Source::default(),
        ];
        let n = Needs {
            ratio: Some([1.0, 1.0]),
            ppi: Some(300.0),
            colour: NeedsColour::Grey,
            ..Default::default()
        };
        let p = n.plan(&s);
        assert_eq!(validate_steps(Kind::Image, &p.steps), Ok(Kind::Image));
        assert_eq!((p.exceptions.len(), p.exceptions[0].input, p.combine), (1, 0, false));
        assert_eq!(
            p.exceptions[0].steps[1],
            Operation::Crop {
                x: 1,
                y: 2,
                width: 3,
                height: 3
            }
        );
        let n = Needs {
            kind: Kind::Pdf,
            paper: Some([595.0, 842.0]),
            languages: vec!["eng".into()],
            max_bytes: Some(4_000_000),
            split: true,
            ..Default::default()
        };
        let p = n.plan(&[
            Source::default(),
            Source {
                pages: 3,
                ..Default::default()
            },
        ]);
        assert!(
            p.combine && validate_steps(Kind::Image, &p.steps).is_ok(),
            "{:?}",
            p.steps
        );
        let at = |f: &str| p.steps.iter().position(|s| s.name() == f).unwrap();
        assert!(at("sanitise") < at("ocr") && at("ocr") < at("compress-pdf") && at("resize-pages") == 1);
    }
    #[test]
    fn a_part_keeps_to_its_shape_and_side() {
        assert_eq!(
            part((4000, 3000), (1.0, 1.0), Anchor::Centre).unwrap(),
            [500, 0, 3000, 3000]
        );
        assert_eq!(
            part((4000, 3000), (1.0, 1.0), Anchor::TopLeft).unwrap(),
            [0, 0, 3000, 3000]
        );
        assert_eq!(
            part((3000, 4000), (4.0, 3.0), Anchor::Bottom).unwrap(),
            [0, 1750, 3000, 2250]
        );
        assert_eq!(name_pages(&[0, 1, 2, 6]), "pages 1–3, 7");
        assert!(part((10, 10), (0.0, 1.0), Anchor::Centre).is_err());
    }
}
