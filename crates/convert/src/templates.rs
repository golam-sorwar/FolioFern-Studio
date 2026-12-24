//! Declarative document templates and isolated batch PDF generation.
//!
//! Templates allow only declarative placeholders, typed formatting, optional
//! `{{#if field}}...{{/if}}` sections and repeated `{{#each items}}...{{/each}}`
//! blocks. Arbitrary scripts and external network loads are rejected.
use crate::markup::{markdown_to_pdf, Beside};
use ff_core::{units::mm_to_pt, Area, DataTable, FfError, MarkdownOptions, MdDesign, Result, Warning};
use ff_pdf::Doc;
use serde::{Deserialize, Serialize};
use std::{
    collections::{BTreeMap, BTreeSet, HashSet},
    fmt::Write as _,
};
use unicode_script::{Script, UnicodeScript};

const MAX_TEMPLATE_BYTES: usize = 2 * 1024 * 1024;
const MAX_OUTPUT_BYTES: usize = 16 * 1024 * 1024;
const MAX_NESTING: usize = 16;
const MAX_LOOP_ITEMS: usize = 10_000;
const MAX_BATCH_RECORDS: usize = 50_000;
const MAX_FILENAME_STEM_CHARS: usize = 120;

/// Kind of declarative placeholder supported in a template.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum PlaceholderType {
    #[default]
    Text,
    Number,
    Currency,
    Date,
    Image,
    Qr,
    Barcode,
}

/// Metadata and formatting rules for one template field.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TemplateField {
    pub key: String,
    pub label: String,
    pub kind: PlaceholderType,
    pub required: bool,
    pub format: Option<String>,
    pub currency: Option<String>,
    pub max_chars: Option<usize>,
    pub position: Option<Area>,
}

/// Declarative template definition for single or batch PDF generation.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DocumentTemplate {
    pub version: u32,
    pub name: String,
    pub body_markdown: String,
    pub fields: Vec<TemplateField>,
    pub paper_mm: [f32; 2],
    pub margin_mm: f32,
    pub page_numbers: bool,
    pub filename_pattern: String,
}

/// One record mapped from a table or structured input.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct TemplateRecord {
    pub source_row: usize,
    pub values: BTreeMap<String, String>,
    pub lists: BTreeMap<String, Vec<BTreeMap<String, String>>>,
}

/// Intermediate Markdown draft and isolated embedded assets for one record.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct RenderedDraft {
    pub markdown: String,
    pub assets: Vec<(String, Vec<u8>)>,
    pub missing_fields: Vec<String>,
    pub missing_images: Vec<String>,
    pub overflow_fields: Vec<String>,
    pub font_warnings: Vec<String>,
}

/// Per-record validation and filename preview before generating PDFs.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RecordPreview {
    pub row_index: usize,
    pub source_row: usize,
    pub output_name: String,
    pub valid: bool,
    pub missing_fields: Vec<String>,
    pub missing_images: Vec<String>,
    pub overflow_fields: Vec<String>,
    pub font_warnings: Vec<String>,
    pub error: Option<String>,
}

/// One generated PDF produced from a valid batch record.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BatchOutput {
    pub row_index: usize,
    pub filename: String,
    pub pdf_bytes: Vec<u8>,
    pub pages: usize,
    pub warnings: Vec<Warning>,
}

/// Result of running a batch template generation job.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BatchProductionReport {
    pub outputs: Vec<BatchOutput>,
    pub combined_pdf: Option<Vec<u8>>,
    pub failed: Vec<RecordPreview>,
}

/// Renders one record against a declarative template without side effects.
pub fn render_markdown(
    template: &DocumentTemplate,
    record: &TemplateRecord,
    assets: &BTreeMap<String, Vec<u8>>,
) -> Result<RenderedDraft> {
    validate_template_syntax(template)?;
    let nodes = parse_template(&template.body_markdown)?;
    let fields_by_key: BTreeMap<&str, &TemplateField> = template.fields.iter().map(|f| (f.key.as_str(), f)).collect();

    let mut state = RenderState {
        record,
        assets,
        fields_by_key: &fields_by_key,
        out: String::with_capacity(template.body_markdown.len()),
        embedded_assets: Vec::new(),
        embedded_names: HashSet::new(),
        missing_fields: BTreeSet::new(),
        missing_images: BTreeSet::new(),
        overflow_fields: BTreeSet::new(),
        font_warnings: BTreeSet::new(),
    };

    // Check required fields upfront so conditional wrappers cannot hide missing required inputs.
    for field in &template.fields {
        if field.required && !has_record_value(record, field, assets) {
            state.missing_fields.insert(field.key.clone());
        }
    }

    eval_nodes(&nodes, &[], &mut state, 0)?;
    check_script_coverage(&state.out, &mut state.font_warnings);

    Ok(RenderedDraft {
        markdown: state.out,
        assets: state.embedded_assets,
        missing_fields: state.missing_fields.into_iter().collect(),
        missing_images: state.missing_images.into_iter().collect(),
        overflow_fields: state.overflow_fields.into_iter().collect(),
        font_warnings: state.font_warnings.into_iter().collect(),
    })
}

/// Maps tabular rows from CSV, XLSX or JSON imports into template records.
pub fn map_table_to_records(table: &DataTable, mapping: &BTreeMap<String, String>) -> Vec<TemplateRecord> {
    let header_index: BTreeMap<&str, usize> = table.headers.iter().enumerate().map(|(i, h)| (h.as_str(), i)).collect();

    // Resolve each mapping pair once: prefer column -> field key, falling back to field key -> column.
    let pairs: Vec<(usize, String)> = if mapping.is_empty() {
        table.headers.iter().enumerate().map(|(i, h)| (i, h.clone())).collect()
    } else {
        mapping
            .iter()
            .filter_map(|(left, right)| {
                if let Some(&idx) = header_index.get(left.as_str()) {
                    Some((idx, right.clone()))
                } else {
                    header_index.get(right.as_str()).map(|&idx| (idx, left.clone()))
                }
            })
            .collect()
    };

    table
        .rows
        .iter()
        .map(|row| {
            let mut values = BTreeMap::new();
            let mut lists = BTreeMap::new();
            for (col_idx, field_key) in &pairs {
                let raw = row.cells.get(*col_idx).cloned().unwrap_or_default();
                if let Some(items) = parse_json_item_list(&raw) {
                    lists.insert(field_key.clone(), items);
                }
                values.insert(field_key.clone(), raw);
            }
            TemplateRecord {
                source_row: row.source_row,
                values,
                lists,
            }
        })
        .collect()
}

/// Validates every record independently and assigns safe, deduplicated filenames.
pub fn preview_batch(
    template: &DocumentTemplate,
    records: &[TemplateRecord],
    assets: &BTreeMap<String, Vec<u8>>,
) -> Vec<RecordPreview> {
    let names = deduplicated_filenames(template, records);
    records
        .iter()
        .enumerate()
        .map(|(row_index, record)| {
            let output_name = names
                .get(row_index)
                .cloned()
                .unwrap_or_else(|| format!("document-{:04}.pdf", row_index + 1));
            match render_markdown(template, record, assets) {
                Ok(draft) => {
                    let valid = draft.missing_fields.is_empty() && draft.missing_images.is_empty();
                    RecordPreview {
                        row_index,
                        source_row: record.source_row,
                        output_name,
                        valid,
                        missing_fields: draft.missing_fields,
                        missing_images: draft.missing_images,
                        overflow_fields: draft.overflow_fields,
                        font_warnings: draft.font_warnings,
                        error: None,
                    }
                }
                Err(err) => RecordPreview {
                    row_index,
                    source_row: record.source_row,
                    output_name,
                    valid: false,
                    missing_fields: Vec::new(),
                    missing_images: Vec::new(),
                    overflow_fields: Vec::new(),
                    font_warnings: Vec::new(),
                    error: Some(err.to_string()),
                },
            }
        })
        .collect()
}

/// Generates isolated PDFs for valid records, optional failure-only reruns, and optional merged output.
pub fn generate_batch(
    template: &DocumentTemplate,
    records: &[TemplateRecord],
    assets: &BTreeMap<String, Vec<u8>>,
    combine: bool,
    only_rows: Option<&[usize]>,
) -> Result<BatchProductionReport> {
    validate_template_syntax(template)?;
    let paper = paper_points(template)?;
    if records.len() > MAX_BATCH_RECORDS {
        return Err(FfError::invalid("the batch exceeds the maximum number of records"));
    }

    // Compute filenames across the full batch so failure-only reruns keep stable deduplicated names.
    let previews = preview_batch(template, records, assets);
    let selected = select_rows(records.len(), only_rows)?;

    let mut options = MarkdownOptions::default();
    if template.page_numbers {
        options.design = MdDesign {
            footer: "||{page} / {pages}".into(),
            ..Default::default()
        };
    }

    let mut outputs = Vec::new();
    let mut failed = Vec::new();

    for row_index in selected {
        let Some(record) = records.get(row_index) else {
            continue;
        };
        let Some(preview) = previews.get(row_index).cloned() else {
            continue;
        };
        if !preview.valid {
            failed.push(preview);
            continue;
        }

        // Each record renders with a brand-new draft and Beside store to prevent cross-record leakage.
        let draft = match render_markdown(template, record, assets) {
            Ok(d) => d,
            Err(err) => {
                failed.push(RecordPreview {
                    valid: false,
                    error: Some(err.to_string()),
                    ..preview
                });
                continue;
            }
        };

        let mut beside = Beside {
            files: draft.assets,
            ..Beside::default()
        };

        match markdown_to_pdf(draft.markdown.as_bytes(), paper, &options, &mut beside) {
            Ok((pdf_bytes, mut warnings)) => {
                let doc = match Doc::open(&pdf_bytes, None) {
                    Ok(doc) => doc,
                    Err(err) => {
                        failed.push(RecordPreview {
                            valid: false,
                            error: Some(err.to_string()),
                            ..preview
                        });
                        continue;
                    }
                };
                let pages = doc.page_ids().len();
                if !draft.overflow_fields.is_empty() {
                    warnings.push(Warning::new(
                        "template-field-overflow",
                        draft.overflow_fields.join(", "),
                    ));
                }
                if !draft.font_warnings.is_empty() {
                    warnings.push(Warning::new("template-font-fallback", draft.font_warnings.join("; ")));
                }
                outputs.push(BatchOutput {
                    row_index,
                    filename: preview.output_name,
                    pdf_bytes,
                    pages,
                    warnings,
                });
            }
            Err(err) => {
                failed.push(RecordPreview {
                    valid: false,
                    error: Some(err.to_string()),
                    ..preview
                });
            }
        }
    }

    let combined_pdf = if combine && !outputs.is_empty() {
        Some(merge_pdfs(&outputs)?)
    } else {
        None
    };

    Ok(BatchProductionReport {
        outputs,
        combined_pdf,
        failed,
    })
}

