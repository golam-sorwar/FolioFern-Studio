//! What was added to a signed document afterwards, found by comparing the signed version with the current one.
use ff_core::Addition;
use lopdf::{Dictionary, Document, Object, ObjectId};
use std::collections::{BTreeSet, HashSet};

const DEPTH: usize = 200;

struct Compare<'a> {
    a: &'a Document,
    b: &'a Document,
    seen: HashSet<(ObjectId, ObjectId)>,
    found: BTreeSet<Addition>,
}
fn get<'a>(d: &'a Document, o: &'a Object) -> &'a Object {
    d.dereference(o).map_or(o, |x| x.1)
}
fn key<'a>(d: &'a Document, x: &'a Dictionary, k: &[u8]) -> Option<&'a Object> {
    x.get(k).ok().map(|o| get(d, o)).filter(|o| !matches!(o, Object::Null))
}
fn dict<'a>(d: &'a Document, o: &'a Object) -> Option<&'a Dictionary> {
    match get(d, o) {
        Object::Dictionary(x) => Some(x),
        Object::Stream(s) => Some(&s.dict),
        _ => None,
    }
}
fn is(d: &Document, x: &Dictionary, k: &[u8], v: &[u8]) -> bool {
    key(d, x, k).is_some_and(|o| o.as_name().is_ok_and(|n| n == v))
}
/// Compared on their own, because filling in and signing change them.
fn apart(d: &Document, x: &Dictionary) -> bool {
    is(d, x, b"Type", b"Page")
        || is(d, x, b"Type", b"Pages")
        || is(d, x, b"Type", b"Annot")
        || is(d, x, b"Type", b"Sig")
        || is(d, x, b"Subtype", b"Widget")
        || x.has(b"FT")
}

