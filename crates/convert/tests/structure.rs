//! What a reader finds in the converted files: structure, and every word exactly once.
use ff_convert::*;
use ff_core::*;
use std::process::Command;

const DOC: &str = "<html><body style='font-family:Liberation Serif;font-size:11pt'>
<h1 style='font-size:20pt'>River survey</h1>
<p>The survey measured water at twelve sites, and <b>every site</b> was visited twice, so that the <i>figures</i> can be compared with those of earlier years. More is on <a href='https://example.org/river?a=1&amp;b=2'>the project page</a> for everybody.</p>
<h2 style='font-size:15pt'>What was found</h2>
<ol start='3'><li>Measure the river</li><li>Record the height</li></ol>
<p>Between the lists stands a paragraph that is long enough to be running text on its own line.</p>
<ul><li>Levels rose<ul><li>mostly in spring</li></ul></li><li>Paths need repair</li></ul>
<table border=1 cellspacing=0 cellpadding=4 width='100%'><tr><th rowspan=2>Site</th><th colspan=2>Levels</th></tr><tr><th>Spring</th><th>Autumn</th></tr><tr><td>North &lt;A&gt;</td><td>00123</td><td>980.25</td></tr><tr><td>South</td><td>75.00</td><td>=1+1</td></tr></table>
<p>Closing words after the table end this page.</p></body></html>";

fn python(code: &str, files: &[(&str, &[u8])]) -> String {
    let dir = tempfile::tempdir().unwrap();
    for (n, b) in files {
        std::fs::write(dir.path().join(n), b).unwrap();
    }
    let o = Command::new("python3")
        .args(["-I", "-X", "utf8", "-W", "error::UserWarning", "-c", code])
        .arg(dir.path())
        .output()
        .unwrap();
    assert!(o.status.success(), "{}", String::from_utf8_lossy(&o.stderr));
    String::from_utf8_lossy(&o.stdout).into_owned()
}
fn unhex(t: &str) -> Vec<u8> {
    let digits = |i: usize| u8::from_str_radix(&t[i..i + 2], 16).unwrap();
    (0..t.len()).step_by(2).map(digits).collect()
}
fn source() -> Vec<u8> {
    markup::html_to_pdf(DOC.as_bytes(), Some([595.28, 841.89, 56.0]), Default::default())
        .unwrap()
        .0
}

#[test]
fn word_files_hold_real_lists_merged_cells_and_links() {
    let l = layout::pages(&source()).unwrap();
    let w = word::flowing(&l, &mut |_| panic!("the page has text")).unwrap();
    python(
        r#"
import sys
from docx import Document
d=Document(sys.argv[1]+'/a.docx'); W='{http://schemas.openxmlformats.org/wordprocessingml/2006/main}'
text=[p.text for p in d.paragraphs]
styles=[p.style.name.lower() for p in d.paragraphs if p.text in('River survey','What was found')]
assert styles==['heading 1','heading 2'], styles
def num(p):
    n=p._p.find('.//'+W+'numPr')
    return n is not None and (n.find(W+'ilvl').get(W+'val'),n.find(W+'numId').get(W+'val'))
items={p.text:num(p) for p in d.paragraphs}
a,b=items['Measure the river'],items['Record the height']
assert a and a==b, items
assert items['Levels rose'][0]=='0' and items['mostly in spring'][0]=='1', items
nums=d.part.numbering_part.element
own=[n for n in nums.findall(W+'num') if n.get(W+'numId')==a[1]][0]
assert own.find('.//'+W+'startOverride').get(W+'val')=='3'
t=d.tables[0]
assert t.cell(0,0)._tc is t.cell(1,0)._tc and t.cell(0,1)._tc is t.cell(0,2)._tc
assert [c.text for c in t.rows[2].cells]==['North <A>','00123','980.25']
links=[r.target_ref for r in d.part.rels.values() if r.reltype.endswith('/hyperlink')]
assert links==['https://example.org/river?a=1&b=2'], links
p=[p for p in d.paragraphs if p.text.startswith('The survey')][0]
assert 'every site' in [r.text.strip() for r in p.runs if r.bold], [(r.text,r.bold) for r in p.runs]
assert 'figures' in [r.text.strip() for r in p.runs if r.italic]
whole=' '.join(text)
for once in('River survey','twelve sites','Closing words','Paths need repair'): assert whole.count(once)==1,(once,whole)
s=d.sections[0]; assert abs(s.left_margin.pt-56)<4 and abs(s.page_width.pt-595.3)<1
"#,
        &[("a.docx", &w.bytes)],
    );
    let (back, _) = office::to_pdf(&w.bytes, "docx", &Default::default()).unwrap();
    let again = text::plain(&layout::pages(&back).unwrap());
    for t in ["twelve sites", "Record the height", "North <A>", "Closing words"] {
        assert_eq!(again.matches(t).count(), 1, "{t}: {again}");
    }
}

