//! Comments and mark-up, always with their own appearance so every viewer agrees.
use crate::{
    doc::{add_named, name, read_text, rect, text, Doc},
    draw::{self, Canvas},
    font::{Fonts, Style},
    geom::Matrix,
};
use ff_core::{AnnotKind, AnnotationInfo, Area, FfError, Point, Result, ReviewStatus, ShapeKind};
use lopdf::{Dictionary, Object, ObjectId};
use std::{
    collections::{HashMap, HashSet},
    fmt::Write,
    hash::{BuildHasher, Hasher},
};

fn ids(doc: &Doc, page: ObjectId) -> Vec<Object> {
    doc.dict(page)
        .ok()
        .and_then(|p| doc.key(p, "Annots"))
        .and_then(|a| a.as_array().ok())
        .cloned()
        .unwrap_or_default()
}
pub fn attach(doc: &mut Doc, page: ObjectId, annot: ObjectId) -> Result<()> {
    let mut a = ids(doc, page);
    a.push(annot.into());
    doc.dict_mut(page)?.set("Annots", Object::Array(a));
    Ok(())
}
fn kind(d: &Dictionary) -> String {
    d.get(b"Subtype")
        .and_then(Object::as_name)
        .map(|n| String::from_utf8_lossy(n).into_owned())
        .unwrap_or_default()
}

/// A decision travels as a hidden comment that answers another one.
fn decision(doc: &Doc, d: &Dictionary) -> Option<Option<ReviewStatus>> {
    d.get(b"IRT").ok()?;
    let state = doc.key(d, "State").and_then(read_text)?;
    let model = doc.key(d, "StateModel").and_then(read_text).unwrap_or_default();
    Some(match (model.as_str(), state.as_str()) {
        ("Marked", _) => None,
        (_, "Accepted") => Some(ReviewStatus::Accepted),
        (_, "Rejected") => Some(ReviewStatus::Rejected),
        (_, "Cancelled") => Some(ReviewStatus::Cancelled),
        (_, "Completed") => Some(ReviewStatus::Completed),
        _ => Some(ReviewStatus::None),
    })
}
fn hex(v: &[f64]) -> String {
    let c = |x: f64| (x.clamp(0.0, 1.0) * 255.0).round() as u8;
    match v {
        [g] => format!("#{0:02x}{0:02x}{0:02x}", c(*g)),
        [r, g, b] => format!("#{:02x}{:02x}{:02x}", c(*r), c(*g), c(*b)),
        [x, y, z, k] => {
            let f = |v: f64| c((1.0 - v) * (1.0 - k));
            format!("#{:02x}{:02x}{:02x}", f(*x), f(*y), f(*z))
        }
        _ => String::new(),
    }
}

pub fn list(doc: &Doc, page: usize) -> Result<Vec<AnnotationInfo>> {
    let id = doc.page(page)?;
    let g = doc.geo(id)?;
    let all = ids(doc, id);
    let at: HashMap<ObjectId, usize> = all
        .iter()
        .enumerate()
        .filter_map(|(i, o)| Some((o.as_reference().ok()?, i)))
        .collect();
    let answers = |d: &Dictionary| {
        d.get(b"IRT")
            .ok()?
            .as_reference()
            .ok()
            .and_then(|r| at.get(&r).copied())
    };
    let mut decided: HashMap<usize, (ReviewStatus, String)> = HashMap::new();
    let mut out: Vec<AnnotationInfo> = vec![];
    for (index, o) in all.iter().enumerate() {
        let Ok(d) = doc.get(o).as_dict() else { continue };
        let kind = kind(d);
        if matches!(kind.as_str(), "" | "Widget" | "Popup" | "Link") {
            continue;
        }
        let s = |k: &str| doc.key(d, k).and_then(read_text).unwrap_or_default();
        if let Some(state) = decision(doc, d) {
            if let (Some(state), Some(to)) = (state, answers(d)) {
                decided.insert(to, (state, s("T")));
            }
            continue;
        }
        let Some(r) = doc.rect_of(d, "Rect") else { continue };
        out.push(AnnotationInfo {
            page,
            index,
            area: g.user_to_area(r),
            contents: s("Contents"),
            author: s("T"),
            kind,
            reply_to: answers(d),
            status: ReviewStatus::None,
            status_by: String::new(),
            modified: doc
                .key(d, "M")
                .or_else(|| doc.key(d, "CreationDate"))
                .and_then(read_text)
                .and_then(|m| crate::sign::tidy_date(&m)),
            colour: doc.key(d, "C").map(|c| hex(&doc.numbers(c))).unwrap_or_default(),
        });
    }
    for a in &mut out {
        if let Some((s, by)) = decided.remove(&a.index) {
            (a.status, a.status_by) = (s, by);
        }
    }
    Ok(out)
}
pub fn list_all(doc: &Doc) -> Result<Vec<AnnotationInfo>> {
    let mut out = vec![];
    for p in 0..doc.page_ids().len() {
        out.extend(list(doc, p)?);
    }
    Ok(out)
}

