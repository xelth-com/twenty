//! The one-table layout of WP-043, frozen: `crm_record`, one row for every
//! record of every object and workspace, string ids
//! `<workspace>/<object>/<id>`, as `crm-store` wrote it up to WP-046.
//!
//! `crm-store` moved to a table per object in WP-047 and can no longer
//! produce this layout through `apply`. The benchmark keeps the layout, with
//! a writer of its own: this module is that writer, `crm-store`'s
//! `StandaloneStore` as it was at commit 95e3786948 (the commit that
//! specified WP-047), with the layout's key helpers and its schema (its
//! version is 1) and nothing else changed. The store's directory is the
//! benchmark's own, so its schema version never meets the current store's.
//! The numbers in `docs/notes/one-table-measured.md` come from this code.
//! The three methods of `Store` for tables of objects answer `Invalid` here.

use std::collections::{HashMap, HashSet};
use std::path::Path;
use std::time::Duration;

use async_trait::async_trait;
use crm_store::{
    Applied, Bindings, Change, Conflict, ConflictReason, Data, Event, EventKind, IndexSpec,
    IndexState, RecordKey, Store, StoreError, WriteBatch,
};
use surrealdb::engine::local::{Db, Mem, SurrealKv};
use surrealdb::types::{
    Number, Object, QueryError, RecordId, RecordIdKey, RecordIdKeyRange, SurrealValue, Value,
};
use surrealdb::Surreal;
use tokio::sync::Mutex;
use uuid::Uuid;

/// The table every record lives in.
pub const RECORD_TABLE: &str = "crm_record";

/// A row's string id, `<workspace>/<object>/<id>`: three lower-case
/// hyphenated UUIDs joined by `/`.
pub trait ToId {
    fn to_id(&self) -> String;
}

impl ToId for RecordKey {
    fn to_id(&self) -> String {
        format!("{}/{}/{}", self.workspace, self.object, self.id)
    }
}

/// The half-open range of ids holding every record of one object in one
/// workspace: `("<workspace>/<object>/", "<workspace>/<object>0")` - `0` is
/// the character after `/`.
pub fn object_range(workspace: Uuid, object: Uuid) -> (String, String) {
    (
        format!("{workspace}/{object}/"),
        format!("{workspace}/{object}0"),
    )
}

const RANGE_START: &str = "crm_range_start";
const RANGE_END: &str = "crm_range_end";

/// The SurrealQL source for "all rows of one object" in this layout, to be
/// placed after `FROM`: a range over record ids, scanned in key order without
/// an index, the key strings as bindings.
pub fn object_source(workspace: Uuid, object: Uuid) -> (String, Bindings) {
    let (start, end) = object_range(workspace, object);
    let mut bindings = Bindings::new();
    bindings.insert(RANGE_START.into(), start.into());
    bindings.insert(RANGE_END.into(), end.into());
    (
        format!("type::record('{RECORD_TABLE}', ${RANGE_START}..${RANGE_END})"),
        bindings,
    )
}

/// The schema version this code writes and understands (`crm_meta:store.schema`).
const SCHEMA_VERSION: i64 = 1;

/// Namespace and database of every store.
const NAMESPACE: &str = "eck";
const DATABASE: &str = "crm";

/// Applied first, so that the stored schema version can be read before
/// anything else is defined.
const META_DEFINITIONS: &str = "
DEFINE TABLE IF NOT EXISTS crm_meta SCHEMAFULL;
DEFINE FIELD IF NOT EXISTS origin ON crm_meta TYPE string;
DEFINE FIELD IF NOT EXISTS schema ON crm_meta TYPE int;
DEFINE FIELD IF NOT EXISTS seq ON crm_meta TYPE int;
";

/// Applied once the stored schema version is known to be one this code
/// understands.
const DEFINITIONS: &str = "
DEFINE TABLE IF NOT EXISTS crm_record SCHEMAFULL;
DEFINE FIELD IF NOT EXISTS workspace ON crm_record TYPE string;
DEFINE FIELD IF NOT EXISTS object ON crm_record TYPE string;
DEFINE FIELD IF NOT EXISTS rid ON crm_record TYPE string;
DEFINE FIELD IF NOT EXISTS data ON crm_record TYPE object FLEXIBLE;
DEFINE FIELD IF NOT EXISTS rev ON crm_record TYPE int;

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

