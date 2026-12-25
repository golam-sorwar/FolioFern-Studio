//! PDF table extraction on made-up pages: striped, wrapped, merged, spaced and across pages.
use ff_convert::*;
use ff_core::*;
use std::process::Command;

/// Minimal PDF writer independent from the application's own, for made-up pages only.
struct Raw {
    objs: Vec<Vec<u8>>,
}
impl Raw {
    fn new() -> Self {
        Self { objs: vec![] }
    }
    fn add(&mut self, b: impl Into<Vec<u8>>) -> usize {
        self.objs.push(b.into());
        self.objs.len()
    }
    fn stream(&mut self, data: &str) -> usize {
        let d = data.as_bytes();
        let mut b = format!("<</Length {}>>stream\n", d.len()).into_bytes();
        b.extend_from_slice(d);
        b.extend_from_slice(b"\nendstream");
        self.add(b)
    }
    fn build(mut self, streams: &[usize]) -> Vec<u8> {
        let font = self.add("<</Type/Font/Subtype/Type1/BaseFont/Helvetica/Encoding/WinAnsiEncoding>>");
        let bold = self.add("<</Type/Font/Subtype/Type1/BaseFont/Helvetica-Bold/Encoding/WinAnsiEncoding>>");
        let pages_id = self.objs.len() + streams.len() + 1;
        let mut kids = vec![];
        for content in streams {
            let page = self.add(format!(
                "<</Type/Page/Parent {} 0 R/MediaBox[0 0 595 842]/Contents {} 0 R/Resources<</Font<</F {} 0 R/B {} 0 R>>>>>>",
                pages_id, content, font, bold
            ));
            kids.push(page);
        }
        let made = self.add(format!(
            "<</Type/Pages/Count {}/Kids[{}]>>",
            kids.len(),
            kids.iter().map(|k| format!("{k} 0 R")).collect::<Vec<_>>().join(" ")
        ));
        assert_eq!(made, pages_id);
        let root = self.add(format!("<</Type/Catalog/Pages {} 0 R>>", pages_id));
        let mut out = b"%PDF-1.7\n".to_vec();
        let mut at = vec![];
        for (i, o) in self.objs.iter().enumerate() {
            at.push(out.len());
            out.extend_from_slice(format!("{} 0 obj\n", i + 1).as_bytes());
            out.extend_from_slice(o);
            out.extend_from_slice(b"\nendobj\n");
        }
        let x = out.len();
        out.extend_from_slice(format!("xref\n0 {}\n0000000000 65535 f \n", at.len() + 1).as_bytes());
        for a in &at {
            out.extend_from_slice(format!("{:010} 00000 n \n", a).as_bytes());
        }
        out.extend_from_slice(
            format!(
                "trailer<</Size {}/Root {} 0 R>>\nstartxref\n{}\n%%EOF\n",
                at.len() + 1,
                root,
                x
            )
            .as_bytes(),
        );
        out
    }
}

fn text(font: &str, size: f32, x: f32, y: f32, t: &str, rgb: &str) -> String {
    format!("BT {rgb} rg /{font} {size} Tf {x} {y} Td ({t}) Tj ET\n")
}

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

fn one_table(pages: &[layout::PageLayout], o: &TableOptions) -> FoundTable {
    let t = tables::collect(pages, o);
    assert_eq!(
        t.len(),
        1,
        "{:?}",
        t.iter()
            .map(|t| (&t.name, t.rows, t.columns, &t.notes))
            .collect::<Vec<_>>()
    );
    t.into_iter().next().unwrap()
}

fn striped() -> Vec<u8> {
    let cols = [60.0, 200.0, 330.0, 450.0, 535.0];
    let mut c = String::new();
    let band_top = 800.0;
    let band_h = 30.0;
    c += &format!("0.1 0.17 0.3 rg 56 {:.1} 483 {band_h} re f\n", band_top - band_h);
    for (k, v) in ["Item", "Code", "Value", "Note"].iter().enumerate() {
        c += &text("B", 12.0, cols[k] + 4.0, band_top - 19.0, v, "1 1 1");
    }
    let top = 730.0;
    let rh = 20.0;
    for i in 0..8 {
        let y = top - i as f32 * rh;
        if i % 2 == 0 {
            for k in 0..4 {
                c += &format!(
                    "0.86 0.9 0.96 rg {:.1} {:.1} {:.1} {:.1} re f\n",
                    cols[k] + 1.0,
                    y - rh + 2.0,
                    cols[k + 1] - cols[k] - 2.0,
                    rh - 4.0
                );
            }
        }
        let vals = [
            format!("Row {i:02}"),
            format!("{:04}", 1000 + i),
            format!("{i},50"),
            format!("tail {i}"),
        ];
        for (k, v) in vals.iter().enumerate() {
            c += &text("F", 10.0, cols[k] + 3.0, y - 13.0, v, "0 0 0");
        }
    }
    let mut r = Raw::new();
    let s = r.stream(&c);
    r.build(&[s])
}

fn striped_leading_plain() -> Vec<u8> {
    let cols = [60.0, 200.0, 330.0, 450.0, 535.0];
    let mut c = String::new();
    let top = 760.0;
    let rh = 20.0;
    for i in 0..8 {
        let y = top - i as f32 * rh;
        if i % 2 == 1 {
            for k in 0..4 {
                c += &format!(
                    "0.86 0.9 0.96 rg {:.1} {:.1} {:.1} {:.1} re f\n",
                    cols[k] + 1.0,
                    y - rh + 2.0,
                    cols[k + 1] - cols[k] - 2.0,
                    rh - 4.0
                );
            }
        }
        let vals = [
            format!("Row {i:02}"),
            format!("{:04}", 1000 + i),
            format!("{i},50"),
            format!("tail {i}"),
        ];
        for (k, v) in vals.iter().enumerate() {
            c += &text("F", 10.0, cols[k] + 3.0, y - 13.0, v, "0 0 0");
        }
    }
    let mut r = Raw::new();
    let s = r.stream(&c);
    r.build(&[s])
}

fn wrapped() -> Vec<u8> {
    let cols = [60.0, 180.0, 360.0, 480.0];
    let mut c = String::new();
    let mut y = 750.0;
    let rows: Vec<Vec<&str>> = vec![
        vec!["Code", "Description", "Amount", "Note"],
        vec!["001", "Long first line of a wrapped", "12,50", "ok"],
        vec!["", "description continued here", "", ""],
        vec!["002", "Short", "13,50", "ok"],
        vec!["003", "Another long first line of", "14,50", "ok"],
        vec!["", "wrapped text on next line", "", ""],
        vec!["004", "Tail", "15,50", "ok"],
    ];
    for row in rows {
        for (k, v) in row.iter().enumerate() {
            if !v.is_empty() {
                c += &text("F", 10.0, cols[k], y, v, "0 0 0");
            }
        }
        y -= 15.0;
    }
    let mut r = Raw::new();
    let s = r.stream(&c);
    r.build(&[s])
}

