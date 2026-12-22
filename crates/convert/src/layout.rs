//! Reading order, paragraphs, headings, lists and tables from positioned text.
use ff_core::{Area, OcrPage, Result};
use ff_pdf::{render::union, walk, Doc, Pdfium};

#[derive(Debug, Clone, PartialEq)]
pub struct Span {
    pub text: String,
    pub bold: bool,
    pub italic: bool,
}
#[derive(Debug, Clone)]
pub enum Block {
    Heading {
        level: u8,
        text: String,
        area: Area,
        size: f32,
    },
    Paragraph {
        spans: Vec<Span>,
        area: Area,
        size: f32,
    },
    Item {
        ordered: bool,
        text: String,
        area: Area,
        size: f32,
    },
    Table {
        rows: Vec<Vec<String>>,
        area: Area,
        size: f32,
    },
}
impl Block {
    pub fn area(&self) -> Area {
        match self {
            Self::Heading { area, .. }
            | Self::Paragraph { area, .. }
            | Self::Item { area, .. }
            | Self::Table { area, .. } => *area,
        }
    }
    pub fn text(&self) -> String {
        match self {
            Self::Heading { text, .. } | Self::Item { text, .. } => text.clone(),
            Self::Paragraph { spans, .. } => spans.iter().map(|s| s.text.as_str()).collect(),
            Self::Table { rows, .. } => rows.iter().map(|r| r.join("\t")).collect::<Vec<_>>().join("\n"),
        }
    }
}
pub struct PageLayout {
    pub width: f32,
    pub height: f32,
    pub blocks: Vec<Block>,
    pub vector: bool,
    /** Text exists only as a hidden recognition layer or not at all. */
    pub scanned: bool,
}

#[derive(Debug, Clone)]
struct Seg {
    text: String,
    area: Area,
    size: f32,
    bold: bool,
    italic: bool,
}
struct Row {
    segs: Vec<Seg>,
    area: Area,
}

pub fn pages(bytes: &[u8]) -> Result<Vec<PageLayout>> {
    let doc = Doc::open(bytes, None)?;
    let view = Pdfium::get()?.open(bytes.to_vec(), None)?;
    doc.page_ids()
        .into_iter()
        .enumerate()
        .map(|(i, id)| {
            let g = doc.geo(id)?;
            let c = walk::walk(&doc, id)?;
            let mut segs: Vec<Seg> = walk::runs(&c, &g)
                .into_iter()
                .filter(|r| !r.text.contains('\u{FFFD}'))
                .map(|r| {
                    let f = r.font.to_ascii_lowercase();
                    // Spaces at either end mark word breaks that the box alone would hide.
                    let edge = |yes: bool| if yes { " " } else { "" };
                    Seg {
                        text: format!(
                            "{}{}{}",
                            edge(r.text.starts_with(' ')),
                            r.text.trim(),
                            edge(r.text.ends_with(' '))
                        ),
                        area: r.area,
                        size: r.size,
                        bold: f.contains("bold") || f.contains("black"),
                        italic: f.contains("italic") || f.contains("oblique"),
                    }
                })
                .collect();
            if segs.is_empty() {
                // Fonts without usable maps: fall back to the renderer's own text recovery.
                segs = view
                    .text(i)?
                    .words()
                    .into_iter()
                    .map(|w| Seg {
                        size: w.area.h * 0.8,
                        text: w.text,
                        area: w.area,
                        bold: false,
                        italic: false,
                    })
                    .collect();
            }
            let hidden = c.shows.iter().all(|s| s.mode == 3);
            let (w, h) = g.size();
            Ok(PageLayout {
                width: w as f32,
                height: h as f32,
                scanned: hidden && !c.pictures.is_empty(),
                vector: c.shapes.len() > 40,
                blocks: blocks(segs),
            })
        })
        .collect()
}