#[test]
fn web_pages_and_markdown_keep_structure_and_escape_text() {
    let l = layout::pages(&source()).unwrap();
    let h = text::html(&l, "t");
    for t in [
        "<h1>River survey</h1>",
        "<ol start=\"3\">",
        "rowspan=\"2\"",
        "colspan=\"2\"",
        "North &lt;A&gt;",
        "<a href=\"https://example.org/river?a=1&amp;b=2\">",
        "<strong>every site</strong>",
    ] {
        assert!(h.contains(t), "{t}: {h}");
    }
    let m = text::markdown(&l);
    for t in [
        "3. Measure the river\n4. Record the height",
        "- Levels rose\n    - mostly in spring",
        "](<https://example.org/river?a=1&b=2>)",
    ] {
        assert!(m.contains(t), "{t}: {m}");
    }
    assert!(!m.contains("<A>"), "{m}");
}

#[test]
fn tables_join_over_pages_and_doubtful_totals_are_named() {
    let mut rows = String::new();
    let mut sum = 0.0;
    for i in 0..70 {
        let v = 1000.5 + i as f64;
        sum += v;
        rows += &format!(
            "<tr><td>{:05}</td><td>{:02}.03.2024</td><td>{}</td><td align=right>{}</td><td>{}</td></tr>",
            i * 7,
            i % 28 + 1,
            9007199254740993u64 + i,
            format!("{:.2}", v).replace('.', ",").replacen('1', "1.", 1),
            if i == 3 { "=2+3" } else { "ok" }
        );
    }
    let wrong = format!("{:.2}", sum + 5.0).replace('.', ",");
    let html = format!("<table border=1 cellspacing=0 cellpadding=3 width='100%'><thead><tr><th>Code</th><th>Datum</th><th>Nummer</th><th>Betrag</th><th>Notiz</th></tr></thead>{rows}<tr><td>Summe</td><td></td><td></td><td align=right>{wrong}</td><td></td></tr></table>");
    let pdf = markup::html_to_pdf(html.as_bytes(), Some([595.28, 841.89, 56.0]), Default::default())
        .unwrap()
        .0;
    let l = layout::pages(&pdf).unwrap();
    assert!(l.len() > 1);
    let t = tables::collect(&l, &Default::default());
    assert_eq!((t.len(), t[0].rows, t[0].columns), (1, 72, 5), "{:?}", t[0].notes);
    assert!(t[0].notes.iter().any(|n| n.contains("add up")), "{:?}", t[0].notes);
    let b = ooxml::xlsx(&t, true).unwrap();
    python(
        r#"
import sys,datetime
from openpyxl import load_workbook
b=load_workbook(sys.argv[1]+'/a.xlsx'); w=b.worksheets[0]
assert [c.value for c in w[1]]==['Code','Datum','Nummer','Betrag','Notiz']
assert w['A3'].value=='00007' and w['C3'].value=='9007199254740994', (w['A3'].value,w['C3'].value)
assert w['B3'].value==datetime.datetime(2024,3,2), w['B3'].value
assert w['D3'].value==1001.5, w['D3'].value
assert w['E5'].value=='=2+3' and w['E5'].data_type!='f', w['E5'].data_type
assert sum(1 for r in w.iter_rows() if r[0].value=='Code')==1
assert b.sheetnames[-1]=='To check'
"#,
        &[("a.xlsx", &b)],
    );
    // Somebody may leave out the join, the values and the list.
    let o = TableOptions {
        join: false,
        values: false,
        ..Default::default()
    };
    let t = tables::collect(&l, &o);
    assert!(t.len() > 1 && t.iter().flat_map(|t| &t.cells).all(|c| c.value.is_none()));
}