fn multipage() -> Vec<u8> {
    let cols = [60.0, 180.0, 360.0, 480.0];
    let header = ["Code", "Description", "Amount", "Note"];
    let mut c1 = String::new();
    let mut y = 750.0;
    for row in [
        header.map(str::to_owned),
        ["001".into(), "Long first line that".into(), "12,50".into(), "ok".into()],
    ] {
        for (k, v) in row.iter().enumerate() {
            c1 += &text("F", 10.0, cols[k], y, v, "0 0 0");
        }
        y -= 15.0;
    }
    let mut c2 = String::new();
    let mut y = 760.0;
    for (n, row) in [
        ["Code", "Description", "Amount", "Note"],
        ["", "continues on next page", "", ""],
        ["002", "Short", "13,50", "ok"],
        ["003", "Tail", "14,50", "ok"],
    ]
    .iter()
    .enumerate()
    {
        let _ = n;
        for (k, v) in row.iter().enumerate() {
            if !v.is_empty() {
                c2 += &text("F", 10.0, cols[k], y, v, "0 0 0");
            }
        }
        y -= 15.0;
    }
    let mut r = Raw::new();
    let s1 = r.stream(&c1);
    let s2 = r.stream(&c2);
    r.build(&[s1, s2])
}

fn multipage_tail() -> Vec<u8> {
    let cols = [60.0, 180.0, 360.0, 480.0];
    let mut c1 = String::new();
    let mut y = 750.0;
    for row in [
        ["Code", "Description", "Amount", "Note"],
        ["001", "First", "12,50", "ok"],
        ["002", "Last line of the table that", "13,50", "ok"],
    ] {
        for (k, v) in row.iter().enumerate() {
            c1 += &text("F", 10.0, cols[k], y, v, "0 0 0");
        }
        y -= 15.0;
    }
    let mut c2 = String::new();
    c2 += &text("F", 10.0, cols[1], 760.0, "wraps onto the next page", "0 0 0");
    let mut r = Raw::new();
    let s1 = r.stream(&c1);
    let s2 = r.stream(&c2);
    r.build(&[s1, s2])
}

fn merged() -> Vec<u8> {
    let cols = [60.0, 180.0, 300.0, 440.0];
    let mut c = String::new();
    let mut y = 750.0;
    let rows: Vec<Vec<&str>> = vec![
        vec!["Code", "Town", "Amount", "Status"],
        vec!["001", "Galway", "1,250.50", "paid"],
        vec!["002", "Cork", "-75", "open"],
        vec!["Group heading spanning the whole row", "", "", ""],
        vec!["003", "Limerick", "88.00", "paid"],
        vec!["004", "Waterford", "12.00", "open"],
    ];
    for row in rows {
        for (k, v) in row.iter().enumerate() {
            if !v.is_empty() {
                c += &text("F", 10.0, cols[k], y, v, "0 0 0");
            }
        }
        y -= 18.0;
    }
    let mut r = Raw::new();
    let s = r.stream(&c);
    r.build(&[s])
}

fn with_rotated_note() -> Vec<u8> {
    let cols = [60.0, 200.0, 360.0, 480.0];
    let mut c = String::new();
    let mut y = 750.0;
    for row in [
        ["Code", "Description", "Amount", "Note"],
        ["001", "North", "12,50", "ok"],
        ["002", "South", "13,50", "ok"],
        ["003", "East", "14,50", "ok"],
    ] {
        for (k, v) in row.iter().enumerate() {
            c += &text("F", 10.0, cols[k], y, v, "0 0 0");
        }
        y -= 20.0;
    }
    c += "BT 0.3 g /F 10 Tf 0 1 -1 0 100 708 Tm (Rotated review note) Tj ET\n";
    let mut r = Raw::new();
    let s = r.stream(&c);
    r.build(&[s])
}

#[test]
fn striped_rows_and_a_dark_header_stay_in_one_table() {
    let pdf = striped();
    let pages = layout::pages(&pdf).unwrap();
    assert_eq!(
        pages[0].blocks.len(),
        1,
        "{:?}",
        pages[0].blocks.iter().map(layout::Block::text).collect::<Vec<_>>()
    );
    let grid = match &pages[0].blocks[0] {
        layout::Block::Table { grid, .. } => grid,
        _ => panic!("the striped table was read as text"),
    };
    assert_eq!((grid.rows(), grid.cols()), (9, 4));
    let header: Vec<_> = grid
        .cells
        .iter()
        .filter(|c| c.row == 0 && !c.spans.is_empty())
        .collect();
    assert_eq!(
        header.iter().map(|c| c.text()).collect::<Vec<_>>(),
        ["Item", "Code", "Value", "Note"]
    );
    for c in &header {
        assert_eq!(c.fill.as_deref(), Some("#1a2b4d"));
        assert!(c.spans.iter().all(|s| s.colour == "#ffffff"), "{:?}", c.spans);
    }
    let t = one_table(&pages, &Default::default());
    assert_eq!((t.rows, t.columns, t.parts.len()), (9, 4, 1));
    let rows = tables::rows(&t);
    assert_eq!(rows[0], ["Item", "Code", "Value", "Note"]);
    assert_eq!(rows[1], ["Row 00", "1000", "0,50", "tail 0"]);
    assert_eq!(rows[8], ["Row 07", "1007", "7,50", "tail 7"]);

    let plain = text::plain(&pages);
    for token in ["Row 00", "Row 07", "tail 7", "Item", "Code", "Value", "Note"] {
        assert_eq!(plain.matches(token).count(), 1, "{token}: {plain}");
    }
    let w = word::flowing(&pages, &mut |_| panic!("no picture")).unwrap();
    let x = ooxml::xlsx(&[t], true).unwrap();
    python(
        r#"
import sys
from docx import Document
from openpyxl import load_workbook
d=Document(sys.argv[1]+'/a.docx'); t=d.tables[0]
assert len(t.rows)==9 and len(t.columns)==4, (len(t.rows),len(t.columns))
assert [c.text for c in t.rows[0].cells]==['Item','Code','Value','Note']
assert [c.text for c in t.rows[8].cells]==['Row 07','1007','7,50','tail 7']
W='{http://schemas.openxmlformats.org/wordprocessingml/2006/main}'
shd=t.cell(0,0)._tc.find('.//'+W+'shd'); assert shd is not None and shd.get(W+'fill')=='1A2B4D'
col=t.cell(0,0).paragraphs[0].runs[0]._r.find('.//'+W+'color'); assert col is not None and col.get(W+'val')=='FFFFFF'
w=load_workbook(sys.argv[1]+'/a.xlsx').active
rows=[[c.value for c in r] for r in w.iter_rows(min_row=1,max_row=9,max_col=4)]
assert rows[0]==['Item','Code','Value','Note'], rows[0]
assert rows[1]==['Row 00',1000,0.5,'tail 0'], rows[1]
assert rows[8]==['Row 07',1007,7.5,'tail 7'], rows[8]
assert w.column_dimensions['A'].width >= w.column_dimensions['D'].width
"#,
        &[("a.docx", &w.bytes), ("a.xlsx", &x)],
    );
}

