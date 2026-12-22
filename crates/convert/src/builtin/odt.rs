//! OpenDocument text. Its styles use the words of CSS, so the document is written as HTML and laid out as such.
use super::{
    flow::{numbered, Block, Section, Story},
    html,
    ink::Ink,
    pack::{tree, El, Pack, Step},
};
use crate::text::{base64, esc};
use ff_core::{FfError, Result};
use std::{
    collections::{BTreeMap, HashMap},
    fmt::Write,
    rc::Rc,
};

type Look = BTreeMap<String, String>;
/// A length in points.
pub fn points(v: &str) -> Option<f64> {
    super::css::length(v, 12.0, 12.0)
}
/// A value that can stand in a style attribute.
fn safe(v: &str) -> String {
    v.replace(['"', ';', '<', '>', '{', '}', '&', '\n'], " ")
}
#[derive(Default)]
struct Own {
    up: Option<String>,
    look: Look,
    master: Option<String>,
    list: Option<String>,
}
#[derive(Default)]
pub struct Styles {
    all: HashMap<(String, String), Own>,
    base: HashMap<String, Look>,
    fonts: HashMap<String, String>,
}
impl Styles {
    /// Collects styles from a part of the document.
    pub fn add(&mut self, root: El) {
        for f in root.kids("font-face-decls").flat_map(|d| d.kids("font-face")) {
            if let (Some(n), Some(v)) = (f.at("name"), f.at("font-family")) {
                self.fonts.insert(n.to_owned(), safe(v));
            }
        }
        for s in root.children().filter(|c| c.is("styles") || c.is("automatic-styles")) {
            for e in s.children().filter(|c| c.is_element()) {
                let family = e.at("family").unwrap_or("").to_owned();
                if e.is("default-style") {
                    let look = self.read(e);
                    self.base.insert(family, look);
                } else if let (true, Some(n)) = (e.is("style"), e.at("name")) {
                    let mut look = self.read(e);
                    if let Some(d) = e.at("data-style-name") {
                        look.insert("-data".into(), d.to_owned());
                    }
                    let own = Own {
                        up: e.at("parent-style-name").map(str::to_owned),
                        look,
                        master: e.at("master-page-name").filter(|m| !m.is_empty()).map(str::to_owned),
                        list: e.at("list-style-name").map(str::to_owned),
                    };
                    self.all.insert((family, n.to_owned()), own);
                }
            }
        }
    }
    fn read(&self, e: El) -> Look {
        let mut l = Look::new();
        for p in e.children().filter(|c| c.tag_name().name().ends_with("-properties")) {
            for a in p.attributes() {
                let v = safe(a.value());
                match a.name() {
                    "font-name" => {
                        let f = self.fonts.get(&v).cloned().unwrap_or(v);
                        l.insert("font-family".into(), f);
                    }
                    "text-underline-style" => {
                        l.insert("-under".into(), v);
                    }
                    "text-line-through-style" => {
                        l.insert("-through".into(), v);
                    }
                    "text-line-through-type" if v != "none" => {
                        l.entry("-through".into()).or_insert(v);
                    }
                    "writing-mode" => {
                        if let Some(t) = [("tb", "90"), ("bt", "270")].iter().find(|t| v.starts_with(t.0)) {
                            l.insert("-turn".into(), t.1.into());
                        }
                        let rtl = v.starts_with("rl");
                        l.insert("direction".into(), if rtl { "rtl" } else { "ltr" }.into());
                    }
                    "use-window-font-color" => {
                        l.insert("-auto".into(), v);
                    }
                    "contextual-spacing" => {
                        l.insert("-context".into(), v);
                    }
                    "tab-stop-distance" => {
                        l.insert("-tab".into(), v);
                    }
                    "keep-with-next" => {
                        l.insert("-keep".into(), v);
                    }
                    "keep-together" => {
                        l.insert(
                            "break-inside".into(),
                            if v == "always" { "avoid" } else { "auto" }.into(),
                        );
                    }
                    "line-height-at-least" => {
                        l.insert("line-height".into(), v);
                    }
                    "wrap" | "horizontal-pos" | "text-position" | "column-width" | "rel-column-width"
                    | "min-row-height" | "row-height" | "align" | "clip" | "display" | "horizontal-rel"
                    | "text-align-source" | "rotation-angle" | "shrink-to-fit" => {
                        l.insert(format!("-{}", a.name()), v);
                    }
                    n if a.namespace().is_some_and(|n| n.contains("xsl-fo"))
                        || matches!(n, "vertical-align" | "width" | "border-model") =>
                    {
                        // One value for all sides replaces those of single sides, and the other way round.
                        if matches!(n, "margin" | "padding" | "border") {
                            for s in ["left", "right", "top", "bottom"] {
                                l.entry(format!("{n}-{s}")).or_insert(v.clone());
                            }
                        } else {
                            l.insert(n.into(), v);
                        }
                    }
                    _ => {}
                }
            }
            if let Some(t) = p.kid("tab-stops") {
                let one = |t: El| {
                    let leader = t.at("leader-text").or(t.at("leader-char"));
                    let leader = leader
                        .filter(|_| t.at("leader-style").is_some_and(|s| s != "none"))
                        .unwrap_or("");
                    let at = points(t.at("position")?)?;
                    let leader = safe(leader).replace([',', '|', '(', ')', '\'', '\\'], "");
                    Some(format!("{at}pt|{}|{leader}", t.at("type").unwrap_or("left")))
                };
                let v: Vec<String> = t.kids("tab-stop").filter_map(one).collect();
                l.insert("-tabs".into(), v.join(","));
            }
            if l.contains_key("color") {
                // A colour of its own ends the one that goes by what is behind it.
                l.entry("-auto".into()).or_insert("false".into());
            }
            if p.kid("drop-cap").is_some_and(|d| d.whole("lines").unwrap_or(1) > 1) {
                l.insert("-drop".into(), "1".into());
            }
            if p.kid("background-image").is_some_and(|b| b.at("href").is_some()) {
                l.insert("-behind".into(), "picture".into());
            }
        }
        l
    }
    /// All a style says, with what it takes from others. Sizes given as a share are worked out.
    pub fn whole(&self, family: &str, name: Option<&str>) -> Look {
        let mut chain = vec![];
        let mut at = name.map(str::to_owned);
        while let Some(s) = at.and_then(|n| self.all.get(&(family.to_owned(), n))) {
            chain.push(&s.look);
            at = s.up.clone().filter(|_| chain.len() < 60);
        }
        let mut out = Look::new();
        for l in self.base.get(family).into_iter().chain(chain.into_iter().rev()) {
            join(&mut out, l);
        }
        out
    }
    /// The same without the usual look, for a part of a paragraph.
    fn whole_own(&self, family: &str, name: Option<&str>) -> Look {
        let mut all = self.whole(family, name);
        if let Some(base) = self.base.get(family) {
            all.retain(|k, v| base.get(k) != Some(v));
        }
        all
    }
    /// The page style that a style asks for.
    pub fn master(&self, family: &str, name: Option<&str>) -> Option<String> {
        self.first(family, name, |s| s.master.clone())
    }
    fn first<T>(&self, family: &str, name: Option<&str>, f: impl Fn(&Own) -> Option<T>) -> Option<T> {
        let mut at = name.map(str::to_owned);
        for _ in 0..60 {
            let s = self.all.get(&(family.to_owned(), at?))?;
            if let Some(v) = f(s) {
                return Some(v);
            }
            at = s.up.clone();
        }
        None
    }
}
fn join(out: &mut Look, l: &Look) {
    for (k, v) in l {
        let mut v = v.clone();
        if let (true, Some(p)) = (
            k == "font-size",
            v.strip_suffix('%').and_then(|p| p.parse::<f64>().ok()),
        ) {
            let old = out.get("font-size").and_then(|o| points(o)).unwrap_or(12.0);
            v = format!("{}pt", old * p / 100.0);
        }
        out.insert(k.clone(), v);
    }
}
/// Writes a look as the text of a style attribute.
pub fn css(l: &Look) -> String {
    let mut o = String::new();
    let share = |v: &str| v.strip_suffix('%').and_then(|p| p.parse::<f64>().ok());
    let mut smaller = None;
    if let Some(v) = l.get("-text-position") {
        let mut p = v.split_whitespace();
        let by = match p.next().unwrap_or("") {
            "super" => 33.0,
            "sub" => -20.0,
            r => share(r).unwrap_or(0.0),
        };
        if by != 0.0 {
            let _ = write!(o, "vertical-align:{};", if by > 0.0 { "super" } else { "sub" });
            smaller = Some(p.next().and_then(share).unwrap_or(58.0).clamp(10.0, 100.0));
        }
    }
    match (l.get("font-size").and_then(|s| points(s)), smaller) {
        (Some(s), k) => {
            let _ = write!(o, "font-size:{:.3}pt;", s * k.unwrap_or(100.0) / 100.0);
        }
        (None, Some(k)) => {
            let _ = write!(o, "font-size:{k}%;");
        }
        _ => {}
    }
    for (k, v) in l {
        match (k.as_str(), share(v)) {
            ("-keep", _) if v == "always" => o += "break-after:avoid;",
            ("-display", _) if v == "none" => o += "display:none;",
            ("font-size" | "width" | "border-model", _) => {}
            // Here the start is always on the left.
            ("text-align", _) => {
                let v = match v.as_str() {
                    "start" => "left",
                    "end" => "right",
                    v => v,
                };
                let _ = write!(o, "text-align:{v};");
            }
            // A share of the usual line, not of the letters.
            ("line-height", Some(p)) => {
                let _ = write!(o, "-times:{};", p / 100.0);
            }
            ("-tab" | "-tabs" | "-auto" | "-like" | "-turn", _) => {
                let _ = write!(o, "{k}:{v};");
            }
            _ if k.starts_with('-') => {}
            _ => {
                let _ = write!(o, "{k}:{v};");
            }
        }
    }
    let (under, through) = (l.get("-under"), l.get("-through"));
    if under.is_some() || through.is_some() {
        o += "text-decoration:none;";
        if let Some(v) = under.filter(|v| *v != "none") {
            o += match v.as_str() {
                "dotted" => "text-decoration:underline dotted;",
                "wave" => "text-decoration:underline wavy;",
                v if v.contains("dash") => "text-decoration:underline dashed;",
                _ => "text-decoration:underline;",
            };
        }
        if through.is_some_and(|v| v != "none") {
            o += "text-decoration:line-through;";
        }
    }
    o
}