/// A list that starts with the day is read as entries. Nothing may be lost on the way.
#[test]
fn a_ruled_list_of_dated_amounts_keeps_every_row() {
    let rows: String = (0..70)
        .map(|i| {
            let (d, v) = (i % 28 + 1, 1000 + i);
            format!("<tr><td>{d:02}.03.2024</td><td>Item {i}</td><td align=right>{v},50</td><td>ok {i}</td></tr>")
        })
        .collect();
    let html = format!("<table border=1 cellspacing=0 cellpadding=3 width='100%'><thead><tr><th>Datum</th><th>Text</th><th>Betrag</th><th>Notiz</th></tr></thead>{rows}</table>");
    let pdf = markup::html_to_pdf(html.as_bytes(), Some([595.28, 841.89, 56.0]), Default::default())
        .unwrap()
        .0;
    let l = layout::pages(&pdf).unwrap();
    assert!(l.len() > 1);
    let t = tables::collect(&l, &Default::default());
    assert_eq!((t.len(), t[0].rows, t[0].columns), (1, 71, 4), "{:?}", t[0].notes);
    for (i, r) in tables::rows(&t[0]).iter().skip(1).enumerate() {
        let want = [
            format!("{:02}.03.2024", i % 28 + 1),
            format!("Item {i}"),
            format!("{},50", 1000 + i),
            format!("ok {i}"),
        ];
        assert_eq!(r[..], want);
    }
}

#[test]
fn a_marked_area_is_read_with_its_own_column_lines() {
    let l = layout::pages(&source()).unwrap();
    let all = tables::collect(&l, &Default::default());
    let mut part = all[0].parts[0].clone();
    assert_eq!(part.columns.len(), 2);
    part.columns.remove(1);
    let o = TableOptions {
        areas: vec![part],
        ..Default::default()
    };
    let t = tables::collect(&l, &o);
    assert_eq!(t[0].columns, 2, "{t:?}");
    let flat: Vec<String> = tables::rows(&t[0]).concat();
    assert!(
        flat.iter().any(|c| c.contains("00123") && c.contains("980.25")),
        "{flat:?}"
    );
}

#[test]
fn slides_keep_pictures_shapes_and_text_apart() {
    let hex = python(
        r#"
import sys
c=b'0.8 0.3 0.1 rg 40 300 300 60 re f 0 g BT /F 24 Tf 40 240 Td (Levels by season) Tj ET BT /F 12 Tf 40 200 Td (Plain words under the shape) Tj ET'
o=[b'<</Type/Catalog/Pages 2 0 R>>',b'<</Type/Pages/Kids[3 0 R]/Count 1>>',b'<</Type/Page/Parent 2 0 R/MediaBox[0 0 720 405]/Contents 4 0 R/Resources<</Font<</F 5 0 R>>>>>>',b'<</Length %d>>stream\n%s\nendstream'%(len(c),c),b'<</Type/Font/Subtype/Type1/BaseFont/Helvetica>>']
p,at=b'%PDF-1.4\n',[]
for i,x in enumerate(o,1): at.append(len(p)); p+=b'%d 0 obj\n%s\nendobj\n'%(i,x)
e=len(p); p+=b'xref\n0 6\n0000000000 65535 f \n'+b''.join(b'%010d 00000 n \n'%x for x in at)+b'trailer<</Size 6/Root 1 0 R>>\nstartxref\n%d\n%%%%EOF\n'%e
sys.stdout.write(p.hex())
"#,
        &[],
    );
    let pdf = unhex(&hex);
    let mut book = scene::Book::open(&pdf).unwrap();
    let mut l = vec![layout::arrange(book.scene(0, scene::Want::PICTURES).unwrap())];
    layout::rank(&mut l);
    let (own, _) = slides::shapes(&l[0]);
    assert!(!own.is_empty());
    let without = own.iter().map(|k| l[0].shapes[*k].at).collect();
    assert!(
        book.backdrop(0, &without).unwrap().is_none(),
        "everything can be edited, so nothing is left for a picture"
    );
    assert!(book.backdrop(0, &Default::default()).unwrap().is_some());
    let s = slides::Slide {
        page: &l[0],
        backdrop: None,
        text: true,
        pictures: vec![],
        shapes: own,
    };
    python(
        r#"
import sys
from pptx import Presentation
p=Presentation(sys.argv[1]+'/a.pptx'); s=p.slides[0]
assert abs(p.slide_width/p.slide_height-720/405)<.001
t=[x.text_frame.text for x in s.shapes if x.has_text_frame and x.text_frame.text]
assert t==['Levels by season','Plain words under the shape'], t
assert any(x.name.startswith('Shape') for x in s.shapes)
"#,
        &[("a.pptx", &slides::pptx(&[s]).unwrap())],
    );
}

