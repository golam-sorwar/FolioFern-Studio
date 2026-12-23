//! Sources: local BibTeX and CSL JSON files, citations in the text and the list at the end.
//!
//! Two styles are built in, author and year or numbers. Style files (.csl) are not read.
use crate::text::esc;
use ff_core::MdCitation;
use std::collections::HashMap;

const MOST: usize = 50_000;

#[derive(Debug, Clone, Default, PartialEq)]
pub struct Entry {
    pub key: String,
    /// Family name and the rest.
    pub authors: Vec<(String, String)>,
    pub year: String,
    pub title: String,
    pub container: String,
    pub volume: String,
    pub issue: String,
    pub pages: String,
    pub publisher: String,
    pub address: String,
}
#[derive(Debug, Default)]
pub struct Library {
    entries: HashMap<String, Entry>,
    /// Keys in the order they are cited, and the letter that tells sources of one year apart.
    order: Vec<String>,
    letters: HashMap<String, char>,
    numeric: bool,
}

/// Whether a file name is that of a list of sources.
pub fn is_library(name: &str) -> bool {
    let n = name.to_ascii_lowercase();
    n.ends_with(".bib") || n.ends_with(".bibtex") || n.ends_with(".json")
}
impl Library {
    pub fn read(files: &[(String, Vec<u8>)]) -> Self {
        let mut l = Self::default();
        for (name, b) in files.iter().filter(|f| is_library(&f.0)) {
            let text = String::from_utf8_lossy(b);
            let list = if name.to_ascii_lowercase().ends_with(".json") {
                json(&text)
            } else {
                bibtex(&text)
            };
            for e in list {
                if l.entries.len() < MOST {
                    l.entries.entry(e.key.clone()).or_insert(e);
                }
            }
        }
        l
    }
    pub fn knows(&self, key: &str) -> bool {
        self.entries.contains_key(key)
    }
    /// Tells it everything the document cites, in order.
    pub fn cite(&mut self, keys: impl Iterator<Item = String>, numeric: bool) {
        self.numeric = numeric;
        for k in keys {
            if self.knows(&k) && !self.order.contains(&k) {
                self.order.push(k);
            }
        }
        let mut same: HashMap<(String, String), Vec<&Entry>> = HashMap::new();
        for e in self.order.iter().filter_map(|k| self.entries.get(k)) {
            same.entry((short(e), e.year.clone())).or_default().push(e);
        }
        for mut v in same.into_values().filter(|v| v.len() > 1) {
            v.sort_by(|a, b| a.title.cmp(&b.title));
            for (e, c) in v.iter().zip('a'..='z') {
                self.letters.insert(e.key.clone(), c);
            }
        }
    }
    fn year(&self, e: &Entry) -> String {
        let y = if e.year.is_empty() { "n.d." } else { &e.year };
        self.letters.get(&e.key).map_or(y.to_owned(), |c| format!("{y}{c}"))
    }
    /// A citation as HTML, or nothing when a source is not known.
    pub fn citation(&self, items: &[MdCitation], narrative: bool) -> Option<String> {
        let all: Vec<(&MdCitation, &Entry)> = items
            .iter()
            .map(|i| Some((i, self.entries.get(&i.key)?)))
            .collect::<Option<_>>()?;
        let one = |(i, e): &(&MdCitation, &Entry)| {
            let link = |words: &str| format!("<a href=\"#ref-{}\">{}</a>", esc(&e.key), esc(words));
            let place = self.order.iter().position(|k| *k == e.key).map_or(0, |p| p + 1);
            let what = match (self.numeric, i.bare || narrative) {
                (true, _) => link(&place.to_string()),
                (_, true) => link(&self.year(e)),
                _ => link(&format!("{}, {}", short(e), self.year(e))),
            };
            let before = if i.before.is_empty() {
                String::new()
            } else {
                format!("{} ", esc(&i.before))
            };
            let after = if i.after.is_empty() {
                String::new()
            } else {
                format!(", {}", esc(&i.after))
            };
            format!("{before}{what}{after}")
        };
        let list: Vec<String> = all.iter().map(one).collect();
        let (a, z) = if self.numeric { ("[", "]") } else { ("(", ")") };
        let words = format!("{a}{}{z}", list.join(if self.numeric { ", " } else { "; " }));
        Some(if narrative {
            format!("{} {words}", esc(&short(all.first()?.1)))
        } else {
            words
        })
    }
    /// The cited sources as paragraphs, by name or in the order of their numbers.
    pub fn list(&self) -> Vec<String> {
        let mut all: Vec<&Entry> = self.order.iter().filter_map(|k| self.entries.get(k)).collect();
        if !self.numeric {
            all.sort_by_key(|e| (short(e).to_lowercase(), e.year.clone(), e.title.clone()));
        }
        let line = |(n, e): (usize, &&Entry)| {
            let mut s = String::new();
            if self.numeric {
                s += &format!("[{}] ", n + 1);
            }
            let names: Vec<String> = e
                .authors
                .iter()
                .map(|(f, g)| {
                    if g.is_empty() {
                        f.clone()
                    } else {
                        format!("{f}, {}", initials(g))
                    }
                })
                .collect();
            let names = match names.len() {
                0 => String::new(),
                1 => names[0].clone(),
                n if n > 20 => format!("{}, … {}", names[..19].join(", "), names[n - 1]),
                n => format!("{} & {}", names[..n - 1].join(", "), names[n - 1]),
            };
            let year = self.year(e);
            let stop = |t: &str| if t.ends_with(['.', '?', '!']) { "" } else { "." };
            if names.is_empty() {
                s += &format!("{}{} ({}).", esc(&e.title), stop(&e.title), esc(&year));
            } else {
                s += &format!("{} ({}). {}{}", esc(&names), esc(&year), esc(&e.title), stop(&e.title));
            }
            if !e.container.is_empty() {
                s += &format!(" <em>{}</em>", esc(&e.container));
                if !e.volume.is_empty() {
                    s += &format!(", {}", esc(&e.volume));
                }
                if !e.issue.is_empty() {
                    s += &format!("({})", esc(&e.issue));
                }
                if !e.pages.is_empty() {
                    s += &format!(", {}", esc(&e.pages));
                }
                s.push('.');
            }
            if !e.publisher.is_empty() {
                s += &format!(" {}.", esc(&e.publisher));
            }
            if let Some(a) = super::safe::link(&e.address) {
                s += &format!(" <a href=\"{0}\">{0}</a>", esc(&a));
            }
            format!(
                "<p id=\"ref-{}\" style=\"margin-left:20pt;text-indent:-20pt\">{s}</p>",
                esc(&e.key)
            )
        };
        all.iter().enumerate().map(line).collect()
    }
}
fn short(e: &Entry) -> String {
    match &e.authors[..] {
        [] => e.title.split_whitespace().take(4).collect::<Vec<_>>().join(" "),
        [a] => a.0.clone(),
        [a, b] => format!("{} & {}", a.0, b.0),
        [a, ..] => format!("{} et al.", a.0),
    }
}
fn initials(g: &str) -> String {
    let one = |w: &str| {
        let parts: Vec<String> = w
            .split('-')
            .filter_map(|p| p.chars().next())
            .map(|c| format!("{c}."))
            .collect();
        parts.join("-")
    };
    g.split_whitespace().map(one).collect::<Vec<_>>().join(" ")
}
fn json(s: &str) -> Vec<Entry> {
    let Ok(serde_json::Value::Array(list)) = serde_json::from_str(s) else {
        return vec![];
    };
    let words = |v: &serde_json::Value| match v {
        serde_json::Value::String(s) => s.trim().to_owned(),
        serde_json::Value::Number(n) => n.to_string(),
        _ => String::new(),
    };
    let one = |v: &serde_json::Value| {
        let get = |k: &str| words(&v[k]);
        let doi = get("DOI");
        let authors = v["author"].as_array().into_iter().flatten().map(|a| {
            let whole = words(&a["literal"]);
            if whole.is_empty() {
                (words(&a["family"]), words(&a["given"]))
            } else {
                (whole, String::new())
            }
        });
        let e = Entry {
            key: get("id"),
            authors: authors.filter(|a| !a.0.is_empty()).collect(),
            year: words(&v["issued"]["date-parts"][0][0]),
            title: get("title"),
            container: get("container-title"),
            volume: get("volume"),
            issue: get("issue"),
            pages: get("page").replace('-', "–"),
            publisher: get("publisher"),
            address: if doi.is_empty() {
                get("URL")
            } else {
                format!("https://doi.org/{doi}")
            },
        };
        (!e.key.is_empty() && !e.title.is_empty()).then_some(e)
    };
    list.iter().take(MOST).filter_map(one).collect()
}
fn bibtex(s: &str) -> Vec<Entry> {
    let mut out = vec![];
    let mut names: HashMap<String, String> = HashMap::new();
    let mut rest = s;
    while let Some(i) = rest.find('@') {
        rest = &rest[i + 1..];
        let Some(o) = rest.find(['{', '(']) else { break };
        let kind = rest[..o].trim().to_ascii_lowercase();
        if kind.is_empty() || !kind.chars().all(|c| c.is_ascii_alphabetic()) {
            continue;
        }
        let Some(len) = group(&rest[o..]) else { continue };
        let body = &rest[o + 1..o + len - 1];
        rest = &rest[o + len..];
        if matches!(kind.as_str(), "comment" | "preamble") {
            continue;
        }
        let (key, fields) = if kind == "string" {
            ("", body)
        } else {
            body.split_once(',').unwrap_or((body, ""))
        };
        let f = values(fields, &names);
        if kind == "string" {
            names.extend(f);
            continue;
        }
        let get = |k: &str| f.iter().find(|x| x.0 == k).map(|x| plain(&x.1)).unwrap_or_default();
        let first = |k: &[&str]| k.iter().map(|k| get(k)).find(|v| !v.is_empty()).unwrap_or_default();
        let raw = f
            .iter()
            .find(|x| x.0 == "author")
            .or_else(|| f.iter().find(|x| x.0 == "editor"));
        let authors = raw.map(|a| people(&a.1)).unwrap_or_default();
        let doi = get("doi");
        let year = first(&["year", "date"]);
        let e = Entry {
            key: key.trim().to_owned(),
            authors,
            year: year.split('-').next().unwrap_or("").to_owned(),
            title: get("title"),
            container: first(&["journal", "journaltitle", "booktitle"]),
            volume: get("volume"),
            issue: get("number"),
            pages: get("pages"),
            publisher: first(&["publisher", "institution", "school", "organization"]),
            address: if doi.is_empty() {
                get("url")
            } else {
                format!("https://doi.org/{}", doi.trim_start_matches("https://doi.org/"))
            },
        };
        if !e.key.is_empty() && out.len() < MOST {
            out.push(e);
        }
    }
    out
}
/// Length of a group with its brackets.
fn group(s: &str) -> Option<usize> {
    let mut deep = 0;
    let mut skip = false;
    let round = s.starts_with('(');
    for (i, c) in s.char_indices() {
        if std::mem::take(&mut skip) {
            continue;
        }
        match c {
            '\\' => skip = true,
            '{' => deep += 1,
            '}' => deep -= 1,
            '(' if i == 0 => deep += 1,
            ')' if round && deep == 1 => deep -= 1,
            _ => {}
        }
        if deep == 0 {
            return Some(i + c.len_utf8());
        }
    }
    None
}
fn values(s: &str, names: &HashMap<String, String>) -> Vec<(String, String)> {
    let mut out = vec![];
    let mut rest = s;
    while let Some((k, v)) = rest.split_once('=') {
        let k = k.trim().trim_start_matches(',').trim().to_ascii_lowercase();
        let mut v = v.trim_start();
        let mut value = String::new();
        loop {
            if v.starts_with('{') {
                let Some(n) = group(v) else { return out };
                value += &v[1..n - 1];
                v = &v[n..];
            } else if let Some(q) = v.strip_prefix('"') {
                // Quotes inside braces belong to the words.
                let mut deep = 0;
                let e = q.char_indices().find(|(_, c)| {
                    deep += (*c == '{') as i32 - (*c == '}') as i32;
                    *c == '"' && deep == 0
                });
                let Some((e, _)) = e else { return out };
                value += &q[..e];
                v = &q[e + 1..];
            } else {
                let e = v.find([',', '#']).unwrap_or(v.len());
                let w = v[..e].trim();
                value += names.get(&w.to_ascii_lowercase()).map_or(w, String::as_str);
                v = &v[e..];
            }
            v = v.trim_start();
            match v.strip_prefix('#') {
                Some(n) => v = n.trim_start(),
                None => break,
            }
        }
        out.push((k, value));
        rest = v.strip_prefix(',').unwrap_or(v);
        if out.len() > 200 {
            break;
        }
    }
    out
}
fn people(s: &str) -> Vec<(String, String)> {
    let mut out = vec![];
    for p in s
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .split(" and ")
        .take(200)
    {
        let p = p.trim();
        if p.is_empty() || p == "others" {
            continue;
        }
        // A name in braces is one of an organisation.
        if p.starts_with('{') && group(p) == Some(p.len()) {
            out.push((plain(p), String::new()));
        } else if let Some((f, g)) = p.split_once(',') {
            out.push((plain(f), plain(g)));
        } else {
            let w: Vec<&str> = p.split(' ').collect();
            let from = w
                .iter()
                .position(|w| w.starts_with(char::is_lowercase))
                .filter(|i| *i > 0)
                .unwrap_or(w.len() - 1);
            out.push((plain(&w[from..].join(" ")), plain(&w[..from].join(" "))));
        }
    }
    out
}
/// Words without the marks of TeX, and with their accents.
fn plain(s: &str) -> String {
    let mut out = String::new();
    let mut c = s.chars().peekable();
    while let Some(x) = c.next() {
        match x {
            '{' | '}' => {}
            '~' => out.push('\u{A0}'),
            '\n' | '\r' | '\t' => out.push(' '),
            '-' if c.peek() == Some(&'-') => {
                while c.peek() == Some(&'-') {
                    c.next();
                }
                out.push('–');
            }
            '\\' => {
                let Some(m) = c.next() else { break };
                let mark = match m {
                    '"' => '\u{308}',
                    '\'' => '\u{301}',
                    '`' => '\u{300}',
                    '^' => '\u{302}',
                    '~' => '\u{303}',
                    '=' => '\u{304}',
                    '.' => '\u{307}',
                    'c' if matches!(c.peek(), Some('{' | ' ')) => '\u{327}',
                    'v' if matches!(c.peek(), Some('{' | ' ')) => '\u{30C}',
                    m if m.is_ascii_alphabetic() => {
                        let mut name = m.to_string();
                        while let Some(n) = c.next_if(char::is_ascii_alphabetic) {
                            name.push(n);
                        }
                        c.next_if_eq(&' ');
                        out += match name.as_str() {
                            "ss" => "ß",
                            "ae" => "æ",
                            "AE" => "Æ",
                            "oe" => "œ",
                            "o" => "ø",
                            "O" => "Ø",
                            "aa" => "å",
                            "AA" => "Å",
                            "l" => "ł",
                            "L" => "Ł",
                            _ => "",
                        };
                        continue;
                    }
                    m => {
                        out.push(m);
                        continue;
                    }
                };
                while c.next_if(|c| matches!(c, '{' | ' ')).is_some() {}
                if let Some(l) = c.next() {
                    // A dotless i takes its accent as the ordinary letter does.
                    let l = if l == '\\' { c.next().unwrap_or('i') } else { l };
                    out.push(composed(l, mark));
                    if !composes(l, mark) {
                        out.push(mark);
                    }
                }
            }
            x => out.push(x),
        }
    }
    out.split(' ').filter(|w| !w.is_empty()).collect::<Vec<_>>().join(" ")
}
const PAIRS: &str = "a\u{308}ä o\u{308}ö u\u{308}ü e\u{308}ë i\u{308}ï A\u{308}Ä O\u{308}Ö U\u{308}Ü a\u{301}á e\u{301}é i\u{301}í o\u{301}ó u\u{301}ú E\u{301}É a\u{300}à e\u{300}è o\u{300}ò u\u{300}ù a\u{302}â e\u{302}ê i\u{302}î o\u{302}ô u\u{302}û n\u{303}ñ a\u{303}ã o\u{303}õ c\u{327}ç C\u{327}Ç s\u{30C}š S\u{30C}Š c\u{30C}č C\u{30C}Č z\u{30C}ž Z\u{30C}Ž r\u{30C}ř e\u{30C}ě c\u{301}ć n\u{301}ń s\u{301}ś y\u{301}ý z\u{307}ż";
fn composes(l: char, mark: char) -> bool {
    composed(l, mark) != l
}
fn composed(l: char, mark: char) -> char {
    let find = |p: &str| {
        let v: Vec<char> = p.chars().collect();
        (v.len() == 3 && v[0] == l && v[1] == mark).then(|| v[2])
    };
    PAIRS.split(' ').find_map(find).unwrap_or(l)
}

