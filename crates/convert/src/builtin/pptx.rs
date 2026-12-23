//! PowerPoint presentations.
use super::{
    drawing::{Frame, Palette, Shape, Theme, EMU},
    flow::{Block, Press},
    ink::{oblong, Ink, Op, Page},
    lines::Piece,
    pack::{on, tree, El, Pack, Rels, Step},
    shapes::{levels, Body, Held, Levels, Scene, TableStyle},
};
use ff_core::{FfError, OfficeOptions, Result};
use ff_pdf::geom::Matrix;
use std::{collections::HashMap, rc::Rc};

const MOST_SLIDES: usize = 10_000;

/// A master or layout with everything slides take from it.
#[derive(Default)]
struct Model {
    text: String,
    rels: Rc<Rels>,
    held: Vec<Held>,
    map: HashMap<String, String>,
    /// Text of titles, of bodies, and of anything else.
    styles: [Levels; 3],
    theme: Rc<Theme>,
    /// Shapes of the master are drawn below it.
    master_too: bool,
    master: Option<Rc<Model>>,
}
struct Deck<'a, 'b> {
    pack: &'a mut Pack<'b>,
    ink: &'a mut Ink,
    models: HashMap<String, Rc<Model>>,
    usual: Levels,
    tables: Rc<HashMap<String, TableStyle>>,
}

fn placeholder<'a, 'i>(c: El<'a, 'i>) -> Option<El<'a, 'i>> {
    let nv = c
        .children()
        .find(|n| n.is_element() && n.tag_name().name().starts_with("nv"))?;
    nv.kid("nvPr")?.kid("ph")
}
/// Kinds of placeholders by the one of the master they come from.
fn family(kind: &str) -> &str {
    match kind {
        "ctrTitle" | "title" => "title",
        "dt" | "ftr" | "sldNum" | "hdr" => kind,
        _ => "body",
    }
}
fn mapping(e: Option<El>) -> HashMap<String, String> {
    e.into_iter()
        .flat_map(|e| {
            e.attributes()
                .map(|a| (a.name().to_owned(), a.value().to_owned()))
                .collect::<Vec<_>>()
        })
        .collect()
}

pub fn read(b: &[u8], o: &OfficeOptions, ink: &mut Ink) -> Result<Vec<Page>> {
    let mut pack = Pack::open(b)?;
    let main = pack
        .rels("")
        .into_values()
        .find(|r| r.kind == "officeDocument" && !r.outside)
        .map_or("ppt/presentation.xml".to_owned(), |r| r.target);
    let text = pack
        .text(&main)
        .ok_or_else(|| FfError::damaged("the presentation has no list of slides"))?;
    let doc = tree(&text)?;
    let root = doc.root_element();
    if !root.is("presentation") {
        return Err(FfError::damaged("the presentation has no list of slides"));
    }
    let rels = pack.rels(&main);
    let size = |k: &str, d: (f64, f64)| {
        let s = root.kid(k);
        let one = |a: &str, d: f64| {
            s.and_then(|s| s.number(a))
                .map_or(d, |v| (v / EMU).clamp(36.0, 14_400.0))
        };
        (one("cx", d.0), one("cy", d.1))
    };
    let (w, h) = size("sldSz", (720.0, 540.0));
    let paper = size("notesSz", (540.0, 720.0));
    let mut tables = HashMap::new();
    if let Some(t) = rels
        .values()
        .find(|r| r.kind == "tableStyles")
        .and_then(|r| pack.text(&r.target))
    {
        if let Ok(d) = tree(&t) {
            for s in d.root_element().kids("tblStyle").take(500) {
                if let Some(id) = s.at("styleId") {
                    tables.insert(id.to_owned(), TableStyle::read(s));
                }
            }
        }
    }
    let mut deck = Deck {
        pack: &mut pack,
        ink,
        models: HashMap::new(),
        usual: levels(root.kid("defaultTextStyle"), &Levels::default()),
        tables: Rc::new(tables),
    };
    let first = root.whole("firstSlideNum").unwrap_or(1);
    let ids: Vec<&str> = root
        .kid("sldIdLst")
        .into_iter()
        .flat_map(|l| l.kids("sldId"))
        .filter_map(|s| s.rel("id"))
        .collect();
    if ids.len() > MOST_SLIDES {
        return Err(FfError::invalid("the presentation has more than 10,000 slides"));
    }
    let (mut out, mut notes) = (vec![], vec![]);
    for (i, id) in ids.into_iter().enumerate() {
        let Some(part) = rels.get(id).filter(|r| !r.outside).map(|r| r.target.clone()) else {
            continue;
        };
        let text = deck
            .pack
            .text(&part)
            .ok_or_else(|| FfError::damaged("a slide of the presentation is missing"))?;
        let d = tree(&text)?;
        let e = d.root_element();
        if e.at("show").is_some_and(|s| !on(s)) && !o.hidden_slides {
            continue;
        }
        let number = first + i as i64;
        deck.ink.place = format!("slide {}", i + 1);
        let (ops, own) = deck.slide(e, &part, number, (w, h))?;
        if o.notes {
            if let Some(n) = own.values().find(|r| r.kind == "notesSlide" && !r.outside) {
                notes.extend(deck.notes(&n.target, number, &ops, (w, h), paper)?);
            }
        }
        out.push(Page { w, h, ops });
    }
    deck.ink.place.clear();
    if out.is_empty() {
        out.push(Page { w, h, ops: vec![] });
    }
    out.append(&mut notes);
    Ok(out)
}

