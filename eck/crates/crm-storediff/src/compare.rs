use std::collections::{BTreeMap, BTreeSet};

use serde::Serialize;
use serde_json::Value;

use crate::snapshot::{Snapshot, PART_RECORDS};

/// The content key of a type: the top-level keys whose values, together, say "the same row" when the ids differ and
/// there is no `universalIdentifier`. A type with no entry is not matched again.
#[derive(Debug, Clone, Default)]
pub struct ContentKeys {
    keys: BTreeMap<(String, String), Vec<String>>,
}

impl ContentKeys {
    pub fn new() -> Self {
        ContentKeys::default()
    }

    pub fn with(mut self, part: &str, ty: &str, keys: &[&str]) -> Self {
        self.keys.insert(
            (part.to_string(), ty.to_string()),
            keys.iter().map(|k| k.to_string()).collect(),
        );
        self
    }

    fn get(&self, part: &str, ty: &str) -> Option<&Vec<String>> {
        self.keys.get(&(part.to_string(), ty.to_string()))
    }
}

#[derive(Debug, Clone)]
pub struct Options {
    pub content_keys: ContentKeys,
    /// How many rows are shown per changed key (their ids, and their values where the part shows values).
    pub examples: usize,
    /// How deep a changed path is followed into objects and arrays (1: top-level keys only).
    pub depth: usize,
    /// Parts whose values are never put in the report (records: counts and ids only).
    pub hide_values_of: Vec<String>,
}

impl Default for Options {
    fn default() -> Self {
        Options {
            content_keys: ContentKeys::new(),
            examples: 2,
            depth: 3,
            hide_values_of: vec![PART_RECORDS.to_string()],
        }
    }
}

#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct Example {
    pub id: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub a: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub b: Option<String>,
}

#[derive(Debug, Clone, Serialize, Default, PartialEq)]
pub struct Reidentified {
    /// Rows matched by `universalIdentifier` (the id differs).
    pub by_universal_identifier: usize,
    /// Rows matched by the type's content key.
    pub by_content_key: usize,
    /// Of them, equal but for the id.
    pub equal_but_for_id: usize,
    /// Of them, changed in more than the id.
    pub changed: usize,
    /// Paths that changed among them (the id included), with the number of pairs.
    pub changed_keys: BTreeMap<String, usize>,
    pub examples: BTreeMap<String, Vec<Example>>,
    /// Keys that were not unique (two rows of one side with one key): those rows are left unmatched.
    pub ambiguous: usize,
}

#[derive(Debug, Clone, Serialize, Default, PartialEq)]
pub struct TypeReport {
    pub rows_a: usize,
    pub rows_b: usize,
    pub equal: usize,
    pub changed: usize,
    pub changed_keys: BTreeMap<String, usize>,
    pub examples: BTreeMap<String, Vec<Example>>,
    pub reidentified: Reidentified,
    pub only_in_a: usize,
    pub only_in_b: usize,
    pub only_in_a_ids: Vec<String>,
    pub only_in_b_ids: Vec<String>,
    /// For rows that carry `$ord` (view rows): whether the rows both stores hold come in the same order in both.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub common_order_kept: Option<bool>,
}

impl TypeReport {
    pub fn differs(&self) -> bool {
        self.changed > 0
            || self.only_in_a > 0
            || self.only_in_b > 0
            || self.reidentified.by_universal_identifier + self.reidentified.by_content_key > 0
    }
}

#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct MarkChange {
    pub key: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub a: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub b: Option<String>,
}

#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct MarkReport {
    pub in_a: bool,
    pub in_b: bool,
    pub equal: bool,
    pub changes: Vec<MarkChange>,
}

#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct TableCount {
    pub a: Option<usize>,
    pub b: Option<usize>,
}

#[derive(Debug, Clone, Serialize)]
pub struct Report {
    pub a: String,
    pub b: String,
    pub parts: BTreeMap<String, BTreeMap<String, TypeReport>>,
    pub marks: BTreeMap<String, MarkReport>,
    pub tables: BTreeMap<String, TableCount>,
}