fn select_rows(total: usize, only_rows: Option<&[usize]>) -> Result<Vec<usize>> {
    match only_rows {
        None => Ok((0..total).collect()),
        Some(rows) => {
            let mut seen = HashSet::new();
            let mut out = Vec::with_capacity(rows.len());
            for &idx in rows {
                if idx >= total {
                    return Err(FfError::invalid(format!(
                        "row index {} is out of range for {} records",
                        idx, total
                    )));
                }
                if seen.insert(idx) {
                    out.push(idx);
                }
            }
            Ok(out)
        }
    }
}

fn paper_points(template: &DocumentTemplate) -> Result<[f64; 3]> {
    let w_mm = f64::from(template.paper_mm[0]);
    let h_mm = f64::from(template.paper_mm[1]);
    let m_mm = f64::from(template.margin_mm);
    if !w_mm.is_finite() || !h_mm.is_finite() || !m_mm.is_finite() {
        return Err(FfError::invalid("paper dimensions must be finite numbers"));
    }
    if !(20.0..=5000.0).contains(&w_mm) || !(20.0..=5000.0).contains(&h_mm) || m_mm < 0.0 {
        return Err(FfError::invalid("paper dimensions are out of range"));
    }
    let w = mm_to_pt(w_mm);
    let h = mm_to_pt(h_mm);
    let m = mm_to_pt(m_mm);
    if w - 2.0 * m < 72.0 || h - 2.0 * m < 72.0 {
        return Err(FfError::invalid("the margins leave no room for text"));
    }
    Ok([w, h, m])
}

fn merge_pdfs(outputs: &[BatchOutput]) -> Result<Vec<u8>> {
    let Some(first) = outputs.first() else {
        return Err(FfError::invalid("no PDFs to combine"));
    };
    if outputs.len() == 1 {
        return Ok(first.pdf_bytes.clone());
    }
    let mut merged = Doc::open(&first.pdf_bytes, None)?;
    let mut page_ids = merged.page_ids();
    for out in outputs.iter().skip(1) {
        let next = Doc::open(&out.pdf_bytes, None)?;
        page_ids.extend(merged.absorb(next)?);
    }
    merged.set_pages(&page_ids)?;
    merged.save()
}

// ---- Template validation and parsing ----

fn validate_template_syntax(template: &DocumentTemplate) -> Result<()> {
    if template.body_markdown.len() > MAX_TEMPLATE_BYTES {
        return Err(FfError::invalid("the template body is too large"));
    }
    if template.filename_pattern.len() > 1024 {
        return Err(FfError::invalid("the filename pattern is too long"));
    }
    for text in [&template.body_markdown, &template.filename_pattern] {
        let low = text.to_ascii_lowercase();
        if low.contains("<script") || low.contains("</script") || low.contains("javascript:") {
            return Err(FfError::invalid("scripts are not allowed in templates"));
        }
    }
    Ok(())
}

#[derive(Debug)]
enum Token {
    Text(String),
    Tag(String),
}

#[derive(Debug)]
enum Node {
    Literal(String),
    Placeholder(String),
    If {
        key: String,
        then_branch: Vec<Node>,
        else_branch: Vec<Node>,
    },
    Each {
        key: String,
        body: Vec<Node>,
    },
}

fn is_block_tag(tag: &str) -> bool {
    let t = tag.trim();
    t.starts_with("#if ") || t == "else" || t == "/if" || t.starts_with("#each ") || t == "/each"
}

fn validate_tag_expression(raw_tag: &str) -> Result<()> {
    let low = raw_tag.to_ascii_lowercase();
    const FORBIDDEN: [&str; 12] = [
        "eval(",
        "function(",
        "new function",
        "=>",
        "javascript:",
        "import(",
        "require(",
        "return ",
        "window.",
        "document.",
        "process.",
        "<script",
    ];
    if FORBIDDEN.iter().any(|k| low.contains(k)) {
        return Err(FfError::invalid("code execution is not allowed in template tags"));
    }
    Ok(())
}

fn validate_identifier(ident: &str) -> Result<String> {
    let trimmed = ident.trim();
    if trimmed.is_empty() || trimmed.len() > 128 {
        return Err(FfError::invalid("template placeholder name is invalid"));
    }
    if !trimmed
        .chars()
        .all(|c| c.is_alphanumeric() || matches!(c, '_' | '-' | '.' | '@'))
    {
        return Err(FfError::invalid(format!(
            "unsupported expression in template tag: '{}'",
            trimmed
        )));
    }
    Ok(trimmed.to_owned())
}

fn tokenize(source: &str) -> Result<Vec<Token>> {
    let normalized = source.replace("\r\n", "\n").replace('\r', "\n");
    let mut tokens = Vec::new();
    let mut rest = normalized.as_str();

    while let Some(open) = rest.find("{{") {
        if open > 0 {
            tokens.push(Token::Text(rest[..open].to_owned()));
        }
        let after_open = &rest[open + 2..];
        let Some(close) = after_open.find("}}") else {
            return Err(FfError::invalid("an opening '{{' tag is never closed"));
        };
        let tag = after_open[..close].trim();
        validate_tag_expression(tag)?;
        tokens.push(Token::Tag(tag.to_owned()));
        rest = &after_open[close + 2..];
    }
    if !rest.is_empty() {
        tokens.push(Token::Text(rest.to_owned()));
    }

    strip_standalone_block_lines(&mut tokens);
    Ok(tokens)
}

/// Removes the line break around block tags standing alone on a line so repeated table rows stay contiguous.
fn strip_standalone_block_lines(tokens: &mut [Token]) {
    let len = tokens.len();
    for i in 0..len {
        let is_block = matches!(tokens.get(i), Some(Token::Tag(t)) if is_block_tag(t));
        if !is_block {
            continue;
        }
        let left_ok = if i == 0 {
            true
        } else {
            match tokens.get(i - 1) {
                Some(Token::Text(s)) => trailing_horizontal_only(s),
                _ => false,
            }
        };
        let right_ok = if i + 1 == len {
            true
        } else {
            match tokens.get(i + 1) {
                Some(Token::Text(s)) => leading_horizontal_then_newline(s).is_some(),
                _ => false,
            }
        };
        if !left_ok || !right_ok {
            continue;
        }
        if i > 0 {
            if let Some(Token::Text(s)) = tokens.get_mut(i - 1) {
                trim_trailing_horizontal(s);
            }
        }
        if i + 1 < len {
            if let Some(Token::Text(s)) = tokens.get_mut(i + 1) {
                if let Some(drop_len) = leading_horizontal_then_newline(s) {
                    s.drain(..drop_len);
                }
            }
        }
    }
}

fn trailing_horizontal_only(s: &str) -> bool {
    let tail = s.rsplit_once('\n').map_or(s, |(_, after)| after);
    tail.chars().all(|c| c == ' ' || c == '\t')
}

fn trim_trailing_horizontal(s: &mut String) {
    let cut = s.rfind('\n').map_or(0, |idx| idx + 1);
    if s[cut..].chars().all(|c| c == ' ' || c == '\t') {
        s.truncate(cut);
    }
}

fn leading_horizontal_then_newline(s: &str) -> Option<usize> {
    for (idx, ch) in s.char_indices() {
        match ch {
            ' ' | '\t' => continue,
            '\n' => return Some(idx + 1),
            _ => return None,
        }
    }
    None
}

