//! Word documents: either flowing text, or every line where it was printed.
use crate::{
    layout::{running, Align, Block, Form, PageLayout, Running, Span},
    ooxml::{emu, package, rels, types, x, HEAD, REL},
    scene::{Media, Seg},
    tables::Grid,
    text::rtl,
};
use ff_core::Result;
use std::{collections::HashMap, fmt::Write, sync::Arc};

const NS: &str = "xmlns:w=\"http://schemas.openxmlformats.org/wordprocessingml/2006/main\"";
fn twips(pt: f32) -> i64 {
    (pt * 20.0).round() as i64
}
/// A name that word processors know, from the name inside a PDF.
pub fn font(name: &str) -> String {
    let base = name.split([',', '-']).next().unwrap_or(name);
    let base = ["PSMT", "PS", "MT"]
        .iter()
        .find_map(|s| base.strip_suffix(s))
        .unwrap_or(base);
    if base.contains(' ') || base.starts_with("DejaVu") {
        return base.replace("DejaVu", "DejaVu ").replace("  ", " ").trim().to_owned();
    }
    let mut out = String::new();
    let mut last = ' ';
    for c in base.chars() {
        if c.is_uppercase() && last.is_lowercase() {
            out.push(' ');
        }
        out.push(c);
        last = c;
    }
    // Names such as F1 or CIDFont say nothing.
    if out.len() < 4 || out.contains('+') || out.contains("Font") {
        return String::new();
    }
    out
}

#[derive(Default)]
struct Parts {
    links: Vec<String>,
    media: Vec<Arc<Media>>,
    /// Ordered lists: number format, level and latest number; and where each starts.
    lists: Vec<(usize, u8, u32)>,
    starts: Vec<u32>,
    drawn: usize,
}
fn properties(s: &Span, bold: bool) -> String {
    let mut p = String::new();
    let f = font(&s.font);
    if !f.is_empty() {
        let f = x(&f);
        let _ = write!(p, "<w:rFonts w:ascii=\"{f}\" w:hAnsi=\"{f}\" w:cs=\"{f}\"/>");
    }
    // Bold and italic of right-to-left letters are settings of their own.
    let back = rtl(&s.text);
    if s.bold || bold {
        p += if back { "<w:b/><w:bCs/>" } else { "<w:b/>" };
    }
    if s.italic {
        p += if back { "<w:i/><w:iCs/>" } else { "<w:i/>" };
    }
    if s.colour.len() == 7 && s.colour != "#000000" {
        let _ = write!(p, "<w:color w:val=\"{}\"/>", s.colour[1..].to_uppercase());
    }
    if s.size > 0.0 {
        let _ = write!(p, "<w:sz w:val=\"{0}\"/><w:szCs w:val=\"{0}\"/>", half(s.size));
    }
    if s.link.is_some() {
        p += "<w:u w:val=\"single\"/>";
    }
    p += match s.shift {
        1 => "<w:vertAlign w:val=\"superscript\"/>",
        -1 => "<w:vertAlign w:val=\"subscript\"/>",
        _ => "",
    };
    if back {
        p += "<w:rtl/>";
    }
    p
}
fn half(size: f32) -> u32 {
    (size * 2.0).round().clamp(2.0, 3276.0) as u32
}
fn words(t: &str) -> String {
    t.split('\t')
        .map(|t| format!("<w:t xml:space=\"preserve\">{}</w:t>", x(t)))
        .collect::<Vec<_>>()
        .join("<w:tab/>")
}
impl Parts {
    /// `size` gives raised characters the size of their line, because Word makes them smaller itself.
    fn runs(&mut self, spans: &[Span], size: f32, number: Option<(usize, usize)>) -> String {
        let (mut out, mut at) = (String::new(), 0);
        for s in spans {
            let s = &Span {
                size: if s.shift != 0 { size } else { s.size },
                ..s.clone()
            };
            let p = properties(s, false);
            let run = |t: &str| {
                if t.is_empty() {
                    String::new()
                } else {
                    format!("<w:r><w:rPr>{p}</w:rPr>{}</w:r>", words(t))
                }
            };
            let end = at + s.text.len();
            let r = match number.filter(|n| n.0 >= at && n.1 <= end) {
                Some((a, b)) => format!(
                    "{}<w:fldSimple w:instr=\" PAGE \">{}</w:fldSimple>{}",
                    run(&s.text[..a - at]),
                    run(&s.text[a - at..b - at]),
                    run(&s.text[b - at..])
                ),
                None => run(&s.text),
            };
            at = end;
            match &s.link {
                Some(l) => {
                    let n = self.links.iter().position(|k| k == l).unwrap_or_else(|| {
                        self.links.push(l.clone());
                        self.links.len() - 1
                    });
                    let _ = write!(out, "<w:hyperlink r:id=\"h{n}\">{r}</w:hyperlink>");
                }
                None => out += &r,
            }
        }
        out
    }
    fn drawing(&mut self, m: &Arc<Media>, w: f32, h: f32, behind: bool) -> String {
        let n = self.media.iter().position(|k| Arc::ptr_eq(k, m)).unwrap_or_else(|| {
            self.media.push(m.clone());
            self.media.len() - 1
        });
        self.drawn += 1;
        let (id, w, h) = (self.drawn, emu(w), emu(h));
        let pic = format!("<wp:docPr id=\"{id}\" name=\"Picture {id}\"/><a:graphic xmlns:a=\"http://schemas.openxmlformats.org/drawingml/2006/main\"><a:graphicData uri=\"http://schemas.openxmlformats.org/drawingml/2006/picture\"><pic:pic xmlns:pic=\"http://schemas.openxmlformats.org/drawingml/2006/picture\"><pic:nvPicPr><pic:cNvPr id=\"{id}\" name=\"Picture {id}\"/><pic:cNvPicPr/></pic:nvPicPr><pic:blipFill><a:blip r:embed=\"img{n}\"/><a:stretch><a:fillRect/></a:stretch></pic:blipFill><pic:spPr><a:xfrm><a:off x=\"0\" y=\"0\"/><a:ext cx=\"{w}\" cy=\"{h}\"/></a:xfrm><a:prstGeom prst=\"rect\"><a:avLst/></a:prstGeom></pic:spPr></pic:pic></a:graphicData></a:graphic>");
        let inner = if behind {
            format!("<wp:anchor distT=\"0\" distB=\"0\" distL=\"0\" distR=\"0\" simplePos=\"0\" relativeHeight=\"0\" behindDoc=\"1\" locked=\"1\" layoutInCell=\"1\" allowOverlap=\"1\"><wp:simplePos x=\"0\" y=\"0\"/><wp:positionH relativeFrom=\"page\"><wp:posOffset>0</wp:posOffset></wp:positionH><wp:positionV relativeFrom=\"page\"><wp:posOffset>0</wp:posOffset></wp:positionV><wp:extent cx=\"{w}\" cy=\"{h}\"/><wp:wrapNone/>{pic}</wp:anchor>")
        } else {
            format!("<wp:inline><wp:extent cx=\"{w}\" cy=\"{h}\"/>{pic}</wp:inline>")
        };
        format!("<w:r><w:drawing>{inner}</w:drawing></w:r>")
    }

