//! Fonts, layers and reading structure: listing them, and the changes a person may make to them.
use crate::{
    block,
    doc::{name, read_text, text, Doc},
    walk,
};
use ff_core::{FfError, FontFact, Layer, Result, TagFact};
use lopdf::{content::Operation, Dictionary, Object, ObjectId};
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};

/// Structure deeper or longer than this is not followed.
const DEPTH: usize = 100;
const MOST: usize = 200_000;

pub fn fonts(doc: &Doc) -> Vec<FontFact> {
    let mut all: BTreeMap<(String, String, bool, bool), BTreeSet<usize>> = BTreeMap::new();
    for (page, id) in doc.page_ids().into_iter().enumerate() {
        let (mut todo, mut seen) = (vec![doc.resources(id)], HashSet::new());
        while let Some(res) = todo.pop() {
            if let Some(f) = doc.sub(&res, "Font") {
                for (_, f) in f.iter() {
                    if let Ok(f) = doc.get(f).as_dict() {
                        all.entry(font(doc, f)).or_default().insert(page);
                    }
                }
            }
            let Some(x) = doc.sub(&res, "XObject") else { continue };
            for (_, o) in x.iter() {
                if o.as_reference().is_ok_and(|r| !seen.insert(r)) || seen.len() > MOST {
                    continue;
                }
                if let Object::Stream(s) = doc.get(o) {
                    todo.extend(doc.sub(&s.dict, "Resources").cloned());
                }
            }
        }
    }
    all.into_iter()
        .map(|((name, kind, embedded, subset), pages)| FontFact {
            name,
            kind,
            embedded,
            subset,
            pages: pages.into_iter().collect(),
        })
        .collect()
}
fn font(doc: &Doc, f: &Dictionary) -> (String, String, bool, bool) {
    let word = |d: &Dictionary, k: &str| {
        doc.key(d, k)
            .and_then(|n| n.as_name().ok())
            .map(|n| String::from_utf8_lossy(n).into_owned())
            .unwrap_or_default()
    };
    let inner = doc
        .key(f, "DescendantFonts")
        .and_then(|a| a.as_array().ok()?.first())
        .and_then(|d| doc.get(d).as_dict().ok())
        .unwrap_or(f);
    let full = word(f, "BaseFont");
    let subset = full.split_once('+').is_some_and(|p| p.0.len() == 6);
    let plain = if subset { full[7..].to_owned() } else { full };
    let kind = match word(inner, "Subtype").as_str() {
        "CIDFontType0" => "CFF, large character set".into(),
        "CIDFontType2" => "TrueType, large character set".into(),
        "Type3" => "Drawn characters".into(),
        "Type1" | "MMType1" => "Type 1".into(),
        k => k.to_owned(),
    };
    let embedded = kind == "Drawn characters"
        || doc
            .sub(inner, "FontDescriptor")
            .is_some_and(|d| d.has(b"FontFile") || d.has(b"FontFile2") || d.has(b"FontFile3"));
    let plain = if plain.is_empty() { "No name".into() } else { plain };
    (plain, kind, embedded, subset)
}

