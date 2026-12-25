//! Safe offline SVG sanitizer/optimiser, WCAG 2.1 contrast calculator,
//! CSS gradient builder & unit converter, inert HTML sanitizer, and Markdown snippets.
//!
//! Neither SVG optimisation nor inert HTML sanitization ever permits scripts,
//! event handler attributes, `javascript:` URLs, or remote network resources.

use ff_core::{FfError, Result};
use roxmltree::{Document, Node, NodeType, ParsingOptions};
use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;

/// Upper bound on SVG input size (16 MiB).
const MAX_SVG_BYTES: usize = 16 * 1024 * 1024;
/// Upper bound on parsed SVG nodes.
const MAX_SVG_NODES: u32 = 200_000;
/// Upper bound on SVG element nesting depth.
const MAX_SVG_DEPTH: usize = 128;
/// Upper bound on HTML input size for inert sanitization (16 MiB).
const MAX_HTML_BYTES: usize = 16 * 1024 * 1024;

const SVG_NS: &str = "http://www.w3.org/2000/svg";
const XLINK_NS: &str = "http://www.w3.org/1999/xlink";

// ---------------------------------------------------------------------------
// Safe SVG sanitizer & optimiser
// ---------------------------------------------------------------------------

/// Outcome of [`sanitize_and_optimize_svg`].
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SvgOptimizeResult {
    pub svg: String,
    pub bytes_before: usize,
    pub bytes_after: usize,
    pub savings_percent: f32,
    pub stripped_hazards: Vec<String>,
}

/// Sanitizes and minifies an SVG document locally.
/// Strips executable elements, event handlers, dangerous/remote URLs, XML comments,
/// editor metadata, and redundant whitespace while reporting every stripped hazard.
pub fn sanitize_and_optimize_svg(svg: &str) -> Result<SvgOptimizeResult> {
    if svg.len() > MAX_SVG_BYTES {
        return Err(FfError::invalid("SVG input exceeds maximum supported size"));
    }
    if svg.trim().is_empty() {
        return Err(FfError::invalid("SVG input is empty"));
    }

    let bytes_before = svg.len();
    let mut hazards = Vec::new();

    // Reject internal DTD entity definitions outright; strip benign external DOCTYPE headers.
    let prepared = strip_svg_doctype(svg, &mut hazards)?;

    let doc = Document::parse_with_options(
        &prepared,
        ParsingOptions {
            allow_dtd: false,
            nodes_limit: MAX_SVG_NODES,
            ..ParsingOptions::default()
        },
    )
    .map_err(|e| FfError::damaged(format!("invalid SVG XML: {e}")))?;

    let root = doc.root_element();
    if !root.tag_name().name().eq_ignore_ascii_case("svg") {
        return Err(FfError::invalid("root element is not <svg>"));
    }

    // Track whether any kept attribute still uses the `xlink:` prefix.
    let mut uses_xlink = false;
    let mut inner = String::with_capacity(svg.len());
    render_svg_children(root, 1, false, &mut uses_xlink, &mut hazards, &mut inner)?;

    let mut out = String::with_capacity(inner.len() + 128);
    out.push_str("<svg xmlns=\"");
    out.push_str(SVG_NS);
    out.push('"');
    if uses_xlink {
        out.push_str(" xmlns:xlink=\"");
        out.push_str(XLINK_NS);
        out.push('"');
    }
    emit_clean_svg_attributes(root, &mut uses_xlink, &mut hazards, &mut out);
    // If root itself introduced an xlink attribute, splice the namespace declaration cleanly.
    if uses_xlink && !out.contains("xmlns:xlink=") {
        if let Some(pos) = out.find("xmlns=\"http://www.w3.org/2000/svg\"") {
            let insert_at = pos + "xmlns=\"http://www.w3.org/2000/svg\"".len();
            out.insert_str(insert_at, &format!(" xmlns:xlink=\"{XLINK_NS}\""));
        }
    }

    if inner.is_empty() {
        out.push_str("/>");
    } else {
        out.push('>');
        out.push_str(&inner);
        out.push_str("</svg>");
    }

    let bytes_after = out.len();
    let savings_percent = if bytes_before == 0 {
        0.0
    } else {
        ((bytes_before as f64 - bytes_after as f64) / bytes_before as f64 * 100.0) as f32
    };

    Ok(SvgOptimizeResult {
        svg: out,
        bytes_before,
        bytes_after,
        savings_percent,
        stripped_hazards: hazards,
    })
}

fn strip_svg_doctype(svg: &str, hazards: &mut Vec<String>) -> Result<String> {
    let lower = svg.to_ascii_lowercase();
    if lower.contains("<!entity") {
        return Err(FfError::invalid("SVG document contains disallowed DTD entities"));
    }
    let Some(start) = lower.find("<!doctype") else {
        return Ok(svg.to_owned());
    };
    let Some(rel_end) = svg[start..].find('>') else {
        return Err(FfError::damaged("unterminated DOCTYPE declaration"));
    };
    let end = start + rel_end + 1;
    hazards.push("stripped <!DOCTYPE> declaration".to_owned());
    let mut cleaned = String::with_capacity(svg.len() - (end - start));
    cleaned.push_str(&svg[..start]);
    cleaned.push_str(&svg[end..]);
    Ok(cleaned)
}