const EVENT_TABLE: &str = "crm_event";

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Options {
    /// A read that runs longer is `StoreError::Timeout`. Default 30 s.
    pub query_timeout: Duration,
}

impl Default for Options {
    fn default() -> Self {
        Options {
            query_timeout: Duration::from_secs(30),
        }
    }
}

/// A store on an embedded SurrealDB 4.0.0, owned by one process.
pub struct OneTableStore {
    db: Surreal<Db>,
    origin: String,
    options: Options,
    /// Serialises `apply` from the start of its transaction to its commit,
    /// so that `seq` order is commit order (see `apply`).
    apply_lock: Mutex<()>,
}

impl std::fmt::Debug for OneTableStore {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("OneTableStore")
            .field("origin", &self.origin)
            .field("options", &self.options)
            .finish_non_exhaustive()
    }
}

impl OneTableStore {
    /// A store in a SurrealKV directory on disk, created if absent.
    pub async fn open(path: &Path, options: Options) -> Result<Self, StoreError> {
        let db = Surreal::new::<SurrealKv>(path.to_path_buf())
            .await
            .map_err(unavailable)?;
        Self::init(db, options).await
    }

    /// A store in memory, gone when dropped. For tests.
    pub async fn in_memory(options: Options) -> Result<Self, StoreError> {
        let db = Surreal::new::<Mem>(()).await.map_err(unavailable)?;
        Self::init(db, options).await
    }

    async fn init(db: Surreal<Db>, options: Options) -> Result<Self, StoreError> {
        db.use_ns(NAMESPACE)
            .use_db(DATABASE)
            .await
            .map_err(unavailable)?;
        define(&db, META_DEFINITIONS).await?;
        let mut meta = db
            .query("SELECT origin, schema, seq FROM crm_meta:store")
            .await
            .map_err(unavailable)?;
        let rows = into_rows(meta.take::<Value>(0).map_err(unavailable)?)?;
        let origin = match rows.into_iter().next() {
            Some(Value::Object(row)) => {
                let schema = get_int(&row, "schema")?;
                if schema > SCHEMA_VERSION {
                    return Err(StoreError::Unavailable(format!(
                        "the store has schema {schema}; this code knows up to {SCHEMA_VERSION}"
                    )));
                }
                get_string(&row, "origin")?
            }
            Some(other) => {
                return Err(StoreError::Unavailable(format!(
                    "crm_meta:store is not an object: {other:?}"
                )))
            }
            None => {
                let origin = Uuid::new_v4().to_string();
                let mut content = Object::new();
                content.insert("origin", origin.clone());
                content.insert("schema", SCHEMA_VERSION);
                content.insert("seq", 0i64);
                let mut created = db
                    .query("CREATE crm_meta:store CONTENT $content")
                    .bind(("content", Value::Object(content)))
                    .await
                    .map_err(unavailable)?;
                created.take::<Value>(0).map_err(unavailable)?;
                origin
            }
        };

        define(&db, DEFINITIONS).await?;

        Ok(OneTableStore {
            db,
            origin,
            options,
            apply_lock: Mutex::new(()),
        })
    }

    /// Runs definition statements (`DEFINE INDEX`, `REMOVE INDEX`, ...) on the
    /// writing session, which `read` - a read-only transaction since WP-045 -
    /// refuses. For benchmarks and tests that build indexes (WP-043, WP-046);
    /// not part of [`Store`], and not for the layers above. Every statement
    /// is checked; the first refusal is an error. A long `DEFINE INDEX` is
    /// not bounded by `query_timeout`.
    #[doc(hidden)]
    pub async fn define(&self, statements: &str) -> Result<(), StoreError> {
        define(&self.db, statements).await
    }

    /// Runs a query of `apply` or `events_after`. These are not bounded by
    /// `query_timeout`, which the package defines for reads.
    async fn run(
        &self,
        query: surrealdb::method::Query<'_, Db>,
    ) -> Result<surrealdb::IndexedResults, StoreError> {
        query.await.map_err(db_error)
    }
}

