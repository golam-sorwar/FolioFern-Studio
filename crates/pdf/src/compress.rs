//! Size reduction: structure first, then pictures at their real placed resolution.
use crate::{
    doc::{name, num, Doc},
    images, inspect, walk, Pdfium,
};
use ff_core::{FfError, Filter, Preset, Result, Warning};
use image::DynamicImage;
use lopdf::{content::Operation, Dictionary, Object, ObjectId, Stream};
use rayon::prelude::*;
use std::collections::{HashMap, HashSet};

/// Merges byte-identical streams and compresses anything stored plainly.
fn compact(doc: &mut Doc) {
    use std::hash::{Hash, Hasher};
    let mut seen: HashMap<u64, ObjectId> = HashMap::new();
    let mut swap: HashMap<ObjectId, ObjectId> = HashMap::new();
    let ids: Vec<ObjectId> = doc
        .d
        .objects
        .iter()
        .filter(|(_, o)| matches!(o, Object::Stream(_)))
        .map(|(i, _)| *i)
        .collect();
    for id in ids {
        if let Ok(Object::Stream(s)) = doc.d.get_object_mut(id) {
            if !s.dict.has(b"Filter") && s.content.len() > 64 && !s.dict.has_type(b"Metadata") {
                s.allows_compression = true;
                let _ = s.compress();
            }
        }
        let Ok(Object::Stream(s)) = doc.d.get_object(id) else {
            continue;
        };
        let mut h = std::collections::hash_map::DefaultHasher::new();
        s.content.hash(&mut h);
        format!("{:?}", s.dict).hash(&mut h);
        match seen.get(&h.finish()) {
            Some(first) if matches!(doc.d.get_object(*first), Ok(Object::Stream(o)) if o.content == s.content && o.dict == s.dict) =>
            {
                swap.insert(id, *first);
            }
            _ => {
                seen.insert(h.finish(), id);
            }
        }
    }
    if swap.is_empty() {
        return;
    }
    fn fix(o: &mut Object, m: &HashMap<ObjectId, ObjectId>) {
        match o {
            Object::Reference(r) => {
                if let Some(n) = m.get(r) {
                    *r = *n;
                }
            }
            Object::Array(a) => a.iter_mut().for_each(|o| fix(o, m)),
            Object::Dictionary(d) => d.iter_mut().for_each(|(_, o)| fix(o, m)),
            Object::Stream(s) => s.dict.iter_mut().for_each(|(_, o)| fix(o, m)),
            _ => {}
        }
    }
    doc.d.objects.values_mut().for_each(|o| fix(o, &swap));
}

/// Resolution and JPEG quality for the pictures of a document.
#[derive(Debug, Clone, Copy, PartialEq)]
struct Look {
    dpi: f64,
    q: u8,
}
const fn look(dpi: f64, q: u8) -> Look {
    Look { dpi, q }
}
/// What a profile saves pictures with, and the lowest it may use to meet a size limit.
fn profile(p: Preset) -> Option<(Look, Look)> {
    Some(match p {
        Preset::Lossless => return None,
        Preset::High => (look(300.0, 92), look(200.0, 80)),
        Preset::Print => (look(300.0, 85), look(200.0, 70)),
        Preset::Scan => (look(200.0, 75), look(150.0, 50)),
        Preset::Screen => (look(150.0, 75), look(72.0, 30)),
        Preset::Email => (look(120.0, 65), look(72.0, 30)),
        Preset::Smallest => (look(96.0, 55), look(72.0, 30)),
    })
}
/// From clear to small. A search for a limit tries these first, then the values in between.
const STEPS: [Look; 9] = [
    look(400.0, 92),
    look(300.0, 85),
    look(220.0, 80),
    look(150.0, 75),
    look(150.0, 60),
    look(120.0, 55),
    look(96.0, 50),
    look(72.0, 45),
    look(72.0, 30),
];
/// Pictures of text stay readable unless a lower value was asked for.
const TEXT: Look = look(150.0, 45);

