//! Creating form fields, changing them, and finding places on a page that look made for filling in.
use crate::{
    doc::{name, rect, text, Doc},
    draw::Canvas,
    forms::{self, load, set_form, Field, COMBO, MULTILINE, RADIO, READ_ONLY, REQUIRED},
    rule, walk,
};
use ff_core::{Area, FfError, FieldKind, FieldRule, NewField, Result};
use lopdf::{Dictionary, Object, ObjectId};
use std::collections::{HashMap, HashSet};

const NO_TOGGLE: i64 = 1 << 14;

fn frame(w: f64, h: f64) -> String {
    format!("0.45 G 1 w 0.5 0.5 {:.2} {:.2} re S", w - 1.0, h - 1.0)
}
/// A circle from four curves.
fn ring(x: f64, y: f64, r: f64) -> String {
    let k = 0.5523 * r;
    format!(
        "{:.2} {y:.2} m {:.2} {:.2} {:.2} {:.2} {x:.2} {:.2} c {:.2} {:.2} {:.2} {:.2} {:.2} {y:.2} c {:.2} {:.2} {:.2} {:.2} {x:.2} {:.2} c {:.2} {:.2} {:.2} {:.2} {:.2} {y:.2} c h",
        x + r,
        x + r, y + k, x + k, y + r, y + r,
        x - k, y + r, x - r, y + k, x - r,
        x - r, y - k, x - k, y - r, y - r,
        x + k, y - r, x + r, y - k, x + r,
    )
}
fn look(doc: &mut Doc, ops: String, w: f64, h: f64) -> Object {
    Canvas {
        ops,
        ..Default::default()
    }
    .form(doc, [0.0, 0.0, w, h])
    .into()
}
fn states(on: &str, a: Object, b: Object) -> Dictionary {
    let mut n = Dictionary::new();
    n.set(on.as_bytes().to_vec(), a);
    n.set("Off", b);
    Dictionary::from_iter([("N", Object::Dictionary(n))])
}
fn widget(doc: &Doc, page: ObjectId, a: &Area) -> Result<(Dictionary, f64, f64)> {
    if a.w < 6.0 || a.h < 6.0 {
        return Err(FfError::invalid("draw a larger field"));
    }
    let g = doc.geo(page)?;
    let r = g.area_to_user(a);
    let mut mk = Dictionary::from_iter([("BC", Object::Array(vec![Object::Real(0.45); 3]))]);
    // Upright text on a rotated page needs the widget turned the other way.
    if g.rotation != 0 {
        mk.set("R", g.rotation as i64);
    }
    Ok((
        Dictionary::from_iter([
            ("Type", name("Annot")),
            ("Subtype", name("Widget")),
            ("Rect", rect(r)),
            ("F", 4.into()),
            ("P", page.into()),
            ("MK", Object::Dictionary(mk)),
        ]),
        r[2] - r[0],
        r[3] - r[1],
    ))
}

