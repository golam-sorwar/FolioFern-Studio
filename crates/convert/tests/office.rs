//! Office files converted without another program. The pages are checked with PDFium.
use ff_convert::{markup, office, ooxml::package};
use ff_core::{FfError, OfficeOptions, Warning, Word};
use ff_pdf::{Doc, Pdfium};
use std::process::Command;

/// Runs a script that writes one file, whose path is its first argument.
fn made(code: &str) -> Vec<u8> {
    let dir = tempfile::tempdir().unwrap();
    let f = dir.path().join("made");
    let mut p = image::RgbImage::from_pixel(80, 40, image::Rgb([200, 30, 30]));
    p.put_pixel(0, 0, image::Rgb([0, 0, 0]));
    p.save(dir.path().join("p.png")).unwrap();
    let o = Command::new("python3")
        .args(["-I", "-X", "utf8", "-c", code])
        .arg(&f)
        .arg(dir.path().join("p.png"))
        .output()
        .unwrap();
    assert!(o.status.success(), "{}", String::from_utf8_lossy(&o.stderr));
    std::fs::read(f).unwrap()
}
struct Pages {
    pdf: Vec<u8>,
    notes: Vec<Warning>,
    words: Vec<Vec<Word>>,
    sizes: Vec<(f32, f32)>,
}
impl Pages {
    fn new(b: &[u8], kind: &str, o: &OfficeOptions) -> Self {
        let (pdf, notes) = office::built_in(b, kind, o).unwrap();
        Self::of(pdf, notes)
    }
    fn web(t: &str, paper: Option<[f64; 3]>) -> Self {
        let (pdf, notes) = markup::html_built_in(t.as_bytes(), paper, Default::default()).unwrap();
        Self::of(pdf, notes)
    }
    fn of(pdf: Vec<u8>, notes: Vec<Warning>) -> Self {
        let v = Pdfium::get().unwrap().open(pdf.clone(), None).unwrap();
        let n = Doc::open(&pdf, None).unwrap().page_ids().len();
        Self {
            words: (0..n).map(|i| v.text(i).unwrap().words()).collect(),
            sizes: (0..n).map(|i| v.size(i).unwrap()).collect(),
            pdf,
            notes,
        }
    }
    fn text(&self, i: usize) -> String {
        let t: Vec<&str> = self.words[i].iter().map(|w| w.text.as_str()).collect();
        t.join(" ")
    }
    fn word(&self, i: usize, t: &str) -> &Word {
        let w = self.words[i].iter().find(|w| w.text.trim() == t);
        w.unwrap_or_else(|| panic!("no “{t}” on page {i}: {}", self.text(i)))
    }
    /// The colour at a place on a page, in points.
    fn colour(&self, i: usize, x: f32, y: f32) -> [u8; 3] {
        let v = Pdfium::get().unwrap().open(self.pdf.clone(), None).unwrap();
        let p = v.render(i, 72.0).unwrap();
        let [r, g, b, _] = p.get_pixel(x as u32, y as u32).0;
        [r, g, b]
    }
    fn links(&self) -> Vec<String> {
        let d = lopdf::Document::load_mem(&self.pdf).unwrap();
        let mut v: Vec<String> = d
            .objects
            .values()
            .filter_map(|o| o.as_dict().ok())
            .filter_map(|o| match o.get(b"A") {
                Ok(a) => d.dereference(a).ok()?.1.as_dict().ok()?.get(b"URI").ok()?.as_str().ok(),
                _ => None,
            })
            .map(|u| String::from_utf8_lossy(u).into_owned())
            .collect();
        v.sort();
        v
    }
    fn note(&self, code: &str) -> Option<&str> {
        self.notes.iter().find(|n| n.code == code).map(|n| n.detail.as_str())
    }
}
fn near(a: f32, b: f32, by: f32) {
    assert!((a - b).abs() <= by, "{a} is not near {b}");
}
const W: &str = "xmlns:w=\"http://schemas.openxmlformats.org/wordprocessingml/2006/main\" xmlns:r=\"http://schemas.openxmlformats.org/officeDocument/2006/relationships\" xmlns:m=\"http://schemas.openxmlformats.org/officeDocument/2006/math\"";
/// A document with only the parts that are needed.
fn word(body: &str, more: &[(&str, &str, &str)]) -> Vec<u8> {
    let part = |t: &str| format!("<?xml version=\"1.0\" encoding=\"UTF-8\"?>{t}");
    let rels = |v: &[(String, String)]| {
        let v: String = v
            .iter()
            .enumerate()
            .map(|(i, (k, t))| format!("<Relationship Id=\"r{i}\" Type=\"http://schemas.openxmlformats.org/officeDocument/2006/relationships/{k}\" Target=\"{t}\"/>"))
            .collect();
        format!(
            "<Relationships xmlns=\"http://schemas.openxmlformats.org/package/2006/relationships\">{v}</Relationships>"
        )
    };
    let mut v = vec![
        ("[Content_Types].xml".into(), b"<Types/>".to_vec()),
        (
            "_rels/.rels".into(),
            rels(&[("officeDocument".into(), "word/document.xml".into())]).into_bytes(),
        ),
        (
            "word/document.xml".into(),
            part(&format!("<w:document {W}><w:body>{body}</w:body></w:document>")).into_bytes(),
        ),
        (
            "word/_rels/document.xml.rels".into(),
            rels(
                &more
                    .iter()
                    .map(|m| (m.0.to_owned(), m.1.to_owned()))
                    .collect::<Vec<_>>(),
            )
            .into_bytes(),
        ),
    ];
    for (_, name, text) in more {
        v.push((format!("word/{name}"), part(&text.replacen("@", W, 1)).into_bytes()));
    }
    package(&v).unwrap()
}
fn p(t: &str) -> String {
    format!("<w:p><w:r><w:t xml:space=\"preserve\">{t}</w:t></w:r></w:p>")
}

#[test]
fn a_report_from_word_keeps_its_text_tables_pictures_and_page_numbers() {
    let b = made(
        r#"
import sys
from docx import Document
from docx.shared import Cm,Pt,RGBColor
from docx.enum.section import WD_ORIENT,WD_SECTION
from docx.enum.text import WD_ALIGN_PARAGRAPH
from docx.oxml.ns import qn
from docx.oxml import OxmlElement
def field(p,code):
    for t,x in(('begin',0),(0,code),('separate',0),('t','9'),('end',0)):
        r=p.add_run()._r
        if x==0: e=OxmlElement('w:fldChar'); e.set(qn('w:fldCharType'),t)
        else: e=OxmlElement('w:t' if t=='t' else 'w:instrText'); e.text=x
        r.append(e)
d=Document(); s=d.sections[0]
s.page_width,s.page_height=Cm(21),Cm(29.7); s.left_margin=s.right_margin=Cm(3)
h=s.header.paragraphs[0]; h.text='Page '; field(h,'PAGE'); h.add_run(' of '); field(h,'NUMPAGES')
d.add_heading('Survey',1)
p=d.add_paragraph('The survey covered twelve sites. '*20); p.alignment=WD_ALIGN_PARAGRAPH.JUSTIFY
for t in('Measure','Record'): d.add_paragraph(t,style='List Number')
d.add_paragraph('Dotted',style='List Bullet')
t=d.add_table(rows=1,cols=3); t.style='Light Grid Accent 1'
for c,x in zip(t.rows[0].cells,('Site','Spring','Autumn')): c.text=x
c=t.add_row().cells; c[0].merge(c[1]).text='joined'; c[2].text='980.25'
d.add_picture(sys.argv[2],width=Cm(4))
s=d.add_section(WD_SECTION.NEW_PAGE); s.orientation=WD_ORIENT.LANDSCAPE; s.page_width,s.page_height=s.page_height,s.page_width
t=d.add_table(rows=1,cols=1); t.rows[0].cells[0].text='Repeated'
t.rows[0]._tr.get_or_add_trPr().append(OxmlElement('w:tblHeader'))
for i in range(60): t.add_row().cells[0].text='row%d'%i
d.save(sys.argv[1])
"#,
    );
    let r = Pages::new(&b, "docx", &Default::default());
    assert!(r.words.len() >= 3, "{} pages", r.words.len());
    near(r.sizes[0].0, 595.3, 1.0);
    near(r.sizes[1].0, 841.9, 1.0);
    let all = r.words.len();
    for i in 0..all {
        assert!(r.text(i).contains(&format!("Page {} of {all}", i + 1)), "{}", r.text(i));
    }
    let first = r.text(0);
    assert_eq!(first.matches("twelve sites").count(), 20, "{first}");
    for t in ["1. Measure", "2. Record", "• Dotted", "joined 980.25"] {
        assert!(first.contains(t), "{t}: {first}");
    }
    near(r.word(0, "Survey").area.x, 85.0, 1.5);
    // A justified line reaches the right margin.
    let end = r.words[0].iter().map(|w| w.area.x + w.area.w).fold(0.0, f32::max);
    near(end, 510.2, 1.5);
    let low = r.words[0].iter().map(|w| w.area.y + w.area.h).fold(0.0, f32::max);
    assert_eq!(r.colour(0, 85.0 + 50.0, low + 30.0), [200, 30, 30]);
    for i in 1..all {
        assert!(
            r.text(i).contains("Repeated"),
            "the heading row is repeated on page {i}"
        );
    }
    let rows: String = (1..all).map(|i| r.text(i) + " ").collect();
    for i in 0..60 {
        assert_eq!(rows.split(' ').filter(|w| *w == format!("row{i}")).count(), 1, "row{i}");
    }
}

