//! Tables: finding their columns and rows, joining them over pages, and what each cell means.
use crate::{
    layout::{Block, PageLayout, Span},
    scene::{centre, inside, shared, Seg},
    values::{Reader, Value},
};
use ff_core::{Area, CellKind, FoundTable, TableArea, TableCell, TableOptions};
use ff_pdf::render::union;

#[derive(Debug, Clone, Default)]
pub struct GridCell {
    pub row: usize,
    pub col: usize,
    pub down: usize,
    pub across: usize,
    pub spans: Vec<Span>,
    /// Where its text stands; empty for an empty cell.
    pub area: Option<Area>,
    /// Background colour.
    pub fill: Option<String>,
    pub doubt: &'static str,
}
impl GridCell {
    pub fn text(&self) -> String {
        let t: String = self.spans.iter().map(|s| s.text.as_str()).collect();
        t.split_whitespace().collect::<Vec<_>>().join(" ")
    }
    pub fn bold(&self) -> bool {
        !self.spans.is_empty() && self.spans.iter().all(|s| s.bold)
    }
}
#[derive(Debug, Clone, Default)]
pub struct Grid {
    pub area: Area,
    /// Every column edge, the outer ones included.
    pub xs: Vec<f32>,
    pub ys: Vec<f32>,
    pub cells: Vec<GridCell>,
    pub ruled: bool,
}
impl Grid {
    pub fn cols(&self) -> usize {
        self.xs.len().saturating_sub(1)
    }
    pub fn rows(&self) -> usize {
        self.ys.len().saturating_sub(1)
    }
    pub fn table(&self) -> Vec<Vec<String>> {
        let mut v = vec![vec![String::new(); self.cols()]; self.rows()];
        for c in &self.cells {
            v[c.row][c.col] = c.text();
        }
        v
    }
    fn part(&self, page: usize) -> TableArea {
        let inner = |v: &[f32]| v.get(1..v.len().saturating_sub(1)).unwrap_or(&[]).to_vec();
        TableArea {
            page,
            area: self.area,
            columns: inner(&self.xs),
            rows: inner(&self.ys),
            follows: Some(false),
        }
    }
}

/// Lines at the same height become one, with their stretches joined.
fn merged(lines: &[[f32; 3]]) -> Vec<[f32; 3]> {
    let mut v: Vec<[f32; 3]> = lines.to_vec();
    v.sort_by(|a, b| a[0].total_cmp(&b[0]));
    let mut out: Vec<[f32; 3]> = vec![];
    let mut from = 0;
    while from < v.len() {
        let mut to = from + 1;
        while to < v.len() && v[to][0] - v[from][0] < 2.6 {
            to += 1;
        }
        let at = v[from..to].iter().map(|l| l[0]).sum::<f32>() / (to - from) as f32;
        let mut part = v[from..to].to_vec();
        part.sort_by(|a, b| a[1].total_cmp(&b[1]));
        let start = out.len();
        for l in part {
            match out[start..].last_mut() {
                Some(o) if l[1] <= o[2] + 3.0 => o[2] = o[2].max(l[2]),
                _ => out.push([at, l[1], l[2]]),
            }
        }
        from = to;
    }
    out.retain(|l| l[2] - l[1] > 7.0);
    out
}

/// Tables drawn with lines. Lines that are missing between cells mark merged cells.
pub fn ruled(level: &[[f32; 3]], upright: &[[f32; 3]], segs: &[Seg]) -> Vec<Grid> {
    let (h, v) = (merged(level), merged(upright));
    if h.len() < 2 || v.is_empty() || h.len() * v.len() > 4_000_000 {
        return vec![];
    }
    // Lines that touch belong together.
    let mut group: Vec<usize> = (0..h.len() + v.len()).collect();
    fn root(g: &mut [usize], mut i: usize) -> usize {
        while g[i] != i {
            g[i] = g[g[i]];
            i = g[i];
        }
        i
    }
    for (i, a) in h.iter().enumerate() {
        for (k, b) in v.iter().enumerate() {
            if b[0] > a[1] - 3.0 && b[0] < a[2] + 3.0 && a[0] > b[1] - 3.0 && a[0] < b[2] + 3.0 {
                let (x, y) = (root(&mut group, i), root(&mut group, h.len() + k));
                group[x] = y;
            }
        }
    }
    let mut roots: Vec<usize> = (0..group.len()).map(|i| root(&mut group, i)).collect();
    let of = roots.clone();
    roots.sort_unstable();
    roots.dedup();
    let near = |v: &mut Vec<f32>| {
        v.sort_by(f32::total_cmp);
        v.dedup_by(|a, b| *a - *b < 3.0);
    };
    let mut out = vec![];
    for r in roots {
        let hs: Vec<_> = (0..h.len()).filter(|i| of[*i] == r).map(|i| h[i]).collect();
        let vs: Vec<_> = (0..v.len()).filter(|i| of[h.len() + i] == r).map(|i| v[i]).collect();
        if hs.len() < 2 || vs.is_empty() {
            continue;
        }
        let mut xs: Vec<f32> = vs.iter().map(|l| l[0]).collect();
        let mut ys: Vec<f32> = hs.iter().map(|l| l[0]).collect();
        near(&mut xs);
        near(&mut ys);
        // A table may be open at its sides.
        let (l, r) = hs
            .iter()
            .fold((f32::MAX, 0.0f32), |a, l| (a.0.min(l[1]), a.1.max(l[2])));
        if l < xs[0] - 8.0 {
            xs.insert(0, l);
        }
        if r > xs[xs.len() - 1] + 8.0 {
            xs.push(r);
        }
        let (nx, ny) = (xs.len() - 1, ys.len() - 1);
        if nx * ny < 2 || nx > 400 || nx * ny > 60_000 {
            continue;
        }
        let covers = |ls: &[[f32; 3]], at: f32, a: f32, b: f32| {
            let hit: f32 = ls
                .iter()
                .filter(|l| (l[0] - at).abs() < 3.5)
                .map(|l| (l[2].min(b) - l[1].max(a)).max(0.0))
                .sum();
            hit > (b - a) * 0.55
        };
        let mut own: Vec<usize> = (0..nx * ny).collect();
        for y in 0..ny {
            for x in 0..nx {
                let i = y * nx + x;
                if x + 1 < nx && !covers(&vs, xs[x + 1], ys[y], ys[y + 1]) {
                    let (a, b) = (root(&mut own, i), root(&mut own, i + 1));
                    own[a.max(b)] = a.min(b);
                }
                if y + 1 < ny && !covers(&hs, ys[y + 1], xs[x], xs[x + 1]) {
                    let (a, b) = (root(&mut own, i), root(&mut own, i + nx));
                    own[a.max(b)] = a.min(b);
                }
            }
        }
        let own: Vec<usize> = (0..nx * ny).map(|i| root(&mut own, i)).collect();
        let mut boxes: std::collections::BTreeMap<usize, [usize; 5]> = Default::default();
        for (i, o) in own.iter().enumerate() {
            let (x, y) = (i % nx, i / nx);
            let b = boxes.entry(*o).or_insert([x, y, x, y, 0]);
            *b = [b[0].min(x), b[1].min(y), b[2].max(x), b[3].max(y), b[4] + 1];
        }
        let mut cells = vec![];
        for (o, b) in &boxes {
            let whole = (b[2] - b[0] + 1) * (b[3] - b[1] + 1) == b[4];
            if whole {
                cells.push(GridCell {
                    row: b[1],
                    col: b[0],
                    down: b[3] - b[1] + 1,
                    across: b[2] - b[0] + 1,
                    ..Default::default()
                });
            } else {
                cells.extend((0..nx * ny).filter(|i| own[*i] == *o).map(|i| GridCell {
                    row: i / nx,
                    col: i % nx,
                    down: 1,
                    across: 1,
                    ..Default::default()
                }));
            }
        }
        let mut g = Grid {
            area: Area {
                x: xs[0],
                y: ys[0],
                w: xs[nx] - xs[0],
                h: ys[ny] - ys[0],
            },
            xs,
            ys,
            cells,
            ruled: true,
        };
        g.part_cells(segs);
        g.fill(segs);
        let full = g.cells.iter().filter(|c| !c.spans.is_empty()).count();
        // Lines without words are a drawing.
        if full >= 2 && full * 6 >= g.cells.len() {
            g.tidy();
            out.push(g);
        }
    }
    // A table inside a cell of another one stays with the outer one.
    let all: Vec<Area> = out.iter().map(|g| g.area).collect();
    let mut i = 0;
    out.retain(|g| {
        i += 1;
        !all.iter().enumerate().any(|(k, a)| {
            k != i - 1 && shared(a, &g.area) > g.area.w * g.area.h * 0.9 && a.w * a.h > g.area.w * g.area.h
        })
    });
    out
}

