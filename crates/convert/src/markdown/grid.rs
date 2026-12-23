//! Tables on pages: how wide each column is, and what happens when the words don't fit beside each other.
//!
//! Nothing is cut off and no table becomes a picture. Letters get smaller only down to a size a person chose,
//! then the page turns, then the columns are divided into groups that repeat the first one.
use super::{
    parse,
    print::{Target, Writer},
};
use crate::{
    builtin::{
        flow::{Block as Laid, Press, Section},
        html,
    },
    text::rtl,
};
use ff_core::{MdAlign, MdBlockKind as Block, MdWide, Result};
use std::{collections::BTreeMap, fmt::Write};

/// The widest a single word may make its column, as a multiple of the size. Longer ones are divided.
const WORD: f64 = 13.0;
/// Smaller letters down to this share are better than turning the page.
const SLIGHTLY: f64 = 0.85;
/// Cells that are measured. The columns of longer tables follow their first rows.
const MEASURED: usize = 60_000;
/// Room beside and above the words of a cell, for letters of the usual size.
const PAD: [f64; 2] = [3.0, 7.0];

#[derive(Clone, Default)]
struct Cell {
    html: String,
    rtl: bool,
}
/// A table as written, with the HTML of each cell.
struct Cells {
    head: Vec<Vec<Cell>>,
    body: Vec<Vec<Cell>>,
    align: Vec<MdAlign>,
    rtl: bool,
}
/// How a table goes onto its page.
#[derive(Debug, Clone, PartialEq)]
pub(super) struct Fit {
    pub turned: bool,
    /// Size of its letters as a share of the usual one.
    scale: f64,
    /// Columns that stand beside each other, with their widths, for each part.
    parts: Vec<Vec<(usize, f64)>>,
}

/// Whether a cell holds one number, with a sign, a currency, a unit of percent or marks between its digits.
fn number(t: &str) -> bool {
    let t = t.trim();
    let sign = |c: char| "+-−±()%‰€$£¥₹৳~≈<>≤≥".contains(c) || c.is_whitespace();
    let core = t.trim_matches(sign);
    let digits = core.chars().filter(|c| c.is_numeric()).count();
    let fine = |c: char| c.is_numeric() || ".,'’ \u{A0}\u{202F}".contains(c);
    digits > 0
        && t.chars().count() < 40
        && core.chars().all(fine)
        && core.starts_with(char::is_numeric)
        && core.ends_with(char::is_numeric)
}

