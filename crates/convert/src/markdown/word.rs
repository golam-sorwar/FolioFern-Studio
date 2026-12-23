//! A document for word processors. The harmless page of `print` becomes real headings, lists, tables, links
//! and notes, so everything but drawings and formulas can be edited there.
use super::{
    figure,
    pages::Facts,
    print::{Job, Target},
    registry::{Drawing, Registry},
    Document,
};
use crate::{
    builtin::{
        css,
        html::{unbase64, Dom},
        ink::{Ink, Page},
    },
    markup::Beside,
    ooxml::{package, rels, types, x, HEAD, REL},
};
use ff_core::{FfError, MarkdownOptions, MdTemplate, Result, Warning};
use ff_pdf::Pdfium;
use std::{collections::HashMap, fmt::Write};

const W: &str = "xmlns:w=\"http://schemas.openxmlformats.org/wordprocessingml/2006/main\"";
const DRAW: &str = "http://schemas.openxmlformats.org/drawingml/2006";
/// Word processors refuse tables with more columns.
pub(super) const COLUMNS: usize = 63;
/// Dots per inch of the pictures for programs that can't show vectors.
const DPI: f32 = 200.0;
/// The longest side and the largest area of such a picture.
const SIDE: f64 = 6000.0;
const INLINE: [&str; 43] = [
    "a",
    "abbr",
    "b",
    "bdi",
    "bdo",
    "big",
    "br",
    "cite",
    "code",
    "data",
    "del",
    "dfn",
    "em",
    "font",
    "i",
    "img",
    "input",
    "ins",
    "kbd",
    "label",
    "mark",
    "q",
    "s",
    "samp",
    "small",
    "span",
    "strike",
    "strong",
    "sub",
    "sup",
    "time",
    "tt",
    "u",
    "var",
    "wbr",
    "x-note",
    "x-page",
    "x-pages",
    "x-ref",
    "x-s",
    "x-section",
    "x-tab",
    "",
];

/// Places in twentieths of a point, as the format counts them.
fn twips(pt: f64) -> i64 {
    (pt * 20.0).round() as i64
}
fn emu(pt: f64) -> i64 {
    (pt * 12_700.0).round() as i64
}
/// One property of a style attribute.
fn styled<'a>(style: &'a str, name: &str) -> Option<&'a str> {
    let all = style.split(';').filter_map(|d| d.split_once(':'));
    all.rev().find(|(k, _)| k.trim() == name).map(|(_, v)| v.trim())
}
fn colour(v: &str) -> Option<String> {
    let ([r, g, b], a) = css::colour(v)?;
    (a > 0.0).then(|| format!("{r:02X}{g:02X}{b:02X}"))
}
/// A length in points, or a share of the room.
fn length(v: &str, room: f64) -> Option<f64> {
    let e = v.find(|c: char| !(c.is_ascii_digit() || c == '.')).unwrap_or(v.len());
    let n: f64 = v[..e].parse().ok()?;
    let pt = match v[e..].trim() {
        "%" => n / 100.0 * room,
        "pt" => n,
        "cm" => n * 72.0 / 2.54,
        "mm" => n * 72.0 / 25.4,
        "in" => n * 72.0,
        "" | "px" => n * 0.75,
        _ => return None,
    };
    (pt > 0.0 && pt < 20_000.0).then_some(pt)
}

#[derive(Debug, Clone, Default, PartialEq)]
struct Look {
    bold: bool,
    italic: bool,
    strike: bool,
    under: bool,
    code: bool,
    small: bool,
    colour: Option<String>,
    back: Option<String>,
    /// `superscript` or `subscript`.
    raised: Option<&'static str>,
    /// What a link points to, as attributes of its element.
    link: Option<String>,
}
impl Look {
    fn xml(&self, back: bool) -> String {
        let mut s = String::new();
        let mut put = |on: bool, t: &str| s += if on { t } else { "" };
        put(self.link.is_some() && !self.code, "<w:rStyle w:val=\"Hyperlink\"/>");
        put(self.code, "<w:rStyle w:val=\"CodeChar\"/>");
        put(self.bold, "<w:b/><w:bCs/>");
        put(self.italic, "<w:i/><w:iCs/>");
        put(self.strike, "<w:strike/>");
        if let Some(c) = &self.colour {
            let _ = write!(s, "<w:color w:val=\"{c}\"/>");
        }
        s += if self.small {
            "<w:sz w:val=\"17\"/><w:szCs w:val=\"17\"/>"
        } else {
            ""
        };
        s += if self.under { "<w:u w:val=\"single\"/>" } else { "" };
        if let Some(b) = self.back.as_ref().filter(|_| back) {
            let _ = write!(s, "<w:shd w:val=\"clear\" w:color=\"auto\" w:fill=\"{b}\"/>");
        }
        if let Some(r) = self.raised {
            let _ = write!(s, "<w:vertAlign w:val=\"{r}\"/>");
        }
        s
    }
}
/// What holds for the paragraphs at one place.
#[derive(Debug, Clone, Default)]
struct Place {
    style: &'static str,
    left: i64,
    hang: i64,
    align: Option<&'static str>,
    /// Colour of a line on the left side.
    edge: Option<String>,
    keep: bool,
    tight: bool,
    rtl: bool,
    cell: bool,
    /// How many lists are around it.
    lists: usize,
    /// Tab stops, ready as attributes.
    tabs: String,
    /// Width of the text in points.
    room: f64,
    look: Look,
    /// Spaces and line ends are kept.
    kept: bool,
}
struct Media {
    data: Vec<u8>,
    ext: &'static str,
}
struct Word<'a> {
    dom: &'a Dom,
    /// The section being written, or a note.
    out: String,
    /// Runs of the paragraph that is still open.
    runs: String,
    /// Whether a space at the present end would be the first or the second one.
    spaced: bool,
    /// The link that the last run belongs to.
    last: Option<String>,
    /// Number and level for the first paragraph of an item.
    number: Option<(usize, usize)>,
    /// Kind, level and first number of each list.
    lists: Vec<(usize, usize, usize)>,
    /// Names for the next paragraph.
    marks: Vec<String>,
    names: &'a HashMap<String, usize>,
    marked: usize,
    links: Vec<String>,
    media: Vec<Media>,
    drawings: &'a [Drawn],
    pictures: usize,
    /// The next paragraph starts a page.
    fresh: bool,
    /// The last thing written was a line of code, of the block with this number.
    code: usize,
    justify: bool,
    back: bool,
    head: String,
    /// Levels the contents list, for the field that can renew them.
    levels: (u8, u8),
    narrow: usize,
    /// "footnote" or "endnote", as they are called in the file.
    notes: &'static str,
}
/// A drawing with its files among the media.
struct Drawn {
    w: f64,
    h: f64,
    drop: f64,
    alt: String,
    picture: usize,
    vector: Option<usize>,
}