    fn table(&mut self, g: &Grid, left: f32, lead: &str) -> String {
        let edge = |on: bool| {
            ["top", "left", "bottom", "right", "insideH", "insideV"]
                .map(|e| {
                    if on {
                        format!("<w:{e} w:val=\"single\" w:sz=\"4\" w:space=\"0\" w:color=\"808080\"/>")
                    } else {
                        format!("<w:{e} w:val=\"nil\"/>")
                    }
                })
                .concat()
        };
        let cols: String =
            g.xs.windows(2)
                .map(|w| format!("<w:gridCol w:w=\"{}\"/>", twips(w[1] - w[0]).max(20)))
                .collect();
        // Columns whose text ends at the same place are set to the right.
        let right: Vec<bool> = (0..g.cols())
            .map(|c| {
                let own = g.cells.iter().filter(|x| x.col == c && x.across == 1 && x.row > 0);
                let v: Vec<_> = own.filter_map(|x| x.area).collect();
                let spread = |f: fn(&ff_core::Area) -> f32| {
                    v.iter().map(f).fold(0.0, f32::max) - v.iter().map(f).fold(f32::MAX, f32::min)
                };
                let off = v.first().map_or(0.0, |a| (a.x - g.xs[c]) - (g.xs[c + 1] - a.right()));
                v.len() > 1 && spread(|a| a.right()) < 1.5 && (spread(|a| a.x) > 3.0 || off > 6.0)
            })
            .collect();
        // White space between the edge of a cell and its text, as printed.
        let pad = |at_right: bool| {
            let cells = g.cells.iter().filter(|c| c.across == 1 && right[c.col] == at_right);
            let gaps = cells.filter_map(|c| {
                let a = c.area?;
                Some(if at_right {
                    g.xs[c.col + 1] - a.right()
                } else {
                    a.x - g.xs[c.col]
                })
            });
            twips(gaps.fold(f32::MAX, f32::min).clamp(0.0, 10.0))
        };
        let mut o = format!(
            "<w:tbl><w:tblPr><w:tblW w:w=\"{}\" w:type=\"dxa\"/><w:tblInd w:w=\"{}\" w:type=\"dxa\"/><w:tblBorders>{}</w:tblBorders><w:tblLayout w:type=\"fixed\"/><w:tblCellMar><w:left w:w=\"{}\" w:type=\"dxa\"/><w:right w:w=\"{}\" w:type=\"dxa\"/></w:tblCellMar></w:tblPr><w:tblGrid>{cols}</w:tblGrid>",
            twips(g.area.w),
            twips(g.area.x - left).max(0),
            edge(g.ruled),
            pad(false),
            pad(true)
        );
        let head = (0..g.rows()).take_while(|r| {
            let mut c = g.cells.iter().filter(|c| c.row == *r && !c.spans.is_empty()).peekable();
            c.peek().is_some() && c.all(|c| c.bold())
        });
        let head = head.count().min(3);
        let mut lead = Some(lead);
        for r in 0..g.rows() {
            let _ = write!(
                o,
                "<w:tr><w:trPr><w:cantSplit/><w:trHeight w:val=\"{}\" w:hRule=\"atLeast\"/>{}</w:trPr>",
                twips((g.ys[r + 1] - g.ys[r]).clamp(1.0, 600.0)),
                if r < head && g.rows() > head {
                    "<w:tblHeader/>"
                } else {
                    ""
                }
            );
            let mut c = 0;
            while c < g.cols() {
                let Some(k) = g
                    .cells
                    .iter()
                    .find(|k| k.col <= c && c < k.col + k.across && k.row <= r && r < k.row + k.down)
                else {
                    o += &format!(
                        "<w:tc><w:tcPr><w:tcW w:w=\"{}\" w:type=\"dxa\"/></w:tcPr><w:p/></w:tc>",
                        twips(g.xs[c + 1] - g.xs[c])
                    );
                    c += 1;
                    continue;
                };
                let _ = write!(
                    o,
                    "<w:tc><w:tcPr><w:tcW w:w=\"{}\" w:type=\"dxa\"/>",
                    twips(g.xs[k.col + k.across] - g.xs[k.col])
                );
                if k.across > 1 {
                    let _ = write!(o, "<w:gridSpan w:val=\"{}\"/>", k.across);
                }
                if k.down > 1 {
                    o += if k.row == r {
                        "<w:vMerge w:val=\"restart\"/>"
                    } else {
                        "<w:vMerge/>"
                    };
                }
                if let Some(f) = &k.fill {
                    let _ = write!(
                        o,
                        "<w:shd w:val=\"clear\" w:color=\"auto\" w:fill=\"{}\"/>",
                        f[1..].to_uppercase()
                    );
                }
                // The side a line does not touch gives room for letters that are a little wider.
                let free = if right[k.col] && k.across == 1 { "left" } else { "right" };
                let _ = write!(o, "<w:tcMar><w:{free} w:w=\"0\" w:type=\"dxa\"/></w:tcMar>");
                let low = g.ys[(k.row + k.down).min(g.rows())];
                if k.area
                    .is_some_and(|a| ((a.y - g.ys[k.row]) - (low - a.bottom())).abs() < 3.0)
                {
                    o += "<w:vAlign w:val=\"center\"/>";
                }
                o += "</w:tcPr><w:p>";
                let middle = k.area.is_some_and(|a| {
                    let (l, t) = (a.x - g.xs[k.col], g.xs[k.col + k.across] - a.right());
                    k.across > 1 && (l - t).abs() < 4.0 && l > 8.0
                });
                let back = rtl(&k.text());
                let jc = if middle {
                    "<w:jc w:val=\"center\"/>"
                } else if (right[k.col] && k.across == 1) != back {
                    "<w:jc w:val=\"right\"/>"
                } else {
                    ""
                };
                let _ = write!(
                    o,
                    "<w:pPr>{}{}{jc}</w:pPr>",
                    if back { "<w:bidi/>" } else { "" },
                    lead.take().unwrap_or("")
                );
                if k.row == r {
                    let size = k.spans.iter().map(|s| s.size).fold(0.0, f32::max);
                    o += &self.runs(&k.spans, size, None);
                }
                o += "</w:p></w:tc>";
                c = k.col + k.across;
            }
            o += "</w:tr>";
        }
        o + "</w:tbl>"
    }

