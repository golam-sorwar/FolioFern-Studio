//! Bank statements and other lists of dated amounts. Their columns come from the heading and hold for the whole
//! list, however few amounts a stretch of it has, and wrapped descriptions stay with their entry.
use crate::{
    layout::{lines, PageLayout},
    scene::{centre, Seg},
    tables::{within, Line},
    values::{self, Booked, Day, Reader},
};
use ff_core::{Area, CellKind, DateOrder, FoundTable, TableArea, TableCell, TableOptions};
use ff_pdf::render::union;

#[derive(Debug, Clone, Copy, PartialEq)]
enum Role {
    Date,
    Text,
    Out,
    In,
    /// One column for both directions.
    Amount,
    Balance,
}
impl Role {
    fn money(self) -> bool {
        !matches!(self, Self::Date | Self::Text)
    }
}
#[derive(Debug, Clone)]
struct Column {
    role: Role,
    head: String,
    area: Area,
}

const DATE: &[&str] = &[
    "date",
    "datum",
    "fecha",
    "data",
    "dato",
    "buchungstag",
    "buchung",
    "valuta",
    "wertstellung",
    "buchungsdatum",
    "তারিখ",
];
const BALANCE: &[&str] = &["balance", "saldo", "solde", "kontostand", "ব্যালেন্স", "স্থিতি"];
const TEXT: &[&str] = &[
    "details",
    "detail",
    "description",
    "particulars",
    "narrative",
    "reference",
    "ref",
    "type",
    "merchant",
    "payee",
    "category",
    "beschreibung",
    "verwendungszweck",
    "libellé",
    "opération",
    "concepto",
    "descripción",
    "descrizione",
    "causale",
    "omschrijving",
    "descrição",
    "histórico",
    "opis",
    "বিবরণ",
];
const OUT: &[&str] = &[
    "debit",
    "debits",
    "dr",
    "withdrawal",
    "withdrawals",
    "withdrawn",
    "out",
    "payment",
    "payments",
    "charges",
    "spent",
    "soll",
    "lastschrift",
    "belastung",
    "débit",
    "débits",
    "cargo",
    "cargos",
    "dare",
    "uscite",
    "addebiti",
    "af",
    "débito",
    "débitos",
    "saídas",
    "উত্তোলন",
    "ডেবিট",
];
const IN: &[&str] = &[
    "credit",
    "credits",
    "cr",
    "deposit",
    "deposits",
    "deposited",
    "in",
    "lodgement",
    "lodgements",
    "receipts",
    "received",
    "haben",
    "gutschrift",
    "crédit",
    "crédits",
    "abono",
    "abonos",
    "avere",
    "entrate",
    "accrediti",
    "bij",
    "crédito",
    "créditos",
    "entradas",
    "জমা",
    "ক্রেডিট",
];
const AMOUNT: &[&str] = &[
    "amount",
    "value",
    "betrag",
    "umsatz",
    "montant",
    "importe",
    "importo",
    "bedrag",
    "valor",
    "kwota",
    "পরিমাণ",
];

fn role(head: &str) -> Role {
    let l = head.to_lowercase();
    let is = |w: &[&str]| {
        l.split(|c: char| c.is_whitespace() || matches!(c, '/' | '(' | ')' | '.' | ':' | '-' | '&' | ','))
            .any(|x| w.contains(&x))
    };
    if is(DATE) {
        Role::Date
    } else if is(BALANCE) {
        Role::Balance
    } else if is(TEXT) {
        Role::Text
    } else {
        match (is(OUT), is(IN)) {
            (true, true) => Role::Amount,
            (true, _) => Role::Out,
            (_, true) => Role::In,
            _ if is(AMOUNT) => Role::Amount,
            _ => Role::Text,
        }
    }
}

/// The columns that a line of headings names, or two lines when the headings are wrapped.
fn heading(all: &[Line], at: usize) -> Option<(Vec<Column>, usize)> {
    let one = |l: &Line| -> Vec<Column> {
        l.iter()
            .map(|s| Column {
                role: Role::Text,
                head: s.text.split_whitespace().collect::<Vec<_>>().join(" "),
                area: s.area,
            })
            .collect()
    };
    let named = |mut v: Vec<Column>| {
        v.iter_mut().for_each(|c| c.role = role(&c.head));
        let n = |f: &dyn Fn(Role) -> bool| v.iter().filter(|c| f(c.role)).count();
        // Any table may have a day and an amount somewhere. A statement starts with the day or keeps an account.
        let account = n(&|r| r == Role::Balance) > 0 || n(&|r| r == Role::Out) > 0 && n(&|r| r == Role::In) > 0;
        let good = (3..=12).contains(&v.len())
            && (account || v[0].role == Role::Date)
            && n(&|r| r == Role::Date) > 0
            && n(&|r| r.money()) > 0
            && n(&|r| r == Role::Balance) < 2
            && v.iter()
                .all(|c| c.head.len() < 48 && !c.head.contains(|c: char| c.is_ascii_digit()));
        good.then_some(v)
    };
    let first = all.get(at)?;
    let pair = all.get(at + 1).and_then(|next| {
        let (a, b) = (bounds(first)?, bounds(next)?);
        if b.y - a.bottom() > a.h.max(b.h) {
            return None;
        }
        let (mut v, other, above) = if first.len() >= next.len() {
            (one(first), one(next), false)
        } else {
            (one(next), one(first), true)
        };
        for o in other {
            let mut hit = v
                .iter_mut()
                .filter(|c| c.area.x < o.area.right() && c.area.right() > o.area.x);
            let c = hit.next()?;
            if hit.next().is_some() {
                return None;
            }
            c.head = if above {
                format!("{} {}", o.head, c.head)
            } else {
                format!("{} {}", c.head, o.head)
            };
            c.area = union(&c.area, &o.area);
        }
        named(v)
    });
    // The second line counts only when it belongs to the heading.
    pair.map(|p| (p, 2)).or_else(|| named(one(first)).map(|p| (p, 1)))
}
fn bounds(l: &[Seg]) -> Option<Area> {
    let f = l.first()?;
    Some(l.iter().fold(f.area, |a, s| union(&a, &s.area)))
}