fn parse_template(source: &str) -> Result<Vec<Node>> {
    let tokens = tokenize(source)?;
    let mut pos = 0;
    let nodes = parse_block(&tokens, &mut pos, None, 0)?;
    if pos != tokens.len() {
        return Err(FfError::invalid("unexpected closing template tag"));
    }
    Ok(nodes)
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum BlockEnd {
    If,
    Each,
}

fn parse_block(tokens: &[Token], pos: &mut usize, expected: Option<BlockEnd>, depth: usize) -> Result<Vec<Node>> {
    if depth > MAX_NESTING {
        return Err(FfError::invalid("template nesting depth exceeds the allowed limit"));
    }
    let mut nodes = Vec::new();
    while let Some(tok) = tokens.get(*pos) {
        match tok {
            Token::Text(text) => {
                if !text.is_empty() {
                    nodes.push(Node::Literal(text.clone()));
                }
                *pos += 1;
            }
            Token::Tag(tag) => {
                let t = tag.trim();
                if let Some(cond) = t.strip_prefix("#if ") {
                    let key = validate_identifier(cond)?;
                    *pos += 1;
                    let (then_branch, else_branch) = parse_if_branches(tokens, pos, depth + 1)?;
                    nodes.push(Node::If {
                        key,
                        then_branch,
                        else_branch,
                    });
                } else if let Some(list) = t.strip_prefix("#each ") {
                    let key = validate_identifier(list)?;
                    *pos += 1;
                    let body = parse_block(tokens, pos, Some(BlockEnd::Each), depth + 1)?;
                    match tokens.get(*pos) {
                        Some(Token::Tag(end)) if end.trim() == "/each" => *pos += 1,
                        _ => return Err(FfError::invalid("unclosed '{{#each}}' section")),
                    }
                    nodes.push(Node::Each { key, body });
                } else if t == "else" {
                    if expected == Some(BlockEnd::If) {
                        return Ok(nodes);
                    }
                    return Err(FfError::invalid("unexpected '{{else}}' tag"));
                } else if t == "/if" {
                    if expected == Some(BlockEnd::If) {
                        return Ok(nodes);
                    }
                    return Err(FfError::invalid("unexpected '{{/if}}' tag"));
                } else if t == "/each" {
                    if expected == Some(BlockEnd::Each) {
                        return Ok(nodes);
                    }
                    return Err(FfError::invalid("unexpected '{{/each}}' tag"));
                } else if t.starts_with('#') || t.starts_with('/') {
                    return Err(FfError::invalid(format!("unsupported template block tag: '{}'", t)));
                } else {
                    let key = validate_identifier(t)?;
                    *pos += 1;
                    nodes.push(Node::Placeholder(key));
                }
            }
        }
    }
    if expected.is_some() {
        return Err(FfError::invalid("unclosed template section"));
    }
    Ok(nodes)
}

fn parse_if_branches(tokens: &[Token], pos: &mut usize, depth: usize) -> Result<(Vec<Node>, Vec<Node>)> {
    let then_branch = parse_block(tokens, pos, Some(BlockEnd::If), depth)?;
    match tokens.get(*pos) {
        Some(Token::Tag(t)) if t.trim() == "else" => {
            *pos += 1;
            let else_branch = parse_block(tokens, pos, Some(BlockEnd::If), depth)?;
            match tokens.get(*pos) {
                Some(Token::Tag(end)) if end.trim() == "/if" => *pos += 1,
                _ => return Err(FfError::invalid("unclosed '{{#if}}' section")),
            }
            Ok((then_branch, else_branch))
        }
        Some(Token::Tag(end)) if end.trim() == "/if" => {
            *pos += 1;
            Ok((then_branch, Vec::new()))
        }
        _ => Err(FfError::invalid("unclosed '{{#if}}' section")),
    }
}

// ---- Evaluation ----

struct RenderState<'a> {
    record: &'a TemplateRecord,
    assets: &'a BTreeMap<String, Vec<u8>>,
    fields_by_key: &'a BTreeMap<&'a str, &'a TemplateField>,
    out: String,
    embedded_assets: Vec<(String, Vec<u8>)>,
    embedded_names: HashSet<String>,
    missing_fields: BTreeSet<String>,
    missing_images: BTreeSet<String>,
    overflow_fields: BTreeSet<String>,
    font_warnings: BTreeSet<String>,
}

impl RenderState<'_> {
    fn push_str(&mut self, s: &str) -> Result<()> {
        if self.out.len().saturating_add(s.len()) > MAX_OUTPUT_BYTES {
            return Err(FfError::invalid("rendered document exceeds size limit"));
        }
        self.out.push_str(s);
        Ok(())
    }

    fn add_asset(&mut self, desired_name: &str, bytes: Vec<u8>) -> String {
        let base = sanitize_asset_name(desired_name);
        if self.embedded_names.insert(base.clone()) {
            self.embedded_assets.push((base.clone(), bytes));
            return base;
        }
        let (stem, ext) = match base.rsplit_once('.') {
            Some((s, e)) => (s, format!(".{e}")),
            None => (base.as_str(), String::new()),
        };
        for n in 2usize.. {
            let candidate = format!("{stem}_{n}{ext}");
            if self.embedded_names.insert(candidate.clone()) {
                self.embedded_assets.push((candidate.clone(), bytes));
                return candidate;
            }
        }
        base
    }

    fn inside_table_line(&self) -> bool {
        let line = self.out.rsplit_once('\n').map_or(self.out.as_str(), |(_, tail)| tail);
        line.trim_start().starts_with('|')
    }
}

fn eval_nodes(
    nodes: &[Node],
    scopes: &[&BTreeMap<String, String>],
    state: &mut RenderState<'_>,
    depth: usize,
) -> Result<()> {
    if depth > MAX_NESTING {
        return Err(FfError::invalid("template nesting depth exceeds the allowed limit"));
    }
    for node in nodes {
        match node {
            Node::Literal(text) => state.push_str(text)?,
            Node::Placeholder(key) => {
                let rendered = render_placeholder(key, scopes, state)?;
                state.push_str(&rendered)?;
            }
            Node::If {
                key,
                then_branch,
                else_branch,
            } => {
                let branch = if is_truthy(key, scopes, state.record) {
                    then_branch
                } else {
                    else_branch
                };
                eval_nodes(branch, scopes, state, depth + 1)?;
            }
            Node::Each { key, body } => {
                let owned_items;
                let items: &[BTreeMap<String, String>] = if let Some(list) = state.record.lists.get(key) {
                    list.as_slice()
                } else if let Some(raw) = lookup_scalar(key, scopes, state.record) {
                    owned_items = parse_json_item_list(raw).unwrap_or_default();
                    owned_items.as_slice()
                } else {
                    &[]
                };
                if items.len() > MAX_LOOP_ITEMS {
                    return Err(FfError::invalid("repeated section exceeds maximum item count"));
                }
                for (idx, item) in items.iter().enumerate() {
                    let mut scoped_item = item.clone();
                    scoped_item
                        .entry("@index".into())
                        .or_insert_with(|| (idx + 1).to_string());
                    let mut next_scopes = Vec::with_capacity(scopes.len() + 1);
                    next_scopes.extend_from_slice(scopes);
                    next_scopes.push(&scoped_item);
                    eval_nodes(body, &next_scopes, state, depth + 1)?;
                }
            }
        }
    }
    Ok(())
}

fn lookup_scalar<'a>(
    key: &str,
    scopes: &[&'a BTreeMap<String, String>],
    record: &'a TemplateRecord,
) -> Option<&'a str> {
    for scope in scopes.iter().rev() {
        if let Some(v) = scope.get(key) {
            return Some(v.as_str());
        }
    }
    record.values.get(key).map(String::as_str)
}

fn is_truthy(key: &str, scopes: &[&BTreeMap<String, String>], record: &TemplateRecord) -> bool {
    if let Some(list) = record.lists.get(key) {
        if !list.is_empty() {
            return true;
        }
    }
    if let Some(raw) = lookup_scalar(key, scopes, record) {
        let trimmed = raw.trim();
        if trimmed.is_empty() {
            return false;
        }
        if trimmed.starts_with('[') {
            if let Some(items) = parse_json_item_list(trimmed) {
                return !items.is_empty();
            }
        }
        return true;
    }
    false
}

fn has_record_value(record: &TemplateRecord, field: &TemplateField, assets: &BTreeMap<String, Vec<u8>>) -> bool {
    if record.lists.get(&field.key).is_some_and(|l| !l.is_empty()) {
        return true;
    }
    if record.values.get(&field.key).is_some_and(|v| !v.trim().is_empty()) {
        return true;
    }
    field.kind == PlaceholderType::Image && assets.contains_key(&field.key)
}

fn render_placeholder(key: &str, scopes: &[&BTreeMap<String, String>], state: &mut RenderState<'_>) -> Result<String> {
    let field = state.fields_by_key.get(key).copied();
    let kind = field.map_or(PlaceholderType::Text, |f| f.kind);
    let label = field
        .map(|f| f.label.as_str())
        .filter(|l| !l.trim().is_empty())
        .unwrap_or(key);
    let raw = lookup_scalar(key, scopes, state.record).unwrap_or("");
    let trimmed = raw.trim();

    if trimmed.is_empty() {
        if kind == PlaceholderType::Image {
            if let Some(bytes) = state.assets.get(key) {
                let stored = state.add_asset(key, bytes.clone());
                return Ok(format!("![{}]({})", escape_alt(label), stored));
            }
        }
        if field.is_some_and(|f| f.required) {
            state.missing_fields.insert(key.to_owned());
        }
        return Ok(String::new());
    }

    let formatted = match kind {
        PlaceholderType::Text => sanitize_text_value(raw, state.inside_table_line()),
        PlaceholderType::Number => {
            let decimals = parse_decimal_places(field.and_then(|f| f.format.as_deref()));
            format_decimal_string(trimmed, decimals)
                .ok_or_else(|| FfError::invalid(format!("invalid number for field '{}'", key)))?
        }
        PlaceholderType::Currency => {
            let decimals = parse_decimal_places(field.and_then(|f| f.format.as_deref())).or(Some(2));
            let currency = field.and_then(|f| f.currency.as_deref());
            format_currency_string(trimmed, decimals, currency)
                .ok_or_else(|| FfError::invalid(format!("invalid currency amount for field '{}'", key)))?
        }
        PlaceholderType::Date => {
            let pattern = field
                .and_then(|f| f.format.as_deref())
                .filter(|s| !s.trim().is_empty())
                .unwrap_or("YYYY-MM-DD");
            format_iso_date(trimmed, pattern)
                .ok_or_else(|| FfError::invalid(format!("invalid ISO date for field '{}'", key)))?
        }
        PlaceholderType::Image => {
            if let Some((asset_key, bytes)) = state
                .assets
                .get(trimmed)
                .map(|b| (trimmed, b))
                .or_else(|| state.assets.get(key).map(|b| (key, b)))
            {
                let stored = state.add_asset(asset_key, bytes.clone());
                return Ok(format!("![{}]({})", escape_alt(label), stored));
            }
            state.missing_images.insert(trimmed.to_owned());
            return Ok(format!("[Missing image: {}]", escape_alt(label)));
        }
        PlaceholderType::Qr => {
            let svg = render_qr_svg(trimmed);
            let stored = state.add_asset(&format!("qr_{key}.svg"), svg.into_bytes());
            return Ok(format!("![{}]({})", escape_alt(label), stored));
        }
        PlaceholderType::Barcode => {
            let svg = render_code128_svg(trimmed);
            let stored = state.add_asset(&format!("barcode_{key}.svg"), svg.into_bytes());
            return Ok(format!("![{}]({})", escape_alt(label), stored));
        }
    };

    // Flag overflow without clipping the value so no data is silently truncated.
    if let Some(max) = field.and_then(|f| f.max_chars) {
        if formatted.chars().count() > max {
            state.overflow_fields.insert(key.to_owned());
        }
    }

    Ok(formatted)
}

