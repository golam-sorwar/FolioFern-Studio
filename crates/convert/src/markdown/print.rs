//! A document as pages. The tree is written as harmless HTML and laid out by the engine that prints web
//! pages and Office files, so lists, tables, pictures and notes behave the same everywhere.
use super::{
    cite, code,
    grid::{soft, Tables},
    look, maths,
    pages::{self, Facts, Lies, Sheet},
    parse, registry,
    registry::{Drawing, Fence, Registry, Surface},
    safe::{self, Cleaner},
    source::Offsets,
    Document,
};
use crate::{
    builtin::{
        flow::{Block as Laid, Press, Story},
        html,
        ink::{Ink, Op},
        lines::{Inline, Number, Piece},
        tags::{self, Tags},
    },
    markup::Beside,
    text::{esc, rtl},
};
use ff_core::{
    FfError, MarkdownOptions, MdBlockKind as Block, MdDesign, MdFamily, MdInline, MdInlineKind as Kind, MdLinkForm,
    MdRange, Result, Warning,
};
use ff_pdf::geom::Matrix;
use std::{
    collections::{BTreeMap, HashMap, HashSet},
    fmt::Write,
    rc::Rc,
};

/// Width, height and margin of the paper.
pub type Paper = [f64; 3];

/// Notes and pictures with the same words are written once for every place in the source.
const MESSAGES: usize = 12;
/// Letters of drawings below this size, in points, are named as hard to read.
const SMALLEST: f64 = 4.5;
/// Colours of alerts by what they are called.
const ALERTS: [(&str, &str); 7] = [
    ("note info abstract summary todo", "#0969da"),
    ("tip hint success check done", "#1a7f37"),
    ("important question help faq example", "#8250df"),
    ("warning attention", "#9a6700"),
    ("caution danger error bug failure fail missing", "#cf222e"),
    ("quote cite", "#59636e"),
    ("", "#0969da"),
];

/// What only paper needs: where text may be divided, and stops for numbers of pages.
pub(super) fn paper_style(d: &MdDesign, room: f64) -> String {
    let mut s = format!(
        "pre{{-flows:#8c959f}} .l,.alert .l{{margin:0;-hook:#8c959f}} table{{-flows:#8c959f}} thead tr{{break-inside:avoid}}
figure{{break-inside:avoid}} .caption,.part,.kept,.alert .name{{break-after:avoid}}
.numbered{{-tabs:{mid:.2}pt|center,{room:.2}pt|right;margin-bottom:.8em}}
.toc p{{margin-bottom:.2em;-tabs:{room:.2}pt|right|.}}\n",
        mid = room / 2.0,
    );
    for l in 1..=d.new_page.min(6) {
        let _ = writeln!(s, "h{l}{{break-before:page}}");
    }
    s
}

/// What a document is written for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Target {
    Pages,
    /// Pages that a word processor makes from their parts.
    Word,
    Web,
}
pub(super) struct Writer<'a> {
    pub doc: &'a Document,
    pub options: &'a MarkdownOptions,
    pub target: Target,
    pub ink: &'a mut Ink,
    beside: &'a mut Beside,
    registry: &'a Registry,
    lines: Offsets<'a>,
    pub paper: Sheet,
    /// How the present page lies, and how the document wants it apart from single tables.
    lies: Lies,
    usual: Lies,
    /// The level of the heading whose part lies on its own way.
    until: Option<u8>,
    /// Width and height of the text on a page.
    pub room: [f64; 2],
    /// Room that lists and quotes around the present block take.
    pub inset: f64,
    pub css: String,
    pub facts: Facts,
    pub tables: Tables,
    /// Finished sheets: their text, how they lie, and whether they are the cover.
    pub sheets: Vec<(String, Lies, bool)>,
    pub failed: Option<FfError>,
    pub in_cell: bool,
    pub out: String,
    cleaner: Cleaner,
    pub drawings: Vec<Drawing>,
    /// Drawings in a web page so far, which gives each its own names.
    pub figures: usize,
    /// Text of the notes, in the order they are used.
    pub notes: Vec<String>,
    /// Blocks that define notes, by their label.
    defined: HashMap<String, usize>,
    /// Words for `@fig:name` and the like.
    targets: HashMap<String, String>,
    /// Names of the headings.
    anchors: HashSet<String>,
    said: BTreeMap<&'static str, Vec<String>>,
    in_note: bool,
    /// Notes that only another note mentions. They follow it.
    inner: Vec<(usize, u32)>,
    /// Notes whose text was written or will be.
    noted: HashSet<u32>,
    sources: cite::Library,
    /// The list of sources was printed where the document wants it.
    listed: bool,
}

/// A document with everything that is needed to write it.
pub(super) struct Job<'a> {
    pub doc: &'a Document,
    pub paper: [f64; 3],
    pub options: &'a MarkdownOptions,
    pub registry: &'a Registry,
}
impl<'a> Job<'a> {
    pub fn writer(&self, target: Target, ink: &'a mut Ink, beside: &'a mut Beside) -> Result<Writer<'a>> {
        let paper = Sheet::new(self.paper, self.options)?;
        let files = beside
            .files
            .iter()
            .filter(|f| f.0.to_ascii_lowercase().ends_with(".css"));
        let (mut own, mut ignored) = (String::new(), vec![]);
        for (name, b) in files {
            let s = look::style_file(&String::from_utf8_lossy(b));
            own += &s.css;
            ignored.extend(s.ignored.into_iter().map(|i| format!("{name}, {i}")));
        }
        let mut wr = Writer {
            doc: self.doc,
            options: self.options,
            target,
            ink,
            registry: self.registry,
            lines: Offsets::new(self.doc.text()),
            paper,
            lies: None,
            usual: None,
            until: None,
            room: paper.room(None),
            inset: 0.0,
            css: look::shared(self.options) + &own,
            facts: Facts::of(self.doc),
            tables: Tables::new(),
            sheets: vec![],
            failed: None,
            in_cell: false,
            out: String::new(),
            cleaner: Cleaner::default(),
            drawings: vec![],
            figures: 0,
            notes: vec![],
            defined: HashMap::new(),
            targets: HashMap::new(),
            anchors: self.doc.headings().into_iter().map(|h| h.2.to_owned()).collect(),
            said: BTreeMap::new(),
            in_note: false,
            inner: vec![],
            noted: HashSet::new(),
            sources: cite::Library::read(&beside.files),
            listed: false,
            beside,
        };
        if !ignored.is_empty() {
            wr.said.insert("md-style-ignored", ignored);
        }
        Ok(wr)
    }
}