    /// Everything a paragraph says about its place, in the order the format asks for.
    fn paragraph(&mut self, b: &Block, at: &Place) -> String {
        let mut p = String::new();
        let (size, form) = match b {
            Block::Heading { level, size, form, .. } => {
                let _ = write!(p, "<w:pStyle w:val=\"Heading{level}\"/>");
                (*size, Some(form))
            }
            Block::Paragraph { size, form, .. } => (*size, Some(form)),
            Block::Item { size, .. } => (*size, None),
            Block::Table { .. } | Block::Picture { .. } => (0.0, None),
        };
        if at.new_page {
            p += "<w:pageBreakBefore/>";
        }
        let mut indent = String::new();
        if let Block::Item {
            ordered, marker, level, ..
        } = b
        {
            let n = if *ordered { self.list(marker, *level) } else { 1 };
            let _ = write!(
                p,
                "<w:numPr><w:ilvl w:val=\"{level}\"/><w:numId w:val=\"{n}\"/></w:numPr>"
            );
        }
        if let Some(Form { fill: Some(f), .. }) = form {
            let _ = write!(
                p,
                "<w:shd w:val=\"clear\" w:color=\"auto\" w:fill=\"{}\"/>",
                f[1..].to_uppercase()
            );
        }
        let form = form.cloned().unwrap_or_default();
        if !form.tabs.is_empty() {
            p += "<w:tabs>";
            for t in &form.tabs {
                let kind = if *t < 0.0 { "right" } else { "left" };
                let _ = write!(
                    p,
                    "<w:tab w:val=\"{kind}\" w:pos=\"{}\"/>",
                    twips(t.abs() - at.left).max(0)
                );
            }
            p += "</w:tabs>";
        }
        // In a paragraph that reads from the right, Word counts sides from the start of the line.
        let back = rtl(&b.text());
        if back {
            p += "<w:bidi/>";
        }
        let mut space = format!(
            "<w:spacing w:before=\"{}\" w:after=\"0\"",
            twips(at.before.clamp(0.0, 400.0))
        );
        if form.pitch > size * 0.95 && size > 0.0 {
            let _ = write!(space, " w:line=\"{}\" w:lineRule=\"exact\"", twips(form.pitch));
        }
        p += &(space + "/>");
        let (left, right) = match b {
            Block::Item { .. } | Block::Picture { .. } | Block::Table { .. } => (0.0, 0.0),
            _ => (form.indent + at.inset, at.narrow(form.align)),
        };
        let (left, right) = if back { (right, left) } else { (left, right) };
        // The first line was measured from the left edge, which is where these lines end.
        let form = Form {
            first: if back { 0.0 } else { form.first },
            ..form
        };
        if left > 1.0 || right > 1.0 || form.first.abs() > 1.0 {
            let _ = write!(indent, "<w:ind w:left=\"{}\"", twips(left));
            if right > 1.0 {
                let _ = write!(indent, " w:right=\"{}\"", twips(right));
            }
            if form.first > 1.0 {
                let _ = write!(indent, " w:firstLine=\"{}\"", twips(form.first));
            } else if form.first < -1.0 {
                let _ = write!(indent, " w:hanging=\"{}\"", twips(-form.first));
            }
            indent += "/>";
        }
        p += &indent;
        p += match form.align {
            Align::Left if back => "<w:jc w:val=\"right\"/>",
            Align::Right if back => "",
            Align::Left => "",
            Align::Centre => "<w:jc w:val=\"center\"/>",
            Align::Right => "<w:jc w:val=\"right\"/>",
            Align::Both => "<w:jc w:val=\"both\"/>",
        };
        if let Block::Picture { picture, .. } = b {
            let (l, r) = (picture.area.x - at.left, at.right - picture.area.right());
            if l > 6.0 && (l - r).abs() < 6.0 {
                p += "<w:jc w:val=\"center\"/>";
            } else if l > 2.0 {
                let _ = write!(p, "<w:ind w:left=\"{}\"/>", twips(l));
            }
        }
        p
    }
    fn list(&mut self, marker: &str, level: u8) -> usize {
        let inner: String = marker.chars().filter(|c| c.is_alphanumeric()).collect();
        let letter = inner.starts_with(|c: char| c.is_alphabetic());
        let kind = match (letter, marker.ends_with(')'), marker.starts_with('(')) {
            (true, _, false) => 3,
            (true, _, true) => 4,
            (_, true, false) => 2,
            (_, true, true) => 5,
            _ => 1,
        };
        let n = if letter {
            inner.bytes().next().map_or(1, |b| (b - b'a') as u32 + 1)
        } else {
            inner.parse().unwrap_or(1)
        };
        // A number that follows the last one continues its list; any other starts a new one.
        if let Some(i) = self
            .lists
            .iter()
            .rposition(|l| l.0 == kind && l.1 == level && l.2 + 1 == n)
        {
            self.lists[i].2 = n;
            return i + 2;
        }
        self.lists.push((kind, level, n));
        self.starts.push(n);
        self.lists.len() + 1
    }
}
struct Place {
    new_page: bool,
    before: f32,
    left: f32,
    right: f32,
    /// How far the text around it stays inside the margins of the paper.
    inset: f32,
    outset: f32,
}
impl Place {
    /// Lines that end where they like say little about the right margin, unless they are very short.
    fn narrow(&self, a: Align) -> f32 {
        let wide = self.right - self.left;
        if a != Align::Left {
            self.outset
        } else if self.outset > wide * 0.25 {
            // Room for letters that are a little wider.
            self.outset - wide * 0.06
        } else {
            0.0
        }
    }
}

