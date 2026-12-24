//! Changing original page content: text, images and their occurrences.
use crate::{
    doc::Doc,
    font::{Fonts, Style},
    walk::{self, Contents, Line, Show},
};
use ff_core::{FfError, Outcome, Replacement, Result};
use lopdf::{content::Operation, Dictionary, Object, ObjectId};

type Ops = Vec<Operation>;

/// Edits the operator at `path`, cloning every shared form on the way so other uses stay untouched.
pub fn edit_at(
    doc: &mut Doc,
    page: ObjectId,
    path: &[usize],
    f: &mut dyn FnMut(&mut Ops, usize, &mut Dictionary) -> Result<()>,
) -> Result<()> {
    let mut res = doc.resources(page);
    let mut ops = walk::decode(&doc.page_content(page)?)?;
    descend(doc, &mut ops, &mut res, path, f)?;
    doc.set_page_content(page, walk::encode(ops)?)?;
    doc.dict_mut(page)?.set("Resources", res);
    Ok(())
}
fn descend(
    doc: &mut Doc,
    ops: &mut Ops,
    res: &mut Dictionary,
    path: &[usize],
    f: &mut dyn FnMut(&mut Ops, usize, &mut Dictionary) -> Result<()>,
) -> Result<()> {
    let stale = || FfError::edit("the page changed since it was selected");
    let (&i, rest) = path.split_first().ok_or_else(stale)?;
    if i >= ops.len() {
        return Err(stale());
    }
    for k in ["Font", "XObject", "ExtGState", "ColorSpace"] {
        if let Some(d) = doc.sub(res, k).cloned() {
            res.set(k, d);
        }
    }
    if rest.is_empty() {
        return f(ops, i, res);
    }
    let key = ops[i]
        .operands
        .first()
        .and_then(|o| o.as_name().ok())
        .ok_or_else(stale)?
        .to_vec();
    let mut xo = doc.sub(res, "XObject").cloned().unwrap_or_default();
    let form = xo
        .get(&key)
        .map(|o| doc.get(o).clone())
        .ok()
        .and_then(|o| match o {
            Object::Stream(s) => Some(s),
            _ => None,
        })
        .ok_or_else(stale)?;
    let mut inner = walk::decode(&doc.stream_data(&form)?)?;
    let mut r = doc.sub(&form.dict, "Resources").unwrap_or(res).clone();
    descend(doc, &mut inner, &mut r, rest, f)?;
    let mut dict = form.dict.clone();
    for k in ["Filter", "DecodeParms", "Length", "StructParent", "StructParents"] {
        dict.remove(k.as_bytes());
    }
    dict.set("Resources", r);
    let id = doc.add_stream(dict, walk::encode(inner)?);
    let n = crate::doc::add_named(&mut xo, "Fc", id.into());
    res.set("XObject", xo);
    ops[i].operands[0] = crate::doc::name(&n);
    Ok(())
}

