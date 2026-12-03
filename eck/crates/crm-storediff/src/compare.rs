use std::borrow::Cow;
use std::collections::{BTreeMap, BTreeSet};

use serde::Serialize;
use serde_json::Value;
use sha2::{Digest, Sha256};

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
    /// Leave `$rev` out of the comparison of records (a native write bumps it and an import gives 1, so the revision of
    /// an edited store is checked against the store's own lineage instead: [`check_rev_against_live`]).
    pub ignore_record_rev: bool,
}

impl Default for Options {
    fn default() -> Self {
        Options {
            content_keys: ContentKeys::new(),
            examples: 2,
            depth: 3,
            hide_values_of: vec![PART_RECORDS.to_string()],
            ignore_record_rev: false,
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
    /// Rows whose id, with the ids of the id map put in, is a row of B (a root asked by an id of a re-identified row).
    pub by_mapped_id: usize,
    /// Of them, equal but for the id.
    pub equal_but_for_id: usize,
    /// Of them, changed in more than the id.
    pub changed: usize,
    /// Paths that changed among them (the id included), with the number of pairs.
    pub changed_keys: BTreeMap<String, usize>,
    pub examples: BTreeMap<String, Vec<Example>>,
    pub changed_digests: BTreeMap<String, String>,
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
    /// Per changed path, a digest of the ids (A's) of the rows that changed there: two reports of one lineage name
    /// the same rows when the digests are equal.
    pub changed_digests: BTreeMap<String, String>,
    pub reidentified: Reidentified,
    pub only_in_a: usize,
    pub only_in_b: usize,
    pub only_in_a_ids: Vec<String>,
    pub only_in_b_ids: Vec<String>,
    /// A digest of all the ids of the rows only in A (only in B): the same rows, when two reports agree.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub only_in_a_digest: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub only_in_b_digest: Option<String>,
    /// For rows that carry `$ord` (view rows): whether the rows both stores hold come in the same order in both.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub common_order_kept: Option<bool>,
}

impl TypeReport {
    pub fn differs(&self) -> bool {
        self.changed > 0
            || self.only_in_a > 0
            || self.only_in_b > 0
            || self.reidentified.by_universal_identifier
                + self.reidentified.by_content_key
                + self.reidentified.by_mapped_id
                > 0
    }

    /// A difference that is more than an id: a changed row, a row only on one side, an ambiguous key. A row that
    /// is equal once the id map is put in (re-identified, `equal_but_for_id`) is not one.
    pub fn substantive(&self) -> usize {
        self.changed
            + self.reidentified.changed
            + self.only_in_a
            + self.only_in_b
            + self.reidentified.ambiguous
    }
}

/// The one-to-one map of ids that the two stores made independently for the same row (paired by `universalIdentifier`
/// or the content key), put into every reference to them before rows are compared.
#[derive(Debug, Clone, Serialize, Default, PartialEq)]
pub struct IdMapReport {
    pub pairs: usize,
    /// Pairs that would have made the map many-to-one or given one id two partners: left out of the map.
    pub conflicts: usize,
    pub by_part: BTreeMap<String, usize>,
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
    pub id_map: IdMapReport,
    /// Set by the caller that has the store the revisions descend from ([`check_rev_against_live`]).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub rev_against_live: Option<RevReport>,
}

impl Report {
    /// Every difference of the report is an id (a re-identified row equal once the id map is put in), a mark or a table
    /// count: no changed row, no row on one side only.
    pub fn equal_but_for_ids(&self) -> bool {
        self.parts
            .values()
            .all(|types| types.values().all(|t| t.substantive() == 0))
    }
}

/// Compares two snapshots. Pure.
pub fn compare(a: &Snapshot, b: &Snapshot, options: &Options) -> Report {
    let empty: BTreeMap<String, BTreeMap<String, Value>> = BTreeMap::new();
    let part_names: BTreeSet<&String> = a.parts.keys().chain(b.parts.keys()).collect();
    let mut kinds: Vec<(&String, &String)> = Vec::new();
    for part in &part_names {
        let types_a = a.parts.get(*part).unwrap_or(&empty);
        let types_b = b.parts.get(*part).unwrap_or(&empty);
        let type_names: BTreeSet<&String> = types_a.keys().chain(types_b.keys()).collect();
        for ty in type_names {
            kinds.push((*part, ty));
        }
    }

    // The id map: rows paired by `universalIdentifier` or the content key give the ids the stores made independently.
    // A content key can name an id (a view field group by its view), so the pairing is repeated until the map is stable.
    let mut map = IdMap::default();
    for _ in 0..MAX_PAIRING_ROUNDS {
        let mut grew = false;
        for (part, ty) in &kinds {
            let keys = options.content_keys.get(part, ty);
            let pairing = pair_rows(rows_of(a, part, ty), rows_of(b, part, ty), keys, &map);
            for (id_a, id_b, how) in &pairing.pairs {
                if *how != How::MappedId && map.insert(part, id_a, id_b, *how) {
                    grew = true;
                }
            }
        }
        if !grew {
            break;
        }
    }
    let drop_keys: &[&str] = if options.ignore_record_rev {
        &["$rev"]
    } else {
        &[]
    };
    let prep = Prep {
        map: &map,
        drop_keys,
    };

    let mut parts: BTreeMap<String, BTreeMap<String, TypeReport>> = BTreeMap::new();
    for (part, ty) in &kinds {
        let rows_a = rows_of(a, part, ty);
        let rows_b = rows_of(b, part, ty);
        let keys = options.content_keys.get(part, ty);
        let pairing = pair_rows(rows_a, rows_b, keys, &map);
        let show_values = !options.hide_values_of.contains(*part);
        parts.entry((*part).clone()).or_default().insert(
            (*ty).clone(),
            compare_type(rows_a, rows_b, &pairing, &prep, options, show_values),
        );
    }

    let mut marks = BTreeMap::new();
    let mark_names: BTreeSet<&String> = a.marks.keys().chain(b.marks.keys()).collect();
    for name in mark_names {
        marks.insert(
            name.clone(),
            compare_mark(
                a.marks
                    .get(name)
                    .map(|mark| prep.side_a(mark, false))
                    .as_deref(),
                b.marks.get(name),
                options.depth,
            ),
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
        id_map: IdMapReport {
            pairs: map.forward.len(),
            conflicts: map.conflicts,
            by_part: map.by_part.clone(),
        },
        rev_against_live: None,
    }
}

static EMPTY_ROWS: BTreeMap<String, Value> = BTreeMap::new();

fn rows_of<'a>(snapshot: &'a Snapshot, part: &str, ty: &str) -> &'a BTreeMap<String, Value> {
    snapshot
        .parts
        .get(part)
        .and_then(|types| types.get(ty))
        .unwrap_or(&EMPTY_ROWS)
}
const MAX_PAIRING_ROUNDS: usize = 6;

#[derive(Debug, Clone, Copy, PartialEq)]
enum How {
    UniversalIdentifier,
    ContentKey,
    MappedId,
}

/// The ids A and B made independently for one row, one to one. Never an id of B that two ids of A name, never an id
/// of A with two partners: such a pair is counted as a conflict and left out.
#[derive(Debug, Default)]
struct IdMap {
    forward: BTreeMap<String, String>,
    /// How each pair was found, so a later pass that finds it through the map still reports how.
    how: BTreeMap<String, How>,
    backward: BTreeMap<String, String>,
    conflicts: usize,
    by_part: BTreeMap<String, usize>,
}

impl IdMap {
    /// True when the pair is new.
    fn insert(&mut self, part: &str, id_a: &str, id_b: &str, how: How) -> bool {
        match (self.forward.get(id_a), self.backward.get(id_b)) {
            (Some(known_b), Some(known_a)) if known_b == id_b && known_a == id_a => false,
            (None, None) => {
                self.forward.insert(id_a.to_string(), id_b.to_string());
                self.backward.insert(id_b.to_string(), id_a.to_string());
                self.how.insert(id_a.to_string(), how);
                *self.by_part.entry(part.to_string()).or_insert(0) += 1;
                true
            }
            _ => {
                self.conflicts += 1;
                false
            }
        }
    }

