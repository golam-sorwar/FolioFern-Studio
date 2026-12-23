//! Text to tree. The grammar is read by the parser the project already has; this adds places in the
//! source, names for headings, numbers, and the extensions it does not know.
use super::{front, inline, inline::Node, registry, safe, source::Offsets};
use ff_core::{
    MdAlign, MdAsset, MdAssetKind, MdAttributes, MdBlock, MdBlockKind as Block, MdDefinition, MdDiagnostic,
    MdExtensions, MdInline, MdInlineKind as Kind, MdLinkForm, MdMetaFormat, MdPlace, MdRange, MdSeverity, MdTree,
};
use pulldown_cmark::{Alignment, BrokenLink, CodeBlockKind, CowStr, Event, LinkType, Options, Parser, Tag, TagEnd};
use std::collections::{HashMap, HashSet};

/// Blocks inside blocks, and formatting inside formatting. What is deeper joins the level above.
pub const DEEPEST: usize = 40;
pub(super) const BLOCKS: usize = 1_000_000;
pub(super) const MESSAGES: usize = 1000;

/// The last part of an address as the name of a file, with its letters readable.
pub fn file_name(address: &str) -> String {
    let a = address.trim().split(['?', '#']).next().unwrap_or("");
    unquoted(a.rsplit(['/', '\\']).next().unwrap_or(""))
}
/// The same with its folders, without detours: `./a/../b/c.png` is `b/c.png`.
pub(crate) fn file_way(address: &str) -> String {
    let a = address.trim().split(['?', '#']).next().unwrap_or("");
    let mut out: Vec<String> = vec![];
    for p in a.split(['/', '\\']).map(unquoted) {
        match p.as_str() {
            "" | "." => {}
            ".." if out.last().is_some_and(|l| l != "..") => {
                out.pop();
            }
            _ => out.push(p),
        }
    }
    out.join("/")
}
fn unquoted(part: &str) -> String {
    let mut name = vec![];
    let mut b = part.bytes();
    while let Some(c) = b.next() {
        let two = (c == b'%').then(|| b.clone().take(2).collect::<Vec<u8>>());
        let code = two.and_then(|t| u8::from_str_radix(std::str::from_utf8(&t).ok()?, 16).ok());
        match code {
            Some(v) => {
                b.nth(1);
                name.push(v);
            }
            None => name.push(c),
        }
    }
    String::from_utf8_lossy(&name).into_owned()
}
pub fn place(address: &str) -> MdPlace {
    let a = address.trim();
    let scheme = a.find(':').filter(|i| {
        let s = &a[..*i];
        !s.is_empty()
            && s.starts_with(|c: char| c.is_ascii_alphabetic())
            && s.chars().all(|c| c.is_ascii_alphanumeric() || "+-.".contains(c))
    });
    match scheme {
        Some(1) => MdPlace::Absolute,
        Some(i) if a[..i].eq_ignore_ascii_case("data") => MdPlace::Embedded,
        Some(i) if a[..i].eq_ignore_ascii_case("file") => MdPlace::Absolute,
        Some(_) => MdPlace::Remote,
        None if a.starts_with("//") || a.starts_with("\\\\") => MdPlace::Remote,
        None if a.starts_with(['/', '\\', '~']) => MdPlace::Absolute,
        None => MdPlace::Local,
    }
}
/// The name links use for a heading.
pub fn slug(words: &str) -> String {
    let mut out = String::new();
    for c in words.trim().chars() {
        if c.is_alphanumeric() || matches!(c, '-' | '_') || ff_pdf::bidi::is_mark(c) || joins(c) {
            out.extend(c.to_lowercase());
        } else if c.is_whitespace() {
            out.push('-');
        }
    }
    out
}
/// Signs that belong to the letter before them in scripts such as Bengali.
fn joins(c: char) -> bool {
    matches!(c, '\u{300}'..='\u{36F}' | '\u{900}'..='\u{DFF}' | '\u{200C}' | '\u{200D}')
        && !matches!(c, '\u{964}' | '\u{965}')
}

