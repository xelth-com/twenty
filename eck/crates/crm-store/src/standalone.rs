//! The embedded implementation: our service's own SurrealDB, in memory or in
//! a SurrealKV directory on disk (ARCHITECTURE D10, "standalone").

use std::collections::{HashMap, HashSet};
use std::path::Path;
use std::time::Duration;

use async_trait::async_trait;
use surrealdb::engine::local::{Db, Mem, SurrealKv};
use surrealdb::types::{
    Number, Object, QueryError, RecordId, RecordIdKey, RecordIdKeyRange, SurrealValue, Value,
};
use surrealdb::Surreal;
use tokio::sync::Mutex;
use uuid::Uuid;

use crate::key::RECORD_TABLE;
use crate::schema::{DATABASE, DEFINITIONS, META_DEFINITIONS, NAMESPACE, SCHEMA_VERSION};
use crate::{
    Applied, Bindings, Change, Conflict, ConflictReason, Data, Event, EventKind, RecordKey, Store,
    StoreError, WriteBatch,
};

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
pub struct StandaloneStore {
    db: Surreal<Db>,
    origin: String,
    options: Options,
    /// Serialises `apply` from the start of its transaction to its commit,
    /// so that `seq` order is commit order (see `apply`).
    apply_lock: Mutex<()>,
}

impl std::fmt::Debug for StandaloneStore {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("StandaloneStore")
            .field("origin", &self.origin)
            .field("options", &self.options)
            .finish_non_exhaustive()
    }
}

impl StandaloneStore {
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

        Ok(StandaloneStore {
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
impl Store for StandaloneStore {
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

    fn origin(&self) -> &str {
        &self.origin
    }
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
        tracing::warn!("ending a read-only transaction failed: {e}");
    }
    result
}

/// Ends a transaction that must not commit and returns `error`.
async fn abandon<T>(
    tx: surrealdb::method::Transaction<Db>,
    error: StoreError,
) -> Result<T, StoreError> {
    if let Err(e) = tx.cancel().await {
        tracing::warn!("cancelling an abandoned transaction failed: {e}");
    }
    Err(error)
}