#[derive(Clone, Copy, PartialEq)]
struct Sheet {
    w: f32,
    h: f32,
    /// left, top, right, bottom
    margin: [f32; 4],
    header: f32,
    footer: f32,
}
/// Paper, columns, and whether it starts on a new page.
type Section = (Sheet, Vec<(f32, f32)>, bool);
fn section(s: &Sheet, columns: &[(f32, f32)], next: bool, extra: &str, start: Option<i64>, title: bool) -> String {
    let kind = if next { "nextPage" } else { "continuous" };
    let turned = if s.w > s.h { " w:orient=\"landscape\"" } else { "" };
    let mut o = format!(
        "<w:sectPr>{extra}<w:type w:val=\"{kind}\"/><w:pgSz w:w=\"{}\" w:h=\"{}\"{turned}/><w:pgMar w:top=\"{}\" w:right=\"{}\" w:bottom=\"{}\" w:left=\"{}\" w:header=\"{}\" w:footer=\"{}\" w:gutter=\"0\"/>",
        twips(s.w), twips(s.h), twips(s.margin[1]), twips(s.margin[2]), twips(s.margin[3]), twips(s.margin[0]), twips(s.header), twips(s.footer)
    );
    if let Some(n) = start {
        let _ = write!(o, "<w:pgNumType w:start=\"{n}\"/>");
    }
    if columns.len() > 1 {
        let _ = write!(o, "<w:cols w:num=\"{}\" w:equalWidth=\"0\">", columns.len());
        for (i, c) in columns.iter().enumerate() {
            let gap = columns.get(i + 1).map_or(0.0, |n| n.0 - c.1);
            let _ = write!(o, "<w:col w:w=\"{}\" w:space=\"{}\"/>", twips(c.1 - c.0), twips(gap));
        }
        o += "</w:cols>";
    }
    if title {
        o += "<w:titlePg/>";
    }
    o + "</w:sectPr>"
}

