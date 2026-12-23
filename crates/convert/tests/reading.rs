//! The reading structure of a published document: what assistive programs read, and in which order.
use ff_convert::{markup, office};
use ff_core::{MarkdownOptions, MdDesign, MdWide};
use ff_pdf::{facts, Doc};
use lopdf::{content::Content, Object, ObjectId};
use std::collections::{HashMap, HashSet};

const A4: [f64; 3] = [595.28, 841.89, 56.0];

/// With QH_KEEP set, the files are left in that folder to be looked at.
fn made(name: &str, src: &str, o: &MarkdownOptions) -> Doc {
    let b = markup::markdown_to_pdf(src.as_bytes(), A4, o, &mut markup::Beside::default());
    let b = b.unwrap().0;
    if let Some(d) = std::env::var_os("QH_KEEP") {
        std::fs::write(std::path::Path::new(&d).join(format!("tags-{name}.pdf")), &b).unwrap();
    }
    let d = Doc::open(&b, None).unwrap();
    sound(&d);
    d
}
fn make(name: &str, src: &str) -> Doc {
    made(name, src, &MarkdownOptions::default())
}
/// Everything drawn is either decoration or belongs to one element, which the page finds back.
#[track_caller]
fn sound(d: &Doc) {
    let c = d.catalog().unwrap();
    let root = d.sub(c, "StructTreeRoot").unwrap();
    let dict = |id: ObjectId| d.d.get_dictionary(id).unwrap();
    assert!(d.sub(c, "MarkInfo").unwrap().get(b"Marked").unwrap().as_bool().unwrap());
    // What each element claims, from the top down.
    let mut claims: HashMap<(ObjectId, i64), ObjectId> = HashMap::new();
    let mut objects: HashMap<ObjectId, ObjectId> = HashMap::new();
    let mut todo = vec![root.get(b"K").unwrap().as_reference().unwrap()];
    let mut seen = HashSet::new();
    while let Some(id) = todo.pop() {
        assert!(seen.insert(id), "an element stands in two places");
        let e = dict(id);
        let own = e.get(b"Pg").and_then(Object::as_reference).ok();
        let kids = match e.get(b"K") {
            Ok(Object::Array(a)) => a.clone(),
            Ok(k) => vec![k.clone()],
            Err(_) => vec![],
        };
        for k in kids {
            match k {
                Object::Integer(n) => assert!(claims.insert((own.unwrap(), n), id).is_none()),
                Object::Dictionary(m) => {
                    let page = m.get(b"Pg").unwrap().as_reference().unwrap();
                    if let Ok(o) = m.get(b"Obj") {
                        objects.insert(o.as_reference().unwrap(), id);
                    } else {
                        let n = m.get(b"MCID").unwrap().as_i64().unwrap();
                        assert!(claims.insert((page, n), id).is_none());
                    }
                }
                Object::Reference(k) => {
                    assert_eq!(dict(k).get(b"P").unwrap().as_reference().unwrap(), id);
                    todo.push(k);
                }
                k => panic!("{k:?}"),
            }
        }
    }
    let nums = d
        .sub(root, "ParentTree")
        .unwrap()
        .get(b"Nums")
        .unwrap()
        .as_array()
        .unwrap();
    let parents: HashMap<i64, &Object> = nums.chunks(2).map(|n| (n[0].as_i64().unwrap(), &n[1])).collect();
    let mut found = 0;
    for page in d.page_ids() {
        let p = dict(page);
        assert_eq!(p.get(b"Tabs").unwrap().as_name().unwrap(), b"S");
        let own = d
            .get(parents[&p.get(b"StructParents").unwrap().as_i64().unwrap()])
            .as_array()
            .unwrap();
        let (mut open, mut deep, mut text): (Option<bool>, usize, bool) = (None, 0, false);
        for o in Content::decode(&d.page_content(page).unwrap()).unwrap().operations {
            match o.operator.as_str() {
                "BMC" => {
                    assert!(open.is_none() && !text && o.operands[0].as_name().unwrap() == b"Artifact");
                    (open, deep) = (Some(false), 0);
                }
                "BDC" => {
                    assert!(open.is_none() && !text);
                    let n = o.operands[1].as_dict().unwrap().get(b"MCID").unwrap().as_i64().unwrap();
                    let e = own[n as usize].as_reference().unwrap();
                    assert_eq!(claims.get(&(page, n)), Some(&e));
                    found += 1;
                    (open, deep) = (Some(true), 0);
                }
                "EMC" => {
                    assert!(open.take().is_some() && deep == 0 && !text);
                }
                "q" => deep += 1,
                "Q" if open.is_some() => deep -= 1,
                "BT" => text = true,
                "ET" => text = false,
                "TJ" | "Tj" | "Do" | "S" | "f" | "B" | "sh" => assert!(open.is_some(), "{} outside", o.operator),
                _ => {}
            }
        }
        assert!(open.is_none());
        for a in p.get(b"Annots").and_then(Object::as_array).into_iter().flatten() {
            let id = a.as_reference().unwrap();
            let Ok(n) = dict(id).get(b"StructParent") else { continue };
            assert_eq!(parents[&n.as_i64().unwrap()], &Object::Reference(objects[&id]));
        }
    }
    assert_eq!(found, claims.len());
}
/// Each element on a line of its own: how deep it is, its role and its words.
fn tree(d: &Doc) -> String {
    let line = |t: ff_core::TagFact| {
        let alt = t.alt.map(|a| format!(" ({a})")).unwrap_or_default();
        format!("{}{} {}{alt}\n", ".".repeat(t.depth), t.role, t.text)
    };
    facts::tags(d).into_iter().map(line).collect()
}
#[track_caller]
fn has(all: &str, part: &str) {
    assert!(all.contains(&format!("{part}\n")), "missing:\n{part}\nin:\n{all}");
}
fn count(all: &str, role: &str) -> usize {
    let is = |l: &&str| l.trim_start_matches('.').split(' ').next() == Some(role);
    all.lines().filter(is).count()
}

