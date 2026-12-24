//! Opening, saving and low-level access.
use crate::geom::PageGeo;
use ff_core::{FfError, Result, Warning};
use lopdf::{Dictionary, Document, LoadOptions, Object, ObjectId, SaveOptions, Stream};
use std::collections::{HashMap, HashSet};

/// Ceiling for any single decompressed stream.
pub const STREAM_LIMIT: usize = 512 << 20;

pub struct Doc {
    pub d: Document,
    pub warnings: Vec<Warning>,
    /// Opened with full rights: unencrypted, owner password, or modification allowed.
    pub may_edit: bool,
    pub was_encrypted: bool,
    /// The cross-reference table had to be rebuilt.
    pub recovered: bool,
    /// Held data in a new packing that few programs know, and was given the usual one.
    pub repacked: bool,
}

pub fn err(e: lopdf::Error) -> FfError {
    match e {
        lopdf::Error::InvalidPassword => FfError::WrongPassword,
        e => FfError::damaged(e.to_string()),
    }
}

pub fn num(o: &Object) -> Option<f64> {
    match o {
        Object::Integer(i) => Some(*i as f64),
        Object::Real(_) => o.as_float_f64().ok(),
        _ => None,
    }
}
pub fn rect(v: [f64; 4]) -> Object {
    Object::Array(v.iter().map(|x| Object::Real((x * 1000.0).round() / 1000.0)).collect())
}
/// Calls `f` on every reference held by an object.
fn references(o: &mut Object, f: &mut dyn FnMut(&mut Object, ObjectId)) {
    let mut todo = vec![o];
    while let Some(o) = todo.pop() {
        match o {
            Object::Reference(r) => {
                let r = *r;
                f(o, r);
            }
            Object::Array(a) => todo.extend(a),
            Object::Dictionary(d) => todo.extend(d.iter_mut().map(|e| e.1)),
            Object::Stream(s) => todo.extend(s.dict.iter_mut().map(|e| e.1)),
            _ => {}
        }
    }
}
/// A reference to an object that is not there reads as nothing. Left in place it would come to mean whatever is
/// written under its number next, so it is replaced by what it reads as.
fn drop_missing(d: &mut Document) {
    let there: HashSet<ObjectId> = d.objects.keys().copied().collect();
    let mut drop = |o: &mut Object, r: ObjectId| {
        if !there.contains(&r) {
            *o = Object::Null;
        }
    };
    for o in d.objects.values_mut() {
        references(o, &mut drop);
    }
    for (_, o) in d.trailer.iter_mut() {
        references(o, &mut drop);
    }
}
/// Keeps new objects away from numbers that are referred to, for a file that is extended without rewriting it.
pub(crate) fn reserve_named(d: &mut Document) {
    let mut most = d.max_id;
    let mut see = |_: &mut Object, r: ObjectId| most = most.max(r.0);
    for o in d.objects.values_mut() {
        references(o, &mut see);
    }
    d.max_id = most;
}
pub fn name(s: &str) -> Object {
    Object::Name(s.as_bytes().to_vec())
}
/// PDF text string: PDFDocEncoding when ASCII, UTF-16BE otherwise.
pub fn text(s: &str) -> Object {
    if s.is_ascii() {
        return Object::string_literal(s);
    }
    let mut b = vec![0xFE, 0xFF];
    s.encode_utf16().for_each(|u| b.extend(u.to_be_bytes()));
    Object::String(b, lopdf::StringFormat::Hexadecimal)
}
pub fn read_text(o: &Object) -> Option<String> {
    let b = match o {
        Object::String(b, _) => b,
        Object::Name(b) => return Some(String::from_utf8_lossy(b).into_owned()),
        _ => return None,
    };
    let wide = |be: bool| {
        char::decode_utf16(b[2..].as_chunks::<2>().0.iter().map(|c| {
            if be {
                u16::from_be_bytes([c[0], c[1]])
            } else {
                u16::from_le_bytes([c[0], c[1]])
            }
        }))
        .map(|r| r.unwrap_or('\u{FFFD}'))
        .collect()
    };
    Some(if b.starts_with(&[0xFE, 0xFF]) {
        wide(true)
    } else if b.starts_with(&[0xFF, 0xFE]) {
        wide(false)
    } else if b.starts_with(&[0xEF, 0xBB, 0xBF]) {
        String::from_utf8_lossy(&b[3..]).into_owned()
    } else {
        b.iter()
            .map(|&c| match c {
                0x80 => '•',
                0x84 => '—',
                0x85 => '–',
                0x8D => '“',
                0x8E => '”',
                0x8F => '‘',
                0x90 => '’',
                0x92 => '™',
                0xA0 => '€',
                c => c as char,
            })
            .collect()
    })
}

