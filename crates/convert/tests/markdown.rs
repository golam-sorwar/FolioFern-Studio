//! What the Markdown engine promises to the editor, batches and exports.
use ff_convert::markdown::{source::Offsets, Document};
use ff_core::{MdBlockKind as Block, MdInlineKind as Kind, *};

fn open(s: &str) -> Document {
    Document::open(s.as_bytes(), Default::default()).unwrap()
}
fn kinds(d: &Document) -> Vec<String> {
    let name = |k: &Block| serde_json::to_value(k).unwrap()["type"].as_str().unwrap().to_owned();
    let deep = |i: usize| {
        let (mut n, mut at) = (0, d.tree().blocks[i].parent);
        while let Some(p) = at {
            (n, at) = (n + 1, d.tree().blocks[p as usize].parent);
        }
        n
    };
    let list = d.tree().blocks.iter().enumerate();
    list.map(|(i, b)| format!("{}{}", " ".repeat(deep(i)), name(&b.kind)))
        .collect()
}
fn codes(d: &Document) -> Vec<(&str, u32, u32)> {
    let all = d.tree().diagnostics.iter();
    all.map(|x| (x.code.as_str(), x.line, x.column)).collect()
}
/// Things every tree must hold, whatever the text.
fn sound(d: &Document) {
    let (t, text) = (d.tree(), d.text());
    let fits = |r: MdRange| {
        assert!(r.start <= r.end && text.get(r.at()).is_some(), "{r:?} in {text:?}");
    };
    for (i, b) in t.blocks.iter().enumerate() {
        fits(b.range);
        fits(b.content);
        assert!(b.range.holds(b.content), "{b:?} in {text:?}");
        assert!(b.next as usize > i && b.next as usize <= t.blocks.len());
        if let Some(p) = b.parent {
            let p = &t.blocks[p as usize];
            assert!(
                b.next <= p.next && p.range.start <= b.range.start,
                "{b:?} in {p:?} in {text:?}"
            );
        }
        for (k, n) in b.inlines.iter().enumerate() {
            fits(n.range);
            assert!(n.next as usize > k && n.next as usize <= b.inlines.len(), "{b:?}");
        }
    }
    let mut ids: Vec<u32> = t.blocks.iter().map(|b| b.id).collect();
    ids.sort_unstable();
    ids.dedup();
    assert_eq!(ids.len(), t.blocks.len(), "every block has a name of its own");
    t.diagnostics.iter().for_each(|x| fits(x.range));
    t.assets.iter().for_each(|x| fits(x.range));
    t.meta.iter().for_each(|x| (fits(x.range), fits(x.value)).0);
}

pub const MIXED: &str = "# Plan für Übersicht\n\n- one\n    1. deep **bold**\n    2. next\n- [x] done\n\n| Name | Sum |\n|:--|--:|\n| a \\| b | `x` |\n\n![A mark](img/my%20mark.png \"The mark\")\n\n```mermaid\nflowchart TD\n  A --> B\n```\n";

#[test]
fn a_mixed_document_becomes_a_tree_with_places() {
    let d = open(MIXED);
    sound(&d);
    assert_eq!(
        kinds(&d),
        [
            "heading",
            "list",
            " item",
            "  paragraph",
            "  list",
            "   item",
            "    paragraph",
            "   item",
            "    paragraph",
            " item",
            "  paragraph",
            "table",
            " row",
            "  cell",
            "  cell",
            " row",
            "  cell",
            "  cell",
            "figure",
            "extension"
        ]
    );
    let b = &d.tree().blocks;
    assert_eq!(&d.text()[b[0].content.at()], "Plan für Übersicht");
    assert!(matches!(&b[0].kind, Block::Heading { level: 1, anchor, setext: false } if anchor == "plan-für-übersicht"));
    assert!(matches!(b[9].kind, Block::Item { task: Some(true), tick: Some(t), .. } if &d.text()[t.at()] == "[x]"));
    assert_eq!(d.tree().assets[0].name, "my mark.png");
    assert_eq!(d.tree().assets[0].place, MdPlace::Local);
    let last = b.len() - 1;
    assert_eq!(d.code(last), "flowchart TD\n  A --> B\n");
    assert_eq!(d.code_place(last, 1, 2), d.text().find("A --> B").unwrap());
    assert_eq!(d.headings()[0].3, "Plan für Übersicht");
    // The page counts in other units and finds the same words.
    let s = d.snapshot(OffsetUnit::Utf16);
    let units: Vec<u16> = d.text().encode_utf16().collect();
    let same = |b: &MdBlock, a: &MdBlock| String::from_utf16_lossy(&units[a.range.at()]) == d.text()[b.range.at()];
    assert!(b.iter().zip(&s.blocks).all(|(b, a)| same(b, a)));
}