#[derive(Debug, Clone, Copy, PartialEq)]
enum Content {
    Photo,
    /// Dark marks on plain paper: scans, forms, small print.
    Text,
    /// Few exact colours: logos, barcodes, diagrams. Never stored with loss.
    Drawing,
}

struct Picture {
    id: ObjectId,
    /// Exact samples in their smallest known form; what a lossy version must beat.
    plain: Stream,
    /// The stream as found. Every lossy version is made from it, never from another lossy one.
    source: Stream,
    /// Pixels per inch at the largest place it is used.
    dpi: f64,
    /// Points across at that place.
    wide: f64,
    content: Content,
    /// Quality the source was saved with, when it already is a JPEG.
    was: Option<u8>,
    pixels: u64,
}

/// Largest placed size of every picture, in points.
fn placements(doc: &Doc) -> Result<HashMap<ObjectId, (f64, f64)>> {
    let mut m: HashMap<ObjectId, (f64, f64)> = HashMap::new();
    for p in doc.page_ids() {
        let unit = doc
            .dict(p)?
            .get(b"UserUnit")
            .ok()
            .and_then(num)
            .filter(|u| *u > 0.0)
            .unwrap_or(1.0);
        for i in walk::walk(doc, p)?.pictures {
            let (Some(id), a) = (i.id, i.matrix.0) else { continue };
            let (w, h) = (a[0].hypot(a[1]) * unit, a[2].hypot(a[3]) * unit);
            let e = m.entry(id).or_insert((0.0, 0.0));
            *e = (e.0.max(w), e.1.max(h));
        }
    }
    Ok(m)
}

/// Plain paper with dark marks, or a handful of exact colours, or neither. Grain in a grey scan also gives few
/// colours, but unlike a drawing it doesn't pack well, so `exact` also needs a small lossless form.
fn classify(img: &DynamicImage, exact: bool) -> Content {
    let rgba = img.to_rgba8();
    let total = rgba.width() as u64 * rgba.height() as u64;
    let mut luma = [0u64; 256];
    let mut colours: HashMap<[u8; 3], u64> = HashMap::new();
    for p in rgba.pixels() {
        let c = [p[0], p[1], p[2]];
        luma[((c[0] as u32 * 54 + c[1] as u32 * 183 + c[2] as u32 * 19) >> 8) as usize] += 1;
        if exact && colours.len() <= 4096 {
            *colours.entry(c).or_default() += 1;
        }
    }
    if exact && colours.len() <= 4096 {
        let mut n: Vec<u64> = colours.into_values().collect();
        n.sort_unstable_by(|a, b| b.cmp(a));
        if n.iter().take(16).sum::<u64>() * 10 >= total * 9 {
            return Content::Drawing;
        }
    }
    let paper = (0..256).max_by_key(|v| luma[*v]).unwrap_or(255);
    let share = |r: std::ops::Range<usize>| luma[r].iter().sum::<u64>() as f64 / total.max(1) as f64;
    let ink = share(0..paper.saturating_sub(90));
    let plain = share(paper.saturating_sub(28)..(paper + 29).min(256));
    if paper > 120 && plain > 0.6 && (0.002..0.35).contains(&ink) {
        Content::Text
    } else {
        Content::Photo
    }
}