#[test]
fn print_settings_of_a_workbook_are_followed() {
    let make = r#"
import sys
from openpyxl import Workbook
b=Workbook(); a=b.active; a.title='Sales'
a.append(['Heading']+['Column %d'%i for i in range(1,16)])
for r in range(1,121): a.append(['Row %d'%r]+['value %d'%i for i in range(1,16)])
s=b.create_sheet("It's old"); s['A1']='Second sheet text'
h=b.create_sheet('Secret'); h['A1']='Hidden sheet text'; h.sheet_state='hidden'
b.save(sys.argv[1]+'/made.xlsx'); sys.stdout.write(open(sys.argv[1]+'/made.xlsx','rb').read().hex())
"#;
    let hex = python(make, &[]);
    let b = unhex(&hex);
    let p = office::parts(&b, "xlsx");
    assert_eq!(
        p.sheets,
        [
            ("Sales".into(), false),
            ("It's old".into(), false),
            ("Secret".into(), true)
        ]
    );
    let read = |o: &OfficeOptions| {
        let (pdf, w) = office::to_pdf(&b, "xlsx", o).unwrap();
        (layout::pages(&pdf).unwrap(), w)
    };
    let (plain, w) = read(&Default::default());
    assert!(
        w.iter().any(|w| w.code == "sheets-hidden" && w.detail == "Secret"),
        "{w:?}"
    );
    let (l, _) = read(&OfficeOptions {
        sheets: "Sales".into(),
        fit_width: true,
        heading_rows: 1,
        landscape: Some(true),
        ..Default::default()
    });
    assert!(l.len() < plain.len() && l.len() > 1, "{} {}", l.len(), plain.len());
    for p in &l {
        let t = text::plain(std::slice::from_ref(p));
        assert!(
            p.width > p.height && t.contains("Heading") && t.contains("Column 15"),
            "{t}"
        );
        assert!(!t.contains("Second sheet"));
    }
    let (l, _) = read(&OfficeOptions {
        sheets: "it's old, 1".into(),
        range: "A1:B3".into(),
        ..Default::default()
    });
    let t = text::plain(&l);
    assert!(
        t.contains("Second sheet text") && t.contains("value 1") && !t.contains("Row 3") && !t.contains("value 2"),
        "{t}"
    );
}

#[test]
fn notes_and_hidden_slides_are_printed_on_request() {
    let make = r#"
import sys
from pptx import Presentation
p=Presentation()
for i in range(3):
    s=p.slides.add_slide(p.slide_layouts[5]); s.shapes.title.text='Slide number %d'%(i+1)
p.slides[0].notes_slide.notes_text_frame.text='Words for the speaker'
p.slides[1]._element.set('show','0')
p.save(sys.argv[1]+'/made.pptx'); sys.stdout.write(open(sys.argv[1]+'/made.pptx','rb').read().hex())
"#;
    let hex = python(make, &[]);
    let b = unhex(&hex);
    let p = office::parts(&b, "pptx");
    assert_eq!((p.slides, p.hidden_slides, p.notes), (3, 1, 1));
    let read = |o: &OfficeOptions| {
        let (pdf, w) = office::to_pdf(&b, "pptx", o).unwrap();
        let l = layout::pages(&pdf).unwrap();
        (l.len(), text::plain(&l), w)
    };
    let (n, t, w) = read(&Default::default());
    assert!(n == 2 && !t.contains("number 2") && !t.contains("speaker"), "{t}");
    assert!(w.iter().any(|w| w.code == "slides-hidden"));
    let (n, t, _) = read(&OfficeOptions {
        notes: true,
        hidden_slides: true,
        ..Default::default()
    });
    assert!(
        n > 3 && t.contains("number 2") && t.contains("Words for the speaker"),
        "{n} {t}"
    );
}