struct Build<'a> {
    src: &'a str,
    x: &'a MdExtensions,
    lines: Offsets<'a>,
    t: MdTree,
    /// Open blocks. Nothing for one that is too deep.
    open: Vec<Option<usize>>,
    /// The open paragraph was not written as a block of its own.
    implied: bool,
    /// Formatting that is open in the current line, and what the line holds so far.
    marks: Vec<Option<Node>>,
    line: Vec<Node>,
    column: u32,
}
fn say(t: &mut MdTree, lines: &Offsets, code: &str, severity: MdSeverity, detail: impl Into<String>, range: MdRange) {
    if t.diagnostics.len() >= MESSAGES {
        return;
    }
    let (line, column) = lines.position(range.start as usize);
    t.diagnostics.push(MdDiagnostic {
        code: code.into(),
        severity,
        detail: detail.into(),
        range,
        line,
        column,
    });
}
impl<'a> Build<'a> {
    fn new(src: &'a str, x: &'a MdExtensions) -> Self {
        Self {
            src,
            x,
            lines: Offsets::new(src),
            t: MdTree::default(),
            open: vec![],
            implied: false,
            marks: vec![],
            line: vec![],
            column: 0,
        }
    }
    fn say(&mut self, code: &str, severity: MdSeverity, detail: impl Into<String>, range: MdRange) {
        say(&mut self.t, &self.lines, code, severity, detail, range);
    }
    fn top(&self) -> Option<usize> {
        self.open.iter().rev().find_map(|o| *o)
    }
    fn begin(&mut self, kind: Block, range: MdRange) -> usize {
        self.close_implied();
        let i = self.t.blocks.len();
        // Lists and quotes further in are left out, and what they hold stands in the last one that is there.
        let holder = matches!(
            kind,
            Block::List { .. }
                | Block::Item { .. }
                | Block::Quote
                | Block::Definitions
                | Block::Term
                | Block::Description
                | Block::Footnote { .. }
        );
        let deep = holder && self.open.len() >= DEEPEST;
        if deep || i >= BLOCKS {
            if deep && self.open.len() == DEEPEST || i == BLOCKS {
                self.say("nested-too-deep", MdSeverity::Problem, "", range);
            }
            self.open.push(None);
            return self.top().unwrap_or(0);
        }
        let parent = self.top().map(|p| p as u32);
        self.t.blocks.push(MdBlock {
            id: i as u32 + 1,
            kind,
            range,
            content: range,
            parent,
            next: 0,
            attributes: MdAttributes::default(),
            inlines: vec![],
        });
        self.open.push(Some(i));
        i
    }
    fn close_implied(&mut self) {
        if std::mem::take(&mut self.implied) {
            self.end();
        }
    }
    fn end(&mut self) {
        while let Some(m) = self.marks.pop() {
            self.close_mark(m);
        }
        let Some(Some(i)) = self.open.pop() else { return };
        let nodes = std::mem::take(&mut self.line);
        let b = &mut self.t.blocks[i];
        let raw = &self.src[b.range.at()];
        b.range.end -= (raw.len() - raw.trim_end_matches(['\n', '\r', ' ', '\t']).len()) as u32;
        let raw = &self.src[b.range.at()];
        // Four or more spaces before indented code are its marks.
        if !matches!(b.kind, Block::Code { .. } | Block::Html) {
            b.range.start += (raw.len() - raw.trim_start_matches([' ', '\t']).len()) as u32;
        }
        let first = nodes.first().map(|n| n.range.start);
        let last = nodes.last().map(|n| n.range.end);
        self.fill(i, nodes);
        let next = self.t.blocks.len() as u32;
        let inside = (next as usize > i + 1).then(|| {
            (
                self.t.blocks[i + 1].range.start,
                self.t.blocks[i + 1..].iter().map(|b| b.range.end).max().unwrap_or(0),
            )
        });
        let b = &mut self.t.blocks[i];
        b.next = next;
        // The parser counts the paragraph behind a list of definitions to it.
        if let (Block::Definitions, Some(s)) = (&b.kind, inside) {
            b.range.end = b.range.end.min(s.1);
        }
        let (a, z) = match (first, last, inside) {
            (Some(a), Some(z), _) => (a, z),
            (_, _, Some(s)) => s,
            _ => (b.range.end, b.range.end),
        };
        let clamp = |v: u32| v.clamp(b.range.start, b.range.end);
        if !matches!(
            b.kind,
            Block::Table { .. } | Block::Row { .. } | Block::Rule | Block::FrontMatter { .. }
        ) {
            b.content = MdRange {
                start: clamp(a),
                end: clamp(z).max(clamp(a)),
            };
        } else if !matches!(b.kind, Block::FrontMatter { .. }) {
            b.content = b.range;
        }
    }
    /// Gives a finished block its line, and finds out what an ordinary paragraph stands for.
    fn fill(&mut self, i: usize, nodes: Vec<Node>) {
        let raw = matches!(
            self.t.blocks[i].kind,
            Block::Code { .. } | Block::Extension { .. } | Block::Html | Block::Comment
        );
        let mut nodes = if raw {
            joined(nodes)
        } else {
            inline::extend(nodes, self.src, self.x, false)
        };
        if self.t.blocks[i].kind == Block::Html {
            self.html(i, &nodes);
        } else if self.t.blocks[i].kind == Block::Paragraph {
            self.paragraph(i, &mut nodes);
        }
        let mut out: Vec<MdInline> = vec![];
        inline::flat(nodes, None, &mut out);
        if self.x.footnotes && !raw {
            // Notes that are defined are no text any more.
            for n in out.iter().filter(|n| n.kind == Kind::Text) {
                for (at, _) in n.text.match_indices("[^") {
                    let end = n.text[at..]
                        .find(']')
                        .filter(|e| *e > 2 && !n.text[at..at + e].contains(char::is_whitespace));
                    let from = n.range.start as usize + at;
                    let Some(e) = end.filter(|e| self.src.get(from..from + e) == n.text.get(at..at + e)) else {
                        continue;
                    };
                    let label = n.text[at + 1..at + e].to_owned();
                    self.say(
                        "note-missing",
                        MdSeverity::Problem,
                        label,
                        MdRange::new(from, from + e + 1),
                    );
                }
            }
        }
        self.t.blocks[i].inlines = out;
    }
    fn html(&mut self, i: usize, nodes: &[Node]) {
        let text: String = nodes.iter().map(|n| n.text.as_str()).collect();
        let t = text.trim();
        let range = self.t.blocks[i].range;
        let comment = t
            .strip_prefix("<!--")
            .and_then(|t| t.strip_suffix("-->"))
            .filter(|c| !c.contains("-->"));
        if let Some(c) = comment {
            let rest = &self.src[range.end as usize..];
            let word = c.trim().to_ascii_lowercase();
            self.t.blocks[i].kind = match word.as_str() {
                "pagebreak" | "page-break" | "page break" => Block::PageBreak,
                // A list that another program keeps up to date is already there.
                "toc" if !rest.contains("<!-- tocstop") && !rest.contains("<!-- /toc") => Block::Contents,
                "bibliography" => Block::Sources,
                _ => Block::Comment,
            };
            return;
        }
        for name in safe::left_out(t) {
            self.say("html-left-out", MdSeverity::Problem, name, range);
        }
    }
    fn paragraph(&mut self, i: usize, nodes: &mut Vec<Node>) {
        let range = self.t.blocks[i].range;
        let raw = self.src[range.at()].trim();
        match raw {
            "[TOC]" | "[toc]" | "[[TOC]]" | "[[_TOC_]]" | "{:toc}" => {
                self.t.blocks[i].kind = Block::Contents;
                return;
            }
            "\\newpage" | "\\pagebreak" => {
                self.t.blocks[i].kind = Block::PageBreak;
                return;
            }
            "[BIBLIOGRAPHY]" | "[[BIBLIOGRAPHY]]" => {
                self.t.blocks[i].kind = Block::Sources;
                return;
            }
            _ => {}
        }
        if raw.starts_with(":::") {
            if raw.split_whitespace().collect::<String>() == ":::{#refs}:::" {
                self.t.blocks[i].kind = Block::Sources;
                return;
            }
            self.say("container-kept", MdSeverity::Problem, "", range);
        }
        self.alert(i, nodes);
        let solid = |n: &Node| n.kind != Kind::Text || !n.text.trim().is_empty();
        let extra = if self.x.attributes { 1 } else { 0 };
        let count = nodes.iter().filter(|n| solid(n)).count();
        let Some(first) = nodes.iter().position(solid) else {
            return;
        };
        if count > 1 + extra {
            return;
        }
        match nodes[first].kind.clone() {
            Kind::Maths { display: true } => {
                let mut copy = nodes.clone();
                let own = (count == 2).then(|| inline::trailing(&mut copy, self.src)).flatten();
                if count == 2 && own.is_none() {
                    return;
                }
                let label = |t: &str| {
                    let l = t.split_once("\\label{")?.1.split_once('}')?.0;
                    (!l.is_empty() && l.len() < 200).then(|| l.to_owned())
                };
                let anchor = own
                    .as_ref()
                    .and_then(|a| a.id.clone())
                    .or_else(|| label(&nodes[first].text));
                nodes.retain(|n| matches!(n.kind, Kind::Maths { .. }));
                let b = &mut self.t.blocks[i];
                b.attributes = own.unwrap_or_default();
                b.kind = Block::Maths { number: None, anchor };
            }
            Kind::Image { .. } => {
                if count == 2 {
                    match inline::trailing(nodes, self.src) {
                        Some(a) => self.t.blocks[i].attributes = a,
                        None => return,
                    }
                }
                nodes.retain(|n| matches!(n.kind, Kind::Image { .. }));
                self.t.blocks[i].kind = Block::Figure { number: None };
            }
            _ => {}
        }
    }
    /// `[!note]- Title` at the start of a quote.
    fn alert(&mut self, i: usize, nodes: &mut Vec<Node>) {
        let Some(p) = self.t.blocks[i].parent.map(|p| p as usize) else {
            return;
        };
        if !self.x.alerts || p + 1 != i || self.t.blocks[p].kind != Block::Quote {
            return;
        }
        let Some(rest) = nodes
            .first()
            .filter(|n| n.kind == Kind::Text)
            .and_then(|n| n.text.strip_prefix("[!"))
        else {
            return;
        };
        let Some((name, after)) = rest.split_once(']') else {
            return;
        };
        if name.is_empty() || name.len() > 40 || !name.chars().all(|c| c.is_ascii_alphanumeric() || c == '-') {
            return;
        }
        let folded = match after.chars().next() {
            Some('-') => Some(true),
            Some('+') => Some(false),
            None | Some(' ') => None,
            _ => return,
        };
        let name = name.to_ascii_lowercase();
        let after = after.trim_start_matches(['-', '+']).to_owned();
        let end = nodes
            .iter()
            .position(|n| matches!(n.kind, Kind::SoftBreak | Kind::HardBreak));
        let body = end.map_or(vec![], |e| nodes.split_off(e + 1));
        let title = after + &Node::words(&nodes[1..end.unwrap_or(nodes.len()).max(1)]);
        *nodes = body;
        self.t.blocks[p].kind = Block::Alert {
            name,
            title: title.trim().to_owned(),
            folded,
        };
    }
    fn close_mark(&mut self, m: Option<Node>) {
        if let Some(mut n) = m {
            // What came after the mark belongs into it.
            let at = n.kids.len();
            debug_assert_eq!(at, 0);
            let from = n.text.parse::<usize>().unwrap_or(0).min(self.line.len());
            n.text.clear();
            n.kids = self.line.split_off(from);
            self.line.push(n);
        }
    }
    fn mark(&mut self, kind: Kind, range: MdRange) {
        self.needs_line(range);
        let deep = self.marks.len() >= DEEPEST;
        self.marks.push((!deep).then(|| Node {
            kind,
            range,
            // Where its parts start in the line, until it is closed.
            text: self.line.len().to_string(),
            kids: vec![],
        }));
    }
    fn needs_line(&mut self, range: MdRange) {
        let holds = self.open.last().is_some_and(|t| {
            let Some(t) = *t else {
                // Words of a list that was left out get a paragraph, as long as there may be more of them.
                return self.t.blocks.len() >= BLOCKS;
            };
            !matches!(
                self.t.blocks[t].kind,
                Block::Item { .. } | Block::Description | Block::Footnote { .. } | Block::Quote
            )
        });
        if !holds {
            self.begin(Block::Paragraph, range);
            self.implied = true;
        } else if self.implied {
            if let Some(Some(i)) = self.open.last() {
                let b = &mut self.t.blocks[*i];
                b.range.end = b.range.end.max(range.end);
            }
        }
    }
    fn leaf(&mut self, kind: Kind, range: MdRange, text: impl Into<String>) {
        self.needs_line(range);
        self.line.push(Node {
            kind,
            range,
            text: text.into(),
            kids: vec![],
        });
    }
    fn asset(&mut self, kind: MdAssetKind, address: &str, range: MdRange) -> u32 {
        let place = place(address);
        let shown: String = address.chars().take(200).collect();
        if kind == MdAssetKind::Picture {
            match place {
                MdPlace::Remote => self.say("picture-remote", MdSeverity::Problem, shown, range),
                MdPlace::Absolute => self.say("picture-outside", MdSeverity::Problem, shown, range),
                _ => {}
            }
        }
        self.t.assets.push(MdAsset {
            kind,
            place,
            address: address.to_owned(),
            name: file_name(address),
            range,
        });
        self.t.assets.len() as u32 - 1
    }
    fn code(&mut self, kind: &CodeBlockKind) -> (Block, MdAttributes) {
        let info = match kind {
            CodeBlockKind::Indented => "",
            CodeBlockKind::Fenced(i) => i.trim(),
        };
        let fenced = matches!(kind, CodeBlockKind::Fenced(_));
        let mut a = MdAttributes::default();
        let word = info.split([' ', '\t', ',', '{']).next().unwrap_or("");
        let mut language = word.to_owned();
        let mut title = None;
        if let Some((found, _)) = info.find('{').and_then(|i| inline::attributes(&info[i..])) {
            a = found;
            if language.is_empty() && !a.classes.is_empty() {
                language = a.classes.remove(0);
            }
        }
        if let Some((l, name)) = word.split_once(':').filter(|p| !p.0.is_empty() && p.1.contains('.')) {
            language = l.to_owned();
            title = Some(name.to_owned());
        }
        for k in ["title=", "filename=", "file=", "name="] {
            let Some(i) = info
                .find(k)
                .filter(|i| *i == 0 || info[..*i].ends_with([' ', '{', ',']))
            else {
                continue;
            };
            let v = &info[i + k.len()..];
            let q = v.chars().next().filter(|c| matches!(c, '"' | '\''));
            let v = match q {
                Some(q) => v[1..].split(q).next(),
                None => v.split([' ', '}', ',']).next(),
            };
            title = title.or(v.filter(|v| !v.is_empty()).map(str::to_owned));
        }
        let low = info.to_ascii_lowercase();
        let numbered = ["linenos", "numberlines", "linenumbers"]
            .iter()
            .any(|k| low.contains(k))
            && !low.contains("nolinenumbers")
            && !low.contains("linenos=false");
        let info = info.to_owned();
        let kind = match registry::family(&language).filter(|_| fenced) {
            Some(family) => Block::Extension { family, language, info },
            None => Block::Code {
                language,
                info,
                fenced,
                title,
                numbered,
            },
        };
        (kind, a)
    }

