//! Moves, resizes, turns, restyles, stacks, copies and deletes what is already on a page.
use crate::{
    block::{self, turn, Block},
    doc::Doc,
    edit::{apply, release_picture, Patch},
    geom::{Matrix, PageGeo},
    reflow::{checked, matrix_ops, skip, Touched},
    walk::{self, Contents, Place, Show},
};
use ff_core::{Area, Crop, FfError, ObjectKind, ObjectRef, Order, Result};
use lopdf::{content::Operation, Dictionary, Object, ObjectId};

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Item {
    Text(usize),
    Picture(usize),
    Shape(usize),
}
#[derive(Default)]
pub struct Change<'a> {
    pub to: Option<Area>,
    pub angle: f64,
    pub flip: (bool, bool),
    pub opacity: Option<f32>,
    pub fill: Option<&'a str>,
    pub stroke: Option<&'a str>,
    pub width: Option<f64>,
    pub order: Option<Order>,
    pub crop: Option<&'a Crop>,
    pub copy: bool,
}

fn op(o: &str, v: Vec<Object>) -> Operation {
    Operation::new(o, v)
}
fn colour(o: &str, hex: &str) -> Result<Operation> {
    let c = ff_imaging::geometry::colour(hex)?;
    Ok(op(o, (0..3).map(|i| Object::Real(c[i] as f64 / 255.0)).collect()))
}
fn stale() -> FfError {
    FfError::edit("the page changed since it was selected")
}
fn union(a: [f64; 4], b: [f64; 4]) -> [f64; 4] {
    [a[0].min(b[0]), a[1].min(b[1]), a[2].max(b[2]), a[3].max(b[3])]
}
fn within(a: [f64; 4], k: Option<[f64; 4]>) -> bool {
    k.is_none_or(|k| a[0] >= k[0] - 0.6 && a[1] >= k[1] - 0.6 && a[2] <= k[2] + 0.6 && a[3] <= k[3] + 0.6)
}

fn bounds(c: &Contents, all: &[Block], i: Item) -> Option<[f64; 4]> {
    Some(match i {
        Item::Text(k) => all.get(k)?.user_bounds(),
        Item::Picture(k) => c.pictures.get(k)?.bounds(),
        Item::Shape(k) => {
            let s = c.shapes.get(k)?;
            let p = if s.stroked { s.width / 2.0 } else { 0.0 };
            [s.bounds[0] - p, s.bounds[1] - p, s.bounds[2] + p, s.bounds[3] + p]
        }
    })
}
/// Finds the chosen things again and checks that they are where they were.
pub fn find(c: &Contents, all: &[Block], geo: &PageGeo, items: &[ObjectRef]) -> Result<Vec<Item>> {
    let mut out = vec![];
    for r in items {
        let i = match r.kind {
            ObjectKind::Text => Item::Text(r.index),
            ObjectKind::Picture => Item::Picture(r.index),
            ObjectKind::Shape => Item::Shape(r.index),
        };
        let a = geo.user_to_area(bounds(c, all, i).ok_or_else(stale)?);
        let same = [(a.x, r.area.x), (a.y, r.area.y), (a.w, r.area.w), (a.h, r.area.h)]
            .iter()
            .all(|(p, q)| (p - q).abs() < 0.6);
        if !same {
            return Err(stale());
        }
        if !out.contains(&i) {
            out.push(i);
        }
    }
    if out.is_empty() {
        return Err(FfError::invalid("choose something on the page first"));
    }
    Ok(out)
}
/// Lines drawn under or through text go wherever the text goes.
fn with_rules(all: &[Block], items: &[Item]) -> Vec<Item> {
    let mut out = items.to_vec();
    for i in items {
        let Item::Text(k) = i else { continue };
        for g in all[*k].rows.iter().flat_map(|r| &r.items) {
            for d in [g.under, g.strike].into_iter().flatten() {
                let s = Item::Shape(d.shape);
                if !out.contains(&s) {
                    out.push(s);
                }
            }
        }
    }
    out
}

/// Placement of an operator's own coordinates after a change in user space, relative to its stream.
fn inside(p: &Place, u: Matrix) -> Result<Matrix> {
    Ok(p.ctm.then(u).then(p.base.invert().ok_or_else(stale)?))
}
/// The matrix to put before an operator so that it lands changed by `u`.
fn nudge(p: &Place, u: Matrix) -> Result<Matrix> {
    Ok(p.ctm.then(u).then(p.ctm.invert().ok_or_else(stale)?))
}
fn text_state(s: &Show) -> Vec<Operation> {
    vec![
        op("Tf", vec![Object::Name(s.font_key.clone()), Object::Real(s.size)]),
        op("Tc", vec![Object::Real(s.char_space)]),
        op("Tw", vec![Object::Real(s.word_space)]),
        op("Tz", vec![Object::Real(s.stretch * 100.0)]),
        op("Ts", vec![Object::Real(s.rise)]),
        op("Tr", vec![s.mode.into()]),
    ]
}
fn exact(o: &str, m: Matrix) -> Operation {
    op(o, m.0.iter().map(|v| Object::Real(*v)).collect())
}
fn shift_text(s: &Show, u: Matrix) -> Result<Patch> {
    let m = s.tm.then(nudge(&s.at, u)?);
    let along = s.tlm.invert().map_or(0.0, |i| i.apply(s.tm.0[4], s.tm.0[5]).0);
    Ok(Patch::around(
        &s.path,
        0,
        // A quote operator also moves to the next line and may set spacing; both are replaced by exact values.
        vec![
            op("Tc", vec![Object::Real(s.char_space)]),
            op("Tw", vec![Object::Real(s.word_space)]),
            exact("Tm", m),
        ],
        vec![exact("Tm", s.tlm), skip(s, along + s.advance)],
        true,
        None,
    ))
}