fn render_svg_children(
    parent: Node<'_, '_>,
    depth: usize,
    preserve_ws: bool,
    uses_xlink: &mut bool,
    hazards: &mut Vec<String>,
    out: &mut String,
) -> Result<()> {
    if depth > MAX_SVG_DEPTH {
        return Err(FfError::invalid("SVG nesting depth exceeds limit"));
    }

    for child in parent.children() {
        match child.node_type() {
            NodeType::Element => {
                let tag = child.tag_name().name();
                let tag_lower = tag.to_ascii_lowercase();

                if is_hazardous_svg_element(&tag_lower) {
                    hazards.push(format!("stripped <{tag_lower}> element"));
                    continue;
                }
                if is_editor_metadata_element(&tag_lower, child.tag_name().namespace()) {
                    continue;
                }
                // Animation elements targeting href or event attributes can smuggle active links.
                if matches!(tag_lower.as_str(), "set" | "animate") {
                    if let Some(target_attr) = child.attribute("attributeName") {
                        let attr_low = target_attr.trim().to_ascii_lowercase();
                        if attr_low == "href" || attr_low == "xlink:href" || attr_low.starts_with("on") {
                            hazards.push(format!("stripped <{tag_lower}> targeting {attr_low}"));
                            continue;
                        }
                    }
                }

                if tag_lower == "style" {
                    let raw_css: String = child.children().filter_map(|n| n.text()).collect::<Vec<_>>().join("");
                    let (clean_css, css_hazards) = sanitize_css(&raw_css, true);
                    hazards.extend(css_hazards);
                    let minified_css = minify_css_whitespace(&clean_css);
                    if !minified_css.is_empty() {
                        out.push_str("<style>");
                        out.push_str(&escape_xml_text(&minified_css));
                        out.push_str("</style>");
                    }
                    continue;
                }

                let child_preserve_ws = preserve_ws || matches!(tag_lower.as_str(), "text" | "tspan" | "pre");
                let mut child_buf = String::new();
                render_svg_children(child, depth + 1, child_preserve_ws, uses_xlink, hazards, &mut child_buf)?;

                out.push('<');
                out.push_str(tag);
                emit_clean_svg_attributes(child, uses_xlink, hazards, out);

                if child_buf.is_empty() {
                    out.push_str("/>");
                } else {
                    out.push('>');
                    out.push_str(&child_buf);
                    out.push_str("</");
                    out.push_str(tag);
                    out.push('>');
                }
            }
            NodeType::Text => {
                if let Some(text) = child.text() {
                    if preserve_ws {
                        out.push_str(&escape_xml_text(text));
                    } else {
                        let trimmed = text.trim();
                        if !trimmed.is_empty() {
                            out.push_str(&escape_xml_text(&collapse_whitespace(trimmed)));
                        }
                    }
                }
            }
            // Comments, PIs, and root markers are omitted during optimisation.
            NodeType::Comment | NodeType::PI | NodeType::Root => {}
        }
    }

    Ok(())
}

fn emit_clean_svg_attributes(node: Node<'_, '_>, uses_xlink: &mut bool, hazards: &mut Vec<String>, out: &mut String) {
    for attr in node.attributes() {
        let local = attr.name();
        let local_lower = local.to_ascii_lowercase();
        let ns = attr.namespace();

        if is_editor_namespace(ns) || is_editor_attribute(&local_lower) {
            continue;
        }
        if is_event_attribute(&local_lower) {
            hazards.push(format!("stripped attribute: {local_lower}"));
            continue;
        }

        let is_xlink = ns == Some(XLINK_NS);
        let display_name = if is_xlink {
            format!("xlink:{local}")
        } else if ns.is_some() && ns != Some(SVG_NS) && ns != Some("http://www.w3.org/XML/1998/namespace") {
            // Drop unknown third-party namespaced attributes.
            continue;
        } else if ns == Some("http://www.w3.org/XML/1998/namespace") {
            format!("xml:{local}")
        } else {
            local.to_owned()
        };

        let raw_val = attr.value();
        let val = if local_lower == "style" {
            let (clean, css_hazards) = sanitize_css(raw_val, true);
            hazards.extend(css_hazards);
            let minified = minify_css_whitespace(&clean);
            if minified.is_empty() {
                continue;
            }
            minified
        } else if is_url_attribute(&local_lower) {
            if let Some(reason) = unsafe_url_reason(raw_val, true) {
                hazards.push(format!("stripped {reason} in {display_name}"));
                continue;
            }
            raw_val.trim().to_owned()
        } else if is_paint_or_ref_attribute(&local_lower) && raw_val.to_ascii_lowercase().contains("url(") {
            let (clean, css_hazards) = sanitize_css(raw_val, true);
            hazards.extend(css_hazards);
            let trimmed = clean.trim().to_owned();
            if trimmed.is_empty() {
                continue;
            }
            trimmed
        } else {
            compact_svg_attr_value(&local_lower, raw_val)
        };

        if is_xlink {
            *uses_xlink = true;
        }
        out.push(' ');
        out.push_str(&display_name);
        out.push_str("=\"");
        out.push_str(&escape_xml_attr(&val));
        out.push('"');
    }
}

fn is_hazardous_svg_element(tag_lower: &str) -> bool {
    matches!(
        tag_lower,
        "script"
            | "foreignobject"
            | "iframe"
            | "object"
            | "embed"
            | "applet"
            | "audio"
            | "video"
            | "canvas"
            | "link"
            | "meta"
            | "base"
            | "form"
            | "input"
            | "button"
            | "textarea"
            | "select"
            | "handler"
            | "listener"
    )
}

fn is_editor_metadata_element(tag_lower: &str, ns: Option<&str>) -> bool {
    if matches!(tag_lower, "metadata" | "namedview") {
        return true;
    }
    is_editor_namespace(ns)
}

fn is_editor_namespace(ns: Option<&str>) -> bool {
    let Some(uri) = ns else {
        return false;
    };
    let lower = uri.to_ascii_lowercase();
    lower.contains("inkscape")
        || lower.contains("sodipodi")
        || lower.contains("ns.adobe.com")
        || lower.contains("w3.org/1999/02/22-rdf")
        || lower.contains("purl.org/dc/")
        || lower.contains("creativecommons.org/ns")
        || lower.contains("bohemiancoding.com/sketch")
        || lower.contains("serif.com")
}

fn is_editor_attribute(local_lower: &str) -> bool {
    matches!(
        local_lower,
        "data-name" | "docname" | "export-filename" | "export-xdpi" | "export-ydpi"
    )
}

fn is_event_attribute(name_lower: &str) -> bool {
    name_lower.len() >= 3 && name_lower.starts_with("on") && name_lower.as_bytes()[2].is_ascii_alphabetic()
}

fn is_url_attribute(name_lower: &str) -> bool {
    matches!(
        name_lower,
        "href"
            | "xlink:href"
            | "src"
            | "action"
            | "formaction"
            | "poster"
            | "background"
            | "dynsrc"
            | "lowsrc"
            | "data"
            | "cite"
            | "codebase"
    )
}

fn is_paint_or_ref_attribute(name_lower: &str) -> bool {
    matches!(
        name_lower,
        "fill"
            | "stroke"
            | "filter"
            | "clip-path"
            | "mask"
            | "marker-start"
            | "marker-mid"
            | "marker-end"
            | "background-image"
    )
}

fn compact_svg_attr_value(local_lower: &str, value: &str) -> String {
    if matches!(local_lower, "d" | "points" | "viewbox" | "transform" | "class") {
        collapse_whitespace(value.trim())
    } else {
        value.trim().to_owned()
    }
}

fn collapse_whitespace(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut prev_space = false;
    for c in s.chars() {
        if c.is_whitespace() {
            if !prev_space {
                out.push(' ');
                prev_space = true;
            }
        } else {
            out.push(c);
            prev_space = false;
        }
    }
    out
}

fn escape_xml_text(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for c in s.chars() {
        match c {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            other => out.push(other),
        }
    }
    out
}