    fn event(&mut self, e: Event, r: MdRange) {
        match e {
            Event::Start(Tag::Paragraph) => {
                self.close_implied();
                let item = self
                    .top()
                    .filter(|t| matches!(self.t.blocks[*t].kind, Block::Item { .. }));
                if let Some(l) = item.and_then(|i| self.t.blocks[i].parent) {
                    if let Block::List { tight, .. } = &mut self.t.blocks[l as usize].kind {
                        *tight = false;
                    }
                }
                self.begin(Block::Paragraph, r);
            }
            Event::Start(Tag::Heading {
                level,
                id,
                classes,
                attrs,
            }) => {
                let setext = !self.src[r.at()].trim_start().starts_with('#');
                let level = level as u8;
                let i = self.begin(
                    Block::Heading {
                        level,
                        anchor: String::new(),
                        setext,
                    },
                    r,
                );
                if matches!(self.open.last(), Some(Some(_))) {
                    self.t.blocks[i].attributes = MdAttributes {
                        id: id.map(|i| i.to_string()),
                        classes: classes.iter().map(ToString::to_string).collect(),
                        pairs: attrs
                            .iter()
                            .map(|(k, v)| (k.to_string(), v.as_deref().unwrap_or("").to_owned()))
                            .collect(),
                    };
                }
            }
            Event::Start(Tag::BlockQuote(_)) => {
                self.begin(Block::Quote, r);
            }
            Event::Start(Tag::CodeBlock(k)) => {
                let (kind, a) = self.code(&k);
                let i = self.begin(kind, r);
                if matches!(self.open.last(), Some(Some(_))) {
                    self.t.blocks[i].attributes = a;
                }
            }
            Event::Start(Tag::HtmlBlock) => {
                self.begin(Block::Html, r);
            }
            Event::Start(Tag::List(start)) => {
                let s = self.src[r.at()].trim_start();
                let digits = s.len() - s.trim_start_matches(|c: char| c.is_ascii_digit()).len();
                let sign = s[digits..].chars().next().unwrap_or('-');
                let kind = Block::List {
                    ordered: start.is_some(),
                    start: start.unwrap_or(1).min(u32::MAX as u64) as u32,
                    sign,
                    tight: true,
                };
                self.begin(kind, r);
            }
            Event::Start(Tag::Item) => {
                let s = &self.src[r.at()];
                let lead = s.len() - s.trim_start_matches([' ', '\t']).len();
                let s = &s[lead..];
                let digits = s.len() - s.trim_start_matches(|c: char| c.is_ascii_digit()).len();
                let len = if s[digits..].starts_with(['-', '+', '*', '.', ')']) {
                    digits + 1
                } else {
                    0
                };
                let from = r.start as usize + lead;
                let sign = MdRange::new(from, from + len);
                self.begin(
                    Block::Item {
                        task: None,
                        sign,
                        tick: None,
                    },
                    r,
                );
            }
            Event::TaskListMarker(on) => {
                let item = self.open.iter().rev().flatten();
                let item = item
                    .copied()
                    .find(|i| matches!(self.t.blocks[*i].kind, Block::Item { .. }));
                if let Some(Block::Item { task, tick, .. }) = item.map(|i| &mut self.t.blocks[i].kind) {
                    (*task, *tick) = (Some(on), Some(r));
                }
            }
            Event::Start(Tag::FootnoteDefinition(l)) => {
                let label = l.to_string();
                self.begin(Block::Footnote { label, number: 0 }, r);
            }
            Event::Start(Tag::DefinitionList) => {
                self.begin(Block::Definitions, r);
            }
            Event::Start(Tag::DefinitionListTitle) => {
                self.begin(Block::Term, r);
            }
            Event::Start(Tag::DefinitionListDefinition) => {
                self.begin(Block::Description, r);
            }
            Event::Start(Tag::Table(a)) => {
                let align = |a: &Alignment| match a {
                    Alignment::None => MdAlign::None,
                    Alignment::Left => MdAlign::Left,
                    Alignment::Center => MdAlign::Centre,
                    Alignment::Right => MdAlign::Right,
                };
                self.begin(
                    Block::Table {
                        columns: a.iter().map(align).collect(),
                    },
                    r,
                );
            }
            Event::Start(t @ (Tag::TableHead | Tag::TableRow)) => {
                self.column = 0;
                self.begin(
                    Block::Row {
                        header: t == Tag::TableHead,
                    },
                    r,
                );
            }
            Event::Start(Tag::TableCell) => {
                let column = self.column;
                self.column += 1;
                self.begin(Block::Cell { column }, r);
            }
            Event::Start(Tag::Emphasis) => self.mark(Kind::Emphasis, r),
            Event::Start(Tag::Strong) => self.mark(Kind::Strong, r),
            Event::Start(Tag::Strikethrough) => self.mark(Kind::Strike, r),
            Event::Start(Tag::Superscript) => self.mark(Kind::Raised, r),
            Event::Start(Tag::Subscript) => self.mark(Kind::Lowered, r),
            Event::Start(Tag::Link {
                link_type,
                dest_url,
                title,
                ..
            }) => {
                let mut to = dest_url.to_string();
                if link_type == LinkType::Email && !to.starts_with("mailto:") {
                    to.insert_str(0, "mailto:");
                }
                if place(&to) == MdPlace::Local && !to.starts_with('#') && !to.is_empty() {
                    self.asset(MdAssetKind::Attachment, &to, r);
                }
                let kind = Kind::Link {
                    to,
                    title: title.to_string(),
                    form: form(link_type),
                };
                self.mark(kind, r);
            }
            Event::Start(Tag::Image {
                link_type,
                dest_url,
                title,
                ..
            }) => {
                let asset = self.asset(MdAssetKind::Picture, &dest_url, r);
                self.mark(
                    Kind::Image {
                        title: title.to_string(),
                        asset,
                        form: form(link_type),
                    },
                    r,
                );
            }
            Event::End(
                TagEnd::Emphasis
                | TagEnd::Strong
                | TagEnd::Strikethrough
                | TagEnd::Superscript
                | TagEnd::Subscript
                | TagEnd::Link
                | TagEnd::Image,
            ) => {
                if let Some(m) = self.marks.pop() {
                    self.close_mark(m);
                }
            }
            Event::End(TagEnd::TableHead | TagEnd::TableRow) => {
                // Cells beyond the last column are dropped by every reader of this syntax.
                let end = self
                    .t
                    .blocks
                    .last()
                    .map_or(r.start, |b| b.range.end)
                    .clamp(r.start, r.end);
                let rest = self.src[end as usize..r.end as usize].trim().trim_matches('|').trim();
                if !rest.is_empty() {
                    let detail: String = rest.chars().take(80).collect();
                    self.say(
                        "table-cells-extra",
                        MdSeverity::Problem,
                        detail,
                        MdRange { start: end, end: r.end },
                    );
                }
                self.end();
            }
            Event::End(_) => {
                self.close_implied();
                self.end();
            }
            Event::Text(t) => self.leaf(Kind::Text, r, t.as_ref()),
            Event::Code(t) => self.leaf(Kind::Code, r, t.as_ref()),
            Event::InlineMath(t) => self.leaf(Kind::Maths { display: false }, r, t.as_ref()),
            Event::DisplayMath(t) => self.leaf(Kind::Maths { display: true }, r, t.as_ref()),
            Event::Html(t) => self.leaf(Kind::Html, r, t.as_ref()),
            Event::InlineHtml(t) => {
                for name in safe::left_out(&t) {
                    self.say("html-left-out", MdSeverity::Problem, name, r);
                }
                self.leaf(Kind::Html, r, t.as_ref());
            }
            Event::SoftBreak => self.leaf(Kind::SoftBreak, r, ""),
            Event::HardBreak => self.leaf(Kind::HardBreak, r, ""),
            Event::FootnoteReference(l) => {
                // Its number follows from the notes before it, once they are all known.
                let kind = Kind::Note {
                    label: l.to_string(),
                    number: 0,
                    again: 0,
                };
                self.leaf(kind, r, "");
            }
            Event::Rule => {
                self.begin(Block::Rule, r);
                self.end();
            }
            Event::Start(Tag::MetadataBlock(_)) => {
                self.begin(Block::Html, r);
            }
        }
    }
}
/// Messages of `settle`. They are found again whenever a document is settled.
pub(super) const SETTLED: [&str; 2] = ["anchor-twice", "link-target-missing"];

