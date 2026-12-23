//! Commands and changes: only the bytes a person meant are touched.
use ff_convert::markdown::{
    edit::{difference, over, preview, together, History},
    Document,
};
use ff_core::{MdBlockKind as Block, MdChange, MdCommand as Do, MdEdit, MdExtensions, MdRange, OffsetUnit};

fn open(s: &str) -> Document {
    Document::open(s.as_bytes(), MdExtensions::default()).unwrap()
}
/// `«` and `»` mark the selection, before and after.
fn marked(s: &str) -> (String, MdRange) {
    let a = s.find('«').unwrap();
    let t = s.replacen('«', "", 1);
    let b = t.find('»').unwrap();
    (t.replacen('»', "", 1), MdRange::new(a, b))
}
fn run(s: &str, c: &Do) -> String {
    let (text, at) = marked(s);
    let change = open(&text).command(at, c).unwrap();
    let mut out = preview(&text, &change).unwrap();
    out.insert(change.selection.end as usize, '»');
    out.insert(change.selection.start as usize, '«');
    out
}
fn change(edits: &[(usize, usize, &str)]) -> MdChange {
    let one = |e: &(usize, usize, &str)| MdEdit {
        range: MdRange::new(e.0, e.1),
        text: e.2.into(),
    };
    MdChange {
        edits: edits.iter().map(one).collect(),
        selection: MdRange::default(),
    }
}

#[test]
fn signs_go_around_words_and_come_off_again() {
    for (c, before, after) in [
        (Do::Strong, "a «word» b", "a **«word»** b"),
        (Do::Emphasis, "a «word» b", "a *«word»* b"),
        (Do::Strike, "a «word» b", "a ~~«word»~~ b"),
        (Do::Highlight, "a «word» b", "a ==«word»== b"),
        (Do::Code, "a «word» b", "a `«word»` b"),
        (Do::Strong, "**ভাষা** «বাংলা 👩‍👩‍👧»", "**ভাষা** **«বাংলা 👩‍👩‍👧»**"),
        (Do::Strong, "- «one»\r\n- two\r\n", "- **«one»**\r\n- two\r\n"),
        (Do::Strong, "| a | «b» |\n|---|---|\n", "| a | **«b»** |\n|---|---|\n"),
        (Do::Emphasis, "**«both»**", "***«both»***"),
        (Do::Code, "«a`b»", "``«a`b»``"),
    ] {
        assert_eq!(run(before, &c), after);
        assert_eq!(run(after, &c), before, "{c:?} is taken off again");
    }
    // Room at the ends stays outside, or it would not be read as formatting.
    assert_eq!(run("a« word »b", &Do::Strong).replace(['«', '»'], ""), "a **word** b");
    // An empty selection gets a pair to write between, and one inside words finds their signs.
    assert_eq!(run("a «» b", &Do::Strong), "a **«»** b");
    assert_eq!(run("a **wo«»rd** b", &Do::Strong), "a wo«»rd b");
    // Several paragraphs each get their own.
    assert_eq!(
        run("«one\n\ntwo»", &Do::Strong).replace(['«', '»'], ""),
        "**one**\n\n**two**"
    );
    // What was formatted in part is formatted as a whole.
    assert_eq!(run("«a **b** c»", &Do::Strong).replace(['«', '»'], ""), "**a b c**");
    // A sign is never put into the middle of another part.
    assert_eq!(
        run("x «a *b» c* d", &Do::Strong).replace(['«', '»'], ""),
        "x **a *b c*** d"
    );
    // Code and comments are left alone.
    assert_eq!(run("```\n«x»\n```\n", &Do::Strong), "```\n«x»\n```\n");
}

