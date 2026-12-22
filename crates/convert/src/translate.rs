//! Translation of whole documents with local models: what is translated, how it is checked and how it is written.
//! Originals are never changed. Whatever could not be translated stays in the original language and is reported.
use crate::{
    components, digest,
    layout::{Block, Form, PageLayout, Span},
    ooxml::{package, rels, types, x, HEAD},
    text::{esc, md, rtl},
};
use ff_core::{
    components::{direction, route},
    Area, FfError, Result, TranslationFormat, Warning,
};
use ff_translate::{Translated, Translator};
use std::{
    collections::{BTreeSet, HashMap},
    path::Path,
};
use unicode_script::{Script, UnicodeScript};

/// Below this, the network hesitated between words so often that somebody should look.
const UNSURE: f32 = 0.62;

/// What deserves a look in a translated sentence.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Doubt {
    /// Part of it stayed in the original language.
    Untranslated,
    Numbers,
    /// An address, reference number or similar is not the same.
    Names,
    Short,
    Unsure,
}
impl Doubt {
    fn code(self) -> &'static str {
        match self {
            Self::Untranslated => "not-translated",
            Self::Numbers => "numbers-differ",
            Self::Names => "references-differ",
            Self::Short => "translation-short",
            Self::Unsure => "translation-unsure",
        }
    }
    fn words(self) -> &'static str {
        match self {
            Self::Untranslated => "not translated completely",
            Self::Numbers => "numbers differ",
            Self::Names => "a reference or address differs",
            Self::Short => "much shorter than usual, so something may be missing",
            Self::Unsure => "the wording is uncertain",
        }
    }
}

#[derive(Debug, Clone)]
struct Done {
    text: String,
    doubts: Vec<Doubt>,
}

/// A piece of the document with its translation, sentence by sentence.
struct Unit {
    page: usize,
    /// What it is; its own text is empty.
    kind: Block,
    source: String,
    target: String,
    doubts: BTreeSet<Doubt>,
    /// Table cells carry their place.
    cell: Option<(usize, usize)>,
}

pub struct Output {
    pub ext: &'static str,
    pub bytes: Vec<u8>,
    pub warnings: Vec<Warning>,
}

/// Text or Markdown as blocks. Lines of one paragraph belong together; a blank line ends it.
pub fn plain_blocks(s: &str, markdown: bool) -> PageLayout {
    let area = Area::default();
    let size = 11.0;
    let mut blocks: Vec<Block> = vec![];
    let mut open = String::new();
    let end = |open: &mut String, blocks: &mut Vec<Block>| {
        let text = std::mem::take(open);
        if !text.trim().is_empty() {
            blocks.push(paragraph(text.trim(), area, size));
        }
    };
    for l in s.lines() {
        let t = l.trim();
        let marks = t.bytes().take_while(|b| *b == b'#').count();
        let after = |n: usize| t[n..].trim().to_owned();
        let number = t
            .find(". ")
            .filter(|n| (1..=3).contains(n) && t[..*n].bytes().all(|b| b.is_ascii_digit()));
        if t.is_empty() {
            end(&mut open, &mut blocks);
        } else if markdown && (1..=6).contains(&marks) && t[marks..].starts_with(' ') {
            end(&mut open, &mut blocks);
            blocks.push(Block::Heading {
                level: marks.min(3) as u8,
                text: after(marks),
                area,
                size,
                spans: vec![],
                form: Form::default(),
            });
        } else if t.starts_with("- ") || t.starts_with("* ") || t.starts_with("• ") || number.is_some() {
            end(&mut open, &mut blocks);
            let n = number.map_or(t.chars().next().map_or(0, char::len_utf8), |n| n + 1);
            blocks.push(Block::Item {
                ordered: number.is_some(),
                text: after(n),
                area,
                size,
                spans: vec![],
                marker: String::new(),
                level: 0,
            });
        } else {
            if !open.is_empty() {
                open.push(' ');
            }
            open += t;
        }
    }
    end(&mut open, &mut blocks);
    PageLayout {
        width: 595.0,
        height: 842.0,
        blocks,
        ..Default::default()
    }
}
fn paragraph(text: &str, area: Area, size: f32) -> Block {
    Block::Paragraph {
        spans: vec![Span {
            text: text.into(),
            ..Default::default()
        }],
        area,
        size,
        form: Form::default(),
    }
}