/// A name for a new comment. It carries nothing about the computer or the moment.
fn fresh_name() -> String {
    let n = || std::collections::hash_map::RandomState::new().build_hasher().finish();
    format!("{:016x}{:016x}", n(), n())
}
/// A comment that answers another. `extra` turns it into a decision.
fn answer(
    doc: &mut Doc,
    page: usize,
    index: usize,
    contents: &str,
    author: &str,
    extra: &[(&str, Object)],
) -> Result<()> {
    let id = doc.page(page)?;
    let to = ids(doc, id)
        .get(index)
        .and_then(|o| o.as_reference().ok())
        .ok_or_else(|| FfError::edit("the comment no longer exists"))?;
    let parent = doc.dict(to)?.clone();
    if matches!(kind(&parent).as_str(), "" | "Widget" | "Popup" | "Link") {
        return Err(FfError::edit("this is not a comment"));
    }
    let r = doc.rect_of(&parent, "Rect").unwrap_or_default();
    // Some programs find a comment by its name only.
    if !parent.has(b"NM") {
        doc.dict_mut(to)?.set("NM", text(&fresh_name()));
    }
    let now = crate::sign::now();
    // Hidden from the page and from print: programs show answers in their list of comments.
    let mut d = Dictionary::from_iter([
        ("Type", name("Annot")),
        ("Subtype", name("Text")),
        ("Rect", rect([r[0], r[3] - 1.0, r[0] + 1.0, r[3]])),
        ("P", id.into()),
        ("F", 30.into()),
        ("Contents", text(contents)),
        ("NM", text(&fresh_name())),
        ("M", Object::string_literal(now.clone())),
        ("CreationDate", Object::string_literal(now)),
        ("IRT", to.into()),
        ("RT", name("R")),
    ]);
    if !author.is_empty() {
        d.set("T", text(author));
    }
    for (k, v) in extra {
        d.set(*k, v.clone());
    }
    let a = doc.d.add_object(d);
    attach(doc, id, a)
}
pub fn reply(doc: &mut Doc, page: usize, index: usize, contents: &str, author: &str) -> Result<()> {
    if contents.trim().is_empty() {
        return Err(FfError::invalid("write a reply first"));
    }
    answer(doc, page, index, contents.trim(), author, &[])
}
fn state_name(s: ReviewStatus) -> &'static str {
    match s {
        ReviewStatus::None => "None",
        ReviewStatus::Accepted => "Accepted",
        ReviewStatus::Rejected => "Rejected",
        ReviewStatus::Cancelled => "Cancelled",
        ReviewStatus::Completed => "Completed",
    }
}
pub fn set_status(doc: &mut Doc, page: usize, index: usize, status: ReviewStatus, author: &str) -> Result<()> {
    let s = state_name(status);
    let extra = [
        ("State", Object::string_literal(s)),
        ("StateModel", Object::string_literal("Review")),
    ];
    answer(doc, page, index, s, author, &extra)
}

/// Appearance drawn in upright page space; the matrix maps it onto the page.
fn appearance(doc: &mut Doc, c: Canvas, b: [f64; 4], page: ObjectId) -> Result<Object> {
    let m = doc.geo(page)?.from_upright();
    let id = c.form(doc, b);
    if let Ok(Object::Stream(s)) = doc.d.get_object_mut(id) {
        s.dict
            .set("Matrix", Object::Array(m.0.iter().map(|v| Object::Real(*v)).collect()));
    }
    Ok(Object::Dictionary(Dictionary::from_iter([("N", id.into())])))
}

fn highlight(c: &mut Canvas, boxes: &[[f64; 4]], col: &str) {
    let n = add_named(
        &mut c.states,
        "Gm",
        Object::Dictionary(Dictionary::from_iter([("BM", name("Multiply"))])),
    );
    let _ = writeln!(c.ops, "/{n} gs {col} rg");
    for b in boxes {
        let _ = writeln!(
            c.ops,
            "{:.2} {:.2} {:.2} {:.2} re f",
            b[0],
            b[1],
            b[2] - b[0],
            b[3] - b[1]
        );
    }
}

/// The lines of an underline, a strike through or a wavy underline.
fn rule(c: &mut Canvas, k: AnnotKind, boxes: &[[f64; 4]], col: &str) {
    let _ = writeln!(c.ops, "{col} RG");
    for b in boxes {
        let t = b[3] - b[1];
        let w = (t * 0.06).max(0.5);
        let _ = write!(c.ops, "{w:.2} w ");
        let y = if k == AnnotKind::StrikeOut {
            b[1] + t * 0.42
        } else {
            b[1] + t * 0.08
        };
        if k == AnnotKind::Squiggly {
            let s = (t * 0.12).max(1.0);
            let _ = write!(c.ops, "{:.2} {y:.2} m ", b[0]);
            let (mut x, mut i) = (b[0] + s, 1);
            while x < b[2] && i < 10_000 {
                let _ = write!(c.ops, "{x:.2} {:.2} l ", y + if i % 2 == 1 { s } else { 0.0 });
                x += s;
                i += 1;
            }
            c.ops += "S\n";
        } else {
            let _ = writeln!(c.ops, "{:.2} {y:.2} m {:.2} {y:.2} l S", b[0], b[2]);
        }
    }
}

