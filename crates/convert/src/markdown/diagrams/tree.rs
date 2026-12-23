//! Mind maps: a tree that grows to both sides of its root.
use super::{
    graph::{body, stand, Body, Look, Node, Shape, MOST_NODES},
    mermaid::{label, Line, Script},
};
use crate::{
    builtin::ink::Seg,
    markdown::board::{between, on, pen, plain, trouble, Board, Made, TEXT, WHITE},
};

/// Branches that stand in each other.
const DEEPEST: usize = 60;

struct Idea {
    node: Node,
    children: Vec<usize>,
    depth: usize,
}
/// `id[Words]`, `id((Words))` and the like, or words alone.
pub fn idea(l: &Line, t: &str) -> Made<Node> {
    let mut n = Node {
        label: label(t),
        shape: Shape::Bare,
        ..Default::default()
    };
    let Some(i) = t.find(['[', '(', '{', ')']) else {
        return Ok(n);
    };
    for (open, close, shape) in [
        ("((", "))", Shape::Circle),
        ("))", "((", Shape::Cloud),
        ("{{", "}}", Shape::Hexagon),
        (")", "(", Shape::Cloud),
        ("(", ")", Shape::Round),
        ("[", "]", Shape::Box),
    ] {
        if let Some(r) = t[i..].strip_prefix(open) {
            let Some(w) = r.strip_suffix(close) else {
                return l.bad_at(open, format!("“{close}” is missing at the end"));
            };
            (n.label, n.shape) = (label(w), shape);
            return Ok(n);
        }
    }
    Ok(n)
}
pub fn draw(s: &Script, b: &mut Board) -> Made<String> {
    let mut all: Vec<Idea> = vec![];
    // Indents of the branch that is open.
    let mut open: Vec<(usize, usize)> = vec![];
    for l in &s.lines {
        if l.text.starts_with(":::") {
            continue;
        }
        if l.text.starts_with("::icon") {
            b.note(l.no, l.at, "signs from icon fonts are left out");
            continue;
        }
        let t = l.text.split(":::").next().unwrap_or("").trim();
        let node = idea(l, t)?;
        while open.last().is_some_and(|o| o.0 >= l.at) {
            open.pop();
        }
        let i = all.len();
        match open.last() {
            Some((_, p)) => all[*p].children.push(i),
            None if i > 0 => return l.bad("a mind map has one root; this line stands as far left as the first one"),
            None => {}
        }
        if open.len() > DEEPEST {
            return l.bad(format!("more than {DEEPEST} levels are not drawn"));
        }
        all.push(Idea {
            node,
            children: vec![],
            depth: open.len(),
        });
        open.push((l.at, i));
        if all.len() > MOST_NODES {
            return l.bad(format!("more than {MOST_NODES} ideas are not drawn"));
        }
    }
    if all.is_empty() {
        return Err(trouble(s.first, 0, "there are no ideas to draw"));
    }
    let k = b.size / 9.7;
    // Each branch from the root has a colour of its own.
    let mut hue = vec![0usize; all.len()];
    for (n, c) in all[0].children.clone().into_iter().enumerate() {
        let mut stack = vec![c];
        while let Some(i) = stack.pop() {
            hue[i] = n;
            stack.extend(&all[i].children);
        }
    }
    let mut bodies: Vec<Body> = vec![];
    for (i, a) in all.iter_mut().enumerate() {
        let c = b.theme.hue(hue[i]);
        a.node.look = if i == 0 {
            Look {
                fill: Some(b.theme.edge),
                edge: Some(b.theme.edge),
                text: Some(on(b.theme.edge)),
                bold: true,
                ..Default::default()
            }
        } else {
            Look {
                fill: Some(b.theme.light(hue[i])),
                edge: Some(c),
                text: Some(TEXT),
                bold: a.depth == 1,
                ..Default::default()
            }
        };
        if i == 0 && a.node.shape == Shape::Bare {
            a.node.shape = Shape::Round;
        }
        let mut own = body(b, &a.node, 15.0 * b.size, k)?;
        if a.node.shape == Shape::Bare {
            // Lines keep off the letters.
            own.w += 8.0 * k;
        }
        bodies.push(own);
    }
    // Height of each branch, from the leaves up. Children always come after their parents.
    let gap = |d: usize| if d <= 1 { 12.0 * k } else { 5.0 * k };
    let mut tall = vec![0.0f64; all.len()];
    let block = |list: &[usize], tall: &[f64], d: usize| {
        list.iter().map(|c| tall[*c] + gap(d)).sum::<f64>() - if list.is_empty() { 0.0 } else { gap(d) }
    };
    for i in (0..all.len()).rev() {
        tall[i] = bodies[i].h.max(block(&all[i].children, &tall, all[i].depth + 1));
    }
    // The first half of the branches grows to the right.
    let top = all[0].children.clone();
    let half: f64 = top.iter().map(|c| tall[*c]).sum::<f64>() / 2.0;
    let (mut right, mut left, mut sum) = (vec![], vec![], 0.0);
    for c in top {
        if right.is_empty() || sum + tall[c] / 2.0 <= half {
            right.push(c);
        } else {
            left.push(c);
        }
        sum += tall[c];
    }
    let mut at = vec![(0.0, 0.0); all.len()];
    let step = 30.0 * k;
    let mut stack: Vec<(usize, f64, Vec<usize>)> = vec![(0, 1.0, right), (0, -1.0, left)];
    let mut lines = vec![];
    while let Some((p, side, list)) = stack.pop() {
        let mut y = at[p].1 - block(&list, &tall, all[p].depth + 1) / 2.0;
        for c in list {
            let x = at[p].0 + side * (bodies[p].w / 2.0 + step + bodies[c].w / 2.0);
            at[c] = (x, y + tall[c] / 2.0);
            y += tall[c] + gap(all[c].depth);
            lines.push((p, c, side));
            stack.push((c, side, all[c].children.clone()));
        }
    }
    for (p, c, side) in lines {
        let (a, z) = (
            (at[p].0 + side * bodies[p].w / 2.0, at[p].1),
            (at[c].0 - side * bodies[c].w / 2.0, at[c].1),
        );
        let m = (a.0 + z.0) / 2.0;
        let width = (3.4 - 0.8 * all[p].depth as f64).max(1.0) * k;
        let colour = between(WHITE, b.theme.hue(hue[c]), 0.85);
        let mut line = pen(colour, width);
        line.round = true;
        b.path(
            vec![Seg::M(a.0, a.1), Seg::C(m, a.1, m, z.1, z.0, z.1)],
            None,
            Some(line),
        );
    }
    for (i, a) in all.iter().enumerate() {
        let (w, h) = (bodies[i].w, bodies[i].h);
        stand(b, &a.node, &bodies[i], (at[i].0 - w / 2.0, at[i].1 - h / 2.0), k);
    }
    let first: Vec<String> = all[0]
        .children
        .iter()
        .take(20)
        .map(|c| plain(&all[*c].node.label))
        .collect();
    Ok(format!(
        "Mind map of “{}” with {} branches: {}",
        plain(&all[0].node.label),
        all[0].children.len(),
        first.join(", ")
    ))
}