/// A tilted line can start at the height of another paragraph. A reader following
/// painting order may then attach its leftmost number to that paragraph. Paint
/// the first word in reading order first, with its original glyphs and positions.
fn start_on_right(doc: &mut Doc, page: ObjectId, b: &Block, old: &Contents, u: Matrix) -> Result<bool> {
    if !b.rtl || !b.home.is_empty() {
        return Ok(false);
    }
    let Some(row) = b.rows.iter().find(|r| {
        r.items
            .iter()
            .any(|g| g.text.chars().any(|c| crate::bidi::mirrored(c).is_some()))
    }) else {
        return Ok(false);
    };
    let (Some(left), Some(right)) = (row.items.first(), row.items.last()) else {
        return Ok(false);
    };
    let moved = walk::walk(doc, page)?;
    let locate = |k: usize| {
        let expected = old.shows[k].matrix.then(u);
        let mut matches = moved.shows.iter().filter(|s| {
            s.path.len() == 1
                && !s.glyphs.is_empty()
                && s.matrix.0.iter().zip(expected.0).all(|(a, b)| (a - b).abs() < 0.001)
        });
        let found = matches.next()?;
        matches.next().is_none().then_some(found)
    };
    let (Some(first), Some(last)) = (locate(left.show), locate(right.show)) else {
        return Ok(false);
    };
    let (a, z) = (first.path[0], last.path[0]);
    if a >= z || !last.tags.is_empty() || last.mode != 0 || last.stretch <= 0.0 || last.size <= 0.0 {
        return Ok(false);
    }
    let Some(split) = last.glyphs.iter().rposition(|g| g.text == " ").map(|i| i + 1) else {
        return Ok(false);
    };
    let word = &last.glyphs[split..];
    if word.is_empty() || !word.iter().all(|g| g.text.chars().any(crate::bidi::is_rtl)) {
        return Ok(false);
    }
    let mut ops = walk::decode(&doc.page_content(page)?)?;
    // Only split a shifted run whose text matrix is explicitly restored before the next operator.
    if !ops
        .get(z + 1)
        .is_some_and(|o| o.operator == "Tm" && o.operands.len() == 6)
    {
        return Ok(false);
    }
    let Some(start) = ops[..a].iter().rposition(|o| o.operator == "BT") else {
        return Ok(false);
    };
    // Never cross a paint or graphics-state change, or move a word out of a structure tag.
    let depth = ops[..start]
        .iter()
        .try_fold(0usize, |n, op| match op.operator.as_str() {
            "BMC" | "BDC" => Some(n + 1),
            "EMC" => n.checked_sub(1),
            _ => Some(n),
        });
    if depth != Some(0) {
        return Ok(false);
    }
    let mut marks = Vec::new();
    for o in &ops[start..z] {
        match o.operator.as_str() {
            "BT" | "ET" | "Tm" | "Tc" | "Tw" | "Tf" | "Tj" | "TJ" => (),
            "BMC" if o.operands.first().and_then(|v| v.as_name().ok()) == Some(b"ReversedChars") => marks.push(true),
            "BDC" if matches!(o.operands.get(1), Some(Object::Dictionary(d)) if d.len() == 1 && d.has(b"ActualText")) => {
                marks.push(false)
            }
            "EMC" if marks.pop().is_some() => (),
            _ => return Ok(false),
        }
    }
    if marks != [true] || ops[z].operator != "Tj" {
        return Ok(false);
    }
    let [Object::String(bytes, kind)] = ops[z].operands.as_mut_slice() else {
        return Ok(false);
    };
    let width = if last.font.is_wide() { 2 } else { 1 };
    if bytes.len() != last.glyphs.len() * width {
        return Ok(false);
    }
    let suffix = Object::String(bytes.split_off(split * width), *kind);
    let at = Matrix::translate(word[0].x, 0.).then(last.tm);
    let mut head = vec![
        op("q", vec![]),
        op("BT", vec![]),
        op("BMC", vec![crate::doc::name("ReversedChars")]),
    ];
    head.extend(text_state(last));
    head.extend([
        exact("Tm", at),
        op("Tj", vec![suffix]),
        op("EMC", vec![]),
        op("ET", vec![]),
        op("Q", vec![]),
    ]);
    ops.splice(start..start, head);
    doc.set_page_content(page, walk::encode(ops)?)?;
    Ok(true)
}