fn escape_xml_attr(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for c in s.chars() {
        match c {
            '&' => out.push_str("&amp;"),
            '"' => out.push_str("&quot;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            other => out.push(other),
        }
    }
    out
}

// ---------------------------------------------------------------------------
// Shared URL & CSS hazard checks
// ---------------------------------------------------------------------------

/// Decodes common HTML entities and strips control/whitespace characters so
/// obfuscated schemes like `java&#x09;script:` cannot bypass scheme checks.
fn normalize_url_for_check(raw: &str) -> String {
    let decoded = decode_basic_html_entities(raw);
    decoded
        .chars()
        .filter(|c| !c.is_control() && !c.is_whitespace())
        .collect::<String>()
        .to_ascii_lowercase()
}

fn unsafe_url_reason(raw: &str, svg_mode: bool) -> Option<&'static str> {
    let norm = normalize_url_for_check(raw);
    if norm.is_empty() {
        return None;
    }
    if norm.starts_with("javascript:") {
        return Some("javascript: URL");
    }
    if norm.starts_with("vbscript:") {
        return Some("vbscript: URL");
    }
    if norm.starts_with("data:") {
        // Allow only safe static raster data URIs; reject HTML, SVG, JS, and unknown data URIs.
        let safe_raster = norm.starts_with("data:image/png;")
            || norm.starts_with("data:image/jpeg;")
            || norm.starts_with("data:image/jpg;")
            || norm.starts_with("data:image/gif;")
            || norm.starts_with("data:image/webp;");
        if !safe_raster {
            return Some("unsafe data: URL");
        }
        return None;
    }
    if norm.starts_with("http://")
        || norm.starts_with("https://")
        || norm.starts_with("//")
        || norm.starts_with("ftp://")
        || norm.starts_with("ws://")
        || norm.starts_with("wss://")
        || norm.starts_with("file://")
    {
        return Some("remote URL");
    }
    if svg_mode && norm.contains(':') && !norm.starts_with('#') {
        return Some("external scheme URL");
    }
    None
}

fn sanitize_css(css: &str, svg_mode: bool) -> (String, Vec<String>) {
    let mut hazards = Vec::new();
    let mut work = strip_css_comments(css);

    // Strip `@import ...;` rules completely.
    loop {
        let low = work.to_ascii_lowercase();
        let Some(pos) = low.find("@import") else {
            break;
        };
        let end = work[pos..].find(';').map(|rel| pos + rel + 1).unwrap_or(work.len());
        work.replace_range(pos..end, "");
        hazards.push("stripped @import CSS rule".to_owned());
    }

    // Strip legacy `expression(...)`, `behavior:...`, `-moz-binding:...`.
    for banned in ["expression(", "javascript:", "vbscript:", "behavior:", "-moz-binding:"] {
        loop {
            let low = work.to_ascii_lowercase();
            let Some(pos) = low.find(banned) else {
                break;
            };
            let end = work[pos..].find([';', '}']).map(|rel| pos + rel).unwrap_or(work.len());
            work.replace_range(pos..end, "");
            hazards.push(format!("stripped dangerous CSS construct: {banned}"));
        }
    }

    // Inspect every `url(...)` call and keep only local `#fragment` or safe raster data URIs.
    let mut out = String::with_capacity(work.len());
    let mut cursor = 0usize;
    while cursor < work.len() {
        let rest_low = work[cursor..].to_ascii_lowercase();
        let Some(rel) = rest_low.find("url(") else {
            out.push_str(&work[cursor..]);
            break;
        };
        let start = cursor + rel;
        out.push_str(&work[cursor..start]);

        let arg_start = start + 4;
        let Some(rel_close) = work[arg_start..].find(')') else {
            hazards.push("stripped unterminated CSS url()".to_owned());
            break;
        };
        let close = arg_start + rel_close;
        let raw_arg = work[arg_start..close].trim().trim_matches(['"', '\'']).trim();

        let safe_local = raw_arg.starts_with('#')
            && raw_arg.len() > 1
            && raw_arg[1..]
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | ':'));
        let safe_url =
            safe_local || (!svg_mode && unsafe_url_reason(raw_arg, false).is_none() && raw_arg.starts_with("data:"));

        if safe_url {
            out.push_str(&work[start..=close]);
        } else {
            let reason = unsafe_url_reason(raw_arg, svg_mode).unwrap_or("external CSS url()");
            hazards.push(format!("stripped {reason} in CSS url()"));
            out.push_str("none");
        }
        cursor = close + 1;
    }

    (out, hazards)
}

fn strip_css_comments(css: &str) -> String {
    let mut out = String::with_capacity(css.len());
    let mut rest = css;
    while let Some(start) = rest.find("/*") {
        out.push_str(&rest[..start]);
        if let Some(end) = rest[start + 2..].find("*/") {
            rest = &rest[start + 2 + end + 2..];
        } else {
            rest = "";
            break;
        }
    }
    out.push_str(rest);
    out
}

fn minify_css_whitespace(css: &str) -> String {
    collapse_whitespace(css.trim())
}

// ---------------------------------------------------------------------------
// WCAG 2.1 Colour Contrast
// ---------------------------------------------------------------------------

/// WCAG 2.1 contrast ratio and conformance flags for normal and large text.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ContrastResult {
    pub ratio: f64,
    pub aa_normal: bool,
    pub aa_large: bool,
    pub aaa_normal: bool,
    pub aaa_large: bool,
}

/// Computes exact WCAG 2.1 contrast ratio between foreground and background hex colours.
/// Accepts `#RGB`, `#RRGGBB`, `#RGBA`, and `#RRGGBBAA` (with or without leading `#`).
pub fn wcag_contrast(fg_hex: &str, bg_hex: &str) -> Result<ContrastResult> {
    let (fr, fg, fb, fa) = parse_hex_rgba(fg_hex)?;
    let (br, bg, bb, _ba) = parse_hex_rgba(bg_hex)?;

    // Composite semi-transparent foreground over the background before computing luminance.
    let alpha = f64::from(fa) / 255.0;
    let comp_r = f64::from(fr) * alpha + f64::from(br) * (1.0 - alpha);
    let comp_g = f64::from(fg) * alpha + f64::from(bg) * (1.0 - alpha);
    let comp_b = f64::from(fb) * alpha + f64::from(bb) * (1.0 - alpha);

    let l_fg = relative_luminance(comp_r, comp_g, comp_b);
    let l_bg = relative_luminance(f64::from(br), f64::from(bg), f64::from(bb));

    let lighter = l_fg.max(l_bg);
    let darker = l_fg.min(l_bg);
    let ratio = (lighter + 0.05) / (darker + 0.05);

    Ok(ContrastResult {
        ratio,
        aa_normal: ratio >= 4.5,
        aa_large: ratio >= 3.0,
        aaa_normal: ratio >= 7.0,
        aaa_large: ratio >= 4.5,
    })
}

