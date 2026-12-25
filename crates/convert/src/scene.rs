//! What stands on a page: pieces of text with their look, rules, pictures and drawings.
use ff_core::{Area, FfError, Result};
use ff_pdf::{
    annot, bidi,
    doc::read_text,
    geom::PageGeo,
    images,
    render::{union, View},
    walk::{self, Contents},
    Doc, Pdfium,
};
use lopdf::{content::Operation, Object, ObjectId};
use std::{
    collections::{HashMap, HashSet},
    rc::Rc,
    sync::Arc,
};

/// How a piece of text looks.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Look {
    pub bold: bool,
    pub italic: bool,
    pub font: String,
    /// `#rrggbb`, empty when unknown.
    pub colour: String,
    pub link: Option<String>,
}
/// Text painted in one go, in reading order.
#[derive(Debug, Clone)]
pub struct Seg {
    pub text: String,
    pub area: Area,
    pub size: f32,
    pub look: Rc<Look>,
    /// Words with their places, so a column line can fall between them.
    pub words: Vec<(String, Area)>,
    /// Clockwise degrees; 0 for ordinary text.
    pub turn: i32,
    /// 1 for raised and -1 for lowered characters.
    pub shift: i8,
    /// A table, picture or drawing that takes part in the reading order.
    pub thing: Option<usize>,
    /// A recognised text layer behind a scan.
    pub hidden: bool,
}
#[derive(Debug)]
pub struct Media {
    pub data: Vec<u8>,
    pub ext: &'static str,
}
#[derive(Debug, Clone)]
pub struct Placed {
    pub area: Area,
    pub media: Arc<Media>,
    /// Drawn from the page rather than copied out of the file.
    pub drawn: bool,
    /// Position of the operator in the page, when it can be taken out of the background.
    pub at: Option<usize>,
}
/// A rectangle or straight line that other programs can draw themselves.
#[derive(Debug, Clone)]
pub struct Drawn {
    pub area: Area,
    pub fill: Option<String>,
    pub stroke: Option<String>,
    pub width: f32,
    pub at: usize,
}
#[derive(Default)]
pub struct Scene {
    pub width: f32,
    pub height: f32,
    pub segs: Vec<Seg>,
    /// y, from, to
    pub level: Vec<[f32; 3]>,
    /// x, from, to
    pub upright: Vec<[f32; 3]>,
    pub pictures: Vec<Placed>,
    /// Drawings kept as pictures.
    pub figures: Vec<Placed>,
    pub shapes: Vec<Drawn>,
    /// Plain filled areas with their colour, in painting order.
    pub fills: Vec<(Area, String)>,
    pub scanned: bool,
    /// Things that the reading order leaves out.
    pub skipped: usize,
}

pub fn inside(a: &Area, x: f32, y: f32) -> bool {
    x >= a.x && x <= a.right() && y >= a.y && y <= a.bottom()
}
pub fn centre(a: &Area) -> (f32, f32) {
    (a.x + a.w / 2.0, a.y + a.h / 2.0)
}
pub fn shared(a: &Area, b: &Area) -> f32 {
    let w = a.right().min(b.right()) - a.x.max(b.x);
    let h = a.bottom().min(b.bottom()) - a.y.max(b.y);
    if w > 0.0 && h > 0.0 {
        w * h
    } else {
        0.0
    }
}
fn grown(a: &Area, by: f32) -> Area {
    Area {
        x: a.x - by,
        y: a.y - by,
        w: a.w + 2.0 * by,
        h: a.h + 2.0 * by,
    }
}
pub fn png(i: &image::DynamicImage) -> Result<Vec<u8>> {
    let mut c = std::io::Cursor::new(vec![]);
    i.write_to(&mut c, image::ImageFormat::Png)
        .map_err(|_| FfError::damaged("a picture could not be written"))?;
    Ok(c.into_inner())
}

/// What to prepare besides the text.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Want {
    pub pictures: bool,
    /// Turns drawings into pictures, with the words in them.
    pub figures: bool,
}
impl Want {
    pub const TEXT: Self = Self {
        pictures: false,
        figures: false,
    };
    pub const PICTURES: Self = Self {
        pictures: true,
        figures: false,
    };
    pub const ALL: Self = Self {
        pictures: true,
        figures: true,
    };
}

/// A document prepared for reading, with a second copy whose text is not painted.
pub struct Book {
    pub doc: Doc,
    view: View,
    bare: Option<View>,
    geos: Vec<PageGeo>,
    ids: Vec<ObjectId>,
    kept: HashMap<ObjectId, Arc<Media>>,
}