fn sanitize_text_value(raw: &str, in_table: bool) -> String {
    let mut out = String::with_capacity(raw.len());
    for ch in raw.chars() {
        match ch {
            '\0' => {}
            '<' => out.push_str("\\<"),
            '>' => out.push_str("\\>"),
            '|' if in_table => out.push_str("\\|"),
            '\r' | '\n' if in_table => out.push(' '),
            c if c.is_control() && !matches!(c, '\n' | '\t') => {}
            c => out.push(c),
        }
    }
    out
}

fn escape_alt(s: &str) -> String {
    s.chars()
        .filter(|c| !c.is_control())
        .map(|c| match c {
            '[' | ']' | '<' | '>' | '"' => ' ',
            other => other,
        })
        .collect()
}

fn sanitize_asset_name(name: &str) -> String {
    let tail = name.rsplit(['/', '\\']).next().unwrap_or(name);
    let cleaned: String = tail
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | '_') {
                c
            } else {
                '_'
            }
        })
        .collect();
    let trimmed = cleaned.trim_matches('.');
    if trimmed.is_empty() {
        "asset.bin".into()
    } else {
        trimmed.to_owned()
    }
}

fn parse_json_item_list(raw: &str) -> Option<Vec<BTreeMap<String, String>>> {
    let trimmed = raw.trim();
    if !trimmed.starts_with('[') {
        return None;
    }
    let parsed: serde_json::Value = serde_json::from_str(trimmed).ok()?;
    let arr = parsed.as_array()?;
    let mut items = Vec::with_capacity(arr.len());
    for entry in arr {
        let mut map = BTreeMap::new();
        match entry {
            serde_json::Value::Object(obj) => {
                for (k, v) in obj {
                    let text = match v {
                        serde_json::Value::Null => String::new(),
                        serde_json::Value::String(s) => s.clone(),
                        other => other.to_string(),
                    };
                    map.insert(k.clone(), text);
                }
            }
            serde_json::Value::String(s) => {
                map.insert("this".into(), s.clone());
                map.insert("value".into(), s.clone());
            }
            serde_json::Value::Null => {}
            other => {
                let s = other.to_string();
                map.insert("this".into(), s.clone());
                map.insert("value".into(), s);
            }
        }
        items.push(map);
    }
    Some(items)
}

// ---- Typed formatting (numbers, currency, dates) ----

fn parse_decimal_places(format: Option<&str>) -> Option<usize> {
    let f = format?.trim();
    if f.is_empty() {
        return None;
    }
    if let Ok(n) = f.parse::<usize>() {
        return Some(n.min(8));
    }
    if let Some((_, frac)) = f.split_once('.') {
        let count = frac.chars().take_while(|c| *c == '0' || *c == '#').count();
        return Some(count.min(8));
    }
    if f.chars().all(|c| matches!(c, '0' | '#' | ',')) {
        return Some(0);
    }
    None
}

fn format_decimal_string(raw: &str, decimals: Option<usize>) -> Option<String> {
    let (negative, int_digits, frac_digits) = parse_exact_decimal(raw)?;
    let (rounded_int, rounded_frac) = match decimals {
        Some(places) => round_decimal_digits(&int_digits, &frac_digits, places),
        None => (int_digits, frac_digits),
    };
    let is_zero = rounded_int.bytes().all(|b| b == b'0') && rounded_frac.bytes().all(|b| b == b'0');
    let grouped = insert_thousands_commas(&rounded_int);
    let sign = if negative && !is_zero { "-" } else { "" };
    if rounded_frac.is_empty() {
        Some(format!("{sign}{grouped}"))
    } else {
        Some(format!("{sign}{grouped}.{rounded_frac}"))
    }
}

fn format_currency_string(raw: &str, decimals: Option<usize>, currency: Option<&str>) -> Option<String> {
    let stripped = raw.trim().trim_start_matches(['$', '€', '£', '¥', '৳']).trim();
    let (negative, int_digits, frac_digits) = parse_exact_decimal(stripped)?;
    let places = decimals.unwrap_or(2);
    let (rounded_int, rounded_frac) = round_decimal_digits(&int_digits, &frac_digits, places);
    let is_zero = rounded_int.bytes().all(|b| b == b'0') && rounded_frac.bytes().all(|b| b == b'0');
    let grouped = insert_thousands_commas(&rounded_int);
    let body = if rounded_frac.is_empty() {
        grouped
    } else {
        format!("{grouped}.{rounded_frac}")
    };
    let sign = if negative && !is_zero { "-" } else { "" };
    let code = currency.map(str::trim).filter(|c| !c.is_empty());
    let prefix = match code {
        None => String::new(),
        Some("USD") => "$".into(),
        Some("EUR") => "€".into(),
        Some("GBP") => "£".into(),
        Some("JPY" | "CNY") => "¥".into(),
        Some("BDT") => "৳".into(),
        Some(sym) if sym.chars().count() == 1 && !sym.chars().all(|c| c.is_ascii_alphanumeric()) => sym.to_owned(),
        Some(other) => format!("{other} "),
    };
    Some(format!("{sign}{prefix}{body}"))
}

fn parse_exact_decimal(raw: &str) -> Option<(bool, String, String)> {
    let s = raw.trim();
    if s.is_empty() {
        return None;
    }
    let (negative, unsigned) = if let Some(rest) = s.strip_prefix('-') {
        (true, rest.trim_start())
    } else if let Some(rest) = s.strip_prefix('+') {
        (false, rest.trim_start())
    } else {
        (false, s)
    };
    let compact: String = unsigned.chars().filter(|&c| c != ',').collect();
    let (int_part, frac_part) = match compact.split_once('.') {
        Some((i, f)) => {
            if f.contains('.') {
                return None;
            }
            (i, f)
        }
        None => (compact.as_str(), ""),
    };
    if int_part.is_empty() && frac_part.is_empty() {
        return None;
    }
    if !int_part.bytes().all(|b| b.is_ascii_digit()) || !frac_part.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    let trimmed_int = int_part.trim_start_matches('0');
    let norm_int = if trimmed_int.is_empty() {
        "0".to_owned()
    } else {
        trimmed_int.to_owned()
    };
    Some((negative, norm_int, frac_part.to_owned()))
}

fn round_decimal_digits(int_part: &str, frac_part: &str, places: usize) -> (String, String) {
    let mut digits: Vec<u8> = int_part
        .bytes()
        .chain(frac_part.bytes().take(places))
        .map(|b| b.saturating_sub(b'0'))
        .collect();
    if frac_part.len() < places {
        digits.resize(digits.len() + (places - frac_part.len()), 0);
    }
    let round_up = frac_part.as_bytes().get(places).is_some_and(|&b| b >= b'5');
    if round_up {
        let mut carry = 1u8;
        for d in digits.iter_mut().rev() {
            let sum = *d + carry;
            if sum >= 10 {
                *d = sum - 10;
                carry = 1;
            } else {
                *d = sum;
                carry = 0;
                break;
            }
        }
        if carry > 0 {
            digits.insert(0, 1);
        }
    }
    let split = digits.len().saturating_sub(places);
    let int_out: String = digits[..split].iter().map(|&d| (b'0' + d) as char).collect();
    let frac_out: String = digits[split..].iter().map(|&d| (b'0' + d) as char).collect();
    let trimmed_int = int_out.trim_start_matches('0');
    let final_int = if trimmed_int.is_empty() {
        "0".to_owned()
    } else {
        trimmed_int.to_owned()
    };
    (final_int, frac_out)
}

fn insert_thousands_commas(int_digits: &str) -> String {
    let len = int_digits.len();
    if len <= 3 {
        return int_digits.to_owned();
    }
    let mut out = String::with_capacity(len + len / 3);
    for (idx, ch) in int_digits.chars().enumerate() {
        if idx > 0 && (len - idx).is_multiple_of(3) {
            out.push(',');
        }
        out.push(ch);
    }
    out
}

fn format_iso_date(raw: &str, pattern: &str) -> Option<String> {
    let mut parts = raw.trim().split('-');
    let y_str = parts.next()?;
    let m_str = parts.next()?;
    let d_str = parts.next()?;
    if parts.next().is_some() || y_str.len() != 4 || m_str.len() != 2 || d_str.len() != 2 {
        return None;
    }
    let year: u32 = y_str.parse().ok()?;
    let month: u32 = m_str.parse().ok()?;
    let day: u32 = d_str.parse().ok()?;
    if !(1..=9999).contains(&year) || !(1..=12).contains(&month) {
        return None;
    }
    let max_day = days_in_month(year, month);
    if !(1..=max_day).contains(&day) {
        return None;
    }
    const SHORT_MONTHS: [&str; 12] = [
        "Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec",
    ];
    const FULL_MONTHS: [&str; 12] = [
        "January",
        "February",
        "March",
        "April",
        "May",
        "June",
        "July",
        "August",
        "September",
        "October",
        "November",
        "December",
    ];
    let short_month = *SHORT_MONTHS.get((month - 1) as usize)?;
    let full_month = *FULL_MONTHS.get((month - 1) as usize)?;

    let mut out = String::with_capacity(pattern.len() + 8);
    let mut rest = pattern;
    while !rest.is_empty() {
        if let Some(after) = rest.strip_prefix("YYYY") {
            let _ = write!(out, "{year:04}");
            rest = after;
        } else if let Some(after) = rest.strip_prefix("MMMM") {
            out.push_str(full_month);
            rest = after;
        } else if let Some(after) = rest.strip_prefix("MMM") {
            out.push_str(short_month);
            rest = after;
        } else if let Some(after) = rest.strip_prefix("MM") {
            let _ = write!(out, "{month:02}");
            rest = after;
        } else if let Some(after) = rest.strip_prefix("DD") {
            let _ = write!(out, "{day:02}");
            rest = after;
        } else if let Some(ch) = rest.chars().next() {
            out.push(ch);
            rest = &rest[ch.len_utf8()..];
        } else {
            break;
        }
    }
    Some(out)
}

fn days_in_month(year: u32, month: u32) -> u32 {
    match month {
        1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
        4 | 6 | 9 | 11 => 30,
        2 => {
            let leap = (year.is_multiple_of(4) && !year.is_multiple_of(100)) || year.is_multiple_of(400);
            if leap {
                29
            } else {
                28
            }
        }
        _ => 0,
    }
}

// ---- Script coverage check ----