/// White space around the text of all pages of one size.
fn sheet(pages: &[PageLayout], r: &Running, w: f32, h: f32) -> Sheet {
    let mut m = [w, h, w, h];
    let (mut top, mut low) = (h, h);
    for (n, p) in pages.iter().enumerate().filter(|p| p.1.width == w && p.1.height == h) {
        for (k, b) in p.blocks.iter().enumerate() {
            let a = b.area();
            if matches!(b, Block::Paragraph { form, .. } if form.turn != 0) {
                continue;
            }
            if r.skip.contains(&(n, k)) {
                if a.y < h / 2.0 {
                    top = top.min(a.y);
                } else {
                    low = low.min(h - a.bottom());
                }
                continue;
            }
            m = [
                m[0].min(a.x),
                m[1].min(a.y),
                m[2].min(w - a.right()),
                m[3].min(h - a.bottom()),
            ];
        }
    }
    let m = m.map(|v| v.clamp(0.0, w.min(h) / 3.0));
    Sheet {
        w,
        h,
        // Some room at the foot, so that slightly wider letters don't push a line to a new page.
        margin: [m[0], m[1], (m[2] - 1.0).max(0.0), (m[3] * 0.55).min(m[3])],
        header: if top < h { top.max(0.0) } else { 20.0 },
        footer: if low < h { low.max(0.0) * 0.9 } else { 20.0 },
    }
}

pub struct Written {
    pub bytes: Vec<u8>,
    /// Paragraphs that went on over the end of a page and are whole again.
    pub joined: usize,
    pub running: bool,
}

