//! Presentations: one slide per page with text, tables, pictures and plain shapes that can be edited.
use crate::{
    layout::{Align, Block, PageLayout, Span},
    ooxml::{emu, package, rels, types, x, HEAD, REL},
    scene::{centre, inside, Media},
    word::font,
};
use ff_core::{Area, Result};
use std::{fmt::Write, sync::Arc};

pub struct Slide<'a> {
    pub page: &'a PageLayout,
    /// What could not be made editable, as a picture for the background of the slide.
    pub backdrop: Option<Vec<u8>>,
    /// Leaves out what the backdrop already shows.
    pub text: bool,
    pub pictures: Vec<usize>,
    pub shapes: Vec<usize>,
}

/// Rectangles and lines that can be drawn again, without those that belong to tables.
pub fn shapes(p: &PageLayout) -> (Vec<usize>, Vec<usize>) {
    let table = |a: &Area| {
        let (x, y) = centre(a);
        p.blocks.iter().any(|b| match b {
            Block::Table { grid, area, .. } => {
                let near = Area {
                    x: area.x - 3.0,
                    y: area.y - 3.0,
                    w: area.w + 6.0,
                    h: area.h + 6.0,
                };
                grid.ruled && inside(&near, x, y) && a.w <= near.w && a.h <= near.h
            }
            _ => false,
        })
    };
    (0..p.shapes.len()).partition(|i| !table(&p.shapes[*i].area))
}