/// One planned change to the operators of a stream.
pub struct Patch {
    home: Vec<usize>,
    first: usize,
    last: usize,
    act: Act,
}
enum Act {
    /// Takes the replacement text from a tag.
    Unsay(Dictionary),
    /// Swaps a text operator for others, keeping the line movement it implies.
    Show(Ops),
    /// Puts operators around a range, or replaces it when `keep` is false.
    Around {
        before: Ops,
        after: Ops,
        keep: bool,
        paint: Option<&'static str>,
    },
    /// Repeats a range at the very end or start of the stream.
    Lift {
        before: Ops,
        after: Ops,
        front: bool,
    },
    After(Ops),
}
impl Patch {
    /// For a tag whose contents change: what it says they stand for would no longer be true.
    pub fn unsay(t: &walk::Tag) -> Self {
        let (last, home) = t.path.split_last().map_or((0, &[][..]), |(l, h)| (*l, h));
        Self {
            home: home.to_vec(),
            first: last,
            last,
            act: Act::Unsay(t.rest.clone()),
        }
    }
    pub fn show(s: &Show, new: Ops) -> Self {
        let (last, home) = s.path.split_last().map_or((0, &[][..]), |(l, h)| (*l, h));
        Self {
            home: home.to_vec(),
            first: last,
            last,
            act: Act::Show(new),
        }
    }
    pub fn around(
        path: &[usize],
        lead: usize,
        before: Ops,
        after: Ops,
        keep: bool,
        paint: Option<&'static str>,
    ) -> Self {
        let (last, home) = path.split_last().map_or((0, &[][..]), |(l, h)| (*l, h));
        Self {
            home: home.to_vec(),
            first: last - lead,
            last,
            act: Act::Around {
                before,
                after,
                keep,
                paint,
            },
        }
    }
    pub fn shape(s: &walk::Shape, new: Ops) -> Self {
        Self::around(&s.path, s.lead, new, vec![], false, None)
    }
    pub fn lift(path: &[usize], lead: usize, before: Ops, after: Ops, front: bool) -> Self {
        let (last, home) = path.split_last().map_or((0, &[][..]), |(l, h)| (*l, h));
        Self {
            home: home.to_vec(),
            first: last - lead,
            last,
            act: Act::Lift { before, after, front },
        }
    }
    pub fn after(home: &[usize], new: Ops) -> Self {
        Self {
            home: home.to_vec(),
            first: 0,
            last: 0,
            act: Act::After(new),
        }
    }
}
/// The painting operator on its own, without the line movement `'` and `"` add.
fn bare(o: &Operation) -> Operation {
    match o.operator.as_str() {
        "'" | "\"" => Operation::new("Tj", o.operands.last().cloned().into_iter().collect()),
        _ => o.clone(),
    }
}

/// Carries out all changes to a page at once. Operands that are references become named resources.
pub fn apply(doc: &mut Doc, page: ObjectId, patches: Vec<Patch>) -> Result<()> {
    // A page nobody has written on has nothing to put anything after.
    if walk::decode(&doc.page_content(page)?)?.is_empty() {
        doc.set_page_content(page, b"q Q".to_vec())?;
    }
    let mut homes: Vec<Vec<usize>> = patches.iter().map(|p| p.home.clone()).collect();
    homes.sort_by(|a, b| b.len().cmp(&a.len()).then(a.cmp(b)));
    homes.dedup();
    for home in homes {
        let mut mine: Vec<&Patch> = patches.iter().filter(|p| p.home == home).collect();
        mine.sort_by_key(|p| std::cmp::Reverse(p.first));
        let mut path = home.clone();
        path.push(0);
        edit_at(doc, page, &path, &mut |ops, _, res| {
            let original = ops.clone();
            let (mut head, mut tail): (Ops, Ops) = (vec![], vec![]);
            // In reading order, so lifted things keep their stacking among themselves.
            for p in mine.iter().rev() {
                match &p.act {
                    Act::Lift { before, after, front } => {
                        let to = if *front { &mut tail } else { &mut head };
                        to.extend(before.iter().cloned());
                        to.extend(original.get(p.first..=p.last).unwrap_or(&[]).iter().map(bare));
                        to.extend(after.iter().cloned());
                    }
                    Act::After(v) => tail.extend(v.iter().cloned()),
                    _ => {}
                }
            }
            for p in &mine {
                if p.last >= original.len() {
                    return Err(FfError::edit("the page changed since it was selected"));
                }
                match &p.act {
                    Act::Show(v) => splice(ops, p.first, v.clone()),
                    Act::Unsay(rest) => {
                        if let Some(o) = ops[p.first].operands.get_mut(1) {
                            *o = Object::Dictionary(rest.clone());
                        }
                    }
                    Act::Around {
                        before,
                        after,
                        keep,
                        paint,
                    } => {
                        let mut v = before.clone();
                        if *keep {
                            v.extend(ops[p.first..=p.last].iter().map(bare));
                            if let (Some(o), Some(l)) = (paint, v.last_mut()) {
                                l.operator = (*o).to_owned();
                            }
                        }
                        v.extend(after.iter().cloned());
                        ops.splice(p.first..=p.last, v);
                    }
                    _ => {}
                }
            }
            if !head.is_empty() || !tail.is_empty() {
                // Isolate the original so additions start from a clean state.
                let mut depth = 0usize;
                ops.retain(|o| match o.operator.as_str() {
                    "q" => {
                        depth += 1;
                        true
                    }
                    "Q" if depth == 0 => false,
                    "Q" => {
                        depth -= 1;
                        true
                    }
                    _ => true,
                });
                let mut v = head;
                v.push(Operation::new("q", vec![]));
                v.append(ops);
                v.extend((0..=depth).map(|_| Operation::new("Q", vec![])));
                v.append(&mut tail);
                *ops = v;
            }
            for (o, table, prefix) in [
                ("Tf", "Font", "Ts"),
                ("gs", "ExtGState", "Gs"),
                ("Do", "XObject", "Im"),
                ("cs", "ColorSpace", "Cs"),
            ] {
                let mut d = match res.get(table.as_bytes()) {
                    Ok(Object::Dictionary(d)) => d.clone(),
                    _ => Dictionary::new(),
                };
                let mut used = false;
                for x in ops.iter_mut().filter(|x| x.operator == o) {
                    let Some(Object::Reference(id)) = x.operands.first() else {
                        continue;
                    };
                    let id = *id;
                    let known = d.iter().find(|(_, v)| v.as_reference().is_ok_and(|r| r == id));
                    let n = match known {
                        Some((k, _)) => k.clone(),
                        None => crate::doc::add_named(&mut d, prefix, id.into()).into_bytes(),
                    };
                    x.operands[0] = Object::Name(n);
                    used = true;
                }
                if used {
                    res.set(table, d);
                }
            }
            Ok(())
        })?;
    }
    Ok(())
}

