//! Tells where the bytes of a document are, and what compressing it with given settings would change.
use crate::{
    compress::{self, Content, Made, Wants},
    doc::{num, read_text, Doc},
    forms, inspect, outline, Pdfium,
};
use ff_core::{Losses, Preset, Result, SizeAsk, SizeItem, SizeKind, SizeReason, SizeReport, SizeShare};
use lopdf::{Dictionary, Object, ObjectId, Stream};
use std::collections::{BTreeMap, HashMap, HashSet};

/// Parts that are described one by one, and pictures that are tried out with the settings.
const ITEMS: usize = 12;
/// Parts smaller than this are only part of the sums.
const SMALL: usize = 2048;
const PAGES: usize = 24;

fn refs(o: &Object, f: &mut dyn FnMut(ObjectId)) {
    match o {
        Object::Reference(r) => f(*r),
        Object::Array(a) => a.iter().for_each(|o| refs(o, f)),
        Object::Dictionary(d) => d.iter().for_each(|e| refs(e.1, f)),
        Object::Stream(s) => s.dict.iter().for_each(|e| refs(e.1, f)),
        _ => {}
    }
}

/// Streams each page needs, without following links to other pages.
fn uses(doc: &Doc) -> HashMap<ObjectId, Vec<usize>> {
    let mut m: HashMap<ObjectId, Vec<usize>> = HashMap::new();
    for (n, p) in doc.page_ids().into_iter().enumerate() {
        let mut seen = HashSet::from([p]);
        let mut todo = vec![];
        if let Ok(d) = doc.dict(p) {
            d.iter()
                .filter(|e| e.0 != b"Parent")
                .for_each(|e| refs(e.1, &mut |r| todo.push(r)));
        }
        while let Some(id) = todo.pop() {
            if !seen.insert(id) {
                continue;
            }
            let Ok(o) = doc.d.get_object(id) else { continue };
            let kind = o.as_dict().ok().and_then(|d| d.get(b"Type").ok()?.as_name().ok());
            if matches!(kind, Some(b"Page" | b"Pages" | b"StructElem" | b"StructTreeRoot")) {
                continue;
            }
            if matches!(o, Object::Stream(_)) {
                m.entry(id).or_default().push(n);
            }
            let parts: Vec<&Object> = match o {
                Object::Dictionary(d) => d
                    .iter()
                    .filter(|e| e.0 != b"Parent" && e.0 != b"P")
                    .map(|e| e.1)
                    .collect(),
                Object::Stream(s) => s.dict.iter().map(|e| e.1).collect(),
                o => vec![o],
            };
            for o in parts {
                refs(o, &mut |r| todo.push(r));
            }
        }
    }
    m
}

/// Everything reachable from the end of the file.
fn alive(doc: &Doc) -> HashSet<ObjectId> {
    let mut seen = HashSet::new();
    let mut todo = vec![];
    doc.d.trailer.iter().for_each(|e| refs(e.1, &mut |r| todo.push(r)));
    while let Some(id) = todo.pop() {
        if seen.insert(id) {
            if let Ok(o) = doc.d.get_object(id) {
                refs(o, &mut |r| todo.push(r));
            }
        }
    }
    seen
}

struct FontUse {
    name: String,
    form: bool,
    subset: bool,
}
/// What role streams play that can't be told from the stream itself.
#[derive(Default)]
struct Roles {
    fonts: HashMap<ObjectId, FontUse>,
    masks: HashSet<ObjectId>,
    files: HashMap<ObjectId, String>,
    details: HashSet<ObjectId>,
}
fn roles(doc: &Doc) -> Roles {
    let mut r = Roles::default();
    let mut form = HashSet::new();
    let dr = forms::form(doc)
        .and_then(|f| doc.sub(f, "DR"))
        .and_then(|d| doc.sub(d, "Font"));
    for (_, f) in dr.into_iter().flat_map(|f| f.iter()) {
        let inner = doc
            .get(f)
            .as_dict()
            .ok()
            .and_then(|d| crate::program::holder(doc, d, d.has(b"DescendantFonts")));
        if let Some(d) = inner.and_then(|d| doc.sub(d, "FontDescriptor")) {
            for k in ["FontFile", "FontFile2", "FontFile3"] {
                form.extend(d.get(k.as_bytes()).ok().and_then(|o| o.as_reference().ok()));
            }
        }
    }
    let id = |d: &Dictionary, k: &str| d.get(k.as_bytes()).ok().and_then(|o| o.as_reference().ok());
    for o in doc.d.objects.values() {
        let d = match o {
            Object::Dictionary(d) => d,
            Object::Stream(s) => &s.dict,
            _ => continue,
        };
        for k in ["FontFile", "FontFile2", "FontFile3"] {
            let Some(f) = id(d, k) else { continue };
            let full = doc.key(d, "FontName").and_then(read_text).unwrap_or_default();
            let subset = full.split_once('+').filter(|p| p.0.len() == 6);
            r.fonts.insert(
                f,
                FontUse {
                    name: subset.map_or(full.clone(), |p| p.1.to_owned()),
                    form: form.contains(&f),
                    subset: subset.is_some(),
                },
            );
        }
        for k in ["SMask", "Mask"] {
            r.masks.extend(id(d, k));
        }
        if let Some(e) = doc.sub(d, "EF") {
            let n = doc.key(d, "UF").or_else(|| doc.key(d, "F")).and_then(read_text);
            for k in ["F", "UF"] {
                if let Some(f) = id(e, k) {
                    r.files.insert(f, n.clone().unwrap_or_default());
                }
            }
        }
        for k in ["Metadata", "Thumb", "DestOutputProfile"] {
            r.details.extend(id(d, k));
        }
        if let Ok(p) = d.get(b"PieceInfo") {
            let mut todo = vec![p];
            let mut seen = HashSet::new();
            while let Some(o) = todo.pop() {
                refs(o, &mut |i| {
                    if seen.len() < 10_000 && seen.insert(i) {
                        r.details.insert(i);
                    }
                });
                if let Object::Reference(i) = o {
                    todo.extend(doc.d.get_object(*i).ok());
                }
            }
        }
        if let Some(Object::Array(a)) = doc.key(d, "ColorSpace").filter(|_| d.has(b"Width")) {
            if matches!(a.first().map(|n| doc.get(n)), Some(Object::Name(n)) if n == b"ICCBased") {
                r.details.extend(a.get(1).and_then(|o| o.as_reference().ok()));
            }
        }
    }
    r
}

