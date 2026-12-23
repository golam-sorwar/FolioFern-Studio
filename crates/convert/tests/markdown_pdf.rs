//! Markdown files as PDFs. With QH_KEEP set, the files are left in that folder to be looked at.
use ff_convert::{markup, office::sniff};
use ff_core::{MarkdownOptions, Warning};
use ff_pdf::{Doc, Pdfium};

const A4: [f64; 3] = [595.28, 841.89, 56.0];

fn picture(w: u32, h: u32) -> Vec<u8> {
    let img = image::RgbImage::from_fn(w, h, |x, y| {
        let mark = (x as i32 - y as i32).abs() < 6 || (x + y) as i32 - w as i32 == 0;
        image::Rgb(if mark { [200, 40, 40] } else { [225, 235, 250] })
    });
    let mut c = std::io::Cursor::new(vec![]);
    img.write_to(&mut c, image::ImageFormat::Png).unwrap();
    c.into_inner()
}
fn make(name: &str, src: &[u8], options: &MarkdownOptions) -> (Vec<u8>, String, Vec<Warning>) {
    make_with(name, src, options, vec![("my mark.png".into(), picture(180, 90))])
}
fn make_with(
    name: &str,
    src: &[u8],
    options: &MarkdownOptions,
    files: Vec<(String, Vec<u8>)>,
) -> (Vec<u8>, String, Vec<Warning>) {
    let mut beside = markup::Beside::default();
    beside.files.extend(files);
    let (b, w) = markup::markdown_to_pdf(src, A4, options, &mut beside).unwrap();
    if let Some(d) = std::env::var_os("QH_KEEP") {
        std::fs::write(std::path::Path::new(&d).join(format!("{name}.pdf")), &b).unwrap();
    }
    let v = Pdfium::get().unwrap().open(b.clone(), None).unwrap();
    let t = (0..v.pages).map(|p| v.text(p).unwrap().plain() + "\n").collect();
    (b, t, w)
}
fn said<'a>(w: &'a [Warning], code: &str) -> Option<&'a str> {
    w.iter().find(|w| w.code == code).map(|w| w.detail.as_str())
}

#[test]
fn a_mixed_document_becomes_pages_with_its_picture_and_marked_source() {
    let src = "# Plan für Übersicht\n\nWords with *slant*, **weight**, ~~old~~, `code` and [a link](https://a.example).\n\n- one\n    1. deep **bold**\n    2. next\n- [x] done\n- three\n\n  second paragraph\n\n| Name | Sum |\n|:--|--:|\n| a \\| b | `x` |\n| বাংলা | 漢字 |\n\n![A mark](img/my%20mark.png \"The mark\")\n\n```d2\nflowchart TD\n  A --> B\n```\n\n> A quote\n\n```rust\nfn main() {}\n```\n\n![Far](https://a.example/far.png)\n";
    let (b, t, w) = make("mixed", src.as_bytes(), &MarkdownOptions::default());
    for x in [
        "Plan für Übersicht",
        "1. deep bold",
        "2. next",
        "[x] done",
        "second paragraph",
        "a | b",
        "The mark",
        "A --> B",
        "shown as its source",
        "A quote",
        "fn main() {}",
        "[Far]",
    ] {
        assert!(t.contains(x), "{x} is missing in {t}");
    }
    assert!(!t.contains("```") && !t.contains("**") && !t.contains(":--"));
    assert!(said(&w, "md-drawings-as-source").unwrap().contains("line 20"), "{w:?}");
    assert!(said(&w, "files-not-chosen").unwrap().contains("far.png"));
    let d = Doc::open(&b, None).unwrap();
    assert_eq!(d.page_ids().len(), 1);
    // The title is known to readers, and the link leads somewhere.
    let leads = |o: &lopdf::Object| {
        let to = o.as_dict().ok()?.get(b"A").ok()?.as_dict().ok()?.get(b"URI").ok()?;
        to.as_str().ok().map(|s| s == b"https://a.example")
    };
    assert!(d.d.objects.values().any(|o| leads(o) == Some(true)));
}

