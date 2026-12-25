//! What a document holds besides the pages people see: finding it, and removing it for good.
use crate::{
    doc::{num, read_text, Doc},
    images,
    walk::{self, decode, encode},
    Pdfium,
};
use ff_core::{CleanPart, FfError, HiddenItem, Result};
use lopdf::{content::Operation, Dictionary, Object, ObjectId, Stream};
use std::collections::{HashMap, HashSet};

/// Removed when nothing else is asked for. Answers, links and hidden page content stay and are reported.
pub const USUAL: [CleanPart; 8] = [
    CleanPart::Details,
    CleanPart::PictureDetails,
    CleanPart::Attachments,
    CleanPart::Comments,
    CleanPart::Scripts,
    CleanPart::Thumbnails,
    CleanPart::Signatures,
    CleanPart::EarlierVersions,
];
/// How deep forms inside forms are followed, as in `walk`.
const DEPTH: usize = 12;

// ---- pictures ----

/// A JPEG or JPEG 2000 file without its descriptive data, and what that was. None when it can't be read.
fn bare_picture(b: &[u8]) -> Option<(Vec<u8>, Vec<&'static str>)> {
    let mut found = vec![];
    let mut note = |w: &'static str| {
        if !found.contains(&w) {
            found.push(w)
        }
    };
    if b.starts_with(&[0, 0, 0, 12, b'j', b'P', b' ', b' ']) {
        let (mut out, mut i) = (vec![], 0);
        while i + 8 <= b.len() {
            let n = u32::from_be_bytes(b[i..i + 4].try_into().ok()?) as usize;
            let n = match n {
                0 => b.len() - i,
                1 => usize::try_from(u64::from_be_bytes(b.get(i + 8..i + 16)?.try_into().ok()?)).ok()?,
                n => n,
            };
            let end = i.checked_add(n).filter(|e| n >= 8 && *e <= b.len())?;
            if matches!(&b[i + 4..i + 8], b"uuid" | b"xml " | b"uinf") {
                note("details in the picture");
            } else {
                out.extend(&b[i..end]);
            }
            i = end;
        }
        return Some((out, found));
    }
    if b.starts_with(&[0xFF, 0x4F]) {
        return Some((b.to_vec(), found));
    }
    if !b.starts_with(&[0xFF, 0xD8]) {
        return None;
    }
    let (mut out, mut i) = (vec![0xFF, 0xD8], 2);
    loop {
        while b.get(i) == Some(&0xFF) && b.get(i + 1) == Some(&0xFF) {
            i += 1;
        }
        if *b.get(i)? != 0xFF {
            return None;
        }
        let m = *b.get(i + 1)?;
        if m == 0xD9 {
            out.extend([0xFF, 0xD9]);
            if b[i + 2..].iter().any(|x| !matches!(x, 0 | b'\r' | b'\n')) {
                note("data after the picture");
            }
            return Some((out, found));
        }
        if m == 1 || (0xD0..=0xD7).contains(&m) {
            out.extend([0xFF, m]);
            i += 2;
            continue;
        }
        let n = u16::from_be_bytes([*b.get(i + 2)?, *b.get(i + 3)?]) as usize;
        let mut end = i + 2 + n;
        let body = b.get(i + 4..end)?;
        let keep = match m {
            0xE2 => body.starts_with(b"ICC_PROFILE\0"),
            0xE0 | 0xEE => true,
            0xE1..=0xEF | 0xFE => false,
            _ => true,
        };
        if !keep {
            match m {
                0xE1 if body.starts_with(b"Exif\0") => {
                    note("camera details");
                    if ff_imaging::metadata::has_gps(&body[6.min(body.len())..]) {
                        note("location");
                    }
                }
                0xE1 => note("editing details"),
                0xED => note("captions and names"),
                0xFE => note("a note in the picture"),
                _ => note("details in the picture"),
            }
        }
        if m == 0xDA {
            // The coded picture runs until the next real marker.
            while !(b.get(end) == Some(&0xFF) && b.get(end + 1).is_some_and(|x| !matches!(x, 0 | 0xFF | 0xD0..=0xD7))) {
                end += 1;
                if end >= b.len() {
                    // Cut short, but still drawn by viewers.
                    out.extend(&b[i..]);
                    return Some((out, found));
                }
            }
        }
        if keep {
            out.extend(&b[i..end]);
        }
        i = end;
    }
}
/// The coded picture inside a stream whose last filter is a picture format, with that filter's name.
fn coded(doc: &Doc, s: &Stream) -> Option<(Vec<u8>, String)> {
    let f = images::filter(doc, s);
    let last = f.rsplit('+').next()?;
    if !matches!(last, "DCTDecode" | "DCT" | "JPXDecode") {
        return None;
    }
    if !f.contains('+') {
        return Some((s.content.clone(), last.into()));
    }
    let names: Vec<Object> = f
        .split('+')
        .map(|n| Object::Name(n.as_bytes().to_vec()))
        .take(f.matches('+').count())
        .collect();
    let outer = Stream::new(
        Dictionary::from_iter([("Filter", Object::Array(names))]),
        s.content.clone(),
    );
    Some((doc.stream_data(&outer).ok()?, last.into()))
}

// ---- layers ----

struct Layers {
    hidden: HashSet<ObjectId>,
    names: Vec<String>,
}
fn layers(doc: &Doc) -> Layers {
    let mut l = Layers {
        hidden: HashSet::new(),
        names: vec![],
    };
    let Some(p) = doc.catalog().ok().and_then(|c| doc.sub(c, "OCProperties")) else {
        return l;
    };
    let list = |d: Option<&Dictionary>, k: &str| -> Vec<ObjectId> {
        d.and_then(|d| doc.key(d, k))
            .and_then(|a| a.as_array().ok())
            .into_iter()
            .flatten()
            .filter_map(|o| o.as_reference().ok())
            .collect()
    };
    let d = doc.sub(p, "D");
    let off = d
        .and_then(|d| doc.key(d, "BaseState"))
        .is_some_and(|s| s.as_name().is_ok_and(|n| n == b"OFF"));
    let (on, no) = (list(d, "ON"), list(d, "OFF"));
    for g in list(Some(p), "OCGs") {
        if no.contains(&g) || off && !on.contains(&g) {
            l.hidden.insert(g);
            l.names
                .extend(doc.dict(g).ok().and_then(|g| doc.key(g, "Name")).and_then(read_text));
        }
    }
    l
}
impl Layers {
    /// Whether content that belongs to `o`, a layer or a rule about layers, is shown.
    fn shows(&self, doc: &Doc, o: &Object, depth: usize) -> bool {
        if self.hidden.is_empty() || depth > 16 {
            return true;
        }
        if let Ok(id) = o.as_reference() {
            if self.hidden.contains(&id) {
                return false;
            }
        }
        let Ok(d) = doc.get(o).as_dict() else { return true };
        if !d.has_type(b"OCMD") {
            return true;
        }
        if let Some(Object::Array(a)) = doc.key(d, "VE") {
            return self.rule(doc, a, depth + 1);
        }
        let all: Vec<bool> = match d.get(b"OCGs") {
            Ok(o) => match doc.get(o) {
                Object::Array(a) => a.iter().map(|o| self.shows(doc, o, depth + 1)).collect(),
                _ => vec![self.shows(doc, o, depth + 1)],
            },
            _ => vec![],
        };
        if all.is_empty() {
            return true;
        }
        match doc.key(d, "P").and_then(|p| p.as_name().ok()).unwrap_or(b"AnyOn") {
            b"AllOn" => all.iter().all(|x| *x),
            b"AnyOff" => all.iter().any(|x| !*x),
            b"AllOff" => all.iter().all(|x| !*x),
            _ => all.iter().any(|x| *x),
        }
    }
    fn rule(&self, doc: &Doc, a: &[Object], depth: usize) -> bool {
        let part = |o: &Object| match doc.get(o) {
            Object::Array(a) if depth < 16 => self.rule(doc, a, depth + 1),
            _ => self.shows(doc, o, depth + 1),
        };
        let rest = a.get(1..).unwrap_or_default();
        match a.first().and_then(|o| o.as_name().ok()) {
            Some(b"And") => rest.iter().all(part),
            Some(b"Or") => rest.iter().any(part),
            Some(b"Not") => !rest.first().is_some_and(part),
            _ => true,
        }
    }
}

