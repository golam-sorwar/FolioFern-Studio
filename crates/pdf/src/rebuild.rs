//! Turns part of a scan into real text: the letters leave the picture itself, and text that can be edited takes their place.
use crate::{
    doc::{name, Doc},
    draw::{rgb, Canvas},
    edit::{self, Patch},
    font::{Fonts, Style},
    geom::Matrix,
    images,
    render::Pdfium,
    walk::{self, Picture},
};
use ff_core::{Area, FfError, RebuildFont, RebuiltLine, Result};
use image::{DynamicImage, Rgba, RgbaImage};
use lopdf::{content::Operation, Object, ObjectId, Stream, StringFormat};

/// Difference in brightness that makes a pixel ink rather than paper.
const INK: f32 = 24.0;
/// More ink than this is a picture, not writing.
const MOST: f32 = 0.45;

pub struct Rebuild<'a> {
    /// Places whose letters leave the picture, in display points.
    pub clear: &'a [Area],
    /// Lines of each paragraph.
    pub paragraphs: &'a [Vec<RebuiltLine>],
    pub font: Option<RebuildFont>,
    /// Taken from the thickness of the strokes when not given.
    pub bold: Option<bool>,
}

/// How the letters of one line looked.
#[derive(Clone, Copy)]
struct Seen {
    colour: [u8; 3],
    /// Thickness of the strokes in points, where it could be measured.
    stem: Option<f64>,
}

pub fn rebuild(doc: &mut Doc, page: usize, q: &Rebuild) -> Result<()> {
    if q.clear.is_empty() || q.clear.iter().any(|a| !(a.w > 0.0 && a.h > 0.0)) {
        return Err(FfError::invalid("choose the text to rebuild"));
    }
    let id = doc.page(page)?;
    let geo = doc.geo(id)?;
    let shown = geo.to_display();
    let c = walk::walk(doc, id)?;
    let mut looks: Vec<Option<Seen>> = vec![None; q.clear.len()];
    let mut lossy = false;
    let mut touched = false;
    let mut changed_tags = vec![];
    // The last picture first, so that the places of the others stay as they were found.
    for p in c.pictures.iter().rev() {
        let m = p.matrix.then(shown);
        let b = m.bounds([0.0, 0.0, 1.0, 1.0]);
        let meets = |a: &&Area| {
            (a.x as f64) < b[2] && a.right() as f64 > b[0] && (a.y as f64) < b[3] && a.bottom() as f64 > b[1]
        };
        if !q.clear.iter().any(|a| meets(&a)) {
            continue;
        }
        let (Some(old), Some(back)) = (p.id, m.invert()) else {
            return Err(FfError::edit(
                "this picture is stored inside the page text and cannot be changed",
            ));
        };
        let s = doc
            .d
            .get_object(old)
            .and_then(|o| o.as_stream())
            .map_err(crate::doc::err)?;
        let f = images::filter(doc, s);
        lossy |= f.contains("DCT") || f.contains("JPX");
        let mut img = decode(doc, page, old, s)?;
        let before = img.clone();
        for (a, col) in q.clear.iter().zip(&mut looks) {
            let found = erase(&mut img, a, back)?;
            if col.is_none() {
                *col = found;
            }
        }
        if img == before {
            continue;
        }
        touched = true;
        store(doc, id, p, old, img)?;
        changed_tags.extend(&p.tags);
    }
    if !changed_tags.is_empty() {
        edit::apply(doc, id, Patch::unsay_all(changed_tags))?;
    }
    touched |= outlines(doc, id, q.clear, shown, &mut looks)?;
    if !touched {
        return Err(FfError::edit("no writing was found in the picture there"));
    }
    forget_hidden(doc, id, q.clear, shown)?;
    check_clean(doc, page, q.clear)?;

    let mut fonts = Fonts::default();
    let mut canvas = Canvas::default();
    let high = geo.size().1;
    for lines in q.paragraphs {
        // The look of what stood in the same place.
        let near = |a: &Area| {
            lines.iter().any(|l| {
                let b = &l.area;
                a.x < b.right() && a.right() > b.x && a.y < b.bottom() && a.bottom() > b.y
            })
        };
        let own: Vec<Seen> = q
            .clear
            .iter()
            .zip(&looks)
            .filter(|(a, _)| near(a))
            .filter_map(|c| *c.1)
            .collect();
        let colour = own
            .first()
            .or(looks.iter().flatten().next())
            .map_or([0; 3], |s| s.colour);
        let mut stems: Vec<f64> = own.iter().filter_map(|s| s.stem).collect();
        stems.sort_by(f64::total_cmp);
        let stem = stems.get(stems.len() / 2).copied();
        write(doc, &mut fonts, &mut canvas, lines, q, (colour, stem), high)?;
    }
    fonts.finish(doc)?;
    if !canvas.ops.is_empty() {
        canvas.place(doc, id, false)?;
    }
    if lossy {
        doc.warn("picture-saved-again", "the scan was saved again at high quality");
    }
    Ok(())
}

