//! AcroForm reading, filling and creation.
use crate::{
    doc::{name, num, read_text, rect, text, Doc},
    draw::{self, Canvas},
    font::{Fonts, Style},
    geom::Matrix,
};
use ff_core::{Area, FfError, FieldKind, FieldValue, FormField, Result};
use lopdf::{Dictionary, Object, ObjectId};
use std::collections::{HashMap, HashSet};

const READ_ONLY: i64 = 1;
const REQUIRED: i64 = 1 << 1;
const MULTILINE: i64 = 1 << 12;
const RADIO: i64 = 1 << 15;
const PUSH: i64 = 1 << 16;
const COMBO: i64 = 1 << 17;

struct Field {
    id: ObjectId,
    name: String,
    ty: Vec<u8>,
    flags: i64,
    value: String,
    options: Vec<(String, String)>,
    label: String,
    da: String,
    widgets: Vec<ObjectId>,
}

fn form(doc: &Doc) -> Option<&Dictionary> {
    doc.sub(doc.catalog().ok()?, "AcroForm")
}
fn load(doc: &Doc) -> Vec<Field> {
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
fn states(doc: &Doc, w: ObjectId) -> Vec<String> {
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
            let (kind, ty) = match f.ty.as_slice() {
                b"Tx" if f.flags & MULTILINE != 0 => (Some(FieldKind::Multiline), "text"),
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
/// Whether the asked font looks like the one used to draw values.
fn plain_font(doc: &Doc, da: &str) -> bool {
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
        .map_or_else(|| key.to_owned(), |n| String::from_utf8_lossy(n).into_owned());
    let b = base.to_lowercase();
    ["helv", "arial", "liberationsans"].iter().any(|n| b.contains(n)) && !b.contains("bold") && !b.contains("oblique")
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

/// Draws a field value into a widget-sized form, in the widget's own space.
fn text_appearance(doc: &mut Doc, w: ObjectId, value: &str, da: &str, multiline: bool) -> Result<()> {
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
    if !plain_font(doc, da) {
        doc.warn("field-font-changed", "field text was drawn in a standard font");
    }
    let (mut f, st) = (Fonts::default(), Style::default());
    let mut size = if asked > 0.0 {
        asked
    } else if multiline {
        11.0
    } else {
        (bh * 0.65).clamp(4.0, 14.0)
    };
    let mut lines = vec![value.replace(['\r', '\n'], " ")];
    if multiline {
        loop {
            lines = draw::wrap(&mut f, value, st, size, bw - 4.0)?;
            if lines.len() as f64 * size * 1.2 <= bh || size <= 5.0 || asked > 0.0 {
                break;
            }
            size -= 0.5;
        }
        if lines.len() as f64 * size * 1.2 > bh + 1.0 {
            doc.warn("field-overflow", "some text does not fit its field");
        }
    } else {
        let tw = f.width(&lines[0], st)?;
        if tw * size > bw - 4.0 {
            if asked > 0.0 {
                doc.warn("field-overflow", "some text does not fit its field");
            } else {
                size = ((bw - 4.0) / tw).max(4.0);
            }
        }
    }
    let mut c = Canvas {
        ops: format!("{frame}/Tx BMC q 1 1 {:.2} {:.2} re W n\n", bw - 2.0, bh - 2.0),
        ..Default::default()
    };
    for (i, l) in lines.iter().enumerate() {
        let y = if multiline {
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

pub fn fill(doc: &mut Doc, values: &[FieldValue]) -> Result<()> {
    if form(doc).is_some_and(|f| f.has(b"XFA")) {
        return Err(FfError::edit(
            "this is a dynamic XFA form, which cannot be filled safely",
        ));
    }
    let all = load(doc);
    for v in values {
        let f = all
            .iter()
            .find(|f| f.name == v.name)
            .ok_or_else(|| FfError::invalid(format!("there is no field named “{}”", v.name)))?;
        if f.flags & READ_ONLY != 0 {
            return Err(FfError::invalid(format!("“{}” is read-only", v.name)));
        }
        match f.ty.as_slice() {
            b"Tx" => {
                let max = doc
                    .dict(f.id)
                    .ok()
                    .and_then(|d| doc.key(d, "MaxLen"))
                    .and_then(num)
                    .unwrap_or(0.0) as usize;
                if max > 0 && v.value.chars().count() > max {
                    return Err(FfError::invalid(format!("“{}” holds at most {max} characters", v.name)));
                }
                doc.dict_mut(f.id)?.set("V", text(&v.value));
                for w in &f.widgets {
                    text_appearance(doc, *w, &v.value, &f.da, f.flags & MULTILINE != 0)?;
                }
            }
            b"Ch" => {
                let shown = f.options.iter().find(|o| o.0 == v.value || o.1 == v.value);
                if shown.is_none() && !v.value.is_empty() && f.flags & (1 << 18) == 0 {
                    return Err(FfError::invalid(format!(
                        "“{}” is not a choice for “{}”",
                        v.value, v.name
                    )));
                }
                let (export, label) = shown.cloned().unwrap_or((v.value.clone(), v.value.clone()));
                let d = doc.dict_mut(f.id)?;
                d.set("V", text(&export));
                d.remove(b"I");
                for w in &f.widgets {
                    text_appearance(doc, *w, &label, &f.da, false)?;
                }
            }
            b"Btn" if f.flags & PUSH == 0 => {
                // A button may itself be called “No” or “0”.
                let named = f.widgets.iter().any(|w| states(doc, *w).contains(&v.value));
                let off = !named && matches!(v.value.to_ascii_lowercase().as_str(), "" | "off" | "false" | "no" | "0");
                let mut found = off;
                for w in &f.widgets {
                    let st = states(doc, *w);
                    let on = if f.flags & RADIO != 0 {
                        st.iter().find(|s| **s == v.value)
                    } else {
                        st.iter().find(|s| **s == v.value).or(st.first())
                    };
                    let pick = if off { None } else { on.cloned() };
                    found |= pick.is_some();
                    let s = pick.unwrap_or_else(|| "Off".into());
                    doc.dict_mut(*w)?.set("AS", name(&s));
                    if s != "Off" {
                        doc.dict_mut(f.id)?.set("V", name(&s));
                    }
                }
                if !found {
                    return Err(FfError::invalid(format!(
                        "“{}” is not a choice for “{}”",
                        v.value, v.name
                    )));
                }
                if off {
                    doc.dict_mut(f.id)?.set("V", name("Off"));
                }
            }
            _ => return Err(FfError::invalid(format!("“{}” cannot be filled", v.name))),
        }
    }
    if load(doc)
        .iter()
        .any(|f| f.ty == b"Tx" && doc.dict(f.id).is_ok_and(|d| d.has(b"AA")))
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
fn set_form(doc: &mut Doc, f: impl FnOnce(&mut Dictionary)) -> Result<()> {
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
        for w in &f.widgets {
            if !doc.dict(*w)?.has(b"AP") {
                let shown = f.options.iter().find(|o| o.0 == f.value).map_or(&f.value, |o| &o.1);
                text_appearance(doc, *w, shown, &f.da, f.flags & MULTILINE != 0)?;
            }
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
    let field = field.trim();
    if field.is_empty() || field.contains('.') {
        return Err(FfError::invalid("field names cannot be empty or contain a full stop"));
    }
    if load(doc).iter().any(|f| f.name == field) {
        return Err(FfError::invalid(format!("a field named “{field}” already exists")));
    }
    if a.w < 6.0 || a.h < 6.0 {
        return Err(FfError::invalid("draw a larger field"));
    }
    let id = doc.page(page)?;
    let g = doc.geo(id)?;
    let r = g.area_to_user(a);
    let mut d = Dictionary::from_iter([
        ("Type", name("Annot")),
        ("Subtype", name("Widget")),
        ("Rect", rect(r)),
        ("F", 4.into()),
        ("P", id.into()),
        ("T", text(field)),
        ("DA", Object::string_literal("/Helv 0 Tf 0 g")),
    ]);
    if !tooltip.is_empty() {
        d.set("TU", text(tooltip));
    }
    let mut mk = Dictionary::from_iter([("BC", Object::Array(vec![Object::Real(0.45); 3]))]);
    // Upright text on a rotated page needs the widget turned the other way.
    if g.rotation != 0 {
        mk.set("R", g.rotation as i64);
    }
    d.set("MK", mk);
    let mut flags = if required { REQUIRED } else { 0 };
    match kind {
        FieldKind::Text => d.set("FT", name("Tx")),
        FieldKind::Multiline => {
            d.set("FT", name("Tx"));
            flags |= MULTILINE;
        }
        FieldKind::Dropdown => {
            if options.is_empty() {
                return Err(FfError::invalid("add at least one choice"));
            }
            d.set("FT", name("Ch"));
            flags |= COMBO;
            d.set("Opt", Object::Array(options.iter().map(|o| text(o)).collect()));
        }
        FieldKind::Checkbox => {
            let (w, h) = (r[2] - r[0], r[3] - r[1]);
            let frame = format!("0.45 G 1 w 0.5 0.5 {:.2} {:.2} re S", w - 1.0, h - 1.0);
            let tick = format!(
                "{frame} 0 G {:.2} w {:.2} {:.2} m {:.2} {:.2} l {:.2} {:.2} l S",
                (w * 0.1).max(1.0),
                w * 0.2,
                h * 0.5,
                w * 0.42,
                h * 0.25,
                w * 0.8,
                h * 0.78
            );
            let mut ap = |c: String| {
                Canvas {
                    ops: c,
                    ..Default::default()
                }
                .form(doc, [0.0, 0.0, w, h])
            };
            let (on, off) = (ap(tick), ap(frame));
            d.set("FT", name("Btn"));
            d.set("AS", name("Off"));
            d.set("V", name("Off"));
            d.set(
                "AP",
                Dictionary::from_iter([(
                    "N",
                    Object::Dictionary(Dictionary::from_iter([("Yes", on.into()), ("Off", off.into())])),
                )]),
            );
        }
    }
    d.set("Ff", flags);
    let w = doc.d.add_object(d);
    crate::annot::attach(doc, id, w)?;
    let mut fs = form(doc)
        .and_then(|f| doc.key(f, "Fields"))
        .and_then(|a| a.as_array().ok())
        .cloned()
        .unwrap_or_default();
    fs.push(w.into());
    let helv = Dictionary::from_iter([
        ("Type", name("Font")),
        ("Subtype", name("Type1")),
        ("BaseFont", name("Helvetica")),
        ("Encoding", name("WinAnsiEncoding")),
    ]);
    let has_dr = form(doc).is_some_and(|f| f.has(b"DR"));
    set_form(doc, |f| {
        f.set("Fields", Object::Array(fs));
        if !has_dr {
            f.set(
                "DR",
                Dictionary::from_iter([(
                    "Font",
                    Object::Dictionary(Dictionary::from_iter([("Helv", Object::Dictionary(helv))])),
                )]),
            );
        }
    })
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
        f.remove(b"CO");
    })
}