#[test]
fn pages_without_anything_on_them_are_no_problem() {
    let l = vec![
        layout::arrange(scene::Scene::default()),
        layout::recognised(&OcrPage::default()),
    ];
    assert!(l.iter().all(|p| p.blocks.is_empty()));
    assert!(text::html(&l, "t").contains("page-2") && tables::collect(&l, &Default::default()).is_empty());
}

/// One A4 page with the drawing given. Every letter of its fonts `F` and `B` is 0.6 of the size wide.
fn drawn_page(content: &str) -> Vec<u8> {
    drawn_with(content, None)
}
/// As [`drawn_page`]. With `letters`, the codes of the first font stand for other characters.
fn drawn_with(content: &str, letters: Option<&[(char, char)]>) -> Vec<u8> {
    let mut objects: Vec<String> = vec![
        "<</Type/Catalog/Pages 2 0 R>>".into(),
        "<</Type/Pages/Kids[5 0 R]/Count 1>>".into(),
    ];
    for n in ["Courier", "Courier-Bold"] {
        let map = if n == "Courier" && letters.is_some() {
            "/ToUnicode 7 0 R"
        } else {
            ""
        };
        objects.push(format!(
            "<</Type/Font/Subtype/Type1/BaseFont/{n}/Encoding/WinAnsiEncoding{map}>>"
        ));
    }
    objects.push(
        "<</Type/Page/Parent 2 0 R/MediaBox[0 0 595 842]/Contents 6 0 R/Resources<</Font<</F 3 0 R/B 4 0 R>>>>>>"
            .into(),
    );
    objects.push(format!("<</Length {}>>stream\n{content}\nendstream", content.len()));
    if let Some(letters) = letters {
        let map: String = letters
            .iter()
            .map(|(code, c)| format!("<{:02X}> <{:04X}>\n", *code as u32, *c as u32))
            .collect();
        let cmap = format!(
            "/CIDInit /ProcSet findresource begin 12 dict begin begincmap /CMapName /T def /CMapType 2 def 1 begincodespacerange <00> <FF> endcodespacerange {} beginbfchar\n{map}endbfchar endcmap end end",
            letters.len()
        );
        objects.push(format!("<</Length {}>>stream\n{cmap}\nendstream", cmap.len()));
    }
    let (mut pdf, mut places) = ("%PDF-1.7\n".to_owned(), vec![]);
    for (n, o) in objects.iter().enumerate() {
        places.push(pdf.len());
        pdf += &format!("{} 0 obj\n{o}\nendobj\n", n + 1);
    }
    let start = pdf.len();
    pdf += &format!("xref\n0 {}\n0000000000 65535 f \n", objects.len() + 1);
    pdf.extend(places.iter().map(|p| format!("{p:010} 00000 n \n")));
    pdf += &format!(
        "trailer<</Size {}/Root 1 0 R>>\nstartxref\n{start}\n%%EOF\n",
        objects.len() + 1
    );
    pdf.into_bytes()
}
const ORDER: [[&str; 3]; 4] = [
    ["Item", "Quantity", "Amount"],
    ["Paper", "12", "54.00"],
    ["Envelopes", "4", "13.00"],
    ["Toner", "2", "122.00"],
];
const EDGES: [f32; 4] = [60.0, 200.0, 300.0, 400.0];
/// The words of one row. Numbers are set to the right, and so is their heading unless asked otherwise.
fn order_row(row: usize, baseline: f32, ink: &str, heading_left: bool) -> String {
    let font = if row == 0 { "B" } else { "F" };
    let mut s = String::new();
    for (c, text) in ORDER[row].iter().enumerate() {
        let x = if c == 0 || row == 0 && heading_left {
            EDGES[c] + 6.0
        } else {
            EDGES[c + 1] - 6.0 - 6.0 * text.len() as f32
        };
        s += &format!("BT {ink} /{font} 10 Tf {x} {baseline} Td ({text}) Tj ET\n");
    }
    s
}
fn level(y: f32) -> String {
    format!("0.7 G 0.6 w 60 {y} m 400 {y} l S\n")
}
fn order_read(page: &str) {
    let l = layout::pages(&drawn_page(page)).unwrap();
    let t = tables::collect(&l, &Default::default());
    let found: Vec<_> = t.iter().map(tables::rows).collect();
    assert_eq!(found, [ORDER.map(|r| r.map(str::to_owned).to_vec()).to_vec()]);
}