#[async_trait]
impl Store for OneTableStore {
    async fn read(
        &self,
        query: &str,
        bindings: Bindings,
    ) -> Result<Vec<serde_json::Value>, StoreError> {
        // WP-045: `read` runs in a READ-ONLY TRANSACTION on its own clone of
        // the session. The database refuses every write there - `CREATE`,
        // `UPDATE`, `DELETE`, `DEFINE`, a write in a later statement, in a
        // subquery, in a function body - as an error of that statement, and
        // the transaction never commits. The store does not inspect the
        // statement text, because a text check is not a boundary; what is
        // known of the mechanism is in the observations file, section
        // "Sessions and confinement", and in `tests/confinement.rs`.
        let vars = serde_json::Value::Object(bindings).into_value();
        let tx = self
            .db
            .clone()
            .begin()
            .read_only()
            .await
            .map_err(db_error)?;
        // The timeout is kept by the client: the engine's own query timeout
        // is one setting for the whole datastore and bounds every request,
        // including opening and `apply` (see the observations file). What
        // happens to the abandoned statement inside the engine is recorded
        // there too. The transaction is ended explicitly on every path.
        let attempt = {
            let query = tx.query(query).bind(vars);
            tokio::time::timeout(self.options.query_timeout, query).await
        };
        let mut results = match attempt {
            Err(_) => return finish_read(tx, Err(StoreError::Timeout)).await,
            Ok(Ok(results)) => results,
            // A syntax error refuses the whole call before any statement
            // runs, as a validation error without details; the SDK does not
            // say which statement holds it - only a line and column, in the
            // message. Every validation error of the call as a whole is
            // reported against the first statement (see the observations
            // file).
            Ok(Err(e)) if e.is_validation() => {
                return finish_read(
                    tx,
                    Err(StoreError::Statement {
                        index: 0,
                        message: e.to_string(),
                    }),
                )
                .await
            }
            Ok(Err(e)) => return finish_read(tx, Err(db_error(e))).await,
        };
        let mut out = Vec::with_capacity(results.num_statements());
        for index in 0..results.num_statements() {
            match results.take::<Value>(index) {
                Ok(value) => out.push(value.into_json_value()),
                Err(e) if is_timeout(&e) => return finish_read(tx, Err(StoreError::Timeout)).await,
                Err(e) => {
                    return finish_read(
                        tx,
                        Err(StoreError::Statement {
                            index,
                            message: e.to_string(),
                        }),
                    )
                    .await
                }
            }
        }
        finish_read(tx, Ok(out)).await
    }

    async fn apply(&self, batch: WriteBatch) -> Result<Applied, StoreError> {
        validate(&batch)?;
        if batch.changes.is_empty() {
            return Ok(Applied {
                revisions: Vec::new(),
                first_seq: 0,
                last_seq: 0,
            });
        }

        // Held until the transaction has committed or been abandoned: one
        // `apply` at a time, so the `seq` each one reads from `crm_meta` is
        // the one the previous commit left, and commit order is `seq` order.
        let _serial = self.apply_lock.lock().await;

        let tx = self.db.clone().begin().await.map_err(db_error)?;

        // 1. Read the current sequence and every addressed row, inside the
        //    transaction.
        let ids: Vec<Value> = batch
            .changes
            .iter()
            .map(|c| Value::RecordId(record_id(c.key())))
            .collect();
        let read = tx
            .query("SELECT VALUE seq FROM crm_meta:store")
            .query("SELECT record::id(id) AS id, rev, data FROM $ids")
            .bind(("ids", Value::Array(ids.clone().into())));
        let stored = match self.run(read).await {
            Ok(mut read) => stored_state(&mut read),
            Err(e) => Err(e),
        };
        let (last_seq_before, rows) = match stored {
            Ok(s) => s,
            Err(e) => return abandon(tx, e).await,
        };

        // 2. Check every change against the rows just read; collect every
        //    failure, not only the first.
        let mut conflicts = Vec::new();
        for (index, change) in batch.changes.iter().enumerate() {
            let found = rows.get(&change.key().to_id()).map(|(rev, _)| *rev);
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
                conflicts.push(Conflict {
                    index,
                    key: *change.key(),
                    reason,
                });
            }
        }
        if !conflicts.is_empty() {
            return abandon(tx, StoreError::Conflict(conflicts)).await;
        }

