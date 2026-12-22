//! Local recognition with Tesseract, written back as an invisible, correctly placed text layer.
use crate::{engines, models};
use ff_core::{
    languages::find, pages::parse_set, Area, FfError, LanguageGuess, OcrChoice, OcrFormat, OcrMode, OcrPage,
    OcrProfile, OcrWord, RankedLanguage, Result,
};
use ff_pdf::{
    edit::{apply, Patch},
    geom::PageGeo,
    layer::{Layer, Run},
    render::union,
    walk, Doc, Pdfium,
};
use image::{DynamicImage, GrayImage};
use std::{
    collections::{BTreeMap, BTreeSet},
    path::{Path, PathBuf},
    time::Duration,
};
use unicode_script::{Script, UnicodeScript};

const DPI: f32 = 300.0;
/// Longest side of a page picture; larger sheets are read a little coarser.
const LONGEST: f32 = 12_000.0;
/// Words marked below this are shown for review. The mark is the engine's own, not a probability.
pub const UNSURE: f32 = 60.0;
const LIMIT: Duration = Duration::from_secs(300);

/// How to recognise, apart from the picture itself.
#[derive(Debug, Clone, Default)]
pub struct Options {
    /// In order of importance.
    pub languages: Vec<String>,
    pub profile: OcrProfile,
    /// Finds the direction and writing system of each page first.
    pub detect: bool,
    /// Folder of the models that were added in the application.
    pub models: Option<PathBuf>,
}
impl Options {
    pub fn new(languages: &[String], profile: OcrProfile, detect: bool) -> Self {
        Self {
            languages: languages.to_vec(),
            profile,
            detect,
            models: models::root(),
        }
    }
}

/// Resolution for a page of this size.
pub fn dpi(size: (f32, f32)) -> f32 {
    DPI.min(LONGEST * 72.0 / size.0.max(size.1).max(1.0))
}

// ---- the engine ----

fn write(img: &GrayImage, dir: &Path) -> Result<PathBuf> {
    let f = dir.join("page.png");
    img.save(&f).map_err(|_| FfError::damaged("picture"))?;
    Ok(f)
}
/// One run of the engine with exactly the chosen languages.
fn run(img: &GrayImage, languages: &[String], o: &Options, dpi: f32, kind: OcrFormat) -> Result<Vec<u8>> {
    let exe = engines::tesseract().ok_or(FfError::PackMissing { pack: "ocr".into() })?;
    let t = tempfile::Builder::new().prefix("oc").tempdir()?;
    let m = models::choose(o.models.as_deref(), languages, o.profile, t.path())?;
    let f = write(img, t.path())?;
    let (l, d) = (m.ids.join("+"), (dpi.round() as u32).to_string());
    let make = match kind {
        OcrFormat::Hocr => "tessedit_create_hocr=1",
        OcrFormat::Tsv => "tessedit_create_tsv=1",
        _ => "tessedit_create_txt=1",
    };
    let args: Vec<&std::ffi::OsStr> = vec![
        f.as_os_str(),
        "stdout".as_ref(),
        "--tessdata-dir".as_ref(),
        m.dir.as_os_str(),
        "-l".as_ref(),
        l.as_ref(),
        "--oem".as_ref(),
        m.engine.as_ref(),
        "--dpi".as_ref(),
        d.as_ref(),
        "--psm".as_ref(),
        "3".as_ref(),
        "-c".as_ref(),
        make.as_ref(),
    ];
    let r = engines::ask(&exe, &args, t.path(), LIMIT)?;
    // The engine carries on without a language it cannot load, which nobody would notice.
    if let Some(id) = m.ids.iter().find(|i| {
        r.notes
            .lines()
            .any(|n| n.starts_with("Failed loading language") && n.contains(&format!("'{i}'")))
    }) {
        return Err(FfError::PackMissing {
            pack: format!("ocr-{id}"),
        });
    }
    if !r.ok {
        return Err(FfError::damaged("the picture could not be recognised"));
    }
    // hOCR names the private working file; only its last part means anything to a reader.
    Ok(if kind == OcrFormat::Hocr {
        String::from_utf8_lossy(&r.out)
            .replace(&*f.to_string_lossy(), "page")
            .into_bytes()
    } else {
        r.out
    })
}

