//! Makes many random edits to a file and checks each result with PDFium: `stress file.pdf [seed] [count]`
use ff_core::*;
use ff_pdf::{inspect, object, reflow, Doc, Pdfium};
struct Rng(u64);
impl Rng {
    fn next(&mut self, n: usize) -> usize {
        self.0 = self
            .0
            .wrapping_mul(6364136223846793005)
            .wrapping_add(1442695040888963407);
        ((self.0 >> 33) as usize) % n.max(1)
    }
}
fn squash(s: &str) -> String {
    s.chars()
        .filter(|c| !c.is_whitespace() && *c != '\u{AD}' && *c != '\u{2}' && *c != '-')
        .collect()
}
fn sorted(s: &str) -> Vec<char> {
    let mut v: Vec<char> = squash(s).chars().collect();
    v.sort_unstable();
    v
}
fn seen(b: &[u8], p: usize) -> String {
    Pdfium::get()
        .unwrap()
        .open(b.to_vec(), None)
        .unwrap()
        .text(p)
        .unwrap()
        .plain()
}
fn main() {
    let a: Vec<String> = std::env::args().collect();
    let src = std::fs::read(&a[1]).unwrap();
    let mut r = Rng(a.get(2).map_or(1, |s| s.parse().unwrap()));
    let n: usize = a.get(3).map_or(100, |s| s.parse().unwrap());
    let words = [
        "the",
        "new",
        "harbour",
        "office",
        "12",
        "and",
        "later",
        "in",
        "extraordinary",
        "(note)",
    ];
    let (mut ok, mut refused, mut bad, mut calls) = (0, 0, 0, std::collections::BTreeMap::<String, usize>::new());
    for i in 0..n {
        let mut d = Doc::open(&src, None).unwrap();
        let p = r.next(d.page_ids().len());
        let c = inspect::page_content(&d, p).unwrap();
        let can: Vec<_> = c.blocks.iter().filter(|b| b.blocked.is_empty()).collect();
        if can.is_empty() {
            continue;
        }
        let b = can[r.next(can.len())];
        let mut w: Vec<String> = b.text.split(' ').map(str::to_owned).collect();
        for _ in 0..1 + r.next(4) {
            let k = r.next(w.len() + 1);
            match r.next(3) {
                0 if w.len() > 2 && k < w.len() => {
                    w.remove(k);
                }
                1 if k < w.len() => w[k] = words[r.next(words.len())].into(),
                _ => w.insert(k, words[r.next(words.len())].into()),
            }
        }
        let text = w.join(" ");
        let units = text.encode_utf16().count();
        let mut styles = vec![];
        if r.next(3) == 0 {
            let from = r.next(units);
            let mut s = TextStyle {
                from,
                to: from + 1 + r.next(units - from),
                ..Default::default()
            };
            match r.next(5) {
                0 => s.bold = Some(true),
                1 => s.italic = Some(true),
                2 => s.size = Some(6.0 + r.next(14) as f32),
                3 => s.colour = Some("#aa2200".into()),
                _ => s.underline = Some(true),
            }
            styles.push(s);
        }
        let before = seen(&d.save().unwrap(), p);
        let out = if r.next(5) == 0 {
            let to = Area {
                x: b.area.x + r.next(40) as f32 - 20.0,
                y: b.area.y + r.next(40) as f32 - 20.0,
                w: b.area.w * 0.9,
                h: b.area.h * 0.9,
            };
            let item = ObjectRef {
                kind: ObjectKind::Text,
                index: b.index,
                area: b.area,
            };
            object::change(
                &mut d,
                p,
                &[item],
                &object::Change {
                    to: Some(to),
                    angle: r.next(3) as f64 * 5.0,
                    ..Default::default()
                },
            )
            .map(|_| b.text.clone())
        } else {
            reflow::edit_text(
                &mut d,
                &reflow::Request {
                    page: p,
                    block: b.index,
                    linked: &[],
                    old: &b.text,
                    text: &text,
                    styles: &styles,
                    align: None,
                    leading: None,
                    area: None,
                    substitute: true,
                    push: r.next(2) == 0,
                    fit: Default::default(),
                    next: None,
                },
            )
            .map(|_| text.clone())
        };
        match out {
            Err(e) => {
                refused += 1;
                *calls.entry(format!("{e:?}")).or_default() += 1;
            }
            Ok(t) => {
                let after = seen(&d.save().unwrap(), p);
                let mut want = sorted(&before);
                for ch in sorted(&b.text) {
                    if let Ok(k) = want.binary_search(&ch) {
                        want.remove(k);
                    }
                }
                want.extend(squash(&t).chars());
                want.sort_unstable();
                let got = sorted(&after);
                if got == want {
                    ok += 1
                } else {
                    bad += 1;
                    if bad <= 2 {
                        println!(
                            "BAD {i} page {p} block {}: {:?}\n -> {:?} {styles:?}",
                            b.index, b.text, t
                        );
                        let extra: String = got
                            .iter()
                            .filter(|c| want.iter().filter(|x| x == c).count() < got.iter().filter(|x| x == c).count())
                            .collect();
                        let lost: String = want
                            .iter()
                            .filter(|c| got.iter().filter(|x| x == c).count() < want.iter().filter(|x| x == c).count())
                            .collect();
                        println!("   extra {extra:?} lost {lost:?}");
                        std::fs::write(format!("{}.bad{bad}.pdf", a[1]), d.save().unwrap()).unwrap();
                    }
                }
            }
        }
    }
    println!(
        "{}: ok {ok} refused {refused} bad {bad} {calls:?}",
        a[1].rsplit('/').next().unwrap()
    );
}