impl Doc {
    pub fn open(bytes: &[u8], password: Option<&str>) -> Result<Self> {
        if !bytes.windows(5).take(1024).any(|w| w == b"%PDF-") {
            return Err(FfError::unsupported("not a PDF"));
        }
        let opts = LoadOptions {
            password: password.map(str::to_owned),
            max_decompressed_size: Some(STREAM_LIMIT),
            ..Default::default()
        };
        let mut d = match Document::load_mem_with_options(bytes, opts) {
            Ok(d) => d,
            Err(lopdf::Error::InvalidPassword | lopdf::Error::Decryption(_)) => {
                return Err(if password.is_some_and(|p| !p.is_empty()) {
                    FfError::WrongPassword
                } else {
                    FfError::PasswordRequired
                })
            }
            Err(e) => return Err(err(e)),
        };
        if d.is_encrypted() {
            return Err(if password.is_some_and(|p| !p.is_empty()) {
                FfError::WrongPassword
            } else {
                FfError::PasswordRequired
            });
        }
        let was_encrypted = d.encryption_state.is_some();
        let may_edit = match &d.encryption_state {
            None => true,
            Some(s) => {
                s.permissions().contains(lopdf::Permissions::MODIFIABLE)
                    || crate::protect::is_owner(bytes, password.unwrap_or(""))
            }
        };
        let recovered = d.xref_recovery.is_some();
        drop_missing(&mut d);
        let mut doc = Self {
            d,
            warnings: vec![],
            may_edit,
            was_encrypted,
            recovered,
            repacked: false,
        };
        if doc.d.catalog().is_err() {
            return Err(FfError::damaged("the document catalogue is missing"));
        }
        doc.repack();
        doc.normalise()?;
        Ok(doc)
    }

    pub fn blank() -> Self {
        let mut d = Document::with_version("1.7");
        let pages = d.add_object(Dictionary::from_iter([
            ("Type", name("Pages")),
            ("Kids", Object::Array(vec![])),
            ("Count", 0.into()),
        ]));
        let cat = d.add_object(Dictionary::from_iter([
            ("Type", name("Catalog")),
            ("Pages", pages.into()),
        ]));
        d.trailer.set("Root", cat);
        Self {
            d,
            warnings: vec![],
            may_edit: true,
            was_encrypted: false,
            recovered: false,
            repacked: false,
        }
    }

    pub fn warn(&mut self, code: &str, detail: impl Into<String>) {
        if !self.warnings.iter().any(|w| w.code == code) {
            self.warnings.push(Warning::new(code, detail));
        }
    }

    pub fn get<'a>(&'a self, o: &'a Object) -> &'a Object {
        self.d.dereference(o).map(|r| r.1).unwrap_or(&Object::Null)
    }
    pub fn key<'a>(&'a self, d: &'a Dictionary, k: &str) -> Option<&'a Object> {
        d.get(k.as_bytes()).ok().map(|o| self.get(o)).filter(|o| !o.is_null())
    }
    pub fn sub<'a>(&'a self, d: &'a Dictionary, k: &str) -> Option<&'a Dictionary> {
        match self.key(d, k)? {
            Object::Dictionary(d) => Some(d),
            Object::Stream(s) => Some(&s.dict),
            _ => None,
        }
    }
    pub fn dict(&self, id: ObjectId) -> Result<&Dictionary> {
        self.d.get_dictionary(id).map_err(err)
    }
    pub fn dict_mut(&mut self, id: ObjectId) -> Result<&mut Dictionary> {
        self.d.get_dictionary_mut(id).map_err(err)
    }
    pub fn catalog(&self) -> Result<&Dictionary> {
        self.d.catalog().map_err(err)
    }
    pub fn numbers(&self, o: &Object) -> Vec<f64> {
        self.get(o)
            .as_array()
            .map(|a| a.iter().filter_map(|x| num(self.get(x))).collect())
            .unwrap_or_default()
    }
    pub fn rect_of(&self, d: &Dictionary, k: &str) -> Option<[f64; 4]> {
        let v = self.numbers(self.key(d, k)?);
        let v: [f64; 4] = v.try_into().ok()?;
        Some([v[0].min(v[2]), v[1].min(v[3]), v[0].max(v[2]), v[1].max(v[3])])
    }