/// Whether a text has letters of the language it is said to be in.
fn written_in(s: &str, language: &str) -> bool {
    use Script::*;
    let scripts: &[Script] = match language {
        "ar" | "fa" | "ur" | "ug" => &[Arabic],
        "bn" => &[Bengali],
        "he" => &[Hebrew],
        "hi" | "mr" => &[Devanagari],
        "be" | "bg" | "ru" | "uk" => &[Cyrillic],
        "sr" | "hbs" => &[Cyrillic, Latin],
        "el" => &[Greek],
        "gu" => &[Gujarati],
        "kn" => &[Kannada],
        "ml" => &[Malayalam],
        "ta" => &[Tamil],
        "te" => &[Telugu],
        "th" => &[Thai],
        "ko" => &[Hangul, Han],
        "ja" => &[Han, Hiragana, Katakana],
        "zh" | "zh_hant" => &[Han],
        _ => &[Latin],
    };
    s.chars().any(|c| c.is_alphabetic() && scripts.contains(&c.script()))
}

/// Digits of any writing system as 0 to 9.
fn digit(c: char) -> Option<char> {
    const ZEROS: [u32; 14] = [
        0x30, 0x660, 0x6F0, 0x966, 0x9E6, 0xA66, 0xAE6, 0xB66, 0xBE6, 0xC66, 0xCE6, 0xD66, 0xE50, 0xFF10,
    ];
    let z = ZEROS.iter().find(|z| (**z..**z + 10).contains(&(c as u32)))?;
    char::from_digit(c as u32 - z, 10)
}
/// Numbers without the marks that separate their digits, which each language writes in its own way.
/// The second list has every run of digits by itself, for dates that change their marks into words.
fn numbers(s: &str) -> (Vec<String>, Vec<String>) {
    // 3月 becomes March: the month is a number in some languages and a word in others.
    let mut c: Vec<char> = s.chars().collect();
    for i in (0..c.len()).filter(|i| c[*i] == '月').collect::<Vec<_>>() {
        for k in (0..i).rev().take_while(|k| i - k <= 2) {
            if digit(c[k]).is_none() {
                break;
            }
            c[k] = '月';
        }
    }
    let (mut joined, mut runs) = (vec![String::new()], vec![String::new()]);
    for (i, x) in c.iter().enumerate() {
        if let Some(d) = digit(*x) {
            joined
                .last_mut()
                .into_iter()
                .chain(runs.last_mut())
                .for_each(|n| n.push(d));
            continue;
        }
        let ahead = c[i + 1..].iter().take_while(|n| digit(**n).is_some()).count();
        let inside = matches!(x, '.' | ',' | '\'' | '’' | '٫' | '٬') && ahead > 0
            || matches!(x, ' ' | '\u{a0}' | '\u{202f}' | '\u{2009}') && ahead == 3;
        let after = i > 0 && digit(c[i - 1]).is_some();
        if !(inside && after) {
            joined.push(String::new());
        }
        runs.push(String::new());
    }
    for v in [&mut joined, &mut runs] {
        v.retain(|n| !n.is_empty());
        // 09:00 and 9:00 are the same number.
        v.iter_mut().for_each(|n| {
            let t = n.trim_start_matches('0');
            *n = if t.is_empty() { "0".into() } else { t.into() };
        });
        v.sort();
    }
    (joined, runs)
}
/// Amounts whose marks make no sense, such as 1.250.50 with one mark for thousands and for the fraction.
fn confused(s: &str) -> usize {
    s.split(|c: char| !(c.is_ascii_digit() || matches!(c, '.' | ',')))
        .filter(|w| {
            let w = w.trim_matches(['.', ',']);
            ['.', ','].iter().any(|m| {
                let g: Vec<&str> = w.split(*m).collect();
                let (last, first) = (g[g.len() - 1], &g[..g.len() - 1]);
                g.len() > 2
                    && g.iter().all(|x| x.bytes().all(|b| b.is_ascii_digit()))
                    && first[1..].iter().all(|x| x.len() == 3)
                    && last.len() < 3
            })
        })
        .count()
}
/// Addresses, reference numbers and the like, which stay the same in every language.
fn references(s: &str) -> Vec<&str> {
    s.split_whitespace()
        .map(|w| w.trim_matches(|c: char| !c.is_alphanumeric()))
        .filter(|w| {
            let digits = w.bytes().filter(u8::is_ascii_digit).count();
            let capitals = w.bytes().filter(u8::is_ascii_uppercase).count();
            w.contains('@')
                || w.contains("://")
                || w.starts_with("www.")
                || w.contains('_')
                || digits > 1 && capitals > 0
        })
        .collect()
}
/// Numbers get lost most often in long lists. Those sentences are tried again clause by clause, and the second
/// attempt counts only when its numbers are right. It lacks context, so somebody is asked to look at the wording.
fn keep_numbers(t: &Translator, from: &[String], made: &mut [Translated], threads: usize) -> Result<()> {
    let right = |a: &str, b: &str| numbers(a).0 == numbers(b).0;
    let mut again: Vec<(usize, Vec<String>)> = vec![];
    for (i, m) in made.iter().enumerate() {
        let clauses: Vec<String> =
            from[i]
                .split_inclusive([',', ';', '،', '、', '，', '；'])
                .fold(vec![], |mut v: Vec<String>, c| {
                    match v.last_mut() {
                        // A mark inside a number, or a few words alone, is no place to cut.
                        Some(l) if l.chars().count() < 40 || !c.starts_with(char::is_whitespace) && c.is_ascii() => {
                            l.push_str(c)
                        }
                        _ => v.push(c.into()),
                    }
                    v
                });
        if m.failed.is_empty() && clauses.len() > 1 && !right(&from[i], &m.text) {
            again.push((i, clauses));
        }
    }
    let all: Vec<String> = again
        .iter()
        .flat_map(|a| a.1.iter().map(|c| c.trim().to_owned()))
        .collect();
    if all.is_empty() {
        return Ok(());
    }
    let mut parts = t
        .translate(&all, threads, &|_| true)
        .ok_or(FfError::Cancelled)?
        .into_iter();
    for (i, clauses) in again {
        let p: Vec<Translated> = parts.by_ref().take(clauses.len()).collect();
        let text = p.iter().map(|p| p.text.as_str()).collect::<Vec<_>>().join(" ");
        if p.iter().all(|p| p.failed.is_empty()) && right(&from[i], &text) {
            made[i].text = text;
            made[i].clear = 0.0;
        }
    }
    Ok(())
}
/// Which translations are so short for their source that part of it may have been left out. What is usual comes
/// from the document itself, because languages differ.
fn short(pairs: &[(String, String)]) -> Vec<bool> {
    let share = |p: &(String, String)| {
        let n = p.0.chars().count();
        (n >= 30).then(|| p.1.chars().count() as f32 / n as f32)
    };
    let mut all: Vec<f32> = pairs.iter().filter_map(share).collect();
    all.sort_by(f32::total_cmp);
    let usual = if all.len() < 5 { 0.0 } else { all[all.len() / 2] };
    pairs
        .iter()
        .map(|p| share(p).is_some_and(|s| s < usual * 0.6))
        .collect()
}
fn doubts(source: &str, target: &str, clear: f32) -> Vec<Doubt> {
    let mut v = vec![];
    let (a, b) = (numbers(source), numbers(target));
    if a.0 != b.0 && a.1 != b.1 || confused(target) > confused(source) {
        v.push(Doubt::Numbers);
    }
    let close: String = target.chars().filter(|c| !c.is_whitespace()).collect();
    if references(source).iter().any(|r| !close.contains(*r)) {
        v.push(Doubt::Names);
    }
    if clear < UNSURE {
        v.push(Doubt::Unsure);
    }
    v
}