#[test]
fn a_heading_on_a_painted_band_keeps_its_columns() {
    // The band has no upright lines; the rows under it have all of them.
    let mut page = "0.1 0.2 0.4 rg 60 738 340 22 re f\n".to_owned() + &order_row(0, 745.0, "1 g", false);
    for r in 1..4 {
        let y = 760.0 - 22.0 * r as f32;
        page += &(order_row(r, y - 15.0, "0 g", false) + &level(y) + &level(y - 22.0));
        for x in EDGES {
            page += &format!("0.7 G {x} {y} m {x} {} l S\n", y - 22.0);
        }
    }
    order_read(&page);
}

#[test]
fn a_painted_heading_that_stands_apart_from_its_lines_is_not_left_out() {
    let mut page = "0.2 g 60 742 340 22 re f\n".to_owned() + &order_row(0, 749.0, "1 g", false);
    for r in 1..4 {
        let y = 736.0 - 22.0 * (r - 1) as f32;
        page += &(order_row(r, y - 15.0, "0 g", false) + &level(y) + &level(y - 22.0));
        for x in EDGES {
            page += &format!("0.7 G {x} {y} m {x} {} l S\n", y - 22.0);
        }
    }
    order_read(&page);
}

#[test]
fn painted_heading_cells_give_their_columns_to_the_rows_under_them() {
    // Cells painted one by one with a little room between them, and rows without any lines.
    let mut page = String::new();
    for c in 0..3 {
        page += &format!(
            "0.2 g {} 738 {} 22 re f\n",
            EDGES[c] + 1.0,
            EDGES[c + 1] - EDGES[c] - 2.0
        );
    }
    page += &order_row(0, 745.0, "1 g", false);
    for r in 1..4 {
        page += &order_row(r, 745.0 - 28.0 * r as f32, "0 g", false);
    }
    order_read(&page);
}

#[test]
fn a_heading_set_left_over_numbers_set_right_is_one_column() {
    let mut page = String::new();
    for r in 0..4 {
        page += &order_row(r, 745.0 - 22.0 * r as f32, "0 g", true);
    }
    order_read(&page);
}

#[test]
fn words_written_from_the_right_are_read_from_the_right() {
    // Painted from the left, as a page shows them: the second word first, each from its last letter.
    let hebrew = [('a', '\u{5D0}'), ('b', '\u{5D1}'), ('c', '\u{5D2}'), ('d', '\u{5D3}')];
    let page = drawn_with("BT /F 12 Tf 60 700 Td (dc ba) Tj ET", Some(&hebrew));
    let found = text::plain(&layout::pages(&page).unwrap());
    assert_eq!(found.trim(), "\u{5D0}\u{5D1} \u{5D2}\u{5D3}");
    // Words painted one by one stand in the same order.
    let page = drawn_with(
        "BT /F 12 Tf 60 700 Td (dc) Tj ET BT /F 12 Tf 90 700 Td (ba) Tj ET",
        Some(&hebrew),
    );
    let found = text::plain(&layout::pages(&page).unwrap());
    assert_eq!(found.trim(), "\u{5D0}\u{5D1} \u{5D2}\u{5D3}");
}

