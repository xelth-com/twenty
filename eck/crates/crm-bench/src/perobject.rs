//! Layout D of WP-046: one table per object, `crm_r_<object id, 32 hex digits>`,
//! the record id is the record's UUID, a row holds `data` and `rev` and
//! nothing else (the workspace is not part of the name or the key: an
//! object's id is unique across workspaces).
//!
//! This lives in the benchmark only. It talks to the embedded engine through
//! the SDK directly, on a store directory of its own (SurrealKV allows one
//! owner per directory): `crm-store` has no door for it and gets none. What
//! it gives:
//!
//! - a bulk load, `INSERT INTO <table> $rows RETURN NONE` in batches. **This
//!   path writes no events**: it is the fastest correct path the SDK offers
//!   for putting rows in, not `Store::apply`;
//! - `apply`, a write in the shape of `crm_store`'s `apply` (read the rows,
//!   write them, read them back, in one transaction), with or without the
//!   event of each change, so that what one event adds to a write can be
//!   measured;
//! - `read`, the same read-only transaction and the same JSON conversion as
//!   `StandaloneStore::read`, so that a query costs the same envelope in both
//!   layouts.

use std::collections::HashMap;
use std::path::Path;
use std::time::Duration;

use async_trait::async_trait;
use crm_store::{
    Applied, Bindings, Change, ConflictReason, Data, Event, IndexSpec, IndexState, RecordKey,
    Store, StoreError, WriteBatch,
};
use surrealdb::engine::local::{Db, SurrealKv};
use surrealdb::types::{Number, Object, RecordId, SurrealValue, Value};
use surrealdb::Surreal;
use tokio::sync::Mutex;
use uuid::Uuid;

use crate::generate::table_of;

const NAMESPACE: &str = "eck";
const DATABASE: &str = "crm";
const EVENT_TABLE: &str = "crm_event";

/// Meta and event tables, as `crm-store` defines them.
const BASE_DEFINITIONS: &str = "
DEFINE TABLE IF NOT EXISTS crm_meta SCHEMAFULL;
DEFINE FIELD IF NOT EXISTS origin ON crm_meta TYPE string;
DEFINE FIELD IF NOT EXISTS schema ON crm_meta TYPE int;
DEFINE FIELD IF NOT EXISTS seq ON crm_meta TYPE int;
DEFINE TABLE IF NOT EXISTS crm_event SCHEMAFULL;
DEFINE FIELD IF NOT EXISTS origin ON crm_event TYPE string;
DEFINE FIELD IF NOT EXISTS seq ON crm_event TYPE int;
DEFINE FIELD IF NOT EXISTS batch ON crm_event TYPE string;
DEFINE FIELD IF NOT EXISTS workspace ON crm_event TYPE string;
DEFINE FIELD IF NOT EXISTS object ON crm_event TYPE string;
DEFINE FIELD IF NOT EXISTS rid ON crm_event TYPE string;
DEFINE FIELD IF NOT EXISTS kind ON crm_event TYPE string
    ASSERT $value IN ['created', 'updated', 'deleted', 'restored', 'destroyed'];
DEFINE FIELD IF NOT EXISTS before ON crm_event TYPE null | object FLEXIBLE;
DEFINE FIELD IF NOT EXISTS after ON crm_event TYPE null | object FLEXIBLE;
DEFINE FIELD IF NOT EXISTS actor ON crm_event TYPE any;
DEFINE FIELD IF NOT EXISTS at ON crm_event TYPE string;
";

pub struct PerStore {
    db: Surreal<Db>,
    origin: String,
    read_timeout: Duration,
    apply_lock: Mutex<()>,
}

fn err(e: surrealdb::Error) -> StoreError {
    StoreError::Unavailable(e.to_string())
}