/// Limits between the columns: where the fewest words are in the way, in the widest such gap.
fn limits(cols: &[Column], body: &[&Line]) -> Vec<f32> {
    let mid = |c: &Column| c.area.x + c.area.w / 2.0;
    cols.windows(2)
        .map(|w| {
            let (from, to) = (mid(&w[0]), mid(&w[1]));
            let n = ((to - from).max(1.0) as usize).min(2000);
            let mut cost = vec![0u32; n + 1];
            let mut add = |a: f32, b: f32, by: u32| {
                let (i, j) = ((a - from).floor().max(0.0) as usize, (b - from).ceil());
                if j > 0.0 {
                    cost.iter_mut().take(j as usize).skip(i).for_each(|c| *c += by);
                }
            };
            w.iter().for_each(|c| add(c.area.x, c.area.right(), 8));
            for s in body.iter().flat_map(|l| l.iter()) {
                add(s.area.x, s.area.right(), 1);
                s.words.iter().for_each(|w| add(w.1.x, w.1.right(), 2));
            }
            let least = cost.iter().copied().min().unwrap_or(0);
            let (mut best, mut i) = ((0, 0), 0);
            while i <= n {
                let k = cost[i..].iter().take_while(|c| **c == least).count();
                if k > best.1 {
                    best = (i, k);
                }
                i += k.max(1);
            }
            from + best.0 as f32 + best.1 as f32 / 2.0
        })
        .collect()
}

struct Entry {
    cells: Vec<Vec<Seg>>,
    area: Area,
}
impl Entry {
    fn text(&self, c: usize) -> String {
        joined(&self.cells[c])
    }
    fn add(&mut self, e: Entry) {
        self.area = union(&self.area, &e.area);
        self.cells.iter_mut().zip(e.cells).for_each(|(a, b)| a.extend(b));
    }
}
fn joined(v: &[Seg]) -> String {
    let v: Vec<&str> = v.iter().flat_map(|s| s.text.split_whitespace()).collect();
    v.join(" ")
}

/// Puts the pieces of a line under the headings. Text that runs on under the next heading stays whole,
/// except at limits that somebody set.
fn place(l: &Line, cols: &[Column], xs: &[f32], set: &[bool]) -> Entry {
    let mut cells: Vec<Vec<Seg>> = vec![vec![]; cols.len()];
    for s in l {
        let mut groups: Vec<(usize, Vec<(String, Area)>)> = vec![];
        for w in &s.words {
            let k = xs.partition_point(|x| *x <= centre(&w.1).0);
            match groups.last_mut() {
                Some(g) if g.0 == k => g.1.push(w.clone()),
                _ => groups.push((k, vec![w.clone()])),
            }
        }
        let mut open: Option<usize> = None;
        for (k, words) in groups {
            let text = words.iter().map(|w| w.0.trim()).collect::<Vec<_>>().join(" ");
            let own = match cols[k].role {
                Role::Date => values::day(&text).is_some(),
                Role::Text => false,
                _ => values::booked(&text).is_some() || values::mark(&text),
            };
            let area = words.iter().fold(words[0].1, |a, w| union(&a, &w.1));
            match open.filter(|o| !own && !set.iter().take(k).skip(*o).any(|s| *s)) {
                Some(o) => {
                    if let Some(p) = cells[o].last_mut() {
                        p.text = format!("{} {text}", p.text);
                        p.area = union(&p.area, &area);
                        p.words.extend(words);
                    }
                }
                None => {
                    cells[k].push(Seg {
                        text,
                        area,
                        words,
                        ..s.clone()
                    });
                    open = (!own).then_some(k);
                }
            }
        }
    }
    Entry {
        cells,
        area: bounds(l).unwrap_or_default(),
    }
}

struct Part {
    page: usize,
    cols: Vec<Column>,
    /// Without the line of headings when this page has none.
    head: Option<Area>,
    xs: Vec<f32>,
    rows: Vec<Entry>,
    /// Limits between its rows, as they were before a first row joined the page before.
    ys: Vec<f32>,
    area: Area,
    /// Somebody said whether it goes on with the list before.
    follows: Option<bool>,
    /// The first row goes on with an entry of the page before, the last one goes on overleaf.
    begun: bool,
    open: bool,
}

