//! Written HTML made harmless: known elements with known attributes, everything else as words or not at all.
use ff_core::MdRange;

/// Elements that are kept.
const KNOWN: [&str; 62] = [
    "a",
    "abbr",
    "address",
    "article",
    "aside",
    "b",
    "bdi",
    "bdo",
    "big",
    "blockquote",
    "br",
    "caption",
    "center",
    "cite",
    "code",
    "col",
    "colgroup",
    "dd",
    "del",
    "details",
    "dfn",
    "div",
    "dl",
    "dt",
    "em",
    "figcaption",
    "figure",
    "font",
    "footer",
    "h1",
    "h2",
    "h3",
    "h4",
    "h5",
    "h6",
    "header",
    "hr",
    "i",
    "img",
    "ins",
    "kbd",
    "li",
    "main",
    "mark",
    "nav",
    "ol",
    "p",
    "pre",
    "q",
    "s",
    "samp",
    "section",
    "small",
    "span",
    "strike",
    "strong",
    "sub",
    "summary",
    "sup",
    "table",
    "tbody",
    "td",
];
const MORE: [&str; 9] = ["tfoot", "th", "thead", "tr", "tt", "u", "ul", "var", "wbr"];
/// Elements that go with everything inside them.
const GONE: [&str; 14] = [
    "script", "style", "iframe", "object", "embed", "applet", "noscript", "template", "form", "svg", "canvas", "video",
    "audio", "math",
];
const VOID: [&str; 6] = ["br", "hr", "img", "col", "wbr", "input"];
fn known(t: &str) -> bool {
    KNOWN.contains(&t) || MORE.contains(&t)
}

pub(super) struct Tag<'a> {
    pub name: String,
    pub closing: bool,
    pub attributes: Vec<(String, String)>,
    pub range: MdRange,
    /// Text before it.
    pub before: &'a str,
}
/// Every tag of a piece of HTML, and the text after the last one. Comments are skipped.
pub(super) fn tags(s: &str) -> (Vec<Tag<'_>>, &str) {
    let mut out = vec![];
    let (mut from, mut at) = (0, 0);
    while let Some(i) = s[at..].find('<').map(|i| at + i) {
        let rest = &s[i..];
        if rest.starts_with("<!--") {
            // What a comment stands between is still text.
            let e = rest.find("-->").map_or(s.len(), |e| i + e + 3);
            out.push(Tag {
                name: String::new(),
                closing: false,
                attributes: vec![],
                range: MdRange::new(i, e),
                before: &s[from..i],
            });
            (from, at) = (e, e);
            continue;
        }
        let closing = rest[1..].starts_with('/');
        let body = &rest[1 + closing as usize..];
        let special = body.starts_with(['!', '?']);
        if !special && !body.starts_with(|c: char| c.is_ascii_alphabetic()) {
            at = i + 1;
            continue;
        }
        let n = body
            .find(|c: char| !(c.is_ascii_alphanumeric() || matches!(c, '-' | ':')))
            .unwrap_or(body.len());
        let (attributes, len) = if special {
            (vec![], body.find('>').map_or(body.len(), |e| e + 1))
        } else {
            let (a, l) = read(&body[n..]);
            (a, n + l)
        };
        let e = s.len() - body.len() + len;
        out.push(Tag {
            name: body[..n].to_ascii_lowercase(),
            closing,
            attributes,
            range: MdRange::new(i, e),
            before: &s[from..i],
        });
        (from, at) = (e, e);
    }
    (out, &s[from..])
}
/// Attributes up to the end of a tag, and how long they are with it.
fn read(s: &str) -> (Vec<(String, String)>, usize) {
    let mut out: Vec<(String, String)> = vec![];
    let mut at = 0;
    loop {
        let rest = &s[at..];
        let t = rest.trim_start_matches(|c: char| c.is_whitespace() || c == '/');
        at += rest.len() - t.len();
        if t.is_empty() {
            return (out, s.len());
        }
        if t.starts_with('>') {
            return (out, at + 1);
        }
        let first = t.chars().next().map_or(1, char::len_utf8);
        let e = t[first..]
            .find(|c: char| c.is_whitespace() || matches!(c, '=' | '>' | '/'))
            .map_or(t.len(), |e| e + first);
        let name = t[..e].to_ascii_lowercase();
        at += e;
        let r = &s[at..];
        let mut value = String::new();
        if let Some(v) = r.trim_start().strip_prefix('=') {
            at = s.len() - v.len();
            let w = v.trim_start();
            at += v.len() - w.len();
            if let Some(q) = w.chars().next().filter(|c| matches!(c, '"' | '\'')) {
                let end = w[1..].find(q);
                value = w[1..end.map_or(w.len(), |e| e + 1)].to_owned();
                at += end.map_or(w.len(), |e| e + 2);
            } else {
                let e = w.find(|c: char| c.is_whitespace() || c == '>').unwrap_or(w.len());
                value = w[..e].to_owned();
                at += e;
            }
        }
        if out.len() < 60 && !out.iter().any(|a| a.0 == name) {
            out.push((name, value));
        }
    }
}
/// Names of elements that will not be shown as they are meant.
pub(super) fn left_out(s: &str) -> Vec<String> {
    let mut out: Vec<String> = vec![];
    for t in tags(s).0 {
        let odd = !t.closing && !t.name.is_empty() && !known(&t.name) && t.name != "input";
        if odd && !out.contains(&t.name) && out.len() < 20 {
            out.push(t.name);
        }
    }
    out
}
/// Names that links can point to.
pub(super) fn names(s: &str) -> Vec<String> {
    let all = tags(s).0.into_iter().flat_map(|t| t.attributes);
    all.filter(|a| a.0 == "id" || a.0 == "name").map(|a| a.1).collect()
}

