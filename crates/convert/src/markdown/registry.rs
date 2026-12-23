//! Fences that stand for a drawing, and who draws them.
//!
//! An owner of a family implements `FenceRenderer` and adds it to `Registry::standard`. Until then, and
//! whenever drawing fails, the source is shown in a frame with a label and a warning. A renderer gets text
//! and measures, never a file or an address; what it may use from chosen files comes through `Surface`.
use crate::builtin::ink::{Ink, Op};
use ff_core::MdFamily;

/// Names of fences and what they are called. Unknown names are code.
const FAMILIES: [(&str, MdFamily, &str); 22] = [
    ("mermaid", MdFamily::Diagram, "Diagram"),
    ("flowchart", MdFamily::Diagram, "Flowchart"),
    ("flow", MdFamily::Diagram, "Flowchart"),
    ("sequence", MdFamily::Diagram, "Sequence diagram"),
    ("dot", MdFamily::Diagram, "Graph"),
    ("graphviz", MdFamily::Diagram, "Graph"),
    ("plantuml", MdFamily::Diagram, "Software diagram"),
    ("puml", MdFamily::Diagram, "Software diagram"),
    ("uml", MdFamily::Diagram, "Software diagram"),
    ("d2", MdFamily::Diagram, "Diagram"),
    ("chart", MdFamily::Chart, "Chart"),
    ("vega", MdFamily::Chart, "Chart"),
    ("vega-lite", MdFamily::Chart, "Chart"),
    ("echarts", MdFamily::Chart, "Chart"),
    ("plot", MdFamily::Chart, "Chart"),
    ("geojson", MdFamily::Map, "Map"),
    ("topojson", MdFamily::Map, "Map"),
    ("map", MdFamily::Map, "Map"),
    ("math", MdFamily::Maths, "Formula"),
    ("maths", MdFamily::Maths, "Formula"),
    ("latex-math", MdFamily::Maths, "Formula"),
    ("katex", MdFamily::Maths, "Formula"),
];
pub fn family(language: &str) -> Option<MdFamily> {
    let known = FAMILIES.iter().find(|f| f.0.eq_ignore_ascii_case(language));
    known.map(|f| f.1)
}
/// What a drawing is called before its source. The first words of the source know better than the fence.
pub fn label(language: &str, source: &str) -> &'static str {
    let first = source
        .lines()
        .map(str::trim)
        .find(|l| !l.is_empty() && !l.starts_with("%%") && !l.starts_with("//"));
    let word = first.and_then(|l| l.split([' ', ':', ';']).next()).unwrap_or("");
    if language.eq_ignore_ascii_case("mermaid") {
        let name = match word {
            "flowchart" | "graph" => "Flowchart",
            "sequenceDiagram" => "Sequence diagram",
            "classDiagram" => "Class diagram",
            "stateDiagram" | "stateDiagram-v2" => "State diagram",
            "erDiagram" => "Entity relationship diagram",
            "gantt" => "Gantt chart",
            "pie" => "Pie chart",
            "mindmap" => "Mind map",
            "timeline" => "Timeline",
            "journey" => "User journey",
            "gitGraph" => "Git graph",
            "xychart-beta" | "xychart" => "Chart",
            "quadrantChart" => "Quadrant chart",
            "sankey-beta" | "sankey" => "Flow of amounts",
            "architecture-beta" | "architecture" => "Architecture",
            _ => "Diagram",
        };
        return name;
    }
    FAMILIES
        .iter()
        .find(|f| f.0.eq_ignore_ascii_case(language))
        .map_or("Drawing", |f| f.2)
}

/// One fence to draw.
#[derive(Debug, Clone, Copy)]
pub struct Fence<'a> {
    pub family: MdFamily,
    pub language: &'a str,
    /// The rest of the line that opens the fence.
    pub info: &'a str,
    /// Lines end with `\n`; marks of quotes and lists around the fence are gone.
    pub source: &'a str,
}
/// Where a renderer draws: fonts to measure with, the room there is, and files a person chose.
///
/// `info` of a fence may hold wishes for a drawing in braces: `{theme=grey}`.
pub struct Surface<'a> {
    pub ink: &'a mut Ink,
    /// Width of the text, in points.
    pub width: f64,
    /// Height of an empty page.
    pub height: f64,
    /// Size of ordinary text.
    pub size: f64,
    pub files: &'a [(String, Vec<u8>)],
}
/// A finished drawing. Places count from its top left corner, in points.
#[derive(Debug, Clone, Default)]
pub struct Drawing {
    pub w: f64,
    pub h: f64,
    /// How far it reaches below the line of text it may stand in.
    pub drop: f64,
    pub ops: Vec<Op>,
    /// What it shows, for people who cannot see it.
    pub alt: String,
    /// What was left out or is missing in its data, with places inside the source.
    pub notes: Vec<Trouble>,
    /// The numbers of a chart or map as a table, headings first.
    pub table: Vec<Vec<String>>,
    /// Boxes and the words they show when somebody points at them.
    pub spots: Vec<([f64; 4], String)>,
}
/// Why a fence could not be drawn. Line and column count from 0 inside its source.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Trouble {
    pub line: usize,
    pub column: usize,
    pub message: String,
}
pub trait FenceRenderer: Send + Sync {
    fn family(&self) -> MdFamily;
    /// Whether it reads this language. One family may have several renderers.
    fn reads(&self, language: &str) -> bool;
    /// Must not panic, and must stop by itself on sources of any kind.
    fn draw(&self, fence: &Fence, on: &mut Surface) -> Result<Drawing, Trouble>;
}

#[derive(Default)]
pub struct Registry(Vec<Box<dyn FenceRenderer>>);
impl Registry {
    /// Every renderer this version has.
    pub fn standard() -> Self {
        let mut r = Self::default();
        r.add(Box::new(super::diagrams::Mermaid));
        r.add(Box::new(super::diagrams::Dot));
        r.add(Box::new(super::diagrams::Uml));
        r.add(Box::new(super::charts::Charts));
        r.add(Box::new(super::maps::Maps));
        r
    }
    /// Later ones are asked first.
    pub fn add(&mut self, r: Box<dyn FenceRenderer>) {
        self.0.push(r);
    }
    pub fn find(&self, family: MdFamily, language: &str) -> Option<&dyn FenceRenderer> {
        let mut all = self.0.iter().rev().map(|r| &**r);
        all.find(|r| r.family() == family && r.reads(language))
    }
}
