//! What a published Markdown document looks like: its pages, tables, templates and other formats. With
//! QH_KEEP set, the files are left in that folder to be looked at.
use ff_convert::{
    markdown::{registry::Registry, web, word},
    markup, office,
};
use ff_core::{MarkdownOptions, MdDesign, MdTemplate, MdWide, Warning};
use ff_pdf::{Doc, Pdfium};

const A4: [f64; 3] = [595.28, 841.89, 56.0];

fn keep(name: &str, b: &[u8]) {
    if let Some(d) = std::env::var_os("QH_KEEP") {
        std::fs::write(std::path::Path::new(&d).join(name), b).unwrap();
    }
}
struct Made {
    pages: Vec<String>,
    sizes: Vec<(f32, f32)>,
    told: Vec<Warning>,
    bytes: Vec<u8>,
}
impl Made {
    fn says(&self, code: &str) -> &str {
        let w = self.told.iter().find(|w| w.code == code);
        w.map_or("", |w| w.detail.as_str())
    }
    /// The page something stands on, counted from 1.
    fn page(&self, words: &str) -> usize {
        let at = self.pages.iter().position(|p| p.contains(words));
        at.unwrap_or_else(|| panic!("{words} is missing")) + 1
    }
}
fn make(name: &str, src: &str, o: &MarkdownOptions, files: Vec<(String, Vec<u8>)>) -> Made {
    let mut beside = markup::Beside::default();
    beside.files.extend(files);
    let (bytes, told) = markup::markdown_to_pdf(src.as_bytes(), A4, o, &mut beside).unwrap();
    keep(&format!("{name}.pdf"), &bytes);
    let v = Pdfium::get().unwrap().open(bytes.clone(), None).unwrap();
    let pages = (0..v.pages).map(|p| v.text(p).unwrap().plain()).collect();
    let d = Doc::open(&bytes, None).unwrap();
    let size = |id| {
        let b = d.rect_of(d.d.get_dictionary(id).unwrap(), "MediaBox").unwrap();
        (b[2] as f32, b[3] as f32)
    };
    Made {
        pages,
        sizes: d.page_ids().into_iter().map(size).collect(),
        told,
        bytes,
    }
}
fn designed(d: MdDesign) -> MarkdownOptions {
    MarkdownOptions {
        design: d,
        ..Default::default()
    }
}
fn plain(name: &str, src: &str) -> Made {
    make(name, src, &MarkdownOptions::default(), vec![])
}
const LINE: &str = "Words that fill a paragraph so that pages come to their ends in the usual way. ";

fn report() -> String {
    let mut s = String::from("---\ntitle: The yearly report\nsubtitle: What was built\nauthor: A. Writer\ndate: 2026-05-04\nlang: en-GB\n---\n\n# The yearly report\n\n");
    for i in 1..=14 {
        s += &format!(
            "## Part {i}\n\n{}\n\n### Detail {i}\n\n{}\n\n",
            LINE.repeat(9),
            LINE.repeat(5)
        );
    }
    s
}