#[test]
fn every_file_is_written_back_byte_for_byte() {
    let samples = samples();
    assert!(samples.len() > 25);
    for s in &samples {
        for x in [MdExtensions::default(), MdExtensions::none()] {
            for text in [
                s.clone(),
                s.replace('\n', "\r\n"),
                s.replace('\n', "\r"),
                format!("\u{FEFF}{s}"),
            ] {
                let d = Document::open(text.as_bytes(), x.clone()).unwrap();
                sound(&d);
                assert_eq!(d.save().unwrap(), text.as_bytes());
                assert_eq!(d.text(), text.trim_start_matches('\u{FEFF}'));
            }
        }
    }
}
/// Every kind of syntax, and things no reader knows.
fn samples() -> Vec<String> {
    [
        MIXED,
        "",
        "\n\n  \n",
        "no end",
        "trailing  \nbreak\\\nend   ",
        "Setext\n======\n\nOther\n---\n",
        "# A\n# A\n## A-1\n# A\n",
        "---\ntitle: \"Bericht: eins\" # why\ntags: [a, b]\nauthors:\n  - Ada\n  - Bo\nodd:\n  deep: 1\n---\n\nText\n",
        "+++\ntitle = 'x'\n[table]\na = 1\n+++\nText",
        "---\n\nNot front matter\n\n---\n",
        "👩‍👩‍👧 **ভাষা বাংলা** *كلمة عربية* ~~漢字かな~~ ==重要== e\u{301}\n",
        "<!-- keep me -->\n\ntext <!-- inline --> more\n\n<!--\nmany\nlines -->\n",
        "```unknown-fence {weird=1}\n<<<>>>\n```\n\n~~~\ntilde\n~~~\n\n    indented\n\tcode\n",
        "```\nnever closed\n",
        "> quote\n> > nested\n> > - list\n> >\n> >       code\n> lazy\ncontinued\n",
        "> [!WARNING]- Take *care*\n> Body\n\n> [!note]\n> - a\n",
        ":::tip\nUnknown container\n:::\n",
        "Term\n: Meaning\n\n  More\n",
        "Text[^1] and[^long] and [^none].\n\n[^1]: Note\n[^long]: Many\n\n    paragraphs\n",
        "[a][ref] [b] [c](x.md 'T') <https://a.example> www.b.example, https://c.example/x_(y).\n\n[ref]: <my file.md> \"T\"\n[b]: #none\n[unused]: x\n",
        "[[Page#Part|name]] ![[pic.png]] [[Page]]\n",
        "$a^2$ costs $5 or $6\n\n$$\n\\frac{a}{b}\n$$ {#eq:one}\n\nSee @eq:one, @fig:none and [@key, p. 3; -@other].\n",
        "H~2~O x^2^ 2^10 and 3^4 a ~b c~ d ==a **b** c== x==1 and y==2 a == b\n",
        "| a | b |\n|---|\n| 1 | 2 |\n\n| a |\n|---|\n| 1 | lost |\n| |\n",
        "<table><tr><td>\n\n**x**\n\n</td></tr></table>\n\n<script>x()</script>\n<b onclick=x>y</b> <\n",
        "\\* \\==no\\== &amp; &copy; &#x41; &bogus;\n",
        "* * *\n___\n- - -\n",
        "Table: The numbers {#tbl:one}\n\n| a |\n|---|\n| 1 |\n",
        "1) one\n2) two\n\n7. seven\n1. eight\n\n+ x\n* y\n",
        "tab\tand\u{a0}no-break\u{200b}zero \u{0} nul \u{202e}bidi\n",
        "{{< shortcode >}} {% liquid %} @include(x) :smile:\n",
    ]
    .iter()
    .map(ToString::to_string)
    .collect()
}