fn parse_hex_rgba(input: &str) -> Result<(u8, u8, u8, u8)> {
    let hex = input.trim().strip_prefix('#').unwrap_or(input.trim());
    let parse_pair = |slice: &str| -> Result<u8> {
        u8::from_str_radix(slice, 16).map_err(|_| FfError::invalid("invalid hexadecimal colour"))
    };
    let expand_nibble = |slice: &str| -> Result<u8> {
        let v = u8::from_str_radix(slice, 16).map_err(|_| FfError::invalid("invalid hexadecimal colour"))?;
        Ok(v * 17)
    };

    if !hex.is_ascii() {
        return Err(FfError::invalid("invalid hexadecimal colour"));
    }

    match hex.len() {
        3 => Ok((
            expand_nibble(&hex[0..1])?,
            expand_nibble(&hex[1..2])?,
            expand_nibble(&hex[2..3])?,
            255,
        )),
        4 => Ok((
            expand_nibble(&hex[0..1])?,
            expand_nibble(&hex[1..2])?,
            expand_nibble(&hex[2..3])?,
            expand_nibble(&hex[3..4])?,
        )),
        6 => Ok((
            parse_pair(&hex[0..2])?,
            parse_pair(&hex[2..4])?,
            parse_pair(&hex[4..6])?,
            255,
        )),
        8 => Ok((
            parse_pair(&hex[0..2])?,
            parse_pair(&hex[2..4])?,
            parse_pair(&hex[4..6])?,
            parse_pair(&hex[6..8])?,
        )),
        _ => Err(FfError::invalid("hex colour must have 3, 4, 6, or 8 digits")),
    }
}

fn relative_luminance(r: f64, g: f64, b: f64) -> f64 {
    0.2126 * linearize_srgb(r / 255.0) + 0.7152 * linearize_srgb(g / 255.0) + 0.0722 * linearize_srgb(b / 255.0)
}

fn linearize_srgb(channel: f64) -> f64 {
    let c = channel.clamp(0.0, 1.0);
    if c <= 0.04045 {
        c / 12.92
    } else {
        ((c + 0.055) / 1.055).powf(2.4)
    }
}

// ---------------------------------------------------------------------------
// CSS Gradient Builder & Unit Converter
// ---------------------------------------------------------------------------

/// Builds a validated CSS gradient declaration string (`linear`, `radial`, `conic`,
/// and their `repeating-*` variants). Rejects unsafe characters or out-of-range stops.
pub fn build_css_gradient(kind: &str, angle_deg: f32, stops: &[(String, f32)]) -> Result<String> {
    if !angle_deg.is_finite() {
        return Err(FfError::invalid("gradient angle must be finite"));
    }
    if stops.len() < 2 {
        return Err(FfError::invalid("a gradient requires at least two colour stops"));
    }
    if stops.len() > 64 {
        return Err(FfError::invalid("a gradient supports at most 64 colour stops"));
    }

    let mut formatted_stops = Vec::with_capacity(stops.len());
    for (color, pos) in stops {
        let trimmed = color.trim();
        if !is_safe_css_color(trimmed) {
            return Err(FfError::invalid("invalid or unsafe CSS colour value"));
        }
        if !pos.is_finite() || !(0.0..=100.0).contains(pos) {
            return Err(FfError::invalid("gradient stop position must be between 0 and 100"));
        }
        formatted_stops.push(format!("{trimmed} {}%", format_f32(*pos)));
    }
    let stops_joined = formatted_stops.join(", ");
    let angle = format_f32(angle_deg);

    let out = match kind.trim().to_ascii_lowercase().as_str() {
        "linear" => format!("linear-gradient({angle}deg, {stops_joined})"),
        "repeating-linear" => format!("repeating-linear-gradient({angle}deg, {stops_joined})"),
        "radial" => format!("radial-gradient(circle, {stops_joined})"),
        "repeating-radial" => format!("repeating-radial-gradient(circle, {stops_joined})"),
        "conic" => format!("conic-gradient(from {angle}deg, {stops_joined})"),
        "repeating-conic" => format!("repeating-conic-gradient(from {angle}deg, {stops_joined})"),
        _ => return Err(FfError::invalid("unsupported gradient kind")),
    };

    Ok(out)
}

fn is_safe_css_color(color: &str) -> bool {
    if color.is_empty() || color.len() > 64 {
        return false;
    }
    let lower = color.to_ascii_lowercase();
    if lower.contains("url(") || lower.contains("expression(") || lower.contains("javascript:") {
        return false;
    }
    color
        .chars()
        .all(|c| c.is_ascii_alphanumeric() || matches!(c, '#' | '(' | ')' | ',' | '.' | '%' | '/' | ' ' | '-' | '+'))
}

fn format_f32(v: f32) -> String {
    let rounded = (f64::from(v) * 100.0).round() / 100.0;
    if (rounded.fract()).abs() < 1e-6 {
        format!("{}", rounded as i64)
    } else {
        let s = format!("{rounded:.2}");
        s.trim_end_matches('0').trim_end_matches('.').to_owned()
    }
}

/// Viewport, font, and DPI context used for CSS unit conversions.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct CssContext {
    pub root_font_px: f64,
    pub parent_font_px: f64,
    pub viewport_width_px: f64,
    pub viewport_height_px: f64,
    pub dpi: f64,
}

impl Default for CssContext {
    fn default() -> Self {
        Self {
            root_font_px: 16.0,
            parent_font_px: 16.0,
            viewport_width_px: 1440.0,
            viewport_height_px: 900.0,
            dpi: 96.0,
        }
    }
}