#[derive(Clone)]
enum Piece {
    Original { code: u32, x: f64, natural: f64 },
    Substitute { glyph: crate::font::Glyph, x: f64 },
}

/// Longest shared prefix and suffix in whole glyphs, so untouched kerning and justification survive.
fn difference<'a>(l: &Line, new: &'a str) -> (usize, usize, &'a str) {
    let g = &l.glyphs;
    // Glyph text without the spaces inferred from gaps maps imperfectly; compare on the reported text.
    let mut starts = vec![0usize];
    let mut at = 0;
    for x in g {
        let mut rest = &l.text[at..];
        if !rest.starts_with(x.text.as_str()) {
            rest = rest.strip_prefix(' ').unwrap_or(rest);
            at = l.text.len() - rest.len();
        }
        at = (at + x.text.len()).min(l.text.len());
        starts.push(at);
    }
    let mut a = 0;
    while a < g.len()
        && new
            .as_bytes()
            .get(..starts[a + 1])
            .is_some_and(|p| p == &l.text.as_bytes()[..starts[a + 1]])
        && new.is_char_boundary(starts[a + 1])
    {
        a += 1;
    }
    let mut b = g.len();
    while b > a {
        let tail = &l.text[starts[b - 1]..];
        if new.len() < starts[a] + tail.len() || !new.ends_with(tail) {
            break;
        }
        b -= 1;
    }
    let tail = l.text.len() - starts[b];
    (a, b, &new[starts[a]..new.len() - tail])
}

fn word_start(l: &Line, mut a: usize) -> usize {
    while a > 0
        && l.glyphs[a - 1].text != " "
        && l.glyphs[a].x - (l.glyphs[a - 1].x + l.glyphs[a - 1].advance) < l.glyphs[a].advance.max(0.1)
    {
        a -= 1;
    }
    a
}

