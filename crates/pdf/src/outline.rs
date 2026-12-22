//! Bookmarks, destinations, labels and links.
use crate::doc::{name, num, read_text, rect, text, Doc};
use ff_core::{Area, FfError, NamedPlace, NumberStyle, OutlineItem, Result};
use lopdf::{Dictionary, Object, ObjectId};
use std::collections::{HashMap, HashSet};

fn named(doc: &Doc) -> HashMap<Vec<u8>, Object> {
    let mut m = HashMap::new();
    let Ok(cat) = doc.catalog() else { return m };
    if let Some(d) = doc.sub(cat, "Dests") {
        m.extend(d.iter().map(|(k, v)| (k.clone(), doc.get(v).clone())));
    }
    let mut todo: Vec<Dictionary> = doc
        .sub(cat, "Names")
        .and_then(|n| doc.sub(n, "Dests"))
        .cloned()
        .into_iter()
        .collect();
    let mut guard = 0;
    while let Some(n) = todo.pop() {
        guard += 1;
        if guard > 100_000 {
            break;
        }
        if let Some(Object::Array(a)) = doc.key(&n, "Names") {
            for p in a.as_chunks::<2>().0.iter() {
                if let Object::String(k, _) = doc.get(&p[0]) {
                    m.insert(k.clone(), doc.get(&p[1]).clone());
                }
            }
        }
        if let Some(Object::Array(k)) = doc.key(&n, "Kids") {
            todo.extend(k.iter().filter_map(|k| doc.get(k).as_dict().ok().cloned()));
        }
    }
    m
}
/// Resolves any destination form to an explicit array.
fn explicit(doc: &Doc, names: &HashMap<Vec<u8>, Object>, o: &Object) -> Option<Object> {
    let mut o = doc.get(o).clone();
    for _ in 0..4 {
        o = match o {
            Object::Array(_) => return Some(o),
            Object::Name(n) | Object::String(n, _) => names.get(&n)?.clone(),
            Object::Dictionary(d) => doc.key(&d, "D")?.clone(),
            _ => return None,
        };
    }
    None
}
fn target(doc: &Doc, names: &HashMap<Vec<u8>, Object>, d: &Dictionary) -> Option<Object> {
    if let Ok(x) = d.get(b"Dest") {
        return explicit(doc, names, x);
    }
    let a = doc.sub(d, "A")?;
    if doc.key(a, "S")?.as_name().ok()? != b"GoTo" {
        return None;
    }
    explicit(doc, names, a.get(b"D").ok()?)
}
/// Where a destination points on its page, as a distance from the top in display points.
fn height(doc: &Doc, dest: &Object) -> Option<f32> {
    let a = dest.as_array().ok()?;
    let id = a.first()?.as_reference().ok()?;
    let at = |i: usize| a.get(i).map(|o| doc.get(o)).and_then(num);
    let g = doc.geo(id).ok()?;
    let (x, y) = match a.get(1)?.as_name().ok()? {
        b"XYZ" => (at(2), at(3)?),
        b"FitH" | b"FitBH" => (None, at(2)?),
        b"FitR" => (at(2), at(5)?),
        _ => return None,
    };
    let y = g.to_display().apply(x.unwrap_or(g.crop[0]), y).1;
    // The top of the page is where a page opens anyway.
    (y > 1.0 && y < g.size().1).then_some(y as f32)
}
/// A destination on a page, a distance from its top or simply at its start.
fn spot(doc: &Doc, page: ObjectId, top: Option<f32>) -> Result<Object> {
    let place = match top.filter(|t| t.is_finite()) {
        Some(t) => {
            let g = doc.geo(page)?;
            let (x, y) = g.from_display().apply(0.0, (t as f64).clamp(0.0, g.size().1));
            [Object::Real(x), Object::Real(y)]
        }
        None => [Object::Null, Object::Null],
    };
    let [x, y] = place;
    Ok(Object::Array(vec![page.into(), name("XYZ"), x, y, Object::Null]))
}
fn page_index(o: &Object, pages: &HashMap<ObjectId, usize>) -> Option<usize> {
    match o.as_array().ok()?.first()? {
        Object::Reference(r) => pages.get(r).copied(),
        n => num(n).map(|n| n as usize).filter(|n| *n < pages.len()),
    }
}
fn index(doc: &Doc) -> HashMap<ObjectId, usize> {
    doc.page_ids().into_iter().enumerate().map(|(i, p)| (p, i)).collect()
}