#[test]
fn a_report_has_a_cover_numbered_contents_and_running_lines() {
    let o = MarkdownOptions::template(MdTemplate::Report);
    let m = make("report", &report(), &o, vec![]);
    assert!(m.pages[0].contains("The yearly report") && m.pages[0].contains("What was built"));
    assert!(m.pages[0].contains("A. Writer") && !m.pages[0].contains("Part 1"));
    let n = m.pages.len();
    for i in [1, 7, 14] {
        // The contents name the page the heading is really on.
        let heading = m
            .pages
            .iter()
            .enumerate()
            .skip(2)
            .find(|(_, p)| p.contains(&format!("Part {i}\r")) || p.contains(&format!("Part {i}\n")));
        let page = heading.unwrap().0 + 1;
        let line = m.pages[1]
            .lines()
            .find(|l| l.starts_with(&format!("Part {i}")) && !l.starts_with(&format!("Part {i}0")))
            .unwrap();
        assert!(line.trim_end().ends_with(&page.to_string()), "{line} is on {page}");
    }
    assert!(m.pages[n - 1].contains(&n.to_string()), "{}", m.pages[n - 1]);
    assert!(!m.pages[n - 1].trim().is_empty());
    let d = Doc::open(&m.bytes, None).unwrap();
    assert_eq!(d.catalog().unwrap().get(b"Lang").unwrap().as_str().unwrap(), b"en-GB");
}
#[test]
fn every_template_gives_pages_with_all_words() {
    for t in MdTemplate::ALL {
        let src = "---\ntitle: Notes\nauthor: B. Author\n---\n\n# Notes\n\nText with `code` and [a link](https://a.example).[^1]\n\n| Name | Sum |\n|---|---|\n| a | 1.50 |\n| b | 12.00 |\n\nTable: Two rows\n\n```rust\nfn main() { let x = 1; } // end\n```\n\n> [!NOTE]\n> Mind this.\n\n[^1]: The note.\n\n## Second\n\n- one\n- two\n";
        let m = make(&format!("template-{t:?}"), src, &MarkdownOptions::template(t), vec![]);
        let all = m.pages.concat();
        for x in [
            "Notes",
            "12.00",
            "fn main() { let x = 1; } // end",
            "Mind this.",
            "The note.",
            "Second",
            "two",
        ] {
            assert!(all.contains(x), "{x} is missing in {t:?}: {all}");
        }
        assert!(m.pages.iter().all(|p| !p.trim().is_empty()));
    }
}
#[test]
fn a_heading_stays_with_its_text_and_no_page_is_left_empty() {
    // Whatever stands above, the heading never ends a page.
    for lines in 40..56 {
        let src = format!(
            "{}\n## Heading\n\n{}\n\n<!-- pagebreak -->\n",
            "word\n\n".repeat(lines / 2),
            LINE.repeat(6)
        );
        let m = plain("heading", &src);
        let at = m.page("Heading");
        assert!(
            m.pages[at - 1].contains("Heading\r\nWords") || m.pages[at - 1].contains("Heading\nWords"),
            "{lines}"
        );
        assert!(m.pages.iter().all(|p| !p.trim().is_empty()), "{lines}");
    }
}
#[test]
fn a_part_can_lie_on_its_side_between_upright_pages() {
    let src = "# One\n\nfirst\n\n## Wide {.landscape}\n\nsecond\n\n### Below\n\nthird\n\n## Back\n\nfourth\n\n<!-- landscape -->\n\nfifth\n\n<!-- portrait -->\n\nsixth\n";
    let m = plain("turned", src);
    let lies: Vec<bool> = m.sizes.iter().map(|s| s.0 > s.1).collect();
    assert_eq!(lies, [false, true, false, true, false]);
    for (i, w) in [
        ["first", "One"],
        ["second", "third"],
        ["fourth", "Back"],
        ["fifth", ""],
        ["sixth", ""],
    ]
    .iter()
    .enumerate()
    {
        assert!(w.iter().all(|w| m.pages[i].contains(w)), "{i}: {}", m.pages[i]);
    }
}
#[test]
fn long_code_keeps_its_indentation_and_every_sign() {
    let long = format!(
        "    call({})",
        (0..60).map(|i| format!("argument_{i}")).collect::<Vec<_>>().join(", ")
    );
    let mut src = format!("```python\ndef f():\n{long}\n    return 1\n```\n\n```\n");
    (0..150).for_each(|i| src += &format!("line {i} of a long block\n"));
    src += "```\n";
    let m = plain("code", &src);
    let all: String = m.pages.concat();
    let tight = |s: &str| s.chars().filter(|c| !c.is_whitespace()).collect::<String>();
    assert!(tight(&all).contains(&tight(&long)), "{all}");
    assert!((0..150).all(|i| all.contains(&format!("line {i} of a long block"))));
    assert!(m.pages.len() > 1 && m.says("md-overflow").is_empty(), "{:?}", m.told);
}
#[test]
fn numbers_of_a_table_stand_right_and_long_addresses_are_divided() {
    let address = "https://documents.example/archive/2026/reports/quarterly/the-very-long-name-of-a-file-that-does-not-end.html?with=query&and=more";
    let src = format!("| Item | Sum | Where |\n|---|---|---|\n| a | 1,250.00 | {address} |\n| b | -3.50 | {address} |\n| c | 100 | `some::very::long::path::to::a::function::that_is_long` |\n");
    let m = plain("addresses", &src);
    let tight: String = m.pages.concat().split_whitespace().collect();
    assert!(tight.contains(&address.replace(char::is_whitespace, "")), "{tight}");
    assert!(m.pages[0].contains("1,250.00"));
    assert!(m.says("md-overflow").is_empty());
    // No sign was added where a line ends.
    assert!(!m.pages.concat().contains('\u{200B}') && !m.pages.concat().contains('\u{FFFD}'));
}
fn wide(columns: usize, rows: usize, words: &str) -> String {
    let mut s = format!(
        "|{}\n|{}\n",
        (0..columns).map(|c| format!(" Heading{c} |")).collect::<String>(),
        "---|".repeat(columns)
    );
    for r in 0..rows {
        s += &format!(
            "|{}\n",
            (0..columns)
                .map(|c| if c == 0 {
                    format!(" Key{r} |")
                } else {
                    format!(" {words}{r}x{c} |")
                })
                .collect::<String>()
        );
    }
    s
}
#[test]
fn a_wide_table_turns_its_page_and_takes_its_heading_along() {
    let src = format!(
        "before\n\n## The table\n\n{}\nTable: Its caption\n\nafter\n",
        wide(11, 4, "word")
    );
    let m = plain("wide-turned", &src);
    assert_eq!(
        m.sizes.iter().map(|s| s.0 > s.1).collect::<Vec<_>>(),
        [false, true, false]
    );
    for w in ["The table", "Its caption", "word3x10"] {
        assert!(m.pages[1].contains(w), "{w}: {}", m.pages[1]);
    }
    assert!(m.pages[2].contains("after"));
    assert!(m.says("md-tables-fitted").contains("on its side"), "{:?}", m.told);
}
#[test]
fn a_very_wide_table_is_divided_and_repeats_its_first_column() {
    let m = plain("wide-divided", &wide(40, 5, "value"));
    let all = m.pages.concat();
    for r in 0..5 {
        for c in 1..40 {
            assert!(all.contains(&format!("value{r}x{c}")), "value{r}x{c}");
        }
    }
    assert!(all.matches("Key3").count() > 2);
    assert!(m.says("md-tables-fitted").contains("parts"), "{:?}", m.told);
    assert!(m.says("md-overflow").is_empty(), "{:?}", m.told);
    let o = designed(MdDesign {
        wide: MdWide::Shrink,
        ..Default::default()
    });
    let m = make("wide-shrunk", &wide(9, 2, "value"), &o, vec![]);
    assert!(m.sizes.iter().all(|s| s.0 < s.1));
    assert!(m.says("md-tables-fitted").contains("letters of"), "{:?}", m.told);
}
#[test]
fn a_long_table_repeats_its_heading_and_a_tall_row_goes_on() {
    let m = plain("long-table", &wide(3, 120, "v"));
    assert!(m.pages.len() > 2 && m.pages.iter().all(|p| p.contains("Heading1")));
    let src = format!(
        "| A | B |\n|---|---|\n| x | {} |\n| last | row |\n",
        (0..900).map(|i| format!("w{i}")).collect::<Vec<_>>().join(" ")
    );
    let m = plain("tall-row", &src);
    let all = m.pages.concat();
    assert!(m.pages.len() > 1);
    assert!((0..900).all(|i| all.contains(&format!("w{i}"))) && all.contains("last"));
}
#[test]
fn a_style_file_changes_the_look_and_what_it_must_not_do_is_named() {
    let css = b"h1{color:#ff0000}\nbody{position:fixed}\n@import url(http://a.example/x.css);\n".to_vec();
    let m = make(
        "styled",
        "# Red\n\ntext\n",
        &MarkdownOptions::default(),
        vec![("mine.css".into(), css)],
    );
    let told = m.says("md-style-ignored");
    assert!(told.contains("mine.css, line 2") && told.contains("line 3"), "{told}");
    let v = Pdfium::get().unwrap().open(m.bytes, None).unwrap();
    let t = v.render(0, 72.0).unwrap();
    assert!(t.pixels().any(|p| p[0] > 200 && p[1] < 60 && p[2] < 60));
}
#[test]
fn many_scripts_notes_and_broken_input_stay_whole() {
    let mut src = String::from("# عنوان المستند\n\nهذا نص عربي طويل مع 123 أرقام.\n\n## বাংলা অংশ\n\nএটি একটি বাংলা অনুচ্ছেদ যা দেখায় লেখা ঠিক আছে।\n\n## 漢字の部分\n\n");
    src += &"これは長い日本語の文章です。".repeat(30);
    src += "\n\n| اسم | عدد |\n|---|---|\n| أحمد | ١٢ |\n| ليلى | ٣٤ |\n\n";
    for i in 0..80 {
        src += &format!("Claim {i}.[^n{i}] {LINE}\n\n[^n{i}]: Source {i}. {LINE}\n\n");
    }
    src += "| broken | table\n|---\n<div><table><tr><td>open\n\n```never closed\ncode\n";
    let m = plain("scripts", &src);
    let all = m.pages.concat();
    assert!((0..80).all(|i| all.contains(&format!("Source {i}."))));
    // A note stands on the page of its claim.
    for i in [0, 20, 50, 79] {
        assert_eq!(m.page(&format!("Claim {i}.")), m.page(&format!("Source {i}.")), "{i}");
    }
    // Without a font for them the letters can't be shown, and that has to be said.
    let kana = "これは長い日本語";
    if ff_pdf::font::covering(kana, Default::default()).is_empty() {
        assert!(m.says("letters-missing").contains('長'), "{:?}", m.told);
    } else {
        assert!(all.contains(kana));
    }
    assert!(all.contains("code"));
}
#[test]
fn margins_and_sizes_that_leave_no_room_are_refused() {
    let o = designed(MdDesign {
        margins: Some([10.0, 300.0, 10.0, 300.0]),
        ..Default::default()
    });
    let mut b = markup::Beside::default();
    assert!(markup::markdown_to_pdf(b"text", A4, &o, &mut b).is_err());
    let o = designed(MdDesign {
        margins: Some([100.0, 60.0, 72.0, 90.0]),
        ..Default::default()
    });
    assert!(markup::markdown_to_pdf(b"text", A4, &o, &mut b).is_ok());
}

