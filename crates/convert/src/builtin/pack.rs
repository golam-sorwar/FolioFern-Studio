//! Reading the parts of a document package within fixed bounds.
use ff_core::{FfError, Result};
use roxmltree::{Document, Node, ParsingOptions};
use std::{
    collections::HashMap,
    io::{Cursor, Read},
};

/// Largest single part, and the most that is read from one package.
const PART: u64 = 128 << 20;
const TOTAL: u64 = 1 << 30;
/// Deepest nesting of elements. Real documents stay below 60.
const DEPTH: usize = 200;

pub struct Pack<'a> {
    z: zip::ZipArchive<Cursor<&'a [u8]>>,
    names: HashMap<String, usize>,
    left: u64,
}
#[derive(Debug, Clone, Default)]
pub struct Rel {
    /// Last word of the relationship's type, such as `image`.
    pub kind: String,
    /// A part of the package, or an address when it is outside.
    pub target: String,
    pub outside: bool,
}
pub type Rels = HashMap<String, Rel>;

impl<'a> Pack<'a> {
    pub fn open(b: &'a [u8]) -> Result<Self> {
        let bad = |_| FfError::damaged("the document package is damaged");
        let z = zip::ZipArchive::new(Cursor::new(b)).map_err(bad)?;
        if z.len() > 50_000 {
            return Err(FfError::damaged("the document package has too many parts"));
        }
        let names = z
            .file_names()
            .enumerate()
            .filter_map(|(i, n)| Some((n.ok()?.to_string().replace('\\', "/").to_lowercase(), i)))
            .collect();
        Ok(Self { z, names, left: TOTAL })
    }
    pub fn names(&self) -> Vec<String> {
        let mut v: Vec<String> = self.names.keys().cloned().collect();
        v.sort();
        v
    }
    pub fn bytes(&mut self, name: &str) -> Option<Vec<u8>> {
        let i = *self.names.get(&name.trim_start_matches('/').to_lowercase())?;
        let mut v = vec![];
        let most = PART.min(self.left);
        self.z.by_index(i).ok()?.take(most).read_to_end(&mut v).ok()?;
        self.left = self.left.saturating_sub(v.len() as u64);
        ((v.len() as u64) < most).then_some(v)
    }
    /// Whether parts may be read a second time without using up what the document itself needs.
    pub fn roomy(&self) -> bool {
        self.left > TOTAL / 2
    }
    pub fn text(&mut self, name: &str) -> Option<String> {
        self.bytes(name).map(|b| decoded(&b))
    }
    /// Where the relationships of a part lead.
    pub fn rels(&mut self, part: &str) -> Rels {
        let (dir, file) = part.rsplit_once('/').unwrap_or(("", part));
        let at = format!("{dir}{}_rels/{file}.rels", if dir.is_empty() { "" } else { "/" });
        let Some(s) = self.text(&at) else {
            return Rels::new();
        };
        let Ok(x) = tree(&s) else { return Rels::new() };
        x.root_element()
            .kids("Relationship")
            .take(100_000)
            .filter_map(|r| {
                let target = r.at("Target")?;
                let outside = r.at("TargetMode") == Some("External");
                Some((
                    r.at("Id")?.to_owned(),
                    Rel {
                        kind: r.at("Type")?.rsplit('/').next().unwrap_or("").to_owned(),
                        target: if outside { target.to_owned() } else { join(dir, target) },
                        outside,
                    },
                ))
            })
            .collect()
    }
}
/// A path inside the package, seen from a folder in it.
fn join(dir: &str, to: &str) -> String {
    let to = to.split('#').next().unwrap_or("");
    let mut v: Vec<&str> = if to.starts_with('/') {
        vec![]
    } else {
        dir.split('/').collect()
    };
    for p in to.split('/') {
        match p {
            "" | "." => {}
            ".." => {
                v.pop();
            }
            p => v.push(p),
        }
    }
    v.retain(|p| !p.is_empty());
    v.join("/")
}
/// Text of a part, whichever Unicode form it is stored in.
pub fn decoded(b: &[u8]) -> String {
    let wide = |b: &[u8], f: fn([u8; 2]) -> u16| {
        let v: Vec<u16> = b.as_chunks::<2>().0.iter().map(|c| f(*c)).collect();
        let s = String::from_utf16_lossy(&v);
        // The declaration would contradict the text it now stands in.
        match (s.starts_with("<?xml"), s.find("?>")) {
            (true, Some(i)) => s[i + 2..].to_owned(),
            _ => s,
        }
    };
    match b {
        [0xFF, 0xFE, r @ ..] => wide(r, u16::from_le_bytes),
        [0xFE, 0xFF, r @ ..] => wide(r, u16::from_be_bytes),
        [0xEF, 0xBB, 0xBF, r @ ..] => String::from_utf8_lossy(r).into_owned(),
        _ => String::from_utf8_lossy(b).into_owned(),
    }
}
/// Reads XML. Declared entities are refused, and so is absurd nesting.
pub fn tree(s: &str) -> Result<Document<'_>> {
    let bad = |_| FfError::damaged("a part of the document is not well formed");
    let o = ParsingOptions {
        nodes_limit: 12_000_000,
        ..Default::default()
    };
    let d = Document::parse_with_options(s, o).map_err(bad)?;
    let (mut n, mut depth) = (d.root(), 0);
    'walk: loop {
        if let Some(c) = n.first_child() {
            n = c;
            depth += 1;
            if depth > DEPTH {
                return Err(FfError::damaged("the document is nested too deeply"));
            }
            continue;
        }
        loop {
            if let Some(s) = n.next_sibling() {
                n = s;
                continue 'walk;
            }
            match n.parent() {
                Some(p) if p != d.root() => {
                    n = p;
                    depth -= 1;
                }
                _ => break 'walk,
            }
        }
    }
    Ok(d)
}