/// The lines with an amount, which show where the columns are.
fn telling(body: &[Line]) -> Vec<&Line> {
    let figure = |l: &&Line| {
        l.iter().any(|s| {
            values::booked(s.text.trim()).is_some() || s.words.last().is_some_and(|w| values::booked(&w.0).is_some())
        })
    };
    body.iter().filter(figure).collect()
}
/// Limits between boxes that stand below each other.
fn between(v: impl Iterator<Item = Area>) -> Vec<f32> {
    let v: Vec<Area> = v.collect();
    v.windows(2).map(|w| (w[0].bottom() + w[1].y) / 2.0).collect()
}
/// A second column of dates is known by what stands in it.
fn more_dates(cols: &mut [Column], rows: &[Entry]) {
    for (c, col) in cols.iter_mut().enumerate().filter(|c| c.1.role == Role::Text) {
        let v: Vec<bool> = rows
            .iter()
            .map(|e| e.text(c))
            .filter(|t| !t.is_empty())
            .map(|t| values::day(&t).is_some())
            .collect();
        if v.len() > 1 && v.iter().filter(|d| **d).count() * 4 >= v.len() * 3 {
            col.role = Role::Date;
        }
    }
}

/// Limits that somebody set, and which of them differ from those that were found.
type Limits = (Vec<f32>, Vec<bool>);

/// The entries below a heading, or below the top of a page that goes on with the list.
fn entries(
    p: &PageLayout,
    page: usize,
    cols: Vec<Column>,
    head: Option<Area>,
    body: &[Line],
    own: Option<Limits>,
) -> Option<Part> {
    let (xs, set) = own.unwrap_or_else(|| (limits(&cols, &telling(body)), vec![]));
    let mut rows: Vec<Entry> = body.iter().map(|l| place(l, &cols, &xs, &set)).collect();
    let dated = |e: &Entry| (0..cols.len()).any(|c| cols[c].role == Role::Date && values::day(&e.text(c)).is_some());
    // Where amounts have decimals, a bare number such as that of the page is none.
    let texts: Vec<String> = rows
        .iter()
        .flat_map(|e| (0..cols.len()).filter(|c| cols[*c].role.money()).map(|c| e.text(c)))
        .filter(|t| values::booked(t).is_some())
        .collect();
    let whole = |t: &str| !t.trim_end_matches(|c: char| !c.is_ascii_digit()).contains(['.', ',']);
    let decimals = texts.iter().filter(|t| whole(t)).count() * 2 < texts.len();
    let money = |e: &Entry| {
        (0..cols.len()).any(|c| {
            let t = e.text(c);
            cols[c].role.money() && values::booked(&t).is_some() && !(decimals && whole(&t))
        })
    };
    let counts = |e: &Entry| dated(e) || money(e);
    let first = rows.iter().position(counts)?;
    let mut last = first;
    for i in first + 1..rows.len() {
        if counts(&rows[i]) {
            let gap = rows[i].area.y - rows[i - 1].area.bottom();
            if gap > rows[i].area.h * 5.0 && !dated(&rows[i]) {
                break;
            }
            last = i;
        }
    }
    let both = rows[first..=last].iter().filter(|e| dated(e) && money(e)).count();
    let some = rows[first..=last].iter().filter(|e| money(e)).count();
    let days = rows[first..=last].iter().filter(|e| dated(e)).count();
    if days == 0 || some < 2 || days + some < 5 && head.is_some() || head.is_none() && both == 0 {
        return None;
    }
    let mut gaps: Vec<f32> = rows[first..=last]
        .windows(2)
        .map(|w| w[1].area.y - w[0].area.bottom())
        .collect();
    gaps.sort_by(f32::total_cmp);
    let usual = gaps.get(gaps.len() / 2).copied().unwrap_or(0.0);
    let detail = (0..cols.len())
        .filter(|c| cols[*c].role == Role::Text)
        .collect::<Vec<_>>();
    let left = detail
        .iter()
        .flat_map(|c| {
            rows[first..=last]
                .iter()
                .filter_map(|e| e.cells[*c].first().map(|s| s.area.x))
        })
        .fold(f32::MAX, f32::min);
    // Words only, below the descriptions and close to the line above.
    let plain = |e: &Entry| !counts(e) && (0..cols.len()).all(|c| cols[c].role == Role::Text || e.cells[c].is_empty());
    let follows = |a: &Entry, e: &Entry| {
        plain(e) && e.area.x > left - 3.0 && e.area.y - a.area.bottom() < (e.area.h * 1.2).max(usual * 1.25)
    };
    while last + 1 < rows.len() && follows(&rows[last], &rows[last + 1]) {
        last += 1;
    }
    rows.truncate(last + 1);
    // An entry may go on at the top of a page.
    let mut above = head;
    let start = rows[..first].iter().all(|e| {
        let near = above.is_some_and(|a| e.area.y - a.bottom() < e.area.h * 2.5);
        above = Some(e.area);
        near && plain(e) && e.area.x > left - 3.0
    });
    let rows: Vec<Entry> = rows.drain(if start { 0 } else { first }..).collect();
    let area = rows.iter().map(|e| e.area).chain(head).reduce(|a, b| union(&a, &b))?;
    // Lines drawn between the entries say where each one ends.
    let mut drawn: Vec<(f32, f32)> = vec![];
    for l in p.level.iter().filter(|l| l[0] > area.y && l[0] < area.bottom()) {
        let part = (l[2].min(area.right()) - l[1].max(area.x)).max(0.0);
        match drawn.iter_mut().find(|d| (d.0 - l[0]).abs() < 1.5) {
            Some(d) => d.1 += part,
            None => drawn.push((l[0], part)),
        }
    }
    let mut ys: Vec<f32> = drawn.into_iter().filter(|d| d.1 > area.w * 0.8).map(|d| d.0).collect();
    ys.sort_by(f32::total_cmp);
    let band = |e: &Entry| ys.partition_point(|y| *y < centre(&e.area).1);
    let ruled = ys.len() * 4 >= some * 3 && {
        let mut seen: Vec<(usize, usize)> = rows
            .iter()
            .flat_map(|e| {
                let c = (0..cols.len()).filter(|c| cols[*c].role.money() && !e.cells[*c].is_empty());
                c.map(|c| (band(e), c))
            })
            .collect();
        let n = seen.len();
        seen.sort_unstable();
        seen.dedup();
        seen.len() == n
    };
    // Some banks print the amount beside the last line of a description, most beside the first.
    let split = rows
        .iter()
        .filter(|e| dated(e) && !money(e) && detail.iter().any(|c| !e.cells[*c].is_empty()))
        .count();
    let late = split * 10 >= days.max(1) && (split > 1 || split == 1 && days < 7);
    let mut out: Vec<Entry> = vec![];
    let (mut open, mut at) = (false, usize::MAX);
    for e in rows {
        let (m, d) = (money(&e), dated(&e));
        let near = out.last().is_some_and(|a| {
            plain(&e) && e.area.x > left - 3.0 && {
                let gap = e.area.y - a.area.bottom();
                gap < (e.area.h * 1.2).max(usual * 1.25)
            }
        });
        // A balance on a line of its own belongs to the entry above it.
        let bare = m
            && !d
            && (0..cols.len()).all(|c| cols[c].role == Role::Balance || e.cells[c].is_empty())
            && out
                .last()
                .is_some_and(|a| (0..cols.len()).all(|c| cols[c].role != Role::Balance || a.cells[c].is_empty()));
        let k = band(&e);
        let joins = if ruled {
            k == at
        } else if late {
            open && !d
        } else {
            near
        } || bare;
        at = k;
        open = late && !m;
        match out.last_mut().filter(|_| joins) {
            Some(a) => a.add(e),
            None => out.push(e),
        }
    }
    let begun = out.first().is_some_and(|e| !dated(e) && (late || !money(e)));
    let open = late && out.last().is_some_and(|e| !money(e));
    let mut cols = cols;
    more_dates(&mut cols, &out);
    Some(Part {
        page,
        cols,
        head,
        xs,
        ys: between(head.into_iter().chain(out.iter().map(|r| r.area))),
        rows: out,
        area,
        follows: None,
        begun,
        open,
    })
}

