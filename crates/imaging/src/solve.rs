//! Finds the best measured file within the caller's constraints.
use crate::{
    codec::{self, Settings},
    compare, decode, geometry, metadata, Encoded, Picture,
};
use ff_core::{FfError, Filter, ImageFormat, MetadataPolicy, Operation, OutputFacts, Result};
use rayon::prelude::*;

const DEFAULT_QUALITY: u8 = 82;

/// Decoded pixels are identical, including animation timing.
fn same_pixels(a: &Picture, b: &[u8]) -> bool {
    let Ok(b) = decode::decode(b, None) else {
        return false;
    };
    // The same numbers with another meaning would be other colours.
    a.hdr == b.hdr
        && a.frames.len() == b.frames.len()
        && a.frames.iter().zip(&b.frames).all(|(x, y)| x.delay_ms == y.delay_ms)
        && compare::same(a, &b)
}

pub fn encode(pic: Picture, original: &[u8], op: &Operation, cancelled: &(dyn Fn() -> bool + Sync)) -> Result<Encoded> {
    let mut e = best(pic, original, op, cancelled)?;
    e.facts.taken = metadata::taken_from(original);
    Ok(e)
}

fn best(mut pic: Picture, original: &[u8], op: &Operation, cancelled: &(dyn Fn() -> bool + Sync)) -> Result<Encoded> {
    let Operation::Encode {
        format,
        quality,
        lossless,
        max_bytes,
        min_quality,
        allow_resize,
        min_width,
        background,
        progressive,
        full_chroma,
    } = op
    else {
        return Err(FfError::invalid("not an encode step"));
    };
    if cancelled() {
        return Err(FfError::Cancelled);
    }
    let f = *format;
    let q = |v: Option<u8>, d: u8| -> Result<u8> {
        match v {
            None => Ok(d),
            Some(v @ 1..=100) => Ok(v),
            _ => Err(FfError::invalid("quality must be 1 to 100")),
        }
    };
    let (want, floor) = (q(*quality, DEFAULT_QUALITY)?, q(*min_quality, 40)?);
    if *max_bytes == Some(0) {
        return Err(FfError::invalid("the size limit must be at least 1 byte"));
    }
    let set = Settings {
        quality: want,
        lossless: *lossless || max_bytes.is_some() && !f.has_quality(),
        progressive: *progressive,
        full_chroma: *full_chroma,
        background: codec::background(background.as_deref())?,
    };
    let label = match f {
        ImageFormat::Jpeg => "jpeg",
        ImageFormat::Avif => "avif",
        o => o.ext(),
    };
    let same_format = pic.source_format == label;
    let original_pixels = !pic.touched && same_format;
    // Density is an edit even though no pixel changed. The original size shortcut
    // must not discard it, or bypass a privacy policy.
    let preserve = pic.policy == MetadataPolicy::Preserve;
    let density_changed = original_pixels && pic.ppi != metadata::ppi(original, pic.exif.as_deref());
    if original_pixels && preserve && !density_changed && max_bytes.is_some_and(|max| original.len() as u64 <= max) {
        return finish(pic, original.to_vec(), f, None, *max_bytes, true);
    }
    // JPEG coefficient optimisation and metadata-only rewriting can hit the target
    // without an additional generation of quantisation or losing EXIF orientation.
    let try_exact =
        *lossless || max_bytes.is_some() && matches!(f, ImageFormat::Jpeg | ImageFormat::Png | ImageFormat::Webp);
    if original_pixels && try_exact {
        let mut best = lossless_same(&pic, original, f, density_changed)?;
        if best.len() >= original.len() && preserve && !density_changed {
            best = original.to_vec();
        }
        let unchanged = best == original;
        let fits = max_bytes.is_none_or(|max| best.len() as u64 <= max);
        if unchanged || same_pixels(&pic, &best) {
            if fits || *lossless && !*allow_resize {
                return finish(pic, best, f, None, *max_bytes, unchanged);
            }
        } else if *lossless {
            return Err(FfError::verify("the optimised pixels differ from the original"));
        }
    }
    if *lossless && matches!(f, ImageFormat::Jpeg | ImageFormat::Avif) {
        return Err(FfError::invalid(
            "this format cannot store edited pixels without loss; choose PNG or WebP",
        ));
    }
    if *lossless && pic.frames.len() > 1 && !matches!(f, ImageFormat::Gif | ImageFormat::Png | ImageFormat::Webp) {
        return Err(FfError::invalid("choose APNG or WebP to keep every animation frame"));
    }
    // A lossy file is not saved with loss again when repacking the same pixels does the job. A size limit has
    // tried that above, and AVIF can't be repacked.
    let repacked = if max_bytes.is_none()
        && original_pixels
        && !density_changed
        && pic.orientation == 1
        && matches!(f, ImageFormat::Jpeg | ImageFormat::Webp)
    {
        lossless_same(&pic, original, f, false)
            .ok()
            .filter(|b| same_pixels(&pic, b))
    } else {
        None
    };

    geometry::orient(&mut pic)?;
    if pic.frames.len() > 1 && !matches!(f, ImageFormat::Gif | ImageFormat::Png | ImageFormat::Webp) {
        let n = pic.frames.len();
        pic.warn("first-frame-only", format!("{n} frames; this format stores one"));
        pic.frames.truncate(1);
    }
    if !f.has_alpha() && pic.has_alpha() {
        pic.warn(
            "alpha-flattened",
            "transparent areas were filled with the background colour",
        );
    }
    codec::limits(&mut pic, f);
    let moving = pic.frames.len() > 1;
    if pic.hdr.is_some() && !(f == ImageFormat::Avif || f == ImageFormat::Png && !moving) {
        crate::hdr::to_screen(&mut pic)?;
    }
    if let Some(icc) = pic.icc.as_deref().filter(|i| !metadata::is_srgb(i)) {
        let kept = match f {
            ImageFormat::Jpeg | ImageFormat::Png | ImageFormat::Webp | ImageFormat::Tiff => true,
            ImageFormat::Avif => metadata::numbered(icc).is_some(),
            _ => false,
        };
        if !kept {
            pic.warn("colours-converted", "the colours were converted to sRGB");
            metadata::to_srgb(&mut pic)?;
        }
    }
    if pic.ppi != metadata::ppi(original, pic.exif.as_deref()) && !matches!(f, ImageFormat::Jpeg | ImageFormat::Png) {
        pic.warn("density-dropped", "this format is written without a print resolution");
    }
    let m = metadata::plan(&pic);
    if pic.policy == MetadataPolicy::Preserve
        && pic.exif.is_some()
        && !matches!(
            f,
            ImageFormat::Jpeg | ImageFormat::Png | ImageFormat::Webp | ImageFormat::Avif
        )
    {
        pic.warn("metadata-dropped", "this format is written without camera details");
    }
    if f == ImageFormat::Webp && max_bytes.is_some() && !*lossless && is_graphic(&pic) {
        // Lossless WebP often beats even very low lossy qualities for line art,
        // limited palettes, text and screenshots. Test the actual bytes first.
        let exact = Settings { lossless: true, ..set };
        let bytes = metadata::embed(codec::encode(&pic, f, &exact)?, f, &m, false)?;
        if max_bytes.is_some_and(|max| bytes.len() as u64 <= max) && same_pixels(&pic, &bytes) {
            return finish(pic, bytes, f, None, *max_bytes, false);
        }
    }
    let make = |p: &Picture, quality: u8, full_chroma: bool| -> Result<Vec<u8>> {
        if cancelled() {
            return Err(FfError::Cancelled);
        }
        let s = Settings {
            quality,
            lossless: set.lossless,
            progressive: set.progressive,
            full_chroma,
            background: set.background,
        };
        metadata::embed(codec::encode(p, f, &s)?, f, &m, false)
    };
    let run = |p: &Picture, quality: u8| make(p, quality, set.full_chroma);

    let Some(max) = *max_bytes else {
        let bytes = run(&pic, set.quality)?;
        if *lossless {
            verify_exact(&pic, &bytes)?;
        }
        if let Some(b) = repacked.filter(|b| b.len() <= bytes.len()) {
            pic.warn("already-small", "no smaller version was found");
            let unchanged = b == original;
            return finish(pic, b, f, None, None, unchanged);
        }
        return finish(
            pic,
            bytes,
            f,
            (f.has_quality() && !*lossless).then_some(want),
            None,
            false,
        );
    };
    let lossy = f.has_quality() && !*lossless;
    let top = if lossy { quality.unwrap_or(100).max(floor) } else { 100 };
    let (full_w, full_h) = pic.size();
    let mut scaled = None;
    let mut smallest = (u64::MAX, full_w, full_h, 100);
    loop {
        let cur = scaled.as_ref().unwrap_or(&pic);
        let (best, (least, at)) = if lossy {
            search(cur, floor, top, max, &run)?
        } else {
            let b = run(cur, 100)?;
            let n = b.len() as u64;
            ((n <= max).then_some((100, b)), (n, 100))
        };
        if least < smallest.0 {
            smallest = (least, cur.size().0, cur.size().1, at);
        }
        if let Some((mut q, mut b)) = best {
            let mut cur = scaled.unwrap_or(pic);
            // Lower quality with every colour can look closer to the picture than higher quality with half of them,
            // for example with coloured writing. Both are measured where that takes little time.
            let (w, h) = cur.size();
            if f == ImageFormat::Jpeg
                && lossy
                && !set.full_chroma
                && q < codec::FULL_CHROMA
                && w as u64 * h as u64 <= 4_000_000
                && !cur.has_alpha()
            {
                let full = |p: &Picture, quality: u8| make(p, quality, true);
                if let (Some((q2, b2)), _) = search(&cur, floor, q, max, &full)? {
                    let loss =
                        |b: &[u8]| Ok::<_, FfError>(compare::pictures(cur.clone(), decode::decode(b, None)?)?.mean);
                    if loss(&b2)? < loss(&b)? * 0.9 {
                        (q, b) = (q2, b2);
                    }
                }
            }
            if *lossless {
                verify_exact(&cur, &b)?;
            }
            if cur.size() != (full_w, full_h) {
                cur.warn(
                    "dimensions-reduced",
                    format!("{full_w} × {full_h} became {} × {}", cur.size().0, cur.size().1),
                );
            }
            return finish(cur, b, f, lossy.then_some(q), Some(max), false);
        }
        if !*allow_resize {
            break;
        }
        // Next geometry, always taken from the full-resolution pixels.
        let (cw, _) = cur.size();
        let k = ((max as f64 / least as f64).sqrt() * 0.97).clamp(0.3, 0.95);
        let nw = ((cw as f64 * k) as u32).max(min_width.unwrap_or(64).clamp(1, full_w));
        if nw >= cw {
            break;
        }
        let nh = ((nw as f64 * full_h as f64 / full_w as f64).round() as u32).max(1);
        if cancelled() {
            return Err(FfError::Cancelled);
        }
        drop(scaled.take());
        let frames = pic
            .frames
            .iter()
            .map(|frame| {
                Ok(crate::Frame {
                    image: geometry::scale(&frame.image, (0, 0, full_w, full_h), nw, nh, Filter::Lanczos)?,
                    delay_ms: frame.delay_ms,
                })
            })
            .collect::<Result<Vec<_>>>()?;
        scaled = Some(Picture {
            frames,
            touched: true,
            warnings: pic.warnings.clone(),
            icc: pic.icc.clone(),
            hdr: pic.hdr,
            exif: pic.exif.clone(),
            source_format: pic.source_format.clone(),
            orientation: pic.orientation,
            plays: pic.plays,
            ppi: pic.ppi,
            policy: pic.policy,
        });
    }
    Err(FfError::SizeUnreachable {
        max_bytes: max,
        smallest_bytes: smallest.0,
        width: smallest.1,
        height: smallest.2,
        quality: lossy.then_some(smallest.3),
        dpi: None,
    })
}