/// Converts a length between `px`, `rem`, `em`, `vw`, `vh`, `pt`, `mm`, `cm`, and `in`.
pub fn convert_css_unit(value: f64, from: &str, to: &str, ctx: &CssContext) -> Result<f64> {
    if !value.is_finite() {
        return Err(FfError::invalid("CSS length value must be finite"));
    }
    let from_u = normalize_css_unit(from)?;
    let to_u = normalize_css_unit(to)?;
    validate_css_context_for(from_u, ctx)?;
    validate_css_context_for(to_u, ctx)?;

    if from_u == to_u {
        return Ok(value);
    }

    let px = match from_u {
        "px" => value,
        "rem" => value * ctx.root_font_px,
        "em" => value * ctx.parent_font_px,
        "vw" => value * ctx.viewport_width_px / 100.0,
        "vh" => value * ctx.viewport_height_px / 100.0,
        "in" => value * ctx.dpi,
        "pt" => value * ctx.dpi / 72.0,
        "cm" => value * ctx.dpi / 2.54,
        "mm" => value * ctx.dpi / 25.4,
        _ => return Err(FfError::invalid("unsupported CSS unit")),
    };

    let result = match to_u {
        "px" => px,
        "rem" => px / ctx.root_font_px,
        "em" => px / ctx.parent_font_px,
        "vw" => px * 100.0 / ctx.viewport_width_px,
        "vh" => px * 100.0 / ctx.viewport_height_px,
        "in" => px / ctx.dpi,
        "pt" => px * 72.0 / ctx.dpi,
        "cm" => px * 2.54 / ctx.dpi,
        "mm" => px * 25.4 / ctx.dpi,
        _ => return Err(FfError::invalid("unsupported CSS unit")),
    };

    Ok(result)
}

fn normalize_css_unit(unit: &str) -> Result<&'static str> {
    match unit.trim().to_ascii_lowercase().as_str() {
        "px" => Ok("px"),
        "rem" => Ok("rem"),
        "em" => Ok("em"),
        "vw" => Ok("vw"),
        "vh" => Ok("vh"),
        "pt" => Ok("pt"),
        "mm" => Ok("mm"),
        "cm" => Ok("cm"),
        "in" => Ok("in"),
        _ => Err(FfError::invalid("unsupported CSS unit")),
    }
}

fn validate_css_context_for(unit: &str, ctx: &CssContext) -> Result<()> {
    let valid = |v: f64| v.is_finite() && v > 0.0;
    let ok = match unit {
        "rem" => valid(ctx.root_font_px),
        "em" => valid(ctx.parent_font_px),
        "vw" => valid(ctx.viewport_width_px),
        "vh" => valid(ctx.viewport_height_px),
        "pt" | "mm" | "cm" | "in" => valid(ctx.dpi),
        _ => true,
    };
    if ok {
        Ok(())
    } else {
        Err(FfError::invalid(
            "CSS conversion context value must be positive and finite",
        ))
    }
}

// ---------------------------------------------------------------------------
// Inert HTML sanitizer
// ---------------------------------------------------------------------------

/// Strips active content and remote resources from HTML so it can be previewed inertly.
/// Returns `(inert_html, stripped_items)`.
pub fn sanitize_inert_html(html: &str) -> (String, Vec<String>) {
    let input = if html.len() > MAX_HTML_BYTES {
        truncate_utf8(html, MAX_HTML_BYTES)
    } else {
        html
    };

    let mut out = String::with_capacity(input.len());
    let mut stripped = Vec::new();
    let bytes = input.as_bytes();
    let len = bytes.len();
    let mut i = 0usize;

    while i < len {
        if bytes[i] != b'<' {
            let next_lt = input[i..].find('<').map(|rel| i + rel).unwrap_or(len);
            out.push_str(&input[i..next_lt]);
            i = next_lt;
            continue;
        }

        // Strip HTML comments (including conditional comments).
        if input[i..].starts_with("<!--") {
            let end = input[i + 4..].find("-->").map(|rel| i + 4 + rel + 3).unwrap_or(len);
            i = end;
            continue;
        }

        // Skip DOCTYPE or processing instructions safely.
        if input[i..].starts_with("<!") || input[i..].starts_with("<?") {
            let end = find_tag_end(input, i + 2).map(|pos| pos + 1).unwrap_or(len);
            i = end;
            continue;
        }

        let Some(tag_end) = find_tag_end(input, i + 1) else {
            // Unterminated `<`: escape literally so it cannot form an active tag.
            out.push_str("&lt;");
            i += 1;
            continue;
        };

        let raw_inner = &input[i + 1..tag_end];
        let trimmed = raw_inner.trim();
        let is_closing = trimmed.starts_with('/');
        let after_slash = if is_closing { trimmed[1..].trim_start() } else { trimmed };

        let name_end = after_slash
            .find(|c: char| c.is_whitespace() || c == '/' || c == '>')
            .unwrap_or(after_slash.len());
        let tag_name = &after_slash[..name_end];

        if tag_name.is_empty() || !tag_name.as_bytes()[0].is_ascii_alphabetic() {
            out.push_str("&lt;");
            i += 1;
            continue;
        }

        let tag_lower = tag_name.to_ascii_lowercase();
        let rest_attrs = &after_slash[name_end..];
        let self_closing = !is_closing && trimmed.ends_with('/');

        // Drop dangerous elements together with their inner content.
        if is_dropped_html_block_element(&tag_lower) {
            if !is_closing {
                stripped.push(format!("stripped <{tag_lower}> element"));
                if !self_closing {
                    i = skip_until_closing_tag(input, tag_end + 1, &tag_lower);
                } else {
                    i = tag_end + 1;
                }
            } else {
                i = tag_end + 1;
            }
            continue;
        }

        // Drop `<link>` and `<base>` completely.
        if matches!(tag_lower.as_str(), "link" | "base") {
            if !is_closing {
                stripped.push(format!("stripped <{tag_lower}> element"));
            }
            i = tag_end + 1;
            continue;
        }

        // Sanitize `<style>` block body so remote `@import` / `url(...)` cannot load.
        if tag_lower == "style" {
            if !is_closing {
                let close_start = find_closing_tag_start(input, tag_end + 1, "style").unwrap_or(len);
                let css_body = &input[tag_end + 1..close_start];
                let (clean_css, css_hazards) = sanitize_css(css_body, false);
                stripped.extend(css_hazards);
                if !clean_css.trim().is_empty() {
                    out.push_str("<style>");
                    out.push_str(&clean_css);
                    out.push_str("</style>");
                }
                i = if close_start < len {
                    find_tag_end(input, close_start + 2).map(|p| p + 1).unwrap_or(len)
                } else {
                    len
                };
            } else {
                i = tag_end + 1;
            }
            continue;
        }

        if is_closing {
            out.push_str("</");
            out.push_str(&tag_lower);
            out.push('>');
            i = tag_end + 1;
            continue;
        }

        let attrs_slice = rest_attrs.strip_suffix('/').unwrap_or(rest_attrs);
        let parsed_attrs = parse_html_attributes(attrs_slice);

        // Drop `<meta http-equiv=...>` completely (prevents meta refresh / CSP / redirect).
        if tag_lower == "meta" && parsed_attrs.iter().any(|(k, _)| k.eq_ignore_ascii_case("http-equiv")) {
            stripped.push("stripped <meta http-equiv> element".to_owned());
            i = tag_end + 1;
            continue;
        }

        out.push('<');
        out.push_str(&tag_lower);

        let mut seen_attrs = BTreeSet::new();
        for (raw_name, raw_val) in parsed_attrs {
            let attr_lower = raw_name.to_ascii_lowercase();
            if !seen_attrs.insert(attr_lower.clone()) {
                continue;
            }
            if is_event_attribute(&attr_lower) || matches!(attr_lower.as_str(), "srcdoc" | "formaction") {
                stripped.push(format!("stripped attribute: {attr_lower}"));
                continue;
            }

            if attr_lower == "ping"
                && raw_val
                    .as_deref()
                    .is_some_and(|v| v.split_whitespace().any(|url| unsafe_url_reason(url, false).is_some()))
            {
                stripped.push("stripped remote reference in ping".to_owned());
                continue;
            }

            if attr_lower == "srcset" {
                if let Some(val) = raw_val {
                    if let Some(reason) = unsafe_srcset_reason(&val) {
                        stripped.push(format!("stripped {reason} in srcset"));
                        continue;
                    }
                    out.push_str(" srcset=\"");
                    out.push_str(&escape_xml_attr(&val));
                    out.push('"');
                }
                continue;
            }

            if is_url_attribute(&attr_lower) {
                if let Some(val) = raw_val {
                    if let Some(reason) = unsafe_url_reason(&val, false) {
                        stripped.push(format!("stripped {reason} in {attr_lower}"));
                        continue;
                    }
                    out.push(' ');
                    out.push_str(&attr_lower);
                    out.push_str("=\"");
                    out.push_str(&escape_xml_attr(&val));
                    out.push('"');
                }
                continue;
            }

            if attr_lower == "style" {
                if let Some(val) = raw_val {
                    let (clean, css_hazards) = sanitize_css(&val, false);
                    stripped.extend(css_hazards);
                    if !clean.trim().is_empty() {
                        out.push_str(" style=\"");
                        out.push_str(&escape_xml_attr(clean.trim()));
                        out.push('"');
                    }
                }
                continue;
            }

            out.push(' ');
            out.push_str(&attr_lower);
            if let Some(val) = raw_val {
                out.push_str("=\"");
                out.push_str(&escape_xml_attr(&val));
                out.push('"');
            }
        }

        if self_closing {
            out.push_str(" />");
        } else {
            out.push('>');
        }
        i = tag_end + 1;
    }

    (out, stripped)
}