/// The same samples with a row filter chosen for each line, which deflate packs much better.
fn repack(doc: &Doc, s: &Stream) -> Option<Stream> {
    let g = |k: &str| doc.key(&s.dict, k).and_then(num).unwrap_or(0.0) as usize;
    let (w, h, n) = (g("Width"), g("Height"), images::components(doc, s)?);
    let filter = images::filter(doc, s);
    if g("BitsPerComponent") != 8 || !(filter.is_empty() || filter == "FlateDecode" || filter == "LZWDecode") {
        return None;
    }
    let data = s.get_plain_content_with_limit(crate::doc::STREAM_LIMIT).ok()?;
    let row = w.checked_mul(n)?;
    if row == 0 || h == 0 || data.len() < row.checked_mul(h)? {
        return None;
    }
    let zero = vec![0u8; row];
    let mut out = Vec::with_capacity((row + 1) * h);
    let mut tries = [vec![0u8; row], vec![0u8; row], vec![0u8; row], vec![0u8; row]];
    for y in 0..h {
        let line = &data[y * row..(y + 1) * row];
        let up = if y == 0 {
            &zero[..]
        } else {
            &data[(y - 1) * row..y * row]
        };
        for x in 0..row {
            let (a, b, c) = if x < n {
                (0, up[x], 0)
            } else {
                (line[x - n], up[x], up[x - n])
            };
            tries[0][x] = line[x];
            tries[1][x] = line[x].wrapping_sub(a);
            tries[2][x] = line[x].wrapping_sub(b);
            let p = a as i32 + b as i32 - c as i32;
            let (pa, pb, pc) = ((p - a as i32).abs(), (p - b as i32).abs(), (p - c as i32).abs());
            let near = if pa <= pb && pa <= pc {
                a
            } else if pb <= pc {
                b
            } else {
                c
            };
            tries[3][x] = line[x].wrapping_sub(near);
        }
        let cost = |v: &[u8]| v.iter().map(|b| (*b as i8).unsigned_abs() as u64).sum::<u64>();
        let best = (0..4).min_by_key(|i| cost(&tries[*i])).unwrap_or(0);
        out.push([0u8, 1, 2, 4][best]);
        out.extend_from_slice(&tries[best]);
    }
    let mut d = s.dict.clone();
    d.remove(b"Filter");
    d.remove(b"DecodeParms");
    let mut t = Stream::new(d, out);
    t.compress().ok()?;
    if !t.dict.has(b"Filter") {
        return None;
    }
    t.dict.set(
        "DecodeParms",
        Object::Dictionary(Dictionary::from_iter([
            ("Predictor", Object::Integer(15)),
            ("Colors", (n as i64).into()),
            ("BitsPerComponent", 8.into()),
            ("Columns", (w as i64).into()),
        ])),
    );
    Some(t)
}

/// The smallest form of a picture that decodes to exactly the same samples.
fn exact(doc: &Doc, s: &Stream) -> Stream {
    let made = if images::filter(doc, s) == "DCTDecode" {
        let plain = !s.dict.has(b"DecodeParms") && matches!(ff_imaging::jpeg::components(&s.content), Some(1 | 3));
        let same = |b: &Vec<u8>| {
            let px = |b: &[u8]| ff_imaging::decode::decode(b, None).ok().map(|p| p.image().clone());
            px(b).is_some_and(|x| Some(x) == px(&s.content))
        };
        plain
            .then(|| ff_imaging::jpeg::optimise(&s.content).ok())
            .flatten()
            .filter(same)
            .map(|b| Stream::new(s.dict.clone(), b).with_compression(false))
    } else {
        repack(doc, s)
    };
    made.filter(|m| m.content.len() + 64 < s.content.len())
        .unwrap_or_else(|| s.clone())
}

/// Runs `f` over pictures side by side while keeping the pixels held at once within reason.
fn each<T: Sync, R: Send>(
    list: &[T],
    weight: impl Fn(&T) -> u64,
    f: impl Fn(&T) -> Result<R> + Sync,
) -> Result<Vec<R>> {
    const AT_ONCE: u64 = 64 << 20;
    let mut out = Vec::with_capacity(list.len());
    let mut a = 0;
    while a < list.len() {
        let (mut b, mut sum) = (a, 0);
        while b < list.len() && (b == a || sum + weight(&list[b]) <= AT_ONCE) {
            sum += weight(&list[b]);
            b += 1;
        }
        out.extend(list[a..b].par_iter().map(&f).collect::<Result<Vec<_>>>()?);
        a = b;
    }
    Ok(out)
}

