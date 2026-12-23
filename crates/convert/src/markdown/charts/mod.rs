//! Charts from data. `vega` reads the grammar, `plot` draws the frame, `more` holds the charts that have a
//! short grammar of their own.
pub mod data;
pub mod format;
pub mod json;
pub mod more;
pub mod plot;
mod vega;

use super::{
    board::Board,
    diagrams::theme,
    registry::{Drawing, Fence, FenceRenderer, Surface, Trouble},
};
use ff_core::MdFamily;

pub struct Charts;
impl FenceRenderer for Charts {
    fn family(&self) -> MdFamily {
        MdFamily::Chart
    }
    fn reads(&self, language: &str) -> bool {
        ["chart", "vega-lite"].iter().any(|l| l.eq_ignore_ascii_case(language))
    }
    fn draw(&self, fence: &Fence, on: &mut Surface) -> Result<Drawing, Trouble> {
        let mut b = Board::new(on, theme(fence, false));
        let told = vega::draw(&mut b, fence.source)?;
        b.done(told)
    }
}
