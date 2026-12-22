//! T10 and T11.
use ff_convert::*;
use ff_core::*;
use ff_pdf::{Doc, Pdfium};
use std::process::Command;

fn text_of(b: &[u8]) -> String {
    let v = Pdfium::get().unwrap().open(b.to_vec(), None).unwrap();
    (0..v.pages).map(|p| v.text(p).unwrap().plain()).collect()
}
const HTML: &str = "<html><body style='font-family:Liberation Sans'><h1>Quarterly figures</h1><p>This opening paragraph introduces the table below and runs on for long enough that it has to wrap onto a second line of the page, which must be joined again.</p><ul><li>First point</li><li>Second point</li></ul><table border=1 cellpadding=4><tr><td>Code</td><td>Town</td><td>Amount</td></tr><tr><td>00123</td><td>Galway</td><td>1,250.50</td></tr><tr><td>00456</td><td>Cork</td><td>-75</td></tr></table></body></html>";

#[test]
fn office_round_trip_and_reconstruction() {
    let (pdf, _) = markup::html_to_pdf(HTML.as_bytes(), None, Default::default()).unwrap();
    let raw = String::from_utf8_lossy(&pdf).to_lowercase();
    assert!(!raw.contains("libreoffice"));
    let l = layout::pages(&pdf).unwrap();
    let md = text::markdown(&l);
    assert!(md.starts_with("# Quarterly figures"), "{md}");
    assert!(
        md.contains("which must be joined again.") && md.contains("- First point\n- Second point"),
        "{md}"
    );
    assert!(md.contains("| 00123 | Galway | 1,250.50 |"), "{md}");
    let h = text::html(&l, "a<b");
    assert!(h.contains("a&lt;b") && h.contains("<h1>Quarterly figures</h1>") && h.contains("<td>00456</td>"));
    let t = tables::collect(&l, &Default::default());
    assert_eq!(tables::rows(&t[0])[1], ["00123", "Galway", "1,250.50"]);
    assert_eq!(
        text::csv(&[vec!["=1+1".into(), "-75".into(), "a,b".into(), "-x".into()]]),
        "'=1+1,-75,\"a,b\",'-x\r\n"
    );

    // Independent readers open each generated package.
    let dir = tempfile::tempdir().unwrap();
    let mut pic = |i: usize| -> Result<Vec<u8>> {
        let v = Pdfium::get()?.open(pdf.clone(), None)?;
        let mut c = std::io::Cursor::new(vec![]);
        v.render(i, 72.0)?.write_to(&mut c, image::ImageFormat::Png).unwrap();
        Ok(c.into_inner())
    };
    let docx = word::flowing(&l, &mut pic).unwrap().bytes;
    let xlsx = ooxml::xlsx(&t, true).unwrap();
    let slides: Vec<_> = l
        .iter()
        .map(|p| slides::Slide {
            page: p,
            backdrop: None,
            text: true,
            pictures: vec![],
            shapes: vec![],
        })
        .collect();
    let pptx = slides::pptx(&slides).unwrap();
    for (n, b, kind) in [
        ("a.docx", &docx, "docx"),
        ("a.xlsx", &xlsx, "xlsx"),
        ("a.pptx", &pptx, "pptx"),
    ] {
        std::fs::write(dir.path().join(n), b).unwrap();
        assert_eq!(office::sniff(b, n), Some(kind));
        let (back, _) = office::to_pdf(b, kind, &Default::default()).unwrap();
        let t = text_of(&back);
        assert!(t.contains("Galway") && t.contains("00123"), "{n}: {t}");
    }
    let py = "import sys\nfrom docx import Document\nfrom openpyxl import load_workbook\nfrom pptx import Presentation\nd=Document(sys.argv[1]+'/a.docx')\nassert d.tables[0].cell(1,0).text=='00123'\nassert d.paragraphs[0].style.name.lower()=='heading 1'\nw=load_workbook(sys.argv[1]+'/a.xlsx').active\nassert w['A2'].value=='00123' and w['C2'].value==1250.5 and w['C3'].value==-75\nassert len(Presentation(sys.argv[1]+'/a.pptx').slides)==1\n";
    let o = Command::new(if cfg!(windows) { "python" } else { "python3" })
        .args(["-I", "-X", "utf8", "-c", py])
        .arg(dir.path())
        .output()
        .unwrap();
    assert!(o.status.success(), "{}", String::from_utf8_lossy(&o.stderr));
}

#[test]
fn markdown_and_text_to_pdf() {
    let src = "# Title\n\nSome *styled* text.\n\n1. one\n2. two\n\n```\ncode line\n```\n\nবাংলা লেখা\n".to_string()
        + &"More words here to fill pages. ".repeat(900);
    let (b, _) = markup::to_pdf(&src, true, 595.0, 842.0, 56.0).unwrap();
    let t = text_of(&b);
    assert!(t.contains("Title") && t.contains("1. one") && t.contains("code line"));
    assert!(Doc::open(&b, None).unwrap().page_ids().len() > 3);
    assert!(markup::to_pdf("  ", false, 595.0, 842.0, 56.0).is_err());
}