fn groups(doc: &Doc) -> Vec<ObjectId> {
    doc.catalog()
        .ok()
        .and_then(|c| doc.sub(c, "OCProperties"))
        .and_then(|o| doc.key(o, "OCGs"))
        .and_then(|a| a.as_array().ok())
        .map(|a| a.iter().filter_map(|o| o.as_reference().ok()).collect())
        .unwrap_or_default()
}
pub fn layers(doc: &Doc) -> Vec<Layer> {
    let start = doc
        .catalog()
        .ok()
        .and_then(|c| doc.sub(c, "OCProperties"))
        .and_then(|o| doc.sub(o, "D"));
    let list = |k: &str| -> HashSet<ObjectId> {
        start
            .and_then(|d| doc.key(d, k))
            .and_then(|a| a.as_array().ok())
            .map(|a| a.iter().filter_map(|o| o.as_reference().ok()).collect())
            .unwrap_or_default()
    };
    let (on, off, locked) = (list("ON"), list("OFF"), list("Locked"));
    let hidden = start
        .and_then(|d| doc.key(d, "BaseState"))
        .is_some_and(|s| s.as_name().is_ok_and(|n| n == b"OFF"));
    groups(doc)
        .into_iter()
        .enumerate()
        .map(|(index, id)| Layer {
            index,
            name: doc
                .dict(id)
                .ok()
                .and_then(|d| doc.key(d, "Name"))
                .and_then(read_text)
                .unwrap_or_default(),
            visible: if hidden { on.contains(&id) } else { !off.contains(&id) },
            locked: locked.contains(&id),
        })
        .collect()
}
pub fn set_layers(doc: &mut Doc, visible: &[usize]) -> Result<()> {
    let all = groups(doc);
    if all.is_empty() {
        return Err(FfError::invalid("this document has no layers"));
    }
    if visible.iter().any(|v| *v >= all.len()) {
        return Err(FfError::edit("the layer no longer exists"));
    }
    let side = |shown: bool| -> Object {
        Object::Array(
            all.iter()
                .enumerate()
                .filter(|(i, _)| visible.contains(i) == shown)
                .map(|(_, id)| Object::from(*id))
                .collect(),
        )
    };
    let root = doc.root_id()?;
    let mut props = doc.sub(doc.catalog()?, "OCProperties").cloned().unwrap_or_default();
    let mut d = doc.sub(&props, "D").cloned().unwrap_or_default();
    d.set("ON", side(true));
    d.set("OFF", side(false));
    d.remove(b"BaseState");
    // Automatic states would switch the layers back when the file is opened.
    d.remove(b"AS");
    props.set("D", d);
    doc.dict_mut(root)?.set("OCProperties", props);
    Ok(())
}