        // 3. Write every row, one event per change, and the new sequence -
        //    one set-based statement per kind of write (a statement costs a
        //    fixed overhead in this engine, see the observations file), then
        //    read back what the transaction now holds and compare it with
        //    what was meant. The statement text is fixed; every value is a
        //    binding.
        let batch_id = Uuid::new_v4().to_string();
        let first_seq = last_seq_before + 1;
        let last_seq = last_seq_before + batch.changes.len() as u64;
        let actor = batch.actor.clone().into_value();
        let mut creates = Vec::new();
        let mut replaces = Vec::new();
        let mut removes = Vec::new();
        let mut events = Vec::with_capacity(batch.changes.len());
        let mut event_ids = Vec::with_capacity(batch.changes.len());
        let mut revisions = Vec::with_capacity(batch.changes.len());
        for (index, change) in batch.changes.iter().enumerate() {
            let key = change.key();
            let seq = first_seq + index as u64;
            let before = rows.get(&key.to_id()).map(|(_, data)| data.clone());
            let (kind, after, rev) = match change {
                Change::Create { key, data } => {
                    let Value::Object(mut row) = row_content(key, data, 1) else {
                        unreachable!("row_content builds an object")
                    };
                    row.insert("id", Value::RecordId(record_id(key)));
                    creates.push(Value::Object(row));
                    (EventKind::Created, Some(data), Some(1))
                }
                Change::Replace {
                    key,
                    data,
                    expect,
                    kind,
                } => {
                    let rev = expect + 1;
                    let mut entry = Object::new();
                    entry.insert("id", Value::RecordId(record_id(key)));
                    entry.insert("row", row_content(key, data, rev));
                    replaces.push(Value::Object(entry));
                    (EventKind::from(*kind), Some(data), Some(rev))
                }
                Change::Remove { key, .. } => {
                    removes.push(Value::RecordId(record_id(key)));
                    (EventKind::Destroyed, None, None)
                }
            };
            revisions.push(rev);

            let id = event_id(&self.origin, seq);
            let mut event = Object::new();
            event.insert("id", Value::RecordId(id.clone()));
            event.insert("origin", self.origin.clone());
            event.insert("seq", seq as i64);
            event.insert("batch", batch_id.clone());
            event.insert("workspace", key.workspace.to_string());
            event.insert("object", key.object.to_string());
            event.insert("rid", key.id.to_string());
            event.insert("kind", kind.as_str());
            event.insert("before", before.unwrap_or(Value::Null));
            event.insert(
                "after",
                after.map_or(Value::Null, |d| {
                    serde_json::Value::Object(d.clone()).into_value()
                }),
            );
            event.insert("actor", actor.clone());
            event.insert("at", batch.at.clone());
            events.push(Value::Object(event));
            event_ids.push(Value::RecordId(id));
        }

        let mut statements: Vec<&str> = Vec::new();
        let mut vars = Object::new();
        if !creates.is_empty() {
            statements.push("INSERT INTO crm_record $creates RETURN NONE");
            vars.insert("creates", Value::Array(creates.into()));
        }
        if !replaces.is_empty() {
            statements.push("FOR $x IN $replaces { UPDATE $x.id CONTENT $x.row RETURN NONE; }");
            vars.insert("replaces", Value::Array(replaces.into()));
        }
        if !removes.is_empty() {
            statements.push("DELETE $removes RETURN NONE");
            vars.insert("removes", Value::Array(removes.into()));
        }
        statements.push("INSERT INTO crm_event $events RETURN NONE");
        statements.push("UPDATE crm_meta:store SET seq = $seq RETURN NONE");
        // Read back, in the same transaction: the rows' revisions, the
        // events, and the sequence. `check_written` relies on these three
        // being last.
        statements.push("SELECT record::id(id) AS id, rev FROM $ids");
        statements.push("SELECT seq, batch FROM $event_ids");
        statements.push("SELECT VALUE seq FROM crm_meta:store");
        vars.insert("events", Value::Array(events.into()));
        vars.insert("seq", last_seq as i64);
        vars.insert("ids", Value::Array(ids.into()));
        vars.insert("event_ids", Value::Array(event_ids.into()));
        let writes = tx
            .query(statements.join(
                ";
",
            ))
            .bind(Value::Object(vars));
        let checked = match self.run(writes).await {
            Ok(mut written) => check_written(
                &mut written,
                statements.len(),
                &batch.changes,
                &revisions,
                first_seq,
                &batch_id,
                last_seq,
            ),
            Err(e) => Err(e),
        };
        if let Err(e) = checked {
            return abandon(tx, e).await;
        }