#[derive(Debug, Clone, Default)]
struct Level {
    format: Option<String>,
    sign: Option<String>,
    before: String,
    after: String,
    start: i64,
    shown: usize,
    left: f64,
    first: f64,
    /// The indents come on top of those of the paragraph.
    added: bool,
}
#[derive(Debug, Clone, Default)]
struct Paper {
    w: f64,
    h: f64,
    margin: [f64; 4],
    /// Distance to the text, and the least room taken together with it, for header and footer.
    head: (f64, f64),
    foot: (f64, f64),
    columns: Vec<(f64, f64)>,
    back: Option<super::ink::Rgb>,
}
/// A finished part: its page style, its columns, whether it goes on where the last one ends, and its text.
type Done = (Option<String>, Vec<(f64, f64)>, bool, String);
struct Writer<'a, 'b> {
    pack: Pack<'b>,
    ink: &'a mut Ink,
    styles: Styles,
    lists: HashMap<String, Vec<Level>>,
    counts: HashMap<String, Vec<i64>>,
    /// Text of the footnotes, and of the endnotes.
    notes: Vec<String>,
    ends: String,
    depth: usize,
    /// Boxes that follow the paragraph they are tied to.
    boxes: String,
    pages: HashMap<String, Paper>,
    /// Columns of parts of a page, for a room of 480 points.
    divided: HashMap<String, Vec<(f64, f64)>>,
    done: Vec<Done>,
    master: Option<String>,
    /// The next section goes on where the last one ends.
    same: bool,
}
const OUTLINE: &str = "\u{1}outline";