#[test]
fn text_that_only_looks_like_a_sign_stays_literal() {
    let d = open("2^10 and 3^4, $5 and CA$6, x==1 and y==2, a == b, me@b.example, @nobody, ~a b~, C:\\PROGRA~1\\MICROS~2, ^_^ ~/a:~/b\n");
    let b = &d.tree().blocks[0];
    let odd: Vec<_> = b
        .inlines
        .iter()
        .filter(|n| !matches!(n.kind, Kind::Text | Kind::Citation { .. }))
        .collect();
    assert!(odd.is_empty(), "{odd:?}");
    let read: String = b.inlines.iter().map(|n| n.text.as_str()).collect();
    assert_eq!(read, d.text().trim_end());
    // Standard Markdown knows none of the additions.
    let s = "==a== ^b^ $c$ [[d]] [@e] www.f.example\n";
    let d = Document::open(s.as_bytes(), MdExtensions::none()).unwrap();
    assert!(d.tree().blocks[0].inlines.iter().all(|n| n.kind == Kind::Text));
}

#[test]
fn extended_signs_are_found_with_their_places() {
    let s = "==a **b**== H~2~O x^2^ [[Page|name]] see https://a.example/x_(y). [@one, p. 3; -@two] and @fig:map $x$[^n]\n\n[^n]: Note\n";
    let d = open(s);
    let find = |f: &dyn Fn(&Kind) -> bool| {
        let n = d.tree().blocks[0]
            .inlines
            .iter()
            .find(|n| f(&n.kind))
            .unwrap_or_else(|| panic!("{:#?}", d.tree().blocks[0]));
        &d.text()[n.range.at()]
    };
    assert_eq!(find(&|k| *k == Kind::Highlight), "==a **b**==");
    assert_eq!(find(&|k| *k == Kind::Lowered), "~2~");
    assert_eq!(find(&|k| *k == Kind::Raised), "^2^");
    assert_eq!(
        find(&|k| matches!(
            k,
            Kind::Link {
                form: MdLinkForm::Wiki,
                ..
            }
        )),
        "[[Page|name]]"
    );
    assert_eq!(
        find(&|k| matches!(
            k,
            Kind::Link {
                form: MdLinkForm::Bare,
                ..
            }
        )),
        "https://a.example/x_(y)"
    );
    assert_eq!(find(&|k| matches!(k, Kind::Reference { .. })), "@fig:map");
    assert_eq!(find(&|k| matches!(k, Kind::Maths { .. })), "$x$");
    assert_eq!(find(&|k| matches!(k, Kind::Note { number: 1, .. })), "[^n]");
    let Some(Kind::Citation { items, .. }) = d.tree().blocks[0]
        .inlines
        .iter()
        .map(|n| &n.kind)
        .find(|k| matches!(k, Kind::Citation { .. }))
    else {
        panic!()
    };
    assert_eq!(
        (items[0].key.as_str(), items[0].after.as_str(), items[1].bare),
        ("one", "p. 3", true)
    );
}

#[test]
fn containers_stay_as_they_are_beside_definitions() {
    let text = ":::note\nInside **bold**\n:::\n\nTerm\n: Meaning\n\n> :::x\n\n```\n:::\n```\n";
    let d = open(text);
    sound(&d);
    let shown = |b: &MdBlock| b.inlines.iter().map(|n| n.text.as_str()).collect::<String>();
    let all: Vec<String> = d.tree().blocks.iter().map(shown).filter(|t| !t.is_empty()).collect();
    assert_eq!(all, [":::noteInside bold:::", "Term", "Meaning", ":::x", ":::\n"]);
    assert_eq!(
        d.tree()
            .diagnostics
            .iter()
            .filter(|d| d.code == "container-kept")
            .count(),
        2
    );
    // A named caption is found, wherever it stands.
    let d = open("See @tbl:t.\n\nTable: Sums {#tbl:t}\n\n| a |\n|---|\n| 1 |\n");
    assert!(d.tree().diagnostics.is_empty(), "{:?}", d.tree().diagnostics);
}

#[test]
fn problems_are_reported_where_they_are() {
    let d = open("é [x][gone]\n\n![](https://a.example/p.png) ![](/etc/p.png)\n\n[y](#nowhere) z[^q]\n\n<iframe src=x></iframe>\n\n| a |\n|---|\n| 1 | lost |\n");
    assert_eq!(
        codes(&d),
        [
            ("reference-missing", 1, 3),
            ("picture-remote", 3, 1),
            ("picture-outside", 3, 30),
            ("link-target-missing", 5, 1),
            ("note-missing", 5, 16),
            ("html-left-out", 7, 1),
            ("table-cells-extra", 11, 4),
        ]
    );
}