#[test]
fn lines_become_headings_lists_and_quotes_and_back() {
    for (c, before, after) in [
        (Do::Heading { level: 2 }, "«»Title\n\nText\n", "## «»Title\n\nText\n"),
        (Do::Heading { level: 1 }, "### «»Title ###\n", "# «»Title ###\n"),
        (Do::Heading { level: 0 }, "## «»Title\r\n", "«»Title\r\n"),
        (Do::Heading { level: 2 }, "«»Title\n=====\n", "«»Title\n-----\n"),
        (Do::Heading { level: 3 }, "«»Title\n=====\nText", "### «»Title\nText"),
        (Do::Heading { level: 2 }, "«»two\nlines\n", "## «»two lines\n"),
    ] {
        assert_eq!(run(before, &c), after, "{c:?}");
    }
    let plain = |s: &str, c: &Do| run(s, c).replace(['«', '»'], "");
    for (c, before, after) in [
        (Do::Bullets, "«one\r\ntwo»\r\nthree", "- one\r\n- two\r\nthree"),
        (Do::Numbers, "«one\n\ntwo»\n", "1. one\n\n2. two\n"),
        (Do::Tasks, "«one\ntwo»", "- [ ] one\n- [ ] two"),
        (Do::Quote, "«one\n\ntwo»\n", "> one\n>\n> two\n"),
    ] {
        assert_eq!(plain(before, &c), after);
        let (text, _) = marked(before);
        let whole = format!("«{}»", after.trim_end_matches("\r\nthree"));
        let back = plain(&(whole + if after.ends_with("three") { "\r\nthree" } else { "" }), &c);
        assert_eq!(back, text, "{c:?} is taken off again");
    }
    // One kind of list becomes another, inside a quote too.
    assert_eq!(plain("«- one\n- two»\n", &Do::Numbers), "1. one\n2. two\n");
    assert_eq!(plain("> «- one\n> - two»\n", &Do::Tasks), "> - [ ] one\n> - [ ] two\n");
    // One box is ticked, not those inside the item; several change together.
    let list = "- [ ] a«»\n    - [x] b\n- [ ] c\n";
    assert_eq!(plain(list, &Do::ToggleTask), "- [x] a\n    - [x] b\n- [ ] c\n");
    assert_eq!(plain("«- [x] a\n- [ ] c»\n", &Do::ToggleTask), "- [x] a\n- [x] c\n");
    assert_eq!(plain("«- [x] a\n- [X] c»\n", &Do::ToggleTask), "- [ ] a\n- [ ] c\n");
}

#[test]
fn links_and_front_matter_are_written_so_that_they_are_read_again() {
    let to = |t: &str| Do::Link { to: t.into() };
    assert_eq!(
        run("a «word» b", &to("https://a.example")),
        "a [«word»](https://a.example) b"
    );
    assert_eq!(
        run("a [wo«»rd](old \"T\") b", &to("my file.md")),
        "a [wo«»rd](<my file.md> \"T\") b"
    );
    assert!(open("[a]\n\n[a]: x\n").command(MdRange::new(1, 1), &to("y")).is_err());
    assert!(open("a").command(MdRange::new(0, 1), &to("x\ny")).is_err());

    let set = |s: &str, k: &str, v: &str| {
        let d = open(s);
        let c = d
            .command(
                MdRange::default(),
                &Do::Meta {
                    key: k.into(),
                    value: v.into(),
                },
            )
            .unwrap();
        let out = preview(s, &c).unwrap();
        let m = open(&out)
            .tree()
            .meta
            .iter()
            .find(|m| m.key == k)
            .unwrap()
            .values
            .clone();
        assert_eq!(m, [v], "{out}");
        out
    };
    let own = "---\ntitle: Old # why\nodd:\n  deep: 1\n---\nText\n";
    assert_eq!(set(own, "title", "New"), own.replace("Old", "New"));
    assert_eq!(
        set(own, "author", "Ada"),
        own.replace("  deep: 1\n", "  deep: 1\nauthor: Ada\n")
    );
    assert_eq!(
        set("Text\r\n", "title", "A: b"),
        "---\r\ntitle: \"A: b\"\r\n---\r\n\r\nText\r\n"
    );
    set("+++\na = 1\n[t]\nb = 2\n+++\n", "title", "say \"x\" \\ #");
    for v in ["yes", "007", " x ", "- a", "'q'", "#x", "{a", "a: b", "漢字"] {
        set("---\ntitle: x\n---\n", "title", v);
    }
    let odd = Do::Meta {
        key: "odd".into(),
        value: "1".into(),
    };
    assert!(open(own).command(MdRange::default(), &odd).is_err());
}