    fn is_empty(&self) -> bool {
        self.forward.is_empty()
    }

    /// `text` with every id of A it holds (a whole value or inside a longer text) turned into B's.
    fn text(&self, text: &str) -> Option<String> {
        if self.is_empty() || text.len() < UUID_LEN {
            return None;
        }
        let bytes = text.as_bytes();
        let mut out = String::new();
        let mut copied = 0;
        let mut at = 0;
        let mut changed = false;
        while at + UUID_LEN <= bytes.len() {
            if is_uuid_at(bytes, at) {
                if let Some(partner) = text
                    .get(at..at + UUID_LEN)
                    .and_then(|id| self.forward.get(id))
                {
                    out.push_str(&text[copied..at]);
                    out.push_str(partner);
                    copied = at + UUID_LEN;
                    changed = true;
                }
                at += UUID_LEN;
            } else {
                at += 1;
            }
        }
        if !changed {
            return None;
        }
        out.push_str(&text[copied..]);
        Some(out)
    }

    /// `value` with the ids put in, in keys and in texts; `None` when nothing changed.
    fn value(&self, value: &Value) -> Option<Value> {
        if self.is_empty() {
            return None;
        }
        match value {
            Value::String(text) => self.text(text).map(Value::String),
            Value::Array(list) => {
                let mapped: Vec<Option<Value>> = list.iter().map(|v| self.value(v)).collect();
                if mapped.iter().all(Option::is_none) {
                    return None;
                }
                Some(Value::Array(
                    list.iter()
                        .zip(mapped)
                        .map(|(old, new)| new.unwrap_or_else(|| old.clone()))
                        .collect(),
                ))
            }
            Value::Object(entries) => {
                let mapped: Vec<(Option<String>, Option<Value>)> = entries
                    .iter()
                    .map(|(key, inner)| (self.text(key), self.value(inner)))
                    .collect();
                if mapped.iter().all(|(k, v)| k.is_none() && v.is_none()) {
                    return None;
                }
                let mut out = serde_json::Map::new();
                for ((key, inner), (new_key, new_inner)) in entries.iter().zip(mapped) {
                    out.insert(
                        new_key.unwrap_or_else(|| key.clone()),
                        new_inner.unwrap_or_else(|| inner.clone()),
                    );
                }
                Some(Value::Object(out))
            }
            _ => None,
        }
    }
}

const UUID_LEN: usize = 36;

fn is_uuid_at(bytes: &[u8], at: usize) -> bool {
    let Some(window) = bytes.get(at..at + UUID_LEN) else {
        return false;
    };
    window.iter().enumerate().all(|(i, byte)| match i {
        8 | 13 | 18 | 23 => *byte == b'-',
        _ => byte.is_ascii_digit() || (b'a'..=b'f').contains(byte),
    })
}

/// What is done to a row before it is compared: A's rows get the id map put in, every row loses `drop_keys`.
struct Prep<'a> {
    map: &'a IdMap,
    drop_keys: &'a [&'a str],
}