impl Word<'_> {
    fn attr(&self, n: usize, k: &str) -> &str {
        css::Tree::attr(self.dom, n, k).unwrap_or("")
    }
    fn tag(&self, n: usize) -> &str {
        &self.dom.0[n].tag
    }
    fn is(&self, n: usize, class: &str) -> bool {
        self.attr(n, "class").split(' ').any(|c| c == class)
    }
    /// Blocks below each other, with loose words between them as paragraphs.
    fn flow(&mut self, list: &[usize], p: &Place) {
        for n in list {
            let node = &self.dom.0[*n];
            if node.tag.is_empty() || INLINE.contains(&node.tag.as_str()) {
                self.inline(*n, &p.look, p);
            } else {
                self.end(p);
                self.block(*n, p);
            }
        }
        self.end(p);
    }
    fn run(&mut self, body: &str, look: &Look, more: &str) {
        let r = format!("<w:r><w:rPr>{}{more}</w:rPr>{body}</w:r>", look.xml(self.back));
        const END: &str = "</w:hyperlink>";
        match &look.link {
            Some(l) if self.last.as_ref() == Some(l) && self.runs.ends_with(END) => {
                self.runs.truncate(self.runs.len() - END.len());
                self.runs += &r;
                self.runs += END;
            }
            Some(l) => {
                let _ = write!(self.runs, "<w:hyperlink {l}>{r}{END}");
            }
            None => self.runs += &r,
        }
        self.last = look.link.clone();
        self.spaced = false;
    }
    fn words(&mut self, t: &str, look: &Look) {
        // Runs in letters from the right say so, or their signs change places.
        let mut from = 0;
        let mut now = None;
        let cut = |me: &mut Self, a: usize, b: usize, back: bool| {
            if a < b {
                let body = format!("<w:t xml:space=\"preserve\">{}</w:t>", x(&t[a..b]));
                me.run(&body, look, if back { "<w:rtl/>" } else { "" });
            }
        };
        for (i, c) in t.char_indices() {
            if !c.is_alphabetic() {
                continue;
            }
            let back = matches!(c, '\u{590}'..='\u{8FF}' | '\u{FB1D}'..='\u{FEFC}');
            if now.is_some_and(|n| n != back) {
                cut(self, from, i, now == Some(true));
                from = i;
            }
            now = Some(back);
        }
        cut(self, from, t.len(), now == Some(true));
    }
    fn text(&mut self, t: &str, look: &Look, p: &Place) {
        if p.kept {
            let mut lines = t.split('\n');
            if let Some(l) = lines.next().filter(|l| !l.is_empty()) {
                self.words(l, look);
            }
            for l in lines {
                self.runs += "<w:r><w:br/></w:r>";
                if !l.is_empty() {
                    self.words(l, look);
                }
            }
            return;
        }
        let mut out = String::new();
        let mut spaced = self.spaced || self.runs.is_empty();
        for c in t.chars() {
            // The space that can't break is a letter here.
            if matches!(c, ' ' | '\t' | '\n' | '\r' | '\u{C}') {
                if !spaced {
                    out.push(' ');
                }
                spaced = true;
            } else {
                out.push(c);
                spaced = false;
            }
        }
        if !out.is_empty() {
            self.words(&out, look);
        }
        self.spaced = spaced;
    }
    fn field(&mut self, code: &str, shown: &str, look: &Look) {
        let part = |k: &str| format!("<w:fldChar w:fldCharType=\"{k}\"/>");
        // Its number is not known here, so the word processor is asked to find it.
        self.run("<w:fldChar w:fldCharType=\"begin\" w:dirty=\"true\"/>", look, "");
        self.run(
            &format!("<w:instrText xml:space=\"preserve\"> {code} </w:instrText>"),
            look,
            "",
        );
        self.run(&part("separate"), look, "");
        self.run(&format!("<w:t>{}</w:t>", x(shown)), look, "");
        self.run(&part("end"), look, "");
    }
    fn inline(&mut self, n: usize, look: &Look, p: &Place) {
        let dom = self.dom;
        let node = &dom.0[n];
        if node.tag.is_empty() {
            return self.text(&node.text, look, p);
        }
        self.mark(n);
        let mut l = look.clone();
        match node.tag.as_str() {
            "br" => return self.run("<w:br/>", look, ""),
            "img" => return self.image(n, p),
            "x-tab" => return self.run("<w:tab/>", look, ""),
            "x-s" => return self.words("\u{A0}", look),
            "x-note" => {
                let id = self.attr(n, "n").parse::<usize>().map_or(1, |i| i + 1);
                let foot = self.notes;
                let r = format!("<w:r><w:rPr><w:rStyle w:val=\"FootnoteReference\"/></w:rPr><w:{foot}Reference w:id=\"{id}\"/></w:r>");
                self.runs += &r;
                (self.last, self.spaced) = (None, false);
                return;
            }
            "x-ref" => {
                let to = self.attr(n, "to").to_owned();
                if let Some(d) = to.strip_prefix("draw ").and_then(|d| d.parse::<usize>().ok()) {
                    if let Some(d) = self.drawings.get(d) {
                        let r = self.placed(d.picture, d.vector, [d.w, d.h], &d.alt);
                        // A formula stands on the line, with its lower part below.
                        let low = format!("<w:position w:val=\"-{}\"/>", (d.drop * 2.0).round() as i64);
                        self.run(&r, look, if d.drop > 0.2 { &low } else { "" });
                    }
                } else if let Some(i) = self.names.get(&to).copied() {
                    self.field(&format!("PAGEREF _p{i} \\h"), "…", look);
                }
                return;
            }
            "wbr" | "input" | "x-page" | "x-pages" | "x-section" => return,
            "a" => {
                let to = self.attr(n, "href").to_owned();
                if let Some(a) = to.strip_prefix('#') {
                    l.link = self.names.get(a).map(|i| format!("w:anchor=\"_p{i}\" w:history=\"1\""));
                } else if !to.is_empty() {
                    let i = self.links.iter().position(|l| *l == to).unwrap_or_else(|| {
                        self.links.push(to);
                        self.links.len() - 1
                    });
                    l.link = Some(format!("r:id=\"h{i}\" w:history=\"1\""));
                }
            }
            "em" | "i" | "cite" | "var" | "dfn" => l.italic = true,
            "strong" | "b" => l.bold = true,
            "del" | "s" | "strike" => l.strike = true,
            "u" | "ins" => l.under = true,
            "mark" => l.back = Some("FFF3A3".into()),
            "code" | "kbd" | "samp" | "tt" => l.code = p.style != "Code",
            "sup" => l.raised = Some("superscript"),
            "sub" => l.raised = Some("subscript"),
            "small" => l.small = true,
            _ => {}
        }
        let style = self.attr(n, "style");
        let own = styled(style, "color").or(Some(self.attr(n, "color")).filter(|c| !c.is_empty()));
        l.colour = own.and_then(colour).or(l.colour);
        l.bold |= matches!(styled(style, "font-weight"), Some("bold" | "700" | "800" | "900"));
        l.italic |= styled(style, "font-style") == Some("italic");
        for k in &node.kids {
            self.inline(*k, &l, p);
        }
    }
    /// Remembers the name of a place for the paragraph that comes next.
    fn mark(&mut self, n: usize) {
        for k in ["id", "name"] {
            if let Some(i) = self.names.get(self.attr(n, k)).copied() {
                let name = format!("_p{i}");
                if !self.marks.contains(&name) {
                    self.marks.push(name);
                }
            }
        }
    }
    /// Ends the open paragraph, if there is one.
    fn end(&mut self, p: &Place) {
        if !self.runs.is_empty() {
            self.paragraph(p, "");
        }
        self.spaced = false;
    }
    fn paragraph(&mut self, p: &Place, more: &str) {
        let runs = std::mem::take(&mut self.runs);
        (self.last, self.spaced) = (None, false);
        let mut s = String::from("<w:p><w:pPr>");
        if !p.style.is_empty() {
            let _ = write!(s, "<w:pStyle w:val=\"{}\"/>", p.style);
        }
        s += if p.keep { "<w:keepNext/>" } else { "" };
        if std::mem::take(&mut self.fresh) && !p.cell {
            s += "<w:pageBreakBefore/>";
        }
        let number = self.number.take();
        if let Some((id, level)) = number {
            let _ = write!(
                s,
                "<w:numPr><w:ilvl w:val=\"{level}\"/><w:numId w:val=\"{id}\"/></w:numPr>"
            );
        }
        if let Some(c) = &p.edge {
            let _ = write!(
                s,
                "<w:pBdr><w:left w:val=\"single\" w:sz=\"18\" w:space=\"8\" w:color=\"{c}\"/></w:pBdr>"
            );
        }
        if !p.tabs.is_empty() {
            let _ = write!(s, "<w:tabs>{}</w:tabs>", p.tabs);
        }
        s += if p.rtl { "<w:bidi/>" } else { "" };
        if p.tight || p.cell {
            let _ = write!(
                s,
                "<w:spacing w:before=\"0\" w:after=\"{}\"/>",
                if p.cell { 0 } else { 40 }
            );
        }
        let hang = if number.is_some() && p.hang == 0 { 400 } else { p.hang };
        if p.left > 0 || hang > 0 {
            // Items hang to the left of their text.
            let side = if p.rtl { "right" } else { "left" };
            let _ = write!(s, "<w:ind w:{side}=\"{}\" w:hanging=\"{hang}\"/>", p.left);
        }
        // Left means the side where lines begin, also when that is the right one.
        let align = match (p.align, p.rtl) {
            (Some("left"), true) => Some("right"),
            (Some("right"), true) => Some("left"),
            (None, _) if self.justify && !p.cell && matches!(p.style, "" | "Quote") => Some("both"),
            (a, _) => a,
        };
        if let Some(a) = align {
            let _ = write!(s, "<w:jc w:val=\"{a}\"/>");
        }
        let _ = write!(s, "{more}</w:pPr>");
        for m in std::mem::take(&mut self.marks) {
            self.marked += 1;
            let _ = write!(
                s,
                "<w:bookmarkStart w:id=\"{0}\" w:name=\"{m}\"/><w:bookmarkEnd w:id=\"{0}\"/>",
                self.marked
            );
        }
        self.out += &s;
        self.out += &runs;
        self.out += "</w:p>";
        self.code = 0;
    }
    fn block(&mut self, n: usize, outer: &Place) {
        let dom = self.dom;
        let kids = &dom.0[n].kids;
        let tag = self.tag(n).to_owned();
        let style = self.attr(n, "style").to_owned();
        self.mark(n);
        let mut p = Place {
            keep: false,
            ..outer.clone()
        };
        if tag != "p" {
            p.hang = 0;
        }
        match self.attr(n, "dir") {
            "rtl" => p.rtl = true,
            "ltr" => p.rtl = false,
            _ => {}
        }
        let align = styled(&style, "text-align").unwrap_or(self.attr(n, "align"));
        p.align = match align {
            "center" => Some("center"),
            "right" | "end" => Some("right"),
            "left" | "start" => Some("left"),
            "justify" => Some("both"),
            _ if tag == "center" => Some("center"),
            _ => p.align,
        };
        match tag.as_str() {
            "script" | "style" | "title" | "head" | "template" | "colgroup" | "col" => {}
            "h1" | "h2" | "h3" | "h4" | "h5" | "h6" => {
                p.style = ["Heading1", "Heading2", "Heading3", "Heading4", "Heading5", "Heading6"]
                    [(tag.as_bytes()[1] - b'1') as usize];
                self.flow(kids, &p);
            }
            "p" => {
                for (class, style) in [
                    ("title", "Title"),
                    ("under", "Subtitle"),
                    ("caption", "Caption"),
                    ("part", "Caption"),
                    ("kept", "Caption"),
                    ("name", "AlertName"),
                    ("by", "CoverLine"),
                ] {
                    if self.is(n, class) {
                        p.style = style;
                    }
                }
                p.keep |= self.is(n, "part")
                    || self.is(n, "kept")
                    || self.is(n, "name")
                    || self.is(n, "caption") && self.leads(n);
                // Captions of tables begin where the table does; those of pictures stand in the middle.
                if ["part", "kept", "caption"].iter().any(|c| self.is(n, c)) {
                    p.align = Some("left");
                }
                if self.is(n, "name") {
                    p.look.colour = styled(&style, "color").and_then(colour);
                }
                if self.is(n, "drawing") {
                    p.align = Some("center");
                    p.keep = outer.style == "Figure" && self.follows(n);
                }
                if self.is(n, "numbered") {
                    let room = p.room;
                    p.tabs = format!(
                        "<w:tab w:val=\"center\" w:pos=\"{}\"/><w:tab w:val=\"right\" w:pos=\"{}\"/>",
                        twips(room / 2.0),
                        twips(room)
                    );
                }
                if p.style == "Figure" {
                    p.style = "";
                }
                self.flow(kids, &p);
            }
            "pre" => self.pre(n, &p),
            "blockquote" => {
                p.style = "Quote";
                p.left += 280;
                p.room -= 14.0;
                p.edge = Some("D0D7DE".into());
                self.flow(kids, &p);
            }
            "div" if self.is(n, "alert") => {
                p.left += 280;
                p.room -= 14.0;
                p.edge = styled(&style, "border-left-color").and_then(colour);
                self.flow(kids, &p);
            }
            "div" if self.is(n, "toc") => self.contents(kids, &p),
            "div" if style.contains("break-after:page") && kids.is_empty() => self.fresh = true,
            "ul" | "ol" | "menu" => self.list(n, &p),
            "dt" => {
                p.look.bold = true;
                p.keep = true;
                self.flow(kids, &p);
            }
            "dd" => {
                p.left += 400;
                p.room -= 20.0;
                self.flow(kids, &p);
            }
            "figure" => {
                p.align = p.align.or(Some("center"));
                p.style = "Figure";
                p.keep = self.follows_inside(n);
                self.flow(kids, &p);
            }
            "figcaption" => {
                p.style = "Caption";
                self.flow(kids, &p);
            }
            "summary" => {
                p.look.bold = true;
                self.flow(kids, &p);
            }
            "hr" => {
                p.style = "Rule";
                self.paragraph(&p, "");
            }
            "table" => self.table(n, &p),
            _ => self.flow(kids, &p),
        }
    }
    fn beside(&self, n: usize, step: isize) -> Option<usize> {
        let up = &self.dom.0[self.dom.0[n].parent?];
        let all: Vec<usize> = up.kids.iter().copied().filter(|k| !self.tag(*k).is_empty()).collect();
        let at = all.iter().position(|k| *k == n)?;
        all.get(at.checked_add_signed(step)?).copied()
    }
    /// Whether a caption stands above its table.
    fn leads(&self, n: usize) -> bool {
        self.beside(n, 1).is_some_and(|k| self.tag(k) == "table")
    }
    fn follows(&self, n: usize) -> bool {
        self.beside(n, 1).is_some_and(|k| self.tag(k) == "figcaption")
    }
    fn follows_inside(&self, n: usize) -> bool {
        self.dom.0[n].kids.iter().any(|k| self.tag(*k) == "figcaption")
    }
    fn pre(&mut self, n: usize, outer: &Place) {
        let dom = self.dom;
        // Two blocks after each other would become one.
        if self.code > 0 {
            self.gap();
        }
        let mut p = Place {
            style: "Code",
            kept: true,
            align: None,
            hang: 0,
            ..outer.clone()
        };
        let lines: Vec<usize> = dom.0[n].kids.iter().copied().filter(|k| self.is(*k, "l")).collect();
        if lines.is_empty() {
            for k in &dom.0[n].kids {
                self.inline(*k, &p.look, &p);
            }
            self.paragraph(&p, "");
        }
        // Lines with different indents would each get a box of their own, so all wrap at the same place.
        let deep = |k: &usize| {
            styled(self.attr(*k, "style"), "padding-left")?
                .strip_suffix("em")?
                .parse::<f64>()
                .ok()
        };
        let deep = twips(lines.iter().filter_map(deep).fold(f64::MAX, f64::min).min(8.0) * 9.0);
        (p.left, p.hang) = (outer.left + deep, deep);
        for k in lines {
            for c in &dom.0[k].kids {
                self.inline(*c, &p.look, &p);
            }
            self.paragraph(&p, "");
        }
        self.code = 1;
    }
    /// A small empty paragraph between things that would otherwise become one.
    fn gap(&mut self) {
        let p = Place {
            style: "Gap",
            ..Default::default()
        };
        let (fresh, number) = (std::mem::take(&mut self.fresh), self.number.take());
        let marks = std::mem::take(&mut self.marks);
        self.paragraph(&p, "");
        (self.fresh, self.number, self.marks) = (fresh, number, marks);
    }
    fn contents(&mut self, list: &[usize], p: &Place) {
        let dom = self.dom;
        let count = list.len();
        for (i, n) in list.iter().enumerate() {
            let left = styled(self.attr(*n, "style"), "padding-left").and_then(|v| length(v, 0.0));
            let p = Place {
                style: "Contents",
                left: twips(left.unwrap_or(0.0)),
                rtl: self.attr(*n, "dir") == "rtl",
                tabs: format!("<w:tab w:val=\"right\" w:leader=\"dot\" w:pos=\"{}\"/>", twips(p.room)),
                ..p.clone()
            };
            // As a field, the list can be renewed after the text was changed.
            if i == 0 {
                let (a, z) = self.levels;
                let _ = write!(self.runs, "<w:r><w:fldChar w:fldCharType=\"begin\"/></w:r><w:r><w:instrText xml:space=\"preserve\"> TOC \\o \"{a}-{z}\" \\h \\z \\u </w:instrText></w:r><w:r><w:fldChar w:fldCharType=\"separate\"/></w:r>");
            }
            for k in &dom.0[*n].kids {
                self.inline(*k, &Look::default(), &p);
            }
            if i + 1 == count {
                self.runs += "<w:r><w:fldChar w:fldCharType=\"end\"/></w:r>";
            }
            self.paragraph(&p, "");
        }
    }
    fn list(&mut self, n: usize, outer: &Place) {
        let dom = self.dom;
        let ordered = self.tag(n) == "ol";
        let tasks = self.is(n, "tasks");
        let level = outer.lists.min(8);
        let kind = match self.attr(n, "type") {
            _ if !ordered => 0,
            "a" => 2,
            "A" => 3,
            "i" => 4,
            "I" => 5,
            _ => 1,
        };
        let start = self.attr(n, "start").parse().unwrap_or(1);
        self.lists.push((kind, level, start));
        let id = self.lists.len();
        // The number of a list in a list stands beside the words of the outer one.
        let deep = if tasks { 260 } else { 400 };
        let p = Place {
            left: outer.left + deep,
            hang: deep,
            tight: self.is(n, "tight"),
            lists: outer.lists + 1,
            room: outer.room - deep as f64 / 20.0,
            style: if outer.style == "Quote" { "Quote" } else { "" },
            ..outer.clone()
        };
        for k in &dom.0[n].kids {
            if self.tag(*k) != "li" {
                self.flow(&[*k], &p);
                continue;
            }
            self.number = (!tasks).then_some((id, level));
            let first = std::mem::take(&mut self.runs);
            debug_assert!(first.is_empty());
            let inner = Place { hang: 0, ..p.clone() };
            // Only the first line of an item hangs, so its other paragraphs begin under its words.
            let list = &dom.0[*k].kids;
            let split = list
                .iter()
                .position(|c| !INLINE.contains(&self.tag(*c)))
                .map_or(list.len(), |i| if i == 0 { 1 } else { i });
            self.flow(&list[..split], &p);
            if self.number.is_some() {
                self.paragraph(&p, "");
            }
            self.flow(&list[split..], &inner);
        }
    }
    fn image(&mut self, n: usize, p: &Place) {
        let src = self.attr(n, "src");
        let Some((_, words)) = src.strip_prefix("data:image/").and_then(|s| s.split_once(";base64,")) else {
            return;
        };
        let b = unbase64(words);
        let Some((data, ext, w, h)) = picture(b) else { return };
        let (style, alt) = (self.attr(n, "style").to_owned(), self.attr(n, "alt").to_owned());
        let wish = |k: &str| {
            styled(&style, k)
                .or(Some(self.attr(n, k)).filter(|v| !v.is_empty()))
                .and_then(|v| length(v, p.room))
        };
        let (pw, ph) = (w as f64 * 0.75, h as f64 * 0.75);
        let (mut w, mut h) = match (wish("width"), wish("height")) {
            (Some(w), Some(h)) => (w, h),
            (Some(w), None) => (w, w * ph / pw),
            (None, Some(h)) => (h * pw / ph, h),
            _ => (pw, ph),
        };
        let k = (p.room.max(20.0) / w).min(600.0 / h).min(1.0);
        (w, h) = (w * k, h * k);
        let i = self.media.iter().position(|m| m.data == data).unwrap_or_else(|| {
            self.media.push(Media { data, ext });
            self.media.len() - 1
        });
        let r = self.placed(i, None, [w, h], &alt);
        self.run(&r, &p.look.clone(), "");
    }
    fn placed(&mut self, picture: usize, vector: Option<usize>, [w, h]: [f64; 2], alt: &str) -> String {
        self.pictures += 1;
        let (i, w, h) = (self.pictures, emu(w), emu(h));
        // Newer programs show the vectors, older ones the picture.
        let vector = vector.map_or(String::new(), |v| format!("<a:extLst><a:ext uri=\"{{96DAC541-7B7A-43D3-8B79-37D633B846F1}}\"><asvg:svgBlip xmlns:asvg=\"http://schemas.microsoft.com/office/drawing/2016/SVG/main\" r:embed=\"m{v}\"/></a:ext></a:extLst>"));
        format!("<w:drawing><wp:inline distT=\"0\" distB=\"0\" distL=\"0\" distR=\"0\"><wp:extent cx=\"{w}\" cy=\"{h}\"/><wp:docPr id=\"{i}\" name=\"Picture {i}\" descr=\"{}\"/><a:graphic xmlns:a=\"{DRAW}/main\"><a:graphicData uri=\"{DRAW}/picture\"><pic:pic xmlns:pic=\"{DRAW}/picture\"><pic:nvPicPr><pic:cNvPr id=\"{i}\" name=\"Picture {i}\"/><pic:cNvPicPr/></pic:nvPicPr><pic:blipFill><a:blip r:embed=\"m{picture}\">{vector}</a:blip><a:stretch><a:fillRect/></a:stretch></pic:blipFill><pic:spPr><a:xfrm><a:off x=\"0\" y=\"0\"/><a:ext cx=\"{w}\" cy=\"{h}\"/></a:xfrm><a:prstGeom prst=\"rect\"><a:avLst/></a:prstGeom></pic:spPr></pic:pic></a:graphicData></a:graphic></wp:inline></w:drawing>", x(alt).replace(['\n', '\r'], " "))
    }
    fn table(&mut self, n: usize, outer: &Place) {
        let dom = self.dom;
        let mut rows: Vec<(usize, bool)> = vec![];
        let mut widths: Vec<f64> = vec![];
        for k in &dom.0[n].kids {
            match self.tag(*k) {
                "caption" => {
                    let p = Place {
                        style: "Caption",
                        keep: true,
                        ..outer.clone()
                    };
                    self.flow(&dom.0[*k].kids, &p);
                }
                "col" => widths.extend(styled(self.attr(*k, "style"), "width").and_then(|w| length(w, outer.room))),
                "tr" => rows.push((*k, false)),
                "thead" | "tbody" | "tfoot" => {
                    let head = self.tag(*k) == "thead";
                    let list = dom.0[*k].kids.iter().filter(|r| dom.0[**r].tag == "tr");
                    rows.extend(list.map(|r| (*r, head)));
                }
                _ => {}
            }
        }
        // Where each cell stands: its element, columns, rows that are left, and whether it starts here.
        struct Cell {
            at: Option<usize>,
            across: usize,
            merged: Option<bool>,
        }
        let mut open: Vec<usize> = vec![];
        let mut spans: Vec<usize> = vec![];
        let mut grid: Vec<Vec<Cell>> = vec![];
        let mut most = 0;
        for (r, _) in &rows {
            let mut line = vec![];
            let mut c = 0;
            let cells = dom.0[*r]
                .kids
                .iter()
                .copied()
                .filter(|k| matches!(self.tag(*k), "td" | "th"));
            let mut cells = cells.peekable();
            while cells.peek().is_some() || c < open.len() {
                if open.get(c).is_some_and(|o| *o > 0) {
                    let across = spans[c].max(1);
                    (c..(c + across).min(open.len())).for_each(|i| open[i] -= 1);
                    line.push(Cell {
                        at: None,
                        across,
                        merged: Some(false),
                    });
                    c += across;
                    continue;
                }
                let Some(k) = cells.next() else {
                    if open[c..].iter().all(|o| *o == 0) {
                        break;
                    }
                    line.push(Cell {
                        at: None,
                        across: 1,
                        merged: None,
                    });
                    c += 1;
                    continue;
                };
                let count = |a: &str| self.attr(k, a).trim().parse::<usize>().unwrap_or(1).clamp(1, 1000);
                let (mut across, down) = (count("colspan"), count("rowspan"));
                if open.len() < c + across {
                    open.resize(c + across, 0);
                    spans.resize(c + across, 0);
                }
                // Cells never lie on others.
                across = (1..across).find(|i| open[c + i] > 0).unwrap_or(across);
                for i in c..c + across {
                    open[i] = down - 1;
                    spans[i] = if i == c { across } else { 1 };
                }
                line.push(Cell {
                    at: Some(k),
                    across,
                    merged: (down > 1).then_some(true),
                });
                c += across;
            }
            most = most.max(c);
            grid.push(line);
        }
        if most == 0 {
            return;
        }
        if most > COLUMNS {
            // The words stay, one row after the other.
            self.narrow += 1;
            for (r, _) in &rows {
                for k in &dom.0[*r].kids {
                    self.inline(*k, &outer.look, outer);
                    self.runs += "<w:r><w:tab/></w:r>";
                }
                self.paragraph(outer, "");
            }
            return;
        }
        if self.fresh || self.number.is_some() {
            // A table can neither start a page nor have the number of an item.
            let p = Place {
                style: if self.number.is_some() { "" } else { "Gap" },
                left: outer.left,
                hang: outer.hang,
                ..Default::default()
            };
            self.paragraph(&p, "");
        }
        if widths.len() != most {
            widths = vec![(outer.room / most as f64).min(140.0); most];
        }
        let k = (outer.room / widths.iter().sum::<f64>()).min(1.0);
        widths.iter_mut().for_each(|w| *w *= k);
        let back = self.attr(n, "dir") == "rtl";
        let small = styled(self.attr(n, "style"), "font-size").and_then(|s| s.strip_suffix("em")?.parse::<f64>().ok());
        let mut s = format!(
            "<w:tbl><w:tblPr><w:tblStyle w:val=\"Lines\"/>{}<w:tblW w:w=\"{}\" w:type=\"dxa\"/>{}<w:tblLayout w:type=\"fixed\"/><w:tblLook w:val=\"0420\" w:firstRow=\"1\" w:lastRow=\"0\" w:firstColumn=\"0\" w:lastColumn=\"0\" w:noHBand=\"0\" w:noVBand=\"1\"/></w:tblPr><w:tblGrid>",
            if back { "<w:bidiVisual/>" } else { "" },
            twips(widths.iter().sum()),
            if outer.left > 0 { format!("<w:tblInd w:w=\"{}\" w:type=\"dxa\"/>", outer.left) } else { String::new() }
        );
        widths.iter().for_each(|w| {
            let _ = write!(s, "<w:gridCol w:w=\"{}\"/>", twips(*w));
        });
        s += "</w:tblGrid>";
        // What was written before is put aside, because cells are written like pages.
        let before = std::mem::take(&mut self.out);
        let mut heads = true;
        for ((r, head), line) in rows.iter().zip(grid) {
            let all = line.iter().filter_map(|c| c.at).all(|k| self.tag(k) == "th");
            heads &= *head || all && line.iter().any(|c| c.at.is_some());
            let _ = write!(
                s,
                "<w:tr>{}",
                if heads { "<w:trPr><w:tblHeader/></w:trPr>" } else { "" }
            );
            let mut at = 0;
            let mut cells = line;
            let width: usize = cells.iter().map(|c| c.across).sum();
            if width < most {
                cells.push(Cell {
                    at: None,
                    across: most - width,
                    merged: None,
                });
            }
            let shade = styled(self.attr(*r, "style"), "background-color").and_then(colour);
            for c in cells {
                let w: f64 = widths[at.min(most)..(at + c.across).min(most)].iter().sum();
                at += c.across;
                let _ = write!(s, "<w:tc><w:tcPr><w:tcW w:w=\"{}\" w:type=\"dxa\"/>", twips(w));
                if c.across > 1 {
                    let _ = write!(s, "<w:gridSpan w:val=\"{}\"/>", c.across);
                }
                s += match c.merged {
                    Some(true) => "<w:vMerge w:val=\"restart\"/>",
                    Some(false) => "<w:vMerge/>",
                    None => "",
                };
                let th = c.at.is_some_and(|k| self.tag(k) == "th");
                let own = c.at.and_then(|k| {
                    let s = self.attr(k, "style");
                    let v = styled(s, "background-color").or(styled(s, "background"));
                    v.or(Some(self.attr(k, "bgcolor")).filter(|b| !b.is_empty()))
                        .and_then(colour)
                });
                let fill = own
                    .or(shade.clone())
                    .or(th.then(|| self.head.clone()))
                    .filter(|_| self.back);
                if let Some(f) = fill {
                    let _ = write!(s, "<w:shd w:val=\"clear\" w:color=\"auto\" w:fill=\"{f}\"/>");
                }
                s += "</w:tcPr>";
                let mut p = Place {
                    cell: true,
                    room: (w - 11.0).max(20.0),
                    look: outer.look.clone(),
                    rtl: outer.rtl,
                    ..Default::default()
                };
                p.look.bold |= th;
                p.look.small |= small.is_some_and(|s| s < 0.9);
                if let Some(k) = c.at {
                    match self.attr(k, "dir") {
                        "rtl" => p.rtl = true,
                        "ltr" => p.rtl = false,
                        _ => {}
                    }
                    let a = styled(self.attr(k, "style"), "text-align").unwrap_or(self.attr(k, "align"));
                    p.align = match a {
                        "center" => Some("center"),
                        "right" => Some("right"),
                        "left" => Some("left"),
                        _ => None,
                    };
                    self.mark(k);
                    self.flow(&dom.0[k].kids, &p);
                }
                // A cell ends with a paragraph.
                if self.out.is_empty() {
                    self.paragraph(&p, "");
                }
                s += &std::mem::take(&mut self.out);
                s += "</w:tc>";
            }
            s += "</w:tr>";
        }
        self.out = before;
        self.out += &s;
        self.out += "</w:tbl>";
        self.code = 0;
        // Two tables without anything between them would become one.
        self.gap();
    }
}

