//! Page organisation and geometry.
use crate::{
    doc::{name, rect, Doc},
    geom::{Matrix, PageGeo},
    outline,
};
use ff_core::{FfError, PageFit, Result};
use lopdf::{Dictionary, Object, ObjectId};

/// Rebuilds the page list. Pages left out are removed together with links to them.
pub fn arrange(doc: &mut Doc, order: &[usize]) -> Result<()> {
    if order.is_empty() {
        return Err(FfError::invalid("the document must keep at least one page"));
    }
    let ids = doc.page_ids();
    let mut used = vec![false; ids.len()];
    let mut out = Vec::with_capacity(order.len());
    for &i in order {
        let id = *ids
            .get(i)
            .ok_or_else(|| FfError::invalid(format!("page {} does not exist", i + 1)))?;
        out.push(if std::mem::replace(&mut used[i], true) {
            doc.clone_page(id)?
        } else {
            id
        });
    }
    let removed = used.iter().any(|u| !u);
    if removed || out != ids {
        // Labels describe positions, which no longer apply.
        let root = doc.root_id()?;
        if doc.dict_mut(root)?.remove(b"PageLabels").is_some() {
            doc.warn("labels-removed", "custom page labels no longer matched the pages");
        }
    }
    doc.set_pages(&out)?;
    if removed {
        doc.drop_tags()?;
        for id in &out {
            trim_resources(doc, *id)?;
        }
        crate::forms::drop_orphans(doc)?;
        outline::prune_targets(doc)?;
    }
    Ok(())
}

/// Forgets pictures and fonts a page lists but never uses. Some programs give every page one shared
/// list, which would otherwise carry the pictures of removed pages into the new file.
pub(crate) fn trim_resources(doc: &mut Doc, page: ObjectId) -> Result<()> {
    let Ok(ops) = crate::walk::decode(&doc.page_content(page)?) else {
        return Ok(());
    };
    let used = |op: &str| -> std::collections::HashSet<Vec<u8>> {
        ops.iter()
            .filter(|o| o.operator == op)
            .filter_map(|o| o.operands.first()?.as_name().ok().map(<[u8]>::to_vec))
            .collect()
    };
    let mut res = doc.resources(page);
    for (category, op) in [("XObject", "Do"), ("Font", "Tf")] {
        let Some(mut list) = doc.sub(&res, category).cloned() else {
            continue;
        };
        let used = used(op);
        // Parts without their own list borrow from the page, so nothing can be ruled out.
        let borrows = list
            .iter()
            .filter(|(k, _)| used.contains(k.as_slice()))
            .any(|(_, o)| match doc.get(o) {
                Object::Stream(s) => {
                    !s.dict.has(b"Resources")
                        && s.dict
                            .get(b"Subtype")
                            .is_ok_and(|t| t.as_name().is_ok_and(|n| n == b"Form"))
                }
                Object::Dictionary(f) => {
                    !f.has(b"Resources")
                        && f.get(b"Subtype")
                            .is_ok_and(|t| t.as_name().is_ok_and(|n| n == b"Type3"))
                }
                _ => false,
            });
        if borrows {
            return Ok(());
        }
        let spare: Vec<Vec<u8>> = list
            .iter()
            .map(|(k, _)| k.clone())
            .filter(|k| !used.contains(k))
            .collect();
        for k in spare {
            list.remove(&k);
        }
        res.set(category, list);
    }
    doc.dict_mut(page)?.set("Resources", res);
    Ok(())
}

pub fn rotate(doc: &mut Doc, pages: &[usize], degrees: i32) -> Result<()> {
    if degrees % 90 != 0 {
        return Err(FfError::invalid("pages rotate in quarter turns"));
    }
    for &p in pages {
        let id = doc.page(p)?;
        let r = (doc.geo(id)?.rotation + degrees).rem_euclid(360);
        doc.dict_mut(id)?.set("Rotate", r as i64);
    }
    Ok(())
}