fn is_dropped_html_block_element(tag_lower: &str) -> bool {
    matches!(
        tag_lower,
        "script" | "iframe" | "object" | "embed" | "applet" | "foreignobject" | "frameset" | "frame"
    )
}

fn find_tag_end(s: &str, start: usize) -> Option<usize> {
    let bytes = s.as_bytes();
    let mut quote: Option<u8> = None;
    let mut i = start;
    while i < bytes.len() {
        let b = bytes[i];
        match quote {
            Some(q) if b == q => quote = None,
            Some(_) => {}
            None if b == b'"' || b == b'\'' => quote = Some(b),
            None if b == b'>' => return Some(i),
            None => {}
        }
        i += 1;
    }
    None
}

fn find_closing_tag_start(s: &str, from: usize, tag_lower: &str) -> Option<usize> {
    let rest_low = s[from..].to_ascii_lowercase();
    let needle = format!("</{tag_lower}");
    let mut search_from = 0usize;
    while let Some(rel) = rest_low[search_from..].find(&needle) {
        let pos = search_from + rel;
        let after = pos + needle.len();
        let boundary = rest_low
            .as_bytes()
            .get(after)
            .is_none_or(|b| b.is_ascii_whitespace() || *b == b'>' || *b == b'/');
        if boundary {
            return Some(from + pos);
        }
        search_from = after;
    }
    None
}

fn skip_until_closing_tag(s: &str, from: usize, tag_lower: &str) -> usize {
    let Some(close_start) = find_closing_tag_start(s, from, tag_lower) else {
        return s.len();
    };
    find_tag_end(s, close_start + 2).map(|pos| pos + 1).unwrap_or(s.len())
}

fn parse_html_attributes(input: &str) -> Vec<(String, Option<String>)> {
    let mut attrs = Vec::new();
    let bytes = input.as_bytes();
    let len = bytes.len();
    let mut i = 0usize;

    while i < len {
        while i < len && (bytes[i].is_ascii_whitespace() || bytes[i] == b'/') {
            i += 1;
        }
        if i >= len {
            break;
        }
        let name_start = i;
        while i < len && !bytes[i].is_ascii_whitespace() && !matches!(bytes[i], b'=' | b'/' | b'>') {
            i += 1;
        }
        let name = &input[name_start..i];
        if name.is_empty() {
            i += 1;
            continue;
        }

        while i < len && bytes[i].is_ascii_whitespace() {
            i += 1;
        }
        if i < len && bytes[i] == b'=' {
            i += 1;
            while i < len && bytes[i].is_ascii_whitespace() {
                i += 1;
            }
            if i < len && (bytes[i] == b'"' || bytes[i] == b'\'') {
                let q = bytes[i];
                i += 1;
                let val_start = i;
                while i < len && bytes[i] != q {
                    i += 1;
                }
                let val = input[val_start..i].to_owned();
                if i < len {
                    i += 1;
                }
                attrs.push((name.to_owned(), Some(val)));
            } else {
                let val_start = i;
                while i < len && !bytes[i].is_ascii_whitespace() && bytes[i] != b'>' {
                    // Handle a slash used as the separator before a handler, without splitting URL paths.
                    if bytes[i] == b'/' && input[i + 1..].get(..2).is_some_and(|s| s.eq_ignore_ascii_case("on")) {
                        let after = &input[i + 1..];
                        let end = after.bytes().take_while(u8::is_ascii_alphabetic).count();
                        if end > 2 && after[end..].trim_start().starts_with('=') {
                            break;
                        }
                    }
                    i += 1;
                }
                attrs.push((name.to_owned(), Some(input[val_start..i].to_owned())));
            }
        } else {
            attrs.push((name.to_owned(), None));
        }
    }

    attrs
}

fn unsafe_srcset_reason(srcset: &str) -> Option<&'static str> {
    for candidate in srcset.split(',') {
        let url_part = candidate.split_whitespace().next().unwrap_or("");
        if let Some(reason) = unsafe_url_reason(url_part, false) {
            return Some(reason);
        }
    }
    None
}