// ---- page content ----

fn meet(a: [f64; 4], b: [f64; 4]) -> bool {
    a[0] < b[2] && b[0] < a[2] && a[1] < b[3] && b[1] < a[3]
}
fn text_box(s: &walk::Show) -> [f64; 4] {
    let (a, b) = s
        .glyphs
        .iter()
        .fold((f64::MAX, f64::MIN), |v, g| (v.0.min(g.x), v.1.max(g.x + g.advance)));
    s.matrix
        .bounds([a.min(b), s.rise - 0.22 * s.size, b.max(a), s.rise + 0.93 * s.size])
}
fn words(s: &walk::Show) -> String {
    s.glyphs.iter().map(|g| g.text.as_str()).collect()
}
/// Paints solid enough to hide what is below it.
fn solid(doc: &Doc, page: ObjectId, s: &walk::Shape) -> bool {
    if !(s.filled && s.simple && !s.shade && s.bounds[2] - s.bounds[0] > 3.0 && s.bounds[3] - s.bounds[1] > 3.0) {
        return false;
    }
    let res = doc.resources(page);
    let (mut alpha, mut blend_ok) = (1.0, true);
    for o in &s.at.look.states {
        if o.operator != "gs" {
            continue;
        }
        let Some(d) = o
            .operands
            .first()
            .and_then(|n| n.as_name().ok())
            .and_then(|n| doc.sub(doc.sub(&res, "ExtGState")?, std::str::from_utf8(n).ok()?))
        else {
            // A state that can't be looked up here may be transparent, so nothing is claimed.
            return false;
        };
        if let Some(a) = doc.key(d, "ca").and_then(num) {
            alpha = a;
        }
        if let Some(b) = doc.key(d, "BM").and_then(|b| b.as_name().ok()) {
            blend_ok = matches!(b, b"Normal" | b"Compatible");
        }
    }
    alpha > 0.99 && blend_ok
}
/// Why text is not visible on the page.
#[derive(Clone, Copy, PartialEq, Eq)]
enum HiddenKind {
    Invisible,
    Transparent,
    White,
    Tiny,
    Clipped,
    Recognised,
}

impl HiddenKind {
    fn label(self) -> &'static str {
        match self {
            Self::Invisible => "invisible text",
            Self::Transparent => "transparent text",
            Self::White => "white text",
            Self::Tiny => "tiny text",
            Self::Clipped => "clipped text",
            Self::Recognised => "recognised text over a picture",
        }
    }

    /// Legitimate recognition layers over a scan are not suspicious by themselves.
    fn suspicious(self) -> bool {
        self != Self::Recognised
    }
}

#[derive(Clone)]
struct HiddenShow {
    path: Vec<usize>,
    kind: HiddenKind,
}

/// What the content of one page hides.
#[derive(Default)]
struct Page {
    /// Operators whose result nobody sees, by reason.
    unseen: Vec<HiddenShow>,
    outside: Vec<Vec<usize>>,
    outside_text: usize,
    /// Text or pictures still whole below something that covers or crops them.
    covered: Vec<String>,
    covered_text: usize,
}

fn close_colours(a: &str, b: &str) -> bool {
    let rgb = |hex: &str| {
        hex.strip_prefix('#')
            .filter(|v| v.len() == 6)
            .and_then(|v| u32::from_str_radix(v, 16).ok())
    };
    rgb(a).zip(rgb(b)).is_some_and(|(x, y)| {
        [0u32, 8, 16]
            .into_iter()
            .all(|shift| ((x >> shift) & 255u32).abs_diff((y >> shift) & 255u32) <= 32)
    })
}

fn shown_size(s: &walk::Show) -> f64 {
    let m = s.matrix.0;
    let scale = (m[2] * m[2] + m[3] * m[3])
        .sqrt()
        .max((m[0] * m[0] + m[1] * m[1]).sqrt());
    if scale.is_finite() {
        s.size.abs() * scale
    } else {
        s.size.abs()
    }
}

fn alpha_hidden(doc: &Doc, res: &Dictionary, s: &walk::Show) -> bool {
    let mut fill = 1.0;
    let mut stroke = 1.0;
    for op in &s.at.look.states {
        if op.operator != "gs" {
            continue;
        }
        let Some(name) = op.operands.first().and_then(|o| o.as_name().ok()) else {
            continue;
        };
        let Some(state) = doc
            .sub(res, "ExtGState")
            .and_then(|states| std::str::from_utf8(name).ok().and_then(|k| doc.sub(states, k)))
        else {
            continue;
        };
        if let Some(v) = doc.key(state, "ca").and_then(num) {
            fill = v;
        }
        if let Some(v) = doc.key(state, "CA").and_then(num) {
            stroke = v;
        }
    }
    let stroke_only = matches!(s.mode, 1 | 5);
    (if stroke_only { stroke } else { fill }) <= 0.02
}

fn box_area(b: [f64; 4]) -> f64 {
    (b[2] - b[0]).max(0.0) * (b[3] - b[1]).max(0.0)
}

fn glyph_hit(s: &walk::Show, c: &[f64; 4]) -> bool {
    s.glyphs.iter().filter(|g| !g.text.trim().is_empty()).any(|g| {
        let (x, y) = s.matrix.apply(g.x + g.advance / 2.0, s.rise + 0.3 * s.size);
        c[0] <= x && x <= c[2] && c[1] <= y && y <= c[3]
    })
}

fn ocr_font(name: &str) -> bool {
    let lower = name.to_ascii_lowercase();
    lower.contains("scantext") || lower.contains("glyphless") || lower.starts_with("ocr")
}