impl Grid {
    /// Parts a cell that lacks its upright lines when the words in it plainly stand in separate columns, as
    /// they do in a heading on a painted band.
    fn part_cells(&mut self, segs: &[Seg]) {
        let mut parted = vec![];
        for c in &mut self.cells {
            if c.down != 1 || c.across < 2 {
                continue;
            }
            let area = Area {
                x: self.xs[c.col],
                y: self.ys[c.row],
                w: self.xs[c.col + c.across] - self.xs[c.col],
                h: self.ys[c.row + 1] - self.ys[c.row],
            };
            let words: Vec<(Area, f32)> = segs
                .iter()
                .filter(|s| s.turn == 0 && s.thing.is_none())
                .flat_map(|s| s.words.iter().map(|w| (w.1, s.size)))
                .filter(|w| {
                    let (x, y) = centre(&w.0);
                    inside(&area, x, y)
                })
                .collect();
            let clear = |edge: f32| {
                let before = words.iter().filter(|w| centre(&w.0).0 < edge);
                let after = words.iter().filter(|w| centre(&w.0).0 >= edge);
                let left = before.map(|w| w.0.right()).fold(f32::MIN, f32::max);
                let right = after.map(|w| w.0.x).fold(f32::MAX, f32::min);
                let size = words.iter().map(|w| w.1).fold(0.0, f32::max);
                left <= edge + 0.5 && right >= edge - 0.5 && right - left > size * 0.6
            };
            let cuts: Vec<usize> = (c.col + 1..c.col + c.across).filter(|i| clear(self.xs[*i])).collect();
            let ends: Vec<usize> = cuts.iter().copied().chain([c.col + c.across]).collect();
            let mut from = c.col;
            let used = ends
                .iter()
                .filter(|to| {
                    let (l, r) = (self.xs[from], self.xs[**to]);
                    from = **to;
                    words.iter().any(|w| (l..r).contains(&centre(&w.0).0))
                })
                .count();
            // A label that has its room to itself stays as wide as it is.
            if used < 2 {
                continue;
            }
            c.across = cuts[0] - c.col;
            parted.extend(cuts.iter().zip(&ends[1..]).map(|(a, b)| GridCell {
                row: c.row,
                col: *a,
                down: 1,
                across: b - a,
                ..Default::default()
            }));
        }
        self.cells.extend(parted);
        self.cells.sort_by_key(|c| (c.row, c.col));
    }
    /// Puts every word into the cell that holds its centre.
    pub(crate) fn fill(&mut self, segs: &[Seg]) {
        let (nx, ny) = (self.cols(), self.rows());
        if nx == 0 || ny == 0 {
            return;
        }
        let mut at = vec![usize::MAX; nx * ny];
        for (i, c) in self.cells.iter().enumerate() {
            let (y_to, x_to) = ((c.row + c.down).min(ny), (c.col + c.across).min(nx));
            for y in c.row.min(ny)..y_to {
                for x in c.col.min(nx)..x_to {
                    at[y * nx + x] = i;
                }
            }
        }
        // A grid from joined pieces can have a gap without a cell of its own. Give it one so no
        // word inside the table is dropped.
        for (cell, slot) in at.iter_mut().enumerate() {
            if *slot == usize::MAX {
                let id = self.cells.len();
                self.cells.push(GridCell {
                    row: cell / nx,
                    col: cell % nx,
                    down: 1,
                    across: 1,
                    ..Default::default()
                });
                *slot = id;
            }
        }
        let mut got: Vec<Vec<Seg>> = vec![vec![]; self.cells.len()];
        for s in segs.iter().filter(|s| s.turn == 0 && s.thing.is_none()) {
            if shared(&s.area, &self.area) <= 0.0 {
                continue;
            }
            let fallback = [(s.text.clone(), s.area)];
            let words: &[(String, Area)] = if s.words.is_empty() { &fallback } else { &s.words };
            let mut last = usize::MAX;
            for (n, (t, a)) in words.iter().enumerate() {
                let (x, y) = centre(a);
                if !inside(&self.area, x, y) {
                    last = usize::MAX;
                    continue;
                }
                let col = self.xs[1..nx].partition_point(|e| *e <= x).min(nx - 1);
                let row = self.ys[1..ny].partition_point(|e| *e <= y).min(ny - 1);
                let k = at[row * nx + col];
                let Some(c) = self.cells.get_mut(k) else { continue };
                let (l, r) = (self.xs[c.col], self.xs[(c.col + c.across).min(nx)]);
                let tol = 0.2 * a.w.max(2.0);
                if (c.col > 0 && a.x < l - tol) || (c.col + c.across < nx && a.right() > r + tol) {
                    c.doubt = "A column line runs through this word";
                }
                match got[k].last_mut().filter(|_| last == k) {
                    Some(p) => {
                        p.text.push(' ');
                        p.text += t;
                        p.area = union(&p.area, a);
                        p.words.push((t.clone(), *a));
                    }
                    None => got[k].push(Seg {
                        text: if n == 0 && s.text.starts_with(' ') {
                            format!(" {t}")
                        } else {
                            t.clone()
                        },
                        area: *a,
                        words: vec![(t.clone(), *a)],
                        ..s.clone()
                    }),
                }
                last = k;
            }
        }
        for (c, segs) in self.cells.iter_mut().zip(got) {
            let Some(first) = segs.first() else { continue };
            c.area = Some(segs.iter().fold(first.area, |a, s| union(&a, &s.area)));
            c.spans = crate::layout::cell_text(segs);
        }
    }
    /// Drops rows and columns that exist only because of double lines or empty margins.
    fn tidy(&mut self) {
        for across in [true, false] {
            let mut i = 0;
            while i + 1 < if across { self.xs.len() } else { self.ys.len() } {
                let n = if across { self.cols() } else { self.rows() };
                let e = if across { &self.xs } else { &self.ys };
                let thin = e[i + 1] - e[i] < 6.0;
                let used = self.cells.iter().any(|c| {
                    let (a, k) = if across { (c.col, c.across) } else { (c.row, c.down) };
                    a <= i && i < a + k && (k == 1 && !c.spans.is_empty())
                });
                if !thin || used || n < 2 {
                    i += 1;
                    continue;
                }
                if across {
                    self.xs.remove(if i == 0 { 0 } else { i + 1 });
                } else {
                    self.ys.remove(if i == 0 { 0 } else { i + 1 });
                }
                self.cells.retain_mut(|c| {
                    let (a, k) = if across {
                        (&mut c.col, &mut c.across)
                    } else {
                        (&mut c.row, &mut c.down)
                    };
                    if *a <= i && i < *a + *k {
                        *k -= 1;
                    } else if *a > i {
                        *a -= 1;
                    }
                    *k > 0
                });
            }
        }
    }
    /// Rows whose text goes on from the row above join it, whether the wrapped line is tighter than a
    /// row or simply sits under some of its columns. A row with its own first-column text stays a row.
    pub(crate) fn wrap(&mut self) {
        let n = self.rows();
        if self.ruled || n < 3 {
            return;
        }
        let tops: Vec<(f32, f32)> = (0..n)
            .map(|r| {
                let a = self.cells.iter().filter(|c| c.row == r).filter_map(|c| c.area);
                a.fold((f32::MAX, 0.0f32), |t, a| (t.0.min(a.y), t.1.max(a.bottom())))
            })
            .collect();
        let mut gaps: Vec<f32> = tops.windows(2).map(|w| w[1].0 - w[0].1).collect();
        let step = gaps.clone();
        gaps.sort_by(f32::total_cmp);
        let wide = gaps[gaps.len() * 3 / 4];
        for r in (1..n).rev() {
            let row: Vec<&GridCell> = self
                .cells
                .iter()
                .filter(|c| c.row == r && !c.spans.is_empty())
                .collect();
            if row.is_empty() || row.iter().any(|c| c.down > 1) {
                continue;
            }
            // With centred cells the first line of a long description sits above
            // its reference and amount. Compare the original spacing on both sides
            // before attaching it to the preceding item.
            let leading = r < step.len()
                && step[r] + 1.5 < step[r - 1]
                && step[r] < (tops[r].1 - tops[r].0) * 0.85
                && row
                    .iter()
                    .all(|c| c.col > 0 && c.text().chars().any(char::is_alphabetic))
                && self
                    .cells
                    .iter()
                    .any(|c| c.row == r + 1 && c.col == 0 && !c.spans.is_empty())
                && row.iter().all(|c| {
                    self.cells
                        .iter()
                        .any(|a| a.row == r + 1 && a.col == c.col && a.across == c.across && a.down == 1)
                });
            if leading {
                self.fold_line(r, r + 1);
                continue;
            }
            let above_cells: Vec<&GridCell> = self
                .cells
                .iter()
                .filter(|c| c.row == r - 1 && !c.spans.is_empty())
                .collect();
            let above = |c: &GridCell| above_cells.iter().any(|a| a.col == c.col && a.across == c.across);
            if !row.iter().all(|c| above(c)) {
                continue;
            }
            let columns = |cells: &[&GridCell]| {
                let mut v: Vec<(usize, usize)> = cells.iter().map(|c| (c.col, c.across)).collect();
                v.sort_unstable();
                v.dedup();
                v
            };
            let fewer = columns(&row).len() < columns(&above_cells).len();
            let first_column = row.iter().any(|c| c.col == 0);
            let first = row.iter().all(|c| c.col > 0) || row.len() == 1;
            let figure = row.iter().any(|c| {
                let t = c.text();
                t.chars().any(|c| c.is_ascii_digit()) && !t.chars().any(char::is_alphabetic)
            });
            let close = step[r - 1] < wide * 0.6 && step[r - 1] < wide - 2.0;
            // A line under the first row may be a wrapped heading, but on a page that begins
            // with a repeated heading it is more often the end of a row from the page before.
            let wrapped_under = r > 1 && fewer && !first_column && !figure && step[r - 1] <= wide * 1.25 + 1.0;
            if figure || !(close && first || wrapped_under) {
                continue;
            }
            self.fold_line(r, r - 1);
        }
    }