#[test]
fn a_change_with_several_parts_is_taken_back_as_one() {
    let text = "\u{FEFF}# One\r\n\r\ntwo two\r\n";
    let mut d = Document::open(text.as_bytes(), MdExtensions::default()).unwrap();
    let mut h = History::default();
    assert!(h.undo(&mut d).unwrap().is_none());
    let steps = [change(&[(9, 12, "2"), (13, 16, "2")]), change(&[(2, 5, "First")])];
    let both = together(d.text(), &steps).unwrap();
    h.make(&mut d, &both).unwrap();
    h.make(&mut d, &change(&[(0, 0, "x")])).unwrap();
    assert_eq!(d.text(), "x# First\r\n\r\n2 2\r\n");
    h.undo(&mut d).unwrap();
    h.undo(&mut d).unwrap();
    assert_eq!(d.save().unwrap(), text.as_bytes());
    h.redo(&mut d).unwrap();
    assert_eq!(d.save().unwrap(), "\u{FEFF}# First\r\n\r\n2 2\r\n".as_bytes());
    // Something new cannot be followed by what was taken back.
    h.make(&mut d, &change(&[(0, 0, "y")])).unwrap();
    assert!(h.redo(&mut d).unwrap().is_none());
    // Wrong places change nothing.
    let mut turned = change(&[(4, 5, "")]);
    turned.edits[0].range = MdRange { start: 5, end: 4 };
    assert!(h.make(&mut d, &turned).is_err());
    let now = d.text().to_owned();
    for bad in [change(&[(0, 999, "")]), change(&[(3, 5, ""), (4, 6, "")])] {
        assert!(h.make(&mut d, &bad).is_err());
    }
    let mut e = open("é");
    assert!(e.apply(&change(&[(1, 2, "")])).is_err());
    assert_eq!(d.text(), now);
}

#[test]
fn blocks_keep_their_names_when_others_change() {
    let mut d = open("# One\n\nfirst\n\nsecond\n\n- a\n- b\n");
    let id = |d: &Document, words: &str| {
        let b = &d.tree().blocks;
        b.iter().find(|b| d.text()[b.content.at()].trim() == words).unwrap().id
    };
    let (one, second, b) = (id(&d, "One"), id(&d, "second"), id(&d, "b"));
    let a = d.apply(&change(&[(7, 7, "new\n\n")])).unwrap();
    assert_eq!((id(&d, "One"), id(&d, "second"), id(&d, "b")), (one, second, b));
    let fresh = id(&d, "new");
    assert!(a.touched.contains(&fresh) && !a.touched.contains(&second) && !a.touched.contains(&one));
    // Another level is another look of the same block.
    let c = d.command(MdRange::new(3, 3), &Do::Heading { level: 3 }).unwrap();
    let a = d.apply(&c).unwrap();
    assert_eq!((id(&d, "One"), a.touched), (one, vec![one]));
    // A name is never given twice.
    d.apply(&change(&[(0, d.text().len(), "")])).unwrap();
    d.apply(&change(&[(0, 0, "x\n\ny\n")])).unwrap();
    assert!(d.tree().blocks.iter().all(|x| x.id > fresh));
}

#[test]
fn a_change_from_outside_moves_the_own_one_or_asks() {
    let text = "one two three four\n";
    let own = change(&[(8, 13, "3")]);
    let first = change(&[(0, 3, "1111"), (14, 18, "4")]);
    let now = preview(text, &first).unwrap();
    assert_eq!(
        preview(&now, &over(&own, &first.edits).unwrap()).unwrap(),
        "1111 two 3 4\n"
    );
    assert!(over(&own, &change(&[(10, 11, "x")]).edits).is_none());
    assert!(over(&change(&[(4, 4, "a")]), &change(&[(4, 4, "b")]).edits).is_none());
    // The parts in which two versions differ are found by their lines.
    let (a, b) = ("a\nb\nc\nd é\ne\n", "a\nb\nx\nc\nd è\ne\n");
    let c = MdChange {
        edits: difference(a, b),
        selection: MdRange::default(),
    };
    assert_eq!(preview(a, &c).unwrap(), b);
    assert_eq!(c.edits.len(), 2);
    assert_eq!(c.edits[1].text, "è");
}

#[test]
fn the_page_counts_in_its_own_units() {
    let text = "👩‍👩‍👧 é word\n";
    let d = open(text);
    let from = text[..text.find("word").unwrap()].encode_utf16().count();
    let c = d
        .command_in(OffsetUnit::Utf16, MdRange::new(from, from + 4), &Do::Strong)
        .unwrap();
    assert_eq!(c.edits[0].range, MdRange::new(from, from));
    assert_eq!(c.edits[1].range, MdRange::new(from + 4, from + 4));
    assert_eq!(c.selection, MdRange::new(from + 2, from + 6));
}