fn over_picture(c: &walk::Contents, b: [f64; 4]) -> bool {
    let area = box_area(b);
    c.pictures.iter().any(|p| {
        p.width >= 32 && p.height >= 32 && {
            let pb = p.bounds();
            let seen = [b[0].max(pb[0]), b[1].max(pb[1]), b[2].min(pb[2]), b[3].min(pb[3])];
            let part = box_area(seen);
            area > 0.0 && part >= 0.5 * area
        }
    })
}

/// Compare two renders of one private page, with and without the candidate runs.
/// This accounts for nested resources, masks, outlines, gradients and image opacity.
fn contrast(doc: &Doc, index: usize, candidates: &[(&walk::Show, Option<HiddenKind>)]) -> Result<Vec<Option<u8>>> {
    let mut copy = doc.single(index)?;
    let page = copy.page(0)?;
    let geo = copy.geo(page)?;
    let pdfium = Pdfium::get()?;
    let before = pdfium.open(copy.save_quickly()?, None)?;
    let (width, height) = before.size(0)?;
    let scale = (1800.0 / width.max(height)).min(3.);
    let (w, h) = (
        (width * scale).round().max(1.) as u32,
        (height * scale).round().max(1.) as u32,
    );
    let original = before.tile(0, scale, 0, 0, w, h, false)?;
    let mut rewrite = Rewrite {
        layers: None,
        gone: HashSet::new(),
        steps: HashMap::new(),
    };
    for &(show, _) in candidates {
        rewrite.gone.insert(show.path.clone());
        let size = show.size * show.stretch;
        if size.abs() > 1e-9 {
            rewrite.steps.insert(show.path.clone(), show.advance * 1000. / size);
        }
    }
    let data = copy.page_content(page)?;
    let resources = copy.resources(page);
    let result = rewrite.stream(&mut copy, &data, &resources, &mut vec![], false)?;
    if !result.changed {
        return Err(FfError::verify("the text could not be isolated"));
    }
    copy.set_page_content(page, encode(result.ops)?)?;
    copy.dict_mut(page)?.set("Resources", result.res);
    let without = pdfium
        .open(copy.save_quickly()?, None)?
        .tile(0, scale, 0, 0, w, h, false)?;
    let (pw, ph) = geo.size();
    let mut remaining = 32_000_000u64;
    Ok(candidates
        .iter()
        .map(|(show, _)| {
            let [x, y, right, bottom] = geo.to_display().bounds(text_box(show));
            let bounds = |start: f64, end: f64, full: f64, n: u32| {
                let k = f64::from(n) / full;
                ((start * k).floor() as u32, (end * k).ceil().min(f64::from(n)) as u32)
            };
            let (x0, x1) = bounds(x, right, pw, w);
            let (y0, y1) = bounds(y, bottom, ph, h);
            if x1 <= x0 || y1 <= y0 {
                return None;
            }
            remaining = remaining.checked_sub(u64::from(x1 - x0) * u64::from(y1 - y0))?;
            let mut delta = 0;
            for j in y0..y1 {
                for i in x0..x1 {
                    let a = original.get_pixel(i, j);
                    let b = without.get_pixel(i, j);
                    for c in 0..3 {
                        delta = delta.max(a[c].abs_diff(b[c]));
                    }
                    if delta > 32 {
                        return Some(delta);
                    }
                }
            }
            Some(delta)
        })
        .collect())
}

fn clipped_away(s: &walk::Show, crop: [f64; 4], clip: Option<[f64; 4]>) -> bool {
    let Some(clip) = clip else {
        return false;
    };
    let limit = [
        clip[0].max(crop[0]),
        clip[1].max(crop[1]),
        clip[2].min(crop[2]),
        clip[3].min(crop[3]),
    ];
    if limit[2] <= limit[0] || limit[3] <= limit[1] {
        return true;
    }
    !s.glyphs.iter().filter(|g| !g.text.trim().is_empty()).any(|g| {
        let (x, y) = s.matrix.apply(g.x + g.advance / 2.0, s.rise + 0.3 * s.size);
        limit[0] <= x && x <= limit[2] && limit[1] <= y && y <= limit[3]
    })
}

/// Text that is not shown as ordinary page text, with the reason and whether it looks suspicious.
#[derive(Clone, Copy)]
pub(crate) struct TextIssue {
    pub page: usize,
    pub kind: &'static str,
    pub suspicious: bool,
}