/// Rewrites one line. The operator's total advance is unchanged, so whatever follows stays in place.
pub fn replace_line(
    doc: &mut Doc,
    page: ObjectId,
    c: &Contents,
    l: &Line,
    new: &str,
    substitute: bool,
    fit: bool,
) -> Result<()> {
    let s = &c.shows[l.shows[0]];
    if !s.font.blocked.is_empty() && !substitute {
        return Err(FfError::UnsupportedFont {
            font: s.font.name.clone(),
            detail: s.font.blocked.clone(),
        });
    }
    if s.mode == 3 {
        return Err(FfError::edit(
            "this is a hidden recognition layer; the visible picture would not change",
        ));
    }
    if new.contains(['\n', '\r', '\t']) {
        return Err(FfError::edit("a line cannot contain line breaks"));
    }
    let (mut a, b, _) = difference(l, new);
    let mut mid = difference(l, new).2.to_owned();
    let missing: Vec<char> = mid
        .chars()
        .filter(|ch| s.font.encode(*ch).is_none() && *ch != ' ')
        .collect();
    let use_sub = !missing.is_empty() || !s.font.blocked.is_empty();
    if use_sub && !substitute {
        return Err(FfError::UnsupportedFont {
            font: s.font.name.clone(),
            detail: format!("missing “{}”", missing.iter().collect::<String>()),
        });
    }
    if use_sub {
        // Swap whole words rather than mixing two typefaces inside one.
        let w = if a < l.glyphs.len() || a > 0 {
            word_start(l, a.min(l.glyphs.len().saturating_sub(1))).min(a)
        } else {
            a
        };
        mid = l.glyphs[w..a].iter().map(|g| g.text.as_str()).collect::<String>() + &mid;
        a = w;
    }
    let origin = |i: usize| {
        l.glyphs
            .get(i)
            .map(|g| g.x)
            .unwrap_or_else(|| l.glyphs.last().map_or(0.0, |g| g.x + g.advance))
    };
    let (mut fonts, start) = (Fonts::default(), origin(a));
    let mut pieces: Vec<Piece> = l.glyphs[..a]
        .iter()
        .map(|g| Piece::Original {
            code: g.code,
            x: g.x,
            natural: g.advance,
        })
        .collect();
    let mut x = start;
    if use_sub {
        for g in fonts.shape(&mid, Style::like(&s.font.name))? {
            let adv = (g.advance / 1000.0 * s.size + s.char_space) * s.stretch;
            pieces.push(Piece::Substitute { glyph: g, x });
            x += adv;
        }
    } else {
        for ch in mid.chars() {
            match s.font.encode(ch) {
                Some(code) => {
                    let mut adv = s.font.width(code) / 1000.0 * s.size + s.char_space;
                    if !s.font.is_wide() && code == 32 {
                        adv += s.word_space;
                    }
                    let adv = adv * s.stretch;
                    pieces.push(Piece::Original { code, x, natural: adv });
                    x += adv;
                }
                None => x += 0.25 * s.size * s.stretch,
            }
        }
    }
    let shift = x - origin(b);
    pieces.extend(l.glyphs[b..].iter().map(|g| Piece::Original {
        code: g.code,
        x: g.x + shift,
        natural: g.advance,
    }));
    // Tighten the whole line evenly so it keeps its original width.
    let end = origin(l.glyphs.len());
    if fit && shift > 0.0 && end > 0.0 {
        let k = end / (end + shift);
        if k < 0.75 {
            return Err(FfError::edit("the replacement is too long to condense into this line"));
        }
        for p in &mut pieces {
            match p {
                Piece::Original { x, .. } | Piece::Substitute { x, .. } => *x *= k,
            }
        }
    }

    let first_advance = s.advance;
    let own_key = s.font_key.clone();
    let size = s.size;
    let mut ids: Vec<(usize, ObjectId)> = vec![];
    for p in &pieces {
        if let Piece::Substitute { glyph, .. } = p {
            if !ids.iter().any(|i| i.0 == glyph.face) {
                ids.push((glyph.face, fonts.object(doc, glyph.face)));
            }
        }
    }
    let naturals: Vec<f64> = pieces
        .iter()
        .map(|p| match p {
            Piece::Original { natural, .. } => *natural,
            Piece::Substitute { glyph, .. } => (fonts.natural(glyph) / 1000.0 * s.size + s.char_space) * s.stretch,
        })
        .collect();
    let per = |d: f64| Object::Real(-d * 1000.0 / (s.size * s.stretch));

    // Later operators first, so earlier indexes stay valid.
    for &k in l.shows.iter().skip(1).rev() {
        let adv = c.shows[k].advance;
        edit_at(doc, page, &c.shows[k].path, &mut |ops, i, _| {
            splice(ops, i, vec![Operation::new("TJ", vec![Object::Array(vec![per(adv)])])]);
            Ok(())
        })?;
    }
    edit_at(doc, page, &s.path, &mut |ops, i, res| {
        let mut table = match res.get(b"Font") {
            Ok(Object::Dictionary(d)) => d.clone(),
            _ => Dictionary::new(),
        };
        let mut names = vec![];
        for (face, id) in &ids {
            names.push((*face, crate::doc::add_named(&mut table, "Ts", (*id).into())));
        }
        if !ids.is_empty() {
            res.set("Font", table);
        }
        let mut out = vec![];
        let (mut arr, mut pen, mut face) = (vec![], 0.0, None);
        for (p, nat) in pieces.iter().zip(&naturals) {
            let (x, f, bytes) = match p {
                Piece::Original { code, x, .. } => (
                    *x,
                    None,
                    if s.font.is_wide() {
                        (*code as u16).to_be_bytes().to_vec()
                    } else {
                        vec![*code as u8]
                    },
                ),
                Piece::Substitute { glyph, x } => (
                    *x + glyph.dx / 1000.0 * size,
                    Some(glyph.face),
                    glyph.cid.to_be_bytes().to_vec(),
                ),
            };
            if f != face {
                if !arr.is_empty() {
                    out.push(Operation::new("TJ", vec![Object::Array(std::mem::take(&mut arr))]));
                }
                let key = f
                    .and_then(|f| names.iter().find(|n| n.0 == f))
                    .map_or_else(|| own_key.clone(), |n| n.1.clone().into_bytes());
                out.push(Operation::new("Tf", vec![Object::Name(key), Object::Real(size)]));
                face = f;
            }
            if (x - pen).abs() > 0.0005 * size.abs() {
                arr.push(per(x - pen));
            }
            match arr.last_mut() {
                Some(Object::String(b, _)) => b.extend(bytes),
                _ => arr.push(Object::String(bytes, lopdf::StringFormat::Hexadecimal)),
            }
            pen = x + nat;
        }
        if (first_advance - pen).abs() > 0.0005 * size.abs() {
            arr.push(per(first_advance - pen));
        }
        if !arr.is_empty() {
            out.push(Operation::new("TJ", vec![Object::Array(arr)]));
        }
        if face.is_some() {
            out.push(Operation::new(
                "Tf",
                vec![Object::Name(own_key.clone()), Object::Real(size)],
            ));
        }
        splice(ops, i, out);
        Ok(())
    })?;
    if use_sub {
        doc.warn(
            "font-substituted",
            format!("{} was replaced for the changed words", s.font.name),
        );
    }
    fonts.finish(doc)
}