/// Pictures as every word processor reads them, with their size in dots.
fn picture(b: Vec<u8>) -> Option<(Vec<u8>, &'static str, u32, u32)> {
    let r = image::ImageReader::new(std::io::Cursor::new(&b))
        .with_guessed_format()
        .ok()?;
    let kind = r.format()?;
    let (w, h) = r.into_dimensions().ok()?;
    if w == 0 || h == 0 || w as u64 * h as u64 > 400_000_000 {
        return None;
    }
    let ext = match kind {
        image::ImageFormat::Png => "png",
        image::ImageFormat::Jpeg => "jpeg",
        _ => {
            let mut c = std::io::Cursor::new(vec![]);
            image::load_from_memory(&b)
                .ok()?
                .write_to(&mut c, image::ImageFormat::Png)
                .ok()?;
            return Some((c.into_inner(), "png", w, h));
        }
    };
    Some((b, ext, w, h))
}
/// Vectors and pictures of all drawings. One document holds them all while they are drawn.
fn drawn(all: Vec<Drawing>, ink: Ink) -> Result<(Vec<Drawn>, Vec<Media>)> {
    if all.is_empty() {
        return Ok((vec![], vec![]));
    }
    let (mut out, mut media, mut pages) = (vec![], vec![], vec![]);
    for d in all {
        let vector = figure::svg(&d, &ink).ok().map(|s| {
            media.push(Media {
                data: s.into_bytes(),
                ext: "svg",
            });
            media.len() - 1
        });
        out.push(Drawn {
            w: d.w,
            h: d.h,
            drop: d.drop,
            alt: d.alt,
            picture: 0,
            vector,
        });
        pages.push(Page {
            w: d.w.max(1.0),
            h: d.h.max(1.0),
            ops: d.ops,
        });
    }
    let pdf = ink.finish(pages)?.0.save()?;
    let v = Pdfium::get()?.open(pdf, None)?;
    for (i, d) in out.iter_mut().enumerate() {
        let dpi = DPI.min((SIDE * 72.0 / d.w.max(d.h).max(1.0)) as f32);
        let mut c = std::io::Cursor::new(vec![]);
        image::DynamicImage::ImageRgba8(v.render(i, dpi)?)
            .into_rgb8()
            .write_to(&mut c, image::ImageFormat::Png)
            .map_err(|_| FfError::damaged("drawing"))?;
        d.picture = media.len();
        media.push(Media {
            data: c.into_inner(),
            ext: "png",
        });
    }
    Ok((out, media))
}