#[test]
fn notes_links_fields_and_changes_are_shown_and_losses_are_named() {
    let note = "<w:footnotes @><w:footnote w:id=\"7\"><w:p><w:r><w:footnoteRef/><w:t xml:space=\"preserve\"> Below the text</w:t></w:r></w:p></w:footnote></w:footnotes>";
    let body = format!(
        "<w:p><w:r><w:t>Claim</w:t></w:r><w:r><w:footnoteReference w:id=\"7\"/></w:r></w:p>\
         <w:p><w:r><w:fldChar w:fldCharType=\"begin\"/></w:r><w:r><w:instrText>HYPERLINK \"https://example.org/a\"</w:instrText></w:r><w:r><w:fldChar w:fldCharType=\"separate\"/></w:r><w:r><w:t>site</w:t></w:r><w:r><w:fldChar w:fldCharType=\"end\"/></w:r></w:p>\
         <w:p><w:ins w:id=\"1\"><w:r><w:t>kept</w:t></w:r></w:ins><w:del w:id=\"2\"><w:r><w:delText>gone</w:delText></w:r></w:del><w:r><w:rPr><w:vanish/></w:rPr><w:t>unseen</w:t></w:r></w:p>\
         <w:p><m:oMath><m:f><m:num><m:r><m:t>a</m:t></m:r></m:num><m:den><m:r><m:t>b</m:t></m:r></m:den></m:f></m:oMath></w:p>\
         <w:p><w:r><w:t xml:space=\"preserve\">See page </w:t></w:r><w:fldSimple w:instr=\"PAGEREF there\"><w:r><w:t>99</w:t></w:r></w:fldSimple></w:p>\
         <w:p><w:r><w:br w:type=\"page\"/></w:r></w:p><w:p><w:bookmarkStart w:id=\"3\" w:name=\"there\"/><w:r><w:t>Target</w:t></w:r></w:p>\
         {}",
        p("End")
    );
    let r = Pages::new(
        &word(&body, &[("footnotes", "footnotes.xml", note)]),
        "docx",
        &Default::default(),
    );
    assert_eq!(r.words.len(), 2);
    let t = r.text(0);
    assert!(
        t.contains("kept") && !t.contains("gone") && !t.contains("unseen"),
        "{t}"
    );
    assert!(t.contains("a/b") && t.contains("See page 2"), "{t}");
    assert!(
        r.word(0, "Below").area.y > 650.0,
        "the note stands at the foot of the page"
    );
    assert_eq!(r.links(), ["https://example.org/a"]);
    let lost = r.note("office-left-out").unwrap();
    assert!(lost.contains("tracked changes") && lost.contains("equations"), "{lost}");
}

#[test]
fn text_from_the_right_columns_and_merged_cells_stand_where_they_belong() {
    let cell = |pr: &str, t: &str| format!("<w:tc><w:tcPr>{pr}</w:tcPr>{}</w:tc>", p(t));
    let body = format!(
        "<w:p><w:pPr><w:bidi/></w:pPr><w:r><w:rPr><w:rtl/></w:rPr><w:t>שלום עולם 25</w:t></w:r></w:p>\
         <w:tbl><w:tblPr><w:tblLayout w:type=\"fixed\"/></w:tblPr><w:tblGrid><w:gridCol w:w=\"2000\"/><w:gridCol w:w=\"2000\"/></w:tblGrid>\
         <w:tr>{}{}</w:tr><w:tr>{}{}</w:tr></w:tbl>{}\
         <w:sectPr><w:pgSz w:w=\"12240\" w:h=\"15840\"/><w:cols w:num=\"2\" w:space=\"720\"/></w:sectPr>",
        cell("<w:vMerge w:val=\"restart\"/><w:shd w:fill=\"203040\"/>", "tall"),
        cell("", "one"),
        cell("<w:vMerge/>", ""),
        cell("", "two"),
        "<w:p><w:r><w:br w:type=\"column\"/><w:t>second</w:t></w:r></w:p>",
    );
    let r = Pages::new(&word(&body, &[]), "docx", &Default::default());
    let t = r.text(0);
    assert!(t.contains("שלום") && t.contains("עולם"), "{t}");
    let (a, b) = (r.word(0, "שלום"), r.word(0, "עולם"));
    assert!(a.area.x > b.area.x, "the first word stands on the right");
    near(a.area.x + a.area.w, 288.0, 2.0);
    let (one, two) = (r.word(0, "one"), r.word(0, "two"));
    near(one.area.x, two.area.x, 0.5);
    assert_eq!(
        r.colour(0, 70.0, two.area.y + 4.0),
        [0x20, 0x30, 0x40],
        "the joined cell reaches down"
    );
    near(r.word(0, "second").area.x, 324.0, 1.0);
    near(r.word(0, "second").area.y, 74.0, 6.0);
}

#[test]
fn a_workbook_shows_its_numbers_as_excel_does() {
    let b = made(
        r#"
import sys,datetime as d
from openpyxl import Workbook
from openpyxl.styles import *
w=Workbook(); s=w.active; s.title='Budget'; s.page_setup.paperSize=9
for i,(v,f) in enumerate([(1234.5,'#,##0.00'),(-8,'0.0;[Red](0.0)'),(d.date(2024,3,15),'dd mmm yyyy'),(.256,'0.0%'),(1e18,'0'),(7,'General')]):
    c=s.cell(i+1,1,v); c.number_format=f
s.column_dimensions['A'].width=14; s['B1']='runs over its neighbours without being cut'; s['A1'].fill=PatternFill('solid',fgColor='AABBCC')
s['A8']='joined'; s.merge_cells('A8:C8'); s['A8'].alignment=Alignment(horizontal='right')
s['A9']='site'; s['A9'].hyperlink='https://example.org/s'
s.oddFooter.center.text='&A &P/&N'
h=w.create_sheet('Secret'); h['A1']='secret'; h.sheet_state='hidden'
t=w.create_sheet('Long'); t.print_title_rows='1:1'; t.page_setup.orientation='landscape'; t.page_setup.paperSize=9
for r in range(1,91):
    t.cell(r,1,'Head' if r==1 else 'r%d'%r); t.cell(r,30,'far')
t.sheet_properties.pageSetUpPr.fitToPage=True; t.page_setup.fitToHeight=0
t.row_dimensions[5].hidden=True
w.save(sys.argv[1])
"#,
    );
    let r = Pages::new(&b, "xlsx", &Default::default());
    let t = r.text(0);
    for w in [
        "1,234.50",
        "(8.0)",
        "15 Mar 2024",
        "25.6%",
        "###",
        "without being cut",
        "Budget 1/",
    ] {
        assert!(t.contains(w), "{w}: {t}");
    }
    assert!(!t.contains("10000000"), "a number that does not fit is not cut");
    assert_eq!(r.colour(0, 57.0, 76.0), [0xAA, 0xBB, 0xCC]);
    let joined = r.word(0, "joined");
    near(joined.area.x + joined.area.w, 54.0 + 73.5 + 96.0, 4.0);
    assert_eq!(r.note("sheets-hidden"), Some("Secret"));
    assert_eq!(r.links(), ["https://example.org/s"]);
    assert!(r.words.len() >= 3);
    for i in 1..r.words.len() {
        assert!(r.sizes[i].0 > r.sizes[i].1, "the long sheet is printed across");
        let t = r.text(i);
        assert!(t.contains("Head") && t.contains("far") && !t.contains("r5 "), "{t}");
    }

    // The choices for printing apply too.
    let o = OfficeOptions {
        sheets: "Long".into(),
        range: "A1:B10".into(),
        landscape: Some(false),
        ..Default::default()
    };
    let r = Pages::new(&b, "xlsx", &o);
    assert_eq!(r.words.len(), 1);
    assert!(r.sizes[0].0 < r.sizes[0].1);
    assert!(r.text(0).contains("r10") && !r.text(0).contains("r11") && !r.text(0).contains("far"));
}

