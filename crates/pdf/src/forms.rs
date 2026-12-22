//! AcroForm reading, filling and creation.
use crate::{
    doc::{name, num, read_text, text, Doc},
    draw::{self, Canvas},
    font::{Fonts, Style},
    geom::Matrix,
    rule,
};
use ff_core::{Area, FfError, FieldKind, FieldValue, FormField, NewField, Result};
use lopdf::{Dictionary, Object, ObjectId};
use std::collections::{HashMap, HashSet};

pub(crate) const READ_ONLY: i64 = 1;
pub(crate) const REQUIRED: i64 = 1 << 1;
pub(crate) const MULTILINE: i64 = 1 << 12;
pub(crate) const RADIO: i64 = 1 << 15;
const PUSH: i64 = 1 << 16;
pub(crate) const COMBO: i64 = 1 << 17;

pub(crate) struct Field {
    pub id: ObjectId,
    pub name: String,
    pub ty: Vec<u8>,
    pub flags: i64,
    value: String,
    options: Vec<(String, String)>,
    label: String,
    da: String,
    pub widgets: Vec<ObjectId>,
}

pub(crate) fn form(doc: &Doc) -> Option<&Dictionary> {
    doc.sub(doc.catalog().ok()?, "AcroForm")
}
pub(crate) fn load(doc: &Doc) -> Vec<Field> {
    let Some(f) = form(doc) else { return vec![] };
    let da = doc.key(f, "DA").and_then(read_text).unwrap_or_default();
    let mut out = vec![];
    struct Up {
        name: String,
        ty: Vec<u8>,
        flags: i64,
        value: Option<Object>,
        da: String,
    }
    let mut todo: Vec<(ObjectId, Up)> = doc
        .key(f, "Fields")
        .and_then(|a| a.as_array().ok())
        .into_iter()
        .flatten()
        .rev()
        .filter_map(|o| o.as_reference().ok())
        .map(|i| {
            (
                i,
                Up {
                    name: String::new(),
                    ty: vec![],
                    flags: 0,
                    value: None,
                    da: da.clone(),
                },
            )
        })
        .collect();
    let mut seen = HashSet::new();
    while let Some((id, up)) = todo.pop() {
        if !seen.insert(id) {
            continue;
        }
        let Ok(d) = doc.dict(id) else { continue };
        let part = doc.key(d, "T").and_then(read_text);
        let name = match (&part, up.name.is_empty()) {
            (Some(p), true) => p.clone(),
            (Some(p), false) => format!("{}.{p}", up.name),
            _ => up.name.clone(),
        };
        let ty = doc
            .key(d, "FT")
            .and_then(|t| t.as_name().ok())
            .map_or(up.ty, |t| t.to_vec());
        let flags = doc.key(d, "Ff").and_then(num).map_or(up.flags, |v| v as i64);
        let value = doc.key(d, "V").cloned().or(up.value);
        let da = doc.key(d, "DA").and_then(read_text).unwrap_or(up.da);
        let kids: Vec<ObjectId> = doc
            .key(d, "Kids")
            .and_then(|k| k.as_array().ok())
            .into_iter()
            .flatten()
            .filter_map(|k| k.as_reference().ok())
            .collect();
        let named = kids.iter().any(|k| doc.dict(*k).is_ok_and(|d| d.has(b"T")));
        if named {
            for k in kids.into_iter().rev() {
                todo.push((
                    k,
                    Up {
                        name: name.clone(),
                        ty: ty.clone(),
                        flags,
                        value: value.clone(),
                        da: da.clone(),
                    },
                ));
            }
            continue;
        }
        let options = doc
            .key(d, "Opt")
            .and_then(|a| a.as_array().ok())
            .into_iter()
            .flatten()
            .filter_map(|o| match doc.get(o) {
                Object::Array(p) => Some((read_text(doc.get(p.first()?))?, read_text(doc.get(p.get(1)?))?)),
                s => read_text(s).map(|s| (s.clone(), s)),
            })
            .collect();
        out.push(Field {
            id,
            name,
            ty,
            flags,
            value: value
                .as_ref()
                .and_then(|v| match v {
                    Object::Array(a) => a.first().and_then(read_text),
                    v => read_text(v),
                })
                .unwrap_or_default(),
            options,
            label: doc.key(d, "TU").and_then(read_text).unwrap_or_default(),
            da,
            widgets: if kids.is_empty() { vec![id] } else { kids },
        });
    }
    out
}
pub(crate) fn states(doc: &Doc, w: ObjectId) -> Vec<String> {
    doc.dict(w)
        .ok()
        .and_then(|d| doc.sub(d, "AP"))
        .and_then(|a| doc.sub(a, "N"))
        .map(|n| {
            n.iter()
                .map(|(k, _)| String::from_utf8_lossy(k).into_owned())
                .filter(|k| k != "Off")
                .collect()
        })
        .unwrap_or_default()
}
fn page_map(doc: &Doc) -> HashMap<ObjectId, usize> {
    doc.page_ids()
        .into_iter()
        .enumerate()
        .flat_map(|(i, p)| {
            doc.dict(p)
                .ok()
                .and_then(|d| doc.key(d, "Annots"))
                .and_then(|a| a.as_array().ok())
                .into_iter()
                .flatten()
                .filter_map(move |a| a.as_reference().ok().map(|a| (a, i)))
                .collect::<Vec<_>>()
        })
        .collect()
}

