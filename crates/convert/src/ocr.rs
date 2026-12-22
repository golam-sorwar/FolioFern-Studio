//! Local recognition with Tesseract, written back as an invisible, correctly placed text layer.
use crate::engines;
use ff_core::{Area, FfError, OcrFormat, OcrMode, Result, Word};
use ff_pdf::{
    draw::Canvas,
    font::{Fonts, Style},
    geom::Matrix,
    walk, Doc, Pdfium,
};
use std::time::Duration;

const DPI: f32 = 300.0;
pub struct Recognised {
    pub word: Word,
    pub confidence: f32,
}

/// Runs recognition over one image and returns the engine's own report.
pub fn report(img: &image::DynamicImage, langs: &[String], format: OcrFormat) -> Result<Vec<u8>> {
    let exe = engines::tesseract().ok_or(FfError::PackMissing { pack: "ocr".into() })?;
    let have = engines::ocr_languages();
    if langs.is_empty() {
        return Err(FfError::invalid("choose at least one language"));
    }
    if let Some(l) = langs.iter().find(|l| !have.contains(l)) {
        return Err(FfError::PackMissing {
            pack: format!("ocr-{l}"),
        });
    }
    let t = tempfile::Builder::new().prefix("oc").tempdir()?;
    let f = t.path().join("page.png");
    img.to_luma8().save(&f).map_err(|_| FfError::damaged("picture"))?;
    let l = langs.join("+");
    let kind = match format {
        OcrFormat::Text => "txt",
        OcrFormat::Hocr => "hocr",
        OcrFormat::Tsv => "tsv",
    };
    let args: Vec<&std::ffi::OsStr> = vec![
        f.as_os_str(),
        "stdout".as_ref(),
        "-l".as_ref(),
        l.as_ref(),
        "--dpi".as_ref(),
        "300".as_ref(),
        "--psm".as_ref(),
        "3".as_ref(),
        kind.as_ref(),
    ];
    let out = engines::run(&exe, &args, t.path(), Duration::from_secs(180))?;
    // hOCR names the private working file; only its last part means anything to a reader.
    Ok(if format == OcrFormat::Hocr {
        String::from_utf8_lossy(&out)
            .replace(&*f.to_string_lossy(), "page")
            .into_bytes()
    } else {
        out
    })
}

/// Recognises an image; boxes are in pixels.
pub fn recognise(img: &image::DynamicImage, langs: &[String]) -> Result<Vec<Recognised>> {
    let tsv = report(img, langs, OcrFormat::Tsv)?;
    let (mut out, mut line, mut key) = (vec![], 0, String::new());
    for r in String::from_utf8_lossy(&tsv).lines().skip(1) {
        let c: Vec<&str> = r.split('\t').collect();
        if c.len() < 12 || c[0] != "5" || c[11].trim().is_empty() {
            continue;
        }
        let k = c[1..5].join(".");
        if k != key {
            line += 1;
            key = k;
        }
        let n = |i: usize| c[i].parse::<f32>().unwrap_or(0.0);
        out.push(Recognised {
            word: Word {
                text: c[11].trim().to_owned(),
                area: Area {
                    x: n(6),
                    y: n(7),
                    w: n(8),
                    h: n(9),
                },
                line,
            },
            confidence: n(10),
        });
    }
    Ok(out)
}

/// Adds searchable text to scanned pages. Pages with real text are left alone.
pub fn searchable(
    doc: &mut Doc,
    source: &[u8],
    langs: &[String],
    mode: OcrMode,
    progress: &dyn Fn(usize, usize),
) -> Result<()> {
    let view = Pdfium::get()?.open(source.to_vec(), None)?;
    let ids = doc.page_ids();
    let (mut done, mut low, mut words, mut fonts) = (0, 0, 0, Fonts::default());
    for (i, id) in ids.iter().enumerate() {
        progress(i, ids.len());
        let c = walk::walk(doc, *id)?;
        let hidden = c.shows.iter().any(|s| s.mode == 3 && !s.glyphs.is_empty());
        let visible = c
            .shows
            .iter()
            .any(|s| s.mode != 3 && s.glyphs.iter().any(|g| !g.text.trim().is_empty()));
        if visible || hidden && mode == OcrMode::Missing {
            continue;
        }
        if hidden {
            remove_hidden(doc, *id)?;
        }
        let img = image::DynamicImage::ImageRgba8(view.render(i, DPI)?);
        let k = 72.0 / DPI;
        let h = view.size(i)?.1;
        let mut cv = Canvas {
            ops: "3 Tr\n".into(),
            ..Default::default()
        };
        for r in recognise(&img, langs)? {
            words += 1;
            if r.confidence < 60.0 {
                low += 1;
            }
            let a = r.word.area;
            let size = (a.h * k * 1.05).max(2.0) as f64;
            // Characters outside the bundled faces are skipped rather than mis-encoded.
            let Ok(w) = fonts.width(&r.word.text, Style::default()) else {
                continue;
            };
            if w <= 0.0 {
                continue;
            }
            let m = Matrix::scale((a.w * k) as f64 / (w * size), 1.0).then(Matrix::translate(
                (a.x * k) as f64,
                (h - a.bottom() * k) as f64 + size * 0.12,
            ));
            cv.line(
                doc,
                &mut fonts,
                &(r.word.text + " "),
                Style::default(),
                size,
                "0 0 0",
                m,
            )?;
        }
        cv.place(doc, *id, false)?;
        done += 1;
    }
    fonts.finish(doc)?;
    if done == 0 {
        doc.warn("no-scanned-pages", "every page already contains text");
    } else {
        doc.warn("recognised", format!("{words} words on {done} pages, {low} uncertain"));
    }
    Ok(())
}

/// Deletes an earlier invisible layer so words are not duplicated.
fn remove_hidden(doc: &mut Doc, page: lopdf::ObjectId) -> Result<()> {
    loop {
        let c = walk::walk(doc, page)?;
        let Some(s) = c.shows.iter().find(|s| s.mode == 3 && !s.glyphs.is_empty()) else {
            return Ok(());
        };
        // Remove every hidden operator in this stream at once.
        ff_pdf::edit::edit_at(doc, page, &s.path.clone(), &mut |ops, _, _| {
            let mut mode = 0;
            let mut stack = vec![];
            for o in ops.iter_mut() {
                match o.operator.as_str() {
                    "q" => stack.push(mode),
                    "Q" => mode = stack.pop().unwrap_or(0),
                    "Tr" => mode = o.operands.first().and_then(|x| x.as_i64().ok()).unwrap_or(0),
                    "Tj" | "TJ" | "'" | "\"" if mode == 3 => {
                        o.operator = "Tj".into();
                        o.operands = vec![lopdf::Object::string_literal("")];
                    }
                    _ => {}
                }
            }
            Ok(())
        })?;
        let again = walk::walk(doc, page)?;
        if again
            .shows
            .iter()
            .filter(|s| s.mode == 3 && !s.glyphs.is_empty())
            .count()
            >= c.shows.iter().filter(|s| s.mode == 3 && !s.glyphs.is_empty()).count()
        {
            return Err(FfError::edit("the old recognition layer could not be removed"));
        }
    }
}