#[test]
fn striped_rows_keep_an_unshaded_first_row() {
    let pdf = striped_leading_plain();
    let pages = layout::pages(&pdf).unwrap();
    assert_eq!(
        pages[0].blocks.len(),
        1,
        "{:?}",
        pages[0].blocks.iter().map(layout::Block::text).collect::<Vec<_>>()
    );
    let t = one_table(&pages, &Default::default());
    assert_eq!((t.rows, t.columns), (8, 4));
    let rows = tables::rows(&t);
    assert_eq!(rows[0], ["Row 00", "1000", "0,50", "tail 0"]);
    assert_eq!(rows[7], ["Row 07", "1007", "7,50", "tail 7"]);
    let plain = text::plain(&pages);
    assert_eq!(plain.matches("Row 00").count(), 1, "{plain}");
    assert_eq!(plain.matches("Row 07").count(), 1, "{plain}");
}

#[test]
fn wrapped_cells_keep_their_row_and_columns() {
    let pdf = wrapped();
    let pages = layout::pages(&pdf).unwrap();
    let t = one_table(&pages, &Default::default());
    assert_eq!((t.rows, t.columns), (5, 4));
    let rows = tables::rows(&t);
    assert_eq!(
        rows[1],
        [
            "001",
            "Long first line of a wrapped description continued here",
            "12,50",
            "ok"
        ]
    );
    assert_eq!(
        rows[3],
        [
            "003",
            "Another long first line of wrapped text on next line",
            "14,50",
            "ok"
        ]
    );
    assert_eq!(rows[4], ["004", "Tail", "15,50", "ok"]);
    let plain = text::plain(&pages);
    for t in ["description continued here", "wrapped text on next line", "004", "Tail"] {
        assert_eq!(plain.matches(t).count(), 1, "{t}: {plain}");
    }
    let w = word::flowing(&pages, &mut |_| panic!("no picture")).unwrap();
    let x = ooxml::xlsx(&[t], true).unwrap();
    python(
        r#"
import sys
from docx import Document
from openpyxl import load_workbook
d=Document(sys.argv[1]+'/a.docx'); t=d.tables[0]
assert len(t.rows)==5 and len(t.columns)==4, (len(t.rows),len(t.columns))
assert t.cell(1,1).text=='Long first line of a wrapped description continued here', t.cell(1,1).text
w=load_workbook(sys.argv[1]+'/a.xlsx').active
assert [c.value for c in w[2]]==['001','Long first line of a wrapped description continued here',12.5,'ok']
assert [c.value for c in w[5]]==['004','Tail',15.5,'ok']
"#,
        &[("a.docx", &w.bytes), ("a.xlsx", &x)],
    );
}

#[test]
fn a_table_continues_over_a_page_with_a_repeated_header_and_a_wrapped_row() {
    let pdf = multipage();
    let pages = layout::pages(&pdf).unwrap();
    assert_eq!(pages.len(), 2);
    let t = one_table(&pages, &Default::default());
    assert_eq!((t.rows, t.columns, t.parts.len()), (4, 4, 2), "{:?}", tables::rows(&t));
    assert!(
        t.notes
            .iter()
            .any(|n| n.contains("heading printed again") && n.contains("page 2")),
        "{:?}",
        t.notes
    );
    let rows = tables::rows(&t);
    assert_eq!(rows[0], ["Code", "Description", "Amount", "Note"]);
    assert_eq!(
        rows[1],
        ["001", "Long first line that continues on next page", "12,50", "ok"]
    );
    assert_eq!(rows[2], ["002", "Short", "13,50", "ok"]);
    assert_eq!(rows[3], ["003", "Tail", "14,50", "ok"]);
    let plain = text::plain(&pages);
    for token in ["Long first line that", "continues on next page", "Short", "Tail"] {
        assert_eq!(plain.matches(token).count(), 1, "{token}: {plain}");
    }
    let w = word::flowing(&pages, &mut |_| panic!("no picture")).unwrap();
    let x = ooxml::xlsx(&[t], true).unwrap();
    python(
        r#"
import sys
from docx import Document
from openpyxl import load_workbook
d=Document(sys.argv[1]+'/a.docx')
assert len(d.tables)>=1
rows=[c.text for t in d.tables for r in t.rows for c in r.cells]
joined=' | '.join(rows)
for part in ('Long first line that','continues on next page','002','Short','003','Tail'):
    assert part in joined, (part, rows)
assert ['Code','Description','Amount','Note'] == [c.text for c in d.tables[0].rows[0].cells]
w=load_workbook(sys.argv[1]+'/a.xlsx').active
rows=[[c.value for c in r] for r in w.iter_rows(min_row=1,max_row=4,max_col=4)]
assert rows[1]==['001','Long first line that continues on next page',12.5,'ok'], rows
assert sum(1 for r in w.iter_rows() if r[0].value=='Code')==1
"#,
        &[("a.docx", &w.bytes), ("a.xlsx", &x)],
    );
}

#[test]
fn the_last_wrapped_row_of_a_table_is_kept_on_the_next_page() {
    let pdf = multipage_tail();
    let pages = layout::pages(&pdf).unwrap();
    assert_eq!(pages.len(), 2);
    let t = one_table(&pages, &Default::default());
    assert_eq!((t.rows, t.columns, t.parts.len()), (3, 4, 2), "{:?}", tables::rows(&t));
    let rows = tables::rows(&t);
    assert_eq!(
        rows[2],
        [
            "002",
            "Last line of the table that wraps onto the next page",
            "13,50",
            "ok"
        ]
    );
    let plain = text::plain(&pages);
    assert_eq!(plain.matches("wraps onto the next page").count(), 1, "{plain}");
    let x = ooxml::xlsx(&[t], true).unwrap();
    python(
        r#"
import sys
from openpyxl import load_workbook
w=load_workbook(sys.argv[1]+'/a.xlsx').active
rows=[[c.value for c in r] for r in w.iter_rows(min_row=1,max_row=3,max_col=4)]
assert rows[2]==['002','Last line of the table that wraps onto the next page',13.5,'ok'], rows
"#,
        &[("a.xlsx", &x)],
    );
}