pub fn fields(doc: &Doc) -> Vec<FormField> {
    let pages = page_map(doc);
    load(doc)
        .into_iter()
        .flat_map(|f| {
            let (rule, _, script) = doc.dict(f.id).map(|d| rule::read(doc, d)).unwrap_or_default();
            let (kind, ty) = match f.ty.as_slice() {
                b"Tx" if f.flags & MULTILINE != 0 => (Some(FieldKind::Multiline), "text"),
                b"Tx" if rule.as_ref().is_some_and(|r| r.date.is_some()) => (Some(FieldKind::Text), "date"),
                b"Tx" => (Some(FieldKind::Text), "text"),
                b"Btn" if f.flags & PUSH != 0 => (None, "button"),
                b"Btn" if f.flags & RADIO != 0 => (None, "radio"),
                b"Btn" => (Some(FieldKind::Checkbox), "checkbox"),
                b"Ch" => (
                    Some(FieldKind::Dropdown),
                    if f.flags & COMBO != 0 { "dropdown" } else { "list" },
                ),
                b"Sig" => (None, "signature"),
                _ => (None, "unknown"),
            };
            // A radio group appears once per button, carrying that button's export value.
            let each: Vec<ObjectId> = if ty == "radio" {
                f.widgets.clone()
            } else {
                f.widgets.iter().take(1).copied().collect()
            };
            each.into_iter()
                .map(|w| {
                    let page = pages.get(&w).copied();
                    let area = page
                        .and_then(|p| {
                            Some(
                                doc.geo(doc.page(p).ok()?)
                                    .ok()?
                                    .user_to_area(doc.rect_of(doc.dict(w).ok()?, "Rect")?),
                            )
                        })
                        .unwrap_or(Area {
                            x: 0.0,
                            y: 0.0,
                            w: 0.0,
                            h: 0.0,
                        });
                    let options = if f.ty == b"Btn" {
                        states(doc, w)
                    } else {
                        f.options.iter().map(|o| o.0.clone()).collect()
                    };
                    FormField {
                        name: f.name.clone(),
                        label: f.label.clone(),
                        kind,
                        type_name: ty.into(),
                        value: f.value.clone(),
                        options,
                        page,
                        area,
                        required: f.flags & REQUIRED != 0,
                        read_only: f.flags & READ_ONLY != 0,
                        rule: rule.clone(),
                        script,
                    }
                })
                .collect::<Vec<_>>()
        })
        .collect()
}