/// Lays a document out. Files a person chose come from `beside`; nothing else is opened.
pub fn to_pdf(
    doc: &Document,
    paper: Paper,
    options: &MarkdownOptions,
    beside: &mut Beside,
    registry: &Registry,
) -> Result<(Vec<u8>, Vec<Warning>)> {
    if let Some(part) = options.part {
        let own = MarkdownOptions {
            contents: false,
            design: ff_core::MdDesign {
                cover: false,
                margins: None,
                header: String::new(),
                footer: String::new(),
                new_page: 0,
                notes_last: true,
                ..options.design.clone()
            },
            ..options.clone()
        };
        return laid_out(&doc.part(part)?, paper, &own, beside, registry);
    }
    laid_out(doc, paper, options, beside, registry)
}
fn laid_out(
    doc: &Document,
    paper: Paper,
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
    let mut ink = Ink::new();
    let size = (options.size as f64).clamp(6.0, 32.0);
    let mut wr = job.writer(Target::Pages, &mut ink, beside)?;
    let (paper, facts) = (wr.paper, wr.facts.clone());
    let shared = std::mem::take(&mut wr.css);
    let css_for = |lies| shared.clone() + &paper_style(&options.design, paper.room(lies)[0]);
    wr.css = css_for(None);
    wr.whole();
    wr.leaf(None);
    if let Some(e) = wr.failed {
        return Err(e);
    }
    let (sheets, notes) = (std::mem::take(&mut wr.sheets), std::mem::take(&mut wr.notes));
    let (all, warnings) = (std::mem::take(&mut wr.drawings), wr.warnings());
    if sheets.iter().all(|s| s.2) {
        return Err(FfError::invalid("the document is empty"));
    }
    // From here on the document itself says what each part is.
    ink.tags = Some(Tags::default());
    let mut story = Story {
        collapse: true,
        ..Default::default()
    };
    let cover = sheets[0].2;
    for (body, lies, front) in sheets {
        let css = css_for(lies);
        let page = format!("<body>{body}</body>");
        let mut s = html::section(&page, &css, paper.section(lies), &mut ink)?;
        if front {
            s.valign = 0.35;
        } else {
            let strip = |t: &str, ink: &mut Ink| pages::strip(t, &facts, &css, options, &paper.section(lies), ink);
            // Running lines are not part of the text.
            let tags = ink.tags.take();
            s.headers[0] = strip(&options.design.header, &mut ink)?;
            s.footers[0] = strip(&options.design.footer, &mut ink)?;
            ink.tags = tags;
            s.first = options.design.plain_first && !cover && story.sections.is_empty();
        }
        story.sections.push(s);
    }
    let small = css_for(None) + &format!("body{{font-size:{:.2}pt}} p{{margin-bottom:.3em}}", size * 0.82);
    for (i, n) in notes.iter().enumerate() {
        if let Some(t) = &mut ink.tags {
            t.now = t.notes.get(&i).copied().unwrap_or(tags::NONE);
        }
        let n = format!("<body>{n}</body>");
        story
            .notes
            .push(html::section(&n, &small, paper.section(None), &mut ink)?.blocks);
    }
    draw(&mut story, all);
    if options.design.notes_last {
        // The line between the text and its notes is there for the eye alone.
        let tags = ink.tags.take();
        let line = html::section("<body><hr></body>", &small, paper.section(None), &mut ink)?;
        ink.tags = tags;
        let notes: Vec<Vec<Laid>> = std::mem::take(&mut story.notes);
        if let Some(s) = story.sections.last_mut().filter(|_| !notes.is_empty()) {
            s.blocks.extend(line.blocks);
            s.blocks.extend(notes.into_iter().flatten());
        }
    }
    let mut pages = Press::story(&mut ink, &story)?;
    let spills = pages::spills(&pages, paper.margin, ink.tags.as_ref());
    if options.part.is_some() {
        pages::crop(&mut pages, paper.margin);
    }
    let (mut d, mut told) = ink.finish(pages)?;
    describe(&facts, &mut d)?;
    told.extend(warnings);
    if !spills.is_empty() {
        let list = spills.iter().take(MESSAGES).map(|(p, what, line)| match line {
            Some(l) => format!("page {p}: {what} (line {l})"),
            None => format!("page {p}: {what}"),
        });
        let more = spills.len().saturating_sub(MESSAGES);
        let more = if more > 0 {
            format!("; {more} more")
        } else {
            String::new()
        };
        let detail = list.collect::<Vec<_>>().join("; ") + &more;
        told.push(Warning::new("md-overflow", detail));
    }
    Ok((d.save()?, told))
}
/// Title, author and language come from the front matter or the first heading. Nothing else is added.
fn describe(f: &Facts, d: &mut ff_pdf::Doc) -> Result<()> {
    for (k, v) in [("Title", &f.title), ("Author", &f.author)] {
        if !v.trim().is_empty() {
            d.info_mut()?.set(k, lopdf::text_string(v));
        }
    }
    if !f.title.trim().is_empty() {
        let show = lopdf::Dictionary::from_iter([("DisplayDocTitle", true.into())]);
        d.catalog_mut()?.set("ViewerPreferences", show);
    }
    if !f.language.is_empty() {
        let language = lopdf::Object::string_literal(f.language.as_str());
        d.catalog_mut()?.set("Lang", language);
    }
    Ok(())
}