/// Columns of a list without headings: a day in front, amounts behind and words between them.
fn unnamed(all: &[Line]) -> Option<Vec<Column>> {
    let lead = |l: &Line| -> Option<Area> {
        let s = l.first()?;
        (1..=s.words.len().min(4)).rev().find_map(|n| {
            let t: Vec<&str> = s.words[..n].iter().map(|w| w.0.trim()).collect();
            values::day(&t.join(" "))?;
            Some(s.words[..n].iter().fold(s.words[0].1, |a, w| union(&a, &w.1)))
        })
    };
    let rows: Vec<(&Line, Area)> = all.iter().filter_map(|l| Some((l, lead(l)?))).collect();
    let amounts = |l: &Line| -> Vec<Area> {
        l.iter()
            .skip(1)
            .filter(|s| s.text.contains(['.', ',']) && values::booked(s.text.trim()).is_some())
            .map(|s| s.area)
            .collect()
    };
    let good: Vec<&(&Line, Area)> = rows.iter().filter(|r| !amounts(r.0).is_empty()).collect();
    if good.len() < 5 {
        return None;
    }
    let date = good.iter().fold(good[0].1, |a, r| union(&a, &r.1));
    let mut money: Vec<Area> = vec![];
    for a in good.iter().flat_map(|r| amounts(r.0)) {
        match money.iter_mut().find(|m| m.x < a.right() && m.right() > a.x) {
            Some(m) => *m = union(m, &a),
            None => money.push(a),
        }
    }
    money.sort_by(|a, b| a.x.total_cmp(&b.x));
    let first = money.first()?;
    if date.right() + 8.0 > first.x || money.windows(2).any(|w| w[0].right() > w[1].x) {
        return None;
    }
    let text = Area {
        x: date.right() + 2.0,
        w: 12.0,
        ..date
    };
    let made = |role, area| Column {
        role,
        head: String::new(),
        area,
    };
    let mut v = vec![made(Role::Date, date), made(Role::Text, text)];
    v.extend(money.into_iter().map(|a| made(Role::Amount, a)));
    Some(v)
}

