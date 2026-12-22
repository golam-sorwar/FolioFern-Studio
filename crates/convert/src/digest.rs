//! Key sentences and passages for a question: the document's own words, ranked by how much they share with
//! the rest of the text or with the question. Nothing is rewritten or invented, and every quote carries its page.
use crate::layout::{Block, PageLayout};
use ff_core::{FfError, Result};
use std::collections::{HashMap, HashSet};

struct Sentence {
    text: String,
    page: usize,
    words: HashSet<String>,
}
/// Endings after which a full stop does not finish a sentence.
const SHORT: [&str; 18] = [
    "mr", "mrs", "ms", "dr", "prof", "st", "no", "nr", "vs", "etc", "e.g", "i.e", "fig", "sr", "sra", "art", "approx",
    "dept",
];

pub(crate) fn sentences(text: &str) -> Vec<String> {
    let c: Vec<char> = text.chars().collect();
    let (mut out, mut from) = (vec![], 0);
    for i in 0..c.len() {
        let end = match c[i] {
            // Writing without spaces between sentences has marks of its own.
            '。' | '！' | '？' => {
                if c.get(i + 1).is_none_or(|n| !"。！？」』）”".contains(*n)) {
                    cut(&mut out, &c[from..=i]);
                    from = i + 1;
                }
                continue;
            }
            '!' | '?' | '।' | '॥' | '؟' | '۔' => true,
            '.' => {
                let w: String = c[from..i]
                    .iter()
                    .rev()
                    .take_while(|x| !x.is_whitespace())
                    .collect::<Vec<_>>()
                    .into_iter()
                    .rev()
                    .collect();
                // A small number with a full stop is a day or a place in an order in many languages.
                let counts = w.len() < 3 && w.bytes().all(|b| b.is_ascii_digit());
                w.chars().count() > 1 && !counts && !SHORT.contains(&w.to_lowercase().trim_start_matches('('))
            }
            _ => false,
        };
        // Closing marks belong to the sentence they close.
        let after = i + 1 + c[i + 1..].iter().take_while(|c| "\"”’»)]".contains(**c)).count();
        let next = c[after..].iter().find(|c| !c.is_whitespace());
        if end && c.get(after).is_none_or(|n| n.is_whitespace()) && next.is_none_or(|n| !n.is_lowercase()) {
            cut(&mut out, &c[from..after]);
            from = after;
        }
    }
    cut(&mut out, &c[from.min(c.len())..]);
    out
}
fn cut(out: &mut Vec<String>, c: &[char]) {
    let s: String = c.iter().collect();
    let s = s.split_whitespace().collect::<Vec<_>>().join(" ");
    if !s.is_empty() {
        out.push(s);
    }
}
fn words(s: &str) -> HashSet<String> {
    s.split(|c: char| !c.is_alphanumeric() && !matches!(c, '\u{0981}'..='\u{09CD}'))
        .filter(|w| w.chars().count() > 3)
        .map(str::to_lowercase)
        .collect()
}

/// Every sentence is compared with every other, so the work grows with the square of this.
const COMPARED: usize = 3000;

/// The text, how many sentences were compared and how many there are.
pub fn key_sentences(pages: &[PageLayout], count: usize) -> Result<(String, usize, usize)> {
    let (chosen, compared, all) = choose(
        pages
            .iter()
            .enumerate()
            .flat_map(|(i, p)| p.blocks.iter().map(move |b| (i, b))),
        count,
    )?;
    Ok((chosen.into_iter().map(|s| s + "\n").collect(), compared, all))
}

/// The same for every part of a long document: under its headings, or for every few pages where it has none.
pub fn key_sentences_by_part(pages: &[PageLayout], count: usize) -> Result<(String, usize, usize)> {
    let blocks: Vec<(usize, &Block)> = pages
        .iter()
        .enumerate()
        .flat_map(|(i, p)| p.blocks.iter().map(move |b| (i, b)))
        .collect();
    let top = |b: &Block| matches!(b, Block::Heading { level, .. } if *level < 3);
    let headed = blocks.iter().filter(|b| top(b.1)).count() > 1;
    let mut parts: Vec<(String, Vec<(usize, &Block)>)> = vec![];
    for (page, b) in blocks {
        let start = if headed {
            top(b)
        } else {
            parts.last().is_none_or(|p| page / 5 > p.1[0].0 / 5)
        };
        if start || parts.is_empty() {
            let name = if headed && top(b) {
                b.text()
            } else {
                format!("Page {}", page + 1)
            };
            parts.push((name, vec![]));
        }
        if let Some(p) = parts.last_mut() {
            p.1.push((page, b));
        }
    }
    let (mut text, mut compared, mut all) = (String::new(), 0, 0);
    for (name, blocks) in parts {
        // Parts without full sentences, such as a page of tables, have nothing to quote.
        let Ok((s, c, a)) = choose(blocks.into_iter(), count) else {
            continue;
        };
        text += &format!("## {}\n\n{}\n\n", crate::text::md(name.trim()), s.join("\n"));
        (compared, all) = (compared + c, all + a);
    }
    if all == 0 {
        return Err(FfError::invalid("there aren't enough full sentences to choose from"));
    }
    Ok((text, compared, all))
}