/// Takes away letters that are drawn as shapes. Lines, frames and larger drawings stay.
fn outlines(doc: &mut Doc, page: ObjectId, clear: &[Area], shown: Matrix, looks: &mut [Option<Seen>]) -> Result<bool> {
    let c = walk::walk(doc, page)?;
    let mut patches = vec![];
    let mut changed_tags = vec![];
    for s in c.shapes.iter().filter(|s| s.filled && !s.clips && !s.shade) {
        let b = shown.bounds(s.bounds);
        let within = |a: &Area| {
            let e = a.h as f64 * 0.25;
            b[0] >= a.x as f64 - e
                && b[1] >= a.y as f64 - e
                && b[2] <= a.right() as f64 + e
                && b[3] <= a.bottom() as f64 + e
        };
        let Some(k) = clear.iter().position(within) else {
            continue;
        };
        if looks[k].is_none() {
            looks[k] = ff_imaging::geometry::colour(&s.at.fill).ok().map(|c| Seen {
                colour: [c[0], c[1], c[2]],
                stem: None,
            });
        }
        changed_tags.extend(&s.tags);
        patches.push(Patch::shape(s, vec![]));
    }
    if patches.is_empty() {
        return Ok(false);
    }
    patches.extend(Patch::unsay_all(changed_tags));
    edit::apply(doc, page, patches)?;
    Ok(true)
}

/// Every pixel as it is shown. Formats this crate doesn't read are drawn by the page engine at their own size.
fn decode(doc: &Doc, page: usize, id: ObjectId, s: &Stream) -> Result<RgbaImage> {
    if let Some(i) = images::pixels(doc, s)? {
        return Ok(i.to_rgba8());
    }
    let size = |k: &str| doc.key(&s.dict, k).and_then(crate::doc::num).unwrap_or(0.0);
    let (w, h) = (size("Width"), size("Height"));
    if !(1.0..=20000.0).contains(&w) || !(1.0..=20000.0).contains(&h) {
        return Err(FfError::damaged("picture"));
    }
    ff_imaging::decode::check_budget(w as u32, h as u32, 4, 2)?;
    let mut one = doc.single(page)?;
    let pid = one.page(0)?;
    // A page is at most 14,400 points long, so large pictures are drawn on a smaller one at a larger scale.
    let k = (w.max(h) / 7200.0).max(1.0);
    let frame = crate::doc::rect([0.0, 0.0, w / k, h / k]);
    if let Some(Object::Stream(s)) = one.d.objects.get_mut(&id) {
        s.dict.remove(b"SMask");
        s.dict.remove(b"Mask");
    }
    one.set_page_content(
        pid,
        format!("0 g {:.4} 0 0 {:.4} 0 0 cm /FfScan Do", w / k, h / k).into_bytes(),
    )?;
    let d = one.dict_mut(pid)?;
    for x in ["Rotate", "UserUnit", "Annots", "Resources", "Group"] {
        d.remove(x.as_bytes());
    }
    let xo = lopdf::Dictionary::from_iter([("FfScan", Object::Reference(id))]);
    d.set(
        "Resources",
        lopdf::Dictionary::from_iter([("XObject", Object::Dictionary(xo))]),
    );
    d.set("Rotate", 0);
    d.set("MediaBox", frame.clone());
    d.set("CropBox", frame);
    let v = Pdfium::get()?.open(one.save_quickly()?, None)?;
    v.tile(0, k as f32, 0, 0, w as u32, h as u32, false)
}

fn light(p: &Rgba<u8>) -> f32 {
    0.299 * p[0] as f32 + 0.587 * p[1] as f32 + 0.114 * p[2] as f32
}

