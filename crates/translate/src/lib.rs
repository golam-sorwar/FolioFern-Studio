//! Translates sentences on the processor with the small networks published for local use.
//! Reads files and numbers only: no network connection, no other crates, no other formats.
mod matrix;
mod network;
mod pieces;

use network::Network;
pub use pieces::Pieces;
use std::sync::{
    atomic::{AtomicBool, AtomicUsize, Ordering},
    Mutex,
};

/// Why a file cannot be used.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Error(pub &'static str);
impl std::fmt::Display for Error {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.0)
    }
}
impl std::error::Error for Error {}

/// Longer sentences are cut at a pause: beyond this, the networks start to leave out parts of long lists.
const LONGEST: usize = 60;
/// Sentences and pieces that are worked on together by one thread.
const TOGETHER: (usize, usize) = (16, 600);

pub struct Translator {
    net: Network,
    from: Pieces,
    to: Option<Pieces>,
}

/// What became of one text.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Translated {
    pub text: String,
    /// Parts, in the original language, that could not be translated and are missing from the text.
    pub failed: Vec<String>,
    /// From 0 to 1: how clearly the network preferred its words. Low values are worth a second look.
    pub clear: f32,
}

struct Part {
    text: String,
    /// The text it belongs to.
    whole: usize,
    tries: u8,
    pieces: Vec<u32>,
}

impl Translator {
    /// `target` is the vocabulary of the results where the two languages do not share one.
    pub fn read(model: Vec<u8>, vocabulary: &[u8], target: Option<&[u8]>) -> Result<Self, Error> {
        let t = Self {
            net: Network::read(model)?,
            from: Pieces::read(vocabulary)?,
            to: target.map(Pieces::read).transpose()?,
        };
        if t.net.vocabulary() != (t.from.count(), t.to.as_ref().unwrap_or(&t.from).count()) {
            return Err(Error("the model and the vocabulary do not belong together"));
        }
        Ok(t)
    }

    /// Translates texts of one sentence each. `more` hears how many texts are finished and may stop the work,
    /// which gives `None`.
    pub fn translate(
        &self,
        texts: &[String],
        threads: usize,
        more: &(dyn Fn(usize) -> bool + Sync),
    ) -> Option<Vec<Translated>> {
        let mut parts = vec![];
        for (whole, t) in texts.iter().enumerate() {
            self.cut(t, LONGEST, |text, pieces| {
                parts.push(Part {
                    text,
                    whole,
                    tries: 0,
                    pieces,
                })
            });
        }
        let left: Vec<AtomicUsize> = texts.iter().map(|_| AtomicUsize::new(0)).collect();
        parts.iter().for_each(|p| {
            left[p.whole].fetch_add(1, Ordering::Relaxed);
        });
        let finished = AtomicUsize::new(left.iter().filter(|l| l.load(Ordering::Relaxed) == 0).count());
        let stop = AtomicBool::new(!more(finished.load(Ordering::Relaxed)));
        // Sentences of similar length finish together, so no thread waits for a single long one.
        let mut order: Vec<usize> = (0..parts.len()).collect();
        order.sort_by_key(|i| std::cmp::Reverse(parts[*i].pieces.len()));
        let mut groups: Vec<Vec<usize>> = vec![vec![]];
        let mut size = 0;
        for i in order {
            let n = parts[i].pieces.len();
            let full = groups
                .last()
                .is_some_and(|g| g.len() >= TOGETHER.0 || !g.is_empty() && size + n > TOGETHER.1);
            if full {
                groups.push(vec![]);
                size = 0;
            }
            size += n;
            if let Some(g) = groups.last_mut() {
                g.push(i);
            }
        }
        let next = AtomicUsize::new(0);
        let results: Mutex<Vec<Option<Translated>>> = Mutex::new(vec![None; parts.len()]);
        let work = || {
            while let Some(g) = groups.get(next.fetch_add(1, Ordering::Relaxed)) {
                if stop.load(Ordering::Relaxed) {
                    return;
                }
                let made = self.group(g.iter().map(|i| &parts[*i]).collect());
                let mut n = 0;
                if let Ok(mut r) = results.lock() {
                    for (i, t) in g.iter().zip(made) {
                        r[*i] = Some(t);
                        n += (left[parts[*i].whole].fetch_sub(1, Ordering::Relaxed) == 1) as usize;
                    }
                }
                let n = finished.fetch_add(n, Ordering::Relaxed) + n;
                if !more(n) {
                    stop.store(true, Ordering::Relaxed);
                }
            }
        };
        let threads = threads.clamp(1, groups.len());
        std::thread::scope(|s| {
            (1..threads).for_each(|_| {
                s.spawn(work);
            });
            work()
        });
        if stop.load(Ordering::Relaxed) {
            return None;
        }
        let mut out = vec![Translated::default(); texts.len()];
        let mut parts_of = vec![0; texts.len()];
        for (p, t) in parts.iter().zip(results.into_inner().ok()?) {
            let (o, t) = (&mut out[p.whole], t?);
            o.clear += t.clear;
            parts_of[p.whole] += 1;
            join(o, t);
        }
        for (o, n) in out.iter_mut().zip(parts_of) {
            o.clear = if n == 0 { 1.0 } else { o.clear / n as f32 };
        }
        Some(out)
    }