fn look(doc: &Doc, index: usize, page: ObjectId) -> Result<Page> {
    let c = walk::walk(doc, page)?;
    let crop = doc.geo(page)?.crop;
    let res = doc.resources(page);
    let mut out = Page::default();
    let covers: Vec<&walk::Shape> = c.shapes.iter().filter(|s| solid(doc, page, s)).take(2000).collect();
    // Marks that a viewer shows over the page and that anyone can delete.
    let marks: Vec<[f64; 4]> = annotations(doc, page)
        .iter()
        .filter_map(|o| {
            let d = doc.get(o).as_dict().ok()?;
            let k = d.get(b"Subtype").and_then(Object::as_name).ok()?;
            let filled = doc
                .key(d, "IC")
                .is_some_and(|c| c.as_array().is_ok_and(|a| !a.is_empty()));
            (k == b"Redact" || filled && matches!(k, b"Square" | b"Polygon" | b"FreeText"))
                .then(|| doc.rect_of(d, "Rect"))?
        })
        .collect();
    let mut candidates = Vec::new();
    for s in &c.shows {
        if s.glyphs.iter().all(|g| g.text.trim().is_empty()) {
            continue;
        }
        let b = text_box(s);
        if !meet(b, crop) {
            out.outside.push(s.path.clone());
            out.outside_text += 1;
            continue;
        }
        let hit = |c: &[f64; 4]| glyph_hit(s, c);
        if s.mode == 3 || s.mode == 7 {
            let kind = if s.mode == 3 && (over_picture(&c, b) || ocr_font(&s.font.name)) {
                HiddenKind::Recognised
            } else {
                HiddenKind::Invisible
            };
            out.unseen.push(HiddenShow {
                path: s.path.clone(),
                kind,
            });
            continue;
        }
        let tiny = shown_size(s);
        if tiny <= 0.25 || clipped_away(s, crop, s.at.clip) {
            out.unseen.push(HiddenShow {
                path: s.path.clone(),
                kind: if tiny <= 0.25 {
                    HiddenKind::Tiny
                } else {
                    HiddenKind::Clipped
                },
            });
            continue;
        }
        if covers.iter().any(|c| c.path > s.path && hit(&c.bounds)) || marks.iter().any(hit) {
            out.covered.push(words(s));
            out.covered_text += 1;
            continue;
        }
        let possible_cover = res.has(b"Shading")
            || c.pictures.iter().any(|p| p.path > s.path && meet(p.bounds(), b))
            || c.shapes.iter().any(|shape| {
                if shape.path <= s.path {
                    return false;
                }
                let [x, y, right, top] = shape.bounds;
                let pad = if shape.stroked { shape.width.abs() / 2. } else { 0. };
                (shape.shade || pad >= 2.) && meet([x - pad, y - pad, right + pad, top + pad], b)
            });
        let kind = if tiny <= 1.5 {
            Some(HiddenKind::Tiny)
        } else if close_colours(&s.at.fill, "#ffffff") {
            Some(HiddenKind::White)
        } else if alpha_hidden(doc, &res, s) || !s.at.look.states.is_empty() || s.path.len() > 1 {
            Some(HiddenKind::Transparent)
        } else if c.shapes.iter().any(|shape| {
            shape.path < s.path
                && shape.filled
                && meet(b, shape.bounds)
                && close_colours(&s.at.fill, &shape.at.fill)
                && hit(&shape.bounds)
        }) {
            Some(HiddenKind::Invisible)
        } else {
            None
        };
        if possible_cover || kind.is_some() {
            candidates.push((s, kind));
        }
    }
    if !candidates.is_empty() {
        let changes = contrast(doc, index, &candidates).unwrap_or_else(|_| vec![None; candidates.len()]);
        for ((show, kind), change) in candidates.into_iter().zip(changes) {
            match (kind, change) {
                (_, Some(delta)) if delta > 32 => {
                    if kind == Some(HiddenKind::Tiny) {
                        out.covered.push("tiny visible text".into());
                        out.covered_text += 1;
                    }
                }
                (Some(kind), Some(0..=3)) => out.unseen.push(HiddenShow {
                    path: show.path.clone(),
                    kind,
                }),
                _ => {
                    // A small but real change can be deliberately pale lettering. Leave it for review.
                    out.covered.push(match change {
                        None => "text whose visibility could not be checked".into(),
                        Some(0) => words(show),
                        Some(_) => "very faint or partly covered text".into(),
                    });
                    out.covered_text += 1;
                }
            }
        }
    }
    for p in &c.pictures {
        let whole = p.matrix.bounds([0.0, 0.0, 1.0, 1.0]);
        if !meet(whole, crop) {
            out.outside.push(p.path.clone());
            continue;
        }
        let area = |r: [f64; 4]| (r[2] - r[0]).max(0.0) * (r[3] - r[1]).max(0.0);
        let limit = p.at.clip.unwrap_or(crop);
        let seen = [
            whole[0].max(limit[0]).max(crop[0]),
            whole[1].max(limit[1]).max(crop[1]),
            whole[2].min(limit[2]).min(crop[2]),
            whole[3].min(limit[3]).min(crop[3]),
        ];
        if p.width > 32 && p.height > 32 && area(seen) < 0.9 * area(whole) {
            out.covered.push("a cropped picture".into());
        } else if covers
            .iter()
            .any(|c| c.path > p.path && area(c.bounds) > 100.0 && meet(c.bounds, whole))
        {
            out.covered.push("a picture".into());
        }
    }
    for s in &c.shapes {
        if !s.clips && !s.shade && !meet(s.bounds, [crop[0] - 1.0, crop[1] - 1.0, crop[2] + 1.0, crop[3] + 1.0]) {
            out.outside.push(s.path.clone());
        }
    }
    Ok(out)
}

/// Invisible, white, tiny, clipped and covered text, with legitimate OCR layers marked apart.
pub(crate) fn text_issues(doc: &Doc) -> Vec<TextIssue> {
    let mut out = Vec::new();
    for (page, id) in doc.page_ids().into_iter().enumerate() {
        let Ok(p) = look(doc, page, id) else {
            continue;
        };
        for h in p.unseen {
            out.push(TextIssue {
                page,
                kind: h.kind.label(),
                suspicious: h.kind.suspicious(),
            });
        }
        if p.covered_text > 0 {
            out.push(TextIssue {
                page,
                kind: "covered text",
                suspicious: true,
            });
        }
        if p.outside_text > 0 {
            out.push(TextIssue {
                page,
                kind: "text outside the page",
                suspicious: true,
            });
        }
    }
    out
}