/// What pages that become pictures would no longer have.
pub fn losses(doc: &Doc, source: &[u8], password: Option<&str>) -> Result<Losses> {
    let view = Pdfium::get()?.open(source.to_vec(), password)?;
    let mut l = Losses {
        signed: inspect::is_signed(doc),
        fields: forms::fields(doc).len(),
        tagged: doc.catalog()?.has(b"StructTreeRoot"),
        layers: crate::facts::layers(doc).len(),
        ..Default::default()
    };
    let mut todo = outline::read(doc);
    while let Some(i) = todo.pop() {
        l.bookmarks += 1;
        todo.extend(i.children);
    }
    for o in doc.d.objects.values() {
        l.attachments += usize::from(o.as_dict().is_ok_and(|d| d.has(b"EF")));
    }
    for (n, p) in doc.page_ids().into_iter().enumerate() {
        if n < view.pages && !view.text(n)?.plain().trim().is_empty() {
            l.text_pages += 1;
        }
        let all = doc.key(doc.dict(p)?, "Annots").and_then(|a| a.as_array().ok());
        for a in all.into_iter().flatten() {
            let kind = doc.get(a).as_dict().ok().and_then(|d| doc.key(d, "Subtype"));
            match kind.and_then(|k| k.as_name().ok()) {
                Some(b"Link") => l.links += 1,
                Some(b"Widget" | b"Popup") | None => {}
                _ => l.comments += 1,
            }
        }
    }
    Ok(l)
}

fn size_of(s: &Stream) -> u64 {
    s.content.len() as u64
}