fn decode_basic_html_entities(s: &str) -> String {
    if !s.contains('&') {
        return s.to_owned();
    }
    let mut out = String::with_capacity(s.len());
    let mut i = 0usize;
    let bytes = s.as_bytes();
    while i < bytes.len() {
        if bytes[i] == b'&' {
            if let Some(rel_semi) = bytes[i + 1..].iter().take(13).position(|&b| b == b';') {
                let entity = &s[i + 1..i + 1 + rel_semi];
                if let Some(ch) = decode_entity(entity) {
                    out.push(ch);
                    i += rel_semi + 2;
                    continue;
                }
            }
        }
        if let Some(ch) = s[i..].chars().next() {
            out.push(ch);
            i += ch.len_utf8();
        } else {
            break;
        }
    }
    out
}

fn decode_entity(entity: &str) -> Option<char> {
    if let Some(hex) = entity.strip_prefix("#x").or_else(|| entity.strip_prefix("#X")) {
        return u32::from_str_radix(hex, 16).ok().and_then(char::from_u32);
    }
    if let Some(dec) = entity.strip_prefix('#') {
        return dec.parse::<u32>().ok().and_then(char::from_u32);
    }
    match entity.to_ascii_lowercase().as_str() {
        "colon" => Some(':'),
        "tab" => Some('\t'),
        "newline" => Some('\n'),
        "amp" => Some('&'),
        "lt" => Some('<'),
        "gt" => Some('>'),
        "quot" => Some('"'),
        "apos" => Some('\''),
        _ => None,
    }
}

fn truncate_utf8(s: &str, max_bytes: usize) -> &str {
    if s.len() <= max_bytes {
        return s;
    }
    let mut end = max_bytes;
    while end > 0 && !s.is_char_boundary(end) {
        end -= 1;
    }
    &s[..end]
}

// ---------------------------------------------------------------------------
// Built-in Markdown snippets
// ---------------------------------------------------------------------------

/// A reusable Markdown snippet provided offline.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct MarkdownSnippet {
    pub id: String,
    pub title: String,
    pub category: String,
    pub description: String,
    pub body: String,
}

