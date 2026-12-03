//! Continuity of two stores of ONE lineage - a live store and the store migrated from it (WP-071 stage 2b-2b; F09-5, F08-3).
//!
//! The identity (sessions, password and key hashes, login tokens, throttle rows) and the two journals must be what the
//! live store had: a migration that re-keys a session or rewrites an event has broken the lineage even when every
//! workspace row is right. Everything is compared **inside the program**: a row is read, reduced to a digest, and only
//! counts and an equal / different verdict are ever shown - no hash, no token, no event content leaves it.

use std::collections::BTreeMap;
use std::path::Path;

use anyhow::{anyhow, Context, Result};
use serde::Serialize;
use serde_json::Value;
use sha2::{Digest, Sha256};
use surrealdb::engine::local::{Db, SurrealKv};
use surrealdb::types::Value as DbValue;
use surrealdb::Surreal;

const NAMESPACE: &str = "eck";
const DATABASE: &str = "crm";

/// The tables a lineage keeps, and whether the second store may hold more rows than the first: the journals go on, the
/// identity is exactly the live store's.
pub const CONTINUITY_TABLES: &[(&str, bool)] = &[
    ("crm_auth_user", false),
    ("crm_auth_membership", false),
    ("crm_auth_session", false),
    ("crm_auth_login_token", false),
    ("crm_auth_api_key", false),
    ("crm_auth_attempt", false),
    ("crm_event", true),
    ("crm_state_event", true),
];

type Digest32 = [u8; 32];

/// What one table holds, as digests: per row key a digest of the whole row and, for a row that carries a hash, of its hashes.
#[derive(Debug, Clone, Default)]
pub struct TableDigests {
    pub rows: BTreeMap<String, (Digest32, Option<Digest32>)>,
}

/// A store read for the continuity check. Holds digests and two counters, nothing readable.
#[derive(Debug, Clone, Default)]
pub struct Continuity {
    pub label: String,
    pub tables: BTreeMap<String, TableDigests>,
    pub origin: Option<Digest32>,
    pub schema: Option<i64>,
    pub event_counter: Option<i64>,
    pub state_counter: Option<i64>,
}

#[derive(Debug, Clone, Serialize, Default, PartialEq)]
pub struct TableContinuity {
    pub rows_live: usize,
    pub rows_other: usize,
    /// Rows of the live store the other holds with the same key and the same content.
    pub equal: usize,
    pub different: usize,
    pub only_in_live: usize,
    /// More rows than the live store had: allowed for a journal (the old range is what is compared), not for the identity.
    pub only_in_other: usize,
    /// Rows of the live store that carry a hash (a password, a session, a key, a token).
    pub hash_rows_live: usize,
    pub hashes_equal: usize,
    pub hashes_different: usize,
    /// No row of the live store lost or changed and, for the identity, none added.
    pub continuous: bool,
}

#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct ContinuityReport {
    pub live: String,
    pub other: String,
    pub tables: BTreeMap<String, TableContinuity>,
    /// The store's origin (the id its event sequences are scoped by) is the live store's.
    pub origin_equal: bool,
    pub schema_equal: bool,
    pub event_counter_live: Option<i64>,
    pub event_counter_other: Option<i64>,
    pub state_counter_live: Option<i64>,
    pub state_counter_other: Option<i64>,
    /// Both counters are the live store's or ahead of it.
    pub counters_not_behind: bool,
    pub continuous: bool,
}

/// Reads a store directory (`store/` of SurrealKV) for the check. Open a copy.
pub async fn load_continuity_dir(dir: &Path, label: &str) -> Result<Continuity> {
    let store = dir.join("store");
    if !store.join("manifest").exists() {
        return Err(anyhow!(
            "there is no store at {}: no `manifest` (nothing is created)",
            store.display()
        ));
    }
    let db = Surreal::new::<SurrealKv>(store.clone())
        .await
        .with_context(|| format!("opening {}", store.display()))?;
    load_continuity_from_db(&db, label).await
}