/// Flowing text. `picture` gives an image of a page that has nothing to read.
pub fn flowing(pages: &[PageLayout], picture: &mut dyn FnMut(usize) -> Result<Vec<u8>>) -> Result<Written> {
    let r = running(pages);
    let mut parts = Parts::default();
    let mut body = String::new();
    let mut joined = 0;
    let mut sheets: HashMap<(u32, u32), Sheet> = HashMap::new();
    let start = r.numbers.iter().flatten().next().map(|n| n.2);
    let mut open: Option<Section> = None;
    let mut first = true;
    let refs = |f: bool| {
        if !f {
            return String::new();
        }
        let mut s = String::new();
        if !r.header.is_empty() {
            s += "<w:headerReference w:type=\"default\" r:id=\"hd\"/>";
        }
        if !r.footer.is_empty() {
            s += "<w:footerReference w:type=\"default\" r:id=\"ft\"/>";
        }
        s
    };
    // The last paragraph is held back while it may go on, on the next page.
    let mut held: Option<(Block, Place)> = None;
    for (i, p) in pages.iter().enumerate() {
        let s = *sheets
            .entry((p.width.to_bits(), p.height.to_bits()))
            .or_insert_with(|| sheet(pages, &r, p.width, p.height));
        let mut new_page = i > 0;
        if p.blocks
            .iter()
            .all(|b| b.text().is_empty() && !matches!(b, Block::Picture { .. }))
        {
            if let Some((b, at)) = held.take() {
                let props = parts.paragraph(&b, &at);
                let t = text(&mut parts, &b);
                let _ = write!(body, "<w:p><w:pPr>{props}</w:pPr>{t}</w:p>");
            }
            let m = Arc::new(Media {
                data: picture(i)?,
                ext: "png",
            });
            let flat = Sheet {
                margin: [0.0; 4],
                header: 0.0,
                footer: 0.0,
                ..s
            };
            change(&mut body, &mut open, flat, &[], true, &mut first, &refs, start, r.title);
            let d = parts.drawing(&m, p.width, p.height - 2.0, false);
            let _ = write!(body, "<w:p><w:pPr><w:spacing w:before=\"0\" w:after=\"0\" w:line=\"240\" w:lineRule=\"auto\"/></w:pPr>{d}</w:p>");
            continue;
        }
        let mut n = 0;
        // Where the part of the page above ends.
        let mut low = s.margin[1];
        for z in &p.zones {
            let count: usize = z.counts.iter().sum();
            let own = (n..n + count).filter(|k| !r.skip.contains(&(i, *k)));
            let ends = own
                .map(|k| p.blocks[k].area())
                .fold((f32::MAX, low), |t, a| (t.0.min(a.y), t.1.max(a.bottom())));
            let begin = std::mem::replace(&mut low, ends.1);
            let cols = if z.columns.len() > 1 { z.columns.clone() } else { vec![] };
            for (c, count) in z.counts.iter().enumerate() {
                let edge = if cols.is_empty() {
                    (s.margin[0], p.width - s.margin[2])
                } else {
                    z.columns[c]
                };
                let from = n;
                n += count;
                let own: Vec<usize> = (from..n).filter(|k| !r.skip.contains(&(i, *k))).collect();
                let mut above: Option<f32> = None;
                for k in &own {
                    let b = &p.blocks[*k];
                    let a = b.area();
                    if new_page {
                        // A sentence that runs on over the page break is one paragraph.
                        if let Some((Block::Paragraph { spans, form, size, .. }, _)) = held.as_mut() {
                            let same = open.as_ref().is_some_and(|o| o.0 == s && o.1 == cols);
                            if let Block::Paragraph {
                                spans: more,
                                size: z,
                                form: f,
                                ..
                            } = b
                            {
                                let end = spans.last().map_or("", |s| s.text.trim_end());
                                let goes_on = !end.ends_with(['.', '!', '?', ':', ';', '।', '。'])
                                    && more.first().is_some_and(|s| s.text.starts_with(char::is_lowercase))
                                    && (*size - z).abs() < 0.6
                                    && form.turn == 0
                                    && f.turn == 0;
                                if same && goes_on {
                                    if let Some(l) = spans.last_mut().filter(|l| !l.text.ends_with(' ')) {
                                        l.text.push(' ');
                                    }
                                    spans.extend(more.iter().cloned());
                                    joined += 1;
                                    new_page = false;
                                    above = Some(a.bottom());
                                    continue;
                                }
                            }
                        }
                    }
                    if let Some((b, at)) = held.take() {
                        let props = parts.paragraph(&b, &at);
                        let t = text(&mut parts, &b);
                        let _ = write!(body, "<w:p><w:pPr>{props}</w:pPr>{t}</w:p>");
                    }
                    let changed = change(
                        &mut body, &mut open, s, &cols, new_page, &mut first, &refs, start, r.title,
                    );
                    let break_here = new_page && !changed;
                    new_page = false;
                    let column = c > 0 && k == &own[0];
                    if column {
                        body += "<w:p><w:pPr><w:spacing w:before=\"0\" w:after=\"0\" w:line=\"20\" w:lineRule=\"exact\"/></w:pPr><w:r><w:br w:type=\"column\"/></w:r></w:p>";
                    }
                    let base = above.unwrap_or(if column { ends.0 } else { begin });
                    let at = Place {
                        new_page: break_here,
                        before: a.y - base,
                        left: edge.0,
                        right: edge.1,
                        inset: (z.columns[c].0 - edge.0).max(0.0),
                        outset: (edge.1 - z.columns[c].1).max(0.0),
                    };
                    above = Some(a.bottom());
                    match b {
                        Block::Table { grid, .. } => {
                            // Two tables in a row would become one, and space above needs something to stand on.
                            let _ = write!(body, "<w:p><w:pPr>{}<w:spacing w:before=\"0\" w:after=\"0\" w:line=\"{}\" w:lineRule=\"exact\"/></w:pPr></w:p>", if break_here { "<w:pageBreakBefore/>" } else { "" }, twips(at.before.clamp(2.0, 200.0)));
                            body += &parts.table(grid, edge.0, "<w:spacing w:before=\"0\" w:after=\"0\"/>");
                        }
                        Block::Picture { picture, .. } => {
                            let props = parts.paragraph(b, &at);
                            let k = ((edge.1 - edge.0 + 2.0) / picture.area.w).min(1.0);
                            let d = parts.drawing(&picture.media, picture.area.w * k, picture.area.h * k, false);
                            let _ = write!(body, "<w:p><w:pPr>{props}</w:pPr>{d}</w:p>");
                        }
                        b => held = Some((b.clone(), at)),
                    }
                }
            }
        }
    }
    if let Some((b, at)) = held.take() {
        let props = parts.paragraph(&b, &at);
        let t = text(&mut parts, &b);
        let _ = write!(body, "<w:p><w:pPr>{props}</w:pPr>{t}</w:p>");
    }
    if body.ends_with("</w:tbl>") {
        body += "<w:p/>";
    }
    let last = match &open {
        Some((s, c, next)) => section(
            s,
            c,
            *next,
            &refs(first),
            if first { start } else { None },
            first && r.title,
        ),
        None => String::new(),
    };
    let mut extra = vec![];
    for (id, tag, list, from) in [("hd", "hdr", &r.header, 0), ("ft", "ftr", &r.footer, r.header.len())] {
        if list.is_empty() {
            continue;
        }
        let s = sheets.values().next().copied();
        let left = s.map_or(0.0, |s| s.margin[0]);
        let mut lines = String::new();
        for (k, b) in list.iter().enumerate() {
            let place = Place {
                new_page: false,
                before: 0.0,
                left,
                right: s.map_or(0.0, |s| s.w - s.margin[2]),
                inset: 0.0,
                outset: 0.0,
            };
            // Headers are plain lines, whatever they look like.
            let b = match b.clone() {
                Block::Heading {
                    spans,
                    area,
                    size,
                    form,
                    ..
                } => Block::Paragraph {
                    spans,
                    area,
                    size,
                    form,
                },
                b => b,
            };
            let props = parts.paragraph(&b, &place);
            let size = b.spans().iter().map(|s| s.size).fold(0.0, f32::max);
            let t = parts.runs(b.spans(), size, r.numbers[from + k].map(|n| (n.0, n.1)));
            let _ = write!(lines, "<w:p><w:pPr>{props}</w:pPr>{t}</w:p>");
        }
        extra.push((
            id,
            tag,
            format!("{HEAD}<w:{tag} {NS} xmlns:r=\"{REL}\">{lines}</w:{tag}>"),
        ));
    }
    Ok(Written {
        bytes: finish(parts, &format!("{body}{last}"), extra)?,
        joined,
        running: !r.skip.is_empty(),
    })
}
fn text(parts: &mut Parts, b: &Block) -> String {
    let size = match b {
        Block::Heading { size, .. } | Block::Paragraph { size, .. } | Block::Item { size, .. } => *size,
        _ => 0.0,
    };
    parts.runs(b.spans(), size, None)
}
/// Ends the section before when the paper or the columns change. Tells whether it did.
#[allow(clippy::too_many_arguments)]
fn change(
    body: &mut String,
    open: &mut Option<Section>,
    s: Sheet,
    cols: &[(f32, f32)],
    new_page: bool,
    first: &mut bool,
    refs: &dyn Fn(bool) -> String,
    start: Option<i64>,
    title: bool,
) -> bool {
    if open.as_ref().is_some_and(|o| o.0 == s && o.1 == cols) {
        return false;
    }
    if let Some((s, c, next)) = open.take() {
        let extra = refs(*first);
        let sec = section(&s, &c, next, &extra, if *first { start } else { None }, *first && title);
        let _ = write!(body, "<w:p><w:pPr><w:spacing w:before=\"0\" w:after=\"0\" w:line=\"20\" w:lineRule=\"exact\"/>{sec}</w:pPr></w:p>");
        *first = false;
    }
    *open = Some((s, cols.to_vec(), new_page));
    new_page
}