    fn fold_line(&mut self, row: usize, into: usize) {
        let moved: Vec<GridCell> = self
            .cells
            .iter()
            .filter(|c| c.row == row && !c.spans.is_empty())
            .cloned()
            .collect();
        self.cells.retain(|c| c.row != row);
        for mut m in moved {
            if let Some(a) = self.cells.iter_mut().find(|a| a.row == into && a.col == m.col) {
                if row < into {
                    std::mem::swap(&mut a.spans, &mut m.spans);
                }
                if let Some(l) = a.spans.last_mut().filter(|_| !m.spans.is_empty()) {
                    l.text.push(' ');
                }
                a.spans.extend(m.spans);
                if let Some(area) = m.area {
                    a.area = Some(a.area.map_or(area, |b| union(&b, &area)));
                }
                if a.doubt.is_empty() {
                    a.doubt = m.doubt;
                }
            }
        }
        // A vertical merge crossing the removed line shrinks as well. Otherwise
        // Word treats the first cell of the next item as an empty continuation.
        for c in &mut self.cells {
            if c.row > row {
                c.row -= 1;
            } else if c.row + c.down > row {
                c.down -= 1;
            }
        }
        self.ys.remove(row.max(into));
    }
}

/// Columns that hold the middle of the words on a line.
fn column_words(xs: &[f32], segs: &[&Seg]) -> Option<usize> {
    if xs.len() < 2 {
        return None;
    }
    let (left, right) = (xs[0], xs[xs.len() - 1]);
    let mut used = std::collections::BTreeSet::new();
    for (_, a) in segs.iter().flat_map(|s| &s.words) {
        let x = centre(a).0;
        if x < left - a.w * 0.35 || x > right + a.w * 0.35 {
            return None;
        }
        used.insert(xs[1..xs.len() - 1].partition_point(|e| *e <= x));
    }
    Some(used.len())
}

/// Columns that hold the middle of a heading word. Larger and bold letters may pass over a column line,
/// which is marked on the cell instead of leaving the whole heading out.
fn header_columns(xs: &[f32], segs: &[&Seg]) -> Option<usize> {
    (xs.len() >= 3).then_some(())?;
    column_words(xs, segs).filter(|n| *n >= 2)
}

fn row_height(g: &Grid) -> f32 {
    g.ys.windows(2).map(|w| (w[1] - w[0]).abs()).fold(6.0f32, f32::max)
}