/// The part of a picture that shows an area, in pixels.
struct Window {
    x: u32,
    y: u32,
    w: u32,
    h: u32,
    /// Which pixels lie in the area itself.
    inside: Vec<bool>,
    ink: Vec<bool>,
}
impl Window {
    /// `back` leads from display points to the unit square of the picture.
    fn new(img: &RgbaImage, a: &Area, back: Matrix) -> Option<Self> {
        let (iw, ih) = (img.width() as f64, img.height() as f64);
        let to = back.then(Matrix([iw, 0.0, 0.0, -ih, 0.0, ih]));
        let from = to.invert()?;
        // Recognised boxes end right at the ink.
        let e = (a.h.min(a.w) as f64 * 0.12).max(0.6);
        let r = [
            a.x as f64 - e,
            a.y as f64 - e,
            a.right() as f64 + e,
            a.bottom() as f64 + e,
        ];
        // Some paper around the area helps to tell what is paper.
        let far = e * 3.0;
        let b = to.bounds([r[0] - far, r[1] - far, r[2] + far, r[3] + far]);
        let (x0, y0) = (b[0].max(0.0) as u32, b[1].max(0.0) as u32);
        let (x1, y1) = (b[2].min(iw).max(0.0) as u32, b[3].min(ih).max(0.0) as u32);
        if x1 <= x0 + 1 || y1 <= y0 + 1 {
            return None;
        }
        let (w, h) = (x1 - x0, y1 - y0);
        let inside: Vec<bool> = (0..h)
            .flat_map(|y| (0..w).map(move |x| (x, y)))
            .map(|(x, y)| {
                let (u, v) = from.apply((x0 + x) as f64 + 0.5, (y0 + y) as f64 + 0.5);
                u >= r[0] && u <= r[2] && v >= r[1] && v <= r[3]
            })
            .collect();
        let mut s = Self {
            x: x0,
            y: y0,
            w,
            h,
            ink: vec![],
            inside,
        };
        s.ink = s.find(img);
        Some(s)
    }
    /// Pixels that differ from the paper next to them. Writing covers less than half of any piece of paper.
    fn find(&self, img: &RgbaImage) -> Vec<bool> {
        let side = self.w.min(self.h).max(8);
        let l: Vec<f32> = (0..self.h)
            .flat_map(|y| (0..self.w).map(move |x| (x, y)))
            .map(|(x, y)| light(img.get_pixel(self.x + x, self.y + y)))
            .collect();
        let mut ink = vec![false; l.len()];
        for ty in (0..self.h).step_by(side as usize) {
            for tx in (0..self.w).step_by(side as usize) {
                let at = || {
                    (ty..(ty + side).min(self.h))
                        .flat_map(move |y| (tx..(tx + side).min(self.w)).map(move |x| (y * self.w + x) as usize))
                };
                let mut v: Vec<f32> = at().map(|i| l[i]).collect();
                let mid = v.len() / 2;
                let paper = *v.select_nth_unstable_by(mid, f32::total_cmp).1;
                at().for_each(|i| ink[i] = self.inside[i] && (l[i] - paper).abs() > INK);
            }
        }
        ink
    }
    fn share(&self) -> f32 {
        let n = self.inside.iter().filter(|v| **v).count().max(1);
        self.ink.iter().filter(|v| **v).count() as f32 / n as f32
    }
}