/// Finds the pictures that may be changed and what they show.
fn survey(doc: &Doc, lossy: bool) -> Result<Vec<Picture>> {
    let mut list: Vec<(ObjectId, (f64, f64), u64)> = placements(doc)?
        .into_iter()
        .filter_map(|(id, at)| {
            let Ok(Object::Stream(s)) = doc.d.get_object(id) else {
                return None;
            };
            let g = |k: &str| doc.key(&s.dict, k).and_then(num).unwrap_or(0.0);
            // Bitonal scans and masks keep their exact shapes.
            let bits = doc.key(&s.dict, "BitsPerComponent").and_then(num).unwrap_or(8.0);
            (bits >= 8.0 && s.content.len() >= 4096).then_some((id, at, (g("Width") * g("Height")).max(0.0) as u64))
        })
        .collect();
    list.sort_unstable_by_key(|x| x.0);
    let found = each(
        &list,
        |x| x.2,
        |(id, (pw, ph), pixels)| {
            let Ok(Object::Stream(s)) = doc.d.get_object(*id) else {
                return Ok(None);
            };
            let plain = exact(doc, s);
            // Colour stored multiplied with its mask must keep the size of that mask.
            let matte = doc
                .key(&s.dict, "SMask")
                .and_then(|m| m.as_stream().ok())
                .is_some_and(|m| m.dict.has(b"Matte"));
            let jpeg = images::filter(doc, s) == "DCTDecode";
            let img = if lossy && !matte { images::pixels(doc, s)? } else { None };
            let (dpi, content) = img.as_ref().map_or((0.0, Content::Drawing), |i| {
                (
                    (i.width() as f64 / pw.max(1.0)).min(i.height() as f64 / ph.max(1.0)) * 72.0,
                    classify(i, !jpeg && plain.content.len() as u64 * 8 <= *pixels * 3 / 2),
                )
            });
            Ok(Some(Picture {
                id: *id,
                plain,
                source: s.clone(),
                dpi,
                wide: *pw,
                content,
                was: jpeg.then(|| ff_imaging::jpeg::quality(&s.content)).flatten(),
                pixels: *pixels,
            }))
        },
    )?;
    Ok(found.into_iter().flatten().collect())
}

/// One picture at the wanted look, or nothing when that would not make it smaller.
fn lossy(doc: &Doc, p: &Picture, want: Look, text: Look) -> Result<Option<(Stream, Look)>> {
    let want = match p.content {
        Content::Drawing => return Ok(None),
        Content::Text => look(want.dpi.max(text.dpi), want.q.max(text.q)),
        Content::Photo => want,
    };
    let k = if p.dpi > want.dpi * 1.15 { want.dpi / p.dpi } else { 1.0 };
    // Saving a JPEG again at the quality it already has only loses detail.
    if k == 1.0 && p.was.is_some_and(|was| want.q + 3 >= was) {
        return Ok(None);
    }
    let s = &p.source;
    let Some(img) = images::pixels(doc, s)? else {
        return Ok(None);
    };
    let (w, h) = (img.width(), img.height());
    let (nw, nh) = (
        ((w as f64 * k).round() as u32).max(1),
        ((h as f64 * k).round() as u32).max(1),
    );
    let img = DynamicImage::ImageRgba8(img.to_rgba8());
    let small = ff_imaging::geometry::scale(&img, (0, 0, w, h), nw, nh, Filter::Lanczos)?;
    let grey = images::components(doc, s) == Some(1) && !images::has_palette(doc, s);
    let data = if grey {
        ff_imaging::codec::jpeg_grey(&small.to_luma8(), want.q)?
    } else {
        images::jpeg_bytes(&small, want.q)?
    };
    if data.len() as f64 > p.plain.content.len() as f64 * 0.95 {
        return Ok(None);
    }
    let mut d = s.dict.clone();
    for x in ["Filter", "DecodeParms", "Length"] {
        d.remove(x.as_bytes());
    }
    d.set("Width", nw as i64);
    d.set("Height", nh as i64);
    d.set("BitsPerComponent", 8);
    if !grey && !images::is_rgb(doc, s) {
        d.set("ColorSpace", name("DeviceRGB"));
    }
    d.set("Filter", name("DCTDecode"));
    Ok(Some((
        Stream::new(d, data).with_compression(false),
        look(p.dpi * k, want.q),
    )))
}