struct Maker<'a> {
    k: f32,
    dx: f32,
    dy: f32,
    id: usize,
    links: Vec<String>,
    media: &'a mut Vec<Arc<Media>>,
    used: Vec<usize>,
}
fn solid(c: &str) -> String {
    format!(
        "<a:solidFill><a:srgbClr val=\"{}\"/></a:solidFill>",
        c.trim_start_matches('#').to_uppercase()
    )
}
impl Maker<'_> {
    fn next(&mut self) -> usize {
        self.id += 1;
        self.id
    }
    fn frame(&self, tag: &str, a: &Area, turn: i32) -> String {
        let r = if turn != 0 {
            format!(" rot=\"{}\"", turn as i64 * 60_000)
        } else {
            String::new()
        };
        format!(
            "<{tag}:xfrm{r}><a:off x=\"{}\" y=\"{}\"/><a:ext cx=\"{}\" cy=\"{}\"/></{tag}:xfrm>",
            emu(self.dx + a.x * self.k),
            emu(self.dy + a.y * self.k),
            emu(a.w * self.k).max(0),
            emu(a.h * self.k).max(0)
        )
    }
    fn runs(&mut self, spans: &[Span], bold: bool) -> String {
        let main = spans.iter().map(|s| s.size).fold(0.0, f32::max);
        let mut o = String::new();
        for s in spans.iter().filter(|s| !s.text.is_empty()) {
            let size = if s.shift != 0 { main } else { s.size };
            let _ = write!(
                o,
                "<a:r><a:rPr sz=\"{}\"",
                ((size * self.k * 100.0).round() as i64).clamp(100, 400_000)
            );
            if s.bold || bold {
                o += " b=\"1\"";
            }
            if s.italic {
                o += " i=\"1\"";
            }
            o += match s.shift {
                1 => " baseline=\"30000\"",
                -1 => " baseline=\"-25000\"",
                _ => "",
            };
            o += ">";
            if s.colour.len() == 7 {
                o += &solid(&s.colour);
            }
            let f = x(&font(&s.font));
            if !f.is_empty() {
                let _ = write!(o, "<a:latin typeface=\"{f}\"/><a:cs typeface=\"{f}\"/>");
            }
            if let Some(l) = &s.link {
                let n = self.links.iter().position(|k| k == l).unwrap_or_else(|| {
                    self.links.push(l.clone());
                    self.links.len() - 1
                });
                let _ = write!(o, "<a:hlinkClick r:id=\"h{n}\"/>");
            }
            let _ = write!(o, "</a:rPr><a:t>{}</a:t></a:r>", x(&s.text));
        }
        o
    }
    fn text(&mut self, b: &Block) -> String {
        let (size, align, pitch, turn, first) = match b {
            Block::Heading { size, form, .. } | Block::Paragraph { size, form, .. } => {
                (*size, form.align, form.pitch, form.turn, form.first)
            }
            Block::Item { size, .. } => (*size, Align::Left, 0.0, 0, 0.0),
            _ => return String::new(),
        };
        let mut a = b.area();
        if turn != 0 {
            let (s, c) = (turn as f32).to_radians().sin_cos();
            let long = if c.abs() > s.abs() {
                (a.w - size * s.abs()) / c.abs()
            } else {
                (a.h - size * c.abs()) / s.abs()
            };
            let (x, y) = centre(&a);
            a = Area {
                x: x - long / 2.0,
                y: y - size * 0.6,
                w: long,
                h: size * 1.2,
            };
        }
        // Room for slightly wider letters, on the side where it doesn't move the text.
        let room = size * 0.8;
        a = match align {
            Align::Centre => Area {
                x: a.x - room,
                w: a.w + 2.0 * room,
                ..a
            },
            Align::Right => Area {
                x: a.x - room,
                w: a.w + room,
                ..a
            },
            _ => Area { w: a.w + room, ..a },
        };
        // The marker of an item gets a place of its own in front of the words.
        let hang = size * 1.1;
        if matches!(b, Block::Item { .. }) {
            a.w += hang;
        }
        let algn = match align {
            Align::Left => "l",
            Align::Centre => "ctr",
            Align::Right => "r",
            Align::Both => "just",
        };
        let mut p = format!("<a:pPr algn=\"{algn}\"");
        let mut mark = String::from("<a:buNone/>");
        if let Block::Item { ordered, marker, .. } = b {
            let hang = emu(hang * self.k);
            let _ = write!(p, " marL=\"{hang}\" indent=\"-{hang}\"");
            let digits: String = marker.chars().filter(char::is_ascii_digit).collect();
            mark = match digits.parse::<u32>() {
                Ok(n) if *ordered => format!(
                    "<a:buFont typeface=\"+mj-lt\"/><a:buAutoNum type=\"{}\" startAt=\"{}\"/>",
                    match (marker.starts_with('('), marker.ends_with(')')) {
                        (true, _) => "arabicParenBoth",
                        (_, true) => "arabicParenR",
                        _ => "arabicPeriod",
                    },
                    n.clamp(1, 32767)
                ),
                _ if *ordered => format!("<a:buChar char=\"{}\"/>", x(marker)),
                _ => "<a:buFont typeface=\"Arial\"/><a:buChar char=\"•\"/>".into(),
            };
        } else if first.abs() > 1.0 {
            let _ = write!(p, " indent=\"{}\"", emu(first * self.k));
        }
        p += ">";
        if pitch > size * 0.95 {
            let _ = write!(
                p,
                "<a:lnSpc><a:spcPts val=\"{}\"/></a:lnSpc>",
                (pitch * self.k * 100.0).round() as i64
            );
        }
        p += &mark;
        if let Block::Paragraph { form, .. } | Block::Heading { form, .. } = b {
            if !form.tabs.is_empty() {
                p += "<a:tabLst>";
                for t in &form.tabs {
                    let kind = if *t < 0.0 { "r" } else { "l" };
                    let _ = write!(
                        p,
                        "<a:tab pos=\"{}\" algn=\"{kind}\"/>",
                        emu((t.abs() - a.x) * self.k).max(0)
                    );
                }
                p += "</a:tabLst>";
            }
        }
        p += "</a:pPr>";
        let bold = false;
        let (id, frame, runs) = (self.next(), self.frame("a", &a, turn), self.runs(b.spans(), bold));
        format!("<p:sp><p:nvSpPr><p:cNvPr id=\"{id}\" name=\"Text {id}\"/><p:cNvSpPr txBox=\"1\"/><p:nvPr/></p:nvSpPr><p:spPr>{frame}<a:prstGeom prst=\"rect\"><a:avLst/></a:prstGeom><a:noFill/></p:spPr><p:txBody><a:bodyPr wrap=\"square\" lIns=\"0\" tIns=\"0\" rIns=\"0\" bIns=\"0\"><a:noAutofit/></a:bodyPr><a:lstStyle/><a:p>{p}{runs}</a:p></p:txBody></p:sp>")
    }
    fn table(&mut self, g: &crate::tables::Grid) -> String {
        let id = self.next();
        let line = |t: &str| {
            if g.ruled {
                format!("<a:{t} w=\"6350\">{}</a:{t}>", solid("808080"))
            } else {
                format!("<a:{t}><a:noFill/></a:{t}>")
            }
        };
        let edges = ["lnL", "lnR", "lnT", "lnB"].map(line).concat();
        let mut o = format!(
            "<p:graphicFrame><p:nvGraphicFramePr><p:cNvPr id=\"{id}\" name=\"Table {id}\"/><p:cNvGraphicFramePr><a:graphicFrameLocks noGrp=\"1\"/></p:cNvGraphicFramePr><p:nvPr/></p:nvGraphicFramePr>{}<a:graphic><a:graphicData uri=\"http://schemas.openxmlformats.org/drawingml/2006/table\"><a:tbl><a:tblPr/><a:tblGrid>",
            self.frame("p", &g.area, 0)
        );
        for w in g.xs.windows(2) {
            let _ = write!(o, "<a:gridCol w=\"{}\"/>", emu((w[1] - w[0]) * self.k));
        }
        o += "</a:tblGrid>";
        for r in 0..g.rows() {
            let _ = write!(o, "<a:tr h=\"{}\">", emu((g.ys[r + 1] - g.ys[r]) * self.k));
            for c in 0..g.cols() {
                let k = g
                    .cells
                    .iter()
                    .find(|k| k.col <= c && c < k.col + k.across && k.row <= r && r < k.row + k.down);
                let lead = k.is_some_and(|k| (k.row, k.col) == (r, c));
                let mut tag = String::new();
                if let Some(k) = k {
                    if lead {
                        if k.across > 1 {
                            let _ = write!(tag, " gridSpan=\"{}\"", k.across);
                        }
                        if k.down > 1 {
                            let _ = write!(tag, " rowSpan=\"{}\"", k.down);
                        }
                    } else {
                        tag += if k.col < c { " hMerge=\"1\"" } else { "" };
                        tag += if k.row < r { " vMerge=\"1\"" } else { "" };
                    }
                }
                let k = k.filter(|_| lead);
                let mut align = "l";
                let mut top = 0.0;
                if let Some((k, a)) = k.and_then(|k| k.area.map(|a| (k, a))) {
                    let (l, t) = (a.x - g.xs[k.col], g.xs[k.col + k.across] - a.right());
                    align = if (l - t).abs() < 3.0 && l > 6.0 {
                        "ctr"
                    } else if t < l && t < 10.0 {
                        "r"
                    } else {
                        "l"
                    };
                    top = (a.y - g.ys[k.row]).max(0.0);
                }
                let runs = k.map(|k| self.runs(&k.spans, false)).unwrap_or_default();
                let fill = k.and_then(|k| k.fill.as_deref()).map_or("<a:noFill/>".into(), solid);
                let _ = write!(
                    o,
                    "<a:tc{tag}><a:txBody><a:bodyPr/><a:lstStyle/><a:p><a:pPr algn=\"{align}\"/>{runs}</a:p></a:txBody><a:tcPr marL=\"25400\" marR=\"25400\" marT=\"{}\" marB=\"0\">{edges}{fill}</a:tcPr></a:tc>",
                    emu(top * self.k)
                );
            }
            o += "</a:tr>";
        }
        o + "</a:tbl></a:graphicData></a:graphic></p:graphicFrame>"
    }
    fn picture(&mut self, a: &Area, m: &Arc<Media>) -> String {
        let (id, n, frame) = (self.next(), self.media(m), self.frame("a", a, 0));
        format!("<p:pic><p:nvPicPr><p:cNvPr id=\"{id}\" name=\"Picture {id}\"/><p:cNvPicPr/><p:nvPr/></p:nvPicPr><p:blipFill><a:blip r:embed=\"m{n}\"/><a:stretch><a:fillRect/></a:stretch></p:blipFill><p:spPr>{frame}<a:prstGeom prst=\"rect\"><a:avLst/></a:prstGeom></p:spPr></p:pic>")
    }
    fn media(&mut self, m: &Arc<Media>) -> usize {
        let n = self.media.iter().position(|k| Arc::ptr_eq(k, m)).unwrap_or_else(|| {
            self.media.push(m.clone());
            self.media.len() - 1
        });
        if !self.used.contains(&n) {
            self.used.push(n);
        }
        n
    }
}