impl Writer<'_> {
    /// What was said while the document was written.
    pub fn warnings(&mut self) -> Vec<Warning> {
        let mut out = vec![];
        for (code, list) in std::mem::take(&mut self.said) {
            let more = list.len().saturating_sub(MESSAGES);
            let mut detail = list[..list.len() - more].join("; ");
            if more > 0 {
                let _ = write!(detail, "; {more} more");
            }
            out.push(Warning::new(code, detail));
        }
        let left: Vec<String> = self.beside.missing.iter().take(MESSAGES).cloned().collect();
        if !left.is_empty() {
            out.push(Warning::new("files-not-chosen", left.join(", ")));
        }
        if self.cleaner.removed {
            out.push(Warning::new(
                "active-content-removed",
                "scripts and linked files were not loaded",
            ));
        }
        out
    }
    /// Whether the present place is outside of every list, quote and written HTML, so a page may end here.
    pub fn free(&self) -> bool {
        self.target != Target::Web && self.inset == 0.0 && self.cleaner.depth() == 0 && !self.in_note
    }
    /// Ends the present sheet and lets the next one lie as given.
    pub fn leaf(&mut self, next: Lies) {
        if !self.out.trim().is_empty() {
            self.sheets.push((std::mem::take(&mut self.out), self.lies, false));
        }
        self.lies = next;
        self.room = self.paper.room(next);
    }
    fn lie(&mut self, next: Lies) {
        if self.paper.size(next) != self.paper.size(self.lies) && self.paper.takes(next) {
            self.leaf(next);
        }
    }
    /// Wishes of the document for how its pages lie: `<!-- landscape -->`, or a heading with `{.landscape}`
    /// for everything below it.
    fn orient(&mut self, i: usize) {
        let doc = self.doc;
        let b = &doc.tree().blocks[i];
        let named = |t: &str| match t {
            "landscape" => Some(true),
            "portrait" => Some(false),
            _ => None,
        };
        match &b.kind {
            Block::Comment => {
                let t = doc.text()[b.range.at()].trim();
                let t = t.trim_start_matches("<!--").trim_end_matches("-->").trim();
                if let Some(l) = named(&t.to_ascii_lowercase()) {
                    (self.usual, self.until) = (Some(l), None);
                }
            }
            Block::Heading { level, .. } => {
                if self.until.is_some_and(|u| *level <= u) {
                    (self.usual, self.until) = (None, None);
                }
                if let Some(l) = b.attributes.classes.iter().find_map(|c| named(c)) {
                    (self.usual, self.until) = (Some(l), Some(*level));
                }
            }
            _ => return,
        }
        self.lie(self.usual);
    }
    pub fn whole(&mut self) {
        let t = self.doc.tree();
        for (i, b) in t.blocks.iter().enumerate() {
            if let Block::Footnote { label, .. } = &b.kind {
                self.defined.entry(label.to_lowercase()).or_insert(i);
            }
        }
        self.targets = self.doc.names();
        for d in &t.diagnostics {
            let code = match d.code.as_str() {
                "reference-missing" | "note-missing" | "link-target-missing" => "md-not-found",
                "table-cells-extra" => "md-cells-left-out",
                "container-kept" => "md-kept-as-source",
                "nested-too-deep" => "md-too-deep",
                _ => continue,
            };
            let detail = if d.detail.is_empty() {
                &self.doc.text()[d.range.at()]
            } else {
                &d.detail
            };
            let detail = detail.lines().next().unwrap_or("").chars().take(80).collect::<String>();
            self.said
                .entry(code)
                .or_default()
                .push(format!("line {}: {detail}", d.line));
        }
        if self.doc.source().guessed() {
            self.said.entry("md-encoding-guessed").or_default();
        }
        if self.options.design.cover {
            if self.facts.title.trim().is_empty() {
                self.said.insert(
                    "md-no-title",
                    vec!["title in the front matter, or a first heading".into()],
                );
            } else if self.target != Target::Web {
                self.sheets.push((self.facts.cover(), None, true));
            } else {
                self.out += &self.facts.cover();
            }
        }
        if self.options.contents && !t.blocks.iter().any(|b| b.kind == Block::Contents) {
            self.contents();
            if self.options.design.cover && self.target != Target::Web {
                self.out += "<div style=\"break-after:page\"></div>";
            }
        }
        self.cited();
        self.blocks(None);
        self.out += &self.cleaner.close(0);
        self.references();
    }
    pub fn say(&mut self, code: &'static str, at: MdRange, words: &str) {
        let line = self.lines.position(at.start as usize).0;
        self.said.entry(code).or_default().push(format!("line {line}: {words}"));
    }
    fn blocks(&mut self, parent: Option<usize>) {
        let floor = self.cleaner.depth();
        let doc = self.doc;
        let list: Vec<usize> = doc.tree().children(parent).collect();
        let outer = parent.is_none() && self.target != Target::Web;
        let mut k = 0;
        while k < list.len() {
            if outer && self.free() {
                self.orient(list[k]);
                // A table that needs the long side of the paper takes its heading and caption along.
                let table = self.led(&list[k..]).filter(|t| self.table_fit(*t));
                if let Some(t) = table {
                    let caption = |i: &usize| matches!(doc.tree().blocks[*i].kind, Block::Caption { .. });
                    let mut end = list.iter().position(|i| *i == t).unwrap_or(k) + 1;
                    end += list.get(end).is_some_and(caption) as usize;
                    self.lie(Some(true));
                    list[k..end].iter().for_each(|i| self.block(*i, floor));
                    self.lie(self.usual);
                    k = end;
                    continue;
                }
            }
            self.block(list[k], floor);
            k += 1;
        }
        self.out += &self.cleaner.close(floor);
    }
    fn block(&mut self, i: usize, floor: usize) {
        let from = self.out.len();
        self.block_in(i, floor);
        if self.target != Target::Pages {
            return;
        }
        // Its first tag says where it stands in the source.
        let new = self.out.get(from..).unwrap_or_default().as_bytes();
        let opens = |w: &[u8]| w[0] == b'<' && w[1].is_ascii_alphabetic();
        if let Some(at) = new.windows(2).position(opens) {
            let end = new[at + 1..]
                .iter()
                .position(|b| !b.is_ascii_alphanumeric() && *b != b'-');
            let line = self.lines.position(self.doc.tree().blocks[i].range.start as usize).0;
            self.out
                .insert_str(from + at + 1 + end.unwrap_or(0), &format!(" x-at={line}"));
        }
    }
    fn block_in(&mut self, i: usize, floor: usize) {
        let doc = self.doc;
        let b = &doc.tree().blocks[i];
        if b.kind != Block::Html {
            self.out += &self.cleaner.before_markdown();
        }
        let id = b
            .attributes
            .id
            .as_deref()
            .map(|i| format!(" id=\"{}\"", esc(i)))
            .unwrap_or_default();
        let dir = |words: &str| if rtl(words) { " dir=\"rtl\"" } else { "" };
        match &b.kind {
            Block::Heading { level, anchor, .. } => {
                let d = dir(&parse::words(&b.inlines));
                let _ = write!(self.out, "<h{level} id=\"{}\"{d}>", esc(anchor));
                self.line(&b.inlines);
                let _ = write!(self.out, "</h{level}>");
            }
            Block::Paragraph => {
                if b.inlines.is_empty() {
                    return;
                }
                let _ = write!(self.out, "<p{id}{}>", dir(&parse::words(&b.inlines)));
                self.line(&b.inlines);
                self.out += "</p>";
            }
            Block::Quote => {
                self.out += "<blockquote>";
                self.inside(12.6, |me| me.blocks(Some(i)));
                self.out += "</blockquote>";
            }
            Block::Alert { name, title, .. } => {
                let own = |list: &str| list.split(' ').any(|l| l == name);
                let colour = ALERTS.iter().find(|a| own(a.0)).unwrap_or(&ALERTS[6]).1;
                let title = if title.is_empty() {
                    let mut c = name.chars();
                    c.next().map_or(String::new(), |f| f.to_uppercase().chain(c).collect())
                } else {
                    title.clone()
                };
                let _ = write!(
                    self.out,
                    "<div class=\"alert\" style=\"border-left-color:{colour}\"><p class=\"name\" style=\"color:{colour}\"{}>{}</p>",
                    dir(&title),
                    esc(&title)
                );
                self.inside(12.6, |me| me.blocks(Some(i)));
                self.out += "</div>";
            }
            Block::List {
                ordered, start, tight, ..
            } => {
                let tree = doc.tree();
                let items: Vec<usize> = tree.children(Some(i)).collect();
                let tasks = !ordered
                    && items
                        .iter()
                        .all(|k| matches!(tree.blocks[*k].kind, Block::Item { task: Some(_), .. }));
                let tag = if *ordered { "ol" } else { "ul" };
                let class = format!(
                    "{}{}",
                    if *tight { "tight " } else { "" },
                    if tasks { "tasks" } else { "" }
                );
                let first = items.first().and_then(|k| {
                    tree.blocks[*k + 1..tree.blocks[*k].next as usize]
                        .iter()
                        .find(|b| !b.inlines.is_empty())
                });
                let d = first.map_or("", |b| dir(&parse::words(&b.inlines)));
                let start = if *ordered && *start != 1 {
                    format!(" start=\"{start}\"")
                } else {
                    String::new()
                };
                let _ = write!(self.out, "<{tag} class=\"{class}\"{start}{d}>");
                let deep = self.options.size as f64 * if tasks { 1.2 } else { 2.0 };
                self.inside(deep, |me| items.into_iter().for_each(|k| me.block(k, floor)));
                let _ = write!(self.out, "</{tag}>");
            }
            Block::Item { task, .. } => {
                self.out += "<li>";
                let next = doc.tree().blocks.get(i + 1).filter(|_| b.next as usize > i + 1);
                let sign = task.map(|t| if t { "[x] " } else { "[ ] " });
                if let Some(s) = sign {
                    if next.is_some_and(|n| n.kind == Block::Paragraph) {
                        // The box stands in the line of its words.
                        let floor = self.cleaner.depth();
                        let n = &doc.tree().blocks[i + 1];
                        let _ = write!(self.out, "<p{}>", dir(&parse::words(&n.inlines)));
                        self.out += &box_for(self.target, s);
                        self.line(&n.inlines);
                        self.out += "</p>";
                        for k in doc.tree().children(Some(i)).skip(1) {
                            self.block(k, floor);
                        }
                        self.out += &self.cleaner.close(floor);
                        self.out += "</li>";
                        return;
                    }
                    self.out += &box_for(self.target, s);
                }
                self.blocks(Some(i));
                self.out += "</li>";
            }
            Block::Code {
                language,
                title,
                numbered,
                ..
            } => {
                if let Some(t) = title {
                    let _ = write!(self.out, "<p class=\"kept\" style=\"color:#59636e\">{}</p>", esc(t));
                }
                let code = self.doc.code(i);
                self.code(language, &code, *numbered || self.options.line_numbers);
            }
            Block::Extension { family, language, info } => self.fence(i, *family, language, info),
            Block::Maths { number, anchor } => {
                let tex = b.inlines.first().map_or("", |n| n.text.as_str());
                let id = anchor
                    .as_ref()
                    .map(|a| format!(" id=\"{}\"", esc(a)))
                    .unwrap_or_default();
                match self.formula(tex, true, b.content) {
                    Some(d) => match number {
                        Some(n) if self.target != Target::Web => {
                            let _ = write!(self.out, "<p class=\"numbered\"{id}><x-tab>{d}<x-tab>({n})</p>");
                        }
                        Some(n) => {
                            let _ = write!(
                                self.out,
                                "<p class=\"drawing\"{id}>{d} <span class=\"no\">({n})</span></p>"
                            );
                        }
                        None => {
                            let _ = write!(self.out, "<p class=\"drawing\"{id}>{d}</p>");
                        }
                    },
                    None => {
                        let _ = write!(self.out, "<pre{id}>{}</pre>", esc(tex.trim_matches(['\n', '\r'])));
                    }
                }
            }
            Block::Table { .. } => self.table(i),
            Block::Rule => self.out += "<hr>",
            Block::Html => {
                let text: String = b.inlines.iter().map(|n| n.text.as_str()).collect();
                let beside = &mut *self.beside;
                self.out += &self.cleaner.put(&text, floor, &mut |a| beside.picture(a));
            }
            Block::Definitions => {
                self.out += "<dl>";
                for k in doc.tree().children(Some(i)) {
                    let (tag, own) = match doc.tree().blocks[k].kind {
                        Block::Term => ("dt", true),
                        _ => ("dd", false),
                    };
                    let _ = write!(self.out, "<{tag}>");
                    if own {
                        self.line(&doc.tree().blocks[k].inlines);
                    } else {
                        self.inside(self.options.size as f64 * 1.8, |me| me.blocks(Some(k)));
                    }
                    let _ = write!(self.out, "</{tag}>");
                }
                self.out += "</dl>";
            }
            Block::Figure { number } => {
                let Some(MdInline {
                    kind: Kind::Image { title, .. },
                    ..
                }) = b.inlines.first()
                else {
                    return;
                };
                let side = b
                    .attributes
                    .get("align")
                    .filter(|a| ["left", "center", "right"].contains(a));
                let side = side.map_or(String::new(), |a| format!(" style=\"text-align:{a}\""));
                let _ = write!(self.out, "<figure{id}{side}>");
                let size = |k: &str| {
                    let v = b.attributes.get(k)?;
                    let n = v.trim_end_matches(['%', 'p', 'x', 't', 'c', 'm', 'i', 'n']);
                    n.parse::<f64>()
                        .is_ok_and(|n| n > 0.0 && n < 10_000.0)
                        .then(|| format!("{k}:{v}"))
                };
                let sizes: Vec<String> = ["width", "height"].iter().filter_map(|k| size(k)).collect();
                self.picture(&b.inlines, 0, &sizes.join(";"));
                let words = if title.is_empty() && number.is_some() {
                    parse::words(&b.inlines)
                } else {
                    title.clone()
                };
                let name = number.map(|n| format!("Figure {n}")).unwrap_or_default();
                let both = [name, words]
                    .into_iter()
                    .filter(|w| !w.is_empty())
                    .collect::<Vec<_>>()
                    .join(": ");
                if !both.is_empty() {
                    let _ = write!(self.out, "<figcaption{}>{}</figcaption>", dir(&both), esc(&both));
                }
                self.out += "</figure>";
            }
            Block::Caption { number } => {
                let _ = write!(
                    self.out,
                    "<p class=\"caption\" x-role=\"Caption\"{id}{}>",
                    dir(&parse::words(&b.inlines))
                );
                if let Some(n) = number {
                    let _ = write!(self.out, "Table {n}: ");
                }
                self.line(&b.inlines);
                self.out += "</p>";
            }
            Block::Contents => self.contents(),
            Block::PageBreak => self.out += "<div style=\"break-after:page\"></div>",
            Block::Sources => self.references(),
            Block::Comment
            | Block::FrontMatter { .. }
            | Block::Footnote { .. }
            | Block::Row { .. }
            | Block::Cell { .. }
            | Block::Term
            | Block::Description => {}
        }
    }
    /// Writes what stands further in than its surroundings.
    fn inside(&mut self, by: f64, f: impl FnOnce(&mut Self)) {
        self.inset += by;
        f(self);
        self.inset -= by;
    }
    fn contents(&mut self) {
        let all = self.doc.headings();
        // The only heading of the first level is the title.
        let single = all.iter().filter(|h| h.1 == 1).count() == 1;
        let least = if single { 2 } else { 1 };
        let depth = self.options.design.depth.clamp(1, 6);
        let list: Vec<_> = all
            .iter()
            .filter(|h| h.1 >= least && h.1 < least + depth)
            .take(5000)
            .collect();
        self.out += "<div class=\"toc\" x-role=\"TOC\">";
        for (_, level, anchor, words) in list {
            let a = esc(anchor);
            let number = match self.target {
                Target::Pages | Target::Word => format!("<x-tab><x-ref to=\"{a}\" was=\"\">"),
                Target::Web => String::new(),
            };
            let _ = write!(
                self.out,
                "<p{} style=\"padding-left:{}pt\" x-role=\"TOCI\"><a href=\"#{a}\">{}</a>{number}</p>",
                if rtl(words) { " dir=\"rtl\"" } else { "" },
                (level - least) as usize * 14,
                esc(words)
            );
        }
        self.out += "</div>";
    }
    fn code(&mut self, language: &str, code: &str, numbered: bool) {
        let code = code.strip_suffix('\n').unwrap_or(code);
        let lines: Vec<String> = code.split('\n').map(untabbed).collect();
        let wide = lines.len().to_string().len();
        let web = self.target == Target::Web;
        self.out += if web { "<pre><code>" } else { "<pre>" };
        for (i, l) in code::paint(language, &lines).iter().enumerate() {
            if web {
                self.out += if i > 0 { "\n" } else { "" };
            } else {
                // Lines that are too long go on two letters further in than they began. A letter of the font for
                // code takes six tenths of its size.
                let blank = lines[i].len() - lines[i].trim_start_matches(' ').len();
                let deep = blank.min(40) + 2 + if numbered { wide + 2 } else { 0 };
                let deep = deep as f64 * 0.6;
                let _ = write!(
                    self.out,
                    "<p class=\"l\" style=\"padding-left:{deep:.1}em;text-indent:-{deep:.1}em\">"
                );
                if lines[i].is_empty() && !numbered && self.target == Target::Pages {
                    // An empty line has its height too.
                    self.out.push('\u{200B}');
                }
            }
            if numbered {
                let _ = write!(self.out, "<span class=\"no\" x-role=\"\">{:>wide$}  </span>", i + 1);
            }
            for (hue, words) in l {
                let theme = self.options.design.code;
                match look::hue(theme, *hue) {
                    None => self.out += &esc(words),
                    Some(c) => {
                        let bold = if look::heavy(theme, *hue) {
                            ";font-weight:bold"
                        } else {
                            ""
                        };
                        let _ = write!(self.out, "<span style=\"color:{c}{bold}\">{}</span>", esc(words));
                    }
                }
            }
            if !web {
                self.out += "</p>";
            }
        }
        self.out += if web { "</code></pre>" } else { "</pre>" };
    }
    /// A drawing, or its source with a label that says so.
    fn fence(&mut self, i: usize, family: MdFamily, language: &str, info: &str) {
        let source = self.doc.code(i);
        let b = &self.doc.tree().blocks[i];
        if family == MdFamily::Maths {
            if let Some(d) = self.formula(&source, true, b.range) {
                let _ = write!(self.out, "<p class=\"drawing\">{d}</p>");
                return;
            }
        }
        let name = registry::label(language, &source);
        let fence = Fence {
            family,
            language,
            info,
            source: &source,
        };
        let registry = self.registry;
        if let Some(r) = registry.find(family, language) {
            let on = &mut Surface {
                ink: self.ink,
                width: self.room[0],
                height: self.room[1],
                size: self.options.size as f64,
                files: &self.beside.files,
            };
            match r.draw(&fence, on) {
                Ok(d) => return self.figure(i, name, d),
                Err(t) => {
                    let at = self.doc.code_place(i, t.line, t.column);
                    let words = format!("{name}: {}", t.message);
                    self.say("md-drawing-failed", MdRange::new(at, at), &words);
                }
            }
        } else if family != MdFamily::Maths {
            self.say("md-drawings-as-source", b.range, name);
        }
        let _ = write!(
            self.out,
            "<p class=\"kept\">{name} ({}), shown as its source</p>",
            esc(language)
        );
        self.code("", &source, false);
    }
    /// A finished drawing with its caption, as large as the page and the wishes behind the language allow:
    /// `fit=turn` turns it, `fit=tiles` divides it, `caption="…"` writes below it and `data=table` lists
    /// its numbers.
    fn figure(&mut self, i: usize, name: &str, d: Drawing) {
        for n in &d.notes {
            let at = self.doc.code_place(i, n.line, n.column);
            self.say(
                "md-drawing-part",
                MdRange::new(at, at),
                &format!("{name}: {}", n.message),
            );
        }
        let b = &self.doc.tree().blocks[i];
        let wish = |k: &str| b.attributes.get(k).unwrap_or("");
        let [w, h] = self.room;
        // A screen has no edge below, and a reader can make a drawing larger there.
        let (w, h, way) = match self.target {
            Target::Pages | Target::Word => (w - self.inset, h, wish("fit")),
            Target::Web => (1e6, 1e6, ""),
        };
        let table = if wish("data") == "table" {
            d.table.clone()
        } else {
            vec![]
        };
        let share = wish("width")
            .strip_suffix('%')
            .and_then(|p| p.parse::<f64>().ok())
            .map_or(1.0, |p| (p / 100.0).clamp(0.05, 1.0));
        let small = |k: f64| k * self.options.size as f64 * 0.8 < SMALLEST;
        let fit = |dw: f64, dh: f64| (w * share / dw).min((h - 60.0) / dh).min(1.0);
        let id = b.attributes.id.as_deref().map(|i| format!(" id=\"{}\"", esc(i)));
        let mut parts = vec![];
        match way {
            "turn" => {
                if small(fit(d.h, d.w)) {
                    self.say(
                        "md-drawing-small",
                        b.range,
                        &format!("{name}, even turned; try fit=tiles"),
                    );
                }
                parts.push((
                    Drawing {
                        w: d.h,
                        h: d.w,
                        alt: d.alt,
                        ops: vec![Op::Group {
                            m: Matrix([0.0, -1.0, 1.0, 0.0, 0.0, d.w]),
                            clip: None,
                            ops: d.ops,
                        }],
                        ..Default::default()
                    },
                    String::new(),
                ));
            }
            "tiles" => parts = tiles(d, w, h - 70.0),
            _ => {
                if small(fit(d.w, d.h)) {
                    self.say(
                        "md-drawing-small",
                        b.range,
                        &format!("{name}; try fit=turn or fit=tiles"),
                    );
                }
                parts.push((d, String::new()));
            }
        }
        let _ = write!(self.out, "<figure{}>", id.unwrap_or_default());
        for (mut d, words) in parts {
            let k = fit(d.w, d.h);
            if k < 1.0 {
                d.ops = vec![Op::Group {
                    m: Matrix::scale(k, k),
                    clip: None,
                    ops: d.ops,
                }];
                (d.w, d.h) = (d.w * k, d.h * k);
            }
            let d = self.place(d, "Figure");
            let _ = write!(self.out, "<p class=\"drawing\" x-role=\"-\">{d}</p>");
            if !words.is_empty() {
                let _ = write!(self.out, "<figcaption>{}</figcaption>", esc(&words));
            }
        }
        let caption = wish("caption");
        if !caption.is_empty() {
            let dir = if rtl(caption) { " dir=\"rtl\"" } else { "" };
            let _ = write!(self.out, "<figcaption{dir}>{}</figcaption>", esc(caption));
        }
        self.out += "</figure>";
        if let Some((head, rows)) = table.split_first() {
            let row = |r: &Vec<String>, tag: &str| {
                let cells: String = r.iter().map(|c| format!("<{tag}>{}</{tag}>", esc(c))).collect();
                format!("<tr>{cells}</tr>")
            };
            let _ = write!(self.out, "<table><thead>{}</thead>", row(head, "th"));
            rows.iter().for_each(|r| self.out += &row(r, "td"));
            self.out += "</table>";
        }
    }
    /// Finds out what the document cites before the first page is written.
    fn cited(&mut self) {
        let t = self.doc.tree();
        let style = t
            .meta
            .iter()
            .find(|m| m.key == "citation-style")
            .and_then(|m| m.values.first());
        let numeric =
            style.is_some_and(|s| matches!(s.to_lowercase().as_str(), "numeric" | "numbers" | "ieee" | "vancouver"));
        if let Some(m) = t.meta.iter().find(|m| m.key == "csl") {
            self.say("md-kept-as-source", m.range, "style files for sources are not read");
        }
        let mut keys = vec![];
        for n in t.blocks.iter().flat_map(|b| &b.inlines) {
            let Kind::Citation { items, .. } = &n.kind else {
                continue;
            };
            for i in items {
                if !self.sources.knows(&i.key) {
                    self.say("md-not-found", n.range, &format!("@{}", i.key));
                }
                keys.push(i.key.clone());
            }
        }
        self.sources.cite(keys.into_iter(), numeric);
    }
    fn references(&mut self) {
        let list = self.sources.list();
        if std::mem::replace(&mut self.listed, true) || list.is_empty() {
            return;
        }
        // Written where the document has no place for it, the list needs a name.
        let own = self.doc.tree().blocks.iter().any(|b| b.kind == Block::Sources);
        if !own {
            self.out += "<h2>References</h2>";
        }
        let _ = write!(self.out, "<div class=\"refs\">{}</div>", list.concat());
    }
    fn formula(&mut self, tex: &str, display: bool, at: MdRange) -> Option<String> {
        match maths::draw(
            self.ink,
            tex,
            self.options.size as f64 * if display { 1.08 } else { 1.0 },
            display,
            [31, 35, 40],
        ) {
            Ok(mut d) => {
                d.alt = tex.trim().to_owned();
                Some(self.place(d, "Formula"))
            }
            Err(t) => {
                let source = &self.doc.text()[at.at()];
                let start = at.start as usize + source.find(tex).unwrap_or(0);
                let lines = Offsets::new(self.doc.text());
                let (line, column) = lines.position(start);
                let column = if t.line == 0 {
                    column + t.column as u32
                } else {
                    t.column as u32 + 1
                };
                let line = line + t.line as u32;
                self.said
                    .entry("md-formulas-as-source")
                    .or_default()
                    .push(format!("line {line}, column {column}: {}", t.message));
                None
            }
        }
    }
    /// Keeps a drawing for later and writes where it goes. Too large ones are made smaller.
    fn place(&mut self, mut d: Drawing, role: &str) -> String {
        if self.target == Target::Web {
            return self.web_drawing(d);
        }
        let [w, h] = self.room;
        let k = (w / d.w.max(0.1)).min((h - 40.0) / d.h.max(0.1)).min(1.0);
        d = if k < 1.0 {
            Drawing {
                w: d.w * k,
                h: d.h * k,
                drop: d.drop * k,
                ops: vec![Op::Group {
                    m: Matrix([k, 0.0, 0.0, k, 0.0, 0.0]),
                    clip: None,
                    ops: std::mem::take(&mut d.ops),
                }],
                ..d
            }
        } else {
            d
        };
        // The slot of a page number holds its place in the line; no name in a document has a space.
        let n = self.drawings.len();
        let slot = format!(
            "<x-ref to=\"draw {n}\" was=\"\" x-role=\"{role}\" alt=\"{}\">",
            esc(&d.alt)
        );
        self.drawings.push(d);
        slot
    }
    fn picture(&mut self, list: &[MdInline], i: usize, sizes: &str) {
        let Kind::Image { asset, .. } = list[i].kind else {
            return;
        };
        let alt = parse::words(&list[i + 1..list[i].next as usize]);
        let address = &self.doc.tree().assets[asset as usize].address;
        // Pictures inside the text may be vector ones, which are not written into another document unread.
        let own = address
            .strip_prefix("data:image/")
            .filter(|k| {
                self.target == Target::Pages || ["png;", "jpeg;", "jpg;", "gif;"].iter().any(|n| k.starts_with(n))
            })
            .map(|_| address.clone());
        match own.or_else(|| self.beside.picture(address)) {
            Some(d) => {
                let _ = write!(
                    self.out,
                    "<img src=\"{}\" alt=\"{}\" style=\"{}\">",
                    esc(&d),
                    esc(&alt),
                    esc(sizes)
                );
            }
            None => {
                let name = &self.doc.tree().assets[asset as usize].name;
                let words = if alt.is_empty() { name.clone() } else { alt };
                let _ = write!(self.out, "<span style=\"color:#9a6700\">[{}]</span>", esc(&words));
            }
        }
    }
    pub fn line(&mut self, list: &[MdInline]) {
        let floor = self.cleaner.depth();
        self.parts(list, 0, list.len());
        self.out += &self.cleaner.close(floor);
    }
    fn parts(&mut self, list: &[MdInline], from: usize, to: usize) {
        let mut i = from;
        while i < to {
            let n = &list[i];
            let next = (n.next as usize).clamp(i + 1, to);
            // Words of a script are no text. Where its end is missing, nothing is hidden.
            let ends = |n: &MdInline| n.kind == Kind::Html && n.text.starts_with("</");
            if n.kind != Kind::Html && self.cleaner.silent() && list[next..to].iter().any(ends) {
                i = next;
                continue;
            }
            let around = |me: &mut Self, tag: &str| {
                let _ = write!(me.out, "<{tag}>");
                me.parts(list, i + 1, next);
                let _ = write!(me.out, "</{tag}>");
            };
            match &n.kind {
                Kind::Text => self.out += &self.plain(&n.text),
                Kind::Code => {
                    let _ = write!(self.out, "<code>{}</code>", self.plain(&n.text));
                }
                Kind::Emphasis => around(self, "em"),
                Kind::Strong => around(self, "strong"),
                Kind::Strike => around(self, "del"),
                Kind::Highlight => around(self, "mark"),
                Kind::Raised => around(self, "sup"),
                Kind::Lowered => around(self, "sub"),
                Kind::SoftBreak => self.out.push(' '),
                Kind::HardBreak => self.out += "<br>",
                Kind::Link { to, form, .. } => match self.address(to, *form) {
                    Some(a) => {
                        let _ = write!(self.out, "<a href=\"{}\">", esc(&a));
                        self.parts(list, i + 1, next);
                        self.out += "</a>";
                    }
                    None => self.parts(list, i + 1, next),
                },
                Kind::Image { .. } => self.picture(list, i, ""),
                Kind::Maths { display } => match self.formula(&n.text, *display, n.range) {
                    Some(d) => self.out += &d,
                    None => {
                        let _ = write!(self.out, "<code>{}</code>", esc(&self.doc.text()[n.range.at()]));
                    }
                },
                Kind::Html => {
                    let beside = &mut *self.beside;
                    self.out += &self.cleaner.put(&n.text, 0, &mut |a| beside.picture(a));
                }
                Kind::Note { label, number, .. } => self.note(label, *number),
                Kind::Citation { items, narrative } => match self.sources.citation(items, *narrative) {
                    Some(c) => self.out += &c,
                    None => self.out += &esc(&n.text),
                },
                Kind::Reference { to } => match self.targets.get(to) {
                    Some(w) => {
                        let _ = write!(self.out, "<a href=\"#{}\">{}</a>", esc(to), esc(w));
                    }
                    None => self.out += &esc(&n.text),
                },
            }
            i = next;
        }
    }
    /// Words, with places where long ones may be divided. Tables do that themselves, after measuring.
    fn plain(&self, t: &str) -> String {
        let t = esc(t);
        if self.target == Target::Pages && !self.in_cell {
            soft(&t, 20)
        } else {
            t
        }
    }
    /// Where a link leads, if that is a place a file may point to.
    fn address(&self, to: &str, form: MdLinkForm) -> Option<String> {
        let Some(a) = to.strip_prefix('#') else {
            return safe::link(to);
        };
        let slug = form == MdLinkForm::Wiki && !self.anchors.contains(a);
        Some(if slug {
            format!("#{}", parse::slug(a))
        } else {
            format!("#{a}")
        })
    }
    fn note(&mut self, label: &str, number: u32) {
        let Some(at) = self.defined.get(&label.to_lowercase()).copied() else {
            return;
        };
        let first = self.noted.insert(number);
        if self.target == Target::Web {
            let own = if first {
                format!(" id=\"note-back-{number}\"")
            } else {
                String::new()
            };
            let _ = write!(self.out, "<sup><a{own} href=\"#note-{number}\">{number}</a></sup>");
        } else if !first || self.in_note {
            let _ = write!(self.out, "<sup>{number}</sup>");
        }
        if !first {
            return;
        }
        if self.in_note {
            self.inner.push((at, number));
            return;
        }
        self.note_text(at, number, true);
        while !self.inner.is_empty() {
            let (at, number) = self.inner.remove(0);
            self.note_text(at, number, false);
        }
    }
    /// Writes the text of a note. A note that only another one mentions has no number here.
    fn note_text(&mut self, at: usize, number: u32, here: bool) {
        let web = self.target == Target::Web;
        let out = std::mem::take(&mut self.out);
        let celled = std::mem::take(&mut self.in_cell);
        self.in_note = true;
        self.blocks(Some(at));
        self.in_note = false;
        self.in_cell = celled;
        let mut body = std::mem::replace(&mut self.out, out);
        if web {
            let back = format!(" <a href=\"#note-back-{number}\">↩</a>");
            let end = body.rfind("</p>").unwrap_or(body.len());
            body.insert_str(end, &back);
            self.notes
                .push(format!("<li id=\"note-{number}\" value=\"{number}\">{body}</li>"));
            return;
        }
        // Word processors number their notes themselves.
        let mark = match self.target {
            Target::Word => String::new(),
            _ => format!("<sup>{number}</sup><x-s n=1>"),
        };
        match body.find("<p").and_then(|p| body[p..].find('>').map(|e| p + e + 1)) {
            Some(i) => body.insert_str(i, &mark),
            None => body.insert_str(0, &mark),
        }
        let label = if here { number.to_string() } else { String::new() };
        if !here && self.target == Target::Word {
            // There the number can't be left out.
            self.out += "<sup>, </sup>";
        }
        let _ = write!(self.out, "<x-note n={} label=\"{label}\">", self.notes.len());
        self.notes.push(body);
    }
}
/// Tabs as the room they take.
fn untabbed(l: &str) -> String {
    let mut out = String::with_capacity(l.len());
    let mut col = 0;
    for c in l.trim_end_matches('\r').chars() {
        let n = if c == '\t' { 4 - col % 4 } else { 1 };
        (0..n).for_each(|_| out.push(if c == '\t' { ' ' } else { c }));
        col += n;
    }
    out
}