fn check_script_coverage(text: &str, warnings: &mut BTreeSet<String>) {
    for ch in text.chars() {
        if ch.is_control() || ch.is_ascii() {
            continue;
        }
        let script = ch.script();
        let natively_covered = matches!(
            script,
            Script::Common
                | Script::Inherited
                | Script::Latin
                | Script::Greek
                | Script::Cyrillic
                | Script::Hebrew
                | Script::Arabic
                | Script::Bengali
        );
        if !natively_covered {
            let name = script.full_name().replace('_', " ");
            warnings.insert(format!("font fallback may be needed for {name} characters"));
        }
    }
}

// ---- Safe, deduplicated filenames ----

fn deduplicated_filenames(template: &DocumentTemplate, records: &[TemplateRecord]) -> Vec<String> {
    let mut used = HashSet::with_capacity(records.len());
    let mut out = Vec::with_capacity(records.len());
    for (row_index, record) in records.iter().enumerate() {
        let raw_name = expand_filename_pattern(template, record, row_index);
        let stem = sanitize_filename_stem(&raw_name, row_index);
        let final_stem = if used.insert(stem.to_lowercase()) {
            stem
        } else {
            let mut chosen = stem.clone();
            for n in 2usize.. {
                let candidate = format!("{stem} ({n})");
                if used.insert(candidate.to_lowercase()) {
                    chosen = candidate;
                    break;
                }
            }
            chosen
        };
        out.push(format!("{final_stem}.pdf"));
    }
    out
}

fn expand_filename_pattern(template: &DocumentTemplate, record: &TemplateRecord, row_index: usize) -> String {
    let pattern = if template.filename_pattern.trim().is_empty() {
        if template.name.trim().is_empty() {
            "document-{{row}}".to_owned()
        } else {
            format!("{} - {{{{row}}}}", template.name.trim())
        }
    } else {
        template.filename_pattern.clone()
    };

    let lookup = |key: &str| -> String {
        match key {
            "row" => (row_index + 1).to_string(),
            "source_row" | "sourceRow" => record.source_row.to_string(),
            other => record.values.get(other).cloned().unwrap_or_default(),
        }
    };

    // Expand `{{field}}` first, then single-brace `{field}` placeholders.
    let mut pass1 = String::with_capacity(pattern.len());
    let mut rest = pattern.as_str();
    while let Some(open) = rest.find("{{") {
        pass1.push_str(&rest[..open]);
        let after = &rest[open + 2..];
        if let Some(close) = after.find("}}") {
            let key = after[..close].trim();
            pass1.push_str(&lookup(key));
            rest = &after[close + 2..];
        } else {
            pass1.push_str(&rest[open..]);
            rest = "";
            break;
        }
    }
    pass1.push_str(rest);

    let mut pass2 = String::with_capacity(pass1.len());
    let mut rest = pass1.as_str();
    while let Some(open) = rest.find('{') {
        pass2.push_str(&rest[..open]);
        let after = &rest[open + 1..];
        if let Some(close) = after.find('}') {
            let key = after[..close].trim();
            pass2.push_str(&lookup(key));
            rest = &after[close + 1..];
        } else {
            pass2.push_str(&rest[open..]);
            rest = "";
            break;
        }
    }
    pass2.push_str(rest);
    pass2
}

fn sanitize_filename_stem(raw: &str, row_index: usize) -> String {
    let trimmed = raw.trim();
    let without_pdf = if trimmed.len() >= 4 && trimmed[trimmed.len() - 4..].eq_ignore_ascii_case(".pdf") {
        &trimmed[..trimmed.len() - 4]
    } else {
        trimmed
    };

    let mut cleaned = String::with_capacity(without_pdf.len());
    let mut last_space = false;
    for ch in without_pdf.chars() {
        let mapped = match ch {
            '/' | '\\' | ':' | '*' | '?' | '"' | '<' | '>' | '|' => '-',
            c if c.is_control() => ' ',
            c => c,
        };
        if mapped.is_whitespace() {
            if !last_space {
                cleaned.push(' ');
                last_space = true;
            }
        } else {
            cleaned.push(mapped);
            last_space = false;
        }
    }

    let mut stem = cleaned.trim().trim_matches('.').trim().to_owned();
    if stem.chars().count() > MAX_FILENAME_STEM_CHARS {
        stem = stem.chars().take(MAX_FILENAME_STEM_CHARS).collect::<String>();
        stem = stem.trim().trim_matches('.').trim().to_owned();
    }
    if stem.is_empty() {
        return format!("document-{:04}", row_index + 1);
    }
    let upper = stem.to_ascii_uppercase();
    let reserved = matches!(
        upper.as_str(),
        "CON"
            | "PRN"
            | "AUX"
            | "NUL"
            | "COM1"
            | "COM2"
            | "COM3"
            | "COM4"
            | "COM5"
            | "COM6"
            | "COM7"
            | "COM8"
            | "COM9"
            | "LPT1"
            | "LPT2"
            | "LPT3"
            | "LPT4"
            | "LPT5"
            | "LPT6"
            | "LPT7"
            | "LPT8"
            | "LPT9"
    );
    if reserved {
        format!("_{stem}")
    } else {
        stem
    }
}

// ---- Offline Code 128B barcode SVG generator ----

/// Standard ISO/IEC 15417 module run-lengths (bar, space, bar, space, bar, space) for values 0..=105.
const CODE128_PATTERNS: [[u8; 6]; 106] = [
    [2, 1, 2, 2, 2, 2],
    [2, 2, 2, 1, 2, 2],
    [2, 2, 2, 2, 2, 1],
    [1, 2, 1, 2, 2, 3],
    [1, 2, 1, 3, 2, 2],
    [1, 3, 1, 2, 2, 2],
    [1, 2, 2, 2, 1, 3],
    [1, 2, 2, 3, 1, 2],
    [1, 3, 2, 2, 1, 2],
    [2, 2, 1, 2, 1, 3],
    [2, 2, 1, 3, 1, 2],
    [2, 3, 1, 2, 1, 2],
    [1, 1, 2, 2, 3, 2],
    [1, 2, 2, 1, 3, 2],
    [1, 2, 2, 2, 3, 1],
    [1, 1, 3, 2, 2, 2],
    [1, 2, 3, 1, 2, 2],
    [1, 2, 3, 2, 2, 1],
    [2, 2, 3, 2, 1, 1],
    [2, 2, 1, 1, 3, 2],
    [2, 2, 1, 2, 3, 1],
    [2, 1, 3, 2, 1, 2],
    [2, 2, 3, 1, 1, 2],
    [3, 1, 2, 1, 3, 1],
    [3, 1, 1, 2, 2, 2],
    [3, 2, 1, 1, 2, 2],
    [3, 2, 1, 2, 2, 1],
    [3, 1, 2, 2, 1, 2],
    [3, 2, 2, 1, 1, 2],
    [3, 2, 2, 2, 1, 1],
    [2, 1, 2, 1, 2, 3],
    [2, 1, 2, 3, 2, 1],
    [2, 3, 2, 1, 2, 1],
    [1, 1, 1, 3, 2, 3],
    [1, 3, 1, 1, 2, 3],
    [1, 3, 1, 3, 2, 1],
    [1, 1, 2, 3, 1, 3],
    [1, 3, 2, 1, 1, 3],
    [1, 3, 2, 3, 1, 1],
    [2, 1, 1, 3, 1, 3],
    [2, 3, 1, 1, 1, 3],
    [2, 3, 1, 3, 1, 1],
    [1, 1, 2, 1, 3, 3],
    [1, 1, 2, 3, 3, 1],
    [1, 3, 2, 1, 3, 1],
    [1, 1, 3, 1, 2, 3],
    [1, 1, 3, 3, 2, 1],
    [1, 3, 3, 1, 2, 1],
    [3, 1, 3, 1, 2, 1],
    [2, 1, 1, 3, 3, 1],
    [2, 3, 1, 1, 3, 1],
    [2, 1, 3, 1, 1, 3],
    [2, 1, 3, 3, 1, 1],
    [2, 1, 3, 1, 3, 1],
    [3, 1, 1, 1, 2, 3],
    [3, 1, 1, 3, 2, 1],
    [3, 3, 1, 1, 2, 1],
    [3, 1, 2, 1, 1, 3],
    [3, 1, 2, 3, 1, 1],
    [3, 3, 2, 1, 1, 1],
    [3, 1, 4, 1, 1, 1],
    [2, 2, 1, 4, 1, 1],
    [4, 3, 1, 1, 1, 1],
    [1, 1, 1, 2, 2, 4],
    [1, 1, 1, 4, 2, 2],
    [1, 2, 1, 1, 2, 4],
    [1, 2, 1, 4, 2, 1],
    [1, 4, 1, 1, 2, 2],
    [1, 4, 1, 2, 2, 1],
    [1, 1, 2, 2, 1, 4],
    [1, 1, 2, 4, 1, 2],
    [1, 2, 2, 1, 1, 4],
    [1, 2, 2, 4, 1, 1],
    [1, 4, 2, 1, 1, 2],
    [1, 4, 2, 2, 1, 1],
    [2, 4, 1, 2, 1, 1],
    [2, 2, 1, 1, 1, 4],
    [4, 1, 3, 1, 1, 1],
    [2, 4, 1, 1, 1, 2],
    [1, 3, 4, 1, 1, 1],
    [1, 1, 1, 2, 4, 2],
    [1, 2, 1, 1, 4, 2],
    [1, 2, 1, 2, 4, 1],
    [1, 1, 4, 2, 1, 2],
    [1, 2, 4, 1, 1, 2],
    [1, 2, 4, 2, 1, 1],
    [4, 1, 1, 2, 1, 2],
    [4, 2, 1, 1, 1, 2],
    [4, 2, 1, 2, 1, 1],
    [2, 1, 2, 1, 4, 1],
    [2, 1, 4, 1, 2, 1],
    [4, 1, 2, 1, 2, 1],
    [1, 1, 1, 1, 4, 3],
    [1, 1, 1, 3, 4, 1],
    [1, 3, 1, 1, 4, 1],
    [1, 1, 4, 1, 1, 3],
    [1, 1, 4, 3, 1, 1],
    [4, 1, 1, 1, 1, 3],
    [4, 1, 1, 3, 1, 1],
    [1, 1, 3, 1, 4, 1],
    [1, 1, 4, 1, 3, 1],
    [3, 1, 1, 1, 4, 1],
    [4, 1, 1, 1, 3, 1],
    [2, 1, 1, 4, 1, 2],
    [2, 1, 1, 2, 1, 4],
    [2, 1, 1, 2, 3, 2],
];