struct Candidate {
    bytes: Vec<u8>,
    /// Highest resolution and lowest quality among the pictures saved with loss.
    used: Option<Look>,
    small_print: bool,
}
impl Candidate {
    fn len(&self) -> u64 {
        self.bytes.len() as u64
    }
}

struct Work {
    doc: Doc,
    pictures: Vec<Picture>,
    text: Look,
}
impl Work {
    /// Assembles the complete file, so that what is measured is what is saved.
    fn at(&mut self, want: Option<Look>) -> Result<Candidate> {
        let made = match want {
            Some(l) => each(&self.pictures, |p| p.pixels, |p| lossy(&self.doc, p, l, self.text))?,
            None => self.pictures.iter().map(|_| None).collect(),
        };
        let mut used: Option<Look> = None;
        let mut small_print = false;
        for (p, m) in self.pictures.iter().zip(made) {
            let s = match m {
                Some((s, l)) => {
                    small_print |= l.dpi < TEXT.dpi && l.dpi < p.dpi && p.wide > 300.0;
                    used = Some(used.map_or(l, |u| look(u.dpi.max(l.dpi), u.q.min(l.q))));
                    s
                }
                None => p.plain.clone(),
            };
            self.doc.d.objects.insert(p.id, Object::Stream(s));
        }
        let bytes = self.doc.save()?;
        // The next version is made from the pictures as they were.
        for p in &self.pictures {
            self.doc.d.objects.insert(p.id, Object::Stream(p.source.clone()));
        }
        Ok(Candidate {
            bytes,
            used,
            small_print,
        })
    }
}

/// Makes a document smaller. Without a limit, `dpi` and `quality` are used as given. With one, they are the
/// lowest the person accepts, and the clearest version that fits is returned.
pub fn compress(
    source: &[u8],
    preset: Preset,
    max: Option<u64>,
    dpi: Option<f32>,
    quality: Option<u8>,
    cancelled: &dyn Fn() -> bool,
) -> Result<(Vec<u8>, Vec<Warning>)> {
    let size = source.len() as u64;
    let same = || {
        (
            source.to_vec(),
            vec![Warning::new("already-small", "no smaller version was found")],
        )
    };
    let mut doc = Doc::open(source, None)?;
    // Any change would end a signature, so a signed file that fits stays as it is.
    if max.is_some_and(|m| size <= m) && inspect::is_signed(&doc) {
        return Ok(same());
    }
    inspect::strip_signatures(&mut doc)?;
    compact(&mut doc);
    let settings = profile(preset).map(|(base, least)| {
        let own = |l: Look| {
            look(
                dpi.map_or(l.dpi, |d| d.clamp(36.0, 1200.0) as f64),
                quality.unwrap_or(l.q).clamp(1, 100),
            )
        };
        (own(base), own(least))
    });
    let pictures = survey(&doc, settings.is_some())?;
    let text = settings.map_or(TEXT, |(_, least)| {
        let floor = if preset == Preset::Scan { look(200.0, 60) } else { TEXT };
        look(
            if dpi.is_some() { least.dpi } else { floor.dpi },
            if quality.is_some() { least.q } else { floor.q },
        )
    });
    let mut work = Work { doc, pictures, text };
    let mut attempt = |l: Option<Look>| {
        if cancelled() {
            return Err(FfError::Cancelled);
        }
        work.at(l)
    };
    let best = match (max, settings) {
        (None, s) => attempt(s.map(|s| s.0))?,
        (Some(max), s) => search(max, size, s.map(|s| s.1), &mut attempt)?,
    };
    let mut warnings = work.doc.warnings;
    if best.len() >= size && !warnings.iter().any(|w| w.code == "signature-removed") {
        return Ok(same());
    }
    if let Some(l) = best.used {
        warnings.push(Warning::new(
            "picture-quality",
            format!("pictures were saved at up to {:.0} DPI with quality {}", l.dpi, l.q),
        ));
    }
    if best.small_print {
        warnings.push(Warning::new(
            "small-print",
            "check that small text in pictures is still readable",
        ));
    }
    verify_same(source, &best.bytes)?;
    if best.used.is_some() {
        verify_pictures(source, &best.bytes)?;
    }
    Ok((best.bytes, warnings))
}