/// The small sheet that stands for a note, with its top left corner given. Returns the room it takes.
fn note_icon(c: &mut Canvas, x: f64, y: f64, col: &str) -> [f64; 4] {
    // The writing on it has to show whatever colour the note is.
    let dark = col.split(' ').filter_map(|v| v.parse::<f64>().ok()).sum::<f64>() < 1.2;
    let ink = if dark { "1" } else { "0.2" };
    let _ = write!(
        c.ops,
        "{col} rg 0.2 G 0.8 w {:.2} {:.2} 18 18 re B {ink} G 1.2 w ",
        x + 1.0,
        y - 19.0
    );
    for i in 0..3 {
        let at = y - 6.0 - 4.0 * i as f64;
        let _ = write!(c.ops, "{:.2} {at:.2} m {:.2} {at:.2} l S ", x + 5.0, x + 15.0);
    }
    [x, y - 20.0, x + 20.0, y]
}

/// Gives comments that bring no drawing the one a reader would show for them, so that they can be painted into a
/// page. Those whose look can't be told from what they hold, such as free text and stamps, are left as they are.
pub(crate) fn draw_missing(doc: &mut Doc) -> Result<()> {
    for page in doc.page_ids() {
        let mut list = ids(doc, page);
        let up = doc.geo(page)?.to_upright();
        let mut changed = false;
        for o in list.iter_mut() {
            let Ok(d) = doc.get(o).as_dict() else { continue };
            let flags = doc.key(d, "F").and_then(crate::doc::num).unwrap_or(0.0) as i64;
            let drawn = doc.sub(d, "AP").is_some_and(|a| a.has(b"N"));
            // A reply belongs to the comment it answers and has no mark of its own.
            if drawn || flags & (2 | 32) != 0 || d.has(b"IRT") {
                continue;
            }
            let Some(area) = doc.rect_of(d, "Rect") else { continue };
            let mut bb = up.bounds(area);
            let kind = kind(d);
            let colour = |key: &str| match doc.key(d, key).map(|c| doc.numbers(c)).as_deref() {
                Some([g]) => Some(format!("{g:.4} {g:.4} {g:.4}")),
                Some([r, g, b]) => Some(format!("{r:.4} {g:.4} {b:.4}")),
                _ => None,
            };
            let points = |o: &Object| -> Vec<(f64, f64)> {
                let n = doc.numbers(o);
                n.as_chunks::<2>().0.iter().map(|p| up.apply(p[0], p[1])).collect()
            };
            let marked = || -> Vec<[f64; 4]> {
                let quads = doc.key(d, "QuadPoints").map(&points).unwrap_or_default();
                let boxes: Vec<_> = quads
                    .as_chunks::<4>()
                    .0
                    .iter()
                    .map(|q| {
                        q.iter().fold([f64::MAX, f64::MAX, f64::MIN, f64::MIN], |a, p| {
                            [a[0].min(p.0), a[1].min(p.1), a[2].max(p.0), a[3].max(p.1)]
                        })
                    })
                    .collect();
                if boxes.is_empty() {
                    vec![bb]
                } else {
                    boxes
                }
            };
            let width = doc
                .sub(d, "BS")
                .and_then(|b| doc.key(b, "W"))
                .and_then(crate::doc::num)
                .unwrap_or(1.0)
                .clamp(0.0, 100.0);
            let line = colour("C").unwrap_or_else(|| "0 0 0".into());
            let mut c = Canvas::default();
            if let Some(a) = doc.key(d, "CA").and_then(crate::doc::num) {
                c.alpha(a as f32);
            }
            match kind.as_str() {
                "Text" => {
                    let col = colour("C").unwrap_or_else(|| "1 0.85 0.2".into());
                    bb = note_icon(&mut c, bb[0], bb[3], &col);
                }
                "Highlight" => highlight(&mut c, &marked(), &colour("C").unwrap_or_else(|| "1 1 0".into())),
                "Underline" => rule(&mut c, AnnotKind::Underline, &marked(), &line),
                "StrikeOut" => rule(&mut c, AnnotKind::StrikeOut, &marked(), &line),
                "Squiggly" => rule(&mut c, AnnotKind::Squiggly, &marked(), &line),
                "Square" | "Circle" => {
                    let shape = if kind == "Square" {
                        ShapeKind::Rectangle
                    } else {
                        ShapeKind::Ellipse
                    };
                    let h = width / 2.0;
                    let corners = [(bb[0] + h, bb[1] + h), (bb[2] - h, bb[3] - h)];
                    let fill = colour("IC");
                    if let Some(f) = &fill {
                        let _ = writeln!(c.ops, "{f} rg");
                    }
                    let paint = match (fill.is_some(), colour("C").is_some() && width > 0.0) {
                        (true, true) => "B",
                        (true, false) => "f",
                        (false, _) => "S",
                    };
                    let path = draw::path(shape, &corners, &[], width)?;
                    let _ = writeln!(c.ops, "{line} RG {width:.2} w {path} {paint}");
                }
                "Line" | "Ink" => {
                    let strokes: Vec<Vec<(f64, f64)>> = match doc.key(d, "InkList").and_then(|a| a.as_array().ok()) {
                        Some(a) => a.iter().map(&points).collect(),
                        None => doc.key(d, "L").map(&points).into_iter().collect(),
                    };
                    if strokes.iter().all(|s| s.len() < 2) {
                        continue;
                    }
                    for s in strokes.iter().filter(|s| s.len() > 1) {
                        let path = draw::path(ShapeKind::Polyline, s, &[], width)?;
                        let _ = writeln!(c.ops, "{line} RG {width:.2} w 1 J 1 j {path} S");
                    }
                }
                _ => continue,
            }
            let mut d = d.clone();
            d.set("Rect", rect(doc.geo(page)?.from_upright().bounds(bb)));
            d.set("AP", appearance(doc, c, bb, page)?);
            match o {
                Object::Reference(id) => {
                    doc.d.objects.insert(*id, Object::Dictionary(d));
                }
                _ => *o = Object::Dictionary(d),
            }
            changed = true;
        }
        if changed {
            doc.dict_mut(page)?.set("Annots", Object::Array(list));
        }
    }
    Ok(())
}