fn verify_exact(pic: &Picture, bytes: &[u8]) -> Result<()> {
    if !same_pixels(pic, bytes) {
        return Err(FfError::invalid(
            "this output would change pixels or frame timing in lossless mode; try PNG",
        ));
    }
    Ok(())
}

fn is_graphic(pic: &Picture) -> bool {
    let Some(img) = pic.image().as_rgba8() else {
        return false;
    };
    let mut colours = std::collections::HashSet::new();
    let step = (img.as_raw().len() / 4 / 4096).max(1);
    // Odd strides avoid sampling only one column of a power-of-two image.
    img.pixels().step_by(step | 1).all(|p| {
        colours.insert(p.0);
        colours.len() <= 256
    })
}

type Run<'a> = dyn Fn(&Picture, u8) -> Result<Vec<u8>> + Sync + 'a;
/// The best file that fits, and the size and quality of the smallest one made.
type Best = (Option<(u8, Vec<u8>)>, (u64, u8));
/// Three probes per round. Size is not assumed monotonic, so neighbours of the winner are checked too.
fn search(pic: &Picture, lo: u8, hi: u8, max: u64, run: &Run) -> Result<Best> {
    let mut best: Option<(u8, Vec<u8>)> = None;
    let mut least = (u64::MAX, lo);
    let mut tried = vec![];
    let mut probe = |qs: Vec<u8>, best: &mut Option<(u8, Vec<u8>)>| -> Result<()> {
        let mut qs: Vec<u8> = qs.into_iter().filter(|q| !tried.contains(q)).collect();
        qs.dedup();
        tried.extend(&qs);
        let mut measure = |q: u8, b: Vec<u8>| {
            least = least.min((b.len() as u64, q));
            if b.len() as u64 <= max && best.as_ref().is_none_or(|x| x.0 < q) {
                *best = Some((q, b));
            }
        };
        // Do not multiply full-image codec scratch space on large photographs.
        if pic.frames.len() > 1 || pic.image().as_bytes().len() > 16 * 1024 * 1024 {
            for q in qs {
                measure(q, run(pic, q)?);
            }
        } else {
            for (q, b) in qs
                .par_iter()
                .map(|&q| run(pic, q).map(|b| (q, b)))
                .collect::<Result<Vec<_>>>()?
            {
                measure(q, b);
            }
        }
        Ok(())
    };
    probe(vec![hi], &mut best)?;
    if best.is_none() && hi > lo {
        probe(vec![lo], &mut best)?;
        if best.is_none() {
            probe(vec![(lo + 1).min(hi), (lo + 2).min(hi)], &mut best)?;
        }
        if let Some((winner, _)) = &best {
            let (mut a, mut b) = (*winner, hi);
            while b - a > 1 {
                let s = (b - a) as u16;
                let mut qs: Vec<u8> = (1..4)
                    .map(|i| a + (s * i / 4) as u8)
                    .filter(|q| *q > a && *q < b)
                    .collect();
                qs.dedup();
                probe(qs.clone(), &mut best)?;
                let won = best.as_ref().map_or(lo, |x| x.0);
                b = qs.iter().copied().find(|q| *q > won).unwrap_or(b);
                a = won;
            }
            let q = a;
            probe(
                (1..=3).map(|d| q.saturating_add(d)).filter(|q| *q < hi).collect(),
                &mut best,
            )?;
        }
    }
    Ok((best, least))
}