pub fn pptx(slides: &[Slide]) -> Result<Vec<u8>> {
    let ns = format!("xmlns:a=\"http://schemas.openxmlformats.org/drawingml/2006/main\" xmlns:r=\"{REL}\" xmlns:p=\"http://schemas.openxmlformats.org/presentationml/2006/main\"");
    let group = "<p:nvGrpSpPr><p:cNvPr id=\"1\" name=\"\"/><p:cNvGrpSpPr/><p:nvPr/></p:nvGrpSpPr><p:grpSpPr/>";
    // All slides of a presentation share one size, so the most common one is used.
    let mut sizes: Vec<((f32, f32), usize)> = vec![];
    for s in slides {
        let k = (s.page.width, s.page.height);
        match sizes.iter_mut().find(|x| x.0 == k) {
            Some(x) => x.1 += 1,
            None => sizes.push((k, 1)),
        }
    }
    let most = sizes.iter().map(|s| s.1).max().unwrap_or(0);
    let (w, h) = sizes.iter().find(|s| s.1 == most).map_or((720.0, 540.0), |s| s.0);
    // The format allows slides from 1 to 56 inches.
    let fit = (4032.0 / w.max(h)).min(1.0).max(72.0 / w.min(h));
    let (w, h) = (w * fit, h * fit);
    let mut parts = vec![];
    let mut media: Vec<Arc<Media>> = vec![];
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
    for (i, s) in slides.iter().enumerate() {
        let p = s.page;
        let k = (w / p.width).min(h / p.height);
        let mut m = Maker {
            k,
            dx: (w - p.width * k) / 2.0,
            dy: (h - p.height * k) / 2.0,
            id: 1,
            links: vec![],
            media: &mut media,
            used: vec![],
        };
        let mut o = String::new();
        let mut back = String::new();
        if let Some(b) = &s.backdrop {
            let n = m.media(&Arc::new(Media {
                data: b.clone(),
                ext: "png",
            }));
            let (x, y) = ((m.dx / w * 100_000.0) as i64, (m.dy / h * 100_000.0) as i64);
            back = format!("<p:bg><p:bgPr><a:blipFill><a:blip r:embed=\"m{n}\"/><a:stretch><a:fillRect l=\"{x}\" t=\"{y}\" r=\"{x}\" b=\"{y}\"/></a:stretch></a:blipFill><a:effectLst/></p:bgPr></p:bg>");
        }
        for d in s.shapes.iter().map(|n| &p.shapes[*n]) {
            let line = d.area.w.min(d.area.h) < 0.5 && d.stroke.is_some();
            let fill = d.fill.as_deref().filter(|_| !line).map_or("<a:noFill/>".into(), solid);
            let stroke = d.stroke.as_deref().map_or("<a:ln><a:noFill/></a:ln>".into(), |c| {
                format!("<a:ln w=\"{}\">{}</a:ln>", emu((d.width * k).max(0.25)), solid(c))
            });
            let (id, frame) = (m.next(), m.frame("a", &d.area, 0));
            let (what, kind) = if line { ("Line", "line") } else { ("Shape", "rect") };
            let _ = write!(o, "<p:sp><p:nvSpPr><p:cNvPr id=\"{id}\" name=\"{what} {id}\"/><p:cNvSpPr/><p:nvPr/></p:nvSpPr><p:spPr>{frame}<a:prstGeom prst=\"{kind}\"><a:avLst/></a:prstGeom>{fill}{stroke}</p:spPr></p:sp>");
        }
        for n in &s.pictures {
            if let Block::Picture { picture, .. } = &p.blocks[*n] {
                o += &m.picture(&picture.area, &picture.media);
            }
        }
        for b in p.blocks.iter().filter(|_| s.text) {
            let turned = matches!(b, Block::Paragraph { form, .. } if form.turn != 0);
            o += &match b {
                Block::Table { grid, .. } => m.table(grid),
                Block::Picture { .. } => String::new(),
                // Turned text is part of the backdrop.
                _ if turned && s.backdrop.is_some() => String::new(),
                b => m.text(b),
            };
        }
        let (links, used) = (std::mem::take(&mut m.links), std::mem::take(&mut m.used));
        parts.push((
            format!("ppt/slides/slide{}.xml", i + 1),
            format!("{HEAD}<p:sld {ns}><p:cSld>{back}<p:spTree>{group}{o}</p:spTree></p:cSld></p:sld>").into_bytes(),
        ));
        let mut r: Vec<(String, &str, String)> =
            vec![("l1".into(), "slideLayout", "../slideLayouts/slideLayout1.xml".into())];
        r.extend(used.iter().map(|n| {
            (
                format!("m{n}"),
                "image",
                format!("../media/picture{}.{}", n + 1, media[*n].ext),
            )
        }));
        r.extend(
            links
                .iter()
                .enumerate()
                .map(|(n, l)| (format!("h{n}"), "hyperlink", x(l))),
        );
        let r: Vec<_> = r.iter().map(|(a, b, c)| (a.as_str(), *b, c.as_str())).collect();
        parts.push((
            format!("ppt/slides/_rels/slide{}.xml.rels", i + 1),
            rels(&r).into_bytes(),
        ));
        over.push((format!("/ppt/slides/slide{}.xml", i + 1), "presentationml.slide"));
    }
    parts.extend(
        media
            .iter()
            .enumerate()
            .map(|(n, m)| (format!("ppt/media/picture{}.{}", n + 1, m.ext), m.data.clone())),
    );
    let ids: String = (0..slides.len())
        .map(|i| format!("<p:sldId id=\"{}\" r:id=\"s{}\"/>", 256 + i, i + 1))
        .collect();
    let names: Vec<(String, String)> = (1..=slides.len())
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