#[test]
fn words_of_a_script_are_not_printed() {
    let src = "a <script>steal(1)</script> b <video src=x> c\n\nshown\n";
    let (_, t, w) = make("script", src.as_bytes(), &MarkdownOptions::default());
    assert!(
        !t.contains("steal") && t.contains("b") && t.contains("c") && t.contains("shown"),
        "{t}"
    );
    assert!(said(&w, "active-content-removed").is_some());
}

#[test]
fn a_page_is_the_same_with_every_line_end_and_mark() {
    let src = "# One\n\n- a\n- b\n\n    code\n\ntext  \nbreak\n";
    let one = make("ends", src.as_bytes(), &MarkdownOptions::default()).1;
    let crlf = src.replace('\n', "\r\n");
    let mut wide = vec![0xFF, 0xFE];
    wide.extend(crlf.encode_utf16().flat_map(u16::to_le_bytes));
    for (i, b) in [crlf.clone().into_bytes(), format!("\u{FEFF}{src}").into_bytes(), wide]
        .iter()
        .enumerate()
    {
        assert_eq!(make("ends-2", b, &MarkdownOptions::default()).1, one, "{i}");
    }
    let (_, t, w) = make("western", b"caf\xE9 \x80 5", &MarkdownOptions::default());
    assert!(t.contains("café € 5") && said(&w, "md-encoding-guessed").is_some());
}

#[test]
fn contents_numbers_notes_and_names_reach_the_pages() {
    let mut src = String::from("---\ntitle: The report\nauthor: Ada Example\n---\n\n# Report\n\n[TOC]\n\n");
    for i in 1..5 {
        src += &format!(
            "## Part {i}\n\nSee note[^{i}] and [part 2](#part-2) and @fig:mark.\n\n{}\n\n",
            "Many words fill this page. ".repeat(110)
        );
    }
    src += "![Words](my%20mark.png){#fig:mark width=50%}\n\nTable: Sums {#tbl:s}\n\n| a |\n|---|\n| 1 |\n\nTerm\n: Meaning\n\n> [!warning] Take care\n> Body\n\nH~2~O and x^2^ and ==seen==.\n\n[^1]: First note\n[^2]: Second\n[^3]: Third\n[^4]: Fourth\n";
    let (b, t, w) = make("report", src.as_bytes(), &MarkdownOptions::default());
    for x in [
        "Part 4",
        "First note",
        "Figure 1: Words",
        "and Figure 1.",
        "Table 1: Sums",
        "Meaning",
        "Take care",
        "H2O",
    ] {
        assert!(t.contains(x), "{x} is missing in {t}");
    }
    assert!(!t.contains("[^") && !t.contains("[TOC]") && !t.contains("@fig"));
    let d = Doc::open(&b, None).unwrap();
    assert!(d.page_ids().len() >= 3);
    let info = ff_pdf::inspect::info(&d).unwrap();
    assert_eq!(
        (info.title.as_deref(), info.author.as_deref()),
        (Some("The report"), Some("Ada Example"))
    );
    assert!(format!("{:?}", info.outline).contains("Part 4"), "{:?}", info.outline);
    assert!(w.iter().all(|w| w.code == "letters-missing"), "{w:?}");
}

#[test]
fn a_picture_and_its_words_stand_where_the_document_says() {
    let left = |side: &str| {
        let src = format!("![Words](my%20mark.png){{#fig:a width=20% align={side}}}\n");
        let (b, ..) = make(&format!("side-{side}"), src.as_bytes(), &MarkdownOptions::default());
        let t = Pdfium::get().unwrap().open(b, None).unwrap().text(0).unwrap();
        t.chars[0].1.x
    };
    let (l, c, r) = (left("left"), left("center"), left("right"));
    assert!(l + 50.0 < c && c + 50.0 < r, "{l} {c} {r}");
}