/// Makes a translator from the files of a component.
pub fn open(files: &[std::path::PathBuf]) -> Result<Translator> {
    let read = |i: usize| files.get(i).map(std::fs::read).transpose();
    let (Some(model), Some(vocabulary)) = (read(0)?, read(1)?) else {
        return Err(FfError::damaged("a file of this component is missing"));
    };
    Translator::read(model, &vocabulary, read(2)?.as_deref()).map_err(|e| FfError::damaged(e.0))
}

/// How to translate, checked before the document is read so that a missing component is named at once.
pub struct Plan {
    from: String,
    to: String,
    models: Vec<(String, Vec<std::path::PathBuf>)>,
}
impl Plan {
    pub fn new(root: Option<&Path>, from: &str, to: &str) -> Result<Self> {
        let r = route(from, to).ok_or_else(|| FfError::invalid("there is no model between these two languages"))?;
        Ok(Self {
            from: from.into(),
            to: to.into(),
            models: r
                .iter()
                .map(|c| Ok((c.id.clone(), components::files(root, &c.id)?)))
                .collect::<Result<_>>()?,
        })
    }

    /// Translates sentences, each different one once. `say` hears how many of how many are finished.
    fn sentences(&self, all: &[String], say: &(dyn Fn(usize, usize) + Sync)) -> Result<HashMap<String, Done>> {
        let mut wanted: Vec<String> = all.iter().filter(|s| written_in(s, &self.from)).cloned().collect();
        wanted.sort();
        wanted.dedup();
        let mut now = wanted.clone();
        let mut clear = vec![1f32; wanted.len()];
        let mut failed = vec![false; wanted.len()];
        let total = wanted.len() * self.models.len();
        let threads = std::thread::available_parallelism().map_or(1, |n| n.get()).min(4);
        for (n, (id, files)) in self.models.iter().enumerate() {
            let t = open(files)?;
            let made = t
                .translate(&now, threads, &|k| {
                    say(n * wanted.len() + k, total);
                    true
                })
                .ok_or(FfError::Cancelled)?;
            let first = direction(id).map_or(self.from.as_str(), |d| d.0);
            let mut made = made;
            keep_numbers(&t, &now, &mut made, threads)?;
            for (i, m) in made.into_iter().enumerate() {
                clear[i] = clear[i].min(m.clear);
                // A sentence without letters of the first language had nothing left to translate.
                failed[i] |= !m.failed.is_empty() || m.text.is_empty() && written_in(&now[i], first);
                now[i] = if m.text.is_empty() {
                    now[i].clone()
                } else {
                    std::iter::once(m.text).chain(m.failed).collect::<Vec<_>>().join(" ")
                };
            }
        }
        let pairs: Vec<_> = wanted.into_iter().zip(now).collect();
        let short = short(&pairs);
        Ok(pairs
            .into_iter()
            .enumerate()
            .map(|(i, (source, text))| {
                let mut d = doubts(&source, &text, clear[i]);
                if failed[i] {
                    d.insert(0, Doubt::Untranslated);
                }
                if short[i] {
                    d.push(Doubt::Short);
                }
                (source, Done { text, doubts: d })
            })
            .collect())
    }

