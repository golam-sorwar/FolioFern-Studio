//! Lists the paragraphs of a page: `cargo run -p ff-pdf --example blocks file.pdf 1`
fn main() {
    let a: Vec<String> = std::env::args().collect();
    let b = std::fs::read(&a[1]).unwrap();
    let d = ff_pdf::Doc::open(&b, None).unwrap();
    let p = a.get(2).map_or(0, |n| n.parse::<usize>().unwrap() - 1);
    let c = ff_pdf::inspect::page_content(&d, p).unwrap();
    for b in &c.blocks {
        println!(
            "{} {:?} rows {} lead {:.1} indent {:.1} at {:.0},{:.0} {:.0}x{:.0} spans {} {} | {}",
            b.index,
            b.align,
            b.lines,
            b.leading,
            b.indent,
            b.area.x,
            b.area.y,
            b.area.w,
            b.area.h,
            b.spans.len(),
            b.blocked,
            b.text
        );
    }
    println!("{} shapes, {} pictures", c.shapes.len(), c.images.len());
}