#[test]
fn a_merged_row_in_an_unlined_table_keeps_every_row_and_column() {
    let pdf = merged();
    let pages = layout::pages(&pdf).unwrap();
    let grid = match &pages[0].blocks[0] {
        layout::Block::Table { grid, .. } => grid.clone(),
        b => panic!("{:?}", b.text()),
    };
    assert_eq!((grid.rows(), grid.cols()), (6, 4));
    let merged_cell = grid
        .cells
        .iter()
        .find(|c| c.row == 3 && c.col == 0)
        .expect("the group heading stays in its row");
    assert_eq!((merged_cell.down, merged_cell.across), (1, 2), "{merged_cell:?}");
    assert!(merged_cell.text().contains("Group heading"));
    let t = one_table(&pages, &Default::default());
    assert_eq!((t.rows, t.columns), (6, 4));
    let rows = tables::rows(&t);
    assert_eq!(rows[0], ["Code", "Town", "Amount", "Status"]);
    assert_eq!(rows[2], ["002", "Cork", "-75", "open"]);
    assert_eq!(rows[3], ["Group heading spanning the whole row", "", "", ""]);
    assert_eq!(rows[4], ["003", "Limerick", "88.00", "paid"]);
    assert_eq!(rows[5], ["004", "Waterford", "12.00", "open"]);
    let plain = text::plain(&pages);
    for token in [
        "Group heading spanning the whole row",
        "Limerick",
        "Waterford",
        "Galway",
    ] {
        assert_eq!(plain.matches(token).count(), 1, "{token}: {plain}");
    }
    let w = word::flowing(&pages, &mut |_| panic!("no picture")).unwrap();
    let x = ooxml::xlsx(&[t], true).unwrap();
    python(
        r#"
import sys
from docx import Document
from openpyxl import load_workbook
d=Document(sys.argv[1]+'/a.docx'); t=d.tables[0]
assert len(t.rows)==6 and len(t.columns)==4, (len(t.rows),len(t.columns))
assert t.cell(3,0)._tc is t.cell(3,1)._tc, 'merged cells were split in Word'
assert t.cell(5,0).text=='004' and t.cell(5,3).text=='open'
w=load_workbook(sys.argv[1]+'/a.xlsx').active
assert [c.value for c in w[1]]==['Code','Town','Amount','Status']
assert w['A4'].value=='Group heading spanning the whole row'
assert w['A5'].value=='003' and w['D6'].value=='open'
assert 'A4:B4' in [str(r) for r in w.merged_cells.ranges], [str(r) for r in w.merged_cells.ranges]
"#,
        &[("a.docx", &w.bytes), ("a.xlsx", &x)],
    );
}

#[test]
fn text_inside_a_table_that_is_left_out_is_named_for_manual_review() {
    let pdf = with_rotated_note();
    let pages = layout::pages(&pdf).unwrap();
    let t = one_table(&pages, &Default::default());
    assert_eq!((t.rows, t.columns), (4, 4));
    assert!(
        t.notes
            .iter()
            .any(|n| n.contains("left out") && n.contains("Rotated review note")),
        "{:?}",
        t.notes
    );
    assert!(
        t.notes.iter().any(|n| n.contains("Choose tables in a PDF")),
        "{:?}",
        t.notes
    );
    let plain = text::plain(&pages);
    assert_eq!(plain.matches("Rotated review note").count(), 1, "{plain}");
    let w = word::flowing(&pages, &mut |_| panic!("no picture")).unwrap();
    let x = ooxml::xlsx(&[t], true).unwrap();
    python(
        r#"
import sys
from docx import Document
from openpyxl import load_workbook
d=Document(sys.argv[1]+'/a.docx')
texts=[p.text for p in d.paragraphs]+[c.text for t in d.tables for r in t.rows for c in r.cells]
assert any('Rotated review note' in t for t in texts), texts
b=load_workbook(sys.argv[1]+'/a.xlsx')
assert 'To check' in b.sheetnames, b.sheetnames
check=b['To check']
texts=[str(c.value) for r in check.iter_rows() for c in r if c.value]
assert any('Rotated review note' in t and 'Choose tables in a PDF' in t for t in texts), texts
assert b.worksheets[0]['B2'].value=='North'
"#,
        &[("a.docx", &w.bytes), ("a.xlsx", &x)],
    );
}

fn full_width_striped() -> Vec<u8> {
    let cols = [60.0, 200.0, 330.0, 450.0, 535.0];
    let mut c = String::new();
    let band_top = 800.0;
    let band_h = 30.0;
    c += &format!("0.1 0.17 0.3 rg 56 {:.1} 483 {band_h} re f\n", band_top - band_h);
    for (k, v) in ["Item", "Code", "Value", "Note"].iter().enumerate() {
        c += &text("B", 12.0, cols[k] + 4.0, band_top - 19.0, v, "1 1 1");
    }
    let top = 730.0;
    let rh = 20.0;
    for i in 0..8 {
        let y = top - i as f32 * rh;
        if i % 2 == 0 {
            c += &format!("0.86 0.9 0.96 rg 56 {:.1} 483 {:.1} re f\n", y - rh + 2.0, rh - 4.0);
        }
        let vals = [
            format!("Row {i:02}"),
            format!("{:04}", 1000 + i),
            format!("{i},50"),
            format!("tail {i}"),
        ];
        for (k, v) in vals.iter().enumerate() {
            c += &text("F", 10.0, cols[k] + 3.0, y - 13.0, v, "0 0 0");
        }
    }
    let mut r = Raw::new();
    let s = r.stream(&c);
    r.build(&[s])
}

#[test]
fn full_width_striped_bands_keep_a_dark_header_and_every_row() {
    let pdf = full_width_striped();
    let pages = layout::pages(&pdf).unwrap();
    let t = one_table(&pages, &Default::default());
    assert_eq!((t.rows, t.columns), (9, 4), "{:?}", tables::rows(&t));
    let rows = tables::rows(&t);
    assert_eq!(rows[0], ["Item", "Code", "Value", "Note"]);
    assert_eq!(rows[8], ["Row 07", "1007", "7,50", "tail 7"]);
    let grid = match &pages[0].blocks[0] {
        layout::Block::Table { grid, .. } => grid,
        b => panic!("{:?}", b.text()),
    };
    let header: Vec<_> = grid
        .cells
        .iter()
        .filter(|c| c.row == 0 && !c.spans.is_empty())
        .collect();
    assert_eq!(
        header.iter().map(|c| c.text()).collect::<Vec<_>>(),
        ["Item", "Code", "Value", "Note"]
    );
    assert!(
        header.iter().all(|c| c.spans.iter().all(|s| s.colour == "#ffffff")),
        "{:?}",
        header.first()
    );
    let plain = text::plain(&pages);
    assert_eq!(plain.matches("Item").count(), 1, "{plain}");
    assert_eq!(plain.matches("Row 07").count(), 1, "{plain}");
}