/// Replaces a show operator, keeping the line movement and spacing `'` and `"` imply.
fn splice(ops: &mut Ops, i: usize, new: Vec<Operation>) {
    let old = &ops[i];
    let mut v = vec![];
    if old.operator == "\"" {
        v.push(Operation::new("Tw", vec![old.operands[0].clone()]));
        v.push(Operation::new("Tc", vec![old.operands[1].clone()]));
    }
    if matches!(old.operator.as_str(), "'" | "\"") {
        v.push(Operation::new("T*", vec![]));
    }
    v.extend(new);
    ops.splice(i..=i, v);
}

#[allow(clippy::too_many_arguments)]
pub fn replace_run(
    doc: &mut Doc,
    page: usize,
    run: usize,
    old: &str,
    new: &str,
    substitute: bool,
    fit: bool,
) -> Result<()> {
    let id = doc.page(page)?;
    let c = walk::walk(doc, id)?;
    let ls = walk::lines(&c);
    // The old text doubles as a revision check.
    let l = ls
        .get(run)
        .filter(|l| l.text == old)
        .ok_or_else(|| FfError::edit("the page changed since it was selected"))?;
    if new == old {
        return Ok(());
    }
    let after = overflow(doc, id, &c, l, new)?;
    replace_line(doc, id, &c, l, new, substitute, fit)?;
    doc.drop_actual_text(id)?;
    if !fit {
        if let Some(m) = after {
            doc.warn("text-overflow", m);
        }
    }
    Ok(())
}

