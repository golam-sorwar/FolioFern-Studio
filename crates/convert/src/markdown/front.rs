//! Front matter: finds it, and reads the simple entries that people change. Nothing in it is ever dropped.
use super::source::Offsets;
use ff_core::{MdMeta, MdMetaFormat, MdRange};

/// The format, where it ends with its last mark, and where its lines are.
pub(super) fn find(text: &str) -> Option<(MdMetaFormat, usize, MdRange)> {
    let o = text.find(['\n', '\r'])?;
    let first = text[..o].trim_end();
    let (format, ends): (_, &[&str]) = match first {
        "---" => (MdMetaFormat::Yaml, &["---", "..."]),
        "+++" => (MdMetaFormat::Toml, &["+++"]),
        _ => return None,
    };
    // Longer than a megabyte is no front matter.
    let lines = Offsets::new(&text[..text.floor_char_boundary(1 << 20)]);
    let inner = lines.span(1).0;
    for l in 1..lines.lines() {
        let (a, b) = lines.span(l);
        if ends.contains(&text[a..b].trim_end()) {
            let body = MdRange::new(inner, a);
            // Two rules with words between them are no front matter.
            let real = entries(text, body, format);
            let blank = text[inner..a].trim().is_empty();
            return (!real.is_empty() || blank && format == MdMetaFormat::Toml).then_some((format, b, body));
        }
    }
    None
}
fn unquoted(v: &str) -> String {
    let v = v.trim();
    let b = v.as_bytes();
    if v.len() > 1 && b[0] == b[v.len() - 1] {
        if b[0] == b'"' {
            return v[1..v.len() - 1].replace("\\\"", "\"").replace("\\\\", "\\");
        }
        if b[0] == b'\'' {
            return v[1..v.len() - 1].replace("''", "'");
        }
    }
    v.to_owned()
}
/// A comment after a value, which stands outside of quotes.
fn without_comment(v: &str) -> &str {
    let mut quote = None;
    let mut before = ' ';
    for (i, c) in v.char_indices() {
        match quote {
            Some(q) if c == q => quote = None,
            None if c == '"' || c == '\'' => quote = Some(c),
            None if c == '#' && before.is_whitespace() => return v[..i].trim_end(),
            _ => {}
        }
        before = c;
    }
    v.trim_end()
}
pub(super) fn entries(text: &str, body: MdRange, format: MdMetaFormat) -> Vec<MdMeta> {
    let part = &text[body.at()];
    let base = body.start as usize;
    let lines = Offsets::new(part);
    let mut out: Vec<MdMeta> = vec![];
    let sign = if format == MdMetaFormat::Yaml { ':' } else { '=' };
    for l in 0..lines.lines() {
        let (a, b) = lines.span(l);
        let line = &part[a..b];
        if line.trim().is_empty() || line.starts_with('#') {
            continue;
        }
        let inner = line.starts_with([' ', '\t', '-']) || format == MdMetaFormat::Toml && line.starts_with([']', '[']);
        if inner {
            // It belongs to the entry before it.
            if let Some(m) = out.last_mut() {
                m.range.end = (base + b) as u32;
                match line.trim_start().strip_prefix("- ") {
                    Some(v) if m.simple == m.values.is_empty() || !m.simple => {
                        let v = without_comment(v);
                        if v.contains(": ") {
                            m.values.clear();
                        } else {
                            m.values.push(unquoted(v));
                        }
                    }
                    _ => {}
                }
                m.simple = false;
            }
            continue;
        }
        let Some((k, v)) = line.split_once(sign) else { continue };
        let k = k.trim();
        if k.is_empty()
            || k.len() > 200
            || format == MdMetaFormat::Yaml && !(v.is_empty() || v.starts_with([' ', '\t']))
        {
            continue;
        }
        let value = without_comment(v);
        let at = a + line.len() - v.len() + (value.len() - value.trim_start().len());
        let value = value.trim();
        let list = value.strip_prefix('[').and_then(|v| v.strip_suffix(']'));
        let block = value.starts_with(['|', '>', '{', '&', '*', '!']) || value.starts_with("\"\"\"");
        out.push(MdMeta {
            key: unquoted(k),
            values: match list {
                Some(l) => l.split(',').map(unquoted).filter(|v| !v.is_empty()).collect(),
                None if value.is_empty() || block => vec![],
                None => vec![unquoted(value)],
            },
            simple: !block,
            range: MdRange::new(base + a, base + b),
            value: MdRange::new(base + at, base + at + value.len()),
        });
        if out.len() >= 2000 {
            break;
        }
    }
    out
}