/// Colour numbers as RGB, from one grey, three RGB or four CMYK values.
fn rgb(v: &[f64]) -> Option<String> {
    let c = match v {
        [g] => [*g; 3],
        [r, g, b] => [*r, *g, *b],
        [c, m, y, k] => [c, m, y].map(|x| (1.0 - x) * (1.0 - k)),
        _ => return None,
    }
    .map(|x| x.clamp(0.0, 1.0));
    Some(format!("{:.3} {:.3} {:.3}", c[0], c[1], c[2]))
}
/// Text colour named by a default appearance; black when it names none.
fn colour_of(da: &str) -> String {
    let t: Vec<&str> = da.split_whitespace().collect();
    t.iter()
        .enumerate()
        .rev()
        .find_map(|(i, o)| {
            let n = match *o {
                "g" => 1,
                "rg" => 3,
                "k" => 4,
                _ => return None,
            };
            let v: Vec<f64> = t
                .get(i.checked_sub(n)?..i)?
                .iter()
                .filter_map(|x| x.parse().ok())
                .collect();
            if v.len() == n {
                rgb(&v)
            } else {
                None
            }
        })
        .unwrap_or_else(|| "0 0 0".into())
}
/// The bundled style closest to the font a field asks for, and whether that has the same shapes and widths.
fn style_of(doc: &Doc, da: &str) -> (Style, bool) {
    let key = da
        .split_whitespace()
        .find(|t| t.starts_with('/'))
        .map_or("Helv", |t| &t[1..]);
    let base = form(doc)
        .and_then(|f| doc.sub(f, "DR"))
        .and_then(|d| doc.sub(d, "Font"))
        .and_then(|d| doc.sub(d, key))
        .and_then(|d| doc.key(d, "BaseFont"))
        .and_then(|n| n.as_name().ok())
        .map(|n| String::from_utf8_lossy(n).into_owned())
        // Short names that forms use for the standard fonts.
        .unwrap_or_else(|| {
            match key {
                "Helv" => "Helvetica",
                "HeBo" => "Helvetica-Bold",
                "HeOb" => "Helvetica-Oblique",
                "HeBO" => "Helvetica-BoldOblique",
                "TiRo" => "Times-Roman",
                "TiBo" => "Times-Bold",
                "TiIt" => "Times-Italic",
                "TiBI" => "Times-BoldItalic",
                "Cour" => "Courier",
                "CoBo" => "Courier-Bold",
                "CoOb" => "Courier-Oblique",
                "CoBO" => "Courier-BoldOblique",
                k => k,
            }
            .into()
        });
    let b = base.to_lowercase();
    let same = ["helvetica", "arial", "liberation", "times", "courier"]
        .iter()
        .any(|n| b.contains(n));
    (Style::like(&base), same && !b.contains("narrow"))
}
/// Text in lines that fit a width. Words longer than a line are broken, so none of them is hidden.
fn broken(f: &mut Fonts, value: &str, st: Style, size: f64, width: f64) -> Result<Vec<String>> {
    let mut out = vec![];
    for l in draw::wrap(f, value, st, size, width)? {
        if f.width(&l, st)? * size <= width || l.chars().count() < 2 {
            out.push(l);
            continue;
        }
        let mut part = String::new();
        for c in l.chars() {
            part.push(c);
            if part.chars().count() > 1 && f.width(&part, st)? * size > width {
                part.pop();
                out.push(std::mem::replace(&mut part, c.into()));
            }
        }
        out.push(part);
    }
    Ok(out)
}
/// Background and border from the widget's own look.
fn frame(doc: &Doc, d: &Dictionary, w: f64, h: f64) -> String {
    let Some(mk) = doc.sub(d, "MK") else {
        return String::new();
    };
    let colour = |k: &str| doc.key(mk, k).map(|c| doc.numbers(c)).and_then(|v| rgb(&v));
    let width = doc
        .sub(d, "BS")
        .and_then(|b| doc.key(b, "W"))
        .and_then(num)
        .unwrap_or(1.0)
        .clamp(0.0, w.min(h) / 4.0);
    let mut s = String::new();
    if let Some(c) = colour("BG") {
        s += &format!("q {c} rg 0 0 {w:.2} {h:.2} re f Q\n");
    }
    if let (Some(c), true) = (colour("BC"), width > 0.0) {
        s += &format!(
            "q {c} RG {width:.2} w {:.2} {:.2} {:.2} {:.2} re S Q\n",
            width / 2.0,
            width / 2.0,
            w - width,
            h - width
        );
    }
    s
}