#[cfg(test)]
mod tests {
    use super::*;

    const BIB: &str = r#"@string{jl = "Journal of Tests"}
@article{one, author = {M{\"u}ller, Anna B. and Jos\'e van Dam}, title={On {Maths} \& more}, journal=jl, volume=3, number="2", pages={10--20}, year=2020, doi={10.1/x}}
@comment{no}
@book{two, author={{The Group}}, title="A \"quoted\" book?", publisher={Press}, date={2019-04-01}}
@misc{three, author={M{\"u}ller, Anna and van Dam, J.}, title={Another}, year={2020}}
@broken{"#;
    #[test]
    fn sources_are_read_and_cited_in_both_styles() {
        let js = br#"[{"id":"four","title":"T","author":[{"family":"Li","given":"Wei"}],"issued":{"date-parts":[[2001,2]]},"URL":"javascript:x"}]"#;
        let mut l = Library::read(&[("a.bib".into(), BIB.into()), ("b.json".into(), js.to_vec())]);
        let cite = |k: &str| MdCitation {
            key: k.into(),
            ..Default::default()
        };
        l.cite(
            ["two", "one", "nobody", "three", "four"].map(str::to_owned).into_iter(),
            false,
        );
        assert_eq!(
            l.citation(&[cite("four")], false).unwrap(),
            "(<a href=\"#ref-four\">Li, 2001</a>)"
        );
        assert!(l
            .citation(&[cite("one")], true)
            .unwrap()
            .starts_with("Müller &amp; van Dam (<a href=\"#ref-one\">2020b</a>"));
        assert!(l.citation(&[cite("nobody")], false).is_none());
        let list = l.list();
        assert_eq!(list.len(), 4);
        assert!(!list.concat().contains("javascript"));
        let one = list.iter().find(|x| x.contains("ref-one")).unwrap();
        assert!(one.contains("Müller, A. B. &amp; van Dam, J. (2020b). On Maths &amp; more. <em>Journal of Tests</em>, 3(2), 10–20. "), "{one}");
        l.cite(std::iter::empty(), true);
        assert_eq!(
            l.citation(&[cite("one")], false).unwrap(),
            "[<a href=\"#ref-one\">2</a>]"
        );
        for bad in [
            "@",
            "@a{",
            "@a{b",
            "@a{b,c=",
            "@a{b,c={",
            "@a{b,c=\"",
            "@a(b,c=1)",
            "{}@{}",
            "@a{\\",
        ] {
            bibtex(bad);
        }
        assert!(json("{\"a\":1}").is_empty() && json("[1,{}]").is_empty());
    }
}