/// Compares two snapshots. Pure.
pub fn compare(a: &Snapshot, b: &Snapshot, options: &Options) -> Report {
    let mut parts: BTreeMap<String, BTreeMap<String, TypeReport>> = BTreeMap::new();
    let part_names: BTreeSet<&String> = a.parts.keys().chain(b.parts.keys()).collect();
    let empty: BTreeMap<String, BTreeMap<String, Value>> = BTreeMap::new();
    let empty_rows: BTreeMap<String, Value> = BTreeMap::new();
    for part in part_names {
        let types_a = a.parts.get(part).unwrap_or(&empty);
        let types_b = b.parts.get(part).unwrap_or(&empty);
        let type_names: BTreeSet<&String> = types_a.keys().chain(types_b.keys()).collect();
        let show_values = !options.hide_values_of.contains(part);
        let mut by_type = BTreeMap::new();
        for ty in type_names {
            let rows_a = types_a.get(ty).unwrap_or(&empty_rows);
            let rows_b = types_b.get(ty).unwrap_or(&empty_rows);
            let keys = options.content_keys.get(part, ty);
            by_type.insert(
                ty.clone(),
                compare_type(rows_a, rows_b, keys, options, show_values),
            );
        }
        parts.insert(part.clone(), by_type);
    }

    let mut marks = BTreeMap::new();
    let mark_names: BTreeSet<&String> = a.marks.keys().chain(b.marks.keys()).collect();
    for name in mark_names {
        marks.insert(
            name.clone(),
            compare_mark(a.marks.get(name), b.marks.get(name), options.depth),
        );
    }

    let mut tables = BTreeMap::new();
    let table_names: BTreeSet<&String> = a.tables.keys().chain(b.tables.keys()).collect();
    for name in table_names {
        // the record tables are named by object id: they are in `parts`, per object name
        if name.starts_with("crm_r_") {
            continue;
        }
        tables.insert(
            name.clone(),
            TableCount {
                a: a.tables.get(name).copied(),
                b: b.tables.get(name).copied(),
            },
        );
    }

    Report {
        a: a.label.clone(),
        b: b.label.clone(),
        parts,
        marks,
        tables,
    }
}

fn universal_identifier(row: &Value) -> Option<String> {
    row.get("universalIdentifier")
        .and_then(Value::as_str)
        .map(str::to_string)
}

fn content_key(row: &Value, keys: &[String]) -> Option<String> {
    let mut parts = Vec::with_capacity(keys.len());
    for key in keys {
        parts.push(row.get(key.as_str())?.to_string());
    }
    Some(parts.join("\u{1f}"))
}

fn compare_type(
    rows_a: &BTreeMap<String, Value>,
    rows_b: &BTreeMap<String, Value>,
    content_keys: Option<&Vec<String>>,
    options: &Options,
    show_values: bool,
) -> TypeReport {
    let mut report = TypeReport {
        rows_a: rows_a.len(),
        rows_b: rows_b.len(),
        ..TypeReport::default()
    };
    let mut left_a: Vec<&String> = Vec::new();
    for (id, row_a) in rows_a {
        match rows_b.get(id) {
            Some(row_b) if row_a == row_b => report.equal += 1,
            Some(row_b) => {
                report.changed += 1;
                note_changes(
                    id,
                    row_a,
                    row_b,
                    options,
                    show_values,
                    &mut report.changed_keys,
                    &mut report.examples,
                );
            }
            None => left_a.push(id),
        }
    }
    let mut left_b: Vec<&String> = rows_b
        .keys()
        .filter(|id| !rows_a.contains_key(*id))
        .collect();

    // re-identification: by universalIdentifier first, then by the content key
    let mut pairs: Vec<(&String, &String, bool)> = Vec::new();
    for by_universal in [true, false] {
        let derive = |row: &Value| -> Option<String> {
            if by_universal {
                universal_identifier(row)
            } else {
                content_keys.and_then(|keys| content_key(row, keys))
            }
        };
        let (matched, ambiguous, rest_a, rest_b) =
            match_by(&left_a, &left_b, rows_a, rows_b, &derive);
        report.reidentified.ambiguous += ambiguous;
        for (id_a, id_b) in matched {
            pairs.push((id_a, id_b, by_universal));
        }
        left_a = rest_a;
        left_b = rest_b;
    }
    for (id_a, id_b, by_universal) in pairs {
        let (Some(row_a), Some(row_b)) = (rows_a.get(id_a), rows_b.get(id_b)) else {
            continue;
        };
        if by_universal {
            report.reidentified.by_universal_identifier += 1;
        } else {
            report.reidentified.by_content_key += 1;
        }
        let label = format!("{id_a} -> {id_b}");
        let paths = note_changes(
            &label,
            row_a,
            row_b,
            options,
            show_values,
            &mut report.reidentified.changed_keys,
            &mut report.reidentified.examples,
        );
        if paths.iter().all(|path| path == "id") {
            report.reidentified.equal_but_for_id += 1;
        } else {
            report.reidentified.changed += 1;
        }
    }

    report.common_order_kept = common_order_kept(rows_a, rows_b);
    report.only_in_a = left_a.len();
    report.only_in_b = left_b.len();
    report.only_in_a_ids = left_a.iter().take(5).map(|id| id.to_string()).collect();
    report.only_in_b_ids = left_b.iter().take(5).map(|id| id.to_string()).collect();
    report
}

