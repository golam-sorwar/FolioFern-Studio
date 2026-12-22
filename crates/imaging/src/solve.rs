//! Finds the best measured file within the caller's constraints.
use crate::{
    codec::{self, Settings},
    decode, geometry, metadata, Encoded, Picture,
};
use ff_core::{FfError, Filter, ImageFormat, MetadataPolicy, Operation, OutputFacts, Result};
use image::DynamicImage;
use rayon::prelude::*;

const DEFAULT_QUALITY: u8 = 82;

/// Decoded pixels are identical, including animation timing.
fn same_pixels(a: &[u8], b: &[u8]) -> bool {
    let (Ok(a), Ok(b)) = (decode::decode(a, None), decode::decode(b, None)) else {
        return false;
    };
    a.frames.len() == b.frames.len()
        && a.frames.iter().zip(&b.frames).all(|(x, y)| {
            x.delay_ms == y.delay_ms
                && match (&x.image, &y.image) {
                    (DynamicImage::ImageRgba8(p), DynamicImage::ImageRgba8(q)) => p == q,
                    (DynamicImage::ImageRgba16(p), DynamicImage::ImageRgba16(q)) => p == q,
                    (p, q) => p.to_rgba16() == q.to_rgba16(),
                }
        })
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
    let stem_policy = pic.policy == MetadataPolicy::Preserve;
    // The supplied file already holds exactly what is wanted, apart from details that may have to go.
    let as_supplied = !pic.touched
        && same_format
        && pic.ppi == metadata::ppi(original, pic.exif.as_deref())
        && !matches!(pic.source_format.as_str(), "avif");

    // Unmodified pixels: work on the original file so nothing is re-encoded lossily.
    if *lossless && !pic.touched && same_format {
        let mut best = lossless_same(&pic, original, f)?;
        if best.len() >= original.len() && stem_policy {
            best = original.to_vec();
        }
        if !same_pixels(&best, original) {
            return Err(FfError::verify("the optimised pixels differ from the original"));
        }
        let unchanged = best == original;
        return finish(pic, best, f, None, *max_bytes, unchanged);
    }
    if *lossless && matches!(f, ImageFormat::Jpeg | ImageFormat::Avif) {
        return Err(FfError::invalid(
            "this format cannot store edited pixels without loss; choose PNG or WebP",
        ));
    }
    // An untouched file already inside the limit is the best possible answer.
    if let Some(max) = max_bytes {
        if as_supplied && pic.orientation == 1 && stem_policy && original.len() as u64 <= *max {
            return finish(pic, original.to_vec(), f, None, Some(*max), true);
        }
    }
    // A lossy file is not saved with loss again when repacking the same pixels does the job.
    let repacked = if as_supplied && pic.orientation == 1 && f.has_quality() {
        lossless_same(&pic, original, f)
            .ok()
            .filter(|b| same_pixels(b, original))
    } else {
        None
    };
    if let (Some(max), Some(b)) = (max_bytes, &repacked) {
        if b.len() as u64 <= *max {
            let unchanged = b == original;
            return finish(pic, b.clone(), f, None, Some(*max), unchanged);
        }
    }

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
    if matches!(pic.image(), DynamicImage::ImageRgba16(_)) && !matches!(f, ImageFormat::Png | ImageFormat::Tiff) {
        pic.warn("depth-reduced", "16-bit colour was reduced to 8-bit");
    }
    if pic.icc.is_some() && !matches!(f, ImageFormat::Jpeg | ImageFormat::Png | ImageFormat::Webp) {
        metadata::to_srgb(&mut pic)?;
    }
    let m = metadata::plan(&pic);
    if pic.policy == MetadataPolicy::Preserve
        && pic.exif.is_some()
        && !matches!(f, ImageFormat::Jpeg | ImageFormat::Png | ImageFormat::Webp)
    {
        pic.warn("metadata-dropped", "this format is written without camera details");
    }
    let run = |p: &Picture, quality: u8| -> Result<Vec<u8>> {
        if cancelled() {
            return Err(FfError::Cancelled);
        }
        let s = Settings {
            quality,
            lossless: set.lossless,
            progressive: set.progressive,
            full_chroma: set.full_chroma,
            background: set.background,
        };
        metadata::embed(codec::encode(p, f, &s)?, f, &m, false)
    };

    let Some(max) = *max_bytes else {
        let bytes = run(&pic, set.quality)?;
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
    let top = if lossy { quality.unwrap_or(95).max(floor) } else { 100 };
    let (full_w, full_h) = pic.size();
    let mut cur = pic.clone();
    let mut smallest = (u64::MAX, full_w, full_h, 100);
    for _ in 0..24 {
        let (best, (least, at)) = if lossy {
            search(&cur, floor, top, max, &run)?
        } else {
            let b = run(&cur, 100)?;
            let n = b.len() as u64;
            ((n <= max).then_some((100, b)), (n, 100))
        };
        if least < smallest.0 {
            smallest = (least, cur.size().0, cur.size().1, at);
        }
        if let Some((q, b)) = best {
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
        let nw = ((cw as f64 * k) as u32).max(min_width.unwrap_or(64).min(full_w));
        if nw >= cw {
            break;
        }
        let nh = ((nw as f64 * full_h as f64 / full_w as f64).round() as u32).max(1);
        cur = pic.clone();
        cur.map(|i| geometry::scale(i, (0, 0, full_w, full_h), nw, nh, Filter::Lanczos))?;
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

type Run<'a> = dyn Fn(&Picture, u8) -> Result<Vec<u8>> + Sync + 'a;
/// The best file that fits, and the size and quality of the smallest one made.
type Best = (Option<(u8, Vec<u8>)>, (u64, u8));
/// Three probes per round. Size is not assumed monotonic, so neighbours of the winner are checked too.
fn search(pic: &Picture, lo: u8, hi: u8, max: u64, run: &Run) -> Result<Best> {
    let mut best: Option<(u8, Vec<u8>)> = None;
    let mut least = (u64::MAX, lo);
    let mut tried = vec![];
    let mut probe = |qs: Vec<u8>, best: &mut Option<(u8, Vec<u8>)>| -> Result<()> {
        let qs: Vec<u8> = qs.into_iter().filter(|q| !tried.contains(q)).collect();
        tried.extend(&qs);
        for (q, b) in qs
            .par_iter()
            .map(|&q| run(pic, q).map(|b| (q, b)))
            .collect::<Result<Vec<_>>>()?
        {
            least = least.min((b.len() as u64, q));
            if b.len() as u64 <= max && best.as_ref().is_none_or(|x| x.0 < q) {
                *best = Some((q, b));
            }
        }
        Ok(())
    };
    probe(vec![lo, hi], &mut best)?;
    let (mut a, mut b) = (lo, hi);
    if best.as_ref().is_some_and(|x| x.0 < hi) || best.is_none() && hi > lo {
        if best.is_none() {
            probe(
                vec![lo.saturating_add(1).min(hi), lo.saturating_add(2).min(hi)],
                &mut best,
            )?;
        } else {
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

fn lossless_same(pic: &Picture, original: &[u8], f: ImageFormat) -> Result<Vec<u8>> {
    let keep = pic.policy == MetadataPolicy::Preserve;
    let m = metadata::plan(pic);
    let core = match f {
        ImageFormat::Jpeg => crate::jpeg::optimise(original)?,
        ImageFormat::Png => codec::png_optimise(original)?,
        ImageFormat::Webp
            if original.windows(4).take(64).any(|w| w == b"VP8L") || original.windows(4).any(|w| w == b"VP8L") =>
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
    pic: Picture,
    bytes: Vec<u8>,
    f: ImageFormat,
    quality: Option<u8>,
    max: Option<u64>,
    unchanged: bool,
) -> Result<Encoded> {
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
    Ok(Encoded {
        bytes,
        ext: f.ext(),
        facts: OutputFacts {
            bytes: n,
            width: Some(w),
            height: Some(h),
            pages: None,
            quality,
            unchanged,
            warnings: pic.warnings,
            taken: None,
        },
    })
}