#[test]
fn a_long_table_repeats_its_heading_and_keeps_every_cell() {
    let mut src = String::from("| No | Name | Address |\n|--:|:--|---|\n");
    for i in 0..200 {
        src += &format!("| {i} | row-{i} | https://a.example/a/very/long/address/that/goes/on/{i} |\n");
    }
    let (b, t, _) = make("table", src.as_bytes(), &MarkdownOptions::default());
    let pages = Doc::open(&b, None).unwrap().page_ids().len();
    assert_eq!(t.matches("Address").count(), pages);
    for i in 0..200 {
        assert!(t.contains(&format!("row-{i}")), "{i}");
    }
}

#[test]
fn files_with_a_markdown_name_are_known_in_every_case_and_encoding() {
    for n in ["a.md", "A.MD", "a.Markdown", "README.MDOWN"] {
        assert_eq!(sniff(b"# x", n), Some("md"), "{n}");
        assert_eq!(sniff(b"caf\xE9", n), Some("md"), "{n}");
        assert_eq!(sniff(b"\xFF\xFE#\0", n), Some("md"), "{n}");
        assert_eq!(sniff(b"a\0b\x01", n), None, "{n}");
    }
}

#[test]
fn formulas_code_and_sources_are_set_and_mistakes_are_placed() {
    let src = r#"# Formulas

Inline $E = mc^2$ and $\\frac{a}{b}$, $\\alpha_i \\le \\beta^{2n}$, costs $5 or $6.

$$
x = \\frac{-b \\pm \\sqrt{b^2 - 4ac}}{2a}
$$ {#eq:root}

$$\\sum_{i=1}^{n} i = \\frac{n(n+1)}{2} \\qquad \\int_0^\\infty e^{-x^2}\\,dx = \\frac{\\sqrt{\\pi}}{2}$$

$$
A = \\begin{pmatrix} 1 & 0 \\\\ 0 & \\cos\\theta \\end{pmatrix}, \\quad
f(x) = \\begin{cases} x^2 & \\text{if } x > 0 \\\\ 0 & \\text{otherwise} \\end{cases}
$$

```math
\\begin{aligned}
(a+b)^2 &= a^2 + 2ab + b^2 \\\\
 &\\ge \\left( \\frac{\\hat{a}}{\\vec{b}} \\right)^{3}
\\end{aligned}
```

See @eq:root and [@knuth, p. 3; @group] and @knuth [p. 4]. Unknown [@nobody].

$$
a + \\nope{b}
$$

```rust
fn main() { // start
    let s = "text"; /* 42 */ let n = 42;
}
```
"#
    .replace("\\\\", "\\");
    let bib = "@book{knuth, author={Donald E. Knuth}, title={The Art}, year=1997, publisher={Press}}\n@misc{group, author={{The Group}}, title={Report}, year=2020}";
    let files = || vec![("a.bib".to_owned(), bib.as_bytes().to_vec())];
    let (_, t, w) = make_with("maths", src.as_bytes(), &MarkdownOptions::default(), files());
    for x in [
        "(1)",
        "See (1)",
        "(Knuth, 1997, p. 3; The Group, 2020)",
        "[@nobody]",
        "\\nope{b}",
        "References",
        "The Art.",
        "costs $5 or $6",
        "// start",
    ] {
        assert!(t.contains(x), "{x} is missing in {t}");
    }
    assert!(!t.contains("\\frac") && !t.contains("\\begin"), "{t}");
    let line = src.lines().position(|l| l.contains("nope")).unwrap() + 1;
    let said_ = said(&w, "md-formulas-as-source").unwrap();
    assert!(said_.contains(&format!("line {line}, column 5")), "{said_}");
    assert!(said(&w, "md-not-found").unwrap().contains("@nobody"));
    let numbers = "---\ncitation-style: numeric\n---\n\nA [@group] and [@knuth].\n";
    let (_, t, _) = make_with("numbers", numbers.as_bytes(), &MarkdownOptions::default(), files());
    assert!(t.contains("A [1] and [2]") && t.contains("[2] Knuth, D. E."), "{t}");
}

#[test]
fn a_drawing_gets_its_caption_and_a_mistake_names_its_line() {
    let src = "# Plan\n\n```mermaid {caption=\"How it goes\"}\nflowchart LR\n  A[Begin here] -->|then| B{Ready?}\n```\n\nText after.\n\n> ```mermaid\n> flowchart TD\n>   A --> \n> ```\n\n```mermaid\nflowchart TD\n  A --> B[open\n```\n";
    let (_, t, w) = make("drawing", src.as_bytes(), &MarkdownOptions::default());
    for x in ["Begin here", "then", "Ready?", "How it goes", "Text after."] {
        assert!(t.contains(x), "{x} is missing in {t}");
    }
    assert!(!t.contains("flowchart LR") && t.contains("B[open"), "{t}");
    let m = said(&w, "md-drawing-failed").unwrap();
    assert!(
        m.contains("line 12: Flowchart") && m.contains("line 17: Flowchart: “]” is missing"),
        "{m}"
    );
}

#[test]
fn a_large_drawing_is_named_turned_or_divided() {
    let wide: String = (0..30).map(|i| format!("  A --> B{i}[Box number {i}]\n")).collect();
    let page = |wish: &str| {
        let src = format!("```mermaid {{{wish}}}\nflowchart TD\n{wide}```\n");
        make(
            &format!("large-{}", wish.replace('=', "-")),
            src.as_bytes(),
            &MarkdownOptions::default(),
        )
    };
    let (_, t, w) = page("fit=page");
    assert!(t.contains("Box number 29"));
    assert!(said(&w, "md-drawing-small").unwrap().contains("fit=tiles"), "{w:?}");
    let (b, t, w) = page("fit=tiles");
    assert!(said(&w, "md-drawing-small").is_none(), "{w:?}");
    assert!(
        t.contains("Row 1 of 1, column 8 of 8") && t.contains("Box number 29"),
        "{t}"
    );
    assert!(Doc::open(&b, None).unwrap().page_ids().len() < 8);
    let (b, _, _) = page("fit=turn");
    // Turned letters read upwards.
    let v = Pdfium::get().unwrap().open(b, None).unwrap();
    let words = v.text(0).unwrap().words();
    assert!(words.iter().any(|w| w.area.h > w.area.w), "{words:?}");
}

#[test]
fn every_kind_of_drawing_reaches_the_pages() {
    let mut src = String::new();
    let all = ff_convert::markdown::templates::all();
    for (i, t) in all.iter().enumerate() {
        src += &format!(
            "```{} {{caption=\"Drawing {i} here\" data=table}}\n{}```\n\n",
            t.language, t.source
        );
    }
    let files = vec![
        ("data.csv".to_owned(), b"name,amount\nOne,3141\nTwo,2718\n".to_vec()),
        (
            "places.csv".to_owned(),
            b"name,longitude,latitude\nHere,5,45\n".to_vec(),
        ),
        (
            "outline.geojson".to_owned(),
            br#"{"type":"Polygon","coordinates":[[[0,40],[10,40],[10,50],[0,40]]]}"#.to_vec(),
        ),
    ];
    let (b, t, w) = make_with("drawings", src.as_bytes(), &MarkdownOptions::default(), files);
    assert!(w.is_empty(), "{w:?}");
    for (i, own) in all.iter().enumerate() {
        assert!(t.contains(&format!("Drawing {i} here")), "{}", own.name);
    }
    // One word out of each group, and a number that stands only in a table.
    for x in [
        "Take the bus",
        "Prepare food",
        "Order desks",
        "Books lent",
        "Rain on an island",
        "3141",
        "Database",
    ] {
        assert!(t.contains(x), "{x}");
    }
    // Drawings are lines and words, not pictures.
    let d = Doc::open(&b, None).unwrap();
    let picture = |o: &lopdf::Object| {
        o.as_stream().is_ok_and(|s| {
            s.dict
                .get(b"Subtype")
                .and_then(|t| t.as_name())
                .is_ok_and(|n| n == b"Image")
        })
    };
    assert!(!d.d.objects.values().any(picture));
}