#[test]
fn separated_text_becomes_a_table_on_as_many_pages_as_needed() {
    let mut t = String::from("Name;Amount;Remark\n");
    for i in 0..150 {
        t += &format!("Person{i};{i},50;\"said; \"\"yes\"\"\"\n");
    }
    let r = Pages::new(t.as_bytes(), "csv", &Default::default());
    assert!(r.words.len() > 1);
    let all: String = (0..r.words.len()).map(|i| r.text(i) + " ").collect();
    for i in 0..150 {
        assert_eq!(all.split(' ').filter(|w| *w == format!("Person{i}")).count(), 1);
    }
    assert!(all.contains("said; \"yes\""));
    let (a, b) = (r.word(0, "0,50"), r.word(0, "11,50"));
    near(a.area.x + a.area.w, b.area.x + b.area.w, 0.5);
}

#[test]
fn slides_take_their_look_from_the_layout_and_hidden_ones_wait_to_be_asked_for() {
    let b = made(
        r#"
import sys
from pptx import Presentation
from pptx.util import Inches,Pt
from pptx.dml.color import RGBColor
from pptx.enum.shapes import MSO_SHAPE
p=Presentation()
s=p.slides.add_slide(p.slide_layouts[1]); s.shapes.title.text='Harbour'
f=s.placeholders[1].text_frame; f.text='First point'; q=f.add_paragraph(); q.text='Deeper'; q.level=1
s.notes_slide.notes_text_frame.text='Speak slowly'
s=p.slides.add_slide(p.slide_layouts[6])
b=s.shapes.add_shape(MSO_SHAPE.RECTANGLE,Inches(1),Inches(1),Inches(2),Inches(1)); b.fill.solid(); b.fill.fore_color.rgb=RGBColor(10,120,60)
r=s.shapes.add_picture(sys.argv[2],Inches(5),Inches(1),Inches(2),Inches(1)); r.crop_left=.5
t=s.shapes.add_table(2,2,Inches(1),Inches(3),Inches(4),Inches(1)).table; t.cell(0,0).text='c00'; t.cell(1,1).text='c11'
x=s.shapes.add_textbox(Inches(5),Inches(3),Inches(3),Inches(1)).text_frame; x.text='go '; u=x.paragraphs[0].add_run(); u.text='there'; u.hyperlink.address='https://example.org/t'
s=p.slides.add_slide(p.slide_layouts[6]); s._element.set('show','0'); s.shapes.add_textbox(0,0,Inches(3),Inches(1)).text_frame.text='concealed'
p.save(sys.argv[1])
"#,
    );
    let r = Pages::new(&b, "pptx", &Default::default());
    assert_eq!(r.words.len(), 2);
    assert_eq!(r.sizes[0], (720.0, 540.0));
    let (title, point, deeper) = (r.word(0, "Harbour"), r.word(0, "First"), r.word(0, "Deeper"));
    near(title.area.x + title.area.w / 2.0, 360.0, 2.0);
    assert!(title.area.y < point.area.y && point.area.y < deeper.area.y && deeper.area.x > point.area.x);
    assert!(r.text(0).contains("• First point"), "{}", r.text(0));
    assert_eq!(r.colour(1, 80.0, 80.0), [10, 120, 60]);
    assert_eq!(r.colour(1, 430.0, 100.0), [200, 30, 30]);
    near(r.word(1, "c11").area.x, 72.0 + 144.0 + 7.2, 1.5);
    assert_eq!(r.links(), ["https://example.org/t"]);
    assert_eq!(r.note("slides-hidden"), Some("1"));
    let o = OfficeOptions {
        hidden_slides: true,
        notes: true,
        ..Default::default()
    };
    let r = Pages::new(&b, "pptx", &o);
    assert_eq!(r.words.len(), 4);
    assert!(r.text(2).contains("concealed"));
    assert!(r.text(3).contains("Speak slowly") && r.text(3).contains("Harbour"));
}

#[test]
fn a_saved_web_page_keeps_its_boxes_lists_tables_and_links() {
    let mut png = std::io::Cursor::new(vec![]);
    let red = image::RgbImage::from_pixel(80, 40, image::Rgb([200, 30, 30]));
    red.write_to(&mut png, image::ImageFormat::Png).unwrap();
    let rows: String = (0..70).map(|i| format!("<tr><td>row{i}<td class=n>{i}.5")).collect();
    let page = format!(
        "<!DOCTYPE html><title>Name</title><style>body{{font-family:Arial}} .box{{background:#102030;color:#fff;padding:10px}}\
         .n{{text-align:right}} table{{width:100%}} .two{{display:grid;grid-template-columns:1fr 1fr}} @media screen{{p{{display:none}}}}</style>\
         <h1 id=top>Survey</h1><p>Caf&eacute; &amp; more on <a href='https://example.org/w'>site</a> and <a href='#end'>end</a>.</p>\
         <div class=box>boxed</div><div class=two><div>left</div><div>right</div></div>\
         <ol start=3><li>three<li>four</ol><img src='data:image/png;base64,{}' width=100><script>alert(1)</script>\
         <table><thead><tr><th>Head<th>Sum</thead>{rows}</table><p id=end>Last words</p>",
        ff_convert::text::base64(png.get_ref())
    );
    let r = Pages::web(&page, Some([612.0, 792.0, 72.0]));
    assert!(r.words.len() >= 2);
    assert_eq!(r.sizes[0], (612.0, 792.0));
    let t = r.text(0);
    for w in ["Survey", "Café & more", "3. three", "4. four"] {
        assert!(t.contains(w), "{w}: {t}");
    }
    assert!(!t.contains("Name") && !t.contains("alert"), "{t}");
    let b = r.word(0, "boxed").area;
    assert_eq!(
        r.colour(0, 500.0, b.y + b.h / 2.0),
        [0x10, 0x20, 0x30],
        "the box is as wide as the page"
    );
    let (left, right) = (r.word(0, "left"), r.word(0, "right"));
    near(left.area.y, right.area.y, 0.5);
    near(right.area.x, 306.0, 1.0);
    let four = r.word(0, "four").area;
    assert_eq!(r.colour(0, 100.0, four.y + four.h + 30.0), [200, 30, 30]);
    let all: String = (0..r.words.len()).map(|i| r.text(i) + " ").collect();
    for i in 0..70 {
        assert_eq!(all.split(' ').filter(|w| *w == format!("row{i}")).count(), 1, "row{i}");
    }
    assert!(r.text(1).starts_with("Head Sum"), "{}", r.text(1));
    let end = r.word(0, "1.5").area;
    near(end.x + end.w, 540.0, 3.0);
    assert_eq!(r.links(), ["https://example.org/w"]);
    assert!(r.note("active-content-removed").is_some());
    // The page's own wish counts when nobody chose a size of paper.
    let r = Pages::web("<style>@page{size:A5 landscape}</style>x", None);
    near(r.sizes[0].0, 595.3, 1.0);
}