/// Striped tables paint bands, and gaps between the bands split one table into several. Same columns
/// with a small gap belong to one table; a gap that holds a row keeps its height as a row.
fn merge_striped(grids: Vec<Grid>, flat: &[&Seg], painted: &[Area]) -> Vec<Grid> {
    let mut out: Vec<Grid> = vec![];
    for g in grids {
        // Interleaved bands on the other side of a gutter belong to a different
        // table. Stop at the first overlapping grid so we never jump over one.
        if let Some(a) = out
            .iter_mut()
            .rev()
            .find(|a| a.area.x < g.area.right() && g.area.x < a.area.right())
        {
            if can_merge(a, &g, flat, painted) {
                join_grid(a, g, flat);
                continue;
            }
        }
        out.push(g);
    }
    out
}
fn can_merge(a: &Grid, b: &Grid, flat: &[&Seg], painted: &[Area]) -> bool {
    if a.cols() != b.cols() || a.xs.len() != b.xs.len() || a.xs.len() < 2 {
        return false;
    }
    let on = |g: &Grid| {
        let cover: f32 = painted.iter().map(|f| shared(f, &g.area)).sum();
        cover > g.area.w * g.area.h * 0.05
    };
    if !on(a) || !on(b) {
        return false;
    }
    if !a.xs.iter().zip(&b.xs).all(|(x, y)| (x - y).abs() < 3.0) {
        return false;
    }
    let (Some(&bottom), Some(&top)) = (a.ys.last(), b.ys.first()) else {
        return false;
    };
    let gap = top - bottom;
    if gap < -1.5 {
        return false;
    }
    if gap <= 6.0 {
        return true;
    }
    let height = row_height(a).max(row_height(b));
    if gap > (height * 3.0).max(12.0) {
        return false;
    }
    let mut reference = None;
    let mut occupied = false;
    for s in flat {
        let (x, y) = centre(&s.area);
        if y <= bottom || y >= top || x < a.area.x || x > a.area.right() {
            continue;
        }
        occupied = true;
        // A tall unpainted stripe may contain several lines of description,
        // but two distinct references cannot safely share one row.
        if x < a.xs[1] {
            if reference.is_some_and(|at: f32| (at - y).abs() > s.area.h * 0.6) {
                return false;
            }
            reference = Some(y);
        }
    }
    occupied && (gap <= (height * 1.9).max(12.0) || reference.is_some())
}
fn grid_area(g: &Grid) -> Area {
    Area {
        x: g.xs[0],
        y: g.ys[0],
        w: g.xs[g.xs.len() - 1] - g.xs[0],
        h: g.ys[g.ys.len() - 1] - g.ys[0],
    }
}
fn join_grid(a: &mut Grid, b: Grid, flat: &[&Seg]) {
    let rows = a.rows();
    let bottom = *a.ys.last().unwrap_or(&0.0);
    let top = b.ys.first().copied().unwrap_or(bottom);
    let has_row = top > bottom + 0.5
        && flat.iter().any(|s| {
            let (x, y) = centre(&s.area);
            y > bottom - 0.5 && y < top + 0.5 && x >= a.xs[0] - 4.0 && x <= a.xs[a.xs.len() - 1] + 4.0
        });
    if has_row {
        let shift = rows + 1;
        for row in rows..shift {
            for col in 0..a.cols() {
                a.cells.push(GridCell {
                    row,
                    col,
                    down: 1,
                    across: 1,
                    ..Default::default()
                });
            }
        }
        a.ys.extend(b.ys.iter().copied());
        a.cells.extend(b.cells.into_iter().map(|mut c| {
            c.row += shift;
            c
        }));
        a.area = grid_area(a);
        let words: Vec<Seg> = flat
            .iter()
            .filter(|s| {
                let (x, y) = centre(&s.area);
                y >= bottom && y < top && inside(&a.area, x, y)
            })
            .map(|s| (*s).clone())
            .collect();
        a.fill(&words);
    } else {
        a.ys.extend(b.ys.iter().skip(1).copied());
        a.cells.extend(b.cells.into_iter().map(|mut c| {
            c.row += rows;
            c
        }));
    }
    a.area = grid_area(a);
}

/// Joins a heading row on a painted band to the rows under it. The band often stands a little apart from
/// them, or has the only lines of the table, so the heading would be read as running text or as a table of
/// its own, and be left out of what is written.
pub fn headed(mut grids: Vec<Grid>, fills: &[(Area, String)], segs: &[Seg]) -> Vec<Grid> {
    let flat: Vec<&Seg> = segs.iter().filter(|s| s.turn == 0 && s.thing.is_none()).collect();
    let painted: Vec<Area> = fills
        .iter()
        .filter(|f| !f.1.eq_ignore_ascii_case("#ffffff"))
        .map(|f| f.0)
        .collect();
    let inside_of = |a: &Area, s: &Seg| {
        let (x, y) = centre(&s.area);
        inside(a, x, y)
    };
    let mostly_painted = |g: &Grid| {
        let on: f32 = painted.iter().map(|f| shared(f, &g.area)).sum();
        on > g.area.w * g.area.h * 0.6
    };
    let banded = |g: &Grid| {
        g.rows() == 1 && g.cols() > 1 && g.cells.iter().filter(|c| !c.spans.is_empty()).count() > 1 && mostly_painted(g)
    };
    // Bands painted one above another have edges at their ends only, which makes them a table of one column.
    // Where the words on them plainly stand in several, they are a heading, to be read with the rows under it.
    grids.retain(|g| {
        let words = || {
            let on = flat.iter().copied().filter(|s| inside_of(&g.area, s));
            crate::layout::lines(on.cloned().collect())
        };
        let apart = |l: &Line| l.windows(2).any(|w| w[1].area.x - w[0].area.right() > w[1].size * 2.0);
        g.cols() > 1 || !mostly_painted(g) || !words().iter().any(apart)
    });
    grids.sort_by(|a, b| a.area.y.total_cmp(&b.area.y));
    grids = merge_striped(grids, &flat, &painted);
    // A heading with lines of its own, standing just above lines with the same columns.
    let mut i = 0;
    while i < grids.len() {
        let below = banded(&grids[i])
            .then(|| {
                let g = &grids[i];
                (i + 1..grids.len()).find(|k| {
                    let b = &grids[*k];
                    let gap = b.area.y - g.area.bottom();
                    (-3.0..g.area.h).contains(&gap)
                        && b.cols() == g.cols()
                        && b.xs.iter().zip(&g.xs).all(|(a, b)| (a - b).abs() < 8.0)
                })
            })
            .flatten();
        let Some(k) = below else {
            i += 1;
            continue;
        };
        let top = grids.remove(i);
        let b = &mut grids[k - 1];
        b.cells.iter_mut().for_each(|c| c.row += 1);
        b.cells.splice(0..0, top.cells);
        b.ys.insert(0, top.ys[0]);
        b.area = union(&b.area, &top.area);
    }
    // A heading on a painted band above a table with lines.
    let all: Vec<Area> = grids.iter().map(|g| g.area).collect();
    for g in grids.iter_mut().filter(|g| g.rows() > 1 && g.cols() > 1) {
        let near: Vec<&Area> = painted
            .iter()
            .filter(|f| {
                let gap = g.area.y - f.bottom();
                (-3.0..f.h).contains(&gap) && f.h < 60.0 && f.x > g.area.x - 12.0 && f.right() < g.area.right() + 12.0
            })
            .collect();
        let Some(first) = near.first() else { continue };
        let band = near.iter().fold(**first, |a, f| union(&a, f));
        if band.w < g.area.w * 0.9 || all.iter().any(|a| *a != g.area && shared(a, &band) > 0.0) {
            continue;
        }
        let top = g.ys[0];
        let words: Vec<&Seg> = flat
            .iter()
            .copied()
            .filter(|s| inside_of(&band, s) && centre(&s.area).1 < top)
            .collect();
        if header_columns(&g.xs, &words).is_none() {
            continue;
        }
        g.cells.iter_mut().for_each(|c| c.row += 1);
        g.cells.splice(
            0..0,
            (0..g.xs.len() - 1).map(|col| GridCell {
                col,
                down: 1,
                across: 1,
                ..Default::default()
            }),
        );
        g.ys.insert(0, band.y.min(top - 1.0));
        g.area = union(&g.area, &band);
        g.fill(&words.into_iter().cloned().collect::<Vec<_>>());
    }
    // A heading with lines of its own above rows that have none, and the plain rows around painted
    // stripes that have no lines of their own.
    let all: Vec<Area> = grids.iter().map(|g| g.area).collect();
    let striped = |g: &Grid| {
        let on: f32 = painted.iter().map(|f| shared(f, &g.area)).sum();
        on > g.area.w * g.area.h * 0.15
    };
    for g in grids
        .iter_mut()
        .filter(|g| g.cols() > 1 && (g.rows() <= 4 && mostly_painted(g) || striped(g)))
    {
        let under: Vec<Seg> = flat
            .iter()
            .copied()
            .filter(|s| {
                let (x, y) = centre(&s.area);
                y > g.area.bottom() && x > g.area.x && x < g.area.right() && !all.iter().any(|a| inside(a, x, y))
            })
            .cloned()
            .collect();
        let listed = crate::layout::lines(under);
        let mut found: Vec<Area> = vec![];
        let mut words = vec![];
        for (k, line) in listed.iter().enumerate() {
            let area = line_box(line);
            let last = found.last().copied().unwrap_or(g.area);
            if area.y - last.bottom() > area.h * 2.2 {
                break;
            }
            let parts: Vec<&Seg> = line.iter().collect();
            let used = column_words(&g.xs, &parts);
            let multi = used.is_some_and(|n| n >= 2);
            let next_multi = listed.get(k + 1).is_some_and(|next| {
                let na = line_box(next);
                na.y - area.bottom() <= na.h * 2.2 && {
                    let parts: Vec<&Seg> = next.iter().collect();
                    column_words(&g.xs, &parts).is_some_and(|n| n >= 2)
                }
            });
            let continuation = used.is_some() && parts.len() == 1 && {
                let close = area.y - last.bottom() < area.h * 1.2;
                next_multi || close && !found.is_empty()
            };
            if !multi && !continuation {
                break;
            }
            found.push(area);
            words.extend(line.iter().cloned());
        }
        let ruled = g.ruled;
        if let Some(end) = found.last().map(Area::bottom) {
            let cols = g.cols();
            let base = g.rows();
            let edges = found.windows(2).map(|w| (w[0].bottom() + w[1].y) / 2.0);
            g.ys.extend(edges.chain([end]));
            g.cells.extend((0..found.len() * cols).map(|i| GridCell {
                row: i / cols + base,
                col: i % cols,
                down: 1,
                across: 1,
                ..Default::default()
            }));
            g.area.h = end - g.area.y;
            g.fill(&words);
            g.ruled = false;
            g.wrap();
            g.ruled = ruled;
        }

        // Plain rows or a painted heading that stand just above the first band have no lines of
        // their own either. Take the connected multi-column rows from the top down.
        let over: Vec<Seg> = flat
            .iter()
            .copied()
            .filter(|s| {
                let (x, y) = centre(&s.area);
                y < g.area.y && x > g.area.x && x < g.area.right() && !all.iter().any(|a| inside(a, x, y))
            })
            .cloned()
            .collect();
        let listed = crate::layout::lines(over);
        let mut above: Vec<(Area, f32, Vec<Seg>)> = vec![];
        let mut limit = g.area.y;
        for line in listed.into_iter().rev() {
            let parts: Vec<&Seg> = line.iter().collect();
            if parts.is_empty() {
                continue;
            }
            let area = line_box(&line);
            if area.bottom() > limit + 2.0 {
                continue;
            }
            if column_words(&g.xs, &parts).is_none_or(|n| n < 2) {
                break;
            }
            let band = painted
                .iter()
                .filter(|f| {
                    let (x, y) = centre(&area);
                    inside(f, x, y) || shared(f, &area) > area.w * area.h * 0.5
                })
                .max_by(|a, b| a.h.total_cmp(&b.h));
            let anchor = band.map_or(area.bottom(), |f| f.bottom().max(area.bottom()));
            let height = band.map_or(area.h, |f| f.h.max(area.h));
            if limit - anchor > (area.h * 2.2).max(height * 1.6) {
                break;
            }
            limit = band.map_or(area.y, |f| f.y.min(area.y));
            above.push((area, limit, line));
        }
        if !above.is_empty() {
            above.reverse();
            let count = above.len();
            let mut ys: Vec<f32> = vec![above[0].1];
            for w in above.windows(2) {
                ys.push((w[0].0.bottom() + w[1].0.y) / 2.0);
            }
            for c in &mut g.cells {
                c.row += count;
            }
            let cols = g.cols();
            for row in 0..count {
                for col in 0..cols {
                    g.cells.push(GridCell {
                        row,
                        col,
                        down: 1,
                        across: 1,
                        ..Default::default()
                    });
                }
            }
            g.ys.splice(0..0, ys);
            g.area = grid_area(g);
            let words: Vec<Seg> = above.into_iter().flat_map(|(_, _, l)| l).collect();
            g.fill(&words);
            g.ruled = false;
            g.wrap();
            g.ruled = ruled;
        }
    }
    grids
}