/// One page of a document that keeps its look.
pub struct Fixed {
    pub width: f32,
    pub height: f32,
    /// Everything that is not text, if there is anything.
    pub backdrop: Option<Vec<u8>>,
    pub lines: Vec<Seg>,
}
/// Every line in a frame of its own, over a picture of the rest of the page.
pub fn fixed(pages: &[Fixed]) -> Result<Vec<u8>> {
    let mut parts = Parts::default();
    let mut body = String::new();
    for (i, p) in pages.iter().enumerate() {
        let s = Sheet {
            w: p.width,
            h: p.height,
            margin: [36.0; 4],
            header: 0.0,
            footer: 0.0,
        };
        let back = match &p.backdrop {
            Some(b) => {
                let m = Arc::new(Media {
                    data: b.clone(),
                    ext: "png",
                });
                parts.drawing(&m, p.width, p.height, true)
            }
            None => String::new(),
        };
        for l in &p.lines {
            let a = l.area;
            // Room for letters that are a little wider in another font.
            let _ = write!(
                body,
                "<w:p><w:pPr><w:framePr w:w=\"{}\" w:h=\"{}\" w:hRule=\"exact\" w:wrap=\"around\" w:vAnchor=\"page\" w:hAnchor=\"page\" w:x=\"{}\" w:y=\"{}\"/><w:spacing w:before=\"0\" w:after=\"0\" w:line=\"{}\" w:lineRule=\"exact\"/></w:pPr>{}</w:p>",
                twips(a.w * 1.08 + 4.0),
                twips(a.h),
                twips(a.x).max(1),
                twips(a.y).max(1),
                twips(a.h),
                parts.runs(&[crate::layout::line_span(l)], l.size, None)
            );
        }
        // The paragraph that carries the backdrop also ends the page.
        let end = if i + 1 < pages.len() {
            section(&s, &[], i > 0, "", None, false)
        } else {
            String::new()
        };
        let _ = write!(
            body,
            "<w:p><w:pPr><w:spacing w:before=\"0\" w:after=\"0\"/>{end}</w:pPr>{back}</w:p>"
        );
        if i + 1 == pages.len() {
            body += &section(&s, &[], i > 0, "", None, false);
        }
    }
    finish(parts, &body, vec![])
}