/// Reports a replacement that would reach past the page edge or the next text on the line.
fn overflow(doc: &Doc, page: ObjectId, c: &Contents, l: &Line, new: &str) -> Result<Option<String>> {
    let s: &Show = &c.shows[l.shows[0]];
    let end = l.glyphs.last().map_or(0.0, |g| g.x + g.advance);
    let mean = end / l.glyphs.len().max(1) as f64;
    let est = new
        .chars()
        .map(|ch| {
            s.font
                .encode(ch)
                .map_or(mean, |k| s.font.width(k) / 1000.0 * s.size * s.stretch)
        })
        .sum::<f64>();
    if est <= end {
        return Ok(None);
    }
    let grown = s.matrix.bounds([end, 0.0, est, s.size * 0.7]);
    let g = doc.geo(page)?;
    if grown[2] > g.crop[2] || grown[0] < g.crop[0] || grown[3] > g.crop[3] || grown[1] < g.crop[1] {
        return Ok(Some("the line now reaches past the page edge".into()));
    }
    let hits = walk::lines(c).iter().any(|o| {
        o.shows != l.shows && {
            let b = walk::line_box(c, o, 0..o.glyphs.len());
            b[0] < grown[2] && b[2] > grown[0] && b[1] + 1.0 < grown[3] && b[3] - 1.0 > grown[1]
        }
    });
    Ok(hits.then(|| "the line now overlaps other text".into()))
}

