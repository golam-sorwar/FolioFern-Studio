//! Lossless table import for Data Studio.
//! CSV, TSV and XLSX keep leading zeros, long digit IDs and quoted newlines.
//! JSON, XML, HTML and Markdown use the readers in `sources`.
//! Formulas are never evaluated and external workbook links are never followed.
use super::dates::parse_date;
use super::sources::{import_html_tables_with_options, import_json, import_markdown_tables_with_options, import_xml};
use ff_core::{
    DataCellType, DataColumnMeta, DataImportOptions, DataRow, DataSourceKind, DataTable, FfError, Result, Warning,
};
use roxmltree::{Document, Node};
use std::{
    collections::{HashMap, HashSet},
    io::Read,
};

const MAX_INPUT_BYTES: usize = 256 << 20;
const MAX_PART_BYTES: u64 = 256 << 20;
const MAX_COLUMNS: usize = 2_000;
const MAX_ROWS: usize = 1_000_000;
const MAX_CELLS: usize = 5_000_000;
const MAX_SHARED_STRINGS: usize = 5_000_000;
const MAX_CELL_BYTES: usize = 10 << 20;

/// Windows-1252 mapping for bytes `0x80..=0x9F`. Undefined slots keep their Latin-1 code point.
const CP1252_HIGH: [char; 32] = [
    '\u{20AC}', '\u{0081}', '\u{201A}', '\u{0192}', '\u{201E}', '\u{2026}', '\u{2020}', '\u{2021}', '\u{02C6}',
    '\u{2030}', '\u{0160}', '\u{2039}', '\u{0152}', '\u{008D}', '\u{017D}', '\u{008F}', '\u{0090}', '\u{2018}',
    '\u{2019}', '\u{201C}', '\u{201D}', '\u{2022}', '\u{2013}', '\u{2014}', '\u{02DC}', '\u{2122}', '\u{0161}',
    '\u{203A}', '\u{0153}', '\u{009D}', '\u{017E}', '\u{0178}',
];

type Zip<'a> = zip::ZipArchive<std::io::Cursor<&'a [u8]>>;

struct ParsedRow {
    source_row: usize,
    cells: Vec<String>,
    formulas: Vec<Option<String>>,
    doubtful: Vec<usize>,
}

struct WorksheetData {
    rows: Vec<ParsedRow>,
    formula_count: usize,
    error_cell_count: usize,
    external_formula_ref: bool,
}

struct TableMeta<'a> {
    source_name: &'a str,
    source_kind: DataSourceKind,
    sheet_name: Option<String>,
    available_sheets: Vec<String>,
    delimiter: Option<char>,
    encoding: String,
    date_convention: String,
}

/// Imports a table from bytes. The extension chooses the reader.
/// CSV, TSV and XLSX preserve leading zeros, long digit IDs, quoted newlines and Unicode.
/// JSON, XML, HTML and Markdown use the same readers as the library calls.
pub fn import_bytes(bytes: &[u8], file_name: &str, options: &DataImportOptions) -> Result<DataTable> {
    if bytes.len() > MAX_INPUT_BYTES {
        return Err(FfError::invalid(
            "this data file is too large; split it into smaller files",
        ));
    }
    let ext = file_extension(file_name);
    match ext.as_deref() {
        Some("json") => return import_json(bytes, file_name, options),
        Some("xml") => return import_xml(bytes, file_name, options),
        Some("html" | "htm") => return import_html_tables_with_options(bytes, file_name, 0, options),
        Some("md" | "markdown" | "mdown" | "mkd") => {
            return import_markdown_tables_with_options(bytes, file_name, 0, options)
        }
        _ => {}
    }
    let is_zip_magic = bytes.starts_with(b"PK\x03\x04") || bytes.starts_with(b"PK\x05\x06");
    if matches!(ext.as_deref(), Some("xlsx" | "xlsm"))
        || (is_zip_magic && !matches!(ext.as_deref(), Some("csv" | "tsv" | "tab" | "txt")))
    {
        return import_xlsx(bytes, file_name, options);
    }
    import_delimited(bytes, file_name, ext.as_deref(), options)
}

fn file_extension(name: &str) -> Option<String> {
    let base = name.rsplit(['/', '\\']).next().unwrap_or(name);
    let (_, ext) = base.rsplit_once('.')?;
    Some(ext.to_ascii_lowercase())
}

// ---- CSV / TSV decoding and RFC-4180 parsing ----

fn decode_text(bytes: &[u8], requested: Option<&str>, warnings: &mut Vec<Warning>) -> Result<(String, String)> {
    if let Some(enc) = requested {
        let norm = enc.trim().to_ascii_lowercase();
        return match norm.as_str() {
            "utf-8" | "utf8" | "utf-8-bom" => {
                let (slice, label) = match bytes.strip_prefix(&[0xEF, 0xBB, 0xBF]) {
                    Some(rest) => (rest, "utf-8-bom"),
                    None => (bytes, "utf-8"),
                };
                let text = std::str::from_utf8(slice).map_err(|_| FfError::damaged("the file is not valid UTF-8"))?;
                Ok((text.to_owned(), label.into()))
            }
            "utf-16le" | "utf16le" => {
                let slice = bytes.strip_prefix(&[0xFF, 0xFE]).unwrap_or(bytes);
                Ok((decode_utf16(slice, true, warnings), "utf-16le".into()))
            }
            "utf-16be" | "utf16be" => {
                let slice = bytes.strip_prefix(&[0xFE, 0xFF]).unwrap_or(bytes);
                Ok((decode_utf16(slice, false, warnings), "utf-16be".into()))
            }
            "windows-1252" | "cp1252" => Ok((decode_cp1252(bytes), "windows-1252".into())),
            "latin-1" | "latin1" | "iso-8859-1" => Ok((decode_latin1(bytes), "iso-8859-1".into())),
            _ => Err(FfError::unsupported(format!("text encoding \"{enc}\""))),
        };
    }

    if let Some(rest) = bytes.strip_prefix(&[0xEF, 0xBB, 0xBF]) {
        if let Ok(text) = std::str::from_utf8(rest) {
            return Ok((text.to_owned(), "utf-8-bom".into()));
        }
        warnings.push(Warning::new(
            "encoding_fallback",
            "UTF-8 BOM was followed by invalid UTF-8 bytes; decoded as Windows-1252.",
        ));
        return Ok((decode_cp1252(rest), "windows-1252".into()));
    }
    if let Some(rest) = bytes.strip_prefix(&[0xFF, 0xFE]) {
        return Ok((decode_utf16(rest, true, warnings), "utf-16le".into()));
    }
    if let Some(rest) = bytes.strip_prefix(&[0xFE, 0xFF]) {
        return Ok((decode_utf16(rest, false, warnings), "utf-16be".into()));
    }
    if let Ok(text) = std::str::from_utf8(bytes) {
        return Ok((text.to_owned(), "utf-8".into()));
    }
    warnings.push(Warning::new(
        "encoding_fallback",
        "Input was not valid UTF-8; decoded as Windows-1252.",
    ));
    Ok((decode_cp1252(bytes), "windows-1252".into()))
}

fn decode_utf16(bytes: &[u8], little_endian: bool, warnings: &mut Vec<Warning>) -> String {
    let (chunks, rest) = bytes.as_chunks::<2>();
    let mut had_error = !rest.is_empty();
    let units = chunks.iter().map(|pair| {
        if little_endian {
            u16::from_le_bytes(*pair)
        } else {
            u16::from_be_bytes(*pair)
        }
    });
    let mut out = String::with_capacity(bytes.len() / 2);
    for ch in char::decode_utf16(units) {
        match ch {
            Ok(c) => out.push(c),
            Err(_) => {
                had_error = true;
                out.push('\u{FFFD}');
            }
        }
    }
    if had_error {
        warnings.push(Warning::new(
            "encoding_lossy",
            "Malformed UTF-16 code units were replaced with the replacement character.",
        ));
    }
    out
}

