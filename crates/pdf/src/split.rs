//! One document into many. Every boundary is computed before anything is written.
use crate::{doc::Doc, outline, pages, Pdfium};
use ff_core::{Area, FfError, Result, SplitBy};

pub struct Part {
    pub label: String,
    pub pages: Vec<usize>,
}

pub fn plan(doc: &Doc, bytes: &[u8], rule: &SplitBy) -> Result<Vec<Part>> {
    let n = doc.page_ids().len();
    let wide = n.to_string().len().max(3);
    let range = |a: usize, b: usize| Part {
        label: if a == b {
            format!("page-{:0wide$}", a + 1)
        } else {
            format!("pages-{:0wide$}-{:0wide$}", a + 1, b + 1)
        },
        pages: (a..=b).collect(),
    };
    let cuts = |starts: Vec<usize>| -> Vec<Part> {
        starts
            .iter()
            .enumerate()
            .map(|(i, &a)| range(a, starts.get(i + 1).copied().unwrap_or(n) - 1))
            .collect()
    };
    Ok(match rule {
        SplitBy::Ranges { ranges } => {
            if ranges.is_empty() {
                return Err(FfError::invalid("enter at least one page range"));
            }
            ranges
                .iter()
                .map(|r| {
                    ff_core::pages::parse_sequence(r, n, &[]).and_then(|p| {
                        if p.is_empty() {
                            return Err(FfError::invalid(format!("“{r}” contains no pages")));
                        }
                        let run = p.windows(2).all(|w| w[1] == w[0] + 1);
                        Ok(Part {
                            label: if run {
                                range(p[0], p[p.len() - 1]).label
                            } else {
                                format!("pages-{}", r.replace([' ', ','], "_").trim_matches('_'))
                            },
                            pages: p,
                        })
                    })
                })
                .collect::<Result<_>>()?
        }
        SplitBy::Every { pages } => {
            if *pages == 0 {
                return Err(FfError::invalid("use at least one page per file"));
            }
            cuts((0..n).step_by(*pages).collect())
        }
        SplitBy::Bookmarks { depth } => {
            let mut marks: Vec<(usize, String)> = vec![];
            fn walk(v: &[ff_core::OutlineItem], d: usize, out: &mut Vec<(usize, String)>) {
                for i in v {
                    if let Some(p) = i.page {
                        out.push((p, i.title.clone()));
                    }
                    if d > 1 {
                        walk(&i.children, d - 1, out);
                    }
                }
            }
            walk(&outline::read(doc), (*depth).max(1), &mut marks);
            marks.sort_by_key(|m| m.0);
            marks.dedup_by_key(|m| m.0);
            if marks.is_empty() {
                return Err(FfError::invalid("this document has no bookmarks to split at"));
            }
            if marks[0].0 > 0 {
                marks.insert(0, (0, "Front pages".into()));
            }
            marks
                .iter()
                .enumerate()
                .map(|(i, (a, t))| Part {
                    label: format!("{:02} {t}", i + 1),
                    pages: (*a..marks.get(i + 1).map_or(n, |m| m.0)).collect(),
                })
                .collect()
        }
        SplitBy::BlankPages { drop_blank, ink, keep } => {
            let v = Pdfium::get()?.open(bytes.to_vec(), None)?;
            let blank: Vec<bool> = (0..n)
                .map(|i| {
                    let most = ink.unwrap_or(0.0005).clamp(0.0, 0.2) as f64;
                    Ok(!keep.contains(&i) && pages::coverage(&v.render(i, 36.0)?) < most)
                })
                .collect::<Result<_>>()?;
            if !blank.contains(&true) {
                return Err(FfError::invalid("no blank pages were found"));
            }
            let (mut out, mut cur) = (vec![], vec![]);
            for (i, b) in blank.iter().enumerate() {
                if *b {
                    if !*drop_blank {
                        cur.push(i);
                    }
                    if !cur.is_empty() {
                        out.push(std::mem::take(&mut cur));
                    }
                } else {
                    cur.push(i);
                }
            }
            if !cur.is_empty() {
                out.push(cur);
            }
            out.into_iter()
                .map(|p| Part {
                    label: range(p[0], p[p.len() - 1]).label,
                    pages: p,
                })
                .collect()
        }
        SplitBy::TextChange { area } => {
            let v = Pdfium::get()?.open(bytes.to_vec(), None)?;
            let mut last: Option<String> = None;
            let mut starts = vec![];
            for i in 0..n {
                let t = v
                    .text(i)?
                    .words()
                    .into_iter()
                    .filter(|w| inside(&w.area, area))
                    .map(|w| w.text)
                    .collect::<Vec<_>>()
                    .join(" ");
                // A page without text there belongs to the current part.
                if last.is_none() || !t.is_empty() && last.as_ref() != Some(&t) {
                    starts.push(i);
                    last = Some(t);
                }
            }
            cuts(starts)
        }
        SplitBy::Size { max_bytes } => {
            let mut out = vec![];
            let mut a = 0;
            while a < n {
                let size = |b: usize| -> Result<u64> { Ok(take(bytes, &(a..=b).collect::<Vec<_>>())?.len() as u64) };
                // Grow quickly, then settle on the largest range that fits.
                let (mut good, mut bad, mut step) = (a, n, 1);
                if size(a)? > *max_bytes {
                    return Err(FfError::SizeUnreachable {
                        max_bytes: *max_bytes,
                        smallest_bytes: size(a)?,
                        width: a as u32 + 1,
                        height: 0,
                        quality: None,
                        dpi: None,
                    });
                }
                while good + step < n {
                    if size(good + step)? <= *max_bytes {
                        good += step;
                        step *= 2;
                    } else {
                        bad = good + step;
                        break;
                    }
                }
                while bad - good > 1 {
                    let m = (good + bad) / 2;
                    if m < n && size(m)? <= *max_bytes {
                        good = m;
                    } else {
                        bad = m;
                    }
                }
                out.push(range(a, good));
                a = good + 1;
            }
            out
        }
        SplitBy::Spreads { .. } => vec![range(0, n - 1)],
    })
}
fn inside(w: &Area, a: &Area) -> bool {
    let (x, y) = (w.x + w.w / 2.0, w.y + w.h / 2.0);
    x >= a.x && x <= a.right() && y >= a.y && y <= a.bottom()
}

