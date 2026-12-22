//! Minimal, neutral Office Open XML packages. No application or author properties are written.
use crate::{
    layout::{Block, PageLayout},
    text::esc,
};
use ff_core::{FfError, Result};
use std::io::Write;
use zip::{write::SimpleFileOptions, ZipWriter};

const HEAD: &str = "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\n";
const REL: &str = "http://schemas.openxmlformats.org/officeDocument/2006/relationships";
fn x(s: &str) -> String {
    esc(&s.chars().filter(|c| !c.is_control() || *c == '\t').collect::<String>())
}

pub fn package(parts: &[(String, Vec<u8>)]) -> Result<Vec<u8>> {
    let mut z = ZipWriter::new(std::io::Cursor::new(Vec::new()));
    let bad = |_| FfError::damaged("package");
    // A fixed timestamp keeps output reproducible and free of machine details.
    let o = SimpleFileOptions::default()
        .compression_method(zip::CompressionMethod::Deflated)
        .last_modified_time(zip::DateTime::default());
    for (n, d) in parts {
        z.start_file(n.as_str(), o).map_err(bad)?;
        z.write_all(d)?;
    }
    Ok(z.finish().map_err(bad)?.into_inner())
}
fn rels(items: &[(&str, &str, &str)]) -> String {
    format!("{HEAD}<Relationships xmlns=\"http://schemas.openxmlformats.org/package/2006/relationships\">{}</Relationships>", items.iter().map(|(i, t, p)| format!("<Relationship Id=\"{i}\" Type=\"{REL}/{t}\" Target=\"{p}\"/>")).collect::<String>())
}
fn types(over: &[(String, &str)]) -> String {
    format!("{HEAD}<Types xmlns=\"http://schemas.openxmlformats.org/package/2006/content-types\"><Default Extension=\"rels\" ContentType=\"application/vnd.openxmlformats-package.relationships+xml\"/><Default Extension=\"xml\" ContentType=\"application/xml\"/><Default Extension=\"png\" ContentType=\"image/png\"/>{}</Types>",
        over.iter().map(|(p, t)| format!("<Override PartName=\"{p}\" ContentType=\"application/vnd.openxmlformats-officedocument.{t}+xml\"/>")).collect::<String>())
}
fn emu(pt: f32) -> i64 {
    (pt * 12700.0) as i64
}

