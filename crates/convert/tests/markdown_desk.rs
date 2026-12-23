//! The open document as the page sees it.
use ff_convert::markdown::desk::Desk;
use ff_core::*;

const MIXED: &str = include_str!("made/mixed.markdown");

struct Dice(u64);
impl Dice {
    fn below(&mut self, n: usize) -> usize {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        (self.0 % n.max(1) as u64) as usize
    }
}
/// The page's own copy: text in units, and the parts it was told of.
struct Page {
    text: Vec<u16>,
    frame: MdFrame,
}
impl Page {
    fn new(d: &Desk) -> Self {
        Self {
            text: d.text().encode_utf16().collect(),
            frame: d.frame(),
        }
    }
    fn write(&mut self, c: &MdChange) {
        for e in c.edits.iter().rev() {
            self.text.splice(e.range.at(), e.text.encode_utf16());
        }
    }
    fn take(&mut self, p: MdPatch) {
        let (from, gone) = (p.from as usize, p.gone as usize);
        for t in &mut self.frame.parts[from + gone..] {
            t[3] = (t[3] as i32 + p.by) as u32;
            t[4] = (t[4] as i32 + p.by) as u32;
        }
        self.frame.parts.splice(from..from + gone, p.parts);
        self.frame.state = p.state;
        if let Some(h) = p.headings {
            self.frame.headings = h;
        }
    }
    fn check(&self, d: &Desk) {
        assert_eq!(String::from_utf16_lossy(&self.text), d.text());
        let now = d.frame();
        for w in now.parts.windows(2) {
            let near = &self.text[w[0][3] as usize..(w[1][4] as usize).max(w[0][4] as usize)];
            assert!(
                w[0][4] <= w[1][3],
                "parts overlap: {w:?} {:?}",
                String::from_utf16_lossy(near)
            );
        }
        assert_eq!(self.frame.parts, now.parts);
        assert_eq!(self.frame.state, now.state);
        let names = |f: &MdFrame| {
            let one = |h: &MdHeading| (h.id, h.level, h.anchor.clone(), h.words.clone());
            f.headings.iter().map(one).collect::<Vec<_>>()
        };
        assert_eq!(names(&self.frame), names(&now));
        // A document opened anew has its parts in the same places.
        let fresh = Desk::open(d.text().as_bytes(), &[], None).unwrap().frame();
        let places = |f: &MdFrame| f.parts.iter().map(|p| p[1..].to_vec()).collect::<Vec<_>>();
        assert_eq!(places(&now), places(&fresh));
        assert_eq!(
            (now.state.words, now.state.letters),
            (fresh.state.words, fresh.state.letters)
        );
    }
}
fn step(change: MdChange, joined: bool) -> MdStep {
    MdStep::Change {
        change,
        before: MdRange::default(),
        joined,
    }
}
fn write(d: &mut Dice, page: &Page) -> MdChange {
    let words = [
        "ä",
        "𝄞",
        "\n",
        "\n\n",
        "# T\n",
        "- x\n",
        "| a | b |\n|---|---|\n",
        "`",
        "[^one]",
        "x",
        " ",
    ];
    let mut a = d.below(page.text.len() + 1);
    let mut z = (a + d.below(4)).min(page.text.len());
    // The page never cuts a letter in half.
    let half = |i: usize| page.text.get(i).is_some_and(|u| (0xDC00..0xE000).contains(u));
    a -= half(a) as usize;
    z += half(z) as usize;
    MdChange {
        edits: vec![MdEdit {
            range: MdRange::new(a, z),
            text: words[d.below(words.len())].into(),
        }],
        selection: MdRange::new(a, a),
    }
}

#[test]
fn the_page_follows_every_change_with_patches_alone() {
    for seed in 1..=12u64 {
        let mut dice = Dice(seed.wrapping_mul(0x9E37_79B9_7F4A_7C15));
        let mut d = Desk::open(MIXED.as_bytes(), &[], None).unwrap();
        let mut page = Page::new(&d);
        let mut log = vec![];
        for _ in 0..60 {
            let state = page.frame.state.clone();
            let steps = match dice.below(6) {
                0 if state.undo => vec![MdStep::Undo],
                1 if state.redo => vec![MdStep::Redo],
                _ => {
                    let mut steps = vec![];
                    for k in 0..1 + dice.below(4) {
                        let c = write(&mut dice, &page);
                        page.write(&c);
                        steps.push(step(c, k > 0 || dice.below(2) > 0));
                    }
                    steps
                }
            };
            let (patch, told, made) = d.steps(steps).unwrap();
            if let Some(c) = told {
                page.write(&c);
            }
            page.take(patch);
            page.check(&d);
            log.extend(made);
        }
        // The steps lead from the file to the same text and the same history.
        let mut again = Desk::open(MIXED.as_bytes(), &log, None).unwrap();
        assert_eq!(again.text(), d.text());
        for one in [&mut d, &mut again] {
            while one.state().undo {
                one.steps(vec![MdStep::Undo]).unwrap();
            }
            assert_eq!(one.text(), MIXED);
        }
    }
}