/// Draws a field value into a widget-sized form, in the widget's own space. With `choices`, a list that shows
/// them all and marks the value.
fn text_appearance(
    doc: &mut Doc,
    w: ObjectId,
    value: &str,
    da: &str,
    multiline: bool,
    choices: Option<&[String]>,
) -> Result<()> {
    let d = doc.dict(w)?.clone();
    let r = doc
        .rect_of(&d, "Rect")
        .ok_or_else(|| FfError::damaged("a form field has no position"))?;
    let turn = doc
        .sub(&d, "MK")
        .and_then(|m| doc.key(m, "R"))
        .and_then(num)
        .unwrap_or(0.0) as i64;
    let (mut bw, mut bh) = (r[2] - r[0], r[3] - r[1]);
    if turn % 180 != 0 {
        std::mem::swap(&mut bw, &mut bh);
    }
    let asked = da
        .split_whitespace()
        .collect::<Vec<_>>()
        .windows(2)
        .find(|t| t[1] == "Tf")
        .and_then(|t| t[0].parse::<f64>().ok())
        .unwrap_or(0.0);
    let ink = colour_of(da);
    let align = [Some(&d), doc.sub(&d, "Parent"), form(doc)]
        .into_iter()
        .flatten()
        .find_map(|x| doc.key(x, "Q").and_then(num))
        .unwrap_or(0.0) as i64;
    let frame = frame(doc, &d, bw, bh);
    let title = doc
        .key(&d, "T")
        .or_else(|| doc.sub(&d, "Parent").and_then(|p| doc.key(p, "T")))
        .and_then(read_text)
        .unwrap_or_default();
    let (st, same) = style_of(doc, da);
    if !same {
        doc.warn("field-font-changed", "field text was drawn in a standard font");
    }
    let mut f = Fonts::default();
    let least = 5.0f64.min(if asked > 0.0 { asked } else { 5.0 });
    let mut size = if asked > 0.0 {
        asked
    } else if multiline || choices.is_some() {
        11.0
    } else {
        (bh * 0.65).clamp(4.0, 14.0)
    };
    let mut lines = vec![value.replace(['\r', '\n'], " ")];
    if let Some(c) = choices {
        lines = c.to_vec();
        size = size.min(((bh - 4.0) / (c.len().max(1) as f64 * 1.2)).max(least));
    } else if multiline {
        // Text shrinks before any of it is hidden, whatever size was asked for.
        loop {
            lines = broken(
                &mut f,
                &value.replace("\r\n", "\n").replace('\r', "\n"),
                st,
                size,
                bw - 4.0,
            )?;
            if lines.len() as f64 * size * 1.2 <= bh || size <= least {
                break;
            }
            size = (size - 0.5).max(least);
        }
        if lines.len() as f64 * size * 1.2 > bh + 1.0 {
            doc.warn("field-overflow", title.clone());
        }
    } else {
        let tw = f.width(&lines[0], st)?;
        if tw * size > bw - 4.0 {
            size = ((bw - 4.0) / tw).max(4.0);
            if tw * size > bw - 3.0 {
                doc.warn("field-overflow", title.clone());
            }
        }
    }
    if asked > 0.0 && size < asked - 0.01 {
        doc.warn("field-text-smaller", title);
    }
    let mut c = Canvas {
        ops: format!("{frame}/Tx BMC q 1 1 {:.2} {:.2} re W n\n", bw - 2.0, bh - 2.0),
        ..Default::default()
    };
    for (i, l) in lines.iter().enumerate() {
        let y = if multiline || choices.is_some() {
            bh - 2.0 - size * (0.95 + 1.2 * i as f64)
        } else {
            (bh - size * 0.7) / 2.0
        };
        let room = bw - 4.0 - f.width(l, st)? * size;
        let x = 2.0
            + match align {
                1 => (room / 2.0).max(0.0),
                2 => room.max(0.0),
                _ => 0.0,
            };
        if choices.is_some() && l == value && !value.is_empty() {
            c.ops += &format!(
                "q 0.8 0.87 0.96 rg 1 {:.2} {:.2} {:.2} re f Q\n",
                y - 0.25 * size,
                bw - 2.0,
                size * 1.2
            );
        }
        c.line(doc, &mut f, l, st, size, &ink, Matrix::translate(x, y))?;
    }
    c.ops += "Q EMC";
    f.finish(doc)?;
    let id = c.form(doc, [0.0, 0.0, bw, bh]);
    if turn != 0 {
        let m = Matrix::rotate(turn as f64);
        if let Ok(Object::Stream(s)) = doc.d.get_object_mut(id) {
            s.dict
                .set("Matrix", Object::Array(m.0.iter().map(|v| Object::Real(*v)).collect()));
        }
    }
    doc.dict_mut(w)?.set("AP", Dictionary::from_iter([("N", id.into())]));
    Ok(())
}