/// Clockwise degrees that bring the picture upright, and its writing system. Uncertain answers are left out.
fn orientation(img: &GrayImage, o: &Options) -> Option<(u16, String)> {
    let exe = engines::tesseract()?;
    let t = tempfile::Builder::new().prefix("od").tempdir().ok()?;
    let dir = models::helper(o.models.as_deref(), "osd", t.path())?;
    let f = write(img, t.path()).ok()?;
    let args: [&std::ffi::OsStr; 8] = [
        f.as_os_str(),
        "stdout".as_ref(),
        "--tessdata-dir".as_ref(),
        dir.as_os_str(),
        "-l".as_ref(),
        "osd".as_ref(),
        "--psm".as_ref(),
        "0".as_ref(),
    ];
    let r = engines::ask(&exe, &args, t.path(), LIMIT).ok().filter(|r| r.ok)?;
    let s = String::from_utf8_lossy(&r.out).into_owned();
    let get = |k: &str| {
        s.lines()
            .find_map(|l| l.strip_prefix(k))
            .map(|v| v.trim().to_owned())
            .unwrap_or_default()
    };
    let sure = |k: &str, least: f32| get(k).parse::<f32>().is_ok_and(|v| v >= least);
    let turn = if sure("Orientation confidence:", 2.0) {
        get("Rotate:").parse().unwrap_or(0) % 360
    } else {
        0
    };
    let script = if sure("Script confidence:", 1.0) {
        get("Script:")
    } else {
        String::new()
    };
    let script = match script.as_str() {
        "HanS" | "HanT" | "Han" => "Han".into(),
        "Katakana" | "Hiragana" => "Japanese".into(),
        "Vietnamese" => "Latin".into(),
        s => s.replace('_', " "),
    };
    Some((turn, script))
}

fn turned(img: GrayImage, turn: u16) -> GrayImage {
    match turn {
        90 => image::imageops::rotate90(&img),
        180 => image::imageops::rotate180(&img),
        270 => image::imageops::rotate270(&img),
        _ => img,
    }
}
/// Undoes [`turned`] for a box, given the size of the turned picture.
fn back(a: &Area, turn: u16, w: f32, h: f32) -> Area {
    let (x, y, bw, bh) = (a.x, a.y, a.w, a.h);
    match turn {
        90 => Area {
            x: y,
            y: w - x - bw,
            w: bh,
            h: bw,
        },
        180 => Area {
            x: w - x - bw,
            y: h - y - bh,
            w: bw,
            h: bh,
        },
        270 => Area {
            x: h - y - bh,
            y: x,
            w: bh,
            h: bw,
        },
        _ => *a,
    }
}

/// Languages that fit the detected writing system come first. None is dropped: a page can mix scripts.
fn ordered(languages: &[String], script: &str) -> Vec<String> {
    let mut v = languages.to_vec();
    if !script.is_empty() {
        v.sort_by_key(|l| find(l).is_none_or(|m| m.script != script));
    }
    v
}

/// Written without spaces between words.
fn unspaced(c: char) -> bool {
    use Script::*;
    matches!(
        c.script(),
        Han | Hiragana | Katakana | Bopomofo | Thai | Lao | Khmer | Myanmar | Tibetan
    ) || matches!(c, '\u{3000}'..='\u{303F}' | '\u{FF00}'..='\u{FFEF}' | 'ー')
}
fn right_to_left(text: &str) -> bool {
    use Script::*;
    text.chars()
        .any(|c| matches!(c.script(), Arabic | Hebrew | Syriac | Thaana | Nko) && c.is_alphabetic())
}