#[test]
fn every_part_of_a_document_has_its_role() {
    let src = "---\ntitle: Report\nlang: en-GB\n---\n\n# Report\n\n[TOC]\n\n## First part\n\nSome *soft* words with `code`, a [link](https://a.example) and $x^2$.\n\n- one\n- two\n  1. inner\n\n> A quote.\n\n```rust\nlet a = 1;\nlet b = 2;\n```\n\nTerm\n: What it means\n\n| Name | Count |\n| --- | --- |\n| Apple | 3 |\n\nTable: Fruit {#tbl:fruit}\n\n![A red dot](data:image/png;base64,iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mP8z8DwHwAFBQIAX8jx0gAAAABJRU5ErkJggg==){width=40}\n\n---\n\n```mermaid\nflowchart LR\nA[Start] --> B[End]\n```\n\n$$a+b$$\n";
    let d = make("all", src);
    let t = tree(&d);
    assert!(t.starts_with("Document Report"), "{t}");
    has(
        &t,
        ".H1 Report\n.TOC First part 1\n..TOCI First part 1\n...Link First part",
    );
    has(
        &t,
        ".P Some soft words with code , a link and x 2 .\n..Code code\n..Link link\n..Formula x 2 (x^2)",
    );
    has(
        &t,
        ".L • one • two 1. inner\n..LI • one\n...Lbl •\n...LBody one\n....P one",
    );
    has(&t, "....L 1. inner\n.....LI 1. inner\n......Lbl 1.\n......LBody inner");
    has(&t, ".BlockQuote A quote.\n..P A quote.");
    has(
        &t,
        "..Code let a = 1; let b = 2;\n...Span let a = 1;\n...Span let b = 2;",
    );
    has(&t, "..LI Term What it means\n...Lbl Term\n...LBody What it means");
    has(
        &t,
        "..THead Name Count\n...TR Name Count\n....TH Name\n....TH Count\n..TBody Apple 3\n...TR Apple 3\n....TD Apple\n....TD 3",
    );
    has(&t, ".Caption Table 1: Fruit");
    has(&t, "Figure  (A red dot)");
    assert!(t.lines().any(|l| l.starts_with(".Figure Start End (")), "{t}");
    has(&t, ".P a + b\n..Formula a + b (a+b)");
    let said = facts::issues(&d);
    assert!(said.is_empty(), "{said:?}");
}