const EVERYTHING: &str = "---\ntitle: All of it\nauthor: C. Author\nlang: en\n---\n\n# All of it\n\n[TOC]\n\n## Words\n\nPlain, *slanted*, **bold**, ~~gone~~, ==marked==, `code`, H~2~O, x^2^ and [a link](https://a.example/x?a=1&b=2) to [Tables](#tables).[^n] Again.[^n]\n\n> A quote\n>\n> > in a quote\n\n1. first\n2. second\n    - inner\n        1. deep\n3. third\n\n7. seven\n8. eight\n\n- [x] done\n- [ ] open\n\n## Tables\n\n| Name | Sum |\n|:--|--:|\n| a \\| b | 1.5 |\n| `x` | **2** |\n\nTable: The sums\n\n<table><tr><th colspan=\"2\">Both</th></tr><tr><td rowspan=\"2\">Left</td><td>r1</td></tr><tr><td>r2</td></tr></table>\n\n## Code\n\n```rust\nfn main() {\n    let x = \"<b>\"; // end\n}\n```\n\n## Drawings\n\n```mermaid {caption=\"How it goes\"}\nflowchart LR\n  A[Start] --> B[End]\n```\n\nInline $a^2 + b^2$ and\n\n$$\\frac{a}{b}$$\n\n![A mark](img/my%20mark.png \"The mark\")\n\n<script>steal()</script><img src=\"https://far.example/x.png\" onerror=\"steal()\">\n\nعنوان عربي\n\n- - -\n\n[^n]: The *note* itself.\n";