/// Finds the lists on every page. Those that go on over pages become one.
fn find(pages: &[PageLayout], join: bool) -> Vec<Vec<Part>> {
    let mut out: Vec<Vec<Part>> = vec![];
    for (n, p) in pages.iter().enumerate() {
        let all = lines(p.segs.iter().filter(|s| readable(s)).cloned().collect());
        let mut heads: Vec<(usize, usize, Vec<Column>)> = vec![];
        let mut i = 0;
        while i < all.len() {
            match heading(&all, i) {
                Some((c, k)) => {
                    heads.push((i, i + k, c));
                    i += k;
                }
                None => i += 1,
            }
        }
        let mut made: Vec<Part> = vec![];
        for (k, (_, from, cols)) in heads.iter().enumerate() {
            let to = heads.get(k + 1).map_or(all.len(), |h| h.0);
            let head = cols.iter().map(|c| c.area).reduce(|a, b| union(&a, &b));
            made.extend(entries(p, n, cols.clone(), head, &all[*from..to], None));
        }
        if made.is_empty() {
            let before = out
                .last()
                .and_then(|t| t.last())
                .filter(|l| l.page + 1 == n)
                .map(|l| l.cols.clone());
            let cols = before.or_else(|| unnamed(&all));
            made.extend(cols.and_then(|c| entries(p, n, c, None, &all, None)));
        }
        for part in made {
            join_up(&mut out, part, join);
        }
    }
    out
}
fn readable(s: &Seg) -> bool {
    s.turn == 0 && s.thing.is_none() && !s.words.is_empty() && !s.text.trim().is_empty()
}
/// Adds a list, or joins it with the one before.
fn join_up(out: &mut Vec<Vec<Part>>, mut part: Part, join: bool) {
    let same = |t: &Vec<Part>| {
        t.last().is_some_and(|l| {
            l.cols.len() == part.cols.len()
                && part.follows.unwrap_or_else(|| {
                    l.page + 1 == part.page
                        && l.cols
                            .iter()
                            .zip(&part.cols)
                            .all(|(a, b)| a.role.money() == b.role.money() && a.head == b.head)
                })
        })
    };
    let Some(t) = out.last_mut().filter(|t| join && same(t)) else {
        out.push(vec![part]);
        return;
    };
    let bare = part.rows[0]
        .cells
        .iter()
        .zip(&part.cols)
        .all(|(c, h)| h.role == Role::Text || c.is_empty());
    if let Some(l) = t.last_mut().filter(|l| part.begun && (l.open || bare)) {
        let first = part.rows.remove(0);
        if let Some(e) = l.rows.last_mut() {
            e.cells.iter_mut().zip(first.cells).for_each(|(a, b)| a.extend(b));
        }
    }
    t.push(part);
}

