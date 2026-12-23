//! Branches and commits in the Mermaid grammar.
use super::mermaid::{label, Line, Script};
use crate::{
    builtin::{ink::Seg, lines::Align},
    markdown::board::{circle, on, pen, plain, polygon, trouble, Board, Made, Point, Words, WHITE},
};
use std::collections::HashMap;

const MOST: usize = 1000;

#[derive(Debug, Clone, Copy, PartialEq)]
enum Look {
    Usual,
    Back,
    Strong,
    Merge,
    Pick,
}
struct Commit {
    id: String,
    tags: Vec<String>,
    look: Look,
    branch: usize,
    parents: Vec<usize>,
}
struct Branch {
    name: String,
    order: Option<f64>,
    head: Option<usize>,
}
/// `id: "a" tag: "b"` as pairs. Words without a name are the message.
fn fields(l: &Line, t: &str) -> Made<Vec<(String, String)>> {
    let mut out = vec![];
    let mut rest = t.trim();
    while !rest.is_empty() {
        let (key, after) = match rest.find([':', '"']) {
            Some(i) if rest[i..].starts_with(':') => (rest[..i].trim(), rest[i + 1..].trim_start()),
            Some(0) => ("msg", rest),
            _ => return l.bad_at(rest, format!("“{rest}” is not understood")),
        };
        let value;
        (value, rest) = match after.strip_prefix('"') {
            Some(a) => match a.split_once('"') {
                Some((v, r)) => (v, r.trim_start()),
                None => return l.bad("a quotation mark is missing"),
            },
            None => {
                let i = after.find(char::is_whitespace).unwrap_or(after.len());
                (&after[..i], after[i..].trim_start())
            }
        };
        if !matches!(key, "id" | "tag" | "type" | "msg" | "parent" | "order") {
            return l.bad_at(key, format!("“{key}” is not understood; id, tag, type and msg are"));
        }
        out.push((key.to_owned(), label(value)));
    }
    Ok(out)
}
pub fn draw(s: &Script, b: &mut Board) -> Made<String> {
    let way = s.rest.trim().trim_end_matches(':').trim();
    let (lying, back) = match way {
        "" | "LR" => (true, false),
        "TB" | "TD" => (false, false),
        "BT" => (false, true),
        w => {
            return Err(trouble(
                s.first,
                s.at + s.kind.len() + 1,
                format!("“{w}” is no direction; LR, TB and BT are"),
            ))
        }
    };
    let first = s
        .settings
        .iter()
        .find(|k| k.0 == "mainBranchName")
        .map_or("main", |k| k.1.as_str());
    let mut branches = vec![Branch {
        name: first.to_owned(),
        order: s.number("mainBranchOrder"),
        head: None,
    }];
    let mut names: HashMap<String, usize> = HashMap::from([(first.to_owned(), 0)]);
    let mut ids: HashMap<String, usize> = HashMap::new();
    let mut commits: Vec<Commit> = vec![];
    let mut now = 0usize;
    for l in &s.lines {
        let (word, rest) = l.word();
        // The name of a branch and what follows it.
        let name = |t: &str| -> (String, String) {
            match t.strip_prefix('"').and_then(|t| t.split_once('"')) {
                Some((n, r)) => (n.to_owned(), r.trim().to_owned()),
                None => {
                    let i = t.find(char::is_whitespace).unwrap_or(t.len());
                    (t[..i].to_owned(), t[i..].trim().to_owned())
                }
            }
        };
        let picked = match word {
            "cherry-pick" => fields(l, rest)?
                .iter()
                .find(|p| p.0 == "id")
                .and_then(|p| ids.get(&p.1).copied()),
            _ => None,
        };
        let mut add =
            |f: &[(String, String)], look: Look, more: Option<usize>, branches: &mut Vec<Branch>| -> Made<()> {
                let get = |k: &str| f.iter().find(|p| p.0 == k).map(|p| p.1.clone());
                let id = get("id").or_else(|| get("msg")).unwrap_or_default();
                if !id.is_empty() && ids.contains_key(&id) && look != Look::Pick {
                    return l.bad_at(&id, format!("a commit called “{id}” is there already"));
                }
                let look = match get("type").as_deref() {
                    None | Some("NORMAL") => look,
                    Some("REVERSE") => Look::Back,
                    Some("HIGHLIGHT") => Look::Strong,
                    Some(k) => return l.bad_at(k, format!("“{k}” is no type; NORMAL, REVERSE and HIGHLIGHT are")),
                };
                if !id.is_empty() {
                    ids.insert(id.clone(), commits.len());
                }
                commits.push(Commit {
                    id,
                    tags: f
                        .iter()
                        .filter(|p| p.0 == "tag" && !p.1.is_empty())
                        .map(|p| p.1.clone())
                        .collect(),
                    look,
                    branch: now,
                    parents: branches[now].head.into_iter().chain(more).collect(),
                });
                branches[now].head = Some(commits.len() - 1);
                Ok(())
            };
        match word {
            "commit" => add(&fields(l, rest)?, Look::Usual, None, &mut branches)?,
            "branch" => {
                let (n, r) = name(rest);
                if n.is_empty() {
                    return l.bad("the name of the branch is missing");
                }
                if names.contains_key(&n) {
                    return l.bad_at(&n, format!("a branch called “{n}” is there already"));
                }
                let f = fields(l, &r)?;
                branches.push(Branch {
                    name: n.clone(),
                    order: f.iter().find(|p| p.0 == "order").and_then(|p| p.1.parse().ok()),
                    head: branches[now].head,
                });
                now = branches.len() - 1;
                names.insert(n, now);
            }
            "checkout" | "switch" => {
                let (n, _) = name(rest);
                match names.get(&n) {
                    Some(i) => now = *i,
                    None => return l.bad_at(&n, format!("there is no branch called “{n}”")),
                }
            }
            "merge" => {
                let (n, r) = name(rest);
                let Some(i) = names.get(&n).copied() else {
                    return l.bad_at(&n, format!("there is no branch called “{n}”"));
                };
                if i == now {
                    return l.bad("a branch cannot be merged into itself");
                }
                let Some(head) = branches[i].head else {
                    return l.bad(format!("the branch “{n}” has no commits yet"));
                };
                add(&fields(l, &r)?, Look::Merge, Some(head), &mut branches)?;
            }
            "cherry-pick" => {
                let mut f = fields(l, rest)?;
                let id = f.iter().find(|p| p.0 == "id").map(|p| p.1.clone()).unwrap_or_default();
                let Some(from) = picked else {
                    return l.bad(format!("there is no commit called “{id}”"));
                };
                f.retain(|p| p.0 != "parent" && p.0 != "id");
                if !f.iter().any(|p| p.0 == "tag") {
                    f.push(("tag".into(), format!("cherry-pick:{id}")));
                }
                add(&f, Look::Pick, Some(from), &mut branches)?;
            }
            w => {
                return l.bad(format!(
                    "“{w}” is not understood; commit, branch, checkout, merge and cherry-pick are"
                ))
            }
        }
        if commits.len() > MOST || branches.len() > 100 {
            return l.bad(format!("more than {MOST} commits or 100 branches are not drawn"));
        }
    }
    if commits.is_empty() {
        return Err(trouble(s.first, 0, "there are no commits to draw"));
    }
    let k = b.size / 9.7;
    let mut order: Vec<usize> = (0..branches.len()).collect();
    order.sort_by(|a, z| {
        let v = |i: usize| branches[i].order.unwrap_or(i as f64 * 1e-4);
        v(*a).total_cmp(&v(*z))
    });
    let mut lane = vec![0.0; branches.len()];
    let small = b.letters().sized(0.88);
    let mut words: Vec<(Words, Vec<Words>)> = vec![];
    for c in &commits {
        let id = b.words(&c.id, small, 70.0 * k, Align::Centre)?;
        let mut tags = vec![];
        for t in &c.tags {
            tags.push(b.words(t, small, 90.0 * k, Align::Centre)?);
        }
        words.push((id, tags));
    }
    // How far words reach across a lane: tags on the near side, names on the far one.
    let (mut near, mut far) = (vec![0.0f64; branches.len()], vec![0.0f64; branches.len()]);
    for (c, (id, tags)) in commits.iter().zip(&words) {
        let t: f64 = if lying {
            tags.iter().map(|t| t.h + 6.0 * k).sum()
        } else {
            tags.iter().map(|t| t.w + 14.0 * k).fold(0.0, f64::max)
        };
        near[c.branch] = near[c.branch].max(t);
        far[c.branch] = far[c.branch].max(if lying { id.h } else { id.w });
    }
    let mut at = 0.0;
    for (n, i) in order.iter().enumerate() {
        if n > 0 {
            at += near[*i].max(6.0 * k) + 12.0 * k;
        }
        lane[*i] = at;
        at += far[*i] + 14.0 * k;
    }
    let mut place = vec![];
    let mut p = 0.0;
    let mut before = 0.0;
    for (id, tags) in &words {
        let need = if lying {
            tags.iter().map(|t| t.w + 12.0 * k).fold(id.w, f64::max)
        } else {
            tags.iter().map(|t| t.h + 6.0 * k).sum::<f64>().max(id.h)
        };
        if !place.is_empty() {
            p += ((before + need) / 2.0 + 6.0 * k).max(34.0 * k);
        }
        before = need;
        place.push(p);
    }
    let end = p + 22.0 * k;
    let turn = |along: f64, across: f64| -> Point {
        match (lying, back) {
            (true, _) => (along, across),
            (_, false) => (across, along),
            _ => (across, -along),
        }
    };
    let used: Vec<bool> = (0..branches.len())
        .map(|i| commits.iter().any(|c| c.branch == i))
        .collect();
    // Lanes with their names.
    for (i, br) in branches.iter().enumerate() {
        let c = b.theme.hue(i);
        let t = b.words(
            &crate::markdown::board::raw(&br.name),
            b.letters().bold().colour(on(c)),
            110.0 * k,
            Align::Centre,
        )?;
        let (w, h) = (t.w + 12.0 * k, t.h + 6.0 * k);
        let mut line = pen(b.theme.group_edge, 0.7 * k);
        line.dash = vec![2.0 * k, 3.0 * k];
        b.rule(turn(-20.0 * k, lane[i]), turn(end, lane[i]), line);
        let (x, y) = turn(-22.0 * k, lane[i]);
        let corner = match (lying, back) {
            (true, _) => (x - w, y - h / 2.0),
            (_, false) => (x - w / 2.0, y - h),
            _ => (x - w / 2.0, y),
        };
        b.rect([corner.0, corner.1, w, h], 3.0 * k, Some(c), None);
        b.centre(t, corner.0 + w / 2.0, corner.1 + h / 2.0);
    }
    let point = |i: usize| (place[i], lane[commits[i].branch]);
    for (i, c) in commits.iter().enumerate() {
        for (n, p) in c.parents.iter().enumerate() {
            let ((a0, c0), (a1, c1)) = (point(*p), point(i));
            // The line has the colour of the branch that it leaves, or that begins here.
            let hue = if n > 0 { commits[*p].branch } else { c.branch };
            let mut line = pen(b.theme.hue(hue), 2.4 * k);
            if c.look == Look::Pick && n > 0 {
                line.width = 1.2 * k;
                line.dash = vec![3.0 * k, 3.0 * k];
            }
            let (s, z) = (turn(a0, c0), turn(a1, c1));
            let mut path = vec![Seg::M(s.0, s.1)];
            if (c0 - c1).abs() < 0.01 {
                path.push(Seg::L(z.0, z.1));
            } else if n == 0 {
                // A branch leaves at once and then keeps to its own lane.
                let bend = turn(a0 + 26.0_f64.min((a1 - a0) / k) * k, c1);
                let (q, r) = (turn(a0 + 10.0 * k, c0), turn(a0 + 10.0 * k, c1));
                path.push(Seg::C(q.0, q.1, r.0, r.1, bend.0, bend.1));
                path.push(Seg::L(z.0, z.1));
            } else {
                let bend = turn(a1 - 26.0_f64.min((a1 - a0) / k) * k, c0);
                let (q, r) = (turn(a1 - 10.0 * k, c0), turn(a1 - 10.0 * k, c1));
                path.push(Seg::L(bend.0, bend.1));
                path.push(Seg::C(q.0, q.1, r.0, r.1, z.0, z.1));
            }
            b.path(path, None, Some(line));
        }
    }
    for (i, (c, (id, tags))) in commits.iter().zip(words).enumerate() {
        let (a, l) = point(i);
        let (x, y) = turn(a, l);
        let hue = b.theme.hue(c.branch);
        let r = 5.5 * k;
        let ring = Some(pen(WHITE, 1.0 * k));
        match c.look {
            Look::Strong => {
                b.rect([x - r, y - r, 2.0 * r, 2.0 * r], 0.0, Some(hue), ring);
                b.rect([x - r * 0.5, y - r * 0.5, r, r], 0.0, Some(WHITE), None);
            }
            _ => b.path(circle(x, y, r), Some(hue), ring),
        }
        match c.look {
            Look::Back => {
                let d = r * 0.55;
                for s in [1.0, -1.0] {
                    b.rule((x - d, y - s * d), (x + d, y + s * d), pen(on(hue), 1.4 * k));
                }
            }
            Look::Merge => b.path(circle(x, y, r * 0.5), Some(WHITE), None),
            Look::Pick => {
                for s in [1.0, -1.0] {
                    b.path(circle(x + s * r * 0.4, y + r * 0.25, r * 0.24), Some(WHITE), None);
                    b.rule((x + s * r * 0.4, y), (x, y - r * 0.6), pen(WHITE, 0.8 * k));
                }
            }
            _ => {}
        }
        if id.w > 0.0 {
            let (w, h) = (id.w, id.h);
            // Lines of other lanes may pass here.
            let at = if lying {
                (x - w / 2.0, y + r + 3.0 * k)
            } else {
                (x + r + 4.0 * k, y - h / 2.0)
            };
            b.rect([at.0 - 1.5 * k, at.1, w + 3.0 * k, h], 1.0 * k, Some(WHITE), None);
            b.put(id, at.0, at.1);
        }
        let mut up = if lying {
            y - r - 4.0 * k
        } else {
            y - tags.iter().map(|t| t.h + 6.0 * k).sum::<f64>() / 2.0
        };
        for t in tags {
            let (w, h) = (t.w + 12.0 * k, t.h + 4.0 * k);
            let (l, top) = if lying {
                (x - w / 2.0, up - h)
            } else {
                (x - r - 5.0 * k - w, up + 1.0 * k)
            };
            let m = top + h / 2.0;
            let shape = [
                (l, m),
                (l + 5.0 * k, top),
                (l + w, top),
                (l + w, top + h),
                (l + 5.0 * k, top + h),
            ];
            b.path(
                polygon(&shape),
                Some(b.theme.note),
                Some(pen(b.theme.group_edge, 0.7 * k)),
            );
            b.centre(t, l + w / 2.0 + 2.0 * k, m);
            up += if lying { -h - 2.0 * k } else { h + 2.0 * k };
        }
    }
    if used.iter().filter(|u| **u).count() > 8 {
        b.note(s.first, 0, format!("{} branches share 8 colours", branches.len()));
    }
    if !s.title.is_empty() {
        let t = b.words(&s.title, b.letters().bold().sized(1.2), 400.0 * k, Align::Centre)?;
        let y = b.top() - t.h - 8.0 * k;
        b.put(t, 0.0, y);
    }
    let list: Vec<String> = branches.iter().take(20).map(|b| plain(&b.name)).collect();
    Ok(format!(
        "Git graph with {} commits on {}",
        commits.len(),
        list.join(", ")
    ))
}