fn finish(p: Parts, body: &str, extra: Vec<(&str, &str, String)>) -> Result<Vec<u8>> {
    let doc = format!("{HEAD}<w:document {NS} xmlns:r=\"{REL}\" xmlns:wp=\"http://schemas.openxmlformats.org/drawingml/2006/wordprocessingDrawing\"><w:body>{body}</w:body></w:document>");
    let head = (1..=3).map(|l| format!("<w:style w:type=\"paragraph\" w:styleId=\"Heading{l}\"><w:name w:val=\"heading {l}\"/><w:basedOn w:val=\"Normal\"/><w:next w:val=\"Normal\"/><w:qFormat/><w:pPr><w:keepNext/><w:outlineLvl w:val=\"{}\"/></w:pPr></w:style>", l - 1)).collect::<String>();
    let styles = format!("{HEAD}<w:styles {NS}><w:style w:type=\"paragraph\" w:default=\"1\" w:styleId=\"Normal\"><w:name w:val=\"Normal\"/></w:style>{head}</w:styles>");
    let kinds: [(&str, [&str; 5]); 6] = [
        ("bullet", ["•", "◦", "▪", "•", "◦"]),
        ("decimal", ["%1.", "%2.", "%3.", "%4.", "%5."]),
        ("decimal", ["%1)", "%2)", "%3)", "%4)", "%5)"]),
        ("lowerLetter", ["%1)", "%2)", "%3)", "%4)", "%5)"]),
        ("lowerLetter", ["(%1)", "(%2)", "(%3)", "(%4)", "(%5)"]),
        ("decimal", ["(%1)", "(%2)", "(%3)", "(%4)", "(%5)"]),
    ];
    let mut numbering = format!("{HEAD}<w:numbering {NS}>");
    for (i, (f, t)) in kinds.iter().enumerate() {
        let _ = write!(
            numbering,
            "<w:abstractNum w:abstractNumId=\"{i}\"><w:multiLevelType w:val=\"hybridMultilevel\"/>"
        );
        for (l, t) in t.iter().enumerate() {
            let _ = write!(numbering, "<w:lvl w:ilvl=\"{l}\"><w:start w:val=\"1\"/><w:numFmt w:val=\"{f}\"/><w:lvlText w:val=\"{t}\"/><w:lvlJc w:val=\"left\"/><w:pPr><w:ind w:left=\"{}\" w:hanging=\"360\"/></w:pPr></w:lvl>", 720 + 360 * l);
        }
        numbering += "</w:abstractNum>";
    }
    numbering += "<w:num w:numId=\"1\"><w:abstractNumId w:val=\"0\"/></w:num>";
    for (i, ((kind, level, _), start)) in p.lists.iter().zip(&p.starts).enumerate() {
        let _ = write!(numbering, "<w:num w:numId=\"{}\"><w:abstractNumId w:val=\"{kind}\"/><w:lvlOverride w:ilvl=\"{level}\"><w:startOverride w:val=\"{start}\"/></w:lvlOverride></w:num>", i + 2);
    }
    numbering += "</w:numbering>";
    let images: Vec<(String, String)> = p
        .media
        .iter()
        .enumerate()
        .map(|(i, m)| (format!("img{i}"), format!("media/picture{}.{}", i + 1, m.ext)))
        .collect();
    let links: Vec<(String, String)> = p
        .links
        .iter()
        .enumerate()
        .map(|(i, l)| (format!("h{i}"), x(l)))
        .collect();
    let shared: Vec<(&str, &str, &str)> = images
        .iter()
        .map(|(a, b)| (a.as_str(), "image", b.as_str()))
        .chain(links.iter().map(|(a, b)| (a.as_str(), "hyperlink", b.as_str())))
        .collect();
    let mut r = vec![("s1", "styles", "styles.xml"), ("n1", "numbering", "numbering.xml")];
    let mut over = vec![
        ("/word/document.xml".to_string(), "wordprocessingml.document.main"),
        ("/word/styles.xml".into(), "wordprocessingml.styles"),
        ("/word/numbering.xml".into(), "wordprocessingml.numbering"),
    ];
    for (id, tag, _) in &extra {
        let (kind, file) = if *tag == "hdr" {
            ("header", "header1.xml")
        } else {
            ("footer", "footer1.xml")
        };
        r.push((id, kind, file));
        over.push((
            format!("/word/{file}"),
            if *tag == "hdr" {
                "wordprocessingml.header"
            } else {
                "wordprocessingml.footer"
            },
        ));
    }
    r.extend(shared.iter().copied());
    let mut all = vec![
        ("[Content_Types].xml".to_string(), types(&over).into_bytes()),
        (
            "_rels/.rels".into(),
            rels(&[("d1", "officeDocument", "word/document.xml")]).into_bytes(),
        ),
        ("word/document.xml".into(), doc.into_bytes()),
        ("word/styles.xml".into(), styles.into_bytes()),
        ("word/numbering.xml".into(), numbering.into_bytes()),
        ("word/_rels/document.xml.rels".into(), rels(&r).into_bytes()),
    ];
    for (_, tag, text) in extra {
        let file = if tag == "hdr" { "header1.xml" } else { "footer1.xml" };
        all.push((format!("word/{file}"), text.into_bytes()));
        all.push((format!("word/_rels/{file}.rels"), rels(&shared).into_bytes()));
    }
    for ((_, n), m) in images.iter().zip(p.media) {
        all.push((format!("word/{n}"), m.data.clone()));
    }
    package(&all)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::layout::Zone;

    #[test]
    fn text_from_the_right_keeps_its_direction() {
        let line = |t: &str, y: f32, align| Block::Paragraph {
            spans: vec![Span {
                text: t.into(),
                bold: true,
                ..Default::default()
            }],
            area: ff_core::Area {
                x: 60.0,
                y,
                w: 400.0,
                h: 14.0,
            },
            size: 12.0,
            form: Form {
                align,
                ..Default::default()
            },
        };
        let page = PageLayout {
            width: 595.0,
            height: 842.0,
            blocks: vec![
                line("مرحبا بكم.", 60.0, Align::Right),
                line("שלום לכם.", 100.0, Align::Left),
                line("Hello.", 140.0, Align::Right),
            ],
            zones: vec![Zone {
                columns: vec![(60.0, 535.0)],
                counts: vec![3],
            }],
            ..Default::default()
        };
        let b = flowing(&[page], &mut |_| unreachable!()).unwrap().bytes;
        let mut z = zip::ZipArchive::new(std::io::Cursor::new(b)).unwrap();
        let mut d = String::new();
        std::io::Read::read_to_string(&mut z.by_name("word/document.xml").unwrap(), &mut d).unwrap();
        let of = |t: &str| {
            let end = d.find(t).unwrap();
            &d[d[..end].rfind("<w:p>").unwrap()..end]
        };
        let (right, left, plain) = (of("مرحبا"), of("שלום"), of("Hello"));
        assert!(right.contains("<w:bidi/>") && right.contains("<w:bCs/>") && right.contains("<w:rtl/>"));
        assert!(!right.contains("<w:jc") && left.contains("<w:bidi/>") && left.contains("w:val=\"right\""));
        assert!(!plain.contains("bidi") && plain.contains("w:val=\"right\""));
    }
}