const CODE128_START_B: usize = 104;
const CODE128_STOP: [u8; 7] = [2, 3, 3, 1, 1, 1, 2];

fn render_code128_svg(payload: &str) -> String {
    let codes: Vec<usize> = payload
        .chars()
        .take(64)
        .map(|c| {
            let v = c as u32;
            if (32..=126).contains(&v) {
                (v - 32) as usize
            } else {
                ('?' as u32 - 32) as usize
            }
        })
        .collect();

    let mut checksum = CODE128_START_B;
    for (idx, &code) in codes.iter().enumerate() {
        checksum = (checksum + code * (idx + 1)) % 103;
    }

    let mut symbols = Vec::with_capacity(codes.len() + 2);
    symbols.push(CODE128_START_B);
    symbols.extend(codes);
    symbols.push(checksum);

    let quiet = 10usize;
    let total_modules = quiet * 2 + symbols.len() * 11 + 13;
    let height = 40usize;
    let width_px = (total_modules * 2).clamp(160, 420);

    let mut svg = format!(
        "<svg xmlns=\"http://www.w3.org/2000/svg\" width=\"{width_px}\" height=\"64\" viewBox=\"0 0 {total_modules} {height}\"><rect width=\"{total_modules}\" height=\"{height}\" fill=\"#ffffff\"/>"
    );

    let mut x = quiet;
    for sym in symbols {
        if let Some(runs) = CODE128_PATTERNS.get(sym) {
            for (idx, &w) in runs.iter().enumerate() {
                if idx % 2 == 0 {
                    let _ = write!(
                        svg,
                        "<rect x=\"{x}\" y=\"2\" width=\"{w}\" height=\"36\" fill=\"#000000\"/>"
                    );
                }
                x += usize::from(w);
            }
        }
    }
    for (idx, &w) in CODE128_STOP.iter().enumerate() {
        if idx % 2 == 0 {
            let _ = write!(
                svg,
                "<rect x=\"{x}\" y=\"2\" width=\"{w}\" height=\"36\" fill=\"#000000\"/>"
            );
        }
        x += usize::from(w);
    }
    svg.push_str("</svg>");
    svg
}

// ---- Offline QR code SVG generator (ISO/IEC 18004, byte mode, EC Level L, versions 1..=6) ----

struct QrVersionSpec {
    version: usize,
    size: usize,
    data_codewords: usize,
    ec_per_block: usize,
    blocks: usize,
    align_center: Option<usize>,
}

const QR_VERSIONS_L: [QrVersionSpec; 6] = [
    QrVersionSpec {
        version: 1,
        size: 21,
        data_codewords: 19,
        ec_per_block: 7,
        blocks: 1,
        align_center: None,
    },
    QrVersionSpec {
        version: 2,
        size: 25,
        data_codewords: 34,
        ec_per_block: 10,
        blocks: 1,
        align_center: Some(18),
    },
    QrVersionSpec {
        version: 3,
        size: 29,
        data_codewords: 55,
        ec_per_block: 15,
        blocks: 1,
        align_center: Some(22),
    },
    QrVersionSpec {
        version: 4,
        size: 33,
        data_codewords: 80,
        ec_per_block: 20,
        blocks: 1,
        align_center: Some(26),
    },
    QrVersionSpec {
        version: 5,
        size: 37,
        data_codewords: 108,
        ec_per_block: 26,
        blocks: 1,
        align_center: Some(30),
    },
    QrVersionSpec {
        version: 6,
        size: 41,
        data_codewords: 136,
        ec_per_block: 18,
        blocks: 2,
        align_center: Some(34),
    },
];

fn render_qr_svg(payload: &str) -> String {
    let raw_bytes = payload.as_bytes();
    let max_bytes = 134usize;
    let data = if raw_bytes.len() > max_bytes {
        &raw_bytes[..max_bytes]
    } else {
        raw_bytes
    };
    let spec = QR_VERSIONS_L
        .iter()
        .find(|s| data.len() + 2 <= s.data_codewords)
        .unwrap_or(&QR_VERSIONS_L[QR_VERSIONS_L.len() - 1]);

    let codewords = encode_qr_codewords(data, spec);
    let matrix = build_qr_matrix(&codewords, spec);
    let quiet = 4usize;
    let total = spec.size + quiet * 2;
    let mut svg = format!(
        "<svg xmlns=\"http://www.w3.org/2000/svg\" width=\"120\" height=\"120\" viewBox=\"0 0 {total} {total}\"><rect width=\"{total}\" height=\"{total}\" fill=\"#ffffff\"/>"
    );
    for (r, row) in matrix.iter().enumerate() {
        let mut c = 0;
        while c < row.len() {
            if row[c] {
                let start = c;
                while c < row.len() && row[c] {
                    c += 1;
                }
                let run_w = c - start;
                let _ = write!(
                    svg,
                    "<rect x=\"{}\" y=\"{}\" width=\"{run_w}\" height=\"1\" fill=\"#000000\"/>",
                    start + quiet,
                    r + quiet
                );
            } else {
                c += 1;
            }
        }
    }
    svg.push_str("</svg>");
    svg
}

fn encode_qr_codewords(data: &[u8], spec: &QrVersionSpec) -> Vec<u8> {
    let mut bits: Vec<bool> = Vec::with_capacity(spec.data_codewords * 8);
    let push_bits = |bits: &mut Vec<bool>, val: u32, count: usize| {
        for shift in (0..count).rev() {
            bits.push(((val >> shift) & 1) == 1);
        }
    };
    // Byte mode indicator (0100) and 8-bit character count (versions 1..=9).
    push_bits(&mut bits, 0b0100, 4);
    push_bits(&mut bits, data.len() as u32, 8);
    for &b in data {
        push_bits(&mut bits, u32::from(b), 8);
    }
    let capacity_bits = spec.data_codewords * 8;
    let term = capacity_bits.saturating_sub(bits.len()).min(4);
    push_bits(&mut bits, 0, term);
    while !bits.len().is_multiple_of(8) {
        bits.push(false);
    }
    let mut data_cw: Vec<u8> = bits
        .chunks(8)
        .map(|chunk| chunk.iter().fold(0u8, |acc, &bit| (acc << 1) | u8::from(bit)))
        .collect();
    let pad_bytes = [0xECu8, 0x11u8];
    let mut pad_idx = 0usize;
    while data_cw.len() < spec.data_codewords {
        data_cw.push(pad_bytes[pad_idx % 2]);
        pad_idx += 1;
    }

    let block_data_len = spec.data_codewords / spec.blocks;
    let mut data_blocks = Vec::with_capacity(spec.blocks);
    let mut ec_blocks = Vec::with_capacity(spec.blocks);
    for b in 0..spec.blocks {
        let start = b * block_data_len;
        let end = (start + block_data_len).min(data_cw.len());
        let slice = &data_cw[start..end];
        data_blocks.push(slice.to_vec());
        ec_blocks.push(rs_remainder(slice, spec.ec_per_block));
    }

    let mut interleaved = Vec::with_capacity(spec.data_codewords + spec.blocks * spec.ec_per_block);
    for i in 0..block_data_len {
        for block in &data_blocks {
            if let Some(&b) = block.get(i) {
                interleaved.push(b);
            }
        }
    }
    for i in 0..spec.ec_per_block {
        for block in &ec_blocks {
            if let Some(&b) = block.get(i) {
                interleaved.push(b);
            }
        }
    }
    interleaved
}

fn gf_mul(mut a: u8, mut b: u8) -> u8 {
    let mut res = 0u8;
    for _ in 0..8 {
        if (b & 1) != 0 {
            res ^= a;
        }
        let carry = (a & 0x80) != 0;
        a <<= 1;
        if carry {
            a ^= 0x1D;
        }
        b >>= 1;
    }
    res
}

fn rs_generator(degree: usize) -> Vec<u8> {
    let mut poly = vec![1u8];
    let mut root = 1u8;
    for _ in 0..degree {
        let mut next = vec![0u8; poly.len() + 1];
        for (i, &coef) in poly.iter().enumerate() {
            next[i] ^= coef;
            next[i + 1] ^= gf_mul(coef, root);
        }
        poly = next;
        root = gf_mul(root, 2);
    }
    poly
}

fn rs_remainder(data: &[u8], ec_len: usize) -> Vec<u8> {
    let gen = rs_generator(ec_len);
    let mut rem = vec![0u8; ec_len];
    for &byte in data {
        let factor = byte ^ rem.first().copied().unwrap_or(0);
        rem.rotate_left(1);
        if let Some(last) = rem.last_mut() {
            *last = 0;
        }
        for (r, &g) in rem.iter_mut().zip(gen.iter().skip(1)) {
            *r ^= gf_mul(g, factor);
        }
    }
    rem
}

fn qr_format_bits_l_mask0() -> u16 {
    // EC Level L = 01, Mask 0 = 000 -> 5-bit payload 0b01000.
    let data: u16 = 0b01000;
    let mut rem = data << 10;
    for shift in (0..5).rev() {
        if (rem & (1 << (shift + 10))) != 0 {
            rem ^= 0x537 << shift;
        }
    }
    ((data << 10) | rem) ^ 0x5412
}