pub fn blank_page(doc: &mut Doc, w: f64, h: f64, grid: Option<f64>) -> Result<ObjectId> {
    if !((3.0..=14_400.0).contains(&w) && (3.0..=14_400.0).contains(&h)) {
        return Err(FfError::invalid("the page size is out of range"));
    }
    let mut c = String::new();
    if let Some(g) = grid {
        if g < 2.0 {
            return Err(FfError::invalid("the grid is too fine"));
        }
        c += "0.82 G 0.4 w ";
        let mut x = g;
        while x < w {
            c += &format!("{x:.2} 0 m {x:.2} {h:.2} l ");
            x += g;
        }
        let mut y = g;
        while y < h {
            c += &format!("0 {y:.2} m {w:.2} {y:.2} l ");
            y += g;
        }
        c += "S";
    }
    let s = doc.add_stream(Dictionary::new(), c.into_bytes());
    Ok(doc.d.add_object(Dictionary::from_iter([
        ("Type", name("Page")),
        ("MediaBox", rect([0.0, 0.0, w, h])),
        ("Resources", Object::Dictionary(Dictionary::new())),
        ("Contents", s.into()),
    ])))
}
pub fn insert(doc: &mut Doc, after: usize, new: Vec<ObjectId>) -> Result<()> {
    let mut ids = doc.page_ids();
    if after > ids.len() {
        return Err(FfError::invalid(format!("page {after} does not exist")));
    }
    ids.splice(after..after, new);
    doc.set_pages(&ids)
}
/// Every page takes about a kilobyte while a document is open, so a slip of the keyboard could use up the memory.
const NEW_PAGES: usize = 1_000_000;
/// Whether this many new pages can be made in one step.
pub fn check_count(n: usize) -> Result<()> {
    match n {
        0 => Err(FfError::invalid("enter at least 1 page")),
        1..=NEW_PAGES => Ok(()),
        _ => Err(FfError::MemoryBudget {
            needed_mib: (n >> 10) as u64,
            budget_mib: (NEW_PAGES >> 10) as u64,
        }),
    }
}
pub fn insert_blank(doc: &mut Doc, after: usize, count: usize, w: Option<f32>, h: Option<f32>) -> Result<()> {
    check_count(count)?;
    // Match the neighbouring page unless a size is given.
    let near = doc
        .page(after.saturating_sub(1))
        .and_then(|p| doc.geo(p))
        .map(|g| g.size())
        .unwrap_or((595.0, 842.0));
    let new = (0..count)
        .map(|_| {
            blank_page(
                doc,
                w.map_or(near.0, |v| v as f64),
                h.map_or(near.1, |v| v as f64),
                None,
            )
        })
        .collect::<Result<_>>()?;
    insert(doc, after, new)
}

/// Trims margins given in displayed points. Hidden content stays in the file.
pub fn crop(doc: &mut Doc, pages: &[usize], l: f64, t: f64, r: f64, b: f64) -> Result<()> {
    if [l, t, r, b].iter().any(|v| !v.is_finite()) {
        return Err(FfError::invalid("margins must be numbers"));
    }
    for &p in pages {
        let id = doc.page(p)?;
        let g = doc.geo(id)?;
        let (w, h) = g.size();
        if w - l - r < 3.0 || h - t - b < 3.0 {
            return Err(FfError::invalid(format!("the crop leaves nothing of page {}", p + 1)));
        }
        let c = g.from_upright().bounds([l, b, w - r, h - t]);
        let d = doc.dict_mut(id)?;
        // Negative margins enlarge the paper.
        if l < 0.0 || t < 0.0 || r < 0.0 || b < 0.0 {
            let m = c;
            d.set("MediaBox", rect(m));
        }
        d.set("CropBox", rect(c));
        for k in ["TrimBox", "BleedBox", "ArtBox"] {
            d.remove(k.as_bytes());
        }
    }
    doc.warn("crop-is-reversible", "content outside the crop remains in the file");
    Ok(())
}

/// Bounds of visible marks as displayed margins, from a render.
pub fn ink_margins(img: &image::RgbaImage, dpi: f32) -> Option<[f64; 4]> {
    let (w, h) = img.dimensions();
    let dark = |x: u32, y: u32| {
        let p = img.get_pixel(x, y);
        p[0] < 245 || p[1] < 245 || p[2] < 245
    };
    let top = (0..h).find(|&y| (0..w).any(|x| dark(x, y)))?;
    let bottom = (0..h).rev().find(|&y| (0..w).any(|x| dark(x, y)))?;
    let left = (0..w).find(|&x| (top..=bottom).any(|y| dark(x, y)))?;
    let right = (0..w).rev().find(|&x| (top..=bottom).any(|y| dark(x, y)))?;
    let k = 72.0 / dpi as f64;
    Some([
        left as f64 * k,
        top as f64 * k,
        (w - 1 - right) as f64 * k,
        (h - 1 - bottom) as f64 * k,
    ])
}
/// Share of non-white pixels, used to suggest blank pages.
pub fn coverage(img: &image::RgbaImage) -> f64 {
    img.pixels().filter(|p| p[0] < 235 || p[1] < 235 || p[2] < 235).count() as f64
        / (img.width() * img.height()).max(1) as f64
}

