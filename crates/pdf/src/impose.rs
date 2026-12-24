//! N-up, booklet and poster sheets. Pages are reused as vector forms.
use crate::{
    annot,
    doc::{name, rect, Doc},
    geom::Matrix,
    pages,
};
use ff_core::{FfError, PrintLayout, PrintScale, PrintSetup, PrintSide, Result};
use lopdf::{Dictionary, Object, ObjectId};

/// Turns a page into a form whose space is the upright page, bottom-left at the origin.
pub(crate) fn as_form(doc: &mut Doc, id: ObjectId) -> Result<(ObjectId, f64, f64)> {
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
pub(crate) struct Placed {
    pub form: ObjectId,
    pub m: Matrix,
    /// Nothing is painted outside this part of the sheet.
    pub clip: Option<[f64; 4]>,
}
pub(crate) fn sheet(doc: &mut Doc, w: f64, h: f64, items: &[Placed], extra: &str) -> Result<ObjectId> {
    let id = pages::blank_page(doc, w, h, None)?;
    let mut x = Dictionary::new();
    let mut c = String::new();
    for (i, p) in items.iter().enumerate() {
        x.set(format!("Pg{i}"), p.form);
        let clip = p.clip.map_or(String::new(), |c| {
            format!("{:.2} {:.2} {:.2} {:.2} re W n ", c[0], c[1], c[2] - c[0], c[3] - c[1])
        });
        c += &format!("q {clip}{} cm /Pg{i} Do Q\n", p.m.ops());
    }
    c += extra;
    doc.set_page_content(id, c.into_bytes())?;
    doc.dict_mut(id)?
        .set("Resources", Dictionary::from_iter([("XObject", Object::Dictionary(x))]));
    Ok(id)
}
fn forms(doc: &mut Doc) -> Result<Vec<(ObjectId, f64, f64)>> {
    // Comments and field values are painted into the sheets.
    annot::draw_missing(doc)?;
    annot::flatten(doc, true, true)?;
    doc.page_ids().into_iter().map(|p| as_form(doc, p)).collect()
}
pub(crate) fn finish(doc: &mut Doc, sheets: &[ObjectId]) -> Result<()> {
    doc.set_pages(sheets)?;
    // Labels name single pages, and a sheet holds several.
    let root = doc.root_id()?;
    if doc.dict_mut(root)?.remove(b"PageLabels").is_some() {
        doc.warn("labels-removed", "custom page labels no longer matched the pages");
    }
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
        clip: None,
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
                sheets.push(sheet(
                    doc,
                    w,
                    h,
                    &[Placed {
                        form: f.0,
                        m,
                        clip: None,
                    }],
                    &extra,
                )?);
            }
        }
    }
    finish(doc, &sheets)
}