#[test]
fn odd_web_pages_end_in_a_page() {
    let deep = "<div style='border:1px solid'>".repeat(3000) + "x";
    let tables = "<table><tr><td>".repeat(300) + "x";
    let many = format!("<style>{}</style><p>x", "a b c d e{color:red}".repeat(3000));
    let list = [
        "",
        "<",
        "<a",
        "</",
        "<!--",
        "<p style='",
        "<table><td colspan=99999 rowspan=99999>x",
        "<li>x",
        "&#xFFFFFFFF;x",
        "<style>*{margin:-9999px;width:0;font-size:9999em;line-height:-1}</style><p>x",
        "<style>:root{--a:var(--b)var(--b);--b:var(--a)var(--a)}p{color:var(--a)}</style><p>x",
        "<img src='data:image/png;base64,AAAA' alt=gone>",
        "<table></table>",
        "<style>{</style>",
        "<ol><li></ol>",
        "é<ü ß=ö>",
        "<style>p{width:-5%;padding:1e300px;border:9e9px solid red}</style><p>x",
        "<div style='display:grid;grid-template-columns:repeat(99999,1px)'><p>x</div>",
        &deep,
        &tables,
        &many,
    ];
    for t in list {
        let (pdf, _) = markup::html_built_in(t.as_bytes(), None, Default::default())
            .unwrap_or_else(|e| panic!("{}: {e}", &t[..t.len().min(80)]));
        assert!(!Doc::open(&pdf, None).unwrap().page_ids().is_empty());
    }
}

const ODF: &str = "xmlns:office=\"urn:oasis:names:tc:opendocument:xmlns:office:1.0\" xmlns:style=\"urn:oasis:names:tc:opendocument:xmlns:style:1.0\" xmlns:text=\"urn:oasis:names:tc:opendocument:xmlns:text:1.0\" xmlns:table=\"urn:oasis:names:tc:opendocument:xmlns:table:1.0\" xmlns:draw=\"urn:oasis:names:tc:opendocument:xmlns:drawing:1.0\" xmlns:fo=\"urn:oasis:names:tc:opendocument:xmlns:xsl-fo-compatible:1.0\" xmlns:svg=\"urn:oasis:names:tc:opendocument:xmlns:svg-compatible:1.0\" xmlns:xlink=\"http://www.w3.org/1999/xlink\" xmlns:number=\"urn:oasis:names:tc:opendocument:xmlns:datastyle:1.0\"";
/// An OpenDocument file with its own styles, body and page styles.
fn open_document(kind: &str, own: &str, body: &str, pages: &str) -> Vec<u8> {
    let mut png = std::io::Cursor::new(vec![]);
    let red = image::RgbImage::from_pixel(80, 40, image::Rgb([200, 30, 30]));
    red.write_to(&mut png, image::ImageFormat::Png).unwrap();
    let content = format!("<office:document-content {ODF}><office:automatic-styles>{own}</office:automatic-styles><office:body><office:{kind}>{body}</office:{kind}></office:body></office:document-content>");
    let styles = format!("<office:document-styles {ODF}><office:automatic-styles><style:page-layout style:name=\"L\"><style:page-layout-properties fo:page-width=\"21cm\" fo:page-height=\"14.8cm\" fo:margin=\"2cm\"/></style:page-layout></office:automatic-styles><office:master-styles><style:master-page style:name=\"Standard\" style:page-layout-name=\"L\">{pages}</style:master-page></office:master-styles></office:document-styles>");
    package(&[
        (
            "mimetype".into(),
            format!("application/vnd.oasis.opendocument.{kind}").into_bytes(),
        ),
        ("content.xml".into(), content.into_bytes()),
        ("styles.xml".into(), styles.into_bytes()),
        ("Pictures/p.png".into(), png.into_inner()),
    ])
    .unwrap()
}

#[test]
fn dots_and_numbers_of_web_lists_begin_at_the_same_place() {
    let b = "<ol start='3'><li>Measure</li></ol><p>Between</p><ul><li>Levels<ul><li>deeper</li></ul></li></ul>";
    let r = Pages::web(b, None);
    near(r.word(0, "3.").area.x, r.word(0, "•").area.x, 0.6);
    near(r.word(0, "Measure").area.x, r.word(0, "Levels").area.x, 0.1);
}

#[test]
fn an_open_document_text_keeps_styles_lists_tables_and_notes() {
    let own = "<style:style style:name=\"A\" style:family=\"paragraph\"><style:paragraph-properties fo:text-align=\"end\" fo:break-before=\"page\"/><style:text-properties fo:font-size=\"20pt\"/></style:style>\
        <style:style style:name=\"B\" style:family=\"text\"><style:text-properties fo:font-weight=\"bold\" fo:color=\"#0000ff\"/></style:style>\
        <style:style style:name=\"C\" style:family=\"table-cell\"><style:table-cell-properties fo:background-color=\"#203040\" fo:padding=\"0.1cm\"/></style:style>\
        <style:style style:name=\"K\" style:family=\"table-column\"><style:table-column-properties style:column-width=\"5cm\"/></style:style>\
        <text:list-style style:name=\"N\"><text:list-level-style-number text:level=\"1\" style:num-format=\"a\" style:num-suffix=\")\"><style:list-level-properties><style:list-level-label-alignment fo:text-indent=\"-0.5cm\" fo:margin-left=\"1cm\"/></style:list-level-properties></text:list-level-style-number></text:list-style>";
    let body = "<text:h text:outline-level=\"1\">Heading</text:h><text:p>Plain <text:span text:style-name=\"B\">bold</text:span><text:s text:c=\"3\"/>text<text:note text:note-class=\"footnote\"><text:note-citation>1</text:note-citation><text:note-body><text:p>Below here</text:p></text:note-body></text:note> <text:a xlink:href=\"https://example.org/o\">site</text:a><text:tab/>tabbed</text:p>\
        <text:list text:style-name=\"N\"><text:list-item><text:p>first</text:p></text:list-item><text:list-item><text:p>second</text:p></text:list-item></text:list>\
        <table:table><table:table-column table:style-name=\"K\" table:number-columns-repeated=\"2\"/><table:table-row><table:table-cell table:style-name=\"C\" table:number-columns-spanned=\"2\"><text:p>wide</text:p></table:table-cell><table:covered-table-cell/></table:table-row><table:table-row><table:table-cell><text:p>x1</text:p></table:table-cell><table:table-cell><text:p>x2</text:p></table:table-cell></table:table-row></table:table>\
        <text:p><draw:frame text:anchor-type=\"as-char\" svg:width=\"3cm\" svg:height=\"1.5cm\"><draw:image xlink:href=\"Pictures/p.png\"/></draw:frame></text:p><text:p text:style-name=\"A\">Next</text:p>";
    let head = "<style:header><text:p>Top <text:page-number/>/<text:page-count/></text:p></style:header>";
    let r = Pages::new(&open_document("text", own, body, head), "odt", &Default::default());
    assert_eq!(r.words.len(), 2);
    near(r.sizes[0].0, 595.3, 1.0);
    near(r.sizes[0].1, 419.5, 1.0);
    let t = r.text(0);
    for w in [
        "Top 1/2",
        "Heading",
        "a) first",
        "b) second",
        "wide",
        "tabbed",
        "Below here",
    ] {
        assert!(t.contains(w), "{w}: {t}");
    }
    near(r.word(0, "first").area.x, 56.7 + 28.3, 1.0);
    // A table without a width of its own is as wide as the text.
    near(r.word(0, "x2").area.x - r.word(0, "x1").area.x, 240.9, 1.0);
    let w = r.word(0, "wide").area;
    assert_eq!(
        r.colour(0, 300.0, w.y + 3.0),
        [0x20, 0x30, 0x40],
        "the wide cell covers both columns"
    );
    let x = r.word(0, "x1").area;
    assert_eq!(r.colour(0, 80.0, x.y + 30.0), [200, 30, 30]);
    let n = r.word(1, "Next").area;
    near(n.x + n.w, 538.6, 1.5);
    assert!(n.h > 12.0);
    assert_eq!(r.links(), ["https://example.org/o"]);
}