impl Book {
    pub fn open(bytes: &[u8]) -> Result<Self> {
        let mut doc = Doc::open(bytes, None)?;
        // What is filled in belongs to the text of the page.
        if doc.catalog()?.has(b"AcroForm") {
            annot::flatten(&mut doc, false, true)?;
        }
        let ids = doc.page_ids();
        let geos = ids.iter().map(|i| doc.geo(*i)).collect::<Result<_>>()?;
        let view = Pdfium::get()?.open(doc.save()?, None)?;
        Ok(Self {
            doc,
            view,
            bare: None,
            geos,
            ids,
            kept: HashMap::new(),
        })
    }
    pub fn len(&self) -> usize {
        self.ids.len()
    }
    pub fn is_empty(&self) -> bool {
        self.ids.is_empty()
    }

    /// The page without its text. Turned text stays, because it can't be set again in the same place.
    pub fn bare(&mut self) -> Result<&View> {
        if self.bare.is_none() {
            let mut d = self.doc.copy();
            let mut forms = HashSet::new();
            for (i, p) in self.ids.iter().enumerate() {
                strip(&mut d, *p, &self.geos[i], &HashSet::new(), &mut forms)?;
            }
            self.bare = Some(Pdfium::get()?.open(d.save()?, None)?);
        }
        self.bare.as_ref().ok_or_else(|| FfError::damaged("the page"))
    }

    /// A picture of the page as it is.
    pub fn picture(&self, i: usize) -> Result<image::RgbaImage> {
        self.view.render(i, self.sharpness(i))
    }
    fn sharpness(&self, i: usize) -> f32 {
        let (w, h) = self.geos[i].size();
        (1900.0 / (w.max(h) as f32 / 72.0)).clamp(36.0, 170.0)
    }
    /// The page without text and without the listed operators, or nothing when that leaves only paper.
    pub fn backdrop(&mut self, i: usize, without: &HashSet<usize>) -> Result<Option<image::RgbaImage>> {
        let dpi = self.sharpness(i);
        let img = if without.is_empty() {
            self.bare()?.render(i, dpi)?
        } else {
            let mut d = self.doc.single(i)?;
            let p = d.page(0)?;
            strip(&mut d, p, &self.geos[i], without, &mut HashSet::new())?;
            Pdfium::get()?.open(d.save()?, None)?.render(0, dpi)?
        };
        let plain = img.pixels().all(|p| p.0[3] == 0 || p.0[..3].iter().all(|v| *v > 250));
        Ok((!plain).then_some(img))
    }

    fn crop(&mut self, i: usize, a: &Area, dpi: f32, words: bool) -> Result<Arc<Media>> {
        let v = if words { &self.view } else { self.bare()? };
        let k = dpi / 72.0;
        let img = v.render(i, dpi)?;
        let (x, y) = ((a.x * k).max(0.0) as u32, (a.y * k).max(0.0) as u32);
        let w = ((a.w * k).ceil() as u32).clamp(1, img.width().saturating_sub(x).max(1));
        let h = ((a.h * k).ceil() as u32).clamp(1, img.height().saturating_sub(y).max(1));
        let part = image::imageops::crop_imm(&img, x.min(img.width() - 1), y.min(img.height() - 1), w, h).to_image();
        Ok(Arc::new(Media {
            data: png(&image::DynamicImage::ImageRgba8(part))?,
            ext: "png",
        }))
    }

    pub fn has_pictures(&self, i: usize) -> bool {
        walk::walk(&self.doc, self.ids[i]).is_ok_and(|c| !c.pictures.is_empty())
    }
    /// What a page holds besides text that can be set again, in words.
    pub fn flattened(&self, i: usize) -> Result<Option<String>> {
        let c = walk::walk(&self.doc, self.ids[i])?;
        let mut v = vec![];
        let mut some = |n: usize, one: &str, many: &str| match n {
            0 => {}
            1 => v.push(format!("1 {one}")),
            n => v.push(format!("{n} {many}")),
        };
        some(c.pictures.len(), "picture", "pictures");
        some(c.shapes.len(), "line or shape", "lines and shapes");
        let turned = c
            .shows
            .iter()
            .filter(|s| s.mode != 3 && turn(s, &self.geos[i]) != 0)
            .count();
        some(turned, "piece of turned text", "pieces of turned text");
        Ok((!v.is_empty()).then(|| v.join(", ")))
    }