    pub fn page_ids(&self) -> Vec<ObjectId> {
        let get = || {
            Some(
                self.sub(self.catalog().ok()?, "Pages")?
                    .get(b"Kids")
                    .ok()?
                    .as_array()
                    .ok()?
                    .iter()
                    .filter_map(|o| o.as_reference().ok())
                    .collect(),
            )
        };
        get().unwrap_or_default()
    }
    pub fn page(&self, i: usize) -> Result<ObjectId> {
        self.page_ids()
            .get(i)
            .copied()
            .ok_or_else(|| FfError::invalid(format!("page {} does not exist", i + 1)))
    }

    /// Flattens the page tree and copies inherited attributes onto each page, so later code sees one shape.
    /// Brotli came to the format late; the page renderer and most readers show nothing for it.
    fn repack(&mut self) {
        for o in self.d.objects.values_mut() {
            let Object::Stream(s) = o else { continue };
            let new = s.filters().is_ok_and(|f| f.contains(&&b"BrotliDecode"[..]));
            if !new {
                continue;
            }
            // Further packings, such as a photograph's own, are beyond this and stay as they are.
            if let Ok(plain) = s.decompressed_content_with_limit(STREAM_LIMIT) {
                s.dict.remove(b"DecodeParms");
                s.dict.remove(b"Filter");
                s.set_content(plain);
                let _ = s.compress();
                self.repacked = true;
            }
        }
    }
    fn normalise(&mut self) -> Result<()> {
        let root = self
            .catalog()?
            .get(b"Pages")
            .and_then(Object::as_reference)
            .map_err(err)?;
        let mut out: Vec<(ObjectId, Dictionary)> = Vec::new();
        let mut seen = HashSet::new();
        let mut stack = vec![(root, Dictionary::new())];
        while let Some((id, inherited)) = stack.pop() {
            if !seen.insert(id) {
                self.warn("page-tree-cycle", "a repeated page reference was skipped");
                continue;
            }
            let Ok(node) = self.d.get_dictionary(id) else {
                self.warn("missing-pages", "a page object could not be read");
                continue;
            };
            let mut inh = inherited;
            for k in ["Resources", "MediaBox", "CropBox", "Rotate"] {
                if let Ok(v) = node.get(k.as_bytes()) {
                    inh.set(k, v.clone());
                }
            }
            match node.get(b"Kids").map(|k| self.get(k)) {
                Ok(Object::Array(kids)) => {
                    let lost = kids.iter().any(Object::is_null);
                    stack.extend(
                        kids.iter()
                            .rev()
                            .filter_map(|k| k.as_reference().ok())
                            .map(|k| (k, inh.clone())),
                    );
                    if lost {
                        self.warn("missing-pages", "a page object could not be read");
                    }
                }
                _ => out.push((id, inh)),
            }
            if seen.len() > 2_000_000 {
                return Err(FfError::damaged("the page tree is too large"));
            }
        }
        for (id, inh) in &out {
            // An object that was cut off half way can be read as something a page can't show.
            let odd = self
                .dict(*id)?
                .get(b"Contents")
                .is_ok_and(|c| !matches!(self.get(c), Object::Stream(_) | Object::Array(_) | Object::Null));
            let p = self.d.get_dictionary_mut(*id).map_err(err)?;
            if odd {
                p.set("Contents", Object::Null);
            }
            for (k, v) in inh.iter() {
                p.set(k.clone(), v.clone());
            }
            if !p.has(b"MediaBox") {
                p.set("MediaBox", rect([0.0, 0.0, 612.0, 792.0]));
            }
            p.set("Type", name("Page"));
        }
        self.set_pages(&out.into_iter().map(|p| p.0).collect::<Vec<_>>())
    }

    pub fn set_pages(&mut self, ids: &[ObjectId]) -> Result<()> {
        let root = self
            .catalog()?
            .get(b"Pages")
            .and_then(Object::as_reference)
            .map_err(err)?;
        for id in ids {
            self.dict_mut(*id)?.set("Parent", root);
        }
        let n = self.dict_mut(root)?;
        *n = Dictionary::from_iter([
            ("Type", name("Pages")),
            ("Count", (ids.len() as i64).into()),
            ("Kids", Object::Array(ids.iter().map(|&i| i.into()).collect())),
        ]);
        Ok(())
    }