/// Changes chosen things together.
pub fn change(doc: &mut Doc, page: usize, refs: &[ObjectRef], q: &Change) -> Result<()> {
    carry(doc, page, refs, q, None)
}
/// Gives each chosen thing a box of its own.
pub fn place(doc: &mut Doc, page: usize, refs: &[ObjectRef], to: &[Area]) -> Result<()> {
    if refs.len() != to.len() || refs.is_empty() {
        return Err(FfError::invalid("each thing needs one new place"));
    }
    carry(doc, page, refs, &Change::default(), Some(to))
}
/// An outline in a rectangle given in user space, drawn in user space.
fn outline(r: [f64; 4], round: bool) -> Vec<Operation> {
    let real = |v: &[f64]| v.iter().map(|x| Object::Real(*x)).collect::<Vec<_>>();
    if !round {
        return vec![op("re", real(&[r[0], r[1], r[2] - r[0], r[3] - r[1]]))];
    }
    let (cx, cy, a, b) = (
        (r[0] + r[2]) / 2.0,
        (r[1] + r[3]) / 2.0,
        (r[2] - r[0]) / 2.0,
        (r[3] - r[1]) / 2.0,
    );
    let k = 0.552_284_75;
    let p = |x: f64, y: f64| [cx + x * a, cy + y * b];
    let arc = |c: [[f64; 2]; 3]| op("c", real(&c.concat()));
    vec![
        op("m", real(&p(1.0, 0.0))),
        arc([p(1.0, k), p(k, 1.0), p(0.0, 1.0)]),
        arc([p(-k, 1.0), p(-1.0, k), p(-1.0, 0.0)]),
        arc([p(-1.0, -k), p(-k, -1.0), p(0.0, -1.0)]),
        arc([p(k, -1.0), p(1.0, -k), p(1.0, 0.0)]),
        op("h", vec![]),
    ]
}
/// Limits pictures to a part of themselves, or shows all of them again. Nothing is removed from the file.
fn crop(doc: &mut Doc, id: ObjectId, geo: &PageGeo, c: &Contents, items: &[Item], q: &Crop) -> Result<()> {
    let (mut patches, mut touched) = (vec![], Touched::default());
    for i in items {
        let Item::Picture(k) = i else {
            return Err(FfError::invalid("only pictures can be cropped"));
        };
        let p = &c.pictures[*k];
        touched.pictures.push(*k);
        let Some(a) = &q.area else {
            let Some(cut) = &p.cut else {
                return Err(FfError::invalid("this picture is not cropped"));
            };
            patches.push(Patch::around(&p.path, cut.lead, cut.open.clone(), vec![], false, None));
            continue;
        };
        let r = geo.area_to_user(a);
        let b = p.bounds();
        let r = [r[0].max(b[0]), r[1].max(b[1]), r[2].min(b[2]), r[3].min(b[3])];
        if r[2] - r[0] < 1.0 || r[3] - r[1] < 1.0 {
            return Err(FfError::invalid("choose a part of the picture"));
        }
        // Outside an earlier limit, so that one stays part of the picture too.
        let (lead, ctm) = p.cut.as_ref().map_or((0, p.at.ctm), |c| (c.lead, c.ctm));
        let mut before = vec![op("q", vec![]), exact("cm", ctm.invert().ok_or_else(stale)?)];
        before.extend(outline(r, q.round));
        before.extend([op("W", vec![]), op("n", vec![]), exact("cm", ctm)]);
        patches.push(Patch::around(&p.path, lead, before, vec![op("Q", vec![])], true, None));
    }
    checked(doc, id, c, &touched, |doc| apply(doc, id, patches))?;
    if q.area.is_some() {
        doc.warn("crop-hides", "the hidden part of the picture stays in the file");
    }
    Ok(())
}

