//! N-up, booklet and poster sheets. Pages are reused as vector forms.
use crate::{
    annot,
    doc::{name, rect, Doc},
    geom::Matrix,
    pages,
};
use ff_core::{FfError, Result};
use lopdf::{Dictionary, Object, ObjectId};

/// Turns a page into a form whose space is the upright page, bottom-left at the origin.
fn as_form(doc: &mut Doc, id: ObjectId) -> Result<(ObjectId, f64, f64)> {
    let g = doc.geo(id)?;
    let (w, h) = g.size();
    let (data, res) = (doc.page_content(id)?, doc.resources(id));
    let m = Object::Array(g.to_upright().0.iter().map(|v| Object::Real(*v)).collect());
    let f = doc.add_stream(
        Dictionary::from_iter([
            ("Type", name("XObject")),
            ("Subtype", name("Form")),
            ("BBox", rect(g.crop)),
            ("Matrix", m),
            ("Resources", Object::Dictionary(res)),
        ]),
        data,
    );
    Ok((f, w, h))
}
struct Placed {
    form: ObjectId,
    m: Matrix,
}
fn sheet(doc: &mut Doc, w: f64, h: f64, items: &[Placed], extra: &str) -> Result<ObjectId> {
    let id = pages::blank_page(doc, w, h, None)?;
    let mut x = Dictionary::new();
    let mut c = String::new();
    for (i, p) in items.iter().enumerate() {
        x.set(format!("Pg{i}"), p.form);
        c += &format!("q {} cm /Pg{i} Do Q\n", p.m.ops());
    }
    c += extra;
    doc.set_page_content(id, c.into_bytes())?;
    doc.dict_mut(id)?
        .set("Resources", Dictionary::from_iter([("XObject", Object::Dictionary(x))]));
    Ok(id)
}
fn forms(doc: &mut Doc) -> Result<Vec<(ObjectId, f64, f64)>> {
    // Comments and field values are painted into the sheets.
    annot::flatten(doc, true, true)?;
    doc.page_ids().into_iter().map(|p| as_form(doc, p)).collect()
}
fn finish(doc: &mut Doc, sheets: &[ObjectId]) -> Result<()> {
    doc.set_pages(sheets)?;
    doc.drop_tags()?;
    crate::outline::prune_targets(doc)
}
fn cell(form: (ObjectId, f64, f64), x: f64, y: f64, w: f64, h: f64) -> Placed {
    let k = (w / form.1).min(h / form.2);
    Placed {
        form: form.0,
        m: Matrix::scale(k, k).then(Matrix::translate(
            x + (w - form.1 * k) / 2.0,
            y + (h - form.2 * k) / 2.0,
        )),
    }
}

pub fn n_up(doc: &mut Doc, cols: u32, rows: u32, w: f64, h: f64, gap: f64) -> Result<()> {
    if cols == 0 || rows == 0 || cols == 1 && rows == 1 {
        return Err(FfError::invalid("choose 2 or more pages per sheet"));
    }
    let (cw, ch) = (
        (w - gap * (cols + 1) as f64) / cols as f64,
        (h - gap * (rows + 1) as f64) / rows as f64,
    );
    if cw < 5.0 || ch < 5.0 || gap < 0.0 {
        return Err(FfError::invalid(
            "so many columns, rows and gaps leave less than 2 mm for each page; use fewer or a larger sheet",
        ));
    }
    let f = forms(doc)?;
    let sheets = f
        .chunks((cols * rows) as usize)
        .map(|c| {
            let items: Vec<_> = c
                .iter()
                .enumerate()
                .map(|(i, p)| {
                    let (x, y) = (i as u32 % cols, i as u32 / cols);
                    cell(*p, gap + x as f64 * (cw + gap), h - (y + 1) as f64 * (ch + gap), cw, ch)
                })
                .collect();
            sheet(doc, w, h, &items, "")
        })
        .collect::<Result<Vec<_>>>()?;
    finish(doc, &sheets)
}

/// Page positions `(left, right)` for each printed side; `None` is a blank.
pub fn booklet_order(n: usize) -> Vec<(Option<usize>, Option<usize>)> {
    let t = n.div_ceil(4) * 4;
    let p = |i: usize| (i < n).then_some(i);
    (0..t / 2)
        .map(|s| {
            if s % 2 == 0 {
                (p(t - 1 - s), p(s))
            } else {
                (p(s), p(t - 1 - s))
            }
        })
        .collect()
}
pub fn booklet(doc: &mut Doc, w: f64, h: f64, rtl: bool) -> Result<()> {
    let (w, h) = (w.max(h), w.min(h));
    let f = forms(doc)?;
    let blanks = f.len().div_ceil(4) * 4 - f.len();
    if blanks > 0 {
        doc.warn("blank-pages-added", blanks.to_string());
    }
    let sheets = booklet_order(f.len())
        .into_iter()
        .map(|(l, r)| {
            let (l, r) = if rtl { (r, l) } else { (l, r) };
            let items: Vec<_> = [(l, 0.0), (r, w / 2.0)]
                .into_iter()
                .filter_map(|(i, x)| i.map(|i| cell(f[i], x, 0.0, w / 2.0, h)))
                .collect();
            sheet(doc, w, h, &items, "")
        })
        .collect::<Result<Vec<_>>>()?;
    finish(doc, &sheets)
}

pub fn poster(doc: &mut Doc, cols: u32, rows: u32, w: f64, h: f64, overlap: f64, marks: bool) -> Result<()> {
    if cols == 0 || rows == 0 {
        return Err(FfError::invalid("choose 1 or more sheets each way"));
    }
    crate::pages::check_count(
        (cols as usize)
            .saturating_mul(rows as usize)
            .saturating_mul(doc.page_ids().len().max(1)),
    )?;
    let (tw, th) = (
        cols as f64 * w - (cols - 1) as f64 * overlap,
        rows as f64 * h - (rows - 1) as f64 * overlap,
    );
    if overlap < 0.0 || overlap * 2.0 > w.min(h) {
        return Err(FfError::invalid("the overlap is too large"));
    }
    let mut sheets = vec![];
    for f in forms(doc)? {
        let k = (tw / f.1).min(th / f.2);
        let (ox, oy) = ((tw - f.1 * k) / 2.0, (th - f.2 * k) / 2.0);
        for r in 0..rows {
            for c in 0..cols {
                let (x, y) = (c as f64 * (w - overlap), th - h - r as f64 * (h - overlap));
                let m = Matrix::scale(k, k).then(Matrix::translate(ox - x, oy - y));
                let o = overlap.max(8.0);
                let extra = if marks {
                    format!("0 G 0.3 w {o:.1} 0 m {o:.1} 8 l {o:.1} {:.1} m {o:.1} {h:.1} l 0 {o:.1} m 8 {o:.1} l {:.1} {o:.1} m {w:.1} {o:.1} l S", h - 8.0, w - 8.0)
                } else {
                    String::new()
                };
                sheets.push(sheet(doc, w, h, &[Placed { form: f.0, m }], &extra)?);
            }
        }
    }
    finish(doc, &sheets)
}

#[cfg(test)]
mod tests {
    #[test]
    fn booklet_sides() {
        let s = super::booklet_order(8);
        assert_eq!(
            s,
            [
                (Some(7), Some(0)),
                (Some(1), Some(6)),
                (Some(5), Some(2)),
                (Some(3), Some(4))
            ]
        );
        let s = super::booklet_order(5);
        assert_eq!(s.len(), 4);
        assert_eq!(s.iter().flat_map(|p| [p.0, p.1]).flatten().count(), 5);
    }
}