/// 25 striped rows with a note beside the table and a caption below it.
fn long_striped_with_text_around() -> Vec<u8> {
    let cols = [50.0, 150.0, 250.0, 350.0, 430.0];
    let mut c = String::new();
    let band_top = 800.0;
    let band_h = 30.0;
    c += &format!("0.1 0.17 0.3 rg 46 {:.1} 388 {band_h} re f\n", band_top - band_h);
    for (k, v) in ["Item", "Code", "Value", "Note"].iter().enumerate() {
        c += &text("B", 12.0, cols[k] + 4.0, band_top - 19.0, v, "1 1 1");
    }
    let top = 730.0;
    let rh = 20.0;
    for i in 0..25 {
        let y = top - i as f32 * rh;
        if i % 2 == 0 {
            for k in 0..4 {
                c += &format!(
                    "0.86 0.9 0.96 rg {:.1} {:.1} {:.1} {:.1} re f\n",
                    cols[k] + 1.0,
                    y - rh + 2.0,
                    cols[k + 1] - cols[k] - 2.0,
                    rh - 4.0
                );
            }
        }
        let vals = [
            format!("Row {i:02}"),
            format!("{:04}", 1000 + i),
            format!("{i},50"),
            format!("tail {i}"),
        ];
        for (k, v) in vals.iter().enumerate() {
            c += &text("F", 10.0, cols[k] + 3.0, y - 13.0, v, "0 0 0");
        }
    }
    c += &text("F", 9.0, 445.0, 700.0, "Beside note", "0 0 0");
    c += &text("F", 10.0, 50.0, 170.0, "Below the table explanation", "0 0 0");
    let mut r = Raw::new();
    let s = r.stream(&c);
    r.build(&[s])
}

#[test]
fn twenty_five_striped_rows_survive_and_notes_beside_and_below_are_in_to_check() {
    let pdf = long_striped_with_text_around();
    let pages = layout::pages(&pdf).unwrap();
    let grid = match &pages[0].blocks[0] {
        layout::Block::Table { grid, .. } => grid,
        b => panic!("the striped table was read as text: {:?}", b.text()),
    };
    assert_eq!((grid.rows(), grid.cols()), (26, 4));

    let t = one_table(&pages, &Default::default());
    assert_eq!((t.rows, t.columns, t.parts.len()), (26, 4, 1));
    let rows = tables::rows(&t);
    assert_eq!(rows[0], ["Item", "Code", "Value", "Note"]);
    for i in 0..25 {
        let want = [
            format!("Row {i:02}"),
            format!("{:04}", 1000 + i),
            format!("{i},50"),
            format!("tail {i}"),
        ];
        assert_eq!(rows[i + 1], want, "row {i}: {:?}", rows[i + 1]);
    }
    assert!(
        t.notes.iter().any(|n| n.contains("page 1")
            && n.contains("Beside note")
            && n.contains("Below the table explanation")
            && n.contains("Choose tables in a PDF")),
        "{:?}",
        t.notes
    );
    let plain = text::plain(&pages);
    assert_eq!(plain.matches("Beside note").count(), 1, "{plain}");
    assert_eq!(plain.matches("Below the table explanation").count(), 1, "{plain}");

    let x = ooxml::xlsx(&[t], true).unwrap();
    python(
        r#"
import sys
from openpyxl import load_workbook
b=load_workbook(sys.argv[1]+'/a.xlsx')
assert b.sheetnames[0]=='Page 1', b.sheetnames
w=b.worksheets[0]
rows=[[c.value for c in r] for r in w.iter_rows(min_row=1,max_row=26,max_col=4)]
assert len(rows)==26 and all(len(r)==4 for r in rows)
assert rows[0]==['Item','Code','Value','Note'], rows[0]
for i in range(25):
    assert rows[i+1][0]==f'Row {i:02}', rows[i+1]
    assert rows[i+1][1]==1000+i, rows[i+1]
    assert rows[i+1][2]==i+0.5, rows[i+1]
    assert rows[i+1][3]==f'tail {i}', rows[i+1]
assert 'To check' in b.sheetnames, b.sheetnames
check=b['To check']
texts=[str(c.value) for r in check.iter_rows() for c in r if c.value]
assert any('page 1' in t and 'Beside note' in t and 'Below the table explanation' in t
           and 'Choose tables in a PDF' in t for t in texts), texts
"#,
        &[("a.xlsx", &x)],
    );
}

fn two_page_inside_omission() -> Vec<u8> {
    let cols = [60.0, 200.0, 360.0, 480.0];
    let mut p1 = String::new();
    let mut y = 780.0;
    for row in [
        ["Code", "Description", "Amount", "Note"],
        ["001", "North", "12,50", "ok"],
        ["002", "South", "13,50", "ok"],
    ] {
        for (k, v) in row.iter().enumerate() {
            p1 += &text("F", 10.0, cols[k], y, v, "0 0 0");
        }
        y -= 20.0;
    }
    let mut p2 = String::new();
    let mut y = 780.0;
    for row in [
        ["Code", "Description", "Amount", "Note"],
        ["003", "East", "14,50", "ok"],
        ["004", "West", "15,50", "ok"],
    ] {
        for (k, v) in row.iter().enumerate() {
            p2 += &text("F", 10.0, cols[k], y, v, "0 0 0");
        }
        y -= 20.0;
    }
    p2 += "BT 0.3 g /F 10 Tf 0 1 -1 0 100 738 Tm (Rotated page two note) Tj ET\n";
    let mut r = Raw::new();
    let s1 = r.stream(&p1);
    let s2 = r.stream(&p2);
    r.build(&[s1, s2])
}

#[test]
fn inside_table_omission_on_page_two_names_page_two() {
    let pdf = two_page_inside_omission();
    let pages = layout::pages(&pdf).unwrap();
    assert_eq!(pages.len(), 2);
    let t = one_table(&pages, &Default::default());
    assert_eq!(t.name, "Pages 1-2");
    assert_eq!((t.rows, t.columns, t.parts.len()), (5, 4, 2), "{:?}", tables::rows(&t));
    assert!(
        t.notes
            .iter()
            .any(|n| n.contains("Page 2") && n.contains("Rotated page two note")),
        "{:?}",
        t.notes
    );
    assert!(
        !t.notes.iter().any(|n| n.contains("Text outside the table")),
        "{:?}",
        t.notes
    );
    let x = ooxml::xlsx(&[t], true).unwrap();
    python(
        r#"
import sys
from openpyxl import load_workbook
b=load_workbook(sys.argv[1]+'/a.xlsx')
assert 'To check' in b.sheetnames, b.sheetnames
check=b['To check']
texts=[str(c.value) for r in check.iter_rows() for c in r if c.value]
assert any('Page 2' in t and 'Rotated page two note' in t for t in texts), texts
"#,
        &[("a.xlsx", &x)],
    );
}