#[test]
fn a_command_counts_its_places_like_the_page() {
    let mut d = Desk::open("𝄞 ä\n\n𝄞ö word\n".as_bytes(), &[], None).unwrap();
    let mut page = Page::new(&d);
    let c = d.command(MdRange::new(10, 14), &MdCommand::Strong).unwrap();
    page.write(&c);
    assert_eq!(String::from_utf16_lossy(&page.text), "𝄞 ä\n\n𝄞ö **word**\n");
    let s = c.selection.at();
    assert!(String::from_utf16_lossy(&page.text[s]).contains("word"));
    let (p, ..) = d.steps(vec![step(c, false)]).unwrap();
    page.take(p);
    page.check(&d);
}

#[test]
fn a_long_table_comes_in_stretches() {
    let rows: String = (0..5000).map(|i| format!("| {i} | ä |\n")).collect();
    let text = format!("| n | v |\n|---|---|\n{rows}\nEnd\n");
    let mut d = Desk::open(text.as_bytes(), &[], None).unwrap();
    let parts = d.frame().parts;
    assert_eq!(parts.len(), 52);
    let last = &d.look(50, 1)[0];
    assert_eq!(last.blocks[0].parent, None);
    assert!(last.blocks[1..]
        .iter()
        .all(|b| b.parent.is_some_and(|p| (p as usize) < last.blocks.len())));
    let rows = last.blocks.iter().filter(|b| b.parent == Some(0)).count();
    assert_eq!(rows as u32, last.part[2]);
    let at = d.frame().state.length as usize;
    let c = MdChange {
        edits: vec![MdEdit {
            range: MdRange::new(at, at),
            text: "\nmore".into(),
        }],
        selection: MdRange::new(at, at),
    };
    let (p, ..) = d.steps(vec![step(c, false)]).unwrap();
    assert!(p.pieces.iter().all(|p| p.blocks.len() < 1000), "a change sends little");
}

#[test]
fn wrong_places_are_refused_and_change_nothing() {
    let mut d = Desk::open(b"abc", &[], None).unwrap();
    for (a, z) in [(2, 1), (0, 99), (99, 99)] {
        let edits = vec![MdEdit {
            range: MdRange { start: a, end: z },
            text: "x".into(),
        }];
        let c = MdChange {
            edits,
            selection: MdRange::default(),
        };
        assert!(d.steps(vec![step(c, false)]).is_err());
        assert_eq!(d.text(), "abc");
    }
    assert!(d.steps(vec![MdStep::Undo]).is_err());
}

#[test]
fn written_html_and_colours_come_ready_for_the_page() {
    let d = Desk::open(
        b"<b onclick=\"x()\">hi</b><script>bad()</script>\n\n```rust\nfn a() {}\n```\n",
        &[],
        None,
    )
    .unwrap();
    let all = d.look(0, 9);
    let html: Vec<&String> = all.iter().flat_map(|p| p.html.iter().map(|h| &h.1)).collect();
    assert!(
        html.iter().all(|h| !h.contains("onclick") && !h.contains("script")),
        "{html:?}"
    );
    let hues: Vec<[u32; 2]> = all
        .iter()
        .flat_map(|p| p.hues.iter().flat_map(|h| h.1.clone()))
        .collect();
    assert!(hues.len() > 1, "{hues:?}");
}

#[test]
fn two_sets_of_edits_become_one() {
    use ff_convert::markdown::edit::{compose, preview};
    let mut dice = Dice(77);
    let mut some = |text: &str| {
        let (mut at, mut out) = (0, vec![]);
        for _ in 0..dice.below(5) {
            let a = (at + dice.below(4)).min(text.len());
            let z = (a + dice.below(4)).min(text.len());
            let text = "XYZ"[..dice.below(4)].to_owned();
            out.push(MdEdit {
                range: MdRange::new(a, z),
                text,
            });
            at = z;
        }
        MdChange {
            edits: out,
            selection: MdRange::default(),
        }
    };
    for _ in 0..20_000 {
        let text = "abcdefghijkl";
        let first = some(text);
        let middle = preview(text, &first).unwrap();
        let second = some(&middle);
        let both = MdChange {
            edits: compose(text, &first.edits, &second.edits),
            selection: MdRange::default(),
        };
        let want = preview(&middle, &second).unwrap();
        assert_eq!(
            preview(text, &both).as_deref(),
            Ok(&*want),
            "{first:?} {second:?} {both:?}"
        );
    }
}