pub fn read(doc: &Doc) -> Vec<OutlineItem> {
    let (names, pages) = (named(doc), index(doc));
    fn level(
        doc: &Doc,
        d: &Dictionary,
        n: &HashMap<Vec<u8>, Object>,
        p: &HashMap<ObjectId, usize>,
        seen: &mut HashSet<ObjectId>,
        depth: usize,
    ) -> Vec<OutlineItem> {
        let mut out = vec![];
        let mut next = d.get(b"First").and_then(Object::as_reference).ok();
        while let Some(id) = next {
            if depth > 32 || !seen.insert(id) {
                break;
            }
            let Ok(i) = doc.dict(id) else { break };
            let to = target(doc, n, i);
            out.push(OutlineItem {
                title: doc.key(i, "Title").and_then(read_text).unwrap_or_default(),
                page: to.as_ref().and_then(|t| page_index(t, p)),
                children: level(doc, i, n, p, seen, depth + 1),
                top: to.as_ref().and_then(|t| height(doc, t)),
                url: doc
                    .sub(i, "A")
                    .filter(|a| doc.key(a, "S").is_some_and(|s| s.as_name().is_ok_and(|n| n == b"URI")))
                    .and_then(|a| doc.key(a, "URI"))
                    .and_then(read_text),
            });
            next = i.get(b"Next").and_then(Object::as_reference).ok();
        }
        out
    }
    doc.catalog()
        .ok()
        .and_then(|c| doc.sub(c, "Outlines"))
        .map(|o| level(doc, o, &names, &pages, &mut HashSet::new(), 0))
        .unwrap_or_default()
}

pub fn write(doc: &mut Doc, items: &[OutlineItem]) -> Result<()> {
    let root = doc.root_id()?;
    if items.is_empty() {
        doc.dict_mut(root)?.remove(b"Outlines");
        return Ok(());
    }
    let pages = doc.page_ids();
    fn level(
        doc: &mut Doc,
        items: &[OutlineItem],
        parent: ObjectId,
        pages: &[ObjectId],
    ) -> Result<(ObjectId, ObjectId, i64)> {
        let ids: Vec<ObjectId> = items.iter().map(|_| doc.d.new_object_id()).collect();
        let mut n = items.len() as i64;
        for (i, it) in items.iter().enumerate() {
            let mut d = Dictionary::from_iter([("Title", text(&it.title)), ("Parent", parent.into())]);
            if let Some(p) = it.page {
                let p = *pages
                    .get(p)
                    .ok_or_else(|| FfError::invalid(format!("bookmark “{}” points to a missing page", it.title)))?;
                d.set("Dest", spot(doc, p, it.top)?);
            } else if let Some(u) = &it.url {
                d.set("A", web(u)?);
            }
            if i > 0 {
                d.set("Prev", ids[i - 1]);
            }
            if let Some(x) = ids.get(i + 1) {
                d.set("Next", *x);
            }
            if !it.children.is_empty() {
                let (a, b, c) = level(doc, &it.children, ids[i], pages)?;
                d.set("First", a);
                d.set("Last", b);
                d.set("Count", c);
                n += c;
            }
            doc.d.objects.insert(ids[i], Object::Dictionary(d));
        }
        Ok((ids[0], ids[ids.len() - 1], n))
    }
    let id = doc.d.new_object_id();
    let (a, b, n) = level(doc, items, id, &pages)?;
    doc.d.objects.insert(
        id,
        Object::Dictionary(Dictionary::from_iter([
            ("Type", name("Outlines")),
            ("First", a.into()),
            ("Last", b.into()),
            ("Count", n.into()),
        ])),
    );
    doc.dict_mut(root)?.set("Outlines", id);
    Ok(())
}

