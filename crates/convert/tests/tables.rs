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