#[test]
fn an_open_document_workbook_shows_its_cells_as_they_were_stored() {
    let own = "<style:style style:name=\"K\" style:family=\"table-column\"><style:table-column-properties style:column-width=\"3cm\"/></style:style>\
        <style:style style:name=\"H\" style:family=\"table\"><style:table-properties table:display=\"false\"/></style:style>\
        <number:number-style style:name=\"R\"><style:text-properties fo:color=\"#ff0000\"/><style:map style:condition=\"value()&gt;=0\" style:apply-style-name=\"R0\"/></number:number-style><number:number-style style:name=\"R0\"/>\
        <style:style style:name=\"C\" style:family=\"table-cell\" style:data-style-name=\"R\"><style:table-cell-properties fo:background-color=\"#aabbcc\"/></style:style>";
    let body = "<table:table table:name=\"One\"><table:table-column table:style-name=\"K\" table:number-columns-repeated=\"3\"/>\
        <table:table-row><table:table-cell table:style-name=\"C\" office:value-type=\"float\" office:value=\"-5\"><text:p>(5,00)</text:p></table:table-cell><table:table-cell table:number-columns-repeated=\"2\" office:value-type=\"string\"><text:p>twice</text:p></table:table-cell></table:table-row>\
        <table:table-row table:number-rows-repeated=\"1048000\"><table:table-cell table:number-columns-repeated=\"16384\"/></table:table-row></table:table>\
        <table:table table:name=\"Two\" table:style-name=\"H\"><table:table-row><table:table-cell><text:p>secret</text:p></table:table-cell></table:table-row></table:table>";
    let b = open_document(
        "spreadsheet",
        own,
        body,
        "<style:header><text:p><text:sheet-name/> &amp; <text:page-number/></text:p></style:header>",
    );
    let r = Pages::new(&b, "ods", &Default::default());
    assert_eq!(r.words.len(), 1);
    let t = r.text(0);
    assert_eq!(t.matches("twice").count(), 2, "{t}");
    assert!(
        t.contains("(5,00)") && t.contains("One & 1") && !t.contains("secret"),
        "{t}"
    );
    let n = r.word(0, "(5,00)").area;
    near(n.x + n.w, 56.7 + 85.0, 4.0);
    assert_eq!(r.colour(0, 60.0, n.y + 4.0), [0xAA, 0xBB, 0xCC]);
    assert_eq!(r.note("sheets-hidden"), Some("Two"));
}

#[test]
fn large_numbers_and_errors_of_an_open_workbook_are_not_changed() {
    let own = "<style:style style:name=\"K\" style:family=\"table-column\"><style:table-column-properties style:column-width=\"1.6cm\"/></style:style>";
    let cell = |v: &str| {
        format!("<table:table-row><table:table-cell office:value-type=\"float\" office:value=\"{v}\"><text:p>{v}</text:p></table:table-cell></table:table-row>")
    };
    let body = format!(
        "<table:table table:name=\"One\"><table:table-column table:style-name=\"K\"/>{}{}<table:table-row><table:table-cell xmlns:calcext=\"urn:org:documentfoundation:names:experimental:calc:xmlns:calcext:1.0\" office:value-type=\"string\" office:string-value=\"\" calcext:value-type=\"error\"><text:p>#N/A</text:p></table:table-cell></table:table-row></table:table>",
        cell("123456789012345"),
        cell("7")
    );
    let r = Pages::new(
        &open_document("spreadsheet", own, &body, ""),
        "ods",
        &Default::default(),
    );
    assert!(
        r.text(0).starts_with("1.2") && r.text(0).contains("E+14"),
        "{}",
        r.text(0)
    );
    let end = |t: &str| r.word(0, t).area.right();
    near(end("#N/A"), end("7"), 1.5);
}

#[test]
fn rich_text_keeps_looks_tables_fields_and_letters_of_old_alphabets() {
    let t = r#"{\rtf1\ansi\ansicpg1252\deff0{\fonttbl{\f0 Arial;}{\f1\fcharset204 Arial;}}{\colortbl;\red32\green48\blue64;}{\*\generator Any program;}{\info{\author Somebody}}
\paperw11906\paperh8391\margl1134\margr1134\margt1134\margb1134{\header\pard Top {\field{\*\fldinst PAGE}{\fldrslt 9}}/{\field{\*\fldinst NUMPAGES}{\fldrslt 9}}\par}
\pard\fs24 Caf\'e9 {\b bold} \u8364? {\f1 \'cf\'f0} {\v unseen}{\field{\*\fldinst HYPERLINK "https://example.org/r"}{\fldrslt site}}{\super\chftn}{\footnote\pard {\super\chftn} Below here\par}\par
\pard\li720\fi-360{\listtext 1.\tab}first\par
\trowd\trgaph100\cellx2835\clcbpat1\cellx5670\pard\intbl x1\cell x2\cell\row
\trowd\trgaph100\clmgf\cellx2835\clmrg\cellx5670\pard\intbl joined\cell\cell\row
\pard\qr\page Next\par}"#;
    let r = Pages::new(t.as_bytes(), "rtf", &Default::default());
    assert_eq!(r.words.len(), 2);
    near(r.sizes[0].1, 419.5, 1.0);
    let t = r.text(0);
    for w in [
        "Top 1/2",
        "Café bold € Пр site",
        "1. first",
        "x1 x2",
        "joined",
        "Below here",
    ] {
        assert!(t.contains(w), "{w}: {t}");
    }
    for w in ["unseen", "Any program", "Somebody", "PAGE", "Arial"] {
        assert!(!t.contains(w), "{w}: {t}");
    }
    near(r.word(0, "first").area.x, 56.7 + 36.0, 1.0);
    let x = r.word(0, "x2").area;
    near(x.x, 56.7 + 141.75 + 5.0, 1.5);
    assert_eq!(r.colour(0, x.x + 60.0, x.y + 4.0), [32, 48, 64]);
    let n = r.word(1, "Next").area;
    near(n.x + n.w, 538.6, 1.5);
    assert_eq!(r.links(), ["https://example.org/r"]);
}