#[allow(clippy::too_many_arguments)]
pub fn add(
    doc: &mut Doc,
    page: usize,
    k: AnnotKind,
    areas: &[Area],
    points: &[Point],
    colour: &str,
    contents: &str,
    author: &str,
) -> Result<()> {
    add_drawn(doc, page, k, areas, points, &[], colour, contents, author).map(|_| ())
}
/// As [`add`]. `breaks` are the points where the pen was lifted.
#[allow(clippy::too_many_arguments)]
pub fn add_drawn(
    doc: &mut Doc,
    page: usize,
    k: AnnotKind,
    areas: &[Area],
    points: &[Point],
    breaks: &[usize],
    colour: &str,
    contents: &str,
    author: &str,
) -> Result<ObjectId> {
    let id = doc.page(page)?;
    let g = doc.geo(id)?;
    let h = g.size().1;
    let col = draw::rgb(colour)?;
    let up = |a: &Area| [a.x as f64, h - a.bottom() as f64, a.right() as f64, h - a.y as f64];
    let boxes: Vec<[f64; 4]> = areas.iter().map(up).collect();
    if k == AnnotKind::Ink && points.len() < 2 || k != AnnotKind::Ink && boxes.is_empty() {
        return Err(FfError::invalid("mark something on the page first"));
    }
    let mut c = Canvas::default();
    let mut f = Fonts::default();
    let mut d = Dictionary::from_iter([
        ("Type", name("Annot")),
        ("F", 4.into()),
        ("P", id.into()),
        ("Contents", text(contents)),
        ("NM", text(&fresh_name())),
        ("M", Object::string_literal(crate::sign::now())),
    ]);
    d.set(
        "C",
        Object::Array(
            col.split(' ')
                .filter_map(|v| v.parse().ok())
                .map(Object::Real)
                .collect(),
        ),
    );
    if !author.is_empty() {
        d.set("T", text(author));
    }
    let mut bb = boxes.iter().fold([f64::MAX, f64::MAX, f64::MIN, f64::MIN], |a, b| {
        [a[0].min(b[0]), a[1].min(b[1]), a[2].max(b[2]), a[3].max(b[3])]
    });
    let sub = match k {
        AnnotKind::Highlight => {
            highlight(&mut c, &boxes, &col);
            "Highlight"
        }
        AnnotKind::Underline | AnnotKind::StrikeOut | AnnotKind::Squiggly => {
            rule(&mut c, k, &boxes, &col);
            match k {
                AnnotKind::Underline => "Underline",
                AnnotKind::StrikeOut => "StrikeOut",
                _ => "Squiggly",
            }
        }
        AnnotKind::Note => {
            bb = note_icon(&mut c, bb[0], bb[3], &col);
            d.set("Name", name("Note"));
            "Text"
        }
        AnnotKind::FreeText => {
            if contents.trim().is_empty() {
                return Err(FfError::invalid("enter some text"));
            }
            let size = 12.0;
            for (i, l) in draw::wrap(&mut f, contents, Style::default(), size, bb[2] - bb[0] - 6.0)?
                .iter()
                .enumerate()
            {
                c.line(
                    doc,
                    &mut f,
                    l,
                    Style::default(),
                    size,
                    &col,
                    Matrix::translate(bb[0] + 3.0, bb[3] - 14.0 - i as f64 * 14.4),
                )?;
            }
            d.set("DA", Object::string_literal(format!("/Helv 12 Tf {col} rg")));
            "FreeText"
        }
        AnnotKind::Ink => {
            let p: Vec<(f64, f64)> = points.iter().map(|p| (p.x as f64, h - p.y as f64)).collect();
            bb = p.iter().fold([f64::MAX, f64::MAX, f64::MIN, f64::MIN], |a, b| {
                [a[0].min(b.0), a[1].min(b.1), a[2].max(b.0), a[3].max(b.1)]
            });
            bb = [bb[0] - 2.0, bb[1] - 2.0, bb[2] + 2.0, bb[3] + 2.0];
            let _ = write!(
                c.ops,
                "{col} RG 2 w 1 J 1 j {} S",
                draw::path(ShapeKind::Polyline, &p, breaks, 2.0)?
            );
            let m = g.from_upright();
            let mut strokes: Vec<Object> = vec![];
            let mut from = 0;
            for end in (1..=p.len()).filter(|i| *i == p.len() || breaks.contains(i)) {
                let one = p[from..end].iter().flat_map(|p| {
                    let (x, y) = m.apply(p.0, p.1);
                    [Object::Real(x), Object::Real(y)]
                });
                strokes.push(Object::Array(one.collect()));
                from = end;
            }
            d.set("InkList", Object::Array(strokes));
            "Ink"
        }
    };
    let m = g.from_upright();
    if matches!(
        k,
        AnnotKind::Highlight | AnnotKind::Underline | AnnotKind::StrikeOut | AnnotKind::Squiggly
    ) {
        d.set(
            "QuadPoints",
            Object::Array(
                boxes
                    .iter()
                    .flat_map(|b| [(b[0], b[3]), (b[2], b[3]), (b[0], b[1]), (b[2], b[1])])
                    .flat_map(|p| {
                        let (x, y) = m.apply(p.0, p.1);
                        [Object::Real(x), Object::Real(y)]
                    })
                    .collect(),
            ),
        );
    }
    d.set("Subtype", name(sub));
    d.set("Rect", rect(m.bounds(bb)));
    let ap = appearance(doc, c, bb, id)?;
    d.set("AP", ap);
    f.finish(doc)?;
    let a = doc.d.add_object(d);
    attach(doc, id, a)?;
    Ok(a)
}