/// Widths between the longest words and the natural widths: short columns keep theirs, long ones share the rest.
fn allot(word: &[f64], most: &[f64], room: f64) -> Vec<f64> {
    if most.iter().sum::<f64>() <= room {
        return most.to_vec();
    }
    let mut out: Vec<Option<f64>> = vec![None; word.len()];
    loop {
        let open: Vec<usize> = (0..word.len()).filter(|i| out[*i].is_none()).collect();
        let left = room - out.iter().flatten().sum::<f64>();
        // Twice the text gets more room, but not twice as much, so that no column becomes a thin strip.
        let weight = |i: usize| most[i].max(1.0).sqrt();
        let all: f64 = open.iter().map(|i| weight(*i)).sum();
        let share = |i: usize| left * weight(i) / all.max(0.01);
        // Too narrow comes first, because it takes room from the others.
        let narrow: Vec<usize> = open.iter().copied().filter(|i| share(*i) < word[*i]).collect();
        if !narrow.is_empty() {
            narrow.into_iter().for_each(|i| out[i] = Some(word[i]));
            continue;
        }
        let whole: Vec<usize> = open.iter().copied().filter(|i| share(*i) >= most[*i]).collect();
        if whole.is_empty() {
            open.into_iter().for_each(|i| out[i] = Some(share(i)));
            return out.into_iter().flatten().collect();
        }
        whole.into_iter().for_each(|i| out[i] = Some(most[i]));
    }
}
/// Groups of columns that fit, each starting with the first `keys` of them.
fn divide(word: &[f64], most: &[f64], room: f64, keys: usize) -> Vec<Vec<(usize, f64)>> {
    let mut keys = keys.min(word.len().saturating_sub(1));
    while keys > 0 && word[..keys].iter().sum::<f64>() > room * 0.6 {
        keys -= 1;
    }
    let fixed: f64 = word[..keys].iter().sum();
    let mut groups: Vec<Vec<usize>> = vec![];
    let mut used = f64::MAX;
    for (i, w) in word.iter().enumerate().skip(keys) {
        if used + w > room {
            groups.push((0..keys).collect());
            used = fixed;
        }
        if let Some(g) = groups.last_mut() {
            g.push(i);
        }
        used += w;
    }
    groups
        .into_iter()
        .map(|g| {
            // A word that is wider than all the room is divided.
            let least: Vec<f64> = g.iter().map(|i| word[*i].min(room - fixed.min(room * 0.6))).collect();
            let want: Vec<f64> = g.iter().zip(&least).map(|(i, l)| most[*i].max(*l)).collect();
            let w = allot(&least, &want, room);
            g.into_iter().zip(w).collect()
        })
        .collect()
}
/// Decides how a table fits. `wide` is the room of a page on its side, where that is possible.
fn decide(word: &[f64], most: &[f64], room: f64, wide: Option<f64>, how: MdWide, smallest: f64, keys: usize) -> Fit {
    let need: f64 = word.iter().sum();
    let least = smallest.min(1.0);
    let whole = |turned: bool, scale: f64| {
        let scale = scale.min(1.0);
        let space = if turned { wide.unwrap_or(room) } else { room } / scale;
        let w = allot(word, most, space);
        Fit {
            turned,
            scale,
            parts: vec![w.into_iter().map(|w| w * scale).enumerate().collect()],
        }
    };
    let apart = |scale: f64| Fit {
        turned: false,
        scale,
        parts: divide(word, most, room / scale, keys)
            .into_iter()
            .map(|p| p.into_iter().map(|(i, w)| (i, w * scale)).collect())
            .collect(),
    };
    if need <= room {
        return whole(false, 1.0);
    }
    let here = room / need;
    let there = wide.map_or(0.0, |w| w / need);
    match how {
        MdWide::Auto if here >= SLIGHTLY.max(least) => whole(false, here),
        MdWide::Auto | MdWide::Turn if there >= least => whole(true, there),
        MdWide::Auto | MdWide::Shrink | MdWide::Turn if here >= least => whole(false, here),
        MdWide::Divide => apart(1.0),
        _ => apart(SLIGHTLY.max(least)),
    }
}

/// Lets long words such as addresses end a line behind their signs. The marks never become text.
pub(super) fn soft(html: &str, longest: usize) -> String {
    let mut out = String::with_capacity(html.len() + html.len() / 8);
    let mut rest = html;
    while !rest.is_empty() {
        if rest.starts_with('<') {
            let e = rest.find('>').map_or(rest.len(), |e| e + 1);
            out += &rest[..e];
            rest = &rest[e..];
            continue;
        }
        let e = rest
            .find(|c: char| c == '<' || c.is_whitespace())
            .unwrap_or(rest.len())
            .max(1);
        let e = (e..=rest.len())
            .find(|e| rest.is_char_boundary(*e))
            .unwrap_or(rest.len());
        let (word, after) = rest.split_at(e);
        rest = after;
        if word.chars().count() <= longest {
            out += word;
            continue;
        }
        let mut entity = false;
        let mut run = 0;
        let mut last = ' ';
        let mut all = word.chars().peekable();
        while let Some(c) = all.next() {
            out.push(c);
            run += 1;
            entity = c == '&' || entity && c != ';';
            let next = all.peek().copied().unwrap_or('/');
            // Readers take a hyphen at the end of a line for a divided word and drop it, so it starts the next.
            if next == '-' && c != '-' && !entity && run >= 4 && all.clone().nth(1).is_some_and(char::is_alphabetic) {
                out.push('\u{200B}');
                run = 0;
            }
            let ends = !entity && "/?&=_.,:;#+@\\|)]}".contains(c);
            // Signs inside of a number hold it together.
            let digits = last.is_numeric() && next.is_numeric();
            if ends && !digits && !"/?=_-.,:;#+@\\|)]}".contains(next) && run >= 4 {
                out.push('\u{200B}');
                run = 0;
            }
            last = c;
        }
    }
    out
}