#[test]
fn marks_painted_apart_from_their_words_stay_among_them() {
    let hebrew = [('a', '\u{5D0}'), ('b', '\u{5D1}'), ('c', '\u{5D2}'), ('d', '\u{5D3}')];
    // Seen from the left: the question mark, a word, a space, the comma, the other word. Each letter is 7.2 wide.
    let words = "BT /F 12 Tf 67.2 700 Td [(dc) -1200 (ba)] TJ ET";
    let marks = "BT /F 12 Tf 60 700 Td [(?) -1200 ( ,)] TJ ET";
    let apart = "BT /F 12 Tf 81.6 700 Td ( ,) Tj ET BT /F 12 Tf 60 700 Td (?) Tj ET";
    for content in [format!("{marks} {words}"), format!("{words} {apart}")] {
        let page = drawn_with(&content, Some(&hebrew));
        let want = "\u{5D0}\u{5D1}, \u{5D2}\u{5D3}?";
        let found = text::plain(&layout::pages(&page).unwrap());
        assert_eq!(found.trim(), want, "{content}");
        // The editor shows one paragraph, not the marks as paragraphs of their own.
        let doc = ff_pdf::Doc::open(&page, None).unwrap();
        let blocks = ff_pdf::inspect::page_content(&doc, 0).unwrap().blocks;
        let texts: Vec<&str> = blocks.iter().map(|b| b.text.as_str()).collect();
        assert_eq!(texts, [want], "{content}");
    }
}

#[test]
fn what_a_page_says_its_letters_stand_for_is_what_is_read() {
    // The Bengali vowel is drawn before the consonant it is spoken after.
    let bengali = [('a', '\u{9BF}'), ('b', '\u{995}')];
    let page = drawn_with(
        "/Span <</ActualText <FEFF099509BF>>> BDC BT /F 12 Tf 60 700 Td (ab) Tj ET EMC",
        Some(&bengali),
    );
    let found = text::plain(&layout::pages(&page).unwrap());
    assert_eq!(found.trim(), "\u{995}\u{9BF}");
}

#[test]
fn mixed_writing_made_from_markdown_reads_back_as_it_was_typed() {
    let lines = [
        "يغطي المسح عام 2024، وقاست الأمطار (النباتات)، ثم عادت.",
        "الرقم 555-0100، والمكتب Fern Hill، مفتوح.",
        "מרץ, לספטמבר (2024), וכלל אתרים.",
        "লেখা এবং পড়া ভালো অভ্যাস। কোথায় যাবেন?",
    ];
    let src = lines.join("\n\n");
    let mut beside = markup::Beside::default();
    let page = [595.0, 842.0, 56.0];
    let (pdf, _) = markup::markdown_to_pdf(src.as_bytes(), page, &MarkdownOptions::default(), &mut beside).unwrap();
    let found = text::plain(&layout::pages(&pdf).unwrap());
    let found: Vec<&str> = found.lines().filter(|l| !l.is_empty()).collect();
    assert_eq!(found, lines);
}

#[test]
fn brackets_open_toward_what_they_enclose_in_either_direction() {
    let lines = [
        ("Hello (مرحبا) there, [مرحبا] and {مرحبا}.", "()[]{}"),
        ("A (مرحبا بكم) and (שלום עולם) end.", "()()"),
        ("Hello (مرحبا world) and (world مرحبا) end.", "()()"),
        ("قال (مرحبا world) ثم [ذهب] و ({عاد}).", "({})[]()"),
    ];
    let src = lines.map(|l| l.0).join("\n\n");
    let mut beside = markup::Beside::default();
    let page = [595.0, 842.0, 56.0];
    let (pdf, _) = markup::markdown_to_pdf(src.as_bytes(), page, &MarkdownOptions::default(), &mut beside).unwrap();
    let doc = ff_pdf::Doc::open(&pdf, None).unwrap();
    let c = ff_pdf::walk::walk(&doc, doc.page_ids()[0]).unwrap();
    // The marks of each line as they stand on the page, from the left.
    let mut marks: Vec<(i64, f64, char)> = c
        .shows
        .iter()
        .flat_map(|s| {
            let m = s.matrix.0;
            s.glyphs.iter().filter_map(move |g| {
                let mark = g.text.chars().find(|c| "()[]{}".contains(*c))?;
                Some((-(m[5].round() as i64), m[4] + g.x * m[0], mark))
            })
        })
        .collect();
    marks.sort_by(|a, b| a.0.cmp(&b.0).then(a.1.total_cmp(&b.1)));
    let seen: Vec<String> = marks
        .chunk_by(|a, b| a.0 == b.0)
        .map(|l| l.iter().map(|m| m.2).collect())
        .collect();
    assert_eq!(seen, lines.map(|l| l.1));
}