fn carry(doc: &mut Doc, page: usize, refs: &[ObjectRef], q: &Change, each: Option<&[Area]>) -> Result<()> {
    let id = doc.page(page)?;
    let geo = doc.geo(id)?;
    let c = walk::walk(doc, id)?;
    let all = block::blocks(&c, &geo);
    let picked = find(&c, &all, &geo, refs)?;
    if let Some(k) = q.crop {
        return crop(doc, id, &geo, &c, &picked, k);
    }
    let around = |v: &[Item]| {
        let b = v.iter().filter_map(|i| bounds(&c, &all, *i)).reduce(union);
        b.map(|b| geo.user_to_area(b)).ok_or_else(stale)
    };
    if q.opacity.is_some() && picked.iter().any(|i| matches!(i, Item::Text(_))) {
        return Err(FfError::invalid("transparency can be changed for pictures and shapes"));
    }
    // Built in the coordinates people see, then turned into the page's own.
    let aim = |from: Area, to: Area| -> Result<Matrix> {
        let sane = [to.x, to.y, to.w, to.h].iter().all(|v| v.is_finite() && v.abs() < 1e5);
        if !sane || to.w < 0.5 && from.w > 0.5 || to.h < 0.5 && from.h > 0.5 {
            return Err(FfError::invalid("the new size is too small"));
        }
        let ratio = |a: f32, b: f32| if b.abs() < 1e-3 { 1.0 } else { a as f64 / b as f64 };
        let (cx, cy) = ((from.x + from.w / 2.0) as f64, (from.y + from.h / 2.0) as f64);
        let sx = ratio(to.w, from.w) * if q.flip.0 { -1.0 } else { 1.0 };
        let sy = ratio(to.h, from.h) * if q.flip.1 { -1.0 } else { 1.0 };
        let seen = Matrix::translate(-cx, -cy)
            .then(Matrix::scale(sx, sy))
            .then(Matrix::rotate(q.angle))
            .then(Matrix::translate(
                (to.x + to.w / 2.0) as f64,
                (to.y + to.h / 2.0) as f64,
            ));
        Ok(geo.to_display().then(seen).then(geo.from_display()))
    };
    // What moves, and how. Lines under text share the move of their text.
    let mut goes: Vec<(Vec<Item>, Matrix)> = vec![];
    match each {
        None => {
            let from = around(&picked)?;
            goes.push((picked.clone(), aim(from, q.to.unwrap_or(from))?));
        }
        Some(to) => {
            if picked.len() != to.len() {
                return Err(FfError::invalid("something was chosen twice"));
            }
            for (i, to) in picked.iter().zip(to) {
                goes.push((vec![*i], aim(around(&[*i])?, *to)?));
            }
        }
    }
    let rests = |u: Matrix| u.0.iter().zip(Matrix::ID.0).all(|(a, b)| (a - b).abs() < 1e-7);

    let state = match q.opacity {
        Some(o) if !(0.0..=1.0).contains(&o) => return Err(FfError::invalid("the opacity is out of range")),
        Some(o) => {
            let v = Object::Real(o as f64);
            Some(doc.d.add_object(Dictionary::from_iter([("ca", v.clone()), ("CA", v)])))
        }
        None => None,
    };
    let (mut patches, mut touched) = (vec![], Touched::default());
    let mut parts: Vec<(Item, usize, Matrix)> = vec![];
    for (list, u) in &goes {
        for i in with_rules(&all, list) {
            match i {
                Item::Text(k) => {
                    for r in &all[k].rows {
                        parts.extend(r.shows.iter().map(|s| (Item::Text(*s), *s, *u)));
                    }
                }
                Item::Shape(k) if parts.iter().any(|p| p.0 == i && p.1 == k) => {}
                Item::Picture(k) | Item::Shape(k) => parts.push((i, k, *u)),
            }
        }
    }
    for (i, k, u) in parts {
        let still = rests(u);
        // A limit that belongs to this thing alone moves with it.
        let own = match i {
            Item::Text(_) => None,
            Item::Picture(_) => c.pictures[k].cut.as_ref(),
            Item::Shape(_) => c.shapes[k].cut.as_ref(),
        };
        let (place, path, lead, home) = match i {
            Item::Text(_) => (&c.shows[k].at, &c.shows[k].path, 0, c.shows[k].path.len() > 1),
            Item::Picture(_) => (&c.pictures[k].at, &c.pictures[k].path, 0, c.pictures[k].path.len() > 1),
            Item::Shape(_) => {
                let s = &c.shapes[k];
                if s.lead == 0 || s.clips {
                    return Err(FfError::edit(
                        "this shape also limits other content and cannot be changed",
                    ));
                }
                (&s.at, &s.path, s.lead, s.path.len() > 1)
            }
        };
        let outer = own.map(|c| Place {
            ctm: c.ctm,
            clip: c.clip,
            odd_clip: c.odd_clip,
            ..place.clone()
        });
        let (place, lead) = match (&outer, own) {
            (Some(p), Some(c)) => (p, c.lead),
            _ => (place, lead),
        };
        // `q` that the thing's own surroundings open, closed after it.
        let deep = own.map_or(0, |c| c.depth);
        let old = match i {
            Item::Text(_) => {
                let s = &c.shows[k];
                s.matrix.bounds([0.0, 0.0, s.advance, 0.7 * s.size])
            }
            Item::Picture(_) if own.is_some() => c.pictures[k].bounds(),
            Item::Picture(_) => c.pictures[k].matrix.bounds([0.0, 0.0, 1.0, 1.0]),
            Item::Shape(_) => c.shapes[k].bounds,
        };
        // Leaving the visible limits means painting outside them.
        let hidden = !within(old, place.clip);
        let escapes = !still && !within(u.bounds(old), place.clip);
        if escapes && home {
            let limit = place.clip.unwrap_or(geo.crop);
            if !within(u.bounds(old), Some(limit)) {
                return Err(FfError::edit(
                    "this belongs to a group and cannot leave the group's area",
                ));
            }
        }
        let lift = escapes || q.order.is_some() || q.copy;
        let mut before: Vec<Operation> = vec![op("q", vec![])];
        if lift {
            if let (true, Some(k)) = (hidden, place.clip) {
                // What was cut off stays cut off, in the same place on the thing itself.
                if place.odd_clip {
                    return Err(FfError::edit("this is cut to a special shape and can only be deleted"));
                }
                before.push(matrix_ops("cm", u.then(place.base.invert().ok_or_else(stale)?)));
                before.push(op(
                    "re",
                    [k[0], k[1], k[2] - k[0], k[3] - k[1]].map(Object::Real).to_vec(),
                ));
                before.push(op("W", vec![]));
                before.push(op("n", vec![]));
                before.push(exact("cm", place.ctm));
            } else {
                before.push(matrix_ops("cm", inside(place, u)?));
            }
            before.extend(place.look.ops());
        } else {
            before.push(exact("cm", nudge(place, u)?));
        }
        if let Some(s) = state {
            before.push(op("gs", vec![Object::Reference(s)]));
        }
        let mut paint = None;
        if let Item::Shape(_) = i {
            let s = &c.shapes[k];
            if s.shade && (q.fill.is_some() || q.stroke.is_some() || q.width.is_some()) {
                return Err(FfError::invalid("a colour gradient keeps its colours"));
            }
            // Lines under text take the colour of a chosen shape only.
            if picked.contains(&i) {
                if let Some(f) = q.fill {
                    before.push(colour("rg", f)?);
                    if !s.filled {
                        paint = Some("B");
                    }
                }
                if let Some(f) = q.stroke {
                    before.push(colour("RG", f)?);
                    if !s.stroked {
                        paint = Some("B");
                    }
                }
                if let Some(w) = q.width {
                    if !(0.0..=200.0).contains(&w) {
                        return Err(FfError::invalid("the line width is out of range"));
                    }
                    let m = place.ctm.then(u).0;
                    let scale = (m[0] * m[3] - m[1] * m[2]).abs().sqrt().max(1e-6);
                    before.push(op("w", vec![Object::Real(w / geo.unit / scale)]));
                }
            }
        }
        match i {
            Item::Text(_) => {
                let s = &c.shows[k];
                let hue = q.fill.map(|f| colour("rg", f)).transpose()?;
                if lift {
                    before.extend(hue);
                    before.push(op("BT", vec![]));
                    before.extend(text_state(s));
                    before.push(exact("Tm", s.tm));
                    let front = q.order != Some(Order::Back);
                    patches.push(Patch::lift(
                        path,
                        0,
                        before,
                        vec![op("ET", vec![]), op("Q", vec![])],
                        front,
                    ));
                    if !q.copy {
                        patches.push(Patch::show(s, vec![skip(s, s.advance)]));
                    }
                } else if hue.is_some() {
                    return Err(FfError::invalid("change the colour of text in the text settings"));
                } else {
                    patches.push(shift_text(s, u)?);
                }
                if !q.copy {
                    touched.shows.push(k);
                }
            }
            _ => {
                let after = vec![op("Q", vec![]); if lift { deep + 1 } else { 1 }];
                if lift {
                    if paint.is_some() {
                        return Err(FfError::invalid("change the order and the colours in two steps"));
                    }
                    let front = q.order != Some(Order::Back);
                    patches.push(Patch::lift(path, lead, before, after, front));
                    if !q.copy {
                        let opened = vec![op("q", vec![]); deep];
                        patches.push(Patch::around(path, lead, opened, vec![], false, None));
                    }
                } else {
                    patches.push(Patch::around(path, lead, before, after, true, paint));
                }
                if !q.copy {
                    match i {
                        Item::Picture(_) => touched.pictures.push(k),
                        _ => touched.shapes.push(k),
                    }
                }
            }
        }
    }
    // A tilt can move a bracket into the reading direction of another line.
    // The operators and their tags still agree, so verify what a reader copies.
    let verify = !q.copy
        && goes.iter().any(|(items, m)| {
            !rests(*m)
                && items.iter().any(|i| {
                    let Item::Text(k) = i else {
                        return false;
                    };
                    let text = all[*k].text();
                    text.chars().any(crate::bidi::is_rtl) && text.chars().any(|c| crate::bidi::mirrored(c).is_some())
                })
        });
    let brackets = |d: &Doc| -> Result<_> {
        let bytes = d.single(page)?.save_quickly()?;
        let read = crate::Pdfium::get()?.open(bytes, None)?.text(0)?;
        let mut marks = std::collections::BTreeMap::<char, usize>::new();
        let mut text = String::new();
        // Line breaks can change after rotation, but word boundaries must survive.
        let mut boundary = false;
        for (c, _) in read.chars {
            if c.is_whitespace() {
                boundary = !text.is_empty();
                continue;
            }
            if boundary {
                text.push(' ');
                boundary = false;
            }
            text.push(c);
            if crate::bidi::mirrored(c).is_some() {
                *marks.entry(c).or_default() += 1;
            }
        }
        Ok((marks, text))
    };
    let original = verify.then(|| brackets(doc)).transpose()?;
    checked(doc, id, &c, &touched, |doc| {
        apply(doc, id, patches)?;
        if let Some(before) = original {
            if brackets(doc)?.0 != before.0 {
                if let [Item::Text(k)] = picked.as_slice() {
                    if q.order.is_none()
                        && start_on_right(doc, id, &all[*k], &c, goes[0].1)?
                        && brackets(doc)? == before
                    {
                        return Ok(());
                    }
                }
                return Err(FfError::edit(
                    "this position changes a bracket when copied. Move the text away from nearby lines or turn it less",
                ));
            }
        }
        Ok(())
    })?;
    let (w, h) = geo.size();
    let mut past = false;
    for (list, u) in &goes {
        let old: Vec<[f64; 4]> = list.iter().filter_map(|i| bounds(&c, &all, *i)).collect();
        if !q.copy && !rests(*u) {
            move_annotations(doc, id, &old, *u)?;
        }
        for r in old {
            let seen = geo.user_to_area(u.bounds(r));
            past |= seen.x < -1.0 || seen.y < -1.0 || seen.right() as f64 > w + 1.0 || seen.bottom() as f64 > h + 1.0;
        }
    }
    if past {
        doc.warn("past-edge", "part of it is now past the page edge");
    }
    Ok(())
}