fn banded_wrapped_dark_header() -> Vec<u8> {
    let cols = [50.0, 170.0, 320.0, 440.0];
    let mut c = String::new();
    c += "0.08 0.12 0.20 rg 47 772 500 30 re f\n";
    for (k, h) in ["Code", "Description", "Amount", "Status"].iter().enumerate() {
        c += &text("B", 11.0, cols[k] + 3.0, 782.0, h, "1 1 1");
    }
    let mut y = 748.0;
    let rows: [(&str, &[&str], &str, &str); 4] = [
        ("001", &["Long first line", "wrapped description"], "12,50", "paid"),
        ("002", &["Short row"], "13,50", "open"),
        ("003", &["Another long first", "wraps here"], "14,75", "paid"),
        ("004", &["Final row"], "-2,00", "open"),
    ];
    for (idx, (code, descs, amt, status)) in rows.iter().enumerate() {
        if idx % 2 == 0 {
            c += &format!("0.90 0.93 0.98 rg 47 {:.1} 500 30 re f\n", y - 20.0);
        }
        c += &text("F", 10.0, cols[0] + 3.0, y - 6.0, code, "0 0 0");
        for (j, ln) in descs.iter().enumerate() {
            c += &text("F", 10.0, cols[1] + 3.0, y - 6.0 - j as f32 * 12.0, ln, "0 0 0");
        }
        c += &text("F", 10.0, cols[2] + 3.0, y - 6.0, amt, "0 0 0");
        c += &text("F", 10.0, cols[3] + 3.0, y - 6.0, status, "0 0 0");
        y -= if descs.len() > 1 { 32.0 } else { 20.0 };
    }
    let mut r = Raw::new();
    let s = r.stream(&c);
    r.build(&[s])
}

#[test]
fn banded_rows_with_wrapped_descriptions_stay_merged_without_false_doubts() {
    let pdf = banded_wrapped_dark_header();
    let pages = layout::pages(&pdf).unwrap();
    let t = one_table(&pages, &Default::default());
    assert_eq!((t.rows, t.columns), (5, 4), "{:?}", tables::rows(&t));
    let rows = tables::rows(&t);
    assert_eq!(rows[0], ["Code", "Description", "Amount", "Status"]);
    assert_eq!(rows[1], ["001", "Long first line wrapped description", "12,50", "paid"]);
    assert_eq!(rows[2], ["002", "Short row", "13,50", "open"]);
    assert_eq!(rows[3], ["003", "Another long first wraps here", "14,75", "paid"]);
    assert_eq!(rows[4], ["004", "Final row", "-2,00", "open"]);
    let doubts: Vec<_> = t.cells.iter().filter(|c| !c.doubt.is_empty()).collect();
    assert!(doubts.is_empty(), "{doubts:?}");
    assert!(t.notes.is_empty(), "{:?}", t.notes);

    let x = ooxml::xlsx(&[t], true).unwrap();
    python(
        r#"
import sys
from openpyxl import load_workbook
b=load_workbook(sys.argv[1]+'/a.xlsx')
assert b.sheetnames==['Page 1'], b.sheetnames
w=b.worksheets[0]
rows=[[c.value for c in r] for r in w.iter_rows(min_row=1,max_row=5,max_col=4)]
assert rows[0]==['Code','Description','Amount','Status'], rows[0]
assert rows[1]==['001','Long first line wrapped description',12.5,'paid'], rows[1]
assert rows[3]==['003','Another long first wraps here',14.75,'paid'], rows[3]
assert rows[4]==['004','Final row',-2.0,'open'], rows[4]
"#,
        &[("a.xlsx", &x)],
    );
}

fn table_with_side_label_and_outside_text() -> Vec<u8> {
    let mut c = String::new();
    c += &text("B", 16.0, 50.0, 800.0, "Quarterly report", "0 0 0");
    c += &text(
        "F",
        10.0,
        50.0,
        780.0,
        "Intro paragraph above the table that is not a table row.",
        "0 0 0",
    );
    let cols = [60.0, 210.0, 360.0, 470.0];
    let mut y = 745.0;
    for row in [
        ["Code", "Town", "Amount", "Status"],
        ["001", "Galway", "1,250.50", "paid"],
        ["002", "Cork", "-75.00", "open"],
        ["003", "Limerick", "88.00", "paid"],
    ] {
        let font = if row[0] == "Code" { "B" } else { "F" };
        for (k, v) in row.iter().enumerate() {
            c += &text(font, 10.0, cols[k], y, v, "0 0 0");
        }
        y -= 18.0;
    }
    c += &text("F", 9.0, 520.0, 715.0, "Side label", "0 0 0");
    c += &text(
        "F",
        10.0,
        60.0,
        650.0,
        "Note below the first table: figures are unaudited.",
        "0 0 0",
    );
    c += &text("F", 10.0, 60.0, 35.0, "Footer page 1: confidential", "0 0 0");
    let mut r = Raw::new();
    let s = r.stream(&c);
    r.build(&[s])
}

#[test]
fn a_side_label_does_not_split_a_table_and_is_reported_in_to_check() {
    let pdf = table_with_side_label_and_outside_text();
    let pages = layout::pages(&pdf).unwrap();
    let t = one_table(&pages, &Default::default());
    assert_eq!((t.rows, t.columns), (4, 4), "{:?}", tables::rows(&t));
    let rows = tables::rows(&t);
    assert_eq!(rows[0], ["Code", "Town", "Amount", "Status"]);
    assert_eq!(rows[1], ["001", "Galway", "1,250.50", "paid"]);
    assert_eq!(rows[2], ["002", "Cork", "-75.00", "open"]);
    assert_eq!(rows[3], ["003", "Limerick", "88.00", "paid"]);
    assert!(
        t.notes.iter().any(|n| n.contains("page 1")
            && n.contains("Quarterly report")
            && n.contains("Intro paragraph")
            && n.contains("Side label")
            && n.contains("Note below the first table")
            && n.contains("Footer page 1")),
        "{:?}",
        t.notes
    );
    let x = ooxml::xlsx(&[t], true).unwrap();
    python(
        r#"
import sys
from openpyxl import load_workbook
b=load_workbook(sys.argv[1]+'/a.xlsx')
assert b.sheetnames==['Page 1','To check'], b.sheetnames
w=b['Page 1']
rows=[[c.value for c in r] for r in w.iter_rows(min_row=1,max_row=4,max_col=4)]
assert rows[0]==['Code','Town','Amount','Status'], rows[0]
assert rows[3]==['003','Limerick',88.0,'paid'], rows[3]
check=b['To check']
texts=[str(c.value) for r in check.iter_rows() for c in r if c.value]
assert any('Side label' in t and 'Quarterly report' in t and 'Footer page 1' in t for t in texts), texts
"#,
        &[("a.xlsx", &x)],
    );
}

