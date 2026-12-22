//! Key sentences: the document's own words, ranked by how much they share with the rest of the text.
//! Nothing is rewritten or invented, and every sentence carries its page.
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

fn sentences(text: &str) -> Vec<String> {
    let c: Vec<char> = text.chars().collect();
    let (mut out, mut from) = (vec![], 0);
    for i in 0..c.len() {
        let end = match c[i] {
            '!' | '?' | '।' => true,
            '.' => {
                let w: String = c[from..i]
                    .iter()
                    .rev()
                    .take_while(|x| !x.is_whitespace())
                    .collect::<Vec<_>>()
                    .into_iter()
                    .rev()
                    .collect();
                w.chars().count() > 1 && !SHORT.contains(&w.to_lowercase().trim_start_matches('('))
            }
            _ => false,
        };
        if end && c.get(i + 1).is_none_or(|n| n.is_whitespace()) {
            out.push(
                c[from..=i]
                    .iter()
                    .collect::<String>()
                    .split_whitespace()
                    .collect::<Vec<_>>()
                    .join(" "),
            );
            from = i + 1;
        }
    }
    let rest = c[from..]
        .iter()
        .collect::<String>()
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ");
    if !rest.is_empty() {
        out.push(rest);
    }
    out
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
    if count == 0 {
        return Err(FfError::invalid("choose 1 or more sentences"));
    }
    let mut all: Vec<Sentence> = vec![];
    for (page, p) in pages.iter().enumerate() {
        for b in &p.blocks {
            if !matches!(b, Block::Paragraph { .. }) {
                continue;
            }
            for s in sentences(&b.text()) {
                let w = words(&s);
                if (4..=80).contains(&w.len()) && all.iter().all(|a| a.text != s) {
                    all.push(Sentence {
                        text: s,
                        page,
                        words: w,
                    });
                }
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
        .map(|i| format!("- {} (page {})\n", all[i].text, all[i].page + 1))
        .collect();
    Ok((text, all.len(), total_found))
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
    }
}