/// The columns between limits that somebody set, named by the words above them.
fn renamed(head: &[Line], xs: &[f32], area: &Area) -> Option<Vec<Column>> {
    let edges: Vec<f32> = [area.x]
        .into_iter()
        .chain(xs.iter().copied())
        .chain([area.right()])
        .collect();
    let mut cols: Vec<Column> = edges
        .windows(2)
        .map(|w| Column {
            role: Role::Text,
            head: String::new(),
            area: Area {
                x: w[0],
                y: area.y,
                w: w[1] - w[0],
                h: 1.0,
            },
        })
        .collect();
    for (t, a) in head.iter().flatten().flat_map(|s| &s.words) {
        let c = &mut cols[xs.partition_point(|x| *x <= centre(a).0)];
        if !c.head.is_empty() {
            c.head.push(' ');
        }
        c.head += t.trim();
    }
    cols.iter_mut().for_each(|c| c.role = role(&c.head));
    let some = |f: &dyn Fn(Role) -> bool| cols.iter().any(|c| f(c.role));
    (some(&|r| r == Role::Date) && some(&|r| r.money())).then_some(cols)
}
/// The list in an area that somebody marked or changed. Its column and row lines are followed.
fn given(p: &PageLayout, t: &TableArea, before: Option<&Part>) -> Option<Part> {
    let all = lines(within(&p.segs, &t.area).into_iter().filter(readable).collect());
    let named = (0..all.len().min(3)).find_map(|i| heading(&all, i).map(|(c, n)| (i, i + n, c)));
    let (head, from, found) = match named {
        Some((i, to, c)) => (&all[i..to], to, c),
        None => {
            let c = before.filter(|b| t.follows.unwrap_or(b.page + 1 == t.page));
            (&all[..0], 0, c.map(|b| b.cols.clone()).or_else(|| unnamed(&all))?)
        }
    };
    let body = &all[from..];
    let box_of = |v: &[Line]| v.iter().filter_map(|l| bounds(l)).reduce(|a, b| union(&a, &b));
    let mut xs: Vec<f32> = t.columns.iter().copied().filter(|x| x.is_finite()).collect();
    xs.sort_by(f32::total_cmp);
    let (cols, own) = if xs.is_empty() {
        (found, None)
    } else {
        let auto = limits(&found, &telling(body));
        let near = before.map(|b| &b.xs[..]).unwrap_or(&[]);
        let set = xs
            .iter()
            .map(|x| !auto.iter().chain(near).any(|a| (a - x).abs() < 1.5))
            .collect();
        let mid = |c: &Column| c.area.x + c.area.w / 2.0;
        let fits = found.len() == xs.len() + 1
            && found
                .iter()
                .enumerate()
                .all(|(i, c)| xs.partition_point(|x| *x <= mid(c)) == i);
        let cols = if fits { found } else { renamed(head, &xs, &t.area)? };
        (cols, Some((xs, set)))
    };
    let headed = box_of(head);
    let mut part = if t.rows.is_empty() {
        entries(p, t.page, cols, headed, body, own)?
    } else {
        let (xs, set) = own.unwrap_or_else(|| (limits(&cols, &telling(body)), vec![]));
        let mut ys: Vec<f32> = t.rows.iter().copied().filter(|y| y.is_finite()).collect();
        ys.sort_by(f32::total_cmp);
        let mut rows: Vec<Entry> = vec![];
        let mut last = usize::MAX;
        for l in body {
            let e = place(l, &cols, &xs, &set);
            let k = ys.partition_point(|y| *y <= centre(&e.area).1);
            match rows.last_mut().filter(|_| k == last) {
                Some(r) => r.add(e),
                None => rows.push(e),
            }
            last = k;
        }
        let has = |e: &Entry, f: &dyn Fn(Role, &str) -> bool| (0..cols.len()).any(|c| f(cols[c].role, &e.text(c)));
        let dated = |e: &Entry| has(e, &|r, t| r == Role::Date && values::day(t).is_some());
        let money = |e: &Entry| has(e, &|r, t| r.money() && values::booked(t).is_some());
        if !rows.iter().any(dated) || !rows.iter().any(money) {
            return None;
        }
        let (begun, open) = (!dated(rows.first()?), !money(rows.last()?));
        let mut cols = cols;
        more_dates(&mut cols, &rows);
        Part {
            page: t.page,
            cols,
            head: headed,
            xs,
            ys: vec![],
            rows,
            area: t.area,
            follows: None,
            begun,
            open,
        }
    };
    if !t.rows.is_empty() {
        part.ys.clone_from(&t.rows);
    }
    part.area = t.area;
    part.follows = t.follows;
    Some(part)
}
/// Statements in marked areas, and the numbers of the areas they stand in.
pub fn marked(pages: &[PageLayout], o: &TableOptions) -> (Vec<FoundTable>, Vec<usize>) {
    let (mut found, mut taken): (Vec<Vec<Part>>, _) = (vec![], vec![]);
    for (i, t) in o.areas.iter().enumerate() {
        let Some(p) = pages.get(t.page) else { continue };
        let before = found.last().and_then(|f| f.last());
        if let Some(part) = given(p, t, before) {
            taken.push(i);
            join_up(&mut found, part, o.join);
        }
    }
    (finish(found, pages, o), taken)
}

/// Which of two readings of dates such as 03/04 is meant: a day above 12 or the order of the entries tells.
fn order(days: &[Day], asked: DateOrder) -> Option<bool> {
    match asked {
        DateOrder::DayFirst => return Some(true),
        DateOrder::MonthFirst => return Some(false),
        DateOrder::Auto | DateOrder::YearFirst => {}
    }
    let open: Vec<&Day> = days.iter().filter(|d| d.open).collect();
    let (first, second) = (open.iter().any(|d| d.a > 12), open.iter().any(|d| d.b > 12));
    if first != second {
        return Some(first);
    }
    if first || open.iter().all(|d| d.a == d.b) {
        return (!first).then_some(true);
    }
    let sorted = |day_first: bool| {
        let v: Vec<(u32, u32, u32)> = open
            .iter()
            .map(|d| {
                let (m, x) = if day_first { (d.b, d.a) } else { (d.a, d.b) };
                (d.year.unwrap_or(0), m, x)
            })
            .collect();
        v.windows(2).all(|w| w[0] <= w[1]) || v.windows(2).all(|w| w[0] >= w[1])
    };
    match (sorted(true), sorted(false)) {
        (true, false) => Some(true),
        (false, true) => Some(false),
        _ => None,
    }
}