    fn links(&self, i: usize) -> Vec<(Area, String)> {
        let d = &self.doc;
        let list = d
            .dict(self.ids[i])
            .ok()
            .and_then(|p| d.key(p, "Annots"))
            .and_then(|a| a.as_array().ok());
        let one = |o: &Object| {
            let a = d.get(o).as_dict().ok()?;
            if d.key(a, "Subtype")?.as_name().ok()? != b"Link" {
                return None;
            }
            let to = read_text(d.key(d.sub(a, "A")?, "URI")?)?;
            let safe = ["http://", "https://", "mailto:", "tel:"]
                .iter()
                .any(|s| to.to_ascii_lowercase().starts_with(s));
            safe.then_some((self.geos[i].user_to_area(d.rect_of(a, "Rect")?), to))
        };
        list.into_iter().flatten().filter_map(one).collect()
    }

    /// Reads one page. Pictures are only prepared when they are wanted.
    pub fn scene(&mut self, i: usize, want: Want) -> Result<Scene> {
        let g = self.geos[i];
        let c = walk::walk(&self.doc, self.ids[i])?;
        let (w, h) = g.size();
        let page = Area {
            x: 0.0,
            y: 0.0,
            w: w as f32,
            h: h as f32,
        };
        let mut segs = pieces(&c, &g, &self.links(i));
        if segs.is_empty() || segs.iter().any(|s| s.text.contains('\u{FFFD}')) {
            // Fonts without usable maps: fall back to the renderer's own text recovery.
            let found = self.view.text(i)?.words();
            if segs.is_empty() || found.iter().all(|w| !w.text.contains('\u{FFFD}')) {
                segs = from_words(found);
            }
        }
        segs.retain(|s| {
            let (x, y) = centre(&s.area);
            inside(&page, x, y) && !s.text.contains('\u{FFFD}')
        });
        once(&mut segs);
        let to = |b: [f64; 4]| g.user_to_area(b);
        let mut s = Scene {
            width: page.w,
            height: page.h,
            scanned: !c.pictures.is_empty() && c.shows.iter().all(|s| s.mode == 3),
            ..Default::default()
        };
        for e in &c.edges {
            let a = to(*e);
            if a.w > a.h {
                s.level.push([a.y, a.x, a.right()]);
            } else {
                s.upright.push([a.x, a.y, a.bottom()]);
            }
        }
        for x in &c.shapes {
            let area = to(x.bounds);
            let solid = x.filled && !x.shade && x.at.fill.starts_with('#');
            if solid && x.simple && area.w > 2.0 && area.h > 2.0 {
                s.fills.push((area, x.at.fill.to_string()));
            }
        }
        if want.pictures {
            self.things(i, &c, &mut s, &segs, want.figures)?;
        }
        // Words that belong to a drawing are already in its picture.
        segs.retain(|t| {
            let (x, y) = centre(&t.area);
            !s.figures.iter().any(|f| inside(&f.area, x, y))
        });
        s.segs = segs;
        Ok(s)
    }