/// Draws the value of a field again, or an empty one.
fn draw_value(doc: &mut Doc, f: &Field, value: &str) -> Result<()> {
    if f.ty == b"Ch" {
        let shown = f.options.iter().find(|o| o.0 == value).map_or(value, |o| &o.1);
        let all: Vec<String> = f.options.iter().map(|o| o.1.clone()).collect();
        let list = (f.flags & COMBO == 0).then_some(all.as_slice());
        for w in &f.widgets {
            text_appearance(doc, *w, shown, &f.da, false, list)?;
        }
        return Ok(());
    }
    let (_, shape, _) = rule::read(doc, doc.dict(f.id)?);
    let shown = rule::shown(value, &shape);
    for w in &f.widgets {
        text_appearance(doc, *w, &shown, &f.da, f.flags & MULTILINE != 0, None)?;
    }
    Ok(())
}
pub(crate) fn redraw(doc: &mut Doc, field: &str) -> Result<()> {
    match load(doc).into_iter().find(|f| f.name == field) {
        Some(f) => {
            let v = f.value.clone();
            draw_value(doc, &f, &v)
        }
        None => Ok(()),
    }
}
/// Works out the fields that depend on others, in the order the form gives.
fn reckon(doc: &mut Doc) -> Result<()> {
    let order: Vec<ObjectId> = form(doc)
        .and_then(|f| doc.key(f, "CO"))
        .and_then(|a| a.as_array().ok())
        .into_iter()
        .flatten()
        .filter_map(|o| o.as_reference().ok())
        .collect();
    let all = load(doc);
    let mut todo: Vec<&Field> = order.iter().filter_map(|i| all.iter().find(|f| f.id == *i)).collect();
    todo.extend(all.iter().filter(|f| !order.contains(&f.id)));
    let mut now: HashMap<&str, String> = all.iter().map(|f| (f.name.as_str(), f.value.clone())).collect();
    for f in todo {
        if f.ty != b"Tx" {
            continue;
        }
        let (r, _, _) = rule::read(doc, doc.dict(f.id)?);
        let Some((r, how)) = r.and_then(|r| r.reckon.map(|h| (r, h))) else {
            continue;
        };
        let mut v = vec![];
        for n in &r.from {
            // A name may stand for a whole group of fields.
            let lead = format!("{n}.");
            for (_, x) in all
                .iter()
                .map(|f| (f, f.name.as_str()))
                .filter(|x| x.1 == n || x.1.starts_with(&lead))
            {
                let t = now.get(x).map_or("", String::as_str);
                let shape = all
                    .iter()
                    .find(|f| f.name == x)
                    .and_then(|f| doc.dict(f.id).ok())
                    .map(|d| rule::read(doc, d).1)
                    .unwrap_or_default();
                match rule::number(t, &shape) {
                    Some(n) => v.push(n),
                    None => {
                        if !matches!(t.trim(), "" | "Off") {
                            doc.warn("not-a-number", x);
                        }
                        v.push(0.0);
                    }
                }
            }
        }
        let value = rule::stored(rule::reckon(how, &v), r.decimals);
        if value != f.value {
            doc.dict_mut(f.id)?.set("V", text(&value));
            draw_value(doc, f, &value)?;
        }
        now.insert(&f.name, value);
    }
    Ok(())
}

