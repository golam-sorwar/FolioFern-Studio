//! Rich Text Format. The text is written as HTML with the looks in style attributes and laid out as such.
use super::{
    flow::{Block, Section, Start, Story},
    html,
    ink::Ink,
};
use crate::text::{base64, esc};
use ff_core::{FfError, Result};
use std::{
    collections::{BTreeSet, HashMap},
    fmt::Write,
    rc::Rc,
};

#[derive(Debug, Clone, PartialEq)]
struct Chars {
    font: i32,
    size: f64,
    bold: bool,
    italic: bool,
    under: Option<&'static str>,
    strike: bool,
    caps: Option<&'static str>,
    colour: usize,
    back: usize,
    rise: i8,
    hidden: bool,
}
impl Default for Chars {
    fn default() -> Self {
        Self {
            font: 0,
            size: 12.0,
            bold: false,
            italic: false,
            under: None,
            strike: false,
            caps: None,
            colour: 0,
            back: 0,
            rise: 0,
            hidden: false,
        }
    }
}
#[derive(Debug, Clone, Default)]
struct Lines {
    align: Option<&'static str>,
    left: f64,
    right: f64,
    first: f64,
    before: f64,
    after: f64,
    /// Twips, and whether they are a multiple of the usual line.
    line: (f64, bool),
    tabs: Vec<(f64, &'static str, char)>,
    stop: &'static str,
    leader: char,
    keep: bool,
    whole: bool,
    page: bool,
    rtl: bool,
    back: usize,
    /// Lines around it: which sides, how thick, which colour.
    edges: [Option<(f64, usize, &'static str)>; 4],
    like: Option<i32>,
    level: Option<i32>,
    table: bool,
    deep: i32,
}
#[derive(Clone, Copy, PartialEq)]
enum To {
    Text,
    Skip,
    Fonts,
    Colours,
    Picture,
    Field,
    Sign,
    Mark,
}
#[derive(Clone)]
struct State {
    c: Chars,
    p: Lines,
    to: To,
    /// How many letters stand for one that is given by its number.
    stand: usize,
}
#[derive(Debug, Clone, Default)]
struct Cell {
    right: f64,
    edges: [Option<(f64, usize, &'static str)>; 4],
    back: usize,
    valign: &'static str,
    turn: i32,
    pad: [Option<f64>; 2],
    /// Joined with the one on its left, or with the one above; the first of these begins it.
    across: (bool, bool),
    down: (bool, bool),
}
#[derive(Debug, Clone, Default)]
struct RowLook {
    left: f64,
    gap: f64,
    pad: [Option<f64>; 2],
    height: f64,
    head: bool,
    align: &'static str,
    cells: Vec<Cell>,
}
#[derive(Default)]
struct Picture {
    data: Vec<u8>,
    hex: Option<u8>,
    w: f64,
    h: f64,
    known: bool,
    scale: (f64, f64),
}
#[derive(Clone)]
struct Paper {
    w: f64,
    h: f64,
    /// Top, right, bottom, left.
    m: [f64; 4],
    head: f64,
    foot: f64,
    columns: usize,
    gap: f64,
    first: bool,
    same: bool,
    divided: bool,
}
/// Text that is collected for one place: the page, a header or a note.
#[derive(Default)]
struct Flow {
    out: String,
    line: String,
    /// The look of the text that was added last.
    look: Option<Chars>,
    sign: String,
    /// Finished cells of the row that is being read.
    cells: Vec<String>,
    cell: String,
    rows: Vec<(RowLook, Vec<String>)>,
}
struct Reader<'a> {
    b: &'a [u8],
    at: usize,
    ink: &'a mut Ink,
    st: State,
    stack: Vec<State>,
    fonts: HashMap<i32, (String, u16)>,
    font: i32,
    colours: Vec<Option<[u8; 3]>>,
    colour: [i32; 3],
    page: u16,
    flow: Flow,
    row: RowLook,
    cell: Cell,
    edge: Edge,
    picture: Picture,
    field: String,
    /// Fields that are open: the group they began in, and what closes them.
    fields: Vec<(usize, &'static str, bool)>,
    mark: String,
    notes: Vec<String>,
    heads: [Option<String>; 6],
    sections: Vec<(Paper, [Option<String>; 6], String)>,
    paper: Paper,
    mirrored: bool,
    high: Option<u16>,
    tab: f64,
    text: usize,
    pass: usize,
    used: BTreeSet<i32>,
}
#[derive(Clone, Copy, PartialEq)]
enum Edge {
    None,
    /// All four sides of a paragraph.
    Box,
    Para(usize),
    Cell(usize),
}
const HEADS: [&str; 6] = ["header", "headerf", "headerl", "footer", "footerf", "footerl"];

pub fn read(b: &[u8], ink: &mut Ink) -> Result<Story> {
    if !b.starts_with(b"{\\rtf") {
        return Err(FfError::damaged("the document does not begin as RTF does"));
    }
    let mut r = Reader {
        b,
        at: 0,
        ink,
        st: State {
            c: Chars::default(),
            p: Lines::default(),
            to: To::Text,
            stand: 1,
        },
        stack: vec![],
        fonts: HashMap::new(),
        font: 0,
        colours: vec![],
        colour: [-1; 3],
        page: 1252,
        flow: Flow::default(),
        row: RowLook::default(),
        cell: Cell::default(),
        edge: Edge::None,
        picture: Picture::default(),
        field: String::new(),
        fields: vec![],
        mark: String::new(),
        notes: vec![],
        heads: Default::default(),
        sections: vec![],
        paper: Paper {
            w: 612.0,
            h: 792.0,
            m: [72.0, 90.0, 72.0, 90.0],
            head: 36.0,
            foot: 36.0,
            columns: 1,
            gap: 36.0,
            first: false,
            same: false,
            divided: false,
        },
        mirrored: false,
        high: None,
        tab: 36.0,
        text: 0,
        pass: 0,
        used: BTreeSet::new(),
    };
    r.all()?;
    r.section();
    let fonts = r
        .used
        .iter()
        .filter_map(|f| r.fonts.get(f))
        .map(|f| f.0.trim().to_owned());
    let missing = crate::office::missing(fonts.filter(|f| !f.is_empty()).collect());
    if !missing.is_empty() {
        r.ink.warn("fonts-missing", missing.join(", "));
    }
    let mut story = Story {
        mirrored: r.mirrored,
        ..Default::default()
    };
    let (sections, notes) = (std::mem::take(&mut r.sections), std::mem::take(&mut r.notes));
    let mut last: [Option<Rc<Vec<Block>>>; 6] = Default::default();
    for (p, heads, text) in sections {
        let mut m = p.m.map(|m| m.max(0.0));
        let (mut w, mut h) = (p.w, p.h);
        if !(72.0..14_400.0).contains(&w) || !(72.0..14_400.0).contains(&h) {
            (w, h) = (612.0, 792.0);
        }
        if w - m[1] - m[3] < 36.0 || h - m[0] - m[2] < 36.0 {
            m = [w.min(h) / 10.0; 4];
        }
        let room = w - m[1] - m[3];
        for (have, t) in last.iter_mut().zip(heads) {
            // A section without its own header keeps the one before.
            if let Some(t) = t {
                *have = Some(Rc::new(html::blocks(&t, room, h / 2.0, r.ink)?));
            }
        }
        let n = p.columns.clamp(1, 12);
        let gap = p.gap.clamp(0.0, room / n as f64 / 2.0);
        let one = (room - gap * (n - 1) as f64) / n as f64;
        let l = &last;
        story.sections.push(Section {
            start: if p.same { Start::Same } else { Start::Page },
            w,
            h,
            margin: m,
            header: p.head.clamp(0.0, h / 3.0),
            footer: p.foot.clamp(0.0, h / 3.0),
            headers: [l[0].clone(), l[1].clone(), l[2].clone().or(l[0].clone())],
            footers: [l[3].clone(), l[4].clone(), l[5].clone().or(l[3].clone())],
            first: p.first,
            divided: p.divided,
            columns: if n > 1 {
                (0..n).map(|i| (one, if i + 1 < n { gap } else { 0.0 })).collect()
            } else {
                vec![]
            },
            blocks: html::blocks(&text, one, h - m[0] - m[2], r.ink)?,
            ..Default::default()
        });
    }
    for n in notes {
        story.notes.push(html::blocks(&n, 480.0, 400.0, r.ink)?);
    }
    Ok(story)
}

impl Reader<'_> {
    fn all(&mut self) -> Result<()> {
        while let Some(c) = self.b.get(self.at).copied() {
            self.at += 1;
            match c {
                b'{' => {
                    if self.stack.len() > 2_000 {
                        return Err(FfError::damaged("the document is nested too deeply"));
                    }
                    self.stack.push(self.st.clone());
                }
                b'}' => {
                    let was = self.st.to;
                    let depth = self.stack.len();
                    let Some(s) = self.stack.pop() else { return Ok(()) };
                    self.close(was, s.to, depth);
                    self.st = s;
                    if self.stack.is_empty() {
                        return Ok(());
                    }
                }
                b'\\' => self.control()?,
                b'\r' | b'\n' => {}
                c => self.byte(c),
            }
            if self.text > 400 << 20 {
                return Err(FfError::invalid("the document is too large"));
            }
        }
        Ok(())
    }
    fn close(&mut self, was: To, now: To, depth: usize) {
        if was == To::Picture && now != To::Picture {
            self.picture();
        }
        if was == To::Field && now != To::Field {
            let f = std::mem::take(&mut self.field);
            self.begin(&f, depth);
        }
        if was == To::Mark && now != To::Mark {
            let m = std::mem::take(&mut self.mark);
            self.raw(&format!("<span id=\"{}\"></span>", esc(m.trim())));
        }
        self.pass = 0;
        while let Some((_, end, _)) = self.fields.last().copied().filter(|f| f.0 >= depth) {
            self.raw(end);
            self.fields.pop();
        }
    }
    /// A field begins; what follows until the end of its group is its last result.
    fn begin(&mut self, f: &str, depth: usize) {
        let mut words = f.split_whitespace();
        let kind = words.next().unwrap_or("").to_ascii_uppercase();
        let quoted = f.split('"').nth(1).map(str::to_owned);
        let plain = words.next().unwrap_or("").to_owned();
        let to = quoted.unwrap_or(plain);
        let (open, end, hides) = match kind.as_str() {
            "HYPERLINK" if to == "\\l" || f.contains("\\l ") => (
                format!("<x-a href=\"#{}\">", esc(f.rsplit('"').nth(1).unwrap_or(""))),
                "</x-a>",
                false,
            ),
            "HYPERLINK" => (format!("<x-a href=\"{}\">", esc(&to)), "</x-a>", false),
            "PAGE" => (self.dressed("<x-page>"), "", true),
            "NUMPAGES" => (self.dressed("<x-pages>"), "", true),
            "PAGEREF" => (self.dressed(&format!("<x-ref to=\"{}\" was=\"\">", esc(&to))), "", true),
            _ => return,
        };
        self.raw(&open);
        // The group outside of the one with the instruction holds the result too.
        self.fields.push((depth.saturating_sub(1), end, hides));
    }
    fn byte(&mut self, c: u8) {
        if self.pass > 0 {
            // What stands for a letter that was given by its number.
            self.pass -= 1;
            return;
        }
        match self.st.to {
            To::Skip => {}
            To::Picture => {
                let Some(d) = (c as char).to_digit(16).map(|d| d as u8) else {
                    return;
                };
                match self.picture.hex.take() {
                    Some(h) => self.picture.data.push(h << 4 | d),
                    None => self.picture.hex = Some(d),
                }
            }
            To::Colours => {
                if c == b';' {
                    let v = self.colour;
                    self.colours
                        .push(v.iter().all(|c| *c >= 0).then(|| v.map(|c| c.clamp(0, 255) as u8)));
                    self.colour = [-1; 3];
                }
            }
            To::Fonts => {
                if c != b';' {
                    let ch = letter(c, self.page);
                    let f = self.fonts.entry(self.font).or_default();
                    if f.0.len() < 200 {
                        f.0.push(ch);
                    }
                }
            }
            _ => {
                let page = self.fonts.get(&self.st.c.font).map_or(0, |f| f.1);
                let page = if page == 0 { self.page } else { page };
                if c >= 0x80 && matches!(page, 932 | 936 | 949 | 950) {
                    self.ink.miss("letters in an old East Asian encoding");
                }
                if page == 2 {
                    let name = &self.fonts.get(&self.st.c.font).map(|f| f.0.clone()).unwrap_or_default();
                    let t = super::symbols::plain(name, &char::from(c).to_string());
                    t.chars().for_each(|c| self.put(c));
                } else {
                    self.put(letter(c, page));
                }
            }
        }
    }
    fn put(&mut self, c: char) {
        match self.st.to {
            To::Field => {
                if self.field.len() < 4_000 {
                    self.field.push(c);
                }
            }
            To::Mark => self.mark.push(c),
            To::Sign => {
                let name = self.fonts.get(&self.st.c.font).map_or("", |f| f.0.as_str());
                let t = super::symbols::sign(name, &c.to_string());
                self.flow.sign.push_str(&t);
            }
            To::Text => {
                if self.st.c.hidden || self.fields.iter().any(|f| f.2) {
                    return;
                }
                let t = match c {
                    '<' => "&lt;".into(),
                    '&' => "&amp;".into(),
                    '>' => "&gt;".into(),
                    c => c.to_string(),
                };
                self.piece(&t);
            }
            _ => {}
        }
    }
    /// Adds text with the present look.
    fn piece(&mut self, t: &str) {
        if self.flow.look.as_ref() != Some(&self.st.c) {
            let open = self.dressed("");
            self.raw(open.trim_end_matches("</span>"));
            self.flow.look = Some(self.st.c.clone());
            self.used.insert(self.st.c.font);
        }
        self.text += t.len();
        self.flow.line.push_str(t);
    }
    /// Adds something that is not text.
    fn raw(&mut self, t: &str) {
        if self.flow.look.take().is_some() {
            self.flow.line.push_str("</span>");
        }
        self.text += t.len();
        self.flow.line.push_str(t);
    }
    fn dressed(&self, t: &str) -> String {
        let c = &self.st.c;
        let mut s = format!(
            "font-size:{}pt;",
            c.size.clamp(0.5, 800.0) * if c.rise != 0 { 0.6 } else { 1.0 }
        );
        if let Some(f) = self.fonts.get(&c.font) {
            let _ = write!(s, "font-family:'{}';", f.0.replace(['\'', '"', ';', '<', '&', ','], ""));
        }
        for (on, v) in [
            (c.bold, "font-weight:bold;"),
            (c.italic, "font-style:italic;"),
            (c.strike, "text-decoration:line-through;"),
            (c.rise > 0, "vertical-align:super;"),
            (c.rise < 0, "vertical-align:sub;"),
        ] {
            if on {
                s += v;
            }
        }
        s += c.under.unwrap_or("");
        s += c.caps.unwrap_or("");
        match self.shade(c.colour) {
            Some(v) => {
                let _ = write!(s, "color:{v};");
            }
            None => s += "-auto:true;",
        }
        if let Some(v) = self.shade(c.back) {
            let _ = write!(s, "background-color:{v};");
        }
        format!("<span style=\"{s}\">{t}</span>")
    }
    fn shade(&self, i: usize) -> Option<String> {
        let c = (*self.colours.get(i)?)?;
        Some(format!("#{:02x}{:02x}{:02x}", c[0], c[1], c[2]))
    }
    fn lines(&self, e: &[Option<(f64, usize, &'static str)>; 4], out: &mut String) {
        for (e, side) in e.iter().zip(["top", "right", "bottom", "left"]) {
            if let Some((w, c, rule)) = e {
                let c = self.shade(*c).unwrap_or("#000".into());
                let _ = write!(out, "border-{side}:{w}pt {rule} {c};");
            }
        }
    }
    /// Ends a paragraph and returns it.
    fn para(&mut self) -> String {
        let ends: String = self.fields.iter().rev().map(|f| f.1).collect();
        self.raw(&ends);
        // Links that go on are not opened again.
        self.fields.iter_mut().for_each(|f| f.1 = "");
        let p = &self.st.p;
        let mut s = String::from("white-space:pre-wrap;");
        let _ = write!(
            s,
            "margin:{}pt {}pt {}pt {}pt;text-indent:{}pt;font-size:{}pt;-tab:{}pt;",
            p.before.max(0.0),
            p.right,
            p.after.max(0.0),
            p.left,
            p.first,
            self.st.c.size.clamp(0.5, 800.0),
            self.tab
        );
        if let Some(f) = self.fonts.get(&self.st.c.font) {
            let _ = write!(s, "font-family:'{}';", f.0.replace(['\'', '"', ';', '<', '&', ','], ""));
        }
        if p.rtl {
            s += "direction:rtl;";
        }
        if let Some(a) = p.align {
            let _ = write!(s, "text-align:{a};");
        }
        match p.line {
            (0.0, _) => {}
            (l, true) => {
                let _ = write!(s, "-times:{};", l.abs() / 240.0);
            }
            (l, false) => {
                let _ = write!(s, "line-height:{}pt;", l.abs() / 20.0);
            }
        }
        if !p.tabs.is_empty() {
            let one = |t: &(f64, &str, char)| {
                let l = if t.2 == ' ' { String::new() } else { t.2.to_string() };
                format!("{}pt|{}|{l}", t.0, t.1)
            };
            let _ = write!(s, "-tabs:{};", p.tabs.iter().map(one).collect::<Vec<_>>().join(","));
        }
        for (on, v) in [
            (p.keep, "break-after:avoid;"),
            (p.whole, "break-inside:avoid;"),
            (p.page, "break-before:page;"),
        ] {
            if on {
                s += v;
            }
        }
        if let Some(l) = p.like {
            let _ = write!(s, "-like:s{l};");
        }
        if let Some(v) = self.shade(p.back) {
            let _ = write!(s, "background-color:{v};");
        }
        self.lines(&p.edges, &mut s);
        let mut more = String::new();
        if let Some(l) = p.level.filter(|l| (0..6).contains(l)) {
            let _ = write!(more, " level={}", l + 1);
        }
        let sign = std::mem::take(&mut self.flow.sign);
        if !sign.trim().is_empty() {
            let _ = write!(more, " mark=\"{}\"", esc(sign.trim()));
        }
        let mut t = std::mem::take(&mut self.flow.line);
        if t.is_empty() {
            t = "<br>".into();
        }
        format!("<x-p style=\"{s}\"{more}>{t}</x-p>")
    }
    fn par(&mut self) {
        let inside = self.st.p.table;
        let p = self.para();
        if inside {
            self.flow.cell.push_str(&p);
        } else {
            self.rows();
            self.flow.out.push_str(&p);
        }
    }
    /// Writes the rows that belong together as one table.
    fn rows(&mut self) {
        let rows = std::mem::take(&mut self.flow.rows);
        let Some((first, _)) = rows.first() else { return };
        let mut stops: Vec<i64> = vec![];
        for (r, _) in &rows {
            stops.push((r.left * 20.0) as i64);
            stops.extend(r.cells.iter().map(|c| (c.right * 20.0) as i64));
        }
        stops.sort_unstable();
        // Edges a hair apart are the same.
        stops.dedup_by(|a, b| *a - *b < 15);
        let place = |v: f64| {
            let v = (v * 20.0) as i64;
            stops.iter().rposition(|s| *s <= v).unwrap_or(0)
        };
        let wide = (stops[stops.len() - 1] - stops[0]) as f64 / 20.0;
        let mut t = format!("<table style=\"border-collapse:collapse;width:{wide}pt;");
        match first.align {
            "" => {
                let _ = write!(t, "margin-left:{}pt;", first.left);
            }
            a => t += a,
        }
        t += "\">";
        for w in stops.windows(2).take(900) {
            let _ = write!(t, "<col style=\"width:{}pt\">", (w[1] - w[0]) as f64 / 20.0);
        }
        for (i, (r, cells)) in rows.iter().enumerate() {
            t += if r.head { "<thead>" } else { "<tbody>" };
            let _ = write!(t, "<tr style=\"height:{}pt\">", r.height.abs());
            let mut at = place(r.left);
            for (k, c) in r.cells.iter().enumerate() {
                let mut end = place(c.right).max(at + 1);
                if c.across.1 || c.down.1 {
                    if !c.across.1 {
                        at = end;
                    }
                    continue;
                }
                if c.across.0 {
                    for n in r.cells[k + 1..].iter().take_while(|n| n.across.1) {
                        end = end.max(place(n.right));
                    }
                }
                let mut down = 1;
                if c.down.0 {
                    let goes = |(r, _): &&(RowLook, Vec<String>)| {
                        r.cells.iter().any(|n| n.down.1 && place(n.right) == place(c.right))
                    };
                    down += rows[i + 1..].iter().take_while(goes).count();
                }
                let pad = |i: usize| c.pad[i].or(r.pad[i]).unwrap_or(r.gap);
                let mut s = format!(
                    "padding:0 {}pt 0 {}pt;vertical-align:{};",
                    pad(1),
                    pad(0),
                    c.valign_or()
                );
                if c.turn != 0 {
                    let _ = write!(s, "-turn:{};", c.turn);
                }
                self.lines(&c.edges, &mut s);
                if let Some(v) = self.shade(c.back) {
                    let _ = write!(s, "background-color:{v};");
                }
                let text = cells.get(k).map_or("", String::as_str);
                let _ = write!(t, "<td colspan={} rowspan={down} style=\"{s}\">{text}</td>", end - at);
                at = end;
            }
            t += if r.head { "</tr></thead>" } else { "</tr></tbody>" };
        }
        t += "</table>";
        self.flow.out.push_str(&t);
    }
    fn section(&mut self) {
        if !self.flow.line.is_empty() {
            self.par();
        }
        self.rows();
        let text = std::mem::take(&mut self.flow.out);
        self.sections
            .push((self.paper.clone(), std::mem::take(&mut self.heads), text));
    }
    fn picture(&mut self) {
        let p = std::mem::take(&mut self.picture);
        if !p.known {
            self.ink.miss("Windows drawings (EMF or WMF)");
            return;
        }
        let scale = |v: f64| if v > 0.0 { v / 100.0 } else { 1.0 };
        let mut s = String::new();
        if p.w > 0.0 && p.h > 0.0 {
            let _ = write!(
                s,
                "width:{}pt;height:{}pt",
                p.w * scale(p.scale.0),
                p.h * scale(p.scale.1)
            );
        }
        self.text += p.data.len() * 2;
        let img = format!("<img src=\"data:image/png;base64,{}\" style=\"{s}\">", base64(&p.data));
        self.raw(&img);
    }
    /// Reads a group into a place of its own.
    fn apart(&mut self) -> Result<String> {
        let depth = self.stack.len();
        let kept = std::mem::take(&mut self.flow);
        let (fields, state) = (std::mem::take(&mut self.fields), self.st.clone());
        self.st.p = Lines::default();
        // The group is read by a loop of its own that ends with it.
        while self.stack.len() >= depth {
            let Some(c) = self.b.get(self.at).copied() else { break };
            if c == b'}' && self.stack.len() == depth {
                break;
            }
            self.at += 1;
            match c {
                b'{' => {
                    if self.stack.len() > 2_000 {
                        return Err(FfError::damaged("the document is nested too deeply"));
                    }
                    self.stack.push(self.st.clone());
                }
                b'}' => {
                    let was = self.st.to;
                    let d = self.stack.len();
                    let Some(s) = self.stack.pop() else { break };
                    self.close(was, s.to, d);
                    self.st = s;
                }
                b'\\' => self.control()?,
                b'\r' | b'\n' => {}
                c => self.byte(c),
            }
        }
        if !self.flow.line.is_empty() {
            self.par();
        }
        self.rows();
        let mut f = std::mem::replace(&mut self.flow, kept);
        (self.fields, self.st) = (fields, state);
        self.st.to = To::Skip;
        let rest = std::mem::take(&mut f.cell);
        f.out.push_str(&rest);
        Ok(f.out)
    }
    fn control(&mut self) -> Result<()> {
        let Some(c) = self.b.get(self.at).copied() else {
            return Ok(());
        };
        self.at += 1;
        if !c.is_ascii_alphabetic() {
            match c {
                b'\'' => {
                    let h = self
                        .b
                        .get(self.at..self.at + 2)
                        .and_then(|h| std::str::from_utf8(h).ok());
                    let v = h.and_then(|h| u8::from_str_radix(h, 16).ok());
                    self.at = (self.at + 2).min(self.b.len());
                    if let Some(v) = v {
                        self.byte(v);
                    }
                }
                b'~' => self.put('\u{A0}'),
                b'_' => self.put('\u{2011}'),
                b'-' => self.put('\u{AD}'),
                b'\\' | b'{' | b'}' => self.byte(c),
                b'*' => {
                    // A group that may be passed over; the few that matter are read all the same.
                    let rest = &self.b[self.at..];
                    let rest = &rest[rest.iter().take_while(|c| c.is_ascii_whitespace()).count()..];
                    let known = [&b"\\shppict"[..], b"\\fldinst", b"\\bkmkstart", b"\\pn", b"\\footnote"];
                    if !known.iter().any(|k| rest.starts_with(k)) {
                        self.st.to = To::Skip;
                        for (k, what) in [
                            (&b"\\annotation"[..], "comments"),
                            (b"\\objdata", "embedded objects"),
                            (b"\\shpinst", "drawings and text boxes"),
                        ] {
                            if rest.starts_with(k) {
                                self.ink.miss(what);
                            }
                        }
                    }
                }
                b'\r' | b'\n' if self.st.to == To::Text => self.par(),
                _ => {}
            }
            return Ok(());
        }
        let from = self.at - 1;
        while self.b.get(self.at).is_some_and(u8::is_ascii_alphabetic) && self.at - from < 40 {
            self.at += 1;
        }
        let word = std::str::from_utf8(&self.b[from..self.at]).unwrap_or("");
        let start = self.at;
        if self.b.get(self.at) == Some(&b'-') {
            self.at += 1;
        }
        while self.b.get(self.at).is_some_and(u8::is_ascii_digit) && self.at - start < 12 {
            self.at += 1;
        }
        let n = std::str::from_utf8(&self.b[start..self.at])
            .unwrap_or("")
            .parse::<i64>()
            .ok();
        let n = n.map(|n| n.clamp(-2_000_000_000, 2_000_000_000) as i32);
        if self.b.get(self.at) == Some(&b' ') {
            self.at += 1;
        }
        if word == "bin" {
            let n = n.unwrap_or(0).max(0) as usize;
            let end = self.at.saturating_add(n).min(self.b.len());
            if self.st.to == To::Picture {
                self.picture.data.extend_from_slice(&self.b[self.at..end]);
            }
            self.at = end;
            return Ok(());
        }
        self.word(word, n)
    }
    fn word(&mut self, word: &str, n: Option<i32>) -> Result<()> {
        let on = n != Some(0);
        let v = n.unwrap_or(0);
        let pt = f64::from(v.clamp(-40_000, 40_000)) / 20.0;
        if self.st.to == To::Skip {
            return Ok(());
        }
        // Tables of the document come before its text.
        match word {
            "fonttbl" => self.st.to = To::Fonts,
            "colortbl" => self.st.to = To::Colours,
            "stylesheet" | "info" | "listtable" | "listoverridetable" | "revtbl" | "rsidtbl" | "generator"
            | "xmlnstbl" | "themedata" | "colorschememapping" | "datastore" | "latentstyles" | "nonshppict"
            | "filetbl" | "pntxtb" | "pntxta" | "object" | "shp" | "do" | "footnotesep" | "ftnsep" | "ftnsepc"
            | "aftnsep" | "aftnsepc" | "pgdsctbl" | "private" | "xe" | "tc" | "tcn" => {
                if matches!(word, "object" | "shp" | "do") {
                    self.ink.miss(if word == "object" {
                        "embedded objects"
                    } else {
                        "drawings and text boxes"
                    });
                }
                self.st.to = To::Skip;
            }
            "ansicpg" => self.page = v.clamp(0, 65_000) as u16,
            "mac" => self.page = 10_000,
            "deff" => self.st.c.font = v,
            "f" => {
                if self.st.to == To::Fonts {
                    self.font = v;
                    self.fonts.insert(v, (String::new(), 0));
                } else {
                    self.st.c.font = v;
                }
            }
            "fcharset" => {
                let page = match v {
                    2 => 2,
                    161 => 1253,
                    162 => 1254,
                    204 => 1251,
                    238 => 1250,
                    128 => 932,
                    134 => 936,
                    129 => 949,
                    136 => 950,
                    _ => 0,
                };
                if let Some(f) = self.fonts.get_mut(&self.font) {
                    f.1 = page;
                }
            }
            "red" => self.colour[0] = v,
            "green" => self.colour[1] = v,
            "blue" => self.colour[2] = v,
            _ => {}
        }
        match self.st.to {
            To::Fonts | To::Colours | To::Skip => return Ok(()),
            To::Picture => {
                let p = &mut self.picture;
                match word {
                    "pngblip" | "jpegblip" => p.known = true,
                    "picwgoal" => p.w = pt,
                    "pichgoal" => p.h = pt,
                    "picscalex" => p.scale.0 = f64::from(v.clamp(0, 10_000)),
                    "picscaley" => p.scale.1 = f64::from(v.clamp(0, 10_000)),
                    _ => {}
                }
                return Ok(());
            }
            _ => {}
        }
        let c = &mut self.st.c;
        match word {
            "plain" => {
                *c = Chars {
                    font: c.font,
                    ..Default::default()
                }
            }
            "b" => c.bold = on,
            "i" => c.italic = on,
            "ul" => c.under = on.then_some("text-decoration:underline;"),
            "uld" => c.under = on.then_some("text-decoration:underline dotted;"),
            "uldash" | "uldashd" | "uldashdd" => c.under = on.then_some("text-decoration:underline dashed;"),
            "uldb" => c.under = on.then_some("text-decoration:underline double;"),
            "ulwave" => c.under = on.then_some("text-decoration:underline wavy;"),
            "ulw" | "ulth" => c.under = on.then_some("text-decoration:underline;"),
            "ulnone" => c.under = None,
            "strike" | "striked" => c.strike = on,
            "caps" => c.caps = on.then_some("text-transform:uppercase;"),
            "scaps" => c.caps = on.then_some("font-variant:small-caps;"),
            "fs" => c.size = f64::from(v.clamp(1, 3_000)) / 2.0,
            "cf" => c.colour = v.max(0) as usize,
            "highlight" | "cb" | "chcbpat" => c.back = v.max(0) as usize,
            "super" => c.rise = on as i8,
            "sub" => c.rise = -(on as i8),
            "nosupersub" => c.rise = 0,
            "v" => c.hidden = on,
            "deleted" => {
                c.hidden = on;
                self.ink.miss("tracked changes, shown as accepted");
            }
            _ => {}
        }
        let p = &mut self.st.p;
        match word {
            "pard" => {
                *p = Lines::default();
                self.edge = Edge::None;
            }
            "ql" => p.align = Some("left"),
            "qr" => p.align = Some("right"),
            "qc" => p.align = Some("center"),
            "qj" => p.align = Some("justify"),
            "li" | "lin" => p.left = pt,
            "ri" | "rin" => p.right = pt,
            "fi" => p.first = pt,
            "sb" => p.before = pt,
            "sa" => p.after = pt,
            "sl" => p.line.0 = f64::from(v.clamp(-20_000, 20_000)),
            "slmult" => p.line.1 = v == 1,
            "tqr" => p.stop = "right",
            "tqc" => p.stop = "center",
            "tqdec" => p.stop = "char",
            "tldot" => p.leader = '.',
            "tlhyph" => p.leader = '-',
            "tlul" => p.leader = '_',
            "tx" if p.tabs.len() < 100 => {
                let stop = if p.stop.is_empty() { "left" } else { p.stop };
                let leader = if p.leader == '\0' { ' ' } else { p.leader };
                p.tabs.push((pt, stop, leader));
                (p.stop, p.leader) = ("", '\0');
            }
            "keepn" => p.keep = on,
            "keep" => p.whole = on,
            "pagebb" => p.page = on,
            "rtlpar" => p.rtl = true,
            "ltrpar" => p.rtl = false,
            "cbpat" => p.back = v.max(0) as usize,
            "contextualspace" => p.like = Some(p.deep),
            "s" => {
                p.deep = v;
                p.like = p.like.map(|_| v);
            }
            "outlinelevel" => p.level = Some(v),
            "intbl" => p.table = true,
            "itap" => {
                p.table = v > 0;
                if v > 1 {
                    self.ink.miss("tables inside tables, shown as text");
                }
            }
            "box" => self.edge = Edge::Box,
            "brdrt" => self.edge = Edge::Para(0),
            "brdrr" => self.edge = Edge::Para(1),
            "brdrb" => self.edge = Edge::Para(2),
            "brdrl" => self.edge = Edge::Para(3),
            "clbrdrt" => self.edge = Edge::Cell(0),
            "clbrdrr" => self.edge = Edge::Cell(1),
            "clbrdrb" => self.edge = Edge::Cell(2),
            "clbrdrl" => self.edge = Edge::Cell(3),
            "trbrdrt" | "trbrdrl" | "trbrdrb" | "trbrdrr" | "trbrdrh" | "trbrdrv" | "pgbrdrt" => self.edge = Edge::None,
            _ if word.starts_with("brdr") => {
                let e = match self.edge {
                    Edge::Para(i) => &mut p.edges[i],
                    Edge::Cell(i) => &mut self.cell.edges[i],
                    Edge::Box => &mut p.edges[0],
                    Edge::None => return Ok(()),
                };
                match word {
                    "brdrnone" | "brdrnil" => *e = None,
                    "brdrw" => {
                        if let Some(e) = e {
                            e.0 = pt.clamp(0.25, 20.0);
                        }
                    }
                    "brdrcf" => {
                        if let Some(e) = e {
                            e.1 = v.max(0) as usize;
                        }
                    }
                    _ => {
                        let rule = match word {
                            "brdrdot" => "dotted",
                            "brdrdb" => "double",
                            w if w.starts_with("brdrdash") => "dashed",
                            _ => "solid",
                        };
                        let old = e.map_or((0.5, 0), |e| (e.0, e.1));
                        *e = Some((old.0, old.1, rule));
                    }
                }
                if self.edge == Edge::Box {
                    p.edges = [p.edges[0]; 4];
                }
            }
            _ => {}
        }
        let (r, cell) = (&mut self.row, &mut self.cell);
        match word {
            "trowd" => {
                *r = RowLook::default();
                *cell = Cell::default();
            }
            "trleft" => r.left = pt,
            "trgaph" => r.gap = pt.clamp(0.0, 200.0),
            "trpaddl" => r.pad[0] = Some(pt.clamp(0.0, 200.0)),
            "trpaddr" => r.pad[1] = Some(pt.clamp(0.0, 200.0)),
            // Writers and readers agree that these two were mixed up: the top one is on the left.
            "clpadt" => cell.pad[0] = Some(pt.clamp(0.0, 200.0)),
            "clpadr" => cell.pad[1] = Some(pt.clamp(0.0, 200.0)),
            "cltxbtlr" => cell.turn = 270,
            "cltxtbrl" | "cltxtbrlv" => cell.turn = 90,
            "trrh" => r.height = pt,
            "trhdr" => r.head = true,
            "trqc" => r.align = "margin-left:auto;margin-right:auto;",
            "trqr" => r.align = "margin-left:auto;margin-right:0;",
            "clvertalc" => cell.valign = "middle",
            "clvertalb" => cell.valign = "bottom",
            "clcbpat" => cell.back = v.max(0) as usize,
            "clmgf" => cell.across.0 = true,
            "clmrg" => cell.across.1 = true,
            "clvmgf" => cell.down.0 = true,
            "clvmrg" => cell.down.1 = true,
            "cellx" if r.cells.len() < 500 => {
                let last = r.cells.last().map_or(r.left, |c| c.right);
                cell.right = pt.max(last + 1.0);
                r.cells.push(std::mem::take(cell));
            }
            _ => {}
        }
        let q = &mut self.paper;
        match word {
            "paperw" | "pgwsxn" => q.w = pt,
            "paperh" | "pghsxn" => q.h = pt,
            "margt" | "margtsxn" => q.m[0] = pt,
            "margr" | "margrsxn" => q.m[1] = pt,
            "margb" | "margbsxn" => q.m[2] = pt,
            "margl" | "marglsxn" => q.m[3] = pt,
            "headery" => q.head = pt,
            "footery" => q.foot = pt,
            "cols" => q.columns = v.clamp(1, 12) as usize,
            "linebetcol" => q.divided = true,
            "colsx" => q.gap = pt,
            "titlepg" => q.first = true,
            "sbknone" => q.same = !self.sections.is_empty(),
            "sbkpage" | "sbkodd" | "sbkeven" => q.same = false,
            "sectd" => (q.columns, q.first, q.same, q.divided) = (1, false, false, false),
            "facingp" => self.mirrored = true,
            "deftab" => self.tab = pt.clamp(4.0, 700.0),
            _ => {}
        }
        match word {
            "u" => {
                let c = v as u16;
                match (self.high.take(), c) {
                    (_, 0xD800..=0xDBFF) => self.high = Some(c),
                    (Some(h), 0xDC00..=0xDFFF) => {
                        let c = 0x10000 + ((h as u32 - 0xD800) << 10) + (c as u32 - 0xDC00);
                        char::from_u32(c).into_iter().for_each(|c| self.put(c));
                    }
                    _ => char::from_u32(c as u32).into_iter().for_each(|c| self.put(c)),
                }
                self.pass = self.st.stand;
            }
            "uc" => self.st.stand = v.clamp(0, 10) as usize,
            "tab" if self.st.to == To::Text => self.piece("<x-tab>"),
            "line" if self.st.to == To::Text => self.raw("<br>"),
            "page" => {
                if !self.flow.line.is_empty() {
                    self.par();
                }
                self.rows();
                self.flow
                    .out
                    .push_str("<x-p style=\"break-after:page;line-height:0;font-size:0.1pt\"><br></x-p>");
            }
            "par" => self.par(),
            "sect" => self.section(),
            "cell" => {
                let p = self.para();
                let mut t = std::mem::take(&mut self.flow.cell);
                t.push_str(&p);
                if self.flow.cells.len() < 500 {
                    self.flow.cells.push(t);
                }
            }
            "nestcell" => self.piece("<x-tab>"),
            "nestrow" => {
                let p = self.para();
                self.flow.cell.push_str(&p);
            }
            "row" => {
                let cells = std::mem::take(&mut self.flow.cells);
                if !self.row.cells.is_empty() {
                    self.flow.rows.push((self.row.clone(), cells));
                } else {
                    cells.iter().for_each(|c| self.flow.out.push_str(c));
                }
            }
            "emdash" => self.put('—'),
            "endash" => self.put('–'),
            "emspace" | "enspace" => self.put(' '),
            "lquote" => self.put('‘'),
            "rquote" => self.put('’'),
            "ldblquote" => self.put('“'),
            "rdblquote" => self.put('”'),
            "bullet" => self.put('•'),
            "listtext" | "pntext" => self.st.to = To::Sign,
            "chpgn" => self.piece("<x-page>"),
            "pict" => {
                self.st.to = To::Picture;
                self.picture = Picture::default();
            }
            "fldinst" => {
                self.st.to = To::Field;
                self.field.clear();
            }
            "bkmkstart" => self.st.to = To::Mark,
            "footnote" => {
                let count = self.notes.len();
                let label = (count + 1).to_string();
                self.notes.push(String::new());
                // Its number was written before the group.
                let t = self.apart()?;
                self.notes[count] = t;
                let rise = std::mem::take(&mut self.st.c.rise);
                self.piece(&format!("<x-note n={count} label=\"{label}\">"));
                self.st.c.rise = rise;
            }
            "chftn" => {
                // In the text the mark comes with the note itself.
                if self.stack.len() > 1 && !self.notes.is_empty() && self.notes.last().is_some_and(String::is_empty) {
                    let n = self.notes.len().to_string();
                    self.piece(&n);
                }
            }
            _ => {
                if let Some(i) = HEADS.iter().position(|h| *h == word) {
                    let t = self.apart()?;
                    self.heads[i] = Some(t);
                    self.mirrored |= i % 3 == 2;
                } else if matches!(word, "headerr" | "footerr") {
                    let t = self.apart()?;
                    self.heads[if word == "headerr" { 0 } else { 3 }] = Some(t);
                }
            }
        }
        Ok(())
    }
}
impl Cell {
    fn valign_or(&self) -> &'static str {
        if self.valign.is_empty() {
            "top"
        } else {
            self.valign
        }
    }
}
/// A letter in one of the old Windows character sets.
fn letter(c: u8, page: u16) -> char {
    if c < 0x80 {
        return c as char;
    }
    if matches!(page, 932 | 936 | 949 | 950) {
        return '\u{FFFD}';
    }
    let t = PAGES.iter().find(|p| p.0 == page).map_or(WEST, |p| p.1);
    t.chars().nth(c as usize - 0x80).unwrap_or('\u{FFFD}')
}
const WEST: &str = "€�‚ƒ„…†‡ˆ‰Š‹Œ�Ž��‘’“”•–—˜™š›œ�žŸ\u{A0}¡¢£¤¥¦§¨©ª«¬\u{AD}®¯°±²³´µ¶·¸¹º»¼½¾¿ÀÁÂÃÄÅÆÇÈÉÊËÌÍÎÏÐÑÒÓÔÕÖ×ØÙÚÛÜÝÞßàáâãäåæçèéêëìíîïðñòóôõö÷øùúûüýþÿ";
#[rustfmt::skip]
const PAGES: [(u16, &str); 9] = [
    (874, "€����…�����������‘’“”•–—��������\u{A0}กขฃคฅฆงจฉชซฌญฎฏฐฑฒณดตถทธนบปผฝพฟภมยรฤลฦวศษสหฬอฮฯะัาำิีึื\u{E38}\u{E39}\u{E3A}����฿เแโใไๅๆ็\u{E48}\u{E49}\u{E4A}\u{E4B}์ํ๎๏๐๑๒๓๔๕๖๗๘๙๚๛����"),
    (1250, "€�‚�„…†‡�‰Š‹ŚŤŽŹ�‘’“”•–—�™š›śťžź\u{A0}ˇ˘Ł¤Ą¦§¨©Ş«¬\u{AD}®Ż°±˛ł´µ¶·¸ąş»Ľ˝ľżŔÁÂĂÄĹĆÇČÉĘËĚÍÎĎĐŃŇÓÔŐÖ×ŘŮÚŰÜÝŢßŕáâăäĺćçčéęëěíîďđńňóôőö÷řůúűüýţ˙"),
    (1251, "ЂЃ‚ѓ„…†‡€‰Љ‹ЊЌЋЏђ‘’“”•–—�™љ›њќћџ\u{A0}ЎўЈ¤Ґ¦§Ё©Є«¬\u{AD}®Ї°±Ііґµ¶·ё№є»јЅѕїАБВГДЕЖЗИЙКЛМНОПРСТУФХЦЧШЩЪЫЬЭЮЯабвгдежзийклмнопрстуфхцчшщъыьэюя"),
    (1253, "€�‚ƒ„…†‡�‰�‹�����‘’“”•–—�™�›����\u{A0}΅Ά£¤¥¦§¨©�«¬\u{AD}®―°±²³΄µ¶·ΈΉΊ»Ό½ΎΏΐΑΒΓΔΕΖΗΘΙΚΛΜΝΞΟΠΡ�ΣΤΥΦΧΨΩΪΫάέήίΰαβγδεζηθικλμνξοπρςστυφχψωϊϋόύώ�"),
    (1254, "€�‚ƒ„…†‡ˆ‰Š‹Œ����‘’“”•–—˜™š›œ��Ÿ\u{A0}¡¢£¤¥¦§¨©ª«¬\u{AD}®¯°±²³´µ¶·¸¹º»¼½¾¿ÀÁÂÃÄÅÆÇÈÉÊËÌÍÎÏĞÑÒÓÔÕÖ×ØÙÚÛÜİŞßàáâãäåæçèéêëìíîïğñòóôõö÷øùúûüışÿ"),
    (1255, "€�‚ƒ„…†‡ˆ‰�‹�����‘’“”•–—˜™�›����\u{A0}¡¢£₪¥¦§¨©×«¬\u{AD}®¯°±²³´µ¶·¸¹÷»¼½¾¿\u{5B0}\u{5B1}\u{5B2}\u{5B3}\u{5B4}\u{5B5}\u{5B6}\u{5B7}\u{5B8}\u{5B9}�\u{5BB}\u{5BC}\u{5BD}\u{5BE}\u{5BF}\u{5C0}\u{5C1}\u{5C2}\u{5C3}\u{5F0}\u{5F1}\u{5F2}\u{5F3}\u{5F4}�������\u{5D0}\u{5D1}\u{5D2}\u{5D3}\u{5D4}\u{5D5}\u{5D6}\u{5D7}\u{5D8}\u{5D9}\u{5DA}\u{5DB}\u{5DC}\u{5DD}\u{5DE}\u{5DF}\u{5E0}\u{5E1}\u{5E2}\u{5E3}\u{5E4}\u{5E5}\u{5E6}\u{5E7}\u{5E8}\u{5E9}\u{5EA}��\u{200E}\u{200F}�"),
    (1256, "€\u{67E}‚ƒ„…†‡ˆ‰\u{679}‹Œ\u{686}\u{698}\u{688}\u{6AF}‘’“”•–—\u{6A9}™\u{691}›œ\u{200C}\u{200D}\u{6BA}\u{A0}،¢£¤¥¦§¨©\u{6BE}«¬\u{AD}®¯°±²³´µ¶·¸¹\u{61B}»¼½¾\u{61F}\u{6C1}\u{621}\u{622}\u{623}\u{624}\u{625}\u{626}\u{627}\u{628}\u{629}\u{62A}\u{62B}\u{62C}\u{62D}\u{62E}\u{62F}\u{630}\u{631}\u{632}\u{633}\u{634}\u{635}\u{636}×\u{637}\u{638}\u{639}\u{63A}\u{640}\u{641}\u{642}\u{643}à\u{644}â\u{645}\u{646}\u{647}\u{648}çèéêë\u{649}\u{64A}îï\u{64B}\u{64C}\u{64D}\u{64E}ô\u{64F}\u{650}÷\u{651}ù\u{652}ûü\u{200E}\u{200F}\u{6D2}"),
    (1257, "€�‚�„…†‡�‰�‹�¨ˇ¸�‘’“”•–—�™�›�¯˛�\u{A0}�¢£¤�¦§Ø©Ŗ«¬\u{AD}®Æ°±²³´µ¶·ø¹ŗ»¼½¾æĄĮĀĆÄÅĘĒČÉŹĖĢĶĪĻŠŃŅÓŌÕÖ×ŲŁŚŪÜŻŽßąįāćäåęēčéźėģķīļšńņóōõö÷ųłśūüżž˙"),
    (1258, "€�‚ƒ„…†‡ˆ‰�‹Œ����‘’“”•–—˜™�›œ��Ÿ\u{A0}¡¢£¤¥¦§¨©ª«¬\u{AD}®¯°±²³´µ¶·¸¹º»¼½¾¿ÀÁÂĂÄÅÆÇÈÉÊË\u{300}ÍÎÏĐÑ\u{309}ÓÔƠÖ×ØÙÚÛÜƯ\u{303}ßàáâăäåæçèéêë\u{301}íîïđñ\u{323}óôơö÷øùúûüư₫ÿ"),
];