#[test]
fn damaged_open_documents_and_rich_text_end_in_an_error_or_a_page() {
    let loops = "<style:style style:name=\"A\" style:family=\"paragraph\" style:parent-style-name=\"A\"/>";
    let body = "<text:p text:style-name=\"A\">Loop</text:p>";
    let r = Pages::new(&open_document("text", loops, body, ""), "odt", &Default::default());
    assert_eq!(r.text(0), "Loop");
    let away = "<text:p><draw:frame svg:width=\"3cm\" svg:height=\"1cm\"><draw:image xlink:href=\"https://example.org/p.png\"/></draw:frame></text:p>";
    let r = Pages::new(&open_document("text", "", away, ""), "odt", &Default::default());
    assert!(r.note("office-left-out").unwrap().contains("pictures"));
    let deep = "<text:section>".repeat(150) + "<text:p>x</text:p>" + &"</text:section>".repeat(150);
    let _ = office::built_in(&open_document("text", "", &deep, ""), "odt", &Default::default());
    let huge = "<table:table><table:table-row table:number-rows-repeated=\"9999999\"><table:table-cell table:number-columns-repeated=\"99999\"><text:p>x</text:p></table:table-cell></table:table-row></table:table>";
    let _ = office::built_in(&open_document("spreadsheet", "", huge, ""), "ods", &Default::default());
    for k in ["odt", "ods"] {
        assert!(office::built_in(b"PK\x03\x04nothing", k, &Default::default()).is_err());
    }
    assert!(office::built_in(b"no", "rtf", &Default::default()).is_err());
    let good = r"{\rtf1{\fonttbl{\f0 Arial;}}\pard a\'e9\u8364?{\footnote b\par}{\header c}\trowd\cellx900\intbl d\cell\row{\pict\pngblip 8950}{\field{\*\fldinst PAGE}{\fldrslt 1}}\sect\cols3 e\par}";
    let mut seed = 11u32;
    let mut next = |n: usize| {
        seed = seed.wrapping_mul(1_103_515_245).wrapping_add(12_345);
        (seed >> 8) as usize % n
    };
    for _ in 0..300 {
        let mut t = good.as_bytes().to_vec();
        for _ in 0..3 {
            let i = next(t.len());
            t[i] = br"0159{}\-' ab"[next(12)];
        }
        let _ = office::built_in(&t, "rtf", &Default::default());
        let _ = office::built_in(&good.as_bytes()[..next(good.len())], "rtf", &Default::default());
    }
    let open = "{\\rtf1".to_owned() + &"{".repeat(100_000);
    let _ = office::built_in(open.as_bytes(), "rtf", &Default::default());
}

#[test]
fn files_name_no_program_and_old_formats_say_what_to_do() {
    let r = Pages::new(&word(&p("Text"), &[]), "docx", &Default::default());
    let raw = String::from_utf8_lossy(&r.pdf);
    assert!(!raw.contains("/Producer") && !raw.contains("/Creator") && !raw.contains("/Author"));
    for (kind, new) in [("doc", ".docx"), ("xls", ".xlsx"), ("ppt", ".pptx"), ("odp", ".pptx")] {
        match office::built_in(b"\xD0\xCF\x11\xE0\xA1\xB1\x1A\xE1", kind, &Default::default()) {
            Err(FfError::UnsupportedFormat { what }) => assert!(what.contains(new), "{what}"),
            e => panic!("{kind}: {e:?}"),
        }
    }
}

#[test]
fn damaged_and_hostile_files_end_in_an_error_or_a_page() {
    let deep = "<w:tbl><w:tr><w:tc>".repeat(60) + "<w:p/>" + &"</w:tc></w:tr></w:tbl>".repeat(60);
    let long = p(&"x".repeat(50_000));
    let odd = "<w:tbl><w:tblGrid><w:gridCol w:w=\"-5\"/><w:gridCol w:w=\"99999999999\"/></w:tblGrid><w:tr><w:trPr><w:trHeight w:val=\"1e99\"/></w:trPr><w:tc><w:tcPr><w:gridSpan w:val=\"900000\"/></w:tcPr><w:p><w:pPr><w:ind w:left=\"-99999999\"/><w:spacing w:line=\"-1\"/></w:pPr><w:r><w:rPr><w:sz w:val=\"9999999\"/></w:rPr><w:t>big</w:t></w:r></w:p></w:tc></w:tr></w:tbl><w:sectPr><w:pgSz w:w=\"0\" w:h=\"-7\"/><w:pgMar w:left=\"999999\" w:top=\"999999\"/><w:cols w:num=\"4000\"/></w:sectPr>";
    for body in [
        deep.as_str(),
        &long,
        odd,
        "",
        "<w:p><w:r><w:fldChar w:fldCharType=\"end\"/></w:r></w:p>",
    ] {
        let _ = office::built_in(&word(body, &[]), "docx", &Default::default());
    }
    // A letter taller than the page is on one page, not on all of them.
    let tall = "<w:p><w:r><w:rPr><w:sz w:val=\"1600\"/></w:rPr><w:t>I</w:t></w:r></w:p>";
    assert_eq!(Pages::new(&word(tall, &[]), "docx", &Default::default()).words.len(), 1);
    // A style that is based on itself, and a list that points to itself.
    let styles = "<w:styles @><w:style w:type=\"paragraph\" w:default=\"1\" w:styleId=\"A\"><w:basedOn w:val=\"B\"/></w:style><w:style w:type=\"paragraph\" w:styleId=\"B\"><w:basedOn w:val=\"A\"/></w:style></w:styles>";
    let r = Pages::new(
        &word(&p("Looped"), &[("styles", "styles.xml", styles)]),
        "docx",
        &Default::default(),
    );
    assert_eq!(r.text(0), "Looped");
    // Pictures are never fetched.
    let away = "<w:p><w:r><w:drawing><wp:inline xmlns:wp=\"wp\"><wp:extent cx=\"99\" cy=\"99\"/><a:graphic xmlns:a=\"a\"><a:graphicData><pic:pic xmlns:pic=\"p\"><pic:blipFill><a:blip r:link=\"r0\"/></pic:blipFill></pic:pic></a:graphicData></a:graphic></wp:inline></w:drawing></w:r></w:p>";
    let r = Pages::new(&word(away, &[]), "docx", &Default::default());
    assert!(r.note("office-left-out").unwrap().contains("pictures"));
    // Every kind of damage to the text of a file.
    let good = "<w:p><w:pPr><w:jc w:val=\"both\"/><w:tabs><w:tab w:val=\"right\" w:pos=\"4000\"/></w:tabs></w:pPr><w:r><w:rPr><w:sz w:val=\"30\"/></w:rPr><w:t>One two</w:t><w:tab/><w:t>three</w:t></w:r></w:p><w:tbl><w:tblGrid><w:gridCol w:w=\"900\"/></w:tblGrid><w:tr><w:tc><w:p/></w:tc></w:tr></w:tbl>";
    let mut seed = 7u32;
    let mut next = |n: usize| {
        seed = seed.wrapping_mul(1_103_515_245).wrapping_add(12_345);
        (seed >> 8) as usize % n
    };
    for _ in 0..150 {
        let mut t = good.as_bytes().to_vec();
        for _ in 0..3 {
            let i = next(t.len());
            t[i] = b"0123456789-.\"<>/ wpr"[next(20)];
        }
        let _ = office::built_in(&word(&String::from_utf8(t).unwrap(), &[]), "docx", &Default::default());
    }
    let whole = word(good, &[]);
    for n in (0..whole.len()).step_by(whole.len() / 20) {
        assert!(office::built_in(&whole[..n], "docx", &Default::default()).is_err());
    }
    for k in ["xlsx", "pptx"] {
        assert!(
            office::built_in(&whole, k, &Default::default()).is_err(),
            "a document under the name of another"
        );
        assert!(office::built_in(b"PK\x03\x04nothing", k, &Default::default()).is_err());
    }
}