/// One structure element found while going through the tree.
struct Element {
    id: Option<ObjectId>,
    role: String,
    depth: usize,
    page: Option<ObjectId>,
    /// Page, number, and how many came before in the whole structure.
    marks: Vec<(ObjectId, i64, usize)>,
    alt: Option<String>,
    /// The words it stands for, where the letters on the page don't say them.
    said: Option<String>,
    parent: Option<usize>,
}
fn elements(doc: &Doc) -> Vec<Element> {
    let Some(root) = doc.catalog().ok().and_then(|c| doc.sub(c, "StructTreeRoot")) else {
        return vec![];
    };
    let roles = doc.sub(root, "RoleMap");
    let standard = |n: &[u8]| -> String {
        let mut n = n.to_vec();
        for _ in 0..8 {
            match roles
                .and_then(|r| r.get(&n).ok())
                .and_then(|o| doc.get(o).as_name().ok())
            {
                Some(m) if m != n => n = m.to_vec(),
                _ => break,
            }
        }
        String::from_utf8_lossy(&n).into_owned()
    };
    let mut out: Vec<Element> = vec![];
    let mut seen = HashSet::new();
    let mut count = 0;
    // Kids are pushed in reverse, so that they come out in reading order.
    let mut todo: Vec<(&Object, usize, Option<ObjectId>, Option<usize>)> = vec![];
    if let Ok(k) = root.get(b"K") {
        todo.push((k, 0, None, None));
    }
    while let Some((o, depth, page, parent)) = todo.pop() {
        if depth > DEPTH || out.len() >= MOST {
            continue;
        }
        let id = o.as_reference().ok();
        match doc.get(o) {
            Object::Array(a) => todo.extend(a.iter().rev().map(|k| (k, depth, page, parent))),
            Object::Integer(n) => {
                if let (Some(p), Some(e)) = (page, parent) {
                    out[e].marks.push((p, *n, count));
                    count += 1;
                }
            }
            Object::Dictionary(d) => {
                let page = d.get(b"Pg").and_then(Object::as_reference).ok().or(page);
                if let Some(n) = doc.key(d, "MCID").and_then(|n| n.as_i64().ok()) {
                    if let (Some(p), Some(e)) = (page, parent) {
                        out[e].marks.push((p, n, count));
                        count += 1;
                    }
                    continue;
                }
                let Some(own) = doc.key(d, "S").and_then(|s| s.as_name().ok()) else {
                    continue;
                };
                if id.is_some_and(|i| !seen.insert(i)) {
                    continue;
                }
                out.push(Element {
                    id,
                    role: standard(own),
                    depth,
                    page,
                    marks: vec![],
                    alt: doc.key(d, "Alt").and_then(read_text),
                    said: doc.key(d, "ActualText").and_then(read_text),
                    parent,
                });
                if let Ok(k) = d.get(b"K") {
                    todo.push((k, depth + 1, page, Some(out.len() - 1)));
                }
            }
            _ => {}
        }
    }
    out
}
/// The words behind every mark of a page.
fn marked_text(doc: &Doc, page: ObjectId) -> Result<HashMap<i64, String>> {
    let ops = walk::decode(&doc.page_content(page)?)?;
    let res = doc.resources(page);
    let mut open: Vec<Option<i64>> = vec![];
    let mut at: Vec<Option<i64>> = Vec::with_capacity(ops.len());
    for o in &ops {
        match o.operator.as_str() {
            "BMC" => open.push(None),
            "BDC" => open.push(o.operands.get(1).and_then(|p| {
                let d = match p {
                    Object::Dictionary(d) => d,
                    Object::Name(n) => doc.get(doc.sub(&res, "Properties")?.get(n).ok()?).as_dict().ok()?,
                    _ => return None,
                };
                doc.key(d, "MCID")?.as_i64().ok()
            })),
            "EMC" => {
                open.pop();
            }
            _ => {}
        }
        at.push(open.iter().rev().find_map(|m| *m));
    }
    let mut out: HashMap<i64, String> = HashMap::new();
    // Where the last letters of a mark ended. What goes on right there is the same word.
    let mut ends: HashMap<i64, (f64, f64)> = HashMap::new();
    let c = walk::walk(doc, page)?;
    for s in &c.shows {
        let Some(m) = s.path.first().and_then(|p| at.get(*p).copied().flatten()) else {
            continue;
        };
        let t = out.entry(m).or_default();
        let far = |a: (f64, f64), b: (f64, f64)| (a.0 - b.0).hypot(a.1 - b.1);
        let from = s.matrix.apply(0.0, 0.0);
        let em = far(from, s.matrix.apply(0.0, s.size));
        let last = ends.insert(m, s.matrix.apply(s.advance, 0.0));
        let near = last.is_some_and(|l| far(l, from) < em * 0.12);
        if t.chars().count() < 400 {
            if !near && !t.is_empty() && !t.ends_with(' ') && s.glyphs.first().is_some_and(|g| !g.text.starts_with(' '))
            {
                t.push(' ');
            }
            t.extend(s.glyphs.iter().map(|g| g.text.as_str()));
        }
    }
    Ok(out)
}
pub fn tags(doc: &Doc) -> Vec<TagFact> {
    let all = elements(doc);
    let pages: HashMap<ObjectId, usize> = doc.page_ids().into_iter().enumerate().map(|(i, p)| (p, i)).collect();
    let mut words: HashMap<ObjectId, HashMap<i64, String>> = HashMap::new();
    let mut said = vec![String::new(); all.len()];
    let mut place: Vec<Option<usize>> = all
        .iter()
        .map(|e| e.page.and_then(|p| pages.get(&p).copied()))
        .collect();
    // Words of parents and of what is inside them come in the order of the structure.
    let mut marks: Vec<(usize, usize, ObjectId, i64)> = vec![];
    for (i, e) in all.iter().enumerate() {
        marks.extend(e.marks.iter().map(|(p, m, n)| (*n, i, *p, *m)));
    }
    marks.sort_unstable();
    let mut used = HashSet::new();
    for (_, i, p, m) in marks {
        if !pages.contains_key(&p) {
            continue;
        }
        let w = words
            .entry(p)
            .or_insert_with(|| marked_text(doc, p).unwrap_or_default());
        let Some(mut t) = w.get(&m) else { continue };
        let mut up = Some(i);
        let mut new = true;
        while let Some(k) = up {
            if let Some(s) = &all[k].said {
                new = used.insert(k);
                t = s;
            }
            up = all[k].parent;
        }
        // Parents say what their parts say, up to a readable length.
        let mut up = Some(i);
        while let Some(k) = up {
            if new && said[k].chars().count() < 160 {
                if !said[k].is_empty() {
                    said[k].push(' ');
                }
                said[k].extend(t.trim().chars().take(160));
            }
            if place[k].is_none() {
                place[k] = pages.get(&p).copied();
            }
            up = all[k].parent;
        }
    }
    all.into_iter()
        .zip(said)
        .zip(place)
        .enumerate()
        .map(|(index, ((e, text), page))| TagFact {
            index,
            role: e.role,
            depth: e.depth,
            page,
            text,
            alt: e.alt,
        })
        .collect()
}