fn decode_cp1252(bytes: &[u8]) -> String {
    let mut out = String::with_capacity(bytes.len());
    for &b in bytes {
        let ch = if (0x80..=0x9F).contains(&b) {
            CP1252_HIGH[(b - 0x80) as usize]
        } else {
            b as char
        };
        out.push(ch);
    }
    out
}

fn decode_latin1(bytes: &[u8]) -> String {
    let mut out = String::with_capacity(bytes.len());
    for &b in bytes {
        out.push(b as char);
    }
    out
}

fn detect_delimiter(text: &str, ext: Option<&str>) -> char {
    if matches!(ext, Some("tsv" | "tab")) {
        return '\t';
    }
    let candidates = [',', '\t', ';', '|'];
    let mut best_delim = ',';
    let mut best_score: (usize, usize, usize) = (0, 0, 0);
    for &delim in &candidates {
        let Ok((rows, _)) = parse_csv_records(text, delim, Some(20)) else {
            continue;
        };
        if rows.is_empty() {
            continue;
        }
        let mut freq: HashMap<usize, usize> = HashMap::new();
        for r in &rows {
            *freq.entry(r.cells.len()).or_insert(0) += 1;
        }
        let (mode_cols, mode_rows) = freq
            .into_iter()
            .filter(|(cols, _)| *cols >= 2)
            .max_by_key(|(cols, count)| (*count, *cols))
            .unwrap_or((0, 0));
        if mode_cols < 2 {
            continue;
        }
        // Prefer the delimiter that consistently splits the most sample rows into >= 2 columns.
        let consistent_ratio = (mode_rows * 100) / rows.len();
        let score = (consistent_ratio, mode_rows, mode_cols);
        if score > best_score {
            best_score = score;
            best_delim = delim;
        }
    }
    best_delim
}

fn parse_csv_records(text: &str, delimiter: char, max_records: Option<usize>) -> Result<(Vec<ParsedRow>, bool)> {
    let mut rows = Vec::new();
    let mut chars = text.chars().peekable();
    let mut line_no: usize = 1;
    let mut total_cells: usize = 0;
    let mut unclosed_quote = false;

    while let Some(&first) = chars.peek() {
        if max_records.is_some_and(|limit| rows.len() >= limit) {
            break;
        }
        // Skip completely empty lines while preserving exact 1-based physical line numbers.
        if first == '\r' {
            chars.next();
            if chars.peek() == Some(&'\n') {
                chars.next();
            }
            line_no += 1;
            continue;
        }
        if first == '\n' {
            chars.next();
            line_no += 1;
            continue;
        }

        let start_line = line_no;
        let mut cells: Vec<String> = Vec::new();
        loop {
            if cells.len() >= MAX_COLUMNS {
                return Err(FfError::invalid("this file has too many columns"));
            }
            let mut field = String::new();
            if chars.peek() == Some(&'"') {
                chars.next();
                loop {
                    match chars.next() {
                        Some('"') => {
                            if chars.peek() == Some(&'"') {
                                chars.next();
                                push_cell_char(&mut field, '"')?;
                            } else {
                                break;
                            }
                        }
                        Some('\r') => {
                            if chars.peek() == Some(&'\n') {
                                chars.next();
                                push_cell_char(&mut field, '\r')?;
                                push_cell_char(&mut field, '\n')?;
                            } else {
                                push_cell_char(&mut field, '\r')?;
                            }
                            line_no += 1;
                        }
                        Some('\n') => {
                            push_cell_char(&mut field, '\n')?;
                            line_no += 1;
                        }
                        Some(c) => push_cell_char(&mut field, c)?,
                        None => {
                            unclosed_quote = true;
                            break;
                        }
                    }
                }
                // Consume any trailing characters between closing quote and delimiter/EOL.
                while let Some(&c) = chars.peek() {
                    if c == delimiter || c == '\r' || c == '\n' {
                        break;
                    }
                    chars.next();
                }
            } else {
                while let Some(&c) = chars.peek() {
                    if c == delimiter || c == '\r' || c == '\n' {
                        break;
                    }
                    chars.next();
                    push_cell_char(&mut field, c)?;
                }
            }

            cells.push(field);
            total_cells += 1;
            if total_cells > MAX_CELLS {
                return Err(FfError::invalid(
                    "this file has too many cells; split it into smaller files",
                ));
            }

            match chars.peek().copied() {
                Some(c) if c == delimiter => {
                    chars.next();
                }
                Some('\r') => {
                    chars.next();
                    if chars.peek() == Some(&'\n') {
                        chars.next();
                    }
                    line_no += 1;
                    break;
                }
                Some('\n') => {
                    chars.next();
                    line_no += 1;
                    break;
                }
                _ => break,
            }
        }

        if rows.len() >= MAX_ROWS {
            return Err(FfError::invalid(
                "this file has too many rows; split it into smaller files",
            ));
        }
        rows.push(ParsedRow {
            source_row: start_line,
            cells,
            formulas: Vec::new(),
            doubtful: Vec::new(),
        });
    }

    Ok((rows, unclosed_quote))
}

fn push_cell_char(field: &mut String, ch: char) -> Result<()> {
    if field.len() + ch.len_utf8() > MAX_CELL_BYTES {
        return Err(FfError::invalid("a single cell exceeds the safe size limit"));
    }
    field.push(ch);
    Ok(())
}

fn import_delimited(
    bytes: &[u8],
    file_name: &str,
    ext: Option<&str>,
    options: &DataImportOptions,
) -> Result<DataTable> {
    let mut warnings = Vec::new();
    let (text, encoding) = decode_text(bytes, options.encoding.as_deref(), &mut warnings)?;
    let delimiter = options.delimiter.unwrap_or_else(|| detect_delimiter(&text, ext));
    let source_kind = match ext {
        Some("tsv" | "tab") => DataSourceKind::Tsv,
        Some("csv") => DataSourceKind::Csv,
        _ if delimiter == '\t' => DataSourceKind::Tsv,
        _ => DataSourceKind::Csv,
    };
    let (parsed, unclosed_quote) = parse_csv_records(&text, delimiter, None)?;
    if unclosed_quote {
        warnings.push(Warning::new(
            "unclosed_quote",
            "A quoted field reached the end of the file without a closing quote.",
        ));
    }
    let date_convention = options.date_convention.clone().unwrap_or_else(|| "ymd".into());
    build_table(
        TableMeta {
            source_name: file_name,
            source_kind,
            sheet_name: None,
            available_sheets: Vec::new(),
            delimiter: Some(delimiter),
            encoding,
            date_convention,
        },
        parsed,
        options,
        warnings,
    )
}

// ---- XLSX parsing ----

fn bad_xlsx() -> FfError {
    FfError::damaged("the workbook is damaged")
}

fn read_zip_part(z: &mut Zip<'_>, name: &str) -> Result<Option<String>> {
    let Ok(f) = z.by_name(name) else {
        return Ok(None);
    };
    if f.size() > MAX_PART_BYTES {
        return Err(FfError::invalid(
            "this workbook is too large; split it into smaller ones",
        ));
    }
    let mut s = String::new();
    // Bounded read guards against lying ZIP uncompressed sizes.
    f.take(MAX_PART_BYTES + 1)
        .read_to_string(&mut s)
        .map_err(|_| bad_xlsx())?;
    if s.len() as u64 > MAX_PART_BYTES {
        return Err(FfError::invalid(
            "this workbook is too large; split it into smaller ones",
        ));
    }
    Ok(Some(s))
}

fn xml_kids<'a>(n: Node<'a, 'a>, name: &'static str) -> impl Iterator<Item = Node<'a, 'a>> {
    n.descendants().filter(move |c| c.tag_name().name() == name)
}

fn xml_attr<'a>(n: Node<'a, '_>, name: &str) -> Option<&'a str> {
    n.attributes().find(|a| a.name() == name).map(|a| a.value())
}

fn xml_text_runs(n: Node<'_, '_>) -> String {
    n.descendants()
        .filter(|t| t.tag_name().name() == "t" && !t.ancestors().any(|a| a.tag_name().name() == "rPh"))
        .filter_map(|t| t.text())
        .collect()
}

