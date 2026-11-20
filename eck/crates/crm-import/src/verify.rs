//! `--verify`: `present(stored)` against what the API shows, key for key.

use std::collections::{BTreeMap, HashSet};
use std::time::Instant;

use serde_json::Value;
use uuid::Uuid;

use crm_core::document::{present, Data};
use crm_core::metadata::ObjectMetadata;
use crm_store::{Bindings, Store};

use crate::api::TwentyApi;
use crate::empty_text::{check_empty_text, tally, text_leaves, EmptyTextChecks, Tally};
use crate::fetch::{Pager, ReadFailure};
use crate::import::{canonical_record, drop_unstored, stored_rows};
use crate::selection::{records_query, selection_of, Selection};

/// One value that differs.
#[derive(Debug, Clone, PartialEq)]
pub struct Difference {
    pub object: String,
    pub id: String,
    /// A key (`"fText"`), a part (`"fAddress.addressLat"`), or `"<record>"`
    /// for a record present on one side only.
    pub key: String,
    /// What the store holds at that key (the stored form).
    pub stored: Value,
    /// What `present` makes of it.
    pub shown: Value,
    /// What the API showed.
    pub api: Value,
}

#[derive(Debug, Clone)]
pub struct ObjectVerify {
    pub object: String,
    /// Records compared (present on both sides).
    pub compared: u64,
    /// Values that differ, all of them.
    pub differences: u64,
    /// Records the API shows and the store lacks.
    pub missing_in_store: u64,
    /// Records the store holds and the API does not show.
    pub extra_in_store: u64,
    /// Records the API shows that do not canonicalize (the import rejected
    /// them as well; they cannot be in the store).
    pub rejected: u64,
    pub pages: u64,
    pub seconds: f64,
    /// Why the object could not be verified at all.
    pub unread: Option<String>,
    /// True when the reason is that the key may not read the object (not a
    /// failure of the check: the import listed it as not readable too).
    pub not_readable: bool,
    /// Per text field, the store's number of empty texts and nulls against
    /// the reference's (WP-052).
    pub empty_text: EmptyTextChecks,
}

impl ObjectVerify {
    pub fn is_clean(&self) -> bool {
        (self.unread.is_none() || self.not_readable)
            && self.differences == 0
            && self.missing_in_store == 0
            && self.extra_in_store == 0
            && self.empty_text.wrong().next().is_none()
    }
}

/// The differences kept for printing, and every difference counted by
/// (object, key) with the first example.
#[derive(Debug, Default)]
pub struct Findings {
    pub kept: Vec<Difference>,
    pub limit: usize,
    pub by_cause: BTreeMap<(String, String), (u64, Difference)>,
}

impl Findings {
    pub fn new(limit: usize) -> Self {
        Findings {
            kept: Vec::new(),
            limit,
            by_cause: BTreeMap::new(),
        }
    }

    fn add(&mut self, difference: Difference) {
        let cause = (difference.object.clone(), difference.key.clone());
        self.by_cause
            .entry(cause)
            .and_modify(|(count, _)| *count += 1)
            .or_insert_with(|| (1, difference.clone()));
        if self.kept.len() < self.limit {
            self.kept.push(difference);
        }
    }
}

/// The differences between what the API shows of a record and what
/// `present` makes of the stored document, over the keys and parts the
/// selection asked for.
pub fn compare_record(
    object: &ObjectMetadata,
    selection: &Selection,
    id: &str,
    stored: &Data,
    api: &Data,
) -> Vec<Difference> {
    let shown = present(object, stored);
    let mut out = Vec::new();
    let absent = || Value::String("<absent>".into());
    let mut check = |key: String, stored: Value, shown: Value, api: Value| {
        if shown != api {
            out.push(Difference {
                object: object.name_singular.clone(),
                id: id.to_string(),
                key,
                stored,
                shown,
                api,
            });
        }
    };
    for key in &selection.keys {
        match selection.parts.get(key) {
            Some(parts) => {
                for part in parts {
                    let part_of = |value: Option<&Value>| {
                        value
                            .and_then(|v| v.get(part))
                            .cloned()
                            .unwrap_or_else(absent)
                    };
                    check(
                        format!("{key}.{part}"),
                        part_of(stored.get(key)),
                        part_of(shown.get(key)),
                        part_of(api.get(key)),
                    );
                }
            }
            None => check(
                key.clone(),
                stored.get(key).cloned().unwrap_or_else(absent),
                shown.get(key).cloned().unwrap_or_else(absent),
                api.get(key).cloned().unwrap_or_else(absent),
            ),
        }
    }
    out
}