        tx.commit().await.map_err(db_error)?;
        Ok(Applied {
            revisions,
            first_seq,
            last_seq,
        })
    }

    async fn events_after(&self, after: u64, limit: usize) -> Result<Vec<Event>, StoreError> {
        if limit == 0 {
            return Ok(Vec::new());
        }
        // The events of this origin are one contiguous, ordered range of
        // record ids: `<origin>/<seq, 20 digits>`. The range is a bound value
        // built here, never text.
        let Some(start_seq) = after.checked_add(1) else {
            return Ok(Vec::new());
        };
        let range = RecordId::new(
            EVENT_TABLE,
            RecordIdKey::Range(Box::new(RecordIdKeyRange {
                start: std::ops::Bound::Included(RecordIdKey::String(event_key(
                    &self.origin,
                    start_seq,
                ))),
                end: std::ops::Bound::Excluded(RecordIdKey::String(format!("{}0", self.origin))),
            })),
        );
        let limit = i64::try_from(limit).unwrap_or(i64::MAX);
        let query = self
            .db
            .query(
                "SELECT origin, seq, batch, workspace, object, rid, kind, before, after, actor, at \
                 FROM $range ORDER BY seq LIMIT $limit",
            )
            .bind(("range", Value::RecordId(range)))
            .bind(("limit", limit));
        let mut results = self.run(query).await?;
        let rows = into_rows(results.take::<Value>(0).map_err(db_error)?)?;
        rows.into_iter().map(event_from_row).collect()
    }

    async fn ensure_object(&self, _workspace: Uuid, _object: Uuid) -> Result<(), StoreError> {
        Err(not_in_this_layout())
    }

    async fn ensure_index(
        &self,
        _object: Uuid,
        _index: &IndexSpec,
    ) -> Result<IndexState, StoreError> {
        Err(not_in_this_layout())
    }

    async fn indexes(&self, _object: Uuid) -> Result<Vec<(IndexSpec, IndexState)>, StoreError> {
        Err(not_in_this_layout())
    }

    fn origin(&self) -> &str {
        &self.origin
    }
}

fn not_in_this_layout() -> StoreError {
    StoreError::Invalid("the one-table layout has no tables of objects (WP-047)".into())
}

/// Applies table definitions, checking every statement.
async fn define(db: &Surreal<Db>, definitions: &str) -> Result<(), StoreError> {
    let mut defined = db.query(definitions).await.map_err(unavailable)?;
    for index in 0..defined.num_statements() {
        defined.take::<Value>(index).map_err(|e| {
            StoreError::Unavailable(format!("schema statement {index} refused: {e}"))
        })?;
    }
    Ok(())
}

/// The first query of `apply`: the last `seq` given out, and every
/// addressed row that exists, by key string, with its revision and data.
#[allow(clippy::type_complexity)]
fn stored_state(
    read: &mut surrealdb::IndexedResults,
) -> Result<(u64, HashMap<String, (u64, Value)>), StoreError> {
    let seq = into_rows(read.take::<Value>(0).map_err(db_error)?)?
        .into_iter()
        .next()
        .ok_or_else(|| StoreError::Unavailable("crm_meta:store is missing".into()))?;
    let seq = as_u64(&seq, "crm_meta.seq")?;
    let mut rows = HashMap::new();
    for row in into_rows(read.take::<Value>(1).map_err(db_error)?)? {
        let Value::Object(row) = row else {
            return Err(StoreError::Unavailable("a row is not an object".into()));
        };
        let id = get_string(&row, "id")?;
        let rev = as_u64(row.get("rev").unwrap_or(&Value::None), "crm_record.rev")?;
        let data = row.get("data").cloned().unwrap_or(Value::None);
        rows.insert(id, (rev, data));
    }
    Ok((seq, rows))
}