fn picture() -> (String, Vec<u8>) {
    let img = image::RgbImage::from_fn(60, 30, |x, y| image::Rgb([(x * 4) as u8, (y * 8) as u8, 120]));
    let mut c = std::io::Cursor::new(vec![]);
    img.write_to(&mut c, image::ImageFormat::Png).unwrap();
    ("my mark.png".into(), c.into_inner())
}
fn harmless(page: &str) {
    // Shapes inside of a drawing name each other.
    let low = page.to_lowercase().replace("url(#", "");
    for x in [
        "<script",
        "onerror",
        "javascript:",
        "<iframe",
        "@import",
        "url(",
        "far.example/x.png\"",
    ] {
        assert!(!low.contains(x), "{x} is in the page");
    }
    // Whatever would be loaded is inside.
    let mut rest = page;
    while let Some(i) = rest.find(" src=\"") {
        rest = &rest[i + 6..];
        assert!(
            rest.starts_with("data:image/") || rest.starts_with("assets/"),
            "{}",
            &rest[..40]
        );
    }
}
#[test]
fn a_web_page_holds_everything_and_loads_nothing() {
    let d = markup::read_markdown(EVERYTHING.as_bytes(), &MarkdownOptions::default()).unwrap();
    let mut b = markup::Beside::default();
    b.files.push(picture());
    let (page, told) = web::to_html(&d, &MarkdownOptions::default(), &mut b).unwrap();
    keep("everything.html", &page);
    let page = String::from_utf8(page).unwrap();
    harmless(&page);
    for x in [
        "<title>All of it</title>",
        "lang=\"en\"",
        "<h2 id=\"tables\">",
        "href=\"#tables\"",
        "id=\"note-1\"",
        "href=\"#note-1\"",
        "href=\"#note-back-1\"",
        "type=\"checkbox\" disabled checked",
        "colspan=\"2\"",
        "<svg",
        "How it goes",
        "The mark",
        ">The sums<",
        "&lt;b&gt;",
        "https://a.example/x?a=1&amp;b=2",
        "Content-Security-Policy",
    ] {
        assert!(page.contains(x), "{x} is missing");
    }
    assert!(!page.contains("steal"));
    assert!(told.iter().any(|w| w.code == "active-content-removed"), "{told:?}");
    // The project's own reader of web pages finds the words again.
    let (pdf, _) = markup::html_built_in(page.as_bytes(), Some(A4), markup::Beside::default()).unwrap();
    let v = Pdfium::get().unwrap().open(pdf, None).unwrap();
    let t: String = (0..v.pages).map(|p| v.text(p).unwrap().plain()).collect();
    for x in ["All of it", "The sums", "How it goes", "The note itself.", "deep"] {
        assert!(t.contains(x), "{x}: {t}");
    }
}
#[test]
fn a_web_page_beside_its_files_names_them() {
    let d = markup::read_markdown(EVERYTHING.as_bytes(), &MarkdownOptions::default()).unwrap();
    let mut b = markup::Beside::default();
    let mark = picture();
    b.files.push(mark);
    let (files, _) = web::to_html_files(&d, "all", &MarkdownOptions::default(), &mut b).unwrap();
    assert_eq!(files[0].0, "all.html");
    assert_eq!(files.len(), 2);
    let page = String::from_utf8(files[0].1.clone()).unwrap();
    harmless(&page);
    assert!(page.contains(&format!("src=\"{}\"", files[1].0)));
    assert!(image::load_from_memory(&files[1].1).is_ok());
}
#[test]
fn a_document_leaves_with_the_files_it_uses() {
    let o = MarkdownOptions::default();
    let src = "\u{FEFF}# A\r\n\r\ntext  \r\n";
    let d = markup::read_markdown(src.as_bytes(), &o).unwrap();
    let (files, told) = web::to_bundle(&d, "a", &markup::Beside::default()).unwrap();
    // Without files not one byte is different.
    assert!(files.len() == 1 && files[0].1 == src.as_bytes() && told.is_empty());
    let src = "![m](img/my%20mark.png) ![m](<img/my mark.png>) [f](papers/plan.pdf#page=2) ![no](gone.png)\n\n![far](https://a.example/b.png)\n";
    let d = markup::read_markdown(src.as_bytes(), &o).unwrap();
    let mut b = markup::Beside::default();
    b.files.extend([
        picture(),
        ("plan.pdf".into(), b"%PDF".to_vec()),
        ("unused.txt".into(), vec![1]),
    ]);
    let (files, told) = web::to_bundle(&d, "a", &b).unwrap();
    let names: Vec<&str> = files.iter().map(|f| f.0.as_str()).collect();
    assert_eq!(names, ["a.md", "assets/my mark.png", "assets/plan.pdf"]);
    let text = String::from_utf8(files[0].1.clone()).unwrap();
    assert!(
        text.contains("assets/plan.pdf#page=2") && text.contains("assets/my"),
        "{text}"
    );
    assert!(
        told[0].detail.contains("gone.png") && !told[0].detail.contains("mark"),
        "{told:?}"
    );
}
#[test]
fn every_name_of_a_file_survives_the_way_into_a_bundle() {
    let src = "![1](<p/a b.png>) ![2](p/a%20b.png \"ti\") ![3][r] ![4](p/a(b).png) ![5](p/a\\(b\\).png) ![6](<p/ü ñ.png>)\n![7](p/c%23d.png) ![8](p/q%3F.png) ![9](p/100%25.png) ![10](p/e&f.png)\n<img src=\"p/e&amp;f.png\"> <img src=\"p/e&f.png\"> <img src='p/a b.png'>\n\n[r]: <p/a b.png> \"x\"\n";
    let names = [
        "a b.png",
        "a(b).png",
        "ü ñ.png",
        "c#d.png",
        "q?.png",
        "100%.png",
        "e&f.png",
    ];
    let d = markup::read_markdown(src.as_bytes(), &MarkdownOptions::default()).unwrap();
    let mut b = markup::Beside::default();
    b.files.extend(names.map(|n| (n.to_owned(), n.as_bytes().to_vec())));
    let (files, told) = web::to_bundle(&d, "a", &b).unwrap();
    assert!(told.is_empty() && files.len() == 8, "{told:?}");
    // Read again, every address leads to its file in the new folder.
    let again = markup::read_markdown(&files[0].1, &MarkdownOptions::default()).unwrap();
    let found: Vec<&str> = again.tree().assets.iter().map(|a| a.name.as_str()).collect();
    let text = String::from_utf8(files[0].1.clone()).unwrap();
    assert_eq!(found.len(), d.tree().assets.len(), "{text}");
    for (new, old) in again.tree().assets.iter().zip(&d.tree().assets) {
        assert!(
            new.address.starts_with("assets/") && new.name == old.name,
            "{new:?} {old:?}\n{text}"
        );
    }
    assert_eq!(text.matches("assets/").count(), 13, "{text}");
}
#[test]
fn files_of_the_same_name_are_told_apart_by_their_folders() {
    let colour = |c: [u8; 3]| {
        let mut b = std::io::Cursor::new(vec![]);
        let i = image::RgbImage::from_pixel(40, 40, image::Rgb(c));
        i.write_to(&mut b, image::ImageFormat::Png).unwrap();
        b.into_inner()
    };
    let files = || {
        vec![
            ("x/pic.png".to_owned(), colour([250, 0, 0])),
            ("y/pic.png".to_owned(), colour([0, 0, 250])),
        ]
    };
    let src = "![a](./x/pic.png)\n\n![b](y/pic.png)\n\n![c](z/pic.png)\n";
    let m = make("same-names", src, &MarkdownOptions::default(), files());
    let v = Pdfium::get()
        .unwrap()
        .open(m.bytes.clone(), None)
        .unwrap()
        .render(0, 72.0)
        .unwrap();
    let first = |r: usize, b: usize| {
        v.enumerate_pixels()
            .find(|(_, _, p)| p[r] > 200 && p[b] < 60 && p[1] < 60)
            .unwrap()
            .1
    };
    assert!(first(0, 2) < first(2, 0));
    assert_eq!(m.says("files-not-chosen"), "z/pic.png");
    let d = markup::read_markdown(src.as_bytes(), &MarkdownOptions::default()).unwrap();
    let b = markup::Beside {
        files: files(),
        ..Default::default()
    };
    let (made, _) = web::to_bundle(&d, "a", &b).unwrap();
    let text = String::from_utf8(made[0].1.clone()).unwrap();
    assert!(
        text.contains("(assets/x_pic.png)") && text.contains("(assets/y_pic.png)") && made.len() == 3,
        "{text}"
    );
}
#[test]
fn a_chosen_file_that_is_no_picture_is_named() {
    let files = vec![
        ("text.png".to_owned(), b"only words".to_vec()),
        ("cut.png".to_owned(), picture().1[..60].to_vec()),
    ];
    let src = "![a](text.png) ![b](cut.png)\n";
    let m = make("no-picture", src, &MarkdownOptions::default(), files.clone());
    assert_eq!(m.says("pictures-unreadable"), "text.png, cut.png", "{:?}", m.told);
    let d = markup::read_markdown(src.as_bytes(), &MarkdownOptions::default()).unwrap();
    let mut b = markup::Beside {
        files,
        ..Default::default()
    };
    let (_, told) = web::to_html(&d, &MarkdownOptions::default(), &mut b).unwrap();
    assert!(told.iter().any(|w| w.code == "pictures-unreadable"), "{told:?}");
}
#[test]
fn drawings_leave_one_by_one_as_vectors() {
    let src = "```mermaid\nflowchart LR\n A --> B\n```\n\n```mermaid\nnonsense here\n```\n\n```chart\ntype: bar\ndata:\n  - {x: a, y: 1}\n```\n";
    let d = markup::read_markdown(src.as_bytes(), &MarkdownOptions::default()).unwrap();
    let (all, told) = web::drawings(&d, 11.0, [480.0, 700.0], &markup::Beside::default()).unwrap();
    assert!(!all.is_empty());
    for s in &all {
        let s = std::str::from_utf8(s).unwrap();
        assert!(s.contains("<svg") && !s.replace("href=\"#", "").contains("href") && !s.contains("<script"));
    }
    assert!(told[0].detail.contains("line 7"), "{told:?}");
    let d = markup::read_markdown(b"# none\n", &MarkdownOptions::default()).unwrap();
    assert!(web::drawings(&d, 11.0, [480.0, 700.0], &markup::Beside::default()).is_err());
}

