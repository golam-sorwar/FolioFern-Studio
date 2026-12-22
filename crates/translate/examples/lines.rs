//! Translates the lines of standard input: `lines <folder> [threads]`. Prints time and clearness for measuring.
use std::io::Read;
fn main() {
    let a: Vec<String> = std::env::args().collect();
    let read = |n: &str| std::fs::read(std::path::Path::new(&a[1]).join(n));
    let t = std::time::Instant::now();
    let (v, target) = match read("vocab").or_else(|_| read("vocab.spm")) {
        Ok(v) => (v, None),
        Err(_) => (
            read("srcVocab").or_else(|_| read("source.spm")).unwrap(),
            Some(read("trgVocab").or_else(|_| read("target.spm")).unwrap()),
        ),
    };
    let m = read("model").or_else(|_| read("model.bin")).unwrap();
    let m = ff_translate::Translator::read(m, &v, target.as_deref()).unwrap();
    let mut s = String::new();
    std::io::stdin().read_to_string(&mut s).unwrap();
    let lines: Vec<String> = s.lines().filter(|l| !l.is_empty()).map(str::to_owned).collect();
    let loaded = t.elapsed();
    let threads = a.get(2).map_or(1, |n| n.parse().unwrap());
    let r = m.translate(&lines, threads, &|_| true).unwrap();
    for x in &r {
        println!("{}", x.text);
        if std::env::var_os("CLEAR").is_some() {
            eprintln!("{:.3} {:?}", x.clear, x.failed);
        }
    }
    eprintln!("load {:.2?}, all {:.2?}", loaded, t.elapsed());
}
