//! Converts one document with the built-in reader: `office <document> <pdf>`.
fn main() {
    let a: Vec<String> = std::env::args().skip(1).collect();
    let b = std::fs::read(&a[0]).expect("the document");
    let kind = ff_convert::office::sniff(&b, &a[0]).expect("a known kind of document");
    let made = match kind {
        "html" => ff_convert::markup::html_built_in(&b, None, Default::default()),
        kind => ff_convert::office::built_in(&b, kind, &Default::default()),
    };
    let (pdf, notes) = made.expect("a conversion");
    std::fs::write(&a[1], pdf).expect("the result");
    for n in notes {
        println!("{}: {}", n.code, n.detail);
    }
}