/// Removes a thing together with the limits only it had.
fn gone(path: &[usize], lead: usize, cut: Option<&walk::Cut>) -> Patch {
    match cut {
        Some(c) => Patch::around(path, c.lead, vec![op("q", vec![]); c.depth], vec![], false, None),
        None => Patch::around(path, lead, vec![], vec![], false, None),
    }
}
pub fn delete(doc: &mut Doc, page: usize, items: &[Item]) -> Result<()> {
    let id = doc.page(page)?;
    let geo = doc.geo(id)?;
    let c = walk::walk(doc, id)?;
    let all = block::blocks(&c, &geo);
    let (mut patches, mut touched, mut pictures) = (vec![], Touched::default(), vec![]);
    let mut words = vec![];
    for i in with_rules(&all, items) {
        match i {
            Item::Text(k) => {
                let b = all.get(k).ok_or_else(stale)?;
                words.push(b.user_bounds());
                for s in b.rows.iter().flat_map(|r| r.shows.iter()) {
                    patches.push(Patch::show(&c.shows[*s], vec![skip(&c.shows[*s], c.shows[*s].advance)]));
                    touched.shows.push(*s);
                }
            }
            Item::Picture(k) => {
                let p = c.pictures.get(k).ok_or_else(stale)?;
                patches.push(gone(&p.path, 0, p.cut.as_ref()));
                touched.pictures.push(k);
                pictures.extend(p.id.map(|o| (p.path.clone(), o)));
            }
            Item::Shape(k) => {
                let s = c.shapes.get(k).ok_or_else(stale)?;
                if s.lead == 0 || s.clips {
                    return Err(FfError::edit(
                        "this shape also limits other content and cannot be changed",
                    ));
                }
                patches.push(gone(&s.path, s.lead, s.cut.as_ref()));
                touched.shapes.push(k);
            }
        }
    }
    let tags = touched
        .shows
        .iter()
        .flat_map(|&k| &c.shows[k].tags)
        .chain(touched.pictures.iter().flat_map(|&k| &c.pictures[k].tags))
        .chain(touched.shapes.iter().flat_map(|&k| &c.shapes[k].tags));
    patches.extend(Patch::unsay_all(tags));
    checked(doc, id, &c, &touched, |doc| apply(doc, id, patches))?;
    for (path, old) in pictures {
        release_picture(doc, id, &path, old)?;
    }
    // A link without its words would be an invisible trap.
    drop_links(doc, id, &words)
}
pub fn delete_refs(doc: &mut Doc, page: usize, refs: &[ObjectRef]) -> Result<()> {
    let id = doc.page(page)?;
    let geo = doc.geo(id)?;
    let c = walk::walk(doc, id)?;
    let items = find(&c, &block::blocks(&c, &geo), &geo, refs)?;
    delete(doc, page, &items)
}