/// The value to store in a field, or why the field refuses it.
fn allowed(doc: &Doc, f: &Field, v: &FieldValue) -> Result<String> {
    let choice = || {
        Err(FfError::invalid(format!(
            "“{}” is not a choice for “{}”",
            v.value, v.name
        )))
    };
    if f.flags & READ_ONLY != 0 {
        return Err(FfError::invalid(format!("“{}” is read-only", v.name)));
    }
    match f.ty.as_slice() {
        b"Tx" => {
            let (r, shape, _) = rule::read(doc, doc.dict(f.id)?);
            let r = r.unwrap_or_default();
            let value = rule::accept(&v.name, &v.value, &r, &shape)?;
            match r.longest {
                Some(n) if value.chars().count() > n as usize => {
                    Err(FfError::invalid(format!("“{}” holds at most {n} characters", v.name)))
                }
                _ => Ok(value),
            }
        }
        b"Ch" => match f.options.iter().find(|o| o.0 == v.value || o.1 == v.value) {
            Some(o) => Ok(o.0.clone()),
            None if v.value.is_empty() || f.flags & (1 << 18) != 0 => Ok(v.value.clone()),
            None => choice(),
        },
        b"Btn" if f.flags & PUSH == 0 => {
            let all: Vec<String> = f.widgets.iter().flat_map(|w| states(doc, *w)).collect();
            // A button may itself be called “No” or “0”.
            if all.contains(&v.value) {
                Ok(v.value.clone())
            } else if matches!(v.value.to_ascii_lowercase().as_str(), "" | "off" | "false" | "no" | "0") {
                Ok("Off".into())
            } else if f.flags & RADIO == 0 && !all.is_empty() {
                Ok(all[0].clone())
            } else {
                choice()
            }
        }
        _ => Err(FfError::invalid(format!("“{}” cannot be filled", v.name))),
    }
}
fn named<'a>(all: &'a [Field], v: &FieldValue) -> Result<&'a Field> {
    all.iter()
        .find(|f| f.name == v.name)
        .ok_or_else(|| FfError::invalid(format!("there is no field named “{}”", v.name)))
}
/// Why each set of values would be refused, without writing any.
pub fn try_out<'a>(doc: &Doc, sets: impl Iterator<Item = &'a [FieldValue]>) -> Vec<Option<String>> {
    let all = load(doc);
    sets.map(|s| {
        s.iter()
            .find_map(|v| match named(&all, v).and_then(|f| allowed(doc, f, v)) {
                Err(FfError::InvalidRequest { detail }) => Some(detail),
                Err(e) => Some(e.to_string()),
                Ok(_) => None,
            })
    })
    .collect()
}