pub type El<'a, 'i> = Node<'a, 'i>;
/// Short ways through a tree. Names are compared without their namespace, because the same words are used in two.
pub trait Step<'a, 'i: 'a>: Sized {
    fn is(&self, name: &str) -> bool;
    fn kids(self, name: &'static str) -> impl Iterator<Item = El<'a, 'i>>;
    fn kid(self, name: &str) -> Option<El<'a, 'i>>;
    /// Follows a path of names separated by slashes.
    fn path(self, names: &str) -> Option<El<'a, 'i>>;
    fn at(self, name: &str) -> Option<&'a str>;
    /// An attribute that names a relationship.
    fn rel(self, name: &str) -> Option<&'a str>;
    fn number(self, name: &str) -> Option<f64>;
    fn whole(self, name: &str) -> Option<i64>;
    /// A switch element or attribute value: present means on.
    fn flag(self, name: &str) -> Option<bool>;
    fn words(self) -> String;
}
pub fn on(v: &str) -> bool {
    !matches!(v, "0" | "false" | "off" | "none")
}
impl<'a, 'i: 'a> Step<'a, 'i> for El<'a, 'i> {
    fn is(&self, name: &str) -> bool {
        self.is_element() && self.tag_name().name() == name
    }
    fn kids(self, name: &'static str) -> impl Iterator<Item = El<'a, 'i>> {
        self.children().filter(move |c| c.is(name))
    }
    fn kid(self, name: &str) -> Option<El<'a, 'i>> {
        self.children().find(|c| c.is(name))
    }
    fn path(self, names: &str) -> Option<El<'a, 'i>> {
        names.split('/').try_fold(self, |n, k| n.kid(k))
    }
    fn at(self, name: &str) -> Option<&'a str> {
        self.attributes().find(|a| a.name() == name).map(|a| a.value())
    }
    fn rel(self, name: &str) -> Option<&'a str> {
        self.attributes()
            .find(|a| a.name() == name && a.namespace().is_some_and(|n| n.ends_with("relationships")))
            .map(|a| a.value())
    }
    fn number(self, name: &str) -> Option<f64> {
        let v = self.at(name)?.trim();
        v.parse::<f64>().ok().filter(|v| v.is_finite() && v.abs() < 1e12)
    }
    fn whole(self, name: &str) -> Option<i64> {
        self.number(name).map(|v| v as i64)
    }
    fn flag(self, name: &str) -> Option<bool> {
        self.kid(name).map(|k| k.at("val").is_none_or(on))
    }
    fn words(self) -> String {
        self.descendants()
            .filter(|d| d.is_text())
            .filter_map(|d| d.text())
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn parts_are_found_from_where_they_are_named() {
        assert_eq!(join("ppt/slides", "../media/a.png"), "ppt/media/a.png");
        assert_eq!(join("word", "/word/media/b.png"), "word/media/b.png");
        assert_eq!(join("", "../../x"), "x");
    }
    #[test]
    fn absurd_nesting_and_entities_are_refused() {
        let deep = "<a>".repeat(5000) + &"</a>".repeat(5000);
        assert!(tree(&deep).is_err());
        assert!(tree("<!DOCTYPE a [<!ENTITY b \"c\">]><a>&b;</a>").is_err());
        assert!(tree("<a><b/><b><c/></b></a>").is_ok());
        assert_eq!(decoded(&[0xFF, 0xFE, b'<', 0, b'a', 0]), "<a");
    }
}