/// The clearest file that fits. Size does not always fall with quality, so the interval after the last step that
/// was too large is searched in detail, and the neighbours above the winner are tried as well.
fn search(
    max: u64,
    source: u64,
    least: Option<Look>,
    attempt: &mut dyn FnMut(Option<Look>) -> Result<Candidate>,
) -> Result<Candidate> {
    let first = attempt(None)?;
    if first.len() <= max || source <= max {
        return Ok(first);
    }
    let mut closest = (first.len(), None);
    let mut above: Option<Look> = None;
    let mut found: Option<(Look, Candidate)> = None;
    if let Some(floor) = least {
        let mut steps: Vec<Look> = STEPS
            .iter()
            .map(|s| look(s.dpi.max(floor.dpi), s.q.max(floor.q)))
            .chain([floor])
            .collect();
        steps.dedup();
        for s in steps {
            let c = attempt(Some(s))?;
            if c.len() < closest.0 {
                closest = (c.len(), c.used);
            }
            if c.len() <= max {
                found = Some((s, c));
                break;
            }
            above = Some(s);
        }
    }
    let Some((low, mut best)) = found else {
        let used: Option<Look> = closest.1;
        return Err(FfError::SizeUnreachable {
            max_bytes: max,
            smallest_bytes: closest.0,
            width: 0,
            height: 0,
            quality: used.map(|l| l.q),
            dpi: used.map(|l| l.dpi.round() as u32),
        });
    };
    let Some(high) = above else { return Ok(best) };
    const PARTS: i32 = 32;
    let between = |i: i32| {
        let t = i as f64 / PARTS as f64;
        look(
            low.dpi + (high.dpi - low.dpi) * t,
            (low.q as f64 + (high.q as f64 - low.q as f64) * t).round() as u8,
        )
    };
    let (mut fits, mut over) = (0, PARTS);
    let mut tried = HashSet::from([0, PARTS]);
    while over - fits > 1 {
        let m = (fits + over) / 2;
        tried.insert(m);
        let c = attempt(Some(between(m)))?;
        if c.len() <= max {
            (fits, best) = (m, c);
        } else {
            over = m;
        }
    }
    for m in [fits + 1, fits + 2, fits + 3] {
        if m < PARTS && tried.insert(m) {
            let c = attempt(Some(between(m)))?;
            if c.len() <= max {
                best = c;
            }
        }
    }
    Ok(best)
}

/// Page count and the extractable text of every page must match the source.
pub fn verify_same(a: &[u8], b: &[u8]) -> Result<()> {
    let lib = Pdfium::get()?;
    let (a, b) = (lib.open(a.to_vec(), None)?, lib.open(b.to_vec(), None)?);
    if a.pages != b.pages {
        return Err(FfError::verify("the page count changed"));
    }
    for p in 0..a.pages {
        if a.text(p)?.plain() != b.text(p)?.plain() {
            return Err(FfError::verify(format!("the text of page {} changed", p + 1)));
        }
    }
    Ok(())
}

