//! What is left of a file that was cut off. The list of pages usually stands near the end, so it is often
//! gone while the pages themselves are all there.
use crate::doc::{name, Doc};
use ff_core::{FfError, Result};
use lopdf::{xref::XrefEntry, Dictionary, Document, Object, ObjectId};
use std::collections::HashSet;

/// What could be put together again.
pub struct Salvaged {
    pub doc: Doc,
    /// Pages left out because what they show is gone.
    pub lost: usize,
    /// Pages that were kept although a font, picture or other part of theirs is gone.
    pub incomplete: usize,
    /// Pages whose paper size was in a lost part.
    pub unsized_pages: usize,
}

fn nothing() -> FfError {
    FfError::damaged("nothing could be recovered: no complete page is left in the file")
}

/// The highest number any object announces.
fn highest(b: &[u8]) -> u32 {
    let mut most = 0;
    for (i, w) in b.windows(4).enumerate() {
        if w != b" obj" {
            continue;
        }
        // Backwards over the generation and the number in front of it.
        let mut words = b[i.saturating_sub(24)..i]
            .rsplit(|c| !c.is_ascii_digit())
            .filter(|w| !w.is_empty());
        let (_, Some(number)) = (words.next(), words.next()) else {
            continue;
        };
        let number = std::str::from_utf8(number).ok().and_then(|n| n.parse().ok());
        most = most.max(number.unwrap_or(0));
    }
    most
}

/// Whether everything an object refers to is there.
fn whole(d: &Document, o: &Object, seen: &mut HashSet<ObjectId>) -> bool {
    let mut todo = vec![o];
    while let Some(o) = todo.pop() {
        match o {
            Object::Reference(r) => match d.objects.get(r) {
                Some(o) if seen.insert(*r) => todo.push(o),
                Some(_) => {}
                None => return false,
            },
            Object::Array(a) => todo.extend(a),
            Object::Dictionary(d) => todo.extend(
                // The way back up the tree is not part of what a page shows.
                d.iter().filter(|e| e.0 != b"Parent" && e.0 != b"P").map(|e| e.1),
            ),
            Object::Stream(s) => todo.extend(s.dict.iter().map(|e| e.1)),
            _ => {}
        }
    }
    true
}

fn is(d: &Object, kind: &[u8]) -> bool {
    d.as_dict()
        .ok()
        .and_then(|d| d.get(b"Type").ok())
        .and_then(|t| t.as_name().ok())
        == Some(kind)
}

/// The pages in the order of the lists that survive, then any that no surviving list names.
fn pages(d: &Document) -> Vec<(ObjectId, Dictionary)> {
    let kids = |id: &ObjectId| -> Vec<ObjectId> {
        let node = d.get_dictionary(*id).ok();
        let list = node
            .and_then(|n| n.get(b"Kids").ok())
            .and_then(|k| d.dereference(k).ok());
        list.and_then(|k| k.1.as_array().ok())
            .into_iter()
            .flatten()
            .filter_map(|k| k.as_reference().ok())
            .collect()
    };
    let mut lists: Vec<ObjectId> = d
        .objects
        .iter()
        .filter(|(_, o)| is(o, b"Pages"))
        .map(|(id, _)| *id)
        .collect();
    let named: HashSet<ObjectId> = lists.iter().flat_map(&kids).collect();
    lists.sort_by_key(|id| (named.contains(id), *id));
    // Where each page stands in the file, for those that no list names.
    let place = |id: &ObjectId| match d.reference_table.get(id.0) {
        Some(XrefEntry::Normal { offset, .. }) => (*offset, *id),
        _ => (u32::MAX, *id),
    };
    let mut loose: Vec<ObjectId> = d
        .objects
        .iter()
        .filter(|(_, o)| is(o, b"Page"))
        .map(|(id, _)| *id)
        .collect();
    loose.sort_by_key(place);
    let (mut out, mut seen) = (vec![], HashSet::new());
    for start in lists.into_iter().chain(loose) {
        let mut todo = vec![(start, Dictionary::new())];
        while let Some((id, mut inherited)) = todo.pop() {
            if !seen.insert(id) || seen.len() > 200_000 {
                continue;
            }
            let Ok(node) = d.get_dictionary(id) else { continue };
            for k in ["Resources", "MediaBox", "CropBox", "Rotate"] {
                if let Ok(v) = node.get(k.as_bytes()) {
                    inherited.set(k, v.clone());
                }
            }
            if node.has(b"Kids") {
                todo.extend(kids(&id).into_iter().rev().map(|k| (k, inherited.clone())));
            } else {
                // A page whose list is lost may still be under one that survives.
                let mut up = node.get(b"Parent").and_then(Object::as_reference).ok();
                for _ in 0..32 {
                    let Some(list) = up.and_then(|u| d.get_dictionary(u).ok()) else {
                        break;
                    };
                    for k in ["Resources", "MediaBox", "CropBox", "Rotate"] {
                        if let Ok(v) = list.get(k.as_bytes()) {
                            if !inherited.has(k.as_bytes()) {
                                inherited.set(k, v.clone());
                            }
                        }
                    }
                    up = list.get(b"Parent").and_then(Object::as_reference).ok();
                }
                out.push((id, inherited));
            }
        }
    }
    out
}