pub fn fill(doc: &mut Doc, values: &[FieldValue]) -> Result<()> {
    if form(doc).is_some_and(|f| f.has(b"XFA")) {
        return Err(FfError::edit(
            "this is a dynamic XFA form, which cannot be filled safely",
        ));
    }
    let all = load(doc);
    for v in values {
        let f = named(&all, v)?;
        let value = allowed(doc, f, v)?;
        if f.ty == b"Btn" {
            for w in &f.widgets {
                // Several boxes may share a field, each with its own name for “on”.
                let on = states(doc, *w);
                let on = value != "Off" && (on.contains(&value) || f.flags & RADIO == 0 && f.widgets.len() == 1);
                doc.dict_mut(*w)?.set("AS", name(if on { &value } else { "Off" }));
            }
            doc.dict_mut(f.id)?.set("V", name(&value));
            continue;
        }
        let d = doc.dict_mut(f.id)?;
        d.set("V", text(&value));
        d.remove(b"I");
        draw_value(doc, f, &value)?;
    }
    reckon(doc)?;
    if load(doc)
        .iter()
        .any(|f| f.ty == b"Tx" && doc.dict(f.id).is_ok_and(|d| rule::read(doc, d).2))
    {
        doc.warn(
            "calculations-not-run",
            "this form has calculations; check totals yourself",
        );
    }
    // The flag asks viewers to draw every value, so all of them need an appearance before it goes.
    refresh(doc)?;
    set_form(doc, |f| {
        f.remove(b"NeedAppearances");
    })
}
pub(crate) fn set_form(doc: &mut Doc, f: impl FnOnce(&mut Dictionary)) -> Result<()> {
    let mut d = form(doc).cloned().unwrap_or_default();
    f(&mut d);
    let root = doc.root_id()?;
    doc.dict_mut(root)?.set("AcroForm", d);
    Ok(())
}

/// Builds missing appearances so flattening and other viewers show every value.
pub fn refresh(doc: &mut Doc) -> Result<()> {
    for f in load(doc) {
        if !matches!(f.ty.as_slice(), b"Tx" | b"Ch") || f.value.is_empty() {
            continue;
        }
        if f.widgets.iter().any(|w| doc.dict(*w).is_ok_and(|d| !d.has(b"AP"))) {
            let v = f.value.clone();
            draw_value(doc, &f, &v)?;
        }
    }
    Ok(())
}

#[allow(clippy::too_many_arguments)]
pub fn add_field(
    doc: &mut Doc,
    page: usize,
    a: &Area,
    kind: FieldKind,
    field: &str,
    options: &[String],
    required: bool,
    tooltip: &str,
) -> Result<()> {
    crate::fields::add(
        doc,
        &NewField {
            page,
            area: *a,
            kind,
            name: field.into(),
            options: options.to_vec(),
            required,
            tooltip: tooltip.into(),
            rule: None,
        },
    )
}