#[test]
fn text_of_any_writing_can_be_typed_onto_a_page_and_made_into_one() {
    // The bundled fonts hold the first line only; the others need fonts from this computer.
    let lines = [
        "Fern Hill (north) 3.14",
        "يغطي المسح عام 2024، وقاست الأمطار (النباتات)، ثم عادت.",
        "מרץ, לספטמבר (2024), וכלל אתרים.",
        "日本語の文章、そして中文。 ✓ 😀",
        "The word سلام means peace (שלום).",
    ];
    let read = |pdf: &[u8]| {
        let t = text::plain(&layout::pages(pdf).unwrap());
        t.split_whitespace().collect::<Vec<_>>().join(" ")
    };
    let want = lines.join(" ");

    let (made, _) = markup::to_pdf(&lines.join("\n"), false, 595.0, 842.0, 56.0).unwrap();
    assert_eq!(read(&made), want);

    let mut d = ff_pdf::Doc::blank();
    let p = ff_pdf::pages::blank_page(&mut d, 595.0, 842.0, None).unwrap();
    d.set_pages(&[p]).unwrap();
    let area = Area {
        x: 56.0,
        y: 56.0,
        w: 480.0,
        h: 400.0,
    };
    ff_pdf::draw::add_text(&mut d, 0, &area, &lines.join("\n\n"), 11.0, "#000000", false).unwrap();
    let added = d.save().unwrap();
    assert_eq!(read(&added), want);

    // A line from the right stands against the right edge, and what is read first is on the right.
    let mut book = scene::Book::open(&added).unwrap();
    let found = book.scene(0, scene::Want::TEXT).unwrap().segs;
    let x = |w: &str| {
        found
            .iter()
            .flat_map(|s| &s.words)
            .find(|f| f.0.contains(w))
            .map(|f| f.1.x)
    };
    let (first, last) = (x("מרץ").unwrap(), x("אתרים").unwrap());
    assert!(first > last && first > 450.0, "{first} {last}");
}

#[test]
fn a_small_drawn_signature_is_not_taken_for_decoration() {
    let (b, _) = markup::to_pdf("Agreement for the garden.\n\nSigned:", false, 595.0, 842.0, 56.0).unwrap();
    let mut d = ff_pdf::Doc::open(&b, None).unwrap();
    // A pen's line, sixteen points high.
    let points: Vec<Point> = (0..40)
        .map(|i| Point {
            x: 60.0 + 2.0 * i as f32,
            y: 170.0 + 8.0 * (i as f32 / 3.0).sin(),
        })
        .collect();
    ff_pdf::draw::add_shape(&mut d, 0, ShapeKind::Polyline, &points, &[], "#16325c", 1.0, None, 1.0).unwrap();
    let mut book = scene::Book::open(&d.save().unwrap()).unwrap();
    let s = book.scene(0, scene::Want::ALL).unwrap();
    assert_eq!((s.figures.len(), s.skipped), (1, 0));
}

#[test]
fn a_heading_in_two_tiers_on_painted_bands_stays_with_its_table() {
    // The name of the group stands between the two columns it names, over neither.
    let mut page = String::from("0.87 g 60 720 460 20 re f 60 700 460 19 re f 0 g ");
    let mut write = |font: &str, x: f32, y: f32, t: &str| {
        page += &format!("BT /{font} 11 Tf {x} {y} Td ({t}) Tj ET ");
    };
    write("B", 66.0, 726.0, "Item");
    write("B", 305.0, 726.0, "Stock");
    for (x, t) in [(250.0, "Opening"), (350.0, "Closing"), (450.0, "Change")] {
        write("B", x, 706.0, t);
    }
    for (r, row) in [["Bolts", "100", "80", "-20"], ["Nuts", "250", "260", "10"]]
        .iter()
        .enumerate()
    {
        for (x, t) in [66.0, 250.0, 350.0, 450.0].into_iter().zip(row) {
            write("F", x, 682.0 - 18.0 * r as f32, t);
        }
    }
    let l = layout::pages(&drawn_with(&page, None)).unwrap();
    let t = tables::collect(&l, &Default::default());
    assert_eq!(t.len(), 1);
    let want = [
        ["Item", "Stock", "", ""],
        ["", "Opening", "Closing", "Change"],
        ["Bolts", "100", "80", "-20"],
        ["Nuts", "250", "260", "10"],
    ];
    assert_eq!(tables::rows(&t[0]), want);
}