fn lossless_same(pic: &Picture, original: &[u8], f: ImageFormat, density_changed: bool) -> Result<Vec<u8>> {
    let keep = pic.policy == MetadataPolicy::Preserve;
    let m = metadata::plan(pic);
    let core = match f {
        ImageFormat::Jpeg => crate::jpeg::optimise(original)?,
        ImageFormat::Png => codec::png_optimise(original)?,
        ImageFormat::Webp
            if (!keep
                || pic.exif.is_none()
                    && pic.icc.is_none()
                    && !metadata::riff_chunks(original).any(|(id, _)| id == b"XMP "))
                && metadata::riff_chunks(original).any(|(id, _)| id == b"VP8L") =>
        {
            codec::encode(
                pic,
                f,
                &Settings {
                    quality: 100,
                    lossless: true,
                    progressive: true,
                    full_chroma: true,
                    background: [255; 4],
                },
            )?
        }
        _ => original.to_vec(),
    };
    let core = if core.len() < original.len() {
        core
    } else {
        original.to_vec()
    };
    if density_changed {
        return metadata::embed(core, f, &m, keep);
    }
    if keep && f == ImageFormat::Jpeg {
        // The transcoder drops application segments; carry the original ones over verbatim.
        let e = |_| FfError::damaged("JPEG structure");
        let src = img_parts::jpeg::Jpeg::from_bytes(original.to_vec().into()).map_err(e)?;
        let mut out = img_parts::jpeg::Jpeg::from_bytes(core.into()).map_err(e)?;
        let meta = |m: u8| (0xE0..=0xEF).contains(&m) || m == 0xFE;
        out.segments_mut().retain(|s| !meta(s.marker()));
        let kept: Vec<_> = src.segments().iter().filter(|s| meta(s.marker())).cloned().collect();
        out.segments_mut().splice(0..0, kept);
        return Ok(out.encoder().bytes().to_vec());
    }
    if keep {
        return Ok(core);
    }
    metadata::embed(core, f, &m, false)
}