/// Small steps of a fixed sequence, so a failure can be repeated.
struct Dice(u64);
impl Dice {
    fn roll(&mut self, below: usize) -> usize {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        (self.0 % below.max(1) as u64) as usize
    }
}
#[test]
fn random_commands_touch_nothing_else_and_are_all_taken_back() {
    const START: [&str; 4] = [
        "# Title\r\n\r\nSome **bold** and *slanted ~~text~~* here.\r\n\r\n- [ ] a\r\n    - b `x`\r\n- [x] c\r\n\r\n> quote\r\n> more\r\n",
        "| a | b |\n|:--|--:|\n| 1 \\| 2 | [x](y) |\n\n```mermaid\nflowchart TD\n A --> B\n```\n\n<!-- keep -->\nend",
        "---\ntitle: ভাষা\n---\n\nবাংলা **লেখা** كلمة عربية 漢字かな 👩‍👩‍👧 e\u{301}\n\nTitle\n===\n\n[^1]: note\n",
        "\u{FEFF}==a== $x^2$ [[page]] <b>html</b>  \nbreak\\\nlast\n\n:::odd\nkept\n:::\n",
    ];
    let bits = [
        "x", "*", "**", "\n", "\r\n", "`", "漢", "👩", "- ", "> ", "|", "[", "](", "$", "<", "#", " ", "~~", "```\n",
        "",
    ];
    let mut dice = Dice(0x9E37_79B9_7F4A_7C15);
    for (n, start) in START.iter().cycle().take(24).enumerate() {
        let mut d = open(start);
        let mut h = History::default();
        for step in 0..30 {
            let text = d.text().to_owned();
            let whole = |i: usize| (0..=i).rev().find(|i| text.is_char_boundary(*i)).unwrap();
            let a = whole(dice.roll(text.len() + 1));
            let b = whole((a + dice.roll(24)).min(text.len())).max(a);
            let at = MdRange::new(a, b);
            let c = match dice.roll(14) {
                0 => Do::Strong,
                1 => Do::Emphasis,
                2 => Do::Strike,
                3 => Do::Highlight,
                4 => Do::Code,
                5 => Do::Link { to: "a b.md".into() },
                6 => Do::Heading {
                    level: dice.roll(7) as u8,
                },
                7 => Do::Bullets,
                8 => Do::Numbers,
                9 => Do::Tasks,
                10 => Do::Quote,
                11 => Do::ToggleTask,
                _ => {
                    let s = bits[dice.roll(bits.len())];
                    h.make(&mut d, &change(&[(a, b, s)])).unwrap();
                    assert_eq!(d.text(), format!("{}{s}{}", &text[..a], &text[b..]));
                    continue;
                }
            };
            // A command may refuse, and then nothing has changed.
            let Ok(change) = d.command(at, &c) else { continue };
            let made = h.make(&mut d, &change).unwrap();
            // Every byte between the parts of the change is where it was.
            let mut from = 0;
            let mut now = 0;
            for (e, r) in change.edits.iter().zip(&made.back.edits) {
                let (s, z) = (e.range.start as usize, r.range.start as usize);
                assert_eq!(text[from..s], d.text()[now..z], "{n}/{step} {c:?}");
                (from, now) = (e.range.end as usize, r.range.end as usize);
            }
            assert_eq!(text[from..], d.text()[now..]);
            let removed: usize = change.edits.iter().map(|e| e.range.end - e.range.start).sum::<u32>() as usize;
            let signs = |t: &str| t.chars().all(|c| "*~=`[]()<>#-+_. \t\r\nxX0123456789|".contains(c));
            let gone: String = change.edits.iter().map(|e| &text[e.range.at()]).collect();
            assert!(
                removed < 200 && (signs(&gone) || matches!(c, Do::Link { .. })),
                "{n}/{step} {c:?} removes {gone:?}"
            );
            assert!(d.text().is_char_boundary(change.selection.start as usize));
            assert!(d.text().is_char_boundary(change.selection.end as usize));
            // The tree is the one a new reading gives, but for the names.
            let again = Document::open(&d.save().unwrap(), MdExtensions::default()).unwrap();
            let kinds = |d: &Document| {
                d.tree()
                    .blocks
                    .iter()
                    .map(|b| (b.kind.clone(), b.range))
                    .collect::<Vec<(Block, MdRange)>>()
            };
            assert_eq!(kinds(&d), kinds(&again));
            let mut ids: Vec<u32> = d.tree().blocks.iter().map(|b| b.id).collect();
            ids.sort_unstable();
            assert!(ids.windows(2).all(|w| w[0] < w[1]), "a name was given twice");
        }
        let all = MdChange {
            edits: difference(open(start).text(), d.text()),
            selection: MdRange::default(),
        };
        assert_eq!(preview(open(start).text(), &all).unwrap(), d.text());
        while h.undo(&mut d).unwrap().is_some() {}
        assert_eq!(d.save().unwrap(), start.as_bytes());
    }
}