impl Prep<'_> {
    /// A's row. With `keep_own_id` the row's own top-level `id` stays as it is (a re-identified row is reported
    /// as one whose `id` differs); every other value, and every id inside it, is put through the map.
    fn side_a<'v>(&self, row: &'v Value, keep_own_id: bool) -> Cow<'v, Value> {
        let mapped = match (row, keep_own_id) {
            (Value::Object(entries), true) => {
                let mut changed = false;
                let mut out = serde_json::Map::new();
                for (key, inner) in entries {
                    if key == "id" {
                        out.insert(key.clone(), inner.clone());
                        continue;
                    }
                    let new_key = self.map.text(key);
                    let new_inner = self.map.value(inner);
                    changed |= new_key.is_some() || new_inner.is_some();
                    out.insert(
                        new_key.unwrap_or_else(|| key.clone()),
                        new_inner.unwrap_or_else(|| inner.clone()),
                    );
                }
                changed.then_some(Value::Object(out))
            }
            _ => self.map.value(row),
        };
        let base = match mapped {
            Some(value) => Cow::Owned(value),
            None => Cow::Borrowed(row),
        };
        self.dropped(base)
    }

    fn side_b<'v>(&self, row: &'v Value) -> Cow<'v, Value> {
        self.dropped(Cow::Borrowed(row))
    }

    fn dropped<'v>(&self, row: Cow<'v, Value>) -> Cow<'v, Value> {
        let has = |value: &Value| {
            value
                .as_object()
                .is_some_and(|entries| self.drop_keys.iter().any(|key| entries.contains_key(*key)))
        };
        if self.drop_keys.is_empty() || !has(&row) {
            return row;
        }
        let mut owned = row.into_owned();
        if let Value::Object(entries) = &mut owned {
            for key in self.drop_keys {
                entries.remove(*key);
            }
        }
        Cow::Owned(owned)
    }
}