const ROLES: [&str; 14] = [
    "P",
    "H1",
    "H2",
    "H3",
    "H4",
    "H5",
    "H6",
    "Figure",
    "Caption",
    "BlockQuote",
    "Note",
    "Formula",
    "Code",
    "Span",
];
pub fn fix_tag(doc: &mut Doc, tag: usize, was: &str, role: Option<&str>, alt: Option<&str>) -> Result<()> {
    let all = elements(doc);
    let e = all
        .get(tag)
        .filter(|e| e.role == was)
        .ok_or_else(|| FfError::edit("the reading structure changed; choose the element again"))?;
    let id =
        e.id.ok_or_else(|| FfError::edit("this element can’t be changed on its own"))?;
    let d = doc.dict_mut(id)?;
    if let Some(r) = role {
        if !ROLES.contains(&r) {
            return Err(FfError::invalid("choose another kind of element"));
        }
        d.set("S", name(r));
    }
    match alt.map(str::trim) {
        Some("") => {
            d.remove(b"Alt");
        }
        Some(a) => d.set("Alt", text(a)),
        None => {}
    }
    Ok(())
}

/// Makes a reading structure from blocks of text and pictures. Everything else becomes decoration.
pub fn add_tags(doc: &mut Doc) -> Result<()> {
    if doc.catalog()?.has(b"StructTreeRoot") {
        return Err(FfError::invalid("this document already has a reading structure"));
    }
    struct Part {
        page: ObjectId,
        /// Size of the letters, or none for a picture.
        size: Option<f64>,
        letters: usize,
        marks: Vec<i64>,
    }
    let mut parts: Vec<Part> = vec![];
    let ids = doc.page_ids();
    for (n, &page) in ids.iter().enumerate() {
        let g = doc.geo(page)?;
        let c = walk::walk(doc, page)?;
        let mut ops = walk::decode(&doc.page_content(page)?)?;
        // Marks left over from an earlier structure would be mixed up with the new ones.
        for o in &mut ops {
            if o.operator == "BDC" {
                if let Some(Object::Dictionary(d)) = o.operands.get_mut(1) {
                    d.remove(b"MCID");
                }
            }
        }
        let up = g.to_upright();
        // Place, letter size where it is text, number of letters, operators.
        type Piece = ([f64; 4], Option<f64>, usize, Vec<usize>);
        let mut flow: Vec<Piece> = vec![];
        let mut taken = HashSet::new();
        for b in block::blocks(&c, &g) {
            let mut at = vec![];
            for s in b.rows.iter().flat_map(|r| &r.items).map(|i| i.show) {
                let Some(op) = c.shows.get(s).and_then(|s| s.path.first().copied()) else {
                    continue;
                };
                if taken.insert(op) {
                    at.push(op);
                }
            }
            if !at.is_empty() {
                let t = b.text();
                flow.push((up.bounds(b.user_bounds()), Some(b.size()), t.chars().count(), at));
            }
        }
        for p in &c.pictures {
            let Some(op) = p.path.first().copied() else { continue };
            let r = up.bounds(p.matrix.bounds([0.0, 0.0, 1.0, 1.0]));
            // Hairlines and dots are decoration.
            if r[2] - r[0] < 8.0 || r[3] - r[1] < 8.0 || !taken.insert(op) {
                continue;
            }
            // A picture is read before the first text that starts below its top edge in the same column.
            let k = flow
                .iter()
                .position(|f| f.0[3] < r[3] && f.0[0] < r[2] && f.0[2] > r[0])
                .unwrap_or(flow.len());
            flow.insert(k, (r, None, 0, vec![op]));
        }
        // Where marked content opens and closes: operator index to its start and end.
        let mut wrap: BTreeMap<usize, (usize, Option<i64>)> = BTreeMap::new();
        let mut next = 0;
        for (_, size, letters, at) in flow {
            let mut marks = vec![];
            for op in at {
                wrap.insert(op, (op, Some(next)));
                marks.push(next);
                next += 1;
            }
            parts.push(Part {
                page,
                size,
                letters,
                marks,
            });
        }
        for s in &c.shapes {
            if let [op] = s.path[..] {
                if !taken.contains(&op) {
                    wrap.entry(op.saturating_sub(s.lead)).or_insert((op, None));
                }
            }
        }
        let mut new = Vec::with_capacity(ops.len() + wrap.len() * 2);
        let mut end: Option<usize> = None;
        for (i, o) in ops.into_iter().enumerate() {
            if let (Some((last, id)), None) = (wrap.get(&i), end) {
                new.push(match id {
                    Some(n) => Operation::new(
                        "BDC",
                        vec![
                            name("Span"),
                            Object::Dictionary(Dictionary::from_iter([("MCID", Object::from(*n))])),
                        ],
                    ),
                    None => Operation::new("BMC", vec![name("Artifact")]),
                });
                end = Some(*last);
            }
            new.push(o);
            if end == Some(i) {
                new.push(Operation::new("EMC", vec![]));
                end = None;
            }
        }
        doc.set_page_content(page, walk::encode(new)?)?;
        let d = doc.dict_mut(page)?;
        d.set("StructParents", n as i64);
        d.set("Tabs", name("S"));
    }
    if parts.is_empty() {
        return Err(FfError::invalid(
            "nothing readable was found; recognise the text of scanned pages first",
        ));
    }
    // Most letters are set in the size of the running text; clearly larger ones are headings.
    let round = |s: f64| (s * 2.0).round() as i64;
    let mut sizes: HashMap<i64, usize> = HashMap::new();
    for p in &parts {
        if let Some(s) = p.size {
            *sizes.entry(round(s)).or_default() += p.letters;
        }
    }
    let body = sizes.iter().max_by_key(|(s, n)| (**n, -**s)).map_or(0, |s| *s.0);
    let head = |p: &Part| {
        p.size
            .map(round)
            .filter(|s| *s as f64 > body as f64 * 1.15 && p.letters <= 200)
    };
    let levels: Vec<i64> = parts
        .iter()
        .filter_map(head)
        .collect::<BTreeSet<_>>()
        .into_iter()
        .rev()
        .collect();
    let (tree, top) = (doc.d.new_object_id(), doc.d.new_object_id());
    let mut kids = vec![];
    let mut by_page: HashMap<ObjectId, Vec<Object>> = HashMap::new();
    let mut last = 0;
    let (mut heads, mut figures) = (0, 0);
    for p in &parts {
        let role = match (p.size, head(p)) {
            (None, _) => {
                figures += 1;
                "Figure".to_owned()
            }
            (_, Some(s)) => {
                heads += 1;
                // A level is never skipped on the way down.
                let l = (levels.iter().position(|x| *x == s).unwrap_or(0) + 1)
                    .min(last + 1)
                    .min(6);
                last = l;
                format!("H{l}")
            }
            _ => "P".to_owned(),
        };
        let id = doc.d.add_object(Dictionary::from_iter([
            ("Type", name("StructElem")),
            ("S", name(&role)),
            ("P", top.into()),
            ("Pg", p.page.into()),
            ("K", Object::Array(p.marks.iter().map(|m| Object::from(*m)).collect())),
        ]));
        kids.push(Object::from(id));
        by_page
            .entry(p.page)
            .or_default()
            .extend(p.marks.iter().map(|_| Object::from(id)));
    }
    let mut nums: Vec<Object> = vec![];
    for (n, p) in ids.iter().enumerate() {
        nums.extend([
            Object::from(n as i64),
            Object::Array(by_page.remove(p).unwrap_or_default()),
        ]);
    }
    let count = parts.len();
    doc.d.objects.insert(
        top,
        Object::Dictionary(Dictionary::from_iter([
            ("Type", name("StructElem")),
            ("S", name("Document")),
            ("P", tree.into()),
            ("K", Object::Array(kids)),
        ])),
    );
    doc.d.objects.insert(
        tree,
        Object::Dictionary(Dictionary::from_iter([
            ("Type", name("StructTreeRoot")),
            ("K", top.into()),
            (
                "ParentTree",
                Object::Dictionary(Dictionary::from_iter([("Nums", Object::Array(nums))])),
            ),
            ("ParentTreeNextKey", (ids.len() as i64).into()),
        ])),
    );
    let root = doc.root_id()?;
    let c = doc.dict_mut(root)?;
    c.set("StructTreeRoot", tree);
    c.set("MarkInfo", Dictionary::from_iter([("Marked", Object::Boolean(true))]));
    doc.warn(
        "structure-guessed",
        format!("{count} elements, {heads} headings and {figures} pictures; check the order and describe the pictures"),
    );
    Ok(())
}