    fn things(&mut self, i: usize, c: &Contents, s: &mut Scene, segs: &[Seg], figures: bool) -> Result<()> {
        let g = self.geos[i];
        let page = &Area {
            x: 0.0,
            y: 0.0,
            w: s.width,
            h: s.height,
        };
        let sheet = page.w * page.h;
        let has_text = !segs.is_empty();
        // Strips of one sliced picture count as one.
        let mut pics: Vec<(Area, Option<usize>, u32)> = vec![];
        for (n, p) in c.pictures.iter().enumerate() {
            let a = g.user_to_area(p.bounds());
            if a.w < 4.0 || a.h < 2.0 || shared(&a, page) < a.w * a.h * 0.3 {
                continue;
            }
            match pics.iter_mut().rev().take(3).find(|(b, _, _)| {
                (a.x - b.x).abs() < 1.0 && (a.w - b.w).abs() < 1.0 && (a.y - b.bottom()).abs() < 1.0
                    || (a.y - b.y).abs() < 1.0 && (a.h - b.h).abs() < 1.0 && (a.x - b.right()).abs() < 1.0
            }) {
                Some(b) => *b = (union(&b.0, &a), None, b.2.max(p.width)),
                None => pics.push((a, Some(n), p.width)),
            }
        }
        // Drawings: painted paths that touch each other and hold little text.
        let mut groups: Vec<(Area, usize, bool, bool)> = vec![];
        for x in c.shapes.iter().take(if figures { 20_000 } else { 0 }) {
            let a = g.user_to_area(x.bounds);
            let rule = a.w.min(a.h) < 3.0 && x.simple;
            let paper = shared(&a, page) > sheet * 0.8;
            if paper || rule && x.stroked && a.w.max(a.h) > page.w * 0.6 {
                continue;
            }
            let wide = grown(&a, 3.0);
            // A long run of curves or short strokes is a pen's, as a signature is, however small.
            let pen = x.stroked && x.lead >= 12;
            let mut all = (a, 1, !x.simple || x.shade || pen, pen);
            groups.retain(|o| {
                let hit = shared(&wide, &grown(&o.0, 0.1)) > 0.0;
                if hit {
                    all = (union(&all.0, &o.0), all.1 + o.1, all.2 | o.2, all.3 | o.3);
                }
                !hit
            });
            groups.push(all);
        }
        let grid = crate::tables::ruled(&s.level, &s.upright, segs);
        let unlined = std::cell::OnceCell::new();
        for (a, n, odd, pen) in groups {
            let words: f32 = segs.iter().map(|t| shared(&t.area, &a)).sum();
            let table = grid.iter().any(|t| shared(&t.area, &a) > 0.5 * a.w * a.h);
            let small = (a.w < 20.0 || a.h < 20.0) && !(pen && a.w >= 10.0 && a.h >= 5.0);
            if small || n < 3 && !odd || words > a.w * a.h * 0.22 || table {
                s.skipped += (odd || a.w > 20.0 && a.h > 20.0 && !table) as usize;
                continue;
            }
            // Several adjoining fills can make a single striped row look like a
            // drawing. Check its text against neighbouring rows before rasterising.
            if !pen && words > 0.0 && a.w > a.h * 2.0 {
                let tables = unlined.get_or_init(|| {
                    crate::layout::arrange(Scene {
                        width: s.width,
                        height: s.height,
                        segs: segs.to_vec(),
                        level: s.level.clone(),
                        upright: s.upright.clone(),
                        fills: s.fills.clone(),
                        ..Default::default()
                    })
                    .blocks
                    .into_iter()
                    .filter_map(|b| match b {
                        crate::layout::Block::Table { grid, .. } if grid.cols() > 1 && grid.rows() > 1 => Some(grid),
                        _ => None,
                    })
                    .collect::<Vec<_>>()
                });
                if tables.iter().any(|g| {
                    let mut columns = g.cells.iter().filter_map(|c| {
                        let (x, y) = centre(&c.area?);
                        inside(&a, x, y).then_some(c.col)
                    });
                    columns.next().is_some_and(|first| columns.any(|col| col != first))
                }) {
                    continue;
                }
            }
            let mut a = a;
            // Labels at the edge belong to it, as does a picture it is drawn on.
            let bare = a;
            for t in segs.iter().filter(|t| shared(&t.area, &bare) > 0.0) {
                a = union(&a, &t.area);
            }
            pics.retain(|p| {
                let on = shared(&p.0, &a) > 0.5 * p.0.w * p.0.h;
                if on {
                    a = union(&a, &p.0);
                }
                !on
            });
            let a = grown(&a, 1.0);
            s.figures.push(Placed {
                media: self.crop(i, &a, 200.0, true)?,
                area: a,
                drawn: true,
                at: None,
            });
        }
        for (a, n, px) in pics {
            if has_text && shared(&a, page) > sheet * 0.85 {
                // The paper or a scan, not an illustration.
                s.skipped += !s.scanned as usize;
                continue;
            }
            let p = n.map(|n| &c.pictures[n]);
            let own = p.and_then(|p| self.original(p, &g));
            let drawn = own.is_none();
            let media = match own {
                Some(m) => m,
                None => self.crop(i, &a, (px as f32 / (a.w / 72.0)).clamp(96.0, 300.0), false)?,
            };
            s.pictures.push(Placed {
                area: a,
                media,
                drawn,
                at: p.filter(|p| p.path.len() == 1).map(|p| p.path[0]),
            });
        }
        // Rectangles and lines for slides, unless something they can't be separated from covers them.
        let late: Vec<(Vec<usize>, Area)> = c
            .shapes
            .iter()
            .filter(|x| !x.simple || x.shade || x.path.len() > 1)
            .map(|x| (x.path.clone(), g.user_to_area(x.bounds)))
            .collect();
        for x in c.shapes.iter().filter(|x| x.simple && !x.shade && x.path.len() == 1) {
            let area = g.user_to_area(x.bounds);
            let own = |c: &str| c.starts_with('#').then(|| c.to_owned());
            let fill = if x.filled { own(&x.at.fill) } else { None };
            let stroke = if x.stroked { own(&x.at.stroke) } else { None };
            let faint = x.at.look.states.len() > 1;
            let under = late.iter().any(|(p, a)| *p > x.path && shared(a, &area) > 0.0);
            let straight = x.filled || area.w.min(area.h) < 0.5;
            if fill.is_none() && stroke.is_none() || under || faint || !straight && x.lead < 4 || x.at.odd_clip {
                continue;
            }
            s.shapes.push(Drawn {
                area,
                fill,
                stroke,
                width: x.width as f32,
                at: x.path[0],
            });
        }
        Ok(())
    }