/// Rewrites named targets as direct page references, so files can be combined without name clashes.
pub fn inline_destinations(doc: &mut Doc) -> Result<()> {
    let names = named(doc);
    if names.is_empty() {
        return Ok(());
    }
    let mut changes = vec![];
    for (id, o) in &doc.d.objects {
        let Object::Dictionary(d) = o else { continue };
        let action = doc
            .sub(d, "A")
            .is_some_and(|a| a.get(b"S").and_then(Object::as_name).ok() == Some(b"GoTo"));
        if d.has(b"Dest") || action {
            if let Some(t) = target(doc, &names, d) {
                changes.push((*id, t));
            }
        }
    }
    for (id, t) in changes {
        let d = doc.dict_mut(id)?;
        d.remove(b"A");
        d.set("Dest", t);
    }
    let root = doc.root_id()?;
    let names = doc.sub(doc.catalog()?, "Names").cloned();
    let c = doc.dict_mut(root)?;
    c.remove(b"Dests");
    if let Some(mut n) = names {
        n.remove(b"Dests");
        if n.is_empty() {
            c.remove(b"Names");
        } else {
            c.set("Names", n);
        }
    }
    Ok(())
}

/// After pages were removed, detaches links and bookmarks that pointed at them.
pub fn prune_targets(doc: &mut Doc) -> Result<()> {
    let mut places = places(doc);
    inline_destinations(doc)?;
    let pages = index(doc);
    places.retain(|p| page_index(&p.1, &pages).is_some());
    set_places(doc, places)?;
    let none = HashMap::new();
    let mut broken = 0;
    let marks = read(doc);
    if !marks.is_empty() {
        fn keep(v: Vec<OutlineItem>, n: &mut usize) -> Vec<OutlineItem> {
            v.into_iter()
                .filter_map(|mut i| {
                    i.children = keep(i.children, n);
                    if i.page.is_none() && i.url.is_none() && i.children.is_empty() {
                        *n += 1;
                        None
                    } else {
                        Some(i)
                    }
                })
                .collect()
        }
        let kept = keep(marks, &mut broken);
        write(doc, &kept)?;
    }
    for p in doc.page_ids() {
        let ids: Vec<ObjectId> = doc
            .dict(p)?
            .get(b"Annots")
            .ok()
            .and_then(|a| doc.get(a).as_array().ok())
            .map(|a| a.iter().filter_map(|x| x.as_reference().ok()).collect())
            .unwrap_or_default();
        for id in ids {
            let Ok(d) = doc.dict(id) else { continue };
            if let Some(t) = target(doc, &none, d) {
                if page_index(&t, &pages).is_none() {
                    broken += 1;
                    let d = doc.dict_mut(id)?;
                    d.remove(b"Dest");
                    d.remove(b"A");
                }
            }
        }
    }
    let root = doc.root_id()?;
    let open = doc.catalog()?.get(b"OpenAction").ok().map(|o| doc.get(o).clone());
    if let Some(Object::Array(_)) = open {
        doc.dict_mut(root)?.remove(b"OpenAction");
    }
    if broken > 0 {
        doc.warn("broken-links", broken.to_string());
    }
    Ok(())
}