/// Reopens the exact bytes before accepting them.
fn finish(
    mut pic: Picture,
    bytes: Vec<u8>,
    f: ImageFormat,
    quality: Option<u8>,
    max: Option<u64>,
    unchanged: bool,
) -> Result<Encoded> {
    if unchanged {
        pic.warnings.retain(|w| w.code != "gain-map-dropped");
    }
    let info = decode::inspect(&bytes, "")?;
    let (mut w, mut h) = pic.size();
    if pic.orientation >= 5 {
        std::mem::swap(&mut w, &mut h);
    }
    if f != ImageFormat::Ico && (info.width, info.height) != (w, h) {
        return Err(FfError::verify("the saved dimensions differ from the request"));
    }
    if pic.policy != MetadataPolicy::Preserve
        && (info.has_gps || info.metadata.iter().any(|m| m != "EXIF" || pic.orientation == 1))
    {
        return Err(FfError::verify("personal metadata is still present"));
    }
    let n = bytes.len() as u64;
    if let Some(max) = max.filter(|m| n > *m) {
        return Err(FfError::SizeUnreachable {
            max_bytes: max,
            smallest_bytes: n,
            width: w,
            height: h,
            quality,
            dpi: None,
        });
    }
    let (fact_w, fact_h) = if f == ImageFormat::Ico {
        (info.width, info.height)
    } else {
        (w, h)
    };
    Ok(Encoded {
        bytes,
        ext: f.ext(),
        facts: OutputFacts {
            bytes: n,
            width: Some(fact_w),
            height: Some(fact_h),
            pages: None,
            quality,
            unchanged,
            warnings: pic.warnings,
            taken: None,
        },
    })
}