/// Writes harmless HTML piece by piece. It remembers what is open, because Markdown may stand between a
/// tag and its end.
#[derive(Default)]
pub(super) struct Cleaner {
    /// Places in tables that merged cells took so far.
    merged: u64,
    open: Vec<String>,
    /// The element everything is left out of.
    gone: Option<(String, usize)>,
    pub removed: bool,
}
/// What merged cells may take in one piece of HTML. Browsers need minutes to lay out tables that claim more.
const MERGED: u64 = 100_000;
impl Cleaner {
    /// Whether what follows belongs to something that is left out, such as a script.
    pub fn silent(&self) -> bool {
        self.gone.is_some()
    }
    pub fn depth(&self) -> usize {
        self.open.len()
    }
    /// Whether text would be lost because it stands in a table outside of a cell.
    fn misplaced(&self) -> bool {
        let last = self.open.iter().rev().find(|t| {
            matches!(
                t.as_str(),
                "table" | "tbody" | "thead" | "tfoot" | "tr" | "td" | "th" | "caption"
            )
        });
        last.is_some_and(|t| !matches!(t.as_str(), "td" | "th" | "caption"))
    }
    /// Closes what would swallow the Markdown that follows.
    pub fn before_markdown(&mut self) -> String {
        let mut out = String::new();
        while self.misplaced() {
            let Some(t) = self.open.pop() else { break };
            out += &format!("</{t}>");
        }
        out
    }
    pub fn close(&mut self, down_to: usize) -> String {
        self.gone = None;
        let mut out = String::new();
        while self.open.len() > down_to {
            if let Some(t) = self.open.pop() {
                out += &format!("</{t}>");
            }
        }
        out
    }
    /// `picture` gives the picture for an address as part of the page.
    pub fn put(&mut self, s: &str, floor: usize, picture: &mut dyn FnMut(&str) -> Option<String>) -> String {
        let mut out = String::new();
        let (list, rest) = tags(s);
        for t in list {
            if self.gone.is_none() {
                self.words(t.before, &mut out);
            }
            if t.name.is_empty() {
                continue;
            }
            if let Some((g, deep)) = &mut self.gone {
                if *g == t.name {
                    if t.closing {
                        *deep -= 1;
                    } else {
                        *deep += 1;
                    }
                }
                if *deep == 0 {
                    self.gone = None;
                }
                continue;
            }
            if GONE.contains(&t.name.as_str()) {
                self.removed = true;
                let ends = s.as_bytes().get(t.range.end as usize - 2) == Some(&b'/');
                if !t.closing && !ends && t.name != "embed" {
                    self.gone = Some((t.name, 1));
                }
                continue;
            }
            if !known(&t.name) && t.name != "input" {
                self.removed = true;
                continue;
            }
            if t.closing {
                // Only what this HTML opened itself is closed.
                if let Some(i) = self.open.iter().rposition(|o| *o == t.name).filter(|i| *i >= floor) {
                    out += &self.close(i);
                }
                continue;
            }
            self.tag(&t, &mut out, picture);
        }
        if self.gone.is_none() {
            self.words(rest, &mut out);
        }
        out
    }
    fn words(&mut self, t: &str, out: &mut String) {
        if t.trim().is_empty() {
            out.push_str(t);
            return;
        }
        if self.misplaced() {
            // Words between cells would not be shown.
            out.push_str(&self.before_markdown());
        }
        // Names of signs such as `&amp;` stay.
        out.push_str(&t.replace('<', "&lt;").replace('>', "&gt;"));
    }
    fn tag(&mut self, t: &Tag, out: &mut String, picture: &mut dyn FnMut(&str) -> Option<String>) {
        let get = |k: &str| t.attributes.iter().find(|a| a.0 == k).map(|a| a.1.as_str());
        self.removed |= t.attributes.iter().any(|a| a.0.starts_with("on") || a.0 == "srcset");
        if t.name == "input" {
            if get("type") == Some("checkbox") {
                out.push_str(if get("checked").is_some() { "[x] " } else { "[ ] " });
            }
            return;
        }
        let mut attributes = String::new();
        if t.name == "img" {
            let alt = get("alt").unwrap_or("");
            match get("src").and_then(|s| picture(&crate::office::unescape(s))) {
                Some(d) => attributes += &format!(" src=\"{d}\" alt=\"{}\"", quoted(alt)),
                None => {
                    out.push_str(&quoted(alt));
                    return;
                }
            }
        }
        let span = |k: &str| {
            get(k)
                .and_then(|v| v.trim().parse::<u64>().ok())
                .unwrap_or(1)
                .min(65_534)
        };
        let area = span("colspan") * span("rowspan") * span("span");
        let merges = area > 1 && self.merged + area <= MERGED;
        self.merged += area * u64::from(merges);
        for (k, v) in &t.attributes {
            let whole = !v.is_empty() && v.len() < 200;
            let size = whole
                && v.trim_end_matches(['%', 'p', 'x', 't'])
                    .parse::<f64>()
                    .is_ok_and(|v| (0.0..20_000.0).contains(&v));
            let keep = match k.as_str() {
                "id" | "title" | "alt" | "dir" | "lang" => t.name != "img" && whole,
                "name" => t.name == "a",
                "href" => t.name == "a" && link(v).is_some(),
                "align" | "valign" => whole,
                "width" | "height" | "cellpadding" | "cellspacing" | "border" => size,
                "colspan" | "rowspan" | "span" => merges && v.trim().parse::<u32>().is_ok(),
                "start" | "value" => v.trim().parse::<u32>().is_ok_and(|v| v <= 100_000),
                "type" => matches!(t.name.as_str(), "ol" | "ul" | "li") && whole,
                "bgcolor" | "color" | "size" => whole,
                "style" => {
                    let s = style(v);
                    if !s.is_empty() {
                        attributes += &format!(" style=\"{}\"", quoted(&s));
                    }
                    false
                }
                _ => false,
            };
            if keep {
                let v = if k == "href" {
                    link(v).unwrap_or_default()
                } else {
                    v.clone()
                };
                attributes += &format!(" {k}=\"{}\"", quoted(&v));
            }
        }
        if VOID.contains(&t.name.as_str()) {
            *out += &format!("<{}{attributes}>", t.name);
            return;
        }
        // An item or a cell ends where the next one starts.
        let ends: &[&str] = match t.name.as_str() {
            "li" => &["li"],
            "td" | "th" => &["td", "th"],
            "tr" => &["td", "th", "tr"],
            "tbody" | "tfoot" => &["td", "th", "tr", "thead", "tbody"],
            "dt" | "dd" => &["dt", "dd"],
            _ => &[],
        };
        while self.open.last().is_some_and(|l| ends.contains(&l.as_str())) {
            let down = self.open.len() - 1;
            *out += &self.close(down);
        }
        if self.open.len() >= super::parse::DEEPEST {
            return;
        }
        if matches!(
            t.name.as_str(),
            "td" | "th" | "tr" | "tbody" | "thead" | "tfoot" | "caption"
        ) && !self.open.iter().any(|o| o == "table")
        {
            return;
        }
        *out += &format!("<{}{attributes}>", t.name);
        self.open.push(t.name.clone());
    }
}
pub(super) fn quoted(s: &str) -> String {
    // `&amp;` in an attribute was not read yet, so it is not written twice.
    s.replace('"', "&quot;").replace('<', "&lt;").replace('>', "&gt;")
}
/// An address that may stand in a file: the internet, mail, or a place in the document.
pub(super) fn link(v: &str) -> Option<String> {
    let v = v.trim();
    let low = v.to_ascii_lowercase();
    let fine = ["https://", "http://", "mailto:", "#"]
        .iter()
        .any(|p| low.starts_with(p));
    (fine && v.len() < 4000).then(|| v.to_owned())
}
/// Declarations that only change how something looks.
fn style(v: &str) -> String {
    const FINE: [&str; 17] = [
        "text-align",
        "vertical-align",
        "width",
        "max-width",
        "color",
        "background-color",
        "background",
        "border",
        "border-collapse",
        "padding",
        "font-size",
        "font-weight",
        "font-style",
        "text-decoration",
        "margin-left",
        "margin-right",
        "white-space",
    ];
    v.split(';')
        .filter_map(|d| {
            let (k, v) = d.split_once(':')?;
            let (k, v) = (k.trim().to_ascii_lowercase(), v.trim());
            let plain = v.len() < 100 && !v.contains(['(', '\\', '@', '{', '}', '&']);
            (FINE.contains(&k.as_str()) && plain).then(|| format!("{k}:{v}"))
        })
        .collect::<Vec<_>>()
        .join(";")
}