#[test]
fn a_text_from_outside_is_compared_and_joined() {
    let base = "one\n\ntwo ä\n\nthree\n";
    let mut d = Desk::open(base.as_bytes(), &[], None).unwrap();
    let c = MdChange {
        edits: vec![MdEdit {
            range: MdRange::new(0, 3),
            text: "ONE".into(),
        }],
        selection: MdRange::default(),
    };
    d.steps(vec![step(c, false)]).unwrap();
    let on = |c: &MdChange| {
        let mut p = Page::new(&d);
        p.write(c);
        String::from_utf16_lossy(&p.text)
    };
    let theirs = "one\n\ntwo ä\n\nTHREE\n";
    let r = d.compare(theirs.as_bytes(), base.as_bytes()).unwrap();
    assert_eq!(on(&r.change), theirs);
    assert_eq!(on(&r.merge.unwrap()), "ONE\n\ntwo ä\n\nTHREE\n");
    let both = d
        .compare("uno\n\ntwo ä\n\nthree\n".as_bytes(), base.as_bytes())
        .unwrap();
    assert!(both.merge.is_none(), "a person decides about the same place");
}

#[test]
fn addresses_are_written_anew_and_nothing_else() {
    let text = "![a.png](a.png \"a.png\") [t](<b c.md>) `a.png`\n\n<img src=\"a.png\">\n\n[r]: a.png\n";
    let mut d = Desk::open(text.as_bytes(), &[], None).unwrap();
    let list = vec![
        ("a.png".to_owned(), "new place/a.png".to_owned()),
        ("b c.md".to_owned(), "b.md".to_owned()),
    ];
    let c = d.command(MdRange::default(), &MdCommand::Addresses { list }).unwrap();
    d.steps(vec![step(c, false)]).unwrap();
    assert_eq!(
        d.text(),
        "![a.png](<new place/a.png> \"a.png\") [t](b.md) `a.png`\n\n<img src=\"new place/a.png\">\n\n[r]: <new place/a.png>\n"
    );
}

#[test]
fn a_formula_becomes_a_small_page() {
    let mut f = MdFormula {
        tex: "\\frac{a}{b}".into(),
        display: true,
        size: 16.0,
        colour: [0; 3],
    };
    let (pdf, drop) = ff_convert::markdown::desk::formula(&f).unwrap();
    assert!(pdf.starts_with(b"%PDF") && drop > 0.0);
    f.tex = "\\frac{a".into();
    let e = ff_convert::markdown::desk::formula(&f).unwrap_err().to_string();
    assert!(e.contains("line 1"), "{e}");
}

/// Ordinary text: chapters with paragraphs, lists, a table and code.
fn ordinary(size: usize) -> String {
    let mut out = String::from("---\ntitle: Report\n---\n\n# Report\n\n");
    let words = "The garden behind the house was quiet and the rain had stopped before **anyone** came to look at `it`";
    let mut n = 0;
    while out.len() < size {
        n += 1;
        out += &format!("## Chapter {n}\n\n");
        for k in 1..5 {
            out += &format!("{words}, {words}. See [chapter {k}](#chapter-{k}) or note {n}. {words}.\n\n");
        }
        out += &format!("- first {n}\n- second\n  - inside\n- [ ] third\n\n| Item | Price |\n|---|---:|\n| Tea {n} | 3.50 |\n| Milk | 1.20 |\n\n");
        if n % 5 == 0 {
            out += "```rust\nfn main() {\n    println!(\"hello\");\n}\n```\n\n";
        }
    }
    out
}
/// Prints how long typing takes in the engine: `cargo test --release -p ff-convert --test markdown_desk typing_is_timed -- --ignored --nocapture`.
#[test]
#[ignore = "measures time, for a release build"]
fn typing_is_timed() {
    for size in [100 << 10, 1 << 20, 10 << 20] {
        let text = ordinary(size);
        let start = std::time::Instant::now();
        let mut d = Desk::open(text.as_bytes(), &[], None).unwrap();
        let frame = d.frame();
        let open = start.elapsed();
        let mut dice = Dice(5);
        let mut all = vec![];
        let count = if size > 5 << 20 { 60 } else { 200 };
        for _ in 0..count {
            let p = frame.parts[dice.below(frame.parts.len())];
            let at = p[3] + dice.below((p[4] - p[3]) as usize) as u32;
            let c = MdChange {
                edits: vec![MdEdit {
                    range: MdRange { start: at, end: at },
                    text: "x".into(),
                }],
                selection: MdRange::default(),
            };
            let start = std::time::Instant::now();
            let r = d.steps(vec![step(c, false)]).unwrap();
            let sent = serde_json::to_vec(&r.0).unwrap().len();
            all.push((start.elapsed(), sent));
            d.steps(vec![MdStep::Undo]).unwrap();
        }
        all.sort();
        println!(
            "{} bytes: open {open:?}, median {:?}, p95 {:?}, worst {:?}",
            text.len(),
            all[count / 2],
            all[count * 95 / 100],
            all[count - 1]
        );
    }
}