fn annotations(doc: &Doc, page: ObjectId) -> Vec<Object> {
    doc.dict(page)
        .ok()
        .and_then(|d| doc.key(d, "Annots"))
        .and_then(|a| a.as_array().ok())
        .cloned()
        .unwrap_or_default()
}
fn holds(areas: &[[f64; 4]], r: [f64; 4]) -> bool {
    let (x, y) = ((r[0] + r[2]) / 2.0, (r[1] + r[3]) / 2.0);
    areas
        .iter()
        .any(|a| x > a[0] - 0.5 && x < a[2] + 0.5 && y > a[1] - 0.5 && y < a[3] + 0.5)
}
fn drop_links(doc: &mut Doc, page: ObjectId, areas: &[[f64; 4]]) -> Result<()> {
    let list = annotations(doc, page);
    let n = list.len();
    let left: Vec<Object> = list
        .into_iter()
        .filter(|a| {
            let Ok(d) = doc.get(a).as_dict() else { return true };
            let link = doc.key(d, "Subtype").and_then(|s| s.as_name().ok()) == Some(b"Link");
            !(link && doc.rect_of(d, "Rect").is_some_and(|r| holds(areas, r)))
        })
        .collect();
    if left.len() != n {
        doc.dict_mut(page)?.set("Annots", Object::Array(left));
    }
    Ok(())
}
/// Links and comments stay with the content below them.
fn move_annotations(doc: &mut Doc, page: ObjectId, areas: &[[f64; 4]], u: Matrix) -> Result<()> {
    let m = u.0;
    let slide = (m[0] - 1.0).abs() < 1e-6 && (m[3] - 1.0).abs() < 1e-6 && m[1].abs() < 1e-6 && m[2].abs() < 1e-6;
    for a in annotations(doc, page) {
        let Ok(id) = a.as_reference() else { continue };
        let Ok(d) = doc.dict(id) else { continue };
        let Some(r) = doc.rect_of(d, "Rect") else { continue };
        let link = doc.key(d, "Subtype").and_then(|s| s.as_name().ok()) == Some(b"Link");
        if !holds(areas, r) || !(link || slide) {
            continue;
        }
        let mut new: Vec<(&str, Object)> = vec![("Rect", crate::doc::rect(u.bounds(r)))];
        for k in ["QuadPoints", "L", "Vertices"] {
            if let Some(v) = doc.key(d, k).map(|v| doc.numbers(v)) {
                let p = v.as_chunks::<2>().0.iter().flat_map(|p| {
                    let (x, y) = u.apply(p[0], p[1]);
                    [Object::Real(x), Object::Real(y)]
                });
                new.push((k, Object::Array(p.collect())));
            }
        }
        if let Some(v) = doc.key(d, "InkList").and_then(|v| v.as_array().ok()) {
            let lists = v.iter().map(|l| {
                let p = doc.numbers(doc.get(l));
                Object::Array(
                    p.as_chunks::<2>()
                        .0
                        .iter()
                        .flat_map(|p| {
                            let (x, y) = u.apply(p[0], p[1]);
                            [Object::Real(x), Object::Real(y)]
                        })
                        .collect(),
                )
            });
            new.push(("InkList", Object::Array(lists.collect())));
        }
        let d = doc.dict_mut(id)?;
        for (k, v) in new {
            d.set(k, v);
        }
    }
    Ok(())
}
pub fn set_link(doc: &mut Doc, id: ObjectId, areas: &[[f64; 4]]) -> Result<()> {
    let Some(all) = areas.iter().copied().reduce(union) else {
        return Ok(());
    };
    let d = doc.dict_mut(id)?;
    d.set("Rect", crate::doc::rect(all));
    if areas.len() > 1 {
        let q = areas
            .iter()
            .flat_map(|r| [r[0], r[3], r[2], r[3], r[0], r[1], r[2], r[1]])
            .map(Object::Real);
        d.set("QuadPoints", Object::Array(q.collect()));
    } else {
        d.remove(b"QuadPoints");
    }
    Ok(())
}