/// Adds fields that may calculate with each other, whatever their order.
pub fn add_all(doc: &mut Doc, list: &[NewField]) -> Result<()> {
    let linked = |f: &&NewField| f.rule.as_ref().is_some_and(|r| r.reckon.is_some());
    for f in list {
        let mut f = f.clone();
        if linked(&&f) {
            f.rule = None;
        }
        add(doc, &f)?;
    }
    for f in list.iter().filter(linked) {
        if let Some(r) = &f.rule {
            set_rule(doc, f.name.trim(), r)?;
        }
    }
    Ok(())
}
pub fn add(doc: &mut Doc, f: &NewField) -> Result<()> {
    let field = f.name.trim();
    if field.is_empty() || field.contains('.') {
        return Err(FfError::invalid("field names cannot be empty or contain a full stop"));
    }
    let page = doc.page(f.page)?;
    let old = load(doc).into_iter().find(|x| x.name == field);
    if let Some(o) = &old {
        // One more button for a group that exists already.
        if f.kind == FieldKind::Radio && o.flags & RADIO != 0 && f.options.len() == 1 && o.id != o.widgets[0] {
            return button(doc, page, &f.area, o.id, &f.options[0]);
        }
        return Err(FfError::invalid(format!("a field named “{field}” already exists")));
    }
    let (mut d, w, h) = widget(doc, page, &f.area)?;
    d.set("T", text(field));
    if !f.tooltip.is_empty() {
        d.set("TU", text(&f.tooltip));
    }
    let mut flags = if f.required { REQUIRED } else { 0 };
    let choices = || {
        let mut seen = HashSet::new();
        if f.options.is_empty() {
            return Err(FfError::invalid("add at least one choice"));
        }
        match f.options.iter().find(|o| !seen.insert(o.as_str())) {
            Some(o) => Err(FfError::invalid(format!("the choice “{o}” appears twice"))),
            None => Ok(Object::Array(f.options.iter().map(|o| text(o)).collect())),
        }
    };
    let mut written = f.rule.clone();
    match f.kind {
        FieldKind::Text | FieldKind::Multiline | FieldKind::Date => {
            d.set("FT", name("Tx"));
            if f.kind == FieldKind::Multiline {
                flags |= MULTILINE;
            }
            if f.kind == FieldKind::Date {
                let r = written.get_or_insert_default();
                r.date.get_or_insert_with(|| "yyyy-mm-dd".into());
            }
        }
        FieldKind::Dropdown | FieldKind::List => {
            d.set("FT", name("Ch"));
            d.set("Opt", choices()?);
            if f.kind == FieldKind::Dropdown {
                flags |= COMBO;
            }
        }
        FieldKind::Checkbox => {
            let on_name = f
                .options
                .first()
                .map(|s| s.trim())
                .filter(|s| !s.is_empty() && !s.eq_ignore_ascii_case("off"))
                .unwrap_or("Yes");
            let tick = match on_name.to_ascii_lowercase().as_str() {
                "cross" | "x" => format!(
                    "{} 0 G {:.2} w {:.2} {:.2} m {:.2} {:.2} l {:.2} {:.2} m {:.2} {:.2} l S",
                    frame(w, h),
                    (w * 0.1).max(1.0),
                    w * 0.22,
                    h * 0.22,
                    w * 0.78,
                    h * 0.78,
                    w * 0.78,
                    h * 0.22,
                    w * 0.22,
                    h * 0.78
                ),
                n if n.contains("circle") || n == "ring" => format!(
                    "{} 0 G 1 w {} S",
                    frame(w, h),
                    ring(w / 2.0, h / 2.0, w.min(h) / 2.0 - 0.75)
                ),
                n if n.contains("dot") => {
                    format!("{} 0 g {} f", frame(w, h), ring(w / 2.0, h / 2.0, w.min(h) / 2.0 - 1.5))
                }
                _ => format!(
                    "{} 0 G {:.2} w {:.2} {:.2} m {:.2} {:.2} l {:.2} {:.2} l S",
                    frame(w, h),
                    (w * 0.1).max(1.0),
                    w * 0.2,
                    h * 0.5,
                    w * 0.42,
                    h * 0.25,
                    w * 0.8,
                    h * 0.78
                ),
            };
            let (on_look, off_look) = (look(doc, tick, w, h), look(doc, frame(w, h), w, h));
            d.set("FT", name("Btn"));
            d.set("AS", name("Off"));
            d.set("V", name("Off"));
            d.set("AP", states(on_name, on_look, off_look));
        }
        FieldKind::Radio => {
            choices()?;
            let mut g = Dictionary::from_iter([
                ("FT", name("Btn")),
                ("T", text(field)),
                ("V", name("Off")),
                ("Ff", (flags | RADIO | NO_TOGGLE).into()),
                ("Kids", Object::Array(vec![])),
            ]);
            if !f.tooltip.is_empty() {
                g.set("TU", text(&f.tooltip));
            }
            let g = doc.d.add_object(g);
            // Choices stand below each other, spread over the area.
            let step = f.area.h / f.options.len() as f32;
            let side = step
                .min(f.area.w)
                .min(if f.options.len() > 1 { 18.0 } else { f32::MAX });
            if side < 6.0 {
                return Err(FfError::invalid("draw a larger field"));
            }
            for (i, o) in f.options.iter().enumerate() {
                let a = Area {
                    x: f.area.x,
                    y: f.area.y + step * i as f32 + (step - side) / 2.0,
                    w: side,
                    h: side,
                };
                button(doc, page, &a, g, o)?;
            }
            return register(doc, g, false);
        }
        FieldKind::Signature => {
            d.set("FT", name("Sig"));
            let n = look(doc, frame(w, h), w, h);
            d.set("AP", Dictionary::from_iter([("N", n)]));
        }
    }
    if matches!(d.get(b"FT"), Ok(Object::Name(t)) if t == b"Tx" || t == b"Ch") {
        d.set("DA", Object::string_literal("/Helv 0 Tf 0 g"));
        // An empty field shows its frame in every viewer.
        let n = look(doc, format!("{}\n/Tx BMC EMC", frame(w, h)), w, h);
        d.set("AP", Dictionary::from_iter([("N", n)]));
    }
    d.set("Ff", flags);
    let id = doc.d.add_object(d);
    crate::annot::attach(doc, page, id)?;
    register(doc, id, f.kind == FieldKind::Signature)?;
    if f.kind == FieldKind::List {
        forms::redraw(doc, field)?;
    }
    if let Some(r) = written.filter(|r| *r != FieldRule::default()) {
        set_rule(doc, field, &r)?;
    }
    Ok(())
}
fn register(doc: &mut Doc, id: ObjectId, sign: bool) -> Result<()> {
    let mut fs = forms::form(doc)
        .and_then(|f| doc.key(f, "Fields"))
        .and_then(|a| a.as_array().ok())
        .cloned()
        .unwrap_or_default();
    fs.push(id.into());
    let helv = Dictionary::from_iter([
        ("Type", name("Font")),
        ("Subtype", name("Type1")),
        ("BaseFont", name("Helvetica")),
        ("Encoding", name("WinAnsiEncoding")),
    ]);
    let form = forms::form(doc).cloned().unwrap_or_default();
    let mut dr = doc.sub(&form, "DR").cloned().unwrap_or_default();
    let mut fonts = doc.sub(&dr, "Font").cloned().unwrap_or_default();
    let add_font = !fonts.has(b"Helv");
    if add_font {
        fonts.set("Helv", Object::Dictionary(helv));
    }
    set_form(doc, |f| {
        f.set("Fields", Object::Array(fs));
        if sign {
            f.set("SigFlags", 1);
        }
        // The default appearance names Helvetica, so it must exist among the form's fonts.
        if add_font {
            dr.set("Font", Object::Dictionary(fonts));
            f.set("DR", Object::Dictionary(dr));
        }
    })
}
fn button(doc: &mut Doc, page: ObjectId, a: &Area, group: ObjectId, option: &str) -> Result<()> {
    let option = option.trim();
    if option.is_empty() || option.eq_ignore_ascii_case("off") {
        return Err(FfError::invalid("a choice cannot be empty or called Off"));
    }
    if load(doc).iter().find(|f| f.id == group).is_some_and(|f| {
        f.widgets
            .iter()
            .any(|w| forms::states(doc, *w).iter().any(|s| s == option))
    }) {
        return Err(FfError::invalid(format!("the choice “{option}” exists already")));
    }
    let (mut d, w, h) = widget(doc, page, a)?;
    let (x, y, r) = (w / 2.0, h / 2.0, w.min(h) / 2.0 - 0.75);
    let line = format!("0.45 G 1 w {} S", ring(x, y, r));
    let dot = format!("{line} 0 g {} f", ring(x, y, r * 0.5));
    let (on, off) = (look(doc, dot, w, h), look(doc, line, w, h));
    d.set("AP", states(option, on, off));
    d.set("AS", name("Off"));
    d.set("Parent", group);
    let id = doc.d.add_object(d);
    crate::annot::attach(doc, page, id)?;
    let mut kids = doc
        .key(doc.dict(group)?, "Kids")
        .and_then(|k| k.as_array().ok())
        .cloned()
        .unwrap_or_default();
    kids.push(id.into());
    doc.dict_mut(group)?.set("Kids", Object::Array(kids));
    Ok(())
}