pub fn edit(doc: &mut Doc, page: usize, index: usize, contents: &str) -> Result<()> {
    let id = doc.page(page)?;
    let o = ids(doc, id)
        .get(index)
        .cloned()
        .ok_or_else(|| FfError::edit("the comment no longer exists"))?;
    let r = o
        .as_reference()
        .map_err(|_| FfError::edit("this comment cannot be changed"))?;
    let d = doc.dict(r)?.clone();
    if kind(&d) == "FreeText" {
        let g = doc.geo(id)?;
        let a = g.user_to_area(doc.rect_of(&d, "Rect").ok_or_else(|| FfError::damaged("comment"))?);
        let who = doc.key(&d, "T").and_then(read_text).unwrap_or_default();
        let colour = doc.key(&d, "C").map(|c| hex(&doc.numbers(c))).filter(|c| !c.is_empty());
        let colour = colour.as_deref().unwrap_or("#182822");
        let new = add_drawn(doc, page, AnnotKind::FreeText, &[a], &[], &[], colour, contents, &who)?;
        // The new look goes to the old object, so that answers still find it.
        let mut made = doc.dict(new)?.clone();
        if let Some(n) = d.get(b"NM").ok().cloned() {
            made.set("NM", n);
        }
        doc.d.objects.remove(&new);
        doc.d.objects.insert(r, Object::Dictionary(made));
        let mut all = ids(doc, id);
        all.pop();
        doc.dict_mut(id)?.set("Annots", Object::Array(all));
        return Ok(());
    }
    let d = doc.dict_mut(r)?;
    d.set("Contents", text(contents));
    d.remove(b"RC");
    d.set("M", Object::string_literal(crate::sign::now()));
    Ok(())
}
/// Removes one comment with everything that answers it, or all comments of a page.
pub fn delete(doc: &mut Doc, page: usize, index: Option<usize>) -> Result<()> {
    let id = doc.page(page)?;
    let mut a = ids(doc, id);
    let Some(i) = index else {
        a.retain(|o| {
            doc.get(o)
                .as_dict()
                .is_ok_and(|d| matches!(kind(d).as_str(), "Widget" | "Link"))
        });
        doc.dict_mut(id)?.set("Annots", Object::Array(a));
        return Ok(());
    };
    if i >= a.len() {
        return Err(FfError::edit("the comment no longer exists"));
    }
    let mut gone: HashSet<ObjectId> = a[i].as_reference().into_iter().collect();
    a.remove(i);
    loop {
        let before = gone.len();
        for o in &a {
            let (Ok(r), Ok(d)) = (o.as_reference(), doc.get(o).as_dict()) else {
                continue;
            };
            let to = |k: &[u8]| d.get(k).and_then(Object::as_reference).is_ok_and(|x| gone.contains(&x));
            if to(b"IRT") || kind(d) == "Popup" && to(b"Parent") {
                gone.insert(r);
            }
        }
        if gone.len() == before {
            break;
        }
    }
    a.retain(|o| o.as_reference().is_ok_and(|r| !gone.contains(&r)) || o.as_reference().is_err());
    doc.dict_mut(id)?.set("Annots", Object::Array(a));
    Ok(())
}

