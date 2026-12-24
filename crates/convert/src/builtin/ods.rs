//! OpenDocument spreadsheets. The text of every cell is stored as it is shown, so no number is formatted again.
use super::{
    css::{colour, length},
    ink::{Fill, Ink, Look, Op, Rule, Target},
    lines::{Align, Edge},
    odt::{points, Styles},
    pack::{tree, El, Pack, Step},
    sheet::{cell_name, Cell, Format, Sheet, Side, Value},
};
use ff_core::{FfError, Result};
use std::{collections::HashMap, rc::Rc};

const MOST_CELLS: usize = 2_000_000;
type Words = std::collections::BTreeMap<String, String>;

#[derive(Default)]
struct Number {
    colour: Option<super::ink::Rgb>,
    other: Vec<(String, String)>,
}
struct Reader<'a, 'b> {
    pack: Pack<'b>,
    ink: &'a mut Ink,
    styles: Styles,
    formats: HashMap<String, Rc<Format>>,
    /// Colours that number formats give, each under conditions that lead to another format.
    numbers: HashMap<String, Number>,
    cells: usize,
}
pub fn read(b: &[u8], ink: &mut Ink) -> Result<Vec<Sheet>> {
    let mut pack = Pack::open(b)?;
    let none = || FfError::damaged("the workbook has no sheets");
    let content = pack.text("content.xml").ok_or_else(none)?;
    let look = pack.text("styles.xml").unwrap_or_default();
    let (content, look) = (tree(&content)?, tree(&look).ok());
    let mut styles = Styles::default();
    let roots: Vec<El> = look
        .iter()
        .map(|d| d.root_element())
        .chain([content.root_element()])
        .collect();
    roots.iter().for_each(|r| styles.add(*r));
    let body = content.root_element().path("body/spreadsheet").ok_or_else(none)?;
    let mut r = Reader {
        pack,
        ink,
        styles,
        formats: HashMap::new(),
        numbers: numbers(&roots),
        cells: 0,
    };
    let (mut out, mut hidden) = (vec![], vec![]);
    let limited = body.kids("table").any(|t| t.at("print-ranges").is_some());
    for t in body.kids("table") {
        let name = t.at("name").unwrap_or("").to_owned();
        if r.styles
            .whole("table", t.at("style-name"))
            .get("-display")
            .is_some_and(|d| d == "false")
        {
            hidden.push(name);
            continue;
        }
        // Once an area is set anywhere, only areas are printed.
        if t.at("print") == Some("false") || limited && t.at("print-ranges").is_none() {
            continue;
        }
        let mut s = r.sheet(t, name)?;
        let master = r.styles.master("table", t.at("style-name")).unwrap_or("Default".into());
        page(&roots, &master, &mut s);
        s.measure(r.ink)?;
        out.push(s);
    }
    if !hidden.is_empty() {
        r.ink.warn("sheets-hidden", hidden.join(", "));
    }
    if body.descendants().any(|d| d.is("conditional-format")) {
        r.ink.miss("colours that depend on a value");
    }
    Ok(out)
}
fn numbers(roots: &[El]) -> HashMap<String, Number> {
    let parts = roots
        .iter()
        .flat_map(|r| r.children())
        .filter(|c| c.is("styles") || c.is("automatic-styles"));
    let styles = parts
        .flat_map(|s| s.children())
        .filter(|c| c.tag_name().name().ends_with("-style"));
    styles
        .filter_map(|s| {
            let colour = s
                .kid("text-properties")
                .and_then(|p| colour(p.at("color")?))
                .map(|c| c.0);
            let map = |m: El| Some((m.at("condition")?.to_owned(), m.at("apply-style-name")?.to_owned()));
            let other = s.kids("map").filter_map(map).collect();
            Some((s.at("name")?.to_owned(), Number { colour, other }))
        })
        .collect()
}
/// Whether a number meets a condition such as `value()>=0`.
/// Whether a cell holds an error. Its plain type says text, and only the newer one tells.
fn errs(x: El) -> bool {
    x.attributes().any(|a| a.name() == "value-type" && a.value() == "error")
}
fn meets(ask: &str, v: f64) -> bool {
    let ask = ask.trim().trim_start_matches("value()");
    let n = ask.trim_start_matches(['<', '>', '=', '!']);
    let Ok(n) = n.trim().parse::<f64>() else { return false };
    match &ask[..ask.len() - ask.trim_start_matches(['<', '>', '=', '!']).len()] {
        ">=" => v >= n,
        ">" => v > n,
        "<=" => v <= n,
        "<" => v < n,
        "=" => v == n,
        "!=" => v != n,
        _ => false,
    }
}
/// Paper, margins, headers and footers.
fn page(roots: &[El], master: &str, s: &mut Sheet) {
    let all = || {
        roots
            .iter()
            .flat_map(|r| r.kids("master-styles"))
            .flat_map(|m| m.kids("master-page"))
    };
    let Some(m) = all().find(|m| m.at("name") == Some(master)).or_else(|| all().next()) else {
        return;
    };
    let mut layouts = roots
        .iter()
        .flat_map(|r| r.kids("automatic-styles"))
        .flat_map(|a| a.kids("page-layout"));
    let Some(l) = layouts.find(|l| l.at("name") == m.at("page-layout-name")) else {
        return;
    };
    let Some(p) = l.kid("page-layout-properties") else {
        return;
    };
    let long = |e: El, k: &str| e.at(k).and_then(points);
    let (w, h) = (long(p, "page-width"), long(p, "page-height"));
    if let (Some(w), Some(h)) = (w, h) {
        if (72.0..14_400.0).contains(&w) && (72.0..14_400.0).contains(&h) {
            s.paper = (w, h);
        }
    }
    let every = long(p, "margin").unwrap_or(56.7);
    s.margin =
        ["margin-top", "margin-right", "margin-bottom", "margin-left"].map(|k| long(p, k).unwrap_or(every).max(0.0));
    (s.header, s.footer) = (s.margin[0], s.margin[2]);
    for (i, k) in ["header", "footer"].into_iter().enumerate() {
        let shown = m.kid(k).filter(|e| e.at("display") != Some("false"));
        let Some(e) = shown else { continue };
        let own = l.kid(if i == 0 { "header-style" } else { "footer-style" });
        let own = own.and_then(|s| s.kid("header-footer-properties"));
        let tall = own.map_or(0.0, |o| {
            let gap = long(o, if i == 0 { "margin-bottom" } else { "margin-top" }).unwrap_or(0.0);
            // The height holds the distance to the cells too.
            long(o, "min-height")
                .or(long(o, "height"))
                .unwrap_or(0.0)
                .max(12.0 + gap)
        });
        s.margin[i * 2] += tall.clamp(0.0, s.paper.1 / 4.0);
        let text = heads(e);
        for h in &mut s.heads {
            h[i] = Some(text.clone());
        }
    }
    if s.paper.0 - s.margin[1] - s.margin[3] < 36.0 || s.paper.1 - s.margin[0] - s.margin[2] < 36.0 {
        s.margin = [s.paper.0.min(s.paper.1) / 10.0; 4];
    }
    let share = |k: &str| p.at(k).and_then(|v| v.trim_end_matches('%').parse::<f64>().ok());
    s.scale = share("scale-to").map_or(1.0, |v| (v / 100.0).clamp(0.1, 4.0));
    let count = |k: &str| p.whole(k).unwrap_or(0).clamp(0, 20_000) as usize;
    if let Some(n) = p.whole("scale-to-pages").filter(|n| *n > 0) {
        s.fit = Some((1, n.min(20_000) as usize));
    }
    if p.at("scale-to-X").is_some() || p.at("scale-to-Y").is_some() {
        s.fit = Some((count("scale-to-X"), count("scale-to-Y")));
    }
    s.grid = p.at("print").is_some_and(|v| v.split_whitespace().any(|v| v == "grid"));
    s.across_first = p.at("print-page-order") == Some("ltr");
    let centre = p.at("table-centering").unwrap_or("");
    s.centre = [
        matches!(centre, "horizontal" | "both"),
        matches!(centre, "vertical" | "both"),
    ];
}
/// A header in the codes that workbooks of the other kind use.
fn heads(e: El) -> String {
    fn words(e: El, out: &mut String) {
        for (i, c) in e.children().enumerate() {
            if c.is_text() {
                *out += &c.text().unwrap_or("").replace('&', "&&");
                continue;
            }
            match c.tag_name().name() {
                "page-number" => *out += "&P",
                "page-count" => *out += "&N",
                "sheet-name" => *out += "&A",
                "s" => *out += " ",
                "p" if i > 0 && !out.is_empty() => {
                    *out += "\n";
                    words(c, out);
                }
                _ => words(c, out),
            }
        }
    }
    let mut out = String::new();
    for (k, code) in [("region-left", "&L"), ("region-center", "&C"), ("region-right", "&R")] {
        if let Some(r) = e.kid(k) {
            out += code;
            words(r, &mut out);
        }
    }
    if out.is_empty() {
        out += "&C";
        words(e, &mut out);
    }
    out
}
fn edge(v: &str) -> Option<Edge> {
    let mut e = Edge {
        width: 0.75,
        colour: [0; 3],
        rule: Rule::Single,
        gap: 0.0,
    };
    for w in v.split_whitespace() {
        match w {
            "none" | "hidden" => return None,
            "double" | "double-thin" => e.rule = Rule::Double,
            "dotted" => e.rule = Rule::Dotted,
            w if w.contains("dash") => e.rule = Rule::Dashed,
            w => {
                if let Some(l) = length(w, 10.0, 10.0) {
                    e.width = l.clamp(0.1, 10.0);
                } else if let Some(c) = colour(w) {
                    e.colour = c.0;
                }
            }
        }
    }
    Some(e)
}
fn dress(base: &Look, l: &Words) -> Look {
    let mut k = base.clone();
    if let Some(v) = l.get("font-family") {
        k.family = v.trim_matches(['\'', '"', ' ']).into();
    }
    if let Some(v) = l.get("font-size").and_then(|v| points(v)) {
        k.size = v.clamp(1.0, 500.0);
    }
    if let Some(v) = l.get("font-weight") {
        k.bold = v == "bold" || v.parse().is_ok_and(|w: f64| w >= 600.0);
    }
    if let Some(v) = l.get("font-style") {
        k.italic = v != "normal";
    }
    if let Some(v) = l.get("color").and_then(|v| colour(v)) {
        k.colour = v.0;
    }
    if let Some(v) = l.get("-under") {
        k.under = if v == "none" { Rule::None } else { Rule::Single };
    }
    if let Some(v) = l.get("-through") {
        k.strike = if v == "none" { Rule::None } else { Rule::Single };
    }
    if l.get("-auto").is_some_and(|v| v == "true") {
        k.colour = [0; 3];
    }
    k
}
fn format(l: &Words) -> Format {
    let mut look = dress(&Look::default(), l);
    let back = l.get("background-color").and_then(|v| colour(v)).filter(|c| c.1 > 0.0);
    if l.get("-auto").is_none_or(|v| v == "true")
        && !l.contains_key("color")
        && back.is_some_and(|b| super::ink::dark(b.0))
    {
        look.colour = [255; 3];
    }
    let fixed = l.get("-text-align-source").is_none_or(|s| s == "fix");
    let side = match l.get("text-align").map(String::as_str).filter(|_| fixed) {
        Some("start" | "left") => Side::Is(Align::Start),
        Some("end" | "right") => Side::Is(Align::End),
        Some("center") => Side::Is(Align::Centre),
        Some("justify") => Side::Is(Align::Justify),
        _ => Side::Kind,
    };
    let edges = ["border-top", "border-right", "border-bottom", "border-left"].map(|k| l.get(k).and_then(|v| edge(v)));
    let angle = l
        .get("-rotation-angle")
        .and_then(|v| v.trim_end_matches("deg").parse::<f64>().ok())
        .unwrap_or(0.0);
    let angle = (angle.rem_euclid(360.0)) as i32;
    Format {
        look: Rc::new(look),
        side,
        valign: match l.get("vertical-align").map(String::as_str) {
            Some("top") => 0.0,
            Some("middle") => 0.5,
            _ => 1.0,
        },
        wrap: l.get("wrap-option").is_some_and(|v| v == "wrap"),
        shrink: l.get("-shrink-to-fit").is_some_and(|v| v == "true"),
        indent: if side == Side::Is(Align::Start) {
            l.get("margin-left")
                .and_then(|v| points(v))
                .unwrap_or(0.0)
                .clamp(0.0, 500.0)
        } else {
            0.0
        },
        turn: match angle {
            1..=90 => angle,
            270..=359 => angle - 360,
            _ => 0,
        },
        fill: back.map(|b| Fill::Flat(b.0, b.1)),
        edges,
        ..Default::default()
    }
}
/// Rows and columns of an area such as `$Sheet.$A$1:$Sheet.$C$5`.
fn area(v: &str) -> Option<[usize; 4]> {
    let one = |t: &str| {
        let t = t.rsplit('.').next()?.replace('$', "");
        super::xlsx::cell_at(&t)
    };
    let (a, b) = v.split_once(':').unwrap_or((v, v));
    let (a, b) = (one(a)?, one(b)?);
    Some([a.0.min(b.0), a.1.min(b.1), a.0.max(b.0), a.1.max(b.1)])
}