/// One line of text of a possible table: its pieces from the left.
pub type Line = Vec<Seg>;
fn line_box(l: &Line) -> Area {
    l.iter().skip(1).fold(l[0].area, |a, s| union(&a, &s.area))
}

/// A heading set to the left over numbers set to the right looks like two columns: one that only the
/// heading uses, beside one that everything but the heading uses. They are one.
fn split_heading(cols: &mut Vec<(f32, f32)>, lines: &[&Line]) {
    let Some((head, body)) = lines.split_first() else {
        return;
    };
    if body.len() < 2 || !head.iter().all(|s| s.look.bold) {
        return;
    }
    let holds = |l: &Line, c: (f32, f32)| l.iter().any(|s| s.area.x < c.1 && s.area.right() > c.0);
    let mut i = 0;
    while i + 1 < cols.len() {
        let (a, b) = (cols[i], cols[i + 1]);
        let apart = |h: (f32, f32), o: (f32, f32)| {
            holds(head, h)
                && !holds(head, o)
                && body.iter().all(|l| !holds(l, h))
                && body.iter().filter(|l| holds(l, o)).count() * 2 > body.len()
        };
        if apart(a, b) || apart(b, a) {
            cols[i].1 = b.1;
            cols.remove(i + 1);
        }
        i += 1;
    }
}