fn styles(o: &MarkdownOptions, f: &Facts) -> String {
    let d = &o.design;
    let font = match (d.font.trim(), d.template) {
        ("", MdTemplate::Academic) => "Times New Roman",
        ("", _) => "Arial",
        (n, _) => n,
    };
    let font = x(font);
    let size = (o.size as f64).clamp(6.0, 32.0);
    let half = |k: f64| (size * k * 2.0).round() as i64;
    let line = if d.leading > 0.0 { d.leading as f64 } else { 1.15 };
    let lang = if f.language.is_empty() {
        String::new()
    } else {
        format!("<w:lang w:val=\"{}\"/>", x(&f.language))
    };
    let mut s = format!("{HEAD}<w:styles {W}><w:docDefaults><w:rPrDefault><w:rPr><w:rFonts w:ascii=\"{font}\" w:hAnsi=\"{font}\" w:cs=\"{font}\"/><w:sz w:val=\"{0}\"/><w:szCs w:val=\"{0}\"/>{lang}</w:rPr></w:rPrDefault><w:pPrDefault><w:pPr><w:spacing w:after=\"140\" w:line=\"{1}\" w:lineRule=\"auto\"/></w:pPr></w:pPrDefault></w:docDefaults><w:style w:type=\"paragraph\" w:default=\"1\" w:styleId=\"Normal\"><w:name w:val=\"Normal\"/><w:qFormat/></w:style><w:style w:type=\"character\" w:default=\"1\" w:styleId=\"Plain\"><w:name w:val=\"Default Paragraph Font\"/></w:style>", half(1.0), (line * 240.0).round() as i64);
    let tone = match d.template {
        MdTemplate::Report => "<w:color w:val=\"1F3A5F\"/>",
        _ => "",
    };
    let bold = if d.template == MdTemplate::Minimal {
        ""
    } else {
        "<w:b/><w:bCs/>"
    };
    for (l, k) in [1.75, 1.4, 1.18, 1.05, 1.0, 0.95].into_iter().enumerate() {
        let centre = if l == 0 && d.template == MdTemplate::Academic {
            "<w:jc w:val=\"center\"/>"
        } else {
            ""
        };
        let page = if l < d.new_page as usize {
            "<w:pageBreakBefore/>"
        } else {
            ""
        };
        let _ = write!(s, "<w:style w:type=\"paragraph\" w:styleId=\"Heading{0}\"><w:name w:val=\"heading {0}\"/><w:basedOn w:val=\"Normal\"/><w:next w:val=\"Normal\"/><w:qFormat/><w:pPr><w:keepNext/><w:keepLines/>{page}<w:spacing w:before=\"{1}\" w:after=\"100\"/>{centre}<w:outlineLvl w:val=\"{l}\"/></w:pPr><w:rPr>{bold}{tone}<w:sz w:val=\"{2}\"/><w:szCs w:val=\"{2}\"/></w:rPr></w:style>", l + 1, half(k).max(8) * 9, half(k));
    }
    let shade = |c: &str| {
        if d.backgrounds {
            format!("<w:shd w:val=\"clear\" w:color=\"auto\" w:fill=\"{c}\"/>")
        } else {
            String::new()
        }
    };
    let side = |s: &str| format!("<w:{s} w:val=\"single\" w:sz=\"4\" w:space=\"4\" w:color=\"D0D7DE\"/>");
    let code = "<w:rFonts w:ascii=\"Courier New\" w:hAnsi=\"Courier New\" w:cs=\"Courier New\"/>";
    let mut put = |id: &str, name: &str, p: &str, r: &str| {
        let _ = write!(s, "<w:style w:type=\"paragraph\" w:styleId=\"{id}\"><w:name w:val=\"{name}\"/><w:basedOn w:val=\"Normal\"/><w:qFormat/><w:pPr>{p}</w:pPr><w:rPr>{r}</w:rPr></w:style>");
    };
    let sized = |k: f64| format!("<w:sz w:val=\"{0}\"/><w:szCs w:val=\"{0}\"/>", half(k));
    put(
        "Title",
        "Title",
        "<w:jc w:val=\"center\"/>",
        &format!("<w:b/><w:bCs/>{tone}{}", sized(2.5)),
    );
    put(
        "Subtitle",
        "Subtitle",
        "<w:spacing w:after=\"480\"/><w:jc w:val=\"center\"/>",
        &format!("<w:color w:val=\"59636E\"/>{}", sized(1.3)),
    );
    put("CoverLine", "Cover Line", "<w:jc w:val=\"center\"/>", "");
    put(
        "Caption",
        "caption",
        "<w:spacing w:before=\"60\" w:after=\"140\"/><w:jc w:val=\"center\"/>",
        &format!("<w:color w:val=\"59636E\"/>{}", sized(0.9)),
    );
    put("Quote", "Quote", "", "<w:color w:val=\"59636E\"/>");
    put(
        "AlertName",
        "Alert Name",
        "<w:keepNext/><w:spacing w:after=\"60\"/>",
        "<w:b/><w:bCs/>",
    );
    put("Contents", "Contents", "<w:spacing w:after=\"40\"/>", "");
    put(
        "Rule",
        "Rule",
        "<w:pBdr><w:bottom w:val=\"single\" w:sz=\"10\" w:space=\"1\" w:color=\"D0D7DE\"/></w:pBdr>",
        "",
    );
    put(
        "Gap",
        "Gap",
        "<w:spacing w:before=\"0\" w:after=\"0\" w:line=\"160\" w:lineRule=\"exact\"/>",
        "<w:sz w:val=\"8\"/><w:szCs w:val=\"8\"/>",
    );
    put("Code", "Code", &format!("<w:pBdr>{}{}{}{}</w:pBdr>{}<w:suppressAutoHyphens/><w:spacing w:after=\"0\" w:line=\"250\" w:lineRule=\"auto\"/>", side("top"), side("left"), side("bottom"), side("right"), shade("F6F8FA")), &format!("{code}<w:noProof/><w:sz w:val=\"{0}\"/><w:szCs w:val=\"{0}\"/>", half(0.82)));
    put(
        "FootnoteText",
        "footnote text",
        "<w:spacing w:after=\"40\" w:line=\"240\" w:lineRule=\"auto\"/>",
        &sized(0.82),
    );
    put(
        "Header",
        "header",
        "",
        &format!("<w:color w:val=\"59636E\"/>{}", sized(0.8)),
    );
    put(
        "Footer",
        "footer",
        "",
        &format!("<w:color w:val=\"59636E\"/>{}", sized(0.8)),
    );
    let link = if d.template == MdTemplate::Academic {
        ""
    } else {
        "<w:color w:val=\"0969DA\"/>"
    };
    let _ = write!(s, "<w:style w:type=\"character\" w:styleId=\"CodeChar\"><w:name w:val=\"Code Char\"/><w:qFormat/><w:rPr>{code}<w:noProof/><w:sz w:val=\"{0}\"/><w:szCs w:val=\"{0}\"/>{1}</w:rPr></w:style><w:style w:type=\"character\" w:styleId=\"Hyperlink\"><w:name w:val=\"Hyperlink\"/><w:rPr>{link}<w:u w:val=\"single\"/></w:rPr></w:style><w:style w:type=\"character\" w:styleId=\"FootnoteReference\"><w:name w:val=\"footnote reference\"/><w:rPr><w:vertAlign w:val=\"superscript\"/></w:rPr></w:style>", half(0.9), shade("EFF1F3"));
    let open = matches!(d.template, MdTemplate::Academic | MdTemplate::Minimal);
    let all: String = ["top", "left", "bottom", "right", "insideH", "insideV"]
        .into_iter()
        .filter(|k| !open || matches!(*k, "top" | "bottom" | "insideH"))
        .map(|k| format!("<w:{k} w:val=\"single\" w:sz=\"4\" w:space=\"0\" w:color=\"D0D7DE\"/>"))
        .collect();
    let _ = write!(s, "<w:style w:type=\"table\" w:styleId=\"Lines\"><w:name w:val=\"Lines\"/><w:tblPr><w:tblBorders>{all}</w:tblBorders><w:tblCellMar><w:top w:w=\"50\" w:type=\"dxa\"/><w:left w:w=\"110\" w:type=\"dxa\"/><w:bottom w:w=\"50\" w:type=\"dxa\"/><w:right w:w=\"110\" w:type=\"dxa\"/></w:tblCellMar></w:tblPr></w:style></w:styles>");
    s
}
fn numbering(lists: &[(usize, usize, usize)]) -> String {
    let kinds = [
        "bullet",
        "decimal",
        "lowerLetter",
        "upperLetter",
        "lowerRoman",
        "upperRoman",
    ];
    let mut s = format!("{HEAD}<w:numbering {W}>");
    for (i, k) in kinds.iter().enumerate() {
        let _ = write!(
            s,
            "<w:abstractNum w:abstractNumId=\"{i}\"><w:multiLevelType w:val=\"hybridMultilevel\"/>"
        );
        for l in 0..9 {
            let t = match *k {
                "bullet" => ["•", "◦", "▪"][l % 3].to_owned(),
                _ => format!("%{}.", l + 1),
            };
            let _ = write!(s, "<w:lvl w:ilvl=\"{l}\"><w:start w:val=\"1\"/><w:numFmt w:val=\"{k}\"/><w:lvlText w:val=\"{t}\"/><w:lvlJc w:val=\"left\"/><w:pPr><w:ind w:left=\"{}\" w:hanging=\"400\"/></w:pPr></w:lvl>", 400 * (l + 1));
        }
        s += "</w:abstractNum>";
    }
    for (i, (kind, level, start)) in lists.iter().enumerate() {
        let _ = write!(s, "<w:num w:numId=\"{}\"><w:abstractNumId w:val=\"{kind}\"/><w:lvlOverride w:ilvl=\"{level}\"><w:startOverride w:val=\"{start}\"/></w:lvlOverride></w:num>", i + 1);
    }
    s + "</w:numbering>"
}
/// A header or footer from the same words as on printed pages.
fn strip(tag: &str, style: &str, text: &str, f: &Facts, room: f64, level: u8) -> String {
    let field = |code: &str, now: &str| {
        format!("</w:t></w:r><w:r><w:fldChar w:fldCharType=\"begin\"/></w:r><w:r><w:instrText xml:space=\"preserve\"> {code} </w:instrText></w:r><w:r><w:fldChar w:fldCharType=\"separate\"/></w:r><w:r><w:t>{now}</w:t></w:r><w:r><w:fldChar w:fldCharType=\"end\"/></w:r><w:r><w:t xml:space=\"preserve\">")
    };
    let part = |t: &str| {
        let mut t = x(t.trim());
        for (k, v) in [
            ("{title}", x(&f.title)),
            ("{author}", x(&f.author)),
            ("{date}", x(&f.date)),
            ("{pages}", field("NUMPAGES", "1")),
            ("{page}", field("PAGE", "1")),
            ("{section}", field(&format!("STYLEREF {level}"), "")),
        ] {
            t = t.replace(k, &v);
        }
        format!("<w:r><w:t xml:space=\"preserve\">{t}</w:t></w:r>")
    };
    let parts: Vec<String> = text.splitn(3, '|').map(part).collect();
    format!(
        "{HEAD}<w:{tag} {W} xmlns:r=\"{REL}\"><w:p><w:pPr><w:pStyle w:val=\"{style}\"/><w:tabs><w:tab w:val=\"center\" w:pos=\"{}\"/><w:tab w:val=\"right\" w:pos=\"{}\"/></w:tabs></w:pPr>{}</w:p></w:{tag}>",
        twips(room / 2.0),
        twips(room),
        parts.join("<w:r><w:tab/></w:r>")
    )
}

