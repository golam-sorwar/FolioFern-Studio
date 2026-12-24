//! Fits the rows of a data file to the fields of a form. The preview and the finished copies use the same plan.
use crate::formdata::Table;
use ff_core::{ColumnUse, DataColumn, DataPreview, FfError, FieldValue, FormField, Result};
use std::collections::{BTreeSet, HashMap, HashSet};

/// Names shown before anything is made.
const FIRST: usize = 50;

pub struct Copy {
    pub values: Vec<FieldValue>,
    /// What the copy is called; empty for the only copy.
    pub part: String,
}
pub struct Plan {
    pub copies: Vec<Copy>,
    pub preview: DataPreview,
}

fn loose(s: &str) -> String {
    s.chars()
        .filter(|c| c.is_alphanumeric())
        .flat_map(char::to_lowercase)
        .collect()
}

/// `{column}` stands for the value of a column. A name without braces is one column.
fn name_parts(by: &str, columns: &[String]) -> Result<Vec<(bool, String)>> {
    if columns.iter().any(|c| c == by) {
        return Ok(vec![(true, by.into())]);
    }
    let missing = |n: &str| FfError::invalid(format!("the data file has no column “{n}”"));
    if !by.contains('{') {
        return Err(missing(by));
    }
    let (mut out, mut rest) = (vec![], by);
    while let Some(i) = rest.find('{') {
        let end = rest[i..]
            .find('}')
            .ok_or_else(|| FfError::invalid("a { in the name is never closed"))?
            + i;
        let column = &rest[i + 1..end];
        if !columns.iter().any(|c| c == column) {
            return Err(missing(column));
        }
        if i > 0 {
            out.push((false, rest[..i].into()));
        }
        out.push((true, column.into()));
        rest = &rest[end + 1..];
    }
    if !rest.is_empty() {
        out.push((false, rest.into()));
    }
    Ok(out)
}