fn find(doc: &Doc, field: &str) -> Result<Field> {
    load(doc)
        .into_iter()
        .find(|f| f.name == field)
        .ok_or_else(|| FfError::invalid(format!("there is no field named “{field}”")))
}
fn set_rule(doc: &mut Doc, field: &str, r: &FieldRule) -> Result<()> {
    let f = find(doc, field)?;
    if f.ty != b"Tx" {
        return Err(FfError::invalid(
            "only text fields can calculate or check what is typed",
        ));
    }
    if let Some(n) = r.from.iter().find(|n| *n != field && find(doc, n).is_err()) {
        return Err(FfError::invalid(format!("there is no field named “{n}”")));
    }
    let mut d = doc.dict(f.id)?.clone();
    rule::write(&mut d, r)?;
    *doc.dict_mut(f.id)? = d;
    order(doc)
}
/// Writes down in which order fields are calculated: first those that others depend on.
fn order(doc: &mut Doc) -> Result<()> {
    let all = load(doc);
    let from: HashMap<&str, Vec<String>> = all
        .iter()
        .filter_map(|f| {
            let r = rule::read(doc, doc.dict(f.id).ok()?).0?;
            r.reckon.is_some().then_some((f.name.as_str(), r.from))
        })
        .collect();
    fn visit<'a>(
        n: &'a str,
        from: &'a HashMap<&str, Vec<String>>,
        open: &mut Vec<&'a str>,
        done: &mut Vec<&'a str>,
    ) -> bool {
        if done.contains(&n) || !from.contains_key(n) {
            return true;
        }
        if open.contains(&n) {
            return false;
        }
        open.push(n);
        let ok = from[n].iter().all(|m| visit(m, from, open, done));
        open.pop();
        done.push(n);
        ok
    }
    let mut done = vec![];
    for f in &all {
        if !visit(&f.name, &from, &mut vec![], &mut done) {
            return Err(FfError::invalid(format!("“{}” would depend on its own result", f.name)));
        }
    }
    // Fields calculated by a script that isn't understood keep their place after these.
    let mut ids: Vec<Object> = done
        .iter()
        .filter_map(|n| all.iter().find(|f| f.name == *n))
        .map(|f| f.id.into())
        .collect();
    let old = forms::form(doc)
        .and_then(|f| doc.key(f, "CO"))
        .and_then(|a| a.as_array().ok())
        .cloned()
        .unwrap_or_default();
    ids.extend(old.into_iter().filter(|o| {
        o.as_reference().is_ok_and(|i| {
            all.iter().any(|f| f.id == i && !done.contains(&f.name.as_str()))
                && doc.dict(i).is_ok_and(|d| doc.sub(d, "AA").is_some_and(|a| a.has(b"C")))
        })
    }));
    set_form(doc, |f| {
        if ids.is_empty() {
            f.remove(b"CO");
        } else {
            f.set("CO", Object::Array(ids));
        }
    })
}