fn numbers(title: &str, key: &str) -> Vec<f32> {
    title
        .split(';')
        .map(str::trim)
        .find_map(|p| p.strip_prefix(key))
        .map(|v| v.split_whitespace().filter_map(|n| n.parse().ok()).collect())
        .unwrap_or_default()
}
/// Words of an hOCR report, in reading order. Boxes are in pixels of the picture.
fn words(hocr: &[u8], tall_script: bool) -> Result<(Vec<OcrWord>, bool)> {
    let bad = || FfError::damaged("the recognition report could not be read");
    let s = std::str::from_utf8(hocr).map_err(|_| bad())?;
    let x = roxmltree::Document::parse_with_options(
        s,
        roxmltree::ParsingOptions {
            allow_dtd: true,
            ..Default::default()
        },
    )
    .map_err(|_| bad())?;
    let class = |n: &roxmltree::Node, c: &str| n.attribute("class") == Some(c);
    let area = |n: &roxmltree::Node| {
        let b = numbers(n.attribute("title").unwrap_or(""), "bbox ");
        (b.len() == 4).then(|| Area {
            x: b[0],
            y: b[1],
            w: b[2] - b[0],
            h: b[3] - b[1],
        })
    };
    let (mut out, mut line, mut block, mut upright, mut tall) = (vec![], 0, 0, 0, 0);
    for par in x.descendants().filter(|n| class(n, "ocr_par")) {
        block += 1;
        for l in par
            .children()
            .filter(|n| matches!(n.attribute("class"), Some(c) if c.starts_with("ocr_")))
        {
            line += 1;
            let mut row: Vec<OcrWord> = l
                .descendants()
                .filter(|n| class(n, "ocrx_word"))
                .filter_map(|n| {
                    let text: String = n.descendants().filter_map(|t| t.is_text().then(|| t.text())?).collect();
                    let text = text.trim().to_owned();
                    let area = area(&n).filter(|a| a.w > 0.0 && a.h > 0.0)?;
                    let sure = numbers(n.attribute("title").unwrap_or(""), "x_wconf ");
                    (!text.is_empty()).then(|| OcrWord {
                        text,
                        area,
                        confidence: sure.first().copied().unwrap_or(0.0),
                        line,
                        block,
                        space: true,
                    })
                })
                .collect();
            let Some(whole) = area(&l) else { continue };
            let down = tall_script && whole.h > whole.w * 1.3;
            if down {
                tall += 1
            } else {
                upright += 1
            }
            for i in 1..row.len() {
                let (a, b) = (&row[i - 1], &row[i]);
                let near = if down {
                    b.area.y - a.area.bottom() < whole.w * 0.6
                } else {
                    b.area.x - a.area.right() < whole.h * 0.35
                };
                let joined =
                    a.text.chars().next_back().is_some_and(unspaced) && b.text.chars().next().is_some_and(unspaced);
                row[i - 1].space = !(near && joined);
            }
            // Words of a level line share its height, so selecting text gives even bars.
            let mut high: Vec<f32> = row.iter().map(|w| w.area.h).collect();
            high.sort_by(f32::total_cmp);
            if !down && high.get(high.len() / 2).is_some_and(|m| whole.h < m * 1.6) {
                for w in &mut row {
                    (w.area.y, w.area.h) = (whole.y, whole.h);
                }
            }
            out.extend(row);
        }
    }
    Ok((out, tall > upright))
}

