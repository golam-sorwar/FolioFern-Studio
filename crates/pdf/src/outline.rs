//! Bookmarks, destinations, labels and links.
use crate::doc::{name, num, read_text, rect, text, Doc};
use ff_core::{Area, FfError, NumberStyle, OutlineItem, Result};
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
            for p in a.chunks_exact(2) {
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
            out.push(OutlineItem {
                title: doc.key(i, "Title").and_then(read_text).unwrap_or_default(),
                page: target(doc, n, i).and_then(|t| page_index(&t, p)),
                children: level(doc, i, n, p, seen, depth + 1),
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
                d.set(
                    "Dest",
                    Object::Array(vec![p.into(), name("XYZ"), Object::Null, Object::Null, Object::Null]),
                );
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
    inline_destinations(doc)?;
    let pages = index(doc);
    let none = HashMap::new();
    let mut broken = 0;
    let marks = read(doc);
    if !marks.is_empty() {
        fn keep(v: Vec<OutlineItem>, n: &mut usize) -> Vec<OutlineItem> {
            v.into_iter()
                .filter_map(|mut i| {
                    i.children = keep(i.children, n);
                    if i.page.is_none() && i.children.is_empty() {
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

pub fn set_labels(doc: &mut Doc, from: usize, style: NumberStyle, prefix: &str, start: u32) -> Result<()> {
    doc.page(from)?;
    let mut map: std::collections::BTreeMap<i64, Object> = Default::default();
    if let Some(Object::Array(a)) = doc
        .catalog()
        .ok()
        .and_then(|c| doc.sub(c, "PageLabels"))
        .and_then(|l| doc.key(l, "Nums"))
    {
        for p in a.chunks_exact(2) {
            if let Some(k) = num(doc.get(&p[0])) {
                map.insert(k as i64, doc.get(&p[1]).clone());
            }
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
    let Some(Object::Array(a)) = doc
        .catalog()
        .ok()
        .and_then(|c| doc.sub(c, "PageLabels"))
        .and_then(|l| doc.key(l, "Nums"))
    else {
        return out;
    };
    let mut e: Vec<(usize, &Dictionary)> = a
        .chunks_exact(2)
        .filter_map(|p| Some((num(doc.get(&p[0]))?.max(0.0) as usize, doc.get(&p[1]).as_dict().ok()?)))
        .collect();
    e.sort_by_key(|e| e.0);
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
        (Some(u), None) => {
            if !(u.starts_with("https://") || u.starts_with("http://") || u.starts_with("mailto:"))
                || !u.is_ascii()
                || u.contains(char::is_whitespace)
            {
                return Err(FfError::invalid("links must start with https://, http:// or mailto:"));
            }
            d.set(
                "A",
                Dictionary::from_iter([("S", name("URI")), ("URI", Object::string_literal(u))]),
            );
        }
        (None, Some(p)) => {
            let t = doc.page(p)?;
            d.set("Dest", Object::Array(vec![t.into(), name("Fit")]));
        }
        _ => return Err(FfError::invalid("choose a web address or a page")),
    }
    let x = doc.d.add_object(d);
    crate::annot::attach(doc, id, x)
}