fn choose<'a>(blocks: impl Iterator<Item = (usize, &'a Block)>, count: usize) -> Result<(Vec<String>, usize, usize)> {
    if count == 0 {
        return Err(FfError::invalid("choose 1 or more sentences"));
    }
    let mut all: Vec<Sentence> = vec![];
    let mut known = HashSet::new();
    for (page, b) in blocks.filter(|b| matches!(b.1, Block::Paragraph { .. })) {
        for s in sentences(&b.text()) {
            let w = words(&s);
            if (4..=80).contains(&w.len()) && known.insert(s.clone()) {
                all.push(Sentence {
                    text: s,
                    page,
                    words: w,
                });
            }
        }
    }
    if all.is_empty() {
        return Err(FfError::invalid("there aren't enough full sentences to choose from"));
    }
    // Long documents are compared against a spread of their sentences to keep the work bounded.
    let total_found = all.len();
    if total_found > COMPARED {
        let step = total_found / COMPARED + 1;
        all = all.into_iter().step_by(step).collect();
    }
    let mut seen: HashMap<&str, f64> = HashMap::new();
    for s in &all {
        for w in &s.words {
            *seen.entry(w).or_default() += 1.0;
        }
    }
    let n = all.len() as f64;
    // Words found in most sentences say little about any one of them.
    let weight: HashMap<&str, f64> = seen
        .iter()
        .map(|(w, k)| {
            (
                *w,
                if *k < 2.0 || *k > n * 0.6 + 2.0 {
                    0.0
                } else {
                    (1.0 + n / k).ln()
                },
            )
        })
        .collect();
    let near = |a: &Sentence, b: &Sentence| {
        let t: f64 = a.words.intersection(&b.words).map(|w| weight[w.as_str()]).sum();
        t / ((a.words.len() as f64).ln_1p() + (b.words.len() as f64).ln_1p())
    };
    let links: Vec<Vec<(usize, f64)>> = (0..all.len())
        .map(|i| {
            (0..all.len())
                .filter(|j| *j != i)
                .map(|j| (j, near(&all[i], &all[j])))
                .filter(|x| x.1 > 0.0)
                .collect()
        })
        .collect();
    let total: Vec<f64> = links.iter().map(|l| l.iter().map(|x| x.1).sum()).collect();
    let mut rank = vec![1.0; all.len()];
    for _ in 0..30 {
        rank = links
            .iter()
            .map(|l| 0.15 + 0.85 * l.iter().map(|(j, w)| w / total[*j] * rank[*j]).sum::<f64>())
            .collect();
    }
    let mut order: Vec<usize> = (0..all.len()).collect();
    // Earlier sentences win ties, as openings usually introduce the subject.
    order.sort_by(|a, b| rank[*b].total_cmp(&rank[*a]).then(a.cmp(b)));
    let mut chosen: Vec<usize> = vec![];
    for i in order {
        if chosen.len() == count {
            break;
        }
        let repeats = chosen.iter().any(|c| {
            let (a, b) = (&all[i].words, &all[*c].words);
            a.intersection(b).count() as f64 / a.len().min(b.len()) as f64 > 0.7
        });
        if !repeats {
            chosen.push(i);
        }
    }
    chosen.sort_unstable();
    let text = chosen
        .into_iter()
        .map(|i| format!("- {} (page {})", all[i].text, all[i].page + 1))
        .collect();
    Ok((text, all.len(), total_found))
}

/// Words to look for. Writing without spaces is cut into pairs of letters.
fn terms(s: &str) -> Vec<String> {
    let close = |c: char| matches!(c, '\u{0E00}'..='\u{0EFF}' | '\u{1000}'..='\u{109F}' | '\u{1780}'..='\u{17FF}' | '\u{3040}'..='\u{30FF}' | '\u{3400}'..='\u{9FFF}');
    // Marks that join or change letters stand between them in Indian and other writing.
    let part = |c: char| {
        c.is_alphanumeric() || matches!(c, '\u{0300}'..='\u{036F}' | '\u{0900}'..='\u{0DFF}' if !"।॥".contains(c))
    };
    let mut v = vec![];
    for w in s.to_lowercase().split(|c: char| !part(c)).filter(|w| !w.is_empty()) {
        let c: Vec<char> = w.chars().collect();
        if c.len() > 2 && c.iter().any(|c| close(*c)) {
            v.extend(c.windows(2).map(|p| p.iter().collect()));
        } else {
            v.push(w.to_owned());
        }
    }
    v
}
/// 1 for the same word, less for words that share a long beginning, as the forms of one word do.
fn alike(a: &str, b: &str) -> f64 {
    if a == b {
        return 1.0;
    }
    let same = a.chars().zip(b.chars()).take_while(|(x, y)| x == y).count();
    let long = a.chars().count().max(b.chars().count());
    if same >= 4 && same * 10 >= long * 7 {
        0.7
    } else {
        0.0
    }
}