    pub fn geo(&self, page: ObjectId) -> Result<PageGeo> {
        let p = self.dict(page)?;
        let media = self
            .rect_of(p, "MediaBox")
            .filter(|r| r[2] - r[0] > 0.0 && r[3] - r[1] > 0.0)
            .unwrap_or([0.0, 0.0, 612.0, 792.0]);
        let crop = self
            .rect_of(p, "CropBox")
            .map(|c| {
                [
                    c[0].max(media[0]),
                    c[1].max(media[1]),
                    c[2].min(media[2]),
                    c[3].min(media[3]),
                ]
            })
            .filter(|r| r[2] - r[0] > 0.0 && r[3] - r[1] > 0.0)
            .unwrap_or(media);
        let rotation = self.key(p, "Rotate").and_then(num).unwrap_or(0.0) as i32;
        let unit = self
            .key(p, "UserUnit")
            .and_then(num)
            .filter(|u| *u > 0.0)
            .unwrap_or(1.0);
        Ok(PageGeo {
            crop,
            rotation: rotation.rem_euclid(360) / 90 * 90,
            unit,
        })
    }

    pub fn stream_data(&self, s: &Stream) -> Result<Vec<u8>> {
        s.get_plain_content_with_limit(STREAM_LIMIT).map_err(err)
    }
    pub fn page_content(&self, page: ObjectId) -> Result<Vec<u8>> {
        let mut out = Vec::new();
        for id in self.d.get_page_contents(page) {
            if let Ok(Object::Stream(s)) = self.d.get_object(id) {
                out.extend(self.stream_data(s)?);
                out.push(b'\n');
            }
            if out.len() > STREAM_LIMIT {
                return Err(FfError::damaged("the page content is too large"));
            }
        }
        Ok(out)
    }
    pub fn resources(&self, page: ObjectId) -> Dictionary {
        self.dict(page)
            .ok()
            .and_then(|p| self.sub(p, "Resources"))
            .cloned()
            .unwrap_or_default()
    }
    pub fn add_stream(&mut self, dict: Dictionary, data: Vec<u8>) -> ObjectId {
        let mut s = Stream::new(dict, data);
        if !s.dict.has(b"Filter") {
            let _ = s.compress();
        }
        self.d.add_object(s)
    }
    /// Replaces a page's content without touching streams other pages may share.
    pub fn set_page_content(&mut self, page: ObjectId, data: Vec<u8>) -> Result<()> {
        let id = self.add_stream(Dictionary::new(), data);
        self.dict_mut(page)?.set("Contents", id);
        Ok(())
    }
    /// Adds to a resource category of one page, returning the unused name chosen.
    pub fn add_resource(&mut self, page: ObjectId, category: &str, prefix: &str, value: Object) -> Result<String> {
        let mut res = self.resources(page);
        let mut cat = self.sub(&res, category).cloned().unwrap_or_default();
        let n = add_named(&mut cat, prefix, value);
        res.set(category, cat);
        self.dict_mut(page)?.set("Resources", res);
        Ok(n)
    }

    /// Appends drawing commands in upright page coordinates, isolated from the existing graphics state.
    pub fn draw(&mut self, page: ObjectId, commands: &str, behind: bool) -> Result<()> {
        let m = self.geo(page)?.from_upright();
        let old = self.page_content(page)?;
        let new = format!("q\n{} cm\n{commands}\nQ\n", m.ops());
        let mut data = Vec::with_capacity(old.len() + new.len() + 8);
        if behind {
            data.extend(new.as_bytes());
        }
        data.extend(b"q\n");
        data.extend(&old);
        // Unbalanced saves in the original must not leak into the addition.
        let depth = save_depth(&old);
        (0..depth).for_each(|_| data.extend(b"\nQ"));
        data.extend(b"\nQ\n");
        if !behind {
            data.extend(new.as_bytes());
        }
        self.set_page_content(page, data)
    }