    /// The stored picture, when it stands upright and uncut in ordinary colours.
    fn original(&mut self, p: &walk::Picture, g: &PageGeo) -> Option<Arc<Media>> {
        let id = p.id?;
        let m = p.matrix.then(g.to_display()).0;
        let level = m[1].abs() < 1e-3 * m[0].abs() && m[2].abs() < 1e-3 * m[3].abs() && m[0] > 0.0 && m[3] < 0.0;
        let whole = p.cut.is_none() && {
            let (b, v) = (p.matrix.bounds([0.0, 0.0, 1.0, 1.0]), p.bounds());
            b.iter().zip(v).all(|(a, b)| (a - b).abs() < 1.0)
        };
        if !level || !whole {
            return None;
        }
        if let Some(m) = self.kept.get(&id) {
            return Some(m.clone());
        }
        let Ok(Object::Stream(s)) = self.doc.d.get_object(id) else {
            return None;
        };
        if s.dict.has(b"SMask") || s.dict.has(b"Mask") {
            return None;
        }
        let img = images::pixels(&self.doc, s).ok()??;
        let media = Arc::new(if images::filter(&self.doc, s) == "DCTDecode" {
            Media {
                data: s.content.clone(),
                ext: "jpeg",
            }
        } else {
            Media {
                data: png(&img).ok()?,
                ext: "png",
            }
        });
        self.kept.insert(id, media.clone());
        Some(media)
    }
}

/// Leaves out text, except turned text and text that limits what follows, and the listed operators.
fn strip(
    d: &mut Doc,
    page: ObjectId,
    g: &PageGeo,
    without: &HashSet<usize>,
    forms: &mut HashSet<ObjectId>,
) -> Result<()> {
    let c = walk::walk(d, page)?;
    let keep: HashSet<usize> = c
        .shows
        .iter()
        .filter(|s| s.path.len() == 1 && (turn(s, g) != 0 || s.mode >= 4))
        .map(|s| s.path[0])
        .collect();
    let ops = hide_text(walk::decode(&d.page_content(page)?)?, &keep, without);
    d.set_page_content(page, walk::encode(ops)?)?;
    for id in walk::page_xobjects(d, page) {
        if !forms.insert(id) {
            continue;
        }
        let Ok(Object::Stream(s)) = d.d.get_object(id) else {
            continue;
        };
        if d.key(&s.dict, "Subtype").and_then(|n| n.as_name().ok()) != Some(b"Form") {
            continue;
        }
        let none = HashSet::new();
        let data = walk::encode(hide_text(walk::decode(&d.stream_data(s)?)?, &none, &none))?;
        if let Ok(Object::Stream(s)) = d.d.get_object_mut(id) {
            s.set_plain_content(data);
        }
    }
    Ok(())
}

/// Paints text invisibly, so that everything after it stays in its place.
fn hide_text(ops: Vec<Operation>, keep: &HashSet<usize>, without: &HashSet<usize>) -> Vec<Operation> {
    let (mut out, mut mode, mut stack) = (Vec::with_capacity(ops.len()), 0i64, vec![]);
    let set = |m: i64| Operation::new("Tr", vec![m.into()]);
    for (i, o) in ops.into_iter().enumerate() {
        if without.contains(&i) {
            // Ending a path without painting keeps a limit it may set for what follows.
            if o.operator != "Do" {
                out.push(Operation::new("n", vec![]));
            }
            continue;
        }
        match o.operator.as_str() {
            "q" => stack.push(mode),
            "Q" => mode = stack.pop().unwrap_or(mode),
            "Tr" => mode = o.operands.first().and_then(ff_pdf::doc::num).unwrap_or(0.0) as i64,
            "Tj" | "TJ" | "'" | "\"" if mode < 3 && !keep.contains(&i) => {
                out.extend([set(3), o, set(mode)]);
                continue;
            }
            _ => {}
        }
        out.push(o);
    }
    out
}