/// Builds a table from lines whose pieces stand under each other. `edges` are column limits set by hand.
pub fn aligned(lines: &[Line], edges: Option<&[f32]>, area: Option<Area>) -> Option<Grid> {
    let lines: Vec<&Line> = lines.iter().filter(|l| !l.is_empty()).collect();
    let first = lines.first()?;
    let whole = area.unwrap_or_else(|| {
        lines
            .iter()
            .skip(1)
            .fold(line_box(first), |a, l| union(&a, &line_box(l)))
    });
    let xs = match edges {
        Some(e) => {
            let mut v: Vec<f32> = e
                .iter()
                .copied()
                .filter(|x| *x > whole.x && *x < whole.right())
                .collect();
            v.sort_by(f32::total_cmp);
            v.dedup_by(|a, b| *a - *b < 0.5);
            v
        }
        None => {
            // The fullest lines say where the columns are; the others may span several.
            let most = lines.iter().map(|l| l.len()).max()?;
            let mut order: Vec<&&Line> = lines.iter().collect();
            order.sort_by_key(|l| std::cmp::Reverse(l.len()));
            let mut cols: Vec<(f32, f32)> = vec![];
            for l in order {
                let mut next = cols.clone();
                let mut odd = 0;
                for s in l.iter() {
                    let hit: Vec<usize> = (0..next.len())
                        .filter(|i| s.area.x < next[*i].1 && s.area.right() > next[*i].0)
                        .collect();
                    match hit.as_slice() {
                        [] => next.push((s.area.x, s.area.right())),
                        [k] => next[*k] = (next[*k].0.min(s.area.x), next[*k].1.max(s.area.right())),
                        _ => odd += 1,
                    }
                }
                if odd == 0 || l.len() == most && cols.is_empty() {
                    cols = next;
                }
            }
            cols.sort_by(|a, b| a.0.total_cmp(&b.0));
            if cols.windows(2).any(|w| w[1].0 < w[0].1) {
                return None;
            }
            split_heading(&mut cols, &lines);
            cols.windows(2).map(|w| (w[0].1 + w[1].0) / 2.0).collect()
        }
    };
    let xs: Vec<f32> = [whole.x].into_iter().chain(xs).chain([whole.right()]).collect();
    let boxes: Vec<Area> = lines.iter().map(|l| line_box(l)).collect();
    let ys: Vec<f32> = [whole.y]
        .into_iter()
        .chain(boxes.windows(2).map(|w| (w[0].bottom() + w[1].y) / 2.0))
        .chain([whole.bottom()])
        .collect();
    let nx = xs.len() - 1;
    // A limit most lines run across was set on purpose, so it cuts them; otherwise the line spans it.
    let crossed = |l: &Line, x: f32| {
        l.iter().any(|s| {
            s.area.x < x
                && s.area.right() > x
                && s.words.windows(2).all(|w| {
                    let gap = w[1].1.x - w[0].1.right();
                    !(w[0].1.right() <= x && w[1].1.x >= x && gap > s.size * 0.6)
                })
        })
    };
    let cuts: Vec<bool> = xs[1..nx]
        .iter()
        .map(|x| edges.is_some() && lines.iter().filter(|l| crossed(l, *x)).count() * 3 >= lines.len())
        .collect();
    let mut cells = vec![];
    for (r, l) in lines.iter().enumerate() {
        let mut c = 0;
        while c < nx {
            let mut n = 1;
            while c + n < nx && !cuts[c + n - 1] && crossed(l, xs[c + n]) {
                n += 1;
            }
            cells.push(GridCell {
                row: r,
                col: c,
                down: 1,
                across: n,
                ..Default::default()
            });
            c += n;
        }
    }
    let mut g = Grid {
        area: whole,
        xs,
        ys,
        cells,
        ruled: false,
    };
    let all: Vec<Seg> = lines.into_iter().flatten().cloned().collect();
    g.fill(&all);
    g.wrap();
    Some(g)
}

/// The words whose middle lies in an area.
pub(crate) fn within(segs: &[Seg], area: &Area) -> Vec<Seg> {
    segs.iter()
        .filter(|s| s.turn == 0 && s.thing.is_none())
        .filter_map(|s| {
            let words: Vec<_> = s
                .words
                .iter()
                .filter(|w| {
                    let (x, y) = centre(&w.1);
                    inside(area, x, y)
                })
                .cloned()
                .collect();
            let first = words.first()?;
            Some(Seg {
                area: words.iter().fold(first.1, |a, w| union(&a, &w.1)),
                text: if words.len() == s.words.len() {
                    s.text.clone()
                } else {
                    words.iter().map(|w| w.0.as_str()).collect::<Vec<_>>().join(" ")
                },
                words,
                ..s.clone()
            })
        })
        .collect()
}
/// A table in an area that somebody marked.
pub fn marked(level: &[[f32; 3]], upright: &[[f32; 3]], segs: &[Seg], t: &TableArea) -> Option<Grid> {
    let within = within(segs, &t.area);
    if within.is_empty() {
        return None;
    }
    let clip = |v: &[[f32; 3]], at: (f32, f32), along: (f32, f32)| -> Vec<[f32; 3]> {
        v.iter()
            .filter(|l| l[0] > at.0 - 3.0 && l[0] < at.1 + 3.0)
            .map(|l| [l[0], l[1].max(along.0), l[2].min(along.1)])
            .filter(|l| l[2] > l[1])
            .collect()
    };
    let (x, y) = ((t.area.x, t.area.right()), (t.area.y, t.area.bottom()));
    let drawn = ruled(&clip(level, y, x), &clip(upright, x, y), &within)
        .into_iter()
        .find(|g| shared(&g.area, &t.area) > t.area.w * t.area.h * 0.6);
    let same = |g: &Grid| {
        let near = |want: &[f32], have: &[f32]| {
            want.is_empty()
                || want.len() + 2 == have.len() && want.iter().zip(&have[1..]).all(|(a, b)| (a - b).abs() < 2.0)
        };
        near(&t.columns, &g.xs) && near(&t.rows, &g.ys)
    };
    if let Some(g) = &drawn {
        if same(g) {
            return drawn;
        }
    }
    let lines: Vec<Line> = if t.rows.is_empty() && drawn.is_none() {
        crate::layout::lines(within)
    } else {
        // Rows set by hand, or the ones that are drawn.
        let mut e = if t.rows.is_empty() {
            drawn.map(|g| g.ys[1..g.ys.len() - 1].to_vec()).unwrap_or_default()
        } else {
            t.rows.clone()
        };
        e.sort_by(f32::total_cmp);
        let mut v = vec![vec![]; e.len() + 1];
        for s in within {
            v[e.partition_point(|y| *y <= centre(&s.area).1)].push(s);
        }
        let mut g = by_rows(&v, &t.columns, &e, t.area)?;
        g.tidy();
        return Some(g);
    };
    let edges = (!t.columns.is_empty()).then_some(t.columns.as_slice());
    aligned(&lines, edges, Some(t.area)).or_else(|| aligned(&lines, Some(&[]), Some(t.area)))
}
/// Rows that may hold several lines of text each.
fn by_rows(rows: &[Vec<Seg>], columns: &[f32], ys: &[f32], area: Area) -> Option<Grid> {
    let all: Vec<Seg> = rows.iter().flatten().cloned().collect();
    let base = aligned(
        &crate::layout::lines(all.clone()),
        (!columns.is_empty()).then_some(columns),
        Some(area),
    )?;
    let ys: Vec<f32> = [area.y]
        .into_iter()
        .chain(ys.iter().copied())
        .chain([area.bottom()])
        .collect();
    let nx = base.cols();
    let mut g = Grid {
        cells: (0..(ys.len() - 1) * nx)
            .map(|i| GridCell {
                row: i / nx,
                col: i % nx,
                down: 1,
                across: 1,
                ..Default::default()
            })
            .collect(),
        ys,
        ..base
    };
    g.fill(&all);
    Some(g)
}

struct Source {
    page: usize,
    grid: Grid,
    /// Whether somebody said that it goes on with the table before it.
    follows: Option<bool>,
    /// Nothing but running text above or below it on its page.
    top: bool,
    bottom: bool,
    scanned: bool,
}