pub fn read(b: &[u8], ink: &mut Ink) -> Result<Story> {
    let mut pack = Pack::open(b)?;
    let content = pack
        .text("content.xml")
        .ok_or_else(|| FfError::damaged("the document has no text"))?;
    let look = pack.text("styles.xml").unwrap_or_default();
    let (content, look) = (tree(&content)?, tree(&look).ok());
    let mut styles = Styles::default();
    let roots: Vec<El> = look
        .iter()
        .map(|d| d.root_element())
        .chain([content.root_element()])
        .collect();
    for r in &roots {
        styles.add(*r);
    }
    let settings = pack.text("settings.xml").unwrap_or_default();
    let mut w = Writer {
        pack,
        ink,
        styles,
        lists: HashMap::new(),
        counts: HashMap::new(),
        notes: vec![],
        ends: String::new(),
        depth: 0,
        boxes: String::new(),
        pages: HashMap::new(),
        divided: HashMap::new(),
        done: vec![],
        master: None,
        same: false,
    };
    for r in &roots {
        w.levels(*r);
        w.papers(*r);
    }
    let body = content
        .root_element()
        .path("body/text")
        .ok_or_else(|| FfError::damaged("the document has no text"))?;
    let mut out = String::new();
    w.blocks(body, "", &mut out);
    if !out.is_empty() || w.done.is_empty() {
        w.close(&mut out, vec![]);
    }
    if !w.ends.is_empty() {
        let ends = std::mem::take(&mut w.ends);
        if let Some(l) = w.done.last_mut() {
            l.3 += "<hr width=30% align=left>";
            l.3 += &ends;
        }
    }
    let masters: HashMap<String, El> = roots
        .iter()
        .flat_map(|r| r.kids("master-styles"))
        .flat_map(|m| m.kids("master-page"))
        .filter_map(|m| Some((m.at("name")?.to_owned(), m)))
        .collect();
    let mut story = Story {
        collapse: !settings.contains("AddParaTableSpacing\" config:type=\"boolean\">true"),
        ..Default::default()
    };
    let mut named: Option<String> = None;
    for (master, columns, same, text) in std::mem::take(&mut w.done) {
        let fresh = master.is_some();
        named = master.or(named);
        let master = named
            .as_ref()
            .and_then(|n| masters.get(n))
            .or(masters.get("Standard"))
            .copied();
        let next = master.and_then(|m| masters.get(m.at("next-style-name")?)).copied();
        // A page style that is followed by another one is a first page.
        let first = next.filter(|n| Some(*n) != master);
        let own = |m: Option<El>| m.and_then(|m| w.pages.get(m.at("page-layout-name")?)).cloned();
        let paper = own(master).unwrap_or(Paper {
            w: 595.28,
            h: 841.89,
            margin: [56.7; 4],
            ..Default::default()
        });
        let room = paper.w - paper.margin[1] - paper.margin[3];
        // The gaps stay as they are and the columns take the rest.
        let gaps: f64 = columns.iter().map(|c| c.1).sum();
        let one = (room - gaps) / columns.len().max(1) as f64;
        let columns: Vec<(f64, f64)> = columns.iter().map(|c| (one.max(10.0), c.1)).collect();
        let mut s = Section {
            start: if same {
                super::flow::Start::Same
            } else {
                super::flow::Start::Page
            },
            w: paper.w,
            h: paper.h,
            margin: paper.margin,
            header: paper.margin[0],
            footer: paper.margin[2],
            columns: if columns.is_empty() {
                paper.columns.clone()
            } else {
                columns
            },
            back: paper.back,
            ..Default::default()
        };
        let mut parts = |m: Option<El>, name: &'static str, room: f64| -> Result<Option<Rc<Vec<Block>>>> {
            let Some(e) = m.and_then(|m| m.kid(name)).filter(|e| e.at("display") != Some("false")) else {
                return Ok(None);
            };
            let mut t = String::new();
            w.blocks(e, "", &mut t);
            let gap = if name.starts_with("header") {
                paper.head
            } else {
                paper.foot
            };
            let mut v = html::blocks(&t, room, paper.h / 2.0, w.ink)?;
            let space = super::docx::gap(gap.0.max(0.01));
            if name.starts_with("header") {
                v.push(space);
            } else {
                v.insert(0, space);
            }
            Ok(Some(Rc::new(v)))
        };
        let usual = first.or(master);
        s.first = first.is_some() && fresh;
        s.headers[0] = parts(usual, "header", room)?;
        s.footers[0] = parts(usual, "footer", room)?;
        if s.first {
            s.headers[1] = parts(master, "header", room)?;
            s.footers[1] = parts(master, "footer", room)?;
        } else if let Some(h) = parts(usual, "header-first", room)? {
            s.first = true;
            s.headers[1] = Some(h);
            s.footers[1] = parts(usual, "footer-first", room)?.or(s.footers[0].clone());
        }
        let left = [parts(usual, "header-left", room)?, parts(usual, "footer-left", room)?];
        if left.iter().any(Option::is_some) {
            let [h, f] = left;
            s.headers[2] = h;
            s.footers[2] = f;
            story.mirrored = true;
        } else {
            s.headers[2] = s.headers[0].clone();
            s.footers[2] = s.footers[0].clone();
        }
        for (k, side) in [(0, paper.head.1), (2, paper.foot.1)] {
            let there = if k == 0 { &s.headers } else { &s.footers };
            if there.iter().any(Option::is_some) {
                s.margin[k] = (s.margin[k] + side).min(s.h / 3.0);
            }
        }
        let inner = s.columns.first().map_or(room, |c| c.0);
        let tall = s.h - s.margin[0] - s.margin[2];
        s.blocks = html::blocks(&text, inner, tall, w.ink)?;
        story.sections.push(s);
    }
    for n in std::mem::take(&mut w.notes) {
        story.notes.push(html::blocks(&n, 480.0, 400.0, w.ink)?);
    }
    Ok(story)
}