/// Rewrites streams without the operators that paint what is to go.
struct Rewrite<'a> {
    layers: Option<&'a Layers>,
    gone: HashSet<Vec<usize>>,
    /// Width of each text operator, so that what follows it on the same line stays in place.
    steps: HashMap<Vec<usize>, f64>,
}
struct Written {
    ops: Vec<Operation>,
    res: Dictionary,
    changed: bool,
}
impl Rewrite<'_> {
    fn hides(&self, doc: &Doc, o: Option<&Object>) -> bool {
        self.layers.zip(o).is_some_and(|(l, o)| !l.shows(doc, o, 0))
    }
    fn stream(
        &self,
        doc: &mut Doc,
        data: &[u8],
        res: &Dictionary,
        path: &mut Vec<usize>,
        hidden: bool,
    ) -> Result<Written> {
        let ops = decode(data)?;
        let mut out: Vec<Operation> = Vec::with_capacity(ops.len());
        let mut res = res.clone();
        let (mut changed, mut added) = (false, Dictionary::new());
        // Open marked content: whether it hides, whether its marks are dropped, where it began, what it lost and painted.
        struct Mark {
            hides: bool,
            drop: bool,
            at: usize,
            lost: bool,
            painted: bool,
        }
        let mut marks: Vec<Mark> = vec![];
        let (mut pending, mut clips) = (vec![], false);
        for (i, op) in ops.into_iter().enumerate() {
            let off = hidden || marks.iter().any(|m| m.hides);
            path.push(i);
            let gone = off || self.gone.contains(path);
            let step = self.steps.get(path).copied().unwrap_or(0.0);
            path.pop();
            let name = op.operator.clone();
            let mut lose = |marks: &mut Vec<Mark>| {
                marks.iter_mut().for_each(|m| m.lost = true);
                changed = true;
            };
            match name.as_str() {
                "BDC" | "BMC" => {
                    let layer = op.operands.first().and_then(|o| o.as_name().ok()) == Some(b"OC");
                    let about = op.operands.get(1).map(|o| match o {
                        Object::Name(n) => doc
                            .sub(&res, "Properties")
                            .and_then(|p| p.get(n).ok())
                            .cloned()
                            .unwrap_or(Object::Null),
                        o => o.clone(),
                    });
                    let m = Mark {
                        hides: layer && self.hides(doc, about.as_ref()),
                        drop: layer && self.layers.is_some(),
                        at: out.len(),
                        lost: false,
                        painted: false,
                    };
                    if m.drop {
                        changed = true;
                    } else {
                        out.push(op);
                    }
                    marks.push(m);
                }
                "EMC" => match marks.pop() {
                    Some(m) if m.drop => {}
                    // Marks around removed content may repeat its words.
                    Some(m) if m.lost && !m.painted => {
                        out.remove(m.at);
                        marks.iter_mut().filter(|x| x.at > m.at).for_each(|x| x.at -= 1);
                    }
                    _ => out.push(op),
                },
                "m" | "l" | "c" | "v" | "y" | "h" | "re" => pending.push(op),
                "W" | "W*" => {
                    clips = true;
                    pending.push(op);
                }
                "f" | "F" | "f*" | "S" | "s" | "B" | "B*" | "b" | "b*" | "n" => {
                    let (lead, limit) = (std::mem::take(&mut pending), std::mem::take(&mut clips));
                    if gone && name != "n" {
                        lose(&mut marks);
                        if limit {
                            out.extend(lead);
                            out.push(Operation::new("n", vec![]));
                        }
                    } else {
                        out.extend(lead);
                        out.push(op);
                        marks.iter_mut().for_each(|m| m.painted = true);
                    }
                }
                "Tj" | "TJ" | "'" | "\"" if gone => {
                    lose(&mut marks);
                    if name == "\"" {
                        let v = |k: usize| op.operands.get(k).cloned().unwrap_or(0.into());
                        out.push(Operation::new("Tw", vec![v(0)]));
                        out.push(Operation::new("Tc", vec![v(1)]));
                    }
                    if name == "'" || name == "\"" {
                        out.push(Operation::new("T*", vec![]));
                    }
                    if step != 0.0 {
                        out.push(Operation::new("TJ", vec![Object::Array(vec![Object::Real(-step)])]));
                    }
                }
                "sh" | "BI" if gone => lose(&mut marks),
                "Do" => {
                    let key = op
                        .operands
                        .first()
                        .and_then(|o| o.as_name().ok())
                        .unwrap_or(b"")
                        .to_vec();
                    let target = doc.sub(&res, "XObject").and_then(|x| x.get(&key).ok()).cloned();
                    let form = target
                        .as_ref()
                        .and_then(|o| doc.get(o).as_stream().ok())
                        .map(|s| (s.dict.clone(), s.clone()));
                    let hides = gone || form.as_ref().is_some_and(|f| self.hides(doc, f.0.get(b"OC").ok()));
                    if hides {
                        lose(&mut marks);
                        continue;
                    }
                    marks.iter_mut().for_each(|m| m.painted = true);
                    let form = form.filter(|f| {
                        f.0.get(b"Subtype").and_then(Object::as_name).ok() == Some(b"Form") && path.len() < DEPTH
                    });
                    let Some((d, s)) = form else {
                        out.push(op);
                        continue;
                    };
                    let own = doc.sub(&d, "Resources").cloned();
                    let inner = own.unwrap_or_else(|| res.clone());
                    let data = doc.stream_data(&s)?;
                    path.push(i);
                    let w = self.stream(doc, &data, &inner, path, false);
                    path.pop();
                    let w = w?;
                    if !w.changed {
                        out.push(op);
                        continue;
                    }
                    // Other places may use the same drawing, so this one gets its own.
                    let mut d = d;
                    d.remove(b"Filter");
                    d.remove(b"DecodeParms");
                    d.remove(b"Length");
                    d.set("Resources", w.res);
                    let id = doc.add_stream(d, encode(w.ops)?);
                    let taken = doc.sub(&res, "XObject").cloned().unwrap_or_default();
                    let n = (1..)
                        .map(|n| format!("Cl{n}"))
                        .find(|n| !taken.has(n.as_bytes()) && !added.has(n.as_bytes()))
                        .unwrap_or_default();
                    added.set(n.as_str(), id);
                    out.push(Operation::new("Do", vec![Object::Name(n.into_bytes())]));
                    changed = true;
                }
                _ => {
                    if matches!(name.as_str(), "Tj" | "TJ" | "'" | "\"" | "sh" | "BI") {
                        marks.iter_mut().for_each(|m| m.painted = true);
                    }
                    out.push(op);
                }
            }
        }
        out.extend(pending);
        changed |= !added.is_empty();
        if changed {
            let mut x = doc.sub(&res, "XObject").cloned().unwrap_or_default();
            added.iter().for_each(|(k, v)| x.set(k.clone(), v.clone()));
            res.set("XObject", x);
        }
        changed |= trim(
            doc,
            &out,
            &mut res,
            &[("XObject", "Do", 0), ("Font", "Tf", 0), ("Properties", "BDC", 1)],
        );
        Ok(Written { ops: out, res, changed })
    }
}
/// Drops names that nothing uses any more, because each would keep its object in the file.
fn trim(doc: &Doc, ops: &[Operation], res: &mut Dictionary, what: &[(&str, &str, usize)]) -> bool {
    let mut changed = false;
    for &(category, operator, at) in what {
        let Some(mut c) = doc.sub(res, category).cloned() else {
            continue;
        };
        let used: HashSet<&[u8]> = ops
            .iter()
            .filter(|o| o.operator == operator)
            .filter_map(|o| o.operands.get(at)?.as_name().ok())
            .collect();
        // Drawings without resources of their own look names up here.
        let borrowed = c.iter().any(|(k, o)| {
            category == "XObject"
                && used.contains(k.as_slice())
                && doc
                    .get(o)
                    .as_stream()
                    .is_ok_and(|s| s.dict.has_type(b"XObject") && !s.dict.has(b"Resources") && !s.dict.has(b"Width"))
        });
        let old: Vec<Vec<u8>> = c
            .iter()
            .map(|e| e.0.clone())
            .filter(|k| !used.contains(k.as_slice()))
            .collect();
        if old.is_empty() || borrowed {
            continue;
        }
        old.iter().for_each(|k| {
            c.remove(k);
        });
        if c.is_empty() {
            res.remove(category.as_bytes());
        } else {
            res.set(category, c);
        }
        changed = true;
    }
    changed
}

