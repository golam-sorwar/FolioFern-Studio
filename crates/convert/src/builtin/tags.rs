//! The reading structure of a document: headings, paragraphs, lists, tables and pictures in the order of the
//! source, whatever their places on the pages are. A layout without one writes a PDF without tags.
use ff_core::Result;
use ff_pdf::{
    doc::{name, text},
    Doc,
};
use lopdf::{Dictionary, Object, ObjectId};
use std::collections::HashMap;

/// Decoration and everything else that isn't read. Parts below it aren't read either.
pub const NONE: usize = 0;
const ROOT: usize = 1;

/// Elements that hold other elements. Text right inside of them gets a paragraph.
const HOLDERS: [&str; 13] = [
    "Document",
    "Div",
    "BlockQuote",
    "Note",
    "TOC",
    "L",
    "LI",
    "Table",
    "THead",
    "TBody",
    "TFoot",
    "TR",
    "",
];
/// Elements inside a line of text.
const INLINE: [&str; 4] = ["Link", "Code", "Reference", "Span"];
/// Elements that mean something even when they are empty.
const KEPT: [&str; 4] = ["TR", "TH", "TD", "Figure"];

/// An element, or, without a role, a stretch of text between two of them.
#[derive(Debug, Default)]
struct Part {
    role: &'static str,
    parent: usize,
    kids: Vec<usize>,
    alt: Option<String>,
    lang: Option<String>,
    /// Owner, name and value.
    more: Vec<(&'static str, &'static str, Object)>,
    /// The words of a stretch, for writing whose letters stand on the page in another order than they are read.
    words: String,
    /// Page and number of each piece on it.
    marks: Vec<(usize, usize)>,
    links: Vec<(usize, ObjectId)>,
    /// Its line in the source, counted from 1, when that is known.
    line: usize,
}
#[derive(Debug)]
pub struct Tags {
    parts: Vec<Part>,
    /// The paragraph that text without one goes into.
    loose: Option<usize>,
    /// The element that text is read into.
    pub now: usize,
    /// The line of the source that is being read.
    pub line: usize,
    /// Elements for the footnotes, by their number.
    pub notes: HashMap<usize, usize>,
}
impl Default for Tags {
    fn default() -> Self {
        let part = |role| Part {
            role,
            ..Default::default()
        };
        Self {
            parts: vec![part(""), part("Document")],
            loose: None,
            now: ROOT,
            line: 0,
            notes: HashMap::new(),
        }
    }
}
impl Tags {
    pub fn role(&self, n: usize) -> &'static str {
        self.parts[n].role
    }
    /// The line of the source that an element comes from.
    pub fn line_of(&self, n: usize) -> Option<usize> {
        self.parts.get(n).map(|p| p.line).filter(|l| *l > 0)
    }
    fn add(&mut self, parent: usize, role: &'static str) -> usize {
        let n = self.parts.len();
        self.parts.push(Part {
            role,
            parent,
            line: self.line,
            ..Default::default()
        });
        self.parts[parent].kids.push(n);
        n
    }
    /// Where words and what stands between them go inside an element.
    fn line(&mut self, parent: usize) -> usize {
        if !HOLDERS.contains(&self.parts[parent].role) {
            return parent;
        }
        match self.loose {
            Some(p) if self.parts[p].parent == parent => p,
            _ => {
                let p = self.add(parent, "P");
                self.loose = Some(p);
                p
            }
        }
    }
    pub fn open(&mut self, parent: usize, role: &'static str) -> usize {
        if parent == NONE || role.is_empty() {
            return NONE;
        }
        let parent = if INLINE.contains(&role) {
            self.line(parent)
        } else {
            parent
        };
        self.add(parent, role)
    }
    /// The stretch of text at the end of an element, which gets more words.
    pub fn text(&mut self, parent: usize, words: &str) -> usize {
        if parent == NONE {
            return NONE;
        }
        let p = self.line(parent);
        let last = self.parts[p].kids.last().copied();
        let n = match last.filter(|k| self.parts[*k].role.is_empty()) {
            Some(k) => k,
            None => self.add(p, ""),
        };
        self.parts[n].words += words;
        n
    }
    /// A line of text without an element of its own has ended.
    pub fn end(&mut self) {
        self.loose = None;
    }
    pub fn alt(&mut self, n: usize, t: &str) {
        if n != NONE && !t.trim().is_empty() {
            self.parts[n].alt = Some(t.trim().to_owned());
        }
    }
    pub fn lang(&mut self, n: usize, t: &str) {
        let fine = |c: char| c.is_ascii_alphanumeric() || c == '-';
        if n != NONE && (2..=20).contains(&t.len()) && t.chars().all(fine) {
            self.parts[n].lang = Some(t.to_owned());
        }
    }
    pub fn more(&mut self, n: usize, owner: &'static str, key: &'static str, v: Object) {
        if n != NONE {
            self.parts[n].more.push((owner, key, v));
        }
    }
    /// The element a footnote is read as: right after the block that mentions it.
    pub fn note(&mut self, index: usize, at: usize) {
        if at == NONE || self.notes.contains_key(&index) {
            return;
        }
        let mut up = at;
        while !matches!(
            self.parts[up].role,
            "Document" | "Div" | "BlockQuote" | "LBody" | "TD" | "TH" | "Note"
        ) {
            up = self.parts[up].parent;
        }
        let n = self.add(up, "Note");
        self.notes.insert(index, n);
    }
    /// The last element inside another, if it has this role.
    pub fn last(&self, parent: usize, role: &str) -> Option<usize> {
        let k = *self.parts[parent].kids.last()?;
        (self.parts[k].role == role).then_some(k)
    }
    pub fn mark(&mut self, n: usize, page: usize, number: usize) -> &'static str {
        self.parts[n].marks.push((page, number));
        let own = self.parts[n].role;
        if own.is_empty() {
            self.parts[self.parts[n].parent].role
        } else {
            own
        }
    }
    /// The link around a piece of text, for its place on a page.
    pub fn link(&mut self, mut n: usize, page: usize, id: ObjectId) -> bool {
        while n > ROOT {
            if self.parts[n].role == "Link" {
                self.parts[n].links.push((page, id));
                return true;
            }
            n = self.parts[n].parent;
        }
        false
    }
    /// Writes the structure. `pages` are the pages in order and how many pieces each has.
    pub fn write(mut self, doc: &mut Doc, pages: &[(ObjectId, usize)]) -> Result<()> {
        // What has no words on any page is not mentioned, except for cells, which hold their places.
        let mut full = vec![false; self.parts.len()];
        for n in (ROOT..self.parts.len()).rev() {
            let p = &self.parts[n];
            full[n] |= n == ROOT || KEPT.contains(&p.role) || !p.marks.is_empty() || !p.links.is_empty();
            if full[n] {
                full[p.parent] = true;
            }
        }
        // Parts below decoration were never made, so each one that is left leads up to the document.
        let ids: Vec<Option<ObjectId>> = (0..self.parts.len())
            .map(|n| (n >= ROOT && full[n] && !self.bare(n)).then(|| doc.d.new_object_id()))
            .collect();
        let tree = doc.d.new_object_id();
        let mut owner: Vec<Vec<Object>> = pages.iter().map(|p| vec![Object::Null; p.1]).collect();
        let mut linked: Vec<(i64, Object)> = vec![];
        let mut names: Vec<Object> = vec![];
        let mut next = pages.len() as i64;
        for n in ROOT..self.parts.len() {
            let Some(id) = ids[n] else { continue };
            let p = std::mem::take(&mut self.parts[n]);
            let up = ids[p.parent].unwrap_or(tree);
            let role = match p.role {
                "" => "Span",
                // A place that leads nowhere is only text.
                "Link" if p.links.is_empty() => "Span",
                r => r,
            };
            let mut d = Dictionary::from_iter([("Type", name("StructElem")), ("S", name(role)), ("P", up.into())]);
            let mut kids: Vec<Object> = vec![];
            let mut main: Option<usize> = None;
            let mut mark = |list: &[(usize, usize)], kids: &mut Vec<Object>, main: &mut Option<usize>| {
                for (page, number) in list {
                    let Some(at) = pages.get(*page) else { continue };
                    if let Some(o) = owner.get_mut(*page).and_then(|o| o.get_mut(*number)) {
                        *o = id.into();
                    }
                    let first = *main.get_or_insert(*page);
                    kids.push(if first == *page {
                        (*number as i64).into()
                    } else {
                        Object::Dictionary(Dictionary::from_iter([
                            ("Type", name("MCR")),
                            ("Pg", at.0.into()),
                            ("MCID", (*number as i64).into()),
                        ]))
                    });
                }
            };
            mark(&p.marks, &mut kids, &mut main);
            for k in &p.kids {
                match ids[*k] {
                    Some(id) => kids.push(id.into()),
                    None if full[*k] => mark(&self.parts[*k].marks, &mut kids, &mut main),
                    None => {}
                }
            }
            for (page, link) in &p.links {
                let Some(at) = pages.get(*page) else { continue };
                doc.dict_mut(*link)?.set("StructParent", next);
                linked.push((next, id.into()));
                next += 1;
                kids.push(Object::Dictionary(Dictionary::from_iter([
                    ("Type", name("OBJR")),
                    ("Pg", at.0.into()),
                    ("Obj", (*link).into()),
                ])));
                main.get_or_insert(*page);
            }
            if let Some(at) = main.and_then(|m| pages.get(m)) {
                d.set("Pg", at.0);
            }
            match kids.len() {
                0 => {}
                1 => d.set("K", kids.remove(0)),
                _ => d.set("K", Object::Array(kids)),
            }
            if p.role.is_empty() {
                d.set("ActualText", text(&p.words));
            }
            if let Some(a) = &p.alt {
                d.set("Alt", text(a));
            }
            if let Some(l) = p.lang {
                d.set("Lang", Object::string_literal(l));
            }
            if role == "Note" {
                let own = Object::string_literal(format!("note{:06}", names.len() / 2));
                names.extend([own.clone(), id.into()]);
                d.set("ID", own);
            }
            let mut by: Vec<(&str, Dictionary)> = vec![];
            for (o, k, v) in p.more {
                match by.iter_mut().find(|b| b.0 == o) {
                    Some(b) => b.1.set(k, v),
                    None => by.push((o, Dictionary::from_iter([("O", name(o)), (k, v)]))),
                }
            }
            if let Some((_, a)) = by.pop() {
                d.set("A", Object::Dictionary(a));
            }
            doc.d.objects.insert(id, Object::Dictionary(d));
        }
        let mut nums: Vec<Object> = vec![];
        for (i, (list, (page, _))) in owner.into_iter().zip(pages).enumerate() {
            let list = doc.d.add_object(Object::Array(list));
            nums.extend([Object::Integer(i as i64), list.into()]);
            let p = doc.dict_mut(*page)?;
            p.set("StructParents", i as i64);
            p.set("Tabs", name("S"));
        }
        nums.extend(linked.into_iter().flat_map(|(n, o)| [Object::Integer(n), o]));
        let parents = doc.d.add_object(Dictionary::from_iter([("Nums", Object::Array(nums))]));
        let mut root = Dictionary::from_iter([
            ("Type", name("StructTreeRoot")),
            ("ParentTree", parents.into()),
            ("ParentTreeNextKey", next.into()),
        ]);
        if let Some(id) = ids[ROOT] {
            root.set("K", id);
        }
        if !names.is_empty() {
            root.set(
                "IDTree",
                Object::Dictionary(Dictionary::from_iter([("Names", Object::Array(names))])),
            );
        }
        doc.d.objects.insert(tree, Object::Dictionary(root));
        let c = doc.catalog_mut()?;
        c.set("StructTreeRoot", tree);
        c.set("MarkInfo", Dictionary::from_iter([("Marked", true.into())]));
        Ok(())
    }
    /// A stretch of text that needs no element: its letters stand on the page in the order they are read.
    fn bare(&self, n: usize) -> bool {
        let p = &self.parts[n];
        // Letters of these scripts change places around each other.
        let moved = |c: char| {
            ff_pdf::bidi::is_rtl(c)
                || matches!(c, '\u{900}'..='\u{DFF}' | '\u{1000}'..='\u{109F}' | '\u{1780}'..='\u{17FF}')
        };
        p.role.is_empty() && !p.words.chars().any(moved)
    }
}

/// The role an element of a page has, or nothing if it only holds others.
pub fn role(tag: &str) -> Option<&'static str> {
    Some(match tag {
        "h1" => "H1",
        "h2" => "H2",
        "h3" => "H3",
        "h4" => "H4",
        "h5" => "H5",
        "h6" => "H6",
        "p" => "P",
        "blockquote" => "BlockQuote",
        "ul" | "ol" | "dl" | "menu" | "dir" => "L",
        "table" => "Table",
        "thead" => "THead",
        "tbody" => "TBody",
        "tfoot" => "TFoot",
        "tr" => "TR",
        "th" => "TH",
        "td" => "TD",
        "caption" | "figcaption" => "Caption",
        "code" | "pre" => "Code",
        "a" => "Link",
        _ => return None,
    })
}
/// The same for a role that is asked for by its name.
pub fn named(role: &str) -> &'static str {
    const ALL: [&str; 8] = ["Caption", "Figure", "Formula", "P", "Reference", "Span", "TOC", "TOCI"];
    ALL.into_iter().find(|r| *r == role).unwrap_or("")
}