/// What stays as it is when left out.
#[derive(Default)]
pub struct Change<'a> {
    pub rename: Option<&'a str>,
    pub tooltip: Option<&'a str>,
    pub required: Option<bool>,
    pub read_only: Option<bool>,
    pub rule: Option<&'a FieldRule>,
}
pub fn change(doc: &mut Doc, field: &str, c: &Change) -> Result<()> {
    let f = find(doc, field)?;
    if let Some(r) = c.rule {
        set_rule(doc, field, r)?;
    }
    let mut flags = f.flags;
    for (bit, on) in [(REQUIRED, c.required), (READ_ONLY, c.read_only)] {
        if let Some(on) = on {
            flags = if on { flags | bit } else { flags & !bit };
        }
    }
    let d = doc.dict_mut(f.id)?;
    if flags != f.flags {
        d.set("Ff", flags);
    }
    match c.tooltip.map(str::trim) {
        Some("") => {
            d.remove(b"TU");
        }
        Some(t) => d.set("TU", text(t)),
        None => {}
    }
    let Some(new) = c.rename.map(str::trim).filter(|n| *n != field) else {
        return Ok(());
    };
    let (lead, last) = new.rsplit_once('.').unwrap_or(("", new));
    let same = field.rsplit_once('.').map_or("", |p| p.0);
    if last.is_empty() || lead != same {
        return Err(FfError::invalid("only the last part of a field’s name can change"));
    }
    if load(doc).iter().any(|f| f.name == new) {
        return Err(FfError::invalid(format!("a field named “{new}” already exists")));
    }
    doc.dict_mut(f.id)?.set("T", text(last));
    // Calculations name their fields, so they follow.
    for x in load(doc) {
        let Some(mut r) = rule::read(doc, doc.dict(x.id)?).0 else {
            continue;
        };
        if r.from.iter().any(|n| n == field) {
            r.from.iter_mut().filter(|n| *n == field).for_each(|n| *n = new.into());
            let mut d = doc.dict(x.id)?.clone();
            rule::write(&mut d, &r)?;
            *doc.dict_mut(x.id)? = d;
        }
    }
    Ok(())
}
pub fn delete(doc: &mut Doc, field: &str) -> Result<()> {
    let f = find(doc, field)?;
    if let Some(x) = load(doc).iter().find(|x| {
        x.id != f.id
            && doc
                .dict(x.id)
                .is_ok_and(|d| rule::read(doc, d).0.is_some_and(|r| r.from.iter().any(|n| n == field)))
    }) {
        return Err(FfError::invalid(format!(
            "“{}” is calculated from this field; change that first",
            x.name
        )));
    }
    for p in doc.page_ids() {
        let Some(a) = doc.key(doc.dict(p)?, "Annots").and_then(|a| a.as_array().ok()).cloned() else {
            continue;
        };
        let n = a.len();
        let left: Vec<Object> = a
            .into_iter()
            .filter(|o| !o.as_reference().is_ok_and(|i| f.widgets.contains(&i)))
            .collect();
        if left.len() != n {
            doc.dict_mut(p)?.set("Annots", Object::Array(left));
        }
    }
    forms::drop_orphans(doc)
}
/// Moves a field's widgets, or a whole radio group, to a new place and page.
pub fn move_field(doc: &mut Doc, field: &str, page: usize, a: &Area) -> Result<()> {
    if !a.x.is_finite()
        || !a.y.is_finite()
        || !a.w.is_finite()
        || !a.h.is_finite()
        || a.w < 1.0
        || a.h < 1.0
        || a.x < 0.0
        || a.y < 0.0
    {
        return Err(FfError::invalid("place the field inside the page"));
    }
    let target = doc.page(page)?;
    let target_geo = doc.geo(target)?;
    let (pw, ph) = target_geo.size();
    if a.x as f64 + a.w as f64 > pw + 1.0 || a.y as f64 + a.h as f64 > ph + 1.0 {
        return Err(FfError::invalid("place the field inside the page"));
    }
    let all = load(doc);
    let matched: Vec<&Field> = all.iter().filter(|f| f.name == field).collect();
    if matched.is_empty() {
        return Err(FfError::invalid(format!("there is no field named “{field}”")));
    }
    let redraw_kind = matched
        .first()
        .is_some_and(|f| matches!(f.ty.as_slice(), b"Tx" | b"Ch"));
    let mut seen = HashSet::new();
    let widgets: Vec<ObjectId> = matched
        .iter()
        .flat_map(|f| f.widgets.iter().copied())
        .filter(|w| seen.insert(*w))
        .collect();
    let mut places: HashMap<ObjectId, (usize, Area)> = HashMap::new();
    for (p, pid) in doc.page_ids().into_iter().enumerate() {
        let Ok(d) = doc.dict(pid) else { continue };
        let Some(arr) = doc.key(d, "Annots").and_then(|a| a.as_array().ok()) else {
            continue;
        };
        let geo = doc.geo(pid)?;
        for o in arr {
            let Some(id) = o.as_reference().ok() else { continue };
            if !widgets.contains(&id) || places.contains_key(&id) {
                continue;
            }
            let Some(r) = doc.dict(id).ok().and_then(|d| doc.rect_of(d, "Rect")) else {
                continue;
            };
            places.insert(id, (p, geo.user_to_area(r)));
        }
    }
    if places.is_empty() {
        return Err(FfError::damaged("the field has no place on a page"));
    }
    let min_x = places.values().map(|(_, x)| x.x).fold(f32::INFINITY, f32::min);
    let min_y = places.values().map(|(_, x)| x.y).fold(f32::INFINITY, f32::min);
    let max_x = places.values().map(|(_, x)| x.right()).fold(f32::MIN, f32::max);
    let max_y = places.values().map(|(_, x)| x.bottom()).fold(f32::MIN, f32::max);
    let (uw, uh) = ((max_x - min_x).max(1.0), (max_y - min_y).max(1.0));
    for (id, (old_page, old)) in places {
        let place = Area {
            x: a.x + (old.x - min_x) / uw * a.w,
            y: a.y + (old.y - min_y) / uh * a.h,
            w: (old.w / uw * a.w).max(1.0),
            h: (old.h / uh * a.h).max(1.0),
        };
        let r = target_geo.area_to_user(&place);
        {
            let wd = doc.dict_mut(id)?;
            wd.set("Rect", rect(r));
            if old_page != page {
                wd.set("P", target);
            }
            let mut mk = wd
                .get(b"MK")
                .ok()
                .and_then(|o| o.as_dict().ok())
                .cloned()
                .unwrap_or_default();
            if target_geo.rotation != 0 {
                mk.set("R", target_geo.rotation as i64);
            } else {
                mk.remove(b"R");
            }
            if !mk.is_empty() {
                wd.set("MK", Object::Dictionary(mk));
            }
        }
        if old_page != page {
            let old_pid = doc.page(old_page)?;
            let left: Vec<Object> = doc
                .key(doc.dict(old_pid)?, "Annots")
                .and_then(|a| a.as_array().ok())
                .into_iter()
                .flatten()
                .filter(|o| o.as_reference().ok() != Some(id))
                .cloned()
                .collect();
            doc.dict_mut(old_pid)?.set("Annots", Object::Array(left));
            let there = doc
                .key(doc.dict(target)?, "Annots")
                .and_then(|a| a.as_array().ok())
                .is_some_and(|a| a.iter().any(|o| o.as_reference().ok() == Some(id)));
            if !there {
                crate::annot::attach(doc, target, id)?;
            }
        }
    }
    if redraw_kind {
        forms::redraw(doc, field)?;
    }
    Ok(())
}