/// Full dates printed around the lists, as day numbers. They tell the year of entries that leave it out.
fn around(pages: &[PageLayout], found: &[Vec<Part>], day_first: Option<bool>) -> Vec<i64> {
    let mut v = vec![];
    for (n, p) in pages.iter().enumerate().take(3) {
        let inside = |s: &Seg| {
            found.iter().flatten().any(|t| {
                let y = centre(&s.area).1;
                t.page == n && y > t.area.y && y < t.area.bottom()
            })
        };
        for s in p.segs.iter().filter(|s| !inside(s)) {
            let w: Vec<&str> = s.text.split_whitespace().collect();
            for i in 0..w.len().min(400) {
                let hit = (1..=3).rev().filter(|k| i + k <= w.len()).find_map(|k| {
                    let t = w[i..i + k].join(" ");
                    let d = values::day(t.trim_matches([',', '.', ';', ':', '(', ')']))?;
                    d.serial(d.year?, day_first)
                });
                v.extend(hit);
            }
        }
    }
    // A date of birth or of a contract is not the time of the statement.
    let last = v.iter().copied().max().unwrap_or(0);
    v.retain(|d| last - d < 400);
    v
}

fn table(parts: Vec<Part>, pages: &[PageLayout], near: &[i64], o: &TableOptions, first: Option<bool>) -> FoundTable {
    let cols = parts[0].cols.clone();
    let nc = cols.len();
    let mut notes = vec![];
    let headed = parts[0].head.is_some();
    let again: Vec<String> = parts
        .iter()
        .skip(1)
        .filter(|p| p.head.is_some())
        .map(|p| (p.page + 1).to_string())
        .collect();
    if !again.is_empty() {
        notes.push(format!(
            "The heading printed again on page {} was left out",
            again.join(", ")
        ));
    }
    let mut cells: Vec<TableCell> = vec![];
    let put = |row, column, text: String| TableCell {
        row,
        column,
        down: 1,
        across: 1,
        text,
        ..Default::default()
    };
    if headed {
        cells.extend(cols.iter().enumerate().map(|(c, h)| put(0, c, h.head.clone())));
    }
    let base = headed as usize;
    let mut areas = vec![];
    let mut texts: Vec<Vec<String>> = vec![];
    for p in &parts {
        areas.push(TableArea {
            page: p.page,
            area: p.area,
            columns: p.xs.clone(),
            rows: p.ys.clone(),
            follows: Some(!areas.is_empty()),
        });
        texts.extend(p.rows.iter().map(|r| (0..nc).map(|c| r.text(c)).collect()));
    }
    let amount =
        |r: &[String]| (0..nc).any(|c| cols[c].role.money() && cols[c].role != Role::Balance && !r[c].is_empty());
    // The date is often printed once for all entries of a day.
    if let Some(c) = cols.iter().position(|c| c.role == Role::Date) {
        let (mut last, mut n) = (String::new(), 0);
        for r in texts.iter_mut() {
            if values::day(&r[c]).is_some() {
                last = r[c].clone();
            } else if r[c].is_empty() && !last.is_empty() && amount(r) && !values::total(&r.join(" ")) {
                r[c] = last.clone();
                n += 1;
            }
        }
        if n > 0 {
            notes.push(format!(
                "A date printed once for several entries was repeated for {n} of them"
            ));
        }
    }
    let reader = Reader::new(
        texts.iter().flat_map(|r| {
            (0..nc)
                .filter(|c| cols[*c].role.money())
                .filter_map(|c| values::booked(&r[c]).map(|b| b.core))
        }),
        o.decimal,
        o.dates,
    );
    let mut sums: Vec<Vec<Option<i128>>> = vec![vec![None; nc]; texts.len()];
    let mut made: Vec<Vec<TableCell>> = texts
        .iter()
        .enumerate()
        .map(|(y, r)| r.iter().enumerate().map(|(c, t)| put(y + base, c, t.clone())).collect())
        .collect();
    let mut guessed = false;
    for (c, col) in cols.iter().enumerate() {
        if col.role == Role::Date {
            for r in made.iter_mut() {
                let Some(d) = values::day(&r[c].text) else { continue };
                match d.year.or_else(|| d.nearest(near, first)) {
                    Some(y) if !d.open || first.is_some() || d.a == d.b => match d.serial(y, first) {
                        Some(n) => {
                            guessed |= d.year.is_none();
                            r[c].kind = CellKind::Date;
                            r[c].value = Some(n.to_string());
                            r[c].format = d.format(first);
                        }
                        None => r[c].doubt = "This is not a date in the calendar".into(),
                    },
                    Some(_) => r[c].doubt = "Day and month of this date could be the other way round".into(),
                    None => r[c].doubt = "The year of this date is not printed".into(),
                }
            }
        }
        if !col.role.money() {
            continue;
        }
        let b: Vec<Option<Booked>> = texts.iter().map(|r| values::booked(&r[c])).collect();
        let has = |m: i8| b.iter().flatten().any(|b| b.mark == m);
        let bare = b.iter().flatten().filter(|b| b.mark == 0).count();
        // Where only credits are marked, as on card statements, the other amounts are charges.
        let card = has(1) && !has(-1) && bare > 0 && col.role != Role::In;
        if card && col.role == Role::Amount {
            notes.push(format!(
                "Amounts marked as credit in “{}” were written as negative numbers",
                col.head
            ));
        }
        for (y, b) in b.into_iter().enumerate() {
            let Some(b) = b else {
                if texts[y][c].contains(|c: char| c.is_ascii_digit()) {
                    made[y][c].doubt = "This is not a single amount".into();
                }
                continue;
            };
            let turned = b.mark < 0 && col.role != Role::Out || card && b.mark > 0;
            match reader.read(&b.core) {
                values::Value::Is { kind, number, format } if kind != CellKind::Date && kind != CellKind::Percent => {
                    let less = number.starts_with('-') != (turned != b.minus);
                    let number = number.trim_start_matches('-').to_owned();
                    let zero = !number.contains(|c: char| ('1'..='9').contains(&c));
                    let number = if less && !zero { format!("-{number}") } else { number };
                    let cell = &mut made[y][c];
                    cell.format = if b.after.is_empty() {
                        format
                    } else {
                        // Shown as printed, with the mark instead of a sign.
                        let f = format!("{}\" {}\"", format.split(';').next().unwrap_or(""), b.after);
                        format!("{f};{f}")
                    };
                    sums[y][c] = values::scaled(&number);
                    cell.kind = kind;
                    cell.value = Some(number);
                }
                values::Value::Doubt(why) => made[y][c].doubt = why.into(),
                _ => {}
            }
        }
    }
    if guessed {
        notes.push("The year of the entries was taken from the dates of the statement".into());
    }
    balances(&cols, &texts, &sums, &mut made, &mut notes);
    if parts.iter().any(|p| pages[p.page].scanned) {
        notes.push("This was read from a scan, so compare every number with the page".into());
    }
    if !o.values {
        for c in made.iter_mut().flatten() {
            (c.kind, c.value, c.format) = (CellKind::Text, None, String::new());
        }
    }
    let rows = made.len() + base;
    cells.extend(made.into_iter().flatten());
    FoundTable {
        name: "Transactions".into(),
        parts: areas,
        rows,
        columns: nc,
        cells,
        notes,
    }
}