/// Recognises a picture. Boxes are in units of `unit` pixels each, relative to the picture as it is given.
pub fn read(img: &DynamicImage, o: &Options, turn: Option<u16>, dpi: f32) -> Result<OcrPage> {
    let gray = img.to_luma8();
    let seen = if o.detect { orientation(&gray, o) } else { None };
    let turn = turn.or(seen.as_ref().map(|s| s.0)).unwrap_or(0);
    let script = seen.map(|s| s.1).unwrap_or_default();
    let languages = ordered(&o.languages, &script);
    let gray = turned(gray, turn);
    let (w, h) = (gray.width() as f32, gray.height() as f32);
    let r = run(&gray, &languages, o, dpi, OcrFormat::Hocr)?;
    let (mut words, vertical) = words(&r, languages.iter().any(|l| l.ends_with("_vert")))?;
    let k = 72.0 / dpi;
    for w1 in &mut words {
        let a = back(&w1.area, turn, w, h);
        w1.area = Area {
            x: a.x * k,
            y: a.y * k,
            w: a.w * k,
            h: a.h * k,
        };
    }
    Ok(OcrPage {
        page: 0,
        width: img.width() as f32 * k,
        height: img.height() as f32 * k,
        turn,
        script,
        languages,
        vertical,
        words,
    })
}

/// The engine's own plain text, hOCR or TSV of a picture.
pub fn report(img: &DynamicImage, o: &Options, kind: OcrFormat) -> Result<Vec<u8>> {
    let gray = img.to_luma8();
    let (turn, script) = if o.detect { orientation(&gray, o) } else { None }.unwrap_or_default();
    run(&turned(gray, turn), &ordered(&o.languages, &script), o, DPI, kind)
}

/// Direction, writing system and the installed languages that read a sample of the page best.
pub fn guess(img: &DynamicImage, prefer: &[String], models_at: Option<PathBuf>) -> Result<LanguageGuess> {
    let gray = img.to_luma8();
    let mut o = Options {
        models: models_at,
        ..Default::default()
    };
    let (turn, script) = orientation(&gray, &o).unwrap_or_default();
    let gray = turned(gray, turn);
    // The language cannot be told from the writing system, so each candidate reads the same sample.
    let fits = |id: &String| {
        find(id).is_some_and(|m| {
            m.kind == ff_core::ModelKind::Language
                && !m.vertical
                && (script.is_empty() || m.script == script || script == "Han" && m.script == "Japanese")
        })
    };
    let ready = models::ready(o.models.as_deref());
    let mut ids: Vec<String> = prefer
        .iter()
        .filter(|p| ready.contains(p) && fits(p))
        .cloned()
        .collect();
    for r in ready.into_iter().filter(fits) {
        if !ids.contains(&r) {
            ids.push(r);
        }
    }
    ids.truncate(8);
    let (w, h) = gray.dimensions();
    let part = image::imageops::crop_imm(&gray, w / 20, h / 10, w - w / 10, (h / 3).max(1)).to_image();
    let mut ranked = vec![];
    for id in ids {
        o.languages = vec![id.clone()];
        let r = run(&part, &o.languages, &o, DPI, OcrFormat::Hocr)?;
        let (v, _) = words(&r, false)?;
        let n: usize = v.iter().map(|w| w.text.chars().count()).sum();
        let sum: f32 = v.iter().map(|w| w.confidence * w.text.chars().count() as f32).sum();
        ranked.push(RankedLanguage {
            id,
            score: if n == 0 { 0.0 } else { sum / n as f32 },
        });
    }
    ranked.sort_by(|a, b| b.score.total_cmp(&a.score));
    Ok(LanguageGuess { turn, script, ranked })
}

/// Text of a page with line breaks, in the order it is read.
pub fn plain(p: &OcrPage) -> String {
    let mut s = String::new();
    for (i, w) in p.words.iter().enumerate() {
        s += &w.text;
        match p.words.get(i + 1) {
            Some(n) if n.block != w.block => s += "\n\n",
            Some(n) if n.line != w.line => s.push('\n'),
            Some(_) if w.space => s.push(' '),
            Some(_) => {}
            None => s.push('\n'),
        }
    }
    s
}

// ---- the text layer ----