/// Every page that shows pictures must still look the same at reading size.
fn verify_pictures(a: &[u8], b: &[u8]) -> Result<()> {
    let doc = Doc::open(a, None)?;
    let lib = Pdfium::get()?;
    let (x, y) = (lib.open(a.to_vec(), None)?, lib.open(b.to_vec(), None)?);
    let mut seen = HashSet::new();
    for (n, p) in doc.page_ids().into_iter().enumerate() {
        // A page is drawn when it shows a picture that no earlier page has shown.
        let fresh = walk::walk(&doc, p)?
            .pictures
            .iter()
            .filter_map(|i| i.id)
            .filter(|i| seen.insert(*i))
            .count();
        if fresh == 0 {
            continue;
        }
        let (w, h) = x.size(n)?;
        let dpi = (72.0 * 400.0 / w.max(h).max(1.0)).min(72.0);
        let (l, r) = (x.render(n, dpi)?, y.render(n, dpi)?);
        if l.dimensions() != r.dimensions() {
            return Err(FfError::verify(format!("page {} changed its size", n + 1)));
        }
        let off: u64 = l
            .as_raw()
            .iter()
            .zip(r.as_raw())
            .map(|(a, b)| a.abs_diff(*b) as u64)
            .sum();
        if off > l.as_raw().len() as u64 * 8 {
            return Err(FfError::verify(format!(
                "the pictures of page {} look different",
                n + 1
            )));
        }
    }
    Ok(())
}