/// Lays pages out on paper. Pages stay vector forms, so letters print as letters.
pub fn print(doc: &mut Doc, s: &PrintSetup) -> Result<()> {
    let count = doc.page_ids().len();
    let pick = ff_core::pages::parse_sequence(&s.pages, count, &[])?;
    if pick.is_empty() {
        return Err(FfError::invalid("choose at least one page"));
    }
    let edge = s.margin as f64;
    if !(0.0..=720.0).contains(&edge) || !(0.0..=720.0).contains(&s.gap) {
        return Err(FfError::invalid("the margin is out of range"));
    }
    if s.scale == PrintScale::Custom && !(1.0..=1000.0).contains(&s.percent) {
        return Err(FfError::invalid("choose a size from 1 to 1000 percent"));
    }
    if s.paper
        .is_some_and(|p| p.iter().any(|v| !(36.0..=14_400.0).contains(v)))
    {
        return Err(FfError::invalid("the paper size is out of range"));
    }
    crate::pages::arrange(doc, &pick)?;
    if s.grey {
        crate::compress::grayscale(doc)?;
    }
    // Comments that are not wanted stay behind, because only what is painted into a page moves to the sheet.
    if s.comments {
        annot::draw_missing(doc)?;
    }
    annot::flatten(doc, s.comments, s.forms)?;
    if !s.forms {
        annot::hide_forms(doc)?;
    }
    let f = doc
        .page_ids()
        .into_iter()
        .map(|p| as_form(doc, p))
        .collect::<Result<Vec<_>>>()?;
    let (cols, rows) = (s.columns.clamp(1, 20), s.rows.clamp(1, 20));
    let each = (cols * rows) as usize;
    let size = |room: (f64, f64), page: (f64, f64)| -> f64 {
        let fit = (room.0 / page.0).min(room.1 / page.1);
        match s.scale {
            PrintScale::Fit => fit,
            PrintScale::Fill => (room.0 / page.0).max(room.1 / page.1),
            // Rounding in page sizes should not make a page a hair smaller.
            PrintScale::Shrink => {
                if fit > 0.999 {
                    1.0
                } else {
                    fit
                }
            }
            PrintScale::Actual => 1.0,
            PrintScale::Custom => s.percent as f64 / 100.0,
        }
    };
    // One page in the middle of a part of the sheet.
    let put = |p: (ObjectId, f64, f64), x: f64, y: f64, w: f64, h: f64| {
        let k = size((w, h), (p.1, p.2));
        Placed {
            form: p.0,
            m: Matrix::scale(k, k).then(Matrix::translate(x + (w - p.1 * k) / 2.0, y + (h - p.2 * k) / 2.0)),
            clip: Some([x, y, x + w, y + h]),
        }
    };
    let small = || FfError::invalid("the margins and gaps leave no room on the paper");
    let mut sheets = vec![];
    match s.layout {
        PrintLayout::Sheets => {
            for c in f.chunks(each) {
                let (mut w, mut h) = s.paper.map_or((c[0].1, c[0].2), |p| (p[0] as f64, p[1] as f64));
                // The way round that shows the first page larger.
                let room = |w: f64, h: f64| {
                    (
                        (w - edge * 2.0 - s.gap as f64 * (cols - 1) as f64) / cols as f64,
                        (h - edge * 2.0 - s.gap as f64 * (rows - 1) as f64) / rows as f64,
                    )
                };
                let share = |r: (f64, f64)| (r.0 / c[0].1).min(r.1 / c[0].2);
                if s.turn && share(room(h, w)) > share(room(w, h)) * 1.001 {
                    (w, h) = (h, w);
                }
                let (cw, ch) = room(w, h);
                if cw < 5.0 || ch < 5.0 {
                    return Err(small());
                }
                let items: Vec<_> = c
                    .iter()
                    .enumerate()
                    .map(|(i, p)| {
                        let (mut x, y) = (i as u32 % cols, i as u32 / cols);
                        if s.right_to_left {
                            x = cols - 1 - x;
                        }
                        put(
                            *p,
                            edge + x as f64 * (cw + s.gap as f64),
                            h - edge - ch - y as f64 * (ch + s.gap as f64),
                            cw,
                            ch,
                        )
                    })
                    .collect();
                sheets.push(sheet(doc, w, h, &items, "")?);
            }
        }
        PrintLayout::Booklet => {
            let p = s.paper.map_or((f[0].1 * 2.0, f[0].2), |p| (p[0] as f64, p[1] as f64));
            let (w, h) = (p.0.max(p.1), p.0.min(p.1));
            let (cw, ch) = (w / 2.0 - edge - s.gap as f64 / 2.0, h - edge * 2.0);
            if cw < 5.0 || ch < 5.0 {
                return Err(small());
            }
            for (l, r) in booklet_order(f.len()) {
                let (l, r) = if s.right_to_left { (r, l) } else { (l, r) };
                let items: Vec<_> = [(l, edge), (r, w / 2.0 + s.gap as f64 / 2.0)]
                    .into_iter()
                    .filter_map(|(i, x)| i.map(|i| put(f[i], x, edge, cw, ch)))
                    .collect();
                sheets.push(sheet(doc, w, h, &items, "")?);
            }
        }
        PrintLayout::Poster => {
            pages::check_count(each.saturating_mul(f.len()))?;
            for p in &f {
                let (mut w, mut h) = s.paper.map_or((p.1, p.2), |p| (p[0] as f64, p[1] as f64));
                let lap = s.gap as f64;
                let whole = |w: f64, h: f64| {
                    (
                        cols as f64 * (w - edge * 2.0) - (cols - 1) as f64 * lap,
                        rows as f64 * (h - edge * 2.0) - (rows - 1) as f64 * lap,
                    )
                };
                let share = |r: (f64, f64)| (r.0 / p.1).min(r.1 / p.2);
                if s.turn && share(whole(h, w)) > share(whole(w, h)) * 1.001 {
                    (w, h) = (h, w);
                }
                let (cw, ch) = (w - edge * 2.0, h - edge * 2.0);
                if cw < 5.0 || ch < 5.0 || lap * 2.0 > cw.min(ch) {
                    return Err(small());
                }
                let (tw, th) = whole(w, h);
                let k = if s.scale == PrintScale::Shrink {
                    share((tw, th))
                } else {
                    size((tw, th), (p.1, p.2))
                };
                let (ox, oy) = ((tw - p.1 * k) / 2.0, (th - p.2 * k) / 2.0);
                for r in 0..rows {
                    for c in 0..cols {
                        let (x, y) = (c as f64 * (cw - lap), th - ch - r as f64 * (ch - lap));
                        let m = Matrix::scale(k, k).then(Matrix::translate(ox - x + edge, oy - y + edge));
                        let extra = if s.cut_marks {
                            let (a, b) = (edge.max(8.0), edge.max(8.0));
                            format!(
                                "0 G 0.3 w {a:.1} 0 m {a:.1} 8 l {:.1} 0 m {:.1} 8 l {a:.1} {h:.1} m {a:.1} {:.1} l {:.1} {h:.1} m {:.1} {:.1} l 0 {b:.1} m 8 {b:.1} l 0 {:.1} m 8 {:.1} l {w:.1} {b:.1} m {:.1} {b:.1} l {w:.1} {:.1} m {:.1} {:.1} l S",
                                w - a, w - a, h - 8.0, w - a, w - a, h - 8.0, h - b, h - b, w - 8.0, h - b, w - 8.0, h - b
                            )
                        } else {
                            String::new()
                        };
                        let item = Placed {
                            form: p.0,
                            m,
                            clip: Some([edge, edge, w - edge, h - edge]),
                        };
                        sheets.push(sheet(doc, w, h, &[item], &extra)?);
                    }
                }
            }
        }
    }
    if s.side != PrintSide::Both {
        let back = s.side == PrintSide::Back;
        if back && sheets.len() == 1 {
            return Err(FfError::invalid("everything fits on the front side"));
        }
        // The last front needs an empty back, or the stack no longer matches.
        if sheets.len() % 2 == 1 {
            let (w, h) = doc.geo(sheets[sheets.len() - 1])?.size();
            sheets.push(pages::blank_page(doc, w, h, None)?);
        }
        sheets = sheets.into_iter().skip(back as usize).step_by(2).collect();
    }
    if s.reverse {
        sheets.reverse();
    }
    finish(doc, &sheets)?;
    // Printing changes nothing about the document, so notes about lost structure would only puzzle.
    doc.warnings
        .retain(|w| !matches!(w.code.as_str(), "labels-removed" | "tags-removed" | "bookmarks-removed"));
    Ok(())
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