/// Puts the fields of every page in this order. The Tab key and screen readers follow it.
pub fn arrange(doc: &mut Doc, names: &[String]) -> Result<()> {
    let all = load(doc);
    if let Some(n) = names.iter().find(|n| !all.iter().any(|f| f.name == **n)) {
        return Err(FfError::invalid(format!("there is no field named “{n}”")));
    }
    let place: HashMap<ObjectId, usize> = all
        .iter()
        .flat_map(|f| {
            let at = names.iter().position(|n| *n == f.name).unwrap_or(usize::MAX);
            f.widgets.iter().map(move |w| (*w, at))
        })
        .collect();
    for p in doc.page_ids() {
        let Some(a) = doc.key(doc.dict(p)?, "Annots").and_then(|a| a.as_array().ok()).cloned() else {
            continue;
        };
        let at = |o: &Object| o.as_reference().ok().and_then(|i| place.get(&i));
        let mut mine: Vec<Object> = a.iter().filter(|o| at(o).is_some()).cloned().collect();
        if mine.is_empty() {
            continue;
        }
        mine.sort_by_key(|o| at(o).copied());
        let mut mine = mine.into_iter();
        let next: Vec<Object> = a
            .into_iter()
            .map(|o| if at(&o).is_some() { mine.next().unwrap_or(o) } else { o })
            .collect();
        let d = doc.dict_mut(p)?;
        d.set("Annots", Object::Array(next));
        // Rows, columns or tags would come before the order chosen here.
        d.set("Tabs", name("W"));
    }
    let mut fields = forms::form(doc)
        .and_then(|f| doc.key(f, "Fields"))
        .and_then(|a| a.as_array().ok())
        .cloned()
        .unwrap_or_default();
    fields.sort_by_key(|o| {
        let id = o.as_reference().ok();
        all.iter()
            .find(|f| Some(f.id) == id)
            .and_then(|f| names.iter().position(|n| *n == f.name))
            .unwrap_or(usize::MAX)
    });
    set_form(doc, |f| f.set("Fields", Object::Array(fields)))
}

