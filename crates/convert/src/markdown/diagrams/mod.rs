//! Diagrams. Each grammar is read into a model of its own kind, and the models are drawn here with words
//! that were measured first. `graph` and `layers` place boxes and lines for most of them.
mod architecture;
mod class;
mod dot;
mod er;
mod flow;
mod git;
mod graph;
mod layers;
pub mod mermaid;
mod sequence;
mod state;
mod time;
mod tree;
mod uml;

use super::{
    board::{trouble, Board, Made, Theme},
    charts::more,
    inline,
    registry::{Drawing, Fence, FenceRenderer, Surface, Trouble},
};
use ff_core::MdFamily;
pub use graph::some;
use mermaid::Script;

/// Lines, columns and what is to be said about them.
type Notes = Vec<(usize, usize, String)>;
/// What the first line of a fence asks for: `{theme=grey}`.
pub fn theme(fence: &Fence, own: bool) -> Theme {
    let a = fence.info.find('{').and_then(|i| inline::attributes(&fence.info[i..]));
    let grey = match a.as_ref().and_then(|a| a.0.get("theme")) {
        Some(t) => matches!(t, "grey" | "gray" | "neutral" | "print"),
        None => own,
    };
    if grey {
        Theme::GREY
    } else {
        Theme::PLAIN
    }
}

/// Fences in the Mermaid grammar, and those that carry the name of one kind.
pub struct Mermaid;
impl FenceRenderer for Mermaid {
    fn family(&self) -> MdFamily {
        MdFamily::Diagram
    }
    fn reads(&self, language: &str) -> bool {
        ["mermaid", "flowchart", "flow", "sequence"]
            .iter()
            .any(|l| l.eq_ignore_ascii_case(language))
    }
    fn draw(&self, fence: &Fence, on: &mut Surface) -> Result<Drawing, Trouble> {
        // A fence named after its kind may leave the first line out.
        let named = match fence.language.to_ascii_lowercase().as_str() {
            "flowchart" | "flow" => Some(("flowchart TD", &["flowchart", "graph"][..])),
            "sequence" => Some(("sequenceDiagram", &["sequenceDiagram"][..])),
            _ => None,
        };
        let mut s = Script::read(fence.source)?;
        let mut added = String::new();
        if let Some((first, kinds)) = named {
            if !kinds.contains(&s.kind.as_str()) {
                added = format!("{first}\n{}", fence.source);
                s = Script::read(&added)?;
            }
        }
        let shift = usize::from(!added.is_empty());
        let mut b = Board::new(on, theme(fence, s.grey));
        let r = drawn(&s, &mut b);
        let back = |t: Trouble| Trouble {
            line: t.line.saturating_sub(shift),
            ..t
        };
        let alt = r.map_err(back)?;
        b.notes.iter_mut().for_each(|n| *n = back(n.clone()));
        let alt = if s.told.is_empty() { alt } else { s.told.clone() };
        b.done(alt)
    }
}
/// Graphs in the DOT language.
pub struct Dot;
impl FenceRenderer for Dot {
    fn family(&self) -> MdFamily {
        MdFamily::Diagram
    }
    fn reads(&self, language: &str) -> bool {
        ["dot", "graphviz"].iter().any(|l| l.eq_ignore_ascii_case(language))
    }
    fn draw(&self, fence: &Fence, on: &mut Surface) -> Result<Drawing, Trouble> {
        let mut b = Board::new(on, theme(fence, false));
        let (g, notes) = dot::read(fence.source)?;
        say(&mut b, notes);
        g.draw(&mut b, 0.0)?;
        let told = g.told("Graph");
        b.done(told)
    }
}
/// Diagrams in the PlantUML language.
pub struct Uml;
impl FenceRenderer for Uml {
    fn family(&self) -> MdFamily {
        MdFamily::Diagram
    }
    fn reads(&self, language: &str) -> bool {
        ["plantuml", "puml", "uml"]
            .iter()
            .any(|l| l.eq_ignore_ascii_case(language))
    }
    fn draw(&self, fence: &Fence, on: &mut Surface) -> Result<Drawing, Trouble> {
        let mut b = Board::new(on, theme(fence, false));
        let told = uml::draw(fence.source, &mut b)?;
        b.done(told)
    }
}
fn say(b: &mut Board, notes: Notes) {
    for (l, c, m) in notes {
        b.note(l, c, m);
    }
}
/// Draws on the board and gives a description.
fn drawn(s: &Script, b: &mut Board) -> Made<String> {
    match s.kind.as_str() {
        "flowchart" | "graph" | "flowchart-elk" => {
            let word = s.rest.split([' ', ';', '\t']).next().unwrap_or("");
            let way = if word.is_empty() {
                Default::default()
            } else {
                flow::way(word).ok_or_else(|| trouble(s.first, s.kind.len() + 1, "a direction is TB, BT, LR or RL"))?
            };
            let body = s.body(word);
            let (mut g, notes) = flow::read(&body, way)?;
            say(b, notes);
            g.title = s.title.clone();
            let k = 0.75;
            g.wrap = s.number("wrappingWidth").map(|w| w * k / b.size);
            g.gaps = [
                s.number("nodeSpacing").map(|v| v * k),
                s.number("rankSpacing").map(|v| v * k),
            ];
            g.draw(b, 0.0)?;
            Ok(g.told("Flowchart"))
        }
        "sequenceDiagram" => {
            let (q, notes) = sequence::read(s)?;
            say(b, notes);
            q.draw(b)?;
            Ok(q.told())
        }
        "classDiagram" | "classDiagram-v2" => {
            let (g, notes) = class::read(s)?;
            say(b, notes);
            g.draw(b, 0.0)?;
            Ok(g.told("Classes"))
        }
        "erDiagram" => {
            let g = er::read(s)?;
            g.draw(b, 0.0)?;
            Ok(g.told("Entities and relations"))
        }
        "stateDiagram" | "stateDiagram-v2" => {
            let g = state::read(s)?;
            g.draw(b, 0.0)?;
            Ok(g.told("States"))
        }
        "gantt" => time::gantt(s, b),
        "timeline" => time::timeline(s, b),
        "journey" => time::journey(s, b),
        "mindmap" => tree::draw(s, b),
        "gitGraph" => git::draw(s, b),
        "architecture-beta" | "architecture" => architecture::draw(s, b),
        "pie" => more::round(s, b),
        "xychart-beta" | "xychart" => more::xy(s, b),
        "quadrantChart" => more::quadrant(s, b),
        "sankey-beta" | "sankey" => more::sankey(s, b),
        k => Err(trouble(
            s.first,
            0,
            format!("diagrams of the kind “{k}” are not supported"),
        )),
    }
}
