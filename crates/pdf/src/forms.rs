//! AcroForm reading, filling and creation.
use crate::{
    doc::{name, num, read_text, text, Doc},
    draw::{self, Canvas},
    font::{Fonts, Style},
    geom::Matrix,
    rule,
};
use ff_core::{Area, FfError, FieldKind, FieldValue, FormField, NewField, Reckon, Result};
use lopdf::{Dictionary, Object, ObjectId};
use std::collections::{HashMap, HashSet};

pub(crate) const READ_ONLY: i64 = 1;
pub(crate) const REQUIRED: i64 = 1 << 1;
const NO_EXPORT: i64 = 1 << 2;
pub(crate) const MULTILINE: i64 = 1 << 12;
const PASSWORD: i64 = 1 << 13;
pub(crate) const RADIO: i64 = 1 << 15;
const PUSH: i64 = 1 << 16;
/// Combo for choices, and comb spacing for text.
pub(crate) const COMBO: i64 = 1 << 17;
const EDIT: i64 = 1 << 18;
const MULTI: i64 = 1 << 21;

pub(crate) struct Field {
    pub id: ObjectId,
    pub name: String,
    pub ty: Vec<u8>,
    pub flags: i64,
    value: String,
    default_value: String,
    options: Vec<(String, String)>,
    label: String,
    da: String,
    pub widgets: Vec<ObjectId>,
}