/// Converts painted colours and pictures to grey while keeping text and vectors.
pub fn grayscale(doc: &mut Doc) -> Result<()> {
    let luma = |r: f64, g: f64, b: f64| Object::Real((0.2126 * r + 0.7152 * g + 0.0722 * b).clamp(0.0, 1.0));
    let left = std::cell::Cell::new(false);
    let convert = |doc: &Doc, data: &[u8], res: &Dictionary| -> Result<Vec<u8>> {
        let mut ops = walk::decode(data)?;
        // Named spaces such as inks or Lab hold numbers that aren't red, green and blue.
        let known = |n: &[u8]| {
            matches!(n, b"DeviceRGB" | b"DeviceGray" | b"DeviceCMYK" | b"Pattern")
                || doc
                    .sub(res, "ColorSpace")
                    .and_then(|c| c.get(n).ok())
                    .is_some_and(|c| images::plain_space(doc, doc.get(c)))
        };
        let mut odd = [false; 2];
        for o in &mut ops {
            let v: Vec<f64> = o.operands.iter().filter_map(num).collect();
            let fill = o.operator.chars().next().is_some_and(char::is_lowercase);
            match o.operator.as_str() {
                "cs" | "CS" => {
                    let n = o.operands.first().and_then(|n| n.as_name().ok()).unwrap_or(b"");
                    odd[fill as usize] = !known(n);
                }
                "rg" | "RG" | "g" | "G" | "k" | "K" => odd[fill as usize] = false,
                "BI" => left.set(true),
                _ => {}
            }
            if odd[fill as usize] && matches!(o.operator.as_str(), "sc" | "SC" | "scn" | "SCN") {
                left.set(true);
                continue;
            }
            let new = match (o.operator.as_str(), v.len()) {
                ("rg" | "RG", 3) | ("sc" | "SC" | "scn" | "SCN", 3) => Some(luma(v[0], v[1], v[2])),
                ("k" | "K", 4) | ("sc" | "SC" | "scn" | "SCN", 4) => {
                    let f = |c: f64| (1.0 - c) * (1.0 - v[3]);
                    Some(luma(f(v[0]), f(v[1]), f(v[2])))
                }
                ("sh", _) | ("scn" | "SCN", 0) => {
                    left.set(true);
                    None
                }
                _ => None,
            };
            if let Some(g) = new {
                *o = Operation::new(if fill { "g" } else { "G" }, vec![g]);
            }
        }
        walk::encode(ops)
    };
    let pages = doc.page_ids();
    let mut forms = std::collections::HashSet::new();
    for p in pages {
        let c = convert(doc, &doc.page_content(p)?, &doc.resources(p))?;
        doc.set_page_content(p, c)?;
        forms.extend(walk::page_xobjects(doc, p));
        for a in doc
            .dict(p)?
            .get(b"Annots")
            .ok()
            .and_then(|a| doc.get(a).as_array().ok())
            .cloned()
            .unwrap_or_default()
        {
            if let Some(n) = doc
                .get(&a)
                .as_dict()
                .ok()
                .and_then(|d| doc.sub(d, "AP"))
                .and_then(|a| a.get(b"N").ok())
                .and_then(|n| n.as_reference().ok())
            {
                forms.insert(n);
            }
        }
    }
    for id in forms {
        let Ok(Object::Stream(s)) = doc.d.get_object(id) else {
            continue;
        };
        let s = s.clone();
        if doc.key(&s.dict, "Subtype").and_then(|n| n.as_name().ok()) == Some(b"Image") {
            let Some(img) = images::pixels(doc, &s)? else {
                if !matches!(s.dict.get(b"ImageMask"), Ok(Object::Boolean(true))) {
                    left.set(true);
                }
                continue;
            };
            let mut d: Dictionary = s.dict.clone();
            for k in ["Filter", "DecodeParms", "Length"] {
                d.remove(k.as_bytes());
            }
            d.set("ColorSpace", name("DeviceGray"));
            d.set("BitsPerComponent", 8);
            let g = img.to_luma8();
            let jpeg = images::filter(doc, &s) == "DCTDecode";
            let st = if jpeg {
                d.set("ColorSpace", name("DeviceRGB"));
                d.set("Filter", name("DCTDecode"));
                Stream::new(d, images::jpeg_bytes(&image::DynamicImage::ImageLuma8(g), 90)?).with_compression(false)
            } else {
                let mut x = Stream::new(d, g.into_raw());
                let _ = x.compress();
                x
            };
            doc.d.objects.insert(id, Object::Stream(st));
        } else {
            let res = doc.sub(&s.dict, "Resources").cloned().unwrap_or_default();
            let c = convert(doc, &doc.stream_data(&s)?, &res)?;
            if let Ok(Object::Stream(x)) = doc.d.get_object_mut(id) {
                x.set_plain_content(c);
                let _ = x.compress();
            }
        }
    }
    if left.get() {
        doc.warn(
            "some-colour-remains",
            "gradients, patterns or special pictures were left in colour",
        );
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    fn sized(n: u64, l: Option<Look>) -> Candidate {
        Candidate {
            bytes: vec![0; n as usize],
            used: l,
            small_print: false,
        }
    }

    /// A lower quality can give a larger file. The best one that was measured to fit must win.
    #[test]
    fn a_search_copes_with_sizes_that_do_not_fall_steadily() {
        let size = |l: Look| {
            let n = l.dpi as u64 * 20 + l.q as u64 * 10;
            // Every third resolution packs badly.
            if (l.dpi as u64).is_multiple_of(3) {
                n + 900
            } else {
                n
            }
        };
        let mut seen: Vec<(u64, Look)> = vec![];
        for max in [2650, 3000, 3300, 4300, 5000, 6500] {
            seen.clear();
            let mut attempt = |l: Option<Look>| {
                let Some(l) = l else { return Ok(sized(9000, None)) };
                seen.push((size(l), l));
                Ok(sized(size(l), Some(l)))
            };
            let c = search(max, 10_000, Some(look(72.0, 30)), &mut attempt).unwrap();
            assert!(c.len() <= max);
            let best = seen.iter().filter(|s| s.0 <= max).map(|s| s.1.dpi).fold(0.0, f64::max);
            assert_eq!(c.used.unwrap().dpi, best, "limit {max}");
        }
        // Out of reach: the smallest one that was measured is named, whatever its place in the order.
        let e = search(10, 10_000, Some(look(100.0, 70)), &mut |l| {
            Ok(sized(l.map_or(9000, size), l))
        });
        let Err(FfError::SizeUnreachable {
            dpi,
            quality,
            smallest_bytes,
            ..
        }) = e.map(|c| c.len())
        else {
            panic!("it cannot fit");
        };
        assert_eq!((dpi, quality, smallest_bytes), (Some(100), Some(70), 2700));
    }
}