impl Writer<'_> {
    /// The table that belongs to headings and captions right before it.
    pub(super) fn led(&self, list: &[usize]) -> Option<usize> {
        let blocks = &self.doc.tree().blocks;
        let leads = |i: &&usize| matches!(blocks[**i].kind, Block::Heading { .. } | Block::Caption { .. });
        let at = list.iter().take_while(leads).count();
        let i = *list.get(at)?;
        matches!(blocks[i].kind, Block::Table { .. }).then_some(i)
    }
    /// What a person wrote behind the caption of a table.
    fn wish(&self, i: usize, key: &str) -> Option<&str> {
        let blocks = &self.doc.tree().blocks;
        let b = &blocks[i];
        let near = |k: usize| {
            let c = blocks.get(k)?;
            (c.parent == b.parent && matches!(c.kind, Block::Caption { .. })).then_some(c)?;
            c.attributes.get(key)
        };
        near(b.next as usize).or_else(|| near(i.checked_sub(1)?))
    }
    fn cells(&mut self, i: usize, columns: &[MdAlign]) -> Cells {
        let doc = self.doc;
        let tree = doc.tree();
        let (mut head, mut body) = (vec![], vec![]);
        let mut numbers = vec![(0usize, 0usize); columns.len()];
        let mut back = (0, 0);
        let before = std::mem::replace(&mut self.in_cell, true);
        for r in tree.children(Some(i)) {
            let header = matches!(tree.blocks[r].kind, Block::Row { header: true });
            let mut row = vec![Cell::default(); columns.len()];
            let mut any = false;
            for c in tree.children(Some(r)) {
                let b = &tree.blocks[c];
                let Block::Cell { column } = b.kind else { continue };
                let k = column as usize;
                let Some(place) = row.get_mut(k) else { continue };
                any |= !b.inlines.is_empty();
                let words = parse::words(&b.inlines);
                if !words.trim().is_empty() {
                    back.0 += rtl(&words) as usize;
                    back.1 += 1;
                    if !header {
                        numbers[k].0 += number(&words) as usize;
                        numbers[k].1 += 1;
                    }
                }
                let out = std::mem::take(&mut self.out);
                self.line(&b.inlines);
                *place = Cell {
                    html: std::mem::replace(&mut self.out, out),
                    rtl: rtl(&words),
                };
            }
            // A heading without words is only there because the syntax wants one.
            if !header {
                body.push(row);
            } else if any {
                head.push(row);
            }
        }
        self.in_cell = before;
        // Numbers stand under each other from the right unless somebody said otherwise.
        let align = columns.iter().zip(numbers).map(|(a, (n, all))| match a {
            MdAlign::None if all > 0 && n == all => MdAlign::Right,
            a => *a,
        });
        Cells {
            align: align.collect(),
            head,
            body,
            rtl: back.0 * 2 > back.1,
        }
    }
    fn needs(&mut self, c: &Cells) -> Result<(Vec<f64>, Vec<f64>)> {
        let n = c.align.len();
        let rows = (MEASURED / n.max(1)).max(20);
        let mut page = String::from("<body>");
        let some = Cells {
            head: c.head.clone(),
            body: c.body.iter().take(rows).cloned().collect(),
            align: c.align.clone(),
            rtl: c.rtl,
        };
        let every: Vec<(usize, f64)> = (0..n).map(|i| (i, 0.0)).collect();
        write_table(&some, &every, 1.0, false, "", &mut page);
        let paper = Section {
            w: 14_000.0,
            h: 14_000.0,
            margin: [0.0; 4],
            ..Default::default()
        };
        // Measuring is no reading, and the structure starts after it.
        let mut s = html::section(&page, &self.css, paper, self.ink)?;
        self.fill(&mut s.blocks);
        let table = s.blocks.iter().find_map(|b| match b {
            Laid::Table(t) => Some(t.clone()),
            Laid::Para(_) => None,
        });
        let Some(t) = table.filter(|t| t.grid.len() == n) else {
            return Ok((vec![20.0; n], vec![40.0; n]));
        };
        let (mut word, most) = Press::new(self.ink).needs(&t)?;
        let cap = self.options.size as f64 * WORD;
        for i in 0..n {
            // A number is one word whatever stands between its digits.
            let whole = c.align[i] == MdAlign::Right && c.body.iter().take(rows).all(|r| number(&plain(&r[i].html)));
            word[i] = if whole { most[i] } else { word[i].min(cap) }.min(cap);
        }
        // Rounding must not break a word that just fits.
        let more = |v: Vec<f64>| v.into_iter().map(|w| w + 0.6).collect();
        Ok((more(word), more(most)))
    }
    /// Reads a table once and finds the way it fits.
    pub(super) fn table_fit(&mut self, i: usize) -> bool {
        if let Some((_, f)) = self.tables.get(&i) {
            return f.turned;
        }
        let Block::Table { columns } = &self.doc.tree().blocks[i].kind else {
            return false;
        };
        let c = self.cells(i, columns);
        let size = self.options.size as f64;
        let d = &self.options.design;
        let how = match self.wish(i, "fit") {
            Some("shrink") => MdWide::Shrink,
            Some("turn") => MdWide::Turn,
            Some("divide") => MdWide::Divide,
            _ => d.wide,
        };
        let keys = self.wish(i, "keys").and_then(|k| k.parse().ok()).unwrap_or(1);
        let long = self.paper.room(Some(true))[0];
        let can = self.free() && self.paper.takes(Some(true)) && long > self.room[0] + 36.0;
        let wide = can.then_some(long);
        let room = (self.room[0] - self.inset).max(60.0);
        let f = match self.needs(&c) {
            Ok((word, most)) => decide(&word, &most, room, wide, how, d.smallest as f64 / size, keys),
            Err(e) => {
                // The pages meet the same trouble and tell it.
                self.failed.get_or_insert(e);
                decide(&[], &[], room, None, how, 1.0, 0)
            }
        };
        let turned = f.turned;
        self.tables.insert(i, (Table(c), f));
        turned
    }
    pub(super) fn table(&mut self, i: usize) {
        if self.target == Target::Web {
            let Block::Table { columns } = &self.doc.tree().blocks[i].kind else {
                return;
            };
            let c = self.cells(i, columns);
            let every: Vec<(usize, f64)> = (0..columns.len()).map(|i| (i, 0.0)).collect();
            self.out += "<div class=\"wide\">";
            write_table(&c, &every, 1.0, false, "", &mut self.out);
            self.out += "</div>";
            return;
        }
        self.table_fit(i);
        let Some((Table(c), f)) = self.tables.remove(&i) else {
            return;
        };
        let count = c.align.len();
        if self.target == Target::Word && f.parts.len() > 1 && count <= super::word::COLUMNS {
            // One table stays one table that can be edited, however narrow its columns get.
            let at = self.doc.tree().blocks[i].range;
            self.say("docx-table-narrow", at, &format!("{count} columns"));
            let every: Vec<(usize, f64)> = (0..count).map(|i| (i, 0.0)).collect();
            write_table(&c, &every, f.scale, false, "", &mut self.out);
            return;
        }
        let size = self.options.size as f64 * f.scale;
        let mut told = vec![];
        if f.turned {
            told.push("on a page on its side".to_owned());
        }
        if f.scale < 0.995 {
            told.push(format!("letters of {size:.1} pt"));
        }
        if f.parts.len() > 1 {
            told.push(format!("in {} parts", f.parts.len()));
        }
        if !told.is_empty() {
            let at = self.doc.tree().blocks[i].range;
            self.say("md-tables-fitted", at, &told.join(", "));
        }
        for p in &f.parts {
            let mut own = String::new();
            if f.parts.len() > 1 {
                let _ = write!(
                    self.out,
                    "<p class=\"part\" x-role=\"\">Columns {} of {count}</p>",
                    listed(p)
                );
                // The parts are read as the one table they are.
                let columns: Vec<String> = p.iter().map(|c| c.0.to_string()).collect();
                own = format!(" x-whole=\"{i}\" x-columns=\"{}\"", columns.join(","));
            }
            let breaks = self.target == Target::Pages;
            write_table(&c, p, f.scale, breaks, &own, &mut self.out);
        }
    }
}
/// What is kept of a table between finding its place and writing it.
pub(super) struct Table(Cells);
pub(super) type Tables = BTreeMap<usize, (Table, Fit)>;