/// The second query of `apply`: every write statement succeeded, and what
/// the transaction now holds is what the batch meant - each row at its new
/// revision or gone, each event present with its `seq` and `batch`, the
/// sequence advanced. Any difference refuses the commit.
fn check_written(
    written: &mut surrealdb::IndexedResults,
    statements: usize,
    changes: &[Change],
    revisions: &[Option<u64>],
    first_seq: u64,
    batch_id: &str,
    last_seq: u64,
) -> Result<(), StoreError> {
    let failed = |what: String| StoreError::Unavailable(format!("apply: {what}"));
    for index in 0..statements - 3 {
        if let Err(e) = written.take::<Value>(index) {
            return Err(if is_timeout(&e) {
                StoreError::Timeout
            } else {
                failed(format!("write statement {index} failed: {e}"))
            });
        }
    }
    let take = |written: &mut surrealdb::IndexedResults, index: usize| {
        written
            .take::<Value>(index)
            .map_err(|e| failed(format!("read-back statement {index} failed: {e}")))
            .and_then(into_rows)
    };

    let mut revs = HashMap::new();
    for row in take(written, statements - 3)? {
        let Value::Object(row) = row else {
            return Err(failed("a row read back is not an object".into()));
        };
        let rev = as_u64(row.get("rev").unwrap_or(&Value::None), "crm_record.rev")?;
        revs.insert(get_string(&row, "id")?, rev);
    }
    for (index, (change, rev)) in changes.iter().zip(revisions).enumerate() {
        let found = revs.get(&change.key().to_id()).copied();
        if found != *rev {
            return Err(failed(format!(
                "change {index}: the row is at revision {found:?} after the writes, expected {rev:?}"
            )));
        }
    }

    let events = take(written, statements - 2)?;
    if events.len() != changes.len() {
        return Err(failed(format!(
            "{} events found after the writes, expected {}",
            events.len(),
            changes.len()
        )));
    }
    for (offset, event) in events.into_iter().enumerate() {
        let Value::Object(event) = event else {
            return Err(failed("an event read back is not an object".into()));
        };
        let seq = as_u64(event.get("seq").unwrap_or(&Value::None), "crm_event.seq")?;
        if seq != first_seq + offset as u64 || get_string(&event, "batch")? != batch_id {
            return Err(failed(format!(
                "event {offset} read back as seq {seq} of another batch or position"
            )));
        }
    }

    let seq = take(written, statements - 1)?;
    match seq.first() {
        Some(value) if as_u64(value, "crm_meta.seq")? == last_seq => Ok(()),
        other => Err(failed(format!(
            "crm_meta.seq is {other:?} after the writes, expected {last_seq}"
        ))),
    }
}

/// Step 1 of `apply`: everything that can be checked without the database.
fn validate(batch: &WriteBatch) -> Result<(), StoreError> {
    if !valid_instant(&batch.at) {
        return Err(StoreError::Invalid(format!(
            "`at` must be YYYY-MM-DDTHH:MM:SS.ffffffZ, got {:?}",
            batch.at
        )));
    }
    let mut seen = HashSet::with_capacity(batch.changes.len());
    for (index, change) in batch.changes.iter().enumerate() {
        if !seen.insert(*change.key()) {
            return Err(StoreError::Invalid(format!(
                "change {index}: key {} occurs twice in the batch",
                change.key().to_id()
            )));
        }
        if let Change::Replace { expect: 0, .. } | Change::Remove { expect: 0, .. } = change {
            return Err(StoreError::Invalid(format!(
                "change {index}: `expect` must be at least 1"
            )));
        }
    }
    Ok(())
}

/// `YYYY-MM-DDTHH:MM:SS.ffffffZ`, 27 characters, with plausible field values.
fn valid_instant(at: &str) -> bool {
    let b = at.as_bytes();
    if b.len() != 27 {
        return false;
    }
    let shape = b"dddd-dd-ddTdd:dd:dd.ddddddZ";
    if !b.iter().zip(shape).all(|(c, s)| {
        if *s == b'd' {
            c.is_ascii_digit()
        } else {
            c == s
        }
    }) {
        return false;
    }
    let num = |from: usize, to: usize| -> u32 { at[from..to].parse().unwrap_or(u32::MAX) };
    let (month, day, hour, minute, second) =
        (num(5, 7), num(8, 10), num(11, 13), num(14, 16), num(17, 19));
    (1..=12).contains(&month)
        && (1..=31).contains(&day)
        && hour <= 23
        && minute <= 59
        && second <= 60
}