/// Named places with their direct targets, sorted by name.
pub(crate) fn places(doc: &Doc) -> Vec<(Vec<u8>, Object)> {
    let names = named(doc);
    let mut out: Vec<_> = names
        .values()
        .zip(names.keys())
        .filter_map(|(o, k)| Some((k.clone(), explicit(doc, &names, o)?)))
        .collect();
    out.sort_by(|a, b| a.0.cmp(&b.0));
    out
}
pub(crate) fn set_places(doc: &mut Doc, mut all: Vec<(Vec<u8>, Object)>) -> Result<()> {
    let root = doc.root_id()?;
    let mut names = doc.sub(doc.catalog()?, "Names").cloned().unwrap_or_default();
    doc.dict_mut(root)?.remove(b"Dests");
    names.remove(b"Dests");
    if !all.is_empty() {
        all.sort_by(|a, b| a.0.cmp(&b.0));
        all.dedup_by(|a, b| a.0 == b.0);
        let list = all
            .into_iter()
            .flat_map(|(k, v)| [Object::String(k, lopdf::StringFormat::Literal), v])
            .collect();
        let id = doc
            .d
            .add_object(Dictionary::from_iter([("Names", Object::Array(list))]));
        names.set("Dests", id);
    }
    let c = doc.dict_mut(root)?;
    if names.is_empty() {
        c.remove(b"Names");
    } else {
        c.set("Names", names);
    }
    Ok(())
}
pub fn named_places(doc: &Doc) -> Vec<NamedPlace> {
    let pages = index(doc);
    places(doc)
        .into_iter()
        .map(|(k, o)| NamedPlace {
            name: read_text(&Object::String(k, lopdf::StringFormat::Literal)).unwrap_or_default(),
            page: page_index(&o, &pages),
            top: height(doc, &o),
        })
        .collect()
}
pub fn set_place(doc: &mut Doc, title: &str, page: Option<usize>, top: Option<f32>) -> Result<()> {
    let title = title.trim();
    if title.is_empty() {
        return Err(FfError::invalid("enter a name"));
    }
    let mut all = places(doc);
    let old = all.len();
    all.retain(|(k, _)| read_text(&Object::String(k.clone(), lopdf::StringFormat::Literal)).as_deref() != Some(title));
    match page {
        Some(p) => {
            let Object::String(k, _) = text(title) else {
                return Err(FfError::invalid("enter a name"));
            };
            all.push((k, spot(doc, doc.page(p)?, top)?));
        }
        None if all.len() == old => return Err(FfError::invalid(format!("there is no place named “{title}”"))),
        // Links that used the name keep working.
        None => inline_destinations(doc)?,
    }
    set_places(doc, all)
}