/// Names, numbers and messages that need the whole document. `fresh` are the blocks that were read just now;
/// the others were settled before. Gives the other blocks that look different now.
pub(super) fn settle(t: &mut MdTree, src: &str, fresh: std::ops::Range<usize>) -> Vec<u32> {
    let mut changed = vec![];
    for i in fresh.clone() {
        if beside_table(t, i) {
            caption(t, src, i);
        }
    }
    let lines = std::cell::OnceCell::new();
    let lines = || lines.get_or_init(|| Offsets::new(src));
    let mut taken: HashSet<String> = HashSet::new();
    let mut twice = vec![];
    for b in &t.blocks {
        if let Some(id) = &b.attributes.id {
            if !taken.insert(id.clone()) {
                twice.push((id.clone(), b.range));
            }
        }
    }
    for (id, r) in twice {
        say(t, lines(), "anchor-twice", MdSeverity::Hint, id, r);
    }
    let mut notes: HashMap<String, (u32, u32)> = HashMap::new();
    for (i, b) in t.blocks.iter_mut().enumerate() {
        for n in &mut b.inlines {
            let Kind::Note { label, number, again } = &mut n.kind else {
                continue;
            };
            let next = notes.len() as u32 + 1;
            let now = notes.entry(label.to_lowercase()).or_insert((next, 0));
            if (*number, *again) != *now && !fresh.contains(&i) && changed.last() != Some(&b.id) {
                changed.push(b.id);
            }
            (*number, *again) = *now;
            now.1 += 1;
        }
    }
    let mut counts: HashMap<String, usize> = HashMap::new();
    let (mut figures, mut tables, mut formulas) = (0, 0, 0);
    let count = |n: &mut u32| {
        *n += 1;
        Some(*n)
    };
    for (i, b) in t.blocks.iter_mut().enumerate() {
        let named = b.attributes.id.is_some();
        let new = match &b.kind {
            Block::Heading { .. } => {
                let anchor = match &b.attributes.id {
                    Some(id) => id.clone(),
                    None => {
                        let base = slug(&words(&b.inlines));
                        let mut name = base.clone();
                        let n = counts.entry(base.clone()).or_default();
                        while taken.contains(&name) || name.is_empty() {
                            *n += 1;
                            name = if base.is_empty() {
                                format!("section-{n}")
                            } else {
                                format!("{base}-{n}")
                            };
                        }
                        taken.insert(name.clone());
                        name
                    }
                };
                match &mut b.kind {
                    Block::Heading { anchor: old, .. } if *old != anchor => {
                        *old = anchor;
                        true
                    }
                    _ => false,
                }
            }
            Block::Figure { .. } if named => put(&mut b.kind, count(&mut figures)),
            Block::Caption { .. } if named => put(&mut b.kind, count(&mut tables)),
            Block::Maths { anchor: Some(a), .. } => {
                taken.insert(a.clone());
                put(&mut b.kind, count(&mut formulas))
            }
            Block::Footnote { label, .. } => {
                let n = notes.get(&label.to_lowercase()).map_or(0, |n| n.0);
                put(&mut b.kind, Some(n))
            }
            _ => false,
        };
        if new && !fresh.contains(&i) && changed.last() != Some(&b.id) {
            changed.push(b.id);
        }
    }
    // Names in written HTML count too.
    for n in t.blocks.iter().flat_map(|b| &b.inlines) {
        if n.kind == Kind::Html {
            taken.extend(safe::names(&n.text));
        }
    }
    let mut lost = vec![];
    for n in t.blocks.iter().flat_map(|b| &b.inlines) {
        match &n.kind {
            Kind::Link { to, form, .. } => {
                let Some(a) = to.strip_prefix('#').filter(|a| !a.is_empty()) else {
                    continue;
                };
                let wiki = *form == MdLinkForm::Wiki && taken.contains(&slug(a));
                if !wiki && !taken.contains(a) && !taken.contains(&file_name(&format!("/{a}"))) {
                    lost.push((to.clone(), n.range));
                }
            }
            Kind::Reference { to } if !taken.contains(to) => lost.push((format!("@{to}"), n.range)),
            _ => {}
        }
    }
    for (to, r) in lost {
        say(t, lines(), "link-target-missing", MdSeverity::Problem, to, r);
    }
    t.diagnostics.sort_by_key(|d| d.range.start);
    changed
}
/// Gives a block its number. Returns whether it had another one.
fn put(kind: &mut Block, n: Option<u32>) -> bool {
    match kind {
        Block::Figure { number } | Block::Caption { number } | Block::Maths { number, .. } if *number != n => {
            *number = n;
            true
        }
        Block::Footnote { number, .. } if Some(*number) != n => {
            *number = n.unwrap_or(0);
            true
        }
        _ => false,
    }
}
/// Whether a paragraph is `Table: words` right before or after a table.
fn beside_table(t: &MdTree, i: usize) -> bool {
    let b = &t.blocks[i];
    let first = b.inlines.first();
    if b.kind != Block::Paragraph || !first.is_some_and(|n| n.kind == Kind::Text && n.text.starts_with("Table:")) {
        return false;
    }
    let table = |j: &usize| matches!(t.blocks[*j].kind, Block::Table { .. });
    let after = Some(b.next as usize).filter(|n| t.blocks.get(*n).is_some_and(|n| n.parent == b.parent));
    // Blocks before it that hold others are passed as a whole on the way back.
    let before = (0..i)
        .rev()
        .find(|j| t.blocks[*j].parent == b.parent || Some(*j as u32) == b.parent);
    let before = before.filter(|j| Some(*j as u32) != b.parent);
    after.as_ref().is_some_and(table) || before.as_ref().is_some_and(table)
}
fn caption(t: &mut MdTree, src: &str, i: usize) {
    let b = &mut t.blocks[i];
    let mut last = match b.inlines.last() {
        Some(n) if n.parent.is_none() => vec![Node {
            kind: n.kind.clone(),
            range: n.range,
            text: n.text.clone(),
            kids: vec![],
        }],
        _ => vec![],
    };
    if let Some(a) = inline::trailing(&mut last, src) {
        b.attributes = a;
        match last.pop() {
            Some(n) => {
                if let Some(l) = b.inlines.last_mut() {
                    (l.text, l.range) = (n.text, n.range);
                }
            }
            None => {
                b.inlines.pop();
                let len = b.inlines.len() as u32;
                b.inlines.iter_mut().for_each(|n| n.next = n.next.min(len));
            }
        }
    }
    if let Some(n) = b.inlines.first_mut() {
        let rest = n.text["Table:".len()..].trim_start().to_owned();
        n.range.start = n.range.end - rest.len() as u32;
        n.text = rest;
    }
    b.kind = Block::Caption { number: None };
}
/// All words of a line as they are read.
pub fn words(inlines: &[MdInline]) -> String {
    inlines
        .iter()
        .map(|n| match n.kind {
            Kind::SoftBreak | Kind::HardBreak => " ",
            Kind::Html => "",
            _ => n.text.as_str(),
        })
        .collect()
}
/// Lines of code as one part for each stretch that stands in the source as it is.
fn joined(nodes: Vec<Node>) -> Vec<Node> {
    let mut out: Vec<Node> = vec![];
    for n in nodes {
        match out.last_mut() {
            // A line end may be written in two ways.
            Some(l) if n.kind == Kind::Text && n.text == "\n" && !l.text.ends_with('\n') => {
                l.text.push('\n');
                l.range.end = l.range.end.max(n.range.end);
            }
            _ => out.push(n),
        }
    }
    out
}
fn form(t: LinkType) -> MdLinkForm {
    match t {
        LinkType::Inline => MdLinkForm::Inline,
        LinkType::Autolink | LinkType::Email => MdLinkForm::Address,
        LinkType::WikiLink { .. } => MdLinkForm::Wiki,
        _ => MdLinkForm::Reference,
    }
}
fn options(x: &MdExtensions) -> Options {
    let mut o = Options::ENABLE_TABLES | Options::ENABLE_STRIKETHROUGH | Options::ENABLE_TASKLISTS;
    for (on, flag) in [
        (x.footnotes, Options::ENABLE_FOOTNOTES),
        (x.definitions, Options::ENABLE_DEFINITION_LIST),
        (x.maths, Options::ENABLE_MATH),
        (x.raised, Options::ENABLE_SUPERSCRIPT | Options::ENABLE_SUBSCRIPT),
        (x.wiki_links, Options::ENABLE_WIKILINKS),
        (x.attributes, Options::ENABLE_HEADING_ATTRIBUTES),
    ] {
        if on {
            o |= flag;
        }
    }
    o
}