fn record_id(key: &RecordKey) -> RecordId {
    RecordId::new(RECORD_TABLE, key.to_id())
}

fn event_key(origin: &str, seq: u64) -> String {
    format!("{origin}/{seq:020}")
}

fn event_id(origin: &str, seq: u64) -> RecordId {
    RecordId::new(EVENT_TABLE, event_key(origin, seq))
}

fn row_content(key: &RecordKey, data: &Data, rev: u64) -> Value {
    let mut row = Object::new();
    row.insert("workspace", key.workspace.to_string());
    row.insert("object", key.object.to_string());
    row.insert("rid", key.id.to_string());
    row.insert("data", serde_json::Value::Object(data.clone()).into_value());
    row.insert("rev", rev as i64);
    Value::Object(row)
}

fn event_from_row(row: Value) -> Result<Event, StoreError> {
    let Value::Object(row) = row else {
        return Err(StoreError::Unavailable("an event is not an object".into()));
    };
    let uuid = |field: &str| -> Result<Uuid, StoreError> {
        let s = get_string(&row, field)?;
        Uuid::parse_str(&s)
            .map_err(|e| StoreError::Unavailable(format!("crm_event.{field} is not a UUID: {e}")))
    };
    let key = RecordKey {
        workspace: uuid("workspace")?,
        object: uuid("object")?,
        id: uuid("rid")?,
    };
    let kind_name = get_string(&row, "kind")?;
    let kind = EventKind::parse(&kind_name)
        .ok_or_else(|| StoreError::Unavailable(format!("unknown event kind {kind_name:?}")))?;
    let data = |field: &str| -> Result<Option<Data>, StoreError> {
        match row
            .get(field)
            .cloned()
            .unwrap_or(Value::None)
            .into_json_value()
        {
            serde_json::Value::Null => Ok(None),
            serde_json::Value::Object(map) => Ok(Some(map)),
            other => Err(StoreError::Unavailable(format!(
                "crm_event.{field} is neither null nor an object: {other}"
            ))),
        }
    };
    Ok(Event {
        origin: get_string(&row, "origin")?,
        seq: as_u64(row.get("seq").unwrap_or(&Value::None), "crm_event.seq")?,
        batch: get_string(&row, "batch")?,
        key,
        kind,
        before: data("before")?,
        after: data("after")?,
        actor: row
            .get("actor")
            .cloned()
            .unwrap_or(Value::None)
            .into_json_value(),
        at: get_string(&row, "at")?,
    })
}

/// A statement result as rows: an array's items, nothing for NONE/NULL, or
/// the single value.
fn into_rows(value: Value) -> Result<Vec<Value>, StoreError> {
    Ok(match value {
        Value::Array(a) => a.into_iter().collect(),
        Value::None | Value::Null => Vec::new(),
        other => vec![other],
    })
}

fn get_string(row: &Object, field: &str) -> Result<String, StoreError> {
    match row.get(field) {
        Some(Value::String(s)) => Ok(s.clone()),
        other => Err(StoreError::Unavailable(format!(
            "field {field} is not a string: {other:?}"
        ))),
    }
}

fn get_int(row: &Object, field: &str) -> Result<i64, StoreError> {
    match row.get(field) {
        Some(Value::Number(Number::Int(i))) => Ok(*i),
        other => Err(StoreError::Unavailable(format!(
            "field {field} is not an integer: {other:?}"
        ))),
    }
}

fn as_u64(value: &Value, what: &str) -> Result<u64, StoreError> {
    match value {
        Value::Number(Number::Int(i)) if *i >= 0 => Ok(*i as u64),
        other => Err(StoreError::Unavailable(format!(
            "{what} is not a non-negative integer: {other:?}"
        ))),
    }
}