/// Fills the letters of an area with the paper around them, and says which colour they had.
fn erase(img: &mut RgbaImage, a: &Area, back: Matrix) -> Result<Option<Seen>> {
    let Some(win) = Window::new(img, a, back) else {
        return Ok(None);
    };
    let share = win.share();
    if share > MOST {
        return Err(FfError::edit(
            "the background there is a picture, so letters can't be told apart from it",
        ));
    }
    if share == 0.0 {
        return Ok(None);
    }
    let (w, h) = (win.w as usize, win.h as usize);
    // The core of the strokes gives the colour; their edges are mixed with paper.
    let at = |i: usize| (win.x + (i % w) as u32, win.y + (i / w) as u32);
    let core: Vec<usize> = (0..w * h)
        .filter(|&i| {
            let (x, y) = (i % w, i / w);
            win.ink[i]
                && x > 0
                && y > 0
                && x + 1 < w
                && y + 1 < h
                && win.ink[i - 1]
                && win.ink[i + 1]
                && win.ink[i - w]
                && win.ink[i + w]
        })
        .collect();
    let some: Vec<usize> = if core.len() > 20 {
        core
    } else {
        (0..w * h).filter(|&i| win.ink[i]).collect()
    };
    let middle = |c: usize| {
        let mut v: Vec<u8> = some
            .iter()
            .map(|&i| {
                let (x, y) = at(i);
                img.get_pixel(x, y)[c]
            })
            .collect();
        let m = v.len() / 2;
        *v.select_nth_unstable(m).1
    };
    let colour = [middle(0), middle(1), middle(2)];

    // Area over outline gives the thickness. Only what is darker than halfway counts, so blur doesn't thicken it.
    let paper = {
        let mut v: Vec<f32> = (0..w * h)
            .filter(|&i| !win.ink[i])
            .map(&at)
            .map(|(x, y)| light(img.get_pixel(x, y)))
            .collect();
        let m = v.len() / 2;
        v.get(m)
            .copied()
            .map(|_| *v.select_nth_unstable_by(m, f32::total_cmp).1)
    };
    let full = light(&Rgba([colour[0], colour[1], colour[2], 255]));
    let deep: Vec<bool> = (0..w * h)
        .map(|i| {
            let (x, y) = at(i);
            let l = light(img.get_pixel(x, y));
            win.ink[i] && paper.is_some_and(|p| (l - p).abs() > (full - p).abs() / 2.0)
        })
        .collect();
    let (mut body, mut edge) = (0f64, 0f64);
    for i in (0..w * h).filter(|&i| deep[i]) {
        let (x, y) = (i % w, i / w);
        body += 1.0;
        let side = [
            x > 0 && deep[i - 1],
            x + 1 < w && deep[i + 1],
            y > 0 && deep[i - w],
            y + 1 < h && deep[i + w],
        ];
        edge += side.iter().filter(|v| !**v).count() as f64;
    }
    // Pixels per point along the smaller side of the area.
    let m = back.0;
    let dots = (m[0].hypot(m[2]) * img.width() as f64).min(m[1].hypot(m[3]) * img.height() as f64);
    let stem = (edge > 20.0 && dots > 1.0).then(|| 2.0 * body / edge / dots);

    // The soft edge of the letters goes too.
    let reach = (w.min(h) / 24).clamp(1, 6) as isize;
    let mut gone = vec![false; w * h];
    for i in (0..w * h).filter(|&i| win.ink[i]) {
        let (x, y) = ((i % w) as isize, (i / w) as isize);
        for v in (y - reach).max(0)..=(y + reach).min(h as isize - 1) {
            for u in (x - reach).max(0)..=(x + reach).min(w as isize - 1) {
                gone[v as usize * w + u as usize] = true;
            }
        }
    }
    // Each gap continues the paper on its four sides, the nearest side counting most.
    let source = img.clone();
    let pick = |x: isize, y: isize| -> Option<[f32; 4]> {
        let q = source.get_pixel(win.x + x as u32, win.y + y as u32);
        Some([q[0] as f32, q[1] as f32, q[2] as f32, q[3] as f32])
    };
    let seek = |x: usize, y: usize, dx: isize, dy: isize| {
        let (mut u, mut v, mut n) = (x as isize, y as isize, 0f32);
        loop {
            u += dx;
            v += dy;
            n += 1.0;
            if u < 0 || v < 0 || u >= w as isize || v >= h as isize {
                return None;
            }
            if !gone[v as usize * w + u as usize] {
                return pick(u, v).map(|c| (c, 1.0 / (n * n)));
            }
        }
    };
    for i in (0..w * h).filter(|&i| gone[i]) {
        let (x, y) = (i % w, i / w);
        let (mut sum, mut all) = ([0f32; 4], 0f32);
        for (dx, dy) in [(1, 0), (-1, 0), (0, 1), (0, -1)] {
            if let Some((c, k)) = seek(x, y, dx, dy) {
                (0..4).for_each(|j| sum[j] += c[j] * k);
                all += k;
            }
        }
        if all > 0.0 {
            let (px, py) = at(i);
            img.put_pixel(px, py, Rgba(sum.map(|s| (s / all).round() as u8)));
        }
    }
    Ok(Some(Seen { colour, stem }))
}