fn take(bytes: &[u8], p: &[usize]) -> Result<Vec<u8>> {
    let mut d = Doc::open(bytes, None)?;
    pages::arrange(&mut d, p)?;
    d.save()
}

pub fn split(doc: &mut Doc, rule: &SplitBy) -> Result<Vec<(String, Vec<u8>, usize)>> {
    if let SplitBy::Spreads { gutter, right_to_left } = rule {
        spreads(doc, *gutter as f64, *right_to_left)?;
        let n = doc.page_ids().len();
        return Ok(vec![("pages".into(), doc.save()?, n)]);
    }
    let bytes = doc.save()?;
    let parts = plan(doc, &bytes, rule)?;
    parts
        .into_iter()
        .map(|p| Ok((p.label, take(&bytes, &p.pages)?, p.pages.len())))
        .collect()
}

fn spreads(doc: &mut Doc, gutter: f64, rtl: bool) -> Result<()> {
    let mut out = vec![];
    for id in doc.page_ids() {
        let g = doc.geo(id)?;
        let (w, h) = g.size();
        if w <= h {
            out.push(id);
            continue;
        }
        if gutter < 0.0 || gutter > w / 4.0 {
            return Err(FfError::invalid("the gutter is out of range"));
        }
        let half =
            [[0.0, 0.0, (w - gutter) / 2.0, h], [(w + gutter) / 2.0, 0.0, w, h]].map(|r| g.from_upright().bounds(r));
        let second = doc.clone_page(id)?;
        for (p, r) in [(id, half[rtl as usize]), (second, half[!rtl as usize])] {
            doc.dict_mut(p)?.set("CropBox", crate::doc::rect(r));
            out.push(p);
        }
    }
    doc.set_pages(&out)?;
    doc.warn("crop-is-reversible", "each half still contains the whole spread");
    Ok(())
}