impl PerStore {
    /// Opens (creating if absent) the layout-D store in `path`.
    pub async fn open(path: &Path, read_timeout: Duration) -> Result<Self, StoreError> {
        let db = Surreal::new::<SurrealKv>(path.to_path_buf())
            .await
            .map_err(err)?;
        db.use_ns(NAMESPACE).use_db(DATABASE).await.map_err(err)?;
        let store = PerStore {
            db,
            origin: String::new(),
            read_timeout,
            apply_lock: Mutex::new(()),
        };
        store.ddl(BASE_DEFINITIONS).await?;
        let mut res = store
            .db
            .query("SELECT origin, seq FROM crm_meta:store")
            .await
            .map_err(err)?;
        let rows = into_rows(res.take::<Value>(0).map_err(err)?);
        let origin = match rows.into_iter().next() {
            Some(Value::Object(row)) => match row.get("origin") {
                Some(Value::String(s)) => s.clone(),
                _ => {
                    return Err(StoreError::Unavailable(
                        "crm_meta:store has no origin".into(),
                    ))
                }
            },
            _ => {
                let origin = Uuid::new_v4().to_string();
                let mut content = Object::new();
                content.insert("origin", origin.clone());
                content.insert("schema", 1i64);
                content.insert("seq", 0i64);
                let mut created = store
                    .db
                    .query("CREATE crm_meta:store CONTENT $content")
                    .bind(("content", Value::Object(content)))
                    .await
                    .map_err(err)?;
                created.take::<Value>(0).map_err(err)?;
                origin
            }
        };
        Ok(PerStore { origin, ..store })
    }

    /// Definition statements on the writing session; every statement checked.
    pub async fn ddl(&self, statements: &str) -> Result<(), StoreError> {
        let mut defined = self.db.query(statements).await.map_err(err)?;
        for index in 0..defined.num_statements() {
            defined
                .take::<Value>(index)
                .map_err(|e| StoreError::Unavailable(format!("statement {index} refused: {e}")))?;
        }
        Ok(())
    }

    /// The table of an object, with `data` and `rev` defined as in the one
    /// table.
    pub async fn create_table(&self, table: &str) -> Result<(), StoreError> {
        self.ddl(&format!(
            "DEFINE TABLE IF NOT EXISTS {table} SCHEMAFULL;
             DEFINE FIELD IF NOT EXISTS data ON {table} TYPE object FLEXIBLE;
             DEFINE FIELD IF NOT EXISTS rev ON {table} TYPE int;"
        ))
        .await
    }

    /// The bulk path: `rows` (all of one object) in one `INSERT`. No events.
    pub async fn insert_rows(
        &self,
        table: &str,
        rows: &[(RecordKey, Data)],
    ) -> Result<(), StoreError> {
        let values: Vec<Value> = rows
            .iter()
            .map(|(key, data)| {
                let mut row = Object::new();
                row.insert(
                    "id",
                    Value::RecordId(RecordId::new(table, key.id.to_string())),
                );
                row.insert("data", serde_json::Value::Object(data.clone()).into_value());
                row.insert("rev", 1i64);
                Value::Object(row)
            })
            .collect();
        let mut res = self
            .db
            .query(format!("INSERT INTO {table} $rows RETURN NONE"))
            .bind(("rows", Value::Array(values.into())))
            .await
            .map_err(err)?;
        res.take::<Value>(0).map_err(err)?;
        Ok(())
    }