/// Paragraphs, lists and tables of a recognised page.
pub fn recognised(p: &OcrPage) -> PageLayout {
    let mut segs: Vec<Seg> = vec![];
    let mut last = None;
    for w in &p.words {
        let a = w.area;
        // Lines that run from right to left stay whole, because pieces are put in order from the left.
        let whole = w.text.chars().any(|c| matches!(c, '\u{590}'..='\u{8FF}'));
        match segs.last_mut() {
            Some(s)
                if last.is_some_and(|(line, space, rtl): (u32, bool, bool)| {
                    let gap = a.x - s.area.right();
                    line == w.line && (rtl || whole || !space || gap > -a.h && gap < a.h * 1.4)
                }) =>
            {
                if last.is_some_and(|l| l.1) {
                    s.text.push(' ');
                }
                s.text += &w.text;
                s.area = union(&s.area, &a);
            }
            _ => segs.push(Seg {
                text: w.text.clone(),
                area: a,
                size: (a.h * 0.72).round().max(4.0),
                bold: false,
                italic: false,
            }),
        }
        last = Some((w.line, w.space, whole));
    }
    PageLayout {
        width: p.width,
        height: p.height,
        blocks: blocks(segs),
        vector: false,
        scanned: true,
    }
}

fn bounds(s: &[Seg]) -> Area {
    s.iter().skip(1).fold(s[0].area, |a, b| union(&a, &b.area))
}

fn rows(mut segs: Vec<Seg>) -> Vec<Row> {
    segs.sort_by(|a, b| a.area.y.total_cmp(&b.area.y));
    let mut out: Vec<Row> = vec![];
    for s in segs {
        let mid = s.area.y + s.area.h / 2.0;
        match out
            .iter_mut()
            .rev()
            .take(4)
            .find(|r| mid > r.area.y && mid < r.area.bottom() && (s.area.y - r.area.y).abs() < r.area.h * 0.5)
        {
            Some(r) => {
                r.area = union(&r.area, &s.area);
                r.segs.push(s);
            }
            None => out.push(Row {
                area: s.area,
                segs: vec![s],
            }),
        }
    }
    for r in &mut out {
        r.segs.sort_by(|a, b| a.area.x.total_cmp(&b.area.x));
        // Style changes inside a sentence arrive as separate pieces; join those set close together.
        let mut j: Vec<Seg> = vec![];
        for s in r.segs.drain(..) {
            match j.last_mut() {
                Some(l) if s.area.x - l.area.right() < s.size * 0.45 && l.bold == s.bold && l.italic == s.italic => {
                    if s.area.x - l.area.right() > s.size * 0.12 && !l.text.ends_with(' ') && !s.text.starts_with(' ') {
                        l.text.push(' ');
                    }
                    l.text += &s.text;
                    l.area = union(&l.area, &s.area);
                }
                _ => j.push(s),
            }
        }
        j.iter_mut().for_each(|s| s.text = s.text.trim().to_owned());
        r.segs = j;
    }
    out
}

/// Finds a vertical gutter separating columns of running text.
fn gutter(segs: &[Seg]) -> Option<f32> {
    if segs.len() < 8 {
        return None;
    }
    let b = bounds(segs);
    let mut x = b.x + b.w * 0.25;
    while x < b.x + b.w * 0.75 {
        let (mut l, mut r, mut cross) = (vec![], vec![], false);
        for s in segs {
            if s.area.right() <= x - 3.0 {
                l.push(s)
            } else if s.area.x >= x + 3.0 {
                r.push(s)
            } else {
                cross = true;
                break;
            }
        }
        if !cross && l.len() >= 4 && r.len() >= 4 {
            // Prose fills its column; table cells are short.
            let fill = |v: &[&Seg], w: f32| v.iter().filter(|s| s.area.w > w * 0.6).count() * 2 >= v.len();
            if fill(&l, x - b.x) && fill(&r, b.right() - x) {
                return Some(x);
            }
        }
        x += 4.0;
    }
    None
}