pub struct Replaced {
    pub done: usize,
    pub skipped: usize,
    pub list: Vec<Replacement>,
}
/// What to find and how to replace it. Nothing else moves and no other font is used unless asked for.
#[derive(Default)]
pub struct Replace<'a> {
    pub find: &'a str,
    pub new: &'a str,
    pub case: bool,
    pub whole: bool,
    pub substitute: bool,
    pub push: bool,
    pub fit: ff_core::TextFit,
    pub skip: &'a [usize],
    pub expect: Option<usize>,
}
pub fn find_replace(doc: &mut Doc, pages: &[usize], q: &Replace) -> Result<Replaced> {
    if q.find.is_empty() {
        return Err(FfError::invalid("enter the text to find"));
    }
    let mut list: Vec<Replacement> = vec![];
    for &p in pages {
        let id = doc.page(p)?;
        let geo = doc.geo(id)?;
        let mut from = 0;
        loop {
            // Read again after each change, since operator positions move. Paragraphs keep their order.
            let c = walk::walk(doc, id)?;
            let all = crate::block::blocks(&c, &geo);
            let Some((k, old, m)) = all.iter().enumerate().skip(from).find_map(|(k, b)| {
                let old = b.text();
                let m = matches(&old, q.find, q.case, q.whole);
                (!m.is_empty()).then_some((k, old, m))
            }) else {
                break;
            };
            from = k + 1;
            let first = list.len();
            let near = |t: &str, back: bool| -> String {
                let cut = |c: &char| *c != '\n';
                if back {
                    let v: Vec<char> = t.chars().rev().take(32).take_while(cut).collect();
                    v.into_iter().rev().collect()
                } else {
                    t.chars().take(32).take_while(cut).collect()
                }
            };
            let units = |b: usize| old[..b].encode_utf16().count();
            for (n, (a, b)) in m.iter().enumerate() {
                list.push(Replacement {
                    page: p,
                    areas: all[k]
                        .areas(units(*a), units(*b))
                        .into_iter()
                        .map(|r| geo.user_to_area(r))
                        .collect(),
                    before: near(&old[..*a], true),
                    found: old[*a..*b].to_owned(),
                    after: near(&old[*b..], false),
                    outcome: if q.skip.contains(&(first + n)) {
                        Outcome::LeftOut
                    } else {
                        Outcome::Replaced
                    },
                    detail: String::new(),
                });
            }
            let mine = &mut list[first..];
            let (mut t, mut at) = (String::new(), 0);
            for (r, (a, b)) in mine.iter().zip(&m).filter(|x| x.0.outcome == Outcome::Replaced) {
                debug_assert_eq!(r.found, old[*a..*b]);
                t += &old[at..*a];
                t += q.new;
                at = *b;
            }
            if mine.iter().all(|r| r.outcome == Outcome::LeftOut) {
                continue;
            }
            t += &old[at..];
            let before = doc.warnings.len();
            let r = crate::reflow::edit_text(
                doc,
                &crate::reflow::Request {
                    page: p,
                    block: k,
                    linked: &[],
                    old: &old,
                    text: &t,
                    styles: &[],
                    align: None,
                    leading: None,
                    area: None,
                    substitute: q.substitute,
                    push: q.push,
                    fit: q.fit,
                    next: None,
                },
            );
            let (outcome, detail) = match r {
                Ok(d) => {
                    // Every place is listed, so one warning for each would only repeat it.
                    let said = doc.warnings.split_off(before.min(doc.warnings.len()));
                    let over = said
                        .iter()
                        .find(|w| w.code == "text-overflow")
                        .map(|w| w.detail.clone());
                    let fonts: Vec<&str> = d.missing.iter().map(|m| m.used.as_str()).collect();
                    match over {
                        Some(o) => (Outcome::Overlaps, o),
                        None if !fonts.is_empty() => (Outcome::SimilarFont, fonts.join(", ")),
                        None => continue,
                    }
                }
                Err(FfError::UnsupportedFont { font, detail }) => (Outcome::MissingFont, format!("{font}: {detail}")),
                Err(FfError::UnsupportedEdit { detail }) => (Outcome::Blocked, detail),
                Err(e) => return Err(e),
            };
            for r in mine.iter_mut().filter(|r| r.outcome == Outcome::Replaced) {
                r.outcome = outcome;
                r.detail = detail.clone();
            }
        }
    }
    if q.expect.is_some_and(|n| n != list.len()) {
        return Err(FfError::edit("the document changed since the matches were listed"));
    }
    let count = |o: &[Outcome]| list.iter().filter(|r| o.contains(&r.outcome)).count();
    let done = count(&[Outcome::Replaced, Outcome::Overlaps, Outcome::SimilarFont]);
    let skipped = count(&[Outcome::MissingFont, Outcome::Blocked]);
    if list.is_empty() {
        return Err(FfError::edit("no matching text was found"));
    }
    doc.warn("replaced", done.to_string());
    for (code, n) in [
        ("replace-skipped", skipped),
        ("replace-overlaps", count(&[Outcome::Overlaps])),
        ("replace-left-out", count(&[Outcome::LeftOut])),
    ] {
        if n > 0 {
            doc.warn(code, n.to_string());
        }
    }
    let mut fonts: Vec<String> = list
        .iter()
        .filter(|r| r.outcome == Outcome::SimilarFont)
        .map(|r| r.detail.clone())
        .collect();
    fonts.sort();
    fonts.dedup();
    if !fonts.is_empty() {
        doc.warn("font-similar", fonts.join(", "));
    }
    Ok(Replaced { done, skipped, list })
}
fn matches(t: &str, find: &str, case: bool, whole: bool) -> Vec<(usize, usize)> {
    let (tc, fc): (Vec<(usize, char)>, Vec<char>) = (t.char_indices().collect(), find.chars().collect());
    let eq = |a: char, b: char| a == b || !case && a.to_lowercase().eq(b.to_lowercase());
    let (mut out, mut i) = (vec![], 0);
    while i + fc.len() <= tc.len() {
        let edge = |k: Option<&(usize, char)>| k.is_none_or(|c| !c.1.is_alphanumeric());
        if tc[i..i + fc.len()].iter().zip(&fc).all(|(a, b)| eq(a.1, *b))
            && (!whole || edge(i.checked_sub(1).and_then(|k| tc.get(k))) && edge(tc.get(i + fc.len())))
        {
            out.push((tc[i].0, tc.get(i + fc.len()).map_or(t.len(), |c| c.0)));
            i += fc.len();
        } else {
            i += 1;
        }
    }
    out
}
impl Doc {
    /// Replacement text in tags would otherwise keep the old wording.
    pub(crate) fn drop_actual_text(&mut self, page: ObjectId) -> Result<()> {
        let data = self.page_content(page)?;
        if !data.windows(10).any(|w| w == b"ActualText") {
            return Ok(());
        }
        let mut ops = walk::decode(&data)?;
        for o in &mut ops {
            if o.operator == "BDC" {
                if let Some(Object::Dictionary(d)) = o.operands.get_mut(1) {
                    d.remove(b"ActualText");
                }
            }
        }
        self.set_page_content(page, walk::encode(ops)?)
    }
}