pub fn plan(t: Table, fields: &[FormField], map: &[ColumnUse], name_by: Option<&str>) -> Result<Plan> {
    if fields.is_empty() {
        return Err(FfError::invalid("this document has no form fields"));
    }
    let mut names: Vec<&FormField> = vec![];
    let mut seen = HashSet::new();
    names.extend(fields.iter().filter(|f| seen.insert(f.name.as_str())));
    let mut columns: Vec<String> = vec![];
    let mut seen = HashSet::new();
    for v in t.records.iter().flatten() {
        if seen.insert(v.name.as_str()) {
            columns.push(v.name.clone());
        }
    }
    for u in map {
        if !columns.contains(&u.column) {
            return Err(FfError::invalid(format!("the data file has no column “{}”", u.column)));
        }
        if !u.field.is_empty() && !names.iter().any(|f| f.name == u.field) {
            return Err(FfError::invalid(format!("there is no field named “{}”", u.field)));
        }
    }
    // The person's choice comes first, then equal names, then names that differ in spaces, signs or capitals.
    let mut to: HashMap<&str, &str> = HashMap::new();
    let mut used: HashSet<&str> = HashSet::new();
    for u in map.iter().filter(|u| !u.field.is_empty()) {
        if !used.insert(&u.field) {
            return Err(FfError::invalid(format!("two columns fill “{}”", u.field)));
        }
        to.insert(&u.column, &u.field);
    }
    let open: Vec<&String> = columns
        .iter()
        .filter(|c| !map.iter().any(|u| u.column == **c))
        .collect();
    for exact in [true, false] {
        for c in &open {
            if to.contains_key(c.as_str()) {
                continue;
            }
            let mut fit = names.iter().filter(|f| {
                !used.contains(f.name.as_str())
                    && if exact {
                        f.name == **c
                    } else {
                        !loose(c).is_empty() && (loose(&f.name) == loose(c) || loose(&f.label) == loose(c))
                    }
            });
            if let (Some(f), None) = (fit.next(), fit.next()) {
                used.insert(&f.name);
                to.insert(c, &f.name);
            }
        }
    }
    let by = name_by
        .map(str::trim)
        .filter(|n| !n.is_empty())
        .map(|n| name_parts(n, &columns))
        .transpose()?;

    let (total, wide) = (t.records.len(), t.records.len().to_string().len().max(3));
    let mut p = DataPreview {
        rows: total,
        fields: names
            .iter()
            .filter(|f| !f.read_only && f.kind.is_some())
            .map(|f| f.name.clone())
            .collect(),
        sheets: t.sheets,
        sheet: t.sheet,
        ..Default::default()
    };
    p.unfilled = p
        .fields
        .iter()
        .filter(|f| !used.contains(f.as_str()))
        .cloned()
        .collect();
    let column_index: HashMap<&str, usize> = columns.iter().enumerate().map(|(i, c)| (c.as_str(), i)).collect();
    let mut non_empty = vec![0usize; columns.len()];
    let mut samples: Vec<Option<String>> = vec![None; columns.len()];
    let mut first_seen = vec![usize::MAX; columns.len()];
    let (mut taken, mut rows, mut copies) = (HashSet::new(), HashSet::new(), vec![]);
    for (n, r) in t.records.iter().enumerate() {
        for cell in r {
            let Some(&idx) = column_index.get(cell.name.as_str()) else {
                continue;
            };
            if first_seen[idx] == n {
                continue;
            }
            first_seen[idx] = n;
            let text = cell.value.trim();
            if !text.is_empty() {
                non_empty[idx] += 1;
                if samples[idx].is_none() {
                    samples[idx] = Some(text.chars().take(80).collect());
                }
            }
        }
        let value = |c: &str| r.iter().find(|v| v.name == c).map_or("", |v| v.value.trim());
        let mut part = String::new();
        let mut lacks = false;
        for (column, s) in by.iter().flatten() {
            let v = if *column { value(s) } else { s };
            lacks |= *column && v.is_empty();
            part += v;
        }
        if lacks {
            p.no_name.push(n + 1);
            part.clear();
        }
        if part.is_empty() && total > 1 {
            part = format!("{:0wide$}", n + 1);
        }
        if !taken.insert(part.to_lowercase()) {
            if !lacks {
                p.same_name.push(n + 1);
            }
            part = format!("{part} {:0wide$}", n + 1);
            taken.insert(part.to_lowercase());
        }
        let row: BTreeSet<(&str, &str)> = r.iter().map(|v| (v.name.as_str(), v.value.trim())).collect();
        if !rows.insert(row) {
            p.same_row.push(n + 1);
        }
        // Empty cells leave a field as it is.
        let values: Vec<FieldValue> = r
            .iter()
            .filter(|v| !v.value.is_empty())
            .filter_map(|v| {
                to.get(v.name.as_str()).map(|f| FieldValue {
                    name: (*f).into(),
                    value: v.value.clone(),
                })
            })
            .collect();
        let need =
            |f: &&&FormField| f.required && f.value.is_empty() && f.rule.as_ref().is_none_or(|r| r.reckon.is_none());
        if names
            .iter()
            .filter(need)
            .any(|f| !values.iter().any(|v| v.name == f.name && !v.value.trim().is_empty()))
        {
            p.missing.push(n + 1);
        }
        if p.names.len() < FIRST {
            p.names.push(part.clone());
        }
        copies.push(Copy { values, part });
    }
    p.columns = columns
        .iter()
        .enumerate()
        .map(|(i, c)| DataColumn {
            name: c.clone(),
            field: to.get(c.as_str()).map(|f| (*f).to_owned()),
            empty: total - non_empty[i],
            sample: samples[i].clone().unwrap_or_default(),
        })
        .collect();
    Ok(Plan { copies, preview: p })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::formdata::Table;

    fn field(name: &str, value: &str) -> FieldValue {
        FieldValue {
            name: name.into(),
            value: value.into(),
        }
    }

    fn form_field(name: &str) -> FormField {
        FormField {
            name: name.into(),
            label: name.into(),
            kind: Some(ff_core::FieldKind::Text),
            type_name: "text".into(),
            value: String::new(),
            options: vec![],
            page: None,
            area: ff_core::Area::default(),
            required: false,
            read_only: false,
            rule: None,
            script: false,
        }
    }

    #[test]
    fn a_wide_table_counts_empty_cells_and_keeps_the_first_sample() {
        let records = (0..200)
            .map(|row| {
                (0..300)
                    .map(|column| {
                        let value = match (row, column) {
                            (0, 0) => "  first  ",
                            (1, 0) => "second",
                            (_, c) if c % 7 == 0 => "",
                            (r, _c) => {
                                if r < 2 || r == 199 {
                                    "x"
                                } else {
                                    ""
                                }
                            }
                        };
                        field(&format!("c{column}"), value)
                    })
                    .collect::<Vec<_>>()
            })
            .collect();
        let table = Table {
            records,
            ..Default::default()
        };
        let fields = vec![form_field("c0")];
        let plan = plan(table, &fields, &[], None).unwrap();
        let zero = &plan.preview.columns[0];
        assert_eq!(zero.empty, 198);
        assert_eq!(zero.sample, "first");
        assert_eq!(zero.field.as_deref(), Some("c0"));
        let seven = &plan.preview.columns[7];
        assert_eq!(seven.empty, 200);
        assert_eq!(seven.sample, "");
        assert_eq!((plan.preview.rows, plan.copies.len()), (200, 200));
    }
}