/// `picture` supplies a page image for pages with no recoverable text.
pub fn docx(pages: &[PageLayout], picture: &mut dyn FnMut(usize) -> Result<Vec<u8>>) -> Result<Vec<u8>> {
    let mut b = String::new();
    let mut media = vec![];
    let run = |t: &str, bold: bool, it: bool, size: f32| {
        format!(
            "<w:r><w:rPr>{}{}<w:sz w:val=\"{}\"/></w:rPr><w:t xml:space=\"preserve\">{}</w:t></w:r>",
            if bold { "<w:b/>" } else { "" },
            if it { "<w:i/>" } else { "" },
            (size * 2.0).round().clamp(8.0, 400.0) as u32,
            x(t)
        )
    };
    for (i, p) in pages.iter().enumerate() {
        if i > 0 {
            b += "<w:p><w:r><w:br w:type=\"page\"/></w:r></w:p>";
        }
        if p.blocks.is_empty() || p.scanned && p.blocks.is_empty() {
            let id = media.len() + 1;
            media.push(picture(i)?);
            let k = ((p.width - 72.0) / p.width).min((p.height - 90.0) / p.height);
            let (w, h) = (emu(p.width * k), emu(p.height * k));
            b += &format!("<w:p><w:r><w:drawing><wp:inline><wp:extent cx=\"{w}\" cy=\"{h}\"/><wp:docPr id=\"{id}\" name=\"Page {}\"/><a:graphic xmlns:a=\"http://schemas.openxmlformats.org/drawingml/2006/main\"><a:graphicData uri=\"http://schemas.openxmlformats.org/drawingml/2006/picture\"><pic:pic xmlns:pic=\"http://schemas.openxmlformats.org/drawingml/2006/picture\"><pic:nvPicPr><pic:cNvPr id=\"{id}\" name=\"Page {}\"/><pic:cNvPicPr/></pic:nvPicPr><pic:blipFill><a:blip r:embed=\"img{id}\"/><a:stretch><a:fillRect/></a:stretch></pic:blipFill><pic:spPr><a:xfrm><a:off x=\"0\" y=\"0\"/><a:ext cx=\"{w}\" cy=\"{h}\"/></a:xfrm><a:prstGeom prst=\"rect\"><a:avLst/></a:prstGeom></pic:spPr></pic:pic></a:graphicData></a:graphic></wp:inline></w:drawing></w:r></w:p>", i + 1, i + 1);
            continue;
        }
        for k in &p.blocks {
            b += &match k {
                Block::Heading { level, text, size, .. } => format!(
                    "<w:p><w:pPr><w:pStyle w:val=\"Heading{level}\"/></w:pPr>{}</w:p>",
                    run(text, true, false, *size)
                ),
                Block::Paragraph { spans, size, .. } => format!(
                    "<w:p><w:pPr><w:spacing w:after=\"120\"/></w:pPr>{}</w:p>",
                    spans
                        .iter()
                        .map(|s| run(&s.text, s.bold, s.italic, *size))
                        .collect::<String>()
                ),
                Block::Item {
                    ordered, text, size, ..
                } => format!(
                    "<w:p><w:pPr><w:numPr><w:ilvl w:val=\"0\"/><w:numId w:val=\"{}\"/></w:numPr></w:pPr>{}</w:p>",
                    if *ordered { 2 } else { 1 },
                    run(text, false, false, *size)
                ),
                Block::Table { rows, size, .. } => {
                    let n = rows[0].len();
                    let edge = ["top", "left", "bottom", "right", "insideH", "insideV"]
                        .map(|e| format!("<w:{e} w:val=\"single\" w:sz=\"4\" w:color=\"999999\"/>"))
                        .concat();
                    format!("<w:tbl><w:tblPr><w:tblW w:w=\"5000\" w:type=\"pct\"/><w:tblBorders>{edge}</w:tblBorders></w:tblPr><w:tblGrid>{}</w:tblGrid>{}</w:tbl><w:p/>", format!("<w:gridCol w:w=\"{}\"/>", 9000 / n).repeat(n),
                        rows.iter().map(|r| format!("<w:tr>{}</w:tr>", r.iter().map(|c| format!("<w:tc><w:tcPr><w:tcW w:w=\"{}\" w:type=\"dxa\"/></w:tcPr><w:p>{}{}</w:p></w:tc>", 9000 / n, if crate::text::rtl(c) { "<w:pPr><w:bidi/></w:pPr>" } else { "" }, run(c, false, false, *size))).collect::<String>())).collect::<String>())
                }
            };
        }
    }
    let (w, h) = pages.first().map_or((595.0, 842.0), |p| (p.width, p.height));
    let doc = format!("{HEAD}<w:document xmlns:w=\"http://schemas.openxmlformats.org/wordprocessingml/2006/main\" xmlns:r=\"{REL}\" xmlns:wp=\"http://schemas.openxmlformats.org/drawingml/2006/wordprocessingDrawing\"><w:body>{b}<w:sectPr><w:pgSz w:w=\"{}\" w:h=\"{}\"/><w:pgMar w:top=\"720\" w:right=\"720\" w:bottom=\"720\" w:left=\"720\" w:header=\"360\" w:footer=\"360\" w:gutter=\"0\"/></w:sectPr></w:body></w:document>", (w * 20.0) as i64, (h * 20.0) as i64);
    let head = (1..=3).map(|l| format!("<w:style w:type=\"paragraph\" w:styleId=\"Heading{l}\"><w:name w:val=\"heading {l}\"/><w:basedOn w:val=\"Normal\"/><w:next w:val=\"Normal\"/><w:pPr><w:keepNext/><w:spacing w:before=\"200\" w:after=\"80\"/><w:outlineLvl w:val=\"{}\"/></w:pPr><w:rPr><w:b/></w:rPr></w:style>", l - 1)).collect::<String>();
    let styles = format!("{HEAD}<w:styles xmlns:w=\"http://schemas.openxmlformats.org/wordprocessingml/2006/main\"><w:style w:type=\"paragraph\" w:default=\"1\" w:styleId=\"Normal\"><w:name w:val=\"Normal\"/></w:style>{head}</w:styles>");
    let num = |i: u32, f: &str, t: &str| {
        format!("<w:abstractNum w:abstractNumId=\"{i}\"><w:lvl w:ilvl=\"0\"><w:start w:val=\"1\"/><w:numFmt w:val=\"{f}\"/><w:lvlText w:val=\"{t}\"/><w:pPr><w:ind w:left=\"720\" w:hanging=\"360\"/></w:pPr></w:lvl></w:abstractNum>")
    };
    let numbering = format!("{HEAD}<w:numbering xmlns:w=\"http://schemas.openxmlformats.org/wordprocessingml/2006/main\">{}{}<w:num w:numId=\"1\"><w:abstractNumId w:val=\"0\"/></w:num><w:num w:numId=\"2\"><w:abstractNumId w:val=\"1\"/></w:num></w:numbering>", num(0, "bullet", "•"), num(1, "decimal", "%1."));
    let names: Vec<(String, String)> = (1..=media.len())
        .map(|i| (format!("img{i}"), format!("media/page{i}.png")))
        .collect();
    let mut r = vec![("s1", "styles", "styles.xml"), ("n1", "numbering", "numbering.xml")];
    r.extend(names.iter().map(|(a, b)| (a.as_str(), "image", b.as_str())));
    let mut parts = vec![
        (
            "[Content_Types].xml".into(),
            types(&[
                ("/word/document.xml".into(), "wordprocessingml.document.main"),
                ("/word/styles.xml".into(), "wordprocessingml.styles"),
                ("/word/numbering.xml".into(), "wordprocessingml.numbering"),
            ])
            .into_bytes(),
        ),
        (
            "_rels/.rels".into(),
            rels(&[("d1", "officeDocument", "word/document.xml")]).into_bytes(),
        ),
        ("word/document.xml".into(), doc.into_bytes()),
        ("word/styles.xml".into(), styles.into_bytes()),
        ("word/numbering.xml".into(), numbering.into_bytes()),
        ("word/_rels/document.xml.rels".into(), rels(&r).into_bytes()),
    ];
    for ((_, n), d) in names.iter().zip(media) {
        parts.push((format!("word/{n}"), d));
    }
    package(&parts)
}