    fn group(&self, parts: Vec<&Part>) -> Vec<Translated> {
        let texts: Vec<Vec<u32>> = parts.iter().map(|p| p.pieces.clone()).collect();
        let to = self.to.as_ref().unwrap_or(&self.from);
        let written = self.net.translate(&texts, to.end);
        parts
            .into_iter()
            .zip(written)
            .map(|(p, w)| {
                if w.ended && !w.ids.is_empty() {
                    return Translated {
                        text: to.decode(&w.ids),
                        failed: vec![],
                        clear: w.clear,
                    };
                }
                // Shorter pieces often work where a long one made the network lose its way.
                let mut halves = vec![];
                if p.tries < 3 {
                    self.cut(&p.text, (p.pieces.len() / 2).max(4), |text, pieces| {
                        halves.push(Part {
                            text,
                            whole: 0,
                            tries: p.tries + 1,
                            pieces,
                        })
                    });
                }
                let mut t = Translated::default();
                if halves.len() < 2 {
                    t.failed.push(p.text.clone());
                    return t;
                }
                let n = halves.len() as f32;
                for h in self.group(halves.iter().collect()) {
                    t.clear += h.clear / n;
                    join(&mut t, h);
                }
                t
            })
            .collect()
    }

    /// Cuts a text into parts of at most `most` pieces, at the best pause near the end of each.
    fn cut(&self, text: &str, most: usize, mut each: impl FnMut(String, Vec<u32>)) {
        let mut rest = text.trim();
        while !rest.is_empty() {
            let mut p = self.from.encode(rest);
            let mut n = rest.len();
            if p.len() > most {
                // Pieces are not equally long, so the estimate is lowered until the part is small enough.
                let mut share = rest.len() * most / p.len();
                loop {
                    n = pause(rest, share);
                    p = self.from.encode(&rest[..n]);
                    if p.len() <= most || n <= rest.chars().next().map_or(1, char::len_utf8) {
                        break;
                    }
                    share = share.min(n) * 3 / 4;
                }
            }
            p.push(self.from.end);
            // A part without a single piece holds only marks that the vocabulary drops.
            if p.len() > 1 {
                each(rest[..n].trim().to_owned(), p);
            }
            rest = rest[n..].trim_start();
        }
    }
}
fn join(to: &mut Translated, t: Translated) {
    if !to.text.is_empty() && !t.text.is_empty() && !to.text.ends_with(['。', '、', '，', '；', '：', '！', '？'])
    {
        to.text.push(' ');
    }
    to.text += &t.text;
    to.failed.extend(t.failed);
}
/// The end of the last clause, else word, else letter within the first `most` bytes.
fn pause(s: &str, most: usize) -> usize {
    let end = (1..=most.clamp(1, s.len())).rev().find(|i| s.is_char_boundary(*i));
    let end = end.unwrap_or_else(|| s.chars().next().map_or(s.len(), char::len_utf8));
    let head = &s[..end];
    let after = |i: usize| i + head[i..].chars().next().map_or(0, char::len_utf8);
    let wide = head
        .rfind([';', ':', '，', '、', '；', '：', '؛', '،', '।', '。'])
        .map(after);
    let clause = [", ", "; ", ": ", ") ", " – ", " — "]
        .iter()
        .filter_map(|m| head.rfind(m))
        .max()
        .map(|i| i + 1);
    wide.max(clause)
        .filter(|i| *i > end / 3)
        .or_else(|| head.rfind(char::is_whitespace).filter(|i| *i > 0))
        .unwrap_or(end)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{network::tests::made, pieces::tests::vocabulary};

    fn translator() -> Translator {
        let v = vocabulary(&[("▁one", -2.0), ("▁two", -2.0), ("▁", -3.0), (",", -3.0)]);
        Translator::read(made(262), &v, None).unwrap()
    }
    #[test]
    fn every_text_gets_an_answer_and_failures_are_told() {
        let t = translator();
        let texts: Vec<String> = ["one two", "", "one, two, one"].map(String::from).to_vec();
        let last = AtomicUsize::new(0);
        let r = t
            .translate(&texts, 3, &|n| {
                last.fetch_max(n, Ordering::Relaxed);
                true
            })
            .unwrap();
        assert_eq!((r.len(), last.into_inner()), (3, 3));
        assert_eq!(
            r[1],
            Translated {
                clear: 1.0,
                ..Default::default()
            }
        );
        // Made-up weights never finish a sentence, and that must not look like a translation.
        for (r, s) in r.iter().zip(&texts) {
            assert!(!r.failed.is_empty() || !r.text.is_empty() || s.is_empty());
        }
        assert!(t.translate(&texts, 2, &|_| false).is_none(), "work stops when asked");
    }
    #[test]
    fn a_long_text_is_cut_at_pauses_and_nothing_is_lost() {
        let t = translator();
        let s = vec!["one two two one"; 40].join(", ");
        let mut parts = vec![];
        t.cut(&s, 30, |p, ids| {
            assert!(ids.len() <= 31);
            parts.push(p);
        });
        assert!(
            parts.len() > 5 && parts[..parts.len() - 1].iter().all(|p| p.ends_with(',')),
            "{parts:?}"
        );
        assert_eq!(parts.join(" "), s);
        let mut n = 0;
        t.cut(&"ü".repeat(500), 20, |p, _| n += p.chars().count());
        assert_eq!(n, 500);
    }
    #[test]
    fn a_vocabulary_of_another_model_is_refused() {
        assert!(Translator::read(made(300), &vocabulary(&[("▁a", -1.0)]), None).is_err());
    }
}
