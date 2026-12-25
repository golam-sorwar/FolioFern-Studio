//! XML for records. A type on each element distinguishes empty strings, objects and lists.
use super::structured::{parse_xml_safe, push_xml_escaped_text, unique_json, ExactJson};
use ff_core::{FfError, Result};
use std::collections::BTreeMap;

fn element(out: &mut String, key: &str, value: &ExactJson<'_>) -> Result<()> {
    if !key.starts_with(|c: char| c.is_ascii_alphabetic() || c == '_')
        || !key.chars().all(|c| c.is_ascii_alphanumeric() || "_-.".contains(c))
    {
        return Err(FfError::invalid("Use simple XML names for the root and all keys."));
    }
    let kind = match value {
        ExactJson::Array(..) => "array",
        ExactJson::Object(..) => "object",
        ExactJson::Number(_) => "number",
        ExactJson::Bool(_) => "boolean",
        ExactJson::Null => "null",
        ExactJson::String(_) => "string",
    };
    out.push_str(&format!("<{key} type=\"{kind}\">"));
    match value {
        ExactJson::Object(fields, _) => {
            for (name, child) in fields {
                element(out, name, child)?;
            }
        }
        ExactJson::Array(items, _) => {
            for item in items {
                element(out, "item", item)?;
            }
        }
        ExactJson::String(s) => {
            if s.contains('\r') {
                return Err(FfError::invalid("XML would change carriage returns in this text."));
            }
            push_xml_escaped_text(out, s);
        }
        ExactJson::Number(s) => out.push_str(s),
        ExactJson::Bool(b) => out.push_str(if *b { "true" } else { "false" }),
        ExactJson::Null => {}
    }
    out.push_str(&format!("</{key}>"));
    if out.len() > 8 << 20 {
        return Err(FfError::invalid("The XML result exceeds 8 MiB."));
    }
    Ok(())
}

pub fn json_to_xml(input: &str, root: &str) -> Result<String> {
    let mut out = String::new();
    element(&mut out, root, &unique_json(input, true)?)?;
    parse_xml_safe(&out).map_err(|_| FfError::invalid("This data cannot be represented safely in XML."))?;
    Ok(out)
}

fn quoted(s: &str) -> Result<String> {
    serde_json::to_string(s).map_err(|_| FfError::invalid("Invalid XML text."))
}

fn decode(node: roxmltree::Node<'_, '_>, depth: usize) -> Result<String> {
    if depth > 128
        || node.tag_name().namespace().is_some()
        || node.attributes().any(|a| a.name() != "type" || a.namespace().is_some())
    {
        return Err(FfError::invalid(
            "Use simple XML up to 128 levels, with only optional type attributes.",
        ));
    }
    let items = node.children().filter(|n| n.is_element());
    let mut raw = String::new();
    for child in node.children().filter(|n| n.is_text()) {
        raw.push_str(child.text().unwrap_or_default());
    }
    let nested = items.clone().next().is_some();
    let kind = node
        .attribute("type")
        .unwrap_or(if nested { "object" } else { "string" });
    if matches!(kind, "object" | "array") && raw.trim().is_empty() {
        let mut fields = BTreeMap::<_, Vec<String>>::new();
        for child in items {
            let name = child.tag_name().name();
            if kind == "array" && name != "item" {
                return Err(FfError::invalid("Use item elements inside a typed array."));
            }
            fields.entry(name).or_default().push(decode(child, depth + 1)?);
        }
        if kind == "array" {
            return Ok(format!("[{}]", fields.remove("item").unwrap_or_default().join(",")));
        }
        let mut parts = Vec::new();
        for (name, values) in fields {
            let value = if values.len() == 1 {
                values.join("")
            } else {
                format!("[{}]", values.join(","))
            };
            parts.push(format!("{}:{value}", quoted(name)?));
        }
        return Ok(format!("{{{}}}", parts.join(",")));
    }
    if !nested {
        match kind {
            "string" => return quoted(&raw),
            "null" if raw.is_empty() => return Ok("null".into()),
            "boolean" if matches!(raw.as_str(), "true" | "false") => return Ok(raw),
            "number" if matches!(unique_json(&raw, true)?, ExactJson::Number(_)) => return Ok(raw),
            _ => {}
        }
    }
    Err(FfError::invalid(
        "Mixed content or an unsupported XML type. Check this element.",
    ))
}

pub fn xml_to_json(input: &str) -> Result<String> {
    let doc = parse_xml_safe(input)
        .map_err(|e| FfError::invalid(format!("Line {}, column {}: {}", e.line, e.column, e.message)))?;
    decode(doc.root_element(), 0)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn typed_xml_round_trips_exact_records_and_refuses_unsafe_input() {
        let src = r#"{"a":[1e400,-0,1.20,true,null,"<&",{}]}"#;
        assert_eq!(xml_to_json(&json_to_xml(src, "root").unwrap()).unwrap(), src);
        assert_eq!(xml_to_json("<r><a>1</a><a>2</a></r>").unwrap(), r#"{"a":["1","2"]}"#);
        assert!(json_to_xml(r#"{"x":1,"x":2}"#, "root").is_err());
        assert!(xml_to_json("<!DOCTYPE x><x/>").is_err());
        assert!(xml_to_json("<r a='b'/>").is_err());
    }
}