/// Writes the document. `paper` holds width, height and margin in points.
pub fn to_docx(
    doc: &Document,
    paper: [f64; 3],
    options: &MarkdownOptions,
    beside: &mut Beside,
    registry: &Registry,
) -> Result<(Vec<u8>, Vec<Warning>)> {
    let job = Job {
        doc,
        paper,
        options,
        registry,
    };
    let sheets_of_style: Vec<String> = beside
        .files
        .iter()
        .map(|f| f.0.clone())
        .filter(|n| n.to_ascii_lowercase().ends_with(".css"))
        .collect();
    let mut ink = Ink::new();
    let mut wr = job.writer(Target::Word, &mut ink, beside)?;
    wr.whole();
    wr.leaf(None);
    if let Some(e) = wr.failed {
        return Err(e);
    }
    let mut told = wr.warnings();
    let (sheets, notes) = (std::mem::take(&mut wr.sheets), std::mem::take(&mut wr.notes));
    let (all, facts, sheet) = (std::mem::take(&mut wr.drawings), wr.facts.clone(), wr.paper);
    if sheets.iter().all(|s| s.2) {
        return Err(FfError::invalid("the document is empty"));
    }
    told.retain(|w| w.code != "md-style-ignored");
    if !sheets_of_style.is_empty() {
        told.push(Warning::new("md-style-ignored", sheets_of_style.join(", ")));
    }
    let (drawings, mut media) = drawn(all, ink)?;
    let d = &options.design;
    let read = |s: &String| Dom::read(s);
    let pages = sheets.iter().map(|s| read(&s.0)).collect::<Result<Vec<_>>>()?;
    let notes = notes.iter().map(read).collect::<Result<Vec<_>>>()?;
    // Names of places keep to letters and digits, so each gets a number.
    let mut names: HashMap<String, usize> = HashMap::new();
    for p in pages.iter().chain(&notes) {
        for n in 0..p.0.len() {
            for k in ["id", "name"] {
                if let Some(v) = css::Tree::attr(p, n, k).filter(|v| !v.is_empty()) {
                    let next = names.len();
                    names.entry(v.to_owned()).or_insert(next);
                }
            }
        }
    }
    let single = doc.headings().iter().filter(|h| h.1 == 1).count() == 1;
    let least = if single { 2 } else { 1 };
    let empty = Dom(vec![Default::default()]);
    let mut w = Word {
        dom: &empty,
        out: String::new(),
        runs: String::new(),
        spaced: false,
        last: None,
        number: None,
        lists: vec![],
        marks: vec![],
        names: &names,
        marked: 0,
        links: vec![],
        media: std::mem::take(&mut media),
        drawings: &drawings,
        pictures: 0,
        fresh: false,
        code: 0,
        justify: d.justify,
        back: d.backgrounds,
        head: if d.template == MdTemplate::Report {
            "E4EBF3".into()
        } else {
            "F6F8FA".into()
        },
        levels: (least, (least + d.depth.clamp(1, 6) - 1).min(9)),
        narrow: 0,
        notes: if options.design.notes_last {
            "endnote"
        } else {
            "footnote"
        },
    };
    let mut body = String::new();
    let mut strips: Vec<(String, String)> = vec![];
    let cover = sheets[0].2;
    let count = pages.len();
    for (i, (page, (_, lies, front))) in pages.iter().zip(&sheets).enumerate() {
        w.dom = page;
        // A break right before a new section would leave an empty page.
        (w.fresh, w.code) = (false, 0);
        let [room, _] = sheet.room(*lies);
        let p = Place {
            room,
            ..Default::default()
        };
        w.flow(&page.0[0].kids, &p);
        let s = sheet.section(*lies);
        let mut set = String::new();
        if !front {
            for (tag, kind, style, text) in [
                ("hdr", "header", "Header", &d.header),
                ("ftr", "footer", "Footer", &d.footer),
            ] {
                if !text.trim().is_empty() {
                    let part = strip(tag, style, text, &facts, room, least);
                    let n = strips.iter().position(|s| s.1 == part).unwrap_or_else(|| {
                        strips.push((kind.into(), part));
                        strips.len() - 1
                    });
                    let _ = write!(set, "<w:{kind}Reference w:type=\"default\" r:id=\"s{n}\"/>");
                }
            }
        }
        let [top, right, bottom, left] = s.margin.map(twips);
        let side = if s.w > s.h { " w:orient=\"landscape\"" } else { "" };
        let _ = write!(set, "<w:type w:val=\"nextPage\"/><w:pgSz w:w=\"{}\" w:h=\"{}\"{side}/><w:pgMar w:top=\"{top}\" w:right=\"{right}\" w:bottom=\"{bottom}\" w:left=\"{left}\" w:header=\"{}\" w:footer=\"{}\" w:gutter=\"0\"/>", twips(s.w), twips(s.h), twips(s.header), twips(s.footer));
        if *front {
            set += "<w:vAlign w:val=\"center\"/>";
        } else if d.plain_first && !cover && i == 0 {
            set += "<w:titlePg/>";
        }
        let set = format!("<w:sectPr>{set}</w:sectPr>");
        body += &std::mem::take(&mut w.out);
        if i + 1 < count {
            // The end of a section is part of its last paragraph.
            match body.strip_suffix("</w:p>").and_then(|b| b.rfind("<w:p><w:pPr>")) {
                Some(at) => {
                    let end = body[at..].find("</w:pPr>").map(|e| at + e);
                    match end {
                        Some(e) => body.insert_str(e, &set),
                        None => body += &format!("<w:p><w:pPr>{set}</w:pPr></w:p>"),
                    }
                }
                None => body += &format!("<w:p><w:pPr>{set}</w:pPr></w:p>"),
            }
        } else {
            body += &set;
        }
    }
    let room = sheet.room(None)[0];
    let foot = w.notes;
    let mut feet = format!("{HEAD}<w:{foot}s {W} xmlns:r=\"{REL}\" xmlns:wp=\"{DRAW}/wordprocessingDrawing\"><w:{foot} w:type=\"separator\" w:id=\"-1\"><w:p><w:r><w:separator/></w:r></w:p></w:{foot}><w:{foot} w:type=\"continuationSeparator\" w:id=\"0\"><w:p><w:r><w:continuationSeparator/></w:r></w:p></w:{foot}>");
    for (i, n) in notes.iter().enumerate() {
        w.dom = n;
        (w.fresh, w.code) = (false, 0);
        let p = Place {
            style: "FootnoteText",
            room,
            ..Default::default()
        };
        w.flow(&n.0[0].kids, &p);
        if w.out.is_empty() {
            w.paragraph(&p, "");
        }
        let own = std::mem::take(&mut w.out);
        // The number stands first in the first paragraph.
        let number = format!("<w:r><w:rPr><w:rStyle w:val=\"FootnoteReference\"/></w:rPr><w:{foot}Ref/></w:r><w:r><w:t xml:space=\"preserve\"> </w:t></w:r>");
        let own = own.replacen("</w:pPr>", &format!("</w:pPr>{number}"), 1);
        let _ = write!(feet, "<w:{foot} w:id=\"{}\">{own}</w:{foot}>", i + 1);
    }
    let _ = write!(feet, "</w:{foot}s>");
    if w.narrow > 0 {
        told.push(Warning::new(
            "docx-table-narrow",
            format!("{} with more than {COLUMNS} columns, written as lines", w.narrow),
        ));
    }
    let bytes = pack(w, &body, &feet, strips, options, &facts)?;
    // What was written is read again before anybody gets it.
    crate::builtin::docx::read(&bytes, &mut Ink::new())
        .map_err(|_| FfError::verify("the new document could not be reopened"))?;
    Ok((bytes, told))
}
fn pack(
    w: Word,
    body: &str,
    feet: &str,
    strips: Vec<(String, String)>,
    options: &MarkdownOptions,
    facts: &Facts,
) -> Result<Vec<u8>> {
    let mut over: Vec<(String, &str)> = vec![];
    for (p, t) in [
        ("document", "wordprocessingml.document.main"),
        ("styles", "wordprocessingml.styles"),
        ("numbering", "wordprocessingml.numbering"),
        ("settings", "wordprocessingml.settings"),
    ] {
        over.push((format!("/word/{p}.xml"), t));
    }
    let foot = w.notes;
    let (noted, noted_kind) = (format!("{foot}s.xml"), format!("{foot}s"));
    let kind = format!("wordprocessingml.{foot}s");
    over.push((format!("/word/{noted}"), &kind));
    let named: Vec<(String, String)> = strips
        .iter()
        .enumerate()
        .map(|(i, s)| (format!("s{i}"), format!("{}{}.xml", s.0, i + 1)))
        .collect();
    for (s, n) in strips.iter().zip(&named) {
        let kind = if s.0 == "header" {
            "wordprocessingml.header"
        } else {
            "wordprocessingml.footer"
        };
        over.push((format!("/word/{}", n.1), kind));
    }
    let media: Vec<(String, String)> = w
        .media
        .iter()
        .enumerate()
        .map(|(i, m)| (format!("m{i}"), format!("media/picture{}.{}", i + 1, m.ext)))
        .collect();
    let links: Vec<(String, String)> = w
        .links
        .iter()
        .enumerate()
        .map(|(i, l)| (format!("h{i}"), x(l)))
        .collect();
    let mut shared: Vec<(&str, &str, &str)> = media.iter().map(|(a, b)| (a.as_str(), "image", b.as_str())).collect();
    shared.extend(links.iter().map(|(a, b)| (a.as_str(), "hyperlink", b.as_str())));
    let mut own = vec![
        ("a1", "styles", "styles.xml"),
        ("a2", "numbering", "numbering.xml"),
        ("a3", "settings", "settings.xml"),
        ("a4", &noted_kind, &noted),
    ];
    own.extend(
        strips
            .iter()
            .zip(&named)
            .map(|(s, n)| (n.0.as_str(), s.0.as_str(), n.1.as_str())),
    );
    own.extend(shared.iter().copied());
    let core = "<Override PartName=\"/docProps/core.xml\" ContentType=\"application/vnd.openxmlformats-package.core-properties+xml\"/></Types>";
    let kinds = types(&over)
        .replacen(
            "<Default Extension=\"png\"",
            "<Default Extension=\"svg\" ContentType=\"image/svg+xml\"/><Default Extension=\"png\"",
            1,
        )
        .replacen("</Types>", core, 1);
    let top = rels(&[("d1", "officeDocument", "word/document.xml")]).replacen("</Relationships>", "<Relationship Id=\"d2\" Type=\"http://schemas.openxmlformats.org/package/2006/relationships/metadata/core-properties\" Target=\"docProps/core.xml\"/></Relationships>", 1);
    let mut about = format!("{HEAD}<cp:coreProperties xmlns:cp=\"http://schemas.openxmlformats.org/package/2006/metadata/core-properties\" xmlns:dc=\"http://purl.org/dc/elements/1.1/\">");
    for (k, v) in [("title", &facts.title), ("creator", &facts.author)] {
        if !v.trim().is_empty() {
            let _ = write!(about, "<dc:{k}>{}</dc:{k}>", x(v));
        }
    }
    about += "</cp:coreProperties>";
    let settings = format!("{HEAD}<w:settings {W}><w:{foot}Pr><w:{foot} w:id=\"-1\"/><w:{foot} w:id=\"0\"/></w:{foot}Pr><w:compat><w:compatSetting w:name=\"compatibilityMode\" w:uri=\"http://schemas.microsoft.com/office/word\" w:val=\"15\"/></w:compat></w:settings>");
    let text = format!("{HEAD}<w:document {W} xmlns:r=\"{REL}\" xmlns:wp=\"{DRAW}/wordprocessingDrawing\"><w:body>{body}</w:body></w:document>");
    let mut parts = vec![
        ("[Content_Types].xml".to_owned(), kinds.into_bytes()),
        ("_rels/.rels".into(), top.into_bytes()),
        ("docProps/core.xml".into(), about.into_bytes()),
        ("word/document.xml".into(), text.into_bytes()),
        ("word/styles.xml".into(), styles(options, facts).into_bytes()),
        ("word/numbering.xml".into(), numbering(&w.lists).into_bytes()),
        ("word/settings.xml".into(), settings.into_bytes()),
        (format!("word/{noted}"), feet.to_owned().into_bytes()),
        ("word/_rels/document.xml.rels".into(), rels(&own).into_bytes()),
        (format!("word/_rels/{noted}.rels"), rels(&shared).into_bytes()),
    ];
    for ((_, s), (_, n)) in strips.into_iter().zip(&named) {
        parts.push((format!("word/{n}"), s.into_bytes()));
    }
    for (m, (_, n)) in w.media.into_iter().zip(&media) {
        parts.push((format!("word/{n}"), m.data));
    }
    package(&parts)
}