#[test]
fn names_of_headings_are_predictable() {
    let d = open("# A b\n# A b\n# A b-1\n# Own {#mine}\n# বাংলা কথা\n# ???\n");
    let all = d.headings();
    let names: Vec<&str> = all.iter().map(|h| h.2).collect();
    assert_eq!(names, ["a-b", "a-b-1", "a-b-1-1", "mine", "বাংলা-কথা", "section-1"]);
}

#[test]
fn front_matter_keeps_what_it_does_not_understand() {
    let d =
        open("---\ntitle: \"A: b\" # why\ntags: [x, 'y z']\nauthors:\n  - Ada\n  - Bo\nodd:\n  deep: 1\n---\nText\n");
    let m = &d.tree().meta;
    let got: Vec<_> = m
        .iter()
        .map(|m| (m.key.as_str(), m.values.join("|"), m.simple))
        .collect();
    assert_eq!(
        got,
        [
            ("title", "A: b".into(), true),
            ("tags", "x|y z".into(), true),
            ("authors", "Ada|Bo".into(), false),
            ("odd", String::new(), false)
        ]
    );
    assert_eq!(&d.text()[m[0].value.at()], "\"A: b\"");
    assert_eq!(kinds(&open("---\n\nWords\n\n---\n")), ["rule", "paragraph", "rule"]);
}

#[test]
fn hostile_text_ends_soon_and_never_fails() {
    let many = |s: &str| s.repeat(20_000);
    let deep: String = (0..300).map(|i| " ".repeat(i * 2) + "- x\n").collect();
    for s in [
        many(">"),
        many("[["),
        many("*a "),
        many("=="),
        many("$"),
        many("`"),
        many("<a "),
        many("|"),
        many("![]("),
        many("{#"),
        many("^"),
        many("[^a]"),
        many("- "),
        many("<!--"),
        deep,
        many("\r"),
        many("| a "),
        many("[@"),
        many("www.a"),
    ] {
        let t = std::time::Instant::now();
        let d = open(&s);
        sound(&d);
        assert_eq!(d.save().unwrap(), s.as_bytes());
        assert!(t.elapsed().as_secs() < 20, "{:?} for {:?}", t.elapsed(), &s[..20]);
    }
    // The search for the end of the front matter stops inside a letter.
    for pad in 0..3 {
        open(&format!("---\n{}a: {}", "x".repeat(pad), "漢".repeat(400_000)));
    }
    let o = Offsets::new("");
    assert_eq!((o.utf16(5), o.byte(5), o.position(9)), (0, 0, (1, 1)));
}

#[test]
fn written_html_keeps_words_and_loses_what_acts() {
    let clean = |s: &str| {
        ff_convert::markdown::harmless(s, &mut |a| (a == "ok.png").then(|| "data:image/png;base64,AA".into()))
    };
    let (h, gone) = clean("<div align=center onclick=x()><img src=ok.png alt='a\"b'><img src=http://a/b.png alt=Gone><a href=JavaScript:x()>j</a><a href='https://a.example'>k</a></div><script>steal()</script><iframe src=x>q</iframe><p style='color:red;background:url(http://z)'>w</p><x-ref to=1>y</x-ref>");
    assert!(gone);
    for bad in [
        "onclick",
        "http://a",
        "JavaScript",
        "steal",
        "iframe",
        "url(",
        "x-ref",
        "q<",
    ] {
        assert!(!h.contains(bad), "{bad}: {h}");
    }
    for good in [
        "data:image/png;base64,AA",
        "a&quot;b",
        "Gone",
        "href=\"https://a.example\"",
        "color:red",
        ">w<",
        "y",
        "align=\"center\"",
    ] {
        assert!(h.contains(good), "{good}: {h}");
    }
    // Words between cells would not be shown, and what is open is closed.
    assert_eq!(clean("<table>lost<tr><td>x").0, "<table></table>lostx");
    assert_eq!(clean("a < b </div> <b>c").0, "a &lt; b  <b>c</b>");
    for s in [
        "<",
        "</",
        "<a",
        "<a href",
        "<a href=",
        "<a href='",
        "<!--",
        "<!",
        "<é>",
        "<a é=ü>",
        "<svg/>x",
        "<b/>",
    ] {
        clean(s);
    }
}