    /// Translates the text of a document. `paged` documents get marks for their pages.
    pub fn run(
        &self,
        pages: &[PageLayout],
        title: &str,
        paged: bool,
        format: TranslationFormat,
        say: &(dyn Fn(usize, usize) + Sync),
    ) -> Result<Output> {
        let mut units: Vec<(Unit, Vec<String>)> = vec![];
        let mut add = |page: usize, kind: Block, source: String, cell| {
            let s = digest::sentences(&source);
            units.push((
                Unit {
                    page,
                    kind,
                    source,
                    target: String::new(),
                    doubts: BTreeSet::new(),
                    cell,
                },
                s,
            ));
        };
        for (page, p) in pages.iter().enumerate() {
            for b in &p.blocks {
                let mut kind = b.clone();
                match &mut kind {
                    Block::Table { rows, .. } => {
                        let rows = std::mem::take(rows);
                        for (r, row) in rows.into_iter().enumerate() {
                            for (c, text) in row.into_iter().enumerate() {
                                add(page, kind.clone(), text, Some((r, c)));
                            }
                        }
                        continue;
                    }
                    Block::Picture { .. } => continue,
                    Block::Heading { text, .. } | Block::Item { text, .. } => text.clear(),
                    Block::Paragraph { spans, .. } => spans.clear(),
                }
                add(page, kind, b.text(), None);
            }
        }
        let all: Vec<String> = units.iter().flat_map(|u| u.1.iter().cloned()).collect();
        let made = self.sentences(&all, say)?;
        if made.is_empty() {
            return Err(FfError::invalid(
                "none of this text is in the language you chose to translate from",
            ));
        }
        let spaced = !matches!(self.to.as_str(), "zh" | "zh_hant" | "ja" | "th");
        let mut kept = 0;
        let mut found: HashMap<Doubt, (usize, BTreeSet<usize>)> = HashMap::new();
        let units: Vec<Unit> = units
            .into_iter()
            .map(|(mut u, sentences)| {
                let mut parts = vec![];
                for s in &sentences {
                    match made.get(s) {
                        Some(d) => {
                            for x in &d.doubts {
                                u.doubts.insert(*x);
                                let f = found.entry(*x).or_default();
                                f.0 += 1;
                                f.1.insert(u.page + 1);
                            }
                            parts.push(d.text.as_str());
                        }
                        None => {
                            kept += s.chars().any(char::is_alphabetic) as usize;
                            parts.push(s);
                        }
                    }
                }
                u.target = parts.join(if spaced { " " } else { "" });
                u
            })
            .collect();
        let mut warnings = vec![Warning::new(
            "machine-translation",
            "somebody who reads both languages should check it before it is relied on",
        )];
        if self.models.len() > 1 {
            warnings.push(Warning::new(
                "translated-twice",
                "by way of English, which loses more than a direct model",
            ));
        }
        let mut found: Vec<_> = found.into_iter().collect();
        found.sort_by_key(|f| f.0);
        for (d, (n, on)) in found {
            let list: Vec<String> = on.iter().take(12).map(usize::to_string).collect();
            let more = if on.len() > 12 { "…" } else { "" };
            let place = if paged {
                format!(" on page {}{more}", list.join(", "))
            } else {
                String::new()
            };
            warnings.push(Warning::new(
                d.code(),
                format!("{n} {}{place}", if n == 1 { "sentence" } else { "sentences" }),
            ));
        }
        if kept > 0 {
            warnings.push(Warning::new(
                "kept-original",
                format!(
                    "{kept} {} not in the chosen language",
                    if kept == 1 { "sentence was" } else { "sentences were" }
                ),
            ));
        }
        let (ext, bytes) = match format {
            TranslationFormat::Text => ("txt", as_text(&units, paged).into_bytes()),
            TranslationFormat::Markdown => ("md", as_markdown(&units, paged).into_bytes()),
            TranslationFormat::Bilingual => ("html", self.as_html(&units, title, paged).into_bytes()),
            TranslationFormat::BilingualDocx => ("docx", as_docx(&units, paged)?),
        };
        Ok(Output { ext, bytes, warnings })
    }

