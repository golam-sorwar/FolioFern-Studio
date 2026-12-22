//! Comments and mark-up, always with their own appearance so every viewer agrees.
use crate::{
    doc::{add_named, name, read_text, rect, text, Doc},
    draw::{self, Canvas},
    font::{Fonts, Style},
    geom::Matrix,
};
use ff_core::{AnnotKind, AnnotationInfo, Area, FfError, Point, Result};
use lopdf::{Dictionary, Object, ObjectId};
use std::fmt::Write;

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

pub fn list(doc: &Doc, page: usize) -> Result<Vec<AnnotationInfo>> {
    let id = doc.page(page)?;
    let g = doc.geo(id)?;
    Ok(ids(doc, id)
        .iter()
        .enumerate()
        .filter_map(|(index, o)| {
            let d = doc.get(o).as_dict().ok()?;
            let kind = kind(d);
            if matches!(kind.as_str(), "Widget" | "Popup" | "Link") {
                return None;
            }
            let s = |k: &str| doc.key(d, k).and_then(read_text).unwrap_or_default();
            Some(AnnotationInfo {
                page,
                index,
                area: g.user_to_area(doc.rect_of(d, "Rect")?),
                contents: s("Contents"),
                author: s("T"),
                kind,
            })
        })
        .collect())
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
            let n = add_named(
                &mut c.states,
                "Gm",
                Object::Dictionary(Dictionary::from_iter([("BM", name("Multiply"))])),
            );
            let _ = writeln!(c.ops, "/{n} gs {col} rg");
            for b in &boxes {
                let _ = writeln!(
                    c.ops,
                    "{:.2} {:.2} {:.2} {:.2} re f",
                    b[0],
                    b[1],
                    b[2] - b[0],
                    b[3] - b[1]
                );
            }
            "Highlight"
        }
        AnnotKind::Underline | AnnotKind::StrikeOut | AnnotKind::Squiggly => {
            let _ = writeln!(c.ops, "{col} RG");
            for b in &boxes {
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
                    while x < b[2] {
                        let _ = write!(c.ops, "{x:.2} {:.2} l ", y + if i % 2 == 1 { s } else { 0.0 });
                        x += s;
                        i += 1;
                    }
                    c.ops += "S\n";
                } else {
                    let _ = writeln!(c.ops, "{:.2} {y:.2} m {:.2} {y:.2} l S", b[0], b[2]);
                }
            }
            match k {
                AnnotKind::Underline => "Underline",
                AnnotKind::StrikeOut => "StrikeOut",
                _ => "Squiggly",
            }
        }
        AnnotKind::Note => {
            let (x, y) = (bb[0], bb[3]);
            bb = [x, y - 20.0, x + 20.0, y];
            let _ = write!(
                c.ops,
                "{col} rg 0.2 G 0.8 w {:.2} {:.2} 18 18 re B 0.2 g 1.2 w ",
                x + 1.0,
                y - 19.0
            );
            for i in 0..3 {
                let _ = write!(
                    c.ops,
                    "{:.2} {:.2} m {:.2} {:.2} l S ",
                    x + 5.0,
                    y - 6.0 - 4.0 * i as f64,
                    x + 15.0,
                    y - 6.0 - 4.0 * i as f64
                );
            }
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
                draw::path(ff_core::ShapeKind::Polyline, &p, &[], 2.0)?
            );
            let m = g.from_upright();
            d.set(
                "InkList",
                Object::Array(vec![Object::Array(
                    p.iter()
                        .flat_map(|p| {
                            let (x, y) = m.apply(p.0, p.1);
                            [Object::Real(x), Object::Real(y)]
                        })
                        .collect(),
                )]),
            );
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
    attach(doc, id, a)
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
        delete(doc, page, Some(index))?;
        return add(doc, page, AnnotKind::FreeText, &[a], &[], "#182822", contents, &who);
    }
    doc.dict_mut(r)?.set("Contents", text(contents));
    Ok(())
}
pub fn delete(doc: &mut Doc, page: usize, index: Option<usize>) -> Result<()> {
    let id = doc.page(page)?;
    let mut a = ids(doc, id);
    match index {
        Some(i) if i < a.len() => {
            a.remove(i);
        }
        Some(_) => return Err(FfError::edit("the comment no longer exists")),
        None => a.retain(|o| {
            doc.get(o)
                .as_dict()
                .is_ok_and(|d| matches!(kind(d).as_str(), "Widget" | "Link"))
        }),
    }
    doc.dict_mut(id)?.set("Annots", Object::Array(a));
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
                    doc.warn("comments-without-appearance", "some comments had nothing to draw");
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