fn universal_identifier(row: &Value) -> Option<String> {
    row.get("universalIdentifier")
        .and_then(Value::as_str)
        .map(str::to_string)
}

fn content_key(row: &Value, keys: &[String], map: Option<&IdMap>) -> Option<String> {
    let mut parts = Vec::with_capacity(keys.len());
    for key in keys {
        let value = row.get(key.as_str())?;
        let mapped = map.and_then(|m| m.value(value));
        parts.push(mapped.unwrap_or_else(|| value.clone()).to_string());
    }
    Some(parts.join("\u{1f}"))
}

struct Pairing<'a> {
    pairs: Vec<(&'a String, &'a String, How)>,
    ambiguous: usize,
    only_a: Vec<&'a String>,
    only_b: Vec<&'a String>,
}

/// The rows of A and B that no id in common matches, paired: by an id that the id map turns into a row of B (a root asked
/// by the id of a re-identified row), by `universalIdentifier`, then by the type's content key (A's values taken
/// through the id map: a view field group is its name in its view).
fn pair_rows<'a>(
    rows_a: &'a BTreeMap<String, Value>,
    rows_b: &'a BTreeMap<String, Value>,
    content_keys: Option<&Vec<String>>,
    map: &IdMap,
) -> Pairing<'a> {
    let mut left_a: Vec<&String> = rows_a
        .keys()
        .filter(|id| !rows_b.contains_key(*id))
        .collect();
    let mut left_b: Vec<&String> = rows_b
        .keys()
        .filter(|id| !rows_a.contains_key(*id))
        .collect();
    let mut pairs: Vec<(&String, &String, How)> = Vec::new();
    let mut ambiguous = 0;

    if !map.is_empty() {
        let by_text: BTreeMap<&str, &String> = left_b.iter().map(|id| (id.as_str(), *id)).collect();
        let mut used_b: BTreeSet<&String> = BTreeSet::new();
        let mut rest_a = Vec::new();
        for id_a in left_a {
            match map
                .text(id_a)
                .and_then(|mapped| by_text.get(mapped.as_str()).copied())
            {
                Some(id_b) if !used_b.contains(id_b) => {
                    used_b.insert(id_b);
                    // a pair the map was made of keeps the way it was found; a row only asked for by a mapped id is `MappedId`
                    let how = match (map.forward.get(id_a.as_str()), map.how.get(id_a.as_str())) {
                        (Some(partner), Some(found)) if partner == id_b => *found,
                        _ => How::MappedId,
                    };
                    pairs.push((id_a, id_b, how));
                }
                _ => rest_a.push(id_a),
            }
        }
        left_a = rest_a;
        left_b.retain(|id| !used_b.contains(id));
    }

    for how in [How::UniversalIdentifier, How::ContentKey] {
        let derive_a = |row: &Value| -> Option<String> {
            match how {
                How::UniversalIdentifier => universal_identifier(row),
                _ => content_keys.and_then(|keys| content_key(row, keys, Some(map))),
            }
        };
        let derive_b = |row: &Value| -> Option<String> {
            match how {
                How::UniversalIdentifier => universal_identifier(row),
                _ => content_keys.and_then(|keys| content_key(row, keys, None)),
            }
        };
        let (matched, unclear, rest_a, rest_b) =
            match_by(&left_a, &left_b, rows_a, rows_b, &derive_a, &derive_b);
        ambiguous += unclear;
        for (id_a, id_b) in matched {
            pairs.push((id_a, id_b, how));
        }
        left_a = rest_a;
        left_b = rest_b;
    }
    Pairing {
        pairs,
        ambiguous,
        only_a: left_a,
        only_b: left_b,
    }
}