impl Reader<'_, '_> {
    fn format(&mut self, name: Option<&str>) -> Rc<Format> {
        let n = name.unwrap_or("Default");
        if let Some(f) = self.formats.get(n) {
            return f.clone();
        }
        let f = Rc::new(format(&self.styles.whole("table-cell", Some(n))));
        self.formats.insert(n.to_owned(), f.clone());
        f
    }
    fn sheet(&mut self, t: El, name: String) -> Result<Sheet> {
        let base = self.format(None);
        let mut s = Sheet {
            name,
            look: base.look.clone(),
            width: 64.0,
            height: 12.8,
            rtl: self
                .styles
                .whole("table", t.at("style-name"))
                .get("direction")
                .is_some_and(|d| d == "rtl"),
            ..Default::default()
        };
        let mut usual: Vec<(usize, Option<String>)> = vec![];
        let own = |e: El| e.ancestors().skip(1).find(|a| a.is("table")) == Some(t);
        let mut c = 0;
        for e in t.descendants().filter(|e| e.is("table-column") && own(*e)) {
            let n = e.whole("number-columns-repeated").unwrap_or(1).clamp(1, 16_384) as usize;
            let l = self.styles.whole("table-column", e.at("style-name"));
            let w = l.get("-column-width").and_then(|w| points(w)).unwrap_or(64.0);
            let gone = matches!(e.at("visibility"), Some("collapse" | "filter"));
            let end = (c + n).min(16_384);
            // The endless rest of the sheet needs no list.
            if gone || c < 2_000 {
                for k in c..end.min(c + 2_000) {
                    s.cols.insert(k, if gone { 0.0 } else { w.clamp(0.0, 2_000.0) });
                }
            }
            if l.get("break-before").is_some_and(|b| b == "page") && c > 0 {
                s.col_breaks.push(c);
            }
            if e.parent().is_some_and(|p| p.is("table-header-columns")) {
                s.title_cols = Some((s.title_cols.map_or(c, |t| t.0), end - 1));
            }
            usual.push((end, e.at("default-cell-style-name").map(str::to_owned)));
            c = end;
        }
        let mut r = 0;
        for e in t.descendants().filter(|e| e.is("table-row") && own(*e)) {
            let n = e.whole("number-rows-repeated").unwrap_or(1).clamp(1, 1_048_576) as usize;
            let l = self.styles.whole("table-row", e.at("style-name"));
            let tall = l.get("-row-height").and_then(|h| points(h));
            let gone = matches!(e.at("visibility"), Some("collapse" | "filter"));
            if gone || tall.is_some() {
                let h = if gone {
                    0.0
                } else {
                    tall.unwrap_or(12.8).clamp(0.0, 2_000.0)
                };
                for k in r..r + n.min(if gone { 1_048_576 } else { 5_000 }) {
                    s.rows.insert(k, h);
                }
            }
            if l.get("break-before").is_some_and(|b| b == "page") && r > 0 {
                s.row_breaks.push(r);
            }
            if e.parent().is_some_and(|p| p.is("table-header-rows")) {
                s.title_rows = Some((s.title_rows.map_or(r, |t| t.0), r + n - 1));
            }
            self.row(e, r, n, &usual, &mut s)?;
            r += n;
            if r > 1_048_576 {
                break;
            }
        }
        for o in t.kids("shapes").flat_map(|s| s.children()).filter(|c| c.is_element()) {
            self.object(o, 0.0, 0.0, &mut s);
        }
        s.areas = t
            .at("print-ranges")
            .unwrap_or("")
            .split(' ')
            .filter_map(area)
            .take(200)
            .collect();
        Ok(s)
    }
    fn row(&mut self, e: El, r: usize, times: usize, usual: &[(usize, Option<String>)], s: &mut Sheet) -> Result<()> {
        let mut c = 0;
        for x in e
            .children()
            .filter(|x| x.is("table-cell") || x.is("covered-table-cell"))
        {
            let n = x.whole("number-columns-repeated").unwrap_or(1).clamp(1, 16_384) as usize;
            if c + n > 16_384 {
                break;
            }
            let down = x.whole("number-rows-spanned").unwrap_or(1).clamp(1, 100_000) as usize;
            let across = x.whole("number-columns-spanned").unwrap_or(1).clamp(1, 16_384) as usize;
            if (down > 1 || across > 1) && s.merged.len() < 100_000 {
                s.merged.push([r, c, r + down - 1, c + across - 1]);
            }
            let style = x.at("style-name").map(str::to_owned);
            let style = style.or_else(|| usual.iter().find(|u| c < u.0).and_then(|u| u.1.clone()));
            let f = self.format(style.as_deref());
            let mut text: Vec<(String, Rc<Look>)> = vec![];
            let mut link = None;
            if x.is("table-cell") {
                for (i, p) in x.kids("p").enumerate() {
                    if i > 0 {
                        text.push(("\n".into(), f.look.clone()));
                    }
                    self.words(p, &f.look, &mut text, &mut link, 0);
                }
                // A formula that gives no words says so by the kind of its value.
                if x.at("formula").is_some() && text.is_empty() && x.at("value-type") != Some("string") {
                    for k in 0..n.min(30) {
                        self.ink.unworked(&s.name, cell_name(r, c + k));
                    }
                }
            }
            for o in x.children().filter(|o| o.is_element() && !o.is("p")) {
                match o.tag_name().name() {
                    "annotation" => self.ink.miss("comments"),
                    "frame" | "custom-shape" | "g" | "rect" | "line" | "ellipse" | "control" => {
                        let (x, y) = (s.left(c), s.top(r));
                        self.object(o, x, y, s);
                    }
                    _ => {}
                }
            }
            let data = self.styles.whole("table-cell", style.as_deref()).get("-data").cloned();
            let data = data.and_then(|d| self.numbers.get(&d));
            let usual_number =
                data.is_none_or(|d| d.other.is_empty() && d.colour.is_none()) && x.at("value-type") == Some("float");
            // Counts can be larger than any measure on a page.
            let stored = x.at("value").and_then(|v| v.trim().parse::<f64>().ok());
            let stored = stored.filter(|v| v.is_finite());
            if let (Some(d), Some(v)) = (data, stored) {
                let other = d
                    .other
                    .iter()
                    .find(|m| meets(&m.0, v))
                    .and_then(|m| self.numbers.get(&m.1));
                if let Some(c) = other.unwrap_or(d).colour {
                    for t in &mut text {
                        t.1 = Rc::new(Look {
                            colour: c,
                            ..(*t.1).clone()
                        });
                    }
                }
            }
            let shown = f.fill.is_some() || f.edges.iter().any(Option::is_some);
            // A number without a format may be shortened; one that shows its digits differently may not.
            let plain = text.len() == 1
                && text[0]
                    .0
                    .bytes()
                    .all(|b| b.is_ascii_digit() || matches!(b, b'.' | b'-' | b'E' | b'+'));
            let value = match x.at("value-type") {
                _ if text.is_empty() => Value::None,
                Some("float" | "percentage" | "currency" | "date" | "time") => {
                    Value::Number(stored.unwrap_or(0.0), stored.is_some() && usual_number && plain)
                }
                // An error stands where the number would have stood.
                _ if errs(x) => Value::Number(0.0, false),
                Some("boolean") => Value::Other,
                _ => Value::Text,
            };
            // Cells that only repeat a look to the edge of the sheet are not all of them there.
            let (most_r, most_c) = if text.is_empty() { (1_000, 256) } else { (times, n) };
            let endless = text.is_empty() && (times > 1_000 || n > 1_000);
            if !text.is_empty() || shown && !endless {
                self.cells += times.min(most_r) * n.min(most_c);
                if self.cells > MOST_CELLS {
                    return Err(FfError::invalid("the workbook has more cells than fit in one document"));
                }
                for i in 0..times.min(most_r) {
                    for k in 0..n.min(most_c) {
                        let cell = Cell {
                            format: f.clone(),
                            text: text.clone(),
                            value: value.clone(),
                            link: link.clone(),
                            ..Default::default()
                        };
                        s.cells.insert((r + i, c + k), cell);
                    }
                }
            }
            c += n;
        }
        Ok(())
    }
    fn words(
        &mut self,
        e: El,
        look: &Rc<Look>,
        out: &mut Vec<(String, Rc<Look>)>,
        link: &mut Option<Rc<Target>>,
        deep: usize,
    ) {
        for c in e.children() {
            if let Some(t) = c.text().filter(|_| c.is_text()) {
                out.push((t.to_owned(), look.clone()));
                continue;
            }
            match c.tag_name().name() {
                "s" => out.push((
                    " ".repeat(c.whole("c").unwrap_or(1).clamp(1, 1000) as usize),
                    look.clone(),
                )),
                "tab" => out.push((" ".into(), look.clone())),
                "line-break" => out.push(("\n".into(), look.clone())),
                "span" if deep < 50 => {
                    let own = Rc::new(dress(look, &self.styles.whole("text", c.at("style-name"))));
                    self.words(c, &own, out, link, deep + 1);
                }
                "a" if deep < 50 => {
                    if let Some(h) = c.at("href").filter(|h| !h.starts_with('#')) {
                        *link = Some(Rc::new(Target::Web(h.to_owned())));
                    }
                    let own = Rc::new(Look {
                        under: Rule::Single,
                        colour: [0, 0, 128],
                        ..(**look).clone()
                    });
                    self.words(c, &own, out, link, deep + 1);
                }
                _ if c.is_element() && deep < 50 => self.words(c, look, out, link, deep + 1),
                _ => {}
            }
        }
    }
    fn object(&mut self, o: El, x: f64, y: f64, s: &mut Sheet) {
        let long = |k: &str| o.at(k).and_then(points).unwrap_or(0.0);
        let (l, t, w, h) = (x + long("x"), y + long("y"), long("width"), long("height"));
        if !o.is("frame") {
            self.ink.miss("drawings");
            return;
        }
        if o.kid("object").is_some() || o.kid("object-ole").is_some() {
            self.ink.miss("charts, equations and embedded objects");
        }
        for i in o.kids("image") {
            let Some(part) = i.at("href").map(|h| h.trim_start_matches("./").to_owned()) else {
                continue;
            };
            // Stand-ins for charts are drawings in a format of their own.
            if part.starts_with("ObjectReplacements") {
                continue;
            }
            let pack = &mut self.pack;
            if let Some(shot) = self.ink.picture(&part, || pack.bytes(&part)) {
                let op = Op::Picture {
                    shot,
                    area: [0.0, 0.0, w, h],
                    crop: [0.0; 4],
                    alpha: 1.0,
                };
                s.drawings.push(([l, t, l + w, t + h], vec![op]));
            }
            return;
        }
        if o.kid("text-box").is_some() {
            self.ink.miss("drawings");
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn areas_and_borders_are_read() {
        assert_eq!(area("$Sheet1.$B$2:$Sheet1.$D$10"), Some([1, 1, 9, 3]));
        assert_eq!(area("'My Sheet'.A1"), Some([0, 0, 0, 0]));
        assert_eq!(area("x"), None);
        let e = edge("0.74pt solid #ff0000").unwrap();
        assert_eq!((e.colour, e.rule), ([255, 0, 0], Rule::Single));
        assert!(edge("none").is_none());
    }
}
