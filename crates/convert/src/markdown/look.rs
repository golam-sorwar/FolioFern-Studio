//! How a published document looks: the style of each template, and the harmless part of a style file a person
//! chose. The same rules reach the PDF and the web page.
use super::code::Hue;
use ff_core::{MarkdownOptions, MdCodeTheme, MdDesign, MdTemplate};
use std::fmt::Write;

const MOST_STYLE: usize = 64 << 10;
const MOST_RULES: usize = 500;

/// Colour of a stretch of code, or nothing where the theme has none.
pub fn hue(t: MdCodeTheme, h: Hue) -> Option<&'static str> {
    let place = match h {
        Hue::Plain => return None,
        Hue::Comment => 0,
        Hue::Word => 1,
        Hue::Text => 2,
        Hue::Number => 3,
    };
    let all = match t {
        MdCodeTheme::Colour => ["#59636e", "#8b2f8f", "#0a5c2f", "#0550ae"],
        MdCodeTheme::Contrast => ["#474f58", "#7a0f6e", "#05401f", "#023b95"],
        MdCodeTheme::Grey => ["#6e6e6e", "#000000", "#3c3c3c", "#3c3c3c"],
        MdCodeTheme::Plain => return None,
    };
    Some(all[place])
}
/// Whether words of the language are bold, for themes without colours to tell them apart.
pub fn heavy(t: MdCodeTheme, h: Hue) -> bool {
    t == MdCodeTheme::Grey && h == Hue::Word
}

/// A name of a font that can stand in a style sheet.
fn family(d: &MdDesign) -> String {
    let name: String = d
        .font
        .chars()
        .filter(|c| c.is_alphanumeric() || " -_.".contains(*c))
        .collect();
    let own = match d.template {
        MdTemplate::Academic => "'Times New Roman',serif",
        _ => "Arial,sans-serif",
    };
    match name.trim() {
        "" => own.into(),
        n => format!("'{n}',{own}"),
    }
}