fn build_qr_matrix(codewords: &[u8], spec: &QrVersionSpec) -> Vec<Vec<bool>> {
    let n = spec.size;
    let mut modules = vec![vec![false; n]; n];
    let mut function = vec![vec![false; n]; n];

    let set_fn = |modules: &mut [Vec<bool>], function: &mut [Vec<bool>], r: usize, c: usize, dark: bool| {
        if let Some(row) = modules.get_mut(r) {
            if let Some(cell) = row.get_mut(c) {
                *cell = dark;
            }
        }
        if let Some(row) = function.get_mut(r) {
            if let Some(cell) = row.get_mut(c) {
                *cell = true;
            }
        }
    };

    // Place three finder patterns and their 1-module white separators.
    for (fr, fc) in [(0usize, 0usize), (0, n - 7), (n - 7, 0)] {
        for dr in -1i32..=7 {
            for dc in -1i32..=7 {
                let r = fr as i32 + dr;
                let c = fc as i32 + dc;
                if r < 0 || c < 0 || r >= n as i32 || c >= n as i32 {
                    continue;
                }
                let in_finder = (0..=6).contains(&dr) && (0..=6).contains(&dc);
                let dark = in_finder
                    && (dr == 0 || dr == 6 || dc == 0 || dc == 6 || ((2..=4).contains(&dr) && (2..=4).contains(&dc)));
                set_fn(&mut modules, &mut function, r as usize, c as usize, dark);
            }
        }
    }

    // Timing patterns.
    for i in 8..(n - 8) {
        let dark = i % 2 == 0;
        set_fn(&mut modules, &mut function, 6, i, dark);
        set_fn(&mut modules, &mut function, i, 6, dark);
    }

    // Alignment pattern for versions 2..=6.
    if let Some(center) = spec.align_center {
        for dr in -2i32..=2 {
            for dc in -2i32..=2 {
                let r = (center as i32 + dr) as usize;
                let c = (center as i32 + dc) as usize;
                let dark = dr.abs().max(dc.abs()) != 1;
                set_fn(&mut modules, &mut function, r, c, dark);
            }
        }
    }

    // Reserve format information strips and fixed dark module.
    for i in 0..9 {
        if i != 6 {
            set_fn(&mut modules, &mut function, 8, i, false);
            set_fn(&mut modules, &mut function, i, 8, false);
        }
    }
    for i in (n - 8)..n {
        set_fn(&mut modules, &mut function, 8, i, false);
        set_fn(&mut modules, &mut function, i, 8, false);
    }
    set_fn(&mut modules, &mut function, 4 * spec.version + 9, 8, true);

    // Place data bits in standard upward/downward 2-column zig-zag and apply mask 0.
    let mut bit_idx = 0usize;
    let total_bits = codewords.len() * 8;
    let mut col = n as i32 - 1;
    let mut upward = true;
    while col > 0 {
        if col == 6 {
            col -= 1;
        }
        for step in 0..n {
            let r = if upward { n - 1 - step } else { step };
            for dx in 0..2 {
                let c = (col - dx) as usize;
                if function.get(r).and_then(|row| row.get(c)).copied().unwrap_or(true) {
                    continue;
                }
                let bit = if bit_idx < total_bits {
                    let byte = codewords[bit_idx / 8];
                    let shift = 7 - (bit_idx % 8);
                    bit_idx += 1;
                    ((byte >> shift) & 1) == 1
                } else {
                    false
                };
                // Mask 0 flips modules where (r + c) % 2 == 0.
                let masked = bit ^ (r + c).is_multiple_of(2);
                if let Some(row) = modules.get_mut(r) {
                    if let Some(cell) = row.get_mut(c) {
                        *cell = masked;
                    }
                }
            }
        }
        col -= 2;
        upward = !upward;
    }

    // Write 15-bit format information into both copies.
    let fmt = qr_format_bits_l_mask0();
    let fmt_bit = |i: usize| ((fmt >> i) & 1) == 1;
    for i in 0..6 {
        set_fn(&mut modules, &mut function, 8, i, fmt_bit(14 - i));
    }
    set_fn(&mut modules, &mut function, 8, 7, fmt_bit(8));
    set_fn(&mut modules, &mut function, 8, 8, fmt_bit(7));
    set_fn(&mut modules, &mut function, 7, 8, fmt_bit(6));
    for i in 0..6 {
        set_fn(&mut modules, &mut function, 5 - i, 8, fmt_bit(5 - i));
    }
    for i in 0..8 {
        set_fn(&mut modules, &mut function, 8, n - 1 - i, fmt_bit(i));
    }
    for i in 0..7 {
        set_fn(&mut modules, &mut function, n - 1 - i, 8, fmt_bit(14 - i));
    }

    modules
}

#[cfg(test)]
mod tests {
    use super::*;
    use ff_core::{DataColumnMeta, DataRow, DataSourceKind};

    fn field(key: &str, kind: PlaceholderType, required: bool) -> TemplateField {
        TemplateField {
            key: key.into(),
            label: key.into(),
            kind,
            required,
            format: None,
            currency: None,
            max_chars: None,
            position: None,
        }
    }

    fn extract_pdf_text(pdf_bytes: &[u8]) -> String {
        let doc = Doc::open(pdf_bytes, None).expect("generated PDF should open");
        let mut out = String::new();
        for id in doc.page_ids() {
            let geo = doc.geo(id).expect("page geometry");
            let content = ff_pdf::walk::walk(&doc, id).expect("walk page");
            for run in ff_pdf::walk::runs(&content, &geo) {
                out.push_str(&run.text);
                out.push('\n');
            }
        }
        out
    }

    fn page_texts(pdf_bytes: &[u8]) -> Vec<String> {
        let doc = Doc::open(pdf_bytes, None).expect("generated PDF should open");
        doc.page_ids()
            .into_iter()
            .map(|id| {
                let geo = doc.geo(id).expect("page geometry");
                let content = ff_pdf::walk::walk(&doc, id).expect("walk page");
                ff_pdf::walk::runs(&content, &geo)
                    .into_iter()
                    .map(|r| r.text)
                    .collect::<Vec<_>>()
                    .join("\n")
            })
            .collect()
    }