fn blocks(segs: Vec<Seg>) -> Vec<Block> {
    if segs.is_empty() {
        return vec![];
    }
    if let Some(x) = gutter(&segs) {
        let (l, r): (Vec<_>, Vec<_>) = segs.into_iter().partition(|s| s.area.x < x);
        return blocks(l).into_iter().chain(blocks(r)).collect();
    }
    // Full-width headings above columns: peel leading rows and try again.
    let all = rows(segs);
    for cut in 1..all.len().min(6) {
        let rest: Vec<Seg> = all[cut..].iter().flat_map(|r| r.segs.clone()).collect();
        if gutter(&rest).is_some() {
            let top: Vec<Seg> = all[..cut].iter().flat_map(|r| r.segs.clone()).collect();
            return compose(rows(top)).into_iter().chain(blocks(rest)).collect();
        }
    }
    compose(all)
}

fn body_size(rows: &[Row]) -> f32 {
    let mut m: Vec<(f32, usize)> = vec![];
    for s in rows.iter().flat_map(|r| &r.segs) {
        let k = (s.size * 2.0).round() / 2.0;
        match m.iter_mut().find(|x| x.0 == k) {
            Some(x) => x.1 += s.text.len(),
            None => m.push((k, s.text.len())),
        }
    }
    m.into_iter().max_by_key(|x| x.1).map_or(11.0, |x| x.0)
}
fn bullet(t: &str) -> Option<(bool, String)> {
    let first = t.chars().next()?;
    if matches!(first, '•' | '◦' | '▪' | '–' | '●' | '\u{F0B7}')
        || (first == '-' || first == '*') && t[1..].starts_with(' ')
    {
        return Some((false, t[first.len_utf8()..].trim().to_owned()));
    }
    let (n, rest) = t.split_once(['.', ')'])?;
    ((1..=3).contains(&n.len()) && n.bytes().all(|b| b.is_ascii_digit()) && rest.starts_with(' '))
        .then(|| (true, rest.trim().to_owned()))
}

fn compose(rows: Vec<Row>) -> Vec<Block> {
    let body = body_size(&rows);
    let right = rows.iter().map(|r| r.area.right()).fold(0.0, f32::max);
    let (mut out, mut i): (Vec<Block>, usize) = (vec![], 0);
    while i < rows.len() {
        if let Some((n, t)) = table(&rows[i..]) {
            let area = rows[i..i + n]
                .iter()
                .skip(1)
                .fold(rows[i].area, |a, r| union(&a, &r.area));
            out.push(Block::Table {
                rows: t,
                area,
                size: rows[i].segs[0].size,
            });
            i += n;
            continue;
        }
        let r = &rows[i];
        let (size, line) = (
            r.segs[0].size,
            r.segs.iter().map(|s| s.text.as_str()).collect::<Vec<_>>().join(" "),
        );
        let heading = line.len() < 160
            && (size > body * 1.15
                || r.segs.iter().all(|s| s.bold) && line.len() < 80 && !line.ends_with(['.', ',', ';']));
        if heading {
            let level = if size > body * 1.7 {
                1
            } else if size > body * 1.3 {
                2
            } else {
                3
            };
            out.push(Block::Heading {
                level,
                text: line,
                area: r.area,
                size,
            });
            i += 1;
            continue;
        }
        let b = if r.segs.len() == 1 || r.segs[0].text.chars().count() < 4 {
            bullet(&line)
        } else {
            None
        };
        let mut spans: Vec<Span> = vec![];
        let add = |spans: &mut Vec<Span>, r: &Row| {
            for s in &r.segs {
                let lead = match spans.last_mut() {
                    Some(l)
                        if l.text.ends_with('-')
                            && l.text.chars().rev().nth(1).is_some_and(char::is_lowercase)
                            && s.text.starts_with(char::is_lowercase) =>
                    {
                        l.text.pop();
                        ""
                    }
                    Some(l) if !l.text.ends_with(' ') => " ",
                    _ => "",
                };
                match spans.last_mut() {
                    Some(l) if l.bold == s.bold && l.italic == s.italic => {
                        l.text += lead;
                        l.text += &s.text;
                    }
                    _ => {
                        if let Some(l) = spans.last_mut() {
                            l.text += lead;
                        }
                        spans.push(Span {
                            text: s.text.clone(),
                            bold: s.bold,
                            italic: s.italic,
                        });
                    }
                }
            }
        };
        add(&mut spans, r);
        let (mut area, mut last) = (r.area, r);
        i += 1;
        while let Some(n) = rows.get(i) {
            let gap = n.area.y - last.area.bottom();
            let text = &n.segs[0].text;
            let ended = last.area.right() < right - (right - area.x) * 0.25;
            if gap > size * 0.75
                || (n.segs[0].size - size).abs() > 0.6
                || bullet(text).is_some()
                || table(&rows[i..]).is_some()
                || ended && text.starts_with(char::is_uppercase)
                || b.is_none() && (n.area.x - area.x).abs() > size * 2.5
            {
                break;
            }
            add(&mut spans, n);
            area = union(&area, &n.area);
            last = n;
            i += 1;
        }
        out.push(match b {
            Some((ordered, _)) => {
                let t: String = spans.iter().map(|s| s.text.as_str()).collect();
                Block::Item {
                    ordered,
                    text: bullet(&t).map_or(t, |x| x.1),
                    area,
                    size,
                }
            }
            None => Block::Paragraph { spans, area, size },
        });
    }
    out
}