/// What happened to the words of a document.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Tally {
    pub pages: usize,
    pub recognised: usize,
    /// Written, and found again by an independent reader.
    pub embedded: usize,
    /// Already on the page as real text.
    pub duplicate: usize,
    pub uncertain: usize,
    /// Could not be written, by writing system.
    pub omitted: BTreeMap<String, usize>,
}
impl Tally {
    fn omit(&mut self, text: &str) {
        let s = text
            .chars()
            .map(|c| c.script())
            .find(|s| !matches!(s, Script::Common | Script::Inherited | Script::Unknown))
            .map_or("other signs", |s| s.full_name());
        *self.omitted.entry(s.replace('_', " ")).or_default() += 1;
    }
    fn say(&self, doc: &mut Doc) {
        let mut s = format!(
            "{} words on {} pages, {} uncertain",
            self.recognised, self.pages, self.uncertain
        );
        if self.duplicate > 0 {
            s += &format!(", {} already present as text", self.duplicate);
        }
        doc.warn("recognised", s);
        if !self.omitted.is_empty() {
            let n: usize = self.omitted.values().sum();
            let l: Vec<_> = self.omitted.iter().map(|(s, n)| format!("{s} ({n})")).collect();
            doc.warn("ocr-omitted", format!("{n} words could not be added: {}", l.join(", ")));
        }
    }
}

/// Text and pictures of a page that matter for recognition, in display points.
struct Seen {
    visible: Vec<Area>,
    hidden: Vec<(Area, usize)>,
    pictures: Vec<Area>,
}
fn center(a: &Area) -> (f32, f32) {
    (a.x + a.w / 2.0, a.y + a.h / 2.0)
}
fn holds(a: &Area, p: (f32, f32)) -> bool {
    p.0 >= a.x && p.0 <= a.right() && p.1 >= a.y && p.1 <= a.bottom()
}
fn shared(a: &Area, b: &Area) -> f32 {
    let (w, h) = (
        a.right().min(b.right()) - a.x.max(b.x),
        a.bottom().min(b.bottom()) - a.y.max(b.y),
    );
    w.max(0.0) * h.max(0.0)
}
fn grown(a: &Area, by: f32) -> Area {
    Area {
        x: a.x - by,
        y: a.y - by,
        w: a.w + 2.0 * by,
        h: a.h + 2.0 * by,
    }
}

fn look(c: &walk::Contents, g: &PageGeo) -> Seen {
    let (w, h) = g.size();
    let page = Area {
        x: 0.0,
        y: 0.0,
        w: w as f32,
        h: h as f32,
    };
    let (mut visible, mut hidden) = (vec![], vec![]);
    for (i, s) in c.shows.iter().enumerate() {
        let to =
            |a: f64, b: f64| g.user_to_area(s.matrix.bounds([a, s.rise - 0.22 * s.size, b, s.rise + 0.93 * s.size]));
        if s.mode == 3 {
            if let (Some(a), Some(b)) = (s.glyphs.first(), s.glyphs.last()) {
                hidden.push((to(a.x, b.x + b.advance), i));
            }
        } else {
            let letters = s.glyphs.iter().filter(|g| !g.text.trim().is_empty());
            visible.extend(letters.map(|g| to(g.x, g.x + g.advance)));
        }
    }
    visible.retain(|a| shared(a, &page) > 0.0);
    // A scan is often cut into strips, so pictures that touch count as one.
    let mut pictures: Vec<Area> = c
        .pictures
        .iter()
        .map(|p| g.user_to_area(p.bounds()))
        .filter(|a| shared(a, &page) > 0.0)
        .collect();
    let mut i = 0;
    while i < pictures.len() {
        let near = grown(&pictures[i], 1.5);
        match (i + 1..pictures.len()).find(|k| shared(&near, &pictures[*k]) > 0.0) {
            Some(k) => {
                let other = pictures.swap_remove(k);
                pictures[i] = union(&pictures[i], &other);
                i = 0;
            }
            None => i += 1,
        }
    }
    // Icons and rules hold no text worth reading.
    pictures.retain(|a| a.w >= 24.0 && a.h >= 9.0 && a.w * a.h >= page.w * page.h * 0.004);
    Seen {
        visible,
        hidden,
        pictures,
    }
}
impl Seen {
    /// The parts of a page that still need recognition. None means the whole page.
    fn missing(&self, mode: OcrMode) -> Vec<Option<Area>> {
        let known = |a: &Area| self.hidden.iter().any(|h| holds(&grown(a, 2.0), center(&h.0)));
        if self.visible.is_empty() && self.pictures.len() <= 1 {
            // Drawn letters without any text or picture still belong to a page that nobody can search.
            return if mode == OcrMode::Missing && !self.hidden.is_empty() {
                vec![]
            } else {
                vec![None]
            };
        }
        self.pictures
            .iter()
            .filter(|p| mode == OcrMode::Replace || !known(p))
            .map(|p| Some(*p))
            .collect()
    }
    /// Real text of about the same size already stands here.
    fn covers(&self, a: &Area) -> bool {
        let part: f32 = self
            .visible
            .iter()
            .filter(|v| {
                let (small, large) = (a.h.min(a.w), v.h.max(v.w));
                large < small * 3.0 && v.h > a.h * 0.4
            })
            .map(|v| shared(v, a))
            .sum();
        part > 0.0 && part >= a.w * a.h * 0.4
    }
}