    #[test]
    fn t01_short_and_multipage_letter_with_repeated_headers_and_no_clipped_values() {
        let long_reference = "REF-2026-EXTENDED-UNCLIPPED-VALUE-9988776655";
        let letter_template = DocumentTemplate {
            version: 1,
            name: "Notice".into(),
            body_markdown: "\
# Account Statement

Date: {{issued_on}}

Dear {{recipient}},

Reference: {{reference}}

Amount Due: {{amount}}

{{#if note}}
Note: {{note}}
{{/if}}

{{verify_qr}}

{{tracking_code}}
"
            .into(),
            fields: vec![
                field("recipient", PlaceholderType::Text, true),
                TemplateField {
                    format: Some("MMM DD, YYYY".into()),
                    ..field("issued_on", PlaceholderType::Date, true)
                },
                TemplateField {
                    max_chars: Some(16),
                    ..field("reference", PlaceholderType::Text, true)
                },
                TemplateField {
                    currency: Some("USD".into()),
                    format: Some("0.00".into()),
                    ..field("amount", PlaceholderType::Currency, true)
                },
                field("note", PlaceholderType::Text, false),
                field("verify_qr", PlaceholderType::Qr, false),
                field("tracking_code", PlaceholderType::Barcode, false),
            ],
            paper_mm: [210.0, 297.0],
            margin_mm: 20.0,
            page_numbers: true,
            filename_pattern: "Statement - {{recipient}}".into(),
        };

        let letter_record = TemplateRecord {
            source_row: 1,
            values: BTreeMap::from([
                ("recipient".into(), "Ada Lovelace".into()),
                ("issued_on".into(), "2026-04-15".into()),
                ("reference".into(), long_reference.into()),
                ("amount".into(), "1234.5".into()),
                ("note".into(), "Thank you for your prompt payment.".into()),
                ("verify_qr".into(), "https://example.invalid/verify/1234".into()),
                ("tracking_code".into(), "INV-2026-0001".into()),
            ]),
            lists: BTreeMap::new(),
        };

        let assets = BTreeMap::new();
        let previews = preview_batch(&letter_template, std::slice::from_ref(&letter_record), &assets);
        assert_eq!(previews.len(), 1);
        assert!(previews[0].valid);
        assert_eq!(previews[0].overflow_fields, vec!["reference".to_owned()]);

        let short_report = generate_batch(
            &letter_template,
            std::slice::from_ref(&letter_record),
            &assets,
            false,
            None,
        )
        .expect("short letter generation should succeed");
        assert_eq!(short_report.outputs.len(), 1);
        assert_eq!(short_report.outputs[0].pages, 1);
        let short_text = extract_pdf_text(&short_report.outputs[0].pdf_bytes);
        assert!(short_text.contains("Apr 15, 2026"));
        assert!(short_text.contains("$1,234.50"));
        assert!(
            short_text.contains(long_reference),
            "long value must not be silently clipped"
        );

        // Multipage invoice with 60 repeated line items.
        let invoice_template = DocumentTemplate {
            version: 1,
            name: "Invoice".into(),
            body_markdown: "\
# Invoice {{invoice_no}}

Customer: {{customer}}

| Line Item Description | Qty | Line Total |
| --- | ---: | ---: |
{{#each items}}
| {{description}} | {{qty}} | {{line_total}} |
{{/each}}
"
            .into(),
            fields: vec![
                field("invoice_no", PlaceholderType::Text, true),
                field("customer", PlaceholderType::Text, true),
                TemplateField {
                    currency: Some("EUR".into()),
                    format: Some("0.00".into()),
                    ..field("line_total", PlaceholderType::Currency, false)
                },
            ],
            paper_mm: [210.0, 297.0],
            margin_mm: 20.0,
            page_numbers: true,
            filename_pattern: "Invoice - {{invoice_no}}".into(),
        };

        let items: Vec<BTreeMap<String, String>> = (1..=60)
            .map(|i| {
                BTreeMap::from([
                    ("description".into(), format!("Consulting milestone #{i:02}")),
                    ("qty".into(), "1".into()),
                    ("line_total".into(), format!("{}.00", i * 10)),
                ])
            })
            .collect();
        let invoice_record = TemplateRecord {
            source_row: 1,
            values: BTreeMap::from([
                ("invoice_no".into(), "INV-9001".into()),
                ("customer".into(), "Grace Hopper".into()),
            ]),
            lists: BTreeMap::from([("items".into(), items)]),
        };

        let invoice_report = generate_batch(
            &invoice_template,
            std::slice::from_ref(&invoice_record),
            &assets,
            false,
            None,
        )
        .expect("multipage invoice generation should succeed");
        assert_eq!(invoice_report.outputs.len(), 1);
        let doc = Doc::open(&invoice_report.outputs[0].pdf_bytes, None).expect("open multipage PDF");
        assert!(
            doc.page_ids().len() > 1,
            "60 table rows must span multiple pages, got {}",
            doc.page_ids().len()
        );
        let pages = page_texts(&invoice_report.outputs[0].pdf_bytes);
        let header_pages = pages.iter().filter(|p| p.contains("Line Item Description")).count();
        assert!(
            header_pages > 1,
            "table header should repeat across multipage invoice pages, found on {header_pages} page(s)"
        );
        let full_text = pages.join("\n");
        assert!(full_text.contains("Consulting milestone #01"));
        assert!(full_text.contains("Consulting milestone #60"));
    }

    #[test]
    fn t02_bad_row_stays_actionable_while_valid_rtl_and_bengali_records_generate() {
        let template = DocumentTemplate {
            version: 1,
            name: "Multilingual Notice".into(),
            body_markdown: "\
# {{title}}

{{greeting}}

Account: {{account_id}}
"
            .into(),
            fields: vec![
                field("title", PlaceholderType::Text, true),
                field("greeting", PlaceholderType::Text, true),
                field("account_id", PlaceholderType::Text, true),
            ],
            paper_mm: [210.0, 297.0],
            margin_mm: 20.0,
            page_numbers: false,
            filename_pattern: "Notice - {{account_id}}".into(),
        };

        let table = DataTable {
            source_name: "recipients.csv".into(),
            source_kind: DataSourceKind::Csv,
            sheet_name: None,
            available_sheets: vec![],
            delimiter: Some(','),
            encoding: "utf-8".into(),
            date_convention: "ymd".into(),
            headers: vec!["DocTitle".into(), "Message".into(), "AccountCode".into()],
            columns: vec![
                DataColumnMeta {
                    index: 0,
                    name: "DocTitle".into(),
                    inferred: ff_core::DataCellType::Text,
                    empty_count: 0,
                    has_leading_zeros: false,
                    has_long_digits: false,
                },
                DataColumnMeta {
                    index: 1,
                    name: "Message".into(),
                    inferred: ff_core::DataCellType::Text,
                    empty_count: 1,
                    has_leading_zeros: false,
                    has_long_digits: false,
                },
                DataColumnMeta {
                    index: 2,
                    name: "AccountCode".into(),
                    inferred: ff_core::DataCellType::Text,
                    empty_count: 0,
                    has_leading_zeros: true,
                    has_long_digits: false,
                },
            ],
            rows: vec![
                DataRow {
                    source_row: 2,
                    cells: vec!["Arabic Notice".into(), "مرحبا بالعالم".into(), "001".into()],
                    formulas: vec![],
                    doubtful: vec![],
                },
                DataRow {
                    source_row: 3,
                    cells: vec!["Missing Row".into(), "".into(), "002".into()],
                    formulas: vec![],
                    doubtful: vec![],
                },
                DataRow {
                    source_row: 4,
                    cells: vec!["Bengali Notice".into(), "বাংলা নথি".into(), "003".into()],
                    formulas: vec![],
                    doubtful: vec![],
                },
            ],
            warnings: vec![],
        };

        let mapping = BTreeMap::from([
            ("DocTitle".into(), "title".into()),
            ("Message".into(), "greeting".into()),
            ("AccountCode".into(), "account_id".into()),
        ]);
        let records = map_table_to_records(&table, &mapping);
        assert_eq!(records.len(), 3);

        let assets = BTreeMap::new();
        let previews = preview_batch(&template, &records, &assets);
        assert_eq!(previews.len(), 3);
        assert!(previews[0].valid);
        assert!(!previews[1].valid);
        assert_eq!(previews[1].source_row, 3);
        assert_eq!(previews[1].missing_fields, vec!["greeting".to_owned()]);
        assert!(previews[2].valid);

        let report = generate_batch(&template, &records, &assets, true, None)
            .expect("batch with one bad row should still produce valid rows");
        assert_eq!(report.outputs.len(), 2);
        assert_eq!(report.failed.len(), 1);
        assert_eq!(report.failed[0].row_index, 1);
        assert_eq!(report.failed[0].missing_fields, vec!["greeting".to_owned()]);

        for out in &report.outputs {
            let doc = Doc::open(&out.pdf_bytes, None).expect("valid output PDF");
            assert!(!doc.page_ids().is_empty());
        }
        let combined = report.combined_pdf.expect("combined PDF requested");
        let combined_doc = Doc::open(&combined, None).expect("open combined PDF");
        let expected_pages: usize = report.outputs.iter().map(|o| o.pages).sum();
        assert_eq!(combined_doc.page_ids().len(), expected_pages);
    }

    #[test]
    fn t03_identical_display_names_get_distinct_files_with_zero_cross_record_leakage_and_failure_rerun() {
        let template = DocumentTemplate {
            version: 1,
            name: "Letter".into(),
            body_markdown: "\
# Confidential Notice

Recipient: {{name}}

Token: {{secret_token}}
"
            .into(),
            fields: vec![
                field("name", PlaceholderType::Text, true),
                field("secret_token", PlaceholderType::Text, true),
            ],
            paper_mm: [210.0, 297.0],
            margin_mm: 20.0,
            page_numbers: false,
            filename_pattern: "Letter - {{name}}".into(),
        };

        let mut records = vec![
            TemplateRecord {
                source_row: 1,
                values: BTreeMap::from([
                    ("name".into(), "Alex Morgan".into()),
                    ("secret_token".into(), "TOKEN-ALPHA".into()),
                ]),
                lists: BTreeMap::new(),
            },
            TemplateRecord {
                source_row: 2,
                values: BTreeMap::from([
                    ("name".into(), "Alex Morgan".into()),
                    ("secret_token".into(), "TOKEN-BETA".into()),
                ]),
                lists: BTreeMap::new(),
            },
            TemplateRecord {
                source_row: 3,
                values: BTreeMap::from([("name".into(), "Alex Morgan".into())]),
                lists: BTreeMap::new(),
            },
        ];

        let assets = BTreeMap::new();
        let report = generate_batch(&template, &records, &assets, false, None).expect("batch should run");
        assert_eq!(report.outputs.len(), 2);
        assert_eq!(report.failed.len(), 1);
        assert_eq!(report.failed[0].row_index, 2);

        assert_eq!(report.outputs[0].filename, "Letter - Alex Morgan.pdf");
        assert_eq!(report.outputs[1].filename, "Letter - Alex Morgan (2).pdf");
        assert_ne!(report.outputs[0].filename, report.outputs[1].filename);

        let text_0 = extract_pdf_text(&report.outputs[0].pdf_bytes);
        let text_1 = extract_pdf_text(&report.outputs[1].pdf_bytes);
        assert!(text_0.contains("TOKEN-ALPHA"));
        assert!(!text_0.contains("TOKEN-BETA"));
        assert!(text_1.contains("TOKEN-BETA"));
        assert!(!text_1.contains("TOKEN-ALPHA"));

        // Confirm no automatic author or application branding was added.
        let doc_0 = Doc::open(&report.outputs[0].pdf_bytes, None).expect("open PDF 0");
        let info_0 = ff_pdf::inspect::info(&doc_0).expect("inspect PDF 0");
        assert!(info_0.author.is_none());
        assert!(!text_0.contains("QuireHut"));

        // Fix the failed row and rerun only that row index.
        records[2].values.insert("secret_token".into(), "TOKEN-GAMMA".into());
        let rerun = generate_batch(&template, &records, &assets, false, Some(&[2])).expect("failure rerun");
        assert_eq!(rerun.outputs.len(), 1);
        assert!(rerun.failed.is_empty());
        assert_eq!(rerun.outputs[0].row_index, 2);
        assert_eq!(rerun.outputs[0].filename, "Letter - Alex Morgan (3).pdf");
        let text_2 = extract_pdf_text(&rerun.outputs[0].pdf_bytes);
        assert!(text_2.contains("TOKEN-GAMMA"));
        assert!(!text_2.contains("TOKEN-ALPHA"));
        assert!(!text_2.contains("TOKEN-BETA"));
    }

    #[test]
    fn rejects_scripts_and_code_execution_tags() {
        let base = DocumentTemplate {
            version: 1,
            name: "Safe".into(),
            body_markdown: String::new(),
            fields: vec![],
            paper_mm: [210.0, 297.0],
            margin_mm: 20.0,
            page_numbers: false,
            filename_pattern: "out".into(),
        };
        let rec = TemplateRecord::default();
        let assets = BTreeMap::new();

        for bad in [
            "<script>alert(1)</script>",
            "Hello {{eval(1 + 1)}}",
            "Hello {{function() { return 1 }}}",
            "Hello {{x => x + 1}}",
        ] {
            let mut tpl = base.clone();
            tpl.body_markdown = bad.into();
            assert!(render_markdown(&tpl, &rec, &assets).is_err(), "should reject: {bad}");
        }
    }

    #[test]
    fn code128_table_and_missing_image_and_font_fallback_checks() {
        for (idx, runs) in CODE128_PATTERNS.iter().enumerate() {
            let sum: u8 = runs.iter().sum();
            assert_eq!(sum, 11, "Code 128 pattern {idx} must total 11 modules");
        }
        let template = DocumentTemplate {
            version: 1,
            name: "AssetCheck".into(),
            body_markdown: "{{logo}}\n\n{{text}}".into(),
            fields: vec![
                field("logo", PlaceholderType::Image, false),
                field("text", PlaceholderType::Text, true),
            ],
            paper_mm: [210.0, 297.0],
            margin_mm: 20.0,
            page_numbers: false,
            filename_pattern: "check".into(),
        };
        let rec = TemplateRecord {
            source_row: 1,
            values: BTreeMap::from([
                ("logo".into(), "missing-logo.png".into()),
                ("text".into(), "汉字".into()),
            ]),
            lists: BTreeMap::new(),
        };
        let draft = render_markdown(&template, &rec, &BTreeMap::new()).expect("render draft");
        assert_eq!(draft.missing_images, vec!["missing-logo.png".to_owned()]);
        assert!(!draft.font_warnings.is_empty());
    }
}