fn plain(html: &str) -> String {
    let mut out = String::new();
    let mut inside = false;
    for c in html.chars() {
        match c {
            '<' => inside = true,
            '>' => inside = false,
            c if !inside => out.push(c),
            _ => {}
        }
    }
    out.replace("&lt;", "<").replace("&gt;", ">")
}
/// `1, 4–7`
fn listed(p: &[(usize, f64)]) -> String {
    let mut out: Vec<(usize, usize)> = vec![];
    for (i, _) in p {
        match out.last_mut() {
            Some(l) if l.1 + 1 == *i => l.1 = *i,
            _ => out.push((*i, *i)),
        }
    }
    let one = |(a, z): &(usize, usize)| {
        if a == z {
            format!("{}", a + 1)
        } else {
            format!("{}–{}", a + 1, z + 1)
        }
    };
    out.iter().map(one).collect::<Vec<_>>().join(", ")
}
fn write_table(c: &Cells, columns: &[(usize, f64)], scale: f64, breaks: bool, own: &str, out: &mut String) {
    let dir = if c.rtl { " dir=\"rtl\"" } else { "" };
    let small = scale < 0.995;
    let _ = write!(out, "<table{dir}{own}");
    if small {
        let _ = write!(out, " style=\"font-size:{:.3}em\"", scale);
    }
    out.push('>');
    if columns.iter().all(|c| c.1 > 0.0) {
        for (_, w) in columns {
            let _ = write!(out, "<col style=\"width:{w:.2}pt\">");
        }
    }
    let row = |r: &Vec<Cell>, tag: &str, out: &mut String| {
        *out += "<tr>";
        for (i, _) in columns {
            let align = match (c.align[*i], tag) {
                (MdAlign::Left, _) => "text-align:left",
                (MdAlign::Centre, _) => "text-align:center",
                (MdAlign::Right, _) => "text-align:right",
                (MdAlign::None, "th") => "text-align:start",
                _ => "",
            };
            let pad = if small {
                format!(";padding:{:.2}pt {:.2}pt", PAD[0] * scale, PAD[1] * scale)
            } else {
                String::new()
            };
            let cell = &r[*i];
            let _ = write!(out, "<{tag}{}", if cell.rtl { " dir=\"rtl\"" } else { "" });
            if !align.is_empty() || small {
                let _ = write!(out, " style=\"{}\"", format!("{align}{pad}").trim_start_matches(';'));
            }
            out.push('>');
            if breaks {
                *out += &soft(&cell.html, 12);
            } else {
                *out += &cell.html;
            }
            let _ = write!(out, "</{tag}>");
        }
        *out += "</tr>";
    };
    if !c.head.is_empty() {
        *out += "<thead>";
        c.head.iter().for_each(|r| row(r, "th", out));
        *out += "</thead>";
    }
    *out += "<tbody>";
    c.body.iter().for_each(|r| row(r, "td", out));
    *out += "</tbody></table>";
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn numbers_are_known_and_other_words_are_not() {
        for n in ["1", "-1,234.50", "€ 12", "12 %", "(3.4)", "1 000", "১২৩", "+4"] {
            assert!(number(n), "{n}");
        }
        for n in ["", "a", "1a", "2024-01-02", "1.2.3a", "-", "10 kg", "v1"] {
            assert!(!number(n), "{n}");
        }
    }
    #[test]
    fn columns_keep_their_words_and_fill_the_room() {
        let (word, most) = ([20.0, 60.0, 80.0], [20.0, 300.0, 900.0]);
        let w = allot(&word, &most, 400.0);
        assert!((w.iter().sum::<f64>() - 400.0).abs() < 0.01, "{w:?}");
        assert_eq!(w[0], 20.0);
        assert!(w[2] > w[1] && w.iter().zip(&word).all(|(w, l)| w >= l), "{w:?}");
        assert_eq!(allot(&word, &most, 2000.0), most);
    }
    #[test]
    fn a_wide_table_gets_smaller_turns_and_is_divided_in_that_order() {
        let fit = |need: f64, wide: Option<f64>, how| {
            let each = vec![need / 10.0; 10];
            decide(&each, &each, 480.0, wide, how, 0.65, 1)
        };
        let f = fit(520.0, Some(720.0), MdWide::Auto);
        assert!(!f.turned && f.scale < 1.0 && f.parts.len() == 1);
        assert!(fit(700.0, Some(720.0), MdWide::Auto).turned);
        assert!(!fit(700.0, None, MdWide::Auto).turned);
        assert!(!fit(700.0, Some(720.0), MdWide::Shrink).turned);
        let f = fit(3000.0, Some(720.0), MdWide::Auto);
        assert!(f.parts.len() > 2 && !f.turned && f.scale >= 0.65);
        // Every column is there, and every part begins with the first.
        assert!(f.parts.iter().all(|p| p[0].0 == 0));
        let mut all: Vec<usize> = f.parts.iter().flat_map(|p| p[1..].iter().map(|c| c.0)).collect();
        all.sort_unstable();
        assert_eq!(all, (1..10).collect::<Vec<_>>());
        for p in &f.parts {
            assert!(p.iter().map(|c| c.1).sum::<f64>() <= 480.01);
        }
        assert_eq!(listed(&[(0, 1.0), (3, 1.0), (4, 1.0)]), "1, 4–5");
        // One column that is wider than the page still ends.
        assert_eq!(divide(&[900.0], &[900.0], 100.0, 1).len(), 1);
        assert_eq!(
            divide(&[50.0, 900.0], &[50.0, 900.0], 100.0, 1),
            [vec![(0, 50.0), (1, 50.0)]]
        );
    }
    #[test]
    fn only_long_words_may_break_and_only_behind_their_signs() {
        assert_eq!(
            soft("short a/b <a href=\"x/yyyyyyyyyyyyyyyyyyyyy\">t</a>", 12),
            "short a/b <a href=\"x/yyyyyyyyyyyyyyyyyyyyy\">t</a>"
        );
        assert_eq!(
            soft("https://a.example/path?q=1&amp;x=22", 12),
            "https://\u{200B}a.example/\u{200B}path?\u{200B}q=1&amp;\u{200B}x=22"
        );
        assert_eq!(soft("a-very-long-name", 12), "a-very\u{200B}-long\u{200B}-name");
        assert_eq!(soft("漢字<", 1), "漢字<");
    }
}