/// The rules both the pages and a web page follow.
pub fn shared(o: &MarkdownOptions) -> String {
    let d = &o.design;
    let size = (o.size as f64).clamp(6.0, 32.0);
    let usual = match d.template {
        MdTemplate::Academic => 1.3,
        MdTemplate::Minimal => 1.5,
        _ => 1.42,
    };
    let leading = if d.leading > 0.0 { d.leading as f64 } else { usual };
    let mut s = format!(
        "body{{font-family:{family};font-size:{size}pt;line-height:{leading:.2};color:#1f2328}}
p,ul,ol,dl,pre,blockquote{{margin-top:0;margin-bottom:.75em}} li p{{margin-bottom:.35em}} li{{margin-bottom:.15em}}
ul.tight p,ol.tight p{{margin:0}} li ul,li ol{{margin-top:.15em}} ul,ol{{padding-left:2em}} ul.tasks{{list-style-type:none;padding-left:1.2em}}
h1,h2,h3,h4,h5,h6{{line-height:1.25;margin-top:1.1em;margin-bottom:.55em}}
h1{{font-size:1.9em}} h2{{font-size:1.45em}} h3{{font-size:1.2em}} h4{{font-size:1.05em}} h5{{font-size:1em}} h6{{font-size:.92em;color:#59636e}}
code{{font-family:'Courier New',monospace;font-size:.9em;background-color:#eff1f3}}
pre{{font-family:'Courier New',monospace;font-size:.84em;line-height:1.35;background-color:#f6f8fa;border:.6pt solid #d0d7de;padding:7pt 9pt}}
pre code{{background:none;font-size:1em}}
blockquote{{margin-left:0;margin-right:0;border-left:2.6pt solid #d0d7de;padding-left:10pt;color:#59636e}}
blockquote p,.alert p{{margin-bottom:.4em}}
.alert{{border-left:2.6pt solid #0969da;padding:2pt 0 2pt 10pt;margin-bottom:.75em}} .alert .name{{font-weight:bold;margin-bottom:.25em}}
table{{border-collapse:collapse;margin-bottom:.9em}} th,td{{border:.6pt solid #d0d7de;padding:3pt 7pt;vertical-align:top}}
th{{background-color:#f6f8fa}} table p{{margin:0}}
dt{{font-weight:bold}} dd{{margin-left:1.8em;margin-bottom:.4em}} dd p{{margin-bottom:.3em}}
hr{{border-top:1.2pt solid #d0d7de;margin-top:1.2em;margin-bottom:1.2em}} mark{{background-color:#fff3a3}}
a[href]{{color:#0969da;text-decoration:none}}
figure{{margin:0;margin-bottom:.9em;text-align:center}} figcaption,.caption{{font-size:.9em;color:#59636e;margin-top:.3em}}
.caption{{text-align:center;margin-bottom:.4em}} .part{{font-size:.85em;color:#59636e;margin-bottom:.3em}}
.drawing{{text-align:center;margin-bottom:.8em}} .kept{{font-size:.85em;color:#9a6700;margin-bottom:.2em}} .no{{color:#8c959f}}
.toc a[href]{{color:#1f2328}} .toc{{margin-bottom:1em}} .refs p{{margin-bottom:.4em}}
.cover{{text-align:center}} .cover .title{{font-size:2.6em;font-weight:bold;line-height:1.2;margin-bottom:.5em}}
.cover .under{{font-size:1.3em;color:#59636e;margin-bottom:2.4em}} .cover .by{{font-size:1.1em;margin-bottom:.4em}}\n",
        family = family(d),
    );
    s += match d.template {
        MdTemplate::Readme => "",
        MdTemplate::Report => {
            "h1,h2,h3{color:#1f3a5f} h1{font-size:1.8em} th{background-color:#e4ebf3;color:#1f3a5f}
.cover .title{color:#1f3a5f}\n"
        }
        MdTemplate::Technical => {
            "h1{font-size:1.75em;border-bottom:1.2pt solid #1f2328;padding-bottom:.2em} h2{font-size:1.4em}
h3{font-size:1.15em} tbody tr:nth-child(even) td{background-color:#fafbfc}\n"
        }
        MdTemplate::Academic => {
            "h1{font-size:1.6em;text-align:center} h2{font-size:1.25em} h3{font-size:1.1em;font-style:italic}
h4,h5,h6{font-size:1em;font-style:italic;color:#1f2328} a[href]{color:#1f2328}
th,td{border:none;border-bottom:.4pt solid #b8bec5} th{border-top:1pt solid #1f2328;border-bottom:.7pt solid #1f2328}
figcaption,.caption{color:#1f2328}\n"
        }
        MdTemplate::Minimal => {
            "h1{font-size:1.6em} h2{font-size:1.3em} h3{font-size:1.1em} h1,h2,h3{font-weight:normal}
th,td{border:none;border-bottom:.4pt solid #d0d7de} th{border-bottom:.8pt solid #59636e}
pre{border:none;border-left:1pt solid #d0d7de}\n"
        }
    };
    if d.justify {
        s += "p,li,dd{text-align:justify} table p,figcaption,.caption,.cover p,.toc p,.drawing{text-align:inherit}\n";
        s += "figcaption{text-align:inherit} .caption,.cover p,.drawing{text-align:center} pre,.toc p{text-align:left}\n";
    }
    if !d.backgrounds {
        s += "code,pre,th,td,mark{background:none} mark{text-decoration:underline} th{border-bottom:1pt solid #59636e}\n";
        s += "tbody tr:nth-child(even) td{background:none}\n";
    }
    s
}

/// What of a style file is used, and what is not, with the lines it stands on.
#[derive(Debug, Default, PartialEq)]
pub struct Sheet {
    pub css: String,
    pub ignored: Vec<String>,
}
const ELEMENTS: [&str; 34] = [
    "body",
    "h1",
    "h2",
    "h3",
    "h4",
    "h5",
    "h6",
    "p",
    "a",
    "ul",
    "ol",
    "li",
    "dl",
    "dt",
    "dd",
    "blockquote",
    "code",
    "pre",
    "table",
    "thead",
    "tbody",
    "tr",
    "th",
    "td",
    "hr",
    "figure",
    "figcaption",
    "mark",
    "strong",
    "em",
    "del",
    "sup",
    "sub",
    "img",
];
const CLASSES: [&str; 8] = ["alert", "name", "caption", "toc", "refs", "cover", "title", "kept"];
const PROPERTIES: [&str; 30] = [
    "color",
    "background-color",
    "font-family",
    "font-size",
    "font-weight",
    "font-style",
    "text-align",
    "text-decoration",
    "text-transform",
    "text-indent",
    "letter-spacing",
    "line-height",
    "list-style-type",
    "margin",
    "margin-top",
    "margin-right",
    "margin-bottom",
    "margin-left",
    "padding",
    "padding-top",
    "padding-right",
    "padding-bottom",
    "padding-left",
    "border",
    "border-top",
    "border-right",
    "border-bottom",
    "border-left",
    "break-before",
    "break-inside",
];

/// Reads a style file. Only simple selectors, known properties and plain values pass; nothing in it can load
/// a file, run, or leave the page.
pub fn style_file(src: &str) -> Sheet {
    let mut out = Sheet::default();
    if src.len() > MOST_STYLE {
        out.ignored.push("the style file is larger than 64 KB".into());
        return out;
    }
    // Comments become spaces of the same length, so lines still count.
    let mut s = String::with_capacity(src.len());
    let mut rest = src;
    while let Some(i) = rest.find("/*") {
        let e = rest[i + 2..].find("*/").map_or(rest.len(), |e| i + e + 4);
        s += &rest[..i];
        s.extend(rest[i..e].chars().map(|c| if c == '\n' { '\n' } else { ' ' }));
        rest = &rest[e..];
    }
    s += rest;
    let line = |at: usize| s[..at].matches('\n').count() + 1;
    let (mut at, mut rules) = (0, 0);
    while let Some(open) = s[at..].find(['{', ';']).map(|i| at + i) {
        let head = s[at..open].trim();
        let from = at + (s[at..open].len() - s[at..open].trim_start().len());
        if s.as_bytes()[open] == b';' {
            out.ignored.push(format!("line {}: {}", line(from), brief(head)));
            at = open + 1;
            continue;
        }
        // Rules inside of rules belong to `@media` and the like, which are left out as a whole.
        let (mut deep, mut end) = (0, s.len());
        for (i, c) in s[open..].char_indices() {
            match c {
                '{' => deep += 1,
                '}' => deep -= 1,
                _ => {}
            }
            if deep == 0 {
                end = open + i;
                break;
            }
        }
        let body = &s[open + 1..end.max(open + 1)];
        at = (end + 1).min(s.len());
        rules += 1;
        if rules > MOST_RULES {
            out.ignored
                .push(format!("line {}: more than {MOST_RULES} rules", line(from)));
            break;
        }
        let selectors: Option<Vec<String>> = head.split(',').map(selector).collect();
        let Some(selectors) = selectors.filter(|_| !body.contains('{')) else {
            out.ignored.push(format!("line {}: {}", line(from), brief(head)));
            continue;
        };
        let (mut kept, mut place) = (String::new(), open + 1);
        for d in body.split(';') {
            let start = place + (d.len() - d.trim_start().len());
            place += d.len() + 1;
            if d.trim().is_empty() {
                continue;
            }
            match declaration(d) {
                Some(d) => kept += &d,
                None => out.ignored.push(format!("line {}: {}", line(start), brief(d.trim()))),
            }
        }
        if !kept.is_empty() {
            let _ = writeln!(out.css, "{}{{{kept}}}", selectors.join(","));
        }
    }
    if !s[at..].trim().is_empty() {
        out.ignored
            .push(format!("line {}: {}", line(at), brief(s[at..].trim())));
    }
    out
}
fn brief(s: &str) -> String {
    let one: String = s.split_whitespace().collect::<Vec<_>>().join(" ");
    let mut t: String = one.chars().take(50).collect();
    if t.len() < one.len() {
        t.push('…');
    }
    t
}
fn selector(s: &str) -> Option<String> {
    let mut out = vec![];
    for part in s.split_whitespace() {
        let base = ["even", "odd"]
            .iter()
            .find_map(|k| part.strip_suffix(&format!(":nth-child({k})")))
            .unwrap_or(part);
        let mut names = base.split('.');
        let element = names.next()?;
        let fine = (element.is_empty() || ELEMENTS.contains(&element)) && names.all(|n| CLASSES.contains(&n));
        if part != ">" && (!fine || base.is_empty()) {
            return None;
        }
        out.push(part);
    }
    let ends = |p: Option<&&str>| p.is_none_or(|p| *p == ">");
    (!ends(out.first()) && !ends(out.last())).then(|| out.join(" "))
}
fn declaration(d: &str) -> Option<String> {
    let (k, v) = d.split_once(':')?;
    let (k, v) = (k.trim().to_ascii_lowercase(), v.trim());
    let k = if k == "background" {
        "background-color".into()
    } else {
        k
    };
    if !PROPERTIES.contains(&k.as_str()) || v.is_empty() || v.len() > 200 {
        return None;
    }
    if k == "font-family" {
        let fine = |c: char| c.is_alphanumeric() || " -_,'\"".contains(c);
        let paired = |q: char| v.matches(q).count() % 2 == 0;
        return (v.chars().all(fine) && paired('"') && paired('\'')).then(|| format!("{k}:{v};"));
    }
    if v.contains('(') {
        // Colours are the only values with brackets.
        crate::builtin::css::colour(v)?;
        let fine = |c: char| c.is_ascii_alphanumeric() || " ,.%()/".contains(c);
        let named = ["rgb(", "rgba(", "hsl(", "hsla("].iter().any(|n| v.starts_with(n));
        return (named && v.chars().all(fine) && k.contains("color")).then(|| format!("{k}:{v};"));
    }
    for w in v.split_whitespace() {
        let word = w.chars().all(|c| c.is_ascii_alphabetic() || c == '-');
        let hex = w
            .strip_prefix('#')
            .is_some_and(|h| matches!(h.len(), 3 | 4 | 6 | 8) && h.bytes().all(|b| b.is_ascii_hexdigit()));
        if !word && !hex && !measure(&k, w) {
            return None;
        }
    }
    Some(format!("{k}:{v};"))
}
/// A number with a unit that leaves the text on the page and readable.
fn measure(k: &str, w: &str) -> bool {
    let e = w
        .find(|c: char| !(c.is_ascii_digit() || c == '.' || c == '-'))
        .unwrap_or(w.len());
    let Ok(n) = w[..e].parse::<f64>() else { return false };
    let pt = match &w[e..] {
        "" if n == 0.0 || matches!(k, "line-height" | "font-weight") => n,
        "pt" => n,
        "px" => n * 0.75,
        "em" | "rem" => n * 11.0,
        "%" => n * 0.11,
        "mm" => n * 72.0 / 25.4,
        "cm" => n * 72.0 / 2.54,
        "in" => n * 72.0,
        _ => return false,
    };
    match k {
        "font-size" => (4.0..=120.0).contains(&pt),
        "line-height" if e == w.len() => (0.8..=5.0).contains(&n),
        "line-height" => (5.0..=200.0).contains(&pt),
        "letter-spacing" => (-1.0..=20.0).contains(&pt),
        "font-weight" => (1.0..=1000.0).contains(&n),
        _ => (0.0..=300.0).contains(&pt),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn only_harmless_rules_of_a_style_file_are_used() {
        let s = style_file(
            "/* mine */\n@import 'x.css';\nh1, .cover .title { color: #123456; position: fixed; background: url(http://a.example/x) }\n@media print { p { color: red } }\np{font-size:0;line-height:1.6;margin:0 4mm}\ndiv script{color:red}\ntable th{background:rgb(1,2,3);font-family:'My Font',serif}\nli{margin-left:-900pt}\nbody::after{content:'x'}",
        );
        assert_eq!(
            s.css,
            "h1,.cover .title{color:#123456;}\np{line-height:1.6;margin:0 4mm;}\ntable th{background-color:rgb(1,2,3);font-family:'My Font',serif;}\n"
        );
        let told = s.ignored.join("\n");
        for x in [
            "line 2: @import",
            "line 3: position",
            "line 3: background: url(",
            "line 4: @media",
            "line 5: font-size:0",
            "line 6: div script",
            "line 8: margin-left",
            "line 9: body::after",
        ] {
            assert!(told.contains(x), "{x} is not told in {told}");
        }
    }
    #[test]
    fn odd_style_files_end() {
        for s in [
            "",
            "{",
            "}",
            "a{",
            "a{b",
            "/*",
            "a{}}}",
            ";;;",
            "@x{{{",
            "é{ü:é}",
            ">{color:red}",
            ".{color:red}",
        ] {
            let r = style_file(s);
            assert!(!r.css.contains("url") && !r.css.contains('@'), "{s}");
        }
        assert_eq!(style_file(&"p{color:red}".repeat(10_000)).css, "");
    }
}