/// A value is numeric only when converting it back gives the same text, so codes keep leading zeros.
fn number(s: &str) -> Option<String> {
    let t = s.trim();
    let plain = t.replace(',', "");
    let grouped = !t.contains(',') || {
        let (i, _) = t
            .trim_start_matches('-')
            .split_once('.')
            .unwrap_or((t.trim_start_matches('-'), ""));
        let g: Vec<&str> = i.split(',').collect();
        g[0].len() <= 3 && !g[0].is_empty() && g[1..].iter().all(|p| p.len() == 3)
    };
    let digits = plain.trim_start_matches('-');
    if !grouped
        || digits.is_empty()
        || digits.len() > 15
        || !digits.bytes().all(|b| b.is_ascii_digit() || b == b'.')
        || digits.matches('.').count() > 1
        || digits.starts_with('.')
        || digits.ends_with('.')
        || digits.len() > 1 && digits.starts_with('0') && !digits.starts_with("0.")
    {
        return None;
    }
    Some(plain)
}
pub fn column(mut i: usize) -> String {
    let mut s = String::new();
    loop {
        s.insert(0, (b'A' + (i % 26) as u8) as char);
        if i < 26 {
            return s;
        }
        i = i / 26 - 1;
    }
}

pub fn xlsx(sheets: &[(String, Vec<Vec<String>>)]) -> Result<Vec<u8>> {
    let ns = "xmlns=\"http://schemas.openxmlformats.org/spreadsheetml/2006/main\"";
    let mut parts = vec![];
    let mut over = vec![("/xl/workbook.xml".to_string(), "spreadsheetml.sheet.main")];
    for (i, (_, rows)) in sheets.iter().enumerate() {
        let n = rows.iter().map(Vec::len).max().unwrap_or(1);
        let widths: String = (0..n)
            .map(|c| {
                format!(
                    "<col min=\"{0}\" max=\"{0}\" width=\"{1}\" customWidth=\"1\"/>",
                    c + 1,
                    rows.iter()
                        .filter_map(|r| r.get(c))
                        .map(|s| s.chars().count())
                        .max()
                        .unwrap_or(8)
                        .clamp(8, 60)
                        + 2
                )
            })
            .collect();
        let data: String = rows
            .iter()
            .enumerate()
            .map(|(r, row)| {
                format!(
                    "<row r=\"{}\">{}</row>",
                    r + 1,
                    row.iter()
                        .enumerate()
                        .filter(|(_, v)| !v.is_empty())
                        .map(|(c, v)| {
                            let at = format!("{}{}", column(c), r + 1);
                            match number(v) {
                                Some(n) => format!("<c r=\"{at}\"><v>{n}</v></c>"),
                                None => format!(
                                    "<c r=\"{at}\" t=\"inlineStr\"><is><t xml:space=\"preserve\">{}</t></is></c>",
                                    x(v)
                                ),
                            }
                        })
                        .collect::<String>()
                )
            })
            .collect();
        parts.push((
            format!("xl/worksheets/sheet{}.xml", i + 1),
            format!("{HEAD}<worksheet {ns}><cols>{widths}</cols><sheetData>{data}</sheetData></worksheet>")
                .into_bytes(),
        ));
        over.push((format!("/xl/worksheets/sheet{}.xml", i + 1), "spreadsheetml.worksheet"));
    }
    let list: String = sheets
        .iter()
        .enumerate()
        .map(|(i, (n, _))| {
            format!(
                "<sheet name=\"{}\" sheetId=\"{}\" r:id=\"r{}\"/>",
                x(&n.chars()
                    .filter(|c| !"[]:*?/\\".contains(*c))
                    .take(31)
                    .collect::<String>()),
                i + 1,
                i + 1
            )
        })
        .collect();
    let ids: Vec<(String, String)> = (1..=sheets.len())
        .map(|i| (format!("r{i}"), format!("worksheets/sheet{i}.xml")))
        .collect();
    let r: Vec<_> = ids.iter().map(|(a, b)| (a.as_str(), "worksheet", b.as_str())).collect();
    let mut all = vec![
        ("[Content_Types].xml".into(), types(&over).into_bytes()),
        (
            "_rels/.rels".into(),
            rels(&[("d1", "officeDocument", "xl/workbook.xml")]).into_bytes(),
        ),
        (
            "xl/workbook.xml".into(),
            format!("{HEAD}<workbook {ns} xmlns:r=\"{REL}\"><sheets>{list}</sheets></workbook>").into_bytes(),
        ),
        ("xl/_rels/workbook.xml.rels".into(), rels(&r).into_bytes()),
    ];
    all.extend(parts);
    package(&all)
}