pub fn replace_image(doc: &mut Doc, page: usize, object: usize, bytes: &[u8], everywhere: bool) -> Result<()> {
    let id = doc.page(page)?;
    let c = walk::walk(doc, id)?;
    let p = c
        .pictures
        .get(object)
        .ok_or_else(|| FfError::edit("the page changed since it was selected"))?;
    let old =
        p.id.ok_or_else(|| FfError::edit("this picture is stored inside the page text and cannot be replaced"))?;
    let (new, w, h) = crate::images::embed(doc, bytes)?;
    if (w as f64 / h as f64 / (p.width.max(1) as f64 / p.height.max(1) as f64) - 1.0).abs() > 0.02 {
        doc.warn(
            "aspect-changed",
            "the new picture was fitted to the old picture's frame",
        );
    }
    if everywhere {
        let s = doc.d.objects.get(&new).cloned().unwrap_or(Object::Null);
        doc.d.objects.insert(old, s);
        return Ok(());
    }
    edit_at(doc, id, &p.path, &mut |ops, i, res| {
        // The caller resolved indirect resource dictionaries on the way down.
        let mut xo = match res.get(b"XObject") {
            Ok(Object::Dictionary(d)) => d.clone(),
            _ => return Err(FfError::edit("the page's picture table cannot be changed")),
        };
        let n = crate::doc::add_named(&mut xo, "Ir", new.into());
        res.set("XObject", xo);
        ops[i].operands[0] = crate::doc::name(&n);
        Ok(())
    })?;
    release_picture(doc, id, &p.path, old)
}
/// Lets go of a picture that this page no longer shows, so it can't be recovered from the saved file.
pub(crate) fn release_picture(doc: &mut Doc, page: ObjectId, path: &[usize], old: ObjectId) -> Result<()> {
    crate::pages::trim_resources(doc, page)?;
    let held = crate::walk::page_xobjects(doc, page).contains(&old);
    if held && (path.len() > 1 || !walk::walk(doc, page)?.pictures.iter().any(|x| x.id == Some(old))) {
        doc.warn(
            "picture-remains",
            "the old picture is no longer shown but is still stored in the file",
        );
    }
    Ok(())
}
pub fn delete_image(doc: &mut Doc, page: usize, object: usize) -> Result<()> {
    let id = doc.page(page)?;
    let c = walk::walk(doc, id)?;
    let p = c
        .pictures
        .get(object)
        .ok_or_else(|| FfError::edit("the page changed since it was selected"))?;
    edit_at(doc, id, &p.path, &mut |ops, i, _| {
        ops.remove(i);
        Ok(())
    })?;
    match p.id {
        Some(old) => release_picture(doc, id, &p.path, old),
        None => Ok(()),
    }
}