fn common_order_kept(
    rows_a: &BTreeMap<String, Value>,
    rows_b: &BTreeMap<String, Value>,
) -> Option<bool> {
    let place = |row: &Value| row.get("$ord").and_then(Value::as_i64);
    let mut common: Vec<(i64, i64)> = Vec::new();
    for (id, row_a) in rows_a {
        if let (Some(a), Some(b)) = (place(row_a), rows_b.get(id).and_then(place)) {
            common.push((a, b));
        }
    }
    if common.is_empty() {
        return None;
    }
    common.sort();
    Some(common.windows(2).all(|pair| pair[0].1 < pair[1].1))
}

type Matched<'a> = (
    Vec<(&'a String, &'a String)>,
    usize,
    Vec<&'a String>,
    Vec<&'a String>,
);

/// Pairs the rows of A and B that have a derived key exactly once on each side.
fn match_by<'a>(
    left_a: &[&'a String],
    left_b: &[&'a String],
    rows_a: &BTreeMap<String, Value>,
    rows_b: &BTreeMap<String, Value>,
    derive: &dyn Fn(&Value) -> Option<String>,
) -> Matched<'a> {
    let mut index_a: BTreeMap<String, Vec<&'a String>> = BTreeMap::new();
    for id in left_a {
        if let Some(key) = rows_a.get(*id).and_then(derive) {
            index_a.entry(key).or_default().push(*id);
        }
    }
    let mut index_b: BTreeMap<String, Vec<&'a String>> = BTreeMap::new();
    for id in left_b {
        if let Some(key) = rows_b.get(*id).and_then(derive) {
            index_b.entry(key).or_default().push(*id);
        }
    }
    let mut matched = Vec::new();
    let mut ambiguous = 0;
    let mut used_a: BTreeSet<&String> = BTreeSet::new();
    let mut used_b: BTreeSet<&String> = BTreeSet::new();
    for (key, ids_a) in &index_a {
        let Some(ids_b) = index_b.get(key) else {
            continue;
        };
        match (ids_a.as_slice(), ids_b.as_slice()) {
            ([id_a], [id_b]) => {
                matched.push((*id_a, *id_b));
                used_a.insert(*id_a);
                used_b.insert(*id_b);
            }
            _ => ambiguous += 1,
        }
    }
    let rest_a = left_a
        .iter()
        .copied()
        .filter(|id| !used_a.contains(id))
        .collect();
    let rest_b = left_b
        .iter()
        .copied()
        .filter(|id| !used_b.contains(id))
        .collect();
    (matched, ambiguous, rest_a, rest_b)
}