impl Writer<'_, '_> {
    fn levels(&mut self, root: El) {
        for s in root.children().filter(|c| c.is("styles") || c.is("automatic-styles")) {
            for l in s.children().filter(|c| c.is("list-style") || c.is("outline-style")) {
                let name = if l.is("outline-style") {
                    OUTLINE
                } else {
                    l.at("name").unwrap_or("")
                };
                let mut v: Vec<Level> = vec![];
                for e in l.children().filter(|c| c.is_element()).take(10) {
                    let p = e.kid("list-level-properties");
                    let a = p.and_then(|p| p.kid("list-level-label-alignment"));
                    let long = |e: Option<El>, k: &str| e.and_then(|e| points(e.at(k)?)).unwrap_or(0.0);
                    let (left, first, added) = if a.is_some() {
                        (long(a, "margin-left"), long(a, "text-indent"), false)
                    } else {
                        let w = long(p, "min-label-width");
                        (long(p, "space-before") + w, -w, true)
                    };
                    let bullet = e.at("bullet-char").map(|b| {
                        let font = e.kid("text-properties").and_then(|p| p.at("font-name")).unwrap_or("");
                        super::symbols::sign(font, b)
                    });
                    v.push(Level {
                        sign: bullet.or_else(|| e.is("list-level-style-image").then(|| "•".into())),
                        format: e.at("num-format").filter(|f| !f.is_empty()).map(str::to_owned),
                        before: e.at("num-prefix").unwrap_or("").to_owned(),
                        after: e.at("num-suffix").unwrap_or("").to_owned(),
                        start: e.whole("start-value").unwrap_or(1),
                        shown: e.whole("display-levels").unwrap_or(1).clamp(1, 10) as usize,
                        left,
                        first,
                        added,
                    });
                }
                self.lists.insert(name.to_owned(), v);
            }
        }
    }
    fn papers(&mut self, root: El) {
        for s in root.children().filter(|c| c.is("styles") || c.is("automatic-styles")) {
            for s in s.kids("style").filter(|s| s.at("family") == Some("section")) {
                let v = s
                    .kid("section-properties")
                    .map(|p| columns(p, 480.0))
                    .unwrap_or_default();
                self.divided.insert(s.at("name").unwrap_or("").to_owned(), v);
            }
        }
        for p in root.kids("automatic-styles").flat_map(|a| a.kids("page-layout")) {
            let (Some(name), Some(e)) = (p.at("name"), p.kid("page-layout-properties")) else {
                continue;
            };
            let long = |e: El, k: &str| e.at(k).and_then(points);
            let all = long(e, "margin").unwrap_or(56.7);
            let mut m =
                ["margin-top", "margin-right", "margin-bottom", "margin-left"].map(|k| long(e, k).unwrap_or(all));
            m.iter_mut().for_each(|m| *m = m.max(0.0));
            let (mut w, mut h) = (
                long(e, "page-width").unwrap_or(595.28),
                long(e, "page-height").unwrap_or(841.89),
            );
            if !(72.0..14_400.0).contains(&w) || !(72.0..14_400.0).contains(&h) {
                (w, h) = (595.28, 841.89);
            }
            if w - m[1] - m[3] < 36.0 || h - m[0] - m[2] < 36.0 {
                m = [w.min(h) / 10.0; 4];
            }
            let side = |k: &str, g: &str| {
                let long = |s: El, k: &str| long(s, k).unwrap_or(0.0).clamp(0.0, h / 4.0);
                let s = p.kid(k).and_then(|s| s.kid("header-footer-properties"));
                s.map_or((0.0, 0.0), |s| {
                    let least = long(s, "min-height").max(long(s, "height"));
                    // The distance gives way to a header that grows.
                    let gives = s.at("dynamic-spacing") == Some("true") && least > 0.0;
                    (if gives { 0.0 } else { long(s, g) }, least)
                })
            };
            let room = w - m[1] - m[3];
            self.pages.insert(
                name.to_owned(),
                Paper {
                    w,
                    h,
                    margin: m,
                    head: side("header-style", "margin-bottom"),
                    foot: side("footer-style", "margin-top"),
                    columns: columns(e, room),
                    back: e
                        .at("background-color")
                        .and_then(super::css::colour)
                        .filter(|c| c.1 > 0.0)
                        .map(|c| c.0),
                },
            );
        }
    }
    /// Ends the text of a section and starts another.
    fn close(&mut self, out: &mut String, columns: Vec<(f64, f64)>) {
        let text = std::mem::take(out);
        let same = std::mem::replace(&mut self.same, true);
        self.done.push((self.master.take(), columns, same, text));
    }
    fn blocks(&mut self, e: El, list: &str, out: &mut String) {
        if self.depth > 60 {
            self.ink.miss("parts inside too many others");
            return;
        }
        self.depth += 1;
        for c in e.children().filter(|c| c.is_element()) {
            match c.tag_name().name() {
                "p" | "h" => self.para(c, None, list, out),
                "list" => {
                    let name = c.at("style-name").unwrap_or(list).to_owned();
                    if c.at("continue-numbering") != Some("true") && c.at("continue-list").is_none() {
                        self.counts.remove(&name);
                    }
                    self.list(c, &name, 0, out);
                }
                "table" => self.table(c, out),
                "section" => {
                    let inside = self
                        .divided
                        .get(c.at("style-name").unwrap_or(""))
                        .cloned()
                        .unwrap_or_default();
                    if inside.len() < 2 || self.depth > 1 {
                        self.blocks(c, list, out);
                    } else {
                        if !out.is_empty() {
                            self.close(out, vec![]);
                        }
                        self.blocks(c, list, out);
                        self.close(out, inside);
                    }
                }
                "table-of-content" | "illustration-index" | "table-index" | "object-index" | "user-index"
                | "alphabetical-index" | "bibliography" => {
                    if let Some(b) = c.kid("index-body") {
                        self.blocks(b, list, out);
                    }
                }
                "index-title" | "soft-page-break" => self.blocks(c, list, out),
                "tracked-changes" => self.ink.miss("tracked changes, shown as accepted"),
                "frame" | "custom-shape" | "rect" | "line" | "ellipse" | "g" | "path" | "polygon" | "polyline"
                | "connector" => {
                    self.object(c, out);
                    out.push_str(&std::mem::take(&mut self.boxes));
                }
                _ => {}
            }
        }
        self.depth -= 1;
    }
    fn list(&mut self, e: El, name: &str, level: usize, out: &mut String) {
        if level > 9 || self.depth > 60 {
            return self.blocks(e, name, out);
        }
        self.depth += 1;
        for i in e.children().filter(|c| c.is("list-item") || c.is("list-header")) {
            let mut first = i.is("list-item");
            if let Some(v) = i.whole("start-value") {
                self.set_count(name, level, v - 1);
            }
            for c in i.children().filter(|c| c.is_element()) {
                match c.tag_name().name() {
                    "p" | "h" => self.para(c, Some((level, std::mem::take(&mut first))), name, out),
                    "list" => {
                        // Only the outermost list starts its numbers again.
                        let own = c.at("style-name").unwrap_or(name).to_owned();
                        self.list(c, &own, level + 1, out);
                    }
                    "table" => self.table(c, out),
                    _ => self.blocks(i, name, out),
                }
            }
        }
        self.depth -= 1;
    }
    fn set_count(&mut self, name: &str, level: usize, v: i64) {
        let n = self.counts.entry(name.to_owned()).or_default();
        n.truncate(level);
        let starts: Vec<i64> = self
            .lists
            .get(name)
            .map(|l| l.iter().map(|l| l.start - 1).collect())
            .unwrap_or_default();
        while n.len() < level {
            // A level that was skipped counts as begun.
            n.push(starts.get(n.len()).copied().unwrap_or(0) + 1);
        }
        n.push(v);
    }
    /// The number or sign of the next item.
    fn sign(&mut self, name: &str, level: usize) -> Option<String> {
        let l = self.lists.get(name)?.get(level)?.clone();
        if let Some(s) = l.sign {
            return Some(s);
        }
        let now = self
            .counts
            .get(name)
            .and_then(|c| c.get(level))
            .copied()
            .unwrap_or(l.start - 1);
        self.set_count(name, level, now + 1);
        l.format.as_ref()?;
        let (levels, counts) = (self.lists.get(name)?, self.counts.get(name)?);
        let from = (level + 1).saturating_sub(l.shown);
        let part = |i: usize| {
            let f = match levels.get(i)?.format.as_deref()? {
                "a" => "lowerLetter",
                "A" => "upperLetter",
                "i" => "lowerRoman",
                "I" => "upperRoman",
                _ => "decimal",
            };
            Some(numbered(*counts.get(i)?, f))
        };
        let v: Vec<String> = (from..=level).filter_map(part).collect();
        Some(format!("{}{}{}", l.before, v.join("."), l.after))
    }
    /// `item` is the level in a list and whether the number belongs here.
    fn para(&mut self, e: El, item: Option<(usize, bool)>, list: &str, out: &mut String) {
        let style = e.at("style-name");
        let mut look = self.styles.whole("paragraph", style);
        let heading = e
            .is("h")
            .then(|| e.whole("outline-level").unwrap_or(1).clamp(1, 10) as usize);
        if let Some(m) = self.styles.master("paragraph", style).filter(|_| self.depth <= 1) {
            if !out.is_empty() {
                self.close(out, vec![]);
            }
            self.same = false;
            self.master = Some(m);
            look.remove("break-before");
        }
        // Numbers of headings, and of styles that carry a list with them.
        let own = self.styles.first("paragraph", style, |s| s.list.clone());
        let (name, item) = match (item, own) {
            (Some(i), own) => (
                own.filter(|n| list.is_empty() && !n.is_empty())
                    .unwrap_or(list.to_owned()),
                Some(i),
            ),
            _ => match heading.filter(|_| e.at("is-list-header") != Some("true")) {
                Some(h) => (OUTLINE.to_owned(), Some((h - 1, true))),
                None => (String::new(), None),
            },
        };
        let mut mark = None;
        if let Some((level, begins)) = item {
            if begins {
                mark = self.sign(&name, level).filter(|m| !m.is_empty());
            }
            let l = self
                .lists
                .get(&name)
                .and_then(|l| l.get(level))
                .cloned()
                .unwrap_or_default();
            if name != OUTLINE || mark.is_some() {
                let set = |k: &str| look.get(k).and_then(|v| points(v)).unwrap_or(0.0);
                let by_hand = style
                    .and_then(|s| self.styles.all.get(&("paragraph".to_owned(), s.to_owned())))
                    .is_some_and(|s| s.look.contains_key("margin-left") && s.up.is_some());
                let (left, first) = match (l.added, by_hand) {
                    (true, _) => (set("margin-left") + l.left, l.first),
                    (false, true) => (set("margin-left"), set("text-indent")),
                    _ => (l.left, l.first),
                };
                look.insert("margin-left".into(), format!("{left}pt"));
                let first = if begins { first } else { 0.0 };
                look.insert("text-indent".into(), format!("{first}pt"));
            }
        }
        // Stops are counted from the indent.
        if let Some(t) = look.get("-tabs").cloned() {
            let left = look.get("margin-left").and_then(|v| points(v)).unwrap_or(0.0);
            let moved = |t: &str| {
                let (at, rest) = t.split_once('|')?;
                Some(format!("{}pt|{rest}", points(at)? + left))
            };
            let v: Vec<String> = t.split(',').filter_map(moved).collect();
            look.insert("-tabs".into(), v.join(","));
        }
        if look.get("-context").is_some_and(|v| v == "true") {
            // Styles made for one paragraph count as the one they come from.
            let named = style.and_then(|s| {
                let own = self.styles.all.get(&("paragraph".to_owned(), s.to_owned()))?;
                own.up.clone().or(Some(s.to_owned()))
            });
            look.insert("-like".into(), safe(&named.unwrap_or("-".into())));
        }
        if look.contains_key("-behind") {
            self.ink.miss("pictures behind the text");
        }
        if look.contains_key("-drop") {
            self.ink.miss("large first letters");
        }
        let mut text = String::new();
        self.inline(e, &mut text);
        out.push_str(&std::mem::take(&mut self.boxes));
        if text.is_empty() {
            text = "<br>".into();
        }
        let _ = write!(out, "<x-p style=\"{}\"", css(&look));
        if let Some(h) = heading.filter(|h| *h <= 6) {
            let _ = write!(out, " level={h}");
        }
        if let Some(m) = mark {
            let _ = write!(out, " mark=\"{}\"", esc(&m));
        }
        let _ = write!(out, ">{text}</x-p>");
    }
    fn inline(&mut self, e: El, out: &mut String) {
        if self.depth > 120 {
            return;
        }
        self.depth += 1;
        for c in e.children() {
            if c.is_text() {
                out.push_str(&esc(c.text().unwrap_or("")));
                continue;
            }
            match c.tag_name().name() {
                "span" => {
                    let look = self.styles.whole_own("text", c.at("style-name"));
                    let _ = write!(out, "<span style=\"{}\">", css(&look));
                    self.inline(c, out);
                    out.push_str("</span>");
                }
                "a" => {
                    let look = self.styles.whole_own("text", c.at("style-name"));
                    let to = c.at("href").unwrap_or("");
                    let to = to.strip_suffix("|outline").or(to.strip_suffix("|region")).unwrap_or(to);
                    let _ = write!(out, "<x-a href=\"{}\" style=\"{}\">", esc(to), css(&look));
                    self.inline(c, out);
                    out.push_str("</x-a>");
                }
                "s" => {
                    let _ = write!(out, "<x-s n={}>", c.whole("c").unwrap_or(1).clamp(1, 1000));
                }
                "tab" => out.push_str("<x-tab>"),
                "line-break" => out.push_str("<br>"),
                "page-number" => out.push_str("<x-page>"),
                "page-count" => out.push_str("<x-pages>"),
                "bookmark" | "bookmark-start" => {
                    let _ = write!(out, "<span id=\"{}\"></span>", esc(c.at("name").unwrap_or("")));
                }
                "note" => {
                    let label = c.kid("note-citation").map(|n| n.words()).unwrap_or_default();
                    let mut body = String::new();
                    let (boxes, depth) = (std::mem::take(&mut self.boxes), std::mem::replace(&mut self.depth, 2));
                    if let Some(b) = c.kid("note-body") {
                        self.blocks(b, "", &mut body);
                    }
                    (self.boxes, self.depth) = (boxes, depth);
                    let mark = format!("{}<x-s n=1>", esc(&label));
                    if let Some(i) = body.find('>') {
                        body.insert_str(i + 1, &mark);
                    }
                    if c.at("note-class") == Some("endnote") {
                        let _ = write!(out, "<sup>{}</sup>", esc(&label));
                        self.ends.push_str(&body);
                    } else {
                        let _ = write!(out, "<x-note n={} label=\"{}\">", self.notes.len(), esc(&label));
                        self.notes.push(body);
                    }
                }
                "bookmark-ref" if c.at("reference-format") == Some("page") => {
                    let to = esc(c.at("ref-name").unwrap_or(""));
                    let _ = write!(out, "<x-ref to=\"{to}\" was=\"{}\">", esc(&c.words()));
                }
                "annotation" => self.ink.miss("comments"),
                "annotation-end" | "bookmark-end" | "change" | "change-start" | "change-end" | "soft-page-break" => {}
                "frame" | "custom-shape" | "rect" | "line" | "ellipse" | "g" | "path" | "polygon" | "polyline"
                | "connector" => {
                    self.object(c, out);
                }
                "ruby" => {
                    if let Some(b) = c.kid("ruby-base") {
                        self.inline(b, out);
                    }
                }
                _ if c.is_element() => self.inline(c, out),
                _ => {}
            }
        }
        self.depth -= 1;
    }
    /// A picture, a box with text or a drawing.
    fn object(&mut self, e: El, out: &mut String) {
        let look = self.styles.whole("graphic", e.at("style-name"));
        let long = |k: &str| e.at(k).and_then(points).map(|v| v.clamp(0.0, 5000.0));
        let (w, h) = (long("width"), long("height").or(long("min-height")));
        if !e.is("frame") {
            self.ink.miss("drawings");
            let mut t = String::new();
            self.blocks(e, "", &mut t);
            self.boxes += &t;
            return;
        }
        let place = look.get("-horizontal-pos").map(String::as_str).unwrap_or("");
        let far = long("x").unwrap_or(0.0);
        let right = place == "right" || place.starts_with("from") && far > 200.0;
        let inline = e.at("anchor-type").is_none_or(|a| a == "as-char");
        let wrap = look.get("-wrap").map(String::as_str).unwrap_or("none");
        let side = if right { "right" } else { "left" };
        if let Some(b) = e.kid("text-box") {
            let mut t = String::new();
            let depth = self.depth;
            self.depth = depth.max(2);
            self.blocks(b, "", &mut t);
            self.depth = depth;
            if !inline {
                self.ink.miss("exact places of text boxes");
            }
            let mut own = look.clone();
            own.retain(|k, _| k.starts_with("border") || k.starts_with("padding") || k == "background-color");
            let wide = w.map_or(String::new(), |w| format!("width:{w}pt;"));
            let at = if inline { "" } else { side };
            let _ = write!(self.boxes, "<div style=\"{}{wide}float:{at}\">{t}</div>", css(&own));
            return;
        }
        if e.kid("object").is_some() || e.kid("object-ole").is_some() {
            self.ink.miss("charts, equations and embedded objects");
        }
        for i in e.kids("image") {
            let bytes = match i.at("href") {
                Some(h) => self.pack.bytes(h.trim_start_matches("./")),
                None => i.kid("binary-data").map(|b| html::unbase64(&b.words())),
            };
            let Some(b) = bytes.filter(|b| !b.is_empty()) else {
                self.ink.miss("pictures that are not in the file");
                continue;
            };
            let plain = matches!(b[..], [0x89, b'P', ..] | [0xFF, 0xD8, ..] | [b'G', b'I', b'F', ..]);
            let b = if plain {
                b
            } else {
                let p = ff_imaging::decode::decode(&b, None)
                    .ok()
                    .and_then(|p| crate::scene::png(p.image()).ok());
                match p {
                    Some(p) => p,
                    None => continue,
                }
            };
            let mut css = String::new();
            for (k, v) in [("width", w), ("height", h)] {
                if let Some(v) = v {
                    let _ = write!(css, "{k}:{v}pt;");
                }
            }
            let float = !inline && !matches!(wrap, "none" | "run-through");
            if float {
                let _ = write!(css, "float:{side};margin:0 {0}pt 0 {0}pt", 6);
            }
            let img = format!("<img src=\"data:image/png;base64,{}\" style=\"{css}\">", base64(&b));
            if inline || float {
                out.push_str(&img);
            } else {
                let a = match place {
                    "center" => "center",
                    _ if right => "right",
                    _ => "left",
                };
                let _ = write!(self.boxes, "<x-p style=\"text-align:{a}\">{img}</x-p>");
            }
            return;
        }
        if e.kid("image").is_some() {
            self.ink.miss("pictures that could not be read");
        }
    }
    fn table(&mut self, e: El, out: &mut String) {
        if self.depth > 60 {
            self.ink.miss("tables inside too many other tables");
            return;
        }
        self.depth += 1;
        let look = self.styles.whole("table", e.at("style-name"));
        if let Some(m) = self
            .styles
            .master("table", e.at("style-name"))
            .filter(|_| self.depth <= 2)
        {
            if !out.is_empty() {
                self.close(out, vec![]);
            }
            self.same = false;
            self.master = Some(m);
        }
        let mut css = css(&look);
        let align = look.get("-align").map(String::as_str).unwrap_or("margins");
        if align == "margins" {
            css += "width:100%;";
        } else if let Some(w) = look.get("width").filter(|w| points(w).is_some()) {
            let _ = write!(css, "width:{w};");
        }
        css += match align {
            "center" => "margin-left:auto;margin-right:auto;",
            "right" => "margin-left:auto;margin-right:0;",
            _ => "",
        };
        let _ = write!(out, "<table style=\"border-collapse:collapse;{css}\">");
        let columns = |e: El| {
            let mut v: Vec<(Option<String>, usize)> = vec![];
            for c in e
                .descendants()
                .filter(|c| c.is("table-column") && c.ancestors().find(|a| a.is("table")) == Some(e))
            {
                let n = c.whole("number-columns-repeated").unwrap_or(1).clamp(1, 1000) as usize;
                v.push((c.at("style-name").map(str::to_owned), n));
            }
            v
        };
        for (s, n) in columns(e).into_iter().take(1000) {
            let w = self
                .styles
                .whole("table-column", s.as_deref())
                .get("-column-width")
                .and_then(|w| points(w));
            let _ = write!(
                out,
                "<col span={n} style=\"width:{}\">",
                w.map_or("auto".into(), |w| format!("{w}pt"))
            );
        }
        self.rows(e, out);
        out.push_str("</table>");
        self.depth -= 1;
    }
    fn rows(&mut self, e: El, out: &mut String) {
        for r in e.children() {
            match r.tag_name().name() {
                "table-header-rows" => {
                    out.push_str("<thead>");
                    self.rows(r, out);
                    out.push_str("</thead>");
                }
                "table-rows" | "table-row-group" => self.rows(r, out),
                "table-row" => {
                    let look = self.styles.whole("table-row", r.at("style-name"));
                    let tall = look.get("-min-row-height").or(look.get("-row-height"));
                    let _ = write!(
                        out,
                        "<tr style=\"{}height:{}\">",
                        css(&look),
                        tall.map_or("auto", |t| t)
                    );
                    for c in r.kids("table-cell") {
                        let look = self.styles.whole("table-cell", c.at("style-name"));
                        let look = if look.is_empty() {
                            "padding:0".into()
                        } else {
                            css(&look)
                        };
                        let n = |k: &str| c.whole(k).unwrap_or(1).clamp(1, 60_000);
                        for _ in 0..n("number-columns-repeated").min(1000) {
                            let _ = write!(
                                out,
                                "<td colspan={} rowspan={} style=\"vertical-align:top;{look}\">",
                                n("number-columns-spanned"),
                                n("number-rows-spanned")
                            );
                            self.blocks(c, "", out);
                            out.push_str("</td>");
                        }
                    }
                    out.push_str("</tr>");
                }
                _ => {}
            }
        }
    }
}
/// Shares of the width that columns take, and the room after each.
fn columns(e: El, room: f64) -> Vec<(f64, f64)> {
    let Some(c) = e.kid("columns") else { return vec![] };
    let n = c.whole("column-count").unwrap_or(1).clamp(1, 20) as usize;
    if n < 2 {
        return vec![];
    }
    let gap = c
        .at("column-gap")
        .and_then(points)
        .unwrap_or(0.0)
        .clamp(0.0, room / n as f64 / 2.0);
    let one = (room - gap * (n - 1) as f64) / n as f64;
    (0..n).map(|i| (one, if i + 1 < n { gap } else { 0.0 })).collect()
}