/// Pages that still show something although a part of them, such as a font or a picture, is no longer there.
pub fn incomplete(doc: &Doc) -> usize {
    let gone = |page: &ObjectId| {
        let Ok(p) = doc.dict(*page) else { return false };
        // A list of contents with a hole in it shows only the other parts.
        let holed = p
            .get(b"Contents")
            .ok()
            .and_then(|c| doc.get(c).as_array().ok())
            .is_some_and(|a| a.iter().any(|c| doc.get(c).is_null()) && !a.iter().all(|c| doc.get(c).is_null()));
        let mut todo: Vec<&Object> = p.get(b"Resources").into_iter().collect();
        let mut seen = HashSet::new();
        while let Some(o) = todo.pop() {
            match o {
                Object::Reference(r) if seen.insert(*r) => todo.push(doc.get(o)),
                Object::Array(a) => todo.extend(a),
                Object::Dictionary(d) => {
                    if d.iter().any(|e| e.1.is_null()) {
                        return true;
                    }
                    todo.extend(d.iter().filter(|e| e.0 != b"Parent" && e.0 != b"P").map(|e| e.1));
                }
                Object::Stream(s) => todo.extend(s.dict.iter().map(|e| e.1)),
                _ => {}
            }
        }
        holed || p.get(b"Resources").is_ok_and(|r| doc.get(r).is_null())
    };
    doc.page_ids().iter().filter(|p| gone(p)).count()
}

/// Puts a document together from the pages that survive in a file that can't be opened any more.
pub fn salvage(bytes: &[u8]) -> Result<Salvaged> {
    let has = |word: &[u8]| bytes.windows(word.len()).any(|w| w == word);
    // What is encrypted can't be read without the list of keys, which is what gets lost.
    if !has(b"%PDF-") || has(b"/Encrypt") {
        return Err(nothing());
    }
    // Only objects that were written to their end.
    let end = bytes
        .windows(6)
        .rposition(|w| w == b"endobj")
        .map(|i| i + 6)
        .ok_or_else(nothing)?;
    let first = highest(&bytes[..end])
        .checked_add(1)
        .filter(|n| *n < 4_000_000)
        .ok_or_else(nothing)?;
    // An empty catalogue, so that the reader has a place to start from and lists what it finds.
    let mut made = bytes[..end].to_vec();
    made.extend_from_slice(
        format!(
            "\n{first} 0 obj\n<</Type/Catalog/Pages {next} 0 R>>\nendobj\n{next} 0 obj\n<</Type/Pages/Kids[]/Count 0>>\nendobj\ntrailer\n<</Root {first} 0 R/Size {size}>>\n%%EOF\n",
            next = first + 1,
            size = first + 2
        )
        .as_bytes(),
    );
    let options = lopdf::LoadOptions {
        max_decompressed_size: Some(crate::doc::STREAM_LIMIT),
        ..Default::default()
    };
    let mut d = Document::load_mem_with_options(&made, options).map_err(|_| nothing())?;
    d.objects.remove(&(first, 0));
    d.objects.remove(&(first + 1, 0));
    // What the pages refer to and the cut took away must not come to mean the list made here.
    crate::doc::reserve_named(&mut d);
    let root = d.new_object_id();
    let (mut kept, mut lost, mut incomplete, mut unsized_pages) = (vec![], 0, 0, 0);
    for (id, inherited) in pages(&d) {
        let Ok(mut page) = d.get_dictionary(id).cloned() else {
            continue;
        };
        for (k, v) in inherited.iter() {
            if !page.has(k) {
                page.set(k.clone(), v.clone());
            }
        }
        // Without what it shows, or the fonts to show it with, a page would come out blank.
        let shows = page.get(b"Contents").is_ok();
        let gone = |k: &[u8]| page.get(k).is_ok_and(|v| d.dereference(v).is_err());
        let content = page.get(b"Contents").is_ok_and(|c| !whole(&d, c, &mut HashSet::new()));
        if content || shows && (!page.has(b"Resources") || gone(b"Resources")) {
            lost += 1;
            continue;
        }
        if !page.has(b"MediaBox") {
            unsized_pages += 1;
            page.set("MediaBox", vec![0.into(), 0.into(), 595.into(), 842.into()]);
        }
        let parts = page.get(b"Resources").ok();
        if parts.is_some_and(|p| !whole(&d, p, &mut HashSet::new())) {
            incomplete += 1;
        }
        page.set("Parent", root);
        d.objects.insert(id, page.into());
        kept.push(Object::Reference(id));
    }
    if kept.is_empty() {
        return Err(nothing());
    }
    let count = kept.len() as i64;
    d.objects.insert(
        root,
        Dictionary::from_iter([
            ("Type", name("Pages")),
            ("Count", count.into()),
            ("Kids", Object::Array(kept)),
        ])
        .into(),
    );
    let catalog = d.add_object(Dictionary::from_iter([
        ("Type", name("Catalog")),
        ("Pages", root.into()),
    ]));
    d.trailer = Dictionary::from_iter([("Root", Object::Reference(catalog))]);
    let mut out = vec![];
    d.save_to(&mut out).map_err(|_| nothing())?;
    Ok(Salvaged {
        doc: Doc::open(&out, None)?,
        lost,
        incomplete,
        unsized_pages,
    })
}