/// Things a person who listens to the document or uses the keyboard would stumble over.
/// Each has a kind, a description and a page counted from zero.
pub fn issues(doc: &Doc) -> Vec<(&'static str, String, Option<usize>)> {
    let mut out = vec![];
    let all = tags(doc);
    if doc
        .catalog()
        .ok()
        .and_then(|c| doc.key(c, "Lang"))
        .and_then(read_text)
        .is_none_or(|l| l.trim().is_empty())
    {
        out.push((
            "Language",
            "The document does not say which language it is in".into(),
            None,
        ));
    }
    let title = doc.info().and_then(|i| doc.key(i, "Title")).and_then(read_text);
    if title.is_none_or(|t| t.trim().is_empty()) {
        out.push(("Title", "The document has no title".into(), None));
    }
    if all.is_empty() {
        out.push(("Structure", "The document has no reading structure".into(), None));
    }
    let mut last = 0;
    for t in &all {
        let level = t.role.strip_prefix('H').and_then(|n| n.parse::<usize>().ok());
        if let Some(l) = level {
            let words: String = t.text.chars().take(60).collect();
            if l > last + 1 {
                let was = if last == 0 {
                    "the start".into()
                } else {
                    format!("level {last}")
                };
                out.push((
                    "Heading order",
                    format!("A level {l} heading follows {was}: {words}"),
                    t.page,
                ));
            }
            if words.trim().is_empty() {
                out.push(("Empty heading", format!("A level {l} heading has no text"), t.page));
            }
            last = l;
        }
        if t.role == "Figure" && t.alt.as_ref().is_none_or(|a| a.trim().is_empty()) {
            out.push(("Description", "A picture has no description".into(), t.page));
        }
    }
    if !all.is_empty() && last == 0 && doc.page_ids().len() > 1 {
        out.push(("Headings", "The document has no headings".into(), None));
    }
    let mut hidden_by_page: BTreeMap<usize, Vec<&'static str>> = BTreeMap::new();
    for issue in crate::clean::text_issues(doc).into_iter().filter(|i| i.suspicious) {
        let kinds = hidden_by_page.entry(issue.page).or_default();
        if !kinds.contains(&issue.kind) {
            kinds.push(issue.kind);
        }
    }
    for (page, kinds) in hidden_by_page {
        out.push(("Hidden text", format!("{} on the page", kinds.join(", ")), Some(page)));
    }
    for (page, id) in doc.page_ids().into_iter().enumerate() {
        // Pages with pictures but no words can't be read aloud at all.
        if let Ok(c) = walk::walk(doc, id) {
            let words = c
                .shows
                .iter()
                .flat_map(|s| &s.glyphs)
                .any(|g| !g.text.trim().is_empty());
            if !words && !c.pictures.is_empty() {
                out.push(("Text", "The page is a picture without text".into(), Some(page)));
            }
        }
    }
    for f in crate::forms::fields(doc) {
        let told = doc.d.objects.values().filter_map(|o| o.as_dict().ok()).any(|d| {
            d.has(b"TU")
                && doc
                    .key(d, "T")
                    .and_then(read_text)
                    .is_some_and(|t| f.name.ends_with(&t))
        });
        if !told {
            out.push((
                "Form field",
                format!("The field “{}” has no description", f.name),
                f.page,
            ));
        }
    }
    out
}