/// Removes page content that nobody sees, then compares every page with how it looked before.
fn content(doc: &mut Doc, parts: &[CleanPart], note: &mut dyn FnMut(bool, &'static str)) -> Result<()> {
    let l = layers(doc);
    let has_layers = doc.catalog()?.has(b"OCProperties");
    let by_layer = parts.contains(&CleanPart::HiddenLayers) && has_layers;
    let (text, outside) = (
        parts.contains(&CleanPart::HiddenText),
        parts.contains(&CleanPart::OutsidePage),
    );
    // Pictures and drawings that no page shows any more would travel along unseen.
    for page in doc.page_ids() {
        let Ok(ops) = doc.page_content(page).and_then(|b| decode(&b)) else {
            continue;
        };
        let mut res = doc.resources(page);
        if trim(doc, &ops, &mut res, &[("XObject", "Do", 0)]) {
            doc.dict_mut(page)?.set("Resources", res);
        }
    }
    if !by_layer && !text && !outside {
        return Ok(());
    }
    let before = Pdfium::get()?.open(doc.copy().save_quickly()?, None)?;
    let mut any = false;
    for (index, page) in doc.page_ids().into_iter().enumerate() {
        let p = look(doc, index, page)?;
        let removes_text = text && !p.unseen.is_empty();
        let removes_outside = outside && !p.outside.is_empty();
        let mut w = Rewrite {
            layers: by_layer.then_some(&l),
            gone: HashSet::new(),
            steps: HashMap::new(),
        };
        if text {
            w.gone.extend(p.unseen.into_iter().map(|h| h.path));
        }
        if outside {
            w.gone.extend(p.outside);
        }
        if !by_layer && w.gone.is_empty() {
            continue;
        }
        for s in walk::walk(doc, page)?.shows {
            let k = s.size * s.stretch;
            if k.abs() > 1e-9 {
                w.steps.insert(s.path, s.advance * 1000.0 / k);
            }
        }
        let (data, res) = (doc.page_content(page)?, doc.resources(page));
        let r = w.stream(doc, &data, &res, &mut vec![], false)?;
        if r.changed {
            note(removes_text, "hidden text");
            note(removes_outside, "content outside the page");
            any = true;
            doc.set_page_content(page, encode(r.ops)?)?;
            doc.dict_mut(page)?.set("Resources", r.res);
        }
        if by_layer {
            let kept: Vec<Object> = annotations(doc, page)
                .into_iter()
                .filter(|o| {
                    doc.get(o)
                        .as_dict()
                        .map_or(true, |d| d.get(b"OC").map_or(true, |o| l.shows(doc, o, 0)))
                })
                .collect();
            if doc.dict(page)?.has(b"Annots") {
                doc.dict_mut(page)?.set("Annots", Object::Array(kept));
            }
        }
    }
    if by_layer {
        note(!l.hidden.is_empty(), "hidden layers");
        let root = doc.root_id()?;
        doc.dict_mut(root)?.remove(b"OCProperties");
        for o in doc.d.objects.values_mut() {
            match o {
                Object::Dictionary(d) => d.remove(b"OC"),
                Object::Stream(s) => s.dict.remove(b"OC"),
                _ => None,
            };
        }
    }
    if any {
        doc.drop_tags()?;
    }
    let after = Pdfium::get()?.open(doc.copy().save_quickly()?, None)?;
    if before.pages != after.pages {
        return Err(FfError::verify("pages went missing while hidden content was removed"));
    }
    for i in 0..before.pages {
        let (w, h) = before.size(i)?;
        let k = (1000.0 / w.max(h)).min(1.5);
        let (w, h) = (((w * k) as u32).max(1), ((h * k) as u32).max(1));
        let (a, b) = (
            before.tile(i, k, 0, 0, w, h, false)?,
            after.tile(i, k, 0, 0, w, h, false)?,
        );
        let other = a
            .pixels()
            .zip(b.pixels())
            .filter(|(a, b)| (0..3).any(|i| a[i].abs_diff(b[i]) > 40))
            .count();
        if a.dimensions() != b.dimensions() || other > 0 {
            return Err(FfError::verify(format!(
                "removing hidden content would change how page {} looks; leave that part in, or redact the page",
                i + 1
            )));
        }
    }
    Ok(())
}

// ---- objects ----

fn annotations(doc: &Doc, page: ObjectId) -> Vec<Object> {
    doc.dict(page)
        .ok()
        .and_then(|d| doc.key(d, "Annots"))
        .and_then(|a| a.as_array().ok())
        .cloned()
        .unwrap_or_default()
}
fn flags(doc: &Doc, d: &Dictionary) -> i64 {
    doc.key(d, "F").and_then(num).unwrap_or(0.0) as i64
}
/// Name of an action. Structure elements also use S, but aren't actions.
fn action(d: &Dictionary) -> &[u8] {
    if d.has_type(b"StructElem") || d.has(b"K") || d.has(b"P") {
        return b"";
    }
    d.get(b"S").and_then(Object::as_name).unwrap_or(b"")
}
fn active(d: &Dictionary) -> bool {
    matches!(
        action(d),
        b"JavaScript"
            | b"Launch"
            | b"SubmitForm"
            | b"ImportData"
            | b"ResetForm"
            | b"Hide"
            | b"SetOCGState"
            | b"Rendition"
            | b"Trans"
            | b"GoTo3DView"
            | b"RichMediaExecute"
            | b"GoToE"
            | b"GoToR"
            | b"Sound"
            | b"Movie"
            | b"Named"
    )
}
/// Clears actions and private data wherever they are nested in one object.
fn scrub(o: &mut Object, scripts: bool, details: bool, note: &mut dyn FnMut(bool, &'static str)) {
    let d = match o {
        Object::Array(a) => return a.iter_mut().for_each(|o| scrub(o, scripts, details, note)),
        Object::Dictionary(d) => d,
        Object::Stream(s) => &mut s.dict,
        _ => return,
    };
    if scripts {
        if active(d) {
            *d = Dictionary::new();
            return note(true, "scripts and launch actions");
        }
        // A link may start a chain of further actions.
        if matches!(action(d), b"URI" | b"GoTo") {
            note(d.remove(b"Next").is_some(), "scripts and launch actions");
        }
        for k in ["AA", "JS", "JavaScript"] {
            note(d.remove(k.as_bytes()).is_some(), "scripts and application data");
        }
    }
    if details {
        for k in ["PieceInfo", "LastModified"] {
            note(d.remove(k.as_bytes()).is_some(), "scripts and application data");
        }
        if !d.has_type(b"Metadata") {
            note(d.remove(b"Metadata").is_some(), "embedded metadata");
        }
    }
    d.iter_mut().for_each(|(_, o)| scrub(o, scripts, details, note));
    if scripts && d.get(b"A").and_then(Object::as_dict).is_ok_and(Dictionary::is_empty) {
        d.remove(b"A");
    }
}

/// Removes the chosen parts for good, keeping how the pages look.
pub fn clean(doc: &mut Doc, parts: &[CleanPart]) -> Result<()> {
    use CleanPart::*;
    let has = |p: CleanPart| parts.contains(&p);
    let mut removed: Vec<&str> = vec![];
    let mut note = |c: bool, w: &'static str| {
        if c && !removed.contains(&w) {
            removed.push(w)
        }
    };
    // Any change breaks a signature, so its remains never stay.
    crate::inspect::strip_signatures(doc)?;
    if has(Forms) && doc.catalog()?.has(b"AcroForm") {
        crate::annot::flatten(doc, false, true)?;
        note(true, "form fields");
    }
    content(doc, parts, &mut note)?;
    let root = doc.root_id()?;
    let xfa = doc.sub(doc.catalog()?, "AcroForm").is_some_and(|f| f.has(b"XFA"));
    let c = doc.dict_mut(root)?;
    for (p, k, w) in [
        (Scripts, "OpenAction", "open actions"),
        (Scripts, "AA", "automatic actions"),
        (Details, "Metadata", "XMP metadata"),
        (Details, "PieceInfo", "application data"),
        (Attachments, "AF", "attachments"),
        (Attachments, "Collection", "attachments"),
        (Details, "SpiderInfo", "web capture data"),
        (Signatures, "Perms", "usage rights"),
        (Signatures, "DSS", "signature data"),
        (Links, "URI", "web addresses"),
    ] {
        note(parts.contains(&p) && c.remove(k.as_bytes()).is_some(), w);
    }
    if has(Details) && doc.d.trailer.remove(b"Info").is_some() {
        note(true, "document information");
    }
    crate::outline::inline_destinations(doc)?;
    if has(Scripts) && has(Attachments) {
        note(
            doc.dict_mut(root)?.remove(b"Names").is_some(),
            "scripts and attachments",
        );
    } else if let Some(mut n) = doc.sub(doc.catalog()?, "Names").cloned() {
        note(has(Scripts) && n.remove(b"JavaScript").is_some(), "scripts");
        note(has(Attachments) && n.remove(b"EmbeddedFiles").is_some(), "attachments");
        doc.dict_mut(root)?.set("Names", n);
    }
    if xfa && (has(Scripts) || has(Forms)) {
        note(true, "dynamic form data");
        let mut f = doc.sub(doc.catalog()?, "AcroForm").cloned().unwrap_or_default();
        f.remove(b"XFA");
        doc.dict_mut(root)?.set("AcroForm", f);
    }
    for p in doc.page_ids() {
        let a = annotations(doc, p);
        let n = a.len();
        let mut lost: Vec<&str> = vec![];
        let kept: Vec<Object> = a
            .into_iter()
            .filter(|o| {
                let Ok(d) = doc.get(o).as_dict() else { return false };
                let kind = d.get(b"Subtype").and_then(Object::as_name).unwrap_or(b"");
                let hidden = flags(doc, d) & 2 != 0;
                let web = kind == b"Link" && doc.sub(d, "A").is_some_and(|a| action(a) == b"URI");
                let why = match kind {
                    b"Link" if web && has(Links) => "web addresses",
                    b"FileAttachment" if has(Attachments) => "attachments",
                    b"Link" | b"Widget" if !hidden => return true,
                    _ if has(Comments) => "comments and hidden annotations",
                    _ => return true,
                };
                lost.push(why);
                false
            })
            .collect();
        for w in lost {
            note(true, w);
        }
        let d = doc.dict_mut(p)?;
        if n > 0 {
            d.set("Annots", Object::Array(kept));
        }
        for (p, k, w) in [
            (Details, "Metadata", "page metadata"),
            (Details, "PieceInfo", "application data"),
            (Thumbnails, "Thumb", "thumbnails"),
            (Scripts, "AA", "automatic actions"),
            (Details, "LastModified", "timestamps"),
        ] {
            note(parts.contains(&p) && d.remove(k.as_bytes()).is_some(), w);
        }
    }
    // Fields whose widgets were just removed would keep their hidden values.
    let before = crate::forms::fields(doc).len();
    crate::forms::drop_orphans(doc)?;
    note(crate::forms::fields(doc).len() != before, "hidden form fields");
    for o in doc.d.objects.values_mut() {
        scrub(o, has(Scripts), has(Details), &mut note);
    }
    if has(PictureDetails) {
        let mut found = false;
        let ids: Vec<ObjectId> = doc.d.objects.keys().copied().collect();
        for id in ids {
            let Ok(Object::Stream(s)) = doc.d.get_object(id) else {
                continue;
            };
            // A second version of a picture, meant for printing, is never seen on screen.
            if s.dict.has(b"Alternates") {
                if let Ok(Object::Stream(s)) = doc.d.get_object_mut(id) {
                    found |= s.dict.remove(b"Alternates").is_some();
                }
            }
            let Ok(Object::Stream(s)) = doc.d.get_object(id) else {
                continue;
            };
            let Some((b, last)) = coded(doc, s) else { continue };
            let Some((new, what)) = bare_picture(&b) else { continue };
            if what.is_empty() {
                continue;
            }
            if let Ok(Object::Stream(s)) = doc.d.get_object_mut(id) {
                s.dict.set("Filter", Object::Name(last.into_bytes()));
                s.dict.remove(b"DecodeParms");
                s.set_content(new);
                found = true;
            }
        }
        note(found, "details inside pictures");
    }
    let cat = doc.catalog()?;
    let (layers, crop) = (
        cat.has(b"OCProperties"),
        !has(OutsidePage)
            && doc
                .page_ids()
                .iter()
                .any(|p| doc.dict(*p).is_ok_and(|d| d.has(b"CropBox"))),
    );
    doc.warn(
        "sanitised",
        if removed.is_empty() {
            "nothing in the chosen parts was found".into()
        } else {
            removed.join(", ")
        },
    );
    if layers {
        doc.warn(
            "layers-remain",
            "optional layers, including hidden ones, are still in the file",
        );
    }
    if crop {
        doc.warn(
            "cropped-content-remains",
            "content outside the page crop is still in the file",
        );
    }
    Ok(())
}

// ---- finding ----

/// Earlier states of a file that saved updates left readable.
pub fn earlier(source: &[u8]) -> usize {
    let ends = source.windows(5).filter(|w| *w == b"%%EOF").count();
    // Linearised files hold two markers from the start.
    let linear = source[..source.len().min(2048)]
        .windows(11)
        .any(|w| w == b"/Linearized");
    ends.saturating_sub(1 + usize::from(linear))
}

#[derive(Default)]
struct Tally {
    count: usize,
    examples: Vec<String>,
    pages: Vec<usize>,
}
impl Tally {
    fn add(&mut self, what: impl Into<String>, page: Option<usize>) {
        self.count += 1;
        let w: String = what.into().split_whitespace().collect::<Vec<_>>().join(" ");
        let w: String = if w.chars().count() > 60 {
            w.chars().take(59).chain(['…']).collect()
        } else {
            w
        };
        if !w.is_empty() && self.examples.len() < 6 && !self.examples.contains(&w) {
            self.examples.push(w);
        }
        if let Some(p) = page.filter(|p| self.pages.last() != Some(p)) {
            self.pages.push(p);
        }
    }
}

/// Lists what a file holds besides what its pages show. Works on the file as saved, so it can also check a result.
pub fn find(source: &[u8], password: Option<&str>) -> Result<Vec<HiddenItem>> {
    use CleanPart::*;
    let doc = Doc::open(source, password)?;
    let mut all: Vec<(CleanPart, bool, Tally)> = vec![];
    let mut put = |p: CleanPart, removable: bool, t: Tally| {
        if t.count > 0 {
            all.push((p, removable, t));
        }
    };
    let cat = doc.catalog()?;
    let objects = || {
        doc.d.objects.values().filter_map(|o| match o {
            Object::Dictionary(d) => Some(d),
            Object::Stream(s) => Some(&s.dict),
            _ => None,
        })
    };
    // Every dictionary, also those inside others.
    fn each<'a>(o: &'a Object, f: &mut dyn FnMut(&'a Dictionary)) {
        match o {
            Object::Array(a) => a.iter().for_each(|o| each(o, f)),
            Object::Dictionary(d) => {
                f(d);
                d.iter().for_each(|e| each(e.1, f));
            }
            Object::Stream(s) => {
                f(&s.dict);
                s.dict.iter().for_each(|e| each(e.1, f));
            }
            _ => {}
        }
    }

    let mut details = Tally::default();
    for (k, v) in doc.info().into_iter().flat_map(|i| i.iter()) {
        if let Some(v) = read_text(doc.get(v)).filter(|v| !v.trim().is_empty()) {
            details.add(format!("{}: {v}", String::from_utf8_lossy(k)), None);
        }
    }
    for d in objects() {
        if !d.has_type(b"Metadata") && d.has(b"Metadata") {
            details.add("Descriptive data (XMP)", None);
        }
        if d.has(b"PieceInfo") {
            details.add("Data of the program that made it", None);
        }
    }
    put(Details, true, details);

    let (mut pictures, mut opaque) = (Tally::default(), Tally::default());
    for o in doc.d.objects.values() {
        let Object::Stream(s) = o else { continue };
        if s.dict.has(b"Alternates") {
            pictures.add("another version of a picture", None);
        }
        let Some((b, _)) = coded(&doc, s) else { continue };
        match bare_picture(&b) {
            Some((_, what)) => what.into_iter().for_each(|w| pictures.add(w, None)),
            None => opaque.add("a picture that couldn’t be read", None),
        }
    }
    put(PictureDetails, true, pictures);
    put(PictureDetails, false, opaque);

    let mut files = Tally::default();
    for o in doc.d.objects.values() {
        each(o, &mut |d| {
            if d.has(b"EF") {
                let n = doc.key(d, "UF").or_else(|| doc.key(d, "F")).and_then(read_text);
                files.add(n.unwrap_or_else(|| "attachment".into()), None);
            }
        });
    }
    put(Attachments, true, files);

    let mut scripts = Tally::default();
    for o in doc.d.objects.values() {
        each(o, &mut |d| {
            if active(d) {
                scripts.add(String::from_utf8_lossy(action(d)), None);
            } else if d.has(b"JS") {
                scripts.add("JavaScript", None);
            }
        });
    }
    put(Scripts, true, scripts);

    let fields = crate::forms::fields(&doc);
    let mut answers = Tally::default();
    for f in &fields {
        answers.add(if f.label.is_empty() { &f.name } else { &f.label }, f.page);
    }
    if doc.sub(cat, "AcroForm").is_some_and(|f| f.has(b"XFA")) {
        answers.add("dynamic form data", None);
    }
    answers.pages.sort_unstable();
    answers.pages.dedup();
    put(Forms, true, answers);

    let l = layers(&doc);
    let mut hidden = Tally::default();
    l.names.iter().for_each(|n| hidden.add(n.as_str(), None));
    hidden.count = hidden.count.max(l.hidden.len());
    put(HiddenLayers, true, hidden);

    let (mut notes, mut links, mut thumbs) = (Tally::default(), Tally::default(), Tally::default());
    let (mut unseen, mut outside, mut covered) = (Tally::default(), Tally::default(), Tally::default());
    for (i, page) in doc.page_ids().into_iter().enumerate() {
        for o in annotations(&doc, page) {
            let Ok(d) = doc.get(&o).as_dict() else { continue };
            let k = d.get(b"Subtype").and_then(Object::as_name).unwrap_or(b"");
            match k {
                b"Link" => {
                    if let Some(u) = doc.sub(d, "A").and_then(|a| doc.key(a, "URI")).and_then(read_text) {
                        links.add(u, Some(i));
                    }
                }
                b"Popup" => {}
                b"Widget" if flags(&doc, d) & 2 == 0 => {}
                b"Widget" => notes.add("hidden field", Some(i)),
                _ => {
                    let who = doc.key(d, "T").and_then(read_text).filter(|t| !t.trim().is_empty());
                    notes.add(who.unwrap_or_else(|| String::from_utf8_lossy(k).into_owned()), Some(i));
                }
            }
        }
        if doc.dict(page)?.has(b"Thumb") {
            thumbs.add("", Some(i));
        }
        match look(&doc, i, page) {
            Ok(p) => {
                p.unseen.iter().for_each(|h| unseen.add(h.kind.label(), Some(i)));
                p.outside.iter().for_each(|_| outside.add("", Some(i)));
                p.covered.into_iter().for_each(|w| covered.add(w, Some(i)));
            }
            // Doubt is reported, never passed over.
            Err(_) => covered.add("a page that couldn’t be read", Some(i)),
        }
    }
    put(Comments, true, notes);
    put(Links, true, links);
    put(Thumbnails, true, thumbs);
    put(HiddenText, true, unseen);
    put(OutsidePage, true, outside);

    let mut signed = Tally::default();
    for d in objects().filter(|d| d.has(b"ByteRange") && d.has(b"Contents")) {
        signed.add(doc.key(d, "Name").and_then(read_text).unwrap_or_default(), None);
    }
    if cat.has(b"DSS") {
        signed.add("certificates", None);
    }
    put(Signatures, true, signed);

    let mut old = Tally::default();
    (0..earlier(source)).for_each(|_| old.add("", None));
    let mut trimmed = doc.copy();
    let stale = trimmed
        .d
        .prune_objects()
        .into_iter()
        .filter(|id| {
            let kind = doc.d.objects.get(id).and_then(|o| match o {
                Object::Dictionary(d) => Some(d),
                Object::Stream(s) => Some(&s.dict),
                _ => None,
            });
            kind.is_some_and(|d| !d.has(b"Linearized") && !d.has_type(b"XRef") && !d.has_type(b"ObjStm"))
        })
        .count();
    if stale > 0 {
        old.add("parts no page uses any more", None);
    }
    put(EarlierVersions, true, old);
    put(Covered, false, covered);
    Ok(all
        .into_iter()
        .map(|(part, removable, t)| HiddenItem {
            part,
            count: t.count,
            examples: t.examples,
            pages: t.pages,
            removable,
        })
        .collect())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn picture_details_go_and_the_picture_stays() {
        let img = image::DynamicImage::new_rgb8(24, 16);
        let plain = images::jpeg_bytes(&img, 80).unwrap();
        let mut b = plain[..2].to_vec();
        for (m, body) in [
            (0xE1u8, &b"Exif\0\0MM\0*\0\0\0\x08\0\0\0\0\0\0"[..]),
            (0xE1, b"http://ns.adobe.com/xap/1.0/\0SECRET-A"),
            (0xED, b"Photoshop 3.0\0SECRET-B"),
            (0xFE, b"SECRET-C"),
        ] {
            b.extend([0xFF, m]);
            b.extend(((body.len() + 2) as u16).to_be_bytes());
            b.extend(body);
        }
        b.extend(&plain[2..]);
        b.extend(b"SECRET-D");
        let (out, what) = bare_picture(&b).unwrap();
        assert_eq!(out, bare_picture(&plain).unwrap().0);
        assert_eq!(what.len(), 5);
        assert!(!out.windows(6).any(|w| w == b"SECRET"));
        assert!(image::load_from_memory(&out).is_ok());
        assert!(bare_picture(b"GIF89a").is_none() && bare_picture(&[0xFF, 0xD8, 0xFF]).is_none());
    }
}