/// One slide per page: a page picture without its text, and editable text boxes above it.
pub fn pptx(pages: &[PageLayout], picture: &mut dyn FnMut(usize) -> Result<Vec<u8>>) -> Result<Vec<u8>> {
    let ns = format!("xmlns:a=\"http://schemas.openxmlformats.org/drawingml/2006/main\" xmlns:r=\"{REL}\" xmlns:p=\"http://schemas.openxmlformats.org/presentationml/2006/main\"");
    let group = "<p:nvGrpSpPr><p:cNvPr id=\"1\" name=\"\"/><p:cNvGrpSpPr/><p:nvPr/></p:nvGrpSpPr><p:grpSpPr/>";
    let (w, h) = pages.first().map_or((720.0, 540.0), |p| (p.width, p.height));
    let mut parts = vec![];
    let mut over = vec![
        ("/ppt/presentation.xml".to_string(), "presentationml.presentation.main"),
        (
            "/ppt/slideMasters/slideMaster1.xml".into(),
            "presentationml.slideMaster",
        ),
        (
            "/ppt/slideLayouts/slideLayout1.xml".into(),
            "presentationml.slideLayout",
        ),
        ("/ppt/theme/theme1.xml".into(), "theme"),
    ];
    for (i, p) in pages.iter().enumerate() {
        let k = (w / p.width).min(h / p.height);
        let (ox, oy) = ((w - p.width * k) / 2.0, (h - p.height * k) / 2.0);
        let frame = |a: ff_core::Area, pad: f32| {
            format!("<a:xfrm><a:off x=\"{}\" y=\"{}\"/><a:ext cx=\"{}\" cy=\"{}\"/></a:xfrm><a:prstGeom prst=\"rect\"><a:avLst/></a:prstGeom>", emu(ox + a.x * k), emu(oy + a.y * k), emu(a.w * k + pad), emu(a.h * k))
        };
        let full = ff_core::Area {
            x: 0.0,
            y: 0.0,
            w: p.width,
            h: p.height,
        };
        let mut s = format!("<p:pic><p:nvPicPr><p:cNvPr id=\"2\" name=\"Background\"/><p:cNvPicPr/><p:nvPr/></p:nvPicPr><p:blipFill><a:blip r:embed=\"b1\"/><a:stretch><a:fillRect/></a:stretch></p:blipFill><p:spPr>{}</p:spPr></p:pic>", frame(full, 0.0));
        for (n, b) in p.blocks.iter().enumerate() {
            let (size, bold) = match b {
                Block::Heading { size, .. } => (*size, true),
                Block::Paragraph { size, .. } | Block::Item { size, .. } | Block::Table { size, .. } => (*size, false),
            };
            let run = |t: &str| {
                format!(
                    "<a:p><a:r><a:rPr lang=\"en\" sz=\"{}\"{}/><a:t>{}</a:t></a:r></a:p>",
                    ((size * k * 100.0) as i64).clamp(100, 40000),
                    if bold { " b=\"1\"" } else { "" },
                    x(t)
                )
            };
            let body: String = b.text().lines().map(run).collect();
            s += &format!("<p:sp><p:nvSpPr><p:cNvPr id=\"{0}\" name=\"Text {0}\"/><p:cNvSpPr txBox=\"1\"/><p:nvPr/></p:nvSpPr><p:spPr>{1}<a:noFill/></p:spPr><p:txBody><a:bodyPr wrap=\"square\" lIns=\"0\" tIns=\"0\" rIns=\"0\" bIns=\"0\"/>{body}</p:txBody></p:sp>", n + 3, frame(b.area(), size));
        }
        parts.push((
            format!("ppt/slides/slide{}.xml", i + 1),
            format!("{HEAD}<p:sld {ns}><p:cSld><p:spTree>{group}{s}</p:spTree></p:cSld></p:sld>").into_bytes(),
        ));
        parts.push((
            format!("ppt/slides/_rels/slide{}.xml.rels", i + 1),
            rels(&[
                ("l1", "slideLayout", "../slideLayouts/slideLayout1.xml"),
                ("b1", "image", &format!("../media/page{}.png", i + 1)),
            ])
            .into_bytes(),
        ));
        parts.push((format!("ppt/media/page{}.png", i + 1), picture(i)?));
        over.push((format!("/ppt/slides/slide{}.xml", i + 1), "presentationml.slide"));
    }
    let ids: String = (0..pages.len())
        .map(|i| format!("<p:sldId id=\"{}\" r:id=\"s{}\"/>", 256 + i, i + 1))
        .collect();
    let names: Vec<(String, String)> = (1..=pages.len())
        .map(|i| (format!("s{i}"), format!("slides/slide{i}.xml")))
        .collect();
    let mut r = vec![("m1", "slideMaster", "slideMasters/slideMaster1.xml")];
    r.extend(names.iter().map(|(a, b)| (a.as_str(), "slide", b.as_str())));
    let map = "<p:clrMap bg1=\"lt1\" tx1=\"dk1\" bg2=\"lt2\" tx2=\"dk2\" accent1=\"accent1\" accent2=\"accent2\" accent3=\"accent3\" accent4=\"accent4\" accent5=\"accent5\" accent6=\"accent6\" hlink=\"hlink\" folHlink=\"folHlink\"/>";
    let colours: String = [
        ("dk1", "000000"),
        ("lt1", "FFFFFF"),
        ("dk2", "333333"),
        ("lt2", "EEEEEE"),
        ("accent1", "4472C4"),
        ("accent2", "ED7D31"),
        ("accent3", "A5A5A5"),
        ("accent4", "FFC000"),
        ("accent5", "5B9BD5"),
        ("accent6", "70AD47"),
        ("hlink", "0563C1"),
        ("folHlink", "954F72"),
    ]
    .iter()
    .map(|(n, c)| format!("<a:{n}><a:srgbClr val=\"{c}\"/></a:{n}>"))
    .collect();
    let font = "<a:latin typeface=\"Arial\"/><a:ea typeface=\"\"/><a:cs typeface=\"\"/>";
    let fill = "<a:solidFill><a:schemeClr val=\"phClr\"/></a:solidFill>".repeat(3);
    let line = "<a:ln><a:solidFill><a:schemeClr val=\"phClr\"/></a:solidFill></a:ln>".repeat(3);
    let fx = "<a:effectStyle><a:effectLst/></a:effectStyle>".repeat(3);
    let mut all = vec![("[Content_Types].xml".into(), types(&over).into_bytes()), ("_rels/.rels".into(), rels(&[("d1", "officeDocument", "ppt/presentation.xml")]).into_bytes()),
        ("ppt/presentation.xml".into(), format!("{HEAD}<p:presentation {ns}><p:sldMasterIdLst><p:sldMasterId id=\"2147483648\" r:id=\"m1\"/></p:sldMasterIdLst><p:sldIdLst>{ids}</p:sldIdLst><p:sldSz cx=\"{}\" cy=\"{}\"/><p:notesSz cx=\"6858000\" cy=\"9144000\"/></p:presentation>", emu(w), emu(h)).into_bytes()),
        ("ppt/_rels/presentation.xml.rels".into(), rels(&r).into_bytes()),
        ("ppt/slideMasters/slideMaster1.xml".into(), format!("{HEAD}<p:sldMaster {ns}><p:cSld><p:spTree>{group}</p:spTree></p:cSld>{map}<p:sldLayoutIdLst><p:sldLayoutId id=\"2147483649\" r:id=\"l1\"/></p:sldLayoutIdLst></p:sldMaster>").into_bytes()),
        ("ppt/slideMasters/_rels/slideMaster1.xml.rels".into(), rels(&[("l1", "slideLayout", "../slideLayouts/slideLayout1.xml"), ("t1", "theme", "../theme/theme1.xml")]).into_bytes()),
        ("ppt/slideLayouts/slideLayout1.xml".into(), format!("{HEAD}<p:sldLayout {ns} type=\"blank\"><p:cSld><p:spTree>{group}</p:spTree></p:cSld></p:sldLayout>").into_bytes()),
        ("ppt/slideLayouts/_rels/slideLayout1.xml.rels".into(), rels(&[("m1", "slideMaster", "../slideMasters/slideMaster1.xml")]).into_bytes()),
        ("ppt/theme/theme1.xml".into(), format!("{HEAD}<a:theme xmlns:a=\"http://schemas.openxmlformats.org/drawingml/2006/main\" name=\"Plain\"><a:themeElements><a:clrScheme name=\"Plain\">{colours}</a:clrScheme><a:fontScheme name=\"Plain\"><a:majorFont>{font}</a:majorFont><a:minorFont>{font}</a:minorFont></a:fontScheme><a:fmtScheme name=\"Plain\"><a:fillStyleLst>{fill}</a:fillStyleLst><a:lnStyleLst>{line}</a:lnStyleLst><a:effectStyleLst>{fx}</a:effectStyleLst><a:bgFillStyleLst>{fill}</a:bgFillStyleLst></a:fmtScheme></a:themeElements></a:theme>").into_bytes())];
    all.extend(parts);
    package(&all)
}

#[cfg(test)]
mod tests {
    #[test]
    fn literal_values_survive() {
        let n = super::number;
        assert_eq!(n("1,234.50").as_deref(), Some("1234.50"));
        for s in [
            "00123",
            "12,34",
            "1.2.3",
            "+44",
            "1e5",
            "",
            "-",
            "12-05-2026",
            "1234567890123456",
        ] {
            assert_eq!(n(s), None, "{s}");
        }
        assert_eq!((super::column(0), super::column(27)), ("A".into(), "AB".into()));
    }
}