/// Divides a drawing into pages that overlap a little, each with words that say which one it is.
fn tiles(d: Drawing, w: f64, h: f64) -> Vec<(Drawing, String)> {
    const OVER: f64 = 14.0;
    let count = |long: f64, room: f64| {
        if long <= room {
            1
        } else {
            ((long - OVER) / (room - OVER)).ceil().max(1.0) as usize
        }
    };
    // More pages than this help nobody; the drawing gets smaller instead.
    let mut k = 1.0;
    while count(d.w * k, w) * count(d.h * k, h) > 40 {
        k *= 0.9;
    }
    let (columns, rows) = (count(d.w * k, w), count(d.h * k, h));
    let mut out = vec![];
    for r in 0..rows {
        for c in 0..columns {
            let (x, y) = (c as f64 * (w - OVER), r as f64 * (h - OVER));
            let (tw, th) = ((d.w * k - x).min(w), (d.h * k - y).min(h));
            let group = |m, clip, ops| Op::Group { m, clip, ops };
            let inner = group(Matrix([k, 0.0, 0.0, k, -x, -y]), None, d.ops.clone());
            let clip = crate::builtin::ink::oblong(0.0, 0.0, tw, th);
            let words = if rows * columns > 1 {
                format!("Row {} of {rows}, column {} of {columns}", r + 1, c + 1)
            } else {
                String::new()
            };
            let tile = Drawing {
                w: tw,
                h: th,
                ops: vec![group(Matrix::ID, Some(clip), vec![inner])],
                alt: if words.is_empty() {
                    d.alt.clone()
                } else {
                    format!("{} ({words})", d.alt)
                },
                ..Default::default()
            };
            out.push((tile, words));
        }
    }
    out
}
/// Puts the drawings where their places are kept.
fn draw(s: &mut Story, all: Vec<Drawing>) {
    if all.is_empty() {
        return;
    }
    let all: Vec<Rc<Inline>> = all.into_iter().map(standing).collect();
    let lists = s.sections.iter_mut().map(|s| &mut s.blocks).chain(&mut s.notes);
    lists.for_each(|l| fill(l, &all, 0));
}
fn standing(d: Drawing) -> Rc<Inline> {
    Rc::new(Inline {
        w: d.w,
        h: d.h,
        drop: d.drop,
        ops: d.ops,
    })
}
impl Writer<'_> {
    /// Gives the drawings made so far their places, to measure what stands around them.
    pub(super) fn fill(&self, blocks: &mut [Laid]) {
        let bare = |d: &Drawing| {
            standing(Drawing {
                w: d.w,
                h: d.h,
                drop: d.drop,
                ..Default::default()
            })
        };
        let all: Vec<_> = self.drawings.iter().map(bare).collect();
        fill(blocks, &all, 0);
    }
}
/// The box of a task: letters on paper, and a real one on a web page.
fn box_for(target: Target, sign: &str) -> String {
    match (target, sign.starts_with("[x")) {
        (Target::Word, true) => "☑ ".into(),
        (Target::Word, false) => "☐ ".into(),
        (Target::Pages, _) => format!("<span style=\"font-family:'Courier New'\">{sign}</span>"),
        (Target::Web, true) => "<input type=\"checkbox\" disabled checked> ".into(),
        (Target::Web, false) => "<input type=\"checkbox\" disabled> ".into(),
    }
}
fn fill(blocks: &mut [Laid], all: &[Rc<Inline>], depth: usize) {
    for b in blocks {
        match b {
            Laid::Para(p) => {
                let slot = |x: &Piece| match x {
                    Piece::Number(Number::PageOf(n, _), l) => {
                        Some((n.strip_prefix("#draw ")?.parse::<usize>().ok()?, l.tag))
                    }
                    _ => None,
                };
                if p.pieces.iter().any(|x| slot(x).is_some()) {
                    for x in &mut Rc::make_mut(p).pieces {
                        let Some((i, tag)) = slot(x) else { continue };
                        if let Some(d) = all.get(i) {
                            let mut d = d.clone();
                            if tag != tags::NONE {
                                let d = Rc::make_mut(&mut d);
                                let ops = std::mem::take(&mut d.ops);
                                d.ops = vec![Op::Tag { tag, ops }];
                            }
                            *x = Piece::Object(d);
                        }
                    }
                }
            }
            Laid::Table(t) if depth < 100 => {
                let cells = Rc::make_mut(t).rows.iter_mut().flat_map(|r| &mut r.cells);
                cells.for_each(|c| fill(&mut c.blocks, all, depth + 1));
            }
            Laid::Table(_) => {}
        }
    }
}