fn compare_type(
    rows_a: &BTreeMap<String, Value>,
    rows_b: &BTreeMap<String, Value>,
    pairing: &Pairing<'_>,
    prep: &Prep<'_>,
    options: &Options,
    show_values: bool,
) -> TypeReport {
    let mut report = TypeReport {
        rows_a: rows_a.len(),
        rows_b: rows_b.len(),
        ..TypeReport::default()
    };
    let mut changed_ids: BTreeMap<String, Vec<String>> = BTreeMap::new();
    let mut pair_ids: BTreeMap<String, Vec<String>> = BTreeMap::new();
    for (id, row_a) in rows_a {
        let Some(row_b) = rows_b.get(id) else {
            continue;
        };
        let (mapped_a, plain_b) = (prep.side_a(row_a, false), prep.side_b(row_b));
        if *mapped_a == *plain_b {
            report.equal += 1;
        } else {
            report.changed += 1;
            note_changes(
                id,
                id,
                &mapped_a,
                &plain_b,
                options,
                show_values,
                Tally {
                    counts: &mut report.changed_keys,
                    examples: &mut report.examples,
                    ids: &mut changed_ids,
                },
            );
        }
    }
    report.reidentified.ambiguous = pairing.ambiguous;
    for (id_a, id_b, how) in &pairing.pairs {
        let (Some(row_a), Some(row_b)) = (rows_a.get(*id_a), rows_b.get(*id_b)) else {
            continue;
        };
        match how {
            How::UniversalIdentifier => report.reidentified.by_universal_identifier += 1,
            How::ContentKey => report.reidentified.by_content_key += 1,
            How::MappedId => report.reidentified.by_mapped_id += 1,
        }
        let label = format!("{id_a} -> {id_b}");
        let (mapped_a, plain_b) = (
            prep.side_a(row_a, *how != How::MappedId),
            prep.side_b(row_b),
        );
        let paths = note_changes(
            &label,
            id_a,
            &mapped_a,
            &plain_b,
            options,
            show_values,
            Tally {
                counts: &mut report.reidentified.changed_keys,
                examples: &mut report.reidentified.examples,
                ids: &mut pair_ids,
            },
        );
        if paths.iter().all(|path| path == "id") {
            report.reidentified.equal_but_for_id += 1;
        } else {
            report.reidentified.changed += 1;
        }
    }

    report.common_order_kept = common_order_kept(rows_a, rows_b);
    report.only_in_a = pairing.only_a.len();
    report.only_in_b = pairing.only_b.len();
    report.only_in_a_ids = pairing
        .only_a
        .iter()
        .take(5)
        .map(|id| id.to_string())
        .collect();
    report.only_in_b_ids = pairing
        .only_b
        .iter()
        .take(5)
        .map(|id| id.to_string())
        .collect();
    report.changed_digests = digests_of(changed_ids);
    report.reidentified.changed_digests = digests_of(pair_ids);
    let only_digest = |ids: &[&String]| {
        (!ids.is_empty()).then(|| ids_digest(ids.iter().map(|id| id.to_string()).collect()))
    };
    report.only_in_a_digest = only_digest(&pairing.only_a);
    report.only_in_b_digest = only_digest(&pairing.only_b);
    report
}

/// A short digest of a set of ids (sorted first): the same rows give the same digest in any report.
fn ids_digest(mut ids: Vec<String>) -> String {
    ids.sort();
    let mut hasher = Sha256::new();
    for id in &ids {
        hasher.update(id.as_bytes());
        hasher.update([0u8]);
    }
    hasher
        .finalize()
        .iter()
        .take(12)
        .map(|byte| format!("{byte:02x}"))
        .collect()
}