pub struct Answer {
    pub text: String,
    /// Words of the question that are nowhere in the document.
    pub absent: Vec<String>,
}
/// The passages that share the most, and the rarest, words with a question.
pub fn passages(pages: &[PageLayout], question: &str, count: usize) -> Result<Answer> {
    if count == 0 {
        return Err(FfError::invalid("choose 1 or more passages"));
    }
    let mut asked = terms(question);
    asked.sort();
    asked.dedup();
    if asked.is_empty() || asked.len() > 200 {
        return Err(FfError::invalid("write a question of a few words"));
    }
    struct Passage {
        text: String,
        page: usize,
        /// How well each word of the question is met here.
        met: Vec<f64>,
        words: f64,
    }
    let meet = |s: &str| {
        let t = terms(s);
        let met: Vec<f64> = asked.iter().map(|a| t.iter().map(|w| alike(a, w)).sum()).collect();
        (met, t.len() as f64)
    };
    let mut all: Vec<Passage> = vec![];
    let mut heading: Vec<f64> = vec![0.0; asked.len()];
    for (page, b) in pages
        .iter()
        .enumerate()
        .flat_map(|(i, p)| p.blocks.iter().map(move |b| (i, b)))
    {
        let units = match b {
            Block::Table { rows, .. } => rows.iter().map(|r| r.join(" | ")).collect(),
            Block::Heading { text, .. } => {
                heading = meet(text).0;
                continue;
            }
            b => {
                // Up to three sentences together keep a quote readable by itself.
                let s = sentences(&b.text());
                s.chunks(3).map(|c| c.join(" ")).collect::<Vec<_>>()
            }
        };
        for text in units.into_iter().filter(|u| !u.trim().is_empty()) {
            let (mut met, words) = meet(&text);
            // A heading says what its passages are about, but is no answer by itself.
            if met.iter().any(|m| *m > 0.0) {
                met.iter_mut().zip(&heading).for_each(|(m, h)| *m += h * 0.3);
            }
            all.push(Passage { text, page, met, words });
        }
    }
    if all.is_empty() {
        return Err(FfError::invalid("this document has no text to search"));
    }
    let n = all.len() as f64;
    let usual = all.iter().map(|p| p.words).sum::<f64>() / n;
    let rare: Vec<f64> = (0..asked.len())
        .map(|i| {
            let k = all.iter().filter(|p| p.met[i] > 0.0).count() as f64;
            (1.0 + (n - k + 0.5) / (k + 0.5)).ln()
        })
        .collect();
    let absent: Vec<String> = asked
        .iter()
        .enumerate()
        .filter(|(i, _)| all.iter().all(|p| p.met[*i] == 0.0))
        .map(|(_, a)| a.clone())
        .collect();
    let score = |p: &Passage| -> f64 {
        let long = 1.2 * (0.25 + 0.75 * p.words / usual.max(1.0));
        p.met.iter().zip(&rare).map(|(m, r)| r * m * 2.2 / (m + long)).sum()
    };
    let mut order: Vec<(f64, usize)> = all.iter().map(score).zip(0..).filter(|s| s.0 > 0.0).collect();
    order.sort_by(|a, b| b.0.total_cmp(&a.0).then(a.1.cmp(&b.1)));
    let best = order.first().map(|o| o.0).ok_or_else(|| {
        FfError::invalid("no passage shares a word with this question; try other words from the document")
    })?;
    // Passages far behind the best one share only everyday words.
    order.retain(|o| o.0 >= best * 0.25);
    let mut told: Vec<&Passage> = vec![];
    for (_, i) in order {
        let p = &all[i];
        if told.len() < count && !told.iter().any(|t| t.text == p.text) {
            told.push(p);
        }
    }
    let text = told
        .iter()
        .map(|p| format!("> {}\n>\n> — page {}\n\n", crate::text::md(&p.text), p.page + 1))
        .collect();
    Ok(Answer { text, absent })
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn sentences_end_where_readers_expect() {
        assert_eq!(
            sentences("Dr. Khan paid 3.50 euro. Was it late? Yes"),
            ["Dr. Khan paid 3.50 euro.", "Was it late?", "Yes"]
        );
        assert_eq!(sentences("বৃষ্টি হলো। নদী ভরল।").len(), 2);
        assert_eq!(sentences("雨が降った。川があふれた！本当？").len(), 3);
        assert_eq!(
            sentences("Der Vertrag endet am 31. März 2027. Danach gilt z.B. nichts.").len(),
            2
        );
        assert_eq!(sentences("He said “it rained.” Then he left.").len(), 2);
    }
}
