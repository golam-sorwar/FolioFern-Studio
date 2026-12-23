//! Office documents, web pages and tables to PDF without another program.
//!
//! Every format becomes one of three simple models: running text, sheets or slides. These are laid out into
//! drawing operations and written as a PDF. Nothing is loaded from outside the file.
pub mod chart;
pub mod css;
pub mod docx;
pub mod drawing;
pub mod flow;
pub mod html;
pub mod ink;
pub mod lines;
pub mod numbers;
pub mod ods;
pub mod odt;
pub mod pack;
pub mod pptx;
pub mod rtf;
pub mod shapes;
pub mod sheet;
pub mod symbols;
pub mod tags;
pub mod xlsx;

use ff_core::{FfError, OfficeOptions, Result, Warning};
use ff_pdf::Doc;

/// Whether a format can be read here. The old binary ones can't.
pub fn reads(kind: &str) -> bool {
    matches!(kind, "docx" | "xlsx" | "csv" | "pptx" | "odt" | "ods" | "rtf")
}
/// Lays out a web page that was made harmless. `paper` is width, height and margin.
pub fn page(src: &str, paper: Option<[f64; 3]>) -> Result<(Doc, Vec<Warning>)> {
    let mut ink = ink::Ink::new();
    let story = html::read(src, paper, &mut ink)?;
    let pages = flow::Press::story(&mut ink, &story)?;
    ink.finish(pages)
}
/// Converts a document whose archive was already checked.
pub fn to_pdf(b: &[u8], kind: &str, o: &OfficeOptions) -> Result<(Doc, Vec<Warning>)> {
    let mut ink = ink::Ink::new();
    let pages = match kind {
        "docx" => {
            let story = docx::read(b, &mut ink)?;
            flow::Press::story(&mut ink, &story)?
        }
        "rtf" => {
            let story = rtf::read(b, &mut ink)?;
            flow::Press::story(&mut ink, &story)?
        }
        "odt" => {
            let story = odt::read(b, &mut ink)?;
            flow::Press::story(&mut ink, &story)?
        }
        "xlsx" => {
            let sheets = xlsx::read(b, &mut ink)?;
            sheet::print(&mut ink, &sheets)?
        }
        "ods" => {
            let sheets = ods::read(b, &mut ink)?;
            sheet::print(&mut ink, &sheets)?
        }
        "csv" => {
            let sheets = xlsx::csv(b, &mut ink)?;
            sheet::print(&mut ink, &sheets)?
        }
        "pptx" => pptx::read(b, o, &mut ink)?,
        _ => return Err(FfError::unsupported("this file type")),
    };
    ink.finish(pages)
}