#[test]
fn scanned_page_becomes_searchable_in_place() {
    // Render a text page to pixels, wrap the picture, recognise it and compare positions.
    let words = "The quick brown fox jumps over the lazy dog near the river bank";
    let (src, _) = markup::to_pdf(
        &format!("{words}\n\nInvoice number 48213 is due"),
        false,
        595.0,
        842.0,
        56.0,
    )
    .unwrap();
    let v = Pdfium::get().unwrap().open(src.clone(), None).unwrap();
    for rot in [0, 90] {
        let mut d = Doc::blank();
        let mut c = std::io::Cursor::new(vec![]);
        let img = image::DynamicImage::ImageRgba8(v.render(0, 200.0).unwrap());
        let img = if rot == 90 { img.rotate270() } else { img };
        img.write_to(&mut c, image::ImageFormat::Png).unwrap();
        let size = if rot == 90 { [842.0, 595.0] } else { [595.0, 842.0] };
        let p = ff_pdf::images::image_page(&mut d, c.get_ref(), Some(size), 0.0).unwrap();
        d.set_pages(&[p]).unwrap();
        ff_pdf::pages::rotate(&mut d, &[0], rot).unwrap();
        let scan = d.save().unwrap();
        assert!(text_of(&scan).trim().is_empty());
        for mode in [OcrMode::Missing, OcrMode::Replace] {
            let mut d = Doc::open(&scan, None).unwrap();
            let o = ocr::Options::new(&["eng".into()], Default::default(), false);
            ocr::searchable(&mut d, &scan, &o, OcrMode::Missing, &[], &[], &|_, _| {}).unwrap();
            if mode == OcrMode::Replace {
                let b = d.save().unwrap();
                ocr::searchable(&mut d, &b, &o, mode, &[], &[], &|_, _| {}).unwrap();
            }
            let out = d.save().unwrap();
            let t = text_of(&out);
            assert!(t.contains("48213"), "{t}");
            assert_eq!(t.matches("48213").count(), 1, "no duplicate hidden words");
            let o = Pdfium::get().unwrap().open(out.clone(), None).unwrap();
            let find = |v: &ff_pdf::render::View, w: &str| {
                v.text(0)
                    .unwrap()
                    .words()
                    .into_iter()
                    .find(|x| x.text == w)
                    .unwrap()
                    .area
            };
            let (a, b) = (find(&v, "brown"), find(&o, "brown"));
            assert!(
                (a.x - b.x).abs() < 3.0 && (a.y - b.y).abs() < 5.0 && (a.w - b.w).abs() < 4.0,
                "{rot}: {a:?} {b:?}"
            );
            // The page looks the same as before recognition.
            let s = Pdfium::get().unwrap().open(scan.clone(), None).unwrap();
            assert_eq!(s.render(0, 60.0).unwrap(), o.render(0, 60.0).unwrap());
        }
    }
    assert!(matches!(
        ocr::read(
            &image::DynamicImage::new_rgb8(50, 50),
            &ocr::Options::new(&["xyz".into()], Default::default(), false),
            None,
            300.0
        ),
        Err(FfError::PackMissing { .. })
    ));
}

#[test]
fn key_sentences_are_quotes_with_pages() {
    use ff_convert::layout::{Block, PageLayout, Span};
    let page = |t: &str| PageLayout {
        width: 595.0,
        height: 842.0,
        blocks: vec![Block::Paragraph {
            spans: vec![Span {
                text: t.into(),
                ..Default::default()
            }],
            area: Area {
                x: 0.0,
                y: 0.0,
                w: 1.0,
                h: 1.0,
            },
            size: 11.0,
            form: Default::default(),
        }],
        ..Default::default()
    };
    let p = [
        page("The river survey measured water levels at twelve sites along the northern valley. Lunch was provided by volunteers from a nearby bakery."),
        page("Water levels at the northern sites rose during spring across the river valley. The survey recommends repairing paths beside the river before water levels rise again."),
    ];
    let s = ff_convert::digest::key_sentences(&p, 2).unwrap().0;
    assert_eq!(s.lines().count(), 2);
    for l in s.lines() {
        let (t, n) = l.trim_start_matches("- ").rsplit_once(" (page ").unwrap();
        let i: usize = n.trim_end_matches(')').parse().unwrap();
        assert!(
            p[i - 1].blocks[0].text().contains(t),
            "{t} is not a quote from page {i}"
        );
    }
    assert!(!s.contains("bakery"));
    assert!(ff_convert::digest::key_sentences(&[], 3).is_err());
}