/// The tables of a document as they will be written, each cell with its meaning.
pub fn collect(pages: &[PageLayout], o: &TableOptions) -> Vec<FoundTable> {
    let mut list: Vec<Source> = vec![];
    let (mut books, taken) = if o.areas.is_empty() {
        (crate::statements::collect(pages, o), vec![])
    } else {
        crate::statements::marked(pages, o)
    };
    let running = crate::layout::running(pages);
    if o.areas.is_empty() {
        for (p, l) in pages.iter().enumerate() {
            let own: Vec<usize> = (0..l.blocks.len())
                .filter(|b| !running.skip.contains(&(p, *b)))
                .collect();
            for (n, b) in own.iter().enumerate() {
                if let Block::Table { grid, .. } = &l.blocks[*b] {
                    let taken = |t: &TableArea| t.page == p && shared(&t.area, &grid.area) > 0.0;
                    if books.iter().flat_map(|b| &b.parts).any(taken) {
                        continue;
                    }
                    list.push(Source {
                        page: p,
                        grid: grid.clone(),
                        follows: None,
                        top: n == 0,
                        bottom: n + 1 == own.len(),
                        scanned: l.scanned,
                    });
                }
            }
        }
    } else {
        for (_, t) in o.areas.iter().enumerate().filter(|(i, _)| !taken.contains(i)) {
            let Some(l) = pages.get(t.page) else { continue };
            if let Some(grid) = marked(&l.level, &l.upright, &l.segs, t) {
                let edge = |n: usize| o.areas.iter().filter(|a| a.page == n).count() == 1;
                list.push(Source {
                    page: t.page,
                    grid,
                    follows: t.follows,
                    top: edge(t.page),
                    bottom: edge(t.page),
                    scanned: l.scanned,
                });
            }
        }
    }
    let mut out: Vec<(Vec<TableArea>, Grid, bool, Vec<String>)> = vec![];
    let mut last: Option<(usize, bool, Vec<Vec<String>>)> = None;
    for s in list {
        let head: Vec<Vec<String>> = s.grid.table().into_iter().take(3).collect();
        let joins = o.join
            && match s.follows {
                Some(f) => f && out.last().is_some_and(|t| t.1.cols() == s.grid.cols()),
                None => {
                    last.as_ref()
                        .is_some_and(|(p, open, _)| p + 1 == s.page && *open && s.top)
                        && out.last().is_some_and(|t| fits(&t.1, &s.grid))
                }
            };
        let mut own = vec![];
        if let Some(t) = out.last().filter(|_| o.join && s.follows == Some(true) && !joins) {
            own.push(format!(
                "This table has {} and the one before it {}, so they were not joined",
                columns(s.grid.cols()),
                columns(t.1.cols())
            ));
        }
        if joins {
            let (parts, grid, _, notes) = out.last_mut().expect("checked above");
            parts.push(TableArea {
                follows: Some(true),
                ..s.grid.part(s.page)
            });
            let known = last.as_ref().map(|l| l.2.clone()).unwrap_or_default();
            // The heading printed again on the new page.
            let mut again = 0;
            while again < known.len().min(head.len())
                && known[again] == head[again]
                && known[again].iter().any(|c| !c.is_empty())
                && known[..=again].iter().flatten().all(|c| c.is_empty() || !figure(c))
            {
                again += 1;
            }
            if again > 0 {
                notes.push(format!("The heading printed again on page {} was left out", s.page + 1));
            }
            let base = grid.rows();
            let shift = grid.ys[base];
            grid.ys.extend(s.grid.ys.iter().skip(1 + again).map(|y| shift + y));
            grid.cells
                .extend(s.grid.cells.iter().filter(|c| c.row >= again).map(|c| GridCell {
                    row: c.row - again + base,
                    ..c.clone()
                }));
            last = Some((s.page, s.bottom, known));
            continue;
        }
        last = Some((s.page, s.bottom, head));
        out.push((vec![s.grid.part(s.page)], s.grid, s.scanned, own));
    }
    // A table whose last row wraps onto the next page may leave only that tail there, with no
    // table of its own. Put it back on the row it continues.
    for (parts, grid, _, _) in out.iter_mut() {
        let Some(last) = parts.last() else { continue };
        let (p, next) = (last.page, last.page + 1);
        if next >= pages.len() || grid.cols() < 2 {
            continue;
        }
        let own = |page: usize| -> Vec<usize> {
            (0..pages[page].blocks.len())
                .filter(|k| !running.skip.contains(&(page, *k)))
                .collect()
        };
        let open = own(p).last().is_some_and(|k| {
            let b = &pages[p].blocks[*k];
            matches!(b, Block::Table { .. }) && shared(&b.area(), &last.area) > 0.0
        });
        if !open {
            continue;
        }
        let Some(&first) = own(next).first() else { continue };
        let block = &pages[next].blocks[first];
        if matches!(block, Block::Table { .. } | Block::Picture { .. }) {
            continue;
        }
        let area = block.area();
        if area.y > pages[next].height * 0.4 {
            continue;
        }
        let mut segs = vec![];
        let (mut first_col, mut later) = (false, false);
        let mut fits = true;
        for s in pages[next]
            .segs
            .iter()
            .filter(|s| s.turn == 0 && s.thing.is_none() && !s.text.trim().is_empty())
        {
            let (x, y) = centre(&s.area);
            if !inside(&area, x, y) {
                continue;
            }
            let words = if s.words.is_empty() {
                vec![(s.text.clone(), s.area)]
            } else {
                s.words.clone()
            };
            for (_, w) in &words {
                let (wx, _) = centre(w);
                if wx < grid.xs[0] - 4.0 || wx > grid.xs[grid.xs.len() - 1] + 4.0 {
                    fits = false;
                }
                if wx < grid.xs[1] - 1.0 {
                    first_col = true;
                } else {
                    later = true;
                }
            }
            segs.push((s.clone(), words));
        }
        if !fits || first_col || !later || segs.is_empty() {
            continue;
        }
        let old_bottom = *grid.ys.last().unwrap_or(&area.y);
        let height = (area.h + 4.0).max(8.0);
        let new_bottom = old_bottom + height;
        let shift = old_bottom + 2.0 - area.y;
        let mapped: Vec<Seg> = segs
            .into_iter()
            .map(|(mut s, words)| {
                s.area.y += shift;
                s.words = words
                    .into_iter()
                    .map(|(t, mut a)| {
                        a.y += shift;
                        (t, a)
                    })
                    .collect();
                s
            })
            .collect();
        let row = grid.rows();
        for col in 0..grid.cols() {
            grid.cells.push(GridCell {
                row,
                col,
                down: 1,
                across: 1,
                ..Default::default()
            });
        }
        grid.ys.push(new_bottom);
        grid.area.h = new_bottom - grid.area.y;
        grid.fill(&mapped);
        let columns = grid.xs[1..grid.xs.len() - 1].to_vec();
        parts.push(TableArea {
            page: next,
            area: Area {
                x: grid.xs[0],
                y: area.y,
                w: grid.xs[grid.xs.len() - 1] - grid.xs[0],
                h: height,
            },
            columns,
            rows: vec![],
            follows: Some(true),
        });
    }
    for (parts, grid, _, _) in out.iter_mut() {
        if parts.len() > 1 && !grid.ruled {
            grid.wrap();
        }
    }
    let reader = Reader::new(
        out.iter().flat_map(|t| t.1.cells.iter().map(GridCell::text)),
        o.decimal,
        o.dates,
    );
    // A statement prints the details of the account again on every page.
    if let Some(b) = books.first_mut() {
        let plain = |g: &Grid| -> Vec<Vec<String>> {
            let bare = |t: String| t.chars().filter(|c| !c.is_ascii_digit()).collect();
            g.table()
                .into_iter()
                .map(|r| r.into_iter().map(bare).collect())
                .collect()
        };
        let mut seen: Vec<(Vec<Vec<String>>, usize)> = vec![];
        let mut left: Vec<String> = vec![];
        out.retain(|t| {
            let (now, page) = (plain(&t.1), t.0[0].page);
            let again = seen.iter().any(|s| s.0 == now && s.1 != page);
            if again {
                left.push((page + 1).to_string());
            } else {
                seen.push((now, page));
            }
            !again
        });
        left.dedup();
        if !left.is_empty() {
            b.notes.push(format!(
                "Details printed again beside the entries on page {} were left out",
                left.join(", ")
            ));
        }
    }
    // A word inside the table area that never reached a cell would otherwise disappear when only
    // the table is written. Name it and point to marking the table by hand.
    for (parts, grid, _, notes) in out.iter_mut() {
        let known: std::collections::HashSet<String> = grid
            .cells
            .iter()
            .flat_map(|c| c.text().split_whitespace().map(str::to_owned).collect::<Vec<_>>())
            .collect();
        let normalize = |t: &str| t.chars().filter(|c| c.is_alphanumeric()).collect::<String>();
        let corpus: String = normalize(&grid.cells.iter().map(GridCell::text).collect::<Vec<_>>().join(" "));
        let mut by_page: std::collections::BTreeMap<usize, Vec<String>> = Default::default();
        for part in parts.iter() {
            let Some(page) = pages.get(part.page) else { continue };
            for seg in page.segs.iter().filter(|s| !s.text.trim().is_empty()) {
                let (sx, sy) = centre(&seg.area);
                let on = inside(&part.area, sx, sy)
                    || seg.words.iter().any(|w| {
                        let (x, y) = centre(&w.1);
                        inside(&part.area, x, y)
                    });
                if !on {
                    continue;
                }
                let missing = by_page.entry(part.page).or_default();
                for t in seg.text.split_whitespace() {
                    let n = normalize(t);
                    let found = known.contains(t) || (n.len() >= 2 && corpus.contains(&n));
                    if !found && !missing.iter().any(|m| m == t) {
                        missing.push(t.to_owned());
                    }
                }
            }
        }
        for (page, missing) in by_page {
            if !missing.is_empty() {
                let shown = missing.iter().take(24).cloned().collect::<Vec<_>>().join(" ");
                let more = if missing.len() > 24 { " …" } else { "" };
                notes.push(format!(
                    "Text inside the table on Page {} was left out: “{shown}{more}”. Compare it with the page, or use Choose tables in a PDF to mark the area and check its cells.",
                    page + 1
                ));
            }
        }
    }
    // Lines outside every table on a page that has one, or blocks between marked parts,
    // would disappear from a workbook that holds only the tables.
    for (p, page) in pages.iter().enumerate() {
        if !out
            .iter()
            .any(|(parts, _, _, _)| parts.iter().any(|part| part.page == p))
        {
            continue;
        }
        let mut left: Vec<String> = vec![];
        for block in &page.blocks {
            if matches!(block, Block::Table { .. } | Block::Picture { .. }) {
                continue;
            }
            let (bx, by) = centre(&block.area());
            if out
                .iter()
                .any(|(parts, _, _, _)| parts.iter().any(|part| part.page == p && inside(&part.area, bx, by)))
            {
                continue;
            }
            let text = block.text().trim().to_owned();
            if text.is_empty() {
                continue;
            }
            let shown = text.split_whitespace().collect::<Vec<_>>().join(" ");
            // Matching words inside a cell do not account for a second
            // occurrence outside the table (for instance a repeated total).
            if !left.contains(&shown) {
                left.push(shown);
            }
        }
        if !left.is_empty() {
            let list = left.iter().take(12).cloned().collect::<Vec<_>>().join("; ");
            let more = if left.len() > 12 {
                format!(
                    " and {} more line{}",
                    left.len() - 12,
                    if left.len() == 13 { "" } else { "s" }
                )
            } else {
                String::new()
            };
            let note = format!(
                "Text outside the table on page {} was left out of the table export: “{list}{more}”. Compare it with the page, or use Choose tables in a PDF to include it.",
                p + 1
            );
            let at = out
                .iter()
                .position(|(parts, _, _, _)| parts.iter().any(|part| part.page == p))
                .or_else(|| (!out.is_empty()).then_some(0));
            if let Some((_, _, _, notes)) = at.and_then(|i| out.get_mut(i)) {
                notes.push(note);
            }
        }
    }
    let mut names = std::collections::HashMap::new();
    let others = out
        .into_iter()
        .map(|(parts, grid, scanned, mut notes)| {
            let mut cells = typed(&grid, &reader, o.values);
            crate::values::totals(&mut cells, &reader, &mut notes);
            if scanned {
                notes.push("This was read from a scan, so compare every number with the page".into());
            }
            let (a, b) = (parts[0].page + 1, parts[parts.len() - 1].page + 1);
            let name = if a == b {
                format!("Page {a}")
            } else {
                format!("Pages {a}-{b}")
            };
            let n = names.entry(name.clone()).and_modify(|n| *n += 1).or_insert(1);
            FoundTable {
                name: if *n == 1 { name } else { format!("{name} ({n})") },
                rows: grid.rows(),
                columns: grid.cols(),
                parts,
                cells,
                notes,
            }
        })
        .collect::<Vec<_>>();
    books.extend(others);
    books
}
fn columns(n: usize) -> String {
    format!("{n} column{}", if n == 1 { "" } else { "s" })
}
fn figure(t: &str) -> bool {
    t.chars().any(|c| c.is_ascii_digit()) && !t.chars().any(char::is_alphabetic)
}
/// The same number of columns in about the same places.
fn fits(a: &Grid, b: &Grid) -> bool {
    if a.cols() != b.cols() || a.cols() < 2 {
        return false;
    }
    let far = |x: f32, y: f32| (x - y).abs() > 24.0;
    if a.ruled && b.ruled {
        return a.xs.iter().zip(&b.xs).all(|(x, y)| (x - y).abs() < 6.0);
    }
    // Without lines only the places of the words are known, which vary with their length.
    let mid = |g: &Grid, c: usize| (g.xs[c] + g.xs[c + 1]) / 2.0;
    (0..a.cols()).all(|c| !far(mid(a, c), mid(b, c)) || a.xs[c] < mid(b, c) && a.xs[c + 1] > mid(b, c))
}

