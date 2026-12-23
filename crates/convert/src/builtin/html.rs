//! Saved web pages, laid out as running text on paper. Boxes that stand beside each other become tables.
use super::{
    css::{colour, declarations, length, split, Sheet, Tree},
    docx::gap,
    flow::{numbered, At, Block, Cell, Float, From, Row, Section, Story, Table, Wrap},
    ink::{dark, Caps, Fill, Ink, Look, Op, Rgb, Rule, Target},
    lines::{Align, Edge, Inline, Number, Para, Piece, Spacing, Stop, Tab},
    tags,
};
use ff_core::{FfError, Result};
use ff_pdf::doc::name;
use std::{collections::HashMap, rc::Rc};

/// What every browser does without being told.
const BROWSER: &str = "
head,style,script,title,template,noscript,datalist,source,track,param,area,map{display:none}
html,body,div,p,ul,ol,dl,dt,dd,h1,h2,h3,h4,h5,h6,pre,blockquote,center,hr,form,fieldset,legend,address,article,aside,
footer,header,main,nav,section,figure,figcaption,details,summary,caption,hgroup,dir,menu,search,dialog{display:block}
li{display:list-item} table{display:table;text-indent:0} td,th{vertical-align:middle}
p,dl,ul,ol,menu,dir,pre,blockquote,figure{margin-top:1em;margin-bottom:1em}
li ul,li ol{margin-top:0;margin-bottom:0}
blockquote,figure{margin-left:40px;margin-right:40px} dd{margin-left:40px}
ul,ol,menu,dir{padding-left:40px} ul,menu,dir{list-style-type:disc} ol{list-style-type:decimal}
li ul{list-style-type:circle} li li ul{list-style-type:square}
h1{font-size:2em;margin-top:.67em;margin-bottom:.67em} h2{font-size:1.5em;margin-top:.83em;margin-bottom:.83em}
h3{font-size:1.17em;margin-top:1em;margin-bottom:1em} h4{margin-top:1.33em;margin-bottom:1.33em}
h5{font-size:.83em;margin-top:1.67em;margin-bottom:1.67em} h6{font-size:.67em;margin-top:2.33em;margin-bottom:2.33em}
h1,h2,h3,h4,h5,h6,b,strong,th{font-weight:bold} h1,h2,h3,h4,h5,h6{break-after:avoid}
i,em,cite,var,dfn,address{font-style:italic} u,ins{text-decoration:underline} s,strike,del{text-decoration:line-through}
pre,code,kbd,samp,tt{font-family:monospace;font-size:.83em} pre{white-space:pre-wrap} pre code{font-size:1em}
textarea{white-space:pre-wrap} small{font-size:.83em} big{font-size:1.17em}
sub{vertical-align:sub;font-size:.75em} sup{vertical-align:super;font-size:.75em}
mark{background-color:#ff0;color:#000} center{text-align:-center} th{text-align:center} caption{text-align:center}
a[href]{color:#0000ee;text-decoration:underline}
x-p{display:block} hr{border-top:1px solid #808080;margin-top:.5em;margin-bottom:.5em} fieldset{border:1px solid #c0c0c0;padding:.4em .75em}
";
const NODES: usize = 1_000_000;
const DEEP: usize = 120;
const BOXES: usize = 6;
const REM: f64 = 12.0;

#[derive(Default)]
pub struct Node {
    /// Empty for text.
    pub tag: String,
    pub text: String,
    attrs: Vec<(String, String)>,
    pub kids: Vec<usize>,
    pub parent: Option<usize>,
    before: Option<usize>,
    place: usize,
    beside: usize,
    depth: usize,
}
/// The parts of a page. The first one holds all others.
pub struct Dom(pub Vec<Node>);
impl Tree for Dom {
    fn tag(&self, n: usize) -> &str {
        &self.0[n].tag
    }
    fn attr(&self, n: usize, name: &str) -> Option<&str> {
        self.0[n].attrs.iter().find(|a| a.0 == name).map(|a| a.1.as_str())
    }
    fn parent(&self, n: usize) -> Option<usize> {
        self.0[n].parent.filter(|p| *p > 0)
    }
    fn previous(&self, n: usize) -> Option<usize> {
        self.0[n].before
    }
    fn place(&self, n: usize) -> (usize, usize) {
        (self.0[n].place, self.0[n].beside)
    }
}
impl Dom {
    pub fn read(s: &str) -> Result<Self> {
        let mut d = Self(vec![Node::default()]);
        let mut open: Vec<usize> = vec![0];
        let mut rest = s;
        while !rest.is_empty() {
            if d.0.len() > NODES {
                return Err(FfError::invalid("the web page has more than a million parts"));
            }
            let at = rest.find('<').unwrap_or(rest.len());
            if at > 0 {
                d.text(&open, unescape(&rest[..at]));
                rest = &rest[at..];
                continue;
            }
            if let Some(c) = rest.strip_prefix("<!--") {
                rest = c.split_once("-->").map_or("", |c| c.1);
                continue;
            }
            let next = rest[1..].chars().next().unwrap_or(' ');
            if matches!(next, '!' | '?') {
                rest = rest.split_once('>').map_or("", |r| r.1);
                continue;
            }
            if !next.is_ascii_alphabetic() && next != '/' {
                d.text(&open, "<".into());
                rest = &rest[1..];
                continue;
            }
            let closing = next == '/';
            let body = &rest[1 + closing as usize..];
            let e = body
                .find(|c: char| c.is_whitespace() || matches!(c, '>' | '/'))
                .unwrap_or(body.len());
            let tag = body[..e].to_ascii_lowercase();
            let (attrs, after) = attributes(&body[e..]);
            rest = after;
            if closing {
                // A cell or item is not closed by something that belongs outside of it.
                let stop: &[&str] = match tag.as_str() {
                    "table" => &[],
                    "td" | "th" | "tr" | "tbody" | "thead" | "tfoot" => &["table"],
                    "li" => &["ul", "ol", "table"],
                    _ => &["td", "th", "table"],
                };
                let found = open.iter().rposition(|n| d.0[*n].tag == tag);
                let wall = open.iter().rposition(|n| stop.contains(&d.0[*n].tag.as_str()));
                if let Some(i) = found.filter(|i| wall.is_none_or(|w| w < *i)) {
                    open.truncate(i.max(1));
                }
                continue;
            }
            close_for(&d, &mut open, &tag);
            let parent = open[open.len() - 1];
            let n = d.0.len();
            let depth = d.0[parent].depth + 1;
            d.0.push(Node {
                tag: tag.clone(),
                attrs,
                parent: Some(parent),
                depth,
                ..Default::default()
            });
            d.0[parent].kids.push(n);
            if matches!(tag.as_str(), "style" | "script" | "title" | "textarea" | "xmp") {
                let end = format!("</{tag}");
                let find = |i: &usize| {
                    rest.get(*i..i + end.len())
                        .is_some_and(|t| t.eq_ignore_ascii_case(&end))
                };
                let i = rest.match_indices("</").map(|m| m.0).find(find).unwrap_or(rest.len());
                let t = if matches!(tag.as_str(), "title" | "textarea") {
                    unescape(&rest[..i])
                } else {
                    rest[..i].to_owned()
                };
                open.push(n);
                d.text(&open, t);
                open.pop();
                rest = rest[i..].split_once('>').map_or("", |r| r.1);
                continue;
            }
            const VOID: [&str; 21] = [
                "br",
                "hr",
                "img",
                "input",
                "meta",
                "link",
                "col",
                "area",
                "base",
                "embed",
                "param",
                "source",
                "track",
                "wbr",
                "x-tab",
                "x-s",
                "x-page",
                "x-pages",
                "x-note",
                "x-ref",
                "x-section",
            ];
            if !VOID.contains(&tag.as_str()) && depth < DEEP {
                open.push(n);
            }
        }
        for n in 0..d.0.len() {
            let kids: Vec<usize> = d.0[n]
                .kids
                .iter()
                .copied()
                .filter(|k| !d.0[*k].tag.is_empty())
                .collect();
            for (i, k) in kids.iter().enumerate() {
                d.0[*k].place = i + 1;
                d.0[*k].beside = kids.len();
                d.0[*k].before = i.checked_sub(1).map(|i| kids[i]);
            }
        }
        Ok(d)
    }
    fn text(&mut self, open: &[usize], t: String) {
        let parent = open[open.len() - 1];
        if let Some(k) = self.0[parent]
            .kids
            .last()
            .copied()
            .filter(|k| self.0[*k].tag.is_empty())
        {
            self.0[k].text += &t;
            return;
        }
        let n = self.0.len();
        self.0.push(Node {
            text: t,
            parent: Some(parent),
            ..Default::default()
        });
        self.0[parent].kids.push(n);
    }
    /// All text inside an element.
    fn inside(&self, n: usize) -> String {
        let mut out = self.0[n].text.clone();
        for k in &self.0[n].kids {
            out += &self.inside(*k);
        }
        out
    }
    fn number(&self, n: usize, name: &str) -> Option<usize> {
        self.attr(n, name)?.trim().parse().ok()
    }
}
/// Closes elements whose end was left out.
fn close_for(d: &Dom, open: &mut Vec<usize>, tag: &str) {
    let (ends, stop): (&[&str], &[&str]) = match tag {
        "li" => (&["li"], &["ul", "ol", "menu", "table"]),
        "dt" | "dd" => (&["dt", "dd"], &["dl", "table"]),
        "td" | "th" => (&["td", "th"], &["tr", "table"]),
        "tr" => (&["tr"], &["table"]),
        "tbody" | "thead" | "tfoot" => (&["tbody", "thead", "tfoot", "colgroup"], &["table"]),
        "option" | "optgroup" => (&["option"], &["select"]),
        "body" => (&["head"], &[]),
        "p" | "div" | "ul" | "ol" | "dl" | "table" | "h1" | "h2" | "h3" | "h4" | "h5" | "h6" | "pre" | "blockquote"
        | "hr" | "form" | "section" | "article" | "header" | "footer" | "main" | "nav" | "aside" | "figure"
        | "address" | "center" | "fieldset" => (&["p"], &["td", "th", "table", "li", "div", "button"]),
        _ => return,
    };
    let last = |names: &[&str]| open.iter().rposition(|n| names.contains(&d.0[*n].tag.as_str()));
    if let Some(i) = last(ends).filter(|i| last(stop).is_none_or(|s| s < *i)) {
        open.truncate(i);
    }
}
/// The attributes up to the end of a tag, and what follows it.
fn attributes(s: &str) -> (Vec<(String, String)>, &str) {
    let mut out: Vec<(String, String)> = vec![];
    let mut rest = s;
    loop {
        rest = rest.trim_start_matches(|c: char| c.is_whitespace() || c == '/');
        if rest.is_empty() {
            return (out, rest);
        }
        if let Some(r) = rest.strip_prefix('>') {
            return (out, r);
        }
        let e = rest
            .char_indices()
            .skip(1)
            .find(|(_, c)| c.is_whitespace() || matches!(c, '=' | '>' | '/'))
            .map_or(rest.len(), |c| c.0);
        let name = rest[..e].to_ascii_lowercase();
        rest = rest[e..].trim_start();
        let mut value = "";
        if let Some(r) = rest.strip_prefix('=') {
            let r = r.trim_start();
            if let Some(q) = r.chars().next().filter(|c| matches!(c, '"' | '\'')) {
                (value, rest) = r[1..].split_once(q).unwrap_or((&r[1..], ""));
            } else {
                let e = r.find(|c: char| c.is_whitespace() || c == '>').unwrap_or(r.len());
                (value, rest) = r.split_at(e);
            }
        }
        if out.len() < 200 && !out.iter().any(|a| a.0 == name) {
            out.push((name, unescape(value)));
        }
    }
}
const LATIN: &str = "nbsp iexcl cent pound curren yen brvbar sect uml copy ordf laquo not shy reg macr deg plusmn sup2 sup3 acute micro para middot cedil sup1 ordm raquo frac14 frac12 frac34 iquest Agrave Aacute Acirc Atilde Auml Aring AElig Ccedil Egrave Eacute Ecirc Euml Igrave Iacute Icirc Iuml ETH Ntilde Ograve Oacute Ocirc Otilde Ouml times Oslash Ugrave Uacute Ucirc Uuml Yacute THORN szlig agrave aacute acirc atilde auml aring aelig ccedil egrave eacute ecirc euml igrave iacute icirc iuml eth ntilde ograve oacute ocirc otilde ouml divide oslash ugrave uacute ucirc uuml yacute thorn yuml";
const GREEK: &str = "Alpha Beta Gamma Delta Epsilon Zeta Eta Theta Iota Kappa Lambda Mu Nu Xi Omicron Pi Rho - Sigma Tau Upsilon Phi Chi Psi Omega - - - - - - - alpha beta gamma delta epsilon zeta eta theta iota kappa lambda mu nu xi omicron pi rho sigmaf sigma tau upsilon phi chi psi omega";
const SIGNS: [(&str, char); 58] = [
    ("amp", '&'),
    ("lt", '<'),
    ("gt", '>'),
    ("quot", '"'),
    ("apos", '\''),
    ("ndash", '–'),
    ("mdash", '—'),
    ("lsquo", '‘'),
    ("rsquo", '’'),
    ("sbquo", '‚'),
    ("ldquo", '“'),
    ("rdquo", '”'),
    ("bdquo", '„'),
    ("dagger", '†'),
    ("Dagger", '‡'),
    ("bull", '•'),
    ("hellip", '…'),
    ("permil", '‰'),
    ("prime", '′'),
    ("Prime", '″'),
    ("lsaquo", '‹'),
    ("rsaquo", '›'),
    ("euro", '€'),
    ("trade", '™'),
    ("larr", '←'),
    ("uarr", '↑'),
    ("rarr", '→'),
    ("darr", '↓'),
    ("harr", '↔'),
    ("rArr", '⇒'),
    ("hArr", '⇔'),
    ("forall", '∀'),
    ("part", '∂'),
    ("exist", '∃'),
    ("empty", '∅'),
    ("isin", '∈'),
    ("notin", '∉'),
    ("prod", '∏'),
    ("sum", '∑'),
    ("minus", '−'),
    ("radic", '√'),
    ("infin", '∞'),
    ("cap", '∩'),
    ("cup", '∪'),
    ("int", '∫'),
    ("asymp", '≈'),
    ("ne", '≠'),
    ("equiv", '≡'),
    ("le", '≤'),
    ("ge", '≥'),
    ("OElig", 'Œ'),
    ("oelig", 'œ'),
    ("Scaron", 'Š'),
    ("scaron", 'š'),
    ("ensp", ' '),
    ("emsp", ' '),
    ("thinsp", ' '),
    ("check", '✓'),
];
fn unescape(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut rest = s;
    while let Some(i) = rest.find('&') {
        out += &rest[..i];
        rest = &rest[i + 1..];
        let e = rest
            .char_indices()
            .take(12)
            .find(|(i, c)| !(c.is_ascii_alphanumeric() || *i == 0 && *c == '#'))
            .map_or(rest.len().min(12), |c| c.0);
        let Some(name) = rest.get(..e) else {
            out.push('&');
            continue;
        };
        let place = |list: &str, first: u32| {
            let i = list.split(' ').position(|n| n == name)?;
            char::from_u32(first + i as u32)
        };
        let ended = rest[e..].starts_with(';');
        let c = if let Some(n) = name.strip_prefix('#') {
            let n = match n.strip_prefix(['x', 'X']) {
                Some(h) => u32::from_str_radix(h, 16),
                None => n.parse(),
            };
            // Numbers from the old Windows character set are still in use.
            const OLD: &str = "€\u{81}‚ƒ„…†‡ˆ‰Š‹Œ\u{8D}Ž\u{8F}\u{90}‘’“”•–—˜™š›œ\u{9D}žŸ";
            n.ok().and_then(|n| match n {
                128..=159 => OLD.chars().nth(n as usize - 128),
                0 => None,
                n => char::from_u32(n),
            })
        } else if ended {
            let sign = SIGNS.iter().find(|s| s.0 == name).map(|s| s.1);
            sign.or_else(|| place(LATIN, 160)).or_else(|| place(GREEK, 0x391))
        } else {
            None
        };
        match c {
            Some(c) => {
                out.push(c);
                rest = &rest[e + ended as usize..];
            }
            None => out.push('&'),
        }
    }
    out + rest
}

#[derive(Debug, Clone, Copy, PartialEq, Default)]
enum Len {
    #[default]
    Auto,
    Pt(f64),
    Share(f64),
}
impl Len {
    fn of(self, room: Option<f64>) -> Option<f64> {
        match self {
            Self::Pt(v) => Some(v),
            Self::Share(s) => room.map(|r| r * s),
            Self::Auto => None,
        }
    }
    fn read(v: &str, em: f64) -> Option<Self> {
        if v == "auto" || v == "none" {
            return Some(Self::Auto);
        }
        if let Some(p) = v.strip_suffix('%') {
            return Some(Self::Share(
                p.trim().parse::<f64>().ok()?.clamp(-1000.0, 1000.0) / 100.0,
            ));
        }
        length(v, em, REM).map(Self::Pt)
    }
}
#[derive(Debug, Clone, Copy, PartialEq)]
enum Show {
    Inline,
    Block,
    Item,
    Table,
    /// Children beside each other.
    Beside,
    Grid,
    None,
}
/// How an element looks. The first part is passed on to what is inside it.
#[derive(Clone)]
struct Style {
    look: Look,
    /// The element of the reading structure that what is inside belongs to.
    node: usize,
    align: Align,
    /// Blocks inside are placed like the text.
    place: Align,
    indent: f64,
    line: Option<(f64, bool)>,
    /// Height of lines as a multiple of the usual one.
    times: Option<f64>,
    pre: bool,
    nowrap: bool,
    upper: u8,
    mark: Rc<str>,
    hidden: bool,
    names: Rc<HashMap<String, String>>,
    /// The colour behind the text, and whether the letters stand out against it by themselves.
    ground: Option<Rgb>,
    auto: bool,
    // From here on for the element alone.
    show: Show,
    margin: [Len; 4],
    pad: [Len; 4],
    edges: [(f64, Option<Rgb>, Option<Rule>); 4],
    back: Option<(Rgb, f64)>,
    w: Len,
    most: Len,
    h: Len,
    float: Option<bool>,
    valign: Option<f64>,
    before: bool,
    after: bool,
    keep: bool,
    whole: bool,
    joined: bool,
    spacing: Option<f64>,
    gap: f64,
    columns: String,
    wraps: bool,
    down: bool,
    spread: bool,
    grow: bool,
    /// Tab stops and the distance between the usual ones, for formats that have them.
    tabs: Rc<Vec<Tab>>,
    tab: f64,
    /// Its name, if there is no room between paragraphs of the same style.
    like: Rc<str>,
    turn: i32,
    /// Marks for text that is divided by the page, and for lines that go on.
    flows: Option<Rgb>,
    hook: Option<Rgb>,
}
impl Style {
    fn first() -> Self {
        Self {
            look: Look {
                size: REM,
                ..Default::default()
            },
            node: tags::NONE,
            align: Align::Start,
            place: Align::Start,
            indent: 0.0,
            line: None,
            times: None,
            pre: false,
            nowrap: false,
            upper: 0,
            mark: "disc".into(),
            hidden: false,
            names: Rc::default(),
            ground: None,
            auto: false,
            show: Show::Inline,
            margin: [Len::Pt(0.0); 4],
            pad: [Len::Pt(0.0); 4],
            edges: [(2.25, None, None); 4],
            back: None,
            w: Len::Auto,
            most: Len::Auto,
            h: Len::Auto,
            float: None,
            valign: None,
            before: false,
            after: false,
            keep: false,
            whole: false,
            joined: false,
            spacing: None,
            gap: 0.0,
            columns: String::new(),
            wraps: false,
            down: false,
            spread: false,
            grow: false,
            tabs: Rc::default(),
            tab: 36.0,
            like: "".into(),
            turn: 0,
            flows: None,
            hook: None,
        }
    }
    fn inside(&self) -> Self {
        Self {
            look: self.look.clone(),
            node: self.node,
            mark: self.mark.clone(),
            names: self.names.clone(),
            ground: self.ground,
            auto: self.auto,
            align: self.align,
            place: self.place,
            indent: self.indent,
            line: self.line,
            times: self.times,
            pre: self.pre,
            nowrap: self.nowrap,
            upper: self.upper,
            hidden: self.hidden,
            joined: self.joined,
            spacing: self.spacing,
            ..Self::first()
        }
    }
    fn edge(&self, i: usize) -> Option<Edge> {
        let (w, c, r) = self.edges[i];
        let rule = r.filter(|r| *r != Rule::None && w > 0.0)?;
        Some(Edge {
            width: w,
            colour: c.unwrap_or(self.look.colour),
            rule,
            gap: 0.0,
        })
    }
    fn framed(&self) -> bool {
        (0..4).any(|i| self.edge(i).is_some())
    }
}
/// Where text goes: indents, and the room between them where it is known.
#[derive(Clone, Copy)]
struct Spot {
    left: f64,
    right: f64,
    room: Option<f64>,
    boxes: usize,
}
struct Reader<'a> {
    dom: &'a Dom,
    ink: &'a mut Ink,
    browser: Sheet,
    own: Sheet,
    fonts: HashMap<String, Rc<str>>,
    /// Waits for the next line of text: places, floating pictures and the sign of a list item.
    waiting: Vec<Piece>,
    sign: Option<(String, Look, bool)>,
    new_page: bool,
    line: Vec<Piece>,
    space: bool,
    /// The marked size of paper of the page itself.
    tall: f64,
    /// Tables whose columns stand in several tables below each other, by their number.
    wholes: HashMap<usize, Whole>,
}
/// What the parts of a divided table share in the reading structure.
#[derive(Default)]
struct Whole {
    node: usize,
    rows: Vec<usize>,
    /// Columns that were read.
    columns: Vec<usize>,
}

/// `paper` is width, height and margin. Without it the page says what it wants, or gets A4.
pub fn read(src: &str, paper: Option<[f64; 3]>, ink: &mut Ink) -> Result<Story> {
    let dom = Dom::read(src)?;
    let wide = paper.map_or(480.0, |p| p[0] - 2.0 * p[2]) / 0.75;
    let mut own = Sheet::default();
    for n in 0..dom.0.len() {
        if dom.tag(n) == "style" {
            own.add(&dom.inside(n), wide);
        }
    }
    let mut section = Section {
        w: 595.28,
        h: 841.89,
        margin: [56.7; 4],
        ..Default::default()
    };
    match paper {
        Some([w, h, m]) => (section.w, section.h, section.margin) = (w, h, [m; 4]),
        None => ask(&own.page, &mut section),
    }
    fill(&dom, own, &mut section, ink)?;
    Ok(Story {
        sections: vec![section],
        collapse: true,
        ..Default::default()
    })
}
/// The same for a page whose size and margins are known, with a style of its own.
pub fn section(src: &str, css: &str, mut section: Section, ink: &mut Ink) -> Result<Section> {
    let dom = Dom::read(src)?;
    let mut own = Sheet::default();
    own.add(css, (section.w - section.margin[1] - section.margin[3]) / 0.75);
    fill(&dom, own, &mut section, ink)?;
    Ok(section)
}
fn fill(dom: &Dom, own: Sheet, section: &mut Section, ink: &mut Ink) -> Result<()> {
    let room = section.w - section.margin[1] - section.margin[3];
    let tall = section.h - section.margin[0] - section.margin[2];
    let (blocks, back) = Reader::new(dom, own, tall, ink).all(room)?;
    section.back = back.filter(|b| *b != [255; 3]);
    section.blocks = blocks;
    Ok(())
}
/// Text of another format, written as HTML with a few tags of its own, in a room of a known size.
pub fn blocks(src: &str, room: f64, tall: f64, ink: &mut Ink) -> Result<Vec<Block>> {
    let dom = Dom::read(src)?;
    let r = Reader::new(&dom, Sheet::default(), tall.max(40.0), ink).all(room.max(20.0))?;
    Ok(r.0)
}
fn ask(page: &[(String, String)], s: &mut Section) {
    for (k, v) in page {
        match k.as_str() {
            "size" => {
                let mut size: Vec<f64> = v.split_whitespace().filter_map(|v| length(v, REM, REM)).collect();
                for w in v.split_whitespace() {
                    match w.to_ascii_lowercase().as_str() {
                        "a3" => size = vec![841.89, 1190.55],
                        "a4" => size = vec![595.28, 841.89],
                        "a5" => size = vec![419.53, 595.28],
                        "letter" => size = vec![612.0, 792.0],
                        "legal" => size = vec![612.0, 1008.0],
                        _ => {}
                    }
                }
                let (w, h) = match size[..] {
                    [w, h, ..] => (w, h),
                    [w] => (w, w),
                    _ => (s.w, s.h),
                };
                let turn = v.contains("landscape") && w < h || v.contains("portrait") && w > h;
                let (w, h) = if turn { (h, w) } else { (w, h) };
                if (100.0..14_400.0).contains(&w) && (100.0..14_400.0).contains(&h) {
                    (s.w, s.h) = (w, h);
                }
            }
            "margin" => {
                let v: Vec<f64> = v.split_whitespace().filter_map(|v| length(v, REM, REM)).collect();
                if !v.is_empty() {
                    s.margin = four(&v);
                }
            }
            _ => {
                let sides = ["margin-top", "margin-right", "margin-bottom", "margin-left"];
                if let (Some(i), Some(v)) = (sides.iter().position(|s| s == k), length(v, REM, REM)) {
                    s.margin[i] = v;
                }
            }
        }
    }
    s.margin = s.margin.map(|m| m.max(0.0));
    if s.w - s.margin[1] - s.margin[3] < 72.0 || s.h - s.margin[0] - s.margin[2] < 72.0 {
        s.margin = [(s.w.min(s.h) / 10.0).min(56.7); 4];
    }
}
/// Values for all sides from one to four of them: top, right, bottom, left.
fn four<T: Copy>(v: &[T]) -> [T; 4] {
    let g = |i: usize, j: usize| *v.get(i).or(v.get(j)).unwrap_or(&v[0]);
    [v[0], g(1, 0), g(2, 0), g(3, 1)]
}
fn over(b: (Rgb, f64), under: Rgb) -> Rgb {
    std::array::from_fn(|i| (b.0[i] as f64 * b.1 + under[i] as f64 * (1.0 - b.1)).round() as u8)
}
fn rule(v: &str) -> Option<Rule> {
    Some(match v {
        "none" | "hidden" => Rule::None,
        "solid" | "inset" | "outset" | "groove" | "ridge" => Rule::Single,
        "double" => Rule::Double,
        "dotted" => Rule::Dotted,
        "dashed" => Rule::Dashed,
        "wavy" => Rule::Wavy,
        _ => return None,
    })
}
fn thickness(v: &str, em: f64) -> Option<f64> {
    match v {
        "thin" => Some(0.75),
        "medium" => Some(2.25),
        "thick" => Some(3.75),
        v => length(v, em, REM).map(|v| v.clamp(0.0, 100.0)),
    }
}

impl<'a> Reader<'a> {
    fn new(dom: &'a Dom, own: Sheet, tall: f64, ink: &'a mut Ink) -> Self {
        let mut browser = Sheet::default();
        browser.add(BROWSER, 640.0);
        Self {
            dom,
            ink,
            browser,
            own,
            tall,
            fonts: HashMap::new(),
            waiting: vec![],
            sign: None,
            new_page: false,
            line: vec![],
            space: true,
            wholes: HashMap::new(),
        }
    }
    /// The element of the reading structure that a part of the page is, inside another.
    fn element(&mut self, n: usize, up: usize, mark: &str) -> usize {
        let d = self.dom;
        let Some(t) = self.ink.tags.as_mut().filter(|_| up != tags::NONE) else {
            return up;
        };
        if let Some(l) = d.number(n, "x-at") {
            t.line = l;
        }
        let tag = d.tag(n);
        let lang = d.attr(n, "lang");
        let role = match d.attr(n, "x-role") {
            // Only a line on the page.
            Some("-") => return up,
            Some(r) => tags::named(r),
            None => match tags::role(tag) {
                // A line of code.
                Some("P") if t.role(up) == "Code" => "Span",
                Some("Code") if t.role(up) == "Code" => return up,
                Some("Link") if d.attr(n, "href").is_none() => return up,
                // Rows and cells are found by their table.
                Some("THead" | "TBody" | "TFoot" | "TR" | "TH" | "TD") => return up,
                Some(r) => r,
                None if tag == "li" => "LI",
                None if tag == "dt" => {
                    let i = t.open(up, "LI");
                    return t.open(i, "Lbl");
                }
                None if tag == "dd" => {
                    let i = t.last(up, "LI").unwrap_or_else(|| t.open(up, "LI"));
                    return t.open(i, "LBody");
                }
                None if lang.is_some() && is_block(tag) => "Div",
                None if lang.is_some() => "Span",
                None => return up,
            },
        };
        let up = if tag == "pre" { t.open(up, "P") } else { up };
        let own = t.open(up, role);
        if role == "L" {
            let kind = match mark {
                "none" => "None",
                "disc" => "Disc",
                "circle" => "Circle",
                "square" => "Square",
                "lower-alpha" | "lower-latin" => "LowerAlpha",
                "upper-alpha" | "upper-latin" => "UpperAlpha",
                "lower-roman" => "LowerRoman",
                "upper-roman" => "UpperRoman",
                _ => "Decimal",
            };
            t.more(own, "List", "ListNumbering", name(kind));
        }
        if let Some(l) = lang {
            t.lang(own, l);
        }
        own
    }
    /// How words inside an element look, with their place in the reading structure.
    fn look(&mut self, st: &Style, words: &str) -> Rc<Look> {
        Rc::new(Look {
            tag: self.ink.said(st.node, words),
            ..st.look.clone()
        })
    }
    /// The whole page, and the colour behind it.
    fn all(mut self, room: f64) -> Result<(Vec<Block>, Option<Rgb>)> {
        let dom = self.dom;
        let spot = Spot {
            left: 0.0,
            right: 0.0,
            room: Some(room),
            boxes: 0,
        };
        let mut out = vec![];
        let mut back = None;
        // The colour behind the page belongs to the page itself, whose margins are those of the paper.
        let mut base = Style::first();
        base.node = self.ink.tags.as_ref().map_or(tags::NONE, |t| t.now);
        let mut from = 0;
        for tag in ["html", "body"] {
            if let Some(n) = dom.0[from].kids.iter().copied().find(|k| dom.tag(*k) == tag) {
                let st = self.style(n, &base);
                back = st.back.map(|b| over(b, [255; 3])).or(back);
                base = st;
                from = n;
            }
        }
        let start = if dom.tag(from) == "body" { from } else { 0 };
        base.back = None;
        self.kids(&dom.0[start].kids, &base, spot, &mut out)?;
        self.flush(&base, spot, &mut out);
        if !self.waiting.is_empty() || out.is_empty() {
            let pieces = std::mem::take(&mut self.waiting);
            out.push(Block::Para(Rc::new(Para {
                pieces,
                ..Default::default()
            })));
        }
        Ok((out, back))
    }
    fn style(&mut self, n: usize, up: &Style) -> Style {
        let mut s = up.inside();
        let d = self.dom;
        let mut list = self.browser.of(d, n);
        self.hints(n, &mut list);
        list.extend(self.own.of(d, n));
        list.extend(declarations(d.attr(n, "style").unwrap_or("")));
        // Strong declarations win, and the size of the letters is needed first.
        list.sort_by_key(|x| x.2);
        if list.iter().any(|x| x.0.starts_with("--")) {
            let mut names = (*s.names).clone();
            for (k, v, _) in list.iter().filter(|x| x.0.starts_with("--")) {
                if names.len() < 5_000 {
                    names.insert(k.clone(), v.clone());
                }
            }
            s.names = Rc::new(names);
        }
        for (_, v, _) in &mut list {
            for _ in 0..20 {
                let Some(i) = v.find("var(") else { break };
                let e = v[i + 4..].find([',', ')']).map_or(v.len(), |e| i + 4 + e);
                let mut deep = 1;
                let end = v[i + 4..].char_indices().find(|(_, c)| {
                    deep += (*c == '(') as i32 - (*c == ')') as i32;
                    deep == 0
                });
                let end = end.map_or(v.len(), |x| i + 4 + x.0);
                let other = v.get(e + 1..end).unwrap_or("").to_owned();
                let put = s.names.get(v[i + 4..e].trim()).cloned().unwrap_or(other);
                if v.len() + put.len() > 100_000 {
                    break;
                }
                *v = format!("{}{put}{}", &v[..i], v.get(end + 1..).unwrap_or(""));
            }
        }
        for (k, v, _) in &list {
            match k.as_str() {
                "font-size" => self.size(&mut s, up, v),
                "font" => {
                    let mut p = split(v, ',');
                    let first: Vec<&str> = p[0].split_whitespace().collect();
                    let is = |t: &&str| t.starts_with(|c: char| c.is_ascii_digit() || c == '.') && !t.ends_with("00");
                    let Some(i) = first.iter().position(is) else { continue };
                    (s.look.bold, s.look.italic) = (false, false);
                    for t in &first[..i] {
                        self.set(&mut s, up, "font-weight", t);
                        self.set(&mut s, up, "font-style", t);
                    }
                    let (size, line) = first[i].split_once('/').unwrap_or((first[i], ""));
                    self.size(&mut s, up, size);
                    self.set(&mut s, up, "line-height", line);
                    let name = first[i + 1..].join(" ");
                    p[0] = &name;
                    let family = p.join(",");
                    self.set(&mut s, up, "font-family", &family);
                }
                _ => {}
            }
        }
        for (k, v, _) in &list {
            if !matches!(k.as_str(), "font-size" | "font") && !k.starts_with("--") {
                self.set(&mut s, up, k, v);
            }
        }
        s.ground = s.back.map(|b| over(b, [255; 3])).or(s.ground);
        if s.auto {
            s.look.colour = if s.ground.is_some_and(dark) { [255; 3] } else { [0; 3] };
        }
        if let Some(v) = d.attr(n, "dir") {
            s.look.rtl = v.eq_ignore_ascii_case("rtl");
        }
        s
    }
    fn size(&self, s: &mut Style, up: &Style, v: &str) {
        let now = up.look.size;
        let v = match v.trim().to_ascii_lowercase().as_str() {
            "xx-small" => 6.75,
            "x-small" => 7.5,
            "small" => 9.75,
            "medium" => REM,
            "large" => 13.5,
            "x-large" => 18.0,
            "xx-large" => 24.0,
            "xxx-large" => 36.0,
            "smaller" => now / 1.2,
            "larger" => now * 1.2,
            v => match Len::read(v, now) {
                Some(Len::Pt(v)) => v,
                Some(Len::Share(p)) => p * now,
                // The middle of a size that follows the window.
                _ if v.starts_with("clamp(") => {
                    let p = split(v[6..].trim_end_matches(')'), ',');
                    match length(p[p.len() - 1], now, REM) {
                        Some(v) => v,
                        None => return,
                    }
                }
                _ => return,
            },
        };
        s.look.size = v.clamp(0.0, 1_000.0);
    }
    /// What older pages say with attributes.
    fn hints(&self, n: usize, out: &mut Vec<(String, String, bool)>) {
        let d = self.dom;
        let mut put = |k: &str, v: String| out.push((k.into(), v, false));
        let long = |v: &str| {
            let v = v.trim();
            if v.ends_with('%') {
                v.to_owned()
            } else {
                format!("{}px", v.trim_end_matches("px"))
            }
        };
        let shade = |v: &str| {
            let hex = v.len() == 6 && v.bytes().all(|b| b.is_ascii_hexdigit());
            if hex {
                format!("#{v}")
            } else {
                v.to_owned()
            }
        };
        let tag = d.tag(n);
        for (k, v) in &d.0[n].attrs {
            match (k.as_str(), tag) {
                ("bgcolor", _) => put("background-color", shade(v)),
                ("text", "body") | ("color", "font") => put("color", shade(v)),
                ("face", "font") => put("font-family", v.clone()),
                ("size", "font") => {
                    let i = v.trim().parse::<i32>().unwrap_or(3);
                    let i = if v.trim().starts_with(['+', '-']) { 3 + i } else { i };
                    let sizes = [
                        "x-small",
                        "small",
                        "medium",
                        "large",
                        "x-large",
                        "xx-large",
                        "xxx-large",
                    ];
                    put("font-size", sizes[(i.clamp(1, 7) - 1) as usize].into());
                }
                ("width", "table" | "td" | "th" | "col" | "img" | "hr") => put("width", long(v)),
                ("height", "td" | "th" | "tr" | "img" | "table") => put("height", long(v)),
                ("align", "table") => match v.to_ascii_lowercase().as_str() {
                    "center" => {
                        put("margin-left", "auto".into());
                        put("margin-right", "auto".into());
                    }
                    "right" => put("margin-left", "auto".into()),
                    _ => {}
                },
                ("align", "img") => put("float", v.to_ascii_lowercase()),
                ("align", "div") => put("text-align", format!("-{}", v.to_ascii_lowercase())),
                ("align", _) => put("text-align", v.to_ascii_lowercase()),
                ("valign", _) => put("vertical-align", v.to_ascii_lowercase()),
                ("nowrap", _) => put("white-space", "nowrap".into()),
                ("hidden", _) => put("display", "none".into()),
                ("cellspacing", "table") => put("border-spacing", long(v)),
                ("type", "ol" | "ul" | "li") => put(
                    "list-style-type",
                    match v.as_str() {
                        "1" => "decimal".into(),
                        "a" => "lower-alpha".into(),
                        "A" => "upper-alpha".into(),
                        "i" => "lower-roman".into(),
                        "I" => "upper-roman".into(),
                        v => v.to_ascii_lowercase(),
                    },
                ),
                _ => {}
            }
        }
        // The outer lines and the padding of cells are written on the table.
        if matches!(tag, "td" | "th" | "table") {
            let mut at = Some(n);
            while let Some(t) = at.filter(|t| d.tag(*t) != "table") {
                at = d.parent(t);
            }
            let Some(t) = at else { return };
            if let Some(b) = d.attr(t, "border").filter(|b| *b != "0") {
                let w = if tag == "table" {
                    b.parse().unwrap_or(1.0)
                } else {
                    1.0f64
                };
                put("border", format!("{w}px solid #808080"));
            }
            if tag != "table" {
                put("padding", d.attr(t, "cellpadding").map_or("1px".into(), long));
            }
        }
    }
    fn family(&mut self, list: &str) -> Option<Rc<str>> {
        if let Some(f) = self.fonts.get(list) {
            return Some(f.clone());
        }
        let names: Vec<&str> = split(list, ',')
            .into_iter()
            .map(|n| n.trim_matches(['"', '\'', ' ']))
            .collect();
        let known = |n: &str| match n.to_ascii_lowercase().as_str() {
            "sans-serif" | "system-ui" | "-apple-system" | "blinkmacsystemfont" | "ui-sans-serif" | "helvetica"
            | "helvetica neue" => Some("Arial".to_owned()),
            "serif" | "ui-serif" | "times" => Some("Times New Roman".to_owned()),
            "monospace" | "ui-monospace" | "courier" => Some("Courier New".to_owned()),
            "arial" | "times new roman" | "courier new" => Some(n.to_owned()),
            "" => None,
            _ => {
                let has =
                    ff_pdf::font::installed(n, false, false, "").or_else(|| ff_pdf::font::twin(n, false, false, ""));
                has.map(|_| n.to_owned())
            }
        };
        let f = names.iter().take(20).find_map(|n| known(n));
        let f: Rc<str> = f
            .or_else(|| names.first().filter(|n| !n.is_empty()).map(|n| (*n).to_owned()))?
            .into();
        self.fonts.insert(list.to_owned(), f.clone());
        Some(f)
    }
    fn set(&mut self, s: &mut Style, up: &Style, k: &str, v: &str) {
        let em = s.look.size;
        let low = v.to_ascii_lowercase();
        let v = if low == "inherit" { "inherit" } else { v };
        let sides = |v: &str| -> Option<[Len; 4]> {
            let v: Vec<Len> = split(v, ' ')
                .into_iter()
                .filter(|v| !v.is_empty())
                .map(|v| Len::read(v, em))
                .collect::<Option<_>>()?;
            (!v.is_empty()).then(|| four(&v))
        };
        let side = |k: &str| ["top", "right", "bottom", "left"].iter().position(|s| k.contains(s));
        match k {
            "display" => {
                s.show = match low.split_whitespace().next().unwrap_or("") {
                    "none" => Show::None,
                    "inline" | "inline-block" | "contents" | "ruby" => Show::Inline,
                    "list-item" => Show::Item,
                    "table" | "inline-table" => Show::Table,
                    "flex" | "inline-flex" => Show::Beside,
                    "grid" => Show::Grid,
                    _ => Show::Block,
                }
            }
            "color" => {
                if let Some((c, a)) = colour(v) {
                    (s.look.colour, s.look.alpha) = (c, a);
                } else if v == "inherit" {
                    s.look.colour = up.look.colour;
                }
            }
            "background" | "background-color" => {
                let mut c = colour(v);
                for p in split(v, ' ') {
                    c = c.or_else(|| colour(p));
                }
                if low.contains("url(") {
                    self.ink.miss("pictures behind the text");
                } else if let Some(i) = low.find("gradient(") {
                    // The first colour stands for all.
                    c = c.or_else(|| split(&low[i + 9..], ',').iter().find_map(|p| colour(split(p, ' ')[0])));
                    self.ink.miss("changing colours behind the text");
                }
                if c.is_some() || k == "background" {
                    s.back = c.filter(|c| c.1 > 0.0);
                }
            }
            "background-image" if low.contains("url(") => self.ink.miss("pictures behind the text"),
            "font-weight" => match low.as_str() {
                "bold" | "bolder" => s.look.bold = true,
                "normal" | "lighter" => s.look.bold = false,
                v => {
                    if let Ok(w) = v.parse::<f64>() {
                        s.look.bold = w >= 600.0;
                    }
                }
            },
            "font-style" => match low.as_str() {
                "normal" => s.look.italic = false,
                v if v.starts_with("italic") || v.starts_with("oblique") => s.look.italic = true,
                _ => {}
            },
            "font-family" => {
                if let Some(f) = self.family(v) {
                    s.look.family = f;
                }
            }
            "font-variant" | "font-variant-caps" if low.contains("small-caps") => s.look.caps = Caps::Small,
            "text-transform" => {
                s.look.caps = if low == "uppercase" { Caps::All } else { Caps::None };
                s.upper = match low.as_str() {
                    "lowercase" => 1,
                    "capitalize" => 2,
                    _ => 0,
                };
            }
            "text-decoration" | "text-decoration-line" => {
                let kind = low.split_whitespace().find_map(rule).unwrap_or(Rule::Single);
                if low.contains("none") {
                    (s.look.under, s.look.strike) = (Rule::None, Rule::None);
                }
                if low.contains("underline") {
                    s.look.under = kind;
                }
                if low.contains("line-through") {
                    s.look.strike = kind;
                }
            }
            "letter-spacing" => s.look.spacing = length(v, em, REM).unwrap_or(0.0),
            "line-height" => {
                if let Ok(n) = v.parse::<f64>() {
                    s.line = Some((n.clamp(0.0, 20.0), true));
                } else {
                    s.line = match Len::read(v, em) {
                        Some(Len::Pt(l)) => Some((l.max(0.0), false)),
                        Some(Len::Share(p)) => Some((p.max(0.0) * em, false)),
                        _ if low == "normal" => None,
                        _ => s.line,
                    };
                }
            }
            "text-align" => {
                let a = match low.trim_start_matches('-') {
                    "center" => Align::Centre,
                    "justify" => Align::Justify,
                    "right" if s.look.rtl => Align::Start,
                    "left" if s.look.rtl => Align::End,
                    "right" | "end" => Align::End,
                    "left" | "start" => Align::Start,
                    _ => return,
                };
                s.align = a;
                s.place = if low.starts_with('-') { a } else { s.place };
            }
            "direction" => s.look.rtl = low == "rtl",
            "text-indent" => s.indent = length(v, em, REM).unwrap_or(0.0),
            "white-space" => {
                s.pre = low.starts_with("pre") && low != "pre-line";
                s.nowrap = low == "nowrap";
            }
            "visibility" => s.hidden = low != "visible",
            "opacity" => {
                if low.parse::<f64>() == Ok(0.0) {
                    s.hidden = true;
                }
            }
            "list-style" | "list-style-type" => {
                for w in low.split_whitespace().filter(|w| !matches!(*w, "inside" | "outside")) {
                    s.mark = w.into();
                }
            }
            "margin" => s.margin = sides(v).unwrap_or(s.margin),
            "margin-inline" => {
                if let Some(v) = sides(v) {
                    (s.margin[1], s.margin[3]) = (v[0], v[0]);
                }
            }
            "padding" => s.pad = sides(v).unwrap_or(s.pad),
            "border-collapse" => s.joined = low == "collapse",
            "border-spacing" => s.spacing = low.split_whitespace().next().and_then(|v| length(v, em, REM)),
            "width" => s.w = Len::read(v, em).unwrap_or(s.w),
            "max-width" => s.most = Len::read(v, em).unwrap_or(s.most),
            "height" | "min-height" => s.h = Len::read(v, em).unwrap_or(s.h),
            "float" => {
                s.float = match low.as_str() {
                    "left" => Some(false),
                    "right" => Some(true),
                    _ => None,
                }
            }
            "position" if matches!(low.as_str(), "absolute" | "fixed") => {
                self.ink.miss("free places of parts of the page");
            }
            "transform" if low != "none" => self.ink.miss("turned or moved parts"),
            "vertical-align" => {
                match low.as_str() {
                    "sub" => s.look.rise -= up.look.size * 0.2,
                    "super" => s.look.rise += up.look.size * 0.33,
                    _ => {}
                }
                s.valign = match low.as_str() {
                    "top" => Some(0.0),
                    "middle" => Some(0.5),
                    "bottom" => Some(1.0),
                    _ => None,
                };
            }
            "page-break-before" | "break-before" => {
                s.before = matches!(low.as_str(), "always" | "page" | "left" | "right")
            }
            "page-break-after" | "break-after" => {
                s.after = matches!(low.as_str(), "always" | "page" | "left" | "right");
                s.keep = low == "avoid";
            }
            "page-break-inside" | "break-inside" => s.whole = low.starts_with("avoid"),
            "-times" => s.times = v.parse().ok(),
            "-auto" => s.auto = low == "true",
            "-like" => s.like = v.into(),
            "-flows" => s.flows = colour(v).map(|c| c.0),
            "-hook" => s.hook = colour(v).map(|c| c.0),
            "-turn" => s.turn = v.parse().unwrap_or(0),
            "-tab" => s.tab = length(v, em, REM).unwrap_or(s.tab),
            "-tabs" => {
                let read = |t: &str| {
                    let mut p = t.split('|');
                    Some(Tab {
                        at: length(p.next()?, em, REM)?,
                        stop: match p.next()? {
                            "right" => Stop::Right,
                            "center" => Stop::Centre,
                            "char" => Stop::Decimal,
                            _ => Stop::Left,
                        },
                        leader: p.next().and_then(|l| l.chars().next()),
                    })
                };
                s.tabs = Rc::new(v.split(',').filter_map(read).take(200).collect());
            }
            "gap" | "grid-gap" | "column-gap" => {
                s.gap = low
                    .split_whitespace()
                    .last()
                    .and_then(|v| length(v, em, REM))
                    .unwrap_or(0.0)
                    .max(0.0);
            }
            "grid-template-columns" => s.columns = low,
            "flex-wrap" | "flex-flow" | "flex-direction" => {
                s.wraps |= low.split_whitespace().any(|w| w.starts_with("wrap"));
                s.down |= low.contains("column");
            }
            "justify-content" => s.spread = low.starts_with("space"),
            "flex" | "flex-grow" => s.grow = !matches!(low.split_whitespace().next(), Some("0" | "none" | "initial")),
            _ if k.starts_with("margin-") => {
                if let (Some(i), Some(v)) = (side(k), Len::read(v, em)) {
                    s.margin[i] = v;
                }
            }
            _ if k.starts_with("padding-") => {
                if let (Some(i), Some(v)) = (side(k), Len::read(v, em)) {
                    s.pad[i] = v;
                }
            }
            _ if k.starts_with("border") && !k.contains("radius") && !k.contains("image") => {
                let part = k.rsplit('-').next().unwrap_or("");
                let words: Vec<&str> = split(&low, ' ').into_iter().filter(|w| !w.is_empty()).collect();
                for i in 0..4 {
                    if side(k).is_some_and(|s| s != i) {
                        continue;
                    }
                    if matches!(part, "width" | "style" | "color") {
                        let Some(first) = words.first() else { continue };
                        let v = four(&words)[i];
                        let v = if side(k).is_some() { first } else { v };
                        match part {
                            "width" => s.edges[i].0 = thickness(v, em).unwrap_or(s.edges[i].0),
                            "style" => s.edges[i].2 = rule(v),
                            _ => s.edges[i].1 = colour(v).filter(|c| c.1 > 0.0).map(|c| over(c, [255; 3])),
                        }
                        continue;
                    }
                    let mut e = (2.25, None, None);
                    for w in &words {
                        if let Some(r) = rule(w) {
                            e.2 = Some(r);
                        } else if let Some(t) = thickness(w, em) {
                            e.0 = t;
                        } else if let Some(c) = colour(w) {
                            e.1 = Some(over(c, [255; 3]));
                            if c.1 == 0.0 {
                                e.0 = 0.0;
                            }
                        }
                    }
                    s.edges[i] = e;
                }
            }
            _ => {}
        }
    }

    fn kids(&mut self, kids: &[usize], st: &Style, at: Spot, out: &mut Vec<Block>) -> Result<()> {
        for k in kids {
            self.node(*k, st, st, at, out)?;
        }
        Ok(())
    }
    /// `around` is the block a line of text belongs to, `up` the element right outside.
    fn node(&mut self, n: usize, up: &Style, around: &Style, at: Spot, out: &mut Vec<Block>) -> Result<()> {
        let d = self.dom;
        let tag = d.tag(n);
        if tag.is_empty() {
            if !up.hidden {
                self.words(&d.0[n].text, up);
            }
            return Ok(());
        }
        let mut st = self.style(n, up);
        if st.show == Show::None {
            return Ok(());
        }
        let name = d.attr(n, "id").or_else(|| d.attr(n, "name").filter(|_| tag == "a"));
        if let Some(i) = name.filter(|i| i.len() < 500) {
            self.waiting.push(Piece::Place(format!("#{i}")));
        }
        if let Some(h) = d.attr(n, "href").filter(|_| matches!(tag, "a" | "x-a")) {
            let h = h.trim();
            st.look.link = Some(Rc::new(match h.strip_prefix('#') {
                Some(_) => Target::Place(h.to_owned()),
                None => Target::Web(h.to_owned()),
            }));
        }
        match tag {
            "br" => {
                if up.node != tags::NONE {
                    // Nobody sees it, but words of two lines are not one.
                    let look = self.look(up, " ");
                    self.line.push(Piece::Text(" ".into(), look));
                }
                self.line.push(Piece::Break(Rc::new(up.look.clone())));
                self.space = true;
                return Ok(());
            }
            "img" => {
                self.picture(n, &st, at);
                return Ok(());
            }
            "input" => {
                let v = d.attr(n, "value").unwrap_or("");
                match d.attr(n, "type").unwrap_or("text") {
                    "hidden" | "image" | "file" | "password" | "range" | "color" => {}
                    "checkbox" | "radio" => {
                        let on = d.attr(n, "checked").is_some();
                        self.words(if on { "[x] " } else { "[ ] " }, &st);
                    }
                    _ => self.words(v, &st),
                }
                return Ok(());
            }
            "select" => {
                let mut all = vec![n];
                let mut found: Vec<usize> = vec![];
                while let Some(k) = all.pop() {
                    if d.tag(k) == "option" {
                        found.push(k);
                    }
                    all.extend(d.0[k].kids.iter().rev());
                }
                let first = found
                    .iter()
                    .find(|k| d.attr(**k, "selected").is_some())
                    .or(found.first());
                if let Some(k) = first {
                    self.words(&d.inside(*k), &st);
                }
                return Ok(());
            }
            "x-tab" => {
                self.line.push(Piece::Tab(Rc::new(up.look.clone())));
                self.space = false;
                return Ok(());
            }
            "x-s" => {
                let n = d.number(n, "n").unwrap_or(1).min(1000);
                let look = self.look(up, " ");
                self.line.push(Piece::Text(" ".repeat(n), look));
                self.space = false;
                return Ok(());
            }
            "x-page" | "x-pages" | "x-section" => {
                let what = match tag {
                    "x-page" => Number::Page,
                    "x-pages" => Number::Pages,
                    _ => Number::Section,
                };
                let look = self.look(up, "");
                self.line.push(Piece::Number(what, look));
                self.space = false;
                return Ok(());
            }
            "x-ref" => {
                let what = Number::PageOf(
                    format!("#{}", d.attr(n, "to").unwrap_or("")),
                    d.attr(n, "was").unwrap_or("").to_owned(),
                );
                // What it says of itself is for a drawing that takes its place.
                let look = if d.attr(n, "x-role").is_some() {
                    let tag = self.element(n, up.node, "");
                    if let Some(t) = &mut self.ink.tags {
                        t.alt(tag, d.attr(n, "alt").unwrap_or(""));
                    }
                    Rc::new(Look { tag, ..up.look.clone() })
                } else {
                    self.look(up, "")
                };
                self.line.push(Piece::Number(what, look));
                self.space = false;
                return Ok(());
            }
            "x-note" => {
                let label = d.attr(n, "label").unwrap_or("").to_owned();
                let mut look = up.look.clone();
                look.rise += look.size * 0.33;
                look.size *= 0.6;
                let count = d.number(n, "n").unwrap_or(0);
                let own = if label.is_empty() {
                    up.node
                } else {
                    self.ink.element(up.node, "Reference")
                };
                if let Some(t) = &mut self.ink.tags {
                    t.note(count, own);
                }
                look.tag = if label.is_empty() {
                    tags::NONE
                } else {
                    self.ink.said(own, &label)
                };
                self.line.push(Piece::Note(count, label, Rc::new(look)));
                self.space = false;
                return Ok(());
            }
            "svg" | "canvas" => {
                self.ink.miss("drawings");
                return Ok(());
            }
            "video" | "audio" => {
                self.ink.miss("films and sounds");
                return Ok(());
            }
            "math" => self.ink.miss("the layout of equations"),
            _ => {}
        }
        if st.show == Show::Inline {
            st.node = self.element(n, up.node, "");
            let block = |k: &usize| !d.0[*k].tag.is_empty() && is_block(d.tag(*k));
            if st.float.is_none() || !d.0[n].kids.iter().any(block) {
                if let Some(b) = st.back.take() {
                    st.look.back = Some(over(b, [255; 3]));
                }
                let side = |i: usize| st.margin[i].of(at.room).unwrap_or(0.0) + st.pad[i].of(at.room).unwrap_or(0.0);
                let (l, r) = (side(3), side(1));
                if l > 2.0 {
                    self.words(" ", &st);
                }
                for k in d.0[n].kids.clone() {
                    self.node(k, &st, around, at, out)?;
                }
                if r > 2.0 {
                    self.words(" ", &st);
                }
                return Ok(());
            }
        }
        self.flush(around, at, out);
        st.node = up.node;
        self.block(n, st, around, at, out)?;
        self.space = true;
        Ok(())
    }
    fn words(&mut self, t: &str, st: &Style) {
        let mut s = String::with_capacity(t.len());
        if st.pre {
            let look = self.look(st, t);
            for (i, l) in t.replace("\r\n", "\n").split('\n').enumerate() {
                if i > 0 {
                    if st.node != tags::NONE {
                        self.line.push(Piece::Text(" ".into(), look.clone()));
                    }
                    self.line.push(Piece::Break(look.clone()));
                }
                let mut col = 0;
                s.clear();
                for c in l.chars() {
                    let n = if c == '\t' { 8 - col % 8 } else { 1 };
                    (0..n).for_each(|_| s.push(if c == '\t' { ' ' } else { c }));
                    col += n;
                }
                if !s.is_empty() {
                    self.line.push(Piece::Text(s.clone(), look.clone()));
                }
            }
            self.space = false;
            return;
        }
        let mut start = true;
        for c in t.chars() {
            if matches!(c, ' ' | '\t' | '\n' | '\r' | '\u{C}') {
                if !self.space {
                    s.push(' ');
                }
                self.space = true;
                start = true;
                continue;
            }
            match st.upper {
                1 => s.extend(c.to_lowercase()),
                2 if start => s.extend(c.to_uppercase()),
                _ => s.push(c),
            }
            start = !c.is_alphanumeric() && c != '\'' && c != '’';
            self.space = false;
        }
        if !s.is_empty() {
            let look = self.look(st, &s);
            self.line.push(Piece::Text(s, look));
        }
    }
    /// Closes the line of text that is being read.
    fn flush(&mut self, st: &Style, at: Spot, out: &mut Vec<Block>) {
        let mut line = std::mem::take(&mut self.line);
        self.space = true;
        if let Some(t) = &mut self.ink.tags {
            t.end();
        }
        // Room and a line break at the end are not shown.
        if !st.pre {
            while let Some(Piece::Text(t, _)) = line.last_mut() {
                t.truncate(t.trim_end_matches(' ').len());
                if !t.is_empty() {
                    break;
                }
                line.pop();
            }
        }
        if line.is_empty() {
            return;
        }
        if matches!(line.last(), Some(Piece::Break(_))) {
            line.pop();
        }
        let mut p = self.para(st, at);
        p.first += st.indent;
        if let Some((sign, look, true)) = &self.sign {
            // The format says where the text begins.
            let look = Rc::new(look.clone());
            p.pieces.push(Piece::Text(sign.clone(), look.clone()));
            if p.first < 0.0 {
                let at = p.left;
                p.tabs.push(Tab {
                    at,
                    stop: Stop::Left,
                    leader: None,
                });
            }
            p.pieces.push(Piece::Tab(look));
            self.sign = None;
        }
        if let Some((sign, look, _)) = self.sign.take() {
            // Dots begin where a number of one digit does, so lists of both kinds line up.
            let w = (self.ink.width(&sign, &look).unwrap_or(10.0) + look.size * 0.4).max(look.size * 1.15);
            p.first = -w;
            p.tabs = vec![Tab {
                at: p.left,
                stop: Stop::Left,
                leader: None,
            }];
            let look = Rc::new(look);
            p.pieces.extend([Piece::Text(sign, look.clone()), Piece::Tab(look)]);
        }
        p.pieces.splice(0..0, self.waiting.drain(..));
        p.pieces.append(&mut line);
        out.push(Block::Para(Rc::new(p)));
    }
    fn para(&mut self, st: &Style, at: Spot) -> Para {
        let line = match st.line {
            None if st.times.is_some() => Spacing::Times(st.times.unwrap_or(1.0).clamp(0.1, 20.0)),
            Some((n, true)) => Spacing::AtLeast(n * st.look.size),
            Some((n, false)) => Spacing::AtLeast(n),
            None => Spacing::Times(1.0),
        };
        Para {
            align: st.align,
            left: at.left,
            right: at.right,
            line,
            rtl: st.look.rtl,
            new_page: std::mem::take(&mut self.new_page) && at.boxes == 0,
            widow: true,
            end: Rc::new(Look {
                link: None,
                ..st.look.clone()
            }),
            single: st.nowrap,
            contextual: !st.like.is_empty(),
            style: st.like.clone(),
            tabs: (*st.tabs).clone(),
            tab: st.tab.max(1.0),
            hook: st.hook,
            ..Default::default()
        }
    }
    fn picture(&mut self, n: usize, st: &Style, at: Spot) {
        let d = self.dom;
        if st.hidden {
            return;
        }
        let Some(src) = d.attr(n, "src").filter(|s| s.starts_with("data:")) else {
            self.words(d.attr(n, "alt").unwrap_or(""), st);
            return;
        };
        let head = src.len().min(100);
        let key = format!("{}:{}:{}", src.len(), src.get(..head).unwrap_or(""), sum(src));
        let shot = self.ink.picture(&key, || {
            let (kind, data) = src.split_once(',')?;
            kind.ends_with("base64").then(|| unbase64(data))
        });
        let Some(shot) = shot else {
            self.words(d.attr(n, "alt").unwrap_or(""), st);
            return;
        };
        let room = at.room.unwrap_or(400.0).max(10.0);
        let ratio = shot.h / shot.w;
        let (mut w, mut h) = match (st.w.of(at.room), st.h.of(None)) {
            (Some(w), Some(h)) => (w, h),
            (Some(w), None) => (w, w * ratio),
            (None, Some(h)) => (h / ratio, h),
            (None, None) => (shot.w * 0.75, shot.h * 0.75),
        };
        let k = (st.most.of(at.room).unwrap_or(room).min(room) / w.max(0.1)).min(1.0);
        let k = k.min((self.tall - 20.0) / (h * k).max(0.1) * k);
        (w, h) = (w * k, h * k);
        if w < 0.5 || h < 0.5 {
            return;
        }
        let mut ops = vec![Op::Picture {
            shot,
            area: [0.0, 0.0, w, h],
            crop: [0.0; 4],
            alpha: 1.0,
        }];
        let tag = self.ink.element(st.node, "Figure");
        if let Some(t) = &mut self.ink.tags {
            t.alt(tag, d.attr(n, "alt").unwrap_or(""));
            ops = vec![Op::Tag { tag, ops }];
        }
        if let Some(to) = &st.look.link {
            ops.push(Op::Link {
                area: [0.0, 0.0, w, h],
                to: (**to).clone(),
                tag,
            });
        }
        if let Some(right) = st.float.filter(|_| w < room * 0.75) {
            let gap = |i: usize| {
                st.margin[i]
                    .of(at.room)
                    .unwrap_or(0.0)
                    .max(if i % 2 == 1 { 6.0 } else { 0.0 })
            };
            self.waiting.push(Piece::Float(Rc::new(Float {
                w,
                h,
                ops,
                x: if right {
                    (From::Column, At::End)
                } else {
                    (From::Column, At::Offset(at.left))
                },
                y: (From::Para, At::Offset(0.0)),
                wrap: Wrap::Around([gap(3), gap(0), gap(1), gap(2)]),
                behind: false,
            })));
            return;
        }
        self.line.push(Piece::Object(Rc::new(Inline { w, h, drop: 0.0, ops })));
        self.space = false;
    }

    fn block(&mut self, n: usize, mut st: Style, up: &Style, at: Spot, out: &mut Vec<Block>) -> Result<()> {
        let d = self.dom;
        let tag = d.tag(n);
        let known = d.number(n, "x-whole").and_then(|w| self.wholes.get(&w));
        st.node = match known {
            Some(w) => w.node,
            None => self.element(n, st.node, &st.mark),
        };
        let space = |l: Len| l.of(at.room).unwrap_or(0.0);
        let [mt, mut mr, mb, mut ml] = st.margin.map(space);
        let [pt, pr, pb, pl] = st.pad.map(|p| space(p).max(0.0));
        let line = |i: usize| st.edge(i).map_or(0.0, |e| e.width);
        let auto = |i: usize| st.margin[i] == Len::Auto;
        self.new_page |= st.before;
        if st.show == Show::Table {
            let mut t = self.table(n, &st, at)?;
            for b in &mut t {
                let Block::Table(t) = b else { continue };
                let t = Rc::make_mut(t);
                t.before = mt.max(0.0);
                t.after = mb.max(0.0);
                t.rtl = st.look.rtl;
                t.flows = st.flows;
                t.align = match (auto(3), auto(1)) {
                    (true, true) => Align::Centre,
                    (true, false) => Align::End,
                    _ if st.float == Some(true) => Align::End,
                    _ => up.place,
                };
                if t.align == Align::Start {
                    t.indent = at.left + ml;
                }
                if std::mem::take(&mut self.new_page) && at.boxes == 0 {
                    out.push(broken());
                }
            }
            out.append(&mut t);
            self.new_page |= st.after;
            return Ok(());
        }
        // A width of its own leaves room on the sides.
        let outer = pl + pr + line(1) + line(3);
        if let Some(room) = at.room {
            let want = st.w.of(at.room).map(|w| w + outer);
            let most = st.most.of(at.room).map(|w| w + outer);
            let free = room - ml - mr;
            if let Some(w) = want
                .or(Some(free))
                .map(|w| w.min(most.unwrap_or(w)))
                .filter(|w| *w < free && *w > 20.0)
            {
                let left = free - w;
                match (auto(3), auto(1)) {
                    (true, true) => (ml, mr) = (ml + left / 2.0, mr + left / 2.0),
                    (true, false) => ml += left,
                    _ if st.float == Some(true) || up.place == Align::End => ml += left,
                    _ if up.place == Align::Centre => (ml, mr) = (ml + left / 2.0, mr + left / 2.0),
                    _ => mr += left,
                }
            }
        }
        let kids = d.0[n].kids.clone();
        if tag == "hr" {
            let mut p = self.para(&st, at);
            (p.left, p.right) = (at.left + ml.max(0.0), at.right + mr.max(0.0));
            p.line = Spacing::Exactly(1.0);
            p.edges[0] = st.edge(0).or_else(|| st.edge(2));
            (p.before, p.after) = (mt.max(0.0), mb.max(0.0));
            out.push(Block::Para(Rc::new(p)));
            return Ok(());
        }
        let mut node = st.node;
        if st.show == Show::Item {
            self.sign = self.item(n, &st).map(|s| (s.0, s.1, false));
            if let Some((sign, look, _)) = &mut self.sign {
                let own = self.ink.element(st.node, "Lbl");
                look.tag = self.ink.said(own, sign);
            }
            node = self.ink.element(node, "LBody");
        } else if let Some(m) = d.attr(n, "mark").filter(|_| tag == "x-p") {
            self.sign = Some((m.to_owned(), plain(&st.look), true));
        }
        let same = st.back.map(|b| over(b, [255; 3])) == up.back.map(|b| over(b, [255; 3]));
        let heading = tag
            .strip_prefix('h')
            .or(d.attr(n, "level").filter(|_| tag == "x-p"))
            .and_then(|l| l.parse::<usize>().ok())
            .filter(|l| (1..=6).contains(l));
        // A line above or below a heading is no box, so the heading stays with its text.
        let lined = heading.is_some() && same && st.edge(1).is_none() && st.edge(3).is_none();
        let boxed = (st.framed() || !same) && !lined && at.boxes < BOXES;
        let mut inner = vec![];
        let inside = Spot {
            left: if boxed { 0.0 } else { at.left + ml + pl },
            right: if boxed { 0.0 } else { at.right + mr + pr },
            room: at.room.map(|r| (r - ml - mr - outer).max(10.0)),
            boxes: at.boxes + boxed as usize,
        };
        let broken_before = boxed && std::mem::take(&mut self.new_page) && at.boxes == 0;
        let mut own = st.clone();
        own.back = st.back.or(up.back);
        own.node = node;
        match st.show {
            Show::Beside | Show::Grid if !st.down => self.beside(n, &own, inside, &mut inner)?,
            _ => {
                self.kids(&kids, &own, inside, &mut inner)?;
                self.flush(&own, inside, &mut inner);
            }
        }
        // An item without text still has its number.
        if st.show == Show::Item && inner.is_empty() && self.sign.is_some() {
            self.line.push(Piece::Text(String::new(), Rc::new(st.look.clone())));
            self.flush(&own, inside, &mut inner);
        }
        let last = inner.len().saturating_sub(1);
        for (i, b) in inner.iter_mut().enumerate() {
            match b {
                Block::Para(p) if heading.is_some() || st.keep || st.whole => {
                    let p = Rc::make_mut(p);
                    p.level = p.level.or(heading);
                    p.keep_next |= heading.is_some() || st.keep || st.whole && i < last && last < 40;
                    p.keep_lines |= heading.is_some() || st.whole;
                    if lined {
                        let line = |i: usize, gap: f64| st.edge(i).map(|e| Edge { gap, ..e });
                        p.edges[0] = line(0, pt).filter(|_| i == 0).or(p.edges[0]);
                        p.edges[2] = line(2, pb).filter(|_| i == last).or(p.edges[2]);
                    }
                }
                Block::Table(t) if st.whole => {
                    let t = Rc::make_mut(t);
                    t.rows.iter_mut().for_each(|r| r.whole = true);
                }
                _ => {}
            }
        }
        if boxed {
            let tall = st.h.of(None).unwrap_or(0.0);
            if inner.is_empty() && pt + pb + tall + line(0) + line(2) < 0.1 {
                self.new_page |= st.after;
                return Ok(());
            }
            if broken_before {
                out.push(broken());
            }
            let wide = at.room.map(|r| (r - ml - mr).max(10.0));
            out.push(Block::Table(Rc::new(Table {
                grid: vec![wide.unwrap_or(0.0)],
                fixed: wide.is_some(),
                share: Some(1.0),
                rows: vec![Row {
                    cells: vec![Cell {
                        blocks: inner,
                        pad: [pt, pr, pb, pl],
                        edges: std::array::from_fn(|i| st.edge(i)),
                        back: st.back.map(|b| Fill::Flat(b.0, b.1)),
                        ..Default::default()
                    }],
                    height: tall,
                    whole: st.whole,
                    ..Default::default()
                }],
                indent: at.left + ml,
                before: mt.max(0.0),
                after: mb.max(0.0),
                flows: st.flows,
                ..Default::default()
            })));
        } else if inner.is_empty() {
            // An empty box may still take room.
            let tall = st.h.of(None).unwrap_or(0.0) + pt + pb;
            if tall > 0.1 {
                out.push(gap(tall.min(self.tall / 2.0)));
            }
        } else {
            // The distance to a line belongs to the line.
            let own = |p: f64, i: usize| if lined && st.edge(i).is_some() { 0.0 } else { p };
            room(&mut inner[0], true, mt.max(0.0), own(pt, 0));
            room(&mut inner[last], false, mb.max(0.0), own(pb, 2));
            out.append(&mut inner);
        }
        self.new_page |= st.after;
        Ok(())
    }
    /// The number or sign before a list item.
    fn item(&self, n: usize, st: &Style) -> Option<(String, Look)> {
        let d = self.dom;
        let format = match &*st.mark {
            "none" => return None,
            "disc" | "circle" | "square" => {
                let sign = match &*st.mark {
                    "disc" => "•",
                    "circle" => "◦",
                    _ => "▪",
                };
                return Some((sign.into(), plain(&st.look)));
            }
            "lower-alpha" | "lower-latin" => "lowerLetter",
            "upper-alpha" | "upper-latin" => "upperLetter",
            "lower-roman" => "lowerRoman",
            "upper-roman" => "upperRoman",
            "decimal-leading-zero" => "decimalZero",
            _ => "decimal",
        };
        let list = d.parent(n);
        let start = list
            .and_then(|p| d.attr(p, "start")?.trim().parse::<i32>().ok())
            .unwrap_or(1) as i64;
        let mut count = 0;
        let mut at = Some(n);
        let value = loop {
            let Some(k) = at else { break start - 1 };
            if d.tag(k) == "li" {
                if let Some(v) = d.attr(k, "value").and_then(|v| v.trim().parse::<i32>().ok()) {
                    break v as i64;
                }
                count += 1;
            }
            at = d.previous(k);
        };
        Some((format!("{}.", numbered(value + count, format)), plain(&st.look)))
    }
    /// Boxes next to each other: a row, or a grid of rows.
    fn beside(&mut self, n: usize, st: &Style, at: Spot, out: &mut Vec<Block>) -> Result<()> {
        let d = self.dom;
        let mut kids: Vec<usize> = vec![];
        for k in &d.0[n].kids {
            let k = *k;
            if d.tag(k).is_empty() && !d.0[k].text.trim().is_empty()
                || !d.tag(k).is_empty() && self.style(k, st).show != Show::None
            {
                kids.push(k);
            }
        }
        let styles: Vec<Option<Style>> = kids
            .iter()
            .map(|k| (!d.tag(*k).is_empty()).then(|| self.style(*k, st)))
            .collect();
        let shares: Vec<Len> = styles.iter().map(|s| s.as_ref().map_or(Len::Auto, |s| s.w)).collect();
        let wide = at.room;
        let mut grid: Vec<f64> = vec![];
        let mut full = st.spread;
        if st.show == Show::Grid {
            grid = columns(&st.columns, wide, st.gap, kids.len()).unwrap_or_default();
            full = true;
        } else if st.wraps {
            // As many as fit, if all want the same.
            let one = shares.first().and_then(|s| s.of(wide)).filter(|w| *w > 20.0);
            if let (Some(w), Some(r)) = (one.filter(|_| shares.iter().all(|s| *s == shares[0])), wide) {
                let count = ((r + st.gap + 0.5) / (w + st.gap)).floor().clamp(1.0, 12.0) as usize;
                grid = vec![r / count as f64; count.min(kids.len())];
            }
        } else if kids.len() <= 12 {
            for (s, w) in styles.iter().zip(&shares) {
                full |= s.as_ref().is_some_and(|s| s.grow);
                grid.push(w.of(wide).unwrap_or(0.0).max(0.0));
            }
            if styles.iter().all(|s| s.as_ref().is_some_and(|s| s.grow)) {
                grid = vec![wide.map_or(0.0, |r| r / kids.len() as f64); kids.len()];
            }
        }
        let known: f64 = grid.iter().sum();
        if let Some(r) = wide.filter(|r| known > *r) {
            grid.iter_mut().for_each(|w| *w *= r / known);
        }
        if grid.len() < 2 || at.boxes >= BOXES {
            for k in kids {
                self.node(k, st, st, at, out)?;
                self.flush(st, at, out);
            }
            return Ok(());
        }
        let count = grid.len();
        let mut t = Table {
            share: full.then_some(1.0),
            fixed: grid.iter().all(|w| *w > 0.0),
            indent: at.left,
            ..Default::default()
        };
        if std::mem::take(&mut self.new_page) && at.boxes == 0 {
            out.push(broken());
        }
        for line in kids.chunks(count) {
            let mut row = Row::default();
            for (i, k) in line.iter().enumerate() {
                let right = if i + 1 < count { st.gap } else { 0.0 };
                let spot = Spot {
                    left: 0.0,
                    right: 0.0,
                    room: Some(grid[i] - right).filter(|w| *w > 1.0),
                    boxes: at.boxes + 1,
                };
                let mut blocks = vec![];
                // The width was used for the column.
                let mut own = st.clone();
                if st.spread && i > 0 && i + 1 == count {
                    own.align = Align::End;
                }
                self.fill(*k, &own, spot, &mut blocks)?;
                row.cells.push(Cell {
                    col: i,
                    blocks,
                    pad: [
                        0.0,
                        right,
                        if t.rows.len() + 1 < kids.len().div_ceil(count) {
                            st.gap
                        } else {
                            0.0
                        },
                        0.0,
                    ],
                    ..Default::default()
                });
            }
            t.rows.push(row);
        }
        t.grid = grid;
        out.push(Block::Table(Rc::new(t)));
        Ok(())
    }
    fn fill(&mut self, k: usize, st: &Style, at: Spot, out: &mut Vec<Block>) -> Result<()> {
        if !self.dom.tag(k).is_empty() && !matches!(self.dom.tag(k), "img" | "input" | "select" | "svg" | "br") {
            let mut s = self.style(k, st);
            if s.show != Show::Table {
                (s.w, s.most) = (Len::Auto, Len::Auto);
                if s.show == Show::Inline {
                    s.show = Show::Block;
                }
                if let Some(h) = self.dom.attr(k, "href") {
                    s.look.link = Some(Rc::new(Target::Web(h.to_owned())));
                }
                return self.block(k, s, st, at, out);
            }
        }
        self.node(k, st, st, at, out)?;
        self.flush(st, at, out);
        Ok(())
    }
    fn table(&mut self, n: usize, st: &Style, at: Spot) -> Result<Vec<Block>> {
        let d = self.dom;
        let mut out = vec![];
        // The parts of a table, wherever their wrappers are.
        let mut rows: Vec<(usize, Style, u8)> = vec![];
        let mut cols: Vec<Len> = vec![];
        let mut feet = vec![];
        let joint = d.number(n, "x-whole");
        let old = joint.and_then(|w| self.wholes.remove(&w));
        let mut kept = Whole {
            node: st.node,
            ..Default::default()
        };
        for k in d.0[n].kids.clone() {
            let tag = d.tag(k);
            if tag.is_empty() {
                continue;
            }
            let mut s = self.style(k, st);
            if s.show == Show::None {
                continue;
            }
            let own = tags::role(tag).filter(|r| old.is_none() && matches!(*r, "THead" | "TBody" | "TFoot" | "TR"));
            if let Some(r) = own {
                s.node = self.ink.element(st.node, r);
            }
            match tag {
                "caption" => {
                    let spot = Spot {
                        left: 0.0,
                        right: 0.0,
                        ..at
                    };
                    self.block(k, s, st, spot, &mut out)?;
                }
                "col" | "colgroup" => {
                    let inside: Vec<usize> = d.0[k].kids.iter().copied().filter(|c| d.tag(*c) == "col").collect();
                    let list = if inside.is_empty() { vec![k] } else { inside };
                    for c in list {
                        let w = self.style(c, st).w;
                        let span = d.number(c, "span").unwrap_or(1).clamp(1, 1000);
                        cols.extend(std::iter::repeat_n(w, span.min(1000 - cols.len().min(1000))));
                    }
                }
                "tr" => rows.push((k, s, 0)),
                _ => {
                    let kind = (tag == "thead") as u8;
                    for r in d.0[k].kids.clone() {
                        if !d.tag(r).is_empty() {
                            let mut r = (r, self.style(r, &s), kind);
                            r.1.back = r.1.back.or(s.back);
                            if r.1.show != Show::None {
                                if old.is_none() {
                                    r.1.node = self.ink.element(s.node, "TR");
                                }
                                if tag == "tfoot" {
                                    feet.push(r)
                                } else {
                                    rows.push(r)
                                }
                            }
                        }
                    }
                }
            }
        }
        rows.append(&mut feet);
        for (i, r) in rows.iter_mut().enumerate() {
            if let Some(o) = &old {
                r.1.node = o.rows.get(i).copied().unwrap_or(tags::NONE);
            }
            kept.rows.push(r.1.node);
        }
        // Which columns of the whole table these are. Those that were read already are not read again.
        let list = d.attr(n, "x-columns").unwrap_or("").split(',');
        let real: Vec<usize> = list.filter_map(|c| c.parse().ok()).collect();
        let read = old.map(|o| o.columns).unwrap_or_default();
        if at.boxes >= BOXES + 4 {
            self.ink.miss("tables inside too many other tables");
            return Ok(out);
        }
        // Where each cell stands.
        let mut taken: Vec<usize> = vec![];
        let mut cells: Vec<Vec<(usize, usize, usize, usize)>> = vec![];
        for (r, ..) in &rows {
            let mut line = vec![];
            let mut col = 0;
            for c in &d.0[*r].kids {
                if !matches!(d.tag(*c), "td" | "th") {
                    continue;
                }
                while taken.get(col).is_some_and(|t| *t > 0) {
                    col += 1;
                }
                if col >= 1000 {
                    self.ink.miss("columns after the thousandth");
                    break;
                }
                let span = d.number(*c, "colspan").unwrap_or(1).clamp(1, 1000 - col);
                let down = match d.number(*c, "rowspan").unwrap_or(1) {
                    0 => rows.len() - cells.len(),
                    v => v.min(rows.len() - cells.len()),
                };
                if taken.len() < col + span {
                    taken.resize(col + span, 0);
                }
                taken[col..col + span].iter_mut().for_each(|t| *t = (*t).max(down));
                line.push((*c, col, span, down));
                col += span;
            }
            taken.iter_mut().for_each(|t| *t = t.saturating_sub(1));
            cells.push(line);
        }
        // Columns that only wide cells reach are not there.
        let count = taken.len();
        if count == 0 {
            return Ok(out);
        }
        let width = st.w.of(at.room).filter(|w| *w > 1.0).map(|w| match (at.room, st.w) {
            (Some(r), Len::Share(_)) => w.min(r),
            _ => w,
        });
        let whole = width.or(at.room);
        cols.resize(count, Len::Auto);
        let mut looks: Vec<Vec<Style>> = vec![];
        for (line, (_, r, _)) in cells.iter().zip(&rows) {
            let mut v = vec![];
            for (c, col, span, _) in line {
                let s = self.style(*c, r);
                if *span == 1 && s.w != Len::Auto {
                    let pad: f64 = [1, 3].iter().map(|i| s.pad[*i].of(whole).unwrap_or(0.0)).sum();
                    let w = match s.w {
                        Len::Pt(w) => Len::Pt(w + pad),
                        w => w,
                    };
                    let old = cols[*col].of(whole).unwrap_or(0.0);
                    if w.of(whole).unwrap_or(0.0) > old {
                        cols[*col] = w;
                    }
                }
                v.push(s);
            }
            looks.push(v);
        }
        let mut grid: Vec<f64> = cols.iter().map(|w| w.of(whole).unwrap_or(0.0).max(0.0)).collect();
        // Shares are of the whole table, whatever its width turns out to be.
        let open = grid.iter().filter(|w| **w <= 0.0).count();
        if let Some(r) = whole {
            let known: f64 = grid.iter().sum();
            let most = r - open as f64 * 10.0;
            if known > most && known > 0.0 {
                grid.iter_mut().for_each(|w| *w *= (most / known).max(0.05));
            } else if let (0, Some(w)) = (open, width) {
                grid.iter_mut().for_each(|g| *g *= w / known.max(0.1));
            }
        }
        let spacing = if st.joined {
            0.0
        } else {
            st.spacing.unwrap_or(1.5).clamp(0.0, 50.0)
        };
        let last = cells.len() - 1;
        let mut t = Table {
            width,
            share: matches!(st.w, Len::Share(_)).then(|| if let Len::Share(s) = st.w { s.min(1.0) } else { 1.0 }),
            spacing,
            ..Default::default()
        };
        if !st.joined {
            t.frame = std::array::from_fn(|i| st.edge(i));
        }
        let exact = grid.iter().all(|w| *w > 0.0) && whole.is_some();
        for (i, (line, looks)) in cells.iter().zip(looks).enumerate() {
            let (_, r, head) = &rows[i];
            let mut row = Row {
                height: r.h.of(None).unwrap_or(0.0).min(self.tall),
                header: *head == 1,
                whole: r.whole,
                ..Default::default()
            };
            for ((c, col, span, down), s) in line.iter().zip(looks) {
                let pad = s.pad.map(|p| p.of(whole).unwrap_or(0.0).clamp(0.0, 300.0));
                let room = exact.then(|| grid[*col..col + span].iter().sum::<f64>() - pad[1] - pad[3] - spacing);
                let spot = Spot {
                    left: 0.0,
                    right: 0.0,
                    room: room.map(|r| r.max(10.0)),
                    boxes: at.boxes + 1,
                };
                let mut own = s.clone();
                own.back = s.back.or(r.back).or(st.back);
                own.node = if real.get(*col).is_some_and(|c| read.contains(c)) {
                    tags::NONE
                } else {
                    self.cell(*c, r.node, [*span, *down])
                };
                let mut blocks = vec![];
                self.kids(&d.0[*c].kids, &own, spot, &mut blocks)?;
                self.flush(&own, spot, &mut blocks);
                let mut edges: [Option<Edge>; 4] = std::array::from_fn(|i| s.edge(i));
                if st.joined {
                    for (k, end) in [
                        (0, i == 0),
                        (1, col + span == count),
                        (2, i + down > last),
                        (3, *col == 0),
                    ] {
                        let line = r.edge(k).filter(|_| k % 2 == 0);
                        edges[k] = edges[k].or(line).or_else(|| st.edge(k).filter(|_| end));
                    }
                }
                row.height = row.height.max(if *down == 1 {
                    s.h.of(None).unwrap_or(0.0).min(self.tall)
                } else {
                    0.0
                });
                row.cells.push(Cell {
                    col: *col,
                    span: *span,
                    rows: *down,
                    blocks,
                    pad,
                    edges,
                    back: s.back.or(r.back).or(st.back).map(|b| Fill::Flat(b.0, b.1)),
                    valign: s.valign.or(r.valign).unwrap_or(0.5),
                    turn: s.turn,
                });
            }
            // Rows of a few lines stay in one piece.
            let few = |c: &Cell| {
                c.blocks.len() < 4
                    && c.blocks
                        .iter()
                        .all(|b| matches!(b, Block::Para(p) if p.pieces.len() < 12))
            };
            row.whole |= row.cells.iter().all(few);
            t.rows.push(row);
        }
        t.grid = grid;
        out.push(Block::Table(Rc::new(t)));
        if let Some(w) = joint {
            kept.columns = read.into_iter().chain(real).collect();
            self.wholes.insert(w, kept);
        }
        Ok(out)
    }
    /// The element for a cell of a table that reaches over so many columns and rows.
    fn cell(&mut self, n: usize, row: usize, [columns, rows]: [usize; 2]) -> usize {
        let head = self.dom.tag(n) == "th";
        let own = self.ink.element(row, if head { "TH" } else { "TD" });
        let Some(t) = &mut self.ink.tags else { return own };
        if head {
            let down = matches!(self.dom.attr(n, "scope"), Some("row" | "rowgroup"));
            t.more(own, "Table", "Scope", name(if down { "Row" } else { "Column" }));
        }
        for (key, n) in [("ColSpan", columns), ("RowSpan", rows)] {
            if n > 1 {
                t.more(own, "Table", key, (n as i64).into());
            }
        }
        own
    }
}
fn is_block(tag: &str) -> bool {
    matches!(
        tag,
        "div" | "p" | "ul" | "ol" | "table" | "h1" | "h2" | "h3" | "h4" | "h5" | "h6" | "section" | "article" | "pre"
    )
}
fn plain(l: &Look) -> Look {
    Look {
        under: Rule::None,
        strike: Rule::None,
        link: None,
        back: None,
        ..l.clone()
    }
}
/// The start of a new page before something that is not text.
fn broken() -> Block {
    Block::Para(Rc::new(Para {
        line: Spacing::Exactly(0.01),
        new_page: true,
        ..Default::default()
    }))
}
/// Adds room around the first or the last block of a box. Margins fall together, padding does not.
fn room(b: &mut Block, above: bool, margin: f64, pad: f64) {
    let join = |v: &mut f64| *v = v.max(margin) + pad;
    match (b, above) {
        (Block::Para(p), true) => join(&mut Rc::make_mut(p).before),
        (Block::Para(p), false) => join(&mut Rc::make_mut(p).after),
        (Block::Table(t), true) => join(&mut Rc::make_mut(t).before),
        (Block::Table(t), false) => join(&mut Rc::make_mut(t).after),
    }
}
/// Widths of the columns of a grid.
fn columns(s: &str, room: Option<f64>, gap: f64, count: usize) -> Option<Vec<f64>> {
    let room = room?;
    let mut list: Vec<String> = vec![];
    for p in split(s, ' ').into_iter().filter(|p| !p.is_empty()) {
        if let Some(r) = p.strip_prefix("repeat(") {
            let (n, what) = r.trim_end().strip_suffix(')')?.split_once(',')?;
            let what = what.trim();
            let least = |w: &str| {
                let w = w
                    .strip_prefix("minmax(")
                    .map_or(w, |w| w.split(',').next().unwrap_or(""));
                length(w, REM, REM)
            };
            let n = match n.trim().parse::<usize>() {
                Ok(n) => n,
                Err(_) => (((room + gap) / (least(what)?.max(20.0) + gap)) as usize).clamp(1, count.max(1)),
            };
            let parts = split(what, ' ');
            for _ in 0..n.min(24) {
                list.extend(parts.iter().map(|p| (*p).to_owned()));
            }
        } else if !p.starts_with('[') {
            list.push(p.to_owned());
        }
    }
    if list.is_empty() || list.len() > 24 {
        return None;
    }
    let size = |p: &str| -> (f64, f64) {
        let p = p
            .strip_prefix("minmax(")
            .map_or(p, |p| p.trim_end_matches(')').rsplit(',').next().unwrap_or("").trim());
        match p.strip_suffix("fr") {
            Some(n) => (0.0, n.parse::<f64>().unwrap_or(1.0).clamp(0.01, 1000.0)),
            None => match Len::read(p, REM).and_then(|l| l.of(Some(room))) {
                Some(w) => (w.max(0.0), 0.0),
                None => (0.0, 1.0),
            },
        }
    };
    let sizes: Vec<(f64, f64)> = list.iter().map(|p| size(p)).collect();
    let (set, parts) = sizes.iter().fold((0.0, 0.0), |s, w| (s.0 + w.0, s.1 + w.1));
    let free = (room - set).max(0.0);
    Some(
        sizes
            .iter()
            .map(|w| w.0 + if w.1 > 0.0 { free * w.1 / parts } else { 0.0 })
            .collect(),
    )
}
fn sum(s: &str) -> u64 {
    use std::hash::{Hash, Hasher};
    let mut h = std::hash::DefaultHasher::new();
    s.hash(&mut h);
    h.finish()
}
pub(crate) fn unbase64(s: &str) -> Vec<u8> {
    let mut out = Vec::with_capacity(s.len() / 4 * 3);
    let (mut bits, mut have) = (0u32, 0);
    for b in s.bytes() {
        let v = match b {
            b'A'..=b'Z' => b - b'A',
            b'a'..=b'z' => b - b'a' + 26,
            b'0'..=b'9' => b - b'0' + 52,
            b'+' | b'-' => 62,
            b'/' | b'_' => 63,
            _ => continue,
        };
        bits = bits << 6 | v as u32;
        have += 6;
        if have >= 8 {
            have -= 8;
            out.push((bits >> have) as u8);
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn signs_and_broken_tags_are_read_like_a_browser_does() {
        assert_eq!(
            unescape("a &lt;b&gt; &eacute; &euro; &#8211; &#x41; &#150; &Omega; &sigma; AT&T &nope; &"),
            "a <b> é € – A – Ω σ AT&T &nope; &"
        );
        let d = Dom::read("<ul><li>a<li>b</ul><p>c<p>d<table><tr><td>e<td>f<tr><td>g</table>1 < 2<br/>").unwrap();
        let count = |t: &str| (0..d.0.len()).filter(|n| d.tag(*n) == t).count();
        assert_eq!((count("li"), count("p"), count("td"), count("tr")), (2, 2, 3, 2));
        for n in (0..d.0.len()).filter(|n| matches!(d.tag(*n), "li" | "p")) {
            assert_eq!(d.inside(n).len(), 1, "{}", d.inside(n));
        }
        assert!(d.inside(0).contains("1 < 2"));
    }
    #[test]
    fn letters_and_bytes_are_the_same_after_a_round_trip() {
        for n in 0..5 {
            let b: Vec<u8> = (0..n).map(|i| 250 - i).collect();
            assert_eq!(unbase64(&crate::text::base64(&b)), b);
        }
    }
}