fn normalize_zip_target(target: &str) -> Option<String> {
    let trimmed = target.trim();
    if trimmed.contains("..") {
        return None;
    }
    if let Some(rest) = trimmed.strip_prefix('/') {
        Some(rest.to_owned())
    } else if trimmed.starts_with("xl/") {
        Some(trimmed.to_owned())
    } else {
        let cleaned = trimmed.strip_prefix("./").unwrap_or(trimmed);
        Some(format!("xl/{cleaned}"))
    }
}

#[derive(Clone, Copy, Default)]
enum CellStyle {
    #[default]
    Number,
    Date,
    Money(&'static str),
    UnclearCurrency,
}

fn currency_style(code: &str) -> CellStyle {
    let mut currency = None;
    for section in code.split(';').take(3) {
        let mut chars = section.chars().peekable();
        while let Some(c) = chars.next() {
            if c == '[' && chars.peek() == Some(&'$') {
                // In [$€-407] the first dollar introduces a format. [$-409] is only a locale.
                chars.next();
                continue;
            }
            if matches!(c, '_' | '*') {
                chars.next();
                continue;
            }
            if let Some((_, name)) = super::reconcile::CURRENCY_SIGNS.iter().find(|(sign, _)| *sign == c) {
                if currency.is_some_and(|prev| prev != *name) {
                    return CellStyle::UnclearCurrency;
                }
                currency = Some(*name);
            }
        }
        for word in section.split(|c: char| !c.is_ascii_alphabetic()) {
            if let Some(code) = super::reconcile::iso_code(word) {
                if currency.is_some_and(|prev| prev != code) {
                    return CellStyle::UnclearCurrency;
                }
                currency = Some(code);
            }
        }
    }
    currency.map_or(CellStyle::Number, CellStyle::Money)
}

fn parse_styles(styles: &str) -> Result<Vec<CellStyle>> {
    let doc = Document::parse(styles).map_err(|_| bad_xlsx())?;
    let custom: HashMap<&str, CellStyle> = xml_kids(doc.root(), "numFmt")
        .filter_map(|n| {
            let mut plain = String::new();
            let mut quoted = false;
            let mut bracket = false;
            let mut skip = false;
            let code = xml_attr(n, "formatCode")?;
            for c in code.chars() {
                match c {
                    _ if skip => skip = false,
                    '\\' | '_' | '*' => skip = true,
                    '"' => quoted = !quoted,
                    '[' if !quoted => bracket = true,
                    ']' if !quoted => bracket = false,
                    c if !quoted && !bracket => plain.push(c.to_ascii_lowercase()),
                    _ => {}
                }
            }
            let first = plain.split(';').next().unwrap_or("");
            let is_date = first.contains(['y', 'd', 'h', 's']) || first.contains("mm");
            let style = match currency_style(code) {
                CellStyle::Number if is_date => CellStyle::Date,
                style => style,
            };
            Some((xml_attr(n, "numFmtId")?, style))
        })
        .collect();
    Ok(xml_kids(doc.root(), "cellXfs")
        .flat_map(|x| x.children().filter(|c| c.tag_name().name() == "xf"))
        .map(|xf| {
            let id = xml_attr(xf, "numFmtId").unwrap_or("0");
            custom.get(id).copied().unwrap_or_else(|| match id.parse::<u32>() {
                Ok(14..=22 | 27..=36 | 45..=47 | 50..=58) => CellStyle::Date,
                Ok(5..=8 | 42 | 44) => CellStyle::UnclearCurrency,
                _ => CellStyle::Number,
            })
        })
        .collect())
}

fn civil_from_days(z: i64) -> (i64, i64, i64) {
    let z = z + 719_468;
    let era = z.div_euclid(146_097);
    let e = z.rem_euclid(146_097);
    let y = (e - e / 1460 + e / 36_524 - e / 146_096) / 365;
    let d = e - (365 * y + y / 4 - y / 100);
    let m = (5 * d + 2) / 153;
    let month = if m < 10 { m + 3 } else { m - 9 };
    (y + era * 400 + i64::from(month <= 2), month, d - (153 * m + 2) / 5 + 1)
}

fn excel_serial_to_date(v: f64, from_1904: bool) -> Option<String> {
    if !(0.0..2_958_466.0).contains(&v) {
        return None;
    }
    let mut secs = (v.fract() * 86_400.0).round() as i64;
    let mut days = v.trunc() as i64;
    if secs == 86_400 {
        secs = 0;
        days += 1;
    }
    let fmt_time = || {
        let (h, m, s) = (secs / 3600, secs / 60 % 60, secs % 60);
        if s == 0 {
            format!("{h:02}:{m:02}")
        } else {
            format!("{h:02}:{m:02}:{s:02}")
        }
    };
    if days == 0 && !from_1904 {
        return Some(fmt_time());
    }
    // Excel's fictitious leap day must not compare equal to 28 February.
    if !from_1904 && days == 60 {
        return None;
    }
    let base = if from_1904 {
        -24_107
    } else if days < 60 {
        -25_568
    } else {
        -25_569
    };
    let (y, m, d) = civil_from_days(days + base);
    let date = format!("{y:04}-{m:02}-{d:02}");
    Some(if secs == 0 {
        date
    } else {
        format!("{date} {}", fmt_time())
    })
}

fn parse_cell_column(cell_ref: &str) -> Option<usize> {
    let mut n = 0usize;
    let mut count = 0usize;
    for b in cell_ref.bytes().take_while(u8::is_ascii_alphabetic) {
        n = n
            .checked_mul(26)?
            .checked_add((b.to_ascii_uppercase() - b'A') as usize + 1)?;
        count += 1;
    }
    if count == 0 {
        return None;
    }
    n.checked_sub(1).filter(|&idx| idx < MAX_COLUMNS)
}

/// Keeps integer IDs, leading zeros and exact decimals intact, while cleaning classic
/// 17-digit IEEE-754 binary noise written by spreadsheet engines (e.g. `1.1000000000000001`).
fn format_xlsx_numeric(raw: &str) -> String {
    let s = raw.trim();
    if s.is_empty() {
        return String::new();
    }
    let unsigned = s.strip_prefix(['-', '+']).unwrap_or(s);
    if unsigned.bytes().all(|b| b.is_ascii_digit()) {
        return s.to_owned();
    }
    let Some((whole_part, frac_part)) = unsigned.split_once('.') else {
        return s.to_owned();
    };
    if !whole_part.bytes().all(|b| b.is_ascii_digit()) || !frac_part.bytes().all(|b| b.is_ascii_digit()) {
        return s.to_owned();
    }
    let total_digits = whole_part.len() + frac_part.len();
    let looks_like_f64_noise = total_digits >= 16 && (frac_part.contains("00000") || frac_part.contains("99999"));
    if !looks_like_f64_noise {
        return s.to_owned();
    }
    let Ok(v) = s.parse::<f64>() else {
        return s.to_owned();
    };
    if !v.is_finite() || v.abs() >= 1e15 || (v != 0.0 && v.abs() < 1e-9) {
        return s.to_owned();
    }
    let whole_digits = if v.abs() < 1.0 { 0 } else { v.abs().log10() as usize + 1 };
    let formatted = format!("{v:.*}", 15 - whole_digits.min(15));
    if formatted.contains('.') {
        formatted.trim_end_matches('0').trim_end_matches('.').into()
    } else {
        formatted
    }
}

fn import_xlsx(bytes: &[u8], file_name: &str, options: &DataImportOptions) -> Result<DataTable> {
    let mut z = zip::ZipArchive::new(std::io::Cursor::new(bytes)).map_err(|_| bad_xlsx())?;
    let mut warnings = Vec::new();
    let mut has_external_links = false;

    for i in 0..z.len() {
        if z.by_index(i)
            .is_ok_and(|f| f.name().is_ok_and(|n| n.starts_with("xl/externalLinks/")))
        {
            has_external_links = true;
            break;
        }
    }

    let book_xml = read_zip_part(&mut z, "xl/workbook.xml")?
        .ok_or_else(|| FfError::unsupported("this file is not a valid XLSX workbook"))?;
    let book_doc = Document::parse(&book_xml).map_err(|_| bad_xlsx())?;
    if xml_kids(book_doc.root(), "externalReference").next().is_some() {
        has_external_links = true;
    }

    let workbook_1904 = xml_kids(book_doc.root(), "workbookPr").any(|n| {
        xml_attr(n, "date1904").is_some_and(|v| {
            let v = v.trim();
            v == "1" || v.eq_ignore_ascii_case("true")
        })
    });
    let from_1904 = match options.date_convention.as_deref() {
        Some("1904") => true,
        Some("1900") => false,
        _ => workbook_1904,
    };
    // Workbook epoch controls serial numbers only. Text dates still use the chosen order.
    let date_convention = match options.date_convention.as_deref() {
        Some(order @ ("dmy" | "mdy" | "ymd" | "auto" | "iso")) => order,
        _ if from_1904 => "1904",
        _ => "1900",
    }
    .to_owned();

    let rels_xml = read_zip_part(&mut z, "xl/_rels/workbook.xml.rels")?.ok_or_else(bad_xlsx)?;
    let rels_doc = Document::parse(&rels_xml).map_err(|_| bad_xlsx())?;
    let mut targets: HashMap<String, String> = HashMap::new();
    for rel in xml_kids(rels_doc.root(), "Relationship") {
        if xml_attr(rel, "TargetMode") == Some("External")
            || xml_attr(rel, "Type").is_some_and(|t| t.contains("externalLink"))
        {
            has_external_links = true;
            continue;
        }
        if let (Some(id), Some(target)) = (xml_attr(rel, "Id"), xml_attr(rel, "Target")) {
            if let Some(norm) = normalize_zip_target(target) {
                targets.insert(id.to_owned(), norm);
            }
        }
    }

    let sheets: Vec<(String, String)> = xml_kids(book_doc.root(), "sheet")
        .filter(|s| !matches!(xml_attr(*s, "state"), Some("hidden" | "veryHidden")))
        .filter_map(|s| {
            let name = xml_attr(s, "name")?;
            let id = s.attributes().find(|a| a.name() == "id")?.value();
            let path = targets.get(id)?;
            Some((name.to_owned(), path.clone()))
        })
        .collect();
    if sheets.is_empty() {
        return Err(FfError::invalid("the workbook has no visible sheets"));
    }
    let available_sheets: Vec<String> = sheets.iter().map(|(n, _)| n.clone()).collect();

    if let Some(ref wanted) = options.sheet {
        if !available_sheets.iter().any(|n| n == wanted) {
            return Err(FfError::invalid(format!("the workbook has no sheet \"{wanted}\"")));
        }
    }

    let shared_strings = match read_zip_part(&mut z, "xl/sharedStrings.xml")? {
        Some(xml) if !xml.is_empty() => {
            let doc = Document::parse(&xml).map_err(|_| bad_xlsx())?;
            let mut list = Vec::new();
            for si in xml_kids(doc.root(), "si") {
                if list.len() >= MAX_SHARED_STRINGS {
                    return Err(FfError::invalid("the workbook has too many shared strings"));
                }
                list.push(xml_text_runs(si));
            }
            list
        }
        _ => Vec::new(),
    };

    let styles = match read_zip_part(&mut z, "xl/styles.xml")? {
        Some(xml) => parse_styles(&xml)?,
        None => Vec::new(),
    };

    let mut chosen_name: Option<String> = None;
    let mut chosen_rows: Vec<ParsedRow> = Vec::new();
    let mut formula_count: usize = 0;
    let mut error_cell_count: usize = 0;

    for (sheet_name, sheet_path) in &sheets {
        if options.sheet.as_deref().is_some_and(|w| w != sheet_name.as_str()) {
            continue;
        }
        let xml = read_zip_part(&mut z, sheet_path)?.ok_or_else(bad_xlsx)?;
        let doc = Document::parse(&xml).map_err(|_| bad_xlsx())?;
        let ws = parse_worksheet(&doc, &shared_strings, &styles, from_1904)?;
        if !ws.rows.is_empty() || options.sheet.is_some() || chosen_name.is_none() {
            chosen_name = Some(sheet_name.clone());
            chosen_rows = ws.rows;
            formula_count = ws.formula_count;
            error_cell_count = ws.error_cell_count;
            if ws.external_formula_ref {
                has_external_links = true;
            }
            if !chosen_rows.is_empty() || options.sheet.is_some() {
                break;
            }
        }
    }

    if has_external_links {
        warnings.push(Warning::new(
            "external_links_ignored",
            "External workbook links were detected and not followed.",
        ));
    }
    if formula_count > 0 {
        let missing: usize = chosen_rows
            .iter()
            .map(|row| {
                row.formulas
                    .iter()
                    .enumerate()
                    .filter(|(index, formula)| formula.is_some() && row.cells.get(*index).is_none_or(String::is_empty))
                    .count()
            })
            .sum();
        warnings.push(Warning::new(
            "formulas_not_evaluated",
            format!("{formula_count} formula cell(s) were not evaluated. {missing} have no stored result."),
        ));
    }
    if error_cell_count > 0 {
        warnings.push(Warning::new(
            "formula_error_cells",
            format!("{error_cell_count} cell(s) contain spreadsheet error values."),
        ));
    }

    build_table(
        TableMeta {
            source_name: file_name,
            source_kind: DataSourceKind::Xlsx,
            sheet_name: chosen_name,
            available_sheets,
            delimiter: None,
            encoding: "utf-8".into(),
            date_convention,
        },
        chosen_rows,
        options,
        warnings,
    )
}

fn parse_worksheet(
    doc: &Document<'_>,
    shared_strings: &[String],
    styles: &[CellStyle],
    from_1904: bool,
) -> Result<WorksheetData> {
    let mut rows = Vec::new();
    let mut total_cells: usize = 0;
    let mut last_row_num: usize = 0;
    let mut formula_count: usize = 0;
    let mut error_cell_count: usize = 0;
    let mut external_formula_ref = false;

    for r_node in xml_kids(doc.root(), "row") {
        let source_row = xml_attr(r_node, "r")
            .and_then(|v| v.parse::<usize>().ok())
            .filter(|&n| n >= 1)
            .unwrap_or(last_row_num.saturating_add(1));
        last_row_num = source_row;

        let mut cells: Vec<String> = Vec::new();
        let mut formulas: Vec<Option<String>> = Vec::new();
        let mut doubtful: Vec<usize> = Vec::new();
        let mut row_has_formula = false;

        for c_node in r_node.children().filter(|c| c.tag_name().name() == "c") {
            let col = match xml_attr(c_node, "r") {
                Some(r) => parse_cell_column(r)
                    .ok_or_else(|| FfError::invalid("this sheet has an invalid or excessive column reference"))?,
                None => cells.len(),
            };
            if col >= MAX_COLUMNS {
                return Err(FfError::invalid("this sheet has too many columns"));
            }

            if let Some(f_node) = c_node.children().find(|n| n.tag_name().name() == "f") {
                let expr = f_node.text().unwrap_or("").trim();
                let label = if expr.is_empty() {
                    "[shared formula]".to_owned()
                } else {
                    if expr.contains('[') && expr.contains(']') {
                        external_formula_ref = true;
                    }
                    expr.to_owned()
                };
                if col >= formulas.len() {
                    formulas.resize(col + 1, None);
                }
                formulas[col] = Some(label);
                row_has_formula = true;
                formula_count += 1;
            }

            let raw_v = c_node
                .children()
                .find(|v| v.tag_name().name() == "v")
                .and_then(|v| v.text())
                .unwrap_or("");

            let missing_result = formulas.get(col).is_some_and(Option::is_some) && raw_v.trim().is_empty();
            if missing_result {
                doubtful.push(col);
            }
            let cell_val = match xml_attr(c_node, "t").unwrap_or("n") {
                _ if missing_result => String::new(),
                "s" => {
                    let idx: usize = raw_v.trim().parse().map_err(|_| bad_xlsx())?;
                    shared_strings.get(idx).ok_or_else(bad_xlsx)?.clone()
                }
                "inlineStr" => xml_text_runs(c_node),
                "str" => raw_v.to_owned(),
                "d" => raw_v.trim().to_owned(),
                "b" => {
                    if matches!(raw_v.trim(), "1" | "true" | "TRUE") {
                        "true".into()
                    } else {
                        "false".into()
                    }
                }
                "e" => {
                    error_cell_count += 1;
                    doubtful.push(col);
                    raw_v.to_owned()
                }
                _ => {
                    let style_idx = xml_attr(c_node, "s").and_then(|s| s.parse::<usize>().ok()).unwrap_or(0);
                    let style = styles.get(style_idx).copied().unwrap_or_default();
                    let value = format_xlsx_numeric(raw_v);
                    if value.is_empty() {
                        value
                    } else if matches!(style, CellStyle::Date) {
                        match value
                            .parse::<f64>()
                            .ok()
                            .and_then(|n| excel_serial_to_date(n, from_1904))
                        {
                            Some(date) => date,
                            None => {
                                doubtful.push(col);
                                value
                            }
                        }
                    } else {
                        if value.parse::<f64>().is_ok_and(|n| n.abs() >= 1e15)
                            || matches!(style, CellStyle::UnclearCurrency)
                        {
                            doubtful.push(col);
                        }
                        if let CellStyle::Money(currency) = style {
                            format!("{currency} {value}")
                        } else {
                            value
                        }
                    }
                }
            };

            if cell_val.len() > MAX_CELL_BYTES {
                return Err(FfError::invalid("a single cell exceeds the safe size limit"));
            }
            if col >= cells.len() {
                total_cells += col + 1 - cells.len();
                cells.resize(col + 1, String::new());
            }
            cells[col] = cell_val;
        }

        if total_cells > MAX_CELLS {
            return Err(FfError::invalid("this sheet is too large; split it into smaller ones"));
        }
        if cells.iter().any(|c| !c.is_empty()) || row_has_formula {
            if rows.len() >= MAX_ROWS {
                return Err(FfError::invalid(
                    "this sheet has too many rows; split it into smaller ones",
                ));
            }
            if !row_has_formula {
                formulas.clear();
            }
            rows.push(ParsedRow {
                source_row,
                cells,
                formulas,
                doubtful,
            });
        }
    }

    Ok(WorksheetData {
        rows,
        formula_count,
        error_cell_count,
        external_formula_ref,
    })
}

// ---- Shared table builder and column metadata inference ----

fn build_table(
    meta: TableMeta<'_>,
    parsed: Vec<ParsedRow>,
    options: &DataImportOptions,
    mut warnings: Vec<Warning>,
) -> Result<DataTable> {
    if parsed.is_empty() {
        return Ok(DataTable {
            source_name: meta.source_name.to_owned(),
            source_kind: meta.source_kind,
            sheet_name: meta.sheet_name,
            available_sheets: meta.available_sheets,
            delimiter: meta.delimiter,
            encoding: meta.encoding,
            date_convention: meta.date_convention,
            headers: Vec::new(),
            columns: Vec::new(),
            rows: Vec::new(),
            warnings,
        });
    }

    let use_header = options.has_header || options.header_row.is_some();
    let mut header_idx = options.header_row.unwrap_or(0);
    if use_header
        && options.header_row.is_none()
        && matches!(meta.source_kind, DataSourceKind::Csv | DataSourceKind::Tsv)
    {
        // Spreadsheet exports sometimes put a title or link on its own line before the headings.
        let mut skip = 0;
        while skip + 1 < parsed.len()
            && parsed[skip].cells.len() <= 1
            && parsed[skip + 1].cells.len() > 1
            && parsed[skip + 1..]
                .iter()
                .take(20)
                .filter(|r| r.cells.len() == parsed[skip + 1].cells.len())
                .count()
                >= parsed[skip + 1..].iter().take(20).count().min(2)
        {
            skip += 1;
        }
        if skip > 0 {
            header_idx = skip;
            warnings.push(Warning::new(
                "preamble_skipped",
                format!("{skip} line(s) before the headings were skipped."),
            ));
        }
    }
    let (mut headers, data_start) = if use_header {
        if header_idx >= parsed.len() {
            return Err(FfError::invalid(format!(
                "header row {header_idx} is past the end of the table ({} rows)",
                parsed.len()
            )));
        }
        let hdrs: Vec<String> = parsed[header_idx]
            .cells
            .iter()
            .enumerate()
            .map(|(i, h)| {
                if h.trim().is_empty() {
                    format!("Column {}", i + 1)
                } else {
                    h.clone()
                }
            })
            .collect();
        (hdrs, header_idx + 1)
    } else {
        let max_cols = parsed.iter().map(|r| r.cells.len()).max().unwrap_or(0);
        let hdrs = (0..max_cols).map(|i| format!("Column {}", i + 1)).collect();
        (hdrs, 0)
    };

    let header_len = headers.len();
    let max_cols = parsed[data_start..]
        .iter()
        .map(|r| r.cells.len().max(r.formulas.len()))
        .max()
        .unwrap_or(0)
        .max(header_len);
    if max_cols > MAX_COLUMNS {
        return Err(FfError::invalid("this table has too many columns"));
    }
    while headers.len() < max_cols {
        headers.push(format!("Column {}", headers.len() + 1));
    }

    warnings.extend(number_shared_headers(&mut headers));

    let mut ragged_count = 0usize;
    let mut rows = Vec::with_capacity(parsed.len().saturating_sub(data_start));
    for pr in parsed.into_iter().skip(data_start) {
        let orig_len = pr.cells.len();
        let mut cells = pr.cells;
        let mut doubtful = pr.doubtful;
        if use_header && orig_len != header_len {
            ragged_count += 1;
            let start = orig_len.min(header_len);
            let end = orig_len.max(header_len).min(max_cols);
            for idx in start..end {
                if !doubtful.contains(&idx) {
                    doubtful.push(idx);
                }
            }
        }
        if cells.len() < max_cols {
            cells.resize(max_cols, String::new());
        }
        let mut formulas = pr.formulas;
        if !formulas.is_empty() && formulas.len() < max_cols {
            formulas.resize(max_cols, None);
        }
        doubtful.sort_unstable();
        doubtful.dedup();
        rows.push(DataRow {
            source_row: pr.source_row,
            cells,
            formulas,
            doubtful,
        });
    }

    if ragged_count > 0 {
        warnings.push(Warning::new(
            "ragged_rows",
            format!("{ragged_count} row(s) had a different column count than the header row."),
        ));
    }

    let columns = infer_columns(&headers, &rows, &meta.date_convention);

    Ok(DataTable {
        source_name: meta.source_name.to_owned(),
        source_kind: meta.source_kind,
        sheet_name: meta.sheet_name,
        available_sheets: meta.available_sheets,
        delimiter: meta.delimiter,
        encoding: meta.encoding,
        date_convention: meta.date_convention,
        headers,
        columns,
        rows,
        warnings,
    })
}

/// Columns are found by name, so a second column of the same name gets a number.
pub(crate) fn number_shared_headers(headers: &mut [String]) -> Option<Warning> {
    let mut taken: HashSet<String> = headers.iter().cloned().collect();
    let mut seen: HashSet<String> = HashSet::with_capacity(headers.len());
    let mut next: HashMap<String, usize> = HashMap::new();
    let mut renamed = Vec::new();
    for header in headers {
        if seen.insert(header.clone()) {
            continue;
        }
        let number = next.entry(header.clone()).or_insert(2);
        let name = loop {
            let candidate = format!("{header} ({number})");
            *number += 1;
            if taken.insert(candidate.clone()) {
                break candidate;
            }
        };
        renamed.push(name.clone());
        *header = name;
    }
    let first = renamed.iter().take(3).cloned().collect::<Vec<_>>().join(", ");
    (!renamed.is_empty()).then(|| {
        Warning::new(
            "duplicate_headers",
            format!("Columns that share a name were numbered: {first}."),
        )
    })
}

fn infer_columns(headers: &[String], rows: &[DataRow], date_convention: &str) -> Vec<DataColumnMeta> {
    headers
        .iter()
        .enumerate()
        .map(|(idx, name)| {
            let mut empty_count = 0usize;
            let mut has_leading_zeros = false;
            let mut has_long_digits = false;
            let mut non_empty = 0usize;
            let mut all_bool = true;
            let mut all_int = true;
            let mut all_decimal = true;
            let mut all_date = true;

            for row in rows {
                let raw = row.cells.get(idx).map(String::as_str).unwrap_or("");
                let trimmed = raw.trim();
                if trimmed.is_empty() {
                    empty_count += 1;
                    continue;
                }
                non_empty += 1;

                if is_leading_zero_code(trimmed) {
                    has_leading_zeros = true;
                }
                if is_long_digit_string(trimmed) {
                    has_long_digits = true;
                }

                if all_bool && !matches!(trimmed.to_ascii_lowercase().as_str(), "true" | "false") {
                    all_bool = false;
                }
                let is_int = is_plain_integer(trimmed);
                if all_int && !is_int {
                    all_int = false;
                }
                if all_decimal && !is_int && !is_plain_decimal(trimmed) {
                    all_decimal = false;
                }
                if all_date && parse_date(trimmed, date_convention).is_none() {
                    all_date = false;
                }
            }

            let inferred = if non_empty == 0 {
                DataCellType::Empty
            } else if all_bool {
                DataCellType::Boolean
            } else if all_date {
                DataCellType::Date
            } else if has_leading_zeros || has_long_digits {
                DataCellType::Text
            } else if all_int {
                DataCellType::Number
            } else if all_decimal {
                DataCellType::Decimal
            } else {
                DataCellType::Text
            };

            DataColumnMeta {
                index: idx,
                name: name.clone(),
                inferred,
                empty_count,
                has_leading_zeros,
                has_long_digits,
            }
        })
        .collect()
}

fn is_leading_zero_code(s: &str) -> bool {
    s.len() >= 2 && s.starts_with('0') && s.bytes().all(|b| b.is_ascii_digit())
}

fn is_long_digit_string(s: &str) -> bool {
    let digits = s.strip_prefix('-').unwrap_or(s);
    digits.len() >= 15 && digits.bytes().all(|b| b.is_ascii_digit())
}

fn is_plain_integer(s: &str) -> bool {
    let digits = s.strip_prefix(['-', '+']).unwrap_or(s);
    !digits.is_empty() && digits.bytes().all(|b| b.is_ascii_digit())
}

fn is_plain_decimal(s: &str) -> bool {
    let unsigned = s.strip_prefix(['-', '+']).unwrap_or(s);
    let Some((whole, frac)) = unsigned.split_once('.') else {
        return false;
    };
    (!whole.is_empty() || !frac.is_empty())
        && whole.bytes().all(|b| b.is_ascii_digit())
        && frac.bytes().all(|b| b.is_ascii_digit())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::data::export::{export_table_csv, export_table_xlsx};
    use crate::ooxml;

    fn opts_with_header() -> DataImportOptions {
        DataImportOptions {
            has_header: true,
            ..Default::default()
        }
    }

    #[test]
    fn d01_round_trip_csv_and_xlsx_preserves_ids_newlines_accents_and_bengali() {
        let csv =
            "id,long_id,note,accent,bengali\r\n00123,12345678901234567890,\"line1\nline2\",café résumé,বাংলা লেখা\r\n";
        let imported = import_bytes(csv.as_bytes(), "sample.csv", &opts_with_header()).unwrap();
        assert_eq!(imported.source_kind, DataSourceKind::Csv);
        assert_eq!(imported.encoding, "utf-8");
        assert_eq!(imported.delimiter, Some(','));
        assert_eq!(imported.headers, vec!["id", "long_id", "note", "accent", "bengali"]);
        assert_eq!(imported.rows.len(), 1);
        assert_eq!(imported.rows[0].source_row, 2);
        assert_eq!(
            imported.rows[0].cells,
            vec![
                "00123",
                "12345678901234567890",
                "line1\nline2",
                "café résumé",
                "বাংলা লেখা"
            ]
        );
        assert!(imported.columns[0].has_leading_zeros);
        assert_eq!(imported.columns[0].inferred, DataCellType::Text);
        assert!(imported.columns[1].has_long_digits);
        assert_eq!(imported.columns[1].inferred, DataCellType::Text);

        // Round-trip through CSV export.
        let exported_csv = export_table_csv(&imported);
        let reopened_csv = import_bytes(exported_csv.as_bytes(), "roundtrip.csv", &opts_with_header()).unwrap();
        assert_eq!(reopened_csv.headers, imported.headers);
        assert_eq!(reopened_csv.rows[0].cells, imported.rows[0].cells);

        // Round-trip through XLSX export.
        let exported_xlsx = export_table_xlsx(&imported).unwrap();
        let reopened_xlsx = import_bytes(&exported_xlsx, "roundtrip.xlsx", &opts_with_header()).unwrap();
        assert_eq!(reopened_xlsx.source_kind, DataSourceKind::Xlsx);
        assert_eq!(reopened_xlsx.headers, imported.headers);
        assert_eq!(reopened_xlsx.rows.len(), 1);
        assert_eq!(reopened_xlsx.rows[0].source_row, 2);
        assert_eq!(reopened_xlsx.rows[0].cells, imported.rows[0].cells);
    }

    #[test]
    fn csv_encodings_and_delimiter_autodetection() {
        // UTF-8 BOM + semicolon delimiter.
        let mut bom_bytes = vec![0xEF, 0xBB, 0xBF];
        bom_bytes.extend_from_slice("id;amount\n001;10.00\n002;20.00\n".as_bytes());
        let t = import_bytes(&bom_bytes, "semi.csv", &opts_with_header()).unwrap();
        assert_eq!(t.encoding, "utf-8-bom");
        assert_eq!(t.delimiter, Some(';'));
        assert_eq!(t.rows[0].cells, vec!["001", "10.00"]);

        // UTF-16 LE BOM + tab delimiter.
        let src = "id\tname\n001\tcafé\n";
        let mut utf16 = vec![0xFF, 0xFE];
        for u in src.encode_utf16() {
            utf16.extend_from_slice(&u.to_le_bytes());
        }
        let t2 = import_bytes(&utf16, "tab.tsv", &opts_with_header()).unwrap();
        assert_eq!(t2.encoding, "utf-16le");
        assert_eq!(t2.source_kind, DataSourceKind::Tsv);
        assert_eq!(t2.rows[0].cells, vec!["001", "café"]);

        // Windows-1252 fallback (0x80 = €, 0xE9 = é).
        let cp1252 = b"item,price\ncaf\xe9,\x8010.00\n";
        let t3 = import_bytes(cp1252, "legacy.csv", &opts_with_header()).unwrap();
        assert_eq!(t3.encoding, "windows-1252");
        assert_eq!(t3.rows[0].cells, vec!["café", "€10.00"]);
        assert!(t3.warnings.iter().any(|w| w.code == "encoding_fallback"));
    }

    #[test]
    fn xlsx_preserves_formulas_without_evaluating_and_detects_date1904() {
        let ns = "xmlns=\"http://schemas.openxmlformats.org/spreadsheetml/2006/main\"";
        let sheet_xml = format!(
            "{}<worksheet {ns}><sheetData>\
             <row r=\"1\"><c r=\"A1\" t=\"inlineStr\"><is><t>id</t></is></c><c r=\"B1\" t=\"inlineStr\"><is><t>val</t></is></c><c r=\"C1\" t=\"inlineStr\"><is><t>day</t></is></c></row>\
             <row r=\"5\"><c r=\"A5\"><v>12345678901234567890</v></c><c r=\"B5\"><f>SUM(A1:A4)</f><v>42</v></c><c r=\"C5\" s=\"1\"><v>43889</v></c></row>\
             </sheetData></worksheet>",
            ooxml::HEAD
        );
        let styles_xml = format!(
            "{}<styleSheet {ns}><cellXfs count=\"2\"><xf numFmtId=\"0\"/><xf numFmtId=\"14\"/></cellXfs></styleSheet>",
            ooxml::HEAD
        );
        let workbook_xml = format!(
            "{}<workbook {ns} xmlns:r=\"{}\"><workbookPr date1904=\"1\"/><sheets><sheet name=\"Data\" sheetId=\"1\" r:id=\"r1\"/></sheets></workbook>",
            ooxml::HEAD,
            ooxml::REL
        );
        let parts = vec![
            (
                "[Content_Types].xml".into(),
                ooxml::types(&[
                    ("/xl/workbook.xml".into(), "spreadsheetml.sheet.main"),
                    ("/xl/styles.xml".into(), "spreadsheetml.styles"),
                    ("/xl/worksheets/sheet1.xml".into(), "spreadsheetml.worksheet"),
                ])
                .into_bytes(),
            ),
            (
                "_rels/.rels".into(),
                ooxml::rels(&[("d1", "officeDocument", "xl/workbook.xml")]).into_bytes(),
            ),
            ("xl/workbook.xml".into(), workbook_xml.into_bytes()),
            ("xl/styles.xml".into(), styles_xml.into_bytes()),
            (
                "xl/_rels/workbook.xml.rels".into(),
                ooxml::rels(&[
                    ("r1", "worksheet", "worksheets/sheet1.xml"),
                    ("st", "styles", "styles.xml"),
                ])
                .into_bytes(),
            ),
            ("xl/worksheets/sheet1.xml".into(), sheet_xml.into_bytes()),
        ];
        let xlsx_bytes = ooxml::package(&parts).unwrap();
        let table = import_bytes(&xlsx_bytes, "book.xlsx", &opts_with_header()).unwrap();
        assert_eq!(table.date_convention, "1904");
        assert_eq!(table.available_sheets, vec!["Data"]);
        assert_eq!(table.rows.len(), 1);
        assert_eq!(table.rows[0].source_row, 5);
        assert_eq!(table.rows[0].cells, vec!["12345678901234567890", "42", "2024-02-29"]);
        assert_eq!(table.rows[0].formulas, vec![None, Some("SUM(A1:A4)".into()), None]);
        assert!(table.warnings.iter().any(|w| w.code == "formulas_not_evaluated"));
    }

    #[test]
    fn multiline_csv_tracks_exact_physical_source_rows() {
        let csv = "id,note\n001,\"a\nb\nc\"\n002,plain\n";
        let table = import_bytes(csv.as_bytes(), "multi.csv", &opts_with_header()).unwrap();
        assert_eq!(table.rows.len(), 2);
        assert_eq!(table.rows[0].source_row, 2);
        assert_eq!(table.rows[0].cells[1], "a\nb\nc");
        assert_eq!(table.rows[1].source_row, 5);
        assert_eq!(table.rows[1].cells[1], "plain");
    }

    #[test]
    fn json_xml_html_and_markdown_use_the_same_import() {
        let opts = opts_with_header();
        let json = import_bytes(br#"[{"Name":"Ada","Qty":"2"}]"#, "people.json", &opts).unwrap();
        assert_eq!(json.source_kind, DataSourceKind::Json);
        assert_eq!(json.headers, vec!["Name", "Qty"]);
        assert_eq!(json.rows[0].cells, vec!["Ada", "2"]);

        let xml = import_bytes(
            br#"<rows><row><Name>Ada</Name><Qty>2</Qty></row></rows>"#,
            "people.xml",
            &DataImportOptions {
                record_path: Some("row".into()),
                ..opts_with_header()
            },
        )
        .unwrap();
        assert_eq!(xml.source_kind, DataSourceKind::Xml);
        assert_eq!(xml.rows[0].cells, vec!["Ada", "2"]);

        let html = import_bytes(
            b"<table><tr><th>Name</th></tr><tr><td>Ada</td></tr></table>",
            "people.html",
            &opts,
        )
        .unwrap();
        assert_eq!(html.source_kind, DataSourceKind::Html);
        assert_eq!(html.headers, vec!["Name"]);
        assert_eq!(html.rows[0].cells, vec!["Ada"]);

        let md = import_bytes(b"| Name |\n| --- |\n| Ada |\n", "people.md", &opts).unwrap();
        assert_eq!(md.source_kind, DataSourceKind::Markdown);
        assert_eq!(md.rows[0].cells, vec!["Ada"]);

        let csv = import_bytes(b"Name\nAda\n", "people.csv", &opts).unwrap();
        assert_eq!(csv.source_kind, DataSourceKind::Csv);
    }

    #[test]
    fn a_link_before_the_headings_is_skipped_with_a_note() {
        let csv = "https://example.test/export\nTitle,URL,Reason,Owner\nFile,https://example.test/f,Blocked,Ann\n";
        let table = import_bytes(csv.as_bytes(), "export.csv", &opts_with_header()).unwrap();
        assert_eq!(table.headers, vec!["Title", "URL", "Reason", "Owner"]);
        assert_eq!(table.rows[0].source_row, 3);
        assert_eq!(table.rows[0].cells[0], "File");
        assert!(table.warnings.iter().any(|w| w.code == "preamble_skipped"));
        let explicit = import_bytes(
            csv.as_bytes(),
            "export.csv",
            &DataImportOptions {
                header_row: Some(0),
                ..opts_with_header()
            },
        )
        .unwrap();
        assert_eq!(explicit.headers[0], "https://example.test/export");
    }

    #[test]
    fn html_and_markdown_imports_keep_the_chosen_date_convention() {
        let opts = DataImportOptions {
            date_convention: Some("dmy".into()),
            ..opts_with_header()
        };
        let html = import_bytes(
            b"<table><tr><th>day</th></tr><tr><td>01/02/2025</td></tr></table>",
            "people.html",
            &opts,
        )
        .unwrap();
        assert_eq!(html.date_convention, "dmy");
        assert_eq!(html.columns[0].inferred, DataCellType::Date);
        let md = import_bytes(b"| day |\n| --- |\n| 01/02/2025 |\n", "people.md", &opts).unwrap();
        assert_eq!(md.date_convention, "dmy");
        assert_eq!(md.columns[0].inferred, DataCellType::Date);
    }

    #[test]
    fn date_column_metadata_follows_the_chosen_convention() {
        let csv = "id,day\n1,25/04/2026\n2,03/04/2026\n";
        let dmy = import_bytes(
            csv.as_bytes(),
            "dmy.csv",
            &DataImportOptions {
                date_convention: Some("dmy".into()),
                ..opts_with_header()
            },
        )
        .unwrap();
        assert_eq!(dmy.date_convention, "dmy");
        assert_eq!(dmy.columns[1].inferred, DataCellType::Date);
        assert_eq!(dmy.rows[0].cells[1], "25/04/2026");
        assert_eq!(dmy.rows[1].cells[1], "03/04/2026");

        // Under the default year-first convention, day-first slash dates are not dates.
        let ymd = import_bytes(csv.as_bytes(), "ymd.csv", &opts_with_header()).unwrap();
        assert_eq!(ymd.date_convention, "ymd");
        assert_eq!(ymd.columns[1].inferred, DataCellType::Text);

        let mdy_csv = "id,day\n1,04/25/2026\n2,03/04/2026\n";
        let mdy = import_bytes(
            mdy_csv.as_bytes(),
            "mdy.csv",
            &DataImportOptions {
                date_convention: Some("mdy".into()),
                ..opts_with_header()
            },
        )
        .unwrap();
        assert_eq!(mdy.date_convention, "mdy");
        assert_eq!(mdy.columns[1].inferred, DataCellType::Date);
    }

    #[test]
    fn spreadsheet_results_need_evidence_before_a_match() {
        let styles = parse_styles(
            r#"<styleSheet><numFmts>
            <numFmt numFmtId="167" formatCode="[$€-407]0.00"/>
            <numFmt numFmtId="168" formatCode="&quot;$&quot;0.00"/>
            </numFmts><cellXfs><xf numFmtId="0"/><xf numFmtId="167"/><xf numFmtId="168"/></cellXfs></styleSheet>"#,
        )
        .unwrap();
        let sheet = |style, formula: &str| {
            let xml = format!(
                r#"<worksheet><sheetData>
                <row><c t="inlineStr"><is><t>id</t></is></c><c t="inlineStr"><is><t>amount</t></is></c></row>
                <row><c><v>1</v></c><c s="{style}"><v>100</v></c></row>
                <row><c><v>2</v></c><c><f>{formula}</f><v/></c></row>
                <row><c><v>1234567890123450</v></c><c><v>42</v></c></row>
                <row><c><v>4</v></c><c><f>2+3</f><v>5</v></c></row>
            </sheetData></worksheet>"#
            );
            let doc = Document::parse(&xml).unwrap();
            let rows = parse_worksheet(&doc, &[], &styles, false).unwrap().rows;
            build_table(
                TableMeta {
                    source_name: "amounts.xlsx",
                    source_kind: DataSourceKind::Xlsx,
                    sheet_name: None,
                    available_sheets: vec![],
                    delimiter: None,
                    encoding: "utf-8".into(),
                    date_convention: "1900".into(),
                },
                rows,
                &opts_with_header(),
                vec![],
            )
            .unwrap()
        };
        let options = serde_json::from_value(serde_json::json!({"mappings":[
            {"left":"id","right":"id","isKey":true},
            {"left":"amount","right":"amount","isAmount":true}
        ]}))
        .unwrap();
        let report = crate::data::reconcile(&sheet(1, "2+3"), &sheet(2, "9*9"), &options).unwrap();
        assert_eq!(report.summary.matched, 1);
        assert_eq!(report.summary.changed, 1);
        assert_eq!(report.summary.invalid_left_rows, 2);
        assert_eq!(report.summary.invalid_right_rows, 2);
        assert!(report.entries.iter().any(|e| e.reason.contains("no stored result")));
        assert!(report
            .entries
            .iter()
            .any(|e| e.reason.contains("15 significant digits")));
        assert_eq!(
            report.entries[0].diffs[0].reason,
            "$ does not say which currency, so it is not taken as EUR"
        );
    }

    #[test]
    fn xlsx_decodes_1900_and_1904_date_systems_accurately() {
        let ns = "xmlns=\"http://schemas.openxmlformats.org/spreadsheetml/2006/main\"";
        let make_book = |workbook_pr: &str, rows_xml: &str| -> Vec<u8> {
            let sheet_xml = format!(
                "{}<worksheet {ns}><sheetData>\
                 <row r=\"1\"><c r=\"A1\" t=\"inlineStr\"><is><t>id</t></is></c><c r=\"B1\" t=\"inlineStr\"><is><t>day</t></is></c></row>\
                 {rows_xml}\
                 </sheetData></worksheet>",
                ooxml::HEAD
            );
            let styles_xml = format!(
                "{}<styleSheet {ns}><cellXfs count=\"2\"><xf numFmtId=\"0\"/><xf numFmtId=\"14\"/></cellXfs></styleSheet>",
                ooxml::HEAD
            );
            let workbook_xml = format!(
                "{}<workbook {ns} xmlns:r=\"{}\">{workbook_pr}<sheets><sheet name=\"Dates\" sheetId=\"1\" r:id=\"r1\"/></sheets></workbook>",
                ooxml::HEAD,
                ooxml::REL
            );
            let parts = vec![
                (
                    "[Content_Types].xml".into(),
                    ooxml::types(&[
                        ("/xl/workbook.xml".into(), "spreadsheetml.sheet.main"),
                        ("/xl/styles.xml".into(), "spreadsheetml.styles"),
                        ("/xl/worksheets/sheet1.xml".into(), "spreadsheetml.worksheet"),
                    ])
                    .into_bytes(),
                ),
                (
                    "_rels/.rels".into(),
                    ooxml::rels(&[("d1", "officeDocument", "xl/workbook.xml")]).into_bytes(),
                ),
                ("xl/workbook.xml".into(), workbook_xml.into_bytes()),
                ("xl/styles.xml".into(), styles_xml.into_bytes()),
                (
                    "xl/_rels/workbook.xml.rels".into(),
                    ooxml::rels(&[
                        ("r1", "worksheet", "worksheets/sheet1.xml"),
                        ("st", "styles", "styles.xml"),
                    ])
                    .into_bytes(),
                ),
                ("xl/worksheets/sheet1.xml".into(), sheet_xml.into_bytes()),
            ];
            ooxml::package(&parts).unwrap()
        };

        let rows_1900 = "\
            <row r=\"2\"><c r=\"A2\"><v>1</v></c><c r=\"B2\" s=\"1\"><v>1</v></c></row>\
            <row r=\"3\"><c r=\"A3\"><v>2</v></c><c r=\"B3\" s=\"1\"><v>59</v></c></row>\
            <row r=\"4\"><c r=\"A4\"><v>3</v></c><c r=\"B4\" s=\"1\"><v>61</v></c></row>\
            <row r=\"5\"><c r=\"A5\"><v>4</v></c><c r=\"B5\" s=\"1\"><v>45351</v></c></row>\
            <row r=\"6\"><c r=\"A6\"><v>5</v></c><c r=\"B6\" s=\"1\"><v>46137</v></c></row>";
        let book_1900 = make_book("", rows_1900);
        let t1900 = import_bytes(&book_1900, "dates1900.xlsx", &opts_with_header()).unwrap();
        assert_eq!(t1900.date_convention, "1900");
        assert_eq!(t1900.columns[1].inferred, DataCellType::Date);
        let days_1900: Vec<&str> = t1900.rows.iter().map(|r| r.cells[1].as_str()).collect();
        assert_eq!(
            days_1900,
            vec!["1900-01-01", "1900-02-28", "1900-03-01", "2024-02-29", "2026-04-25"]
        );

        let rows_1904 = "\
            <row r=\"2\"><c r=\"A2\"><v>1</v></c><c r=\"B2\" s=\"1\"><v>0</v></c></row>\
            <row r=\"3\"><c r=\"A3\"><v>2</v></c><c r=\"B3\" s=\"1\"><v>1</v></c></row>\
            <row r=\"4\"><c r=\"A4\"><v>3</v></c><c r=\"B4\" s=\"1\"><v>59</v></c></row>\
            <row r=\"5\"><c r=\"A5\"><v>4</v></c><c r=\"B5\" s=\"1\"><v>60</v></c></row>\
            <row r=\"6\"><c r=\"A6\"><v>5</v></c><c r=\"B6\" s=\"1\"><v>43889</v></c></row>\
            <row r=\"7\"><c r=\"A7\"><v>6</v></c><c r=\"B7\" s=\"1\"><v>44675</v></c></row>";
        for pr in ["<workbookPr date1904=\"1\"/>", "<workbookPr date1904=\"true\"/>"] {
            let book_1904 = make_book(pr, rows_1904);
            let t1904 = import_bytes(&book_1904, "dates1904.xlsx", &opts_with_header()).unwrap();
            assert_eq!(t1904.date_convention, "1904");
            let explicit = import_bytes(
                &book_1904,
                "dates1904.xlsx",
                &DataImportOptions {
                    date_convention: Some("dmy".into()),
                    ..opts_with_header()
                },
            )
            .unwrap();
            assert_eq!(explicit.date_convention, "dmy");
            assert_eq!(explicit.rows, t1904.rows);
            assert_eq!(t1904.columns[1].inferred, DataCellType::Date);
            let days_1904: Vec<&str> = t1904.rows.iter().map(|r| r.cells[1].as_str()).collect();
            assert_eq!(
                days_1904,
                vec![
                    "1904-01-01",
                    "1904-01-02",
                    "1904-02-29",
                    "1904-03-01",
                    "2024-02-29",
                    "2026-04-25",
                ]
            );
        }
    }
}