/// A chart with one series per colour, as programs write it.
fn chart(kind: &str, series: &[(&str, &[&str])]) -> String {
    let own: String = series
        .iter()
        .enumerate()
        .map(|(i, (colour, v))| {
            let v: String = v.iter().enumerate().map(|(k, v)| format!("<c:pt idx=\"{k}\"><c:v>{v}</c:v></c:pt>")).collect();
            format!("<c:ser><c:idx val=\"{i}\"/><c:order val=\"{i}\"/><c:tx><c:strRef><c:f>S</c:f><c:strCache><c:ptCount val=\"1\"/><c:pt idx=\"0\"><c:v>Series{i}</c:v></c:pt></c:strCache></c:strRef></c:tx><c:spPr><a:solidFill><a:srgbClr val=\"{colour}\"/></a:solidFill></c:spPr><c:cat><c:strLit><c:ptCount val=\"3\"/><c:pt idx=\"0\"><c:v>Alpha</c:v></c:pt><c:pt idx=\"1\"><c:v>Beta</c:v></c:pt><c:pt idx=\"2\"><c:v>Gamma</c:v></c:pt></c:strLit></c:cat><c:val><c:numRef><c:f>V</c:f><c:numCache><c:formatCode>General</c:formatCode><c:ptCount val=\"3\"/>{v}</c:numCache></c:numRef></c:val></c:ser>")
        })
        .collect();
    format!("<c:chartSpace xmlns:c=\"http://schemas.openxmlformats.org/drawingml/2006/chart\" xmlns:a=\"http://schemas.openxmlformats.org/drawingml/2006/main\"><c:chart><c:autoTitleDeleted val=\"1\"/><c:plotArea><c:layout/><c:{kind}><c:barDir val=\"col\"/><c:grouping val=\"clustered\"/>{own}<c:axId val=\"1\"/><c:axId val=\"2\"/></c:{kind}><c:catAx><c:axId val=\"1\"/><c:scaling/><c:axPos val=\"b\"/><c:crossAx val=\"2\"/></c:catAx><c:valAx><c:axId val=\"2\"/><c:scaling><c:max val=\"100\"/><c:min val=\"0\"/></c:scaling><c:axPos val=\"l\"/><c:numFmt formatCode=\"General\" sourceLinked=\"0\"/><c:crossAx val=\"1\"/></c:valAx></c:plotArea><c:legend><c:legendPos val=\"b\"/></c:legend></c:chart></c:chartSpace>")
}
/// A chart 300 by 200 points inside a text.
fn with_chart(xml: &str) -> Vec<u8> {
    let body = format!(
        "{}<w:p><w:r><w:drawing><wp:inline xmlns:wp=\"http://schemas.openxmlformats.org/drawingml/2006/wordprocessingDrawing\"><wp:extent cx=\"3810000\" cy=\"2540000\"/><wp:docPr id=\"1\" name=\"c\"/><a:graphic xmlns:a=\"http://schemas.openxmlformats.org/drawingml/2006/main\"><a:graphicData uri=\"http://schemas.openxmlformats.org/drawingml/2006/chart\"><c:chart xmlns:c=\"http://schemas.openxmlformats.org/drawingml/2006/chart\" r:id=\"r0\"/></a:graphicData></a:graphic></wp:inline></w:drawing></w:r></w:p>{}",
        p("Before"),
        p("After")
    );
    word(&body, &[("chart", "charts/chart1.xml", xml)])
}
/// How high every upright bar of a colour is, from the left, in points.
fn bars(p: &Pages, page: usize, colour: [u8; 3]) -> Vec<f32> {
    let v = Pdfium::get().unwrap().open(p.pdf.clone(), None).unwrap();
    let i = v.render(page, 144.0).unwrap();
    let (mut out, mut last) = (vec![], 0u32);
    for x in 0..i.width() {
        // The longest piece, because a sign of the legend can stand below a bar.
        let (mut n, mut run) = (0, 0);
        for y in 0..i.height() {
            run = if i.get_pixel(x, y).0[..3] == colour { run + 1 } else { 0 };
            n = n.max(run);
        }
        if n > last && last == 0 {
            out.push(0.0f32);
        }
        if let Some(o) = out.last_mut() {
            *o = o.max(n as f32 / 2.0);
        }
        last = n;
    }
    // The legend has a small square of the same colour.
    out.retain(|h| *h > 9.0);
    out
}

#[test]
fn bars_of_a_chart_in_a_text_are_as_high_as_their_numbers() {
    let x = chart(
        "barChart",
        &[("CC0000", &["25", "50", "100"]), ("0000CC", &["80", "60", "40"])],
    );
    let d = Pages::new(&with_chart(&x), "docx", &Default::default());
    let (a, b) = (bars(&d, 0, [204, 0, 0]), bars(&d, 0, [0, 0, 204]));
    assert_eq!((a.len(), b.len()), (3, 3), "{a:?} {b:?}");
    for (h, part) in a.iter().chain(&b).zip([0.25, 0.5, 1.0, 0.8, 0.6, 0.4]) {
        near(h / a[2], part, 0.02);
    }
    for t in ["Alpha", "Beta", "Gamma", "Series0", "Series1", "100"] {
        d.word(0, t);
    }
    assert!(d.word(0, "After").area.y > d.word(0, "Before").area.y + 200.0);
    assert_eq!(d.note("office-left-out"), None);
}

#[test]
fn a_chart_without_stored_numbers_takes_them_from_the_cells() {
    let b = made(
        "import sys
from openpyxl import Workbook
from openpyxl.chart import BarChart,Reference
w=Workbook();s=w.active;s.title='Data'
for r in [('Month','North'),('Alpha',10),('Beta',20),('Gamma',40)]: s.append(r)
c=BarChart();c.add_data(Reference(s,min_col=2,min_row=1,max_row=4),titles_from_data=True);c.set_categories(Reference(s,min_col=1,min_row=2,max_row=4))
c.series[0].graphicalProperties.solidFill='CC0000';c.width=12;c.height=8
s.add_chart(c,'A6')
k=w.create_chartsheet('Big');d=BarChart();d.add_data(Reference(s,min_col=2,min_row=1,max_row=4),titles_from_data=True);d.series[0].graphicalProperties.solidFill='0000CC';k.add_chart(d)
w.save(sys.argv[1])",
    );
    let d = Pages::new(&b, "xlsx", &Default::default());
    assert_eq!(d.sizes.len(), 2);
    for (page, colour) in [(0, [204, 0, 0]), (1, [0, 0, 204])] {
        let h = bars(&d, page, colour);
        assert_eq!(h.len(), 3, "{h:?}");
        near(h[0] / h[2], 0.25, 0.02);
        near(h[1] / h[2], 0.5, 0.02);
    }
    assert!(d.sizes[1].0 > d.sizes[1].1, "a chart sheet lies on its side");
    assert_eq!(d.note("office-left-out"), None);
}

#[test]
fn what_a_chart_loses_is_named_with_its_place() {
    let b = made(
        "import sys
from pptx import Presentation
from pptx.chart.data import CategoryChartData
from pptx.enum.chart import XL_CHART_TYPE as T
from pptx.util import Inches as I
p=Presentation()
for _ in range(2):
  s=p.slides.add_slide(p.slide_layouts[6]);c=CategoryChartData();c.categories=['Alpha','Beta'];c.add_series('One',(1,2));s.shapes.add_chart(T.COLUMN_CLUSTERED,I(1),I(1),I(6),I(4),c)
import io,zipfile
b=io.BytesIO();p.save(b);z=zipfile.ZipFile(b);charts=sorted(n for n in z.namelist() if n.startswith('ppt/charts/chart') and n.endswith('.xml'))
rel=z.read('ppt/slides/_rels/slide2.xml.rels').decode();deep=[n for n in charts if n.split('/')[-1] in rel][0]
o=zipfile.ZipFile(sys.argv[1],'w')
for n in z.namelist(): o.writestr(n,z.read(n).replace(b'c:barChart>',b'c:bar3DChart>') if n==deep else z.read(n))
o.close()",
    );
    let d = Pages::new(&b, "pptx", &Default::default());
    d.word(1, "Beta");
    let n = d.note("office-left-out").unwrap();
    assert!(n.contains("slide 2") && !n.contains("slide 1"), "{n}");
    // A kind that is not drawn stays an empty frame and is said.
    let x = chart("surfaceChart", &[("CC0000", &["25", "50", "100"])]);
    let d = Pages::new(&with_chart(&x), "docx", &Default::default());
    assert!(d.note("office-left-out").unwrap().contains("charts"));
    assert!(!d.text(0).contains("Alpha"));
}