/// Follows the printed balances. They prove that every amount was read and stands in the right column.
fn balances(
    cols: &[Column],
    texts: &[Vec<String>],
    sums: &[Vec<Option<i128>>],
    made: &mut [Vec<TableCell>],
    notes: &mut Vec<String>,
) {
    let Some(at) = cols.iter().position(|c| c.role == Role::Balance) else {
        return;
    };
    let run = |down: bool| -> (usize, Vec<usize>) {
        let (mut have, mut moved): (Option<i128>, i128) = (None, 0);
        let (mut good, mut bad) = (0, vec![]);
        let rows: Vec<usize> = if down {
            (0..sums.len()).collect()
        } else {
            (0..sums.len()).rev().collect()
        };
        // Upwards, a balance stands beside the entry that led to it all the same.
        for y in rows {
            if values::total(&texts[y].join(" ")) {
                continue;
            }
            let mut any = false;
            for (c, col) in cols.iter().enumerate() {
                let Some(v) = sums[y][c] else { continue };
                any |= c != at;
                moved += match col.role {
                    Role::Out => -v.abs(),
                    Role::In | Role::Amount => v,
                    _ => 0,
                };
            }
            if let Some(b) = sums[y][at] {
                if let Some(h) = have {
                    if h + moved == b {
                        good += any as usize;
                    } else {
                        bad.push(y);
                    }
                }
                (have, moved) = (Some(b), 0);
            }
        }
        (good, bad)
    };
    let (a, b) = (run(true), run(false));
    let (good, bad) = if a.0 >= b.0 { a } else { b };
    if bad.is_empty() {
        match good {
            0 => {}
            1 => notes.push("The only balance that can be checked follows from the amounts".into()),
            n => notes.push(format!("All {n} printed balances follow from the amounts")),
        }
        return;
    }
    if bad.len() * 2 > good {
        // So many can't be printed wrong; the amounts are more likely in the wrong columns.
        notes.push(format!(
            "{} of {} printed balances do not follow from the amounts, so check that every amount stands in the right column",
            bad.len(),
            bad.len() + good
        ));
        return;
    }
    for y in &bad {
        made[*y][at].doubt = "This balance does not follow from the amounts".into();
    }
    notes.push(format!(
        "{} of {} printed balances do not follow from the amounts",
        bad.len(),
        bad.len() + good
    ));
}

/// The lists of a document, and where they stand.
pub fn collect(pages: &[PageLayout], o: &TableOptions) -> Vec<FoundTable> {
    finish(find(pages, o.join), pages, o)
}
fn finish(found: Vec<Vec<Part>>, pages: &[PageLayout], o: &TableOptions) -> Vec<FoundTable> {
    let days: Vec<Day> = found
        .iter()
        .flatten()
        .flat_map(|p| {
            let c = p.cols.iter().position(|c| c.role == Role::Date);
            p.rows.iter().filter_map(move |r| values::day(&r.text(c?)))
        })
        .collect();
    let first = order(&days, o.dates);
    let near = around(pages, &found, first);
    let mut out: Vec<FoundTable> = found.into_iter().map(|p| table(p, pages, &near, o, first)).collect();
    if out.len() > 1 {
        for (n, t) in out.iter_mut().enumerate().skip(1) {
            t.name = format!("Transactions ({})", n + 1);
        }
    }
    out
}