pub async fn load_continuity_from_db(db: &Surreal<Db>, label: &str) -> Result<Continuity> {
    db.use_ns(NAMESPACE).use_db(DATABASE).await?;
    let mut result = Continuity {
        label: label.to_string(),
        ..Continuity::default()
    };
    let info = query(db, "INFO FOR DB", None).await?;
    let names: Vec<String> = info
        .first()
        .and_then(|v| v.get("tables"))
        .and_then(Value::as_object)
        .map(|tables| tables.keys().cloned().collect())
        .unwrap_or_default();
    let has = |name: &str| names.iter().any(|t| t == name);
    for (table, _) in CONTINUITY_TABLES {
        if !has(table) {
            continue;
        }
        let rows = query(
            db,
            "SELECT record::id(id) AS __row, * FROM type::table($t)",
            Some(table),
        )
        .await?;
        let mut digests = TableDigests::default();
        for mut row in rows {
            let rid = match &row {
                Value::Object(map) => text_of(map.get("__row")),
                _ => String::new(),
            };
            // a journal row is told by its sequence number, the origin being part of the row (`__row` is ours: an event has a column `rid`)
            let key = match row.get("seq").and_then(Value::as_i64) {
                Some(seq) => format!("{seq:020}"),
                None => rid,
            };
            if let Value::Object(map) = &mut row {
                map.remove("id");
                map.remove("__row");
            }
            let mut hashes = BTreeMap::new();
            collect_hashes(&row, "", &mut hashes);
            let hash_digest = (!hashes.is_empty())
                .then(|| digest(&canonical(&Value::Object(hashes.into_iter().collect()))));
            digests
                .rows
                .insert(key, (digest(&canonical(&row)), hash_digest));
        }
        result.tables.insert((*table).to_string(), digests);
    }
    if has("crm_meta") {
        for row in query(db, "SELECT * FROM crm_meta", None).await? {
            if let Some(origin) = row.get("origin").and_then(Value::as_str) {
                result.origin = Some(digest(origin));
            }
            result.schema = row.get("schema").and_then(Value::as_i64);
            result.event_counter = row.get("seq").and_then(Value::as_i64);
        }
    }
    if has("crm_state_seq") {
        for row in query(db, "SELECT * FROM crm_state_seq", None).await? {
            result.state_counter = row.get("seq").and_then(Value::as_i64);
        }
    }
    Ok(result)
}

/// Compares two reads. Pure: the tests build them by hand.
pub fn check_continuity(live: &Continuity, other: &Continuity) -> ContinuityReport {
    let mut tables = BTreeMap::new();
    for (table, may_grow) in CONTINUITY_TABLES {
        let empty = TableDigests::default();
        let rows_live = live.tables.get(*table).unwrap_or(&empty);
        let rows_other = other.tables.get(*table).unwrap_or(&empty);
        let mut report = TableContinuity {
            rows_live: rows_live.rows.len(),
            rows_other: rows_other.rows.len(),
            ..TableContinuity::default()
        };
        for (key, (row, hashes)) in &rows_live.rows {
            if hashes.is_some() {
                report.hash_rows_live += 1;
            }
            match rows_other.rows.get(key) {
                None => report.only_in_live += 1,
                Some((other_row, other_hashes)) => {
                    if row == other_row {
                        report.equal += 1;
                    } else {
                        report.different += 1;
                    }
                    if hashes.is_some() {
                        if hashes == other_hashes {
                            report.hashes_equal += 1;
                        } else {
                            report.hashes_different += 1;
                        }
                    }
                }
            }
        }
        report.only_in_other = rows_other
            .rows
            .keys()
            .filter(|key| !rows_live.rows.contains_key(*key))
            .count();
        report.continuous = report.different == 0
            && report.only_in_live == 0
            && report.hashes_different == 0
            && (*may_grow || report.only_in_other == 0);
        tables.insert((*table).to_string(), report);
    }
    let not_behind = |a: Option<i64>, b: Option<i64>| match (a, b) {
        (Some(x), Some(y)) => y >= x,
        (None, _) => true,
        (Some(_), None) => false,
    };
    let origin_equal = live.origin == other.origin;
    let schema_equal = live.schema == other.schema;
    let counters_not_behind = not_behind(live.event_counter, other.event_counter)
        && not_behind(live.state_counter, other.state_counter);
    let continuous = tables.values().all(|t| t.continuous) && origin_equal && counters_not_behind;
    ContinuityReport {
        live: live.label.clone(),
        other: other.label.clone(),
        tables,
        origin_equal,
        schema_equal,
        event_counter_live: live.event_counter,
        event_counter_other: other.event_counter,
        state_counter_live: live.state_counter,
        state_counter_other: other.state_counter,
        counters_not_behind,
        continuous,
    }
}