pub(super) fn tree(src: &str, x: &MdExtensions) -> MdTree {
    let mut b = Build::new(src, x);
    let mut base = 0;
    if let Some((format, end, body)) = x.front_matter.then(|| front::find(src)).flatten() {
        let i = b.begin(Block::FrontMatter { format }, MdRange::new(0, end));
        b.t.blocks[i].content = body;
        b.end();
        b.t.meta = front::entries(src, body, format);
        let named = b.t.meta.iter().filter(|m| m.key.eq_ignore_ascii_case("bibliography"));
        let named: Vec<_> = named
            .flat_map(|m| m.values.iter().map(|v| (v.clone(), m.value)))
            .collect();
        for (v, r) in named {
            b.asset(MdAssetKind::Sources, &v, r);
        }
        if format == MdMetaFormat::Yaml && b.t.meta.is_empty() {
            b.say("front-matter-odd", MdSeverity::Hint, "", body);
        }
        base = end;
    }
    b.read(base);
    let mut t = b.t;
    let all = 0..t.blocks.len();
    settle(&mut t, src, all);
    t
}
/// Part of a document that starts and ends between blocks, without what needs the rest of it.
pub(super) fn piece(src: &str, x: &MdExtensions) -> MdTree {
    let mut b = Build::new(src, x);
    b.read(0);
    b.t
}
impl Build<'_> {
    fn read(&mut self, base: usize) {
        let src = self.src;
        let b = self;
        // The parser would take a line of three colons for a definition, and lose the first of them.
        let hidden = hide_containers(&src[base..]);
        let rest = hidden.as_deref().unwrap_or(&src[base..]);
        let mut broken: Vec<(String, MdRange)> = vec![];
        let mut note = |l: BrokenLink| {
            if !matches!(l.link_type, LinkType::Shortcut | LinkType::ShortcutUnknown) && !l.reference.starts_with('^') {
                broken.push((
                    l.reference.to_string(),
                    MdRange::new(base + l.span.start, base + l.span.end),
                ));
            }
            None
        };
        let p = Parser::new_with_broken_link_callback(rest, options(b.x), Some(&mut note));
        let mut definitions: Vec<MdDefinition> = p
            .reference_definitions()
            .iter()
            .map(|(label, d)| MdDefinition {
                label: label.to_owned(),
                to: d.dest.to_string(),
                title: d.title.as_deref().unwrap_or("").to_owned(),
                range: MdRange::new(base + d.span.start, base + d.span.end),
            })
            .collect();
        definitions.sort_by_key(|d| d.range.start);
        for (e, r) in p.into_offset_iter() {
            let own = |t: CowStr<'_>| -> CowStr<'static> {
                match src.get(base + r.start..base + r.end) {
                    Some(s) if t.contains(HIDDEN) && s.len() == t.len() => s.to_owned().into(),
                    _ => t.replace(HIDDEN, ":").into(),
                }
            };
            let e = match e {
                Event::Text(t) if hidden.is_some() => Event::Text(own(t)),
                Event::Code(t) if hidden.is_some() => Event::Code(own(t)),
                Event::Html(t) if hidden.is_some() => Event::Html(own(t)),
                Event::InlineHtml(t) if hidden.is_some() => Event::InlineHtml(own(t)),
                Event::InlineMath(t) if hidden.is_some() => Event::InlineMath(own(t)),
                Event::DisplayMath(t) if hidden.is_some() => Event::DisplayMath(own(t)),
                e => e,
            };
            b.event(e, MdRange::new(base + r.start, base + r.end));
        }
        b.close_implied();
        while !b.open.is_empty() {
            b.end();
        }
        b.t.definitions = definitions;
        broken.sort_by_key(|l| l.1.start);
        broken.dedup();
        for (l, r) in broken {
            b.say("reference-missing", MdSeverity::Problem, l, r);
        }
    }
}

/// Stands for a colon while the parser reads. It takes as much room, so every place stays right.
pub(super) const HIDDEN: char = '\u{1}';
fn hide_containers(src: &str) -> Option<String> {
    let marks = |l: &str| l.trim_start_matches([' ', '\t', '>']).starts_with(":::");
    if src.contains(HIDDEN) || !src.lines().any(marks) {
        return None;
    }
    let mut out = String::with_capacity(src.len());
    for l in src.split_inclusive('\n') {
        if marks(l) {
            out += &l.replacen(":::", "\u{1}\u{1}\u{1}", 1);
        } else {
            out += l;
        }
    }
    Some(out)
}
