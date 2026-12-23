//! Reading only the changed part gives the same tree as reading everything.
use ff_convert::markdown::Document;
use ff_core::*;

const WHOLE: &str = include_str!("made/mixed.markdown");
/// Text that changes what stands around it, or refers to something far away.
const PIECES: [&str; 46] = [
    "a",
    " ",
    "\n",
    "\n\n",
    "x\ny",
    "# ",
    "## Use\n",
    "---\n",
    "\n---\n",
    "===\n",
    "- ",
    "\n- b\n",
    "  ",
    "    ",
    "\t",
    "1. ",
    "> ",
    "\n> [!note] x\n",
    "```\n",
    "```rust\n",
    "~~~",
    "|",
    "| a | b |\n|---|--:|\n| 1 | 2 |\n",
    "\\|",
    "*",
    "**",
    "`",
    "[",
    "]",
    "[site]",
    "[^one]",
    "[^new]",
    "\n[^new]: later\n",
    "\n[site]: /other\n",
    "![p](q.png)",
    "(",
    "<",
    "<div>",
    "</div>\n",
    "<!--",
    "-->",
    "\n: meaning\n",
    "Table: words {#tab:a}\n",
    "$$\n",
    ":::\n",
    "é漢👩‍👩‍👧\r\n",
];

struct Dice(u64);
impl Dice {
    fn roll(&mut self, n: usize) -> usize {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        (self.0 % n.max(1) as u64) as usize
    }
}
fn plain(d: &Document) -> MdTree {
    let mut t = d.tree().clone();
    t.blocks.iter_mut().for_each(|b| b.id = 0);
    t
}
fn place(text: &str, at: usize) -> usize {
    (0..=at).rev().find(|i| text.is_char_boundary(*i)).unwrap_or(0)
}

#[test]
fn a_part_reads_the_same_as_the_whole() {
    let (mut parts, mut all) = (0, 0);
    // FF_SEEDS=5000 looks for rare differences for some minutes.
    let seeds = std::env::var("FF_SEEDS")
        .ok()
        .and_then(|s| s.parse().ok())
        .unwrap_or(120u64);
    // The last one ends a list with a definition right before other text, which few seeds do.
    for seed in (1..=seeds).chain([1801]) {
        let mut dice = Dice(seed.wrapping_mul(0x9E37_79B9_7F4A_7C15));
        // Some documents have no front matter, some are long enough for places far from every edge.
        let text = match seed % 3 {
            0 => WHOLE.to_owned(),
            1 => WHOLE.splitn(3, "---\n").last().unwrap().repeat(3),
            _ => WHOLE.to_owned() + &WHOLE.splitn(3, "---\n").last().unwrap().repeat(4),
        };
        let mut d = Document::open(text.as_bytes(), MdExtensions::default()).unwrap();
        for step in 0..60 {
            let text = d.text().to_owned();
            let mut edits = vec![];
            let mut from = place(&text, dice.roll(text.len()));
            for _ in 0..1 + dice.roll(8) / 6 {
                let len = [0, 0, 0, 1, 2, 5, 40, 300][dice.roll(8)];
                let to = place(&text, (from + len).min(text.len())).max(from);
                let new = if len > 2 && dice.roll(2) == 0 {
                    ""
                } else {
                    PIECES[dice.roll(PIECES.len())]
                };
                edits.push(MdEdit {
                    range: MdRange::new(from, to),
                    text: new.into(),
                });
                from = place(&text, (to + dice.roll(400)).min(text.len()));
                if from < to {
                    break;
                }
            }
            let c = MdChange {
                edits,
                selection: MdRange::default(),
            };
            let was = d.clone();
            let a = d.apply(&c).unwrap();
            all += 1;
            parts += !a.whole as usize;
            let full = Document::open(d.source().save().unwrap().as_slice(), MdExtensions::default()).unwrap();
            let (x, y) = (plain(&d), plain(&full));
            if x != y {
                let at = x.blocks.iter().zip(&y.blocks).position(|(a, b)| a != b);
                panic!(
                    "seed {seed}, step {step}, {c:?}\nbefore: {:?}\npart: {:?}\nfull: {:?}\n{:?}\n{:?}\n{:?}\n{:?}",
                    &text[place(&text, (c.edits[0].range.start as usize).saturating_sub(120))
                        ..place(&text, (c.edits[0].range.end as usize + 120).min(text.len()))],
                    at.map(|i| &x.blocks[i]),
                    at.map(|i| &y.blocks[i]),
                    x.diagnostics.iter().zip(&y.diagnostics).find(|(a, b)| a != b),
                    x.definitions.iter().zip(&y.definitions).find(|(a, b)| a != b),
                    x.assets.iter().zip(&y.assets).find(|(a, b)| a != b),
                    (x.blocks.len(), y.blocks.len(), x.diagnostics.len(), y.diagnostics.len()),
                );
            }
            let mut ids: Vec<u32> = d.tree().blocks.iter().map(|b| b.id).collect();
            ids.sort_unstable();
            ids.dedup();
            assert_eq!(ids.len(), d.tree().blocks.len(), "a name is used once");
            // Whatever looks different now is named.
            for b in &d.tree().blocks {
                if a.touched.contains(&b.id) {
                    continue;
                }
                let old = was
                    .tree()
                    .blocks
                    .iter()
                    .find(|o| o.id == b.id)
                    .expect("a block that was there");
                assert_eq!(
                    (&old.kind_plain(), &was.text()[old.range.at()]),
                    (&b.kind_plain(), &d.text()[b.range.at()])
                );
            }
        }
    }
    assert!(parts * 2 > all, "only {parts} of {all} changes were read in part");
}

trait Plain {
    fn kind_plain(&self) -> String;
}
impl Plain for MdBlock {
    /// What a reader sees of its kind and its notes, without places.
    fn kind_plain(&self) -> String {
        let kind = match &self.kind {
            MdBlockKind::Item { task, .. } => format!("{task:?}"),
            k => format!("{k:?}"),
        };
        let notes = self
            .inlines
            .iter()
            .filter(|n| matches!(n.kind, MdInlineKind::Note { .. }));
        kind + &notes.map(|n| format!("{:?}", n.kind)).collect::<String>()
    }
}