/// The label of every page as its style, prefix and number; none when the document has no labels.
pub(crate) type Label = Option<(Option<Vec<u8>>, String, u32)>;
pub(crate) fn label_list(doc: &Doc) -> Option<Vec<Label>> {
    let list = doc.catalog().ok().and_then(|c| doc.sub(c, "PageLabels"))?;
    let e = label_ranges(doc, list);
    let mut out: Vec<Label> = vec![None; doc.page_ids().len()];
    for (i, (from, d)) in e.iter().enumerate() {
        let end = e.get(i + 1).map_or(out.len(), |n| n.0).min(out.len());
        let style = doc.key(d, "S").and_then(|s| s.as_name().ok()).map(<[u8]>::to_vec);
        let prefix = doc.key(d, "P").and_then(read_text).unwrap_or_default();
        let start = (doc.key(d, "St").and_then(num).unwrap_or(1.0) as u32).max(1);
        for (k, label) in out.iter_mut().enumerate().take(end).skip(*from) {
            *label = Some((style.clone(), prefix.clone(), start.saturating_add((k - from) as u32)));
        }
    }
    Some(out)
}
/// Pages without a label of their own show their position.
pub(crate) fn write_labels(doc: &mut Doc, all: &[Label]) -> Result<()> {
    let root = doc.root_id()?;
    if all.iter().all(Option::is_none) {
        doc.dict_mut(root)?.remove(b"PageLabels");
        return Ok(());
    }
    let mut nums: Vec<Object> = vec![];
    for (i, l) in all.iter().enumerate() {
        let follows = i > 0
            && match (&all[i - 1], l) {
                (None, None) => true,
                (Some(a), Some(b)) => a.0 == b.0 && a.1 == b.1 && a.2 + 1 == b.2,
                _ => false,
            };
        if follows {
            continue;
        }
        let mut d = Dictionary::new();
        match l {
            Some((style, prefix, n)) => {
                if let Some(s) = style {
                    d.set("S", Object::Name(s.clone()));
                }
                if !prefix.is_empty() {
                    d.set("P", text(prefix));
                }
                d.set("St", *n as i64);
            }
            None => {
                d.set("S", name("D"));
                d.set("St", i as i64 + 1);
            }
        }
        nums.extend([(i as i64).into(), Object::Dictionary(d)]);
    }
    doc.dict_mut(root)?
        .set("PageLabels", Dictionary::from_iter([("Nums", Object::Array(nums))]));
    Ok(())
}
/// Ranges in a number tree, which large documents split over several nodes.
fn label_ranges<'a>(doc: &'a Doc, root: &'a Dictionary) -> Vec<(usize, &'a Dictionary)> {
    let (mut todo, mut out, mut guard) = (vec![root], vec![], 0);
    while let Some(d) = todo.pop() {
        guard += 1;
        if guard > 100_000 {
            break;
        }
        if let Some(Object::Array(a)) = doc.key(d, "Nums") {
            out.extend(
                a.as_chunks::<2>()
                    .0
                    .iter()
                    .filter_map(|p| Some((num(doc.get(&p[0]))?.max(0.0) as usize, doc.get(&p[1]).as_dict().ok()?))),
            );
        }
        if let Some(Object::Array(k)) = doc.key(d, "Kids") {
            todo.extend(k.iter().filter_map(|k| doc.get(k).as_dict().ok()));
        }
    }
    out.sort_by_key(|e| e.0);
    out
}

pub fn set_labels(doc: &mut Doc, from: usize, style: NumberStyle, prefix: &str, start: u32) -> Result<()> {
    doc.page(from)?;
    let mut map: std::collections::BTreeMap<i64, Object> = Default::default();
    if let Some(l) = doc.catalog().ok().and_then(|c| doc.sub(c, "PageLabels")) {
        for (k, d) in label_ranges(doc, l) {
            map.insert(k as i64, Object::Dictionary(d.clone()));
        }
    }
    if from > 0 {
        map.entry(0)
            .or_insert_with(|| Object::Dictionary(Dictionary::from_iter([("S", name("D"))])));
    }
    let mut d = Dictionary::from_iter([
        (
            "S",
            name(match style {
                NumberStyle::Arabic => "D",
                NumberStyle::RomanLower => "r",
                NumberStyle::RomanUpper => "R",
            }),
        ),
        ("St", (start.max(1) as i64).into()),
    ]);
    if !prefix.is_empty() {
        d.set("P", text(prefix));
    }
    map.insert(from as i64, Object::Dictionary(d));
    let nums = map.into_iter().flat_map(|(k, v)| [k.into(), v]).collect();
    let root = doc.root_id()?;
    doc.dict_mut(root)?
        .set("PageLabels", Dictionary::from_iter([("Nums", Object::Array(nums))]));
    Ok(())
}
pub fn labels(doc: &Doc, count: usize) -> Vec<Option<String>> {
    let mut out = vec![None; count];
    let Some(list) = doc.catalog().ok().and_then(|c| doc.sub(c, "PageLabels")) else {
        return out;
    };
    let e = label_ranges(doc, list);
    for (i, (from, d)) in e.iter().enumerate() {
        let pre = doc.key(d, "P").and_then(read_text).unwrap_or_default();
        let st = doc.key(d, "St").and_then(num).unwrap_or(1.0) as u32;
        let s = doc.key(d, "S").and_then(|s| s.as_name().ok());
        for (k, slot) in out
            .iter_mut()
            .enumerate()
            .take(e.get(i + 1).map_or(count, |n| n.0).min(count))
            .skip(*from)
        {
            let n = st.max(1).saturating_add((k - from) as u32);
            *slot = Some(
                pre.clone()
                    + &match s {
                        // Letters and numerals grow with the number; past any real use, digits stay readable.
                        Some(b"r" | b"R" | b"A" | b"a") if n > 4000 => n.to_string(),
                        Some(b"r") => ff_core::pages::roman(n, false),
                        Some(b"R") => ff_core::pages::roman(n, true),
                        Some(b"A" | b"a") => {
                            let c = (b'A' + ((n - 1) % 26) as u8) as char;
                            let t = c.to_string().repeat(((n - 1) / 26 + 1) as usize);
                            if s == Some(b"a") {
                                t.to_lowercase()
                            } else {
                                t
                            }
                        }
                        Some(_) => n.to_string(),
                        None => String::new(),
                    },
            );
        }
    }
    out
}