/// What could be saved from a damaged file, in plain sentences.
pub fn recovery(source: &[u8], direct: bool, doc: &Doc) -> Vec<String> {
    let mut out = vec![];
    let has = |w: &[u8]| source.windows(w.len()).any(|x| x == w);
    if !has(b"%%EOF") {
        out.push("The end of the file is missing, so its last part may be lost.".into());
    }
    if !source.starts_with(b"%PDF-") {
        out.push("The file does not start the way a PDF should.".into());
    }
    if !direct {
        out.push("The structure could not be read, so the pages were rebuilt one by one. Bookmarks, form fields and links may be missing.".into());
    } else if doc.recovered {
        out.push("The list of contents was damaged and was made again from the parts that were found.".into());
    } else {
        out.push("The list of contents was in order.".into());
    }
    let ids = doc.page_ids();
    out.push(format!("Pages found: {}.", ids.len()));
    let list = |v: &[usize]| v.iter().map(|p| (p + 1).to_string()).collect::<Vec<_>>().join(", ");
    let (mut broken, mut empty) = (vec![], vec![]);
    for (i, id) in ids.iter().enumerate() {
        match doc.page_content(*id).and_then(|b| walk::decode(&b)) {
            Err(_) => broken.push(i),
            Ok(o) if o.is_empty() => empty.push(i),
            _ => {}
        }
    }
    if !broken.is_empty() {
        out.push(format!(
            "Pages whose content could not be read completely: {}.",
            list(&broken)
        ));
    }
    if !empty.is_empty() {
        out.push(format!("Pages without any content: {}.", list(&empty)));
    }
    let known: HashSet<ObjectId> = doc.d.objects.keys().copied().collect();
    let mut lost = HashSet::new();
    let mut todo: Vec<&Object> = doc.d.objects.values().collect();
    while let Some(o) = todo.pop() {
        match o {
            Object::Reference(r) if !known.contains(r) => {
                lost.insert(*r);
            }
            Object::Array(a) => todo.extend(a),
            Object::Dictionary(d) => todo.extend(d.iter().map(|e| e.1)),
            Object::Stream(s) => todo.extend(s.dict.iter().map(|e| e.1)),
            _ => {}
        }
    }
    out.push(if lost.is_empty() {
        "Every part that the document mentions was found.".into()
    } else {
        format!(
            "Parts that the document mentions but that were not found: {}.",
            lost.len()
        )
    });
    let missing: Vec<String> = fonts(doc).into_iter().filter(|f| !f.embedded).map(|f| f.name).collect();
    if !missing.is_empty() {
        out.push(format!("Fonts that are not in the file: {}.", missing.join(", ")));
    }
    out
}