/// A comment in page coordinates, for exchange with other programs.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Remark {
    pub page: usize,
    pub name: String,
    pub kind: String,
    pub rect: [f64; 4],
    pub colour: String,
    pub fill: String,
    pub contents: String,
    pub author: String,
    /// As it stands in the document.
    pub date: String,
    pub answers: Option<String>,
    pub state: Option<ReviewStatus>,
    /// Corners of marked text, ends of a line or corners of a shape.
    pub points: Vec<f64>,
    pub strokes: Vec<Vec<f64>>,
    pub width: f64,
}
pub fn remarks(doc: &Doc) -> Vec<Remark> {
    let mut out = vec![];
    for (page, id) in doc.page_ids().into_iter().enumerate() {
        let all = ids(doc, id);
        let title = |r: ObjectId| -> String {
            let own = doc.dict(r).ok().and_then(|d| doc.key(d, "NM")).and_then(read_text);
            own.filter(|n| !n.is_empty())
                .unwrap_or_else(|| format!("comment-{}", r.0))
        };
        for o in &all {
            let (Ok(r), Ok(d)) = (o.as_reference(), doc.get(o).as_dict()) else {
                continue;
            };
            let kind = kind(d);
            if matches!(kind.as_str(), "" | "Widget" | "Popup" | "Link") {
                continue;
            }
            let state = decision(doc, d);
            if state == Some(None) {
                continue;
            }
            let s = |k: &str| doc.key(d, k).and_then(read_text).unwrap_or_default();
            let numbers = |k: &str| doc.key(d, k).map(|v| doc.numbers(v)).unwrap_or_default();
            out.push(Remark {
                page,
                name: title(r),
                rect: doc.rect_of(d, "Rect").unwrap_or_default(),
                colour: hex(&numbers("C")),
                fill: hex(&numbers("IC")),
                contents: s("Contents"),
                author: s("T"),
                date: [s("M"), s("CreationDate")]
                    .into_iter()
                    .find(|m| !m.is_empty())
                    .unwrap_or_default(),
                answers: d.get(b"IRT").and_then(Object::as_reference).ok().map(title),
                state: state.flatten(),
                points: ["QuadPoints", "L", "Vertices"]
                    .into_iter()
                    .map(numbers)
                    .find(|v| !v.is_empty())
                    .unwrap_or_default(),
                strokes: doc
                    .key(d, "InkList")
                    .and_then(|i| i.as_array().ok())
                    .map(|a| a.iter().map(|s| doc.numbers(s)).collect())
                    .unwrap_or_default(),
                width: doc
                    .sub(d, "BS")
                    .and_then(|b| doc.key(b, "W"))
                    .and_then(crate::doc::num)
                    .unwrap_or(1.0),
                kind,
            });
        }
    }
    out
}