fn web(u: &str) -> Result<Dictionary> {
    if !(u.starts_with("https://") || u.starts_with("http://") || u.starts_with("mailto:"))
        || !u.is_ascii()
        || u.contains(char::is_whitespace)
    {
        return Err(FfError::invalid("links must start with https://, http:// or mailto:"));
    }
    Ok(Dictionary::from_iter([
        ("S", name("URI")),
        ("URI", Object::string_literal(u)),
    ]))
}
pub fn add_link(doc: &mut Doc, page: usize, a: &Area, url: Option<&str>, to: Option<usize>) -> Result<()> {
    let id = doc.page(page)?;
    let r = doc.geo(id)?.area_to_user(a);
    let mut d = Dictionary::from_iter([
        ("Type", name("Annot")),
        ("Subtype", name("Link")),
        ("Rect", rect(r)),
        ("Border", Object::Array(vec![0.into(), 0.into(), 0.into()])),
        ("F", 4.into()),
        ("P", id.into()),
    ]);
    match (url, to) {
        (Some(u), None) => d.set("A", web(u)?),
        (None, Some(p)) => {
            let t = doc.page(p)?;
            d.set("Dest", Object::Array(vec![t.into(), name("Fit")]));
        }
        _ => return Err(FfError::invalid("choose a web address or a page")),
    }
    let x = doc.d.add_object(d);
    crate::annot::attach(doc, id, x)
}