#[test]
fn a_print_area_is_followed_or_named() {
    let book = |area: &str| {
        made(&format!(
            "import sys,io,zipfile
from openpyxl import Workbook
w=Workbook();s=w.active;s.title='Data'
s['A1']='inside';s['A9']='outside';s.print_area='A1:B2';b=io.BytesIO();w.save(b)
z=zipfile.ZipFile(b);o=zipfile.ZipFile(sys.argv[1],'w')
for n in z.namelist():
  t=z.read(n)
  if n=='xl/workbook.xml':
    assert b\"'Data'!$A$1:$B$2\" in t
    t=t.replace(b\"'Data'!$A$1:$B$2\",b\"{area}\")
  o.writestr(n,t)
o.close()"
        ))
    };
    let d = Pages::new(&book("'Data'!$A$1:$B$2"), "xlsx", &Default::default());
    assert_eq!((d.text(0).as_str(), d.note("office-left-out")), ("inside", None));
    let d = Pages::new(&book("OFFSET(Data!$A$1,0,0,2,2)"), "xlsx", &Default::default());
    assert!(d.text(0).contains("outside"));
    assert!(d.note("office-left-out").unwrap().contains("print areas"));
}

#[test]
fn damaged_charts_end_in_a_page() {
    let good = chart("barChart", &[("CC0000", &["25", "50", "100"])]);
    let swaps = [
        ("<c:v>25</c:v>", "<c:v>NaN</c:v>"),
        ("<c:v>25</c:v>", "<c:v>1e308</c:v>"),
        ("<c:v>100</c:v>", "<c:v>-1e308</c:v>"),
        ("<c:ptCount val=\"3\"/>", "<c:ptCount val=\"4294967295\"/>"),
        ("idx=\"2\"", "idx=\"4000000000\""),
        ("<c:max val=\"100\"/>", "<c:max val=\"-5\"/><c:logBase val=\"10\"/>"),
        ("<c:max val=\"100\"/>", "<c:logBase val=\"1\"/>"),
        ("<c:scaling/>", "<c:scaling><c:min val=\"inf\"/></c:scaling>"),
        ("<c:crossAx val=\"1\"/>", "<c:crossAx val=\"1\"/><c:majorUnit val=\"1e-300\"/>"),
        ("<c:axId val=\"1\"/>", ""),
        ("<c:layout/>", "<c:layout><c:manualLayout><c:x val=\"9e99\"/><c:y val=\"-3\"/><c:w val=\"0\"/><c:h val=\"NaN\"/></c:manualLayout></c:layout>"),
        ("<c:plotArea>", ""),
    ];
    for (a, b) in swaps {
        for kind in [
            "barChart",
            "lineChart",
            "areaChart",
            "pieChart",
            "scatterChart",
            "bubbleChart",
            "radarChart",
            "stockChart",
        ] {
            let x = good.replace("barChart", kind).replace(a, b);
            if let Ok((pdf, _)) = office::built_in(&with_chart(&x), "docx", &Default::default()) {
                assert!(Pages::of(pdf, vec![]).text(0).contains("After"), "{a} {kind}");
            } else {
                panic!("{a} {b} {kind}");
            }
        }
    }
}

#[test]
fn a_smartart_drawing_in_a_text_is_drawn_from_its_stored_shapes() {
    let body = "<w:p><w:r><w:drawing><wp:inline xmlns:wp=\"http://schemas.openxmlformats.org/drawingml/2006/wordprocessingDrawing\"><wp:extent cx=\"2540000\" cy=\"1270000\"/><a:graphic xmlns:a=\"http://schemas.openxmlformats.org/drawingml/2006/main\"><a:graphicData uri=\"d\"><dgm:relIds xmlns:dgm=\"http://schemas.openxmlformats.org/drawingml/2006/diagram\" r:dm=\"r0\"/></a:graphicData></a:graphic></wp:inline></w:drawing></w:r></w:p>";
    let data = "<dgm:dataModel xmlns:dgm=\"http://schemas.openxmlformats.org/drawingml/2006/diagram\" xmlns:dsp=\"http://schemas.microsoft.com/office/drawing/2008/diagram\"><dsp:dataModelExt relId=\"r1\"/></dgm:dataModel>";
    let shapes = "<dsp:drawing xmlns:dsp=\"http://schemas.microsoft.com/office/drawing/2008/diagram\" xmlns:a=\"http://schemas.openxmlformats.org/drawingml/2006/main\"><dsp:spTree><dsp:nvGrpSpPr/><dsp:grpSpPr/><dsp:sp><dsp:spPr><a:xfrm><a:off x=\"0\" y=\"0\"/><a:ext cx=\"1270000\" cy=\"635000\"/></a:xfrm><a:prstGeom prst=\"rect\"/><a:solidFill><a:srgbClr val=\"00AA00\"/></a:solidFill></dsp:spPr><dsp:txBody><a:bodyPr/><a:p><a:r><a:rPr sz=\"1200\"/><a:t>Planning</a:t></a:r></a:p></dsp:txBody></dsp:sp></dsp:spTree></dsp:drawing>";
    let more = |shapes| {
        [
            ("diagramData", "diagrams/data1.xml", data),
            ("diagramDrawing", "diagrams/drawing1.xml", shapes),
        ]
    };
    let d = Pages::new(&word(body, &more(shapes)), "docx", &Default::default());
    let w = d.word(0, "Planning");
    assert_eq!(d.colour(0, w.area.x - 6.0, w.area.y + 5.0), [0, 170, 0]);
    assert_eq!(d.note("office-left-out"), None);
    let d = Pages::new(&word(body, &more("<x/>")), "docx", &Default::default());
    assert!(d.note("office-left-out").unwrap().contains("SmartArt"));
}

/// Products and totals are calculated locally. Each unsupported or dependent formula is named.
#[test]
fn a_cell_whose_formula_has_no_stored_result_is_named() {
    let b = made(
        r#"
import sys,io,zipfile,openpyxl
wb=openpyxl.Workbook(); ws=wb.active; ws.title='Budget'
ws.append(['Item','Qty','Price','Total'])
ws.append(['Paper',12,4.5,'=B2*C2'])
ws.append(['Toner',2,61,'=B3*C3'])
ws.append(['Total',None,None,'=SUM(D2:D3)'])
ws['A6']='Note'; ws['B6']='=""'
ws['D4'].number_format='0.00'
ws['D7']='=AVERAGE(B2:B3)'
ws['D8']='=SUM(D2:D7)'
ws['D9']='=SUM(D9:D10)'
ws['D10']='=SUM($B$2:$B$3)'
wb.create_sheet('Summary')['B1']='=Budget!D4*2'
buf=io.BytesIO(); wb.save(buf)
# One formula gives an empty text, which is a result like any other.
src=zipfile.ZipFile(buf); out=zipfile.ZipFile(sys.argv[1],'w')
for n in src.namelist():
    t=src.read(n)
    if n=='xl/worksheets/sheet1.xml':
        t=t.replace(b'<v />',b'<v></v>').replace(b'<v/>',b'<v></v>')
        old=b'<c r="B6"><f>""</f><v></v></c>'; assert old in t
        t=t.replace(old,b'<c r="B6" t="str"><f>""</f><v></v></c>')
    out.writestr(n,t)
"#,
    );
    let r = Pages::new(&b, "xlsx", &Default::default());
    assert_eq!(r.note("formulas-empty"), Some("“Budget” D7, D8, D9; “Summary” B1"));
    let text = r.text(0);
    for expected in ["Total", "54", "122", "176.00", "14"] {
        assert!(text.split_whitespace().any(|t| t == expected), "{text}");
    }

    let b = made(
        r#"
import sys,zipfile
ns=' '.join(f'xmlns:{p}="urn:oasis:names:tc:opendocument:xmlns:{n}:1.0"' for p,n in [('office','office'),('table','table'),('text','text')])
cell=lambda t: f'<table:table-cell office:value-type="string"><text:p>{t}</text:p></table:table-cell>'
body=f'<table:table table:name="Budget"><table:table-row>{cell("Total")}<table:table-cell table:formula="of:=1+1"/></table:table-row></table:table>'
z=zipfile.ZipFile(sys.argv[1],'w')
z.writestr('mimetype','application/vnd.oasis.opendocument.spreadsheet')
z.writestr('content.xml',f'<office:document-content {ns}><office:body><office:spreadsheet>{body}</office:spreadsheet></office:body></office:document-content>')
"#,
    );
    let r = Pages::new(&b, "ods", &Default::default());
    assert_eq!(r.note("formulas-empty"), Some("“Budget” B1"));
}