fn one_page(content: &str) -> Vec<layout::PageLayout> {
    let mut pdf = Raw::new();
    let stream = pdf.stream(content);
    layout::pages(&pdf.build(&[stream])).unwrap()
}

#[test]
fn striped_tables_beside_each_other_keep_every_reference_once() {
    let mut content = String::new();
    for (x, prefix) in [(30, "A"), (310, "B")] {
        for i in 0..=18 {
            let y = 780 - i * 20;
            let fields = if i == 0 {
                ["Ref".into(), "Item".into(), "Cost".into()]
            } else {
                [format!("{prefix}{i:03}"), "Wheels".into(), (100 + i).to_string()]
            };
            for (col, value) in fields.iter().enumerate() {
                let left = x + 80 * col;
                if i % 2 == 0 {
                    content += &format!("0.86 0.9 0.96 rg {left} {} 80 20 re f\n", y - 5);
                }
                content += &text("F", 10., (left + 4) as f32, y as f32, value, "0 0 0");
            }
        }
    }
    let pages = one_page(&content);
    let tables = tables::collect(&pages, &Default::default());
    assert_eq!(tables.len(), 2);
    let plain = text::plain(&pages);
    for prefix in ["A", "B"] {
        for i in 1..=18 {
            assert_eq!(plain.matches(&format!("{prefix}{i:03}")).count(), 1);
        }
    }
    let word = word::flowing(&pages, &mut |_| panic!("no picture")).unwrap();
    let sheet = ooxml::xlsx(&tables, true).unwrap();
    python(
        r#"
import sys
from docx import Document
from openpyxl import load_workbook
books = load_workbook(sys.argv[1]+'/a.xlsx').worksheets
tables = Document(sys.argv[1]+'/a.docx').tables
assert len(books) == len(tables) == 2
for prefix, book, table in zip('AB', books, tables):
    rows = [('Ref', 'Item', 'Cost')] + [(f'{prefix}{i:03}', 'Wheels', 100+i) for i in range(1,19)]
    assert list(book.values) == rows
    assert [[cell.text for cell in row.cells] for row in table.rows] == [list(map(str, row)) for row in rows]
"#,
        &[("a.docx", &word.bytes), ("a.xlsx", &sheet)],
    );
}

#[test]
fn centred_wrapped_descriptions_stay_with_their_own_reference_and_price() {
    for striped in [false, true] {
        let mut content = String::new();
        let mut y = 780;
        let xs = [40, 110, 310, 380, 460, 550];
        let mut expected = vec![];
        for i in 0..=14 {
            let long = i % 3 == 1;
            let h = if long { 44 } else { 20 };
            let mut fields = if i == 0 {
                ["Ref", "Description", "Cost", "Stock", "Price"].map(str::to_string)
            } else {
                [
                    format!("R{i:03}"),
                    format!("Door hinge type {i}"),
                    (100 + i).to_string(),
                    "ST".into(),
                    (200 + i).to_string(),
                ]
            };
            for (col, value) in fields.iter().enumerate() {
                if striped && i % 2 == 0 {
                    content += &format!(
                        "0.86 0.9 0.96 rg {} {} {} {h} re f\n",
                        xs[col],
                        y - h,
                        xs[col + 1] - xs[col]
                    );
                }
                let x = (xs[col] + 4) as f32;
                if col == 1 && long {
                    for (n, line) in [value.as_str(), "Supplied with fixings", "and a spare"]
                        .iter()
                        .enumerate()
                    {
                        content += &text("F", 10., x, (y - 13) as f32 - 12. * n as f32, line, "0 0 0");
                    }
                } else {
                    content += &text("F", 10., x, (y - h / 2 - 3) as f32, value, "0 0 0");
                }
            }
            if long {
                fields[1] += " Supplied with fixings and a spare";
            }
            expected.push(fields.to_vec());
            y -= h;
        }
        let pages = one_page(&content);
        let table = one_table(&pages, &Default::default());
        assert_eq!(tables::rows(&table), expected, "striped: {striped}");
        assert!(table.notes.is_empty(), "{:?}", table.notes);
    }
}

#[test]
fn folding_a_split_line_shrinks_vertical_merges_and_keeps_the_following_row() {
    let mut c = String::from("0.86 0.9 0.96 rg 50 684 440 96 re f\n");
    for x in [50, 140, 390, 490] {
        c += &format!("0 G 1 w {x} 684 m {x} 780 l S\n");
    }
    for y in [780, 760, 724, 704, 684] {
        c += &format!("0 G 1 w 50 {y} m 490 {y} l S\n");
    }
    c += "0 G 1 w 140 744 m 390 744 l S\n";
    for (y, fields) in [
        (767., ["Ref", "Description", "Cost"]),
        (751., ["R016", "Last part", "100"]),
        (737., ["", "continued", ""]),
        (710., ["R017", "Next", "101"]),
        (690., ["R018", "Another", "102"]),
        (670., ["R019", "Last", "103"]),
    ] {
        for (x, v) in [54., 144., 394.].into_iter().zip(fields) {
            if !v.is_empty() {
                c += &text("F", 10., x, y, v, "0 0 0");
            }
        }
    }
    // Both words occur in the table as well. This separate note still needs reporting.
    c += &text("F", 10., 54., 594., "Next Last", "0 0 0");
    let pages = one_page(&c);
    let made = word::flowing(&pages, &mut |_| panic!("no picture")).unwrap();
    let table = one_table(&pages, &Default::default());
    let x = ooxml::xlsx(&[table], true).unwrap();
    python(
        r#"
import sys
from docx import Document
from openpyxl import load_workbook
doc = Document(sys.argv[1]+'/a.docx')
book = load_workbook(sys.argv[1]+'/a.xlsx')
rows = [('Ref','Description','Cost'),('R016','Last part continued',100),('R017','Next',101),
        ('R018','Another',102),('R019','Last',103)]
assert [[c.text for c in r.cells] for r in doc.tables[0].rows] == [list(map(str, r)) for r in rows]
assert list(book.active.values) == rows
assert any('Next Last' in str(v) and 'page 1' in str(v) for row in book['To check'].values for v in row)
"#,
        &[("a.docx", &made.bytes), ("a.xlsx", &x)],
    );
}