/// Clockwise degrees of a piece of text on the displayed page.
fn turn(s: &walk::Show, g: &PageGeo) -> i32 {
    let m = s.matrix.then(g.to_display()).0;
    let d = m[1].atan2(m[0]).to_degrees().round() as i32;
    if d.abs() < 3 {
        0
    } else {
        d.rem_euclid(360)
    }
}

/// Bold, italic and colour of a piece of text.
fn style(s: &walk::Show) -> (bool, bool, String) {
    let n = s.font.name.to_ascii_lowercase();
    (
        n.contains("bold") || n.contains("black") || n.contains("heavy") || s.font.style.bold,
        n.contains("italic") || n.contains("oblique") || s.font.style.italic,
        if s.mode == 3 {
            String::new()
        } else {
            s.at.fill.to_string()
        },
    )
}

/// The lines of a page. A change of font ends a line, but text that runs from the right can only be put in order
/// as a whole, so there the parts that stand side by side in one style are one line again.
fn whole_lines(c: &Contents, g: &PageGeo, links: &[(Area, String)]) -> Vec<walk::Line> {
    let lines = walk::lines(c);
    let from_right = |l: &walk::Line| {
        l.shows.iter().any(|s| {
            let s = &c.shows[*s];
            let said = s.said.iter().flat_map(|w| w.1.chars());
            said.chain(s.glyphs.iter().flat_map(|g| g.text.chars()))
                .any(bidi::is_rtl)
        })
    };
    if !lines.iter().any(from_right) {
        return lines;
    }
    struct Place {
        line: walk::Line,
        /// Direction of the baseline, how far it is from the origin, and where the line starts and ends on it.
        turn: i32,
        off: f64,
        from: f64,
        to: f64,
        unit: f64,
        em: f64,
        look: (bool, bool, String, Option<String>),
    }
    let mut at: Vec<Place> = lines
        .into_iter()
        .map(|line| {
            let s = &c.shows[line.shows[0]];
            let m = s.matrix.0;
            let unit = m[0].hypot(m[1]).max(1e-9);
            let (x, y) = (m[0] / unit, m[1] / unit);
            let start = m[4] * x + m[5] * y;
            let ends = line.glyphs.iter().fold((f64::MAX, f64::MIN), |e, g| {
                (e.0.min(g.x * unit), e.1.max((g.x + g.advance) * unit))
            });
            let (cx, cy) = centre(&g.user_to_area(walk::line_box(c, &line, 0..line.glyphs.len())));
            let (bold, italic, colour) = style(s);
            let link = links.iter().find(|l| inside(&l.0, cx, cy)).map(|l| l.1.clone());
            Place {
                turn: y.atan2(x).to_degrees().round() as i32,
                off: m[5] * x - m[4] * y,
                from: start + ends.0,
                to: start + ends.1,
                unit,
                em: s.size.abs() * s.stretch.abs() * unit,
                look: (bold, italic, colour, link),
                line,
            }
        })
        .collect();
    at.sort_by(|a, b| a.turn.cmp(&b.turn).then(a.off.total_cmp(&b.off)));
    // Number the baselines, so that the parts of each can be taken from its start.
    let mut base = (i32::MIN, 0.0, 0usize);
    let mut at: Vec<(usize, Place)> = at
        .into_iter()
        .map(|p| {
            if p.turn != base.0 || p.off - base.1 > 0.05 * p.em {
                base = (p.turn, p.off, base.2 + 1);
            }
            (base.2, p)
        })
        .collect();
    at.sort_by(|a, b| a.0.cmp(&b.0).then(a.1.from.total_cmp(&b.1.from)));
    let mut out: Vec<(usize, Place)> = vec![];
    for (n, p) in at {
        if let Some((_, l)) = out.last_mut().filter(|l| l.0 == n) {
            let gap = p.from - l.to;
            let f = &c.shows[l.line.shows[0]];
            let s = &c.shows[p.line.shows[0]];
            // Letters painted apart from their words overlap the line without covering any of it.
            let inked = |line: &walk::Line, x: f64, unit: f64| -> Vec<(f64, f64)> {
                let g = line.glyphs.iter().filter(|g| !g.text.trim().is_empty());
                g.map(|g| (x + g.x * unit, x + (g.x + g.advance) * unit)).collect()
            };
            let start = |s: &walk::Show| {
                let m = s.matrix.0;
                (m[4] * m[0] + m[5] * m[1]) / m[0].hypot(m[1]).max(1e-9)
            };
            let beside = gap > -0.3 * l.em && gap < l.em;
            if (beside
                || gap < 0.0 && walk::fit_between(inked(&l.line, start(f), l.unit), inked(&p.line, start(s), p.unit)))
                && l.look == p.look
                && f.mode == s.mode
                && (l.unit - p.unit).abs() < 1e-3 * l.unit
                && (from_right(&l.line) || from_right(&p.line))
            {
                let m = f.matrix.0;
                let (dx, dy) = (s.matrix.0[4] - m[4], s.matrix.0[5] - m[5]);
                let along = (dx * m[0] + dy * m[1]) / (l.unit * l.unit);
                l.line.glyphs.extend(p.line.glyphs.into_iter().map(|mut g| {
                    g.x += along;
                    g
                }));
                l.line.shows.extend(p.line.shows);
                l.line.text += &p.line.text;
                l.to = l.to.max(p.to);
                continue;
            }
        }
        out.push((n, p));
    }
    out.into_iter().map(|p| p.1.line).collect()
}