impl<'b> Deck<'_, 'b> {
    fn scene(&mut self, rels: Rc<Rels>, palette: Palette, other: Levels, number: i64) -> Scene<'_, 'b> {
        Scene {
            pack: self.pack,
            ink: self.ink,
            rels,
            palette,
            other,
            number: number.to_string(),
            tables: self.tables.clone(),
            placed: None,
        }
    }
    /// A master or layout, read once.
    fn model(&mut self, part: &str, is_master: bool) -> Result<Rc<Model>> {
        if let Some(m) = self.models.get(part) {
            return Ok(m.clone());
        }
        let Some(text) = self.pack.text(part) else {
            return Ok(Rc::new(Model {
                master_too: true,
                ..Default::default()
            }));
        };
        let rels = Rc::new(self.pack.rels(part));
        let find = |k: &str| {
            rels.values()
                .find(|r| r.kind == k && !r.outside)
                .map(|r| r.target.clone())
        };
        let mut m = Model {
            rels: rels.clone(),
            ..Default::default()
        };
        let d = tree(&text)?;
        let e = d.root_element();
        if is_master {
            if let Some(t) = find("theme").and_then(|t| self.pack.text(&t)) {
                if let Ok(d) = tree(&t) {
                    m.theme = Rc::new(Theme::read(d.root_element()));
                }
            }
            m.map = mapping(e.kid("clrMap"));
            let s = e.kid("txStyles");
            m.styles = ["titleStyle", "bodyStyle", "otherStyle"].map(|k| levels(s.and_then(|s| s.kid(k)), &self.usual));
        } else {
            let master = match find("slideMaster") {
                Some(p) => self.model(&p, true)?,
                None => Rc::default(),
            };
            m.theme = master.theme.clone();
            m.map = match e.path("clrMapOvr/overrideClrMapping") {
                Some(o) => mapping(Some(o)),
                None => master.map.clone(),
            };
            m.styles = master.styles.clone();
            m.master_too = e.at("showMasterSp").is_none_or(on);
            m.master = Some(master);
        }
        let mut found = vec![];
        for c in e.path("cSld/spTree").into_iter().flat_map(|t| t.descendants()) {
            let Some(p) = placeholder(c) else { continue };
            let kind = p.at("type").unwrap_or("obj").to_owned();
            let index = p.at("idx").unwrap_or("").to_owned();
            let above = m.master.as_ref().and_then(|a| a.held(&kind, None).cloned());
            let above = above.unwrap_or_else(|| Held {
                levels: m.styles[Model::style(&kind)].clone(),
                ..Default::default()
            });
            let pr = c.kid("spPr");
            let t = c.kid("txBody");
            found.push(Held {
                kind,
                index,
                frame: pr.and_then(|p| p.kid("xfrm")).and_then(Frame::read).or(above.frame),
                shape: Shape::read(pr, c.kid("style"), &m.theme, Some(&above.shape)),
                body: Body::read(t.and_then(|t| t.kid("bodyPr")), &above.body),
                levels: levels(t.and_then(|t| t.kid("lstStyle")), &above.levels),
            });
        }
        m.held = found;
        m.text = text;
        let m = Rc::new(m);
        self.models.insert(part.to_owned(), m.clone());
        Ok(m)
    }
    fn palette(m: &Model, e: El) -> Palette {
        Palette {
            theme: m.theme.clone(),
            map: match e.path("clrMapOvr/overrideClrMapping") {
                Some(o) => mapping(Some(o)),
                None => m.map.clone(),
            },
            open: None,
        }
    }
    /// The background of a slide, layout or master.
    fn back(&mut self, e: El, rels: &Rc<Rels>, palette: &Palette, (w, h): (f64, f64)) -> Option<Vec<Op>> {
        let bg = e.path("cSld/bg")?;
        let mut palette = palette.clone();
        let shape = Shape::back(bg, &mut palette)?;
        Some(shape.draw(self.ink, self.pack, rels, &palette, w, h))
    }
    fn slide(&mut self, e: El, part: &str, number: i64, size: (f64, f64)) -> Result<(Vec<Op>, Rc<Rels>)> {
        let rels = Rc::new(self.pack.rels(part));
        let layout = rels
            .values()
            .find(|r| r.kind == "slideLayout" && !r.outside)
            .map(|r| r.target.clone());
        let layout = match layout {
            Some(l) => self.model(&l, false)?,
            None => Rc::default(),
        };
        let palette = Self::palette(&layout, e);
        let mut ops = vec![];
        // The nearest background counts.
        let mut back = self.back(e, &rels, &palette, size);
        let mut below: Vec<Rc<Model>> = vec![];
        if let Some(m) = &layout.master {
            if layout.master_too && e.at("showMasterSp").is_none_or(on) {
                below.push(m.clone());
            }
        }
        if e.at("showMasterSp").is_none_or(on) {
            below.push(layout.clone());
        }
        for m in [Some(layout.clone()), layout.master.clone()].into_iter().flatten() {
            if back.is_none() && !m.text.is_empty() {
                let d = tree(&m.text)?;
                back = self.back(d.root_element(), &m.rels, &palette, size);
            }
        }
        ops.extend(back.into_iter().flatten());
        let other = layout.styles[2].clone();
        for m in below.iter().filter(|m| !m.text.is_empty()) {
            let d = tree(&m.text)?;
            let mut scene = self.scene(m.rels.clone(), palette.clone(), other.clone(), number);
            for c in d
                .root_element()
                .path("cSld/spTree")
                .into_iter()
                .flat_map(|t| t.children())
            {
                if c.is_element() && placeholder(c).is_none() {
                    ops.extend(scene.one(c, &|_| None, 0)?);
                }
            }
        }
        let find = |c: El| {
            let p = placeholder(c)?;
            let kind = p.at("type").unwrap_or("obj");
            let index = p.at("idx");
            let own = layout
                .held(kind, index)
                .or_else(|| layout.master.as_ref()?.held(kind, None));
            Some(own.cloned().unwrap_or_else(|| Held {
                levels: layout.styles[Model::style(kind)].clone(),
                ..Default::default()
            }))
        };
        let tree_ = e.path("cSld/spTree");
        let title = tree_.into_iter().flat_map(|t| t.kids("sp")).find(|c| {
            let kind = placeholder(*c).map(|p| p.at("type").unwrap_or(""));
            matches!(kind, Some("title" | "ctrTitle"))
        });
        if let Some(t) = title.and_then(|t| t.kid("txBody")) {
            let words: Vec<String> = t.descendants().filter(|n| n.is("t")).map(|n| n.words()).collect();
            let title = words.concat().split_whitespace().collect::<Vec<_>>().join(" ");
            if !title.is_empty() {
                ops.push(Op::Heading {
                    level: 1,
                    title: title.chars().take(300).collect(),
                    y: 0.0,
                });
            }
        }
        if let Some(t) = tree_ {
            let mut scene = self.scene(rels.clone(), palette, other, number);
            ops.extend(scene.tree(t, &find, 0)?);
        }
        // Whatever hangs over the edge of a slide is not seen.
        let (heads, seen) = ops.into_iter().partition(|o| matches!(o, Op::Heading { .. }));
        let mut ops: Vec<Op> = heads;
        ops.push(Op::Group {
            m: Matrix::ID,
            clip: Some(oblong(0.0, 0.0, size.0, size.1)),
            ops: seen,
        });
        Ok((ops, rels))
    }
    /// Pages with a small picture of the slide above what the speaker wrote.
    fn notes(
        &mut self,
        part: &str,
        number: i64,
        slide: &[Op],
        (w, h): (f64, f64),
        paper: (f64, f64),
    ) -> Result<Vec<Page>> {
        let Some(t) = self.pack.text(part) else {
            return Ok(vec![]);
        };
        let d = tree(&t)?;
        let rels = Rc::new(self.pack.rels(part));
        let master = rels
            .values()
            .find(|r| r.kind == "notesMaster" && !r.outside)
            .map(|r| r.target.clone());
        let master = match master {
            Some(m) => self.model(&m, true)?,
            None => Rc::default(),
        };
        let palette = Self::palette(&master, d.root_element());
        let mut base = self.usual.clone();
        for l in &mut base {
            l.letters.size = Some(12.0);
        }
        let mut blocks: Vec<Block> = vec![];
        for c in d
            .root_element()
            .path("cSld/spTree")
            .into_iter()
            .flat_map(|t| t.kids("sp"))
        {
            if placeholder(c).is_none_or(|p| p.at("type") != Some("body")) {
                continue;
            }
            if let Some(t) = c.kid("txBody") {
                let mut scene = self.scene(rels.clone(), palette.clone(), base.clone(), number);
                blocks.extend(scene.text(t, &base, &Body::default(), None)?);
            }
        }
        if !blocks
            .iter()
            .any(|b| matches!(b, Block::Para(p) if p.pieces.iter().any(|x| matches!(x, Piece::Text(..)))))
        {
            return Ok(vec![]);
        }
        let margin = 54.0f64.min(paper.0 * 0.1);
        let width = paper.0 - 2.0 * margin;
        let k = (width / w).min(paper.1 * 0.4 / h);
        let x = (paper.0 - w * k) / 2.0;
        let start = margin + h * k + 20.0;
        let mut ops = vec![
            Op::Group {
                m: Matrix::scale(k, k).then(Matrix::translate(x, margin)),
                clip: None,
                ops: slide
                    .iter()
                    .filter(|o| !matches!(o, Op::Heading { .. }))
                    .cloned()
                    .collect(),
            },
            super::docx::outline_at(x, margin, w * k, h * k),
        ];
        let story = super::flow::Story {
            sections: vec![super::flow::Section {
                w: paper.0,
                h: paper.1,
                margin: [margin; 4],
                blocks: {
                    // Room for the slide on the first page.
                    let mut v = vec![super::docx::gap(start - margin)];
                    v.append(&mut blocks);
                    v
                },
                ..Default::default()
            }],
            ..Default::default()
        };
        let mut pages = Press::story(self.ink, &story)?;
        if let Some(p) = pages.first_mut() {
            ops.append(&mut p.ops);
            p.ops = ops;
        }
        Ok(pages)
    }
}
impl Model {
    fn style(kind: &str) -> usize {
        match family(kind) {
            "title" => 0,
            "body" => 1,
            _ => 2,
        }
    }
    /// The placeholder with a number, or the first of its kind.
    fn held(&self, kind: &str, index: Option<&str>) -> Option<&Held> {
        let by = |f: &dyn Fn(&&Held) -> bool| self.held.iter().find(f);
        index
            .and_then(|i| by(&|h| h.index == i && family(&h.kind) == family(kind)))
            .or_else(|| by(&|h| h.kind == kind))
            .or_else(|| by(&|h| family(&h.kind) == family(kind)))
    }
}