/// The text of a continuity report: counts and verdicts, never a value.
pub fn continuity_summary(report: &ContinuityReport) -> String {
    let verdict = |ok: bool| if ok { "equal" } else { "DIFFERENT" };
    let mut out = format!("live: {}\nother: {}\n\n", report.live, report.other);
    for (table, t) in &report.tables {
        out.push_str(&format!(
            "{table}: live {} other {} | equal {} different {} only live {} only other {} | hash rows {} equal {} different {} | {}\n",
            t.rows_live,
            t.rows_other,
            t.equal,
            t.different,
            t.only_in_live,
            t.only_in_other,
            t.hash_rows_live,
            t.hashes_equal,
            t.hashes_different,
            if t.continuous { "continuous" } else { "BROKEN" },
        ));
    }
    out.push_str(&format!(
        "\norigin: {}\nschema: {}\nevent counter: live {:?} other {:?}\nstate counter: live {:?} other {:?}\ncounters not behind: {}\nlineage: {}\n",
        verdict(report.origin_equal),
        verdict(report.schema_equal),
        report.event_counter_live,
        report.event_counter_other,
        report.state_counter_live,
        report.state_counter_other,
        report.counters_not_behind,
        if report.continuous { "continuous" } else { "BROKEN" },
    ));
    out
}

/// The values under a key that names a hash, a secret, a password or a token (a session's `*_hash` columns, a user's
/// password hash, a key's `secret_hash`), by their path.
fn collect_hashes(value: &Value, path: &str, out: &mut BTreeMap<String, Value>) {
    if let Value::Object(map) = value {
        for (key, inner) in map {
            let at = if path.is_empty() {
                key.clone()
            } else {
                format!("{path}.{key}")
            };
            let lower = key.to_lowercase();
            let secret = ["hash", "secret", "password", "token"]
                .iter()
                .any(|word| lower.contains(word));
            match inner {
                Value::Null => {}
                Value::String(text) if text.is_empty() => {}
                _ if secret => {
                    out.insert(at, inner.clone());
                }
                _ => collect_hashes(inner, &at, out),
            }
        }
    }
}

/// JSON with the keys in order, so two reads of one row digest alike.
fn canonical(value: &Value) -> String {
    match value {
        Value::Object(map) => {
            let sorted: BTreeMap<&String, &Value> = map.iter().collect();
            let parts: Vec<String> = sorted
                .iter()
                .map(|(key, inner)| {
                    format!("{}:{}", Value::String((*key).clone()), canonical(inner))
                })
                .collect();
            format!("{{{}}}", parts.join(","))
        }
        Value::Array(list) => format!(
            "[{}]",
            list.iter().map(canonical).collect::<Vec<_>>().join(",")
        ),
        other => other.to_string(),
    }
}

fn digest(text: &str) -> Digest32 {
    let mut hasher = Sha256::new();
    hasher.update(text.as_bytes());
    hasher.finalize().into()
}

fn text_of(value: Option<&Value>) -> String {
    match value {
        Some(Value::String(s)) => s.clone(),
        Some(Value::Null) | None => String::new(),
        Some(other) => other.to_string(),
    }
}

async fn query(db: &Surreal<Db>, statement: &str, table: Option<&str>) -> Result<Vec<Value>> {
    let mut prepared = db.query(statement);
    if let Some(table) = table {
        prepared = prepared.bind(("t", table.to_string()));
    }
    let mut answer = prepared
        .await
        .with_context(|| format!("query `{statement}`"))?;
    let value: DbValue = answer
        .take(0)
        .with_context(|| format!("reading the answer of `{statement}`"))?;
    Ok(match value.into_json_value() {
        Value::Array(rows) => rows,
        Value::Null => Vec::new(),
        other => vec![other],
    })
}