    /// A write in the shape of `crm_store`'s `apply`, on the table of the
    /// batch's object (every change of a batch is on one object). With
    /// `events` each change appends its event and the sequence advances, as in
    /// `apply`; without, only the rows are written (and read before and
    /// after). Returns the rows' new revisions.
    pub async fn apply_on(&self, batch: WriteBatch, events: bool) -> Result<Applied, StoreError> {
        let Some(first) = batch.changes.first() else {
            return Ok(Applied {
                revisions: Vec::new(),
                first_seq: 0,
                last_seq: 0,
            });
        };
        let table = table_of(first.key().object);
        let _serial = self.apply_lock.lock().await;
        let tx = self.db.clone().begin().await.map_err(err)?;

        let ids: Vec<Value> = batch
            .changes
            .iter()
            .map(|c| Value::RecordId(RecordId::new(table.as_str(), c.key().id.to_string())))
            .collect();
        let read = tx
            .query("SELECT VALUE seq FROM crm_meta:store")
            .query("SELECT record::id(id) AS id, rev, data FROM $ids")
            .bind(("ids", Value::Array(ids.clone().into())));
        let mut read = read.await.map_err(err)?;
        let seq_before = match into_rows(read.take::<Value>(0).map_err(err)?).first() {
            Some(Value::Number(Number::Int(i))) => *i as u64,
            other => {
                return Err(StoreError::Unavailable(format!(
                    "crm_meta.seq is {other:?}"
                )));
            }
        };
        let mut stored: HashMap<String, (u64, Value)> = HashMap::new();
        for row in into_rows(read.take::<Value>(1).map_err(err)?) {
            if let Value::Object(row) = row {
                let id = match row.get("id") {
                    Some(Value::String(s)) => s.clone(),
                    _ => continue,
                };
                let rev = match row.get("rev") {
                    Some(Value::Number(Number::Int(i))) => *i as u64,
                    _ => 0,
                };
                stored.insert(id, (rev, row.get("data").cloned().unwrap_or(Value::None)));
            }
        }
        let mut conflicts = Vec::new();
        for (index, change) in batch.changes.iter().enumerate() {
            let found = stored.get(&change.key().id.to_string()).map(|(r, _)| *r);
            let reason = match (change, found) {
                (Change::Create { .. }, Some(_)) => Some(ConflictReason::AlreadyExists),
                (Change::Create { .. }, None) => None,
                (Change::Replace { .. } | Change::Remove { .. }, None) => {
                    Some(ConflictReason::Missing)
                }
                (Change::Replace { expect, .. } | Change::Remove { expect, .. }, Some(rev)) => {
                    (rev != *expect).then_some(ConflictReason::RevisionMismatch {
                        expected: *expect,
                        found: rev,
                    })
                }
            };
            if let Some(reason) = reason {
                conflicts.push(crm_store::Conflict {
                    index,
                    key: *change.key(),
                    reason,
                });
            }
        }
        if !conflicts.is_empty() {
            let _ = tx.cancel().await;
            return Err(StoreError::Conflict(conflicts));
        }

        let batch_id = Uuid::new_v4().to_string();
        let first_seq = seq_before + 1;
        let last_seq = seq_before + batch.changes.len() as u64;
        let actor = batch.actor.clone().into_value();
        let mut creates = Vec::new();
        let mut replaces = Vec::new();
        let mut event_rows = Vec::new();
        let mut event_ids = Vec::new();
        let mut revisions = Vec::new();
        for (index, change) in batch.changes.iter().enumerate() {
            let key = change.key();
            let seq = first_seq + index as u64;
            let before = stored
                .get(&key.id.to_string())
                .map(|(_, data)| data.clone());
            let (kind, after, rev) = match change {
                Change::Create { key, data } => {
                    let mut row = Object::new();
                    row.insert(
                        "id",
                        Value::RecordId(RecordId::new(table.as_str(), key.id.to_string())),
                    );
                    row.insert("data", serde_json::Value::Object(data.clone()).into_value());
                    row.insert("rev", 1i64);
                    creates.push(Value::Object(row));
                    ("created", Some(data), 1u64)
                }
                Change::Replace {
                    key, data, expect, ..
                } => {
                    let rev = expect + 1;
                    let mut content = Object::new();
                    content.insert("data", serde_json::Value::Object(data.clone()).into_value());
                    content.insert("rev", rev as i64);
                    let mut entry = Object::new();
                    entry.insert(
                        "id",
                        Value::RecordId(RecordId::new(table.as_str(), key.id.to_string())),
                    );
                    entry.insert("row", Value::Object(content));
                    replaces.push(Value::Object(entry));
                    ("updated", Some(data), rev)
                }
                Change::Remove { .. } => {
                    return Err(StoreError::Invalid("remove is not benchmarked".into()))
                }
            };
            revisions.push(Some(rev));
            if events {
                let id = RecordId::new(EVENT_TABLE, format!("{}/{seq:020}", self.origin));
                let mut event = Object::new();
                event.insert("id", Value::RecordId(id.clone()));
                event.insert("origin", self.origin.clone());
                event.insert("seq", seq as i64);
                event.insert("batch", batch_id.clone());
                event.insert("workspace", key.workspace.to_string());
                event.insert("object", key.object.to_string());
                event.insert("rid", key.id.to_string());
                event.insert("kind", kind);
                event.insert("before", before.unwrap_or(Value::Null));
                event.insert(
                    "after",
                    after.map_or(Value::Null, |d| {
                        serde_json::Value::Object(d.clone()).into_value()
                    }),
                );
                event.insert("actor", actor.clone());
                event.insert("at", batch.at.clone());
                event_rows.push(Value::Object(event));
                event_ids.push(Value::RecordId(id));
            }
        }

        let mut statements: Vec<String> = Vec::new();
        let mut vars = Object::new();
        if !creates.is_empty() {
            statements.push(format!("INSERT INTO {table} $creates RETURN NONE"));
            vars.insert("creates", Value::Array(creates.into()));
        }
        if !replaces.is_empty() {
            statements
                .push("FOR $x IN $replaces { UPDATE $x.id CONTENT $x.row RETURN NONE; }".into());
            vars.insert("replaces", Value::Array(replaces.into()));
        }
        if events {
            statements.push("INSERT INTO crm_event $events RETURN NONE".into());
            statements.push("UPDATE crm_meta:store SET seq = $seq RETURN NONE".into());
            vars.insert("events", Value::Array(event_rows.into()));
            vars.insert("seq", last_seq as i64);
            vars.insert("event_ids", Value::Array(event_ids.into()));
        }
        let writes_n = statements.len();
        statements.push("SELECT record::id(id) AS id, rev FROM $ids".into());
        if events {
            statements.push("SELECT seq, batch FROM $event_ids".into());
            statements.push("SELECT VALUE seq FROM crm_meta:store".into());
        }
        vars.insert("ids", Value::Array(ids.into()));
        let mut written = tx
            .query(statements.join(";\n"))
            .bind(Value::Object(vars))
            .await
            .map_err(err)?;
        for index in 0..statements.len() {
            if let Err(e) = written.take::<Value>(index) {
                let _ = tx.cancel().await;
                return Err(StoreError::Unavailable(format!(
                    "statement {index} of {writes_n} writes failed: {e}"
                )));
            }
        }
        tx.commit().await.map_err(err)?;
        Ok(Applied {
            revisions,
            first_seq,
            last_seq,
        })
    }
}