/// Renames colliding top-level fields before two files are combined.
pub fn prepare_merge(into: &Doc, other: &mut Doc) -> Result<()> {
    let roots = |d: &Doc| -> Vec<ObjectId> {
        form(d)
            .and_then(|f| d.key(f, "Fields"))
            .and_then(|a| a.as_array().ok())
            .into_iter()
            .flatten()
            .filter_map(|o| o.as_reference().ok())
            .collect()
    };
    let title = |d: &Doc, i: ObjectId| d.dict(i).ok().and_then(|x| d.key(x, "T")).and_then(read_text);
    let mut used: HashSet<String> = roots(into).into_iter().filter_map(|i| title(into, i)).collect();
    let mut renamed = 0;
    for id in roots(other) {
        let Some(t) = title(other, id) else { continue };
        let n = if used.contains(&t) {
            renamed += 1;
            (2..)
                .map(|k| format!("{t}_{k}"))
                .find(|n| !used.contains(n))
                .unwrap_or_default()
        } else {
            t.clone()
        };
        if n != t {
            other.dict_mut(id)?.set("T", text(&n));
        }
        used.insert(n);
    }
    if renamed > 0 {
        other.warn("fields-renamed", renamed.to_string());
    }
    Ok(())
}
pub fn merge_form(doc: &mut Doc, f: Object) -> Result<()> {
    let Ok(f) = doc.get(&f).as_dict().cloned() else {
        return Ok(());
    };
    let new = doc
        .key(&f, "Fields")
        .and_then(|a| a.as_array().ok())
        .cloned()
        .unwrap_or_default();
    let mut all = form(doc)
        .and_then(|f| doc.key(f, "Fields"))
        .and_then(|a| a.as_array().ok())
        .cloned()
        .unwrap_or_default();
    all.extend(new);
    let fonts = |doc: &Doc, d: Option<&Dictionary>| {
        d.and_then(|d| doc.sub(d, "DR"))
            .and_then(|d| doc.sub(d, "Font"))
            .cloned()
            .unwrap_or_default()
    };
    let (mut mine, theirs) = (fonts(doc, form(doc)), fonts(doc, Some(&f)));
    for (k, v) in theirs.iter() {
        if !mine.has(k) {
            mine.set(k.clone(), v.clone());
        }
    }
    let da = doc.key(&f, "DA").cloned();
    if f.has(b"XFA") {
        doc.warn("xfa-removed", "dynamic form data was dropped");
    }
    set_form(doc, |x| {
        x.set("Fields", Object::Array(all));
        x.remove(b"XFA");
        if !mine.is_empty() {
            x.set("DR", Dictionary::from_iter([("Font", Object::Dictionary(mine))]));
        }
        if let (false, Some(da)) = (x.has(b"DA"), da) {
            x.set("DA", da);
        }
    })
}

/// Removes fields whose every widget belonged to deleted pages.
pub fn drop_orphans(doc: &mut Doc) -> Result<()> {
    if form(doc).is_none() {
        return Ok(());
    }
    let live = page_map(doc);
    fn keep(doc: &mut Doc, id: ObjectId, live: &HashMap<ObjectId, usize>, depth: usize) -> bool {
        let Ok(d) = doc.dict(id) else { return false };
        let kids: Vec<ObjectId> = doc
            .key(d, "Kids")
            .and_then(|k| k.as_array().ok())
            .into_iter()
            .flatten()
            .filter_map(|k| k.as_reference().ok())
            .collect();
        if kids.is_empty() || depth > 32 {
            return live.contains_key(&id);
        }
        let left: Vec<Object> = kids
            .into_iter()
            .filter(|k| keep(doc, *k, live, depth + 1))
            .map(Object::from)
            .collect();
        let any = !left.is_empty();
        if let Ok(d) = doc.dict_mut(id) {
            d.set("Kids", Object::Array(left));
        }
        any
    }
    let all: Vec<ObjectId> = form(doc)
        .and_then(|f| doc.key(f, "Fields"))
        .and_then(|a| a.as_array().ok())
        .into_iter()
        .flatten()
        .filter_map(|o| o.as_reference().ok())
        .collect();
    let left: Vec<Object> = all
        .into_iter()
        .filter(|i| keep(doc, *i, &live, 0))
        .map(Object::from)
        .collect();
    set_form(doc, |f| {
        f.set("Fields", Object::Array(left));
    })?;
    // Fields that are gone can't be calculated.
    let live: HashSet<ObjectId> = load(doc).into_iter().map(|f| f.id).collect();
    let order: Vec<Object> = form(doc)
        .and_then(|f| doc.key(f, "CO"))
        .and_then(|a| a.as_array().ok())
        .into_iter()
        .flatten()
        .filter(|o| o.as_reference().is_ok_and(|i| live.contains(&i)))
        .cloned()
        .collect();
    set_form(doc, |f| {
        if order.is_empty() {
            f.remove(b"CO");
        } else {
            f.set("CO", Object::Array(order));
        }
    })
}