fn is_timeout(e: &surrealdb::Error) -> bool {
    matches!(e.query_details(), Some(QueryError::TimedOut { .. }))
}

fn db_error(e: surrealdb::Error) -> StoreError {
    if is_timeout(&e) {
        StoreError::Timeout
    } else {
        StoreError::Unavailable(e.to_string())
    }
}

fn unavailable(e: surrealdb::Error) -> StoreError {
    StoreError::Unavailable(e.to_string())
}

/// Ends the read-only transaction of `read` - it never commits - and returns
/// what `read` found.
async fn finish_read<T>(
    tx: surrealdb::method::Transaction<Db>,
    result: Result<T, StoreError>,
) -> Result<T, StoreError> {
    if let Err(e) = tx.cancel().await {
        eprintln!("ending a read-only transaction failed: {e}");
    }
    result
}

/// Ends a transaction that must not commit and returns `error`.
async fn abandon<T>(
    tx: surrealdb::method::Transaction<Db>,
    error: StoreError,
) -> Result<T, StoreError> {
    if let Err(e) = tx.cancel().await {
        eprintln!("cancelling an abandoned transaction failed: {e}");
    }
    Err(error)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn key(n: u128) -> RecordKey {
        RecordKey {
            workspace: Uuid::from_u128(1),
            object: Uuid::from_u128(2),
            id: Uuid::from_u128(n),
        }
    }

    fn data(v: serde_json::Value) -> Data {
        v.as_object().unwrap().clone()
    }

    fn batch(changes: Vec<Change>) -> WriteBatch {
        WriteBatch {
            at: "2026-11-19T09:30:00.000000Z".into(),
            actor: json!({}),
            changes,
        }
    }

    /// The frozen writer still writes and reads its layout: create, replace
    /// and remove through `apply`, the key range of `object_source` that
    /// leaves another object's rows out, and the events.
    #[test]
    fn the_one_table_writer_still_works() {
        let runtime = tokio::runtime::Builder::new_multi_thread()
            .worker_threads(2)
            .thread_stack_size(10 * 1024 * 1024)
            .enable_all()
            .build()
            .unwrap();
        runtime.block_on(async {
            tokio::spawn(async {
                let store = OneTableStore::in_memory(Options::default()).await.unwrap();
                let other = RecordKey {
                    object: Uuid::from_u128(3),
                    ..key(1)
                };
                store
                    .apply(batch(vec![
                        Change::Create {
                            key: key(2),
                            data: data(json!({ "n": 2 })),
                        },
                        Change::Create {
                            key: key(1),
                            data: data(json!({ "n": 1 })),
                        },
                        Change::Create {
                            key: other,
                            data: data(json!({ "n": 9 })),
                        },
                    ]))
                    .await
                    .unwrap();
                let replaced = store
                    .apply(batch(vec![Change::Replace {
                        key: key(1),
                        data: data(json!({ "n": 11 })),
                        expect: 1,
                        kind: crm_store::ReplaceKind::Updated,
                    }]))
                    .await
                    .unwrap();
                assert_eq!(replaced.revisions, vec![Some(2)]);
                let (source, bindings) = object_source(Uuid::from_u128(1), Uuid::from_u128(2));
                let out = store
                    .read(&format!("SELECT rev, data.n AS n FROM {source}"), bindings)
                    .await
                    .unwrap();
                assert_eq!(
                    out,
                    vec![json!([{ "rev": 2, "n": 11 }, { "rev": 1, "n": 2 }])]
                );
                store
                    .apply(batch(vec![Change::Remove {
                        key: key(2),
                        expect: 1,
                    }]))
                    .await
                    .unwrap();
                let out = store
                    .read(
                        "SELECT VALUE record::id(id) FROM crm_record",
                        Bindings::new(),
                    )
                    .await
                    .unwrap();
                assert_eq!(out[0].as_array().unwrap().len(), 2);
                assert_eq!(store.events_after(0, 100).await.unwrap().len(), 5);
                assert!(matches!(
                    store
                        .ensure_object(Uuid::from_u128(1), Uuid::from_u128(2))
                        .await,
                    Err(StoreError::Invalid(_))
                ));
            })
            .await
            .unwrap();
        });
    }
}