    pub fn single(&self, page: usize) -> Result<Doc> {
        self.some(&[page])
    }
    /// A document of its own holding a few pages and only what they need, with the same object numbers.
    pub fn some(&self, pages: &[usize]) -> Result<Doc> {
        let ids: Vec<ObjectId> = pages.iter().map(|p| self.page(*p)).collect::<Result<_>>()?;
        let mut out = Doc::blank();
        out.may_edit = self.may_edit;
        let mut cat = self.catalog()?.clone();
        for k in [
            "Pages",
            "Names",
            "Dests",
            "Outlines",
            "StructTreeRoot",
            "OpenAction",
            "AA",
            "Metadata",
            "Threads",
            "PageLabels",
            "MarkInfo",
        ] {
            cat.remove(k.as_bytes());
        }
        // Fields on other pages would bring those pages along.
        if let Some(mut f) = self.sub(&cat, "AcroForm").cloned() {
            f.set("Fields", Object::Array(vec![]));
            f.remove(b"XFA");
            cat.set("AcroForm", f);
        }
        let mut todo = ids.clone();
        let refs = |o: &Object, todo: &mut Vec<ObjectId>| {
            let mut v = vec![o];
            while let Some(o) = v.pop() {
                match o {
                    Object::Reference(r) => todo.push(*r),
                    Object::Array(a) => v.extend(a),
                    Object::Dictionary(d) => v.extend(d.iter().filter(|e| e.0 != b"Parent").map(|e| e.1)),
                    Object::Stream(s) => v.extend(s.dict.iter().map(|e| e.1)),
                    _ => {}
                }
            }
        };
        refs(&Object::Dictionary(cat.clone()), &mut todo);
        out.d.objects.clear();
        out.d.max_id = self.d.max_id;
        while let Some(r) = todo.pop() {
            let Some(o) = self.d.objects.get(&r).filter(|_| !out.d.objects.contains_key(&r)) else {
                continue;
            };
            let kind = o.as_dict().ok().and_then(|d| d.get(b"Type").ok()?.as_name().ok());
            if !ids.contains(&r) && matches!(kind, Some(b"Page" | b"Pages" | b"StructElem")) {
                continue;
            }
            refs(o, &mut todo);
            out.d.objects.insert(r, o.clone());
        }
        let root = out.d.add_object(Dictionary::new());
        cat.set("Pages", root);
        let cat = out.d.add_object(cat);
        out.d.trailer.set("Root", cat);
        out.set_pages(&ids)?;
        Ok(out)
    }
    /// A working copy, for a change that may be thrown away.
    pub fn copy(&self) -> Doc {
        Doc {
            d: self.d.clone(),
            warnings: vec![],
            may_edit: self.may_edit,
            was_encrypted: self.was_encrypted,
            recovered: self.recovered,
            repacked: self.repacked,
        }
    }

    /// Serialises a compact copy with unreachable objects and earlier revisions removed.
    pub fn save(&mut self) -> Result<Vec<u8>> {
        self.write(6)
    }
    /// The same document with less effort spent on its size, for pictures of it.
    pub fn save_quickly(&mut self) -> Result<Vec<u8>> {
        self.write(1)
    }
    fn write(&mut self, level: u32) -> Result<Vec<u8>> {
        self.d.prune_objects();
        self.d.trailer.remove(b"Prev");
        self.d.trailer.remove(b"XRefStm");
        self.d.encryption_state = None;
        if self.d.version.as_str() < "1.5" {
            self.d.version = "1.5".into();
        }
        let mut out = Vec::new();
        self.d
            .save_with_options(
                &mut out,
                SaveOptions::builder()
                    .use_object_streams(true)
                    .use_xref_streams(true)
                    .compression_level(level)
                    .build(),
            )
            .map_err(|_| FfError::damaged("the document could not be written"))?;
        Ok(out)
    }

    /// Copies all objects of `other` into this file, returning its page ids here.
    pub fn absorb(&mut self, mut other: Doc) -> Result<Vec<ObjectId>> {
        let old = other.page_ids();
        let places: Vec<_> = crate::outline::places(&other)
            .into_iter()
            .filter_map(|(k, o)| {
                let at = o.as_array().ok()?.first()?.as_reference().ok()?;
                Some((k, old.iter().position(|p| *p == at)?, o))
            })
            .collect();
        crate::outline::inline_destinations(&mut other)?;
        crate::forms::prepare_merge(self, &mut other)?;
        other.d.renumber_objects_with(self.d.max_id + 1);
        let ids = other.page_ids();
        let form = other.catalog().ok().and_then(|c| c.get(b"AcroForm").ok().cloned());
        self.d.max_id = other.d.max_id;
        self.d.objects.extend(std::mem::take(&mut other.d.objects));
        if self.d.version < other.d.version {
            self.d.version = other.d.version.clone();
        }
        for w in other.warnings {
            self.warn(&w.code, w.detail);
        }
        if let Some(f) = form {
            crate::forms::merge_form(self, f)?;
        }
        for id in &ids {
            self.dict_mut(*id)?.remove(b"StructParents");
        }
        if !places.is_empty() {
            let mut all = crate::outline::places(self);
            let mut used: HashSet<Vec<u8>> = all.iter().map(|p| p.0.clone()).collect();
            for (mut k, page, mut o) in places {
                // The same name in both files goes to the first one.
                let base = k.clone();
                let mut n = 2;
                while !used.insert(k.clone()) {
                    k = [base.as_slice(), format!("_{n}").as_bytes()].concat();
                    n += 1;
                }
                if let Object::Array(a) = &mut o {
                    a[0] = ids[page].into();
                }
                all.push((k, o));
            }
            crate::outline::set_places(self, all)?;
        }
        Ok(ids)
    }