/// Gives this page its own changed picture; other pages keep theirs.
fn store(doc: &mut Doc, page: ObjectId, p: &Picture, old: ObjectId, img: RgbaImage) -> Result<()> {
    let s = doc
        .d
        .get_object(old)
        .and_then(|o| o.as_stream())
        .map_err(crate::doc::err)?;
    let f = images::filter(doc, s);
    let mask = matches!(s.dict.get(b"ImageMask"), Ok(Object::Boolean(true)));
    let two = mask
        || f.contains("CCITT")
        || f.contains("JBIG2")
        || doc.key(&s.dict, "BitsPerComponent").and_then(crate::doc::num) == Some(1.0)
            && img.pixels().all(|p| p[0] == p[1] && p[1] == p[2]);
    let mut d = s.dict.clone();
    for k in ["Filter", "DecodeParms", "Length", "Decode"] {
        d.remove(k.as_bytes());
    }
    let new = if two {
        d.set("BitsPerComponent", 1);
        if !mask {
            d.set("ColorSpace", name("DeviceGray"));
        }
        let w = img.width() as usize;
        let mut rows = vec![0u8; w.div_ceil(8) * img.height() as usize];
        for (x, y, q) in img.enumerate_pixels().filter(|q| light(q.2) >= 128.0) {
            rows[y as usize * w.div_ceil(8) + x as usize / 8] |= 0x80 >> (x % 8);
            let _ = q;
        }
        doc.add_stream(d, rows)
    } else {
        d.set("BitsPerComponent", 8);
        let own = images::pixels(doc, s)?.is_some();
        if f.contains("DCT") || f.contains("JPX") {
            if !(own && images::is_rgb(doc, s)) {
                d.set("ColorSpace", name("DeviceRGB"));
            }
            d.set("Filter", name("DCTDecode"));
            let b = images::jpeg_bytes(&DynamicImage::ImageRgba8(img), 92)?;
            doc.d.add_object(Stream::new(d, b).with_compression(false))
        } else {
            if !(own && images::is_rgb(doc, s)) {
                d.set("ColorSpace", name("DeviceRGB"));
            }
            doc.add_stream(d, img.pixels().flat_map(|p| [p[0], p[1], p[2]]).collect())
        }
    };
    edit::edit_at(doc, page, &p.path, &mut |ops, i, res| {
        let mut xo = match res.get(b"XObject") {
            Ok(Object::Dictionary(d)) => d.clone(),
            _ => return Err(FfError::edit("the page's picture table cannot be changed")),
        };
        let n = crate::doc::add_named(&mut xo, "Ir", new.into());
        res.set("XObject", xo);
        ops[i].operands[0] = name(&n);
        Ok(())
    })?;
    edit::release_picture(doc, page, &p.path, old)
}

/// Words recognised earlier would be found twice. Those outside the areas stay where they are.
fn forget_hidden(doc: &mut Doc, page: ObjectId, clear: &[Area], shown: Matrix) -> Result<()> {
    let c = walk::walk(doc, page)?;
    let mut patches = vec![];
    let mut changed_tags = vec![];
    for s in c.shows.iter().filter(|s| s.mode == 3) {
        let m = s.matrix.then(shown);
        let hit: Vec<bool> = s
            .glyphs
            .iter()
            .map(|g| {
                let (x, y) = m.apply(g.x + g.advance / 2.0, s.size * 0.3);
                clear.iter().any(|a| {
                    let e = a.h as f64 * 0.3;
                    x >= a.x as f64 - e
                        && x <= a.right() as f64 + e
                        && y >= a.y as f64 - e
                        && y <= a.bottom() as f64 + e
                })
            })
            .collect();
        if !hit.contains(&true) {
            continue;
        }
        let unit = s.size * s.stretch / 1000.0;
        let mut list = vec![];
        for (g, gone) in s.glyphs.iter().zip(&hit) {
            list.push(if *gone && unit.abs() > 1e-9 {
                Object::Real(-g.advance / unit)
            } else {
                let b = if s.font.is_wide() {
                    (g.code as u16).to_be_bytes().to_vec()
                } else {
                    vec![g.code as u8]
                };
                Object::String(b, StringFormat::Hexadecimal)
            });
        }
        // Kept characters get their own spacing again from the state, so only gaps need numbers.
        let ops = if hit.contains(&false) {
            vec![Operation::new("TJ", vec![Object::Array(list)])]
        } else {
            vec![]
        };
        changed_tags.extend(&s.tags);
        patches.push(Patch::show(s, ops));
    }
    if patches.is_empty() {
        return Ok(());
    }
    patches.extend(Patch::unsay_all(changed_tags));
    edit::apply(doc, page, patches)
}