/// How many comments were added, were already there, and could not be used.
#[derive(Debug, Default, PartialEq)]
pub struct Restored {
    pub added: usize,
    pub known: usize,
    pub skipped: usize,
}
/// Adds comments from elsewhere. Everything visible is drawn anew, so nothing but words and places is taken over.
pub fn restore(doc: &mut Doc, all: &[Remark]) -> Result<Restored> {
    let mut out = Restored::default();
    let count = doc.page_ids().len();
    // Where each named comment is now.
    let mut at: HashMap<(usize, String), ObjectId> = HashMap::new();
    for (p, id) in doc.page_ids().into_iter().enumerate() {
        for o in ids(doc, id) {
            let Ok(r) = o.as_reference() else { continue };
            let n = doc.dict(r).ok().and_then(|d| doc.key(d, "NM")).and_then(read_text);
            at.insert((p, n.unwrap_or_else(|| format!("comment-{}", r.0))), r);
        }
    }
    // Answers may come before what they answer.
    let (first, mut later): (Vec<&Remark>, Vec<&Remark>) = all.iter().partition(|r| r.answers.is_none());
    for r in first {
        if r.page >= count {
            out.skipped += 1;
        } else if at.contains_key(&(r.page, r.name.clone())) && !r.name.is_empty() {
            out.known += 1;
        } else {
            match draw_remark(doc, r)? {
                Some(id) => {
                    put_name(doc, id, r)?;
                    at.insert((r.page, r.name.clone()), id);
                    out.added += 1;
                }
                None => out.skipped += 1,
            }
        }
    }
    while !later.is_empty() {
        let before = later.len();
        let mut rest = vec![];
        for r in later {
            let to = r.answers.as_ref().and_then(|n| at.get(&(r.page, n.clone())).copied());
            if at.contains_key(&(r.page, r.name.clone())) && !r.name.is_empty() {
                out.known += 1;
                continue;
            }
            let Some(to) = to else {
                rest.push(r);
                continue;
            };
            let id = doc.page(r.page)?;
            let index = ids(doc, id)
                .iter()
                .position(|o| o.as_reference().is_ok_and(|x| x == to))
                .unwrap_or(usize::MAX);
            match r.state {
                Some(s) => set_status(doc, r.page, index, s, &r.author)?,
                None if r.contents.trim().is_empty() => {
                    out.skipped += 1;
                    continue;
                }
                None => reply(doc, r.page, index, &r.contents, &r.author)?,
            }
            if let Some(new) = ids(doc, id).last().and_then(|o| o.as_reference().ok()) {
                put_name(doc, new, r)?;
                at.insert((r.page, r.name.clone()), new);
            }
            out.added += 1;
        }
        later = rest;
        if later.len() == before {
            out.skipped += later.len();
            break;
        }
    }
    Ok(out)
}
fn put_name(doc: &mut Doc, id: ObjectId, r: &Remark) -> Result<()> {
    let d = doc.dict_mut(id)?;
    if !r.name.is_empty() {
        d.set("NM", text(&r.name));
    }
    if crate::sign::tidy_date(&r.date).is_some() {
        d.set("M", text(&r.date));
    }
    Ok(())
}
/// Draws a comment of a kind that is known here.
fn draw_remark(doc: &mut Doc, r: &Remark) -> Result<Option<ObjectId>> {
    let id = doc.page(r.page)?;
    let g = doc.geo(id)?;
    let colour = if draw::rgb(&r.colour).is_ok() {
        r.colour.as_str()
    } else {
        "#ffd84d"
    };
    let reach = |v: f64| v.is_finite() && v.abs() < 1e6;
    if !r
        .rect
        .iter()
        .chain(&r.points)
        .chain(r.strokes.iter().flatten())
        .all(|v| reach(*v))
    {
        return Ok(None);
    }
    let place = g.user_to_area(r.rect);
    let marked = || -> Vec<Area> {
        r.points
            .as_chunks::<8>()
            .0
            .iter()
            .map(|q| {
                let f = |g: fn(f64, f64) -> f64, s, i: usize| q.iter().skip(i).step_by(2).copied().fold(s, g);
                g.user_to_area([
                    f(f64::min, f64::MAX, 0),
                    f(f64::min, f64::MAX, 1),
                    f(f64::max, f64::MIN, 0),
                    f(f64::max, f64::MIN, 1),
                ])
            })
            .collect()
    };
    let points = |v: &[f64]| -> Vec<Point> {
        v.as_chunks::<2>()
            .0
            .iter()
            .map(|p| {
                let (x, y) = g.to_display().apply(p[0], p[1]);
                Point {
                    x: x as f32,
                    y: y as f32,
                }
            })
            .collect()
    };
    let kind = match r.kind.as_str() {
        "Highlight" => AnnotKind::Highlight,
        "Underline" => AnnotKind::Underline,
        "Squiggly" => AnnotKind::Squiggly,
        "StrikeOut" => AnnotKind::StrikeOut,
        "Text" => AnnotKind::Note,
        "FreeText" if !r.contents.trim().is_empty() && place.w > 12.0 => AnnotKind::FreeText,
        "Ink" => AnnotKind::Ink,
        "Square" | "Circle" | "Line" | "PolyLine" | "Polygon" => return outline_shape(doc, r, colour),
        _ => return Ok(None),
    };
    let mut areas = vec![];
    let (mut dots, mut breaks) = (vec![], vec![]);
    match kind {
        AnnotKind::Ink => {
            for s in &r.strokes {
                if !dots.is_empty() {
                    breaks.push(dots.len());
                }
                dots.extend(points(s));
            }
            if dots.len() < 2 {
                return Ok(None);
            }
        }
        AnnotKind::Note | AnnotKind::FreeText => areas.push(place),
        _ => {
            areas = marked();
            if areas.is_empty() {
                areas.push(place);
            }
        }
    }
    // Yellow words on white paper could not be read.
    let colour = if kind == AnnotKind::FreeText && draw::rgb(&r.colour).is_err() {
        "#182822"
    } else {
        colour
    };
    add_drawn(
        doc,
        r.page,
        kind,
        &areas,
        &dots,
        &breaks,
        colour,
        &r.contents,
        &r.author,
    )
    .map(Some)
}
fn outline_shape(doc: &mut Doc, r: &Remark, colour: &str) -> Result<Option<ObjectId>> {
    let id = doc.page(r.page)?;
    let g = doc.geo(id)?;
    let up = g.to_upright();
    let width = r.width.clamp(0.25, 24.0);
    let b = up.bounds(r.rect);
    let half = width / 2.0;
    let mut p: Vec<(f64, f64)> = r
        .points
        .as_chunks::<2>()
        .0
        .iter()
        .map(|p| up.apply(p[0], p[1]))
        .collect();
    let kind = match r.kind.as_str() {
        "Square" => ShapeKind::Rectangle,
        "Circle" => ShapeKind::Ellipse,
        _ => ShapeKind::Polyline,
    };
    let closed = kind != ShapeKind::Polyline;
    if closed {
        p = vec![(b[0] + half, b[1] + half), (b[2] - half, b[3] - half)];
    } else if r.kind == "Polygon" {
        p.extend(p.first().copied());
    }
    if p.len() < 2 || b[2] - b[0] + b[3] - b[1] < 1.0 {
        return Ok(None);
    }
    let mut c = Canvas::default();
    let fill = draw::rgb(&r.fill).ok().filter(|_| closed || r.kind == "Polygon");
    if let Some(f) = &fill {
        let _ = write!(c.ops, "{f} rg ");
    }
    let col = draw::rgb(colour)?;
    let _ = write!(
        c.ops,
        "{col} RG {width:.2} w 1 J 1 j {} {}",
        draw::path(kind, &p, &[], width)?,
        if fill.is_some() { "B" } else { "S" }
    );
    let split = |v: &str| Object::Array(v.split(' ').filter_map(|x| x.parse().ok()).map(Object::Real).collect());
    let mut d = Dictionary::from_iter([
        ("Type", name("Annot")),
        ("Subtype", name(&r.kind)),
        ("Rect", rect(r.rect)),
        ("F", 4.into()),
        ("P", id.into()),
        ("Contents", text(&r.contents)),
        ("NM", text(&fresh_name())),
        ("M", Object::string_literal(crate::sign::now())),
        ("C", split(&col)),
        (
            "BS",
            Object::Dictionary(Dictionary::from_iter([("W", Object::Real(width))])),
        ),
    ]);
    if let Some(f) = &fill {
        d.set("IC", split(f));
    }
    if !r.author.is_empty() {
        d.set("T", text(&r.author));
    }
    if !closed {
        let list = Object::Array(r.points.iter().map(|v| Object::Real(*v)).collect());
        d.set(if r.kind == "Line" { "L" } else { "Vertices" }, list);
    }
    let ap = appearance(doc, c, b, id)?;
    d.set("AP", ap);
    let a = doc.d.add_object(d);
    attach(doc, id, a)?;
    Ok(Some(a))
}