/// Where the bytes of a file are. Whatever several pages share is counted once.
pub fn weigh(source: &[u8], password: Option<&str>, ask: &SizeAsk) -> Result<SizeReport> {
    let doc = Doc::open(source, password)?;
    let losses = losses(&doc, source, password)?;
    let (roles, uses, alive) = (roles(&doc), uses(&doc), alive(&doc));
    let wants = Wants::new(ask.preset, ask.dpi, ask.quality);
    let trims =
        ask.preset != Preset::Lossless && (ask.limited || matches!(ask.preset, Preset::Email | Preset::Smallest));

    let mut shares: BTreeMap<SizeKind, (u64, usize)> = BTreeMap::new();
    let mut add = |k: SizeKind, n: u64| {
        let e = shares.entry(k).or_default();
        *e = (e.0 + n, e.1 + 1);
    };
    let mut parts: Vec<(ObjectId, SizeKind, &Stream)> = vec![];
    let mut pictures: Vec<(ObjectId, &Stream)> = vec![];
    let mut known: HashMap<(&[u8], String), ObjectId> = HashMap::new();
    let (mut repeated, mut sum) = (0, 0);
    for (id, o) in &doc.d.objects {
        let Object::Stream(s) = o else { continue };
        // The list of objects is part of what holds the file together.
        if !alive.contains(id) || s.dict.has_type(b"XRef") || s.dict.has_type(b"ObjStm") {
            continue;
        }
        sum += size_of(s);
        if known
            .insert((s.content.as_slice(), format!("{:?}", s.dict)), *id)
            .is_some()
        {
            repeated += size_of(s);
        }
        let kind = if roles.fonts.contains_key(id) {
            SizeKind::Font
        } else if roles.files.contains_key(id) {
            SizeKind::Attachment
        } else if roles.details.contains(id) {
            SizeKind::Details
        } else if doc.key(&s.dict, "Subtype").and_then(|n| n.as_name().ok()) == Some(b"Image") {
            pictures.push((*id, s));
            continue;
        } else {
            SizeKind::Content
        };
        add(kind, size_of(s));
        parts.push((*id, kind, s));
    }
    pictures.sort_by_key(|p| std::cmp::Reverse(size_of(p.1)));

    // Pictures are looked at closely, largest first. The others count as what they most likely are.
    let near: HashSet<ObjectId> = pictures.iter().take(ITEMS).map(|p| p.0).collect();
    let lossy = wants.settings.is_some();
    let seen = compress::survey(&doc, true, true, Some(&near))?;
    // What the settings allow is judged apart from what a picture shows.
    let strict = if lossy && !wants.convert {
        compress::survey(&doc, true, false, Some(&near))?
    } else {
        vec![]
    };
    let mut items = vec![];
    for (id, s) in &pictures {
        let g = |k: &str| doc.key(&s.dict, k).and_then(num).unwrap_or(0.0) as u32;
        let p = seen.iter().find(|p| p.id == *id);
        let kind = match p.map(|p| p.content) {
            _ if roles.masks.contains(id) => SizeKind::Mask,
            Some(Content::Photo) => SizeKind::Photo,
            Some(Content::Text) => SizeKind::Scan,
            Some(Content::TwoTones) => SizeKind::BlackWhite,
            // What can't be read is most often a photograph.
            Some(Content::Drawing) if p.is_some_and(|p| p.unreadable()) => SizeKind::Photo,
            Some(Content::Drawing) => SizeKind::Drawing,
            Some(Content::Mask) => SizeKind::Mask,
            None if g("BitsPerComponent") == 1 => SizeKind::BlackWhite,
            None => SizeKind::Photo,
        };
        add(kind, size_of(s));
        if !near.contains(id) || size_of(s) < SMALL as u64 {
            continue;
        }
        let judged = strict.iter().find(|p| p.id == *id).or(p);
        let exact = compress::exact_size(&doc, s);
        let (reason, after) = match (judged, wants.settings) {
            (Some(p), Some((base, least))) => {
                // A limit may go down to the lowest accepted look.
                let want = if ask.limited { least } else { base };
                match compress::lossy(&doc, p, want, wants.text)? {
                    Made::Smaller(n, _) => (SizeReason::Shrinks, size_of(&n)),
                    Made::Kept(r) => (r, exact),
                }
            }
            (Some(_), None) => (SizeReason::Lossless, exact),
            (None, _) if roles.details.contains(id) => (SizeReason::KeptOnPurpose, exact),
            (None, _) => (SizeReason::NotOnPage, exact),
        };
        let pages = uses.get(id).cloned().unwrap_or_default();
        items.push(SizeItem {
            kind,
            name: String::new(),
            bytes: size_of(s),
            shared: pages.len(),
            pages: pages.into_iter().take(PAGES).collect(),
            width: g("Width"),
            height: g("Height"),
            dpi: p.map(|p| p.dpi.round() as u32).filter(|d| *d > 0),
            reason,
            after: (after < size_of(s)).then_some(after),
        });
    }
    parts.sort_by_key(|p| std::cmp::Reverse(size_of(p.2)));
    for (id, kind, s) in parts.into_iter().take(ITEMS).filter(|p| p.2.content.len() >= SMALL) {
        let (name, reason) = match kind {
            SizeKind::Font => {
                let f = &roles.fonts[&id];
                let why = if f.form {
                    SizeReason::FormFont
                } else if f.subset {
                    SizeReason::LettersInUse
                } else if trims {
                    SizeReason::Shrinks
                } else {
                    SizeReason::WholeFont
                };
                (f.name.clone(), why)
            }
            SizeKind::Attachment => (roles.files[&id].clone(), SizeReason::KeptOnPurpose),
            SizeKind::Details => (String::new(), SizeReason::KeptOnPurpose),
            _ => (String::new(), SizeReason::Exact),
        };
        let pages = uses.get(&id).cloned().unwrap_or_default();
        items.push(SizeItem {
            kind,
            name,
            bytes: size_of(s),
            shared: pages.len(),
            pages: pages.into_iter().take(PAGES).collect(),
            width: 0,
            height: 0,
            dpi: None,
            reason,
            after: None,
        });
    }
    items.sort_by_key(|i| std::cmp::Reverse(i.bytes));
    items.truncate(ITEMS);
    let total = source.len() as u64;
    // Everything that is not a stream: lists, dictionaries, and what earlier versions left behind.
    add(SizeKind::Structure, total.saturating_sub(sum));
    let mut shares: Vec<SizeShare> = shares
        .into_iter()
        .map(|(kind, (bytes, count))| SizeShare { kind, bytes, count })
        .collect();
    shares.sort_by_key(|s| std::cmp::Reverse(s.bytes));
    Ok(SizeReport {
        total,
        pages: doc.page_ids().len(),
        shares,
        items,
        repeated,
        losses,
    })
}