    /// Copies a page object so each use can be edited on its own.
    pub fn clone_page(&mut self, id: ObjectId) -> Result<ObjectId> {
        let mut p = self.dict(id)?.clone();
        let annots: Vec<Object> = self
            .key(&p, "Annots")
            .and_then(|a| a.as_array().ok())
            .cloned()
            .unwrap_or_default();
        let new = self.d.new_object_id();
        let mut copies = Vec::new();
        for a in annots {
            let Object::Dictionary(mut d) = self.get(&a).clone() else {
                continue;
            };
            // A second widget for the same field would silently share its value; only the look is copied.
            if d.get(b"Subtype").and_then(Object::as_name).ok() == Some(b"Widget") {
                self.warn("fields-not-duplicated", "form fields stay on the original page only");
                continue;
            }
            d.set("P", new);
            d.remove(b"Popup");
            copies.push(self.d.add_object(d).into());
        }
        p.set("Annots", Object::Array(copies));
        p.remove(b"StructParents");
        self.d.objects.insert(new, Object::Dictionary(p));
        Ok(new)
    }

    pub fn catalog_mut(&mut self) -> Result<&mut Dictionary> {
        self.d.catalog_mut().map_err(err)
    }
    pub fn info_mut(&mut self) -> Result<&mut Dictionary> {
        let id = match self.d.trailer.get(b"Info").and_then(Object::as_reference) {
            Ok(id) if self.d.get_dictionary(id).is_ok() => id,
            _ => {
                let old = self
                    .d
                    .trailer
                    .get(b"Info")
                    .and_then(Object::as_dict)
                    .cloned()
                    .unwrap_or_default();
                let id = self.d.add_object(old);
                self.d.trailer.set("Info", id);
                id
            }
        };
        self.dict_mut(id)
    }
    pub fn info(&self) -> Option<&Dictionary> {
        self.sub(&self.d.trailer, "Info")
    }

    /// Drops structure that no longer matches after pages change.
    pub fn drop_tags(&mut self) -> Result<()> {
        let id = self.root_id()?;
        let c = self.dict_mut(id)?;
        if c.remove(b"StructTreeRoot").is_some() {
            c.remove(b"MarkInfo");
            self.warn("tags-removed", "accessibility tags no longer matched the pages");
        }
        Ok(())
    }
    pub fn root_id(&self) -> Result<ObjectId> {
        self.d.trailer.get(b"Root").and_then(Object::as_reference).map_err(err)
    }

    /// Object ids used by exactly the pages given, mapped to how many pages use them.
    pub fn usage(&self, f: impl Fn(ObjectId) -> Vec<ObjectId>) -> HashMap<ObjectId, usize> {
        let mut m = HashMap::new();
        for p in self.page_ids() {
            for id in f(p).into_iter().collect::<HashSet<_>>() {
                *m.entry(id).or_insert(0) += 1;
            }
        }
        m
    }
}

pub fn add_named(cat: &mut Dictionary, prefix: &str, value: Object) -> String {
    let n = (0..)
        .map(|i| format!("{prefix}{i}"))
        .find(|n| !cat.has(n.as_bytes()))
        .unwrap_or_default();
    cat.set(n.as_bytes(), value);
    n
}

fn save_depth(content: &[u8]) -> usize {
    let Ok(c) = lopdf::content::Content::decode(content) else {
        return 0;
    };
    c.operations.iter().fold(0usize, |d, o| match o.operator.as_str() {
        "q" => d + 1,
        "Q" => d.saturating_sub(1),
        _ => d,
    })
}