/// Removes form fields from the pages and the form dictionary without drawing their values.
pub fn hide_forms(doc: &mut Doc) -> Result<()> {
    for page in doc.page_ids() {
        let all = ids(doc, page);
        if all.is_empty() {
            continue;
        }
        let keep: Vec<Object> = all
            .into_iter()
            .filter(|o| !doc.get(o).as_dict().is_ok_and(|d| kind(d) == "Widget"))
            .collect();
        let d = doc.dict_mut(page)?;
        if keep.is_empty() {
            d.remove(b"Annots");
        } else {
            d.set("Annots", Object::Array(keep));
        }
    }
    let r = doc.root_id()?;
    doc.dict_mut(r)?.remove(b"AcroForm");
    Ok(())
}

/// Paints annotations or form values into the page and removes the interactive objects.
pub fn flatten(doc: &mut Doc, annotations: bool, forms: bool) -> Result<()> {
    if forms {
        crate::forms::refresh(doc)?;
    }
    for page in doc.page_ids() {
        let all = ids(doc, page);
        if all.is_empty() {
            continue;
        }
        let (mut keep, mut paint) = (vec![], vec![]);
        for o in all {
            let Ok(d) = doc.get(&o).as_dict() else { continue };
            let k = kind(d);
            let widget = k == "Widget";
            if k == "Link" || widget && !forms || !widget && !annotations {
                keep.push(o.clone());
                continue;
            }
            let flags = doc.key(d, "F").and_then(crate::doc::num).unwrap_or(0.0) as i64;
            if k == "Popup" || flags & (2 | 32) != 0 {
                continue;
            }
            let n = doc.sub(d, "AP").and_then(|a| a.get(b"N").ok()).cloned();
            let ap = n.and_then(|n| match doc.get(&n) {
                Object::Stream(_) => n.as_reference().ok(),
                Object::Dictionary(s) => s
                    .get(d.get(b"AS").and_then(Object::as_name).unwrap_or(b"Off"))
                    .ok()?
                    .as_reference()
                    .ok(),
                _ => None,
            });
            let Some((ap, r)) = ap.zip(doc.rect_of(d, "Rect")) else {
                if !widget {
                    // Nothing here can paint it, so it stays as it was instead of disappearing.
                    keep.push(o.clone());
                    doc.warn(
                        "comments-without-appearance",
                        "some comments could not be drawn into the page",
                    );
                }
                continue;
            };
            let Ok(Object::Stream(s)) = doc.d.get_object(ap) else {
                continue;
            };
            let m = doc
                .key(&s.dict, "Matrix")
                .map(|m| doc.numbers(m))
                .and_then(|v| <[f64; 6]>::try_from(v).ok())
                .map_or(Matrix::ID, Matrix);
            let b = m.bounds(doc.rect_of(&s.dict, "BBox").unwrap_or(r));
            let (sx, sy) = (
                (r[2] - r[0]) / (b[2] - b[0]).max(1e-6),
                (r[3] - r[1]) / (b[3] - b[1]).max(1e-6),
            );
            paint.push((
                ap,
                Matrix::translate(-b[0], -b[1])
                    .then(Matrix::scale(sx, sy))
                    .then(Matrix::translate(r[0], r[1])),
            ));
        }
        let up = doc.geo(page)?.to_upright();
        let mut c = String::new();
        for (ap, m) in paint {
            if let Ok(Object::Stream(s)) = doc.d.get_object_mut(ap) {
                s.dict.set("Type", name("XObject"));
                s.dict.set("Subtype", name("Form"));
            }
            let n = doc.add_resource(page, "XObject", "Ap", ap.into())?;
            // `draw` works in upright space; undo it to stay in user space.
            let _ = writeln!(c, "q {} cm /{n} Do Q", m.then(up).ops());
        }
        if !c.is_empty() {
            doc.draw(page, &c, false)?;
        }
        let d = doc.dict_mut(page)?;
        if keep.is_empty() {
            d.remove(b"Annots");
        } else {
            d.set("Annots", Object::Array(keep));
        }
    }
    if forms {
        let r = doc.root_id()?;
        doc.dict_mut(r)?.remove(b"AcroForm");
    }
    Ok(())
}