fn typed(g: &Grid, r: &Reader, values: bool) -> Vec<TableCell> {
    let codes: Vec<bool> = (0..g.cols())
        .map(|c| {
            let col: Vec<String> = g.cells.iter().filter(|x| x.col == c).map(GridCell::text).collect();
            crate::values::codes(&col)
        })
        .collect();
    g.cells
        .iter()
        .map(|c| {
            let text = c.text();
            let mut t = TableCell {
                row: c.row,
                column: c.col,
                down: c.down,
                across: c.across,
                doubt: c.doubt.into(),
                ..Default::default()
            };
            if values && !codes[c.col] {
                match r.read(&text) {
                    Value::Text => {}
                    Value::Doubt(why) => t.doubt = why.into(),
                    Value::Is { kind, number, format } => {
                        t.kind = kind;
                        t.value = Some(number);
                        t.format = format;
                    }
                }
            }
            debug_assert!(t.kind == CellKind::Text || t.value.is_some());
            t.text = text;
            t
        })
        .collect()
}

/// Every line of text as a row, for documents without a table.
pub fn plain(pages: &[PageLayout]) -> Vec<FoundTable> {
    pages
        .iter()
        .enumerate()
        .filter(|(_, p)| !p.blocks.is_empty())
        .map(|(i, p)| {
            let rows: Vec<String> = p.blocks.iter().map(Block::text).filter(|t| !t.is_empty()).collect();
            FoundTable {
                name: format!("Page {}", i + 1),
                parts: vec![],
                rows: rows.len(),
                columns: 1,
                cells: rows
                    .into_iter()
                    .enumerate()
                    .map(|(row, text)| TableCell {
                        row,
                        down: 1,
                        across: 1,
                        text,
                        ..Default::default()
                    })
                    .collect(),
                notes: vec![],
            }
        })
        .collect()
}
/// The printed text of a table, row by row.
pub fn rows(t: &FoundTable) -> Vec<Vec<String>> {
    let mut v = vec![vec![String::new(); t.columns]; t.rows];
    for c in &t.cells {
        v[c.row][c.column] = c.text.clone();
    }
    v
}