/// Letters kept in a separate mask, or drawn as shapes, would show through. Then nothing is changed.
fn check_clean(doc: &Doc, page: usize, clear: &[Area]) -> Result<()> {
    let mut one = doc.single(page)?;
    let v = Pdfium::get()?.open(one.save_quickly()?, None)?;
    let (w, h) = v.size(0)?;
    let img = v.render(0, 100.0)?;
    let back = Matrix::scale(1.0 / w as f64, -1.0 / h as f64).then(Matrix::translate(0.0, 1.0));
    for a in clear {
        if Window::new(&img, a, back).is_some_and(|w| w.share() > 0.03) {
            return Err(FfError::edit(
                "these letters are not part of a picture that can be cleaned, so they stay as they are",
            ));
        }
    }
    Ok(())
}

fn style(f: RebuildFont, bold: bool) -> Style {
    Style {
        serif: f == RebuildFont::Serif,
        mono: f == RebuildFont::Mono,
        bold,
        italic: false,
    }
}

/// Text size that fills the lines, and how badly width and height disagree about it.
fn fit(fonts: &mut Fonts, lines: &[RebuiltLine], st: Style) -> Result<(f64, f64)> {
    let mut sizes = vec![];
    let mut heights = vec![];
    let mut off = vec![];
    for l in lines {
        let (w, (top, low)) = (fonts.width(&l.text, st)?, fonts.ink(&l.text, st)?);
        if w > 0.0 && top > low {
            let (by_width, by_height) = (l.area.w as f64 / w, l.area.h as f64 / (top - low));
            heights.push(by_height);
            if !l.recognised {
                continue;
            }
            sizes.push(by_width);
            off.push((by_width / by_height).ln().abs());
        }
    }
    let mid = |v: &mut Vec<f64>| {
        let m = v.len() / 2;
        *v.select_nth_unstable_by(m, f64::total_cmp).1
    };
    if heights.is_empty() {
        return Ok((lines.first().map_or(12.0, |l| l.area.h as f64), 0.0));
    }
    if sizes.is_empty() {
        return Ok((mid(&mut heights), 0.0));
    }
    Ok((mid(&mut sizes), mid(&mut off)))
}

fn write(
    doc: &mut Doc,
    fonts: &mut Fonts,
    canvas: &mut Canvas,
    lines: &[RebuiltLine],
    q: &Rebuild,
    (colour, stem): ([u8; 3], Option<f64>),
    high: f64,
) -> Result<()> {
    let lines: Vec<RebuiltLine> = lines.iter().filter(|l| !l.text.trim().is_empty()).cloned().collect();
    if lines.is_empty() {
        return Ok(());
    }
    // Measuring has its own font list, so that fonts not chosen stay out of the file.
    let mut measure = Fonts::default();
    let (mut size, mut st, mut least) = (0.0, Style::default(), f64::MAX);
    let all = [RebuildFont::Sans, RebuildFont::Serif, RebuildFont::Mono];
    for f in all.into_iter().filter(|f| q.font.is_none_or(|x| x == *f)) {
        for bold in [false, true] {
            let s = style(f, bold);
            let (z, off) = fit(&mut measure, &lines, s)?;
            if q.bold.is_some_and(|b| b != bold) {
                continue;
            }
            // Strokes as part of the size, measured on pictures of these fonts at 200 dpi.
            let usual = match (f, bold) {
                (RebuildFont::Serif, false) => 0.057,
                (RebuildFont::Serif, true) => 0.085,
                (_, false) => 0.07,
                (_, true) => 0.1,
            };
            let score = off + stem.map_or(0.0, |t| (t / z / usual).ln().abs() * 0.4);
            if score < least {
                (size, st, least) = (z, s, score);
            }
        }
    }
    let size = ((size * 10.0).round() / 10.0).clamp(1.0, 1000.0);
    let paint = rgb(&format!("#{:02x}{:02x}{:02x}", colour[0], colour[1], colour[2]))?;
    for l in &lines {
        let text = l.text.trim();
        let low = measure.ink(text, st)?.1;
        let spaces = text.matches(' ').count();
        // Only gaps between words give way, and only a little, as in set text.
        canvas.space = if spaces > 0 && l.recognised {
            let gap = (l.area.w as f64 / size - measure.width(text, st)?) / spaces as f64;
            gap.clamp(-0.12, 0.8) * 1000.0
        } else {
            0.0
        };
        let base = high - l.area.bottom() as f64 - low * size;
        canvas.line(
            doc,
            fonts,
            text,
            st,
            size,
            &paint,
            Matrix::translate(l.area.x as f64, base),
        )?;
    }
    canvas.space = 0.0;
    Ok(())
}