// ---- suggestions ----

/// A name for a field from the words beside it.
fn slug(label: &str, used: &mut HashSet<String>) -> String {
    let mut s = String::new();
    for c in label.chars().flat_map(char::to_lowercase) {
        if c.is_alphanumeric()
            || unicode_normalization::char::is_combining_mark(c)
            || !c.is_ascii() && !c.is_whitespace()
        {
            s.push(c);
        } else if !s.is_empty() && !s.ends_with('-') {
            s.push('-');
        }
        if s.chars().count() >= 40 {
            break;
        }
    }
    let s = s.trim_matches('-');
    let base = if s.is_empty() { "field" } else { s };
    let n = std::iter::once(base.to_owned())
        .chain((2..).map(|k| format!("{base}-{k}")))
        .find(|n| !used.contains(n))
        .unwrap_or_default();
    used.insert(n.clone());
    n
}
fn meant(label: &str, tall: bool) -> FieldKind {
    let l = label.to_lowercase();
    let has = |k: &[&str]| k.iter().any(|w| l.contains(w));
    if has(&[
        "signature",
        "signed",
        "sign here",
        "unterschrift",
        "firma",
        "স্বাক্ষর",
        "توقيع",
    ]) {
        FieldKind::Signature
    } else if has(&["date", "datum", "fecha", "birth", "তারিখ", "تاريخ"]) && !tall {
        FieldKind::Date
    } else if tall {
        FieldKind::Multiline
    } else {
        FieldKind::Text
    }
}
/// Boxes, lines and gaps on a page that look made for filling in, named after the words beside them.
/// They are suggestions; nothing is added.
pub fn suggest(doc: &Doc, page: usize) -> Result<Vec<NewField>> {
    let id = doc.page(page)?;
    let (g, c) = (doc.geo(id)?, walk::walk(doc, id)?);
    let (pw, _) = g.size();
    let mut used: HashSet<String> = load(doc).into_iter().map(|f| f.name).collect();
    let taken: Vec<Area> = forms::fields(doc)
        .into_iter()
        .filter(|f| f.page == Some(page))
        .map(|f| f.area)
        .collect();
    // Words, and gaps drawn with underscores or dots inside them.
    let mut words: Vec<(String, Area)> = vec![];
    let mut found: Vec<(Area, FieldKind)> = vec![];
    for l in walk::lines(&c) {
        let blank = |t: &str| t.chars().all(|c| matches!(c, '_' | '.' | '…' | '‥'));
        let box_mark = |t: &str| matches!(t, "☐" | "□" | "❏" | "❑" | "▢" | "◻");
        let mut i = 0;
        let mut from = 0;
        let mut flush = |a: usize, b: usize| {
            let t: String = l.glyphs[a..b].iter().map(|g| g.text.as_str()).collect();
            if !t.trim().is_empty() {
                let lead = l.glyphs[a..b].iter().take_while(|g| g.text.trim().is_empty()).count();
                words.push((t.trim().into(), g.user_to_area(walk::line_box(&c, &l, a + lead..b))));
            }
        };
        while i < l.glyphs.len() {
            let t = l.glyphs[i].text.as_str();
            if box_mark(t) {
                flush(from, i);
                let a = g.user_to_area(walk::line_box(&c, &l, i..i + 1));
                let s = a.w.min(a.h).max(8.0);
                found.push((
                    Area {
                        x: a.x,
                        y: a.y + (a.h - s) / 2.0,
                        w: s,
                        h: s,
                    },
                    FieldKind::Checkbox,
                ));
                i += 1;
                from = i;
                continue;
            }
            let n = l.glyphs[i..]
                .iter()
                .take_while(|g| !g.text.is_empty() && blank(&g.text))
                .count();
            let line = n >= 4 && (t == "_" || n >= 10);
            if line {
                flush(from, i);
                let a = g.user_to_area(walk::line_box(&c, &l, i..i + n));
                let h = a.h.max(15.0);
                found.push((
                    Area {
                        x: a.x,
                        y: a.bottom() - h,
                        w: a.w,
                        h,
                    },
                    FieldKind::Text,
                ));
                i += n;
                from = i;
            } else {
                i += n.max(1);
            }
        }
        flush(from, l.glyphs.len());
    }
    let inside = |a: &Area| {
        words.iter().any(|w| {
            let (x, y) = (w.1.x + w.1.w / 2.0, w.1.y + w.1.h / 2.0);
            a.x < x && x < a.right() && a.y < y && y < a.bottom()
        })
    };
    let mut boxes: Vec<Area> = vec![];
    for s in c.shapes.iter().filter(|s| s.stroked && s.simple) {
        let a = g.user_to_area(s.bounds);
        if a.w < 5.0 || a.h < 5.0 || a.w as f64 > pw * 0.97 {
            continue;
        }
        boxes.push(a);
        if inside(&a) {
            continue;
        }
        if a.w <= 22.0 && a.h <= 22.0 && (a.w - a.h).abs() < 4.0 {
            found.push((a, FieldKind::Checkbox));
        } else if a.w >= 40.0 && (12.0..=260.0).contains(&a.h) {
            found.push((a, FieldKind::Text));
        }
    }
    let edge = |e: &Area| {
        boxes.iter().any(|b| {
            e.x >= b.x - 1.0
                && e.right() <= b.right() + 1.0
                && ((e.y - b.y).abs() < 1.5 || (e.y - b.bottom()).abs() < 1.5)
        })
    };
    let mut lines: Vec<Area> = c
        .edges
        .iter()
        .map(|e| g.user_to_area(*e))
        .filter(|a| a.h < 1.5 && a.w >= 40.0 && (a.w as f64) < pw * 0.95 && !edge(a))
        .collect();
    lines.sort_by(|a, b| a.y.total_cmp(&b.y).then(a.x.total_cmp(&b.x)));
    // Rules of a table or a grid stand close together and start at the same place.
    for (i, l) in lines.iter().enumerate() {
        let twin = lines.iter().enumerate().any(|(k, o)| {
            k != i && (o.x - l.x).abs() < 2.0 && (o.right() - l.right()).abs() < 2.0 && (o.y - l.y).abs() < 11.0
        });
        let a = Area {
            x: l.x,
            y: l.y - 17.0,
            w: l.w,
            h: 17.0,
        };
        if !twin && a.y > 0.0 && !inside(&a) {
            found.push((a, FieldKind::Text));
        }
    }

    let mut out: Vec<NewField> = vec![];
    for (a, kind) in found {
        if taken.iter().any(|t| t.intersects(&a)) || out.iter().any(|o| o.area.intersects(&a)) {
            continue;
        }
        let level = |w: &Area| w.y < a.bottom() && a.y < w.bottom();
        let near = |ok: &dyn Fn(&Area) -> Option<f32>| {
            words
                .iter()
                .filter_map(|w| Some((ok(&w.1)?, &w.0)))
                .min_by(|a, b| a.0.total_cmp(&b.0))
                .map(|w| w.1.clone())
        };
        let left = near(&|w| (level(w) && w.right() <= a.x + 3.0 && a.x - w.right() < 160.0).then(|| a.x - w.right()));
        let right = near(&|w| (level(w) && w.x >= a.right() - 3.0 && w.x - a.right() < 40.0).then(|| w.x - a.right()));
        let beside = |w: &Area| w.x < a.right() && a.x < w.right() + 1.0;
        let above =
            near(&|w| (beside(w) && w.bottom() <= a.y + 3.0 && a.y - w.bottom() < 14.0).then(|| a.y - w.bottom()));
        let below =
            near(&|w| (beside(w) && w.y >= a.bottom() - 3.0 && w.y - a.bottom() < 10.0).then(|| w.y - a.bottom()));
        let label = if kind == FieldKind::Checkbox {
            right.or(left)
        } else {
            left.or(above).or(below)
        };
        // A line without words nearby is more likely an ornament.
        let Some(label) = label else { continue };
        let label = label
            .trim_matches(|c: char| c.is_whitespace() || matches!(c, ':' | '*' | '_' | '.'))
            .chars()
            .take(80)
            .collect::<String>();
        if label.is_empty() {
            continue;
        }
        let kind = if kind == FieldKind::Checkbox {
            kind
        } else {
            meant(&label, a.h >= 40.0)
        };
        out.push(NewField {
            page,
            area: a,
            kind,
            name: String::new(),
            tooltip: label,
            ..Default::default()
        });
        if out.len() == 400 {
            break;
        }
    }
    // Top to bottom and left to right, as they are filled in.
    out.sort_by(|a, b| {
        let row = |x: &NewField| (x.area.bottom() / 8.0).round();
        row(a).total_cmp(&row(b)).then(a.area.x.total_cmp(&b.area.x))
    });
    for f in &mut out {
        f.name = slug(&f.tooltip, &mut used);
    }
    Ok(out)
}