    fn as_html(&self, units: &[Unit], title: &str, paged: bool) -> String {
        let tag = |l: &str| l.replace("zh_hant", "zh-Hant");
        let mut o = format!(
            "<!DOCTYPE html>\n<html>\n<head>\n<meta charset=\"utf-8\">\n<title>{}</title>\n<style>body{{max-width:72rem;margin:2rem auto;padding:0 1rem;font:1rem/1.5 serif}}table{{border-collapse:collapse;width:100%;table-layout:fixed}}td{{border-top:1px solid #ccc;padding:.4rem .75rem;vertical-align:top;overflow-wrap:anywhere}}tr.h td{{font-weight:bold}}tr.check td{{background:#fff4d6}}small{{display:block;font-family:sans-serif;color:#7a4b00}}h2{{font:.9rem sans-serif;color:#555}}@media print{{tr{{break-inside:avoid}}}}</style>\n</head>\n<body>\n",
            esc(title)
        );
        let mut page = usize::MAX;
        for u in units.iter().filter(|u| !u.source.trim().is_empty()) {
            if u.page != page {
                if page != usize::MAX {
                    o += "</table>\n</section>\n";
                }
                page = u.page;
                o += &format!("<section id=\"page-{}\">\n", page + 1);
                if paged {
                    o += &format!("<h2>{}</h2>\n", page + 1);
                }
                o += "<table>\n";
            }
            let class = [
                matches!(u.kind, Block::Heading { .. }).then_some("h"),
                (!u.doubts.is_empty()).then_some("check"),
            ];
            let class = class.into_iter().flatten().collect::<Vec<_>>().join(" ");
            let note = notes(u).map_or(String::new(), |n| {
                format!("<small lang=\"en\" dir=\"ltr\">Check: {n}</small>")
            });
            let dir = |s: &str| if rtl(s) { "rtl" } else { "ltr" };
            o += &format!(
                "<tr{}><td lang=\"{}\" dir=\"{}\">{}</td><td lang=\"{}\" dir=\"{}\">{}{note}</td></tr>\n",
                if class.is_empty() {
                    String::new()
                } else {
                    format!(" class=\"{class}\"")
                },
                tag(&self.from),
                dir(&u.source),
                esc(&u.source),
                tag(&self.to),
                dir(&u.target),
                esc(&u.target),
            );
        }
        if page != usize::MAX {
            o += "</table>\n</section>\n";
        }
        o + "</body>\n</html>\n"
    }
}
fn notes(u: &Unit) -> Option<String> {
    let v: Vec<_> = u.doubts.iter().map(|d| d.words()).collect();
    (!v.is_empty()).then(|| v.join("; "))
}