/// Returns built-in Markdown snippets for tables, callouts, checklists, code fences, and front matter.
pub fn builtin_markdown_snippets() -> Vec<MarkdownSnippet> {
    vec![
        MarkdownSnippet {
            id: "table-basic".to_owned(),
            title: "Basic table".to_owned(),
            category: "Tables".to_owned(),
            description: "Three-column Markdown table with header separator.".to_owned(),
            body: "| Column A | Column B | Column C |\n| --- | --- | --- |\n| Value 1 | Value 2 | Value 3 |\n| Value 4 | Value 5 | Value 6 |\n".to_owned(),
        },
        MarkdownSnippet {
            id: "table-aligned".to_owned(),
            title: "Aligned comparison table".to_owned(),
            category: "Tables".to_owned(),
            description: "Left, centre, and right aligned columns for numeric summaries.".to_owned(),
            body: "| Item | Status | Amount |\n| :--- | :---: | ---: |\n| First item | Ready | 120.00 |\n| Second item | Pending | 45.50 |\n".to_owned(),
        },
        MarkdownSnippet {
            id: "callout-note".to_owned(),
            title: "Note callout".to_owned(),
            category: "Callouts".to_owned(),
            description: "GitHub-flavoured note block for supporting context.".to_owned(),
            body: "> [!NOTE]\n> Add helpful background information here.\n".to_owned(),
        },
        MarkdownSnippet {
            id: "callout-warning".to_owned(),
            title: "Warning callout".to_owned(),
            category: "Callouts".to_owned(),
            description: "GitHub-flavoured warning block for risky or breaking steps.".to_owned(),
            body: "> [!WARNING]\n> Explain what could go wrong and how to avoid it.\n".to_owned(),
        },
        MarkdownSnippet {
            id: "callout-tip".to_owned(),
            title: "Tip callout".to_owned(),
            category: "Callouts".to_owned(),
            description: "GitHub-flavoured tip block for shortcuts or best practices.".to_owned(),
            body: "> [!TIP]\n> Share a practical shortcut or recommendation.\n".to_owned(),
        },
        MarkdownSnippet {
            id: "checklist-tasks".to_owned(),
            title: "Task checklist".to_owned(),
            category: "Checklists".to_owned(),
            description: "Interactive task list with completed and pending items.".to_owned(),
            body: "- [x] Completed step\n- [ ] Next step to finish\n- [ ] Final review\n".to_owned(),
        },
        MarkdownSnippet {
            id: "code-fence".to_owned(),
            title: "Fenced code block".to_owned(),
            category: "Code".to_owned(),
            description: "Syntax-highlighted fenced code block.".to_owned(),
            body: "```rust\nfn main() {\n    println!(\"Hello, world!\");\n}\n```\n".to_owned(),
        },
        MarkdownSnippet {
            id: "code-diff".to_owned(),
            title: "Diff code block".to_owned(),
            category: "Code".to_owned(),
            description: "Unified diff block showing removed and added lines.".to_owned(),
            body: "```diff\n- old_value = false\n+ new_value = true\n```\n".to_owned(),
        },
        MarkdownSnippet {
            id: "front-matter-yaml".to_owned(),
            title: "YAML front matter".to_owned(),
            category: "Front matter".to_owned(),
            description: "Document metadata header in YAML format.".to_owned(),
            body: "---\ntitle: Document Title\ndate: 2026-01-01\ntags:\n  - notes\n  - draft\n---\n".to_owned(),
        },
    ]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn svg_sanitizer_strips_scripts_events_remote_refs_and_reduces_size() {
        let dirty = r##"<!-- editor comment -->
<svg xmlns="http://www.w3.org/2000/svg"
     xmlns:xlink="http://www.w3.org/1999/xlink"
     xmlns:inkscape="http://www.inkscape.org/namespaces/inkscape"
     width="100" height="100" onload="alert(1)" inkscape:version="1.3">
  <metadata>Editor RDF metadata block</metadata>
  <script>alert(1)</script>
  <foreignObject width="50" height="50"><iframe src="https://evil.example"></iframe></foreignObject>
  <image xlink:href="https://evil.example/x.png" width="50" height="50" onclick="steal()" />
  <rect x="10" y="10" width="80" height="80" fill="#336699" />
</svg>"##;

        let res = sanitize_and_optimize_svg(dirty).unwrap();
        assert!(res.bytes_after < res.bytes_before);
        assert!(res.savings_percent > 0.0);
        for bad in [
            "<script",
            "alert(1)",
            "onload",
            "onclick",
            "evil.example",
            "foreignObject",
            "metadata",
            "inkscape",
            "editor comment",
        ] {
            assert!(!res.svg.contains(bad), "dirty content remained ({bad}): {}", res.svg);
        }
        assert!(res.svg.contains("<rect"));
        assert!(res.svg.contains("fill=\"#336699\""));
        assert!(!res.stripped_hazards.is_empty());

        // Safe local fragment reference via xlink:href is preserved while javascript: href is stripped.
        let with_local_ref = concat!(
            r#"<svg xmlns="http://www.w3.org/2000/svg" xmlns:xlink="http://www.w3.org/1999/xlink">"#,
            r##"<defs><circle id="dot" r="5"/></defs>"##,
            r##"<use xlink:href="#dot"/>"##,
            r#"<a href="javascript:alert(1)"><rect width="10" height="10"/></a></svg>"#
        );
        let local_res = sanitize_and_optimize_svg(with_local_ref).unwrap();
        assert!(local_res.svg.contains(r##"xlink:href="#dot""##));
        assert!(local_res.svg.contains("xmlns:xlink="));
        assert!(!local_res.svg.contains("javascript:"));

        // Internal DTD entities are rejected outright.
        let xxe = r#"<!DOCTYPE svg [<!ENTITY x "boom">]><svg xmlns="http://www.w3.org/2000/svg">&x;</svg>"#;
        assert!(sanitize_and_optimize_svg(xxe).is_err());
    }

    #[test]
    fn wcag_contrast_matches_exact_specification() {
        let max = wcag_contrast("#000000", "#ffffff").unwrap();
        assert!((max.ratio - 21.0).abs() < 1e-6);
        assert!(max.aa_normal && max.aa_large && max.aaa_normal && max.aaa_large);

        let mid = wcag_contrast("#777777", "#ffffff").unwrap();
        assert!(mid.ratio > 4.4 && mid.ratio < 4.5);
        assert!(!mid.aa_normal);
        assert!(mid.aa_large);
        assert!(!mid.aaa_normal);
        assert!(!mid.aaa_large);

        // Shorthand 3-digit hex works identically.
        let short = wcag_contrast("000", "fff").unwrap();
        assert!((short.ratio - 21.0).abs() < 1e-6);
        assert!(wcag_contrast("#zzzzzz", "#ffffff").is_err());
    }

    #[test]
    fn css_gradient_and_unit_conversions_match_context() {
        let grad = build_css_gradient("linear", 135.0, &[("#112233".into(), 0.0), ("#445566".into(), 100.0)]).unwrap();
        assert_eq!(grad, "linear-gradient(135deg, #112233 0%, #445566 100%)");
        assert!(build_css_gradient(
            "linear",
            90.0,
            &[("url(https://evil.example)".into(), 0.0), ("#fff".into(), 100.0)]
        )
        .is_err());

        let ctx = CssContext {
            root_font_px: 16.0,
            parent_font_px: 20.0,
            viewport_width_px: 1200.0,
            viewport_height_px: 800.0,
            dpi: 96.0,
        };
        assert!((convert_css_unit(2.0, "rem", "px", &ctx).unwrap() - 32.0).abs() < 1e-9);
        assert!((convert_css_unit(1.5, "em", "px", &ctx).unwrap() - 30.0).abs() < 1e-9);
        assert!((convert_css_unit(50.0, "vw", "px", &ctx).unwrap() - 600.0).abs() < 1e-9);
        assert!((convert_css_unit(25.0, "vh", "px", &ctx).unwrap() - 200.0).abs() < 1e-9);
        assert!((convert_css_unit(1.0, "in", "pt", &ctx).unwrap() - 72.0).abs() < 1e-9);
        assert!((convert_css_unit(1.0, "in", "mm", &ctx).unwrap() - 25.4).abs() < 1e-9);
        assert!((convert_css_unit(2.54, "cm", "px", &ctx).unwrap() - 96.0).abs() < 1e-9);
        assert!(convert_css_unit(10.0, "bogus", "px", &ctx).is_err());
    }

    #[test]
    fn slash_handlers_encoded_schemes_and_later_url_candidates_are_removed() {
        for tag in [
            "<img/src=x/onerror=alert(1)>",
            "<svg/onload=alert(1)>",
            "<a href='&#106;avascript:alert(1)'>text</a>",
            "<body background='https://remote.invalid/tracker'>",
            "<img srcset='local.png 1x, https://remote.invalid/tracker 2x'>",
            "<a ping='/here https://remote.invalid/beacon'>label</a>",
            "<img src='file:///MARKER'>",
            "<a href='wss://remote.invalid/connect'>socket</a>",
        ] {
            let (clean, removed) = sanitize_inert_html(&format!("{tag}<a href='#here'>stay</a>"));
            assert!(!removed.is_empty(), "{tag}");
            for marker in ["remote.invalid", "alert", "MARKER", "onerror", "onload"] {
                assert!(!clean.contains(marker), "{clean}");
            }
            assert!(clean.contains("<a href=\"#here\">stay</a>"), "{clean}");
        }
    }

    #[test]
    fn inert_html_strips_scripts_events_and_remote_resources() {
        let dirty = concat!(
            "<meta http-equiv=\"refresh\" content=\"0;url=https://evil.example\">",
            "<link rel=\"stylesheet\" href=\"https://evil.example/a.css\">",
            "<script>alert('xss')</script>",
            "<iframe src=\"https://evil.example/frame\">fallback</iframe>",
            "<a href=\"java&#x09;script:alert(1)\" onclick=\"evil()\">Click</a>",
            "<img src=\"https://evil.example/tracker.png\" alt=\"Tracker\">",
            "<img src=\"//evil.example/proto-rel.png\" alt=\"Rel\">",
            "<style>@import url('https://evil.example/b.css'); p { color: red; background: url(https://evil.example/bg.png); }</style>",
            "<p>Safe <strong>text</strong></p>"
        );

        let (clean, stripped) = sanitize_inert_html(dirty);
        for bad in [
            "<script",
            "alert",
            "<iframe",
            "<link",
            "http-equiv",
            "onclick",
            "javascript:",
            "evil.example",
            "@import",
        ] {
            assert!(!clean.contains(bad), "unsafe content survived ({bad}): {clean}");
        }
        assert!(clean.contains("<p>Safe <strong>text</strong></p>"));
        assert!(clean.contains("<a>Click</a>"));
        assert!(stripped.len() >= 6);
    }

    #[test]
    fn builtin_markdown_snippets_cover_all_expected_categories() {
        let snippets = builtin_markdown_snippets();
        assert!(snippets.len() >= 7);
        for cat in ["Tables", "Callouts", "Checklists", "Code", "Front matter"] {
            assert!(
                snippets.iter().any(|s| s.category == cat && !s.body.trim().is_empty()),
                "missing snippet category: {cat}"
            );
        }
    }
}