/// Words that follow each other without a space become one run, so readers do not see a gap.
fn runs(p: &OcrPage, words: &[OcrWord]) -> Vec<Run> {
    let turn = ((360 - p.turn % 360) + if p.vertical { 90 } else { 0 }) % 360;
    let mut out: Vec<(u32, Run)> = vec![];
    for w in words {
        let rtl = right_to_left(&w.text);
        match out.last_mut() {
            Some((l, r)) if *l == w.line && !r.space && r.rtl == rtl => {
                r.text += &w.text;
                r.area = union(&r.area, &w.area);
                r.space = w.space;
            }
            _ => out.push((
                w.line,
                Run {
                    text: w.text.clone(),
                    area: w.area,
                    rtl,
                    turn,
                    space: w.space,
                },
            )),
        }
    }
    out.into_iter().map(|r| r.1).collect()
}

fn bare(s: &str) -> String {
    s.chars()
        .filter(|c| !c.is_whitespace() && !c.is_control() && *c != '\u{FFFE}')
        .collect()
}

/// Adds searchable text wherever a page shows words that nothing can search yet.
/// Real text stays as it is, and what it already says is not added again.
pub fn searchable(
    doc: &mut Doc,
    source: &[u8],
    o: &Options,
    mode: OcrMode,
    choices: &[OcrChoice],
    reviewed: &[OcrPage],
    progress: &dyn Fn(usize, usize),
) -> Result<Tally> {
    let view = Pdfium::get()?.open(source.to_vec(), None)?;
    let ids = doc.page_ids();
    let choices = choices
        .iter()
        .map(|c| Ok((parse_set(&c.pages, ids.len())?.into_iter().collect::<BTreeSet<_>>(), c)))
        .collect::<Result<Vec<_>>>()?;
    let (mut t, mut layer, mut written) = (Tally::default(), Layer::default(), vec![]);
    let mut unmatched = BTreeSet::new();
    for (i, id) in ids.iter().enumerate() {
        progress(i, ids.len());
        let c = walk::walk(doc, *id)?;
        let geo = doc.geo(*id)?;
        let seen = look(&c, &geo);
        let read_before = reviewed.iter().find(|r| r.page == i);
        let mode = if read_before.is_some() { OcrMode::Replace } else { mode };
        let parts = seen.missing(mode);
        if parts.is_empty() && read_before.is_none() {
            continue;
        }
        let page = match read_before {
            Some(p) => p.clone(),
            None => {
                let mut o = o.clone();
                let mut turn = None;
                for (_, c) in choices.iter().filter(|(set, _)| set.contains(&i)) {
                    if !c.languages.is_empty() {
                        o.languages.clone_from(&c.languages);
                    }
                    turn = c.turn.or(turn);
                }
                let dpi = dpi(view.size(i)?);
                let mut img = DynamicImage::ImageRgba8(view.render(i, dpi)?).to_luma8();
                keep_only(&mut img, &parts, dpi / 72.0);
                read(&DynamicImage::ImageLuma8(img), &o, turn, dpi)?
            }
        };
        t.pages += 1;
        if !page.script.is_empty()
            && !page
                .languages
                .iter()
                .any(|l| find(l).is_none_or(|m| m.script == page.script || page.script == "Common"))
        {
            unmatched.insert(page.script.clone());
        }
        let found = page.words.len();
        t.recognised += found;
        t.uncertain += page.words.iter().filter(|w| w.confidence < UNSURE).count();
        // The old layer goes only once there is something to take its place.
        let (gone, stays): (Vec<_>, Vec<_>) = seen.hidden.iter().partition(|(a, _)| {
            parts
                .iter()
                .any(|p| p.is_none_or(|p| holds(&grown(&p, 2.0), center(a))))
        });
        if !gone.is_empty() && found > 0 {
            let patches = gone.iter().map(|(_, n)| Patch::show(&c.shows[*n], vec![])).collect();
            apply(doc, *id, patches)?;
        }
        let fresh: Vec<OcrWord> = page
            .words
            .iter()
            .filter(|w| !seen.covers(&w.area) && !stays.iter().any(|(a, _)| holds(a, center(&w.area))))
            .cloned()
            .collect();
        t.duplicate += found - fresh.len();
        for w in fresh.iter().filter(|w| bare(&w.text).is_empty()) {
            t.omit(&w.text);
        }
        let runs = runs(&page, &fresh);
        let ok = layer.add(doc, *id, &runs)?;
        let mut kept = vec![];
        for (r, ok) in runs.into_iter().zip(ok) {
            if ok {
                kept.push(r);
            } else if !bare(&r.text).is_empty() {
                t.omit(&r.text);
            }
        }
        written.push((i, kept, fresh));
    }
    layer.finish(doc)?;
    if t.pages == 0 {
        doc.warn("no-scanned-pages", "every page already contains text");
        return Ok(t);
    }
    // Another reader must find what was written before it counts.
    let again = Pdfium::get()?.open(doc.copy().save_quickly()?, None)?;
    for (i, runs, words) in written {
        let text = bare(&again.text(i)?.plain());
        let lost: Vec<_> = runs.iter().filter(|r| !text.contains(&bare(&r.text))).collect();
        lost.iter().for_each(|r| t.omit(&r.text));
        t.embedded += words
            .iter()
            .filter(|w| {
                runs.iter().any(|r| holds(&grown(&r.area, 0.1), center(&w.area)))
                    && !lost.iter().any(|r| holds(&r.area, center(&w.area)))
            })
            .count();
    }
    t.say(doc);
    for s in unmatched {
        doc.warn(
            "ocr-script",
            format!("some pages look like {s} writing, which none of the chosen languages covers"),
        );
    }
    Ok(t)
}

/// Whitens everything outside the given parts, so only they are read.
fn keep_only(img: &mut GrayImage, parts: &[Option<Area>], k: f32) {
    if parts.iter().any(Option::is_none) {
        return;
    }
    let boxes: Vec<[f32; 4]> = parts
        .iter()
        .flatten()
        .map(|a| [a.x * k - 1.0, a.y * k - 1.0, a.right() * k + 1.0, a.bottom() * k + 1.0])
        .collect();
    for (x, y, p) in img.enumerate_pixels_mut() {
        let (x, y) = (x as f32, y as f32);
        if !boxes.iter().any(|b| x >= b[0] && x <= b[2] && y >= b[1] && y <= b[3]) {
            p.0 = [255];
        }
    }
}