pub(crate) fn form(doc: &Doc) -> Option<&Dictionary> {
    doc.sub(doc.catalog().ok()?, "AcroForm")
}
fn read_options(doc: &Doc, d: &Dictionary) -> Vec<(String, String)> {
    doc.key(d, "Opt")
        .and_then(|a| a.as_array().ok())
        .into_iter()
        .flatten()
        .filter_map(|o| match doc.get(o) {
            Object::Array(p) => {
                let a = read_text(doc.get(p.first()?))?;
                let b = p
                    .get(1)
                    .and_then(|o| read_text(doc.get(o)))
                    .unwrap_or_else(|| a.clone());
                Some((a, b))
            }
            s => read_text(s).map(|s| (s.clone(), s)),
        })
        .collect()
}
fn value_text(doc: &Doc, v: Option<&Object>, ty: &[u8], flags: i64) -> String {
    match v {
        None | Some(Object::Null) => String::new(),
        Some(Object::Array(a)) if ty == b"Ch" && flags & MULTI != 0 => a
            .iter()
            .filter_map(|o| read_text(doc.get(o)))
            .collect::<Vec<_>>()
            .join("\n"),
        Some(Object::Array(a)) => a.first().and_then(|o| read_text(doc.get(o))).unwrap_or_default(),
        Some(v) => read_text(v).unwrap_or_default(),
    }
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
        default: Option<Object>,
        options: Option<Vec<(String, String)>>,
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
                    default: None,
                    options: None,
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
        let default = doc.key(d, "DV").cloned().or(up.default);
        let options = if doc.key(d, "Opt").is_some() {
            Some(read_options(doc, d))
        } else {
            up.options
        };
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
                        default: default.clone(),
                        options: options.clone(),
                        da: da.clone(),
                    },
                ));
            }
            continue;
        }
        out.push(Field {
            id,
            name,
            ty: ty.clone(),
            flags,
            value: value_text(doc, value.as_ref(), &ty, flags),
            default_value: value_text(doc, default.as_ref(), &ty, flags),
            options: options.unwrap_or_default(),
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
                b"Tx" if f.flags & PASSWORD != 0 => (Some(FieldKind::Text), "password"),
                b"Tx" if f.flags & MULTILINE != 0 => (Some(FieldKind::Multiline), "text"),
                b"Tx" if rule.as_ref().is_some_and(|r| r.date.is_some()) => (Some(FieldKind::Text), "date"),
                b"Tx" if f.flags & COMBO != 0 => (Some(FieldKind::Text), "comb"),
                b"Tx" => (Some(FieldKind::Text), "text"),
                b"Btn" if f.flags & PUSH != 0 => (None, "button"),
                b"Btn" if f.flags & RADIO != 0 => (None, "radio"),
                b"Btn" => (Some(FieldKind::Checkbox), "checkbox"),
                b"Ch" if f.flags & COMBO != 0 && f.flags & EDIT != 0 => {
                    (Some(FieldKind::Dropdown), "editable-dropdown")
                }
                b"Ch" if f.flags & COMBO != 0 => (Some(FieldKind::Dropdown), "dropdown"),
                b"Ch" if f.flags & MULTI != 0 => (Some(FieldKind::List), "multi-list"),
                b"Ch" => (Some(FieldKind::List), "list"),
                b"Sig" => (None, "signature"),
                _ => (None, "unknown"),
            };
            // Every widget of a field is shown, so repeated widgets stay in step by name.
            // A secret password value is never handed to the page or a data file.
            let value = if f.flags & PASSWORD != 0 {
                String::new()
            } else {
                f.value.clone()
            };
            f.widgets
                .iter()
                .copied()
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
                        value: value.clone(),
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

/// Replaces letters no bundled face can draw, so the rest of the value still shows and the loss is named.
fn usable_text(f: &mut Fonts, value: &str, st: Style, doc: &mut Doc, title: &str) -> String {
    let mut out = String::with_capacity(value.len());
    let mut missing = false;
    for c in value.chars() {
        if c.is_whitespace() || c.is_control() || f.width(&c.to_string(), st).is_ok() {
            out.push(c);
        } else {
            out.push('?');
            missing = true;
        }
    }
    if missing {
        doc.warn(
            "field-glyphs-missing",
            format!("characters the font lacks were replaced in “{title}”"),
        );
    }
    out
}

/// Draws a field value into a widget-sized form, in the widget's own space. With `choices`, a list that shows
/// them all and marks the selected ones.
#[allow(clippy::too_many_arguments)]
fn text_appearance(
    doc: &mut Doc,
    w: ObjectId,
    value: &str,
    da: &str,
    multiline: bool,
    choices: Option<&[String]>,
    selected: Option<&[String]>,
    max_len: Option<usize>,
    comb: bool,
    password: bool,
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
    let raw = if password {
        "*".repeat(value.chars().count())
    } else {
        value.to_owned()
    };
    let raw = usable_text(&mut f, &raw, st, doc, &title);
    let choice_lines: Option<Vec<String>> =
        choices.map(|c| c.iter().map(|l| usable_text(&mut f, l, st, doc, &title)).collect());
    let selected_lines: Option<Vec<String>> =
        selected.map(|c| c.iter().map(|l| usable_text(&mut f, l, st, doc, &title)).collect());
    let least = 5.0f64.min(if asked > 0.0 { asked } else { 5.0 });
    let mut size = if asked > 0.0 {
        asked
    } else if multiline || choice_lines.is_some() {
        11.0
    } else {
        (bh * 0.65).clamp(4.0, 14.0)
    };
    let mut lines = vec![raw.replace(['\r', '\n'], " ")];
    if let Some(c) = &choice_lines {
        lines = c.clone();
        size = size.min(((bh - 4.0) / (c.len().max(1) as f64 * 1.2)).max(least));
    } else if multiline {
        // Text shrinks before any of it is hidden, whatever size was asked for.
        loop {
            lines = broken(
                &mut f,
                &raw.replace("\r\n", "\n").replace('\r', "\n"),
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
    let cells = (comb && !multiline && choice_lines.is_none())
        .then_some(max_len)
        .flatten()
        .filter(|n| *n > 0);
    if let Some(n) = cells {
        let cell = bw / n as f64;
        size = size.min(cell * 1.3).max(least.min(bh * 0.5));
        if lines[0].chars().count() > n {
            doc.warn("field-overflow", title.clone());
        }
    }
    if asked > 0.0 && size < asked - 0.01 {
        doc.warn("field-text-smaller", title.clone());
    }
    let mut c = Canvas {
        ops: format!("{frame}/Tx BMC q 1 1 {:.2} {:.2} re W n\n", bw - 2.0, bh - 2.0),
        ..Default::default()
    };
    if let Some(n) = cells {
        let cell = bw / n as f64;
        let y = (bh - size * 0.7) / 2.0;
        for (i, ch) in lines[0].chars().take(n).enumerate() {
            let l = ch.to_string();
            let w = f.width(&l, st)? * size;
            let x = i as f64 * cell + (cell - w) / 2.0;
            c.line(doc, &mut f, &l, st, size, &ink, Matrix::translate(x, y))?;
        }
    } else {
        for (i, l) in lines.iter().enumerate() {
            let y = if multiline || choice_lines.is_some() {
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
            let marked = selected_lines
                .as_ref()
                .map_or_else(|| !value.is_empty() && l == value, |s| s.iter().any(|x| x == l));
            if choice_lines.is_some() && marked {
                c.ops += &format!(
                    "q 0.8 0.87 0.96 rg 1 {:.2} {:.2} {:.2} re f Q\n",
                    y - 0.25 * size,
                    bw - 2.0,
                    size * 1.2
                );
            }
            c.line(doc, &mut f, l, st, size, &ink, Matrix::translate(x, y))?;
        }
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
    let (rule_read, shape, _) = rule::read(doc, doc.dict(f.id)?);
    if f.ty == b"Ch" {
        let shown = f.options.iter().find(|o| o.0 == value).map_or(value, |o| &o.1);
        let all: Vec<String> = f.options.iter().map(|o| o.1.clone()).collect();
        let multi = f.flags & MULTI != 0;
        let chosen: Vec<String> = if value.is_empty() {
            vec![]
        } else if multi {
            value
                .split('\n')
                .map(|v| {
                    f.options
                        .iter()
                        .find(|o| o.0 == v)
                        .map_or_else(|| v.to_owned(), |o| o.1.clone())
                })
                .collect()
        } else {
            vec![shown.to_owned()]
        };
        let list = (f.flags & COMBO == 0).then_some(all.as_slice());
        let marks = (f.flags & COMBO == 0).then_some(chosen.as_slice());
        for w in &f.widgets {
            text_appearance(doc, *w, shown, &f.da, false, list, marks, None, false, false)?;
        }
        return Ok(());
    }
    let shown = if f.flags & PASSWORD != 0 {
        value.to_owned()
    } else {
        rule::shown(value, &shape)
    };
    let comb = f.flags & COMBO != 0;
    let max_len = if comb {
        rule_read.and_then(|r| r.longest).map(|n| n as usize)
    } else {
        None
    };
    let password = f.flags & PASSWORD != 0;
    for w in &f.widgets {
        text_appearance(
            doc,
            *w,
            &shown,
            &f.da,
            f.flags & MULTILINE != 0,
            None,
            None,
            max_len,
            comb,
            password,
        )?;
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
struct Calc {
    id: ObjectId,
    name: String,
    how: Reckon,
    from: Vec<String>,
    decimals: Option<u8>,
}

/// Warns about formulas that can never be worked out, then works out the rest in dependency order.
fn reckon(doc: &mut Doc) -> Result<()> {
    let order: Vec<ObjectId> = form(doc)
        .and_then(|f| doc.key(f, "CO"))
        .and_then(|a| a.as_array().ok())
        .into_iter()
        .flatten()
        .filter_map(|o| o.as_reference().ok())
        .collect();
    let all = load(doc);
    let mut calcs: HashMap<String, Calc> = HashMap::new();
    let mut shapes: HashMap<String, rule::Shape> = HashMap::new();
    let mut warnings: Vec<(&str, String)> = vec![];
    for f in &all {
        let Ok(d) = doc.dict(f.id) else { continue };
        let (r, shape, script) = rule::read(doc, d);
        shapes.insert(f.name.clone(), shape);
        let Some(r) = r else {
            if script {
                warnings.push(("calculations-not-run", f.name.clone()));
            }
            continue;
        };
        if f.ty == b"Tx" && r.reckon.is_some() {
            if script {
                warnings.push((
                    "formula-conflict",
                    format!(
                        "“{}” has both a calculation and a script; the script is never run",
                        f.name
                    ),
                ));
            }
            calcs.insert(
                f.name.clone(),
                Calc {
                    id: f.id,
                    name: f.name.clone(),
                    how: r.reckon.unwrap_or(Reckon::Sum),
                    from: r.from.clone(),
                    decimals: r.decimals,
                },
            );
        } else if script {
            warnings.push(("calculations-not-run", f.name.clone()));
        }
    }
    // A name may stand for a whole group of fields. Missing ones still count as zero, and are named.
    let names: Vec<String> = all.iter().map(|f| f.name.clone()).collect();
    let keys: Vec<String> = calcs.keys().cloned().collect();
    for key in &keys {
        let Some(c) = calcs.get_mut(key) else { continue };
        let mut expanded = vec![];
        for n in &c.from {
            let lead = format!("{n}.");
            let found: Vec<String> = names
                .iter()
                .filter(|x| *x == n || x.starts_with(&lead))
                .cloned()
                .collect();
            if found.is_empty() {
                warnings.push((
                    "formula-missing",
                    format!("“{}” calculates from “{n}”, which is not in this form", c.name),
                ));
            }
            expanded.extend(found);
        }
        c.from = expanded;
    }
    for (code, detail) in warnings {
        doc.warn(code, detail);
    }
    let ordered_ids: Vec<ObjectId> = {
        let mut seen = HashSet::new();
        let mut ids = vec![];
        for id in order.iter().copied().chain(all.iter().map(|f| f.id)) {
            if seen.insert(id) {
                ids.push(id);
            }
        }
        ids
    };
    let sequence: Vec<String> = ordered_ids
        .iter()
        .filter_map(|i| all.iter().find(|f| f.id == *i))
        .map(|f| f.name.clone())
        .collect();
    let mut state: HashMap<String, u8> = HashMap::new();
    let mut stack: Vec<String> = vec![];
    let mut done: Vec<String> = vec![];
    let mut bad: HashSet<String> = HashSet::new();
    let mut cycles: Vec<String> = vec![];
    fn visit(
        name: &str,
        calcs: &HashMap<String, Calc>,
        state: &mut HashMap<String, u8>,
        stack: &mut Vec<String>,
        done: &mut Vec<String>,
        bad: &mut HashSet<String>,
        cycles: &mut Vec<String>,
    ) {
        match state.get(name).copied() {
            Some(2) => return,
            Some(1) => {
                if let Some(pos) = stack.iter().position(|x| x == name) {
                    let mut chain: Vec<String> = stack[pos..].to_vec();
                    chain.push(name.to_owned());
                    cycles.push(chain.join(" → "));
                    bad.extend(stack[pos..].iter().cloned());
                }
                return;
            }
            _ => {}
        }
        let Some(c) = calcs.get(name) else { return };
        state.insert(name.to_owned(), 1);
        stack.push(name.to_owned());
        let mut ok = true;
        for dep in &c.from {
            if calcs.contains_key(dep) {
                visit(dep, calcs, state, stack, done, bad, cycles);
                if bad.contains(dep) {
                    ok = false;
                }
            }
        }
        stack.pop();
        state.insert(name.to_owned(), 2);
        if ok && !bad.contains(name) {
            done.push(name.to_owned());
        } else {
            bad.insert(name.to_owned());
        }
    }
    for name in &sequence {
        if calcs.contains_key(name) {
            visit(name, &calcs, &mut state, &mut stack, &mut done, &mut bad, &mut cycles);
        }
    }
    for chain in cycles {
        doc.warn(
            "formula-cycle",
            format!("these fields calculate from each other: {chain}"),
        );
    }
    let mut now: HashMap<String, String> = all.iter().map(|f| (f.name.clone(), f.value.clone())).collect();
    for name in &done {
        let Some(c) = calcs.get(name) else { continue };
        let mut v = vec![];
        for x in &c.from {
            let t = now.get(x).map_or("", String::as_str);
            let shape = shapes.get(x).cloned().unwrap_or_default();
            match rule::number(t, &shape) {
                Some(n) => v.push(n),
                None => {
                    if !matches!(t.trim(), "" | "Off") {
                        doc.warn("not-a-number", x.clone());
                    }
                    v.push(0.0);
                }
            }
        }
        let value = rule::stored(rule::reckon(c.how, &v), c.decimals);
        if let Some(f) = all.iter().find(|f| f.id == c.id) {
            if value != f.value {
                doc.dict_mut(f.id)?.set("V", text(&value));
                draw_value(doc, f, &value)?;
            }
        }
        now.insert(c.name.clone(), value);
    }
    if !done.is_empty() {
        let done_ids: HashSet<ObjectId> = done.iter().filter_map(|n| calcs.get(n).map(|c| c.id)).collect();
        let mut ordered: Vec<Object> = done
            .iter()
            .filter_map(|n| calcs.get(n).map(|c| Object::from(c.id)))
            .collect();
        // Keep entries for fields with scripts that are not understood.
        let old: Vec<ObjectId> = form(doc)
            .and_then(|f| doc.key(f, "CO"))
            .and_then(|a| a.as_array().ok())
            .into_iter()
            .flatten()
            .filter_map(|o| o.as_reference().ok())
            .collect();
        for id in old {
            let kept = all.iter().any(|f| f.id == id);
            if !done_ids.contains(&id) && kept && !calcs.values().any(|c| c.id == id) {
                ordered.push(id.into());
            }
        }
        set_form(doc, |f| f.set("CO", Object::Array(ordered)))?;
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
            if f.flags & MULTILINE == 0 && v.value.contains(['\r', '\n']) {
                return Err(FfError::invalid(format!("“{}” needs a single line", v.name)));
            }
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
        b"Ch" if f.flags & MULTI != 0 => {
            let mut out: Vec<String> = vec![];
            for part in v.value.split('\n').map(str::trim).filter(|s| !s.is_empty()) {
                let Some(o) = f.options.iter().find(|o| o.0 == part || o.1 == part) else {
                    return choice();
                };
                if !out.contains(&o.0) {
                    out.push(o.0.clone());
                }
            }
            Ok(out.join("\n"))
        }
        b"Ch" => match f.options.iter().find(|o| o.0 == v.value || o.1 == v.value) {
            Some(o) => Ok(o.0.clone()),
            None if v.value.is_empty() || f.flags & EDIT != 0 => Ok(v.value.clone()),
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
fn refuse_xfa(doc: &Doc) -> Result<()> {
    if form(doc).is_some_and(|f| f.has(b"XFA")) {
        Err(FfError::edit(
            "this is a dynamic XFA form, which cannot be filled safely",
        ))
    } else {
        Ok(())
    }
}
fn store_value(doc: &mut Doc, f: &Field, value: &str) -> Result<()> {
    if f.ty == b"Btn" {
        let stored = if value.is_empty() { "Off" } else { value };
        for w in &f.widgets {
            let on = states(doc, *w);
            let state = if stored.eq_ignore_ascii_case("off") {
                "Off".to_owned()
            } else if f.flags & RADIO != 0 {
                if on.iter().any(|s| s == stored) {
                    stored.to_owned()
                } else {
                    "Off".into()
                }
            } else {
                on.iter()
                    .find(|s| *s == stored)
                    .cloned()
                    .or_else(|| on.first().cloned())
                    .unwrap_or_else(|| stored.to_owned())
            };
            doc.dict_mut(*w)?.set("AS", name(&state));
        }
        doc.dict_mut(f.id)?.set("V", name(stored));
        return Ok(());
    }
    {
        let d = doc.dict_mut(f.id)?;
        if f.ty == b"Ch" && f.flags & MULTI != 0 {
            let arr: Vec<Object> = value.split('\n').filter(|s| !s.is_empty()).map(text).collect();
            d.set("V", Object::Array(arr));
        } else {
            d.set("V", text(value));
        }
        d.remove(b"I");
    }
    draw_value(doc, f, value)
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
    refuse_xfa(doc)?;
    let all = load(doc);
    for v in values {
        let matched: Vec<&Field> = all.iter().filter(|f| f.name == v.name).collect();
        if matched.is_empty() {
            return Err(FfError::invalid(format!("there is no field named “{}”", v.name)));
        }
        let mut accepted = Vec::with_capacity(matched.len());
        for f in &matched {
            accepted.push(allowed(doc, f, v)?);
        }
        for (f, value) in matched.into_iter().zip(accepted) {
            store_value(doc, f, &value)?;
        }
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

/// Sets the default answer of a field, which [`reset`] restores.
pub fn set_default(doc: &mut Doc, name: &str, value: &str) -> Result<()> {
    let all = load(doc);
    let f = all
        .iter()
        .find(|f| f.name == name)
        .ok_or_else(|| FfError::invalid(format!("there is no field named “{name}”")))?;
    let v = FieldValue {
        name: name.into(),
        value: value.into(),
    };
    let accepted = allowed(doc, f, &v)?;
    let d = doc.dict_mut(f.id)?;
    if f.ty == b"Btn" {
        let dv = if accepted.is_empty() { "Off" } else { accepted.as_str() };
        d.set("DV", crate::doc::name(dv));
    } else if f.ty == b"Ch" && f.flags & MULTI != 0 {
        let arr: Vec<Object> = accepted.split('\n').filter(|s| !s.is_empty()).map(text).collect();
        d.set("DV", Object::Array(arr));
    } else {
        d.set("DV", text(&accepted));
    }
    Ok(())
}

/// Puts named fields, or every field when `names` is empty, back to their default answers.
pub fn reset(doc: &mut Doc, names: &[String]) -> Result<()> {
    refuse_xfa(doc)?;
    let all = load(doc);
    if let Some(n) = names.iter().find(|n| !all.iter().any(|f| &f.name == *n)) {
        return Err(FfError::invalid(format!("there is no field named “{n}”")));
    }
    for f in &all {
        if !names.is_empty() && !names.iter().any(|n| n == &f.name) {
            continue;
        }
        let value = if f.ty == b"Btn" && f.default_value.is_empty() {
            "Off".to_owned()
        } else {
            f.default_value.clone()
        };
        store_value(doc, f, &value)?;
    }
    reckon(doc)?;
    refresh(doc)?;
    set_form(doc, |f| {
        f.remove(b"NeedAppearances");
    })?;
    Ok(())
}

/// Form fields that may leave the document. Fields marked not for export and passwords are left out.
pub fn exported_fields(doc: &Doc) -> Vec<FormField> {
    let all = load(doc);
    let skipped: HashSet<String> = all
        .iter()
        .filter(|x| x.flags & (NO_EXPORT | PASSWORD) != 0)
        .map(|x| x.name.clone())
        .collect();
    fields(doc).into_iter().filter(|f| !skipped.contains(&f.name)).collect()
}

/// Values to write into a data file. Fields marked not for export and passwords are left out.
pub fn exported(doc: &Doc) -> Vec<(String, String)> {
    let all = load(doc);
    let mut seen = HashSet::new();
    fields(doc)
        .into_iter()
        .filter_map(|f| {
            if !seen.insert(f.name.clone()) {
                return None;
            }
            if all
                .iter()
                .find(|x| x.name == f.name)
                .is_some_and(|x| x.flags & (NO_EXPORT | PASSWORD) != 0)
            {
                return None;
            }
            Some((f.name, f.value))
        })
        .collect()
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