/// Reads every record of the object again from the API and compares it with
/// the store.
pub async fn verify_object(
    api: &dyn TwentyApi,
    store: &dyn Store,
    object: &ObjectMetadata,
    page: usize,
    findings: &mut Findings,
) -> ObjectVerify {
    let started = Instant::now();
    let mut result = ObjectVerify {
        object: object.name_plural.clone(),
        compared: 0,
        differences: 0,
        missing_in_store: 0,
        extra_in_store: 0,
        rejected: 0,
        pages: 0,
        seconds: 0.0,
        unread: None,
        not_readable: false,
        empty_text: EmptyTextChecks::default(),
    };
    let leaves = text_leaves(object);
    let mut tallies = vec![Tally::default(); leaves.len()];
    let selection = selection_of(object);
    let mut pager = Pager::new(api, object, records_query(object, &selection, page));
    let mut seen: HashSet<Uuid> = HashSet::new();

    loop {
        let nodes = match pager.next_page().await {
            Ok(Some(nodes)) => nodes,
            Ok(None) => break,
            Err(ReadFailure::NotReadable(why)) => {
                result.unread = Some(why);
                result.not_readable = true;
                break;
            }
            Err(ReadFailure::Failed(why)) => {
                result.unread = Some(why);
                break;
            }
        };
        let mut records: Vec<(Uuid, &Data)> = Vec::new();
        for node in &nodes {
            let Value::Object(api_record) = node else {
                result.rejected += 1;
                continue;
            };
            match canonical_record(object, node) {
                Ok((id, _)) => {
                    seen.insert(id);
                    records.push((id, api_record));
                }
                Err(_) => result.rejected += 1,
            }
        }
        let ids: Vec<String> = records.iter().map(|(id, _)| id.to_string()).collect();
        let rows = match stored_rows(store, object.id, &ids).await {
            Ok(rows) => rows,
            Err(e) => {
                result.unread = Some(format!("reading the store: {e}"));
                break;
            }
        };
        for (id, api_record) in records {
            let id = id.to_string();
            match rows.get(&id) {
                None => {
                    result.missing_in_store += 1;
                    findings.add(Difference {
                        object: object.name_singular.clone(),
                        id,
                        key: "<record>".into(),
                        stored: Value::String("<missing>".into()),
                        shown: Value::String("<missing>".into()),
                        api: Value::String("<present>".into()),
                    });
                }
                Some(row) => {
                    result.compared += 1;
                    tally(&leaves, &mut tallies, &row.data);
                    // The same exclusions as the import's: the API adds a
                    // file's signed `url` even when it is not selected.
                    let mut api_record = api_record.clone();
                    drop_unstored(object, &mut api_record);
                    for difference in
                        compare_record(object, &selection, &id, &row.data, &api_record)
                    {
                        result.differences += 1;
                        findings.add(difference);
                    }
                }
            }
        }
    }
    result.pages = pager.pages;

    // Records the store holds and the API did not show.
    if result.unread.is_none() {
        let mut bindings = Bindings::new();
        bindings.insert("t".into(), Value::String(crm_store::table_of(object.id)));
        let query = format!(
            "SELECT {} FROM type::table($t) ORDER BY id",
            crm_store::KEY_PROJECTION
        );
        match store.read(&query, bindings).await {
            Ok(answers) => {
                for row in answers
                    .first()
                    .and_then(Value::as_array)
                    .into_iter()
                    .flatten()
                {
                    let id = row.get("id").and_then(Value::as_str).unwrap_or_default();
                    let known = Uuid::parse_str(id).is_ok_and(|id| seen.contains(&id));
                    if !known {
                        result.extra_in_store += 1;
                        findings.add(Difference {
                            object: object.name_singular.clone(),
                            id: id.to_string(),
                            key: "<record>".into(),
                            stored: Value::String("<present>".into()),
                            shown: Value::String("<present>".into()),
                            api: Value::String("<missing>".into()),
                        });
                    }
                }
            }
            Err(e) => result.unread = Some(format!("listing the store: {e}")),
        }
    }
    // The empty texts: `''` and null told apart, field by field (the API shows both as `""`, so the comparison
    // above cannot see them).
    if result.unread.is_none() && result.missing_in_store == 0 && result.extra_in_store == 0 {
        if let Some(total) = pager.total {
            result.empty_text = check_empty_text(api, object, total, &tallies).await;
            for check in result.empty_text.wrong() {
                let counts = |t: Tally| serde_json::json!({"empty": t.empty, "null": t.null});
                findings.add(Difference {
                    object: object.name_singular.clone(),
                    id: "<counts>".into(),
                    key: format!("{} (empty text, null)", check.leaf),
                    stored: counts(check.store),
                    shown: counts(check.store),
                    api: counts(check.reference),
                });
            }
        }
    }
    result.seconds = started.elapsed().as_secs_f64();
    result
}