#[test]
fn an_element_over_several_pages_is_one_and_its_heading_is_read_once() {
    let long = (0..900).map(|i| format!("w{i}")).collect::<Vec<_>>().join(" ");
    let t = tree(&make("over", &format!("{long}\n\n```\n{}```\n", "line\n".repeat(120))));
    assert_eq!((count(&t, "P"), count(&t, "Code"), count(&t, "Span")), (2, 1, 120));
    let rows: String = (0..90).map(|i| format!("| row{i} | {i} |\n")).collect();
    let t = tree(&make("table", &format!("| Head | n |\n|---|---|\n{rows}")));
    assert_eq!(
        (count(&t, "Table"), count(&t, "THead"), count(&t, "TH"), count(&t, "TR")),
        (1, 1, 2, 91)
    );
    let at = |w: &str| t.find(&format!("TD {w}\n")).unwrap_or_else(|| panic!("{w}"));
    assert!((1..90).all(|i| at(&format!("row{}", i - 1)) < at(&format!("row{i}"))));
}
fn wide() -> String {
    let row = |f: &dyn Fn(usize) -> String| format!("| {} |\n", (0..16).map(f).collect::<Vec<_>>().join(" | "));
    let mut s = row(&|c| format!("Heading{c}")) + &row(&|_| "---".into());
    for r in 0..3 {
        s += &row(&|c| format!("value{r}x{c}"));
    }
    s
}
#[test]
fn a_divided_table_is_read_as_the_one_it_is() {
    let o = MarkdownOptions {
        design: MdDesign {
            wide: MdWide::Divide,
            ..Default::default()
        },
        ..Default::default()
    };
    let t = tree(&made("divided", &wide(), &o));
    assert_eq!(
        (count(&t, "Table"), count(&t, "TR"), count(&t, "TH"), count(&t, "TD")),
        (1, 4, 16, 48)
    );
    let cells: Vec<&str> = t.lines().filter_map(|l| l.split("TD ").nth(1)).collect();
    let want: Vec<String> = (0..48).map(|i| format!("value{}x{}", i / 16, i % 16)).collect();
    assert_eq!(cells, want);
    assert!(!t.contains("Columns"), "{t}");
    let t = tree(&make("turned", &wide()));
    assert_eq!((count(&t, "Table"), count(&t, "TD")), (1, 48));
}
#[test]
fn writing_from_the_right_is_read_as_it_was_written() {
    let src = "# \u{5E9}\u{5DC}\u{5D5}\u{5DD} \u{5E2}\u{5D5}\u{5DC}\u{5DD}\n\n\u{645}\u{631}\u{62D}\u{628}\u{627} \u{628}\u{643}\u{645} in \u{627}\u{644}\u{643}\u{62A}\u{627}\u{628}\n\n| \u{5D0}\u{5D7}\u{5EA} | \u{5E9}\u{5EA}\u{5D9}\u{5D9}\u{5DD} |\n|---|---|\n| \u{5E9}\u{5DC}\u{5D5}\u{5E9} | \u{5D0}\u{5E8}\u{5D1}\u{5E2} |\n";
    let t = tree(&make("right", src));
    has(&t, ".H1 \u{5E9}\u{5DC}\u{5D5}\u{5DD} \u{5E2}\u{5D5}\u{5DC}\u{5DD}");
    has(
        &t,
        ".P \u{645}\u{631}\u{62D}\u{628}\u{627} \u{628}\u{643}\u{645} in \u{627}\u{644}\u{643}\u{62A}\u{627}\u{628}",
    );
    let t2 = tree(&make(
        "bengali",
        "\u{9A6}\u{9C7}\u{996}\u{9BE}\u{9AF}\u{9BC} \u{9B2}\u{9C7}\u{996}\u{9BE}\n",
    ));
    has(
        &t2,
        ".P \u{9A6}\u{9C7}\u{996}\u{9BE}\u{9AF}\u{9BC} \u{9B2}\u{9C7}\u{996}\u{9BE}",
    );
    let first = t.find("TH \u{5D0}\u{5D7}\u{5EA}").unwrap();
    assert!(first < t.find("TH \u{5E9}\u{5EA}\u{5D9}\u{5D9}\u{5DD}").unwrap());
}
#[test]
fn notes_are_read_behind_the_text_that_mentions_them() {
    let two = tree(&make("notes2", "One[^a].\n\n[^a]: See[^b].\n[^b]: Two.\n"));
    has(
        &two,
        ".P One 1 .\n..Reference 1\n.Note 1 See 2 .\n..P 1 See 2 .\n.Note 2 Two.\n..P 2 Two.",
    );
    let t = tree(&make("notes", "One[^a] word.\n\nNext.\n\n[^a]: What is *meant*.\n"));
    has(
        &t,
        ".P One 1 word.\n..Reference 1\n.Note 1 What is meant.\n..P 1 What is meant.\n.P Next.",
    );
}
#[test]
fn covers_and_running_lines_keep_the_order_and_office_files_get_no_structure() {
    let o = MarkdownOptions {
        contents: true,
        design: MdDesign {
            cover: true,
            header: "{title}||{section}".into(),
            footer: "|{page} / {pages}|".into(),
            ..Default::default()
        },
        ..Default::default()
    };
    let t = tree(&made(
        "cover",
        "---\ntitle: The Cover\n---\n\n# One\n\ntext\n\n# Two\n\nmore\n",
        &o,
    ));
    assert_eq!(t.matches("The Cover").count(), 2, "{t}");
    has(&t, ".TOC One 3 Two 3\n..TOCI One 3\n...Link One");
    assert!(!t.contains("/ "), "{t}");
    let rtf = b"{\\rtf1 Hello}";
    let (b, _) = office::built_in(rtf, "rtf", &Default::default()).unwrap();
    let d = Doc::open(&b, None).unwrap();
    assert!(facts::tags(&d).is_empty() && !d.catalog().unwrap().has(b"MarkInfo"));
}