#[test]
fn a_painted_row_after_a_page_break_is_editable_in_word() {
    let mut pdf = Raw::new();
    let mut streams = vec![];
    for (first, last) in [(0, 16), (17, 25)] {
        let mut content = String::new();
        if first > 0 {
            content += &text("F", 10., 144., 805., "continuation of row", "0 0 0");
            for y in [775, 783, 791] {
                content += &format!("0.86 0.9 0.96 rg 50 {y} 440 8 re f\n");
            }
        }
        for i in first..=last {
            let fields = if i == 0 {
                ["Ref", "Item", "Cost"].map(str::to_string)
            } else {
                [format!("R{i:03}"), "Wheels".into(), (100 + i).to_string()]
            };
            for (x, v) in [54., 144., 394.].into_iter().zip(fields) {
                content += &text("F", 10., x, 784. - (i - first) as f32 * 24., &v, "0 0 0");
            }
        }
        streams.push(pdf.stream(&content));
    }
    let bytes = pdf.build(&streams);
    let mut book = scene::Book::open(&bytes).unwrap();
    // Word includes drawings. Reading text alone would miss this failure.
    let pages: Vec<_> = (0..2)
        .map(|p| layout::arrange(book.scene(p, scene::Want::ALL).unwrap()))
        .collect();
    let made = word::flowing(&pages, &mut |_| panic!("no picture")).unwrap();
    python(
        r#"
import sys
from docx import Document
doc = Document(sys.argv[1]+'/a.docx')
rows = [[cell.text for cell in row.cells] for t in doc.tables for row in t.rows]
assert [r for r in rows if r[0].startswith('R0')] == [[f'R{i:03}','Wheels',str(100+i)] for i in range(1,26)], rows
assert sum('continuation of row' in r[1] for r in rows)==1, rows
"#,
        &[("a.docx", &made.bytes)],
    );
}

/// A list of payments over two pages, with its heading on both.
fn payments() -> Vec<u8> {
    let head = ["Ref", "Supplier", "Currency", "Amount"];
    let rows = [
        ["0001", "Harbour Supplies", "EUR", "1,250.50"],
        ["0002", "Meadow Print", "EUR", "-75.00"],
        ["0003", "Old Mill Energy", "USD", "88.10"],
        ["0004", "Quarry Tools", "EUR", "12.20"],
        ["0005", "Lantern Post", "USD", "640.00"],
        ["0006", "Tide Catering", "EUR", "19.99"],
    ];
    let mut pdf = Raw::new();
    let mut streams = vec![];
    for part in rows.chunks(3) {
        let mut content = String::new();
        for (i, row) in std::iter::once(&head).chain(part).enumerate() {
            for (x, v) in [60.0, 160.0, 320.0, 440.0].into_iter().zip(row) {
                content += &text("F", 10.0, x, 750.0 - 18.0 * i as f32, v, "0 0 0");
            }
        }
        streams.push(pdf.stream(&content));
    }
    pdf.build(&streams)
}

/// The way of a table from a page to a comparison: every amount counts once, whichever file it went through.
#[test]
fn payments_from_a_pdf_give_the_same_totals_through_csv_and_excel() {
    use ff_convert::data::{import_bytes, reconcile};
    let pages = layout::pages(&payments()).unwrap();
    let found = one_table(&pages, &Default::default());
    assert_eq!((found.rows, found.columns, found.parts.len()), (7, 4, 2));
    // The files are written as the application writes them.
    let csv = format!("\u{FEFF}{}", text::csv(&tables::rows(&found)));
    let book = ooxml::xlsx(&[found], true).unwrap();

    let own = "Number,Code,Paid\n0001,EUR,1250.50\n0002,EUR,-75\n0003,USD,88.1\n0004,EUR,12.30\n0006,EUR,19.99\n0007,USD,5.05\n";
    let right = import_bytes(own.as_bytes(), "own list.csv", &Default::default()).unwrap();
    let map = |left: &str, right: &str| ColumnMapping {
        left: left.into(),
        right: right.into(),
        is_key: left == "Ref",
        is_amount: left == "Amount",
        is_date: false,
        is_currency: left == "Currency",
        is_phone: false,
    };
    let options = ReconcileOptions {
        version: 1,
        mappings: vec![map("Ref", "Number"), map("Currency", "Code"), map("Amount", "Paid")],
        ..Default::default()
    };
    let mut reports = vec![];
    for (name, bytes) in [("payments.csv", csv.as_bytes()), ("payments.xlsx", &book)] {
        let left = import_bytes(bytes, name, &Default::default()).unwrap();
        assert_eq!(left.headers, ["Ref", "Supplier", "Currency", "Amount"], "{name}");
        let codes: Vec<&str> = left.rows.iter().map(|r| r.cells[0].as_str()).collect();
        assert_eq!(codes, ["0001", "0002", "0003", "0004", "0005", "0006"], "{name}");

        let report = reconcile(&left, &right, &options).unwrap();
        let s = &report.summary;
        assert_eq!((s.left_total_rows, s.right_total_rows), (6, 6), "{name}");
        assert_eq!((s.left_accounted_rows, s.right_accounted_rows), (6, 6), "{name}");
        assert_eq!(
            (s.matched, s.changed, s.left_only, s.right_only),
            (4, 1, 1, 1),
            "{name}: {:?}",
            report.entries
        );
        assert_eq!(
            (s.ambiguous_groups, s.invalid_left_rows, s.invalid_right_rows),
            (0, 0, 0),
            "{name}"
        );
        let total = |currency: &str, t: [&str; 6]| CurrencyTotal {
            currency: currency.into(),
            left_total: t[0].into(),
            right_total: t[1].into(),
            difference: t[2].into(),
            matched_total: t[3].into(),
            changed_left_total: t[4].into(),
            changed_right_total: t[5].into(),
        };
        assert_eq!(
            s.currency_totals,
            [
                total("EUR", ["1207.69", "1207.79", "0.10", "1195.49", "12.20", "12.30"]),
                total("USD", ["728.10", "93.15", "-634.95", "88.10", "0.00", "0.00"]),
            ],
            "{name}"
        );
        let of = |status: MatchStatus| -> Vec<String> {
            let rows = report.entries.iter().filter(|e| e.status == status);
            rows.map(|e| e.key_values.join(" ")).collect()
        };
        assert_eq!(
            [MatchStatus::Changed, MatchStatus::LeftOnly, MatchStatus::RightOnly].map(of),
            [["0004"], ["0005"], ["0007"]],
            "{name}"
        );
        reports.push(report.summary);
    }
    assert_eq!(reports[0], reports[1]);
}