impl Compare<'_> {
    fn same(&mut self, x: &Object, y: &Object, depth: usize) -> bool {
        if depth > DEPTH {
            return false;
        }
        let ids = x.as_reference().ok().zip(y.as_reference().ok());
        if let Some(p) = ids {
            if !self.seen.insert(p) {
                return true;
            }
        }
        match (get(self.a, x), get(self.b, y)) {
            (Object::Array(p), Object::Array(q)) => {
                p.len() == q.len() && p.iter().zip(q).all(|(x, y)| self.same(x, y, depth + 1))
            }
            (Object::Dictionary(p), Object::Dictionary(q)) => {
                if apart(self.a, p) || apart(self.b, q) {
                    return ids.is_none_or(|(a, b)| a == b);
                }
                self.dicts(p, q, &[], depth)
            }
            (Object::Stream(p), Object::Stream(q)) => {
                p.content == q.content && self.dicts(&p.dict, &q.dict, &[b"Length"], depth)
            }
            (p, q) => p == q,
        }
    }
    fn dicts(&mut self, p: &Dictionary, q: &Dictionary, except: &[&[u8]], depth: usize) -> bool {
        let skip = |k: &[u8]| except.contains(&k);
        let none = |d: &Document, x: &Dictionary, k: &[u8]| key(d, x, k).is_none();
        let all = p.iter().all(|(k, x)| {
            skip(k)
                || match q.get(k) {
                    Ok(y) => self.same(x, y, depth + 1),
                    _ => none(self.a, p, k),
                }
        });
        all && q.iter().all(|(k, _)| skip(k) || p.has(k) || none(self.b, q, k))
    }
    fn note(&mut self, a: Addition) {
        self.found.insert(a);
    }
    fn signature(&mut self, x: &Dictionary) {
        let value = key(self.b, x, b"V").and_then(|v| v.as_dict().ok());
        let stamp = value
            .is_some_and(|v| is(self.b, v, b"Type", b"DocTimeStamp") || is(self.b, v, b"SubFilter", b"ETSI.RFC3161"));
        self.note(if stamp {
            Addition::TimeStamp
        } else {
            Addition::Signature
        });
    }
    fn kind(&self, d: &Document, x: &Dictionary) -> Vec<u8> {
        let up = |x: &Dictionary| key(d, x, b"FT").and_then(|t| t.as_name().ok()).map(<[u8]>::to_vec);
        up(x)
            .or_else(|| key(d, x, b"Parent").and_then(|p| up(p.as_dict().ok()?)))
            .unwrap_or_default()
    }
    /// A field or its place on a page that was there when the document was signed.
    fn field(&mut self, p: &Dictionary, q: &Dictionary) {
        const OPEN: [&[u8]; 9] = [b"V", b"AP", b"AS", b"M", b"I", b"RV", b"Kids", b"Parent", b"P"];
        if !self.dicts(p, q, &OPEN, 0) {
            return self.note(Addition::Content);
        }
        let mut other = false;
        for k in [&b"V"[..], b"AP", b"AS", b"I", b"RV"] {
            other |= match (p.get(k), q.get(k)) {
                (Ok(x), Ok(y)) => {
                    // A signature that was replaced isn't a new one.
                    x.as_reference().ok() != y.as_reference().ok() && k == b"V" || !self.same(x, y, 0)
                }
                (Err(_), Err(_)) => false,
                _ => true,
            };
        }
        if !other {
            return;
        }
        if self.kind(self.b, q) == b"Sig" {
            if key(self.a, p, b"V").is_some() {
                self.note(Addition::Content);
            } else {
                self.signature(q);
            }
        } else {
            self.note(Addition::Answers);
        }
    }
    fn annotations(&mut self, p: &Dictionary, q: &Dictionary) {
        let list = |d: &Document, x: &Dictionary| -> Vec<Object> {
            key(d, x, b"Annots")
                .and_then(|a| a.as_array().ok())
                .cloned()
                .unwrap_or_default()
        };
        let (old, new) = (list(self.a, p), list(self.b, q));
        for o in &new {
            let Some(y) = dict(self.b, o).cloned() else { continue };
            let sub = key(self.b, &y, b"Subtype")
                .and_then(|s| s.as_name().ok())
                .unwrap_or(b"")
                .to_vec();
            let before = o
                .as_reference()
                .ok()
                .filter(|i| old.iter().any(|x| x.as_reference().ok() == Some(*i)))
                .and_then(|i| self.a.get_dictionary(i).ok())
                .cloned();
            let kept = before.is_none() && o.as_reference().is_err() && old.contains(o);
            match (before, sub.as_slice()) {
                (Some(x), b"Widget") => self.field(&x, &y),
                (Some(x), s) => {
                    if !self.dicts(&x, &y, &[b"P", b"Popup", b"Parent", b"IRT"], 0) {
                        self.note(if s == b"Link" {
                            Addition::Content
                        } else {
                            Addition::Comments
                        });
                    }
                }
                (None, _) if kept => {}
                (None, b"Widget") if self.kind(self.b, &y) == b"Sig" => self.signature(&y),
                (None, b"Widget" | b"Link" | b"Screen" | b"RichMedia" | b"Movie" | b"3D" | b"Sound" | b"") => {
                    self.note(Addition::Content)
                }
                (None, _) => self.note(Addition::Comments),
            }
        }
        for o in &old {
            if new
                .iter()
                .any(|n| n == o || n.as_reference().is_ok() && n.as_reference().ok() == o.as_reference().ok())
            {
                continue;
            }
            let field = dict(self.a, o).is_some_and(|x| is(self.a, x, b"Subtype", b"Widget"));
            self.note(if field { Addition::Content } else { Addition::Comments });
        }
    }
    fn form(&mut self, p: Option<&Dictionary>, q: Option<&Dictionary>) {
        let empty = Dictionary::new();
        let (p, q) = (p.unwrap_or(&empty), q.unwrap_or(&empty));
        const OPEN: [&[u8]; 6] = [b"Fields", b"SigFlags", b"NeedAppearances", b"DR", b"DA", b"Q"];
        if !self.dicts(p, q, &OPEN, 0) {
            self.note(Addition::Content);
        }
        fn fields(d: &Document, f: &Dictionary) -> Vec<(ObjectId, Dictionary)> {
            let refs = |x: &Dictionary, k: &[u8]| -> Vec<ObjectId> {
                key(d, x, k)
                    .and_then(|a| a.as_array().ok())
                    .into_iter()
                    .flatten()
                    .filter_map(|o| o.as_reference().ok())
                    .collect()
            };
            let (mut out, mut todo, mut seen) = (vec![], refs(f, b"Fields"), HashSet::new());
            while let Some(i) = todo.pop() {
                if let (true, Ok(x)) = (seen.insert(i), d.get_dictionary(i)) {
                    todo.extend(refs(x, b"Kids"));
                    out.push((i, x.clone()));
                }
            }
            out
        }
        let (old, new) = (fields(self.a, p), fields(self.b, q));
        for (i, y) in &new {
            match old.iter().find(|o| o.0 == *i) {
                Some((_, x)) => self.field(x, y),
                None if self.kind(self.b, y) == b"Sig" => self.signature(y),
                None => self.note(Addition::Content),
            }
        }
        if old.iter().any(|o| !new.iter().any(|n| n.0 == o.0)) {
            self.note(Addition::Content);
        }
    }
    fn run(&mut self) -> Option<()> {
        let (p, q) = (self.a.catalog().ok()?.clone(), self.b.catalog().ok()?.clone());
        // Compared on their own below, or only describing the file.
        const OPEN: [&[u8]; 8] = [
            b"Pages",
            b"AcroForm",
            b"DSS",
            b"Perms",
            b"Metadata",
            b"Extensions",
            b"Version",
            b"Type",
        ];
        if !self.dicts(&p, &q, &OPEN, 0) {
            self.note(Addition::Content);
        }
        let pair = |k: &[u8]| (p.get(k).ok(), q.get(k).ok());
        match pair(b"DSS") {
            (None, None) => {}
            (Some(x), Some(y)) if self.same(x, y, 0) => {}
            _ => self.note(Addition::Evidence),
        }
        match pair(b"Perms") {
            (None, None) => {}
            (Some(x), Some(y)) if self.same(x, y, 0) => {}
            _ => self.note(Addition::Signature),
        }
        let (fa, fb) = (
            p.get(b"AcroForm").ok().and_then(|o| dict(self.a, o)).cloned(),
            q.get(b"AcroForm").ok().and_then(|o| dict(self.b, o)).cloned(),
        );
        self.form(fa.as_ref(), fb.as_ref());
        let (old, new) = (self.a.get_pages(), self.b.get_pages());
        if old.len() != new.len() {
            self.note(Addition::Content);
        }
        for (i, j) in old.values().zip(new.values()) {
            let (x, y) = (
                self.a.get_dictionary(*i).ok()?.clone(),
                self.b.get_dictionary(*j).ok()?.clone(),
            );
            if i != j || !self.dicts(&x, &y, &[b"Annots", b"Parent", b"Tabs"], 0) {
                self.note(Addition::Content);
            }
            for k in [&b"Resources"[..], b"MediaBox", b"CropBox", b"Rotate"] {
                let up = |d: &Document, x: &Dictionary| -> Option<Object> {
                    let mut x = x.clone();
                    for _ in 0..32 {
                        if let Ok(v) = x.get(k) {
                            return Some(v.clone());
                        }
                        x = key(d, &x, b"Parent")?.as_dict().ok()?.clone();
                    }
                    None
                };
                let equal = match (up(self.a, &x), up(self.b, &y)) {
                    (Some(p), Some(q)) => self.same(&p, &q, 0),
                    (None, None) => true,
                    _ => false,
                };
                if !equal {
                    self.note(Addition::Content);
                }
            }
            self.annotations(&x, &y);
        }
        Some(())
    }
}

/// What was added after the first `end` bytes. None when the signed version can't be read on its own.
pub fn since(source: &[u8], end: usize, now: &Document) -> Option<Vec<Addition>> {
    let then = Document::load_mem(source.get(..end)?).ok()?;
    let mut c = Compare {
        a: &then,
        b: now,
        seen: HashSet::new(),
        found: BTreeSet::new(),
    };
    c.run()?;
    Some(c.found.into_iter().collect())
}
/// Whether a certification at this level allows all of these.
pub fn within(level: u8, found: &[Addition]) -> bool {
    found.iter().all(|a| match a {
        Addition::Evidence | Addition::TimeStamp => true,
        Addition::Signature | Addition::Answers => level >= 2,
        Addition::Comments => level >= 3,
        Addition::Content => false,
    })
}