fn into_rows(value: Value) -> Vec<Value> {
    match value {
        Value::Array(a) => a.into_iter().collect(),
        Value::None | Value::Null => Vec::new(),
        other => vec![other],
    }
}

#[async_trait]
impl Store for PerStore {
    /// The same read-only transaction, client timeout and JSON conversion as
    /// `StandaloneStore::read`.
    async fn read(
        &self,
        query: &str,
        bindings: Bindings,
    ) -> Result<Vec<serde_json::Value>, StoreError> {
        let vars = serde_json::Value::Object(bindings).into_value();
        let tx = self.db.clone().begin().read_only().await.map_err(err)?;
        let attempt = {
            let query = tx.query(query).bind(vars);
            tokio::time::timeout(self.read_timeout, query).await
        };
        let outcome: Result<Vec<serde_json::Value>, StoreError> = match attempt {
            Err(_) => Err(StoreError::Timeout),
            Ok(Err(e)) => Err(StoreError::Statement {
                index: 0,
                message: e.to_string(),
            }),
            Ok(Ok(mut results)) => {
                let mut out = Vec::with_capacity(results.num_statements());
                let mut failure = None;
                for index in 0..results.num_statements() {
                    match results.take::<Value>(index) {
                        Ok(value) => out.push(value.into_json_value()),
                        Err(e) => {
                            failure = Some(StoreError::Statement {
                                index,
                                message: e.to_string(),
                            });
                            break;
                        }
                    }
                }
                match failure {
                    Some(f) => Err(f),
                    None => Ok(out),
                }
            }
        };
        let _ = tx.cancel().await;
        outcome
    }

    async fn apply(&self, batch: WriteBatch) -> Result<Applied, StoreError> {
        self.apply_on(batch, true).await
    }

    async fn events_after(&self, _after: u64, _limit: usize) -> Result<Vec<Event>, StoreError> {
        Err(StoreError::Invalid(
            "events_after is not benchmarked in layout D".into(),
        ))
    }

    async fn ensure_object(&self, _workspace: Uuid, _object: Uuid) -> Result<(), StoreError> {
        Err(StoreError::Invalid(
            "ensure_object is not benchmarked in layout D (use create_table)".into(),
        ))
    }

    async fn ensure_index(
        &self,
        _object: Uuid,
        _index: &IndexSpec,
    ) -> Result<IndexState, StoreError> {
        Err(StoreError::Invalid(
            "ensure_index is not benchmarked in layout D (use ddl)".into(),
        ))
    }

    async fn indexes(&self, _object: Uuid) -> Result<Vec<(IndexSpec, IndexState)>, StoreError> {
        Err(StoreError::Invalid(
            "indexes is not benchmarked in layout D".into(),
        ))
    }

    fn origin(&self) -> &str {
        &self.origin
    }
}