/// Consecutive rows whose cells line up in at least two columns.
fn table(rows: &[Row]) -> Option<(usize, Vec<Vec<String>>)> {
    if rows.first()?.segs.len() < 2
        || bullet(&rows[0].segs[0].text).is_some()
        || rows[0].segs[0].text.chars().count() < 2 && rows[0].segs.len() == 2
    {
        return None;
    }
    let wide = |r: &Row| {
        r.segs
            .windows(2)
            .any(|w| w[1].area.x - w[0].area.right() > w[0].size * 0.45)
    };
    if !wide(&rows[0]) {
        return None;
    }
    let mut cols: Vec<(f32, f32)> = rows[0].segs.iter().map(|s| (s.area.x, s.area.right())).collect();
    let mut n = 1;
    for r in &rows[1..] {
        let gap = r.area.y - rows[n - 1].area.bottom();
        if gap > r.area.h * 2.2 {
            break;
        }
        // Every cell must fall under one known column, or open a new one in a clear gap.
        let mut hits = vec![];
        let mut next = cols.clone();
        let fits = r.segs.iter().all(|s| {
            let over: Vec<usize> = next
                .iter()
                .enumerate()
                .filter(|(_, c)| s.area.x < c.1 && s.area.right() > c.0)
                .map(|(i, _)| i)
                .collect();
            match over.as_slice() {
                [k] => {
                    hits.push(*k);
                    next[*k] = (next[*k].0.min(s.area.x), next[*k].1.max(s.area.right()));
                    true
                }
                [] => {
                    next.push((s.area.x, s.area.right()));
                    true
                }
                _ => false,
            }
        });
        if !fits
            || hits.is_empty()
            || r.segs.len() < 2 && !(rows.get(n + 1).is_some_and(|x| x.segs.len() > 1) && gap < r.area.h)
        {
            break;
        }
        cols = next;
        n += 1;
    }
    if n < 2 {
        return None;
    }
    cols.sort_by(|a, b| a.0.total_cmp(&b.0));
    if cols.windows(2).any(|w| w[1].0 < w[0].1) {
        return None;
    }
    let grid = rows[..n]
        .iter()
        .map(|r| {
            let mut v = vec![String::new(); cols.len()];
            for s in &r.segs {
                let m = s.area.x + s.area.w / 2.0;
                let k = cols.iter().position(|c| m >= c.0 && m <= c.1).unwrap_or(0);
                if !v[k].is_empty() {
                    v[k].push(' ');
                }
                v[k] += &s.text;
            }
            v
        })
        .collect();
    Some((n, grid))
}
