//! Print one reusable, lossless module grid per source row. A copy only adds a placement.
use super::codes::{modules, Symbology};
use ff_core::{FfError, Result};
use ff_pdf::{
    draw::Canvas,
    font::{Fonts, Style},
    geom::Matrix,
    pages, Doc,
};
use lopdf::{dictionary, Stream};
use serde::Deserialize;
use std::fmt::Write;

const PT: f64 = 72.0 / 25.4;
const MAX_LABELS: usize = 5000;
const MAX_PAGES: usize = 250;

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Sheet {
    page_width_mm: f64,
    page_height_mm: f64,
    columns: usize,
    rows: usize,
    margin_mm: f64,
    gap_mm: f64,
    start_slot: usize,
    down_first: bool,
    symbology: Symbology,
    records: Vec<Label>,
}

#[derive(Deserialize)]
struct Label {
    row: usize,
    payload: String,
    label: String,
    copies: usize,
}

impl Sheet {
    pub fn render(&self) -> Result<(Vec<u8>, usize, usize)> {
        if !(1..=500).contains(&self.records.len())
            || !(1..=50).contains(&self.columns)
            || !(1..=50).contains(&self.rows)
            || !(50.0..=500.0).contains(&self.page_width_mm)
            || !(50.0..=500.0).contains(&self.page_height_mm)
            || !(0.0..=250.0).contains(&self.gap_mm)
            || !(0.0..=250.0).contains(&self.margin_mm)
        {
            return Err(FfError::invalid("Check the paper, grid and batch size."));
        }
        let capacity = self.columns * self.rows;
        if !(1..=capacity).contains(&self.start_slot) {
            return Err(FfError::invalid("Choose a first position inside the sheet."));
        }
        let dimension =
            |length: f64, n: usize| (length - 2.0 * self.margin_mm - self.gap_mm * (n - 1) as f64) / n as f64;
        let cw = dimension(self.page_width_mm, self.columns);
        let ch = dimension(self.page_height_mm, self.rows);
        if cw < 10.0 || ch < 10.0 {
            return Err(FfError::invalid("Each cell needs at least 10 mm on both sides."));
        }
        let mut total = 0;
        for r in &self.records {
            if !(1..=100).contains(&r.copies)
                || r.payload.trim().is_empty()
                || r.payload.len() > 4096
                || r.label.chars().count() > 128
                || r.label.chars().any(char::is_control)
            {
                return Err(FfError::invalid(format!(
                    "Check the content, label and copies in row {}.",
                    r.row
                )));
            }
            total += r.copies;
        }
        let mut slot = self.start_slot - 1;
        let count = (slot + total).div_ceil(capacity);
        if total > MAX_LABELS || count > MAX_PAGES {
            return Err(FfError::invalid(
                "Split this batch into at most 5,000 labels and 250 pages per PDF.",
            ));
        }

        let mut doc = Doc::blank();
        let mut fonts = Fonts::default();
        fonts.installed_too = true;
        let mut ids = Vec::new();
        let mut canvas = Canvas::default();
        let style = Style::default();
        for (i, r) in self.records.iter().enumerate() {
            let code = modules(self.symbology, &r.payload).map_err(|_| {
                FfError::invalid(format!("Row {} cannot be encoded. Check its length and format.", r.row))
            })?;
            let quiet = code.quiet as usize;
            let w = code.grid[0].len() + 2 * quiet;
            let h = code.grid.len() + 2 * quiet;
            let caption = if r.label.is_empty() { 0.0 } else { 5.0 };
            let module = ((cw - 2.0) / w as f64).min((ch - caption - 2.0) / h as f64);
            if module < 0.2 {
                return Err(FfError::invalid(format!(
                    "Row {} needs a larger cell. Reduce rows or columns.",
                    r.row
                )));
            }
            let width = fonts.width(&r.label, style)?;
            let size = 9.0_f64.min((cw - 2.0) * PT / width.max(0.01));
            if size < 6.0 {
                return Err(FfError::invalid(format!(
                    "Shorten the label on row {} or use wider cells.",
                    r.row
                )));
            }
            let stride = w.div_ceil(8);
            let mut bits = vec![255u8; stride * h];
            for (y, line) in code.grid.iter().enumerate() {
                for (x, dark) in line.iter().enumerate() {
                    if *dark {
                        bits[(y + quiet) * stride + (x + quiet) / 8] &= !(128 >> ((x + quiet) % 8));
                    }
                }
            }
            let image = doc.d.add_object(Stream::new(
                dictionary! {
                    "Type"=>"XObject", "Subtype"=>"Image", "ColorSpace"=>"DeviceGray",
                    "Width"=>w as i64, "Height"=>h as i64, "BitsPerComponent"=>1, "Interpolate"=>false
                },
                bits,
            ));
            let (iw, ih) = (w as f64 * module, h as f64 * module);
            let key = format!("C{i}");
            for _ in 0..r.copies {
                let pos = slot % capacity;
                let (col, row) = if self.down_first {
                    (pos / self.rows, pos % self.rows)
                } else {
                    (pos % self.columns, pos / self.columns)
                };
                let x = self.margin_mm + col as f64 * (cw + self.gap_mm) + cw / 2.0;
                let y = self.page_height_mm - self.margin_mm - row as f64 * (ch + self.gap_mm) - ch;
                canvas.images.set(key.as_bytes(), image);
                let _ = writeln!(
                    canvas.ops,
                    "q {:.5} 0 0 {:.5} {:.5} {:.5} cm /{key} Do Q",
                    iw * PT,
                    ih * PT,
                    (x - iw / 2.0) * PT,
                    (y + (ch + caption - ih) / 2.0) * PT
                );
                if caption > 0.0 {
                    canvas.line(
                        &mut doc,
                        &mut fonts,
                        &r.label,
                        style,
                        size,
                        "0 0 0",
                        Matrix::translate(x * PT - width * size / 2.0, (y + 1.6) * PT),
                    )?;
                }
                slot += 1;
                if slot.is_multiple_of(capacity) || slot == self.start_slot - 1 + total {
                    let page = pages::blank_page(&mut doc, self.page_width_mm * PT, self.page_height_mm * PT, None)?;
                    std::mem::take(&mut canvas).place(&mut doc, page, false)?;
                    ids.push(page);
                }
            }
        }
        fonts.finish(&mut doc)?;
        doc.set_pages(&ids)?;
        if !doc.warnings.is_empty() {
            return Err(FfError::invalid(
                "A label could not be printed faithfully. Check the caption characters.",
            ));
        }
        Ok((doc.save()?, count, total))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn example() -> Sheet {
        serde_json::from_value(serde_json::json!({"pageWidthMm":210,"pageHeightMm":297,"columns":2,"rows":3,
            "marginMm":10,"gapMm":4,"startSlot":1,"downFirst":false,"symbology":"ean13",
            "records":[{"row":2,"payload":"4006381333931","label":"A","copies":6},{"row":3,"payload":"5901234123457","label":"B","copies":2}]})).unwrap()
    }
    #[test]
    fn copies_and_unused_positions_count_toward_the_last_page() {
        let mut sheet = example();
        for (start, pages) in [(1, 2), (6, 3)] {
            sheet.start_slot = start;
            let (pdf, n, labels) = sheet.render().unwrap();
            assert_eq!((n, labels), (pages, 8));
            assert_eq!(Doc::open(&pdf, None).unwrap().page_ids().len(), pages);
        }
    }
    #[test]
    fn a_bad_row_or_grid_refuses_the_whole_sheet() {
        let mut s = example();
        s.columns = 0;
        assert!(s.render().is_err());
        s.columns = 2;
        s.records[1].payload = "4006381333932".into();
        assert!(s.render().is_err());
        s.records[1].payload = "4006381333931".into();
        s.records[0].copies = 101;
        assert!(s.render().is_err());
        s.records[0].copies = 1;
        s.records[0].label = "W".repeat(120);
        assert!(s.render().is_err());
    }
}
