//! The sheets a document goes onto: their size and direction, the cover, headers and footers, and a last look
//! at whether everything is on them.
use super::Document;
use crate::{
    builtin::{
        flow::{Block, Section},
        html,
        ink::{Ink, Op, Page, Seg},
        tags::{self, Tags},
    },
    text::{esc, rtl},
};
use ff_core::{FfError, MarkdownOptions, Result};
use ff_pdf::geom::Matrix;
use std::{cell::Cell, rc::Rc};

/// Whether a page lies on its long side or stands on its short one. Nothing for the usual way.
pub(super) type Lies = Option<bool>;
/// The usual sheet, upright or on its side as it was chosen.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(super) struct Sheet {
    pub w: f64,
    pub h: f64,
    /// Top, right, bottom, left.
    pub margin: [f64; 4],
}
impl Sheet {
    pub fn new([w, h, m]: [f64; 3], o: &MarkdownOptions) -> Result<Self> {
        o.design.check()?;
        let margin = o.design.margins.map_or([m; 4], |m| m.map(f64::from));
        let s = Self { w, h, margin };
        let fine = |r: [f64; 2]| r.iter().all(|v| *v >= 72.0);
        // A page on its side is used only where it has room too, so this is asked for the usual one alone.
        if margin.iter().any(|m| !(0.0..=7000.0).contains(m)) || !fine(s.room(None)) || w.max(h) > 14_400.0 {
            return Err(FfError::invalid("the margins leave no room for text"));
        }
        Ok(s)
    }
    pub fn size(self, lies: Lies) -> [f64; 2] {
        let (long, short) = (self.w.max(self.h), self.w.min(self.h));
        match lies {
            None => [self.w, self.h],
            Some(true) => [long, short],
            Some(false) => [short, long],
        }
    }
    /// Width and height of the text.
    pub fn room(self, lies: Lies) -> [f64; 2] {
        let [w, h] = self.size(lies);
        let [t, r, b, l] = self.margin;
        [w - l - r, h - t - b]
    }
    /// Whether text has room on a page that lies like this.
    pub fn takes(self, lies: Lies) -> bool {
        self.room(lies).iter().all(|v| *v >= 72.0)
    }
    pub fn section(self, lies: Lies) -> Section {
        let [w, h] = self.size(lies);
        let near = |m: f64| (m * 0.5).clamp(12.0, 36.0);
        Section {
            w,
            h,
            margin: self.margin,
            header: near(self.margin[0]),
            footer: near(self.margin[2]),
            ..Default::default()
        }
    }
}

/// What the front matter says about the document.
#[derive(Debug, Clone, Default, PartialEq)]
pub(super) struct Facts {
    pub title: String,
    pub under: String,
    pub author: String,
    pub date: String,
    pub language: String,
}
impl Facts {
    pub fn of(doc: &Document) -> Self {
        let get = |names: &[&str]| {
            let all = &doc.tree().meta;
            let m = names.iter().find_map(|k| {
                all.iter()
                    .find(|m| m.key.eq_ignore_ascii_case(k) && !m.values.is_empty())
            });
            m.map(|m| m.values.join(", ").chars().take(500).collect::<String>())
                .unwrap_or_default()
        };
        let mut f = Self {
            title: get(&["title"]),
            under: get(&["subtitle", "description"]),
            author: get(&["author", "authors"]),
            date: get(&["date"]),
            language: get(&["lang", "language"]),
        };
        if f.title.trim().is_empty() {
            let first = doc.headings().into_iter().find(|h| h.1 == 1);
            f.title = first.map(|h| h.3.chars().take(500).collect()).unwrap_or_default();
        }
        let fine = |c: char| c.is_ascii_alphanumeric() || c == '-';
        if !(2..=20).contains(&f.language.len()) || !f.language.chars().all(fine) {
            f.language.clear();
        }
        f
    }
    pub fn cover(&self) -> String {
        let line = |class: &str, t: &str| {
            if t.trim().is_empty() {
                return String::new();
            }
            let d = if rtl(t) { " dir=\"rtl\"" } else { "" };
            format!("<p class=\"{class}\"{d}>{}</p>", esc(t))
        };
        format!(
            "<div class=\"cover\">{}{}{}{}</div>",
            line("title", &self.title),
            line("under", &self.under),
            line("by", &self.author),
            line("by", &self.date)
        )
    }
}

/// A header or footer: its three parts, with the numbers and names that stand for themselves.
pub(super) fn strip(
    text: &str,
    f: &Facts,
    css: &str,
    o: &MarkdownOptions,
    s: &Section,
    ink: &mut Ink,
) -> Result<Option<Rc<Vec<Block>>>> {
    if text.trim().is_empty() {
        return Ok(None);
    }
    let room = s.w - s.margin[1] - s.margin[3];
    let filled = |part: &str| {
        let brief = |t: &str| {
            let short: String = t.chars().take(60).collect();
            esc(&if short.len() < t.len() { short + "…" } else { short })
        };
        let mut t = esc(part.trim());
        for (name, to) in [
            ("{title}", brief(&f.title)),
            ("{author}", brief(&f.author)),
            ("{date}", brief(&f.date)),
            ("{page}", "<x-page>".into()),
            ("{pages}", "<x-pages>".into()),
            ("{section}", "<x-section>".into()),
        ] {
            t = t.replace(name, &to);
        }
        t
    };
    let mut parts = text.splitn(3, '|').map(filled);
    let mut next = || parts.next().unwrap_or_default();
    let (left, middle, right) = (next(), next(), next());
    let html = format!(
        "<body><p style=\"margin:0;font-size:{:.2}pt;color:#59636e;white-space:nowrap;-tabs:{:.2}pt|center,{room:.2}pt|right\">{left}<x-tab>{middle}<x-tab>{right}</p></body>",
        (o.size as f64 * 0.8).clamp(6.0, 14.0),
        room / 2.0,
    );
    let own = Section {
        blocks: vec![],
        ..s.clone()
    };
    Ok(Some(Rc::new(html::section(&html, css, own, ink)?.blocks)))
}