/// Pages that list the bookmarks. Returns how many were added.
pub fn add_contents(doc: &mut Doc, title: &str, depth: usize, after: usize) -> Result<usize> {
    use crate::{
        draw::{self, Canvas},
        font::{Fonts, Style},
        geom::Matrix,
        pages,
    };
    use std::fmt::Write;
    if depth == 0 {
        return Err(FfError::invalid("choose 1 or more levels"));
    }
    fn flat(v: &[OutlineItem], level: usize, depth: usize, out: &mut Vec<(usize, String, usize, Option<f32>)>) {
        for i in v {
            if let Some(p) = i.page {
                out.push((
                    level,
                    i.title.split_whitespace().collect::<Vec<_>>().join(" "),
                    p,
                    i.top,
                ));
            }
            if level + 1 < depth {
                flat(&i.children, level + 1, depth, out);
            }
        }
    }
    let marks = read(doc);
    let mut rows = vec![];
    flat(&marks, 0, depth, &mut rows);
    if rows.is_empty() {
        return Err(FfError::invalid(
            "add bookmarks first; the contents page is made from them",
        ));
    }
    let before = doc.page_ids();
    if after > before.len() {
        return Err(FfError::invalid(format!("page {after} does not exist")));
    }
    let like = before[after.min(before.len() - 1)];
    let (w, h) = doc.geo(like)?.size();
    let edge = (w.min(h) * 0.1).clamp(18.0, 72.0);
    let size = (w / 54.0).clamp(7.0, 11.0);
    let step = size * 1.75;
    let head = size * 1.8;
    let mut fonts = Fonts::default();
    let room = |level: usize| (w - edge * 2.0 - level as f64 * size * 1.5 - size * 4.0).max(size * 6.0);
    // Long titles take several lines; the page number stands on the last one.
    let mut laid = vec![];
    for r in rows {
        let t = if r.1.is_empty() { "…".to_owned() } else { r.1.clone() };
        let lines = draw::wrap(&mut fonts, &t, Style::default(), size, room(r.0))?;
        laid.push((r, lines));
    }
    let title = title.trim();
    let mut sheets: Vec<Vec<(f64, usize)>> = vec![vec![]];
    let mut y = h - edge - if title.is_empty() { 0.0 } else { head * 2.0 };
    for (i, (_, lines)) in laid.iter().enumerate() {
        let tall = step + (lines.len() - 1) as f64 * size * 1.3;
        if y - tall < edge && sheets.last().is_some_and(|s| !s.is_empty()) {
            sheets.push(vec![]);
            y = h - edge;
        }
        if let Some(s) = sheets.last_mut() {
            s.push((y, i));
        }
        y -= tall;
    }
    let count = sheets.len();
    pages::check_count(before.len() + count)?;
    let new = (0..count)
        .map(|_| pages::blank_page(doc, w, h, None))
        .collect::<Result<Vec<_>>>()?;
    pages::insert(doc, after, new.clone())?;
    let total = before.len() + count;
    let shown = labels(doc, total);
    let ink = "0.1 0.1 0.1";
    for (n, (id, list)) in new.iter().zip(sheets).enumerate() {
        let mut c = Canvas::default();
        if n == 0 && !title.is_empty() {
            let at = Matrix::translate(edge, h - edge - head);
            c.line(doc, &mut fonts, title, Style::bold(true), head, ink, at)?;
        }
        for (top, i) in list {
            let ((level, _, page, place), lines) = &laid[i];
            let x = edge + *level as f64 * size * 1.5;
            let mut y = top - step * 0.7;
            for (k, l) in lines.iter().enumerate() {
                if k > 0 {
                    y -= size * 1.3;
                }
                c.line(
                    doc,
                    &mut fonts,
                    l,
                    Style::bold(*level == 0),
                    size,
                    ink,
                    Matrix::translate(x, y),
                )?;
            }
            let to = page + if *page >= after { count } else { 0 };
            let label = shown.get(to).cloned().flatten().unwrap_or_else(|| (to + 1).to_string());
            let end = fonts.width(&label, Style::default())? * size;
            let at = Matrix::translate(w - edge - end, y);
            c.line(doc, &mut fonts, &label, Style::default(), size, ink, at)?;
            let last = lines.last().map_or("", String::as_str);
            let from = x + fonts.width(last, Style::bold(*level == 0))? * size + size * 0.6;
            let until = w - edge - end - size * 0.6;
            if until > from {
                let _ = writeln!(
                    c.ops,
                    "q 0.55 G 0.6 w 1 J [0 3] 0 d {until:.2} {:.2} m {from:.2} {:.2} l S Q",
                    y + 0.8,
                    y + 0.8
                );
            }
            let dest = spot(doc, before[*page], *place)?;
            let link = doc.d.add_object(Dictionary::from_iter([
                ("Type", name("Annot")),
                ("Subtype", name("Link")),
                ("Rect", rect([x, y - size * 0.35, w - edge, top])),
                ("Border", Object::Array(vec![0.into(), 0.into(), 0.into()])),
                ("Dest", dest),
            ]));
            crate::annot::attach(doc, *id, link)?;
        }
        c.place(doc, *id, false)?;
    }
    fonts.finish(doc)?;
    let mut marks = read(doc);
    marks.insert(
        0,
        OutlineItem {
            title: if title.is_empty() {
                "Contents".into()
            } else {
                title.into()
            },
            page: Some(after),
            ..Default::default()
        },
    );
    write(doc, &marks)?;
    Ok(count)
}