/// Cells of one table row, from the first one on.
fn row(units: &[Unit], cell: (usize, usize)) -> &[Unit] {
    let n = units
        .iter()
        .enumerate()
        .take_while(|(i, u)| u.cell == Some((cell.0, cell.1 + i)))
        .count();
    &units[..n]
}
fn as_text(units: &[Unit], paged: bool) -> String {
    let mut o = String::new();
    let (mut page, mut i) = (usize::MAX, 0);
    while let Some(u) = units.get(i) {
        if paged && u.page != page {
            page = u.page;
            o += &format!("{}— {} —\n\n", if o.is_empty() { "" } else { "\n" }, page + 1);
        }
        if let Some(c) = u.cell {
            let r = row(&units[i..], c);
            o += &r.iter().map(|u| u.target.as_str()).collect::<Vec<_>>().join("\t");
            i += r.len();
            o.push('\n');
            if units.get(i).is_none_or(|n| n.cell.is_none_or(|c| c.0 == 0)) {
                o.push('\n');
            }
            continue;
        }
        o += &u.target;
        o += if matches!(u.kind, Block::Item { .. }) {
            "\n"
        } else {
            "\n\n"
        };
        i += 1;
    }
    o.trim_end().to_owned() + "\n"
}
fn as_markdown(units: &[Unit], paged: bool) -> String {
    let mut o = String::new();
    let (mut page, mut i, mut count) = (usize::MAX, 0, 0);
    while let Some(u) = units.get(i) {
        if paged && u.page != page {
            page = u.page;
            o += &format!("\n<a id=\"page-{}\"></a>\n\n", page + 1);
        }
        count = if matches!(u.kind, Block::Item { ordered: true, .. }) {
            count + 1
        } else {
            0
        };
        if let Some(c) = u.cell {
            let r = row(&units[i..], c);
            o += &format!(
                "| {} |\n",
                r.iter().map(|u| md(&u.target)).collect::<Vec<_>>().join(" | ")
            );
            if c.0 == 0 {
                o += &format!("|{}\n", " --- |".repeat(r.len()));
            }
            i += r.len();
            if units.get(i).is_none_or(|n| n.cell.is_none_or(|c| c.0 == 0)) {
                o.push('\n');
            }
            continue;
        }
        let t = md(&u.target);
        o += &match u.kind {
            Block::Heading { level, .. } => format!("{} {t}\n\n", "#".repeat(level as usize)),
            Block::Item { ordered: true, .. } => format!("{count}. {t}\n"),
            Block::Item { .. } => format!("- {t}\n"),
            _ => format!("{t}\n\n"),
        };
        i += 1;
        if matches!(u.kind, Block::Item { .. })
            && !matches!(
                units.get(i),
                Some(Unit {
                    kind: Block::Item { .. },
                    ..
                })
            )
        {
            o.push('\n');
        }
    }
    let check: Vec<_> = units.iter().filter(|u| !u.doubts.is_empty()).collect();
    if !check.is_empty() {
        o += "---\n\n## Check these passages\n\n";
        for u in check {
            let place = if paged {
                format!("[Page {0}](#page-{0}), ", u.page + 1)
            } else {
                String::new()
            };
            o += &format!(
                "- {place}{}\n  - {}\n  - {}\n",
                notes(u).unwrap_or_default(),
                md(&u.source),
                md(&u.target)
            );
        }
    }
    o.trim_start().to_owned()
}
/// A Word document with the original on the left and its translation on the right.
fn as_docx(units: &[Unit], paged: bool) -> Result<Vec<u8>> {
    let para = |t: &str, style: &str| {
        let way = if rtl(t) { "<w:bidi/>" } else { "" };
        let run = if way.is_empty() { "" } else { "<w:rPr><w:rtl/></w:rPr>" };
        format!(
            "<w:p><w:pPr>{style}{way}</w:pPr><w:r>{run}<w:t xml:space=\"preserve\">{}</w:t></w:r></w:p>",
            x(t)
        )
    };
    let edge = ["top", "left", "bottom", "right", "insideH", "insideV"]
        .map(|e| format!("<w:{e} w:val=\"single\" w:sz=\"4\" w:space=\"0\" w:color=\"999999\"/>"))
        .concat();
    let start = format!("<w:tbl><w:tblPr><w:tblW w:w=\"5000\" w:type=\"pct\"/><w:tblBorders>{edge}</w:tblBorders></w:tblPr><w:tblGrid><w:gridCol w:w=\"4800\"/><w:gridCol w:w=\"4800\"/></w:tblGrid>");
    let mut body = String::new();
    let mut last = None;
    for u in units.iter().filter(|u| !u.source.trim().is_empty()) {
        if last != Some(u.page) {
            if last.is_some() {
                body += "</w:tbl>";
            }
            body += &if paged {
                para(
                    &format!("Page {}", u.page + 1),
                    "<w:pStyle w:val=\"Heading3\"/><w:keepNext/>",
                )
            } else {
                "<w:p/>".into()
            };
            body += &start;
            last = Some(u.page);
        }
        let note = notes(u).map_or(String::new(), |n| format!(" [Check: {n}]"));
        body += "<w:tr>";
        for t in [u.source.clone(), u.target.clone() + &note] {
            body += &format!(
                "<w:tc><w:tcPr><w:tcW w:w=\"4800\" w:type=\"dxa\"/></w:tcPr>{}</w:tc>",
                para(&t, "")
            );
        }
        body += "</w:tr>";
    }
    if last.is_some() {
        body += "</w:tbl>";
    }
    const W: &str = "http://schemas.openxmlformats.org/wordprocessingml/2006/main";
    let doc = format!("{HEAD}<w:document xmlns:w=\"{W}\"><w:body>{body}<w:p/><w:sectPr><w:pgSz w:w=\"11906\" w:h=\"16838\"/><w:pgMar w:top=\"1000\" w:right=\"1000\" w:bottom=\"1000\" w:left=\"1000\" w:header=\"500\" w:footer=\"500\" w:gutter=\"0\"/></w:sectPr></w:body></w:document>");
    let styles = format!("{HEAD}<w:styles xmlns:w=\"{W}\"><w:style w:type=\"paragraph\" w:default=\"1\" w:styleId=\"Normal\"><w:name w:val=\"Normal\"/><w:rPr><w:sz w:val=\"20\"/><w:szCs w:val=\"20\"/></w:rPr></w:style><w:style w:type=\"paragraph\" w:styleId=\"Heading3\"><w:name w:val=\"heading 3\"/><w:basedOn w:val=\"Normal\"/><w:pPr><w:outlineLvl w:val=\"2\"/></w:pPr><w:rPr><w:b/></w:rPr></w:style></w:styles>");
    let kinds = types(&[
        ("/word/document.xml".into(), "wordprocessingml.document.main"),
        ("/word/styles.xml".into(), "wordprocessingml.styles"),
    ]);
    package(&[
        ("[Content_Types].xml".into(), kinds.into_bytes()),
        (
            "_rels/.rels".into(),
            rels(&[("d1", "officeDocument", "word/document.xml")]).into_bytes(),
        ),
        ("word/document.xml".into(), doc.into_bytes()),
        ("word/styles.xml".into(), styles.into_bytes()),
        (
            "word/_rels/document.xml.rels".into(),
            rels(&[("s1", "styles", "styles.xml")]).into_bytes(),
        ),
    ])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn numbers_are_compared_as_each_language_writes_them() {
        let same = |a, b| !doubts(a, b, 1.0).contains(&Doubt::Numbers);
        assert!(same("Total 1,249.50 euro", "Gesamt 1.249,50 Euro"));
        assert!(same("Total 12,000 pieces", "Total 12 000 pièces"));
        assert!(same("on 31.03.2027", "le 31/03/2027"));
        assert!(same("The year 2027", "২০২৭ সাল"));
        assert!(same("at 9:05", "um 09:05 Uhr"));
        assert!(!same("Pay 1,249.50 euro", "Zahlen Sie 1.294,50 Euro"));
        assert!(!same("within 14 days", "innerhalb einer Frist"));
        assert!(!same("no number", "Nummer 7"));
        assert!(!same("Rent 1,250.50 euro", "Miete 1.250.50 Euro"));
        assert!(same("Rent 1,250.50 euro", "Miete 1.250,50 Euro"));
        assert!(same("2027年3月31日", "March 31, 2027"));
        assert!(!same("2027年3月31日", "March 13, 2027"));
    }
    #[test]
    fn a_translation_that_lost_half_its_sentence_is_noticed() {
        let long = "A sentence of quite some length that says one thing and then another.";
        let mut p = vec![(long.to_owned(), "ü".repeat(70)); 6];
        p[3].1 = "ü".repeat(30);
        p.push(("Short.".into(), "ü".into()));
        let found: Vec<usize> = short(&p).iter().enumerate().filter(|x| *x.1).map(|x| x.0).collect();
        assert_eq!(found, [3]);
        assert_eq!(
            short(&p[3..4]),
            [false],
            "one sentence says nothing about what is usual"
        );
    }
    #[test]
    fn references_must_survive() {
        let kept = |a, b| !doubts(a, b, 1.0).contains(&Doubt::Names);
        assert!(kept("Invoice INV-20458, please.", "Rechnung INV-20458 bitte."));
        assert!(!kept("Invoice INV-20458, please.", "Rechnung INV 20458 bitte."));
        assert!(!kept("Write to a.b@example.org.", "Schreiben Sie an a.b@beispiel.org."));
        assert!(kept("the 1990s and the 31st day", "die 1990er und der 31. Tag"));
    }
    #[test]
    fn text_becomes_headings_items_and_paragraphs() {
        let p = plain_blocks(
            "# Title\n\nOne line\nand another.\n\n- first\n- second\n1. third\n",
            true,
        );
        let t: Vec<String> = p.blocks.iter().map(Block::text).collect();
        assert_eq!(t, ["Title", "One line and another.", "first", "second", "third"]);
        assert!(matches!(p.blocks[4], Block::Item { ordered: true, .. }));
        assert!(written_in("চুক্তি", "bn") && !written_in("INV-20458", "bn") && !written_in("123", "en"));
    }
}