/// Looks for text and pictures that leave the paper or run into its margin. Gives the page, counted from 1,
/// what is there, and its line in the source.
pub(super) fn spills(
    pages: &[Page],
    margin: [f64; 4],
    tags: Option<&Tags>,
) -> Vec<(usize, &'static str, Option<usize>)> {
    let mut out = vec![];
    for (i, p) in pages.iter().enumerate() {
        let mut s = Search {
            // Borders and letters that lean stand out a little without harm.
            area: [margin[3] - 9.0, 0.0, p.w - margin[1] + 9.0, p.h],
            found: vec![],
            read: vec![],
            reach: Default::default(),
        };
        s.look(&p.ops, Matrix::ID, None, tags::NONE, 0);
        let mut lines = vec![];
        for (what, y, tag) in s.found {
            // A line or a background belongs to the text beside it.
            let near = || s.read.iter().min_by(|a, b| (a.0 - y).abs().total_cmp(&(b.0 - y).abs()));
            let tag = if tag == tags::NONE {
                near().map_or(tag, |r| r.1)
            } else {
                tag
            };
            let line = tags.and_then(|t| t.line_of(tag));
            if !lines.contains(&line) {
                lines.push(line);
                out.push((i + 1, what, line));
            }
        }
    }
    out
}
/// Ends pages a margin behind what is on them.
pub(super) fn crop(pages: &mut [Page], margin: [f64; 4]) {
    for p in pages {
        let mut s = Search {
            area: [f64::MIN, f64::MIN, f64::MAX, f64::MAX],
            found: vec![],
            read: vec![],
            reach: Default::default(),
        };
        s.look(&p.ops, Matrix::ID, None, tags::NONE, 0);
        let [x, y] = s.reach.get();
        p.w = (x + margin[1]).clamp(margin[3] + margin[1] + 1.0, p.w);
        p.h = (y + margin[2]).clamp(margin[0] + margin[2] + 1.0, p.h);
    }
}
/// Looks for what reaches out of an area.
struct Search {
    area: [f64; 4],
    /// What it is, its height and its element.
    found: Vec<(&'static str, f64, usize)>,
    /// Heights of what is read, with its element.
    read: Vec<(f64, usize)>,
    /// How far everything goes to the right and down.
    reach: Rc<Cell<[f64; 2]>>,
}
impl Search {
    fn look(&mut self, ops: &[Op], m: Matrix, clip: Option<[f64; 4]>, tag: usize, depth: usize) {
        if depth > 60 || self.found.len() > 200 {
            return;
        }
        let (area, reach) = (self.area, self.reach.clone());
        let out = |b: [f64; 4]| {
            let b = m.bounds(b);
            // What a clip hides on purpose, such as the rest of a tile, is on another page.
            let b = clip.map_or(b, |c| [b[0].max(c[0]), b[1].max(c[1]), b[2].min(c[2]), b[3].min(c[3])]);
            if b[0] <= b[2] && b[1] <= b[3] {
                let r = reach.get();
                reach.set([r[0].max(b[2]), r[1].max(b[3])]);
            }
            let over = b[0] < area[0] || b[1] < area[1] || b[2] > area[2] || b[3] > area[3];
            (b[0] < b[2] && b[1] < b[3] && over).then_some((b[1] + b[3]) / 2.0)
        };
        for o in ops {
            match o {
                Op::Text { x, y, run } => {
                    let own = if run.tag == tags::NONE { tag } else { run.tag };
                    if own != tags::NONE {
                        self.read.push((m.apply(*x, *y).1, own));
                    }
                    let wide: f64 =
                        run.marks.iter().map(|m| m.step as f64).sum::<f64>() / 1000.0 * run.size * run.stretch;
                    let b = out([*x, y - run.size * 0.7, x + wide, *y]);
                    self.found.extend(b.map(|y| ("text", y, own)));
                }
                Op::Picture { area: [x, y, w, h], .. } => {
                    let b = out([*x, *y, x + w, y + h]);
                    self.found.extend(b.map(|y| ("a picture", y, tag)));
                }
                Op::Path { path, .. } => {
                    self.found
                        .extend(out(around(path)).map(|y| ("a drawing or line", y, tag)));
                }
                Op::Group { m: own, clip: c, ops } => {
                    let next = own.then(m);
                    let c = c.as_ref().map(|c| next.bounds(around(c)));
                    let c = match (c, clip) {
                        (Some(a), Some(b)) => Some([a[0].max(b[0]), a[1].max(b[1]), a[2].min(b[2]), a[3].min(b[3])]),
                        (a, b) => a.or(b),
                    };
                    self.look(ops, next, c, tag, depth + 1);
                }
                Op::Tag { tag, ops } => self.look(ops, m, clip, *tag, depth + 1),
                _ => {}
            }
        }
    }
}
fn around(path: &[Seg]) -> [f64; 4] {
    let mut b = [f64::MAX, f64::MAX, f64::MIN, f64::MIN];
    let mut put = |x: f64, y: f64| b = [b[0].min(x), b[1].min(y), b[2].max(x), b[3].max(y)];
    for s in path {
        match *s {
            Seg::M(x, y) | Seg::L(x, y) => put(x, y),
            // Reaches of a curve are not on it.
            Seg::C(.., x, y) => put(x, y),
            Seg::Z => {}
        }
    }
    b
}