/// The paths at which two rows differ: counted once per row, a few examples kept. Returns the paths.
fn note_changes(
    label: &str,
    row_a: &Value,
    row_b: &Value,
    options: &Options,
    show_values: bool,
    counts: &mut BTreeMap<String, usize>,
    examples: &mut BTreeMap<String, Vec<Example>>,
) -> Vec<String> {
    let mut found: Vec<(String, Option<Value>, Option<Value>)> = Vec::new();
    diff_paths(row_a, row_b, "", options.depth, &mut found);
    let mut paths = Vec::new();
    let mut seen = BTreeSet::new();
    for (path, value_a, value_b) in found {
        if !seen.insert(path.clone()) {
            continue;
        }
        *counts.entry(path.clone()).or_insert(0) += 1;
        let shown = examples.entry(path.clone()).or_default();
        if shown.len() < options.examples {
            shown.push(Example {
                id: label.to_string(),
                a: value_a.filter(|_| show_values).map(|v| short(&v)),
                b: value_b.filter(|_| show_values).map(|v| short(&v)),
            });
        }
        paths.push(path);
    }
    paths
}

fn short(value: &Value) -> String {
    let text = value.to_string();
    if text.chars().count() > 160 {
        let cut: String = text.chars().take(160).collect();
        format!("{cut}...")
    } else {
        text
    }
}

fn join(prefix: &str, key: &str) -> String {
    if prefix.is_empty() {
        key.to_string()
    } else {
        format!("{prefix}.{key}")
    }
}

/// Where `a` and `b` differ: a path and both values there. Objects are followed by key, arrays of one length by `[]`
/// (every element under one path), down to `depth` levels.
fn diff_paths(
    a: &Value,
    b: &Value,
    prefix: &str,
    depth: usize,
    out: &mut Vec<(String, Option<Value>, Option<Value>)>,
) {
    if a == b {
        return;
    }
    match (a, b) {
        (Value::Object(map_a), Value::Object(map_b)) if depth > 0 => {
            let names: BTreeSet<&String> = map_a.keys().chain(map_b.keys()).collect();
            for name in names {
                let path = join(prefix, name);
                match (map_a.get(name), map_b.get(name)) {
                    (Some(x), Some(y)) => diff_paths(x, y, &path, depth - 1, out),
                    (Some(x), None) => {
                        out.push((format!("{path} (only in A)"), Some(x.clone()), None))
                    }
                    (None, Some(y)) => {
                        out.push((format!("{path} (only in B)"), None, Some(y.clone())))
                    }
                    (None, None) => {}
                }
            }
        }
        (Value::Array(list_a), Value::Array(list_b)) if depth > 0 => {
            let texts_a: Vec<String> = list_a.iter().map(Value::to_string).collect();
            let texts_b: Vec<String> = list_b.iter().map(Value::to_string).collect();
            if list_a.len() != list_b.len() {
                // the elements both lists hold, in the order each shows them
                let kept_a: Vec<&String> = texts_a.iter().filter(|t| texts_b.contains(t)).collect();
                let kept_b: Vec<&String> = texts_b.iter().filter(|t| texts_a.contains(t)).collect();
                let label = if kept_a == kept_b {
                    "(length)"
                } else {
                    "(length and order)"
                };
                out.push((
                    format!("{prefix}[] {label}"),
                    Some(Value::from(list_a.len())),
                    Some(Value::from(list_b.len())),
                ));
            } else {
                let mut sorted_a = texts_a.clone();
                let mut sorted_b = texts_b.clone();
                sorted_a.sort();
                sorted_b.sort();
                if sorted_a == sorted_b {
                    out.push((format!("{prefix}[] (order only)"), None, None));
                } else {
                    for (x, y) in list_a.iter().zip(list_b) {
                        diff_paths(x, y, &format!("{prefix}[]"), depth - 1, out);
                    }
                }
            }
        }
        _ => {
            let path = if prefix.is_empty() {
                "$".to_string()
            } else {
                prefix.to_string()
            };
            out.push((path, Some(a.clone()), Some(b.clone())));
        }
    }
}

fn compare_mark(a: Option<&Value>, b: Option<&Value>, depth: usize) -> MarkReport {
    let mut changes = Vec::new();
    if let (Some(x), Some(y)) = (a, b) {
        let mut found = Vec::new();
        diff_paths(x, y, "", depth, &mut found);
        for (key, value_a, value_b) in found {
            changes.push(MarkChange {
                key,
                a: value_a.map(|v| short(&v)),
                b: value_b.map(|v| short(&v)),
            });
        }
    }
    MarkReport {
        in_a: a.is_some(),
        in_b: b.is_some(),
        equal: a.is_some() && a == b,
        changes,
    }
}