fn pieces(c: &Contents, g: &PageGeo, links: &[(Area, String)]) -> Vec<Seg> {
    let mut out: Vec<Seg> = vec![];
    let mut spoken = HashSet::new();
    for l in whole_lines(c, g, links) {
        let first = &c.shows[l.shows[0]];
        let m = first.matrix.0;
        let size = (first.size.abs() * m[2].hypot(m[3]) * g.unit) as f32;
        let turn = turn(first, g);
        let em = first.size.abs() * first.stretch.abs();
        let owner: Vec<usize> = l
            .shows
            .iter()
            .flat_map(|s| std::iter::repeat_n(*s, c.shows[*s].glyphs.len()))
            .collect();
        // Where the file says what a stretch of letters stands for, its first one says it all.
        let said: Vec<Option<&str>> = l
            .glyphs
            .iter()
            .zip(&owner)
            .map(|(g, s)| match &c.shows[*s].said {
                Some((n, words)) => spoken.insert(*n).then_some(&**words),
                None => (!c.shows[*s].font.silent(g.code)).then_some(g.text.as_str()),
            })
            .collect();
        let texts: Vec<&str> = said.iter().map(|t| t.unwrap_or("")).collect();
        let rtl = texts.iter().any(|t| t.chars().any(bidi::is_rtl));
        // Letters that run from the right are mostly painted from the left, so they are put in reading order.
        // A blank between them has its place in that order too, so it is noted before they are moved.
        let mut order: Vec<Option<usize>> = (0..texts.len()).map(Some).collect();
        let mut turned: HashMap<usize, String> = HashMap::new();
        if rtl {
            let mut seen: Vec<usize> = (0..texts.len()).collect();
            seen.sort_by(|a, b| l.glyphs[*a].x.total_cmp(&l.glyphs[*b].x));
            let mut shown: Vec<(Option<usize>, &str)> = vec![];
            for (k, &i) in seen.iter().enumerate() {
                if let Some(&p) = k.checked_sub(1).and_then(|k| seen.get(k)) {
                    let (p, n) = (&l.glyphs[p], &l.glyphs[i]);
                    if n.x - (p.x + p.advance) > 0.18 * em {
                        shown.push((None, " "));
                    }
                }
                shown.push((Some(i), texts[i]));
            }
            let plain: Vec<&str> = shown.iter().map(|s| s.1).collect();
            let right = bidi::reads_from_right(plain.iter().copied());
            let (read, against) = bidi::reading(&plain, right);
            order = read.iter().map(|&k| shown[k].0).collect();
            // Some files name a bracket among these letters after its look rather than its meaning.
            let back = || read.iter().zip(&against).filter(|r| *r.1 != right).map(|r| shown[*r.0]);
            if bidi::brackets_by_look(back().map(|s| s.1)) {
                for (i, text) in back().filter_map(|s| Some((s.0?, s.1))) {
                    if text.chars().any(|c| bidi::mirrored(c).is_some()) {
                        turned.insert(i, text.chars().map(|c| bidi::mirrored(c).unwrap_or(c)).collect());
                    }
                }
            }
        }
        let unseen = first.at.clip.is_some_and(|k| {
            let b = walk::line_box(c, &l, 0..l.glyphs.len());
            b[2] <= k[0] || b[0] >= k[2] || b[3] <= k[1] || b[1] >= k[3]
        });
        if unseen || size < 0.5 {
            continue;
        }
        let look = |i: usize, a: &Area| {
            let s = &c.shows[owner[i]];
            let (bold, italic, colour) = style(s);
            let (x, y) = centre(a);
            Look {
                bold,
                italic,
                font: s.font.name.clone(),
                colour,
                link: links.iter().find(|l| inside(&l.0, x, y)).map(|l| l.1.clone()),
            }
        };
        let mut cur: Option<Seg> = None;
        let mut word = true;
        let mut before: Option<usize> = None;
        let mut spaced = false;
        for i in order {
            let Some(i) = i else {
                (word, spaced) = (true, true);
                if let Some(s) = cur.as_mut().filter(|s| !s.text.ends_with(' ')) {
                    s.text.push(' ');
                }
                continue;
            };
            let x = &l.glyphs[i];
            let gap = !rtl
                && before.is_some_and(|p| {
                    let p = &l.glyphs[p];
                    x.x - (p.x + p.advance) > 0.18 * em
                });
            let led = spaced || before.is_some_and(|p| said[p].is_some_and(|t| t.trim().is_empty()));
            (before, spaced) = (Some(i), false);
            // A letter whose words were already said only widens what stands there.
            let text = turned.get(&i).map_or(said[i].unwrap_or(""), String::as_str);
            let blank = said[i].is_some() && text.trim().is_empty();
            if blank || gap {
                word = true;
                if let Some(s) = cur.as_mut().filter(|s| !s.text.ends_with(' ')) {
                    s.text.push(' ');
                }
                if blank {
                    continue;
                }
            }
            let area = g.user_to_area(walk::line_box(c, &l, i..i + 1));
            let k = look(i, &area);
            if cur.as_ref().is_some_and(|s| *s.look != k && !rtl) {
                out.extend(cur.take());
                word = true;
            }
            let s = cur.get_or_insert_with(|| Seg {
                // A leading space marks a word break that the box alone would hide.
                text: if led || gap { " ".into() } else { String::new() },
                area,
                size,
                look: Rc::new(k),
                words: vec![],
                turn,
                shift: 0,
                thing: None,
                hidden: first.mode == 3,
            });
            s.text += text;
            s.area = union(&s.area, &area);
            match s.words.last_mut().filter(|_| !word) {
                Some(w) => {
                    w.0 += text;
                    w.1 = union(&w.1, &area);
                }
                None => s.words.push((text.to_owned(), area)),
            }
            word = false;
        }
        out.extend(cur);
    }
    out.retain(|s| !s.text.trim().is_empty());
    for s in out
        .iter_mut()
        .filter(|s| s.text.contains(|c| ('\u{F000}'..='\u{F0FF}').contains(&c)))
    {
        // Marks from symbol fonts have codes of their own, which show as boxes in any other font.
        let text = s
            .text
            .replace('\u{F0B7}', "•")
            .replace('\u{F0A7}', "▪")
            .replace('\u{F0D8}', "➢")
            .replace(['\u{F0FC}', '\u{F0FE}'], "✓")
            .replace(['\u{F0E0}', '\u{F0AE}'], "→")
            .replace('\u{F02D}', "–");
        if !text.contains(|c| ('\u{F000}'..='\u{F0FF}').contains(&c)) {
            s.text = text;
            s.look = Rc::new(Look {
                font: String::new(),
                ..(*s.look).clone()
            });
        }
    }
    out
}
fn from_words(w: Vec<ff_core::Word>) -> Vec<Seg> {
    let look = Rc::new(Look::default());
    w.into_iter()
        .map(|w| Seg {
            size: w.area.h * 0.8,
            words: vec![(w.text.clone(), w.area)],
            text: w.text,
            area: w.area,
            look: look.clone(),
            turn: 0,
            shift: 0,
            thing: None,
            hidden: false,
        })
        .collect()
}

/// Drops text painted twice to look bold, and a recognised layer behind text that is there anyway.
fn once(segs: &mut Vec<Seg>) {
    let mut seen: HashMap<String, Vec<Area>> = HashMap::new();
    let solid: Vec<Area> = segs.iter().filter(|s| !s.hidden).map(|s| s.area).collect();
    let mixed = solid.len() < segs.len() && !solid.is_empty();
    segs.retain(|s| {
        let all = s.area.w * s.area.h;
        if mixed && s.hidden && solid.iter().map(|a| shared(a, &s.area)).sum::<f32>() > all * 0.5 {
            return false;
        }
        let known = seen.entry(s.text.trim().to_owned()).or_default();
        if known.iter().any(|a| shared(a, &s.area) > all * 0.75) {
            return false;
        }
        known.push(s.area);
        true
    });
}