fn docx(name: &str, src: &str, o: &MarkdownOptions) -> (String, String, Vec<Warning>, Vec<u8>) {
    let d = markup::read_markdown(src.as_bytes(), o).unwrap();
    let mut b = markup::Beside::default();
    b.files.push(picture());
    let (bytes, told) = word::to_docx(&d, A4, o, &mut b, &Registry::standard()).unwrap();
    keep(&format!("{name}.docx"), &bytes);
    let mut z = zip::ZipArchive::new(std::io::Cursor::new(&bytes)).unwrap();
    let mut xml = String::new();
    std::io::Read::read_to_string(&mut z.by_name("word/document.xml").unwrap(), &mut xml).unwrap();
    // The project's own reader of Office files finds the words again.
    let (pdf, _) = office::built_in(&bytes, "docx", &Default::default()).unwrap();
    keep(&format!("{name}-docx.pdf"), &pdf);
    let v = Pdfium::get().unwrap().open(pdf, None).unwrap();
    let t = (0..v.pages).map(|p| v.text(p).unwrap().plain() + "\n").collect();
    (xml, t, told, bytes)
}
#[test]
fn a_document_for_word_processors_keeps_headings_lists_tables_and_notes() {
    let (xml, t, told, bytes) = docx("everything", EVERYTHING, &MarkdownOptions::default());
    for x in [
        "<w:pStyle w:val=\"Heading1\"/>",
        "<w:pStyle w:val=\"Heading2\"/>",
        "<w:numPr><w:ilvl w:val=\"2\"/>",
        "<w:tblHeader/>",
        "<w:gridSpan w:val=\"2\"/>",
        "<w:vMerge w:val=\"restart\"/>",
        "<w:pStyle w:val=\"Code\"/>",
        "<w:rStyle w:val=\"CodeChar\"/>",
        "<w:footnoteReference w:id=\"1\"/>",
        "<w:pStyle w:val=\"Caption\"/>",
        "asvg:svgBlip",
        "descr=\"A mark\"",
        "<w:bidi/>",
        "TOC \\o \"2-4\"",
        "PAGEREF _p",
        "w:anchor=\"_p",
    ] {
        assert!(xml.contains(x), "{x} is missing in {xml}");
    }
    assert!(!xml.contains("steal") && !xml.contains("<script"));
    for x in [
        "All of it",
        "slanted",
        "1. first",
        "deep",
        "a | b",
        "The sums",
        "Left",
        "How it goes",
        "The mark",
        "The note itself.",
        "let x = \"<b>\"; // end",
    ] {
        assert!(t.contains(x), "{x} is missing in {t}");
    }
    assert!(told.iter().any(|w| w.code == "active-content-removed"));
    let mut z = zip::ZipArchive::new(std::io::Cursor::new(&bytes)).unwrap();
    let names: Vec<String> = z.file_names().map(|n| n.unwrap().into_owned()).collect();
    let mut all = String::new();
    for n in names.iter().filter(|n| n.ends_with(".xml") || n.ends_with(".rels")) {
        std::io::Read::read_to_string(&mut z.by_name(n).unwrap(), &mut all).unwrap();
    }
    // Only what the document says about itself is in the file, and pictures come from inside.
    assert!(all.contains("<dc:title>All of it</dc:title>") && all.contains("<dc:creator>C. Author</dc:creator>"));
    assert!(!all.contains("dcterms") && !all.contains("Application") && !all.contains("lastModifiedBy"));
    assert!(!all.contains("image\" Target=\"http"));
}
#[test]
fn sections_covers_and_running_lines_reach_word_processors() {
    let src = report() + "## Wide {.landscape}\n\nturned\n\n## Last\n\nupright\n";
    let (xml, t, _, _) = docx("report", &src, &MarkdownOptions::template(MdTemplate::Report));
    assert_eq!(xml.matches("<w:sectPr>").count(), 4);
    assert_eq!(xml.matches("w:orient=\"landscape\"").count(), 1);
    assert!(xml.contains("<w:vAlign w:val=\"center\"/>") && xml.contains("w:headerReference"));
    assert!(t.contains("What was built") && t.contains("turned") && t.contains("upright"));
}
#[test]
fn broken_and_empty_documents_give_whole_files_or_an_error() {
    let o = MarkdownOptions::default();
    for (i, src) in [
        "- \n- | a |\n  |---|\n  | b |\n",
        "<table><tr><td rowspan=9 colspan=3>x<td>y<tr><td>z</table>\n<ul><li><table><tr><td><ul><li>deep",
        "<table></table>\n\ntext",
        "<a href=\"#x\"><p>block in link</p></a><h2>",
        "a\u{0}b\u{1F}c \u{202E}turned",
        "> - > - > - deep\n\n[x]: <javascript:alert(1)>\n\n[a][x]",
    ]
    .iter()
    .enumerate()
    {
        let (xml, _, _, _) = docx(&format!("odd-{i}"), src, &o);
        assert!(!xml.contains("javascript"));
    }
    let d = markup::read_markdown(b"", &o).unwrap();
    assert!(word::to_docx(&d, A4, &o, &mut Default::default(), &Registry::standard()).is_err());
    let (xml, _, told, _) = docx("very-wide", &wide(80, 2, "v"), &o);
    assert!(xml.contains("v1x79") && xml.matches("<w:tbl>").count() > 1, "{told:?}");
}

#[test]
fn merged_cells_stay_and_absurd_ones_do_not() {
    let html = |src: &str| {
        let d = markup::read_markdown(src.as_bytes(), &MarkdownOptions::default()).unwrap();
        let (b, _) = web::to_html(&d, &MarkdownOptions::default(), &mut markup::Beside::default()).unwrap();
        String::from_utf8(b).unwrap()
    };
    let row = "<tr><td colspan=\"3\" rowspan=\"2\">a</td><td>b</td></tr>";
    let made = html(&format!("<table>{}</table>\n", row.repeat(400)));
    assert_eq!(made.matches("colspan=\"3\" rowspan=\"2\"").count(), 400);
    let cell = "<td colspan=\"100000\" rowspan=\"100000\">c</td>";
    let made = html(&format!("<table><tr>{}</tr></table>\n", cell.repeat(900)));
    assert!(!made.contains("colspan") && made.matches("<td>c</td>").count() == 900);
}