fn digests_of(by_path: BTreeMap<String, Vec<String>>) -> BTreeMap<String, String> {
    by_path
        .into_iter()
        .map(|(path, ids)| (path, ids_digest(ids)))
        .collect()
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
    derive_a: &dyn Fn(&Value) -> Option<String>,
    derive_b: &dyn Fn(&Value) -> Option<String>,
) -> Matched<'a> {
    let mut index_a: BTreeMap<String, Vec<&'a String>> = BTreeMap::new();
    for id in left_a {
        if let Some(key) = rows_a.get(*id).and_then(derive_a) {
            index_a.entry(key).or_default().push(*id);
        }
    }
    let mut index_b: BTreeMap<String, Vec<&'a String>> = BTreeMap::new();
    for id in left_b {
        if let Some(key) = rows_b.get(*id).and_then(derive_b) {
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

/// Where `note_changes` counts: per path, the rows that changed there, a few examples, and the ids of all of them.
struct Tally<'a> {
    counts: &'a mut BTreeMap<String, usize>,
    examples: &'a mut BTreeMap<String, Vec<Example>>,
    ids: &'a mut BTreeMap<String, Vec<String>>,
}

/// The paths at which two rows differ: counted once per row, a few examples kept. Returns the paths.
fn note_changes(
    label: &str,
    row_id: &str,
    row_a: &Value,
    row_b: &Value,
    options: &Options,
    show_values: bool,
    tally: Tally<'_>,
) -> Vec<String> {
    let mut found: Vec<(String, Option<Value>, Option<Value>)> = Vec::new();
    diff_paths(row_a, row_b, "", options.depth, &mut found);
    let mut paths = Vec::new();
    let mut seen = BTreeSet::new();
    for (path, value_a, value_b) in found {
        if !seen.insert(path.clone()) {
            continue;
        }
        *tally.counts.entry(path.clone()).or_insert(0) += 1;
        tally
            .ids
            .entry(path.clone())
            .or_default()
            .push(row_id.to_string());
        let shown = tally.examples.entry(path.clone()).or_default();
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

/// The revisions of a migrated store's records against the store they descend from (F07-1): a native write bumps `$rev`,
/// an import gives 1, so a migrated store is checked against its own lineage, not against the expected store.
#[derive(Debug, Clone, Serialize, Default, PartialEq)]
pub struct RevReport {
    /// Rows in both the migrated store and the live store.
    pub checked: usize,
    pub equal: usize,
    pub different: usize,
    /// `type/id` of the first five rows of the migrated store whose revision is not the live store's.
    pub different_rows: Vec<String>,
    pub only_in_migrated: usize,
    pub only_in_live: usize,
    /// Migrated rows whose revision is above 1 (a native write the migration carried).
    pub above_one: usize,
    /// Rows both the migrated and the expected store hold whose revisions differ (the rows the workspace wrote).
    pub differs_from_expected: usize,
    /// Of them, the rows whose revision is not the live store's either: must be 0.
    pub differs_from_expected_and_live: usize,
}

/// `migrated` and `live` are snapshots of two stores of one lineage; `expected` (optional) is the import of the
/// reference that the migrated store is compared with.
pub fn check_rev_against_live(
    migrated: &Snapshot,
    live: &Snapshot,
    expected: Option<&Snapshot>,
) -> RevReport {
    let rev = |row: &Value| row.get("$rev").and_then(Value::as_i64);
    let mut report = RevReport::default();
    let empty: BTreeMap<String, BTreeMap<String, Value>> = BTreeMap::new();
    let (rows_m, rows_l) = (
        migrated.parts.get(PART_RECORDS).unwrap_or(&empty),
        live.parts.get(PART_RECORDS).unwrap_or(&empty),
    );
    let rows_e = expected.and_then(|snapshot| snapshot.parts.get(PART_RECORDS));
    for (ty, rows) in rows_m {
        for (id, row) in rows {
            let live_row = rows_l.get(ty).and_then(|r| r.get(id));
            let mine = rev(row);
            if mine.is_some_and(|n| n > 1) {
                report.above_one += 1;
            }
            match live_row {
                None => report.only_in_migrated += 1,
                Some(other) => {
                    report.checked += 1;
                    if mine == rev(other) {
                        report.equal += 1;
                    } else {
                        report.different += 1;
                        if report.different_rows.len() < 5 {
                            report.different_rows.push(format!("{ty}/{id}"));
                        }
                    }
                }
            }
            let expected_row = rows_e
                .and_then(|types| types.get(ty))
                .and_then(|r| r.get(id));
            if let Some(theirs) = expected_row {
                if mine != rev(theirs) {
                    report.differs_from_expected += 1;
                    if live_row.map(rev) != Some(mine) {
                        report.differs_from_expected_and_live += 1;
                    }
                }
            }
        }
    }
    for (ty, rows) in rows_l {
        for id in rows.keys() {
            if rows_m.get(ty).and_then(|r| r.get(id)).is_none() {
                report.only_in_live += 1;
            }
        }
    }
    report
}