/// Changes paper size, scaling page content, annotations and link targets together.
pub fn resize(doc: &mut Doc, pages: &[usize], w: f64, h: f64, fit: PageFit) -> Result<()> {
    if !((3.0..=14_400.0).contains(&w) && (3.0..=14_400.0).contains(&h)) {
        return Err(FfError::invalid("the page size is out of range"));
    }
    for &p in pages {
        let id = doc.page(p)?;
        let g = doc.geo(id)?;
        let (pw, ph) = g.size();
        // Keep each page's orientation.
        let (w, h) = if (pw > ph) != (w > h) && pw != ph {
            (h, w)
        } else {
            (w, h)
        };
        let k = match fit {
            PageFit::Fit => (w / pw).min(h / ph),
            PageFit::Fill => (w / pw).max(h / ph),
            PageFit::Centre => 1.0,
        };
        let m = g
            .to_upright()
            .then(Matrix::scale(k, k))
            .then(Matrix::translate((w - pw * k) / 2.0, (h - ph * k) / 2.0));
        transform(doc, id, &g, m, [0.0, 0.0, w, h])?;
    }
    Ok(())
}

/// Bakes a user-space transform into a page.
pub fn transform(doc: &mut Doc, id: ObjectId, g: &PageGeo, m: Matrix, media: [f64; 4]) -> Result<()> {
    let old = doc.page_content(id)?;
    // The new paper may be larger than what the old crop showed.
    let v = g.crop;
    let mut c = format!(
        "q\n{} cm\n{:.3} {:.3} {:.3} {:.3} re W n\n",
        m.ops(),
        v[0],
        v[1],
        v[2] - v[0],
        v[3] - v[1]
    )
    .into_bytes();
    c.extend(old);
    c.extend(b"\nQ");
    doc.set_page_content(id, c)?;
    let annots: Vec<ObjectId> = doc
        .dict(id)?
        .get(b"Annots")
        .ok()
        .and_then(|a| doc.get(a).as_array().ok())
        .map(|a| a.iter().filter_map(|o| o.as_reference().ok()).collect())
        .unwrap_or_default();
    for a in annots {
        let d = doc.dict(a)?;
        let r = doc.rect_of(d, "Rect").map(|r| m.bounds(r));
        let pairs = |k: &str| {
            doc.key(d, k)
                .map(|q| doc.numbers(q))
                .filter(|q| !q.is_empty() && q.len() % 2 == 0)
                .map(|q| {
                    Object::Array(
                        q.chunks(2)
                            .flat_map(|p| {
                                let (x, y) = m.apply(p[0], p[1]);
                                [Object::Real(x), Object::Real(y)]
                            })
                            .collect(),
                    )
                })
        };
        let (quads, line, verts) = (pairs("QuadPoints"), pairs("L"), pairs("Vertices"));
        let ink = doc.key(d, "InkList").and_then(|i| i.as_array().ok()).map(|a| {
            Object::Array(
                a.iter()
                    .map(|s| {
                        Object::Array(
                            doc.numbers(s)
                                .chunks_exact(2)
                                .flat_map(|p| {
                                    let (x, y) = m.apply(p[0], p[1]);
                                    [Object::Real(x), Object::Real(y)]
                                })
                                .collect(),
                        )
                    })
                    .collect(),
            )
        });
        let d = doc.dict_mut(a)?;
        if let Some(r) = r {
            d.set("Rect", rect(r));
        }
        for (k, v) in [
            ("QuadPoints", quads),
            ("L", line),
            ("Vertices", verts),
            ("InkList", ink),
        ] {
            if let Some(v) = v {
                d.set(k, v);
            }
        }
    }
    // Explicit destinations into this page carry coordinates.
    let fix = |a: &mut Vec<Object>| {
        if a.first().and_then(|o| o.as_reference().ok()) != Some(id) {
            return;
        }
        if a.get(1).and_then(|o| o.as_name().ok()) == Some(b"XYZ") && a.len() >= 4 {
            if let (Some(x), Some(y)) = (crate::doc::num(&a[2]), crate::doc::num(&a[3])) {
                let (x, y) = m.apply(x, y);
                a[2] = Object::Real(x);
                a[3] = Object::Real(y);
            }
        } else if a.len() > 2 {
            *a = vec![a[0].clone(), name("Fit")];
        }
    };
    for o in doc.d.objects.values_mut() {
        if let Object::Dictionary(d) = o {
            if let Ok(Object::Array(a)) = d.get_mut(b"Dest") {
                fix(a);
            }
            if let Ok(Object::Dictionary(x)) = d.get_mut(b"A") {
                if let Ok(Object::Array(a)) = x.get_mut(b"D") {
                    fix(a);
                }
            }
        }
    }
    let d = doc.dict_mut(id)?;
    d.set("MediaBox", rect(media));
    for k in ["CropBox", "Rotate", "UserUnit", "TrimBox", "BleedBox", "ArtBox"] {
        d.remove(k.as_bytes());
    }
    Ok(())
}