/// Content that makes way for a paragraph that grew.
pub struct Follow {
    pub blocks: Vec<usize>,
    pictures: Vec<usize>,
    shapes: Vec<usize>,
    areas: Vec<[f64; 4]>,
    by: Matrix,
}
/// Finds what to move down by `grown`, or None when nothing needs to move or there is no room.
pub fn make_room(c: &Contents, all: &[Block], k: usize, geo: &PageGeo, grown: f64) -> Option<Follow> {
    room(c, all, k, geo, grown, false)
}
/// Moves a paragraph itself as well, to make room above it.
pub fn make_room_above(c: &Contents, all: &[Block], k: usize, geo: &PageGeo, grown: f64) -> Option<Follow> {
    room(c, all, k, geo, grown, true)
}
fn room(c: &Contents, all: &[Block], k: usize, geo: &PageGeo, grown: f64, whole: bool) -> Option<Follow> {
    let b = &all[k];
    let frame = turn(-b.angle);
    let page = frame.bounds(geo.crop);
    let mut me = b.bounds();
    if whole {
        me[1] = me[3];
    }
    let rules: Vec<Item> = with_rules(all, &[Item::Text(k)]);
    let mut list: Vec<(Item, [f64; 4])> = vec![];
    for i in (0..all.len()).map(Item::Text) {
        list.push((i, frame.bounds(bounds(c, all, i)?)));
    }
    for i in (0..c.pictures.len()).map(Item::Picture) {
        list.push((i, frame.bounds(bounds(c, all, i)?)));
    }
    for (i, s) in c.shapes.iter().enumerate() {
        // Limits themselves are not visible; what they hold is.
        if s.lead > 0 && !s.clips {
            list.push((Item::Shape(i), frame.bounds(s.bounds)));
        }
    }
    list.retain(|x| whole || !rules.contains(&x.0));
    list.sort_by(|a, b| b.1[3].total_cmp(&a.1[3]));
    let edge = me[1] + 0.25 * b.size();
    let e = b.size();
    let (mut taken, mut wide): (Vec<usize>, Vec<[f64; 4]>) = (vec![], vec![[me[0], me[1], me[2], edge]]);
    let mut cur = me[1];
    loop {
        let n = taken.len();
        for (i, (item, q)) in list.iter().enumerate() {
            if taken.contains(&i) || q[3] > edge {
                continue;
            }
            let beside = |w: &[f64; 4]| q[0] < w[2] - 0.1 && q[2] > w[0] + 0.1 && q[3] <= w[3] + 0.5;
            // A list marker belongs to the text beside it.
            let marks = q[2] - q[0] < 3.0 * e
                && taken.iter().any(|t| {
                    let w = list[*t].1;
                    matches!(list[*t].0, Item::Text(_))
                        && q[3] < w[3] + 0.3 * e
                        && q[1] > w[3] - 1.5 * e
                        && w[0] - q[2] < 3.0 * e
                        && w[0] > q[0]
                });
            if !(wide.iter().any(beside) || marks) {
                continue;
            }
            if !marks && cur - q[3] >= grown + b.leading.max(e) {
                continue;
            }
            taken.push(i);
            cur = cur.min(q[1]);
            if !matches!(item, Item::Text(_)) || marks {
                wide.push(*q);
            } else if q[2] - q[0] > 3.0 * e {
                wide.push([q[0], q[1], q[2], q[3]]);
            }
        }
        if taken.len() == n {
            break;
        }
    }
    if taken.is_empty() {
        return None;
    }
    let low = taken.iter().map(|i| list[*i].1[1]).fold(f64::MAX, f64::min);
    let margin = (list.iter().map(|x| x.1[1]).fold(f64::MAX, f64::min) - page[1]).clamp(0.0, 18.0);
    if low - grown < page[1] + margin - 0.01 {
        return None;
    }
    // Something that starts above and ends below, such as a border, must still contain what moves.
    for (i, (_, q)) in list.iter().enumerate() {
        let around = q[3] > edge && q[1] < me[1] && q[0] < me[2] && q[2] > me[0];
        if !taken.contains(&i) && around && q[1] > low - grown && q[1] <= low + 0.1 {
            return None;
        }
    }
    // A paragraph can't be moved out of the frame it stands in.
    let own = b.bounds();
    let frames = |q: &[f64; 4]| {
        q[3] > edge && q[1] < own[1] && q[0] <= own[0] && q[2] >= own[2] && q[3] - q[1] < 0.6 * (page[3] - page[1])
    };
    if whole
        && list
            .iter()
            .enumerate()
            .any(|(i, x)| !taken.contains(&i) && frames(&x.1))
    {
        return None;
    }
    // Nor may it run into something that stays.
    for t in &taken {
        let q = list[*t].1;
        for (i, (item, o)) in list.iter().enumerate() {
            let stays = !taken.contains(&i) && o[3] <= q[1] + 0.1 && o[0] < q[2] && o[2] > q[0];
            if stays && o[3] > q[1] - grown && matches!(item, Item::Text(_) | Item::Picture(_)) {
                return None;
            }
        }
    }
    let (x, y) = turn(b.angle).apply(0.0, -grown);
    let by = Matrix::translate(x, y);
    let mut f = Follow {
        blocks: vec![],
        pictures: vec![],
        shapes: vec![],
        areas: vec![],
        by,
    };
    for i in taken {
        let item = list[i].0;
        let old = bounds(c, all, item)?;
        let clip = match item {
            Item::Text(k) => c.shows[all[k].rows[0].items[0].show].at.clip,
            Item::Picture(k) => c.pictures[k].at.clip,
            Item::Shape(k) => c.shapes[k].at.clip,
        };
        if !within(by.bounds(old), clip) && within(old, clip) {
            return None;
        }
        f.areas.push(old);
        match item {
            Item::Text(k) => f.blocks.push(k),
            Item::Picture(k) => f.pictures.push(k),
            Item::Shape(k) => f.shapes.push(k),
        }
    }
    Some(f)
}
impl Follow {
    fn shows<'a>(&'a self, all: &'a [Block]) -> impl Iterator<Item = usize> + 'a {
        self.blocks
            .iter()
            .flat_map(move |b| all[*b].rows.iter().flat_map(|r| r.shows.iter().copied()))
    }
    pub fn patches(&self, c: &Contents, all: &[Block]) -> Result<Vec<Patch>> {
        let mut v = vec![];
        for s in self.shows(all) {
            v.push(shift_text(&c.shows[s], self.by)?);
        }
        let mut around = |p: &Place, path: &[usize], lead: usize| -> Result<()> {
            let before = vec![op("q", vec![]), exact("cm", nudge(p, self.by)?)];
            v.push(Patch::around(path, lead, before, vec![op("Q", vec![])], true, None));
            Ok(())
        };
        for k in &self.pictures {
            around(&c.pictures[*k].at, &c.pictures[*k].path, 0)?;
        }
        for k in &self.shapes {
            around(&c.shapes[*k].at, &c.shapes[*k].path, c.shapes[*k].lead)?;
        }
        Ok(v)
    }
    pub fn touch(&self, all: &[Block], t: &mut Touched) {
        t.shows.extend(self.shows(all));
        t.pictures.extend(&self.pictures);
        t.shapes.extend(&self.shapes);
    }
    pub fn annotations(&self, doc: &mut Doc, page: ObjectId) -> Result<()> {
        move_annotations(doc, page, &self.areas, self.by)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn painting_the_first_rtl_word_first_preserves_glyph_positions_and_ink() {
        let mut d = Doc::open(include_bytes!("../tests/made/arabic.pdf"), None).unwrap();
        let id = d.page(0).unwrap();
        let geo = d.geo(id).unwrap();
        let c = walk::walk(&d, id).unwrap();
        let blocks = block::blocks(&c, &geo);
        let b = blocks.iter().find(|b| b.text().contains("(2024)")).unwrap();
        let u = Matrix::translate(-180., -240.)
            .then(Matrix::scale(0.9, 0.9))
            .then(Matrix::rotate(-10.))
            .then(Matrix::translate(180., 240.));
        let patches = b
            .rows
            .iter()
            .flat_map(|r| &r.shows)
            .map(|&k| shift_text(&c.shows[k], u).unwrap())
            .collect();
        apply(&mut d, id, patches).unwrap();
        let snapshot = |doc: &Doc| {
            let bytes = doc.single(0).unwrap().save_quickly().unwrap();
            let image = crate::Pdfium::get()
                .unwrap()
                .open(bytes, None)
                .unwrap()
                .render(0, 288.)
                .unwrap();
            let mut glyphs = Vec::new();
            for s in walk::walk(doc, id).unwrap().shows {
                for g in s.glyphs {
                    let (x, y) = s.matrix.apply(g.x, s.rise);
                    glyphs.push((g.code, (x * 1000.).round() as i64, (y * 1000.).round() as i64));
                }
            }
            glyphs.sort_unstable();
            (image, glyphs)
        };
        let before = snapshot(&d);
        assert!(start_on_right(&mut d, id, b, &c, u).unwrap());
        let after = snapshot(&d);
        assert_eq!(before.1, after.1);
        // A reader may truncate fractional CID widths before adding them. At 288 dpi the
        // accumulated difference for this word is below one pixel. Check both directions.
        assert_eq!(before.0.dimensions(), after.0.dimensions());
        for (src, dst) in [(&before.0, &after.0), (&after.0, &before.0)] {
            for (x, y, p) in src.enumerate_pixels() {
                if p[0] < 128 && dst.get_pixel(x, y)[0] >= 128 {
                    assert!(
                        (y.saturating_sub(1)..=(y + 1).min(dst.height() - 1))
                            .any(|j| (x.saturating_sub(1)..=(x + 1).min(dst.width() - 1))
                                .any(|i| dst.get_pixel(i, j)[0] < 128)),
                        "ink lost at ({x}, {y})"
                    );
                }
            }
        }
    }
}
